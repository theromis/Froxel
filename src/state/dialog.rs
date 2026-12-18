//! File and message dialogs.
//!
//! The desktop uses native dialogs through `rfd`. Phones and tablets have
//! none: a save goes to the app's Documents folder under the suggested name,
//! open is the app's own file screen, and an unsaved document is saved
//! rather than asked about.

use std::path::PathBuf;

/// The answer to "save before closing?". Phones only ever save.
#[cfg_attr(
    any(target_os = "ios", target_os = "android", target_os = "visionos"),
    allow(dead_code)
)]
pub(super) enum CloseAnswer {
    Save,
    DontSave,
    Cancel,
}

#[cfg(not(any(target_os = "ios", target_os = "android", target_os = "visionos")))]
mod imp {
    use super::CloseAnswer;
    use std::path::PathBuf;

    use crate::i18n::tr;

    pub fn pick_open(filter: &str, extensions: &[&str]) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .add_filter(tr(filter), extensions)
            .pick_file()
    }

    pub fn pick_open_many(filter: &str, extensions: &[&str]) -> Vec<PathBuf> {
        rfd::FileDialog::new()
            .add_filter(tr(filter), extensions)
            .pick_files()
            .unwrap_or_default()
    }

    pub fn pick_folder(title: &str) -> Option<PathBuf> {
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

    pub fn pick_open(_filter: &str, _extensions: &[&str]) -> Option<PathBuf> {
        None
    }

    pub fn pick_open_many(_filter: &str, _extensions: &[&str]) -> Vec<PathBuf> {
        Vec::new()
    }

    pub fn pick_folder(_title: &str) -> Option<PathBuf> {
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

pub(super) fn pick_open(filter: &str, extensions: &[&str]) -> Option<PathBuf> {
    imp::pick_open(filter, extensions)
}

pub(super) fn pick_open_many(filter: &str, extensions: &[&str]) -> Vec<PathBuf> {
    imp::pick_open_many(filter, extensions)
}

pub(super) fn pick_folder(title: &str) -> Option<PathBuf> {
    imp::pick_folder(title)
}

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
