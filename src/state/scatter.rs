//! Seeded scattering of linked copies (`docs/scenes.md`, MCP
//! `scatter_instances`, the Inspector's Scatter section).
//!
//! A scatter draws candidate points in a world box from a seed, keeps the
//! ones at least `spacing` from every kept point and every instance of the
//! template already standing, and places one linked copy per kept point:
//! the copy's base (the middle of its footprint, at its lowest cell) on the
//! point, turned a whole number of quarter turns about Z inside the
//! rotation bounds, at a whole-number scale inside the scale bounds. The
//! same seed in the same document gives the same placement; the whole
//! scatter is one undo step.

use std::collections::HashMap;

use super::geom::occupied_bounds;
use super::links::{Link, MAX_PLACEMENTS, MAX_SCALE};
use super::vox::rot_mul;
use super::*;

/// Largest `spacing`.
pub const MAX_SPACING: f64 = 256.0;
/// Half the side of the default scatter box, in cells.
pub const DEFAULT_REACH: i32 = 16;
/// Candidate draws per wanted placement before a scatter gives up on more.
const ATTEMPTS_PER_PLACEMENT: usize = 30;

/// What to scatter, as MCP `scatter_instances` takes it.
#[derive(Clone, Debug, PartialEq)]
pub struct ScatterSpec {
    /// Placements wanted, 1..=`MAX_PLACEMENTS`.
    pub count: usize,
    /// The world box the base points are drawn in, inclusive.
    pub min: Cell,
    pub max: Cell,
    /// Least distance in X and Y between two base points, 0..=256.
    pub spacing: f64,
    /// Whole-number scale bounds, 1..=`MAX_SCALE`.
    pub scale: (i32, i32),
    /// Turn bounds about Z in degrees; every multiple of 90 inside is drawn.
    pub rotation: (i32, i32),
    pub seed: u64,
    /// An object to stand the copies on: each base point drops to one
    /// above the top cell of that object's column there (the box's Z
    /// bounds are then ignored), and a point over no cell is skipped.
    pub surface: Option<usize>,
    /// Palette slots of the surface's top cell where no copy stands (water,
    /// a road). Needs `surface`.
    pub avoid: Vec<u8>,
}

impl Default for ScatterSpec {
    fn default() -> Self {
        Self {
            count: 10,
            min: (-16, -16, 0),
            max: (16, 16, 0),
            spacing: 0.0,
            scale: (1, 1),
            rotation: (0, 0),
            seed: 1,
            surface: None,
            avoid: Vec::new(),
        }
    }
}

/// One placement of a scatter: the base point, quarter turns about Z
/// (0..4), and the scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub base: Cell,
    pub turns: i32,
    pub scale: i32,
}

impl ScatterSpec {
    /// The refusal for out-of-range values, if any; also the quarter turns
    /// the rotation bounds hold.
    pub fn check(&self) -> Result<Vec<i32>, String> {
        if self.count == 0 || self.count > MAX_PLACEMENTS {
            return Err(format!("count is 1..={MAX_PLACEMENTS}"));
        }
        for (lo, hi) in [
            (self.min.0, self.max.0),
            (self.min.1, self.max.1),
            (self.min.2, self.max.2),
        ] {
            if !(-1024..=1023).contains(&lo) || !(-1024..=1023).contains(&hi) {
                return Err("min and max are -1024..=1023 on every axis".into());
            }
            if lo > hi {
                return Err("min must not exceed max on any axis".into());
            }
        }
        if !self.spacing.is_finite() || !(0.0..=MAX_SPACING).contains(&self.spacing) {
            return Err(format!("spacing is 0..={MAX_SPACING}"));
        }
        let (lo, hi) = self.scale;
        if !(1..=MAX_SCALE).contains(&lo) || !(1..=MAX_SCALE).contains(&hi) || lo > hi {
            return Err(format!(
                "scale is [min, max] with 1 <= min <= max <= {MAX_SCALE}"
            ));
        }
        let (lo, hi) = self.rotation;
        if !(-360..=360).contains(&lo) || !(-360..=360).contains(&hi) || lo > hi {
            return Err("rotation is [min, max] degrees with -360 <= min <= max <= 360".into());
        }
        if self.surface.is_none() && !self.avoid.is_empty() {
            return Err("avoidSlots needs surface".into());
        }
        if self.avoid.contains(&0) {
            return Err("avoidSlots holds palette indices 1..=255".into());
        }
        let turns: Vec<i32> = (lo..=hi).filter(|deg| deg % 90 == 0).collect();
        if turns.is_empty() {
            return Err("rotation bounds hold no multiple of 90 degrees".into());
        }
        Ok(turns
            .into_iter()
            .map(|deg| (deg / 90).rem_euclid(4))
            .collect())
    }
}

/// The voxels of a plan's copies of `cells` voxels, together.
fn plan_cells(cells: usize, plan: &[Placement]) -> u64 {
    let blocks: u64 = plan.iter().map(|p| (p.scale as u64).pow(3)).sum();
    cells as u64 * blocks
}

/// Palette indices 1..=255 from text apart by spaces or commas; anything
/// else is left out.
pub fn parse_slots(text: &str) -> Vec<u8> {
    text.split(|c: char| c.is_whitespace() || c == ',')
        .filter_map(|part| part.parse::<u8>().ok())
        .filter(|&slot| slot != 0)
        .collect()
}

/// SplitMix64: small, seedable, and the same on every platform.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A whole number in `lo..=hi`.
    fn int(&mut self, lo: i32, hi: i32) -> i32 {
        let span = (i64::from(hi) - i64::from(lo) + 1) as u64;
        lo + (self.next() % span) as i32
    }
}

/// The base of local cells: the middle of the footprint in X and Y (rounded
/// down) at the lowest Z.
fn base_of(cells: &HashMap<Cell, u8>) -> Option<Cell> {
    let (min, max) = occupied_bounds(cells)?;
    Some((
        (min.0 + max.0).div_euclid(2),
        (min.1 + max.1).div_euclid(2),
        min.2,
    ))
}

/// A quarter turn about +Z, `turns` times.
fn z_turn(turns: i32) -> [[i32; 3]; 3] {
    match turns.rem_euclid(4) {
        0 => [[1, 0, 0], [0, 1, 0], [0, 0, 1]],
        1 => [[0, -1, 0], [1, 0, 0], [0, 0, 1]],
        2 => [[-1, 0, 0], [0, -1, 0], [0, 0, 1]],
        _ => [[0, 1, 0], [-1, 0, 0], [0, 0, 1]],
    }
}

/// The top cell of each world column of a surface object: its height and
/// palette slot.
pub(crate) type Columns = HashMap<(i32, i32), (i32, u8)>;

/// Where a stroke's or a scatter's base points stand: on a plane at a
/// height, or on a surface object's columns.
#[derive(Clone, Debug)]
enum Ground {
    Plane(i32),
    Surface { columns: Columns, avoid: Vec<u8> },
}

impl Ground {
    /// The base point over world column `(x, y)`, or None where nothing
    /// may stand.
    fn base(&self, x: i32, y: i32) -> Option<Cell> {
        match self {
            Ground::Plane(z) => Some((x, y, *z)),
            Ground::Surface { columns, avoid } => {
                let (top, slot) = *columns.get(&(x, y))?;
                (!avoid.contains(&slot)).then_some((x, y, top + 1))
            }
        }
    }

    /// The first base point a world ray meets: on the plane, or the first
    /// column whose top the ray reaches, stepping a quarter cell at a time.
    fn hit(&self, origin: glam::Vec3, dir: glam::Vec3) -> Option<Cell> {
        match self {
            Ground::Plane(z) => {
                if dir.z.abs() < 1e-6 {
                    return None;
                }
                let t = (*z as f32 - origin.z) / dir.z;
                if !t.is_finite() || t <= 0.0 {
                    return None;
                }
                let hit = origin + dir * t;
                self.base(hit.x.floor() as i32, hit.y.floor() as i32)
            }
            Ground::Surface { columns, .. } => {
                let dir = dir.normalize_or_zero();
                if dir == glam::Vec3::ZERO || columns.is_empty() {
                    return None;
                }
                // The columns' box; the march runs only through it.
                let (mut lo, mut hi) = (glam::Vec3::splat(f32::MAX), glam::Vec3::splat(f32::MIN));
                for (&(x, y), &(top, _)) in columns {
                    lo = lo.min(glam::Vec3::new(x as f32, y as f32, f32::MIN));
                    hi = hi.max(glam::Vec3::new(
                        x as f32 + 1.0,
                        y as f32 + 1.0,
                        top as f32 + 1.0,
                    ));
                }
                let (mut near, mut far) = (0.0f32, f32::MAX);
                for axis in 0..2 {
                    if dir[axis].abs() < 1e-9 {
                        if origin[axis] < lo[axis] || origin[axis] > hi[axis] {
                            return None;
                        }
                        continue;
                    }
                    let a = (lo[axis] - origin[axis]) / dir[axis];
                    let b = (hi[axis] - origin[axis]) / dir[axis];
                    near = near.max(a.min(b));
                    far = far.min(a.max(b));
                }
                if near > far {
                    return None;
                }
                let mut t = near;
                while t <= far {
                    let p = origin + dir * t;
                    let (x, y) = (p.x.floor() as i32, p.y.floor() as i32);
                    if let Some(&(top, _)) = columns.get(&(x, y)) {
                        if p.z <= top as f32 + 1.0 {
                            return self.base(x, y);
                        }
                    }
                    if p.z < -2048.0 && dir.z <= 0.0 {
                        return None;
                    }
                    t += 0.25;
                }
                None
            }
        }
    }
}

fn too_close(at: Cell, kept: &[Cell], spacing: f64) -> bool {
    if spacing <= 0.0 {
        return false;
    }
    let limit = spacing * spacing;
    kept.iter().any(|other| {
        let dx = f64::from(at.0 - other.0);
        let dy = f64::from(at.1 - other.1);
        dx * dx + dy * dy < limit
    })
}

impl Session {
    /// The top cell of every world column of object `index`.
    pub(crate) fn surface_columns(&self, index: usize) -> Columns {
        let object = &self.objects[index];
        let at = object.translation;
        let mut columns = Columns::new();
        for (&(x, y, z), &slot) in object.cells.iter() {
            let (x, y, z) = (x + at.0, y + at.1, z + at.2);
            let top = columns.entry((x, y)).or_insert((z, slot));
            if z > top.0 {
                *top = (z, slot);
            }
        }
        columns
    }

    /// Where `spec`'s base points stand for a scatter of `index`.
    fn ground(&self, index: usize, spec: &ScatterSpec, height: i32) -> Result<Ground, String> {
        let Some(surface) = spec.surface else {
            return Ok(Ground::Plane(height));
        };
        if surface >= self.objects.len() {
            return Err(format!("surface object {surface} is out of range"));
        }
        if surface == index {
            return Err("the surface must be another object than the one scattered".into());
        }
        Ok(Ground::Surface {
            columns: self.surface_columns(surface),
            avoid: spec.avoid.clone(),
        })
    }

    /// The world base points of `index`'s template instances (or of the
    /// object alone when it is not linked), which a scatter keeps its
    /// spacing from.
    fn standing_bases(&self, index: usize) -> Vec<Cell> {
        let members = match &self.objects[index].link {
            Some(link) => self.instances_of(&link.template.id),
            None => vec![index],
        };
        members
            .into_iter()
            .filter_map(|member| {
                let object = &self.objects[member];
                let base = base_of(&object.cells)?;
                let at = object.translation;
                Some((base.0 + at.0, base.1 + at.1, base.2 + at.2))
            })
            .collect()
    }

    /// The default scatter box: `DEFAULT_REACH` cells around the object's
    /// base in X and Y, at the base's height.
    pub fn scatter_box(&self, index: usize) -> (Cell, Cell) {
        let base = self
            .objects
            .get(index)
            .and_then(|object| {
                let base = base_of(&object.cells)?;
                let at = object.translation;
                Some((base.0 + at.0, base.1 + at.1, base.2 + at.2))
            })
            .unwrap_or((0, 0, 0));
        let r = DEFAULT_REACH;
        let clamp = |v: i32| v.clamp(-1024, 1023);
        (
            (clamp(base.0 - r), clamp(base.1 - r), clamp(base.2)),
            (clamp(base.0 + r), clamp(base.1 + r), clamp(base.2)),
        )
    }

    /// The placements `scatter_instances` would make, without changing the
    /// document: the preview of a scatter. Fewer than `count` when the
    /// spacing leaves no room.
    pub fn scatter_plan(&self, index: usize, spec: &ScatterSpec) -> Result<Vec<Placement>, String> {
        self.check_linkable(index)?;
        let turns = spec.check()?;
        let ground = self.ground(index, spec, 0)?;
        let mut kept = self.standing_bases(index);
        let mut rng = Rng(spec.seed);
        let mut out = Vec::with_capacity(spec.count);
        for _ in 0..spec.count.saturating_mul(ATTEMPTS_PER_PLACEMENT) {
            if out.len() == spec.count {
                break;
            }
            // Every draw takes the same numbers, so a seed's sequence does
            // not depend on which candidates were kept.
            let base = (
                rng.int(spec.min.0, spec.max.0),
                rng.int(spec.min.1, spec.max.1),
                rng.int(spec.min.2, spec.max.2),
            );
            let turn = turns[rng.int(0, turns.len() as i32 - 1) as usize];
            let scale = rng.int(spec.scale.0, spec.scale.1);
            let base = match ground {
                Ground::Plane(_) => base,
                Ground::Surface { .. } => match ground.base(base.0, base.1) {
                    Some(on) => on,
                    None => continue,
                },
            };
            if too_close(base, &kept, spec.spacing) {
                continue;
            }
            kept.push(base);
            out.push(Placement {
                base,
                turns: turn,
                scale,
            });
        }
        self.check_copies(index, &out)?;
        Ok(out)
    }

    /// [`Session::check_room`] for a plan's copies of `index`.
    fn check_copies(&self, index: usize, plan: &[Placement]) -> Result<(), String> {
        let object = &self.objects[index];
        let cells = match &object.link {
            Some(link) => link.template.cells.len(),
            None => object.cells.len(),
        };
        self.check_room(plan_cells(cells, plan))
    }

    /// Scatter linked copies of `index` (made a template when it is not
    /// linked yet) by `spec`. One undo step; returns the new objects, fewer
    /// than `count` when the spacing leaves no room, none when it leaves
    /// none.
    pub fn scatter_instances(
        &mut self,
        index: usize,
        spec: &ScatterSpec,
        make_active: bool,
    ) -> Result<Vec<usize>, String> {
        let plan = self.scatter_plan(index, spec)?;
        if plan.is_empty() {
            return Ok(Vec::new());
        }
        self.place_planned(index, &plan, make_active)
    }

    /// Add one linked copy of `index` per placement. One undo step.
    pub(super) fn place_planned(
        &mut self,
        index: usize,
        plan: &[Placement],
        make_active: bool,
    ) -> Result<Vec<usize>, String> {
        self.check_linkable(index)?;
        if plan.len() > MAX_PLACEMENTS {
            return Err(format!("a scatter places at most {MAX_PLACEMENTS} copies"));
        }
        self.check_copies(index, plan)?;
        self.commit();
        self.checkpoint();
        self.ensure_template(index);
        let names = self.fresh_instance_names(index, plan.len());
        let source = &self.objects[index];
        let link = source.link.clone().expect("ensured");
        // One map per pose, shared by every copy in it.
        let mut drawn: Vec<((i32, i32), Link, Cells, Cell)> = Vec::new();
        let mut copies = Vec::with_capacity(plan.len());
        for (placement, name) in plan.iter().zip(names) {
            let key = (placement.turns, placement.scale);
            let at = match drawn.iter().position(|(k, ..)| *k == key) {
                Some(at) => at,
                None => {
                    let posed = Link {
                        template: link.template.clone(),
                        rot: rot_mul(z_turn(placement.turns), link.rot),
                        offset: (0, 0, 0),
                        recolor: link.recolor.clone(),
                        scale: placement.scale,
                    };
                    let cells = posed.materialize();
                    let base = base_of(&cells).unwrap_or((0, 0, 0));
                    drawn.push((key, posed, cells.into(), base));
                    drawn.len() - 1
                }
            };
            let (_, posed, cells, base) = &drawn[at];
            let translation = (
                placement.base.0 - base.0,
                placement.base.1 - base.1,
                placement.base.2 - base.2,
            );
            copies.push(Volume {
                name,
                cells: cells.clone(),
                translation,
                box_min: (0, 0, 0),
                dims: (0, 0, 0),
                rot: super::vox::ROT_IDENTITY,
                pivot: placement.base,
                model_dims: (0, 0, 0),
                hidden: false,
                file: None,
                bone: source.bone.clone(),
                script: Default::default(),
                strands: Vec::new(),
                skin: source.skin.clone(),
                modifiers: None,
                link: Some(posed.clone()),
                parent: source.parent.clone(),
            });
        }
        let mut made = Vec::with_capacity(copies.len());
        for copy in copies {
            self.objects.push(copy);
            made.push(self.objects.len() - 1);
        }
        if make_active {
            if let Some(&last) = made.last() {
                self.selected = last;
                self.object_selection = vec![last];
            }
        }
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        self.commit();
        Ok(made)
    }
}

/// An object brush stroke in progress.
#[derive(Clone, Debug)]
struct BrushStroke {
    source: usize,
    /// The plane the stroke is drawn on: the source's base height.
    ground: Ground,
    turns: Vec<i32>,
    placements: Vec<Placement>,
    boxes: Vec<(Cell, Cell)>,
    /// Base points the stroke keeps its spacing from: standing instances
    /// and its own placements.
    kept: Vec<Cell>,
}

/// The turn and scale of the brush's `k`-th copy for `seed`: the same stroke
/// with the same seed gives the same copies.
pub fn brush_pose(seed: u64, k: usize, turns: &[i32], scale: (i32, i32)) -> (i32, i32) {
    let mut rng = Rng(seed ^ (k as u64).wrapping_mul(0xd6e8_feb8_6659_fd93));
    let turn = turns[rng.int(0, turns.len() as i32 - 1) as usize];
    (turn, rng.int(scale.0, scale.1))
}

/// The Inspector's Scatter copies section: the scatter arguments, the box as
/// a reach around the active object's base, and the preview.
#[derive(Clone, Debug)]
pub struct ScatterPanel {
    pub count: i32,
    /// Half the side of the box around the active object's base, in cells.
    pub reach: i32,
    pub spacing: f32,
    pub scale: (i32, i32),
    pub rotation: (i32, i32),
    pub seed: u64,
    /// The name of the object the copies stand on; empty for the plane at
    /// the active object's base.
    pub surface: String,
    /// Palette indices of surface tops to avoid, apart by spaces or commas.
    pub avoid: String,
    /// Draw the planned copies as boxes in the viewport before placing.
    pub preview: bool,
    /// Object mode drags paint linked copies along the stroke (the object
    /// brush) instead of moving objects.
    pub brush: bool,
    /// The brush stroke being drawn: its source, placements, and their
    /// boxes, placed as one undo step when it ends.
    stroke: Option<BrushStroke>,
    /// The planned copies' world boxes (lowest cell, one past the highest)
    /// and what they were planned from.
    preview_boxes: Vec<(Cell, Cell)>,
    preview_key: Option<String>,
}

impl Default for ScatterPanel {
    fn default() -> Self {
        let tool = "scatter_instances";
        let spec = ScatterSpec::default();
        Self {
            count: crate::ops::default_i32(tool, "count"),
            reach: DEFAULT_REACH,
            spacing: crate::ops::default_f32(tool, "spacing"),
            scale: spec.scale,
            rotation: spec.rotation,
            seed: crate::ops::default_i32(tool, "seed") as u64,
            surface: String::new(),
            avoid: String::new(),
            preview: false,
            brush: false,
            stroke: None,
            preview_boxes: Vec::new(),
            preview_key: None,
        }
    }
}

impl ScatterPanel {
    /// The boxes to draw: the brush stroke's while one is drawn, else the
    /// planned scatter's while the preview is on.
    pub fn preview_boxes(&self) -> &[(Cell, Cell)] {
        if let Some(stroke) = &self.stroke {
            &stroke.boxes
        } else if self.preview {
            &self.preview_boxes
        } else {
            &[]
        }
    }
}

impl Session {
    /// The panel's scatter for the active object: the box `reach` around its
    /// base, at the base's height.
    pub fn panel_scatter_spec(&self) -> ScatterSpec {
        let panel = &self.instance_scatter;
        let (lo, hi) = self.scatter_box(self.selected);
        let base = ((lo.0 + hi.0) / 2, (lo.1 + hi.1) / 2, lo.2);
        let r = panel.reach.clamp(1, 1024);
        let clamp = |v: i32| v.clamp(-1024, 1023);
        ScatterSpec {
            count: panel.count.clamp(1, MAX_PLACEMENTS as i32) as usize,
            min: (clamp(base.0 - r), clamp(base.1 - r), base.2),
            max: (clamp(base.0 + r), clamp(base.1 + r), base.2),
            spacing: f64::from(panel.spacing),
            scale: panel.scale,
            rotation: panel.rotation,
            seed: panel.seed,
            surface: (!panel.surface.is_empty())
                .then(|| self.objects.iter().position(|o| o.name == panel.surface))
                .flatten()
                .filter(|&i| i != self.selected),
            avoid: if panel.surface.is_empty() {
                Vec::new()
            } else {
                parse_slots(&panel.avoid)
            },
        }
    }

    /// Plan the preview again when the panel, the active object, or the
    /// document changed since the last plan. Off, it plans nothing.
    pub fn refresh_scatter_preview(&mut self) {
        if !self.instance_scatter.preview {
            self.instance_scatter.preview_key = None;
            return;
        }
        let spec = self.panel_scatter_spec();
        let key = format!(
            "{:?} {} {} {}",
            spec,
            self.selected,
            self.mesh_epoch,
            self.objects.len()
        );
        if self.instance_scatter.preview_key.as_deref() == Some(key.as_str()) {
            return;
        }
        let boxes = match self.scatter_plan(self.selected, &spec) {
            Ok(plan) => self.planned_boxes(self.selected, &plan),
            Err(_) => Vec::new(),
        };
        self.instance_scatter.preview_boxes = boxes;
        self.instance_scatter.preview_key = Some(key);
    }

    /// The world box each placement's copy would fill.
    fn planned_boxes(&self, index: usize, plan: &[Placement]) -> Vec<(Cell, Cell)> {
        let object = &self.objects[index];
        let link = object.link.clone().unwrap_or_else(|| Link {
            template: std::sync::Arc::new(super::links::Template {
                id: String::new(),
                name: String::new(),
                cells: (*object.cells).clone(),
            }),
            rot: super::vox::ROT_IDENTITY,
            offset: (0, 0, 0),
            recolor: Vec::new(),
            scale: 1,
        });
        let mut sizes: Vec<((i32, i32), (Cell, Cell))> = Vec::new();
        plan.iter()
            .filter_map(|p| {
                let key = (p.turns, p.scale);
                let found = sizes.iter().find(|(k, _)| *k == key).map(|(_, b)| *b);
                let (lo, hi) = match found {
                    Some(b) => b,
                    None => {
                        let posed = Link {
                            rot: rot_mul(z_turn(p.turns), link.rot),
                            scale: p.scale,
                            ..link.clone()
                        };
                        let cells = posed.materialize();
                        let (min, max) = occupied_bounds(&cells)?;
                        let base = base_of(&cells)?;
                        let b = (
                            (min.0 - base.0, min.1 - base.1, min.2 - base.2),
                            (max.0 - base.0 + 1, max.1 - base.1 + 1, max.2 - base.2 + 1),
                        );
                        sizes.push((key, b));
                        b
                    }
                };
                Some((
                    (p.base.0 + lo.0, p.base.1 + lo.1, p.base.2 + lo.2),
                    (p.base.0 + hi.0, p.base.1 + hi.1, p.base.2 + hi.2),
                ))
            })
            .collect()
    }

    /// Start an object brush stroke on the active object, aimed by a world
    /// ray. Returns false, with the reason in the status line, when the
    /// object cannot be linked or the bounds are out of range.
    pub fn brush_press(&mut self, ray: Option<(glam::Vec3, glam::Vec3)>) -> bool {
        let index = self.selected;
        let spec = self.panel_scatter_spec();
        let height = self.scatter_box(index).0 .2;
        let ready = self
            .check_linkable(index)
            .and_then(|()| spec.check())
            .and_then(|turns| Ok((turns, self.ground(index, &spec, height)?)));
        let (turns, ground) = match ready {
            Ok(ready) => ready,
            Err(err) => {
                self.status = err;
                return false;
            }
        };
        self.instance_scatter.stroke = Some(BrushStroke {
            source: index,
            ground,
            turns,
            placements: Vec::new(),
            boxes: Vec::new(),
            kept: self.standing_bases(index),
        });
        self.brush_drag(ray);
        true
    }

    /// Add a copy where the ray meets the stroke's ground (its plane, or the
    /// top of the surface object's columns), when it is at least the
    /// spacing (and at least one cell) from every kept base.
    pub fn brush_drag(&mut self, ray: Option<(glam::Vec3, glam::Vec3)>) {
        let Some(stroke) = &self.instance_scatter.stroke else {
            return;
        };
        let Some((origin, dir)) = ray else {
            return;
        };
        let Some(base) = stroke.ground.hit(origin, dir) else {
            return;
        };
        if [base.0, base.1, base.2]
            .iter()
            .any(|v| !(-1024..=1023).contains(v))
        {
            return;
        }
        let panel = &self.instance_scatter;
        let spacing = f64::from(panel.spacing).max(1.0);
        if too_close(base, &stroke.kept, spacing) || stroke.placements.len() >= MAX_PLACEMENTS {
            return;
        }
        let (turns, scale) = brush_pose(
            panel.seed,
            stroke.placements.len(),
            &stroke.turns,
            panel.scale,
        );
        let placement = Placement { base, turns, scale };
        let source = stroke.source;
        let mut plan = stroke.placements.clone();
        plan.push(placement);
        if let Err(err) = self.check_copies(source, &plan) {
            self.status = err;
            return;
        }
        let boxes = self.planned_boxes(source, &[placement]);
        let stroke = self.instance_scatter.stroke.as_mut().expect("checked");
        stroke.kept.push(base);
        stroke.placements.push(placement);
        stroke.boxes.extend(boxes);
    }

    /// End the stroke: place its copies as one undo step.
    pub fn brush_release(&mut self) {
        let Some(stroke) = self.instance_scatter.stroke.take() else {
            return;
        };
        if stroke.placements.is_empty() {
            return;
        }
        self.status = match self.place_planned(stroke.source, &stroke.placements, false) {
            Ok(made) => tr_fmt!("Painted {0} linked copies", made.len()),
            Err(err) => err,
        };
        self.instance_scatter.preview_key = None;
    }

    /// Drop a stroke without placing anything.
    pub fn brush_cancel(&mut self) {
        self.instance_scatter.stroke = None;
    }

    /// Whether an object brush stroke is being drawn.
    pub fn brushing(&self) -> bool {
        self.instance_scatter.stroke.is_some()
    }

    /// The section's Scatter button: the panel's scatter of the active
    /// object, one undo step, reported in the status line.
    pub fn scatter_copies_from_panel(&mut self) {
        let spec = self.panel_scatter_spec();
        self.status = match self.scatter_instances(self.selected, &spec, false) {
            Ok(made) if made.len() == spec.count => {
                tr_fmt!("Scattered {0} linked copies", made.len())
            }
            Ok(made) => tr_fmt!(
                "Scattered {0} of {1} linked copies; the spacing leaves no room for more",
                made.len(),
                spec.count
            ),
            Err(err) => err,
        };
        self.instance_scatter.preview_key = None;
    }
}

#[cfg(test)]
#[path = "../../tests/scatter.rs"]
mod tests;
