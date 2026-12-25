//! Sprite sheets: the document drawn by the preview raster from a ring of
//! directions, one row per pose or clip frame, into one atlas. Every frame
//! shares one orthographic camera scale and one pivot (the middle of the
//! model's footprint on its lowest voxel), so a sprite does not jump or
//! breathe between directions and frames. The editor's Sprite Studio and MCP
//! `export_sprites` both build sheets here.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use glam::{Quat, Vec3};
use serde_json::{json, Value};

use crate::preview::{Fixed, Preview};
use crate::rig::{BonePose, Clip, Pose, Skeleton};
use crate::state::Session;

/// The direction counts the Sprite Studio offers.
pub const DIRECTION_CHOICES: [u32; 4] = [2, 4, 8, 16];
pub const MAX_DIRECTIONS: u32 = 32;
pub const MAX_CELL: u32 = 1024;
pub const MAX_PADDING: u32 = 64;
pub const MAX_SHEET_SIDE: u32 = 8192;
pub const MAX_FRAMES: usize = 2048;
pub const MAX_FPS: f32 = 60.0;

/// One row source of a sheet.
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    /// The editor's preview pose as it is now.
    Current,
    /// No pose: every bone at its rest.
    Rest,
    /// This pose (bone turns and scales on top of the rest).
    Pose(Pose),
    /// A clip sampled `fps` times a second from 0 to its last key. A looped
    /// clip leaves the last key out, since the first frame follows it.
    Clip {
        name: String,
        fps: f32,
        looped: bool,
    },
}

#[derive(Clone, Debug)]
pub struct Spec {
    /// Directions around the model, 1..=32. The first column is `first_yaw`.
    pub directions: u32,
    /// Degrees. −90 is face-on for a model that faces −Y.
    pub first_yaw: f32,
    /// Degrees, 0..=90: 0 is level, 90 looks straight down.
    pub pitch: f32,
    /// One frame's size in pixels.
    pub cell: [u32; 2],
    /// Empty pixels kept clear inside each frame's edge.
    pub padding: u32,
    /// Output pixels per voxel edge. `None` fits the largest frame.
    pub pixels_per_voxel: Option<f32>,
    pub rows: Vec<Row>,
    /// Alpha 0 is a transparent background.
    pub background: [u8; 4],
    pub antialias: bool,
    /// A game's light instead of the viewport's.
    pub lighting: Option<crate::lighting::Lighting>,
    /// Draw only this object.
    pub object: Option<usize>,
}

impl Default for Spec {
    fn default() -> Self {
        Spec {
            directions: 8,
            first_yaw: -90.0,
            pitch: 30.0,
            cell: [128, 128],
            padding: 2,
            pixels_per_voxel: None,
            rows: vec![Row::Current],
            background: [0, 0, 0, 0],
            antialias: true,
            lighting: None,
            object: None,
        }
    }
}

/// A character export preset: a camera, a frame size, and a frame rate a
/// kind of game draws its characters with. Its rows are the rest pose, then
/// every clip, looping, at `fps`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preset {
    /// The MCP name.
    pub name: &'static str,
    /// The Sprite Studio's English label.
    pub label: &'static str,
    pub directions: u32,
    pub first_yaw: f32,
    pub pitch: f32,
    pub cell: [u32; 2],
    pub fps: f32,
}

/// Character export presets, as the Sprite Studio's Preset and MCP
/// `export_sprites` `preset` name them.
pub const PRESETS: [Preset; 4] = [
    Preset {
        name: "rpg8",
        label: tr_mark!("RPG, 8 directions"),
        directions: 8,
        first_yaw: -90.0,
        pitch: 30.0,
        cell: [64, 64],
        fps: 10.0,
    },
    Preset {
        name: "topdown4",
        label: tr_mark!("Top-down, 4 directions"),
        directions: 4,
        first_yaw: -90.0,
        pitch: 60.0,
        cell: [48, 48],
        fps: 8.0,
    },
    Preset {
        // A 2:1 dimetric camera: a quarter turn of 45 degrees and a pitch
        // whose tangent is one half, so a cell's top is twice as wide as tall.
        name: "isometric8",
        label: tr_mark!("Isometric, 8 directions"),
        directions: 8,
        first_yaw: -45.0,
        pitch: 26.565,
        cell: [64, 64],
        fps: 10.0,
    },
    Preset {
        // Level, from the right and the left of a model facing -Y.
        name: "side2",
        label: tr_mark!("Side view, 2 directions"),
        directions: 2,
        first_yaw: 0.0,
        pitch: 0.0,
        cell: [64, 64],
        fps: 12.0,
    },
];

impl Preset {
    pub fn named(name: &str) -> Option<&'static Preset> {
        PRESETS.iter().find(|preset| preset.name == name)
    }

    /// `spec` with this preset's camera, frame, and rows for `clips`: the
    /// rest pose, then each clip looping at the preset's rate (the current
    /// pose when there is no clip).
    pub fn apply(&self, spec: &mut Spec, clips: &[Clip]) {
        spec.directions = self.directions;
        spec.first_yaw = self.first_yaw;
        spec.pitch = self.pitch;
        spec.cell = self.cell;
        spec.pixels_per_voxel = None;
        spec.rows = if clips.is_empty() {
            vec![Row::Current]
        } else {
            std::iter::once(Row::Rest)
                .chain(clips.iter().map(|clip| Row::Clip {
                    name: clip.name.clone(),
                    fps: self.fps,
                    looped: true,
                }))
                .collect()
        };
    }
}

/// One frame of a sheet, as its metadata lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    /// Top-left corner in the sheet, in pixels.
    pub x: u32,
    pub y: u32,
    pub row: u32,
    pub direction: u32,
    /// Degrees of the camera about the model.
    pub yaw: f32,
    /// "current", "rest", or the clip's name.
    pub source: String,
    /// The frame's number within its clip (0 for a pose).
    pub step: u32,
    /// Seconds into the clip.
    pub time: f32,
    /// How long the frame shows, in milliseconds (0 for a pose).
    pub duration_ms: u32,
    pose: Pose,
}

pub struct Sheet {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub cell: [u32; 2],
    pub directions: u32,
    pub pixels_per_voxel: f32,
    /// Where the pivot lands inside every frame, in pixels from its
    /// top-left corner.
    pub pivot: [f32; 2],
    /// The pivot's world point.
    pub pivot_world: [f32; 3],
    pub frames: Vec<Frame>,
}

/// Seconds from 0 to a clip's last key.
pub fn clip_length(clip: &Clip) -> f32 {
    clip.tracks
        .iter()
        .filter_map(|track| track.keys.last())
        .map(|key| key.time)
        .fold(0.0, f32::max)
}

/// A clip's pose at `time`: each track sampled as its interpolation has it
/// (`rig::sample_track`, the same curve the glTF export writes), held
/// before the first key and after the last, and turned into the preview
/// pose's local turn on top of the bind rotation and rest. A translation key
/// becomes the pose's `offset` from the joint's bind place.
pub fn clip_pose(skeleton: &Skeleton, clip: &Clip, time: f32) -> Pose {
    let mut pose = Pose::new();
    let Ok(places) = crate::rig::bind_offsets(skeleton) else {
        return pose;
    };
    for track in &clip.tracks {
        let Some(index) = skeleton.index_of(&track.bone) else {
            continue;
        };
        let bone = &skeleton.bones[index];
        let place = places[index];
        let Some(sample) = crate::rig::sample_track(track, time, bone.rotation, place.to_array())
        else {
            continue;
        };
        let bind = Quat::from_array(bone.rotation);
        let base = bind * Quat::from_array(bone.rest);
        let turn = (base.inverse() * Quat::from_array(sample.rotation)).normalize();
        pose.insert(
            bone.name.clone(),
            BonePose {
                rotation: turn.to_array(),
                scale: sample.scale,
                offset: (glam::Vec3::from_array(sample.translation) - place).to_array(),
            },
        );
    }
    pose
}

/// Check `spec` against the document and list its frames, row by row.
pub fn plan(session: &Session, spec: &Spec) -> Result<Vec<Frame>, String> {
    if !(1..=MAX_DIRECTIONS).contains(&spec.directions) {
        return Err(format!("directions must be 1..={MAX_DIRECTIONS}"));
    }
    if !spec.first_yaw.is_finite() {
        return Err("yaw must be finite".into());
    }
    if !(0.0..=90.0).contains(&spec.pitch) {
        return Err("pitch must be 0..=90".into());
    }
    if spec.cell.iter().any(|side| !(8..=MAX_CELL).contains(side)) {
        return Err(format!("frame width and height must be 8..={MAX_CELL}"));
    }
    if spec.padding > MAX_PADDING || spec.padding * 2 + 4 > spec.cell[0].min(spec.cell[1]) {
        return Err(format!(
            "padding must be 0..={MAX_PADDING} and leave at least 4 pixels"
        ));
    }
    if let Some(ppv) = spec.pixels_per_voxel {
        if !(0.05..=256.0).contains(&ppv) {
            return Err("pixelsPerVoxel must be 0.05..=256".into());
        }
    }
    if spec.rows.is_empty() {
        return Err("a sheet needs at least one row".into());
    }
    if let Some(object) = spec.object {
        if object >= session.objects.len() {
            return Err(format!("object {object} does not exist"));
        }
    }
    let mut rows: Vec<(String, u32, f32, u32, Pose)> = Vec::new();
    for row in &spec.rows {
        match row {
            Row::Current => rows.push(("current".into(), 0, 0.0, 0, session.pose.clone())),
            Row::Rest => rows.push(("rest".into(), 0, 0.0, 0, Pose::new())),
            Row::Pose(pose) => {
                let pose = session.checked_pose(pose.clone())?;
                rows.push(("pose".into(), 0, 0.0, 0, pose));
            }
            Row::Clip { name, fps, looped } => {
                let clip = session
                    .clips
                    .iter()
                    .find(|clip| &clip.name == name)
                    .ok_or_else(|| format!("unknown clip `{name}`"))?;
                if !(*fps >= 1.0 && *fps <= MAX_FPS) {
                    return Err(format!("fps must be 1..={MAX_FPS}"));
                }
                let length = clip_length(clip);
                let span = (length * fps + 1.0e-3).floor() as u32;
                let count = if *looped { span.max(1) } else { span + 1 };
                if count as usize > MAX_FRAMES {
                    return Err(format!("clip `{name}` makes over {MAX_FRAMES} frames"));
                }
                let duration = (1000.0 / fps).round() as u32;
                for step in 0..count {
                    let time = step as f32 / fps;
                    let pose = clip_pose(&session.skeleton, clip, time);
                    rows.push((name.clone(), step, time, duration, pose));
                }
            }
        }
    }
    let width = spec.cell[0] as u64 * spec.directions as u64;
    let height = spec.cell[1] as u64 * rows.len() as u64;
    if width > MAX_SHEET_SIDE as u64 || height > MAX_SHEET_SIDE as u64 {
        return Err(format!(
            "the sheet would be {width} x {height} pixels; each side is at most {MAX_SHEET_SIDE}: use fewer directions or frames, or smaller frames"
        ));
    }
    if rows.len() * spec.directions as usize > MAX_FRAMES {
        return Err(format!("a sheet has at most {MAX_FRAMES} frames"));
    }
    let mut frames = Vec::new();
    for (r, (source, step, time, duration_ms, pose)) in rows.into_iter().enumerate() {
        for direction in 0..spec.directions {
            frames.push(Frame {
                x: direction * spec.cell[0],
                y: r as u32 * spec.cell[1],
                row: r as u32,
                direction,
                yaw: yaw_of(spec, direction),
                source: source.clone(),
                step,
                time,
                duration_ms,
                pose: pose.clone(),
            });
        }
    }
    Ok(frames)
}

fn yaw_of(spec: &Spec, direction: u32) -> f32 {
    let yaw = spec.first_yaw + direction as f32 * 360.0 / spec.directions as f32;
    // −180..180, so the listed angles read as the user set them.
    (yaw + 180.0).rem_euclid(360.0) - 180.0
}

fn preview_of(spec: &Spec, yaw: f32) -> Preview {
    Preview {
        width: spec.cell[0],
        height: spec.cell[1],
        yaw,
        pitch: spec.pitch,
        orthographic: true,
        margin: 0.0,
        object: spec.object,
        isolate: spec.object.is_some(),
        background: spec.background,
        antialias: spec.antialias,
        lighting: spec.lighting.clone(),
        ..Preview::default()
    }
}

/// The middle of the drawn model's footprint on its lowest voxel, in world
/// space, with the pose off: the same point for every frame.
fn pivot(session: &Session, spec: &Spec) -> Option<Vec3> {
    let mut lo = [i32::MAX; 3];
    let mut hi = [i32::MIN; 3];
    for (index, object) in session.objects.iter().enumerate() {
        let drawn = match spec.object {
            Some(only) => index == only,
            None => !object.hidden,
        };
        if !drawn {
            continue;
        }
        let t = [
            object.translation.0,
            object.translation.1,
            object.translation.2,
        ];
        for (cell, slot) in object.cells.iter() {
            if *slot == 0 {
                continue;
            }
            for (i, v) in [cell.0, cell.1, cell.2].into_iter().enumerate() {
                lo[i] = lo[i].min(v + t[i]);
                hi[i] = hi[i].max(v + t[i] + 1);
            }
        }
    }
    (lo[0] <= hi[0]).then(|| {
        Vec3::new(
            (lo[0] + hi[0]) as f32 * 0.5,
            (lo[1] + hi[1]) as f32 * 0.5,
            lo[2] as f32,
        )
    })
}

/// Progress and cancellation of a running build.
pub trait Watch {
    /// Called before each frame with how many are done of how many.
    fn progress(&mut self, done: usize, total: usize);
    fn cancelled(&self) -> bool;
}

impl Watch for () {
    fn progress(&mut self, _: usize, _: usize) {}
    fn cancelled(&self) -> bool {
        false
    }
}

/// A cancel flag and a progress counter shared with another thread.
impl Watch for (&AtomicBool, &std::sync::atomic::AtomicUsize) {
    fn progress(&mut self, done: usize, _: usize) {
        self.1.store(done, Ordering::Relaxed);
    }
    fn cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

pub const CANCELLED: &str = "cancelled";

/// Build the sheet. The session's preview pose is set for each frame and
/// put back before returning, whatever happens. Returns [`CANCELLED`] when
/// `watch` cancels: nothing is made.
pub fn build(session: &mut Session, spec: &Spec, watch: &mut dyn Watch) -> Result<Sheet, String> {
    let frames = plan(session, spec)?;
    let saved = std::mem::take(&mut session.pose);
    let built = build_frames(session, spec, frames, watch);
    session.pose = saved;
    built
}

fn build_frames(
    session: &mut Session,
    spec: &Spec,
    frames: Vec<Frame>,
    watch: &mut dyn Watch,
) -> Result<Sheet, String> {
    let pivot_world = pivot(session, spec).ok_or_else(|| match spec.object {
        Some(index) => format!("object {index} has no voxels"),
        None => "document has no voxels".to_string(),
    })?;
    let total = frames.len() * 2;
    // Every frame's extent across its view, from the pivot.
    let mut union = [f32::MAX, f32::MIN, f32::MAX, f32::MIN];
    for (i, frame) in frames.iter().enumerate() {
        if watch.cancelled() {
            return Err(CANCELLED.into());
        }
        watch.progress(i, total);
        session.pose = session.checked_pose(frame.pose.clone())?;
        let preview = preview_of(spec, frame.yaw);
        let Some(e) = crate::preview::extent(session, &preview) else {
            continue;
        };
        let (right, up) = crate::preview::view_axes(frame.yaw, spec.pitch);
        let (px, py) = (pivot_world.dot(right), pivot_world.dot(up));
        union = [
            union[0].min(e[0] - px),
            union[1].max(e[1] - px),
            union[2].min(e[2] - py),
            union[3].max(e[3] - py),
        ];
    }
    if union[0] > union[1] {
        return Err("nothing is drawn".into());
    }
    let inner = [
        (spec.cell[0] - 2 * spec.padding) as f32,
        (spec.cell[1] - 2 * spec.padding) as f32,
    ];
    let size = [
        (union[1] - union[0]).max(1.0e-3),
        (union[3] - union[2]).max(1.0e-3),
    ];
    // A hair under the fit, so rounding the pivot to a whole pixel keeps
    // the model off the padding.
    let fit = (inner[0] - 1.0) / size[0];
    let fit = fit.min((inner[1] - 1.0) / size[1]);
    let ppv = match spec.pixels_per_voxel {
        Some(ppv) if ppv > fit + 1.0e-4 => {
            return Err(format!(
                "at {ppv} pixels per voxel the model needs {} x {} pixels plus padding; use larger frames or at most {:.2} pixels per voxel",
                (size[0] * ppv).ceil() as u32 + 1,
                (size[1] * ppv).ceil() as u32 + 1,
                fit
            ))
        }
        Some(ppv) => ppv,
        None => fit,
    };
    let slack = [inner[0] - size[0] * ppv, inner[1] - size[1] * ppv];
    let pivot_pixel = [
        (spec.padding as f32 + slack[0] * 0.5 - union[0] * ppv).round(),
        (spec.padding as f32 + slack[1] * 0.5 + union[3] * ppv).round(),
    ];
    // At a whole scale an edge of the model may lie exactly on the centres of
    // pixels, which then belong to both of its sides, and the model is drawn a
    // pixel too wide: a hair beside them, to one side only.
    let hair = if ppv.fract() == 0.0 { 0.01 } else { 0.0 };
    let width = spec.cell[0] * spec.directions;
    let rows = frames.iter().map(|f| f.row).max().unwrap_or(0) + 1;
    let height = spec.cell[1] * rows;
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    for (i, frame) in frames.iter().enumerate() {
        if watch.cancelled() {
            return Err(CANCELLED.into());
        }
        watch.progress(frames.len() + i, total);
        session.pose = session.checked_pose(frame.pose.clone())?;
        let preview = Preview {
            fixed: Some(Fixed {
                pixels_per_voxel: ppv,
                pivot: pivot_world.to_array(),
                pixel: pivot_pixel.map(|pixel| pixel + hair),
            }),
            ..preview_of(spec, frame.yaw)
        };
        let drawn = match crate::preview::render(session, &preview) {
            Ok(drawn) => drawn.rgba,
            // A pose that hides every part leaves an empty frame.
            Err(_) => spec
                .background
                .repeat((spec.cell[0] * spec.cell[1]) as usize),
        };
        let row_bytes = (spec.cell[0] * 4) as usize;
        for y in 0..spec.cell[1] {
            let from = (y * spec.cell[0] * 4) as usize;
            let to = (((frame.y + y) * width + frame.x) * 4) as usize;
            rgba[to..to + row_bytes].copy_from_slice(&drawn[from..from + row_bytes]);
        }
    }
    watch.progress(total, total);
    Ok(Sheet {
        rgba,
        width,
        height,
        cell: spec.cell,
        directions: spec.directions,
        pixels_per_voxel: ppv,
        pivot: pivot_pixel,
        pivot_world: pivot_world.to_array(),
        frames,
    })
}

impl Sheet {
    /// Frame metadata in Aseprite's JSON array layout (which Godot and
    /// Unity importers read), with Froxel's direction, yaw, and pivot on
    /// each frame and the rows as `frameTags`.
    pub fn metadata(&self, image: &str) -> Value {
        let (cw, ch) = (self.cell[0], self.cell[1]);
        let frames: Vec<Value> = self
            .frames
            .iter()
            .enumerate()
            .map(|(i, f)| {
                json!({
                    "filename": format!("{} {} d{}", f.source, f.step, f.direction),
                    "index": i,
                    "frame": {"x": f.x, "y": f.y, "w": cw, "h": ch},
                    "rotated": false,
                    "trimmed": false,
                    "spriteSourceSize": {"x": 0, "y": 0, "w": cw, "h": ch},
                    "sourceSize": {"w": cw, "h": ch},
                    "duration": f.duration_ms,
                    "row": f.row,
                    "direction": f.direction,
                    "yaw": round2(f.yaw),
                    "source": f.source,
                    "step": f.step,
                    "time": round2(f.time),
                    "pivot": {"x": self.pivot[0], "y": self.pivot[1]},
                })
            })
            .collect();
        // One tag per clip and direction (frames of a clip in one direction
        // are a column, so they are listed by index), and one per pose row.
        let mut tags = Vec::new();
        let mut row = 0;
        while row < self.rows() {
            let first = &self.frames[(row * self.directions) as usize];
            let mut last_row = row;
            while last_row + 1 < self.rows()
                && first.duration_ms > 0
                && self.frames[((last_row + 1) * self.directions) as usize].source == first.source
                && self.frames[((last_row + 1) * self.directions) as usize].step > 0
            {
                last_row += 1;
            }
            for direction in 0..self.directions {
                let indices: Vec<u32> = (row..=last_row)
                    .map(|r| r * self.directions + direction)
                    .collect();
                tags.push(json!({
                    "name": format!("{} d{direction}", first.source),
                    "source": first.source,
                    "direction": direction,
                    "yaw": round2(self.frames[(row * self.directions + direction) as usize].yaw),
                    "frames": indices,
                }));
            }
            row = last_row + 1;
        }
        json!({
            "frames": frames,
            "meta": {
                "app": "Froxel",
                "version": env!("CARGO_PKG_VERSION"),
                "image": image,
                "format": "RGBA8888",
                "size": {"w": self.width, "h": self.height},
                "scale": "1",
                "cell": {"w": cw, "h": ch},
                "directions": self.directions,
                "rows": self.rows(),
                "pixelsPerVoxel": round4(self.pixels_per_voxel),
                "pivot": {"x": self.pivot[0], "y": self.pivot[1]},
                "pivotWorld": self.pivot_world,
                "frameTags": tags,
            }
        })
    }

    pub fn rows(&self) -> u32 {
        self.height / self.cell[1]
    }

    /// Write the PNG at `png` and, unless `format` is `Off`, its metadata
    /// beside it (`.sprites.json`), each staged in a
    /// temporary file in the same folder. A failure before publishing
    /// leaves both untouched; a failed PNG rename restores the old
    /// metadata. Returns the metadata path.
    pub fn write(
        &self,
        png: &Path,
        format: MetadataFormat,
    ) -> Result<Option<std::path::PathBuf>, String> {
        if !png
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("png"))
        {
            return Err("The sheet path must end in .png".into());
        }
        let sidecar = match format {
            MetadataFormat::Json => Some(png.with_extension("sprites.json")),
            MetadataFormat::Off => None,
        };
        for path in std::iter::once(png).chain(sidecar.as_deref()) {
            match crate::fs::symlink_metadata(path) {
                Ok(m) if m.is_file() => {}
                Ok(_) => return Err(format!("{} is not a regular file", path.display())),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("{}: {e}", path.display())),
            }
        }
        let folder = png
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let image = png
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("the sheet path needs a file name")?;
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, self.width, self.height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
            writer
                .write_image_data(&self.rgba)
                .map_err(|e| e.to_string())?;
        }

        let stage = |data: &[u8]| -> Result<crate::fs::NamedTempFile, String> {
            let mut file = crate::fs::NamedTempFile::new_in(folder)
                .map_err(|e| format!("{}: {e}", folder.display()))?;
            std::io::Write::write_all(&mut file, data).map_err(|e| e.to_string())?;
            Ok(file)
        };
        let png_file = stage(&bytes)?;
        let publish_png = || {
            png_file
                .persist(png)
                .map(|_| ())
                .map_err(|e| format!("{}: {}", png.display(), e.error))
        };
        if let Some(path) = &sidecar {
            let metadata = self.metadata(image);
            let text = serde_json::to_string_pretty(&metadata).map_err(|e| e.to_string())? + "\n";
            publish_pair(path, stage(text.as_bytes())?, publish_png)?;
        } else {
            publish_png()?;
        }
        Ok(sidecar)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum MetadataFormat {
    #[default]
    Json,
    Off,
}

// Publish the smaller sidecar first. Keep the previous one in the same
// directory until the final PNG rename succeeds. Two renames cannot be
// made crash-atomic on a general filesystem.
fn publish_pair(
    path: &Path,
    staged: crate::fs::NamedTempFile,
    publish_png: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let backup = match crate::fs::File::open(path) {
        Ok(mut old) => {
            let mut copy = crate::fs::NamedTempFile::new_in(staged.path().parent().unwrap())
                .map_err(|e| e.to_string())?;
            std::io::copy(&mut old, &mut copy).map_err(|e| e.to_string())?;
            Some(copy)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    staged
        .persist(path)
        .map_err(|e| format!("{}: {}", path.display(), e.error))?;
    if let Err(error) = publish_png() {
        if let Some(old) = backup {
            if let Err(failure) = old.persist(path) {
                let reason = failure.error;
                let mut recovery = failure.file.into_temp_path();
                let location = recovery.display().to_string();
                recovery.disable_cleanup(true);
                return Err(format!(
                    "{error}. Could not restore {}: {reason}. Backup: {location}",
                    path.display()
                ));
            }
        } else {
            crate::fs::remove_file(path)
                .map_err(|e| format!("{error}. Could not remove {}: {e}", path.display()))?;
        }
        return Err(error);
    }
    Ok(())
}

fn round2(v: f32) -> f64 {
    (f64::from(v) * 100.0).round() / 100.0
}

fn round4(v: f32) -> f64 {
    (f64::from(v) * 10_000.0).round() / 10_000.0
}

#[cfg(test)]
#[path = "../tests/sprites.rs"]
mod tests;
