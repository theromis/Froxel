//! Binary MVSC script parameters and source stored inside VOX documents.
//!
//! Version 3 puts each record's transform node id (i32; -1 for an object
//! with no model) before its name, so a record finds its object when names
//! repeat; versions 1 and 2 had the name alone. Version 2 added the local
//! minimum.
use super::*;

/// The newest MVSC version.
pub(crate) const MVSC_VERSION: u32 = 3;

/// The chunk for `objects`, each with the transform node it was written as
/// (`trns`, `None` for one without a model).
pub(crate) fn encode_chunk(objects: &[Volume], trns: &[Option<i32>]) -> Option<Vec<u8>> {
    let kept: Vec<(&Volume, i32)> = objects
        .iter()
        .zip(trns)
        .filter(|(object, _)| !object.script.source.is_empty())
        .map(|(object, trn)| (object, trn.unwrap_or(-1)))
        .collect();
    if kept.is_empty() {
        return None;
    }
    let mut body = Vec::new();
    push_u32(&mut body, MVSC_VERSION);
    push_u32(&mut body, kept.len() as u32);
    for (object, trn) in kept {
        push_i32(&mut body, trn);
        push_str(&mut body, &object.name);
        // XYZI packs away the local minimum. Retain it so reopening can
        // restore the generator's coordinate frame without running code.
        let min = crate::state::occupied_bounds(&object.cells)
            .map(|(min, _)| min)
            .unwrap_or((0, 0, 0));
        push_i32(&mut body, min.0);
        push_i32(&mut body, min.1);
        push_i32(&mut body, min.2);
        push_str(&mut body, &object.script.source);
        body.push(u8::from(object.script.auto));
        push_u32(&mut body, object.script.params.len() as u32);
        for param in &object.script.params {
            push_str(&mut body, &param.name);
            match &param.value {
                &ParamValue::Float { value, min, max } => {
                    body.push(0);
                    push_f32(&mut body, value);
                    push_f32(&mut body, min);
                    push_f32(&mut body, max);
                }
                &ParamValue::Int { value, min, max } => {
                    body.push(1);
                    push_i32(&mut body, value);
                    push_i32(&mut body, min);
                    push_i32(&mut body, max);
                }
                &ParamValue::Bool(value) => {
                    body.push(2);
                    body.push(u8::from(value));
                }
                ParamValue::Color(rgb) => {
                    body.push(3);
                    body.extend_from_slice(rgb);
                }
                ParamValue::Floats {
                    values,
                    width,
                    min,
                    max,
                    max_len,
                } => {
                    body.push(4);
                    body.push(*width);
                    push_f32(&mut body, *min);
                    push_f32(&mut body, *max);
                    push_u32(&mut body, *max_len);
                    push_u32(&mut body, values.len() as u32);
                    for value in values {
                        push_f32(&mut body, *value);
                    }
                }
            }
        }
    }
    Some(body)
}

pub(crate) struct StoredScript {
    /// The owner's transform node; `None` before version 3.
    pub trn: Option<i32>,
    pub name: String,
    pub script: ObjectScript,
    pub local_min: Option<Cell>,
}

pub(crate) fn decode_chunk(body: &[u8]) -> Result<Vec<StoredScript>, String> {
    let mut cursor = 0;
    let version = read_u32(body, &mut cursor)?;
    if !(1..=MVSC_VERSION).contains(&version) {
        return Err(format!("MVSC version {version} is not supported"));
    }
    let count = read_u32(body, &mut cursor)? as usize;
    if count > 256 {
        return Err("MVSC has too many scripts".into());
    }
    let mut scripts = Vec::with_capacity(count);
    for _ in 0..count {
        let trn = if version >= 3 {
            Some(read_i32(body, &mut cursor)?)
        } else {
            None
        };
        let name = read_str(body, &mut cursor)?;
        let local_min = if version >= 2 {
            Some((
                read_i32(body, &mut cursor)?,
                read_i32(body, &mut cursor)?,
                read_i32(body, &mut cursor)?,
            ))
        } else {
            None
        };
        let source = read_str(body, &mut cursor)?;
        if source.len() > MAX_SOURCE {
            return Err(format!("MVSC script is longer than {MAX_SOURCE} bytes"));
        }
        let auto = read_u8(body, &mut cursor)?;
        if auto > 1 {
            return Err("MVSC auto flag is not 0 or 1".into());
        }
        let params_len = read_u32(body, &mut cursor)? as usize;
        if params_len > 64 {
            return Err("MVSC has too many parameters".into());
        }
        let mut params = Vec::with_capacity(params_len);
        for _ in 0..params_len {
            let name = read_str(body, &mut cursor)?;
            let kind = read_u8(body, &mut cursor)?;
            let value = match kind {
                0 => ParamValue::Float {
                    value: read_f32(body, &mut cursor)?,
                    min: read_f32(body, &mut cursor)?,
                    max: read_f32(body, &mut cursor)?,
                },
                1 => ParamValue::Int {
                    value: read_i32(body, &mut cursor)?,
                    min: read_i32(body, &mut cursor)?,
                    max: read_i32(body, &mut cursor)?,
                },
                2 => {
                    let flag = read_u8(body, &mut cursor)?;
                    if flag > 1 {
                        return Err("MVSC bool is not 0 or 1".into());
                    }
                    ParamValue::Bool(flag == 1)
                }
                3 => ParamValue::Color([
                    read_u8(body, &mut cursor)?,
                    read_u8(body, &mut cursor)?,
                    read_u8(body, &mut cursor)?,
                ]),
                4 => {
                    let width = read_u8(body, &mut cursor)?;
                    if !(1..=3).contains(&width) {
                        return Err(format!("MVSC list width {width} is not 1, 2, or 3"));
                    }
                    let min = read_f32(body, &mut cursor)?;
                    let max = read_f32(body, &mut cursor)?;
                    let max_len = read_u32(body, &mut cursor)?;
                    if max_len as usize > max_list_len(width) {
                        return Err("MVSC list is longer than the array limit".into());
                    }
                    let count = read_u32(body, &mut cursor)? as usize;
                    if count > max_len as usize * usize::from(width)
                        || !count.is_multiple_of(usize::from(width))
                    {
                        return Err("MVSC list does not fit its length".into());
                    }
                    let mut values = Vec::with_capacity(count);
                    for _ in 0..count {
                        values.push(read_f32(body, &mut cursor)?);
                    }
                    ParamValue::Floats {
                        values,
                        width,
                        min,
                        max,
                        max_len,
                    }
                }
                _ => return Err(format!("MVSC parameter kind {kind} is not supported")),
            };
            params.push(ScriptParam { name, value });
        }
        scripts.push(StoredScript {
            trn,
            name,
            script: ObjectScript {
                source,
                params,
                auto: auto == 1,
            },
            local_min,
        });
    }
    if cursor != body.len() {
        return Err("MVSC chunk has trailing bytes".into());
    }
    Ok(scripts)
}

pub(super) fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_i32(out: &mut Vec<u8>, value: i32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_f32(out: &mut Vec<u8>, value: f32) {
    out.extend_from_slice(&value.to_le_bytes());
}

pub(super) fn push_str(out: &mut Vec<u8>, text: &str) {
    push_u32(out, text.len() as u32);
    out.extend_from_slice(text.as_bytes());
}

fn read_u32(body: &[u8], cursor: &mut usize) -> Result<u32, String> {
    let bytes = read_n(body, cursor, 4)?;
    Ok(u32::from_le_bytes(bytes.try_into().unwrap()))
}

fn read_i32(body: &[u8], cursor: &mut usize) -> Result<i32, String> {
    Ok(read_u32(body, cursor)? as i32)
}

fn read_f32(body: &[u8], cursor: &mut usize) -> Result<f32, String> {
    let bytes = read_n(body, cursor, 4)?;
    Ok(f32::from_le_bytes(bytes.try_into().unwrap()))
}

fn read_u8(body: &[u8], cursor: &mut usize) -> Result<u8, String> {
    Ok(read_n(body, cursor, 1)?[0])
}

fn read_str(body: &[u8], cursor: &mut usize) -> Result<String, String> {
    let len = read_u32(body, cursor)? as usize;
    if len > MAX_SOURCE {
        return Err("MVSC string is too long".into());
    }
    let bytes = read_n(body, cursor, len)?;
    String::from_utf8(bytes.to_vec()).map_err(|_| "MVSC string is not utf-8".into())
}

fn read_n<'a>(body: &'a [u8], cursor: &mut usize, len: usize) -> Result<&'a [u8], String> {
    let end = cursor.checked_add(len).ok_or("MVSC chunk is truncated")?;
    if end > body.len() {
        return Err("MVSC chunk is truncated".into());
    }
    let slice = &body[*cursor..end];
    *cursor = end;
    Ok(slice)
}
