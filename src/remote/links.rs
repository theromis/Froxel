//! MCP `instance_object`, `set_instance`, `make_independent`, and
//! `list_templates`: linked instances (`state/links.rs`, `docs/scenes.md`).

use serde_json::{json, Value};

use super::edit::object_arg;
use super::{opt_bool, opt_str};
use crate::state::links::MAX_PLACEMENTS;
use crate::state::scatter::ScatterSpec;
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
        "scale": link.scale,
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

/// MCP `scatter_instances`: seeded linked copies in a world box
/// (`state/scatter.rs`). `previewOnly` replies with the placements and
/// changes nothing.
pub(super) fn scatter(session: &mut Session, params: &Value) -> Result<Value, String> {
    let object = object_arg(session, params, "object")?.unwrap_or(session.selected);
    if object >= session.objects.len() {
        return Err(format!("object index {object} is out of range"));
    }
    let spec = scatter_spec(session, object, params)?;
    let make_active = opt_bool(params, "makeActive")?.unwrap_or(false);
    let preview = opt_bool(params, "previewOnly")?.unwrap_or(false);
    let plan = session.scatter_plan(object, &spec)?;
    let placements: Vec<Value> = plan
        .iter()
        .map(|p| {
            json!({
                "base": [p.base.0, p.base.1, p.base.2],
                "rotation": p.turns * 90,
                "scale": p.scale,
            })
        })
        .collect();
    let mut reply = if preview {
        json!({"object": object, "name": session.objects[object].name})
    } else {
        let made = session.scatter_instances(object, &spec, make_active)?;
        let mut reply = link_json(session, object);
        reply["created"] = json!(made
            .iter()
            .map(|&i| json!({"object": i, "name": session.objects[i].name}))
            .collect::<Vec<_>>());
        reply
    };
    reply["requested"] = json!(spec.count);
    reply["placed"] = json!(plan.len());
    reply["seed"] = json!(spec.seed);
    reply["placements"] = json!(placements);
    Ok(reply)
}

/// The scatter arguments, with the box defaulting to 16 cells around the
/// object's base in X and Y, at its base height.
pub(crate) fn scatter_spec(
    session: &Session,
    object: usize,
    params: &Value,
) -> Result<ScatterSpec, String> {
    let defaults = ScatterSpec::default();
    let around = session.scatter_box(object);
    let min = super::opt_ivec3(params, "min")?.map_or(around.0, |v| (v[0], v[1], v[2]));
    let max = super::opt_ivec3(params, "max")?.map_or(around.1, |v| (v[0], v[1], v[2]));
    let count = super::opt_i32_or(params, "count", defaults.count as i32)?;
    if count < 1 || count as usize > MAX_PLACEMENTS {
        return Err(format!("count is 1..={MAX_PLACEMENTS}"));
    }
    let pair = |key: &str, fallback: (i32, i32)| -> Result<(i32, i32), String> {
        match params.get(key) {
            None | Some(Value::Null) => Ok(fallback),
            Some(found) => {
                let items = found
                    .as_array()
                    .filter(|v| v.len() == 2)
                    .and_then(|v| v.iter().map(super::as_i32).collect::<Option<Vec<_>>>())
                    .ok_or_else(|| format!("{key} must be [min, max] whole numbers"))?;
                Ok((items[0], items[1]))
            }
        }
    };
    let seed = match params.get("seed") {
        None | Some(Value::Null) => defaults.seed,
        Some(found) => found
            .as_u64()
            .ok_or("seed must be a whole number of at least 0")?,
    };
    Ok(ScatterSpec {
        count: count as usize,
        min,
        max,
        spacing: super::opt_f64(params, "spacing")?.unwrap_or(defaults.spacing),
        scale: pair("scale", defaults.scale)?,
        rotation: pair("rotation", defaults.rotation)?,
        seed,
        surface: object_arg(session, params, "surface")?,
        avoid: match params.get("avoidSlots") {
            None | Some(Value::Null) => Vec::new(),
            Some(found) => found
                .as_array()
                .and_then(|items| {
                    items
                        .iter()
                        .map(|v| {
                            v.as_u64()
                                .filter(|n| (1..=255).contains(n))
                                .map(|n| n as u8)
                        })
                        .collect::<Option<Vec<_>>>()
                })
                .ok_or("avoidSlots must be palette indices 1..=255")?,
        },
    })
}
