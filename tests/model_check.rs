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
            "Tree: 2 disconnected parts (0 separate details, 1 stray groups), voxels outside the largest: 1.",
            "Blank is empty.",
            "Ghost is hidden and was not checked.",
        ]
    );
    assert_eq!(
        findings[0].kind,
        Kind::Disconnected {
            parts: 2,
            details: 0,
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

/// A box of `n` cells a side from `at`, or only its shell.
fn block(at: Cell, n: i32, shell: bool) -> HashMap<Cell, u8> {
    let mut cells = HashMap::new();
    for x in 0..n {
        for y in 0..n {
            for z in 0..n {
                let edge = [x, y, z].iter().any(|&v| v == 0 || v == n - 1);
                if edge || !shell {
                    cells.insert((at.0 + x, at.1 + y, at.2 + z), 1);
                }
            }
        }
    }
    cells
}

fn findings_of(cells: HashMap<Cell, u8>, options: Options) -> Vec<Finding> {
    check(vec![(0, "Model".into(), false, cells.into())], options)
}

#[test]
fn cavities_tell_pockets_from_hollow_models_and_openings() {
    // A sealed hollow box: its interior is a quarter of the solid or more.
    let hollow = findings_of(block((0, 0, 0), 6, true), Options::default());
    assert_eq!(
        hollow[0].kind,
        Kind::Cavities {
            pockets: vec![],
            hollow: 1,
            hollow_cells: 64
        }
    );
    assert!(hollow[0].text().contains("likely intentional"));
    // The same box open at the top is a cup: no finding.
    let mut cup = block((0, 0, 0), 6, true);
    for x in 1..5 {
        for y in 1..5 {
            cup.remove(&(x, y, 5));
        }
    }
    assert!(findings_of(cup, Options::default()).is_empty());
    // A bubble in a solid block is a pocket; a corner-only gap stays sealed.
    let mut solid = block((0, 0, 0), 5, false);
    solid.remove(&(2, 2, 2));
    solid.remove(&(3, 3, 3));
    solid.remove(&(4, 4, 4));
    let found = findings_of(solid.clone(), Options::default());
    let Kind::Cavities {
        pockets, hollow, ..
    } = &found[0].kind
    else {
        panic!("{found:?}")
    };
    assert_eq!(
        (pockets.clone(), *hollow),
        (vec![vec![(2, 2, 2)], vec![(3, 3, 3)]], 0)
    );
    // Selecting it picks the walls, not the empty cells.
    let walls = found[0].picks(&solid);
    assert_eq!(walls.len(), 12);
    assert!(walls.iter().all(|c| solid.contains_key(c)));
}

#[test]
fn disconnected_parts_separate_details_from_stray_voxels() {
    let mut cells = block((0, 0, 0), 3, false);
    cells.extend(block((10, 0, 0), 2, false));
    cells.insert((20, 0, 0), 2);
    let found = findings_of(cells, Options::default());
    let Kind::Disconnected {
        parts,
        details,
        stray,
    } = &found[0].kind
    else {
        panic!("{found:?}")
    };
    assert_eq!((*parts, *details, stray.len()), (3, 1, 9));
}

#[test]
fn symmetry_is_compared_only_on_request() {
    let mut cells = block((0, 0, 0), 3, false);
    cells.insert((3, 0, 0), 1);
    cells.insert((1, 1, 1), 2);
    assert!(findings_of(cells.clone(), Options::default()).is_empty());
    let x = Options { symmetry: Some(0) };
    let found = findings_of(cells.clone(), x);
    let Kind::Asymmetric {
        axis,
        unmatched,
        recolored,
    } = &found[0].kind
    else {
        panic!("{found:?}")
    };
    // Across x = 1.5 the extra cell mirrors (0, 0, 0); the rest of the x = 0
    // face has nothing at x = 3.
    assert_eq!(*axis, 0);
    assert!(!unmatched.contains(&(3, 0, 0)) && !unmatched.contains(&(0, 0, 0)));
    assert!(unmatched.contains(&(0, 1, 0)));
    assert_eq!(unmatched.len(), 8);
    assert_eq!(*recolored, 1);
    assert!(found[0].text().contains("across X"));
    let sym = block((0, 0, 0), 3, false);
    for axis in 0..3 {
        assert!(findings_of(
            sym.clone(),
            Options {
                symmetry: Some(axis)
            }
        )
        .is_empty());
    }
}

#[test]
fn sparse_objects_are_refused_instead_of_filling_memory() {
    let cells = HashMap::from([((0, 0, 0), 1), ((600, 600, 600), 1)]);
    let found = findings_of(cells, Options::default());
    assert!(found
        .iter()
        .any(|f| matches!(&f.kind, Kind::Failed(e) if e.contains("too large"))));
    // Cells far apart along one axis only stay cheap and are checked.
    let line = HashMap::from([((-1000, 0, 0), 1), ((1000, 0, 0), 1)]);
    assert!(cavities(&line).is_ok());
}

fn checked(cells: HashMap<Cell, u8>) -> Session {
    let mut doc = Session::new();
    doc.objects[0].cells = cells.into();
    doc.start_model_check().unwrap();
    wait(&mut doc);
    doc
}

fn islands() -> HashMap<Cell, u8> {
    let mut cells = block((0, 0, 0), 3, false);
    cells.extend(block((10, 0, 0), 2, false));
    cells.insert((20, 0, 0), 2);
    cells.insert((22, 0, 0), 2);
    cells
}

#[test]
fn removing_stray_voxels_keeps_details_and_is_one_undo_step() {
    let mut doc = checked(islands());
    let finding = &doc.model_check.findings.as_ref().unwrap()[0];
    assert_eq!(
        finding.repairs(),
        [Repair::RemoveStray, Repair::KeepLargest]
    );
    let before = doc.objects[0].cells.clone();
    let undo = doc.can_undo();
    let preview = doc.preview_repair(0, Repair::RemoveStray).unwrap();
    assert_eq!(preview.remove, [(20, 0, 0), (22, 0, 0)]);
    assert_eq!(preview.text(), "Remove stray voxels: removes 2 voxels.");
    // A preview only picks.
    assert!(doc.objects[0].cells == before && doc.can_undo() == undo);
    assert_eq!(doc.picked.len(), 2);
    assert_eq!(doc.apply_repair().unwrap(), 2);
    assert_eq!(doc.objects[0].cells.len(), before.len() - 2);
    assert!(doc.objects[0].cells.contains_key(&(10, 0, 0)));
    assert!(doc.picked.is_empty() && doc.model_check.stale(&doc.objects));
    doc.undo();
    assert!(doc.objects[0].cells == before);
    // Undo makes the check current again, so Keep largest previews at once.
    let all = doc.preview_repair(0, Repair::KeepLargest).unwrap();
    assert_eq!(all.remove.len(), 10);
}

#[test]
fn filling_pockets_uses_the_wall_colour_and_clears_the_cavity() {
    let mut cells = block((0, 0, 0), 5, false);
    cells.remove(&(2, 2, 2));
    for n in [(1, 2, 2), (3, 2, 2), (2, 1, 2), (2, 3, 2)] {
        cells.insert(n, 7);
    }
    let mut doc = checked(cells.clone());
    let index = doc
        .model_check
        .findings
        .as_ref()
        .unwrap()
        .iter()
        .position(|f| f.repairs() == [Repair::FillPockets])
        .unwrap();
    let preview = doc.preview_repair(index, Repair::FillPockets).unwrap();
    assert_eq!(preview.fill, [((2, 2, 2), 7)]);
    assert_eq!(preview.text(), "Fill pockets: fills 1 cells.");
    assert!(doc.picked.len() == 6 && doc.objects[0].cells == cells);
    doc.apply_repair().unwrap();
    assert_eq!(doc.objects[0].cells.get(&(2, 2, 2)), Some(&7));
    doc.start_model_check().unwrap();
    wait(&mut doc);
    assert_eq!(doc.model_check.findings, Some(Vec::new()));
    doc.undo();
    assert!(doc.objects[0].cells == cells);
}

#[test]
fn cancel_stale_scenes_and_failures_leave_the_model_alone() {
    let mut doc = checked(islands());
    let original = doc.objects[0].cells.clone();
    doc.preview_repair(0, Repair::KeepLargest).unwrap();
    doc.cancel_repair();
    assert!(doc.model_check.preview.is_none() && doc.picked.is_empty());
    assert!(doc.apply_repair().is_err());
    assert!(doc.objects[0].cells == original);
    assert!(doc.preview_repair(0, Repair::FillPockets).is_err());

    // An edit after the preview refuses the repair.
    doc.preview_repair(0, Repair::RemoveStray).unwrap();
    doc.begin_edit();
    doc.objects[0].cells.insert((30, 0, 0), 1);
    doc.end_edit();
    let edited = doc.objects[0].cells.clone();
    assert!(doc.apply_repair().unwrap_err().contains("Check again"));
    assert!(doc.objects[0].cells == edited);

    // A repair that fails halfway is rolled back with no undo step.
    let mut doc = checked(islands());
    let mut preview = doc.preview_repair(0, Repair::RemoveStray).unwrap();
    preview.fill = vec![((0, 0, 0), 3)];
    doc.model_check.preview = Some(preview);
    let undo = doc.can_undo();
    assert!(doc.apply_repair().unwrap_err().contains("already solid"));
    assert!(doc.objects[0].cells == original && doc.can_undo() == undo);
}

#[test]
fn mcp_checks_and_repairs_with_a_dry_run_first() {
    use serde_json::json;
    let mut doc = Session::new();
    doc.objects[0].name = "Rock".into();
    doc.objects[0].cells = islands().into();
    let report = crate::remote::apply(&mut doc, "model.check", &json!({})).unwrap();
    assert_eq!(report["count"], 1);
    let finding = &report["findings"][0];
    assert_eq!(finding["kind"], "disconnected");
    assert_eq!(finding["parts"], 4);
    assert_eq!(finding["details"], 1);
    assert_eq!(finding["strayVoxels"], 10);
    assert_eq!(finding["repairs"], json!(["remove_stray", "keep_largest"]));
    let before = doc.objects[0].cells.clone();
    let undo = doc.can_undo();
    let dry = crate::remote::apply(
        &mut doc,
        "model.repair",
        &json!({"repair": "remove_stray", "dryRun": true}),
    )
    .unwrap();
    assert_eq!(dry["removed"], 2);
    assert_eq!(dry["applied"], false);
    assert!(doc.objects[0].cells == before && doc.can_undo() == undo);
    let done = crate::remote::apply(
        &mut doc,
        "model.repair",
        &json!({"repair": "remove_stray", "object": "Rock"}),
    )
    .unwrap();
    assert_eq!(done["text"], "Remove stray voxels: removes 2 voxels.");
    assert_eq!(done["voxels"], before.len() - 2);
    // Fixed: the same repair now changes nothing, adds no undo step, and
    // says why.
    let undo_steps = doc.undo.len();
    let again =
        crate::remote::apply(&mut doc, "model.repair", &json!({"repair": "remove_stray"})).unwrap();
    assert_eq!(again["applied"], false);
    assert_eq!(again["finding"], serde_json::Value::Null);
    assert!(
        again["text"].as_str().unwrap().starts_with(
            "Nothing to repair with remove_stray. Rock: 2 disconnected parts (1 separate details, 0 stray groups)"
        ),
        "{again}"
    );
    assert_eq!(doc.undo.len(), undo_steps);
    doc.undo();
    assert!(doc.objects[0].cells == before);
    let err =
        crate::remote::apply(&mut doc, "model.repair", &json!({"repair": "glue"})).unwrap_err();
    assert!(
        err.contains("remove_stray, keep_largest, or fill_pockets"),
        "{err}"
    );
    let sym = crate::remote::apply(&mut doc, "model.check", &json!({"symmetry": "x"})).unwrap();
    assert!(sym["findings"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["kind"] == "asymmetric"));
}

#[test]
fn a_script_repairs_the_object_it_writes() {
    let mut doc = Session::new();
    doc.replace_empty();
    doc.set_script(
        0,
        r#"fill_box(0, 0, 0, 2, 2, 2, 1);
fill_box(9, 0, 0, 9, 0, 0, 2);
let found = check_model();
if found.len() != 1 || found[0].kind != "disconnected" { throw "check: " + found; }
let plan = repair_model("remove_stray", #{ dryRun: true });
if plan.applied || plan.removed != 1 { throw "dry: " + plan; }
repair_model("remove_stray");"#,
    )
    .unwrap();
    doc.regenerate_script(0).unwrap();
    assert_eq!(doc.objects[0].cells.len(), 27);
    assert!(doc.objects[0].cells.values().all(|&slot| slot == 1));
    assert!(!doc.objects[0].cells.contains_key(&(9, 0, 0)));
}
