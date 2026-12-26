//! Desktop navigation. Only layout preferences belong on disk. A document
//! change must never reset the dock layout or put UI state in the undo stack.
use super::registry::{Entry, INSPECTOR_SECTIONS};
use super::*;
use crate::{
    i18n::tr,
    icons::{self, glyph},
    menu,
};
use egui::{Context, Id, Key, Modifiers};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub(super) enum Tab {
    #[default]
    Object,
    Modify,
    Generate,
    Render,
    Animate,
    Advanced,
}
const TABS: [(Tab, char, &str); 6] = [
    (Tab::Object, glyph::CUBE, tr_mark!("Object")),
    (Tab::Modify, glyph::SHAPES, tr_mark!("Modify")),
    (Tab::Generate, glyph::SPARKLE, tr_mark!("Generate")),
    (Tab::Render, glyph::CAMERA, tr_mark!("Render")),
    (Tab::Animate, glyph::POLYLINE, tr_mark!("Animate")),
    (Tab::Advanced, glyph::TEXTURE, tr_mark!("Advanced")),
];
const SPACES: [&str; 6] = [
    tr_mark!("Model"),
    tr_mark!("Scene"),
    tr_mark!("Sculpt"),
    tr_mark!("Animate"),
    tr_mark!("Render"),
    tr_mark!("Sprites"),
];
const SCRIPT: &str = "script::script";
const CLIPS: &str = "outliner::clips";

#[derive(Clone, Default, PartialEq)]
struct Preferences {
    pins: BTreeSet<String>,
    open: BTreeSet<String>,
    locked: bool,
    locked_tab: Tab,
}
impl Preferences {
    fn load() -> Self {
        let value = crate::paths::support_file("FROXEL_LAYOUT", "layout.json")
            .and_then(|p| crate::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
        let Some(v) = value else {
            return Self {
                open: [
                    "outliner::object",
                    "outliner::bone",
                    "outliner::pose",
                    "modifier_stack::modifiers",
                    "render::render",
                ]
                .into_iter()
                .map(String::from)
                .collect(),
                ..Self::default()
            };
        };
        Self {
            pins: serde_json::from_value(v["pins"].clone()).unwrap_or_default(),
            open: serde_json::from_value(v["open"].clone()).unwrap_or_default(),
            locked: v["locked"].as_bool().unwrap_or(false),
            locked_tab: TABS
                .iter()
                .find(|(_, _, name)| Some(*name) == v["tab"].as_str())
                .map(|t| t.0)
                .unwrap_or_default(),
        }
    }
    fn save(&self) {
        if let Some(path) = crate::paths::support_file("FROXEL_LAYOUT", "layout.json") {
            if let Some(dir) = path.parent() {
                let _ = crate::fs::create_dir_all(dir);
            }
            let value = serde_json::json!({"pins":self.pins,"open":self.open,"locked":self.locked,"tab":TABS[self.locked_tab as usize].2});
            let _ = crate::state::storage::replace(&path, value.to_string().as_bytes());
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Selection {
    tool: Tool,
    mode: EditorMode,
    render: RenderMode,
    object: usize,
    bone: Option<usize>,
}
impl From<&Session> for Selection {
    fn from(s: &Session) -> Self {
        Self {
            tool: s.tool,
            mode: s.editor_mode,
            render: s.render_mode,
            object: s.selected,
            bone: s.selected_bone,
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct Layout {
    touch: bool,
    prefs: Preferences,
    tab: Tab,
    previous: Option<Selection>,
    space: usize,
    query: String,
    focus: bool,
    palette: Option<String>,
    popup: Option<&'static str>,
    drawer: Option<&'static str>,
    jump: Option<&'static str>,
    all: bool,
}

fn key() -> Id {
    Id::unique("desktop-layout")
}
fn full(ctx: &Context) -> Option<bool> {
    ctx.data(|d| d.get_temp(Id::unique("full-dock")))
}
pub(super) fn expand(ctx: &Context, inspector: bool) {
    let old = full(ctx);
    ctx.data_mut(|d| {
        let id = Id::unique("full-dock");
        if old == Some(inspector) {
            d.remove::<bool>(id)
        } else {
            d.insert_temp(id, inspector);
        }
    });
    ctx.request_repaint();
}
pub(crate) fn hidden(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp(Id::unique("hide-ui")))
        .unwrap_or(false)
}
fn hide(ctx: &Context) {
    let hide = !hidden(ctx);
    ctx.data_mut(|d| d.insert_temp(Id::unique("hide-ui"), hide));
    ctx.request_repaint();
}

pub(crate) fn keys(ctx: &Context) {
    let was_hidden = hidden(ctx);
    if ctx.input_mut(|i| {
        i.consume_key(Modifiers::NONE, Key::F10)
            || (was_hidden && i.consume_key(Modifiers::NONE, Key::Escape))
    }) {
        hide(ctx);
        return;
    }
    if was_hidden || ctx.egui_wants_keyboard_input() {
        return;
    }
    let palette = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::K));
    if palette || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Slash)) {
        let mut l = Layout::load(ctx);
        if full(ctx) == Some(false) {
            expand(ctx, false);
        }
        if palette {
            l.palette = Some(String::new());
        } else {
            l.focus = true;
            l.all = false;
        }
        l.store(ctx);
    }
}

fn section_for(key: &str) -> Option<&'static Entry> {
    INSPECTOR_SECTIONS.iter().find(|e| e.key == key)
}
fn matches(text: &str, query: &str) -> bool {
    text.to_lowercase().contains(query) || tr(text).to_lowercase().contains(query)
}
fn searchable(e: &Entry, q: &str) -> bool {
    let fields: &[&str] = match e.key {
        "outliner::object" => &[
            tr_mark!("Position"),
            tr_mark!("Size"),
            tr_mark!("Name"),
            tr_mark!("Mirror"),
        ],
        "outliner::pose" => &[tr_mark!("Rotation")],
        "outliner::clips" => &[tr_mark!("Timeline")],
        "render::camera" => &[tr_mark!("Game view"), tr_mark!("Orthographic")],
        _ => &[],
    };
    matches(e.title, q) || e.key.contains(q) || fields.iter().any(|t| matches(t, q))
}
fn available(e: &Entry) -> bool {
    !(cfg!(target_arch = "wasm32") && e.key == "project::project")
}

fn detached(e: &Entry) -> bool {
    matches!(
        e.key,
        SCRIPT
            | CLIPS
            | "project::project"
            | "model_check::check"
            | "render::document"
            | "render::export"
            | "import::import"
    )
}
pub(crate) fn activate(ctx: &Context, s: &mut Session, id: &str) -> Result<(), String> {
    let mut layout = Layout::load(ctx);
    if let Some(i) = SPACES
        .iter()
        .position(|t| format!("workspace.{}", t.to_lowercase()) == id)
    {
        layout.workspace(i, s, ctx);
    } else if let Some((tab, _, _)) = TABS
        .iter()
        .find(|(_, _, t)| format!("inspector.{}", t.to_lowercase()) == id)
    {
        layout.select(*tab);
    } else if let Some(e) = id.strip_prefix("section.").and_then(section_for) {
        layout.toggle(e);
    } else {
        return Err(format!("Unknown navigation target {id}"));
    }
    layout.store(ctx);
    ctx.request_repaint();
    Ok(())
}
fn detached_body(ui: &mut Ui, s: &mut Session, e: &Entry) {
    ui.scope_builder(
        egui::UiBuilder::new().ui_stack_info(
            egui::UiStackInfo::default().with_tag_value("inspector-title", tr(e.title)),
        ),
        |ui| (e.draw)(ui, s),
    );
}
impl Layout {
    fn toggle(&mut self, e: &'static Entry) {
        if !self.touch && detached(e) {
            self.open(e);
        } else if !self.prefs.open.remove(e.key) {
            self.prefs.open.insert(e.key.into());
        }
    }
    pub(crate) fn load(ctx: &Context) -> Self {
        ctx.data(|d| d.get_temp(key())).unwrap_or_else(|| {
            let prefs = Preferences::load();
            Self {
                tab: prefs.locked_tab,
                prefs,
                ..Self::default()
            }
        })
    }
    pub(crate) fn store(mut self, ctx: &Context) {
        if self.prefs.locked {
            self.prefs.locked_tab = self.tab;
        }
        if ctx
            .data(|d| d.get_temp::<Self>(key()))
            .is_some_and(|l| l.prefs != self.prefs)
        {
            self.prefs.save();
        }
        ctx.data_mut(|d| d.insert_temp(key(), self));
    }
    fn select(&mut self, tab: Tab) {
        self.tab = tab;
        self.all = false;
        self.query.clear();
        self.jump = None;
    }
    fn follow(&mut self, s: &Session) {
        let now = Selection::from(s);
        let old = self.previous.replace(now);
        if old == Some(now) {
            return;
        }
        let changed = old.unwrap_or(now);
        if old.is_none()
            || now.render != changed.render
            || now.mode != changed.mode
            || now.tool != changed.tool
        {
            self.space = if now.render == RenderMode::Render {
                4
            } else if now.mode == EditorMode::Object {
                1
            } else if now.tool == Tool::Sculpt {
                2
            } else {
                0
            };
        }
        if self.prefs.locked || self.all {
            return;
        }
        let tab = if self.space == 4 {
            Tab::Render
        } else if self.space == 3
            || (now.bone.is_some() && (old.is_none() || now.bone != changed.bone))
        {
            Tab::Animate
        } else if now.mode == EditorMode::Object {
            Tab::Object
        } else {
            match now.tool {
                Tool::Sculpt
                | Tool::Mutator
                | Tool::Marquee
                | Tool::BoxSelect
                | Tool::FloodSelect => Tab::Modify,
                Tool::Generator | Tool::Strand => Tab::Generate,
                _ => Tab::Object,
            }
        };
        self.select(tab);
    }
    fn workspace(&mut self, i: usize, s: &mut Session, ctx: &Context) {
        if i == 5 {
            s.sprites_open = true;
            return;
        }
        self.space = i;
        s.render_mode = if i == 4 {
            RenderMode::Render
        } else {
            RenderMode::Edit
        };
        if i != 4 {
            s.editor_mode = if i == 1 {
                EditorMode::Object
            } else {
                EditorMode::Model
            };
        }
        if i == 2 {
            s.tool = Tool::Sculpt;
        } else if i == 0 && s.tool == Tool::Sculpt {
            s.tool = Tool::Brush;
        }
        self.drawer = (i == 3 && !self.all && !self.touch).then_some(CLIPS);
        outliner::set_tree(ctx, i == 3);
        self.previous = Some(Selection::from(&*s));
        if !self.prefs.locked {
            self.select(
                [
                    Tab::Object,
                    Tab::Object,
                    Tab::Modify,
                    Tab::Animate,
                    Tab::Render,
                ][i],
            );
        }
    }
    fn open(&mut self, e: &'static Entry) {
        self.select(e.tab);
        if self.touch {
            self.prefs.open.insert(e.key.into());
            self.jump = Some(e.key);
            return;
        }
        match e.key {
            CLIPS | SCRIPT => self.drawer = Some(e.key),
            "project::project" | "model_check::check" | "render::document" | "render::export"
            | "import::import" => self.popup = Some(e.key),
            _ => {
                self.prefs.open.insert(e.key.into());
                self.jump = Some(e.key);
            }
        }
    }
    fn space_buttons(&mut self, ui: &mut Ui, s: &mut Session) -> bool {
        let mut changed = false;
        for (i, title) in SPACES.iter().enumerate() {
            let response = ui.selectable_label(self.space == i, tr(title));
            if ui.clip_rect().contains(response.rect.center()) {
                s.note_ui(
                    &format!("workspace.{}", title.to_lowercase()),
                    title,
                    response.rect,
                    UiAction::Navigation,
                );
            }
            if response.clicked() {
                self.workspace(i, s, ui.ctx());
                changed = true;
            }
        }

        changed
    }
    pub(crate) fn touch_spaces(&mut self, ui: &mut Ui, s: &mut Session, tablet: bool) -> bool {
        self.touch = true;
        self.all = false;
        self.follow(s);
        let mut changed = false;
        ui.scope(|ui| {
            ui.spacing_mut().interact_size.y = crate::mobile::TOUCH;
            if tablet {
                egui::ScrollArea::horizontal()
                    .id_salt("touch-spaces")
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.horizontal(|ui| changed = self.space_buttons(ui, s));
                    });
            } else {
                egui::ComboBox::from_id_salt("mobile-workspace")
                    .width(ui.available_width())
                    .height(320.)
                    .selected_text(tr(SPACES[self.space]))
                    .show_ui(ui, |ui| {
                        ui.spacing_mut().interact_size.y = crate::mobile::TOUCH;
                        changed = self.space_buttons(ui, s);
                        if changed {
                            ui.close();
                        }
                    });
            }
        });
        changed
    }
    pub(crate) fn touch_inspector(&mut self, ui: &mut Ui, s: &mut Session, tablet: bool) {
        self.touch = true;
        self.all = false;
        if tablet {
            self.right(ui, s);
            return;
        }
        self.follow(s);
        egui::ScrollArea::both()
            .id_salt(("touch-inspector", self.tab as usize))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.navigation(ui, s, true);
                if self.tab == Tab::Animate && self.query.is_empty() {
                    ui.collapsing(tr!("Bones"), |ui| outliner::bone_list(ui, s));
                }
                self.contents(ui, s, &mut InspectorFit::default());
            });
        if !ui.input(|i| i.pointer.any_down()) && s.modifier_job().is_none() {
            s.end_gesture();
        }
    }
    pub(super) fn top(&mut self, ui: &mut Ui, s: &mut Session) {
        self.touch = false;
        self.follow(s);
        egui::Panel::top("workspaces")
            .resizable(false)
            .show(ui, |ui| {
                let style = ui.style().clone();
                egui::MenuBar::new().ui(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        crate::menu_bar::show(ui, s);
                        ui.set_style(style);
                        ui.separator();
                        self.space_buttons(ui, s);
                        ui.separator();
                        if ui.button(tr!("Script")).clicked() {
                            self.all = false;
                            self.drawer = if self.drawer == Some(SCRIPT) {
                                None
                            } else {
                                Some(SCRIPT)
                            };
                        }
                        if ui.button(tr!("Timeline")).clicked() {
                            self.all = false;
                            self.drawer = if self.drawer == Some(CLIPS) {
                                None
                            } else {
                                Some(CLIPS)
                            };
                        }
                        if ui
                            .button(tr!("Commands"))
                            .on_hover_text("Ctrl / ⌘ K")
                            .clicked()
                        {
                            self.palette = Some(String::new());
                        }
                        if icons::button(ui, glyph::EYE_SLASH, "F10").clicked() {
                            hide(ui.ctx());
                        }
                    });
                });
            });
    }
    pub(crate) fn right(&mut self, ui: &mut Ui, s: &mut Session) -> InspectorFit {
        let mut fit = InspectorFit::default();
        let expanded = full(ui.ctx());
        if expanded != Some(true) {
            if let Some(bones) = outliner::tree_panel(ui, s, expanded == Some(false)) {
                if !self.prefs.locked {
                    self.select(if bones { Tab::Animate } else { Tab::Object });
                }
            }
        }
        if expanded != Some(false) {
            self.follow(s);
            let mut lock = self.prefs.locked;
            let mut all = self.all;
            let touch = self.touch;
            dock(
                ui,
                &[tr!("Inspector")],
                0,
                true,
                |ui| {
                    if ui
                        .small_button(if expanded.is_some() { "↙" } else { "↗" })
                        .clicked()
                    {
                        expand(ui.ctx(), true);
                    }
                    if !touch && ui.selectable_label(all, tr!("All")).clicked() {
                        all = !all;
                    }
                    if ui
                        .small_button(if lock { tr!("Lock") } else { tr!("Auto") })
                        .clicked()
                    {
                        lock = !lock;
                    }
                },
                |ui| {
                    if !self.all {
                        self.navigation(ui, s, false);
                    }
                    let scroll = egui::ScrollArea::both()
                        .id_salt(("inspector", self.tab as usize, self.all))
                        .auto_shrink([false, false])
                        .show(ui, |ui| self.contents(ui, s, &mut fit));
                    fit.overflow = fit
                        .overflow
                        .max(scroll.content_size.x - scroll.inner_rect.width());
                },
            );
            if all != self.all {
                self.all = all;
                self.drawer = None;
                self.query.clear();
            }
            if lock != self.prefs.locked {
                self.prefs.locked = lock;
                self.previous = None;
            }
        }
        if !ui.input(|i| i.pointer.any_down()) && s.modifier_job().is_none() {
            s.end_gesture();
        }
        fit
    }
    fn navigation(&mut self, ui: &mut Ui, s: &mut Session, compact: bool) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            let side = ((ui.available_width() - 15.) / 6.).clamp(
                24.,
                if self.touch {
                    crate::mobile::TOUCH
                } else {
                    38.
                },
            );
            for (tab, icon, title) in TABS {
                let response = icons::sized(ui, icon, tr(title), self.tab == tab, side);
                s.note_ui(
                    &format!("inspector.{}", title.to_lowercase()),
                    title,
                    response.rect,
                    UiAction::Navigation,
                );
                if response.clicked() {
                    self.select(tab);
                }
            }
        });
        ui.horizontal(|ui| {
            let title = TABS[self.tab as usize].2;
            ui.label(RichText::new(tr(title)).strong());
            if compact {
                let lock = self.prefs.locked;
                if ui
                    .selectable_label(lock, if lock { tr!("Lock") } else { tr!("Auto") })
                    .clicked()
                {
                    self.prefs.locked = !lock;
                    self.previous = None;
                }
            }
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text(if self.touch {
                        tr!("Filter").to_string()
                    } else {
                        format!("{}  /", tr!("Filter"))
                    })
                    .desired_width((ui.available_width() - 32.).max(45.)),
            );
            if std::mem::take(&mut self.focus) {
                field.request_focus();
            }
            if !self.query.is_empty()
                && (ui.small_button("×").clicked() || ui.input(|i| i.key_pressed(Key::Escape)))
            {
                self.query.clear();
            }
        });
        if !self.prefs.pins.is_empty() {
            egui::ScrollArea::horizontal()
                .id_salt("favorites")
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for e in INSPECTOR_SECTIONS.iter().filter(|e| available(e)) {
                            if self.prefs.pins.contains(e.key)
                                && ui
                                    .small_button(
                                        RichText::new(tr(e.title))
                                            .color(Color32::from_rgb(255, 201, 102)),
                                    )
                                    .clicked()
                            {
                                self.open(e);
                            }
                        }
                    });
                });
        }
        ui.separator();
    }
    fn contents(&mut self, ui: &mut Ui, s: &mut Session, fit: &mut InspectorFit) {
        let q = self.query.trim().to_lowercase();
        let width = ui.max_rect().width();
        for e in INSPECTOR_SECTIONS {
            if !self.all {
                if !available(e) {
                    continue;
                }
                if !q.is_empty() {
                    if searchable(e, &q) && ui.button(tr(e.title)).clicked() {
                        self.open(e);
                        ui.ctx().request_repaint();
                        break;
                    }
                    continue;
                }
                if e.tab != self.tab {
                    continue;
                }
                let special = !self.touch && detached(e);
                let active = self.prefs.open.contains(e.key);
                let header = ui.horizontal(|ui| {
                    let pinned = self.prefs.pins.contains(e.key);
                    let star = if self.touch {
                        icons::sized(
                            ui,
                            glyph::STAR,
                            tr!("Favorites"),
                            pinned,
                            crate::mobile::TOUCH,
                        )
                    } else {
                        icons::toggle(ui, glyph::STAR, tr!("Favorites"), pinned)
                    };
                    if star.clicked() && !self.prefs.pins.remove(e.key) {
                        self.prefs.pins.insert(e.key.into());
                    }
                    let mark = if special {
                        "↗"
                    } else if active {
                        "−"
                    } else {
                        "›"
                    };
                    let response = ui.add_sized(
                        [
                            ui.available_width(),
                            if self.touch {
                                crate::mobile::TOUCH
                            } else {
                                24.
                            },
                        ],
                        egui::Button::new(format!("{mark}  {}", tr(e.title))).wrap(),
                    );
                    if ui.clip_rect().contains(response.rect.center()) {
                        s.note_ui(
                            &format!("section.{}", e.key),
                            e.title,
                            response.rect,
                            UiAction::Navigation,
                        );
                    }
                    if response.clicked() {
                        self.toggle(e);
                    }
                });
                if self.jump == Some(e.key) {
                    header.response.scroll_to_me(Some(egui::Align::Min));
                    self.jump = None;
                }
                if special || !active {
                    continue;
                }
            }
            let mut builder = egui::UiBuilder::new().id_salt(e.key);
            if !self.all {
                builder = builder.ui_stack_info(
                    egui::UiStackInfo::default().with_tag_value("inspector-title", tr(e.title)),
                );
            }
            let drawn = ui
                .scope_builder(builder, |ui| {
                    ui.set_max_width(width);
                    (e.draw)(ui, s);
                })
                .response
                .rect;
            if drawn.height() > 0. {
                ui.separator();
            }
            let past = drawn.width() - width;
            if past > fit.overflow {
                fit.overflow = past;
                fit.section = e.key;
            }
            #[cfg(test)]
            if past >= 0.5 {
                fit.wide.push((e.key, past));
            }
        }
    }
    pub(super) fn auxiliary(&mut self, ui: &mut Ui, s: &mut Session) {
        if let Some(e) = self.drawer.and_then(section_for) {
            let max = (ui.available_height() * 0.55).max(65.);
            egui::Panel::bottom("workspace-drawer")
                .resizable(true)
                .default_size(190_f32.min(max))
                .size_range(60.0..=max)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if ui.small_button("×").clicked() {
                            self.drawer = None;
                        }
                        ui.strong(tr(e.title));
                    });
                    egui::ScrollArea::vertical()
                        .id_salt(e.key)
                        .show(ui, |ui| detached_body(ui, s, e));
                });
        }
        let ctx = ui.ctx();
        if let Some(e) = self.popup.and_then(section_for) {
            let mut open = true;
            egui::Window::new(tr(e.title))
                .id(Id::unique(e.key))
                .open(&mut open)
                .default_width(390.)
                .vscroll(true)
                .show(ctx, |ui| detached_body(ui, s, e));
            if !open {
                self.popup = None;
            }
        }
        if let Some(mut text) = self.palette.take() {
            let mut open = true;
            let mut picked = false;
            egui::Window::new(tr!("Commands"))
                .id(Id::unique("commands"))
                .open(&mut open)
                .default_width(400.)
                .collapsible(false)
                .show(ctx, |ui| {
                    let field = ui.add(
                        egui::TextEdit::singleline(&mut text)
                            .hint_text(tr!("Filter"))
                            .desired_width(f32::INFINITY),
                    );
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    field.request_focus();
                    let q = text.trim().to_lowercase();
                    egui::ScrollArea::vertical()
                        .id_salt(&q)
                        .max_height(360.)
                        .show(ui, |ui| {
                            for (i, name) in SPACES.iter().enumerate() {
                                if matches(name, &q) && (ui.button(tr(name)).clicked() || enter) {
                                    self.workspace(i, s, ctx);
                                    picked = true;
                                    return;
                                }
                            }
                            for e in INSPECTOR_SECTIONS {
                                if available(e)
                                    && searchable(e, &q)
                                    && (ui.button(tr(e.title)).clicked() || enter)
                                {
                                    self.open(e);
                                    picked = true;
                                    return;
                                }
                            }
                            for tool in Tool::ALL {
                                if matches(tool.name(), &q)
                                    && (ui.button(tr(tool.name())).clicked() || enter)
                                {
                                    self.workspace(0, s, ctx);
                                    s.tool = tool;
                                    picked = true;
                                    return;
                                }
                            }
                            for menu in menu::MENUS {
                                for entry in menu.entries {
                                    if let menu::Entry::Item(a) = entry {
                                        if a.offered()
                                            && matches(a.label(), &q)
                                            && (ui.button(a.shown_label()).clicked() || enter)
                                        {
                                            a.run(s, ctx);
                                            picked = true;
                                            return;
                                        }
                                    }
                                }
                            }
                        });
                });
            if open && !picked && !ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.palette = Some(text);
            } else {
                ctx.request_repaint();
            }
        }
    }
}

#[cfg(test)]
pub(super) fn all_sections(ctx: &Context) {
    Layout {
        all: true,
        ..Layout::default()
    }
    .store(ctx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_follows_selection_and_respects_lock() {
        let ctx = Context::default();
        let mut s = Session::new();
        let mut layout = Layout::load(&ctx);
        layout.follow(&s);
        layout.workspace(2, &mut s, &ctx);
        assert!(s.tool == Tool::Sculpt && layout.tab == Tab::Modify);
        layout.workspace(3, &mut s, &ctx);
        assert_eq!(layout.drawer, Some(CLIPS));
        assert!(layout.tab == Tab::Animate);
        layout.workspace(1, &mut s, &ctx);
        assert!(s.editor_mode == EditorMode::Object && layout.tab == Tab::Object);
        assert!(layout.drawer.is_none());
        s.selected_bone = Some(0);
        layout.follow(&s);
        assert!(layout.tab == Tab::Animate);
        layout.prefs.locked = true;
        layout.workspace(4, &mut s, &ctx);
        assert!(s.render_mode == RenderMode::Render && layout.tab == Tab::Animate);
        layout.open(section_for("stone::weather").unwrap());
        assert!(layout.tab == Tab::Generate && layout.prefs.open.contains("stone::weather"));
        layout.store(&ctx);
        assert!(Layout::load(&ctx).prefs.locked);
    }
    #[test]
    fn all_sections_have_unique_keys_and_are_searchable() {
        let mut names = BTreeSet::new();
        for entry in INSPECTOR_SECTIONS {
            assert!(names.insert(entry.key));
            assert!(searchable(entry, &entry.title.to_lowercase()));
        }
        assert!(searchable(
            section_for("outliner::object").unwrap(),
            "position"
        ));
        assert!(searchable(
            section_for("outliner::clips").unwrap(),
            "timeline"
        ));
    }
}
