//! Where Froxel keeps its own files on each platform: the support folder
//! (settings, presets, the recent list, recovery copies) and, on a phone or
//! tablet, the Documents folder of the user's models.
//!
//! One place, so every file that needs a folder gets one the platform lets
//! the app write. On iOS the app may write only inside its container's
//! `Documents`, `Library`, and `tmp`; Android gives an app no `HOME` and a
//! read-only working directory, only its own data folder and the shared
//! storage's `Documents`.

use std::path::{Path, PathBuf};

/// Froxel's support folder, or None where the platform gives none (tests
/// read none):
/// - macOS and iOS: `~/Library/Application Support/Froxel` (in the app's
///   container on iOS and in the Mac App Store build);
/// - Android: the app's internal data folder;
/// - Windows: `%LOCALAPPDATA%\Froxel`;
/// - a browser: `/Support` of the files the page keeps (`web/storage.rs`);
/// - elsewhere: `$XDG_DATA_HOME/froxel` or `~/.local/share/froxel`.
pub fn support_dir() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    platform_support_dir()
}

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "visionos"))]
fn platform_support_dir() -> Option<PathBuf> {
    let home = home()?;
    Some(home.join("Library/Application Support/Froxel"))
}

#[cfg(target_os = "android")]
fn platform_support_dir() -> Option<PathBuf> {
    crate::android_data_dir()
}

#[cfg(windows)]
fn platform_support_dir() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty())?;
    Some(PathBuf::from(local).join("Froxel"))
}

#[cfg(target_arch = "wasm32")]
fn platform_support_dir() -> Option<PathBuf> {
    Some("/Support".into())
}

#[cfg(not(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "visionos",
    target_os = "android",
    target_arch = "wasm32",
    windows
)))]
fn platform_support_dir() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(xdg).join("froxel"));
    }
    Some(home()?.join(".local/share/froxel"))
}

#[cfg(not(any(target_os = "android", target_arch = "wasm32", windows)))]
fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// A user's file: the path in the environment variable `var`, or `name` in
/// [`support_dir`]. Tests read none.
pub fn support_file(var: &str, name: &str) -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    if let Some(path) = std::env::var_os(var) {
        return Some(PathBuf::from(path));
    }
    Some(support_dir()?.join(name))
}

/// The file `name` that one in `dir` names, by a path from there. A browser
/// gives the picked files without their folders, so there it may also lie in
/// `dir` itself.
pub fn beside(dir: &Path, name: &str) -> PathBuf {
    let file = dir.join(name);
    match Path::new(name).file_name() {
        Some(last) if cfg!(target_arch = "wasm32") && !crate::fs::is_file(&file) => dir.join(last),
        _ => file,
    }
}

/// A path as the window shows it. A browser's page has folders of its own,
/// which mean nothing to a person, so there it is the file's name.
pub fn shown(path: &Path) -> String {
    match path.file_name() {
        Some(name) if cfg!(target_arch = "wasm32") => name.to_string_lossy().into_owned(),
        _ => path.display().to_string(),
    }
}

/// Where a phone or tablet keeps the user's files. The desktop picks paths in
/// native dialogs instead.
/// - iOS and visionOS: `Documents` in the app's container, which the Files
///   app shows;
/// - Android 11 and newer: `Documents/Froxel` in the shared storage, where an
///   app may keep files of its own without a permission;
/// - Android 7 to 10: `Android/data/com.lonje.froxel/files/Documents`, which
///   file managers there can open;
/// - Android with neither: the app's internal data folder, which only the app
///   can read;
/// - a browser: `/Documents` of the files the page keeps.
#[cfg(any(target_os = "ios", target_os = "visionos"))]
pub fn documents_dir() -> PathBuf {
    let dir = home().unwrap_or_else(crate::fs::temp_dir).join("Documents");
    let _ = crate::fs::create_dir_all(&dir);
    dir
}

#[cfg(target_os = "android")]
pub fn documents_dir() -> PathBuf {
    let dir = android_documents().0.clone();
    let _ = crate::fs::create_dir_all(&dir);
    dir
}

#[cfg(target_arch = "wasm32")]
pub fn documents_dir() -> PathBuf {
    let dir = PathBuf::from("/Documents");
    let _ = crate::fs::create_dir_all(&dir);
    dir
}

#[cfg(target_os = "android")]
const ANDROID_SHARED_LABEL: &str = "Documents/Froxel";
#[cfg(any(target_os = "android", test))]
const ANDROID_DATA_LABEL: &str = "Android/data/com.lonje.froxel/files/Documents";

/// A folder a phone lets the app use by path, and its name in a file manager.
#[derive(Clone, Debug)]
pub struct Place {
    pub dir: PathBuf,
    pub label: String,
}

/// Where a phone's Save As and file list may go, with every folder inside:
/// - Android 11 and newer: `Documents` and `Download` of the shared storage,
///   the only ones where an app may create files without a permission;
/// - Android 7 to 10 and iOS: the app's own [`documents_dir`];
/// - a browser: none, it keeps files in one folder.
pub fn places() -> Vec<Place> {
    let place = |dir: PathBuf, label: &str| Place {
        dir,
        label: label.to_owned(),
    };
    #[cfg(target_os = "android")]
    {
        let (dir, label) = android_documents();
        match (dir.parent(), *label) {
            (Some(documents), Some(ANDROID_SHARED_LABEL)) => vec![
                place(documents.to_path_buf(), "Documents"),
                place(documents.with_file_name("Download"), "Download"),
            ],
            _ => vec![place(dir.clone(), label.unwrap_or("Froxel"))],
        }
    }
    // The Files app shows the folder under the app's name.
    #[cfg(target_os = "ios")]
    return vec![place(documents_dir(), "Froxel")];
    #[cfg(any(target_arch = "wasm32", target_os = "visionos"))]
    {
        let _ = place;
        Vec::new()
    }
    // The phone layout tried on a desktop; the tests lay the longest label out.
    #[cfg(not(any(
        target_os = "android",
        target_os = "ios",
        target_os = "visionos",
        target_arch = "wasm32"
    )))]
    {
        #[cfg(test)]
        let label = ANDROID_DATA_LABEL;
        #[cfg(not(test))]
        let label = "froxel-mobile";
        vec![place(crate::fs::temp_dir().join("froxel-mobile"), label)]
    }
}

/// The name of `dir` for a person: the label of the place it is in, then the
/// folders inside. None outside every place.
pub fn label_in(places: &[Place], dir: &Path) -> Option<String> {
    places.iter().find_map(|place| {
        let rest = dir.strip_prefix(&place.dir).ok()?;
        let mut label = place.label.clone();
        for part in rest {
            label.push('/');
            label.push_str(&part.to_string_lossy());
        }
        Some(label)
    })
}

/// A written file as the status line names it: its name, then on a phone its
/// folder. The name goes first because a narrow phone cuts the end of the
/// line.
pub fn shown_name(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    if cfg!(any(target_os = "ios", target_os = "android")) {
        if let Some(label) = path.parent().and_then(|dir| label_in(&places(), dir)) {
            return format!("{name} ({label})");
        }
    }
    name
}

/// The folder and its label, chosen once per process. Files an earlier
/// version, or a launch without the shared storage, left in the other
/// folders move into it.
#[cfg(target_os = "android")]
fn android_documents() -> &'static (PathBuf, Option<&'static str>) {
    static CHOSEN: std::sync::OnceLock<(PathBuf, Option<&'static str>)> =
        std::sync::OnceLock::new();
    CHOSEN.get_or_init(|| {
        let mut folders = Vec::new();
        if let Some(shared) = crate::android_shared_documents() {
            folders.push((shared.join("Froxel"), Some(ANDROID_SHARED_LABEL)));
        }
        if let Some(external) = crate::android_external_dir() {
            folders.push((external.join("Documents"), Some(ANDROID_DATA_LABEL)));
        }
        folders.push((internal_documents(), None));
        let at = folders
            .iter()
            .position(|(dir, _)| writable(dir))
            .unwrap_or(folders.len() - 1);
        let chosen = folders.swap_remove(at);
        for (old, _) in &folders {
            for problem in move_files(old, &chosen.0) {
                crate::append_log(&problem);
            }
        }
        chosen
    })
}

#[cfg(target_os = "android")]
fn internal_documents() -> PathBuf {
    crate::android_data_dir()
        .unwrap_or_else(crate::fs::temp_dir)
        .join("Documents")
}

/// The app's log: beside the user's files on iOS, and in the internal data
/// folder on Android.
#[cfg(any(target_os = "ios", target_os = "android"))]
pub fn log_file() -> PathBuf {
    #[cfg(target_os = "ios")]
    let dir = documents_dir();
    #[cfg(target_os = "android")]
    let dir = internal_documents();
    let _ = crate::fs::create_dir_all(&dir);
    dir.join(LOG_NAME)
}

#[cfg(any(target_os = "ios", target_os = "android", test))]
const LOG_NAME: &str = "froxel.log";

#[cfg(target_os = "android")]
fn writable(dir: &Path) -> bool {
    crate::fs::create_dir_all(dir).is_ok() && crate::fs::NamedTempFile::new_in(dir).is_ok()
}

/// Moves the files of `from` into `to`, keeping every file already there: a
/// taken name gets a number. An original goes only once its copy is written.
/// Returns what could not be moved, which stays where it was.
#[cfg(any(target_os = "android", test))]
fn move_files(from: &Path, to: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    for entry in crate::fs::read_dir(from).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let hidden = name.to_string_lossy().starts_with('.');
        if hidden || name == LOG_NAME || !entry.file_type().is_ok_and(|kind| kind.is_file()) {
            continue;
        }
        let path = entry.path();
        let moved = crate::fs::read(&path)
            .and_then(|bytes| copy_beside(&bytes, to, &path))
            .and_then(|()| crate::fs::remove_file(&path));
        if let Err(err) = moved {
            problems.push(format!("Could not move {}: {err}", path.display()));
        }
    }
    problems
}

/// Writes `bytes` into `to` under the name of `source`, numbered when another
/// file has it. The same bytes under the name are an earlier, interrupted move.
#[cfg(any(target_os = "android", test))]
fn copy_beside(bytes: &[u8], to: &Path, source: &Path) -> std::io::Result<()> {
    let stem = source.file_stem().unwrap_or_default().to_string_lossy();
    let extension = source
        .extension()
        .map(|ext| format!(".{}", ext.to_string_lossy()))
        .unwrap_or_default();
    let mut target = to.join(source.file_name().unwrap_or_default());
    for number in 2..1000 {
        match crate::state::storage::snapshot(&target, bytes) {
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                if crate::fs::read(&target).is_ok_and(|there| there == bytes) {
                    return Ok(());
                }
                target = to.join(format!("{stem} {number}{extension}"));
            }
            done => return done,
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

#[cfg(test)]
#[test]
fn moved_files_replace_nothing_and_lose_nothing() {
    use crate::fs;
    let (from, to) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (old, new) = (from.path(), to.path());
    for (name, bytes) in [
        ("Tree.vox", "old tree"),
        ("Same.vox", "same"),
        ("Tree.glb", "mesh"),
        (LOG_NAME, "log"),
    ] {
        fs::write(old.join(name), bytes).unwrap();
    }
    fs::write(new.join("Tree.vox"), "new tree").unwrap();
    fs::write(new.join("Same.vox"), "same").unwrap();
    assert!(move_files(old, new).is_empty());
    for (name, bytes) in [
        ("Tree.vox", "new tree"),
        ("Tree 2.vox", "old tree"),
        ("Same.vox", "same"),
        ("Tree.glb", "mesh"),
    ] {
        assert_eq!(fs::read_to_string(new.join(name)).unwrap(), bytes);
    }
    assert_eq!(fs::read_dir(new).unwrap().count(), 4);
    // The log stays, and a second launch moves nothing.
    assert_eq!(fs::read_dir(old).unwrap().count(), 1);
    assert!(move_files(old, new).is_empty());
    // A folder that cannot take the files leaves them where they were.
    fs::write(old.join("Kept.vox"), "kept").unwrap();
    assert_eq!(move_files(old, &new.join("missing")).len(), 1);
    assert_eq!(fs::read_to_string(old.join("Kept.vox")).unwrap(), "kept");
}
