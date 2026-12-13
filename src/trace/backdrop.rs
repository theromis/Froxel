//! The render background: what a camera ray that hits no cell shows.
//!
//! Left unset, such a ray shows the document's sky, as every other ray
//! does. Set, it shows a flat colour or a top-to-bottom gradient instead,
//! written into the PNG as given: not lit, not tonemapped. The sky still
//! lights the scene, and bounces and reflections still see it. A pixel the
//! model covers only in part (its antialiased rim) mixes the model's mean
//! over the samples that hit it with the background, by the share of
//! samples that hit.

use super::shade::{edge_filter, to_srgb};
use super::{linear_channel, Image};

/// A flat colour (`top == bottom`) or a vertical gradient in sRGB bytes,
/// from the top row of the frame to the bottom row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Background {
    pub top: [u8; 3],
    pub bottom: [u8; 3],
}

impl Background {
    pub fn flat(color: [u8; 3]) -> Self {
        Self {
            top: color,
            bottom: color,
        }
    }

    pub fn is_flat(&self) -> bool {
        self.top == self.bottom
    }

    /// The colour of row `y` of `height`, mixed in sRGB so the first row is
    /// `top` and the last `bottom` exactly.
    pub fn row(&self, y: u32, height: u32) -> [u8; 3] {
        let t = if height > 1 {
            y as f32 / (height - 1) as f32
        } else {
            0.0
        };
        std::array::from_fn(|c| {
            let a = self.top[c] as f32;
            let b = self.bottom[c] as f32;
            (a + (b - a) * t).round().clamp(0.0, 255.0) as u8
        })
    }

    /// `top` and `bottom` as 0..1 sRGB, for the GPU uniforms.
    pub fn uniforms(&self) -> [[f32; 4]; 2] {
        let unit = |c: [u8; 3]| {
            [
                c[0] as f32 / 255.0,
                c[1] as f32 / 255.0,
                c[2] as f32 / 255.0,
                1.0,
            ]
        };
        [unit(self.top), unit(self.bottom)]
    }

    /// Bits for [`super::frame_key`].
    pub(crate) fn key(&self) -> u64 {
        let pack = |c: [u8; 3]| (c[0] as u64) << 16 | (c[1] as u64) << 8 | c[2] as u64;
        1 << 48 | pack(self.top) << 24 | pack(self.bottom)
    }

    /// `#rrggbb`, or `#rrggbb-#rrggbb` for a gradient, for replies.
    pub fn describe(&self) -> serde_json::Value {
        let hex = |c: [u8; 3]| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
        if self.is_flat() {
            serde_json::json!(hex(self.top))
        } else {
            serde_json::json!({"top": hex(self.top), "bottom": hex(self.bottom)})
        }
    }
}

/// Lay `background` under tonemapped RGBA8 pixels: a pixel no sample hit
/// takes its row's colour exactly, a fully covered pixel stays as it is,
/// and a rim pixel mixes the two in linear light by its coverage (0..1).
/// `glow` (bloom, linear) is added to the background where it shows, so a
/// lamp's glow spreads past the model's edge; the model's pixels already
/// have it.
pub fn composite(
    rgba: &mut [u8],
    coverage: &[f32],
    background: &Background,
    width: u32,
    glow: Option<&[[f32; 3]]>,
) {
    let width = width.max(1) as usize;
    let height = (coverage.len() / width) as u32;
    for (i, cover) in coverage.iter().enumerate() {
        let cover = *cover;
        if cover >= 1.0 {
            continue;
        }
        let back = background.row((i / width) as u32, height);
        let extra = glow.map_or([0.0; 3], |glow| glow[i]);
        let pixel = &mut rgba[i * 4..i * 4 + 3];
        if cover <= 0.0 && extra == [0.0; 3] {
            pixel.copy_from_slice(&back);
            continue;
        }
        let cover = cover.max(0.0);
        for c in 0..3 {
            let model = linear_channel(pixel[c]);
            let under = linear_channel(back[c]) + extra[c];
            pixel[c] = to_srgb(under + (model - under) * cover);
        }
    }
}

impl Image {
    /// How many samples have been traced for pixel `i`: the rows above the
    /// one being drawn have one more than the rest, and a pixel adaptive
    /// sampling stopped has the count it stopped at.
    pub(super) fn samples_at(&self, i: usize) -> u32 {
        if let Some(adapt) = &self.adapt {
            if adapt.stopped[i] != 0 {
                return adapt.stopped[i];
            }
        }
        let row = (i / self.width.max(1) as usize) as u32;
        self.samples + u32::from(row < self.row)
    }

    /// Share of each pixel's camera samples that hit a cell, 0..1.
    pub fn coverage(&self) -> Vec<f32> {
        (0..self.hits.len())
            .map(|i| {
                let n = self.samples_at(i);
                if n == 0 {
                    0.0
                } else {
                    self.hits[i] as f32 / n as f32
                }
            })
            .collect()
    }

    /// Each pixel's model colour: what the frame shows without a background
    /// where every sample hit (`shown`, or `mean` for the denoiser), so a
    /// covered pixel stays the same, and the mean of the hits on the rim.
    pub(super) fn covered(&self, mean: bool) -> Vec<[f32; 3]> {
        (0..self.hits.len())
            .map(|i| {
                let n = self.samples_at(i);
                let hits = self.hits[i];
                if hits == 0 {
                    [0.0; 3]
                } else if hits >= n {
                    if mean {
                        super::scale(self.sum[i], 1.0 / n as f32)
                    } else {
                        self.shown[i]
                    }
                } else {
                    super::scale(self.sum[i], 1.0 / hits as f32)
                }
            })
            .collect()
    }
}

/// The linear model colours of a frame traced with a background, after the
/// session's denoiser. The edge-aware filter weighs each neighbour by its
/// coverage, so pixels that show only the background add nothing and the
/// model keeps no halo; Open Image Denoise sees the hit means.
pub(super) fn filtered_covered(
    image: &Image,
    session: &crate::state::Session,
) -> Result<Vec<[f32; 3]>, String> {
    if crate::denoise::uses_oidn(session) {
        if image.samples >= session.render_sample_cap() && image.row == 0 {
            let mut color = image.covered(true);
            let (albedo, normal) = image.aux();
            crate::denoise::denoise_buffers(
                &mut color,
                &albedo,
                &normal,
                image.width,
                image.height,
                crate::denoise::noisy_guides(session),
                session.denoise_quality,
            )?;
            Ok(color)
        } else {
            Ok(image.covered(false))
        }
    } else if session.denoise {
        let coverage = image.coverage();
        Ok(edge_filter(
            &image.covered(false),
            &image.albedo,
            Some(&coverage),
            image.width,
            image.height,
        ))
    } else {
        Ok(image.covered(false))
    }
}
