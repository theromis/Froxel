use super::*;

#[test]
fn set_voxel_undoes_and_a_region_png_crops() {
    let mut session = Session::new();
    session.replace_empty();
    apply(
        &mut session,
        "voxel.set",
        &json!({"x": 1, "y": 2, "z": 3, "palette": 4}),
    )
    .unwrap();
    let got = apply(&mut session, "voxel.get", &json!({"x": 1, "y": 2, "z": 3})).unwrap();
    assert_eq!(got["palette"], 4);
    apply(&mut session, "edit.undo", &json!({})).unwrap();
    let got = apply(&mut session, "voxel.get", &json!({"x": 1, "y": 2, "z": 3})).unwrap();
    assert_eq!(got["palette"], 0);
    let err = apply(&mut session, "ui.screenshot", &json!({})).unwrap_err();
    assert!(err.contains("--control"));

    let pixels = [
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [1, 2, 3, 4],
    ];
    let (png, w, h) = png_region(&pixels, 2, 2, Some((1, 0, 1, 2))).unwrap();
    assert_eq!((w, h), (1, 2));
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
}

#[test]
fn export_mesh_writes_a_palette_texture() {
    let mut session = Session::new();
    session.replace_empty();
    apply(
        &mut session,
        "voxel.set",
        &json!({"x": 0, "y": 0, "z": 0, "palette": 4}),
    )
    .unwrap();
    apply(
        &mut session,
        "voxel.set",
        &json!({"x": 1, "y": 0, "z": 0, "palette": 4}),
    )
    .unwrap();
    let path = std::env::temp_dir().join("froxel-mcp-export.glb");
    let got = apply(
        &mut session,
        "mesh.export",
        &json!({"path": path.display().to_string()}),
    )
    .unwrap();
    assert_eq!(got["quads"], 10);
    assert_eq!(got["merge"], false);
    assert_eq!(got["vertexColors"], false);
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(&bytes[..4], b"glTF");
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let json = &bytes[20..20 + json_len];
    assert!(json.windows(10).any(|window| window == b"TEXCOORD_0"));
    let merged = apply(
        &mut session,
        "mesh.export",
        &json!({"path": path.display().to_string(), "merge": true}),
    )
    .unwrap();
    assert_eq!(merged["quads"], 6);
    let _ = std::fs::remove_file(path);
}

#[test]
fn inspect_lists_only_slots_with_motion() {
    let mut session = Session::new();
    session.replace_empty();
    let got = apply(&mut session, "document.inspect", &json!({})).unwrap();
    assert_eq!(got["motion"], json!({}));

    session.materials[36].motion = crate::state::Motion::Sway;
    session.materials[36].motion_amount = 0.3;
    session.materials[10].motion_amount = 2.0;
    let got = apply(&mut session, "document.inspect", &json!({})).unwrap();
    assert_eq!(
        got["motion"],
        json!({
            "10": {"kind": "none", "amount": 2.0},
            "36": {"kind": "sway", "amount": 0.3},
        })
    );
}

#[test]
fn inspect_lists_only_used_palette_slots_unless_asked() {
    let mut session = Session::new();
    session.replace_empty();
    let got = apply(&mut session, "document.inspect", &json!({})).unwrap();
    assert_eq!(got["palette"], json!({}));

    apply(
        &mut session,
        "voxel.set",
        &json!({"x": 0, "y": 0, "z": 0, "palette": 7}),
    )
    .unwrap();
    session.objects[0].hidden = true;
    let got = apply(&mut session, "document.inspect", &json!({})).unwrap();
    let palette = got["palette"].as_object().unwrap();
    assert_eq!(palette.keys().collect::<Vec<_>>(), ["7"]);
    let rgba = session.palette[7];
    let hex = format!(
        "#{:02x}{:02x}{:02x}{:02x}",
        rgba[0], rgba[1], rgba[2], rgba[3]
    );
    assert_eq!(palette["7"], hex);

    let got = apply(
        &mut session,
        "document.inspect",
        &json!({"fullPalette": true}),
    )
    .unwrap();
    assert_eq!(got["palette"].as_object().unwrap().len(), 256);
    assert!(apply(&mut session, "document.inspect", &json!({"fullPalette": 1})).is_err());
}

#[test]
fn mesh_params_round_trip_through_the_export_options() {
    let options = crate::export::MeshExport {
        merge: true,
        vertex_colors: true,
        export_hidden: false,
        split_objects: true,
        object_pivots: false,
        color_atlas: false,
        ao_strength: 0.5,
        ao_radius: 3,
        ao_target: crate::export::AoTarget::Both,
        bake: None,
        game_view: None,
        bevel: None,
        face_uv: Default::default(),
    };
    let back = mesh_options(&mesh_params(&options)).unwrap();
    assert_eq!(mesh_params(&back), mesh_params(&options));
}

#[test]
fn file_writers_create_missing_folders() {
    let mut session = Session::new();
    session.replace_empty();
    apply(
        &mut session,
        "voxel.set",
        &json!({"x": 0, "y": 0, "z": 0, "palette": 4}),
    )
    .unwrap();
    let root = std::env::temp_dir().join(format!("froxel-fresh-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let vox = root.join("trees/new/oak.vox");
    let saved = apply(
        &mut session,
        "document.save",
        &json!({"path": vox.display().to_string()}),
    )
    .unwrap();
    assert_eq!(saved["voxels"], 1);
    assert!(vox.is_file());
    let png = root.join("views/flat/oak.png");
    apply(
        &mut session,
        "render.flat",
        &json!({"path": png.display().to_string(), "width": 32, "height": 32}),
    )
    .unwrap();
    assert!(png.is_file());
    let glb = root.join("meshes/oak.glb");
    apply(
        &mut session,
        "mesh.export",
        &json!({"path": glb.display().to_string()}),
    )
    .unwrap();
    assert!(glb.is_file());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_panic_in_a_method_is_an_error_and_the_document_is_put_back() {
    let mut session = Session::new();
    session.replace_empty();
    apply(
        &mut session,
        "voxel.set",
        &json!({"x": 1, "y": 1, "z": 1, "palette": 4}),
    )
    .unwrap();
    let before = session.objects.clone();
    let err = apply(&mut session, "test.panic_after_edit", &json!({})).unwrap_err();
    assert!(err.contains("internal error"), "{err}");
    assert!(session.objects == before);
    // The session still works, and undo still reaches the first edit.
    apply(&mut session, "edit.undo", &json!({})).unwrap();
    let got = apply(&mut session, "voxel.get", &json!({"x": 1, "y": 1, "z": 1})).unwrap();
    assert_eq!(got["palette"], 0);
}

/// A script's options may hold null. A panic would end the editor in a
/// browser, which cannot catch it.
#[test]
fn bark_takes_null_for_an_axis_or_points_left_out() {
    let mut session = Session::new();
    session.replace_empty();
    let mut args = json!({"x0": 0, "y0": 0, "z0": 0, "x1": 15, "y1": 7, "z1": 7, "palette": 2});
    apply(&mut session, "voxel.fill", &args).unwrap();
    args.as_object_mut().unwrap().remove("palette");
    args["palettes"] = json!([3, 4]);
    args["axis"] = json!(null);
    let err = apply(&mut session, "voxel.bark", &args).unwrap_err();
    assert!(err.contains("axis or points is required"), "{err}");
    args["points"] = json!([[0, 4, 4], [15, 4, 4]]);
    let reply = apply(&mut session, "voxel.bark", &args).unwrap();
    assert!(reply["plates"].as_i64().unwrap() > 0, "{reply}");
}

/// A script may give any number. A walk over a billion cells or a time no
/// clock has would end the editor in a browser.
#[test]
fn numbers_too_large_to_walk_or_wait_do_no_harm() {
    let mut session = Session::new();
    session.replace_empty();
    let block = json!({"x0": 0, "y0": 0, "z0": 0, "x1": 7, "y1": 7, "z1": 7, "palette": 2});
    apply(&mut session, "voxel.fill", &block).unwrap();
    let far = json!({"palette": 7, "points": [[1e9, 4, 8], [4, 4, 8]]});
    let err = apply(&mut session, "voxel.surface_stroke", &far).unwrap_err();
    assert!(err.contains("points has 1000000000"), "{err}");
    let stack = |z: i64| {
        json!({"modifiers": [
            {"type": "noise", "amplitude": 1, "scale": 4, "seed": u32::MAX},
            {"type": "array", "count": 2, "offset": [8, 0, z]},
        ]})
    };
    let err = apply(&mut session, "modifiers.set", &stack(i64::MIN)).unwrap_err();
    assert!(err.contains("offset has -9223372036854775808"), "{err}");
    apply(&mut session, "modifiers.set", &stack(0)).unwrap();
    apply(&mut session, "modifiers.set", &json!({"modifiers": []})).unwrap();
    let mesh = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mesh/parts.glb");
    let err = apply(
        &mut session,
        "mesh.import",
        &json!({"path": mesh, "voxelSize": 1e-9}),
    )
    .unwrap_err();
    assert!(err.contains("at most 256 per axis"), "{err}");
    let tiles = std::env::temp_dir().join("froxel-hole-size.glb");
    let err = apply(
        &mut session,
        "mesh.export_tileset",
        &json!({"path": tiles, "tileSize": [8, 8, 8], "collision": {"holeSize": 0}}),
    )
    .unwrap_err();
    assert!(err.contains("holeSize must be"), "{err}");
    let far = json!({"palette": 7, "points": [[9e5, 4, 8], [4, 4, 8]]});
    let err = apply(&mut session, "voxel.surface_stroke", &far).unwrap_err();
    assert!(err.contains("points must be"), "{err}");
    // The sides of this box wrap to a small one.
    let mut far = block.clone();
    far["x0"] = json!(i32::MIN);
    for space in ["local", "world"] {
        far["space"] = json!(space);
        let err = apply(&mut session, "voxel.fill", &far).unwrap_err();
        assert!(err.contains("x0 has -2147483648"), "{err}");
    }
    let lens = json!({"path": "lens.png", "aperture": 1e38});
    let err = apply(&mut session, "render", &lens).unwrap_err();
    assert!(err.contains("aperture must be"), "{err}");
    let far = json!({"kind": "flutes", "count": 10, "from": 2, "to": 7, "center": [9e5, 0]});
    let err = apply(&mut session, "voxel.radial_relief", &far).unwrap_err();
    assert!(err.contains("center must be"), "{err}");
    session.objects[0].script.source = "let a = 1;".into();
    for seconds in [1e18, 1e300] {
        let wait = json!({"timeoutSeconds": seconds});
        let got = format!("{:?}", apply(&mut session, "script.regenerate", &wait));
        assert!(!got.contains("internal error"), "{got}");
    }
}

#[test]
fn renamed_options_take_the_new_and_the_old_name_but_not_both() {
    let mut session = Session::new();
    session.replace_empty();
    let new = apply(&mut session, "object.add", &json!({"makeActive": false})).unwrap();
    assert_ne!(session.selected, new["index"].as_u64().unwrap() as usize);
    let old = apply(&mut session, "object.add", &json!({"make_active": false})).unwrap();
    assert_ne!(session.selected, old["index"].as_u64().unwrap() as usize);
    let err = apply(
        &mut session,
        "object.add",
        &json!({"makeActive": true, "make_active": false}),
    )
    .unwrap_err();
    assert!(err.contains("not both"), "{err}");
    apply(
        &mut session,
        "palette.set",
        &json!({"index": 4, "r": 1, "g": 2, "b": 3, "motion": "sway", "motionAmount": 2.5}),
    )
    .unwrap();
    assert_eq!(session.materials[4].motion_amount, 2.5);
}
