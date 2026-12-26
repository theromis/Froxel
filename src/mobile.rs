//! Phone and tablet layout.
//!
//! The viewport fills the screen. A top bar carries the document name and
//! the menu (the scene sheet: files, view, language). A bottom strip
//! carries the tool, the mode, the brush size, the colour, and undo, drawn
//! with Phosphor icons. Hover text, a long press on a phone, is the name.
//! The tool grid (icons, as on the desktop strip), the tool's own settings,
//! the palette, and the files open as sheets joined to that strip; names
//! inside the other sheets stay words. One finger edits, two orbit and pinch, three pan
//! (see `viewport`). A long-press on the color swatch, then a tap on a
//! voxel, copies that voxel's palette index. Desktop Alt-click does the
//! same without the long-press.
//!
//! Tablets dock the Inspector beside the model. Compact windows use a sheet
//! below the model or beside it in landscape.
//!
//! It is on for iOS and Android builds. `FROXEL_MOBILE_UI=1` turns it on for
//! a desktop build too, to try it with a mouse.

use std::path::{Path, PathBuf};

use egui::{Color32, RichText, Ui, Vec2};

use crate::icons::{self, glyph};
use crate::panels::workspace::Layout;
use crate::state::{Axis, EditorMode, RenderMode, Session, Tool, ToolMode, UiAction};
use crate::viewport::{self, ViewCache};

/// Smallest comfortable touch target, in points.
pub(crate) const TOUCH: f32 = 44.0;
const GAP: f32 = 4.0;
const UNDO_W: f32 = 56.0;
/// Use safe dimensions so split-screen windows and rotation follow the space
/// available to the editor, independent of the device name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Form {
    #[default]
    Phone,
    Landscape,
    Tablet,
}
impl Form {
    fn fit(size: Vec2) -> Self {
        if size.x >= 700. && size.y >= 560. {
            Self::Tablet
        } else if size.x >= 620. && size.x > size.y {
            Self::Landscape
        } else {
            Self::Phone
        }
    }
}

/// Secondary labels, the same quiet blue-gray as the desktop docks.
const DIM: Color32 = Color32::from_rgb(196, 206, 220);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Sheet {
    #[default]
    None,
    Tools,
    Options,
    Color,
    Scene,
    Inspector,
    /// Render mode's sun and sky.
    Light,
}

mod files;
#[cfg(any(target_arch = "wasm32", test))]
pub(crate) mod fit;
mod folders;
use files::FilePrompt;

use crate::state::NextDocument;

pub struct MobileUi {
    prompt: Option<FilePrompt>,
    /// The file of the browser whose deletion the next tap confirms.
    deleting: Option<PathBuf>,
    /// The folder the files are in.
    folders: folders::Folders,
    sheet: Sheet,
    form: Form,
    hide_inspector: bool,
    /// Object-mode axis buttons flip instead of rotating.
    flip: bool,
    /// A long-press already redid; the release must not undo as well.
    redo_held: bool,
    /// A long-press on the color swatch armed sampling; the release must not
    /// also open the palette.
    sample_held: bool,
    /// Last active slot copied into `recent`.
    tracked_slot: u8,
    recent: Vec<u8>,
    /// Last frame's viewport, so a press there can dismiss a sheet before
    /// this frame lays the panels out.
    viewport: egui::Rect,
}

impl Default for MobileUi {
    fn default() -> Self {
        Self {
            prompt: None,
            deleting: None,
            folders: folders::Folders::default(),
            sheet: Sheet::None,
            form: Form::Phone,
            hide_inspector: false,
            flip: false,
            redo_held: false,
            sample_held: false,
            tracked_slot: 0,
            recent: Vec::new(),
            viewport: egui::Rect::NOTHING,
        }
    }
}

impl MobileUi {
    /// Draw the open question about files, over either layout.
    pub(crate) fn show_prompt(&mut self, ctx: &egui::Context, session: &mut Session) {
        files::take_request(session, self);
        files::show(ctx, session, self);
    }

    /// A question is open: keys belong to it.
    pub(crate) fn asking(&self) -> bool {
        self.prompt.is_some()
    }

    pub(crate) fn open_library_copy(
        &mut self,
        session: &mut Session,
        name: String,
        bytes: Vec<u8>,
    ) {
        files::request(session, self, NextDocument::Library(name, bytes));
    }

    fn inspecting(&self) -> bool {
        if self.form == Form::Tablet {
            !self.hide_inspector
        } else {
            self.sheet == Sheet::Inspector
        }
    }
    fn toggle_inspector(&mut self) {
        if self.form == Form::Tablet {
            self.hide_inspector = !self.hide_inspector;
        } else if self.inspecting() {
            self.sheet = Sheet::None;
        } else {
            self.sheet = Sheet::Inspector;
        }
    }
    /// Phone controls that `activate_ui` cannot run: the sheets, undo, and
    /// object rotate or flip. Returns false when the id belongs to a session
    /// action such as mode or editor.
    pub fn activate(&mut self, id: &str, session: &mut Session) -> bool {
        if id == "mobile.inspector" {
            self.toggle_inspector();
            return true;
        }
        if id == "mobile.scene" {
            self.sheet = if self.sheet == Sheet::Scene {
                Sheet::None
            } else {
                Sheet::Scene
            };
            return true;
        }
        if id == "mobile.tool" {
            self.sheet = tool_tap(self.sheet);
            return true;
        }
        if id == "mobile.color" {
            self.sheet = if self.sheet == Sheet::Color {
                Sheet::None
            } else {
                Sheet::Color
            };
            return true;
        }
        if id == "mobile.light" {
            self.sheet = light_tap(self.sheet);
            return true;
        }
        if id == "mobile.undo" {
            session.undo();
            return true;
        }
        if id == "mobile.denoise" {
            cycle_denoise(session, crate::denoise::loaded().unwrap_or(true));
            return true;
        }
        if id == "mobile.flip" {
            self.flip = !self.flip;
            return true;
        }
        if let Some(axis) = axis_of(id) {
            if self.flip {
                session.flip_object(axis);
            } else {
                session.rotate_object(axis, false);
            }
            return true;
        }
        if let Some(slug) = id.strip_prefix("mobile.tools.") {
            if let Some(tool) = Tool::ALL.into_iter().find(|tool| tool.id() == slug) {
                let (next, sheet) = pick_tool(session.tool, tool);
                session.tool = next;
                self.sheet = sheet;
                return true;
            }
        }
        if let Some(slot) = id.strip_prefix("mobile.palette.") {
            if let Ok(slot) = slot.parse::<u8>() {
                if slot != 0 {
                    session.active_slot = slot;
                    remember_slot(&mut self.recent, slot);
                    self.sheet = Sheet::None;
                }
                return true;
            }
        }
        false
    }
}

/// This layout is drawn, not the desktop's. In a browser it follows the
/// window and what points at it.
pub fn active() -> bool {
    #[cfg(target_arch = "wasm32")]
    return fit::phone();
    #[cfg(not(target_arch = "wasm32"))]
    return cfg!(any(target_os = "ios", target_os = "android"))
        || std::env::var_os("FROXEL_MOBILE_UI").is_some();
}

/// Only fingers point at the window, and it has no keyboard. A narrow
/// browser window on a computer has the phone's layout and both.
pub fn touch_only() -> bool {
    #[cfg(target_arch = "wasm32")]
    return !crate::web::fine_pointer();
    #[cfg(not(target_arch = "wasm32"))]
    active()
}

/// Draws the whole frame and returns the viewport's rectangle.
pub fn show(
    ui: &mut Ui,
    render_state: Option<&crate::egui_wgpu::RenderState>,
    session: &mut Session,
    cache: &mut ViewCache,
    mobile: &mut MobileUi,
) -> egui::Rect {
    let ctx = ui.ctx().clone();
    if mobile.tracked_slot != session.active_slot {
        if session.active_slot != 0 {
            remember_slot(&mut mobile.recent, session.active_slot);
        }
        mobile.tracked_slot = session.active_slot;
    }

    let full = ctx.viewport_rect();
    let safe = ctx.content_rect();
    let form = Form::fit(safe.size());
    if form != mobile.form {
        mobile.form = form;
        mobile.viewport = egui::Rect::NOTHING;
        if form == Form::Tablet && mobile.sheet == Sheet::Inspector {
            mobile.sheet = Sheet::None;
            mobile.hide_inspector = false;
        }
    }
    dismiss_on_press(&ctx, mobile);
    let tablet = form == Form::Tablet;
    // Leave room for the tool rail, active color, and all 32 palette columns.
    let side_width = (safe.width() * 0.30).clamp(308., 360.);
    let wide = tablet && safe.width() - side_width >= 716. && safe.height() >= 680.;
    let mut layout = Layout::load(&ctx);
    if wide && matches!(mobile.sheet, Sheet::Tools | Sheet::Options | Sheet::Color) {
        mobile.sheet = Sheet::None;
    }
    if session.render_mode != RenderMode::Render && mobile.sheet == Sheet::Light {
        mobile.sheet = Sheet::None;
    }
    let top_inset = (safe.min.y - full.min.y).max(0.0);
    let bottom_inset = (full.max.y - safe.max.y).max(0.0);
    let side = (safe.min.x - full.min.x)
        .max(full.max.x - safe.max.x)
        .max(0.0);
    let window = ui.visuals().window_fill;
    let panel = ui.visuals().panel_fill;
    let edge = 8.0_f32.max(side);

    egui::Panel::top("mobile_top")
        .resizable(false)
        .show_separator_line(false)
        .frame(fill_frame(window, pad(edge, edge, top_inset + 4.0, 6.0)))
        .show(ui, |ui| title_bar(ui, session, mobile, &mut layout));

    egui::Panel::bottom("mobile_strip")
        .resizable(false)
        .show_separator_line(false)
        .frame(fill_frame(window, pad(edge, edge, 6.0, bottom_inset + 6.0)))
        .show(ui, |ui| strip(ui, session, mobile, wide));

    if form == Form::Landscape && mobile.sheet != Sheet::None || tablet && mobile.inspecting() {
        egui::Panel::right("mobile-side")
            .resizable(false)
            .exact_size(side_width)
            .frame(fill_frame(panel, pad(6., edge, 4., 4.)))
            .show(ui, |ui| {
                if tablet || mobile.inspecting() {
                    layout.touch_inspector(ui, session, tablet);
                } else {
                    sheet(ui, session, mobile, ui.available_height());
                }
            });
    }
    if mobile.sheet != Sheet::None && form != Form::Landscape {
        let fraction = if mobile.sheet == Sheet::Inspector {
            0.53
        } else {
            0.46
        };
        let max_h = (safe.height() * fraction)
            .min(440.)
            .min((ui.available_height() - 120.).max(60.));
        // A bottom panel remembers last frame's height. A scroll area inside
        // it then shrinks to that, so the sheet stays one row forever.
        // The height is fixed up front instead.
        egui::Panel::bottom("mobile_sheet")
            .resizable(false)
            .exact_size(sheet_height(mobile.sheet, max_h))
            .show_separator_line(false)
            .frame(fill_frame(panel, pad(edge, edge, 8.0, 4.0)))
            .show(ui, |ui| {
                if mobile.sheet == Sheet::Inspector {
                    layout.touch_inspector(ui, session, false)
                } else {
                    sheet(ui, session, mobile, max_h)
                }
            });
    }

    layout.store(&ctx);
    if wide && mobile.sheet == Sheet::None && session.render_mode != RenderMode::Render {
        let frame = crate::panels::side_frame(ui.style());
        egui::Panel::left("tools")
            .resizable(false)
            .exact_size(crate::panels::STRIP_WIDTH)
            .frame(frame)
            .show(ui, |ui| crate::panels::strip(ui, session));
        crate::panels::around_viewport(ui, session);
    }

    let mut rect = egui::Rect::NOTHING;
    egui::CentralPanel::default()
        .frame(egui::Frame::new())
        .show(ui, |ui| {
            let area = ui.available_rect_before_wrap();
            let chips = chip_rects(area);
            let block: &[egui::Rect] = if wide { &[] } else { &chips };
            rect = viewport::show(&ctx, ui, render_state, session, cache, false, block);
            if !wide {
                paint_chips(ui, session, chips);
            }
        });
    mobile.viewport = rect;
    rect
}

fn dismiss_on_press(ctx: &egui::Context, mobile: &mut MobileUi) {
    let pos = ctx.input(|input| {
        if input.pointer.primary_pressed() {
            input.pointer.interact_pos().or(input.pointer.hover_pos())
        } else {
            None
        }
    });
    let Some(at) = pos else {
        return;
    };
    if dismisses(mobile.viewport, at, ctx.layer_id_at(at)) {
        mobile.sheet = Sheet::None;
    }
}

/// Whether a press at `at` closes the open sheet: it lands on the viewport
/// itself, not on a popup drawn over it. A sheet's drop-down list (the
/// Language choice) opens above the sheet, over the viewport; a press on
/// one of its items closed the sheet before the list saw the click, so the
/// choice was lost.
fn dismisses(viewport: egui::Rect, at: egui::Pos2, layer: Option<egui::LayerId>) -> bool {
    viewport.contains(at) && layer.is_none_or(|layer| layer.order == egui::Order::Background)
}

/// Keep a full-screen page (the library, the Sprite Studio, the recovery
/// list) out of the notch, the status bar, and the home indicator: empty
/// panels in the window colour cover the screen outside the safe area, and
/// the page's own panels take what is left.
pub(crate) fn reserve_safe_area(ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let full = ctx.viewport_rect();
    let safe = ctx.content_rect();
    let fill = ui.visuals().window_fill;
    let insets = [
        ("safe_top", (safe.min.y - full.min.y).max(0.0)),
        ("safe_bottom", (full.max.y - safe.max.y).max(0.0)),
        ("safe_left", (safe.min.x - full.min.x).max(0.0)),
        ("safe_right", (full.max.x - safe.max.x).max(0.0)),
    ];
    for (id, size) in insets {
        if size <= 0.0 {
            continue;
        }
        let panel = match id {
            "safe_top" => egui::Panel::top(id),
            "safe_bottom" => egui::Panel::bottom(id),
            "safe_left" => egui::Panel::left(id),
            _ => egui::Panel::right(id),
        };
        panel
            .resizable(false)
            .show_separator_line(false)
            .exact_size(size)
            .frame(egui::Frame::new().fill(fill))
            .show(ui, |_| {});
    }
}

fn fill_frame(fill: Color32, margin: egui::Margin) -> egui::Frame {
    egui::Frame::new().fill(fill).inner_margin(margin)
}

fn pad(left: f32, right: f32, top: f32, bottom: f32) -> egui::Margin {
    egui::Margin {
        left: px(left),
        right: px(right),
        top: px(top),
        bottom: px(bottom),
    }
}

fn px(value: f32) -> i8 {
    value.round().clamp(0.0, 120.0) as i8
}

fn title_bar(ui: &mut Ui, session: &mut Session, mobile: &mut MobileUi, layout: &mut Layout) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let scene = mobile.sheet == Sheet::Scene;
        // The menu: files, the scene, the view, and the language, so a
        // menu icon rather than a folder.
        let size = Vec2::splat(TOUCH);
        let label = tr_mark!("Scene");
        let response = ui
            .add_sized(size, egui::Button::new("").min_size(size).selected(scene))
            .on_hover_text(crate::i18n::tr(label));
        icons::paint_menu(ui, &response, scene);
        session.note_ui("mobile.scene", label, response.rect, UiAction::None);
        if response.clicked() {
            mobile.sheet = if scene { Sheet::None } else { Sheet::Scene };
        }
        let tablet = mobile.form == Form::Tablet;
        let reserve = TOUCH + ui.spacing().item_spacing.x;
        let remaining = (ui.available_width() - reserve).max(0.);
        let show_name = !tablet || remaining >= 800.;
        let spaces = if tablet {
            if show_name {
                remaining - 180.
            } else {
                remaining
            }
        } else {
            (remaining * 0.55).min(160.)
        };
        let changed = ui
            .allocate_ui_with_layout(
                Vec2::new(spaces, TOUCH),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                    layout.touch_spaces(ui, session, tablet)
                },
            )
            .inner;
        if changed {
            mobile.sheet = Sheet::None;
            if tablet {
                mobile.hide_inspector = false;
            }
        }
        if show_name {
            ui.add_sized(
                [(ui.available_width() - reserve).max(1.), TOUCH],
                egui::Label::new(RichText::new(session.document_name()).strong()).truncate(),
            );
        }
        let response = icons::sized(
            ui,
            glyph::TEXTURE,
            tr!("Inspector"),
            mobile.inspecting(),
            TOUCH,
        );
        session.note_ui(
            "mobile.inspector",
            "Inspector",
            response.rect,
            UiAction::None,
        );
        if response.clicked() {
            mobile.toggle_inspector();
        }
    });
    if !session.status.is_empty() {
        ui.add(
            egui::Label::new(
                RichText::new(crate::i18n::tr_status(&session.status))
                    .small()
                    .color(DIM),
            )
            .truncate(),
        );
    }
}

fn strip(ui: &mut Ui, session: &mut Session, mobile: &mut MobileUi, wide: bool) {
    ui.set_min_height(TOUCH);
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing = Vec2::new(GAP, 0.0);
        if wide {
            editor_icons(ui, session, Vec2::splat(TOUCH));
            render_icons(ui, session, Vec2::splat(TOUCH));
        }
        if session.render_mode == RenderMode::Render {
            samples_save(ui, session, mobile);
        } else if session.editor_mode == EditorMode::Object {
            axes(ui, session, mobile);
            undo_button(ui, session, mobile);
        } else {
            if !wide {
                model_tools(ui, session, mobile);
            } else {
                let spare = (ui.available_width() - UNDO_W - GAP).max(0.0);
                ui.add_space(spare);
            }
            undo_button(ui, session, mobile);
        }
    });
}

fn model_tools(ui: &mut Ui, session: &mut Session, mobile: &mut MobileUi) {
    let fitted = model_strip((ui.available_width() - 2.0).max(0.0));
    // `fitted.undo` is the width the caller still has to spend on Undo.
    let _reserved = fitted.undo;
    let tool = session.tool;
    let open = matches!(mobile.sheet, Sheet::Tools | Sheet::Options);
    let size = Vec2::new(fitted.tool, TOUCH);
    let response = ui
        .add_sized(size, egui::Button::new("").min_size(size).selected(open))
        .on_hover_text(crate::i18n::tr(tool.name()));
    icons::paint_tool(ui, &response, tool, open);
    session.note_ui(
        "mobile.tool",
        tool.name(),
        response.rect,
        UiAction::Tool(tool),
    );
    if response.clicked() {
        mobile.sheet = tool_tap(mobile.sheet);
    }
    mode_segment(ui, fitted.modes, session);
    if let Some(width) = fitted.size {
        let mut size = session.brush_size;
        stepper(ui, width, &mut size, 1, 63, |_| 1);
        session.brush_size = size;
    }
    color_button(ui, fitted.swatch, session, mobile);
}

fn mode_segment(ui: &mut Ui, width: f32, session: &mut Session) {
    fit(ui, width, |ui| {
        ui.style_mut().spacing.button_padding = egui::vec2(2.0, 2.0);
        let each = (width - GAP * 2.0) / 3.0;
        for mode in ToolMode::ALL {
            crate::panels::mode_button(ui, session, mode, Vec2::new(each, TOUCH), "mobile.mode");
        }
    });
}

fn axes(ui: &mut Ui, session: &mut Session, mobile: &mut MobileUi) {
    let width = ui.available_width();
    let each = ((width - UNDO_W - GAP * 4.0) / 4.0).max(1.0);
    let size = Vec2::new(each, TOUCH);
    let flip = mobile.flip;
    for (id, label, axis) in [
        ("mobile.axis.x", "X", Axis::X),
        ("mobile.axis.y", "Y", Axis::Y),
        ("mobile.axis.z", "Z", Axis::Z),
    ] {
        let glyph = match axis {
            Axis::X => glyph::SWAP_H,
            Axis::Y => glyph::SWAP_V,
            Axis::Z => glyph::OUT,
        };
        if icon_button(ui, session, (id, label), UiAction::None, false, size, glyph).clicked() {
            if flip {
                session.flip_object(axis);
            } else {
                session.rotate_object(axis, false);
            }
        }
    }
    if icon_button(
        ui,
        session,
        ("mobile.flip", tr_mark!("Flip")),
        UiAction::None,
        flip,
        size,
        glyph::FLIP,
    )
    .clicked()
    {
        mobile.flip = !mobile.flip;
    }
}

fn samples_save(ui: &mut Ui, session: &mut Session, mobile: &mut MobileUi) {
    let width = ui.available_width();
    let save = TOUCH;
    // The Denoise button's two lines are longer in some languages.
    let oidn = crate::denoise::loaded().unwrap_or(true);
    let text = denoise_text(session, oidn);
    let padding = ui.spacing().button_padding.x * 2.0;
    let denoise = egui::WidgetText::from(text)
        .into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Button,
        )
        .size()
        .x
        .ceil()
        .max(76.0 - padding)
        + padding;
    let label = width >= 500.0;
    let label_w = if label { 72.0 } else { 0.0 };
    let gaps = GAP * if label { 4.0 } else { 3.0 };
    let step_w = (width - save - TOUCH - denoise - label_w - gaps).clamp(1.0, 180.0);
    if label {
        ui.add_sized([label_w, TOUCH], egui::Label::new(tr!("Samples")));
    }
    let mut samples = session.max_samples;
    stepper(ui, step_w, &mut samples, 16, 8192, |value| {
        if value >= 1024 {
            256
        } else if value >= 256 {
            64
        } else {
            16
        }
    });
    session.max_samples = samples;
    let open = mobile.sheet == Sheet::Light;
    let size = Vec2::splat(TOUCH);
    let response = ui
        .add_sized(size, egui::Button::new("").min_size(size).selected(open))
        .on_hover_text(tr!("Sun"));
    icons::paint_sun(ui, &response, open);
    session.note_ui("mobile.light", "Sun", response.rect, UiAction::None);
    if response.clicked() {
        mobile.sheet = light_tap(mobile.sheet);
    }
    denoise_button(ui, session, denoise);
    if icons::sized(ui, icons::glyph::DOWNLOAD, tr!("Save Render"), false, TOUCH).clicked() {
        session.save_render();
    }
}

fn light_tap(sheet: Sheet) -> Sheet {
    if sheet == Sheet::Light {
        Sheet::None
    } else {
        Sheet::Light
    }
}

/// The render strip's denoiser: a tap steps Off, Fast, High (Open Image
/// Denoise's quality, `cycle_denoise`), or Off and the edge filter when OIDN
/// did not load. The finished frame is denoised once, so on a phone CPU Fast
/// halves the wait after the last sample.
fn denoise_button(ui: &mut Ui, session: &mut Session, width: f32) {
    // Never waits for the library (main.rs preloads it): while it loads,
    // the button steps as if it were there.
    let oidn = crate::denoise::loaded().unwrap_or(true);
    let text = denoise_text(session, oidn);
    let response = ui
        .scope(|ui| {
            // Two lines: the strip truncates to one otherwise.
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            ui.add_sized(
                [width, TOUCH],
                egui::Button::new(text).selected(session.denoise),
            )
        })
        .inner
        .on_hover_text(tr!(
            "Tap: off, Fast, High (Open Image Denoise's quality); Fast takes about half the time"
        ));
    session.note_ui("mobile.denoise", "Denoise", response.rect, UiAction::None);
    if response.clicked() {
        cycle_denoise(session, oidn);
    }
}

fn denoise_text(session: &Session, oidn: bool) -> RichText {
    let state = denoise_label(session.denoise, session.denoise_quality, oidn);
    RichText::new(trf!("Denoise\n{0}", state)).size(12.0)
}

fn denoise_label(denoise: bool, quality: crate::denoise::Quality, oidn: bool) -> &'static str {
    match (denoise, oidn) {
        (false, _) => tr!("Off"),
        (true, false) => tr!("Filter"),
        (true, true) => quality.label(),
    }
}

/// The next denoiser setting of the render strip: Off, Fast, High, Off with
/// Open Image Denoise (Balanced is High on a phone's CPU), Off and the edge
/// filter without it. The denoiser itself stays Auto.
fn cycle_denoise(session: &mut Session, oidn: bool) {
    use crate::denoise::{Denoiser, Quality};
    session.denoiser = Denoiser::Auto;
    if !oidn {
        session.denoise = !session.denoise;
        return;
    }
    (session.denoise, session.denoise_quality) = match (session.denoise, session.denoise_quality) {
        (false, _) => (true, Quality::Fast),
        (true, Quality::Fast) => (true, Quality::High),
        (true, _) => (false, session.denoise_quality),
    };
}

fn stepper(
    ui: &mut Ui,
    width: f32,
    value: &mut i32,
    min: i32,
    max: i32,
    step: impl Fn(i32) -> i32,
) {
    fit(ui, width, |ui| {
        let button = if width >= 116.0 { 40.0 } else { 32.0 };
        let number = (width - button * 2.0 - GAP * 2.0).max(28.0);
        if ui
            .add_sized([button, TOUCH], egui::Button::new("−"))
            .clicked()
        {
            *value = (*value - step(*value)).max(min);
        }
        ui.add_sized(
            [number, TOUCH],
            egui::Label::new(RichText::new(value.to_string()).monospace()),
        );
        if ui
            .add_sized([button, TOUCH], egui::Button::new("+"))
            .clicked()
        {
            *value = (*value + step(*value)).min(max);
        }
    });
}

fn fit(ui: &mut Ui, width: f32, body: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(
        Vec2::new(width, TOUCH),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_size(Vec2::new(width, TOUCH));
            ui.spacing_mut().item_spacing.x = GAP;
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            body(ui);
        },
    );
}

fn color_button(ui: &mut Ui, width: f32, session: &mut Session, mobile: &mut MobileUi) {
    let [r, g, b, _] = session.palette[session.active_slot as usize];
    let open = mobile.sheet == Sheet::Color;
    let armed = session.sample_armed;
    let swatch = egui::Button::new("")
        .fill(Color32::from_rgb(r, g, b))
        .stroke(if armed {
            egui::Stroke::new(3.0, Color32::WHITE)
        } else {
            egui::Stroke::NONE
        })
        .selected(open && !armed);
    let tip = if armed {
        tr!("Tap a voxel, or tap here to cancel")
    } else {
        tr!("Color. Long-press, then tap a voxel to pick its color")
    };
    let response = ui.add_sized([width, TOUCH], swatch).on_hover_text(tip);
    session.note_ui(
        "mobile.color",
        "Color",
        response.rect,
        UiAction::Palette(session.active_slot),
    );
    if response.long_touched() && !mobile.sample_held {
        session.sample_armed = true;
        mobile.sample_held = true;
        mobile.sheet = Sheet::None;
        session.status = tr_mark!("Tap a voxel to pick its color.").into();
    }
    if response.clicked() && !mobile.sample_held {
        if session.sample_armed {
            session.sample_armed = false;
            session.status.clear();
        } else {
            mobile.sheet = if open { Sheet::None } else { Sheet::Color };
        }
    }
    if !ui.input(|input| input.pointer.any_down()) {
        mobile.sample_held = false;
    }
}

fn undo_button(ui: &mut Ui, session: &mut Session, mobile: &mut MobileUi) {
    let response = icon_button(
        ui,
        session,
        ("mobile.undo", tr_mark!("Undo")),
        UiAction::None,
        false,
        Vec2::new(UNDO_W, TOUCH),
        glyph::UNDO,
    )
    .on_hover_text(tr!("Long-press to redo"));
    if response.long_touched() && !mobile.redo_held {
        session.redo();
        mobile.redo_held = true;
    }
    if response.clicked() && !mobile.redo_held {
        session.undo();
    }
    if !ui.input(|input| input.pointer.any_down()) {
        mobile.redo_held = false;
    }
}

fn touch(text: &str, on: bool) -> egui::Button<'_> {
    egui::Button::new(text)
        .selected(on)
        .min_size(Vec2::new(TOUCH, TOUCH))
}

fn sheet(ui: &mut Ui, session: &mut Session, mobile: &mut MobileUi, max_h: f32) {
    ui.set_min_width(ui.available_width());
    match mobile.sheet {
        Sheet::Tools => tools_sheet(ui, session, mobile, max_h),
        Sheet::Options => options_sheet(ui, session, max_h),
        Sheet::Color => color_sheet(ui, session, mobile, max_h),
        Sheet::Scene => scene_sheet(ui, session, mobile, max_h),
        Sheet::Light => light_sheet(ui, session),
        Sheet::None | Sheet::Inspector => {}
    }
}

fn sheet_height(sheet: Sheet, max_h: f32) -> f32 {
    // Fourteen tools in rows of five or more square buttons.
    let tools = 3.0 * (TOUCH + 8.0 + GAP) + 24.0;
    match sheet {
        Sheet::Tools => tools.min(max_h),
        Sheet::Options => 300.0_f32.min(max_h),
        Sheet::Light => 224.0_f32.min(max_h),
        Sheet::Color | Sheet::Scene | Sheet::Inspector => max_h,
        Sheet::None => 0.0,
    }
}

fn scrolling(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .max_height(ui.available_height())
        .show(ui, body);
}

fn tools_sheet(ui: &mut Ui, session: &mut Session, mobile: &mut MobileUi, _max_h: f32) {
    scrolling(ui, |ui| {
        // The desktop strip's buttons, larger; a long press shows the name.
        let side = TOUCH + 8.0;
        let columns = (((ui.available_width() + GAP) / (side + GAP)).floor() as usize).max(1);
        egui::Grid::new("mobile_tools")
            .spacing(Vec2::splat(GAP))
            .show(ui, |ui| {
                for (index, tool) in Tool::ALL.into_iter().enumerate() {
                    let on = session.tool == tool;
                    let response = crate::panels::tool_button(
                        ui,
                        session,
                        tool,
                        Vec2::splat(side),
                        on,
                        "mobile.tools",
                    );
                    if response.clicked() {
                        let (next, sheet) = pick_tool(session.tool, tool);
                        session.tool = next;
                        mobile.sheet = sheet;
                    }
                    if index % columns == columns - 1 {
                        ui.end_row();
                    }
                }
            });
    });
}

/// The tool's settings: the desktop tool options panel, with touch-sized
/// controls.
fn options_sheet(ui: &mut Ui, session: &mut Session, _max_h: f32) {
    scrolling(ui, |ui| {
        let spacing = ui.spacing_mut();
        spacing.interact_size.y = TOUCH;
        spacing.item_spacing = Vec2::splat(6.0);
        spacing.button_padding = egui::vec2(10.0, 8.0);
        crate::panels::tool_options(ui, session);
    });
}

/// The sun's strength and direction and the sky's strength: the Light
/// section's own sliders, with touch-sized controls.
fn light_sheet(ui: &mut Ui, session: &mut Session) {
    scrolling(ui, |ui| {
        let width = ui.available_width();
        let spacing = ui.spacing_mut();
        spacing.interact_size.y = TOUCH;
        spacing.item_spacing = Vec2::new(6.0, 0.0);
        // The label, the value, and the gaps take the rest of the row.
        spacing.slider_width = (width - 168.0).max(80.0);
        crate::panels::phone_light(ui, session);
    });
}

fn caption(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).small().color(DIM));
}

fn color_sheet(ui: &mut Ui, session: &mut Session, mobile: &mut MobileUi, _max_h: f32) {
    if mobile.recent.is_empty() && session.active_slot != 0 {
        remember_slot(&mut mobile.recent, session.active_slot);
    }
    // The desktop's active colour: its picker and hex field.
    crate::panels::active_color(ui, session);
    let cell = palette_cell(ui.available_width());
    if !mobile.recent.is_empty() {
        caption(ui, tr!("Recent"));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(6.0);
            for slot in mobile.recent.clone() {
                swatch(ui, session, mobile, slot, cell);
            }
        });
    }
    caption(ui, tr!("Palette"));
    scrolling(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(6.0);
        let cell = palette_cell(ui.available_width());
        egui::Grid::new("mobile_palette")
            .spacing(Vec2::splat(6.0))
            .show(ui, |ui| {
                // Slot 0 is empty space in .vox, so the grid starts at 1.
                for slot in 1..=255u8 {
                    swatch(ui, session, mobile, slot, cell);
                    if slot % 8 == 0 {
                        ui.end_row();
                    }
                }
            });
    });
}

fn swatch(ui: &mut Ui, session: &mut Session, mobile: &mut MobileUi, slot: u8, cell: f32) {
    let [r, g, b, _] = session.palette[slot as usize];
    let selected = session.active_slot == slot;
    let button = egui::Button::new("")
        .fill(Color32::from_rgb(r, g, b))
        .stroke(if selected {
            egui::Stroke::new(3.0, Color32::WHITE)
        } else {
            egui::Stroke::NONE
        });
    let response = ui
        .add_sized([cell, cell], button)
        .on_hover_text(tr!("Color"));
    session.note_ui(
        &format!("mobile.palette.{slot}"),
        &format!("Color {slot}"),
        response.rect,
        UiAction::Palette(slot),
    );
    if response.clicked() {
        session.active_slot = slot;
        remember_slot(&mut mobile.recent, slot);
        mobile.sheet = Sheet::None;
    }
}

fn scene_sheet(ui: &mut Ui, session: &mut Session, mobile: &mut MobileUi, _max_h: f32) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(GAP);
        if icons::sized(ui, icons::glyph::FILE_PLUS, tr!("New"), false, TOUCH).clicked() {
            files::request(session, mobile, NextDocument::New);
        }
        if session.asks_in_window
            && icons::sized(ui, icons::glyph::FOLDER_OPEN, tr!("Open…"), false, TOUCH).clicked()
        {
            session.open_dialog();
        }
        if icons::sized(ui, icons::glyph::SAVE, tr!("Save"), false, TOUCH).clicked() {
            files::save(session, mobile, None);
        }
        if ui.add(touch(tr!("Save As…"), false)).clicked() {
            files::ask_name(session, mobile, None);
        }
        if session.asks_in_window
            && icons::sized(ui, icons::glyph::DOWNLOAD, tr!("Download"), false, TOUCH).clicked()
        {
            session.download();
        }
        if icons::sized(ui, icons::glyph::LIBRARY, tr!("Library"), false, TOUCH).clicked() {
            session.library_open = true;
            mobile.sheet = Sheet::None;
        }
    });
    scrolling(ui, |ui| {
        mobile.folders.start();
        let folder = match session.asks_in_window {
            true => Some(documents()),
            false => mobile.folders.open().map(Path::to_path_buf),
        };
        let saved = folder.map(|dir| vox_files(&dir)).unwrap_or_default();
        if !session.asks_in_window || !saved.is_empty() {
            caption(ui, tr!("Your files"));
        }
        if !session.asks_in_window {
            mobile.folders.show(ui, false);
        }
        for path in saved {
            if files::file_row(ui, session, &path, &mut mobile.deleting) {
                files::request(session, mobile, NextDocument::Open(path));
            }
        }
        caption(ui, tr!("Objects"));
        for index in 0..session.objects.len() {
            object_row(ui, session, index);
        }
        caption(ui, crate::i18n::tr(crate::menu::LANGUAGE));
        language_row(ui);
    });
}

/// The phone's Language choice, as the desktop Language menu offers it:
/// the system's language or one by its own name.
fn language_row(ui: &mut Ui) {
    let items = crate::menu::language_items();
    let shown = items
        .iter()
        .find(|(_, _, chosen)| *chosen)
        .map(|(_, name, _)| name.clone())
        .unwrap_or_default();
    let mut picked = None;
    egui::ComboBox::from_id_salt("mobile.language")
        .selected_text(shown)
        .height(f32::INFINITY)
        .show_ui(ui, |ui| {
            for (code, name, chosen) in &items {
                if ui
                    .add_sized(
                        [200.0, TOUCH],
                        egui::Button::selectable(*chosen, name.as_str()),
                    )
                    .clicked()
                {
                    picked = Some(*code);
                }
            }
        });
    if let Some(code) = picked {
        crate::i18n::choose(code);
    }
}

fn object_row(ui: &mut Ui, session: &mut Session, index: usize) {
    let hidden = session.objects[index].hidden;
    let name = session.objects[index].name.clone();
    let selected = index == session.selected;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        let (eye, eye_name) = if hidden {
            (icons::glyph::EYE_SLASH, tr!("Show"))
        } else {
            (icons::glyph::EYE, tr!("Hide"))
        };
        if icons::sized(ui, eye, eye_name, false, TOUCH).clicked() {
            if let Err(err) = session.set_object(index, None, None, Some(!hidden)) {
                session.status = err;
            }
        }
        let text = if hidden {
            RichText::new(name).color(DIM)
        } else if selected {
            RichText::new(name).strong()
        } else {
            RichText::new(name)
        };
        if ui
            .add_sized(
                [ui.available_width(), TOUCH],
                egui::Button::new(text).selected(selected),
            )
            .clicked()
        {
            session.select_object(index);
        }
    });
}

fn chip_rects(viewport: egui::Rect) -> [egui::Rect; 2] {
    let width = ((viewport.width() - 24.0) / 2.0).clamp(1.0, 176.0);
    let size = Vec2::new(width, 52.0);
    let y = viewport.top() + 8.0;
    let left = egui::Rect::from_min_size(egui::pos2(viewport.left() + 8.0, y), size);
    let right = egui::Rect::from_min_size(egui::pos2(viewport.right() - 8.0 - width, y), size);
    [left, right]
}

fn paint_chips(ui: &mut Ui, session: &mut Session, chips: [egui::Rect; 2]) {
    chip_frame(ui, chips[0], |ui| {
        let each = ((ui.available_width() - 2.0) / 2.0).max(1.0);
        ui.horizontal(|ui| editor_icons(ui, session, Vec2::new(each, TOUCH)));
    });
    chip_frame(ui, chips[1], |ui| {
        let each = ((ui.available_width() - 2.0) / 2.0).max(1.0);
        ui.horizontal(|ui| render_icons(ui, session, Vec2::new(each, TOUCH)));
    });
}

fn chip_frame(ui: &mut Ui, rect: egui::Rect, body: impl FnOnce(&mut Ui)) {
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        let fill = ui.visuals().extreme_bg_color;
        let stroke = ui.visuals().widgets.inactive.bg_stroke.color;
        egui::Frame::new()
            .fill(fill)
            .stroke(egui::Stroke::new(1.0, stroke))
            .corner_radius(egui::CornerRadius::same(6))
            .inner_margin(egui::Margin::same(4))
            .show(ui, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                ui.spacing_mut().item_spacing.x = 2.0;
                body(ui);
            });
    });
}

struct ModelStrip {
    tool: f32,
    modes: f32,
    size: Option<f32>,
    swatch: f32,
    undo: f32,
}

fn model_strip(width: f32) -> ModelStrip {
    let swatch = 44.0;
    let undo = UNDO_W;
    let size = if width >= 520.0 { Some(116.0) } else { None };
    let gaps = GAP * if size.is_some() { 4.0 } else { 3.0 };
    let rest = (width - gaps - swatch - undo - size.unwrap_or(0.0)).max(0.0);
    // Three mode targets share the wider part of the strip.
    let mut modes = 186.0_f32.min(rest * 0.72);
    let mut tool = rest - modes;
    if tool < 76.0 {
        tool = 76.0_f32.min(rest);
        modes = (rest - tool).max(0.0);
    }
    ModelStrip {
        tool,
        modes,
        size,
        swatch,
        undo,
    }
}

fn icon_button(
    ui: &mut Ui,
    session: &mut Session,
    (id, label): (&str, &str),
    action: UiAction,
    selected: bool,
    size: Vec2,
    glyph: char,
) -> egui::Response {
    let response = ui
        .add_sized(
            size,
            egui::Button::new("").min_size(size).selected(selected),
        )
        .on_hover_text(crate::i18n::tr(label));
    icons::paint(ui, &response, glyph, selected);
    session.note_ui(id, label, response.rect, action);
    response
}

/// The Model and Object switch of the desktop viewport, as icons.
fn editor_icons(ui: &mut Ui, session: &mut Session, size: Vec2) {
    for mode in EditorMode::ALL {
        let on = session.editor_mode == mode;
        let id = format!("mobile.editor.{}", mode.id());
        let action = UiAction::Editor(mode);
        if icon_button(
            ui,
            session,
            (&id, mode.name()),
            action,
            on,
            size,
            icons::editor(mode),
        )
        .clicked()
        {
            session.editor_mode = mode;
        }
    }
}

/// The Edit and Render switch of the desktop viewport, as icons.
fn render_icons(ui: &mut Ui, session: &mut Session, size: Vec2) {
    for mode in RenderMode::ALL {
        let on = session.render_mode == mode;
        let id = format!("mobile.render.{}", mode.id());
        let action = UiAction::Render(mode);
        if icon_button(
            ui,
            session,
            (&id, mode.name()),
            action,
            on,
            size,
            icons::render(mode),
        )
        .clicked()
        {
            session.render_mode = mode;
        }
    }
}

fn axis_of(id: &str) -> Option<Axis> {
    match id {
        "mobile.axis.x" => Some(Axis::X),
        "mobile.axis.y" => Some(Axis::Y),
        "mobile.axis.z" => Some(Axis::Z),
        _ => None,
    }
}

fn palette_cell(width: f32) -> f32 {
    ((width - 6.0 * 7.0) / 8.0).clamp(32.0, 48.0)
}

/// First tap opens the tool grid, the next opens that tool's settings, and
/// the one after that closes the sheet.
fn tool_tap(sheet: Sheet) -> Sheet {
    match sheet {
        Sheet::Tools => Sheet::Options,
        Sheet::Options => Sheet::None,
        Sheet::None | Sheet::Color | Sheet::Scene | Sheet::Inspector | Sheet::Light => Sheet::Tools,
    }
}

/// Picking the tool that is already current opens its settings. A different
/// tool becomes current and the sheet closes so the stroke can start.
fn pick_tool(current: Tool, picked: Tool) -> (Tool, Sheet) {
    if picked == current {
        (current, Sheet::Options)
    } else {
        (picked, Sheet::None)
    }
}

fn remember_slot(recent: &mut Vec<u8>, slot: u8) {
    if slot == 0 {
        return;
    }
    recent.retain(|kept| *kept != slot);
    recent.insert(0, slot);
    recent.truncate(8);
}

fn vox_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = crate::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("vox"))
        })
        .collect();
    files.sort();
    files
}

/// The app's own folder for saved files.
fn documents() -> PathBuf {
    #[cfg(any(target_os = "ios", target_os = "android", target_arch = "wasm32"))]
    {
        crate::paths::documents_dir()
    }
    #[cfg(not(any(target_os = "ios", target_os = "android", target_arch = "wasm32")))]
    {
        crate::fs::temp_dir().join("froxel-mobile")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_render_strip_steps_off_fast_high() {
        use crate::denoise::Quality;
        let mut session = Session::new();
        session.denoise = false;
        let mut seen = Vec::new();
        for _ in 0..4 {
            cycle_denoise(&mut session, true);
            seen.push(denoise_label(
                session.denoise,
                session.denoise_quality,
                true,
            ));
        }
        assert_eq!(seen, ["Fast", "High", "Off", "Fast"]);
        assert_eq!(session.denoise_quality, Quality::Fast);
        // Without the library the strip toggles the edge filter.
        cycle_denoise(&mut session, false);
        assert!(!session.denoise);
        cycle_denoise(&mut session, false);
        assert!(session.denoise);
        assert_eq!(denoise_label(true, Quality::Fast, false), "Filter");
        // The control goes by whether the library loaded, which another test
        // may have tried already; before any try it counts as present.
        let mut ui = MobileUi::default();
        assert!(ui.activate("mobile.denoise", &mut session));
        if crate::denoise::loaded().unwrap_or(true) {
            assert!(session.denoise && session.denoise_quality == Quality::High);
        } else {
            assert!(!session.denoise);
        }
    }

    #[test]
    fn tool_button_cycles_sheets() {
        assert_eq!(tool_tap(Sheet::None), Sheet::Tools);
        assert_eq!(tool_tap(Sheet::Color), Sheet::Tools);
        assert_eq!(tool_tap(Sheet::Scene), Sheet::Tools);
        assert_eq!(tool_tap(Sheet::Tools), Sheet::Options);
        assert_eq!(tool_tap(Sheet::Options), Sheet::None);
    }

    /// The render strip's Sun button opens the sheet with the sun and sky
    /// sliders, which set the render's light; leaving Render mode closes it.
    #[test]
    fn the_sun_sheet_belongs_to_render_mode() {
        let ctx = egui::Context::default();
        let mut session = Session::new();
        let mut mobile = MobileUi::default();
        let mut cache = crate::viewport::ViewCache::new();
        let mut frame = |session: &mut Session, mobile: &mut MobileUi| {
            session.ui_regions.clear();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(390.0, 844.0),
                )),
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                show(ui, None, session, &mut cache, mobile);
            })
            .textures_delta
            .clear();
        };
        session.render_mode = RenderMode::Render;
        assert!(mobile.activate("mobile.light", &mut session));
        frame(&mut session, &mut mobile);
        frame(&mut session, &mut mobile);
        for id in [
            "mobile.light",
            "slider.sun-intensity",
            "slider.sun-azimuth",
            "slider.sun-elevation",
            "slider.sky-intensity",
        ] {
            let region = session.ui_regions.iter().find(|region| region.id == id);
            assert!(region.is_some(), "{id} is not on the phone's Sun sheet");
        }
        session.render_mode = RenderMode::Edit;
        frame(&mut session, &mut mobile);
        assert_eq!(mobile.sheet, Sheet::None);
    }

    #[test]
    fn a_popup_over_the_viewport_keeps_the_sheet() {
        let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(390.0, 500.0));
        let at = egui::pos2(100.0, 300.0);
        let background = egui::LayerId::background();
        let popup = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("language"));
        assert!(dismisses(viewport, at, Some(background)));
        assert!(dismisses(viewport, at, None));
        assert!(!dismisses(viewport, at, Some(popup)));
        assert!(!dismisses(
            viewport,
            egui::pos2(100.0, 600.0),
            Some(background)
        ));
    }

    #[test]
    fn picking_the_current_tool_opens_options() {
        let (same, same_sheet) = pick_tool(Tool::Brush, Tool::Brush);
        assert!(same == Tool::Brush && same_sheet == Sheet::Options);
        let (other, other_sheet) = pick_tool(Tool::Brush, Tool::Box);
        assert!(other == Tool::Box && other_sheet == Sheet::None);
    }

    #[test]
    fn recent_slots_keep_eight_unique() {
        let mut recent = Vec::new();
        for slot in 1..=10 {
            remember_slot(&mut recent, slot);
        }
        assert_eq!(recent, vec![10, 9, 8, 7, 6, 5, 4, 3]);
        remember_slot(&mut recent, 5);
        assert_eq!(recent, vec![5, 10, 9, 8, 7, 6, 4, 3]);
        remember_slot(&mut recent, 0);
        assert_eq!(recent[0], 5);
    }

    #[test]
    fn tool_control_opens_the_tool_sheet() {
        let mut ui = MobileUi::default();
        let mut session = Session::new();
        assert!(ui.activate("mobile.tool", &mut session));
        assert_eq!(ui.sheet, Sheet::Tools);
        assert!(ui.activate("mobile.tool", &mut session));
        assert_eq!(ui.sheet, Sheet::Options);
        assert!(ui.activate("mobile.scene", &mut session));
        assert_eq!(ui.sheet, Sheet::Scene);
        assert!(ui.activate("mobile.color", &mut session));
        assert_eq!(ui.sheet, Sheet::Color);
        assert!(ui.activate("mobile.tools.line", &mut session));
        assert!(session.tool == Tool::Line && ui.sheet == Sheet::None);
        assert!(ui.activate("mobile.tools.line", &mut session));
        assert_eq!(ui.sheet, Sheet::Options);
        assert!(ui.activate("mobile.flip", &mut session));
        assert!(ui.flip);
        assert!(!ui.activate("mobile.editor.model", &mut session));
    }

    #[test]
    fn the_generator_sheet_shows_the_kinds_options() {
        let ctx = egui::Context::default();
        let mut session = Session::new();
        session.tool = Tool::Generator;
        session.set_op_arg("generate", "kind", Some("conifer".into()));
        for _ in 0..3 {
            session.ui_regions.clear();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(390.0, 844.0),
                )),
                ..Default::default()
            };
            ctx.run_ui(input, |ui| options_sheet(ui, &mut session, 600.0))
                .textures_delta
                .clear();
        }
        // Every conifer option is on the sheet, labelled from the schema.
        for id in [
            "op.generate.axis.z",
            "slider.conifer-tiers",
            "slider.conifer-needle",
            "slider.conifer-seed",
        ] {
            assert!(
                session.ui_regions.iter().any(|region| region.id == id),
                "{id} is not on the phone's Generator sheet"
            );
        }
    }

    /// The phone's screens and sheets in every interface language, at the
    /// narrowest supported phone and a common one: no text cut off.
    #[test]
    fn every_language_fits_the_phone() {
        crate::panels::in_every_language(|problems| {
            let mut screens = vec![
                ("main", Sheet::None, Tool::Brush, EditorMode::Model),
                ("object mode", Sheet::None, Tool::Brush, EditorMode::Object),
                ("tools", Sheet::Tools, Tool::Brush, EditorMode::Model),
                ("colour", Sheet::Color, Tool::Brush, EditorMode::Model),
                ("scene", Sheet::Scene, Tool::Brush, EditorMode::Model),
                (
                    "inspector",
                    Sheet::Inspector,
                    Tool::Brush,
                    EditorMode::Model,
                ),
                ("light", Sheet::Light, Tool::Brush, EditorMode::Model),
            ];
            for tool in Tool::ALL {
                screens.push(("options", Sheet::Options, tool, EditorMode::Model));
            }
            for (name, sheet, tool, mode) in screens {
                for (w, h) in [(320.0, 640.0), (390.0, 844.0)] {
                    let ctx = egui::Context::default();
                    crate::apply_theme(&ctx);
                    let mut session = Session::new();
                    session.tool = tool;
                    session.editor_mode = mode;
                    if sheet == Sheet::Light {
                        session.render_mode = RenderMode::Render;
                    }
                    let mut mobile = MobileUi {
                        sheet,
                        ..MobileUi::default()
                    };
                    let mut cache = crate::viewport::ViewCache::new();
                    let mut output = None;
                    for _ in 0..3 {
                        mobile.sheet = sheet;
                        let input = egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(w, h),
                            )),
                            ..Default::default()
                        };
                        let mut out = ctx.run_ui(input, |ui| {
                            show(ui, None, &mut session, &mut cache, &mut mobile);
                        });
                        out.textures_delta.clear();
                        output = Some(out);
                    }
                    for cut in crate::panels::cut_texts(&output.unwrap(), w) {
                        problems.push(format!("{name} {} at {w}: {cut}", tool.name()));
                    }
                }
            }
        });
    }

    #[test]
    fn resizing_keeps_the_model_and_a_reachable_inspector() {
        let ctx = egui::Context::default();
        crate::apply_theme(&ctx);
        let mut session = Session::new();
        let mut mobile = MobileUi::default();
        let mut cache = ViewCache::new();
        for (w, h, form) in [
            (1194., 834., Form::Tablet),
            (768., 1024., Form::Tablet),
            (700., 560., Form::Tablet),
            (390., 844., Form::Phone),
            (320., 568., Form::Phone),
            (844., 390., Form::Landscape),
            (1024., 768., Form::Tablet),
        ] {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
            for frame in 0..5 {
                if frame == 1 && !mobile.inspecting() {
                    assert!(mobile.activate("mobile.inspector", &mut session));
                }
                session.clear_ui();
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ui| {
                        show(ui, None, &mut session, &mut cache, &mut mobile);
                    },
                );
                output.textures_delta.clear();
            }
            assert_eq!(mobile.form, form);
            assert!(
                mobile.viewport.width() >= 250. && mobile.viewport.height() >= 115.,
                "{w} {h} {:?}",
                mobile.viewport
            );
            if w >= 1024. {
                let colors: Vec<_> = session
                    .ui_regions
                    .iter()
                    .filter(|r| r.id.starts_with("palette."))
                    .collect();
                assert_eq!(colors.len(), 255);
                for color in colors {
                    assert!(
                        color.x + color.w <= mobile.viewport.right() + 1.,
                        "{w}: {} extends to {} beyond {:?}",
                        color.id,
                        color.x + color.w,
                        mobile.viewport
                    );
                }
            }
            for id in ["mobile.inspector", "inspector.object", "inspector.advanced"] {
                let region = session
                    .ui_regions
                    .iter()
                    .find(|r| r.id == id)
                    .unwrap_or_else(|| panic!("missing {id} at {w}"));
                assert!(
                    region.x >= 0.
                        && region.x + region.w <= w + 1.
                        && region.y + region.h <= h + 1.,
                    "{w} {id} {} {}",
                    region.x,
                    region.y
                );
            }
            assert_eq!(
                session.ui_regions.iter().any(|r| r.id == "workspace.model"),
                form == Form::Tablet
            );
            mobile.toggle_inspector();
            assert!(!mobile.inspecting());
        }
    }
    #[test]
    fn model_strip_fits_the_width() {
        for width in [320.0, 390.0, 430.0, 520.0, 800.0] {
            let strip = model_strip(width);
            let gaps = GAP * if strip.size.is_some() { 4.0 } else { 3.0 };
            let sum = strip.tool
                + strip.modes
                + strip.size.unwrap_or(0.0)
                + strip.swatch
                + strip.undo
                + gaps;
            assert!(
                (sum - width).abs() < 0.01,
                "{width} laid out {sum}, tool {} modes {}",
                strip.tool,
                strip.modes
            );
            assert!(strip.tool > 0.0 && strip.modes > 0.0);
        }
    }
}
