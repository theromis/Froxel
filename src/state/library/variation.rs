//! An interactive preview of a parametric model: a bundled Rhai starter or
//! a scripted model the user saved in My models (never an external
//! catalog, whose scripts are not run). The parameters are
//! edited with the Script panel's widgets on a temporary document; a worker
//! thread regenerates and renders each settled change. The current scene,
//! its selection and its Undo history are only touched by Open copy or
//! Insert voxels.
use super::panel::{render_thumbnail, Thumbnail};
use super::Session;
use crate::script::ScriptParam;
use egui::{vec2, Color32, RichText, TextureHandle, Ui};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

/// Seconds a parameter must stay unchanged before the preview reruns.
pub(super) const DEBOUNCE: f64 = 0.35;
const YAW: f32 = -60.;

/// A finished regeneration: what it showed and the model it made.
pub(super) struct Generated {
    thumb: Thumbnail,
    bytes: Arc<Vec<u8>>,
    params: Vec<ScriptParam>,
}

/// What a variation regenerates.
#[derive(Clone)]
pub(super) enum Template {
    /// A bundled script, run in an empty document.
    Script(Arc<str>),
    /// A saved model: its first scripted object reruns with the new values
    /// and every other object stays as saved.
    File(Arc<Vec<u8>>),
}

/// Run the template with `params` (or, when `None`, its defaults: the
/// declared values of a script, the saved values of a file) in a fresh
/// document, then render it and write it out.
pub(super) fn generate(
    name: &str,
    template: &Template,
    params: Option<Vec<ScriptParam>>,
) -> Result<Generated, String> {
    let mut doc = Session::new();
    let index = match template {
        Template::Script(text) => {
            doc.replace_empty();
            doc.objects[0].name = name.to_string();
            match params {
                Some(params) => {
                    doc.objects[0].script.source = text.to_string();
                    doc.objects[0].script.params = params;
                }
                None => doc.set_script(0, text)?,
            }
            0
        }
        Template::File(bytes) => {
            doc.import_bytes(bytes)?;
            let index = doc
                .objects
                .iter()
                .position(|o| !o.script.source.is_empty())
                .ok_or(tr!("This model has no script."))?;
            if let Some(params) = params {
                doc.objects[index].script.params = params;
            }
            index
        }
    };
    doc.regenerate_script_within(index, Some(crate::script::SCRIPT_TIMEOUT))?;
    Ok(Generated {
        thumb: render_thumbnail(&doc, YAW)?,
        bytes: Arc::new(doc.vox_bytes()?),
        params: doc.objects[index].script.params.clone(),
    })
}

/// A seed for `param` when it is an integer named `seed`, drawn from its
/// range; `None` for any other parameter.
pub(super) fn random_seed(param: &ScriptParam) -> Option<i32> {
    let crate::script::ParamValue::Int { min, max, .. } = param.value else {
        return None;
    };
    if !param.name.eq_ignore_ascii_case("seed") {
        return None;
    }
    let mut raw = [0u8; 8];
    getrandom::fill(&mut raw).ok()?;
    let span = (i64::from(max) - i64::from(min) + 1) as u64;
    Some((i64::from(min) + (u64::from_le_bytes(raw) % span) as i64) as i32)
}

struct Job {
    /// `None` for the first run, which declares the defaults.
    params: Option<Vec<ScriptParam>>,
    worker: JoinHandle<Result<Generated, String>>,
}

struct Shown {
    params: Vec<ScriptParam>,
    texture: TextureHandle,
    stats: String,
    bytes: Arc<Vec<u8>>,
}

#[derive(PartialEq)]
enum Pick {
    Open,
    Insert,
    Save,
    Cancel,
}

pub(super) enum Choice {
    Open(String, Vec<u8>),
    Insert(String, Vec<u8>),
    /// Keep the variation in My models under this name.
    Save(String, Vec<u8>),
    Cancel,
}

pub(super) struct Variation {
    name: String,
    template: Template,
    /// Holds the script object whose parameters the widgets edit.
    doc: Session,
    defaults: Vec<ScriptParam>,
    /// The parameters last seen, to notice an edit.
    seen: Vec<ScriptParam>,
    due: Option<f64>,
    job: Option<Job>,
    shown: Option<Shown>,
    pub(super) error: String,
    /// The name being typed for Save to My models.
    save_name: Option<String>,
}

impl Variation {
    pub(super) fn new(name: &str, template: Template) -> Self {
        let mut doc = Session::new();
        doc.replace_empty();
        doc.objects[0].name = name.to_string();
        let mut variation = Self {
            name: name.to_string(),
            template,
            doc,
            defaults: Vec::new(),
            seen: Vec::new(),
            due: None,
            job: None,
            shown: None,
            error: String::new(),
            save_name: None,
        };
        variation.start(None);
        variation
    }

    fn params(&self) -> &[ScriptParam] {
        &self.doc.objects[0].script.params
    }

    fn start(&mut self, params: Option<Vec<ScriptParam>>) {
        let (name, template, run) = (self.name.clone(), self.template.clone(), params.clone());
        match std::thread::Builder::new()
            .name("variation-preview".into())
            .stack_size(16 << 20)
            .spawn(move || generate(&name, &template, run))
        {
            Ok(worker) => self.job = Some(Job { params, worker }),
            Err(e) => self.error = e.to_string(),
        }
    }

    /// True while a change waits for its preview.
    pub(super) fn busy(&self) -> bool {
        self.job.is_some() || self.due.is_some()
    }

    /// Collect a finished run, notice edits, and start the next run once
    /// the debounce has passed. A result for parameters that have changed
    /// since is dropped; an error keeps the last valid preview.
    pub(super) fn poll(&mut self, ctx: &egui::Context, now: f64) {
        if let Some(job) = self.job.take() {
            if job.worker.is_finished() {
                let current = job.params.is_none() || job.params.as_deref() == Some(self.params());
                match job.worker.join() {
                    _ if !current => {}
                    Ok(Ok(done)) => {
                        if job.params.is_none() {
                            self.defaults = done.params.clone();
                            self.doc.objects[0].script.params = done.params.clone();
                            self.seen = done.params.clone();
                        }
                        self.error.clear();
                        self.show(ctx, done);
                    }
                    Ok(Err(e)) => self.error = e,
                    Err(_) => self.error = tr!("Preview failed.").into(),
                }
            } else {
                self.job = Some(job);
            }
        }
        if self.seen != self.params() {
            self.seen = self.params().to_vec();
            self.due = Some(now + DEBOUNCE);
        }
        if self.job.is_none() && self.due.is_some_and(|due| now >= due) {
            self.due = None;
            self.start(Some(self.seen.clone()));
        }
        if self.busy() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }

    fn show(&mut self, ctx: &egui::Context, done: Generated) {
        self.shown = Some(Shown {
            texture: ctx.load_texture(
                "library-variation",
                done.thumb.image,
                egui::TextureOptions::LINEAR,
            ),
            stats: trf!("Voxels: {0}", done.thumb.voxels),
            params: done.params,
            bytes: done.bytes,
        });
    }

    /// Draw a new seed for each integer `seed` parameter, within its range.
    /// Returns false when the script declares none.
    pub(super) fn randomize(&mut self) -> bool {
        let mut changed = false;
        for param in &mut self.doc.objects[0].script.params {
            if let (Some(seed), crate::script::ParamValue::Int { value, .. }) =
                (random_seed(param), &mut param.value)
            {
                *value = seed;
                changed = true;
            }
        }
        changed
    }

    fn has_seed(&self) -> bool {
        self.params().iter().any(|p| {
            p.name.eq_ignore_ascii_case("seed")
                && matches!(p.value, crate::script::ParamValue::Int { .. })
        })
    }

    pub(super) fn reset(&mut self) {
        if !self.defaults.is_empty() {
            self.doc.objects[0].script.params = self.defaults.clone();
        }
    }

    /// The model for the parameters as they are now: the shown preview when
    /// it is current, otherwise a fresh run with the same settings.
    pub(super) fn current_bytes(&self) -> Result<Vec<u8>, String> {
        if self.defaults.is_empty() {
            return Err(tr!("The preview is still loading.").into());
        }
        match &self.shown {
            Some(shown) if shown.params == self.params() => Ok(shown.bytes.to_vec()),
            _ => generate(&self.name, &self.template, Some(self.params().to_vec()))
                .map(|done| done.bytes.to_vec()),
        }
    }

    pub(super) fn ui(&mut self, ui: &mut Ui) -> Option<Choice> {
        let mut choice = None;
        ui.horizontal_wrapped(|ui| {
            ui.strong(trf!("Customize {0}", self.name));
            if self.busy() {
                ui.spinner();
            }
        });
        egui::ScrollArea::vertical()
            .id_salt("variation")
            .show(ui, |ui| {
                let side = ui.available_width().clamp(120., 240.);
                let (rect, _) = ui.allocate_exact_size(vec2(side, side), egui::Sense::hover());
                ui.painter()
                    .rect_filled(rect, 6, Color32::from_rgb(24, 30, 40));
                match &self.shown {
                    Some(shown) => {
                        ui.painter().image(
                            shown.texture.id(),
                            rect,
                            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                            Color32::WHITE,
                        );
                        ui.label(&shown.stats);
                    }
                    None => {
                        ui.label(tr!("Loading…"));
                    }
                }
                if !self.error.is_empty() {
                    ui.label(
                        RichText::new(crate::i18n::tr_status(&self.error))
                            .small()
                            .color(Color32::from_rgb(255, 150, 140)),
                    );
                }
                let params = self.params().to_vec();
                for param in &params {
                    crate::panels::script_param_row(ui, &mut self.doc, 0, param);
                }
                ui.horizontal_wrapped(|ui| {
                    let ready = !self.defaults.is_empty();
                    if ui
                        .add_enabled(ready, egui::Button::new(tr!("Reset")))
                        .on_hover_text(tr!("Restore the script's default parameters"))
                        .clicked()
                    {
                        self.reset();
                    }
                    if self.has_seed()
                        && ui
                            .button(tr!("Random seed"))
                            .on_hover_text(tr!("Draw a new seed within the script's range"))
                            .clicked()
                    {
                        self.randomize();
                    }
                    if ui
                        .add_enabled(ready, egui::Button::new(tr!("Save to My models")))
                        .on_hover_text(tr!("Keep this variation with its script and values as a template in My models"))
                        .clicked()
                    {
                        self.save_name = Some(format!("{} variation", self.name));
                    }
                    if ui
                        .add_enabled(ready, egui::Button::new(tr!("Open copy")))
                        .on_hover_text(tr!("Open this variation as an unsaved copy that keeps its script and parameters"))
                        .clicked()
                    {
                        choice = Some(Pick::Open);
                    }
                    if ui
                        .add_enabled(ready, egui::Button::new(tr!("Insert voxels")))
                        .on_hover_text(tr!("Add this variation's visible cells beside the scene as one undoable static edit"))
                        .clicked()
                    {
                        choice = Some(Pick::Insert);
                    }
                    if ui.button(tr!("Cancel")).clicked() {
                        choice = Some(Pick::Cancel);
                    }
                });
                if let Some(mut name) = self.save_name.take() {
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut name)
                                .hint_text(tr!("Model name"))
                                .desired_width(180.),
                        );
                        if ui.button(tr!("Save")).clicked() {
                            choice = Some(Pick::Save);
                        } else if ui.button(tr!("Don't save")).clicked() {
                            return;
                        }
                        self.save_name = Some(name);
                    });
                }
            });
        let pick = choice?;
        if matches!(pick, Pick::Cancel) {
            return Some(Choice::Cancel);
        }
        if pick == Pick::Save {
            let name = self.save_name.clone().unwrap_or_default();
            return match self.current_bytes() {
                Ok(bytes) => Some(Choice::Save(name, bytes)),
                Err(e) => {
                    self.error = e;
                    None
                }
            };
        }
        self.choose(pick == Pick::Open)
    }

    /// Open or Insert with the current parameters; on failure the error is
    /// shown and nothing is returned.
    pub(super) fn choose(&mut self, open: bool) -> Option<Choice> {
        match self.current_bytes() {
            Ok(bytes) if open => Some(Choice::Open(self.name.clone(), bytes)),
            Ok(bytes) => Some(Choice::Insert(self.name.clone(), bytes)),
            Err(e) => {
                self.error = e;
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RADIUS: &str = "let r = param_float(\"radius\", 3.0, 1.0, 9.0);\n\
        if r > 6.0 { throw \"too wide\"; }\n\
        set_slot(1, [200, 40, 40]);\n\
        let n = to_int(r);\n\
        for x in 0..n { set(x, 0, 0, 1); }";

    fn settle(variation: &mut Variation, ctx: &egui::Context, now: &mut f64) {
        for _ in 0..2000 {
            *now += 0.05;
            variation.poll(ctx, *now);
            if !variation.busy() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the preview never settled");
    }

    fn radius(params: &[ScriptParam]) -> f32 {
        match params.iter().find(|p| p.name == "radius").unwrap().value {
            crate::script::ParamValue::Float { value, .. } => value,
            _ => unreachable!(),
        }
    }

    #[test]
    fn variation_previews_debounce_drop_stale_runs_and_keep_last_good_image() {
        let ctx = egui::Context::default();
        let mut now = 0.;
        let mut v = Variation::new("Bar", Template::Script(RADIUS.into()));
        settle(&mut v, &ctx, &mut now);
        assert_eq!(radius(&v.defaults), 3.0, "{}", v.error);
        assert_eq!(v.shown.as_ref().unwrap().stats, "Voxels: 3");

        // An edit waits for the debounce before it runs.
        v.doc.write_script_float(0, "radius", 4.0);
        v.poll(&ctx, now);
        assert!(v.job.is_none() && v.due.is_some());
        v.poll(&ctx, now + DEBOUNCE / 2.);
        assert!(v.job.is_none());
        now += DEBOUNCE;
        v.poll(&ctx, now);
        assert!(v.job.is_some());
        // A further edit while it runs makes its result stale.
        v.doc.write_script_float(0, "radius", 5.0);
        settle(&mut v, &ctx, &mut now);
        assert_eq!(radius(&v.shown.as_ref().unwrap().params), 5.0);
        assert_eq!(v.shown.as_ref().unwrap().stats, "Voxels: 5");

        // A failing run reports and keeps the last valid preview.
        v.doc.write_script_float(0, "radius", 8.0);
        settle(&mut v, &ctx, &mut now);
        assert!(v.error.contains("too wide"), "{}", v.error);
        assert_eq!(v.shown.as_ref().unwrap().stats, "Voxels: 5");
        assert!(v.choose(true).is_none() && v.error.contains("too wide"));

        v.reset();
        settle(&mut v, &ctx, &mut now);
        assert!(v.error.is_empty());
        assert_eq!(v.shown.as_ref().unwrap().stats, "Voxels: 3");
    }

    #[test]
    fn variation_open_keeps_parameters_and_insert_is_one_undo_step() {
        let ctx = egui::Context::default();
        let mut now = 0.;
        let text = include_str!("../../../tests/fixtures/examples/lily_pad.rhai");
        let mut v = Variation::new("Lily Pad", Template::Script(text.into()));
        settle(&mut v, &ctx, &mut now);
        v.doc.write_script_float(0, "radius", 5.0);
        v.doc.write_script_int(0, "seed", 42);
        // Chosen before the preview catches up: the same settings run again.
        let Some(Choice::Open(name, bytes)) = v.choose(true) else {
            panic!("{}", v.error)
        };
        settle(&mut v, &ctx, &mut now);
        assert_eq!(*v.shown.as_ref().unwrap().bytes, bytes);

        let mut opened = Session::new();
        opened.open_library_copy(&name, &bytes).unwrap();
        let script = &opened.objects[0].script;
        assert_eq!(script.source, text);
        assert_eq!(radius(&script.params), 5.0);
        let cells = opened.objects[0].cells.clone();
        opened.regenerate_script(0).unwrap();
        assert_eq!(opened.objects[0].cells, cells);

        let mut scene = Session::new();
        let before = scene.snapshot();
        let Some(Choice::Insert(name, bytes)) = v.choose(false) else {
            panic!("{}", v.error)
        };
        scene.insert_voxels(&name, &bytes, None).unwrap();
        let added: usize = scene.objects[1..].iter().map(|o| o.cells.len()).sum();
        assert_eq!(added, cells.len());
        scene.undo();
        assert!(scene.snapshot() == before);
    }
    #[test]
    fn random_seeds_only_fill_integer_seed_parameters_within_range() {
        use crate::script::ParamValue;
        let seed = ScriptParam {
            name: "seed".into(),
            value: ParamValue::Int {
                value: 0,
                min: 5,
                max: 7,
            },
        };
        let draws: std::collections::BTreeSet<_> =
            (0..300).map(|_| random_seed(&seed).unwrap()).collect();
        assert_eq!(draws.into_iter().collect::<Vec<_>>(), [5, 6, 7]);
        let wide = ScriptParam {
            name: "Seed".into(),
            value: ParamValue::Int {
                value: 0,
                min: i32::MIN,
                max: i32::MAX,
            },
        };
        assert!(random_seed(&wide).is_some());
        let float = ScriptParam {
            name: "seed".into(),
            value: ParamValue::Float {
                value: 0.,
                min: 0.,
                max: 1.,
            },
        };
        assert!(random_seed(&float).is_none());
        let other = ScriptParam {
            name: "count".into(),
            value: seed.value.clone(),
        };
        assert!(random_seed(&other).is_none());

        let ctx = egui::Context::default();
        let mut now = 0.;
        let mut bar = Variation::new("Bar", Template::Script(RADIUS.into()));
        settle(&mut bar, &ctx, &mut now);
        assert!(!bar.has_seed() && !bar.randomize());
        let text = include_str!("../../../tests/fixtures/examples/hollow_log.rhai");
        let mut log = Variation::new("Hollow Log", Template::Script(text.into()));
        settle(&mut log, &ctx, &mut now);
        assert!(log.has_seed() && log.randomize());
    }

    #[test]
    fn saved_templates_rerun_with_new_values_and_keep_other_objects() {
        let ctx = egui::Context::default();
        let mut now = 0.;
        let text = include_str!("../../../tests/fixtures/examples/lily_pad.rhai");
        let mut base = Session::new();
        base.replace_empty();
        base.set_script(0, text).unwrap();
        base.write_script_float(0, "radius", 5.0);
        base.regenerate_script(0).unwrap();
        let extra = base
            .add_object(Some("Stone"), [40, 0, 0], None, true)
            .unwrap();
        base.objects[extra].cells = [((0, 0, 0), 1)].into_iter().collect();
        let bytes = Arc::new(base.vox_bytes().unwrap());

        let mut v = Variation::new("Pond", Template::File(bytes));
        settle(&mut v, &ctx, &mut now);
        assert_eq!(radius(&v.defaults), 5.0, "{}", v.error);
        v.doc.write_script_float(0, "radius", 9.0);
        settle(&mut v, &ctx, &mut now);
        let Some(Choice::Open(_, out)) = v.choose(true) else {
            panic!("{}", v.error)
        };
        let mut opened = Session::new();
        opened.import_bytes(&out).unwrap();
        assert_eq!(radius(&opened.objects[0].script.params), 9.0);
        assert!(opened.objects[0].cells.len() > base.objects[0].cells.len());
        assert!(opened
            .objects
            .iter()
            .any(|o| o.name == "Stone" && o.cells.len() == 1));

        let plain = Arc::new(Session::new().vox_bytes().unwrap());
        let mut none = Variation::new("Plain", Template::File(plain));
        settle(&mut none, &ctx, &mut now);
        assert!(none.error.contains("no script"), "{}", none.error);
    }
}
