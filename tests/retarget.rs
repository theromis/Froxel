//! Retargeting (`state/retarget.rs`): a walk made on a small character and
//! keyed onto a large one keeps its feet on the ground; bones pair by name
//! or a map; one undo step.

use std::collections::HashMap;

use glam::Vec3;
use serde_json::json;

use crate::remote::apply;
use crate::state::walk::tests::biped;
use crate::state::walk::{step_path, WalkSpec};
use crate::state::Session;

fn joint(doc: &Session, name: &str) -> Vec3 {
    let index = doc.skeleton.index_of(name).unwrap();
    crate::rig::posed_joints(&doc.skeleton, &doc.pose).unwrap()[index].0
}

/// A small biped with a walk, written to a temporary `.vox`.
fn small_walker(tag: &str) -> (std::path::PathBuf, crate::state::walk::WalkReport) {
    let mut doc = biped(8.0, 4.0);
    doc.objects[0].cells = [((0, 0, 0), 1u8)].into_iter().collect();
    let report = doc
        .walk_cycle(&WalkSpec::new("walk", "l_foot", "r_foot"))
        .unwrap();
    let path =
        std::env::temp_dir().join(format!("froxel-retarget-{}-{tag}.vox", std::process::id()));
    doc.write_vox_copy(&path).unwrap();
    (path, report)
}

#[test]
fn a_walk_from_a_small_character_keeps_a_large_ones_feet_on_the_ground() {
    let (path, small) = small_walker("feet");
    let mut big = biped(30.0, 10.0);
    let made = big
        .retarget_clip("walk", Some(&path), None, &HashMap::new(), None)
        .unwrap();
    let _ = std::fs::remove_file(&path);
    assert!(made.skipped.is_empty(), "{:?}", made.skipped);
    assert!((made.scale - 30.0 / 8.0).abs() < 1e-3, "{}", made.scale);
    assert_eq!(big.selected_clip, Some(0));
    // At each key both feet are where the small walk's path, grown by the
    // scale, puts them.
    let (stride, lift) = (small.stride * made.scale, small.lift * made.scale);
    for step in 0..=8 {
        let phase = step as f32 / 8.0;
        big.show_clip_time(phase);
        for (side, name, x) in [(0.0, "l_foot", 5.0), (0.5, "r_foot", -5.0)] {
            let (along, rise) = step_path(phase + side, stride, lift);
            let want = Vec3::new(x, -along, rise);
            let at = joint(&big, name);
            assert!(
                (at - want).length() < 0.03,
                "{name} at {phase}: {at} vs {want}"
            );
        }
    }
}

#[test]
fn bones_pair_by_a_map_and_unpaired_ones_are_reported() {
    let (path, _) = small_walker("map");
    let mut other = Session::new();
    let add = |doc: &mut Session, name: &str, parent: Option<&str>, pivot: [f32; 3]| {
        let mut args = json!({"name": name, "pivot": pivot});
        if let Some(parent) = parent {
            args["parent"] = json!(parent);
        }
        apply(doc, "rig.add", &args).unwrap();
    };
    add(&mut other, "Hips", None, [0.0, 0.0, 10.5]);
    add(&mut other, "LeftUpLeg", Some("Hips"), [2.0, 0.0, 10.0]);
    add(&mut other, "LeftLeg", Some("LeftUpLeg"), [2.0, -0.5, 5.0]);
    add(&mut other, "LeftFoot", Some("LeftLeg"), [2.0, 0.0, 0.0]);
    let reply = apply(
        &mut other,
        "clip.retarget",
        &json!({
            "clip": "walk",
            "path": path,
            "name": "stroll",
            "bones": {"pelvis": "Hips", "l_hip": "LeftUpLeg", "l_knee": "LeftLeg", "l_foot": "LeftFoot"}
        }),
    )
    .unwrap();
    assert_eq!(reply["name"], "stroll");
    assert_eq!(reply["bones"], 4);
    let mut skipped: Vec<String> = serde_json::from_value(reply["skipped"].clone()).unwrap();
    skipped.sort();
    assert_eq!(skipped, ["r_foot", "r_hip", "r_knee"]);
    assert_eq!(other.clips[0].tracks.len(), 4);
    // The left foot still lands on the ground at the start of its stance.
    other.show_clip_time(0.0);
    assert!(
        joint(&other, "LeftFoot").z.abs() < 0.05,
        "{}",
        joint(&other, "LeftFoot")
    );
    // Nothing to pair: refused, and no clip is left behind.
    let err = apply(
        &mut other,
        "clip.retarget",
        &json!({"clip": "walk", "path": path, "name": "none"}),
    )
    .unwrap_err();
    assert!(err.contains("pair"), "{err}");
    assert_eq!(other.clips.len(), 1);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_clip_of_this_document_copies_under_a_new_name_in_one_undo_step() {
    let mut doc = biped(10.0, 4.0);
    doc.walk_cycle(&WalkSpec::new("walk", "l_foot", "r_foot"))
        .unwrap();
    let steps = doc.undo_mark();
    let err = apply(&mut doc, "clip.retarget", &json!({"clip": "walk"})).unwrap_err();
    assert!(err.contains("already exists"), "{err}");
    let reply = apply(
        &mut doc,
        "clip.retarget",
        &json!({"clip": "walk", "name": "fast walk", "scale": 1.0}),
    )
    .unwrap();
    assert_eq!(reply["scale"], 1.0);
    assert_eq!(doc.undo_mark(), steps + 1);
    for (copy, from) in doc.clips[1].tracks.iter().zip(&doc.clips[0].tracks) {
        assert_eq!(copy.bone, from.bone);
        assert_eq!(copy.interpolation, from.interpolation);
        for (a, b) in copy.keys.iter().zip(&from.keys) {
            let (a, b) = (
                a.rotation.unwrap_or_default(),
                b.rotation.unwrap_or_default(),
            );
            assert!((0..4).all(|i| (a[i] - b[i]).abs() < 1e-5), "{a:?} {b:?}");
        }
    }
    doc.undo();
    assert_eq!(doc.clips.len(), 1);
    let err = apply(
        &mut doc,
        "clip.retarget",
        &json!({"clip": "run", "name": "x"}),
    )
    .unwrap_err();
    assert!(err.contains("walk"), "the error lists the clips: {err}");
}

#[test]
fn import_clips_brings_every_clip_and_renames_a_clash() {
    let (path, _) = small_walker("import");
    let mut big = biped(20.0, 8.0);
    big.add_clip("walk").unwrap();
    let steps = big.undo_mark();
    let names = big.import_clips(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(names, ["walk 2"]);
    assert_eq!(big.undo_mark(), steps + 1);
    assert_eq!(big.clips[1].tracks.len(), 7);
    assert!(big.clips[1]
        .tracks
        .iter()
        .all(|track| track.interpolation == crate::rig::Interpolation::Smooth));
}

#[test]
fn a_smooth_clip_survives_a_save_and_open() {
    // MVAN version 4 (a track's interpolation) must be one the reader takes,
    // or a smooth clip is dropped as a newer chunk on opening.
    let mut doc = biped(8.0, 4.0);
    doc.objects[0].cells = [((0, 0, 0), 1u8)].into_iter().collect();
    doc.walk_cycle(&WalkSpec::new("walk", "l_foot", "r_foot"))
        .unwrap();
    let bytes = doc.vox_bytes().unwrap();
    let loaded = crate::state::vox::load_vox(&bytes).unwrap();
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    assert_eq!(loaded.clips, doc.clips);
}
