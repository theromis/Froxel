//! The walk cycle generator (`state/walk.rs`): feet on the ground through
//! the stance and up through the swing, at two character sizes.

use glam::Vec3;
use serde_json::json;

use super::*;
use crate::remote::apply;
use crate::state::Session;

/// A pelvis at `height` with two legs `width` apart: hip, knee (bent a
/// little forward, toward -Y), and foot on the ground at z = 0.
pub(crate) fn biped(height: f32, width: f32) -> Session {
    let mut doc = Session::new();
    let add = |doc: &mut Session, name: &str, parent: Option<&str>, pivot: [f32; 3]| {
        let mut args = json!({"name": name, "pivot": pivot});
        if let Some(parent) = parent {
            args["parent"] = json!(parent);
        }
        apply(doc, "rig.add", &args).unwrap();
    };
    add(&mut doc, "pelvis", None, [0.0, 0.0, height * 1.05]);
    for (side, y) in [("l", width * 0.5), ("r", -width * 0.5)] {
        let hip = format!("{side}_hip");
        let knee = format!("{side}_knee");
        add(&mut doc, &hip, Some("pelvis"), [y, 0.0, height]);
        add(
            &mut doc,
            &knee,
            Some(&hip),
            [y, -0.05 * height, height * 0.5],
        );
        add(
            &mut doc,
            &format!("{side}_foot"),
            Some(&knee),
            [y, 0.0, 0.0],
        );
    }
    doc
}

fn foot(doc: &Session, name: &str) -> Vec3 {
    let index = doc.skeleton.index_of(name).unwrap();
    crate::rig::posed_joints(&doc.skeleton, &doc.pose).unwrap()[index].0
}

#[test]
fn the_step_path_slides_back_on_the_ground_then_swings_forward() {
    assert_eq!(step_path(0.0, 4.0, 1.0), (2.0, 0.0));
    assert_eq!(step_path(0.25, 4.0, 1.0), (0.0, 0.0));
    let (along, rise) = step_path(0.75, 4.0, 1.0);
    assert!(along.abs() < 1e-6 && (rise - 1.0).abs() < 1e-6);
    assert_eq!(step_path(1.0, 4.0, 1.0), step_path(0.0, 4.0, 1.0));
    assert!((hip_drop(0.0, 1.0, 0.5) - 1.5).abs() < 1e-6);
    assert!((hip_drop(0.25, 1.0, 0.5) - 1.0).abs() < 1e-6);
}

#[test]
fn feet_follow_the_step_path_on_two_characters_of_different_sizes() {
    for (height, width) in [(8.0_f32, 4.0_f32), (30.0, 10.0)] {
        let mut doc = biped(height, width);
        let spec = WalkSpec::new("walk", "l_foot", "r_foot");
        let report = doc.walk_cycle(&spec).unwrap();
        assert_eq!(report.hips.as_deref(), Some("pelvis"));
        assert_eq!(report.bones, 7);
        assert!(report.error < 1e-3, "{height}: {}", report.error);
        let leg = report.leg;
        assert!((report.stride - 0.6 * leg).abs() < 1e-4);
        // At every key, each foot is where the path puts it: the stance
        // foot on the ground, the swing foot up to `lift` at mid-swing.
        let keys = 8;
        for step in 0..=keys {
            let phase = step as f32 / keys as f32;
            doc.show_clip_time(phase * spec.duration);
            for (side, name) in [(0.0, "l_foot"), (0.5, "r_foot")] {
                let (along, rise) = step_path(phase + side, report.stride, report.lift);
                let at = foot(&doc, name);
                let y = if name == "l_foot" {
                    width * 0.5
                } else {
                    -width * 0.5
                };
                let want = Vec3::new(y, -along, rise);
                assert!(
                    (at - want).length() < 1e-3 * height,
                    "{height} {name} at {phase}: {at} vs {want}"
                );
            }
        }
        // Between keys, the stance foot stays near the ground: the smooth
        // curves through the keys drift less than 4% of the leg.
        for step in 0..40 {
            let phase = step as f32 / 40.0;
            doc.show_clip_time(phase * spec.duration);
            let name = if phase.rem_euclid(1.0) < 0.5 {
                "l_foot"
            } else {
                "r_foot"
            };
            let z = foot(&doc, name).z;
            assert!(z.abs() < 0.04 * leg, "{height} {name} at {phase}: z {z}");
        }
        // The feet stay flat: at their bind world rotation at every key.
        let bind = crate::rig::posed_joints(&doc.skeleton, &crate::rig::Pose::new()).unwrap();
        for step in 0..8 {
            doc.show_clip_time(step as f32 / 8.0);
            let now = crate::rig::posed_joints(&doc.skeleton, &doc.pose).unwrap();
            for name in ["l_foot", "r_foot"] {
                let index = doc.skeleton.index_of(name).unwrap();
                let angle = now[index].1.angle_between(bind[index].1);
                assert!(angle < 1e-3, "{name} tipped {angle} at key {step}");
            }
        }
        // The hips drop and bob: lowest with both feet down.
        doc.show_clip_time(0.0);
        let low = foot(&doc, "pelvis").z;
        doc.show_clip_time(0.25 * spec.duration);
        let high = foot(&doc, "pelvis").z;
        assert!(high > low && low < height * 1.05, "{low} {high}");
    }
}

#[test]
fn walk_cycle_is_one_undo_step_and_loops() {
    let mut doc = biped(12.0, 6.0);
    let steps = doc.undo_mark();
    let reply = apply(
        &mut doc,
        "clip.walk",
        &json!({"name": "walk", "feet": ["l_foot", "r_foot"], "duration": 1.2, "keys": 12}),
    )
    .unwrap();
    assert_eq!(doc.undo_mark(), steps + 1);
    assert_eq!(reply["hips"], "pelvis");
    assert_eq!(reply["bones"], 7);
    let clip = &doc.clips[0];
    for track in &clip.tracks {
        assert_eq!(track.interpolation, crate::rig::Interpolation::Smooth);
        assert_eq!(track.keys.len(), 13);
        // The last key is the first again, so the loop has no jump.
        let (first, last) = (&track.keys[0], &track.keys[12]);
        assert!((last.time - 1.2).abs() < 1e-5);
        if let (Some(a), Some(b)) = (first.rotation, last.rotation) {
            let dot: f32 = (0..4).map(|i| a[i] * b[i]).sum();
            assert!(dot.abs() > 0.9999, "{a:?} {b:?}");
        }
    }
    doc.undo();
    assert!(doc.clips.is_empty());
    // A second call replaces the legs' keys in place.
    apply(
        &mut doc,
        "clip.walk",
        &json!({"name": "walk", "feet": ["l_foot", "r_foot"]}),
    )
    .unwrap();
    apply(
        &mut doc,
        "clip.walk",
        &json!({"name": "walk", "feet": ["l_foot", "r_foot"], "stride": 3}),
    )
    .unwrap();
    assert_eq!(doc.clips.len(), 1);
    let err = apply(
        &mut doc,
        "clip.walk",
        &json!({"name": "walk", "feet": ["l_foot", "r_foot"], "stride": 40}),
    )
    .unwrap_err();
    assert!(err.contains("stride"), "{err}");
    let err = apply(
        &mut doc,
        "clip.walk",
        &json!({"name": "walk", "feet": ["l_foot", "l_foot"]}),
    )
    .unwrap_err();
    assert!(err.contains("different"), "{err}");
}

#[test]
fn the_feet_are_guessed_lowest_leaves_left_on_plus_x() {
    let doc = biped(10.0, 4.0);
    assert_eq!(
        guess_feet(&doc.skeleton),
        Some(("l_foot".to_string(), "r_foot".to_string()))
    );
}

/// An eye check, not run by default: a voxel biped walks, and a preview
/// of every other key is written to `FROXEL_WALK_DIR`.
#[test]
#[ignore]
fn eye_check_walk_previews() {
    let Ok(dir) = std::env::var("FROXEL_WALK_DIR") else {
        return;
    };
    let mut doc = biped(16.0, 6.0);
    let parts = [
        ("pelvis", [-4, -2, 16, 4, 2, 24], 2),
        ("l_hip", [2, -1, 9, 4, 1, 15], 3),
        ("l_knee", [2, -1, 1, 4, 1, 8], 3),
        ("l_foot", [2, -4, 0, 4, 1, 0], 5),
        ("r_hip", [-4, -1, 9, -2, 1, 15], 4),
        ("r_knee", [-4, -1, 1, -2, 1, 8], 4),
        ("r_foot", [-4, -4, 0, -2, 1, 0], 5),
    ];
    for (i, (bone, b, slot)) in parts.iter().enumerate() {
        if i > 0 {
            apply(&mut doc, "object.add", &json!({"name": bone})).unwrap();
        }
        let index = doc.objects.len() - 1;
        doc.select_object(index);
        apply(
            &mut doc,
            "voxel.fill",
            &json!({"x0": b[0], "y0": b[1], "z0": b[2], "x1": b[3], "y1": b[4], "z1": b[5], "palette": slot}),
        )
        .unwrap();
        apply(&mut doc, "rig.bind", &json!({"index": index, "bone": bone})).unwrap();
    }
    doc.walk_cycle(&WalkSpec::new("walk", "l_foot", "r_foot"))
        .unwrap();
    for step in 0..4 {
        doc.show_clip_time(step as f32 * 0.25);
        apply(
            &mut doc,
            "render.preview",
            &json!({"path": format!("{dir}/walk_{step}.png"), "yaw": 0, "pitch": 0.1, "width": 320}),
        )
        .unwrap();
    }
}
