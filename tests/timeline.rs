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

/// The key times of the arm's track in "wave".
fn arm_times(doc: &Session) -> Vec<f32> {
    doc.clips[0]
        .tracks
        .iter()
        .find(|track| track.bone == "arm")
        .map(|track| track.keys.iter().map(|key| key.time).collect())
        .unwrap_or_default()
}

#[test]
fn a_moved_key_keeps_its_pose_at_the_new_time_in_one_undo_step() {
    let mut doc = waving();
    let steps = doc.undo_mark();
    assert_eq!(doc.move_clip_key("wave", 0.5, 0.75, None).unwrap(), 1);
    assert_eq!(arm_times(&doc), vec![0.0, 0.75, 1.0]);
    assert_eq!(doc.undo_mark(), steps + 1);
    doc.show_clip_time(0.75);
    assert!((arm_degrees(&doc) - 90.0).abs() < 0.1);
    // Past the last key the order is kept sorted, and the length grows.
    doc.move_clip_key("wave", 0.75, 2.0, Some("arm")).unwrap();
    assert_eq!(arm_times(&doc), vec![0.0, 1.0, 2.0]);
    assert_eq!(doc.timeline_length(), 2.0);
    doc.undo();
    doc.undo();
    assert_eq!(arm_times(&doc), vec![0.0, 0.5, 1.0]);
}

#[test]
fn a_key_cannot_land_on_another_key_of_its_bone() {
    let mut doc = waving();
    let err = doc.move_clip_key("wave", 0.5, 1.0, None).unwrap_err();
    assert!(err.contains("already has a key"), "{err}");
    assert_eq!(arm_times(&doc), vec![0.0, 0.5, 1.0]);
    let err = doc.move_clip_key("wave", 0.3, 0.4, None).unwrap_err();
    assert!(err.contains("no key at"), "{err}");
    let err = doc.move_clip_key("wave", 0.5, -1.0, None).unwrap_err();
    assert!(err.contains("at least 0"), "{err}");
}

#[test]
fn removing_keys_drops_an_emptied_track_and_undoes() {
    let mut doc = waving();
    doc.selected_key = Some(0.5);
    assert_eq!(doc.remove_selected_key().unwrap(), 1);
    assert_eq!(arm_times(&doc), vec![0.0, 1.0]);
    assert_eq!(doc.selected_key, None);
    doc.remove_clip_key("wave", 0.0, Some("arm")).unwrap();
    doc.remove_clip_key("wave", 1.0, None).unwrap();
    assert!(doc.clips[0].tracks.is_empty(), "the arm has no key left");
    for _ in 0..3 {
        doc.undo();
    }
    assert_eq!(arm_times(&doc), vec![0.0, 0.5, 1.0]);
}

#[test]
fn mcp_moves_and_removes_clip_keys() {
    let mut doc = waving();
    let reply = apply(
        &mut doc,
        "clip.move_key",
        &json!({"name": "wave", "time": 0.5, "to": 0.6}),
    )
    .unwrap();
    assert_eq!(reply["keys"], 1);
    let reply = apply(
        &mut doc,
        "clip.remove_key",
        &json!({"name": "wave", "time": 0.6, "bone": "arm"}),
    )
    .unwrap();
    assert_eq!(reply["keys"], 1);
    assert_eq!(arm_times(&doc), vec![0.0, 1.0]);
    let err = apply(
        &mut doc,
        "clip.remove_key",
        &json!({"name": "wave", "time": 0.0, "bone": "leg"}),
    )
    .unwrap_err();
    assert!(err.contains("unknown bone"), "{err}");
}

#[test]
fn step_holds_each_key_and_smooth_eases_through_them() {
    use crate::rig::Interpolation;
    let mut doc = waving();
    doc.set_clip_interpolation("wave", Interpolation::Step, None)
        .unwrap();
    doc.show_clip_time(0.49);
    assert!(arm_degrees(&doc).abs() < 0.1, "held at the first key");
    doc.show_clip_time(0.5);
    assert!((arm_degrees(&doc) - 90.0).abs() < 0.1);
    doc.set_clip_interpolation("wave", Interpolation::Smooth, Some("arm"))
        .unwrap();
    // Through every key.
    for (time, want) in [(0.0, 0.0), (0.5, 90.0), (1.0, 0.0)] {
        doc.show_clip_time(time);
        assert!(
            (arm_degrees(&doc) - want).abs() < 0.1,
            "{time}: {}",
            arm_degrees(&doc)
        );
    }
    // Flat at the ends: early on it has turned less than a linear track.
    doc.show_clip_time(0.05);
    let smooth = arm_degrees(&doc);
    doc.set_clip_interpolation("wave", Interpolation::Linear, None)
        .unwrap();
    doc.show_clip_time(0.05);
    let linear = arm_degrees(&doc);
    assert!(
        smooth > 0.0 && smooth < linear,
        "smooth {smooth}, linear {linear}"
    );
}

#[test]
fn interpolation_is_one_undo_step_and_listed() {
    let mut doc = waving();
    let steps = doc.undo_mark();
    let reply = apply(
        &mut doc,
        "clip.interpolation",
        &json!({"name": "wave", "interpolation": "smooth"}),
    )
    .unwrap();
    assert_eq!(reply["tracks"], 1);
    assert_eq!(doc.undo_mark(), steps + 1);
    let listed = apply(&mut doc, "clip.list", &json!({})).unwrap();
    assert_eq!(listed["clips"][0]["bones"][0]["interpolation"], "smooth");
    // The same again changes nothing and adds no step.
    let reply = apply(
        &mut doc,
        "clip.interpolation",
        &json!({"name": "wave", "interpolation": "smooth"}),
    )
    .unwrap();
    assert_eq!(reply["tracks"], 0);
    assert_eq!(doc.undo_mark(), steps + 1);
    doc.undo();
    assert_eq!(
        doc.clips[0].tracks[0].interpolation,
        crate::rig::Interpolation::Linear
    );
    let err = apply(
        &mut doc,
        "clip.interpolation",
        &json!({"name": "wave", "interpolation": "bezier"}),
    )
    .unwrap_err();
    assert!(err.contains("bezier") || err.contains("linear"), "{err}");
}

#[test]
fn a_curved_track_saves_as_mvan_version_4_and_a_linear_one_stays_version_3() {
    use crate::rig::{decode_clips, encode_clips, Interpolation};
    let mut doc = waving();
    let linear = encode_clips(&doc.clips).unwrap().unwrap();
    assert_eq!(u32::from_le_bytes(linear[..4].try_into().unwrap()), 3);
    doc.set_clip_interpolation("wave", Interpolation::Smooth, None)
        .unwrap();
    let curved = encode_clips(&doc.clips).unwrap().unwrap();
    assert_eq!(u32::from_le_bytes(curved[..4].try_into().unwrap()), 4);
    assert_eq!(decode_clips(&curved).unwrap(), doc.clips);
    assert_eq!(
        decode_clips(&linear).unwrap()[0].tracks[0].interpolation,
        Interpolation::Linear
    );
}

#[test]
fn onion_skins_are_the_keys_around_the_playhead_nearest_first() {
    let mut doc = waving();
    doc.show_clip_time(0.6);
    assert!(doc.onion_ghosts().is_empty(), "off by default");
    doc.onion.on = true;
    let ghosts = doc.onion_ghosts();
    let steps: Vec<(i32, f32)> = ghosts.iter().map(|g| (g.step, g.time)).collect();
    assert_eq!(steps, vec![(-1, 0.5), (1, 1.0)]);
    // The ghost at 0.5 s is the clip's pose there: a quarter turn.
    let turn = glam::Quat::from_array(ghosts[0].pose["arm"].rotation);
    assert!((turn.to_axis_angle().1.to_degrees() - 90.0).abs() < 0.1);
    // Two before: 0.5 then 0.0, nearest first; a key under the playhead is
    // the current pose, not a ghost.
    doc.onion.before = 2;
    doc.onion.after = 0;
    let steps: Vec<(i32, f32)> = doc
        .onion_ghosts()
        .iter()
        .map(|g| (g.step, g.time))
        .collect();
    assert_eq!(steps, vec![(-1, 0.5), (-2, 0.0)]);
    doc.show_clip_time(0.5);
    let steps: Vec<f32> = doc.onion_ghosts().iter().map(|g| g.time).collect();
    assert_eq!(steps, vec![0.0]);
    // None while playing.
    doc.toggle_playback();
    assert!(doc.onion_ghosts().is_empty());
}

#[test]
fn a_ghost_outlines_only_the_parts_its_pose_moves() {
    let mut doc = waving();
    // A bar of four cells along +X, bound to the arm.
    doc.objects[0].cells = (0..4).map(|x| ((x, 0, 0), 1u8)).collect();
    apply(&mut doc, "rig.bind", &json!({"index": 0, "bone": "arm"})).unwrap();
    doc.onion.on = true;
    doc.show_clip_time(0.0);
    let ghosts = doc.onion_ghosts();
    let quarter = &ghosts.iter().find(|g| g.time == 0.5).unwrap().pose;
    let boxes = doc.ghost_boxes(quarter);
    assert_eq!(boxes.len(), 1);
    // Turned a quarter about Z at the origin: the bar now runs along +Y.
    let ys: Vec<f32> = boxes[0].iter().map(|c| c.y).collect();
    let span =
        ys.iter().cloned().fold(f32::MIN, f32::max) - ys.iter().cloned().fold(f32::MAX, f32::min);
    assert!((span - 4.0).abs() < 1e-3, "{span}");
    // The pose the preview already has moves nothing: no outline.
    doc.show_clip_time(0.5);
    assert!(doc.ghost_boxes(quarter).is_empty());
}

#[test]
fn set_view_turns_onion_skinning_on_and_reports_it() {
    let mut doc = waving();
    let reply = apply(
        &mut doc,
        "view.set",
        &json!({"frame": false, "onionSkin": true, "onionBefore": 2, "onionAfter": 0}),
    )
    .unwrap();
    assert_eq!(reply["onionSkin"], true);
    assert_eq!(reply["onionBefore"], 2);
    assert_eq!(reply["onionAfter"], 0);
    assert!(doc.onion.on);
    let err = apply(&mut doc, "view.set", &json!({"onionBefore": 9})).unwrap_err();
    assert!(err.contains("onionBefore"), "{err}");
}

#[test]
fn translation_keys_move_the_joint_in_the_preview_and_key_pose_keeps_them() {
    let mut doc = Session::new();
    apply(
        &mut doc,
        "rig.add",
        &json!({"name": "hip", "pivot": [0, 0, 10]}),
    )
    .unwrap();
    doc.add_clip("bob").unwrap();
    let key = |time: f32, z: f32| ClipKey {
        time,
        rotation: None,
        translation: Some([0.0, 0.0, z]),
        scale: [1.0, 1.0, 1.0],
    };
    doc.set_clip_keys("bob", "hip", vec![key(0.0, 10.0), key(1.0, 8.0)])
        .unwrap();
    doc.selected_clip = Some(0);
    doc.show_clip_time(0.5);
    let hip = crate::rig::posed_joints(&doc.skeleton, &doc.pose).unwrap()[0].0;
    assert!((hip.z - 9.0).abs() < 1e-4, "{hip}");
    assert_eq!(doc.pose["hip"].offset, [0.0, 0.0, -1.0]);
    // Key pose writes the moved place back as a translation key.
    doc.show_clip_time(0.25);
    doc.key_pose().unwrap();
    let keys = &doc.clips[0].tracks[0].keys;
    let keyed = keys.iter().find(|k| (k.time - 0.25).abs() < 1e-4).unwrap();
    let z = keyed.translation.unwrap()[2];
    assert!((z - 9.5).abs() < 1e-4, "{z}");
}

#[test]
fn set_pose_takes_an_offset_and_refuses_a_far_one() {
    let mut doc = Session::new();
    apply(
        &mut doc,
        "rig.add",
        &json!({"name": "hip", "pivot": [0, 0, 10]}),
    )
    .unwrap();
    apply(
        &mut doc,
        "pose.set",
        &json!({"pose": {"hip": {"offset": [0, 0, -2]}}}),
    )
    .unwrap();
    let hip = crate::rig::posed_joints(&doc.skeleton, &doc.pose).unwrap()[0].0;
    assert!((hip.z - 8.0).abs() < 1e-5);
    let err = apply(
        &mut doc,
        "pose.set",
        &json!({"pose": {"hip": {"offset": [0, 0, 1.0e6]}}}),
    )
    .unwrap_err();
    assert!(err.contains("offset"), "{err}");
}
