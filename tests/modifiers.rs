use super::*;

fn scene() -> Session {
    let mut doc = Session::new();
    doc.objects[0].cells = [((0, 0, 0), 1), ((1, 0, 0), 2), ((1, 1, 0), 1)]
        .into_iter()
        .collect();
    doc.add_modifier_stack(0).unwrap();
    doc
}

fn push(doc: &mut Session, op: Op) {
    doc.edit_modifiers(0, |stack| {
        stack.modifiers.push(Modifier { op, enabled: true });
        Ok(())
    })
    .unwrap();
}

fn sorted(cells: &Cells) -> Vec<(Cell, u8)> {
    let mut list: Vec<_> = cells.iter().map(|(c, s)| (*c, *s)).collect();
    list.sort();
    list
}

#[test]
fn mirror_touches_the_far_side_and_keeps_existing_voxels() {
    let mut doc = scene();
    push(&mut doc, Op::Mirror { axis: 0, at: None });
    assert_eq!(
        sorted(&doc.objects[0].cells),
        [
            ((0, 0, 0), 1),
            ((1, 0, 0), 2),
            ((1, 1, 0), 1),
            ((2, 0, 0), 2),
            ((2, 1, 0), 1),
            ((3, 0, 0), 1)
        ]
    );
    // A plane through the model (the edge between x 0 and 1) leaves
    // voxels where the copy lands: (1, 0, 0) lands on (0, 0, 0), which
    // keeps slot 1.
    doc.edit_modifiers(0, |stack| {
        stack.modifiers[0].op = Op::Mirror {
            axis: 0,
            at: Some(1),
        };
        Ok(())
    })
    .unwrap();
    assert_eq!(
        sorted(&doc.objects[0].cells),
        [
            ((0, 0, 0), 1),
            ((0, 1, 0), 1),
            ((1, 0, 0), 2),
            ((1, 1, 0), 1)
        ]
    );
}

#[test]
fn turning_modifiers_off_restores_the_exact_source() {
    let mut doc = scene();
    let source = doc.objects[0].cells.clone();
    push(&mut doc, Op::Mirror { axis: 1, at: None });
    push(&mut doc, Op::Recolor { from: 1, to: 5 });
    assert_ne!(doc.objects[0].cells.len(), source.len());
    doc.edit_modifiers(0, |stack| {
        stack.enabled = false;
        Ok(())
    })
    .unwrap();
    assert!(doc.objects[0].cells.same(&source));
    doc.edit_modifiers(0, |stack| {
        stack.enabled = true;
        for m in &mut stack.modifiers {
            m.enabled = false;
        }
        Ok(())
    })
    .unwrap();
    assert!(doc.objects[0].cells == source);
    // The source never changed underneath.
    assert!(doc.objects[0]
        .modifiers
        .as_ref()
        .unwrap()
        .source
        .same(&source));
}

#[test]
fn reordering_changes_the_result_and_each_change_is_one_undo_step() {
    let mut doc = scene();
    push(&mut doc, Op::Recolor { from: 1, to: 2 });
    push(&mut doc, Op::Recolor { from: 2, to: 3 });
    // 1 -> 2 -> 3: everything ends as 3.
    assert!(doc.objects[0].cells.values().all(|s| *s == 3));
    let chained = doc.objects[0].cells.clone();
    doc.edit_modifiers(0, |stack| {
        stack.modifiers.swap(0, 1);
        Ok(())
    })
    .unwrap();
    // 2 -> 3 first, then 1 -> 2: the old 2 is 3, the old 1s are 2.
    assert_eq!(
        sorted(&doc.objects[0].cells),
        [((0, 0, 0), 2), ((1, 0, 0), 3), ((1, 1, 0), 2)]
    );
    doc.undo();
    assert!(doc.objects[0].cells == chained);
    assert_eq!(
        doc.objects[0].modifiers.as_ref().unwrap().modifiers[0].op,
        Op::Recolor { from: 1, to: 2 }
    );
    // After undo the stack still runs: the cells are its result again.
    assert!(!doc.modifiers_edited(0));
    doc.undo();
    doc.undo();
    doc.undo();
    assert!(doc.objects[0].modifiers.is_none());
}

#[test]
fn hand_edits_block_the_stack_until_baked_or_removed() {
    let mut doc = scene();
    let source = doc.objects[0].cells.clone();
    push(&mut doc, Op::Mirror { axis: 0, at: None });
    doc.begin_edit();
    doc.objects[0].cells.insert((9, 9, 9), 4);
    doc.end_edit();
    assert!(doc.modifiers_edited(0));
    let edited = doc.objects[0].cells.clone();
    assert!(doc
        .edit_modifiers(0, |stack| {
            stack.enabled = false;
            Ok(())
        })
        .unwrap_err()
        .contains("Bake"));
    assert!(doc.objects[0].cells == edited);
    // Bake keeps the edit.
    doc.bake_modifiers(0).unwrap();
    assert!(doc.objects[0].modifiers.is_none() && doc.objects[0].cells == edited);
    doc.undo();
    // Remove goes back to the source.
    doc.remove_modifier_stack(0).unwrap();
    assert!(doc.objects[0].modifiers.is_none() && doc.objects[0].cells == source);
}

#[test]
fn invalid_or_out_of_world_stacks_change_nothing() {
    let mut doc = scene();
    let before = doc.objects[0].clone();
    let undo = doc.can_undo();
    for op in [
        Op::Mirror { axis: 3, at: None },
        Op::Recolor { from: 0, to: 2 },
        Op::Mirror {
            axis: 0,
            at: Some(1000),
        },
    ] {
        assert!(doc
            .edit_modifiers(0, |stack| {
                stack.modifiers.push(Modifier { op, enabled: true });
                Ok(())
            })
            .is_err());
        assert!(doc.objects[0] == before && doc.can_undo() == undo);
    }
    assert!(doc.add_modifier_stack(0).is_err());
    assert!(doc.edit_modifiers(5, |_| Ok(())).is_err());
}

/// A solid box of slot 1 with one slot-3 cell in its top face, for the shaping
/// modifiers.
fn block() -> Session {
    let mut doc = Session::new();
    doc.objects[0].cells = Cells::default();
    for x in 0..8 {
        for y in 0..8 {
            for z in 0..8 {
                doc.objects[0].cells.insert((x, y, z), 1);
            }
        }
    }
    doc.objects[0].cells.insert((3, 3, 7), 3);
    doc.add_modifier_stack(0).unwrap();
    doc
}

#[test]
fn array_repeats_the_input_and_earlier_copies_win() {
    let mut doc = scene();
    push(
        &mut doc,
        Op::Array {
            count: 3,
            offset: [1, 0, 0],
        },
    );
    // The copies overlap by one cell; each cell keeps the first slot it got.
    assert_eq!(
        sorted(&doc.objects[0].cells),
        [
            ((0, 0, 0), 1),
            ((1, 0, 0), 2),
            ((1, 1, 0), 1),
            ((2, 0, 0), 2),
            ((2, 1, 0), 1),
            ((3, 0, 0), 2),
            ((3, 1, 0), 1)
        ]
    );
}

#[test]
fn bevel_rounds_corners_and_keeps_faces_and_slots() {
    let mut doc = block();
    push(&mut doc, Op::Bevel { size: 1 });
    let cells = &doc.objects[0].cells;
    assert!(!cells.contains_key(&(0, 0, 0)), "a corner goes");
    assert!(cells.contains_key(&(4, 4, 0)), "a face stays");
    assert!(cells.len() < 512);
    assert!(cells.values().all(|s| *s == 1 || *s == 3));
}

#[test]
fn noise_is_the_same_for_a_seed_and_differs_for_another() {
    let run = |seed| {
        let mut doc = block();
        push(
            &mut doc,
            Op::Noise {
                amplitude: 2.0,
                scale: 4.0,
                seed,
            },
        );
        sorted(&doc.objects[0].cells)
    };
    let (a, b) = (run(7), run(7));
    assert_eq!(a, b);
    assert_ne!(a, run(8));
    assert!(a.iter().all(|(_, s)| *s == 1 || *s == 3), "slots are kept");
}

#[test]
fn smooth_fills_a_pit_like_the_smooth_tool() {
    let mut doc = block();
    // A pit in the top face, set before the stack keeps its source.
    doc.remove_modifier_stack(0).unwrap();
    doc.objects[0].cells.remove(&(4, 4, 7));
    doc.add_modifier_stack(0).unwrap();
    push(
        &mut doc,
        Op::Smooth {
            iterations: 1,
            fill_at: 17,
            remove_at: -1,
        },
    );
    assert_eq!(doc.objects[0].cells.get(&(4, 4, 7)), Some(&1));
    doc.undo();
    assert!(!doc.objects[0].cells.contains_key(&(4, 4, 7)));
}

#[test]
fn an_array_leaving_the_world_is_refused_and_rolled_back() {
    let mut doc = scene();
    let before = sorted(&doc.objects[0].cells);
    let refused = doc.edit_modifiers(0, |stack| {
        stack.modifiers.push(Modifier {
            op: Op::Array {
                count: 64,
                offset: [100, 0, 0],
            },
            enabled: true,
        });
        Ok(())
    });
    assert!(refused.is_err());
    assert_eq!(sorted(&doc.objects[0].cells), before);
    assert!(doc.objects[0]
        .modifiers
        .as_ref()
        .unwrap()
        .modifiers
        .is_empty());
    for op in [
        Op::Array {
            count: 1,
            offset: [1, 0, 0],
        },
        Op::Array {
            count: 3,
            offset: [0, 0, 0],
        },
        Op::Bevel { size: 0 },
        Op::Noise {
            amplitude: 0.1,
            scale: 8.0,
            seed: 0,
        },
        Op::Smooth {
            iterations: 9,
            fill_at: 17,
            remove_at: 9,
        },
    ] {
        let result = doc.edit_modifiers(0, |stack| {
            stack.modifiers.push(Modifier { op, enabled: true });
            Ok(())
        });
        assert!(result.is_err(), "{op:?}");
    }
}

#[test]
fn a_stack_past_one_full_model_of_cells_is_refused() {
    let mut doc = Session::new();
    let side = 128;
    doc.objects[0].cells = (0..side * side * 8)
        .map(|i| ((i % side, i / side % side, i / (side * side)), 1u8))
        .collect::<HashMap<_, _>>()
        .into();
    let before = sorted(&doc.objects[0].cells);
    doc.add_modifier_stack(0).unwrap();
    // 131,072 cells, 64 copies 8 apart in z: 8.4M, under the limit.
    let error = doc
        .edit_modifiers(0, |stack| {
            stack.modifiers.push(Modifier {
                op: Op::Array {
                    count: 64,
                    offset: [0, 0, 8],
                },
                enabled: true,
            });
            stack.modifiers.push(Modifier {
                op: Op::Array {
                    count: 3,
                    offset: [0, 0, 600],
                },
                enabled: true,
            });
            Ok(())
        })
        .unwrap_err();
    assert!(error.contains("limit"), "{error}");
    assert_eq!(sorted(&doc.objects[0].cells), before);
}

fn line_stack(len: i32, ops: Vec<Op>) -> Stack {
    Stack {
        source: (0..len)
            .map(|x| ((x, 0, 0), 1u8))
            .collect::<HashMap<_, _>>()
            .into(),
        modifiers: ops
            .into_iter()
            .map(|op| Modifier { op, enabled: true })
            .collect(),
        enabled: true,
        result: Cells::default(),
    }
}

/// The voxel limit at its edges, with a small limit: disjoint copies reach
/// it exactly and fail one past it, overlapping copies within it pass
/// whatever their count, chains stop as they pass it, a mirror counts what
/// it adds, and an earlier copy keeps its cells where copies overlap.
#[test]
fn the_voxel_limit_holds_at_its_edges() {
    let array = |count, x| Op::Array {
        count,
        offset: [x, 0, 0],
    };
    let run = |stack: &Stack, limit| stack.evaluate_within((0, 0, 0), limit);
    // 10 cells, 10 disjoint copies: exactly 100.
    assert_eq!(
        run(&line_stack(10, vec![array(10, 10)]), 100)
            .unwrap()
            .len(),
        100
    );
    // Known disjoint, the total is refused before any copy is made.
    let error = run(&line_stack(10, vec![array(11, 10)]), 100).unwrap_err();
    assert!(error.contains("110"), "{error}");
    // Overlapping copies a cell apart add one cell each.
    assert_eq!(
        run(&line_stack(10, vec![array(64, 1)]), 100).unwrap().len(),
        73
    );
    // Overlapping copies are stopped as they pass the limit, not after.
    let error = run(&line_stack(10, vec![array(64, 1), array(64, 1)]), 100).unwrap_err();
    assert!(error.contains("101"), "{error}");
    // In a chain whose second array interleaves with the first, growth
    // stops one cell past the limit.
    let chain = line_stack(10, vec![array(64, 100), array(64, 1000)]);
    assert!(run(&chain, 1000).unwrap_err().contains("1001"));
    // A mirror counts only what it adds.
    let mirror = |at| Op::Mirror {
        axis: 0,
        at: Some(at),
    };
    assert_eq!(
        run(&line_stack(50, vec![mirror(50)]), 100).unwrap().len(),
        100
    );
    assert!(run(&line_stack(51, vec![mirror(51)]), 100).is_err());
    assert_eq!(
        run(&line_stack(50, vec![mirror(25)]), 50).unwrap().len(),
        50
    );
    // The earlier copy keeps its colour where a later one lands on it.
    let mut stack = line_stack(4, vec![array(3, 2)]);
    stack.source = [
        ((0, 0, 0), 1),
        ((1, 0, 0), 1),
        ((2, 0, 0), 7),
        ((3, 0, 0), 7),
    ]
    .into_iter()
    .collect::<HashMap<_, _>>()
    .into();
    let cells = run(&stack, 100).unwrap();
    assert_eq!(cells[&(2, 0, 0)], 7);
    assert_eq!(cells[&(4, 0, 0)], 7);
    // A plane past the world, as a file might hold, is refused, not
    // overflowed.
    assert!(run(&line_stack(4, vec![mirror(i32::MAX)]), 100).is_err());
}

/// A Smooth, Noise, or Bevel past its region limit names itself and says
/// what to change, not "a smaller region".
#[test]
fn a_spread_stack_says_which_modifier_and_what_to_change() {
    let stack = line_stack(
        4,
        vec![
            Op::Array {
                count: 2,
                offset: [0, 1024, 0],
            },
            Op::Array {
                count: 2,
                offset: [0, 0, 1024],
            },
            Op::Smooth {
                iterations: 1,
                fill_at: 17,
                remove_at: 9,
            },
        ],
    );
    let error = stack.evaluate((0, 0, 0)).unwrap_err();
    assert!(error.starts_with("Smooth (modifier 3 of 3)"), "{error}");
    assert!(error.contains("put Smooth before Array"), "{error}");
}

/// Wait for the session's job to land, as the window's frames would.
fn settle(doc: &mut Session) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while doc.poll_modifier_job() {
        assert!(
            std::time::Instant::now() < deadline,
            "the job never finished"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

fn box_doc() -> Session {
    let mut doc = Session::new();
    doc.replace_empty();
    doc.objects[0].cells = (0..6)
        .flat_map(|x| (0..4).flat_map(move |y| (0..3).map(move |z| ((x, y, z), 2u8))))
        .collect::<HashMap<_, _>>()
        .into();
    doc.add_modifier_stack(0).unwrap();
    doc
}

/// A window edit runs on a worker and lands as `edit_modifiers` would: the
/// same voxels, one undo step; edits made while it runs build on it.
#[test]
fn a_worker_edit_lands_like_a_direct_one() {
    let push = |op: Op| {
        move |stack: &mut Stack| {
            stack.modifiers.push(Modifier { op, enabled: true });
            Ok(())
        }
    };
    let mirror = Op::Mirror { axis: 0, at: None };
    let recolor = Op::Recolor { from: 2, to: 7 };
    let mut direct = box_doc();
    direct.edit_modifiers(0, push(mirror)).unwrap();
    direct.edit_modifiers(0, push(recolor)).unwrap();

    let mut doc = box_doc();
    doc.start_modifier_edit(0, push(mirror)).unwrap();
    // Before the first lands, the second builds on its stack.
    doc.start_modifier_edit(0, push(recolor)).unwrap();
    assert_eq!(doc.modifier_job().unwrap().1.modifiers.len(), 2);
    settle(&mut doc);
    assert_eq!(*doc.objects[0].cells, *direct.objects[0].cells);
    assert!(!doc.modifiers_edited(0));
    doc.undo();
    assert!(doc.objects[0]
        .modifiers
        .as_ref()
        .unwrap()
        .modifiers
        .is_empty());
}

/// Cancel, Undo, or a hand edit while a change runs leaves the document as
/// it is: the result never lands on voxels it was not made from.
#[test]
fn a_stale_or_cancelled_worker_edit_does_not_land() {
    let push = |stack: &mut Stack| {
        stack.modifiers.push(Modifier {
            op: Op::Recolor { from: 2, to: 9 },
            enabled: true,
        });
        Ok(())
    };
    let mut doc = box_doc();
    let before = doc.objects[0].cells.clone();
    doc.start_modifier_edit(0, push).unwrap();
    doc.cancel_modifier_job();
    assert!(!doc.poll_modifier_job());
    assert!(doc.objects[0].cells.same(&before));

    doc.start_modifier_edit(0, push).unwrap();
    doc.objects[0].cells.insert((40, 0, 0), 3);
    let edited = doc.objects[0].cells.clone();
    settle(&mut doc);
    assert!(doc.objects[0].cells.same(&edited));
    assert!(doc.status.contains("changed while the modifiers ran"));
}

/// A stack that takes a while stops soon after it is cancelled: well
/// before it would have finished.
#[test]
fn cancelling_stops_a_long_stack_between_copies() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let source: HashMap<Cell, u8> = (0..100)
        .flat_map(|x| (0..100).flat_map(move |y| (0..20).map(move |z| ((x, y, z), 2u8))))
        .collect();
    let mut stack = line_stack(
        1,
        vec![Op::Array {
            count: 64,
            offset: [0, 0, 1],
        }],
    );
    stack.source = source.into();
    let started = std::time::Instant::now();
    stack.evaluate((0, 0, 0)).unwrap();
    let full = started.elapsed();

    let cancel = std::sync::Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let work = stack.clone();
    let worker =
        std::thread::spawn(move || work.evaluate_until((0, 0, 0), super::MAX_STACK_CELLS, &flag));
    std::thread::sleep(full / 8);
    let stopped = std::time::Instant::now();
    cancel.store(true, Ordering::Relaxed);
    assert_eq!(worker.join().unwrap().unwrap_err(), super::CANCELLED);
    assert!(
        stopped.elapsed() < full / 2,
        "{:?} of {full:?}",
        stopped.elapsed()
    );
    // Set before the start, nothing runs.
    assert_eq!(
        stack
            .evaluate_until((0, 0, 0), super::MAX_STACK_CELLS, &cancel)
            .unwrap_err(),
        super::CANCELLED
    );
}
