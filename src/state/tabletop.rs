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
    Release,
    /// Press and release in one call: a tap that places one cell.
    Tap,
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
    /// stamps, and a release stamps, commits and leaves one undo step.
    pub(crate) fn tabletop_pointer(&mut self, phase: Phase, ray: (Vec3, Vec3)) {
        let drag = ToolDrag {
            rays: vec![ray],
            face_steps: 1,
            marquee: None,
            shift: false,
            object_band: None,
        };
        let (pressed, released) = match phase {
            Phase::Press => (true, false),
            Phase::Drag => (false, false),
            Phase::Release => (false, true),
            Phase::Tap => (true, true),
        };
        self.pointer(
            PointerInput {
                inside: true,
                primary_down: phase != Phase::Release,
                primary_pressed: pressed,
                primary_released: released,
                secondary_down: false,
                secondary_pressed: false,
                middle_down: false,
                middle_pressed: false,
                space: false,
                delta: glam::Vec2::ZERO,
                scroll: 0.0,
                ray: Some(ray),
            },
            &drag,
            false,
            false,
        );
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
