//! The `MVMD` chunk: each object's modifier stack (`state/modifiers.rs`), by
//! object name. Other readers skip the chunk and see the result voxels.
//!
//! Version 1 body: version, object count, then per object its name, whether
//! it has cells and their local minimum (XYZI rebases local cells to the
//! SIZE corner, so reopening shifts the source and planes by the same
//! amount), whether the stack is on, the source cell count and cells
//! (x, y, z as i32, slot), and the modifiers: kind (0 mirror, 1 recolor,
//! 2 array, 3 bevel, 4 noise, 5 smooth), enabled, then for a mirror its
//! axis, whether it has a plane and the plane (i32); for a recolor its from
//! and to slots; for an array its count (u16) and offset (3 i32); for a
//! bevel its size; for noise its amplitude and scale (f32) and seed (u32);
//! for smooth its iterations, fill at, and remove at (i8).

use super::*;
use crate::state::modifiers::{Modifier, Op, StoredStack};

pub(crate) const MVMD_VERSION: u32 = 1;
const MAX_SOURCE: usize = 1 << 24;
const MAX_MODIFIERS: usize = 256;

pub(crate) fn encode(objects: &[Volume]) -> Option<Vec<u8>> {
    let kept: Vec<&Volume> = objects.iter().filter(|o| o.modifiers.is_some()).collect();
    if kept.is_empty() {
        return None;
    }
    let mut body = Vec::new();
    push_u32(&mut body, MVMD_VERSION);
    push_u32(&mut body, kept.len() as u32);
    for object in kept {
        let stack = object.modifiers.as_ref().expect("kept");
        push_u32(&mut body, object.name.len() as u32);
        body.extend_from_slice(object.name.as_bytes());
        match occupied_bounds(&object.cells) {
            Some((min, _)) => {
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
    Some(body)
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
    name: String,
    local_min: Option<Cell>,
    stack: StoredStack,
}

pub(crate) fn decode(body: &[u8]) -> Result<Vec<Stored>, String> {
    let mut at = 0usize;
    let version = read_u32(body, &mut at)?;
    if version != MVMD_VERSION {
        return Err(format!("MVMD version {version} is not supported"));
    }
    let count = read_u32(body, &mut at)? as usize;
    if count > 65_536 {
        return Err("MVMD has too many objects".into());
    }
    let mut out = Vec::with_capacity(count.min(1024));
    for _ in 0..count {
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
/// their cells. A stack whose object is gone is dropped.
pub(super) fn install(objects: &mut [LoadedObject], stored: Vec<Stored>) {
    for entry in stored {
        let Some(object) = objects.iter_mut().find(|o| o.name == entry.name) else {
            continue;
        };
        let now = occupied_bounds(&object.cells).map(|(min, _)| min);
        let mut stack = entry.stack;
        if let (Some(saved), Some(now)) = (entry.local_min, now) {
            stack.shift([now.0 - saved.0, now.1 - saved.1, now.2 - saved.2]);
        }
        object.modifiers = Some(stack);
    }
}
