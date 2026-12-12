//! Finished-frame denoiser.
//!
//! Open Image Denoise (the neural denoiser Blender Cycles uses) is loaded at
//! run time, not linked: a build without its libraries still starts, and
//! keeps the tracer's edge-aware filter. [`load`] looks for the library in
//! `FROXEL_OIDN` (a folder or the library file), beside the executable, in
//! `lib/` and `../Frameworks/` (the macOS app), `../lib/froxel/` and `../lib/`
//! (Linux packages), then where the system loader looks
//! (`tools/fetch_oidn.py` puts the release libraries there).
//!
//! OIDN gets the frame's mean colour and the albedo and normal averaged over
//! the same samples. Those guides are prefiltered by OIDN itself first (one
//! pass each), then the colour is filtered with `cleanAux`, which is the
//! highest-quality mode the OIDN documentation describes.

use crate::trace::Image;
use std::ffi::{c_char, c_void, CStr, CString};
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
            Denoiser::Auto => "Auto",
            Denoiser::Oidn => "Open Image Denoise",
            Denoiser::Filter => "Edge filter",
        }
    }

    pub fn parse(text: &str) -> Result<Denoiser, String> {
        Denoiser::ALL
            .into_iter()
            .find(|denoiser| denoiser.key() == text)
            .ok_or_else(|| "denoiser must be 'auto', 'oidn', or 'filter'".to_string())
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

/// The denoiser `Auto` picks, for the Render panel.
pub fn name() -> String {
    match load() {
        Ok(oidn) => format!("Open Image Denoise {} ({})", oidn.version, oidn.device),
        Err(_) => "edge filter".into(),
    }
}

pub fn hover() -> String {
    match load() {
        Ok(oidn) => format!(
            "Open Image Denoise on the finished frame, guided by the albedo and normal averaged over its samples (prefiltered). The viewport switches to it when Samples is reached. Loaded from {}.",
            oidn.path.display()
        ),
        Err(err) => format!(
            "Edge-aware filter on the finished frame. Open Image Denoise is used when its library is found ({err}); python3 tools/fetch_oidn.py <folder of the froxel binary> puts it there."
        ),
    }
}

pub fn denoise_image(image: &Image) -> Result<Vec<[f32; 3]>, String> {
    let mut color = image.mean();
    let (albedo, normal) = image.aux();
    denoise_buffers(&mut color, &albedo, &normal, image.width, image.height)?;
    Ok(color)
}

/// Denoise `color` in place with Open Image Denoise. `albedo` and `normal`
/// are the guides averaged over the same samples; they are prefiltered
/// before the colour pass.
pub fn denoise_buffers(
    color: &mut [[f32; 3]],
    albedo: &[[f32; 3]],
    normal: &[[f32; 3]],
    width: u32,
    height: u32,
) -> Result<(), String> {
    let count = (width as usize).saturating_mul(height as usize);
    if count == 0 || color.len() != count || albedo.len() != count || normal.len() != count {
        return Err("denoiser guides do not match the frame".into());
    }
    load()?.run(color, albedo, normal, width as usize, height as usize)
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
    set_float: unsafe extern "C" fn(Handle, *const c_char, f32),
    commit_filter: unsafe extern "C" fn(Handle),
    execute_filter: unsafe extern "C" fn(Handle),
    release_filter: unsafe extern "C" fn(Handle),
}

/// A loaded library and its committed device. Calls go through the mutex:
/// one denoise at a time.
pub struct Oidn {
    api: Api,
    handle: Mutex<usize>,
    pub path: PathBuf,
    pub version: String,
    /// `cpu`, `metal`, `cuda`, `hip`, or `sycl`.
    pub device: &'static str,
    _library: libloading::Library,
}

// SAFETY: the device handle is only touched under the mutex, and OIDN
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
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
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
                handle: Mutex::new(device as usize),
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

impl Oidn {
    fn run(
        &self,
        color: &mut [[f32; 3]],
        albedo: &[[f32; 3]],
        normal: &[[f32; 3]],
        width: usize,
        height: usize,
    ) -> Result<(), String> {
        let guard = self.handle.lock().unwrap_or_else(|err| err.into_inner());
        let device = *guard as Handle;
        let api = &self.api;
        let bytes = width * height * 12;
        let name = |text: &str| CString::new(text).expect("filter name");
        let (color_name, albedo_name, normal_name, output_name) = (
            name("color"),
            name("albedo"),
            name("normal"),
            name("output"),
        );
        // SAFETY: every handle below is created here, used under the lock,
        // and released before returning; buffers are `bytes` long and the
        // slices are exactly width * height pixels of three f32.
        unsafe {
            let mut buffers = Vec::new();
            let mut filters = Vec::new();
            let result = (|| -> Result<(), String> {
                let mut upload = |pixels: &[[f32; 3]]| -> Result<Handle, String> {
                    let buffer = (api.new_buffer)(device, bytes);
                    if buffer.is_null() {
                        return Err(last_error(api, device)
                            .unwrap_or_else(|| "Open Image Denoise: no buffer".into()));
                    }
                    buffers.push(buffer);
                    (api.write_buffer)(buffer, 0, bytes, pixels.as_ptr().cast());
                    Ok(buffer)
                };
                let color_buf = upload(color)?;
                let albedo_buf = upload(albedo)?;
                let normal_buf = upload(normal)?;
                let mut filter = |inputs: &[(&CString, Handle)],
                                  output: Handle,
                                  hdr: bool,
                                  clean_aux: bool|
                 -> Result<(), String> {
                    let rt = name("RT");
                    let filter = (api.new_filter)(device, rt.as_ptr());
                    if filter.is_null() {
                        return Err(last_error(api, device)
                            .unwrap_or_else(|| "Open Image Denoise: no RT filter".into()));
                    }
                    filters.push(filter);
                    for (slot, buffer) in inputs {
                        let fmt = FORMAT_FLOAT3;
                        (api.set_image)(
                            filter,
                            slot.as_ptr(),
                            *buffer,
                            fmt,
                            width,
                            height,
                            0,
                            0,
                            0,
                        );
                    }
                    (api.set_image)(
                        filter,
                        output_name.as_ptr(),
                        output,
                        FORMAT_FLOAT3,
                        width,
                        height,
                        0,
                        0,
                        0,
                    );
                    if hdr {
                        (api.set_bool)(filter, name("hdr").as_ptr(), true);
                        // A fixed scale, not OIDN's autoexposure of the whole
                        // frame: the sky or a background behind the model
                        // then cannot change the model, nor a turning model
                        // the next frame's exposure. Froxel's linear colour
                        // is already on the scale its ACES tonemap expects.
                        (api.set_float)(filter, name("inputScale").as_ptr(), INPUT_SCALE);
                    }
                    if clean_aux {
                        (api.set_bool)(filter, name("cleanAux").as_ptr(), true);
                    }
                    (api.commit_filter)(filter);
                    (api.execute_filter)(filter);
                    match last_error(api, device) {
                        Some(err) => Err(err),
                        None => Ok(()),
                    }
                };
                // Prefilter the guides in place, then the colour with them.
                filter(&[(&albedo_name, albedo_buf)], albedo_buf, false, false)?;
                filter(&[(&normal_name, normal_buf)], normal_buf, false, false)?;
                filter(
                    &[
                        (&color_name, color_buf),
                        (&albedo_name, albedo_buf),
                        (&normal_name, normal_buf),
                    ],
                    color_buf,
                    true,
                    true,
                )?;
                (api.read_buffer)(color_buf, 0, bytes, color.as_mut_ptr().cast());
                match last_error(api, device) {
                    Some(err) => Err(err),
                    None => Ok(()),
                }
            })();
            for filter in filters {
                (api.release_filter)(filter);
            }
            for buffer in buffers {
                (api.release_buffer)(buffer);
            }
            result
        }
    }
}

impl Drop for Oidn {
    fn drop(&mut self) {
        let device = *self.handle.lock().unwrap_or_else(|err| err.into_inner()) as Handle;
        // SAFETY: the device was created by this library and is released once.
        unsafe { (self.api.release_device)(device) };
    }
}

#[cfg(test)]
#[path = "../tests/denoise.rs"]
mod tests;
