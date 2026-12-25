//! Adaptive sampling, the way Blender Cycles does it.
//!
//! Every pixel keeps a second sum of its odd samples (the half buffer).
//! Every [`STEP`] samples from `min_samples` on, its error is the gap between
//! the mean of all its samples and the mean of the odd ones, over the square
//! root of its brightness (Cycles' `film_adaptive_sampling_convergence_check`).
//! A pixel stops only when it and its eight neighbours are under the
//! threshold (Cycles' x and y filter passes), so one lucky pixel in a noisy
//! patch keeps going. With a background, the gap in coverage (the share of
//! samples that hit a cell) counts too, so a rim keeps sampling even where
//! the model is black. `trace.wgsl` (`adapt_main`) is the same check.
//!
//! The odd samples are half of the pixel's Sobol-Burley sequence: each is
//! uniform on its own, so their mean is unbiased, but half a stratified set
//! is less even than the whole, so the gap overstates the noise a little and
//! a pixel stops late rather than early.

use crate::state::Session;

/// Samples between two convergence checks. Even, so the odd samples are
/// exactly half of a pixel's samples at every check.
pub const STEP: u32 = 4;

/// What the session asks of adaptive sampling.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Adaptive {
    pub threshold: f32,
    pub min_samples: u32,
}

impl Adaptive {
    /// The session's adaptive sampling, or `None` when it is off.
    pub fn from_session(session: &Session) -> Option<Self> {
        session.adaptive_sampling.then(|| Self {
            threshold: session.noise_threshold.clamp(0.001, 1.0),
            min_samples: (session.adaptive_min_samples.clamp(4, 8192) as u32)
                .next_multiple_of(STEP),
        })
    }

    /// Whether the check runs once `traced` samples are in, of `cap`.
    pub fn checks_at(&self, traced: u32, cap: u32) -> bool {
        traced.is_multiple_of(STEP) && traced >= self.min_samples && traced < cap
    }

    /// The samples from `traced` to the next count that [`Self::checks_at`]
    /// can take. A sweep that adds more passes that check by.
    pub fn until_check(traced: u32) -> u32 {
        STEP - traced % STEP
    }
}

/// The adaptive state of a CPU frame.
#[derive(Clone)]
pub(super) struct State {
    pub settings: Adaptive,
    /// Colour and hit count summed over the odd samples.
    pub half: Vec<[f32; 4]>,
    /// The sample count a pixel stopped at; 0 while it is still tracing.
    pub stopped: Vec<u32>,
}

impl State {
    pub fn new(settings: Adaptive, pixels: usize) -> Self {
        Self {
            settings,
            half: vec![[0.0; 4]; pixels],
            stopped: vec![0; pixels],
        }
    }
}

/// A pixel's noise estimate from its sums over `n` samples (`n` even).
/// `hits` and `half_hits` count only with a background.
pub fn error(
    sum: [f32; 3],
    half: [f32; 3],
    hits: f32,
    half_hits: f32,
    n: u32,
    backdrop: bool,
) -> f32 {
    let scale = 1.0 / n.max(1) as f32;
    let mut gap = 0.0;
    let mut intensity = 0.0;
    for c in 0..3 {
        let all = sum[c] * scale;
        let odd = 2.0 * half[c] * scale;
        gap += (all - odd).abs();
        intensity += all;
    }
    let mut error = gap / (1.0e-4 + intensity.max(0.0).sqrt());
    if backdrop {
        error += (hits - 2.0 * half_hits).abs() * scale;
    }
    error
}

/// Stop every pixel of a `width` x `height` frame that has converged with
/// its neighbours after `traced` samples. `converged(i)` is pixel `i`'s own
/// test; a pixel already stopped counts as converged. Returns how many
/// pixels stopped now.
pub fn stop_converged(
    width: usize,
    height: usize,
    stopped: &mut [u32],
    traced: u32,
    converged: impl Fn(usize) -> bool,
) -> usize {
    let own: Vec<bool> = (0..width * height)
        .map(|i| stopped[i] != 0 || converged(i))
        .collect();
    let mut count = 0;
    for y in 0..height {
        for x in 0..width {
            let i = y * width + x;
            if stopped[i] != 0 {
                continue;
            }
            let mut all = true;
            'window: for ny in y.saturating_sub(1)..(y + 2).min(height) {
                for nx in x.saturating_sub(1)..(x + 2).min(width) {
                    if !own[ny * width + nx] {
                        all = false;
                        break 'window;
                    }
                }
            }
            if all {
                stopped[i] = traced;
                count += 1;
            }
        }
    }
    count
}
