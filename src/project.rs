//! Projects: a `froxel-project.json` that lists the files a game takes from
//! Froxel, each as a recipe (a tool, a source `.vox`, and its arguments) with
//! every path relative to the project file, so the folder can move between
//! computers and rebuild there. Beside it, `froxel-project.state.json` keeps
//! a hash of each output's source, recipe, and file as last built; an output
//! is fresh while all three still match. MCP `project_status` and
//! `build_project`, the Project section.
//!
//! ```json
//! {"version": 1, "outputs": [
//!   {"name": "tree", "tool": "export_mesh", "source": "models/tree.vox",
//!    "args": {"path": "build/tree.glb", "profile": "mobile"}}
//! ]}
//! ```

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::state::Session;

pub const FILE_NAME: &str = "froxel-project.json";
pub const STATE_NAME: &str = "froxel-project.state.json";

/// The tools a project output may use: each opens its source and writes
/// the file at `path`.
pub const TOOLS: [&str; 6] = [
    "export_mesh",
    "export_tileset",
    "export_sprites",
    "export_sprite_animation",
    "render",
    "model_view",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    pub name: String,
    pub tool: String,
    /// The source `.vox`, relative to the project.
    pub source: String,
    /// The tool's arguments; `path` (and a `.json` `profile`) relative.
    pub args: Map<String, Value>,
}

#[derive(Clone, Debug)]
pub struct Project {
    /// The project file.
    pub file: PathBuf,
    pub outputs: Vec<Output>,
}

/// FNV-1a, 64 bits: the same on every computer and Rust version.
fn hash(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        h ^= u64::from(*byte);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// A relative path that stays inside the project, with `/` separators.
fn relative(text: &str, what: &str) -> Result<PathBuf, String> {
    let path = Path::new(text);
    if text.is_empty() || crate::fs::is_absolute(path) || text.contains('\\') {
        return Err(format!(
            "{what} `{text}` must be a path relative to the project file, with / between folders"
        ));
    }
    if path
        .components()
        .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return Err(format!(
            "{what} `{text}` must stay inside the project folder"
        ));
    }
    Ok(path.to_path_buf())
}

impl Project {
    /// The project file at `path`, or the `froxel-project.json` in the
    /// folder `path`.
    pub fn open(path: &Path) -> Result<Project, String> {
        let file = if crate::fs::is_dir(path) {
            path.join(FILE_NAME)
        } else {
            path.to_path_buf()
        };
        let text =
            crate::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let value: Value =
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))?;
        Project::from_json(&file, &value).map_err(|e| format!("{}: {e}", file.display()))
    }

    pub fn from_json(file: &Path, value: &Value) -> Result<Project, String> {
        let map = value.as_object().ok_or("a project is a JSON object")?;
        for key in map.keys() {
            if !["version", "outputs"].contains(&key.as_str()) {
                return Err(format!("unknown project key `{key}`"));
            }
        }
        if map.get("version").and_then(Value::as_u64) != Some(1) {
            return Err("version must be 1".into());
        }
        let list = map
            .get("outputs")
            .and_then(Value::as_array)
            .ok_or("outputs must be a list")?;
        let mut outputs: Vec<Output> = Vec::new();
        for (index, item) in list.iter().enumerate() {
            let at = |e: String| format!("outputs[{index}]: {e}");
            let item = item
                .as_object()
                .ok_or_else(|| at("an output is an object".into()))?;
            for key in item.keys() {
                if !["name", "tool", "source", "args"].contains(&key.as_str()) {
                    return Err(at(format!("unknown key `{key}`")));
                }
            }
            let text = |key: &str| -> Result<String, String> {
                item.get(key)
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .ok_or_else(|| at(format!("{key} must be a non-empty string")))
            };
            let output = Output {
                name: text("name")?,
                tool: text("tool")?,
                source: text("source")?,
                args: item
                    .get("args")
                    .and_then(Value::as_object)
                    .cloned()
                    .ok_or_else(|| at("args must be an object".into()))?,
            };
            if outputs.iter().any(|o| o.name == output.name) {
                return Err(at(format!("two outputs are named `{}`", output.name)));
            }
            if !TOOLS.contains(&output.tool.as_str()) {
                return Err(at(format!("tool must be one of {}", TOOLS.join(", "))));
            }
            relative(&output.source, "source").map_err(at)?;
            if !output.source.ends_with(".vox") {
                return Err(at("source must be a .vox file".into()));
            }
            let path = output
                .args
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| at("args.path is required".into()))?;
            relative(path, "args.path").map_err(at)?;
            if let Some(profile) = output.args.get("profile").and_then(Value::as_str) {
                if profile.ends_with(".json") {
                    relative(profile, "args.profile").map_err(at)?;
                }
            }
            if output.args.contains_key("input") || output.args.contains_key("source") {
                return Err(at("the source is the output's own `source`".into()));
            }
            outputs.push(output);
        }
        Ok(Project {
            file: file.to_path_buf(),
            outputs,
        })
    }

    pub fn root(&self) -> &Path {
        self.file.parent().unwrap_or(Path::new("."))
    }

    fn state_file(&self) -> PathBuf {
        self.root().join(STATE_NAME)
    }

    fn state(&self) -> Map<String, Value> {
        crate::fs::read_to_string(self.state_file())
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|v| v.get("outputs").and_then(Value::as_object).cloned())
            .unwrap_or_default()
    }

    /// The arguments with the project's relative paths made absolute.
    fn resolved(&self, output: &Output) -> Value {
        let mut args = Value::Object(output.args.clone());
        let root = self.root();
        let path = output.args["path"].as_str().unwrap_or_default();
        args["path"] = json!(root.join(path).to_string_lossy());
        if let Some(profile) = output.args.get("profile").and_then(Value::as_str) {
            if profile.ends_with(".json") {
                args["profile"] = json!(root.join(profile).to_string_lossy());
            }
        }
        args
    }

    /// The hashes an output is checked by: its source, its recipe (tool,
    /// source path, arguments, and a profile file's text), and its file.
    fn hashes(&self, output: &Output) -> BTreeMap<&'static str, Option<String>> {
        let root = self.root();
        let read = |rel: &str| crate::fs::read(root.join(rel)).ok();
        let mut recipe = format!(
            "{}\n{}\n{}",
            output.tool,
            output.source,
            Value::Object(output.args.clone())
        );
        if let Some(profile) = output.args.get("profile").and_then(Value::as_str) {
            if profile.ends_with(".json") {
                recipe.push('\n');
                recipe.push_str(&read(profile).map(|b| hash(&b)).unwrap_or_default());
            }
        }
        let path = output.args["path"].as_str().unwrap_or_default();
        BTreeMap::from([
            ("source", read(&output.source).map(|b| hash(&b))),
            ("recipe", Some(hash(recipe.as_bytes()))),
            ("output", read(path).map(|b| hash(&b))),
        ])
    }

    /// Each output's state: `fresh`, or `stale` with the reason.
    pub fn status(&self) -> Value {
        let state = self.state();
        let outputs: Vec<Value> = self
            .outputs
            .iter()
            .map(|output| {
                let now = self.hashes(output);
                let built = state.get(&output.name);
                let reason = if now["source"].is_none() {
                    Some(tr_mark!("the source is missing"))
                } else if built.is_none() {
                    Some(tr_mark!("never built"))
                } else if now["output"].is_none() {
                    Some(tr_mark!("the output is missing"))
                } else {
                    let was = |key: &str| built.and_then(|b| b.get(key)).and_then(Value::as_str);
                    if was("source") != now["source"].as_deref() {
                        Some(tr_mark!("the source changed"))
                    } else if was("recipe") != now["recipe"].as_deref() {
                        Some(tr_mark!("the recipe changed"))
                    } else if was("output") != now["output"].as_deref() {
                        Some(tr_mark!("the output was changed by hand"))
                    } else {
                        None
                    }
                };
                let mut entry = json!({
                    "name": output.name,
                    "tool": output.tool,
                    "source": output.source,
                    "path": output.args["path"],
                    "state": if reason.is_none() { "fresh" } else { "stale" },
                });
                if let Some(reason) = reason {
                    entry["reason"] = json!(reason);
                }
                entry
            })
            .collect();
        let stale = outputs.iter().filter(|o| o["state"] == "stale").count();
        json!({
            "project": self.file.to_string_lossy(),
            "outputs": outputs,
            "stale": stale,
        })
    }

    /// Build the stale outputs, or every one with `force`, limited to
    /// `only` when given. Each opens its source in a session of its own.
    /// The state file records what was built; a failed output keeps its
    /// previous record and file.
    pub fn build(&self, only: Option<&[String]>, force: bool) -> Result<Value, String> {
        if let Some(only) = only {
            for name in only {
                if !self.outputs.iter().any(|o| o.name == *name) {
                    return Err(format!("no output named `{name}`"));
                }
            }
        }
        let status = self.status();
        let mut state = self.state();
        let mut built = Vec::new();
        let mut failed = Vec::new();
        let mut skipped = 0;
        for (output, entry) in self
            .outputs
            .iter()
            .zip(status["outputs"].as_array().into_iter().flatten())
        {
            if only.is_some_and(|only| !only.contains(&output.name)) {
                continue;
            }
            if !force && entry["state"] == "fresh" {
                skipped += 1;
                continue;
            }
            match self.build_one(output) {
                Ok(()) => {
                    let now = self.hashes(output);
                    state.insert(output.name.clone(), json!(now));
                    built.push(json!(output.name));
                }
                Err(error) => failed.push(json!({"name": output.name, "error": error})),
            }
        }
        // Records of outputs no longer in the project go.
        state.retain(|name, _| self.outputs.iter().any(|o| o.name == *name));
        let text = serde_json::to_string_pretty(&json!({"version": 1, "outputs": state}))
            .map_err(|e| e.to_string())?;
        crate::state::storage::replace(&self.state_file(), format!("{text}\n").as_bytes())
            .map_err(|e| format!("{}: {e}", self.state_file().display()))?;
        Ok(json!({
            "project": self.file.to_string_lossy(),
            "built": built,
            "failed": failed,
            "fresh": skipped,
            "ok": failed.is_empty(),
        }))
    }

    fn build_one(&self, output: &Output) -> Result<(), String> {
        let source = self.root().join(&output.source);
        let mut session = Session::new();
        session.read_vox(&source, false)?;
        let args = self.resolved(output);
        let path = Path::new(args["path"].as_str().unwrap_or_default());
        crate::state::create_parent(path)?;
        let op = crate::ops::by_tool(&output.tool).ok_or("unknown tool")?;
        crate::remote::apply(&mut session, op.method, &args)?;
        Ok(())
    }
}

/// MCP `project_status`.
pub fn status_tool(params: &Value) -> Result<Value, String> {
    let path = params
        .get("project")
        .and_then(Value::as_str)
        .ok_or("project must be a froxel-project.json or its folder")?;
    Ok(Project::open(Path::new(path))?.status())
}

/// MCP `build_project`.
pub fn build_tool(params: &Value) -> Result<Value, String> {
    let path = params
        .get("project")
        .and_then(Value::as_str)
        .ok_or("project must be a froxel-project.json or its folder")?;
    let only: Option<Vec<String>> = match params.get("only") {
        None | Some(Value::Null) => None,
        Some(Value::Array(items)) => Some(
            items
                .iter()
                .map(|v| v.as_str().map(str::to_string))
                .collect::<Option<_>>()
                .ok_or("only must be a list of output names")?,
        ),
        Some(_) => return Err("only must be a list of output names".into()),
    };
    let force = params.get("all").and_then(Value::as_bool).unwrap_or(false);
    Project::open(Path::new(path))?.build(only.as_deref(), force)
}

#[cfg(test)]
#[path = "../tests/project.rs"]
mod tests;
