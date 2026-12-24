//! The Export section's profile and budget: apply a built-in or saved
//! profile to the export options, save the options as a profile file, and
//! the arguments the window's exports send (`export/profile.rs`).

use serde_json::Value;

use super::{dialog, Session};
use crate::export::profile::{Budget, Profile};
use crate::paths::shown;

impl Session {
    /// Set the Export section from `profile`: its options over the defaults,
    /// its level of detail, and its budget.
    pub fn apply_export_profile(&mut self, profile: &Profile) -> Result<(), String> {
        let params = Value::Object(profile.options.clone());
        self.export = crate::remote::mesh_options(&params)?;
        self.export_lod = crate::remote::lod_option(&params)?;
        self.export_lod_fill = crate::remote::lod_fill_option(&params)?;
        if let Some(bevel) = &self.export.bevel {
            self.bevel_mode = bevel.mode;
        }
        self.export_budget = profile.budget.clone();
        self.export_profile = Some(profile.name.clone());
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        self.status = tr_fmt!("Export profile {0}.", profile.name);
        Ok(())
    }

    /// The Export section as a profile named `name`.
    pub fn current_export_profile(&self, name: &str) -> Profile {
        let mut options = crate::remote::mesh_params(&self.export);
        if self.export_lod > 1 {
            options["lod"] = self.export_lod.into();
            options["lodFill"] = self.export_lod_fill.into();
        }
        Profile {
            name: name.to_string(),
            options: options.as_object().cloned().unwrap_or_default(),
            budget: self.export_budget.clone().filter(|b| !b.is_empty()),
        }
    }

    /// The arguments of an export from the window: the Export section's
    /// options, level of detail, and budget.
    pub fn export_params(&self) -> Value {
        let profile = self.current_export_profile("");
        let mut params = Value::Object(profile.options);
        if let Some(budget) = profile.budget {
            params["budget"] = budget.to_json();
        }
        params
    }

    pub fn save_export_profile_dialog(&mut self) {
        let name = self
            .export_profile
            .clone()
            .unwrap_or_else(|| "export".into());
        let Some(path) = dialog::pick_save(
            Some(tr_mark!("Save export profile")),
            "Froxel export profile",
            &["json"],
            &format!("{name}.json"),
        ) else {
            return;
        };
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or(name);
        let profile = self.current_export_profile(&stem);
        let text = serde_json::to_string_pretty(&profile.to_json()).unwrap_or_default();
        self.status = match super::storage::replace(&path, format!("{text}\n").as_bytes()) {
            Ok(()) => {
                self.export_profile = Some(stem);
                tr_fmt!("Saved export profile {0}.", shown(&path))
            }
            Err(e) => tr_fmt!("Could not write {0}: {1}", shown(&path), e),
        };
    }

    pub fn load_export_profile_dialog(&mut self) {
        let filter = tr_mark!("Froxel export profile");
        dialog::pick_open(self, filter, &["json"], |session, path| {
            let loaded = path
                .to_str()
                .ok_or_else(|| "the path is not UTF-8".to_string())
                .and_then(Profile::named)
                .and_then(|profile| session.apply_export_profile(&profile));
            if let Err(e) = loaded {
                session.status = e;
            }
        });
    }

    /// Turn the budget on with the mobile profile's limits, or off.
    pub fn toggle_export_budget(&mut self) {
        self.export_budget = match self.export_budget {
            Some(_) => None,
            None => Profile::builtin("mobile").and_then(|p| p.budget),
        };
    }

    /// Export Tileset…: every shown object as a tile with the Export
    /// section's options, budget, origin, and collision (MCP export_tileset).
    pub fn export_tileset_dialog(&mut self) {
        let Some(path) = dialog::pick_save(
            Some(tr_mark!(
                "Export tileset — a glb with a node per tile and a .tileset.json"
            )),
            "glTF",
            &["glb"],
            "tiles.glb",
        ) else {
            return;
        };
        let path = if path.extension().is_some() {
            path
        } else {
            path.with_extension("glb")
        };
        self.status = match self.export_tileset_to(&path) {
            Ok(message) => message,
            Err(e) => e,
        };
    }

    pub(crate) fn export_tileset_to(&mut self, path: &std::path::Path) -> Result<String, String> {
        let mut params = self.export_params();
        let atlas = params["colorAtlas"] == true;
        if let Some(map) = params.as_object_mut() {
            // A tileset is a mesh per tile; the colour atlas needs one mesh.
            map.remove("colorAtlas");
            for key in [
                "lod",
                "lodFill",
                "exportHidden",
                "splitObjects",
                "objectPivots",
                "faceUv",
                "faceUvSeed",
                "faceUvSteps",
            ] {
                map.remove(key);
            }
        }
        params["path"] = path.to_string_lossy().into_owned().into();
        params["origin"] = self.tileset_origin.into();
        params["collision"] = self.tileset_collision.into();
        let reply = crate::remote::apply(self, "mesh.export_tileset", &params)?;
        let tiles = reply["tiles"].as_array().map_or(0, Vec::len);
        let mut message = tr_fmt!(
            "Exported {0} tiles, {1} triangles, to {2}.",
            tiles,
            reply["triangles"],
            shown(path)
        );
        if atlas {
            message.push_str(tr_mark!(
                " The tiles use the palette texture: the colour atlas needs one mesh."
            ));
        }
        if let Some(over) = crate::export::profile::summary(&reply["budget"]) {
            message.push_str(&tr_fmt!(" The tileset is {0}.", over));
        }
        Ok(message)
    }

    pub fn export_budget_mut(&mut self) -> Option<&mut Budget> {
        self.export_budget.as_mut()
    }
}

#[cfg(test)]
#[path = "../../tests/export_profile_ui.rs"]
mod tests;
