//! Seeded scattering (`state/scatter.rs`, MCP `scatter_instances`): the
//! same seed gives the same placement, bounds and spacing hold, a scatter
//! is one undo step, scaled copies stay linked, and the `.vox` round trip.

use std::collections::HashMap;

use serde_json::json;

use super::{plan_cells, Placement, ScatterSpec};
use crate::remote::apply;
use crate::state::{Cell, Session};

/// A small tree: a trunk of slot 1 and a crown of slot 2, off centre so a
/// turn shows.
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

fn grove() -> Session {
    let mut doc = Session::new();
    doc.objects[0].name = "Tree".into();
    doc.objects[0].cells = tree().into();
    doc.commit();
    doc
}

fn spec() -> ScatterSpec {
    ScatterSpec {
        count: 12,
        min: (10, -20, 0),
        max: (60, 20, 0),
        spacing: 6.0,
        scale: (1, 2),
        rotation: (0, 270),
        seed: 7,
        ..ScatterSpec::default()
    }
}

#[test]
fn a_plan_counts_the_voxels_of_every_copy() {
    let copy = |turns, scale| Placement {
        base: (0, 0, 0),
        turns,
        scale,
    };
    assert_eq!(plan_cells(10, &[]), 0);
    assert_eq!(plan_cells(10, &[copy(0, 2), copy(0, 2)]), 160);
    assert_eq!(plan_cells(10, &[copy(0, 2), copy(1, 2), copy(0, 1)]), 170);
    // More than 32 bits hold.
    assert_eq!(plan_cells(1 << 24, &[copy(0, 8)]), 1 << 33);
}

/// Copies share their voxels, so a computer takes far more than fit into a
/// browser's 4 GiB when they are saved or drawn.
#[test]
fn a_browser_refuses_copies_it_has_no_memory_for() {
    let mut session = Session::new();
    session.replace_empty();
    let block = json!({"x0": 0, "y0": 0, "z0": 0, "x1": 19, "y1": 19, "z1": 19, "palette": 1});
    apply(&mut session, "voxel.fill", &block).unwrap();
    // 8,000 voxels a copy: 16 million in the first 2,000, the limit is 16.8.
    let places: Vec<Cell> = (0..2_000).map(|n| (n % 1000, 100, n / 1000)).collect();
    session.instance_object(0, &places, false).unwrap();
    let more = session.instance_object(0, &places[..200], false);
    let mut spec = spec();
    (spec.count, spec.scale) = (30, (2, 2));
    let scattered = session.scatter_plan(0, &spec);
    if cfg!(target_pointer_width = "32") {
        let refused = more.unwrap_err();
        assert!(refused.contains("fewer copies"), "{refused}");
        assert!(scattered.unwrap_err().contains("fewer copies"));
        assert_eq!(session.objects.len(), 2_001);
    } else {
        assert_eq!(more.unwrap().len(), 200);
        assert!(!scattered.unwrap().is_empty());
    }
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

fn base(doc: &Session, index: usize) -> Cell {
    let cells = world(doc, index);
    let min = (
        cells.keys().map(|c| c.0).min().unwrap(),
        cells.keys().map(|c| c.1).min().unwrap(),
        cells.keys().map(|c| c.2).min().unwrap(),
    );
    let max = (
        cells.keys().map(|c| c.0).max().unwrap(),
        cells.keys().map(|c| c.1).max().unwrap(),
    );
    (
        (min.0 + max.0).div_euclid(2),
        (min.1 + max.1).div_euclid(2),
        min.2,
    )
}

#[test]
fn a_seed_gives_the_same_placement_inside_its_bounds() {
    let doc = grove();
    let plan = doc.scatter_plan(0, &spec()).unwrap();
    assert_eq!(plan.len(), 12);
    assert_eq!(plan, grove().scatter_plan(0, &spec()).unwrap());
    let other = ScatterSpec { seed: 8, ..spec() };
    assert_ne!(plan, doc.scatter_plan(0, &other).unwrap());
    for p in &plan {
        assert!((10..=60).contains(&p.base.0) && (-20..=20).contains(&p.base.1));
        assert_eq!(p.base.2, 0);
        assert!((0..4).contains(&p.turns));
        assert!((1..=2).contains(&p.scale));
    }
    let turns: std::collections::HashSet<i32> = plan.iter().map(|p| p.turns).collect();
    let scales: std::collections::HashSet<i32> = plan.iter().map(|p| p.scale).collect();
    assert!(turns.len() > 1 && scales.len() == 2, "{plan:?}");
    for (i, a) in plan.iter().enumerate() {
        for b in &plan[i + 1..] {
            let (dx, dy) = (a.base.0 - b.base.0, a.base.1 - b.base.1);
            assert!(dx * dx + dy * dy >= 36, "{a:?} {b:?}");
        }
    }
    // Rotation bounds of one quarter turn give that turn only.
    let fixed = ScatterSpec {
        rotation: (90, 90),
        scale: (3, 3),
        ..spec()
    };
    let plan = doc.scatter_plan(0, &fixed).unwrap();
    assert!(plan.iter().all(|p| p.turns == 1 && p.scale == 3));
}

#[test]
fn a_scatter_is_one_undo_step_of_linked_copies_on_their_points() {
    let mut doc = grove();
    let steps = doc.undo_mark();
    let plan = doc.scatter_plan(0, &spec()).unwrap();
    let made = doc.scatter_instances(0, &spec(), true).unwrap();
    assert_eq!(made.len(), plan.len());
    assert_eq!(doc.undo_mark(), steps + 1);
    let id = doc.objects[0].link.as_ref().unwrap().template.id.clone();
    assert_eq!(doc.instances_of(&id).len(), 13);
    for (index, placement) in made.iter().zip(&plan) {
        assert_eq!(base(&doc, *index), placement.base, "object {index}");
        let link = doc.objects[*index].link.as_ref().unwrap();
        assert_eq!(link.scale, placement.scale);
        assert_eq!(link.materialize(), *doc.objects[*index].cells);
        let voxels = tree().len() * (placement.scale.pow(3) as usize);
        assert_eq!(doc.objects[*index].cells.len(), voxels);
    }
    assert_eq!(doc.selected, *made.last().unwrap());
    doc.undo();
    assert_eq!(doc.objects.len(), 1);
    assert!(doc.objects[0].link.is_none());
    doc.redo();
    assert_eq!(doc.objects.len(), 13);
}

#[test]
fn a_second_scatter_keeps_its_spacing_from_the_first() {
    let mut doc = grove();
    let tight = ScatterSpec {
        count: 200,
        min: (0, 0, 0),
        max: (30, 30, 0),
        spacing: 8.0,
        scale: (1, 1),
        rotation: (0, 0),
        seed: 3,
        ..ScatterSpec::default()
    };
    let first = doc.scatter_instances(0, &tight, false).unwrap();
    assert!(!first.is_empty() && first.len() < 200, "{}", first.len());
    // The same seed again finds the area full.
    let again = doc.scatter_plan(0, &tight).unwrap();
    assert!(again.is_empty(), "{again:?}");
    let steps = doc.undo_mark();
    assert!(doc.scatter_instances(0, &tight, false).unwrap().is_empty());
    assert_eq!(doc.undo_mark(), steps, "an empty scatter records no step");
}

#[test]
fn an_edit_reaches_scaled_and_turned_copies() {
    let mut doc = grove();
    let fixed = ScatterSpec {
        count: 2,
        min: (20, 0, 0),
        max: (40, 0, 0),
        spacing: 10.0,
        scale: (2, 2),
        rotation: (90, 90),
        seed: 1,
        ..ScatterSpec::default()
    };
    let made = doc.scatter_instances(0, &fixed, false).unwrap();
    assert_eq!(made.len(), 2);
    // A voxel on the source tree: a 2x2x2 block in each scaled copy.
    doc.checkpoint();
    doc.objects[0].cells.insert((0, 0, 5), 4);
    doc.commit();
    for &index in &made {
        let link = doc.objects[index].link.clone().unwrap();
        assert_eq!(link.template.cells.get(&(0, 0, 5)), Some(&4));
        let painted = doc.objects[index]
            .cells
            .values()
            .filter(|s| **s == 4)
            .count();
        assert_eq!(painted, 8, "object {index}");
    }
    // Painting one cell of a scaled block paints its template cell.
    let index = made[0];
    let cell = *doc.objects[index]
        .cells
        .iter()
        .find(|(_, s)| **s == 1)
        .unwrap()
        .0;
    doc.checkpoint();
    doc.objects[index].cells.insert(cell, 6);
    doc.commit();
    let link = doc.objects[index].link.clone().unwrap();
    assert_eq!(link.template.cells.values().filter(|s| **s == 6).count(), 1);
    assert_eq!(
        doc.objects[0].cells.values().filter(|s| **s == 6).count(),
        1
    );
    assert_eq!(
        doc.objects[index]
            .cells
            .values()
            .filter(|s| **s == 6)
            .count(),
        8
    );
}

/// The grove with one copy at double size, and the copy's index.
fn doubled() -> (Session, usize) {
    let mut doc = grove();
    let double = ScatterSpec {
        count: 1,
        scale: (2, 2),
        ..spec()
    };
    let copy = doc.scatter_instances(0, &double, false).unwrap()[0];
    (doc, copy)
}

/// One edit can paint the cells of a scaled block in two colours. Its template
/// cell takes the same one on every run.
#[test]
fn a_block_in_two_colours_does_not_depend_on_the_order_of_the_cells() {
    let template = || {
        let (mut doc, copy) = doubled();
        let cells: Vec<Cell> = doc.objects[copy].cells.keys().copied().collect();
        doc.checkpoint();
        for (x, y, z) in cells {
            let slot = 3 + (x + y + z).rem_euclid(2) as u8;
            doc.objects[copy].cells.insert((x, y, z), slot);
        }
        doc.commit();
        doc.objects[0].cells.clone()
    };
    let first = template();
    assert!(first.values().all(|slot| *slot == 3 || *slot == 4));
    assert!(*first == *template());
}

/// Another editor can do the same and drop the template. The one rebuilt from
/// the copy is the same on every run too.
#[test]
fn a_template_rebuilt_from_a_block_in_two_colours_is_the_same_on_every_run() {
    let (mut doc, _) = doubled();
    let id = doc.objects[0].link.as_ref().unwrap().template.id.clone();
    apply(&mut doc, "object.remove", &json!({"index": 0})).unwrap();
    let mut bytes = doc.vox_bytes().unwrap();
    // The copy's link names a template that the file does not hold.
    let find = |bytes: &[u8], from: usize, what: &[u8]| {
        from + bytes[from..]
            .windows(what.len())
            .position(|w| w == what)
            .unwrap()
    };
    let table = find(&bytes, 0, b"MVLK");
    let named = find(&bytes, table, id.as_bytes());
    bytes[named] = b'X';
    let model = find(&bytes, 0, b"XYZI") + 12;
    let count = u32::from_le_bytes(bytes[model..model + 4].try_into().unwrap()) as usize;
    for voxel in bytes[model + 4..].chunks_exact_mut(4).take(count) {
        voxel[3] = 3 + (voxel[0] ^ voxel[1] ^ voxel[2]) % 2;
    }
    let template = || {
        let mut back = Session::new();
        back.import_bytes(&bytes).unwrap();
        let link = back.objects[0].link.as_ref().unwrap();
        link.template.cells.clone()
    };
    let first = template();
    assert_eq!(first.len(), tree().len());
    assert!(first == template());
}

fn reopen(doc: &Session) -> Session {
    let bytes = doc.vox_bytes().unwrap();
    let mut back = Session::new();
    back.import_bytes(&bytes).unwrap();
    back
}

#[test]
fn scaled_copies_reopen_linked_and_unscaled_files_stay_version_one() {
    let mut doc = grove();
    doc.scatter_instances(0, &spec(), false).unwrap();
    let back = reopen(&doc);
    assert!(back.load_warnings.is_empty(), "{:?}", back.load_warnings);
    assert_eq!(back.objects.len(), doc.objects.len());
    for (a, b) in doc.objects.iter().zip(&back.objects) {
        let (la, lb) = (a.link.as_ref().unwrap(), b.link.as_ref().unwrap());
        assert_eq!((la.scale, la.rot), (lb.scale, lb.rot), "{}", a.name);
    }
    assert_eq!(
        back.vox_bytes().unwrap(),
        reopen(&back).vox_bytes().unwrap()
    );
    // Without scaled copies the chunk stays version 1.
    let mut plain = grove();
    let unscaled = ScatterSpec {
        scale: (1, 1),
        ..spec()
    };
    plain.scatter_instances(0, &unscaled, false).unwrap();
    let bytes = plain.vox_bytes().unwrap();
    let at = bytes.windows(4).position(|w| w == b"MVLK").unwrap();
    assert_eq!(&bytes[at + 12..at + 16], &1u32.to_le_bytes());
    let bytes = doc.vox_bytes().unwrap();
    let at = bytes.windows(4).position(|w| w == b"MVLK").unwrap();
    assert_eq!(&bytes[at + 12..at + 16], &2u32.to_le_bytes());
}

#[test]
fn bad_scatters_are_refused_without_a_change() {
    let mut doc = grove();
    for bad in [
        ScatterSpec { count: 0, ..spec() },
        ScatterSpec {
            min: (5, 0, 0),
            max: (0, 0, 0),
            ..spec()
        },
        ScatterSpec {
            spacing: -1.0,
            ..spec()
        },
        ScatterSpec {
            scale: (0, 2),
            ..spec()
        },
        ScatterSpec {
            scale: (3, 2),
            ..spec()
        },
        ScatterSpec {
            rotation: (10, 80),
            ..spec()
        },
    ] {
        assert!(doc.scatter_instances(0, &bad, false).is_err(), "{bad:?}");
    }
    assert_eq!(doc.objects.len(), 1);
    let _ = Placement {
        base: (0, 0, 0),
        turns: 0,
        scale: 1,
    };
}

#[test]
fn scatter_instances_over_mcp() {
    let mut doc = grove();
    let reply = apply(
        &mut doc,
        "object.scatter",
        &json!({"object": 0, "count": 5, "min": [10, 0, 0], "max": [40, 30, 0],
                "spacing": 5, "scale": [1, 2], "rotation": [0, 270], "seed": 4}),
    )
    .unwrap();
    assert_eq!(reply["placed"], json!(5), "{reply}");
    assert_eq!(reply["created"].as_array().unwrap().len(), 5);
    assert_eq!(doc.objects.len(), 6);
    // previewOnly plans without placing.
    let preview = apply(
        &mut doc,
        "object.scatter",
        &json!({"object": 0, "count": 3, "min": [-40, 0, 0], "max": [-20, 10, 0],
                "seed": 9, "previewOnly": true}),
    )
    .unwrap();
    assert_eq!(
        preview["placements"].as_array().unwrap().len(),
        3,
        "{preview}"
    );
    assert_eq!(doc.objects.len(), 6);
    for bad in [
        json!({"count": 0}),
        json!({"scale": [0, 1]}),
        json!({"rotation": [10, 20]}),
        json!({"min": [0, 0], "max": [1, 1, 1]}),
    ] {
        assert!(apply(&mut doc, "object.scatter", &bad).is_err(), "{bad}");
    }
}

#[test]
fn a_script_scatters_its_own_object_once() {
    let mut doc = Session::new();
    doc.set_script(
        0,
        "let h = param_int(\"h\", 3, 1, 9);\n\
         for z in 0..h { set(0, 0, z, 1); }\n\
         if instance_count() == 0 {\n\
             scatter_instances(#{count: 6, min: [10, 0, 0], max: [40, 30, 0], spacing: 4,\n\
                                 rotation: [0, 270], seed: 5});\n\
         }",
    )
    .unwrap();
    doc.regenerate_script(0).unwrap();
    assert_eq!(doc.objects.len(), 7);
    let first: Vec<Cell> = doc.objects.iter().map(|o| o.translation).collect();
    // A rerun reshapes every copy and scatters none.
    doc.write_script_int(0, "h", 5);
    doc.regenerate_script(0).unwrap();
    assert_eq!(doc.objects.len(), 7);
    assert!(doc.objects.iter().all(|o| o.cells.len() == 5));
    // The same seed in a fresh document gives the same places.
    let mut again = Session::new();
    again
        .set_script(0, doc.objects[0].script.source.as_str())
        .unwrap();
    again.regenerate_script(0).unwrap();
    let places: Vec<Cell> = again.objects.iter().map(|o| o.translation).collect();
    assert_eq!(places, first);
}

#[test]
fn the_panel_previews_then_places_the_same_copies() {
    let mut doc = grove();
    doc.instance_scatter.count = 5;
    doc.instance_scatter.spacing = 4.0;
    doc.instance_scatter.rotation = (0, 270);
    doc.refresh_scatter_preview();
    assert!(
        doc.instance_scatter.preview_boxes().is_empty(),
        "off draws nothing"
    );
    doc.instance_scatter.preview = true;
    doc.refresh_scatter_preview();
    let boxes = doc.instance_scatter.preview_boxes().to_vec();
    assert_eq!(boxes.len(), 5);
    assert_eq!(doc.objects.len(), 1, "a preview places nothing");
    let steps = doc.undo_mark();
    doc.scatter_copies_from_panel();
    assert_eq!(doc.undo_mark(), steps + 1);
    assert_eq!(doc.objects.len(), 6);
    // Each preview box is the world box of the copy placed there.
    for (index, (lo, hi)) in (1..6).zip(&boxes) {
        let cells = world(&doc, index);
        let min = (
            cells.keys().map(|c| c.0).min().unwrap(),
            cells.keys().map(|c| c.1).min().unwrap(),
            cells.keys().map(|c| c.2).min().unwrap(),
        );
        let max = (
            cells.keys().map(|c| c.0).max().unwrap() + 1,
            cells.keys().map(|c| c.1).max().unwrap() + 1,
            cells.keys().map(|c| c.2).max().unwrap() + 1,
        );
        assert_eq!((min, max), (*lo, *hi), "copy {index}");
    }
}

/// A ray straight down onto world cell (x, y).
fn down(x: i32, y: i32) -> Option<(glam::Vec3, glam::Vec3)> {
    Some((
        glam::Vec3::new(x as f32 + 0.5, y as f32 + 0.5, 50.0),
        glam::Vec3::new(0.0, 0.0, -1.0),
    ))
}

#[test]
fn an_object_brush_stroke_paints_spaced_copies_in_one_undo_step() {
    let mut doc = grove();
    doc.instance_scatter.spacing = 5.0;
    doc.instance_scatter.rotation = (0, 270);
    doc.instance_scatter.scale = (1, 2);
    let steps = doc.undo_mark();
    assert!(doc.brush_press(down(10, 0)));
    for x in 11..=40 {
        doc.brush_drag(down(x, 0));
    }
    // Drawn while the stroke lasts, placed only when it ends.
    let boxes = doc.instance_scatter.preview_boxes().len();
    assert_eq!(boxes, 7, "x = 10, 15, ..., 40");
    assert_eq!(doc.objects.len(), 1);
    assert!(doc.brushing());
    doc.brush_release();
    assert!(!doc.brushing());
    assert_eq!(doc.undo_mark(), steps + 1);
    assert_eq!(doc.objects.len(), 8);
    let mut bases: Vec<Cell> = (1..8).map(|i| base(&doc, i)).collect();
    bases.sort();
    let want: Vec<Cell> = (0..7).map(|k| (10 + 5 * k, 0, 0)).collect();
    assert_eq!(bases, want);
    // The same stroke and seed give the same copies.
    let poses: Vec<(i32, [[i32; 3]; 3])> = (1..8)
        .map(|i| {
            let link = doc.objects[i].link.as_ref().unwrap();
            (link.scale, link.rot)
        })
        .collect();
    doc.undo();
    assert_eq!(doc.objects.len(), 1);
    assert!(doc.brush_press(down(10, 0)));
    for x in 11..=40 {
        doc.brush_drag(down(x, 0));
    }
    doc.brush_release();
    let again: Vec<(i32, [[i32; 3]; 3])> = (1..8)
        .map(|i| {
            let link = doc.objects[i].link.as_ref().unwrap();
            (link.scale, link.rot)
        })
        .collect();
    assert_eq!(poses, again);
    // A stroke over the painted copies adds none (spacing from standing
    // instances), and a cancelled stroke places nothing.
    let steps = doc.undo_mark();
    assert!(doc.brush_press(down(10, 0)));
    doc.brush_drag(down(20, 0));
    doc.brush_release();
    assert_eq!(doc.undo_mark(), steps);
    assert!(doc.brush_press(down(10, 30)));
    doc.brush_drag(down(20, 30));
    doc.brush_cancel();
    assert_eq!(doc.objects.len(), 8);
}

/// The grove plus a ground object: a slope rising one cell every four in X
/// over x 0..48, y -16..16, slot 5 (water) where x < 8, slot 3 elsewhere.
fn grove_on_ground() -> (Session, usize) {
    let mut doc = grove();
    let ground = doc
        .add_object(Some("Ground"), [0, 0, 0], None, false)
        .unwrap();
    let mut cells = HashMap::new();
    for x in 0..48 {
        for y in -16..16 {
            let top = 2 + x / 4;
            for z in 0..=top {
                cells.insert((x, y, z), if x < 8 { 5 } else { 3 });
            }
        }
    }
    doc.objects[ground].cells = cells.into();
    doc.selected = 0;
    doc.commit();
    (doc, ground)
}

/// The top of the ground's column at world (x, y).
fn ground_top(x: i32) -> i32 {
    2 + x / 4
}

#[test]
fn copies_stand_on_a_surface_and_avoid_its_slots() {
    let (mut doc, ground) = grove_on_ground();
    let on = ScatterSpec {
        count: 20,
        min: (-10, -20, 0),
        max: (60, 20, 0),
        spacing: 3.0,
        surface: Some(ground),
        avoid: vec![5],
        ..spec()
    };
    let made = doc.scatter_instances(0, &on, false).unwrap();
    assert!(made.len() >= 10, "{}", made.len());
    for &i in &made {
        let (x, y, z) = base(&doc, i);
        // On the ground (not beside it), off the water, one above the top.
        assert!((8..48).contains(&x) && (-16..16).contains(&y), "{x} {y}");
        assert_eq!(z, ground_top(x) + 1, "copy {i} at {x}");
    }
    // The same seed plans the same copies; another surface plan differs
    // from the plane's.
    doc.undo();
    let again = doc.scatter_plan(0, &on).unwrap();
    let flat = doc
        .scatter_plan(
            0,
            &ScatterSpec {
                surface: None,
                avoid: Vec::new(),
                ..on.clone()
            },
        )
        .unwrap();
    assert_eq!(again, doc.scatter_plan(0, &on).unwrap());
    assert!(flat.iter().all(|p| p.base.2 == 0));
    // Refusals: avoid without a surface, the object as its own surface.
    for bad in [
        ScatterSpec {
            surface: None,
            ..on.clone()
        },
        ScatterSpec {
            surface: Some(0),
            ..on.clone()
        },
        ScatterSpec {
            surface: Some(99),
            ..on.clone()
        },
    ] {
        assert!(doc.scatter_instances(0, &bad, false).is_err(), "{bad:?}");
    }
}

#[test]
fn the_brush_and_mcp_stand_copies_on_a_surface() {
    let (mut doc, _) = grove_on_ground();
    doc.instance_scatter.spacing = 4.0;
    doc.instance_scatter.surface = "Ground".into();
    doc.instance_scatter.avoid = "5".into();
    // A slanted ray still lands on the first column it reaches.
    let slanted = Some((
        glam::Vec3::new(30.5, 0.5, 60.0),
        glam::Vec3::new(-0.2, 0.0, -1.0).normalize(),
    ));
    assert!(doc.brush_press(slanted));
    for x in 0..48 {
        doc.brush_drag(down(x, 4));
    }
    doc.brush_release();
    let made: Vec<usize> = (2..doc.objects.len()).collect();
    assert!(made.len() >= 8, "{}", made.len());
    for &i in &made {
        let (x, _, z) = base(&doc, i);
        assert!(x >= 8, "a copy on the water at {x}");
        assert_eq!(z, ground_top(x) + 1, "copy {i} at {x}");
    }

    let (mut doc, _) = grove_on_ground();
    let reply = apply(
        &mut doc,
        "object.scatter",
        &json!({"object": "Tree", "count": 6, "min": [0, -10, 0], "max": [47, 10, 0],
                "spacing": 4, "surface": "Ground", "avoidSlots": [5], "seed": 2}),
    )
    .unwrap();
    assert_eq!(reply["placed"], json!(6), "{reply}");
    for i in 2..8 {
        let (x, _, z) = base(&doc, i);
        assert!(x >= 8);
        assert_eq!(z, ground_top(x) + 1);
    }
    for bad in [
        json!({"avoidSlots": [5]}),
        json!({"surface": "Ground", "avoidSlots": [0]}),
        json!({"surface": "Nowhere"}),
    ] {
        assert!(apply(&mut doc, "object.scatter", &bad).is_err(), "{bad}");
    }
}

/// One frame of the window's pointer over the viewport, as `viewport.rs`
/// sends it.
fn pointer_frame(doc: &mut Session, pressed: bool, down: bool, released: bool, x: i32) {
    doc.pointer(
        crate::state::PointerInput {
            inside: true,
            primary_down: down,
            primary_pressed: pressed,
            primary_released: released,
            secondary_down: false,
            secondary_pressed: false,
            middle_down: false,
            middle_pressed: false,
            space: false,
            delta: glam::Vec2::ZERO,
            scroll: 0.0,
            ray: self::down(x, 0),
        },
        &crate::state::ToolDrag {
            rays: Vec::new(),
            face_steps: 1,
            marquee: None,
            shift: false,
            object_band: None,
        },
        false,
        false,
    );
}

#[test]
fn the_window_pointer_paints_copies_with_the_brush_on_in_object_mode() {
    let mut doc = grove();
    doc.editor_mode = crate::state::EditorMode::Object;
    doc.instance_scatter.brush = true;
    doc.instance_scatter.spacing = 10.0;
    let steps = doc.undo_mark();
    pointer_frame(&mut doc, true, true, false, 20);
    for x in 21..=40 {
        pointer_frame(&mut doc, false, true, false, x);
    }
    assert!(doc.brushing());
    assert_eq!(doc.objects.len(), 1, "nothing placed before the release");
    pointer_frame(&mut doc, false, false, true, 40);
    assert!(!doc.brushing());
    assert_eq!(doc.objects.len(), 4, "x = 20, 30, 40");
    assert_eq!(doc.undo_mark(), steps + 1);
    assert!(doc.objects[1..].iter().all(|o| o.link.is_some()));
    doc.undo();
    assert_eq!(doc.objects.len(), 1);

    // In Render mode the press is refused and nothing is painted.
    doc.render_mode = crate::state::RenderMode::Render;
    pointer_frame(&mut doc, true, true, false, 20);
    pointer_frame(&mut doc, false, false, true, 30);
    assert_eq!(doc.objects.len(), 1);
    assert!(!doc.brushing());
}
