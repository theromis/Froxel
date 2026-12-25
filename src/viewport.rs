//! Voxel viewport. The mesh is drawn by wgpu into a texture; egui shows that
//! texture and the HUD on top. Picking still uses the CPU ray, with the same
//! camera the shader uses.

use std::sync::{Arc, Mutex};

use glam::{Mat4, Vec3, Vec4};

use crate::background::Background;
use crate::gpu::{self, SceneGpu, SharedGpu};
use crate::state::{
    Cell, EditorMode, Grab, LineMode, ObjectBand, RenderMode, Session, Tool, ToolDrag, UiAction,
};

pub struct ViewCache {
    gpu: Option<SharedGpu>,
    texture: Option<egui::TextureId>,
    anchor: Option<egui::Pos2>,
    /// Built off the window's thread when Render mode first opens.
    trace: Background<crate::trace_gpu::Tracer>,
    /// When the window first waited for it, in seconds.
    trace_since: Option<f64>,
    trace_texture: Option<egui::TextureId>,
    trace_epoch: u64,
    /// The tracer's texture has held a whole sample. Until then it is empty
    /// or black below the bands traced so far, for seconds on a phone.
    trace_shown: bool,
    /// Two or more fingers are down, or were since the last time none were:
    /// the touch moves the camera and edits nothing.
    touch_gesture: bool,
    /// The Compare silhouette overlay, uploaded once per comparison.
    silhouette: Option<(u64, egui::TextureHandle)>,
    /// How large the switches over the view were drawn (the modes, Motion,
    /// Bevel, Edit and Render): their words differ by language.
    chips: [egui::Vec2; 4],
}

impl ViewCache {
    pub fn new() -> Self {
        Self {
            gpu: None,
            texture: None,
            anchor: None,
            trace: Background::Idle,
            trace_since: None,
            trace_texture: None,
            trace_epoch: 0,
            trace_shown: false,
            touch_gesture: false,
            silhouette: None,
            chips: [egui::vec2(168.0, 32.0); 4],
        }
    }

    fn ensure(&mut self, rs: &crate::egui_wgpu::RenderState) {
        if self.gpu.is_some() {
            return;
        }
        let scene = SceneGpu::new(&rs.device, &rs.adapter);
        let view = gpu::egui_view(scene.color_texture());
        let id = rs.renderer.write().register_native_texture(
            &rs.device,
            &view,
            crate::wgpu::FilterMode::Linear,
        );
        let shared = Arc::new(Mutex::new(scene));
        rs.renderer
            .write()
            .callback_resources
            .insert(shared.clone());
        self.gpu = Some(shared);
        self.texture = Some(id);
    }

    /// Start building the path tracer, or take it once it is built. True
    /// while it builds; a build that failed leaves the CPU tracer.
    fn prepare_trace(&mut self, ctx: &egui::Context, rs: &crate::egui_wgpu::RenderState) -> bool {
        if !crate::trace_gpu::supported(&rs.adapter.get_info(), &rs.device.limits()) {
            self.trace = Background::Failed;
        }
        let device = rs.device.clone();
        let ctx = ctx.clone();
        #[cfg(not(target_arch = "wasm32"))]
        let build = move || crate::trace_gpu::Tracer::new(&device);
        #[cfg(target_arch = "wasm32")]
        let build = async move {
            // The shaders hold the browser up: let it say so first.
            crate::web::painted().await;
            crate::trace_gpu::Tracer::checked(device).await
        };
        self.trace.poll(build, move || ctx.request_repaint());
        self.trace.is_building()
    }

    /// Whether the tracer has taken so long to build that the CPU traces the
    /// frame meanwhile. A phone and a browser need their few cores for the
    /// shaders.
    fn traces_meanwhile(&mut self, ctx: &egui::Context, now: f64) -> bool {
        if cfg!(any(
            target_os = "ios",
            target_os = "android",
            target_arch = "wasm32"
        )) {
            return false;
        }
        let since = *self.trace_since.get_or_insert(now);
        let left = since + TRACE_WAIT_SECS - now;
        if left > 0.0 {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        }
        left <= 0.0
    }
}

/// How long the edit view stays while the GPU tracer is built. Metal and
/// Vulkan are done sooner; the shader compiler of Direct3D 12 can take half a
/// minute.
const TRACE_WAIT_SECS: f64 = 0.5;

/// The viewport's size in physical pixels, at least 1×1, or None when the
/// rect is not a finite, positive area yet.
pub(crate) fn pixel_size(rect: egui::Rect, ppp: f32) -> Option<[u32; 2]> {
    let size = rect.size() * ppp;
    if !size.x.is_finite() || !size.y.is_finite() || size.x <= 0.0 || size.y <= 0.0 {
        return None;
    }
    Some([
        size.x.round().max(1.0) as u32,
        size.y.round().max(1.0) as u32,
    ])
}

/// `hud` draws the desktop chips. `block` is what the phone paints itself:
/// a press there orbits nothing and edits nothing.
pub fn show(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    render_state: Option<&crate::egui_wgpu::RenderState>,
    session: &mut Session,
    cache: &mut ViewCache,
    hud: bool,
    block: &[egui::Rect],
) -> egui::Rect {
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, egui::Sense::click_and_drag());
    // The first frame back from the background on Android may lay out
    // before the screen size is known; an unbounded rect would ask the GPU
    // for a 4294967295-pixel texture and stop the app.
    if pixel_size(rect, ctx.pixels_per_point()).is_none() {
        ctx.request_repaint();
        return rect;
    }
    session.note_ui("viewport", "Viewport", rect, UiAction::Viewport);

    let chips = cache.chips;
    let left = egui::Rect::from_min_size(rect.min + egui::vec2(10.0, 10.0), chips[0]);
    let motion_chip = egui::Rect::from_min_size(rect.min + egui::vec2(10.0, 48.0), chips[1]);
    let bevel_chip = egui::Rect::from_min_size(rect.min + egui::vec2(10.0, 82.0), chips[2]);
    // Long words start farther left.
    let right = egui::Rect::from_min_size(
        egui::pos2(
            rect.right() - 10.0 - chips[3].x.max(168.0),
            rect.top() + 10.0,
        ),
        chips[3],
    );
    let pointer = ctx.input(|i| i.pointer.clone());
    let pointed = pointer.hover_pos().or(pointer.interact_pos());
    // What is drawn over the view (a menu, a prompt) takes the presses on it,
    // and a press beside an open menu only closes the menu.
    let covered = egui::Popup::is_any_open(ctx)
        || pointed.is_some_and(|p| {
            ctx.layer_id_at(p)
                .is_some_and(|layer| layer.order != egui::Order::Background)
        });
    let blocked = covered || pointed.is_some_and(|p| block.iter().any(|area| area.contains(p)));
    let on_hud = blocked
        || (hud
            && pointer.hover_pos().is_some_and(|p| {
                left.contains(p)
                    || right.contains(p)
                    || motion_chip.contains(p)
                    || bevel_chip.contains(p)
            }));
    let hover = pointer.hover_pos().filter(|p| rect.contains(*p) && !on_hud);
    let space = ctx.input(|i| i.key_down(egui::Key::Space));
    let scroll = if hover.is_some() {
        ctx.input(|i| i.smooth_scroll_delta.y)
    } else {
        0.0
    };
    // Keep casting while a stroke is dragged past the widget edge.
    // A fast drag can arrive as press plus release, with the end position
    // only on the release frame. Keep aiming at that position.
    let aiming = pointer.button_down(egui::PointerButton::Primary)
        || pointer.button_released(egui::PointerButton::Primary);
    let aim = hover.or_else(|| pointer.latest_pos().filter(|_| aiming));
    let ray = aim.map(|p| ray_through(session, rect, p));
    if pointer.button_pressed(egui::PointerButton::Primary) && hover.is_some() {
        cache.anchor = hover;
    }
    session.hover_gizmo =
        if session.editor_mode == EditorMode::Object && session.render_mode == RenderMode::Edit {
            hover.and_then(|pos| gizmo_under(session, rect, pos))
        } else {
            None
        };
    let shift = ctx.input(|i| i.modifiers.shift);
    let drag = tool_drag(session, rect, cache.anchor, aim, shift);
    let gesturing = touch_gesture(ctx, session, cache, hover.is_some() || pointer.any_down());
    if !gesturing {
        session.pointer(
            crate::state::PointerInput {
                inside: hover.is_some(),
                primary_down: pointer.button_down(egui::PointerButton::Primary),
                primary_pressed: pointer.button_pressed(egui::PointerButton::Primary)
                    && hover.is_some(),
                primary_released: pointer.button_released(egui::PointerButton::Primary),
                secondary_down: pointer.button_down(egui::PointerButton::Secondary),
                secondary_pressed: pointer.button_pressed(egui::PointerButton::Secondary)
                    && hover.is_some(),
                middle_down: pointer.button_down(egui::PointerButton::Middle),
                middle_pressed: pointer.button_pressed(egui::PointerButton::Middle)
                    && hover.is_some(),
                space,
                delta: glam::Vec2::new(pointer.delta().x, pointer.delta().y),
                scroll,
                ray,
            },
            &drag,
            ctx.input(|i| i.modifiers.command),
            ctx.input(|i| i.modifiers.alt),
        );
    }
    if pointer.button_released(egui::PointerButton::Primary) {
        cache.anchor = None;
    }

    if session.render_mode != RenderMode::Render {
        session.cancel_pending_render(tr_mark!("left Render mode"));
        // Entering Render traces a frame at once.
        session.request_render_frame();
    }
    let now = ctx.input(|i| i.time);
    let traced =
        session.render_mode == RenderMode::Render && session.render_traces(now, pointer.any_down());
    if session.render_mode == RenderMode::Render && !traced {
        session.cancel_pending_render(tr_mark!("the view changed"));
        // Wake up to start the new frame once the view holds still.
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    if let (Some(rs), Some(tracer)) = (render_state, cache.trace.ready()) {
        // A browser hands the frame over later, whatever is shown by then.
        report_save(rs, session, tracer);
    }
    // The window answers while the tracer is built. The edit view stays at
    // first, then the CPU's frame until the GPU has one.
    let preparing = traced && render_state.is_some_and(|rs| cache.prepare_trace(ctx, rs));
    let painter = ui.painter().with_clip_rect(rect);
    if !traced || (preparing && !cache.traces_meanwhile(ctx, now)) {
        paint_mesh(ctx, render_state, session, cache, rect, &painter);
    } else if preparing || !paint_gpu(ctx, render_state, session, cache, rect, &painter) {
        session.trace_on_gpu = preparing;
        advance_trace(ctx, session, rect);
        if !paint_cpu_frame(ctx, session, rect, &painter) {
            paint_mesh(ctx, render_state, session, cache, rect, &painter);
        }
        if let Some(image) = session.render_preview.as_ref().filter(|_| !preparing) {
            painter.text(
                rect.left_bottom() + egui::vec2(12.0, -18.0),
                egui::Align2::LEFT_BOTTOM,
                format!(
                    "{} / {}   {}×{}",
                    image.samples,
                    session.max_samples.max(1),
                    image.width,
                    image.height
                ),
                egui::FontId::proportional(13.0),
                egui::Color32::from_rgb(244, 246, 250),
            );
        }
    }
    if session.render_mode == RenderMode::Render && !traced {
        painter.text(
            rect.left_bottom() + egui::vec2(12.0, -18.0),
            egui::Align2::LEFT_BOTTOM,
            tr!("The view changed. A new frame starts once it holds still."),
            egui::FontId::proportional(13.0),
            egui::Color32::from_rgb(244, 246, 250),
        );
    }
    if preparing {
        painter.text(
            rect.left_bottom() + egui::vec2(12.0, -18.0),
            egui::Align2::LEFT_BOTTOM,
            tr!("Preparing Render mode…"),
            egui::FontId::proportional(13.0),
            egui::Color32::from_rgb(244, 246, 250),
        );
    }

    let show_band = pointer.button_down(egui::PointerButton::Primary)
        && ((session.editor_mode == EditorMode::Model && session.tool == Tool::Marquee)
            || session.grab == Grab::ObjectMarquee);
    if show_band {
        if let (Some(a), Some(b)) = (cache.anchor, aim) {
            paint_band(&painter, a, b);
        }
    }

    if session.editor_mode == EditorMode::Object && session.render_mode == RenderMode::Edit {
        paint_object_outlines(ui.painter().with_clip_rect(rect), session, rect);
        paint_gizmo(ui.painter().with_clip_rect(rect), session, rect);
    }
    if session.render_mode == RenderMode::Edit {
        paint_scatter_preview(&ui.painter().with_clip_rect(rect), session, rect);
    }
    if session.render_mode == RenderMode::Edit {
        paint_onion(&ui.painter().with_clip_rect(rect), session, rect);
    }
    paint_bones(ui.painter().with_clip_rect(rect), session, rect);
    paint_silhouette(ctx, ui.painter().with_clip_rect(rect), session, cache, rect);

    if session.active().cells.is_empty() {
        let color = egui::Color32::from_rgb(214, 220, 230);
        if hud {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                tr!("empty"),
                egui::FontId::proportional(14.0),
                color,
            );
        } else {
            let galley = painter.layout(
                tr!("One finger draws. Two orbit and pinch. Three pan.").to_owned(),
                egui::FontId::proportional(15.0),
                color,
                (rect.width() - 32.0).max(40.0),
            );
            painter.galley(rect.center() - galley.size() / 2.0, galley, color);
        }
    }

    if session.motion_preview {
        ctx.request_repaint();
    }
    if session.hover.is_some()
        && matches!(
            session.tool,
            Tool::Brush | Tool::Marquee | Tool::BoxSelect | Tool::FloodSelect
        )
    {
        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
    }
    if !hud {
        return rect;
    }
    let mut drawn = chips;
    ui.scope_builder(egui::UiBuilder::new().max_rect(motion_chip), |ui| {
        drawn[1] = hud_frame(ui, |ui| {
            let edit = session.render_mode == RenderMode::Edit;
            ui.add_enabled(
                edit,
                egui::Checkbox::new(&mut session.motion_preview, tr!("Motion")),
            )
            .on_hover_text(tr!(
                "Sway and bob of palette slots with motion, in the edit view only"
            ))
            .on_disabled_hover_text(tr!(
                "Motion previews in the edit view only. Render traces a still scene."
            ));
        });
    });
    ui.scope_builder(egui::UiBuilder::new().max_rect(bevel_chip), |ui| {
        drawn[2] = hud_frame(ui, |ui| {
            let can = session.render_mode == RenderMode::Edit && session.export.bevel.is_some();
            let before = session.bevel_preview;
            let response = ui
                .add_enabled(
                    can,
                    egui::Checkbox::new(&mut session.bevel_preview, tr!("Bevel")),
                )
                .on_hover_text(tr!(
                    "Draw the cells and strands bevelled as the Export section's Bevel writes them"
                ))
                .on_disabled_hover_text(tr!(
                    "Set Bevel in the Export section to preview it here, in the edit view."
                ));
            let rect = response.rect;
            session.note_ui("viewport.bevel", "Bevel", rect, UiAction::BevelPreview);
            if before != session.bevel_preview {
                session.mesh_epoch = session.mesh_epoch.wrapping_add(1);
            }
        });
    });
    ui.scope_builder(egui::UiBuilder::new().max_rect(left), |ui| {
        drawn[0] = hud_frame(ui, |ui| {
            for mode in EditorMode::ALL {
                let shown = crate::i18n::tr(mode.name());
                let rect = ui
                    .selectable_value(&mut session.editor_mode, mode, shown)
                    .rect;
                let id = format!("editor.{}", mode.id());
                session.note_ui(&id, mode.name(), rect, UiAction::Editor(mode));
            }
        });
    });
    ui.scope_builder(egui::UiBuilder::new().max_rect(right), |ui| {
        drawn[3] = hud_frame(ui, |ui| {
            for mode in RenderMode::ALL {
                let shown = crate::i18n::tr(mode.name());
                let rect = ui
                    .selectable_value(&mut session.render_mode, mode, shown)
                    .rect;
                let id = format!("render.{}", mode.id());
                session.note_ui(&id, mode.name(), rect, UiAction::Render(mode));
            }
        });
    });
    if drawn != chips {
        cache.chips = drawn;
        ctx.request_repaint();
    }

    rect
}

/// Draws one switch over the view; returns its size.
fn hud_frame(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui)) -> egui::Vec2 {
    let chip = egui::Color32::from_rgb(70, 80, 96);
    let label = egui::Color32::from_rgb(244, 246, 250);
    let accent = egui::Color32::from_rgb(69, 145, 251);
    egui::Frame::NONE
        .fill(chip)
        .stroke(egui::Stroke::new(
            1.0_f32,
            egui::Color32::from_rgb(176, 188, 206),
        ))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::same(4))
        .show(ui, |ui| {
            let visuals = ui.visuals_mut();
            visuals.override_text_color = Some(label);
            visuals.selection.bg_fill = accent;
            visuals.selection.stroke = egui::Stroke::new(1.0_f32, egui::Color32::WHITE);
            visuals.widgets.inactive.fg_stroke.color = label;
            visuals.widgets.hovered.fg_stroke.color = egui::Color32::WHITE;
            visuals.widgets.active.fg_stroke.color = egui::Color32::WHITE;
            visuals.widgets.noninteractive.fg_stroke.color = label;
            visuals.widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
            visuals.widgets.hovered.weak_bg_fill = egui::Color32::from_rgb(92, 104, 124);
            visuals.widgets.active.weak_bg_fill = accent;
            visuals.widgets.active.bg_fill = accent;
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal(|ui| body(ui));
        })
        .response
        .rect
        .size()
}

/// The edit view's mesh. A window without wgpu gets a plain backdrop.
fn paint_mesh(
    ctx: &egui::Context,
    render_state: Option<&crate::egui_wgpu::RenderState>,
    session: &mut Session,
    cache: &mut ViewCache,
    rect: egui::Rect,
    painter: &egui::Painter,
) {
    session.trace_on_gpu = false;
    if let Some(rs) = render_state {
        cache.ensure(rs);
        if let (Some(gpu), Some(texture)) = (&cache.gpu, cache.texture) {
            let [width, height] = pixel_size(rect, ctx.pixels_per_point()).unwrap_or([1, 1]);
            let aspect = rect.width() / rect.height().max(1.0);
            let view_proj = gpu_view_proj(session, aspect);
            let mut scene = gpu.lock().expect("voxel viewport");
            if scene.resize(&rs.device, width, height) {
                let texture_handle = scene.color_texture().clone();
                drop(scene);
                let view = gpu::egui_view(&texture_handle);
                rs.renderer.write().update_egui_texture_from_wgpu_texture(
                    &rs.device,
                    &view,
                    crate::wgpu::FilterMode::Linear,
                    texture,
                );
                scene = gpu.lock().expect("voxel viewport");
            }
            let time = ctx.input(|input| input.time) as f32;
            scene.sync(&rs.device, &rs.queue, session, view_proj, time);
            drop(scene);
            painter.image(
                texture,
                rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
            // prepare() draws the texture before egui samples it. paint() is empty.
            painter.add(gpu::paint_callback(rect));
        }
    } else {
        painter.rect_filled(rect, 0.0, egui::Color32::from_rgb(22, 24, 28));
    }
}

/// The CPU tracer's frame, stretched over the view. False until its first
/// sample is whole: it starts black.
fn paint_cpu_frame(
    ctx: &egui::Context,
    session: &Session,
    rect: egui::Rect,
    painter: &egui::Painter,
) -> bool {
    let image = session.render_preview.as_ref();
    let Some(image) = image.filter(|image| image.samples > 0) else {
        return false;
    };
    let rgba = crate::trace::pixels(image, session);
    let size = [image.width as usize, image.height as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, &rgba);
    let handle = ctx.load_texture("froxel-trace", color, egui::TextureOptions::LINEAR);
    painter.image(
        handle.id(),
        rect,
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        egui::Color32::WHITE,
    );
    true
}

fn paint_gpu(
    ctx: &egui::Context,
    render_state: Option<&crate::egui_wgpu::RenderState>,
    session: &mut Session,
    cache: &mut ViewCache,
    rect: egui::Rect,
    painter: &egui::Painter,
) -> bool {
    let Some(rs) = render_state else {
        return false;
    };
    let viewport = pixel_size(rect, ctx.pixels_per_point()).unwrap_or([1, 1]);
    let size = preview_pixels(viewport, Some(&rs.device.limits()));
    let Some(tracer) = cache.trace.ready() else {
        return false;
    };
    tracer.set_seed(session.render_seed);
    let frame = tracer.advance(&rs.device, &rs.queue, session, size);
    if !frame.gpu {
        return false;
    }
    if cache.trace_epoch != frame.epoch || cache.trace_texture.is_none() {
        let existing = cache.trace_texture;
        let id = {
            let view = &gpu::egui_view(tracer.color_texture());
            if let Some(id) = existing {
                rs.renderer.write().update_egui_texture_from_wgpu_texture(
                    &rs.device,
                    view,
                    crate::wgpu::FilterMode::Linear,
                    id,
                );
                id
            } else {
                rs.renderer.write().register_native_texture(
                    &rs.device,
                    view,
                    crate::wgpu::FilterMode::Linear,
                )
            }
        };
        cache.trace_texture = Some(id);
        cache.trace_epoch = frame.epoch;
        cache.trace_shown = false;
    }
    cache.trace_shown |= frame.samples > 0;
    if frame.repaint {
        ctx.request_repaint();
    }
    let wake = || {
        let ctx = ctx.clone();
        move || ctx.request_repaint()
    };
    let finished = tracer
        .finish_post(&rs.device, &rs.queue, session, wake())
        .unwrap_or_else(|err| {
            session.status = err;
            true
        });
    if finished && !tracer.is_saving() {
        if let Some(path) = session.take_finished_render(frame.samples) {
            tracer.save_png(&rs.device, &rs.queue, path, session, wake());
            report_save(rs, session, tracer);
        }
    }
    match cache.trace_texture {
        Some(id) if cache.trace_shown => {
            session.render_preview = None;
            painter.image(
                id,
                rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }
        _ => {
            // The CPU's frame of this view stays until the GPU has one.
            let key = crate::trace::frame_key(session, preview_pixels(viewport, None));
            if session.render_key != key || !paint_cpu_frame(ctx, session, rect, painter) {
                paint_mesh(ctx, render_state, session, cache, rect, painter);
            }
        }
    }
    session.trace_on_gpu = true;
    painter.text(
        rect.left_bottom() + egui::vec2(12.0, -18.0),
        egui::Align2::LEFT_BOTTOM,
        format!(
            "{} / {}   {}×{}",
            frame.samples,
            session.max_samples.max(1),
            frame.size[0],
            frame.size[1]
        ),
        egui::FontId::proportional(13.0),
        egui::Color32::from_rgb(244, 246, 250),
    );
    true
}

/// Say how the last Save Render went, once its frame has left the GPU.
fn report_save(
    rs: &crate::egui_wgpu::RenderState,
    session: &mut Session,
    tracer: &mut crate::trace_gpu::Tracer,
) {
    if let Some((path, written)) = tracer.saved(&rs.device) {
        session.note_saved_render(&path, written);
    }
}

/// The on-screen render uses the panel's own pixels, so the model is the same
/// size as in the edit view. A fixed 960×800 stretched into the panel is not.
/// With `limits` it is the GPU's: as many pixels as those allow, up to 1280
/// on the long side.
fn preview_pixels(viewport: [u32; 2], limits: Option<&crate::wgpu::Limits>) -> [u32; 2] {
    let Some(limits) = limits else {
        return crate::trace::view_size(viewport, 192);
    };
    (4..=20)
        .rev()
        .map(|step| crate::trace::view_size(viewport, step * 64))
        .find(|size| crate::trace_gpu::frame_fits(*size, limits).is_ok())
        .unwrap_or_else(|| crate::trace::view_size(viewport, 1280))
}

fn advance_trace(ctx: &egui::Context, session: &mut Session, rect: egui::Rect) {
    let viewport = pixel_size(rect, ctx.pixels_per_point()).unwrap_or([1, 1]);
    let size = preview_pixels(viewport, None);
    let key = crate::trace::frame_key(session, size);
    let size_mismatch = session
        .render_preview
        .as_ref()
        .is_none_or(|image| !image.matches(size[0], size[1]));
    let fresh = size_mismatch || session.render_key != key;
    if fresh {
        session.render_preview = Some(crate::trace::Image::adaptive(
            size[0],
            size[1],
            crate::trace::Adaptive::from_session(session),
        ));
        session.render_key = key;
    }
    let cap = session.render_sample_cap();
    let mut image = session.render_preview.take().expect("preview");
    if image.samples < cap {
        crate::trace::trace_rows(&mut image, session, 6);
        ctx.request_repaint();
    }
    let samples = image.samples;
    session.render_preview = Some(image);
    if session.trace_on_gpu {
        // A pending save waits for the GPU's frame.
        return;
    }
    if let Some(path) = session.take_finished_render(samples) {
        let image = session.render_preview.clone().expect("preview");
        session.write_saved_render(&path, &image);
    }
}

/// OpenGL-style projection. The ray caster unprojects with this matrix.
/// Orthographic frames the same height at the target as the perspective
/// view, like the tracer, and keeps cells behind the eye.
fn projection(session: &Session, aspect: f32) -> Mat4 {
    let aspect = aspect.max(0.05);
    // More than the longest model, 2048 cells a side from corner to corner. The
    // far plane is behind it from as far as MCP `set_view` takes the camera, and
    // when the view is panned to its near end.
    const REACH: f32 = 4000.0;
    let far = session.distance + REACH;
    if session.orthographic {
        let half_h = session.distance * (25_f32.to_radians()).tan();
        let half_w = half_h * aspect;
        // The pointer's rays start at the near plane.
        Mat4::orthographic_rh(-half_w, half_w, -half_h, half_h, -REACH, far)
    } else {
        // The farther the near plane, the finer the depth of a far cell and
        // the ray of the pointer. A fixed one let far walls show through
        // others, and the pointer missed by pixels.
        let near = (session.distance * 0.002).max(0.08);
        Mat4::perspective_rh(50_f32.to_radians(), aspect, near, far)
    }
}

fn view_matrix(session: &Session) -> Mat4 {
    let eye = session.eye();
    let up = crate::state::camera_up(session.target - eye);
    Mat4::look_at_rh(eye, session.target, up)
}

/// Same view as [`projection`], with z mapped into wgpu's 0..1 clip range.
pub(crate) fn gpu_view_proj(session: &Session, aspect: f32) -> Mat4 {
    let clip = Mat4::from_cols(
        Vec4::new(1.0, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 1.0, 0.0, 0.0),
        Vec4::new(0.0, 0.0, 0.5, 0.0),
        Vec4::new(0.0, 0.0, 0.5, 1.0),
    );
    clip * projection(session, aspect) * view_matrix(session)
}

/// Two fingers orbit and pinch to zoom, three or more pan. A stroke that the
/// first finger began is undone when the second lands, and nothing edits
/// again until every finger has lifted. Returns true while that lasts.
fn touch_gesture(
    ctx: &egui::Context,
    session: &mut Session,
    cache: &mut ViewCache,
    inside: bool,
) -> bool {
    let touch = ctx.multi_touch().filter(|_| inside || cache.touch_gesture);
    if let Some(touch) = touch {
        if !cache.touch_gesture {
            session.cancel_stroke();
            cache.anchor = None;
            cache.touch_gesture = true;
        }
        let delta = glam::Vec2::new(touch.translation_delta.x, touch.translation_delta.y);
        if touch.num_touches >= 3 {
            session.touch_view(glam::Vec2::ZERO, touch.zoom_delta, delta);
        } else {
            session.touch_view(delta, touch.zoom_delta, glam::Vec2::ZERO);
        }
        ctx.request_repaint();
        return true;
    }
    if cache.touch_gesture && !ctx.input(|i| i.pointer.any_down() || i.any_touches()) {
        cache.touch_gesture = false;
    }
    cache.touch_gesture
}

fn tool_drag(
    session: &Session,
    rect: egui::Rect,
    anchor: Option<egui::Pos2>,
    aim: Option<egui::Pos2>,
    shift: bool,
) -> ToolDrag {
    let Some(anchor) = anchor else {
        return ToolDrag {
            rays: Vec::new(),
            face_steps: 1,
            marquee: None,
            shift,
            object_band: None,
        };
    };
    let Some(aim) = aim else {
        return ToolDrag {
            rays: Vec::new(),
            face_steps: 1,
            marquee: None,
            shift,
            object_band: None,
        };
    };
    let face_steps = if let Some((cell, axis, sign)) = session.stroke_face() {
        face_drag_steps(session, rect, anchor, aim, cell, axis, sign)
    } else {
        1
    };
    let rays = if session.tool == Tool::Line && session.line_mode == LineMode::Project {
        sample_rays(session, rect, anchor, aim)
    } else {
        Vec::new()
    };
    let marquee = if session.tool == Tool::Marquee {
        Some(marquee_cells(session, rect, anchor, aim))
    } else {
        None
    };
    let object_band = if session.editor_mode == EditorMode::Object {
        Some(objects_in_rect(session, rect, anchor, aim))
    } else {
        None
    };
    ToolDrag {
        rays,
        face_steps,
        marquee,
        shift,
        object_band,
    }
}

fn paint_band(painter: &egui::Painter, a: egui::Pos2, b: egui::Pos2) {
    let band = egui::Rect::from_two_pos(a, b);
    painter.rect_filled(
        band,
        0.0,
        egui::Color32::from_rgba_unmultiplied(255, 220, 80, 28),
    );
    painter.rect_stroke(
        band,
        0.0,
        egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(255, 220, 80)),
        egui::StrokeKind::Inside,
    );
}

fn objects_in_rect(
    session: &Session,
    rect: egui::Rect,
    a: egui::Pos2,
    b: egui::Pos2,
) -> ObjectBand {
    let min_x = a.x.min(b.x);
    let max_x = a.x.max(b.x);
    let min_y = a.y.min(b.y);
    let max_y = a.y.max(b.y);
    if max_x - min_x < 2.0 && max_y - min_y < 2.0 {
        return ObjectBand {
            click: true,
            hits: Vec::new(),
        };
    }
    let mut hits = Vec::new();
    for index in 0..session.objects.len() {
        let Some((sx0, sy0, sx1, sy1)) = screen_box(session, rect, index) else {
            continue;
        };
        if sx0 <= max_x && sx1 >= min_x && sy0 <= max_y && sy1 >= min_y {
            hits.push(index);
        }
    }
    ObjectBand { click: false, hits }
}

/// The eight corners of an object's box in the world, as drawn: through its
/// translation and the preview pose of its bone.
fn box_corners(session: &Session, index: usize) -> Option<[Vec3; 8]> {
    let volume = session.objects.get(index)?;
    let (min, dims) = crate::state::resolved_box(volume)?;
    let map = session.object_to_world(index);
    let lo = Vec3::new(min.0 as f32, min.1 as f32, min.2 as f32);
    let hi = lo + Vec3::new(dims[0] as f32, dims[1] as f32, dims[2] as f32);
    Some(std::array::from_fn(|corner| {
        map.transform_point3(Vec3::new(
            if corner & 1 == 0 { lo.x } else { hi.x },
            if corner & 2 == 0 { lo.y } else { hi.y },
            if corner & 4 == 0 { lo.z } else { hi.z },
        ))
    }))
}

fn screen_box(session: &Session, rect: egui::Rect, index: usize) -> Option<(f32, f32, f32, f32)> {
    let corners = box_corners(session, index)?;
    let mut sx0 = f32::MAX;
    let mut sy0 = f32::MAX;
    let mut sx1 = f32::MIN;
    let mut sy1 = f32::MIN;
    let mut any = false;
    for point in corners {
        let Some(screen) = project_point(session, rect, point) else {
            continue;
        };
        sx0 = sx0.min(screen.x);
        sy0 = sy0.min(screen.y);
        sx1 = sx1.max(screen.x);
        sy1 = sy1.max(screen.y);
        any = true;
    }
    any.then_some((sx0, sy0, sx1, sy1))
}

fn paint_object_outlines(painter: egui::Painter, session: &Session, rect: egui::Rect) {
    for index in &session.object_selection {
        let primary = *index == session.selected;
        let color = if primary {
            egui::Color32::from_rgb(255, 214, 90)
        } else {
            egui::Color32::from_rgba_unmultiplied(255, 214, 90, 170)
        };
        let width = if primary { 1.5_f32 } else { 1.0 };
        paint_box(
            &painter,
            session,
            rect,
            *index,
            egui::Stroke::new(width, color),
        );
    }
}

/// The Scatter copies preview: one box per planned copy, in world cells.
fn paint_scatter_preview(painter: &egui::Painter, session: &Session, rect: egui::Rect) {
    let stroke = egui::Stroke::new(1.0, egui::Color32::from_rgb(120, 220, 160));
    for (lo, hi) in session.instance_scatter.preview_boxes() {
        let lo = Vec3::new(lo.0 as f32, lo.1 as f32, lo.2 as f32);
        let hi = Vec3::new(hi.0 as f32, hi.1 as f32, hi.2 as f32);
        let corner = |mask: u8| {
            let p = Vec3::new(
                if mask & 1 == 0 { lo.x } else { hi.x },
                if mask & 2 == 0 { lo.y } else { hi.y },
                if mask & 4 == 0 { lo.z } else { hi.z },
            );
            project_point(session, rect, p)
        };
        for axis in 0..3u8 {
            let bit = 1u8 << axis;
            for mask in 0..8u8 {
                if mask & bit != 0 {
                    continue;
                }
                if let (Some(a), Some(b)) = (corner(mask), corner(mask | bit)) {
                    painter.line_segment([a, b], stroke);
                }
            }
        }
    }
}

fn paint_box(
    painter: &egui::Painter,
    session: &Session,
    rect: egui::Rect,
    index: usize,
    stroke: egui::Stroke,
) {
    let Some(corners) = box_corners(session, index) else {
        return;
    };
    let corner = |mask: u8| project_point(session, rect, corners[mask as usize]);
    for axis in 0..3u8 {
        let bit = 1u8 << axis;
        for mask in 0..8u8 {
            if mask & bit != 0 {
                continue;
            }
            let Some(a) = corner(mask) else { continue };
            let Some(b) = corner(mask | bit) else {
                continue;
            };
            painter.line_segment([a, b], stroke);
        }
    }
}

fn marquee_cells(session: &Session, rect: egui::Rect, a: egui::Pos2, b: egui::Pos2) -> Vec<Cell> {
    let min_x = a.x.min(b.x);
    let max_x = a.x.max(b.x);
    let min_y = a.y.min(b.y);
    let max_y = a.y.max(b.y);
    // A click, not a drag, clears the selection.
    if max_x - min_x < 2.0 && max_y - min_y < 2.0 {
        return Vec::new();
    }
    let aspect = rect.width() / rect.height().max(1.0);
    let vp = projection(session, aspect) * view_matrix(session);
    let map = session.object_to_world(session.selected);
    let mut picked = Vec::new();
    for cell in session.active().cells.keys().copied() {
        let center = map.transform_point3(Vec3::new(
            cell.0 as f32 + 0.5,
            cell.1 as f32 + 0.5,
            cell.2 as f32 + 0.5,
        ));
        let Some(ndc) = to_ndc(vp, center) else {
            continue;
        };
        let sx = rect.min.x + (ndc.x * 0.5 + 0.5) * rect.width();
        let sy = rect.min.y + (1.0 - (ndc.y * 0.5 + 0.5)) * rect.height();
        if sx >= min_x && sx <= max_x && sy >= min_y && sy <= max_y {
            picked.push(cell);
        }
    }
    picked
}

fn sample_rays(
    session: &Session,
    rect: egui::Rect,
    a: egui::Pos2,
    b: egui::Pos2,
) -> Vec<(Vec3, Vec3)> {
    let steps = ((a.x - b.x).abs().max((a.y - b.y).abs()) * 2.0).clamp(1.0, 256.0) as i32;
    let mut rays = Vec::with_capacity(steps as usize + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let p = egui::pos2(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
        rays.push(ray_through(session, rect, p));
    }
    rays
}

fn face_drag_steps(
    session: &Session,
    rect: egui::Rect,
    anchor: egui::Pos2,
    aim: egui::Pos2,
    cell: crate::state::Cell,
    axis: i32,
    sign: i32,
) -> i32 {
    let aspect = rect.width() / rect.height().max(1.0);
    let vp = projection(session, aspect) * view_matrix(session);
    let center = Vec3::new(
        cell.0 as f32 + 0.5,
        cell.1 as f32 + 0.5,
        cell.2 as f32 + 0.5,
    );
    let normal = match axis {
        0 => Vec3::new(sign as f32, 0.0, 0.0),
        1 => Vec3::new(0.0, sign as f32, 0.0),
        _ => Vec3::new(0.0, 0.0, sign as f32),
    };
    // The face is on the active object's grid, which a pose may turn.
    let map = session.object_to_world(session.selected);
    let Some(a) = to_ndc(vp, map.transform_point3(center)) else {
        return 1;
    };
    let Some(b) = to_ndc(vp, map.transform_point3(center + normal)) else {
        return 1;
    };
    let dir = b - a;
    let len2 = dir.dot(dir);
    if len2 < 1e-8 {
        return 1;
    }
    let drag = glam::Vec2::new(
        (aim.x - anchor.x) / rect.width().max(1.0) * 2.0,
        -(aim.y - anchor.y) / rect.height().max(1.0) * 2.0,
    );
    ((drag.x * dir.x + drag.y * dir.y) / len2).round() as i32
}

fn paint_gizmo(painter: egui::Painter, session: &Session, rect: egui::Rect) {
    let Some(center) = object_center(session) else {
        return;
    };
    let Some(origin) = project_point(session, rect, center) else {
        return;
    };
    let colors = [
        egui::Color32::from_rgb(220, 70, 70),
        egui::Color32::from_rgb(70, 190, 90),
        egui::Color32::from_rgb(70, 140, 230),
    ];
    for axis in 0..3i32 {
        let mut tip = center;
        tip[axis as usize] += 4.0;
        let Some(end) = project_point(session, rect, tip) else {
            continue;
        };
        let hovered = session.hover_gizmo == Some(axis);
        painter.line_segment(
            [origin, end],
            egui::Stroke::new(if hovered { 4.0 } else { 2.5_f32 }, colors[axis as usize]),
        );
    }
}

fn gizmo_under(session: &Session, rect: egui::Rect, pos: egui::Pos2) -> Option<i32> {
    let center = object_center(session)?;
    let origin = project_point(session, rect, center)?;
    let mut best: Option<(f32, i32)> = None;
    for axis in 0..3i32 {
        let mut tip = center;
        tip[axis as usize] += 4.0;
        let Some(end) = project_point(session, rect, tip) else {
            continue;
        };
        let distance = distance_to_segment(pos, origin, end);
        if distance <= 10.0 && best.is_none_or(|(so_far, _)| distance < so_far) {
            best = Some((distance, axis));
        }
    }
    best.map(|(_, axis)| axis)
}

fn object_center(session: &Session) -> Option<Vec3> {
    let (min, max) = session.bounds()?;
    Some(
        session
            .object_to_world(session.selected)
            .transform_point3(Vec3::new(
                (min.0 + max.0) as f32 * 0.5 + 0.5,
                (min.1 + max.1) as f32 * 0.5 + 0.5,
                (min.2 + max.2) as f32 * 0.5 + 0.5,
            )),
    )
}

/// Onion skinning (`state/timeline.rs`): the outline of every part each
/// ghost pose moves and its skeleton, red before the playhead and green
/// after it, fainter the further the key.
fn paint_onion(painter: &egui::Painter, session: &Session, rect: egui::Rect) {
    const EDGES: [(usize, usize); 12] = [
        (0, 1),
        (2, 3),
        (4, 5),
        (6, 7),
        (0, 2),
        (1, 3),
        (4, 6),
        (5, 7),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    for ghost in session.onion_ghosts() {
        let fade = 1.0 / ghost.step.unsigned_abs() as f32;
        let alpha = (200.0 * fade) as u8;
        let color = if ghost.step < 0 {
            egui::Color32::from_rgba_unmultiplied(235, 96, 96, alpha)
        } else {
            egui::Color32::from_rgba_unmultiplied(96, 210, 120, alpha)
        };
        let stroke = egui::Stroke::new(1.5, color);
        for corners in session.ghost_boxes(&ghost.pose) {
            let points: Vec<Option<egui::Pos2>> = corners
                .iter()
                .map(|corner| project_point(session, rect, *corner))
                .collect();
            for (a, b) in EDGES {
                if let (Some(a), Some(b)) = (points[a], points[b]) {
                    painter.line_segment([a, b], stroke);
                }
            }
        }
        let Ok(joints) = crate::rig::posed_joints(&session.skeleton, &ghost.pose) else {
            continue;
        };
        for (index, (joint, _)) in joints.iter().enumerate() {
            let Some(at) = project_point(session, rect, *joint) else {
                continue;
            };
            if let Some(parent) = session.skeleton.parent_index(index) {
                if let Some(from) = project_point(session, rect, joints[parent].0) {
                    painter.line_segment([from, at], stroke);
                }
            }
            painter.circle_filled(at, 2.5, color);
        }
    }
}

fn paint_bones(painter: egui::Painter, session: &Session, rect: egui::Rect) {
    if session.skeleton.bones.is_empty() || !session.view_bones {
        return;
    }
    // Joints follow the preview pose; a broken chain falls back to the pivots.
    let joints: Vec<Vec3> = crate::rig::posed_joints(&session.skeleton, &session.pose)
        .map(|joints| joints.into_iter().map(|(point, _)| point).collect())
        .unwrap_or_else(|_| {
            session
                .skeleton
                .bones
                .iter()
                .map(|bone| Vec3::from_array(bone.pivot))
                .collect()
        });
    for (index, joint) in joints.iter().enumerate() {
        let Some(at) = project_point(session, rect, *joint) else {
            continue;
        };
        let selected = session.selected_bone == Some(index);
        let color = if selected {
            egui::Color32::from_rgb(255, 196, 64)
        } else {
            egui::Color32::from_rgb(120, 170, 220)
        };
        if let Some(parent) = session.skeleton.parent_index(index) {
            if let Some(from) = project_point(session, rect, joints[parent]) {
                painter.line_segment(
                    [from, at],
                    egui::Stroke::new(if selected { 2.5_f32 } else { 1.5_f32 }, color),
                );
            }
        }
        painter.circle_filled(at, if selected { 5.0 } else { 3.5 }, color);
    }
}

fn project_point(session: &Session, rect: egui::Rect, point: Vec3) -> Option<egui::Pos2> {
    let aspect = rect.width() / rect.height().max(1.0);
    let ndc = to_ndc(projection(session, aspect) * view_matrix(session), point)?;
    Some(egui::pos2(
        rect.min.x + (ndc.x * 0.5 + 0.5) * rect.width(),
        rect.min.y + (1.0 - (ndc.y * 0.5 + 0.5)) * rect.height(),
    ))
}

fn distance_to_segment(point: egui::Pos2, a: egui::Pos2, b: egui::Pos2) -> f32 {
    let ab = b - a;
    let length = ab.length_sq();
    if length < 1e-4 {
        return (point - a).length();
    }
    let t = ((point - a).dot(ab) / length).clamp(0.0, 1.0);
    (point - (a + ab * t)).length()
}

fn to_ndc(vp: Mat4, p: Vec3) -> Option<glam::Vec2> {
    let c = vp * Vec4::new(p.x, p.y, p.z, 1.0);
    if c.w <= 0.05 {
        return None;
    }
    Some(glam::Vec2::new(c.x / c.w, c.y / c.w))
}

pub(crate) fn ray_through(session: &Session, rect: egui::Rect, pos: egui::Pos2) -> (Vec3, Vec3) {
    let aspect = rect.width() / rect.height().max(1.0);
    let inv = (projection(session, aspect) * view_matrix(session)).inverse();
    let ndc_x = (pos.x - rect.min.x) / rect.width() * 2.0 - 1.0;
    let ndc_y = 1.0 - (pos.y - rect.min.y) / rect.height() * 2.0;
    let unproject = |z: f32| {
        let p = inv * Vec4::new(ndc_x, ndc_y, z, 1.0);
        Vec3::new(p.x, p.y, p.z) / p.w
    };
    let a = unproject(0.0);
    let b = unproject(1.0);
    (a, b - a)
}

/// The last Compare silhouette overlay in the viewport's bottom-right corner,
/// up to half its width and height, until the panel hides it.
fn paint_silhouette(
    ctx: &egui::Context,
    painter: egui::Painter,
    session: &Session,
    cache: &mut ViewCache,
    rect: egui::Rect,
) {
    let Some(overlay) = &session.silhouette.overlay else {
        cache.silhouette = None;
        return;
    };
    if cache.silhouette.as_ref().map(|(epoch, _)| *epoch) != Some(overlay.epoch) {
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [overlay.width as usize, overlay.height as usize],
            &overlay.rgba,
        );
        let handle = ctx.load_texture("froxel-silhouette", image, egui::TextureOptions::LINEAR);
        cache.silhouette = Some((overlay.epoch, handle));
    }
    let Some((_, handle)) = &cache.silhouette else {
        return;
    };
    let (w, h) = (overlay.width as f32, overlay.height as f32);
    let fit = (rect.width() * 0.5 / w)
        .min(rect.height() * 0.5 / h)
        .min(1.0);
    let size = egui::vec2(w * fit, h * fit);
    let at = egui::Rect::from_min_size(
        egui::pos2(rect.right() - size.x - 10.0, rect.bottom() - size.y - 10.0),
        size,
    );
    painter.image(
        handle.id(),
        at,
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        egui::Color32::WHITE,
    );
    painter.rect_stroke(
        at,
        2.0,
        egui::Stroke::new(1.0, egui::Color32::from_rgb(90, 225, 255)),
        egui::StrokeKind::Outside,
    );
}

#[cfg(test)]
#[path = "../tests/viewport.rs"]
mod tests;
