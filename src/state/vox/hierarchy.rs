//! The `MVHR` chunk: which object is each object's parent
//! (`state/hierarchy.rs`). Positions in the file stay world positions, so a
//! reader that skips the chunk places every object where Froxel does; a
//! group without voxels is written as an empty model.
//!
//! Version 1 body, little endian: version (u32), count (u32), then per
//! child its transform node id (i32) and name, and its parent's transform
//! node id (i32) and name (u32 length and UTF-8 each).

use std::collections::HashSet;

use super::*;

pub(crate) const MVHR_VERSION: u32 = 1;
const MAX_RECORDS: usize = 1 << 20;

/// The names objects use as parents: such an object is written even
/// without voxels, so its children keep it.
pub(crate) fn parent_names(objects: &[Volume]) -> HashSet<&str> {
    objects.iter().filter_map(|o| o.parent.as_deref()).collect()
}

impl Session {
    /// How many models a save writes: objects with voxels, a modifier
    /// stack, or a link, and parents their children name.
    pub fn saved_models(&self) -> usize {
        let parents = parent_names(&self.objects);
        self.objects
            .iter()
            .filter(|o| writes_model(o) || parents.contains(o.name.as_str()))
            .count()
    }
}

/// The chunk for `objects`, each with the transform node it was written as.
pub(crate) fn encode(objects: &[Volume], trns: &[Option<i32>]) -> Option<Vec<u8>> {
    let mut first: HashMap<&str, usize> = HashMap::new();
    for (index, object) in objects.iter().enumerate() {
        first.entry(object.name.as_str()).or_insert(index);
    }
    let mut records = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        let Some(name) = object.parent.as_deref() else {
            continue;
        };
        let parent = match first.get(name) {
            Some(&found) if found != index => Some(found),
            Some(_) => objects
                .iter()
                .enumerate()
                .position(|(other, o)| other != index && o.name == name),
            None => None,
        };
        let (Some(parent), Some(child_trn)) = (parent, trns.get(index).copied().flatten()) else {
            continue;
        };
        let Some(parent_trn) = trns.get(parent).copied().flatten() else {
            continue;
        };
        records.push((child_trn, &object.name, parent_trn, &objects[parent].name));
    }
    if records.is_empty() {
        return None;
    }
    let mut body = Vec::new();
    body.extend_from_slice(&MVHR_VERSION.to_le_bytes());
    body.extend_from_slice(&(records.len() as u32).to_le_bytes());
    for (child, name, parent, parent_name) in records {
        body.extend_from_slice(&child.to_le_bytes());
        push_text(&mut body, name);
        body.extend_from_slice(&parent.to_le_bytes());
        push_text(&mut body, parent_name);
    }
    Some(body)
}

fn push_text(out: &mut Vec<u8>, text: &str) {
    out.extend_from_slice(&(text.len() as u32).to_le_bytes());
    out.extend_from_slice(text.as_bytes());
}

pub(crate) struct Stored {
    child: (i32, String),
    parent: (i32, String),
}

pub(crate) fn decode(body: &[u8]) -> Result<Vec<Stored>, String> {
    let mut r = Reader { body, at: 0 };
    let version = r.u32()?;
    if version != MVHR_VERSION {
        return Err(format!("MVHR version {version} is not supported"));
    }
    let count = r.u32()? as usize;
    if count > MAX_RECORDS {
        return Err("MVHR has too many records".into());
    }
    let mut out = Vec::with_capacity(count.min(1024));
    for _ in 0..count {
        let child = (r.u32()? as i32, r.text()?);
        let parent = (r.u32()? as i32, r.text()?);
        out.push(Stored { child, parent });
    }
    if r.at != body.len() {
        return Err("MVHR chunk has trailing bytes".into());
    }
    Ok(out)
}

struct Reader<'a> {
    body: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let end = self.at.checked_add(n).ok_or("MVHR chunk ends early")?;
        let slice = self.body.get(self.at..end).ok_or("MVHR chunk ends early")?;
        self.at = end;
        Ok(slice)
    }

    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn text(&mut self) -> Result<String, String> {
        let len = self.u32()? as usize;
        if len > 4096 {
            return Err("MVHR name is too long".into());
        }
        String::from_utf8(self.take(len)?.to_vec()).map_err(|_| "MVHR name is not UTF-8".into())
    }
}

/// Give the loaded objects their parents. A record whose child or parent
/// has no object, or whose parent would close a cycle, is left out with a
/// warning; the objects stay where they are.
pub(super) fn install(
    objects: &mut [LoadedObject],
    stored: Vec<Stored>,
    warnings: &mut Vec<String>,
) {
    for entry in stored {
        let child = match owner(objects, Some(entry.child.0), &entry.child.1) {
            Owner::At(index) => index,
            _ => {
                warnings.push(tr_fmt!(
                    "The parent of `{0}` was left out: the object is not in the file.",
                    entry.child.1
                ));
                continue;
            }
        };
        let parent = match owner(objects, Some(entry.parent.0), &entry.parent.1) {
            Owner::At(index) if index != child => index,
            _ => {
                warnings.push(tr_fmt!(
                    "The parent `{0}` of `{1}` is not in the file; the object was left at the top.",
                    entry.parent.1,
                    objects[child].name
                ));
                continue;
            }
        };
        // Walk up from the parent: meeting the child would close a cycle.
        let mut at = Some(parent);
        let mut cycle = false;
        for _ in 0..=objects.len() {
            let Some(index) = at else {
                break;
            };
            if index == child {
                cycle = true;
                break;
            }
            at = objects[index]
                .parent
                .as_deref()
                .and_then(|name| objects.iter().position(|o| o.name == name));
        }
        if cycle {
            warnings.push(tr_fmt!(
                "`{0}` and `{1}` name each other as parents; that link was left out.",
                objects[child].name,
                objects[parent].name
            ));
            continue;
        }
        objects[child].parent = Some(objects[parent].name.clone());
    }
}
