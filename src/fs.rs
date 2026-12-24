//! The files Froxel reads and writes: `std::fs`, and in the browser, which
//! has none, an in-memory file system with the same names (`memory`).
//!
//! Code that runs in the browser uses this module in place of `std::fs`,
//! `tempfile`, and the `Path` methods that ask the disk: `Path::is_file`
//! and the like always ask `std`. `tests/web.rs` checks that it does.

#[cfg(any(target_arch = "wasm32", test))]
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) mod memory;
#[cfg(any(target_arch = "wasm32", test))]
pub(crate) mod writes;

#[cfg(target_arch = "wasm32")]
pub(crate) use memory::*;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use std::fs::*;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use tempfile::{tempdir_in, NamedTempFile, TempDir};

use std::io;
use std::path::{Path, PathBuf};

/// `Path::is_file`, asked here.
pub(crate) fn is_file(path: impl AsRef<Path>) -> bool {
    metadata(path).is_ok_and(|stat| stat.is_file())
}

/// `Path::is_dir`, asked here.
pub(crate) fn is_dir(path: impl AsRef<Path>) -> bool {
    metadata(path).is_ok_and(|stat| stat.is_dir())
}

/// `Path::is_symlink`, asked here.
pub(crate) fn is_symlink(path: impl AsRef<Path>) -> bool {
    symlink_metadata(path).is_ok_and(|stat| stat.is_symlink())
}

/// Both names are of one file.
pub(crate) fn same_file(a: impl AsRef<Path>, b: impl AsRef<Path>) -> io::Result<bool> {
    #[cfg(not(target_arch = "wasm32"))]
    return same_file::is_same_file(a, b);
    #[cfg(target_arch = "wasm32")]
    Ok(canonicalize(a)? == canonicalize(b)?)
}

/// `Path::is_absolute`, which is false for every path in the browser.
pub(crate) fn is_absolute(path: impl AsRef<Path>) -> bool {
    path.as_ref().is_absolute() || cfg!(target_arch = "wasm32") && path.as_ref().has_root()
}

/// A folder for files that need not outlive the run.
pub(crate) fn temp_dir() -> PathBuf {
    #[cfg(not(target_arch = "wasm32"))]
    return std::env::temp_dir();
    #[cfg(target_arch = "wasm32")]
    {
        let dir = PathBuf::from("/Temp");
        let _ = create_dir_all(&dir);
        dir
    }
}

/// A number no other running Froxel has: the process's, and in the browser
/// a random one, new with every page.
pub(crate) fn run_id() -> u32 {
    #[cfg(not(target_arch = "wasm32"))]
    return std::process::id();
    #[cfg(target_arch = "wasm32")]
    {
        static PAGE: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
        *PAGE.get_or_init(|| {
            let mut bytes = [0; 4];
            let _ = getrandom::fill(&mut bytes);
            u32::from_le_bytes(bytes)
        })
    }
}

#[cfg(test)]
#[path = "../tests/web.rs"]
mod tests;
