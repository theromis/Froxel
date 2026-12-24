//! MCP `export_tileset`: objects as the tiles of a grid, for a Godot
//! GridMap's MeshLibrary or any engine's tile palette. One `.glb` with a
//! node per tile, each moved so its origin is the bottom centre (or the
//! centre, or the low corner) of its tile, with its collision boxes as
//! child nodes, and a `.tileset.json` manifest beside it.

use std::path::Path;

use serde_json::{json, Value};

use super::export::{profiled, write_mesh};
use super::{mesh_options, opt_str, req_str};
use crate::state::Session;

/// Where a tile's origin is, in its tile box.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Origin {
    BottomCenter,
    Center,
    Corner,
}

impl Origin {
    fn parse(text: Option<&str>) -> Result<Origin, String> {
        Ok(match text.unwrap_or("bottom_center") {
            "bottom_center" => Origin::BottomCenter,
            "center" => Origin::Center,
            "corner" => Origin::Corner,
            other => {
                return Err(format!(
                    "origin must be bottom_center, center, or corner, not `{other}`"
                ))
            }
        })
    }

    fn name(self) -> &'static str {
        match self {
            Origin::BottomCenter => "bottom_center",
            Origin::Center => "center",
            Origin::Corner => "corner",
        }
    }

    /// The origin in world cells (Z up) of a tile box from `min`, `size` cells.
    fn point(self, min: [i32; 3], size: [i32; 3]) -> [f64; 3] {
        let half = |axis: usize| f64::from(min[axis]) + f64::from(size[axis]) / 2.0;
        match self {
            Origin::BottomCenter => [half(0), half(1), f64::from(min[2])],
            Origin::Center => [half(0), half(1), half(2)],
            Origin::Corner => min.map(f64::from),
        }
    }
}

/// A Z-up world point in glTF's Y-up frame.
fn gltf_point(p: [f64; 3]) -> [f64; 3] {
    [p[0], p[2], -p[1]]
}

/// The objects to make tiles of: `objects` (names or indices), else every
/// shown object with cells.
fn picked(session: &Session, params: &Value) -> Result<Vec<usize>, String> {
    let Some(list) = params.get("objects").filter(|v| !v.is_null()) else {
        let all: Vec<usize> = (0..session.objects.len())
            .filter(|&i| !session.objects[i].hidden && !session.objects[i].cells.is_empty())
            .collect();
        return if all.is_empty() {
            Err("no shown object has cells to make a tile of".into())
        } else {
            Ok(all)
        };
    };
    let items = list
        .as_array()
        .filter(|items| !items.is_empty())
        .ok_or("objects must be a list of object names or indices")?;
    let mut out = Vec::new();
    for item in items {
        let index = match item {
            Value::String(name) => session
                .objects
                .iter()
                .position(|o| o.name == *name)
                .ok_or_else(|| format!("no object named `{name}`"))?,
            _ => item
                .as_u64()
                .map(|i| i as usize)
                .filter(|i| *i < session.objects.len())
                .ok_or_else(|| format!("objects: an index is 0..{}", session.objects.len()))?,
        };
        if session.objects[index].cells.is_empty() {
            return Err(format!("`{}` has no cells", session.objects[index].name));
        }
        if out.contains(&index) {
            return Err(format!("`{}` is listed twice", session.objects[index].name));
        }
        out.push(index);
    }
    Ok(out)
}

fn tile_size(params: &Value) -> Result<Option<[i32; 3]>, String> {
    let Some(found) = params.get("tileSize").filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let bad = "tileSize must be [x, y, z] whole cells, 1..=1024 each";
    let items = found.as_array().filter(|a| a.len() == 3).ok_or(bad)?;
    let mut out = [0; 3];
    for (axis, item) in items.iter().enumerate() {
        out[axis] = item
            .as_i64()
            .filter(|n| (1..=1024).contains(n))
            .ok_or(bad)? as i32;
    }
    Ok(Some(out))
}

pub(super) fn export_tileset(session: &Session, given: &Value) -> Result<Value, String> {
    let (params, profile, budget) = profiled(given)?;
    let params = &params;
    let path = req_str(params, "path")?;
    if !path.ends_with(".glb") {
        return Err(format!("path must end in .glb ({path})"));
    }
    if params
        .get("lod")
        .and_then(Value::as_u64)
        .is_some_and(|lod| lod > 1)
    {
        return Err("a tileset is exported at full detail; leave lod out".into());
    }
    if given.get("colorAtlas") == Some(&Value::Bool(true)) {
        return Err("colorAtlas needs one mesh and a tileset has one per tile; use the palette texture or vertexColors".into());
    }
    let mut notes = Vec::new();
    let mut options = mesh_options(params)?;
    if options.color_atlas {
        options.color_atlas = false;
        notes.push(
            "the profile's colorAtlas is off: a tileset has a mesh per tile, so it uses the palette texture",
        );
    }
    options.split_objects = true;
    // A tileset places each tile's node itself, at its origin.
    options.object_pivots = false;
    options.export_hidden = false;
    let origin = Origin::parse(opt_str(params, "origin")?.as_deref())?;
    let size_given = tile_size(params)?;
    let collision = match params.get("collision") {
        None | Some(Value::Null) | Some(Value::Bool(false)) => None,
        Some(Value::Bool(true)) => Some(json!({})),
        Some(Value::Object(map)) => {
            if map.contains_key("object") || map.contains_key("prefix") {
                return Err(
                    "collision takes collision_from_voxels options without object and prefix"
                        .into(),
                );
            }
            Some(Value::Object(map.clone()))
        }
        Some(_) => {
            return Err("collision must be true, false, or collision_from_voxels options".into())
        }
    };
    let indices = picked(session, params)?;
    let mut names: Vec<&str> = Vec::new();
    for &index in &indices {
        let name = session.objects[index].name.as_str();
        if names.contains(&name) {
            return Err(format!(
                "two tiles are named `{name}`; tile names must differ"
            ));
        }
        names.push(name);
    }

    // The tiles as a document of their own: the picked objects, shown, with
    // no rig, links, or modifiers, and only their collision boxes as markers.
    let mut tiles = Session::new();
    tiles.import_bytes(&session.vox_bytes()?)?;
    if tiles.objects.len() != session.objects.len() {
        return Err("tileset: the document's copy lost objects".into());
    }
    let mut kept = Vec::new();
    for (index, object) in std::mem::take(&mut tiles.objects).into_iter().enumerate() {
        if indices.contains(&index) {
            kept.push((index, object));
        }
    }
    kept.sort_by_key(|(index, _)| indices.iter().position(|i| i == index));
    tiles.objects = kept
        .into_iter()
        .map(|(_, mut object)| {
            object.hidden = false;
            object.bone = None;
            object.link = None;
            object.modifiers = None;
            object
        })
        .collect();
    tiles.select_object(0);
    tiles.skeleton = Default::default();
    tiles.clips.clear();
    tiles.markers.clear();

    let mut entries = Vec::new();
    for index in 0..tiles.objects.len() {
        let (min, max) = tiles.objects_bounds([index]).ok_or("a tile has no cells")?;
        let min = [min.0, min.1, min.2];
        let used = [max.0 - min[0] + 1, max.1 - min[1] + 1, max.2 - min[2] + 1];
        let size = match size_given {
            Some(size) => {
                if (0..3).any(|axis| used[axis] > size[axis]) {
                    return Err(format!(
                        "tile `{}` is {}x{}x{} cells, larger than tileSize {}x{}x{}",
                        tiles.objects[index].name,
                        used[0],
                        used[1],
                        used[2],
                        size[0],
                        size[1],
                        size[2]
                    ));
                }
                size
            }
            None => used,
        };
        let at = origin.point(min, size);
        if let Some(args) = &collision {
            let mut args = args.clone();
            args["object"] = json!(index);
            if let Some(args) = args.as_object() {
                crate::ops::check_tool_ranges("collision_from_voxels", args)?;
            }
            super::collision::collision_from_voxels(&mut tiles, &args)?;
        }
        entries.push((index, size, at));
    }

    // Export, then move each tile's node to its origin and its boxes under it.
    let staged = format!("{path}.tiles-{}.glb", crate::fs::run_id());
    let written = write_mesh(&tiles, &staged, &options, 1, 0.0);
    let bytes = crate::fs::read(&staged);
    let _ = crate::fs::remove_file(&staged);
    let written = written?;
    let bytes = bytes.map_err(|err| format!("Could not read {staged}: {err}"))?;
    let mut root = crate::export::gltf_json(&bytes)?;
    let scene = root["scene"].as_u64().unwrap_or(0) as usize;
    let mut manifest_tiles = Vec::new();
    let mut moved = Vec::new();
    for (index, size, at) in &entries {
        let name = tiles.objects[*index].name.clone();
        let offset = gltf_point(*at);
        let nodes = root["nodes"].as_array().ok_or("the glb has no nodes")?;
        let node = nodes
            .iter()
            .position(|n| n["name"] == name.as_str() && !n["mesh"].is_null())
            .ok_or_else(|| format!("tile `{name}` has no mesh node in the glb"))?;
        let mut children = Vec::new();
        let mut boxes = Vec::new();
        for (marker, entry) in nodes.iter().enumerate() {
            if entry["extras"]["froxel"]["object"] != name.as_str() {
                continue;
            }
            children.push(marker);
            let local = |key: &str| -> Value {
                let p = &entry["extras"]["froxel"][key];
                json!([
                    p[0].as_f64().unwrap_or(0.0) - offset[0],
                    p[1].as_f64().unwrap_or(0.0) - offset[1],
                    p[2].as_f64().unwrap_or(0.0) - offset[2],
                ])
            };
            boxes.push(json!({
                "name": entry["name"],
                "min": local("min"),
                "max": local("max"),
                "size": entry["extras"]["froxel"]["size"],
            }));
        }
        for &marker in &children {
            for key in ["min", "max"] {
                let p = root["nodes"][marker]["extras"]["froxel"][key].clone();
                if p.is_array() {
                    root["nodes"][marker]["extras"]["froxel"][key] = json!([
                        p[0].as_f64().unwrap_or(0.0) - offset[0],
                        p[1].as_f64().unwrap_or(0.0) - offset[1],
                        p[2].as_f64().unwrap_or(0.0) - offset[2],
                    ]);
                }
            }
        }
        root["nodes"][node]["translation"] = json!([-offset[0], -offset[1], -offset[2]]);
        if !children.is_empty() {
            root["nodes"][node]["children"] = json!(children);
        }
        moved.extend(children);
        root["nodes"][node]["extras"] = json!({"froxel": {"kind": "tile", "size": size}});
        manifest_tiles.push(json!({
            "name": name,
            "node": node,
            "size": size,
            "origin": at,
            "collision": boxes,
        }));
    }
    // The boxes now hang under their tiles, not under the scene, and the
    // scene's marker list would name world places that moved: drop both.
    if let Some(roots) = root["scenes"][scene]["nodes"].as_array_mut() {
        roots.retain(|n| !moved.contains(&(n.as_u64().unwrap_or(u64::MAX) as usize)));
    }
    if let Some(extras) = root["scenes"][scene].as_object_mut() {
        extras.remove("extras");
    }
    let bytes = crate::export::with_gltf_json(&bytes, &root)?;
    let report = match &budget {
        Some(budget) if !budget.is_empty() => {
            let report = budget.check(&bytes)?;
            if budget.strict && report["ok"] == false {
                let over = crate::export::profile::summary(&report).unwrap_or_default();
                return Err(format!(
                    "{path}: {over}; the budget is strict, so nothing was written"
                ));
            }
            Some(report)
        }
        _ => None,
    };
    let file = Path::new(&path);
    crate::state::create_parent(file)?;
    crate::state::storage::replace(file, &bytes)
        .map_err(|err| format!("Could not write {path}: {err}"))?;
    let manifest_path = file.with_extension("tileset.json");
    let manifest = json!({
        "glb": file.file_name().map(|n| n.to_string_lossy().into_owned()),
        "units": "one glTF unit per voxel, Y up",
        "origin": origin.name(),
        "tileSize": size_given,
        "tiles": manifest_tiles,
    });
    let text = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    crate::state::storage::replace(&manifest_path, format!("{text}\n").as_bytes())
        .map_err(|err| format!("Could not write {}: {err}", manifest_path.display()))?;
    let mut reply = json!({
        "path": path,
        "manifest": manifest_path.to_string_lossy(),
        "origin": origin.name(),
        "tiles": manifest["tiles"],
        "quads": written["quads"],
        "triangles": crate::export::glb_triangles(&bytes)?,
        "bytes": bytes.len(),
    });
    if let Some(profile) = profile {
        reply["profile"] = json!(profile.name);
    }
    if let Some(report) = report {
        reply["budget"] = report;
    }
    if !notes.is_empty() {
        reply["notes"] = json!(notes);
    }
    Ok(reply)
}

#[cfg(test)]
#[path = "../../tests/tileset.rs"]
mod tests;
