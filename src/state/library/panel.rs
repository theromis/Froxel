use super::*;
use egui::{vec2, Color32, RichText, TextureHandle, Ui};
use std::collections::HashMap;
use std::thread::JoinHandle;
use std::time::Duration;

const INSERT_TIP: &str = "Add visible cells beside this scene as static objects. Rig, scripts and strands stay in the library.";
const OPEN_TIP: &str = "Open the full model, including its rig, as an unsaved copy";
const PICK_TIP: &str =
    "Choose a folder of VOX files or a generated library containing library.json";
const SIDE: usize = 256;

pub(super) struct Thumbnail {
    pub(super) image: egui::ColorImage,
    pub(super) voxels: usize,
    objects: usize,
}

fn thumbnail(source: Source, yaw: f32) -> Result<Thumbnail, String> {
    let mut doc = Session::new();
    doc.import_bytes(&source.bytes()?)?;
    render_thumbnail(&doc, yaw)
}

pub(super) fn render_thumbnail(doc: &Session, yaw: f32) -> Result<Thumbnail, String> {
    let preview = crate::preview::Preview {
        width: SIDE as u32,
        height: SIDE as u32,
        yaw,
        pitch: 22.,
        margin: 0.09,
        orthographic: true,
        background: [0; 4],
        ..Default::default()
    };
    let frame = crate::preview::render(doc, &preview)?;
    Ok(Thumbnail {
        image: egui::ColorImage::from_rgba_unmultiplied([SIDE, SIDE], &frame.rgba),
        voxels: doc.objects.iter().map(|obj| obj.cells.len()).sum(),
        objects: doc.objects.len(),
    })
}

// Cells share immutable storage until edited, so checking a snapshot does
// not block painting or change the active object, undo history or script.
fn check_parts(objects: Vec<(String, crate::state::Cells)>) -> Vec<String> {
    use crate::tools::{components, ComponentOp, ComponentSpec};
    let spec = ComponentSpec {
        op: ComponentOp::List,
        connectivity: 26,
        seed: None,
        anchor: None,
        reach: 0.,
        radius: None,
    };
    let mut notes = Vec::new();
    if objects.is_empty() {
        notes.push("No visible objects.".into());
    }
    for (name, cells) in objects {
        if cells.is_empty() {
            notes.push(format!("{name} is empty."));
            continue;
        }
        match components(&cells, &spec) {
            Ok(parts) if parts.components.len() > 1 => notes.push(format!(
                "{name}: {} disconnected parts, voxels outside the largest: {}.",
                parts.components.len(),
                cells.len() - parts.components[0].cells
            )),
            Ok(_) => {}
            Err(error) => notes.push(format!("{name} could not be checked: {error}")),
        }
    }
    if notes.is_empty() {
        notes.push("Each visible object is nonempty and connected.".into());
    }
    notes
}

struct Job {
    index: usize,
    generation: u64,
    worker: JoinHandle<Result<Thumbnail, String>>,
}

#[derive(Default)]
pub(crate) struct Library {
    assets: Vec<Asset>,
    folder: Option<PathBuf>,
    search: String,
    filter: Filter,
    favorites: std::collections::BTreeSet<String>,
    save_name: Option<String>,
    message: String,
    angles: HashMap<usize, u8>,
    images: HashMap<usize, Result<(TextureHandle, String), String>>,
    job: Option<Job>,
    check: Option<JoinHandle<Vec<String>>>,
    report: Vec<String>,
    generation: u64,
    variation: Option<super::variation::Variation>,
}

#[derive(Clone, Copy)]
enum Action {
    Open(usize),
    Insert(usize),
    Turn(usize),
    Customize(usize),
    Favorite(usize),
}

impl Library {
    fn close(&mut self, session: &mut Session) {
        session.library_open = false;
        self.variation = None;
        self.report.clear();
        self.check = None;
    }

    fn refresh(&mut self) {
        self.generation += 1;
        self.variation = None;
        self.images.clear();
        self.angles.clear();
        self.assets.clear();
        self.message.clear();
        if let Some(root) = home() {
            if root.is_dir() {
                match files(&root, "My models", true) {
                    Ok(assets) => self.assets.extend(assets),
                    Err(e) => self.message = e,
                }
            }
        }
        if let Some(folder) = &self.folder {
            match catalog(folder) {
                Ok(list) if list.is_empty() => {
                    self.message = "No VOX models in the selected folder.".into()
                }
                Ok(list) => self.assets.extend(list),
                Err(e) => self.message = e,
            }
        }
        self.assets.extend(starters());
    }

    fn set_folder(&mut self, folder: Option<PathBuf>) {
        self.folder = folder;
        self.filter = Filter::default();
        self.search.clear();
        self.refresh();
        if let Some(root) = home() {
            let write = || -> Result<(), String> {
                fs::create_dir_all(&root).map_err(|e| e.to_string())?;
                let bytes = serde_json::to_vec(&self.folder).map_err(|e| e.to_string())?;
                storage::replace(&root.join("folder.json"), &bytes).map_err(|e| e.to_string())
            };
            if let Err(e) = write() {
                self.message = format!("Could not remember folder: {e}");
            }
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(job) = self.job.take() else {
            return;
        };
        if !job.worker.is_finished() {
            self.job = Some(job);
            ctx.request_repaint_after(Duration::from_millis(50));
            return;
        }
        if job.generation != self.generation {
            return;
        }
        let result = job
            .worker
            .join()
            .unwrap_or_else(|_| Err("Preview failed".into()))
            .map(|thumb| {
                (
                    ctx.load_texture(
                        format!("library-{}", job.index),
                        thumb.image,
                        egui::TextureOptions::LINEAR,
                    ),
                    format!("{} voxels · {} objects", thumb.voxels, thumb.objects),
                )
            });
        self.images.insert(job.index, result);
    }

    fn card(&mut self, ui: &mut Ui, i: usize, width: f32) -> Option<Action> {
        let asset = &self.assets[i];
        let mut action = None;
        if self.job.is_none() && !self.images.contains_key(&i) {
            let source = asset.source.clone();
            let yaw = -60. + 90. * f32::from(*self.angles.get(&i).unwrap_or(&0));
            match std::thread::Builder::new()
                .name("model-preview".into())
                .spawn(move || thumbnail(source, yaw))
            {
                Ok(worker) => {
                    self.job = Some(Job {
                        index: i,
                        generation: self.generation,
                        worker,
                    })
                }
                Err(e) => {
                    self.images.insert(i, Err(e.to_string()));
                }
            }
            ui.ctx().request_repaint();
        }
        egui::Frame::new()
            .fill(Color32::from_rgb(36, 43, 55))
            .corner_radius(9)
            .inner_margin(10)
            .show(ui, |ui| {
                ui.set_width(width - 20.);
                let (rect, response) =
                    ui.allocate_exact_size(vec2(width - 20., 142.), egui::Sense::click());
                ui.painter()
                    .rect_filled(rect, 6, Color32::from_rgb(24, 30, 40));
                let mut summary = "Loading…";
                match self.images.get(&i) {
                    Some(Ok((handle, stats))) => {
                        ui.painter().image(
                            handle.id(),
                            egui::Rect::from_center_size(rect.center(), vec2(142., 142.)),
                            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                            Color32::WHITE,
                        );
                        summary = stats;
                        if response.on_hover_text("Turn 90°").clicked() {
                            action = Some(Action::Turn(i));
                        }
                    }
                    Some(Err(e)) => {
                        summary = e;
                    }
                    None => {
                        ui.painter().text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            "…",
                            egui::FontId::proportional(24.),
                            Color32::GRAY,
                        );
                    }
                }
                ui.horizontal(|ui| {
                    let favorite = self.favorites.contains(&asset.key());
                    if ui
                        .selectable_label(favorite, if favorite { "★" } else { "☆" })
                        .on_hover_text(if favorite {
                            "Remove from favorites"
                        } else {
                            "Add to favorites"
                        })
                        .clicked()
                    {
                        action = Some(Action::Favorite(i));
                    }
                    ui.add(
                        egui::Label::new(RichText::new(&asset.name).strong().size(17.)).truncate(),
                    )
                    .on_hover_text(&asset.name);
                });
                ui.add(egui::Label::new(summary).truncate())
                    .on_hover_text(summary);
                let mut details = asset.category.clone();
                if let Some(n) = asset.triangles {
                    details.push_str(&format!(" · {n} triangles"));
                }
                ui.add(egui::Label::new(RichText::new(details).small()).truncate());
                if asset.parametric {
                    if ui
                        .link("Customize parameters")
                        .on_hover_text("Preview variations before opening or inserting")
                        .clicked()
                    {
                        action = Some(Action::Customize(i));
                    }
                } else if asset.findings.is_empty() {
                    ui.small("Select the preview to rotate");
                } else if ui
                    .link(format!("Review {} notes", asset.findings.len()))
                    .clicked()
                {
                    self.message = asset.findings.join(" · ");
                }
                ui.horizontal(|ui| {
                    if ui.button("Open copy").on_hover_text(OPEN_TIP).clicked() {
                        action = Some(Action::Open(i));
                    }
                    if ui
                        .button("Insert voxels")
                        .on_hover_text(INSERT_TIP)
                        .clicked()
                    {
                        action = Some(Action::Insert(i));
                    }
                });
            });
        action
    }

    fn act(
        &mut self,
        action: Action,
        session: &mut Session,
        mobile: &mut crate::mobile::MobileUi,
    ) -> Result<(), String> {
        match action {
            Action::Turn(i) => {
                let angle = self.angles.entry(i).or_default();
                *angle = (*angle + 1) % 4;
                self.images.remove(&i);
                return Ok(());
            }
            Action::Customize(i) => {
                use super::variation::{Template, Variation};
                let asset = &self.assets[i];
                let template = match &asset.source {
                    Source::Script(_, text) => Template::Script((*text).into()),
                    Source::File(_) if asset.parametric => {
                        Template::File(std::sync::Arc::new(asset.source.bytes()?))
                    }
                    _ => return Err("This model has no parameters.".into()),
                };
                self.variation = Some(Variation::new(&asset.name, template));
                return Ok(());
            }
            Action::Favorite(i) => {
                let key = self.assets[i].key();
                if !self.favorites.remove(&key) {
                    self.favorites.insert(key);
                }
                if let Some(root) = home() {
                    save_favorites(&root, &self.favorites)
                        .map_err(|e| format!("Could not save favorites: {e}"))?;
                }
                return Ok(());
            }
            Action::Open(i) => {
                let asset = &self.assets[i];
                let (name, bytes) = (asset.name.clone(), asset.source.bytes()?);
                return self.deliver(session, mobile, name, bytes, true);
            }
            Action::Insert(i) => {
                let asset = &self.assets[i];
                let (name, bytes) = (asset.name.clone(), asset.source.bytes()?);
                return self.deliver(session, mobile, name, bytes, false);
            }
        }
    }

    /// Open `bytes` as an unsaved copy, or insert their visible cells, and
    /// close the library. Nothing changes when the user keeps the document.
    fn deliver(
        &mut self,
        session: &mut Session,
        mobile: &mut crate::mobile::MobileUi,
        name: String,
        bytes: Vec<u8>,
        open: bool,
    ) -> Result<(), String> {
        if !open {
            session.insert_voxels(&name, &bytes)?;
        } else if crate::mobile::active() {
            mobile.open_library_copy(session, name, bytes);
        } else if session.confirm_close() {
            session.open_library_copy(&name, &bytes)?;
        } else {
            return Ok(());
        }
        self.close(session);
        Ok(())
    }

    /// The variation editor in place of the model grid.
    fn customize(
        &mut self,
        ui: &mut Ui,
        session: &mut Session,
        mobile: &mut crate::mobile::MobileUi,
    ) {
        use super::variation::Choice;
        let Some(variation) = &mut self.variation else {
            return;
        };
        let result = match variation.ui(ui) {
            None => return,
            Some(Choice::Cancel) => {
                self.variation = None;
                return;
            }
            Some(Choice::Open(name, bytes)) => self.deliver(session, mobile, name, bytes, true),
            Some(Choice::Insert(name, bytes)) => self.deliver(session, mobile, name, bytes, false),
            Some(Choice::Save(name, bytes)) => home()
                .ok_or_else(|| "No library folder available".to_string())
                .and_then(|root| save_bytes(&root, &name, &bytes))
                .map(|()| {
                    self.search.clear();
                    self.filter = Filter::default();
                    self.refresh();
                    self.message = format!("Added {} to My models.", name.trim());
                }),
        };
        if let Err(e) = result {
            if let Some(variation) = &mut self.variation {
                variation.error = e;
            }
        }
        ui.ctx().request_repaint();
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut Ui,
        session: &mut Session,
        mobile: &mut crate::mobile::MobileUi,
    ) {
        let ctx = ui.ctx().clone();
        if self.assets.is_empty() {
            self.folder = home()
                .and_then(|p| fs::read(p.join("folder.json")).ok())
                .and_then(|bytes| serde_json::from_slice(&bytes).ok());
            self.favorites = home().map(|p| load_favorites(&p)).unwrap_or_default();
            self.refresh();
        }
        self.poll(&ctx);
        if let Some(worker) = self.check.take() {
            if worker.is_finished() {
                self.report = worker
                    .join()
                    .unwrap_or_else(|_| vec!["Model check failed.".into()]);
            } else {
                self.check = Some(worker);
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }
        if let Some(variation) = &mut self.variation {
            variation.poll(&ctx, ctx.input(|i| i.time));
        }
        if self.variation.is_some() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.variation = None;
        } else if ctx.input(|i| i.key_pressed(egui::Key::Escape))
            || (!crate::menu::native()
                && ctx.input_mut(|i| i.consume_shortcut(&crate::menu::Action::Library.shortcut())))
        {
            self.close(session);
            return;
        }
        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Back to editor").clicked() {
                    self.close(session);
                    return;
                }
                ui.heading("Model library");
                if self.check.is_some() {
                    ui.label("Checking…");
                } else if ui
                    .button("Check current")
                    .on_hover_text("Check visible objects for empty or disconnected geometry")
                    .clicked()
                {
                    let objects = session
                        .objects
                        .iter()
                        .filter(|o| !o.hidden)
                        .map(|o| (o.name.clone(), o.cells.clone()))
                        .collect();
                    self.report.clear();
                    match std::thread::Builder::new()
                        .name("model-check".into())
                        .spawn(move || check_parts(objects))
                    {
                        Ok(worker) => self.check = Some(worker),
                        Err(error) => self.message = error.to_string(),
                    }
                    ctx.request_repaint();
                }
                if ui.button("Add current").clicked() {
                    self.save_name =
                        Some(session.document_name().trim_end_matches(".vox").to_string());
                }
                if !cfg!(any(target_os = "ios", target_os = "android"))
                    && ui
                        .button("Choose folder…")
                        .on_hover_text(PICK_TIP)
                        .clicked()
                {
                    if let Some(path) = dialog::pick_folder("Model library") {
                        self.set_folder(Some(path));
                    }
                }
                if ui.button("Refresh").clicked() {
                    self.refresh();
                }
            });
            if let Some(folder) = self.folder.clone() {
                ui.horizontal(|ui| {
                    if ui.button("Disconnect").clicked() {
                        self.set_folder(None);
                    }
                    ui.add(egui::Label::new(folder.display().to_string()).truncate())
                        .on_hover_text(folder.display().to_string());
                });
            }
            if let Some(mut name) = self.save_name.take() {
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut name)
                            .hint_text("Model name")
                            .desired_width(180.),
                    );
                    if ui.button("Save copy").clicked() {
                        match home()
                            .ok_or_else(|| "No library folder available".to_string())
                            .and_then(|root| save_copy(session, &root, &name))
                        {
                            Ok(()) => {
                                self.search.clear();
                                self.filter = Filter::default();
                                self.refresh();
                                self.message = format!("Added {name} to My models.");
                            }
                            Err(e) => {
                                self.message = e;
                                self.save_name = Some(name);
                            }
                        }
                    } else if !ui.button("Cancel").clicked() {
                        self.save_name = Some(name);
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text("Search models or categories")
                        .desired_width(220.),
                );
                ui.checkbox(&mut self.filter.review, "Needs review");
                ui.checkbox(&mut self.filter.favorites, "Favorites");
                ui.checkbox(&mut self.filter.parametric, "Parametric");
            });
            if !self.report.is_empty() {
                ui.horizontal(|ui| {
                    ui.strong("Snapshot check");
                    if ui.small_button("Close").clicked() {
                        self.report.clear();
                    }
                });
                egui::ScrollArea::vertical()
                    .id_salt("parts")
                    .max_height(80.)
                    .show(ui, |ui| {
                        for line in &self.report {
                            ui.label(line);
                        }
                    });
            }
            if !self.message.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Dismiss").clicked() {
                        self.message.clear();
                    }
                    ui.label(&self.message);
                });
            }
            if self.variation.is_some() {
                ui.separator();
                self.customize(ui, session, mobile);
                return;
            }
            let ids: Vec<_> = self
                .assets
                .iter()
                .enumerate()
                .filter(|(_, a)| {
                    a.matches(&self.search, self.filter, self.favorites.contains(&a.key()))
                })
                .map(|(i, _)| i)
                .collect();
            ui.separator();
            if ids.is_empty() {
                ui.label("No matching models. Clear the search or filters.");
                return;
            }
            let mut action = None;
            let columns = ((ui.available_width() / 255.) as usize).max(1);
            let rows = ids.len().div_ceil(columns);
            egui::ScrollArea::vertical().show_rows(ui, 295., rows, |ui, range| {
                let width = ((ui.available_width() - 12.) / columns as f32
                    - ui.spacing().item_spacing.x)
                    .min(370.);
                let visible = &ids[range.start * columns..(range.end * columns).min(ids.len())];
                if self.images.len() > 64 {
                    self.images.retain(|key, _| visible.contains(key));
                }
                for row in visible.chunks(columns) {
                    ui.horizontal_top(|ui| {
                        for &i in row {
                            ui.push_id(i, |ui| {
                                ui.allocate_ui_with_layout(
                                    vec2(width, 295.),
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        if let Some(a) = self.card(ui, i, width) {
                                            action = Some(a);
                                        }
                                    },
                                );
                            });
                        }
                    });
                }
            });
            if let Some(action) = action {
                if let Err(e) = self.act(action, session, mobile) {
                    self.message = e;
                }
                ctx.request_repaint();
            }
        });
    }
}

#[cfg(test)]
impl Library {
    pub(super) fn find_opt(&self, name: &str) -> Option<usize> {
        self.assets.iter().position(|a| a.name == name)
    }

    pub(super) fn find(&self, name: &str) -> usize {
        self.find_opt(name).unwrap()
    }

    pub(super) fn favorite(
        &mut self,
        i: usize,
        session: &mut Session,
        mobile: &mut crate::mobile::MobileUi,
    ) {
        self.act(Action::Favorite(i), session, mobile).unwrap();
    }

    pub(super) fn open(
        &mut self,
        i: usize,
        session: &mut Session,
        mobile: &mut crate::mobile::MobileUi,
    ) -> Result<(), String> {
        self.act(Action::Open(i), session, mobile)
    }

    pub(super) fn visible(&self, filter: Filter) -> Vec<&str> {
        self.assets
            .iter()
            .filter(|a| a.matches("", filter, self.favorites.contains(&a.key())))
            .map(|a| a.name.as_str())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_separates_gaps_but_keeps_diagonal_neighbors() {
        let cells = HashMap::from([((0, 0, 0), 1), ((1, 1, 1), 1), ((4, 4, 4), 2)]);
        let report = check_parts(vec![
            ("Tree".into(), cells.into()),
            ("Blank".into(), Default::default()),
        ]);
        assert!(
            report[0].contains("2 disconnected parts, voxels outside the largest: 1"),
            "{report:?}"
        );
        assert!(report[1].contains("empty"));
    }

    fn texts(output: &egui::FullOutput, label: &str) -> Vec<egui::Rect> {
        output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == label => {
                    Some(text.visual_bounding_rect())
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn variation_view_fits_and_cancel_leaves_the_scene_alone() {
        let mut library = Library::default();
        library.assets = starters();
        let lily = library
            .assets
            .iter()
            .position(|a| a.name == "Lily Pad")
            .unwrap();
        let mut doc = Session::new();
        doc.library_open = true;
        let before = doc.snapshot();
        let selected = doc.selected;
        let mut mobile = crate::mobile::MobileUi::default();
        library
            .act(Action::Customize(lily), &mut doc, &mut mobile)
            .unwrap();
        let ctx = egui::Context::default();
        crate::apply_theme(&ctx);
        let mut time = 0.;
        let mut frame = |library: &mut Library, doc: &mut Session, w: f32, events| {
            time += 0.1;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(w, 700.))),
                time: Some(time),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| library.show(ui, doc, &mut mobile));
            output.textures_delta.clear();
            output
        };
        for _ in 0..400 {
            frame(&mut library, &mut doc, 1024., vec![]);
            if !library.variation.as_ref().unwrap().busy() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut cancel = egui::Pos2::ZERO;
        for w in [320., 1024., 1280.] {
            for _ in 0..3 {
                let output = frame(&mut library, &mut doc, w, vec![]);
                let insert = texts(&output, "Insert voxels");
                assert_eq!(insert.len(), 1, "{w} wide");
                assert!(insert[0].right() <= w, "{w} wide: {insert:?}");
                assert!(!texts(&output, "radius").is_empty());
                cancel = texts(&output, "Cancel")[0].center();
            }
        }
        for pressed in [true, false] {
            let events = vec![
                egui::Event::PointerMoved(cancel),
                egui::Event::PointerButton {
                    pos: cancel,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ];
            frame(&mut library, &mut doc, 1280., events);
        }
        assert!(library.variation.is_none());
        assert!(doc.library_open);
        assert!(doc.snapshot() == before && doc.selected == selected && !doc.can_undo());
    }

    #[test]
    fn library_starters_render_and_fit_phone_and_desktop() {
        let mut library = Library::default();
        library.assets = starters();
        let mut doc = Session::new();
        let before = doc.snapshot();
        let mut mobile = crate::mobile::MobileUi::default();
        let ctx = egui::Context::default();
        crate::apply_theme(&ctx);
        for (i, asset) in library.assets.iter().enumerate() {
            let thumb = thumbnail(asset.source.clone(), -60.).unwrap();
            assert!(thumb.voxels > 0 && thumb.image.pixels.iter().any(|p| p.a() > 0));
            let handle = ctx.load_texture(
                format!("test{i}"),
                thumb.image,
                egui::TextureOptions::LINEAR,
            );
            library.images.insert(i, Ok((handle, "Preview".into())));
        }
        let mut target = egui::Pos2::ZERO;
        crate::menu::Action::Library.run(&mut doc, &ctx);
        assert!(doc.library_open);
        for (w, h) in [(320., 480.), (1024., 700.), (1280., 800.)] {
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(w, h));
            for _ in 0..3 {
                let input = egui::RawInput {
                    screen_rect: Some(rect),
                    ..Default::default()
                };
                let mut output = ctx.run_ui(input, |ui| {
                    library.show(ui, &mut doc, &mut mobile);
                    assert!(ui.min_rect().width() <= w + 1.);
                });
                output.textures_delta.clear();
                let buttons: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|shape| {
                        if let egui::Shape::Text(text) = &shape.shape {
                            if text.galley.text() == "Insert voxels" {
                                return Some(text.visual_bounding_rect());
                            }
                        }
                        None
                    })
                    .collect();
                assert!(!buttons.is_empty());
                target = buttons[0].center();
                for button in &buttons {
                    assert!(button.right() <= w, "{w} wide: {button:?}");
                }
            }
        }
        assert!(before == doc.snapshot());
        for pressed in [true, false] {
            let mut input = egui::RawInput::default();
            input.events.push(egui::Event::PointerMoved(target));
            input.events.push(egui::Event::PointerButton {
                pos: target,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            ctx.run_ui(input, |ui| library.show(ui, &mut doc, &mut mobile))
                .textures_delta
                .clear();
        }
        assert!(!doc.library_open, "{}", library.message);
        assert!(doc.objects.len() > 1);
        doc.undo();
        assert!(doc.snapshot() == before);
    }
}
