//! Direct hand input for the tabletop: ARKit hand skeletons in, fingertip
//! cursors, hover targets and pinch strokes out.
//!
//! The shell polls ARKit's hand tracking once per rendered frame and passes
//! each hand's raw skeleton ([`Skeleton`]: the anchor's room transform and
//! every joint's anchor transform, as `ar_hand_anchor_t` and
//! `ar_skeleton_joint_t` give them) to [`Tabletop::hand_frame`]. Everything
//! after that is here:
//!
//! - joints to room points, and the cursor: the index fingertip, drawn
//!   toward the thumb tip as the two close so a pinch does not jump it,
//!   smoothed by a One Euro filter on the frame times;
//! - the aim: a ray from the eyes through the cursor, starting one cell
//!   behind it, kept while the cursor stays within a dead band, and a
//!   target only within reach of the fingertip (with hysteresis);
//! - the pinch: thumb-to-index distance with separate close and open
//!   thresholds, a short confirm time, and a hand that must open again
//!   after a refused or interrupted pinch;
//! - ownership: the first hand to pinch edits; the other is ignored until
//!   it opens. When both confirm in the same frame the right hand wins;
//! - edits: the owner's pinch drives the same [`Tabletop::pinch_begin`],
//!   [`Tabletop::pinch_move`] and [`Tabletop::pinch_end`] as the system's
//!   spatial events, so a stroke is one `Session` undo step;
//! - tracking loss: a hand gone for longer than [`LOSS_GRACE`] cancels its
//!   stroke (the cells are put back); a mode change, lock, undo, exit or
//!   anchor loss cancels through [`Tabletop::cancel_all`].
//!
//! While hand tracking runs and a hand is seen, the system's own pinch
//! events edit nothing ([`Hands::claims_indirect`]): one pinch must not
//! edit twice. Without hand tracking (off, denied, unsupported, stopped)
//! they edit as before.

use glam::{Mat4, Vec3};

use super::{Outcome, Preview, Ray, Stage, Tabletop};
use crate::state::tabletop::Target;

/// Joints per hand skeleton (`ar_hand_skeleton_joint_name_t`).
pub const JOINT_COUNT: usize = 27;
pub const WRIST: usize = 0;
pub const THUMB_TIP: usize = 4;
pub const INDEX_TIP: usize = 9;

/// Thumb-to-index distance, metres: closing below `PINCH_ON` starts a
/// pinch, opening above `PINCH_OFF` ends it. From `PINCH_FAR` down to
/// `PINCH_ON` the cursor slides from the index tip to the tips' midpoint.
pub const PINCH_ON: f32 = 0.015;
pub const PINCH_OFF: f32 = 0.03;
pub const PINCH_FAR: f32 = 0.06;
/// A pinch must stay closed this long, seconds, before it counts.
pub const PINCH_CONFIRM: f64 = 0.05;
/// A hand may vanish this long, seconds, before its stroke is cancelled.
pub const LOSS_GRACE: f64 = 0.1;
/// The edit cell must be this near the cursor, in cells, or in metres for
/// small cells, whichever is larger; a target already shown stays up to
/// `REACH_STAY` times as far.
pub const REACH_CELLS: f32 = 2.5;
pub const REACH_METRES: f32 = 0.03;
pub const REACH_STAY: f32 = 1.25;
/// The aim does not change until the cursor moves this far, in cells.
pub const DEAD_BAND_CELLS: f32 = 0.3;
/// The aim ray starts this many cells behind the cursor, toward the eyes,
/// so a fingertip resting on (or just inside) a face still targets it.
pub const BACKOFF_CELLS: f32 = 1.0;

/// One Euro filter settings (Casiez et al. 2012) for a fingertip in metres.
const MIN_CUTOFF: f32 = 1.5;
const BETA: f32 = 8.0;
const DERIVATIVE_CUTOFF: f32 = 1.0;

/// The pinch ids hands use with [`Tabletop::pinch_begin`]; the shell's
/// spatial events count up from 1 and never reach them.
pub const LEFT_ID: u32 = 0xFFFF_FF00;
pub const RIGHT_ID: u32 = 0xFFFF_FF01;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chirality {
    Left = 0,
    Right = 1,
}

impl Chirality {
    pub fn from_code(code: u32) -> Option<Chirality> {
        match code {
            0 => Some(Chirality::Left),
            1 => Some(Chirality::Right),
            _ => None,
        }
    }

    pub fn id(self) -> u32 {
        match self {
            Chirality::Left => LEFT_ID,
            Chirality::Right => RIGHT_ID,
        }
    }
}

/// Hand tracking as the shell reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Status {
    /// The person has not turned hand building on.
    #[default]
    Off = 0,
    /// On, waiting for permission or for the provider to start.
    Requesting = 1,
    /// The provider runs: frames edit.
    Running = 2,
    /// The person refused hand tracking.
    Denied = 3,
    /// No hand tracking here (the simulator, or an unsupported device).
    Unsupported = 4,
    /// The provider stopped or paused (the space closed, an error).
    Stopped = 5,
}

impl Status {
    pub fn from_code(code: u32) -> Option<Status> {
        Some(match code {
            0 => Status::Off,
            1 => Status::Requesting,
            2 => Status::Running,
            3 => Status::Denied,
            4 => Status::Unsupported,
            5 => Status::Stopped,
            _ => return None,
        })
    }
}

/// Where a hand's pinch stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PinchPhase {
    #[default]
    Open = 0,
    /// Closed, not yet for [`PINCH_CONFIRM`].
    Closing = 1,
    /// Confirmed and editing (this hand owns the edit).
    Held = 2,
    /// Refused or interrupted: nothing until the hand opens.
    Spent = 3,
}

/// One hand in one frame, as ARKit reports it.
#[derive(Clone, Copy, Debug)]
pub struct Skeleton {
    pub chirality: Chirality,
    /// The anchor's own tracking state.
    pub tracked: bool,
    pub origin_from_anchor: Mat4,
    pub joints: [Mat4; JOINT_COUNT],
    pub joint_tracked: [bool; JOINT_COUNT],
}

impl Skeleton {
    /// A joint in room metres, when the hand and that joint are tracked.
    pub fn joint(&self, index: usize) -> Option<Vec3> {
        if !self.tracked || !*self.joint_tracked.get(index)? {
            return None;
        }
        let p = (self.origin_from_anchor * self.joints[index]).w_axis;
        let p = p.truncate();
        p.is_finite().then_some(p)
    }

    /// A skeleton whose anchor is at the room origin with only the wrist,
    /// thumb tip and index tip tracked, at room points: the synthetic hand
    /// of the tests and the simulator self-test.
    pub fn tips(chirality: Chirality, index: Vec3, thumb: Vec3) -> Skeleton {
        let mut joints = [Mat4::IDENTITY; JOINT_COUNT];
        let mut joint_tracked = [false; JOINT_COUNT];
        joints[INDEX_TIP] = Mat4::from_translation(index);
        joints[THUMB_TIP] = Mat4::from_translation(thumb);
        joints[WRIST] = Mat4::from_translation(index + Vec3::new(0.0, -0.03, 0.12));
        for j in [WRIST, THUMB_TIP, INDEX_TIP] {
            joint_tracked[j] = true;
        }
        Skeleton {
            chirality,
            tracked: true,
            origin_from_anchor: Mat4::IDENTITY,
            joints,
            joint_tracked,
        }
    }
}

/// A One Euro filter over room points.
#[derive(Clone, Copy, Debug, Default)]
struct OneEuro {
    last: Option<(f64, Vec3, Vec3)>,
}

impl OneEuro {
    fn alpha(cutoff: f32, dt: f32) -> f32 {
        let tau = 1.0 / (std::f32::consts::TAU * cutoff);
        1.0 / (1.0 + tau / dt)
    }

    /// The smoothed point and its velocity in m/s.
    fn filter(&mut self, time: f64, x: Vec3) -> (Vec3, Vec3) {
        let Some((t0, x0, d0)) = self.last else {
            self.last = Some((time, x, Vec3::ZERO));
            return (x, Vec3::ZERO);
        };
        let dt = (time - t0) as f32;
        if dt.is_nan() || dt <= 1e-4 {
            // A repeated or out-of-order frame changes nothing.
            return (x0, d0);
        }
        let raw = (x - x0) / dt;
        let d = d0.lerp(raw, Self::alpha(DERIVATIVE_CUTOFF, dt));
        let cutoff = MIN_CUTOFF + BETA * d.length();
        let v = x0.lerp(x, Self::alpha(cutoff, dt));
        self.last = Some((time, v, d));
        (v, d)
    }
}

/// The aim a hand holds: the cursor (in cells) that made it and its ray.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Aim {
    at: Vec3,
    ray: Ray,
}

#[derive(Clone, Copy, Debug, Default)]
struct Hand {
    filter: OneEuro,
    cursor: Option<Vec3>,
    speed: f32,
    gap: f32,
    lost_since: Option<f64>,
    phase: PinchPhase,
    closing_since: f64,
    aim: Option<Aim>,
    /// The world write cell of the target shown last frame.
    shown: Option<(i32, i32, i32)>,
    /// The last ray an edit was sent with (the release uses it).
    last_sent: Option<Ray>,
    /// When the gap last closed below [`PINCH_ON`] (reset when it opens).
    closed_at: Option<f64>,
    /// Closed for [`PINCH_CONFIRM`] and not yet opened, whatever the edit
    /// made of it: two such hands hold the model ([`super::grab`]).
    pinched: bool,
}

/// What one hand shows and did in the last frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HandReport {
    /// Seen this frame (or within [`LOSS_GRACE`]).
    pub tracked: bool,
    /// The smoothed cursor in room metres.
    pub cursor: Option<Vec3>,
    /// Thumb tip to index tip, metres.
    pub gap: f32,
    pub phase: PinchPhase,
    /// This hand owns the edit.
    pub owner: bool,
    /// What a pinch would edit (or the stroke edits), in world cells.
    pub target: Option<Preview>,
    /// The pinch event this frame made, if any.
    pub outcome: Option<Outcome>,
    /// The dock item ([`super::dock`]) this hand's cursor is on.
    pub docked: Option<usize>,
}

/// Hand tracking state kept by the tabletop.
#[derive(Clone, Debug, Default)]
pub struct Hands {
    pub status: Status,
    hands: [Hand; 2],
    owner: Option<Chirality>,
    reports: [HandReport; 2],
    /// Both hands pinched and a grab began (or ended) since: no new grab
    /// until one of them opens.
    grab_latched: bool,
}

impl Hands {
    /// Whether the system's spatial pinches must stay out of editing: hand
    /// tracking runs and a hand is seen, so its pinches edit directly.
    pub fn claims_indirect(&self) -> bool {
        self.status == Status::Running && self.reports.iter().any(|r| r.tracked)
    }

    pub fn reports(&self) -> [HandReport; 2] {
        self.reports
    }

    pub fn owner(&self) -> Option<Chirality> {
        self.owner
    }

    /// The hand is pinched (closed and confirmed), editing or not.
    pub fn pinched(&self, hand: Chirality) -> bool {
        self.hands[hand as usize].pinched
    }

    /// An edit was cancelled from outside the hands (mode change, lock,
    /// undo, tracking loss): a closed hand must open before it edits again.
    pub(super) fn interrupt(&mut self) {
        self.owner = None;
        for (hand, report) in self.hands.iter_mut().zip(self.reports.iter_mut()) {
            if matches!(hand.phase, PinchPhase::Closing | PinchPhase::Held) {
                hand.phase = PinchPhase::Spent;
                report.phase = PinchPhase::Spent;
            }
            report.owner = false;
        }
    }

    fn clear(&mut self) {
        self.hands = Default::default();
        self.owner = None;
        self.reports = Default::default();
    }
}

impl Tabletop {
    pub fn hands(&self) -> &Hands {
        &self.hands
    }

    /// The shell's hand tracking state. Anything but [`Status::Running`]
    /// cancels a hand stroke and forgets the hands.
    pub fn set_hand_status(&mut self, status: Status) {
        if status != Status::Running {
            let hand_grab = self.grab.is_some_and(|g| g.holds(LEFT_ID));
            if self.hands.owner.is_some() || hand_grab {
                self.cancel_all();
            }
            self.hands.clear();
            self.dock = Default::default();
        }
        self.hands.status = status;
    }

    /// One frame of hand tracking at `time` (seconds, the clock of the
    /// pinch events). At most one skeleton per hand; a missing hand is not
    /// tracked. Ignored unless hand tracking runs.
    pub fn hand_frame(&mut self, time: f64, skeletons: &[Skeleton]) -> [HandReport; 2] {
        if self.hands.status != Status::Running || !time.is_finite() {
            self.hands.reports = Default::default();
            self.dock = Default::default();
            return self.hands.reports;
        }
        self.update_dock(skeletons);
        // The right hand first: it owns a pinch both confirm together.
        for chirality in [Chirality::Right, Chirality::Left] {
            let skeleton = skeletons.iter().find(|s| s.chirality == chirality);
            self.hand_step(chirality, time, skeleton);
        }
        self.hand_grab();
        self.hands.reports
    }

    /// Both hands pinched hold the model ([`super::grab`]): start, follow,
    /// keep on a release, or put back when a hand is lost.
    fn hand_grab(&mut self) {
        let [l, r] = self.hands.hands;
        let both = l.pinched && r.pinched;
        if !both {
            self.hands.grab_latched = false;
        }
        let mut outcome = None;
        match self.grab {
            Some(grab) if grab.holds(LEFT_ID) => {
                let tracked = self.hands.reports.iter().all(|r| r.tracked);
                if !tracked {
                    self.grab_cancel();
                    outcome = Some(Outcome::Cancelled);
                } else if !both {
                    outcome = Some(self.grab_end());
                } else if let (Some(a), Some(b)) = (l.cursor, r.cursor) {
                    self.grab_move_both(a, b);
                }
            }
            // A grab by system pinches: the hands leave it alone.
            Some(_) => {}
            None => {
                if both && !self.hands.grab_latched && self.can_grab() {
                    if let (Some(a), Some(b)) = (l.cursor, r.cursor) {
                        outcome = Some(self.grab_start(LEFT_ID, a, RIGHT_ID, b));
                        self.hands.grab_latched = true;
                        self.dock = Default::default();
                    }
                }
            }
        }
        let holding = self.grab.is_some();
        for report in self.hands.reports.iter_mut() {
            if outcome.is_some() {
                report.outcome = outcome;
            }
            if holding {
                report.target = None;
                report.owner = false;
                report.phase = PinchPhase::Spent;
            }
        }
    }

    fn hand_step(&mut self, chirality: Chirality, time: f64, skeleton: Option<&Skeleton>) {
        let i = chirality as usize;
        let id = chirality.id();
        let tips = skeleton.and_then(|s| Some((s.joint(INDEX_TIP)?, s.joint(THUMB_TIP)?)));
        let Some((index, thumb)) = tips else {
            self.hand_lost(chirality, time);
            return;
        };

        let mut hand = self.hands.hands[i];
        hand.lost_since = None;
        let gap = index.distance(thumb);
        if gap > PINCH_OFF {
            hand.closed_at = None;
            hand.pinched = false;
        } else if gap < PINCH_ON || hand.closed_at.is_some() {
            let since = *hand.closed_at.get_or_insert(time);
            hand.pinched |= time - since >= PINCH_CONFIRM;
        }
        let toward_thumb = ((PINCH_FAR - gap) / (PINCH_FAR - PINCH_ON)).clamp(0.0, 1.0) * 0.5;
        let (cursor, velocity) = hand.filter.filter(time, index.lerp(thumb, toward_thumb));
        hand.cursor = Some(cursor);
        hand.speed = velocity.length();
        hand.gap = gap;
        let ray = self.hand_aim(&mut hand, cursor);
        // A cursor on the dock aims at the dock, not at the model; the hand
        // carrying the dock aims at nothing.
        let docked = self.dock_hover(chirality, cursor);
        let carrier = self.dock.hand == Some(chirality);
        let target = if docked.is_some() || carrier {
            None
        } else {
            self.hand_target(&hand, cursor, ray)
        };
        hand.shown = target.map(|t| self.to_world(t.write));
        self.hands.hands[i] = hand;

        let mut outcome = None;
        match hand.phase {
            PinchPhase::Open => {
                if gap < PINCH_ON {
                    let h = &mut self.hands.hands[i];
                    h.phase = PinchPhase::Closing;
                    h.closing_since = time;
                }
            }
            PinchPhase::Closing => {
                if gap > PINCH_OFF {
                    self.hands.hands[i].phase = PinchPhase::Open;
                } else if time - hand.closing_since >= PINCH_CONFIRM {
                    if let Some(n) = docked {
                        // A pinch on the dock picks the item and edits nothing.
                        self.hands.hands[i].phase = PinchPhase::Spent;
                        self.dock_pick(n);
                        outcome = Some(Outcome::Picked);
                    } else if carrier {
                        self.hands.hands[i].phase = PinchPhase::Spent;
                        outcome = Some(Outcome::Ignored);
                    } else {
                        outcome = Some(self.hand_begin(chirality, time, ray, target.is_some()));
                    }
                }
            }
            PinchPhase::Held => {
                if gap > PINCH_OFF {
                    let end = hand.last_sent.unwrap_or(ray);
                    let o = self.pinch_end(id, time, end.origin, end.dir);
                    self.hands.owner = None;
                    self.hands.hands[i].phase = PinchPhase::Open;
                    self.hands.hands[i].last_sent = None;
                    outcome = Some(o);
                } else if target.is_some() {
                    let o = self.pinch_move(id, time, ray.origin, ray.dir);
                    match o {
                        Outcome::Armed | Outcome::Edited => {
                            self.hands.hands[i].last_sent = Some(ray);
                        }
                        _ => {
                            // Blocked or cancelled under the hand: open first.
                            self.hands.owner = None;
                            self.hands.hands[i].phase = PinchPhase::Spent;
                        }
                    }
                    outcome = Some(o);
                }
            }
            PinchPhase::Spent => {
                if gap > PINCH_OFF {
                    self.hands.hands[i].phase = PinchPhase::Open;
                }
            }
        }

        // After an edit the same ray may aim at a new face; the report shows
        // what the next stamp would write.
        let shown = target.and_then(|_| self.preview(ray.origin, ray.dir));
        let hand = self.hands.hands[i];
        self.hands.reports[i] = HandReport {
            tracked: true,
            cursor: Some(cursor),
            gap,
            phase: hand.phase,
            owner: self.hands.owner == Some(chirality),
            target: shown,
            outcome,
            docked,
        };
    }

    /// A confirmed pinch: owner, reach and the tabletop's own gates.
    fn hand_begin(&mut self, chirality: Chirality, time: f64, ray: Ray, in_reach: bool) -> Outcome {
        let i = chirality as usize;
        if self.hands.owner.is_some_and(|o| o != chirality) {
            self.hands.hands[i].phase = PinchPhase::Spent;
            return Outcome::Ignored;
        }
        if !self.editable() {
            self.hands.hands[i].phase = PinchPhase::Spent;
            return Outcome::Blocked;
        }
        if !in_reach {
            self.hands.hands[i].phase = PinchPhase::Spent;
            return Outcome::Outside;
        }
        let speed = self.hands.hands[i].speed;
        let o = self.pinch_begin(chirality.id(), time, ray.origin, ray.dir, speed);
        let hand = &mut self.hands.hands[i];
        if o == Outcome::Armed {
            hand.phase = PinchPhase::Held;
            hand.last_sent = Some(ray);
            self.hands.owner = Some(chirality);
        } else {
            hand.phase = PinchPhase::Spent;
        }
        o
    }

    /// No usable joints this frame: hide the cursor at once; after
    /// [`LOSS_GRACE`] drop the hand's stroke and make it open again.
    fn hand_lost(&mut self, chirality: Chirality, time: f64) {
        let i = chirality as usize;
        // A hand not seen before is simply absent; a hand just lost counts
        // as seen until the grace time ends.
        let seen = self.hands.reports[i].tracked;
        let since = *self.hands.hands[i].lost_since.get_or_insert(time);
        let gone = !seen || time - since >= LOSS_GRACE;
        let mut outcome = None;
        if gone {
            if self.hands.owner == Some(chirality) {
                outcome = Some(self.pinch_cancel(chirality.id()));
                self.hands.owner = None;
            }
            let hand = &mut self.hands.hands[i];
            if matches!(hand.phase, PinchPhase::Closing | PinchPhase::Held) {
                hand.phase = PinchPhase::Spent;
            }
            hand.filter = OneEuro::default();
            hand.aim = None;
            hand.shown = None;
            hand.last_sent = None;
            hand.closed_at = None;
            hand.pinched = false;
        }
        let hand = &mut self.hands.hands[i];
        hand.cursor = None;
        self.hands.reports[i] = HandReport {
            tracked: !gone,
            cursor: None,
            gap: hand.gap,
            phase: hand.phase,
            owner: self.hands.owner == Some(chirality),
            target: None,
            outcome,
            docked: None,
        };
    }

    /// The ray from the eyes through `cursor`, kept while the cursor stays
    /// within the dead band of the one that made it.
    fn hand_aim(&self, hand: &mut Hand, cursor: Vec3) -> Ray {
        let at = self.placement.cells_from_room().transform_point3(cursor);
        if let Some(aim) = hand.aim {
            if aim.at.distance(at) < DEAD_BAND_CELLS {
                return aim.ray;
            }
        }
        let eye = self.head.map(|m| m.w_axis.truncate());
        let dir = eye
            .map(|e| cursor - e)
            .filter(|d| d.length() > 0.05 && d.is_finite())
            .map(Vec3::normalize)
            .unwrap_or(-Vec3::Y);
        let ray = Ray {
            origin: cursor - dir * (BACKOFF_CELLS * self.placement.cell),
            dir,
        };
        hand.aim = Some(Aim { at, ray });
        ray
    }

    /// The target of `ray` when its edit cell is within reach of `cursor`.
    fn hand_target(&self, hand: &Hand, cursor: Vec3, ray: Ray) -> Option<Target> {
        if self.stage != Stage::Placed {
            return None;
        }
        let target = self.target(ray)?;
        let write = self.to_world(target.write);
        let centre = Vec3::new(write.0 as f32, write.1 as f32, write.2 as f32) + Vec3::splat(0.5);
        let at = self.placement.cells_from_room().transform_point3(cursor);
        let reach = REACH_CELLS.max(REACH_METRES / self.placement.cell);
        let limit = if hand.shown == Some(write) {
            reach * REACH_STAY
        } else {
            reach
        };
        (at.distance(centre) <= limit).then_some(target)
    }
}

#[cfg(test)]
#[path = "../../tests/tabletop_hands.rs"]
mod tests;
