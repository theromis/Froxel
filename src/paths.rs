//! Where Froxel keeps its own files on each platform: the support folder
//! (settings, presets, the recent list, recovery copies) and, on a phone or
//! tablet, the Documents folder of the user's models.
//!
//! One place, so every file that needs a folder gets one the platform lets
//! the app write. On iOS the app may write only inside its container's
//! `Documents`, `Library`, and `tmp`; Android gives an app no `HOME` and a
//! read-only working directory, only its own data folder.

use std::path::PathBuf;

/// Froxel's support folder, or None where the platform gives none (tests
/// read none):
/// - macOS and iOS: `~/Library/Application Support/Froxel` (in the app's
///   container on iOS and in the Mac App Store build);
/// - Android: the app's internal data folder;
/// - Windows: `%LOCALAPPDATA%\Froxel`;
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

#[cfg(not(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "visionos",
    target_os = "android",
    windows
)))]
fn platform_support_dir() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(xdg).join("froxel"));
    }
    Some(home()?.join(".local/share/froxel"))
}

#[cfg(not(any(target_os = "android", windows)))]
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
/// Android. The desktop picks paths in native dialogs instead.
#[cfg(any(target_os = "ios", target_os = "android", target_os = "visionos"))]
pub fn documents_dir() -> PathBuf {
    #[cfg(any(target_os = "ios", target_os = "visionos"))]
    let base = home();
    #[cfg(target_os = "android")]
    let base = crate::android_data_dir();
    let dir = base.unwrap_or_else(std::env::temp_dir).join("Documents");
    let _ = std::fs::create_dir_all(&dir);
    dir
}
