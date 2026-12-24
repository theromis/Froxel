//! `render` sequences: `frames` and `turntable` write many PNGs in one call,
//! and `cells` traces the document's first N cells (a build-up video).
//!
//! Frame k is the still a single `render` call would write with the call's
//! arguments and frame k's overrides, pixel for pixel; the GPU device, its
//! uploaded scene, and the CPU tracer's world are opened or built once and
//! reused while the model stays the same.

use super::*;

/// The keys a `frames` item may override.
const FRAME_KEYS: &[&str] = &[
    "path",
    "yaw",
    "pitch",
    "view",
    "zoom",
    "distance",
    "margin",
    "target",
    "background",
    "seed",
    "frameNumber",
    "input",
    "cells",
];

/// The most frames one call writes.
const MAX_FRAMES: usize = 100_000;

pub(super) fn is_sequence(params: &Value) -> bool {
    ["frames", "turntable"]
        .iter()
        .any(|key| params.get(*key).is_some_and(|value| !value.is_null()))
}

/// The frame overrides of `frames`, or the yaws of `turntable`.
fn frame_items(params: &Value) -> Result<Vec<Map<String, Value>>, String> {
    let frames = params.get("frames").filter(|value| !value.is_null());
    let turntable = params.get("turntable").filter(|value| !value.is_null());
    match (frames, turntable) {
        (Some(_), Some(_)) => Err("pass frames or turntable, not both".into()),
        (Some(Value::Array(items)), None) => {
            if items.is_empty() {
                return Err("frames is empty".into());
            }
            if items.len() > MAX_FRAMES {
                return Err(format!("frames has over {MAX_FRAMES} items"));
            }
            items
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    let Value::Object(map) = item else {
                        return Err(format!("frame {index} is not an object"));
                    };
                    if let Some(key) = map.keys().find(|key| !FRAME_KEYS.contains(&key.as_str())) {
                        return Err(format!(
                            "frame {index} has no field `{key}`; a frame takes {}",
                            FRAME_KEYS.join(", ")
                        ));
                    }
                    Ok(map.clone())
                })
                .collect()
        }
        (Some(_), None) => Err("frames must be a list".into()),
        (None, Some(Value::Object(map))) => {
            if let Some(key) = map
                .keys()
                .find(|key| !matches!(key.as_str(), "from" | "to" | "count"))
            {
                return Err(format!(
                    "turntable has no field `{key}`; it takes from, to, count"
                ));
            }
            let number = |key: &str| -> Result<f64, String> {
                map.get(key)
                    .and_then(Value::as_f64)
                    .filter(|value| value.is_finite())
                    .ok_or_else(|| format!("turntable needs {key}, a number"))
            };
            let from = number("from")?;
            let to = number("to")?;
            let count = map
                .get("count")
                .and_then(Value::as_u64)
                .ok_or("turntable needs count, a whole number")? as usize;
            if count == 0 || count > MAX_FRAMES {
                return Err(format!("turntable count must be in 1..{MAX_FRAMES}"));
            }
            Ok((0..count)
                .map(|k| {
                    let yaw = from + (to - from) * k as f64 / count as f64;
                    let mut map = Map::new();
                    map.insert("yaw".into(), json!(yaw));
                    map
                })
                .collect())
        }
        (None, Some(_)) => Err("turntable must be {from, to, count}".into()),
        (None, None) => Ok(Vec::new()),
    }
}

/// `pattern` with its frame number placeholder (`%d`, `%4d`, or `%04d`)
/// replaced by `number`; `%%` is a percent sign. None without a placeholder.
pub(crate) fn frame_path(pattern: &str, number: usize) -> Option<String> {
    let mut out = String::with_capacity(pattern.len() + 8);
    let mut found = false;
    let mut chars = pattern.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '%' {
            out.push(ch);
            continue;
        }
        if chars.peek() == Some(&'%') {
            chars.next();
            out.push('%');
            continue;
        }
        let mut spec = String::new();
        while let Some(digit) = chars.peek().copied().filter(char::is_ascii_digit) {
            spec.push(digit);
            chars.next();
        }
        if chars.peek() == Some(&'d') {
            chars.next();
            let width: usize = spec.parse().unwrap_or(0);
            if spec.starts_with('0') {
                out.push_str(&format!("{number:0width$}"));
            } else {
                out.push_str(&format!("{number:width$}"));
            }
            found = true;
        } else {
            out.push('%');
            out.push_str(&spec);
        }
    }
    found.then_some(out)
}

/// Yaw and pitch in degrees a still with these arguments is drawn at.
fn still_angles(params: &Value) -> Result<(f64, f64), String> {
    let (yaw, pitch) = view_angles(params)?;
    Ok((yaw.unwrap_or(30.0), pitch.unwrap_or(25.0)))
}

/// The cells of the visible objects bottom up: by world z, then y, then x,
/// then object. `cells` keeps the first N of this order.
fn build_order(session: &Session) -> Vec<(usize, Cell)> {
    let mut order: Vec<((i32, i32, i32), usize, Cell)> = Vec::new();
    for (index, object) in session.objects.iter().enumerate() {
        if object.hidden {
            continue;
        }
        let (tx, ty, tz) = object.translation;
        for (cell, slot) in &object.cells {
            if *slot != 0 {
                order.push(((cell.2 + tz, cell.1 + ty, cell.0 + tx), index, *cell));
            }
        }
    }
    order.sort_unstable();
    order
        .into_iter()
        .map(|(_, index, cell)| (index, cell))
        .collect()
}

/// The `cells` argument: a count of cells, or None.
fn cells_count(value: Option<&Value>) -> Result<Option<usize>, String> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .map(|count| Some(count as usize))
            .ok_or_else(|| "cells must be a whole number of cells, 0 or more".into()),
    }
}

/// Run `render` on `session` cut to its first `count` cells in `order`,
/// framed on the whole model (or the call's target as it is on the whole
/// model), then put the cells back.
fn with_cells(
    session: &mut Session,
    count: usize,
    order: &[(usize, Cell)],
    params: &Value,
    cache: &mut RenderCache,
) -> Result<Value, String> {
    let framing = framing(session, params)?;
    let pose = match render_pose(params)? {
        Some(pose) => Some(session.checked_pose(pose)?),
        None => None,
    };
    let saved_pose = session.pose.clone();
    if let Some(pose) = pose {
        session.pose = pose;
    }
    let frame = target_frame(session, &framing.target);
    session.pose = saved_pose;
    let frame = frame?;
    let saved: Vec<crate::state::Cells> = session
        .objects
        .iter()
        .map(|object| object.cells.clone())
        .collect();
    let mut kept: Vec<HashMap<Cell, u8>> = vec![HashMap::new(); saved.len()];
    for (index, cell) in order.iter().take(count) {
        if let Some(slot) = saved[*index].get(cell) {
            kept[*index].insert(*cell, *slot);
        }
    }
    for (object, cells) in session.objects.iter_mut().zip(kept) {
        if !object.hidden {
            object.cells = cells.into();
        }
    }
    session.mesh_epoch = session.mesh_epoch.wrapping_add(1);
    let result = render_still(session, params, cache, Some(frame));
    for (object, cells) in session.objects.iter_mut().zip(saved) {
        object.cells = cells;
    }
    session.mesh_epoch = session.mesh_epoch.wrapping_add(1);
    result
}

/// A single still with a top-level `cells`.
pub(super) fn render_cells(session: &mut Session, params: &Value) -> Result<Value, String> {
    let count = cells_count(params.get("cells"))?.unwrap_or(usize::MAX);
    let order = build_order(session);
    with_cells(session, count, &order, params, &mut RenderCache::default())
}

/// `render` with `frames` or `turntable`: every frame in one call.
pub(super) fn render_sequence(session: &mut Session, params: &Value) -> Result<Value, String> {
    let started = crate::clock::Instant::now();
    if params.get("views").is_some_and(|views| !views.is_null()) {
        return Err("views and frames do not go together; give each frame its own angle".into());
    }
    let items = frame_items(params)?;
    let pattern = req_str(params, "path")?;
    if pattern.is_empty() {
        return Err("path is empty".into());
    }
    let Value::Object(mut base) = params.clone() else {
        return Err("render takes an object of arguments".into());
    };
    for key in ["frames", "turntable", "views"] {
        base.remove(key);
    }
    // A top-level view becomes its yaw and pitch, so a frame may override one.
    if opt_str(params, "view")?.is_some() {
        let (yaw, pitch) = still_angles(params)?;
        base.remove("view");
        base.insert("yaw".into(), json!(yaw));
        base.insert("pitch".into(), json!(pitch));
    }
    let guides: Vec<(&str, String)> = ["albedoPath", "normalPath"]
        .into_iter()
        .filter_map(|key| {
            opt_str(params, key)
                .transpose()
                .map(|value| value.map(|value| (key, value)))
        })
        .collect::<Result<_, _>>()?;
    for (key, guide) in &guides {
        if frame_path(guide, 0).is_none() {
            return Err(format!(
                "{key} needs a frame number like path, such as {key}/%04d.png"
            ));
        }
    }
    let mut cache = RenderCache::default();
    cache.write_in_background();
    let rendered = render_frames(session, &items, &base, &pattern, &guides, &mut cache);
    let written = cache.finish();
    let (files, first) = rendered?;
    written?;
    let seconds = started.elapsed().as_secs_f64();
    let mean_samples = files
        .iter()
        .filter_map(|file| file["meanSamples"].as_f64())
        .sum::<f64>()
        / files.len().max(1) as f64;
    Ok(json!({
        "path": pattern,
        "frames": files.len(),
        "width": first["width"],
        "height": first["height"],
        "samples": first["samples"],
        "framed": first["framed"],
        "denoiser": first["denoiser"],
        "meanSamples": (mean_samples * 100.0).round() / 100.0,
        "files": files,
        "seconds": (seconds * 1000.0).round() / 1000.0
    }))
}

/// Every frame of a sequence; the file list and the first frame's reply.
fn render_frames(
    session: &mut Session,
    items: &[Map<String, Value>],
    base: &Map<String, Value>,
    pattern: &str,
    guides: &[(&str, String)],
    cache: &mut RenderCache,
) -> Result<(Vec<Value>, Value), String> {
    // The last `input` file opened, and the cell order of each session.
    let mut loaded: Option<(String, Session)> = None;
    let mut orders: HashMap<Option<String>, Vec<(usize, Cell)>> = HashMap::new();
    let mut last_model: Option<(Option<String>, Option<usize>)> = None;
    let mut size: Option<(Value, Value)> = None;
    let mut first: Option<Value> = None;
    let mut files = Vec::with_capacity(items.len());
    let first_number = match base.get("frameNumber") {
        None => 0,
        Some(value) => value
            .as_i64()
            .filter(|number| (0..=i32::MAX as i64).contains(number))
            .ok_or("frameNumber is out of range")?,
    };
    for (index, item) in items.iter().enumerate() {
        let fail = |err: String| format!("frame {index}: {err}");
        let mut frame = base.clone();
        if item.contains_key("view") {
            frame.remove("yaw");
            frame.remove("pitch");
        }
        for key in [
            "view",
            "yaw",
            "pitch",
            "zoom",
            "distance",
            "margin",
            "target",
            "background",
            "seed",
            "frameNumber",
        ] {
            if let Some(value) = item.get(key) {
                frame.insert(key.into(), value.clone());
            }
        }
        // animatedSeed mixes in the frame's number: the call's frameNumber
        // plus its index, unless the item gives its own.
        if !item.contains_key("frameNumber") {
            frame.insert("frameNumber".into(), json!(first_number + index as i64));
        }
        let path = match item.get("path") {
            Some(Value::String(path)) if !path.is_empty() => path.clone(),
            Some(_) => return Err(fail("path must be a file name".into())),
            None => frame_path(pattern, index).ok_or_else(|| {
                format!(
                    "path needs a frame number such as out/%04d.png ({pattern}), or give every frame its own path"
                )
            })?,
        };
        frame.insert("path".into(), json!(path));
        for (key, guide) in guides {
            let file = frame_path(guide, index).expect("checked above");
            frame.insert((*key).into(), json!(file));
        }
        let cells = match item.get("cells") {
            Some(value) => cells_count(Some(value)).map_err(fail)?,
            None => cells_count(base.get("cells"))?,
        };
        frame.remove("cells");
        if let Some((width, height)) = &size {
            frame.insert("width".into(), width.clone());
            frame.insert("height".into(), height.clone());
        }
        let input = match item.get("input") {
            None | Some(Value::Null) => None,
            Some(Value::String(path)) if !path.is_empty() => Some(path.clone()),
            Some(_) => return Err(fail("input must be a .vox file name".into())),
        };
        let model = (input.clone(), cells);
        if last_model.as_ref() != Some(&model) {
            cache.model_changed();
            last_model = Some(model);
        }
        let frame = Value::Object(frame);
        let target: &mut Session = match &input {
            Some(path) => {
                if loaded.as_ref().is_none_or(|(open, _)| open != path) {
                    let mut file = Session::new();
                    file.read_vox(Path::new(path), false)
                        .map_err(|err| fail(format!("input {path}: {err}")))?;
                    orders.remove(&input);
                    loaded = Some((path.clone(), file));
                }
                &mut loaded.as_mut().expect("opened above").1
            }
            None => &mut *session,
        };
        let reply = match cells {
            None => render_still(target, &frame, cache, None),
            Some(count) => {
                let order = orders
                    .entry(input.clone())
                    .or_insert_with(|| build_order(target));
                with_cells(target, count, order, &frame, cache)
            }
        }
        .map_err(fail)?;
        if size.is_none() {
            size = Some((reply["width"].clone(), reply["height"].clone()));
        }
        let (yaw, pitch) = still_angles(&frame)?;
        files.push(json!({
            "path": path,
            "yaw": yaw,
            "pitch": pitch,
            "distance": reply["distance"],
            "meanSamples": reply["meanSamples"]
        }));
        first.get_or_insert(reply);
    }
    Ok((files, first.unwrap_or_default()))
}

#[cfg(test)]
#[path = "../../tests/render_sequence.rs"]
mod tests;
