//! The folder a phone's files are in: the Scene sheet lists its files, and
//! Save As writes into it. A phone gives Rust no file dialog, so this shows
//! the folders the system lets the app use by path (`paths::places`). A
//! browser has one folder and no list.

use super::{files::plain_name, touch, Path, PathBuf, GAP, TOUCH};
use crate::icons::{self, glyph};
use crate::paths::Place;

#[derive(Default)]
pub(super) struct Folders {
    /// Where browsing begins; it never leaves them.
    places: Vec<Place>,
    /// The open folder, or None at the list of the places.
    open: Option<PathBuf>,
    /// The folders in the open one, read when it opens.
    inside: Vec<PathBuf>,
    /// The name of a new folder while it is typed, and why it was refused.
    new: Option<(String, String)>,
}

impl Folders {
    /// Begin in the folder of the last save. Not in `default`: on Android the
    /// places wait for an older version's files to move.
    pub(super) fn start(&mut self) {
        if self.places.is_empty() {
            self.start_in(crate::paths::places(), super::documents());
            if let Some(last) = remembered().and_then(|label| self.find(&label)) {
                self.go(Some(last));
            }
        }
    }

    pub(super) fn start_in(&mut self, places: Vec<Place>, open: PathBuf) {
        self.places = places;
        self.go(Some(open));
    }

    pub(super) fn open(&self) -> Option<&Path> {
        self.open.as_deref()
    }

    /// A name is being typed for a new folder.
    pub(super) fn naming(&self) -> bool {
        self.new.is_some()
    }

    #[cfg(test)]
    pub(super) fn name_new(&mut self) {
        self.new = Some(Default::default());
    }

    pub(super) fn go(&mut self, folder: Option<PathBuf>) {
        self.open = folder;
        self.new = None;
        self.refresh();
    }

    pub(super) fn refresh(&mut self) {
        self.inside = match &self.open {
            None => self.places.iter().map(|place| place.dir.clone()).collect(),
            Some(dir) => {
                let mut inside: Vec<PathBuf> = crate::fs::read_dir(dir)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|path| !name(path).starts_with('.'))
                    .filter(|path| crate::fs::is_dir(path) && !crate::fs::is_symlink(path))
                    .collect();
                inside.sort_by_key(|path| name(path).to_lowercase());
                inside
            }
        };
    }

    /// Open the folder of `file`, if browsing can reach it.
    pub(super) fn go_to(&mut self, file: &Path) {
        if let Some(dir) = file.parent() {
            if crate::paths::label_in(&self.places, dir).is_some() {
                self.go(Some(dir.to_path_buf()));
            }
        }
    }

    /// Where Back leads: None when there is nothing above.
    fn above(&self) -> Option<Option<PathBuf>> {
        let open = self.open.as_deref()?;
        if self.places.iter().any(|place| place.dir == open) {
            return (self.places.len() > 1).then_some(None);
        }
        Some(open.parent().map(Path::to_path_buf))
    }

    pub(super) fn label(&self) -> Option<String> {
        crate::paths::label_in(&self.places, self.open.as_deref()?)
    }

    /// The folder `label` names, if it is still there.
    fn find(&self, label: &str) -> Option<PathBuf> {
        self.places.iter().find_map(|place| {
            let rest = Path::new(label).strip_prefix(&place.label).ok()?;
            let plain = |part| matches!(part, std::path::Component::Normal(_));
            let dir = place.dir.join(rest);
            (rest.components().all(plain) && crate::fs::is_dir(&dir)).then_some(dir)
        })
    }

    /// Begin here the next time the app starts. The label is kept, not the
    /// path: iOS moves the app's folder when the app is updated.
    pub(super) fn remember(&self) {
        if let (Some(file), Some(label)) = (last_folder_file(), self.label()) {
            let _ = crate::state::create_parent(&file);
            let _ = crate::state::storage::replace(&file, label.as_bytes());
        }
    }

    fn create(&mut self, typed: &str) -> Result<(), String> {
        let refused = || tr!("Choose a file name without a path.").to_owned();
        let name = plain_name(typed)
            .filter(|name| !name.starts_with('.'))
            .ok_or_else(refused)?;
        let dir = self.open.as_deref().ok_or_else(refused)?.join(name);
        // One that is there already is opened.
        if !crate::fs::is_dir(&dir) {
            crate::fs::create_dir_all(&dir)
                .map_err(|e| tr_fmt!("Could not create {0}: {1}", name, e))?;
        }
        self.go(Some(dir));
        Ok(())
    }

    /// The open folder with the way up, and the folders in it. `create` adds
    /// the button for a new one.
    pub(super) fn show(&mut self, ui: &mut egui::Ui, create: bool) {
        if self.places.is_empty() {
            return;
        }
        let above = self.above();
        let create = create && self.open.is_some();
        let mut go = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            if let Some(above) = above {
                if icons::sized(ui, glyph::BACK, tr!("Up one folder"), false, TOUCH).clicked() {
                    go = Some(above);
                }
            }
            let button = if create { TOUCH + GAP } else { 0.0 };
            let size = egui::vec2(ui.available_width() - button, TOUCH);
            let layout = egui::Layout::left_to_right(egui::Align::Center);
            ui.allocate_ui_with_layout(size, layout, |ui| {
                ui.set_min_size(size);
                let label = self.label();
                let label = label.as_deref().unwrap_or(tr!("Choose a folder"));
                ui.add(egui::Label::new(label).wrap());
            });
            if create
                && icons::sized(ui, glyph::ADD, tr!("New folder"), self.naming(), TOUCH).clicked()
            {
                self.new = match self.new {
                    Some(_) => None,
                    None => Some(Default::default()),
                };
            }
        });
        if create {
            self.show_new(ui);
        }
        for dir in &self.inside {
            let label = match self.open {
                Some(_) => name(dir),
                None => crate::paths::label_in(&self.places, dir).unwrap_or_default(),
            };
            let button = egui::Button::new(format!("{label}/")).truncate();
            if ui
                .add_sized([ui.available_width(), TOUCH], button)
                .clicked()
            {
                go = Some(Some(dir.clone()));
            }
        }
        if let Some(folder) = go {
            self.go(folder);
        }
    }

    fn show_new(&mut self, ui: &mut egui::Ui) {
        let Some((typed, error)) = &mut self.new else {
            return;
        };
        let hint = tr!("New folder");
        let field = ui.add(egui::TextEdit::singleline(typed).hint_text(hint));
        if !error.is_empty() {
            ui.label(crate::i18n::tr_status(error));
        }
        let ready = plain_name(typed).is_some();
        let entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        let pressed = ui
            .add_enabled(ready, touch(tr!("Create folder"), false))
            .clicked();
        if pressed || ready && entered {
            let typed = typed.clone();
            if let Err(error) = self.create(&typed) {
                self.new = Some((typed, error));
            }
        }
    }
}

fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

fn last_folder_file() -> Option<PathBuf> {
    crate::paths::support_file("FROXEL_SAVE_FOLDER", "save-folder.txt")
}

fn remembered() -> Option<String> {
    crate::fs::read_to_string(last_folder_file()?).ok()
}

#[cfg(test)]
#[path = "../../tests/folders.rs"]
mod tests;
