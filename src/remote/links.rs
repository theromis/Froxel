//! MCP `instance_object`, `set_instance`, `make_independent`, and
//! `list_templates`: linked instances (`state/links.rs`, `docs/scenes.md`).

use serde_json::{json, Value};

use super::edit::object_arg;
use super::{opt_bool, opt_str};
use crate::state::links::MAX_PLACEMENTS;
use crate::state::Session;

/// An object's link as the replies show it: the template, the pose, the
/// recolor override, and every instance of the template. Null fields for
/// an object that is not linked.
pub(crate) fn link_json(session: &Session, index: usize) -> Value {
    let object = &session.objects[index];
    let Some(link) = &object.link else {
        return json!({
            "object": index,
            "name": object.name,
            "template": Value::Null,
        });
    };
    let instances: Vec<Value> = session
        .instances_of(&link.template.id)
        .into_iter()
        .map(|i| json!(session.objects[i].name))
        .collect();
    json!({
        "object": index,
        "name": object.name,
        "template": {
            "id": link.template.id,
            "name": link.template.name,
            "voxels": link.template.cells.len(),
        },
        "turn": link.rot,
        "recolor": link
            .recolor
            .iter()
            .map(|(from, to)| json!({"from": from, "to": to}))
            .collect::<Vec<_>>(),
        "instances": instances,
    })
}

fn positions_arg(params: &Value) -> Result<Vec<(i32, i32, i32)>, String> {
    let list = params
        .get("positions")
        .and_then(Value::as_array)
        .ok_or("positions must be a list of [x, y, z] world cells")?;
    if list.is_empty() || list.len() > MAX_PLACEMENTS {
        return Err(format!("positions holds 1..={MAX_PLACEMENTS} places"));
    }
    list.iter()
        .enumerate()
        .map(|(at, item)| {
            let values = item
                .as_array()
                .filter(|v| v.len() == 3)
                .and_then(|v| {
                    v.iter()
                        .map(|n| {
                            n.as_i64()
                                .filter(|n| (-1024..=1023).contains(n))
                                .map(|n| n as i32)
                        })
                        .collect::<Option<Vec<_>>>()
                })
                .ok_or_else(|| {
                    format!("positions[{at}] must be [x, y, z] whole cells, each -1024..=1023")
                })?;
            Ok((values[0], values[1], values[2]))
        })
        .collect()
}

pub(super) fn instance(session: &mut Session, params: &Value) -> Result<Value, String> {
    let object = object_arg(session, params, "object")?.unwrap_or(session.selected);
    let positions = positions_arg(params)?;
    let make_active = opt_bool(params, "makeActive")?.unwrap_or(false);
    let made = session.instance_object(object, &positions, make_active)?;
    let mut reply = link_json(session, object);
    reply["created"] = json!(made
        .iter()
        .map(|&i| json!({
            "object": i,
            "name": session.objects[i].name,
            "position": [
                session.objects[i].translation.0,
                session.objects[i].translation.1,
                session.objects[i].translation.2,
            ],
        }))
        .collect::<Vec<_>>());
    Ok(reply)
}

fn recolor_arg(params: &Value) -> Result<Option<Vec<(u8, u8)>>, String> {
    let Some(list) = params.get("recolor").filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let list = list
        .as_array()
        .ok_or("recolor must be a list of {from, to} slot pairs")?;
    list.iter()
        .enumerate()
        .map(|(at, item)| {
            let map = item
                .as_object()
                .ok_or_else(|| format!("recolor[{at}] must be {{from, to}}"))?;
            crate::ops::check_item_keys(&format!("recolor[{at}]"), map, &["from", "to"])?;
            let slot = |key: &str| {
                item.get(key)
                    .and_then(Value::as_u64)
                    .filter(|v| (1..=255).contains(v))
                    .map(|v| v as u8)
                    .ok_or_else(|| format!("recolor[{at}].{key} must be a palette slot 1..=255"))
            };
            Ok((slot("from")?, slot("to")?))
        })
        .collect::<Result<Vec<_>, String>>()
        .map(Some)
}

pub(super) fn set(session: &mut Session, params: &Value) -> Result<Value, String> {
    let object = object_arg(session, params, "object")?.unwrap_or(session.selected);
    let recolor = recolor_arg(params)?;
    let name = opt_str(params, "templateName")?;
    if recolor.is_none() && name.is_none() {
        return Err("set_instance needs recolor or templateName".into());
    }
    session.set_instance(object, recolor, name.as_deref())?;
    Ok(link_json(session, object))
}

pub(super) fn independent(session: &mut Session, params: &Value) -> Result<Value, String> {
    let object = object_arg(session, params, "object")?.unwrap_or(session.selected);
    let changed = session.make_independent(object)?;
    let mut reply = link_json(session, object);
    reply["changed"] = json!(changed);
    Ok(reply)
}

pub(super) fn list(session: &mut Session, _params: &Value) -> Result<Value, String> {
    let templates: Vec<Value> = session
        .templates()
        .into_iter()
        .map(|(template, members)| {
            json!({
                "id": template.id,
                "name": template.name,
                "voxels": template.cells.len(),
                "instances": members
                    .iter()
                    .map(|&i| json!({"object": i, "name": session.objects[i].name}))
                    .collect::<Vec<_>>(),
            })
        })
        .collect();
    Ok(json!({ "templates": templates }))
}
