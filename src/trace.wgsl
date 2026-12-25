
struct Uniforms {
    eye: vec4<f32>,
    aim: vec4<f32>,
    sun_dir: vec4<f32>,
    sun_color: vec4<f32>,
    origin: vec4<i32>,
    dims: vec4<u32>,
    misc0: vec4<u32>,
    misc1: vec4<u32>,
    cam: vec4<f32>,
    tone: vec4<f32>,
    back_top: vec4<f32>,
    back_bottom: vec4<f32>,
    // Adaptive sampling (flag 128): noise threshold, unused x3.
    adapt: vec4<f32>,
    // Firefly clamp: direct, indirect (luminance per sample, 0 off).
    clamp: vec4<f32>,
    // The trace pass's first row: it covers a band of rows (trace_gpu Bands).
    band: vec4<u32>,
}
struct Material {
    ty: u32,
    emission_power: u32,
    roughness: f32,
    metallic: f32,
    emission: f32,
    transparency: f32,
    ior: f32,
    pad: f32,
}
struct Light {
    point: vec4<f32>,
    normal: vec4<f32>,
    radiance: vec4<f32>,
}
struct Pixel {
    sum: vec4<f32>,
    shown: vec4<f32>,
    albedo: vec4<f32>,
    normal: vec4<f32>,
    // First-hit albedo and normal summed over every sample: the
    // antialiased guides of Open Image Denoise (divided by sum.w).
    aux_albedo: vec4<f32>,
    aux_normal: vec4<f32>,
}
// Adaptive sampling per pixel: the odd samples' colour and hits (the half
// buffer), and the sample count it stopped at in stop.x (0 while tracing).
struct Adapt {
    half: vec4<f32>,
    stop: vec4<u32>,
}
struct Hit {
    found: bool,
    slot: u32,
    // The centre of the hit face: diffuse shading starts here.
    point: vec3<f32>,
    // Faces the ray, except where a ray inside glass leaves it: then it
    // points out of the glass, along the ray.
    normal: vec3<f32>,
    // Where the ray meets the face: glass refracts and reflects from here.
    at: vec3<f32>,
}
struct Sample {
    color: vec3<f32>,
    albedo: vec3<f32>,
    normal: vec3<f32>,
    hit: f32,
}

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var<storage, read> materials: array<Material>;
@group(0) @binding(2) var<storage, read> palette: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> voxels: array<u32>;
@group(0) @binding(4) var<storage, read> lights: array<Light>;
@group(0) @binding(5) var<storage, read_write> pixels: array<Pixel>;
@group(0) @binding(6) var display_tex: texture_storage_2d<rgba16float, write>;
// Strand boxes (src/trace/boxes.rs): u.dims.w BVH nodes of two vec4 (min and
// first, max and count), then from vec4 u.origin.w the boxes, four vec4 each
// (three rows mapping the world into the unit cube, then the slot). The
// floats are read from their bits, not the integers: a small integer is a
// denormal float, which a GPU may take for zero.
@group(0) @binding(7) var<storage, read> strands: array<vec4<u32>>;
// stats: the pixels adaptive sampling stopped, and the sum of the counts
// they stopped at as a 64-bit number (low word, then carries).
struct AdaptBuffer {
    stats: array<atomic<u32>, 4>,
    px: array<Adapt>,
}
@group(0) @binding(8) var<storage, read_write> adapt: AdaptBuffer;

// The sampler of src/trace/sampler.rs, bit for bit: a scrambled Sobol
// sequence per pixel (Sobol-Burley). Each draw takes a new dimension pair.
struct Rng {
    seed: u32,
    index: u32,
    dim: u32,
}

fn hash(x_in: u32) -> u32 {
    var x = x_in;
    x = x ^ (x >> 16u);
    x = x * 0x7feb352du;
    x = x ^ (x >> 15u);
    x = x * 0x846ca68bu;
    return x ^ (x >> 16u);
}

fn sampler(x: u32, y: u32, sample: u32) -> Rng {
    var rng: Rng;
    rng.seed = hash(x + hash(y + hash(u.band.y)));
    rng.index = sample;
    rng.dim = 0u;
    return rng;
}

fn sobol_1(index_in: u32) -> u32 {
    var index = index_in;
    var v = 1u << 31u;
    var out = 0u;
    while (index != 0u) {
        if ((index & 1u) != 0u) { out = out ^ v; }
        index = index >> 1u;
        v = v ^ (v >> 1u);
    }
    return out;
}

fn laine_karras(x_in: u32, seed: u32) -> u32 {
    var x = x_in;
    x = x ^ (x * 0x3d20adeau);
    x = x + seed;
    x = x * ((seed >> 16u) | 1u);
    x = x ^ (x * 0x05526c56u);
    x = x ^ (x * 0x53a22864u);
    return x;
}

fn scramble(x: u32, seed: u32) -> u32 {
    return reverseBits(laine_karras(reverseBits(x), seed));
}

fn unit(bits: u32) -> f32 {
    return f32(bits >> 8u) / 16777216.0;
}

fn rnd2(rng: ptr<function, Rng>) -> vec2<f32> {
    let seed = hash((*rng).seed ^ ((*rng).dim * 0x9e3779b9u));
    (*rng).dim = (*rng).dim + 1u;
    let index = scramble((*rng).index, seed);
    let x = scramble(reverseBits(index), hash(seed ^ 0xa511e9b3u));
    let y = scramble(sobol_1(index), hash(seed ^ 0x63d83595u));
    return vec2<f32>(unit(x), unit(y));
}

fn rnd(rng: ptr<function, Rng>) -> f32 {
    return rnd2(rng).x;
}

fn safe_norm(v: vec3<f32>) -> vec3<f32> {
    let len2 = dot(v, v);
    if (len2 < 1e-8) { return vec3<f32>(0.0); }
    return v / sqrt(len2);
}

fn slot_at(cell: vec3<i32>) -> u32 {
    let p = cell - u.origin.xyz;
    if (any(p < vec3<i32>(0)) || any(vec3<u32>(p) >= u.dims.xyz)) { return 0u; }
    let i = u32(p.x) + u.dims.x * (u32(p.y) + u.dims.y * u32(p.z));
    if (i >= arrayLength(&voxels)) { return 0u; }
    return voxels[i];
}

fn box_t(origin: vec3<f32>, dir: vec3<f32>) -> f32 {
    var t0 = 0.0;
    var t1 = 1e30;
    let lo = vec3<f32>(u.origin.xyz);
    let hi = lo + vec3<f32>(u.dims.xyz);
    for (var axis = 0; axis < 3; axis++) {
        let d = dir[axis];
        let o = origin[axis];
        if (abs(d) < 1e-8) {
            if (o < lo[axis] || o > hi[axis]) { return -1.0; }
            continue;
        }
        var a = (lo[axis] - o) / d;
        var b = (hi[axis] - o) / d;
        if (a > b) {
            let s = a;
            a = b;
            b = s;
        }
        t0 = max(t0, a);
        t1 = min(t1, b);
        if (t0 > t1) { return -1.0; }
    }
    if (t1 < 0.0) { return -1.0; }
    return max(t0, 0.0);
}

fn is_glass(slot: u32) -> bool {
    return slot != 0u && materials[min(slot, 255u)].ty == 3u;
}

// The component `axis` alone, to change it by a select: FXC, which compiles
// this file on Direct3D 12, refuses `v[axis] = x` in a loop (X3500, X3511).
fn only(axis: i32) -> vec3<bool> {
    return vec3<i32>(axis) == vec3<i32>(0, 1, 2);
}

fn march_grid(origin_in: vec3<f32>, dir: vec3<f32>, t_out: ptr<function, f32>) -> Hit {
    var miss: Hit;
    miss.found = false;
    miss.slot = 0u;
    miss.point = origin_in;
    miss.normal = vec3<f32>(0.0, 0.0, 1.0);
    miss.at = origin_in;
    if (dot(dir, dir) < 1e-8) { return miss; }
    let entry = box_t(origin_in, dir);
    if (entry < 0.0) { return miss; }
    // A ray from outside meets the box on the face of its entry axis (the
    // near plane it crosses last); one that starts inside has none behind it.
    var face = -safe_norm(dir);
    if (entry > 0.0) {
        let lo = vec3<f32>(u.origin.xyz);
        let hi = lo + vec3<f32>(u.dims.xyz);
        var best = -1e30;
        for (var axis = 0; axis < 3; axis++) {
            if (abs(dir[axis]) < 1e-8) { continue; }
            var near = hi[axis];
            if (dir[axis] > 0.0) { near = lo[axis]; }
            let t = (near - origin_in[axis]) / dir[axis];
            if (t > best) {
                best = t;
                face = select(vec3<f32>(0.0), -sign(dir), only(axis));
            }
        }
    }
    let origin = origin_in + dir * entry;
    var cell = vec3<i32>(floor(origin));
    let step = vec3<i32>(select(vec3<i32>(-1), vec3<i32>(1), dir >= vec3<f32>(0.0)));
    let delta = vec3<f32>(
        select(1.0 / abs(dir.x), 1e30, abs(dir.x) < 1e-8),
        select(1.0 / abs(dir.y), 1e30, abs(dir.y) < 1e-8),
        select(1.0 / abs(dir.z), 1e30, abs(dir.z) < 1e-8),
    );
    let start = vec3<f32>(select(cell, cell + vec3<i32>(1), step > vec3<i32>(0)));
    var tmax = select((start - origin) / dir, vec3<f32>(1e30), abs(dir) < vec3<f32>(1e-8));
    var normal = face;
    let first = slot_at(cell);
    // A ray that starts in glass is inside that glass body: it goes on
    // through cells of the same slot and stops where it leaves them. One
    // that enters the box onto glass is entering it.
    var inside = 0u;
    if (entry <= 0.0 && is_glass(first)) {
        inside = first;
    } else if (first != 0u) {
        *t_out = entry;
        var hit: Hit;
        hit.found = true;
        hit.slot = first;
        hit.normal = face;
        hit.point = vec3<f32>(cell) + vec3<f32>(0.5) + face * 0.5;
        hit.at = origin;
        return hit;
    }
    // By then the ray has left the grid.
    let most = i32(u.dims.x + u.dims.y + u.dims.z) + 3;
    for (var n = 0; n < most; n++) {
        var axis = 0;
        if (tmax.y <= tmax.x && tmax.y <= tmax.z) { axis = 1; }
        if (tmax.z <= tmax.x && tmax.z <= tmax.y) { axis = 2; }
        let along = only(axis);
        cell = select(cell, cell + step, along);
        let entered = entry + tmax[axis];
        tmax = select(tmax, tmax + delta, along);
        normal = select(vec3<f32>(0.0), -vec3<f32>(step), along);
        if (cell[axis] < u.origin[axis] - 1 || cell[axis] > u.origin[axis] + i32(u.dims[axis])) {
            return miss;
        }
        let slot = slot_at(cell);
        if (inside != 0u && slot == inside) { continue; }
        if (slot != 0u) {
            *t_out = entered;
            var hit: Hit;
            hit.found = true;
            hit.slot = slot;
            hit.normal = normal;
            hit.point = vec3<f32>(cell) + vec3<f32>(0.5) + normal * 0.5;
            hit.at = origin + dir * (entered - entry);
            return hit;
        }
        if (inside != 0u) {
            // Leaving the glass into air: the face of the last glass cell,
            // its normal out of the glass.
            let last = select(cell, cell - step, along);
            *t_out = entered;
            var hit: Hit;
            hit.found = true;
            hit.slot = inside;
            hit.normal = -normal;
            hit.point = vec3<f32>(last) + vec3<f32>(0.5) - normal * 0.5;
            hit.at = origin + dir * (entered - entry);
            return hit;
        }
    }
    return miss;
}

fn safe_inv(v: f32) -> f32 {
    if (abs(v) < 1e-12) {
        return select(1e12, -1e12, v < 0.0);
    }
    return 1.0 / v;
}

fn node_hit(origin: vec3<f32>, inv: vec3<f32>, lo: vec3<f32>, hi: vec3<f32>, limit: f32) -> bool {
    let a = (lo - origin) * inv;
    let b = (hi - origin) * inv;
    let t0 = max(max(max(min(a.x, b.x), min(a.y, b.y)), min(a.z, b.z)), 0.0);
    let t1 = min(min(min(max(a.x, b.x), max(a.y, b.y)), max(a.z, b.z)), limit);
    return t0 <= t1;
}

const BOX_MIN_T: f32 = 1e-4;

// The nearest strand box closer than `limit`, as the CPU tracer's
// `Boxes::hit`: the hit carries the distance in its point's x.
fn strand_hit(origin: vec3<f32>, dir: vec3<f32>, limit: f32) -> Hit {
    var best: Hit;
    best.found = false;
    best.slot = 0u;
    best.point = vec3<f32>(limit, 0.0, 0.0);
    best.normal = vec3<f32>(0.0, 0.0, 1.0);
    best.at = origin;
    if (u.dims.w == 0u) { return best; }
    let inv = vec3<f32>(safe_inv(dir.x), safe_inv(dir.y), safe_inv(dir.z));
    var nearest = limit;
    var stack: array<u32, 64>;
    var top = 1u;
    stack[0] = 0u;
    let base = u32(u.origin.w);
    loop {
        if (top == 0u) { break; }
        top = top - 1u;
        let index = stack[top];
        let a = strands[index * 2u];
        let b = strands[index * 2u + 1u];
        let low = bitcast<vec3<f32>>(a.xyz);
        let high = bitcast<vec3<f32>>(b.xyz);
        if (!node_hit(origin, inv, low, high, nearest)) { continue; }
        let first = a.w;
        let count = b.w;
        if (count == 0u) {
            if (top + 2u > 64u) { continue; }
            stack[top] = first;
            stack[top + 1u] = first + 1u;
            top = top + 2u;
            continue;
        }
        for (var k = 0u; k < count; k++) {
            let at = base + (first + k) * 4u;
            var near = -1e30;
            var far = 1e30;
            var near_axis = 0;
            var far_axis = 0;
            var near_sign = 1.0;
            var far_sign = 1.0;
            var missed = false;
            for (var axis = 0; axis < 3; axis++) {
                let row = bitcast<vec4<f32>>(strands[at + u32(axis)]);
                let o = dot(row.xyz, origin) + row.w;
                let d = dot(row.xyz, dir);
                if (abs(d) < 1e-12) {
                    if (abs(o) > 1.0) { missed = true; }
                    continue;
                }
                let t0 = (-1.0 - o) / d;
                let t1 = (1.0 - o) / d;
                var enter = t1;
                var leave = t0;
                var enter_sign = 1.0;
                if (t0 < t1) {
                    enter = t0;
                    leave = t1;
                    enter_sign = -1.0;
                }
                if (enter > near) {
                    near = enter;
                    near_axis = axis;
                    near_sign = enter_sign;
                }
                if (leave < far) {
                    far = leave;
                    far_axis = axis;
                    far_sign = -enter_sign;
                }
            }
            if (missed || near > far || far < 0.0) { continue; }
            var t = far;
            var axis = far_axis;
            var sign = far_sign;
            if (near >= 0.0) {
                t = near;
                axis = near_axis;
                sign = near_sign;
            }
            if (t >= BOX_MIN_T && t < nearest) {
                nearest = t;
                best.found = true;
                best.slot = strands[at + 3u].x;
                let row = bitcast<vec3<f32>>(strands[at + u32(axis)].xyz);
                best.normal = safe_norm(row * sign);
                best.point = vec3<f32>(t, 0.0, 0.0);
            }
        }
    }
    return best;
}

// The first cell or strand box along a ray.
fn march(origin: vec3<f32>, dir: vec3<f32>) -> Hit {
    var limit = 1e30;
    var hit = march_grid(origin, dir, &limit);
    if (!hit.found) { limit = 1e30; }
    let boxed = strand_hit(origin, dir, limit);
    if (boxed.found) {
        hit.found = true;
        hit.slot = boxed.slot;
        hit.normal = boxed.normal;
        hit.point = origin + dir * boxed.point.x;
        hit.at = hit.point;
    }
    return hit;
}

// A point just off a face at `at`, on the side `dir` goes to, taken along
// the face normal so a grazing ray still starts in the right cell.
fn leave(at: vec3<f32>, normal: vec3<f32>, dir: vec3<f32>) -> vec3<f32> {
    var side = 1.0;
    if (dot(dir, normal) < 0.0) { side = -1.0; }
    return at + normal * (2e-3 * side) + dir * 1e-3;
}

// The colour a glass body passes on, once per body a ray enters (shade.rs
// glass_filter): absorption mixes the colour toward white by transparency;
// probabilistic glass is a filter of its colour, and a shadow ray gets only
// the transparency share through.
fn glass_filter(mat: Material, alb: vec3<f32>, shadow: bool) -> vec3<f32> {
    let transparency = clamp(mat.transparency, 0.0, 1.0);
    if ((u.misc1.x & 32u) != 0u) { return mix(alb, vec3<f32>(1.0), transparency); }
    if (shadow) { return alb * transparency; }
    return alb;
}

const SHADOW_CROSSINGS: i32 = 16;

// The light a shadow ray carries over max_dist: none behind an opaque cell,
// tinted straight through every glass body it passes (world.rs
// transmittance).
fn transmittance(origin: vec3<f32>, dir: vec3<f32>, max_dist: f32) -> vec3<f32> {
    var through = vec3<f32>(1.0);
    var start = origin + dir * 0.002;
    for (var n = 0; n < SHADOW_CROSSINGS; n++) {
        let hit = march(start, dir);
        if (!hit.found || dot(hit.at - origin, dir) >= max_dist) { return through; }
        let slot = min(hit.slot, 255u);
        let mat = materials[slot];
        if (mat.ty != 3u) { return vec3<f32>(0.0); }
        if (dot(dir, hit.normal) < 0.0) {
            through = through * glass_filter(mat, palette[slot].xyz, true);
        }
        start = leave(hit.at, hit.normal, dir);
    }
    return vec3<f32>(0.0);
}

fn schlick(cos_t: f32, ior: f32) -> f32 {
    // Not pow: its base may not be negative.
    let q = (1.0 - ior) / (1.0 + ior);
    let r0 = q * q;
    return r0 + (1.0 - r0) * pow(1.0 - clamp(cos_t, 0.0, 1.0), 5.0);
}

fn refract_dir(dir: vec3<f32>, n: vec3<f32>, eta: f32) -> vec4<f32> {
    let cos_i = clamp(dot(-dir, n), -1.0, 1.0);
    let sin2_t = eta * eta * (1.0 - cos_i * cos_i);
    if (sin2_t > 1.0) { return vec4<f32>(0.0); }
    return vec4<f32>(safe_norm(dir * eta + n * (eta * cos_i - sqrt(1.0 - sin2_t))), 1.0);
}

const GUIDE_CROSSINGS: i32 = 8;

// The denoiser guides of a camera ray (shade.rs guides_of): smooth glass is
// looked through, so the guides are those of what its refracted ray meets,
// times the glass filter. Returns albedo in xyz; the normal goes to *normal.
fn guides_of(first: Hit, dir_in: vec3<f32>, normal_out: ptr<function, vec3<f32>>) -> vec3<f32> {
    var hit = first;
    var dir = dir_in;
    var tint = vec3<f32>(1.0);
    for (var n = 0; n < GUIDE_CROSSINGS; n++) {
        let slot = min(hit.slot, 255u);
        let mat = materials[slot];
        let alb = palette[slot].xyz;
        if (mat.ty != 3u || mat.roughness > 0.02) {
            *normal_out = hit.normal;
            return tint * alb;
        }
        let entering = dot(dir, hit.normal) < 0.0;
        let ior = clamp(mat.ior, 1.0, 3.0);
        var nn = hit.normal;
        var eta = 1.0 / ior;
        if (!entering) {
            nn = -hit.normal;
            eta = ior;
        }
        var onward = vec4<f32>(dir, 1.0);
        if ((u.misc1.x & 32u) == 0u) { onward = refract_dir(dir, nn, eta); }
        if (onward.w == 0.0) {
            *normal_out = hit.normal;
            return tint * alb;
        }
        if (entering) { tint = tint * glass_filter(mat, alb, false); }
        let after = march(leave(hit.at, hit.normal, onward.xyz), onward.xyz);
        if (!after.found) {
            *normal_out = vec3<f32>(0.0);
            return vec3<f32>(0.0);
        }
        hit = after;
        dir = onward.xyz;
    }
    *normal_out = hit.normal;
    return tint * palette[min(hit.slot, 255u)].xyz;
}

const EARTH_RADIUS: f32 = 6371000.0;
const ATMOSPHERE_TOP: f32 = 6471000.0;
const RAYLEIGH_SIGMA: vec3<f32> = vec3<f32>(5.802e-6, 13.558e-6, 33.1e-6);
const MIE_SCATTER: f32 = 3.996e-6;
const MIE_ABSORB: f32 = 4.4e-6;
const RAYLEIGH_SCALE: f32 = 8000.0;
const MIE_SCALE: f32 = 1200.0;
const MIE_G: f32 = 0.76;
const SKY_VIEW_SAMPLES: i32 = 32;
const SKY_SUN_SAMPLES: i32 = 8;

fn ray_outer_sphere(point: vec3<f32>, dir: vec3<f32>, radius: f32) -> f32 {
    let b = dot(point, dir);
    let c = dot(point, point) - radius * radius;
    let disc = b * b - c;
    if (disc < 0.0) { return -1.0; }
    return -b + sqrt(disc);
}

fn atmosphere_altitude(point: vec3<f32>) -> f32 {
    let r2 = dot(point, point);
    return (r2 - EARTH_RADIUS * EARTH_RADIUS) / (sqrt(r2) + EARTH_RADIUS);
}

fn atmosphere_transmittance(point: vec3<f32>, omega: vec3<f32>) -> vec3<f32> {
    let t_top = ray_outer_sphere(point, omega, ATMOSPHERE_TOP);
    if (t_top <= 0.0) { return vec3<f32>(0.0); }
    let t_ground = ray_outer_sphere(point, omega, EARTH_RADIUS);
    if (t_ground > 1.0 && t_ground < t_top) { return vec3<f32>(0.0); }
    let dt = t_top / f32(SKY_SUN_SAMPLES);
    var od_r = vec3<f32>(0.0);
    var od_m = 0.0;
    for (var i = 0; i < SKY_SUN_SAMPLES; i++) {
        let t = (f32(i) + 0.5) * dt;
        let height = max(atmosphere_altitude(point + omega * t), 0.0);
        od_r = od_r + RAYLEIGH_SIGMA * exp(-height / RAYLEIGH_SCALE) * dt;
        od_m = od_m + (MIE_SCATTER + MIE_ABSORB) * exp(-height / MIE_SCALE) * dt;
    }
    return exp(-od_r - vec3<f32>(od_m));
}

const SKY_SUN_IRRADIANCE: f32 = 10.0;
const GROUND: vec3<f32> = vec3<f32>(0.28, 0.26, 0.24);
const HORIZON_WHITE: vec3<f32> = vec3<f32>(0.75, 0.78, 0.82);

fn nishita_sky(view_in: vec3<f32>, sun_in: vec3<f32>, sun_irr: vec3<f32>) -> vec3<f32> {
    let view = safe_norm(view_in);
    let sun = safe_norm(sun_in);
    let origin = vec3<f32>(0.0, 0.0, EARTH_RADIUS);
    let t_top = ray_outer_sphere(origin, view, ATMOSPHERE_TOP);
    if (t_top <= 0.0) { return vec3<f32>(0.0); }
    let cos_theta = dot(view, sun);
    let cos2 = cos_theta * cos_theta;
    let phase_r = (3.0 / 16.0) * 0.31830988618 * (1.0 + cos2);
    let g2 = MIE_G * MIE_G;
    let phase_m = (3.0 * 0.125 * 0.31830988618) * (1.0 - g2) * (1.0 + cos2)
        / ((2.0 + g2) * pow(1.0 + g2 - 2.0 * MIE_G * cos_theta, 1.5));
    let dt = t_top / f32(SKY_VIEW_SAMPLES);
    var luminance = vec3<f32>(0.0);
    var view_t = vec3<f32>(1.0);
    for (var i = 0; i < SKY_VIEW_SAMPLES; i++) {
        let t = (f32(i) + 0.5) * dt;
        let sample = origin + view * t;
        let height = max(atmosphere_altitude(sample), 0.0);
        let density_r = exp(-height / RAYLEIGH_SCALE);
        let density_m = exp(-height / MIE_SCALE);
        let to_sun = atmosphere_transmittance(sample, sun);
        let scatter = RAYLEIGH_SIGMA * density_r * phase_r + vec3<f32>(MIE_SCATTER * density_m * phase_m);
        luminance = luminance + view_t * scatter * to_sun * sun_irr * dt;
        let ext = RAYLEIGH_SIGMA * density_r + vec3<f32>((MIE_SCATTER + MIE_ABSORB) * density_m);
        view_t = view_t * exp(-ext * dt);
    }
    return luminance;
}

// Same as shade.rs `atmospheric_sky`.
fn atmospheric_sky(dir: vec3<f32>) -> vec3<f32> {
    let irradiance = u.sun_color.xyz * (SKY_SUN_IRRADIANCE * max(u.cam.z, 0.0));
    if (dir.z >= 0.0) { return nishita_sky(dir, u.sun_dir.xyz, irradiance); }
    var flat = vec3<f32>(dir.x, dir.y, 0.0);
    if (dot(flat, flat) > 1.0e-8) { flat = normalize(flat); } else { flat = vec3<f32>(1.0, 0.0, 0.0); }
    let horizon = nishita_sky(flat, u.sun_dir.xyz, irradiance);
    let level = (horizon.x + horizon.y + horizon.z)
        / (HORIZON_WHITE.x + HORIZON_WHITE.y + HORIZON_WHITE.z);
    return mix(GROUND * level, horizon, exp(dir.z * 8.0));
}

fn ggx_sample_vndf(n: vec3<f32>, view: vec3<f32>, roughness: f32, rng: ptr<function, Rng>) -> vec3<f32> {
    let a = roughness * roughness;
    var helper = vec3<f32>(1.0, 0.0, 0.0);
    if (abs(n.x) > 0.5) { helper = vec3<f32>(0.0, 1.0, 0.0); }
    let t1 = safe_norm(cross(n, helper));
    let t2 = cross(n, t1);
    let ve = vec3<f32>(dot(view, t1), dot(view, t2), dot(view, n));
    let vh = safe_norm(vec3<f32>(a * ve.x, a * ve.y, ve.z));
    let lensq = vh.x * vh.x + vh.y * vh.y;
    var basis = vec3<f32>(1.0, 0.0, 0.0);
    if (lensq > 0.0) { basis = vec3<f32>(-vh.y, vh.x, 0.0) / sqrt(lensq); }
    let side = cross(vh, basis);
    let r2 = rnd2(rng);
    let radius = sqrt(r2.x);
    let phi = 6.2831853 * r2.y;
    let p1 = radius * cos(phi);
    var p2 = radius * sin(phi);
    let cap = 0.5 * (1.0 + vh.z);
    p2 = (1.0 - cap) * sqrt(max(0.0, 1.0 - p1 * p1)) + cap * p2;
    let nh = basis * p1 + side * p2 + vh * sqrt(max(0.0, 1.0 - p1 * p1 - p2 * p2));
    let ne = safe_norm(vec3<f32>(a * nh.x, a * nh.y, max(0.0, nh.z)));
    return safe_norm(t1 * ne.x + t2 * ne.y + n * ne.z);
}

fn sky(dir_in: vec3<f32>, include_sun: bool) -> vec3<f32> {
    let dir = safe_norm(dir_in);
    var color: vec3<f32>;
    if ((u.misc1.x & 8u) != 0u) {
        color = atmospheric_sky(dir);
    } else {
        let up = clamp(dir.z, -1.0, 1.0);
        let horizon = exp(-abs(up) * u.cam.w);
        let zenith = vec3<f32>(0.55, 0.62, 0.72);
        var base = mix(GROUND, HORIZON_WHITE, horizon);
        if (up >= 0.0) { base = mix(zenith, HORIZON_WHITE, horizon); }
        color = base * u.cam.z;
    }
    if (include_sun && dot(dir, u.sun_dir.xyz) >= u.tone.x) {
        color = color + u.sun_color.xyz * u.sun_color.w;
    }
    return color;
}

fn cosine(normal: vec3<f32>, rng: ptr<function, Rng>) -> vec3<f32> {
    let r2 = rnd2(rng);
    let u1 = max(r2.x, 1e-6);
    let u2 = r2.y;
    let r = sqrt(u1);
    let phi = 6.2831853 * u2;
    let local = vec3<f32>(r * cos(phi), r * sin(phi), sqrt(1.0 - u1));
    var tangent = safe_norm(cross(normal, vec3<f32>(0.0, 0.0, 1.0)));
    if (abs(normal.z) >= 0.9) {
        tangent = safe_norm(cross(normal, vec3<f32>(1.0, 0.0, 0.0)));
    }
    let bitangent = cross(normal, tangent);
    return safe_norm(tangent * local.x + bitangent * local.y + normal * local.z);
}

fn reflect_dir(incoming: vec3<f32>, normal: vec3<f32>) -> vec3<f32> {
    return safe_norm(incoming - normal * (2.0 * dot(incoming, normal)));
}

// `trace::shade::clamp_light`: the light a vertex adds, as the pixel sees
// it (`contrib`, throughput already applied), scaled so its luminance is at
// most the direct limit on the camera ray's hit and the indirect one after.
fn clamp_light(contrib: vec3<f32>, bounce: u32) -> vec3<f32> {
    var limit = u.clamp.y;
    if (bounce == 0u) { limit = u.clamp.x; }
    if (limit <= 0.0) { return contrib; }
    let lum = dot(contrib, vec3<f32>(0.2126, 0.7152, 0.0722));
    if (lum <= limit) { return contrib; }
    return contrib * (limit / lum);
}

// `state::camera_up`: +Z with a lean that fades in near the poles, so the
// view does not roll there. Keep the two in step.
fn camera_up(forward: vec3<f32>) -> vec3<f32> {
    let toward_eye = -forward;
    let pitch = asin(clamp(toward_eye.z, -1.0, 1.0));
    let lean = -0.05 * tanh(pitch * 8.0);
    var flat = vec2<f32>(0.0, -1.0);
    let heading = toward_eye.xy;
    if (dot(heading, heading) > 1e-12) { flat = normalize(heading); }
    return vec3<f32>(flat * lean, 1.0);
}

// From the eye through a random point of the pixel, not normalised: it goes
// one unit forward, so times the target's distance it ends on the target's
// plane.
fn primary_dir(px: vec2<u32>, rng: ptr<function, Rng>) -> vec3<f32> {
    let forward = safe_norm(u.aim.xyz - u.eye.xyz);
    let world_up = camera_up(forward);
    let right = safe_norm(cross(forward, world_up));
    let up = safe_norm(cross(right, forward));
    let aspect = f32(u.misc0.x) / max(f32(u.misc0.y), 1.0);
    let tan_y = tan(radians(50.0) * 0.5);
    let jitter = rnd2(rng) - vec2<f32>(0.5);
    let jx = jitter.x;
    let jy = jitter.y;
    let uu = ((f32(px.x) + 0.5 + jx) / f32(u.misc0.x)) * 2.0 - 1.0;
    let vv = 1.0 - ((f32(px.y) + 0.5 + jy) / f32(u.misc0.y)) * 2.0;
    return forward + right * (uu * aspect * tan_y) + up * (vv * tan_y);
}

fn lens_origin(eye: vec3<f32>, rng: ptr<function, Rng>) -> vec3<f32> {
    if (u.cam.x <= 0.0) { return eye; }
    let forward = safe_norm(u.aim.xyz - u.eye.xyz);
    let world_up = camera_up(forward);
    let right = safe_norm(cross(forward, world_up));
    let up = safe_norm(cross(right, forward));
    let r2 = rnd2(rng);
    let radius = sqrt(u.cam.x) * 0.05 * sqrt(r2.x);
    let angle = r2.y * 6.2831853;
    return eye + right * (cos(angle) * radius) + up * (sin(angle) * radius);
}

// A point on a light's unit face, a hair inside its edges
// (shade.rs light_point).
fn light_point(light: Light, rng: ptr<function, Rng>) -> vec3<f32> {
    let r = rnd2(rng);
    let n = light.normal.xyz;
    var a = vec3<f32>(1.0, 0.0, 0.0);
    var b = vec3<f32>(0.0, 1.0, 0.0);
    if (n.x != 0.0) {
        a = vec3<f32>(0.0, 1.0, 0.0);
        b = vec3<f32>(0.0, 0.0, 1.0);
    } else if (n.y != 0.0) {
        a = vec3<f32>(0.0, 0.0, 1.0);
        b = vec3<f32>(1.0, 0.0, 0.0);
    }
    return light.point.xyz + a * ((r.x - 0.5) * 0.98) + b * ((r.y - 0.5) * 0.98);
}

// shade.rs nee: a face picked uniformly or by power and a point on it,
// divided by the chance of that pick; with ris > 1 one of that many
// candidates kept by its unshadowed contribution. Lambertian: albedo / pi.
fn nee(hit: Hit, albedo: vec3<f32>, rng: ptr<function, Rng>) -> vec3<f32> {
    let count = u.misc1.z;
    if (count == 0u) { return vec3<f32>(0.0); }
    let candidates = max(u.misc1.y, 1u);
    var chosen = 0u;
    var chosen_point = vec3<f32>(0.0);
    var chosen_target = 0.0;
    var total = 0.0;
    var have = false;
    let sum = max(lights[count - 1u].normal.w, 1e-6);
    for (var n = 0u; n < candidates; n++) {
        let pick = rnd(rng);
        var index = u32(pick * f32(count)) % count;
        var chance = 1.0 / f32(count);
        if ((u.misc1.x & 16u) != 0u && count > 1u) {
            // normal.w is the running power: the first light whose running
            // power reaches the pick is found by halving.
            let power = pick * sum;
            var lo = 0u;
            var hi = count - 1u;
            while (lo < hi) {
                let mid = (lo + hi) / 2u;
                if (lights[mid].normal.w >= power) { hi = mid; } else { lo = mid + 1u; }
            }
            index = lo;
            chance = lights[index].radiance.w / sum;
        }
        let light = lights[index];
        let point = light_point(light, rng);
        let to = point - hit.point;
        let dist2 = max(dot(to, to), 1e-4);
        let wi = to / sqrt(dist2);
        let cos_l = max(dot(light.normal.xyz, -wi), 0.0);
        let cos_h = max(dot(hit.normal, wi), 0.0);
        let goal = light.radiance.w * cos_l * cos_h / dist2;
        let weight = goal / max(chance, 1e-12);
        total = total + weight;
        let keep = rnd(rng);
        if (weight > 0.0 && keep * total <= weight) {
            chosen = index;
            chosen_point = point;
            chosen_target = goal;
            have = true;
        }
    }
    if (!have) { return vec3<f32>(0.0); }
    let light = lights[chosen];
    let to = chosen_point - hit.point;
    let dist = max(length(to), 1e-3);
    let wi = to / dist;
    let through = transmittance(hit.point, wi, dist - 0.02);
    if (all(through == vec3<f32>(0.0))) { return vec3<f32>(0.0); }
    let cos_l = max(dot(light.normal.xyz, -wi), 0.0);
    let cos_h = max(dot(hit.normal, wi), 0.0);
    let unshadowed = albedo * light.radiance.xyz * (cos_l * cos_h / (dist * dist) * 0.31830988618);
    return unshadowed * through * (total / (f32(candidates) * max(chosen_target, 1e-12)));
}

// Where a parallel camera ray starts: on its own line, one cell before the box
// of the cells and strands (world.rs World::before).
fn before_model(origin: vec3<f32>, dir: vec3<f32>) -> vec3<f32> {
    var low = vec3<f32>(u.origin.xyz);
    var high = low + vec3<f32>(u.dims.xyz);
    if (u.dims.w != 0u) {
        // The bounds of the BVH's root.
        low = min(low, bitcast<vec3<f32>>(strands[0].xyz));
        high = max(high, bitcast<vec3<f32>>(strands[1].xyz));
    }
    let nearest = select(high, low, dir > vec3<f32>(0.0));
    return origin + dir * (dot(nearest - origin, dir) - 1.0);
}

fn trace_sample(px: vec2<u32>, sample_i: u32) -> Sample {
    var rng = sampler(px.x, px.y, sample_i);
    let toward = primary_dir(px, &rng);
    var dir = safe_norm(toward);
    var origin = u.eye.xyz;
    // Orthographic: along the view, through the point where the perspective
    // ray meets the target's plane (shade.rs ortho_primary).
    let parallel = (u.misc1.x & 256u) != 0u;
    if (parallel) {
        let view = u.aim.xyz - origin;
        origin = origin + toward * length(view) - view;
        dir = safe_norm(view);
    }
    if (u.cam.x > 0.0) {
        let lens = lens_origin(origin, &rng);
        let focus = origin + dir * max(u.cam.y, 0.05);
        origin = lens;
        dir = safe_norm(focus - lens);
    }
    if (parallel) { origin = before_model(origin, dir); }
    var throughput = vec3<f32>(1.0);
    var color = vec3<f32>(0.0);
    var albedo = vec3<f32>(0.0);
    var normal = vec3<f32>(0.0);
    var primary_hit = 1.0;
    let bounces = u.misc0.w;
    let gi = (u.misc1.x & 1u) != 0u;
    // Whether the ray was sent by a diffuse bounce, whose hit already
    // sampled the lights: an emissive cell it meets is not counted again.
    // Seen in a mirror or through glass it is.
    var after_diffuse = false;
    for (var bounce = 0u; bounce <= bounces; bounce++) {
        let hit = march(origin, dir);
        if (!hit.found) {
            // With a background a camera ray that misses carries nothing;
            // display_main lays the background under the model by coverage.
            if (bounce == 0u && (u.misc1.x & 64u) != 0u) {
                primary_hit = 0.0;
                break;
            }
            color = color + clamp_light(throughput * sky(dir, bounce == 0u), bounce);
            break;
        }
        let slot = min(hit.slot, 255u);
        if (bounce == 0u) {
            albedo = guides_of(hit, dir, &normal);
        }
        let mat = materials[slot];
        let alb = palette[slot].xyz;
        if (mat.ty == 2u) {
            // trace::EMISSION_SCALE.
            var emitted = alb * mat.emission * f32(mat.emission_power) * 20.0;
            if (bounce > 0u && gi && after_diffuse) { emitted = vec3<f32>(0.0); }
            color = color + clamp_light(throughput * emitted, bounce);
            break;
        }
        if (mat.ty == 1u && mat.metallic > 0.0 && rnd(&rng) < clamp(mat.metallic, 0.0, 1.0)) {
            if (bounce == bounces) { break; }
            let facet = ggx_sample_vndf(hit.normal, -dir, clamp(mat.roughness, 0.0, 1.0), &rng);
            let wi = reflect_dir(dir, facet);
            if (dot(wi, hit.normal) <= 0.0) { break; }
            throughput = throughput * alb;
            origin = hit.point + wi * 0.001;
            dir = wi;
            after_diffuse = false;
            continue;
        }
        let entering = dot(dir, hit.normal) < 0.0;
        // Probabilistic glass is its diffuse surface with chance
        // 1 - transparency where a ray meets it from outside.
        var glass_surface = mat.ty == 3u;
        if (glass_surface && (u.misc1.x & 32u) == 0u && entering
            && rnd(&rng) >= clamp(mat.transparency, 0.0, 1.0)) {
            glass_surface = false;
        }
        if (glass_surface) {
            if (bounce == bounces) { break; }
            after_diffuse = false;
            let tint = glass_filter(mat, alb, false);
            if ((u.misc1.x & 32u) != 0u) {
                if (entering) { throughput = throughput * tint; }
                origin = leave(hit.at, hit.normal, dir);
                continue;
            }
            // shade.rs glass_bounce: Fresnel reflection, or refraction
            // tinted by the filter where the ray goes into the glass.
            let ior = clamp(mat.ior, 1.0, 3.0);
            var n = hit.normal;
            var eta = 1.0 / ior;
            if (!entering) {
                n = -hit.normal;
                eta = ior;
            }
            if (mat.roughness > 0.02) {
                n = ggx_sample_vndf(n, -dir, clamp(mat.roughness, 0.0, 1.0), &rng);
            }
            let reflected = reflect_dir(dir, n);
            let choice = rnd(&rng);
            let refracted = refract_dir(dir, n, eta);
            var wi = reflected;
            if (refracted.w != 0.0) {
                var cos_air = dot(-dir, n);
                if (!entering) { cos_air = abs(dot(refracted.xyz, n)); }
                let crosses = dot(refracted.xyz, hit.normal) * dot(dir, hit.normal) > 0.0;
                if (choice >= schlick(cos_air, ior) && crosses) {
                    wi = refracted.xyz;
                    if (entering) { throughput = throughput * tint; }
                }
            }
            origin = leave(hit.at, hit.normal, wi);
            dir = wi;
            continue;
        }
        let sun = u.sun_dir.xyz;
        let ndotl = max(dot(hit.normal, sun), 0.0);
        var direct = vec3<f32>(0.0);
        if (ndotl > 0.0) {
            // Beside the sun by a hair (shade.rs beside_sun).
            let way = sun * vec3<f32>(1.0, 1.001, 1.002);
            direct = alb * u.sun_color.xyz * u.sun_color.w * ndotl * transmittance(hit.point, way, 1e20);
        }
        if (gi && bounce < bounces) {
            direct = direct + nee(hit, alb, &rng);
            color = color + clamp_light(throughput * direct, bounce);
            let wi = cosine(hit.normal, &rng);
            throughput = throughput * alb;
            origin = hit.point + wi * 0.001;
            dir = wi;
            after_diffuse = true;
        } else {
            direct = direct + alb * sky(hit.normal, false) * 0.35;
            color = color + clamp_light(throughput * direct, bounce);
            break;
        }
    }
    var out: Sample;
    out.color = color;
    out.albedo = albedo;
    out.normal = normal;
    out.hit = primary_hit;
    return out;
}

fn display_of(sum: vec3<f32>, shown: vec3<f32>, color: vec3<f32>, sample_i: u32) -> vec3<f32> {
    let n = f32(sample_i + 1u);
    let weight = max(1.0 / n, u.tone.z);
    var blended = color;
    if (sample_i != 0u) { blended = mix(shown, color, weight); }
    if (u.tone.z <= 0.0) { return sum / n; }
    return blended;
}

@compute @workgroup_size(8, 8)
fn trace_main(@builtin(global_invocation_id) band_id: vec3<u32>) {
    let id = vec3<u32>(band_id.x, band_id.y + u.band.x, band_id.z);
    if (id.x >= u.misc0.x || id.y >= u.misc0.y) { return; }
    let i = id.x + u.misc0.x * id.y;
    let adaptive = (u.misc1.x & 128u) != 0u;
    var half = vec4<f32>(0.0);
    if (adaptive && u.misc0.z > 0u) {
        // A pixel adaptive sampling stopped keeps what it has.
        if (adapt.px[i].stop.x != 0u) { return; }
        half = adapt.px[i].half;
    }
    var sum = pixels[i].sum.xyz;
    var shown = pixels[i].shown.xyz;
    var albedo = pixels[i].albedo.xyz;
    var normal = pixels[i].normal.xyz;
    var aux_albedo = pixels[i].aux_albedo.xyz;
    var aux_normal = pixels[i].aux_normal.xyz;
    var hits = pixels[i].sum.w;
    let batch = u.misc1.w;
    for (var s = 0u; s < batch; s++) {
        let sample_i = u.misc0.z + s;
        let sample = trace_sample(id.xy, sample_i);
        if (sample_i == 0u) {
            sum = sample.color;
            shown = sample.color;
            albedo = sample.albedo;
            normal = sample.normal;
            aux_albedo = sample.albedo;
            aux_normal = sample.normal;
            hits = sample.hit;
        } else {
            sum = sum + sample.color;
            shown = display_of(sum, shown, sample.color, sample_i);
            aux_albedo = aux_albedo + sample.albedo;
            aux_normal = aux_normal + sample.normal;
            hits = hits + sample.hit;
            if ((sample_i & 1u) == 1u) {
                half = half + vec4<f32>(sample.color, sample.hit);
            }
        }
    }
    // sum.w counts the camera samples that hit a cell, shown.w is their
    // share of the samples so far (the coverage), albedo.w the samples.
    let traced = f32(u.misc0.z + batch);
    pixels[i].sum = vec4<f32>(sum, hits);
    pixels[i].shown = vec4<f32>(shown, hits / max(traced, 1.0));
    pixels[i].albedo = vec4<f32>(albedo, traced);
    pixels[i].normal = vec4<f32>(normal, 0.0);
    pixels[i].aux_albedo = vec4<f32>(aux_albedo, 0.0);
    pixels[i].aux_normal = vec4<f32>(aux_normal, 0.0);
    if (adaptive) {
        adapt.px[i].half = half;
        if (u.misc0.z == 0u) { adapt.px[i].stop = vec4<u32>(0u); }
    }
}

// Pixel j's samples after n were traced: the count it stopped at, or n.
fn adapt_count(j: u32, n: u32) -> u32 {
    let stop = adapt.px[j].stop.x;
    if (stop != 0u) { return stop; }
    return n;
}

// Pixel j's own convergence test, as src/trace/adaptive.rs `error`.
fn adapt_converged(j: u32, n: u32) -> bool {
    let count = adapt_count(j, n);
    let scale = 1.0 / f32(max(count, 1u));
    let all = pixels[j].sum.xyz * scale;
    let odd = 2.0 * adapt.px[j].half.xyz * scale;
    let gap = abs(all.x - odd.x) + abs(all.y - odd.y) + abs(all.z - odd.z);
    let intensity = max(all.x + all.y + all.z, 0.0);
    var error = gap / (1e-4 + sqrt(intensity));
    if ((u.misc1.x & 64u) != 0u) {
        error = error + abs(pixels[j].sum.w - 2.0 * adapt.px[j].half.w) * scale;
    }
    return error < u.adapt.x;
}

// After a batch at a check point: stop each pixel that converged with its
// eight neighbours (Cycles' x and y filter passes). A pixel's count is the
// same before and after a neighbour stops, so the order does not matter.
@compute @workgroup_size(8, 8)
fn adapt_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= u.misc0.x || id.y >= u.misc0.y) { return; }
    let i = id.x + u.misc0.x * id.y;
    if (adapt.px[i].stop.x != 0u) { return; }
    let n = u.misc0.z + u.misc1.w;
    let x = i32(id.x);
    let y = i32(id.y);
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let nx = x + dx;
            let ny = y + dy;
            if (nx < 0 || ny < 0 || nx >= i32(u.misc0.x) || ny >= i32(u.misc0.y)) { continue; }
            if (!adapt_converged(u32(nx) + u.misc0.x * u32(ny), n)) { return; }
        }
    }
    adapt.px[i].stop = vec4<u32>(n, 0u, 0u, 0u);
    atomicAdd(&adapt.stats[0], 1u);
    let old = atomicAdd(&adapt.stats[1], n);
    if (old > 0xffffffffu - n) { atomicAdd(&adapt.stats[2], 1u); }
}

fn aces(x: f32) -> f32 {
    let c = max(x, 0.0);
    return clamp((c * (2.51 * c + 0.03)) / (c * (2.43 * c + 0.59) + 0.14), 0.0, 1.0);
}

fn tonemap(color: vec3<f32>) -> vec3<f32> {
    if ((u.misc1.x & 2u) != 0u) {
        return vec3<f32>(aces(color.x), aces(color.y), aces(color.z));
    }
    return clamp(color, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn srgb_to_linear(c: f32) -> f32 {
    if (c <= 0.04045) { return c / 12.92; }
    return pow((c + 0.055) / 1.055, 2.4);
}

// The background of row y, mixed in sRGB from the top row to the bottom and
// rounded to a byte as the CPU's Background::row, then made linear for the
// sRGB target.
fn background_row(y: u32) -> vec3<f32> {
    var t = 0.0;
    if (u.misc0.y > 1u) { t = f32(y) / f32(u.misc0.y - 1u); }
    let s = round(mix(u.back_top.xyz, u.back_bottom.xyz, t) * 255.0) / 255.0;
    return vec3<f32>(srgb_to_linear(s.x), srgb_to_linear(s.y), srgb_to_linear(s.z));
}

// A pixel's model colour with a background: what the frame shows without
// one where every sample hit, and the mean of the hits on the rim.
fn covered(j: u32) -> vec3<f32> {
    if (pixels[j].shown.w >= 1.0) { return pixels[j].shown.xyz; }
    return pixels[j].sum.xyz / max(pixels[j].sum.w, 1.0);
}

fn display_backdrop(x: i32, y: i32, i: u32) {
    let width = i32(u.misc0.x);
    let height = i32(u.misc0.y);
    let cover = pixels[i].shown.w;
    let back = background_row(u32(y));
    if (cover <= 0.0) {
        textureStore(display_tex, vec2<i32>(x, y), vec4<f32>(back, 1.0));
        return;
    }
    var color = covered(i);
    if ((u.misc1.x & 4u) != 0u) {
        let base = pixels[i].albedo.xyz;
        var acc = vec3<f32>(0.0);
        var weight = 0.0;
        for (var dy = -1; dy <= 1; dy++) {
            for (var dx = -1; dx <= 1; dx++) {
                let nx = x + dx;
                let ny = y + dy;
                if (nx < 0 || ny < 0 || nx >= width || ny >= height) { continue; }
                let j = u32(nx) + u.misc0.x * u32(ny);
                let diff = base - pixels[j].albedo.xyz;
                let dist = sqrt(dot(diff, diff));
                // A neighbour counts by its coverage: the background adds nothing.
                let wgt = exp(-dist * 12.0) * pixels[j].shown.w;
                acc = acc + covered(j) * wgt;
                weight = weight + wgt;
            }
        }
        color = acc / max(weight, 1e-6);
    }
    let model = tonemap(color);
    textureStore(display_tex, vec2<i32>(x, y), vec4<f32>(mix(back, model, min(cover, 1.0)), 1.0));
}

@compute @workgroup_size(8, 8)
fn display_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let width = i32(u.misc0.x);
    let height = i32(u.misc0.y);
    if (id.x >= u.misc0.x || id.y >= u.misc0.y) { return; }
    let x = i32(id.x);
    let y = i32(id.y);
    let i = id.x + u.misc0.x * id.y;
    if ((u.misc1.x & 64u) != 0u) {
        display_backdrop(x, y, i);
        return;
    }
    var color = pixels[i].shown.xyz;
    if ((u.misc1.x & 4u) != 0u) {
        let base = pixels[i].albedo.xyz;
        var acc = vec3<f32>(0.0);
        var weight = 0.0;
        for (var dy = -1; dy <= 1; dy++) {
            for (var dx = -1; dx <= 1; dx++) {
                let nx = x + dx;
                let ny = y + dy;
                if (nx < 0 || ny < 0 || nx >= width || ny >= height) { continue; }
                let j = u32(nx) + u.misc0.x * u32(ny);
                let diff = base - pixels[j].albedo.xyz;
                let dist = sqrt(dot(diff, diff));
                let wgt = exp(-dist * 12.0);
                acc = acc + pixels[j].shown.xyz * wgt;
                weight = weight + wgt;
            }
        }
        color = acc / max(weight, 1e-6);
    }
    textureStore(display_tex, vec2<i32>(x, y), vec4<f32>(tonemap(color), 1.0));
}
