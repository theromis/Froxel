//! Export profiles and mesh budgets (`export/profile.rs`).

use serde_json::json;

use super::*;
use crate::remote::apply;
use crate::state::Session;

fn temp(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("froxel-profile-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn staged_left(dir: &std::path::Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains(".budget-"))
        .collect()
}

#[test]
fn a_builtin_profile_sets_the_options_and_checks_its_budget() {
    let mut doc = Session::new();
    let dir = temp("builtin");
    let path = dir.join("demo.glb");
    let reply = apply(
        &mut doc,
        "mesh.export",
        &json!({"path": path, "profile": "mobile"}),
    )
    .unwrap();
    assert_eq!(reply["profile"], "mobile");
    assert_eq!(
        (reply["merge"].clone(), reply["colorAtlas"].clone()),
        (json!(true), json!(true))
    );
    assert_eq!(reply["aoStrength"].as_f64().unwrap() as f32, 0.4);
    let budget = &reply["budget"];
    assert_eq!(budget["ok"], true, "{budget}");
    assert_eq!(budget["triangles"]["limit"], 10_000);
    assert_eq!(budget["triangles"]["used"], reply["triangles"]);
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(budget["bytes"]["used"], bytes.len());
    // The colour atlas is the glb's one texture.
    let side = texture_side(&bytes).unwrap();
    assert!(side > 0 && side == budget["texture"]["used"].as_u64().unwrap());
    // Arguments beside the profile win.
    let reply = apply(
        &mut doc,
        "mesh.export",
        &json!({"path": path, "profile": "desktop", "merge": false}),
    )
    .unwrap();
    assert_eq!(reply["merge"], false);
    assert!(reply["budget"].is_null(), "desktop has no budget");
    assert!(staged_left(&dir).is_empty());
    let err = apply(
        &mut doc,
        "mesh.export",
        &json!({"path": path, "profile": "console"}),
    )
    .unwrap_err();
    assert!(err.contains("desktop, mobile, web"), "{err}");
}

#[test]
fn a_strict_budget_refuses_the_export_and_keeps_the_previous_file() {
    let mut doc = Session::new();
    let dir = temp("strict");
    let path = dir.join("demo.glb");
    std::fs::write(&path, b"previous").unwrap();
    // Reported, and written, when not strict.
    let reply = apply(
        &mut doc,
        "mesh.export",
        &json!({"path": dir.join("loose.glb"), "budget": {"triangles": 4, "bytes": 100}}),
    )
    .unwrap();
    assert_eq!(reply["budget"]["ok"], false);
    assert_eq!(reply["budget"]["over"], json!(["triangles", "bytes"]));
    assert!(dir.join("loose.glb").is_file());
    let err = apply(
        &mut doc,
        "mesh.export",
        &json!({"path": path, "budget": {"triangles": 4, "strict": true}}),
    )
    .unwrap_err();
    assert!(
        err.contains("over budget: triangles") && err.contains("of 4"),
        "{err}"
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"previous");
    assert!(staged_left(&dir).is_empty());
    for bad in [
        json!({"triangles": 0}),
        json!({"tris": 4}),
        json!({"strict": 1}),
    ] {
        assert!(apply(
            &mut doc,
            "mesh.export",
            &json!({"path": path, "budget": bad})
        )
        .is_err());
    }
}

#[test]
fn a_profile_file_is_read_and_checked_and_used_per_model() {
    let mut doc = Session::new();
    let dir = temp("file");
    let file = dir.join("godot-mobile.json");
    let profile = Profile {
        name: "godot-mobile".into(),
        options: json!({"merge": true, "vertexColors": true})
            .as_object()
            .cloned()
            .unwrap(),
        budget: Some(Budget {
            triangles: Some(100_000),
            bytes: None,
            texture: Some(512),
            strict: true,
        }),
    };
    std::fs::write(
        &file,
        serde_json::to_string_pretty(&profile.to_json()).unwrap(),
    )
    .unwrap();
    assert_eq!(Profile::named(file.to_str().unwrap()).unwrap(), profile);
    let reply = apply(
        &mut doc,
        "mesh.export_batch",
        &json!({"models": [
            {"path": dir.join("a.glb"), "profile": file},
            {"path": dir.join("b.glb"), "profile": file, "budget": {"triangles": 2, "strict": true}}
        ]}),
    )
    .unwrap();
    let models = reply["models"].as_array().unwrap();
    assert_eq!(models[0]["profile"], "godot-mobile");
    assert_eq!(
        models[0]["budget"]["texture"]["used"], 0,
        "vertex colours: no texture"
    );
    assert_eq!(models[1]["ok"], false);
    assert!(models[1]["error"].as_str().unwrap().contains("strict"));
    assert!(!dir.join("b.glb").exists());
    // Unknown keys are named.
    std::fs::write(&file, r#"{"options": {"merged": true}}"#).unwrap();
    let err = Profile::named(file.to_str().unwrap()).unwrap_err();
    assert!(err.contains("`merged`"), "{err}");
    std::fs::write(&file, r#"{"option": {}}"#).unwrap();
    assert!(Profile::named(file.to_str().unwrap())
        .unwrap_err()
        .contains("`option`"));
    let _ = std::fs::remove_dir_all(&dir);
}
