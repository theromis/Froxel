//! Model check: empty, hidden and disconnected objects, enclosed cavities
//! and optional mirror symmetry. A finding selects its object and picks the
//! voxels it is about.

use std::time::Duration;

use egui::{RichText, Ui};

use super::*;
use crate::state::check::{Repair, AXES, CONTACT};

pub(super) fn check(ui: &mut Ui, session: &mut Session) {
    section(ui, "Model check");
    ui.horizontal_wrapped(|ui| {
        let symmetry = &mut session.model_check.options.symmetry;
        ui.label(RichText::new("Symmetry").small().color(DIM));
        egui::ComboBox::from_id_salt("model-check-symmetry")
            .width(70.0)
            .selected_text(symmetry.map_or("Off", |axis| AXES[axis]))
            .show_ui(ui, |ui| {
                ui.selectable_value(symmetry, None, "Off");
                for (axis, name) in AXES.iter().enumerate() {
                    ui.selectable_value(symmetry, Some(axis), *name);
                }
            })
            .response
            .on_hover_text("Also list voxels with no mirror across the middle of this axis");
        if session.model_check.running() {
            ui.spinner();
            ui.label("Checking…");
        } else if ui
            .button("Check scene")
            .on_hover_text(
                "Find empty, hidden and disconnected objects and enclosed cavities on a snapshot",
            )
            .clicked()
        {
            if let Err(error) = session.start_model_check() {
                session.status = error;
            }
        }
    });
    findings(ui, session);
}

/// Poll the check, then list its findings; selecting one focuses it.
/// Returns true when a finding was selected.
pub(crate) fn findings(ui: &mut Ui, session: &mut Session) -> bool {
    session.poll_model_check();
    if session.model_check.running() {
        ui.ctx().request_repaint_after(Duration::from_millis(50));
    }
    let Some(list) = session.model_check.findings.clone() else {
        return false;
    };
    let stale = session.model_check.stale(&session.objects);
    ui.label(RichText::new(CONTACT).small().color(DIM));
    if stale {
        ui.label(
            RichText::new("The scene changed since this check. Check again.")
                .small()
                .color(DIM),
        );
    }
    if list.is_empty() {
        ui.label("Each visible object is nonempty, connected and has no enclosed cavity.");
        return false;
    }
    enum Act {
        Focus(usize),
        Preview(usize, Repair),
        Apply,
        Cancel,
    }
    let mut act = None;
    let preview = session.model_check.preview.clone();
    for (index, finding) in list.iter().enumerate() {
        let text = finding.text();
        if stale {
            ui.add(egui::Label::new(RichText::new(text).color(DIM)).wrap());
            continue;
        }
        if ui
            .add(
                egui::Label::new(
                    RichText::new(text)
                        .underline()
                        .color(ui.visuals().hyperlink_color),
                )
                .wrap()
                .sense(egui::Sense::click()),
            )
            .on_hover_text("Select the object and pick the voxels this is about")
            .clicked()
        {
            act = Some(Act::Focus(index));
        }
        match &preview {
            Some(shown) if shown.finding == index => {
                ui.label(RichText::new(shown.text()).small());
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button("Apply")
                        .on_hover_text("Change the model as previewed, as one undo step")
                        .clicked()
                    {
                        act = Some(Act::Apply);
                    }
                    if ui.button("Cancel").clicked() {
                        act = Some(Act::Cancel);
                    }
                });
            }
            _ => {
                let repairs = finding.repairs();
                if !repairs.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        for repair in repairs {
                            if ui
                                .small_button(repair.label())
                                .on_hover_text("Preview the cells this changes before applying it")
                                .clicked()
                            {
                                act = Some(Act::Preview(index, repair));
                            }
                        }
                    });
                }
            }
        }
    }
    let result = match act {
        None => return false,
        Some(Act::Focus(index)) => session.focus_finding(index).map(|()| true),
        Some(Act::Preview(index, repair)) => session.preview_repair(index, repair).map(|_| true),
        Some(Act::Apply) => session.apply_repair().map(|_| false),
        Some(Act::Cancel) => {
            session.cancel_repair();
            Ok(false)
        }
    };
    result.unwrap_or_else(|error| {
        session.status = error;
        false
    })
}
