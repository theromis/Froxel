//! Bloom: the glow of bright light around itself, as Blender's Glare node
//! (Bloom) in the compositor and EEVEE's Bloom do it.
//!
//! The part of each linear pixel above `threshold` (by luminance, hue kept)
//! is spread by a sum of Gaussians of `radius` (a share of the frame's
//! height) and of a half, a quarter, and an eighth of it, so the glow has a
//! bright core and a long soft tail, and is added back times `intensity`.
//! It runs on the finished frame, after the denoiser and before the tonemap.
//! With a background only the model's light glows: the background adds
//! nothing to it, and the glow is laid over the background as well.

/// The bloom settings of a render.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bloom {
    /// Linear luminance above which a pixel glows.
    pub threshold: f32,
    /// How much of the light above the threshold is spread as glow.
    pub intensity: f32,
    /// The widest Gaussian's sigma as a share of the frame's height.
    pub radius: f32,
}

pub const BLOOM_THRESHOLD: f32 = 1.0;
pub const BLOOM_INTENSITY: f32 = 0.6;
pub const BLOOM_RADIUS: f32 = 0.04;

/// Gaussians summed: sigma `radius`, then halved each time.
const LEVELS: usize = 4;

impl Default for Bloom {
    fn default() -> Self {
        Self {
            threshold: BLOOM_THRESHOLD,
            intensity: BLOOM_INTENSITY,
            radius: BLOOM_RADIUS,
        }
    }
}

impl Bloom {
    /// The session's bloom, `None` when it is off.
    pub fn of(session: &crate::state::Session) -> Option<Self> {
        session.bloom.then_some(Self {
            threshold: session.bloom_threshold,
            intensity: session.bloom_intensity,
            radius: session.bloom_radius,
        })
    }
}

/// The glow of `linear` (row-major, `width` wide), or `None` when no pixel
/// is above the threshold or the intensity is 0, so such a frame is left
/// byte for byte. `coverage` (a frame with a background) weighs each pixel
/// by its share of samples that hit the model.
pub fn glow(
    linear: &[[f32; 3]],
    coverage: Option<&[f32]>,
    width: u32,
    height: u32,
    bloom: &Bloom,
) -> Option<Vec<[f32; 3]>> {
    let (w, h) = (width as usize, height as usize);
    if bloom.intensity <= 0.0 || w == 0 || h == 0 || linear.len() < w * h {
        return None;
    }
    let threshold = bloom.threshold.max(0.0);
    let mut bright = vec![[0.0f32; 3]; w * h];
    let mut any = false;
    for (i, color) in linear.iter().take(w * h).enumerate() {
        let lum = super::shade::luminance(*color);
        if lum.partial_cmp(&(threshold)) != Some(std::cmp::Ordering::Greater) || !lum.is_finite() {
            continue;
        }
        let mut keep = (lum - threshold) / lum;
        if let Some(coverage) = coverage {
            keep *= coverage[i].clamp(0.0, 1.0);
        }
        if keep > 0.0 {
            bright[i] = super::scale(*color, keep);
            any = true;
        }
    }
    if !any {
        return None;
    }
    let mut sigma = (bloom.radius.max(0.0) * height as f32).max(0.5);
    let mut out = vec![[0.0f32; 3]; w * h];
    let share = bloom.intensity / LEVELS as f32;
    for _ in 0..LEVELS {
        let blurred = gaussian(&bright, w, h, sigma);
        for (o, b) in out.iter_mut().zip(&blurred) {
            for c in 0..3 {
                o[c] += b[c] * share;
            }
        }
        sigma = (sigma * 0.5).max(0.5);
    }
    Some(out)
}

/// Add `glow` to `linear` in place.
pub fn add_glow(linear: &mut [[f32; 3]], glow: &[[f32; 3]]) {
    for (pixel, extra) in linear.iter_mut().zip(glow) {
        *pixel = super::add(*pixel, *extra);
    }
}

/// A Gaussian of `sigma` pixels, as three box blurs each way (zero outside
/// the frame, so light near the edge is not piled up there).
fn gaussian(image: &[[f32; 3]], w: usize, h: usize, sigma: f32) -> Vec<[f32; 3]> {
    let mut current = image.to_vec();
    let mut scratch = vec![[0.0f32; 3]; w * h];
    for radius in box_radii(sigma) {
        box_pass(&current, &mut scratch, w, h, radius, true);
        box_pass(&scratch, &mut current, w, h, radius, false);
    }
    current
}

/// The half widths of three boxes whose run approximates a Gaussian of
/// `sigma` (Kovesi's split of widths `wl` and `wl + 2`).
fn box_radii(sigma: f32) -> [usize; 3] {
    let n = 3.0f32;
    let ideal = (12.0 * sigma * sigma / n + 1.0).sqrt();
    let mut wl = ideal.floor() as i32;
    if wl % 2 == 0 {
        wl -= 1;
    }
    let wl = wl.max(1);
    let wu = wl + 2;
    let m = ((12.0 * sigma * sigma - n * (wl * wl) as f32 - 4.0 * n * wl as f32 - 3.0 * n)
        / (-4.0 * wl as f32 - 4.0))
        .round() as i32;
    std::array::from_fn(|i| {
        let width = if (i as i32) < m { wl } else { wu };
        ((width - 1) / 2).max(0) as usize
    })
}

/// One box blur of half width `radius` along rows (`horizontal`) or
/// columns, by a running sum.
fn box_pass(
    src: &[[f32; 3]],
    dst: &mut [[f32; 3]],
    w: usize,
    h: usize,
    radius: usize,
    horizontal: bool,
) {
    let (lines, len) = if horizontal { (h, w) } else { (w, h) };
    let at = |line: usize, k: usize| {
        if horizontal {
            line * w + k
        } else {
            k * w + line
        }
    };
    let norm = 1.0 / (2 * radius + 1) as f32;
    for line in 0..lines {
        let mut sum = [0.0f32; 3];
        for k in 0..radius.min(len) {
            let p = src[at(line, k)];
            sum = super::add(sum, p);
        }
        for k in 0..len {
            if k + radius < len {
                sum = super::add(sum, src[at(line, k + radius)]);
            }
            dst[at(line, k)] = super::scale(sum, norm);
            if k >= radius {
                sum = super::sub(sum, src[at(line, k - radius)]);
            }
        }
    }
}

#[cfg(test)]
#[path = "../../tests/bloom.rs"]
mod tests;
