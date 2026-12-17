use super::*;
use crate::remote::apply;

fn doc() -> Session {
    let mut doc = Session::new();
    doc.objects[0].name = "Wing".into();
    doc.objects[0].cells = [((0, 0, 0), 1), ((1, 0, 0), 2), ((1, 1, 0), 1)]
        .into_iter()
        .collect();
    doc
}

fn args() -> Value {
    json!({
        "object": "Wing",
        "modifiers": [
            {"type": "mirror", "axis": "x"},
            {"type": "recolor", "from": 1, "to": 4, "enabled": false},
            {"type": "mirror", "axis": "z", "at": 3}
        ]
    })
}

fn sorted(doc: &Session, i: usize) -> Vec<((i32, i32, i32), u8)> {
    let mut list: Vec<_> = doc.objects[i].cells.iter().map(|(c, s)| (*c, *s)).collect();
    list.sort();
    list
}

#[test]
fn set_get_and_clear_round_trip_through_one_shape() {
    let mut doc = doc();
    let source = sorted(&doc, 0);
    let set = apply(&mut doc, "modifiers.set", &args()).unwrap();
    assert_eq!(set["voxels"], 12);
    assert_eq!(set["sourceVoxels"], 3);
    let got = apply(&mut doc, "modifiers.get", &json!({})).unwrap();
    assert_eq!(got, set);
    // What get replies is what set takes.
    let again = apply(&mut doc, "modifiers.set", &got["modifiers"]).unwrap();
    assert_eq!(again, set);
    // One call is one undo step, even the first, which adds the stack.
    doc.undo();
    doc.undo();
    assert!(doc.objects[0].modifiers.is_none() && sorted(&doc, 0) == source);
    doc.redo();
    let cleared = apply(&mut doc, "modifiers.clear", &json!({"keep": "source"})).unwrap();
    assert_eq!(
        (cleared["voxels"].clone(), cleared["modifiers"].clone()),
        (json!(3), Value::Null)
    );
    doc.undo();
    let baked = apply(&mut doc, "modifiers.clear", &json!({})).unwrap();
    assert_eq!(baked["voxels"], 12);
    assert!(doc.objects[0].modifiers.is_none());
}

#[test]
fn bad_modifiers_are_refused_without_changes() {
    let mut doc = doc();
    for bad in [
        json!({"modifiers": [{"type": "spin"}]}),
        json!({"modifiers": [{"type": "recolor", "from": 0, "to": 2}]}),
        json!({"modifiers": [{"type": "mirror", "axis": "w"}]}),
        json!({"modifiers": [{"type": "mirror", "at": 900}]}),
        json!({"modifiers": "mirror"}),
        json!({"object": "Nope", "modifiers": []}),
    ] {
        assert!(apply(&mut doc, "modifiers.set", &bad).is_err(), "{bad}");
        assert!(
            doc.objects[0].modifiers.is_none() && !doc.can_undo(),
            "{bad}"
        );
    }
    assert!(apply(&mut doc, "modifiers.clear", &json!({})).is_err());
    assert!(apply(&mut doc, "modifiers.clear", &json!({"keep": "both"})).is_err());
}

#[test]
fn a_recipe_batch_applies_modifiers_like_any_step() {
    let mut direct = doc();
    apply(&mut direct, "modifiers.set", &args()).unwrap();
    let mut doc = doc();
    apply(
        &mut doc,
        "voxel.batch",
        &json!({"operations": [{"tool": "set_modifiers", "arguments": args()}]}),
    )
    .unwrap();
    assert_eq!(sorted(&doc, 0), sorted(&direct, 0));
}

#[test]
fn stacks_survive_save_reload_and_a_rebased_frame() {
    let mut doc = doc();
    // Cells away from the origin: XYZI stores them from the SIZE corner.
    doc.objects[0].cells = [((5, 6, 7), 1), ((6, 6, 7), 2)].into_iter().collect();
    apply(
        &mut doc,
        "modifiers.set",
        &json!({"modifiers": [{"type": "mirror", "axis": "x", "at": 5}, {"type": "recolor", "from": 2, "to": 3}]}),
    )
    .unwrap();
    let saved = sorted(&doc, 0);
    let world: Vec<_> = saved
        .iter()
        .map(|(c, s)| {
            let t = doc.objects[0].translation;
            ((c.0 + t.0, c.1 + t.1, c.2 + t.2), *s)
        })
        .collect();
    let mut loaded = Session::new();
    loaded.import_bytes(&doc.vox_bytes().unwrap()).unwrap();
    let o = &loaded.objects[0];
    let mut now: Vec<_> = o
        .cells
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
        .collect();
    now.sort();
    assert_eq!(now, world);
    assert!(!loaded.modifiers_edited(0));
    // Turning it off gives the source back, in the same world place.
    apply(
        &mut loaded,
        "modifiers.set",
        &json!({"enabled": false, "modifiers": [{"type": "mirror", "axis": "x", "at": 5}]}),
    )
    .unwrap();
    let o = &loaded.objects[0];
    let mut source: Vec<_> = o
        .cells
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
        .collect();
    source.sort();
    let t = doc.objects[0].translation;
    assert_eq!(
        source,
        [
            ((5 + t.0, 6 + t.1, 7 + t.2), 1),
            ((6 + t.0, 6 + t.1, 7 + t.2), 2)
        ]
    );
    // Saving again is a fixpoint.
    let mut twice = Session::new();
    twice.import_bytes(&loaded.vox_bytes().unwrap()).unwrap();
    assert_eq!(twice.vox_bytes().unwrap(), loaded.vox_bytes().unwrap());
}

#[test]
fn a_file_edited_elsewhere_loads_with_the_stack_waiting() {
    let mut doc = doc();
    apply(&mut doc, "modifiers.set", &args()).unwrap();
    // Edited by hand and saved: the stack loads but waits for bake/remove.
    doc.begin_edit();
    doc.objects[0].cells.insert((9, 9, 9), 5);
    doc.end_edit();
    let mut loaded = Session::new();
    loaded.import_bytes(&doc.vox_bytes().unwrap()).unwrap();
    assert!(loaded.modifiers_edited(0));
    assert!(
        loaded.objects[0].cells.contains_key(&(9, 9, 9)) || loaded.objects[0].cells.len() == 13
    );
    assert!(apply(&mut loaded, "modifiers.set", &args()).is_err());
    // A file without the chunk is plain voxels, as other readers see it.
    let plain = doc.vox_bytes().unwrap();
    assert!(plain.windows(4).any(|w| w == b"MVMD"));
}

#[test]
fn script_runs_feed_the_stack_and_scripts_can_set_it() {
    let mut doc = Session::new();
    doc.set_script(
        0,
        "let n = param_int(\"n\", 2, 1, 6);\n\
         set_slot(1, [200, 30, 30]);\n\
         for x in 0..n { set(x, 0, 0, 1); }\n\
         set_modifiers([#{type: \"mirror\", axis: \"y\"}]);",
    )
    .unwrap();
    doc.regenerate_script(0).unwrap();
    // The run wrote 2 voxels; the stack mirrored them on y.
    assert_eq!(doc.objects[0].cells.len(), 4);
    assert_eq!(doc.objects[0].modifiers.as_ref().unwrap().source.len(), 2);
    doc.write_script_int(0, "n", 5);
    doc.regenerate_script(0).unwrap();
    assert_eq!(doc.objects[0].cells.len(), 10);
    assert_eq!(doc.objects[0].modifiers.as_ref().unwrap().source.len(), 5);
    assert!(!doc.modifiers_edited(0));
    // One undo step per run.
    doc.undo();
    assert_eq!(doc.objects[0].cells.len(), 4);
}

#[test]
fn every_kind_round_trips_through_get_and_the_file() {
    let mut doc = doc();
    let all = json!({"modifiers": [
        {"type": "array", "count": 2, "offset": [0, 3, 0]},
        {"type": "smooth", "iterations": 2, "fillAt": 14, "removeAt": -1},
        {"type": "bevel", "size": 1, "enabled": false},
        {"type": "noise", "amplitude": 1.5, "scale": 6.5, "seed": 99},
        {"type": "recolor", "from": 2, "to": 5},
        {"type": "mirror", "axis": "y"}
    ]});
    let set = apply(&mut doc, "modifiers.set", &all).unwrap();
    let mut loaded = Session::new();
    loaded.import_bytes(&doc.vox_bytes().unwrap()).unwrap();
    let got = apply(&mut loaded, "modifiers.get", &json!({})).unwrap();
    assert_eq!(got["modifiers"], set["modifiers"]);
    assert_eq!(got["modifiers"]["modifiers"][3]["amplitude"], 1.5);
    assert_eq!(got["voxels"], set["voxels"]);
    assert!(!loaded.modifiers_edited(0));
    for bad in [
        json!({"type": "array", "count": 3}),
        json!({"type": "array", "count": 3, "offset": [1, 2]}),
        json!({"type": "noise", "scale": 0.5}),
        json!({"type": "smooth", "removeAt": 30}),
    ] {
        assert!(
            apply(&mut doc, "modifiers.set", &json!({"modifiers": [bad]})).is_err(),
            "{bad}"
        );
    }
}

/// An object's name, sorted cells, and stack.
type Owner = (String, Vec<((i32, i32, i32), u8)>, Value);

/// Each object's name, cells, and stack as `get_modifiers` gives it.
fn owners(doc: &mut Session) -> Vec<Owner> {
    (0..doc.objects.len())
        .map(|i| {
            let mut got = apply(doc, "modifiers.get", &json!({"object": i})).unwrap();
            got.as_object_mut().unwrap().remove("object");
            (doc.objects[i].name.clone(), sorted(doc, i), got)
        })
        .collect()
}

fn reload(doc: &Session) -> Session {
    let mut loaded = Session::new();
    loaded.import_bytes(&doc.vox_bytes().unwrap()).unwrap();
    loaded
}

/// Stacks on objects of one name stay with their owners through renames,
/// a duplicate, a removal with Undo and Redo, a fresh scene save and the
/// saves of its loaded graph after it.
#[test]
fn stacks_on_objects_of_one_name_keep_their_owners() {
    let mut doc = Session::new();
    doc.objects[0].name = "body".into();
    doc.objects[0].cells = (0..4).map(|x| ((x, 0, 0), 1u8)).collect();
    apply(&mut doc, "object.add", &json!({"position": [20, 0, 0]})).unwrap();
    doc.objects[1].name = "body".into();
    doc.objects[1].cells = (0..3)
        .flat_map(|x| (0..3).map(move |y| ((x, y, 0), 1u8)))
        .collect();
    apply(
        &mut doc,
        "modifiers.set",
        &json!({"object": 1, "modifiers": [{"type": "recolor", "from": 1, "to": 2}]}),
    )
    .unwrap();
    apply(
        &mut doc,
        "modifiers.set",
        &json!({"object": 0, "enabled": false, "modifiers": [{"type": "mirror", "axis": "y"}]}),
    )
    .unwrap();
    let want = owners(&mut doc);
    assert_eq!(want[0].2["modifiers"]["enabled"], false);
    let mut once = reload(&doc);
    assert_eq!(owners(&mut once), want, "a fresh scene save");
    let mut twice = reload(&once);
    assert_eq!(owners(&mut twice), want, "a save of the loaded graph");
    assert!(twice.load_warnings.is_empty(), "{:?}", twice.load_warnings);

    // A rename does not move a stack; neither does a third `body`, a copy
    // of the first with its stack.
    twice.selected = 0;
    twice.duplicate_object();
    let copy = twice.selected;
    assert_ne!(copy, 0);
    twice.objects[copy].name = "body".into();
    let other = if copy == 1 { 2 } else { 1 };
    apply(
        &mut twice,
        "object.set",
        &json!({"index": other, "name": "renamed"}),
    )
    .unwrap();
    let want = owners(&mut twice);
    assert_eq!(
        want.iter().filter(|o| o.2["modifiers"].is_object()).count(),
        3
    );
    let mut again = reload(&twice);
    assert_eq!(owners(&mut again), want, "after a rename and a duplicate");

    // Removing the first object shifts the rest down a place.
    apply(&mut again, "object.remove", &json!({"index": 0})).unwrap();
    again.undo();
    again.redo();
    let want = owners(&mut again);
    assert_eq!(want.len(), 2);
    assert_eq!(owners(&mut reload(&again)), want, "after a removal");
    assert_eq!(owners(&mut reload(&reload(&again))), want);
}

/// A version 1 file keyed stacks by name: one owner of that name still gets
/// its stack, and a name two objects share gives neither, with a warning,
/// keeping every visible voxel.
#[test]
fn version_one_stacks_bind_by_a_unique_name_only() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mvmd");
    let mut unique = Session::new();
    unique
        .import_bytes(&std::fs::read(root.join("v1-unique.vox")).unwrap())
        .unwrap();
    let got = apply(&mut unique, "modifiers.get", &json!({})).unwrap();
    assert_eq!(got["modifiers"]["modifiers"][0]["to"], 5);
    assert_eq!(got["edited"], false);
    assert!(unique.load_warnings.is_empty());

    let bytes = std::fs::read(root.join("v1-ambiguous.vox")).unwrap();
    let mut ambiguous = Session::new();
    ambiguous.import_bytes(&bytes).unwrap();
    assert_eq!(ambiguous.objects[0].name, ambiguous.objects[1].name);
    assert!(ambiguous.objects.iter().all(|o| o.modifiers.is_none()));
    assert!(
        ambiguous
            .load_warnings
            .iter()
            .any(|w| w.contains("named `body`")),
        "{:?}",
        ambiguous.load_warnings
    );
    // The visible voxels are the ones the file holds.
    let counts: Vec<usize> = ambiguous.objects.iter().map(|o| o.cells.len()).collect();
    assert_eq!(&counts[..2], &[568, 790]);
    // Saved again, the stack stays out, so nothing is bound later by chance.
    let mut resaved = reload(&ambiguous);
    assert!(resaved.objects.iter().all(|o| o.modifiers.is_none()));
    assert!(resaved.load_warnings.is_empty());
    assert_eq!(owners(&mut resaved)[1].1, sorted(&ambiguous, 1));
}

/// Scripts, strands, and skins stay with their objects when names repeat,
/// as stacks do, and an object with no voxels keeps its script and strands
/// together.
#[test]
fn scripts_strands_and_skins_keep_their_owners_when_names_repeat() {
    let mut doc = Session::new();
    doc.objects[0].name = "rock".into();
    doc.objects[0].cells = (0..4).map(|x| ((x, 0, 0), 1u8)).collect();
    apply(
        &mut doc,
        "object.add",
        &json!({"position": [30, 0, 0], "name": "rock"}),
    )
    .unwrap();
    doc.objects[1].cells = (0..6)
        .flat_map(|x| (0..6).flat_map(move |y| (0..6).map(move |z| ((x, y, z), 2u8))))
        .collect();
    apply(
        &mut doc,
        "object.add",
        &json!({"position": [60, 0, 0], "name": "ghost"}),
    )
    .unwrap();
    for index in [1, 2] {
        apply(
            &mut doc,
            "strand.add",
            &json!({"object": index, "points": [[0, 0, 0], [0, 0, 6]], "palette": 3}),
        )
        .unwrap();
        apply(
            &mut doc,
            "script.set",
            &json!({"object": index, "source": "// kept\n"}),
        )
        .unwrap();
    }
    apply(&mut doc, "skin.set", &json!({"object": 1})).unwrap();
    for loaded in [reload(&doc), reload(&reload(&doc))] {
        assert!(
            loaded.load_warnings.is_empty(),
            "{:?}",
            loaded.load_warnings
        );
        assert_eq!(loaded.objects.len(), 3);
        let by_cells = |n: usize| loaded.objects.iter().find(|o| o.cells.len() == n).unwrap();
        let (small, big, ghost) = (by_cells(4), by_cells(216), by_cells(0));
        assert!(small.strands.is_empty() && small.skin.is_none());
        assert!(small.script.source.is_empty());
        assert_eq!(big.strands.len(), 1);
        assert!(big.skin.is_some());
        assert_eq!(big.script.source, "// kept\n");
        assert_eq!(ghost.name, "ghost");
        assert_eq!(ghost.strands.len(), 1);
        assert_eq!(ghost.script.source, "// kept\n");
    }
}

fn recolors(count: usize, enabled: bool) -> Value {
    let one = json!({"type": "recolor", "from": 1, "to": 2, "enabled": enabled});
    json!({"modifiers": vec![one; count]})
}

/// One limit, 256 modifiers enabled or not, at every boundary: an edit past
/// it changes nothing, a stack at it saves and reopens whole, the writer
/// refuses a longer one however it got there, and a file written past it by
/// an older build opens with its voxels and a warning.
#[test]
fn a_stack_holds_at_most_256_modifiers_everywhere() {
    use crate::state::modifiers::MAX_MODIFIERS;
    for count in [0, 1, 255, 256] {
        for enabled in [false, true] {
            let mut doc = doc();
            apply(&mut doc, "modifiers.set", &recolors(count, enabled)).unwrap();
            let mut loaded = reload(&doc);
            let got = apply(&mut loaded, "modifiers.get", &json!({})).unwrap();
            assert_eq!(
                got["modifiers"]["modifiers"].as_array().unwrap().len(),
                count
            );
            assert!(loaded.load_warnings.is_empty());
        }
    }
    let mut first = doc();
    apply(&mut first, "modifiers.set", &recolors(3, true)).unwrap();
    // Opened from a file: clean, with nothing to undo.
    let mut doc = reload(&first);
    let (bytes, selected) = (doc.vox_bytes().unwrap(), doc.selected);
    for frontend in ["mcp", "panel"] {
        let error = if frontend == "mcp" {
            apply(
                &mut doc,
                "modifiers.set",
                &recolors(MAX_MODIFIERS + 1, false),
            )
            .unwrap_err()
        } else {
            doc.edit_modifiers(0, |stack| {
                let one = stack.modifiers[0];
                stack.modifiers.resize(MAX_MODIFIERS + 1, one);
                Ok(())
            })
            .unwrap_err()
        };
        assert!(error.contains("256"), "{frontend}: {error}");
        assert_eq!(doc.vox_bytes().unwrap(), bytes, "{frontend}");
        assert_eq!(doc.selected, selected);
        assert!(!doc.can_undo(), "{frontend}");
        assert!(!doc.has_unsaved_changes(), "{frontend}");
    }
    // A stack past the limit that skipped the setter is not written.
    let stack = doc.objects[0].modifiers.as_mut().unwrap();
    let one = stack.modifiers[0];
    stack.modifiers.resize(MAX_MODIFIERS + 1, one);
    let error = doc.vox_bytes().unwrap_err();
    assert!(error.contains("256"), "{error}");

    // An older build wrote 257: patch a 256-entry file to what it wrote.
    let mut doc = self::doc();
    apply(&mut doc, "modifiers.set", &recolors(256, false)).unwrap();
    let mut file = doc.vox_bytes().unwrap();
    let at = file.windows(4).position(|w| w == b"MVMD").unwrap();
    let size = u32::from_le_bytes(file[at + 4..at + 8].try_into().unwrap()) as usize;
    let end = at + 12 + size;
    // Recolors are four bytes each, after the stack's modifier count.
    let count = end - 256 * 4 - 4;
    assert_eq!(&file[count..count + 4], &256u32.to_le_bytes());
    file[count..count + 4].copy_from_slice(&257u32.to_le_bytes());
    file.splice(end..end, [1, 0, 1, 2]);
    file[at + 4..at + 8].copy_from_slice(&((size + 4) as u32).to_le_bytes());
    let main = u32::from_le_bytes(file[16..20].try_into().unwrap()) + 4;
    file[16..20].copy_from_slice(&main.to_le_bytes());
    let mut old = Session::new();
    old.import_bytes(&file).unwrap();
    assert_eq!(sorted(&old, 0), sorted(&doc, 0));
    assert!(old.objects[0].modifiers.is_none());
    assert!(
        old.load_warnings
            .iter()
            .any(|w| w.contains("modifier stacks could not be read")),
        "{:?}",
        old.load_warnings
    );
}

/// World cells and slots of object `i`.
fn world(doc: &Session, i: usize) -> Vec<((i32, i32, i32), u8)> {
    let t = doc.objects[i].translation;
    let mut list: Vec<_> = doc.objects[i]
        .cells
        .iter()
        .map(|(c, s)| ((c.0 + t.0, c.1 + t.1, c.2 + t.2), *s))
        .collect();
    list.sort();
    list
}

/// Noise samples from its source's corner, so reopening, which rebases an
/// object's local cells, gives the same voxels: four seeds, a box below
/// and one above the origin, a mixed stack, a moved object, Undo and
/// Redo, and two save cycles. The reopened stack can be edited, and a real
/// hand edit is still caught.
#[test]
fn noise_gives_the_same_voxels_after_reopening() {
    let fill = crate::ops::by_tool("fill_box").unwrap().method;
    for (min, max) in [([-5, -5, -5], [5, 5, 5]), ([3, 7, 2], [14, 15, 9])] {
        for seed in [1, 2, 11, 99] {
            let mut doc = Session::new();
            doc.replace_empty();
            apply(
                &mut doc,
                fill,
                &json!({"min": min, "max": max, "palette": 2}),
            )
            .unwrap();
            let stack = json!({"modifiers": [
                {"type": "array", "count": 2, "offset": [0, 0, 14]},
                {"type": "noise", "amplitude": 3, "scale": 5, "seed": seed},
                {"type": "mirror", "axis": "x"},
                {"type": "noise", "amplitude": 1.5, "scale": 3, "seed": seed + 1},
                {"type": "smooth"}
            ]});
            apply(&mut doc, "modifiers.set", &stack).unwrap();
            let what = format!("seed {seed} from {min:?}");
            let want = world(&doc, 0);
            let mut once = reload(&doc);
            assert_eq!(world(&once, 0), want, "{what}");
            assert!(!once.modifiers_edited(0), "{what}");
            let twice = reload(&once);
            assert_eq!(world(&twice, 0), want, "{what}, second save");
            assert!(!twice.modifiers_edited(0), "{what}");

            // Moving the object carries its noise along.
            apply(
                &mut once,
                "object.set",
                &json!({"index": 0, "position": [40, -3, 6]}),
            )
            .unwrap();
            let moved = world(&once, 0);
            let mut back = reload(&once);
            assert_eq!(world(&back, 0), moved, "{what}, moved");
            assert!(!back.modifiers_edited(0), "{what}, moved");

            // The reopened stack can be edited, undone, and redone.
            apply(&mut back, "modifiers.set", &stack).unwrap();
            assert_eq!(world(&back, 0), moved, "{what}, set again");
            let mut less = stack.clone();
            less["modifiers"].as_array_mut().unwrap().pop();
            apply(&mut back, "modifiers.set", &less).unwrap();
            back.undo();
            assert_eq!(world(&back, 0), moved, "{what}, undo");
            back.redo();
            back.undo();
            assert!(!back.modifiers_edited(0));

            // A real hand edit is still caught after reopening.
            let cell = *back.objects[0].cells.keys().next().unwrap();
            back.objects[0].cells.remove(&cell);
            let mut edited = reload(&back);
            assert!(edited.modifiers_edited(0), "{what}");
            assert!(apply(&mut edited, "modifiers.set", &stack).is_err());
        }
    }
}

/// The index of the one object named `name`; a second one fails the test,
/// so a stack found under it is that object's own.
fn only(doc: &Session, name: &str) -> usize {
    let hits: Vec<usize> = (0..doc.objects.len())
        .filter(|&i| doc.objects[i].name == name)
        .collect();
    assert_eq!(hits.len(), 1, "objects named `{name}`: {hits:?}");
    hits[0]
}

/// The world cells of an object's modifier source.
fn source_world(doc: &Session, i: usize) -> Vec<((i32, i32, i32), u8)> {
    let t = doc.objects[i].translation;
    let stack = doc.objects[i].modifiers.as_ref().expect("a stack");
    let mut list: Vec<_> = stack
        .source
        .iter()
        .map(|(c, s)| ((c.0 + t.0, c.1 + t.1, c.2 + t.2), *s))
        .collect();
    list.sort();
    list
}

fn fill_one(doc: &mut Session, at: [i32; 3], slot: u8) {
    let fill = crate::ops::by_tool("fill_box").unwrap().method;
    let cell = json!({"min": at, "max": at, "palette": slot, "space": "world"});
    apply(doc, fill, &cell).unwrap();
}

fn bevel(doc: &mut Session, object: usize, enabled: bool) -> Value {
    apply(
        doc,
        "modifiers.set",
        &json!({"object": object, "modifiers": [{"type": "bevel", "size": 1, "enabled": enabled}]}),
    )
    .unwrap()
}

/// `KeepSource`: one voxel at world (4, 0, 0) of slot 2 under an enabled
/// Bevel of size 1, which leaves no voxel. `at` is where it is added.
fn add_keep_source(doc: &mut Session, at: [i32; 3]) {
    apply(
        doc,
        "object.add",
        &json!({"name": "KeepSource", "position": at}),
    )
    .unwrap();
    let i = only(doc, "KeepSource");
    doc.selected = i;
    fill_one(doc, [4, 0, 0], 2);
    assert_eq!(world(doc, i), vec![((4, 0, 0), 2)]);
    let set = bevel(doc, i, true);
    assert_eq!(
        (set["sourceVoxels"].clone(), set["voxels"].clone()),
        (json!(1), json!(0))
    );
    assert!(doc.objects[i].cells.is_empty());
}

/// After a reopen, `KeepSource` still has its Bevel and its one source
/// voxel, shows nothing, and gives the voxel back when Bevel is off.
fn check_keep_source(doc: &Session, what: &str) {
    let mut doc = reload(doc);
    assert!(
        doc.load_warnings.is_empty(),
        "{what}: {:?}",
        doc.load_warnings
    );
    let i = only(&doc, "KeepSource");
    let got = apply(&mut doc, "modifiers.get", &json!({"object": i})).unwrap();
    let list = &got["modifiers"]["modifiers"];
    assert_eq!(list.as_array().map(Vec::len), Some(1), "{what}: {got}");
    assert_eq!(
        (list[0]["type"].clone(), list[0]["size"].clone()),
        (json!("bevel"), json!(1)),
        "{what}"
    );
    assert_ne!(list[0]["enabled"], json!(false), "{what}");
    assert_eq!(
        (got["sourceVoxels"].clone(), got["voxels"].clone()),
        (json!(1), json!(0)),
        "{what}"
    );
    assert_eq!(got["edited"], json!(false), "{what}");
    assert_eq!(source_world(&doc, i), vec![((4, 0, 0), 2)], "{what}");
    assert!(
        doc.objects[i].cells.is_empty(),
        "{what}: no voxel is invented"
    );
    bevel(&mut doc, i, false);
    assert_eq!(world(&doc, i), vec![((4, 0, 0), 2)], "{what}");
}

fn first_object() -> Session {
    let mut doc = Session::new();
    doc.replace_empty();
    fill_one(&mut doc, [0, 0, 0], 3);
    fill_one(&mut doc, [1, 1, 0], 3);
    doc.objects[0].name = "First".into();
    doc
}

/// A stack whose result is empty keeps its object, source, and transform
/// through saves: in a fresh scene, in a loaded graph, and on a second
/// save after reopening (the data-loss bug of docs/modifier-save-review.md).
#[test]
fn a_stack_with_an_empty_result_survives_saving() {
    for (what, reopen_first, at) in [
        ("fresh scene", false, [0, 0, 0]),
        ("fresh scene, moved", false, [7, -3, 2]),
        ("loaded graph", true, [0, 0, 0]),
        ("loaded graph, moved", true, [-5, 9, 1]),
    ] {
        let mut doc = first_object();
        if reopen_first {
            doc = reload(&doc);
        }
        let first_world = world(&doc, 0);
        add_keep_source(&mut doc, at);
        check_keep_source(&doc, what);

        // The neighbour and the names survive, and a second save of the
        // reopened document keeps all of it.
        let once = reload(&doc);
        assert_eq!(world(&once, only(&once, "First")), first_world, "{what}");
        assert_eq!(
            once.objects
                .iter()
                .map(|o| o.name.as_str())
                .collect::<Vec<_>>(),
            ["First", "KeepSource"],
            "{what}"
        );
        let twice = reload(&once);
        assert_eq!(
            once.round_trip_differences(&twice),
            Vec::<String>::new(),
            "{what}"
        );
        check_keep_source(&once, &format!("{what}, second save"));
    }
}

/// The only object of a document, its result empty, is still saved.
#[test]
fn a_sole_object_with_an_empty_result_survives_saving() {
    let mut doc = Session::new();
    doc.replace_empty();
    doc.objects[0].name = "KeepSource".into();
    fill_one(&mut doc, [4, 0, 0], 2);
    bevel(&mut doc, 0, true);
    assert!(doc.objects[0].cells.is_empty());
    check_keep_source(&doc, "sole object");
    check_keep_source(&reload(&doc), "sole object, second save");
}

/// An object with a box of its own keeps the box with an empty result, and
/// ordinary empty objects are still left out of a save.
#[test]
fn an_empty_result_keeps_its_box_and_blank_objects_stay_out() {
    let mut doc = first_object();
    apply(
        &mut doc,
        "object.add",
        &json!({"name": "Boxed", "position": [3, 3, 0], "size": [5, 4, 3]}),
    )
    .unwrap();
    let i = only(&doc, "Boxed");
    doc.selected = i;
    fill_one(&mut doc, [5, 4, 1], 2);
    bevel(&mut doc, i, true);
    let want = source_world(&doc, i);
    assert_eq!(want.len(), 1);
    let once = reload(&doc);
    for (what, again) in [("boxed", reload(&doc)), ("boxed, loaded", reload(&once))] {
        let j = only(&again, "Boxed");
        assert_eq!(source_world(&again, j), want, "{what}");
        assert_eq!(again.objects[j].dims, (5, 4, 3), "{what}");
        assert!(again.objects[j].cells.is_empty(), "{what}");
    }

    let mut doc = first_object();
    apply(&mut doc, "object.add", &json!({"name": "Blank"})).unwrap();
    assert_eq!(reload(&doc).objects.len(), 1);
}

/// A new instance of a rotated model has no file link yet. Its world
/// box swaps X and Y, but the VOX SIZE must stay in model coordinates.
#[test]
fn rotated_empty_instance_keeps_its_frame() {
    let rotation = [[0, -1, 0], [1, 0, 0], [0, 0, 1]];
    for loaded in [false, true] {
        let mut doc = first_object();
        if loaded {
            doc = reload(&doc);
        }
        add_keep_source(&mut doc, [5, -2, 0]);
        let i = only(&doc, "KeepSource");
        let obj = &mut doc.objects[i];
        assert!(obj.file.is_none());
        obj.rot = rotation;
        obj.model_dims = (5, 3, 1);
        obj.pivot = (4, 0, 0);
        obj.box_min = (-3, 0, 0);
        obj.dims = (3, 5, 1);
        for pass in 1..=2 {
            doc = reload(&doc);
            let j = only(&doc, "KeepSource");
            let obj = &doc.objects[j];
            assert_eq!(obj.rot, rotation);
            assert_eq!(obj.model_dims, (5, 3, 1), "loaded={loaded}, pass={pass}");
            assert_eq!(obj.pivot, (4, 0, 0));
            assert_eq!(obj.dims, (3, 5, 1));
            assert!(obj.cells.is_empty());
            assert_eq!(source_world(&doc, j), vec![((4, 0, 0), 2)]);
        }
        check_keep_source(&doc, "rotated instance");
    }
}
