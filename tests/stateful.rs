//! Seeded sequences of document edits, with a reference of the document's
//! content after every committed step: Undo and Redo must return to the
//! references, a refused edit must change nothing, and saving and reopening
//! must keep the content. A failure prints the seed, the shortest sequence
//! found that still fails, and the first difference.

use super::Session;
use crate::remote::apply;
use serde_json::{json, Value};

/// One step, as data, so a failing sequence can be replayed and shortened.
#[derive(Clone, Debug)]
enum Step {
    Add {
        name: usize,
        at: [i32; 3],
    },
    Duplicate(usize),
    Rename(usize, usize),
    Move(usize, [i32; 3]),
    Paint {
        object: usize,
        min: [i32; 3],
        size: i32,
        slot: u8,
    },
    Stack(usize, Vec<usize>),
    Toggle(usize),
    Reverse(usize),
    Script(usize),
    Regenerate(usize),
    Bake(usize),
    Drop(usize),
    Remove(usize),
    Undo,
    Redo,
    Reopen,
}

const NAMES: [&str; 3] = ["a", "b", "c"];

fn modifier(kind: usize) -> Value {
    match kind % 7 {
        0 => json!({"type": "mirror", "axis": "x"}),
        1 => json!({"type": "recolor", "from": 2, "to": 6}),
        2 => json!({"type": "array", "count": 2, "offset": [0, 7, 0]}),
        3 => json!({"type": "noise", "amplitude": 1.5, "scale": 3, "seed": kind as u64}),
        4 => json!({"type": "smooth"}),
        5 => json!({"type": "bevel", "size": 1}),
        _ => json!({"type": "mirror", "axis": "z", "at": 2}),
    }
}

/// A small generator, so a seed gives the same steps on every machine.
struct Rng(u64);

impl Rng {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) % n as u64) as usize
    }

    fn step(&mut self, objects: usize) -> Step {
        let o = self.next(objects.max(1));
        let small = |r: &mut Rng| r.next(9) as i32 - 4;
        match self.next(16) {
            0 => Step::Add {
                name: self.next(3),
                at: [small(self) * 10, small(self) * 10, 0],
            },
            1 => Step::Duplicate(o),
            2 => Step::Rename(o, self.next(3)),
            3 => Step::Move(o, [small(self), small(self), small(self)]),
            4 => Step::Paint {
                object: o,
                min: [small(self), small(self), self.next(3) as i32],
                size: 1 + self.next(3) as i32,
                slot: [2, 3, 5][self.next(3)],
            },
            5 => {
                let count = 1 + self.next(3);
                Step::Stack(o, (0..count).map(|_| self.next(7)).collect())
            }
            6 => Step::Toggle(o),
            7 => Step::Reverse(o),
            8 => Step::Script(o),
            9 => Step::Bake(o),
            10 => Step::Drop(o),
            11 => Step::Remove(o),
            12 => Step::Undo,
            13 => Step::Redo,
            14 => Step::Regenerate(o),
            _ => Step::Reopen,
        }
    }
}

/// What a step changes: each object's name, visibility, world cells, stack,
/// and script, in a fixed order. `edited` is kept apart: reopening decides
/// it by content, the session by identity.
type Content = Vec<(String, Option<bool>, String)>;

fn content(doc: &mut Session) -> Content {
    let mut out: Content = (0..doc.objects.len())
        .map(|i| {
            let mut stack = apply(doc, "modifiers.get", &json!({"object": i})).unwrap();
            let edited = stack["edited"].as_bool();
            for key in ["object", "edited", "name"] {
                stack.as_object_mut().unwrap().remove(key);
            }
            let object = &doc.objects[i];
            let t = object.translation;
            // A mirror plane is local, as the cells are: a reopened file
            // moves both, so compare it in the world.
            if let Some(list) = stack["modifiers"]["modifiers"].as_array_mut() {
                for m in list.iter_mut().filter(|m| m["at"].is_i64()) {
                    let axis = ["x", "y", "z"]
                        .iter()
                        .position(|a| m["axis"] == *a)
                        .unwrap();
                    let shift = [t.0, t.1, t.2][axis];
                    m["at"] = json!(m["at"].as_i64().unwrap() + i64::from(shift));
                }
            }
            let mut cells: Vec<_> = object
                .cells
                .iter()
                .map(|(c, s)| (c.0 + t.0, c.1 + t.1, c.2 + t.2, *s))
                .collect();
            cells.sort();
            let text = json!({
                "name": object.name,
                "hidden": object.hidden,
                "cells": cells,
                "stack": stack,
                "script": object.script.source,
            })
            .to_string();
            (text, edited, format!("{:?}", t))
        })
        .collect();
    out.sort();
    out
}

fn reopen(doc: &Session) -> Session {
    let mut loaded = Session::new();
    loaded.import_bytes(&doc.vox_bytes().unwrap()).unwrap();
    loaded
}

/// Apply one step; `Err` is an edit the document refused.
fn apply_step(doc: &mut Session, step: &Step) -> Result<(), String> {
    let count = doc.objects.len();
    let fits = |o: usize| (o < count).then_some(o).ok_or("no such object".to_string());
    match step {
        Step::Add { name, at } => apply(
            doc,
            "object.add",
            &json!({"position": at, "name": NAMES[*name]}),
        )
        .map(|_| ()),
        Step::Duplicate(o) => {
            doc.selected = fits(*o)?;
            doc.duplicate_object();
            Ok(())
        }
        Step::Rename(o, name) => apply(
            doc,
            "object.set",
            &json!({"index": fits(*o)?, "name": NAMES[*name]}),
        )
        .map(|_| ()),
        Step::Move(o, at) => apply(
            doc,
            "object.set",
            &json!({"index": fits(*o)?, "position": at}),
        )
        .map(|_| ()),
        Step::Paint {
            object,
            min,
            size,
            slot,
        } => {
            doc.selected = fits(*object)?;
            let max = [min[0] + size, min[1] + size, min[2] + size];
            let fill = crate::ops::by_tool("fill_box").unwrap().method;
            apply(doc, fill, &json!({"min": min, "max": max, "palette": slot})).map(|_| ())
        }
        Step::Stack(o, kinds) => {
            let modifiers: Vec<Value> = kinds.iter().map(|k| modifier(*k)).collect();
            apply(
                doc,
                "modifiers.set",
                &json!({"object": fits(*o)?, "modifiers": modifiers}),
            )
            .map(|_| ())
        }
        Step::Toggle(o) | Step::Reverse(o) => {
            let o = fits(*o)?;
            let got = apply(doc, "modifiers.get", &json!({"object": o}))?;
            let Some(stack) = got["modifiers"].as_object() else {
                return Err("no stack".into());
            };
            let mut modifiers = stack["modifiers"].as_array().unwrap().clone();
            let mut enabled = stack["enabled"].as_bool().unwrap();
            if matches!(step, Step::Toggle(_)) {
                enabled = !enabled;
            } else {
                modifiers.reverse();
            }
            apply(
                doc,
                "modifiers.set",
                &json!({"object": o, "modifiers": modifiers, "enabled": enabled}),
            )
            .map(|_| ())
        }
        Step::Script(o) => {
            let o = fits(*o)?;
            apply(
                doc,
                "script.set",
                &json!({"object": o, "source": "fill_box(0, 0, 0, 2, 1, 3, 4);"}),
            )
            .map(|_| ())
        }
        Step::Regenerate(o) => {
            apply(doc, "script.regenerate", &json!({"object": fits(*o)?})).map(|_| ())
        }
        Step::Bake(o) => doc.bake_modifiers(fits(*o)?),
        Step::Drop(o) => doc.remove_modifier_stack(fits(*o)?),
        Step::Remove(o) => {
            if count < 2 {
                return Err("the last object stays".into());
            }
            apply(doc, "object.remove", &json!({"index": fits(*o)?})).map(|_| ())
        }
        Step::Undo | Step::Redo | Step::Reopen => unreachable!(),
    }
}

/// Run `steps`, checking every one; the first failure in words.
fn run(steps: &[Step]) -> Result<(), String> {
    let mut doc = Session::new();
    doc.replace_empty();
    let fill = crate::ops::by_tool("fill_box").unwrap().method;
    apply(
        &mut doc,
        fill,
        &json!({"min": [0, 0, 0], "max": [3, 2, 2], "palette": 2}),
    )
    .unwrap();
    doc.objects[0].name = "a".into();
    // Start with no history: the setup is not a step.
    let mut doc = reopen(&doc);
    let mut history = vec![content(&mut doc)];
    let mut at = 0;
    for (index, step) in steps.iter().enumerate() {
        let fail = |what: String| format!("step {index} {step:?}: {what}");
        match step {
            Step::Undo => {
                if !doc.can_undo() {
                    continue;
                }
                doc.undo();
                if at == 0 {
                    return Err(fail("Undo went past the first reference".into()));
                }
                at -= 1;
            }
            Step::Redo => {
                if at + 1 >= history.len() {
                    continue;
                }
                doc.redo();
                at += 1;
            }
            Step::Reopen => {
                // A save writes every non-empty object and every object
                // with a modifier stack, whose result may be empty
                // (docs/mcp.md); only a blank object may be left out.
                let mut before = content(&mut doc);
                before.retain(|o| !blank(&o.0));
                if let Err(error) = doc.vox_bytes() {
                    // Only a document with nothing to write is refused, as
                    // a new one is; loaded objects keep their empty models.
                    let empty = doc
                        .objects
                        .iter()
                        .all(|o| o.cells.is_empty() && o.file.is_none() && o.modifiers.is_none());
                    if !empty || !error.contains("empty") {
                        return Err(fail(format!("the save failed: {error}")));
                    }
                    continue;
                }
                let mut loaded = reopen(&doc);
                // The order of the objects that were written is kept.
                let order = |d: &Session| {
                    d.objects
                        .iter()
                        .filter(|o| !o.cells.is_empty() || o.modifiers.is_some())
                        .map(|o| o.name.clone())
                        .collect::<Vec<_>>()
                };
                if order(&doc) != order(&loaded) {
                    return Err(fail(format!(
                        "order {:?} reopened as {:?}",
                        order(&doc),
                        order(&loaded)
                    )));
                }
                let after = content(&mut loaded);
                // A file holds one model at least, so an all-empty document
                // reopens with one empty object.
                let text = |c: &Content| {
                    c.iter()
                        .map(|o| o.0.clone())
                        .filter(|o| !blank(o))
                        .collect::<Vec<_>>()
                };
                if text(&before) != text(&after) {
                    return Err(fail(first_difference(&text(&before), &text(&after))));
                }
                // A stack the session sees untouched must open untouched.
                for (b, a) in before.iter().zip(&after) {
                    if b.1 == Some(false) && a.1 != Some(false) {
                        return Err(fail(format!(
                            "an untouched stack opened as edited: {}",
                            b.0
                        )));
                    }
                }
                if !loaded.load_warnings.is_empty() {
                    return Err(fail(format!("warnings: {:?}", loaded.load_warnings)));
                }
                doc = loaded;
                history = vec![after];
                at = 0;
                continue;
            }
            _ => {
                let before = content(&mut doc);
                let result = apply_step(&mut doc, step);
                if std::env::var_os("STATEFUL_STATS").is_some() {
                    let kind = format!("{step:?}");
                    let kind = kind.split(['(', ' ']).next().unwrap();
                    eprintln!("STAT {kind} {}", result.is_ok());
                }
                match result {
                    Ok(()) => {
                        let now = content(&mut doc);
                        if now != before {
                            history.truncate(at + 1);
                            history.push(now);
                            at += 1;
                        }
                    }
                    Err(_) => {
                        let now = content(&mut doc);
                        if now != before {
                            return Err(fail("a refused edit changed the document".into()));
                        }
                    }
                }
                continue;
            }
        }
        let now = content(&mut doc);
        // In one session an object's position counts too.
        let text = |c: &Content| {
            c.iter()
                .map(|o| format!("{} at {}", o.0, o.2))
                .collect::<Vec<_>>()
        };
        if text(&now) != text(&history[at]) {
            return Err(fail(first_difference(&text(&history[at]), &text(&now))));
        }
    }
    Ok(())
}

/// An object a save may leave out: no voxels and no modifier stack (the
/// content of [`content`], whose `sourceVoxels` is null without a stack).
/// An empty object with a stack is not blank: losing it loses its source.
fn blank(text: &str) -> bool {
    text.contains("\"cells\":[]") && text.contains("\"sourceVoxels\":null")
}

fn first_difference(want: &[String], got: &[String]) -> String {
    if want.len() != got.len() {
        return format!("{} objects instead of {}", got.len(), want.len());
    }
    let (w, g) = want.iter().zip(got).find(|(w, g)| w != g).unwrap();
    format!("expected {w}\n     got {g}")
}

/// Drop steps one at a time while the sequence still fails.
fn shorten(mut steps: Vec<Step>) -> Vec<Step> {
    let mut i = 0;
    while i < steps.len() {
        let mut fewer = steps.clone();
        fewer.remove(i);
        if run(&fewer).is_err() {
            steps = fewer;
        } else {
            i += 1;
        }
    }
    steps
}

fn sequence(seed: u64, length: usize) -> Vec<Step> {
    let mut rng = Rng(seed);
    // Object counts drift; indices past the end are refused and checked.
    (0..length).map(|_| rng.step(4)).collect()
}

fn check(seeds: std::ops::Range<u64>, length: usize) {
    for seed in seeds {
        let steps = sequence(seed, length);
        if let Err(error) = run(&steps) {
            let short = shorten(steps);
            let last = run(&short).unwrap_err();
            panic!(
                "seed {seed}: {error}\nshortest failing sequence ({} steps): {short:#?}\nits failure: {last}",
                short.len()
            );
        }
    }
}

#[test]
fn seeded_edit_sequences_keep_undo_redo_and_files_consistent() {
    check(0..40, 40);
}

/// A longer run for local use: `cargo test -- --ignored stateful`.
#[test]
#[ignore = "long: 400 sequences of 80 steps"]
fn stateful_long_run() {
    check(1000..1400, 80);
}
