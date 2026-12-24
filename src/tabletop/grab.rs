//! Two-hand move, turn and scale of the placed model.
//!
//! Two pinches at once (two system pinches, or both tracked hands) hold
//! the model instead of editing it. Their grip points are kept on the level
//! (only room X and Z count), and the placement follows the pair the way
//! two fingers move a photo: the midpoint carries the model, the line
//! between the hands turns it about up, and its length scales the cell
//! edge (within [`placement::MIN_CELL`] and [`placement::MAX_CELL`]). The
//! model's base stays on the table: the height never changes.
//!
//! Starting a grab cancels any stroke in progress (its cells are put back),
//! so a hand that began painting before the other joined writes nothing.
//! Releasing either hand keeps the new placement ([`Outcome::Moved`]; the
//! shell moves its world anchor there); a system cancel, a lost hand, lost
//! tracking, a mode change, Undo or leaving the space puts the model back
//! where the grab found it. The other hand stays ignored until it opens.

use glam::{Quat, Vec2, Vec3};

use super::placement::{self, Placement, Pose};
use super::{Outcome, Stage, Tabletop};

/// Hands closer than this on the level, metres, only move the model: the
/// turn and the scale of so short a line would jump.
pub const MIN_SPAN: f32 = 0.04;

/// A grab in progress: the two pinch ids, their grip points when it began
/// and now (room metres), and the placement it began from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grab {
    pub a: u32,
    pub b: u32,
    a0: Vec3,
    b0: Vec3,
    a1: Vec3,
    b1: Vec3,
    pub start: Placement,
}

impl Grab {
    pub fn holds(&self, id: u32) -> bool {
        self.a == id || self.b == id
    }
}

fn level(v: Vec3) -> Vec2 {
    Vec2::new(v.x, v.z)
}

/// The placement `start` becomes when the grip points `a0`, `b0` move to
/// `a1`, `b1`: a similarity on the level about the hands' midpoint. The
/// yaw follows the convention of [`placement::facing_yaw`] (the angle of
/// `atan2(x, z)`), so a turn of the hands turns the model by as much.
pub fn grabbed(start: Placement, a0: Vec3, b0: Vec3, a1: Vec3, b1: Vec3) -> Placement {
    let d0 = level(b0 - a0);
    let d1 = level(b1 - a1);
    let (scale, turn) = if d0.length() >= MIN_SPAN && d1.length() >= MIN_SPAN {
        (
            d1.length() / d0.length(),
            d1.x.atan2(d1.y) - d0.x.atan2(d0.y),
        )
    } else {
        (1.0, 0.0)
    };
    let cell = placement::clamp_cell(start.cell * scale);
    let scale = cell / start.cell;
    let m0 = (a0 + b0) * 0.5;
    let m1 = (a1 + b1) * 0.5;
    let mut offset = start.pose.at - m0;
    offset.y = 0.0;
    let moved = m1 + Quat::from_rotation_y(turn) * (offset * scale);
    let at = Vec3::new(moved.x, start.pose.at.y, moved.z);
    if !at.is_finite() || !turn.is_finite() {
        return start;
    }
    Placement {
        pose: Pose {
            at,
            yaw: wrap(start.pose.yaw + turn),
        },
        cell,
        focus: start.focus,
    }
}

/// An angle in (−π, π].
fn wrap(angle: f32) -> f32 {
    let full = std::f32::consts::TAU;
    let a = angle.rem_euclid(full);
    if a > std::f32::consts::PI {
        a - full
    } else {
        a
    }
}

impl Tabletop {
    /// The grab in progress, if any.
    pub fn grab(&self) -> Option<Grab> {
        self.grab
    }

    /// Bumped each time a grab leaves the model somewhere new: the shell
    /// moves its world anchor to [`Tabletop::placement`] when it changes.
    pub fn placement_epoch(&self) -> u32 {
        self.placement_epoch
    }

    /// Whether two pinches may hold the model now: confirmed and tracked.
    /// Lock stops edits, not moves.
    pub(super) fn can_grab(&self) -> bool {
        self.stage == Stage::Placed
    }

    /// Where a system pinch's room ray holds the model: on the level of the
    /// table top, or half a metre along the ray when it does not go down.
    pub(super) fn grip_point(&self, origin: Vec3, dir: Vec3) -> Vec3 {
        placement::hit_height(self.placement.pose.at.y, origin, dir)
            .filter(|p| p.distance(origin) < 5.0)
            .unwrap_or(origin + dir.normalize_or_zero() * 0.5)
    }

    /// Two pinches hold the model: any stroke is dropped (its cells put
    /// back) and the placement follows the pair from now on.
    pub(super) fn grab_start(&mut self, a: u32, pa: Vec3, b: u32, pb: Vec3) -> Outcome {
        self.drop_stroke();
        self.hands.interrupt();
        self.grab = Some(Grab {
            a,
            b,
            a0: pa,
            b0: pb,
            a1: pa,
            b1: pb,
            start: self.placement,
        });
        self.status = tr!("Move, turn or scale with both hands.").into();
        Outcome::Grabbed
    }

    /// One grip point of the grab moved.
    pub(super) fn grab_move(&mut self, id: u32, point: Vec3) -> Outcome {
        let Some(mut grab) = self.grab else {
            return Outcome::Ignored;
        };
        if !point.is_finite() {
            return Outcome::Grabbed;
        }
        if grab.a == id {
            grab.a1 = point;
        } else if grab.b == id {
            grab.b1 = point;
        } else {
            return Outcome::Ignored;
        }
        self.grab = Some(grab);
        self.placement = grabbed(grab.start, grab.a0, grab.b0, grab.a1, grab.b1);
        Outcome::Grabbed
    }

    /// Both grip points moved in one frame (the hands).
    pub(super) fn grab_move_both(&mut self, pa: Vec3, pb: Vec3) {
        if let Some(grab) = self.grab {
            self.grab_move(grab.a, pa);
            self.grab_move(grab.b, pb);
        }
    }

    /// One hand let go: keep the new placement. The other hand is ignored
    /// until it lets go too.
    pub(super) fn grab_end(&mut self) -> Outcome {
        let Some(grab) = self.grab.take() else {
            return Outcome::Ignored;
        };
        self.ignore(grab.a);
        self.ignore(grab.b);
        if self.placement != grab.start {
            self.placement_epoch = self.placement_epoch.wrapping_add(1);
        }
        self.status.clear();
        Outcome::Moved
    }

    /// Put the model back where the grab found it.
    pub(super) fn grab_cancel(&mut self) -> bool {
        let Some(grab) = self.grab.take() else {
            return false;
        };
        self.ignore(grab.a);
        self.ignore(grab.b);
        self.placement = grab.start;
        self.status = tr!("The move was cancelled.").into();
        true
    }
}

#[cfg(test)]
#[path = "../../tests/tabletop_grab.rs"]
mod tests;
