use super::*;
use std::collections::HashMap;

fn wait(doc: &mut Session) {
    for _ in 0..2000 {
        if doc.poll_model_check() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!("the check never finished");
}

/// Object 0 has a diagonal pair (one part by corner contact) and a lone
/// cell; then an empty object and a hidden one.
fn scene() -> Session {
    let mut doc = Session::new();
    doc.objects[0].name = "Tree".into();
    doc.objects[0].cells = HashMap::from([((0, 0, 0), 1), ((1, 1, 1), 1), ((4, 4, 4), 2)]).into();
    doc.objects[0].translation = (10, 0, 0);
    doc.add_object(Some("Blank"), [0, 0, 0], None, true)
        .unwrap();
    let hidden = doc
        .add_object(Some("Ghost"), [0, 0, 0], None, true)
        .unwrap();
    doc.objects[hidden].cells = HashMap::from([((0, 0, 0), 1), ((5, 0, 0), 1)]).into();
    doc.objects[hidden].hidden = true;
    doc.selected = 1;
    doc
}

#[test]
fn check_finds_disconnected_empty_and_hidden_objects() {
    let mut doc = scene();
    doc.start_model_check().unwrap();
    wait(&mut doc);
    let findings = doc.model_check.findings.clone().unwrap();
    let texts: Vec<_> = findings.iter().map(Finding::text).collect();
    assert_eq!(
        texts,
        [
            "Tree: 2 disconnected parts, voxels outside the largest: 1.",
            "Blank is empty.",
            "Ghost is hidden and was not checked.",
        ]
    );
    assert_eq!(
        findings[0].kind,
        Kind::Disconnected {
            parts: 2,
            stray: vec![(4, 4, 4)]
        }
    );
    assert!(!doc.model_check.stale(&doc.objects));
}

#[test]
fn a_finding_picks_stray_cells_without_touching_the_document() {
    let mut doc = scene();
    let palette = doc.palette;
    doc.start_model_check().unwrap();
    wait(&mut doc);
    let objects = doc.objects.clone();
    let undo = doc.can_undo();
    doc.focus_finding(0).unwrap();
    assert_eq!(doc.selected, 0);
    assert!(doc.editor_mode == EditorMode::Model);
    assert_eq!(doc.picked, [(4, 4, 4)].into_iter().collect());
    // The camera looks at the stray cell in world space.
    assert_eq!(doc.target, glam::Vec3::new(14.5, 4.5, 4.5));
    assert!(doc.status.contains("26 neighbours"), "{}", doc.status);
    assert!(doc.objects == objects && doc.palette == palette);
    assert_eq!(doc.can_undo(), undo);
    // An empty object is selected with nothing picked.
    doc.focus_finding(1).unwrap();
    assert_eq!(doc.selected, 1);
    assert!(doc.picked.is_empty());
    assert!(doc.focus_finding(9).is_err());
}

#[test]
fn edits_make_findings_stale_and_undo_restores_them() {
    let mut doc = scene();
    doc.start_model_check().unwrap();
    wait(&mut doc);
    doc.begin_edit();
    doc.objects[0].cells.insert((2, 2, 2), 1);
    doc.end_edit();
    assert!(doc.model_check.stale(&doc.objects));
    assert!(doc.focus_finding(0).unwrap_err().contains("Check again"));
    doc.undo();
    assert!(!doc.model_check.stale(&doc.objects));
    doc.focus_finding(0).unwrap();
    // Hiding, renaming or adding an object is a change too.
    for change in [
        |d: &mut Session| d.objects[1].hidden = true,
        |d: &mut Session| d.objects[1].name = "Other".into(),
        |d: &mut Session| {
            d.add_object(None, [0, 0, 0], None, true).unwrap();
        },
    ] {
        let mut doc = scene();
        doc.start_model_check().unwrap();
        wait(&mut doc);
        change(&mut doc);
        assert!(doc.model_check.stale(&doc.objects));
    }
}

#[test]
fn a_clean_scene_has_no_findings() {
    let mut doc = Session::new();
    doc.objects[0].cells = HashMap::from([((0, 0, 0), 1), ((0, 0, 1), 1)]).into();
    doc.start_model_check().unwrap();
    wait(&mut doc);
    assert_eq!(doc.model_check.findings, Some(Vec::new()));
}
