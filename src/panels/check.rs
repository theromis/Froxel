//! Model check: empty, hidden and disconnected objects. A finding selects
//! its object and picks the voxels outside its largest part.

use std::time::Duration;

use egui::{RichText, Ui};

use super::*;
use crate::state::check::CONTACT;

pub(super) fn check(ui: &mut Ui, session: &mut Session) {
    section(ui, "Model check");
    if session.model_check.running() {
        ui.horizontal_wrapped(|ui| {
            ui.spinner();
            ui.label("Checking…");
        });
    } else if ui
        .button("Check scene")
        .on_hover_text("Find empty, hidden and disconnected objects on a snapshot")
        .clicked()
    {
        if let Err(error) = session.start_model_check() {
            session.status = error;
        }
    }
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
        ui.label("Each visible object is nonempty and connected.");
        return false;
    }
    let mut chosen = None;
    for (index, finding) in list.iter().enumerate() {
        let text = finding.text();
        if stale {
            ui.add(egui::Label::new(RichText::new(text).color(DIM)).wrap());
        } else if ui
            .add(
                egui::Label::new(
                    RichText::new(text)
                        .underline()
                        .color(ui.visuals().hyperlink_color),
                )
                .wrap()
                .sense(egui::Sense::click()),
            )
            .on_hover_text("Select the object and pick the voxels outside its largest part")
            .clicked()
        {
            chosen = Some(index);
        }
    }
    if let Some(index) = chosen {
        if let Err(error) = session.focus_finding(index) {
            session.status = error;
            return false;
        }
        return true;
    }
    false
}
