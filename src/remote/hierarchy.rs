//! MCP `set_parent`, `group_objects`, `ungroup`, and `snap_object`: the
//! scene hierarchy and snapping (`state/hierarchy.rs`, `docs/scenes.md`).

use serde_json::{json, Value};

use super::edit::object_arg;
use super::opt_str;
use crate::state::Session;

/// An object's place in the tree: its parent and children, by name.
fn tree_json(session: &Session, index: usize) -> Value {
    let object = &session.objects[index];
    let parents = session.parent_indices();
    let children: Vec<Value> = parents
        .iter()
        .enumerate()
        .filter(|(_, parent)| **parent == Some(index))
        .map(|(child, _)| json!(session.objects[child].name))
        .collect();
    json!({
        "object": index,
        "name": object.name,
        "parent": object.parent,
        "children": children,
        "position": [object.translation.0, object.translation.1, object.translation.2],
    })
}

fn active_or(session: &Session, params: &Value) -> Result<usize, String> {
    Ok(object_arg(session, params, "object")?.unwrap_or(session.selected))
}

pub(super) fn set_parent(session: &mut Session, params: &Value) -> Result<Value, String> {
    let object = active_or(session, params)?;
    if params.get("parent").is_none() {
        return Err("set_parent needs parent (an object index or name, or null)".into());
    }
    let parent = object_arg(session, params, "parent")?;
    session.set_parent(object, parent)?;
    Ok(tree_json(session, object))
}

pub(super) fn group(session: &mut Session, params: &Value) -> Result<Value, String> {
    let members = match params.get("objects").filter(|v| !v.is_null()) {
        Some(Value::Array(list)) => list
            .iter()
            .map(|item| {
                object_arg(session, &json!({ "objects": item }), "objects")?
                    .ok_or_else(|| "objects holds object indices or names".to_string())
            })
            .collect::<Result<Vec<_>, String>>()?,
        Some(_) => return Err("objects must be a list of object indices or names".into()),
        None if session.object_selection.is_empty() => vec![session.selected],
        None => session.object_selection.clone(),
    };
    let name = opt_str(params, "name")?;
    let group = session.group_objects(&members, name.as_deref())?;
    Ok(tree_json(session, group))
}

pub(super) fn ungroup(session: &mut Session, params: &Value) -> Result<Value, String> {
    let object = active_or(session, params)?;
    let name = session.objects[object].name.clone();
    let children: Vec<Value> = tree_json(session, object)["children"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let removed = session.ungroup(object)?;
    Ok(json!({
        "name": name,
        "removed": removed,
        "children": children,
    }))
}

pub(super) fn snap(session: &mut Session, params: &Value) -> Result<Value, String> {
    let connector = opt_str(params, "connector")?;
    let to = opt_str(params, "to")?;
    let grid = params.get("grid").filter(|v| !v.is_null());
    let (object, delta, opposed) = match (grid, connector, to) {
        (Some(grid), None, None) => {
            let object = active_or(session, params)?;
            let grid = grid
                .as_i64()
                .filter(|g| (1..=crate::state::hierarchy::MAX_GRID as i64).contains(g))
                .ok_or_else(|| {
                    format!(
                        "grid must be a whole number of cells 1..={}",
                        crate::state::hierarchy::MAX_GRID
                    )
                })?;
            let delta = session.snap_to_grid(object, grid as i32)?;
            (object, delta, None)
        }
        (None, Some(connector), Some(to)) => {
            if params.get("object").is_some_and(|v| !v.is_null()) {
                return Err(
                    "a connector snap moves the connector's own object; leave object out".into(),
                );
            }
            let (object, delta, opposed) = session.snap_connector(&connector, &to)?;
            (object, delta, Some(opposed))
        }
        _ => {
            return Err("snap_object takes grid, or connector and to".into());
        }
    };
    let mut reply = tree_json(session, object);
    reply["moved"] = json!([delta.0, delta.1, delta.2]);
    if let Some(opposed) = opposed {
        reply["opposed"] = json!(opposed);
    }
    Ok(reply)
}
