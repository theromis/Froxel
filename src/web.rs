//! The browser version (`docs/web.md`): the page's start, and what the
//! window asks of a browser instead of a system. The files live in memory
//! (`crate::fs`); [`storage`] keeps them in the browser and [`files`] brings
//! them in and hands them out. `web/page.js` holds the JavaScript side.

mod files;
mod storage;

use std::cell::{Cell, RefCell};
use std::sync::Arc;

use wasm_bindgen::{JsCast, JsValue};

use crate::egui_wgpu::{WgpuSetup, WgpuSetupCreateNew};
use crate::state::Session;
use crate::wgpu;

pub(crate) use files::{export_file, export_folder, keep, pick, take_drops};
pub(crate) use storage::{refusal, release};

/// `web/page.js`.
mod page {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(module = "/web/page.js")]
    extern "C" {
        #[wasm_bindgen(catch)]
        pub(super) async fn load(owned: &str) -> Result<JsValue, JsValue>;
        pub(super) fn store(path: &str, bytes: &JsValue, time: f64, answer: &JsValue);
        pub(super) fn release(paths: &JsValue);
        pub(super) fn watch(changed: &JsValue);
        pub(super) fn persist();
        pub(super) fn pick(
            accept: &str,
            multiple: bool,
            label: &str,
            cancel: &str,
            picked: &JsValue,
            failed: &JsValue,
        );
        pub(super) fn download(name: &str, bytes: &js_sys::Uint8Array);
        pub(super) fn canvas() -> JsValue;
        pub(super) fn focus();
        #[wasm_bindgen(js_name = finePointer)]
        pub(super) fn fine_pointer() -> bool;
        pub(super) fn width() -> f32;
        pub(super) fn height() -> f32;
        pub(super) fn languages() -> String;
        pub(super) fn query() -> String;
        pub(crate) fn title(text: &str);
        #[wasm_bindgen(js_name = localTime)]
        pub(super) fn local_time(milliseconds: f64) -> String;
        pub(super) fn guard(value: bool);
        pub(super) async fn painted();
        pub(super) fn started();
        pub(super) fn stopped(reason: &str);
    }
}

pub(crate) use page::title;

thread_local! {
    /// To draw a frame when the browser answers.
    static CONTEXT: RefCell<Option<egui::Context>> = const { RefCell::new(None) };
    /// What waits for the next frame: a picked file, a failed write. A
    /// browser answers while the window may be drawing, so nothing touches
    /// the session before then.
    static READY: RefCell<Vec<Ready>> = const { RefCell::new(Vec::new()) };
    /// The GPU refused something since [`take_gpu_error`] last asked.
    static GPU_ERROR: Cell<bool> = const { Cell::new(false) };
}

type Ready = Box<dyn FnOnce(&mut Session)>;

/// Run `then` when the next frame begins.
fn on_next_frame(then: impl FnOnce(&mut Session) + 'static) {
    READY.with_borrow_mut(|ready| ready.push(Box::new(then)));
    CONTEXT.with_borrow(|context| {
        if let Some(context) = context {
            context.request_repaint();
        }
    });
}

pub(crate) fn main() {
    // Before eframe's own hook, which writes to the console and calls this.
    std::panic::set_hook(Box::new(|panic| page::stopped(&panic.to_string())));
    let _ = eframe::WebLogger::init(log::LevelFilter::Warn);
    wasm_bindgen_futures::spawn_local(async {
        if let Err(error) = start().await {
            page::stopped(&text(&error));
        }
    });
}

async fn start() -> Result<(), JsValue> {
    let kept = storage::load().await;
    crate::mobile::fit::choose(egui::vec2(page::width(), page::height()));
    let options = eframe::WebOptions {
        wgpu_options: crate::egui_wgpu::WgpuConfiguration {
            wgpu_setup: gpu(),
            ..Default::default()
        },
        ..Default::default()
    };
    let canvas = page::canvas().dyn_into()?;
    eframe::WebRunner::new()
        .start(
            canvas,
            options,
            Box::new(|cc| {
                CONTEXT.set(Some(cc.egui_ctx.clone()));
                // Firefox counts a wheel's notch as three lines. It moves 40
                // points in a native window.
                cc.egui_ctx
                    .options_mut(|options| options.input_options.line_scroll_speed = 40.0 / 3.0);
                if let Some(state) = &cc.wgpu_render_state {
                    watch_gpu(&state.device);
                }
                let mut session = Session::new();
                if let Err(error) = kept {
                    session.status = tr_fmt!("Could not read this browser's storage: {0}", error);
                }
                Ok(Box::new(crate::Shell::new(cc, session, None, None)))
            }),
        )
        .await?;
    page::focus();
    page::started();
    Ok(())
}

/// WebGPU, or WebGL 2 where the browser has none. `?webgl` in the address
/// asks for WebGL 2, to test it. The device gets what the adapter has: the
/// defaults ask for more than some phones give.
fn gpu() -> WgpuSetup {
    let mut setup = WgpuSetupCreateNew::without_display_handle();
    if page::query().split('&').any(|part| part == "webgl") {
        setup.instance_descriptor.backends = wgpu::Backends::GL;
    }
    setup.device_descriptor = Arc::new(|adapter| wgpu::DeviceDescriptor {
        label: Some("froxel device"),
        required_limits: adapter.limits(),
        ..Default::default()
    });
    WgpuSetup::CreateNew(setup)
}

/// Without these a refused buffer stops the editor on WebGL 2 and leaves a
/// black picture on WebGPU, and a page whose GPU is gone just stands still.
fn watch_gpu(device: &wgpu::Device) {
    device.on_uncaptured_error(Arc::new(|error| {
        log::error!("{error}");
        GPU_ERROR.set(true);
    }));
    device.set_device_lost_callback(|reason, message| {
        if reason != wgpu::DeviceLostReason::Destroyed {
            page::stopped(&format!("The browser took the GPU away. {message}"));
        }
    });
}

/// Whether the GPU refused something since the last call.
pub(crate) fn take_gpu_error() -> bool {
    GPU_ERROR.take()
}

/// After the browser has shown the frame being drawn now.
pub(crate) async fn painted() {
    page::painted().await;
}

/// Before the window draws a frame.
pub(crate) fn begin_frame(session: &mut Session) {
    crate::job::next_frame();
    for then in READY.take() {
        then(session);
    }
}

/// After it: hand out the exports and store what changed.
pub(crate) fn end_frame(session: &mut Session) {
    files::hand_over(session);
    storage::sync();
}

/// Let the browser ask before it closes the page, while the document has
/// changes or the browser has not taken a saved one.
pub(crate) fn guard(unsaved: bool) {
    page::guard(unsaved || storage::waiting());
}

/// The system's languages, best first.
pub(crate) fn languages() -> Vec<String> {
    page::languages().split(',').map(str::to_owned).collect()
}

/// `2026-12-24 09:05`, local time, of a time in seconds since 1970.
pub(crate) fn local_time(seconds: i64) -> String {
    page::local_time(seconds as f64 * 1000.0)
}

/// Something points finer than a finger does.
pub(crate) fn fine_pointer() -> bool {
    page::fine_pointer()
}

/// What a JavaScript error says.
fn text(error: &JsValue) -> String {
    error
        .as_string()
        .or_else(|| {
            let message = js_sys::Reflect::get(error, &"message".into()).ok()?;
            message.as_string().filter(|text| !text.is_empty())
        })
        .unwrap_or_else(|| format!("{error:?}"))
}
