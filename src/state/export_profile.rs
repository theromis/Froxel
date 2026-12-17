//! The Export section's profile and budget: apply a built-in or saved
//! profile to the export options, save the options as a profile file, and
//! the arguments the window's exports send (`export/profile.rs`).

use serde_json::Value;

use super::{dialog, Session};
use crate::export::profile::{Budget, Profile};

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
        self.status = format!("Export profile {}.", profile.name);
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
            Some("Save export profile"),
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
                format!("Saved export profile {}.", path.display())
            }
            Err(e) => format!("Could not write {}: {e}", path.display()),
        };
    }

    pub fn load_export_profile_dialog(&mut self) {
        let Some(path) = dialog::pick_open("Froxel export profile", &["json"]) else {
            return;
        };
        let loaded = path
            .to_str()
            .ok_or_else(|| "the path is not UTF-8".to_string())
            .and_then(Profile::named)
            .and_then(|profile| self.apply_export_profile(&profile));
        if let Err(e) = loaded {
            self.status = e;
        }
    }

    /// Turn the budget on with the mobile profile's limits, or off.
    pub fn toggle_export_budget(&mut self) {
        self.export_budget = match self.export_budget {
            Some(_) => None,
            None => Profile::builtin("mobile").and_then(|p| p.budget),
        };
    }

    pub fn export_budget_mut(&mut self) -> Option<&mut Budget> {
        self.export_budget.as_mut()
    }
}

#[cfg(test)]
#[path = "../../tests/export_profile_ui.rs"]
mod tests;
