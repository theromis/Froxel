//! Frame Selected and Frame All: point the viewport camera at the
//! selection or at every shown object, keeping the current angle.
//!
//! Frame All covers the objects that are drawn: hidden ones (a scene's
//! templates, say) are left out unless nothing is shown. Frame Selected
//! covers the chosen objects in Object mode and the picked voxels in Model
//! mode, else the active object.

use glam::Vec3;

use super::*;

/// How far the camera stands, in multiples of the framed box's longest side.
const FRAMING: f32 = 2.4;
/// The farthest the camera stands from its target, in cells.
pub(crate) const MAX_DISTANCE: f32 = 2000.0;

impl Session {
    /// The world box of every shown object, or of every object when all
    /// are hidden.
    pub fn shown_bounds(&self) -> Option<(Cell, Cell)> {
        let shown: Vec<usize> = (0..self.objects.len())
            .filter(|&index| !self.objects[index].hidden)
            .collect();
        self.objects_bounds(shown).or_else(|| self.world_bounds())
    }

    /// Centre the camera on the inclusive box `min..=max` at the framing
    /// distance.
    pub(crate) fn aim_box(&mut self, min: Cell, max: Cell) {
        self.target = Vec3::new(
            (min.0 + max.0 + 1) as f32 * 0.5,
            (min.1 + max.1 + 1) as f32 * 0.5,
            (min.2 + max.2 + 1) as f32 * 0.5,
        );
        let ext = (max.0 - min.0).max(max.1 - min.1).max(max.2 - min.2) as f32 + 1.0;
        self.distance = (ext * FRAMING).clamp(6.0, MAX_DISTANCE);
    }

    /// Frame every shown object from the current angle. False when the
    /// scene is empty.
    pub fn frame_all(&mut self) -> bool {
        let Some((min, max)) = self.shown_bounds() else {
            self.status = tr_mark!("Nothing to frame: the scene is empty.").into();
            return false;
        };
        self.aim_box(min, max);
        true
    }

    /// The world box Frame Selected shows: the picked voxels in Model mode,
    /// the chosen objects in Object mode, else the active object.
    pub fn selection_bounds(&self) -> Option<(Cell, Cell)> {
        if self.editor_mode == EditorMode::Model && !self.picked.is_empty() {
            let t = self.active().translation;
            let mut cells = self
                .picked
                .iter()
                .map(|c| (c.0 + t.0, c.1 + t.1, c.2 + t.2));
            let first = cells.next()?;
            let (mut min, mut max) = (first, first);
            for c in cells {
                min = (min.0.min(c.0), min.1.min(c.1), min.2.min(c.2));
                max = (max.0.max(c.0), max.1.max(c.1), max.2.max(c.2));
            }
            return Some((min, max));
        }
        if self.editor_mode == EditorMode::Object && !self.object_selection.is_empty() {
            if let Some(found) = self.objects_bounds(self.object_selection.iter().copied()) {
                return Some(found);
            }
        }
        self.objects_bounds([self.selected])
    }

    /// Frame the selection from the current angle. False when it holds
    /// nothing to show.
    pub fn frame_selection(&mut self) -> bool {
        let Some((min, max)) = self.selection_bounds() else {
            self.status = tr_mark!("Nothing to frame: the selection is empty.").into();
            return false;
        };
        self.aim_box(min, max);
        true
    }

    /// Make object `index` active and frame it, as a double click on its
    /// row of the Objects tree does.
    pub fn frame_object(&mut self, index: usize) {
        if index >= self.objects.len() {
            return;
        }
        self.select_object(index);
        if let Some((min, max)) = self.objects_bounds([index]) {
            self.aim_box(min, max);
        }
    }
}

#[cfg(test)]
#[path = "../../tests/framing.rs"]
mod tests;
