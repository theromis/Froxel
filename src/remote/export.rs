//! Mesh export: MCP `export_mesh`, `export_models`, and `bake_scene`, and the
//! mesh options they share with `preview` and the variants.

use super::*;

pub(super) fn export_mesh(session: &Session, given: &Value) -> Result<Value, String> {
    let (params, profile, budget) = profiled(given)?;
    let params = &params;
    let path = req_str(params, "path")?;
    let full = full_reply(params)?;
    let options = mesh_options(params)?;
    let lod = lod_option(params)?;
    let fill = lod_fill_option(params)?;
    let written = write_budgeted(session, &path, &options, (lod, fill), budget.as_ref())?;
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
        if !written["lod"].is_null() {
            reply["lod"] = written["lod"].clone();
            reply["bytes"] = written["bytes"].clone();
        }
        if let Some(face_uv) = crate::export::face_uv_reply(session, &options) {
            reply["faceUv"] = face_uv;
        }
        budget_reply(&mut reply, &written, profile.as_ref());
        state_scene_shift(session, &mut reply);
        reply
    })
}

/// The arguments over the profile's options (`profile`, a built-in name or a
/// profile `.json` path), the profile, and the budget: `budget` given here,
/// else the profile's.
pub(crate) fn profiled(
    params: &Value,
) -> Result<
    (
        Value,
        Option<crate::export::profile::Profile>,
        Option<crate::export::profile::Budget>,
    ),
    String,
> {
    let profile = match opt_str(params, "profile")? {
        Some(name) => Some(crate::export::profile::Profile::named(&name)?),
        None => None,
    };
    let merged = match &profile {
        Some(profile) => profile.apply(params),
        None => params.clone(),
    };
    let budget = match params.get("budget") {
        None | Some(Value::Null) => profile.as_ref().and_then(|p| p.budget.clone()),
        Some(value) => Some(crate::export::profile::Budget::from_json(value)?),
    };
    let mut merged = merged;
    if let Some(map) = merged.as_object_mut() {
        map.remove("budget");
        map.remove("profile");
    }
    Ok((merged, profile, budget))
}

fn budget_reply(
    reply: &mut Value,
    written: &Value,
    profile: Option<&crate::export::profile::Profile>,
) {
    if let Some(profile) = profile {
        reply["profile"] = json!(profile.name);
    }
    if !written["budget"].is_null() {
        reply["budget"] = written["budget"].clone();
    }
}

/// `write_mesh` checked against `budget`: the glb is staged beside `path`
/// and moved over it once written; a strict budget it passes refuses it and
/// leaves the previous file in place.
pub(crate) fn write_budgeted(
    session: &Session,
    path: &str,
    options: &crate::export::MeshExport,
    (lod, fill): (u32, f64),
    budget: Option<&crate::export::profile::Budget>,
) -> Result<Value, String> {
    let Some(budget) = budget.filter(|budget| !budget.is_empty()) else {
        return write_mesh(session, path, options, lod, fill);
    };
    let staged = format!("{path}.budget-{}.glb", crate::fs::run_id());
    let mut written = match write_mesh(session, &staged, options, lod, fill) {
        Ok(written) => written,
        Err(err) => {
            let _ = crate::fs::remove_file(&staged);
            return Err(err);
        }
    };
    let checked = crate::fs::read(&staged)
        .map_err(|err| format!("Could not read {staged}: {err}"))
        .and_then(|bytes| budget.check(&bytes));
    let report = match checked {
        Ok(report) => report,
        Err(err) => {
            let _ = crate::fs::remove_file(&staged);
            return Err(err);
        }
    };
    if budget.strict && report["ok"] == false {
        let _ = crate::fs::remove_file(&staged);
        let over = crate::export::profile::summary(&report).unwrap_or_default();
        return Err(format!(
            "{path}: {over}; the budget is strict, so nothing was written"
        ));
    }
    crate::fs::rename(&staged, path).map_err(|err| {
        let _ = crate::fs::remove_file(&staged);
        format!("Could not write {path}: {err}")
    })?;
    written["budget"] = report;
    Ok(written)
}

/// State a nonzero scene shift in a reply, so a moved frame is never silent.
pub(super) fn state_scene_shift(session: &Session, reply: &mut Value) {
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
            let text = crate::fs::read_to_string(file)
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

pub(super) fn export_batch(session: &Session, params: &Value) -> Result<Value, String> {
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
            if crate::fs::is_file(path) {
                for previous in &existing {
                    aliases_existing |= crate::fs::same_file(path, previous)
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

pub(super) fn export_destination_key(path: &Path) -> Result<String, String> {
    let absolute = if crate::fs::is_absolute(path) {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|error| error.to_string())?
            .join(path)
    };
    let ancestor = absolute
        .ancestors()
        .find(|part| crate::fs::symlink_metadata(part).is_ok())
        .ok_or("No existing output ancestor.")?;
    let mut resolved = crate::fs::canonicalize(ancestor).map_err(|error| error.to_string())?;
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

pub(super) fn export_model(session: &Session, given: &Value, full: bool) -> Result<Value, String> {
    let Some(map) = given.as_object() else {
        return Err("each model must be an object".into());
    };
    let mut keys = vec!["path", "source", "profile", "budget"];
    keys.extend(MESH_OPTION_KEYS);
    keys.push("lod");
    keys.push("lodFill");
    crate::ops::check_item_keys("the model", map, &keys)?;
    let (model, profile, budget) = profiled(given)?;
    let model = &model;
    let budgeted = (budget.as_ref(), profile.as_ref());
    let path = req_str(model, "path")?;
    let options = mesh_options(model)?;
    let lod = lod_option(model)?;
    let fill = lod_fill_option(model)?;
    let source = opt_str(model, "source")?;
    let (document, source) = match source {
        Some(source) => {
            if !source.ends_with(".vox") {
                return Err(format!("source must be a .vox file ({source})"));
            }
            let mut loaded = Session::new();
            loaded.read_vox(Path::new(&source), false)?;
            (loaded, Some(source))
        }
        None => {
            // The open document. Cloning the session would copy the undo stacks,
            // so the export reads it in place. A file above has its own session.
            return finish_export(session, &path, &options, (lod, fill), None, full, budgeted);
        }
    };
    finish_export(
        &document,
        &path,
        &options,
        (lod, fill),
        source,
        full,
        budgeted,
    )
}

pub(super) fn finish_export(
    session: &Session,
    path: &str,
    options: &crate::export::MeshExport,
    (lod, fill): (u32, f64),
    source: Option<String>,
    full: bool,
    (budget, profile): (
        Option<&crate::export::profile::Budget>,
        Option<&crate::export::profile::Profile>,
    ),
) -> Result<Value, String> {
    if !path.ends_with(".glb") {
        return Err(format!("path must end in .glb ({path})"));
    }
    let written = write_budgeted(session, path, options, (lod, fill), budget)?;
    let mut body = json!({
        "ok": true,
        "path": path,
        "quads": written["quads"],
        "triangles": written["triangles"],
        "bytes": written["bytes"],
        "structure": written["structure"],
        "markers": reply_markers(session, full),
    });
    if !written["lod"].is_null() {
        body["lod"] = written["lod"].clone();
    }
    if let Some(source) = source {
        body["source"] = json!(source);
    }
    if let Some(face_uv) = crate::export::face_uv_reply(session, options) {
        body["faceUv"] = face_uv;
    }
    budget_reply(&mut body, &written, profile);
    state_scene_shift(session, &mut body);
    Ok(body)
}

pub(super) fn write_mesh(
    session: &Session,
    path: &str,
    options: &crate::export::MeshExport,
    lod: u32,
    fill: f64,
) -> Result<Value, String> {
    let file = Path::new(path);
    crate::state::create_parent(file)?;
    let (quads, level) = crate::export::lod::export_level(session, file, options, lod, fill)?;
    let bytes = crate::fs::read(file).map_err(|err| format!("Could not read {path}: {err}"))?;
    let structure = crate::export::gltf_structure(&bytes)?;
    let triangles = crate::export::glb_triangles(&bytes)?;
    Ok(
        json!({"quads": quads, "triangles": triangles, "bytes": bytes.len(),
              "structure": structure, "lod": level}),
    )
}

/// `lodFill` of an export: the share of a block's cells that fills its
/// coarse cell.
pub(crate) fn lod_fill_option(params: &Value) -> Result<f64, String> {
    Ok(opt_f64(params, "lodFill")?.unwrap_or(crate::export::lod::DEFAULT_FILL))
}

/// `lod` of an export: the coarsening factor, 1 (the default), 2, 4, or 8.
pub(crate) fn lod_option(params: &Value) -> Result<u32, String> {
    match params.get("lod") {
        None | Some(Value::Null) => Ok(1),
        Some(value) => value
            .as_u64()
            .map(|v| v as u32)
            .filter(|v| crate::export::lod::FACTORS.contains(v))
            .ok_or_else(|| "lod must be 1, 2, 4, or 8".to_string()),
    }
}

/// The export fields of [`mesh_options`] for `options`, so the editor's
/// Export panel can call the batch export with its settings.
pub fn mesh_params(options: &crate::export::MeshExport) -> Value {
    let mut params = json!({
        "merge": options.merge,
        "vertexColors": options.vertex_colors,
        "exportHidden": options.export_hidden,
        "splitObjects": options.split_objects,
        "objectPivots": options.object_pivots,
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
pub(super) fn face_uv_option(params: &Value) -> Result<crate::export::FaceUvExport, String> {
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
        object_pivots: opt_bool(params, "objectPivots")?.unwrap_or(false),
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
fn bevel_option(params: &Value) -> Result<Option<crate::bevel::Bevel>, String> {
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
