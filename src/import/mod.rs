//! Mesh import: a `.glb`, `.gltf`, or `.obj` turned into coloured cells.
//!
//! [`load`] reads the file into one triangle soup in file space: every
//! primitive of every node of the default glTF scene under its node
//! transform, or every face of an OBJ, with the base-colour texture, factor,
//! and vertex colours each triangle needs. [`voxelize`] places the soup in
//! cell space (up axis, rotation, size, anchor), marks every cell a triangle
//! touches (the shell), fills the inside when solid (everything a flood from
//! the box border cannot reach; an open mesh has its openings sealed first,
//! see [`seal_votes`]) or by parity (a majority vote of ray parity along X,
//! Y, and Z), and colours each shell cell at the nearest
//! point of its nearest triangle; inside cells take the colour of the nearest
//! shell cell. [`quantize`] maps those colours into the document palette.
//!
//! Marking every touched cell keeps every part but fattens it: at 20 to 60
//! cells a creature's legs and fins merge into lumps. With [`Coverage`] the
//! mesh is voxelized again at 2 to 4 times the resolution and a cell is kept
//! when that share of it is solid, so the form is as tight as it is; a part
//! thinner than a cell (a fin, an ear, a leg) then keeps the one cell its
//! midline crosses instead of vanishing under half a cell's coverage, as a
//! voxel remesher keeps thin sheets.

use std::collections::{HashMap, VecDeque};

use glam::{DMat3, DVec3};

use crate::paths::shown;
use crate::state::Cell;

/// A file a mesh names beside itself: a relative path under `dir`. An
/// absolute path, a drive letter, or a URI scheme (`file:`, `http:`) is
/// refused, so a mesh cannot pull in an arbitrary file by name.
pub(crate) fn beside(dir: &std::path::Path, name: &str) -> Result<std::path::PathBuf, String> {
    let name = name.replace('\\', "/");
    let bytes = name.as_bytes();
    let drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    let scheme = name.split_once(':').is_some_and(|(head, _)| {
        head.len() > 1
            && head
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
    });
    if name.starts_with('/') || drive || scheme || std::path::Path::new(&name).is_absolute() {
        return Err(format!("`{name}` is not a path relative to the mesh"));
    }
    Ok(crate::paths::beside(dir, &name))
}

/// Read a file that a mesh names beside itself.
fn read_part(file: &std::path::Path) -> Result<Vec<u8>, String> {
    crate::fs::read(file).map_err(|err| {
        let name = shown(file);
        if cfg!(target_arch = "wasm32") {
            format!("Could not read {name}: choose it together with the mesh")
        } else {
            format!("Could not read {name}: {err}")
        }
    })
}

mod gltf;
mod image;
mod obj;
mod palette;

pub(crate) use palette::{quantize, PaletteFit};

/// Most cells one import writes.
pub const MAX_CELLS: usize = 2_000_000;
/// Most triangles one import reads.
pub const MAX_TRIANGLES: usize = 4_000_000;
/// The longest axis of an import, in cells.
pub const MAX_SIDE: usize = 256;
/// A face that lands on a cell boundary (each face of a cube at `size`
/// cells) is moved half of this against its normal, into the cell behind
/// it, and a cell is tested a quarter of it smaller, so an edge that only
/// touches a cell's side does not take it.
const INSET: f64 = 1e-3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Wrap {
    Repeat,
    Clamp,
    Mirror,
}

/// A decoded texture, sRGB RGBA rows from the top.
#[derive(Clone, Debug)]
pub(crate) struct Texture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<[u8; 4]>,
    pub wrap: [Wrap; 2],
}

impl Texture {
    /// Bilinear sample at a glTF texture coordinate (origin at the top
    /// left), in linear RGBA.
    fn sample(&self, uv: [f64; 2]) -> [f64; 4] {
        let x = uv[0] * f64::from(self.width) - 0.5;
        let y = uv[1] * f64::from(self.height) - 0.5;
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let mut out = [0.0; 4];
        for (dx, dy, weight) in [
            (0, 0, (1.0 - fx) * (1.0 - fy)),
            (1, 0, fx * (1.0 - fy)),
            (0, 1, (1.0 - fx) * fy),
            (1, 1, fx * fy),
        ] {
            let px = wrap(x0 as i64 + dx, self.width, self.wrap[0]);
            let py = wrap(y0 as i64 + dy, self.height, self.wrap[1]);
            let texel = self.rgba[py * self.width as usize + px];
            for c in 0..3 {
                out[c] += weight * to_linear(texel[c]);
            }
            out[3] += weight * f64::from(texel[3]) / 255.0;
        }
        out
    }
}

fn wrap(i: i64, size: u32, mode: Wrap) -> usize {
    let n = i64::from(size);
    let at = match mode {
        Wrap::Clamp => i.clamp(0, n - 1),
        Wrap::Repeat => i.rem_euclid(n),
        Wrap::Mirror => {
            let period = i.rem_euclid(2 * n);
            if period < n {
                period
            } else {
                2 * n - 1 - period
            }
        }
    };
    at as usize
}

/// A material's base colour: a linear factor and an optional texture.
#[derive(Clone, Debug)]
pub(crate) struct Material {
    pub color: [f64; 4],
    /// Index into [`Mesh::textures`].
    pub texture: Option<usize>,
    /// `KHR_texture_transform` as `u' = a u + b v + e`, `v' = c u + d v + f`.
    pub transform: Option<[f64; 6]>,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            color: [1.0; 4],
            texture: None,
            transform: None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Triangle {
    pub v: [u32; 3],
    /// Index into [`Mesh::materials`].
    pub material: u32,
}

/// Triangles in file space. `uvs` and `colors` have one entry per position;
/// a vertex without them has `[0, 0]` and white.
#[derive(Clone, Debug, Default)]
pub(crate) struct Mesh {
    pub positions: Vec<[f64; 3]>,
    pub uvs: Vec<[f64; 2]>,
    /// Linear RGBA.
    pub colors: Vec<[f64; 4]>,
    pub triangles: Vec<Triangle>,
    pub materials: Vec<Material>,
    pub textures: Vec<Texture>,
    /// glTF primitives, or OBJ material groups, that gave triangles.
    pub primitives: usize,
    /// What the file asked for that import skips, such as a WebP texture.
    pub warnings: Vec<String>,
}

impl Mesh {
    /// Append a vertex.
    pub(crate) fn push_vertex(&mut self, position: [f64; 3], uv: [f64; 2], color: [f64; 4]) -> u32 {
        self.positions.push(position);
        self.uvs.push(uv);
        self.colors.push(color);
        (self.positions.len() - 1) as u32
    }

    pub(crate) fn push_triangle(&mut self, v: [u32; 3], material: u32) -> Result<(), String> {
        if self.triangles.len() >= MAX_TRIANGLES {
            return Err(format!(
                "the mesh has more than {MAX_TRIANGLES} triangles; decimate it first"
            ));
        }
        if v[0] != v[1] && v[1] != v[2] && v[0] != v[2] {
            self.triangles.push(Triangle { v, material });
        }
        Ok(())
    }

    /// The linear colour an unlit material draws: nearest texel times the
    /// base-colour factor and the vertex colours.
    pub(crate) fn unlit_color(&self, triangle: &Triangle, bary: [f64; 3]) -> [f64; 4] {
        let mut out = [0.0; 4];
        for (c, channel) in out.iter_mut().enumerate() {
            *channel = (0..3)
                .map(|k| bary[k] * self.colors[triangle.v[k] as usize][c])
                .sum::<f64>();
        }
        let Some(material) = self.materials.get(triangle.material as usize) else {
            return out;
        };
        for (c, channel) in out.iter_mut().enumerate() {
            *channel *= material.color[c];
        }
        if let Some(texture) = material.texture.and_then(|t| self.textures.get(t)) {
            let mut uv = [0.0; 2];
            for (k, &weight) in bary.iter().enumerate() {
                let at = self.uvs[triangle.v[k] as usize];
                uv[0] += weight * at[0];
                uv[1] += weight * at[1];
            }
            let x = (uv[0] * f64::from(texture.width)).floor() as i64;
            let y = (uv[1] * f64::from(texture.height)).floor() as i64;
            let px = wrap(x, texture.width, texture.wrap[0]);
            let py = wrap(y, texture.height, texture.wrap[1]);
            let texel = texture.rgba[py * texture.width as usize + px];
            for c in 0..3 {
                out[c] *= to_linear(texel[c]);
            }
            out[3] *= f64::from(texel[3]) / 255.0;
        }
        out
    }

    fn color_at(&self, triangle: &Triangle, bary: [f64; 3], colors: Colors) -> [f64; 4] {
        let mut out = [1.0; 4];
        let material = self.materials.get(triangle.material as usize);
        for (c, channel) in out.iter_mut().enumerate() {
            *channel = (0..3)
                .map(|k| bary[k] * self.colors[triangle.v[k] as usize][c])
                .sum::<f64>();
        }
        if colors == Colors::Vertex {
            return out;
        }
        let Some(material) = material else {
            return out;
        };
        for (c, channel) in out.iter_mut().enumerate() {
            *channel *= material.color[c];
        }
        if let Some(texture) = material.texture.and_then(|t| self.textures.get(t)) {
            let mut uv = [0.0; 2];
            for (k, &weight) in bary.iter().enumerate() {
                let at = self.uvs[triangle.v[k] as usize];
                uv[0] += weight * at[0];
                uv[1] += weight * at[1];
            }
            if let Some([a, b, c, d, e, f]) = material.transform {
                uv = [a * uv[0] + b * uv[1] + e, c * uv[0] + d * uv[1] + f];
            }
            let texel = texture.sample(uv);
            for c in 0..4 {
                out[c] *= texel[c];
            }
        }
        out
    }
}

/// Read a `.glb`, `.gltf`, or `.obj` (with its `.mtl` and textures).
pub(crate) fn load(path: &std::path::Path) -> Result<Mesh, String> {
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase);
    let mesh = match extension.as_deref() {
        Some("glb" | "gltf") => gltf::load(path)?,
        Some("obj") => obj::load(path)?,
        _ => {
            return Err(format!(
                "{} is not a .glb, .gltf, or .obj mesh",
                shown(path)
            ))
        }
    };
    if mesh.triangles.is_empty() {
        return Err(format!("{} has no triangles", shown(path)));
    }
    Ok(mesh)
}

/// Which way is up in the file. glTF and most OBJ exports are Y-up; cells
/// are Z-up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Up {
    Y,
    Z,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Fit {
    /// Cells along the longest axis.
    Cells(f64),
    /// Cells per file unit (1 / voxel size in metres for a glTF).
    Scale(f64),
}

/// Which point of the placed mesh's box lands on `position`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Anchor {
    /// The low corner.
    Min,
    /// The centre.
    Center,
    /// The centre of the bottom face.
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Colors {
    /// Base-colour texture times factor times vertex colours.
    Auto,
    /// Vertex colours only.
    Vertex,
    /// No colour; the caller paints one slot.
    None,
}

#[derive(Clone, Debug)]
pub(crate) struct Voxelize {
    pub fit: Fit,
    pub up: Up,
    /// Degrees about X, then Y, then Z (cell axes), after the up axis.
    pub rotation: [f64; 3],
    pub anchor: Anchor,
    /// Cell coordinates the anchor lands on (a cell corner).
    pub position: [f64; 3],
    pub fill: Fill,
    pub colors: Colors,
    /// Keep cells by their solid share instead of every touched cell.
    pub coverage: Option<Coverage>,
}

/// How a coverage voxelization keeps cells.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Coverage {
    /// Share of a cell (from the finer voxelization) that must be solid,
    /// 0..1.
    pub share: f64,
    /// A part thinner than a cell keeps the cell its midline crosses.
    pub keep_thin: bool,
}

/// The finest grid side a coverage voxelization uses, in fine cells.
const FINE_SIDE: usize = 512;
/// Most fine cells a coverage voxelization holds.
const FINE_CELLS: usize = 24_000_000;

/// What a coverage voxelization kept.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Covered {
    /// Fine cells per cell along an axis.
    pub fine: i32,
    /// Cells every touched cell would have given.
    pub touched: usize,
    /// Cells kept only because a thin part's midline crosses them.
    pub thin: usize,
}

/// How [`voxelize`] fills the inside of the shell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fill {
    /// Every cell a flood of the outside from the box border cannot reach.
    /// An open mesh (an edge with one face) first has its openings sealed
    /// by cells enclosed in at least [`SEAL_VOTES`] of 26 directions, so a
    /// hole, a seam, or an open underside does not let the flood in.
    Solid,
    /// A majority vote of ray parity along X, Y, and Z.
    Parity,
    /// The shell alone.
    Shell,
}

/// Of the 26 directions to the neighbours of a cell, how many must meet the
/// shell before the box border for the cell to seal an opening. 17 is the
/// upper hemisphere plus the horizon: a bowl open below is sealed at its
/// rim plane, and a cell under the rim is not.
pub(crate) const SEAL_VOTES: u8 = 17;

pub(crate) struct Voxels {
    /// Every cell with its sRGB colour, sorted.
    pub cells: Vec<(Cell, [u8; 3])>,
    pub shell: usize,
    /// Cells per file unit.
    pub scale: f64,
    pub min: Cell,
    pub max: Cell,
    /// Edges of exactly one triangle once equal positions are welded: 0 for
    /// a watertight mesh.
    pub open_edges: usize,
    /// With [`Voxelize::coverage`], what it kept.
    pub covered: Option<Covered>,
}

struct Hit {
    dist2: f64,
    triangle: u32,
    bary: [f64; 3],
}

/// Place `mesh` in cell space and fill its cells. Refused before anything is
/// written when it would be more than [`MAX_SIDE`] cells on an axis or more
/// than [`MAX_CELLS`] cells.
pub(crate) fn voxelize(mesh: &Mesh, options: &Voxelize) -> Result<Voxels, String> {
    let touched = voxelize_within(mesh, options, MAX_SIDE, MAX_CELLS)?;
    match options.coverage {
        None => Ok(touched),
        Some(coverage) => cover(mesh, options, coverage, touched),
    }
}

/// Floor division of a cell coordinate.
fn floor_div(v: i32, k: i32) -> i32 {
    v.div_euclid(k)
}

/// `touched` (every cell the surface touches, coloured) cut down to the
/// cells `coverage` keeps, from a voxelization `fine` times finer.
fn cover(
    mesh: &Mesh,
    options: &Voxelize,
    coverage: Coverage,
    touched: Voxels,
) -> Result<Voxels, String> {
    if !(0.0..=1.0).contains(&coverage.share) {
        return Err("coverage must be 0..1".into());
    }
    let side = (0..3)
        .map(|a| match a {
            0 => touched.max.0 - touched.min.0 + 1,
            1 => touched.max.1 - touched.min.1 + 1,
            _ => touched.max.2 - touched.min.2 + 1,
        })
        .max()
        .unwrap_or(1)
        .max(1) as usize;
    let k = (FINE_SIDE / side).min(4) as i32;
    if k < 2 {
        return Err(format!(
            "coverage needs at most {} cells along the longest axis",
            FINE_SIDE / 2
        ));
    }
    let fine_options = Voxelize {
        fit: Fit::Scale(touched.scale * f64::from(k)),
        position: options.position.map(|v| v * f64::from(k)),
        colors: Colors::None,
        coverage: None,
        ..options.clone()
    };
    let fine = voxelize_within(mesh, &fine_options, FINE_SIDE + 8, FINE_CELLS)
        .map_err(|err| format!("coverage: {err}"))?;
    let solid: std::collections::HashSet<Cell> = fine.cells.iter().map(|(c, _)| *c).collect();
    let coarse = |c: Cell| (floor_div(c.0, k), floor_div(c.1, k), floor_div(c.2, k));
    // A fine cell on the surface of the fine solid is, on average, half
    // inside the mesh (the fine pass also keeps every touched cell).
    let mut share: HashMap<Cell, f64> = HashMap::new();
    for &c in &solid {
        let surface = [
            (1, 0, 0),
            (-1, 0, 0),
            (0, 1, 0),
            (0, -1, 0),
            (0, 0, 1),
            (0, 0, -1),
        ]
        .iter()
        .any(|(dx, dy, dz)| !solid.contains(&(c.0 + dx, c.1 + dy, c.2 + dz)));
        *share.entry(coarse(c)).or_default() += if surface { 0.5 } else { 1.0 };
    }
    let need = coverage.share * f64::from(k * k * k);
    let mut keep: std::collections::HashSet<Cell> = share
        .iter()
        .filter(|(_, n)| **n >= need.max(1e-9))
        .map(|(c, _)| *c)
        .collect();
    let mut thin = 0;
    if coverage.keep_thin {
        // A fine cell in a solid run shorter than a cell along an axis, in
        // a cell the share did not keep, is part of something thinner than
        // a cell. Its run's middle along each such axis picks the cell.
        let mut lost: HashMap<Cell, Cell> = HashMap::new();
        for &c in &solid {
            if keep.contains(&coarse(c)) {
                continue;
            }
            let mut at = [c.0, c.1, c.2];
            let mut any = false;
            for axis in 0..3 {
                let step = |p: [i32; 3], d: i32| {
                    let mut q = p;
                    q[axis] += d;
                    q
                };
                let has = |p: [i32; 3]| solid.contains(&(p[0], p[1], p[2]));
                let p = [c.0, c.1, c.2];
                let (mut lo, mut hi) = (p, p);
                let mut run = 1;
                while run < k && has(step(lo, -1)) {
                    lo = step(lo, -1);
                    run += 1;
                }
                while run < k && has(step(hi, 1)) {
                    hi = step(hi, 1);
                    run += 1;
                }
                if run < k {
                    let mid = (f64::from(lo[axis]) + f64::from(hi[axis])) / 2.0 + 0.5;
                    at[axis] = (mid.floor() as i32).clamp(lo[axis], hi[axis]);
                    any = true;
                }
            }
            if any {
                lost.insert(c, coarse((at[0], at[1], at[2])));
            }
        }
        // Only a thin part that reaches a whole cell counts: a fin, an ear,
        // or a leg, not a bump on the surface that pokes out of a kept cell
        // by less than one.
        let mut seen: std::collections::HashSet<Cell> = std::collections::HashSet::new();
        let mut starts: Vec<Cell> = lost.keys().copied().collect();
        starts.sort_unstable();
        for start in starts {
            if !seen.insert(start) {
                continue;
            }
            let mut part = vec![start];
            let mut head = 0;
            let (mut lo, mut hi) = ([start.0, start.1, start.2], [start.0, start.1, start.2]);
            while head < part.len() {
                let c = part[head];
                head += 1;
                for (i, v) in [c.0, c.1, c.2].into_iter().enumerate() {
                    lo[i] = lo[i].min(v);
                    hi[i] = hi[i].max(v);
                }
                for dz in -1..=1 {
                    for dy in -1..=1 {
                        for dx in -1..=1 {
                            let n = (c.0 + dx, c.1 + dy, c.2 + dz);
                            if lost.contains_key(&n) && seen.insert(n) {
                                part.push(n);
                            }
                        }
                    }
                }
            }
            let reach = (0..3).map(|i| hi[i] - lo[i] + 1).max().unwrap_or(1);
            if reach < k {
                continue;
            }
            for c in part {
                if keep.insert(lost[&c]) {
                    thin += 1;
                }
            }
        }
    }
    let total = touched.cells.len();
    let cells: Vec<(Cell, [u8; 3])> = touched
        .cells
        .into_iter()
        .filter(|(c, _)| keep.contains(c))
        .collect();
    if cells.is_empty() {
        return Err("coverage kept no cell: lower coverage or raise size".into());
    }
    let set: std::collections::HashSet<Cell> = cells.iter().map(|(c, _)| *c).collect();
    let surface = cells
        .iter()
        .filter(|((x, y, z), _)| {
            [
                (1, 0, 0),
                (-1, 0, 0),
                (0, 1, 0),
                (0, -1, 0),
                (0, 0, 1),
                (0, 0, -1),
            ]
            .iter()
            .any(|(dx, dy, dz)| !set.contains(&(x + dx, y + dy, z + dz)))
        })
        .count();
    let min = cells
        .iter()
        .fold((i32::MAX, i32::MAX, i32::MAX), |m, (c, _)| {
            (m.0.min(c.0), m.1.min(c.1), m.2.min(c.2))
        });
    let max = cells
        .iter()
        .fold((i32::MIN, i32::MIN, i32::MIN), |m, (c, _)| {
            (m.0.max(c.0), m.1.max(c.1), m.2.max(c.2))
        });
    Ok(Voxels {
        cells,
        shell: surface,
        scale: touched.scale,
        min,
        max,
        open_edges: touched.open_edges,
        covered: Some(Covered {
            fine: k,
            touched: total,
            thin,
        }),
    })
}

/// [`voxelize`] with every touched cell, refused past `max_side` cells on
/// an axis or `max_cells` cells.
fn voxelize_within(
    mesh: &Mesh,
    options: &Voxelize,
    max_side: usize,
    max_cells: usize,
) -> Result<Voxels, String> {
    let [rx, ry, rz] = options.rotation.map(f64::to_radians);
    let rotate =
        DMat3::from_rotation_z(rz) * DMat3::from_rotation_y(ry) * DMat3::from_rotation_x(rx);
    // Quarter turns are exact, so a face on a cell boundary stays on it.
    let snap = |v: f64| {
        if (v - v.round()).abs() < 1e-9 {
            v.round()
        } else {
            v
        }
    };
    let rotate = DMat3::from_cols(
        rotate.x_axis.map(snap),
        rotate.y_axis.map(snap),
        rotate.z_axis.map(snap),
    );
    let placed: Vec<DVec3> = mesh
        .positions
        .iter()
        .map(|&[x, y, z]| {
            let p = match options.up {
                Up::Y => DVec3::new(x, -z, y),
                Up::Z => DVec3::new(x, y, z),
            };
            rotate * p
        })
        .collect();
    let mut lo = DVec3::splat(f64::INFINITY);
    let mut hi = DVec3::splat(f64::NEG_INFINITY);
    for triangle in &mesh.triangles {
        for &v in &triangle.v {
            let p = placed[v as usize];
            if !p.is_finite() {
                return Err("the mesh has a vertex that is not a finite number".into());
            }
            lo = lo.min(p);
            hi = hi.max(p);
        }
    }
    let extent = hi - lo;
    let longest = extent.max_element();
    if longest.partial_cmp(&(0.0)) != Some(std::cmp::Ordering::Greater) {
        return Err("the mesh has no extent".into());
    }
    let nominal = match options.fit {
        Fit::Cells(cells) => {
            if !(1.0..=max_side as f64).contains(&cells) {
                return Err(format!("size must be 1..={MAX_SIDE} cells"));
            }
            cells / longest
        }
        Fit::Scale(scale) => {
            if !(scale > 0.0 && scale.is_finite()) {
                return Err("scale must be a positive number".into());
            }
            scale
        }
    };
    let scale = nominal;
    let span = extent * scale;
    // Before the cells are whole numbers, which would wrap.
    if span.max_element() > max_side as f64 + 1.0 {
        let [x, y, z] = span.to_array().map(|side| side.ceil().max(1.0));
        return Err(format!(
            "the mesh would be {x}x{y}x{z} cells; an object is at most {MAX_SIDE} per axis, so lower size or scale"
        ));
    }
    let position = DVec3::from(options.position);
    // A flat axis sits a little above the cell boundary at its anchor.
    let flat = DVec3::select(
        span.cmplt(DVec3::splat(INSET)),
        DVec3::splat(INSET),
        DVec3::ZERO,
    );
    let base = flat
        + match options.anchor {
            Anchor::Min => position,
            Anchor::Center => position - span / 2.0,
            Anchor::Bottom => DVec3::new(
                position.x - span.x / 2.0,
                position.y - span.y / 2.0,
                position.z,
            ),
        };
    let cell_of =
        |p: DVec3| -> Cell { (p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32) };
    let low = cell_of(base);
    let high = cell_of((base + span - DVec3::splat(INSET)).max(base));
    let dims = [
        (high.0 - low.0 + 1) as usize,
        (high.1 - low.1 + 1) as usize,
        (high.2 - low.2 + 1) as usize,
    ];
    if dims.iter().any(|&d| d > max_side) {
        return Err(format!(
            "the mesh would be {}x{}x{} cells; an object is at most {MAX_SIDE} per axis, so lower size or scale",
            dims[0], dims[1], dims[2]
        ));
    }
    let at: Vec<DVec3> = placed.iter().map(|p| (*p - lo) * scale + base).collect();

    // Faces wound inward (a negative volume) move the other way.
    let volume: f64 = mesh
        .triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.v.map(|v| at[v as usize] - base);
            a.dot(b.cross(c))
        })
        .sum();
    let behind = if volume < 0.0 {
        -INSET / 2.0
    } else {
        INSET / 2.0
    };

    // The shell: every cell a triangle overlaps, with its nearest triangle.
    let mut shell: HashMap<Cell, Hit> = HashMap::new();
    for (index, triangle) in mesh.triangles.iter().enumerate() {
        let [a, b, c] = triangle.v.map(|v| at[v as usize]);
        // A zero-area triangle (a pole ring of repeated vertices) has no
        // surface of its own and no usable barycentrics; its neighbours
        // cover its cells.
        if degenerate(a, b, c) {
            continue;
        }
        // A face that lands on a cell boundary inside the mesh (two parts
        // meeting at a whole cell) goes to the cell behind it.
        let inward = -(b - a).cross(c - a).normalize_or_zero() * behind;
        let [a, b, c] = [a + inward, b + inward, c + inward];
        let min = cell_of(a.min(b).min(c));
        let max = cell_of(a.max(b).max(c));
        for x in min.0..=max.0 {
            for y in min.1..=max.1 {
                for z in min.2..=max.2 {
                    let centre =
                        DVec3::new(f64::from(x) + 0.5, f64::from(y) + 0.5, f64::from(z) + 0.5);
                    if !triangle_box(a - centre, b - centre, c - centre, 0.5 - INSET / 4.0) {
                        continue;
                    }
                    let (point, bary) = closest_point(centre, a, b, c);
                    let dist2 = (point - centre).length_squared();
                    let hit = Hit {
                        dist2,
                        triangle: index as u32,
                        bary,
                    };
                    match shell.entry((x, y, z)) {
                        std::collections::hash_map::Entry::Occupied(mut old) => {
                            if dist2 < old.get().dist2 {
                                old.insert(hit);
                            }
                        }
                        std::collections::hash_map::Entry::Vacant(slot) => {
                            slot.insert(hit);
                        }
                    }
                }
            }
        }
        if shell.len() > max_cells {
            return Err(format!(
                "the mesh would fill more than {MAX_CELLS} cells; lower size or scale"
            ));
        }
    }

    let open_edges = open_edges(mesh);
    let inside = match options.fill {
        Fill::Solid => unreached_cells(&shell, open_edges > 0),
        Fill::Parity => inside_cells(mesh, &at, low, dims, &shell),
        Fill::Shell => Vec::new(),
    };
    if shell.len() + inside.len() > max_cells {
        return Err(format!(
            "the mesh would fill {} cells; at most {MAX_CELLS}, so lower size or scale or pass fill shell",
            shell.len() + inside.len()
        ));
    }

    let mut colors: HashMap<Cell, [u8; 3]> = shell
        .iter()
        .map(|(&cell, hit)| {
            let rgb = if options.colors == Colors::None {
                [255; 3]
            } else {
                let triangle = &mesh.triangles[hit.triangle as usize];
                let linear = mesh.color_at(triangle, hit.bary, options.colors);
                [srgb(linear[0]), srgb(linear[1]), srgb(linear[2])]
            };
            (cell, rgb)
        })
        .collect();
    let shell_count = colors.len();
    if !inside.is_empty() {
        // Inside cells take the colour of the nearest shell cell.
        // The flood starts from the shell in cell order, so a cell as near
        // to two shell colours takes the same one on every run.
        let pending: std::collections::HashSet<Cell> = inside.iter().copied().collect();
        let mut start: Vec<Cell> = shell.keys().copied().collect();
        start.sort_unstable();
        let mut queue: VecDeque<Cell> = start.into();
        while let Some(cell) = queue.pop_front() {
            let rgb = colors[&cell];
            for (dx, dy, dz) in [
                (1, 0, 0),
                (-1, 0, 0),
                (0, 1, 0),
                (0, -1, 0),
                (0, 0, 1),
                (0, 0, -1),
            ] {
                let next = (cell.0 + dx, cell.1 + dy, cell.2 + dz);
                if pending.contains(&next) && !colors.contains_key(&next) {
                    colors.insert(next, rgb);
                    queue.push_back(next);
                }
            }
        }
        let fallback = colors
            .iter()
            .min_by_key(|(cell, _)| **cell)
            .map_or([255; 3], |(_, rgb)| *rgb);
        for cell in inside {
            colors.entry(cell).or_insert(fallback);
        }
    }
    let mut cells: Vec<(Cell, [u8; 3])> = colors.into_iter().collect();
    cells.sort_unstable_by_key(|(cell, _)| *cell);
    let min = cells
        .iter()
        .fold((i32::MAX, i32::MAX, i32::MAX), |m, (c, _)| {
            (m.0.min(c.0), m.1.min(c.1), m.2.min(c.2))
        });
    let max = cells
        .iter()
        .fold((i32::MIN, i32::MIN, i32::MIN), |m, (c, _)| {
            (m.0.max(c.0), m.1.max(c.1), m.2.max(c.2))
        });
    Ok(Voxels {
        cells,
        shell: shell_count,
        scale,
        min,
        max,
        open_edges,
        covered: None,
    })
}

/// Edges used by exactly one triangle, with vertices welded by position.
fn open_edges(mesh: &Mesh) -> usize {
    let mut ids: HashMap<[u64; 3], u32> = HashMap::new();
    let welded: Vec<u32> = mesh
        .positions
        .iter()
        .map(|p| {
            let next = ids.len() as u32;
            *ids.entry(p.map(f64::to_bits)).or_insert(next)
        })
        .collect();
    let mut uses: HashMap<(u32, u32), u32> = HashMap::new();
    for triangle in &mesh.triangles {
        let v = triangle.v.map(|i| welded[i as usize]);
        for (a, b) in [(v[0], v[1]), (v[1], v[2]), (v[2], v[0])] {
            if a != b {
                *uses.entry((a.min(b), a.max(b))).or_default() += 1;
            }
        }
    }
    uses.values().filter(|&&n| n == 1).count()
}

/// Cells not on the shell that a 6-connected flood from the border of the
/// shell's box cannot reach. With `seal`, cells that [`seal_votes`] counts
/// as enclosed also stop the flood.
fn unreached_cells(shell: &HashMap<Cell, Hit>, seal: bool) -> Vec<Cell> {
    if shell.is_empty() {
        return Vec::new();
    }
    let mut lo = [i32::MAX; 3];
    let mut hi = [i32::MIN; 3];
    for &(x, y, z) in shell.keys() {
        for (axis, value) in [x, y, z].into_iter().enumerate() {
            lo[axis] = lo[axis].min(value);
            hi[axis] = hi[axis].max(value);
        }
    }
    let dims = [0, 1, 2].map(|a| (hi[a] - lo[a] + 1) as usize);
    let index = |x: usize, y: usize, z: usize| (z * dims[1] + y) * dims[0] + x;
    let mut wall = vec![false; dims[0] * dims[1] * dims[2]];
    for &(x, y, z) in shell.keys() {
        wall[index(
            (x - lo[0]) as usize,
            (y - lo[1]) as usize,
            (z - lo[2]) as usize,
        )] = true;
    }
    let shell_wall = wall.clone();
    if seal {
        let votes = seal_votes(&shell_wall, dims);
        for (cell, &count) in wall.iter_mut().zip(&votes) {
            if count >= SEAL_VOTES {
                *cell = true;
            }
        }
    }
    let mut outside = vec![false; wall.len()];
    let mut queue = VecDeque::new();
    for z in 0..dims[2] {
        for y in 0..dims[1] {
            for x in 0..dims[0] {
                let border = x == 0
                    || y == 0
                    || z == 0
                    || x + 1 == dims[0]
                    || y + 1 == dims[1]
                    || z + 1 == dims[2];
                let i = index(x, y, z);
                if border && !wall[i] {
                    outside[i] = true;
                    queue.push_back([x, y, z]);
                }
            }
        }
    }
    while let Some([x, y, z]) = queue.pop_front() {
        let steps = [
            (x > 0).then(|| [x - 1, y, z]),
            (x + 1 < dims[0]).then(|| [x + 1, y, z]),
            (y > 0).then(|| [x, y - 1, z]),
            (y + 1 < dims[1]).then(|| [x, y + 1, z]),
            (z > 0).then(|| [x, y, z - 1]),
            (z + 1 < dims[2]).then(|| [x, y, z + 1]),
        ];
        for [nx, ny, nz] in steps.into_iter().flatten() {
            let i = index(nx, ny, nz);
            if !wall[i] && !outside[i] {
                outside[i] = true;
                queue.push_back([nx, ny, nz]);
            }
        }
    }
    let mut inside = Vec::new();
    for z in 0..dims[2] {
        for y in 0..dims[1] {
            for x in 0..dims[0] {
                let i = index(x, y, z);
                if !shell_wall[i] && !outside[i] {
                    inside.push((x as i32 + lo[0], y as i32 + lo[1], z as i32 + lo[2]));
                }
            }
        }
    }
    inside
}

/// For each cell of the box, how many of the 26 directions to its
/// neighbours meet `wall` before leaving the box. A line of cells that
/// steps by one direction escapes when it leaves the box with no wall cell,
/// which each direction finds in one pass from the far side.
fn seal_votes(wall: &[bool], dims: [usize; 3]) -> Vec<u8> {
    let index = |x: usize, y: usize, z: usize| (z * dims[1] + y) * dims[0] + x;
    let mut votes = vec![0u8; wall.len()];
    let mut escapes = vec![false; wall.len()];
    let order = |n: usize, d: i32| -> Vec<usize> {
        if d > 0 {
            (0..n).rev().collect()
        } else {
            (0..n).collect()
        }
    };
    for dz in -1i32..=1 {
        for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                if (dx, dy, dz) == (0, 0, 0) {
                    continue;
                }
                let (xs, ys, zs) = (order(dims[0], dx), order(dims[1], dy), order(dims[2], dz));
                let step = |v: usize, d: i32, n: usize| -> Option<usize> {
                    let next = v as i64 + i64::from(d);
                    (0..n as i64).contains(&next).then_some(next as usize)
                };
                for &z in &zs {
                    for &y in &ys {
                        for &x in &xs {
                            let i = index(x, y, z);
                            let free = match (
                                step(x, dx, dims[0]),
                                step(y, dy, dims[1]),
                                step(z, dz, dims[2]),
                            ) {
                                (Some(nx), Some(ny), Some(nz)) => escapes[index(nx, ny, nz)],
                                _ => true,
                            };
                            escapes[i] = !wall[i] && free;
                            if !escapes[i] {
                                votes[i] += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    votes
}

/// Cells inside the mesh and not on its shell: a cell is inside when at
/// least two of the rays through its centre along X, Y, and Z have crossed
/// the surface an odd number of times. The vote keeps a small hole in an
/// open mesh from emptying a whole row.
fn inside_cells(
    mesh: &Mesh,
    at: &[DVec3],
    low: Cell,
    dims: [usize; 3],
    shell: &HashMap<Cell, Hit>,
) -> Vec<Cell> {
    let low = [low.0, low.1, low.2];
    let mut votes = vec![0u8; dims[0] * dims[1] * dims[2]];
    let index = |p: [usize; 3]| (p[2] * dims[1] + p[1]) * dims[0] + p[0];
    for axis in 0..3 {
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        let mut rays: HashMap<(i32, i32), Vec<f64>> = HashMap::new();
        for triangle in &mesh.triangles {
            let mut p = triangle.v.map(|i| at[i as usize]);
            let flat = |q: DVec3| [q[u], q[v]];
            let mut area = edge(flat(p[0]), flat(p[1]), flat(p[2]));
            if area.abs() < 1e-12 {
                continue;
            }
            if area < 0.0 {
                p.swap(1, 2);
                area = -area;
            }
            let q = p.map(flat);
            let (u0, u1) = (
                q[0][0].min(q[1][0]).min(q[2][0]),
                q[0][0].max(q[1][0]).max(q[2][0]),
            );
            let (v0, v1) = (
                q[0][1].min(q[1][1]).min(q[2][1]),
                q[0][1].max(q[1][1]).max(q[2][1]),
            );
            for j in (u0 - 0.5).ceil() as i32..=(u1 - 0.5).floor() as i32 {
                for k in (v0 - 0.5).ceil() as i32..=(v1 - 0.5).floor() as i32 {
                    let point = [f64::from(j) + 0.5, f64::from(k) + 0.5];
                    let w = [
                        edge(q[1], q[2], point),
                        edge(q[2], q[0], point),
                        edge(q[0], q[1], point),
                    ];
                    let owns = |weight: f64, from: [f64; 2], to: [f64; 2]| {
                        weight > 0.0 || (weight == 0.0 && top_left(from, to))
                    };
                    if !(owns(w[0], q[1], q[2]) && owns(w[1], q[2], q[0]) && owns(w[2], q[0], q[1]))
                    {
                        continue;
                    }
                    let depth = (w[0] * p[0][axis] + w[1] * p[1][axis] + w[2] * p[2][axis]) / area;
                    rays.entry((j, k)).or_default().push(depth);
                }
            }
        }
        for ((j, k), mut crossings) in rays {
            let (ju, kv) = (j - low[u], k - low[v]);
            if ju < 0 || kv < 0 || ju as usize >= dims[u] || kv as usize >= dims[v] {
                continue;
            }
            crossings.sort_by(f64::total_cmp);
            for pair in crossings.as_chunks::<2>().0 {
                let first = ((pair[0] - 0.5).ceil() as i32 - low[axis]).max(0);
                let last = ((pair[1] - 0.5).floor() as i32 - low[axis]).min(dims[axis] as i32 - 1);
                for i in first..=last {
                    let mut p = [0usize; 3];
                    p[axis] = i as usize;
                    p[u] = ju as usize;
                    p[v] = kv as usize;
                    votes[index(p)] += 1;
                }
            }
        }
    }
    let mut inside = Vec::new();
    for z in 0..dims[2] {
        for y in 0..dims[1] {
            for x in 0..dims[0] {
                if votes[index([x, y, z])] >= 2 {
                    let cell = (x as i32 + low[0], y as i32 + low[1], z as i32 + low[2]);
                    if !shell.contains_key(&cell) {
                        inside.push(cell);
                    }
                }
            }
        }
    }
    inside
}

fn edge(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

/// The fill rule for a point exactly on an edge: of two triangles sharing
/// the edge, only one counts it, so a ray through it crosses once.
fn top_left(from: [f64; 2], to: [f64; 2]) -> bool {
    let (du, dv) = (to[0] - from[0], to[1] - from[1]);
    dv < 0.0 || (dv == 0.0 && du > 0.0)
}

/// Whether the triangle (relative to the box centre) overlaps the cube of
/// half size `h`: the separating axis test of Akenine-Möller.
fn triangle_box(v0: DVec3, v1: DVec3, v2: DVec3, h: f64) -> bool {
    let edges = [v1 - v0, v2 - v1, v0 - v2];
    let verts = [v0, v1, v2];
    for e in edges {
        for axis in [DVec3::X, DVec3::Y, DVec3::Z] {
            let a = axis.cross(e);
            if a.length_squared() < 1e-24 {
                continue;
            }
            let p = verts.map(|v| v.dot(a));
            let r = h * (a.x.abs() + a.y.abs() + a.z.abs());
            let (lo, hi) = (p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2]));
            if lo > r || hi < -r {
                return false;
            }
        }
    }
    for k in 0..3 {
        let lo = v0[k].min(v1[k]).min(v2[k]);
        let hi = v0[k].max(v1[k]).max(v2[k]);
        if lo > h || hi < -h {
            return false;
        }
    }
    let normal = edges[0].cross(edges[1]);
    let r = h * (normal.x.abs() + normal.y.abs() + normal.z.abs());
    normal.dot(v0).abs() <= r
}

/// Whether triangle `abc` has no area, relative to its longest edge.
fn degenerate(a: DVec3, b: DVec3, c: DVec3) -> bool {
    let edge2 = (b - a)
        .length_squared()
        .max((c - b).length_squared())
        .max((a - c).length_squared());
    let area2 = (b - a).cross(c - a).length_squared();
    area2.partial_cmp(&(edge2 * edge2 * 1e-24)) != Some(std::cmp::Ordering::Greater)
}

/// `num / den` on an edge of `closest_point`, 0 where the edge has no length.
fn ratio(num: f64, den: f64) -> f64 {
    if den.abs() < 1e-300 {
        0.0
    } else {
        (num / den).clamp(0.0, 1.0)
    }
}

/// The point of triangle `abc` nearest `p` and its barycentric weights
/// (Ericson, Real-Time Collision Detection 5.1.5).
fn closest_point(p: DVec3, a: DVec3, b: DVec3, c: DVec3) -> (DVec3, [f64; 3]) {
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, [1.0, 0.0, 0.0]);
    }
    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return (b, [0.0, 1.0, 0.0]);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = ratio(d1, d1 - d3);
        return (a + ab * v, [1.0 - v, v, 0.0]);
    }
    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return (c, [0.0, 0.0, 1.0]);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = ratio(d2, d2 - d6);
        return (a + ac * w, [1.0 - w, 0.0, w]);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = ratio(d4 - d3, (d4 - d3) + (d5 - d6));
        return (b + (c - b) * w, [0.0, 1.0 - w, w]);
    }
    let denom = va + vb + vc;
    if denom.abs() < 1e-300 {
        return (a, [1.0, 0.0, 0.0]);
    }
    let v = vb / denom;
    let w = vc / denom;
    (a + ab * v + ac * w, [1.0 - v - w, v, w])
}

pub(crate) fn to_linear(byte: u8) -> f64 {
    let c = f64::from(byte) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub(crate) fn srgb(value: f64) -> u8 {
    let value = value.clamp(0.0, 1.0);
    let s = if value <= 0.0031308 {
        value * 12.92
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round() as u8
}

#[cfg(test)]
#[path = "../../tests/import.rs"]
mod tests;
