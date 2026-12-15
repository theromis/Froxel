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
