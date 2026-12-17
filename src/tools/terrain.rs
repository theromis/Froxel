//! Terrain (MCP `terrain`, `docs/scenes.md`): a heightfield of columns over
//! a local box, rolling hills or an island, with water up to a level,
//! sand at the shore, rock on steep sides, and roads that level the ground
//! along polylines. Deterministic: the heights follow only the seed and the
//! arguments. The box is replaced: cells already in it are cleared first,
//! so a rerun with other arguments reshapes the same ground.

use std::collections::HashMap;

use crate::state::Cell;

/// Most columns a side.
pub const MAX_TERRAIN_SIDE: i32 = 256;
/// Most height above the box floor.
pub const MAX_TERRAIN_HEIGHT: i32 = 128;
/// Most cells one terrain writes.
pub const MAX_TERRAIN_CELLS: usize = 2_000_000;
/// Most roads, and points per road.
pub const MAX_ROADS: usize = 64;
pub const MAX_ROAD_POINTS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerrainKind {
    /// Rolling noise over the whole box.
    Hills,
    /// A noisy mound that falls to the floor toward the box's edge.
    Island,
}

impl TerrainKind {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "hills" => Some(Self::Hills),
            "island" => Some(Self::Island),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TerrainSpec {
    pub kind: TerrainKind,
    /// The box's lowest corner (the floor), in local cells.
    pub origin: Cell,
    /// Columns in x and y.
    pub size: (i32, i32),
    /// Highest ground above the floor.
    pub height: i32,
    /// Cells across one hill (the noise's base wavelength).
    pub feature: f64,
    /// 0..1: how much the finer noise octaves add.
    pub roughness: f64,
    pub seed: u64,
    /// Water fills empty cells up to this height above the floor.
    pub water_level: i32,
    /// Cells under each column's top; `None` fills down to the floor.
    pub depth: Option<i32>,
    /// The top of the ground.
    pub palette: u8,
    /// Under the top; defaults to `palette`.
    pub soil: Option<u8>,
    /// The top of columns at most one cell above the water.
    pub sand: Option<u8>,
    /// The top and sides of columns two or more cells above a neighbour.
    pub rock: Option<u8>,
    /// Water cells; none are written without it.
    pub water: Option<u8>,
    /// The top of road columns; defaults to `palette`.
    pub road: Option<u8>,
    /// Polylines of `[x, y]` local cells.
    pub roads: Vec<Vec<(f64, f64)>>,
    pub road_width: f64,
}

impl Default for TerrainSpec {
    fn default() -> Self {
        Self {
            kind: TerrainKind::Hills,
            origin: (0, 0, 0),
            size: (64, 64),
            height: 16,
            feature: 24.0,
            roughness: 0.5,
            seed: 1,
            water_level: 0,
            depth: None,
            palette: 1,
            soil: None,
            sand: None,
            rock: None,
            water: None,
            road: None,
            roads: Vec::new(),
            road_width: 3.0,
        }
    }
}

/// What a terrain wrote.
#[derive(Debug, Default, PartialEq)]
pub struct Terrain {
    /// `(x, y, z, palette)`, 0 clearing.
    pub writes: Vec<(i32, i32, i32, i32)>,
    pub ground: usize,
    pub water: usize,
    pub road_columns: usize,
    /// The highest column top above the floor.
    pub peak: i32,
}

fn hash(x: i64, y: i64, seed: u64) -> f64 {
    let mut h = seed ^ 0x9e37_79b9_7f4a_7c15;
    h ^= (x as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = h.rotate_left(31) ^ (y as u64).wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^= h >> 31;
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// Smooth value noise in 0..1.
fn value_noise(x: f64, y: f64, seed: u64) -> f64 {
    let (xf, yf) = (x.floor(), y.floor());
    let (xi, yi) = (xf as i64, yf as i64);
    let (tx, ty) = (x - xf, y - yf);
    let (sx, sy) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
    let a = hash(xi, yi, seed);
    let b = hash(xi + 1, yi, seed);
    let c = hash(xi, yi + 1, seed);
    let d = hash(xi + 1, yi + 1, seed);
    let top = a + (b - a) * sx;
    let bottom = c + (d - c) * sx;
    top + (bottom - top) * sy
}

/// Four octaves of value noise, normalized to 0..1.
fn fbm(x: f64, y: f64, spec: &TerrainSpec) -> f64 {
    let mut sum = 0.0;
    let mut weight = 1.0;
    let mut total = 0.0;
    let mut frequency = 1.0 / spec.feature;
    for octave in 0..4u64 {
        sum += weight * value_noise(x * frequency, y * frequency, spec.seed.wrapping_add(octave));
        total += weight;
        weight *= spec.roughness;
        frequency *= 2.0;
    }
    if total > 0.0 {
        sum / total
    } else {
        0.0
    }
}

/// The ground height of column (x, y), in cells above the floor, before
/// roads.
fn natural_height(x: i32, y: i32, spec: &TerrainSpec) -> f64 {
    let (cx, cy) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
    let n = fbm(cx, cy, spec);
    let shape = match spec.kind {
        TerrainKind::Hills => n,
        TerrainKind::Island => {
            let (w, d) = (f64::from(spec.size.0), f64::from(spec.size.1));
            let u = (cx / w) * 2.0 - 1.0;
            let v = (cy / d) * 2.0 - 1.0;
            let r = (u * u + v * v).sqrt();
            // A mound whose coast the noise roughens; zero past the rim.
            (1.15 - r * 1.3 + (n - 0.5) * 0.7).clamp(0.0, 1.0)
        }
    };
    shape * f64::from(spec.height)
}

/// Distance from `p` to segment `a`-`b`, and where along it (0..1).
fn to_segment(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length = dx * dx + dy * dy;
    let t = if length > 0.0 {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (qx, qy) = (a.0 + dx * t, a.1 + dy * t);
    (((p.0 - qx).powi(2) + (p.1 - qy).powi(2)).sqrt(), t)
}

impl TerrainSpec {
    pub fn check(&self) -> Result<(), String> {
        let (w, d) = self.size;
        if !(1..=MAX_TERRAIN_SIDE).contains(&w) || !(1..=MAX_TERRAIN_SIDE).contains(&d) {
            return Err(format!("size is [x, y], each 1..={MAX_TERRAIN_SIDE}"));
        }
        if !(1..=MAX_TERRAIN_HEIGHT).contains(&self.height) {
            return Err(format!("height is 1..={MAX_TERRAIN_HEIGHT}"));
        }
        if !self.feature.is_finite() || !(2.0..=512.0).contains(&self.feature) {
            return Err("feature is 2..=512 cells".into());
        }
        if !self.roughness.is_finite() || !(0.0..=1.0).contains(&self.roughness) {
            return Err("roughness is 0..=1".into());
        }
        if !(0..=MAX_TERRAIN_HEIGHT).contains(&self.water_level) {
            return Err(format!("waterLevel is 0..={MAX_TERRAIN_HEIGHT}"));
        }
        if let Some(depth) = self.depth {
            if !(1..=MAX_TERRAIN_HEIGHT + 1).contains(&depth) {
                return Err(format!("depth is 1..={}", MAX_TERRAIN_HEIGHT + 1));
            }
        }
        if !self.road_width.is_finite() || !(1.0..=32.0).contains(&self.road_width) {
            return Err("roadWidth is 1..=32 cells".into());
        }
        if self.roads.len() > MAX_ROADS {
            return Err(format!("roads holds at most {MAX_ROADS} roads"));
        }
        for road in &self.roads {
            if road.len() < 2 || road.len() > MAX_ROAD_POINTS {
                return Err(format!("each road is 2..={MAX_ROAD_POINTS} [x, y] points"));
            }
        }
        let top = self.height.max(self.water_level);
        let (x, y, z) = self.origin;
        for (lo, hi) in [(x, x + w - 1), (y, y + d - 1), (z, z + top)] {
            if lo < -1024 || hi > 1023 {
                return Err("the terrain box must stay inside -1024..=1023".into());
            }
        }
        for slot in [self.palette].into_iter().chain(
            [self.soil, self.sand, self.rock, self.water, self.road]
                .into_iter()
                .flatten(),
        ) {
            if slot == 0 {
                return Err("terrain palette slots are 1..=255".into());
            }
        }
        Ok(())
    }
}

/// The terrain's writes over `cells` (the object's current cells, whose
/// cells inside the box are cleared).
pub fn terrain(cells: &HashMap<Cell, u8>, spec: &TerrainSpec) -> Result<Terrain, String> {
    spec.check()?;
    let (w, d) = spec.size;
    let (ox, oy, oz) = spec.origin;
    let top = spec.height.max(spec.water_level);
    // Ground heights, then roads level them.
    let mut heights = vec![0i32; (w * d) as usize];
    let natural: Vec<f64> = (0..d)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| natural_height(x, y, spec))
        .collect();
    let at = |x: i32, y: i32| (y * w + x) as usize;
    let sample = |p: (f64, f64)| -> f64 {
        let x = (p.0.floor() as i32 - ox).clamp(0, w - 1);
        let y = (p.1.floor() as i32 - oy).clamp(0, d - 1);
        natural[at(x, y)]
    };
    let mut road_columns = 0;
    let mut on_road = vec![false; heights.len()];
    let half = spec.road_width / 2.0;
    let blend = 2.0;
    for y in 0..d {
        for x in 0..w {
            let ground = natural[at(x, y)];
            let p = (f64::from(x + ox) + 0.5, f64::from(y + oy) + 0.5);
            // The nearest road and its level there.
            let mut nearest: Option<(f64, f64)> = None;
            for road in &spec.roads {
                for pair in road.windows(2) {
                    let (dist, t) = to_segment(p, pair[0], pair[1]);
                    if nearest.is_none_or(|(best, _)| dist < best) {
                        let level = sample(pair[0]) + (sample(pair[1]) - sample(pair[0])) * t;
                        let level = level.max(f64::from(spec.water_level) + 1.0);
                        nearest = Some((dist, level));
                    }
                }
            }
            let mut h = ground;
            if let Some((dist, level)) = nearest {
                if dist <= half {
                    h = level;
                    on_road[at(x, y)] = true;
                    road_columns += 1;
                } else if dist <= half + blend {
                    let k = (dist - half) / blend;
                    h = level + (ground - level) * k;
                }
            }
            heights[at(x, y)] = (h.round() as i32).clamp(0, spec.height.max(1));
        }
    }
    let mut writes = Vec::new();
    // Clear the box first.
    let inside = |c: &Cell| {
        (ox..ox + w).contains(&c.0) && (oy..oy + d).contains(&c.1) && (oz..=oz + top).contains(&c.2)
    };
    for cell in cells.keys().filter(|c| inside(c)) {
        writes.push((cell.0, cell.1, cell.2, 0));
    }
    let mut done = Terrain {
        road_columns,
        ..Terrain::default()
    };
    let soil = spec.soil.unwrap_or(spec.palette);
    for y in 0..d {
        for x in 0..w {
            let h = heights[at(x, y)];
            done.peak = done.peak.max(h);
            let steep = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dy)| {
                let (nx, ny) = (x + dx, y + dy);
                (0..w).contains(&nx) && (0..d).contains(&ny) && h - heights[at(nx, ny)] >= 2
            });
            let road = on_road[at(x, y)];
            let surface = if road {
                spec.road.unwrap_or(spec.palette)
            } else if let (true, Some(rock)) = (steep, spec.rock) {
                rock
            } else if let (true, Some(sand)) = (h <= spec.water_level + 1, spec.sand) {
                sand
            } else {
                spec.palette
            };
            let side = if steep && !road {
                spec.rock.unwrap_or(soil)
            } else {
                soil
            };
            let bottom = match spec.depth {
                Some(depth) => (h - depth + 1).max(0),
                None => 0,
            };
            for z in bottom..=h {
                let slot = if z == h { surface } else { side };
                writes.push((x + ox, y + oy, z + oz, i32::from(slot)));
                done.ground += 1;
            }
            if let Some(water) = spec.water {
                for z in h + 1..=spec.water_level {
                    writes.push((x + ox, y + oy, z + oz, i32::from(water)));
                    done.water += 1;
                }
            }
            if done.ground + done.water > MAX_TERRAIN_CELLS {
                return Err(format!(
                    "the terrain writes more than {MAX_TERRAIN_CELLS} cells; use a smaller size or a depth"
                ));
            }
        }
    }
    done.writes = writes;
    Ok(done)
}

#[cfg(test)]
#[path = "../../tests/terrain.rs"]
mod tests;
