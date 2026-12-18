//! The open project of the Project section (`project.rs`).

use std::path::PathBuf;

use serde_json::Value;

use super::{dialog, Session};
use crate::project::Project;

/// A project open in the window, with its last status.
pub struct ProjectView {
    pub file: PathBuf,
    pub status: Value,
}

impl Session {
    pub fn open_project_dialog(&mut self) {
        let Some(path) = dialog::pick_open(tr_mark!("Froxel project"), &["json"]) else {
            return;
        };
        self.open_project(&path);
    }

    pub fn open_project(&mut self, path: &std::path::Path) {
        match Project::open(path) {
            Ok(project) => {
                let status = project.status();
                self.status = format!(
                    "Project {}: {} outputs, {} stale.",
                    project.file.display(),
                    project.outputs.len(),
                    status["stale"]
                );
                self.project = Some(ProjectView {
                    file: project.file,
                    status,
                });
            }
            Err(e) => self.status = e,
        }
    }

    pub fn refresh_project(&mut self) {
        if let Some(file) = self.project.as_ref().map(|p| p.file.clone()) {
            self.open_project(&file);
        }
    }

    /// Build the stale outputs, or all of them.
    pub fn build_project(&mut self, all: bool) {
        let Some(file) = self.project.as_ref().map(|p| p.file.clone()) else {
            return;
        };
        let report = Project::open(&file).and_then(|project| project.build(None, all));
        self.refresh_project();
        self.status = match report {
            Ok(report) => {
                let built = report["built"].as_array().map_or(0, Vec::len);
                match report["failed"].as_array().and_then(|f| f.first()) {
                    None => format!("Built {built} outputs."),
                    Some(first) => format!(
                        "Built {built} outputs; {} failed: {}: {}",
                        report["failed"].as_array().map_or(0, Vec::len),
                        first["name"].as_str().unwrap_or_default(),
                        first["error"].as_str().unwrap_or_default()
                    ),
                }
            }
            Err(e) => e,
        };
    }
}
