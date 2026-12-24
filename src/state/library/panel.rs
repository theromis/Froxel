use super::*;
use crate::state::NextDocument;
use egui::{vec2, Color32, RichText, TextureHandle, Ui};
use std::collections::HashMap;
use std::time::Duration;

const INSERT_TIP: &str = tr_mark!("Add visible cells beside this scene as static objects. Rig, scripts and strands stay in the library.");
const OPEN_TIP: &str = tr_mark!("Open the full model, including its rig, as an unsaved copy");
const PICK_TIP: &str =
    tr_mark!("Choose a folder of VOX files or a generated library containing library.json");
/// A card's background.
const CARD: Color32 = Color32::from_rgb(36, 43, 55);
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

struct Job {
    index: usize,
    generation: u64,
    worker: crate::job::Job<Result<Thumbnail, String>>,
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
    /// Show the model check's findings above the models.
    report: bool,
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
        self.report = false;
    }

    fn refresh(&mut self) {
        self.generation += 1;
        self.variation = None;
        self.images.clear();
        self.angles.clear();
        self.assets.clear();
        self.message.clear();
        if let Some(root) = home() {
            if fs::is_dir(&root) {
                match files(&root, tr_mark!("My models"), true) {
                    Ok(assets) => self.assets.extend(assets),
                    Err(e) => self.message = e,
                }
            }
        }
        if let Some(folder) = &self.folder {
            match catalog(folder) {
                Ok(list) if list.is_empty() => {
                    self.message = tr!("No VOX models in the selected folder.").into()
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
                self.message = trf!("Could not remember folder: {0}", e);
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
            .unwrap_or_else(|_| Err(tr!("Preview failed").into()))
            .map(|thumb| {
                (
                    ctx.load_texture(
                        format!("library-{}", job.index),
                        thumb.image,
                        egui::TextureOptions::LINEAR,
                    ),
                    trf!("Voxels: {0} · objects: {1}", thumb.voxels, thumb.objects),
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
            match crate::job::spawn("model-preview", None, move || thumbnail(source, yaw)) {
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
            .fill(CARD)
            .corner_radius(9)
            .inner_margin(10)
            .show(ui, |ui| {
                ui.set_width(width - 20.);
                let (rect, response) =
                    ui.allocate_exact_size(vec2(width - 20., 142.), egui::Sense::click());
                ui.painter()
                    .rect_filled(rect, 6, Color32::from_rgb(24, 30, 40));
                let mut summary = tr!("Loading…");
                match self.images.get(&i) {
                    Some(Ok((handle, stats))) => {
                        ui.painter().image(
                            handle.id(),
                            egui::Rect::from_center_size(rect.center(), vec2(142., 142.)),
                            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                            Color32::WHITE,
                        );
                        summary = stats;
                        if response.on_hover_text(tr!("Turn 90°")).clicked() {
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
                    let name = if favorite {
                        tr!("Remove from favorites")
                    } else {
                        tr!("Add to favorites")
                    };
                    if crate::icons::toggle(ui, crate::icons::glyph::STAR, name, favorite).clicked()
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
                let category = crate::i18n::tr(&asset.category);
                let details = match asset.triangles {
                    Some(n) => trf!("{0} · triangles: {1}", category, n),
                    None => category.to_string(),
                };
                ui.add(egui::Label::new(RichText::new(details).small()).truncate());
                if asset.parametric {
                    if ui
                        .link(tr!("Customize parameters"))
                        .on_hover_text(tr!("Preview variations before opening or inserting"))
                        .clicked()
                    {
                        action = Some(Action::Customize(i));
                    }
                } else if asset.findings.is_empty() {
                    ui.small(tr!("Select the preview to rotate"));
                } else if ui
                    .link(trf!("Review notes ({0})", asset.findings.len()))
                    .clicked()
                {
                    self.message = asset.findings.join(" · ");
                }
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button(tr!("Open copy"))
                        .on_hover_text(crate::i18n::tr(OPEN_TIP))
                        .clicked()
                    {
                        action = Some(Action::Open(i));
                    }
                    if ui
                        .button(tr!("Insert voxels"))
                        .on_hover_text(crate::i18n::tr(INSERT_TIP))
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
                Ok(())
            }
            Action::Customize(i) => {
                use super::variation::{Template, Variation};
                let asset = &self.assets[i];
                let template = match &asset.source {
                    Source::Script(_, text) => Template::Script((*text).into()),
                    Source::File(_) if asset.parametric => {
                        Template::File(std::sync::Arc::new(asset.source.bytes()?))
                    }
                    _ => return Err(tr!("This model has no parameters.").into()),
                };
                self.variation = Some(Variation::new(&asset.name, template));
                Ok(())
            }
            Action::Favorite(i) => {
                let key = self.assets[i].key();
                if !self.favorites.remove(&key) {
                    self.favorites.insert(key);
                }
                if let Some(root) = home() {
                    save_favorites(&root, &self.favorites)
                        .map_err(|e| trf!("Could not save favorites: {0}", e))?;
                }
                Ok(())
            }
            Action::Open(i) => {
                let asset = &self.assets[i];
                let (name, bytes) = (asset.name.clone(), asset.source.bytes()?);
                self.deliver(session, mobile, name, bytes, true)
            }
            Action::Insert(i) => {
                let asset = &self.assets[i];
                let (name, bytes) = (asset.name.clone(), asset.source.bytes()?);
                self.deliver(session, mobile, name, bytes, false)
            }
        }
    }

    /// Open `bytes` as an unsaved copy, or insert their visible cells, and
    /// close the library. Nothing changes when the user keeps the document;
    /// a window that asks about it itself does so once the library is closed,
    /// so there the variation stays for the next visit.
    fn deliver(
        &mut self,
        session: &mut Session,
        mobile: &mut crate::mobile::MobileUi,
        name: String,
        bytes: Vec<u8>,
        open: bool,
    ) -> Result<(), String> {
        let asks = open && session.asks_in_window && session.has_unsaved_changes();
        if !open {
            session.insert_voxels(&name, &bytes, None)?;
        } else if crate::mobile::active() {
            mobile.open_library_copy(session, name, bytes);
        } else if !session.request_document(NextDocument::Library(name, bytes))? {
            return Ok(());
        }
        if asks {
            session.library_open = false;
        } else {
            self.close(session);
        }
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
                .ok_or_else(|| tr!("No library folder available").to_string())
                .and_then(|root| save_bytes(&root, &name, &bytes))
                .map(|()| {
                    self.search.clear();
                    self.filter = Filter::default();
                    self.refresh();
                    self.message = trf!("Added {0} to My models.", name.trim());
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
        if let Some(variation) = &mut self.variation {
            variation.poll(&ctx, ctx.input(|i| i.time));
        }
        if self.variation.is_some() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.variation = None;
        } else if ctx.input(|i| i.key_pressed(egui::Key::Escape))
            || (!crate::menu::native()
                && crate::menu::Action::Library
                    .shortcut()
                    .is_some_and(|keys| ctx.input_mut(|i| i.consume_shortcut(&keys))))
        {
            self.close(session);
            return;
        }
        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if crate::icons::button(ui, crate::icons::glyph::BACK, tr!("Back to editor"))
                    .clicked()
                {
                    self.close(session);
                    return;
                }
                ui.heading(tr!("Model library"));
                if session.model_check.running() {
                    ui.label(tr!("Checking…"));
                } else if ui
                    .button(tr!("Check current"))
                    .on_hover_text(
                        tr!("Check every object for empty, hidden or disconnected geometry. Select a finding to pick its voxels."),
                    )
                    .clicked()
                {
                    match session.start_model_check() {
                        Ok(()) => self.report = true,
                        Err(error) => self.message = error,
                    }
                    ctx.request_repaint();
                }
                if ui.button(tr!("Add current")).clicked() {
                    self.save_name =
                        Some(session.document_name().trim_end_matches(".vox").to_string());
                }
                if !cfg!(any(
                    target_os = "ios",
                    target_os = "android",
                    target_arch = "wasm32"
                ))
                    && crate::icons::button(
                        ui,
                        crate::icons::glyph::FOLDER_OPEN,
                        tr!("Choose folder…"),
                    )
                    .on_hover_text(crate::i18n::tr(PICK_TIP))
                        .clicked()
                {
                    if let Some(path) = dialog::pick_folder(tr!("Model library"), "") {
                        self.set_folder(Some(path));
                    }
                }
                if crate::icons::button(ui, crate::icons::glyph::REFRESH, tr!("Refresh")).clicked() {
                    self.refresh();
                }
            });
            if let Some(folder) = self.folder.clone() {
                ui.horizontal(|ui| {
                    if ui.button(tr!("Disconnect")).clicked() {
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
                            .hint_text(tr!("Model name"))
                            .desired_width(180.),
                    );
                    if ui.button(tr!("Save copy")).clicked() {
                        match home()
                            .ok_or_else(|| tr!("No library folder available").to_string())
                            .and_then(|root| save_copy(session, &root, &name))
                        {
                            Ok(()) => {
                                self.search.clear();
                                self.filter = Filter::default();
                                self.refresh();
                                self.message = trf!("Added {0} to My models.", name);
                            }
                            Err(e) => {
                                self.message = e;
                                self.save_name = Some(name);
                            }
                        }
                    } else if !ui.button(tr!("Cancel")).clicked() {
                        self.save_name = Some(name);
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text(tr!("Search models or categories"))
                        .desired_width(220.),
                );
                ui.checkbox(&mut self.filter.review, tr!("Needs review"));
                ui.checkbox(&mut self.filter.favorites, tr!("Favorites"));
                ui.checkbox(&mut self.filter.parametric, tr!("Parametric"));
            });
            if self.report {
                ui.horizontal(|ui| {
                    ui.strong(tr!("Snapshot check"));
                    if crate::icons::button(ui, crate::icons::glyph::CLOSE, tr!("Close")).clicked() {
                        self.report = false;
                    }
                });
                let focused = egui::ScrollArea::vertical()
                    .id_salt("parts")
                    .max_height(110.)
                    .show(ui, |ui| crate::panels::model_check_findings(ui, session))
                    .inner;
                if focused {
                    self.close(session);
                    return;
                }
            }
            if !self.message.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    if crate::icons::button(ui, crate::icons::glyph::CLOSE, tr!("Dismiss")).clicked() {
                        self.message.clear();
                    }
                    ui.label(crate::i18n::tr_status(&self.message));
                });
            }
            // The status line is not on this page, and a model that the
            // browser refuses is only here.
            #[cfg(target_arch = "wasm32")]
            if let Some(refusal) = crate::web::refusal() {
                ui.label(crate::i18n::tr_status(&refusal));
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
                ui.label(tr!("No matching models. Clear the search or filters."));
                return;
            }
            let mut action = None;
            let columns = ((ui.available_width() / 255.) as usize).max(1);
            let rows = ids.len().div_ceil(columns);
            egui::ScrollArea::vertical().show_rows(ui, 295., rows, |ui, range| {
                // The cards fill the row; a card is under 510 points wide, as
                // a row of 510 takes two.
                let width =
                    (ui.available_width() - 12.) / columns as f32 - ui.spacing().item_spacing.x;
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
        let mut library = Library {
            assets: starters(),
            ..Library::default()
        };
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

    /// A browser's window asks about unsaved changes once the library is
    /// closed, and Cancel there must not cost the chosen parameters.
    #[test]
    fn a_variation_stays_while_the_window_asks_about_the_open_document() {
        let mut library = Library {
            assets: starters(),
            ..Library::default()
        };
        let lily = library.find("Lily Pad");
        let bytes = library.assets[lily].source.bytes().unwrap();
        let mut mobile = crate::mobile::MobileUi::default();
        for unsaved in [true, false] {
            let mut doc = Session::new();
            doc.asks_in_window = true;
            doc.library_open = true;
            if unsaved {
                doc.mark_unsaved();
            }
            library
                .act(Action::Customize(lily), &mut doc, &mut mobile)
                .unwrap();
            let name = "Lily Pad".to_string();
            library
                .deliver(&mut doc, &mut mobile, name, bytes.clone(), true)
                .unwrap();
            assert!(doc.file_request.is_some());
            assert!(!doc.library_open);
            assert_eq!(library.variation.is_some(), unsaved);
        }
    }

    /// The library in every interface language, on a phone and a desktop:
    /// no text cut off by the window or its row.
    #[test]
    fn every_language_fits_the_library() {
        crate::panels::in_every_language(|problems| {
            let mut library = Library {
                assets: starters(),
                ..Library::default()
            };
            let mut doc = Session::new();
            let mut mobile = crate::mobile::MobileUi::default();
            let ctx = egui::Context::default();
            crate::apply_theme(&ctx);
            crate::menu::Action::Library.run(&mut doc, &ctx);
            for (w, h) in [(320., 480.), (1024., 700.), (1280., 800.)] {
                let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(w, h));
                let mut output = None;
                for _ in 0..3 {
                    let input = egui::RawInput {
                        screen_rect: Some(rect),
                        ..Default::default()
                    };
                    let mut out = ctx.run_ui(input, |ui| library.show(ui, &mut doc, &mut mobile));
                    out.textures_delta.clear();
                    output = Some(out);
                }
                for cut in crate::panels::cut_texts(&output.unwrap(), w) {
                    problems.push(format!("at {w}: {cut}"));
                }
            }
        });
    }

    /// The cards reach the window's right edge at every width, with no empty
    /// strip beside them on a large phone.
    #[test]
    fn the_library_cards_fill_the_row() {
        for w in [320., 440., 509., 768., 1024., 1280.] {
            let mut library = Library {
                assets: starters(),
                ..Library::default()
            };
            let mut doc = Session::new();
            let mut mobile = crate::mobile::MobileUi::default();
            let ctx = egui::Context::default();
            crate::apply_theme(&ctx);
            crate::menu::Action::Library.run(&mut doc, &ctx);
            let mut right = 0.0_f32;
            for _ in 0..3 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(w, 900.))),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| library.show(ui, &mut doc, &mut mobile));
                out.textures_delta.clear();
                right = out
                    .shapes
                    .iter()
                    .filter_map(|shape| match &shape.shape {
                        egui::Shape::Rect(card) if card.fill == CARD => Some(card.rect.right()),
                        _ => None,
                    })
                    .fold(0.0, f32::max);
            }
            assert!(right <= w, "{w} wide: the cards end at {right}");
            assert!(right >= w - 40., "{w} wide: the cards end at {right}");
        }
    }

    #[test]
    fn library_starters_render_and_fit_phone_and_desktop() {
        let mut library = Library {
            assets: starters(),
            ..Library::default()
        };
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
