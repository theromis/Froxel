//! Hierarchy, groups, and snapping (`docs/scenes.md`).
//!
//! An object may name a parent object (`Volume.parent`, by name, as markers
//! name their object). Positions stay world cells, so parenting, unparenting,
//! and grouping never move anything: the world transform is kept by
//! construction. Moving, turning, flipping, or snapping a parent takes its
//! descendants along. A parent that would make a cycle is refused, and a
//! name two objects share cannot be a parent, since either could be meant.
//!
//! A group is an object, usually without voxels, that parents its members
//! (`group_objects`); `ungroup` hands its children to its own parent and
//! drops it when it holds nothing.
//!
//! Snapping moves an object (with its descendants) so its occupied minimum
//! corner lands on a grid, or so one of its connector markers meets another
//! object's connector.

use std::collections::HashMap;

use super::*;

/// Largest grid `snap_object` takes.
pub const MAX_GRID: i32 = 256;

impl Session {
    // Parent references are stored by name. Keep names unique while in use
    // as a parent, but preserve legacy scenes with duplicate leaf names.
    pub(super) fn check_parent_name(&self, index: Option<usize>, name: &str) -> Result<(), String> {
        let old = index.map(|i| self.objects[i].name.as_str());
        if old == Some(name) {
            return Ok(());
        }
        let used = |n: &str| self.objects.iter().any(|o| o.parent.as_deref() == Some(n));
        if used(name) || (old.is_some_and(used) && self.objects.iter().any(|o| o.name == name)) {
            return Err(tr_fmt!("A parent needs a unique name: {0}", name));
        }
        Ok(())
    }

    /// Each object's parent index: the first other object with the parent's
    /// name, `None` without a parent or when no object has that name.
    pub fn parent_indices(&self) -> Vec<Option<usize>> {
        let mut first: HashMap<&str, usize> = HashMap::new();
        for (index, object) in self.objects.iter().enumerate() {
            first.entry(object.name.as_str()).or_insert(index);
        }
        self.objects
            .iter()
            .enumerate()
            .map(|(index, object)| {
                let name = object.parent.as_deref()?;
                let found = *first.get(name)?;
                if found != index {
                    return Some(found);
                }
                // The object has its parent's name: take another of it.
                self.objects
                    .iter()
                    .enumerate()
                    .position(|(other, o)| other != index && o.name == name)
            })
            .collect()
    }

    pub fn parent_index(&self, index: usize) -> Option<usize> {
        self.parent_indices().get(index).copied().flatten()
    }

    /// Every object below `index`, nearest first; safe on a cycle a file
    /// may carry.
    pub fn descendants(&self, index: usize) -> Vec<usize> {
        let parents = self.parent_indices();
        let mut out = Vec::new();
        let mut frontier = vec![index];
        while let Some(at) = frontier.pop() {
            for (child, parent) in parents.iter().enumerate() {
                if *parent == Some(at) && child != index && !out.contains(&child) {
                    out.push(child);
                    frontier.push(child);
                }
            }
        }
        out
    }

    /// Objects in tree order with their depth, each once: roots in object
    /// order, every child right under its parent. An object on a cycle a
    /// damaged file carries is listed as a root.
    pub fn object_tree(&self) -> Vec<(usize, usize)> {
        let parents = self.parent_indices();
        let mut children: Vec<Vec<usize>> = vec![Vec::new(); parents.len()];
        for (child, parent) in parents.iter().enumerate() {
            if let Some(parent) = *parent {
                children[parent].push(child);
            }
        }
        let mut out = Vec::with_capacity(parents.len());
        let mut seen = vec![false; parents.len()];
        let visit = |root: usize, out: &mut Vec<(usize, usize)>, seen: &mut Vec<bool>| {
            let mut stack = vec![(root, 0)];
            while let Some((at, depth)) = stack.pop() {
                if seen[at] {
                    continue;
                }
                seen[at] = true;
                out.push((at, depth));
                for &child in children[at].iter().rev() {
                    stack.push((child, depth + 1));
                }
            }
        };
        for (index, parent) in parents.iter().enumerate() {
            if parent.is_none() {
                visit(index, &mut out, &mut seen);
            }
        }
        for index in 0..parents.len() {
            if !seen[index] {
                visit(index, &mut out, &mut seen);
            }
        }
        out
    }

    /// `members` and every descendant of them, each once, members first.
    pub fn with_descendants(&self, members: &[usize]) -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        for &member in members {
            if member < self.objects.len() && !out.contains(&member) {
                out.push(member);
            }
        }
        for &member in members {
            if member >= self.objects.len() {
                continue;
            }
            for below in self.descendants(member) {
                if !out.contains(&below) {
                    out.push(below);
                }
            }
        }
        out
    }

    /// The refusal for parenting `child` to `parent`, if any.
    fn check_parent(&self, child: usize, parent: usize) -> Result<(), String> {
        let count = self.objects.len();
        if child >= count || parent >= count {
            return Err(format!("object index is out of range ({count} objects)"));
        }
        if child == parent {
            return Err(format!(
                "`{}` cannot be its own parent",
                self.objects[child].name
            ));
        }
        let name = &self.objects[parent].name;
        let shared = self.objects.iter().filter(|o| &o.name == name).count();
        if shared > 1 {
            return Err(format!(
                "{shared} objects are named `{name}`; rename one before using it as a parent"
            ));
        }
        if self.descendants(child).contains(&parent) {
            return Err(format!(
                "`{name}` is inside `{}`; that parent would make a cycle",
                self.objects[child].name
            ));
        }
        Ok(())
    }

    /// Parent `child` to `parent`, or unparent it. Nothing moves: positions
    /// are world cells. One undo step.
    pub fn set_parent(&mut self, child: usize, parent: Option<usize>) -> Result<(), String> {
        if child >= self.objects.len() {
            return Err(format!(
                "object index {child} is out of range ({} objects)",
                self.objects.len()
            ));
        }
        if let Some(parent) = parent {
            self.check_parent(child, parent)?;
        }
        let name = parent.map(|p| self.objects[p].name.clone());
        if self.objects[child].parent == name {
            return Ok(());
        }
        self.commit();
        self.checkpoint();
        self.objects[child].parent = name;
        self.commit();
        Ok(())
    }

    /// A new object without voxels that parents `members`, at the lowest
    /// corner of their occupied cells. A member whose parent is another
    /// member keeps it. The group takes the members' common parent, if they
    /// share one. One undo step; returns the group's index.
    pub fn group_objects(
        &mut self,
        members: &[usize],
        name: Option<&str>,
    ) -> Result<usize, String> {
        if members.is_empty() {
            return Err("objects names at least one object to group".into());
        }
        let count = self.objects.len();
        let mut unique: Vec<usize> = Vec::new();
        for &member in members {
            if member >= count {
                return Err(format!(
                    "object index {member} is out of range ({count} objects)"
                ));
            }
            if !unique.contains(&member) {
                unique.push(member);
            }
        }
        let name = match name {
            Some(name) => super::objects::check_object_name(name)?,
            None => self.fresh_group_name(),
        };
        if self.objects.iter().any(|o| o.name == name) {
            return Err(format!("an object is already named `{name}`"));
        }
        let parents = self.parent_indices();
        let inside = |m: usize| {
            let mut at = parents[m];
            let mut steps = 0;
            while let Some(p) = at {
                if unique.contains(&p) {
                    return true;
                }
                steps += 1;
                if steps > count {
                    break;
                }
                at = parents[p];
            }
            false
        };
        let tops: Vec<usize> = unique.iter().copied().filter(|&m| !inside(m)).collect();
        let shared = tops
            .first()
            .map(|&m| self.objects[m].parent.clone())
            .filter(|first| tops.iter().all(|&m| self.objects[m].parent == *first))
            .flatten();
        let corner = tops
            .iter()
            .map(|&m| world_min(&self.objects[m]))
            .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.min(b.2)))
            .unwrap_or((0, 0, 0));
        self.transaction(|doc| {
            doc.objects.push(Volume {
                name: name.clone(),
                cells: HashMap::new().into(),
                translation: corner,
                box_min: (0, 0, 0),
                dims: (0, 0, 0),
                rot: super::vox::ROT_IDENTITY,
                pivot: (0, 0, 0),
                model_dims: (0, 0, 0),
                hidden: false,
                file: None,
                bone: None,
                script: Default::default(),
                strands: Vec::new(),
                skin: None,
                modifiers: None,
                link: None,
                parent: shared,
            });
            for &m in &tops {
                doc.objects[m].parent = Some(name.clone());
            }
            Ok(())
        })?;
        let group = self.objects.len() - 1;
        self.choose_objects(self.with_descendants(&[group]), group);
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        Ok(group)
    }

    fn fresh_group_name(&self) -> String {
        (1..)
            .map(|n| format!("Group {n}"))
            .find(|name| self.objects.iter().all(|o| &o.name != name))
            .expect("a free name")
    }

    /// Hand `index`'s children to its parent (positions stay), and drop it
    /// only when it holds no model data or attachments. One undo step;
    /// returns whether the object was removed.
    pub fn ungroup(&mut self, index: usize) -> Result<bool, String> {
        if index >= self.objects.len() {
            return Err(format!(
                "object index {index} is out of range ({} objects)",
                self.objects.len()
            ));
        }
        let children: Vec<usize> = self
            .parent_indices()
            .iter()
            .enumerate()
            .filter(|(_, p)| **p == Some(index))
            .map(|(child, _)| child)
            .collect();
        let object = &self.objects[index];
        let removable = object.cells.is_empty()
            && object.script.source.is_empty()
            && object.bone.is_none()
            && object.skin.is_none()
            && !self.markers.iter().any(|m| m.object == object.name)
            && object.modifiers.is_none()
            && object.link.is_none()
            && object.strands.is_empty()
            && self.objects.len() > 1;
        if children.is_empty() && !removable {
            return Ok(false);
        }
        let up = object.parent.clone();
        self.transaction(|doc| {
            for &child in &children {
                doc.objects[child].parent = up.clone();
            }
            if removable {
                doc.remove_object(index)?;
            }
            Ok(())
        })?;
        Ok(removable)
    }

    /// Before `index` leaves the document: its children take its parent.
    pub(super) fn lift_children(&mut self, index: usize) {
        let up = self.objects[index].parent.clone();
        let parents = self.parent_indices();
        for (child, parent) in parents.into_iter().enumerate() {
            if parent == Some(index) {
                self.objects[child].parent = up.clone();
            }
        }
    }

    /// After an object was renamed from `from`: children that named it
    /// follow, unless another object still has the old name.
    pub(super) fn rename_children(&mut self, from: &str, to: &str) {
        if self.objects.iter().any(|o| o.name == from) {
            return;
        }
        for object in &mut self.objects {
            if object.parent.as_deref() == Some(from) {
                object.parent = Some(to.to_string());
            }
        }
    }

    /// Move one object by `delta` cells, its pivot with it.
    pub(super) fn shift_object(&mut self, index: usize, delta: Cell) {
        let object = &mut self.objects[index];
        object.translation = (
            object.translation.0 + delta.0,
            object.translation.1 + delta.1,
            object.translation.2 + delta.2,
        );
        if object.model_dims != (0, 0, 0) {
            object.pivot = (
                object.pivot.0 + delta.0,
                object.pivot.1 + delta.1,
                object.pivot.2 + delta.2,
            );
        }
    }

    /// Move `index` and its descendants by `delta`, as one undo step.
    fn move_tree(&mut self, index: usize, delta: Cell) -> Result<(), String> {
        let moved = self.with_descendants(&[index]);
        for &m in &moved {
            let t = self.objects[m].translation;
            for v in [t.0 + delta.0, t.1 + delta.1, t.2 + delta.2] {
                if !(-1024..=1023).contains(&v) {
                    return Err(format!(
                        "snapping would move `{}` outside -1024..=1023",
                        self.objects[m].name
                    ));
                }
            }
        }
        if delta == (0, 0, 0) {
            return Ok(());
        }
        self.commit();
        self.checkpoint();
        for m in moved {
            self.shift_object(m, delta);
        }
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        self.commit();
        Ok(())
    }

    /// Move `index` (and its descendants) so the lowest corner of its
    /// occupied cells (its position, without voxels) lands on a multiple of
    /// `grid`. Returns the move.
    pub fn snap_to_grid(&mut self, index: usize, grid: i32) -> Result<Cell, String> {
        if !(1..=MAX_GRID).contains(&grid) {
            return Err(format!("grid must be 1..={MAX_GRID} cells"));
        }
        let object = self
            .objects
            .get(index)
            .ok_or_else(|| format!("object index {index} is out of range"))?;
        let corner = world_min(object);
        let snap = |v: i32| (v + grid / 2).div_euclid(grid) * grid - v;
        let delta = (snap(corner.0), snap(corner.1), snap(corner.2));
        self.move_tree(index, delta)?;
        Ok(delta)
    }

    /// Move the object owning connector `connector` (and its descendants)
    /// so that connector meets connector `to` of another object, to the
    /// nearest cell. Returns the moved object, the move, and whether the
    /// two connectors face each other.
    pub fn snap_connector(
        &mut self,
        connector: &str,
        to: &str,
    ) -> Result<(usize, Cell, bool), String> {
        let (index, at, direction) = self.connector_world(connector)?;
        let (target, goal, facing) = self.connector_world(to)?;
        if index == target || self.descendants(index).contains(&target) {
            return Err(format!(
                "`{to}` moves with `{connector}`; snap to a connector of another object"
            ));
        }
        let delta = (
            (goal[0] - at[0]).round() as i32,
            (goal[1] - at[1]).round() as i32,
            (goal[2] - at[2]).round() as i32,
        );
        self.move_tree(index, delta)?;
        let dot: f32 = (0..3).map(|i| direction[i] * facing[i]).sum();
        let length = |v: [f32; 3]| v.iter().map(|x| x * x).sum::<f32>().sqrt();
        let opposed = dot < -0.99 * length(direction) * length(facing);
        Ok((index, delta, opposed))
    }

    /// A connector marker's object, its world point, and its direction.
    fn connector_world(&self, name: &str) -> Result<(usize, [f32; 3], [f32; 3]), String> {
        let marker = self
            .markers
            .iter()
            .find(|m| m.name == name)
            .ok_or_else(|| format!("there is no marker named `{name}`"))?;
        let MarkerKind::Connector { at, direction } = marker.kind else {
            return Err(format!("marker `{name}` is not a connector"));
        };
        let index = self
            .objects
            .iter()
            .position(|o| o.name == marker.object)
            .ok_or_else(|| format!("connector `{name}` has no object"))?;
        let t = self.objects[index].translation;
        Ok((
            index,
            [at[0] + t.0 as f32, at[1] + t.1 as f32, at[2] + t.2 as f32],
            direction,
        ))
    }
}

/// The lowest world corner of an object's occupied cells, or its position
/// when it has none.
fn world_min(object: &Volume) -> Cell {
    let t = object.translation;
    occupied_bounds(&object.cells)
        .map(|(min, _)| (min.0 + t.0, min.1 + t.1, min.2 + t.2))
        .unwrap_or(t)
}

#[cfg(test)]
#[path = "../../tests/hierarchy.rs"]
mod tests;
