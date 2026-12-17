//! Older VOX fixtures and a current project through a save, a reopen, a
//! second save, and a recovery copy. Each step must keep every object's
//! cells, place, rotation, name, visibility, script, and stack, the
//! palette, materials, bones, clips, markers, and the node graph; the second
//! save must repeat the first byte for byte. With every stack then removed
//! (the source kept), the editable sources must still agree.

use super::*;
use crate::remote::apply;
use serde_json::json;

fn open(path: &Path) -> Session {
    let mut doc = Session::new();
    doc.open_vox(path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    doc
}

/// A copy of a fixture in `dir`, under its own name, as a user's file.
fn fixture(dir: &Path, path: &str) -> PathBuf {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    let copy = dir.join(source.file_name().unwrap());
    fs::copy(&source, &copy).unwrap();
    copy
}

fn same(what: &str, left: &Session, right: &Session) {
    assert_eq!(
        left.round_trip_differences(right),
        Vec::<String>::new(),
        "{what}"
    );
}

fn write_copy(recovery: &mut Recovery, session: &mut Session) {
    recovery.due = Instant::now();
    recovery.tick(session).unwrap();
    while !recovery.writer.as_ref().unwrap().is_finished() {
        std::thread::sleep(Duration::from_millis(1));
    }
    recovery.tick(session).unwrap();
}

/// Remove every stack and keep its source.
fn sources(doc: &mut Session) -> usize {
    let stacked: Vec<usize> = (0..doc.objects.len())
        .filter(|&i| doc.objects[i].modifiers.is_some())
        .collect();
    for &i in &stacked {
        apply(
            doc,
            "modifiers.clear",
            &json!({"object": i, "keep": "source"}),
        )
        .unwrap();
    }
    stacked.len()
}

/// Save `first` (opened from `path`) over its file, reopen it, save again,
/// and recover a copy of the reopened document.
fn round_trip(mut first: Session, path: &Path) {
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    first.write_vox(path).unwrap();
    let saved = fs::read(path).unwrap();
    let mut second = open(path);
    assert!(
        second.load_warnings.is_empty(),
        "{name}: {:?}",
        second.load_warnings
    );
    same(&format!("{name}: reopened"), &first, &second);
    second.write_vox(path).unwrap();
    assert!(
        fs::read(path).unwrap() == saved,
        "{name}: the second save differs"
    );

    let root = path.with_file_name(format!("{name}-recovery"));
    second.mark_unsaved();
    let mut recovery = Recovery::at(&second, Some(root.clone()));
    write_copy(&mut recovery, &mut second);
    drop(recovery);
    let copies = offered(&root, MAX_DOCUMENTS, MAX_BYTES);
    assert_eq!(copies.len(), 1, "{name}");
    assert_eq!(copies[0].label, name);
    let mut recovered = Session::new();
    copies[0].restore(&mut recovered).unwrap();
    assert!(
        recovered.load_warnings.is_empty(),
        "{name}: {:?}",
        recovered.load_warnings
    );
    same(&format!("{name}: recovered"), &second, &recovered);

    let stacks = sources(&mut first);
    assert_eq!(sources(&mut second), stacks);
    assert_eq!(sources(&mut recovered), stacks);
    same(&format!("{name}: sources, reopened"), &first, &second);
    same(&format!("{name}: sources, recovered"), &second, &recovered);
}

#[test]
fn older_vox_fixtures_survive_save_reopen_and_recovery() {
    for fixture_path in [
        // MagicaVoxel's own file: groups, no Froxel chunks.
        "tests/fixtures/magicavoxel.vox",
        // Froxel files from before `MVOR`: `MVSC`, `MVMK`, and `MATL`.
        "tests/fixtures/examples/lily_pad.vox",
        "tests/fixtures/examples/gorge_wall.vox",
        "tests/fixtures/examples/stacked_blocks.vox",
        // A rig (`MVRG`) of 15 parts, before `MVOR`.
        "examples/frog.vox",
        // `MVMD` v1, before stacks were keyed by transform node.
        "tests/fixtures/mvmd/v1-unique.vox",
        "tests/fixtures/mvmd/v1-ambiguous.vox",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = fixture(dir.path(), fixture_path);
        round_trip(open(&path), &path);
    }
}

/// The frog with a clip, three objects of one name, a hidden one, a script,
/// a stack on each, and a turned instance whose stack leaves no voxel.
fn project(dir: &Path) -> Session {
    let mut doc = open(&fixture(dir, "examples/frog.vox"));
    let bone = doc.skeleton.bones[0].name.clone();
    apply(&mut doc, "clip.add", &json!({"name": "hop"})).unwrap();
    apply(
        &mut doc,
        "clip.keys",
        &json!({"name": "hop", "bone": bone, "keys": [
            {"time": 0.0, "rotation": [0.0, 0.0, 0.0, 1.0]},
            {"time": 0.5, "rotation": [0.0, 0.0, 0.3826834, 0.9238795], "translation": [0.0, 0.0, 2.0]}
        ]}),
    )
    .unwrap();
    let fill = crate::ops::by_tool("fill_box").unwrap().method;
    let stacks = [
        json!([{"type": "mirror", "axis": "x"}]),
        json!([{"type": "recolor", "from": 2, "to": 6}]),
        json!([
            {"type": "array", "count": 2, "offset": [0, 0, 9]},
            {"type": "noise", "amplitude": 1.5, "scale": 3, "seed": 3}
        ]),
    ];
    for (k, stack) in stacks.iter().enumerate() {
        let position = [40 + 20 * k as i32, 0, 0];
        apply(
            &mut doc,
            "object.add",
            &json!({"position": position, "name": "twin"}),
        )
        .unwrap();
        apply(
            &mut doc,
            fill,
            &json!({"min": [-3, -4, 0], "max": [4, 3, 5], "palette": 2}),
        )
        .unwrap();
        let i = doc.selected;
        apply(
            &mut doc,
            "modifiers.set",
            &json!({"object": i, "modifiers": stack}),
        )
        .unwrap();
    }
    let hidden = doc.selected;
    apply(
        &mut doc,
        "object.set",
        &json!({"index": hidden, "hidden": true}),
    )
    .unwrap();

    apply(
        &mut doc,
        "object.add",
        &json!({"position": [0, 40, 0], "name": "scripted"}),
    )
    .unwrap();
    let scripted = doc.selected;
    doc.set_script(scripted, "fill_box(0, 0, 0, 5, 2, 3, 4);")
        .unwrap();
    doc.regenerate_script(scripted).unwrap();
    apply(
        &mut doc,
        "modifiers.set",
        &json!({"object": scripted, "modifiers": [{"type": "mirror", "axis": "z"}]}),
    )
    .unwrap();

    // The frog's parts are not turned (a turn in Object mode is baked into
    // the cells), so take the instance MagicaVoxel's file turns, as a new
    // object, worn down to one voxel, under a bevel that leaves none.
    let spun = open(&fixture(dir, "tests/fixtures/magicavoxel.vox"))
        .objects
        .into_iter()
        .find(|o| o.name == "spun")
        .unwrap();
    assert_ne!(spun.rot, [[1, 0, 0], [0, 1, 0], [0, 0, 1]]);
    assert_ne!(spun.model_dims, (0, 0, 0));
    assert!(spun.cells.len() > 1);
    doc.checkpoint();
    doc.objects
        .push(crate::state::Volume { file: None, ..spun });
    doc.commit();
    let turned = doc.objects.len() - 1;
    apply(
        &mut doc,
        "object.set",
        &json!({"index": turned, "name": "turned"}),
    )
    .unwrap();
    let keep = *doc.objects[turned].cells.keys().min().unwrap();
    let rest: Vec<_> = doc.objects[turned]
        .cells
        .keys()
        .copied()
        .filter(|c| *c != keep)
        .collect();
    doc.checkpoint();
    for cell in rest {
        doc.objects[turned].cells.remove(&cell);
    }
    doc.commit();
    apply(
        &mut doc,
        "modifiers.set",
        &json!({"object": turned, "modifiers": [{"type": "bevel", "size": 1}]}),
    )
    .unwrap();
    assert!(doc.objects[turned].cells.is_empty());

    // A forest of linked pines: one turned in Object mode, one recolored.
    apply(
        &mut doc,
        "object.add",
        &json!({"position": [0, -40, 0], "name": "pine"}),
    )
    .unwrap();
    let pine = doc.selected;
    apply(
        &mut doc,
        fill,
        &json!({"min": [0, 0, 0], "max": [1, 2, 6], "palette": 3}),
    )
    .unwrap();
    apply(
        &mut doc,
        "object.instance",
        &json!({"object": pine, "positions": [[10, -40, 0], [20, -40, 0]]}),
    )
    .unwrap();
    let count = doc.objects.len();
    doc.select_object(count - 2);
    doc.object_selection = vec![count - 2];
    doc.rotate_object(crate::state::Axis::X, true);
    apply(
        &mut doc,
        "object.set_instance",
        &json!({"object": count - 1, "recolor": [{"from": 3, "to": 5}]}),
    )
    .unwrap();
    doc
}

#[test]
fn a_current_project_survives_save_reopen_and_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let mut doc = project(dir.path());
    let turned_rot = doc.objects.iter().find(|o| o.name == "turned").unwrap().rot;
    let path = dir.path().join("project.vox");
    doc.write_vox(&path).unwrap();
    let opened = open(&path);
    // What the project holds, as opened.
    assert_eq!(opened.clips.len(), 1);
    assert_eq!(opened.skeleton.bones.len(), doc.skeleton.bones.len());
    let named = |name: &str| -> Vec<usize> {
        (0..opened.objects.len())
            .filter(|&i| opened.objects[i].name == name)
            .collect()
    };
    assert_eq!(named("twin").len(), 3);
    let [turned] = named("turned")[..] else {
        panic!("turned")
    };
    let object = &opened.objects[turned];
    assert!(object.cells.is_empty());
    assert_eq!(object.rot, turned_rot);
    assert_eq!(object.modifiers.as_ref().unwrap().source.len(), 1);
    let [scripted] = named("scripted")[..] else {
        panic!("scripted")
    };
    assert!(!opened.objects[scripted].script.source.is_empty());
    let pines: Vec<_> = opened
        .objects
        .iter()
        .filter_map(|o| o.link.as_ref())
        .collect();
    assert_eq!(pines.len(), 3);
    assert!(pines.iter().all(|l| l.template.id == pines[0].template.id));
    round_trip(opened, &path);
}
