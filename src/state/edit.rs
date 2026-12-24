//! Whole-object edits: MCP `split_object` and `clear_object`, and the
//! fields of the Object edits section, whose buttons build the MCP arguments and run the MCP
//! handler.

use std::collections::HashMap;

use serde_json::{json, Value};

use super::geom::*;
use super::vox::*;
use super::*;
use crate::i18n::Name;

/// Where `split_object` puts the cells it takes.
#[derive(Clone, Debug, PartialEq)]
pub enum SplitInto {
    /// An existing object, by index.
    Object(usize),
    /// A new object with this name, at the source's position.
    New(String),
}

/// The cells `split_object` takes from one object: those inside any of
/// `boxes` (local to the source, inclusive) and of one of `slots`, or every
/// other cell with `invert`.
#[derive(Clone, Debug, PartialEq)]
pub struct SplitSpec {
    pub source: usize,
    pub boxes: Vec<(Cell, Cell)>,
    pub slots: Option<Vec<u8>>,
    /// Only these cells (MCP `components` with op `split`).
    pub cells: Option<std::collections::HashSet<Cell>>,
    pub invert: bool,
    /// Leave the cells in the source too.
    pub copy: bool,
    pub into: SplitInto,
}

/// What `split_object` did.
#[derive(Clone, Debug, PartialEq)]
pub struct Split {
    pub target: usize,
    pub created: bool,
    /// Cells taken from the source.
    pub cells: usize,
    /// Cells of the target that held another slot before.
    pub replaced: usize,
}

impl Session {
    /// Empty one object, whatever its size: no box limit. Its strands and
    /// skin go too; its name, position, bone, script, and markers stay. One undo step; an empty
    /// object is no step. Returns how many cells were removed.
    pub fn clear_object(&mut self, index: usize) -> Result<usize, String> {
        let count = self.objects.len();
        let object = self
            .objects
            .get(index)
            .ok_or_else(|| format!("object index {index} is out of range ({count} objects)"))?;
        let removed = object.cells.len();
        if removed == 0 && !object.has_free_boxes() {
            return Ok(0);
        }
        self.commit();
        self.checkpoint();
        self.objects[index].cells.clear();
        self.objects[index].strands.clear();
        self.objects[index].skin = None;
        self.clear_picked();
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        self.commit();
        Ok(removed)
    }

    /// The Clear object button: MCP `clear_object` on the active object.
    pub fn clear_from_panel(&mut self) {
        let args = json!({"index": self.selected});
        self.status = match crate::remote::apply(self, "object.clear", &args) {
            Ok(reply) => {
                tr_fmt!("Cleared {0} cells of {1}.", reply["removed"], reply["name"])
            }
            Err(err) => err,
        };
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
    }
}

impl SplitSpec {
    /// Whether the source's local cell `cell` of slot `slot` is taken.
    pub fn takes(&self, cell: Cell, slot: u8) -> bool {
        let in_box = self.boxes.is_empty()
            || self.boxes.iter().any(|(min, max)| {
                (min.0..=max.0).contains(&cell.0)
                    && (min.1..=max.1).contains(&cell.1)
                    && (min.2..=max.2).contains(&cell.2)
            });
        let in_slots = self
            .slots
            .as_ref()
            .is_none_or(|slots| slots.contains(&slot));
        let in_cells = self
            .cells
            .as_ref()
            .is_none_or(|cells| cells.contains(&cell));
        (in_box && in_slots && in_cells) != self.invert
    }
}

impl Session {
    /// Move (or copy) the cells of one object inside boxes or of some slots
    /// into a new or an existing object. Each cell keeps its world position:
    /// a new object takes the source's position, so its local cells are the
    /// source's; an existing one takes them at its own offset. One undo step.
    pub fn split_object(&mut self, spec: &SplitSpec) -> Result<Split, String> {
        let count = self.objects.len();
        if spec.source >= count {
            return Err(format!(
                "object index {} is out of range ({count} objects)",
                spec.source
            ));
        }
        if spec.boxes.is_empty() && spec.slots.is_none() && spec.cells.is_none() {
            return Err("pass boxes, slots, or both: the cells to split off".into());
        }
        let new_name = match &spec.into {
            SplitInto::Object(target) => {
                if *target >= count {
                    return Err(format!(
                        "into object {target} is out of range ({count} objects)"
                    ));
                }
                if *target == spec.source {
                    return Err("into is the source object itself".into());
                }
                None
            }
            SplitInto::New(name) => Some(super::objects::check_object_name(name)?),
        };
        let source = &self.objects[spec.source];
        let offset = source.translation;
        let taken: Vec<(Cell, u8)> = source
            .cells
            .iter()
            .filter(|(cell, slot)| spec.takes(**cell, **slot))
            .map(|(cell, slot)| (*cell, *slot))
            .collect();
        if taken.is_empty() {
            return Err(format!(
                "the boxes and slots select no cell of `{}`",
                source.name
            ));
        }
        let (target_offset, mut cells) = match &spec.into {
            SplitInto::Object(target) => {
                let object = &self.objects[*target];
                (object.translation, object.cells.clone())
            }
            SplitInto::New(_) => (offset, Cells::default()),
        };
        let mut replaced = 0;
        for (cell, slot) in &taken {
            let local = (
                cell.0 + offset.0 - target_offset.0,
                cell.1 + offset.1 - target_offset.1,
                cell.2 + offset.2 - target_offset.2,
            );
            if !in_world(local.0, local.1, local.2) {
                return Err("a split cell is outside the world [-1024, 1024) of the target".into());
            }
            if cells.insert(local, *slot).is_some_and(|old| old != *slot) {
                replaced += 1;
            }
        }
        if let Some((min, max)) = cell_bounds(cells.keys().copied()) {
            let span = [max.0 - min.0 + 1, max.1 - min.1 + 1, max.2 - min.2 + 1];
            if span.iter().any(|axis| *axis > 256) {
                return Err(format!(
                    "the target would be {}x{}x{}; .vox models are at most 256 per axis",
                    span[0], span[1], span[2]
                ));
            }
        }
        self.commit();
        self.checkpoint();
        if !spec.copy {
            let source = &mut self.objects[spec.source].cells;
            for (cell, _) in &taken {
                source.remove(cell);
            }
        }
        let (target, created) = match new_name {
            None => {
                let SplitInto::Object(target) = spec.into else {
                    unreachable!("an existing target has no new name");
                };
                self.objects[target].cells = cells;
                (target, false)
            }
            Some(name) => {
                let hidden = self.objects[spec.source].hidden;
                self.objects.push(Volume {
                    name,
                    cells,
                    translation: offset,
                    box_min: (0, 0, 0),
                    dims: (0, 0, 0),
                    rot: ROT_IDENTITY,
                    pivot: (0, 0, 0),
                    model_dims: (0, 0, 0),
                    hidden,
                    file: None,
                    bone: None,
                    script: Default::default(),
                    strands: Vec::new(),
                    skin: None,
                    modifiers: None,
                    link: None,
                    parent: None,
                });
                (self.objects.len() - 1, true)
            }
        };
        self.clear_picked();
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        self.commit();
        Ok(Split {
            target,
            created,
            cells: taken.len(),
            replaced,
        })
    }
}

/// The Split object section: the cells of the active object to move into
/// another object.
#[derive(Clone, Debug, PartialEq)]
pub struct SplitPanel {
    /// Boxes `x0 y0 z0 x1 y1 z1`, one per line or separated by `;`.
    pub boxes: String,
    /// Slots, separated by spaces; empty is every slot.
    pub slots: String,
    pub invert: bool,
    pub copy: bool,
    /// The boxes are world cells (MCP `space: "world"`).
    pub world: bool,
    /// `None` makes a new object named `name`; else the target's index.
    pub into: Option<usize>,
    pub name: String,
}

impl Default for SplitPanel {
    fn default() -> Self {
        Self {
            boxes: String::new(),
            slots: String::new(),
            invert: false,
            copy: false,
            world: false,
            into: None,
            name: "part".into(),
        }
    }
}

impl SplitPanel {
    /// The MCP `split_object` arguments for the active object `source`.
    pub(crate) fn args(&self, source: usize) -> Result<Value, String> {
        let mut args = json!({"index": source, "invert": self.invert, "copy": self.copy});
        let mut boxes = Vec::new();
        for line in self.boxes.split(['\n', ';']) {
            let parts: Vec<&str> = line
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter(|part| !part.is_empty())
                .collect();
            if parts.is_empty() {
                continue;
            }
            if parts.len() != 6 {
                return Err(tr_fmt!(
                    "Split: a box is 6 whole numbers, not `{0}`",
                    line.trim()
                ));
            }
            let corners = parts
                .iter()
                .map(|part| {
                    part.parse::<i32>()
                        .map_err(|_| tr_fmt!("Split: `{0}` is not a whole number", part))
                })
                .collect::<Result<Vec<_>, _>>()?;
            boxes.push(corners);
        }
        if !boxes.is_empty() {
            args["boxes"] = json!(boxes);
            if self.world {
                args["space"] = json!("world");
            }
        }
        let slots = slot_field(tr_mark!("Split"), &self.slots)?;
        if !slots.is_empty() {
            args["slots"] = json!(slots);
        }
        match self.into {
            Some(target) => args["into"] = json!(target),
            None => args["name"] = json!(self.name.trim()),
        }
        Ok(args)
    }
}

/// Slots 1..255 separated by spaces or commas.
pub(crate) fn slot_field(what: &str, text: &str) -> Result<Vec<u8>, String> {
    text.split(|c: char| c == ',' || c.is_whitespace())
        .filter(|part| !part.is_empty())
        .map(|part| {
            part.parse::<u8>()
                .ok()
                .filter(|slot| *slot > 0)
                .ok_or_else(|| tr_fmt!("{0}: `{1}` is not a slot 1..255", Name(what), part))
        })
        .collect()
}

/// The Recolor section: palette slot pairs `from>to`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecolorPanel {
    /// Pairs such as `3>5 4>6`, separated by spaces or commas.
    pub map: String,
    pub mirror: MirrorField,
}

impl RecolorPanel {
    /// The MCP `recolor` arguments over the inclusive box `region`, or the
    /// whole object.
    pub(crate) fn args(&self, region: Option<(Cell, Cell)>) -> Result<Value, String> {
        let mut pairs = Vec::new();
        for part in self
            .map
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|part| !part.is_empty())
        {
            let (from, to) = part
                .split_once('>')
                .ok_or_else(|| tr_fmt!("Recolor: `{0}` is not from>to, such as 3>5", part))?;
            let slot = |text: &str| {
                text.trim()
                    .parse::<u8>()
                    .map_err(|_| tr_fmt!("Recolor: `{0}` is not a slot 0..255", text))
            };
            pairs.push([slot(from)?, slot(to)?]);
        }
        if pairs.is_empty() {
            return Err(tr_mark!("Recolor: give pairs from>to, such as 3>5").into());
        }
        let mut args = json!({"map": pairs});
        if let Some((min, max)) = region {
            for (key, value) in ["x0", "y0", "z0", "x1", "y1", "z1"]
                .iter()
                .zip([min.0, min.1, min.2, max.0, max.1, max.2])
            {
                args[*key] = json!(value);
            }
        }
        self.mirror.write(&mut args)?;
        Ok(args)
    }
}

/// The Intersect section: a shape over the selection's box that the active
/// object is cut to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IntersectPanel {
    /// 0 box, 1 ellipsoid, 2 rounded box.
    pub shape: usize,
    pub radius: f32,
}

/// The shapes of the Intersect section and their MCP methods.
pub const INTERSECT_SHAPES: [(&str, &str); 3] = [
    (tr_mark!("Box"), "voxel.fill"),
    (tr_mark!("Ellipsoid"), "voxel.ellipsoid"),
    (tr_mark!("Rounded box"), "voxel.rounded"),
];

impl IntersectPanel {
    /// The MCP arguments of the shape's fill with `mode: "intersect"` over
    /// the inclusive box `min`..`max`, and its method.
    pub(crate) fn args(&self, min: Cell, max: Cell) -> (&'static str, Value) {
        let (_, method) = INTERSECT_SHAPES[self.shape.min(INTERSECT_SHAPES.len() - 1)];
        let mut args = json!({
            "x0": min.0, "y0": min.1, "z0": min.2,
            "x1": max.0, "y1": max.1, "z1": max.2,
            "mode": "intersect"
        });
        if method == "voxel.rounded" {
            args["radius"] = json!(self.radius.max(0.0));
        }
        (method, args)
    }
}

/// The Mirror row of the paint and edit sections (MCP `mirror`): off, or
/// an axis and a plane, the object's centre when `at` is empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MirrorField {
    pub on: bool,
    /// 0 x, 1 y, 2 z.
    pub axis: usize,
    /// The plane's coordinate in cells; empty is the object's centre.
    pub at: String,
}

impl MirrorField {
    /// The MCP `mirror` argument, or `None` when off.
    pub(crate) fn arg(&self) -> Result<Option<Value>, String> {
        if !self.on {
            return Ok(None);
        }
        let axis = ["x", "y", "z"][self.axis.min(2)];
        let at = self.at.trim();
        if at.is_empty() {
            return Ok(Some(json!({ "axis": axis })));
        }
        let value: f64 = at
            .parse()
            .map_err(|_| tr_fmt!("Mirror: `{0}` is not a number", at))?;
        crate::tools::Mirror::at(self.axis.min(2), value)?;
        Ok(Some(json!({ "axis": axis, "at": value })))
    }

    /// Put the argument into `args` when on.
    pub(crate) fn write(&self, args: &mut Value) -> Result<(), String> {
        if let Some(mirror) = self.arg()? {
            args["mirror"] = mirror;
        }
        Ok(())
    }

    /// The plane for a viewport edit of `cells`: `at`, or their centre.
    pub(crate) fn plane(&self, cells: &HashMap<Cell, u8>) -> Option<crate::tools::Mirror> {
        if !self.on {
            return None;
        }
        let axis = self.axis.min(2);
        match self.at.trim().parse::<f64>() {
            Ok(at) => crate::tools::Mirror::at(axis, at).ok(),
            Err(_) => crate::tools::Mirror::about_centre(axis, cells.keys().copied()),
        }
    }
}

/// The Surface stroke section: a stroke through points that snaps to the
/// active object's surface.
#[derive(Clone, Debug, PartialEq)]
pub struct StrokePanel {
    /// One point `x y z` per line.
    pub points: String,
    pub smooth: bool,
    pub width: f32,
    pub depth: i32,
    pub reach: f32,
    /// Erase instead of painting the active slot.
    pub groove: bool,
    /// Slots that may change; empty is every slot.
    pub only: String,
    /// The points are world cells (MCP `space: "world"`).
    pub world: bool,
    pub mirror: MirrorField,
}

impl Default for StrokePanel {
    fn default() -> Self {
        Self {
            points: String::new(),
            smooth: true,
            width: 1.0,
            depth: 1,
            reach: 8.0,
            groove: false,
            only: String::new(),
            world: false,
            mirror: MirrorField::default(),
        }
    }
}

impl StrokePanel {
    /// The MCP `surface_stroke` arguments, painting `active` unless a groove.
    pub(crate) fn args(&self, active: u8) -> Result<Value, String> {
        let mut points = Vec::new();
        for line in self.points.lines() {
            let parts: Vec<&str> = line
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter(|part| !part.is_empty())
                .collect();
            if parts.is_empty() {
                continue;
            }
            if parts.len() != 3 {
                return Err(tr_fmt!("Stroke: a point is x y z, not `{0}`", line.trim()));
            }
            let point = parts
                .iter()
                .map(|part| {
                    part.parse::<f64>()
                        .map_err(|_| tr_fmt!("Stroke: `{0}` is not a number", part))
                })
                .collect::<Result<Vec<_>, _>>()?;
            points.push(point);
        }
        if points.len() < 2 {
            return Err(tr_mark!("Stroke: give at least two points, one per line.").into());
        }
        let mut args = json!({
            "points": points,
            "palette": if self.groove { 0 } else { active.max(1) },
            "curve": if self.smooth { "smooth" } else { "polyline" },
            "width": self.width,
            "depth": self.depth.max(1),
            "reach": self.reach,
        });
        let only = slot_field(tr_mark!("Stroke"), &self.only)?;
        if !only.is_empty() {
            args["only"] = json!(only);
        }
        if self.world {
            args["space"] = json!("world");
        }
        self.mirror.write(&mut args)?;
        Ok(args)
    }
}

/// The Shell plates section: a plate pattern over a dome.
#[derive(Clone, Debug, PartialEq)]
pub struct PlatesPanel {
    /// 0 rings, 1 voronoi.
    pub layout: usize,
    /// Plates per ring, such as `5 9`.
    pub rings: String,
    pub central: f32,
    pub band: f32,
    pub band_count: i32,
    pub rim: f32,
    /// Slot lists per kind; empty central and band take the ring's, an
    /// empty rim the band's.
    pub ring_slots: String,
    pub central_slots: String,
    pub band_slots: String,
    pub rim_slots: String,
    pub seam: i32,
    /// Cut the seams instead of painting them.
    pub groove: bool,
    pub seam_width: f32,
    pub seam_depth: i32,
    pub depth: i32,
    pub facing: f32,
    /// Only cells of these slots; empty is every slot.
    pub only: String,
    pub jitter: f32,
    pub symmetric: bool,
    pub seed: i32,
}

impl Default for PlatesPanel {
    fn default() -> Self {
        Self {
            layout: 0,
            rings: "6".into(),
            central: 0.22,
            band: 0.15,
            band_count: 12,
            rim: 1.0,
            ring_slots: String::new(),
            central_slots: String::new(),
            band_slots: String::new(),
            rim_slots: String::new(),
            seam: 1,
            groove: false,
            seam_width: 1.0,
            seam_depth: 1,
            depth: 1,
            facing: 80.0,
            only: String::new(),
            jitter: 0.25,
            symmetric: true,
            seed: 1,
        }
    }
}

impl PlatesPanel {
    /// The MCP `shell_plates` arguments over the inclusive box `region`,
    /// or the whole object. An empty ring slot list paints `active`.
    pub(crate) fn args(&self, active: u8, region: Option<(Cell, Cell)>) -> Result<Value, String> {
        let rings: Vec<u32> = self
            .rings
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|part| !part.is_empty())
            .map(|part| {
                part.parse::<u32>()
                    .map_err(|_| tr_fmt!("Plates: ring `{0}` is not a plate count", part))
            })
            .collect::<Result<_, _>>()?;
        let mut ring = slot_field(tr_mark!("Plates"), &self.ring_slots)?;
        if ring.is_empty() {
            ring.push(active.max(1));
        }
        let mut palettes = json!({
            "ring": ring,
            "seam": if self.groove { 0 } else { self.seam.clamp(1, 255) },
        });
        for (key, text) in [
            ("central", &self.central_slots),
            ("band", &self.band_slots),
            ("rim", &self.rim_slots),
        ] {
            let slots = slot_field(tr_mark!("Plates"), text)?;
            if !slots.is_empty() {
                palettes[key] = json!(slots);
            }
        }
        let mut args = json!({
            "palettes": palettes,
            "layout": if self.layout == 1 { "voronoi" } else { "rings" },
            "rings": rings,
            "central": self.central,
            "band": self.band,
            "bandCount": self.band_count.max(0),
            "rim": self.rim,
            "seamWidth": self.seam_width,
            "seamDepth": self.seam_depth.max(1),
            "depth": self.depth.max(1),
            "facing": self.facing,
            "jitter": self.jitter,
            "symmetric": self.symmetric,
            "seed": self.seed.max(0),
        });
        let only = slot_field(tr_mark!("Plates"), &self.only)?;
        if !only.is_empty() {
            args["only"] = json!(only);
        }
        if let Some((min, max)) = region {
            for (key, value) in ["x0", "y0", "z0", "x1", "y1", "z1"]
                .iter()
                .zip([min.0, min.1, min.2, max.0, max.1, max.2])
            {
                args[*key] = json!(value);
            }
        }
        Ok(args)
    }
}

/// `, N on the mirrored side` when a reply has `mirrored`.
pub(crate) fn mirrored_note(reply: &Value) -> String {
    match reply.get("mirrored").and_then(Value::as_u64) {
        Some(count) => tr_fmt!(", {0} more on the mirrored side", count),
        None => String::new(),
    }
}

/// The Components section: connected parts of the active object.
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentsPanel {
    /// 6, 18, or 26.
    pub connectivity: u8,
    pub keep: u32,
    pub min_cells: u32,
    /// `x y z` of the part to act on, and of the part that stays.
    pub seed: String,
    pub anchor: String,
    pub offset: [i32; 3],
    /// Name of the object Split makes.
    pub name: String,
}

impl Default for ComponentsPanel {
    fn default() -> Self {
        Self {
            connectivity: 26,
            keep: 1,
            min_cells: 8,
            seed: String::new(),
            anchor: String::new(),
            offset: [0, 0, 0],
            name: String::new(),
        }
    }
}

/// A point `x y z` typed in a panel, or `None` when the field is empty.
fn point_field(what: &str, text: &str) -> Result<Option<Vec<f64>>, String> {
    let parts: Vec<&str> = text
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|part| !part.is_empty())
        .collect();
    if parts.is_empty() {
        return Ok(None);
    }
    if parts.len() != 3 {
        return Err(tr_fmt!(
            "{0}: a cell is x y z, not `{1}`",
            Name(what),
            text.trim()
        ));
    }
    parts
        .iter()
        .map(|part| {
            part.parse::<f64>()
                .map_err(|_| tr_fmt!("{0}: `{1}` is not a number", Name(what), part))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

impl ComponentsPanel {
    /// The MCP `components` arguments of `op`.
    pub(crate) fn args(&self, op: &str) -> Result<Value, String> {
        let mut args = json!({"op": op, "connectivity": self.connectivity});
        match op {
            "keep_largest" => args["keep"] = json!(self.keep.max(1)),
            "remove_small" => args["minCells"] = json!(self.min_cells),
            "move" => args["offset"] = json!(self.offset),
            _ => {}
        }
        if matches!(op, "delete" | "move" | "split") {
            let seed = point_field(tr_mark!("Seed"), &self.seed)?.ok_or(tr_mark!(
                "Components: set a seed cell of the part first (Seed at selection)."
            ))?;
            args["seed"] = json!(seed);
            if let Some(anchor) = point_field(tr_mark!("Anchor"), &self.anchor)? {
                args["anchor"] = json!(anchor);
            }
        }
        if op == "split" && !self.name.trim().is_empty() {
            args["name"] = json!(self.name.trim());
        }
        Ok(args)
    }
}

/// The De-terrace section: MCP `deterrace` on the active object.
#[derive(Clone, Debug, PartialEq)]
pub struct TerracePanel {
    /// 0 blocks, 1 stagger.
    pub mode: usize,
    pub size: i32,
    pub fill: f32,
    pub tolerance: i32,
    pub run: i32,
    pub jitter: f32,
    pub seed: i32,
}

impl Default for TerracePanel {
    fn default() -> Self {
        Self {
            mode: 0,
            size: crate::ops::default_i32("deterrace", "size"),
            fill: crate::ops::default_f32("deterrace", "fill"),
            tolerance: 2,
            run: crate::ops::default_i32("deterrace", "run"),
            jitter: crate::ops::default_f32("deterrace", "jitter"),
            seed: crate::ops::default_i32("deterrace", "seed"),
        }
    }
}

impl TerracePanel {
    /// The MCP `deterrace` arguments, over `region` when given.
    pub(crate) fn args(&self, region: Option<(Cell, Cell)>) -> Value {
        let mut args = if self.mode == 1 {
            json!({"mode": "stagger", "run": self.run, "jitter": self.jitter, "seed": self.seed.max(0)})
        } else {
            json!({"mode": "blocks", "size": self.size, "fill": self.fill, "tolerance": self.tolerance})
        };
        if let Some((min, max)) = region {
            for (key, value) in [
                ("x0", min.0),
                ("y0", min.1),
                ("z0", min.2),
                ("x1", max.0),
                ("y1", max.1),
                ("z1", max.2),
            ] {
                args[key] = json!(value);
            }
        }
        args
    }
}

/// The Reduce palette section: MCP `reduce_palette` on the active object.
#[derive(Clone, Debug, PartialEq)]
pub struct ReducePanel {
    /// 0 cluster into Colors, 1 snap to the Palette list, 2 despeckle only.
    pub mode: usize,
    pub colors: i32,
    /// Slots or #rrggbb colours, for snapping.
    pub palette: String,
    pub accents: bool,
    pub despeckle: i32,
    pub min_same: i32,
    pub protect: String,
}

impl Default for ReducePanel {
    fn default() -> Self {
        Self {
            mode: 0,
            colors: 8,
            palette: String::new(),
            accents: true,
            despeckle: crate::ops::default_i32("reduce_palette", "despeckle"),
            min_same: crate::ops::default_i32("reduce_palette", "minSame"),
            protect: String::new(),
        }
    }
}

impl ReducePanel {
    /// The MCP `reduce_palette` arguments (also `import_mesh`'s `clean`),
    /// over `region` when given.
    pub(crate) fn args(&self, region: Option<(Cell, Cell)>) -> Result<Value, String> {
        let mut args = json!({
            "despeckle": self.despeckle.clamp(0, 16),
            "minSame": self.min_same.clamp(0, 26),
        });
        match self.mode {
            0 => {
                args["colors"] = json!(self.colors.clamp(1, 64));
                args["accents"] = json!(self.accents);
            }
            1 => {
                let list: Vec<Value> = self
                    .palette
                    .split(|c: char| c == ',' || c.is_whitespace())
                    .filter(|p| !p.is_empty())
                    .map(|p| {
                        p.parse::<u64>()
                            .map(Value::from)
                            .unwrap_or_else(|_| json!(p))
                    })
                    .collect();
                if list.is_empty() {
                    return Err(tr_mark!(
                        "Reduce palette: list the slots or #rrggbb colours to snap to."
                    )
                    .into());
                }
                args["palette"] = json!(list);
            }
            _ => {}
        }
        let protect = slot_field(tr_mark!("Reduce palette"), &self.protect)?;
        if !protect.is_empty() {
            args["protect"] = json!(protect);
        }
        if let Some((min, max)) = region {
            for (key, value) in [
                ("x0", min.0),
                ("y0", min.1),
                ("z0", min.2),
                ("x1", max.0),
                ("y1", max.1),
                ("z1", max.2),
            ] {
                args[key] = json!(value);
            }
        }
        Ok(args)
    }
}

/// The Split parts section: MCP `split_parts` on the active object.
#[derive(Clone, Debug, PartialEq)]
pub struct PartsPanel {
    /// One part per line: `name x y z [x y z ...]`, `name bone=NAME`, or
    /// `name marker=NAME`, each optionally followed by `| nx ny nz ax ay az`
    /// cutting planes.
    pub parts: String,
    /// The points are world cells (MCP `space: "world"`).
    pub world: bool,
    pub geodesic: bool,
    pub remove_source: bool,
    pub bind: bool,
}

impl Default for PartsPanel {
    fn default() -> Self {
        Self {
            parts: String::new(),
            world: false,
            geodesic: true,
            remove_source: crate::ops::default_bool("split_parts", "removeSource"),
            bind: crate::ops::default_bool("split_parts", "bind"),
        }
    }
}

impl PartsPanel {
    /// The MCP `split_parts` arguments.
    pub(crate) fn args(&self) -> Result<Value, String> {
        let mut parts = Vec::new();
        for (n, line) in self.parts.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let mut pieces = line.split('|');
            let head = pieces.next().unwrap_or("");
            let mut words = head.split_whitespace();
            let name = words
                .next()
                .ok_or_else(|| tr_fmt!("Split parts: line {0} needs a name", n + 1))?;
            let rest: Vec<&str> = words.collect();
            let mut part = json!({"name": name});
            if let Some(bone) = rest.iter().find_map(|w| w.strip_prefix("bone=")) {
                part["bone"] = json!(bone);
            } else if let Some(marker) = rest.iter().find_map(|w| w.strip_prefix("marker=")) {
                part["marker"] = json!(marker);
            } else {
                let numbers: Vec<f64> = rest
                    .iter()
                    .map(|w| {
                        w.trim_matches(',').parse::<f64>().map_err(|_| {
                            tr_fmt!("Split parts: line {0}: `{1}` is not a number", n + 1, w)
                        })
                    })
                    .collect::<Result<_, _>>()?;
                if numbers.is_empty() || !numbers.len().is_multiple_of(3) {
                    return Err(tr_fmt!("Split parts: line {0} is name x y z [x y z ...], name bone=NAME, or name marker=NAME", n + 1));
                }
                let points: Vec<Value> = numbers.chunks(3).map(|p| json!(p)).collect();
                part["points"] = json!(points);
            }
            let mut planes = Vec::new();
            for plane in pieces {
                let numbers: Vec<f64> = plane
                    .split_whitespace()
                    .map(|w| w.trim_matches(',').parse::<f64>())
                    .collect::<Result<_, _>>()
                    .map_err(|_| {
                        tr_fmt!("Split parts: line {0}: a plane is nx ny nz ax ay az", n + 1)
                    })?;
                if numbers.len() != 6 {
                    return Err(tr_fmt!(
                        "Split parts: line {0}: a plane is nx ny nz ax ay az",
                        n + 1
                    ));
                }
                planes.push(json!({"normal": &numbers[..3], "at": &numbers[3..]}));
            }
            if !planes.is_empty() {
                part["planes"] = json!(planes);
            }
            parts.push(part);
        }
        if parts.is_empty() {
            return Err(
                tr_mark!("Split parts: add a line per part, such as `head 12 30 14`.").into(),
            );
        }
        let mut args = json!({
            "parts": parts,
            "metric": if self.geodesic { "geodesic" } else { "euclidean" },
            "removeSource": self.remove_source,
            "bind": self.bind,
        });
        if self.world {
            args["space"] = json!("world");
        }
        Ok(args)
    }
}

/// The fields of the Object edits sections.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditPanels {
    pub terrace: TerracePanel,
    pub reduce: ReducePanel,
    pub parts: PartsPanel,
    pub components: ComponentsPanel,
    pub split: SplitPanel,
    pub recolor: RecolorPanel,
    pub intersect: IntersectPanel,
    pub stroke: StrokePanel,
    pub plates: PlatesPanel,
    /// Mirror of the viewport's brush and shape tools.
    pub viewport_mirror: MirrorField,
    /// The palette dock's hex field for the active slot.
    pub hex: String,
    /// The Bones panel's joint snap, an index of none, corner, center, half.
    pub joint_snap: usize,
}

impl Session {
    /// The Recolor button: MCP `recolor` over the selection's box, or the
    /// whole active object.
    pub fn recolor_from_panel(&mut self) {
        let region = cell_bounds(self.picked.iter().copied());
        let args = match self.edit.recolor.args(region) {
            Ok(args) => args,
            Err(err) => {
                self.status = err;
                return;
            }
        };
        self.status = match crate::remote::apply(self, "voxel.recolor", &args) {
            Ok(reply) => tr_fmt!(
                "Recoloured {0} of {1} matching cells{2}.",
                reply["changed"],
                reply["matched"],
                mirrored_note(&reply)
            ),
            Err(err) => err,
        };
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
    }

    /// The Terrain section's Build terrain: the section's MCP `terrain`
    /// arguments and its roads, one undo step.
    pub fn terrain_from_panel(&mut self) {
        let roads = match parse_roads(&self.terrain_roads) {
            Ok(roads) => roads,
            Err(err) => {
                self.status = err;
                return;
            }
        };
        let mut extra = super::op_args::OpArgs::new();
        if !roads.is_empty() {
            extra.insert("roads".into(), serde_json::json!(roads));
        }
        let args = match self.op_call("terrain", extra) {
            Ok(args) => args,
            Err(err) => {
                self.status = err;
                return;
            }
        };
        self.status = match crate::remote::apply(self, "voxel.terrain", &args) {
            Ok(reply) => tr_fmt!(
                "Built terrain: {0} ground and {1} water cells, peak {2}.",
                reply["ground"],
                reply["water"],
                reply["peak"]
            ),
            Err(err) => err,
        };
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
    }

    /// The Intersect button: the active object cut to the shape inscribed
    /// in the selection's box (MCP fill with `mode: "intersect"`).
    pub fn intersect_from_panel(&mut self) {
        let Some((min, max)) = cell_bounds(self.picked.iter().copied()) else {
            self.status = tr_mark!("Intersect: select the box the shape fills first.").into();
            return;
        };
        let (method, args) = self.edit.intersect.args(min, max);
        self.status = match crate::remote::apply(self, method, &args) {
            Ok(reply) => tr_fmt!("Kept the cells inside; {0} removed.", reply["changed"]),
            Err(err) => err,
        };
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
    }

    /// MCP `split_parts`' writes: each part's world cells into the object
    /// of its name (made, or emptied and moved to `[0, 0, 0]`), so local
    /// cells are world cells; bound to the bone of its name with `bind`;
    /// and the `source` removed with `remove`.
    pub(crate) fn place_parts(
        &mut self,
        source: usize,
        parts: &[(String, HashMap<Cell, u8>)],
        remove: bool,
        bind: bool,
    ) -> Result<(), String> {
        for (name, cells) in parts {
            super::objects::check_object_name(name)?;
            if let Some((min, max)) = cell_bounds(cells.keys().copied()) {
                let span = [max.0 - min.0 + 1, max.1 - min.1 + 1, max.2 - min.2 + 1];
                if span.iter().any(|axis| *axis > 256) {
                    return Err(format!(
                        "part `{name}` would be {}x{}x{}; .vox models are at most 256 per axis",
                        span[0], span[1], span[2]
                    ));
                }
            }
        }
        let source_name = self.objects[source].name.clone();
        let hidden = self.objects[source].hidden;
        for (name, cells) in parts {
            let index = match self.objects.iter().position(|o| &o.name == name) {
                Some(index) => index,
                None => self.add_object(Some(name), [0, 0, 0], None, false)?,
            };
            self.commit();
            self.checkpoint();
            let object = &mut self.objects[index];
            *object.cells = cells.clone();
            object.translation = (0, 0, 0);
            object.box_min = (0, 0, 0);
            object.dims = (0, 0, 0);
            object.rot = ROT_IDENTITY;
            object.model_dims = (0, 0, 0);
            if &source_name != name {
                object.hidden = hidden;
            }
            self.commit();
            if bind && self.skeleton.bones.iter().any(|b| &b.name == name) {
                self.bind_object(index, Some(name))?;
            }
        }
        if remove {
            let index = self
                .objects
                .iter()
                .position(|o| o.name == source_name)
                .ok_or("the source object is gone")?;
            self.remove_object(index)?;
        }
        self.clear_picked();
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        Ok(())
    }

    /// Split parts' Seed at selection: the selection's centre as a new
    /// line, named `part`.
    pub fn parts_seed_at_selection(&mut self) {
        let Some((min, max)) = cell_bounds(self.picked.iter().copied()) else {
            self.status = tr_mark!("Split parts: select cells first.").into();
            return;
        };
        let by = if self.edit.parts.world {
            self.active().translation
        } else {
            (0, 0, 0)
        };
        let mid = |a: i32, b: i32, o: i32| (a + b) / 2 + o;
        let line = format!(
            "part {} {} {}",
            mid(min.0, max.0, by.0),
            mid(min.1, max.1, by.1),
            mid(min.2, max.2, by.2)
        );
        let parts = &mut self.edit.parts.parts;
        if !parts.is_empty() && !parts.ends_with('\n') {
            parts.push('\n');
        }
        parts.push_str(&line);
    }

    /// The Split parts button: MCP `split_parts` on the active object.
    pub fn split_parts_from_panel(&mut self) {
        let args = match self.edit.parts.args() {
            Ok(args) => args,
            Err(err) => {
                self.status = err;
                return;
            }
        };
        self.status = match crate::remote::apply(self, "object.split_parts", &args) {
            Ok(reply) => {
                let parts: Vec<String> = reply["parts"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|p| format!("{} {}", p["name"].as_str().unwrap_or("?"), p["cells"]))
                    .collect();
                tr_fmt!(
                    "Split into {0} ({1} cells no path reached).",
                    parts.join(", "),
                    reply["unreached"]
                )
            }
            Err(err) => err,
        };
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
    }

    /// The Reduce palette button: MCP `reduce_palette` over the selection's
    /// box, or the whole object.
    pub fn reduce_from_panel(&mut self) {
        let region = cell_bounds(self.picked.iter().copied());
        let args = match self.edit.reduce.args(region) {
            Ok(args) => args,
            Err(err) => {
                self.status = err;
                return;
            }
        };
        self.status = match crate::remote::apply(self, "voxel.reduce_palette", &args) {
            Ok(reply) => tr_fmt!(
                "Slots {0} → {1}; {2} cells changed, {3} despeckled.",
                reply["slots"]["before"],
                reply["slots"]["after"],
                reply["changed"],
                reply["despeckled"]
            ),
            Err(err) => err,
        };
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
    }

    /// The De-terrace button: MCP `deterrace` over the selection's box, or
    /// the whole object.
    pub fn deterrace_from_panel(&mut self) {
        let region = cell_bounds(self.picked.iter().copied());
        let args = self.edit.terrace.args(region);
        self.status = match crate::remote::apply(self, "voxel.deterrace", &args) {
            Ok(reply) => {
                let mode = if reply["mode"] == "stagger" {
                    Name(tr_mark!("Staggered:"))
                } else {
                    Name(tr_mark!("Blocks:"))
                };
                tr_fmt!("{0} {1} cells added, {2} removed; one-cell steps {3} → {4}, longest straight run {5} → {6}.",
                    mode,
                    reply["added"],
                    reply["removed"],
                    reply["steps"]["before"],
                    reply["steps"]["after"],
                    reply["longestRun"]["before"],
                    reply["longestRun"]["after"]
                )
            }
            Err(err) => err,
        };
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
    }

    /// A Components button: MCP `components` with `op` on the active object.
    pub fn components_from_panel(&mut self, op: &str) {
        let args = match self.edit.components.args(op) {
            Ok(args) => args,
            Err(err) => {
                self.status = err;
                return;
            }
        };
        self.status = match crate::remote::apply(self, "voxel.components", &args) {
            Ok(reply) => {
                let sizes: Vec<String> = reply["components"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(6)
                    .map(|part| part["cells"].to_string())
                    .collect();
                let mut sizes = sizes.join(", ");
                if reply["count"].as_u64().unwrap_or(0) > 6 {
                    sizes.push_str(", ...");
                }
                let mut text = tr_fmt!("{0} parts ({1}).", reply["count"], sizes);
                match op {
                    "list" => {}
                    "split" => text.push_str(&tr_fmt!(
                        " Split {0} cells into {1}.",
                        reply["selected"],
                        reply["name"]
                    )),
                    _ => text.push_str(&tr_fmt!(" {0} cells changed.", reply["changed"])),
                }
                if reply.get("cut").is_some() {
                    text.push_str(&tr_fmt!(" Neck cut: {0} cells.", reply["cut"]));
                }
                text
            }
            Err(err) => err,
        };
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
    }

    /// Set the Components seed (or anchor) to the selection's centre.
    pub fn components_cell_at_selection(&mut self, anchor: bool) {
        let Some((min, max)) = cell_bounds(self.picked.iter().copied()) else {
            self.status = tr_mark!("Components: select cells first.").into();
            return;
        };
        let centre = |a: i32, b: i32| (a + b).div_euclid(2);
        let line = format!(
            "{} {} {}",
            centre(min.0, max.0),
            centre(min.1, max.1),
            centre(min.2, max.2)
        );
        let panel = &mut self.edit.components;
        if anchor {
            panel.anchor = line;
        } else {
            panel.seed = line;
        }
    }

    /// The Stroke button: MCP `surface_stroke` on the active object.
    pub fn stroke_from_panel(&mut self) {
        let args = match self.edit.stroke.args(self.active_slot) {
            Ok(args) => args,
            Err(err) => {
                self.status = err;
                return;
            }
        };
        self.status = match crate::remote::apply(self, "voxel.surface_stroke", &args) {
            Ok(reply) => {
                let mut text = tr_fmt!(
                    "Stroked {0} cells ({1} changed){2}.",
                    reply["cells"],
                    reply["changed"],
                    mirrored_note(&reply)
                );
                if reply["missed"].as_u64().unwrap_or(0) > 0 {
                    text.push_str(&tr_fmt!(
                        " {0} samples found no surface within reach.",
                        reply["missed"]
                    ));
                }
                text
            }
            Err(err) => err,
        };
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
    }

    /// The Paint plates button: MCP `shell_plates` over the selection's
    /// box, or the whole active object.
    pub fn plates_from_panel(&mut self) {
        let region = cell_bounds(self.picked.iter().copied());
        let args = match self.edit.plates.args(self.active_slot, region) {
            Ok(args) => args,
            Err(err) => {
                self.status = err;
                return;
            }
        };
        self.status = match crate::remote::apply(self, "voxel.shell_plates", &args) {
            Ok(reply) => {
                let mut text = tr_fmt!(
                    "Painted {0} plates over {1} cells ({2} seam cells, {3} changed).",
                    reply["plates"],
                    reply["taken"],
                    reply["seams"],
                    reply["changed"]
                );
                if reply["unreached"].as_u64().unwrap_or(0) > 0 {
                    text.push_str(&tr_fmt!(
                        " {0} cells are not joined to the apex and were left alone.",
                        reply["unreached"]
                    ));
                }
                text
            }
            Err(err) => err,
        };
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
    }

    /// Add the selection's centre as the stroke's next point.
    pub fn stroke_point_at_selection(&mut self) {
        let Some((min, max)) = cell_bounds(self.picked.iter().copied()) else {
            self.status = tr_mark!("Stroke: select cells first.").into();
            return;
        };
        let centre = |a: i32, b: i32| f64::from(a + b) / 2.0;
        let line = format!(
            "{} {} {}",
            centre(min.0, max.0),
            centre(min.1, max.1),
            centre(min.2, max.2)
        );
        let points = &mut self.edit.stroke.points;
        if !points.is_empty() && !points.ends_with('\n') {
            points.push('\n');
        }
        points.push_str(&line);
    }

    /// The palette dock's hex field: MCP `set_palette` with `color` on the
    /// active slot.
    pub fn palette_hex_from_panel(&mut self) {
        let args = json!({"index": self.active_slot, "color": self.edit.hex.trim()});
        self.status = match crate::remote::apply(self, "palette.set", &args) {
            Ok(_) => {
                self.edit.hex.clear();
                tr_fmt!(
                    "Slot {0} is {1}.",
                    self.active_slot,
                    args["color"].as_str().unwrap_or("")
                )
            }
            Err(err) => err,
        };
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
    }

    /// The Split object button: MCP `split_object` on the active object.
    pub fn split_from_panel(&mut self) {
        let args = match self.edit.split.args(self.selected) {
            Ok(args) => args,
            Err(err) => {
                self.status = err;
                return;
            }
        };
        self.status = match crate::remote::apply(self, "object.split", &args) {
            Ok(reply) => tr_fmt!(
                "Split {0} cells into {1} (object {2}).",
                reply["cells"],
                reply["name"],
                reply["target"]
            ),
            Err(err) => err,
        };
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
    }
}

/// The Terrain section's roads: one road per line, numbers in `x y` pairs
/// separated by spaces or commas.
pub(crate) fn parse_roads(text: &str) -> Result<Vec<Vec<[f64; 2]>>, String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .enumerate()
        .map(|(at, line)| {
            let numbers: Vec<f64> = line
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter(|part| !part.is_empty())
                .map(|part| part.parse::<f64>())
                .collect::<Result<_, _>>()
                .map_err(|_| tr_fmt!("Road {0}: numbers only, in x y pairs.", at + 1))?;
            if numbers.len() < 4 || !numbers.len().is_multiple_of(2) {
                return Err(tr_fmt!("Road {0}: at least two x y points.", at + 1));
            }
            Ok(numbers.chunks(2).map(|p| [p[0], p[1]]).collect())
        })
        .collect()
}
