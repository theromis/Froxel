//! Window frame times, for measuring the editor on a phone
//! (docs/editor-benchmark.md, "Frame times on a device").
//!
//! Off unless `FROXEL_FRAME_STATS` is set, or on Android the system
//! property `debug.froxel.frame_stats` is `1`
//! (`adb shell setprop debug.froxel.frame_stats 1`). On, every
//! [`REPORT`] drawn frames one line goes to standard error (on Android, the
//! log with tag `froxel`): the CPU time of the window's frame, the interval
//! between frames, the peak resident memory, and the code that asked for the
//! most of those frames (egui's repaint causes), to find what keeps an idle
//! window drawing. Intervals over [`IDLE`] are the window waiting for input
//! and are left out.

use crate::clock::Instant;
use std::collections::HashMap;

/// Frames in one report.
const REPORT: usize = 240;
/// An interval longer than this is the window idle, not a slow frame.
const IDLE: f64 = 0.25;

pub struct FrameStats {
    on: bool,
    last: Option<Instant>,
    /// CPU milliseconds of each frame's update.
    work: Vec<f64>,
    /// Milliseconds from one frame's start to the next.
    gaps: Vec<f64>,
    idle: usize,
    /// How many frames each `file:line` asked for.
    causes: HashMap<String, usize>,
}

impl FrameStats {
    pub fn new() -> Self {
        Self::with(enabled())
    }

    fn with(on: bool) -> Self {
        Self {
            on,
            last: None,
            work: Vec::with_capacity(if on { REPORT } else { 0 }),
            gaps: Vec::with_capacity(if on { REPORT } else { 0 }),
            idle: 0,
            causes: HashMap::new(),
        }
    }

    /// Count what asked for this frame.
    pub fn note(&mut self, causes: &[egui::RepaintCause]) {
        if !self.on {
            return;
        }
        let mut seen = Vec::new();
        for cause in causes {
            let file = cause.file.rsplit(['/', '\\']).next().unwrap_or(cause.file);
            let key = format!("{file}:{}", cause.line);
            if !seen.contains(&key) {
                *self.causes.entry(key.clone()).or_default() += 1;
                seen.push(key);
            }
        }
    }

    /// The start of a frame, when the report is on.
    pub fn begin(&mut self) -> Option<Instant> {
        if !self.on {
            return None;
        }
        let now = Instant::now();
        if let Some(last) = self.last.replace(now) {
            let gap = now.duration_since(last).as_secs_f64();
            if gap > IDLE {
                self.idle += 1;
            } else {
                self.gaps.push(gap * 1000.0);
            }
        }
        Some(now)
    }

    pub fn end(&mut self, started: Option<Instant>) {
        let Some(started) = started else {
            return;
        };
        self.work.push(started.elapsed().as_secs_f64() * 1000.0);
        if let Some(line) = self.report() {
            emit(&line);
        }
    }

    /// The report line once [`REPORT`] frames are in, and a fresh count.
    fn report(&mut self) -> Option<String> {
        if self.work.len() < REPORT {
            return None;
        }
        let work = summary(&mut self.work);
        let gaps = summary(&mut self.gaps);
        let mut causes: Vec<_> = self.causes.drain().collect();
        causes.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let asked = causes
            .iter()
            .take(3)
            .map(|(at, n)| format!("{at} x{n}"))
            .collect::<Vec<_>>()
            .join(", ");
        let line = format!(
            "froxel frames: {REPORT} frames, update ms p50 {:.2} p95 {:.2} max {:.2}; \
             interval ms p50 {:.2} p95 {:.2} max {:.2} ({} idle); peak {:.0} MiB; \
             asked by {}",
            work[0],
            work[1],
            work[2],
            gaps[0],
            gaps[1],
            gaps[2],
            self.idle,
            peak_mib(),
            if asked.is_empty() {
                "input"
            } else {
                asked.as_str()
            },
        );
        self.work.clear();
        self.gaps.clear();
        self.idle = 0;
        Some(line)
    }
}

/// p50, p95, and the largest value; zeros when there are none.
fn summary(values: &mut [f64]) -> [f64; 3] {
    if values.is_empty() {
        return [0.0; 3];
    }
    values.sort_by(f64::total_cmp);
    let at = |p: f64| values[((values.len() - 1) as f64 * p).round() as usize];
    [at(0.5), at(0.95), values[values.len() - 1]]
}

fn enabled() -> bool {
    if std::env::var_os("FROXEL_FRAME_STATS").is_some() {
        return true;
    }
    #[cfg(target_os = "android")]
    {
        android::property("debug.froxel.frame_stats").as_deref() == Some("1")
    }
    #[cfg(not(target_os = "android"))]
    false
}

/// Peak resident memory of the process in MiB, 0 where it is not known.
pub(crate) fn peak_mib() -> f64 {
    #[cfg(unix)]
    {
        let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
        if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) } != 0 {
            return 0.0;
        }
        let raw = usage.ru_maxrss as f64;
        // Bytes on Apple systems, KiB elsewhere.
        let bytes = if cfg!(target_vendor = "apple") {
            raw
        } else {
            raw * 1024.0
        };
        bytes / (1024.0 * 1024.0)
    }
    #[cfg(not(unix))]
    0.0
}

fn emit(line: &str) {
    #[cfg(target_os = "android")]
    android::log(line);
    #[cfg(not(target_os = "android"))]
    eprintln!("{line}");
}

#[cfg(target_os = "android")]
mod android {
    use std::ffi::{c_char, c_int, CStr, CString};

    #[link(name = "log")]
    extern "C" {
        fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
    }

    extern "C" {
        fn __system_property_get(name: *const c_char, value: *mut c_char) -> c_int;
    }

    /// Writes one line to the log at the info level.
    pub fn log(line: &str) {
        const INFO: c_int = 4;
        if let Ok(text) = CString::new(line) {
            unsafe { __android_log_write(INFO, c"froxel".as_ptr(), text.as_ptr()) };
        }
    }

    /// A system property's value, None when it is not set.
    pub fn property(name: &str) -> Option<String> {
        // PROP_VALUE_MAX is 92 bytes, the terminator included.
        let mut value = [0 as c_char; 92];
        let name = CString::new(name).ok()?;
        let len = unsafe { __system_property_get(name.as_ptr(), value.as_mut_ptr()) };
        if len <= 0 {
            return None;
        }
        let value = unsafe { CStr::from_ptr(value.as_ptr()) };
        Some(value.to_string_lossy().into_owned())
    }
}

#[cfg(test)]
#[path = "../tests/frame_stats.rs"]
mod tests;
