//! The Sprite Studio (File > Sprite Studio): directions, poses, clips,
//! light, background, frame size and padding on the left; the sheet and
//! one direction playing on the right. A change rebuilds the sheet on a
//! worker after a short pause; a newer change or Cancel stops the old build
//! and nothing of it is kept. Export writes the PNG and optional metadata
//! through `sprites::Sheet::write`, as MCP `export_sprites` does.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use egui::{vec2, Color32, DragValue, RichText, TextureHandle, Ui};

use crate::paths::shown;
use crate::sprites::{MetadataFormat, Row, Sheet, Spec, CANCELLED, DIRECTION_CHOICES};
use crate::state::Session;

/// Seconds a settings change waits before its build starts.
const DEBOUNCE: f64 = 0.3;

#[derive(Clone, Debug, PartialEq)]
struct ClipRow {
    name: String,
    on: bool,
    fps: f32,
    looped: bool,
}

/// What the panel edits; turned into a [`Spec`] for each build.
#[derive(Clone, Debug, PartialEq)]
struct Settings {
    directions: u32,
    yaw: f32,
    pitch: f32,
    cell: [u32; 2],
    padding: u32,
    fit: bool,
    pixels_per_voxel: f32,
    current: bool,
    rest: bool,
    clips: Vec<ClipRow>,
    transparent: bool,
    background: [u8; 4],
    antialias: bool,
    /// A lighting preset's name; `None` is the viewport light.
    lighting: Option<String>,
    only_active: bool,
}

impl Default for Settings {
    fn default() -> Self {
        let spec = Spec::default();
        Settings {
            directions: spec.directions,
            yaw: spec.first_yaw,
            pitch: spec.pitch,
            cell: spec.cell,
            padding: spec.padding,
            fit: true,
            pixels_per_voxel: 4.0,
            current: true,
            rest: false,
            clips: Vec::new(),
            transparent: true,
            background: [22, 24, 28, 255],
            antialias: spec.antialias,
            lighting: None,
            only_active: false,
        }
    }
}

impl Settings {
    /// A character export preset: its camera and frame, the rest pose, and
    /// every clip at its rate.
    fn apply_preset(&mut self, preset: &crate::sprites::Preset, session: &Session) {
        self.directions = preset.directions;
        self.yaw = preset.first_yaw;
        self.pitch = preset.pitch;
        self.cell = preset.cell;
        self.fit = true;
        let clips = !session.clips.is_empty();
        self.current = !clips;
        self.rest = clips;
        for clip in &mut self.clips {
            clip.on = true;
            clip.fps = preset.fps;
            clip.looped = true;
        }
    }

    fn spec(&self, session: &Session) -> Result<Spec, String> {
        let mut rows = Vec::new();
        if self.current {
            rows.push(Row::Current);
        }
        if self.rest {
            rows.push(Row::Rest);
        }
        for clip in self.clips.iter().filter(|clip| clip.on) {
            rows.push(Row::Clip {
                name: clip.name.clone(),
                fps: clip.fps,
                looped: clip.looped,
            });
        }
        let lighting = match &self.lighting {
            None => None,
            Some(name) => crate::lighting::Presets::load(None)?
                .resolve(&serde_json::Value::String(name.clone()))?,
        };
        Ok(Spec {
            directions: self.directions,
            first_yaw: self.yaw,
            pitch: self.pitch,
            cell: self.cell,
            padding: self.padding,
            pixels_per_voxel: (!self.fit).then_some(self.pixels_per_voxel),
            rows,
            background: if self.transparent {
                [0, 0, 0, 0]
            } else {
                self.background
            },
            antialias: self.antialias,
            lighting,
            object: self.only_active.then_some(session.selected),
        })
    }
}

struct Job {
    cancel: Arc<AtomicBool>,
    done: Arc<AtomicUsize>,
    total: usize,
    worker: crate::job::Job<Result<Sheet, String>>,
}

struct Built {
    sheet: Sheet,
    texture: TextureHandle,
}

#[derive(Default)]
pub(crate) struct SpriteStudio {
    settings: Settings,
    metadata: MetadataFormat,
    /// The settings and document edit the shown sheet (or the running
    /// build) was made from.
    made_from: Option<(Settings, u64)>,
    /// When the last change was seen; a build starts `DEBOUNCE` after it.
    due: Option<f64>,
    job: Option<Job>,
    built: Option<Built>,
    message: String,
    /// The direction and row source the player shows.
    direction: u32,
    source: usize,
    presets: Option<Vec<String>>,
}

impl SpriteStudio {
    fn sync_clips(&mut self, session: &Session) {
        let clips = &mut self.settings.clips;
        clips.retain(|row| session.clips.iter().any(|clip| clip.name == row.name));
        for clip in &session.clips {
            if !clips.iter().any(|row| row.name == clip.name) {
                clips.push(ClipRow {
                    name: clip.name.clone(),
                    on: true,
                    fps: 12.0,
                    looped: true,
                });
            }
        }
    }

    /// True while a build runs or waits to start.
    pub(crate) fn busy(&self) -> bool {
        self.job.is_some() || self.due.is_some()
    }

    fn cancel(&mut self) {
        if let Some(job) = self.job.take() {
            job.cancel.store(true, Ordering::Relaxed);
            // The worker stops at its next frame; its result is dropped.
        }
        self.due = None;
    }

    fn start(&mut self, session: &Session) {
        self.cancel();
        let spec = match self.settings.spec(session) {
            Ok(spec) => spec,
            Err(e) => {
                self.message = e;
                return;
            }
        };
        let total = match crate::sprites::plan(session, &spec) {
            Ok(frames) => frames.len() * 2,
            Err(e) => {
                self.message = e;
                return;
            }
        };
        let bytes = match session.vox_bytes() {
            Ok(bytes) => bytes,
            Err(e) => {
                self.message = e;
                return;
            }
        };
        let pose = session.pose.clone();
        let sun = (
            session.sun_elevation,
            session.sun_azimuth,
            session.sun_intensity,
        );
        let cancel = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicUsize::new(0));
        let (flag, count) = (cancel.clone(), done.clone());
        let worker = crate::job::spawn("sprite-sheet", Some(16 << 20), move || {
            let mut doc = Session::new();
            doc.import_bytes(&bytes)?;
            doc.pose = pose;
            (doc.sun_elevation, doc.sun_azimuth, doc.sun_intensity) = sun;
            crate::sprites::build(&mut doc, &spec, &mut (&*flag, &*count))
        });
        match worker {
            Ok(worker) => {
                self.job = Some(Job {
                    cancel,
                    done,
                    total,
                    worker,
                });
                self.message.clear();
            }
            Err(e) => self.message = e.to_string(),
        }
    }

    /// Notice changes, start a build once the pause has passed, and take a
    /// finished one.
    fn poll(&mut self, ctx: &egui::Context, session: &Session) {
        let now = ctx.input(|i| i.time);
        let current = (self.settings.clone(), session.mesh_epoch);
        if self.made_from.as_ref() != Some(&current) {
            self.made_from = Some(current);
            if let Some(job) = self.job.take() {
                job.cancel.store(true, Ordering::Relaxed);
            }
            self.due = Some(now + DEBOUNCE);
        }
        if self.due.is_some_and(|due| now >= due) {
            self.due = None;
            self.start(session);
        }
        if self
            .job
            .as_ref()
            .is_some_and(|job| job.worker.is_finished())
        {
            let job = self.job.take().unwrap();
            match job.worker.join() {
                Ok(Ok(sheet)) => {
                    let image = preview(&sheet, ctx.input(|i| i.max_texture_side));
                    let texture =
                        ctx.load_texture("sprite-sheet", image, egui::TextureOptions::NEAREST);
                    self.built = Some(Built { sheet, texture });
                    self.message.clear();
                }
                Ok(Err(e)) if e == CANCELLED => {}
                Ok(Err(e)) => self.message = e,
                Err(_) => self.message = tr!("The sprite build stopped unexpectedly.").into(),
            }
        }
        if self.busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
    }

    pub(crate) fn show(&mut self, ui: &mut Ui, session: &mut Session) {
        let ctx = ui.ctx().clone();
        self.sync_clips(session);
        if self.presets.is_none() {
            self.presets = Some(
                crate::lighting::Presets::load(None)
                    .map(|presets| presets.names())
                    .unwrap_or_default(),
            );
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.close(session);
            return;
        }
        self.poll(&ctx, session);
        egui::Panel::left("sprite-settings")
            .resizable(false)
            .exact_size(280.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.settings_ui(ui, session));
            });
        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if crate::icons::button(ui, crate::icons::glyph::BACK, tr!("Back to editor"))
                    .clicked()
                {
                    self.close(session);
                }
                ui.label(tr!("Metadata"));
                ui.selectable_value(&mut self.metadata, MetadataFormat::Json, tr!("JSON"));
                ui.selectable_value(&mut self.metadata, MetadataFormat::Off, tr!("None"));
                let ready = self.built.is_some() && !self.busy();
                if ui
                    .add_enabled(ready, egui::Button::new(tr!("Export PNG…")))
                    .on_hover_text(tr!("Save the sheet with the selected metadata format"))
                    .on_disabled_hover_text(tr!("Wait for the sheet to finish"))
                    .clicked()
                {
                    self.export_dialog(session);
                }
                if cfg!(target_arch = "wasm32") {
                    // No save dialog to choose the format in, and no ffmpeg.
                    ui.add_enabled_ui(ready, |ui| {
                        ui.menu_button(tr!("Export animation…"), |ui| {
                            for format in ["GIF", "WebP", "PNG"] {
                                if ui.button(format).clicked() {
                                    self.animation_dialog(session, &format.to_lowercase());
                                }
                            }
                        });
                    });
                } else if ui
                    .add_enabled(ready, egui::Button::new(tr!("Export animation…")))
                    .on_hover_text(format!(
                        "{} (MCP export_sprite_animation)",
                        tr!("Save the player's row and direction as an animated GIF, \
                             WebP, or PNG, or an MP4 video through ffmpeg")
                    ))
                    .on_disabled_hover_text(tr!("Wait for the sheet to finish"))
                    .clicked()
                {
                    self.animation_dialog(session, "gif");
                }
                if let Some(job) = &self.job {
                    let done = job.done.load(Ordering::Relaxed);
                    ui.add(
                        egui::ProgressBar::new(done as f32 / job.total.max(1) as f32)
                            .desired_width(140.0)
                            .text(format!("{done} / {}", job.total)),
                    );
                    if ui.button(tr!("Cancel")).clicked() {
                        self.cancel();
                        self.message = tr!("Cancelled: the last finished sheet is shown.").into();
                    }
                }
            });
            if !self.message.is_empty() {
                ui.label(
                    RichText::new(crate::i18n::tr_status(&self.message))
                        .small()
                        .color(Color32::from_rgb(255, 190, 120)),
                );
            }
            self.sheet_ui(ui, &ctx);
        });
    }

    fn close(&mut self, session: &mut Session) {
        self.cancel();
        session.sprites_open = false;
    }

    fn settings_ui(&mut self, ui: &mut Ui, session: &Session) {
        ui.heading(tr!("Sprite Studio"));
        let mut chosen = None;
        egui::ComboBox::from_id_salt("sprite-preset")
            .selected_text(tr!("Preset…"))
            .show_ui(ui, |ui| {
                for preset in &crate::sprites::PRESETS {
                    if ui
                        .selectable_label(false, crate::i18n::tr(preset.label))
                        .clicked()
                    {
                        chosen = Some(preset);
                    }
                }
            })
            .response
            .on_hover_text(format!(
                "{} (MCP export_sprites preset)",
                tr!("Set the directions, camera, frame, and rows a kind of game uses")
            ));
        if let Some(preset) = chosen {
            self.settings.apply_preset(preset, session);
        }
        let s = &mut self.settings;
        ui.label(RichText::new(tr!("Directions")).strong());
        ui.horizontal_wrapped(|ui| {
            for n in DIRECTION_CHOICES {
                ui.selectable_value(&mut s.directions, n, n.to_string());
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(
                DragValue::new(&mut s.yaw)
                    .range(-180.0..=180.0)
                    .suffix("°")
                    .prefix(format!("{} ", tr!("first yaw"))),
            )
            .on_hover_text(tr!(
                "The first column's yaw; −90 is face-on for a model facing −Y"
            ));
            ui.add(
                DragValue::new(&mut s.pitch)
                    .range(0.0..=90.0)
                    .suffix("°")
                    .prefix(format!("{} ", tr!("pitch"))),
            )
            .on_hover_text(tr!("Degrees above level; 90 looks straight down"));
        });
        ui.separator();
        ui.label(RichText::new(tr!("Rows")).strong());
        ui.checkbox(&mut s.current, tr!("Current pose"))
            .on_hover_text(tr!("The preview pose as it is in the editor"));
        ui.checkbox(&mut s.rest, tr!("Rest pose"));
        if s.clips.is_empty() {
            ui.label(RichText::new(tr!("No animation clips in this document.")).small());
        }
        for clip in &mut s.clips {
            ui.push_id(&clip.name, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut clip.on, &clip.name);
                    ui.add(
                        DragValue::new(&mut clip.fps)
                            .range(1.0..=60.0)
                            .suffix(" fps"),
                    )
                    .on_hover_text(tr!("Frames a second, sampled from 0 to the last key"));
                    ui.checkbox(&mut clip.looped, tr!("Loop"))
                        .on_hover_text(tr!("Leave the last key out: the first frame follows it"));
                });
            });
        }
        ui.separator();
        ui.label(RichText::new(tr!("Frame")).strong());
        ui.horizontal_wrapped(|ui| {
            ui.add(DragValue::new(&mut s.cell[0]).range(8..=1024).prefix("w "))
                .on_hover_text(tr!("One frame's width in pixels"));
            ui.add(DragValue::new(&mut s.cell[1]).range(8..=1024).prefix("h "))
                .on_hover_text(tr!("One frame's height in pixels"));
            ui.add(
                DragValue::new(&mut s.padding)
                    .range(0..=64)
                    .prefix(format!("{} ", tr!("padding"))),
            )
            .on_hover_text(tr!("Pixels kept clear inside each frame's edge"));
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut s.fit, tr!("Fit scale")).on_hover_text(tr!(
                "The largest frame fills its frame less the padding; off, a fixed pixels per voxel"
            ));
            if !s.fit {
                ui.add(
                    DragValue::new(&mut s.pixels_per_voxel)
                        .range(0.05..=256.0)
                        .speed(0.05)
                        .suffix(" px/voxel"),
                );
            }
        });
        ui.checkbox(&mut s.antialias, tr!("Smooth edges"))
            .on_hover_text(tr!("2x2 supersampling; off keeps hard pixel edges"));
        ui.checkbox(&mut s.only_active, tr!("Active object only"));
        ui.separator();
        ui.label(RichText::new(tr!("Light and background")).strong());
        egui::ComboBox::from_id_salt("sprite-light")
            .selected_text(s.lighting.as_deref().unwrap_or(tr!("Viewport light")))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut s.lighting, None, tr!("Viewport light"));
                for name in self.presets.iter().flatten() {
                    ui.selectable_value(&mut s.lighting, Some(name.clone()), name);
                }
            });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut s.transparent, tr!("Transparent"));
            if !s.transparent {
                let mut colour = Color32::from_rgba_unmultiplied(
                    s.background[0],
                    s.background[1],
                    s.background[2],
                    255,
                );
                if ui.color_edit_button_srgba(&mut colour).changed() {
                    s.background = [colour.r(), colour.g(), colour.b(), 255];
                }
            }
        });
        if let Some(built) = &self.built {
            ui.separator();
            let sheet = &built.sheet;
            ui.label(
                RichText::new(trf!(
                    "{0} x {1} px · frames: {2} · {3} px/voxel · pivot {4}, {5}",
                    sheet.width,
                    sheet.height,
                    sheet.frames.len(),
                    format!("{:.2}", sheet.pixels_per_voxel),
                    sheet.pivot[0],
                    sheet.pivot[1]
                ))
                .small(),
            );
        }
        let _ = session;
    }

    fn sheet_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let Some(built) = &self.built else {
            if self.message.is_empty() {
                ui.label(tr!("Building the sheet…"));
            }
            return;
        };
        let sheet = &built.sheet;
        // The sources in row order, each once.
        let mut sources: Vec<&str> = Vec::new();
        for frame in &sheet.frames {
            if !sources.contains(&frame.source.as_str()) {
                sources.push(&frame.source);
            }
        }
        self.source = self.source.min(sources.len().saturating_sub(1));
        self.direction = self.direction.min(sheet.directions - 1);
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("sprite-play-source")
                .selected_text(sources[self.source])
                .show_ui(ui, |ui| {
                    for (i, name) in sources.iter().enumerate() {
                        ui.selectable_value(&mut self.source, i, *name);
                    }
                });
            ui.add(
                egui::Slider::new(&mut self.direction, 0..=sheet.directions - 1)
                    .text(tr!("direction")),
            );
        });
        let playing: Vec<&crate::sprites::Frame> = sheet
            .frames
            .iter()
            .filter(|f| f.source == sources[self.source] && f.direction == self.direction)
            .collect();
        let length: u32 = playing.iter().map(|f| f.duration_ms.max(1)).sum();
        let mut at = (ctx.input(|i| i.time) * 1000.0) as u64 % u64::from(length.max(1));
        let mut shown = playing[0];
        for frame in &playing {
            let d = u64::from(frame.duration_ms.max(1));
            if at < d {
                shown = frame;
                break;
            }
            at -= d;
        }
        if playing.len() > 1 {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
        let uv = |x: u32, y: u32, w: u32, h: u32| {
            egui::Rect::from_min_max(
                egui::pos2(
                    x as f32 / sheet.width as f32,
                    y as f32 / sheet.height as f32,
                ),
                egui::pos2(
                    (x + w) as f32 / sheet.width as f32,
                    (y + h) as f32 / sheet.height as f32,
                ),
            )
        };
        let checker = |ui: &mut Ui, rect: egui::Rect| {
            let painter = ui.painter_at(rect);
            let step = 8.0;
            let (cols, rows) = (
                (rect.width() / step) as i32 + 1,
                (rect.height() / step) as i32 + 1,
            );
            for y in 0..rows {
                for x in 0..cols {
                    let shade = if (x + y) % 2 == 0 { 52 } else { 66 };
                    painter.rect_filled(
                        egui::Rect::from_min_size(
                            rect.min + vec2(x as f32 * step, y as f32 * step),
                            vec2(step, step),
                        ),
                        0.0,
                        Color32::from_gray(shade),
                    );
                }
            }
        };
        let available = ui.available_size();
        let big = (available.y * 0.45).min(available.x).max(64.0);
        let aspect = sheet.cell[1] as f32 / sheet.cell[0] as f32;
        let size = vec2(big, big * aspect).min(vec2(big / aspect.max(1.0), big));
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        checker(ui, rect);
        ui.painter().image(
            built.texture.id(),
            rect,
            uv(shown.x, shown.y, sheet.cell[0], sheet.cell[1]),
            Color32::WHITE,
        );
        let pivot = rect.min
            + vec2(
                sheet.pivot[0] / sheet.cell[0] as f32 * rect.width(),
                sheet.pivot[1] / sheet.cell[1] as f32 * rect.height(),
            );
        ui.painter().circle_stroke(
            pivot,
            3.0,
            egui::Stroke::new(1.0, Color32::from_rgb(255, 120, 90)),
        );
        ui.label(
            RichText::new(trf!(
                "{0} · frame {1} · {2} s · yaw {3}°",
                shown.source,
                shown.step,
                format!("{:.2}", shown.time),
                format!("{:.1}", shown.yaw)
            ))
            .small(),
        );
        ui.separator();
        egui::ScrollArea::both().show(ui, |ui| {
            let width = ui.available_width().min(sheet.width as f32);
            let scale = (width / sheet.width as f32).max(0.1);
            let size = vec2(sheet.width as f32 * scale, sheet.height as f32 * scale);
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            checker(ui, rect);
            ui.painter().image(
                built.texture.id(),
                rect,
                uv(0, 0, sheet.width, sheet.height),
                Color32::WHITE,
            );
        });
    }

    fn export_dialog(&mut self, session: &mut Session) {
        let name = format!("{}-sprites.png", session.active().name);
        let Some(path) = crate::state::dialog::pick_save(
            Some(tr!("Export sprite sheet")),
            "PNG",
            &["png"],
            &name,
        ) else {
            return;
        };
        let path = if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("png"))
        {
            path
        } else {
            path.with_extension("png")
        };
        match self.export_to(&path) {
            Ok(message) => session.status = message,
            Err(e) => self.message = e,
        }
    }

    /// The row source the player shows, by name.
    fn shown_source(&self) -> Option<String> {
        let sheet = &self.built.as_ref()?.sheet;
        let mut sources: Vec<&str> = Vec::new();
        for frame in &sheet.frames {
            if !sources.contains(&frame.source.as_str()) {
                sources.push(&frame.source);
            }
        }
        sources
            .get(self.source.min(sources.len().saturating_sub(1)))
            .map(|name| name.to_string())
    }

    /// Ask for the animation's file; `extension` is the format to begin with.
    fn animation_dialog(&mut self, session: &mut Session, extension: &str) {
        let name = format!("{}-sprite.{extension}", session.active().name);
        let Some(path) = crate::state::dialog::pick_save(
            Some(tr!("Export sprite animation")),
            "GIF, WebP, PNG, MP4",
            &["gif", "webp", "png", "mp4", "webm"],
            &name,
        ) else {
            return;
        };
        match self.export_animation_to(&path) {
            Ok(message) => session.status = message,
            Err(e) => self.message = e,
        }
    }

    /// Write the player's row and direction as an animation; the format is
    /// the path's extension.
    pub(crate) fn export_animation_to(&self, path: &std::path::Path) -> Result<String, String> {
        if self.busy() {
            return Err(tr_mark!("Wait for the sheet to finish.").into());
        }
        let built = self.built.as_ref().ok_or(tr_mark!("No sheet yet."))?;
        let source = self.shown_source().ok_or(tr_mark!("No sheet yet."))?;
        let direction = self.direction.min(built.sheet.directions - 1);
        let animation = crate::sprite_anim::cut(&built.sheet, &source, direction, 1)?;
        let backdrop = match self.settings.background {
            [r, g, b, _] if !self.settings.transparent => [r, g, b],
            _ => [22, 24, 28],
        };
        crate::sprite_anim::write(&animation, path, backdrop)?;
        Ok(tr_fmt!(
            "Exported {0} frames of {1} to {2}.",
            animation.frames.len(),
            source,
            shown(path)
        ))
    }

    /// Write the shown sheet. Refused while a newer one builds.
    pub(crate) fn export_to(&self, path: &std::path::Path) -> Result<String, String> {
        if self.busy() {
            return Err(tr_mark!("Wait for the sheet to finish.").into());
        }
        let built = self.built.as_ref().ok_or(tr_mark!("No sheet yet."))?;
        let frames = built.sheet.frames.len();
        Ok(match built.sheet.write(path, self.metadata)? {
            Some(metadata) => tr_fmt!(
                "Exported {0} frames to {1} and {2}.",
                frames,
                shown(path),
                shown(&metadata)
            ),
            None => tr_fmt!("Exported {0} frames to {1}.", frames, shown(path)),
        })
    }
}

/// The sheet as the texture the panel draws. A sheet with a side over
/// `largest`, the GPU's limit, is thinned to every second pixel, or third,
/// and so on.
fn preview(sheet: &Sheet, largest: usize) -> egui::ColorImage {
    let (width, height) = (sheet.width as usize, sheet.height as usize);
    let step = width.max(height).div_ceil(largest.max(1)).max(1);
    let size = [width.div_ceil(step), height.div_ceil(step)];
    if step == 1 {
        return egui::ColorImage::from_rgba_unmultiplied(size, &sheet.rgba);
    }
    let mut thinned = Vec::with_capacity(size[0] * size[1] * 4);
    for row in sheet.rgba.chunks_exact(width * 4).step_by(step) {
        for pixel in row.chunks_exact(4).step_by(step) {
            thinned.extend_from_slice(pixel);
        }
    }
    egui::ColorImage::from_rgba_unmultiplied(size, &thinned)
}

#[cfg(test)]
#[path = "../../tests/sprite_studio.rs"]
mod tests;
