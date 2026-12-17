//! Animated sprite previews (`sprite_anim.rs`): every format plays the
//! sheet's own frames at the sheet's durations, and a clip imported from
//! another rig keeps one pivot, its frame timing, and the direction order.

use std::path::PathBuf;

use serde_json::json;

use super::*;
use crate::remote::apply;
use crate::state::walk::tests::biped;
use crate::state::walk::WalkSpec;
use crate::state::Session;

/// A biped with a voxel part on every bone and a walk.
fn walker(height: f32) -> Session {
    let mut doc = biped(height, height * 0.4);
    let h = height as i32;
    let parts: [(&str, [i32; 6]); 7] = [
        ("pelvis", [-3, -2, h, 3, 2, h + h / 2]),
        ("l_hip", [1, -1, h / 2 + 1, 2, 1, h - 1]),
        ("l_knee", [1, -1, 1, 2, 1, h / 2]),
        ("l_foot", [1, -3, 0, 2, 1, 0]),
        ("r_hip", [-2, -1, h / 2 + 1, -1, 1, h - 1]),
        ("r_knee", [-2, -1, 1, -1, 1, h / 2]),
        ("r_foot", [-2, -3, 0, -1, 1, 0]),
    ];
    doc.objects[0].cells = Default::default();
    for (i, (bone, b)) in parts.iter().enumerate() {
        if i > 0 {
            apply(&mut doc, "object.add", &json!({"name": bone})).unwrap();
        }
        let index = doc.objects.len() - 1;
        doc.select_object(index);
        apply(
            &mut doc,
            "voxel.fill",
            &json!({"x0": b[0], "y0": b[1], "z0": b[2], "x1": b[3], "y1": b[4], "z1": b[5], "palette": 2 + i}),
        )
        .unwrap();
        apply(&mut doc, "rig.bind", &json!({"index": index, "bone": bone})).unwrap();
    }
    doc.walk_cycle(&WalkSpec::new("walk", "l_foot", "r_foot"))
        .unwrap();
    doc
}

fn temp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("froxel-anim-{}-{name}", std::process::id()))
}

fn sheet_of(doc: &mut Session, args: serde_json::Value) -> crate::sprites::Sheet {
    let spec = crate::remote::sprites::spec(doc, &args).unwrap();
    crate::sprites::build(doc, &spec, &mut ()).unwrap()
}

#[test]
fn every_format_plays_the_sheets_frames_at_its_durations() {
    let mut doc = walker(10.0);
    let args = json!({"preset": "rpg8", "width": 48, "height": 48});
    let sheet = sheet_of(&mut doc, args.clone());
    let animation = cut(&sheet, "walk", 2, 1).unwrap();
    // 1 s at 10 fps, looping: ten frames of 100 ms.
    assert_eq!(animation.frames.len(), 10);
    assert_eq!(animation.delays_ms, vec![100; 10]);
    let frame = |step: u32| {
        sheet
            .frames
            .iter()
            .find(|f| f.source == "walk" && f.direction == 2 && f.step == step)
            .unwrap()
    };
    // The third frame is the sheet's pixels.
    let at = frame(2);
    let row = ((at.y + 20) * sheet.width + at.x) as usize * 4;
    assert_eq!(
        animation.frames[2][20 * 48 * 4..21 * 48 * 4],
        sheet.rgba[row..row + 48 * 4]
    );

    // Through MCP, each format.
    for ext in ["gif", "webp", "png"] {
        let path = temp(&format!("walk.{ext}"));
        let mut call = args.clone();
        call["path"] = json!(path);
        call["direction"] = json!(2);
        let reply = apply(&mut doc, "sprites.animate", &call).unwrap();
        assert_eq!(reply["frames"], 10, "{ext}");
        assert_eq!(reply["source"], "walk");
        let bytes = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        match ext {
            "gif" => {
                let mut options = gif::DecodeOptions::new();
                options.set_color_output(gif::ColorOutput::RGBA);
                let mut decoder = options.read_info(&bytes[..]).unwrap();
                let mut delays = Vec::new();
                while let Some(frame) = decoder.read_next_frame().unwrap() {
                    delays.push(frame.delay);
                }
                assert_eq!(delays, vec![10; 10], "hundredths of a second");
            }
            "webp" => {
                let mut decoder =
                    image_webp::WebPDecoder::new(std::io::Cursor::new(&bytes)).unwrap();
                assert!(decoder.is_animated());
                assert_eq!(decoder.num_frames(), 10);
                assert_eq!(decoder.dimensions(), (48, 48));
                let mut buffer = vec![0; 48 * 48 * 4];
                for step in 0..10 {
                    let delay = decoder.read_frame(&mut buffer).unwrap();
                    assert_eq!(delay, 100);
                    // Lossless: the sheet's pixels exactly.
                    assert_eq!(buffer, animation.frames[step], "webp frame {step}");
                }
            }
            _ => {
                let mut decoder = png::Decoder::new(std::io::Cursor::new(&bytes))
                    .read_info()
                    .unwrap();
                let control = decoder.info().animation_control.unwrap();
                assert_eq!(control.num_frames, 10);
                assert_eq!(control.num_plays, 0, "loops forever");
                let mut buffer = vec![0; decoder.output_buffer_size().unwrap()];
                for step in 0..10 {
                    decoder.next_frame(&mut buffer).unwrap();
                    let fc = decoder.info().frame_control.unwrap();
                    assert_eq!((fc.delay_num, fc.delay_den), (100, 1000));
                    assert_eq!(buffer, animation.frames[step], "apng frame {step}");
                }
            }
        }
    }
    let err = apply(&mut doc, "sprites.animate", &json!({"path": temp("x.bmp")})).unwrap_err();
    assert!(err.contains(".gif"), "{err}");
    let err = apply(
        &mut doc,
        "sprites.animate",
        &json!({"path": temp("x.gif"), "source": "run", "preset": "rpg8"}),
    )
    .unwrap_err();
    assert!(err.contains("walk"), "{err}");
}

#[test]
fn a_scale_grows_every_pixel_with_hard_edges() {
    let mut doc = walker(10.0);
    let sheet = sheet_of(
        &mut doc,
        json!({"preset": "side2", "width": 32, "height": 32}),
    );
    let one = cut(&sheet, "walk", 0, 1).unwrap();
    let three = cut(&sheet, "walk", 0, 3).unwrap();
    assert_eq!((three.width, three.height), (96, 96));
    for (y, x) in [(10, 12), (20, 5), (31, 31)] {
        let small = &one.frames[0][(y * 32 + x) * 4..][..4];
        for (dy, dx) in [(0, 0), (2, 1), (1, 2)] {
            let big = &three.frames[0][((y * 3 + dy) * 96 + x * 3 + dx) * 4..][..4];
            assert_eq!(small, big);
        }
    }
    assert!(cut(&sheet, "walk", 2, 1).unwrap_err().contains("direction"));
}

#[test]
fn a_video_is_written_through_ffmpeg_when_it_is_installed() {
    if std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_err()
    {
        return;
    }
    let mut doc = walker(10.0);
    let path = temp("walk.mp4");
    let reply = apply(
        &mut doc,
        "sprites.animate",
        &json!({"path": path, "preset": "rpg8", "width": 33, "height": 33, "background": "#203040"}),
    )
    .unwrap();
    assert_eq!(reply["format"], "mp4");
    let bytes = std::fs::read(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(&bytes[4..8], b"ftyp", "an MP4 container");
}

#[test]
fn an_imported_clip_keeps_one_pivot_its_timing_and_the_direction_order() {
    // A walk made on a small walker, saved, and imported into a big one.
    let small = walker(8.0);
    let file = temp("small.vox");
    small.write_vox_copy(&file).unwrap();
    let mut big = walker(20.0);
    apply(&mut big, "clip.remove", &json!({"name": "walk"})).unwrap();
    let names = big.import_clips(&file).unwrap();
    let _ = std::fs::remove_file(&file);
    assert_eq!(names, ["walk"]);
    let png = temp("big.png");
    apply(
        &mut big,
        "sprites.export",
        &json!({"path": png, "preset": "rpg8"}),
    )
    .unwrap();
    let json_path = png.with_extension("sprites.json");
    let meta: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&json_path).unwrap()).unwrap();
    let _ = (std::fs::remove_file(&png), std::fs::remove_file(&json_path));
    let frames = meta["frames"].as_array().unwrap();
    // One pivot for every frame, the sheet's.
    let pivot = &meta["meta"]["pivot"];
    assert!(frames.iter().all(|f| f["pivot"] == *pivot));
    // The walk's frames: 10 per direction at 100 ms, one second a loop,
    // in step order within each direction.
    for direction in 0..8 {
        let walk: Vec<&serde_json::Value> = frames
            .iter()
            .filter(|f| f["source"] == "walk" && f["direction"] == direction)
            .collect();
        assert_eq!(walk.len(), 10);
        assert!(walk.iter().all(|f| f["duration"] == 100));
        let steps: Vec<u64> = walk.iter().map(|f| f["step"].as_u64().unwrap()).collect();
        assert_eq!(steps, (0..10).collect::<Vec<u64>>());
        // Directions go round from the first yaw, 45 degrees apart.
        let yaw = walk[0]["yaw"].as_f64().unwrap();
        let want = (-90.0 + 45.0 * direction as f64 + 180.0).rem_euclid(360.0) - 180.0;
        assert!(
            ((yaw - want + 180.0).rem_euclid(360.0) - 180.0).abs() < 1e-3,
            "direction {direction}: yaw {yaw}, want {want}"
        );
    }
    // The animation of a direction has those frames and durations.
    let sheet = sheet_of(&mut big, json!({"preset": "rpg8"}));
    let animation = cut(&sheet, "walk", 5, 1).unwrap();
    assert_eq!(animation.delays_ms, vec![100; 10]);
}

/// The floats of glb accessor `index`.
fn accessor(bytes: &[u8], gltf: &serde_json::Value, index: usize) -> Vec<f32> {
    let accessor = &gltf["accessors"][index];
    let view = &gltf["bufferViews"][accessor["bufferView"].as_u64().unwrap() as usize];
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let bin = &bytes[20 + json_len + 8..];
    let start = view["byteOffset"].as_u64().unwrap() as usize;
    let len = view["byteLength"].as_u64().unwrap() as usize;
    bin[start..start + len]
        .chunks(4)
        .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
        .collect()
}

/// The 0.9.0 acceptance exercise: one walk, made once, drives a glTF
/// animation for a 3D scene and a sprite sheet, with no frame adjusted by
/// hand. Both read the clip's own keys: the glb's samplers hold them, and
/// the sheet's frames on a key time are drawn in that key's pose.
#[test]
fn one_walk_drives_a_gltf_animation_and_a_sprite_sheet() {
    let mut doc = walker(12.0);
    let glb = temp("walker.glb");
    apply(
        &mut doc,
        "mesh.export",
        &json!({"path": glb, "splitObjects": true}),
    )
    .unwrap();
    let bytes = std::fs::read(&glb).unwrap();
    let _ = std::fs::remove_file(&glb);
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let gltf: serde_json::Value = serde_json::from_slice(&bytes[20..20 + json_len]).unwrap();
    let animation = &gltf["animations"][0];
    assert_eq!(animation["name"], "walk");
    let clip = doc.clips[0].clone();
    let knee = clip.tracks.iter().find(|t| t.bone == "l_knee").unwrap();
    // The knee's rotation channel: a cubic spline whose values are the keys.
    let node = gltf["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .position(|n| n["name"] == "l_knee")
        .unwrap();
    let channel = animation["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["target"]["node"] == node && c["target"]["path"] == "rotation")
        .unwrap();
    let sampler = &animation["samplers"][channel["sampler"].as_u64().unwrap() as usize];
    assert_eq!(sampler["interpolation"], "CUBICSPLINE");
    let times = accessor(&bytes, &gltf, sampler["input"].as_u64().unwrap() as usize);
    let values = accessor(&bytes, &gltf, sampler["output"].as_u64().unwrap() as usize);
    assert_eq!(times.len(), knee.keys.len());
    assert!(
        (times.last().unwrap() - 1.0).abs() < 1e-6,
        "one second a loop"
    );
    for (k, key) in knee.keys.iter().enumerate() {
        // In-tangent, value, out-tangent per key: the value is the middle.
        let value = &values[(k * 3 + 1) * 4..(k * 3 + 2) * 4];
        let want = crate::rig::gltf_rotation(key.rotation.unwrap());
        let dot: f32 = (0..4).map(|i| value[i] * want[i]).sum();
        assert!(dot.abs() > 0.9999, "key {k}: {value:?} vs {want:?}");
    }
    // The sheet draws the same clip: its frame at 0.5 s is the key there.
    let spec = crate::remote::sprites::spec(&doc, &json!({"preset": "rpg8"})).unwrap();
    let plan = crate::sprites::plan(&doc, &spec).unwrap();
    let half = plan
        .iter()
        .find(|f| f.source == "walk" && (f.time - 0.5).abs() < 1e-6)
        .unwrap();
    let pose = crate::sprites::clip_pose(&doc.skeleton, &clip, half.time);
    let key = knee
        .keys
        .iter()
        .find(|k| (k.time - 0.5).abs() < 1e-6)
        .unwrap();
    let bone = &doc.skeleton.bones[doc.skeleton.index_of("l_knee").unwrap()];
    let drawn = glam::Quat::from_array(bone.rotation)
        * glam::Quat::from_array(bone.rest)
        * glam::Quat::from_array(pose["l_knee"].rotation);
    assert!(
        drawn
            .dot(glam::Quat::from_array(key.rotation.unwrap()))
            .abs()
            > 0.9999
    );
    // And its timing is the loop's: ten 100 ms frames a direction.
    let walk: Vec<_> = plan
        .iter()
        .filter(|f| f.source == "walk" && f.direction == 0)
        .collect();
    assert_eq!(walk.iter().map(|f| f.duration_ms).sum::<u32>(), 1000);
}
