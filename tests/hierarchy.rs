//! Hierarchy, groups, and snapping (`state/hierarchy.rs`, `vox/hierarchy.rs`):
//! cycles refused, reparenting keeps the world, a parent's move takes its
//! children, groups undo as one step, grid and connector snaps, and the
//! `.vox` round trip of the parents.

use std::collections::HashMap;

use crate::state::{Cell, MarkerKind, Session};

fn block(at: Cell, slot: u8) -> HashMap<Cell, u8> {
    let mut cells = HashMap::new();
    for x in 0..2 {
        for y in 0..2 {
            cells.insert((at.0 + x, at.1 + y, at.2), slot);
        }
    }
    cells
}

/// A house, a door, and a lamp, each a small block.
fn street() -> Session {
    let mut doc = Session::new();
    doc.objects[0].name = "House".into();
    doc.objects[0].cells = block((0, 0, 0), 1).into();
    let door = doc
        .add_object(Some("Door"), [5, 0, 0], None, false)
        .unwrap();
    doc.objects[door].cells = block((0, 0, 0), 2).into();
    let lamp = doc
        .add_object(Some("Lamp"), [9, 3, 0], None, false)
        .unwrap();
    doc.objects[lamp].cells = block((0, 0, 0), 3).into();
    doc.commit();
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

fn index_of(doc: &Session, name: &str) -> usize {
    doc.objects.iter().position(|o| o.name == name).unwrap()
}

#[test]
fn parenting_keeps_the_world_and_refuses_cycles() {
    let mut doc = street();
    let before: Vec<_> = (0..3).map(|i| world(&doc, i)).collect();
    doc.set_parent(1, Some(0)).unwrap();
    doc.set_parent(2, Some(1)).unwrap();
    assert_eq!(doc.objects[1].parent.as_deref(), Some("House"));
    assert_eq!(doc.descendants(0), vec![1, 2]);
    for (i, expected) in before.iter().enumerate() {
        assert_eq!(&world(&doc, i), expected, "object {i} moved");
    }
    let err = doc.set_parent(0, Some(2)).unwrap_err();
    assert!(err.contains("cycle"), "{err}");
    let err = doc.set_parent(0, Some(0)).unwrap_err();
    assert!(err.contains("own parent"), "{err}");
    // Unparenting keeps the world too, and undo brings the parent back.
    doc.set_parent(2, None).unwrap();
    assert_eq!(world(&doc, 2), before[2]);
    doc.undo();
    assert_eq!(doc.objects[2].parent.as_deref(), Some("Door"));
}

#[test]
fn the_object_tree_lists_children_under_their_parents() {
    let mut doc = street();
    let (house, door, lamp) = (0, index_of(&doc, "Door"), index_of(&doc, "Lamp"));
    assert_eq!(doc.object_tree(), vec![(house, 0), (door, 0), (lamp, 0)]);
    doc.set_parent(house, Some(lamp)).unwrap();
    doc.set_parent(door, Some(house)).unwrap();
    assert_eq!(doc.object_tree(), vec![(lamp, 0), (house, 1), (door, 2)]);
    // A cycle a damaged file carries still lists every object once.
    doc.objects[lamp].parent = Some("Door".into());
    let tree = doc.object_tree();
    assert_eq!(tree.len(), 3);
    let mut listed: Vec<usize> = tree.iter().map(|(index, _)| *index).collect();
    listed.sort();
    assert_eq!(listed, vec![0, 1, 2]);
}

#[test]
fn a_shared_name_cannot_be_a_parent() {
    let mut doc = street();
    doc.objects[2].name = "Door".into();
    let err = doc.set_parent(0, Some(1)).unwrap_err();
    assert!(err.contains("rename"), "{err}");
}

#[test]
fn moving_a_parent_takes_its_children() {
    let mut doc = street();
    doc.set_parent(1, Some(0)).unwrap();
    doc.set_parent(2, Some(1)).unwrap();
    let door = world(&doc, 1);
    let lamp = world(&doc, 2);
    let steps = doc.undo_mark();
    doc.set_object(0, None, Some([4, 0, 0]), None).unwrap();
    assert_eq!(doc.undo_mark(), steps + 1);
    let moved = |cells: &HashMap<Cell, u8>| -> HashMap<Cell, u8> {
        cells
            .iter()
            .map(|(c, s)| ((c.0 + 4, c.1, c.2), *s))
            .collect()
    };
    assert_eq!(world(&doc, 1), moved(&door));
    assert_eq!(world(&doc, 2), moved(&lamp));
    // Moving a child leaves the parent alone.
    doc.set_object(2, None, Some([0, 0, 0]), None).unwrap();
    assert_eq!(doc.objects[0].translation, (4, 0, 0));
    doc.undo();
    doc.undo();
    assert_eq!(world(&doc, 2), lamp);
    assert_eq!(doc.objects[0].translation, (0, 0, 0));
}

#[test]
fn renaming_and_removing_a_parent_keeps_its_children() {
    let mut doc = street();
    doc.set_parent(1, Some(0)).unwrap();
    doc.set_parent(2, Some(1)).unwrap();
    doc.set_object(0, Some("Home"), None, None).unwrap();
    assert_eq!(doc.objects[1].parent.as_deref(), Some("Home"));
    doc.remove_object(1).unwrap();
    // The lamp was the door's child; it now hangs from the house.
    let lamp = index_of(&doc, "Lamp");
    assert_eq!(doc.objects[lamp].parent.as_deref(), Some("Home"));
}

#[test]
fn grouping_and_ungrouping_are_single_undo_steps() {
    let mut doc = street();
    let before: Vec<_> = (0..3).map(|i| world(&doc, i)).collect();
    let steps = doc.undo_mark();
    let group = doc.group_objects(&[1, 2], None).unwrap();
    assert_eq!(doc.undo_mark(), steps + 1);
    assert_eq!(doc.objects[group].name, "Group 1");
    assert_eq!(doc.objects[group].translation, (5, 0, 0));
    assert!(doc.objects[group].cells.is_empty());
    assert_eq!(doc.descendants(group), vec![1, 2]);
    for (i, expected) in before.iter().enumerate() {
        assert_eq!(&world(&doc, i), expected);
    }
    // Moving the group moves both members.
    doc.set_object(group, None, Some([5, 10, 0]), None).unwrap();
    assert_eq!(doc.objects[1].translation, (5, 10, 0));
    assert_eq!(doc.objects[2].translation, (9, 13, 0));
    doc.undo();
    let steps = doc.undo_mark();
    assert!(doc.ungroup(group).unwrap());
    assert_eq!(doc.undo_mark(), steps + 1);
    assert_eq!(doc.objects.len(), 3);
    assert!(doc.objects.iter().all(|o| o.parent.is_none()));
    doc.undo();
    assert_eq!(doc.objects.len(), 4);
    assert_eq!(doc.objects[1].parent.as_deref(), Some("Group 1"));
    doc.undo();
    assert_eq!(doc.objects.len(), 3);
    assert!(doc.objects.iter().all(|o| o.parent.is_none()));
}

#[test]
fn a_group_inside_a_group_keeps_the_outer_parent() {
    let mut doc = street();
    doc.set_parent(1, Some(0)).unwrap();
    doc.set_parent(2, Some(0)).unwrap();
    let inner = doc.group_objects(&[1, 2], Some("Porch")).unwrap();
    assert_eq!(doc.objects[inner].parent.as_deref(), Some("House"));
    assert_eq!(doc.descendants(0), vec![inner, 1, 2]);
    doc.ungroup(inner).unwrap();
    assert_eq!(doc.objects[1].parent.as_deref(), Some("House"));
    assert!(doc.group_objects(&[0], Some("Lamp")).is_err());
}

#[test]
fn snapping_to_a_grid_moves_the_tree() {
    let mut doc = street();
    doc.set_parent(2, Some(1)).unwrap();
    // The door's corner is at x 5: the nearest multiple of 4 is 4.
    let delta = doc.snap_to_grid(1, 4).unwrap();
    assert_eq!(delta, (-1, 0, 0));
    assert_eq!(doc.objects[1].translation, (4, 0, 0));
    assert_eq!(doc.objects[2].translation, (8, 3, 0));
    assert!(doc.snap_to_grid(1, 0).is_err());
    assert_eq!(doc.snap_to_grid(1, 4).unwrap(), (0, 0, 0));
}

#[test]
fn connectors_snap_together() {
    let mut doc = street();
    doc.set_marker(
        0,
        "house_east",
        MarkerKind::Connector {
            at: [2.0, 1.0, 0.0],
            direction: [1.0, 0.0, 0.0],
        },
    )
    .unwrap();
    doc.set_marker(
        1,
        "door_west",
        MarkerKind::Connector {
            at: [0.0, 1.0, 0.0],
            direction: [-1.0, 0.0, 0.0],
        },
    )
    .unwrap();
    doc.set_parent(2, Some(1)).unwrap();
    let (moved, delta, opposed) = doc.snap_connector("door_west", "house_east").unwrap();
    assert_eq!(moved, 1);
    assert_eq!(delta, (-3, 0, 0));
    assert!(opposed);
    assert_eq!(doc.objects[1].translation, (2, 0, 0));
    assert_eq!(doc.objects[2].translation, (6, 3, 0));
    assert!(doc.snap_connector("door_west", "door_west").is_err());
    assert!(doc.snap_connector("door_west", "nowhere").is_err());
}

fn reopen(doc: &Session) -> Session {
    let bytes = doc.vox_bytes().unwrap();
    let mut back = Session::new();
    back.import_bytes(&bytes).unwrap();
    back
}

#[test]
fn parents_and_empty_groups_survive_a_vox_round_trip() {
    let mut doc = street();
    doc.set_parent(2, Some(1)).unwrap();
    let group = doc.group_objects(&[0, 1], Some("Block")).unwrap();
    // The empty group is a model of the file too.
    assert_eq!(doc.saved_models(), 4);
    let back = reopen(&doc);
    assert!(back.load_warnings.is_empty(), "{:?}", back.load_warnings);
    let parent = |name: &str| {
        back.objects[index_of(&back, name)]
            .parent
            .clone()
            .unwrap_or_default()
    };
    assert_eq!(parent("House"), "Block");
    assert_eq!(parent("Door"), "Block");
    assert_eq!(parent("Lamp"), "Door");
    assert_eq!(parent("Block"), "");
    for name in ["House", "Door", "Lamp"] {
        assert_eq!(
            world(&back, index_of(&back, name)),
            world(&doc, index_of(&doc, name)),
            "{name}"
        );
    }
    let block = index_of(&back, "Block");
    assert!(back.objects[block].cells.is_empty());
    assert_eq!(
        back.objects[block].translation,
        doc.objects[group].translation
    );
    // A second load is the first, and the save is a fixpoint.
    let again = reopen(&back);
    assert!(
        back.round_trip_differences(&again).is_empty(),
        "{:?}",
        back.round_trip_differences(&again)
    );
    assert_eq!(back.vox_bytes().unwrap(), again.vox_bytes().unwrap());
}

#[test]
fn the_mcp_tools_parent_group_ungroup_and_snap() {
    use crate::remote::apply;
    use serde_json::json;
    let mut doc = street();
    let reply = apply(
        &mut doc,
        "object.set_parent",
        &json!({"object": "Lamp", "parent": "Door"}),
    )
    .unwrap();
    assert_eq!(reply["parent"], json!("Door"));
    let err = apply(
        &mut doc,
        "object.set_parent",
        &json!({"object": "Door", "parent": "Lamp"}),
    )
    .unwrap_err();
    assert!(err.contains("cycle"), "{err}");
    let reply = apply(
        &mut doc,
        "object.group",
        &json!({"objects": ["House", 1], "name": "Yard"}),
    )
    .unwrap();
    assert_eq!(reply["name"], json!("Yard"));
    assert_eq!(reply["children"], json!(["House", "Door"]));
    let reply = apply(
        &mut doc,
        "object.snap",
        &json!({"object": "Yard", "grid": 8}),
    )
    .unwrap();
    assert_eq!(reply["moved"], json!([0, 0, 0]));
    let reply = apply(
        &mut doc,
        "object.snap",
        &json!({"object": "Lamp", "grid": 8}),
    )
    .unwrap();
    assert_eq!(reply["moved"], json!([-1, -3, 0]));
    assert!(apply(&mut doc, "object.snap", &json!({"grid": 4, "to": "x"})).is_err());
    let inspect = apply(&mut doc, "document.inspect", &json!({})).unwrap();
    let lamp = inspect["objects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == "Lamp")
        .unwrap();
    assert_eq!(lamp["parent"], json!("Door"));
    let reply = apply(&mut doc, "object.ungroup", &json!({"object": "Yard"})).unwrap();
    assert_eq!(reply["removed"], json!(true));
    assert_eq!(doc.objects.len(), 3);
    let reply = apply(
        &mut doc,
        "object.set_parent",
        &json!({"object": "Lamp", "parent": null}),
    )
    .unwrap();
    assert_eq!(reply["parent"], json!(null));
}

#[test]
fn a_script_parents_and_snaps_the_object_it_writes() {
    let mut doc = street();
    let door = index_of(&doc, "Door");
    doc.set_marker(
        0,
        "house_east",
        MarkerKind::Connector {
            at: [2.0, 1.0, 0.0],
            direction: [1.0, 0.0, 0.0],
        },
    )
    .unwrap();
    doc.set_script(
        door,
        concat!(
            "fill_box(0, 0, 0, 1, 1, 0, 2);\n",
            "connector(\"door_west\", [0, 1, 0], [-1, 0, 0]);\n",
            "set_parent(#{parent: \"House\"});\n",
            "snap_object(#{connector: \"door_west\", to: \"house_east\"});",
        ),
    )
    .unwrap();
    let steps = doc.undo_mark();
    doc.regenerate_script(door).unwrap();
    assert_eq!(doc.undo_mark(), steps + 1);
    assert_eq!(doc.objects[door].parent.as_deref(), Some("House"));
    assert_eq!(doc.objects[door].translation, (2, 0, 0));
    // A rerun finds the door already in place.
    doc.regenerate_script(door).unwrap();
    assert_eq!(doc.objects[door].translation, (2, 0, 0));
    doc.undo();
    doc.undo();
    assert_eq!(doc.objects[door].parent, None);
    assert_eq!(doc.objects[door].translation, (5, 0, 0));
}

#[test]
fn a_parent_stays_unambiguous_after_renames_and_additions() {
    let mut doc = street();
    doc.set_parent(1, Some(0)).unwrap();
    let mark = doc.undo_mark();
    assert!(doc.set_object(0, Some("Door"), None, None).is_err());
    assert!(doc.set_object(2, Some("House"), None, None).is_err());
    assert!(doc.add_object(Some("House"), [0; 3], None, false).is_err());
    doc.select_object(2);
    doc.rename_selected("House".into());
    assert_ne!(doc.objects[2].name, "House");
    assert_eq!(doc.parent_index(1), Some(0));
    assert_eq!(doc.undo_mark(), mark);
}

#[test]
fn ungroup_preserves_an_empty_scripted_host() {
    let mut doc = street();
    let group = doc.group_objects(&[1, 2], None).unwrap();
    doc.set_script(group, "set(1, 1, 1, 2);").unwrap();
    assert!(!doc.ungroup(group).unwrap());
    assert!(doc.descendants(group).is_empty());
    assert!(!doc.objects[group].script.source.is_empty());
    doc.undo();
    assert_eq!(doc.descendants(group), vec![1, 2]);
}

#[test]
fn empty_children_and_scripted_hosts_keep_their_frames_on_disk() {
    let mut doc = street();
    let child = doc
        .add_object(Some("Socket"), [5, 7, 3], None, false)
        .unwrap();
    doc.set_parent(child, Some(0)).unwrap();
    let host = doc
        .add_object(Some("Generator"), [7, 3, 5], None, false)
        .unwrap();
    doc.set_script(host, "set(0,0,0,2);").unwrap();
    let back = reopen(&doc);
    let socket = &back.objects[index_of(&back, "Socket")];
    assert_eq!(socket.parent.as_deref(), Some("House"));
    assert_eq!(socket.translation, (5, 7, 3));
    let generator = &back.objects[index_of(&back, "Generator")];
    assert_eq!(generator.script.source, "set(0,0,0,2);");
    assert_eq!(generator.translation, (7, 3, 5));
}

/// MCP `set_marker` with `space: "world"`: the point and box corners are
/// world cells, shifted by the marker object's position, not the active
/// object's.
#[test]
fn set_marker_takes_world_cells_of_its_own_object() {
    use serde_json::json;
    let mut doc = street();
    doc.objects[1].translation = (10, 4, 2);
    doc.select_object(0);
    crate::remote::apply(
        &mut doc,
        "marker.set",
        &json!({"name": "west", "kind": "connector", "object": 1, "point": [10, 5, 2], "direction": [-1, 0, 0], "space": "world"}),
    )
    .unwrap();
    crate::remote::apply(
        &mut doc,
        "marker.set",
        &json!({"name": "hit", "kind": "box", "object": 1, "x0": 10, "y0": 4, "z0": 2, "x1": 11, "y1": 5, "z1": 3, "space": "world"}),
    )
    .unwrap();
    let listed = crate::remote::apply(&mut doc, "marker.list", &json!({})).unwrap();
    let west = &listed["markers"][0];
    assert_eq!(west["local"]["point"], json!([0.0, 1.0, 0.0]));
    assert_eq!(west["world"]["point"], json!([10.0, 5.0, 2.0]));
    match &doc.markers.iter().find(|m| m.name == "hit").unwrap().kind {
        MarkerKind::Box { min, max } => assert_eq!((*min, *max), ([0.0; 3], [2.0; 3])),
        other => panic!("{other:?}"),
    }
}
