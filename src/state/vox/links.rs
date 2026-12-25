//! The `MVLK` chunk: linked instances (`state/links.rs`). Every instance is
//! still written as an ordinary model of its own, so MagicaVoxel and other
//! readers that skip the chunk see every placement's voxels. The chunk adds
//! the templates and which object shows which template, in what pose.
//!
//! Version 1 body, little endian: version (u32), template count (u32), then
//! per template its id and name (u32 length and UTF-8 each), cell count
//! (u32), and cells (x, y, z as i32, slot u8); then instance count (u32),
//! and per instance its transform node id (i32), name, template id, turn
//! (nine i8, row by row), offset (three i32), whether it had voxels (u8) and
//! their local minimum when saved (three i32), and its recolor pairs (u8
//! count, then from and to slots). Version 2, written only when an instance
//! is scaled, adds each instance's whole-number scale (u8) after its recolor.
//!
//! On opening, an instance whose voxels are no longer its template in its
//! pose (edited by another program) keeps its voxels and becomes an
//! independent object, with a warning. An instance whose template is not in
//! the chunk (the missing-template case) rebuilds the template from its
//! own voxels, with a warning, and later instances of the same id link to
//! that rebuilt template.

use std::sync::Arc;

use super::*;
use crate::state::links::{normalize_recolor, Link, Template};

/// The newest version read. Version 2 adds each instance's scale (u8) after
/// its recolor pairs and is written only when an instance is scaled, so an
/// unscaled scene stays version 1, byte for byte.
pub(crate) const MVLK_VERSION: u32 = 2;
const MAX_CELLS: usize = 1 << 24;
const MAX_RECORDS: usize = 1 << 20;

/// The chunk for `objects`, each with the transform node it was written as.
/// `None` when nothing is linked. A linked object that was not written as a
/// node stops the save, so the link is not lost silently.
pub(crate) fn encode(objects: &[Volume], trns: &[Option<i32>]) -> Result<Option<Vec<u8>>, String> {
    let mut templates: Vec<&Arc<Template>> = Vec::new();
    let mut kept: Vec<(&Volume, &Link, i32)> = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        let Some(link) = &object.link else {
            continue;
        };
        let Some(trn) = trns.get(index).copied().flatten() else {
            return Err(tr_fmt!(
                "`{0}` is a linked instance but has no model in the file; the save was stopped so the link is not lost.",
                object.name
            ));
        };
        if !templates.iter().any(|t| t.id == link.template.id) {
            if link.template.cells.len() > MAX_CELLS {
                return Err(tr_fmt!(
                    "Template `{0}` has {1} voxels; a saved one holds at most {2}.",
                    link.template.name,
                    link.template.cells.len(),
                    MAX_CELLS
                ));
            }
            templates.push(&link.template);
        }
        kept.push((object, link, trn));
    }
    if kept.is_empty() {
        return Ok(None);
    }
    let scaled = kept.iter().any(|(_, link, _)| link.scale != 1);
    let mut body = Vec::new();
    push_u32(&mut body, if scaled { 2 } else { 1 });
    push_u32(&mut body, templates.len() as u32);
    for template in &templates {
        push_text(&mut body, &template.id);
        push_text(&mut body, &template.name);
        let mut cells: Vec<(Cell, u8)> = template.cells.iter().map(|(c, s)| (*c, *s)).collect();
        cells.sort_unstable();
        push_u32(&mut body, cells.len() as u32);
        for (c, slot) in cells {
            for v in [c.0, c.1, c.2] {
                body.extend_from_slice(&v.to_le_bytes());
            }
            body.push(slot);
        }
    }
    push_u32(&mut body, kept.len() as u32);
    for (object, link, trn) in kept {
        body.extend_from_slice(&trn.to_le_bytes());
        push_text(&mut body, &object.name);
        push_text(&mut body, &link.template.id);
        for row in link.rot {
            for v in row {
                body.push(v as i8 as u8);
            }
        }
        for v in [link.offset.0, link.offset.1, link.offset.2] {
            body.extend_from_slice(&v.to_le_bytes());
        }
        match occupied_bounds(&object.cells) {
            Some((min, _)) => {
                body.push(1);
                for v in [min.0, min.1, min.2] {
                    body.extend_from_slice(&v.to_le_bytes());
                }
            }
            None => {
                body.push(0);
                body.extend_from_slice(&[0; 12]);
            }
        }
        body.push(link.recolor.len() as u8);
        for (from, to) in &link.recolor {
            body.extend_from_slice(&[*from, *to]);
        }
        if scaled {
            body.push(link.scale as u8);
        }
    }
    Ok(Some(body))
}

fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_text(out: &mut Vec<u8>, text: &str) {
    push_u32(out, text.len() as u32);
    out.extend_from_slice(text.as_bytes());
}

struct Reader<'a> {
    body: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let end = self.at.checked_add(n).ok_or("MVLK chunk ends early")?;
        let slice = self.body.get(self.at..end).ok_or("MVLK chunk ends early")?;
        self.at = end;
        Ok(slice)
    }

    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn i32(&mut self) -> Result<i32, String> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn cell(&mut self) -> Result<Cell, String> {
        Ok((self.i32()?, self.i32()?, self.i32()?))
    }

    fn text(&mut self) -> Result<String, String> {
        let len = self.u32()? as usize;
        if len > 4096 {
            return Err("MVLK name is too long".into());
        }
        String::from_utf8(self.take(len)?.to_vec()).map_err(|_| "MVLK name is not UTF-8".into())
    }
}

/// One instance record as read.
pub(crate) struct StoredInstance {
    trn: i32,
    name: String,
    template: String,
    rot: [[i32; 3]; 3],
    offset: Cell,
    local_min: Option<Cell>,
    recolor: Vec<(u8, u8)>,
    scale: i32,
}

pub(crate) struct Stored {
    templates: Vec<Template>,
    instances: Vec<StoredInstance>,
}

pub(crate) fn decode(body: &[u8]) -> Result<Stored, String> {
    let mut r = Reader { body, at: 0 };
    let version = r.u32()?;
    if !(1..=MVLK_VERSION).contains(&version) {
        return Err(format!("MVLK version {version} is not supported"));
    }
    let count = r.u32()? as usize;
    if count > MAX_RECORDS {
        return Err("MVLK has too many templates".into());
    }
    let mut templates = Vec::with_capacity(count.min(1024));
    for _ in 0..count {
        let id = r.text()?;
        let name = r.text()?;
        let cells = r.u32()? as usize;
        if cells > MAX_CELLS || cells.saturating_mul(13) > body.len() - r.at.min(body.len()) {
            return Err("MVLK template does not fit the chunk".into());
        }
        let mut map = HashMap::with_capacity(cells);
        for _ in 0..cells {
            let c = r.cell()?;
            let slot = r.u8()?;
            if slot == 0 {
                return Err("MVLK template cell has slot 0".into());
            }
            map.insert(c, slot);
        }
        templates.push(Template {
            id,
            name,
            cells: map,
        });
    }
    let count = r.u32()? as usize;
    if count > MAX_RECORDS {
        return Err("MVLK has too many instances".into());
    }
    let mut instances = Vec::with_capacity(count.min(1024));
    for _ in 0..count {
        let trn = r.i32()?;
        let name = r.text()?;
        let template = r.text()?;
        let mut rot = [[0; 3]; 3];
        for row in &mut rot {
            for v in row.iter_mut() {
                *v = i32::from(r.u8()? as i8);
            }
        }
        if !is_turn(rot) {
            return Err("MVLK turn is not a rotation or flip".into());
        }
        let offset = r.cell()?;
        let has_min = r.u8()?;
        let min = r.cell()?;
        let pairs = r.u8()? as usize;
        let mut recolor = Vec::with_capacity(pairs);
        for _ in 0..pairs {
            let pair = r.take(2)?;
            recolor.push((pair[0], pair[1]));
        }
        let recolor = normalize_recolor(&recolor).map_err(|e| format!("MVLK recolor: {e}"))?;
        let scale = if version >= 2 { i32::from(r.u8()?) } else { 1 };
        if !(1..=crate::state::links::MAX_SCALE).contains(&scale) {
            return Err(format!("MVLK scale {scale} is out of range"));
        }
        instances.push(StoredInstance {
            trn,
            name,
            template,
            rot,
            offset,
            local_min: (has_min == 1).then_some(min),
            recolor,
            scale,
        });
    }
    if r.at != body.len() {
        return Err("MVLK chunk has trailing bytes".into());
    }
    Ok(Stored {
        templates,
        instances,
    })
}

/// A matrix of 0 and ±1 with one nonzero per row and column.
fn is_turn(rot: [[i32; 3]; 3]) -> bool {
    let mut columns = [0; 3];
    for row in rot {
        let mut nonzero = 0;
        for (axis, v) in row.into_iter().enumerate() {
            match v {
                0 => {}
                1 | -1 => {
                    nonzero += 1;
                    columns[axis] += 1;
                }
                _ => return false,
            }
        }
        if nonzero != 1 {
            return false;
        }
    }
    columns == [1; 3]
}

/// Link the loaded objects to their templates (see the module comment).
pub(super) fn install(objects: &mut [LoadedObject], stored: Stored, warnings: &mut Vec<String>) {
    let mut templates: Vec<Arc<Template>> = stored.templates.into_iter().map(Arc::new).collect();
    for entry in stored.instances {
        let target = match owner(objects, Some(entry.trn), &entry.name) {
            Owner::At(index) => index,
            Owner::Missing => {
                warnings.push(tr_fmt!(
                    "The linked instance `{0}` has no object in the file; its link was left out.",
                    entry.name
                ));
                continue;
            }
            Owner::Ambiguous(count) => {
                warnings.push(ambiguous_warning(tr_mark!("link"), &entry.name, count));
                continue;
            }
        };
        let object = &mut objects[target];
        if object.link.is_some() {
            continue;
        }
        // XYZI rebases local cells to the SIZE corner; the pose moves with
        // them.
        let now = occupied_bounds(&object.cells).map(|(min, _)| min);
        let mut offset = entry.offset;
        if let (Some(saved), Some(now)) = (entry.local_min, now) {
            offset = (
                offset.0 + now.0 - saved.0,
                offset.1 + now.1 - saved.1,
                offset.2 + now.2 - saved.2,
            );
        }
        let template = match templates.iter().find(|t| t.id == entry.template) {
            Some(template) => template.clone(),
            None => {
                // Missing template: the instance's own voxels are the best
                // copy there is. Recolor cannot be undone, so it is dropped.
                let back = Link {
                    template: Arc::new(Template {
                        id: entry.template.clone(),
                        name: object.name.clone(),
                        cells: HashMap::new(),
                    }),
                    rot: entry.rot,
                    offset,
                    recolor: Vec::new(),
                    scale: entry.scale,
                };
                let cells = rebuild_template(&back, &object.cells);
                let template = Arc::new(Template {
                    id: entry.template.clone(),
                    name: object.name.clone(),
                    cells,
                });
                warnings.push(tr_fmt!("The template of `{0}` is missing from the file; it was rebuilt from that object's voxels.", object.name));
                templates.push(template.clone());
                let link = Link {
                    template,
                    rot: entry.rot,
                    offset,
                    recolor: Vec::new(),
                    scale: entry.scale,
                };
                object.link = Some(link);
                continue;
            }
        };
        let link = Link {
            template,
            rot: entry.rot,
            offset,
            recolor: entry.recolor,
            scale: entry.scale,
        };
        if link.materialize() == object.cells {
            object.link = Some(link);
        } else {
            warnings.push(tr_fmt!(
                "`{0}` no longer matches its template `{1}` (edited outside Froxel); it was kept as an independent object.",
                object.name,
                link.template.name
            ));
        }
    }
}

/// The template cells whose drawing in `link`'s pose (no recolor) is
/// `cells`.
fn rebuild_template(link: &Link, cells: &HashMap<Cell, u8>) -> HashMap<Cell, u8> {
    // The cells of a scaled copy's block share one template cell. Where
    // another editor painted them apart the last one stays, so they go in a
    // fixed order.
    let mut listed: Vec<(Cell, u8)> = cells.iter().map(|(cell, slot)| (*cell, *slot)).collect();
    listed.sort_unstable();
    listed
        .into_iter()
        .map(|(cell, slot)| (link.to_template(cell), slot))
        .collect()
}
