//! Phosphor glyphs for the phone strip, the desktop tool dock, and the
//! buttons drawn as icons ([`button`]).
//!
//! The family is the vendored subset in `assets/icons` (MIT), installed in
//! `apply_theme` and rebuilt from the `glyph` constants below by
//! `tools/icon_font.py`. Hover text stays the English name.

use crate::state::{Tool, ToolMode};

/// Private-use codepoints in the vendored Phosphor subset.
pub mod glyph {
    pub const CUBE: char = '\u{E1DA}';
    pub const SHAPES: char = '\u{EC5E}';
    pub const PENCIL: char = '\u{E3B4}';
    pub const CAMERA: char = '\u{E10E}';
    pub const BRUSH: char = '\u{E6F0}';
    pub const POLYLINE: char = '\u{E6D2}';
    pub const CIRCLE: char = '\u{E18A}';
    pub const SQUARE: char = '\u{E45E}';
    pub const TEXTURE: char = '\u{E8C4}';
    pub const SPARKLE: char = '\u{E6A2}';
    pub const BUBBLES: char = '\u{E192}';
    pub const MARQUEE: char = '\u{E69A}';
    pub const SELECT_ALL: char = '\u{E746}';
    pub const BUCKET: char = '\u{E392}';
    pub const DROP: char = '\u{E210}';
    pub const ADD: char = '\u{E3D4}';
    pub const REMOVE: char = '\u{E32A}';
    pub const UNDO: char = '\u{E08A}';
    pub const SWAP_H: char = '\u{E0A0}';
    pub const SWAP_V: char = '\u{E098}';
    pub const FLIP: char = '\u{ED6A}';
    pub const OUT: char = '\u{E092}';
    pub const FILE_PLUS: char = '\u{E236}';
    pub const SAVE: char = '\u{E248}';
    pub const LIBRARY: char = '\u{E758}';
    pub const EYE: char = '\u{E220}';
    pub const EYE_SLASH: char = '\u{E224}';
    pub const BACK: char = '\u{E058}';
    pub const REFRESH: char = '\u{E036}';
    pub const FOLDER_OPEN: char = '\u{E256}';
    pub const CLOSE: char = '\u{E4F6}';
    pub const DOWNLOAD: char = '\u{E20C}';
    pub const TRASH: char = '\u{E4A6}';
    pub const STAR: char = '\u{E46A}';
}

pub fn font() -> egui::FontId {
    egui::FontId::new(24.0, egui::FontFamily::Name("Phosphor".into()))
}

pub fn tool(tool: Tool) -> char {
    match tool {
        Tool::Brush => glyph::BRUSH,
        Tool::Line => glyph::POLYLINE,
        Tool::Circle => glyph::CIRCLE,
        Tool::Square => glyph::SQUARE,
        Tool::Box => glyph::CUBE,
        Tool::Face => glyph::TEXTURE,
        Tool::Generator => glyph::SPARKLE,
        // The subset has no tube glyph; the desktop strip draws one with
        // [`paint_tool`].
        Tool::Tube => glyph::POLYLINE,
        // The desktop strip draws a chain of turned squares with [`paint_tool`].
        Tool::Strand => glyph::POLYLINE,
        // The desktop strip draws a dab with [`paint_tool`].
        Tool::Sculpt => glyph::BUBBLES,
        Tool::Mutator => glyph::BUBBLES,
        Tool::Marquee => glyph::MARQUEE,
        Tool::BoxSelect => glyph::SELECT_ALL,
        Tool::FloodSelect => glyph::DROP,
    }
}

pub fn editor(mode: crate::state::EditorMode) -> char {
    match mode {
        crate::state::EditorMode::Model => glyph::CUBE,
        crate::state::EditorMode::Object => glyph::SHAPES,
    }
}

pub fn render(mode: crate::state::RenderMode) -> char {
    match mode {
        crate::state::RenderMode::Edit => glyph::PENCIL,
        crate::state::RenderMode::Render => glyph::CAMERA,
    }
}

pub fn mode(mode: ToolMode) -> char {
    match mode {
        ToolMode::Add => glyph::ADD,
        ToolMode::Remove => glyph::REMOVE,
        ToolMode::Paint => glyph::BUCKET,
    }
}

/// Draw a tool's icon in the middle of a button: its glyph, or for Tube a
/// tapering curve.
pub fn paint_tool(ui: &egui::Ui, response: &egui::Response, tool: Tool, selected: bool) {
    if tool != Tool::Tube && tool != Tool::Sculpt && tool != Tool::Strand {
        paint(ui, response, self::tool(tool), selected);
        return;
    }
    let color = if selected || response.hovered() {
        egui::Color32::WHITE
    } else {
        ui.visuals().widgets.inactive.fg_stroke.color
    };
    if tool == Tool::Strand {
        // A leaf of squares turned along a curve, smaller toward the tip.
        let rect = response.rect.shrink(response.rect.width() * 0.2);
        let at = |t: f32| {
            let a = rect.left_bottom();
            let b = egui::pos2(rect.left() + rect.width() * 0.15, rect.top());
            let c = rect.right_top();
            let u = 1.0 - t;
            egui::pos2(
                u * u * a.x + 2.0 * u * t * b.x + t * t * c.x,
                u * u * a.y + 2.0 * u * t * b.y + t * t * c.y,
            )
        };
        let steps = 5;
        for step in 0..steps {
            let t = (step as f32 + 0.5) / steps as f32;
            let (p, q) = (at(t - 0.05), at(t + 0.05));
            let dir = (q - p).normalized();
            let half = 3.6 - 2.2 * t;
            let side = egui::vec2(-dir.y, dir.x) * half;
            let along = dir * half;
            let c = at(t);
            let corners = vec![
                c - along - side,
                c + along - side,
                c + along + side,
                c - along + side,
            ];
            ui.painter().add(egui::Shape::convex_polygon(
                corners,
                color,
                egui::Stroke::NONE,
            ));
        }
        return;
    }
    if tool == Tool::Sculpt {
        // A dab: a lump rising out of a surface line, inside the brush ring.
        let rect = response.rect.shrink(response.rect.width() * 0.2);
        let c = rect.center();
        let r = rect.width() * 0.5;
        ui.painter()
            .circle_stroke(c, r, egui::Stroke::new(1.5, color));
        let base = c.y + r * 0.35;
        ui.painter().line_segment(
            [
                egui::pos2(c.x - r * 0.8, base),
                egui::pos2(c.x + r * 0.8, base),
            ],
            egui::Stroke::new(2.0, color),
        );
        ui.painter()
            .circle_filled(egui::pos2(c.x, base), r * 0.45, color);
        return;
    }
    let rect = response.rect.shrink(response.rect.width() * 0.22);
    let steps = 12;
    let at = |t: f32| {
        // A quadratic curve from the lower left over the top to the right.
        let a = rect.left_bottom();
        let b = egui::pos2(rect.center().x, rect.top());
        let c = rect.right_center();
        let u = 1.0 - t;
        egui::pos2(
            u * u * a.x + 2.0 * u * t * b.x + t * t * c.x,
            u * u * a.y + 2.0 * u * t * b.y + t * t * c.y,
        )
    };
    for step in 0..steps {
        let t0 = step as f32 / steps as f32;
        let t1 = (step + 1) as f32 / steps as f32;
        let width = 6.0 - 4.5 * t0;
        ui.painter()
            .line_segment([at(t0), at(t1)], egui::Stroke::new(width, color));
        ui.painter().circle_filled(at(t1), width * 0.5, color);
    }
}

/// The menu icon, three dots, from egui's own fonts: the Phosphor subset
/// has no list glyph, and the egui fonts have no ☰, ⋮, or ⚙.
pub const MENU: char = '\u{2026}';

/// Draw [`MENU`] in the middle of a button. The dots sit on the text
/// baseline, so they are lifted to the middle.
pub fn paint_menu(ui: &egui::Ui, response: &egui::Response, selected: bool) {
    let color = if selected || response.hovered() {
        egui::Color32::WHITE
    } else {
        ui.visuals().widgets.inactive.fg_stroke.color
    };
    let size = 28.0;
    ui.painter().text(
        response.rect.center() - egui::vec2(0.0, size * 0.3),
        egui::Align2::CENTER_CENTER,
        MENU.to_string(),
        egui::FontId::proportional(size),
        color,
    );
}

/// A sun over `response`, drawn, as the icon font's subset has none.
pub fn paint_sun(ui: &egui::Ui, response: &egui::Response, selected: bool) {
    let color = if selected || response.hovered() {
        egui::Color32::WHITE
    } else {
        ui.visuals().widgets.inactive.fg_stroke.color
    };
    let stroke = egui::Stroke::new(1.6, color);
    let center = response.rect.center();
    ui.painter().circle_stroke(center, 4.6, stroke);
    for ray in 0..8 {
        let toward = egui::Vec2::angled(ray as f32 * std::f32::consts::FRAC_PI_4);
        ui.painter()
            .line_segment([center + toward * 7.6, center + toward * 10.4], stroke);
    }
}

/// A button drawn as `glyph`, with `name` as its hover text and its
/// accessible label, as tall as the text buttons beside it.
pub fn button(ui: &mut egui::Ui, glyph: char, name: &str) -> egui::Response {
    sized(ui, glyph, name, false, ui.spacing().interact_size.y)
}

/// [`button`] shown selected when `on`.
pub fn toggle(ui: &mut egui::Ui, glyph: char, name: &str, on: bool) -> egui::Response {
    sized(ui, glyph, name, on, ui.spacing().interact_size.y)
}

/// [`button`] at least `side` points square: the phone's touch targets.
pub fn sized(ui: &mut egui::Ui, glyph: char, name: &str, on: bool, side: f32) -> egui::Response {
    let size = (side * 0.7).clamp(16.0, 26.0);
    let text = egui::RichText::new(glyph.to_string()).font(egui::FontId::new(
        size,
        egui::FontFamily::Name("Phosphor".into()),
    ));
    let response = ui.add(
        egui::Button::new(text)
            .selected(on)
            .min_size(egui::vec2(side, side)),
    );
    let label = name.to_owned();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    response.on_hover_text(name)
}

/// Draw `glyph` in the middle of a button. Selected or hovered is white.
pub fn paint(ui: &egui::Ui, response: &egui::Response, glyph: char, selected: bool) {
    let color = if selected || response.hovered() {
        egui::Color32::WHITE
    } else {
        ui.visuals().widgets.inactive.fg_stroke.color
    };
    ui.painter().text(
        response.rect.center(),
        egui::Align2::CENTER_CENTER,
        glyph.to_string(),
        font(),
        color,
    );
}

#[cfg(test)]
mod tests {
    /// The menu glyph is in the fonts every platform has, so the phone's
    /// menu button never draws an empty box.
    #[test]
    fn the_menu_glyph_is_in_the_bundled_fonts() {
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::bundled_fonts());
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        let font = egui::FontId::proportional(28.0);
        assert!(ctx.fonts_mut(|fonts| fonts.has_glyph(&font, super::MENU)));
    }
}
