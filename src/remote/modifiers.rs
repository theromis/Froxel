//! MCP `set_modifiers`, `clear_modifiers`, and `get_modifiers`: an object's
//! non-destructive modifier stack (`state/modifiers.rs`). The stack is
//! written and read in one shape, so `get_modifiers` replies with arguments
//! `set_modifiers` takes back.

use serde_json::{json, Value};

use super::edit::object_arg;
use super::{opt_bool, opt_str};
use crate::state::modifiers::{Modifier, Op, Stack};
use crate::state::Session;

const AXES: [&str; 3] = ["x", "y", "z"];

fn modifier_arg(item: &Value, at: usize) -> Result<Modifier, String> {
    let fail = |what: &str| format!("modifiers[{at}]: {what}");
    if !item.is_object() {
        return Err(fail("each modifier is an object with a type"));
    }
    let enabled = opt_bool(item, "enabled")
        .map_err(|e| fail(&e))?
        .unwrap_or(true);
    let slot = |key: &str| -> Result<u8, String> {
        item.get(key)
            .and_then(Value::as_u64)
            .filter(|v| (1..=255).contains(v))
            .map(|v| v as u8)
            .ok_or_else(|| fail(&format!("{key} must be a palette slot 1..=255")))
    };
    let op = match opt_str(item, "type").map_err(|e| fail(&e))?.as_deref() {
        Some("mirror") => {
            let axis = match opt_str(item, "axis").map_err(|e| fail(&e))? {
                None => 0,
                Some(name) => AXES
                    .iter()
                    .position(|a| *a == name)
                    .ok_or_else(|| fail(&format!("axis must be x, y, or z, not {name}")))?
                    as u8,
            };
            let at = match item.get("at") {
                None | Some(Value::Null) => None,
                Some(v) => Some(
                    v.as_i64()
                        .filter(|v| (-1024..=1024).contains(v))
                        .ok_or_else(|| fail("at must be a cell edge -1024..=1024"))?
                        as i32,
                ),
            };
            Op::Mirror { axis, at }
        }
        Some("recolor") => Op::Recolor {
            from: slot("from")?,
            to: slot("to")?,
        },
        Some(other) => {
            return Err(fail(&format!(
                "type must be mirror or recolor, not {other}"
            )))
        }
        None => return Err(fail("type is required: mirror or recolor")),
    };
    Ok(Modifier { op, enabled })
}

fn modifier_json(modifier: &Modifier) -> Value {
    match modifier.op {
        Op::Mirror { axis, at } => {
            let mut out = json!({
                "type": "mirror",
                "enabled": modifier.enabled,
                "axis": AXES[usize::from(axis).min(2)],
            });
            if let Some(at) = at {
                out["at"] = json!(at);
            }
            out
        }
        Op::Recolor { from, to } => json!({
            "type": "recolor",
            "enabled": modifier.enabled,
            "from": from,
            "to": to,
        }),
    }
}

fn stack_json(stack: &Stack) -> Value {
    json!({
        "enabled": stack.enabled,
        "modifiers": stack.modifiers.iter().map(modifier_json).collect::<Vec<_>>(),
    })
}

/// The object, its name, voxel count, stack (or null) and its source's
/// voxel count, and whether its
/// voxels were edited since the stack ran.
fn reply(session: &Session, object: usize) -> Value {
    let o = &session.objects[object];
    json!({
        "object": object,
        "name": o.name,
        "voxels": o.cells.len(),
        "modifiers": o.modifiers.as_ref().map(stack_json),
        "sourceVoxels": o.modifiers.as_ref().map(|stack| stack.source.len()),
        "edited": session.modifiers_edited(object),
    })
}

pub(super) fn set(session: &mut Session, params: &Value) -> Result<Value, String> {
    let object = object_arg(session, params, "object")?.unwrap_or(session.selected);
    let enabled = opt_bool(params, "enabled")?.unwrap_or(true);
    let modifiers = params
        .get("modifiers")
        .and_then(Value::as_array)
        .ok_or("modifiers must be a list")?
        .iter()
        .enumerate()
        .map(|(at, item)| modifier_arg(item, at))
        .collect::<Result<Vec<_>, String>>()?;
    session.transaction(|doc| {
        if doc.objects[object].modifiers.is_none() {
            doc.add_modifier_stack(object)?;
        }
        doc.edit_modifiers(object, |stack| {
            stack.enabled = enabled;
            stack.modifiers = modifiers;
            Ok(())
        })
    })?;
    Ok(reply(session, object))
}

pub(super) fn clear(session: &mut Session, params: &Value) -> Result<Value, String> {
    let object = object_arg(session, params, "object")?.unwrap_or(session.selected);
    match opt_str(params, "keep")?.as_deref() {
        None | Some("result") => session.bake_modifiers(object)?,
        Some("source") => session.remove_modifier_stack(object)?,
        Some(other) => return Err(format!("keep must be result or source, not {other}")),
    }
    Ok(reply(session, object))
}

pub(super) fn get(session: &mut Session, params: &Value) -> Result<Value, String> {
    let object = object_arg(session, params, "object")?.unwrap_or(session.selected);
    Ok(reply(session, object))
}

#[cfg(test)]
#[path = "../../tests/modifiers_tool.rs"]
mod tests;
