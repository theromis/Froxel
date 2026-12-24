use std::collections::HashMap;

use crate::state::{Axis, GeneratorKind};

use super::*;

/// The same seed paints a tube the same on every machine, also on one with
/// 32-bit numbers, such as a browser.
#[test]
fn the_random_pattern_has_fixed_colours() {
    for (count, wanted) in [
        (3, [0, 1, 2, 1, 1, 2, 2, 2, 0, 0, 1, 2]),
        (5, [0, 1, 1, 2, 0, 2, 2, 1, 4, 0, 0, 4]),
        (7, [0, 2, 4, 2, 4, 0, 2, 1, 6, 4, 0, 6]),
    ] {
        let picked: [usize; 12] = std::array::from_fn(|x| {
            let cell = TubeCell {
                cell: (x as i32, -(x as i32), 2),
                along: 0.0,
                around: 0.0,
            };
            TubePattern::Random { seed: 7 }.pick(&cell, count)
        });
        assert_eq!(picked, wanted, "{count} colours");
    }
}

#[test]
fn line_includes_both_ends() {
    let cells = bresenham((0, 0, 0), (3, 0, 0));
    assert_eq!(cells.first(), Some(&(0, 0, 0)));
    assert_eq!(cells.last(), Some(&(3, 0, 0)));
    assert_eq!(cells.len(), 4);
}

#[test]
fn hollow_box_skips_the_center() {
    let cells = cube((0, 0, 0), (2, 2, 2), false);
    assert!(!cells.contains(&(1, 1, 1)));
    assert!(cells.contains(&(0, 0, 0)));
    assert!(cells.contains(&(1, 1, 0)));
}

#[test]
fn ellipsoid_fills_the_center_and_not_the_corner() {
    let gen = Gen {
        kind: GeneratorKind::Ellipsoid,
        palette: 4,
        ..Gen::default()
    };
    let cells = generate((0, 0, 0), (2, 2, 2), &gen);
    assert!(cells.contains(&((1, 1, 1), 4)));
    assert!(!cells.iter().any(|(cell, _)| *cell == (0, 0, 0)));
}

#[test]
fn flood_stops_at_a_different_color() {
    let mut cells = HashMap::new();
    cells.insert((0, 0, 0), 1);
    cells.insert((1, 0, 0), 1);
    cells.insert((2, 0, 0), 2);
    let face = flood_face(&cells, (0, 0, 0), 2, 1, 1, false);
    assert_eq!(face.len(), 2);
}

#[test]
fn flood_empty_stays_on_the_plane_and_skips_solid_cells() {
    let mut cells = HashMap::new();
    cells.insert((0, 0, 0), 1);
    cells.insert((1, 0, 0), 1);
    let got = flood_empty(&cells, (0, 1, 0), 2, [0, 1], [0, 1], false);
    assert!(got.contains(&(0, 1, 0)));
    assert!(got.contains(&(1, 1, 0)));
    assert!(!got.contains(&(0, 0, 0)));
    assert_eq!(got.len(), 2);
}

#[test]
fn generator_fills_past_two_hundred_thousand_cells() {
    let gen = Gen {
        palette: 4,
        ..Gen::default()
    };
    // 60 × 60 × 56 = 201600, above the old cap and under 2_000_000.
    let cells = generate((0, 0, 0), (59, 59, 55), &gen);
    assert!(cells
        .iter()
        .any(|(cell, slot)| *cell == (30, 30, 28) && *slot == 4));
}

#[test]
fn generator_refuses_more_than_two_million_cells() {
    let gen = Gen::default();
    // 126³ = 2_000_376.
    assert!(generate((0, 0, 0), (125, 125, 125), &gen).is_empty());
}

fn tube_point(x: f64, y: f64, z: f64, radius: f64) -> TubePoint {
    TubePoint {
        at: [x, y, z],
        radius,
    }
}

#[test]
fn thin_straight_tube_is_one_cell_row() {
    let cells = tube(
        &[
            tube_point(0.0, 0.0, 0.0, 0.5),
            tube_point(5.0, 0.0, 0.0, 0.5),
        ],
        false,
    )
    .unwrap();
    let mut got: Vec<Cell> = cells.iter().map(|c| c.cell).collect();
    got.sort();
    assert_eq!(got, (0..=5).map(|x| (x, 0, 0)).collect::<Vec<_>>());
    let end = cells.iter().find(|c| c.cell == (5, 0, 0)).unwrap();
    assert!((end.along - 5.0).abs() < 1e-9);
}

#[test]
fn tube_tapers_and_sloped_thin_tube_has_no_gaps() {
    let cells = tube(
        &[
            tube_point(0.0, 0.0, 0.0, 3.0),
            tube_point(20.0, 0.0, 0.0, 0.5),
        ],
        false,
    )
    .unwrap();
    let width = |x: i32| {
        cells
            .iter()
            .filter(|c| c.cell.0 == x && c.cell.2 == 0)
            .count()
    };
    assert!(
        width(0) > width(10) && width(10) > width(19),
        "{} {} {}",
        width(0),
        width(10),
        width(19)
    );
    assert_eq!(width(20), 1);
    let sloped = tube(
        &[
            tube_point(0.0, 0.0, 0.0, 0.5),
            tube_point(12.0, 5.0, 3.0, 0.5),
        ],
        false,
    )
    .unwrap();
    for x in 0..=12 {
        assert!(sloped.iter().any(|c| c.cell.0 == x), "gap at x {x}");
    }
}

#[test]
fn a_tube_finds_the_cells_of_testing_every_box_cell() {
    let path = [
        tube_point(0.0, 0.0, 0.0, 6.0),
        tube_point(9.0, 4.0, 2.0, 3.0),
        tube_point(9.0, 14.0, -3.0, 5.0),
    ];
    for shape in [
        TubeShape::ROUND,
        TubeShape {
            aspect: 0.4,
            roll: 0.7,
            blade: false,
        },
        TubeShape {
            aspect: 0.8,
            roll: 0.3,
            blade: true,
        },
    ] {
        let found: HashMap<_, _> = tube_shaped(&path, false, shape)
            .unwrap()
            .into_iter()
            .map(|c| (c.cell, c.along))
            .collect();
        for (cell, along) in sculpt::tube_tested_everywhere(&path, shape) {
            assert_eq!(found.get(&cell), Some(&along), "{cell:?} of {shape:?}");
        }
    }
}

#[test]
fn a_big_closed_tube_is_limited_by_its_cells_and_says_so() {
    let ring = |radius: f64, across: f64| -> Vec<TubePoint> {
        (0..=8)
            .map(|step| {
                let angle = f64::from(step) / 8.0 * std::f64::consts::TAU;
                tube_point(across * angle.cos(), across * angle.sin(), 0.0, radius)
            })
            .collect()
    };
    // 165 million box cells, more than twice the old limit of 64 million.
    let cells = tube(&ring(40.0, 48.0), true).unwrap();
    assert!(cells.len() > 1_000_000, "{}", cells.len());
    let huge = tube(&ring(60.0, 80.0), true).unwrap_err();
    assert!(
        huge.contains("2000000") && huge.contains("closed"),
        "{huge}"
    );
    assert!(huge.contains("palette 0"), "{huge}");
}

#[test]
fn smooth_tube_passes_through_its_points() {
    let points = [
        tube_point(0.0, 0.0, 0.0, 1.0),
        tube_point(8.0, 6.0, 0.0, 1.0),
        tube_point(16.0, 0.0, 4.0, 1.0),
    ];
    let cells = tube(&points, true).unwrap();
    for point in &points {
        let at = (point.at[0] as i32, point.at[1] as i32, point.at[2] as i32);
        assert!(cells.iter().any(|c| c.cell == at), "{at:?}");
    }
    // A polyline corner sits on (8, 6, 0); the curve bends past it, so the
    // two differ.
    let straight = tube(&points, false).unwrap();
    assert_ne!(cells.len(), straight.len());
}

#[test]
fn tube_refuses_bad_input_before_work() {
    let one = tube(&[tube_point(0.0, 0.0, 0.0, 1.0)], false).unwrap_err();
    assert!(one.contains("at least 2"), "{one}");
    let thin = tube(
        &[
            tube_point(0.0, 0.0, 0.0, 0.2),
            tube_point(3.0, 0.0, 0.0, 1.0),
        ],
        false,
    )
    .unwrap_err();
    assert!(thin.contains("point 0 radius"), "{thin}");
    let huge = tube(
        &[
            tube_point(0.0, 0.0, 0.0, 128.0),
            tube_point(400.0, 0.0, 0.0, 128.0),
        ],
        false,
    )
    .unwrap_err();
    assert!(
        huge.contains("2000000") || huge.contains("too large"),
        "{huge}"
    );
}

#[test]
fn tube_stripes_go_round_the_axis() {
    let cells = tube(
        &[
            tube_point(0.0, 0.0, 0.0, 4.0),
            tube_point(10.0, 0.0, 0.0, 4.0),
        ],
        false,
    )
    .unwrap();
    let at = |cell: Cell| cells.iter().find(|c| c.cell == cell).unwrap().around;
    let up = at((5, 0, 3));
    let down = at((5, 0, -3));
    assert!(((up - down).abs() - 0.5).abs() < 1e-6, "{up} {down}");
}

#[test]
fn smooth_fills_a_pit_and_removes_a_spike_keeping_colours() {
    let mut cells = HashMap::new();
    for x in -3..=3 {
        for y in -3..=3 {
            for z in -2..=0 {
                cells.insert((x, y, z), if x < 0 { 2 } else { 5 });
            }
        }
    }
    cells.remove(&(1, 1, 0));
    cells.insert((-2, -2, 1), 7);
    let out = smooth(&cells, (-2, -2, 0), (2, 2, 1), 1, 17, 9);
    assert_eq!(out.filled, 1);
    assert_eq!(out.removed, 1);
    assert!(out.writes.contains(&(1, 1, 0, 5)), "{:?}", out.writes);
    assert!(out.writes.contains(&(-2, -2, 1, 0)), "{:?}", out.writes);
    // Flat faces and the slab edges outside the box stay.
    assert_eq!(out.writes.len(), 2);
    assert_eq!(out.iterations, 1);
    let again = smooth(&cells, (-2, -2, 0), (2, 2, 1), 8, 17, 9);
    assert_eq!(again.iterations, 1);
    let off = smooth(&cells, (-2, -2, 0), (2, 2, 1), 1, 27, -1);
    assert!(off.writes.is_empty());
}

#[test]
fn flat_caps_cut_an_exact_cylinder_and_round_caps_stay() {
    let ends = [
        tube_point(0.0, 0.0, 0.0, 12.0),
        tube_point(0.0, 13.0, 0.0, 12.0),
    ];
    let mut want = Vec::new();
    for y in 0..=13 {
        for x in -12i32..=12 {
            for z in -12i32..=12 {
                if x * x + z * z <= 144 {
                    want.push((x, y, z));
                }
            }
        }
    }
    want.sort();
    let flat = tube_capped(&ends, false, TubeShape::ROUND, Caps::Flat).unwrap();
    let mut got: Vec<Cell> = flat.iter().map(|c| c.cell).collect();
    got.sort();
    assert_eq!(got, want);
    // Round caps are the tube as before: half balls past both ends.
    let round = tube_capped(&ends, false, TubeShape::ROUND, Caps::Round).unwrap();
    assert_eq!(round, tube(&ends, false).unwrap());
    let ys: Vec<i32> = round.iter().map(|c| c.cell.1).collect();
    assert_eq!((ys.iter().min(), ys.iter().max()), (Some(&-12), Some(&25)));
    // A flat tube is the round one cut, with the same along and around.
    for cell in &flat {
        assert!(round.contains(cell), "{cell:?}");
    }
}

#[test]
fn flat_caps_need_a_direction_and_make_a_disc_of_half_a_cell() {
    let one = [
        tube_point(3.0, 3.0, 3.0, 4.0),
        tube_point(3.0, 3.0, 3.0, 4.0),
    ];
    let err = tube_capped(&one, false, TubeShape::ROUND, Caps::Flat).unwrap_err();
    assert!(err.contains("flat caps need"), "{err}");
    assert!(tube_capped(&one, true, TubeShape::ROUND, Caps::Flat).is_err());
    // A round tube of one place is still a ball.
    assert!(tube_capped(&one, false, TubeShape::ROUND, Caps::Round).is_ok());
    let disc = tube_capped(
        &[
            tube_point(0.0, 0.0, 0.0, 4.0),
            tube_point(0.0, 0.0, 0.5, 4.0),
        ],
        false,
        TubeShape::ROUND,
        Caps::Flat,
    )
    .unwrap();
    assert!(disc.iter().all(|c| c.cell.2 == 0));
    assert_eq!(disc.len(), 49);
    // Repeated end points do not bring a round end back.
    let repeated = tube_capped(
        &[
            tube_point(0.0, 0.0, 0.0, 3.0),
            tube_point(0.0, 0.0, 0.0, 3.0),
            tube_point(6.0, 0.0, 0.0, 3.0),
            tube_point(6.0, 0.0, 0.0, 3.0),
        ],
        false,
        TubeShape::ROUND,
        Caps::Flat,
    )
    .unwrap();
    assert!(repeated.iter().all(|c| (0..=6).contains(&c.cell.0)));
}

#[test]
fn flat_caps_keep_smooth_curves_bends_and_flat_profiles() {
    // The first span runs straight up y, so its cap plane is y = 0.
    let bent = [
        tube_point(0.0, 0.0, 0.0, 3.0),
        tube_point(0.0, 8.0, 0.0, 3.0),
        tube_point(0.0, 16.0, 0.0, 3.0),
        tube_point(8.0, 24.0, 0.0, 2.0),
    ];
    let round = tube_capped(&bent, true, TubeShape::ROUND, Caps::Round).unwrap();
    let flat = tube_capped(&bent, true, TubeShape::ROUND, Caps::Flat).unwrap();
    assert!(round.iter().any(|c| c.cell.1 < 0));
    assert!(flat.iter().all(|c| c.cell.1 >= 0));
    assert!(flat.iter().any(|c| c.cell == (8, 24, 0)));
    assert!(flat.iter().all(|c| round.contains(c)));
    assert!(flat.len() < round.len());
    // A polyline bend keeps its round joint; only the two ends are cut.
    let corner = [
        tube_point(0.0, 0.0, 0.0, 3.0),
        tube_point(10.0, 0.0, 0.0, 3.0),
        tube_point(10.0, 10.0, 0.0, 3.0),
    ];
    let flat = tube_capped(&corner, false, TubeShape::ROUND, Caps::Flat).unwrap();
    assert!(flat.iter().any(|c| c.cell == (12, -2, 0)));
    assert!(flat.iter().all(|c| c.cell.0 >= 0 && c.cell.1 <= 10));
    for shape in [
        TubeShape {
            aspect: 0.3,
            roll: 0.4,
            blade: false,
        },
        TubeShape {
            aspect: 0.75,
            roll: 0.0,
            blade: true,
        },
    ] {
        let ends = [
            tube_point(0.0, 0.0, 0.0, 4.0),
            tube_point(12.0, 0.0, 0.0, 4.0),
        ];
        let round = tube_capped(&ends, false, shape, Caps::Round).unwrap();
        let flat = tube_capped(&ends, false, shape, Caps::Flat).unwrap();
        assert!(round.iter().any(|c| c.cell.0 < 0 || c.cell.0 > 12));
        let xs: Vec<i32> = flat.iter().map(|c| c.cell.0).collect();
        assert_eq!((xs.iter().min(), xs.iter().max()), (Some(&0), Some(&12)));
        let mid = |cells: &[TubeCell]| cells.iter().filter(|c| c.cell.0 == 6).count();
        assert_eq!(mid(&flat), mid(&round));
    }
}

#[test]
fn flat_tube_lies_flat_rolls_and_tapers_to_a_blade() {
    let ends = [
        tube_point(0.0, 0.0, 0.0, 4.0),
        tube_point(12.0, 0.0, 0.0, 4.0),
    ];
    let flat = TubeShape {
        aspect: 0.25,
        roll: 0.0,
        blade: false,
    };
    let cells = tube_shaped(&ends, false, flat).unwrap();
    let span = |cells: &[TubeCell], axis: usize| {
        let at = |c: &TubeCell| [c.cell.0, c.cell.1, c.cell.2][axis];
        let mid: Vec<_> = cells.iter().filter(|c| c.cell.0 == 6).collect();
        (
            mid.iter().map(|c| at(c)).min().unwrap(),
            mid.iter().map(|c| at(c)).max().unwrap(),
        )
    };
    assert_eq!(span(&cells, 1), (-4, 4));
    assert_eq!(span(&cells, 2), (-1, 1));
    let rolled = tube_shaped(
        &ends,
        false,
        TubeShape {
            roll: 90f64.to_radians(),
            ..flat
        },
    )
    .unwrap();
    assert_eq!(span(&rolled, 1), (-1, 1));
    assert_eq!(span(&rolled, 2), (-4, 4));
    let blade = tube_shaped(
        &ends,
        false,
        TubeShape {
            aspect: 0.75,
            roll: 0.0,
            blade: true,
        },
    )
    .unwrap();
    let thick = |y: i32| {
        blade
            .iter()
            .filter(|c| c.cell.0 == 6 && c.cell.1 == y)
            .count()
    };
    // The binormal of a tube along +X is -Y, so the thick edge is at +Y.
    assert!(thick(3) > thick(-3), "{} {}", thick(3), thick(-3));
    assert_eq!(thick(-3), 1);
    assert!(tube_shaped(
        &ends,
        false,
        TubeShape {
            aspect: 0.0,
            ..flat
        }
    )
    .is_err());
}

fn log(radius: i32, length: i32, slot: u8) -> HashMap<Cell, u8> {
    let mut cells = HashMap::new();
    for x in 0..length {
        for y in -radius..=radius {
            for z in -radius..=radius {
                if y * y + z * z <= radius * radius {
                    cells.insert((x, y, z), slot);
                }
            }
        }
    }
    cells
}

fn break_spec() -> BreakSpec {
    BreakSpec {
        point: [20.0, 0.0, 0.0],
        normal: [1.0, 0.0, 0.0],
        depth: 3.0,
        splinters: Splinters::Count(20),
        length: (4.0, 10.0),
        thickness: 1.0,
        taper: 1.0,
        rim_bias: 0.6,
        bark: Some(2),
        sapwood: vec![3, 4],
        tips: Some(5),
        seed: 7,
    }
}

#[test]
fn break_end_cuts_a_ragged_face_and_grows_splinters() {
    let cells = log(5, 30, 1);
    let spec = break_spec();
    let broken = break_end(&cells, &spec).unwrap();
    assert_eq!(broken, break_end(&cells, &spec).unwrap(), "deterministic");
    let mut after = cells.clone();
    for &(x, y, z, slot) in &broken.writes {
        if slot == 0 {
            after.remove(&(x, y, z));
        } else {
            after.insert((x, y, z), slot as u8);
        }
    }
    // Wood behind the ragged band is untouched; the stump keeps its length.
    for (cell, slot) in &cells {
        if cell.0 < 16 {
            assert_eq!(after.get(cell), Some(slot), "{cell:?}");
        }
    }
    assert!(broken.removed > 0 && broken.splinters == 20);
    // The face is uneven: its depth varies across the section.
    let face: std::collections::HashSet<i32> = (-4..=4)
        .flat_map(|y| (-4..=4).map(move |z| (y, z)))
        .map(|(y, z)| (16..40).find(|x| !after.contains_key(&(*x, y, z))).unwrap())
        .collect();
    assert!(face.len() > 1, "{face:?}");
    // Splinters reach past the plane in sapwood and tip colours.
    assert!(after.iter().any(|(c, s)| c.0 > 23 && *s == 5));
    assert!(after.values().any(|s| *s == 3 || *s == 4));
    // The rim of the face is bark.
    assert!(after
        .iter()
        .any(|(c, s)| c.0 >= 16 && *s == 2 && c.1 * c.1 + c.2 * c.2 >= 16));
}

#[test]
fn break_end_refuses_bad_input() {
    let cells = log(3, 10, 1);
    let mut spec = break_spec();
    spec.normal = [0.0; 3];
    assert!(break_end(&cells, &spec).unwrap_err().contains("normal"));
    let mut spec = break_spec();
    spec.length = (8.0, 4.0);
    assert!(break_end(&cells, &spec).unwrap_err().contains("length"));
    let mut spec = break_spec();
    spec.splinters = Splinters::Count(600);
    assert!(break_end(&cells, &spec).unwrap_err().contains("splinters"));
}

fn scatter_spec() -> ScatterSpec {
    ScatterSpec {
        min: (0, 0, 1),
        max: (9, 9, 30),
        count: 40,
        kinds: PieceKind::ALL.to_vec(),
        size: (1, 3),
        palettes: vec![4, 5],
        seed: 9,
        floor: None,
        clump: 0.5,
        exclude: Exclude::default(),
    }
}

#[test]
fn scatter_skips_pieces_that_would_rest_in_an_excluded_box() {
    let mut ground = HashMap::new();
    for x in -5..15 {
        for y in -5..15 {
            ground.insert((x, y, 0), 1u8);
        }
    }
    let free = scatter(&ground, &scatter_spec()).unwrap();
    let mut spec = scatter_spec();
    spec.exclude = Exclude(vec![Region::spanning((0, 0, 1), (4, 9, 3))]);
    let kept = scatter(&ground, &spec).unwrap();
    assert!(
        kept.skipped > free.skipped,
        "{} vs {}",
        kept.skipped,
        free.skipped
    );
    assert!(kept.placed > 0);
    for &(x, y, z, _) in &kept.writes {
        assert!(
            !spec.exclude.contains((x, y, z)),
            "a piece landed in ({x}, {y}, {z})"
        );
    }
    assert_eq!(kept, scatter(&ground, &spec).unwrap());
}

#[test]
fn scatter_settles_pieces_into_a_heap_on_the_floor() {
    let mut ground = HashMap::new();
    for x in -5..15 {
        for y in -5..15 {
            ground.insert((x, y, 0), 1u8);
        }
    }
    let spec = scatter_spec();
    let done = scatter(&ground, &spec).unwrap();
    assert_eq!(done, scatter(&ground, &spec).unwrap(), "deterministic");
    assert_eq!(done.placed + done.skipped, 40);
    assert!(done.placed > 30, "{}", done.placed);
    let added: HashMap<Cell, u8> = done
        .writes
        .iter()
        .map(|&(x, y, z, slot)| ((x, y, z), slot as u8))
        .collect();
    assert!(added.keys().all(|cell| !ground.contains_key(cell)));
    assert!(added.values().all(|slot| *slot == 4 || *slot == 5));
    // Every piece rests: some cell of the pile sits on the ground, and no
    // cell floats with nothing at all under its column.
    assert!(added.keys().any(|c| c.2 == 1));
    for cell in added.keys() {
        let below = (cell.2 - 1..cell.2).any(|z| {
            ground.contains_key(&(cell.0, cell.1, z)) || added.contains_key(&(cell.0, cell.1, z))
        });
        let any_under = (0..cell.2).any(|z| {
            ground.contains_key(&(cell.0, cell.1, z)) || added.contains_key(&(cell.0, cell.1, z))
        });
        assert!(below || any_under || cell.2 == 1, "{cell:?} floats");
    }
    // A pile: it stacks higher than one piece in the middle.
    assert!(added.keys().map(|c| c.2).max().unwrap() > 3);
}

#[test]
fn scatter_lands_on_the_floor_without_ground_and_refuses_bad_input() {
    let mut spec = scatter_spec();
    spec.floor = Some(5);
    spec.kinds = vec![PieceKind::Pebble];
    let done = scatter(&HashMap::new(), &spec).unwrap();
    assert!(done.writes.iter().all(|w| w.2 >= 5));
    assert!(done.writes.iter().any(|w| w.2 == 5));
    let mut bad = scatter_spec();
    bad.size = (0, 3);
    assert!(scatter(&HashMap::new(), &bad).unwrap_err().contains("size"));
    let mut bad = scatter_spec();
    bad.palettes = vec![];
    assert!(scatter(&HashMap::new(), &bad)
        .unwrap_err()
        .contains("palettes"));
    let mut bad = scatter_spec();
    bad.count = 5000;
    assert!(scatter(&HashMap::new(), &bad)
        .unwrap_err()
        .contains("count"));
}

fn polygon(plane: PolygonPlane, points: &[[f64; 2]], from: i32, to: i32) -> Vec<Cell> {
    polygon_cells(&PolygonSpec {
        plane,
        points: points.to_vec(),
        from,
        to,
    })
    .unwrap()
}

#[test]
fn a_gable_outline_fills_its_rows_and_runs_the_depth() {
    let cells = polygon(
        PolygonPlane::Xz,
        &[[0.0, 0.0], [15.0, 0.0], [8.0, 7.0], [7.0, 7.0]],
        2,
        4,
    );
    // Rows of 16, 14, ... 2 cells, three slices deep along y.
    assert_eq!(cells.len(), 72 * 3);
    let set: std::collections::HashSet<Cell> = cells.into_iter().collect();
    for z in 0..8 {
        for x in -1..17 {
            let inside = (z..=15 - z).contains(&x);
            assert_eq!(set.contains(&(x, 3, z)), inside, "({x}, 3, {z})");
        }
    }
    assert!(!set.contains(&(5, 1, 0)) && !set.contains(&(5, 5, 0)));
}

#[test]
fn the_polygon_planes_put_the_outline_and_depth_on_their_axes() {
    let triangle = [[0.0, 0.0], [4.0, 0.0], [0.0, 4.0]];
    let xy = polygon(PolygonPlane::Xy, &triangle, 7, 7);
    let yz = polygon(PolygonPlane::Yz, &triangle, -2, -2);
    assert_eq!(xy.len(), 15);
    assert!(xy.iter().all(|c| c.2 == 7) && xy.contains(&(4, 0, 7)) && xy.contains(&(0, 4, 7)));
    assert!(yz.iter().all(|c| c.0 == -2) && yz.contains(&(-2, 4, 0)) && yz.contains(&(-2, 0, 4)));
    // from and to in either order.
    assert_eq!(
        polygon(PolygonPlane::Xy, &triangle, 3, 1).len(),
        polygon(PolygonPlane::Xy, &triangle, 1, 3).len()
    );
}

#[test]
fn a_thin_steep_outline_stays_connected() {
    // A blade one cell wide leaning across ten rows.
    let cells = polygon(
        PolygonPlane::Xy,
        &[[0.0, 0.0], [3.0, 10.0], [3.4, 10.0], [0.4, 0.0]],
        0,
        0,
    );
    for y in 0..=10 {
        assert!(cells.iter().any(|c| c.1 == y), "row {y} is empty");
    }
}

#[test]
fn a_polygon_refuses_too_few_points_and_too_many_cells() {
    let few = PolygonSpec {
        plane: PolygonPlane::Xy,
        points: vec![[0.0, 0.0], [1.0, 1.0]],
        from: 0,
        to: 0,
    };
    assert!(polygon_cells(&few).unwrap_err().contains("3..=1024"));
    let big = PolygonSpec {
        plane: PolygonPlane::Xy,
        points: vec![[0.0, 0.0], [999.0, 0.0], [0.0, 999.0]],
        from: 0,
        to: 3,
    };
    assert!(polygon_cells(&big).unwrap_err().contains("2000000"));
}

#[test]
fn the_convex_hull_keeps_the_corners_in_order() {
    let hull = convex_hull(&[(0, 0), (4, 0), (2, 0), (2, 2), (0, 4), (4, 4), (1, 1)]);
    assert_eq!(hull, vec![(0, 0), (4, 0), (4, 4), (0, 4)]);
}

fn generated(min: Cell, max: Cell, gen: Gen) -> std::collections::HashSet<Cell> {
    generate(min, max, &gen)
        .into_iter()
        .map(|(c, _)| c)
        .collect()
}

#[test]
fn a_wedge_rises_one_cell_per_column_toward_its_slope() {
    let ramp = Gen {
        kind: GeneratorKind::Wedge,
        axis: Axis::Z,
        ..Gen::default()
    };
    let cells = generated((0, 0, 0), (4, 1, 4), ramp);
    // Column x has x + 1 cells: the low edge one high, the tall side full.
    for x in 0..5 {
        let height = cells.iter().filter(|c| c.0 == x && c.1 == 0).count();
        assert_eq!(height, x as usize + 1, "column {x}");
    }
    let down = Gen {
        kind: GeneratorKind::Wedge,
        axis: Axis::Z,
        slope: Some((1, false)),
        apex_at_max: false,
        ..Gen::default()
    };
    let cells = generated((0, 0, 0), (1, 4, 4), down);
    // Tall at y 0, hanging from the top: the low edge is the top row.
    assert_eq!(cells.iter().filter(|c| c.0 == 0 && c.1 == 0).count(), 5);
    assert_eq!(cells.iter().filter(|c| c.0 == 0 && c.1 == 4).count(), 1);
    assert!(cells.contains(&(0, 4, 4)) && !cells.contains(&(0, 4, 0)));
}

#[test]
fn a_prism_has_a_flat_side_down_and_fills_its_box() {
    let triangle = Gen {
        kind: GeneratorKind::Prism,
        axis: Axis::Y,
        prism_sides: 3,
        ..Gen::default()
    };
    let cells = generated((0, 0, 0), (10, 2, 10), triangle);
    let row = |z: i32| cells.iter().filter(|c| c.1 == 0 && c.2 == z).count();
    assert_eq!(row(0), 11, "the flat bottom spans the box");
    assert!(
        row(10) <= 2 && row(10) >= 1,
        "the top is a point: {}",
        row(10)
    );
    let square = Gen {
        kind: GeneratorKind::Prism,
        prism_sides: 4,
        ..Gen::default()
    };
    assert_eq!(generated((0, 0, 0), (5, 6, 7), square).len(), 6 * 7 * 8);
    let hexagon = Gen {
        kind: GeneratorKind::Prism,
        axis: Axis::Z,
        ..Gen::default()
    };
    let cells = generated((0, 0, 0), (12, 12, 3), hexagon);
    assert!(cells.contains(&(6, 6, 0)) && !cells.contains(&(0, 0, 0)));
}

#[test]
fn a_wall_hollows_a_closed_kind_and_open_drops_its_caps() {
    let solid = Gen {
        kind: GeneratorKind::Cylinder,
        axis: Axis::Z,
        ..Gen::default()
    };
    let full = generated((0, 0, 0), (9, 9, 9), solid.clone());
    let shell = generated(
        (0, 0, 0),
        (9, 9, 9),
        Gen {
            wall: 1.0,
            ..solid.clone()
        },
    );
    assert!(shell.is_subset(&full) && shell.len() < full.len());
    assert!(!shell.contains(&(4, 4, 5)), "the middle is hollow");
    assert!(
        shell.contains(&(4, 4, 0)) && shell.contains(&(4, 4, 9)),
        "capped"
    );
    assert!(shell.contains(&(0, 4, 5)), "the side wall");
    // Watertight: no hollow cell touches the outside by a face.
    for &(x, y, z) in &full {
        if shell.contains(&(x, y, z)) {
            continue;
        }
        for n in [
            (1, 0, 0),
            (-1, 0, 0),
            (0, 1, 0),
            (0, -1, 0),
            (0, 0, 1),
            (0, 0, -1),
        ] {
            let next = (x + n.0, y + n.1, z + n.2);
            assert!(full.contains(&next), "{next:?} leaks");
        }
    }
    let pot = generated(
        (0, 0, 0),
        (9, 9, 9),
        Gen {
            wall: 1.0,
            open_max: true,
            ..solid.clone()
        },
    );
    assert!(!pot.contains(&(4, 4, 9)), "open at the top");
    assert!(
        pot.contains(&(4, 4, 0)) && pot.contains(&(0, 4, 9)),
        "base and rim"
    );
    let thick = generated(
        (0, 0, 0),
        (15, 15, 15),
        Gen {
            kind: GeneratorKind::Ellipsoid,
            wall: 3.0,
            ..Gen::default()
        },
    );
    // Three cells deep along an axis, from the surface inward.
    assert!(thick.contains(&(2, 7, 7)) && !thick.contains(&(3, 7, 7)));
    // A kind that is not closed ignores wall.
    let tree = Gen {
        kind: GeneratorKind::Tree,
        axis: Axis::Z,
        ..Gen::default()
    };
    assert_eq!(
        generated(
            (0, 0, 0),
            (11, 11, 15),
            Gen {
                wall: 2.0,
                ..tree.clone()
            }
        ),
        generated((0, 0, 0), (11, 11, 15), tree)
    );
}
