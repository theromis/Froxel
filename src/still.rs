//! Shared still-frame settings for `froxel run render` and MCP `render`.

use crate::state::{GlassMode, Session};

#[cfg(test)]
use crate::trace::{self, Image};

/// Default fraction of the frame left empty on each side of a fitted box.
pub const MARGIN: f32 = 0.05;

#[derive(Clone)]
pub struct Still {
    pub width: u32,
    pub height: u32,
    pub samples: u32,
    pub bounces: i32,
    pub seed: u32,
    pub aces: bool,
    pub denoise: bool,
    /// Which denoiser `denoise` runs. `None` keeps the session's.
    pub denoiser: Option<crate::denoise::Denoiser>,
    /// Open Image Denoise's quality. `None` keeps the session's.
    pub denoise_quality: Option<crate::denoise::Quality>,
    pub atmospheric: Option<bool>,
    pub sky_intensity: Option<f32>,
    pub sun_intensity: Option<f32>,
    pub aperture: Option<f32>,
    pub focus: Option<f32>,
    pub glass: Option<GlassMode>,
    pub stochastic_gi: Option<bool>,
    pub yaw: f32,
    pub pitch: f32,
    /// Multiple of the fitted distance. Below 1 is closer.
    pub distance: f32,
    pub orthographic: Option<bool>,
    /// What to frame. `None` frames every visible posed cell.
    pub frame: Option<crate::trace::Frame>,
    /// Fraction of the frame left empty on each side of the fitted box.
    pub margin: f32,
    /// Orthographic scale instead of the fitted distance.
    pub pixels_per_voxel: Option<f32>,
    /// The window's light settings this still overrides.
    pub light: Light,
    /// What a camera ray that misses shows. `None` keeps the session's.
    pub background: Option<crate::trace::Background>,
    /// Adaptive sampling. `None` keeps the session's.
    pub adaptive: Option<Sampling>,
}

/// A still's adaptive sampling (`render` `adaptive`, `noiseThreshold`,
/// and `minSamples`).
#[derive(Clone, Copy)]
pub struct Sampling {
    pub adaptive: bool,
    pub noise_threshold: f32,
    pub min_samples: i32,
}

/// The Render panel's light settings a still may set; `None` keeps the
/// session's.
#[derive(Clone, Copy, Default)]
pub struct Light {
    pub nee: Option<bool>,
    pub ris: Option<i32>,
    pub direct_clamp: Option<f32>,
    pub indirect_clamp: Option<f32>,
    pub bloom: Option<bool>,
    pub bloom_threshold: Option<f32>,
    pub bloom_intensity: Option<f32>,
    pub bloom_radius: Option<f32>,
    pub horizon: Option<f32>,
    pub sun_elevation: Option<f32>,
    pub sun_azimuth: Option<f32>,
    pub sun_disc: Option<f32>,
    pub sun_color: Option<[f32; 3]>,
}

pub(crate) struct Saved {
    yaw: f32,
    pitch: f32,
    distance: f32,
    target: glam::Vec3,
    max_bounces: i32,
    max_samples: i32,
    aces: bool,
    denoise: bool,
    denoiser: crate::denoise::Denoiser,
    denoise_quality: crate::denoise::Quality,
    atmospheric_sky: bool,
    sky_intensity: f32,
    sun_intensity: f32,
    aperture: f32,
    focus_distance: f32,
    glass_mode: GlassMode,
    stochastic_gi: bool,
    orthographic: bool,
    power_weighted_nee: bool,
    nee_ris: i32,
    direct_clamp: f32,
    indirect_clamp: f32,
    bloom: bool,
    bloom_threshold: f32,
    bloom_intensity: f32,
    bloom_radius: f32,
    horizon_softness: f32,
    sun_elevation: f32,
    sun_azimuth: f32,
    sun_disc: f32,
    sun_color: [f32; 3],
    render_background: Option<crate::trace::Background>,
    ema_floor: f32,
    adaptive_sampling: bool,
    noise_threshold: f32,
    adaptive_min_samples: i32,
}

fn apply(session: &mut Session, still: &Still) -> Saved {
    let saved = Saved {
        yaw: session.yaw,
        pitch: session.pitch,
        distance: session.distance,
        target: session.target,
        max_bounces: session.max_bounces,
        max_samples: session.max_samples,
        aces: session.aces,
        denoise: session.denoise,
        denoiser: session.denoiser,
        denoise_quality: session.denoise_quality,
        atmospheric_sky: session.atmospheric_sky,
        sky_intensity: session.sky_intensity,
        sun_intensity: session.sun_intensity,
        aperture: session.aperture,
        focus_distance: session.focus_distance,
        glass_mode: session.glass_mode,
        stochastic_gi: session.stochastic_gi,
        orthographic: session.orthographic,
        power_weighted_nee: session.power_weighted_nee,
        nee_ris: session.nee_ris,
        direct_clamp: session.direct_clamp,
        indirect_clamp: session.indirect_clamp,
        bloom: session.bloom,
        bloom_threshold: session.bloom_threshold,
        bloom_intensity: session.bloom_intensity,
        bloom_radius: session.bloom_radius,
        horizon_softness: session.horizon_softness,
        sun_elevation: session.sun_elevation,
        sun_azimuth: session.sun_azimuth,
        sun_disc: session.sun_disc,
        sun_color: session.sun_color,
        render_background: session.render_background,
        ema_floor: session.ema_floor,
        adaptive_sampling: session.adaptive_sampling,
        noise_threshold: session.noise_threshold,
        adaptive_min_samples: session.adaptive_min_samples,
    };
    if let Some(sampling) = still.adaptive {
        session.adaptive_sampling = sampling.adaptive;
        session.noise_threshold = sampling.noise_threshold;
        session.adaptive_min_samples = sampling.min_samples;
    }
    // Temporal smooth is for the live Render mode, where an orbit should not
    // wait for the old frames to fade. A still is the plain mean of all its
    // samples, so more samples always means less noise.
    session.ema_floor = 0.0;
    if still.background.is_some() {
        session.render_background = still.background;
    }
    let light = still.light;
    session.power_weighted_nee = light.nee.unwrap_or(session.power_weighted_nee);
    session.nee_ris = light.ris.unwrap_or(session.nee_ris);
    session.direct_clamp = light.direct_clamp.unwrap_or(session.direct_clamp);
    session.indirect_clamp = light.indirect_clamp.unwrap_or(session.indirect_clamp);
    session.bloom = light.bloom.unwrap_or(session.bloom);
    session.bloom_threshold = light.bloom_threshold.unwrap_or(session.bloom_threshold);
    session.bloom_intensity = light.bloom_intensity.unwrap_or(session.bloom_intensity);
    session.bloom_radius = light.bloom_radius.unwrap_or(session.bloom_radius);
    session.horizon_softness = light.horizon.unwrap_or(session.horizon_softness);
    session.sun_elevation = light.sun_elevation.unwrap_or(session.sun_elevation);
    session.sun_azimuth = light.sun_azimuth.unwrap_or(session.sun_azimuth);
    session.sun_disc = light.sun_disc.unwrap_or(session.sun_disc);
    session.sun_color = light.sun_color.unwrap_or(session.sun_color);
    session.yaw = still.yaw.to_radians();
    session.pitch = still.pitch.to_radians();
    session.max_bounces = still.bounces;
    session.max_samples = still.samples as i32;
    session.aces = still.aces;
    session.denoise = still.denoise;
    if let Some(denoiser) = still.denoiser {
        session.denoiser = denoiser;
    }
    if let Some(quality) = still.denoise_quality {
        session.denoise_quality = quality;
    }
    if let Some(value) = still.atmospheric {
        session.atmospheric_sky = value;
    }
    if let Some(value) = still.sky_intensity {
        session.sky_intensity = value;
    }
    if let Some(value) = still.sun_intensity {
        session.sun_intensity = value;
    }
    if let Some(value) = still.aperture {
        session.aperture = value;
    }
    if let Some(value) = still.focus {
        session.focus_distance = value;
    }
    if let Some(mode) = still.glass {
        session.glass_mode = mode;
    }
    if let Some(value) = still.stochastic_gi {
        session.stochastic_gi = value;
    }
    if let Some(value) = still.orthographic {
        session.orthographic = value;
    }
    fit(session, still, true);
    saved
}

/// Fit every `(yaw, pitch)` in degrees. One angle centres its silhouette;
/// several keep the farthest distance and the middle of the bounds, so a
/// turnaround shares one centre and one scale. Leaves the first angle set.
pub fn fit_all(session: &mut Session, still: &Still, angles: &[(f32, f32)]) {
    let recentre = angles.len() == 1;
    let mut distance: f32 = 0.0;
    for (yaw, pitch) in angles.iter().rev() {
        session.yaw = yaw.to_radians();
        session.pitch = pitch.to_radians();
        fit(session, still, recentre);
        distance = distance.max(session.distance);
    }
    session.distance = distance;
}

/// Frame `still.frame`, or every visible posed cell, at the session's yaw
/// and pitch so it fills the picture less `still.margin` on each side, then
/// scale the distance by `still.distance`. Call again after the yaw, pitch,
/// or pose changes.
pub fn fit(session: &mut Session, still: &Still, recentre: bool) {
    let cells;
    let frame = match &still.frame {
        Some(frame) => frame,
        None => match crate::trace::Frame::cells(session, None) {
            Some(found) => {
                cells = found;
                &cells
            }
            None => {
                session.target = glam::Vec3::ZERO;
                session.distance = 24.0;
                return;
            }
        },
    };
    let aspect = still.width as f32 / still.height.max(1) as f32;
    let fill = (1.0 - 2.0 * still.margin).clamp(0.05, 1.0);
    crate::trace::fit_frame(session, frame, aspect, fill, recentre);
    match still.pixels_per_voxel {
        Some(ppv) if session.orthographic => {
            session.distance = crate::trace::ortho_distance_for(ppv, still.height);
        }
        _ => session.distance *= still.distance,
    }
}

fn restore(session: &mut Session, saved: Saved) {
    session.yaw = saved.yaw;
    session.pitch = saved.pitch;
    session.distance = saved.distance;
    session.target = saved.target;
    session.max_bounces = saved.max_bounces;
    session.max_samples = saved.max_samples;
    session.aces = saved.aces;
    session.denoise = saved.denoise;
    session.denoiser = saved.denoiser;
    session.denoise_quality = saved.denoise_quality;
    session.atmospheric_sky = saved.atmospheric_sky;
    session.sky_intensity = saved.sky_intensity;
    session.sun_intensity = saved.sun_intensity;
    session.aperture = saved.aperture;
    session.focus_distance = saved.focus_distance;
    session.glass_mode = saved.glass_mode;
    session.stochastic_gi = saved.stochastic_gi;
    session.orthographic = saved.orthographic;
    session.power_weighted_nee = saved.power_weighted_nee;
    session.nee_ris = saved.nee_ris;
    session.direct_clamp = saved.direct_clamp;
    session.indirect_clamp = saved.indirect_clamp;
    session.bloom = saved.bloom;
    session.bloom_threshold = saved.bloom_threshold;
    session.bloom_intensity = saved.bloom_intensity;
    session.bloom_radius = saved.bloom_radius;
    session.horizon_softness = saved.horizon_softness;
    session.sun_elevation = saved.sun_elevation;
    session.sun_azimuth = saved.sun_azimuth;
    session.sun_disc = saved.sun_disc;
    session.sun_color = saved.sun_color;
    session.render_background = saved.render_background;
    session.ema_floor = saved.ema_floor;
    session.adaptive_sampling = saved.adaptive_sampling;
    session.noise_threshold = saved.noise_threshold;
    session.adaptive_min_samples = saved.adaptive_min_samples;
}

#[cfg(test)]
pub fn render_cpu(session: &mut Session, still: &Still) -> Image {
    let saved = apply(session, still);
    let image = trace::render_still(
        session,
        still.width,
        still.height,
        still.samples,
        still.seed,
    );
    restore(session, saved);
    image
}

pub fn prepare(session: &mut Session, still: &Still) -> Saved {
    apply(session, still)
}

pub fn finish(session: &mut Session, saved: Saved) {
    restore(session, saved);
}
