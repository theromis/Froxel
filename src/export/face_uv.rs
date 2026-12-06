//! Face UVs: a `TEXCOORD_0` step on every exposed face. Froxel only sets
//! the coordinate; what it does is the game shader's (one that lights a face
//! while a running time is near its `x` makes the model twinkle face by
//! face instead of flashing as a whole).
//!
//! Each face gets `x = k / steps` for one `k` in `0..=steps`, and `y = 1 -
//! x`, on all of its vertices. `k` is a hash of the seed, the face's world
//! cell, and its direction, not a running random number, so an edit in one
//! place leaves every other face's value alone and a re-export is byte for
//! byte the same. A merged quad takes the value of its first cell (the
//! lowest along both of its axes); a polygon outside the greedy merge (a
//! strand box face, a bevelled cell's polygon) hashes its centre and normal.
//!
//! The setting is the document's (`Session::face_uv`, MCP `set_face_uv`,
//! saved in the `MVFU` chunk); an export may override it.

use crate::state::Cell;

/// The step count a new face UV takes.
pub const DEFAULT_STEPS: u32 = 10;
/// The most steps: values one thousandth apart.
pub const MAX_STEPS: u32 = 1000;
/// `MVFU` chunk version.
pub const MVFU_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FaceUv {
    pub seed: u32,
    /// `x` takes `steps + 1` values, `0, 1/steps .. 1`. At least 1.
    pub steps: u32,
}

impl Default for FaceUv {
    fn default() -> Self {
        Self {
            seed: 0,
            steps: DEFAULT_STEPS,
        }
    }
}

/// SplitMix64's finaliser: every input bit reaches every output bit.
fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

impl FaceUv {
    fn hash(&self, words: [u64; 4]) -> u32 {
        let mut h = mix(self.seed as u64 ^ 0x4655_5600);
        for word in words {
            h = mix(h ^ word);
        }
        (h % (self.steps.max(1) as u64 + 1)) as u32
    }

    /// The step `k` of the face of world cell `cell` facing `face` (the
    /// exporter's face order: +X, -X, +Y, -Y, +Z, -Z).
    pub fn step(&self, cell: Cell, face: usize) -> u32 {
        self.hash([
            cell.0 as u32 as u64,
            cell.1 as u32 as u64,
            cell.2 as u32 as u64,
            face as u64,
        ])
    }

    /// The step of a polygon outside the greedy merge, from its centre (to
    /// 1/1024 of a cell) and its normal.
    pub fn poly_step(&self, points: &[[f32; 3]], normal: [f32; 3]) -> u32 {
        let mut centre = [0.0f64; 3];
        for point in points {
            for axis in 0..3 {
                centre[axis] += point[axis] as f64;
            }
        }
        let n = points.len().max(1) as f64;
        let q = |value: f64| (value * 1024.0).round() as i64 as u64;
        let dir = (q(normal[0] as f64) & 0xffff)
            | (q(normal[1] as f64) & 0xffff) << 16
            | (q(normal[2] as f64) & 0xffff) << 32
            | 1 << 48;
        self.hash([q(centre[0] / n), q(centre[1] / n), q(centre[2] / n), dir])
    }

    /// `(x, y)` of step `k`: `x = k / steps`, `y = 1 - x`.
    pub fn uv(&self, k: u32) -> [f32; 2] {
        let x = k as f32 / self.steps.max(1) as f32;
        [x, 1.0 - x]
    }

    /// The `MVFU` chunk body: version, seed, steps.
    pub fn encode(&self) -> Vec<u8> {
        let mut body = MVFU_VERSION.to_le_bytes().to_vec();
        body.extend_from_slice(&self.seed.to_le_bytes());
        body.extend_from_slice(&self.steps.to_le_bytes());
        body
    }

    pub fn decode(body: &[u8]) -> Result<FaceUv, String> {
        if body.len() != 12 {
            return Err("MVFU chunk has the wrong length".into());
        }
        let word = |at: usize| u32::from_le_bytes(body[at..at + 4].try_into().unwrap());
        let steps = word(8);
        if !(1..=MAX_STEPS).contains(&steps) {
            return Err(format!("MVFU steps {steps} is outside 1..={MAX_STEPS}"));
        }
        Ok(FaceUv {
            seed: word(4),
            steps,
        })
    }
}

#[cfg(test)]
#[path = "../../tests/face_uv.rs"]
mod tests;
