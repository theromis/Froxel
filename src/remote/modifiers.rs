//! MCP `set_modifiers`, `clear_modifiers`, and `get_modifiers`: an object's
//! non-destructive modifier stack (`state/modifiers.rs`). The stack is
//! written and read in one shape, so `get_modifiers` replies with arguments
//! `set_modifiers` takes back.

use serde_json::{json, Value};

use super::edit::object_arg;
use super::{opt_bool, opt_str};
use crate::state::modifiers::{Modifier, Op, Stack, MAX_ARRAY, MAX_MODIFIERS};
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
        Some("array") => {
            let count = item
                .get("count")
                .and_then(Value::as_u64)
                .filter(|v| (2..=u64::from(MAX_ARRAY)).contains(v))
                .ok_or_else(|| fail(&format!("count must be 2..={MAX_ARRAY}")))?
                as u16;
            let offset = item
                .get("offset")
                .and_then(Value::as_array)
                .filter(|v| v.len() == 3)
                .and_then(|v| {
                    v.iter()
                        .map(|n| n.as_i64().filter(|n| n.abs() <= 1024).map(|n| n as i32))
                        .collect::<Option<Vec<_>>>()
                })
                .ok_or_else(|| fail("offset must be [x, y, z] cells, each -1024..=1024"))?;
            Op::Array {
                count,
                offset: [offset[0], offset[1], offset[2]],
            }
        }
        Some("bevel") => Op::Bevel {
            size: whole(item, "size", 1, 1, 4).map_err(|e| fail(&e))? as u8,
        },
        Some("noise") => Op::Noise {
            amplitude: number(item, "amplitude", 2.0, 0.5, 32.0).map_err(|e| fail(&e))?,
            scale: number(item, "scale", 8.0, 1.0, 512.0).map_err(|e| fail(&e))?,
            seed: whole(item, "seed", 0, 0, i64::from(u32::MAX)).map_err(|e| fail(&e))? as u32,
        },
        Some("smooth") => Op::Smooth {
            iterations: whole(item, "iterations", 1, 1, 8).map_err(|e| fail(&e))? as u8,
            fill_at: whole(item, "fillAt", 17, 1, 27).map_err(|e| fail(&e))? as u8,
            remove_at: whole(item, "removeAt", 9, -1, 25).map_err(|e| fail(&e))? as i8,
        },
        Some(other) => {
            return Err(fail(&format!(
                "type must be mirror, recolor, array, bevel, noise, or smooth, not {other}"
            )))
        }
        None => return Err(fail("type is required")),
    };
    Ok(Modifier { op, enabled })
}

/// A whole number `key` in `min..=max`, `default` when absent.
fn whole(item: &Value, key: &str, default: i64, min: i64, max: i64) -> Result<i64, String> {
    match item.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v
            .as_i64()
            .filter(|v| (min..=max).contains(v))
            .ok_or_else(|| format!("{key} must be a whole number {min}..={max}")),
    }
}

/// A number `key` in `min..=max`, `default` when absent.
fn number(item: &Value, key: &str, default: f32, min: f32, max: f32) -> Result<f32, String> {
    match item.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v
            .as_f64()
            .map(|v| v as f32)
            .filter(|v| (min..=max).contains(v))
            .ok_or_else(|| format!("{key} must be a number {min}..={max}")),
    }
}

/// A number as written (0.1, not the f32 widened to 0.100000001).
fn short(v: f32) -> f64 {
    v.to_string().parse().unwrap_or(f64::from(v))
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
        Op::Array { count, offset } => json!({
            "type": "array",
            "enabled": modifier.enabled,
            "count": count,
            "offset": offset,
        }),
        Op::Bevel { size } => json!({"type": "bevel", "enabled": modifier.enabled, "size": size}),
        Op::Noise {
            amplitude,
            scale,
            seed,
        } => json!({
            "type": "noise",
            "enabled": modifier.enabled,
            "amplitude": short(amplitude),
            "scale": short(scale),
            "seed": seed,
        }),
        Op::Smooth {
            iterations,
            fill_at,
            remove_at,
        } => json!({
            "type": "smooth",
            "enabled": modifier.enabled,
            "iterations": iterations,
            "fillAt": fill_at,
            "removeAt": remove_at,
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
    let list = params
        .get("modifiers")
        .and_then(Value::as_array)
        .ok_or("modifiers must be a list")?;
    if list.len() > MAX_MODIFIERS {
        return Err(format!(
            "modifiers holds at most {MAX_MODIFIERS} entries, not {}",
            list.len()
        ));
    }
    let modifiers = list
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
