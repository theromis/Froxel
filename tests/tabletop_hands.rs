// Direct hand input on the visionOS tabletop (`src/tabletop/hands.rs`):
// synthetic ARKit skeletons, frame by frame, through the same code the app
// runs. Included from `src/tabletop/hands.rs`. No test here saw a real hand:
// every joint is synthesized.

use std::collections::HashMap;

use glam::{Mat4, Vec3};

use super::*;
use crate::tabletop::ffi::*;
use crate::tabletop::{Mode, Outcome, Stage, Tabletop};

/// ARKit hand tracking runs at 90 Hz on Vision Pro.
const DT: f64 = 1.0 / 90.0;
/// An open hand: thumb and index tip apart.
const OPEN: f32 = 0.08;
/// A closed pinch.
const SHUT: f32 = 0.005;
/// A fingertip this many cells above the table hovers it.
const HOVER: f32 = 1.2;

struct Rig {
    t: Tabletop,
    time: f64,
    log: Vec<[HandReport; 2]>,
}

/// A placed, tracked tabletop with hand tracking running and the eyes
/// 0.45 m straight above the base, so the aim is nearly straight down.
fn rig() -> Rig {
    let mut t = Tabletop::new();
    assert!(t.place_manually(Mat4::IDENTITY));
    assert!(t.confirm());
    let at = t.placement().pose.at;
    t.set_head(Mat4::from_translation(at + Vec3::new(0.0, 0.45, 0.0)));
    t.set_hand_status(Status::Running);
    Rig {
        t,
        time: 10.0,
        log: Vec::new(),
    }
}

/// The cell-space point over cell `(x, y)` at `height` cells.
fn over(x: i32, y: i32, height: f32) -> Vec3 {
    Vec3::new(x as f32 + 0.5, y as f32 + 0.5, height)
}

impl Rig {
    fn room(&self, cells: Vec3) -> Vec3 {
        self.t.room_from_cells().transform_point3(cells)
    }

    /// A hand with its index tip at the cell-space point `tip` and its thumb
    /// tip `gap` metres below it.
    fn hand(&self, chirality: Chirality, tip: Vec3, gap: f32) -> Skeleton {
        let index = self.room(tip);
        Skeleton::tips(chirality, index, index - Vec3::new(0.0, gap, 0.0))
    }

    fn frame(&mut self, hands: &[Skeleton]) -> [HandReport; 2] {
        self.time += DT;
        let r = self.t.hand_frame(self.time, hands);
        self.log.push(r);
        r
    }

    /// `n` frames of the right hand at `tip` with `gap`.
    fn right(&mut self, n: usize, tip: Vec3, gap: f32) -> HandReport {
        let mut last = HandReport::default();
        for _ in 0..n {
            let h = self.hand(Chirality::Right, tip, gap);
            last = self.frame(&[h])[1];
        }
        last
    }

    /// The right hand moving from `a` to `b` over `n` frames with `gap`.
    fn sweep(&mut self, a: Vec3, b: Vec3, n: usize, gap: f32) -> HandReport {
        let mut last = HandReport::default();
        for i in 1..=n {
            let tip = a.lerp(b, i as f32 / n as f32);
            let h = self.hand(Chirality::Right, tip, gap);
            last = self.frame(&[h])[1];
        }
        last
    }

    /// Hover, pinch at `at`, hold, sweep to `to`, hold, open.
    fn stroke(&mut self, at: Vec3, to: Vec3) {
        self.right(10, at, OPEN);
        self.right(15, at, SHUT);
        self.sweep(at, to, 40, SHUT);
        self.right(5, to, SHUT);
        self.right(5, to, OPEN);
    }

    fn outcomes(&self, hand: usize) -> Vec<Outcome> {
        self.log.iter().filter_map(|r| r[hand].outcome).collect()
    }

    fn cells(&self) -> HashMap<(i32, i32, i32), u8> {
        let o = &self.t.session.objects[0];
        let t = o.translation;
        o.cells
            .iter()
            .map(|(c, v)| ((c.0 + t.0, c.1 + t.1, c.2 + t.2), *v))
            .collect()
    }
}

#[test]
fn hovering_shows_the_target_and_edits_nothing() {
    let mut r = rig();
    for (x, y) in [(0, 0), (3, -2), (-4, 1), (2, 2)] {
        let report = r.right(20, over(x, y, HOVER), OPEN);
        assert!(report.tracked && report.cursor.is_some());
        assert_eq!(report.phase, PinchPhase::Open);
        let target = report.target.expect("a target under the fingertip");
        assert_eq!(target.write, (x, y, 0), "at ({x}, {y})");
        assert!(target.ground && target.inside);
    }
    // A hand well above the table reaches nothing.
    let report = r.right(30, over(0, 0, 12.0), OPEN);
    assert!(report.cursor.is_some() && report.target.is_none());
    assert_eq!(r.t.cell_count(), 0);
    assert_eq!(r.t.history(), (0, 0));
    assert!(r.outcomes(1).is_empty());
    assert!(
        r.log.iter().all(|f| !f[0].tracked),
        "no left hand was given"
    );
}

#[test]
fn a_pinch_adds_one_cell_as_one_undo_step() {
    let mut r = rig();
    let at = over(2, 1, HOVER);
    r.right(10, at, OPEN);
    let held = r.right(15, at, SHUT);
    assert_eq!(held.phase, PinchPhase::Held);
    assert!(held.owner);
    r.right(3, at, OPEN);
    assert_eq!(
        r.cells(),
        HashMap::from([((2, 1, 0), r.t.session.active_slot)])
    );
    assert_eq!(r.t.history(), (1, 0));
    let o = r.outcomes(1);
    assert_eq!(o.first(), Some(&Outcome::Armed));
    assert_eq!(o.last(), Some(&Outcome::Committed));
    assert!(r.t.undo());
    assert_eq!(r.t.cell_count(), 0);
    assert!(r.t.redo());
    assert_eq!(r.t.cell_count(), 1);
}

#[test]
fn a_held_pinch_strokes_a_row_as_one_undo_step() {
    let mut r = rig();
    r.stroke(over(0, 0, HOVER), over(5, 0, HOVER));
    let got = r.cells();
    for x in 0..=5 {
        assert!(got.contains_key(&(x, 0, 0)), "missing {x}: {got:?}");
    }
    assert_eq!(got.len(), 6, "{got:?}");
    assert_eq!(r.t.history(), (1, 0));
    assert!(r.t.undo());
    assert_eq!(r.t.cell_count(), 0);
    assert!(r.t.redo());
    assert_eq!(r.t.cell_count(), 6);
}

#[test]
fn paint_and_erase_strokes_go_through_the_same_session() {
    let mut r = rig();
    r.stroke(over(0, 0, HOVER), over(3, 0, HOVER));
    assert_eq!(r.t.cell_count(), 4);
    r.t.set_mode(Mode::Paint);
    assert!(r.t.set_slot(9));
    // Over the row's top faces.
    let top = HOVER + 1.0;
    let hover = r.right(10, over(1, 0, top), OPEN);
    assert_eq!(hover.target.map(|t| t.cell), Some((1, 0, 0)));
    r.stroke(over(0, 0, top), over(3, 0, top));
    assert!(r.cells().values().all(|v| *v == 9), "{:?}", r.cells());
    r.t.set_mode(Mode::Erase);
    r.stroke(over(0, 0, top), over(3, 0, top));
    assert_eq!(r.t.cell_count(), 0);
    assert_eq!(r.t.history(), (3, 0));
    r.t.undo();
    assert_eq!(r.t.cell_count(), 4);
}

#[test]
fn short_and_half_pinches_edit_nothing() {
    let mut r = rig();
    let at = over(1, 1, HOVER);
    r.right(10, at, OPEN);
    // Closed for three frames (33 ms), under the confirm time.
    r.right(3, at, SHUT);
    r.right(5, at, OPEN);
    // Fingers hovering between the close and open thresholds never pinch.
    for i in 0..60 {
        let gap = if i % 2 == 0 {
            PINCH_ON + 0.001
        } else {
            PINCH_OFF - 0.001
        };
        let report = r.right(1, at, gap);
        assert_eq!(report.phase, PinchPhase::Open);
    }
    assert_eq!(r.t.cell_count(), 0);
    assert!(r.outcomes(1).is_empty(), "{:?}", r.outcomes(1));

    // A held pinch that loosens below the open threshold stays held.
    r.right(15, at, SHUT);
    for i in 0..30 {
        let gap = if i % 2 == 0 { SHUT } else { PINCH_OFF - 0.001 };
        assert_eq!(r.right(1, at, gap).phase, PinchPhase::Held);
    }
    assert!(!r.outcomes(1).contains(&Outcome::Committed));
    r.right(2, at, OPEN);
    assert_eq!(r.t.history(), (1, 0));
    assert_eq!(r.t.cell_count(), 1);
}

#[test]
fn jitter_at_a_cell_border_keeps_one_target() {
    let mut r = rig();
    // The fingertip on the border between columns 0 and 1, shaking 1 mm
    // (0.05 cell) each frame.
    let border = Vec3::new(1.0, 0.5, HOVER);
    r.right(20, border, OPEN);
    let first = r.right(1, border, OPEN).target.unwrap().write;
    for i in 0..90 {
        let shake = if i % 2 == 0 { 0.05 } else { -0.05 };
        let report = r.right(1, border + Vec3::new(shake, 0.0, 0.0), OPEN);
        assert_eq!(report.target.unwrap().write, first, "frame {i}");
    }
}

#[test]
fn losing_the_hand_mid_stroke_puts_the_cells_back() {
    let mut r = rig();
    r.stroke(over(-3, 3, HOVER), over(-3, 3, HOVER));
    let before = r.cells();
    assert_eq!(r.t.history(), (1, 0));
    let a = over(0, 3, HOVER);
    r.right(10, a, OPEN);
    r.right(15, a, SHUT);
    r.sweep(a, over(4, 3, HOVER), 20, SHUT);
    assert!(r.t.stroking());
    assert_ne!(r.cells(), before);
    // Gone for under the grace time: the stroke waits.
    for _ in 0..5 {
        let f = r.frame(&[]);
        assert!(f[1].tracked && f[1].cursor.is_none() && f[1].target.is_none());
    }
    assert!(r.t.stroking());
    // Gone for longer: the stroke is dropped and its cells put back.
    for _ in 0..10 {
        r.frame(&[]);
    }
    assert!(!r.t.stroking());
    assert_eq!(r.cells(), before);
    assert_eq!(r.t.history(), (1, 0));
    assert!(r.outcomes(1).contains(&Outcome::Cancelled));
    assert!(!r.t.hands().claims_indirect(), "no hand is seen");
    // Back, still pinched: nothing until the hand opens.
    let back = r.right(20, over(4, 3, HOVER), SHUT);
    assert_eq!(back.phase, PinchPhase::Spent);
    assert_eq!(r.cells(), before);
    r.right(5, over(4, 3, HOVER), OPEN);
    r.right(15, over(4, 3, HOVER), SHUT);
    r.right(3, over(4, 3, HOVER), OPEN);
    assert_eq!(r.t.history(), (2, 0));
    assert!(r.cells().contains_key(&(4, 3, 0)));
}

/// The shell reads the state (and so the unsaved flag) and lets recovery
/// tick after every event. Neither may close a stroke's undo step early:
/// the simulator run showed a lost hand's stroke kept and counted.
#[test]
fn reading_the_state_mid_stroke_keeps_one_undo_step_and_a_clean_cancel() {
    let dir = tempfile::tempdir().unwrap();
    let mut r = rig();
    r.t.start_recovery(dir.path().join("recovery"));
    let a = over(0, 1, HOVER);
    let b = over(4, 1, HOVER);
    let read = |r: &mut Rig| {
        assert!(r.t.has_unsaved_changes() || r.t.cell_count() == 0);
        r.t.tick().unwrap();
    };
    // A stroke committed with reads between frames: one undo step.
    r.right(10, a, OPEN);
    for _ in 0..15 {
        r.right(1, a, SHUT);
        read(&mut r);
    }
    for i in 1..=30 {
        let h = r.hand(Chirality::Right, a.lerp(b, i as f32 / 30.0), SHUT);
        r.frame(&[h]);
        read(&mut r);
    }
    r.right(3, b, OPEN);
    read(&mut r);
    assert_eq!(r.t.history(), (1, 0));
    assert_eq!(r.t.cell_count(), 5);
    assert!(r.t.undo());
    assert_eq!(r.t.cell_count(), 0);
    assert!(r.t.redo());

    // A stroke lost with reads between frames: all of it goes back.
    let before = r.cells();
    let c = over(0, 4, HOVER);
    r.right(10, c, OPEN);
    r.right(15, c, SHUT);
    for i in 1..=20 {
        let h = r.hand(
            Chirality::Right,
            c.lerp(over(3, 4, HOVER), i as f32 / 20.0),
            SHUT,
        );
        r.frame(&[h]);
        read(&mut r);
    }
    assert_ne!(r.cells(), before);
    for _ in 0..15 {
        r.frame(&[]);
        read(&mut r);
    }
    assert_eq!(r.cells(), before);
    assert_eq!(r.t.history(), (1, 0));
}

#[test]
fn a_brief_tracking_dropout_keeps_the_stroke() {
    let mut r = rig();
    let a = over(0, -2, HOVER);
    r.right(10, a, OPEN);
    r.right(15, a, SHUT);
    r.sweep(a, over(2, -2, HOVER), 20, SHUT);
    for _ in 0..4 {
        r.frame(&[]);
    }
    r.sweep(over(2, -2, HOVER), over(4, -2, HOVER), 20, SHUT);
    r.right(3, over(4, -2, HOVER), OPEN);
    assert_eq!(r.t.history(), (1, 0));
    for x in 0..=4 {
        assert!(r.cells().contains_key(&(x, -2, 0)), "missing {x}");
    }
}

#[test]
fn the_first_hand_to_pinch_owns_the_edit() {
    let mut r = rig();
    let ra = over(0, 0, HOVER);
    let la = over(-5, -5, HOVER);
    let both = |r: &mut Rig, n: usize, rt: Vec3, rg: f32, lt: Vec3, lg: f32| {
        let mut last = [HandReport::default(); 2];
        for _ in 0..n {
            let a = r.hand(Chirality::Right, rt, rg);
            let b = r.hand(Chirality::Left, lt, lg);
            last = r.frame(&[b, a]);
        }
        last
    };
    both(&mut r, 10, ra, OPEN, la, OPEN);
    // The right hand pinches alone: it owns the edit and strokes.
    let f = both(&mut r, 15, ra, SHUT, la, OPEN);
    assert!(f[1].owner && !f[0].owner);
    let rb = over(3, 0, HOVER);
    for i in 1..=20 {
        let tip = ra.lerp(rb, i as f32 / 20.0);
        both(&mut r, 1, tip, SHUT, la, OPEN);
    }
    assert!(r.t.cell_count() > 1, "the right hand's stroke wrote cells");
    // The left hand joins: two pinches hold the model, the stroke goes back.
    let f = both(&mut r, 15, rb, SHUT, la, SHUT);
    assert!(r.t.grab().is_some());
    assert!(!f[0].owner && !f[1].owner);
    assert_eq!(r.t.cell_count(), 0);
    assert!(r.outcomes(0).contains(&Outcome::Grabbed));
    both(&mut r, 3, rb, OPEN, la, OPEN);
    assert_eq!(r.t.history(), (0, 0));

    // A hand left closed after the grab edits nothing until it opens.
    let mut r = rig();
    both(&mut r, 10, ra, OPEN, la, OPEN);
    both(&mut r, 15, ra, SHUT, la, SHUT);
    assert!(r.t.grab().is_some());
    both(&mut r, 5, ra, SHUT, la, OPEN);
    assert!(r.t.grab().is_none());
    both(&mut r, 20, rb, SHUT, la, OPEN);
    assert_eq!(r.t.cell_count(), 0);
    // Opened and pinched again, alone: the first hand owns the edit.
    both(&mut r, 5, ra, OPEN, la, OPEN);
    both(&mut r, 15, ra, SHUT, la, OPEN);
    both(&mut r, 3, ra, OPEN, la, OPEN);
    assert_eq!(
        r.cells().keys().copied().collect::<Vec<_>>(),
        vec![(0, 0, 0)]
    );
}

#[test]
fn system_pinches_edit_nothing_while_hands_are_seen() {
    let mut r = rig();
    let ray = |r: &Rig| {
        let m = r.t.room_from_cells();
        (
            m.transform_point3(over(2, 2, 20.0)),
            m.transform_vector3(-Vec3::Z).normalize(),
        )
    };
    r.right(5, over(-2, -2, HOVER), OPEN);
    assert!(r.t.hands().claims_indirect());
    let (o, d) = ray(&r);
    assert_eq!(r.t.pinch_begin(1, r.time, o, d, 0.0), Outcome::HandsActive);
    assert_eq!(r.t.pinch_move(1, r.time + 0.2, o, d), Outcome::Ignored);
    assert_eq!(r.t.pinch_end(1, r.time + 0.3, o, d), Outcome::Ignored);
    assert_eq!(r.t.cell_count(), 0);

    // No hand in view: the system pinch edits as before.
    for _ in 0..20 {
        r.frame(&[]);
    }
    assert!(!r.t.hands().claims_indirect());
    assert_eq!(r.t.pinch_begin(2, r.time, o, d, 0.0), Outcome::Armed);
    assert_eq!(r.t.pinch_end(2, r.time + 0.03, o, d), Outcome::Committed);
    assert_eq!(r.t.cell_count(), 1);

    // Denied or unsupported: frames are ignored and system pinches edit.
    for status in [Status::Denied, Status::Unsupported, Status::Off] {
        r.t.set_hand_status(status);
        let f = r.right(20, over(0, 0, HOVER), SHUT);
        assert_eq!(f, HandReport::default());
        assert!(!r.t.hands().claims_indirect());
        let (o, d) = ray(&r);
        assert_eq!(r.t.pinch_begin(3, r.time, o, d, 0.0), Outcome::Armed);
        assert_eq!(r.t.pinch_end(3, r.time + 0.03, o, d), Outcome::Committed);
    }
    assert_eq!(r.t.history(), (4, 0));
}

#[test]
fn a_mode_change_lock_undo_or_exit_cancels_the_hand_stroke() {
    type Interrupt = fn(&mut Tabletop);
    let interrupts: [(&str, Interrupt); 5] = [
        ("mode", |t| t.set_mode(Mode::Paint)),
        ("lock", |t| {
            t.locked = true;
            t.cancel_all();
        }),
        ("undo", |t| {
            t.undo();
        }),
        ("tracking", |t| t.set_tracking(false)),
        ("exit", |t| t.set_hand_status(Status::Stopped)),
    ];
    for (name, interrupt) in interrupts {
        let mut r = rig();
        let a = over(0, 0, HOVER);
        r.right(10, a, OPEN);
        r.right(15, a, SHUT);
        r.sweep(a, over(3, 0, HOVER), 20, SHUT);
        assert!(r.t.stroking(), "{name}");
        interrupt(&mut r.t);
        assert!(!r.t.stroking(), "{name}");
        assert_eq!(r.t.cell_count(), 0, "{name}: the stroke's cells go back");
        assert_eq!(r.t.history(), (0, 0), "{name}");
        // The hand stays closed: nothing more is written.
        r.sweep(over(3, 0, HOVER), over(5, 0, HOVER), 20, SHUT);
        r.right(3, over(5, 0, HOVER), OPEN);
        assert_eq!(r.t.cell_count(), 0, "{name}");
        assert_eq!(r.t.history(), (0, 0), "{name}");
    }
}

#[test]
fn nothing_edits_before_the_placement_is_confirmed() {
    let mut t = Tabletop::new();
    t.set_hand_status(Status::Running);
    let index = Vec3::new(0.0, 1.0, -0.5);
    for i in 0..40 {
        let gap = if i < 10 { OPEN } else { SHUT };
        let h = Skeleton::tips(Chirality::Right, index, index - Vec3::new(0.0, gap, 0.0));
        let f = t.hand_frame(i as f64 * DT, &[h]);
        assert!(f[1].target.is_none());
    }
    assert_eq!(t.stage(), Stage::Unplaced);
    assert_eq!(t.cell_count(), 0);
}

#[test]
fn a_pinch_made_while_the_hand_moves_fast_is_refused() {
    let mut r = rig();
    let a = over(-6, 0, HOVER);
    let b = over(6, 0, HOVER);
    r.right(10, a, OPEN);
    // 12 cells (24 cm) in 6 frames: about 3.6 m/s, closing on the way.
    r.sweep(a, b, 6, SHUT);
    r.right(15, b, SHUT);
    r.right(3, b, OPEN);
    assert_eq!(r.t.cell_count(), 0);
    assert!(
        r.outcomes(1).contains(&Outcome::TooFast),
        "{:?}",
        r.outcomes(1)
    );
}

#[test]
fn the_same_frames_give_the_same_edits() {
    let run = || {
        let mut r = rig();
        r.stroke(over(-2, 0, HOVER), over(2, 3, HOVER));
        r.t.set_mode(Mode::Erase);
        r.stroke(over(0, 1, HOVER + 1.0), over(1, 2, HOVER + 1.0));
        let (cells, history) = (r.cells(), r.t.history());
        (r.log, cells, history)
    };
    let (a_log, a_cells, a_history) = run();
    let (b_log, b_cells, b_history) = run();
    assert_eq!(a_log, b_log);
    assert_eq!(a_cells, b_cells);
    assert_eq!(a_history, b_history);
    assert!(!a_cells.is_empty());
}

#[test]
fn eyes_to_the_side_aim_through_the_fingertip() {
    let mut r = rig();
    // The person sits back and to the side; the target is the cell the
    // eyes see behind the fingertip, which here is still near it.
    r.t.set_head(Mat4::IDENTITY);
    let tip = over(0, 0, HOVER);
    let report = r.right(20, tip, OPEN);
    let target = report.target.expect("target");
    let eye = Vec3::ZERO;
    let cursor = report.cursor.unwrap();
    let dir = (cursor - eye).normalize();
    let expect =
        r.t.preview(cursor - dir * r.t.placement().cell, dir)
            .unwrap();
    assert_eq!(target, expect);
    assert_eq!(target.write.2, 0);
    assert!((target.write.0).abs() <= 2 && (target.write.1).abs() <= 2);
}

// --- The C ABI -------------------------------------------------------------------

fn fx_skeleton(s: &Skeleton) -> FxHandSkeleton {
    FxHandSkeleton {
        origin_from_anchor: FxMat4 {
            m: s.origin_from_anchor.to_cols_array(),
        },
        joints: std::array::from_fn(|i| FxMat4 {
            m: s.joints[i].to_cols_array(),
        }),
        joint_tracked: std::array::from_fn(|i| u8::from(s.joint_tracked[i])),
        tracked: u8::from(s.tracked),
        chirality: s.chirality as u8,
        reserved: [0; 3],
    }
}

#[test]
fn the_abi_takes_hand_frames_and_reports_both_hands() {
    let r = rig();
    unsafe {
        let h = froxel_tt_new(ABI_VERSION);
        let head = FxMat4 {
            m: Mat4::IDENTITY.to_cols_array(),
        };
        assert_eq!(froxel_tt_place_manually(h, &head), 1);
        assert_eq!(froxel_tt_confirm(h), 1);
        let eyes = FxMat4 {
            m: r.t.placement().pose.matrix().to_cols_array(),
        };
        let mut eyes_up = eyes;
        eyes_up.m[13] += 0.45;
        assert_eq!(froxel_tt_set_head(h, &eyes_up), FX_OK);

        let mut out = FxHands::default();
        assert_eq!(froxel_tt_hands(h, &mut out), FX_OK);
        assert_eq!(out.status, Status::Off as u32);
        assert_eq!(froxel_tt_set_hand_tracking(h, 9), FX_ERR_RANGE);
        assert_eq!(
            froxel_tt_set_hand_tracking(h, Status::Running as u32),
            FX_OK
        );

        let at = over(1, 1, HOVER);
        let mut time = 1.0;
        let mut send = |gap: f32, n: usize, out: &mut FxHands| {
            for _ in 0..n {
                time += DT;
                let s = fx_skeleton(&r.hand(Chirality::Right, at, gap));
                assert_eq!(froxel_tt_hand_frame(h, time, &s, 1, out), FX_OK);
            }
        };
        send(OPEN, 10, &mut out);
        let right = out.hand[1];
        assert_eq!(out.status, Status::Running as u32);
        assert_eq!(out.claims_indirect, 1);
        assert_eq!(
            (right.tracked, right.has_cursor, right.has_target),
            (1, 1, 1)
        );
        assert_eq!(right.target.write, [1, 1, 0]);
        assert_eq!(out.hand[0].tracked, 0);
        send(SHUT, 15, &mut out);
        assert_eq!(out.hand[1].phase, PinchPhase::Held as u8);
        assert_eq!(out.hand[1].owner, 1);
        send(OPEN, 1, &mut out);
        assert_eq!(out.hand[1].has_outcome, 1);
        assert_eq!(out.hand[1].outcome, Outcome::Committed as i32);
        let mut state = std::mem::zeroed::<FxState>();
        assert_eq!(froxel_tt_state(h, &mut state), FX_OK);
        assert_eq!((state.cell_count, state.undo_count), (1, 1));

        // A system pinch now is kept out.
        let origin = FxVec3 {
            x: 0.0,
            y: 1.0,
            z: -0.5,
        };
        let down = FxVec3 {
            x: 0.0,
            y: -1.0,
            z: 0.0,
        };
        assert_eq!(
            froxel_tt_pinch(h, PINCH_BEGIN, 1, time, origin, down, 0.0),
            Outcome::HandsActive as i32
        );

        // Bad frames are refused with a code.
        let s = fx_skeleton(&r.hand(Chirality::Right, at, OPEN));
        let two = [s, s];
        assert_eq!(
            froxel_tt_hand_frame(h, time + 1.0, two.as_ptr(), 2, &mut out),
            FX_ERR_ARG
        );
        assert_eq!(
            froxel_tt_hand_frame(h, time + 1.0, two.as_ptr(), 3, &mut out),
            FX_ERR_RANGE
        );
        assert_eq!(
            froxel_tt_hand_frame(h, time + 1.0, std::ptr::null(), 1, &mut out),
            FX_ERR_NULL
        );
        assert_eq!(
            froxel_tt_hand_frame(h, f64::NAN, &s, 1, &mut out),
            FX_ERR_ARG
        );
        let mut odd = s;
        odd.chirality = 5;
        assert_eq!(
            froxel_tt_hand_frame(h, time + 1.0, &odd, 1, &mut out),
            FX_ERR_RANGE
        );
        // A broken index joint is an untracked hand, not an error.
        let mut broken = s;
        broken.joints[INDEX_TIP].m[12] = f32::NAN;
        time += 1.0;
        for _ in 0..20 {
            time += DT;
            assert_eq!(froxel_tt_hand_frame(h, time, &broken, 1, &mut out), FX_OK);
        }
        assert_eq!(out.hand[1].tracked, 0);
        // No hands at all, NULL allowed with a count of 0, and no out.
        assert_eq!(
            froxel_tt_hand_frame(h, time + DT, std::ptr::null(), 0, std::ptr::null_mut()),
            FX_OK
        );
        assert_eq!(froxel_tt_hands(h, std::ptr::null_mut()), FX_ERR_NULL);
        assert_eq!(froxel_tt_set_hand_tracking(h, Status::Denied as u32), FX_OK);
        assert_eq!(froxel_tt_hands(h, &mut out), FX_OK);
        assert_eq!(out.status, Status::Denied as u32);
        assert_eq!(out.claims_indirect, 0);
        froxel_tt_free(h);
    }
}
