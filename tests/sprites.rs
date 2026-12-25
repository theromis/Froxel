use super::*;
use crate::rig::ClipKey;
use crate::state::Cells;

/// A 4 x 4 x 6 body at the origin and an arm sticking out along +X, bound
/// to a bone at the shoulder; the clip `wave` lifts the arm a quarter turn
/// about X over one second.
fn figure() -> Session {
    let mut doc = Session::new();
    let mut body = std::collections::HashMap::new();
    for x in 0..4 {
        for y in 0..4 {
            for z in 0..6 {
                body.insert((x, y, z), 1);
            }
        }
    }
    doc.objects[0].cells = Cells::from(body);
    let arm = doc.add_object(Some("Arm"), [0, 0, 0], None, false).unwrap();
    doc.objects[arm].cells = Cells::from(
        (4..8)
            .map(|x| ((x, 1, 4), 2u8))
            .collect::<std::collections::HashMap<_, _>>(),
    );
    doc.add_bone("root", None, [2.0, 2.0, 0.0], None).unwrap();
    doc.add_bone("arm", Some("root"), [4.0, 1.5, 4.5], None)
        .unwrap();
    doc.bind_object(arm, Some("arm")).unwrap();
    doc.add_clip("wave").unwrap();
    let bind = Quat::from_array(doc.skeleton.bones[1].rotation);
    let lifted = bind * Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2);
    let key = |time: f32, rotation: Quat| ClipKey {
        time,
        rotation: Some(rotation.to_array()),
        translation: None,
        scale: [1.0; 3],
    };
    doc.set_clip_keys("wave", "arm", vec![key(0.0, bind), key(1.0, lifted)])
        .unwrap();
    doc
}

fn alpha_box(sheet: &Sheet, frame: &Frame) -> Option<[u32; 4]> {
    let mut b = [u32::MAX, u32::MAX, 0, 0];
    for y in 0..sheet.cell[1] {
        for x in 0..sheet.cell[0] {
            let i = (((frame.y + y) * sheet.width + frame.x + x) * 4 + 3) as usize;
            if sheet.rgba[i] > 0 {
                b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
            }
        }
    }
    (b[0] != u32::MAX).then_some(b)
}

fn spec(rows: Vec<Row>) -> Spec {
    Spec {
        directions: 4,
        cell: [64, 64],
        padding: 2,
        rows,
        ..Spec::default()
    }
}

#[test]
fn a_clip_samples_its_keys_into_the_preview_pose() {
    let doc = figure();
    let clip = &doc.clips[0];
    assert_eq!(clip_length(clip), 1.0);
    let start = clip_pose(&doc.skeleton, clip, 0.0);
    let turn = |pose: &Pose| Quat::from_array(pose["arm"].rotation);
    assert!(turn(&start).angle_between(Quat::IDENTITY) < 1.0e-4);
    let half = clip_pose(&doc.skeleton, clip, 0.5);
    let angle = turn(&half).angle_between(Quat::IDENTITY);
    assert!(
        (angle - std::f32::consts::FRAC_PI_4).abs() < 1.0e-3,
        "{angle}"
    );
    // Held past the last key.
    let after = clip_pose(&doc.skeleton, clip, 3.0);
    let end = clip_pose(&doc.skeleton, clip, 1.0);
    assert!(turn(&after).angle_between(turn(&end)) < 1.0e-5);
}

#[test]
fn the_plan_lists_rows_of_poses_and_clip_frames() {
    let doc = figure();
    let looped = Row::Clip {
        name: "wave".into(),
        fps: 4.0,
        looped: true,
    };
    let frames = plan(&doc, &spec(vec![Row::Rest, looped])).unwrap();
    // 1 rest row and 4 clip frames (0, 0.25, 0.5, 0.75), 4 directions each.
    assert_eq!(frames.len(), 20);
    assert_eq!(frames[4].source, "wave");
    assert_eq!(
        (frames[19].step, frames[19].time, frames[19].duration_ms),
        (3, 0.75, 250)
    );
    assert_eq!(
        frames[..4].iter().map(|f| f.yaw).collect::<Vec<_>>(),
        [-90.0, 0.0, 90.0, -180.0]
    );
    let once = Row::Clip {
        name: "wave".into(),
        fps: 4.0,
        looped: false,
    };
    assert_eq!(plan(&doc, &spec(vec![once])).unwrap().len(), 20);
    for (bad, words) in [
        (
            Spec {
                directions: 0,
                ..spec(vec![Row::Rest])
            },
            "directions",
        ),
        (
            spec(vec![Row::Clip {
                name: "run".into(),
                fps: 8.0,
                looped: true,
            }]),
            "unknown clip",
        ),
        (spec(vec![]), "row"),
        (
            Spec {
                cell: [1024, 1024],
                directions: 16,
                ..spec(vec![Row::Rest])
            },
            "8192",
        ),
        (
            Spec {
                padding: 40,
                ..spec(vec![Row::Rest])
            },
            "padding",
        ),
        (
            Spec {
                pitch: 95.0,
                ..spec(vec![Row::Rest])
            },
            "pitch",
        ),
    ] {
        let error = plan(&doc, &bad).unwrap_err();
        assert!(error.contains(words), "{error}");
    }
}

#[test]
fn every_frame_shares_one_scale_and_pivot() {
    let mut doc = figure();
    let sheet = build(
        &mut doc,
        &spec(vec![
            Row::Rest,
            Row::Clip {
                name: "wave".into(),
                fps: 2.0,
                looped: false,
            },
        ]),
        &mut (),
    )
    .unwrap();
    assert_eq!((sheet.width, sheet.height), (256, 256));
    assert_eq!(sheet.frames.len(), 16);
    // In each direction the lowest drawn row stays put across the rows: the
    // sprite does not jump or breathe between frames.
    for frame in &sheet.frames {
        let b = alpha_box(&sheet, frame).expect("a drawn frame");
        let first = alpha_box(&sheet, &sheet.frames[frame.direction as usize]).unwrap();
        assert_eq!(
            b[3], first[3],
            "{} {} d{}",
            frame.source, frame.step, frame.direction
        );
        // Inside the padding.
        assert!(b[0] >= 2 && b[1] >= 2 && b[2] < 62 && b[3] < 62, "{b:?}");
    }
    let bottom = alpha_box(&sheet, &sheet.frames[0]).unwrap()[3];
    // The pivot is on the footprint's middle, so it is above the bottom row.
    assert!(sheet.pivot[1] < bottom as f32);
    // Face-on (yaw −90, +X to the right) the pivot is the middle of the
    // footprint with the arm, x = 4, so the body's left edge (x = 0) is
    // four voxels to its left.
    let face = &sheet.frames[0];
    let b = alpha_box(&sheet, face).unwrap();
    let left = sheet.pivot[0] - 4.0 * sheet.pixels_per_voxel;
    assert!((b[0] as f32 - left).abs() <= 1.5, "{} vs {left}", b[0]);
    // The arm moves between the clip's frames; the body does not.
    let first = alpha_box(&sheet, &sheet.frames[4]).unwrap();
    let last = alpha_box(&sheet, &sheet.frames[12]).unwrap();
    assert_ne!(first, last);
    assert_eq!(first[3], last[3]);
    // The pose is put back.
    assert!(doc.pose.is_empty());
}

#[test]
fn backgrounds_are_transparent_or_the_colour_asked() {
    let mut doc = figure();
    let clear = build(&mut doc, &spec(vec![Row::Rest]), &mut ()).unwrap();
    assert_eq!(&clear.rgba[..4], &[0, 0, 0, 0]);
    let solid = build(
        &mut doc,
        &Spec {
            background: [10, 20, 30, 255],
            ..spec(vec![Row::Rest])
        },
        &mut (),
    )
    .unwrap();
    assert_eq!(&solid.rgba[..4], &[10, 20, 30, 255]);
}

#[test]
fn a_fixed_scale_is_kept_or_refused_when_it_does_not_fit() {
    let mut doc = figure();
    let sheet = build(
        &mut doc,
        &Spec {
            pixels_per_voxel: Some(3.0),
            ..spec(vec![Row::Rest])
        },
        &mut (),
    )
    .unwrap();
    assert_eq!(sheet.pixels_per_voxel, 3.0);
    let error = build(
        &mut doc,
        &Spec {
            pixels_per_voxel: Some(40.0),
            ..spec(vec![Row::Rest])
        },
        &mut (),
    )
    .err()
    .unwrap();
    assert!(error.contains("pixels per voxel"), "{error}");
}

struct CancelAfter(usize, usize);

impl Watch for CancelAfter {
    fn progress(&mut self, _: usize, _: usize) {
        self.1 += 1;
    }
    fn cancelled(&self) -> bool {
        self.1 >= self.0
    }
}

/// At a whole scale without antialiasing the model is as many pixels wide as
/// its cells ask, also where its edges lie on the centres of pixels, as they
/// do with an odd side.
#[test]
fn a_whole_scale_draws_the_model_no_wider_than_its_cells() {
    let mut doc = Session::new();
    let block = (0..7 * 4 * 5).map(|i| ((i % 7, i / 7 % 4, i / 28), 1u8));
    doc.objects[0].cells = Cells::from(block.collect::<std::collections::HashMap<_, _>>());
    for scale in 1..=3 {
        let level = Spec {
            pitch: 0.0,
            antialias: false,
            pixels_per_voxel: Some(scale as f32),
            ..spec(vec![Row::Rest])
        };
        let sheet = build(&mut doc, &level, &mut ()).unwrap();
        let size = |frame| {
            let [left, top, right, bottom] = alpha_box(&sheet, frame).unwrap();
            [right + 1 - left, bottom + 1 - top]
        };
        let sizes: Vec<_> = sheet.frames.iter().map(size).collect();
        // Face-on, one side, the back, and the other side.
        let (wide, deep) = ([7 * scale, 5 * scale], [4 * scale, 5 * scale]);
        assert_eq!(sizes, [wide, deep, wide, deep], "at {scale}");
    }
}

#[test]
fn cancelling_makes_nothing_and_restores_the_pose() {
    let mut doc = figure();
    let mut pose = Pose::new();
    pose.insert(
        "arm".into(),
        BonePose::rotation(Quat::from_rotation_y(-0.8).to_array()),
    );
    doc.set_pose(pose.clone()).unwrap();
    let rows = vec![Row::Current, Row::Rest];
    for after in [0, 3, 10] {
        let result = build(&mut doc, &spec(rows.clone()), &mut CancelAfter(after, 0));
        assert_eq!(result.err().as_deref(), Some(CANCELLED));
        assert_eq!(doc.pose, pose);
    }
    // The current pose is drawn as it is: its first frame differs from rest.
    let sheet = build(&mut doc, &spec(rows), &mut ()).unwrap();
    let posed = alpha_box(&sheet, &sheet.frames[0]).unwrap();
    let rest = alpha_box(&sheet, &sheet.frames[4]).unwrap();
    assert_ne!(posed, rest);
}

#[test]
fn the_sheet_and_its_metadata_are_written_together() {
    let mut doc = figure();
    let sheet = build(
        &mut doc,
        &spec(vec![
            Row::Rest,
            Row::Clip {
                name: "wave".into(),
                fps: 4.0,
                looped: true,
            },
        ]),
        &mut (),
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let png_path = dir.path().join("hero.png");
    let json_path = sheet
        .write(&png_path, MetadataFormat::Json)
        .unwrap()
        .unwrap();
    let decoder = png::Decoder::new(std::io::BufReader::new(
        std::fs::File::open(&png_path).unwrap(),
    ));
    let reader = decoder.read_info().unwrap();
    let info = reader.info();
    assert_eq!((info.width, info.height), (256, 320));
    assert_eq!(info.color_type, png::ColorType::Rgba);
    let meta: Value = serde_json::from_str(&std::fs::read_to_string(&json_path).unwrap()).unwrap();
    assert_eq!(meta["meta"]["image"], "hero.png");
    assert_eq!(meta["frames"].as_array().unwrap().len(), 20);
    assert_eq!(
        meta["frames"][5]["frame"],
        json!({"x": 64, "y": 64, "w": 64, "h": 64})
    );
    assert_eq!(meta["frames"][5]["duration"], 250);
    // A tag per row source and direction; the clip's tag runs down a column.
    let tags = meta["meta"]["frameTags"].as_array().unwrap();
    assert_eq!(tags.len(), 8);
    assert_eq!(tags[5]["name"], "wave d1");
    assert_eq!(tags[5]["frames"], json!([5, 9, 13, 17]));
    // A folder that does not exist: an error, and nothing written.
    let missing = dir.path().join("nope/hero.png");
    assert!(sheet.write(&missing, MetadataFormat::Json).is_err());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn metadata_modes_keep_recipes_and_failed_exports_intact() {
    let sheet = build(&mut figure(), &spec(vec![Row::Rest]), &mut ()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let png = dir.path().join("hero.froxel.png");
    let recipe = png.with_extension("json");
    std::fs::write(&recipe, b"recipe").unwrap();
    let json = sheet.write(&png, MetadataFormat::Json).unwrap().unwrap();
    assert_eq!(json, png.with_extension("sprites.json"));
    assert_eq!(std::fs::read(&recipe).unwrap(), b"recipe");
    let text = std::fs::read_to_string(&json).unwrap();
    assert!(serde_json::from_str::<serde_json::Value>(&text).unwrap()["frames"].is_array());
    std::fs::remove_file(&json).unwrap();
    std::fs::create_dir(&json).unwrap();
    std::fs::write(&png, b"previous").unwrap();
    assert!(sheet.write(&png, MetadataFormat::Json).is_err());
    assert_eq!(std::fs::read(&png).unwrap(), b"previous");
    assert!(sheet.write(&png, MetadataFormat::Off).unwrap().is_none());
    assert!(json.is_dir());
}

#[test]
fn failed_png_publish_rolls_back_new_and_existing_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("hero.sprites.json");
    for old in [false, true] {
        if old {
            std::fs::write(&path, b"old").unwrap();
        }
        let staged = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
        std::fs::write(staged.path(), b"new").unwrap();
        let result = publish_pair(&path, staged, || {
            assert_eq!(std::fs::read(&path).unwrap(), b"new");
            Err("simulated failed rename".into())
        });
        assert!(result.is_err());
        if old {
            assert_eq!(std::fs::read(&path).unwrap(), b"old");
        } else {
            assert!(!path.exists());
        }
        assert_eq!(
            std::fs::read_dir(dir.path()).unwrap().count(),
            usize::from(old)
        );
    }
}

#[test]
fn a_preset_sets_the_camera_frame_and_rows_and_arguments_beside_it_win() {
    let doc = figure();
    let spec = crate::remote::sprites::spec(&doc, &serde_json::json!({"preset": "side2"})).unwrap();
    assert_eq!(spec.directions, 2);
    assert_eq!((spec.first_yaw, spec.pitch), (0.0, 0.0));
    assert_eq!(spec.cell, [64, 64]);
    assert_eq!(
        spec.rows,
        vec![
            Row::Rest,
            Row::Clip {
                name: "wave".into(),
                fps: 12.0,
                looped: true
            }
        ]
    );
    let spec = crate::remote::sprites::spec(
        &doc,
        &serde_json::json!({"preset": "isometric8", "width": 96, "directions": 4}),
    )
    .unwrap();
    assert_eq!(spec.cell, [96, 64]);
    assert_eq!(spec.directions, 4);
    assert!((spec.pitch - 26.565).abs() < 1e-3 && spec.first_yaw == -45.0);
    let err =
        crate::remote::sprites::spec(&doc, &serde_json::json!({"preset": "mmo"})).unwrap_err();
    assert!(err.contains("rpg8"), "{err}");
    // Without clips a preset draws the current pose.
    let plain = Session::new();
    let spec =
        crate::remote::sprites::spec(&plain, &serde_json::json!({"preset": "rpg8"})).unwrap();
    assert_eq!(spec.rows, vec![Row::Current]);
}
