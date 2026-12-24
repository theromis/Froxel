//! Animated previews of a sprite sheet (MCP `export_sprite_animation`, the
//! Sprite Studio's Export animation…): one row source in one direction,
//! cut from the sheet frame by frame at the sheet's frame durations, as an
//! animated GIF, an animated WebP, an animated PNG, or an MP4 or WebM video
//! through `ffmpeg`. The frames are the sheet's pixels, so the preview
//! plays exactly what a game loading the PNG and its JSON would.

use std::io::Write as _;
use std::path::Path;

use crate::sprites::Sheet;

/// The pause a pose row's single frame shows for, in milliseconds.
pub const STILL_MS: u32 = 500;
/// The largest whole-number upscale.
pub const MAX_SCALE: u32 = 8;

/// Frames cut from a sheet, all one size.
#[derive(Clone, Debug, PartialEq)]
pub struct Animation {
    pub width: u32,
    pub height: u32,
    /// RGBA, row by row, one per frame.
    pub frames: Vec<Vec<u8>>,
    /// How long each frame shows, in milliseconds.
    pub delays_ms: Vec<u32>,
}

/// The file kinds a preview is written as, by its extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Gif,
    WebP,
    Apng,
    Mp4,
    WebM,
}

impl Format {
    pub fn of(path: &Path) -> Result<Format, String> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        Ok(match ext.as_str() {
            "gif" => Format::Gif,
            "webp" => Format::WebP,
            "png" | "apng" => Format::Apng,
            "mp4" => Format::Mp4,
            "webm" => Format::WebM,
            _ => return Err("path must end in .gif, .webp, .png, .mp4, or .webm".into()),
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Format::Gif => "gif",
            Format::WebP => "webp",
            Format::Apng => "apng",
            Format::Mp4 => "mp4",
            Format::WebM => "webm",
        }
    }
}

/// The frames of `source` (a clip's name, `current`, `rest`, or `pose`) in
/// column `direction`, in play order, each grown `scale` times with hard
/// pixel edges.
pub fn cut(sheet: &Sheet, source: &str, direction: u32, scale: u32) -> Result<Animation, String> {
    if direction >= sheet.directions {
        return Err(format!(
            "direction must be 0..{} for this sheet",
            sheet.directions
        ));
    }
    if !(1..=MAX_SCALE).contains(&scale) {
        return Err(format!("scale must be 1..={MAX_SCALE}"));
    }
    let mut picked: Vec<&crate::sprites::Frame> = sheet
        .frames
        .iter()
        .filter(|frame| frame.source == source && frame.direction == direction)
        .collect();
    if picked.is_empty() {
        let mut sources: Vec<&str> = sheet.frames.iter().map(|f| f.source.as_str()).collect();
        sources.dedup();
        return Err(format!(
            "no row source `{source}`; the sheet has {}",
            sources.join(", ")
        ));
    }
    picked.sort_by_key(|frame| frame.step);
    let [w, h] = sheet.cell;
    let (width, height) = (w * scale, h * scale);
    let frames = picked
        .iter()
        .map(|frame| {
            let mut out = Vec::with_capacity((width * height * 4) as usize);
            for y in 0..height {
                let row = (frame.y + y / scale) * sheet.width;
                for x in 0..width {
                    let at = ((row + frame.x + x / scale) * 4) as usize;
                    out.extend_from_slice(&sheet.rgba[at..at + 4]);
                }
            }
            out
        })
        .collect();
    let delays_ms = picked
        .iter()
        .map(|frame| {
            if frame.duration_ms == 0 {
                STILL_MS
            } else {
                frame.duration_ms
            }
        })
        .collect();
    Ok(Animation {
        width,
        height,
        frames,
        delays_ms,
    })
}

/// Write `animation` to `path` as its extension says, looping forever. A
/// video has no alpha: its frames are laid over `background`. The file is
/// staged beside `path` and moved into place once complete.
pub fn write(animation: &Animation, path: &Path, background: [u8; 3]) -> Result<Format, String> {
    let format = Format::of(path)?;
    let folder = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    crate::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let bytes = match format {
        Format::Gif => gif_bytes(animation)?,
        Format::WebP => webp_bytes(animation)?,
        Format::Apng => apng_bytes(animation)?,
        Format::Mp4 | Format::WebM => video_bytes(animation, format, background)?,
    };
    let mut staged = crate::fs::NamedTempFile::new_in(folder)
        .map_err(|e| format!("{}: {e}", folder.display()))?;
    staged.write_all(&bytes).map_err(|e| e.to_string())?;
    staged
        .persist(path)
        .map_err(|e| format!("{}: {}", path.display(), e.error))?;
    Ok(format)
}

fn gif_bytes(animation: &Animation) -> Result<Vec<u8>, String> {
    let (w, h) = (
        u16::try_from(animation.width).map_err(|_| "the frame is too wide for a GIF")?,
        u16::try_from(animation.height).map_err(|_| "the frame is too tall for a GIF")?,
    );
    let mut bytes = Vec::new();
    {
        let mut encoder = gif::Encoder::new(&mut bytes, w, h, &[]).map_err(|e| e.to_string())?;
        encoder
            .set_repeat(gif::Repeat::Infinite)
            .map_err(|e| e.to_string())?;
        for (rgba, delay) in animation.frames.iter().zip(&animation.delays_ms) {
            let mut pixels = rgba.clone();
            // A GIF pixel is opaque or clear: half-covered edges keep their colour.
            for pixel in pixels.as_chunks_mut::<4>().0 {
                pixel[3] = if pixel[3] >= 128 { 255 } else { 0 };
            }
            let mut frame = gif::Frame::from_rgba_speed(w, h, &mut pixels, 10);
            // GIF delays are hundredths of a second.
            frame.delay = ((delay + 5) / 10).max(1) as u16;
            frame.dispose = gif::DisposalMethod::Background;
            encoder.write_frame(&frame).map_err(|e| e.to_string())?;
        }
    }
    Ok(bytes)
}

fn apng_bytes(animation: &Animation) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, animation.width, animation.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .set_animated(animation.frames.len() as u32, 0)
            .map_err(|e| e.to_string())?;
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        for (rgba, delay) in animation.frames.iter().zip(&animation.delays_ms) {
            writer
                .set_frame_delay((*delay).min(u32::from(u16::MAX)) as u16, 1000)
                .map_err(|e| e.to_string())?;
            writer
                .set_blend_op(png::BlendOp::Source)
                .map_err(|e| e.to_string())?;
            writer
                .set_dispose_op(png::DisposeOp::Background)
                .map_err(|e| e.to_string())?;
            writer.write_image_data(rgba).map_err(|e| e.to_string())?;
        }
        writer.finish().map_err(|e| e.to_string())?;
    }
    Ok(bytes)
}

fn push_chunk(out: &mut Vec<u8>, id: &[u8; 4], body: &[u8]) {
    out.extend_from_slice(id);
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(body);
    if body.len() % 2 == 1 {
        out.push(0);
    }
}

fn u24(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes()[..3]);
}

/// An animated WebP: each frame a lossless VP8L image (image-webp's
/// encoder), wrapped in the extended container's ANIM and ANMF chunks.
fn webp_bytes(animation: &Animation) -> Result<Vec<u8>, String> {
    let (w, h) = (animation.width, animation.height);
    if w > 1 << 14 || h > 1 << 14 {
        return Err("the frame is too large for a WebP".into());
    }
    let mut chunks = Vec::new();
    let mut header = vec![0x12, 0, 0, 0]; // alpha and animation
    u24(&mut header, w - 1);
    u24(&mut header, h - 1);
    push_chunk(&mut chunks, b"VP8X", &header);
    // Clear background, loop forever.
    push_chunk(&mut chunks, b"ANIM", &[0, 0, 0, 0, 0, 0]);
    for (rgba, delay) in animation.frames.iter().zip(&animation.delays_ms) {
        let mut still = Vec::new();
        image_webp::WebPEncoder::new(&mut still)
            .encode(rgba, w, h, image_webp::ColorType::Rgba8)
            .map_err(|e| e.to_string())?;
        // A simple file: RIFF, size, WEBP, then the VP8L chunk.
        let image = still.get(12..).ok_or("the WebP encoder wrote no frame")?;
        let mut body = Vec::with_capacity(16 + image.len());
        u24(&mut body, 0);
        u24(&mut body, 0);
        u24(&mut body, w - 1);
        u24(&mut body, h - 1);
        u24(&mut body, (*delay).min(0xFF_FFFF));
        body.push(0b10); // no blending: each frame replaces the canvas
        body.extend_from_slice(image);
        push_chunk(&mut chunks, b"ANMF", &body);
    }
    let mut out = Vec::with_capacity(chunks.len() + 12);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((chunks.len() + 4) as u32).to_le_bytes());
    out.extend_from_slice(b"WEBP");
    out.extend_from_slice(&chunks);
    Ok(out)
}

#[cfg(target_arch = "wasm32")]
fn video_bytes(_: &Animation, _: Format, _: [u8; 3]) -> Result<Vec<u8>, String> {
    Err("a browser makes no video; use .gif, .webp, or .png".into())
}

/// A video through `ffmpeg` on the PATH: the frames over `background`,
/// at the first frame's rate, padded to even sides for yuv420p.
#[cfg(not(target_arch = "wasm32"))]
fn video_bytes(
    animation: &Animation,
    format: Format,
    background: [u8; 3],
) -> Result<Vec<u8>, String> {
    let delay = animation
        .delays_ms
        .first()
        .copied()
        .unwrap_or(STILL_MS)
        .max(1);
    if animation.delays_ms.iter().any(|d| *d != delay) {
        return Err("a video needs frames of one duration; use .gif, .webp, or .png".into());
    }
    let staged = tempfile::Builder::new()
        .suffix(&format!(".{}", format.name()))
        .tempfile()
        .map_err(|e| e.to_string())?;
    let mut child = std::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "rawvideo"])
        .args(["-pix_fmt", "rgb24", "-s"])
        .arg(format!("{}x{}", animation.width, animation.height))
        .arg("-framerate")
        .arg(format!("1000/{delay}"))
        .args([
            "-i",
            "-",
            "-vf",
            "pad=ceil(iw/2)*2:ceil(ih/2)*2",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(staged.path())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| {
            format!("a video needs ffmpeg on the PATH ({e}); .gif, .webp, and .png do not")
        })?;
    {
        let mut stdin = child.stdin.take().ok_or("ffmpeg has no input")?;
        for rgba in &animation.frames {
            let mut rgb = Vec::with_capacity(rgba.len() / 4 * 3);
            for pixel in rgba.as_chunks::<4>().0 {
                let alpha = u32::from(pixel[3]);
                for c in 0..3 {
                    let over =
                        u32::from(pixel[c]) * alpha + u32::from(background[c]) * (255 - alpha);
                    rgb.push(((over + 127) / 255) as u8);
                }
            }
            stdin.write_all(&rgb).map_err(|e| format!("ffmpeg: {e}"))?;
        }
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        let text = String::from_utf8_lossy(&output.stderr);
        return Err(format!("ffmpeg failed: {}", text.trim()));
    }
    crate::fs::read(staged.path()).map_err(|e| e.to_string())
}

#[cfg(test)]
#[path = "../tests/sprite_anim.rs"]
mod tests;
