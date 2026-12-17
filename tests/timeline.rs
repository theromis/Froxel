//! The clip timeline (`state/timeline.rs`): the playhead poses the preview
//! as the clip has it, playback wraps at the loop boundary or stops at the
//! end, moving the playhead adds no undo step, and MCP `pose_at_clip`.

use serde_json::json;

use super::wrapped_time;
use crate::remote::apply;
use crate::rig::ClipKey;
use crate::state::Session;

/// A quarter turn about Z.
const QUARTER: [f32; 4] = [
    0.0,
    0.0,
    std::f32::consts::FRAC_1_SQRT_2,
    std::f32::consts::FRAC_1_SQRT_2,
];

/// One bone, "arm", and a clip "wave" that turns it a quarter turn about Z
/// at 0.5 s and back at 1 s.
fn waving() -> Session {
    let mut doc = Session::new();
    apply(
        &mut doc,
        "rig.add",
        &json!({"name": "arm", "pivot": [0, 0, 0]}),
    )
    .unwrap();
    doc.add_clip("wave").unwrap();
    let key = |time: f32, rotation: [f32; 4]| ClipKey {
        time,
        rotation: Some(rotation),
        translation: None,
        scale: [1.0, 1.0, 1.0],
    };
    doc.set_clip_keys(
        "wave",
        "arm",
        vec![
            key(0.0, [0.0, 0.0, 0.0, 1.0]),
            key(0.5, QUARTER),
            key(1.0, [0.0, 0.0, 0.0, 1.0]),
        ],
    )
    .unwrap();
    doc.selected_clip = Some(0);
    doc
}

/// The arm's turn about Z in the preview, in degrees (0 when unposed).
fn arm_degrees(doc: &Session) -> f32 {
    doc.pose.get("arm").map_or(0.0, |pose| {
        let q = glam::Quat::from_array(pose.rotation);
        let (axis, angle) = q.to_axis_angle();
        (angle * axis.z.signum()).to_degrees()
    })
}

#[test]
fn wrapping_holds_or_loops_a_time_into_the_clip() {
    assert_eq!(wrapped_time(1.25, 1.0, true), 0.25);
    assert_eq!(wrapped_time(-0.25, 1.0, true), 0.75);
    assert_eq!(wrapped_time(1.25, 1.0, false), 1.0);
    assert_eq!(wrapped_time(-1.0, 1.0, false), 0.0);
    assert_eq!(wrapped_time(3.0, 0.0, true), 0.0, "a one-key clip");
    assert_eq!(wrapped_time(f32::NAN, 1.0, true), 0.0);
}

#[test]
fn the_playhead_poses_the_preview_without_an_undo_step() {
    let mut doc = waving();
    let steps = doc.undo_mark();
    doc.show_clip_time(0.5);
    assert!(
        (arm_degrees(&doc) - 90.0).abs() < 0.1,
        "{}",
        arm_degrees(&doc)
    );
    doc.show_clip_time(0.25);
    assert!(
        (arm_degrees(&doc) - 45.0).abs() < 0.1,
        "{}",
        arm_degrees(&doc)
    );
    doc.show_clip_time(0.0);
    assert!(doc.pose.is_empty(), "the rest pose is no preview");
    assert_eq!(doc.undo_mark(), steps);
    // Past the end the last key holds.
    doc.show_clip_time(5.0);
    assert!(arm_degrees(&doc).abs() < 0.1);
    assert_eq!(doc.clip_time, 5.0);
}

#[test]
fn looping_playback_crosses_the_end_into_the_start() {
    let mut doc = waving();
    doc.show_clip_time(0.9);
    doc.toggle_playback();
    assert!(doc.playback.playing);
    // 0.9 + 0.35 crosses the 1 s end and lands at 0.25 of the next loop.
    assert!(doc.advance_playback(0.35));
    assert!((doc.clip_time - 0.25).abs() < 1e-5, "{}", doc.clip_time);
    assert!((arm_degrees(&doc) - 45.0).abs() < 0.1);
    // Many small steps around the loop never leave the clip.
    for _ in 0..200 {
        assert!(doc.advance_playback(1.0 / 60.0));
        assert!((0.0..1.0).contains(&doc.clip_time), "{}", doc.clip_time);
    }
    doc.toggle_playback();
    assert!(!doc.playback.playing);
    assert!(!doc.advance_playback(0.1));
}

#[test]
fn playback_without_loop_stops_at_the_end_and_starts_over_on_play() {
    let mut doc = waving();
    doc.playback.looping = false;
    doc.show_clip_time(0.75);
    doc.toggle_playback();
    assert!(!doc.advance_playback(0.5), "it stops at the end");
    assert!(!doc.playback.playing);
    assert_eq!(doc.clip_time, 1.0);
    doc.toggle_playback();
    assert_eq!(doc.clip_time, 0.0, "Play at the end starts over");
    assert!(doc.playback.playing);
}

#[test]
fn playback_needs_a_clip_and_stops_when_it_goes() {
    let mut doc = waving();
    doc.selected_clip = None;
    doc.toggle_playback();
    assert!(!doc.playback.playing);
    doc.selected_clip = Some(0);
    doc.toggle_playback();
    doc.remove_selected_clip().unwrap();
    assert!(!doc.advance_playback(0.1));
    assert!(!doc.playback.playing);
}

#[test]
fn undo_of_a_key_leaves_the_playhead_and_replays_the_old_keys() {
    let mut doc = waving();
    // Key a half turn at 0.5 s over the quarter turn, then undo it.
    doc.show_clip_time(0.5);
    doc.selected_bone = Some(0);
    let half = crate::rig::BonePose::rotation([0.0, 0.0, 1.0, 0.0]);
    doc.pose.insert("arm".into(), half);
    doc.key_pose().unwrap();
    doc.show_clip_time(0.5);
    assert!(
        (arm_degrees(&doc).abs() - 180.0).abs() < 0.1,
        "{}",
        arm_degrees(&doc)
    );
    doc.undo();
    doc.show_clip_time(0.5);
    assert!(
        (arm_degrees(&doc) - 90.0).abs() < 0.1,
        "{}",
        arm_degrees(&doc)
    );
}

#[test]
fn pose_at_clip_selects_the_clip_and_poses_it_as_one_undo_step() {
    let mut doc = waving();
    doc.selected_clip = None;
    let steps = doc.undo_mark();
    let reply = apply(
        &mut doc,
        "pose.clip",
        &json!({"name": "wave", "time": 1.25, "loop": true}),
    )
    .unwrap();
    assert_eq!(reply["time"], 0.25);
    assert_eq!(reply["length"], 1.0);
    assert_eq!(reply["bones"], 1);
    assert_eq!(doc.selected_clip, Some(0));
    assert!((arm_degrees(&doc) - 45.0).abs() < 0.1);
    assert_eq!(doc.undo_mark(), steps + 1);
    // Without loop a time past the end holds the last key.
    let reply = apply(
        &mut doc,
        "pose.clip",
        &json!({"name": "wave", "time": 1.25}),
    )
    .unwrap();
    assert_eq!(reply["time"], 1.0);
    let err = apply(&mut doc, "pose.clip", &json!({"name": "run"})).unwrap_err();
    assert!(err.contains("unknown clip"), "{err}");
    doc.undo();
    doc.undo();
    assert!(doc.pose.is_empty());
}
