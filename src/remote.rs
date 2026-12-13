//! Document operations shared by the headless MCP session and the window's
//! control port. Screenshots are not applied here: only a live window can
//! take one.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use serde_json::{json, Map, Value};

mod batch;
mod blend;
mod collision;
mod edit;
mod foliage;
mod import;
mod markers;
mod organic;
mod sequence;
mod silhouette;
mod skin;
mod space;
mod stone;
mod strands;
pub(crate) use batch::{batch_items, batch_tool_names, MAX_BATCH_ITEMS};
pub(crate) use blend::blend_writes as blend_shape_writes;
pub(crate) use collision::{collision_build, finish_reply as collision_reply};
pub(crate) use edit::{
    components_run, components_spec, mirror_prop, plates_writes, recolor_writes, reduce_writes,
    stroke_writes, terrace_writes,
};
pub(crate) use import::{
    import_plan, used_slots, DEFAULT_IMPORT_SIZE, DEFAULT_MAX_NEW_SLOTS, DEFAULT_TOLERANCE,
};
pub(crate) use markers::marker_kind;
pub(crate) use organic::{organic_writes, Organic};
pub(crate) use silhouette::{
    decal_writes, fit_writes, hull_writes, optimize_writes, orient_writes, paint_writes,
    pixelate_writes, session_palette, views_paint_writes,
};
pub(crate) use skin::{skin_arg, skin_json};
pub(crate) use space::{is_world, space_prop, to_local, to_world_reply};
pub(crate) use stone::{cavity_writes, radial_writes, stone_writes, ShadedWrites, Stone};
pub(crate) use strands::{
    add_to as strand_add, bake_choice as strand_bake_choice, edit_in as strand_edit,
    list_json as strand_list, new_strand, remove_from as strand_remove,
};

use crate::state::{Cell, GlassMode, Session};

pub const NO_WINDOW: &str = "No window. Start the editor with `froxel --control PORT`, then `froxel mcp --connect 127.0.0.1:PORT`. Add `--launch` to open the window.";

/// Largest side of a `render` or `model_view` PNG.
const MAX_SIDE: i32 = 4096;
/// Largest `render` frame in pixels, so a CPU trace stays bounded.
const MAX_RENDER_PIXELS: i64 = 4096 * 2048;

/// What a still frames: every visible cell, one object, or a world box.
enum FrameTarget {
    All,
    Object(usize),
    Box(glam::Vec3, glam::Vec3),
}

/// Camera fit shared by `render` and `model_view`: the target, the margin,
/// and the distance multiplier (`distance` / `zoom`).
struct Framing {
    target: FrameTarget,
    margin: f32,
    scale: f32,
}

fn framing(session: &Session, params: &Value) -> Result<Framing, String> {
    let distance = opt_f64(params, "distance")?.unwrap_or(1.0);
    if !(distance > 0.0) || distance > 100.0 {
        return Err("distance is out of range".into());
    }
    let zoom = opt_f64(params, "zoom")?.unwrap_or(1.0);
    if !(zoom >= 0.01) || zoom > 100.0 {
        return Err("zoom must be in 0.01..100".into());
    }
    let margin = opt_f64(params, "margin")?.unwrap_or(crate::still::MARGIN as f64);
    if !(0.0..=0.45).contains(&margin) {
        return Err("margin must be in 0..0.45".into());
    }
    let target = match params.get("target") {
        None | Some(Value::Null) => FrameTarget::All,
        Some(Value::String(text)) if text == "all" => FrameTarget::All,
        Some(Value::String(text)) if text == "active" => FrameTarget::Object(session.selected),
        Some(Value::Object(map)) => {
            if let Some(key) = map.keys().find(|key| *key != "min" && *key != "max") {
                return Err(format!("target has no field `{key}`; pass min and max"));
            }
            let min = opt_ivec3(&params["target"], "min")?.ok_or("target needs min")?;
            let max = opt_ivec3(&params["target"], "max")?.ok_or("target needs max")?;
            if (0..3).any(|axis| min[axis] > max[axis]) {
                return Err("target min must not exceed max".into());
            }
            let corner =
                |cell: [i32; 3]| glam::Vec3::new(cell[0] as f32, cell[1] as f32, cell[2] as f32);
            FrameTarget::Box(corner(min), corner(max) + glam::Vec3::ONE)
        }
        Some(found) => {
            let Some(index) = as_i32(found) else {
                return Err("target must be all, active, an object index, or {min, max}".into());
            };
            if index < 0 || index as usize >= session.objects.len() {
                return Err(format!("target object {index} does not exist"));
            }
            FrameTarget::Object(index as usize)
        }
    };
    Ok(Framing {
        target,
        margin: margin as f32,
        scale: (distance / zoom) as f32,
    })
}

/// The points a framing target keeps in the picture, with the session's
/// current pose.
fn target_frame(session: &Session, target: &FrameTarget) -> Result<crate::trace::Frame, String> {
    match target {
        FrameTarget::All => crate::trace::Frame::cells(session, None)
            .ok_or_else(|| "document has no voxels".to_string()),
        FrameTarget::Object(index) => {
            if session.objects[*index].hidden {
                return Err(format!("target object {index} is hidden"));
            }
            crate::trace::Frame::cells(session, Some(*index))
                .ok_or_else(|| format!("target object {index} has no voxels"))
        }
        FrameTarget::Box(min, max) => {
            if crate::trace::Frame::cells(session, None).is_none() {
                return Err("document has no voxels".into());
            }
            Ok(crate::trace::Frame::corners(*min, *max))
        }
    }
}

/// Width and height of a still. One given side keeps it and the other
/// follows the frame's projected shape at every angle of the call, so a
/// long model gets a wide picture. `pixels_per_voxel` sizes both omitted
/// sides from the frame. Neither given is `fallback` square.
fn still_size(
    params: &Value,
    fallback: i32,
    frame: &crate::trace::Frame,
    margin: f32,
    angles: &[(f32, f32)],
    pixels_per_voxel: Option<f32>,
) -> Result<(u32, u32), String> {
    let width = opt_i32_or(params, "width", 0)?;
    let height = opt_i32_or(params, "height", 0)?;
    if width > 0 && height > 0 {
        return Ok((width as u32, height as u32));
    }
    let (mut half_w, mut half_h) = (0.0f32, 0.0f32);
    for (yaw, pitch) in angles {
        let (w, h) = frame.half_extent(yaw.to_radians(), pitch.to_radians());
        half_w = half_w.max(w);
        half_h = half_h.max(h);
    }
    let (half_w, half_h) = (half_w.max(0.5), half_h.max(0.5));
    let fill = 1.0 - 2.0 * margin;
    let side = |pixels: f32, key: &str| -> Result<u32, String> {
        let pixels = pixels.round().max(1.0);
        if pixels > MAX_SIDE as f32 {
            return Err(format!(
                "{key} would be {pixels} pixels, over {MAX_SIDE}; lower pixelsPerVoxel or pass {key}"
            ));
        }
        Ok(pixels as u32)
    };
    match (width, height, pixels_per_voxel) {
        (0, 0, Some(ppv)) => Ok((
            side(2.0 * half_w * ppv / fill, "width")?,
            side(2.0 * half_h * ppv / fill, "height")?,
        )),
        (0, 0, None) => Ok((fallback as u32, fallback as u32)),
        (0, height, _) => Ok((
            side(height as f32 * half_w / half_h, "width")?,
            height as u32,
        )),
        (width, _, _) => Ok((
            width as u32,
            side(width as f32 * half_h / half_w, "height")?,
        )),
    }
}

fn render_scene(session: &mut Session, params: &Value) -> Result<Value, String> {
    if sequence::is_sequence(params) {
        return sequence::render_sequence(session, params);
    }
    if params.get("cells").is_some_and(|cells| !cells.is_null()) {
        return sequence::render_cells(session, params);
    }
    render_still(session, params, &mut RenderCache::default(), None)
}

/// One `render` still (and its `views`) with `cache`. `frame` replaces the
/// framed box the call's target would give.
fn render_still(
    session: &mut Session,
    params: &Value,
    cache: &mut RenderCache,
    frame: Option<crate::trace::Frame>,
) -> Result<Value, String> {
    let path = req_str(params, "path")?;
    if path.is_empty() {
        return Err("path is empty".into());
    }
    let samples = opt_i32_or(params, "samples", 16)?;
    let bounces = opt_i32_or(params, "bounces", 4)?;
    let seed = opt_i32_range(params, "seed", 1, 0, i32::MAX)?;
    let animated_seed = opt_bool(params, "animatedSeed")?.unwrap_or(false);
    let frame_number = opt_i32_range(params, "frameNumber", 0, 0, i32::MAX)?;
    let seed = crate::trace::frame_seed(seed as u32, frame_number as u32, animated_seed);
    let denoise = opt_bool(params, "denoise")?.unwrap_or(true);
    let denoiser = match opt_str(params, "denoiser")? {
        Some(text) => crate::denoise::Denoiser::parse(&text)?,
        None => crate::denoise::Denoiser::Auto,
    };
    crate::denoise::check(denoise, denoiser)?;
    let denoise_quality = match opt_str(params, "denoiseQuality")? {
        Some(text) => crate::denoise::Quality::parse(&text)?,
        None => crate::denoise::Quality::High,
    };
    let adaptive = opt_bool(params, "adaptive")?
        .unwrap_or_else(|| crate::ops::default_bool("render", "adaptive"));
    let noise_threshold = opt_f64(params, "noiseThreshold")?.map_or_else(
        || crate::ops::default_f32("render", "noiseThreshold"),
        |value| value as f32,
    );
    let min_samples = opt_f64(params, "minSamples")?.map_or_else(
        || crate::ops::default_i32("render", "minSamples"),
        |value| value as i32,
    );
    let aces = opt_bool(params, "aces")?.unwrap_or(true);
    let stochastic_gi = opt_bool(params, "stochasticGi")?;
    let gpu = opt_bool(params, "gpu")?.unwrap_or(false);
    let albedo_path = opt_str(params, "albedoPath")?;
    let normal_path = opt_str(params, "normalPath")?;
    let atmospheric = opt_bool(params, "atmospheric")?;
    let sky_intensity = opt_f64(params, alias(params, "skyIntensity", "sky-intensity")?)?;
    let sun_intensity = opt_f64(params, alias(params, "sunIntensity", "sun-intensity")?)?;
    let aperture = opt_f64(params, "aperture")?;
    let focus = opt_f64(params, "focus")?;
    let number = |key: &str| -> Result<Option<f32>, String> {
        Ok(opt_f64(params, key)?.map(|value| value as f32))
    };
    let light = crate::still::Light {
        nee: opt_bool(params, "nee")?,
        ris: opt_f64(params, "ris")?.map(|value| value as i32),
        direct_clamp: number("clampDirect")?,
        indirect_clamp: number(alias(params, "clampIndirect", "indirectClamp")?)?,
        bloom: opt_bool(params, "bloom")?,
        bloom_threshold: number("bloomThreshold")?,
        bloom_intensity: number("bloomIntensity")?,
        bloom_radius: number("bloomRadius")?,
        horizon: number("horizon")?,
        sun_elevation: number("sunElevation")?,
        sun_azimuth: number("sunAzimuth")?,
        sun_disc: number("sunDisc")?,
        sun_color: match params.get("sunColor") {
            None | Some(Value::Null) => None,
            Some(value) => {
                let ([r, g, b, _], _) = rgba_value(value, "sunColor")?;
                Some([r, g, b].map(|channel| f32::from(channel) / 255.0))
            }
        },
    };
    let background = render_background(params)?;
    let glass_key = alias(params, "glassMode", "glass-mode")?;
    let glass = match opt_str(params, glass_key)? {
        None => None,
        Some(text) if text == "probabilistic" => Some(GlassMode::Probabilistic),
        Some(text) if text == "absorption" => Some(GlassMode::Absorption),
        Some(_) => {
            return Err(format!(
                "{glass_key} must be 'probabilistic' or 'absorption'"
            ));
        }
    };
    let (yaw, pitch) = view_angles(params)?;
    let framing = framing(session, params)?;
    let orthographic = opt_bool(params, "orthographic")?.unwrap_or(false);
    let show_bones = opt_bool(params, "showBones")?.unwrap_or(false);
    let views = render_views(params)?;
    let pose = match render_pose(params)? {
        Some(pose) => Some(session.checked_pose(pose)?),
        None => None,
    };
    let yaw = yaw.unwrap_or(30.0) as f32;
    let pitch = pitch.unwrap_or(25.0) as f32;
    let mut angles = vec![(yaw, pitch)];
    angles.extend(views.iter().map(|(yaw, pitch, _)| (*yaw, *pitch)));

    let saved_pose = session.pose.clone();
    let saved_bones = session.show_bones;
    if let Some(pose) = pose {
        session.pose = pose;
    }
    let framed_box = match frame {
        Some(frame) => Ok(frame),
        None => target_frame(session, &framing.target),
    };
    let sized = framed_box.and_then(|frame| {
        let (width, height) = still_size(params, 256, &frame, framing.margin, &angles, None)?;
        if width as i64 * height as i64 > MAX_RENDER_PIXELS {
            return Err(format!(
                "{width} x {height} is over {MAX_RENDER_PIXELS} pixels; use model_view for a larger flat view"
            ));
        }
        Ok((frame, width, height))
    });
    let (frame, width, height) = match sized {
        Ok(sized) => sized,
        Err(err) => {
            session.pose = saved_pose;
            return Err(err);
        }
    };
    let still = crate::still::Still {
        width,
        height,
        samples: samples as u32,
        bounces,
        seed,
        aces,
        denoise,
        denoiser: Some(denoiser),
        denoise_quality: Some(denoise_quality),
        atmospheric,
        sky_intensity: sky_intensity.map(|value| value as f32),
        sun_intensity: sun_intensity.map(|value| value as f32),
        aperture: aperture.map(|value| value as f32),
        focus: focus.map(|value| value as f32),
        glass,
        stochastic_gi,
        yaw,
        pitch,
        distance: framing.scale,
        orthographic: Some(orthographic),
        frame: Some(frame),
        margin: framing.margin,
        pixels_per_voxel: None,
        light,
        background,
        adaptive: Some(crate::still::Sampling {
            adaptive,
            noise_threshold,
            min_samples,
        }),
    };
    let (min, max) = still
        .frame
        .as_ref()
        .map(|frame| frame.bounds())
        .unwrap_or_default();
    let framed = json!({"min": min.to_array(), "max": max.to_array()});
    let saved = crate::still::prepare(session, &still);
    crate::still::fit_all(session, &still, &angles);
    session.show_bones = show_bones;
    let distance = session.distance;
    let job = RenderTo {
        width,
        height,
        samples: samples as u32,
        seed: still.seed,
        gpu,
        albedo: albedo_path.as_deref(),
        normal: normal_path.as_deref(),
    };
    let started = std::time::Instant::now();
    let written = render_views_to(session, &job, &path, &views, cache);
    let seconds = started.elapsed().as_secs_f64();
    session.pose = saved_pose;
    session.show_bones = saved_bones;
    crate::still::finish(session, saved);
    let mut reply = json!({
        "path": path,
        "width": width,
        "height": height,
        "samples": samples,
        "framed": framed,
        "distance": distance,
        "denoiser": crate::denoise::ran(denoise, denoiser)
    });
    if let Some(background) = background {
        reply["background"] = background.describe();
    }
    let (files, mean_samples) = written?;
    reply["meanSamples"] = json!((mean_samples * 100.0).round() / 100.0);
    reply["seconds"] = json!((seconds * 1000.0).round() / 1000.0);
    if adaptive {
        reply["adaptive"] = json!({
            "noiseThreshold": (f64::from(noise_threshold) * 1.0e6).round() / 1.0e6,
            "minSamples": min_samples
        });
    }
    if !views.is_empty() {
        reply["views"] = json!(files);
    }
    Ok(reply)
}

/// The flat model view: palette colours of the first cell hit, no light and
/// no tonemap. Orthographic unless the caller asks for perspective.
fn model_view(session: &mut Session, params: &Value) -> Result<Value, String> {
    let path = req_str(params, "path")?;
    if path.is_empty() {
        return Err("path is empty".into());
    }
    let (yaw, pitch) = view_angles(params)?;
    let framing = framing(session, params)?;
    let orthographic = opt_bool(params, "orthographic")?.unwrap_or(true);
    let pixels_per_voxel = opt_f64(params, "pixelsPerVoxel")?;
    if let Some(ppv) = pixels_per_voxel {
        if !orthographic {
            return Err("pixelsPerVoxel needs orthographic".into());
        }
        if !(ppv >= 0.05) || ppv > 256.0 {
            return Err("pixelsPerVoxel must be in 0.05..256".into());
        }
        if params.get("zoom").is_some() || params.get("distance").is_some() {
            return Err("pass pixelsPerVoxel or zoom and distance, not both".into());
        }
    }
    let pixels_per_voxel = pixels_per_voxel.map(|ppv| ppv as f32);
    let show_bones = opt_bool(params, "showBones")?.unwrap_or(false);
    let background = background(params)?;
    let views = render_views(params)?;
    let pose = match render_pose(params)? {
        Some(pose) => Some(session.checked_pose(pose)?),
        None => None,
    };
    let yaw = yaw.unwrap_or(30.0) as f32;
    let pitch = pitch.unwrap_or(25.0) as f32;
    let mut shots = vec![(yaw, pitch, path.clone())];
    shots.extend(views.iter().cloned());
    let angles: Vec<(f32, f32)> = shots.iter().map(|(yaw, pitch, _)| (*yaw, *pitch)).collect();

    let saved_pose = session.pose.clone();
    if let Some(pose) = pose {
        session.pose = pose;
    }
    let sized = target_frame(session, &framing.target).and_then(|frame| {
        let (width, height) = still_size(
            params,
            512,
            &frame,
            framing.margin,
            &angles,
            pixels_per_voxel,
        )?;
        Ok((frame, width, height))
    });
    let (frame, width, height) = match sized {
        Ok(sized) => sized,
        Err(err) => {
            session.pose = saved_pose;
            return Err(err);
        }
    };
    let still = crate::still::Still {
        width,
        height,
        samples: 1,
        bounces: 0,
        seed: 0,
        aces: false,
        denoise: false,
        denoiser: None,
        denoise_quality: None,
        atmospheric: None,
        sky_intensity: None,
        sun_intensity: None,
        aperture: None,
        focus: None,
        glass: None,
        stochastic_gi: None,
        yaw,
        pitch,
        distance: framing.scale,
        orthographic: Some(orthographic),
        frame: Some(frame),
        margin: framing.margin,
        pixels_per_voxel,
        light: crate::still::Light::default(),
        background: None,
        adaptive: None,
    };
    let (min, max) = still
        .frame
        .as_ref()
        .map(|frame| frame.bounds())
        .unwrap_or_default();
    let framed = json!({"min": min.to_array(), "max": max.to_array()});
    let saved = crate::still::prepare(session, &still);
    crate::still::fit_all(session, &still, &angles);
    let mut files = Vec::new();
    let mut written = Ok(());
    for (view_yaw, view_pitch, view_path) in &shots {
        session.yaw = view_yaw.to_radians();
        session.pitch = view_pitch.to_radians();
        let mut rgba = crate::trace::render_flat(session, width, height, background);
        if show_bones {
            crate::trace::draw_bone_overlay(&mut rgba, width, height, session);
        }
        written = crate::trace::write_rgba_png(Path::new(view_path), width, height, &rgba);
        if written.is_err() {
            break;
        }
        files.push(json!({"path": view_path, "yaw": view_yaw, "pitch": view_pitch}));
    }
    let pixels_per_voxel = crate::trace::ortho_pixels_per_voxel(session, height);
    let distance = session.distance;
    session.pose = saved_pose;
    crate::still::finish(session, saved);
    written?;
    let mut reply = json!({
        "path": path,
        "width": width,
        "height": height,
        "orthographic": orthographic,
        "framed": framed,
        "distance": distance
    });
    if orthographic {
        reply["pixelsPerVoxel"] = json!(pixels_per_voxel);
    }
    if !views.is_empty() {
        reply["views"] = json!(files[1..]);
    }
    Ok(reply)
}

/// The fast lit preview: the viewport's mesh and light, rasterised on the
/// CPU and framed on the model or one object.
fn preview(session: &mut Session, params: &Value) -> Result<Value, String> {
    let path = req_str(params, "path")?;
    if path.is_empty() {
        return Err("path is empty".into());
    }
    let sheet = crate::sheet::wanted(params);
    // A sheet's width and height are each tile's.
    let side = if sheet { crate::sheet::TILE } else { 1024 } as i32;
    let mut preview = crate::preview::Preview {
        width: opt_i32_or(params, "width", side)? as u32,
        height: opt_i32_or(params, "height", side)? as u32,
        ..Default::default()
    };
    preview_camera(params, &mut preview)?;
    preview.overlay = overlay_arg(params)?;
    let glb_file = params.get("glb").is_some_and(|value| !value.is_null());
    preview.export = if glb_file {
        None
    } else {
        preview_export(params)?
    };
    preview.counts_label = opt_bool(params, "countsLabel")?.unwrap_or(false);
    preview.lighting = preview_lighting(params)?;
    if let Some(background) = preview.lighting.as_ref().and_then(|l| l.background) {
        preview.background = background;
    }
    if let Some(glb) = opt_str(params, "glb")? {
        return preview_glb(params, &glb, &path, preview);
    }
    if sheet {
        let object = match params.get("object") {
            None | Some(Value::Null) => None,
            Some(Value::String(name)) => Some(name.clone()),
            Some(Value::Number(number)) => Some(number.to_string()),
            Some(_) => return Err("object must be an index or a name".into()),
        };
        preview.isolate = opt_bool(params, "isolate")?.unwrap_or(false);
        preview.antialias = opt_bool(params, "antialias")?.unwrap_or(true);
        if params
            .get("background")
            .is_some_and(|value| !value.is_null())
        {
            preview.background = background(params)?;
        }
        if preview.isolate && object.is_none() {
            return Err("isolate needs object".into());
        }
        if render_pose(params)?.is_some() {
            return Err("pose is not used with a contact sheet".into());
        }
        crate::preview::check(&crate::preview::Preview {
            object: object.as_ref().map(|_| 0),
            ..preview.clone()
        })?;
        return crate::sheet::contact_sheet(
            session,
            params,
            &preview,
            object.as_deref(),
            Path::new(&path),
        );
    }
    preview.object = preview_object(session, params)?;
    preview.isolate = opt_bool(params, "isolate")?.unwrap_or(false);
    preview.antialias = opt_bool(params, "antialias")?.unwrap_or(true);
    if params
        .get("background")
        .is_some_and(|value| !value.is_null())
    {
        preview.background = background(params)?;
    }
    let pose = match render_pose(params)? {
        Some(pose) => Some(session.checked_pose(pose)?),
        None => None,
    };
    let saved_pose = session.pose.clone();
    if let Some(pose) = pose {
        session.pose = pose;
    }
    let started = std::time::Instant::now();
    let written = crate::preview::write(session, &preview, Path::new(&path));
    session.pose = saved_pose;
    let frame = written?;
    let mut reply = json!({
        "path": path,
        "width": preview.width,
        "height": preview.height,
        "yaw": preview.yaw,
        "placementYaw": preview.placement_yaw,
        "pitch": preview.pitch,
        "orthographic": preview.orthographic,
        "previewTriangles": frame.preview_triangles,
        "milliseconds": started.elapsed().as_millis() as u64
    });
    if let Some(export) = export_counts_json(&preview, &frame) {
        reply["export"] = export;
    }
    if let Some(lighting) = &preview.lighting {
        let sun = lighting.sun_direction.unwrap_or_else(|| session.sun_dir());
        reply["lighting"] = lighting.json(sun);
    }
    if let Some(index) = preview.object {
        reply["object"] = json!({"index": index, "name": session.objects[index].name});
    }
    if let Some(ppv) = frame.pixels_per_voxel {
        reply["pixelsPerVoxel"] = json!(ppv);
    }
    if preview.overlay.any() {
        reply["overlay"] = overlay_json(&frame.overlay);
    }
    Ok(reply)
}

/// MCP `preview` `glb`: a written file instead of the document, unlit.
fn preview_glb(
    params: &Value,
    glb: &str,
    path: &str,
    mut preview: crate::preview::Preview,
) -> Result<Value, String> {
    for key in [
        "inputs",
        "variants",
        "reference",
        "object",
        "pose",
        "lighting",
    ] {
        if params.get(key).is_some_and(|value| !value.is_null()) {
            return Err(format!("glb draws the file as it is, without {key}"));
        }
    }
    preview.antialias = opt_bool(params, "antialias")?.unwrap_or(true);
    if params
        .get("background")
        .is_some_and(|value| !value.is_null())
    {
        preview.background = background(params)?;
    }
    let started = std::time::Instant::now();
    let frame = crate::preview::write_glb(Path::new(glb), &preview, Path::new(path))?;
    Ok(json!({
        "path": path,
        "glb": glb,
        "width": preview.width,
        "height": preview.height,
        "yaw": preview.yaw,
        "pitch": preview.pitch,
        "orthographic": preview.orthographic,
        "previewTriangles": frame.preview_triangles,
        "milliseconds": started.elapsed().as_millis() as u64
    }))
}

/// MCP `preview` `preset`, `presets`, `view`, `yaw`, `pitch`,
/// `orthographic`, `margin`, and `fov` onto `preview`. Arguments win over
/// the preset. `placementYaw` then turns the camera the other way, into the
/// frame of an asset turned that much where it is placed.
fn preview_camera(params: &Value, preview: &mut crate::preview::Preview) -> Result<(), String> {
    let preset = match opt_str(params, "preset")? {
        Some(name) => Some(crate::sheet::preset(&name, params.get("presets"))?),
        None => None,
    };
    if let Some(preset) = preset {
        preview.yaw = preset.yaw;
        preview.pitch = preset.pitch;
        preview.orthographic = preset.orthographic;
        preview.fov = preset.fov.unwrap_or(preview.fov);
        preview.margin = preset.margin.unwrap_or(preview.margin);
    }
    let (yaw, pitch) = view_angles(params)?;
    preview.yaw = yaw.map_or(preview.yaw, |value| value as f32);
    preview.pitch = pitch.map_or(preview.pitch, |value| value as f32);
    preview.orthographic = opt_bool(params, "orthographic")?.unwrap_or(preview.orthographic);
    if let Some(margin) = opt_f64(params, "margin")? {
        preview.margin = margin as f32;
    }
    if let Some(fov) = opt_f64(params, "fov")? {
        preview.fov = fov as f32;
    }
    if let Some(turn) = opt_f64(params, "placementYaw")? {
        preview.placement_yaw = turn as f32;
        preview.yaw -= preview.placement_yaw;
    }
    Ok(())
}

/// MCP `preview` `object`: an index or a name.
fn preview_object(session: &Session, params: &Value) -> Result<Option<usize>, String> {
    Ok(match params.get("object") {
        None | Some(Value::Null) => None,
        Some(Value::String(name)) => Some(crate::preview::find_object(session, name)?),
        Some(Value::Number(number)) => {
            let index = number.as_u64().ok_or("object must be an index or a name")?;
            Some(crate::preview::find_object(session, &index.to_string())?)
        }
        Some(_) => return Err("object must be an index or a name".into()),
    })
}

/// MCP `preview` `lighting` (a preset name or an object of lighting
/// fields) with `lightingPresets` (an object or a presets file). `None` is
/// the viewport's light.
pub(crate) fn preview_lighting(
    params: &Value,
) -> Result<Option<crate::lighting::Lighting>, String> {
    let given = params.get("lighting").filter(|value| !value.is_null());
    let presets = params
        .get("lightingPresets")
        .filter(|value| !value.is_null());
    let Some(given) = given else {
        if presets.is_some() {
            return Err("lightingPresets needs lighting to name one".into());
        }
        return Ok(None);
    };
    crate::lighting::Presets::load(presets)?.resolve(given)
}

/// The `export_mesh` options [`mesh_options`] reads: what `preview`
/// `export` and an `export_models` model take beside their own keys.
pub(crate) const MESH_OPTION_KEYS: [&str; 15] = [
    "bevel",
    "bevelMode",
    "merge",
    "vertexColors",
    "exportHidden",
    "splitObjects",
    "colorAtlas",
    "aoStrength",
    "aoRadius",
    "aoTarget",
    "bake",
    "gameView",
    "faceUv",
    "faceUvSeed",
    "faceUvSteps",
];

/// MCP `preview` `export`: the export options its counts use, as
/// `export_mesh` takes them (all off when absent), or false for no counts.
pub(crate) fn preview_export(params: &Value) -> Result<Option<crate::export::MeshExport>, String> {
    match params.get("export") {
        None | Some(Value::Null) | Some(Value::Bool(true)) => Ok(Some(mesh_options(&json!({}))?)),
        Some(Value::Bool(false)) => Ok(None),
        Some(options @ Value::Object(map)) => {
            const KEYS: [&str; 15] = MESH_OPTION_KEYS;
            if let Some(key) = map.keys().find(|key| !KEYS.contains(&key.as_str())) {
                return Err(format!(
                    "export takes the export_mesh options {}, not `{key}`",
                    KEYS.join(", ")
                ));
            }
            Ok(Some(mesh_options(options)?))
        }
        Some(_) => Err("export must be an object of export_mesh options, or false".into()),
    }
}

/// The reply's `export`: the triangles and quads an export with the
/// preview's options writes, and those options, or the export's error.
pub(crate) fn export_counts_json(
    preview: &crate::preview::Preview,
    frame: &crate::preview::Frame,
) -> Option<Value> {
    let options = preview.export.as_ref()?;
    let mut out = mesh_params(options);
    match frame.export.as_ref()? {
        Ok(counts) => {
            out["triangles"] = json!(counts.triangles);
            out["quads"] = json!(counts.quads);
        }
        Err(err) => out["error"] = json!(err),
    }
    Some(out)
}

/// MCP `preview` `overlay`: true or `"all"` for every marker kind, or one of
/// `boxes`, `points`, `connectors`, `markers` (every kind), or a list of
/// them; `overlayLabels` (default true) names each marker.
pub(crate) fn overlay_arg(params: &Value) -> Result<crate::preview::Overlay, String> {
    use crate::preview::Overlay;
    let bad = "overlay must be true, all, markers, boxes, points, connectors, or a list of them";
    let names: Vec<Value> = match params.get("overlay") {
        None | Some(Value::Null) | Some(Value::Bool(false)) => return Ok(Overlay::default()),
        Some(Value::Bool(true)) => vec![json!("all")],
        Some(Value::Array(list)) => list.clone(),
        Some(one @ Value::String(_)) => vec![one.clone()],
        Some(_) => return Err(bad.into()),
    };
    let mut overlay = Overlay::default();
    for name in names {
        match name.as_str().ok_or(bad)? {
            "all" | "markers" => {
                overlay.boxes = true;
                overlay.points = true;
                overlay.connectors = true;
            }
            "boxes" | "collision" => overlay.boxes = true,
            "points" => overlay.points = true,
            "connectors" => overlay.connectors = true,
            _ => return Err(bad.into()),
        }
    }
    overlay.labels = opt_bool(params, "overlayLabels")?.unwrap_or(true);
    Ok(overlay)
}

/// The overlay's markers for a reply.
pub(crate) fn overlay_json(drawn: &[crate::preview::Drawn]) -> Value {
    Value::Array(
        drawn
            .iter()
            .map(|mark| {
                json!({
                    "name": mark.name,
                    "kind": mark.kind,
                    "object": mark.object,
                    "pixel": mark.pixel,
                    "hidden": mark.hidden
                })
            })
            .collect(),
    )
}

/// Move the window camera. frame re-centres on every object first, so a
/// named view always shows the whole model.
fn set_view(session: &mut Session, params: &Value) -> Result<Value, String> {
    let (mut yaw, mut pitch) = view_angles(params)?;
    let preset = match opt_str(params, "preset")? {
        Some(name) => Some(crate::sheet::preset(&name, params.get("presets"))?),
        None => None,
    };
    if let Some(preset) = preset {
        yaw = yaw.or(Some(f64::from(preset.yaw)));
        pitch = pitch.or(Some(f64::from(preset.pitch)));
    }
    let placement = opt_f64(params, "placementYaw")?;
    if let Some(turn) = placement {
        // With no angle given this would turn further on every call.
        yaw = Some(yaw.ok_or("placementYaw needs yaw, view, or preset")? - turn);
    }
    let frame = opt_bool(params, "frame")?.unwrap_or(true);
    let distance = opt_f64(params, "distance")?;
    if let Some(distance) = distance {
        if !frame {
            return Err("distance multiplies the framing distance and needs frame".into());
        }
        if !(distance > 0.0) || distance > 100.0 {
            return Err("distance is out of range".into());
        }
    }
    let orthographic =
        opt_bool(params, "orthographic")?.or(preset.map(|preset| preset.orthographic));
    let bones = opt_bool(params, "bones")?;
    let one_frame = opt_bool(params, "oneFrame")?;
    let temporal = opt_f64(params, "temporalSmooth")?;
    let (old_yaw, old_pitch) = (session.yaw, session.pitch);
    if frame {
        session.frame_camera();
        session.distance *= distance.unwrap_or(1.0) as f32;
    }
    session.yaw = yaw.map_or(old_yaw, |deg| (deg as f32).to_radians());
    session.pitch = pitch.map_or(old_pitch, |deg| (deg as f32).to_radians());
    if let Some(orthographic) = orthographic {
        session.orthographic = orthographic;
    }
    if let Some(bones) = bones {
        session.view_bones = bones;
    }
    if let Some(one_frame) = one_frame {
        session.render_one_frame = one_frame;
    }
    if let Some(temporal) = temporal {
        session.ema_floor = temporal as f32;
    }
    Ok(json!({
        "yaw": session.yaw.to_degrees(),
        "pitch": session.pitch.to_degrees(),
        "distance": session.distance,
        "target": session.target.to_array(),
        "orthographic": session.orthographic,
        "bones": session.view_bones,
        "oneFrame": session.render_one_frame,
        "temporalSmooth": session.ema_floor
    }))
}

/// MCP `set_tool`: the window's tool, mode, slot, and tool options. Ranges
/// are the schema's (`ops::check_arguments`).
fn set_tool(session: &mut Session, params: &Value) -> Result<Value, String> {
    use crate::state::{BrushShape, Tool, ToolMode};
    let tool = match opt_str(params, "tool")? {
        None => None,
        Some(name) => Some(
            Tool::ALL
                .into_iter()
                .find(|tool| tool.id() == name)
                .ok_or_else(|| format!("no tool `{name}`"))?,
        ),
    };
    let mode = match opt_str(params, "mode")?.as_deref() {
        None => None,
        Some("add") => Some(ToolMode::Add),
        Some("remove") => Some(ToolMode::Remove),
        Some("paint") => Some(ToolMode::Paint),
        Some(other) => return Err(format!("mode must be add, remove, or paint, not `{other}`")),
    };
    let shape = match opt_str(params, "shape")?.as_deref() {
        None => None,
        Some("square") => Some(BrushShape::Square),
        Some("circle") => Some(BrushShape::Circle),
        Some(other) => return Err(format!("shape must be square or circle, not `{other}`")),
    };
    let slot = params
        .get("slot")
        .map(|_| opt_i32_or(params, "slot", 0))
        .transpose()?;
    let size = params
        .get("size")
        .map(|_| opt_i32_or(params, "size", 1))
        .transpose()?;
    let seed = params
        .get("seedColor")
        .map(|_| opt_i32_or(params, "seedColor", 1))
        .transpose()?;
    let density = opt_f64(params, "density")?;
    if let Some(tool) = tool {
        session.tool = tool;
    }
    if let Some(mode) = mode {
        session.tool_mode = mode;
    }
    if let Some(slot) = slot {
        session.active_slot = slot as u8;
    }
    if let Some(size) = size {
        session.brush_size = size;
    }
    if let Some(shape) = shape {
        session.brush_shape = shape;
    }
    if let Some(seed) = seed {
        session.foliage_seed = seed;
    }
    if let Some(density) = density {
        session.foliage_density = density as f32;
    }
    Ok(json!({
        "tool": session.tool.id(),
        "mode": match session.tool_mode {
            ToolMode::Add => "add",
            ToolMode::Remove => "remove",
            ToolMode::Paint => "paint",
        },
        "slot": session.active_slot,
        "size": session.brush_size,
        "shape": match session.brush_shape {
            BrushShape::Square => "square",
            BrushShape::Circle => "circle",
        },
        "seedColor": session.foliage_seed,
        "density": session.foliage_density
    }))
}

/// How `render` traces its frames, and where the main view's albedo and
/// normal guides go.
struct RenderTo<'a> {
    width: u32,
    height: u32,
    samples: u32,
    seed: u32,
    gpu: bool,
    albedo: Option<&'a str>,
    normal: Option<&'a str>,
}

/// What the frames of one `render` call share: the GPU device and its
/// uploaded scene, and the CPU tracer's world. A single still starts from an
/// empty cache, so it traces exactly as before. `model` names the traced
/// model; a sequence bumps it when a frame swaps in another file or another
/// cell count, so nothing built for the last model is reused.
#[derive(Default)]
struct RenderCache {
    gpu: Option<crate::trace_gpu::Headless>,
    gpu_model: u64,
    world: Option<((u64, u64), crate::trace::StillWorld)>,
    model: u64,
    writer: Option<PngWriter>,
}

impl RenderCache {
    /// The next frame traces another model.
    fn model_changed(&mut self) {
        self.model = self.model.wrapping_add(1);
    }

    /// Encode and write the GPU frames' PNGs on another thread, so the next
    /// frame traces while the last one is compressed. [`Self::finish`]
    /// waits for them.
    fn write_in_background(&mut self) {
        self.writer.get_or_insert_with(PngWriter::new);
    }

    /// Wait for the PNGs written in the background; the first error.
    fn finish(&mut self) -> Result<(), String> {
        match self.writer.take() {
            Some(writer) => writer.finish(),
            None => Ok(()),
        }
    }

    fn write_rgba(
        &mut self,
        path: &str,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    ) -> Result<(), String> {
        match &self.writer {
            Some(writer) => writer.send(path, width, height, rgba),
            None => crate::trace::write_rgba_png(Path::new(path), width, height, &rgba),
        }
    }
}

/// RGBA PNGs written in file order by one thread. At most two frames wait,
/// so a long sequence does not hold every frame in memory.
struct PngWriter {
    queue: std::sync::mpsc::SyncSender<(String, u32, u32, Vec<u8>)>,
    thread: std::thread::JoinHandle<Result<(), String>>,
}

impl PngWriter {
    fn new() -> Self {
        let (queue, frames) = std::sync::mpsc::sync_channel::<(String, u32, u32, Vec<u8>)>(2);
        let thread = std::thread::spawn(move || {
            let mut first_error = Ok(());
            for (path, width, height, rgba) in frames {
                let written = crate::trace::write_rgba_png(Path::new(&path), width, height, &rgba);
                if first_error.is_ok() {
                    first_error = written;
                }
            }
            first_error
        });
        Self { queue, thread }
    }

    fn send(&self, path: &str, width: u32, height: u32, rgba: Vec<u8>) -> Result<(), String> {
        self.queue
            .send((path.to_string(), width, height, rgba))
            .map_err(|_| "the PNG writer stopped".to_string())
    }

    fn finish(self) -> Result<(), String> {
        drop(self.queue);
        self.thread
            .join()
            .map_err(|_| "the PNG writer panicked".to_string())?
    }
}

/// One frame to `path`, on the CPU or the GPU, with the guides when asked.
/// Returns the samples traced per pixel, on average.
fn render_frame(
    session: &Session,
    job: &RenderTo,
    path: &str,
    guides: bool,
    cache: &mut RenderCache,
) -> Result<f64, String> {
    if job.gpu {
        let size = [job.width, job.height];
        let gpu = match &mut cache.gpu {
            Some(gpu) => {
                if cache.gpu_model != cache.model {
                    gpu.forget_scene();
                }
                gpu
            }
            None => cache.gpu.insert(crate::trace_gpu::Headless::new(size)?),
        };
        cache.gpu_model = cache.model;
        let albedo = job.albedo.filter(|_| guides);
        let normal = job.normal.filter(|_| guides);
        let read_guides = albedo.is_some() || normal.is_some();
        let frame = gpu.render(session, size, job.seed, read_guides)?;
        let mean_samples = frame.mean_samples;
        cache.write_rgba(path, frame.width, frame.height, frame.rgba)?;
        if let Some(file) = albedo {
            let rgba = crate::trace::albedo_rgba(&frame.albedo);
            cache.write_rgba(file, job.width, job.height, rgba)?;
        }
        if let Some(file) = normal {
            let rgba = crate::trace::normal_rgba(&frame.normal);
            cache.write_rgba(file, job.width, job.height, rgba)?;
        }
        Ok(mean_samples)
    } else {
        let guide = |file: Option<&str>, rgba: Vec<u8>| -> Result<(), String> {
            match file.filter(|_| guides) {
                Some(file) => {
                    crate::trace::write_rgba_png(Path::new(file), job.width, job.height, &rgba)
                }
                None => Ok(()),
            }
        };
        let key = (cache.model, crate::trace::scene_key(session));
        if cache.world.as_ref().is_none_or(|(built, _)| *built != key) {
            cache.world = Some((key, crate::trace::StillWorld::new(session)));
        }
        let world = &cache.world.as_ref().expect("built above").1;
        let image = crate::trace::render_still_in(
            world,
            session,
            job.width,
            job.height,
            job.samples,
            job.seed,
        );
        crate::trace::write_png(Path::new(path), &image, session)?;
        guide(job.albedo, crate::trace::albedo_rgba(image.albedo()))?;
        guide(job.normal, crate::trace::normal_rgba(image.normal()))?;
        Ok(image.mean_samples())
    }
}

fn render_views_to(
    session: &mut Session,
    job: &RenderTo,
    path: &str,
    views: &[(f32, f32, String)],
    cache: &mut RenderCache,
) -> Result<(Vec<Value>, f64), String> {
    let mean_samples = render_frame(session, job, path, true, cache)?;
    let mut files = Vec::new();
    let yaw = session.yaw;
    let pitch = session.pitch;
    for (view_yaw, view_pitch, view_path) in views {
        session.yaw = view_yaw.to_radians();
        session.pitch = view_pitch.to_radians();
        render_frame(session, job, view_path, false, cache)?;
        files.push(json!({"path": view_path, "yaw": view_yaw, "pitch": view_pitch}));
    }
    session.yaw = yaw;
    session.pitch = pitch;
    Ok((files, mean_samples))
}

/// Run one method on the session. A panic inside it is caught and becomes
/// an error: the edits since the last undo step are put back, so the MCP
/// server, the control port, and the window keep the document instead of
/// dying with it.
pub fn apply(session: &mut Session, method: &str, params: &Value) -> Result<Value, String> {
    let mark = session.undo_mark();
    let run = std::panic::AssertUnwindSafe(|| apply_unguarded(session, method, params));
    match std::panic::catch_unwind(run) {
        Ok(result) => result,
        Err(payload) => {
            session.recover_from_panic(mark);
            let detail = payload
                .downcast_ref::<&str>()
                .map(|text| text.to_string())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "no message".into());
            Err(format!(
                "internal error in {method}: {detail}. The document is as it was before the call; please report this."
            ))
        }
    }
}

fn apply_unguarded(session: &mut Session, method: &str, params: &Value) -> Result<Value, String> {
    let params = if params.is_null() {
        Value::Object(Map::new())
    } else {
        params.clone()
    };
    // A box given as min and max becomes the corners every tool reads,
    // before the world-space hand-off moves them.
    let mut params = params;
    crate::ops::bounds::normalize_method(method, &mut params)?;
    // split_parts reads its own space: its points are in the source's frame.
    if is_world(&params)? && method != "object.split_parts" {
        return apply_world(session, method, &params);
    }
    // After the world-space hand-off, which says so itself when a method
    // takes no space world, and which calls back here with local arguments.
    crate::ops::check_arguments(method, &params)?;
    let mut params = params;
    crate::ops::fill_defaults(method, &mut params);
    #[cfg(test)]
    if method == "test.panic_after_edit" {
        session.write_cells(&[(0, 0, 0, 3)])?;
        panic!("a test panic");
    }
    match method {
        "document.new" => {
            session.replace_empty();
            Ok(json!({"ok": true}))
        }
        "document.open" => {
            let path = req_str(&params, "path")?;
            session.open_vox(Path::new(&path))?;
            match opt_str(&params, "detail")?.as_deref() {
                None | Some("summary") => Ok(open_summary(session)),
                Some("full") => inspect(session, &params),
                Some(_) => Err("detail must be summary or full".to_string()),
            }
        }
        "document.save" => {
            let path = match opt_str(&params, "path")? {
                Some(path) => path,
                None => session
                    .path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .ok_or_else(|| "document has no path; pass path".to_string())?,
            };
            session.write_vox(Path::new(&path))?;
            let voxels: usize = session
                .objects
                .iter()
                .map(|object| object.cells.values().filter(|slot| **slot != 0).count())
                .sum();
            let objects = session
                .objects
                .iter()
                .filter(|object| object.cells.values().any(|slot| *slot != 0))
                .count();
            Ok(json!({"path": path, "voxels": voxels, "objects": objects}))
        }
        "document.inspect" => inspect(session, &params),
        "voxel.batch" => batch::apply_batch(session, &params),
        "voxel.get" => {
            let (x, y, z) = xyz(&params)?;
            let palette = session.active().cells.get(&(x, y, z)).copied().unwrap_or(0);
            Ok(json!({"x": x, "y": y, "z": z, "palette": palette}))
        }
        "voxel.set" => {
            let (x, y, z) = xyz(&params)?;
            let palette = req_i32(&params, "palette")?;
            let changed = session.write_cells(&[(x, y, z, palette)])?;
            Ok(json!({"x": x, "y": y, "z": z, "palette": palette, "changed": changed}))
        }
        "voxel.set_many" => {
            let (writes, mirrored) = set_many_writes(&session.active().cells, &params)?;
            let changed = session.write_cells(&writes)?;
            let mut reply = json!({"changed": changed, "voxels": session.voxel_count()});
            if let Some(mirrored) = mirrored {
                reply["mirrored"] = json!(mirrored);
            }
            Ok(reply)
        }
        "voxel.fill" => sculpt_fill(session, &params, Sculpt::Box),
        "voxel.ellipsoid" => sculpt_fill(session, &params, Sculpt::Ellipsoid),
        "voxel.rounded" => sculpt_fill(session, &params, Sculpt::RoundedBox),
        "voxel.tube" => sculpt_fill(session, &params, Sculpt::Tube),
        "voxel.generate" => sculpt_fill(session, &params, Sculpt::Generate),
        "voxel.polygon" => sculpt_fill(session, &params, Sculpt::Polygon),
        "voxel.carve" => carve(session, &params),
        "voxel.recolor" => edit::recolor(session, &params),
        "voxel.surface_stroke" => edit::surface_stroke(session, &params),
        "voxel.shell_plates" => edit::shell_plates(session, &params),
        "voxel.components" => edit::components(session, &params),
        "voxel.deterrace" => edit::deterrace(session, &params),
        "voxel.reduce_palette" => edit::reduce_palette(session, &params),
        "object.split_parts" => edit::split_parts(session, &params),
        "voxel.smooth" => smooth(session, &params),
        "voxel.break" => break_end(session, &params),
        "voxel.scatter" => scatter(session, &params),
        "voxel.joints" => stone::apply_stone(session, &params, Stone::Joints),
        "voxel.column_relief" => stone::apply_stone(session, &params, Stone::Relief),
        "voxel.weather" => stone::apply_stone(session, &params, Stone::Weather),
        "voxel.moss" => stone::apply_stone(session, &params, Stone::Moss),
        "voxel.algae" => stone::apply_stone(session, &params, Stone::Algae),
        "voxel.vines" => stone::apply_stone(session, &params, Stone::Vines),
        "voxel.sweep" => stone::apply_stone(session, &params, Stone::Sweep),
        "voxel.trim_outline" => stone::apply_stone(session, &params, Stone::Trim),
        "voxel.deform" => organic::apply_organic(session, &params, Organic::Deform),
        "voxel.loft" => organic::apply_organic(session, &params, Organic::Loft),
        "voxel.blend_shapes" => blend::apply_blend(session, &params),
        "voxel.brush" => organic::apply_organic(session, &params, Organic::Brush),
        "voxel.carve_from_views" => silhouette::carve_from_views(session, &params),
        "voxel.project_paint" => silhouette::project_paint(session, &params),
        "voxel.paint_from_views" => silhouette::paint_from_views(session, &params),
        "voxel.decal" => silhouette::decal(session, &params),
        "voxel.fit_to_views" => silhouette::fit_to_views(session, &params),
        "voxel.optimize_to_views" => silhouette::optimize_to_views(session, &params),
        "voxel.orient_to_views" => silhouette::orient_to_views(session, &params),
        "render.compare_silhouette" => silhouette::compare_silhouette(session, &params),
        "image.measure_sheet" => silhouette::measure_sheet(&params),
        "image.pixelate_views" => silhouette::pixelate_views(session, &params),
        "mesh.import" => import::apply_import(session, &params),
        "voxel.bark" => stone::apply_stone(session, &params, Stone::Bark),
        "voxel.planks" => stone::apply_stone(session, &params, Stone::Planks),
        "voxel.cavity_tint" => stone::apply_cavity(session, &params),
        "voxel.radial_relief" => stone::apply_radial(session, &params),
        "voxel.foliage" => stone::apply_stone(session, &params, Stone::Foliage),
        "marker.set" => markers::set_marker(session, &params),
        "marker.remove" => markers::remove_marker(session, &params),
        "marker.list" => Ok(markers::list_markers(session)),
        "marker.collision" => collision::collision_from_voxels(session, &params),
        "voxel.get_box" => {
            let cells: Vec<Value> = box_cells(&session.active().cells, &params)?
                .into_iter()
                .map(|(x, y, z, palette)| json!({"x": x, "y": y, "z": z, "palette": palette}))
                .collect();
            Ok(json!({"cells": cells}))
        }
        "face_uv.set" => {
            let face_uv = if opt_bool(&params, "off")?.unwrap_or(false) {
                None
            } else {
                let whole = |key: &str| {
                    params
                        .get(key)
                        .and_then(Value::as_u64)
                        .and_then(|value| u32::try_from(value).ok())
                        .ok_or_else(|| format!("{key} must be a whole number"))
                };
                Some(crate::export::face_uv::FaceUv {
                    seed: whole("seed")?,
                    steps: whole("steps")?,
                })
            };
            let changed = session.set_face_uv(face_uv);
            Ok(json!({"changed": changed, "faceUv": face_uv_json(session.face_uv)}))
        }
        "palette.set" => {
            let slots = palette_slots(&params)?;
            let changed = session.write_palette(&slots);
            Ok(json!({"changed": changed}))
        }
        "object.set_active" => {
            let index = req_i32(&params, "index")?;
            if index < 0 || index as usize >= session.objects.len() {
                return Err(format!(
                    "object index {index} is out of range ({} objects)",
                    session.objects.len()
                ));
            }
            session.select_object(index as usize);
            Ok(json!({"activeObject": session.selected}))
        }
        "object.add" => {
            let name = opt_str(&params, "name")?;
            let position = opt_ivec3(&params, "position")?.unwrap_or([0, 0, 0]);
            let size = opt_ivec3(&params, "size")?;
            let key = alias(&params, "makeActive", "make_active")?;
            let make_active = opt_bool(&params, key)?.unwrap_or(true);
            let index = session.add_object(name.as_deref(), position, size, make_active)?;
            Ok(json!({
                "index": index,
                "name": session.objects[index].name,
                "position": position,
                "activeObject": session.selected,
            }))
        }
        "object.set" => {
            let index = object_index(&params, session)?;
            let name = opt_str(&params, "name")?;
            let position = opt_ivec3(&params, "position")?;
            let hidden = opt_bool(&params, "hidden")?;
            session.set_object(index, name.as_deref(), position, hidden)?;
            let object = &session.objects[index];
            Ok(json!({
                "index": index,
                "name": object.name,
                "position": [object.translation.0, object.translation.1, object.translation.2],
                "hidden": object.hidden,
            }))
        }
        "object.remove" => {
            let index = object_index(&params, session)?;
            let count = session.objects.len();
            session.remove_object(index)?;
            let shifted = index + 1 < count;
            let mut body = json!({
                "removed": index,
                "objectCount": session.objects.len(),
                "activeObject": session.selected,
                "indicesShifted": shifted,
            });
            if shifted {
                body["note"] = json!(format!("object indices after {index} decreased by 1"));
            }
            Ok(body)
        }
        "edit.undo" => {
            if !session.can_undo() {
                return Err("nothing to undo".into());
            }
            session.undo();
            Ok(json!({"canUndo": session.can_undo(), "canRedo": session.can_redo()}))
        }
        "edit.redo" => {
            if !session.can_redo() {
                return Err("nothing to redo".into());
            }
            session.redo();
            Ok(json!({"canUndo": session.can_undo(), "canRedo": session.can_redo()}))
        }
        "rig.add" => {
            let name = req_str(&params, "name")?;
            let parent = opt_str(&params, "parent")?;
            let pivot = req_vec3(&params, "pivot")?;
            let rotation = opt_vec4(&params, "rotation")?;
            let rest = opt_vec4(&params, "rest")?;
            session.transaction(|session| {
                session.add_bone(&name, parent.as_deref(), pivot, rotation)?;
                if let Some(rest) = rest {
                    session.set_bone_rest(&name, rest)?;
                }
                Ok(())
            })?;
            Ok(json!({"name": name, "count": session.skeleton.bones.len()}))
        }
        "rig.set" => {
            let name = req_str(&params, "name")?;
            let parent = parent_update(&params)?;
            let mut pivot = opt_vec3(&params, "pivot")?;
            let rotation = opt_vec4(&params, "rotation")?;
            let rename = opt_str(&params, "rename")?;
            let rest = opt_vec4(&params, "rest")?;
            let rest_from_pose = opt_bool(&params, "restFromPose")?.unwrap_or(false);
            if rest.is_some() && rest_from_pose {
                return Err("give rest or restFromPose, not both".into());
            }
            let joint = opt_bool(&params, "joint")?.unwrap_or(false);
            if !joint && (params.get("snap").is_some() || params.get("band").is_some()) {
                return Err("snap and band need joint: true".into());
            }
            let report = if joint {
                if pivot.is_some() {
                    return Err("give pivot or joint, not both".into());
                }
                let report =
                    session.measure_joint(&name, parent.clone(), joint_options(&params)?)?;
                pivot = Some(report.joint.pivot);
                Some(report)
            } else {
                None
            };
            let current = rename.clone().unwrap_or_else(|| name.clone());
            let touches_bone =
                parent.is_some() || pivot.is_some() || rotation.is_some() || rename.is_some();
            session.transaction(|session| {
                if touches_bone || (rest.is_none() && !rest_from_pose) {
                    session.set_bone(&name, parent, pivot, rotation, rename.as_deref())?;
                }
                if let Some(rest) = rest {
                    session.set_bone_rest(&current, rest)?;
                }
                if rest_from_pose {
                    session.pose_to_rest(&current)?;
                }
                Ok(())
            })?;
            let mut reply = json!({"name": current});
            if rest.is_some() || rest_from_pose {
                if let Some(index) = session.skeleton.index_of(&current) {
                    reply["rest"] = json!(session.skeleton.bones[index].rest);
                }
            }
            if let Some(report) = report {
                let mut joint = report.to_json();
                joint["name"] = json!(current);
                reply = joint;
            }
            Ok(reply)
        }
        "rig.joints" => {
            let bones = match params.get("bones") {
                None | Some(Value::Null) => None,
                Some(Value::Array(items)) => Some(
                    items
                        .iter()
                        .map(|item| {
                            item.as_str()
                                .map(str::to_string)
                                .ok_or_else(|| "bones must be bone names".to_string())
                        })
                        .collect::<Result<Vec<String>, String>>()?,
                ),
                Some(_) => return Err("bones must be an array of bone names".into()),
            };
            let (placed, skipped) =
                session.place_joints(bones.as_deref(), joint_options(&params)?)?;
            Ok(json!({
                "placed": placed.iter().map(|r| r.to_json()).collect::<Vec<_>>(),
                "skipped": skipped.iter().map(|(name, reason)| json!({"name": name, "reason": reason})).collect::<Vec<_>>(),
            }))
        }
        "rig.remove" => {
            let name = req_str(&params, "name")?;
            session.remove_bone(&name)?;
            Ok(json!({"removed": name}))
        }
        "rig.bind" => {
            let index = req_i32(&params, "index")?;
            if index < 0 {
                return Err(format!(
                    "object index {index} is out of range ({} objects)",
                    session.objects.len()
                ));
            }
            let bone = bind_name(&params)?;
            session.bind_object(index as usize, bone.as_deref())?;
            Ok(json!({"index": index, "bone": bone}))
        }
        "rig.list" => Ok(bones_json(session)),
        "pose.set" => {
            let pose = render_pose(&params)?.ok_or("pose is required")?;
            session.set_pose(pose)?;
            Ok(json!({"bones": session.pose.len()}))
        }
        "pose.clear" => {
            session.clear_pose();
            Ok(json!({"bones": 0}))
        }
        "clip.add" => {
            let name = req_str(&params, "name")?;
            session.add_clip(&name)?;
            Ok(json!({"name": name}))
        }
        "clip.keys" => {
            let name = req_str(&params, "name")?;
            let bone = req_str(&params, "bone")?;
            let keys = clip_keys(&params)?;
            session.set_clip_keys(&name, &bone, keys)?;
            Ok(json!({"name": name, "bone": bone}))
        }
        "clip.list" => Ok(clips_json(session)),
        "clip.remove" => {
            let name = req_str(&params, "name")?;
            session.remove_clip(&name)?;
            Ok(json!({"name": name}))
        }
        "object.split" => edit::split_object(session, &params),
        "object.clear" => edit::clear_object(session, &params),
        "strand.add" => strands::add_strand(session, &params),
        "strand.edit" => strands::edit_strand(session, &params),
        "strand.remove" => strands::remove_strand(session, &params),
        "strand.list" => strands::list_strands(session, &params),
        "strand.bake" => strands::bake_strands(session, &params),
        "skin.set" => skin::set_skin(session, &params),
        "object.mirror" => {
            let index = req_i32(&params, "index")?;
            if index < 0 {
                return Err(format!(
                    "object index {index} is out of range ({} objects)",
                    session.objects.len()
                ));
            }
            let axis = match req_str(&params, "axis")?.as_str() {
                "x" => 0,
                "y" => 1,
                "z" => 2,
                _ => return Err("axis must be x, y, or z".into()),
            };
            let name = req_str(&params, "name")?;
            let position = opt_ivec3(&params, "position")?;
            let mirror_bones = opt_bool(&params, "mirrorBones")?.unwrap_or(false);
            let (created, bones) =
                session.mirror_object(index as usize, axis, &name, position, mirror_bones)?;
            let at = session.objects[created].translation;
            Ok(
                json!({"index": created, "name": name, "bones": bones, "position": [at.0, at.1, at.2]}),
            )
        }
        "render" => render_scene(session, &params),
        "render.flat" => model_view(session, &params),
        "render.preview" => preview(session, &params),
        "view.set" => set_view(session, &params),
        "view.tool" => set_tool(session, &params),
        "script.set" => {
            let index = script_index(session, &params)?;
            let source = req_str(&params, "source")?;
            session.set_script(index, &source)?;
            Ok(script_json(session, index))
        }
        "script.get" => {
            let index = script_index(session, &params)?;
            Ok(script_json(session, index))
        }
        "script.params" => {
            let index = script_index(session, &params)?;
            let values = params
                .get("values")
                .and_then(Value::as_object)
                .ok_or("values must be an object")?;
            let mut updates = Vec::new();
            for (name, value) in values {
                let Some(spec) = session.objects[index]
                    .script
                    .params
                    .iter()
                    .find(|param| param.name == *name)
                else {
                    return Err(format!("unknown parameter `{name}`"));
                };
                let parsed = crate::script::parse_param(&spec.value, value)
                    .map_err(|err| format!("`{name}`: {err}"))?;
                updates.push((name.clone(), parsed));
            }
            session.set_script_params(index, &updates)?;
            Ok(serde_json::json!({
                "params": session.objects[index]
                    .script
                    .params
                    .iter()
                    .map(crate::script::param_json)
                    .collect::<Vec<_>>()
            }))
        }
        "script.params.list" => {
            let index = script_index(session, &params)?;
            Ok(serde_json::json!({
                "params": session.objects[index]
                    .script
                    .params
                    .iter()
                    .map(crate::script::param_json)
                    .collect::<Vec<_>>()
            }))
        }
        "script.regenerate" => {
            let index = script_index(session, &params)?;
            let timeout = match params.get("timeoutSeconds") {
                None | Some(Value::Null) => Some(crate::script::SCRIPT_TIMEOUT),
                Some(value) => {
                    let seconds = value
                        .as_f64()
                        .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
                        .ok_or("timeoutSeconds must be a number >= 0")?;
                    (seconds > 0.0).then(|| std::time::Duration::from_secs_f64(seconds))
                }
            };
            session.regenerate_script_within(index, timeout)?;
            Ok(serde_json::json!({
                "object": index,
                "voxels": session.objects[index].cells.len(),
                "objects": session.objects.len(),
            }))
        }
        "mesh.export" => export_mesh(session, &params),
        "mesh.export_batch" => export_batch(session, &params),
        "mesh.bake_scene" => bake_scene(&params),
        "mesh.export_variants" => crate::variants::export_variants(session, &params),
        "ui.screenshot" | "ui.inspect" | "ui.click" => Err(NO_WINDOW.into()),
        "control.methods" => Ok(crate::ops::methods_help()),
        "ping" => Ok(json!("pong")),
        "server.version" => Ok(json!(env!("CARGO_PKG_VERSION"))),
        other => Err(format!(
            "unknown method `{other}`; `control.methods` lists them"
        )),
    }
}

/// A tool with `space: "world"`: its world cells become the local cells of
/// the object it edits (the active one; `split_object`'s source), and the
/// reply's coordinates world cells again.
fn apply_world(session: &mut Session, method: &str, params: &Value) -> Result<Value, String> {
    let object = match method {
        "object.split" => edit::object_arg(session, params, "index")?.unwrap_or(session.selected),
        _ => session
            .selected
            .min(session.objects.len().saturating_sub(1)),
    };
    let offset = session.objects[object].translation;
    let local = to_local(method, params, offset)?;
    let mut reply = apply(session, method, &local)?;
    let reply_offset = match method {
        // The bounds of a split are the target's local cells.
        "object.split" => {
            let at = &reply["position"];
            let axis = |i: usize| at[i].as_i64().unwrap_or(0) as i32;
            (axis(0), axis(1), axis(2))
        }
        _ => offset,
    };
    space::to_world_reply(&mut reply, reply_offset);
    Ok(reply)
}

/// The `reply` option of the export tools: `compact` (the default) counts
/// the markers by kind, `full` lists each one.
pub(crate) fn full_reply(params: &Value) -> Result<bool, String> {
    match params.get("reply") {
        None | Some(Value::Null) => Ok(false),
        Some(Value::String(mode)) if mode == "compact" => Ok(false),
        Some(Value::String(mode)) if mode == "full" => Ok(true),
        Some(_) => Err("reply must be \"compact\" or \"full\"".into()),
    }
}

/// Markers as `{kind: count}`, from a `markers_json` list.
pub(crate) fn marker_counts(markers: &Value) -> Value {
    let mut kinds = Map::new();
    for marker in markers.as_array().into_iter().flatten() {
        let kind = marker["kind"].as_str().unwrap_or("other").to_string();
        let count = kinds.get(&kind).and_then(Value::as_u64).unwrap_or(0);
        kinds.insert(kind, json!(count + 1));
    }
    Value::Object(kinds)
}

/// An export reply's markers: every one with `full`, else counted by kind.
fn reply_markers(session: &Session, full: bool) -> Value {
    let markers = session.markers_json();
    if full {
        markers
    } else {
        marker_counts(&markers)
    }
}

fn export_mesh(session: &Session, params: &Value) -> Result<Value, String> {
    let path = req_str(params, "path")?;
    let full = full_reply(params)?;
    let options = mesh_options(params)?;
    let written = write_mesh(session, &path, &options)?;
    Ok(json!({
        "path": path,
        "quads": written["quads"],
        "triangles": written["triangles"],
        "merge": options.merge,
        "vertexColors": options.vertex_colors,
        "colorAtlas": options.color_atlas,
        "aoStrength": options.ao_strength,
        "aoRadius": options.ao_radius,
        "aoTarget": options.ao_target.name(),
        "structure": written["structure"],
        "markers": reply_markers(session, full),
    }))
    .map(|mut reply: Value| {
        if let Some(bake) = &options.bake {
            reply["bake"] = bake.json();
        }
        if let Some(face_uv) = crate::export::face_uv_reply(session, &options) {
            reply["faceUv"] = face_uv;
        }
        state_scene_shift(session, &mut reply);
        reply
    })
}

/// State a nonzero scene shift in a reply, so a moved frame is never silent.
fn state_scene_shift(session: &Session, reply: &mut Value) {
    if let (Some(shift), Some(note)) = (session.scene_shift(), session.scene_shift_note()) {
        reply["sceneShift"] = json!(shift);
        reply["sceneShiftNote"] = json!(note);
    }
}

/// MCP `bake_scene`: `scene` is the JSON, or the path of a file holding it,
/// whose folder its relative paths start from.
pub(crate) fn bake_scene(params: &Value) -> Result<Value, String> {
    let path = req_str(params, "path")?;
    let (scene, dir) = match params.get("scene") {
        Some(Value::String(file)) => {
            let text = std::fs::read_to_string(file)
                .map_err(|err| format!("Could not read {file}: {err}"))?;
            let scene =
                serde_json::from_str(&text).map_err(|err| format!("{file} is not JSON: {err}"))?;
            let dir = Path::new(file).parent().map(Path::to_path_buf);
            (scene, dir.unwrap_or_default())
        }
        Some(scene @ Value::Object(_)) => (scene.clone(), std::path::PathBuf::new()),
        _ => return Err("scene must be a scene object or the path of a JSON file".into()),
    };
    let scene = crate::export::scene::SceneBake::parse(&scene, &dir, params.get("bake"))?;
    crate::export::scene::bake_scene(&scene, Path::new(&path))
}

fn export_batch(session: &Session, params: &Value) -> Result<Value, String> {
    let models = params
        .get("models")
        .and_then(Value::as_array)
        .ok_or_else(|| "models must be an array of 1 to 16 exports".to_string())?;
    if models.is_empty() || models.len() > 16 {
        return Err("models must contain 1 to 16 exports".into());
    }
    // Duplicate output names are a malformed batch, not independent per-model failures.
    // Check the complete batch before an export can replace an existing file.
    let mut outputs = HashSet::new();
    let mut existing: Vec<PathBuf> = Vec::new();
    for model in models {
        if let Some(path) = model
            .get("path")
            .and_then(Value::as_str)
            .filter(|path| path.ends_with(".glb"))
        {
            let key = export_destination_key(Path::new(path))?;
            let mut aliases_existing = false;
            if Path::new(path).is_file() {
                for previous in &existing {
                    aliases_existing |= same_file::is_same_file(path, previous)
                        .map_err(|error| format!("Cannot compare output files: {error}"))?;
                }
                existing.push(PathBuf::from(path));
            }
            if !outputs.insert(key) || aliases_existing {
                return Err(format!("Duplicate output destination: {path}. Use distinct names, including case-only aliases."));
            }
        }
    }
    let full = full_reply(params)?;
    let mut written = Vec::with_capacity(models.len());
    let mut failed = 0;
    for (index, model) in models.iter().enumerate() {
        match export_model(session, model, full) {
            Ok(value) => written.push(value),
            Err(error) => {
                failed += 1;
                written.push(json!({"ok": false, "index": index, "error": error}));
            }
        }
    }
    Ok(json!({
        "ok": failed == 0,
        "models": written,
        "failed": failed,
    }))
}

fn export_destination_key(path: &Path) -> Result<String, String> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|error| error.to_string())?
            .join(path)
    };
    let ancestor = absolute
        .ancestors()
        .find(|part| std::fs::symlink_metadata(part).is_ok())
        .ok_or("No existing output ancestor.")?;
    let mut resolved = ancestor.canonicalize().map_err(|error| error.to_string())?;
    resolved.push(
        absolute
            .strip_prefix(ancestor)
            .map_err(|error| error.to_string())?,
    );
    let mut normalized = PathBuf::new();
    for component in resolved.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    // Portable batches must not rely on a case-sensitive output filesystem.
    Ok(normalized
        .to_string_lossy()
        .replace('\\', "/")
        .to_lowercase())
}

fn export_model(session: &Session, model: &Value, full: bool) -> Result<Value, String> {
    let Some(map) = model.as_object() else {
        return Err("each model must be an object".into());
    };
    let mut keys = vec!["path", "source"];
    keys.extend(MESH_OPTION_KEYS);
    crate::ops::check_item_keys("the model", map, &keys)?;
    let path = req_str(model, "path")?;
    let options = mesh_options(model)?;
    let source = opt_str(model, "source")?;
    let (document, source) = match source {
        Some(source) => {
            if !source.ends_with(".vox") {
                return Err(format!("source must be a .vox file ({source})"));
            }
            let mut loaded = Session::new();
            loaded.open_vox(Path::new(&source))?;
            (loaded, Some(source))
        }
        None => {
            // The open document. Cloning the session would copy the undo stacks,
            // so the export reads it in place. open_vox above uses its own session.
            return finish_export(session, &path, &options, None, full);
        }
    };
    finish_export(&document, &path, &options, source, full)
}

fn finish_export(
    session: &Session,
    path: &str,
    options: &crate::export::MeshExport,
    source: Option<String>,
    full: bool,
) -> Result<Value, String> {
    if !path.ends_with(".glb") {
        return Err(format!("path must end in .glb ({path})"));
    }
    let written = write_mesh(session, path, options)?;
    let mut body = json!({
        "ok": true,
        "path": path,
        "quads": written["quads"],
        "triangles": written["triangles"],
        "bytes": written["bytes"],
        "structure": written["structure"],
        "markers": reply_markers(session, full),
    });
    if let Some(source) = source {
        body["source"] = json!(source);
    }
    if let Some(face_uv) = crate::export::face_uv_reply(session, options) {
        body["faceUv"] = face_uv;
    }
    state_scene_shift(session, &mut body);
    Ok(body)
}

fn write_mesh(
    session: &Session,
    path: &str,
    options: &crate::export::MeshExport,
) -> Result<Value, String> {
    let file = Path::new(path);
    crate::state::create_parent(file)?;
    let quads = crate::export::export_with(session, file, options)?;
    let bytes = std::fs::read(file).map_err(|err| format!("Could not read {path}: {err}"))?;
    let structure = crate::export::gltf_structure(&bytes)?;
    let triangles = crate::export::glb_triangles(&bytes)?;
    Ok(
        json!({"quads": quads, "triangles": triangles, "bytes": bytes.len(), "structure": structure}),
    )
}

/// The export fields of [`mesh_options`] for `options`, so the editor's
/// Export panel can call the batch export with its settings.
pub fn mesh_params(options: &crate::export::MeshExport) -> Value {
    let mut params = json!({
        "merge": options.merge,
        "vertexColors": options.vertex_colors,
        "exportHidden": options.export_hidden,
        "splitObjects": options.split_objects,
        "colorAtlas": options.color_atlas,
        "aoStrength": options.ao_strength,
        "aoRadius": options.ao_radius,
        "aoTarget": options.ao_target.name(),
    });
    if let Some(bevel) = &options.bevel {
        params["bevel"] = json!(bevel.size);
        params["bevelMode"] = json!(bevel.mode.name());
    }
    if let Some(bake) = &options.bake {
        params["bake"] = bake.json();
    }
    if let Some(view) = &options.game_view {
        params["gameView"] = view.json();
    }
    if let Some(on) = options.face_uv.on {
        params["faceUv"] = json!(on);
    }
    if let Some(seed) = options.face_uv.seed {
        params["faceUvSeed"] = json!(seed);
    }
    if let Some(steps) = options.face_uv.steps {
        params["faceUvSteps"] = json!(steps);
    }
    params
}

/// The export override of the document's face UVs: `face_uv`,
/// `faceUvSeed`, and `faceUvSteps`, each left out to keep the document's.
fn face_uv_option(params: &Value) -> Result<crate::export::FaceUvExport, String> {
    use crate::export::face_uv::MAX_STEPS;
    let whole = |key: &str, min: u64, max: u64| -> Result<Option<u32>, String> {
        match params.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value
                .as_u64()
                .filter(|value| (min..=max).contains(value))
                .map(|value| Some(value as u32))
                .ok_or_else(|| format!("{key} must be a whole number from {min} to {max}")),
        }
    };
    Ok(crate::export::FaceUvExport {
        on: opt_bool(params, "faceUv")?,
        seed: whole("faceUvSeed", 0, u32::MAX as u64)?,
        steps: whole("faceUvSteps", 1, MAX_STEPS as u64)?,
    })
}

pub(crate) fn mesh_options(params: &Value) -> Result<crate::export::MeshExport, String> {
    Ok(crate::export::MeshExport {
        merge: opt_bool(params, "merge")?.unwrap_or(false),
        vertex_colors: opt_bool(params, "vertexColors")?.unwrap_or(false),
        export_hidden: opt_bool(params, "exportHidden")?.unwrap_or(false),
        split_objects: opt_bool(params, "splitObjects")?.unwrap_or(false),
        color_atlas: opt_bool(params, "colorAtlas")?.unwrap_or(false),
        ao_strength: match params.get("aoStrength") {
            None | Some(Value::Null) => 0.0,
            Some(value) => value
                .as_f64()
                .filter(|value| (0.0..=1.0).contains(value))
                .ok_or("aoStrength must be a number from 0 to 1")?
                as f32,
        },
        ao_radius: match params.get("aoRadius") {
            None | Some(Value::Null) => crate::bridge::DEFAULT_AO_RADIUS,
            Some(value) => value
                .as_u64()
                .filter(|value| *value <= crate::export::occlusion::MAX_RADIUS as u64)
                .ok_or("aoRadius must be a whole number from 0 to 8")?
                as u32,
        },
        ao_target: match params.get("aoTarget") {
            None | Some(Value::Null) => crate::export::AoTarget::Auto,
            Some(value) => value
                .as_str()
                .and_then(crate::export::AoTarget::parse)
                .ok_or_else(|| format!("aoTarget must be {}", crate::export::AoTarget::NAMES))?,
        },
        bake: crate::export::bake::Bake::parse(params.get("bake"))?,
        game_view: crate::export::view::View::parse(params.get("gameView"))?,
        bevel: bevel_option(params)?,
        face_uv: face_uv_option(params)?,
    })
}

/// `bevel` and `bevelMode` of the export options: none at 0 or left out.
pub(crate) fn bevel_option(params: &Value) -> Result<Option<crate::bevel::Bevel>, String> {
    let size = opt_f64(params, "bevel")?.unwrap_or(0.0);
    if !(0.0..=f64::from(crate::bevel::MAX_BEVEL)).contains(&size) {
        return Err(format!(
            "bevel must be 0..={} cells",
            crate::bevel::MAX_BEVEL
        ));
    }
    let mode = match opt_str(params, "bevelMode")? {
        None => crate::bevel::BevelMode::Cubes,
        Some(name) => crate::bevel::BevelMode::parse(&name)
            .ok_or_else(|| format!("bevelMode must be {}", crate::bevel::BevelMode::NAMES))?,
    };
    Ok((size > 0.0).then_some(crate::bevel::Bevel {
        size: size as f32,
        mode,
    }))
}

/// Object names listed by the `document.open` summary before it gives a count.
const SUMMARY_OBJECT_NAMES: usize = 20;

/// The short `document.open` reply: counts and bounds, and the first object
/// names, without per-object rows or palette entries.
fn open_summary(session: &Session) -> Value {
    let voxels: usize = session
        .objects
        .iter()
        .map(|object| object.cells.len())
        .sum();
    let names: Vec<&str> = session
        .objects
        .iter()
        .take(SUMMARY_OBJECT_NAMES)
        .map(|object| object.name.as_str())
        .collect();
    let palette = palette_rows(session, false);
    let motion = motion_rows(session);
    let mut reply = json!({
        "path": session.path.as_ref().map(|p| p.display().to_string()),
        "activeObject": session.selected,
        "objectCount": session.objects.len(),
        "voxels": voxels,
        "bounds": bounds_json(session.world_bounds().into_iter().flat_map(|(min, max)| [min, max])),
        "canUndo": session.can_undo(),
        "canRedo": session.can_redo(),
        "bones": session.skeleton.bones.len(),
        "paletteSlots": palette.as_object().map_or(0, |rows| rows.len()),
        "motionSlots": motion.as_object().map_or(0, |rows| rows.len()),
        "objectNames": names,
        "warnings": session.load_warnings,
        "moreObjects": session.objects.len().saturating_sub(SUMMARY_OBJECT_NAMES),
    });
    state_scene_shift(session, &mut reply);
    reply
}

fn inspect(session: &Session, params: &Value) -> Result<Value, String> {
    let full_palette = opt_bool(params, "fullPalette")?.unwrap_or(false);
    let objects: Vec<Value> = session
        .objects
        .iter()
        .enumerate()
        .map(|(index, object)| {
            json!({
                "index": index,
                "name": object.name,
                "hidden": object.hidden,
                "active": index == session.selected,
                "model": index,
                "voxels": object.cells.len(),
                "bounds": bounds_json(object.cells.keys().copied()),
                "position": [object.translation.0, object.translation.1, object.translation.2],
                "translation": [object.translation.0, object.translation.1, object.translation.2],
                "bone": object.bone,
                "skin": object.skin.as_ref().map(skin_json),
                "bricks": if object.skin.is_some() { session.skin_boxes(index).len() } else { 0 },
            })
        })
        .collect();
    let voxels: usize = session
        .objects
        .iter()
        .map(|object| object.cells.len())
        .sum();
    let mut reply = json!({
        "path": session.path.as_ref().map(|p| p.display().to_string()),
        "activeObject": session.selected,
        "objectCount": session.objects.len(),
        "voxels": voxels,
        "bounds": bounds_json(session.world_bounds().into_iter().flat_map(|(min, max)| [min, max])),
        "activeBounds": bounds_json(session.active().cells.keys().copied()),
        "unsynced": false,
        "canUndo": session.can_undo(),
        "canRedo": session.can_redo(),
        "objects": objects,
        "bones": bone_rows(session),
        "palette": palette_rows(session, full_palette),
        "motion": motion_rows(session),
        "faceUv": face_uv_json(session.face_uv),
        "markers": session.markers_json(),
    });
    state_scene_shift(session, &mut reply);
    Ok(reply)
}

/// The document's face UVs as `set_face_uv` takes them, or null when off.
pub(crate) fn face_uv_json(face_uv: Option<crate::export::face_uv::FaceUv>) -> Value {
    match face_uv {
        Some(face_uv) => json!({"seed": face_uv.seed, "steps": face_uv.steps}),
        None => Value::Null,
    }
}

/// Palette colours keyed by index: the slots some cell uses, or every slot.
fn palette_rows(session: &Session, full: bool) -> Value {
    let mut used = [full; 256];
    for object in &session.objects {
        for slot in object.cells.values() {
            used[*slot as usize] = true;
        }
    }
    used[0] = full;
    let rows: serde_json::Map<String, Value> = (0..256)
        .filter(|&index| used[index])
        .map(|index| (index.to_string(), json!(hex_color(session.palette[index]))))
        .collect();
    Value::Object(rows)
}

/// Slots whose motion is not the default (`none` at amount 1), keyed by index.
fn motion_rows(session: &Session) -> Value {
    let rows: serde_json::Map<String, Value> = session
        .materials
        .iter()
        .enumerate()
        .filter(|(_, material)| {
            material.motion != crate::state::Motion::None || material.motion_amount != 1.0
        })
        .map(|(index, material)| {
            (
                index.to_string(),
                json!({"kind": material.motion.as_str(), "amount": short_f32(material.motion_amount)}),
            )
        })
        .collect();
    Value::Object(rows)
}

fn bounds_json(cells: impl IntoIterator<Item = crate::state::Cell>) -> Value {
    let mut iter = cells.into_iter();
    let Some(first) = iter.next() else {
        return Value::Null;
    };
    let mut min = first;
    let mut max = first;
    for cell in iter {
        min.0 = min.0.min(cell.0);
        min.1 = min.1.min(cell.1);
        min.2 = min.2.min(cell.2);
        max.0 = max.0.max(cell.0);
        max.1 = max.1.max(cell.1);
        max.2 = max.2.max(cell.2);
    }
    json!({"min": [min.0, min.1, min.2], "max": [max.0, max.1, max.2]})
}

/// The f64 that prints like the f32, so 0.3 is not 0.30000001192092896.
fn short_f32(value: f32) -> f64 {
    value.to_string().parse().unwrap_or(value as f64)
}

fn hex_color(rgba: [u8; 4]) -> String {
    format!(
        "#{:02x}{:02x}{:02x}{:02x}",
        rgba[0], rgba[1], rgba[2], rgba[3]
    )
}

fn xyz(params: &Value) -> Result<(i32, i32, i32), String> {
    Ok((
        req_i32(params, "x")?,
        req_i32(params, "y")?,
        req_i32(params, "z")?,
    ))
}

fn render_views(params: &Value) -> Result<Vec<(f32, f32, String)>, String> {
    match params.get("views") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => {
            if items.is_empty() {
                return Err("views is empty".into());
            }
            let mut views = Vec::new();
            for item in items {
                if let Some(key) = item.as_object().and_then(|map| {
                    map.keys()
                        .find(|key| !matches!(key.as_str(), "path" | "view" | "yaw" | "pitch"))
                }) {
                    return Err(format!(
                        "a views item has no field `{key}`; it takes path, view, yaw, pitch"
                    ));
                }
                let path = req_str(item, "path")?;
                if path.is_empty() {
                    return Err("view path is empty".into());
                }
                let (yaw, pitch) = match opt_str(item, "view")? {
                    Some(name) => named_view(&name)?,
                    None => (
                        item.get("yaw")
                            .and_then(Value::as_f64)
                            .ok_or("view yaw is required")? as f32,
                        item.get("pitch")
                            .and_then(Value::as_f64)
                            .ok_or("view pitch is required")? as f32,
                    ),
                };
                if !(-90.0..=90.0).contains(&pitch) {
                    return Err("pitch is out of range".into());
                }
                views.push((yaw, pitch, path));
            }
            Ok(views)
        }
        Some(_) => Err("views must be a list".into()),
    }
}

/// Yaw and pitch in degrees of a named view of a model that faces -Y with
/// +Z up. right and left are the model's own sides.
pub fn named_view(name: &str) -> Result<(f32, f32), String> {
    match name {
        "front" => Ok((-90.0, 0.0)),
        "back" => Ok((90.0, 0.0)),
        "right" => Ok((180.0, 0.0)),
        "left" => Ok((0.0, 0.0)),
        "top" => Ok((-90.0, 90.0)),
        "bottom" => Ok((-90.0, -90.0)),
        other => Err(format!(
            "view must be front, back, left, right, top, or bottom ({other})"
        )),
    }
}

/// Top-level `view`, or `yaw` and `pitch` in degrees. Omitted angles are None.
fn view_angles(params: &Value) -> Result<(Option<f64>, Option<f64>), String> {
    let mut yaw = opt_f64(params, "yaw")?;
    let mut pitch = opt_f64(params, "pitch")?;
    if let Some(name) = opt_str(params, "view")? {
        if yaw.is_some() || pitch.is_some() {
            return Err("pass view or yaw and pitch, not both".into());
        }
        let (named_yaw, named_pitch) = named_view(&name)?;
        yaw = Some(named_yaw as f64);
        pitch = Some(named_pitch as f64);
    }
    if let Some(pitch) = pitch {
        if !(-90.0..=90.0).contains(&pitch) {
            return Err("pitch is out of range".into());
        }
    }
    Ok((yaw, pitch))
}

/// `#rrggbb`, `#rrggbbaa`, `[r, g, b]`, or `[r, g, b, a]`. Defaults to
/// transparent.
pub(crate) fn background(params: &Value) -> Result<[u8; 4], String> {
    match params.get("background") {
        None | Some(Value::Null) => Ok([0, 0, 0, 0]),
        Some(value) => rgba_value(value, "background").map(|(rgba, _)| rgba),
    }
}

/// A colour as the tools take one: `#rrggbb` or `#rrggbbaa` (the `#` may be
/// left out), or `[r, g, b]` or `[r, g, b, a]` in whole 0..255. Alpha is 255
/// when not given; the flag says whether it was.
/// `render`'s `background`: `#rrggbb`, `[r, g, b]`, or `{top, bottom}` with
/// one of those each. `None` when left out or null.
pub(crate) fn render_background(
    params: &Value,
) -> Result<Option<crate::trace::Background>, String> {
    let bad = || {
        "background must be #rrggbb, [r, g, b] in 0..255, or {top, bottom} with one of those each"
            .to_string()
    };
    let color = |value: &Value, what: &str| -> Result<[u8; 3], String> {
        let ([r, g, b, _], alpha) = rgba_value(value, what).map_err(|_| bad())?;
        if alpha {
            return Err(format!("{what} has no alpha: give #rrggbb or [r, g, b]"));
        }
        Ok([r, g, b])
    };
    match params.get("background") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(map)) => {
            if let Some(key) = map.keys().find(|key| *key != "top" && *key != "bottom") {
                return Err(format!("background takes top and bottom, not {key}"));
            }
            let (Some(top), Some(bottom)) = (map.get("top"), map.get("bottom")) else {
                return Err("a background gradient needs both top and bottom".into());
            };
            Ok(Some(crate::trace::Background {
                top: color(top, "background.top")?,
                bottom: color(bottom, "background.bottom")?,
            }))
        }
        Some(value) => Ok(Some(crate::trace::Background::flat(color(
            value,
            "background",
        )?))),
    }
}

pub(crate) fn rgba_value(value: &Value, what: &str) -> Result<([u8; 4], bool), String> {
    let bad = || format!("{what} must be #rrggbb, #rrggbbaa, or [r, g, b, a?] in 0..255");
    match value {
        Value::String(text) => {
            let hex = text.trim();
            let hex = hex.strip_prefix('#').unwrap_or(hex);
            if !(hex.len() == 6 || hex.len() == 8) || !hex.is_ascii() {
                return Err(bad());
            }
            let mut rgba = [0, 0, 0, 255];
            for (i, channel) in rgba.iter_mut().enumerate().take(hex.len() / 2) {
                *channel = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).map_err(|_| bad())?;
            }
            Ok((rgba, hex.len() == 8))
        }
        Value::Array(items) if items.len() == 3 || items.len() == 4 => {
            let mut rgba = [0, 0, 0, 255];
            for (channel, item) in rgba.iter_mut().zip(items) {
                *channel = item
                    .as_u64()
                    .filter(|value| *value <= 255)
                    .ok_or_else(bad)? as u8;
            }
            Ok((rgba, items.len() == 4))
        }
        _ => Err(bad()),
    }
}

/// A pose map: each bone is a quaternion `[x, y, z, w]`, or an object with
/// optional `rotation` and `scale` `[x, y, z]`.
fn render_pose(params: &Value) -> Result<Option<crate::rig::Pose>, String> {
    match params.get("pose") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(map)) => {
            let mut pose = crate::rig::Pose::new();
            for (name, value) in map {
                let extra = match value {
                    Value::Object(_) => crate::rig::BonePose {
                        rotation: opt_vec4(value, "rotation")?
                            .unwrap_or(crate::rig::IDENTITY_ROTATION),
                        scale: opt_vec3(value, "scale")?.unwrap_or([1.0, 1.0, 1.0]),
                    },
                    _ => {
                        let rotation = as_vec(value, 4).ok_or_else(|| {
                            format!("pose `{name}` must be [x, y, z, w] or {{rotation, scale}}")
                        })?;
                        crate::rig::BonePose::rotation([
                            rotation[0],
                            rotation[1],
                            rotation[2],
                            rotation[3],
                        ])
                    }
                };
                pose.insert(name.clone(), extra);
            }
            Ok(Some(pose))
        }
        Some(_) => Err("pose must be an object of bone poses".into()),
    }
}

/// A shape of MCP `fill_box`, `fill_ellipsoid`, `fill_rounded_box`,
/// `fill_tube`, and `carve`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Sculpt {
    Box,
    Ellipsoid,
    RoundedBox,
    Tube,
    /// MCP `generate`: the editor's Generator tool.
    Generate,
    /// MCP `fill_polygon`: an outline extruded along an axis.
    Polygon,
}

fn sculpt_fill(session: &mut Session, params: &Value, sculpt: Sculpt) -> Result<Value, String> {
    let (writes, mirrored) = fill_writes_mirrored(&session.active().cells, params, sculpt)?;
    let changed = session.write_cells(&writes)?;
    let mut reply = json!({"changed": changed, "voxels": session.voxel_count()});
    if let Some(mirrored) = mirrored {
        reply["mirrored"] = json!(mirrored);
    }
    Ok(reply)
}

/// [`fill_writes`] with `mirror`: the shape again across the plane, kept by
/// `mode` against the cells there. Not with mode intersect. Also the count
/// only the mirror wrote. Rhai scripts call this.
pub(crate) fn fill_writes_mirrored(
    cells: &HashMap<Cell, u8>,
    params: &Value,
    sculpt: Sculpt,
) -> Result<(Vec<(i32, i32, i32, i32)>, Option<usize>), String> {
    let mirror = edit::mirror_arg(cells, params)?;
    if mirror.is_some() && fill_mode(params)? == FillMode::Intersect {
        return Err(
            "mirror does not take mode intersect: intersect with each shape in turn".into(),
        );
    }
    let (writes, _, mirrored) = crate::tools::mirrored(cells, mirror, |cells| {
        Ok((fill_writes(cells, params, sculpt)?, ()))
    })?;
    Ok((writes, mirror.map(|_| mirrored)))
}

/// The writes of a fill tool against `cells`, from its arguments: the
/// shape's cells with `palette` (or a tube's `palettes` and `pattern`), kept
/// as `mode` says. Rhai scripts call this with their options map.
pub(crate) fn fill_writes(
    cells: &HashMap<Cell, u8>,
    params: &Value,
    sculpt: Sculpt,
) -> Result<Vec<(i32, i32, i32, i32)>, String> {
    let mode = fill_mode(params)?;
    if mode == FillMode::Intersect {
        let inside: HashSet<Cell> = sculpt_cells(params, sculpt)?.into_iter().collect();
        return Ok(intersect_writes(cells, &inside));
    }
    let mut writes: Vec<(i32, i32, i32, i32)> = if sculpt == Sculpt::Tube {
        tube_writes(params)?
    } else if sculpt == Sculpt::Generate {
        generate_cells(params)?
            .into_iter()
            .map(|((x, y, z), slot)| (x, y, z, i32::from(slot)))
            .collect()
    } else {
        let palette = req_i32(params, "palette")?;
        sculpt_cells(params, sculpt)?
            .into_iter()
            .map(|(x, y, z)| (x, y, z, palette))
            .collect()
    };
    if let Some((_, _, _, bad)) = writes.iter().find(|w| !(0..=255).contains(&w.3)) {
        return Err(format!("palette must be 0..255, not {bad}"));
    }
    if mode != FillMode::Replace {
        writes.retain(|&(x, y, z, _)| cells.contains_key(&(x, y, z)) == (mode == FillMode::Paint));
    }
    Ok(writes)
}

/// The cells of a shape from its arguments, solid or not.
fn sculpt_cells(params: &Value, sculpt: Sculpt) -> Result<Vec<Cell>, String> {
    match sculpt {
        Sculpt::Box => {
            let (x0, y0, z0, x1, y1, z1) = box_corners(params)?;
            let count =
                (i64::from(x1 - x0) + 1) * (i64::from(y1 - y0) + 1) * (i64::from(z1 - z0) + 1);
            if count > 2_000_000 {
                return Err("box is larger than 2000000 cells".into());
            }
            Ok((z0..=z1)
                .flat_map(|z| (y0..=y1).flat_map(move |y| (x0..=x1).map(move |x| (x, y, z))))
                .collect())
        }
        Sculpt::Ellipsoid => shape_cells(params, false),
        Sculpt::RoundedBox => shape_cells(params, true),
        Sculpt::Tube => Ok(tube_cells(params)?
            .into_iter()
            .map(|cell| cell.cell)
            .collect()),
        Sculpt::Generate => Ok(generate_cells(params)?
            .into_iter()
            .map(|(cell, _)| cell)
            .collect()),
        Sculpt::Polygon => crate::tools::polygon_cells(&polygon_spec(params)?),
    }
}

/// [`crate::tools::PolygonSpec`] from `fill_polygon`'s arguments.
pub(crate) fn polygon_spec(params: &Value) -> Result<crate::tools::PolygonSpec, String> {
    let plane = params.get("plane").and_then(Value::as_str).unwrap_or("xz");
    let plane = crate::tools::PolygonPlane::from_key(plane)
        .ok_or_else(|| format!("plane must be xy, xz, or yz, not `{plane}`"))?;
    let items = params
        .get("points")
        .and_then(Value::as_array)
        .ok_or("points is required: a list of [u, v] points in the plane")?;
    let mut points = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let pair = item
            .as_array()
            .filter(|pair| pair.len() == 2)
            .and_then(|pair| Some([pair[0].as_f64()?, pair[1].as_f64()?]))
            .ok_or_else(|| format!("points[{index}] must be [u, v], two numbers in the plane"))?;
        points.push(pair);
    }
    let from = req_i32(params, "from")?;
    let to = req_i32(params, "to")?;
    Ok(crate::tools::PolygonSpec {
        plane,
        points,
        from,
        to,
    })
}

/// The cells and slots MCP `generate` fills, from its arguments (filled in
/// with the schema defaults): the editor's Generator tool over the box.
/// The panel's drag calls this with its options too.
pub(crate) fn generate_cells(params: &Value) -> Result<Vec<(Cell, u8)>, String> {
    let (x0, y0, z0, x1, y1, z1) = box_corners(params)?;
    let count = (i64::from(x1 - x0) + 1) * (i64::from(y1 - y0) + 1) * (i64::from(z1 - z0) + 1);
    if count > crate::tools::MAX_GENERATOR_CELLS {
        return Err(format!(
            "box is larger than {} cells",
            crate::tools::MAX_GENERATOR_CELLS
        ));
    }
    let gen = generator(params)?;
    Ok(crate::tools::generate((x0, y0, z0), (x1, y1, z1), &gen))
}

/// [`crate::tools::Gen`] from `generate`'s arguments.
fn generator(params: &Value) -> Result<crate::tools::Gen, String> {
    use crate::state::{Axis, GeneratorKind};
    let kind = params.get("kind").and_then(Value::as_str).unwrap_or("");
    let kind = GeneratorKind::from_key(kind).ok_or_else(|| {
        let kinds: Vec<&str> = GeneratorKind::ALL.iter().map(|kind| kind.key()).collect();
        format!("kind must be one of {}, not `{kind}`", kinds.join(", "))
    })?;
    // A key left out takes its schema default, as remote::apply fills it.
    let number = |key: &str| -> Result<f32, String> {
        Ok(
            opt_f64(params, key)?.unwrap_or_else(|| crate::ops::default_f32("generate", key).into())
                as f32,
        )
    };
    let int = |key: &str| -> Result<i64, String> {
        match params.get(key) {
            None | Some(Value::Null) => Ok(crate::ops::default("generate", key)
                .as_i64()
                .expect("a whole default")),
            Some(found) => found
                .as_i64()
                .ok_or_else(|| format!("{key} must be a whole number")),
        }
    };
    let palette = int("palette")?;
    if !(0..=255).contains(&palette) {
        return Err(format!("palette must be 0..255, not {palette}"));
    }
    let axis = match params.get("axis").and_then(Value::as_str).unwrap_or("y") {
        "x" => Axis::X,
        "y" => Axis::Y,
        "z" => Axis::Z,
        other => return Err(format!("axis must be x, y, or z, not `{other}`")),
    };
    let apex_at_max = match params.get("apex").and_then(Value::as_str).unwrap_or("max") {
        "max" => true,
        "min" => false,
        other => return Err(format!("apex must be min or max, not `{other}`")),
    };
    let seed = int("seed")? as u32;
    let slope = match params.get("slope") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let text = value.as_str().unwrap_or("");
            let (up, name) = match text.strip_prefix('-') {
                Some(rest) => (false, rest),
                None => (true, text.strip_prefix('+').unwrap_or(text)),
            };
            let side = match name {
                "x" => 0,
                "y" => 1,
                "z" => 2,
                _ => {
                    return Err(format!(
                        "slope must be +x, -x, +y, -y, +z, or -z, not `{text}`"
                    ))
                }
            };
            Some((side, up))
        }
    };
    let axis_index = match axis {
        Axis::X => 0,
        Axis::Y => 1,
        Axis::Z => 2,
    };
    if kind == GeneratorKind::Wedge && slope.is_some_and(|(side, _)| side == axis_index) {
        return Err("wedge: slope must run across axis, not along it".into());
    }
    let (open_min, open_max) = match params.get("open").and_then(Value::as_str).unwrap_or("none") {
        "none" => (false, false),
        "min" => (true, false),
        "max" => (false, true),
        "both" => (true, true),
        other => {
            return Err(format!(
                "open must be none, min, max, or both, not `{other}`"
            ))
        }
    };
    let wall = number("wall")?;
    if !wall.is_finite() || wall < 0.0 {
        return Err(format!("wall must be at least 0, not {wall}"));
    }
    Ok(crate::tools::Gen {
        slope,
        prism_sides: int("sides")? as i32,
        wall,
        open_min,
        open_max,
        kind,
        axis,
        apex_at_max,
        palette: palette as u8,
        torus_tube: number("torusTube")?,
        round_radius: number("radius")?,
        helix_turns: number("turns")?,
        helix_radius: number("helixRadius")?,
        helix_tube: number("helixTube")?,
        helix_cw: params
            .get("clockwise")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        noise_scale: number("scale")?,
        noise_threshold: number("threshold")?,
        noise_octaves: int("octaves")? as i32,
        noise_seed: seed,
        perlin_lo: int("paletteLow")? as i32,
        perlin_hi: int("paletteHigh")? as i32,
        tree_depth: int("depth")? as i32,
        tree_wildness: number("wildness")?,
        tree_trunk: number("treeTrunk")?,
        tree_leaf: int("leaf")? as i32,
        tree_seed: seed,
        conifer_tiers: int("tiers")? as i32,
        conifer_ragged: number("raggedness")?,
        conifer_clump: number("clump")?,
        conifer_trunk: number("coniferTrunk")?,
        conifer_crown: number("crown")?,
        conifer_needle: int("needle")? as i32,
        conifer_seed: seed,
    })
}

/// Cells whose centre lies inside the ellipsoid or rounded box of the
/// inclusive box in `params`.
fn shape_cells(params: &Value, rounded: bool) -> Result<Vec<Cell>, String> {
    let (x0, y0, z0, x1, y1, z1) = box_corners(params)?;
    let nx = i64::from(x1 - x0) + 1;
    let ny = i64::from(y1 - y0) + 1;
    let nz = i64::from(z1 - z0) + 1;
    let count = nx * ny * nz;
    if count > 2_000_000 {
        return Err("box is larger than 2000000 cells".into());
    }
    let radius = if rounded {
        let radius = opt_f64(params, "radius")?.ok_or("radius is required")?;
        if !radius.is_finite() || radius < 0.0 {
            return Err("radius must be finite and at least 0".into());
        }
        crate::tools::rounded_radius(radius, [nx as f64, ny as f64, nz as f64])
    } else {
        0.0
    };
    let cx = (f64::from(x0) + f64::from(x1) + 1.0) / 2.0;
    let cy = (f64::from(y0) + f64::from(y1) + 1.0) / 2.0;
    let cz = (f64::from(z0) + f64::from(z1) + 1.0) / 2.0;
    let rx = nx as f64 / 2.0;
    let ry = ny as f64 / 2.0;
    let rz = nz as f64 / 2.0;
    let mut cells = Vec::new();
    for z in z0..=z1 {
        for y in y0..=y1 {
            for x in x0..=x1 {
                let keep = if rounded {
                    rounded_inside(x, y, z, x0, y0, z0, x1, y1, z1, radius)
                } else {
                    let nx = (f64::from(x) + 0.5 - cx) / rx;
                    let ny = (f64::from(y) + 0.5 - cy) / ry;
                    let nz = (f64::from(z) + 0.5 - cz) / rz;
                    nx * nx + ny * ny + nz * nz <= 1.0 + 1.0e-9
                };
                if keep {
                    cells.push((x, y, z));
                }
            }
        }
    }
    Ok(cells)
}

/// `mode` of a fill: `replace` writes every cell of the shape, `empty` only
/// the empty ones, `paint` only the solid ones, and `intersect` erases the
/// solid cells outside the shape, keeping those inside as they are.
#[derive(Clone, Copy, PartialEq)]
enum FillMode {
    Replace,
    Empty,
    Paint,
    Intersect,
}

fn fill_mode(params: &Value) -> Result<FillMode, String> {
    match opt_str(params, "mode")?.as_deref() {
        None | Some("replace") => Ok(FillMode::Replace),
        Some("empty") => Ok(FillMode::Empty),
        Some("paint") => Ok(FillMode::Paint),
        Some("intersect") => Ok(FillMode::Intersect),
        Some(other) => Err(format!(
            "mode must be replace, empty, paint, or intersect, not `{other}`"
        )),
    }
}

/// `mode` of a tool that takes replace, empty, or paint but not intersect.
fn add_mode(params: &Value) -> Result<FillMode, String> {
    match fill_mode(params)? {
        FillMode::Intersect => Err("mode intersect is taken by fill_box, fill_ellipsoid, fill_rounded_box, fill_tube, and carve_from_views; this tool takes replace, empty, or paint".into()),
        mode => Ok(mode),
    }
}

/// `mode: "intersect"`: erase every solid cell of `cells` outside `inside`.
/// The cells inside keep their slots; nothing is added.
fn intersect_writes(
    cells: &HashMap<Cell, u8>,
    inside: &HashSet<Cell>,
) -> Vec<(i32, i32, i32, i32)> {
    let mut writes: Vec<_> = cells
        .keys()
        .filter(|cell| !inside.contains(cell))
        .map(|&(x, y, z)| (x, y, z, 0))
        .collect();
    writes.sort_unstable();
    writes
}

/// The tube in `params`: `points` of `[x, y, z]`, `[x, y, z, radius]`, or
/// `{x, y, z, radius?}`, the default `radius`, `curve`, and `caps`.
fn tube_cells(params: &Value) -> Result<Vec<crate::tools::TubeCell>, String> {
    let list = params
        .get("points")
        .and_then(Value::as_array)
        .ok_or("points must be a list of [x, y, z] or [x, y, z, radius]")?;
    let default = opt_f64(params, "radius")?;
    let mut points = Vec::with_capacity(list.len());
    for (index, point) in list.iter().enumerate() {
        let number = |value: Option<&Value>, what: &str| -> Result<Option<f64>, String> {
            match value {
                None | Some(Value::Null) => Ok(None),
                Some(found) => found
                    .as_f64()
                    .map(Some)
                    .ok_or_else(|| format!("point {index} {what} must be a number")),
            }
        };
        let (at, radius) = if let Some(arr) = point.as_array() {
            if arr.len() != 3 && arr.len() != 4 {
                return Err(format!(
                    "point {index} must be [x, y, z] or [x, y, z, radius]"
                ));
            }
            let mut at = [0.0; 3];
            for (axis, name) in ["x", "y", "z"].iter().enumerate() {
                at[axis] = number(arr.get(axis), name)?.unwrap_or(0.0);
            }
            (at, number(arr.get(3), "radius")?)
        } else if point.is_object() {
            let mut at = [0.0; 3];
            for (axis, name) in ["x", "y", "z"].iter().enumerate() {
                at[axis] = number(point.get(*name), name)?
                    .ok_or_else(|| format!("point {index} is missing {name}"))?;
            }
            (at, number(point.get("radius"), "radius")?)
        } else {
            return Err(format!(
                "point {index} must be [x, y, z], [x, y, z, radius], or {{x, y, z, radius}}"
            ));
        };
        let radius = radius
            .or(default)
            .ok_or_else(|| format!("point {index} has no radius; give it one or pass radius"))?;
        points.push(crate::tools::TubePoint { at, radius });
    }
    let curve = match opt_str(params, "curve")?.as_deref() {
        None | Some("polyline") => false,
        Some("smooth") => true,
        Some(other) => return Err(format!("curve must be polyline or smooth, not `{other}`")),
    };
    crate::tools::tube_capped(&points, curve, tube_shape(params)?, tube_caps(params)?)
}

/// `caps` of `fill_tube` and a carved tube: round (the default) or flat.
fn tube_caps(params: &Value) -> Result<crate::tools::Caps, String> {
    match opt_str(params, "caps")?.as_deref() {
        None | Some("round") => Ok(crate::tools::Caps::Round),
        Some("flat") => Ok(crate::tools::Caps::Flat),
        Some(other) => Err(format!("caps must be round or flat, not `{other}`")),
    }
}

/// `aspect`, `roll` (degrees), and `profile` of `fill_tube` and a carved tube.
fn tube_shape(params: &Value) -> Result<crate::tools::TubeShape, String> {
    let aspect = opt_f64(params, "aspect")?.unwrap_or(1.0);
    if !(0.05..=1.0).contains(&aspect) {
        return Err(format!("aspect must be 0.05..=1, not {aspect}"));
    }
    let blade = match opt_str(params, "profile")?.as_deref() {
        None | Some("round") => false,
        Some("blade") => true,
        Some(other) => return Err(format!("profile must be round or blade, not `{other}`")),
    };
    Ok(crate::tools::TubeShape {
        aspect,
        roll: opt_f64(params, "roll")?.unwrap_or(0.0).to_radians(),
        blade,
    })
}

/// A tube's cells with `palette`, or `palettes` laid out by `pattern`.
pub(crate) fn tube_writes(params: &Value) -> Result<Vec<(i32, i32, i32, i32)>, String> {
    let palettes = match (params.get("palette"), params.get("palettes")) {
        (Some(_), Some(_)) => return Err("pass palette or palettes, not both".into()),
        (Some(_), None) => vec![req_i32(params, "palette")?],
        (None, Some(list)) => {
            let list = list
                .as_array()
                .ok_or("palettes must be a list of indices")?;
            if list.is_empty() || list.len() > 64 {
                return Err("palettes must hold 1..=64 indices".into());
            }
            list.iter()
                .map(|v| as_i32(v).ok_or_else(|| "palettes must be integers".to_string()))
                .collect::<Result<_, _>>()?
        }
        (None, None) => return Err("palette or palettes is required".into()),
    };
    let pattern = opt_str(params, "pattern")?.unwrap_or_else(|| "rings".into());
    let period = opt_f64(params, "period")?.unwrap_or(2.0);
    if period <= 0.0 {
        return Err("period must be more than 0".into());
    }
    let sectors = match params.get("sectors") {
        None => palettes.len() as i64,
        Some(found) => i64::from(as_i32(found).ok_or("sectors must be an integer")?),
    };
    if !(1..=256).contains(&sectors) {
        return Err("sectors must be 1..=256".into());
    }
    let seed = match params.get("seed") {
        None => 0,
        Some(found) => found
            .as_u64()
            .ok_or("seed must be a whole number of at least 0")?,
    };
    if !matches!(pattern.as_str(), "rings" | "stripes" | "random") {
        return Err(format!(
            "pattern must be rings, stripes, or random, not `{pattern}`"
        ));
    }
    let pattern = match pattern.as_str() {
        "rings" => crate::tools::TubePattern::Rings { period },
        "stripes" => crate::tools::TubePattern::Stripes {
            sectors: sectors as u32,
        },
        _ => crate::tools::TubePattern::Random { seed },
    };
    Ok(tube_cells(params)?
        .into_iter()
        .map(|cell| {
            let (x, y, z) = cell.cell;
            (x, y, z, palettes[pattern.pick(&cell, palettes.len())])
        })
        .collect())
}

fn carve(session: &mut Session, params: &Value) -> Result<Value, String> {
    let writes = carve_writes(&session.active().cells, params)?;
    let removed = session.write_cells(&writes)?;
    Ok(json!({"removed": removed, "voxels": session.voxel_count()}))
}

/// The shape named by `shape` in MCP `carve` arguments.
pub(crate) fn carve_shape(params: &Value) -> Result<Sculpt, String> {
    let shape = opt_str(params, "shape")?
        .ok_or("shape is required: box, ellipsoid, rounded_box, or tube")?;
    match shape.as_str() {
        "box" => Ok(Sculpt::Box),
        "ellipsoid" => Ok(Sculpt::Ellipsoid),
        "rounded_box" => Ok(Sculpt::RoundedBox),
        "tube" => Ok(Sculpt::Tube),
        "sweep" => Err(
            "carve has no sweep shape; to erase a cross-section along a path, call sweep with palette 0"
                .into(),
        ),
        other => Err(format!(
            "shape must be box, ellipsoid, rounded_box, or tube, not `{other}`"
        )),
    }
}

/// The erasing writes of MCP `carve` against `cells`: the solid cells of
/// the shape. Rhai scripts call this with their options map.
pub(crate) fn carve_writes(
    cells: &HashMap<Cell, u8>,
    params: &Value,
) -> Result<Vec<(i32, i32, i32, i32)>, String> {
    Ok(sculpt_cells(params, carve_shape(params)?)?
        .into_iter()
        .filter(|cell| cells.contains_key(cell))
        .map(|(x, y, z)| (x, y, z, 0))
        .collect())
}

/// One palette index, or a list of them, under `key`.
fn slot_list(params: &Value, key: &str) -> Result<Vec<u8>, String> {
    let bad = || format!("{key} must be a palette index 1..=255 or a list of them");
    let values: Vec<Value> = match params.get(key) {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(list)) => list.clone(),
        Some(one) => vec![one.clone()],
    };
    if values.len() > 64 {
        return Err(format!("{key} takes at most 64 indices"));
    }
    values
        .iter()
        .map(|v| {
            as_i32(v)
                .filter(|slot| (1..=255).contains(slot))
                .map(|slot| slot as u8)
                .ok_or_else(bad)
        })
        .collect()
}

/// MCP `exclude`: one inclusive box `[x0, y0, z0, x1, y1, z1]` or a list of
/// them, at most [`crate::tools::MAX_EXCLUDE`]. Missing is none.
pub(crate) fn exclude_boxes(params: &Value) -> Result<crate::tools::Exclude, String> {
    let bad = "exclude must be a box [x0, y0, z0, x1, y1, z1] or a list of them";
    let boxes: Vec<&Value> = match params.get("exclude") {
        None | Some(Value::Null) => return Ok(crate::tools::Exclude::default()),
        Some(Value::Array(list)) if list.iter().all(Value::is_array) => list.iter().collect(),
        Some(one @ Value::Array(_)) => vec![one],
        Some(_) => return Err(bad.into()),
    };
    if boxes.len() > crate::tools::MAX_EXCLUDE {
        return Err(format!(
            "exclude takes at most {} boxes",
            crate::tools::MAX_EXCLUDE
        ));
    }
    let mut regions = Vec::with_capacity(boxes.len());
    for found in boxes {
        let corners: Vec<i32> = found
            .as_array()
            .filter(|list| list.len() == 6)
            .and_then(|list| list.iter().map(as_i32).collect())
            .ok_or(bad)?;
        regions.push(crate::tools::Region::spanning(
            (corners[0], corners[1], corners[2]),
            (corners[3], corners[4], corners[5]),
        ));
    }
    Ok(crate::tools::Exclude(regions))
}

/// A `[min, max]` pair, or one number for both.
fn range_pair(params: &Value, key: &str, default: (f64, f64)) -> Result<(f64, f64), String> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Array(pair)) if pair.len() == 2 => {
            let lo = pair[0]
                .as_f64()
                .ok_or_else(|| format!("{key} must be numbers"))?;
            let hi = pair[1]
                .as_f64()
                .ok_or_else(|| format!("{key} must be numbers"))?;
            Ok((lo, hi))
        }
        Some(one) => one
            .as_f64()
            .map(|v| (v, v))
            .ok_or_else(|| format!("{key} must be [min, max] or a number")),
    }
}

fn break_end(session: &mut Session, params: &Value) -> Result<Value, String> {
    let broken = session.break_active(&break_spec(params)?)?;
    Ok(json!({
        "changed": broken.writes.len(),
        "removed": broken.removed,
        "recoloured": broken.recoloured,
        "splinters": broken.splinters,
        "voxels": session.voxel_count()
    }))
}

/// MCP `break_end` arguments as a spec. Rhai scripts call this too.
pub(crate) fn break_spec(params: &Value) -> Result<crate::tools::BreakSpec, String> {
    let vec = |key: &str| -> Result<[f64; 3], String> {
        let v = opt_vec3(params, key)?.ok_or_else(|| format!("{key} [x, y, z] is required"))?;
        Ok([f64::from(v[0]), f64::from(v[1]), f64::from(v[2])])
    };
    let splinters = match (params.get("splinters"), params.get("density")) {
        (Some(_), Some(_)) => return Err("pass splinters or density, not both".into()),
        (Some(count), None) => crate::tools::Splinters::Count(
            count
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or("splinters must be a whole number")?,
        ),
        (None, Some(density)) => {
            crate::tools::Splinters::Density(density.as_f64().ok_or("density must be a number")?)
        }
        (None, None) => crate::tools::Splinters::Density(0.15),
    };
    let single = |key: &str| -> Result<Option<u8>, String> {
        let list = slot_list(params, key)?;
        match list.len() {
            0 => Ok(None),
            1 => Ok(Some(list[0])),
            _ => Err(format!("{key} is one palette index")),
        }
    };
    let spec = crate::tools::BreakSpec {
        point: vec("point")?,
        normal: vec("normal")?,
        depth: opt_f64(params, "depth")?.unwrap_or(3.0),
        splinters,
        length: range_pair(params, "length", (4.0, 12.0))?,
        thickness: opt_f64(params, "thickness")?.unwrap_or(1.0),
        taper: opt_f64(params, "taper")?.unwrap_or(1.0),
        rim_bias: opt_f64(params, "rimBias")?.unwrap_or(0.5),
        bark: single("bark")?,
        sapwood: slot_list(params, "sapwood")?,
        tips: single("tips")?,
        seed: match params.get("seed") {
            None => 0,
            Some(found) => found
                .as_u64()
                .ok_or("seed must be a whole number of at least 0")?,
        },
    };
    Ok(spec)
}

fn scatter(session: &mut Session, params: &Value) -> Result<Value, String> {
    let done = session.scatter_active(&scatter_spec(params)?)?;
    Ok(json!({
        "changed": done.writes.len(),
        "pieces": done.placed,
        "skipped": done.skipped,
        "voxels": session.voxel_count()
    }))
}

/// MCP `scatter` arguments as a spec. Rhai scripts call this too.
pub(crate) fn scatter_spec(params: &Value) -> Result<crate::tools::ScatterSpec, String> {
    let (x0, y0, z0, x1, y1, z1) = box_corners(params)?;
    let kinds = match params.get("kinds") {
        None | Some(Value::Null) => crate::tools::PieceKind::ALL.to_vec(),
        Some(Value::Array(list)) => list
            .iter()
            .map(|kind| {
                kind.as_str()
                    .and_then(crate::tools::PieceKind::parse)
                    .ok_or_else(|| {
                        "kinds must be a list of shard, chip, pebble, or chunk".to_string()
                    })
            })
            .collect::<Result<_, _>>()?,
        Some(_) => return Err("kinds must be a list of shard, chip, pebble, or chunk".into()),
    };
    let (lo, hi) = range_pair(params, "size", (1.0, 3.0))?;
    if lo.fract() != 0.0 || hi.fract() != 0.0 {
        return Err("size must be whole numbers".into());
    }
    let palettes = slot_list(params, "palettes")?;
    if palettes.is_empty() {
        return Err("palettes is required: a palette index or a list of them".into());
    }
    let spec = crate::tools::ScatterSpec {
        min: (x0, y0, z0),
        max: (x1, y1, z1),
        count: match params.get("count") {
            None => 20,
            Some(found) => found
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or("count must be a whole number")?,
        },
        kinds,
        size: (lo as i32, hi as i32),
        palettes,
        seed: match params.get("seed") {
            None => 0,
            Some(found) => found
                .as_u64()
                .ok_or("seed must be a whole number of at least 0")?,
        },
        floor: match params.get("floor") {
            None | Some(Value::Null) => None,
            Some(found) => Some(as_i32(found).ok_or("floor must be an integer")?),
        },
        clump: opt_f64(params, "clump")?.unwrap_or(0.5),
        exclude: exclude_boxes(params)?,
    };
    Ok(spec)
}

fn smooth(session: &mut Session, params: &Value) -> Result<Value, String> {
    let (min, max, iterations, fill_at, remove_at) = smooth_args(params)?;
    let report = session.smooth_region(min, max, iterations, fill_at, remove_at)?;
    let changed = report.writes.len();
    Ok(json!({
        "changed": changed,
        "filled": report.filled,
        "removed": report.removed,
        "iterations": report.iterations,
        "voxels": session.voxel_count()
    }))
}

/// MCP `smooth` arguments: the box, iterations, `fillAt`, and `removeAt`.
/// Rhai scripts call this too.
pub(crate) fn smooth_args(params: &Value) -> Result<(Cell, Cell, u32, i32, i32), String> {
    let (x0, y0, z0, x1, y1, z1) = box_corners(params)?;
    let whole = |key: &str, default: i32, range: std::ops::RangeInclusive<i32>| {
        let value = match params.get(key) {
            None => default,
            Some(found) => as_i32(found).ok_or_else(|| format!("{key} must be an integer"))?,
        };
        if !range.contains(&value) {
            return Err(format!(
                "{key} must be {}..={}, not {value}",
                range.start(),
                range.end()
            ));
        }
        Ok::<i32, String>(value)
    };
    let iterations = whole(
        "iterations",
        1,
        1..=crate::tools::MAX_SMOOTH_ITERATIONS as i32,
    )?;
    let fill_at = whole("fillAt", 17, 1..=27)?;
    let remove_at = whole("removeAt", 9, -1..=25)?;
    Ok((
        (x0, y0, z0),
        (x1, y1, z1),
        iterations as u32,
        fill_at,
        remove_at,
    ))
}

fn rounded_inside(
    x: i32,
    y: i32,
    z: i32,
    x0: i32,
    y0: i32,
    z0: i32,
    x1: i32,
    y1: i32,
    z1: i32,
    radius: f64,
) -> bool {
    let point = [f64::from(x) + 0.5, f64::from(y) + 0.5, f64::from(z) + 0.5];
    let min = [f64::from(x0), f64::from(y0), f64::from(z0)];
    let max = [
        f64::from(x1) + 1.0,
        f64::from(y1) + 1.0,
        f64::from(z1) + 1.0,
    ];
    crate::tools::rounded_inside(point, min, max, radius)
}

fn clip_keys(params: &Value) -> Result<Vec<crate::rig::ClipKey>, String> {
    let keys = params
        .get("keys")
        .and_then(Value::as_array)
        .ok_or("keys must be a list")?;
    let mut out = Vec::new();
    for key in keys {
        let time = key
            .get("time")
            .and_then(Value::as_f64)
            .ok_or("key time is required")? as f32;
        let rotation = opt_vec4(key, "rotation")?;
        let translation = opt_vec3(key, "translation")?;
        let scale = opt_vec3(key, "scale")?.unwrap_or([1.0, 1.0, 1.0]);
        out.push(crate::rig::ClipKey {
            time,
            rotation,
            translation,
            scale,
        });
    }
    Ok(out)
}

pub(crate) fn clips_json(session: &Session) -> Value {
    json!({
        "clips": session.clips.iter().map(|clip| json!({
            "name": clip.name,
            "bones": clip.tracks.iter().map(|track| json!({
                "bone": track.bone,
                "keys": track.keys.iter().map(|key| json!({
                    "time": key.time,
                    "rotation": key.rotation,
                    "translation": key.translation,
                    "scale": key.scale
                })).collect::<Vec<_>>()
            })).collect::<Vec<_>>()
        })).collect::<Vec<_>>()
    })
}

fn box_corners(params: &Value) -> Result<(i32, i32, i32, i32, i32, i32), String> {
    let x0 = req_i32(params, "x0")?;
    let y0 = req_i32(params, "y0")?;
    let z0 = req_i32(params, "z0")?;
    let x1 = req_i32(params, "x1")?;
    let y1 = req_i32(params, "y1")?;
    let z1 = req_i32(params, "z1")?;
    Ok((
        x0.min(x1),
        y0.min(y1),
        z0.min(z1),
        x0.max(x1),
        y0.max(y1),
        z0.max(z1),
    ))
}

/// The writes of MCP `set_voxels` against `cells`: its `cells`, and with
/// `mirror` each one again across the plane (a cell written on both sides
/// keeps the slot given for it). Also the count only the mirror wrote. Rhai
/// scripts call this.
pub(crate) fn set_many_writes(
    cells: &HashMap<Cell, u8>,
    params: &Value,
) -> Result<(Vec<(i32, i32, i32, i32)>, Option<usize>), String> {
    let writes = cell_writes(params)?;
    let mirror = edit::mirror_arg(cells, params)?;
    let (writes, _, mirrored) =
        crate::tools::mirrored(cells, mirror, |_| Ok((writes.clone(), ())))?;
    Ok((writes, mirror.map(|_| mirrored)))
}

/// The writes of MCP `set_voxels` from its `cells`.
pub(crate) fn cell_writes(params: &Value) -> Result<Vec<(i32, i32, i32, i32)>, String> {
    let cells = params
        .get("cells")
        .and_then(Value::as_array)
        .ok_or("missing array cells")?;
    if cells.len() > 200_000 {
        return Err("too many cells (limit 200000)".into());
    }
    cells.iter().map(read_cell).collect()
}

/// The solid cells of MCP `get_voxels` in the box of `params`, sorted by
/// x, then y, then z. Rhai scripts call this.
pub(crate) fn box_cells(
    cells: &HashMap<Cell, u8>,
    params: &Value,
) -> Result<Vec<(i32, i32, i32, u8)>, String> {
    let (x0, y0, z0, x1, y1, z1) = box_corners(params)?;
    let mut found: Vec<_> = cells
        .iter()
        .filter(|(&(x, y, z), _)| {
            (x0..=x1).contains(&x) && (y0..=y1).contains(&y) && (z0..=z1).contains(&z)
        })
        .map(|(&(x, y, z), &palette)| (x, y, z, palette))
        .collect();
    if found.len() > 100_000 {
        return Err("too many cells (limit 100000)".into());
    }
    found.sort_unstable();
    Ok(found)
}

fn read_cell(value: &Value) -> Result<(i32, i32, i32, i32), String> {
    if let Some(arr) = value.as_array() {
        if arr.len() != 4 {
            return Err("cell array must be [x, y, z, palette]".into());
        }
        return Ok((
            as_i32(&arr[0]).ok_or("cell x must be an integer")?,
            as_i32(&arr[1]).ok_or("cell y must be an integer")?,
            as_i32(&arr[2]).ok_or("cell z must be an integer")?,
            as_i32(&arr[3]).ok_or("cell palette must be an integer")?,
        ));
    }
    Ok((
        req_i32(value, "x")?,
        req_i32(value, "y")?,
        req_i32(value, "z")?,
        req_i32(value, "palette")?,
    ))
}

fn script_index(session: &Session, params: &Value) -> Result<usize, String> {
    match params.get("object") {
        None | Some(Value::Null) => Ok(session
            .selected
            .min(session.objects.len().saturating_sub(1))),
        Some(value) => {
            let index = value.as_i64().ok_or("object must be an integer")?;
            if index < 0 || index as usize >= session.objects.len() {
                return Err(format!(
                    "object index {index} is out of range ({} objects)",
                    session.objects.len()
                ));
            }
            Ok(index as usize)
        }
    }
}

fn script_json(session: &Session, index: usize) -> Value {
    let script = &session.objects[index].script;
    json!({
        "object": index,
        "source": script.source,
        "auto": script.auto,
        "params": script.params.iter().map(crate::script::param_json).collect::<Vec<_>>(),
    })
}

fn palette_slots(params: &Value) -> Result<Vec<crate::state::PaletteChange>, String> {
    let one = params.get("index").is_some();
    let many = params.get("entries").is_some();
    if one == many {
        return Err("pass index with color or r, g, b, or entries, not both".into());
    }
    if one {
        return Ok(vec![one_slot(params)?]);
    }
    let entries = params
        .get("entries")
        .and_then(Value::as_array)
        .ok_or("entries must be an array")?;
    if entries.len() > 256 {
        return Err("too many palette entries (limit 256)".into());
    }
    let mut slots = Vec::with_capacity(entries.len());
    let keys = crate::ops::tool_keys("set_palette", &["entries"]);
    for (n, entry) in entries.iter().enumerate() {
        if let Some(map) = entry.as_object() {
            crate::ops::check_item_keys(&format!("set_palette entry {n}"), map, &keys)?;
        }
        slots.push(one_slot(entry)?);
    }
    Ok(slots)
}

fn one_slot(value: &Value) -> Result<crate::state::PaletteChange, String> {
    // index and motionAmount are in their schema ranges: a call's by
    // ops::check_arguments, an entry's by check_tool_ranges below.
    let index = req_i32(value, "index")?;
    // An entry's numbers are checked against the schema as a call's are.
    if let Some(map) = value.as_object() {
        crate::ops::check_tool_ranges("set_palette", map)?;
    }
    let channels = ["r", "g", "b"].iter().any(|key| value.get(*key).is_some());
    let keeps_colour = !channels && value.get("color").is_none() && value.get("a").is_none();
    let [r, g, b, a] = match value.get("color") {
        Some(color) => {
            if channels {
                return Err("pass color or r, g, b, not both".into());
            }
            let (rgba, has_alpha) = rgba_value(color, "color")?;
            match value.get("a") {
                Some(_) if has_alpha => {
                    return Err("color #rrggbbaa already gives alpha; leave out a".into())
                }
                Some(_) => [rgba[0], rgba[1], rgba[2], byte(value, "a")?],
                None => rgba,
            }
        }
        None if keeps_colour => [0; 4],
        None if !channels => return Err("pass color (\"#rrggbb\") or r, g, b".into()),
        None => [
            byte(value, "r")?,
            byte(value, "g")?,
            byte(value, "b")?,
            match value.get("a") {
                None => 255,
                Some(_) => byte(value, "a")?,
            },
        ],
    };
    let motion = match value.get("motion") {
        None => None,
        Some(found) => {
            let text = found.as_str().ok_or("motion must be none, sway, or bob")?;
            Some(crate::state::Motion::parse(text).ok_or("motion must be none, sway, or bob")?)
        }
    };
    let key = alias(value, "motionAmount", "motion_amount")?;
    let amount = match opt_f64(value, key)? {
        None => None,
        Some(number) => Some(number as f32),
    };
    let number = |key: &str| -> Result<Option<f32>, String> {
        Ok(opt_f64(value, key)?.map(|found| found as f32))
    };
    let material = crate::state::MaterialChange {
        ty: match opt_str(value, "material")? {
            None => None,
            Some(text) => Some(crate::state::MaterialType::from_key(&text).ok_or_else(|| {
                format!("material must be diffuse, metal, emissive, or glass, not `{text}`")
            })?),
        },
        roughness: number("roughness")?,
        metallic: number("metallic")?,
        transparency: number("transparency")?,
        ior: number("ior")?,
        // Shown 0..100, kept as a share.
        emission: number("emission")?.map(|value| value / 100.0),
        power: match value.get("power") {
            None | Some(Value::Null) => None,
            Some(found) => Some(found.as_i64().ok_or("power must be a whole number")? as i32),
        },
    };
    if keeps_colour && motion.is_none() && amount.is_none() && material_is_empty(&material) {
        return Err(
            "pass color (\"#rrggbb\") or r, g, b, or a motion or material to change".into(),
        );
    }
    Ok(crate::state::PaletteChange {
        index: index as u8,
        rgba: (!keeps_colour).then_some([r, g, b, a]),
        motion,
        amount,
        material,
    })
}

fn material_is_empty(material: &crate::state::MaterialChange) -> bool {
    material.ty.is_none()
        && material.roughness.is_none()
        && material.metallic.is_none()
        && material.transparency.is_none()
        && material.ior.is_none()
        && material.emission.is_none()
        && material.power.is_none()
}

fn byte(value: &Value, key: &str) -> Result<u8, String> {
    let n = req_i32(value, key)?;
    u8::try_from(n).map_err(|_| format!("{key} must be 0..255"))
}

pub fn req_str(value: &Value, key: &str) -> Result<String, String> {
    opt_str(value, key)?.ok_or_else(|| format!("missing string {key}"))
}

/// A whole-number argument, or `fallback` when it is left out. Its range is
/// the schema's, which `ops::check_arguments` has already checked.
pub(crate) fn opt_i32_or(value: &Value, key: &str, fallback: i32) -> Result<i32, String> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(fallback),
        Some(found) => as_i32(found).ok_or_else(|| format!("{key} must be a whole number")),
    }
}

fn opt_i32_range(value: &Value, key: &str, fallback: i32, lo: i32, hi: i32) -> Result<i32, String> {
    match value.get(key) {
        None => Ok(fallback),
        Some(found) => {
            let Some(number) = as_i32(found) else {
                return Err(format!("{key} is out of range"));
            };
            if number < lo || number > hi {
                return Err(format!("{key} is out of range"));
            }
            Ok(number)
        }
    }
}

fn opt_f64(value: &Value, key: &str) -> Result<Option<f64>, String> {
    match value.get(key) {
        None => Ok(None),
        Some(found) => {
            let Some(number) = found.as_f64() else {
                return Err(format!("{key} must be a number"));
            };
            if !number.is_finite() {
                return Err(format!("{key} must be a number"));
            }
            Ok(Some(number))
        }
    }
}

fn object_index(params: &Value, session: &Session) -> Result<usize, String> {
    let index = req_i32(params, "index")?;
    if index < 0 || index as usize >= session.objects.len() {
        return Err(format!(
            "object index {index} is out of range ({} objects)",
            session.objects.len()
        ));
    }
    Ok(index as usize)
}

fn opt_ivec3(value: &Value, key: &str) -> Result<Option<[i32; 3]>, String> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(found) => Ok(Some(ivec3(found, key)?)),
    }
}

fn ivec3(value: &Value, key: &str) -> Result<[i32; 3], String> {
    let items = value
        .as_array()
        .ok_or_else(|| format!("{key} must be [x, y, z]"))?;
    if items.len() != 3 {
        return Err(format!("{key} must be [x, y, z]"));
    }
    let mut out = [0; 3];
    for (axis, item) in items.iter().enumerate() {
        let number = if let Some(number) = item.as_i64() {
            number
        } else if let Some(number) = item.as_f64() {
            if !number.is_finite() || number.fract() != 0.0 {
                return Err(format!("{key} must be integer voxel coordinates"));
            }
            number as i64
        } else {
            return Err(format!("{key} must be integer voxel coordinates"));
        };
        out[axis] = i32::try_from(number).map_err(|_| format!("{key} is out of range"))?;
    }
    Ok(out)
}

/// The key to read for an option spelt `key`, or `old` from before it was
/// renamed. Both names still work; passing both is an error.
pub(crate) fn alias<'a>(value: &Value, key: &'a str, old: &'a str) -> Result<&'a str, String> {
    match (value.get(key).is_some(), value.get(old).is_some()) {
        (true, true) => Err(format!("pass {key} or {old} (its older name), not both")),
        (false, true) => Ok(old),
        _ => Ok(key),
    }
}

fn opt_bool(value: &Value, key: &str) -> Result<Option<bool>, String> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(flag)) => Ok(Some(*flag)),
        Some(_) => Err(format!("{key} must be a boolean")),
    }
}

pub(crate) fn bones_json(session: &Session) -> Value {
    json!({"bones": bone_rows(session)})
}

fn bone_rows(session: &Session) -> Vec<Value> {
    session
        .skeleton
        .bones
        .iter()
        .map(|bone| {
            let objects: Vec<usize> = session
                .objects
                .iter()
                .enumerate()
                .filter(|(_, object)| object.bone.as_deref() == Some(bone.name.as_str()))
                .map(|(index, _)| index)
                .collect();
            json!({
                "name": bone.name,
                "parent": bone.parent,
                "pivot": bone.pivot,
                "rotation": bone.rotation,
                "rest": bone.rest,
                "objects": objects,
            })
        })
        .collect()
}

/// `snap` and `band` of `place_joints` and `set_bone` `joint`.
fn joint_options(value: &Value) -> Result<crate::state::JointOptions, String> {
    let mut options = crate::state::JointOptions::default();
    if let Some(snap) = opt_str(value, "snap")? {
        options.snap = crate::state::JointSnap::parse(&snap)?;
    }
    if let Some(band) = opt_f64(value, "band")? {
        if !(0.0..=64.0).contains(&band) {
            return Err(format!("band must be 0 to 64 cells ({band})"));
        }
        options.band = band as f32;
    }
    Ok(options)
}

fn parent_update(value: &Value) -> Result<Option<Option<String>>, String> {
    match value.get("parent") {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(text)) => Ok(Some(Some(text.clone()))),
        Some(_) => Err("parent must be a bone name or null".into()),
    }
}

fn bind_name(value: &Value) -> Result<Option<String>, String> {
    match value.get("bone") {
        None => Err("missing bone".into()),
        Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err("bone must be a name or null".into()),
    }
}

fn req_vec3(value: &Value, key: &str) -> Result<[f32; 3], String> {
    let found = value.get(key).ok_or_else(|| format!("missing {key}"))?;
    as_vec(found, 3)
        .ok_or_else(|| format!("{key} must be [x, y, z]"))
        .map(|v| [v[0], v[1], v[2]])
}

fn opt_vec3(value: &Value, key: &str) -> Result<Option<[f32; 3]>, String> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(found) => as_vec(found, 3)
            .map(|v| Some([v[0], v[1], v[2]]))
            .ok_or_else(|| format!("{key} must be [x, y, z]")),
    }
}

fn opt_vec2(value: &Value, key: &str) -> Result<Option<[f32; 2]>, String> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(found) => as_vec(found, 2)
            .map(|v| Some([v[0], v[1]]))
            .ok_or_else(|| format!("{key} must be [x, y]")),
    }
}

fn opt_vec4(value: &Value, key: &str) -> Result<Option<[f32; 4]>, String> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(found) => as_vec(found, 4)
            .map(|v| Some([v[0], v[1], v[2], v[3]]))
            .ok_or_else(|| format!("{key} must be [x, y, z, w]")),
    }
}

fn as_vec(value: &Value, len: usize) -> Option<Vec<f32>> {
    let array = value.as_array()?;
    if array.len() != len {
        return None;
    }
    array
        .iter()
        .map(|item| {
            let number = item.as_f64()?;
            let number = number as f32;
            number.is_finite().then_some(number)
        })
        .collect()
}

pub fn opt_str(value: &Value, key: &str) -> Result<Option<String>, String> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("{key} must be a string")),
    }
}

pub fn req_i32(value: &Value, key: &str) -> Result<i32, String> {
    let found = value
        .get(key)
        .ok_or_else(|| format!("missing integer {key}"))?;
    as_i32(found).ok_or_else(|| format!("{key} must be an integer"))
}

fn as_i32(value: &Value) -> Option<i32> {
    let number = value.as_i64().or_else(|| {
        let f = value.as_f64()?;
        (f.fract() == 0.0).then_some(f as i64)
    })?;
    i32::try_from(number).ok()
}

/// Crop `pixels` (row-major RGBA, `width` wide) to an inclusive-exclusive
/// pixel rectangle and encode a PNG. `None` keeps the whole image.
pub fn png_region(
    pixels: &[[u8; 4]],
    width: usize,
    height: usize,
    region: Option<(i32, i32, i32, i32)>,
) -> Result<(Vec<u8>, u32, u32), String> {
    if pixels.len() != width.saturating_mul(height) || width == 0 || height == 0 {
        return Err("screenshot is empty".into());
    }
    let (x, y, w, h) = region.unwrap_or((0, 0, width as i32, height as i32));
    if w <= 0 || h <= 0 {
        return Err("screenshot region is empty".into());
    }
    if x < 0 || y < 0 || x as usize + w as usize > width || y as usize + h as usize > height {
        return Err(format!(
            "region {x},{y} {w}x{h} is outside the {width}x{height} window"
        ));
    }
    let mut rgba = Vec::with_capacity((w as usize) * (h as usize) * 4);
    for row in y..y + h {
        let start = (row as usize) * width + x as usize;
        for pixel in &pixels[start..start + w as usize] {
            rgba.extend_from_slice(pixel);
        }
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w as u32, h as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| format!("png: {e}"))?;
    writer
        .write_image_data(&rgba)
        .map_err(|e| format!("png: {e}"))?;
    drop(writer);
    Ok((out, w as u32, h as u32))
}

pub fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    let mut i = 0;
    while i + 3 <= bytes.len() {
        let n =
            (u32::from(bytes[i]) << 16) | (u32::from(bytes[i + 1]) << 8) | u32::from(bytes[i + 2]);
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
        out.push(TABLE[(n & 63) as usize] as char);
        i += 3;
    }
    if i < bytes.len() {
        let left = bytes.len() - i;
        let b0 = u32::from(bytes[i]);
        let b1 = if left == 2 {
            u32::from(bytes[i + 1])
        } else {
            0
        };
        let n = (b0 << 16) | (b1 << 8);
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if left == 2 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
            out.push('=');
        } else {
            out.push('=');
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
#[path = "../tests/remote.rs"]
mod tests;
