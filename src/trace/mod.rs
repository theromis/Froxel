//! CPU path tracer for Render mode.
//!
//! The window prefers the wgpu compute tracer. This CPU path is the fallback
//! when a scene does not fit in one grid, and it is what the tests run.
//! Atmospheric sky, metal, and glass match `trace.wgsl`. When Open Image
//! Denoise loads (`crate::denoise`), a finished frame is denoised by it.

use std::collections::{HashMap, HashSet};

use glam::Vec3;

use crate::state::{GlassMode, Material, MaterialType, Session};

const FOV_Y: f32 = 50.0_f32.to_radians();
/// Cells along a side of the largest grid that is packed for the GPU.
const MAX_SIDE: i32 = 4096;
/// The most cells a ray crosses. It has left any packed grid by then; only a
/// scene spread out farther than that loses its far end.
const MAX_STEPS: i32 = 3 * MAX_SIDE + 3;

#[derive(Clone)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub samples: u32,
    /// Next scanline of the sample being drawn. Wraps to zero when a sample finishes.
    row: u32,
    sum: Vec<[f32; 3]>,
    shown: Vec<[f32; 3]>,
    albedo: Vec<[f32; 3]>,
    /// First-hit geometric normal. Zero when the primary ray misses.
    normal: Vec<[f32; 3]>,
    /// First-hit albedo and normal summed over every sample, the
    /// antialiased guides Open Image Denoise wants (see [`Image::aux`]).
    aux_albedo: Vec<[f32; 3]>,
    aux_normal: Vec<[f32; 3]>,
    /// Camera samples that hit a cell, per pixel. Counted only with a
    /// background; without one every sample counts as a hit.
    hits: Vec<u32>,
    /// Adaptive sampling's half buffer and stopped pixels; `None` when
    /// every pixel takes every sample.
    adapt: Option<adaptive::State>,
}

impl Image {
    pub fn new(width: u32, height: u32) -> Self {
        let n = (width as usize) * (height as usize);
        Self {
            width,
            height,
            samples: 0,
            row: 0,
            sum: vec![[0.0; 3]; n],
            shown: vec![[0.0; 3]; n],
            albedo: vec![[0.0; 3]; n],
            normal: vec![[0.0; 3]; n],
            aux_albedo: vec![[0.0; 3]; n],
            aux_normal: vec![[0.0; 3]; n],
            hits: vec![0; n],
            adapt: None,
        }
    }

    /// A frame that samples adaptively with `settings`.
    pub fn adaptive(width: u32, height: u32, settings: Option<Adaptive>) -> Self {
        let mut image = Self::new(width, height);
        image.adapt = settings
            .map(|settings| adaptive::State::new(settings, (width as usize) * (height as usize)));
        image
    }

    /// Mean of the accumulated samples, each pixel over the samples it took.
    /// A finished frame has `samples` greater than zero.
    pub fn mean(&self) -> Vec<[f32; 3]> {
        (0..self.sum.len())
            .map(|i| scale(self.sum[i], 1.0 / self.samples_at(i).max(1) as f32))
            .collect()
    }

    /// Samples traced per pixel, on average: `samples` unless adaptive
    /// sampling stopped some pixels early.
    pub fn mean_samples(&self) -> f64 {
        let count = self.sum.len().max(1);
        let total: u64 = (0..self.sum.len())
            .map(|i| u64::from(self.samples_at(i)))
            .sum();
        total as f64 / count as f64
    }

    fn stopped(&self, i: usize) -> bool {
        self.adapt
            .as_ref()
            .is_some_and(|adapt| adapt.stopped[i] != 0)
    }

    /// Stop the pixels whose noise is under the threshold once `samples`
    /// is a check point below `cap`.
    fn converge(&mut self, cap: u32, backdrop: bool) {
        let traced = self.samples;
        let Some(adapt) = self.adapt.as_mut() else {
            return;
        };
        if self.row != 0 || !adapt.settings.checks_at(traced, cap) {
            return;
        }
        let threshold = adapt.settings.threshold;
        let (sum, hits, half) = (&self.sum, &self.hits, &adapt.half);
        adaptive::stop_converged(
            self.width as usize,
            self.height as usize,
            &mut adapt.stopped,
            traced,
            |i| {
                let half = half[i];
                adaptive::error(
                    sum[i],
                    [half[0], half[1], half[2]],
                    hits[i] as f32,
                    half[3],
                    traced,
                    backdrop,
                ) < threshold
            },
        );
    }

    pub fn albedo(&self) -> &[[f32; 3]] {
        &self.albedo
    }

    pub fn normal(&self) -> &[[f32; 3]] {
        &self.normal
    }

    /// The albedo and normal averaged over the samples that hit a cell, the
    /// same samples the colour (or, with a background, the hit mean) is
    /// averaged over: Open Image Denoise's guides. Zero where none hit.
    pub fn aux(&self) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
        let mean = |sums: &[[f32; 3]]| {
            sums.iter()
                .zip(&self.hits)
                .map(|(sum, &hits)| {
                    if hits == 0 {
                        [0.0; 3]
                    } else {
                        scale(*sum, 1.0 / hits as f32)
                    }
                })
                .collect()
        };
        (mean(&self.aux_albedo), mean(&self.aux_normal))
    }

    pub fn matches(&self, width: u32, height: u32) -> bool {
        self.width == width && self.height == height
    }
}

/// Changes when the picture must start over: voxels, camera, lights, materials, size.
pub fn frame_key(session: &Session, size: [u32; 2]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    let mix = |hash: &mut u64, bits: u64| {
        *hash ^= bits;
        *hash = hash.wrapping_mul(0x100000001b3);
    };
    mix(&mut hash, session.mesh_epoch);
    mix(&mut hash, size[0] as u64);
    mix(&mut hash, size[1] as u64);
    mix(&mut hash, session.yaw.to_bits() as u64);
    mix(&mut hash, session.pitch.to_bits() as u64);
    mix(&mut hash, session.distance.to_bits() as u64);
    mix(&mut hash, session.orthographic as u64);
    mix(&mut hash, session.target.x.to_bits() as u64);
    mix(&mut hash, session.target.y.to_bits() as u64);
    mix(&mut hash, session.target.z.to_bits() as u64);
    mix(&mut hash, session.max_bounces as u64);
    mix(&mut hash, session.stochastic_gi as u64);
    mix(&mut hash, session.aperture.to_bits() as u64);
    mix(&mut hash, session.focus_distance.to_bits() as u64);
    mix(&mut hash, session.sun_elevation.to_bits() as u64);
    mix(&mut hash, session.sun_azimuth.to_bits() as u64);
    mix(&mut hash, session.sun_disc.to_bits() as u64);
    mix(&mut hash, session.sun_intensity.to_bits() as u64);
    for channel in session.sun_color {
        mix(&mut hash, channel.to_bits() as u64);
    }
    mix(&mut hash, session.sky_intensity.to_bits() as u64);
    mix(&mut hash, session.horizon_softness.to_bits() as u64);
    mix(&mut hash, session.direct_clamp.to_bits() as u64);
    mix(&mut hash, session.indirect_clamp.to_bits() as u64);
    mix(&mut hash, session.ema_floor.to_bits() as u64);
    mix(&mut hash, session.render_seed as u64);
    mix(&mut hash, session.nee_ris as u64);
    mix(&mut hash, session.power_weighted_nee as u64);
    mix(&mut hash, session.atmospheric_sky as u64);
    mix(&mut hash, session.adaptive_sampling as u64);
    mix(&mut hash, session.noise_threshold.to_bits() as u64);
    // Bloom is drawn on the finished frame, so a change finishes it again.
    // A finished frame is denoised once: another denoiser or quality
    // starts it again, as bloom does.
    mix(&mut hash, session.denoise as u64);
    mix(&mut hash, session.denoiser as u64);
    mix(&mut hash, session.denoise_quality as u64);
    mix(&mut hash, session.bloom as u64);
    mix(&mut hash, session.bloom_threshold.to_bits() as u64);
    mix(&mut hash, session.bloom_intensity.to_bits() as u64);
    mix(&mut hash, session.bloom_radius.to_bits() as u64);
    mix(&mut hash, session.adaptive_min_samples as u64);
    mix(
        &mut hash,
        session
            .render_background
            .map_or(0, |background| background.key()),
    );
    mix(
        &mut hash,
        match session.glass_mode {
            GlassMode::Probabilistic => 0,
            GlassMode::Absorption => 1,
        },
    );
    for (slot, material) in session.materials.iter().enumerate() {
        mix(&mut hash, slot as u64);
        mix(
            &mut hash,
            match material.ty {
                MaterialType::Diffuse => 0,
                MaterialType::Metal => 1,
                MaterialType::Emissive => 2,
                MaterialType::Glass => 3,
            },
        );
        mix(&mut hash, material.roughness.to_bits() as u64);
        mix(&mut hash, material.metallic.to_bits() as u64);
        mix(&mut hash, material.emission.to_bits() as u64);
        mix(&mut hash, material.emission_power as u64);
        mix(&mut hash, material.transparency.to_bits() as u64);
        mix(&mut hash, material.ior.to_bits() as u64);
    }
    for rgba in &session.palette {
        mix(&mut hash, u32::from_le_bytes(*rgba) as u64);
    }
    hash
}

/// Voxels, materials, and palette. The camera is not part of it, so an orbit
/// does not rebuild the grid.
pub fn scene_key(session: &Session) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    let mix = |hash: &mut u64, bits: u64| {
        *hash ^= bits;
        *hash = hash.wrapping_mul(0x100000001b3);
    };
    mix(&mut hash, session.mesh_epoch);
    for (slot, material) in session.materials.iter().enumerate() {
        mix(&mut hash, slot as u64);
        mix(
            &mut hash,
            match material.ty {
                MaterialType::Diffuse => 0,
                MaterialType::Metal => 1,
                MaterialType::Emissive => 2,
                MaterialType::Glass => 3,
            },
        );
        mix(&mut hash, material.roughness.to_bits() as u64);
        mix(&mut hash, material.metallic.to_bits() as u64);
        mix(&mut hash, material.emission.to_bits() as u64);
        mix(&mut hash, material.emission_power as u64);
        mix(&mut hash, material.transparency.to_bits() as u64);
        mix(&mut hash, material.ior.to_bits() as u64);
    }
    for rgba in &session.palette {
        mix(&mut hash, u32::from_le_bytes(*rgba) as u64);
    }
    hash
}

struct World {
    grid: Grid,
    /// Strand boxes, traced as the turned boxes they are.
    boxes: boxes::Boxes,
    lights: Vec<Light>,
    /// Palette slots whose material is glass. A ray inside glass marches on
    /// through cells of the same slot: a glass volume is one body, with no
    /// faces between its cells.
    glass: [bool; 256],
    min: [i32; 3],
    max: [i32; 3],
    count: usize,
}

enum Grid {
    /// Packed occupancy. Index 0 in the palette is empty, so a zero byte is air.
    Dense {
        origin: [i32; 3],
        dims: [usize; 3],
        cells: Vec<u8>,
    },
    /// Too spread out for one array.
    Sparse {
        cells: HashMap<(i32, i32, i32), u8>,
        /// The blocks of 16 cells a side that hold any.
        blocks: HashSet<[i32; 3]>,
    },
}

/// Everything a sample needs, owned so a worker thread can keep tracing
/// after the window has moved on to the next input.
struct Shade {
    materials: [Material; 256],
    palette: [[u8; 4]; 256],
    max_bounces: i32,
    stochastic_gi: bool,
    glass_mode: GlassMode,
    aperture: f32,
    focus_distance: f32,
    power_weighted_nee: bool,
    nee_ris: i32,
    direct_clamp: f32,
    indirect_clamp: f32,
    ema_floor: f32,
    atmospheric_sky: bool,
    sky_intensity: f32,
    horizon_softness: f32,
    sun_elevation: f32,
    sun_azimuth: f32,
    sun_disc: f32,
    sun_intensity: f32,
    sun_color: [f32; 3],
    /// A camera ray that misses shows the background, not the sky.
    backdrop: bool,
    eye: Vec3,
    target: Vec3,
    orthographic: bool,
}

impl Shade {
    fn from_session(session: &Session) -> Self {
        Self {
            materials: session.materials,
            palette: session.palette,
            max_bounces: session.max_bounces,
            stochastic_gi: session.stochastic_gi,
            glass_mode: session.glass_mode,
            aperture: session.aperture,
            focus_distance: session.focus_distance,
            power_weighted_nee: session.power_weighted_nee,
            nee_ris: session.nee_ris,
            direct_clamp: session.direct_clamp,
            indirect_clamp: session.indirect_clamp,
            ema_floor: session.ema_floor,
            atmospheric_sky: session.atmospheric_sky,
            sky_intensity: session.sky_intensity,
            horizon_softness: session.horizon_softness,
            sun_elevation: session.sun_elevation,
            sun_azimuth: session.sun_azimuth,
            sun_disc: session.sun_disc,
            sun_intensity: session.sun_intensity,
            sun_color: session.sun_color,
            backdrop: session.render_background.is_some(),
            eye: session.eye(),
            target: session.target,
            orthographic: session.orthographic,
        }
    }

    fn sun_dir(&self) -> Vec3 {
        let e = self.sun_elevation.to_radians();
        let a = self.sun_azimuth.to_radians();
        let dir = Vec3::new(a.cos() * e.cos(), a.sin() * e.cos(), e.sin()).normalize_or_zero();
        if dir.length_squared() < 1.0e-6 {
            Vec3::new(0.3, 0.2, 0.9).normalize()
        } else {
            dir
        }
    }
}

struct Light {
    point: Vec3,
    normal: Vec3,
    radiance: [f32; 3],
    power: f32,
    /// The power of this light and of every one before it.
    below: f32,
}

#[derive(Clone, Copy)]
struct Hit {
    /// The centre of the hit face: diffuse shading and its shadow rays start
    /// here, so a face is lit as one voxel.
    point: Vec3,
    /// Where the ray meets the face: glass refracts and reflects from here,
    /// so what shows through it is not one colour per face.
    at: Vec3,
    /// Faces the incoming ray, except where a ray inside glass leaves it:
    /// then it points out of the glass, along the ray.
    normal: Vec3,
    slot: u8,
}

/// Trace `rows` scanlines into `image`. Returns true when another sample was just finished.
pub fn trace_rows(image: &mut Image, session: &Session, rows: u32) -> bool {
    if image.width == 0 || image.height == 0 || rows == 0 {
        return false;
    }
    let world = cached_world(session);
    let shade = Shade::from_session(session);
    let finished_before = image.samples;
    let mut left = rows;
    while left > 0 {
        let y = image.row;
        let sample = image.samples;
        for x in 0..image.width {
            if image.stopped((y * image.width + x) as usize) {
                continue;
            }
            let sampled = shade_pixel(
                &world,
                &shade,
                [image.width, image.height],
                [x, y],
                sample,
                session.render_seed,
            );
            store_pixel(image, &shade, x, y, sample, sampled);
        }
        image.row += 1;
        if image.row >= image.height {
            image.row = 0;
            image.samples += 1;
            image.converge(session.render_sample_cap(), shade.backdrop);
        }
        left -= 1;
    }
    image.samples > finished_before
}

/// The world of the last [`trace_rows`] call, kept while [`scene_key`] is
/// unchanged. The viewport traces a few rows a frame, and rebuilding the
/// world (every posed cell, the lights, the dense grid) each time cost more
/// than the tracing.
fn cached_world(session: &Session) -> std::rc::Rc<World> {
    thread_local! {
        static WORLD: std::cell::RefCell<Option<(u64, std::rc::Rc<World>)>> =
            const { std::cell::RefCell::new(None) };
    }
    let key = scene_key(session);
    WORLD.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some((cached, world)) = cache.as_ref() {
            if *cached == key {
                return world.clone();
            }
        }
        let world = std::rc::Rc::new(build_world(session));
        *cache = Some((key, world.clone()));
        world
    })
}

/// `work` for every row `0..height`, spread over the cores, in row order.
fn parallel_rows<T: Send>(height: u32, work: impl Fn(u32) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    if threads <= 1 || height <= 1 {
        return (0..height).map(work).collect();
    }
    let next = std::sync::atomic::AtomicU32::new(0);
    let done = std::sync::Mutex::new(Vec::with_capacity(height as usize));
    std::thread::scope(|scope| {
        for _ in 0..threads.min(height as usize) {
            scope.spawn(|| loop {
                let y = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if y >= height {
                    break;
                }
                let row = work(y);
                done.lock().expect("rows").push((y, row));
            });
        }
    });
    let mut done = done.into_inner().expect("rows");
    done.sort_by_key(|(y, _)| *y);
    done.into_iter().map(|(_, row)| row).collect()
}

/// Path-trace a finished frame. `seed` is mixed into the sampler; `0` matches
/// one sample of [`trace_rows`].
#[cfg(test)]
pub fn render_still(session: &Session, width: u32, height: u32, samples: u32, seed: u32) -> Image {
    if width == 0 || height == 0 || samples == 0 {
        return Image::new(width, height);
    }
    render_still_in(
        &StillWorld::new(session),
        session,
        width,
        height,
        samples,
        seed,
    )
}

/// The traced world of a session (its grid, strand boxes, and emissive
/// faces), built once and reused by the stills of a sequence while the
/// model and pose stay the same. The camera and the render settings are not
/// part of it.
pub struct StillWorld(World);

impl StillWorld {
    pub fn new(session: &Session) -> Self {
        Self(build_world(session))
    }
}

/// [`render_still`] on a world built before, for frames that share it.
pub fn render_still_in(
    world: &StillWorld,
    session: &Session,
    width: u32,
    height: u32,
    samples: u32,
    seed: u32,
) -> Image {
    let mut image = Image::adaptive(width, height, Adaptive::from_session(session));
    if width == 0 || height == 0 || samples == 0 {
        return image;
    }
    let world = &world.0;
    let shade = Shade::from_session(session);
    for sample in 0..samples {
        // Rows are traced on every core; each pixel's sampler depends only
        // on its position, the sample, and the seed, and the rows are stored
        // in order, so the frame is the same as a single-threaded one. A
        // pixel adaptive sampling has stopped is not traced again.
        let image_ref = &image;
        let rows = parallel_rows(height, |y| {
            (0..width)
                .map(|x| {
                    let i = (y * width + x) as usize;
                    (!image_ref.stopped(i))
                        .then(|| shade_pixel(world, &shade, [width, height], [x, y], sample, seed))
                })
                .collect::<Vec<_>>()
        });
        for (y, row) in rows.into_iter().enumerate() {
            for (x, sampled) in row.into_iter().enumerate() {
                if let Some(sampled) = sampled {
                    store_pixel(&mut image, &shade, x as u32, y as u32, sample, sampled);
                }
            }
        }
        image.row = 0;
        image.samples = sample + 1;
        image.converge(samples, shade.backdrop);
    }
    image
}

/// The flat model view: RGBA8, top row first. Each pixel is the palette
/// colour of the first visible cell under its centre, with no light, no
/// tonemap, and no lens. A miss is `background`.
pub fn render_flat(session: &Session, width: u32, height: u32, background: [u8; 4]) -> Vec<u8> {
    let world = build_world(session);
    let eye = session.eye();
    let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            let (mut origin, dir) = center_ray(
                width,
                height,
                x,
                y,
                eye,
                session.target,
                session.orthographic,
            );
            if session.orthographic {
                origin = world.before(origin, dir);
            }
            let color = match march(&world, origin, dir) {
                Some(hit) => {
                    let [r, g, b, _] = session.palette[hit.slot as usize];
                    [r, g, b, 255]
                }
                None => background,
            };
            rgba.extend_from_slice(&color);
        }
    }
    rgba
}

/// How much of a view of `size` pixels a box takes up, 0 to 1: the share of a
/// few rays spread over the view that meet it. `min` and `max` are its first
/// and last cell.
pub(crate) fn share_of_view(session: &Session, size: [u32; 2], [min, max]: [[i32; 3]; 2]) -> f32 {
    let step = size[0].max(size[1]).div_ceil(16);
    let [width, height] = size.map(|side| side.div_ceil(step));
    let (eye, target) = (session.eye(), session.target);
    // Parallel rays meet what is behind the eye plane too.
    let back = if session.orthographic { 1.0e5 } else { 0.0 };
    let meets = |at: &u32| {
        let (x, y) = (at % width, at / width);
        let (origin, dir) = center_ray(width, height, x, y, eye, target, session.orthographic);
        ray_box_entry(origin - dir * back, dir, min, max).is_some()
    };
    let rays = width * height;
    (0..rays).filter(meets).count() as f32 / rays as f32
}

/// Pixels per voxel edge in an orthographic frame `height` pixels tall.
pub fn ortho_pixels_per_voxel(session: &Session, height: u32) -> f32 {
    height as f32 / (2.0 * session.distance * (FOV_Y * 0.5).tan())
}

/// The orthographic eye distance at which one voxel edge covers
/// `pixels_per_voxel` pixels of a frame `height` pixels tall.
pub fn ortho_distance_for(pixels_per_voxel: f32, height: u32) -> f32 {
    height as f32 / (2.0 * pixels_per_voxel * (FOV_Y * 0.5).tan())
}

/// Slides the target by up to half a pixel, so that at a whole number of
/// `pixels_per_voxel` the cells of an orthographic frame begin where its
/// pixels do, along each side of the picture that follows the grid. The centre
/// of a pixel would else lie between two cells and show either of them: some
/// columns of cells got lost, and others were drawn twice.
pub fn align_to_cells(session: &mut Session, pixels_per_voxel: f32, width: u32, height: u32) {
    if pixels_per_voxel.fract() != 0.0 {
        return;
    }
    let (_, right, up) = orbit_basis(session.yaw, session.pitch);
    for (axis, side) in [(right, width), (up, height)] {
        if axis.abs().max_element() < 1.0 - 1.0e-6 {
            continue;
        }
        let edge = session.target.dot(axis) * pixels_per_voxel - side as f32 * 0.5;
        // A hair off, so that every half goes the same way.
        let pixels = (edge - 0.01).round() - edge;
        session.target += axis * (pixels / pixels_per_voxel);
    }
}

/// What a still frames: points that must stay inside the picture, each
/// grown by `pad` in every direction (0 for cell corners).
#[derive(Clone)]
pub struct Frame {
    pub points: Vec<Vec3>,
    pub pad: f32,
}

impl Frame {
    /// The posed solid cells of every visible object, or of object `only`,
    /// as the lattice corners of those cells.
    pub fn cells(session: &Session, only: Option<usize>) -> Option<Self> {
        let voxels = posed_voxels(session, only);
        let strands = session.visible_strand_boxes(only);
        if voxels.is_empty() && strands.is_empty() {
            return None;
        }
        let mut corners = std::collections::HashSet::new();
        for cell in voxels.keys() {
            for corner in 0..8 {
                corners.insert((
                    cell.0 + (corner & 1),
                    cell.1 + ((corner >> 1) & 1),
                    cell.2 + ((corner >> 2) & 1),
                ));
            }
        }
        let mut points: Vec<Vec3> = corners
            .into_iter()
            .map(|corner| Vec3::new(corner.0 as f32, corner.1 as f32, corner.2 as f32))
            .collect();
        for b in &strands {
            points.extend(b.corners());
        }
        Some(Self { points, pad: 0.0 })
    }

    /// The eight corners of a world box.
    pub fn corners(min: Vec3, max: Vec3) -> Self {
        let points = (0..8)
            .map(|corner| {
                Vec3::new(
                    if corner & 1 == 0 { min.x } else { max.x },
                    if corner & 2 == 0 { min.y } else { max.y },
                    if corner & 4 == 0 { min.z } else { max.z },
                )
            })
            .collect();
        Self { points, pad: 0.0 }
    }

    /// World box of the points.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        let mut min = Vec3::splat(f32::MAX);
        let mut max = Vec3::splat(f32::MIN);
        for point in &self.points {
            min = min.min(*point);
            max = max.max(*point);
        }
        (min, max)
    }

    /// Half width and half height of the parallel projection onto the image
    /// plane of an orbit at `yaw` and `pitch` in radians.
    pub fn half_extent(&self, yaw: f32, pitch: f32) -> (f32, f32) {
        let (_, right, up) = orbit_basis(yaw, pitch);
        let (lo_x, hi_x) = span(&self.points, right);
        let (lo_y, hi_y) = span(&self.points, up);
        (
            (hi_x - lo_x) * 0.5 + self.pad,
            (hi_y - lo_y) * 0.5 + self.pad,
        )
    }
}

fn span(points: &[Vec3], axis: Vec3) -> (f32, f32) {
    points.iter().fold((f32::MAX, f32::MIN), |(lo, hi), point| {
        let along = point.dot(axis);
        (lo.min(along), hi.max(along))
    })
}

fn orbit_basis(yaw: f32, pitch: f32) -> (Vec3, Vec3, Vec3) {
    let dir = Vec3::new(
        yaw.cos() * pitch.cos(),
        yaw.sin() * pitch.cos(),
        pitch.sin(),
    );
    camera_basis(dir, Vec3::ZERO)
}

/// Aim the camera at a frame at the current yaw and pitch and set the
/// distance at which its points fill `fill` of the picture on the tighter
/// axis. `recentre` slides the camera sideways to centre the silhouette (a
/// perspective near end looms larger); without it the camera looks at the
/// middle of the bounds, the same for every angle.
///
/// Per image axis, a point at sideways offset `x` and depth `z` from the
/// middle stays inside when `|x - e| <= tan * (z + d)` for a camera offset
/// `e` and set back `d`. So `d >= max(a - e / tan, b + e / tan)` with
/// `a = max(x / tan - z)` and `b = max(-x / tan - z)`, least at
/// `e = tan * (a - b) / 2`. Parallel projection drops `z` and `d` is the
/// half extent over `tan`.
pub fn fit_frame(session: &mut Session, frame: &Frame, aspect: f32, fill: f32, recentre: bool) {
    let (min, max) = frame.bounds();
    let middle = (min + max) * 0.5;
    let (forward, right, up) = orbit_basis(session.yaw, session.pitch);
    let tan_y = (FOV_Y * 0.5).tan() * fill;
    let tan_x = tan_y * aspect.max(1.0e-3);
    let pad = frame.pad;
    let orthographic = session.orthographic;
    let axis = |dir: Vec3, tan: f32| -> (f32, f32) {
        let (mut a, mut b) = (f32::MIN, f32::MIN);
        for point in &frame.points {
            let rel = *point - middle;
            let x = rel.dot(dir);
            let z = if orthographic {
                0.0
            } else {
                rel.dot(forward) - pad
            };
            a = a.max((x + pad) / tan - z);
            b = b.max((-x + pad) / tan - z);
        }
        if recentre {
            ((a + b) * 0.5, tan * (a - b) * 0.5)
        } else {
            (a.max(b), 0.0)
        }
    };
    let (distance_x, mut offset_x) = axis(right, tan_x);
    let (distance_y, mut offset_y) = axis(up, tan_y);
    let distance = distance_x.max(distance_y).max(1.0);
    if recentre && !orthographic {
        // The looser axis has room to spare: centre its silhouette on the
        // screen at the final distance rather than balancing the slack.
        offset_x = centre_offset(frame, middle, forward, right, distance, tan_x, offset_x);
        offset_y = centre_offset(frame, middle, forward, up, distance, tan_y, offset_y);
    }
    session.target = middle + right * offset_x + up * offset_y;
    session.distance = distance;
}

/// The sideways camera offset along `dir` that centres the perspective
/// silhouette at set back `distance`, searched within the offsets that keep
/// every point inside, around `start`.
fn centre_offset(
    frame: &Frame,
    middle: Vec3,
    forward: Vec3,
    dir: Vec3,
    distance: f32,
    tan: f32,
    start: f32,
) -> f32 {
    let pad = frame.pad;
    let lean = |offset: f32| -> f32 {
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for point in &frame.points {
            let rel = *point - middle;
            let depth = (rel.dot(forward) - pad + distance).max(1.0e-3);
            let x = rel.dot(dir) - offset;
            lo = lo.min((x - pad) / depth);
            hi = hi.max((x + pad) / depth);
        }
        lo + hi
    };
    // `lean` falls as the offset grows. Bracket the root, then bisect.
    let mut step = tan * distance * 0.5 + 1.0;
    let (mut low, mut high) = (start - step, start + step);
    for _ in 0..16 {
        if lean(low) > 0.0 && lean(high) < 0.0 {
            break;
        }
        step *= 2.0;
        low = start - step;
        high = start + step;
    }
    if !(lean(low) > 0.0 && lean(high) < 0.0) {
        return start;
    }
    for _ in 0..32 {
        let mid = (low + high) * 0.5;
        if lean(mid) > 0.0 {
            low = mid;
        } else {
            high = mid;
        }
    }
    let centred = (low + high) * 0.5;
    // Stay where every point is still inside: |x - e| <= tan * depth.
    let fits = |offset: f32| {
        frame.points.iter().all(|point| {
            let rel = *point - middle;
            let depth = rel.dot(forward) - pad + distance;
            (rel.dot(dir) - offset).abs() + pad <= tan * depth + 1.0e-3
        })
    };
    if fits(centred) {
        centred
    } else {
        start
    }
}

fn shade_pixel(
    world: &World,
    shade: &Shade,
    [width, height]: [u32; 2],
    [x, y]: [u32; 2],
    sample: u32,
    seed: u32,
) -> Sampled {
    let mut rng = Sampler::new(x, y, sample, seed);
    let (origin, dir) = if shade.orthographic {
        let (eye, dir) = ortho_primary(width, height, x, y, shade.eye, shade.target, &mut rng);
        let (lens, dir) = lens_ray(shade, eye, eye + dir, dir, &mut rng);
        (world.before(lens, dir), dir)
    } else {
        let center = primary_dir(width, height, x, y, shade.eye, shade.target, &mut rng);
        lens_ray(shade, shade.eye, shade.target, center, &mut rng)
    };
    // With a background a miss carries nothing: the background is laid
    // under the tonemapped frame by coverage, so the model's rim mixes with
    // it and not with the sky.
    // One primary march gives the colour and the guides of every sample.
    let first = march(world, origin, dir);
    let (albedo, normal) = guides_of(world, shade, dir, first.as_ref());
    let (color, hit) = match first {
        Some(hit) => (
            shade_hit(
                world,
                shade,
                (hit, dir),
                0,
                [1.0; 3],
                shade::Event::Specular,
                &mut rng,
            ),
            true,
        ),
        None if shade.backdrop => ([0.0; 3], false),
        None => (
            shade::clamp_light(shade, sky(shade, dir, true), [1.0; 3], 0),
            true,
        ),
    };
    Sampled {
        color,
        albedo,
        normal,
        hit,
    }
}

/// One camera sample of a pixel: its radiance, the first-hit guides (on
/// sample 0), and whether it hit a cell.
struct Sampled {
    color: [f32; 3],
    albedo: [f32; 3],
    normal: [f32; 3],
    hit: bool,
}

fn store_pixel(image: &mut Image, shade: &Shade, x: u32, y: u32, sample: u32, sampled: Sampled) {
    let Sampled {
        color,
        albedo,
        normal,
        hit,
    } = sampled;
    let i = (y as usize) * (image.width as usize) + x as usize;
    if sample == 0 {
        image.albedo[i] = albedo;
        image.normal[i] = normal;
        image.aux_albedo[i] = [0.0; 3];
        image.aux_normal[i] = [0.0; 3];
        image.hits[i] = 0;
    }
    image.aux_albedo[i] = add(image.aux_albedo[i], albedo);
    image.aux_normal[i] = add(image.aux_normal[i], normal);
    image.hits[i] += u32::from(hit);
    if let Some(adapt) = image.adapt.as_mut() {
        if sample == 0 {
            adapt.half[i] = [0.0; 4];
        } else if sample % 2 == 1 {
            let half = &mut adapt.half[i];
            half[0] += color[0];
            half[1] += color[1];
            half[2] += color[2];
            half[3] += f32::from(u8::from(hit));
        }
    }
    image.sum[i] = add(image.sum[i], color);
    image.shown[i] = display_color(shade, image.sum[i], image.shown[i], color, sample);
}

fn display_color(
    shade: &Shade,
    sum: [f32; 3],
    shown: [f32; 3],
    color: [f32; 3],
    sample: u32,
) -> [f32; 3] {
    let n = (sample + 1) as f32;
    let weight = (1.0 / n).max(shade.ema_floor.clamp(0.0, 1.0));
    let blended = if sample == 0 {
        color
    } else {
        lerp(shown, color, weight)
    };
    // Keep the unbiased average when the floor is zero. A positive floor
    // blends with the previous frames and stays noisier.
    if shade.ema_floor <= 0.0 {
        scale(sum, 1.0 / n)
    } else {
        blended
    }
}

/// The viewport's own pixels, scaled so the long side is at most `cap`.
/// The aspect stays, so the render frames the same picture as the edit view.
pub fn view_size(viewport: [u32; 2], cap: u32) -> [u32; 2] {
    let w = viewport[0].max(1) as f32;
    let h = viewport[1].max(1) as f32;
    let long = w.max(h);
    let scale = if long > cap.max(1) as f32 {
        cap.max(1) as f32 / long
    } else {
        1.0
    };
    [
        (w * scale).round().max(1.0) as u32,
        (h * scale).round().max(1.0) as u32,
    ]
}

/// Linear color after the active denoiser, or the accumulated picture.
/// Open Image Denoise runs once the sample cap is reached. Before that the
/// raw accumulation is shown, so a live preview is not denoised every frame.
pub fn filtered(image: &Image, session: &Session) -> Result<Vec<[f32; 3]>, String> {
    if crate::denoise::uses_oidn(session) {
        if image.samples >= session.render_sample_cap() && image.row == 0 {
            crate::denoise::denoise_image(
                image,
                crate::denoise::noisy_guides(session),
                session.denoise_quality,
            )
        } else {
            Ok(image.shown.clone())
        }
    } else if session.denoise {
        Ok(denoise(image))
    } else {
        Ok(image.shown.clone())
    }
}

/// Tonemapped RGBA8, top row first. A denoiser error leaves the raw frame;
/// [`encode_png`] reports that error.
pub fn pixels(image: &Image, session: &Session) -> Vec<u8> {
    display_rgba(image, session).unwrap_or_else(|_| {
        let mut rgba = tonemap_rgba(&image.shown, session.aces);
        if let Some(background) = session.render_background {
            rgba = tonemap_rgba(&image.covered(false), session.aces);
            backdrop::composite(&mut rgba, &image.coverage(), &background, image.width, None);
        }
        rgba
    })
}

/// The frame as tonemapped RGBA8 after the session's denoiser, with the
/// session's background laid under it when it has one. Bloom glows once
/// the frame is finished, as the denoiser runs then.
fn display_rgba(image: &Image, session: &Session) -> Result<Vec<u8>, String> {
    let finished = image.samples >= session.render_sample_cap() && image.row == 0;
    let bloom = Bloom::of(session).filter(|_| finished);
    match session.render_background {
        None => {
            let linear = filtered(image, session)?;
            Ok(finish_rgba(
                linear,
                None,
                session,
                bloom,
                image.width,
                image.height,
            ))
        }
        Some(_) => {
            let linear = backdrop::filtered_covered(image, session)?;
            let coverage = image.coverage();
            Ok(finish_rgba(
                linear,
                Some(&coverage),
                session,
                bloom,
                image.width,
                image.height,
            ))
        }
    }
}

/// The edge-aware 3 x 3 filter of the display shader, on the CPU: for the
/// GPU's finished frame when bloom draws it.
pub fn edge_filtered(
    colors: &[[f32; 3]],
    albedo: &[[f32; 3]],
    coverage: Option<&[f32]>,
    width: u32,
    height: u32,
) -> Vec<[f32; 3]> {
    shade::edge_filter(colors, albedo, coverage, width, height)
}

/// A denoised linear frame to RGBA8: `bloom` glow added, tonemapped, and
/// laid over the session's background by `coverage` (given with a
/// background), the glow added to the background too. The CPU tracer and
/// the GPU's finished frame both end here.
pub fn finish_rgba(
    mut linear: Vec<[f32; 3]>,
    coverage: Option<&[f32]>,
    session: &Session,
    bloom: Option<Bloom>,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let backdrop = session.render_background.filter(|_| coverage.is_some());
    let glow = bloom.and_then(|bloom| {
        bloom::glow(
            &linear,
            coverage.filter(|_| backdrop.is_some()),
            width,
            height,
            &bloom,
        )
    });
    if let Some(glow) = &glow {
        bloom::add_glow(&mut linear, glow);
    }
    let mut rgba = tonemap_rgba(&linear, session.aces);
    if let (Some(background), Some(coverage)) = (backdrop, coverage) {
        backdrop::composite(&mut rgba, coverage, &background, width, glow.as_deref());
    }
    rgba
}

pub fn encode_png(image: &Image, session: &Session) -> Result<Vec<u8>, String> {
    if image.samples == 0 && image.row == 0 {
        return Err("Render has no samples yet.".into());
    }
    let mut rgba = display_rgba(image, session)?;
    if session.show_bones {
        draw_bone_overlay(&mut rgba, image.width, image.height, session);
    }
    encode_rgba(image.width, image.height, &rgba)
}

pub fn write_png(path: &std::path::Path, image: &Image, session: &Session) -> Result<(), String> {
    let bytes = encode_png(image, session)?;
    crate::state::create_parent(path)?;
    crate::state::storage::replace(path, &bytes)
        .map_err(|err| format!("Could not write {}: {err}", path.display()))
}

pub fn write_rgba_png(
    path: &std::path::Path,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<(), String> {
    let bytes = encode_rgba(width, height, rgba)?;
    crate::state::create_parent(path)?;
    crate::state::storage::replace(path, &bytes)
        .map_err(|err| format!("Could not write {}: {err}", path.display()))
}

pub(crate) fn tonemap_rgba(linear: &[[f32; 3]], aces_on: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(linear.len() * 4);
    for color in linear {
        let mapped = if aces_on {
            [aces(color[0]), aces(color[1]), aces(color[2])]
        } else {
            [
                color[0].clamp(0.0, 1.0),
                color[1].clamp(0.0, 1.0),
                color[2].clamp(0.0, 1.0),
            ]
        };
        out.push(to_srgb(mapped[0]));
        out.push(to_srgb(mapped[1]));
        out.push(to_srgb(mapped[2]));
        out.push(255);
    }
    out
}

pub fn albedo_rgba(colors: &[[f32; 3]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(colors.len() * 4);
    for color in colors {
        out.push(to_srgb(color[0]));
        out.push(to_srgb(color[1]));
        out.push(to_srgb(color[2]));
        out.push(255);
    }
    out
}

pub fn normal_rgba(normals: &[[f32; 3]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(normals.len() * 4);
    for normal in normals {
        if *normal == [0.0, 0.0, 0.0] {
            out.extend_from_slice(&[0, 0, 0, 255]);
            continue;
        }
        out.push(to_srgb(normal[0] * 0.5 + 0.5));
        out.push(to_srgb(normal[1] * 0.5 + 0.5));
        out.push(to_srgb(normal[2] * 0.5 + 0.5));
        out.push(255);
    }
    out
}

fn encode_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|err| format!("Could not write PNG: {err}"))?;
    writer
        .write_image_data(rgba)
        .map_err(|err| format!("Could not write PNG: {err}"))?;
    writer
        .finish()
        .map_err(|err| format!("Could not write PNG: {err}"))?;
    Ok(bytes)
}

/// The radiance of an emissive cell per unit of its colour at `emission`
/// 1 (100 in MCP's `set_palette`, MagicaVoxel's `_emit` 1) and `power` 1.
/// `emission` 20 shines at 4 times its colour: a lamp, bright under the
/// tonemap and lighting the cells round it. `trace.wgsl` uses the same.
pub const EMISSION_SCALE: f32 = 20.0;

pub(super) fn emission_gain(material: &Material) -> f32 {
    material.emission * (material.emission_power.max(1) as f32) * EMISSION_SCALE
}

pub(super) fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub(super) fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(super) fn mul(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
}

pub(super) fn scale(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

pub(super) fn lerp(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    add(scale(a, 1.0 - t), scale(b, t))
}

pub(crate) fn linear_channel(channel: u8) -> f32 {
    let encoded = channel as f32 / 255.0;
    if encoded <= 0.04045 {
        encoded / 12.92
    } else {
        ((encoded + 0.055) / 1.055).powf(2.4)
    }
}

pub(crate) fn draw_bone_overlay(rgba: &mut [u8], width: u32, height: u32, session: &Session) {
    if session.skeleton.bones.is_empty() {
        return;
    }
    let Ok(joints) = crate::rig::posed_joints(&session.skeleton, &session.pose) else {
        return;
    };
    let eye = session.eye();
    let (forward, right, up) = camera_basis(eye, session.target);
    let project = |point: Vec3| -> Option<(i32, i32)> {
        let rel = point - eye;
        let x = rel.dot(right);
        let y = rel.dot(up);
        let aspect = width as f32 / height.max(1) as f32;
        let tan = (FOV_Y * 0.5).tan();
        let (u, v) = if session.orthographic {
            // Also before the eye plane, as the cells there are drawn.
            let half_h = session.distance * tan;
            let half_w = half_h * aspect;
            if half_w <= 1.0e-6 || half_h <= 1.0e-6 {
                return None;
            }
            (x / half_w, y / half_h)
        } else {
            let z = rel.dot(forward);
            if z <= 0.05 {
                return None;
            }
            (x / (z * aspect * tan), y / (z * tan))
        };
        let px = ((u + 1.0) * 0.5 * width as f32).round() as i32;
        let py = ((1.0 - v) * 0.5 * height as f32).round() as i32;
        Some((px, py))
    };
    let pixels: Vec<Option<(i32, i32)>> = joints.iter().map(|(point, _)| project(*point)).collect();
    for (index, pixel) in pixels.iter().enumerate() {
        let Some(pixel) = *pixel else {
            continue;
        };
        if let Some(parent) = session.skeleton.parent_index(index) {
            if let Some(from) = pixels.get(parent).copied().flatten() {
                bone_line(rgba, width, height, from, pixel);
            }
        }
        for y in pixel.1 - 1..=pixel.1 + 1 {
            for x in pixel.0 - 1..=pixel.0 + 1 {
                bone_pixel(rgba, width, height, x, y);
            }
        }
    }
}

fn bone_pixel(rgba: &mut [u8], width: u32, height: u32, x: i32, y: i32) {
    if x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
        return;
    }
    let index = (y as u32 * width + x as u32) as usize * 4;
    rgba[index] = 255;
    rgba[index + 1] = 191;
    rgba[index + 2] = 51;
    rgba[index + 3] = 255;
}

fn bone_line(rgba: &mut [u8], width: u32, height: u32, from: (i32, i32), to: (i32, i32)) {
    let (mut x0, mut y0) = from;
    let (x1, y1) = to;
    let dx = (x1 - x0).abs();
    let dy = (y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx - dy;
    loop {
        bone_pixel(rgba, width, height, x0, y0);
        if x0 == x1 && y0 == y1 {
            break;
        }
        let twice = 2 * err;
        if twice > -dy {
            err -= dy;
            x0 += sx;
        }
        if twice < dx {
            err += dx;
            y0 += sy;
        }
    }
}

pub(crate) fn linear_rgb(rgba: [u8; 4]) -> [f32; 3] {
    [
        linear_channel(rgba[0]),
        linear_channel(rgba[1]),
        linear_channel(rgba[2]),
    ]
}

mod adaptive;
mod backdrop;
pub mod bloom;
mod sampler;

/// Default firefly clamp of the light a camera ray's own hit adds (MCP
/// `clampDirect`): off, as in Cycles, because the visible lamps and the
/// sunlit faces are where a cap would show as a darker image.
pub const CLAMP_DIRECT: f32 = 0.0;
/// Default firefly clamp of the light every later bounce adds (MCP
/// `clampIndirect`), a luminance per sample.
pub const CLAMP_INDIRECT: f32 = 10.0;
mod shade;
mod world;

pub use adaptive::Adaptive;
pub use backdrop::Background;
pub use bloom::{Bloom, BLOOM_INTENSITY, BLOOM_RADIUS, BLOOM_THRESHOLD};
pub use sampler::frame_seed;
use sampler::Sampler;

use shade::{
    aces, camera_basis, center_ray, denoise, guides_of, lens_ray, ortho_primary, primary_dir,
    shade_hit, sky, to_srgb,
};
pub(crate) mod boxes;
use world::{build_world, march, posed_voxels, ray_box_entry};
pub use world::{gpu_scene, GpuLight, GpuScene};

#[cfg(test)]
#[path = "../../tests/trace.rs"]
mod tests;
