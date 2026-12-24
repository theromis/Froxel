//! Recovery copies of unsaved documents.
//!
//! Each published snapshot stays locked while its editor owns it. An abnormal
//! exit releases the lock without deleting the snapshot. A copy's file name
//! carries the time it was written, the identity of its document, and the
//! document's name: `recovery-<nanoseconds>-<id>-<name>.vox`. A launch offers
//! the newest intact copy of each document, within [`MAX_DOCUMENTS`] and
//! [`MAX_BYTES`].
use super::{history, vox, Session};
use crate::clock::{Instant, SystemTime};
use crate::fs::{self, File, NamedTempFile};
use crate::job::Job;
use std::collections::HashSet;
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const INTERVAL: Duration = Duration::from_secs(45);
/// A copy starts once the user has not pressed or typed for this long, or
/// at the latest one more interval after it was due: an edit while the
/// writer still shares a map copies the whole map (135 ms for 2M cells on a
/// moto g6).
const QUIET: Duration = Duration::from_secs(1);
/// Copies an editor keeps of its document: only its newest (the user,
/// 2026-12-15).
const KEEP: usize = 1;
/// Documents a launch offers; copies of older documents are deleted.
const MAX_DOCUMENTS: usize = 8;
/// Disk a launch lets the offered copies use. The newest copy is offered
/// whatever its size; an older one that would pass the bound is deleted.
const MAX_BYTES: u64 = 256 << 20;

/// FNV-1a: the identity of a saved document is its path, and must be the
/// same in every run and build.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The identity of the session's document: its path once it has one, and
/// otherwise a new random number, so two untitled documents never share
/// their copies. In a browser one file may be open in several tabs, each
/// with changes of its own, so there it is the path in this page.
fn identity(session: &Session) -> u64 {
    if let Some(path) = &session.path {
        let id = fnv(path.to_string_lossy().as_bytes());
        return if cfg!(target_arch = "wasm32") {
            id ^ u64::from(fs::run_id())
        } else {
            id
        };
    }
    let mut bytes = [0u8; 8];
    if getrandom::fill(&mut bytes).is_err() {
        let time = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64;
        bytes = (time ^ u64::from(crate::fs::run_id()).rotate_left(32)).to_le_bytes();
    }
    u64::from_le_bytes(bytes)
}

/// The time, document identity, and name in a copy's file name. Copies
/// written before identities (`recovery-<nanoseconds>-<name>.vox`) each
/// count as a document of their own.
fn parse_name(name: &str) -> Option<(u128, u64, String)> {
    let rest = name.strip_prefix("recovery-")?.strip_suffix(".vox")?;
    let (time, rest) = rest.split_once('-')?;
    let time = time.parse().ok()?;
    let tagged = rest
        .split_once('-')
        .filter(|(id, _)| id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()))
        .and_then(|(id, label)| Some((u64::from_str_radix(id, 16).ok()?, label)));
    Some(match tagged {
        Some((id, label)) => (time, id, label.to_owned()),
        None => (time, fnv(name.as_bytes()), rest.to_owned()),
    })
}

/// Whether `new` is a later copy of the document that `old` is a copy of.
#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn replaces(new: &Path, old: &Path) -> bool {
    let read = |path: &Path| parse_name(&path.file_name()?.to_string_lossy());
    let (Some((new, document, _)), Some((old, other, _))) = (read(new), read(old)) else {
        return false;
    };
    document == other && new > old
}

/// Whether the copy at `path` was written more than `age` ago.
#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn older(path: &Path, age: Duration) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    parse_name(&name)
        .is_some_and(|(written, ..)| written + age.as_nanos() < now.unwrap_or_default().as_nanos())
}

struct CopyFile {
    path: PathBuf,
    file: File,
    /// When it was written, in nanoseconds since 1970.
    time: u128,
    /// The document it is a copy of.
    id: u64,
    /// The document's name when it was written.
    label: String,
}

impl CopyFile {
    fn open(path: PathBuf, file: File) -> Option<Self> {
        let name = path.file_name()?.to_string_lossy().into_owned();
        let (time, id, label) = parse_name(&name)?;
        Some(Self {
            path,
            file,
            time,
            id,
            label,
        })
    }

    fn discard(self) {
        drop(self.file);
        if let Err(e) = fs::remove_file(&self.path) {
            eprintln!("Could not remove recovery copy: {e}");
        }
    }

    fn len(&self) -> u64 {
        self.file.metadata().map(|m| m.len()).unwrap_or(0)
    }

    /// The file is a whole VOX file: its `MAIN` chunk ends where the file
    /// does. A copy is written in full before it gets its name, so a copy
    /// that fails this was damaged afterwards.
    fn intact(&self) -> bool {
        let mut head = [0u8; 20];
        let mut reader = &self.file;
        if reader.rewind().is_err() || reader.read_exact(&mut head).is_err() {
            return false;
        }
        let word = |at: usize| u32::from_le_bytes(head[at..at + 4].try_into().unwrap());
        &head[0..4] == b"VOX "
            && &head[8..12] == b"MAIN"
            && word(12) == 0
            && 20 + u64::from(word(16)) == self.len()
    }

    /// The name a recovered document gets: the copy's, marked, so a save
    /// does not offer the original file's name.
    fn recovered_name(&self) -> String {
        let name = self.label.strip_suffix(".vox").unwrap_or(&self.label);
        if name.is_empty() || name == "Recovered" || name.ends_with(" (recovered)") {
            return if name.is_empty() { "Recovered" } else { name }.to_owned();
        }
        format!("{name} (recovered)")
    }

    fn restore(&self, session: &mut Session) -> Result<(), String> {
        let mut bytes = Vec::new();
        let mut reader = &self.file;
        reader.rewind().map_err(|e| e.to_string())?;
        reader.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        session.import_bytes(&bytes)?;
        session.path = None;
        session.name_hint = Some(self.recovered_name());
        session.mark_unsaved();
        session.frame_camera();
        session.status = tr_mark!("Recovered a copy. Save it under a new name.").into();
        Ok(())
    }
}

/// Lock `file` for this editor, or fail at once if another process holds
/// it. Android's standard library has no file locks ("try_lock() not
/// supported"), so there `flock` is called directly: the lock std takes on
/// the other Unix systems, released when the file closes.
fn lock(file: &File) -> io::Result<()> {
    #[cfg(target_os = "android")]
    {
        use std::os::fd::AsRawFd;
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        file.try_lock().map_err(io::Error::from)
    }
}

/// Every copy no running editor holds, newest first, locked for this one.
fn available(root: &Path) -> Vec<CopyFile> {
    let mut files = Vec::new();
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let path = entry.path();
        let Ok(file) = File::options().read(true).write(true).open(&path) else {
            continue;
        };
        if lock(&file).is_ok() {
            files.extend(CopyFile::open(path, file));
        }
    }
    files.sort_by(|a, b| (b.time, &b.path).cmp(&(a.time, &a.path)));
    files
}

/// The copies a launch offers: the newest intact copy of each document, at
/// most `documents` of them and `bytes` together. The rest are deleted:
/// older and damaged copies of an offered document, and the documents past
/// the bounds.
fn offered(root: &Path, documents: usize, bytes: u64) -> Vec<CopyFile> {
    let mut seen = HashSet::new();
    let mut kept: Vec<CopyFile> = Vec::new();
    let mut used = 0;
    for copy in available(root) {
        if seen.contains(&copy.id) || !copy.intact() {
            copy.discard();
            continue;
        }
        seen.insert(copy.id);
        let size = copy.len();
        if kept.len() >= documents || (!kept.is_empty() && used + size > bytes) {
            copy.discard();
            continue;
        }
        used += size;
        kept.push(copy);
    }
    kept
}

/// Local wall-clock time of a copy, `2026-12-16 14:05`. Without a time
/// zone database (Windows) it is UTC and says so.
/// A copy's local time and age: minutes for the first hour, hours for two
/// days, then days.
fn age_label(time: String, age: Duration) -> String {
    let minutes = age.as_secs() / 60;
    if minutes < 60 {
        trf!("{0} · {1} min ago", time, minutes)
    } else if minutes < 48 * 60 {
        trf!("{0} · {1} h ago", time, minutes / 60)
    } else {
        trf!("{0} · {1} d ago", time, minutes / (24 * 60))
    }
}

#[cfg(target_arch = "wasm32")]
fn clock(nanos: u128) -> String {
    crate::web::local_time((nanos / 1_000_000_000) as i64)
}

#[cfg(not(target_arch = "wasm32"))]
fn clock(nanos: u128) -> String {
    let secs = (nanos / 1_000_000_000) as i64;
    #[cfg(unix)]
    {
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        let t = secs as libc::time_t;
        if !unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
            return format!(
                "{:04}-{:02}-{:02} {:02}:{:02}",
                tm.tm_year + 1900,
                tm.tm_mon + 1,
                tm.tm_mday,
                tm.tm_hour,
                tm.tm_min
            );
        }
    }
    // Days to a civil date (Howard Hinnant's `civil_from_days`).
    let days = secs.div_euclid(86_400);
    let minute = secs.rem_euclid(86_400) / 60;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        minute / 60,
        minute % 60
    )
}

// Compare in the worker. An unchanged idle document must not rotate
// earlier distinct versions out of the recovery list.
fn matches_last(mut file: File, bytes: &[u8]) -> io::Result<bool> {
    if file.metadata()?.len() != bytes.len() as u64 {
        return Ok(false);
    }
    file.rewind()?;
    let mut buffer = [0u8; 16384];
    for chunk in bytes.chunks(buffer.len()) {
        file.read_exact(&mut buffer[..chunk.len()])?;
        if &buffer[..chunk.len()] != chunk {
            return Ok(false);
        }
    }
    Ok(true)
}

fn stage(root: &Path, bytes: &[u8]) -> io::Result<NamedTempFile> {
    fs::create_dir_all(root)?;
    let mut file = NamedTempFile::new_in(root)?;
    lock(file.as_file())?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    Ok(file)
}

fn publish(temp: NamedTempFile, id: u64, name: &str) -> io::Result<CopyFile> {
    let time = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let label: String = name
        .chars()
        .take(48)
        .map(|c| {
            if c.is_alphanumeric() || " -_.()".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let path = temp
        .path()
        .with_file_name(format!("recovery-{time:020}-{id:016x}-{label}.vox"));
    let file = temp.persist_noclobber(&path)?;
    Ok(CopyFile {
        path,
        file,
        time,
        id,
        label,
    })
}

pub(crate) struct Recovery {
    root: Option<PathBuf>,
    pending: Vec<CopyFile>,
    owned: Vec<CopyFile>,
    epoch: u64,
    /// The identity of the session's document, in its copies' names.
    id: u64,
    due: Instant,
    /// The last press or key, for [`QUIET`].
    touched: Option<Instant>,
    writer: Option<Job<Result<Option<NamedTempFile>, String>>>,
    error: Option<String>,
    confirm_delete: Option<usize>,
}

impl Recovery {
    pub fn new(session: &Session) -> Self {
        let root = crate::paths::support_dir().map(|dir| dir.join("recovery"));
        Self::at(session, root)
    }

    fn at(session: &Session, root: Option<PathBuf>) -> Self {
        // Copies a running editor holds are locked and not listed here.
        let pending = root
            .as_deref()
            .map(|root| offered(root, MAX_DOCUMENTS, MAX_BYTES))
            .unwrap_or_default();
        Self {
            root,
            pending,
            owned: Vec::new(),
            epoch: session.saved_epoch,
            id: identity(session),
            due: Instant::now() + INTERVAL,
            touched: None,
            writer: None,
            error: None,
            confirm_delete: None,
        }
    }

    pub fn clear(&mut self) {
        // Detached workers can only finish a temporary file, never publish it.
        self.writer = None;
        for file in self.owned.drain(..) {
            file.discard();
        }
        self.due = Instant::now() + INTERVAL;
    }

    fn tick(&mut self, session: &mut Session) -> Result<(), String> {
        if self.epoch != session.saved_epoch {
            self.clear();
            self.epoch = session.saved_epoch;
            // Opened, saved, or new: a new document, or one with a path now.
            self.id = identity(session);
        }
        if self.land(session, false)? {
            return Ok(());
        }
        if Instant::now() < self.wake() {
            return Ok(());
        }
        self.due = Instant::now() + INTERVAL;
        if !session.has_unsaved_changes() {
            self.clear();
            return Ok(());
        }
        let root = self.root.clone().ok_or("No writable recovery directory")?;
        let previous = self
            .owned
            .last()
            .and_then(|copy| copy.file.try_clone().ok());
        let mut snap = session.snapshot();
        let markers = session.encode_markers();
        self.writer = Some(
            crate::job::spawn("recovery", None, move || {
                // Copy the maps and let go of the shared ones before
                // writing: an edit meanwhile then writes in place. The
                // copy takes about a tenth of the write.
                history::unshare(&mut snap.objects);
                let bytes = vox::save_document(
                    &snap.objects,
                    &snap.palette,
                    &snap.materials,
                    snap.graph.as_ref(),
                    (&snap.skeleton, &snap.clips),
                    markers,
                    snap.face_uv,
                )?;
                if previous.is_some_and(|file| matches_last(file, &bytes).unwrap_or(false)) {
                    return Ok(None);
                }
                stage(&root, &bytes).map(Some).map_err(|e| e.to_string())
            })
            .map_err(|e| e.to_string())?,
        );
        Ok(())
    }

    /// Publish the copy the writer finished. With `wait`, wait for a copy
    /// still being written; without, true means it is still being written.
    fn land(&mut self, session: &mut Session, wait: bool) -> Result<bool, String> {
        let Some(worker) = self.writer.take() else {
            return Ok(false);
        };
        if !wait && !worker.is_finished() {
            self.writer = Some(worker);
            return Ok(true);
        }
        let Some(temp) = worker
            .join()
            .map_err(|_| "Background writer stopped".to_owned())??
        else {
            return Ok(false);
        };
        if session.has_unsaved_changes() {
            let copy =
                publish(temp, self.id, &session.document_name()).map_err(|e| e.to_string())?;
            self.owned.push(copy);
            if self.owned.len() > KEEP {
                self.owned.remove(0).discard();
            }
        }
        Ok(false)
    }

    /// Write a copy of the unsaved document now and wait until it is on
    /// disk. The window calls it when a phone or tablet sends the app to
    /// the background (`Suspended`): the system may stop the app there
    /// without another frame, and a copy waiting for its 45 s would lose
    /// the last edits. Nothing happens while the recovery screen is up.
    pub fn flush(&mut self, session: &mut Session) -> Result<(), String> {
        if !self.pending.is_empty() {
            return Ok(());
        }
        self.land(session, true)?;
        self.due = Instant::now();
        // Going to the background: no edit can follow.
        self.touched = None;
        self.tick(session)?;
        self.land(session, true)?;
        Ok(())
    }

    /// The recovery list is on screen, asking what to do with old copies.
    pub fn asking(&self) -> bool {
        !self.pending.is_empty()
    }

    /// A recovery whose copies live under `root`, driven without an egui
    /// frame by the visionOS tabletop (`crate::tabletop`): it calls
    /// [`Recovery::tick_headless`] after its edits and [`Recovery::flush`]
    /// when the scene goes to the background.
    #[cfg(any(test, feature = "tabletop"))]
    pub(crate) fn headless(session: &Session, root: PathBuf) -> Self {
        Self::at(session, Some(root))
    }

    /// What [`Recovery::update`] does on a frame, without a window: an edit
    /// (`touched`) delays the next copy until the person is quiet. Nothing
    /// happens while earlier copies wait for an answer.
    #[cfg(any(test, feature = "tabletop"))]
    pub(crate) fn tick_headless(
        &mut self,
        session: &mut Session,
        touched: bool,
    ) -> Result<(), String> {
        if touched {
            self.touched = Some(Instant::now());
        }
        if !self.pending.is_empty() {
            return Ok(());
        }
        self.tick(session)
    }

    /// The copies an earlier run left, offered on this launch.
    #[cfg(any(test, feature = "tabletop"))]
    pub(crate) fn offered_count(&self) -> usize {
        self.pending.len()
    }

    /// Open offered copy `i` as the document, as the recovery list does.
    #[cfg(any(test, feature = "tabletop"))]
    pub(crate) fn recover_offered(
        &mut self,
        i: usize,
        session: &mut Session,
    ) -> Result<(), String> {
        if i >= self.pending.len() {
            return Err(tr_fmt!("No recovery copy {0}", i));
        }
        self.recover(i, session)
    }

    /// Keep every offered copy for the next launch, as the list's Later does.
    #[cfg(any(test, feature = "tabletop"))]
    pub(crate) fn keep_offered(&mut self) {
        self.defer();
    }

    /// When the next copy may start: when it is due and the user is quiet.
    fn wake(&self) -> Instant {
        match self.touched {
            Some(touched) => (touched + QUIET).max(self.due).min(self.due + INTERVAL),
            None => self.due,
        }
    }

    pub fn update(&mut self, ui: &mut egui::Ui, session: &mut Session) -> bool {
        let ctx = ui.ctx().clone();
        let pressed = ctx.input(|i| {
            i.pointer.any_down()
                || i.events.iter().any(|event| {
                    matches!(
                        event,
                        egui::Event::Key { .. }
                            | egui::Event::Text(_)
                            | egui::Event::PointerButton { .. }
                            | egui::Event::Touch { .. }
                    )
                })
        });
        if pressed {
            self.touched = Some(Instant::now());
        }
        if self.pending.is_empty() {
            if let Err(e) = self.tick(session) {
                session.status = tr_fmt!("Recovery copy failed: {0}", e);
                eprintln!("{}", session.status);
            }
            ctx.request_repaint_after(if self.writer.is_some() {
                Duration::from_millis(250)
            } else {
                self.wake().saturating_duration_since(Instant::now())
            });
            return false;
        }
        let mut selected = 0;
        let mut deleting = false;
        egui::CentralPanel::default().show(ui, |ui| {
            if crate::mobile::active() {
                // Buttons a finger can hit, as on the phone's toolbars.
                let spacing = ui.spacing_mut();
                spacing.interact_size.y = crate::mobile::TOUCH;
                spacing.button_padding.x = spacing.button_padding.x.max(12.0);
                spacing.item_spacing.x = spacing.item_spacing.x.max(12.0);
            }
            ui.heading(tr!("Recover unsaved work"));
            ui.label(tr!(
                "Open a copy as a new document. The original file stays unchanged."
            ));
            if let Some(e) = &self.error {
                ui.label(e);
            }
            if ui.button(tr!("Decide next launch")).clicked() {
                self.defer();
                return;
            }
            egui::ScrollArea::vertical().show(ui, |ui| {
                for (i, copy) in self.pending.iter().enumerate() {
                    let written = SystemTime::UNIX_EPOCH
                        + Duration::from_nanos(copy.time.min(u64::MAX as u128) as u64);
                    let age = written.elapsed().unwrap_or_default();
                    ui.separator();
                    ui.strong(&copy.label);
                    ui.label(age_label(clock(copy.time), age));
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(tr!("Recover")).clicked() {
                            selected = i + 1;
                        }
                        if self.confirm_delete == Some(i) {
                            if ui.button(tr!("Confirm delete")).clicked() {
                                deleting = true;
                                selected = i + 1;
                            }
                            if ui.button(tr!("Cancel")).clicked() {
                                self.confirm_delete = None;
                            }
                        } else if crate::icons::button(
                            ui,
                            crate::icons::glyph::TRASH,
                            tr!("Delete copy"),
                        )
                        .clicked()
                        {
                            self.confirm_delete = Some(i);
                        }
                    });
                }
            });
        });
        if selected != 0 {
            let i = selected - 1;
            self.confirm_delete = None;
            if deleting {
                self.delete(i);
            } else if session.has_unsaved_changes() {
                self.error =
                    Some(tr!("Save the current document before recovering another copy.").into());
            } else if let Err(e) = self.recover(i, session) {
                self.error = Some(e);
            }
        }
        ctx.request_repaint_after(Duration::from_secs(1));
        true
    }

    /// Keep every offered copy for the next launch, or for another window
    /// that opens before.
    fn defer(&mut self) {
        #[cfg(target_arch = "wasm32")]
        crate::web::release(self.pending.iter().map(|copy| copy.path.as_path()));
        self.pending.clear();
    }

    fn delete(&mut self, i: usize) {
        self.pending.remove(i).discard();
    }

    /// Open offered copy `i` as the session's document. Its later copies
    /// replace it; the other offered copies wait for the next launch.
    fn recover(&mut self, i: usize, session: &mut Session) -> Result<(), String> {
        self.pending[i].restore(session)?;
        self.epoch = session.saved_epoch;
        let copy = self.pending.remove(i);
        self.id = copy.id;
        self.owned.push(copy);
        let others = self.pending.len();
        if others > 0 {
            session.status = if others == 1 {
                tr_fmt!(
                    "{0} 1 other copy waits for the next launch.",
                    session.status
                )
            } else {
                tr_fmt!(
                    "{0} {1} other copies wait for the next launch.",
                    session.status,
                    others
                )
            };
        }
        self.defer();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_now(recovery: &mut Recovery, session: &mut Session) {
        recovery.due = Instant::now();
        recovery.tick(session).unwrap();
        while !recovery.writer.as_ref().unwrap().is_finished() {
            std::thread::sleep(Duration::from_millis(1));
        }
        recovery.tick(session).unwrap();
    }

    #[test]
    fn crash_recovery_is_locked_rotated_and_never_overwrites_the_source() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.vox");
        fs::write(&source, b"original").unwrap();
        let mut session = Session::new();
        session.path = Some(source.clone());
        session.mark_unsaved();
        let mut recovery = Recovery::at(&session, Some(dir.path().into()));
        for slot in 1..=4 {
            session.objects[0].cells.insert((0, 0, 0), slot);
            write_now(&mut recovery, &mut session);
        }
        assert_eq!(recovery.owned.len(), KEEP);
        let oldest = recovery.owned[0].path.clone();
        write_now(&mut recovery, &mut session);
        assert_eq!(recovery.owned[0].path, oldest);
        assert!(available(dir.path()).is_empty());
        drop(recovery);
        let files = available(dir.path());
        assert_eq!(files.len(), KEEP);
        let mut restored = Session::new();
        files[0].restore(&mut restored).unwrap();
        assert!(restored.path.is_none());
        assert!(restored.has_unsaved_changes());
        // VOX normalizes local coordinates on first save. Compare with a
        // normal load of the original document's serialized bytes.
        let mut normal = Session::new();
        normal.import_bytes(&session.vox_bytes().unwrap()).unwrap();
        assert_eq!(
            normal.round_trip_differences(&restored),
            Vec::<String>::new()
        );
        assert_eq!(fs::read(source).unwrap(), b"original");
    }

    /// Going to the background writes the copy at once, not at the next
    /// 45 s tick, and a second flush with nothing changed adds none.
    #[test]
    fn going_to_the_background_writes_a_copy_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = Session::new();
        session.mark_unsaved();
        let mut recovery = Recovery::at(&session, Some(dir.path().into()));
        session.objects[0].cells.insert((1, 2, 3), 5);
        recovery.flush(&mut session).unwrap();
        assert_eq!(recovery.owned.len(), 1);
        assert!(recovery.writer.is_none());
        recovery.flush(&mut session).unwrap();
        assert_eq!(recovery.owned.len(), 1);
        drop(recovery);
        let files = available(dir.path());
        assert_eq!(files.len(), 1);
        let mut restored = Session::new();
        files[0].restore(&mut restored).unwrap();
        let mut normal = Session::new();
        normal.import_bytes(&session.vox_bytes().unwrap()).unwrap();
        assert_eq!(
            normal.round_trip_differences(&restored),
            Vec::<String>::new()
        );
    }

    /// A document with every modifier alone and in a mix, a scripted
    /// object, two objects of one name, a hidden one, a hand-edited stack,
    /// and Undo and Redo behind it.
    fn busy_document() -> Session {
        use crate::remote::apply;
        use serde_json::json;
        let mut doc = Session::new();
        doc.replace_empty();
        let fill = crate::ops::by_tool("fill_box").unwrap().method;
        let stacks = [
            json!([{"type": "mirror", "axis": "x"}]),
            json!([{"type": "recolor", "from": 2, "to": 6}]),
            json!([{"type": "array", "count": 3, "offset": [0, 9, 0]}]),
            json!([{"type": "bevel", "size": 1}]),
            json!([{"type": "noise", "amplitude": 2, "scale": 4, "seed": 7}]),
            json!([{"type": "smooth"}]),
            json!([
                {"type": "array", "count": 2, "offset": [0, 0, 9]},
                {"type": "noise", "amplitude": 1.5, "scale": 3, "seed": 3},
                {"type": "recolor", "from": 2, "to": 9, "enabled": false},
                {"type": "mirror", "axis": "y"}
            ]),
        ];
        for (i, stack) in stacks.iter().enumerate() {
            if i > 0 {
                let position = [i as i32 * 30, 0, 0];
                apply(&mut doc, "object.add", &json!({"position": position})).unwrap();
            }
            apply(
                &mut doc,
                fill,
                &json!({"min": [-3, -4, -2], "max": [4, 3, 5], "palette": 2}),
            )
            .unwrap();
            let name = if i < 2 {
                "twin".to_string()
            } else {
                format!("part {i}")
            };
            apply(&mut doc, "object.set", &json!({"index": i, "name": name})).unwrap();
            apply(
                &mut doc,
                "modifiers.set",
                &json!({"object": i, "modifiers": stack}),
            )
            .unwrap();
        }
        apply(&mut doc, "object.set", &json!({"index": 3, "hidden": true})).unwrap();
        // A hand edit after the stack ran: it waits for Bake or Remove.
        doc.objects[5].cells.remove(&(0, 0, 0));
        apply(
            &mut doc,
            "object.add",
            &json!({"position": [0, 60, 0], "name": "scripted"}),
        )
        .unwrap();
        let scripted = doc.objects.len() - 1;
        doc.set_script(scripted, "fill_box(0, 0, 0, 5, 2, 3, 4);")
            .unwrap();
        doc.regenerate_script(scripted).unwrap();
        apply(
            &mut doc,
            "modifiers.set",
            &json!({"object": scripted, "modifiers": [{"type": "mirror", "axis": "z"}]}),
        )
        .unwrap();
        doc.undo();
        doc.redo();
        doc
    }

    /// Recovery restores every object, stack, and owner of a busy document
    /// into an unsaved copy that edits and saves again; a failed
    /// serialization or a failed disk write keeps the copies made before,
    /// and another document's copy.
    #[test]
    fn recovery_restores_modifier_stacks_and_survives_failed_writes() {
        let dir = tempfile::tempdir().unwrap();
        let other = crashed_run(dir.path(), "other", 4);
        let mut session = busy_document();
        session.mark_unsaved();
        assert!(session.modifiers_edited(5));
        let mut recovery = Recovery::at(&session, Some(dir.path().into()));
        write_now(&mut recovery, &mut session);
        assert_eq!(recovery.owned.len(), 1);
        let good = recovery.owned[0].path.clone();

        // A stack the writer refuses: the copy made before stays.
        let stack = session.objects[0].modifiers.as_mut().unwrap();
        let one = stack.modifiers[0];
        stack
            .modifiers
            .resize(crate::state::modifiers::MAX_MODIFIERS + 1, one);
        recovery.due = Instant::now();
        recovery.tick(&mut session).unwrap();
        while !recovery.writer.as_ref().unwrap().is_finished() {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(recovery.tick(&mut session).unwrap_err().contains("256"));
        session.objects[0]
            .modifiers
            .as_mut()
            .unwrap()
            .modifiers
            .truncate(1);

        // A folder that refuses new files: the copy made before stays.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let colour = session.palette[200];
            session.palette[200] = [1, 2, 3, 255];
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o500)).unwrap();
            recovery.due = Instant::now();
            recovery.tick(&mut session).unwrap();
            while !recovery.writer.as_ref().unwrap().is_finished() {
                std::thread::sleep(Duration::from_millis(1));
            }
            let failed = recovery.tick(&mut session);
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
            assert!(failed.is_err());
            session.palette[200] = colour;
        }
        assert_eq!(recovery.owned.len(), 1);
        assert!(good.exists());

        let id = recovery.id;
        drop(recovery);
        let files = offered(dir.path(), MAX_DOCUMENTS, MAX_BYTES);
        assert_eq!(files.len(), 2);
        same_document(&other, files.iter().find(|c| c.id != id).unwrap());
        let mut restored = Session::new();
        let copy = files.iter().find(|c| c.id == id).unwrap();
        assert_eq!(copy.path, good);
        copy.restore(&mut restored).unwrap();
        let mut normal = Session::new();
        normal.import_bytes(&session.vox_bytes().unwrap()).unwrap();
        assert_eq!(
            normal.round_trip_differences(&restored),
            Vec::<String>::new()
        );
        assert!(
            restored.load_warnings.is_empty(),
            "{:?}",
            restored.load_warnings
        );
        // Each stack is with its own object: the same stacks, by voxels.
        for (i, object) in restored.objects.iter().enumerate() {
            let twin = session
                .objects
                .iter()
                .position(|o| o.name == object.name && o.cells.len() == object.cells.len())
                .unwrap_or_else(|| panic!("object {i} `{}` has no match", object.name));
            assert_eq!(
                object.modifiers.as_ref().map(|s| (&s.modifiers, s.enabled)),
                session.objects[twin]
                    .modifiers
                    .as_ref()
                    .map(|s| (&s.modifiers, s.enabled)),
                "object {i}"
            );
            assert_eq!(
                restored.modifiers_edited(i),
                session.modifiers_edited(twin),
                "{i}"
            );
        }
        assert!(restored.objects[3].hidden);
        // The copy edits and saves again.
        crate::remote::apply(
            &mut restored,
            "modifiers.set",
            &serde_json::json!({"object": 2, "modifiers": [{"type": "recolor", "from": 2, "to": 8}]}),
        )
        .unwrap();
        let mut once = Session::new();
        once.import_bytes(&restored.vox_bytes().unwrap()).unwrap();
        let mut twice = Session::new();
        twice.import_bytes(&once.vox_bytes().unwrap()).unwrap();
        assert_eq!(once.round_trip_differences(&twice), Vec::<String>::new());
        let recoloured = once
            .objects
            .iter()
            .find(|o| o.name == restored.objects[2].name)
            .unwrap();
        assert!(recoloured.cells.values().all(|slot| *slot == 8));
        assert!(once.load_warnings.is_empty());
    }

    /// The recovery writer and reader keep an object whose stack leaves no
    /// voxel: its stack, its one source voxel, and that voxel's place.
    #[test]
    fn recovery_keeps_a_stack_with_an_empty_result() {
        use crate::remote::apply;
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        let mut session = Session::new();
        session.replace_empty();
        let fill = crate::ops::by_tool("fill_box").unwrap().method;
        apply(
            &mut session,
            fill,
            &json!({"min": [0, 0, 0], "max": [1, 1, 1], "palette": 3}),
        )
        .unwrap();
        apply(
            &mut session,
            "object.add",
            &json!({"name": "KeepSource", "position": [6, -2, 1]}),
        )
        .unwrap();
        apply(
            &mut session,
            fill,
            &json!({"min": [4, 0, 0], "max": [4, 0, 0], "palette": 2, "space": "world"}),
        )
        .unwrap();
        let bevel = |enabled: bool| json!({"object": "KeepSource", "modifiers": [{"type": "bevel", "size": 1, "enabled": enabled}]});
        apply(&mut session, "modifiers.set", &bevel(true)).unwrap();
        assert!(session.objects[1].cells.is_empty());
        session.mark_unsaved();
        let mut recovery = Recovery::at(&session, Some(dir.path().into()));
        write_now(&mut recovery, &mut session);
        drop(recovery);

        let files = available(dir.path());
        assert_eq!(files.len(), 1);
        let mut restored = Session::new();
        files[0].restore(&mut restored).unwrap();
        assert!(restored.load_warnings.is_empty());
        let named: Vec<usize> = (0..restored.objects.len())
            .filter(|&i| restored.objects[i].name == "KeepSource")
            .collect();
        let [i] = named[..] else {
            panic!("KeepSource objects: {named:?}");
        };
        let object = &restored.objects[i];
        assert!(object.cells.is_empty());
        let stack = object.modifiers.as_ref().expect("the stack");
        assert!(stack == session.objects[1].modifiers.as_ref().unwrap());
        let t = object.translation;
        let source: Vec<_> = stack
            .source
            .iter()
            .map(|(c, s)| ((c.0 + t.0, c.1 + t.1, c.2 + t.2), *s))
            .collect();
        assert_eq!(source, vec![((4, 0, 0), 2)]);
        apply(&mut restored, "modifiers.set", &bevel(false)).unwrap();
        let object = &restored.objects[i];
        let t = object.translation;
        let cells: Vec<_> = object
            .cells
            .iter()
            .map(|(c, s)| ((c.0 + t.0, c.1 + t.1, c.2 + t.2), *s))
            .collect();
        assert_eq!(cells, vec![((4, 0, 0), 2)]);
    }

    #[test]
    fn save_or_switch_retires_completed_and_inflight_copies() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = Session::new();
        session.mark_unsaved();
        let mut recovery = Recovery::at(&session, Some(dir.path().into()));
        write_now(&mut recovery, &mut session);
        recovery.due = Instant::now();
        recovery.tick(&mut session).unwrap();
        session.new_document();
        recovery.tick(&mut session).unwrap();
        assert!(recovery.writer.is_none() && recovery.owned.is_empty());
        assert!(available(dir.path()).is_empty());
    }

    /// Copies of one saved document left by three earlier runs: the next
    /// launch offers the newest and deletes the others.
    #[test]
    fn a_launch_offers_only_the_newest_copy_of_a_document() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("frog.vox");
        for slot in 1..=3 {
            let mut session = Session::new();
            session.path = Some(source.clone());
            session.objects[0].name = format!("run {slot}");
            session.mark_unsaved();
            let mut recovery = Recovery::at(&session, Some(dir.path().into()));
            recovery.defer();
            write_now(&mut recovery, &mut session);
            assert_eq!(recovery.owned.len(), 1);
            // An abnormal exit: the copy stays, unlocked.
            drop(recovery);
        }
        // Each launch already kept only the newest copy before it, then
        // wrote its own.
        assert_eq!(copies(dir.path()), 2);
        let recovery = Recovery::at(&Session::new(), Some(dir.path().into()));
        assert_eq!(recovery.pending.len(), 1);
        assert_eq!(recovery.pending[0].label, "frog.vox");
        let mut restored = Session::new();
        recovery.pending[0].restore(&mut restored).unwrap();
        assert_eq!(restored.objects[0].name, "run 3");
        assert_eq!(restored.name_hint.as_deref(), Some("frog (recovered)"));
        drop(recovery);
        assert_eq!(copies(dir.path()), 1);
    }

    fn copies(root: &Path) -> usize {
        fs::read_dir(root)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("recovery-"))
            .count()
    }

    /// One run with an untitled document named `name`, ending abnormally
    /// after its copy is written. Copies it is offered wait.
    fn crashed_run(root: &Path, name: &str, slot: u8) -> Session {
        let mut session = Session::new();
        session.objects[0].name = name.into();
        session.objects[0].cells.insert((0, 0, 0), slot);
        session.mark_unsaved();
        let mut recovery = Recovery::at(&session, Some(root.into()));
        recovery.defer();
        write_now(&mut recovery, &mut session);
        assert_eq!(recovery.owned.len(), 1);
        session
    }

    fn same_document(expected: &Session, copy: &CopyFile) {
        let mut restored = Session::new();
        copy.restore(&mut restored).unwrap();
        let mut normal = Session::new();
        normal.import_bytes(&expected.vox_bytes().unwrap()).unwrap();
        assert_eq!(
            normal.round_trip_differences(&restored),
            Vec::<String>::new()
        );
    }

    /// Two untitled documents left unsaved in two runs: the next launches
    /// offer both, a deferred choice keeps both, and recovering one leaves
    /// the other for the launch after.
    #[test]
    fn two_unsaved_documents_survive_restarts() {
        let dir = tempfile::tempdir().unwrap();
        let first = crashed_run(dir.path(), "first", 3);
        let second = crashed_run(dir.path(), "second", 5);

        // Both are untitled and named alike in the file, yet two documents.
        let mut launch = Recovery::at(&Session::new(), Some(dir.path().into()));
        assert_eq!(launch.pending.len(), 2);
        assert!(launch.pending.iter().all(|c| c.label == "Untitled"));
        assert_ne!(launch.pending[0].id, launch.pending[1].id);
        assert!(launch.pending[0].time > launch.pending[1].time);
        same_document(&second, &launch.pending[0]);
        same_document(&first, &launch.pending[1]);
        // Decide next launch.
        launch.defer();
        drop(launch);

        let mut session = Session::new();
        let mut launch = Recovery::at(&session, Some(dir.path().into()));
        assert_eq!(launch.pending.len(), 2);
        launch.recover(1, &mut session).unwrap();
        assert!(session.status.contains("1 other copy waits"));
        assert_eq!(session.name_hint.as_deref(), Some("Untitled (recovered)"));
        same_document(&first, &launch.owned[0]);
        // The recovered document is edited; its new copy replaces its old.
        session.objects[0].cells.insert((1, 0, 0), 7);
        write_now(&mut launch, &mut session);
        assert_eq!(launch.owned.len(), 1);
        let edited = session;
        // A crash.
        drop(launch);

        let launch = Recovery::at(&Session::new(), Some(dir.path().into()));
        assert_eq!(launch.pending.len(), 2);
        assert_eq!(copies(dir.path()), 2);
        assert_eq!(launch.pending[0].label, "Untitled (recovered)");
        same_document(&edited, &launch.pending[0]);
        same_document(&second, &launch.pending[1]);
    }

    /// A damaged newest copy is deleted and the copy before it of the same
    /// document is offered, with the other document's.
    #[test]
    fn a_damaged_copy_leaves_the_last_valid_one_and_other_documents() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("saved.vox");
        let mut saved = Session::new();
        saved.path = Some(source.clone());
        saved.objects[0].cells.insert((2, 0, 0), 4);
        saved.mark_unsaved();
        let mut recovery = Recovery::at(&saved, Some(dir.path().into()));
        write_now(&mut recovery, &mut saved);
        let good = recovery.owned[0].path.clone();
        drop(recovery);
        let other = crashed_run(dir.path(), "other", 6);

        // A later copy of the saved document, cut short on disk, and one
        // that is not a VOX file at all.
        let bytes = fs::read(&good).unwrap();
        let id = fnv(source.to_string_lossy().as_bytes());
        let later = |n: u128| {
            dir.path()
                .join(format!("recovery-{n:020}-{id:016x}-saved.vox.vox"))
        };
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        fs::write(later(now + 1), &bytes[..bytes.len() - 3]).unwrap();
        fs::write(later(now + 2), b"not a copy").unwrap();
        assert_eq!(copies(dir.path()), 4);

        let launch = Recovery::at(&Session::new(), Some(dir.path().into()));
        assert_eq!(launch.pending.len(), 2);
        assert_eq!(copies(dir.path()), 2);
        let saved_copy = launch.pending.iter().find(|c| c.id == id).unwrap();
        assert_eq!(saved_copy.path, good);
        same_document(&saved, saved_copy);
        let other_copy = launch.pending.iter().find(|c| c.id != id).unwrap();
        same_document(&other, other_copy);
    }

    /// A launch offers at most so many documents and bytes, newest first,
    /// and deletes the copies of the others.
    #[test]
    fn a_launch_bounds_the_documents_and_disk_it_keeps() {
        let dir = tempfile::tempdir().unwrap();
        for slot in 1..=(MAX_DOCUMENTS as u8 + 2) {
            crashed_run(dir.path(), "doc", slot);
        }
        let launch = Recovery::at(&Session::new(), Some(dir.path().into()));
        assert_eq!(launch.pending.len(), MAX_DOCUMENTS);
        assert_eq!(copies(dir.path()), MAX_DOCUMENTS);
        let newest = launch.pending[0].path.clone();
        let size = launch.pending[0].len();
        drop(launch);
        // A budget of two and a half copies keeps two.
        let kept = offered(dir.path(), MAX_DOCUMENTS, size * 5 / 2);
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].path, newest);
        drop(kept);
        assert_eq!(copies(dir.path()), 2);
        // The newest copy is offered even past the budget.
        assert_eq!(offered(dir.path(), MAX_DOCUMENTS, 1).len(), 1);
    }

    /// A copy named before identities is still offered, as a document of
    /// its own.
    #[test]
    fn a_copy_from_an_earlier_version_is_still_offered() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = Session::new();
        session.objects[0].cells.insert((0, 1, 0), 9);
        let bytes = session.vox_bytes().unwrap();
        fs::write(
            dir.path()
                .join("recovery-01781600000000000000-Untitled.vox"),
            &bytes,
        )
        .unwrap();
        fs::write(
            dir.path()
                .join("recovery-01781600000000000001-Untitled.vox"),
            &bytes,
        )
        .unwrap();
        let launch = Recovery::at(&Session::new(), Some(dir.path().into()));
        assert_eq!(launch.pending.len(), 2);
        assert_eq!(launch.pending[0].label, "Untitled");
        same_document(&session, &launch.pending[0]);
    }

    /// The recovery list in every language, on a phone and a desktop: no
    /// text cut off.
    #[test]
    fn every_language_fits_the_recovery_list() {
        let mut session = Session::new();
        session.objects[0].cells.insert((0, 1, 0), 9);
        let bytes = session.vox_bytes().unwrap();
        crate::panels::in_every_language(|problems| {
            let dir = tempfile::tempdir().unwrap();
            for (stamp, label) in [
                ("01781600000000000000", "Untitled"),
                ("01781600000000000001", "A long model name of a castle"),
            ] {
                fs::write(
                    dir.path().join(format!("recovery-{stamp}-{label}.vox")),
                    &bytes,
                )
                .unwrap();
            }
            for (w, h) in [(320.0, 640.0), (1024.0, 700.0)] {
                let mut recovery = Recovery::at(&Session::new(), Some(dir.path().into()));
                assert!(recovery.asking());
                let mut doc = Session::new();
                let ctx = egui::Context::default();
                crate::apply_theme(&ctx);
                let mut output = None;
                for _ in 0..3 {
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(w, h),
                        )),
                        ..Default::default()
                    };
                    let mut out = ctx.run_ui(input, |ui| {
                        recovery.update(ui, &mut doc);
                    });
                    out.textures_delta.clear();
                    output = Some(out);
                }
                for cut in crate::panels::cut_texts(&output.unwrap(), w) {
                    problems.push(format!("at {w}: {cut}"));
                }
            }
        });
    }

    #[test]
    fn an_old_copy_shows_its_age_in_hours_or_days() {
        let at = |secs| age_label("t".into(), Duration::from_secs(secs));
        assert_eq!(at(0), "t · 0 min ago");
        assert_eq!(at(59 * 60 + 59), "t · 59 min ago");
        assert_eq!(at(60 * 60), "t · 1 h ago");
        assert_eq!(at(1008 * 60), "t · 16 h ago");
        assert_eq!(at(48 * 3600 - 1), "t · 47 h ago");
        assert_eq!(at(48 * 3600), "t · 2 d ago");
        assert_eq!(at(10 * 86400 + 5), "t · 10 d ago");
    }

    #[test]
    fn copy_names_and_times_read_back() {
        assert_eq!(
            parse_name("recovery-00000000000000000042-00000000000000ff-a-b.vox"),
            Some((42, 255, "a-b".into()))
        );
        assert_eq!(
            parse_name("recovery-00000000000000000042-a-b.vox").map(|(t, _, l)| (t, l)),
            Some((42, "a-b".into()))
        );
        assert_eq!(parse_name("recovery-x-y.vox"), None);
        assert_eq!(parse_name(".tmpAbc"), None);
        let copy =
            |time: u32, id: u32| PathBuf::from(format!("/r/recovery-{time:020}-{id:016x}-a.vox"));
        assert!(replaces(&copy(10, 1), &copy(9, 1)));
        assert!(!replaces(&copy(9, 1), &copy(10, 1)));
        assert!(!replaces(&copy(9, 1), &copy(9, 1)));
        assert!(!replaces(&copy(10, 1), &copy(9, 2)), "another document");
        assert!(!replaces(Path::new("/r/a.vox"), &copy(9, 1)));
        let day = Duration::from_secs(24 * 60 * 60);
        assert!(older(&copy(9, 1), day));
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
        let fresh = format!("recovery-{:020}-a.vox", now.unwrap().as_nanos());
        assert!(!older(Path::new(&fresh), day));
        assert!(!older(Path::new("a.vox"), day));
        let untitled = Session::new();
        assert_ne!(identity(&untitled), identity(&untitled));
        let mut saved = Session::new();
        saved.path = Some("/models/frog.vox".into());
        assert_eq!(identity(&saved), identity(&saved));
        // 2026-12-16 00:00 UTC; the local time differs by the zone only.
        let day = 1_797_379_200u128 * 1_000_000_000;
        let text = clock(day);
        assert!(text.len() >= 16, "{text}");
        assert!(text.starts_with("2026-12-1"), "{text}");
    }

    /// A copy waits for a quiet second after the last press, but not past one
    /// more interval.
    #[test]
    fn a_copy_waits_for_the_user_to_pause() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = Session::new();
        session.objects[0].cells = (0..4096).map(|i| ((i % 64, i / 64, 0), 1)).collect();
        session.mark_unsaved();
        let mut recovery = Recovery::at(&session, Some(dir.path().into()));
        let now = Instant::now();
        recovery.due = now;
        recovery.touched = Some(now);
        recovery.tick(&mut session).unwrap();
        assert!(
            recovery.writer.is_none(),
            "started while the user was pressing"
        );
        recovery.due = now - INTERVAL - QUIET;
        recovery.tick(&mut session).unwrap();
        assert!(recovery.writer.is_some(), "not started one interval late");
        while !recovery.writer.as_ref().unwrap().is_finished() {
            std::thread::sleep(Duration::from_millis(1));
        }
        session.objects[0].cells.insert((0, 0, 0), 2);
        recovery.tick(&mut session).unwrap();
        assert_eq!(recovery.owned.len(), 1);
        recovery.touched = Some(Instant::now() - QUIET - Duration::from_millis(10));
        recovery.due = Instant::now();
        recovery.tick(&mut session).unwrap();
        assert!(
            recovery.writer.is_some(),
            "not started after a quiet second"
        );
    }
}

#[cfg(test)]
#[path = "../../tests/vox_round_trip.rs"]
mod vox_round_trip;
