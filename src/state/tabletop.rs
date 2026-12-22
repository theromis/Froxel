//! The session side of the visionOS tabletop (`crate::tabletop`): the few
//! hooks it needs into editing state that is private to `state`, built on
//! the functions the window's pointer already uses. Nothing here edits
//! voxels its own way: a pinch is a [`Session::pointer`] press, drag and
//! release, and a cancel is [`Session::cancel_stroke`].

use glam::Vec3;

use super::geom::raycast;
use super::*;

/// What a pinch at a ray would edit: the face the active object's cells
/// (or the ground under them) show to the ray, and the cell the active
/// tool mode writes there. Cells are the active object's local cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub cell: Cell,
    pub normal: Cell,
    pub write: Cell,
    /// The ray missed every cell and landed on the object's z = 0 ground.
    pub ground: bool,
}

/// The pointer phase a tabletop pinch sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Press,
    Drag,
    /// Release without a ray: commit what the stroke wrote, stamping
    /// nothing more, so the cells clipped to the build box stay clipped (a
    /// tap is `Press` then `Finish`, a stroke's end `Drag` then `Finish`).
    Finish,
}

impl Session {
    /// A new document of one empty object, the way the tabletop starts:
    /// the editor's default palette and materials, no history, clean.
    pub(crate) fn tabletop_blank(&mut self) {
        self.new_document();
        let object = &mut self.objects[0];
        object.name = "Tabletop".into();
        object.cells = HashMap::new().into();
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        self.mark_clean();
    }

    /// Take the document as it is for clean: a library copy nobody has
    /// edited loses nothing when another model replaces it.
    pub(crate) fn tabletop_accept(&mut self) {
        self.mark_clean();
    }

    /// Where a pinch along the world ray `(origin, dir)` would edit, aimed
    /// the way the Brush aims: at the cells as they were when the stroke in
    /// progress began, or at the live cells, then at the ground for Add.
    pub(crate) fn tabletop_target(&self, origin: Vec3, dir: Vec3) -> Option<Target> {
        let (origin, dir) = self.ray_to_local(self.selected, origin, dir);
        let cells = match &self.stroke {
            Some(stroke) => &stroke.base,
            None => &self.active().cells,
        };
        let (hit, ground) = match raycast(cells, origin, dir) {
            Some(hit) => (hit, false),
            None => (self.ground_pick(origin, dir)?, true),
        };
        Some(Target {
            cell: hit.cell,
            normal: hit.normal,
            write: self.place(hit),
            ground,
        })
    }

    /// One pinch phase at a world ray, through [`Session::pointer`] as the
    /// window's primary button: a press checkpoints and stamps, a drag
    /// stamps, and a finish commits, leaving one undo step.
    pub(crate) fn tabletop_pointer(&mut self, phase: Phase, ray: (Vec3, Vec3)) {
        let ray = (phase != Phase::Finish).then_some(ray);
        let drag = ToolDrag {
            rays: ray.into_iter().collect(),
            face_steps: 1,
            marquee: None,
            shift: false,
            object_band: None,
        };
        let (pressed, released) = match phase {
            Phase::Press => (true, false),
            Phase::Drag => (false, false),
            Phase::Finish => (false, true),
        };
        self.pointer(
            PointerInput {
                inside: true,
                primary_down: phase != Phase::Finish,
                primary_pressed: pressed,
                primary_released: released,
                secondary_down: false,
                secondary_pressed: false,
                middle_down: false,
                middle_pressed: false,
                space: false,
                delta: glam::Vec2::ZERO,
                scroll: 0.0,
                ray,
            },
            &drag,
            false,
            false,
        );
    }

    /// Put back every cell outside `inside` (local cells) that the stroke in
    /// progress changed, so a wide brush or its mirror never writes into the
    /// table or past the build box. Returns whether a cell was put back.
    pub(crate) fn tabletop_clip(&mut self, inside: impl Fn(Cell) -> bool) -> bool {
        let Some(stroke) = &self.stroke else {
            return false;
        };
        let live = &self.active().cells;
        let mut fixes: Vec<(Cell, u8)> = Vec::new();
        for (&cell, &slot) in live.iter() {
            if !inside(cell) && stroke.base.get(&cell) != Some(&slot) {
                fixes.push((cell, stroke.base.get(&cell).copied().unwrap_or(0)));
            }
        }
        for (&cell, &slot) in stroke.base.iter() {
            if !inside(cell) && !live.contains_key(&cell) {
                fixes.push((cell, slot));
            }
        }
        let mut changed = false;
        for (cell, slot) in fixes {
            changed |= self.write_cell(cell, slot);
        }
        if changed {
            self.preview_linked_stroke();
            self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        }
        changed
    }

    /// The brush's cells around `write` (local cells), as a stamp writes
    /// them: the editor's footprint on the axis of the face `normal`.
    pub(crate) fn tabletop_footprint(&self, write: Cell, normal: Cell) -> Vec<Cell> {
        let axis = if normal.0 != 0 {
            0
        } else if normal.1 != 0 {
            1
        } else {
            2
        };
        super::geom::footprint(self.brush_size, self.brush_shape, self.brush_3d)
            .into_iter()
            .map(|(u, v, w)| {
                let (dx, dy, dz) = match axis {
                    0 => (w, u, v),
                    1 => (u, w, v),
                    _ => (u, v, w),
                };
                (write.0 + dx, write.1 + dy, write.2 + dz)
            })
            .collect()
    }

    /// A stroke is in progress: pressed and not yet released or cancelled.
    pub(crate) fn tabletop_stroking(&self) -> bool {
        self.grab == Grab::Paint
    }

    /// Undo steps that can be undone and redone.
    pub(crate) fn tabletop_history(&self) -> (usize, usize) {
        (self.undo.len(), self.redo.len())
    }
}
