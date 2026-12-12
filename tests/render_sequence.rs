use std::path::PathBuf;

use serde_json::{json, Value};

use super::*;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("froxel-render-sequence-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

/// A small stepped model in three colours.
fn model() -> Session {
    let mut session = Session::new();
    session.replace_empty();
    let mut cells = Vec::new();
    for x in 0..4 {
        for y in 0..3 {
            for z in 0..(4 - x) {
                cells.push((x, y, z, 1 + (x + z) % 3));
            }
        }
    }
    session.write_cells(&cells).unwrap();
    session
}

fn render(session: &mut Session, args: Value) -> Result<Value, String> {
    crate::remote::apply(session, "render", &args)
}

fn small(path: &std::path::Path) -> Value {
    json!({"path": path.to_string_lossy(), "width": 12, "height": 10, "samples": 2, "bounces": 1, "denoise": false})
}

fn with(mut base: Value, extra: Value) -> Value {
    for (key, value) in extra.as_object().unwrap() {
        base[key] = value.clone();
    }
    base
}

fn bytes(path: &std::path::Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

#[test]
fn frame_numbers_fill_the_pattern() {
    assert_eq!(
        frame_path("out/%04d.png", 7).as_deref(),
        Some("out/0007.png")
    );
    assert_eq!(frame_path("f%d.png", 12).as_deref(), Some("f12.png"));
    assert_eq!(frame_path("f%3d.png", 5).as_deref(), Some("f  5.png"));
    assert_eq!(
        frame_path("100%%-%02d.png", 3).as_deref(),
        Some("100%-03.png")
    );
    assert_eq!(frame_path("plain.png", 3), None);
    assert_eq!(frame_path("odd%s.png", 3), None);
}

#[test]
fn a_turntable_matches_single_calls_byte_for_byte() {
    let mut session = model();
    let pattern = temp("turn/%02d.png");
    let reply = render(
        &mut session,
        with(
            small(&pattern),
            json!({"pitch": 20, "turntable": {"from": -90, "to": 270, "count": 4}}),
        ),
    )
    .unwrap();
    assert_eq!(reply["frames"], 4, "{reply}");
    assert_eq!(reply["files"][1]["yaw"], 0.0, "{reply}");
    assert_eq!(reply["files"][3]["pitch"], 20.0, "{reply}");
    for (k, yaw) in [-90.0, 0.0, 90.0, 180.0].into_iter().enumerate() {
        let single = temp(&format!("turn-single-{k}.png"));
        let alone = render(
            &mut session,
            with(small(&single), json!({"yaw": yaw, "pitch": 20})),
        )
        .unwrap();
        assert_eq!(reply["files"][k]["distance"], alone["distance"]);
        let frame = PathBuf::from(frame_path(&pattern.to_string_lossy(), k).unwrap());
        assert_eq!(bytes(&frame), bytes(&single), "frame {k}");
    }
}

#[test]
fn frames_override_the_camera_and_keep_the_document() {
    let mut session = model();
    let yaw = session.yaw;
    let epoch = session.mesh_epoch;
    let pattern = temp("frames/%d.png");
    let own = temp("frames/own.png");
    let reply = render(
        &mut session,
        with(
            small(&pattern),
            json!({"view": "front", "frames": [
                {},
                {"pitch": 40, "zoom": 2},
                {"view": "top", "path": own.to_string_lossy()},
                {"target": {"min": [0, 0, 0], "max": [1, 1, 1]}, "margin": 0.2}
            ]}),
        ),
    )
    .unwrap();
    assert_eq!(reply["frames"], 4);
    assert_eq!(reply["files"][2]["path"], own.to_string_lossy().as_ref());
    assert_eq!(reply["files"][1]["yaw"], -90.0);
    assert_eq!(reply["files"][1]["pitch"], 40.0);
    let singles = [
        json!({"view": "front"}),
        json!({"yaw": -90, "pitch": 40, "zoom": 2}),
        json!({"view": "top"}),
        json!({"view": "front", "target": {"min": [0, 0, 0], "max": [1, 1, 1]}, "margin": 0.2}),
    ];
    for (k, extra) in singles.into_iter().enumerate() {
        let single = temp(&format!("frames-single-{k}.png"));
        render(&mut session, with(small(&single), extra)).unwrap();
        let frame = reply["files"][k]["path"].as_str().unwrap();
        assert_eq!(
            bytes(std::path::Path::new(frame)),
            bytes(&single),
            "frame {k}"
        );
    }
    assert!((session.yaw - yaw).abs() < 1e-6);
    assert_eq!(session.mesh_epoch, epoch);
}

#[test]
fn cells_build_the_model_up_with_a_steady_frame() {
    let mut session = model();
    let total = session.voxel_count();
    let pattern = temp("build/%03d.png");
    let reply = render(
        &mut session,
        with(
            small(&pattern),
            json!({"frames": [{"cells": 0}, {"cells": 5}, {"cells": 5, "yaw": 10}, {}]}),
        ),
    )
    .unwrap();
    assert_eq!(reply["frames"], 4);
    // The camera fits the whole model at every cell count.
    let whole = render(&mut session, small(&temp("build-whole.png"))).unwrap();
    assert_eq!(reply["framed"], whole["framed"]);
    assert_eq!(reply["files"][0]["distance"], whole["distance"]);
    assert_eq!(reply["files"][1]["distance"], whole["distance"]);
    assert_eq!(session.voxel_count(), total);
    // A frame's cells is the same as one still with a top-level cells.
    let single = temp("build-five.png");
    render(&mut session, with(small(&single), json!({"cells": 5}))).unwrap();
    let five = PathBuf::from(frame_path(&pattern.to_string_lossy(), 1).unwrap());
    assert_eq!(bytes(&five), bytes(&single));
    let last = PathBuf::from(frame_path(&pattern.to_string_lossy(), 3).unwrap());
    let all = temp("build-whole.png");
    assert_eq!(bytes(&last), bytes(&all));
    assert_ne!(bytes(&five), bytes(&last));
    // Bottom up: the first cells are the lowest layer.
    let order = build_order(&session);
    assert!(order[..12].iter().all(|(_, cell)| cell.2 == 0));
    assert_eq!(order.len(), total);
}

#[test]
fn a_frame_may_trace_another_file() {
    let mut other = Session::new();
    other.replace_empty();
    other
        .write_cells(&[(0, 0, 0, 7), (1, 0, 0, 7), (0, 0, 1, 8)])
        .unwrap();
    let file = temp("other.vox");
    other.write_vox(&file).unwrap();

    let mut session = model();
    let count = session.voxel_count();
    let pattern = temp("input/%d.png");
    let reply = render(
        &mut session,
        with(
            small(&pattern),
            json!({"frames": [
                {"input": file.to_string_lossy()},
                {},
                {"input": file.to_string_lossy(), "yaw": 60, "cells": 2}
            ]}),
        ),
    )
    .unwrap();
    assert_eq!(reply["frames"], 3);
    assert_eq!(session.voxel_count(), count);

    let mut opened = Session::new();
    opened.open_vox(&file).unwrap();
    let single = temp("input-single.png");
    render(&mut opened, small(&single)).unwrap();
    let first = PathBuf::from(frame_path(&pattern.to_string_lossy(), 0).unwrap());
    assert_eq!(bytes(&first), bytes(&single));
    let single = temp("input-doc.png");
    render(&mut session, small(&single)).unwrap();
    let second = PathBuf::from(frame_path(&pattern.to_string_lossy(), 1).unwrap());
    assert_eq!(bytes(&second), bytes(&single));
    let single = temp("input-cells.png");
    render(
        &mut opened,
        with(small(&single), json!({"yaw": 60, "cells": 2})),
    )
    .unwrap();
    let third = PathBuf::from(frame_path(&pattern.to_string_lossy(), 2).unwrap());
    assert_eq!(bytes(&third), bytes(&single));
}

#[test]
fn every_frame_takes_the_first_frames_size() {
    let mut session = model();
    let pattern = temp("size/%d.png");
    let reply = render(
        &mut session,
        json!({"path": pattern.to_string_lossy(), "width": 20, "samples": 1, "denoise": false,
               "frames": [{"yaw": 0}, {"yaw": 90, "pitch": 80}]}),
    )
    .unwrap();
    let width = reply["width"].as_u64().unwrap() as u32;
    let height = reply["height"].as_u64().unwrap() as u32;
    for k in 0..2 {
        let file = frame_path(&pattern.to_string_lossy(), k).unwrap();
        let png = bytes(std::path::Path::new(&file));
        // The IHDR chunk: width and height, big-endian, after the signature.
        let side = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
        assert_eq!((side(16), side(20)), (width, height), "frame {k}");
    }
}

#[test]
fn sequences_refuse_what_does_not_fit() {
    let mut session = model();
    let pattern = temp("bad/%d.png");
    let plain = temp("bad/plain.png");
    let cases = [
        (
            with(
                small(&pattern),
                json!({"frames": [{}], "turntable": {"from": 0, "to": 1, "count": 1}}),
            ),
            "not both",
        ),
        (
            with(
                small(&pattern),
                json!({"frames": [{}], "views": [{"view": "top", "path": "t.png"}]}),
            ),
            "views",
        ),
        (with(small(&plain), json!({"frames": [{}]})), "frame number"),
        (
            with(small(&pattern), json!({"frames": [{"samples": 3}]})),
            "no field `samples`",
        ),
        (with(small(&pattern), json!({"frames": []})), "empty"),
        (
            with(
                small(&pattern),
                json!({"turntable": {"from": 0, "to": 90, "count": 0}}),
            ),
            "count",
        ),
        (
            with(
                small(&pattern),
                json!({"frames": [{}], "albedoPath": plain.to_string_lossy()}),
            ),
            "albedoPath",
        ),
        (
            with(
                small(&pattern),
                json!({"frames": [{}, {"input": temp("missing.vox").to_string_lossy()}]}),
            ),
            "frame 1",
        ),
    ];
    for (args, expected) in cases {
        let err = render(&mut session, args.clone()).unwrap_err();
        assert!(err.contains(expected), "{args}: {err}");
    }
}

#[test]
fn guides_follow_the_frame_numbers() {
    let mut session = model();
    let pattern = temp("guides/%d.png");
    let albedo = temp("guides/albedo-%d.png");
    render(
        &mut session,
        with(
            small(&pattern),
            json!({"albedoPath": albedo.to_string_lossy(), "turntable": {"from": 0, "to": 90, "count": 2}}),
        ),
    )
    .unwrap();
    for k in 0..2 {
        let file = frame_path(&albedo.to_string_lossy(), k).unwrap();
        assert!(std::path::Path::new(&file).exists(), "{file}");
    }
}

/// The GPU device and scene are opened once and reused; every frame is
/// still the one a fresh device draws. Skipped where there is no adapter.
#[test]
fn a_gpu_sequence_matches_fresh_devices() {
    if crate::trace_gpu::Headless::new([16, 16]).is_err() {
        eprintln!("no GPU adapter; skipped");
        return;
    }
    let mut session = model();
    let gpu = |path: &std::path::Path| -> Value {
        json!({"path": path.to_string_lossy(), "width": 16, "height": 12, "samples": 8, "gpu": true})
    };
    let pattern = temp("gpu/%d.png");
    render(
        &mut session,
        with(
            gpu(&pattern),
            json!({"frames": [{"yaw": 0}, {"yaw": 0}, {"yaw": 45, "cells": 6}, {"yaw": 90}]}),
        ),
    )
    .unwrap();
    let singles = [
        json!({"yaw": 0}),
        json!({"yaw": 0}),
        json!({"yaw": 45, "cells": 6}),
        json!({"yaw": 90}),
    ];
    for (k, extra) in singles.into_iter().enumerate() {
        let single = temp(&format!("gpu-single-{k}.png"));
        render(&mut session, with(gpu(&single), extra)).unwrap();
        let frame = PathBuf::from(frame_path(&pattern.to_string_lossy(), k).unwrap());
        assert_eq!(bytes(&frame), bytes(&single), "frame {k}");
    }
}

#[test]
fn a_frame_may_set_its_own_background() {
    let mut session = model();
    let pattern = temp("back/%02d.png");
    render(
        &mut session,
        with(
            small(&pattern),
            json!({"background": "#00ff00", "frames": [{"background": [255, 0, 0]}, {"yaw": 0}]}),
        ),
    )
    .unwrap();
    let corner = |k: usize| {
        let path = temp(&format!("back/{k:02}.png"));
        let decoder =
            png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()));
        let mut reader = decoder.read_info().unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut buf).unwrap();
        [buf[0], buf[1], buf[2]]
    };
    assert_eq!(corner(0), [255, 0, 0]);
    assert_eq!(corner(1), [0, 255, 0]);
    assert!(
        session.render_background.is_none(),
        "the document keeps its sky"
    );
}

/// Three frames of one camera, with `extra`, on the CPU or the GPU.
fn still_frames(session: &mut Session, name: &str, extra: Value) -> Vec<Vec<u8>> {
    let pattern = temp(&format!("{name}/%d.png"));
    let args = with(
        with(
            small(&pattern),
            json!({"samples": 4, "bounces": 2, "yaw": 40}),
        ),
        with(extra, json!({"frames": [{}, {}, {}]})),
    );
    render(session, args).unwrap();
    (0..3)
        .map(|k| bytes(&temp(&format!("{name}/{k}.png"))))
        .collect()
}

fn fixed_and_animated_seeds(gpu: bool) {
    let mut session = model();
    let tag = if gpu { "gpu" } else { "cpu" };
    let fixed = still_frames(
        &mut session,
        &format!("seed-fixed-{tag}"),
        json!({"gpu": gpu}),
    );
    assert!(
        fixed.iter().all(|frame| frame == &fixed[0]),
        "{tag}: a fixed seed boils"
    );
    // A separate call writes the same frame byte for byte.
    let single = temp(&format!("seed-single-{tag}.png"));
    let args = with(
        small(&single),
        json!({"samples": 4, "bounces": 2, "yaw": 40, "gpu": gpu}),
    );
    render(&mut session, args).unwrap();
    assert_eq!(bytes(&single), fixed[0], "{tag}: another call differs");

    let animated = still_frames(
        &mut session,
        &format!("seed-animated-{tag}"),
        json!({"gpu": gpu, "animatedSeed": true, "frameNumber": 10}),
    );
    assert_ne!(animated[0], animated[1], "{tag}: an animated seed repeats");
    assert_ne!(animated[1], animated[2], "{tag}: an animated seed repeats");
    // Frame k of the sequence is frameNumber 10 + k of a single call.
    let args = with(
        small(&single),
        json!({"samples": 4, "bounces": 2, "yaw": 40, "gpu": gpu, "animatedSeed": true, "frameNumber": 12}),
    );
    render(&mut session, args).unwrap();
    assert_eq!(
        bytes(&single),
        animated[2],
        "{tag}: frameNumber does not match the sequence"
    );
}

#[test]
fn a_fixed_seed_repeats_its_noise_and_an_animated_one_does_not() {
    fixed_and_animated_seeds(false);
}

#[test]
fn a_fixed_seed_repeats_its_noise_on_the_gpu() {
    if crate::trace_gpu::Headless::new([16, 16]).is_err() {
        eprintln!("skipped: no GPU adapter");
        return;
    }
    fixed_and_animated_seeds(true);
}

#[test]
fn frame_numbers_are_checked() {
    let mut session = model();
    let path = temp("frame-number.png");
    let err = render(&mut session, with(small(&path), json!({"frameNumber": -1}))).unwrap_err();
    assert!(err.contains("frameNumber"), "{err}");
}
