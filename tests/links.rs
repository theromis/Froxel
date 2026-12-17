//! Linked instances (`state/links.rs`, `vox/links.rs`, MCP
//! `instance_object` and the rest): one tree edited across a forest, undo,
//! overrides, make independent, and the `.vox` round trip.

use std::collections::HashMap;

use serde_json::json;

use crate::remote::apply;
use crate::state::{Axis, Cell, Session};

/// A small tree: a trunk of slot 1 and a crown of slot 2.
fn tree() -> HashMap<Cell, u8> {
    let mut cells = HashMap::new();
    for z in 0..3 {
        cells.insert((0, 0, z), 1);
    }
    for x in -1..=1 {
        for y in -1..=1 {
            cells.insert((x, y, 3), 2);
        }
    }
    cells.insert((1, 0, 4), 2);
    cells
}

/// A document with the tree as object 0 and two linked copies.
fn forest() -> Session {
    let mut doc = Session::new();
    doc.objects[0].name = "Tree".into();
    doc.objects[0].cells = tree().into();
    let reply = apply(
        &mut doc,
        "object.instance",
        &json!({"object": 0, "positions": [[10, 0, 0], [20, 5, 0]]}),
    )
    .unwrap();
    assert_eq!(reply["created"].as_array().unwrap().len(), 2, "{reply}");
    assert_eq!(reply["instances"], json!(["Tree", "Tree 2", "Tree 3"]));
    doc
}

fn world(doc: &Session, index: usize) -> HashMap<Cell, u8> {
    let o = &doc.objects[index];
    o.cells
        .iter()
        .map(|(c, s)| {
            (
                (
                    c.0 + o.translation.0,
                    c.1 + o.translation.1,
                    c.2 + o.translation.2,
                ),
                *s,
            )
        })
        .collect()
}

fn shifted(cells: &HashMap<Cell, u8>, by: Cell) -> HashMap<Cell, u8> {
    cells
        .iter()
        .map(|(c, s)| ((c.0 + by.0, c.1 + by.1, c.2 + by.2), *s))
        .collect()
}

#[test]
fn editing_one_tree_changes_the_forest_in_one_undo_step() {
    let mut doc = forest();
    let steps = doc.undo_mark();
    // An ordinary MCP edit of the second copy.
    apply(&mut doc, "object.set_active", &json!({"index": 2})).unwrap();
    apply(
        &mut doc,
        "voxel.set",
        &json!({"x": 0, "y": 0, "z": 5, "palette": 3}),
    )
    .unwrap();
    assert_eq!(doc.undo_mark(), steps + 1);
    let mut grown = tree();
    grown.insert((0, 0, 5), 3);
    for (index, place) in [(0, (0, 0, 0)), (1, (10, 0, 0)), (2, (20, 5, 0))] {
        assert_eq!(world(&doc, index), shifted(&grown, place), "object {index}");
    }
    // The forest shares one map: drawing it again costs nothing per tree.
    assert!(doc.objects[0].cells.same(&doc.objects[1].cells));
    doc.undo();
    for (index, place) in [(0, (0, 0, 0)), (1, (10, 0, 0)), (2, (20, 5, 0))] {
        assert_eq!(world(&doc, index), shifted(&tree(), place), "undo {index}");
    }
    doc.redo();
    assert_eq!(world(&doc, 1), shifted(&grown, (10, 0, 0)));
    // Removing a voxel goes to every tree too.
    apply(&mut doc, "object.set_active", &json!({"index": 0})).unwrap();
    apply(
        &mut doc,
        "voxel.set",
        &json!({"x": 1, "y": 0, "z": 4, "palette": 0}),
    )
    .unwrap();
    assert!(!doc.objects[2].cells.contains_key(&(1, 0, 4)));
}

#[test]
fn a_turned_instance_keeps_its_pose_and_edits_go_to_template_space() {
    let mut doc = forest();
    doc.select_object(1);
    doc.object_selection = vec![1];
    doc.rotate_object(Axis::Z, true);
    // The turn is the instance's own: the others and the template stay.
    assert_eq!(world(&doc, 0), tree());
    assert_eq!(world(&doc, 2), shifted(&tree(), (20, 5, 0)));
    let link = doc.objects[1].link.clone().unwrap();
    assert_ne!(link.rot, [[1, 0, 0], [0, 1, 0], [0, 0, 1]]);
    assert_eq!(link.template.cells, tree());
    assert_eq!(link.materialize(), *doc.objects[1].cells);
    // The crown's tip (1, 0, 4) points another way in the turned tree.
    let tip = doc.objects[1]
        .cells
        .iter()
        .find(|(c, _)| c.2 == 4)
        .map(|(c, _)| *c)
        .unwrap();
    assert_ne!((tip.0 - link.offset.0, tip.1 - link.offset.1), (1, 0));
    // Painting the turned tip paints the tip of every tree.
    doc.checkpoint();
    doc.objects[1].cells.insert(tip, 5);
    doc.commit();
    assert_eq!(doc.objects[0].cells.get(&(1, 0, 4)), Some(&5));
    assert_eq!(doc.objects[2].cells.get(&(1, 0, 4)), Some(&5));
    assert_eq!(doc.objects[1].cells.get(&tip), Some(&5));
}

#[test]
fn recolor_is_an_override_of_one_instance() {
    let mut doc = forest();
    let reply = apply(
        &mut doc,
        "object.set_instance",
        &json!({"object": "Tree 2", "recolor": [{"from": 2, "to": 7}]}),
    )
    .unwrap();
    assert_eq!(reply["recolor"], json!([{"from": 2, "to": 7}]));
    assert_eq!(doc.objects[1].cells.get(&(0, 0, 3)), Some(&7));
    assert_eq!(doc.objects[0].cells.get(&(0, 0, 3)), Some(&2));
    // A crown voxel added in the autumn tree is a slot 2 voxel of the
    // template, so the green trees get it green.
    doc.checkpoint();
    doc.objects[1].cells.insert((0, 1, 4), 7);
    doc.commit();
    assert_eq!(doc.objects[0].cells.get(&(0, 1, 4)), Some(&2));
    assert_eq!(doc.objects[1].cells.get(&(0, 1, 4)), Some(&7));
    // Renaming the template shows in every instance.
    apply(
        &mut doc,
        "object.set_instance",
        &json!({"object": 2, "templateName": "Oak"}),
    )
    .unwrap();
    let listed = apply(&mut doc, "object.templates", &json!({})).unwrap();
    assert_eq!(listed["templates"][0]["name"], "Oak");
    assert_eq!(
        listed["templates"][0]["instances"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    // Bad pairs change nothing.
    for bad in [
        json!({"object": 1, "recolor": [{"from": 0, "to": 2}]}),
        json!({"object": 1, "recolor": [{"from": 2, "to": 3}, {"from": 2, "to": 4}]}),
        json!({"object": 1, "recolor": [{"from": 2, "to": 3, "extra": 1}]}),
        json!({"object": 1}),
    ] {
        assert!(
            apply(&mut doc, "object.set_instance", &bad).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn make_independent_keeps_the_voxels_and_stops_following() {
    let mut doc = forest();
    let reply = apply(&mut doc, "object.make_independent", &json!({"object": 1})).unwrap();
    assert_eq!(reply["changed"], true);
    assert_eq!(reply["template"], json!(null));
    assert_eq!(world(&doc, 1), shifted(&tree(), (10, 0, 0)));
    doc.checkpoint();
    doc.objects[0].cells.insert((0, 0, 9), 4);
    doc.commit();
    assert!(doc.objects[2].cells.contains_key(&(0, 0, 9)));
    assert!(!doc.objects[1].cells.contains_key(&(0, 0, 9)));
    // A second call changes nothing; undo links it again.
    let again = apply(&mut doc, "object.make_independent", &json!({"object": 1})).unwrap();
    assert_eq!(again["changed"], false);
    doc.undo();
    doc.undo();
    assert!(doc.objects[1].link.is_some());
    assert!(!doc.objects[0].cells.contains_key(&(0, 0, 9)));
}

#[test]
fn linking_is_refused_for_stacks_and_empty_objects() {
    let mut doc = Session::new();
    doc.objects[0].cells = tree().into();
    apply(
        &mut doc,
        "modifiers.set",
        &json!({"modifiers": [{"type": "mirror"}]}),
    )
    .unwrap();
    let error = apply(
        &mut doc,
        "object.instance",
        &json!({"positions": [[5, 0, 0]]}),
    )
    .unwrap_err();
    assert!(error.contains("modifier stack"), "{error}");
    let mut doc = forest();
    let error = apply(
        &mut doc,
        "modifiers.set",
        &json!({"object": 1, "modifiers": [{"type": "mirror"}]}),
    )
    .unwrap_err();
    assert!(error.contains("linked instance"), "{error}");
    for bad in [
        json!({"positions": []}),
        json!({"positions": [[1, 2]]}),
        json!({"positions": [[5000, 0, 0]]}),
    ] {
        assert!(apply(&mut doc, "object.instance", &bad).is_err(), "{bad}");
    }
    assert_eq!(doc.objects.len(), 3);
}

fn reopen(doc: &Session) -> Session {
    let bytes = doc.vox_bytes().unwrap();
    let mut back = Session::new();
    back.import_bytes(&bytes).unwrap();
    back
}

#[test]
fn a_forest_reopens_offline_with_its_links_and_overrides() {
    let mut doc = forest();
    doc.select_object(2);
    doc.object_selection = vec![2];
    doc.rotate_object(Axis::Z, false);
    apply(
        &mut doc,
        "object.set_instance",
        &json!({"object": 1, "recolor": [{"from": 1, "to": 9}]}),
    )
    .unwrap();
    let id = doc.objects[0].link.as_ref().unwrap().template.id.clone();
    let mut back = reopen(&doc);
    assert!(back.load_warnings.is_empty(), "{:?}", back.load_warnings);
    // A second load of the save is the first, links included.
    let again = reopen(&back);
    assert!(
        back.round_trip_differences(&again).is_empty(),
        "{:?}",
        back.round_trip_differences(&again)
    );
    for index in 0..3 {
        assert_eq!(world(&back, index), world(&doc, index), "object {index}");
        let link = back.objects[index].link.as_ref().unwrap();
        assert_eq!(link.template.id, id);
    }
    // The save is a fixpoint.
    assert_eq!(
        back.vox_bytes().unwrap(),
        reopen(&back).vox_bytes().unwrap()
    );
    // The reopened forest still moves together.
    back.checkpoint();
    back.objects[0].cells.insert((0, 0, 7), 3);
    back.commit();
    // Object 1 stands 10 cells along x with its trunk shown as slot 9.
    let expected: HashMap<Cell, u8> = shifted(&world(&back, 0), (10, 0, 0))
        .into_iter()
        .map(|(c, s)| (c, if s == 1 { 9 } else { s }))
        .collect();
    assert_eq!(world(&back, 1), expected);
    assert_eq!(world(&back, 1).values().filter(|s| **s == 3).count(), 1);
    let turned = back.objects[2].link.clone().unwrap();
    assert_eq!(turned.materialize(), *back.objects[2].cells);
    assert_eq!(back.objects[2].cells.len(), tree().len() + 1);
}

/// Remove top-level chunks from a `.vox`, as another editor would write it.
fn without_chunks(file: &[u8], ids: &[&[u8; 4]]) -> Vec<u8> {
    let mut out = file[..20].to_vec();
    let mut at = 20;
    while at < file.len() {
        let content = u32::from_le_bytes(file[at + 4..at + 8].try_into().unwrap()) as usize;
        let children = u32::from_le_bytes(file[at + 8..at + 12].try_into().unwrap()) as usize;
        let end = at + 12 + content + children;
        if !ids.iter().any(|id| file[at..at + 4] == id[..]) {
            out.extend_from_slice(&file[at..end]);
        }
        at = end;
    }
    let length = (out.len() - 20) as u32;
    out[16..20].copy_from_slice(&length.to_le_bytes());
    out
}

#[test]
fn readers_without_froxel_chunks_see_every_placement() {
    let doc = forest();
    let plain = without_chunks(&doc.vox_bytes().unwrap(), &[b"MVLK", b"MVOR"]);
    let mut back = Session::new();
    back.import_bytes(&plain).unwrap();
    assert_eq!(back.objects.len(), 3);
    let total: usize = back.objects.iter().map(|o| o.cells.len()).sum();
    assert_eq!(total, 3 * tree().len());
    assert!(back.objects.iter().all(|o| o.link.is_none()));
}

#[test]
fn a_missing_template_is_rebuilt_from_the_instance() {
    let doc = forest();
    let id = doc.objects[0].link.as_ref().unwrap().template.id.clone();
    let mut bytes = doc.vox_bytes().unwrap();
    // The template table comes first in MVLK: rename its entry so the
    // instances name a template the file does not hold.
    let chunk = bytes.windows(4).position(|w| w == b"MVLK").unwrap();
    let at = chunk
        + bytes[chunk..]
            .windows(id.len())
            .position(|w| w == id.as_bytes())
            .unwrap();
    bytes[at] = b'X';
    let mut back = Session::new();
    back.import_bytes(&bytes).unwrap();
    assert!(
        back.load_warnings.iter().any(|w| w.contains("missing")),
        "{:?}",
        back.load_warnings
    );
    for index in 0..3 {
        assert_eq!(world(&back, index), world(&doc, index));
        assert_eq!(back.objects[index].link.as_ref().unwrap().template.id, id);
    }
    back.checkpoint();
    back.objects[2].cells.insert((0, 0, 8), 4);
    back.commit();
    assert_eq!(back.objects[0].cells.get(&(0, 0, 8)), Some(&4));
}

#[test]
fn an_instance_edited_elsewhere_opens_independent() {
    let mut doc = forest();
    // What another program would save: one instance's voxels changed and
    // the link record left as it was.
    doc.objects[1].cells.insert((0, 0, 6), 4);
    let mut back = reopen(&doc);
    assert!(
        back.load_warnings.iter().any(|w| w.contains("Tree 2")),
        "{:?}",
        back.load_warnings
    );
    assert!(back.objects[1].link.is_none());
    assert!(back.objects[0].link.is_some() && back.objects[2].link.is_some());
    assert!(world(&back, 1).contains_key(&(10, 0, 6)));
    back.checkpoint();
    let t = back.objects[0].translation;
    back.objects[0].cells.insert((-t.0, -t.1, 7 - t.2), 4);
    back.commit();
    assert!(world(&back, 2).contains_key(&(20, 5, 7)));
    assert!(!world(&back, 1).contains_key(&(10, 0, 7)));
}

#[test]
fn an_emptied_template_keeps_its_instances_in_the_file() {
    let mut doc = forest();
    doc.checkpoint();
    doc.objects[0].cells.clear();
    doc.commit();
    assert!(doc.objects.iter().all(|o| o.cells.is_empty()));
    let mut back = reopen(&doc);
    assert_eq!(back.objects.len(), 3);
    assert!(back.objects.iter().all(|o| o.link.is_some()));
    back.checkpoint();
    back.objects[1].cells.insert((0, 0, 0), 2);
    back.commit();
    assert_eq!(back.objects[2].cells.len(), 1);
}

#[test]
fn a_script_places_instances_and_its_reruns_change_every_one() {
    let mut doc = Session::new();
    doc.set_script(
        0,
        "let h = param_int(\"h\", 3, 1, 9);\n\
         for z in 0..h { set(0, 0, z, 1); }\n\
         if !has_object(\"Tree 2\") { instance_object([[8, 0, 0], [16, 0, 0]]); }",
    )
    .unwrap();
    doc.regenerate_script(0).unwrap();
    assert_eq!(doc.objects.len(), 3);
    assert!(doc.objects.iter().all(|o| o.cells.len() == 3));
    // A new parameter reruns the script into the template's object: the
    // other trees grow with it, and no new copies are placed.
    doc.write_script_int(0, "h", 6);
    doc.regenerate_script(0).unwrap();
    assert_eq!(doc.objects.len(), 3);
    assert!(doc.objects.iter().all(|o| o.cells.len() == 6));
    doc.undo();
    assert!(doc.objects.iter().all(|o| o.cells.len() == 3));
}

/// A large forest: placement, one edit across every tree, its undo, a save,
/// and a reopen, with the time each takes (`--nocapture` prints them; the
/// numbers are in `docs/research/scenes-080-progress.md`). Trees in the
/// same pose share one voxel map before and after the edit.
#[test]
fn a_large_forest_shares_one_map_and_edits_in_one_step() {
    use std::time::Instant;
    let trees = 1000;
    let mut doc = Session::new();
    doc.objects[0].name = "Oak".into();
    let mut crown = HashMap::new();
    for x in -6i32..=6 {
        for y in -6i32..=6 {
            for z in 0i32..=8 {
                if x * x + y * y + (z - 4) * (z - 4) * 2 <= 40 {
                    crown.insert((x, y, z + 6), 2u8);
                }
            }
        }
    }
    for z in 0..6 {
        crown.insert((0, 0, z), 1);
    }
    let voxels = crown.len();
    doc.objects[0].cells = crown.into();
    let positions: Vec<_> = (1..trees)
        .map(|i| [(i % 40) as i32 * 16, (i / 40) as i32 * 16, 0])
        .collect();
    let started = Instant::now();
    apply(
        &mut doc,
        "object.instance",
        &json!({"object": 0, "positions": positions}),
    )
    .unwrap();
    let place = started.elapsed();
    assert_eq!(doc.objects.len(), trees);
    let distinct = |doc: &Session| {
        let mut maps: Vec<usize> = Vec::new();
        for (i, o) in doc.objects.iter().enumerate() {
            if !maps.iter().any(|&m| doc.objects[m].cells.same(&o.cells)) {
                maps.push(i);
            }
        }
        maps.len()
    };
    assert_eq!(distinct(&doc), 1);

    let started = Instant::now();
    doc.select_object(500);
    doc.checkpoint();
    doc.objects[500].cells.insert((0, 0, 20), 3);
    doc.commit();
    let edit = started.elapsed();
    assert!(doc
        .objects
        .iter()
        .all(|o| o.cells.get(&(0, 0, 20)) == Some(&3)));
    assert_eq!(distinct(&doc), 1);

    let started = Instant::now();
    doc.undo();
    let undo = started.elapsed();
    assert!(doc
        .objects
        .iter()
        .all(|o| !o.cells.contains_key(&(0, 0, 20))));

    let started = Instant::now();
    let bytes = doc.vox_bytes().unwrap();
    let save = started.elapsed();
    let started = Instant::now();
    let mut back = Session::new();
    back.import_bytes(&bytes).unwrap();
    let open = started.elapsed();
    assert_eq!(back.objects.len(), trees);
    assert!(back.load_warnings.is_empty(), "{:?}", back.load_warnings);
    assert!(back.objects.iter().all(|o| o.link.is_some()));
    // The reopened forest shares one map too.
    assert_eq!(distinct(&back), 1);
    eprintln!(
        "forest of {trees} trees x {voxels} voxels: place {place:?}, edit {edit:?}, \
         undo {undo:?}, save {save:?} ({} KiB), open {open:?}, maps after open {}",
        bytes.len() / 1024,
        distinct(&back)
    );
}

#[test]
fn inspect_names_each_objects_template() {
    let mut doc = forest();
    let reply = apply(&mut doc, "document.inspect", &json!({})).unwrap();
    let id = doc.objects[0].link.as_ref().unwrap().template.id.clone();
    for object in reply["objects"].as_array().unwrap() {
        assert_eq!(object["template"]["id"], json!(id));
    }
}

#[test]
fn a_live_brush_stroke_updates_copies_and_cancels_or_commits_as_one() {
    use crate::state::tabletop::Phase;
    use glam::Vec3;
    let mut doc = forest();
    let mark = doc.undo_mark();
    let ray = (Vec3::new(0.5, 0.5, 12.0), -Vec3::Z);
    for cancel in [true, false] {
        doc.tabletop_pointer(Phase::Press, ray);
        assert_ne!(*doc.objects[0].cells, tree());
        assert_eq!(*doc.objects[0].cells, *doc.objects[1].cells);
        assert_eq!(doc.undo_mark(), mark);
        if cancel {
            doc.cancel_stroke();
        } else {
            doc.tabletop_pointer(Phase::Finish, ray);
            assert_eq!(doc.undo_mark(), mark + 1);
            doc.undo();
        }
        for object in &doc.objects {
            assert_eq!(*object.cells, tree());
            assert_eq!(object.link.as_ref().unwrap().template.cells, tree());
        }
    }
}
