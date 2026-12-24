//! The Project section: a froxel-project.json's outputs, fresh or stale,
//! and the buttons that build them (MCP `project_status`, `build_project`).

use egui::{RichText, Ui};

use super::*;

pub(super) fn project(ui: &mut Ui, session: &mut Session) {
    // A project names files beside it, and a browser opens only what is picked.
    if cfg!(target_arch = "wasm32") {
        return;
    }
    section(ui, tr!("Project"));
    let Some(view) = session.project.as_ref() else {
        if ui
            .button(tr!("Open project…"))
            .on_hover_text(tr!("Open a froxel-project.json: the files a game takes from Froxel, each a recipe with paths relative to the project, rebuilt when its source or recipe changes (MCP project_status)"))
            .clicked()
        {
            session.open_project_dialog();
        }
        return;
    };
    let name = view
        .file
        .parent()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    ui.label(RichText::new(name).strong())
        .on_hover_text(view.file.display().to_string());
    let outputs = view.status["outputs"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    for output in &outputs {
        let fresh = output["state"] == "fresh";
        let mark = if fresh { "✓" } else { "•" };
        let label = format!(
            "{mark} {}  {}",
            output["name"].as_str().unwrap_or_default(),
            output["path"].as_str().unwrap_or_default()
        );
        let text = if fresh {
            RichText::new(label).small().color(DIM)
        } else {
            RichText::new(label).small()
        };
        let hint = match output["reason"].as_str() {
            Some(reason) => format!(
                "{} — {}",
                output["tool"].as_str().unwrap_or_default(),
                crate::i18n::tr(reason)
            ),
            None => format!(
                "{} — {}",
                output["tool"].as_str().unwrap_or_default(),
                tr!("fresh")
            ),
        };
        ui.label(text).on_hover_text(hint);
    }
    let stale = view.status["stale"].as_u64().unwrap_or(0);
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(stale > 0, egui::Button::new(trf!("Build {0} stale", stale)))
            .on_hover_text(tr!(
                "Build the outputs whose source, recipe, or file changed (MCP build_project)"
            ))
            .clicked()
        {
            session.build_project(false);
        }
        if ui
            .button(tr!("Rebuild all"))
            .on_hover_text(tr!("Build every output again (MCP build_project all)"))
            .clicked()
        {
            session.build_project(true);
        }
        if ui.button(tr!("Refresh")).clicked() {
            session.refresh_project();
        }
        if ui.button(tr!("Close")).clicked() {
            session.project = None;
        }
    });
}
