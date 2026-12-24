//! Where Froxel keeps its own files on each platform: the support folder
//! (settings, presets, the recent list, recovery copies) and, on a phone or
//! tablet, the Documents folder of the user's models.
//!
//! One place, so every file that needs a folder gets one the platform lets
//! the app write. On iOS the app may write only inside its container's
//! `Documents`, `Library`, and `tmp`; Android gives an app no `HOME` and a
//! read-only working directory, only its own data folder.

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

/// Where a phone or tablet keeps the user's files: `Documents` in the app's
/// container on iOS and visionOS, `Documents` in the app's data folder on
/// Android. A browser's page has one too. The desktop picks paths in native
/// dialogs instead.
#[cfg(any(
    target_os = "ios",
    target_os = "android",
    target_os = "visionos",
    target_arch = "wasm32"
))]
pub fn documents_dir() -> PathBuf {
    #[cfg(any(target_os = "ios", target_os = "visionos"))]
    let base = home();
    #[cfg(target_os = "android")]
    let base = crate::android_data_dir();
    #[cfg(not(target_arch = "wasm32"))]
    let dir = base.unwrap_or_else(crate::fs::temp_dir).join("Documents");
    #[cfg(target_arch = "wasm32")]
    let dir = PathBuf::from("/Documents");
    let _ = crate::fs::create_dir_all(&dir);
    dir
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
