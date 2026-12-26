// Froxel editor.
//
// ```sh
// cargo run
// cargo run -- path/to/model.vox
// cargo run -- --control 7979
// cargo run -- mcp
// cargo run -- mcp --connect 127.0.0.1:7979 --launch
// ```
//
// `mcp` speaks Model Context Protocol on stdin/stdout. Without `--connect`
// the session is in-process and has no window. `--connect` drives an editor
// that was started with `--control`, which is where screenshots come from.
// `--launch` opens that editor. `froxel bridge` and `--bridge` speak the
// Godot/Blender bridge. Render mode path-traces on the GPU through wgpu.
// MCP `render` and `froxel run render` path-trace a PNG with no window.
// `froxel voxrt` checks a `.vox` round trip.
//
// Desktop editor commands share the egui workspace bar on every platform.
//
// This file is the desktop binary crate and, via `include!` from `src/lib.rs`,
// the Android cdylib. Inner doc comments cannot be included that way.

// First, so `tr!` and `trf!` are in scope in every module below.
#[macro_use]
mod i18n;

mod background;
mod bevel;
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
mod bridge;
#[cfg(not(target_arch = "wasm32"))]
mod cli;
mod clock;
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
mod control;
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
mod denoise;
mod export;
mod frame_stats;
mod fs;
mod gpu;
mod icons;
mod import;
mod job;
mod lighting;
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
mod mcp;
mod menu;
mod menu_bar;
mod mesh;
mod mobile;
#[cfg(target_os = "macos")]
mod native_menu;
mod ops;
mod panels;
mod paths;
mod preview;
mod project;
mod remote;
mod rig;
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
mod sandbox;
mod script;
mod sheet;
mod silhouette;
mod sprite_anim;
mod sprites;
mod state;
mod still;
// The visionOS tabletop core and its C ABI (`docs/research/visionos-rust-progress.md`).
#[cfg(any(test, feature = "tabletop"))]
pub mod tabletop;
mod tools;
mod trace;
mod trace_gpu;
mod variants;
mod viewport;
#[cfg(target_arch = "wasm32")]
mod web;

use std::collections::VecDeque;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use egui::{Color32, RichText, Visuals};
use serde_json::Value;

// The GPU code reaches wgpu and egui-wgpu as `crate::wgpu` and
// `crate::egui_wgpu`: through eframe, or directly on visionOS, which has no
// eframe (winit has no backend there; the Swift shell owns the window).
#[cfg(not(target_os = "visionos"))]
pub(crate) use eframe::{egui_wgpu, wgpu};
#[cfg(target_os = "visionos")]
pub(crate) use egui_wgpu::{self, wgpu};

/// visionOS: the window's frame never exists, so it has no render state.
#[cfg(target_os = "visionos")]
mod eframe {
    pub struct Frame;

    impl Frame {
        pub fn wgpu_render_state(&self) -> Option<&egui_wgpu::RenderState> {
            None
        }
    }
}

use control::ControlServer;
use mcp::ShotRegion;
use state::{Session, UiAction};
use viewport::ViewCache;

/// Appends a line to the log file (`paths::log_file`) on a phone, which has
/// no console.
#[cfg(any(target_os = "ios", target_os = "android"))]
pub(crate) fn append_log(line: &str) {
    use std::io::Write;
    let path = paths::log_file();
    if let Ok(mut file) = crate::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "{line}");
    }
}

/// Sends eframe's and wgpu's log records to the log file on a phone, where
/// the app has no console.
#[cfg(any(target_os = "ios", target_os = "android"))]
struct FileLog;

#[cfg(any(target_os = "ios", target_os = "android"))]
impl log::Log for FileLog {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Warn
    }
    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            append_log(&format!(
                "{} {}: {}",
                record.level(),
                record.target(),
                record.args()
            ));
        }
    }
    fn flush(&self) {}
}

/// Prints eframe's and wgpu's errors on a computer, each of them once: a
/// window that cannot be drawn to is tried again every second. The error it
/// ends in is only "Invalid surface"; wgpu logs the reason.
#[cfg(not(any(
    target_os = "ios",
    target_os = "android",
    target_os = "visionos",
    target_arch = "wasm32"
)))]
struct StderrLog(std::sync::Mutex<std::collections::BTreeSet<String>>);

#[cfg(not(any(
    target_os = "ios",
    target_os = "android",
    target_os = "visionos",
    target_arch = "wasm32"
)))]
impl log::Log for StderrLog {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Error
    }
    fn log(&self, record: &log::Record) {
        use std::io::Write;
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format!("{}: {}", record.target(), record.args());
        let new = |mut printed: std::sync::MutexGuard<std::collections::BTreeSet<String>>| {
            printed.len() < 1000 && printed.insert(line.clone())
        };
        if self.0.lock().is_ok_and(new) {
            // Not eprintln!, which panics when stderr is closed.
            let _ = writeln!(std::io::stderr(), "{line}");
        }
    }
    fn flush(&self) {}
}

#[cfg(target_os = "android")]
static ANDROID_APP: std::sync::Mutex<Option<winit::platform::android::activity::AndroidApp>> =
    std::sync::Mutex::new(None);

/// The app's internal data folder, which Android gives in place of a home
/// folder (`paths::support_dir`, `paths::documents_dir`).
#[cfg(target_os = "android")]
pub(crate) fn android_data_dir() -> Option<std::path::PathBuf> {
    ANDROID_APP.lock().ok()?.as_ref()?.internal_data_path()
}

/// The app's folder in the shared storage, `Android/data/com.lonje.froxel/files`.
#[cfg(target_os = "android")]
pub(crate) fn android_external_dir() -> Option<std::path::PathBuf> {
    ANDROID_APP.lock().ok()?.as_ref()?.external_data_path()
}

/// The shared storage's `Documents`, from Android 11 (API 30) on: there an app
/// may create files in it by path, with no permission.
#[cfg(target_os = "android")]
pub(crate) fn android_shared_documents() -> Option<std::path::PathBuf> {
    use jni::objects::{JString, JValue};
    use jni::{jni_sig, jni_str, JavaVM};

    if android_activity::AndroidApp::sdk_version() < 30 {
        return None;
    }
    let app = ANDROID_APP.lock().ok()?.clone()?;
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    let path = vm.attach_current_thread(|env| -> jni::errors::Result<String> {
        let kind = env.new_string("Documents")?;
        let dir = env
            .call_static_method(
                jni_str!("android/os/Environment"),
                jni_str!("getExternalStoragePublicDirectory"),
                jni_sig!((java.lang.String) -> java.io.File),
                &[JValue::Object(&kind)],
            )?
            .l()?;
        let path = env
            .call_method(
                &dir,
                jni_str!("getAbsolutePath"),
                jni_sig!(() -> java.lang.String),
                &[],
            )?
            .l()?;
        env.cast_local::<JString>(path)?.try_to_string(env)
    });
    path.map(Into::into)
        .map_err(|err| append_log(&format!("shared Documents: {err}")))
        .ok()
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    if let Ok(mut slot) = ANDROID_APP.lock() {
        *slot = Some(app.clone());
    }
    // The render strip asks whether Open Image Denoise is there on every
    // frame; loading it then would stop the window for seconds.
    denoise::preload();
    // The first use picks the folder and moves an older version's files into
    // it, off this thread: there may be many.
    std::thread::spawn(paths::documents_dir);
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| main(app))) {
        Ok(Ok(())) => {}
        Ok(Err(err)) => log::error!("Froxel could not start: {err}"),
        Err(_) => log::error!("Froxel stopped after a panic"),
    }
    // A configuration change can start a replacement Activity in this
    // process. Return so android-activity can acknowledge onDestroy.
    if let Ok(mut slot) = ANDROID_APP.lock() {
        *slot = None;
    }
}

/// Hides the status and navigation bars. A swipe from the screen edge shows
/// them over the app, then they hide again (`BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE`).
#[cfg(target_os = "android")]
fn hide_system_bars(app: &winit::platform::android::activity::AndroidApp) {
    // android_main is the renderer thread. Only the Java UI thread may
    // create the decor view or change its insets. Do not wait for it here:
    // it may already be waiting for this thread in onDestroy.
    let owner = app.clone();
    app.run_on_java_main_thread(Box::new(move || {
        let current = ANDROID_APP.lock().ok().and_then(|slot| slot.clone());
        if current.is_some_and(|active| active.activity_as_ptr() == owner.activity_as_ptr()) {
            hide_system_bars_on_ui_thread(&owner);
        }
    }));
}

#[cfg(target_os = "android")]
fn hide_system_bars_on_ui_thread(app: &winit::platform::android::activity::AndroidApp) {
    use jni::objects::JObject;
    use jni::refs::Global;
    use jni::{jni_sig, jni_str, JValue, JavaVM};

    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    let result = vm.attach_current_thread(|env| -> jni::errors::Result<()> {
        let raw = app.activity_as_ptr() as jni::sys::jobject;
        let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw)? };
        let window = env
            .call_method(
                activity.as_ref(),
                jni_str!("getWindow"),
                jni_sig!(() -> android.view.Window),
                &[],
            )?
            .l()?;
        let decor = env
            .call_method(
                &window,
                jni_str!("getDecorView"),
                jni_sig!(() -> android.view.View),
                &[],
            )?
            .l()?;
        // LAYOUT_* keeps the surface full-screen. IMMERSIVE_STICKY reveals the
        // bars over the app on an edge swipe and hides them again.
        let flags: i32 = 0x0100 | 0x0200 | 0x0400 | 0x0002 | 0x0004 | 0x1000;
        env.call_method(
            &decor,
            jni_str!("setSystemUiVisibility"),
            jni_sig!((jint) -> ()),
            &[JValue::Int(flags)],
        )?;
        if android_activity::AndroidApp::sdk_version() >= 30 {
            env.call_method(
                &window,
                jni_str!("setDecorFitsSystemWindows"),
                jni_sig!((boolean) -> ()),
                &[JValue::Bool(false)],
            )?;
            let controller = env
                .call_method(
                    &window,
                    jni_str!("getInsetsController"),
                    jni_sig!(() -> android.view.WindowInsetsController),
                    &[],
                )?
                .l()?;
            if !controller.is_null() {
                env.call_method(
                    &controller,
                    jni_str!("hide"),
                    jni_sig!((jint) -> ()),
                    &[JValue::Int(1 | 2)],
                )?;
                env.call_method(
                    &controller,
                    jni_str!("setSystemBarsBehavior"),
                    jni_sig!((jint) -> ()),
                    &[JValue::Int(2)],
                )?;
            }
        }
        Ok(())
    });
    if let Err(err) = result {
        append_log(&format!("system bars: {err}"));
    }
}

/// The decor view is not always ready on the first frame, and Samsung clears
/// immersive mode when the activity is focused again.
#[cfg(target_os = "android")]
fn maintain_system_bars(ctx: &egui::Context) {
    // Each Activity gets its own egui context, even on a warm relaunch.
    let focused = ctx.input(|input| input.viewport().focused.unwrap_or(true));
    let refresh = ctx.data_mut(|data| {
        let (was, tries) =
            data.get_temp_mut_or_default::<(bool, u8)>(egui::Id::unique("android-bars"));
        let refresh = *tries < 8 || (focused && !*was);
        *was = focused;
        *tries = tries.saturating_add(1);
        refresh
    });
    if !refresh {
        return;
    }
    let Ok(slot) = ANDROID_APP.lock() else {
        return;
    };
    let Some(app) = slot.clone() else {
        return;
    };
    drop(slot);
    hide_system_bars(&app);
}

#[cfg(target_arch = "wasm32")]
fn main() {
    web::main();
}

#[cfg(not(any(target_os = "visionos", target_arch = "wasm32")))]
fn main(
    #[cfg(target_os = "android")] app: winit::platform::android::activity::AndroidApp,
) -> eframe::Result {
    #[cfg(any(target_os = "ios", target_os = "android"))]
    {
        static LOGGER: FileLog = FileLog;
        let _ = log::set_logger(&LOGGER).map(|()| log::set_max_level(log::LevelFilter::Warn));
    }
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    {
        static LOGGER: StderrLog =
            StderrLog(std::sync::Mutex::new(std::collections::BTreeSet::new()));
        let _ = log::set_logger(&LOGGER).map(|()| log::set_max_level(log::LevelFilter::Error));
    }
    #[cfg(target_os = "android")]
    hide_system_bars(&app);
    // As android_main: the render strip must not wait for the library.
    #[cfg(target_os = "ios")]
    denoise::preload();
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The Mac App Store build: reopen the granted folders and recent files.
    sandbox::restore();
    if args.first().is_some_and(|arg| arg == "mcp") {
        std::process::exit(mcp::run(&args[1..]));
    }
    if let Some(tool) = args.first().and_then(|arg| cli::replaced_by(arg)) {
        eprintln!(
            "froxel {} was replaced by froxel run {tool}, which takes the tool's MCP arguments as flags (--path, not --out or --output, for the file it writes; --input and --out for the .vox). See froxel run {tool} --help.",
            args[0]
        );
        std::process::exit(2);
    }
    if args.first().is_some_and(|arg| arg == "run") {
        std::process::exit(cli::run_tool(&args[1..]));
    }
    if args.first().is_some_and(|arg| arg == "voxrt") {
        std::process::exit(cli::voxrt(&args[1..]));
    }
    if args.first().is_some_and(|arg| arg == "bridge") {
        std::process::exit(bridge::run(&args[1..]));
    }
    let gui = match parse_gui(&args) {
        Ok(parsed) => parsed,
        Err(err) => {
            eprintln!("{err}");
            std::process::exit(2);
        }
    };
    if gui.version {
        println!("{}", version_line());
        std::process::exit(0);
    }
    let mut session = Session::new();
    if let Some(path) = &gui.file {
        if let Err(err) = open_start_file(&mut session, path) {
            eprintln!("{err}");
            std::process::exit(1);
        }
    }
    let control = match gui.control {
        Some(port) => match ControlServer::start(port) {
            Ok(server) => Some(server),
            Err(err) => {
                eprintln!("control port {port}: {err}");
                std::process::exit(1);
            }
        },
        None => None,
    };
    let bridge = match gui.bridge {
        Some(port) => match bridge::BridgeServer::start(port) {
            Ok(server) => Some(server),
            Err(err) => {
                eprintln!("bridge port {port}: {err}");
                std::process::exit(1);
            }
        },
        None => None,
    };
    // Desktop touch previews can resize between both orientations.
    let (inner, min_inner) = if mobile::active() {
        let preview = match std::env::var("FROXEL_MOBILE_UI").as_deref() {
            Ok("tablet") => [1100., 760.],
            Ok("landscape") => [844., 390.],
            _ => [390., 844.],
        };
        (preview, [320., 320.])
    } else {
        ([1280.0, 800.0], [960.0, 640.0])
    };
    #[cfg_attr(not(any(target_os = "ios", target_os = "android")), allow(unused_mut))]
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(inner)
            .with_min_inner_size(min_inner)
            .with_title("Froxel")
            .with_icon(window_icon()),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    #[cfg(any(target_os = "ios", target_os = "android"))]
    mobile_options(&mut options);
    #[cfg(target_os = "android")]
    {
        options.android_app = Some(app);
    }
    #[cfg(any(target_os = "ios", target_os = "android"))]
    std::panic::set_hook(Box::new(|info| {
        append_log(&format!("panic: {info}"));
    }));
    let result = eframe::run_native(
        "Froxel",
        options,
        Box::new(move |cc| Ok(Box::new(Shell::new(cc, session, control, bridge)))),
    );
    #[cfg(any(target_os = "ios", target_os = "android"))]
    if let Err(err) = &result {
        append_log(&format!("eframe: {err}"));
    }
    result
}

/// A phone fills its screen, and its GPU may fall short of wgpu's default
/// limits (the iOS simulator allows 15 inter-stage variables, not 16), so the
/// device asks for what the adapter has.
#[cfg(any(target_os = "ios", target_os = "android"))]
fn mobile_options(options: &mut eframe::NativeOptions) {
    use eframe::egui_wgpu::{WgpuSetup, WgpuSetupCreateNew};
    use std::sync::Arc;

    options.viewport = egui::ViewportBuilder::default().with_title("Froxel");
    options.wgpu_options.wgpu_setup = WgpuSetup::CreateNew(WgpuSetupCreateNew {
        device_descriptor: Arc::new(|adapter| eframe::wgpu::DeviceDescriptor {
            label: Some("froxel device"),
            required_limits: adapter.limits(),
            ..Default::default()
        }),
        ..WgpuSetupCreateNew::without_display_handle()
    });
}

/// The voxel frog of `packaging/icons`. macOS gets the padded tile its Dock expects.
#[cfg(not(any(target_os = "visionos", target_arch = "wasm32")))]
fn window_icon() -> egui::IconData {
    #[cfg(target_os = "macos")]
    let png = include_bytes!("../packaging/icons/froxel-macos-256.png");
    #[cfg(not(target_os = "macos"))]
    let png = include_bytes!("../packaging/icons/hicolor/256x256.png");
    eframe::icon_data::from_png_bytes(png).expect("the bundled icon is a valid PNG")
}

struct Shell {
    /// `FROXEL_FRAME_STATS`: frame times written to the log.
    frame_stats: frame_stats::FrameStats,
    /// The window title last sent.
    title: String,
    recovery: state::recovery::Recovery,
    library: state::library::Library,
    sprites: panels::SpriteStudio,
    session: Session,
    cache: ViewCache,
    control: Option<ControlServer>,
    bridge: Option<bridge::BridgeServer>,
    shots: VecDeque<PendingShot>,
    inflight: Option<InflightShot>,
    viewport_rect: egui::Rect,
    mobile: mobile::MobileUi,
    /// MCP `ui_click` points with no registered control: a real pointer
    /// press and release fed to egui by `raw_input_hook`, so any widget
    /// (a checkbox, a combo box) can be clicked.
    pointer_clicks: VecDeque<PointerClick>,
    /// Close every open popup next frame (`ui_click` picked an item in one).
    close_popups: bool,
    #[cfg(target_os = "macos")]
    native_menu: Option<native_menu::NativeMenu>,
}

/// One queued pointer click and whether its press has been sent.
struct PointerClick {
    at: egui::Pos2,
    pressed: bool,
}

struct PendingShot {
    region: ShotRegion,
    path: Option<String>,
    reply: Sender<Result<Value, String>>,
}

struct InflightShot {
    /// Filled by the screenshot callback once the frame has been read back.
    image: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
    region: ShotRegion,
    path: Option<String>,
    reply: Sender<Result<Value, String>>,
    pixels_per_point: f32,
    viewport: egui::Rect,
}

#[cfg(not(target_os = "visionos"))]
impl eframe::App for Shell {
    /// Feed a queued `ui_click` pointer click: the press in one frame, the
    /// release in the next, so egui sees a click on whatever is there.
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        #[cfg(target_arch = "wasm32")]
        mobile::fit::follow(ctx, raw_input);
        if self.takes_keys() && !ctx.egui_wants_keyboard_input() {
            self.session.take_tab(&mut raw_input.events);
        }
        let Some(click) = self.pointer_clicks.front_mut() else {
            return;
        };
        let event = |pressed| egui::Event::PointerButton {
            pos: click.at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        if click.pressed {
            raw_input.events.push(event(false));
            self.pointer_clicks.pop_front();
        } else {
            raw_input.events.push(egui::Event::PointerMoved(click.at));
            raw_input.events.push(event(true));
            click.pressed = true;
        }
        ctx.request_repaint();
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let started = self.frame_stats.begin();
        if started.is_some() {
            self.frame_stats.note(&ui.ctx().repaint_causes());
        }
        #[cfg(target_arch = "wasm32")]
        web::begin_frame(&mut self.session);
        self.draw(ui, frame);
        #[cfg(target_arch = "wasm32")]
        web::end_frame(&mut self.session);
        self.frame_stats.end(started);
    }

    /// A phone or tablet sent the app to the background: write the recovery
    /// copy now, since the system may stop the app without another frame.
    fn suspended(&mut self) {
        if let Err(e) = self.recovery.flush(&mut self.session) {
            self.session.status = tr_fmt!("Recovery copy failed: {0}", e);
            eprintln!("{}", self.session.status);
        }
    }

    /// The browser hid the page, took the keyboard from it, or is about to
    /// close it: write the recovery copy, and say whether to ask first.
    #[cfg(target_arch = "wasm32")]
    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        self.suspended();
        web::end_frame(&mut self.session);
        web::guard(self.session.has_unsaved_changes());
    }

    /// Never by the clock, which could split a brush stroke in two undo
    /// steps: the recovery copies have their own.
    fn auto_save_interval(&self) -> std::time::Duration {
        std::time::Duration::MAX
    }
}

impl Shell {
    #[cfg(not(target_os = "visionos"))]
    fn new(
        cc: &eframe::CreationContext<'_>,
        session: Session,
        control: Option<ControlServer>,
        bridge: Option<bridge::BridgeServer>,
    ) -> Self {
        // Only the window is translated; MCP and the commands stay English.
        i18n::init();
        apply_theme(&cc.egui_ctx);
        Self {
            frame_stats: frame_stats::FrameStats::new(),
            title: String::new(),
            recovery: state::recovery::Recovery::new(&session),
            library: Default::default(),
            sprites: Default::default(),
            session,
            cache: ViewCache::new(),
            control,
            bridge,
            shots: VecDeque::new(),
            inflight: None,
            viewport_rect: egui::Rect::NOTHING,
            mobile: mobile::MobileUi::default(),
            pointer_clicks: VecDeque::new(),
            close_popups: false,
            #[cfg(target_os = "macos")]
            native_menu: None,
        }
    }

    /// Prompts are drawn in the window: no system dialog asks.
    fn asks(&self) -> bool {
        mobile::active() || self.session.asks_in_window
    }

    /// The editor itself has the keys, not a page or a prompt over it.
    fn takes_keys(&self) -> bool {
        !(self.recovery.asking()
            || self.session.library_open
            || self.session.sprites_open
            || self.asks() && self.mobile.asking())
    }

    /// One frame of the window.
    fn draw(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = &ui.ctx().clone();
        #[cfg(target_os = "android")]
        maintain_system_bars(ctx);
        if std::mem::take(&mut self.close_popups) {
            egui::Popup::close_all(ctx);
        }
        if let Some(control) = &self.control {
            control.bind_context(ctx);
        }
        if let Some(bridge) = &self.bridge {
            bridge.bind_context(ctx);
        }
        let bridge_path = self
            .bridge
            .as_ref()
            .map(|bridge| bridge.session_path.display().to_string());
        self.take_screenshot();
        self.take_control(ctx);
        self.take_bridge();
        // A worker-thread script lands here, wherever the Script panel is.
        self.session.poll_script();
        if self.session.script_running().is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        self.session.clear_ui();
        let screen = ctx.input(|input| input.content_rect());
        self.session
            .note_ui("window", "Window", screen, UiAction::None);
        #[cfg(target_os = "macos")]
        {
            if self.native_menu.is_none() && menu::native() {
                self.native_menu = Some(native_menu::NativeMenu::install());
            }
            if let Some(menu) = &mut self.native_menu {
                menu.poll(&mut self.session, ctx);
            }
        }
        if ctx.input(|input| input.viewport().close_requested()) {
            if self.session.confirm_close() {
                self.recovery.clear();
                return;
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        let full_page =
            self.recovery.asking() || self.session.library_open || self.session.sprites_open;
        if full_page && mobile::active() {
            mobile::reserve_safe_area(ui);
        }
        if self.recovery.update(ui, &mut self.session) {
            return;
        }
        // Land a modifier stack evaluated on its worker thread.
        if self.session.poll_modifier_job() {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
        // A playing clip poses the preview at its new time every frame.
        if self.session.playback.playing {
            let dt = ctx.input(|input| input.stable_dt).min(0.1);
            if self.session.advance_playback(dt) {
                ctx.request_repaint();
            }
        }

        // Only a change is sent: every viewport command asks egui for another
        // frame, so sending the title each frame kept an idle window drawing.
        let title = format!("Froxel — {}", self.session.document_label());
        if title != self.title {
            #[cfg(target_arch = "wasm32")]
            web::title(&title);
            #[cfg(not(target_arch = "wasm32"))]
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        if self.takes_keys() {
            if !mobile::active() {
                panels::workspace::keys(ctx);
            }
            self.session.take_keys(ctx);
        }
        if !self.session.library_open && !self.session.sprites_open {
            self.session.take_drops(ctx);
            if self.asks() {
                self.mobile.show_prompt(ctx, &mut self.session);
            }
        }
        if self.session.sprites_open {
            self.sprites.show(ui, &mut self.session);
            self.issue_screenshot(ctx);
            return;
        }
        if self.session.library_open {
            self.library.show(ui, &mut self.session, &mut self.mobile);
            self.issue_screenshot(ctx);
            return;
        }

        panels::tick(ui, &mut self.session);
        if mobile::active() {
            self.viewport_rect = mobile::show(
                ui,
                frame.wgpu_render_state(),
                &mut self.session,
                &mut self.cache,
                &mut self.mobile,
            );
            self.issue_screenshot(ctx);
            return;
        }

        if panels::workspace::hidden(ctx) {
            egui::CentralPanel::default().show(ui, |ui| {
                self.viewport_rect = viewport::show(
                    ctx,
                    ui,
                    frame.wgpu_render_state(),
                    &mut self.session,
                    &mut self.cache,
                    false,
                    &[],
                );
            });
            self.issue_screenshot(ctx);
            return;
        }

        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .button(tr!("Library"))
                    .on_hover_text(tr!("Browse models and add the current document"))
                    .clicked()
                {
                    self.session.library_open = true;
                }
                if ui
                    .button(tr!("Sprites"))
                    .on_hover_text(tr!("Sprite Studio: draw the model from 4, 8 or 16 directions into a sprite sheet"))
                    .clicked()
                {
                    self.session.sprites_open = true;
                }
                // The session keeps the message in English, as MCP reads
                // it; it is translated here.
                ui.label(
                    RichText::new(i18n::tr_status(&self.session.status))
                        .small()
                        .color(Color32::from_rgb(196, 206, 220)),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let n = self.session.voxel_count();
                    ui.monospace(trf!("Voxels: {0}", n));
                    if let Some(path) = &bridge_path {
                        ui.monospace(
                            RichText::new(trf!("bridge {0}", path))
                                .small()
                                .color(Color32::from_rgb(160, 176, 196)),
                        );
                    }
                });
            });
        });

        let cache = &mut self.cache;
        let viewport_rect = &mut self.viewport_rect;
        panels::desktop(ui, &mut self.session, |ui, session| {
            *viewport_rect = viewport::show(
                ctx,
                ui,
                frame.wgpu_render_state(),
                session,
                cache,
                true,
                &[],
            );
        });
        self.issue_screenshot(ctx);
    }
}

impl Shell {
    fn take_control(&mut self, ctx: &egui::Context) {
        let Some(control) = &self.control else {
            return;
        };
        for job in control.poll() {
            if job.method == "ui.screenshot" {
                match mcp::parse_shot(&job.params) {
                    Ok((region, path)) => self.shots.push_back(PendingShot {
                        region,
                        path,
                        reply: job.reply,
                    }),
                    Err(err) => {
                        let _ = job.reply.send(Err(err));
                    }
                }
            } else if job.method == "ui.inspect" {
                let _ = job.reply.send(Ok(self.session.describe_ui()));
            } else if job.method == "ui.click" {
                let _ = job.reply.send(self.click_ui(ctx, &job.params));
            } else {
                let result = remote::apply(&mut self.session, &job.method, &job.params);
                let _ = job.reply.send(result);
            }
        }
    }

    fn take_bridge(&mut self) {
        let Some(bridge) = &self.bridge else {
            return;
        };
        let jobs = bridge.poll();
        let root = bridge.root.clone();
        for job in jobs {
            let result = bridge::dispatch(&mut self.session, &root, job.id, &job.op);
            let _ = job.reply.send(result);
        }
    }

    fn click_ui(&mut self, ctx: &egui::Context, params: &Value) -> Result<Value, String> {
        let Some((region, (x, y))) = self.session.ui_click_target(params)? else {
            // No listed control: press and release the pointer there, as a
            // mouse would, for the widgets ui_inspect does not list.
            let x = params.get("x").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let y = params.get("y").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            self.pointer_clicks.push_back(PointerClick {
                at: egui::pos2(x, y),
                pressed: false,
            });
            return Ok(serde_json::json!({"pointer": [x, y]}));
        };
        // An item picked in an open drop-down closes it, as a mouse click does.
        self.close_popups |= region.popup;
        if self.mobile.activate(&region.id, &mut self.session) {
            return Ok(serde_json::json!({"id": region.id, "label": region.label}));
        }
        if region.action == UiAction::Navigation {
            panels::workspace::activate(ctx, &mut self.session, &region.id)?;
        } else if region.action == UiAction::Viewport {
            let rect = egui::Rect::from_min_size(
                egui::pos2(region.x, region.y),
                egui::vec2(region.w, region.h),
            );
            let ray = viewport::ray_through(&self.session, rect, egui::pos2(x, y));
            self.session.click_viewport(ray);
        } else {
            self.session.activate_ui(&region, Some((x, y)))?;
        }
        Ok(serde_json::json!({"id": region.id, "label": region.label}))
    }

    fn take_screenshot(&mut self) {
        let Some(shot) = &self.inflight else {
            return;
        };
        let Some(image) = shot.image.lock().ok().and_then(|mut slot| slot.take()) else {
            return;
        };
        let shot = self.inflight.take().expect("shot");
        let _ = shot.reply.send(finish_shot(&shot, &image));
    }

    fn issue_screenshot(&mut self, ctx: &egui::Context) {
        if self.inflight.is_some() {
            ctx.request_repaint();
            return;
        }
        let Some(shot) = self.shots.pop_front() else {
            return;
        };
        let image = Arc::new(Mutex::new(None));
        let slot = Arc::clone(&image);
        let repaint = ctx.clone();
        ctx.request_screenshot(move |frame| {
            if let Ok(mut slot) = slot.lock() {
                *slot = Some(frame);
            }
            repaint.request_repaint();
        });
        self.inflight = Some(InflightShot {
            image,
            region: shot.region,
            path: shot.path,
            reply: shot.reply,
            pixels_per_point: ctx.pixels_per_point(),
            viewport: self.viewport_rect,
        });
        ctx.request_repaint();
    }
}

fn finish_shot(shot: &InflightShot, image: &egui::ColorImage) -> Result<Value, String> {
    let pixels: Vec<[u8; 4]> = image.pixels.iter().map(|color| color.to_array()).collect();
    let (width, height) = (image.size[0], image.size[1]);
    let region = match shot.region {
        ShotRegion::Window => None,
        ShotRegion::Viewport => Some(pixel_rect(
            shot.viewport,
            shot.pixels_per_point,
            width as i32,
            height as i32,
        )),
        ShotRegion::Rect {
            x,
            y,
            width: w,
            height: h,
        } => Some(pixel_rect(
            egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h)),
            shot.pixels_per_point,
            width as i32,
            height as i32,
        )),
    };
    let (png, w, h) = remote::png_region(&pixels, width, height, region)?;
    if let Some(path) = &shot.path {
        state::create_parent(std::path::Path::new(path))?;
        state::storage::replace(std::path::Path::new(path), &png)
            .map_err(|err| format!("{path}: {err}"))?;
    }
    Ok(serde_json::json!({
        "width": w,
        "height": h,
        "path": shot.path,
        "pngBase64": remote::base64_encode(&png),
    }))
}

fn pixel_rect(
    rect: egui::Rect,
    pixels_per_point: f32,
    width: i32,
    height: i32,
) -> (i32, i32, i32, i32) {
    let x = (rect.min.x * pixels_per_point).round() as i32;
    let y = (rect.min.y * pixels_per_point).round() as i32;
    let right = (rect.max.x * pixels_per_point).round() as i32;
    let bottom = (rect.max.y * pixels_per_point).round() as i32;
    let x = x.clamp(0, width);
    let y = y.clamp(0, height);
    let right = right.clamp(x, width);
    let bottom = bottom.clamp(y, height);
    (x, y, right - x, bottom - y)
}

#[cfg(not(target_arch = "wasm32"))]
struct GuiArgs {
    /// `--version` or `-V`: print the version and exit.
    version: bool,
    control: Option<u16>,
    bridge: Option<u16>,
    file: Option<PathBuf>,
}

#[cfg(not(target_arch = "wasm32"))]
fn parse_gui(args: &[String]) -> Result<GuiArgs, String> {
    let mut control = std::env::var("FROXEL_CONTROL_PORT")
        .ok()
        .map(|text| parse_port(&text))
        .transpose()?;
    let mut bridge = std::env::var("FROXEL_BRIDGE_PORT")
        .ok()
        .map(|text| parse_port(&text))
        .transpose()?;
    let mut file = None;
    let mut version = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-V" | "--version" => version = true,
            "-h" | "--help" => {
                eprintln!(
                    "\
usage: froxel [--control PORT] [--bridge PORT] [file.vox]
       froxel --version
       froxel bridge --input <file.vox> [--port PORT]
       froxel mcp [--connect HOST:PORT|PORT] [--launch] [--watch]
       froxel run <tool> [--input <file.vox>] [--object <index|name>] [--out <file.vox>]
                  [--args <args.json>] [--json '<arguments>'] [--<argument> <value> ...]
       froxel run --list
       froxel run <tool> --help
       froxel voxrt --input <file.vox> [--dump]

froxel run runs any MCP tool with no window: render, preview, export_mesh,
bake_scene, carve_from_views, fit_to_views, import_mesh, and the rest
(froxel run --list). A tool that writes a file takes it as --path:

       froxel run render --input frog.vox --path frog.png --samples 64 --gpu true
       froxel run preview --input model.vox --path model.png --preset game
       froxel run export_mesh --input model.vox --path model.glb --color-atlas true
       froxel run bake_scene --scene scene.json --path level.glb
       froxel run deform --input in.vox --args deform.json --out out.vox
       froxel run fill_box --min 0,0,0 --max 7,7,7 --palette 5 --out box.vox

A box is x0..z1 or min and max ([x, y, z], inclusive) on every tool.
A file named on the command line that cannot be opened is an error: froxel
prints it and exits with status 1 instead of opening an empty scene."
                );
                std::process::exit(0);
            }
            "--control" => {
                i += 1;
                let text = args
                    .get(i)
                    .filter(|s| !s.starts_with('-'))
                    .ok_or_else(|| "--control needs a port".to_string())?;
                control = Some(parse_port(text)?);
            }
            "--bridge" => {
                i += 1;
                let text = args
                    .get(i)
                    .filter(|s| !s.starts_with('-'))
                    .ok_or_else(|| "--bridge needs a port".to_string())?;
                bridge = Some(parse_port(text)?);
            }
            other if other.starts_with('-') => return Err(format!("unknown argument `{other}`")),
            other => {
                if file.is_some() {
                    return Err(format!("unexpected argument `{other}`"));
                }
                file = Some(PathBuf::from(other));
            }
        }
        i += 1;
    }
    Ok(GuiArgs {
        version,
        control,
        bridge,
        file,
    })
}

/// What `froxel --version` prints.
#[cfg(not(target_arch = "wasm32"))]
fn version_line() -> String {
    format!("froxel {}", env!("CARGO_PKG_VERSION"))
}

/// Open the file named on the command line. Unlike File > Open, a file that
/// cannot be read is an error for the caller to report, not a status line
/// over the default scene.
#[cfg(not(target_arch = "wasm32"))]
fn open_start_file(session: &mut Session, path: &std::path::Path) -> Result<(), String> {
    session.open_vox(path)
}

#[cfg(not(target_arch = "wasm32"))]
fn parse_port(text: &str) -> Result<u16, String> {
    text.parse::<u16>()
        .map_err(|_| format!("port `{text}` is not a number"))
}

/// Load a system UI sans close to Godot's editor font (Inter), and the
/// bundled fonts (`bundled_fonts`).
///
/// San Francisco is the macOS UI face; the others are regular single-face
/// fallbacks. Collections are skipped so a hairline weight is not picked by
/// index. Returns false when no UI face is present, in which case the theme
/// uses a larger default size. The bundled fonts are installed either way.
fn install_ui_font(ctx: &egui::Context) -> bool {
    let mut fonts = bundled_fonts();
    let loaded = load_system_ui(&mut fonts);
    ctx.set_fonts(fonts);
    loaded
}

/// egui's own fonts, the Phosphor icon subset, and the Vietnamese letters
/// of Inter (`assets/fonts`), which egui's fonts lack: the faces every
/// platform has, under the system UI face [`load_system_ui`] adds.
fn bundled_fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "Phosphor".to_owned(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/icons/Phosphor.ttf"
        ))),
    );
    fonts.families.insert(
        egui::FontFamily::Name("Phosphor".into()),
        vec!["Phosphor".to_owned()],
    );
    fonts.font_data.insert(
        "Vietnamese".to_owned(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/fonts/InterVietnamese.ttf"
        ))),
    );
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        if let Some(faces) = fonts.families.get_mut(&family) {
            faces.push("Vietnamese".to_owned());
        }
    }
    fonts
}

#[cfg(test)]
thread_local! {
    /// Set by [`with_each_font`] on a test's own thread.
    static BUNDLED_FACES_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs a layout test with the UI face of this machine and once more with the
/// bundled faces alone, which are wider and larger. Windows, Linux, the
/// phones, and the browser have no other.
#[cfg(test)]
pub(crate) fn with_each_font(run: impl Fn(&str)) {
    for (faces, bundled) in [("the system's font", false), ("the bundled font", true)] {
        BUNDLED_FACES_ONLY.with(|only| only.set(bundled));
        run(faces);
    }
    BUNDLED_FACES_ONLY.with(|only| only.set(false));
}

fn load_system_ui(fonts: &mut egui::FontDefinitions) -> bool {
    #[cfg(test)]
    if BUNDLED_FACES_ONLY.with(std::cell::Cell::get) {
        return false;
    }
    const CANDIDATES: &[&str] = &[
        "/System/Library/Fonts/SFNS.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/System/Library/Fonts/Geneva.ttf",
        "/System/Library/Fonts/Supplemental/Verdana.ttf",
    ];
    for path in CANDIDATES {
        let Ok(bytes) = crate::fs::read(path) else {
            continue;
        };
        // TrueType outlines. egui panics on a face it cannot parse.
        if bytes.len() < 12 || bytes[0..4] != [0, 1, 0, 0] {
            continue;
        }
        fonts.font_data.insert(
            "UI".to_owned(),
            std::sync::Arc::new(egui::FontData::from_owned(bytes)),
        );
        if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            family.insert(0, "UI".to_owned());
        }
        return true;
    }
    false
}

fn apply_theme(ctx: &egui::Context) {
    // egui follows the system appearance by default and the visuals below
    // only apply to the active theme, so light mode showed stock light panels.
    ctx.set_theme(egui::Theme::Dark);
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(egui::SystemTheme::Dark));
    let font_loaded = install_ui_font(ctx);

    // Godot 4 default dark: blue-gray base, accent ~#4591fb.
    let panel = Color32::from_rgb(44, 51, 62);
    let window = Color32::from_rgb(36, 42, 52);
    let recessed = Color32::from_rgb(26, 31, 40);
    let faint = Color32::from_rgb(54, 62, 76);
    let button = Color32::from_rgb(62, 71, 86);
    let button_hover = Color32::from_rgb(80, 92, 110);
    let border = Color32::from_rgb(118, 132, 154);
    let border_soft = Color32::from_rgb(86, 98, 116);
    let text = Color32::from_rgb(230, 234, 242);
    let text_strong = Color32::from_rgb(246, 248, 252);
    let accent = Color32::from_rgb(69, 145, 251);

    let mut visuals = Visuals::dark();
    visuals.override_text_color = Some(text);
    visuals.window_fill = window;
    visuals.panel_fill = panel;
    visuals.extreme_bg_color = recessed;
    visuals.faint_bg_color = faint;
    visuals.code_bg_color = recessed;
    visuals.hyperlink_color = Color32::from_rgb(148, 196, 255);
    visuals.window_corner_radius = egui::CornerRadius::ZERO;
    visuals.window_stroke = egui::Stroke::new(1.0_f32, border_soft);
    visuals.menu_corner_radius = egui::CornerRadius::same(3);
    visuals.slider_trailing_fill = true;

    let radius = egui::CornerRadius::same(3);
    visuals.widgets.noninteractive.bg_fill = panel;
    visuals.widgets.noninteractive.weak_bg_fill = panel;
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, border_soft);
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, text);
    visuals.widgets.noninteractive.corner_radius = radius;

    visuals.widgets.inactive.bg_fill = button;
    visuals.widgets.inactive.weak_bg_fill = button;
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, border);
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, text_strong);
    visuals.widgets.inactive.corner_radius = radius;

    visuals.widgets.hovered.bg_fill = button_hover;
    visuals.widgets.hovered.weak_bg_fill = button_hover;
    visuals.widgets.hovered.bg_stroke =
        egui::Stroke::new(1.0_f32, Color32::from_rgb(168, 182, 204));
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.hovered.corner_radius = radius;
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = accent;
    visuals.widgets.active.weak_bg_fill = accent;
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, Color32::from_rgb(140, 190, 255));
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.corner_radius = radius;
    visuals.widgets.active.expansion = 0.0;

    visuals.widgets.open.bg_fill = Color32::from_rgb(48, 56, 70);
    visuals.widgets.open.weak_bg_fill = button;
    visuals.widgets.open.bg_stroke = egui::Stroke::new(1.0_f32, border);
    visuals.widgets.open.fg_stroke = egui::Stroke::new(1.0_f32, text_strong);
    visuals.widgets.open.corner_radius = radius;

    visuals.selection.bg_fill = accent;
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, Color32::WHITE);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 5.0);
    style.spacing.button_padding = egui::vec2(8.0, 3.0);
    // Godot's editor default is 14. Without a UI face, go larger so the
    // built-in font stays readable.
    let (body, small, mono) = if font_loaded {
        (14.0, 12.0, 13.0)
    } else {
        (16.0, 13.0, 14.0)
    };
    for (kind, size) in [
        (egui::TextStyle::Body, body),
        (egui::TextStyle::Button, body),
        (egui::TextStyle::Heading, body + 2.0),
        (egui::TextStyle::Small, small),
        (egui::TextStyle::Monospace, mono),
    ] {
        if let Some(font) = style.text_styles.get_mut(&kind) {
            font.size = size;
        }
    }
    ctx.set_style_of(egui::Theme::Dark, style);
}

#[cfg(test)]
#[path = "../tests/vendor.rs"]
mod vendor_tests;

#[cfg(test)]
#[path = "../tests/args.rs"]
mod args_tests;
