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
const KEEP: usize = 3;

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
            if file.try_lock().is_ok() {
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
    file.as_file().try_lock()?;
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
    writer: Option<JoinHandle<Result<Option<NamedTempFile>, String>>>,
    error: Option<String>,
    confirm_delete: Option<usize>,
}

impl Recovery {
    pub fn new(session: &Session) -> Self {
        let root = vox::recent_store_path()
            .and_then(|p| p.parent().map(|d| d.join("recovery")))
            .or_else(|| {
                std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Froxel/recovery"))
            });
        Self::at(session, root)
    }

    fn at(session: &Session, root: Option<PathBuf>) -> Self {
        let pending = root.as_deref().map(available).unwrap_or_default();
        Self {
            root,
            pending,
            owned: Vec::new(),
            epoch: session.saved_epoch,
            due: Instant::now() + INTERVAL,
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
        if let Some(worker) = self.writer.take() {
            if !worker.is_finished() {
                self.writer = Some(worker);
                return Ok(());
            }
            let Some(temp) = worker
                .join()
                .map_err(|_| "Background writer stopped".to_owned())??
            else {
                return Ok(());
            };
            if session.has_unsaved_changes() {
                let copy = publish(temp, &session.document_name()).map_err(|e| e.to_string())?;
                self.owned.push(copy);
                if self.owned.len() > KEEP {
                    self.owned.remove(0).discard();
                }
            }
        }
        if Instant::now() < self.due {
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
        let snap = session.snapshot();
        let markers = session.encode_markers();
        self.writer = Some(
            std::thread::Builder::new()
                .name("recovery".into())
                .spawn(move || {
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

    pub fn update(&mut self, ui: &mut egui::Ui, session: &mut Session) -> bool {
        let ctx = ui.ctx().clone();
        if self.pending.is_empty() {
            if let Err(e) = self.tick(session) {
                session.status = format!("Recovery copy failed: {e}");
                eprintln!("{}", session.status);
            }
            ctx.request_repaint_after(if self.writer.is_some() {
                Duration::from_millis(250)
            } else {
                self.due.saturating_duration_since(Instant::now())
            });
            return false;
        }
        let mut selected = 0;
        let mut deleting = false;
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("Recover unsaved work");
            ui.label("Open a copy as a new document. The original file stays unchanged.");
            if let Some(e) = &self.error {
                ui.label(e);
            }
            if ui.button("Decide next launch").clicked() {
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
                    ui.label(format!(
                        "{} · {} min ago",
                        name.splitn(3, '-').nth(2).unwrap_or(&name),
                        age.as_secs() / 60
                    ));
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Recover").clicked() {
                            selected = i + 1;
                        }
                        if self.confirm_delete == Some(i) {
                            if ui.button("Confirm delete").clicked() {
                                deleting = true;
                                selected = i + 1;
                            }
                            if ui.button("Cancel").clicked() {
                                self.confirm_delete = None;
                            }
                        } else if ui.button("Delete copy").clicked() {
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
                    Some("Save the current document before recovering another copy.".into());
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
}
