//! The stone and surface tools: MCP `joints`, `column_relief`, `weather`,
//! `moss`, `algae`, `vines`, `sweep`, `trim_outline`, `bark`, `planks`, `foliage`, and
//! `cavity_tint`, and `radial_relief`, their
//! arguments, and their replies.
//!
//! Each tool turns its MCP arguments into writes against a cell map and a
//! reply. The MCP handler writes them to the active object as one undo step;
//! a Rhai script runs the same function on the object it builds, and the
//! editor's panels build the same arguments.

use std::collections::HashMap;

use serde_json::{json, Map, Value};

use super::{
    add_mode, box_corners, exclude_boxes, opt_f64, opt_str, range_pair, req_i32, slot_list,
    FillMode,
};
use crate::state::{Cell, Session};

/// A stone tool, by its `voxel.*` method.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stone {
    Joints,
    Relief,
    Weather,
    Moss,
    Algae,
    Vines,
    Sweep,
    Trim,
    Bark,
    Planks,
    Foliage,
}

pub(crate) type Writes = Vec<(i32, i32, i32, i32)>;

/// MCP handler: the tool's writes on the active object, one undo step.
pub(super) fn apply_stone(
    session: &mut Session,
    params: &Value,
    tool: Stone,
) -> Result<Value, String> {
    let (writes, mut reply) = stone_writes(&session.active().cells, params, tool)?;
    let changed = session.write_cells(&writes)?;
    reply.insert("changed".into(), json!(changed));
    reply.insert("voxels".into(), json!(session.voxel_count()));
    Ok(Value::Object(reply))
}

/// The writes of a stone tool against `cells` and the counts of its reply.
pub(crate) fn stone_writes(
    cells: &HashMap<Cell, u8>,
    params: &Value,
    tool: Stone,
) -> Result<(Writes, Map<String, Value>), String> {
    let mut reply = Map::new();
    let writes = match tool {
        Stone::Joints => {
            let done = crate::tools::joints(cells, &joints_spec(params)?)?;
            reply.insert("removed".into(), json!(done.removed));
            reply.insert("dirtied".into(), json!(done.dirtied));
            done.writes
        }
        Stone::Relief => {
            let done = crate::tools::column_relief(cells, &relief_spec(params)?)?;
            reply.insert("columns".into(), json!(done.columns));
            reply.insert("added".into(), json!(done.added));
            reply.insert("removed".into(), json!(done.removed));
            reply.insert("crown".into(), json!(done.crown));
            done.writes
        }
        Stone::Weather => {
            let done = crate::tools::weather(cells, &weather_spec(params)?)?;
            reply.insert("chips".into(), json!(done.chips));
            reply.insert("pits".into(), json!(done.pits));
            reply.insert("removed".into(), json!(done.removed));
            reply.insert("broken".into(), json!(done.broken));
            reply.insert("recoloured".into(), json!(done.recoloured));
            done.writes
        }
        Stone::Moss | Stone::Algae | Stone::Vines => {
            let done = crate::tools::grow(cells, &growth_spec(params, tool)?)?;
            reply.insert("added".into(), json!(done.added));
            reply.insert("painted".into(), json!(done.painted));
            match tool {
                Stone::Moss if is_cushions(params) => {
                    reply.insert("cushions".into(), json!(done.cushions));
                    reply.insert("drapes".into(), json!(done.strands))
                }
                Stone::Moss => reply.insert("curtains".into(), json!(done.strands)),
                Stone::Vines => {
                    reply.insert("blooms".into(), json!(done.blooms));
                    reply.insert("strands".into(), json!(done.strands))
                }
                _ => None,
            };
            if let Some(note) = done.note {
                reply.insert("warning".into(), json!(note));
            }
            done.writes
        }
        Stone::Bark => {
            let done = crate::tools::bark(cells, &bark_spec(params)?)?;
            reply.insert("plates".into(), json!(done.plates));
            reply.insert("removed".into(), json!(done.removed));
            reply.insert("dirtied".into(), json!(done.dirtied));
            reply.insert("painted".into(), json!(done.painted));
            reply.insert("cracks".into(), json!(done.cracks));
            if let Some(warning) = done.warning {
                reply.insert("warning".into(), json!(warning));
            }
            done.writes
        }
        Stone::Planks => {
            let done = crate::tools::planks(cells, &planks_spec(params)?)?;
            reply.insert("rows".into(), json!(done.rows));
            reply.insert("boards".into(), json!(done.boards));
            reply.insert("joints".into(), json!(done.joints));
            reply.insert("added".into(), json!(done.added));
            reply.insert("painted".into(), json!(done.painted));
            reply.insert("removed".into(), json!(done.removed));
            reply.insert("dirtied".into(), json!(done.dirtied));
            reply.insert("nails".into(), json!(done.nails));
            reply.insert("knots".into(), json!(done.knots));
            done.writes
        }
        Stone::Foliage => {
            let (writes, counts) = super::foliage::foliage_writes(cells, params)?;
            reply = counts;
            writes
        }
        Stone::Sweep => {
            let (writes, cells_in, length) = sweep_writes(cells, params)?;
            reply.insert("cells".into(), json!(cells_in));
            reply.insert("length".into(), json!((length * 100.0).round() / 100.0));
            if params.get("palette").and_then(super::as_i32) == Some(0) {
                reply.insert("removed".into(), json!(writes.len()));
            }
            writes
        }
        Stone::Trim => {
            let done = crate::tools::trim_outline(cells, &trim_spec(params)?)?;
            reply.insert("removed".into(), json!(done.removed));
            reply.insert("painted".into(), json!(done.painted));
            reply.insert("added".into(), json!(done.added));
            if let Some(note) = done.note {
                reply.insert("warning".into(), json!(note));
            }
            done.writes
        }
    };
    Ok((writes, reply))
}

fn region(params: &Value, tool: &str) -> Result<crate::tools::Region, String> {
    let (x0, y0, z0, x1, y1, z1) = box_corners(params)?;
    crate::tools::Region::new((x0, y0, z0), (x1, y1, z1), tool)
}

fn seed(params: &Value) -> Result<u64, String> {
    match params.get("seed") {
        None | Some(Value::Null) => Ok(0),
        Some(found) => found
            .as_u64()
            .ok_or_else(|| "seed must be a whole number of at least 0".into()),
    }
}

fn whole(params: &Value, key: &str, default: i64, lo: i64, hi: i64) -> Result<i64, String> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(found) => found
            .as_i64()
            .filter(|v| (lo..=hi).contains(v))
            .ok_or_else(|| format!("{key} must be a whole number {lo}..={hi}")),
    }
}

/// One palette index, or none.
fn one_slot(params: &Value, key: &str) -> Result<Option<u8>, String> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(found) => found
            .as_i64()
            .filter(|v| (1..=255).contains(v))
            .map(|v| Some(v as u8))
            .ok_or_else(|| format!("{key} must be a palette index 1..=255")),
    }
}

fn whole_pair(params: &Value, key: &str, default: (i32, i32)) -> Result<(i32, i32), String> {
    let (lo, hi) = range_pair(params, key, (f64::from(default.0), f64::from(default.1)))?;
    if lo.fract() != 0.0 || hi.fract() != 0.0 {
        return Err(format!("{key} must be whole numbers"));
    }
    Ok((lo as i32, hi as i32))
}

/// MCP `joints` arguments as a spec.
pub(crate) fn joints_spec(params: &Value) -> Result<crate::tools::JointSpec, String> {
    use crate::tools::JointPattern;
    let pattern = opt_str(params, "pattern")?
        .ok_or_else(|| format!("pattern is required: {}", JointPattern::NAMES))?;
    let pattern = JointPattern::parse(&pattern)
        .ok_or_else(|| format!("pattern must be {}, not `{pattern}`", JointPattern::NAMES))?;
    let (spacing, course) = pattern.defaults();
    Ok(crate::tools::JointSpec {
        region: region(params, "joint")?,
        pattern,
        spacing: range_pair(params, "spacing", spacing)?,
        course: whole_pair(params, "course", course)?,
        width: whole(params, "width", 1, 1, 3)? as i32,
        depth: whole(params, "depth", 2, 1, 16)? as u32,
        dirt: one_slot(params, "dirt")?,
        only: slot_list(params, "only")?,
        density: opt_f64(params, "density")?.unwrap_or(0.8),
        exclude: exclude_boxes(params)?,
        seed: seed(params)?,
    })
}

/// MCP `column_relief` arguments as a spec.
pub(crate) fn relief_spec(params: &Value) -> Result<crate::tools::ReliefSpec, String> {
    let bad =
        "facing must be +x, -x, +y, -y, or one of [1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0]";
    let facing = match params.get("facing") {
        None | Some(Value::Null) => return Err(format!("facing is required: {bad}")),
        Some(Value::String(name)) => match name.as_str() {
            "+x" | "x" => (0, 1),
            "-x" => (0, -1),
            "+y" | "y" => (1, 1),
            "-y" => (1, -1),
            _ => return Err(bad.into()),
        },
        Some(_) => {
            let v = super::opt_vec3(params, "facing").map_err(|_| bad.to_string())?;
            let v = v.expect("present");
            crate::tools::relief_facing(f64::from(v[0]), f64::from(v[1]), f64::from(v[2]))
                .ok_or(bad)?
        }
    };
    let palette = one_slot(params, "palette")?
        .ok_or("palette is required: the slot of the columns, usually the stone")?;
    let lower = match params.get("lower") {
        None | Some(Value::Null) => true,
        Some(found) => found.as_bool().ok_or("lower must be true or false")?,
    };
    let crown = match params.get("crown") {
        None | Some(Value::Null) => None,
        Some(found) => Some(
            super::as_i32(found).ok_or("crown must be a whole number: the height of the crown")?,
        ),
    };
    Ok(crate::tools::ReliefSpec {
        region: region(params, "column_relief")?,
        facing,
        width: whole_pair(params, "width", (6, 12))?,
        out: whole_pair(params, "out", (1, 4))?,
        crown,
        top: whole_pair(params, "top", (-8, 4))?,
        lower,
        depth: whole(params, "depth", 3, 1, 16)? as i32,
        palette,
        exclude: exclude_boxes(params)?,
        seed: seed(params)?,
    })
}

/// MCP `weather` arguments as a spec.
pub(crate) fn weather_spec(params: &Value) -> Result<crate::tools::WeatherSpec, String> {
    Ok(crate::tools::WeatherSpec {
        region: region(params, "weather")?,
        chip: opt_f64(params, "chip")?.unwrap_or(0.15),
        chip_size: whole(params, "chipSize", 2, 1, 8)? as u32,
        pits: opt_f64(params, "pits")?.unwrap_or(0.02),
        pit_depth: whole(params, "pitDepth", 1, 1, 4)? as u32,
        broken: one_slot(params, "broken")?,
        noise: slot_list(params, "noise")?,
        noise_density: opt_f64(params, "noiseDensity")?.unwrap_or(0.35),
        noise_scale: opt_f64(params, "noiseScale")?.unwrap_or(3.0),
        only: slot_list(params, "only")?,
        exclude: exclude_boxes(params)?,
        seed: seed(params)?,
    })
}

/// Whether MCP `moss` grows cushions (`style` `cushions`) rather than
/// caps and curtains (`caps`, the default).
fn is_cushions(params: &Value) -> bool {
    params.get("style").and_then(Value::as_str) == Some("cushions")
}

fn moss_style(params: &Value) -> Result<(), String> {
    match opt_str(params, "style")?.as_deref() {
        None | Some("caps") | Some("cushions") => Ok(()),
        Some(other) => Err(format!("style must be caps or cushions, not `{other}`")),
    }
}

/// Points along the wood: `[x, y, z]`, or the points of `fill_tube`
/// (`[x, y, z, radius]`) or `sweep` (`[x, y, z, twist, scale]`), whose
/// extra numbers are ignored, or `{x, y, z}`.
fn path_points(list: &[Value]) -> Result<Vec<[f64; 3]>, String> {
    list.iter()
        .enumerate()
        .map(|(index, point)| {
            let bad = || format!("point {index} must be [x, y, z, ...] or {{x, y, z}}");
            let mut at = [0.0; 3];
            for (axis, name) in ["x", "y", "z"].into_iter().enumerate() {
                let value = match point {
                    Value::Array(arr) if (3..=5).contains(&arr.len()) => arr.get(axis),
                    Value::Object(_) => point.get(name),
                    _ => return Err(bad()),
                };
                at[axis] = value.and_then(Value::as_f64).ok_or_else(bad)?;
            }
            Ok(at)
        })
        .collect()
}

/// MCP `bark` arguments as a spec.
pub(crate) fn bark_spec(params: &Value) -> Result<crate::tools::BarkSpec, String> {
    use crate::tools::BarkDirection;
    let given = |key: &str| params.get(key).filter(|value| !value.is_null());
    let direction = match (given("axis"), given("points")) {
        (Some(_), Some(_)) => return Err("pass axis or points, not both".into()),
        (Some(Value::String(name)), None) => BarkDirection::Axis(match name.as_str() {
            "x" | "+x" | "-x" => [1.0, 0.0, 0.0],
            "y" | "+y" | "-y" => [0.0, 1.0, 0.0],
            "z" | "+z" | "-z" => [0.0, 0.0, 1.0],
            _ => return Err(format!("axis must be x, y, z, or [x, y, z], not `{name}`")),
        }),
        (Some(_), None) => {
            let v = super::opt_vec3(params, "axis")
                .map_err(|_| "axis must be x, y, z, or [x, y, z]".to_string())?
                .expect("present");
            BarkDirection::Axis([f64::from(v[0]), f64::from(v[1]), f64::from(v[2])])
        }
        (None, Some(Value::Array(list))) => BarkDirection::Path {
            points: path_points(list)?,
            curve: match opt_str(params, "curve")?.as_deref() {
                None | Some("polyline") => false,
                Some("smooth") => true,
                Some(other) => {
                    return Err(format!("curve must be polyline or smooth, not `{other}`"))
                }
            },
        },
        (None, Some(_)) => return Err("points must be a list of [x, y, z]".into()),
        (None, None) => {
            return Err(
                "axis or points is required: the way the grain runs (x, y, z, a vector, or the points of the tube)"
                    .into(),
            )
        }
    };
    let palettes = slot_list(params, "palettes")?;
    if palettes.is_empty() {
        return Err("palettes is required: the plate slots, a few bark tones".into());
    }
    Ok(crate::tools::BarkSpec {
        region: region(params, "bark")?,
        direction,
        palettes,
        dirt: one_slot(params, "dirt")?,
        width: range_pair(params, "width", (3.0, 6.0))?,
        length: range_pair(params, "length", (8.0, 20.0))?,
        depth: {
            let (lo, hi) = whole_pair(params, "depth", (1, 2))?;
            if lo < 1 || hi < lo || hi > 4 {
                return Err(format!(
                    "depth must be [min, max] with 1 <= min <= max <= 4, not [{lo}, {hi}]"
                ));
            }
            (lo as u32, hi as u32)
        },
        cracks: opt_f64(params, "cracks")?.unwrap_or(0.25),
        only: slot_list(params, "only")?,
        exclude: exclude_boxes(params)?,
        seed: seed(params)?,
    })
}

/// MCP `planks` arguments as a spec.
pub(crate) fn planks_spec(params: &Value) -> Result<crate::tools::PlankSpec, String> {
    use crate::tools::PlankAxis;
    let axis = match opt_str(params, "axis")?.as_deref() {
        None => return Err("axis is required: the way the boards run, x or y".into()),
        Some("x" | "+x" | "-x") => PlankAxis::X,
        Some("y" | "+y" | "-y") => PlankAxis::Y,
        Some(other) => return Err(format!("axis must be x or y, not `{other}`")),
    };
    let palettes = slot_list(params, "palettes")?;
    if palettes.is_empty() {
        return Err("palettes is required: at least two board tones".into());
    }
    let dark = one_slot(params, "dark")?;
    if dark.is_none() {
        for key in ["nails", "knots"] {
            if opt_f64(params, key)?.is_some_and(|share| share > 0.0) {
                return Err(format!("{key} needs dark: the slot of nails and knots"));
            }
        }
    }
    Ok(crate::tools::PlankSpec {
        x: (req_i32(params, "x0")?, req_i32(params, "x1")?),
        y: (req_i32(params, "y0")?, req_i32(params, "y1")?),
        z: req_i32(params, "z")?,
        axis,
        palettes,
        dirt: one_slot(params, "dirt")?,
        dark,
        width: whole_pair(params, "width", (3, 6))?,
        length: whole_pair(params, "length", (8, 20))?,
        gap: whole_pair(params, "gap", (1, 1))?,
        thickness: whole(params, "thickness", 2, 1, 16)? as i32,
        ragged: opt_f64(params, "ragged")?.unwrap_or(0.0),
        nails: opt_f64(params, "nails")?.unwrap_or(0.25),
        knots: opt_f64(params, "knots")?.unwrap_or(0.15),
        only: slot_list(params, "only")?,
        exclude: exclude_boxes(params)?,
        seed: seed(params)?,
    })
}

/// MCP `cavity_tint`: the writes against `cells` and the counts of its
/// reply. Shades it makes go into `shades.created`; the caller writes them
/// to the palette in the same undo step.
pub(crate) fn cavity_writes(
    cells: &HashMap<Cell, u8>,
    params: &Value,
    shades: &mut crate::tools::Shades,
) -> Result<(Writes, Map<String, Value>), String> {
    use crate::tools::Tint;
    let lighten = match params.get("lighten") {
        None | Some(Value::Null) => false,
        Some(found) => found.as_bool().ok_or("lighten must be true or false")?,
    };
    let spec = crate::tools::CavitySpec {
        region: region(params, "cavity_tint")?,
        radius: whole(
            params,
            "radius",
            2,
            1,
            i64::from(crate::tools::MAX_CAVITY_RADIUS),
        )? as i32,
        dark: opt_f64(params, "dark")?.unwrap_or(0.12),
        light: if lighten {
            Some(opt_f64(params, "light")?.unwrap_or(0.25))
        } else {
            None
        },
        only: slot_list(params, "only")?,
        exclude: exclude_boxes(params)?,
    };
    // `pairs`: [slot, darker] or [slot, darker, lighter] per slot.
    let mut pairs: HashMap<u8, (Option<u8>, Option<u8>)> = HashMap::new();
    let given = match params.get("pairs") {
        None | Some(Value::Null) => false,
        Some(Value::Array(list)) => {
            let bad = "pairs must be a list of [slot, darker] or [slot, darker, lighter]";
            for entry in list {
                let row: Vec<i32> = entry
                    .as_array()
                    .filter(|row| (2..=3).contains(&row.len()))
                    .and_then(|row| row.iter().map(super::as_i32).collect())
                    .ok_or(bad)?;
                if row.iter().any(|v| !(0..=255).contains(v)) || row[0] == 0 {
                    return Err(format!(
                        "{bad}, palette indices 1..=255 (0 leaves that tint out)"
                    ));
                }
                let pick = |v: Option<&i32>| v.filter(|v| **v > 0).map(|v| *v as u8);
                pairs.insert(row[0] as u8, (pick(row.get(1)), pick(row.get(2))));
            }
            true
        }
        Some(_) => return Err("pairs must be a list of [slot, darker, lighter?]".into()),
    };
    let darken = opt_f64(params, "darken")?.unwrap_or(0.72);
    let brighten = opt_f64(params, "brighten")?.unwrap_or(1.18);
    if !(0.05..1.0).contains(&darken) {
        return Err("darken must be 0.05..1, the factor of a darker shade".into());
    }
    if !(1.0..=4.0).contains(&brighten) || brighten == 1.0 {
        return Err("brighten must be above 1 and at most 4, the factor of a lighter shade".into());
    }
    let found = crate::tools::cavities(cells, &spec)?;
    let mut made: HashMap<(u8, bool), u8> = HashMap::new();
    let mut writes = Vec::new();
    let (mut darkened, mut lightened) = (0, 0);
    for spot in found {
        let dark = spot.tint == Tint::Dark;
        let target = if given {
            pairs
                .get(&spot.slot)
                .and_then(|(d, l)| if dark { *d } else { *l })
        } else if let Some(slot) = made.get(&(spot.slot, dark)) {
            Some(*slot)
        } else {
            let slot = shades.shade(spot.slot, if dark { darken } else { brighten })?;
            made.insert((spot.slot, dark), slot);
            Some(slot)
        };
        let Some(target) = target.filter(|t| *t != spot.slot) else {
            continue;
        };
        let (x, y, z) = spot.cell;
        writes.push((x, y, z, i32::from(target)));
        if dark {
            darkened += 1;
        } else {
            lightened += 1;
        }
    }
    let mut reply = Map::new();
    reply.insert("darkened".into(), json!(darkened));
    reply.insert("lightened".into(), json!(lightened));
    reply.insert(
        "shades".into(),
        json!(shades
            .created
            .iter()
            .map(|s| json!({"slot": s.slot, "from": s.from, "rgba": s.rgba}))
            .collect::<Vec<_>>()),
    );
    Ok((writes, reply))
}

/// MCP handler of `cavity_tint`: the writes and any new shades on the
/// active object and the palette, one undo step.
pub(super) fn apply_cavity(session: &mut Session, params: &Value) -> Result<Value, String> {
    apply_shaded(session, params, cavity_writes)
}

/// The writes of a tool that may make shades, and the counts of its reply.
pub(crate) type ShadedWrites = fn(
    &HashMap<Cell, u8>,
    &Value,
    &mut crate::tools::Shades,
) -> Result<(Writes, Map<String, Value>), String>;

/// MCP handler of `radial_relief`: the writes and any new shades on the
/// active object and the palette, one undo step.
pub(super) fn apply_radial(session: &mut Session, params: &Value) -> Result<Value, String> {
    apply_shaded(session, params, radial_writes)
}

/// A tool's writes and the shades it made, on the active object and the
/// palette, one undo step.
fn apply_shaded(
    session: &mut Session,
    params: &Value,
    tool: ShadedWrites,
) -> Result<Value, String> {
    let mut shades = session.shades();
    let (writes, mut reply) = tool(&session.active().cells, params, &mut shades)?;
    let changed = session.transaction(|session| {
        session.begin_edit();
        for shade in &shades.created {
            session.palette[shade.slot as usize] = shade.rgba;
            session.materials[shade.slot as usize] = session.materials[shade.from as usize];
        }
        let changed = session.write_cells(&writes);
        session.end_edit();
        changed
    })?;
    session.mesh_epoch = session.mesh_epoch.wrapping_add(1);
    reply.insert("changed".into(), json!(changed));
    reply.insert("voxels".into(), json!(session.voxel_count()));
    Ok(Value::Object(reply))
}

/// A box corner of MCP `radial_relief`, which bounds only the sides given.
fn opt_corner(params: &Value, key: &str) -> Result<Option<i32>, String> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(found) => super::as_i32(found)
            .map(Some)
            .ok_or_else(|| format!("{key} must be a whole number")),
    }
}

/// `shade` or `light` of MCP `radial_relief`: a slot, true for a shade
/// made from each cell's own slot, or false for none.
#[derive(Clone, Copy, Debug, PartialEq)]
enum ToneSlot {
    None,
    Auto,
    Slot(u8),
}

fn tone_slot(params: &Value, key: &str, default: ToneSlot) -> Result<ToneSlot, String> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(true)) => Ok(ToneSlot::Auto),
        Some(Value::Bool(false)) => Ok(ToneSlot::None),
        Some(found) => found
            .as_i64()
            .filter(|v| (0..=255).contains(v))
            .map(|v| match v {
                0 => ToneSlot::None,
                v => ToneSlot::Slot(v as u8),
            })
            .ok_or_else(|| {
                format!("{key} must be a palette index 1..=255, true (make a shade), or false")
            }),
    }
}

/// MCP `radial_relief` arguments as a spec.
pub(crate) fn radial_spec(params: &Value) -> Result<crate::tools::RadialSpec, String> {
    use crate::tools::{RadialKind, RecessEnds, RecessProfile};
    let kind = opt_str(params, "kind")?
        .ok_or_else(|| format!("kind is required: {}", RadialKind::NAMES))?;
    let kind = RadialKind::parse(&kind)
        .ok_or_else(|| format!("kind must be {}, not `{kind}`", RadialKind::NAMES))?;
    let count = params
        .get("count")
        .ok_or("count is required: how many recesses round the axis")?;
    let count = count
        .as_u64()
        .filter(|v| (1..=u64::from(crate::tools::MAX_RECESSES)).contains(v))
        .ok_or_else(|| {
            format!(
                "count must be a whole number 1..={}",
                crate::tools::MAX_RECESSES
            )
        })? as u32;
    let axis = match opt_str(params, "axis")?.as_deref() {
        None | Some("z") => 2,
        Some("x") => 0,
        Some("y") => 1,
        Some(other) => return Err(format!("axis must be x, y, or z, not `{other}`")),
    };
    let center = match params.get("center") {
        None | Some(Value::Null) => None,
        Some(Value::Array(list)) if list.len() == 2 => {
            let a = list[0].as_f64();
            let b = list[1].as_f64();
            match (a, b) {
                (Some(a), Some(b)) => Some([a, b]),
                _ => return Err("center must be [a, b], two numbers".into()),
            }
        }
        Some(_) => {
            return Err(
                "center must be [a, b]: the axis in the plane across it, in x, y, z order".into(),
            )
        }
    };
    let pick = |key: &str, names: &str| -> Result<Option<String>, String> {
        opt_str(params, key).map_err(|_| format!("{key} must be {names}"))
    };
    let profile = match pick("profile", RecessProfile::NAMES)? {
        None => RecessProfile::U,
        Some(name) => RecessProfile::parse(&name)
            .ok_or_else(|| format!("profile must be {}, not `{name}`", RecessProfile::NAMES))?,
    };
    let ends = match pick("ends", RecessEnds::NAMES)? {
        None => RecessEnds::Round,
        Some(name) => RecessEnds::parse(&name)
            .ok_or_else(|| format!("ends must be {}, not `{name}`", RecessEnds::NAMES))?,
    };
    let mut bounds = [None; 6];
    for (index, key) in ["x0", "y0", "z0", "x1", "y1", "z1"].into_iter().enumerate() {
        bounds[index] = opt_corner(params, key)?;
    }
    for a in 0..3 {
        if let (Some(lo), Some(hi)) = (bounds[a], bounds[a + 3]) {
            bounds[a] = Some(lo.min(hi));
            bounds[a + 3] = Some(lo.max(hi));
        }
    }
    Ok(crate::tools::RadialSpec {
        kind,
        axis,
        center,
        count,
        phase: opt_f64(params, "phase")?.unwrap_or(0.0),
        width: opt_f64(params, "width")?,
        from: opt_corner(params, "from")?,
        to: opt_corner(params, "to")?,
        bounds,
        ends,
        fade: opt_f64(params, "fade")?,
        profile,
        depth: opt_f64(params, "depth")?.unwrap_or(1.0),
        rib_width: opt_f64(params, "ribWidth")?.unwrap_or(2.0),
        rib_height: whole(
            params,
            "ribHeight",
            0,
            0,
            i64::from(crate::tools::MAX_RIB_HEIGHT),
        )? as i32,
        rib_slot: one_slot(params, "ribs")?,
        only: slot_list(params, "only")?,
        exclude: exclude_boxes(params)?,
        jitter: opt_f64(params, "jitter")?.unwrap_or(0.0),
        seed: seed(params)?,
    })
}

/// MCP `radial_relief`: the writes against `cells` and the counts of its
/// reply. Shades it makes go into `shades.created`; the caller writes them
/// to the palette in the same undo step.
pub(crate) fn radial_writes(
    cells: &HashMap<Cell, u8>,
    params: &Value,
    shades: &mut crate::tools::Shades,
) -> Result<(Writes, Map<String, Value>), String> {
    use crate::tools::Tone;
    let spec = radial_spec(params)?;
    let shade = tone_slot(params, "shade", ToneSlot::Auto)?;
    let light = tone_slot(params, "light", ToneSlot::None)?;
    let darken = opt_f64(params, "darken")?.unwrap_or(0.72);
    let brighten = opt_f64(params, "brighten")?.unwrap_or(1.18);
    if !(0.05..1.0).contains(&darken) {
        return Err("darken must be 0.05..1, the factor of the shade tone".into());
    }
    if !(1.0..=4.0).contains(&brighten) || brighten == 1.0 {
        return Err("brighten must be above 1 and at most 4, the factor of the light tone".into());
    }
    let done = crate::tools::radial_relief(cells, &spec)?;
    let mut writes: Writes = done.removed.iter().map(|&(x, y, z)| (x, y, z, 0)).collect();
    for &((x, y, z), slot) in &done.added {
        writes.push((x, y, z, i32::from(slot)));
    }
    let mut made: HashMap<(u8, bool), u8> = HashMap::new();
    let mut painted = 0;
    for &(cell, slot, tone) in &done.tones {
        let (rule, factor, dark) = match tone {
            Tone::Deep => (shade, darken, true),
            Tone::Slope => (light, brighten, false),
            Tone::Rib => match spec.rib_slot {
                Some(rib) => (ToneSlot::Slot(rib), 1.0, false),
                None => (ToneSlot::None, 1.0, false),
            },
        };
        let target = match rule {
            ToneSlot::None => continue,
            ToneSlot::Slot(target) => target,
            ToneSlot::Auto => match made.get(&(slot, dark)) {
                Some(found) => *found,
                None => {
                    let found = shades.shade(slot, factor)?;
                    made.insert((slot, dark), found);
                    found
                }
            },
        };
        if target != slot {
            let (x, y, z) = cell;
            writes.push((x, y, z, i32::from(target)));
            painted += 1;
        }
    }
    let mut reply = Map::new();
    reply.insert("cells".into(), json!(done.cells));
    reply.insert("recesses".into(), json!(done.recesses));
    reply.insert("removed".into(), json!(done.removed.len()));
    reply.insert("painted".into(), json!(painted));
    reply.insert("added".into(), json!(done.added.len()));
    reply.insert(
        "shades".into(),
        json!(shades
            .created
            .iter()
            .map(|s| json!({"slot": s.slot, "from": s.from, "rgba": s.rgba}))
            .collect::<Vec<_>>()),
    );
    if let Some(warning) = done.warning {
        reply.insert("warning".into(), json!(warning));
    }
    Ok((writes, reply))
}

/// MCP `moss`, `algae`, or `vines` arguments as a spec.
pub(crate) fn growth_spec(params: &Value, tool: Stone) -> Result<crate::tools::GrowthSpec, String> {
    use crate::tools::{Face, GrowthKind, Layer};
    let name = match tool {
        Stone::Moss => "moss",
        Stone::Algae => "algae",
        _ => "vines",
    };
    let palettes = slot_list(params, "palettes")?;
    if palettes.is_empty() {
        return Err("palettes is required: a palette index or a list of them".into());
    }
    if tool == Stone::Moss {
        moss_style(params)?;
    }
    let has_facing = !matches!(params.get("facing"), None | Some(Value::Null));
    let faces = match params.get("faces") {
        None | Some(Value::Null) => match tool {
            Stone::Vines => vec![Face::Side],
            // facing alone picks the faces: a downward one takes undersides.
            _ if has_facing => vec![Face::Top, Face::Side, Face::Bottom],
            _ => vec![Face::Top, Face::Side],
        },
        Some(found) => {
            let names: Vec<Value> = match found {
                Value::Array(list) => list.clone(),
                one => vec![one.clone()],
            };
            let mut faces = Vec::new();
            for face in names {
                let parsed = face
                    .as_str()
                    .and_then(Face::parse)
                    .ok_or("faces must be top, side, bottom, all, or a list of them")?;
                for face in parsed {
                    if !faces.contains(&face) {
                        faces.push(face);
                    }
                }
            }
            faces
        }
    };
    let facing = match params.get("facing") {
        None | Some(Value::Null) => None,
        Some(_) => {
            let v = super::opt_vec3(params, "facing")?.expect("present");
            Some([f64::from(v[0]), f64::from(v[1]), f64::from(v[2])])
        }
    };
    let band = match params.get("band") {
        None | Some(Value::Null) => None,
        Some(_) => Some(whole_pair(params, "band", (0, 0))?),
    };
    let layer = match opt_str(params, "layer")?.as_deref() {
        None => match tool {
            Stone::Algae => Layer::Paint,
            _ => Layer::Grow,
        },
        Some("grow") => Layer::Grow,
        Some("paint") => Layer::Paint,
        Some(other) => return Err(format!("layer must be grow or paint, not `{other}`")),
    };
    let cushions = tool == Stone::Moss && is_cushions(params);
    let kind = match tool {
        Stone::Moss if cushions => GrowthKind::Cushions {
            size: whole_pair(params, "size", (2, 5))?,
            gap: whole(params, "gap", 2, 1, 8)? as i32,
            exposure: opt_f64(params, "exposure")?.unwrap_or(0.35),
            drapes: opt_f64(params, "drapes")?.unwrap_or(0.25),
            length: whole_pair(params, "length", (2, 6))?,
            thickness: whole(params, "thickness", 2, 1, 4)? as i32,
        },
        Stone::Moss => GrowthKind::Moss {
            curtains: opt_f64(params, "curtains")?.unwrap_or(0.3),
            length: whole_pair(params, "length", (2, 8))?,
            thickness: whole(params, "thickness", 1, 1, 3)? as i32,
        },
        Stone::Algae => GrowthKind::Algae,
        _ => GrowthKind::Vines {
            length: whole_pair(params, "length", (4, 16))?,
            blooms: slot_list(params, "blooms")?,
            bloom_chance: opt_f64(params, "bloomChance")?.unwrap_or(0.06),
        },
    };
    let amount = match tool {
        Stone::Moss if cushions => 0.45,
        Stone::Moss => 0.5,
        Stone::Algae => 0.9,
        _ => 0.08,
    };
    Ok(crate::tools::GrowthSpec {
        kind,
        region: region(params, name)?,
        palettes,
        amount: opt_f64(params, "amount")?.unwrap_or(amount),
        noise: opt_f64(params, "noise")?.unwrap_or(0.5),
        faces,
        facing,
        band,
        only: slot_list(params, "only")?,
        exclude: exclude_boxes(params)?,
        layer,
        seed: seed(params)?,
    })
}

/// MCP `trim_outline` arguments as a spec.
pub(crate) fn trim_spec(params: &Value) -> Result<crate::tools::TrimSpec, String> {
    let bad_outline = "outline must be a closed list of [x, y] points";
    let outline = params
        .get("outline")
        .and_then(Value::as_array)
        .ok_or(bad_outline)?
        .iter()
        .map(|row| match row.as_array().map(Vec::as_slice) {
            Some([x, y]) => x.as_f64().zip(y.as_f64()).map(|(x, y)| [x, y]),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()
        .ok_or(bad_outline)?;
    let bad_inset = "inset must be a number or a list of [z, inset] pairs";
    let inset = match params.get("inset") {
        None | Some(Value::Null) => vec![[0.0, 0.0]],
        Some(Value::Array(list)) => list
            .iter()
            .map(|row| match row.as_array().map(Vec::as_slice) {
                Some([z, inset]) => z.as_f64().zip(inset.as_f64()).map(|(z, i)| [z, i]),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
            .ok_or(bad_inset)?,
        Some(found) => vec![[0.0, found.as_f64().ok_or(bad_inset)?]],
    };
    let smooth = match opt_str(params, "curve")?.as_deref() {
        None | Some("polyline") => false,
        Some("smooth") => true,
        Some(other) => return Err(format!("curve must be polyline or smooth, not `{other}`")),
    };
    let corners = ["x0", "y0", "z0", "x1", "y1", "z1"];
    let region = match corners.iter().filter(|k| params.get(**k).is_some()).count() {
        0 => None,
        6 => {
            let (x0, y0, z0, x1, y1, z1) = box_corners(params)?;
            Some(crate::tools::Region::spanning((x0, y0, z0), (x1, y1, z1)))
        }
        _ => {
            return Err(
                "pass all of x0, y0, z0, x1, y1, z1 for a box, or none for the whole object".into(),
            )
        }
    };
    let thickness = opt_f64(params, "thickness")?;
    let skin = match one_slot(params, "skin")? {
        Some(palette) => Some(crate::tools::TrimSkin {
            palette,
            thickness: thickness.unwrap_or(1.0),
        }),
        None if thickness.is_some() => {
            return Err("thickness needs skin, the palette slot of the new skin".into())
        }
        None => None,
    };
    Ok(crate::tools::TrimSpec {
        outline,
        smooth,
        inset,
        region,
        only: slot_list(params, "only")?,
        skin,
    })
}

/// The writes of MCP `sweep` against `cells`, how many cells the sweep
/// covers, and the path length. `palette` 0 erases the solid cells it covers.
fn sweep_writes(cells: &HashMap<Cell, u8>, params: &Value) -> Result<(Writes, usize, f64), String> {
    let list = params.get("points").and_then(Value::as_array).ok_or(
        "points must be a list of [x, y, z], [x, y, z, twist], or [x, y, z, twist, scale]",
    )?;
    let mut points = Vec::with_capacity(list.len());
    for (index, point) in list.iter().enumerate() {
        let number = |value: Option<&Value>, what: &str| -> Result<Option<f64>, String> {
            match value {
                None | Some(Value::Null) => Ok(None),
                Some(found) => found
                    .as_f64()
                    .map(Some)
                    .ok_or_else(|| format!("point {index} {what} must be a number")),
            }
        };
        let names = ["x", "y", "z", "twist", "scale"];
        let mut values = [None; 5];
        if let Some(arr) = point.as_array() {
            if !(3..=5).contains(&arr.len()) {
                return Err(format!(
                    "point {index} must be [x, y, z], [x, y, z, twist], or [x, y, z, twist, scale]"
                ));
            }
            for (slot, name) in names.iter().enumerate() {
                values[slot] = number(arr.get(slot), name)?;
            }
        } else if point.is_object() {
            for (slot, name) in names.iter().enumerate() {
                values[slot] = number(point.get(*name), name)?;
            }
        } else {
            return Err(format!(
                "point {index} must be [x, y, z, twist?, scale?] or {{x, y, z, twist?, scale?}}"
            ));
        }
        let mut at = [0.0; 3];
        for axis in 0..3 {
            at[axis] =
                values[axis].ok_or_else(|| format!("point {index} is missing {}", names[axis]))?;
        }
        points.push(crate::tools::SweepPoint {
            at,
            twist: values[3].unwrap_or(0.0),
            scale: values[4].unwrap_or(1.0),
        });
    }
    let curve = match opt_str(params, "curve")?.as_deref() {
        None | Some("polyline") => false,
        Some("smooth") => true,
        Some(other) => return Err(format!("curve must be polyline or smooth, not `{other}`")),
    };
    let profile = match params.get("profile") {
        None | Some(Value::Null) => {
            let size = |key: &str| {
                opt_f64(params, key)?.ok_or_else(|| {
                    format!("{key} is required without a profile polygon (or pass profile)")
                })
            };
            crate::tools::Profile::Rect {
                width: size("width")?,
                height: size("height")?,
                radius: opt_f64(params, "radius")?.unwrap_or(0.0),
            }
        }
        Some(Value::Array(list)) => crate::tools::Profile::Polygon(
            list.iter()
                .map(|p| match p.as_array().map(|a| a.as_slice()) {
                    Some([u, v]) => match (u.as_f64(), v.as_f64()) {
                        (Some(u), Some(v)) => Ok([u, v]),
                        _ => Err("profile points must be [u, v] numbers".to_string()),
                    },
                    _ => Err("profile points must be [u, v]".to_string()),
                })
                .collect::<Result<_, _>>()?,
        ),
        Some(_) => return Err("profile must be a list of [u, v] points".into()),
    };
    let palettes = match (params.get("palette"), params.get("palettes")) {
        (Some(_), Some(_)) => return Err("pass palette or palettes, not both".into()),
        (Some(_), None) => {
            let slot = req_i32(params, "palette")?;
            if !(0..=255).contains(&slot) {
                return Err(format!("palette must be 0..255 (0 erases), not {slot}"));
            }
            vec![slot as u8]
        }
        _ => slot_list(params, "palettes")?,
    };
    if palettes.is_empty() {
        return Err("palette or palettes is required".into());
    }
    // In its schema range (ops::check_arguments).
    let period = opt_f64(params, "period")?.unwrap_or(2.0);
    let pattern = opt_str(params, "pattern")?.unwrap_or_else(|| "bands".into());
    if !["bands", "rings", "random"].contains(&pattern.as_str()) {
        return Err(format!(
            "pattern must be bands, rings, or random, not `{pattern}`"
        ));
    }
    let seed = seed(params)?;
    let mode = add_mode(params)?;
    let erase = palettes == [0];
    if erase && mode == FillMode::Empty {
        return Err("palette 0 erases solid cells, so mode empty would change nothing".into());
    }
    let swept = crate::tools::sweep(&points, curve, &profile)?;
    let length = swept.iter().map(|c| c.along).fold(0.0, f64::max);
    let count = swept.len();
    let writes = swept
        .into_iter()
        .filter(|c| match mode {
            FillMode::Intersect => unreachable!("add_mode refuses intersect"),
            FillMode::Replace => !erase || cells.contains_key(&c.cell),
            FillMode::Empty => !cells.contains_key(&c.cell),
            FillMode::Paint => cells.contains_key(&c.cell),
        })
        .map(|c| {
            let index = match pattern.as_str() {
                "bands" => (c.v / period).floor() as i64,
                "rings" => (c.along / period).floor() as i64,
                _ => (cell_hash(c.cell, seed) >> 1) as i64,
            };
            let slot = palettes[index.rem_euclid(palettes.len() as i64) as usize];
            let (x, y, z) = c.cell;
            (x, y, z, i32::from(slot))
        })
        .collect();
    Ok((writes, count, length))
}

/// A stable per-cell value for the `random` pattern.
fn cell_hash(cell: Cell, seed: u64) -> u64 {
    let mut h = seed ^ 0x9e37_79b9_7f4a_7c15;
    for v in [cell.0, cell.1, cell.2] {
        h ^= u64::from(v as u32);
        h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        h ^= h >> 31;
    }
    h
}
