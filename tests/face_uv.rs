use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};

use super::super::{encode, face_uv_reply, AoTarget, FaceUvExport, MeshExport};
use super::{FaceUv, DEFAULT_STEPS};
use crate::state::Session;

fn options(vertex_colors: bool, merge: bool, split_objects: bool) -> MeshExport {
    MeshExport {
        vertex_colors,
        merge,
        export_hidden: false,
        split_objects,
        object_pivots: false,
        color_atlas: false,
        ao_strength: 0.0,
        ao_radius: 0,
        ao_target: AoTarget::Auto,
        bake: None,
        game_view: None,
        bevel: None,
        face_uv: FaceUvExport::default(),
    }
}

/// A 4 by 3 by 2 block of two slots, so there are many faces.
fn block() -> Session {
    let mut session = Session::new();
    session.objects[0].cells.clear();
    for x in 0..4 {
        for y in 0..3 {
            for z in 0..2 {
                session.objects[0]
                    .cells
                    .insert((x, y, z), 1 + (x % 2) as u8);
            }
        }
    }
    session
}

fn glb_json(bytes: &[u8]) -> Value {
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let json = &bytes[20..20 + json_len];
    let end = json
        .iter()
        .rposition(|byte| !byte.is_ascii_whitespace())
        .unwrap()
        + 1;
    serde_json::from_slice(&json[..end]).unwrap()
}

/// The floats of accessor `index`, `width` per element.
fn floats(bytes: &[u8], json: &Value, index: usize, width: usize) -> Vec<Vec<f32>> {
    let accessor = &json["accessors"][index];
    let view = &json["bufferViews"][accessor["bufferView"].as_u64().unwrap() as usize];
    let count = accessor["count"].as_u64().unwrap() as usize;
    let offset = view["byteOffset"].as_u64().unwrap() as usize;
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let bin = 20 + json_len + 8;
    (0..count)
        .map(|i| {
            (0..width)
                .map(|c| {
                    let at = bin + offset + (i * width + c) * 4;
                    f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
                })
                .collect()
        })
        .collect()
}

fn indices(bytes: &[u8], json: &Value, index: usize) -> Vec<usize> {
    let accessor = &json["accessors"][index];
    let view = &json["bufferViews"][accessor["bufferView"].as_u64().unwrap() as usize];
    let count = accessor["count"].as_u64().unwrap() as usize;
    let offset = view["byteOffset"].as_u64().unwrap() as usize;
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let bin = 20 + json_len + 8;
    let wide = accessor["componentType"] == 5125;
    (0..count)
        .map(|i| {
            if wide {
                let at = bin + offset + i * 4;
                u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize
            } else {
                let at = bin + offset + i * 2;
                u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap()) as usize
            }
        })
        .collect()
}

/// Each quad of mesh `mesh` (six indices) with the UV its vertices share,
/// keyed by the quad's centre and normal. Fails when a quad's vertices
/// disagree, or a value is off the `steps` grid, or y is not 1 - x.
fn quad_uvs(bytes: &[u8], mesh: usize, steps: u32) -> Vec<([i64; 6], [f32; 2])> {
    let json = glb_json(bytes);
    let primitive = &json["meshes"][mesh]["primitives"][0];
    let attributes = &primitive["attributes"];
    let uv_index = attributes["TEXCOORD_0"].as_u64().expect("TEXCOORD_0") as usize;
    let uvs = floats(bytes, &json, uv_index, 2);
    let positions = floats(
        bytes,
        &json,
        attributes["POSITION"].as_u64().unwrap() as usize,
        3,
    );
    let normals = floats(
        bytes,
        &json,
        attributes["NORMAL"].as_u64().unwrap() as usize,
        3,
    );
    assert_eq!(uvs.len(), positions.len(), "one UV per vertex");
    let accessor = &json["accessors"][uv_index];
    assert_eq!(accessor["type"], "VEC2");
    let list = indices(
        bytes,
        &json,
        primitive["indices"].as_u64().unwrap() as usize,
    );
    assert_eq!(list.len() % 6, 0);
    let mut out = Vec::new();
    for quad in list.chunks(6) {
        let uv = [uvs[quad[0]][0], uvs[quad[0]][1]];
        let mut centre = [0.0f32; 3];
        for &vertex in quad {
            assert_eq!(
                uvs[vertex], uvs[quad[0]],
                "every vertex of a face shares its UV"
            );
            for axis in 0..3 {
                centre[axis] += positions[vertex][axis] / 6.0;
            }
        }
        let k = uv[0] * steps as f32;
        assert!(
            (k - k.round()).abs() < 1e-4 && (0.0..=steps as f32).contains(&k.round()),
            "x {} is not on the 1/{steps} grid",
            uv[0]
        );
        assert!((uv[1] - (1.0 - uv[0])).abs() < 1e-6, "y = 1 - x");
        let n = &normals[quad[0]];
        let key = [
            (centre[0] * 64.0).round() as i64,
            (centre[1] * 64.0).round() as i64,
            (centre[2] * 64.0).round() as i64,
            n[0].round() as i64,
            n[1].round() as i64,
            n[2].round() as i64,
        ];
        out.push((key, uv));
    }
    out
}

fn has_texcoord_0(bytes: &[u8]) -> bool {
    let json = glb_json(bytes);
    json["meshes"].as_array().unwrap().iter().any(|mesh| {
        mesh["primitives"][0]["attributes"]
            .get("TEXCOORD_0")
            .is_some()
    })
}

#[test]
fn every_face_gets_one_step_on_the_grid_and_reexports_byte_for_byte() {
    let mut session = block();
    session.face_uv = Some(FaceUv::default());
    let options = options(true, false, false);
    let bytes = encode(&session, &options).unwrap();
    let quads = quad_uvs(&bytes, 0, DEFAULT_STEPS);
    // 4x3x2 block: 2 * (4*3 + 4*2 + 3*2) unit faces.
    assert_eq!(quads.len(), 52);
    let distinct: HashSet<u32> = quads.iter().map(|(_, uv)| uv[0].to_bits()).collect();
    assert!(
        distinct.len() > 4,
        "the steps spread over the faces: {distinct:?}"
    );
    assert_eq!(encode(&session, &options).unwrap(), bytes);
    // The accessor states its range, as glTF validators like.
    let json = glb_json(&bytes);
    let index = json["meshes"][0]["primitives"][0]["attributes"]["TEXCOORD_0"]
        .as_u64()
        .unwrap() as usize;
    assert!(json["accessors"][index]["min"].is_array());
}

#[test]
fn another_seed_or_step_count_changes_the_values() {
    let mut session = block();
    session.face_uv = Some(FaceUv::default());
    let first = quad_uvs(
        &encode(&session, &options(true, false, false)).unwrap(),
        0,
        10,
    );
    session.face_uv = Some(FaceUv { seed: 7, steps: 10 });
    let seeded = quad_uvs(
        &encode(&session, &options(true, false, false)).unwrap(),
        0,
        10,
    );
    assert_ne!(first, seeded);
    session.face_uv = Some(FaceUv { seed: 7, steps: 3 });
    quad_uvs(
        &encode(&session, &options(true, false, false)).unwrap(),
        0,
        3,
    );
}

#[test]
fn an_edit_elsewhere_leaves_the_other_faces_alone() {
    let mut session = block();
    session.face_uv = Some(FaceUv { seed: 3, steps: 10 });
    let before: HashMap<_, _> = quad_uvs(
        &encode(&session, &options(true, false, false)).unwrap(),
        0,
        10,
    )
    .into_iter()
    .collect();
    session.objects[0].cells.insert((20, 0, 0), 1);
    let after: HashMap<_, _> = quad_uvs(
        &encode(&session, &options(true, false, false)).unwrap(),
        0,
        10,
    )
    .into_iter()
    .collect();
    assert_eq!(after.len(), before.len() + 6);
    for (key, uv) in &before {
        assert_eq!(after.get(key), Some(uv), "face {key:?} kept its value");
    }
}

#[test]
fn every_step_occurs_and_the_hash_depends_on_face_and_cell() {
    let face_uv = FaceUv { seed: 0, steps: 10 };
    let mut seen = [0usize; 11];
    for x in -20..20 {
        for y in -20..20 {
            seen[face_uv.step((x, y, 5), (x + y).rem_euclid(6) as usize) as usize] += 1;
        }
    }
    assert!(seen.iter().all(|count| *count > 80), "{seen:?}");
    let differ = (0..6)
        .map(|face| face_uv.step((1, 2, 3), face))
        .collect::<HashSet<_>>();
    assert!(differ.len() > 1);
    assert_eq!(face_uv.uv(0), [0.0, 1.0]);
    assert_eq!(face_uv.uv(10), [1.0, 0.0]);
}

#[test]
fn merged_quads_get_one_value_each() {
    let mut session = block();
    session.face_uv = Some(FaceUv::default());
    let merged = quad_uvs(
        &encode(&session, &options(true, true, false)).unwrap(),
        0,
        10,
    );
    let unmerged = quad_uvs(
        &encode(&session, &options(true, false, false)).unwrap(),
        0,
        10,
    );
    assert!(merged.len() < unmerged.len());
}

#[test]
fn split_meshes_and_a_skin_carry_the_values_of_one_mesh() {
    let mut session = block();
    session.objects[0].cells.retain(|cell, _| cell.0 < 2);
    session
        .add_object(Some("Arm"), [2, 0, 0], None, false)
        .unwrap();
    for y in 0..3 {
        session.objects[1].cells.insert((0, y, 0), 3);
    }
    session.face_uv = Some(FaceUv { seed: 11, steps: 8 });
    let one: HashMap<_, _> = quad_uvs(
        &encode(&session, &options(true, false, false)).unwrap(),
        0,
        8,
    )
    .into_iter()
    .collect();
    let split = encode(&session, &options(true, false, true)).unwrap();
    let mut both = HashMap::new();
    for mesh in 0..2 {
        both.extend(quad_uvs(&split, mesh, 8));
    }
    for (key, uv) in &both {
        if let Some(found) = one.get(key) {
            assert_eq!(found, uv);
        }
    }
    session.add_bone("root", None, [0.0; 3], None).unwrap();
    session
        .add_bone("arm", Some("root"), [2.0, 0.0, 0.0], None)
        .unwrap();
    session.bind_object(1, Some("arm")).unwrap();
    let skinned = encode(&session, &options(true, false, false)).unwrap();
    let json = glb_json(&skinned);
    assert!(json["skins"].is_array());
    let skinned: HashMap<_, _> = quad_uvs(&skinned, 0, 8).into_iter().collect();
    assert_eq!(skinned, one);
}

#[test]
fn the_export_overrides_the_document_and_texture_modes_leave_it_out() {
    let mut session = block();
    // No document setting: nothing, unless the export asks.
    assert!(!has_texcoord_0(
        &encode(&session, &options(true, false, false)).unwrap()
    ));
    let mut asked = options(true, false, false);
    asked.face_uv.on = Some(true);
    asked.face_uv.steps = Some(4);
    quad_uvs(&encode(&session, &asked).unwrap(), 0, 4);
    assert_eq!(
        face_uv_reply(&session, &asked),
        Some(json!({"seed": 0, "steps": 4}))
    );
    // The document's, turned off by the export.
    session.face_uv = Some(FaceUv::default());
    let mut off = options(true, false, false);
    off.face_uv.on = Some(false);
    assert!(!has_texcoord_0(&encode(&session, &off).unwrap()));
    assert_eq!(face_uv_reply(&session, &off), None);
    // The palette texture keeps its own TEXCOORD_0 and says so.
    let texture = options(false, false, false);
    let bytes = encode(&session, &texture).unwrap();
    let json = glb_json(&bytes);
    let index = json["meshes"][0]["primitives"][0]["attributes"]["TEXCOORD_0"]
        .as_u64()
        .unwrap() as usize;
    let uvs = floats(&bytes, &json, index, 2);
    assert!(
        uvs.iter().all(|uv| uv[1] == 0.5),
        "palette lookups, not face UVs"
    );
    assert!(face_uv_reply(&session, &texture).unwrap().is_string());
    // Asking for them there is refused.
    let mut refused = options(false, false, false);
    refused.face_uv.on = Some(true);
    assert!(encode(&session, &refused)
        .unwrap_err()
        .contains("vertexColors"));
}

#[test]
fn strand_faces_get_one_value_per_polygon() {
    let mut session = block();
    session.face_uv = Some(FaceUv::default());
    crate::remote::apply(
        &mut session,
        "strand.add",
        &json!({"points": [[0, 0, 5], [6, 0, 5]]}),
    )
    .unwrap();
    let bytes = encode(&session, &options(true, false, false)).unwrap();
    let json = glb_json(&bytes);
    let attributes = &json["meshes"][0]["primitives"][0]["attributes"];
    let uvs = floats(
        &bytes,
        &json,
        attributes["TEXCOORD_0"].as_u64().unwrap() as usize,
        2,
    );
    let count = json["accessors"][attributes["POSITION"].as_u64().unwrap() as usize]["count"]
        .as_u64()
        .unwrap() as usize;
    assert_eq!(uvs.len(), count);
    assert!(uvs
        .iter()
        .all(|uv| (uv[0] * 10.0 - (uv[0] * 10.0).round()).abs() < 1e-4));
}

#[test]
fn the_setting_saves_in_the_vox_and_undoes_as_one_step() {
    let mut session = block();
    let reply = crate::remote::apply(&mut session, "face_uv.set", &json!({"seed": 5})).unwrap();
    assert_eq!(reply["changed"], true);
    assert_eq!(reply["faceUv"], json!({"seed": 5, "steps": 10}));
    let again = crate::remote::apply(&mut session, "face_uv.set", &json!({"seed": 5})).unwrap();
    assert_eq!(again["changed"], false);
    let bytes = session.export_bytes().unwrap();
    assert!(bytes.windows(4).any(|window| window == b"MVFU"));
    let mut loaded = Session::new();
    loaded.import_bytes(&bytes).unwrap();
    assert_eq!(loaded.face_uv, Some(FaceUv { seed: 5, steps: 10 }));
    let inspect = crate::remote::apply(&mut loaded, "document.inspect", &json!({})).unwrap();
    assert_eq!(inspect["faceUv"], json!({"seed": 5, "steps": 10}));
    session.undo();
    assert_eq!(session.face_uv, None);
    session.redo();
    assert_eq!(session.face_uv.map(|face_uv| face_uv.seed), Some(5));
    crate::remote::apply(&mut session, "face_uv.set", &json!({"off": true})).unwrap();
    assert_eq!(session.face_uv, None);
    let plain = session.export_bytes().unwrap();
    assert!(!plain.windows(4).any(|window| window == b"MVFU"));
    assert!(crate::remote::apply(&mut session, "face_uv.set", &json!({"steps": 0})).is_err());
}

#[test]
fn a_script_turns_it_on() {
    let mut session = block();
    crate::remote::apply(
        &mut session,
        "script.set",
        &json!({"source": "fill_box(1, 0, 0, 0, 1, 1, 1);\nset_face_uv(#{seed: 9, steps: 12});"}),
    )
    .unwrap();
    crate::remote::apply(&mut session, "script.regenerate", &json!({})).unwrap();
    assert_eq!(session.face_uv, Some(FaceUv { seed: 9, steps: 12 }));
}

#[test]
fn export_mesh_writes_them_from_mcp_options() {
    let mut session = block();
    let path = std::env::temp_dir().join("froxel-face-uv-mcp.glb");
    let reply = crate::remote::apply(
        &mut session,
        "mesh.export",
        &json!({"path": path.to_str().unwrap(), "vertexColors": true, "faceUv": true, "faceUvSteps": 5}),
    )
    .unwrap();
    assert_eq!(reply["faceUv"], json!({"seed": 0, "steps": 5}));
    quad_uvs(&std::fs::read(&path).unwrap(), 0, 5);
    let _ = std::fs::remove_file(path);
}
