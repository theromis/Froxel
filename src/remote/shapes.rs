//! Shapes: the arguments and writes of MCP `fill_box`, `fill_sphere` and the
//! other fills, `fill_polygon`, `generate`, `fill_tube`, `carve`, `break`,
//! `scatter`, and `smooth`, shared with Rhai and the panels.

use super::*;

pub(super) fn sculpt_fill(
    session: &mut Session,
    params: &Value,
    sculpt: Sculpt,
) -> Result<Value, String> {
    let (writes, mirrored) = fill_writes_mirrored(&session.active().cells, params, sculpt)?;
    let changed = session.write_cells(&writes)?;
    let mut reply = json!({"changed": changed, "voxels": session.voxel_count()});
    if let Some(mirrored) = mirrored {
        reply["mirrored"] = json!(mirrored);
    }
    Ok(reply)
}

/// [`fill_writes`] with `mirror`: the shape again across the plane, kept by
/// `mode` against the cells there. Not with mode intersect. Also the count
/// only the mirror wrote. Rhai scripts call this.
pub(crate) fn fill_writes_mirrored(
    cells: &HashMap<Cell, u8>,
    params: &Value,
    sculpt: Sculpt,
) -> Result<(stone::Writes, Option<usize>), String> {
    let mirror = edit::mirror_arg(cells, params)?;
    if mirror.is_some() && fill_mode(params)? == FillMode::Intersect {
        return Err(
            "mirror does not take mode intersect: intersect with each shape in turn".into(),
        );
    }
    let (writes, _, mirrored) = crate::tools::mirrored(cells, mirror, |cells| {
        Ok((fill_writes(cells, params, sculpt)?, ()))
    })?;
    Ok((writes, mirror.map(|_| mirrored)))
}

/// The writes of a fill tool against `cells`, from its arguments: the
/// shape's cells with `palette` (or a tube's `palettes` and `pattern`), kept
/// as `mode` says. Rhai scripts call this with their options map.
pub(crate) fn fill_writes(
    cells: &HashMap<Cell, u8>,
    params: &Value,
    sculpt: Sculpt,
) -> Result<stone::Writes, String> {
    let mode = fill_mode(params)?;
    if mode == FillMode::Intersect {
        let inside: HashSet<Cell> = sculpt_cells(params, sculpt)?.into_iter().collect();
        return Ok(intersect_writes(cells, &inside));
    }
    let mut writes: stone::Writes = if sculpt == Sculpt::Tube {
        tube_writes(params)?
    } else if sculpt == Sculpt::Generate {
        generate_cells(params)?
            .into_iter()
            .map(|((x, y, z), slot)| (x, y, z, i32::from(slot)))
            .collect()
    } else {
        let palette = req_i32(params, "palette")?;
        sculpt_cells(params, sculpt)?
            .into_iter()
            .map(|(x, y, z)| (x, y, z, palette))
            .collect()
    };
    if let Some((_, _, _, bad)) = writes.iter().find(|w| !(0..=255).contains(&w.3)) {
        return Err(format!("palette must be 0..255, not {bad}"));
    }
    if mode != FillMode::Replace {
        writes.retain(|&(x, y, z, _)| cells.contains_key(&(x, y, z)) == (mode == FillMode::Paint));
    }
    Ok(writes)
}

/// The cells of a shape from its arguments, solid or not.
pub(super) fn sculpt_cells(params: &Value, sculpt: Sculpt) -> Result<Vec<Cell>, String> {
    match sculpt {
        Sculpt::Box => {
            let (x0, y0, z0, x1, y1, z1) = box_corners(params)?;
            let count =
                (i64::from(x1 - x0) + 1) * (i64::from(y1 - y0) + 1) * (i64::from(z1 - z0) + 1);
            if count > 2_000_000 {
                return Err("box is larger than 2000000 cells".into());
            }
            Ok((z0..=z1)
                .flat_map(|z| (y0..=y1).flat_map(move |y| (x0..=x1).map(move |x| (x, y, z))))
                .collect())
        }
        Sculpt::Ellipsoid => shape_cells(params, false),
        Sculpt::RoundedBox => shape_cells(params, true),
        Sculpt::Tube => Ok(tube_cells(params)?
            .into_iter()
            .map(|cell| cell.cell)
            .collect()),
        Sculpt::Generate => Ok(generate_cells(params)?
            .into_iter()
            .map(|(cell, _)| cell)
            .collect()),
        Sculpt::Polygon => crate::tools::polygon_cells(&polygon_spec(params)?),
    }
}

/// [`crate::tools::PolygonSpec`] from `fill_polygon`'s arguments.
pub(crate) fn polygon_spec(params: &Value) -> Result<crate::tools::PolygonSpec, String> {
    let plane = params.get("plane").and_then(Value::as_str).unwrap_or("xz");
    let plane = crate::tools::PolygonPlane::from_key(plane)
        .ok_or_else(|| format!("plane must be xy, xz, or yz, not `{plane}`"))?;
    let items = params
        .get("points")
        .and_then(Value::as_array)
        .ok_or("points is required: a list of [u, v] points in the plane")?;
    let mut points = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let pair = item
            .as_array()
            .filter(|pair| pair.len() == 2)
            .and_then(|pair| Some([pair[0].as_f64()?, pair[1].as_f64()?]))
            .ok_or_else(|| format!("points[{index}] must be [u, v], two numbers in the plane"))?;
        points.push(pair);
    }
    let from = req_i32(params, "from")?;
    let to = req_i32(params, "to")?;
    Ok(crate::tools::PolygonSpec {
        plane,
        points,
        from,
        to,
    })
}

/// The cells and slots MCP `generate` fills, from its arguments (filled in
/// with the schema defaults): the editor's Generator tool over the box.
/// The panel's drag calls this with its options too.
pub(crate) fn generate_cells(params: &Value) -> Result<Vec<(Cell, u8)>, String> {
    let (x0, y0, z0, x1, y1, z1) = box_corners(params)?;
    let count = (i64::from(x1 - x0) + 1) * (i64::from(y1 - y0) + 1) * (i64::from(z1 - z0) + 1);
    if count > crate::tools::MAX_GENERATOR_CELLS {
        return Err(format!(
            "box is larger than {} cells",
            crate::tools::MAX_GENERATOR_CELLS
        ));
    }
    let gen = generator(params)?;
    Ok(crate::tools::generate((x0, y0, z0), (x1, y1, z1), &gen))
}

/// [`crate::tools::Gen`] from `generate`'s arguments.
pub(super) fn generator(params: &Value) -> Result<crate::tools::Gen, String> {
    use crate::state::{Axis, GeneratorKind};
    let kind = params.get("kind").and_then(Value::as_str).unwrap_or("");
    let kind = GeneratorKind::from_key(kind).ok_or_else(|| {
        let kinds: Vec<&str> = GeneratorKind::ALL.iter().map(|kind| kind.key()).collect();
        format!("kind must be one of {}, not `{kind}`", kinds.join(", "))
    })?;
    // A key left out takes its schema default, as remote::apply fills it.
    let number = |key: &str| -> Result<f32, String> {
        Ok(
            opt_f64(params, key)?.unwrap_or_else(|| crate::ops::default_f32("generate", key).into())
                as f32,
        )
    };
    let int = |key: &str| -> Result<i64, String> {
        match params.get(key) {
            None | Some(Value::Null) => Ok(crate::ops::default("generate", key)
                .as_i64()
                .expect("a whole default")),
            Some(found) => found
                .as_i64()
                .ok_or_else(|| format!("{key} must be a whole number")),
        }
    };
    let palette = int("palette")?;
    if !(0..=255).contains(&palette) {
        return Err(format!("palette must be 0..255, not {palette}"));
    }
    let axis = match params.get("axis").and_then(Value::as_str).unwrap_or("y") {
        "x" => Axis::X,
        "y" => Axis::Y,
        "z" => Axis::Z,
        other => return Err(format!("axis must be x, y, or z, not `{other}`")),
    };
    let apex_at_max = match params.get("apex").and_then(Value::as_str).unwrap_or("max") {
        "max" => true,
        "min" => false,
        other => return Err(format!("apex must be min or max, not `{other}`")),
    };
    let seed = int("seed")? as u32;
    let slope = match params.get("slope") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let text = value.as_str().unwrap_or("");
            let (up, name) = match text.strip_prefix('-') {
                Some(rest) => (false, rest),
                None => (true, text.strip_prefix('+').unwrap_or(text)),
            };
            let side = match name {
                "x" => 0,
                "y" => 1,
                "z" => 2,
                _ => {
                    return Err(format!(
                        "slope must be +x, -x, +y, -y, +z, or -z, not `{text}`"
                    ))
                }
            };
            Some((side, up))
        }
    };
    let axis_index = match axis {
        Axis::X => 0,
        Axis::Y => 1,
        Axis::Z => 2,
    };
    if kind == GeneratorKind::Wedge && slope.is_some_and(|(side, _)| side == axis_index) {
        return Err("wedge: slope must run across axis, not along it".into());
    }
    let (open_min, open_max) = match params.get("open").and_then(Value::as_str).unwrap_or("none") {
        "none" => (false, false),
        "min" => (true, false),
        "max" => (false, true),
        "both" => (true, true),
        other => {
            return Err(format!(
                "open must be none, min, max, or both, not `{other}`"
            ))
        }
    };
    let wall = number("wall")?;
    if !wall.is_finite() || wall < 0.0 {
        return Err(format!("wall must be at least 0, not {wall}"));
    }
    Ok(crate::tools::Gen {
        slope,
        prism_sides: int("sides")? as i32,
        wall,
        open_min,
        open_max,
        kind,
        axis,
        apex_at_max,
        palette: palette as u8,
        torus_tube: number("torusTube")?,
        round_radius: number("radius")?,
        helix_turns: number("turns")?,
        helix_radius: number("helixRadius")?,
        helix_tube: number("helixTube")?,
        helix_cw: params
            .get("clockwise")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        noise_scale: number("scale")?,
        noise_threshold: number("threshold")?,
        noise_octaves: int("octaves")? as i32,
        noise_seed: seed,
        perlin_lo: int("paletteLow")? as i32,
        perlin_hi: int("paletteHigh")? as i32,
        tree_depth: int("depth")? as i32,
        tree_wildness: number("wildness")?,
        tree_trunk: number("treeTrunk")?,
        tree_leaf: int("leaf")? as i32,
        tree_seed: seed,
        conifer_tiers: int("tiers")? as i32,
        conifer_ragged: number("raggedness")?,
        conifer_clump: number("clump")?,
        conifer_trunk: number("coniferTrunk")?,
        conifer_crown: number("crown")?,
        conifer_needle: int("needle")? as i32,
        conifer_seed: seed,
    })
}

/// Cells whose centre lies inside the ellipsoid or rounded box of the
/// inclusive box in `params`.
pub(super) fn shape_cells(params: &Value, rounded: bool) -> Result<Vec<Cell>, String> {
    let (x0, y0, z0, x1, y1, z1) = box_corners(params)?;
    let nx = i64::from(x1 - x0) + 1;
    let ny = i64::from(y1 - y0) + 1;
    let nz = i64::from(z1 - z0) + 1;
    let count = nx * ny * nz;
    if count > 2_000_000 {
        return Err("box is larger than 2000000 cells".into());
    }
    let radius = if rounded {
        let radius = opt_f64(params, "radius")?.ok_or("radius is required")?;
        if !radius.is_finite() || radius < 0.0 {
            return Err("radius must be finite and at least 0".into());
        }
        crate::tools::rounded_radius(radius, [nx as f64, ny as f64, nz as f64])
    } else {
        0.0
    };
    let cx = (f64::from(x0) + f64::from(x1) + 1.0) / 2.0;
    let cy = (f64::from(y0) + f64::from(y1) + 1.0) / 2.0;
    let cz = (f64::from(z0) + f64::from(z1) + 1.0) / 2.0;
    let rx = nx as f64 / 2.0;
    let ry = ny as f64 / 2.0;
    let rz = nz as f64 / 2.0;
    let mut cells = Vec::new();
    for z in z0..=z1 {
        for y in y0..=y1 {
            for x in x0..=x1 {
                let keep = if rounded {
                    rounded_inside((x, y, z), (x0, y0, z0), (x1, y1, z1), radius)
                } else {
                    let nx = (f64::from(x) + 0.5 - cx) / rx;
                    let ny = (f64::from(y) + 0.5 - cy) / ry;
                    let nz = (f64::from(z) + 0.5 - cz) / rz;
                    nx * nx + ny * ny + nz * nz <= 1.0 + 1.0e-9
                };
                if keep {
                    cells.push((x, y, z));
                }
            }
        }
    }
    Ok(cells)
}

pub(super) fn fill_mode(params: &Value) -> Result<FillMode, String> {
    match opt_str(params, "mode")?.as_deref() {
        None | Some("replace") => Ok(FillMode::Replace),
        Some("empty") => Ok(FillMode::Empty),
        Some("paint") => Ok(FillMode::Paint),
        Some("intersect") => Ok(FillMode::Intersect),
        Some(other) => Err(format!(
            "mode must be replace, empty, paint, or intersect, not `{other}`"
        )),
    }
}

/// `mode` of a tool that takes replace, empty, or paint but not intersect.
pub(super) fn add_mode(params: &Value) -> Result<FillMode, String> {
    match fill_mode(params)? {
        FillMode::Intersect => Err("mode intersect is taken by fill_box, fill_ellipsoid, fill_rounded_box, fill_tube, and carve_from_views; this tool takes replace, empty, or paint".into()),
        mode => Ok(mode),
    }
}

/// `mode: "intersect"`: erase every solid cell of `cells` outside `inside`.
/// The cells inside keep their slots; nothing is added.
pub(super) fn intersect_writes(cells: &HashMap<Cell, u8>, inside: &HashSet<Cell>) -> stone::Writes {
    let mut writes: Vec<_> = cells
        .keys()
        .filter(|cell| !inside.contains(cell))
        .map(|&(x, y, z)| (x, y, z, 0))
        .collect();
    writes.sort_unstable();
    writes
}

/// The tube in `params`: `points` of `[x, y, z]`, `[x, y, z, radius]`, or
/// `{x, y, z, radius?}`, the default `radius`, `curve`, and `caps`.
pub(super) fn tube_cells(params: &Value) -> Result<Vec<crate::tools::TubeCell>, String> {
    let list = params
        .get("points")
        .and_then(Value::as_array)
        .ok_or("points must be a list of [x, y, z] or [x, y, z, radius]")?;
    let default = opt_f64(params, "radius")?;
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
        let (at, radius) = if let Some(arr) = point.as_array() {
            if arr.len() != 3 && arr.len() != 4 {
                return Err(format!(
                    "point {index} must be [x, y, z] or [x, y, z, radius]"
                ));
            }
            let mut at = [0.0; 3];
            for (axis, name) in ["x", "y", "z"].iter().enumerate() {
                at[axis] = number(arr.get(axis), name)?.unwrap_or(0.0);
            }
            (at, number(arr.get(3), "radius")?)
        } else if point.is_object() {
            let mut at = [0.0; 3];
            for (axis, name) in ["x", "y", "z"].iter().enumerate() {
                at[axis] = number(point.get(*name), name)?
                    .ok_or_else(|| format!("point {index} is missing {name}"))?;
            }
            (at, number(point.get("radius"), "radius")?)
        } else {
            return Err(format!(
                "point {index} must be [x, y, z], [x, y, z, radius], or {{x, y, z, radius}}"
            ));
        };
        let radius = radius
            .or(default)
            .ok_or_else(|| format!("point {index} has no radius; give it one or pass radius"))?;
        points.push(crate::tools::TubePoint { at, radius });
    }
    let curve = match opt_str(params, "curve")?.as_deref() {
        None | Some("polyline") => false,
        Some("smooth") => true,
        Some(other) => return Err(format!("curve must be polyline or smooth, not `{other}`")),
    };
    crate::tools::tube_capped(&points, curve, tube_shape(params)?, tube_caps(params)?)
}

/// `caps` of `fill_tube` and a carved tube: round (the default) or flat.
pub(super) fn tube_caps(params: &Value) -> Result<crate::tools::Caps, String> {
    match opt_str(params, "caps")?.as_deref() {
        None | Some("round") => Ok(crate::tools::Caps::Round),
        Some("flat") => Ok(crate::tools::Caps::Flat),
        Some(other) => Err(format!("caps must be round or flat, not `{other}`")),
    }
}

/// `aspect`, `roll` (degrees), and `profile` of `fill_tube` and a carved tube.
pub(super) fn tube_shape(params: &Value) -> Result<crate::tools::TubeShape, String> {
    let aspect = opt_f64(params, "aspect")?.unwrap_or(1.0);
    if !(0.05..=1.0).contains(&aspect) {
        return Err(format!("aspect must be 0.05..=1, not {aspect}"));
    }
    let blade = match opt_str(params, "profile")?.as_deref() {
        None | Some("round") => false,
        Some("blade") => true,
        Some(other) => return Err(format!("profile must be round or blade, not `{other}`")),
    };
    Ok(crate::tools::TubeShape {
        aspect,
        roll: opt_f64(params, "roll")?.unwrap_or(0.0).to_radians(),
        blade,
    })
}

/// A tube's cells with `palette`, or `palettes` laid out by `pattern`.
pub(crate) fn tube_writes(params: &Value) -> Result<stone::Writes, String> {
    let palettes = match (params.get("palette"), params.get("palettes")) {
        (Some(_), Some(_)) => return Err("pass palette or palettes, not both".into()),
        (Some(_), None) => vec![req_i32(params, "palette")?],
        (None, Some(list)) => {
            let list = list
                .as_array()
                .ok_or("palettes must be a list of indices")?;
            if list.is_empty() || list.len() > 64 {
                return Err("palettes must hold 1..=64 indices".into());
            }
            list.iter()
                .map(|v| as_i32(v).ok_or_else(|| "palettes must be integers".to_string()))
                .collect::<Result<_, _>>()?
        }
        (None, None) => return Err("palette or palettes is required".into()),
    };
    let pattern = opt_str(params, "pattern")?.unwrap_or_else(|| "rings".into());
    let period = opt_f64(params, "period")?.unwrap_or(2.0);
    if period <= 0.0 {
        return Err("period must be more than 0".into());
    }
    let sectors = match params.get("sectors") {
        None => palettes.len() as i64,
        Some(found) => i64::from(as_i32(found).ok_or("sectors must be an integer")?),
    };
    if !(1..=256).contains(&sectors) {
        return Err("sectors must be 1..=256".into());
    }
    let seed = match params.get("seed") {
        None => 0,
        Some(found) => found
            .as_u64()
            .ok_or("seed must be a whole number of at least 0")?,
    };
    if !matches!(pattern.as_str(), "rings" | "stripes" | "random") {
        return Err(format!(
            "pattern must be rings, stripes, or random, not `{pattern}`"
        ));
    }
    let pattern = match pattern.as_str() {
        "rings" => crate::tools::TubePattern::Rings { period },
        "stripes" => crate::tools::TubePattern::Stripes {
            sectors: sectors as u32,
        },
        _ => crate::tools::TubePattern::Random { seed },
    };
    Ok(tube_cells(params)?
        .into_iter()
        .map(|cell| {
            let (x, y, z) = cell.cell;
            (x, y, z, palettes[pattern.pick(&cell, palettes.len())])
        })
        .collect())
}

pub(super) fn carve(session: &mut Session, params: &Value) -> Result<Value, String> {
    let writes = carve_writes(&session.active().cells, params)?;
    let removed = session.write_cells(&writes)?;
    Ok(json!({"removed": removed, "voxels": session.voxel_count()}))
}

/// The shape named by `shape` in MCP `carve` arguments.
pub(crate) fn carve_shape(params: &Value) -> Result<Sculpt, String> {
    let shape = opt_str(params, "shape")?
        .ok_or("shape is required: box, ellipsoid, rounded_box, or tube")?;
    match shape.as_str() {
        "box" => Ok(Sculpt::Box),
        "ellipsoid" => Ok(Sculpt::Ellipsoid),
        "rounded_box" => Ok(Sculpt::RoundedBox),
        "tube" => Ok(Sculpt::Tube),
        "sweep" => Err(
            "carve has no sweep shape; to erase a cross-section along a path, call sweep with palette 0"
                .into(),
        ),
        other => Err(format!(
            "shape must be box, ellipsoid, rounded_box, or tube, not `{other}`"
        )),
    }
}

/// The erasing writes of MCP `carve` against `cells`: the solid cells of
/// the shape. Rhai scripts call this with their options map.
pub(crate) fn carve_writes(
    cells: &HashMap<Cell, u8>,
    params: &Value,
) -> Result<stone::Writes, String> {
    Ok(sculpt_cells(params, carve_shape(params)?)?
        .into_iter()
        .filter(|cell| cells.contains_key(cell))
        .map(|(x, y, z)| (x, y, z, 0))
        .collect())
}

/// MCP `exclude`: one inclusive box `[x0, y0, z0, x1, y1, z1]` or a list of
/// them, at most [`crate::tools::MAX_EXCLUDE`]. Missing is none.
pub(crate) fn exclude_boxes(params: &Value) -> Result<crate::tools::Exclude, String> {
    let bad = "exclude must be a box [x0, y0, z0, x1, y1, z1] or a list of them";
    let boxes: Vec<&Value> = match params.get("exclude") {
        None | Some(Value::Null) => return Ok(crate::tools::Exclude::default()),
        Some(Value::Array(list)) if list.iter().all(Value::is_array) => list.iter().collect(),
        Some(one @ Value::Array(_)) => vec![one],
        Some(_) => return Err(bad.into()),
    };
    if boxes.len() > crate::tools::MAX_EXCLUDE {
        return Err(format!(
            "exclude takes at most {} boxes",
            crate::tools::MAX_EXCLUDE
        ));
    }
    let mut regions = Vec::with_capacity(boxes.len());
    for found in boxes {
        let corners: Vec<i32> = found
            .as_array()
            .filter(|list| list.len() == 6)
            .and_then(|list| list.iter().map(as_i32).collect())
            .ok_or(bad)?;
        regions.push(crate::tools::Region::spanning(
            (corners[0], corners[1], corners[2]),
            (corners[3], corners[4], corners[5]),
        ));
    }
    Ok(crate::tools::Exclude(regions))
}

/// A `[min, max]` pair, or one number for both.
pub(super) fn range_pair(
    params: &Value,
    key: &str,
    default: (f64, f64),
) -> Result<(f64, f64), String> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Array(pair)) if pair.len() == 2 => {
            let lo = pair[0]
                .as_f64()
                .ok_or_else(|| format!("{key} must be numbers"))?;
            let hi = pair[1]
                .as_f64()
                .ok_or_else(|| format!("{key} must be numbers"))?;
            Ok((lo, hi))
        }
        Some(one) => one
            .as_f64()
            .map(|v| (v, v))
            .ok_or_else(|| format!("{key} must be [min, max] or a number")),
    }
}

pub(super) fn break_end(session: &mut Session, params: &Value) -> Result<Value, String> {
    let broken = session.break_active(&break_spec(params)?)?;
    Ok(json!({
        "changed": broken.writes.len(),
        "removed": broken.removed,
        "recoloured": broken.recoloured,
        "splinters": broken.splinters,
        "voxels": session.voxel_count()
    }))
}

/// MCP `break_end` arguments as a spec. Rhai scripts call this too.
pub(crate) fn break_spec(params: &Value) -> Result<crate::tools::BreakSpec, String> {
    let vec = |key: &str| -> Result<[f64; 3], String> {
        let v = opt_vec3(params, key)?.ok_or_else(|| format!("{key} [x, y, z] is required"))?;
        Ok([f64::from(v[0]), f64::from(v[1]), f64::from(v[2])])
    };
    let splinters = match (params.get("splinters"), params.get("density")) {
        (Some(_), Some(_)) => return Err("pass splinters or density, not both".into()),
        (Some(count), None) => crate::tools::Splinters::Count(
            count
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or("splinters must be a whole number")?,
        ),
        (None, Some(density)) => {
            crate::tools::Splinters::Density(density.as_f64().ok_or("density must be a number")?)
        }
        (None, None) => crate::tools::Splinters::Density(0.15),
    };
    let single = |key: &str| -> Result<Option<u8>, String> {
        let list = slot_list(params, key)?;
        match list.len() {
            0 => Ok(None),
            1 => Ok(Some(list[0])),
            _ => Err(format!("{key} is one palette index")),
        }
    };
    let spec = crate::tools::BreakSpec {
        point: vec("point")?,
        normal: vec("normal")?,
        depth: opt_f64(params, "depth")?.unwrap_or(3.0),
        splinters,
        length: range_pair(params, "length", (4.0, 12.0))?,
        thickness: opt_f64(params, "thickness")?.unwrap_or(1.0),
        taper: opt_f64(params, "taper")?.unwrap_or(1.0),
        rim_bias: opt_f64(params, "rimBias")?.unwrap_or(0.5),
        bark: single("bark")?,
        sapwood: slot_list(params, "sapwood")?,
        tips: single("tips")?,
        seed: match params.get("seed") {
            None => 0,
            Some(found) => found
                .as_u64()
                .ok_or("seed must be a whole number of at least 0")?,
        },
    };
    Ok(spec)
}

pub(super) fn scatter(session: &mut Session, params: &Value) -> Result<Value, String> {
    let done = session.scatter_active(&scatter_spec(params)?)?;
    Ok(json!({
        "changed": done.writes.len(),
        "pieces": done.placed,
        "skipped": done.skipped,
        "voxels": session.voxel_count()
    }))
}

/// MCP `scatter` arguments as a spec. Rhai scripts call this too.
pub(crate) fn scatter_spec(params: &Value) -> Result<crate::tools::ScatterSpec, String> {
    let (x0, y0, z0, x1, y1, z1) = box_corners(params)?;
    let kinds = match params.get("kinds") {
        None | Some(Value::Null) => crate::tools::PieceKind::ALL.to_vec(),
        Some(Value::Array(list)) => list
            .iter()
            .map(|kind| {
                kind.as_str()
                    .and_then(crate::tools::PieceKind::parse)
                    .ok_or_else(|| {
                        "kinds must be a list of shard, chip, pebble, or chunk".to_string()
                    })
            })
            .collect::<Result<_, _>>()?,
        Some(_) => return Err("kinds must be a list of shard, chip, pebble, or chunk".into()),
    };
    let (lo, hi) = range_pair(params, "size", (1.0, 3.0))?;
    if lo.fract() != 0.0 || hi.fract() != 0.0 {
        return Err("size must be whole numbers".into());
    }
    let palettes = slot_list(params, "palettes")?;
    if palettes.is_empty() {
        return Err("palettes is required: a palette index or a list of them".into());
    }
    let spec = crate::tools::ScatterSpec {
        min: (x0, y0, z0),
        max: (x1, y1, z1),
        count: match params.get("count") {
            None => 20,
            Some(found) => found
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or("count must be a whole number")?,
        },
        kinds,
        size: (lo as i32, hi as i32),
        palettes,
        seed: match params.get("seed") {
            None => 0,
            Some(found) => found
                .as_u64()
                .ok_or("seed must be a whole number of at least 0")?,
        },
        floor: match params.get("floor") {
            None | Some(Value::Null) => None,
            Some(found) => Some(as_i32(found).ok_or("floor must be an integer")?),
        },
        clump: opt_f64(params, "clump")?.unwrap_or(0.5),
        exclude: exclude_boxes(params)?,
    };
    Ok(spec)
}

pub(super) fn smooth(session: &mut Session, params: &Value) -> Result<Value, String> {
    let (min, max, iterations, fill_at, remove_at) = smooth_args(params)?;
    let report = session.smooth_region(min, max, iterations, fill_at, remove_at)?;
    let changed = report.writes.len();
    Ok(json!({
        "changed": changed,
        "filled": report.filled,
        "removed": report.removed,
        "iterations": report.iterations,
        "voxels": session.voxel_count()
    }))
}

/// MCP `smooth` arguments: the box, iterations, `fillAt`, and `removeAt`.
/// Rhai scripts call this too.
pub(crate) fn smooth_args(params: &Value) -> Result<(Cell, Cell, u32, i32, i32), String> {
    let (x0, y0, z0, x1, y1, z1) = box_corners(params)?;
    let whole = |key: &str, default: i32, range: std::ops::RangeInclusive<i32>| {
        let value = match params.get(key) {
            None => default,
            Some(found) => as_i32(found).ok_or_else(|| format!("{key} must be an integer"))?,
        };
        if !range.contains(&value) {
            return Err(format!(
                "{key} must be {}..={}, not {value}",
                range.start(),
                range.end()
            ));
        }
        Ok::<i32, String>(value)
    };
    let iterations = whole(
        "iterations",
        1,
        1..=crate::tools::MAX_SMOOTH_ITERATIONS as i32,
    )?;
    let fill_at = whole("fillAt", 17, 1..=27)?;
    let remove_at = whole("removeAt", 9, -1..=25)?;
    Ok((
        (x0, y0, z0),
        (x1, y1, z1),
        iterations as u32,
        fill_at,
        remove_at,
    ))
}

pub(super) fn rounded_inside(
    (x, y, z): (i32, i32, i32),
    (x0, y0, z0): (i32, i32, i32),
    (x1, y1, z1): (i32, i32, i32),
    radius: f64,
) -> bool {
    let point = [f64::from(x) + 0.5, f64::from(y) + 0.5, f64::from(z) + 0.5];
    let min = [f64::from(x0), f64::from(y0), f64::from(z0)];
    let max = [
        f64::from(x1) + 1.0,
        f64::from(y1) + 1.0,
        f64::from(z1) + 1.0,
    ];
    crate::tools::rounded_inside(point, min, max, radius)
}

pub(super) fn terrain(session: &mut Session, params: &Value) -> Result<Value, String> {
    let spec = terrain_spec(params)?;
    let done = crate::tools::terrain(&session.active().cells, &spec)?;
    session.write_cells(&done.writes)?;
    Ok(json!({
        "ground": done.ground,
        "water": done.water,
        "roadColumns": done.road_columns,
        "peak": done.peak,
        "voxels": session.voxel_count()
    }))
}

/// MCP `terrain` arguments as a spec. Rhai scripts call this too.
pub(crate) fn terrain_spec(params: &Value) -> Result<crate::tools::TerrainSpec, String> {
    let defaults = crate::tools::TerrainSpec::default();
    let kind = match params.get("kind") {
        None | Some(Value::Null) => defaults.kind,
        Some(found) => found
            .as_str()
            .and_then(crate::tools::TerrainKind::parse)
            .ok_or("kind is hills or island")?,
    };
    let pair = |key: &str, fallback: (i32, i32)| -> Result<(i32, i32), String> {
        match params.get(key) {
            None | Some(Value::Null) => Ok(fallback),
            Some(found) => {
                let items = found
                    .as_array()
                    .filter(|v| v.len() == 2)
                    .and_then(|v| v.iter().map(as_i32).collect::<Option<Vec<_>>>())
                    .ok_or_else(|| format!("{key} must be [x, y] whole numbers"))?;
                Ok((items[0], items[1]))
            }
        }
    };
    let slot = |key: &str| -> Result<Option<u8>, String> {
        match params.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(found) => found
                .as_u64()
                .filter(|n| (1..=255).contains(n))
                .map(|n| Some(n as u8))
                .ok_or_else(|| format!("{key} is a palette index 1..=255")),
        }
    };
    let roads = match params.get("roads") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(list)) => list
            .iter()
            .map(|road| {
                road.as_array()
                    .ok_or("each road is a list of [x, y] points")?
                    .iter()
                    .map(|point| {
                        point
                            .as_array()
                            .filter(|v| v.len() == 2)
                            .and_then(|v| Some((v[0].as_f64()?, v[1].as_f64()?)))
                            .filter(|(x, y)| x.is_finite() && y.is_finite())
                            .ok_or_else(|| "each road point is [x, y]".to_string())
                    })
                    .collect::<Result<Vec<_>, String>>()
            })
            .collect::<Result<Vec<_>, String>>()?,
        Some(_) => return Err("roads is a list of roads, each a list of [x, y] points".into()),
    };
    let origin = match params.get("origin") {
        None | Some(Value::Null) => defaults.origin,
        Some(found) => {
            let v = super::ivec3(found, "origin")?;
            (v[0], v[1], v[2])
        }
    };
    let seed = match params.get("seed") {
        None | Some(Value::Null) => defaults.seed,
        Some(found) => found
            .as_u64()
            .ok_or("seed must be a whole number of at least 0")?,
    };
    let int = |key: &str, fallback: i32| -> Result<i32, String> {
        match params.get(key) {
            None | Some(Value::Null) => Ok(fallback),
            Some(found) => as_i32(found).ok_or_else(|| format!("{key} must be a whole number")),
        }
    };
    let spec = crate::tools::TerrainSpec {
        kind,
        origin,
        size: pair("size", defaults.size)?,
        height: int("height", defaults.height)?,
        feature: opt_f64(params, "feature")?.unwrap_or(defaults.feature),
        roughness: opt_f64(params, "roughness")?.unwrap_or(defaults.roughness),
        seed,
        water_level: int("waterLevel", defaults.water_level)?,
        depth: match params.get("depth") {
            None | Some(Value::Null) => None,
            Some(found) => Some(as_i32(found).ok_or("depth must be a whole number")?),
        },
        palette: slot("palette")?.unwrap_or(defaults.palette),
        soil: slot("soil")?,
        sand: slot("sand")?,
        rock: slot("rock")?,
        water: slot("water")?,
        road: slot("road")?,
        roads,
        road_width: opt_f64(params, "roadWidth")?.unwrap_or(defaults.road_width),
    };
    spec.check()?;
    Ok(spec)
}
