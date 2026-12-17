// Two-hand move, turn and scale (`src/tabletop/grab.rs`) and the hand dock
// (`src/tabletop/dock.rs`): system pinches and SYNTHETIC hand skeletons
// through the code the app runs. Included from `src/tabletop/grab.rs`. No
// test here saw a real hand.

use glam::{Mat4, Vec3};

use super::*;
use crate::tabletop::dock::{Action, INDEX_KNUCKLE, LITTLE_KNUCKLE};
use crate::tabletop::hands::{
    Chirality, PinchPhase, Skeleton, Status, INDEX_TIP, THUMB_TIP, WRIST,
};
use crate::tabletop::placement::{MAX_CELL, MIN_CELL};
use crate::tabletop::{Outcome, Stage, Tabletop};

const DT: f64 = 1.0 / 90.0;

fn placed() -> Tabletop {
    let mut t = Tabletop::new();
    assert!(t.place_manually(Mat4::IDENTITY));
    assert!(t.confirm());
    t
}

/// A ray straight down onto the room point `p` (on the table's level).
fn down_at(p: Vec3) -> (Vec3, Vec3) {
    (p + Vec3::new(0.0, 0.4, 0.0), -Vec3::Y)
}

fn table_point(t: &Tabletop, dx: f32, dz: f32) -> Vec3 {
    t.placement().pose.at + Vec3::new(dx, 0.0, dz)
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn the_similarity_moves_turns_and_scales_about_the_hands() {
    let start = placed().placement();
    let a0 = start.pose.at + Vec3::new(-0.1, 0.0, 0.0);
    let b0 = start.pose.at + Vec3::new(0.1, 0.0, 0.0);
    // Pure move: both hands 5 cm along +X and 2 cm along −Z.
    let d = Vec3::new(0.05, 0.3, -0.02);
    let moved = grabbed(start, a0, b0, a0 + d, b0 + d);
    assert!(close(moved.pose.at.x, start.pose.at.x + 0.05));
    assert!(close(moved.pose.at.z, start.pose.at.z - 0.02));
    assert_eq!(
        moved.pose.at.y, start.pose.at.y,
        "the base stays on the table"
    );
    assert!(close(moved.cell, start.cell));
    // Twice as far apart: twice the cell, about the midpoint.
    let wide = grabbed(start, a0, b0, a0 * 1.0 - Vec3::X * 0.1, b0 + Vec3::X * 0.1);
    assert!(close(wide.cell, start.cell * 2.0));
    assert!(close(wide.pose.at.x, start.pose.at.x));
    // A quarter turn of the line between the hands turns the model as much.
    let m = start.pose.at;
    let turned = grabbed(
        start,
        a0,
        b0,
        m + Vec3::new(0.0, 0.0, 0.1),
        m + Vec3::new(0.0, 0.0, -0.1),
    );
    let quarter = std::f32::consts::FRAC_PI_2;
    let dyaw = (turned.pose.yaw - start.pose.yaw).rem_euclid(std::f32::consts::TAU);
    assert!(
        close(dyaw, quarter) || close(dyaw, std::f32::consts::TAU - quarter),
        "{dyaw}"
    );
    // Its points follow the hands: the room point under the right hand stays
    // under it.
    let cells = start.cells_from_room().transform_point3(b0);
    let after = turned.room_from_cells().transform_point3(cells);
    assert!(
        after.distance(m + Vec3::new(0.0, 0.0, -0.1)) < 1e-4,
        "{after}"
    );
    // The scale stays within range, and hands too close only move it.
    let tiny = grabbed(start, a0, b0, m, m + Vec3::X * 0.0401);
    assert!(tiny.cell >= MIN_CELL);
    let huge = grabbed(start, a0, b0, m - Vec3::X * 5.0, m + Vec3::X * 5.0);
    assert_eq!(huge.cell, MAX_CELL);
    let near = grabbed(start, m, m + Vec3::X * 0.01, m, m + Vec3::Z * 0.03);
    assert_eq!((near.cell, near.pose.yaw), (start.cell, start.pose.yaw));
}

#[test]
fn two_system_pinches_move_the_model_and_bump_the_epoch() {
    let mut t = placed();
    let before = t.placement();
    let epoch = t.placement_epoch();
    let (a, b) = (table_point(&t, -0.1, 0.0), table_point(&t, 0.1, 0.0));
    let (ao, ad) = down_at(a);
    let (bo, bd) = down_at(b);
    // The first pinch lands outside the box: refused, but still down.
    let far = table_point(&t, -2.0, 0.0);
    let (fo, fd) = down_at(far);
    assert_eq!(t.pinch_begin(1, 0.0, fo, fd, 0.0), Outcome::Outside);
    assert_eq!(t.pinch_cancel(1), Outcome::Ignored);
    assert_eq!(t.pinch_begin(1, 0.0, ao, ad, 0.0), Outcome::Armed);
    assert_eq!(t.pinch_begin(2, 0.1, bo, bd, 0.0), Outcome::Grabbed);
    assert!(t.grab().is_some());
    let shift = Vec3::new(0.08, 0.0, 0.03);
    for i in 1..=10 {
        let s = shift * i as f32 / 10.0;
        let (o, d) = down_at(a + s);
        assert_eq!(
            t.pinch_move(1, 0.1 + i as f64 * 0.01, o, d),
            Outcome::Grabbed
        );
        let (o, d) = down_at(b + s);
        assert_eq!(
            t.pinch_move(2, 0.1 + i as f64 * 0.01, o, d),
            Outcome::Grabbed
        );
    }
    // The anchor reports its old pose meanwhile: the grab wins.
    t.update_anchor(Some(before.pose.matrix()), true);
    assert!(t.placement().pose.at.distance(before.pose.at + shift) < 1e-4);
    let (o, d) = down_at(a + shift);
    assert_eq!(t.pinch_end(1, 0.3, o, d), Outcome::Moved);
    assert_eq!(t.placement_epoch(), epoch + 1);
    assert_eq!(t.pinch_end(2, 0.3, o, d), Outcome::Ignored);
    assert_eq!((t.cell_count(), t.history()), (0, (0, 0)));
    // The document did not change: nothing is unsaved.
    assert!(!t.has_unsaved_changes());
    // Edits now land in the moved model.
    let (o, d) = down_at(t.placement().pose.at);
    assert_eq!(t.pinch_begin(3, 1.0, o, d, 0.0), Outcome::Armed);
    assert_eq!(t.pinch_end(3, 1.03, o, d), Outcome::Committed);
    assert_eq!(t.cell_count(), 1);
}

#[test]
fn a_cancelled_or_interrupted_grab_puts_the_model_back() {
    for interrupt in 0..5 {
        let mut t = placed();
        let before = t.placement();
        let (a, b) = (table_point(&t, -0.1, 0.0), table_point(&t, 0.1, 0.0));
        let (ao, ad) = down_at(a);
        let (bo, bd) = down_at(b);
        t.pinch_begin(1, 0.0, ao, ad, 0.0);
        assert_eq!(t.pinch_begin(2, 0.05, bo, bd, 0.0), Outcome::Grabbed);
        let (o, d) = down_at(b + Vec3::new(0.2, 0.0, 0.1));
        t.pinch_move(2, 0.1, o, d);
        assert_ne!(t.placement(), before);
        match interrupt {
            0 => assert_eq!(t.pinch_cancel(2), Outcome::Cancelled),
            1 => t.set_tracking(false),
            2 => t.set_mode(crate::tabletop::Mode::Erase),
            3 => {
                t.undo();
            }
            _ => t.unplace(),
        }
        assert!(t.grab().is_none(), "{interrupt}");
        assert_eq!(t.placement(), before, "{interrupt}");
        assert_eq!(t.placement_epoch(), 0, "{interrupt}");
        // The pinches still down edit nothing.
        assert_eq!(t.pinch_move(1, 0.2, ao, ad), Outcome::Ignored);
    }
}

#[test]
fn a_third_pinch_during_a_grab_does_nothing_and_lock_still_moves() {
    let mut t = placed();
    t.locked = true;
    let (a, b) = (table_point(&t, -0.1, 0.0), table_point(&t, 0.1, 0.0));
    let (ao, ad) = down_at(a);
    let (bo, bd) = down_at(b);
    assert_eq!(t.pinch_begin(1, 0.0, ao, ad, 0.0), Outcome::Blocked);
    assert_eq!(t.pinch_begin(2, 0.0, bo, bd, 0.0), Outcome::Grabbed);
    assert_eq!(t.pinch_begin(3, 0.1, ao, ad, 0.0), Outcome::Ignored);
    assert_eq!(t.pinch_end(3, 0.2, ao, ad), Outcome::Ignored);
    assert!(t.grab().is_some());
    assert_eq!(t.cell_count(), 0);
}

#[test]
fn a_pinch_whose_end_was_lost_does_not_start_a_grab_later() {
    let mut t = placed();
    let (ao, ad) = down_at(table_point(&t, -0.1, 0.0));
    let (bo, bd) = down_at(table_point(&t, 0.1, 0.0));
    // A pinch beside the box begins and its end never comes.
    let (fo, fd) = down_at(table_point(&t, -2.0, 0.0));
    assert_eq!(t.pinch_begin(2, 1.0, fo, fd, 0.0), Outcome::Outside);
    let _ = (ao, ad);
    // Much later another pinch: a plain edit, not a grab.
    assert_eq!(
        t.pinch_begin(3, 1.0 + super::super::DOWN_STALE + 1.0, bo, bd, 0.0),
        Outcome::Armed
    );
    assert!(t.grab().is_none());
}

// --- Hands -------------------------------------------------------------------

/// A hand whose palm faces `toward` (room), centred at `palm`, index tip
/// `tip` with the thumb `gap` below: every joint the dock reads is tracked.
fn full_hand(chirality: Chirality, palm: Vec3, toward: Vec3, tip: Vec3, gap: f32) -> Skeleton {
    let mut s = Skeleton::tips(chirality, tip, tip - Vec3::new(0.0, gap, 0.0));
    let n = (toward - palm).normalize();
    // Fingers up, palm toward the eyes: the thumb side (index knuckle) is
    // on the viewer's right for a right hand, on the left for a left hand.
    let up = Vec3::Y;
    let across = up.cross(n).normalize();
    let side = match chirality {
        Chirality::Right => 1.0,
        Chirality::Left => -1.0,
    };
    let wrist = palm - up * 0.04;
    let index = palm + up * 0.02 + across * 0.03 * side;
    let little = palm + up * 0.02 - across * 0.03 * side;
    for (j, p) in [
        (WRIST, wrist),
        (INDEX_KNUCKLE, index),
        (LITTLE_KNUCKLE, little),
    ] {
        s.joints[j] = Mat4::from_translation(p);
        s.joint_tracked[j] = true;
    }
    s
}

struct Rig {
    t: Tabletop,
    time: f64,
    eye: Vec3,
}

fn rig() -> Rig {
    let mut t = placed();
    let at = t.placement().pose.at;
    let eye = at + Vec3::new(0.0, 0.45, 0.3);
    t.set_head(Mat4::from_translation(eye));
    t.set_hand_status(Status::Running);
    Rig { t, time: 5.0, eye }
}

impl Rig {
    fn frame(&mut self, hands: &[Skeleton]) -> [crate::tabletop::hands::HandReport; 2] {
        self.time += DT;
        self.t.hand_frame(self.time, hands)
    }

    /// Both hands as plain fingertips at room points with gaps.
    fn pair(&mut self, n: usize, l: Vec3, lg: f32, r: Vec3, rg: f32) {
        for _ in 0..n {
            let a = Skeleton::tips(Chirality::Left, l, l - Vec3::new(0.0, lg, 0.0));
            let b = Skeleton::tips(Chirality::Right, r, r - Vec3::new(0.0, rg, 0.0));
            self.frame(&[a, b]);
        }
    }
}

#[test]
fn both_hands_pinched_move_turn_and_scale_and_a_lost_hand_puts_it_back() {
    let mut r = rig();
    let at = r.t.placement().pose.at;
    let (l, rt) = (
        at + Vec3::new(-0.12, 0.05, 0.0),
        at + Vec3::new(0.12, 0.05, 0.0),
    );
    let (open, shut) = (0.08, 0.005);
    r.pair(5, l, open, rt, open);
    r.pair(10, l, shut, rt, shut);
    assert!(r.t.grab().is_some());
    assert!(r.t.hands().pinched(Chirality::Left) && r.t.hands().pinched(Chirality::Right));
    let cell = r.t.placement().cell;
    // Spread to 1.5 times the span over 30 frames.
    for i in 1..=30 {
        let s = 1.0 + 0.5 * i as f32 / 30.0;
        let c = at + Vec3::new(0.0, 0.05, 0.0);
        r.pair(1, c + (l - c) * s, shut, c + (rt - c) * s, shut);
    }
    let held = r.t.placement();
    assert!(
        (held.cell / cell - 1.5).abs() < 0.05,
        "{} {}",
        held.cell,
        cell
    );
    assert_eq!(r.t.cell_count(), 0, "a grab never edits");
    // The right hand opens: the scale is kept and the epoch moves.
    let c = at + Vec3::new(0.0, 0.05, 0.0);
    r.pair(3, c + (l - c) * 1.5, shut, c + (rt - c) * 1.5, open);
    assert!(r.t.grab().is_none());
    assert_eq!(r.t.placement_epoch(), 1);
    assert!((r.t.placement().cell - held.cell).abs() < 1e-3);

    // Another grab, then the left hand vanishes past the grace time.
    r.pair(5, l, open, rt, open);
    r.pair(10, l, shut, rt, shut);
    let start = r.t.grab().expect("a second grab").start;
    r.pair(10, l + Vec3::X * 0.05, shut, rt + Vec3::X * 0.05, shut);
    assert_ne!(r.t.placement(), start);
    for _ in 0..15 {
        let b = Skeleton::tips(Chirality::Right, rt, rt - Vec3::new(0.0, shut, 0.0));
        r.frame(&[b]);
    }
    assert!(r.t.grab().is_none());
    assert_eq!(r.t.placement(), start);
    assert_eq!(r.t.placement_epoch(), 1);
}

#[test]
fn the_dock_shows_on_a_turned_palm_and_a_pinch_on_it_picks_without_editing() {
    let mut r = rig();
    let at = r.t.placement().pose.at;
    let palm = at + Vec3::new(-0.15, 0.15, 0.1);
    let eye = r.eye;
    // The left palm faces the eyes: the dock appears above it.
    let left = full_hand(Chirality::Left, palm, eye, palm + Vec3::Y * 0.07, 0.08);
    r.frame(&[left]);
    let dock = r.t.dock().clone();
    assert_eq!(dock.hand, Some(Chirality::Left));
    assert_eq!(dock.items.len(), 12);
    assert_eq!(
        dock.items.iter().filter(|i| i.active).count(),
        1,
        "the chosen colour is on the dock"
    );
    // Facing away: no dock.
    let away = full_hand(
        Chirality::Left,
        palm,
        palm * 2.0 - eye,
        palm + Vec3::Y * 0.07,
        0.08,
    );
    r.frame(&[away]);
    assert_eq!(r.t.dock().hand, None);
    // Turned back; the right index tip goes to the fourth swatch and pinches.
    let pick = dock
        .items
        .iter()
        .position(|i| matches!(i.action, Action::Slot(s) if s != r.t.session.active_slot))
        .unwrap();
    let Action::Slot(slot) = dock.items[pick].action else {
        unreachable!()
    };
    let mut outcomes = Vec::new();
    for n in 0..25 {
        let gap = if n < 8 { 0.08 } else { 0.005 };
        let tip =
            r.t.dock()
                .items
                .get(pick)
                .map_or(dock.items[pick].centre, |i| i.centre);
        let left = full_hand(Chirality::Left, palm, eye, palm + Vec3::Y * 0.07, 0.08);
        let mut right = Skeleton::tips(Chirality::Right, tip, tip - Vec3::new(0.0, gap, 0.0));
        right.joints[THUMB_TIP] = Mat4::from_translation(tip - Vec3::new(0.0, gap, 0.0));
        right.joints[INDEX_TIP] = Mat4::from_translation(tip);
        let rep = r.frame(&[left, right]);
        if n < 8 {
            assert_eq!(rep[1].docked, Some(pick), "frame {n}");
            assert!(rep[1].target.is_none());
        }
        outcomes.extend(rep[1].outcome);
    }
    assert!(outcomes.contains(&Outcome::Picked), "{outcomes:?}");
    assert_eq!(r.t.session.active_slot, slot);
    assert_eq!(r.t.cell_count(), 0);
    assert_eq!(r.t.hands().reports()[1].phase, PinchPhase::Spent);
    assert_eq!(r.t.history(), (0, 0));
}

#[test]
fn the_dock_changes_brush_size_and_mirror_and_its_hand_never_edits() {
    let mut r = rig();
    let at = r.t.placement().pose.at;
    let palm = at + Vec3::new(-0.15, 0.15, 0.1);
    let eye = r.eye;
    let left = full_hand(Chirality::Left, palm, eye, palm + Vec3::Y * 0.07, 0.08);
    r.frame(&[left]);
    let items = r.t.dock().items.clone();
    let find = |a: Action| items.iter().position(|i| i.action == a).unwrap();
    assert!(items[find(Action::SizeDown)].disabled);
    for (action, check) in [
        (Action::SizeUp, 2),
        (Action::SizeUp, 3),
        (Action::SizeDown, 2),
        (Action::MirrorX, 0),
    ] {
        let n = find(action);
        for k in 0..22 {
            let gap = if !(6..=18).contains(&k) { 0.08 } else { 0.005 };
            let tip =
                r.t.dock()
                    .items
                    .get(n)
                    .map_or(items[n].centre, |i| i.centre);
            let left = full_hand(Chirality::Left, palm, eye, palm + Vec3::Y * 0.07, 0.08);
            let right = Skeleton::tips(Chirality::Right, tip, tip - Vec3::new(0.0, gap, 0.0));
            r.frame(&[left, right]);
        }
        if action == Action::MirrorX {
            assert_eq!(r.t.mirror().map(|m| m.0), Some(check));
        } else {
            assert_eq!(r.t.brush_size() as usize, check, "{action:?}");
        }
    }
    // The hand carrying the dock pinches: nothing.
    for k in 0..20 {
        let gap = if k < 5 { 0.08 } else { 0.005 };
        let tip = palm + Vec3::Y * 0.07;
        let mut left = full_hand(Chirality::Left, palm, eye, tip, gap);
        left.joints[THUMB_TIP] = Mat4::from_translation(tip - Vec3::new(0.0, gap, 0.0));
        r.frame(&[left]);
    }
    assert_eq!(r.t.cell_count(), 0);
    assert_eq!(r.t.stage(), Stage::Placed);
}
