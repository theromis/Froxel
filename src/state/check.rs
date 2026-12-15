//! The model check: empty, hidden and disconnected objects, found on a
//! background snapshot. Selecting a finding selects its object and picks
//! the cells outside its largest part, the same highlight as Marquee, so the
//! palette never changes. Any change to the checked objects makes the
//! findings stale until the next check.
use super::{Cell, Cells, EditorMode, Session, Volume};
use std::thread::JoinHandle;

/// How the check decides what is one part.
pub const CONTACT: &str =
    "Cells that share a face, an edge or a corner (26 neighbours) count as one part.";

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A visible object with no cells.
    Empty,
    /// Hidden objects are listed, not checked.
    Hidden,
    /// More than one part; `stray` is every cell outside the largest.
    Disconnected {
        parts: usize,
        stray: Vec<Cell>,
    },
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub object: usize,
    pub name: String,
    pub kind: Kind,
}

impl Finding {
    pub fn text(&self) -> String {
        let name = &self.name;
        match &self.kind {
            Kind::Empty => format!("{name} is empty."),
            Kind::Hidden => format!("{name} is hidden and was not checked."),
            Kind::Disconnected { parts, stray } => format!(
                "{name}: {parts} disconnected parts, voxels outside the largest: {}.",
                stray.len()
            ),
            Kind::Failed(error) => format!("{name} could not be checked: {error}"),
        }
    }
}

/// Find the problems of `objects`: (index, name, hidden, cells).
pub fn check(objects: Vec<(usize, String, bool, Cells)>) -> Vec<Finding> {
    use crate::tools::{components, ComponentOp, ComponentSpec};
    let spec = ComponentSpec {
        op: ComponentOp::KeepLargest { keep: 1 },
        connectivity: 26,
        seed: None,
        anchor: None,
        reach: 0.,
        radius: None,
    };
    let mut findings = Vec::new();
    for (object, name, hidden, cells) in objects {
        let kind = if hidden {
            Kind::Hidden
        } else if cells.is_empty() {
            Kind::Empty
        } else {
            match components(&cells, &spec) {
                Ok(parts) if parts.components.len() > 1 => {
                    let mut stray = parts.selected;
                    stray.sort_unstable();
                    Kind::Disconnected {
                        parts: parts.components.len(),
                        stray,
                    }
                }
                Ok(_) => continue,
                Err(error) => Kind::Failed(error),
            }
        };
        findings.push(Finding { object, name, kind });
    }
    findings
}

struct Seen {
    name: String,
    hidden: bool,
    cells: Cells,
}

/// The check in flight and the last findings.
#[derive(Default)]
pub struct ModelCheck {
    job: Option<JoinHandle<Vec<Finding>>>,
    seen: Vec<Seen>,
    /// `None` until a check finishes.
    pub findings: Option<Vec<Finding>>,
}

impl ModelCheck {
    pub fn running(&self) -> bool {
        self.job.is_some()
    }

    /// True when the objects are no longer the ones checked: one was
    /// added, removed, renamed, shown, hidden, or had its cells changed.
    pub fn stale(&self, objects: &[Volume]) -> bool {
        self.findings.is_some()
            && (self.seen.len() != objects.len()
                || self.seen.iter().zip(objects).any(|(seen, object)| {
                    seen.name != object.name
                        || seen.hidden != object.hidden
                        || !seen.cells.same(&object.cells)
                }))
    }
}

impl Session {
    /// Check a snapshot of every object on a worker thread. Cells share
    /// storage until edited, so painting goes on meanwhile.
    pub fn start_model_check(&mut self) -> Result<(), String> {
        let seen: Vec<Seen> = self
            .objects
            .iter()
            .map(|o| Seen {
                name: o.name.clone(),
                hidden: o.hidden,
                cells: o.cells.clone(),
            })
            .collect();
        let input = seen
            .iter()
            .enumerate()
            .map(|(i, s)| (i, s.name.clone(), s.hidden, s.cells.clone()))
            .collect();
        let job = std::thread::Builder::new()
            .name("model-check".into())
            .spawn(move || check(input))
            .map_err(|e| e.to_string())?;
        self.model_check = ModelCheck {
            job: Some(job),
            seen,
            findings: None,
        };
        Ok(())
    }

    /// Collect a finished check. Returns true when one finished this call.
    pub fn poll_model_check(&mut self) -> bool {
        let check = &mut self.model_check;
        if !check.job.as_ref().is_some_and(|job| job.is_finished()) {
            return false;
        }
        let job = check.job.take().expect("checked");
        check.findings = Some(job.join().unwrap_or_else(|_| {
            vec![Finding {
                object: 0,
                name: "Scene".into(),
                kind: Kind::Failed("the check stopped".into()),
            }]
        }));
        true
    }

    /// Select finding `index`'s object in Model mode, pick the cells outside
    /// its largest part and frame them. Refused once the scene has changed.
    pub fn focus_finding(&mut self, index: usize) -> Result<(), String> {
        if self.model_check.stale(&self.objects) {
            return Err("The scene changed since the check. Check again.".into());
        }
        let finding = self
            .model_check
            .findings
            .as_ref()
            .and_then(|list| list.get(index))
            .cloned()
            .ok_or("No such finding.")?;
        self.select_object(finding.object);
        self.editor_mode = EditorMode::Model;
        let stray = match &finding.kind {
            Kind::Disconnected { stray, .. } => stray.clone(),
            _ => Vec::new(),
        };
        self.set_picked(stray.iter().copied().collect());
        let t = self.objects[finding.object].translation;
        if let Some((min, max)) = super::occupied_bounds(
            &stray
                .iter()
                .map(|c| ((c.0 + t.0, c.1 + t.1, c.2 + t.2), 1u8))
                .collect(),
        ) {
            self.target = glam::Vec3::new(
                (min.0 + max.0 + 1) as f32 * 0.5,
                (min.1 + max.1 + 1) as f32 * 0.5,
                (min.2 + max.2 + 1) as f32 * 0.5,
            );
            let ext = (max.0 - min.0).max(max.1 - min.1).max(max.2 - min.2) as f32 + 1.0;
            self.distance = (ext * 3.0).clamp(6.0, 800.0);
        }
        self.status = match finding.kind {
            Kind::Disconnected { .. } => format!(
                "{} Picked {} voxels outside the largest part of {}. {CONTACT}",
                finding.text(),
                stray.len(),
                finding.name
            ),
            _ => finding.text(),
        };
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/model_check.rs"]
mod tests;
