//! Finished-frame denoiser.
//!
//! Open Image Denoise (the neural denoiser Blender Cycles uses) is loaded at
//! run time, not linked: a build without its libraries still starts, and
//! keeps the tracer's edge-aware filter. [`load`] looks for the library in
//! `FROXEL_OIDN` (a folder or the library file), beside the executable, in
//! `lib/` and `../Frameworks/` (the macOS app), `../lib/froxel/lib/` (the deb,
//! rpm, and repository packages: the official libraries find each other by
//! the RPATH `$ORIGIN/../lib`, so their folder is named `lib`),
//! `../lib/froxel/` and `../lib/` (Linux packages), then where the system
//! loader looks
//! (`tools/fetch_oidn.py` puts the release libraries there). On Android the
//! APK carries them beside `libfroxel.so` under their plain names
//! (`packaging/android/oidn.sh`), and the loader finds them by name in the
//! app's native library folder. The iOS app embeds one
//! `Frameworks/OpenImageDenoise.framework` (`packaging/ios/bundle.sh`) with
//! the CPU and Metal devices linked in.
//!
//! OIDN gets the frame's mean colour and the albedo and normal averaged over
//! the same samples, and filters the colour with `cleanAux`, the
//! highest-quality mode the OIDN documentation describes. The guides of a
//! voxel scene are noise-free already: the first hit of a camera ray does not
//! depend on the sample, and smooth glass is looked through along its one
//! refracted ray. Only a lens (`aperture` above 0) makes them noisy; then
//! OIDN prefilters them first, one pass each ([`noisy_guides`]). Each of
//! those passes costs as much as the colour pass, so leaving them out makes
//! a denoise about three times faster with the same picture.
//!
//! The device, its buffers, and the committed filters are kept for the next
//! frame of the same size: a `frames` or `turntable` sequence builds them
//! once and then only uploads, executes, and reads back.

use crate::trace::Image;
use std::ffi::{c_char, c_void, CStr};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// Which denoiser `denoise` runs. `Auto` is Open Image Denoise when it loads,
/// else the edge-aware filter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Denoiser {
    #[default]
    Auto,
    Oidn,
    Filter,
}

impl Denoiser {
    pub const ALL: [Denoiser; 3] = [Denoiser::Auto, Denoiser::Oidn, Denoiser::Filter];

    pub fn key(self) -> &'static str {
        match self {
            Denoiser::Auto => "auto",
            Denoiser::Oidn => "oidn",
            Denoiser::Filter => "filter",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Denoiser::Auto => tr!("Auto"),
            Denoiser::Oidn => tr!("Open Image Denoise"),
            Denoiser::Filter => tr!("Edge filter"),
        }
    }

    pub fn parse(text: &str) -> Result<Denoiser, String> {
        Denoiser::ALL
            .into_iter()
            .find(|denoiser| denoiser.key() == text)
            .ok_or_else(|| "denoiser must be 'auto', 'oidn', or 'filter'".to_string())
    }
}

/// Open Image Denoise's `quality`: how much network it runs. Fast is about
/// half the time of High (on a phone CPU, 3.9 s against 7.5 s at 640 x 480)
/// with a little less fine detail; Balanced is between on a GPU device and
/// the same as High on a CPU (OIDN 2.5).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Quality {
    #[default]
    High,
    Balanced,
    Fast,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::High, Quality::Balanced, Quality::Fast];

    pub fn key(self) -> &'static str {
        match self {
            Quality::High => "high",
            Quality::Balanced => "balanced",
            Quality::Fast => "fast",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Quality::High => tr!("High"),
            Quality::Balanced => tr!("Balanced"),
            Quality::Fast => tr!("Fast"),
        }
    }

    pub fn parse(text: &str) -> Result<Quality, String> {
        Quality::ALL
            .into_iter()
            .find(|quality| quality.key() == text)
            .ok_or_else(|| "denoiseQuality must be 'high', 'balanced', or 'fast'".to_string())
    }

    /// `OIDNQuality` (oidn.h).
    fn oidn(self) -> i32 {
        match self {
            Quality::Fast => 4,
            Quality::Balanced => 5,
            Quality::High => 6,
        }
    }
}

/// What a frame with `denoise` and `choice` runs: `Some(true)` for Open
/// Image Denoise, `Some(false)` for the edge filter, `None` when denoise is
/// off.
pub fn runs_oidn(denoise: bool, choice: Denoiser) -> Option<bool> {
    if !denoise {
        return None;
    }
    // `oidn` that did not load is refused by [`check`] before a render; the
    // window falls back to the filter and the Render panel says why.
    Some(choice != Denoiser::Filter && available())
}

/// Whether the session's frames go through Open Image Denoise.
pub fn uses_oidn(session: &crate::state::Session) -> bool {
    runs_oidn(session.denoise, session.denoiser) == Some(true)
}

/// The reply's `denoiser`: `oidn`, `filter`, or `off`.
pub fn ran(denoise: bool, choice: Denoiser) -> &'static str {
    match runs_oidn(denoise, choice) {
        None => "off",
        Some(true) => "oidn",
        Some(false) => "filter",
    }
}

/// An error when `choice` asks for Open Image Denoise and it did not load.
pub fn check(denoise: bool, choice: Denoiser) -> Result<(), String> {
    if denoise && choice == Denoiser::Oidn {
        if let Err(err) = load() {
            return Err(format!("denoiser 'oidn': {err}"));
        }
    }
    Ok(())
}

pub fn available() -> bool {
    load().is_ok()
}

/// Load the library on a thread of its own, so the first frame that asks
/// does not wait for it: a phone reads OIDN's 50 MB of weights for seconds.
#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn preload() {
    std::thread::spawn(|| {
        let loaded = load();
        // The phones' log file (main.rs); a desktop names it in the Render panel.
        #[cfg(any(target_os = "ios", target_os = "android"))]
        if let Err(err) = loaded {
            log::warn!("Open Image Denoise is not loaded: {err}");
        }
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        let _ = loaded;
    });
}

/// Whether the library loaded, without waiting: `None` while [`preload`]
/// is still loading it, or before anything asked.
pub fn loaded() -> Option<bool> {
    if cfg!(target_arch = "wasm32") {
        return Some(false);
    }
    OIDN.get().map(Result::is_ok)
}

/// The denoiser `Auto` picks, for the Render panel.
pub fn name() -> String {
    match load() {
        Ok(oidn) => trf!("Open Image Denoise {0} ({1})", oidn.version, oidn.device),
        Err(_) => tr!("edge filter").into(),
    }
}

pub fn hover() -> String {
    match load() {
        Ok(oidn) => trf!(
            "Open Image Denoise on the finished frame, guided by the albedo and normal averaged over its samples (prefiltered with a lens, Aperture above 0). The viewport switches to it when Samples is reached. Loaded from {0}.",
            oidn.path.display()
        ),
        Err(err) => trf!(
            "Edge-aware filter on the finished frame. Open Image Denoise is used when its library is found ({0}); python3 tools/fetch_oidn.py <folder of the froxel binary> puts it there.",
            err
        ),
    }
}

/// Whether the session's denoiser guides carry noise and are prefiltered:
/// with a lens, whose rays start at a random point of the aperture.
pub fn noisy_guides(session: &crate::state::Session) -> bool {
    session.aperture > 0.0
}

pub fn denoise_image(
    image: &Image,
    prefilter: bool,
    quality: Quality,
) -> Result<Vec<[f32; 3]>, String> {
    let mut color = image.mean();
    let (albedo, normal) = image.aux();
    denoise_buffers(
        &mut color,
        &albedo,
        &normal,
        image.width,
        image.height,
        prefilter,
        quality,
    )?;
    Ok(color)
}

/// Denoise `color` in place with Open Image Denoise. `albedo` and `normal`
/// are the guides averaged over the same samples; with `prefilter` they are
/// denoised before the colour pass ([`noisy_guides`]). `quality` is OIDN's
/// filter quality for every pass.
pub fn denoise_buffers(
    color: &mut [[f32; 3]],
    albedo: &[[f32; 3]],
    normal: &[[f32; 3]],
    width: u32,
    height: u32,
    prefilter: bool,
    quality: Quality,
) -> Result<(), String> {
    let count = (width as usize).saturating_mul(height as usize);
    if count == 0 || color.len() != count || albedo.len() != count || normal.len() != count {
        return Err("denoiser guides do not match the frame".into());
    }
    load()?.run(
        color,
        albedo,
        normal,
        [width as usize, height as usize],
        prefilter,
        quality,
    )
}

// The OIDN 2 C API (OpenImageDenoise/oidn.h), the part Froxel calls.
type Handle = *mut c_void;
const DEVICE_DEFAULT: i32 = 0;
const DEVICE_CPU: i32 = 1;
const FORMAT_FLOAT3: i32 = 3;
const INPUT_SCALE: f32 = 1.0;

struct Api {
    new_device: unsafe extern "C" fn(i32) -> Handle,
    commit_device: unsafe extern "C" fn(Handle),
    release_device: unsafe extern "C" fn(Handle),
    device_error: unsafe extern "C" fn(Handle, *mut *const c_char) -> i32,
    device_int: unsafe extern "C" fn(Handle, *const c_char) -> i32,
    new_buffer: unsafe extern "C" fn(Handle, usize) -> Handle,
    write_buffer: unsafe extern "C" fn(Handle, usize, usize, *const c_void),
    read_buffer: unsafe extern "C" fn(Handle, usize, usize, *mut c_void),
    release_buffer: unsafe extern "C" fn(Handle),
    new_filter: unsafe extern "C" fn(Handle, *const c_char) -> Handle,
    set_image:
        unsafe extern "C" fn(Handle, *const c_char, Handle, i32, usize, usize, usize, usize, usize),
    set_bool: unsafe extern "C" fn(Handle, *const c_char, bool),
    set_int: unsafe extern "C" fn(Handle, *const c_char, i32),
    set_float: unsafe extern "C" fn(Handle, *const c_char, f32),
    commit_filter: unsafe extern "C" fn(Handle),
    execute_filter: unsafe extern "C" fn(Handle),
    release_filter: unsafe extern "C" fn(Handle),
}

/// A loaded library, its committed device, and the filters of the last
/// frame size. Calls go through the mutex: one denoise at a time.
pub struct Oidn {
    api: Api,
    state: Mutex<State>,
    pub path: PathBuf,
    pub version: String,
    /// `cpu`, `metal`, `cuda`, `hip`, or `sycl`.
    pub device: &'static str,
    #[cfg(not(target_arch = "wasm32"))]
    _library: libloading::Library,
}

// SAFETY: the device and filter handles are only touched under the mutex, and OIDN
// devices may be used from any thread.
unsafe impl Send for Oidn {}
unsafe impl Sync for Oidn {}

static OIDN: OnceLock<Result<Oidn, String>> = OnceLock::new();

/// The library, loaded once per process.
pub fn load() -> Result<&'static Oidn, String> {
    OIDN.get_or_init(open).as_ref().map_err(|err| err.clone())
}

#[cfg(target_os = "macos")]
const FILE: &str = "libOpenImageDenoise.2.dylib";
#[cfg(target_os = "windows")]
const FILE: &str = "OpenImageDenoise.dll";
// An APK holds only plain lib*.so names (tools/build_oidn.py, Android).
#[cfg(target_os = "android")]
const FILE: &str = "libOpenImageDenoise.so";
// One framework of the static libraries (tools/build_oidn.py, iOS): an iOS
// app embeds frameworks, not loose libraries.
#[cfg(target_os = "ios")]
const FILE: &str = "OpenImageDenoise.framework/OpenImageDenoise";
#[cfg(not(any(
    target_os = "macos",
    target_os = "windows",
    target_os = "android",
    target_os = "ios"
)))]
const FILE: &str = "libOpenImageDenoise.so.2";

/// Where the library is looked for, in order.
pub fn candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(value) = std::env::var_os("FROXEL_OIDN").filter(|value| !value.is_empty()) {
        let path = PathBuf::from(value);
        if path.is_dir() {
            out.push(path.join(FILE));
            out.push(path.join("lib").join(FILE));
            out.push(path.join("bin").join(FILE));
        } else {
            out.push(path);
        }
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.canonicalize().ok())
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        out.push(dir.join(FILE));
        out.push(dir.join("lib").join(FILE));
        out.push(dir.join("../Frameworks").join(FILE));
        // The iOS app: Froxel.app/froxel beside Froxel.app/Frameworks.
        out.push(dir.join("Frameworks").join(FILE));
        out.push(dir.join("../lib/froxel/lib").join(FILE));
        out.push(dir.join("../lib/froxel").join(FILE));
        out.push(dir.join("../lib").join(FILE));
        // Test binaries run from target/<profile>/deps.
        out.push(dir.join("..").join(FILE));
    }
    if cfg!(target_os = "macos") {
        out.push(PathBuf::from("/opt/homebrew/lib").join(FILE));
        out.push(PathBuf::from("/usr/local/lib").join(FILE));
    }
    // The system loader's own search (LD_LIBRARY_PATH, ldconfig, PATH).
    out.push(PathBuf::from(FILE));
    out
}

fn open() -> Result<Oidn, String> {
    if cfg!(target_arch = "wasm32") {
        return Err("a browser loads no libraries".into());
    }
    if std::env::var_os("FROXEL_NO_OIDN").is_some() {
        return Err("FROXEL_NO_OIDN is set".into());
    }
    let mut last = format!("{FILE} not found");
    for path in candidates() {
        let bare = path.components().count() == 1;
        if !bare && !path.exists() {
            continue;
        }
        match open_at(&path) {
            Ok(oidn) => return Ok(oidn),
            Err(err) => last = err,
        }
    }
    Err(last)
}

#[cfg(target_arch = "wasm32")]
fn open_at(_: &Path) -> Result<Oidn, String> {
    Err(format!("{FILE} not found"))
}

#[cfg(not(target_arch = "wasm32"))]
fn open_at(path: &Path) -> Result<Oidn, String> {
    // SAFETY: loading runs the library's initialisers; OIDN's are plain.
    let library = unsafe { libloading::Library::new(path) }
        .map_err(|err| format!("{}: {err}", path.display()))?;
    macro_rules! sym {
        ($name:literal) => {
            // SAFETY: the signatures are those of oidn.h for OIDN 2.
            *unsafe { library.get(concat!($name, "\0").as_bytes()) }
                .map_err(|err| format!("{}: {}: {err}", path.display(), $name))?
        };
    }
    let api = Api {
        new_device: sym!("oidnNewDevice"),
        commit_device: sym!("oidnCommitDevice"),
        release_device: sym!("oidnReleaseDevice"),
        device_error: sym!("oidnGetDeviceError"),
        device_int: sym!("oidnGetDeviceInt"),
        new_buffer: sym!("oidnNewBuffer"),
        write_buffer: sym!("oidnWriteBuffer"),
        read_buffer: sym!("oidnReadBuffer"),
        release_buffer: sym!("oidnReleaseBuffer"),
        new_filter: sym!("oidnNewFilter"),
        set_image: sym!("oidnSetFilterImage"),
        set_bool: sym!("oidnSetFilterBool"),
        set_int: sym!("oidnSetFilterInt"),
        set_float: sym!("oidnSetFilterFloat"),
        commit_filter: sym!("oidnCommitFilter"),
        execute_filter: sym!("oidnExecuteFilter"),
        release_filter: sym!("oidnReleaseFilter"),
    };
    // The fastest device OIDN finds (Metal on Apple silicon), else the CPU.
    let mut failure = String::new();
    for kind in [DEVICE_DEFAULT, DEVICE_CPU] {
        // SAFETY: plain OIDN calls on a handle this function owns.
        unsafe {
            let device = (api.new_device)(kind);
            if device.is_null() {
                failure = last_error(&api, std::ptr::null_mut())
                    .unwrap_or_else(|| "no Open Image Denoise device".into());
                continue;
            }
            (api.commit_device)(device);
            if let Some(err) = last_error(&api, device) {
                (api.release_device)(device);
                failure = err;
                continue;
            }
            let int = |name: &CStr| (api.device_int)(device, name.as_ptr());
            let version = format!(
                "{}.{}.{}",
                int(c"versionMajor"),
                int(c"versionMinor"),
                int(c"versionPatch")
            );
            let kind_name = match int(c"type") {
                1 => "cpu",
                2 => "sycl",
                3 => "cuda",
                4 => "hip",
                5 => "metal",
                _ => "device",
            };
            return Ok(Oidn {
                api,
                state: Mutex::new(State {
                    device,
                    filters: None,
                }),
                path: path.to_path_buf(),
                version,
                device: kind_name,
                _library: library,
            });
        }
    }
    Err(format!("{}: {failure}", path.display()))
}

/// The device's pending error, cleared, or `None`.
///
/// # Safety
/// `device` is null or a live device of `api`.
unsafe fn last_error(api: &Api, device: Handle) -> Option<String> {
    let mut message: *const c_char = std::ptr::null();
    let code = (api.device_error)(device, &mut message);
    if code == 0 {
        return None;
    }
    let text = if message.is_null() {
        String::new()
    } else {
        CStr::from_ptr(message).to_string_lossy().into_owned()
    };
    Some(format!("Open Image Denoise error {code}: {text}"))
}

/// The buffers and committed filters of one frame size: the albedo and
/// normal prefilters and the colour filter that reads them. Committing a
/// filter builds its network for the size (most of a denoise on a GPU
/// device), so a sequence of frames of one size commits once and then only
/// writes the buffers and executes.
#[derive(Clone, Copy)]
struct Filters {
    width: usize,
    height: usize,
    quality: Quality,
    color: Handle,
    albedo: Handle,
    normal: Handle,
    albedo_filter: Handle,
    normal_filter: Handle,
    color_filter: Handle,
}

/// The device and the [`Filters`] of the last frame size, under one lock.
struct State {
    device: Handle,
    filters: Option<Filters>,
}

impl State {
    /// Release the cached filters and buffers.
    ///
    /// # Safety
    /// The handles in `filters` belong to `api`'s device.
    unsafe fn forget(&mut self, api: &Api) {
        if let Some(filters) = self.filters.take() {
            for filter in [
                filters.albedo_filter,
                filters.normal_filter,
                filters.color_filter,
            ] {
                if !filter.is_null() {
                    (api.release_filter)(filter);
                }
            }
            for buffer in [filters.color, filters.albedo, filters.normal] {
                if !buffer.is_null() {
                    (api.release_buffer)(buffer);
                }
            }
        }
    }
}

impl Oidn {
    /// The cached filters for `width` x `height` at `quality`, built and
    /// committed when either changed.
    ///
    /// # Safety
    /// `state.device` is this library's live device.
    unsafe fn filters_for<'a>(
        &self,
        state: &'a mut State,
        width: usize,
        height: usize,
        quality: Quality,
    ) -> Result<&'a Filters, String> {
        let api = &self.api;
        if state
            .filters
            .as_ref()
            .is_some_and(|f| f.width == width && f.height == height && f.quality == quality)
        {
            return Ok(state.filters.as_ref().expect("checked above"));
        }
        state.forget(api);
        let device = state.device;
        let bytes = width * height * 12;
        let error = |what: &str| {
            last_error(api, device).unwrap_or_else(|| format!("Open Image Denoise: no {what}"))
        };
        let mut filters = Filters {
            width,
            height,
            quality,
            color: std::ptr::null_mut(),
            albedo: std::ptr::null_mut(),
            normal: std::ptr::null_mut(),
            albedo_filter: std::ptr::null_mut(),
            normal_filter: std::ptr::null_mut(),
            color_filter: std::ptr::null_mut(),
        };
        // Stored before anything can fail, so `forget` releases what was made.
        let built = (|| -> Result<Filters, String> {
            for slot in [&mut filters.color, &mut filters.albedo, &mut filters.normal] {
                *slot = (api.new_buffer)(device, bytes);
                if slot.is_null() {
                    return Err(error("buffer"));
                }
            }
            let image = |filter: Handle, slot: &CStr, buffer: Handle| {
                (api.set_image)(
                    filter,
                    slot.as_ptr(),
                    buffer,
                    FORMAT_FLOAT3,
                    width,
                    height,
                    0,
                    0,
                    0,
                );
            };
            let new_filter = || {
                let filter = (api.new_filter)(device, c"RT".as_ptr());
                if filter.is_null() {
                    Err(error("RT filter"))
                } else {
                    Ok(filter)
                }
            };
            // Prefilter the guides in place, then the colour with them.
            filters.albedo_filter = new_filter()?;
            image(filters.albedo_filter, c"albedo", filters.albedo);
            image(filters.albedo_filter, c"output", filters.albedo);
            filters.normal_filter = new_filter()?;
            image(filters.normal_filter, c"normal", filters.normal);
            image(filters.normal_filter, c"output", filters.normal);
            filters.color_filter = new_filter()?;
            image(filters.color_filter, c"color", filters.color);
            image(filters.color_filter, c"albedo", filters.albedo);
            image(filters.color_filter, c"normal", filters.normal);
            image(filters.color_filter, c"output", filters.color);
            (api.set_bool)(filters.color_filter, c"hdr".as_ptr(), true);
            // A fixed scale, not OIDN's autoexposure of the whole frame: the
            // sky or a background behind the model then cannot change the
            // model, nor a turning model the next frame's exposure. Froxel's
            // linear colour is already on the scale its ACES tonemap expects.
            (api.set_float)(filters.color_filter, c"inputScale".as_ptr(), INPUT_SCALE);
            // The guides are noise-free (prefiltered when they are not).
            (api.set_bool)(filters.color_filter, c"cleanAux".as_ptr(), true);
            for filter in [
                filters.albedo_filter,
                filters.normal_filter,
                filters.color_filter,
            ] {
                (api.set_int)(filter, c"quality".as_ptr(), quality.oidn());
                (api.commit_filter)(filter);
            }
            if let Some(err) = last_error(api, device) {
                return Err(err);
            }
            Ok(filters)
        })();
        match built {
            Ok(filters) => Ok(state.filters.insert(filters)),
            Err(err) => {
                state.filters = Some(filters);
                state.forget(api);
                Err(err)
            }
        }
    }

    fn run(
        &self,
        color: &mut [[f32; 3]],
        albedo: &[[f32; 3]],
        normal: &[[f32; 3]],
        [width, height]: [usize; 2],
        prefilter: bool,
        quality: Quality,
    ) -> Result<(), String> {
        let mut state = self.state.lock().unwrap_or_else(|err| err.into_inner());
        let api = &self.api;
        let bytes = width * height * 12;
        // SAFETY: the device and the cached handles are used under the lock
        // only; the buffers are `bytes` long and the slices exactly width *
        // height pixels of three f32.
        unsafe {
            let device = state.device;
            let result = (|| -> Result<(), String> {
                let filters = self.filters_for(&mut state, width, height, quality)?;
                (api.write_buffer)(filters.color, 0, bytes, color.as_ptr().cast());
                (api.write_buffer)(filters.albedo, 0, bytes, albedo.as_ptr().cast());
                (api.write_buffer)(filters.normal, 0, bytes, normal.as_ptr().cast());
                if prefilter {
                    (api.execute_filter)(filters.albedo_filter);
                    (api.execute_filter)(filters.normal_filter);
                }
                (api.execute_filter)(filters.color_filter);
                (api.read_buffer)(filters.color, 0, bytes, color.as_mut_ptr().cast());
                match last_error(api, device) {
                    Some(err) => Err(err),
                    None => Ok(()),
                }
            })();
            if result.is_err() {
                // Built again on the next frame rather than trusted.
                state.forget(api);
            }
            result
        }
    }
}

impl Drop for Oidn {
    fn drop(&mut self) {
        let state = self.state.get_mut().unwrap_or_else(|err| err.into_inner());
        // SAFETY: the device and its filters were created by this library
        // and are released once.
        unsafe {
            state.forget(&self.api);
            (self.api.release_device)(state.device);
        }
    }
}

#[cfg(test)]
#[path = "../tests/denoise.rs"]
mod tests;
