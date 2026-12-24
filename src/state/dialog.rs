//! File and message dialogs.
//!
//! The desktop uses native dialogs through `rfd`. Phones and tablets have
//! none: a save goes to the app's Documents folder under the suggested name,
//! open is the app's own file screen, and an unsaved document is saved
//! rather than asked about. A browser picks files to open, but answers after
//! the frame has ended, and downloads what is written (`web/files.rs`).

use std::path::PathBuf;

use super::Session;

/// The answer to "save before closing?". Phones only ever save, and a
/// browser's window asks itself ([`Session::request_document`]).
#[cfg_attr(
    any(
        target_os = "ios",
        target_os = "android",
        target_os = "visionos",
        target_arch = "wasm32"
    ),
    allow(dead_code)
)]
pub(super) enum CloseAnswer {
    Save,
    DontSave,
    Cancel,
}

#[cfg(not(any(
    target_os = "ios",
    target_os = "android",
    target_os = "visionos",
    target_arch = "wasm32"
)))]
mod imp {
    use super::{CloseAnswer, Session};
    use std::path::PathBuf;

    use crate::i18n::tr;

    pub fn pick(
        session: &mut Session,
        filter: &str,
        extensions: &[&str],
        _parts: &[&str],
        many: bool,
        then: impl FnOnce(&mut Session, Vec<PathBuf>) + 'static,
    ) {
        let dialog = rfd::FileDialog::new().add_filter(tr(filter), extensions);
        let files = if many {
            dialog.pick_files()
        } else {
            dialog.pick_file().map(|file| vec![file])
        };
        if let Some(files) = files.filter(|files| !files.is_empty()) {
            then(session, files);
        }
    }

    pub fn pick_folder(title: &str, _name: &str) -> Option<PathBuf> {
        rfd::FileDialog::new().set_title(tr(title)).pick_folder()
    }

    pub fn pick_save(
        title: Option<&str>,
        filter: &str,
        extensions: &[&str],
        file_name: &str,
    ) -> Option<PathBuf> {
        let mut dialog = rfd::FileDialog::new()
            .add_filter(tr(filter), extensions)
            .set_file_name(file_name);
        if let Some(title) = title {
            dialog = dialog.set_title(tr(title));
        }
        dialog.save_file()
    }

    pub fn ask_close(document: &str) -> CloseAnswer {
        let (save, dont_save) = (tr!("Save"), tr!("Don't Save"));
        let answer = rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Warning)
            .set_title(tr!("Unsaved changes"))
            .set_description(trf!("Save changes to {0} before closing?", document))
            .set_buttons(rfd::MessageButtons::YesNoCancelCustom(
                save.into(),
                dont_save.into(),
                tr!("Cancel").into(),
            ))
            .show();
        match answer {
            rfd::MessageDialogResult::Custom(label) if label == save => CloseAnswer::Save,
            rfd::MessageDialogResult::Yes => CloseAnswer::Save,
            rfd::MessageDialogResult::Custom(label) if label == dont_save => CloseAnswer::DontSave,
            rfd::MessageDialogResult::No => CloseAnswer::DontSave,
            _ => CloseAnswer::Cancel,
        }
    }
}

// visionOS: the tabletop's files come through the Swift shell's pickers.
#[cfg(any(target_os = "ios", target_os = "android", target_os = "visionos"))]
mod imp {
    use super::CloseAnswer;
    use std::path::PathBuf;

    pub fn pick(
        _session: &mut super::Session,
        _filter: &str,
        _extensions: &[&str],
        _parts: &[&str],
        _many: bool,
        _then: impl FnOnce(&mut super::Session, Vec<PathBuf>) + 'static,
    ) {
    }

    pub fn pick_folder(_title: &str, _name: &str) -> Option<PathBuf> {
        None
    }

    pub fn pick_save(
        _title: Option<&str>,
        _filter: &str,
        _extensions: &[&str],
        file_name: &str,
    ) -> Option<PathBuf> {
        Some(crate::paths::documents_dir().join(file_name))
    }

    pub fn ask_close(_document: &str) -> CloseAnswer {
        CloseAnswer::Save
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::{CloseAnswer, Session};
    use std::path::PathBuf;

    pub fn pick(
        _session: &mut Session,
        _filter: &str,
        extensions: &[&str],
        parts: &[&str],
        many: bool,
        then: impl FnOnce(&mut Session, Vec<PathBuf>) + 'static,
    ) {
        crate::web::pick(extensions, parts, many, then);
    }

    pub fn pick_folder(_title: &str, name: &str) -> Option<PathBuf> {
        Some(crate::web::export_folder(name))
    }

    pub fn pick_save(
        _title: Option<&str>,
        _filter: &str,
        _extensions: &[&str],
        file_name: &str,
    ) -> Option<PathBuf> {
        Some(crate::web::export_file(file_name))
    }

    pub fn ask_close(_document: &str) -> CloseAnswer {
        CloseAnswer::Cancel
    }
}

/// Ask for a file to open and go on in `then` with it. A browser answers
/// when the frame is long over; everywhere else `then` has run when this
/// returns. It does not run when nothing was picked.
pub(super) fn pick_open(
    session: &mut Session,
    filter: &str,
    extensions: &[&str],
    then: impl FnOnce(&mut Session, PathBuf) + 'static,
) {
    pick_open_with(session, filter, extensions, &[], then);
}

/// [`pick_open`] for a file that names others beside itself, with the
/// extensions `parts`. A browser reads only what was picked, so there those
/// are picked together with it.
pub(super) fn pick_open_with(
    session: &mut Session,
    filter: &str,
    extensions: &[&str],
    parts: &[&str],
    then: impl FnOnce(&mut Session, PathBuf) + 'static,
) {
    imp::pick(
        session,
        filter,
        extensions,
        parts,
        false,
        |session, files| {
            if let Some(file) = files.into_iter().next() {
                then(session, file);
            }
        },
    );
}

/// [`pick_open`] for several files; `then` gets at least one.
pub(super) fn pick_open_many(
    session: &mut Session,
    filter: &str,
    extensions: &[&str],
    then: impl FnOnce(&mut Session, Vec<PathBuf>) + 'static,
) {
    imp::pick(session, filter, extensions, &[], true, then);
}

/// Ask for a folder to write into. A browser downloads what is written there
/// as `name.zip`.
pub(super) fn pick_folder(title: &str, name: &str) -> Option<PathBuf> {
    imp::pick_folder(title, name)
}

/// Ask where to save a file. A browser downloads what is written there.
pub(crate) fn pick_save(
    title: Option<&str>,
    filter: &str,
    extensions: &[&str],
    file_name: &str,
) -> Option<PathBuf> {
    imp::pick_save(title, filter, extensions, file_name)
}

pub(super) fn ask_close(document: &str) -> CloseAnswer {
    imp::ask_close(document)
}
