//! The stone panels: the fields of MCP `joints`, `column_relief`, `weather`,
//! `bark`, `planks`, `cavity_tint`, `radial_relief`, `moss`, `algae`, `vines`, `sweep`, and `trim_outline`. Each panel's button builds
//! the tool's MCP arguments over the selection's box (or the active object's
//! box) and runs the MCP handler, so the editor and MCP share one path.

use serde_json::{json, Value};

use super::geom::cell_bounds;
use super::{parse_slots, Session};
use crate::i18n::Name;
use crate::tools::JointPattern;

/// The Joints panel.
#[derive(Clone, PartialEq)]
pub struct JointsPanel {
    pub pattern: JointPattern,
    pub spacing: [f32; 2],
    pub course: [i32; 2],
    pub width: i32,
    pub depth: i32,
    /// 0 keeps the gap bottom's colour.
    pub dirt: i32,
    /// Palette indices separated by commas or spaces; empty cuts every slot.
    pub only: String,
    pub density: f32,
    pub seed: i32,
}

impl Default for JointsPanel {
    fn default() -> Self {
        Self {
            pattern: JointPattern::Columns,
            spacing: [4.0, 9.0],
            course: [10, 24],
            width: 1,
            depth: 2,
            dirt: 0,
            only: String::new(),
            density: 0.6,
            seed: 0,
        }
    }
}

impl JointsPanel {
    /// Spacing and course defaults for a newly picked pattern.
    pub fn set_pattern(&mut self, pattern: JointPattern) {
        let (spacing, course) = pattern.defaults();
        self.pattern = pattern;
        self.spacing = [spacing.0 as f32, spacing.1 as f32];
        if pattern != JointPattern::Cracks {
            self.course = [course.0, course.1];
        }
    }

    fn args(&self) -> Result<Value, String> {
        let mut args = json!({
            "pattern": self.pattern.name(),
            "spacing": [self.spacing[0], self.spacing[1].max(self.spacing[0])],
            "width": self.width,
            "depth": self.depth,
            "only": slots(tr_mark!("Only"), &self.only)?,
            "density": self.density,
            "seed": self.seed.max(0),
        });
        if self.pattern != JointPattern::Cracks {
            args["course"] = json!([self.course[0], self.course[1].max(self.course[0])]);
        }
        if self.dirt > 0 {
            args["dirt"] = json!(self.dirt);
        }
        Ok(args)
    }
}

/// The Relief panel: MCP `column_relief`.
#[derive(Clone, PartialEq)]
pub struct ReliefPanel {
    /// Index into [`RELIEF_FACINGS`].
    pub facing: usize,
    /// 0 is the active slot.
    pub palette: i32,
    pub width: [i32; 2],
    pub out: [i32; 2],
    /// Off: the highest solid cell of the box.
    pub crown_on: bool,
    pub crown: i32,
    pub top: [i32; 2],
    pub lower: bool,
    pub depth: i32,
    pub seed: i32,
}

/// The Relief panel's face directions.
pub const RELIEF_FACINGS: [(&str, &str); 4] =
    [("−Y", "-y"), ("+Y", "+y"), ("−X", "-x"), ("+X", "+x")];

impl Default for ReliefPanel {
    fn default() -> Self {
        Self {
            facing: 0,
            palette: 0,
            width: [6, 12],
            out: [1, 4],
            crown_on: false,
            crown: 24,
            top: [-8, 4],
            lower: crate::ops::default_bool("column_relief", "lower"),
            depth: crate::ops::default_i32("column_relief", "depth"),
            seed: crate::ops::default_i32("column_relief", "seed"),
        }
    }
}

impl ReliefPanel {
    fn args(&self, active: u8) -> Result<Value, String> {
        let palette = if self.palette > 0 {
            self.palette
        } else {
            i32::from(active.max(1))
        };
        let mut args = json!({
            "facing": RELIEF_FACINGS[self.facing.min(RELIEF_FACINGS.len() - 1)].1,
            "palette": palette,
            "width": [self.width[0], self.width[1].max(self.width[0])],
            "out": [self.out[0], self.out[1].max(self.out[0])],
            "top": [self.top[0], self.top[1].max(self.top[0])],
            "lower": self.lower,
            "depth": self.depth,
            "seed": self.seed.max(0),
        });
        if self.crown_on {
            args["crown"] = json!(self.crown);
        }
        Ok(args)
    }
}

/// The Weather panel.
#[derive(Clone, PartialEq)]
pub struct WeatherPanel {
    pub chip: f32,
    pub chip_size: i32,
    pub pits: f32,
    pub pit_depth: i32,
    /// 0 keeps the uncovered faces' colour.
    pub broken: i32,
    /// Noise slots separated by commas or spaces; empty adds no noise.
    pub noise: String,
    pub noise_density: f32,
    pub noise_scale: f32,
    pub only: String,
    pub seed: i32,
}

impl Default for WeatherPanel {
    fn default() -> Self {
        Self {
            chip: 0.15,
            chip_size: 2,
            pits: 0.02,
            pit_depth: 1,
            broken: 0,
            noise: String::new(),
            noise_density: 0.35,
            noise_scale: 3.0,
            only: String::new(),
            seed: 0,
        }
    }
}

impl WeatherPanel {
    fn args(&self) -> Result<Value, String> {
        let mut args = json!({
            "chip": self.chip,
            "chipSize": self.chip_size,
            "pits": self.pits,
            "pitDepth": self.pit_depth,
            "noise": slots(tr_mark!("Noise"), &self.noise)?,
            "noiseDensity": self.noise_density,
            "noiseScale": self.noise_scale,
            "only": slots(tr_mark!("Only"), &self.only)?,
            "seed": self.seed.max(0),
        });
        if self.broken > 0 {
            args["broken"] = json!(self.broken);
        }
        Ok(args)
    }
}

/// The Bark panel: MCP `bark`.
#[derive(Clone, PartialEq)]
pub struct BarkPanel {
    /// Index into [`BARK_ALONG`]: an axis, or the panel's points.
    pub along: usize,
    /// The points of the wood, one per line: `x y z`, and the tube's radius
    /// or the sweep's twist and scale, which are ignored.
    pub points: String,
    pub smooth: bool,
    /// Plate slots; empty is the active slot.
    pub palettes: String,
    /// 0 keeps the fissure bottom's colour.
    pub dirt: i32,
    pub width: [f32; 2],
    pub length: [f32; 2],
    pub depth: [i32; 2],
    pub cracks: f32,
    pub only: String,
    pub seed: i32,
}

/// The Bark panel's grain directions; the last follows the panel's points.
pub const BARK_ALONG: [&str; 4] = ["X", "Y", "Z", tr_mark!("Points")];

impl Default for BarkPanel {
    fn default() -> Self {
        Self {
            along: 0,
            points: "0 0 0\n32 0 0".into(),
            smooth: true,
            palettes: String::new(),
            dirt: 0,
            width: [3.0, 6.0],
            length: [8.0, 20.0],
            depth: [1, 2],
            cracks: crate::ops::default_f32("bark", "cracks"),
            only: String::new(),
            seed: crate::ops::default_i32("bark", "seed"),
        }
    }
}

impl BarkPanel {
    fn args(&self, active: u8) -> Result<Value, String> {
        let mut palettes =
            parse_slots(&self.palettes).map_err(|err| tr_fmt!("Palettes: {0}", err))?;
        if palettes.is_empty() {
            palettes.push(active.max(1));
        }
        let mut args = json!({
            "palettes": palettes,
            "width": [self.width[0], self.width[1].max(self.width[0])],
            "length": [self.length[0], self.length[1].max(self.length[0])],
            "depth": [self.depth[0], self.depth[1].max(self.depth[0])],
            "cracks": self.cracks,
            "only": slots(tr_mark!("Only"), &self.only)?,
            "seed": self.seed.max(0),
        });
        match self.along {
            0 => args["axis"] = json!("x"),
            1 => args["axis"] = json!("y"),
            2 => args["axis"] = json!("z"),
            _ => {
                args["points"] = json!(rows(&self.points, tr_mark!("Points"), 3..=5)?);
                args["curve"] = json!(if self.smooth { "smooth" } else { "polyline" });
            }
        }
        if self.dirt > 0 {
            args["dirt"] = json!(self.dirt);
        }
        Ok(args)
    }
}

/// The Planks panel: MCP `planks`.
#[derive(Clone, PartialEq)]
pub struct PlanksPanel {
    /// 0 along X, 1 along Y.
    pub axis: usize,
    /// Off: the top of the selection's or the object's box.
    pub height_on: bool,
    pub height: i32,
    /// Board tones, at least two.
    pub palettes: String,
    /// 0 leaves the cell under a gap as it is.
    pub dirt: i32,
    /// 0 lays no nails or knots.
    pub dark: i32,
    pub width: [i32; 2],
    pub length: [i32; 2],
    pub gap: [i32; 2],
    pub thickness: i32,
    pub ragged: f32,
    pub nails: f32,
    pub knots: f32,
    pub only: String,
    pub seed: i32,
}

impl Default for PlanksPanel {
    fn default() -> Self {
        Self {
            axis: 0,
            height_on: false,
            height: 0,
            palettes: String::new(),
            dirt: 0,
            dark: 0,
            width: [3, 6],
            length: [8, 20],
            gap: [1, 1],
            thickness: crate::ops::default_i32("planks", "thickness"),
            ragged: crate::ops::default_f32("planks", "ragged"),
            nails: 0.25,
            knots: 0.15,
            only: String::new(),
            seed: crate::ops::default_i32("planks", "seed"),
        }
    }
}

impl PlanksPanel {
    fn args(&self) -> Result<Value, String> {
        let mut args = json!({
            "axis": if self.axis == 0 { "x" } else { "y" },
            "palettes": slots(tr_mark!("Palettes"), &self.palettes)?,
            "width": [self.width[0], self.width[1].max(self.width[0])],
            "length": [self.length[0], self.length[1].max(self.length[0])],
            "gap": [self.gap[0], self.gap[1].max(self.gap[0])],
            "thickness": self.thickness,
            "ragged": self.ragged,
            "only": slots(tr_mark!("Only"), &self.only)?,
            "seed": self.seed.max(0),
        });
        if self.dirt > 0 {
            args["dirt"] = json!(self.dirt);
        }
        if self.dark > 0 {
            args["dark"] = json!(self.dark);
            args["nails"] = json!(self.nails);
            args["knots"] = json!(self.knots);
        }
        Ok(args)
    }
}

/// The Cavity panel: MCP `cavity_tint`.
#[derive(Clone, PartialEq)]
pub struct CavityPanel {
    pub radius: i32,
    pub dark: f32,
    pub lighten: bool,
    pub light: f32,
    /// `slot darker [lighter]` separated by semicolons or new lines; empty
    /// makes shades.
    pub pairs: String,
    pub darken: f32,
    pub brighten: f32,
    pub only: String,
}

impl Default for CavityPanel {
    fn default() -> Self {
        Self {
            radius: crate::ops::default_i32("cavity_tint", "radius"),
            dark: crate::ops::default_f32("cavity_tint", "dark"),
            lighten: crate::ops::default_bool("cavity_tint", "lighten"),
            light: crate::ops::default_f32("cavity_tint", "light"),
            pairs: String::new(),
            darken: crate::ops::default_f32("cavity_tint", "darken"),
            brighten: crate::ops::default_f32("cavity_tint", "brighten"),
            only: String::new(),
        }
    }
}

impl CavityPanel {
    fn args(&self) -> Result<Value, String> {
        let mut args = json!({
            "radius": self.radius,
            "dark": self.dark,
            "lighten": self.lighten,
            "light": self.light,
            "darken": self.darken,
            "brighten": self.brighten,
            "only": slots(tr_mark!("Only"), &self.only)?,
        });
        let pairs = rows(&self.pairs, tr_mark!("Pairs"), 2..=3)?;
        if !pairs.is_empty() {
            args["pairs"] = json!(pairs
                .iter()
                .map(|row| row.iter().map(|v| v.round() as i64).collect::<Vec<_>>())
                .collect::<Vec<_>>());
        }
        Ok(args)
    }
}

/// The Radial relief panel: MCP `radial_relief`.
#[derive(Clone, PartialEq)]
pub struct RadialPanel {
    /// 0 flutes, 1 gores.
    pub kind: usize,
    pub count: i32,
    /// 0 x, 1 y, 2 z.
    pub axis: usize,
    /// Off: the middle of the solid.
    pub center_on: bool,
    pub center: [f32; 2],
    pub phase: f32,
    /// Off: 0.6 of the pitch.
    pub width_on: bool,
    pub width: f32,
    /// Off: the solid's extent along the axis.
    pub range_on: bool,
    pub range: [i32; 2],
    /// Index into [`RADIAL_ENDS`].
    pub ends: usize,
    /// Off: the width for flutes, 6 for gores.
    pub fade_on: bool,
    pub fade: f32,
    /// Index into [`RADIAL_PROFILES`].
    pub profile: usize,
    pub depth: f32,
    pub shade_on: bool,
    /// 0 makes a darker shade of each cell's slot.
    pub shade: i32,
    pub light_on: bool,
    /// 0 makes a lighter shade of each cell's slot.
    pub light: i32,
    /// 0 leaves the ribs alone.
    pub ribs: i32,
    pub rib_width: f32,
    pub rib_height: i32,
    pub only: String,
    pub jitter: f32,
    pub seed: i32,
}

/// The Radial relief panel's kinds, profiles, ends, and axes.
pub const RADIAL_KINDS: [&str; 2] = [tr_mark!("flutes"), tr_mark!("gores")];
pub const RADIAL_PROFILES: [&str; 3] = ["u", "v", tr_mark!("flat")];
pub const RADIAL_ENDS: [&str; 3] = [tr_mark!("round"), tr_mark!("taper"), tr_mark!("square")];
pub const RADIAL_AXES: [&str; 3] = ["x", "y", "z"];

impl Default for RadialPanel {
    fn default() -> Self {
        Self {
            kind: 0,
            count: 12,
            axis: 2,
            center_on: false,
            center: [0.0, 0.0],
            phase: crate::ops::default_f32("radial_relief", "phase"),
            width_on: false,
            width: 2.0,
            range_on: false,
            range: [0, 32],
            ends: 0,
            fade_on: false,
            fade: 4.0,
            profile: 0,
            depth: crate::ops::default_f32("radial_relief", "depth"),
            shade_on: true,
            shade: 0,
            light_on: false,
            light: 0,
            ribs: 0,
            rib_width: crate::ops::default_f32("radial_relief", "ribWidth"),
            rib_height: crate::ops::default_i32("radial_relief", "ribHeight"),
            only: String::new(),
            jitter: crate::ops::default_f32("radial_relief", "jitter"),
            seed: crate::ops::default_i32("radial_relief", "seed"),
        }
    }
}

impl RadialPanel {
    fn args(&self) -> Result<Value, String> {
        let tone = |on: bool, slot: i32| match (on, slot) {
            (false, _) => json!(false),
            (true, 0) => json!(true),
            (true, slot) => json!(slot),
        };
        let mut args = json!({
            "kind": RADIAL_KINDS[self.kind.min(1)],
            "count": self.count,
            "axis": RADIAL_AXES[self.axis.min(2)],
            "phase": self.phase,
            "ends": RADIAL_ENDS[self.ends.min(2)],
            "profile": RADIAL_PROFILES[self.profile.min(2)],
            "depth": self.depth,
            "shade": tone(self.shade_on, self.shade),
            "light": tone(self.light_on, self.light),
            "ribWidth": self.rib_width,
            "ribHeight": self.rib_height,
            "only": slots(tr_mark!("Only"), &self.only)?,
            "jitter": self.jitter,
            "seed": self.seed,
        });
        if self.center_on {
            args["center"] = json!(self.center);
        }
        if self.width_on {
            args["width"] = json!(self.width);
        }
        if self.range_on {
            args["from"] = json!(self.range[0]);
            args["to"] = json!(self.range[1]);
        }
        if self.fade_on {
            args["fade"] = json!(self.fade);
        }
        if self.ribs > 0 {
            args["ribs"] = json!(self.ribs);
        }
        Ok(args)
    }
}

/// Which plant the Growth panel grows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Plant {
    Moss,
    Algae,
    Vines,
}

/// The Growth panel: MCP `moss`, `algae`, and `vines`.
#[derive(Clone, PartialEq)]
pub struct GrowthPanel {
    pub plant: Plant,
    /// Plant slots separated by commas or spaces; empty is the active slot.
    pub palettes: String,
    pub amount: f32,
    pub noise: f32,
    /// Top, side, bottom.
    pub faces: [bool; 3],
    /// Index into [`FACINGS`]; 0 is any direction.
    pub facing: usize,
    pub band_on: bool,
    pub band: [i32; 2],
    pub only: String,
    pub paint: bool,
    pub curtains: f32,
    pub length: [i32; 2],
    pub thickness: i32,
    /// Moss in separate cushions instead of caps and curtains.
    pub cushions: bool,
    pub size: [i32; 2],
    pub gap: i32,
    pub exposure: f32,
    pub drapes: f32,
    pub blooms: String,
    pub bloom_chance: f32,
    pub seed: i32,
}

/// The Growth panel's facing choices.
pub const FACINGS: [(&str, Option<[i32; 3]>); 7] = [
    (tr_mark!("Any"), None),
    ("−Y", Some([0, -1, 0])),
    ("+Y", Some([0, 1, 0])),
    ("−X", Some([-1, 0, 0])),
    ("+X", Some([1, 0, 0])),
    ("+Z", Some([0, 0, 1])),
    ("−Z", Some([0, 0, -1])),
];

impl Default for GrowthPanel {
    fn default() -> Self {
        let mut panel = Self {
            plant: Plant::Moss,
            palettes: String::new(),
            amount: 0.5,
            noise: 0.5,
            faces: [true, true, false],
            facing: 0,
            band_on: false,
            band: [0, 4],
            only: String::new(),
            paint: false,
            curtains: 0.3,
            length: [2, 8],
            thickness: 1,
            cushions: false,
            size: [2, 5],
            gap: 2,
            exposure: 0.35,
            drapes: 0.25,
            blooms: String::new(),
            bloom_chance: 0.06,
            seed: 0,
        };
        panel.set_plant(Plant::Moss);
        panel
    }
}

impl GrowthPanel {
    /// The defaults of a newly picked plant.
    pub fn set_plant(&mut self, plant: Plant) {
        self.plant = plant;
        let (amount, faces, paint, length) = match plant {
            Plant::Moss => (0.5, [true, true, false], false, [2, 8]),
            Plant::Algae => (0.9, [true, true, false], true, self.length),
            Plant::Vines => (0.08, [false, true, false], false, [4, 16]),
        };
        self.amount = amount;
        self.faces = faces;
        self.paint = paint;
        self.length = length;
        self.band_on = plant == Plant::Algae;
    }

    /// Moss cushions on or off, with their defaults.
    pub fn set_cushions(&mut self, on: bool) {
        self.cushions = on;
        self.amount = if on { 0.45 } else { 0.5 };
        self.length = if on { [2, 6] } else { [2, 8] };
        self.thickness = if on { 2 } else { 1 };
    }

    fn method(&self) -> &'static str {
        match self.plant {
            Plant::Moss => "voxel.moss",
            Plant::Algae => "voxel.algae",
            Plant::Vines => "voxel.vines",
        }
    }

    fn args(&self, active: u8) -> Result<Value, String> {
        let mut palettes =
            parse_slots(&self.palettes).map_err(|err| tr_fmt!("Palettes: {0}", err))?;
        if palettes.is_empty() {
            palettes.push(active.max(1));
        }
        let faces: Vec<&str> = ["top", "side", "bottom"]
            .into_iter()
            .zip(self.faces)
            .filter(|(_, on)| *on)
            .map(|(name, _)| name)
            .collect();
        let mut args = json!({
            "palettes": palettes,
            "amount": self.amount,
            "noise": self.noise,
            "faces": faces,
            "only": slots(tr_mark!("Only"), &self.only)?,
            "seed": self.seed.max(0),
        });
        if let Some(facing) = FACINGS[self.facing.min(FACINGS.len() - 1)].1 {
            args["facing"] = json!(facing);
        }
        if self.band_on {
            args["band"] = json!([self.band[0], self.band[1].max(self.band[0])]);
        }
        let length = json!([self.length[0], self.length[1].max(self.length[0])]);
        match self.plant {
            Plant::Moss if self.cushions => {
                args["style"] = json!("cushions");
                args["layer"] = json!(if self.paint { "paint" } else { "grow" });
                args["size"] = json!([self.size[0], self.size[1].max(self.size[0])]);
                args["gap"] = json!(self.gap);
                args["exposure"] = json!(self.exposure);
                args["drapes"] = json!(self.drapes);
                args["length"] = length;
                args["thickness"] = json!(self.thickness);
            }
            Plant::Moss => {
                args["layer"] = json!(if self.paint { "paint" } else { "grow" });
                args["curtains"] = json!(self.curtains);
                args["length"] = length;
                args["thickness"] = json!(self.thickness);
            }
            Plant::Algae => {
                args["layer"] = json!(if self.paint { "paint" } else { "grow" });
            }
            Plant::Vines => {
                args["length"] = length;
                args["blooms"] = slots(tr_mark!("Blooms"), &self.blooms)?;
                args["bloomChance"] = json!(self.bloom_chance);
            }
        }
        Ok(args)
    }
}

/// The Sweep panel.
#[derive(Clone, PartialEq)]
pub struct SweepPanel {
    /// One point per line: `x y z`, optionally `twist` and `scale`.
    pub points: String,
    /// A polygon instead of the rounded rectangle.
    pub polygon: bool,
    /// `u v` pairs separated by semicolons or new lines.
    pub profile: String,
    pub width: f32,
    pub height: f32,
    pub radius: f32,
    pub smooth: bool,
    /// Remove the solid cells the sweep covers: MCP `palette` 0.
    pub erase: bool,
    /// Palette indices; empty is the active slot.
    pub palettes: String,
    /// 0 bands, 1 rings, 2 random.
    pub pattern: usize,
    pub period: f32,
    /// 0 replace, 1 empty, 2 paint.
    pub mode: usize,
    pub seed: i32,
}

impl Default for SweepPanel {
    fn default() -> Self {
        Self {
            points: "0 0 0\n16 8 0\n32 4 0".into(),
            polygon: false,
            profile: "-3 0; 3 0; 2 10; -2 10".into(),
            width: 6.0,
            height: 12.0,
            radius: 1.5,
            smooth: true,
            erase: false,
            palettes: String::new(),
            pattern: 0,
            period: 2.0,
            mode: 0,
            seed: 0,
        }
    }
}

/// Numbers in `text` split by spaces, commas, semicolons, or new lines into
/// rows of 2 to 5.
pub(super) fn rows(
    text: &str,
    what: &str,
    sizes: std::ops::RangeInclusive<usize>,
) -> Result<Vec<Vec<f64>>, String> {
    text.split([';', '\n'])
        .map(str::trim)
        .filter(|row| !row.is_empty())
        .map(|row| {
            let numbers = row
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter(|part| !part.is_empty())
                .map(|part| {
                    part.parse::<f64>()
                        .map_err(|_| tr_fmt!("{0}: `{1}` is not a number", Name(what), part))
                })
                .collect::<Result<Vec<_>, _>>()?;
            if sizes.contains(&numbers.len()) {
                Ok(numbers)
            } else {
                Err(tr_fmt!(
                    "{0}: `{1}` needs {2} to {3} numbers",
                    Name(what),
                    row,
                    sizes.start(),
                    sizes.end()
                ))
            }
        })
        .collect()
}

impl SweepPanel {
    fn args(&self, active: u8) -> Result<Value, String> {
        let mut palettes =
            parse_slots(&self.palettes).map_err(|err| tr_fmt!("Palettes: {0}", err))?;
        if palettes.is_empty() {
            palettes.push(active.max(1));
        }
        let pattern = ["bands", "rings", "random"][self.pattern.min(2)];
        let mode = ["replace", "empty", "paint"][self.mode.min(2)];
        let mut args = json!({
            "points": rows(&self.points, tr_mark!("Points"), 3..=5)?,
            "curve": if self.smooth { "smooth" } else { "polyline" },
            "palettes": palettes,
            "pattern": pattern,
            "period": self.period,
            "mode": mode,
            "seed": self.seed.max(0),
        });
        if self.erase {
            let map = args.as_object_mut().expect("the arguments are an object");
            for key in ["palettes", "pattern", "period", "mode", "seed"] {
                map.remove(key);
            }
            args["palette"] = json!(0);
        }
        if self.polygon {
            args["profile"] = json!(rows(&self.profile, tr_mark!("Profile"), 2..=2)?);
        } else {
            args["width"] = json!(self.width);
            args["height"] = json!(self.height);
            args["radius"] = json!(self.radius.min(self.width.min(self.height) / 2.0));
        }
        Ok(args)
    }
}

/// The Trim panel: MCP `trim_outline`.
#[derive(Clone, PartialEq)]
pub struct TrimPanel {
    /// One `x y` point per line, or separated by semicolons.
    pub outline: String,
    pub smooth: bool,
    /// One `z inset` pair per line, or separated by semicolons; one number is
    /// the same inset at every height.
    pub inset: String,
    /// Palette indices; empty cuts every slot.
    pub only: String,
    /// Lay a new skin along the surface.
    pub skin: bool,
    /// The skin's slot; 0 is the active slot.
    pub slot: i32,
    pub thickness: f32,
}

impl Default for TrimPanel {
    fn default() -> Self {
        Self {
            outline: "0 0\n40 0\n40 16\n0 16".into(),
            smooth: false,
            inset: "0 6\n12 0".into(),
            only: String::new(),
            skin: false,
            slot: 0,
            thickness: 1.0,
        }
    }
}

impl TrimPanel {
    fn args(&self, active: u8) -> Result<Value, String> {
        let inset = rows(&self.inset, tr_mark!("Inset"), 1..=2)?;
        let inset = match inset.as_slice() {
            [one] if one.len() == 1 => json!(one[0]),
            _ if inset.iter().any(|row| row.len() != 2) => {
                return Err(tr_mark!("Inset: one number, or z inset pairs").into())
            }
            _ => json!(inset),
        };
        let mut args = json!({
            "outline": rows(&self.outline, tr_mark!("Outline"), 2..=2)?,
            "inset": inset,
            "curve": if self.smooth { "smooth" } else { "polyline" },
            "only": slots(tr_mark!("Only"), &self.only)?,
        });
        if self.skin {
            let slot = if self.slot > 0 {
                self.slot
            } else {
                i32::from(active.max(1))
            };
            args["skin"] = json!(slot);
            args["thickness"] = json!(self.thickness);
        }
        Ok(args)
    }
}

/// The Markers panel: a new marker's name, kind, and connector direction.
#[derive(Clone, PartialEq)]
pub struct MarkersPanel {
    pub name: String,
    /// 0 point, 1 box, 2 connector.
    pub kind: usize,
    /// Index into [`DIRECTIONS`].
    pub direction: usize,
    /// MCP `collision_from_voxels`: empty is the object's default.
    pub collision_prefix: String,
    pub collision_layer: i32,
    /// Z planes instead of the layer; empty uses the layer.
    pub collision_bands: String,
    pub collision_min_feature: i32,
    pub collision_hole_size: i32,
    pub collision_only: String,
    pub collision_exclude: String,
    /// 0 is no limit.
    pub collision_max_boxes: i32,
}

impl Default for MarkersPanel {
    fn default() -> Self {
        Self {
            name: "marker".into(),
            kind: 0,
            direction: 3,
            collision_prefix: String::new(),
            collision_layer: 1,
            collision_bands: String::new(),
            collision_min_feature: 1,
            collision_hole_size: 3,
            collision_only: String::new(),
            collision_exclude: String::new(),
            collision_max_boxes: 0,
        }
    }
}

impl MarkersPanel {
    /// The panel's fields as MCP `collision_from_voxels` arguments.
    fn collision_args(&self, object: usize) -> Result<Value, String> {
        let only = parse_slots(&self.collision_only).map_err(|err| tr_fmt!("Only: {0}", err))?;
        let exclude =
            parse_slots(&self.collision_exclude).map_err(|err| tr_fmt!("Leave out: {0}", err))?;
        let mut args = json!({
            "object": object,
            "minFeature": self.collision_min_feature,
            "holeSize": self.collision_hole_size,
            "only": only,
            "exclude": exclude,
        });
        let prefix = self.collision_prefix.trim();
        if !prefix.is_empty() {
            args["prefix"] = json!(prefix);
        }
        let bands = self
            .collision_bands
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|part| !part.is_empty())
            .map(|part| part.parse::<i32>())
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| tr_mark!("Z bands: give whole numbers, such as 0 3 8 12").to_owned())?;
        if bands.is_empty() {
            args["layer"] = json!(self.collision_layer);
        } else {
            args["zBands"] = json!(bands);
        }
        if self.collision_max_boxes > 0 {
            args["maxBoxes"] = json!(self.collision_max_boxes);
        }
        Ok(args)
    }
}

/// The Markers panel's connector directions.
pub const DIRECTIONS: [(&str, [i32; 3]); 6] = [
    ("+X", [1, 0, 0]),
    ("−X", [-1, 0, 0]),
    ("+Y", [0, 1, 0]),
    ("−Y", [0, -1, 0]),
    ("+Z", [0, 0, 1]),
    ("−Z", [0, 0, -1]),
];

#[derive(Clone, Default, PartialEq)]
pub struct StonePanels {
    /// The Protect section: MCP `exclude` boxes for Scatter, Relief,
    /// Joints, Weather, Bark, Planks, Cavity, Radial relief, Foliage, and Growth, `x0 y0 z0 x1 y1 z1`
    /// separated by semicolons or new lines.
    pub exclude: String,
    pub joints: JointsPanel,
    pub relief: ReliefPanel,
    pub weather: WeatherPanel,
    pub bark: BarkPanel,
    pub planks: PlanksPanel,
    pub cavity: CavityPanel,
    pub radial: RadialPanel,
    pub foliage: super::FoliagePanel,
    pub growth: GrowthPanel,
    pub sweep: SweepPanel,
    pub trim: TrimPanel,
    pub markers: MarkersPanel,
}

impl StonePanels {
    /// The Protect boxes as MCP `exclude`.
    pub(crate) fn exclude_arg(&self) -> Result<Value, String> {
        let boxes = rows(&self.exclude, tr_mark!("Protect"), 6..=6)?;
        if boxes.len() > crate::tools::MAX_EXCLUDE {
            return Err(tr_fmt!(
                "Protect: at most {0} boxes",
                crate::tools::MAX_EXCLUDE
            ));
        }
        Ok(json!(boxes
            .iter()
            .map(|row| row.iter().map(|v| v.round() as i64).collect::<Vec<_>>())
            .collect::<Vec<_>>()))
    }
}

fn slots(what: &str, text: &str) -> Result<Value, String> {
    parse_slots(text)
        .map(|list| json!(list))
        .map_err(|err| tr_fmt!("{0}: {1}", Name(what), err))
}

impl Session {
    /// The Joints panel's button.
    pub fn joints_from_panel(&mut self) {
        let args = self.stone.joints.args();
        self.stone_from_panel("voxel.joints", args, |reply| {
            tr_fmt!(
                "Cut {0} joint cells, {1} with dirt.",
                reply["removed"],
                reply["dirtied"]
            )
        });
    }

    /// The Relief panel's button.
    pub fn relief_from_panel(&mut self) {
        let panel = &self.stone.relief;
        // Room for a column to stand out of the face and rise above the crown.
        let pad = panel.out[1].max(panel.top[1]).max(1);
        let args = panel.args(self.active_slot);
        self.stone_from_panel_padded("voxel.column_relief", args, pad, |reply| {
            tr_fmt!(
                "Raised {0} columns at crown {1}: {2} cells added, {3} cut.",
                reply["columns"],
                reply["crown"],
                reply["added"],
                reply["removed"]
            )
        });
    }

    /// The Weather panel's button.
    pub fn weather_from_panel(&mut self) {
        let args = self.stone.weather.args();
        self.stone_from_panel("voxel.weather", args, |reply| {
            tr_fmt!(
                "{0} chips and {1} pits; {2} faces broken, {3} cells recoloured.",
                reply["chips"],
                reply["pits"],
                reply["broken"],
                reply["recoloured"]
            )
        });
    }

    /// The Bark panel's button.
    pub fn bark_from_panel(&mut self) {
        let args = self.stone.bark.args(self.active_slot);
        self.stone_from_panel("voxel.bark", args, |reply| {
            let text = tr_fmt!(
                "Bark: {0} plates, {1} cells cut, {2} with dirt, {3} cracks",
                reply["plates"],
                reply["removed"],
                reply["dirtied"],
                reply["cracks"]
            );
            match reply.get("warning").and_then(Value::as_str) {
                Some(warning) => format!("{text}. {warning}."),
                None => text + ".",
            }
        });
    }

    /// The Planks panel's button: MCP `planks` over the selection's rectangle,
    /// or the active object's, at the box's top unless Height is on.
    pub fn planks_from_panel(&mut self) {
        let args = self
            .stone
            .planks
            .args()
            .and_then(|args| Ok((args, self.stone.exclude_arg()?)));
        let mut args = match args {
            Ok((mut args, exclude)) => {
                args["exclude"] = exclude;
                args
            }
            Err(err) => {
                self.status = err;
                return;
            }
        };
        let region = if self.picked.is_empty() {
            cell_bounds(self.active().cells.keys().copied())
        } else {
            cell_bounds(self.picked.iter().copied())
        };
        let Some((min, max)) = region else {
            self.status = tr_mark!("Select a region or add voxels first.").into();
            return;
        };
        for (key, value) in ["x0", "y0", "x1", "y1"]
            .into_iter()
            .zip([min.0, min.1, max.0, max.1])
        {
            args[key] = json!(value);
        }
        let panel = &self.stone.planks;
        args["z"] = json!(if panel.height_on { panel.height } else { max.2 });
        self.status = match crate::remote::apply(self, "voxel.planks", &args) {
            Ok(reply) => tr_fmt!(
                "Planks: {0} boards in {1} rows, {2} end joints, {3} cells cut, {4} with dirt.",
                reply["boards"],
                reply["rows"],
                reply["joints"],
                reply["removed"],
                reply["dirtied"]
            ),
            Err(err) => err,
        };
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
    }

    /// The Bark panel's copy of the Sweep panel's points.
    pub fn bark_points_from_sweep(&mut self) {
        self.stone.bark.points = self.stone.sweep.points.clone();
        self.stone.bark.smooth = self.stone.sweep.smooth;
        self.stone.bark.along = BARK_ALONG.len() - 1;
    }

    /// The Cavity panel's button.
    pub fn cavity_from_panel(&mut self) {
        let args = self.stone.cavity.args();
        self.stone_from_panel("voxel.cavity_tint", args, |reply| {
            let made = reply["shades"].as_array().map_or(0, Vec::len);
            tr_fmt!(
                "Darkened {0} cells, lightened {1}; {2} new shades.",
                reply["darkened"],
                reply["lightened"],
                made
            )
        });
    }

    /// The Radial relief panel's button.
    pub fn radial_from_panel(&mut self) {
        let pad = self.stone.radial.rib_height + 1;
        let args = self.stone.radial.args();
        self.stone_from_panel_padded("voxel.radial_relief", args, pad, |reply| {
            let made = reply["shades"].as_array().map_or(0, Vec::len);
            let text = tr_fmt!(
                "{0} recesses: {1} cells cut, {2} toned, {3} rib cells added; {4} new shades",
                reply["recesses"],
                reply["removed"],
                reply["painted"],
                reply["added"],
                made
            );
            match reply.get("warning").and_then(Value::as_str) {
                Some(warning) => format!("{text}. {warning}."),
                None => text + ".",
            }
        });
    }

    /// The Growth panel's button.
    pub fn growth_from_panel(&mut self) {
        let panel = &self.stone.growth;
        let method = panel.method();
        let args = panel.args(self.active_slot);
        self.stone_from_panel(method, args, |reply| {
            let (added, painted) = (&reply["added"], &reply["painted"]);
            let text = if let Some(curtains) = reply.get("curtains") {
                tr_fmt!(
                    "Grew {0} cells, painted {1}; curtains: {2}.",
                    added,
                    painted,
                    curtains
                )
            } else if let Some(cushions) = reply.get("cushions") {
                tr_fmt!(
                    "Grew {0} cells, painted {1}; cushions: {2}, drapes: {3}.",
                    added,
                    painted,
                    cushions,
                    reply["drapes"]
                )
            } else if let Some(strands) = reply.get("strands") {
                tr_fmt!(
                    "Grew {0} cells, painted {1}; strands: {2}, blooms: {3}.",
                    added,
                    painted,
                    strands,
                    reply["blooms"]
                )
            } else {
                tr_fmt!("Grew {0} cells, painted {1}.", added, painted)
            };
            match reply.get("warning").and_then(Value::as_str) {
                Some(warning) => format!("{text} {warning}."),
                None => text,
            }
        });
    }

    /// The Sweep panel's button: MCP `sweep` along the panel's points.
    pub fn sweep_from_panel(&mut self) {
        let args = match self.stone.sweep.args(self.active_slot) {
            Ok(args) => args,
            Err(err) => {
                self.status = err;
                return;
            }
        };
        self.status = match crate::remote::apply(self, "voxel.sweep", &args) {
            Ok(reply) => match reply.get("removed") {
                Some(removed) => tr_fmt!(
                    "Erased {0} of the {1} cells along {2} cells of path.",
                    removed,
                    reply["cells"],
                    reply["length"]
                ),
                None => tr_fmt!(
                    "Swept {0} cells along {1} cells of path.",
                    reply["cells"],
                    reply["length"]
                ),
            },
            Err(err) => err,
        };
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
    }

    /// The Trim panel's button: MCP `trim_outline` inside the selection's box,
    /// or on the whole active object.
    pub fn trim_from_panel(&mut self) {
        let mut args = match self.stone.trim.args(self.active_slot) {
            Ok(args) => args,
            Err(err) => {
                self.status = err;
                return;
            }
        };
        if let Some((min, max)) = cell_bounds(self.picked.iter().copied()) {
            for (key, value) in ["x0", "y0", "z0", "x1", "y1", "z1"]
                .into_iter()
                .zip([min.0, min.1, min.2, max.0, max.1, max.2])
            {
                args[key] = json!(value);
            }
        }
        self.status = match crate::remote::apply(self, "voxel.trim_outline", &args) {
            Ok(reply) => {
                let text = tr_fmt!(
                    "Trimmed {0} cells; the skin painted {1} and added {2}.",
                    reply["removed"],
                    reply["painted"],
                    reply["added"]
                );
                match reply.get("warning").and_then(Value::as_str) {
                    Some(warning) => format!("{text} {warning}."),
                    None => text,
                }
            }
            Err(err) => err,
        };
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
    }

    /// Add the selection's centre as the next Trim outline point.
    pub fn trim_point_at_selection(&mut self) {
        let Some((min, max)) = cell_bounds(self.picked.iter().copied()) else {
            self.status = tr_mark!("Select cells to add their centre as a point.").into();
            return;
        };
        let mid = |a: i32, b: i32| f64::from(a + b) / 2.0;
        let line = format!("{} {}", mid(min.0, max.0), mid(min.1, max.1));
        let outline = &mut self.stone.trim.outline;
        if !outline.is_empty() && !outline.ends_with('\n') {
            outline.push('\n');
        }
        outline.push_str(&line);
    }

    /// Add the selection's box to the Protect boxes.
    pub fn protect_selection(&mut self) {
        let Some((min, max)) = cell_bounds(self.picked.iter().copied()) else {
            self.status = tr_mark!("Select the cells to keep clear, such as a ledge top.").into();
            return;
        };
        let line = format!(
            "{} {} {} {} {} {}",
            min.0, min.1, min.2, max.0, max.1, max.2
        );
        let exclude = &mut self.stone.exclude;
        if !exclude.is_empty() && !exclude.ends_with('\n') {
            exclude.push('\n');
        }
        exclude.push_str(&line);
    }

    /// Add the selection's centre as the next Sweep point.
    pub fn sweep_point_at_selection(&mut self) {
        let Some((min, max)) = cell_bounds(self.picked.iter().copied()) else {
            self.status = tr_mark!("Select cells to add their centre as a point.").into();
            return;
        };
        let mid = |a: i32, b: i32| f64::from(a + b) / 2.0;
        let line = format!(
            "{} {} {}",
            mid(min.0, max.0),
            mid(min.1, max.1),
            mid(min.2, max.2)
        );
        let points = &mut self.stone.sweep.points;
        if !points.is_empty() && !points.ends_with('\n') {
            points.push('\n');
        }
        points.push_str(&line);
    }

    /// The Markers panel's button: MCP `set_marker` on the active object at
    /// the selection: a point on the top centre of its box, the box itself,
    /// or a connector at its centre.
    pub fn marker_from_panel(&mut self) {
        let Some((min, max)) = cell_bounds(self.picked.iter().copied()) else {
            self.status = tr_mark!("Select cells to place the marker.").into();
            return;
        };
        let panel = &self.stone.markers;
        let centre = |a: i32, b: i32| f64::from(a + b + 1) / 2.0;
        let mut args = json!({"name": panel.name, "object": self.selected});
        match panel.kind {
            1 => {
                args["kind"] = json!("box");
                for (key, value) in ["x0", "y0", "z0", "x1", "y1", "z1"]
                    .into_iter()
                    .zip([min.0, min.1, min.2, max.0, max.1, max.2])
                {
                    args[key] = json!(value);
                }
            }
            2 => {
                args["kind"] = json!("connector");
                args["point"] = json!([
                    centre(min.0, max.0),
                    centre(min.1, max.1),
                    centre(min.2, max.2)
                ]);
                args["direction"] = json!(DIRECTIONS[panel.direction.min(5)].1);
            }
            _ => {
                args["kind"] = json!("point");
                args["point"] = json!([centre(min.0, max.0), centre(min.1, max.1), max.2 + 1]);
            }
        }
        self.status = match crate::remote::apply(self, "marker.set", &args) {
            Ok(reply) => tr_fmt!("Marker {0} set.", reply["marker"]["name"]),
            Err(err) => err,
        };
    }

    /// The Markers panel's Build collision button: MCP
    /// `collision_from_voxels` on the active object.
    pub fn collision_from_panel(&mut self) {
        let args = self.stone.markers.collision_args(self.selected);
        self.status =
            match args.and_then(|args| crate::remote::apply(self, "marker.collision", &args)) {
                Ok(reply) => {
                    let mut status = tr_fmt!(
                        "Collision: {0} boxes, {1}% of the solid covered, {2} empty cells filled.",
                        reply["boxes"],
                        reply["coveredPercent"],
                        reply["emptyFilledCells"]
                    );
                    if let Some(warning) = reply["warning"].as_str() {
                        status = format!("{status} {warning}");
                    }
                    status
                }
                Err(err) => err,
            };
    }

    /// The Markers panel's remove button for one marker.
    pub fn remove_marker_from_panel(&mut self, name: &str) {
        if let Err(err) = crate::remote::apply(self, "marker.remove", &json!({"name": name})) {
            self.status = err;
        }
    }

    /// Run a stone tool's MCP handler over the selection's box, or over the
    /// active object's box grown by `grow` cells, and report in the status.
    fn stone_from_panel(
        &mut self,
        method: &str,
        args: Result<Value, String>,
        report: impl FnOnce(&Value) -> String,
    ) {
        self.stone_from_panel_padded(method, args, 1, report);
    }

    /// [`Session::stone_from_panel`] with the object's box grown by `pad`
    /// cells when nothing is selected.
    fn stone_from_panel_padded(
        &mut self,
        method: &str,
        args: Result<Value, String>,
        pad: i32,
        report: impl FnOnce(&Value) -> String,
    ) {
        let mut args = match args.and_then(|args| Ok((args, self.stone.exclude_arg()?))) {
            Ok((mut args, exclude)) => {
                args["exclude"] = exclude;
                args
            }
            Err(err) => {
                self.status = err;
                return;
            }
        };
        let region = if self.picked.is_empty() {
            cell_bounds(self.active().cells.keys().copied()).map(|(min, max)| {
                (
                    crate::tools::add(min, (-pad, -pad, -pad)),
                    crate::tools::add(max, (pad, pad, pad)),
                )
            })
        } else {
            cell_bounds(self.picked.iter().copied())
        };
        let Some((min, max)) = region else {
            self.status = tr_mark!("Select a region or add voxels first.").into();
            return;
        };
        for (key, value) in ["x0", "y0", "z0", "x1", "y1", "z1"]
            .into_iter()
            .zip([min.0, min.1, min.2, max.0, max.1, max.2])
        {
            args[key] = json!(value);
        }
        self.status = match crate::remote::apply(self, method, &args) {
            Ok(reply) => report(&reply),
            Err(err) => err,
        };
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
    }
}
