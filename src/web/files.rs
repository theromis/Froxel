//! Files in and out of the page. A browser's file dialog answers later,
//! through a continuation; a file written under [`EXPORTS`] is downloaded
//! when the frame ends.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use js_sys::{Array, Uint8Array};
use wasm_bindgen::prelude::Closure;
use wasm_bindgen::JsValue;

use super::{on_next_frame, page};
use crate::fs;
use crate::state::Session;

/// What the person picked, a folder a time. Gone when the page closes.
const PICKED: &str = "/Picked";
/// What the editor writes for the person, a folder an export.
const EXPORTS: &str = "/Exports";

thread_local! {
    static NEXT: Cell<u32> = const { Cell::new(1) };
    /// Every export's folder, and the name of its archive when it holds more
    /// than one file. The folders stay: a panel may write to its path again.
    static OPEN: RefCell<BTreeMap<PathBuf, String>> = const { RefCell::new(BTreeMap::new()) };
}

/// A new folder in `parent`.
fn folder(parent: &str) -> PathBuf {
    let number = NEXT.replace(NEXT.get() + 1);
    let path = Path::new(parent).join(number.to_string());
    let _ = fs::create_dir_all(&path);
    path
}

/// A name without a folder in it.
fn clean(name: &str) -> String {
    let name = name.replace(['/', '\\', ':'], "_");
    match name.trim() {
        "" | "." | ".." => "file".to_owned(),
        name => name.to_owned(),
    }
}

/// Let the person pick files, and call `then` with those of `extensions`.
/// Those of `parts` belong to one of them and are beside it in its folder.
pub(crate) fn pick(
    extensions: &[&str],
    parts: &[&str],
    many: bool,
    then: impl FnOnce(&mut Session, Vec<PathBuf>) + 'static,
) {
    let many = many || !parts.is_empty();
    // Phones know few file kinds by their extension and hide the rest.
    let accept = if super::fine_pointer() {
        let kinds = extensions.iter().chain(parts);
        kinds.map(|e| format!(".{e}")).collect::<Vec<_>>().join(",")
    } else {
        String::new()
    };
    let extensions: Vec<String> = extensions.iter().map(|e| (*e).to_owned()).collect();
    let picked = Closure::once_into_js(move |files: JsValue| {
        let folder = folder(PICKED);
        for file in Array::from(&files) {
            let file = Array::from(&file);
            let name = clean(&file.get(0).as_string().unwrap_or_default());
            let _ = fs::write(folder.join(name), Uint8Array::new(&file.get(1)).to_vec());
        }
        on_next_frame(move |session| arrive(session, &folder, &extensions, then));
    });
    let failed = Closure::once_into_js(|error: JsValue| {
        let error = super::text(&error);
        on_next_frame(move |session| {
            session.status = tr_fmt!("Could not read the file: {0}", error);
        });
    });
    let (open, cancel) = (tr!("Open…"), tr!("Cancel"));
    page::pick(&accept, many, open, cancel, &picked, &failed);
}

/// Read the files dropped on the window, then call `then` with those of
/// `extensions`.
pub(crate) fn take_drops(
    files: Vec<egui::DroppedFileHandle>,
    extensions: &[&str],
    then: impl FnOnce(&mut Session, Vec<PathBuf>) + 'static,
) {
    let extensions: Vec<String> = extensions.iter().map(|e| (*e).to_owned()).collect();
    wasm_bindgen_futures::spawn_local(async move {
        let folder = folder(PICKED);
        for file in files {
            match file.bytes_async().await {
                Ok(bytes) => {
                    let name = clean(&file.path().to_string_lossy());
                    let _ = fs::write(folder.join(name), bytes);
                }
                Err(error) => {
                    on_next_frame(move |session| {
                        session.status = tr_fmt!("Could not read the file: {0}", error);
                    });
                    return;
                }
            }
        }
        on_next_frame(move |session| arrive(session, &folder, &extensions, then));
    });
}

fn arrive(
    session: &mut Session,
    folder: &Path,
    extensions: &[String],
    then: impl FnOnce(&mut Session, Vec<PathBuf>),
) {
    let fits = |path: &PathBuf| {
        path.extension()
            .is_some_and(|e| extensions.contains(&e.to_string_lossy().to_ascii_lowercase()))
    };
    let files: Vec<PathBuf> = files_in(folder).into_iter().filter(fits).collect();
    if files.is_empty() {
        let kinds: Vec<String> = extensions.iter().map(|e| format!(".{e}")).collect();
        session.status = tr_fmt!("Choose a file of this kind: {0}.", kinds.join(", "));
        return;
    }
    then(session, files);
}

/// Every file below `folder`, by name.
fn files_in(folder: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            files.extend(files_in(&entry.path()));
        } else {
            files.push(entry.path());
        }
    }
    files
}

/// The place of an opened model. What was picked is gone with the page, so
/// it is copied to Documents, where Save writes and Open Recent looks:
/// under its name, or as `frog 2.vox` when another model has that.
pub(crate) fn keep(path: &Path, bytes: &[u8]) -> PathBuf {
    if !path.starts_with(PICKED) {
        return path.to_path_buf();
    }
    let folder = crate::paths::documents_dir();
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let mut kept = folder.join(format!("{stem}.vox"));
    for number in 2.. {
        match fs::read(&kept) {
            Ok(old) if old == bytes => break,
            Ok(_) => kept = folder.join(format!("{stem} {number}.vox")),
            Err(_) => {
                let _ = fs::write(&kept, bytes);
                break;
            }
        }
    }
    kept
}

/// Where a file called `name` is written to be downloaded.
pub(crate) fn export_file(name: &str) -> PathBuf {
    let path = folder(EXPORTS).join(clean(name));
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    open(&path, &stem);
    path
}

/// A folder whose files are downloaded, as `name.zip` when there are more
/// than one.
pub(crate) fn export_folder(name: &str) -> PathBuf {
    let path = folder(EXPORTS).join(clean(name));
    let _ = fs::create_dir_all(&path);
    open(&path, name);
    path
}

fn open(path: &Path, archive: &str) {
    let folder = path.parent().unwrap_or(path).to_path_buf();
    OPEN.with_borrow_mut(|open| open.insert(folder, archive.to_owned()));
}

/// Download what the frame wrote into the exports' folders.
pub(super) fn hand_over(session: &mut Session) {
    let folders = OPEN.with_borrow(|open| open.clone());
    for (folder, archive) in folders {
        let paths = files_in(&folder);
        let mut files = Vec::new();
        for path in &paths {
            let name = path.strip_prefix(&folder).unwrap_or(path);
            let bytes = fs::read(path).unwrap_or_default();
            let _ = fs::remove_file(path);
            files.push((name.to_string_lossy().into_owned(), bytes));
        }
        match &mut files[..] {
            [] => {}
            [(name, bytes)] => {
                let name = name.rsplit('/').next().unwrap_or(name);
                page::download(name, &Uint8Array::from(&bytes[..]));
            }
            _ => match zip(&files) {
                Ok(bytes) => {
                    page::download(&format!("{archive}.zip"), &Uint8Array::from(&bytes[..]));
                }
                Err(error) => session.status = error.to_string(),
            },
        }
    }
}

/// An uncompressed archive: a PNG and a glb with its textures do not shrink.
fn zip(files: &[(String, Vec<u8>)]) -> zip::result::ZipResult<Vec<u8>> {
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in files {
        archive.start_file(name.as_str(), options)?;
        archive.write_all(bytes)?;
    }
    Ok(archive.finish()?.into_inner())
}
