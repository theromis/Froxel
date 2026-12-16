//! Each published snapshot stays locked while its editor owns it. An abnormal
//! exit releases the lock without deleting the snapshot.
use super::{vox, Session};
use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};
use tempfile::NamedTempFile;

const INTERVAL: Duration = Duration::from_secs(45);
/// A copy starts once the user has not pressed or typed for this long, or
/// at the latest one more interval after it was due: an edit while the
/// writer still shares a map copies the whole map (135 ms for 2M cells on a
/// moto g6).
const QUIET: Duration = Duration::from_secs(1);
/// Copies an editor keeps: only its newest (the user, 2026-12-15).
const KEEP: usize = 1;

struct CopyFile {
    path: PathBuf,
    file: File,
}

impl CopyFile {
    fn discard(self) {
        drop(self.file);
        if let Err(e) = fs::remove_file(&self.path) {
            eprintln!("Could not remove recovery copy: {e}");
        }
    }

    fn restore(&self, session: &mut Session) -> Result<(), String> {
        let mut bytes = Vec::new();
        let mut reader = &self.file;
        reader.rewind().map_err(|e| e.to_string())?;
        reader.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        session.import_bytes(&bytes)?;
        session.path = None;
        session.name_hint = Some("Recovered".into());
        session.mark_unsaved();
        session.frame_camera();
        session.status = "Recovered a copy. Save it under a new name.".into();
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

fn available(root: &Path) -> Vec<CopyFile> {
    let mut files = Vec::new();
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("recovery-")
            || !name.ends_with(".vox")
            || !entry.file_type().is_ok_and(|t| t.is_file())
        {
            continue;
        }
        if let Ok(file) = File::options().read(true).write(true).open(&path) {
            if lock(&file).is_ok() {
                files.push(CopyFile { path, file });
            }
        }
    }
    files.sort_by(|a, b| b.path.cmp(&a.path));
    files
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

fn publish(temp: NamedTempFile, name: &str) -> io::Result<CopyFile> {
    let time = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let label: String = name
        .chars()
        .take(48)
        .map(|c| {
            if c.is_alphanumeric() || " -_.".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let path = temp
        .path()
        .with_file_name(format!("recovery-{time:020}-{label}.vox"));
    let file = temp.persist_noclobber(&path)?;
    Ok(CopyFile { path, file })
}

pub(crate) struct Recovery {
    root: Option<PathBuf>,
    pending: Vec<CopyFile>,
    owned: Vec<CopyFile>,
    epoch: u64,
    due: Instant,
    /// The last press or key, for [`QUIET`].
    touched: Option<Instant>,
    writer: Option<JoinHandle<Result<Option<NamedTempFile>, String>>>,
    error: Option<String>,
    confirm_delete: Option<usize>,
}

impl Recovery {
    pub fn new(session: &Session) -> Self {
        let root = crate::paths::support_dir().map(|dir| dir.join("recovery"));
        Self::at(session, root)
    }

    fn at(session: &Session, root: Option<PathBuf>) -> Self {
        let mut pending = root.as_deref().map(available).unwrap_or_default();
        // Only the newest copy left by an earlier run is offered; copies a
        // running editor holds are locked and not listed here.
        for older in pending.split_off(pending.len().min(1)) {
            older.discard();
        }
        Self {
            root,
            pending,
            owned: Vec::new(),
            epoch: session.saved_epoch,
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
            std::thread::Builder::new()
                .name("recovery".into())
                .spawn(move || {
                    // Copy the maps and let go of the shared ones before
                    // writing: an edit meanwhile then writes in place. The
                    // copy takes about a tenth of the write.
                    for object in &mut snap.objects {
                        object.cells = (*object.cells).clone().into();
                    }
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
            let copy = publish(temp, &session.document_name()).map_err(|e| e.to_string())?;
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
                session.status = format!("Recovery copy failed: {e}");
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
            ui.heading(tr!("Recover unsaved work"));
            ui.label(tr!(
                "Open a copy as a new document. The original file stays unchanged."
            ));
            if let Some(e) = &self.error {
                ui.label(e);
            }
            if ui.button(tr!("Decide next launch")).clicked() {
                self.pending.clear();
                return;
            }
            egui::ScrollArea::vertical().show(ui, |ui| {
                for (i, copy) in self.pending.iter().enumerate() {
                    let age = copy
                        .file
                        .metadata()
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.elapsed().ok())
                        .unwrap_or_default();
                    let name = copy.path.file_stem().unwrap().to_string_lossy();
                    ui.separator();
                    ui.label(trf!(
                        "{0} · {1} min ago",
                        name.splitn(3, '-').nth(2).unwrap_or(&name),
                        age.as_secs() / 60
                    ));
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
                self.pending.remove(i).discard();
            } else if session.has_unsaved_changes() {
                self.error =
                    Some(tr!("Save the current document before recovering another copy.").into());
            } else {
                match self.pending[i].restore(session) {
                    Ok(()) => {
                        self.epoch = session.saved_epoch;
                        self.owned.push(self.pending.remove(i));
                        self.pending.clear();
                    }
                    Err(e) => self.error = Some(e),
                }
            }
        }
        ctx.request_repaint_after(Duration::from_secs(1));
        true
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
    /// serialization or a failed disk write keeps the copies made before.
    #[test]
    fn recovery_restores_modifier_stacks_and_survives_failed_writes() {
        let dir = tempfile::tempdir().unwrap();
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

    /// Copies left by three earlier runs: the next launch offers the newest
    /// and deletes the others.
    #[test]
    fn a_launch_offers_only_the_newest_copy_and_deletes_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        for slot in 1..=3 {
            let mut session = Session::new();
            session.objects[0].name = format!("run {slot}");
            session.mark_unsaved();
            let mut recovery = Recovery::at(&session, Some(dir.path().into()));
            write_now(&mut recovery, &mut session);
            assert_eq!(recovery.owned.len(), 1);
            // An abnormal exit: the copy stays, unlocked.
            drop(recovery);
        }
        // Each launch already kept only the newest copy before it, then
        // wrote its own.
        assert_eq!(available(dir.path()).len(), 2);
        let recovery = Recovery::at(&Session::new(), Some(dir.path().into()));
        assert_eq!(recovery.pending.len(), 1);
        let mut restored = Session::new();
        recovery.pending[0].restore(&mut restored).unwrap();
        assert_eq!(restored.objects[0].name, "run 3");
        drop(recovery);
        let left = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("recovery-"))
            .count();
        assert_eq!(left, 1);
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
