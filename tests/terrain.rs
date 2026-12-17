//! Terrain (`tools/terrain.rs`, MCP and Rhai `terrain`): deterministic
//! heights, an island's coast and water, shore and rock slots, roads that
//! level the ground, a rerun that replaces the box, and refusals.

use std::collections::HashMap;

use serde_json::json;

use super::{terrain, TerrainKind, TerrainSpec};
use crate::remote::apply;
use crate::state::{Cell, Session};

fn cells_of(spec: &TerrainSpec) -> HashMap<Cell, u8> {
    let done = terrain(&HashMap::new(), spec).unwrap();
    let mut cells = HashMap::new();
    for (x, y, z, slot) in done.writes {
        if slot == 0 {
            cells.remove(&(x, y, z));
        } else {
            cells.insert((x, y, z), slot as u8);
        }
    }
    cells
}

/// Each column's top z and its slot.
fn tops(cells: &HashMap<Cell, u8>, skip: Option<u8>) -> HashMap<(i32, i32), (i32, u8)> {
    let mut out: HashMap<(i32, i32), (i32, u8)> = HashMap::new();
    for (c, s) in cells {
        if Some(*s) == skip {
            continue;
        }
        let entry = out.entry((c.0, c.1)).or_insert((c.2, *s));
        if c.2 > entry.0 {
            *entry = (c.2, *s);
        }
    }
    out
}

/// A document whose active object is empty.
fn empty() -> Session {
    let mut doc = Session::new();
    doc.objects[0].cells = HashMap::new().into();
    doc
}

fn island() -> TerrainSpec {
    TerrainSpec {
        kind: TerrainKind::Island,
        size: (48, 48),
        height: 24,
        water_level: 3,
        palette: 2,
        soil: Some(7),
        sand: Some(3),
        rock: Some(4),
        water: Some(5),
        seed: 11,
        ..TerrainSpec::default()
    }
}

#[test]
fn the_same_arguments_give_the_same_ground() {
    let spec = TerrainSpec {
        size: (40, 30),
        ..TerrainSpec::default()
    };
    let a = cells_of(&spec);
    assert_eq!(a, cells_of(&spec));
    let other = TerrainSpec {
        seed: 2,
        ..spec.clone()
    };
    assert_ne!(a, cells_of(&other));
    let top = tops(&a, None);
    assert_eq!(top.len(), 40 * 30, "every column has ground");
    assert!(top.values().all(|(z, _)| (0..=16).contains(z)));
    let heights: std::collections::HashSet<i32> = top.values().map(|(z, _)| *z).collect();
    assert!(heights.len() > 4, "hills vary: {heights:?}");
}

#[test]
fn an_island_has_a_coast_water_sand_and_rock() {
    let spec = island();
    let cells = cells_of(&spec);
    let ground = tops(&cells, Some(5));
    // The rim is sea floor, the middle land well above the water.
    for x in 0..48 {
        assert_eq!(ground[&(x, 0)].0, 0, "rim column {x}");
    }
    assert!(ground[&(24, 24)].0 > 3, "{:?}", ground[&(24, 24)]);
    // Water stands on every low column up to the level, nowhere else.
    for ((x, y), (z, _)) in &ground {
        for w in z + 1..=3 {
            assert_eq!(cells.get(&(*x, *y, w)), Some(&5), "water at {x} {y} {w}");
        }
        assert!(!cells.contains_key(&(*x, *y, 4.max(z + 1))) || *z >= 4);
    }
    let slots: std::collections::HashSet<u8> = ground.values().map(|(_, s)| *s).collect();
    for slot in [2, 3, 4] {
        assert!(slots.contains(&slot), "top slots {slots:?} lack {slot}");
    }
    // Shore columns are sand unless steep.
    let steep_free_shore = ground
        .iter()
        .filter(|(_, (z, s))| *z <= 4 && *s != 4)
        .all(|(_, (_, s))| *s == 3);
    assert!(steep_free_shore);
    // Soil fills under the top.
    assert!(cells.values().any(|s| *s == 7));
}

#[test]
fn a_road_levels_the_ground_along_it() {
    let spec = TerrainSpec {
        size: (60, 20),
        height: 20,
        feature: 10.0,
        road: Some(6),
        roads: vec![vec![(2.0, 10.0), (57.0, 10.0)]],
        road_width: 3.0,
        ..TerrainSpec::default()
    };
    let done = terrain(&HashMap::new(), &spec).unwrap();
    assert!(done.road_columns >= 55 * 3, "{}", done.road_columns);
    let cells = cells_of(&spec);
    let top = tops(&cells, None);
    let mut previous: Option<i32> = None;
    for x in 3..57 {
        let (z, slot) = top[&(x, 10)];
        assert_eq!(slot, 6, "road top at {x}");
        // The road rises or falls at most one cell per column.
        if let Some(p) = previous {
            assert!((z - p).abs() <= 1, "road step at {x}: {p} -> {z}");
        }
        previous = Some(z);
        // Across the road the height is level.
        assert_eq!(top[&(x, 9)].0, z, "across at {x}");
    }
    // Without the road the same ground is rougher along that row.
    let bare = cells_of(&TerrainSpec {
        roads: Vec::new(),
        ..spec.clone()
    });
    let bare_top = tops(&bare, None);
    let roughness = |t: &HashMap<(i32, i32), (i32, u8)>| -> i32 {
        (4..57)
            .map(|x| (t[&(x, 10)].0 - t[&(x - 1, 10)].0).abs())
            .sum()
    };
    assert!(roughness(&top) <= roughness(&bare_top));
}

#[test]
fn building_again_replaces_the_box_in_one_undo_step() {
    let mut doc = empty();
    let steps = doc.undo_mark();
    let reply = apply(
        &mut doc,
        "voxel.terrain",
        &json!({"kind": "island", "size": [32, 32], "height": 10, "waterLevel": 2,
                "water": 5, "sand": 3, "seed": 4}),
    )
    .unwrap();
    assert_eq!(doc.undo_mark(), steps + 1);
    let first = doc.active().cells.len();
    assert_eq!(
        first as u64,
        reply["ground"].as_u64().unwrap() + reply["water"].as_u64().unwrap()
    );
    // Another seed over the same box leaves no cell of the first.
    apply(
        &mut doc,
        "voxel.terrain",
        &json!({"kind": "island", "size": [32, 32], "height": 10, "waterLevel": 2,
                "water": 5, "sand": 3, "seed": 5}),
    )
    .unwrap();
    let mut fresh = empty();
    apply(
        &mut fresh,
        "voxel.terrain",
        &json!({"kind": "island", "size": [32, 32], "height": 10, "waterLevel": 2,
                "water": 5, "sand": 3, "seed": 5}),
    )
    .unwrap();
    assert_eq!(*doc.active().cells, *fresh.active().cells);
    doc.undo();
    assert_eq!(doc.active().cells.len(), first);
    for bad in [
        json!({"size": [0, 10]}),
        json!({"height": 0}),
        json!({"kind": "canyon"}),
        json!({"roughness": 2}),
        json!({"roads": [[[0, 0]]]}),
        json!({"water": 0}),
    ] {
        assert!(apply(&mut doc, "voxel.terrain", &bad).is_err(), "{bad}");
    }
}

#[test]
fn a_script_builds_the_same_terrain_as_mcp() {
    let mut doc = empty();
    doc.set_script(
        0,
        "terrain(#{kind: \"island\", size: [24, 24], height: 8, waterLevel: 2, water: 5, \
         roads: [[[2, 12], [21, 12]]], road: 6, seed: 9});",
    )
    .unwrap();
    doc.regenerate_script(0).unwrap();
    let mut mcp = empty();
    apply(
        &mut mcp,
        "voxel.terrain",
        &json!({"kind": "island", "size": [24, 24], "height": 8, "waterLevel": 2, "water": 5,
                "roads": [[[2, 12], [21, 12]]], "road": 6, "seed": 9}),
    )
    .unwrap();
    assert_eq!(*doc.active().cells, *mcp.active().cells);
}

#[test]
fn the_panel_reads_roads_and_builds() {
    let roads = crate::state::edit::parse_roads("0 0, 10 0\n\n 5 5 5 15 10 20 ").unwrap();
    assert_eq!(
        roads,
        vec![
            vec![[0.0, 0.0], [10.0, 0.0]],
            vec![[5.0, 5.0], [5.0, 15.0], [10.0, 20.0]]
        ]
    );
    assert!(crate::state::edit::parse_roads("1 2 3").is_err());
    assert!(crate::state::edit::parse_roads("a b c d").is_err());
    let mut doc = Session::new();
    doc.set_op_arg("terrain", "size", Some(json!([16, 16])));
    doc.terrain_roads = "1 8 14 8".into();
    doc.set_op_arg("terrain", "road", Some(json!(6)));
    doc.terrain_from_panel();
    assert!(doc.status.starts_with("Built terrain"), "{}", doc.status);
    assert!(doc.active().cells.values().any(|s| *s == 6));
}
