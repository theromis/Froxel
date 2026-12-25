//! Stills: MCP `render` and `model_view`, their framing, and the named views
//! and backgrounds they share with `preview` and the views tools.

use super::*;

/// Largest side of a `render` or `model_view` PNG.
pub(super) const MAX_SIDE: i32 = 4096;

/// Largest `render` frame in pixels, so a CPU trace stays bounded.
pub(super) const MAX_RENDER_PIXELS: i64 = 4096 * 2048;

/// What a still frames: every visible cell, one object, or a world box.
pub(super) enum FrameTarget {
    All,
    Object(usize),
    Box(glam::Vec3, glam::Vec3),
}

/// Camera fit shared by `render` and `model_view`: the target, the margin,
/// and the distance multiplier (`distance` / `zoom`).
pub(super) struct Framing {
    pub(super) target: FrameTarget,
    pub(super) margin: f32,
    pub(super) scale: f32,
}

pub(super) fn framing(session: &Session, params: &Value) -> Result<Framing, String> {
    let distance = opt_f64(params, "distance")?.unwrap_or(1.0);
    if distance.partial_cmp(&(0.0)) != Some(std::cmp::Ordering::Greater) || distance > 100.0 {
        return Err("distance is out of range".into());
    }
    let zoom = opt_f64(params, "zoom")?.unwrap_or(1.0);
    if !(0.01..=100.0).contains(&zoom) {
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
pub(super) fn target_frame(
    session: &Session,
    target: &FrameTarget,
) -> Result<crate::trace::Frame, String> {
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
pub(super) fn still_size(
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

pub(super) fn render_scene(session: &mut Session, params: &Value) -> Result<Value, String> {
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
pub(super) fn render_still(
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
    let started = crate::clock::Instant::now();
    // Even a panic leaves the document's own settings behind.
    let written = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        render_views_to(session, &job, &path, &views, cache)
    }));
    let seconds = started.elapsed().as_secs_f64();
    session.pose = saved_pose;
    session.show_bones = saved_bones;
    crate::still::finish(session, saved);
    let written = written.unwrap_or_else(|panic| std::panic::resume_unwind(panic));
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
pub(super) fn model_view(session: &mut Session, params: &Value) -> Result<Value, String> {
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
        if !(0.05..=256.0).contains(&ppv) {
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
    let target = session.target;
    let mut files = Vec::new();
    let mut written = Ok(());
    for (view_yaw, view_pitch, view_path) in &shots {
        session.yaw = view_yaw.to_radians();
        session.pitch = view_pitch.to_radians();
        session.target = target;
        if let Some(scale) = pixels_per_voxel {
            crate::trace::align_to_cells(session, scale, width, height);
        }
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

/// One frame to `path`, on the CPU or the GPU, with the guides when asked.
/// Returns the samples traced per pixel, on average.
pub(super) fn render_frame(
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

pub(super) fn render_views_to(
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

pub(super) fn render_views(params: &Value) -> Result<Vec<(f32, f32, String)>, String> {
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
pub(super) fn view_angles(params: &Value) -> Result<(Option<f64>, Option<f64>), String> {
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
