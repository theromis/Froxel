//! Export profiles: a named set of `export_mesh` options and a mesh budget,
//! reused across documents and machines. Froxel ships `desktop`, `mobile`,
//! and `web`; any other profile is a JSON file (the Export section's Save
//! profile… writes one):
//!
//! ```json
//! {"name": "godot-mobile",
//!  "options": {"merge": true, "colorAtlas": true, "aoStrength": 0.4},
//!  "budget": {"triangles": 8000, "bytes": 800000, "texture": 1024, "strict": true}}
//! ```
//!
//! Arguments given beside a profile win over its options. A budget is
//! checked against the written glb: its triangles, its size in bytes, and
//! its largest texture side. Over budget, the reply says by how much; a
//! strict budget refuses the export and leaves the previous file in place.

use std::path::Path;

use serde_json::{json, Map, Value};

/// The export options a profile may set: `export_mesh`'s, without `path`.
pub const OPTION_KEYS: [&str; 18] = [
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
    "bevel",
    "bevelMode",
    "faceUv",
    "faceUvSeed",
    "faceUvSteps",
    "lod",
    "lodFill",
];

/// Limits on a written glb. `None` is no limit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Budget {
    pub triangles: Option<u64>,
    pub bytes: Option<u64>,
    /// The largest side of any texture, in pixels.
    pub texture: Option<u64>,
    /// Refuse an export over budget instead of reporting it.
    pub strict: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub name: String,
    pub options: Map<String, Value>,
    pub budget: Option<Budget>,
}

/// The built-in profiles, by name, with a line on what each is for.
pub const BUILTIN: [(&str, &str); 3] = [
    (
        "desktop",
        tr_mark!("Merged faces in a colour atlas with baked occlusion, no budget"),
    ),
    (
        "mobile",
        tr_mark!("As desktop, within 10000 triangles, 1 MB, and 1024-pixel textures"),
    ),
    (
        "web",
        tr_mark!("As desktop, within 50000 triangles, 4 MB, and 2048-pixel textures"),
    ),
];

impl Profile {
    pub fn builtin(name: &str) -> Option<Profile> {
        let options = json!({
            "merge": true,
            "colorAtlas": true,
            "aoStrength": 0.4,
            "aoRadius": 2,
        });
        let budget = match name {
            "desktop" => None,
            "mobile" => Some(Budget {
                triangles: Some(10_000),
                bytes: Some(1_000_000),
                texture: Some(1024),
                strict: false,
            }),
            "web" => Some(Budget {
                triangles: Some(50_000),
                bytes: Some(4_000_000),
                texture: Some(2048),
                strict: false,
            }),
            _ => return None,
        };
        Some(Profile {
            name: name.to_string(),
            options: options.as_object().cloned().unwrap_or_default(),
            budget,
        })
    }

    /// A built-in name, or a path to a profile `.json` file.
    pub fn named(name: &str) -> Result<Profile, String> {
        if let Some(profile) = Profile::builtin(name) {
            return Ok(profile);
        }
        if !name.ends_with(".json") {
            let names: Vec<&str> = BUILTIN.iter().map(|(name, _)| *name).collect();
            return Err(format!(
                "profile must be {} or a path to a profile .json file",
                names.join(", ")
            ));
        }
        let path = Path::new(name);
        let name = crate::paths::shown(path);
        let text = crate::fs::read_to_string(path).map_err(|e| format!("{name}: {e}"))?;
        let value: Value = serde_json::from_str(&text).map_err(|e| format!("{name}: {e}"))?;
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        Profile::from_json(&value, &stem).map_err(|e| format!("{name}: {e}"))
    }

    pub fn from_json(value: &Value, fallback_name: &str) -> Result<Profile, String> {
        let map = value.as_object().ok_or("a profile is a JSON object")?;
        for key in map.keys() {
            if !["name", "options", "budget"].contains(&key.as_str()) {
                return Err(format!("unknown profile key `{key}`"));
            }
        }
        let name = match map.get("name") {
            None => fallback_name.to_string(),
            Some(Value::String(name)) => name.clone(),
            Some(_) => return Err("name must be a string".into()),
        };
        let options = match map.get("options") {
            None => Map::new(),
            Some(Value::Object(options)) => options.clone(),
            Some(_) => return Err("options must be an object".into()),
        };
        for key in options.keys() {
            if !OPTION_KEYS.contains(&key.as_str()) {
                return Err(format!(
                    "unknown export option `{key}`; a profile sets {}",
                    OPTION_KEYS.join(", ")
                ));
            }
        }
        let budget = match map.get("budget") {
            None | Some(Value::Null) => None,
            Some(value) => Some(Budget::from_json(value)?),
        };
        Ok(Profile {
            name,
            options,
            budget,
        })
    }

    pub fn to_json(&self) -> Value {
        let mut out = json!({"name": self.name, "options": self.options});
        if let Some(budget) = &self.budget {
            out["budget"] = budget.to_json();
        }
        out
    }

    /// `params` over the profile's options: what the caller gave wins.
    pub fn apply(&self, params: &Value) -> Value {
        let mut merged = Value::Object(self.options.clone());
        if let Some(given) = params.as_object() {
            for (key, value) in given {
                if key != "profile" && !value.is_null() {
                    merged[key] = value.clone();
                }
            }
        }
        merged
    }
}

impl Budget {
    pub fn from_json(value: &Value) -> Result<Budget, String> {
        let map = value.as_object().ok_or("budget is an object")?;
        let limit = |key: &str| -> Result<Option<u64>, String> {
            match map.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(value) => value
                    .as_u64()
                    .filter(|n| *n > 0)
                    .map(Some)
                    .ok_or_else(|| format!("budget {key} must be a whole number above 0")),
            }
        };
        for key in map.keys() {
            if !["triangles", "bytes", "texture", "strict"].contains(&key.as_str()) {
                return Err(format!("unknown budget key `{key}`"));
            }
        }
        Ok(Budget {
            triangles: limit("triangles")?,
            bytes: limit("bytes")?,
            texture: limit("texture")?,
            strict: match map.get("strict") {
                None | Some(Value::Null) => false,
                Some(Value::Bool(strict)) => *strict,
                Some(_) => return Err("budget strict must be true or false".into()),
            },
        })
    }

    pub fn to_json(&self) -> Value {
        let mut out = json!({});
        if let Some(n) = self.triangles {
            out["triangles"] = json!(n);
        }
        if let Some(n) = self.bytes {
            out["bytes"] = json!(n);
        }
        if let Some(n) = self.texture {
            out["texture"] = json!(n);
        }
        if self.strict {
            out["strict"] = json!(true);
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.triangles.is_none() && self.bytes.is_none() && self.texture.is_none()
    }

    /// Each limit beside what the glb uses, `over` naming the ones passed.
    pub fn check(&self, glb: &[u8]) -> Result<Value, String> {
        let used = [
            (
                "triangles",
                self.triangles,
                super::glb_triangles(glb)? as u64,
            ),
            ("bytes", self.bytes, glb.len() as u64),
            ("texture", self.texture, texture_side(glb)?),
        ];
        let mut report = json!({"ok": true, "over": []});
        for (key, limit, used) in used {
            let Some(limit) = limit else {
                continue;
            };
            report[key] = json!({"limit": limit, "used": used});
            if used > limit {
                report["ok"] = json!(false);
                report["over"]
                    .as_array_mut()
                    .expect("over is a list")
                    .push(json!(key));
            }
        }
        Ok(report)
    }
}

/// A budget report as one line: "over budget: triangles 12000 of 10000".
pub fn summary(report: &Value) -> Option<String> {
    let over = report.get("over")?.as_array()?;
    if over.is_empty() {
        return None;
    }
    let parts: Vec<String> = over
        .iter()
        .filter_map(Value::as_str)
        .map(|key| {
            let (used, limit) = (&report[key]["used"], &report[key]["limit"]);
            match key {
                "triangles" => tr_fmt!("triangles {0} of {1}", used, limit),
                "bytes" => tr_fmt!("bytes {0} of {1}", used, limit),
                _ => tr_fmt!("texture {0} of {1}", used, limit),
            }
        })
        .collect();
    Some(tr_fmt!("over budget: {0}", parts.join(", ")))
}

/// The largest side of the glb's embedded PNG textures, 0 without any.
pub fn texture_side(glb: &[u8]) -> Result<u64, String> {
    let root = super::gltf_json(glb)?;
    let json_len = u32::from_le_bytes([glb[12], glb[13], glb[14], glb[15]]) as usize;
    let bin_start = 20 + json_len + 8;
    let views = root.get("bufferViews").and_then(Value::as_array);
    let mut side = 0;
    for image in root
        .get("images")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(view) = image
            .get("bufferView")
            .and_then(Value::as_u64)
            .and_then(|index| views?.get(index as usize))
        else {
            continue;
        };
        let offset = view.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
        let at = bin_start + offset;
        let Some(header) = glb.get(at..at + 24) else {
            return Err("a glb image lies outside its buffer".into());
        };
        if &header[..8] != b"\x89PNG\r\n\x1a\n" {
            continue;
        }
        let width = u32::from_be_bytes([header[16], header[17], header[18], header[19]]);
        let height = u32::from_be_bytes([header[20], header[21], header[22], header[23]]);
        side = side.max(u64::from(width.max(height)));
    }
    Ok(side)
}

#[cfg(test)]
#[path = "../../tests/export_profile.rs"]
mod tests;
