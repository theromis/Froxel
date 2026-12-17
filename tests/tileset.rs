//! MCP `export_tileset` (`remote/tileset.rs`).

use serde_json::{json, Value};

use crate::remote::apply;
use crate::state::Session;

/// A 4x4x1 floor, a 1x4x3 wall, and a hidden 2x2x2 crate, apart in the world.
fn kit() -> Session {
    let mut doc = Session::new();
    apply(&mut doc, "document.new", &json!({})).unwrap();
    let fill = |doc: &mut Session, b: [i32; 6], slot: u8| {
        apply(
            doc,
            "voxel.fill",
            &json!({"x0": b[0], "y0": b[1], "z0": b[2], "x1": b[3], "y1": b[4], "z1": b[5], "palette": slot}),
        )
        .unwrap();
    };
    doc.objects[0].name = "Floor".into();
    fill(&mut doc, [0, 0, 0, 3, 3, 0], 1);
    apply(
        &mut doc,
        "object.add",
        &json!({"name": "Wall", "position": [10, 0, 0]}),
    )
    .unwrap();
    fill(&mut doc, [0, 0, 0, 0, 3, 2], 2);
    apply(
        &mut doc,
        "object.add",
        &json!({"name": "Crate", "position": [20, 0, 0]}),
    )
    .unwrap();
    fill(&mut doc, [0, 0, 0, 1, 1, 1], 3);
    let crate_index = doc.objects.len() - 1;
    doc.objects[crate_index].hidden = true;
    doc
}

fn read_glb(path: &std::path::Path) -> (Value, Vec<u8>) {
    let bytes = std::fs::read(path).unwrap();
    (crate::export::gltf_json(&bytes).unwrap(), bytes)
}

/// The tile node's mesh bounds after its translation, in glTF space.
fn placed_bounds(root: &Value, name: &str) -> ([f64; 3], [f64; 3]) {
    let node = root["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["name"] == name && !n["mesh"].is_null())
        .unwrap();
    let t = &node["translation"];
    let mesh = &root["meshes"][node["mesh"].as_u64().unwrap() as usize];
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for primitive in mesh["primitives"].as_array().unwrap() {
        let accessor =
            &root["accessors"][primitive["attributes"]["POSITION"].as_u64().unwrap() as usize];
        for axis in 0..3 {
            let shift = t[axis].as_f64().unwrap_or(0.0);
            lo[axis] = lo[axis].min(accessor["min"][axis].as_f64().unwrap() + shift);
            hi[axis] = hi[axis].max(accessor["max"][axis].as_f64().unwrap() + shift);
        }
    }
    (lo, hi)
}

fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 1e-6)
}

fn dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("froxel-tiles-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn each_shown_object_is_a_tile_standing_on_its_origin() {
    let mut doc = kit();
    let before = (
        doc.vox_bytes().unwrap(),
        doc.undo_mark(),
        doc.markers.clone(),
    );
    let out = dir("default");
    let path = out.join("kit.glb");
    let reply = apply(
        &mut doc,
        "mesh.export_tileset",
        &json!({"path": path, "merge": true}),
    )
    .unwrap();
    let tiles = reply["tiles"].as_array().unwrap();
    let names: Vec<&str> = tiles.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Floor", "Wall"], "the hidden crate is left out");
    assert_eq!(tiles[0]["size"], json!([4, 4, 1]));
    assert_eq!(tiles[1]["size"], json!([1, 4, 3]));
    let (root, _) = read_glb(&path);
    // Bottom centre: X and Z centred, Y (up) from 0.
    let (lo, hi) = placed_bounds(&root, "Floor");
    assert!(
        near(lo, [-2.0, 0.0, -2.0]) && near(hi, [2.0, 1.0, 2.0]),
        "{lo:?} {hi:?}"
    );
    let (lo, hi) = placed_bounds(&root, "Wall");
    assert!(
        near(lo, [-0.5, 0.0, -2.0]) && near(hi, [0.5, 3.0, 2.0]),
        "{lo:?} {hi:?}"
    );
    assert_eq!(
        root["nodes"][tiles[1]["node"].as_u64().unwrap() as usize]["extras"]["froxel"]["kind"],
        "tile"
    );
    let manifest: Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("kit.tileset.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["tiles"], reply["tiles"]);
    assert_eq!(manifest["glb"], "kit.glb");
    // The open document is as it was.
    assert!(
        before
            == (
                doc.vox_bytes().unwrap(),
                doc.undo_mark(),
                doc.markers.clone()
            )
    );
    // Listed objects, a hidden one included, in the listed order.
    let reply = apply(
        &mut doc,
        "mesh.export_tileset",
        &json!({"path": path, "objects": ["Crate", 0], "origin": "corner"}),
    )
    .unwrap();
    assert_eq!(reply["tiles"][0]["name"], "Crate");
    let (root, _) = read_glb(&path);
    let (lo, hi) = placed_bounds(&root, "Crate");
    assert!(
        near(lo, [0.0, 0.0, -2.0]) && near(hi, [2.0, 2.0, 0.0]),
        "{lo:?} {hi:?}"
    );
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn a_tile_size_lines_tiles_up_and_collision_hangs_under_each_tile() {
    let mut doc = kit();
    let out = dir("grid");
    let path = out.join("grid.glb");
    let reply = apply(
        &mut doc,
        "mesh.export_tileset",
        &json!({"path": path, "tileSize": [4, 4, 4], "collision": {"holeSize": 2}}),
    )
    .unwrap();
    let (root, _) = read_glb(&path);
    // The wall is one voxel thick at the low X edge of its 4-wide cell.
    let (lo, hi) = placed_bounds(&root, "Wall");
    assert!(
        near(lo, [-2.0, 0.0, -2.0]) && near(hi, [-1.0, 3.0, 2.0]),
        "{lo:?} {hi:?}"
    );
    let roots: Vec<u64> = root["scenes"][0]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_u64().unwrap())
        .collect();
    assert_eq!(roots.len(), 2, "only the tiles are scene roots");
    for tile in reply["tiles"].as_array().unwrap() {
        let node = &root["nodes"][tile["node"].as_u64().unwrap() as usize];
        let boxes = tile["collision"].as_array().unwrap();
        assert!(!boxes.is_empty(), "{tile}");
        assert_eq!(node["children"].as_array().unwrap().len(), boxes.len());
        // The boxes cover the tile's own placed mesh.
        let (lo, hi) = placed_bounds(&root, tile["name"].as_str().unwrap());
        for b in boxes {
            for axis in 0..3 {
                assert!(
                    b["min"][axis].as_f64().unwrap() >= lo[axis] - 1e-6,
                    "{b} {lo:?}"
                );
                assert!(
                    b["max"][axis].as_f64().unwrap() <= hi[axis] + 1e-6,
                    "{b} {hi:?}"
                );
            }
        }
        let child = &root["nodes"][node["children"][0].as_u64().unwrap() as usize];
        assert_eq!(child["extras"]["froxel"]["min"], boxes[0]["min"]);
    }
    assert!(root["scenes"][0]["extras"].is_null());
    assert!(
        doc.markers.is_empty(),
        "the document keeps no collision markers"
    );
    for (args, says) in [
        (json!({"tileSize": [2, 2, 2]}), "larger than tileSize"),
        (json!({"lod": 2}), "lod"),
        (json!({"objects": ["Floor", "Floor"]}), "twice"),
        (json!({"objects": ["Nope"]}), "no object named"),
        (json!({"origin": "top"}), "origin must be"),
        (
            json!({"collision": {"prefix": "x"}}),
            "without object and prefix",
        ),
        (
            json!({"budget": {"triangles": 1, "strict": true}}),
            "strict",
        ),
        (json!({"colorAtlas": true}), "one mesh"),
    ] {
        let mut call = args.clone();
        call["path"] = json!(out.join("refused.glb"));
        let err = apply(&mut doc, "mesh.export_tileset", &call).unwrap_err();
        assert!(err.contains(says), "{args}: {err}");
    }
    assert!(!out.join("refused.glb").exists());
    // A profile's colour atlas is turned off, and the reply says so.
    let reply = apply(
        &mut doc,
        "mesh.export_tileset",
        &json!({"path": out.join("mobile.glb"), "profile": "mobile"}),
    )
    .unwrap();
    assert!(reply["notes"][0].as_str().unwrap().contains("colorAtlas"));
    assert_eq!(reply["profile"], "mobile");
    assert_eq!(reply["budget"]["ok"], true);
    let leftovers: Vec<_> = std::fs::read_dir(&out)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".tiles-"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
    let _ = std::fs::remove_dir_all(&out);
}
