//! Levels of detail (`export/lod.rs`, MCP `export_mesh` `lod`): the coarse
//! grid keeps thin parts and the outer colour, stands where the full model
//! stands, and the reply compares the levels.

use std::collections::{HashMap, HashSet};

use serde_json::json;

use super::{downsample, silhouette, DEFAULT_FILL};
use crate::state::{Cell, Session};

/// The rule in the module's words, one block at a time: the most common slot
/// of the block's exposed cells, or of all of them, and the lowest on a tie.
#[test]
fn a_block_takes_the_most_common_slot_of_its_exposed_cells() {
    let mut state = 1u32;
    let mut roll = |sides: u32| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 16) % sides
    };
    let mut cells: HashMap<Cell, u8> = HashMap::new();
    for x in -9..9 {
        for y in -5..7 {
            for z in 0..8 {
                // A full half, so some blocks have no exposed cell.
                if x < 0 || roll(3) > 0 {
                    cells.insert((x, y, z), [1, 2, 3, 255][roll(4) as usize]);
                }
            }
        }
    }
    for (factor, fill) in [(2, 0.0), (2, 0.6), (4, DEFAULT_FILL), (4, 0.7)] {
        let mut wanted = HashMap::new();
        let block = |cell: &Cell| {
            let world = [cell.0 + 1, cell.1 - 2, cell.2];
            let [x, y, z] = world.map(|v| v.div_euclid(factor));
            (x, y, z)
        };
        let blocks: HashSet<Cell> = cells.keys().map(block).collect();
        for coarse in blocks {
            let inside: Vec<_> = cells.iter().filter(|(c, _)| block(c) == coarse).collect();
            if (inside.len() as f64) < fill * f64::from(factor.pow(3)) {
                continue;
            }
            let open = |c: &Cell| {
                crate::mesh::OFFSETS
                    .iter()
                    .any(|d| !cells.contains_key(&(c.0 + d.0, c.1 + d.1, c.2 + d.2)))
            };
            let any_open = inside.iter().any(|(c, _)| open(c));
            let count = |slot: u8| {
                let counted = inside
                    .iter()
                    .filter(|(c, s)| **s == slot && (!any_open || open(c)));
                counted.count()
            };
            let best = [1, 2, 3, 255]
                .into_iter()
                .rev()
                .max_by_key(|slot| count(*slot));
            wanted.insert(coarse, best.unwrap());
        }
        assert_eq!(
            downsample(&cells, (1, -2, 0), factor, fill),
            wanted,
            "1/{factor}, {fill}"
        );
    }
}

/// A 16-cell cube of slot 1 with a one-cell trunk of slot 2 under it and a
/// slot 3 inside that never shows.
fn tree() -> HashMap<Cell, u8> {
    let mut cells = HashMap::new();
    for x in 0..16 {
        for y in 0..16 {
            for z in 8..24 {
                let inside = (2..14).contains(&x) && (2..14).contains(&y) && (10..22).contains(&z);
                cells.insert((x, y, z), if inside { 3 } else { 1 });
            }
        }
    }
    for z in 0..8 {
        cells.insert((7, 7, z), 2);
    }
    cells
}

#[test]
fn a_coarse_grid_keeps_thin_parts_and_the_outer_colour() {
    let cells = tree();
    let coarse = downsample(&cells, (0, 0, 0), 4, 0.0);
    // The trunk survives as a column of blocks.
    for z in 0..2 {
        assert_eq!(coarse.get(&(1, 1, z)), Some(&2), "trunk block at {z}");
    }
    // The crown is 4 blocks a side. A block on its surface takes the
    // outside's colour though it holds as many inside cells (x 0..4: two
    // outer layers, two inner).
    assert_eq!(coarse.get(&(0, 1, 4)), Some(&1));
    assert_eq!(coarse.len(), 2 + 4 * 4 * 4);
    // An offset moves the grid: a translation not a multiple of the factor.
    let shifted = downsample(&cells, (2, 0, 0), 4, 0.0);
    assert!(shifted.keys().any(|c| c.0 == 4));
    // The default fill drops the trunk (4 cells of a 64-cell block, under
    // an eighth) and keeps the crown.
    let tight = downsample(&cells, (0, 0, 0), 4, super::DEFAULT_FILL);
    assert_eq!(tight.len(), 4 * 4 * 4);
}

#[test]
fn silhouettes_compare_the_outlines() {
    let full: HashSet<Cell> = tree().into_keys().collect();
    let coarse: HashSet<Cell> = downsample(&tree(), (0, 0, 0), 4, 0.0).into_keys().collect();
    let [top, front, side] = silhouette(&full, &coarse, 4);
    // From the top the crown hides the trunk: the same square.
    assert_eq!(top, 1.0);
    // From the front the trunk is a 4-wide column instead of 1: 24 extra
    // cells over 256 + 32.
    assert!(
        (front - (256.0 + 8.0) / (256.0 + 32.0)).abs() < 1e-9,
        "{front}"
    );
    assert_eq!(front, side);
    assert_eq!(silhouette(&full, &full, 1), [1.0; 3]);
}

fn doc() -> Session {
    let mut doc = Session::new();
    doc.objects[0].name = "Tree".into();
    doc.objects[0].cells = tree().into();
    doc.objects[0].translation = (6, -3, 2);
    doc
}

#[test]
fn export_mesh_writes_levels_that_stand_where_the_model_stands() {
    let mut doc = doc();
    let dir = tempfile::tempdir().unwrap();
    let mut levels = Vec::new();
    for lod in [1, 2, 4, 8] {
        let path = dir.path().join(format!("tree_lod{lod}.glb"));
        let reply = crate::remote::apply(
            &mut doc,
            "mesh.export",
            &json!({"path": path.to_str().unwrap(), "lod": lod, "lodFill": 0}),
        )
        .unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let root = crate::export::gltf_json(&bytes).unwrap();
        if lod == 1 {
            assert!(reply["lod"].is_null(), "{reply}");
        } else {
            assert_eq!(reply["lod"]["factor"], json!(lod), "{reply}");
            // One scaled root holds the model.
            let scene = &root["scenes"][0]["nodes"];
            let top = &root["nodes"][scene[0].as_u64().unwrap() as usize];
            assert_eq!(top["scale"], json!([lod as f64, lod as f64, lod as f64]));
        }
        // The level's bounds, scaled back, stay within a block of the full
        // model's.
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        for mesh in root["meshes"].as_array().unwrap() {
            for primitive in mesh["primitives"].as_array().unwrap() {
                let at = primitive["attributes"]["POSITION"].as_u64().unwrap() as usize;
                let accessor = &root["accessors"][at];
                for i in 0..3 {
                    lo[i] = lo[i].min(accessor["min"][i].as_f64().unwrap() * f64::from(lod));
                    hi[i] = hi[i].max(accessor["max"][i].as_f64().unwrap() * f64::from(lod));
                }
            }
        }
        levels.push((reply["triangles"].as_u64().unwrap(), bytes.len(), lo, hi));
    }
    let (full_lo, full_hi) = (levels[0].2, levels[0].3);
    for (level, &(_, _, lo, hi)) in [1, 2, 4, 8].iter().zip(&levels) {
        for i in 0..3 {
            let slack = f64::from(*level);
            assert!(
                (lo[i] - full_lo[i]).abs() <= slack,
                "lod {level} min {lo:?} {full_lo:?}"
            );
            assert!(
                (hi[i] - full_hi[i]).abs() <= slack,
                "lod {level} max {hi:?} {full_hi:?}"
            );
        }
    }
    // Fewer triangles and bytes at every level.
    for pair in levels.windows(2) {
        assert!(pair[1].0 < pair[0].0, "{} -> {}", pair[0].0, pair[1].0);
        assert!(pair[1].1 < pair[0].1);
    }
    for bad in [
        json!({"lod": 3}),
        json!({"lod": 0}),
        json!({"lod": "2"}),
        json!({"lod": 2, "lodFill": 1.5}),
    ] {
        let path = dir.path().join("bad.glb");
        let mut params = bad.clone();
        params["path"] = json!(path.to_str().unwrap());
        assert!(
            crate::remote::apply(&mut doc, "mesh.export", &params).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn strands_go_into_a_level_as_the_cells_they_cover() {
    let mut doc = Session::new();
    crate::remote::apply(
        &mut doc,
        "voxel.fill",
        &json!({"x0": 0, "y0": 0, "z0": 0, "x1": 7, "y1": 7, "z1": 1, "palette": 1}),
    )
    .unwrap();
    // A blade standing from the base to z 15, a strand with no cells of its own.
    crate::remote::apply(
        &mut doc,
        "strand.add",
        &json!({"points": [[3, 3, 2], [3, 3, 15]], "palette": 7, "curve": "polyline"}),
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tuft.glb");
    let reply = crate::remote::apply(
        &mut doc,
        "mesh.export",
        &json!({"path": path.to_str().unwrap(), "lod": 2, "lodFill": 0}),
    )
    .unwrap();
    // The base is 4 x 4 x 1 coarse cells; the blade adds its column above.
    let cells = reply["lod"]["cells"].as_u64().unwrap();
    assert!(cells >= 16 + 6, "{reply}");
    // The full outline counts the blade too, so the side view matches well.
    let side = reply["lod"]["silhouette"]["side"].as_f64().unwrap();
    assert!(side > 0.7, "{reply}");
    // The document keeps its strand; only the level is baked.
    assert_eq!(doc.objects[0].strands.len(), 1);
}

#[test]
fn a_rigged_level_keeps_its_joints_and_clips_where_the_model_has_them() {
    let mut doc = Session::new();
    doc.import_bytes(include_bytes!("../examples/frog.vox"))
        .unwrap();
    assert!(!doc.skeleton.bones.is_empty());
    // A hop: the root bone moves 4 cells up and back, a translation the
    // level must halve with its cells.
    let root = doc.skeleton.bones[0].name.clone();
    crate::remote::apply(&mut doc, "clip.add", &json!({"name": "hop"})).unwrap();
    crate::remote::apply(
        &mut doc,
        "clip.keys",
        &json!({"name": "hop", "bone": root, "keys": [
            {"time": 0.0, "translation": [0, 0, 0]},
            {"time": 0.5, "translation": [0, 0, 4]}
        ]}),
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut joints_of = |path: &std::path::Path, lod: u32| {
        let reply = crate::remote::apply(
            &mut doc,
            "mesh.export",
            &json!({"path": path.to_str().unwrap(), "lod": lod}),
        )
        .unwrap();
        let root = crate::export::gltf_json(&std::fs::read(path).unwrap()).unwrap();
        (reply, root)
    };
    let (_, full) = joints_of(&dir.path().join("full.glb"), 1);
    let (reply, level) = joints_of(&dir.path().join("half.glb"), 2);
    assert_eq!(reply["lod"]["factor"], json!(2), "{reply}");
    assert_eq!(
        level["animations"].as_array().unwrap().len(),
        full["animations"].as_array().unwrap().len()
    );
    // The hop's offsets are halved in the level, so with the root's scale it
    // rises 4 cells too; the joints are halved the same way.
    let coarse = super::coarse_document(&doc, 2, DEFAULT_FILL).unwrap();
    let key = &coarse.clips[0].tracks[0].keys[1];
    assert_eq!(key.translation, Some([0.0, 0.0, 2.0]));
    for (a, b) in doc.skeleton.bones.iter().zip(&coarse.skeleton.bones) {
        assert_eq!(b.pivot.map(|v| v * 2.0), a.pivot, "{}", a.name);
    }
    // Every joint node, scaled back by the root, sits where the full
    // model's joint of the same name does (the level's joint at a half).
    let named = |root: &serde_json::Value| -> HashMap<String, [f64; 3]> {
        let joints = root["skins"][0]["joints"].as_array().unwrap();
        joints
            .iter()
            .map(|j| {
                let node = &root["nodes"][j.as_u64().unwrap() as usize];
                let t = &node["translation"];
                let at = |i: usize| t.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0);
                (
                    node["name"].as_str().unwrap().to_string(),
                    [at(0), at(1), at(2)],
                )
            })
            .collect()
    };
    let (a, b) = (named(&full), named(&level));
    assert_eq!(a.len(), b.len());
    for (name, t) in &a {
        let u = b[name];
        for i in 0..3 {
            assert!((u[i] * 2.0 - t[i]).abs() < 1.0e-3, "{name}: {u:?} vs {t:?}");
        }
    }
}

/// The level table of docs/levels-of-detail.md: every bundled library model
/// exported merged at each level. `cargo test --bin froxel -- --ignored
/// lod_table --nocapture`.
#[test]
#[ignore]
fn lod_table() {
    let dir = tempfile::tempdir().unwrap();
    let fill: f64 = std::env::var("FROXEL_LOD_FILL")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(super::DEFAULT_FILL);
    println!("| Model | Level | Cells | Triangles | glb bytes | Top | Front | Side |");
    for asset in crate::state::library::BUNDLED.iter() {
        let bytes = asset.bytes().unwrap();
        let mut doc = Session::new();
        doc.import_bytes(&bytes).unwrap();
        for lod in [1, 2, 4, 8] {
            let path = dir.path().join(format!("{lod}.glb"));
            let reply = crate::remote::apply(
                &mut doc,
                "mesh.export",
                &json!({"path": path.to_str().unwrap(), "merge": true, "lod": lod,
                    "lodFill": fill}),
            );
            let Ok(reply) = reply else {
                println!("| {} | 1/{lod} | {} |", asset.name, reply.unwrap_err());
                break;
            };
            let size = std::fs::metadata(&path).unwrap().len();
            let level = &reply["lod"];
            let cells = if lod == 1 {
                doc.objects.iter().map(|o| o.cells.len()).sum::<usize>()
            } else {
                level["cells"].as_u64().unwrap() as usize
            };
            let s = |k: &str| {
                level["silhouette"][k]
                    .as_f64()
                    .map_or("1".to_string(), |v| format!("{v:.3}"))
            };
            println!(
                "| {} | 1/{lod} | {cells} | {} | {size} | {} | {} | {} |",
                asset.name,
                reply["triangles"],
                s("top"),
                s("front"),
                s("side")
            );
        }
    }
}
