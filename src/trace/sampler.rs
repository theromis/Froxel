//! The path tracer's random numbers: a scrambled Sobol sequence per pixel
//! (Burley 2020, "Practical Hash-based Owen Scrambling", the sampler Cycles
//! calls Sobol-Burley). `trace.wgsl` has the same functions, bit for bit.
//!
//! A pixel's numbers depend only on its position, the seed, the sample
//! index, and how many numbers the path has drawn, so a frame is the same on
//! every run and every frame of a sequence with the same seed has the same
//! noise. Each draw takes a new dimension pair: the first two of Sobol's,
//! whose points fill the square evenly at every power of two, Owen-scrambled
//! by a hash of the pixel seed and the dimension, with the sample index
//! shuffled the same way so the pairs of a path do not correlate.

/// The sampler of one camera sample of one pixel.
pub(super) struct Sampler {
    seed: u32,
    index: u32,
    dim: u32,
}

impl Sampler {
    pub(super) fn new(x: u32, y: u32, sample: u32, seed: u32) -> Self {
        Self {
            seed: pixel_seed(x, y, seed),
            index: sample,
            dim: 0,
        }
    }

    /// The next point of the unit square: two numbers in `0..1` stratified
    /// together over the samples. Use it for any pair that shapes one
    /// direction or point (pixel jitter, lens, hemisphere, GGX).
    pub(super) fn next_2d(&mut self) -> (f32, f32) {
        let seed = hash(self.seed ^ self.dim.wrapping_mul(0x9e37_79b9));
        self.dim += 1;
        let index = nested_uniform_scramble(self.index, seed);
        let x = nested_uniform_scramble(index.reverse_bits(), hash(seed ^ 0xa511_e9b3));
        let y = nested_uniform_scramble(sobol_1(index), hash(seed ^ 0x63d8_3595));
        (unit(x), unit(y))
    }

    /// One number in `0..1`, the first of a fresh pair.
    pub(super) fn next_f32(&mut self) -> f32 {
        self.next_2d().0
    }
}

/// The seed of a frame: `seed` alone, or with `animated` mixed with `frame`
/// so every frame of a sequence has its own noise.
pub fn frame_seed(seed: u32, frame: u32, animated: bool) -> u32 {
    if animated {
        hash(seed ^ hash(frame.wrapping_add(0x6a09_e667)))
    } else {
        seed
    }
}

fn pixel_seed(x: u32, y: u32, seed: u32) -> u32 {
    hash(x.wrapping_add(hash(y.wrapping_add(hash(seed)))))
}

/// `lowbias32` (Wellons): every input bit reaches every output bit.
pub(super) fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

/// Sobol's second dimension (`x + 1`), as bits of `0..1` from the top.
fn sobol_1(mut index: u32) -> u32 {
    let mut v = 1u32 << 31;
    let mut out = 0;
    while index != 0 {
        if index & 1 != 0 {
            out ^= v;
        }
        index >>= 1;
        v ^= v >> 1;
    }
    out
}

/// A hash where each bit depends only on the bits below it (Vegdahl's
/// improved Laine-Karras permutation).
fn laine_karras(mut x: u32, seed: u32) -> u32 {
    x ^= x.wrapping_mul(0x3d20_adea);
    x = x.wrapping_add(seed);
    x = x.wrapping_mul((seed >> 16) | 1);
    x ^= x.wrapping_mul(0x0552_6c56);
    x ^= x.wrapping_mul(0x53a2_2864);
    x
}

/// Owen scrambling: each bit flipped by a hash of the bits above it.
fn nested_uniform_scramble(x: u32, seed: u32) -> u32 {
    laine_karras(x.reverse_bits(), seed).reverse_bits()
}

fn unit(bits: u32) -> f32 {
    (bits >> 8) as f32 / 16_777_216.0
}

#[cfg(test)]
#[path = "../../tests/trace_sampler.rs"]
mod tests;
