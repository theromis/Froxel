//! Fast preview requests, cameras, lighting, and overlay metadata.
use super::*;

/// The fast lit preview: the viewport's mesh and light, rasterised on the
/// CPU and framed on the model or one object.
pub(super) fn preview(session: &mut Session, params: &Value) -> Result<Value, String> {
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
    let started = crate::clock::Instant::now();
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
    let started = crate::clock::Instant::now();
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
pub(super) fn preview_camera(
    params: &Value,
    preview: &mut crate::preview::Preview,
) -> Result<(), String> {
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
pub(super) fn preview_object(session: &Session, params: &Value) -> Result<Option<usize>, String> {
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
pub(crate) const MESH_OPTION_KEYS: [&str; 16] = [
    "bevel",
    "bevelMode",
    "merge",
    "vertexColors",
    "exportHidden",
    "splitObjects",
    "objectPivots",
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
            const KEYS: [&str; 16] = MESH_OPTION_KEYS;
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
