//! The active object's modifier stack: Mirror and Recolor over an
//! immutable source, evaluated again on every change.

use egui::{DragValue, RichText, Ui};

use super::*;
use crate::state::modifiers::{Modifier, Op, Stack, AXES};

enum Change {
    Add,
    Push(Op),
    Set(usize, Modifier),
    Move(usize, usize),
    Remove(usize),
    Enable(bool),
    Bake,
    Drop,
}

pub(super) fn modifiers(ui: &mut Ui, session: &mut Session) {
    section(ui, "Modifiers");
    let index = session.selected;
    let Some(object) = session.objects.get(index) else {
        return;
    };
    let mut change = None;
    let mut dragging = false;
    match object.modifiers.clone() {
        None => {
            ui.label(
                RichText::new("Mirror and recolor without losing the original voxels.")
                    .small()
                    .color(DIM),
            );
            if ui
                .add_enabled(
                    !object.cells.is_empty(),
                    egui::Button::new("Add modifier stack"),
                )
                .on_hover_text("Keep the current voxels as the source and add modifiers over them")
                .clicked()
            {
                change = Some(Change::Add);
            }
        }
        Some(stack) => {
            if session.modifiers_edited(index) {
                ui.label(
                    RichText::new("Edited by hand since the modifiers ran: bake to keep the edits, or remove to go back to the source.")
                        .small()
                        .color(Color32::from_rgb(255, 190, 120)),
                );
            }
            let mut on = stack.enabled;
            if ui
                .checkbox(&mut on, "Stack on")
                .on_hover_text("Off shows the source exactly")
                .changed()
            {
                change = Some(Change::Enable(on));
            }
            rows(ui, &stack, session.active_slot, &mut change, &mut dragging);
            ui.horizontal_wrapped(|ui| {
                if ui.button("Add Mirror").clicked() {
                    change = Some(Change::Push(Op::Mirror { axis: 0, at: None }));
                }
                if ui.button("Add Recolor").clicked() {
                    change = Some(Change::Push(Op::Recolor {
                        from: 1,
                        to: session.active_slot.max(1),
                    }));
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button("Bake")
                    .on_hover_text("Keep the voxels as they are and drop the stack")
                    .clicked()
                {
                    change = Some(Change::Bake);
                }
                if ui
                    .button("Remove stack")
                    .on_hover_text("Go back to the source voxels and drop the stack")
                    .clicked()
                {
                    change = Some(Change::Drop);
                }
            });
        }
    }
    let Some(change) = change else {
        return;
    };
    // A drag is one undo step: the Inspector ends the gesture on release.
    if dragging {
        session.begin_gesture();
    }
    let result = match change {
        Change::Add => session.add_modifier_stack(index),
        Change::Bake => session.bake_modifiers(index),
        Change::Drop => session.remove_modifier_stack(index),
        Change::Push(op) => session.edit_modifiers(index, |stack| {
            stack.modifiers.push(Modifier { op, enabled: true });
            Ok(())
        }),
        Change::Set(i, modifier) => session.edit_modifiers(index, |stack| {
            stack.modifiers[i] = modifier;
            Ok(())
        }),
        Change::Move(from, to) => session.edit_modifiers(index, |stack| {
            stack.modifiers.swap(from, to);
            Ok(())
        }),
        Change::Remove(i) => session.edit_modifiers(index, |stack| {
            stack.modifiers.remove(i);
            Ok(())
        }),
        Change::Enable(on) => session.edit_modifiers(index, |stack| {
            stack.enabled = on;
            Ok(())
        }),
    };
    if let Err(error) = result {
        session.status = error;
    }
}

fn rows(ui: &mut Ui, stack: &Stack, active: u8, change: &mut Option<Change>, dragging: &mut bool) {
    let count = stack.modifiers.len();
    for (i, modifier) in stack.modifiers.iter().enumerate() {
        ui.push_id(("modifier", i), |ui| {
            let mut edited = *modifier;
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut edited.enabled, modifier.op.label());
                if ui
                    .add_enabled(i > 0, egui::Button::new("Up").small())
                    .clicked()
                {
                    *change = Some(Change::Move(i, i - 1));
                }
                if ui
                    .add_enabled(i + 1 < count, egui::Button::new("Down").small())
                    .clicked()
                {
                    *change = Some(Change::Move(i, i + 1));
                }
                if ui.small_button("Remove").clicked() {
                    *change = Some(Change::Remove(i));
                }
            });
            ui.horizontal_wrapped(|ui| match &mut edited.op {
                Op::Mirror { axis, at } => {
                    egui::ComboBox::from_id_salt("axis")
                        .width(48.0)
                        .selected_text(AXES[usize::from(*axis)])
                        .show_ui(ui, |ui| {
                            for (a, name) in AXES.iter().enumerate() {
                                ui.selectable_value(axis, a as u8, *name);
                            }
                        });
                    let mut auto = at.is_none();
                    if ui
                        .checkbox(&mut auto, "Touching")
                        .on_hover_text("Put the plane just past the far side, so the copy touches")
                        .changed()
                    {
                        *at = if auto { None } else { Some(0) };
                    }
                    if let Some(plane) = at {
                        let resp = ui
                            .add(DragValue::new(plane).range(-1024..=1024).prefix("at "))
                            .on_hover_text("The plane's cell edge on this axis");
                        *dragging |= resp.dragged();
                    }
                }
                Op::Recolor { from, to } => {
                    for (label, slot) in [("from", from), ("to", to)] {
                        let resp = ui.add(
                            DragValue::new(slot)
                                .range(1..=255)
                                .prefix(format!("{label} ")),
                        );
                        *dragging |= resp.dragged();
                    }
                    if ui
                        .small_button("Active")
                        .on_hover_text("Recolor to the active palette slot")
                        .clicked()
                    {
                        *to = active.max(1);
                    }
                }
            });
            if edited != *modifier {
                *change = Some(Change::Set(i, edited));
            }
        });
    }
}
