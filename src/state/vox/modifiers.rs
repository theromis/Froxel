//! The `MVMD` chunk: each object's modifier stack (`state/modifiers.rs`), by
//! the id of the object's transform node (`nTRN`), as `MVRG` binds bones.
//! Other readers skip the chunk and see the result voxels.
//!
//! Version 2 body: version, object count, then per object its transform
//! node id (i32), then the version 1 record. Version 1 keyed a stack by the
//! object's name alone: it is still read, and a name two objects share binds
//! to neither, with a warning, since either could be the owner.
//!
//! Version 1 record, after version and object count: its name, whether
//! it has a local minimum and that minimum (XYZI rebases local cells to the
//! SIZE corner, so reopening shifts the source and planes by the same
//! amount; an object whose result is empty is written as its empty box and
//! records the box's minimum), whether the stack is on, the source cell count and cells
//! (x, y, z as i32, slot), and the modifiers: kind (0 mirror, 1 recolor,
//! 2 array, 3 bevel, 4 noise, 5 smooth), enabled, then for a mirror its
//! axis, whether it has a plane and the plane (i32); for a recolor its from
//! and to slots; for an array its count (u16) and offset (3 i32); for a
//! bevel its size; for noise its amplitude and scale (f32) and seed (u32);
//! for smooth its iterations, fill at, and remove at (i8).

use super::*;
use crate::state::modifiers::{Modifier, Op, StoredStack, MAX_MODIFIERS};

pub(crate) const MVMD_VERSION: u32 = 2;
const MAX_SOURCE: usize = 1 << 24;
const MAX_OBJECTS: usize = 65_536;

/// The chunk for `objects`, each with the transform node it was written as
/// (`trns`, `None` for an object the file leaves out).
/// Refused when a stack holds more than the reader takes, so a save never
/// writes a file that will not open, and when an object with a stack was
/// not written as a transform node: its stack and source would be lost.
pub(crate) fn encode(objects: &[Volume], trns: &[Option<i32>]) -> Result<Option<Vec<u8>>, String> {
    let mut kept: Vec<(&Volume, i32)> = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        if object.modifiers.is_none() {
            continue;
        }
        let Some(trn) = trns.get(index).copied().flatten() else {
            return Err(tr_fmt!(
                "`{0}` has a modifier stack but no model in the file; the save was stopped so the stack is not lost.",
                object.name
            ));
        };
        kept.push((object, trn));
    }
    if kept.is_empty() {
        return Ok(None);
    }
    if kept.len() > MAX_OBJECTS {
        return Err(tr_fmt!(
            "Only {0} objects with modifier stacks can be saved.",
            MAX_OBJECTS
        ));
    }
    for (object, _) in &kept {
        let stack = object.modifiers.as_ref().expect("kept");
        if stack.modifiers.len() > MAX_MODIFIERS {
            return Err(tr_fmt!(
                "`{0}` has {1} modifiers; a saved stack holds at most {2}.",
                object.name,
                stack.modifiers.len(),
                MAX_MODIFIERS
            ));
        }
        if stack.source.len() > MAX_SOURCE {
            return Err(tr_fmt!(
                "`{0}` has a modifier source of {1} voxels; a saved one holds at most {2}.",
                object.name,
                stack.source.len(),
                MAX_SOURCE
            ));
        }
    }
    let mut body = Vec::new();
    push_u32(&mut body, MVMD_VERSION);
    push_u32(&mut body, kept.len() as u32);
    for (object, trn) in kept {
        let stack = object.modifiers.as_ref().expect("kept");
        body.extend_from_slice(&trn.to_le_bytes());
        push_u32(&mut body, object.name.len() as u32);
        body.extend_from_slice(object.name.as_bytes());
        // An object with an empty result is written as its empty box: the
        // box's minimum is what reopening rebases.
        let local_min = occupied_bounds(&object.cells)
            .map(|(min, _)| min)
            .or_else(|| model_box(object).map(|(min, _)| min));
        match local_min {
            Some(min) => {
                body.push(1);
                for v in [min.0, min.1, min.2] {
                    body.extend_from_slice(&v.to_le_bytes());
                }
            }
            None => body.push(0),
        }
        body.push(u8::from(stack.enabled));
        let mut source: Vec<(Cell, u8)> = stack.source.iter().map(|(c, s)| (*c, *s)).collect();
        source.sort_unstable();
        push_u32(&mut body, source.len() as u32);
        for (c, slot) in source {
            for v in [c.0, c.1, c.2] {
                body.extend_from_slice(&v.to_le_bytes());
            }
            body.push(slot);
        }
        push_u32(&mut body, stack.modifiers.len() as u32);
        for modifier in &stack.modifiers {
            match modifier.op {
                Op::Mirror { axis, at } => {
                    body.extend_from_slice(&[0, u8::from(modifier.enabled), axis]);
                    body.push(u8::from(at.is_some()));
                    body.extend_from_slice(&at.unwrap_or(0).to_le_bytes());
                }
                Op::Recolor { from, to } => {
                    body.extend_from_slice(&[1, u8::from(modifier.enabled), from, to]);
                }
                Op::Array { count, offset } => {
                    body.extend_from_slice(&[2, u8::from(modifier.enabled)]);
                    body.extend_from_slice(&count.to_le_bytes());
                    for v in offset {
                        body.extend_from_slice(&v.to_le_bytes());
                    }
                }
                Op::Bevel { size } => {
                    body.extend_from_slice(&[3, u8::from(modifier.enabled), size])
                }
                Op::Noise {
                    amplitude,
                    scale,
                    seed,
                } => {
                    body.extend_from_slice(&[4, u8::from(modifier.enabled)]);
                    body.extend_from_slice(&amplitude.to_le_bytes());
                    body.extend_from_slice(&scale.to_le_bytes());
                    body.extend_from_slice(&seed.to_le_bytes());
                }
                Op::Smooth {
                    iterations,
                    fill_at,
                    remove_at,
                } => body.extend_from_slice(&[
                    5,
                    u8::from(modifier.enabled),
                    iterations,
                    fill_at,
                    remove_at as u8,
                ]),
            }
        }
    }
    Ok(Some(body))
}

fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn take<'a>(body: &'a [u8], at: &mut usize, n: usize) -> Result<&'a [u8], String> {
    let slice = body
        .get(*at..*at + n)
        .ok_or_else(|| "MVMD chunk ends early".to_string())?;
    *at += n;
    Ok(slice)
}

fn read_u32(body: &[u8], at: &mut usize) -> Result<u32, String> {
    Ok(u32::from_le_bytes(take(body, at, 4)?.try_into().unwrap()))
}

fn read_i32(body: &[u8], at: &mut usize) -> Result<i32, String> {
    Ok(i32::from_le_bytes(take(body, at, 4)?.try_into().unwrap()))
}

fn read_flag(body: &[u8], at: &mut usize, what: &str) -> Result<bool, String> {
    match take(body, at, 1)?[0] {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(format!("MVMD {what} is not 0 or 1")),
    }
}

pub(crate) struct Stored {
    /// The owner's transform node; `None` in version 1.
    trn: Option<i32>,
    name: String,
    local_min: Option<Cell>,
    stack: StoredStack,
}

pub(crate) fn decode(body: &[u8]) -> Result<Vec<Stored>, String> {
    let mut at = 0usize;
    let version = read_u32(body, &mut at)?;
    if !(1..=MVMD_VERSION).contains(&version) {
        return Err(format!("MVMD version {version} is not supported"));
    }
    let count = read_u32(body, &mut at)? as usize;
    if count > MAX_OBJECTS {
        return Err("MVMD has too many objects".into());
    }
    let mut out = Vec::with_capacity(count.min(1024));
    for _ in 0..count {
        let trn = if version >= 2 {
            Some(read_i32(body, &mut at)?)
        } else {
            None
        };
        let len = read_u32(body, &mut at)? as usize;
        let name = String::from_utf8(take(body, &mut at, len)?.to_vec())
            .map_err(|_| "MVMD name is not UTF-8".to_string())?;
        let local_min = if read_flag(body, &mut at, "minimum flag")? {
            Some((
                read_i32(body, &mut at)?,
                read_i32(body, &mut at)?,
                read_i32(body, &mut at)?,
            ))
        } else {
            None
        };
        let enabled = read_flag(body, &mut at, "stack flag")?;
        let cells = read_u32(body, &mut at)? as usize;
        if cells > MAX_SOURCE || cells * 13 > body.len() - at.min(body.len()) {
            return Err("MVMD source does not fit the chunk".into());
        }
        let mut source = HashMap::with_capacity(cells);
        for _ in 0..cells {
            let c = (
                read_i32(body, &mut at)?,
                read_i32(body, &mut at)?,
                read_i32(body, &mut at)?,
            );
            let slot = take(body, &mut at, 1)?[0];
            if slot == 0 {
                return Err("MVMD source cell has slot 0".into());
            }
            source.insert(c, slot);
        }
        let count = read_u32(body, &mut at)? as usize;
        if count > MAX_MODIFIERS {
            return Err("MVMD has too many modifiers".into());
        }
        let mut modifiers = Vec::with_capacity(count);
        for _ in 0..count {
            let kind = take(body, &mut at, 1)?[0];
            let enabled = read_flag(body, &mut at, "modifier flag")?;
            let op = match kind {
                0 => {
                    let axis = take(body, &mut at, 1)?[0];
                    let has = read_flag(body, &mut at, "plane flag")?;
                    let plane = read_i32(body, &mut at)?;
                    Op::Mirror {
                        axis,
                        at: has.then_some(plane),
                    }
                }
                1 => {
                    let pair = take(body, &mut at, 2)?;
                    Op::Recolor {
                        from: pair[0],
                        to: pair[1],
                    }
                }
                2 => {
                    let count = u16::from_le_bytes(take(body, &mut at, 2)?.try_into().unwrap());
                    Op::Array {
                        count,
                        offset: [
                            read_i32(body, &mut at)?,
                            read_i32(body, &mut at)?,
                            read_i32(body, &mut at)?,
                        ],
                    }
                }
                3 => Op::Bevel {
                    size: take(body, &mut at, 1)?[0],
                },
                4 => {
                    let amplitude = f32::from_bits(read_u32(body, &mut at)?);
                    let scale = f32::from_bits(read_u32(body, &mut at)?);
                    Op::Noise {
                        amplitude,
                        scale,
                        seed: read_u32(body, &mut at)?,
                    }
                }
                5 => {
                    let v = take(body, &mut at, 3)?;
                    Op::Smooth {
                        iterations: v[0],
                        fill_at: v[1],
                        remove_at: v[2] as i8,
                    }
                }
                other => return Err(format!("MVMD modifier kind {other} is not supported")),
            };
            modifiers.push(Modifier { op, enabled });
        }
        out.push(Stored {
            trn,
            name,
            local_min,
            stack: StoredStack {
                source,
                modifiers,
                enabled,
            },
        });
    }
    if at != body.len() {
        return Err("MVMD chunk has trailing bytes".into());
    }
    Ok(out)
}

/// Gives the loaded objects their stacks, moved by the shift XYZI gave
/// their cells. A record goes to the one object written as its transform
/// node, or, without one (version 1, or a node that is gone), to the one
/// object of its name. A name several objects share binds to none: the
/// visible voxels stay, the stack is left out, and a warning says so.
pub(super) fn install(
    objects: &mut [LoadedObject],
    stored: Vec<Stored>,
    warnings: &mut Vec<String>,
) {
    for entry in stored {
        let target = match owner(objects, entry.trn, &entry.name) {
            Owner::At(index) => index,
            Owner::Missing => {
                warnings.push(tr_fmt!(
                    "The modifier stack of `{0}` has no object in the file; it was left out.",
                    entry.name
                ));
                continue;
            }
            Owner::Ambiguous(count) => {
                warnings.push(ambiguous_warning(
                    tr_mark!("modifier stack"),
                    &entry.name,
                    count,
                ));
                continue;
            }
        };
        let object = &mut objects[target];
        if object.modifiers.is_some() {
            warnings.push(tr_fmt!(
                "Object `{0}` has two modifier stacks in the file; the second was left out.",
                object.name
            ));
            continue;
        }
        // An empty result was written as its box, which reopens with the
        // box's minimum where the saved one was.
        let now = occupied_bounds(&object.cells)
            .map(|(min, _)| min)
            .or(Some(object.box_min));
        let mut stack = entry.stack;
        if let (Some(saved), Some(now)) = (entry.local_min, now) {
            stack.shift([now.0 - saved.0, now.1 - saved.1, now.2 - saved.2]);
        }
        object.modifiers = Some(stack);
    }
}

#[cfg(test)]
mod tests {
    use crate::remote::apply;
    use crate::state::Session;
    use serde_json::json;

    /// A stack whose object has no transform node in the file stops the
    /// save rather than leaving the stack out of it.
    #[test]
    fn a_stack_without_a_transform_node_stops_the_save() {
        let mut doc = Session::new();
        doc.objects[0].name = "Wing".into();
        doc.objects[0].cells = [((0, 0, 0), 1)].into_iter().collect();
        let stack = json!({"modifiers": [{"type": "mirror", "axis": "x"}]});
        apply(&mut doc, "modifiers.set", &stack).unwrap();
        let error = super::encode(&doc.objects, &[None]).unwrap_err();
        assert!(error.contains("`Wing`"), "{error}");
        assert!(super::encode(&doc.objects, &[Some(2)]).unwrap().is_some());
    }
}
