//! Projects (`project.rs`): status by content hashes, building stale
//! outputs, and a project moved to another folder rebuilding from its
//! relative paths.

use serde_json::json;

use super::*;
use crate::state::Session;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("froxel-project-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("models")).unwrap();
    dir
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn states(status: &Value) -> Vec<(String, String)> {
    status["outputs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| {
            (
                o["name"].as_str().unwrap().to_string(),
                o["reason"].as_str().unwrap_or("fresh").to_string(),
            )
        })
        .collect()
}

fn project(dir: &Path) {
    let mut doc = Session::new();
    doc.write_vox(&dir.join("models/demo.vox")).unwrap();
    std::fs::write(
        dir.join("mobile.json"),
        r#"{"options": {"merge": true}, "budget": {"triangles": 100000}}"#,
    )
    .unwrap();
    let file = json!({"version": 1, "outputs": [
        {"name": "demo", "tool": "export_mesh", "source": "models/demo.vox",
         "args": {"path": "build/demo.glb", "profile": "mobile.json"}},
        {"name": "sheet", "tool": "export_sprites", "source": "models/demo.vox",
         "args": {"path": "build/demo.png", "directions": 4, "width": 32, "height": 32}}
    ]});
    std::fs::write(
        dir.join(FILE_NAME),
        serde_json::to_string_pretty(&file).unwrap(),
    )
    .unwrap();
}

#[test]
fn a_project_builds_its_stale_outputs_and_knows_when_they_change() {
    let dir = temp("build");
    project(&dir);
    let open = || Project::open(&dir).unwrap();
    assert_eq!(
        states(&open().status()),
        [
            ("demo".into(), "never built".into()),
            ("sheet".into(), "never built".into())
        ]
    );
    let built = open().build(None, false).unwrap();
    assert_eq!(built["built"], json!(["demo", "sheet"]), "{built}");
    assert!(dir.join("build/demo.glb").is_file() && dir.join("build/demo.png").is_file());
    assert_eq!(open().status()["stale"], 0);
    assert_eq!(open().build(None, false).unwrap()["fresh"], 2);
    // An edited source makes both stale; only one is asked for.
    let mut doc = Session::new();
    doc.open_vox(&dir.join("models/demo.vox")).unwrap();
    doc.objects[0].cells.insert((40, 40, 40), 3);
    doc.write_vox(&dir.join("models/demo.vox")).unwrap();
    assert_eq!(open().status()["stale"], 2);
    let built = open().build(Some(&["sheet".to_string()]), false).unwrap();
    assert_eq!(built["built"], json!(["sheet"]));
    assert_eq!(
        states(&open().status()),
        [
            ("demo".into(), "the source changed".into()),
            ("sheet".into(), "fresh".into())
        ]
    );
    open().build(None, false).unwrap();
    // A changed profile file is a changed recipe; a file edited by hand is too.
    std::fs::write(dir.join("mobile.json"), r#"{"options": {"merge": false}}"#).unwrap();
    std::fs::write(dir.join("build/demo.png"), b"edited").unwrap();
    assert_eq!(
        states(&open().status()),
        [
            ("demo".into(), "the recipe changed".into()),
            ("sheet".into(), "the output was changed by hand".into())
        ]
    );
    assert!(open().build(None, true).unwrap()["ok"] == true);
    std::fs::remove_file(dir.join("build/demo.glb")).unwrap();
    assert_eq!(states(&open().status())[0].1, "the output is missing");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_moved_project_stays_fresh_and_rebuilds_in_its_new_folder() {
    let first = temp("first");
    project(&first);
    Project::open(&first).unwrap().build(None, false).unwrap();
    let moved = temp("moved");
    let _ = std::fs::remove_dir_all(&moved);
    copy_dir(&first, &moved);
    std::fs::remove_dir_all(&first).unwrap();
    // Copied files have new times; the hashes still match.
    let project = Project::open(&moved.join(FILE_NAME)).unwrap();
    assert_eq!(project.status()["stale"], 0, "{}", project.status());
    std::fs::remove_dir_all(moved.join("build")).unwrap();
    let built = project.build(None, false).unwrap();
    assert_eq!(built["built"], json!(["demo", "sheet"]), "{built}");
    assert!(
        moved.join("build/demo.glb").is_file(),
        "rebuilt in the new folder"
    );
    assert!(!first.exists(), "nothing written back to the old folder");
    let _ = std::fs::remove_dir_all(&moved);
}

#[test]
fn a_project_refuses_paths_that_leave_it_and_failures_keep_the_record() {
    let dir = temp("refuse");
    project(&dir);
    let file = dir.join(FILE_NAME);
    for (output, says) in [
        (
            json!({"name": "a", "tool": "export_mesh", "source": "/tmp/a.vox", "args": {"path": "a.glb"}}),
            "relative",
        ),
        (
            json!({"name": "a", "tool": "export_mesh", "source": "../a.vox", "args": {"path": "a.glb"}}),
            "inside",
        ),
        (
            json!({"name": "a", "tool": "export_mesh", "source": "a.vox", "args": {"path": "../a.glb"}}),
            "inside",
        ),
        (
            json!({"name": "a", "tool": "bake_scene", "source": "a.vox", "args": {"path": "a.glb"}}),
            "tool must be",
        ),
        (
            json!({"name": "a", "tool": "export_mesh", "source": "a.vox", "args": {}}),
            "args.path",
        ),
        (
            json!({"name": "a", "tool": "export_mesh", "source": "a.png", "args": {"path": "a.glb"}}),
            ".vox",
        ),
    ] {
        let value = json!({"version": 1, "outputs": [output]});
        let err = Project::from_json(&file, &value).unwrap_err();
        assert!(err.contains(says), "{output}: {err}");
    }
    // A failing output: the others build, and its record stays as it was.
    Project::open(&dir).unwrap().build(None, false).unwrap();
    let broken = json!({"version": 1, "outputs": [
        {"name": "demo", "tool": "export_mesh", "source": "models/demo.vox",
         "args": {"path": "build/demo.glb", "budget": {"triangles": 1, "strict": true}}},
    ]});
    std::fs::write(&file, broken.to_string()).unwrap();
    let before = std::fs::read(dir.join("build/demo.glb")).unwrap();
    let reply = build_tool(&json!({"project": dir})).unwrap();
    assert_eq!(reply["ok"], false);
    assert!(reply["failed"][0]["error"]
        .as_str()
        .unwrap()
        .contains("strict"));
    assert_eq!(std::fs::read(dir.join("build/demo.glb")).unwrap(), before);
    assert_eq!(
        states(&status_tool(&json!({"project": file})).unwrap()),
        [("demo".into(), "the recipe changed".into())]
    );
    assert!(build_tool(&json!({"project": dir, "only": ["nope"]}))
        .unwrap_err()
        .contains("nope"));
    let _ = std::fs::remove_dir_all(&dir);
}
