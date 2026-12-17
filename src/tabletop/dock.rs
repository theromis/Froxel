//! The palette that floats beside a hand: colours, brush size and mirror
//! within reach while building with bare hands.
//!
//! A hand that turns its palm toward the eyes (and is not holding a pinch)
//! carries the dock: a small grid a few centimetres off the palm, facing the
//! eyes. The other hand's cursor hovers its items, and a pinch on one picks
//! it (a colour, a smaller or larger brush, mirror across X or Y). A pinch on
//! the dock never edits the model, and the hand that carries the dock does
//! not edit either, so turning a hand over to choose a colour paints
//! nothing. Everything here is decided in Rust; the shell draws the items
//! where [`Dock`] says.

use glam::{Mat4, Vec3};

use super::hands::{Chirality, Skeleton, WRIST};
use super::Tabletop;

/// `ar_hand_skeleton_joint_name_t` joints the palm is read from.
pub const INDEX_KNUCKLE: usize = 6;
pub const LITTLE_KNUCKLE: usize = 21;
/// Colour swatches on the dock.
pub const SWATCHES: usize = 8;
/// Items per row, the distance between item centres, and an item's radius,
/// metres.
pub const COLUMNS: usize = 4;
pub const PITCH: f32 = 0.024;
pub const ITEM_RADIUS: f32 = 0.009;
/// A cursor this near an item's centre hovers it, metres.
pub const HOVER_RADIUS: f32 = 0.014;
/// The dock's distance off the palm along its normal, metres.
pub const LIFT: f32 = 0.06;
/// How squarely the palm must face the eyes (cosine) to show the dock, and
/// how far it may turn away before the dock hides.
pub const SHOW_FACING: f32 = 0.6;
pub const HIDE_FACING: f32 = 0.35;
/// The largest brush edge, cells.
pub const MAX_BRUSH: i32 = 8;

/// What picking an item does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Slot(u8),
    SizeDown,
    SizeUp,
    MirrorX,
    MirrorY,
}

impl Action {
    /// The C ABI's `FX_DOCK_*` kind.
    pub fn kind(self) -> u8 {
        match self {
            Action::Slot(_) => 0,
            Action::SizeDown => 1,
            Action::SizeUp => 2,
            Action::MirrorX => 3,
            Action::MirrorY => 4,
        }
    }
}

/// One item on the dock, in room metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Item {
    pub action: Action,
    pub centre: Vec3,
    /// The chosen colour, or a mirror that is on.
    pub active: bool,
    /// Picking it would change nothing (the brush at its smallest or
    /// largest).
    pub disabled: bool,
}

/// The dock as the last hand frame left it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dock {
    /// The hand that carries it; `None` when hidden.
    pub hand: Option<Chirality>,
    /// The dock's room transform: origin at its centre, +Z toward the eyes.
    pub frame: Mat4,
    pub items: Vec<Item>,
    /// The item the other hand's cursor is on.
    pub hovered: Option<usize>,
    /// Each hand's palm faced the eyes last frame (hysteresis).
    facing: [bool; 2],
    // Keep large linked scenes out of the per-frame voxel counting path.
    swatch_key: Option<(u64, u8)>,
    swatches: Vec<u8>,
}

/// The palm's centre and its normal (out of the palm), when the wrist and
/// the index and little knuckles are tracked.
pub fn palm(skeleton: &Skeleton) -> Option<(Vec3, Vec3)> {
    let w = skeleton.joint(WRIST)?;
    let i = skeleton.joint(INDEX_KNUCKLE)?;
    let l = skeleton.joint(LITTLE_KNUCKLE)?;
    // Right hand, palm toward the eyes, fingers up: the index knuckle is
    // on the thumb side, so (index − wrist) × (little − wrist) points out
    // of the palm; the left hand mirrors it.
    let n = match skeleton.chirality {
        Chirality::Right => (i - w).cross(l - w),
        Chirality::Left => (l - w).cross(i - w),
    }
    .normalize_or_zero();
    (n != Vec3::ZERO).then(|| ((w + i + l) / 3.0, n))
}

impl Tabletop {
    pub fn dock(&self) -> &Dock {
        &self.dock
    }

    /// The colours the dock offers: the document's slots, most used first,
    /// then the palette's first slots, with the chosen one always there.
    pub fn dock_slots(&self) -> Vec<u8> {
        let mut counts = [0usize; 256];
        for object in self.session.objects.iter().filter(|o| !o.hidden) {
            for &slot in object.cells.values() {
                counts[slot as usize] += 1;
            }
        }
        let mut used: Vec<u8> = (1..=255u8).filter(|s| counts[*s as usize] > 0).collect();
        used.sort_by_key(|s| (std::cmp::Reverse(counts[*s as usize]), *s));
        used.truncate(SWATCHES);
        let mut slot = 1u8;
        while used.len() < SWATCHES {
            if !used.contains(&slot) {
                used.push(slot);
            }
            slot = slot.saturating_add(1);
            if slot == 255 {
                break;
            }
        }
        let active = self.session.active_slot;
        if active != 0 && !used.contains(&active) {
            used.pop();
            used.insert(0, active);
        }
        used
    }

    /// Lay the dock out for this frame from both skeletons and the head.
    /// The hand that owns an edit, or holds a pinch, carries no dock.
    pub(super) fn update_dock(&mut self, skeletons: &[Skeleton]) {
        let eye = self.head.map(|m| m.w_axis.truncate());
        let mut carrier = None;
        for chirality in [Chirality::Left, Chirality::Right] {
            let i = chirality as usize;
            let skeleton = skeletons.iter().find(|s| s.chirality == chirality);
            let facing = match (eye, skeleton.and_then(palm)) {
                (Some(eye), Some((centre, normal))) => {
                    let cos = normal.dot((eye - centre).normalize_or_zero());
                    let limit = if self.dock.facing[i] {
                        HIDE_FACING
                    } else {
                        SHOW_FACING
                    };
                    (cos >= limit).then_some((centre, normal))
                }
                _ => None,
            };
            self.dock.facing[i] = facing.is_some();
            let busy = self.hands.owner() == Some(chirality) || self.hands.pinched(chirality);
            if carrier.is_none() && !busy && self.grab.is_none() {
                if let (Some((centre, normal)), Some(eye)) = (facing, eye) {
                    carrier = Some((chirality, centre + normal * LIFT, eye));
                }
            }
        }
        let Some((hand, centre, eye)) = carrier else {
            self.dock.hand = None;
            self.dock.items.clear();
            self.dock.hovered = None;
            return;
        };
        let z = (eye - centre).normalize_or(Vec3::Z);
        let x = Vec3::Y.cross(z).normalize_or(Vec3::X);
        let y = z.cross(x);
        let frame = Mat4::from_cols(
            x.extend(0.0),
            y.extend(0.0),
            z.extend(0.0),
            centre.extend(1.0),
        );
        let key = (self.session.mesh_epoch, self.session.active_slot);
        if self.dock.swatch_key != Some(key) {
            self.dock.swatches = self.dock_slots();
            self.dock.swatch_key = Some(key);
        }
        let mut actions: Vec<(Action, bool, bool)> = self
            .dock
            .swatches
            .iter()
            .copied()
            .map(|s| (Action::Slot(s), s == self.session.active_slot, false))
            .collect();
        let size = self.brush_size();
        actions.push((Action::SizeDown, false, size <= 1));
        actions.push((Action::SizeUp, false, size >= MAX_BRUSH));
        actions.push((Action::MirrorX, self.mirror == Some(0), false));
        actions.push((Action::MirrorY, self.mirror == Some(1), false));
        let rows = actions.len().div_ceil(COLUMNS);
        let items = actions
            .into_iter()
            .enumerate()
            .map(|(n, (action, active, disabled))| {
                let (row, col) = (n / COLUMNS, n % COLUMNS);
                let local = Vec3::new(
                    (col as f32 - (COLUMNS as f32 - 1.0) * 0.5) * PITCH,
                    ((rows as f32 - 1.0) * 0.5 - row as f32) * PITCH,
                    0.0,
                );
                Item {
                    action,
                    centre: frame.transform_point3(local),
                    active,
                    disabled,
                }
            })
            .collect();
        self.dock.hand = Some(hand);
        self.dock.frame = frame;
        self.dock.items = items;
        self.dock.hovered = None;
    }

    /// The dock item a cursor of `hand` is on: never the carrier's own.
    pub(super) fn dock_hover(&mut self, hand: Chirality, cursor: Vec3) -> Option<usize> {
        if self.dock.hand.is_none_or(|h| h == hand) {
            return None;
        }
        let hit = self
            .dock
            .items
            .iter()
            .enumerate()
            .map(|(n, item)| (n, item.centre.distance(cursor)))
            .filter(|(_, d)| *d <= HOVER_RADIUS)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(n, _)| n);
        if hit.is_some() {
            self.dock.hovered = hit;
        }
        hit
    }

    /// Do what dock item `n` says. Returns whether anything changed.
    pub(super) fn dock_pick(&mut self, n: usize) -> bool {
        let Some(item) = self.dock.items.get(n).copied() else {
            return false;
        };
        match item.action {
            Action::Slot(slot) => self.session.active_slot != slot && self.set_slot(slot),
            Action::SizeDown => self.set_brush_size(self.brush_size() - 1),
            Action::SizeUp => self.set_brush_size(self.brush_size() + 1),
            Action::MirrorX => self.set_mirror(if self.mirror == Some(0) {
                None
            } else {
                Some(0)
            }),
            Action::MirrorY => self.set_mirror(if self.mirror == Some(1) {
                None
            } else {
                Some(1)
            }),
        }
    }
}
