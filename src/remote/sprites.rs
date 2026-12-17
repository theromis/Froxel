//! MCP `export_sprites`: a sprite sheet PNG and its optional frame metadata
//! (`sprites.rs`), the same sheet the Sprite Studio exports.

use std::path::Path;

use serde_json::{json, Value};

use super::preview::{preview_lighting, preview_object};
use super::{background, opt_bool, opt_f64, opt_str, req_str};
use crate::sprites::{Row, Spec};
use crate::state::Session;

fn whole(params: &Value, key: &str, default: u32, min: u32, max: u32) -> Result<u32, String> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v
            .as_u64()
            .filter(|v| (u64::from(min)..=u64::from(max)).contains(v))
            .map(|v| v as u32)
            .ok_or_else(|| format!("{key} must be a whole number {min}..={max}")),
    }
}

fn row(item: &Value, at: usize) -> Result<Row, String> {
    let fail = |what: String| format!("rows[{at}]: {what}");
    if let Some(name) = item.get("clip").and_then(Value::as_str) {
        let fps = opt_f64(item, "fps").map_err(fail)?.unwrap_or(12.0) as f32;
        let looped = opt_bool(item, "loop").map_err(fail)?.unwrap_or(true);
        return Ok(Row::Clip {
            name: name.to_string(),
            fps,
            looped,
        });
    }
    if item.get("pose").is_some_and(Value::is_object) {
        let pose = super::render_pose(item).map_err(fail)?.unwrap_or_default();
        return Ok(Row::Pose(pose));
    }
    match opt_str(item, "pose").map_err(fail)?.as_deref() {
        Some("current") => Ok(Row::Current),
        Some("rest") => Ok(Row::Rest),
        Some(other) => Err(fail(format!("pose must be current or rest, not {other}"))),
        None => Err(fail(
            "a row is {\"pose\": \"current\"}, {\"pose\": \"rest\"}, {\"pose\": {bone: rotation}}, or {\"clip\": name}".into(),
        )),
    }
}

/// The sheet's settings from MCP arguments; the Sprite Studio's defaults.
pub(crate) fn spec(session: &Session, params: &Value) -> Result<Spec, String> {
    let mut defaults = Spec::default();
    if let Some(name) = opt_str(params, "preset")? {
        let preset = crate::sprites::Preset::named(&name).ok_or_else(|| {
            let names: Vec<&str> = crate::sprites::PRESETS.iter().map(|p| p.name).collect();
            format!("preset must be one of {}", names.join(", "))
        })?;
        preset.apply(&mut defaults, &session.clips);
    }
    let rows = match params.get("rows") {
        None | Some(Value::Null) => defaults.rows.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .enumerate()
            .map(|(at, item)| row(item, at))
            .collect::<Result<_, _>>()?,
        Some(_) => return Err("rows must be a list".into()),
    };
    let ppv = opt_f64(params, "pixelsPerVoxel")?.map(|v| v as f32);
    let lighting = preview_lighting(params)?;
    let mut background = background(params)?;
    if params.get("background").is_none_or(Value::is_null) {
        if let Some(b) = lighting.as_ref().and_then(|l| l.background) {
            background = b;
        }
    }
    Ok(Spec {
        directions: whole(
            params,
            "directions",
            defaults.directions,
            1,
            crate::sprites::MAX_DIRECTIONS,
        )?,
        first_yaw: opt_f64(params, "yaw")?.map_or(defaults.first_yaw, |v| v as f32),
        pitch: opt_f64(params, "pitch")?.map_or(defaults.pitch, |v| v as f32),
        cell: [
            whole(
                params,
                "width",
                defaults.cell[0],
                8,
                crate::sprites::MAX_CELL,
            )?,
            whole(
                params,
                "height",
                defaults.cell[1],
                8,
                crate::sprites::MAX_CELL,
            )?,
        ],
        padding: whole(
            params,
            "padding",
            defaults.padding,
            0,
            crate::sprites::MAX_PADDING,
        )?,
        pixels_per_voxel: ppv,
        rows,
        background,
        antialias: opt_bool(params, "antialias")?.unwrap_or(defaults.antialias),
        lighting,
        object: preview_object(session, params)?,
    })
}

pub(super) fn export(session: &mut Session, params: &Value) -> Result<Value, String> {
    let path = req_str(params, "path")?;
    if !path.to_ascii_lowercase().ends_with(".png") {
        return Err("path must end in .png".into());
    }
    use crate::sprites::MetadataFormat;
    let format = match opt_str(params, "metadataFormat")?
        .as_deref()
        .unwrap_or("json")
    {
        "json" => MetadataFormat::Json,
        "none" => MetadataFormat::Off,
        _ => return Err("metadataFormat must be json or none".into()),
    };
    let spec = spec(session, params)?;
    let sheet = crate::sprites::build(session, &spec, &mut ())?;
    let metadata = sheet.write(Path::new(&path), format)?;
    Ok(json!({
        "path": path,
        "metadata": metadata,
        "width": sheet.width,
        "height": sheet.height,
        "frameWidth": sheet.cell[0],
        "frameHeight": sheet.cell[1],
        "directions": sheet.directions,
        "rows": sheet.rows(),
        "frames": sheet.frames.len(),
        "pixelsPerVoxel": (f64::from(sheet.pixels_per_voxel) * 10_000.0).round() / 10_000.0,
        "pivot": sheet.pivot,
    }))
}

/// MCP `export_sprite_animation`: one row source in one direction of the
/// sheet `export_sprites` would draw, as an animated GIF, WebP, or PNG, or a
/// video through ffmpeg.
pub(super) fn animate(session: &mut Session, params: &Value) -> Result<Value, String> {
    let path = req_str(params, "path")?;
    let format = crate::sprite_anim::Format::of(Path::new(&path))?;
    let spec = spec(session, params)?;
    let source = match opt_str(params, "source")? {
        Some(source) => source,
        None => spec
            .rows
            .iter()
            .find_map(|row| match row {
                Row::Clip { name, .. } => Some(name.clone()),
                _ => None,
            })
            .or_else(|| {
                spec.rows.first().map(|row| match row {
                    Row::Current => "current".to_string(),
                    Row::Rest => "rest".to_string(),
                    Row::Pose(_) => "pose".to_string(),
                    Row::Clip { name, .. } => name.clone(),
                })
            })
            .ok_or("the sheet has no rows")?,
    };
    let direction = whole(
        params,
        "direction",
        0,
        0,
        crate::sprites::MAX_DIRECTIONS - 1,
    )?;
    let scale = whole(params, "scale", 1, 1, crate::sprite_anim::MAX_SCALE)?;
    let backdrop = match spec.background {
        [r, g, b, a] if a > 0 => [r, g, b],
        _ => [22, 24, 28],
    };
    let sheet = crate::sprites::build(session, &spec, &mut ())?;
    let animation = crate::sprite_anim::cut(&sheet, &source, direction, scale)?;
    crate::sprite_anim::write(&animation, Path::new(&path), backdrop)?;
    let yaw = sheet
        .frames
        .iter()
        .find(|frame| frame.direction == direction)
        .map_or(0.0, |frame| frame.yaw);
    Ok(json!({
        "path": path,
        "format": format.name(),
        "source": source,
        "direction": direction,
        "yaw": yaw,
        "frames": animation.frames.len(),
        "width": animation.width,
        "height": animation.height,
        "durations": animation.delays_ms,
        "pivot": [sheet.pivot[0] * scale as f32, sheet.pivot[1] * scale as f32],
    }))
}
