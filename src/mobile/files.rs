//! The window's own questions about files: unsaved changes, a new file's
//! name, and an error. Phones and tablets have no dialogs for them, and a
//! browser neither, in both layouts; there it also lists the kept files.

use super::{documents, touch, MobileUi, Path, PathBuf, Session, Sheet};
use crate::icons::{self, glyph};
use crate::state::{FileRequest, NextDocument};

pub(super) enum FilePrompt {
    Unsaved(NextDocument),
    Name(String, Option<NextDocument>, String),
    Error(String),
    /// The browser's files, and the one to delete once that is confirmed.
    Files(Option<PathBuf>),
}

pub(super) fn request(session: &mut Session, mobile: &mut MobileUi, next: NextDocument) {
    if session.has_unsaved_changes() {
        mobile.prompt = Some(FilePrompt::Unsaved(next));
    } else {
        switch(session, mobile, next);
    }
}

/// Ask what the session wants asked ([`Session::asks_in_window`]).
pub(super) fn take_request(session: &mut Session, mobile: &mut MobileUi) {
    match session.file_request.take() {
        Some(FileRequest::Document(next)) => request(session, mobile, next),
        Some(FileRequest::SaveAs) => ask_name(session, mobile, None),
        Some(FileRequest::Files) => mobile.prompt = Some(FilePrompt::Files(None)),
        None => {}
    }
}

fn switch(session: &mut Session, mobile: &mut MobileUi, next: NextDocument) {
    match session.switch_document(next) {
        Ok(()) => {
            mobile.sheet = Sheet::None;
            // A question about the document before it: a file can be dropped
            // on the window while one is open.
            mobile.prompt = None;
        }
        Err(error) => mobile.prompt = Some(FilePrompt::Error(error)),
    }
}

/// A file's name without its extension, if it can be one.
fn stem(name: &str) -> Option<&str> {
    let name = name.trim();
    let name = if name.to_ascii_lowercase().ends_with(".vox") {
        name[..name.len() - 4].trim()
    } else {
        name
    };
    plain_name(name)
}

/// `name` if it names something in the folder itself.
pub(super) fn plain_name(name: &str) -> Option<&str> {
    let name = name.trim();
    (!name.is_empty()
        && !matches!(name, "." | "..")
        && !name.contains(['/', '\\'])
        && !name.chars().any(char::is_control))
    .then_some(name)
}

fn suggested(dir: &Path, hint: &str) -> String {
    let base = stem(hint).unwrap_or("Model");
    let mut name = base.to_owned();
    for i in 2.. {
        if !crate::fs::exists(dir.join(format!("{name}.vox"))).unwrap_or(false) {
            break;
        }
        name = format!("{base} {i}");
    }
    name
}

pub(super) fn save(session: &mut Session, mobile: &mut MobileUi, next: Option<NextDocument>) {
    if let Some(path) = session.path.clone() {
        if let Err(error) = session.write_vox(&path) {
            mobile.prompt = Some(FilePrompt::Error(error));
        } else if let Some(next) = next {
            switch(session, mobile, next);
        }
    } else {
        ask_name(session, mobile, next);
    }
}

/// Ask for a name, and on a phone for the folder, beginning in the
/// document's own.
pub(super) fn ask_name(session: &mut Session, mobile: &mut MobileUi, next: Option<NextDocument>) {
    if !session.asks_in_window {
        mobile.folders.start();
        match &session.path {
            Some(path) => mobile.folders.go_to(path),
            None => mobile.folders.refresh(),
        }
    }
    let hint = match &session.path {
        Some(path) => path.file_name().unwrap_or_default().to_string_lossy(),
        None => session.suggested_name().into(),
    };
    let dir = save_folder(session, mobile).unwrap_or_else(documents);
    let name = suggested(&dir, &hint);
    mobile.prompt = Some(FilePrompt::Name(name, next, String::new()));
}

/// The folder a new file goes into; None while no folder is chosen.
fn save_folder(session: &Session, mobile: &MobileUi) -> Option<PathBuf> {
    if session.asks_in_window {
        return Some(documents());
    }
    mobile.folders.open().map(Path::to_path_buf)
}

pub(super) fn show(ctx: &egui::Context, session: &mut Session, mobile: &mut MobileUi) {
    let Some(mut prompt) = mobile.prompt.take() else {
        return;
    };
    let mut accept = false;
    let mut discard = false;
    let mut cancel = false;
    let mut open = None;
    let modal = egui::Modal::new(egui::Id::unique("mobile_files")).show(ctx, |ui| {
        ui.set_max_width(260.0);
        match &mut prompt {
            FilePrompt::Unsaved(_) => {
                ui.label(trf!("Save changes to {0}?", session.document_label()));
                accept = ui.add(touch(tr!("Save"), false)).clicked();
                discard = ui.add(touch(tr!("Don't Save"), false)).clicked();
            }
            FilePrompt::Name(name, _, error) => {
                ui.label(tr!("Save a new model"));
                let field = ui.text_edit_singleline(name);
                if !error.is_empty() {
                    ui.label(crate::i18n::tr_status(error));
                }
                let mut fits = stem(name).is_some();
                if !session.asks_in_window {
                    // The rest of the question is about 290 points high.
                    let height = (ui.ctx().content_rect().height() - 290.0).max(super::TOUCH * 2.0);
                    egui::ScrollArea::vertical()
                        .max_height(height)
                        .show(ui, |ui| mobile.folders.show(ui, true));
                    fits &= mobile.folders.open().is_some() && !mobile.folders.naming();
                }
                accept = ui.add_enabled(fits, touch(tr!("Save"), false)).clicked()
                    || fits
                        && field.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
            }
            FilePrompt::Error(message) => {
                ui.label(crate::i18n::tr_status(message));
            }
            FilePrompt::Files(delete) => open = files(ui, session, delete),
        }
        let label = match prompt {
            FilePrompt::Files(_) => tr!("Close"),
            _ => tr!("Cancel"),
        };
        cancel = ui.add(touch(label, false)).clicked();
    });
    // Not the press beside it: a finger slips, and a typed name is gone.
    if cancel || modal.is_top_modal && ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
        return;
    }
    if let Some(path) = open {
        return request(session, mobile, NextDocument::Open(path));
    }
    match prompt {
        FilePrompt::Unsaved(next) if discard => switch(session, mobile, next),
        FilePrompt::Unsaved(next) if accept => save(session, mobile, Some(next)),
        FilePrompt::Name(name, next, _) if accept => {
            let dir = save_folder(session, mobile).unwrap_or_else(documents);
            let path = dir.join(format!("{}.vox", stem(&name).unwrap()));
            if let Err(error) = session.save_document_to(&path, true) {
                let message = if crate::fs::exists(&path).unwrap_or(false) {
                    tr!("Name already in use. Choose another name.").into()
                } else {
                    error
                };
                mobile.prompt = Some(FilePrompt::Name(name, next, message));
            } else {
                if !session.asks_in_window {
                    mobile.folders.remember();
                }
                if let Some(next) = next {
                    switch(session, mobile, next);
                }
            }
        }
        other => mobile.prompt = Some(other),
    }
}

/// The files kept in the browser, each with its download and its deletion,
/// which asks once more. Returns the one to open.
fn files(
    ui: &mut egui::Ui,
    session: &mut Session,
    delete: &mut Option<PathBuf>,
) -> Option<PathBuf> {
    let mut open = None;
    ui.label(tr!("Your files"));
    let height = (ui.ctx().content_rect().height() * 0.6).max(super::TOUCH);
    egui::ScrollArea::vertical()
        .max_height(height)
        .show(ui, |ui| {
            for path in super::vox_files(&documents()) {
                if file_row(ui, session, &path, delete) {
                    open = Some(path);
                }
            }
        });
    open
}

/// One file: its name, which opens it, and in a browser its download and its
/// deletion. True when it is to be opened.
pub(super) fn file_row(
    ui: &mut egui::Ui,
    session: &mut Session,
    path: &Path,
    delete: &mut Option<PathBuf>,
) -> bool {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let button = egui::Button::new(name.as_ref()).truncate();
    if !session.asks_in_window {
        return ui
            .add_sized([ui.available_width(), super::TOUCH], button)
            .clicked();
    }
    let mut open = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = super::GAP;
        if delete.as_deref() == Some(path) {
            if ui.add(touch(tr!("Confirm delete"), true)).clicked() {
                session.delete_file(path);
                *delete = None;
            }
            if ui.add(touch(tr!("Cancel"), false)).clicked() {
                *delete = None;
            }
            return;
        }
        let width = ui.available_width() - 2.0 * (super::TOUCH + super::GAP);
        open = ui.add_sized([width, super::TOUCH], button).clicked();
        if icons::sized(ui, glyph::DOWNLOAD, tr!("Download"), false, super::TOUCH).clicked() {
            session.download_file(path);
        }
        if icons::sized(ui, glyph::TRASH, tr!("Delete"), false, super::TOUCH).clicked() {
            *delete = Some(path.to_path_buf());
        }
    });
    open
}

#[cfg(test)]
#[test]
fn mobile_save_preserves_existing_files_and_dirty_state() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Tree.vox");
    crate::fs::write(&path, b"original").unwrap();
    assert_eq!(suggested(dir.path(), "Tree.VOX"), "Tree 2");
    for bad in ["../other", "/tmp/name", ".", " .vox", "a\\b"] {
        assert_eq!(stem(bad), None);
    }
    let mut session = Session::new();
    session.mark_unsaved();
    assert!(session.save_document_to(&path, true).is_err());
    assert_eq!(crate::fs::read(path).unwrap(), b"original");
    assert!(session.path.is_none());
    assert!(session.has_unsaved_changes());
    let mut mobile = MobileUi::default();
    request(&mut session, &mut mobile, NextDocument::New);
    assert!(matches!(mobile.prompt, Some(FilePrompt::Unsaved(_))));
    save(&mut session, &mut mobile, Some(NextDocument::New));
    assert!(matches!(
        mobile.prompt,
        Some(FilePrompt::Name(_, Some(NextDocument::New), _))
    ));
    assert!(session.has_unsaved_changes());
}

#[cfg(test)]
#[test]
fn failed_open_keeps_the_current_save_target() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mine.vox");
    let mut session = Session::new();
    session.path = Some(path.clone());
    session.mark_unsaved();
    let mut mobile = MobileUi::default();
    switch(
        &mut session,
        &mut mobile,
        NextDocument::Open(dir.path().join("missing.vox")),
    );
    assert!(matches!(mobile.prompt, Some(FilePrompt::Error(_))));
    assert_eq!(session.path, Some(path));
    assert!(session.has_unsaved_changes());
}

/// The phone's file prompts in every language: no text cut off.
#[cfg(test)]
#[test]
fn every_language_fits_the_file_prompts() {
    crate::panels::in_every_language(|problems| {
        let prompts = [
            ("unsaved", FilePrompt::Unsaved(NextDocument::New)),
            (
                "name",
                FilePrompt::Name(
                    "Model 2".into(),
                    None,
                    tr!("Name already in use. Choose another name.").into(),
                ),
            ),
            (
                "new folder",
                FilePrompt::Name("Model 2".into(), None, String::new()),
            ),
            (
                "error",
                FilePrompt::Error("The file could not be read: unexpected end of file.".into()),
            ),
        ];
        for (name, prompt) in prompts {
            let ctx = egui::Context::default();
            crate::apply_theme(&ctx);
            let mut session = Session::new();
            let mut mobile = MobileUi {
                prompt: Some(prompt),
                ..MobileUi::default()
            };
            mobile.folders.start();
            if name == "new folder" {
                mobile.folders.name_new();
            }
            let mut output = None;
            for _ in 0..3 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(320.0, 640.0),
                    )),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| show(ui.ctx(), &mut session, &mut mobile));
                out.textures_delta.clear();
                output = Some(out);
            }
            assert!(mobile.prompt.is_some(), "{name} closed");
            for cut in crate::panels::cut_texts(&output.unwrap(), 320.0) {
                problems.push(format!("{name}: {cut}"));
            }
        }
    });
}

#[cfg(test)]
#[path = "../../tests/window_files.rs"]
mod tests;
