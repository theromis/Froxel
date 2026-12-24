//! The files the browser keeps: everything under the support folder and the
//! Documents folder, one record a file, in IndexedDB. They are read into
//! memory when the page opens, and each frame's changes go back when it
//! ends. The browser takes or refuses each file later, and on its own: one
//! it has no room for does not hold up the others.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::time::Duration;

use js_sys::{Array, Uint8Array};
use wasm_bindgen::prelude::Closure;
use wasm_bindgen::{JsCast, JsValue};

use super::{on_next_frame, page, text};
use crate::clock::{Instant, SystemTime};
use crate::fs;
use crate::fs::writes::{Answer, Writes};
use crate::state::recovery;

/// How long a recovery copy that the browser cannot read may stay: it may
/// read it at another start, or never again.
const UNREADABLE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

thread_local! {
    static WRITES: RefCell<Writes> = const { RefCell::new(Writes::new()) };
    static ASKED: Cell<bool> = const { Cell::new(false) };
}

fn support() -> PathBuf {
    crate::paths::support_dir().unwrap_or_default()
}

/// The recovery copies' folder. A file in it belongs to the tab that wrote it.
fn copies() -> PathBuf {
    support().join("recovery")
}

/// Read the stored files. Without them the editor still works, and keeps
/// nothing after the page closes. A file that cannot be read is named in the
/// error, and the others are there.
pub(super) async fn load() -> Result<(), String> {
    for folder in [support(), crate::paths::documents_dir()] {
        let _ = fs::create_dir_all(&folder);
        fs::keep(&folder);
    }
    let copies = copies();
    let files = page::load(&copies.join("").to_string_lossy())
        .await
        .map_err(|error| text(&error))?;
    let mut unread = Vec::new();
    for file in Array::from(&files) {
        let file = Array::from(&file);
        let Some(path) = file.get(0).as_string().map(PathBuf::from) else {
            continue;
        };
        if !file.get(1).is_null() {
            restore(&path, &file);
        } else if path.starts_with(&copies) && recovery::older(&path, UNREADABLE) {
            WRITES.with_borrow_mut(|writes| writes.delete_copy(path));
        } else {
            unread.push(crate::paths::shown(&path));
        }
    }
    settle();
    let changed = Closure::<dyn Fn(Array)>::new(|file: Array| {
        let Some(path) = file.get(0).as_string().map(PathBuf::from) else {
            return;
        };
        // At once: a hidden tab draws no frame, and when it is closed it
        // must not write what it had here over this.
        WRITES.with_borrow_mut(|writes| writes.overtaken(&path));
        restore(&path, &file);
        on_next_frame(|_| ());
    });
    page::watch(changed.as_ref());
    changed.forget();
    if unread.is_empty() {
        return Ok(());
    }
    Err(unread.join(", "))
}

/// Put one stored file, `[path, bytes, milliseconds]`, into memory, or take
/// it out when another tab has deleted it and the bytes are null.
fn restore(path: &Path, file: &Array) {
    match file.get(1).dyn_into::<Uint8Array>() {
        Ok(bytes) => {
            let since = Duration::from_millis(file.get(2).as_f64().unwrap_or(0.0) as u64);
            fs::restore(path, bytes.to_vec(), SystemTime::UNIX_EPOCH + since);
        }
        Err(_) => fs::forget(path),
    }
}

/// Send the files changed since the last call to the browser, and at times
/// once more those that it has refused.
pub(super) fn sync() {
    send_changes(false);
    fs::note(WRITES.with_borrow_mut(|writes| writes.retry(Instant::now())));
    send_changes(true);
}

fn send_changes(again: bool) {
    if !fs::changed() {
        return;
    }
    let mut changes = Vec::new();
    fs::take_changes(|path, file| {
        // A copy: it outlives the call, and a view would not survive a
        // memory that grows.
        let file = file.map(|(bytes, time)| (Uint8Array::from(bytes), milliseconds(time)));
        changes.push((path.to_path_buf(), file));
    });
    // First what makes room, last what needs the most.
    changes.sort_by_key(|(_, file)| file.as_ref().map(|(bytes, _)| bytes.length()));
    let copies = copies();
    for (path, file) in changes {
        if file.is_none() && path.starts_with(&copies) {
            WRITES.with_borrow_mut(|writes| writes.delete_copy(path));
        } else {
            send(path, file, again);
        }
    }
    settle();
    if !ASKED.replace(true) {
        page::persist();
    }
}

/// Write one file, its bytes and time, or take it away.
fn send(path: PathBuf, file: Option<(Uint8Array, f64)>, again: bool) {
    let name = path.to_string_lossy().into_owned();
    let number = WRITES.with_borrow_mut(|writes| writes.send(path.clone(), file.is_some(), again));
    let answer = move |error: JsValue| match error.as_string() {
        Some(error) => refused(number, path, &error),
        None => taken(number, path),
    };
    let answer = Closure::once_into_js(answer);
    match file {
        Some((bytes, time)) => page::store(&name, &bytes, time, &answer),
        None => page::store(&name, &JsValue::NULL, 0.0, &answer),
    }
}

fn taken(number: u32, path: PathBuf) {
    let before = refusal();
    let answer = WRITES.with_borrow_mut(|writes| writes.answered(number, None, Instant::now()));
    settle();
    if answer != (Answer::Taken { again: true }) {
        return;
    }
    on_next_frame(move |session| {
        if session.path.as_ref() == Some(&path) {
            session.unstored = false;
        }
        if refusal().is_none() && before.as_ref() == Some(&session.status) {
            session.status = tr_mark!("The browser has stored the files now.").into();
        }
    });
}

fn refused(number: u32, path: PathBuf, error: &str) {
    let answer =
        WRITES.with_borrow_mut(|writes| writes.answered(number, Some(error), Instant::now()));
    let Answer::Refused { again } = answer else {
        return settle();
    };
    if path.starts_with(copies()) && !fs::is_file(&path) {
        // A copy that is not needed any more. It goes when the browser takes
        // something else.
        return WRITES.with_borrow_mut(|writes| writes.delete_copy(path));
    }
    on_next_frame(move |session| {
        if session.path.as_ref() == Some(&path) {
            // Save has called it saved.
            session.unstored = true;
        }
        if let Some(refusal) = refusal().filter(|_| !again) {
            session.status = refusal;
        }
    });
}

/// Delete the recovery copies that nothing waits for any more.
fn settle() {
    let documents = crate::paths::documents_dir();
    for path in WRITES.with_borrow_mut(|writes| writes.settled(&documents)) {
        send(path, None, false);
    }
}

/// Why the browser does not have all files, for the status line
/// (`i18n::tr_status`).
pub(crate) fn refusal() -> Option<String> {
    let error = WRITES.with_borrow(|writes| writes.refusal().map(str::to_owned))?;
    Some(tr_fmt!("Could not store files in this browser: {0}", error))
}

/// A document or a model of the library that is only in memory: the browser
/// has refused it, or has not answered yet.
pub(super) fn waiting() -> bool {
    let documents = crate::paths::documents_dir();
    let models = support().join("models");
    WRITES.with_borrow(|writes| {
        writes.wait_for(|path| {
            path.starts_with(&documents)
                || path.starts_with(&models) && path.extension().is_some_and(|kind| kind == "vox")
        })
    })
}

/// Let another tab offer these recovery copies.
pub(crate) fn release<'a>(copies: impl Iterator<Item = &'a Path>) {
    let paths: Array = copies
        .map(|path| JsValue::from_str(&path.to_string_lossy()))
        .collect();
    page::release(&paths);
}

fn milliseconds(time: SystemTime) -> f64 {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as f64
}
