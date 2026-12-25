//! Linked instances: several objects that show one template's voxels
//! (`docs/scenes.md`). Each linked object keeps its own place, a turn or
//! flip of the template (Object mode X, Y, Z), and a recolor override, and
//! holds the template's voxels in that pose as its own cells, so the mesh,
//! the tracer, export, and other `.vox` readers see ordinary voxels.
//!
//! The template is shared: every linked object holds the same
//! `Arc<Template>`, so undo, redo, and recovery copy it with the objects.
//! A hand edit to any instance (a brush stroke, a script run, an MCP fill)
//! is found when the edit is committed (`Session::sync_links`, called from
//! `commit`): its changed cells go back into template space, the template
//! takes them, and every instance is drawn again from the new template. That
//! all happens before the undo step is recorded, so the whole forest
//! changes, and goes back, in one step.

use std::collections::HashMap;
use std::sync::Arc;

use super::geom::beside;
use super::modifiers::MAX_STACK_CELLS;
use super::vox::{rot_apply, rot_mul, rot_transpose, ROT_IDENTITY};
use super::*;

/// Most placements one `instance_object` call adds.
pub const MAX_PLACEMENTS: usize = 4096;
/// Most recolor pairs an instance overrides.
pub const MAX_RECOLOR: usize = 255;
/// Largest whole-number scale of an instance (`scatter_instances`).
pub const MAX_SCALE: i32 = 8;

/// The voxels every instance of one template shows, in template space.
#[derive(Debug, PartialEq, Eq)]
pub struct Template {
    /// Stable identity, kept across saves (`tpl-` and 16 hex digits).
    pub id: String,
    /// The name shown in the Inspector and the MCP replies.
    pub name: String,
    pub cells: HashMap<Cell, u8>,
}

/// An object's link to its template and its local overrides.
#[derive(Clone, Debug)]
pub struct Link {
    pub template: Arc<Template>,
    /// Template cell to local cell: `rot * cell + offset`.
    pub rot: [[i32; 3]; 3],
    pub offset: Cell,
    /// Shown slot per template slot, sorted by `from`, no identity pairs.
    pub recolor: Vec<(u8, u8)>,
    /// Whole-number scale, 1..=`MAX_SCALE`: each template cell is shown as
    /// a block of `scale`³ cells (`rot * (scale * cell + d) + offset`, d in
    /// 0..scale), and an edit anywhere in a block writes its template cell.
    pub scale: i32,
}

impl PartialEq for Link {
    fn eq(&self, other: &Self) -> bool {
        (Arc::ptr_eq(&self.template, &other.template) || self.template == other.template)
            && self.rot == other.rot
            && self.offset == other.offset
            && self.recolor == other.recolor
            && self.scale == other.scale
    }
}

impl Eq for Link {}

impl Link {
    /// The slot a template slot shows as in this instance.
    pub fn shown(&self, slot: u8) -> u8 {
        self.recolor
            .binary_search_by_key(&slot, |(from, _)| *from)
            .map(|at| self.recolor[at].1)
            .unwrap_or(slot)
    }

    /// The template slot a shown slot comes from: the first slot recolored
    /// to it (painting with the override's colour means the template's),
    /// or the slot itself.
    fn source_slot(&self, shown: u8) -> u8 {
        self.recolor
            .iter()
            .find(|(_, to)| *to == shown)
            .map(|(from, _)| *from)
            .unwrap_or(shown)
    }

    fn to_local(&self, cell: Cell) -> Cell {
        let [x, y, z] = rot_apply(self.rot, [cell.0, cell.1, cell.2]);
        (x + self.offset.0, y + self.offset.1, z + self.offset.2)
    }

    /// The template cell a local cell shows.
    pub(crate) fn to_template(&self, cell: Cell) -> Cell {
        let (x, y, z) = self.to_scaled(cell);
        let s = self.scale.max(1);
        (x.div_euclid(s), y.div_euclid(s), z.div_euclid(s))
    }

    /// A local cell in scaled template space, before the floor division.
    fn to_scaled(&self, cell: Cell) -> Cell {
        let back = rot_transpose(self.rot);
        let [x, y, z] = rot_apply(
            back,
            [
                cell.0 - self.offset.0,
                cell.1 - self.offset.1,
                cell.2 - self.offset.2,
            ],
        );
        (x, y, z)
    }

    /// The instance's local cells: the template in this pose and colours.
    pub fn materialize(&self) -> HashMap<Cell, u8> {
        let s = self.scale.max(1);
        if s == 1 {
            return self
                .template
                .cells
                .iter()
                .map(|(cell, slot)| (self.to_local(*cell), self.shown(*slot)))
                .collect();
        }
        let block = (s * s * s) as usize;
        let mut out = HashMap::with_capacity(self.template.cells.len() * block);
        for (cell, slot) in &self.template.cells {
            let shown = self.shown(*slot);
            for dx in 0..s {
                for dy in 0..s {
                    for dz in 0..s {
                        let scaled = (cell.0 * s + dx, cell.1 * s + dy, cell.2 * s + dz);
                        out.insert(self.to_local(scaled), shown);
                    }
                }
            }
        }
        out
    }

    /// The parts of a link that decide its cells besides the template.
    fn pose_key(&self) -> PoseKey {
        (self.rot, self.offset, self.recolor.clone(), self.scale)
    }

    /// Turn the pose by a map of world cells whose linear part is `turn`
    /// (Object mode rotate and flip), for an object at `shift`.
    pub(super) fn transformed(&self, shift: Cell, map: impl Fn(Cell) -> Cell) -> Self {
        let world = |local: Cell| (local.0 + shift.0, local.1 + shift.1, local.2 + shift.2);
        let back = |world: Cell| (world.0 - shift.0, world.1 - shift.1, world.2 - shift.2);
        let origin = back(map(world(self.offset)));
        let mut turn = [[0; 3]; 3];
        for axis in 0..3 {
            let mut unit = [0; 3];
            unit[axis] = 1;
            let tip = (
                self.offset.0 + unit[0],
                self.offset.1 + unit[1],
                self.offset.2 + unit[2],
            );
            let moved = back(map(world(tip)));
            let column = [moved.0 - origin.0, moved.1 - origin.1, moved.2 - origin.2];
            for (row, value) in column.into_iter().enumerate() {
                turn[row][axis] = value;
            }
        }
        Link {
            template: self.template.clone(),
            rot: rot_mul(turn, self.rot),
            offset: origin,
            recolor: self.recolor.clone(),
            scale: self.scale,
        }
    }
}

/// A sorted recolor list without identity pairs; a slot named twice, slot
/// 0, or too many pairs is refused.
pub fn normalize_recolor(pairs: &[(u8, u8)]) -> Result<Vec<(u8, u8)>, String> {
    if pairs.len() > MAX_RECOLOR {
        return Err(format!("recolor holds at most {MAX_RECOLOR} pairs"));
    }
    let mut out: Vec<(u8, u8)> = Vec::with_capacity(pairs.len());
    for &(from, to) in pairs {
        if from == 0 || to == 0 {
            return Err("recolor slots are 1..=255".into());
        }
        if out.iter().any(|(seen, _)| *seen == from) {
            return Err(format!("recolor names slot {from} twice"));
        }
        if from != to {
            out.push((from, to));
        }
    }
    out.sort_unstable();
    Ok(out)
}

/// A new template identity: `tpl-` and 16 random hex digits.
pub fn fresh_template_id() -> String {
    let mut bytes = [0u8; 8];
    if getrandom::fill(&mut bytes).is_err() {
        let nanos = crate::clock::SystemTime::now()
            .duration_since(crate::clock::SystemTime::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        bytes = nanos.to_le_bytes();
    }
    format!("tpl-{:016x}", u64::from_le_bytes(bytes))
}

/// The parts of a link that decide its cells besides the template.
type PoseKey = ([[i32; 3]; 3], Cell, Vec<(u8, u8)>, i32);

/// A template's id, its cells before the edit, and the template-space
/// writes the edited instances make (`None` removes).
type TemplateEdits = (String, Arc<Template>, Vec<(Cell, Option<u8>)>);

/// What one sync changed, for the status line and tests.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SyncReport {
    pub templates: usize,
    pub instances: usize,
}

impl Session {
    /// Whether any object is a linked instance.
    pub fn has_links(&self) -> bool {
        self.objects.iter().any(|object| object.link.is_some())
    }

    /// The objects linked to template `id`, in document order.
    pub fn instances_of(&self, id: &str) -> Vec<usize> {
        self.objects
            .iter()
            .enumerate()
            .filter(|(_, object)| {
                object
                    .link
                    .as_ref()
                    .is_some_and(|link| link.template.id == id)
            })
            .map(|(index, _)| index)
            .collect()
    }

    /// Every template in use, first instance first: (template, instances).
    pub fn templates(&self) -> Vec<(Arc<Template>, Vec<usize>)> {
        let mut out: Vec<(Arc<Template>, Vec<usize>)> = Vec::new();
        for (index, object) in self.objects.iter().enumerate() {
            let Some(link) = &object.link else {
                continue;
            };
            match out
                .iter_mut()
                .find(|(template, _)| template.id == link.template.id)
            {
                Some((_, members)) => members.push(index),
                None => out.push((link.template.clone(), vec![index])),
            }
        }
        out
    }

    /// Refuse `more` voxels that a program with 32-bit addresses, such as a
    /// browser's, has no memory for: it would end. Copies share their voxels,
    /// but the recovery copy, Save, the edit view, and Render mode go through
    /// those of every copy.
    pub(super) fn check_room(&self, more: u64) -> Result<(), String> {
        let there: u64 = self.objects.iter().map(|o| o.cells.len() as u64).sum();
        let total = there + more;
        if cfg!(target_pointer_width = "32") && total > MAX_STACK_CELLS as u64 {
            return Err(format!(
                "the document would have {total} voxels, over the limit of {MAX_STACK_CELLS} \
                 here; use fewer copies or a smaller scale"
            ));
        }
        Ok(())
    }

    /// Make `index` a template (when it is not linked yet) and add one linked
    /// copy at each world position. One undo step; the copies keep the
    /// source's pose and recolor. Returns the new objects' indices.
    pub fn instance_object(
        &mut self,
        index: usize,
        positions: &[Cell],
        make_active: bool,
    ) -> Result<Vec<usize>, String> {
        self.check_linkable(index)?;
        if positions.is_empty() || positions.len() > MAX_PLACEMENTS {
            return Err(format!("positions holds 1..={MAX_PLACEMENTS} places"));
        }
        for p in positions {
            for v in [p.0, p.1, p.2] {
                if !(-1024..=1023).contains(&v) {
                    return Err("each position is -1024..=1023 on every axis".into());
                }
            }
        }
        let cells = self.objects[index].cells.len();
        self.check_room(cells as u64 * positions.len() as u64)?;
        self.commit();
        self.checkpoint();
        self.ensure_template(index);
        let mut names = self
            .fresh_instance_names(index, positions.len())
            .into_iter();
        let mut made = Vec::with_capacity(positions.len());
        let mut copies = Vec::with_capacity(positions.len());
        for position in positions {
            let name = names.next().expect("one name per position");
            let source = &self.objects[index];
            let delta = (
                position.0 - source.translation.0,
                position.1 - source.translation.1,
                position.2 - source.translation.2,
            );
            copies.push(Volume {
                name,
                cells: source.cells.clone(),
                translation: *position,
                box_min: source.box_min,
                dims: source.dims,
                rot: source.rot,
                pivot: (
                    source.pivot.0 + delta.0,
                    source.pivot.1 + delta.1,
                    source.pivot.2 + delta.2,
                ),
                model_dims: source.model_dims,
                hidden: false,
                file: None,
                bone: source.bone.clone(),
                script: Default::default(),
                strands: Vec::new(),
                skin: source.skin.clone(),
                modifiers: None,
                link: source.link.clone(),
                // A placement joins its source's group.
                parent: source.parent.clone(),
            });
        }
        // After the last object, so the indices of the others stay.
        for copy in copies {
            self.objects.push(copy);
            made.push(self.objects.len() - 1);
        }
        if make_active {
            if let Some(&last) = made.last() {
                self.selected = last;
                self.object_selection = vec![last];
            }
        }
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        self.commit();
        Ok(made)
    }

    /// The refusal for placing linked copies of `index`, if any.
    pub(super) fn check_linkable(&self, index: usize) -> Result<(), String> {
        let Some(source) = self.objects.get(index) else {
            return Err(format!(
                "object index {index} is out of range ({} objects)",
                self.objects.len()
            ));
        };
        if source.modifiers.is_some() {
            return Err(format!(
                "`{}` has a modifier stack; bake or remove it before linking copies",
                source.name
            ));
        }
        if source.link.is_none() && source.cells.is_empty() {
            return Err(format!("`{}` has no voxels to share", source.name));
        }
        Ok(())
    }

    /// Make `index` a template with an identity pose when it is not linked
    /// yet. Call inside an undo step.
    pub(super) fn ensure_template(&mut self, index: usize) {
        if self.objects[index].link.is_some() {
            return;
        }
        let object = &self.objects[index];
        let template = Template {
            id: fresh_template_id(),
            name: object.name.clone(),
            cells: (*object.cells).clone(),
        };
        self.objects[index].link = Some(Link {
            template: Arc::new(template),
            rot: ROT_IDENTITY,
            offset: (0, 0, 0),
            recolor: Vec::new(),
            scale: 1,
        });
    }

    /// `count` names for new copies of `index`, not used by any object:
    /// the source's name without a trailing number, then 2, 3, and on.
    pub(super) fn fresh_instance_names(&self, index: usize, count: usize) -> Vec<String> {
        let base = self.objects[index].name.clone();
        let stem = instance_stem(&base);
        let mut taken: std::collections::HashSet<String> =
            self.objects.iter().map(|o| o.name.clone()).collect();
        let mut number = 2;
        (0..count)
            .map(|_| loop {
                let candidate = format!("{stem} {number}");
                number += 1;
                if taken.insert(candidate.clone()) {
                    break candidate;
                }
            })
            .collect()
    }

    /// The Inspector's Place linked copy: one linked copy of the active
    /// object beside it, made active.
    pub fn place_linked_copy(&mut self) -> Result<usize, String> {
        let at = beside(self.active());
        let made = self.instance_object(self.selected, &[at], true)?;
        self.focus_object();
        Ok(made[0])
    }

    /// Select every instance of the active object's template, the active
    /// object staying primary.
    pub fn select_instances(&mut self) {
        let Some(link) = &self.active().link else {
            return;
        };
        let members = self.instances_of(&link.template.id.clone());
        self.choose_objects(members, self.selected);
    }

    /// Drop the link: the object keeps the voxels it shows and is edited on
    /// its own from now on. One undo step; nothing happens when unlinked.
    pub fn make_independent(&mut self, index: usize) -> Result<bool, String> {
        let object = self
            .objects
            .get(index)
            .ok_or_else(|| format!("object index {index} is out of range"))?;
        if object.link.is_none() {
            return Ok(false);
        }
        self.commit();
        self.checkpoint();
        self.objects[index].link = None;
        self.commit();
        Ok(true)
    }

    /// Change an instance's overrides: its recolor pairs, and the template's
    /// name (shared by every instance). One undo step.
    pub fn set_instance(
        &mut self,
        index: usize,
        recolor: Option<Vec<(u8, u8)>>,
        template_name: Option<&str>,
    ) -> Result<(), String> {
        let object = self
            .objects
            .get(index)
            .ok_or_else(|| format!("object index {index} is out of range"))?;
        let Some(link) = &object.link else {
            return Err(format!("`{}` is not a linked instance", object.name));
        };
        let recolor = recolor.map(|pairs| normalize_recolor(&pairs)).transpose()?;
        let name = template_name
            .map(super::objects::check_object_name)
            .transpose()?;
        let template = link.template.clone();
        let id = template.id.clone();
        self.commit();
        self.checkpoint();
        if let Some(name) = name.filter(|name| *name != template.name) {
            let renamed = Arc::new(Template {
                id: id.clone(),
                name,
                cells: template.cells.clone(),
            });
            for object in &mut self.objects {
                if let Some(link) = object.link.as_mut().filter(|l| l.template.id == id) {
                    link.template = renamed.clone();
                }
            }
        }
        if let Some(recolor) = recolor {
            let object = &mut self.objects[index];
            let link = object.link.as_mut().expect("checked");
            if link.recolor != recolor {
                link.recolor = recolor;
                let cells = link.materialize();
                object.cells = cells.into();
                self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
            }
        }
        self.commit();
        Ok(())
    }

    /// Carry hand edits of linked objects into their templates and draw
    /// every instance of a changed template again. `before` is the
    /// document at the pending checkpoint, used to skip untouched objects
    /// without comparing their cells.
    pub(super) fn sync_links(&mut self, before: Option<&[Volume]>) -> SyncReport {
        self.sync_link_edits(before, None)
    }

    /// Preview a changed stroke without checkpointing again. Only the
    /// painting object can contribute writes; each pose is redrawn once.
    pub(super) fn preview_linked_stroke(&mut self) {
        if self.pending.is_some() && self.active().link.is_some() {
            self.sync_link_edits(None, Some(self.selected));
        }
    }

    fn sync_link_edits(&mut self, before: Option<&[Volume]>, source: Option<usize>) -> SyncReport {
        let mut report = SyncReport::default();
        if !self.has_links() {
            return report;
        }
        let aligned = before.filter(|old| old.len() == self.objects.len());
        // Template-space writes per template id, in document order.
        let mut edits: Vec<TemplateEdits> = Vec::new();
        for (index, object) in self.objects.iter().enumerate() {
            if source.is_some_and(|selected| selected != index) {
                continue;
            }
            let Some(link) = &object.link else {
                continue;
            };
            if let Some(old) = aligned.map(|old| &old[index]) {
                let unwritten =
                    old.cells.same(&object.cells) || object.cells.unwritten_since_checkpoint();
                if unwritten && old.link.as_ref() == Some(link) {
                    continue;
                }
            }
            let expected = link.materialize();
            if *object.cells == expected {
                continue;
            }
            // The cells of a scaled copy's block share one template cell, and
            // the last one written stays. So they go in a fixed order: the
            // map's own differs from run to run.
            let mut painted: Vec<(Cell, u8)> = object
                .cells
                .iter()
                .filter(|(cell, slot)| expected.get(cell) != Some(slot))
                .map(|(cell, slot)| (*cell, *slot))
                .collect();
            painted.sort_unstable();
            let mut writes: Vec<(Cell, Option<u8>)> = painted
                .into_iter()
                .map(|(cell, slot)| (link.to_template(cell), Some(link.source_slot(slot))))
                .collect();
            for cell in expected.keys() {
                if !object.cells.contains_key(cell) {
                    writes.push((link.to_template(*cell), None));
                }
            }
            match edits.iter_mut().find(|(id, _, _)| *id == link.template.id) {
                Some((_, _, list)) => list.extend(writes),
                None => edits.push((link.template.id.clone(), link.template.clone(), writes)),
            }
        }
        if edits.is_empty() {
            return report;
        }
        for (id, template, writes) in edits {
            let mut cells = template.cells.clone();
            for (cell, slot) in writes {
                match slot {
                    Some(slot) if slot != 0 => {
                        cells.insert(cell, slot);
                    }
                    _ => {
                        cells.remove(&cell);
                    }
                }
            }
            let template = Arc::new(Template {
                id: id.clone(),
                name: template.name.clone(),
                cells,
            });
            report.templates += 1;
            // One map per pose: instances that differ only in place share it.
            let mut drawn: Vec<(PoseKey, Cells)> = Vec::new();
            for object in &mut self.objects {
                let Some(link) = object.link.as_mut().filter(|l| l.template.id == id) else {
                    continue;
                };
                link.template = template.clone();
                let key = link.pose_key();
                let cells = match drawn.iter().find(|(k, _)| *k == key) {
                    Some((_, cells)) => cells.clone(),
                    None => {
                        let cells: Cells = link.materialize().into();
                        drawn.push((key, cells.clone()));
                        cells
                    }
                };
                if *object.cells != *cells {
                    object.cells = cells;
                    report.instances += 1;
                } else if !object.cells.same(&cells) {
                    // Equal: share the storage so the next sync is cheap.
                    object.cells = cells;
                }
            }
        }
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        report
    }

    /// After a load: instances of one template in one pose share one voxel
    /// map, as they do after an edit, so a large reopened forest costs one
    /// map per pose. Cells are equal by construction (a load keeps only
    /// links that match); unequal ones are left alone.
    pub(super) fn share_instance_maps(&mut self) {
        let mut drawn: Vec<(String, PoseKey, Cells)> = Vec::new();
        for object in &mut self.objects {
            let Some(link) = &object.link else {
                continue;
            };
            let key = link.pose_key();
            match drawn
                .iter()
                .find(|(id, k, _)| *id == link.template.id && *k == key)
            {
                Some((_, _, cells)) => {
                    if !object.cells.same(cells) && *object.cells == **cells {
                        object.cells = cells.clone();
                    }
                }
                None => drawn.push((link.template.id.clone(), key, object.cells.clone())),
            }
        }
    }

    /// The pose of a linked object after Object mode turned or flipped its
    /// cells by `map` (world cells).
    pub(super) fn turn_link(&mut self, index: usize, map: impl Fn(Cell) -> Cell) {
        let object = &mut self.objects[index];
        if let Some(link) = &object.link {
            object.link = Some(link.transformed(object.translation, map));
        }
    }
}

/// `Tree 3` names its copies `Tree 4`, `Tree 5`: the name without a
/// trailing number.
fn instance_stem(name: &str) -> &str {
    match name.rsplit_once(' ') {
        Some((stem, number)) if !stem.is_empty() && number.chars().all(|c| c.is_ascii_digit()) => {
            stem
        }
        _ => name,
    }
}

#[cfg(test)]
#[path = "../../tests/links.rs"]
mod tests;
