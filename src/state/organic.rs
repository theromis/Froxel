//! The organic shaping tools in the editor: the Sculpt tool, which runs MCP
//! `brush` along a drag, and the Deform, Loft, and Blend shapes panels, which
//! build MCP `deform`, `loft`, and `blend_shapes` arguments and run the MCP
//! handler, so the editor and MCP share one path.

use glam::Vec3;
use serde_json::{json, Value};

use super::geom::{cell_bounds, raycast};
use super::stone::rows;
use super::{parse_slots, Cell, Cells, Session};
use crate::remote::Organic;
use crate::tools::BrushOp;

/// The Sculpt tool's brush, as MCP `brush` takes it.
#[derive(Clone, PartialEq)]
pub struct SculptBrush {
    pub op: BrushOp,
    pub radius: f32,
    pub strength: f32,
    /// 0 smooth, 1 linear, 2 constant.
    pub falloff: usize,
    /// Palette indices separated by commas or spaces; empty changes every slot.
    pub only: String,
}

impl Default for SculptBrush {
    fn default() -> Self {
        Self {
            op: BrushOp::Inflate,
            radius: crate::ops::default_f32("brush", "radius"),
            strength: crate::ops::default_f32("brush", "strength"),
            falloff: 0,
            only: String::new(),
        }
    }
}

pub const SCULPT_OPS: [(&str, BrushOp, &str); 5] = [
    (
        tr_mark!("Inflate"),
        BrushOp::Inflate,
        tr_mark!("Push the surface out along the drag"),
    ),
    (
        tr_mark!("Deflate"),
        BrushOp::Deflate,
        tr_mark!("Push the surface in (dig) along the drag"),
    ),
    (
        tr_mark!("Smooth"),
        BrushOp::Smooth,
        tr_mark!("Melt bumps and pits under the drag"),
    ),
    (
        tr_mark!("Flatten"),
        BrushOp::Flatten,
        tr_mark!("Cut bumps and fill pits toward the mean plane"),
    ),
    (
        tr_mark!("Grab"),
        BrushOp::Grab,
        tr_mark!("Pull the cells under the press along the drag, in the view plane"),
    ),
];

impl SculptBrush {
    /// MCP `brush` arguments for a stroke through `points`, with `vector`
    /// for a grab.
    pub(crate) fn args(&self, points: &[[f64; 3]], vector: [f64; 3]) -> Result<Value, String> {
        let only = parse_slots(&self.only).map_err(|err| tr_fmt!("Only: {0}", err))?;
        let mut args = json!({
            "op": self.op.name(),
            "points": points,
            "radius": self.radius,
            "strength": self.strength,
            "falloff": (["smooth", "linear", "constant"][self.falloff.min(2)]),
            "only": only,
        });
        if self.op == BrushOp::Grab {
            args["vector"] = json!(vector);
        }
        Ok(args)
    }
}

/// A Sculpt drag in progress: the cells when it began, the dab centres so
/// far, and for a grab the pressed point and the view direction.
#[derive(Clone)]
pub(crate) struct SculptStroke {
    base: Cells,
    points: Vec<[f64; 3]>,
    anchor: Vec3,
    view: Vec3,
}

/// The Deform panel: MCP `deform`.
#[derive(Clone, PartialEq)]
pub struct DeformPanel {
    /// 0 bend, 1 taper, 2 twist, 3 displace, 4 scale.
    pub op: usize,
    /// 0 x, 1 y, 2 z.
    pub axis: usize,
    /// Origin and length along the axis; `None` is the cells' own.
    pub origin: Option<f32>,
    pub length: Option<f32>,
    pub angle: f32,
    /// Index into [`super::DIRECTIONS`].
    pub direction: usize,
    pub start: f32,
    pub end: f32,
    pub amplitude: f32,
    pub scale: f32,
    pub octaves: i32,
    pub bias: f32,
    pub seed: i32,
    /// Scale: the centre of the part (local cells), the factor per axis,
    /// the rigid radius, and the falloff.
    pub point: [f32; 3],
    pub factor: [f32; 3],
    pub radius: f32,
    pub falloff: f32,
    /// MCP `minFeature`: report parts thinner than this; 0 is off.
    pub min_feature: i32,
}

impl Default for DeformPanel {
    fn default() -> Self {
        Self {
            op: 0,
            axis: 2,
            origin: None,
            length: None,
            angle: 30.0,
            direction: 0,
            start: 1.0,
            end: 0.5,
            amplitude: 2.0,
            scale: 8.0,
            octaves: 2,
            bias: 0.0,
            seed: crate::ops::default_i32("deform", "seed"),
            point: [0.0; 3],
            factor: [1.5; 3],
            radius: 4.0,
            falloff: 4.0,
            min_feature: 0,
        }
    }
}

pub const DEFORM_OPS: [&str; 5] = ["bend", "taper", "twist", "displace", "scale"];

impl DeformPanel {
    fn args(&self) -> Value {
        let mut args = json!({
            "op": DEFORM_OPS[self.op.min(4)],
            "axis": (["x", "y", "z"][self.axis.min(2)]),
        });
        if let Some(origin) = self.origin {
            args["origin"] = json!(origin);
        }
        if let Some(length) = self.length {
            args["length"] = json!(length);
        }
        match self.op {
            0 => {
                args["angle"] = json!(self.angle);
                args["direction"] =
                    json!(["+x", "-x", "+y", "-y", "+z", "-z"][self.direction.min(5)]);
            }
            1 => {
                args["start"] = json!(self.start);
                args["end"] = json!(self.end);
            }
            2 => args["angle"] = json!(self.angle),
            4 => {
                args["point"] = json!(self.point);
                args["factor"] = json!(self.factor);
                args["radius"] = json!(self.radius);
                args["falloff"] = json!(self.falloff);
            }
            _ => {
                args["amplitude"] = json!(self.amplitude);
                args["scale"] = json!(self.scale);
                args["octaves"] = json!(self.octaves);
                args["bias"] = json!(self.bias);
                args["seed"] = json!(self.seed.max(0));
            }
        }
        if self.min_feature >= 2 {
            args["minFeature"] = json!(self.min_feature.min(16));
        }
        args
    }
}

/// The Loft panel: MCP `loft`.
#[derive(Clone, PartialEq)]
pub struct LoftPanel {
    /// One point per line: `x y z`, then optional `rx ry roll flatTop noise
    /// frequency`.
    pub points: String,
    pub smooth: bool,
    pub round_caps: bool,
    pub rx: f32,
    pub ry: f32,
    pub roll: f32,
    pub flat_top: f32,
    pub noise: f32,
    pub frequency: f32,
    /// Palette indices separated by commas or spaces; empty is the active slot.
    pub palettes: String,
    /// 0 rings, 1 stripes, 2 random.
    pub pattern: usize,
    pub period: f32,
    /// 0 replace, 1 empty, 2 paint.
    pub mode: usize,
    pub seed: i32,
}

impl Default for LoftPanel {
    fn default() -> Self {
        Self {
            points: "0 0 0 6 5\n12 2 1 4 3.5\n24 0 2 2.5 2".into(),
            smooth: true,
            round_caps: false,
            rx: 3.0,
            ry: 3.0,
            roll: crate::ops::default_f32("loft", "roll"),
            flat_top: crate::ops::default_f32("loft", "flatTop"),
            noise: crate::ops::default_f32("loft", "noise"),
            frequency: crate::ops::default_f32("loft", "frequency"),
            palettes: String::new(),
            pattern: 0,
            period: crate::ops::default_f32("loft", "period"),
            mode: 0,
            seed: crate::ops::default_i32("loft", "seed"),
        }
    }
}

impl LoftPanel {
    fn args(&self, active: u8) -> Result<Value, String> {
        let mut palettes =
            parse_slots(&self.palettes).map_err(|err| tr_fmt!("Palettes: {0}", err))?;
        if palettes.is_empty() {
            palettes.push(active.max(1));
        }
        let keys = [
            "x",
            "y",
            "z",
            "rx",
            "ry",
            "roll",
            "flatTop",
            "noise",
            "frequency",
        ];
        let points: Vec<Value> = rows(&self.points, tr_mark!("Points"), 3..=9)?
            .into_iter()
            .map(|row| {
                Value::Object(
                    keys.iter()
                        .zip(row)
                        .map(|(key, value)| ((*key).to_string(), json!(value)))
                        .collect(),
                )
            })
            .collect();
        Ok(json!({
            "points": points,
            "curve": if self.smooth { "smooth" } else { "polyline" },
            "caps": if self.round_caps { "round" } else { "flat" },
            "rx": self.rx,
            "ry": self.ry,
            "roll": self.roll,
            "flatTop": self.flat_top,
            "noise": self.noise,
            "frequency": self.frequency,
            "palettes": palettes,
            "pattern": (["rings", "stripes", "random"][self.pattern.min(2)]),
            "period": self.period,
            "mode": (["replace", "empty", "paint"][self.mode.min(2)]),
            "seed": self.seed.max(0),
        }))
    }
}

/// The Blend shapes panel: MCP `blend_shapes`.
#[derive(Clone, PartialEq)]
pub struct BlendPanel {
    /// One shape per line: `sphere x y z r`, `ellipsoid x y z rx ry rz`,
    /// `box x y z sx sy sz [round]`, `capsule x0 y0 z0 x1 y1 z1 r0 [r1]`, or
    /// `torus x y z radius thickness`, then optional words `sub` or `int`,
    /// `k=N`, `slot=N`, and `rot=x,y,z`.
    pub shapes: String,
    pub k: f32,
    pub grow: f32,
    /// 0 nearest, 1 last.
    pub colors: usize,
    pub seam: f32,
    /// 0 replace, 1 empty, 2 paint, 3 intersect.
    pub mode: usize,
    /// Mirror across x about the object's centre.
    pub mirror: bool,
}

impl Default for BlendPanel {
    fn default() -> Self {
        Self {
            shapes: "ellipsoid 0 0 8 8 7 7\nellipsoid 0 -5 16 6 5 4\nsphere 3 -8 19 1.5 k=1\nsphere -3 -8 19 1.5 k=1".into(),
            k: crate::ops::default_f32("blend_shapes", "k"),
            grow: crate::ops::default_f32("blend_shapes", "grow"),
            colors: 0,
            seam: crate::ops::default_f32("blend_shapes", "seam"),
            mode: 0,
            mirror: false,
        }
    }
}

/// The shape names of the Blend shapes panel and how many numbers each takes.
pub const BLEND_SHAPES: [(&str, usize, usize); 5] = [
    ("sphere", 4, 4),
    ("ellipsoid", 4, 6),
    ("box", 6, 7),
    ("capsule", 7, 8),
    ("torus", 5, 5),
];

impl BlendPanel {
    fn args(&self, active: u8) -> Result<Value, String> {
        let mut shapes = Vec::new();
        for line in self.shapes.split(['\n', ';']).map(str::trim) {
            if line.is_empty() {
                continue;
            }
            shapes.push(blend_line(line, active)?);
        }
        let mut args = json!({
            "shapes": shapes,
            "k": self.k,
            "grow": self.grow,
            "colors": (["nearest", "last"][self.colors.min(1)]),
            "seam": self.seam,
            "mode": (["replace", "empty", "paint", "intersect"][self.mode.min(3)]),
        });
        if self.mirror {
            args["mirror"] = json!(true);
        }
        Ok(args)
    }
}

/// One line of the Blend shapes panel as an MCP shape.
fn blend_line(line: &str, active: u8) -> Result<Value, String> {
    let mut words = line.split_whitespace();
    let name = words.next().unwrap_or_default().to_lowercase();
    let Some(&(_, least, most)) = BLEND_SHAPES.iter().find(|s| s.0 == name) else {
        return Err(tr_fmt!(
            "Shapes: `{0}` must start with sphere, ellipsoid, box, capsule, or torus",
            line
        ));
    };
    let mut numbers = Vec::new();
    let mut shape = json!({"shape": name, "palette": active.max(1)});
    for word in words {
        if let Ok(n) = word.parse::<f64>() {
            numbers.push(n);
            continue;
        }
        let bad = || {
            tr_fmt!(
                "Shapes: `{0}` in `{1}` is not a number, sub, int, k=, slot=, or rot=",
                word,
                line
            )
        };
        match word.split_once('=') {
            None if word == "sub" => shape["op"] = json!("subtract"),
            None if word == "int" => shape["op"] = json!("intersect"),
            None if word == "add" => shape["op"] = json!("union"),
            Some(("k", v)) => shape["k"] = json!(v.parse::<f64>().map_err(|_| bad())?),
            Some(("slot", v)) => shape["palette"] = json!(v.parse::<u8>().map_err(|_| bad())?),
            Some(("rot", v)) => {
                let turn = v
                    .split(',')
                    .map(|p| p.parse::<f64>())
                    .collect::<Result<Vec<_>, _>>()
                    .ok()
                    .filter(|t| t.len() == 3)
                    .ok_or_else(bad)?;
                shape["rotate"] = json!(turn);
            }
            _ => return Err(bad()),
        }
    }
    if !(least..=most).contains(&numbers.len()) {
        return Err(tr_fmt!(
            "Shapes: {0} takes {1} to {2} numbers, not {3} in `{4}`",
            name,
            least,
            most,
            numbers.len(),
            line
        ));
    }
    // A cut takes the line's slot only when it names one.
    if shape.get("op").is_some_and(|op| op != "union") && !line.contains("slot=") {
        shape.as_object_mut().map(|m| m.remove("palette"));
    }
    let n = &numbers;
    let at = json!([n[0], n[1], n[2]]);
    match name.as_str() {
        "sphere" => {
            shape["center"] = at;
            shape["radius"] = json!(n[3]);
        }
        "ellipsoid" => {
            shape["center"] = at;
            shape["radii"] = if n.len() == 6 {
                json!([n[3], n[4], n[5]])
            } else if n.len() == 4 {
                json!(n[3])
            } else {
                return Err(tr_fmt!(
                    "Shapes: ellipsoid takes x y z r or x y z rx ry rz in `{0}`",
                    line
                ));
            };
        }
        "box" => {
            shape["center"] = at;
            shape["size"] = json!([n[3], n[4], n[5]]);
            if let Some(round) = n.get(6) {
                shape["round"] = json!(round);
            }
        }
        "capsule" => {
            shape["from"] = at;
            shape["to"] = json!([n[3], n[4], n[5]]);
            shape["radii"] = json!([n[6], *n.get(7).unwrap_or(&n[6])]);
        }
        _ => {
            shape["center"] = at;
            shape["radius"] = json!(n[3]);
            shape["thickness"] = json!(n[4]);
        }
    }
    Ok(shape)
}

/// The Fill polygon panel: MCP `fill_polygon`.
#[derive(Clone, PartialEq)]
pub struct PolygonPanel {
    /// One outline point per line: `u v` in the plane's axes.
    pub points: String,
    /// 0 xy, 1 xz, 2 yz.
    pub plane: usize,
    pub from: i32,
    pub to: i32,
    /// 0 replace, 1 empty, 2 paint.
    pub mode: usize,
}

pub const POLYGON_PLANES: [&str; 3] = ["xy", "xz", "yz"];

impl Default for PolygonPanel {
    fn default() -> Self {
        Self {
            // A gable roof's cross-section, 16 cells wide and 8 high.
            points: "0 0\n15 0\n8 7\n7 7".into(),
            plane: 1,
            from: 0,
            to: 11,
            mode: 0,
        }
    }
}

impl PolygonPanel {
    pub(crate) fn args(&self, active: u8) -> Result<Value, String> {
        let points: Vec<Value> = rows(&self.points, tr_mark!("Points"), 2..=2)?
            .into_iter()
            .map(|row| json!(row))
            .collect();
        Ok(json!({
            "plane": POLYGON_PLANES[self.plane.min(2)],
            "points": points,
            "from": self.from,
            "to": self.to,
            "palette": active,
            "mode": (["replace", "empty", "paint"][self.mode.min(2)]),
        }))
    }
}

#[derive(Clone, Default, PartialEq)]
pub struct OrganicPanels {
    pub deform: DeformPanel,
    pub loft: LoftPanel,
    pub blend: BlendPanel,
    pub polygon: PolygonPanel,
}

impl Session {
    /// The Deform panel's button: MCP `deform` over the selection's box, or
    /// the whole active object.
    pub fn deform_from_panel(&mut self) {
        let mut args = self.organic.deform.args();
        let picked = cell_bounds(self.picked.iter().copied());
        if let (4, Some((min, max))) = (self.organic.deform.op, picked) {
            // Scale works about the selection's centre on the whole object.
            let centre = [
                (min.0 + max.0) as f32 / 2.0,
                (min.1 + max.1) as f32 / 2.0,
                (min.2 + max.2) as f32 / 2.0,
            ];
            self.organic.deform.point = centre;
            args["point"] = json!(centre);
        } else if let Some((min, max)) = picked {
            for (key, value) in ["x0", "y0", "z0", "x1", "y1", "z1"]
                .into_iter()
                .zip([min.0, min.1, min.2, max.0, max.1, max.2])
            {
                args[key] = json!(value);
            }
        }
        self.status = match crate::remote::apply(self, "voxel.deform", &args) {
            Ok(reply) => {
                let mut text = tr_fmt!(
                    "Deformed {0} cells into {1}: {2} added, {3} removed.",
                    reply["cells"],
                    reply["result"],
                    reply["added"],
                    reply["removed"]
                );
                if let Some(thin) = reply.get("thin") {
                    text.push_str(&tr_fmt!(
                        " {0} cells in {1} parts are thinner than {2} cells{3}.",
                        thin["cells"],
                        thin["count"],
                        thin["minFeature"],
                        match thin["parts"].get(0) {
                            Some(p) => tr_fmt!(
                                "; the largest, {0} cells, spans {1} to {2}",
                                p["cells"],
                                p["min"],
                                p["max"]
                            ),
                            None => String::new(),
                        }
                    ));
                }
                text
            }
            Err(err) => err,
        };
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
    }

    /// The Loft panel's button: MCP `loft` along the panel's points.
    pub fn loft_from_panel(&mut self) {
        let args = match self.organic.loft.args(self.active_slot) {
            Ok(args) => args,
            Err(err) => {
                self.status = err;
                return;
            }
        };
        self.status = match crate::remote::apply(self, "voxel.loft", &args) {
            Ok(reply) => tr_fmt!(
                "Lofted {0} cells along {1} cells of path.",
                reply["cells"],
                reply["length"]
            ),
            Err(err) => err,
        };
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
    }

    /// The Fill polygon panel's button: MCP `fill_polygon` of its outline
    /// in the active slot.
    pub fn polygon_from_panel(&mut self) {
        let args = match self.organic.polygon.args(self.active_slot) {
            Ok(args) => args,
            Err(err) => {
                self.status = err;
                return;
            }
        };
        self.status = match crate::remote::apply(self, "voxel.polygon", &args) {
            Ok(reply) => tr_fmt!("Filled the outline: {0} cells changed.", reply["changed"]),
            Err(err) => err,
        };
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
    }

    /// The Fill polygon panel's outline from the selection: the convex hull
    /// of the selected cells in the panel's plane, and their depth range.
    pub fn polygon_outline_from_selection(&mut self) {
        if self.picked.is_empty() {
            self.status = tr_mark!("Select the outline's corner cells first.").into();
            return;
        }
        let panel = &mut self.organic.polygon;
        let [u, v, d] = crate::tools::PolygonPlane::from_key(POLYGON_PLANES[panel.plane.min(2)])
            .expect("a panel plane")
            .axes();
        let at = |cell: Cell, axis: usize| [cell.0, cell.1, cell.2][axis];
        let flat: Vec<(i32, i32)> = self.picked.iter().map(|c| (at(*c, u), at(*c, v))).collect();
        let hull = crate::tools::convex_hull(&flat);
        if hull.len() < 3 {
            self.status = tr_mark!(
                "The selection lies on a line in this plane; pick another plane or more cells."
            )
            .into();
            return;
        }
        panel.points = hull
            .iter()
            .map(|(a, b)| format!("{a} {b}"))
            .collect::<Vec<_>>()
            .join("\n");
        panel.from = self.picked.iter().map(|c| at(*c, d)).min().unwrap_or(0);
        panel.to = self.picked.iter().map(|c| at(*c, d)).max().unwrap_or(0);
        self.status = tr_fmt!("Outline of {0} points from the selection.", hull.len());
    }

    /// The Blend shapes panel's button: MCP `blend_shapes` of its shapes.
    pub fn blend_from_panel(&mut self) {
        let args = match self.organic.blend.args(self.active_slot) {
            Ok(args) => args,
            Err(err) => {
                self.status = err;
                return;
            }
        };
        self.status = match crate::remote::apply(self, "voxel.blend_shapes", &args) {
            Ok(reply) => tr_fmt!(
                "Blended {0} shapes into {1} cells ({2} changed).",
                reply["shapes"],
                reply["cells"],
                reply["changed"]
            ),
            Err(err) => err,
        };
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
    }

    /// Add an ellipsoid filling the selection's box as the next Blend shape,
    /// in the active slot.
    pub fn blend_shape_at_selection(&mut self) {
        let Some((min, max)) = cell_bounds(self.picked.iter().copied()) else {
            self.status = tr_mark!("Select cells to add an ellipsoid over their box.").into();
            return;
        };
        let mid = |a: i32, b: i32| f64::from(a + b) / 2.0;
        let half = |a: i32, b: i32| f64::from(b - a + 1) / 2.0;
        let line = format!(
            "ellipsoid {} {} {} {} {} {} slot={}",
            mid(min.0, max.0),
            mid(min.1, max.1),
            mid(min.2, max.2),
            half(min.0, max.0),
            half(min.1, max.1),
            half(min.2, max.2),
            self.active_slot.max(1)
        );
        let panel = &mut self.organic.blend;
        if !panel.shapes.is_empty() && !panel.shapes.ends_with('\n') {
            panel.shapes.push('\n');
        }
        panel.shapes.push_str(&line);
    }

    /// Add the selection's centre as the next Loft point, with the panel's
    /// radii.
    pub fn loft_point_at_selection(&mut self) {
        let Some((min, max)) = cell_bounds(self.picked.iter().copied()) else {
            self.status = tr_mark!("Select cells to add their centre as a point.").into();
            return;
        };
        let mid = |a: i32, b: i32| f64::from(a + b) / 2.0;
        let panel = &mut self.organic.loft;
        let line = format!(
            "{} {} {} {} {}",
            mid(min.0, max.0),
            mid(min.1, max.1),
            mid(min.2, max.2),
            panel.rx,
            panel.ry
        );
        if !panel.points.is_empty() && !panel.points.ends_with('\n') {
            panel.points.push('\n');
        }
        panel.points.push_str(&line);
    }

    /// One frame of a Sculpt drag along the ray `origin`, `dir` in the active
    /// object's cells. The first frame presses on the surface; later frames
    /// add a dab where the drag has moved half a radius, or for a grab move
    /// the pressed point in the view plane. Each frame redraws the whole
    /// stroke over the cells from before it, as one MCP `brush` call would.
    pub(super) fn sculpt_drag(&mut self, origin: Vec3, dir: Vec3) {
        let centre = |cell: Cell| [f64::from(cell.0), f64::from(cell.1), f64::from(cell.2)];
        let grab = self.sculpt.op == BrushOp::Grab;
        let Some(mut stroke) = self.sculpt_stroke.take() else {
            let Some(hit) = raycast(&self.active().cells, origin, dir) else {
                return;
            };
            let anchor = Vec3::new(hit.cell.0 as f32, hit.cell.1 as f32, hit.cell.2 as f32)
                + Vec3::splat(0.5);
            self.sculpt_stroke = Some(SculptStroke {
                base: self.active().cells.clone(),
                points: vec![centre(hit.cell)],
                anchor,
                view: dir.normalize_or_zero(),
            });
            if !grab {
                self.sculpt_redraw([0.0; 3]);
            }
            return;
        };
        let mut vector = [0.0; 3];
        if grab {
            let denom = dir.dot(stroke.view);
            if denom.abs() > 1e-6 {
                let t = (stroke.anchor - origin).dot(stroke.view) / denom;
                let moved = origin + dir * t - stroke.anchor;
                let reach = self.sculpt.radius / self.sculpt.strength.max(0.05);
                let moved = moved.clamp_length_max(reach);
                vector = [f64::from(moved.x), f64::from(moved.y), f64::from(moved.z)];
            }
        } else if let Some(hit) = raycast(&stroke.base, origin, dir) {
            let at = centre(hit.cell);
            let last = stroke.points.last().copied().unwrap_or(at);
            let gap = f64::from(self.sculpt.radius * 0.5).max(1.0);
            let d =
                ((at[0] - last[0]).powi(2) + (at[1] - last[1]).powi(2) + (at[2] - last[2]).powi(2))
                    .sqrt();
            if d < gap {
                self.sculpt_stroke = Some(stroke);
                return;
            }
            stroke.points.push(at);
        }
        self.sculpt_stroke = Some(stroke);
        self.sculpt_redraw(vector);
    }

    fn sculpt_redraw(&mut self, vector: [f64; 3]) {
        let Some(stroke) = self.sculpt_stroke.as_ref() else {
            return;
        };
        let args = match self.sculpt.args(&stroke.points, vector) {
            Ok(args) => args,
            Err(err) => {
                self.status = err;
                return;
            }
        };
        if self.sculpt.op == BrushOp::Grab && vector == [0.0; 3] {
            return;
        }
        let mut next = stroke.base.clone();
        match crate::remote::organic_writes(&stroke.base, &args, Organic::Brush) {
            Ok((writes, _)) => {
                for (x, y, z, slot) in writes {
                    if slot == 0 {
                        next.remove(&(x, y, z));
                    } else {
                        next.insert((x, y, z), slot as u8);
                    }
                }
            }
            Err(err) => {
                self.status = err;
                return;
            }
        }
        if next != self.active().cells {
            self.active_mut().cells = next;
            self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        }
    }

    /// The end of a Sculpt drag.
    pub(super) fn finish_sculpt(&mut self) {
        self.sculpt_stroke = None;
    }
}
