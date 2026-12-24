//! The editor's local model library. Only the bundled recipes run. External
//! catalogs contribute VOX data and display metadata, never commands.
use super::{dialog, storage, Session};
use crate::fs;
use crate::paths::shown;
use serde_json::Value;
use std::path::{Component, Path, PathBuf};

mod panel;
mod variation;
pub(crate) use panel::Library;

#[derive(Clone)]
enum Source {
    Frog,
    Recipe(&'static str),
    /// A scene: MCP tool calls in order, each through `remote::apply`, so a
    /// recipe can add objects, script them, and scatter linked copies.
    Scene(&'static str),
    Script(&'static str, &'static str),
    File(PathBuf),
}

impl Source {
    fn bytes(&self) -> Result<Vec<u8>, String> {
        self.bytes_with_limit(crate::script::SCRIPT_TIMEOUT)
    }

    fn bytes_with_limit(&self, limit: std::time::Duration) -> Result<Vec<u8>, String> {
        match self {
            Self::Frog => Ok(include_bytes!("../../../examples/frog.vox").to_vec()),
            Self::File(path) => fs::read(path).map_err(|e| format!("{}: {e}", shown(path))),
            Self::Script(name, text) => {
                let mut doc = Session::new();
                doc.replace_empty();
                doc.objects[0].name = name.to_string();
                doc.set_script(0, text)?;
                doc.regenerate_script_within(0, Some(limit))?;
                doc.vox_bytes()
            }
            Self::Recipe(text) => {
                let recipe: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
                let steps: Vec<_> = recipe["layers"].as_array().ok_or("Missing layers")?.iter()
                    .filter(|step| step["enabled"] != false)
                    .map(|step| serde_json::json!({"tool":step["tool"],"arguments":step["arguments"]})).collect();
                let mut doc = Session::new();
                doc.replace_empty();
                crate::remote::apply(
                    &mut doc,
                    "voxel.batch",
                    &serde_json::json!({"operations":steps}),
                )?;
                doc.vox_bytes()
            }
            Self::Scene(text) => {
                let mut doc = Session::new();
                doc.replace_empty();
                run_scene(&mut doc, text, limit)?;
                doc.vox_bytes()
            }
        }
    }
}

/// The tools a bundled scene may call: they build the document and write
/// no files.
const SCENE_TOOLS: [&str; 13] = [
    "set_palette",
    "set_object",
    "add_object",
    "terrain",
    "generate",
    "fill_box",
    "recolor",
    "set_script",
    "set_params",
    "regenerate",
    "instance_object",
    "scatter_instances",
    "set_parent",
];

/// Run a scene recipe's `steps` on `doc`. A `set_script` source of `@Name`
/// is the bundled script of the library model `Name`; `regenerate` runs
/// within `limit`.
fn run_scene(doc: &mut Session, text: &str, limit: std::time::Duration) -> Result<(), String> {
    let recipe: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let steps = recipe["steps"].as_array().ok_or("Missing steps")?;
    for (at, step) in steps.iter().enumerate() {
        let tool = step["tool"].as_str().unwrap_or_default();
        if !SCENE_TOOLS.contains(&tool) {
            return Err(format!("step {}: a scene does not call `{tool}`", at + 1));
        }
        let op = crate::ops::by_tool(tool).ok_or_else(|| format!("unknown tool {tool}"))?;
        let mut args = step["arguments"].clone();
        if let Some(name) = args["source"].as_str().and_then(|s| s.strip_prefix('@')) {
            args["source"] = Value::from(bundled_script(name)?);
        }
        if tool == "regenerate" && args.get("timeoutSeconds").is_none() {
            args["timeoutSeconds"] = Value::from(limit.as_secs_f64());
        }
        crate::remote::apply(doc, op.method, &args)
            .map_err(|err| format!("step {} ({tool}): {err}", at + 1))?;
    }
    Ok(())
}

/// MCP `list_library`: the bundled models, and each parametric one's
/// parameters with their defaults and ranges.
pub(crate) fn list_tool(name: Option<&str>, params: bool) -> Result<Value, String> {
    let all = starters();
    if let Some(name) = name {
        if !all
            .iter()
            .any(|asset| asset.name.eq_ignore_ascii_case(name))
        {
            return Err(format!(
                "no library model `{name}`; list_library lists them"
            ));
        }
    }
    let models: Vec<Value> = all
        .into_iter()
        .filter(|asset| name.is_none_or(|name| asset.name.eq_ignore_ascii_case(name)))
        .map(|asset| {
            let mut out = serde_json::json!({
                "name": asset.name,
                "category": asset.category,
                "tags": asset.tags.trim(),
                "parametric": asset.parametric,
            });
            if let (true, Source::Script(name, text)) = (params, asset.source) {
                let mut doc = Session::new();
                doc.replace_empty();
                doc.objects[0].name = name.into();
                if doc.set_script(0, text).is_ok() {
                    if let Ok(params) = crate::remote::apply(
                        &mut doc,
                        "script.params.list",
                        &serde_json::json!({"object": 0}),
                    ) {
                        out["params"] = params["params"].clone();
                    }
                }
            }
            out
        })
        .collect();
    Ok(serde_json::json!({"count": models.len(), "models": models}))
}

/// MCP `insert_library`: a bundled model's visible cells as new objects,
/// built with `params` when it is parametric, at `at` (the bottom centre)
/// or right of the scene. One undo step.
pub(crate) fn insert_tool(session: &mut Session, params: &Value) -> Result<Value, String> {
    let dry = match params.get("dryRun") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(dry)) => *dry,
        Some(_) => return Err("dryRun must be true or false".into()),
    };
    if dry {
        // The same insert into a copy of the scene: where the model lands
        // and how big it is, and the document stays.
        let mut copy = Session::new();
        if session
            .objects
            .iter()
            .any(|object| !object.cells.is_empty())
        {
            copy.import_bytes(&session.vox_bytes()?)?;
        } else {
            copy.replace_empty();
        }
        let mut reply = insert_into(&mut copy, params)?;
        reply["dryRun"] = Value::Bool(true);
        reply["sceneVoxels"] = scene_voxels(session).into();
        return Ok(reply);
    }
    insert_into(session, params)
}

fn scene_voxels(session: &Session) -> usize {
    session
        .objects
        .iter()
        .map(|object| object.cells.len())
        .sum()
}

fn insert_into(session: &mut Session, params: &Value) -> Result<Value, String> {
    let name = params["name"].as_str().ok_or("name is required")?;
    let asset = starters()
        .into_iter()
        .find(|asset| asset.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| format!("no library model `{name}`; list_library lists them"))?;
    let values = params.get("params").filter(|values| !values.is_null());
    let bytes = match (&asset.source, values) {
        (Source::Script(script, text), Some(values)) => {
            let mut doc = Session::new();
            doc.replace_empty();
            doc.objects[0].name = script.to_string();
            doc.set_script(0, text)?;
            crate::remote::apply(
                &mut doc,
                "script.params",
                &serde_json::json!({"object": 0, "values": values}),
            )?;
            doc.regenerate_script_within(0, Some(crate::script::SCRIPT_TIMEOUT))?;
            doc.vox_bytes()?
        }
        (_, Some(_)) => return Err(format!("{} has no parameters", asset.name)),
        (source, None) => source.bytes()?,
    };
    let at = match params.get("at") {
        None | Some(Value::Null) => None,
        Some(Value::Array(items)) if items.len() == 3 => {
            let mut at = [0i32; 3];
            for (slot, item) in at.iter_mut().zip(items) {
                *slot = item
                    .as_i64()
                    .and_then(|v| i32::try_from(v).ok())
                    .ok_or("at must be whole world cells [x, y, z]")?;
            }
            Some(at)
        }
        Some(_) => return Err("at must be whole world cells [x, y, z]".into()),
    };
    let added = session.insert_voxels(&asset.name, &bytes, at)?;
    let objects: Vec<Value> = added
        .map(|index| {
            let object = &session.objects[index];
            let t = object.translation;
            let mut low = [i32::MAX; 3];
            let mut high = [i32::MIN; 3];
            for c in object.cells.keys() {
                for (axis, v) in [c.0 + t.0, c.1 + t.1, c.2 + t.2].into_iter().enumerate() {
                    low[axis] = low[axis].min(v);
                    high[axis] = high[axis].max(v);
                }
            }
            serde_json::json!({
                "index": index,
                "name": object.name,
                "voxels": object.cells.len(),
                "min": low,
                "max": high,
                "size": [high[0] - low[0] + 1, high[1] - low[1] + 1, high[2] - low[2] + 1],
            })
        })
        .collect();
    Ok(serde_json::json!({
        "model": asset.name,
        "objects": objects,
        "sceneVoxels": scene_voxels(session),
    }))
}

/// The source of the bundled scripted model `name`.
fn bundled_script(name: &str) -> Result<&'static str, String> {
    starters()
        .into_iter()
        .find_map(|asset| match asset.source {
            Source::Script(found, text) if found == name => Some(text),
            _ => None,
        })
        .ok_or_else(|| format!("no bundled script `{name}`"))
}

pub(crate) struct Asset {
    pub(crate) name: String,
    pub(crate) category: String,
    source: Source,
    findings: Vec<String>,
    triangles: Option<u64>,
    tags: String,
    /// A bundled script or a scripted model in My models: Customize can
    /// rerun it. External catalogs never are.
    parametric: bool,
}

/// What the library shows besides the search text.
#[derive(Clone, Copy, Default)]
struct Filter {
    review: bool,
    favorites: bool,
    parametric: bool,
}

impl Asset {
    fn new(name: &str, category: &str, source: Source) -> Self {
        Self {
            name: name.into(),
            category: category.into(),
            source,
            findings: Vec::new(),
            triangles: None,
            tags: String::new(),
            parametric: false,
        }
    }

    /// The name favorites are stored under.
    fn key(&self) -> String {
        format!("{}/{}", self.category, self.name)
    }

    fn matches(&self, query: &str, filter: Filter, favorite: bool) -> bool {
        if (filter.review && self.findings.is_empty())
            || (filter.favorites && !favorite)
            || (filter.parametric && !self.parametric)
        {
            return false;
        }
        // The category as shown matches too, so a search in the interface
        // language finds a built-in category.
        let shown = crate::i18n::tr(&self.category);
        let text =
            format!("{} {} {} {}", self.name, self.category, shown, self.tags).to_lowercase();
        query
            .to_lowercase()
            .split_whitespace()
            .all(|word| text.contains(word))
    }
}

/// Only bundled assets are exposed to the spatial editor. User files and
/// external catalogs stay outside this list.
#[cfg(any(test, feature = "tabletop"))]
pub(crate) static BUNDLED: std::sync::LazyLock<Vec<Asset>> = std::sync::LazyLock::new(starters);

#[cfg(any(test, feature = "tabletop"))]
impl Asset {
    pub(crate) fn bytes(&self) -> Result<Vec<u8>, String> {
        self.source
            .bytes_with_limit(std::time::Duration::from_secs(30))
    }

    pub(crate) fn parametric(&self) -> bool {
        self.parametric
    }
}

fn starters() -> Vec<Asset> {
    vec![
        Asset::new("Frog", tr_mark!("Starter"), Source::Frog),
        Asset::new(
            "Alpine",
            tr_mark!("Starter"),
            Source::Recipe(include_str!("../../../examples/library/Alpine.froxel.json")),
        ),
        Asset::new(
            "Porcini",
            tr_mark!("Starter"),
            Source::Recipe(include_str!(
                "../../../examples/library/Porcini.froxel.json"
            )),
        ),
        scripted(
            "Lily Pad",
            include_str!("../../../tests/fixtures/examples/lily_pad.rhai"),
        ),
        scripted(
            "Hollow Log",
            include_str!("../../../tests/fixtures/examples/hollow_log.rhai"),
        ),
        scripted(
            "Clustered Tree",
            include_str!("../../../tests/fixtures/examples/clustered_tree.rhai"),
        ),
        scripted(
            "Faceted Boulder",
            include_str!("../../../tests/fixtures/examples/faceted_boulder.rhai"),
        ),
        scripted(
            "Gabled Cottage",
            include_str!("../../../tests/fixtures/examples/gabled_cottage.rhai"),
        ),
        scripted(
            "Plank Dock",
            include_str!("../../../tests/fixtures/examples/plank_dock.rhai"),
        ),
        // The scene kit (0.8.0): vegetation, a building part, and props,
        // each with a seed or a size to vary. Searching a kind finds them.
        tagged(
            "Pine Grove",
            include_str!("../../../tests/fixtures/examples/pine_grove.rhai"),
            "vegetation environment forest linked instances",
        ),
        tagged(
            "Sedge Tuft",
            include_str!("../../../tests/fixtures/examples/sedge_tuft.rhai"),
            "vegetation grass plant",
        ),
        tagged(
            "Fallen Tree",
            include_str!("../../../tests/fixtures/examples/fallen_tree.rhai"),
            "vegetation log prop",
        ),
        tagged(
            "Speckled Pebble",
            include_str!("../../../tests/fixtures/examples/speckled_pebble.rhai"),
            "prop rock stone",
        ),
        {
            let mut asset = Asset::new(
                "Island Hamlet",
                tr_mark!("Scene"),
                Source::Scene(include_str!(
                    "../../../examples/library/Island_Hamlet.froxel.json"
                )),
            );
            asset.tags =
                "environment scene island terrain vegetation building linked instances".into();
            asset
        },
        tagged(
            "Stone Well",
            include_str!("../../../tests/fixtures/examples/stone_well.rhai"),
            "building well village prop",
        ),
        tagged(
            "Oak Barrel",
            include_str!("../../../tests/fixtures/examples/oak_barrel.rhai"),
            "prop barrel container",
        ),
        tagged(
            "Picket Fence",
            include_str!("../../../tests/fixtures/examples/picket_fence.rhai"),
            "building fence prop",
        ),
        tagged(
            "Fluted Column",
            include_str!("../../../tests/fixtures/examples/fluted_column.rhai"),
            "building column pillar",
        ),
    ]
}

fn scripted(name: &'static str, text: &'static str) -> Asset {
    let mut asset = Asset::new(name, tr_mark!("Parametric"), Source::Script(name, text));
    asset.tags = "rhai script procedural".into();
    asset.parametric = true;
    asset
}

/// A scripted starter with search words for its kind.
fn tagged(name: &'static str, text: &'static str, kind: &str) -> Asset {
    let mut asset = scripted(name, text);
    asset.tags = format!("{} {kind}", asset.tags);
    asset
}

/// The models in `root`. With `scripts`, the user's own folder, a file
/// carrying a script chunk is marked parametric; it is only read here, not run.
fn files(root: &Path, category: &str, scripts: bool) -> Result<Vec<Asset>, String> {
    let mut assets = Vec::new();
    for entry in fs::read_dir(root).map_err(|e| format!("{}: {e}", root.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_file())
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("vox"))
        {
            let label = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let mut asset = Asset::new(&label, category, Source::File(path.clone()));
            if scripts && fs::read(&path).is_ok_and(|bytes| bytes.windows(4).any(|w| w == b"MVSC"))
            {
                asset.parametric = true;
                asset.tags = "rhai script procedural".into();
            }
            assets.push(asset);
        }
    }
    assets.sort_by_cached_key(|asset| asset.name.to_lowercase());
    Ok(assets)
}

fn catalog(root: &Path) -> Result<Vec<Asset>, String> {
    let manifest = root.join("library.json");
    if !fs::exists(&manifest).unwrap_or(false) {
        return files(root, tr_mark!("Folder"), false);
    }
    if fs::is_symlink(&manifest) {
        return Err(tr!("Choose the original catalog folder.").into());
    }
    let data: Value = serde_json::from_slice(&fs::read(manifest).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let mut assets = Vec::new();
    for item in data.as_array().ok_or("Expected a list in library.json")? {
        let name = item["name"].as_str().ok_or("Missing asset name")?;
        let folder = item["folder"].as_str().ok_or("Missing asset folder")?;
        let mut parts = Path::new(folder).components();
        if !matches!(parts.next(), Some(Component::Normal(_))) || parts.next().is_some() {
            return Err(trf!("Invalid asset folder for {0}", name));
        }
        let dir = root.join(folder);
        let path = dir.join("model.vox");
        if fs::is_symlink(&dir) || fs::is_symlink(&path) || !fs::is_file(&path) {
            return Err(trf!("Missing or linked model for {0}", name));
        }
        let mut asset = Asset::new(
            name,
            item["category"].as_str().unwrap_or(tr_mark!("Catalog")),
            Source::File(path),
        );
        asset.triangles = item["triangles"].as_u64();
        asset.findings = item["findings"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(String::from)
            .collect();
        let report = dir.join("report.json");
        if !fs::is_symlink(&report) && fs::is_file(&report) {
            if let Some(report) = fs::read(report)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            {
                asset.tags = report["objects"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|o| o["name"].as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
            }
        }
        assets.push(asset);
    }
    Ok(assets)
}

#[cfg(test)]
thread_local! {
    /// Tests keep My models, favorites and the folder choice in a temporary
    /// folder instead of the user's.
    static TEST_HOME: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

fn home() -> Option<PathBuf> {
    #[cfg(test)]
    return TEST_HOME.with(|home| home.borrow().clone());
    #[cfg(not(test))]
    user_home()
}

#[cfg(not(test))]
fn user_home() -> Option<PathBuf> {
    super::vox::recent_store_path()
        .and_then(|p| p.parent().map(|d| d.join("models")))
        .or_else(|| {
            std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Froxel/models"))
        })
}

/// Where a new model called `name` goes in `root`. A name differing from a
/// saved one only in case is taken too, so folders on case-sensitive and
/// case-insensitive disks agree.
fn model_path(root: &Path, name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    if name.is_empty()
        || name.starts_with('.')
        || name.contains(['/', '\\', ':'])
        || name.chars().any(char::is_control)
    {
        return Err(tr!("Choose a model name without a path.").into());
    }
    let path = root.join(format!("{name}.vox"));
    let taken = |entry: fs::DirEntry| {
        let path = entry.path();
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("vox"))
            && path
                .file_stem()
                .is_some_and(|stem| stem.to_string_lossy().eq_ignore_ascii_case(name))
    };
    if fs::exists(&path).unwrap_or(false)
        || fs::read_dir(root).is_ok_and(|list| list.flatten().any(taken))
    {
        return Err(tr!("That name is taken. Choose another name.").into());
    }
    Ok(path)
}

fn save_copy(doc: &Session, root: &Path, name: &str) -> Result<(), String> {
    doc.write_vox_copy(&model_path(root, name)?)
}

fn save_bytes(root: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    let path = model_path(root, name)?;
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    storage::snapshot(&path, bytes).map_err(|e| trf!("Could not write {0}: {1}", shown(&path), e))
}

fn load_favorites(root: &Path) -> std::collections::BTreeSet<String> {
    fs::read(root.join("favorites.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn save_favorites(root: &Path, keys: &std::collections::BTreeSet<String>) -> Result<(), String> {
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let bytes = serde_json::to_vec(keys).map_err(|e| e.to_string())?;
    storage::replace(&root.join("favorites.json"), &bytes).map_err(|e| e.to_string())
}

impl Session {
    pub(crate) fn open_library_copy(&mut self, name: &str, bytes: &[u8]) -> Result<(), String> {
        self.import_bytes(bytes)?;
        self.cancel_script();
        self.script_error.clear();
        self.script_due = None;
        self.path = None;
        self.name_hint = Some(format!("{} copy", name.replace(['/', '\\', ':'], "_")));
        self.mark_unsaved();
        self.frame_camera();
        self.status = tr_fmt!("Opened a copy of {0}. {1}", name, self.shown_warnings());
        Ok(())
    }

    /// Insert the visible cells of `bytes` as new objects, one undo step,
    /// their palette slots remapped so the scene's colours stay. With `at`,
    /// the bottom centre of their box lands on that world cell; without, they
    /// stand right of the scene. Returns the new objects' indices.
    pub(crate) fn insert_voxels(
        &mut self,
        name: &str,
        bytes: &[u8],
        at: Option<[i32; 3]>,
    ) -> Result<std::ops::Range<usize>, String> {
        let mut src = Session::new();
        src.import_bytes(bytes)?;
        let visible = src
            .objects
            .iter()
            .filter(|o| !o.hidden && !o.cells.is_empty())
            .collect::<Vec<_>>();
        if visible.is_empty() {
            return Err(tr_mark!("No visible voxel cells to insert.").into());
        }
        // The world box of the visible cells, to place them by.
        let mut low = [i64::MAX; 3];
        let mut high = [i64::MIN; 3];
        for object in &visible {
            let t = object.translation;
            for c in object.cells.keys() {
                for (axis, v) in [c.0 + t.0, c.1 + t.1, c.2 + t.2].into_iter().enumerate() {
                    low[axis] = low[axis].min(v as i64);
                    high[axis] = high[axis].max(v as i64);
                }
            }
        }
        let offset: [i64; 3] = match at {
            Some(at) => [
                at[0] as i64 - (low[0] + high[0]).div_euclid(2),
                at[1] as i64 - (low[1] + high[1]).div_euclid(2),
                at[2] as i64 - low[2],
            ],
            None => [
                self.world_bounds()
                    .map_or(0, |(_, max)| max.0 as i64 + 2 - low[0]),
                0,
                0,
            ],
        };
        let mut used = crate::remote::used_slots(self);
        for object in &self.objects {
            for strand in &object.strands {
                for &slot in &strand.slots {
                    used[slot as usize] = true;
                }
            }
        }
        let mut remap = [0u8; 256];
        let mut needed = [false; 256];
        for object in &visible {
            for &slot in object.cells.values() {
                needed[slot as usize] = true;
            }
        }
        let mut palette = self.palette;
        let mut materials = self.materials;
        for slot in 1..256 {
            if !needed[slot] {
                continue;
            }
            let dest = (1..256)
                .find(|&i| palette[i] == src.palette[slot] && materials[i] == src.materials[slot])
                .or_else(|| (1..256).rev().find(|&i| !used[i]))
                .ok_or(tr_mark!(
                    "Not enough free palette slots. Open a copy instead."
                ))?;
            used[dest] = true;
            palette[dest] = src.palette[slot];
            materials[dest] = src.materials[slot];
            remap[slot] = dest as u8;
        }
        let mut additions = Vec::new();
        for obj in &visible {
            let t = obj.translation;
            let mut position = [0i32; 3];
            for (axis, v) in [t.0, t.1, t.2].into_iter().enumerate() {
                position[axis] = i32::try_from(v as i64 + offset[axis])
                    .map_err(|_| "Model is too far from the origin")?;
            }
            for &(a, b, c) in obj.cells.keys() {
                if ![a, b, c]
                    .into_iter()
                    .zip(position)
                    .all(|(v, t)| (-1024..1024).contains(&(v as i64 + t as i64)))
                {
                    return Err(
                        tr_mark!("Insertion would exceed the editor's world bounds.").into(),
                    );
                }
            }
            let cells: super::Cells = obj
                .cells
                .iter()
                .map(|(&cell, &slot)| (cell, remap[slot as usize]))
                .collect();
            additions.push((
                position,
                cells,
                if visible.len() == 1 {
                    name.to_owned()
                } else {
                    format!("{name} {}", obj.name)
                },
            ));
        }
        let first = self.objects.len();
        self.transaction(|doc| {
            doc.checkpoint();
            doc.palette = palette;
            doc.materials = materials;
            for (position, cells, label) in additions {
                let mut base = label.trim().to_owned();
                while base.len() > 54 {
                    base.pop();
                }
                if base.is_empty() {
                    base = "Model".into();
                }
                let mut unique = base.clone();
                let mut i = 2;
                while doc.objects.iter().any(|o| o.name == unique) {
                    unique = format!("{base} {i}");
                    i += 1;
                }
                let index = doc.add_object(Some(&unique), position, None, true)?;
                doc.objects[index].cells = cells;
            }
            Ok(())
        })?;
        self.frame_camera();
        self.status = tr_fmt!(
            "Inserted visible voxels from {0} as {1} static objects.",
            name,
            visible.len()
        );
        Ok(first..self.objects.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_island_hamlet_scene_stands_linked_copies_on_its_terrain() {
        let asset = starters()
            .into_iter()
            .find(|asset| asset.name == "Island Hamlet")
            .unwrap();
        assert!(asset.matches("environment", Filter::default(), false));
        let mut doc = Session::new();
        doc.open_library_copy(&asset.name, &asset.source.bytes().unwrap())
            .unwrap();
        let names: Vec<_> = doc.objects.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(&names[..3], ["Island", "Pine", "Cottage"]);
        // The templates are hidden; their copies are shown and linked.
        assert!(doc.objects[1].hidden && doc.objects[2].hidden);
        let pines = doc
            .objects
            .iter()
            .filter(|o| o.name.starts_with("Pine") && !o.hidden)
            .count();
        let cottages = doc
            .objects
            .iter()
            .filter(|o| o.name.starts_with("Cottage") && !o.hidden)
            .count();
        assert!(pines >= 15, "{pines} pines");
        assert_eq!(cottages, 1);
        assert!(
            doc.objects[3..].iter().all(|o| o.link.is_some()),
            "every copy is linked"
        );
        // The cottage keeps its script, so it stays editable.
        assert!(!doc.objects[2].script.params.is_empty());
        // A copy's base stands one cell above the terrain top under it,
        // never on sand, water, or the road.
        let columns = doc.surface_columns(0);
        for o in doc.objects[3..].iter() {
            let t = o.translation;
            let xs = o.cells.keys().map(|c| c.0 + t.0);
            let ys = o.cells.keys().map(|c| c.1 + t.1);
            let (x0, x1) = (xs.clone().min().unwrap(), xs.max().unwrap());
            let (y0, y1) = (ys.clone().min().unwrap(), ys.max().unwrap());
            let z = o.cells.keys().map(|c| c.2 + t.2).min().unwrap();
            let base = ((x0 + x1).div_euclid(2), (y0 + y1).div_euclid(2));
            let &(top, slot) = columns.get(&base).expect("over the island");
            assert!(![22, 24, 25].contains(&slot), "{} on slot {slot}", o.name);
            assert_eq!(z, top + 1, "{} at {base:?}", o.name);
        }
    }

    #[test]
    fn a_scene_recipe_calls_only_building_tools() {
        let mut doc = Session::new();
        let err = run_scene(
            &mut doc,
            r#"{"steps": [{"tool": "export_mesh", "arguments": {"path": "/tmp/x.glb"}}]}"#,
            std::time::Duration::from_secs(5),
        )
        .unwrap_err();
        assert!(err.contains("export_mesh"), "{err}");
        let err = run_scene(
            &mut doc,
            r#"{"steps": [{"tool": "set_script", "arguments": {"source": "@Nothing"}}]}"#,
            std::time::Duration::from_secs(5),
        )
        .unwrap_err();
        assert!(err.contains("Nothing"), "{err}");
    }

    #[test]
    fn scripted_starters_retain_parameters_in_copies() {
        let assets = starters();
        let templates: Vec<_> = assets
            .iter()
            .filter(|asset| asset.matches("rhai", Filter::default(), false))
            .collect();
        assert_eq!(templates.len(), 14);
        for asset in templates.into_iter().take(2) {
            let mut doc = Session::new();
            doc.open_library_copy(&asset.name, &asset.source.bytes().unwrap())
                .unwrap();
            assert!(!doc.objects[0].script.params.is_empty());
            assert!(!doc.objects[0].cells.is_empty());
            let before = doc.objects[0].cells.len();
            doc.write_script_float(0, "radius", 3.0);
            doc.regenerate_script(0).unwrap();
            assert_ne!(before, doc.objects[0].cells.len());
        }
    }

    #[test]
    fn library_copies_are_unsaved_and_preserve_sources() {
        let dir = tempfile::tempdir().unwrap();
        let mut doc = Session::new();
        let file = dir.path().join("old.vox");
        doc.path = Some(file.clone());
        assert!(doc.open_library_copy("bad", b"bad").is_err());
        assert_eq!(doc.path, Some(file));
        doc.open_library_copy("Frog", &Source::Frog.bytes().unwrap())
            .unwrap();
        assert_eq!(doc.objects.len(), 15);
        assert!(doc.path.is_none() && doc.has_unsaved_changes());
        assert!(!doc.can_undo());
        assert!(save_copy(&doc, dir.path(), "../escape").is_err());
        save_copy(&doc, dir.path(), "Frog").unwrap();
        assert!(doc.path.is_none() && doc.has_unsaved_changes());
        let original = fs::read(dir.path().join("Frog.vox")).unwrap();
        doc.new_document();
        assert!(save_copy(&doc, dir.path(), "Frog").is_err());
        let list = files(dir.path(), "My models", true).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].source.bytes().unwrap(), original);
    }

    #[test]
    fn library_insert_is_one_reversible_palette_safe_edit() {
        let mut doc = Session::new();
        let before = doc.snapshot();
        let edge = doc.world_bounds().unwrap().1 .0;
        let data = Source::Frog.bytes().unwrap();
        doc.insert_voxels("Frog", &data, None).unwrap();
        assert!(doc.objects.len() > 2);
        for slot in before.objects[0].cells.values() {
            assert_eq!(doc.palette[*slot as usize], before.palette[*slot as usize]);
        }
        for obj in &doc.objects[1..] {
            assert!(obj.cells.keys().all(|c| c.0 + obj.translation.0 > edge));
            assert!(obj.bone.is_none() && obj.file.is_none());
        }
        let after = doc.snapshot();
        let mut loaded = Session::new();
        loaded.import_bytes(&doc.vox_bytes().unwrap()).unwrap();
        assert_eq!(loaded.objects.len(), doc.objects.len());
        doc.undo();
        assert!(doc.snapshot() == before);
        doc.redo();
        assert!(doc.snapshot() == after);
    }

    #[test]
    fn library_rejects_palette_overflow_without_partial_changes() {
        let mut doc = Session::new();
        doc.objects[0].cells = (1..=255).map(|n| ((n, 0, 0), n as u8)).collect();
        doc.palette = [[0; 4]; 256];
        let before = doc.snapshot();
        assert!(doc
            .insert_voxels("Frog", &Source::Frog.bytes().unwrap(), None)
            .unwrap_err()
            .contains("palette"));
        assert!(before == doc.snapshot() && !doc.can_undo());
    }

    #[test]
    fn library_catalog_filters_and_confines_paths() {
        let dir = tempfile::tempdir().unwrap();
        let model = dir.path().join("asset-0001");
        fs::create_dir(&model).unwrap();
        fs::write(model.join("model.vox"), Source::Frog.bytes().unwrap()).unwrap();
        fs::write(model.join("report.json"), r#"{"objects":[{"name":"jaw"}]}"#).unwrap();
        let manifest = dir.path().join("library.json");
        fs::write(&manifest,r#"[{"name":"Frog","folder":"asset-0001","category":"Animals","findings":["Review the eyes"],"triangles":12}]"#).unwrap();
        let assets = catalog(dir.path()).unwrap();
        let review = Filter {
            review: true,
            ..Filter::default()
        };
        assert!(assets[0].matches("ANIMALS jaw", review, false));
        assert!(!assets[0].matches("rock", Filter::default(), false));
        assert_eq!(assets[0].triangles, Some(12));
        fs::write(manifest, r#"[{"name":"Bad","folder":".."}]"#).unwrap();
        assert!(catalog(dir.path()).is_err());
    }

    fn with_home(dir: &Path) {
        TEST_HOME.with(|home| *home.borrow_mut() = Some(dir.to_path_buf()));
    }

    fn variation_bytes(radius: f32, seed: i32) -> Vec<u8> {
        let text = include_str!("../../../tests/fixtures/examples/lily_pad.rhai");
        let mut doc = Session::new();
        doc.replace_empty();
        doc.objects[0].name = "Lily Pad".into();
        doc.set_script(0, text).unwrap();
        doc.write_script_float(0, "radius", radius);
        doc.write_script_int(0, "seed", seed);
        doc.regenerate_script(0).unwrap();
        doc.vox_bytes().unwrap()
    }

    #[test]
    fn saved_variations_are_parametric_templates_only_in_my_models() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = variation_bytes(5.0, 42);
        save_bytes(dir.path(), " Lily big ", &bytes).unwrap();
        fs::write(dir.path().join("Plain.vox"), Source::Frog.bytes().unwrap()).unwrap();
        // Duplicate names, in any case, and paths are refused; the file stays.
        for name in ["Lily big", "LILY BIG", "../Lily", ""] {
            assert!(save_bytes(dir.path(), name, b"other").is_err(), "{name}");
        }
        assert_eq!(fs::read(dir.path().join("Lily big.vox")).unwrap(), bytes);

        let mine = files(dir.path(), "My models", true).unwrap();
        let names: Vec<_> = mine
            .iter()
            .map(|a| (a.name.as_str(), a.parametric))
            .collect();
        assert_eq!(names, [("Lily big", true), ("Plain", false)]);
        let parametric = Filter {
            parametric: true,
            ..Filter::default()
        };
        assert!(mine[0].matches("procedural lily", parametric, false));
        assert!(!mine[1].matches("", parametric, false));
        // An external folder is never offered as a template.
        let folder = files(dir.path(), "Folder", false).unwrap();
        assert!(folder.iter().all(|a| !a.parametric));

        // Reopened after a restart, the template reruns to the same model.
        let mut reopened = Session::new();
        reopened
            .open_library_copy("Lily big", &mine[0].source.bytes().unwrap())
            .unwrap();
        let cells = reopened.objects[0].cells.clone();
        reopened.regenerate_script(0).unwrap();
        assert_eq!(reopened.objects[0].cells, cells);
        let mut fresh = Session::new();
        fresh.import_bytes(&variation_bytes(5.0, 42)).unwrap();
        assert_eq!(fresh.objects[0].cells, cells);
    }

    #[test]
    fn favorites_persist_filter_and_survive_missing_files() {
        let dir = tempfile::tempdir().unwrap();
        with_home(dir.path());
        fs::write(dir.path().join("Gone.vox"), Source::Frog.bytes().unwrap()).unwrap();
        let mut library = Library::default();
        let mut doc = Session::new();
        let mut mobile = crate::mobile::MobileUi::default();
        let ctx = egui::Context::default();
        ctx.run_ui(egui::RawInput::default(), |ui| {
            library.show(ui, &mut doc, &mut mobile)
        })
        .textures_delta
        .clear();
        let gone = library.find("Gone");
        let frog = library.find("Frog");
        library.favorite(frog, &mut doc, &mut mobile);
        library.favorite(gone, &mut doc, &mut mobile);
        library.favorite(gone, &mut doc, &mut mobile);
        assert_eq!(
            load_favorites(dir.path()).into_iter().collect::<Vec<_>>(),
            ["Starter/Frog"]
        );
        let favorites = Filter {
            favorites: true,
            ..Filter::default()
        };
        assert_eq!(library.visible(favorites), ["Frog"]);

        // A model removed behind the library's back reports an error and
        // leaves the scene alone.
        fs::write(dir.path().join("Gone.vox"), b"").unwrap();
        fs::remove_file(dir.path().join("Gone.vox")).unwrap();
        let before = doc.snapshot();
        assert!(library.open(gone, &mut doc, &mut mobile).is_err());
        assert!(doc.snapshot() == before && !doc.can_undo());

        // A fresh library reads the favorites back.
        let mut again = Library::default();
        ctx.run_ui(egui::RawInput::default(), |ui| {
            again.show(ui, &mut doc, &mut mobile)
        })
        .textures_delta
        .clear();
        assert_eq!(again.visible(favorites), ["Frog"]);
        assert!(again.find_opt("Gone").is_none());
    }

    /// Cells of a starter script run with its defaults and the given values.
    fn starter_cells(name: &str, values: &[(&str, i32)]) -> Vec<((i32, i32, i32), u8)> {
        let Source::Script(_, text) = starters()
            .into_iter()
            .find(|a| a.name == name)
            .unwrap()
            .source
        else {
            panic!("{name} is not scripted")
        };
        let mut doc = Session::new();
        doc.replace_empty();
        doc.set_script(0, text).unwrap();
        for (param, value) in values {
            assert!(
                doc.objects[0]
                    .script
                    .params
                    .iter()
                    .any(|p| p.name == *param),
                "{name}: {param}"
            );
            doc.write_script_int(0, param, *value);
        }
        doc.regenerate_script(0).unwrap();
        let mut cells: Vec<_> = doc
            .objects
            .iter()
            .flat_map(|o| {
                let t = o.translation;
                o.cells
                    .iter()
                    .map(move |(c, s)| ((c.0 + t.0, c.1 + t.1, c.2 + t.2), *s))
            })
            .collect();
        cells.sort();
        cells
    }

    #[test]
    fn collection_starters_are_deterministic_and_vary_usefully() {
        // Trees, rocks and buildings: the same settings give the same cells,
        // and another seed (or size, for the seedless cottage) changes a
        // real share of them.
        for (name, change) in [
            ("Clustered Tree", ("seed", 11)),
            ("Faceted Boulder", ("seed", 11)),
            ("Plank Dock", ("seed", 11)),
            ("Gabled Cottage", ("width", 23)),
            ("Pine Grove", ("seed", 11)),
            ("Fallen Tree", ("seed", 11)),
            ("Speckled Pebble", ("seed", 11)),
            ("Fluted Column", ("side", 16)),
            ("Stone Well", ("diameter", 17)),
            ("Oak Barrel", ("height", 24)),
            ("Picket Fence", ("seed", 11)),
        ] {
            let first = starter_cells(name, &[]);
            assert!(first.len() > 100, "{name}: {} cells", first.len());
            assert_eq!(
                first,
                starter_cells(name, &[]),
                "{name} is not deterministic"
            );
            let other = starter_cells(name, &[change]);
            let a: std::collections::HashSet<_> = first.iter().collect();
            let b: std::collections::HashSet<_> = other.iter().collect();
            let changed = a.symmetric_difference(&b).count();
            assert!(
                changed * 20 > first.len(),
                "{name}: only {changed} of {} cells change",
                first.len()
            );
        }
        let names: Vec<_> = starters().into_iter().map(|a| a.name).collect();
        for kept in ["Frog", "Alpine", "Porcini", "Lily Pad", "Hollow Log"] {
            assert!(names.iter().any(|n| n == kept), "{kept}");
        }
    }

    #[test]
    fn the_scene_kit_is_searchable_by_kind() {
        let all = starters();
        let find = |query: &str| -> Vec<String> {
            all.iter()
                .filter(|a| a.matches(query, Filter::default(), false))
                .map(|a| a.name.clone())
                .collect()
        };
        for name in ["Pine Grove", "Sedge Tuft", "Fallen Tree"] {
            assert!(find("vegetation").contains(&name.to_string()), "{name}");
        }
        assert!(find("building").contains(&"Fluted Column".to_string()));
        assert!(find("prop").contains(&"Speckled Pebble".to_string()));
        for name in ["Stone Well", "Picket Fence"] {
            assert!(find("building").contains(&name.to_string()), "{name}");
        }
        assert!(find("prop").contains(&"Oak Barrel".to_string()));
    }

    #[test]
    fn column_caps_dense_flutes_at_the_spacing_limit() {
        for round in [0, 1] {
            let generate = |count| {
                starter_cells(
                    "Fluted Column",
                    &[("side", 6), ("round", round), ("flutes", count)],
                )
            };
            let capped = generate(64);
            assert!(!capped.is_empty());
            assert_eq!(capped, generate(10));
        }
    }

    #[test]
    fn the_pine_grove_is_one_template_placed_from_its_seed() {
        let Source::Script(_, text) = starters()
            .into_iter()
            .find(|a| a.name == "Pine Grove")
            .unwrap()
            .source
        else {
            panic!("Pine Grove is not scripted")
        };
        let grove_at = |seed: i32, origin| {
            let mut doc = Session::new();
            doc.replace_empty();
            doc.set_script(0, text).unwrap();
            doc.objects[0].translation = origin;
            doc.write_script_int(0, "seed", seed);
            doc.regenerate_script(0).unwrap();
            doc
        };
        let grove = |seed| grove_at(seed, (0, 0, 0));
        let mut doc = grove(7);
        let moved = grove_at(7, (100, -90, 20));
        assert_eq!(moved.objects.len(), doc.objects.len());
        for (base, shifted) in doc.objects.iter().zip(&moved.objects) {
            let (x, y, z) = base.translation;
            assert_eq!(shifted.translation, (x + 100, y - 90, z + 20));
        }
        // The default six copies, all linked to the first tree.
        assert_eq!(doc.objects.len(), 7);
        let id = doc.objects[0].link.as_ref().unwrap().template.id.clone();
        assert!(doc
            .objects
            .iter()
            .all(|o| o.link.as_ref().is_some_and(|l| l.template.id == id)));
        let spots: Vec<_> = doc.objects.iter().map(|o| o.translation).collect();
        for (i, a) in spots.iter().enumerate() {
            for b in &spots[i + 1..] {
                let (dx, dy) = (a.0 - b.0, a.1 - b.1);
                assert!(dx * dx + dy * dy >= 14 * 14, "{a:?} {b:?}");
            }
        }
        // The same seed places the same grove; another seed another one.
        let again: Vec<_> = grove(7).objects.iter().map(|o| o.translation).collect();
        assert_eq!(spots, again);
        let other: Vec<_> = grove(8).objects.iter().map(|o| o.translation).collect();
        assert_ne!(spots, other);
        // A rerun with a new height reshapes every tree and places none.
        let before = doc.objects[3].cells.len();
        doc.write_script_int(0, "height", 40);
        doc.regenerate_script(0).unwrap();
        assert_eq!(doc.objects.len(), 7);
        assert!(doc.objects[3].cells.len() > before);
        assert_eq!(doc.objects[3].cells.len(), doc.objects[0].cells.len());
    }

    /// MCP `list_library` and `insert_library`: a parametric model built
    /// with its parameters, its bottom centre on `at`, the scene's colours
    /// kept, one undo step.
    #[test]
    fn mcp_lists_and_inserts_library_models() {
        use serde_json::json;
        let list = crate::remote::apply(&mut Session::new(), "library.list", &json!({})).unwrap();
        let barrel = list["models"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["name"] == "Oak Barrel")
            .unwrap();
        assert_eq!(barrel["parametric"], true);
        assert_eq!(barrel["params"][0]["name"], "height");
        assert_eq!(barrel["params"][0]["value"], 16);
        let mut doc = Session::new();
        doc.replace_empty();
        doc.palette[1] = [1, 2, 3, 255];
        doc.objects[0].cells.insert((0, 0, 0), 1);
        let before = doc.snapshot();
        let reply = crate::remote::apply(
            &mut doc,
            "library.insert",
            &json!({"name": "oak barrel", "params": {"height": 8, "radius": 3}, "at": [20, 5, 1]}),
        )
        .unwrap();
        assert_eq!(reply["model"], "Oak Barrel");
        let object = &reply["objects"][0];
        assert_eq!(object["name"], "Oak Barrel");
        assert_eq!(object["min"][2], 1);
        assert_eq!(object["max"][2], 8);
        let centre = |axis: usize| {
            (object["min"][axis].as_i64().unwrap() + object["max"][axis].as_i64().unwrap())
                .div_euclid(2)
        };
        assert_eq!((centre(0), centre(1)), (20, 5));
        assert_eq!(reply["sceneVoxels"], 1 + object["voxels"].as_u64().unwrap());
        // The scene's slot 1 keeps its colour.
        assert_eq!(doc.palette[1], [1, 2, 3, 255]);
        // A short narrow barrel is mostly oak: two hoops and no end rim.
        let cells = &doc.objects[object["index"].as_u64().unwrap() as usize].cells;
        let iron = doc
            .palette
            .iter()
            .position(|c| c[..3] == [62, 62, 66])
            .unwrap() as u8;
        let rows: std::collections::BTreeSet<i32> = cells
            .iter()
            .filter(|(_, &slot)| slot == iron)
            .map(|(c, _)| c.2)
            .collect();
        assert_eq!(rows.len(), 2, "{rows:?}");
        doc.undo();
        assert!(doc.snapshot() == before);
        let unknown = crate::remote::apply(&mut doc, "library.insert", &json!({"name": "Castle"}))
            .unwrap_err();
        assert!(unknown.contains("list_library lists them"), "{unknown}");
        let fixed = crate::remote::apply(
            &mut doc,
            "library.insert",
            &json!({"name": "Frog", "params": {"seed": 2}}),
        )
        .unwrap_err();
        assert_eq!(fixed, "Frog has no parameters");
        let range = crate::remote::apply(
            &mut doc,
            "library.insert",
            &json!({"name": "Oak Barrel", "params": {"height": 99}}),
        )
        .unwrap_err();
        assert!(range.contains("99 is out of range 6..=40"), "{range}");
    }

    /// `insert_library` `dryRun`: the same box and size as the insert, and
    /// the document unchanged; in a script it answers at once and needs `at`.
    #[test]
    fn a_dry_run_reports_the_box_and_changes_nothing() {
        use serde_json::json;
        let mut doc = Session::new();
        doc.replace_empty();
        doc.objects[0].cells.insert((0, 0, 0), 1);
        let before = doc.snapshot();
        let args =
            json!({"name": "Oak Barrel", "params": {"height": 8, "radius": 3}, "at": [20, 5, 1]});
        let mut dry = args.clone();
        dry["dryRun"] = json!(true);
        let planned = crate::remote::apply(&mut doc, "library.insert", &dry).unwrap();
        assert_eq!(planned["dryRun"], true);
        assert_eq!(planned["sceneVoxels"], 1);
        assert!(doc.snapshot() == before);
        assert!(!doc.can_undo());
        let done = crate::remote::apply(&mut doc, "library.insert", &args).unwrap();
        for key in ["min", "max", "size", "voxels"] {
            assert_eq!(planned["objects"][0][key], done["objects"][0][key], "{key}");
        }
        assert_eq!(done["objects"][0]["size"][2], 8);
        // Without at, the dry run lands right of the scene, as the insert.
        let planned = crate::remote::apply(
            &mut doc,
            "library.insert",
            &json!({"name": "Frog", "dryRun": true}),
        )
        .unwrap();
        let done =
            crate::remote::apply(&mut doc, "library.insert", &json!({"name": "Frog"})).unwrap();
        assert_eq!(planned["objects"][0]["min"], done["objects"][0]["min"]);

        let mut script = Session::new();
        script.replace_empty();
        script
            .set_script(
                0,
                r#"fill_box(0, 0, 0, 1, 1, 1, 1);
let plan = insert_library("Oak Barrel", #{ params: #{ height: 8, radius: 3 }, at: [0, 0, 0], dryRun: true });
if plan.objects[0].size[2] != 8 { throw "size: " + plan; }"#,
            )
            .unwrap();
        script.regenerate_script(0).unwrap();
        assert_eq!(script.objects.len(), 1);
        let err = script
            .set_script(0, r#"insert_library("Frog", #{ dryRun: true });"#)
            .and_then(|_| script.regenerate_script(0).map(|_| ()))
            .unwrap_err();
        assert!(err.contains("needs at"), "{err}");
    }

    /// Rhai `list_library()` and `insert_library()`: the insert lands as new
    /// objects once the script has run.
    #[test]
    fn a_script_lists_and_inserts_library_models() {
        let mut doc = Session::new();
        doc.replace_empty();
        doc.set_script(
            0,
            r#"fill_box(0, 0, 0, 2, 2, 0, 1);
let models = list_library();
let found = false;
for m in models { if m.name == "Oak Barrel" { found = true; } }
if models.len() < 10 || !found { throw "list: " + models; }
let barrel = list_library("oak barrel");
if barrel.params[0].name != "height" { throw "params: " + barrel.params; }
insert_library("Oak Barrel", #{ params: #{ height: 8, radius: 3 }, at: [20, 0, 1] });"#,
        )
        .unwrap();
        doc.regenerate_script(0).unwrap();
        let barrel = doc
            .objects
            .iter()
            .position(|o| o.name == "Oak Barrel")
            .expect("the barrel was inserted");
        let (low, high) = doc.objects_bounds([barrel]).unwrap();
        assert_eq!((low.2, high.2), (1, 8));
        assert_eq!((low.0 + high.0).div_euclid(2), 20);
        assert_eq!(doc.objects[0].cells.len(), 9);
    }

    /// Every starter as it opens: no stray voxels and no enclosed pockets,
    /// which `check_model` would report and export as hidden faces.
    #[test]
    fn starters_have_no_stray_voxels_or_pockets() {
        use crate::state::check::Repair;
        for asset in starters() {
            let bytes = asset.bytes().unwrap();
            let mut doc = Session::new();
            doc.open_library_copy(&asset.name, &bytes).unwrap();
            let report =
                crate::remote::apply(&mut doc, "model.check", &serde_json::json!({})).unwrap();
            for finding in report["findings"].as_array().unwrap() {
                for repair in [Repair::RemoveStray, Repair::FillPockets] {
                    assert!(
                        !finding["repairs"]
                            .as_array()
                            .unwrap()
                            .contains(&repair.name().into()),
                        "{}: {}",
                        asset.name,
                        finding["text"]
                    );
                }
            }
        }
    }

    /// The parameter table of `docs/asset-library.md`, built from what each
    /// parametric starter declares when it runs with its defaults.
    fn parameter_table() -> String {
        let mut table =
            String::from("| Model | Parameter | Default | Range |\n| --- | --- | --- | --- |\n");
        for asset in starters() {
            let Source::Script(name, text) = asset.source else {
                continue;
            };
            let mut doc = Session::new();
            doc.replace_empty();
            doc.set_script(0, text).unwrap();
            for param in &doc.objects[0].script.params {
                let (value, range) = match &param.value {
                    crate::script::ParamValue::Int { value, min, max } => {
                        (value.to_string(), format!("{min} to {max}"))
                    }
                    crate::script::ParamValue::Float { value, min, max } => {
                        (format!("{value:?}"), format!("{min:?} to {max:?}"))
                    }
                    crate::script::ParamValue::Bool(value) => {
                        (value.to_string(), "on or off".into())
                    }
                    crate::script::ParamValue::Color(rgb) => (
                        format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]),
                        "any colour".into(),
                    ),
                    crate::script::ParamValue::Floats {
                        values,
                        width,
                        min,
                        max,
                        max_len,
                    } => (
                        format!("{} entries", values.len() / (*width).max(1) as usize),
                        format!("{min:?} to {max:?}, at most {max_len}"),
                    ),
                };
                table.push_str(&format!(
                    "| {name} | `{}` | {value} | {range} |\n",
                    param.name
                ));
            }
        }
        table
    }

    #[test]
    fn the_asset_library_docs_list_every_starter_parameter_and_range() {
        let docs = include_str!("../../../docs/asset-library.md");
        let table = parameter_table();
        assert!(
            docs.contains(&table),
            "docs/asset-library.md must contain this table:\n\n{table}"
        );
    }
}
