use super::{documents, touch, MobileUi, Path, PathBuf, Session, Sheet};

pub(super) enum NextDocument {
    New,
    Open(PathBuf),
    Library(String, Vec<u8>),
}

pub(super) enum FilePrompt {
    Unsaved(NextDocument),
    Name(String, Option<NextDocument>, String),
    Error(String),
}

pub(super) fn request(session: &mut Session, mobile: &mut MobileUi, next: NextDocument) {
    if session.has_unsaved_changes() {
        mobile.prompt = Some(FilePrompt::Unsaved(next));
    } else {
        switch(session, mobile, next);
    }
}

fn switch(session: &mut Session, mobile: &mut MobileUi, next: NextDocument) {
    match &next {
        NextDocument::New => session.new_document(),
        NextDocument::Library(name, bytes) => {
            if let Err(error) = session.open_library_copy(name, bytes) {
                mobile.prompt = Some(FilePrompt::Error(error));
                return;
            }
        }
        NextDocument::Open(path) => {
            if let Err(error) = session.open_vox(path) {
                mobile.prompt = Some(FilePrompt::Error(error));
                return;
            }
        }
    }
    mobile.sheet = Sheet::None;
}

fn stem(name: &str) -> Option<&str> {
    let name = name.trim();
    let name = if name.to_ascii_lowercase().ends_with(".vox") {
        name[..name.len() - 4].trim()
    } else {
        name
    };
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
        if !dir
            .join(format!("{name}.vox"))
            .try_exists()
            .unwrap_or(false)
        {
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
        let hint = session
            .name_hint
            .as_deref()
            .unwrap_or(&session.active().name);
        mobile.prompt = Some(FilePrompt::Name(
            suggested(&documents(), hint),
            next,
            String::new(),
        ));
    }
}

pub(super) fn show(ctx: &egui::Context, session: &mut Session, mobile: &mut MobileUi) {
    let Some(mut prompt) = mobile.prompt.take() else {
        return;
    };
    let mut accept = false;
    let mut discard = false;
    let mut cancel = false;
    egui::Modal::new(egui::Id::unique("mobile_files")).show(ctx, |ui| {
        ui.set_max_width(260.0);
        match &mut prompt {
            FilePrompt::Unsaved(_) => {
                ui.label(trf!("Save changes to {0}?", session.document_label()));
                accept = ui.add(touch(tr!("Save"), false)).clicked();
                discard = ui.add(touch(tr!("Don't Save"), false)).clicked();
            }
            FilePrompt::Name(name, _, error) => {
                ui.label(tr!("Save a new model"));
                ui.text_edit_singleline(name);
                if !error.is_empty() {
                    ui.label(crate::i18n::tr_status(error));
                }
                accept = ui
                    .add_enabled(stem(name).is_some(), touch(tr!("Save"), false))
                    .clicked();
            }
            FilePrompt::Error(message) => {
                ui.label(crate::i18n::tr_status(message));
            }
        }
        cancel = ui.add(touch(tr!("Cancel"), false)).clicked();
    });
    if cancel {
        return;
    }
    match prompt {
        FilePrompt::Unsaved(next) if discard => switch(session, mobile, next),
        FilePrompt::Unsaved(next) if accept => save(session, mobile, Some(next)),
        FilePrompt::Name(name, next, _) if accept => {
            let path = documents().join(format!("{}.vox", stem(&name).unwrap()));
            if let Err(error) = session.save_document_to(&path, true) {
                let message = if path.exists() {
                    tr!("Name already in use. Choose another name.").into()
                } else {
                    error
                };
                mobile.prompt = Some(FilePrompt::Name(name, next, message));
            } else if let Some(next) = next {
                switch(session, mobile, next);
            }
        }
        other => mobile.prompt = Some(other),
    }
}

#[cfg(test)]
#[test]
fn mobile_save_preserves_existing_files_and_dirty_state() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Tree.vox");
    std::fs::write(&path, b"original").unwrap();
    assert_eq!(suggested(dir.path(), "Tree.VOX"), "Tree 2");
    for bad in ["../other", "/tmp/name", ".", " .vox", "a\\b"] {
        assert_eq!(stem(bad), None);
    }
    let mut session = Session::new();
    session.mark_unsaved();
    assert!(session.save_document_to(&path, true).is_err());
    assert_eq!(std::fs::read(path).unwrap(), b"original");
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
    let mut problems = Vec::new();
    for language in crate::i18n::LANGUAGES {
        crate::i18n::set_for_this_thread(language.code);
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
            assert!(mobile.prompt.is_some(), "{} {name} closed", language.code);
            for cut in crate::panels::cut_texts(&output.unwrap(), 320.0) {
                problems.push(format!("{} {name}: {cut}", language.code));
            }
        }
    }
    crate::i18n::set_for_this_thread("en");
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
