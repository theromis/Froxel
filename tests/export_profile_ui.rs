//! The Export section's profile and budget (`state/export_profile.rs`).

use serde_json::json;

use crate::export::profile::Profile;
use crate::state::Session;

#[test]
fn a_profile_sets_the_export_section_and_round_trips_as_a_file() {
    let mut doc = Session::new();
    let mobile = Profile::builtin("mobile").unwrap();
    doc.apply_export_profile(&mobile).unwrap();
    assert!(doc.export.merge && doc.export.color_atlas);
    assert_eq!(doc.export_profile.as_deref(), Some("mobile"));
    assert_eq!(doc.export_budget, mobile.budget);
    // The section as a profile is the same profile again.
    let saved = doc.current_export_profile("mobile");
    let mut fresh = Session::new();
    fresh
        .apply_export_profile(&Profile::from_json(&saved.to_json(), "x").unwrap())
        .unwrap();
    assert_eq!(fresh.current_export_profile("mobile"), saved);
    // The window's exports send the budget.
    let params = doc.export_params();
    assert_eq!(params["budget"]["triangles"], 10_000);
    assert_eq!(params["colorAtlas"], true);
    // A level of detail is part of the profile.
    let lod = Profile::from_json(&json!({"options": {"lod": 4, "lodFill": 0.5}}), "lod").unwrap();
    doc.apply_export_profile(&lod).unwrap();
    assert_eq!((doc.export_lod, doc.export_lod_fill), (4, 0.5));
    assert!(doc.export_budget.is_none());
    doc.toggle_export_budget();
    assert_eq!(doc.export_budget, mobile.budget);
    doc.toggle_export_budget();
    assert!(doc.export_budget.is_none());
}

#[test]
fn export_tileset_from_the_window_uses_the_section() {
    let mut doc = Session::new();
    doc.apply_export_profile(&Profile::builtin("mobile").unwrap())
        .unwrap();
    doc.tileset_origin = "corner";
    let dir = std::env::temp_dir().join(format!("froxel-tiles-ui-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tiles.glb");
    let message = doc.export_tileset_to(&path).unwrap();
    assert!(message.starts_with("Exported 1 tiles"), "{message}");
    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("tiles.tileset.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["origin"], "corner");
    assert!(!manifest["tiles"][0]["collision"]
        .as_array()
        .unwrap()
        .is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
