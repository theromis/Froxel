//! The model check: empty, hidden and disconnected objects, enclosed
//! cavities and, on request, mirror symmetry, found on a background
//! snapshot. Selecting a finding selects its object and picks cells, the
//! same highlight as Marquee, so the palette never changes. Any change to the
//! checked objects makes the findings stale until the next check.
use super::{Cell, Cells, EditorMode, Session, Volume};
use crate::i18n::{Arg, Name};
use crate::job::Job;
use std::collections::HashMap;

/// How the check decides what is one part.
pub const CONTACT: &str =
    tr_mark!("Cells that share a face, an edge or a corner (26 neighbours) count as one part.");

/// A part with at least this many voxels, other than the largest, is a
/// separate detail (an eye, a button); smaller ones are stray voxels.
pub const DETAIL_CELLS: usize = 8;

/// The largest padded box, in cells, scanned for cavities: two bits a cell,
/// 32 MiB. A sparser object is reported as too large instead. A browser's
/// page stands still for the scan, so there it is a quarter of that.
pub const MAX_CAVITY_BOX: u64 = if cfg!(target_arch = "wasm32") {
    1 << 25
} else {
    1 << 27
};

/// The axis names, for `symmetry`.
pub const AXES: [&str; 3] = ["X", "Y", "Z"];

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A visible object with no cells.
    Empty,
    /// Hidden objects are listed, not checked.
    Hidden,
    /// More than one part; `stray` is every cell outside the largest, of
    /// which `details` parts have at least `DETAIL_CELLS` voxels.
    Disconnected {
        parts: usize,
        details: usize,
        stray: Vec<Cell>,
    },
    /// Empty cells no path from outside reaches (6 neighbours, so a hole
    /// by an edge or a corner is still sealed). `pockets` are small ones,
    /// likely mistakes; `hollow` counts the empty cells of interiors at
    /// least a quarter of the solid, which are likely intentional.
    Cavities {
        pockets: Vec<Vec<Cell>>,
        hollow: usize,
        hollow_cells: usize,
    },
    /// Cells with no counterpart across the middle plane of `axis`, and
    /// mirrored pairs of different colours.
    Asymmetric {
        axis: usize,
        unmatched: Vec<Cell>,
        recolored: usize,
    },
    Failed(String),
    /// The check itself failed, so nothing was checked.
    Stopped,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub object: usize,
    pub name: String,
    pub kind: Kind,
}

/// A repair's plan: the cells it removes and the cells it writes.
pub(crate) type RepairPlan = (Vec<Cell>, Vec<(Cell, u8)>);

impl Finding {
    /// The finding in English, as the status line and MCP give it.
    pub fn text(&self) -> String {
        self.describe(crate::i18n::message)
    }

    /// The finding in the interface language, as the panel shows it.
    pub fn shown_text(&self) -> String {
        if let Kind::Failed(error) = &self.kind {
            return trf!(
                "{0} could not be checked: {1}",
                self.name,
                crate::i18n::tr_status(error)
            );
        }
        self.describe(|template, args| crate::i18n::fill(crate::i18n::tr(template), args))
    }

    /// The finding's sentences, each an English template filled by `fill`.
    fn describe(&self, fill: impl Fn(&'static str, &[&dyn Arg]) -> String) -> String {
        let name = &self.name;
        match &self.kind {
            Kind::Empty => fill(tr_mark!("{0} is empty."), &[name]),
            Kind::Hidden => fill(tr_mark!("{0} is hidden and was not checked."), &[name]),
            Kind::Disconnected {
                parts,
                details,
                stray,
            } => {
                let small = parts - 1 - details;
                fill(
                    tr_mark!(
                        "{0}: {1} disconnected parts ({2} separate details, {3} stray groups), voxels outside the largest: {4}."
                    ),
                    &[name, parts, details, &small, &stray.len()],
                )
            }
            Kind::Cavities {
                pockets,
                hollow,
                hollow_cells,
            } => {
                let mut text = fill(tr_mark!("{0}:"), &[name]);
                if !pockets.is_empty() {
                    let cells: usize = pockets.iter().map(Vec::len).sum();
                    text.push(' ');
                    text.push_str(&fill(
                        tr_mark!("{0} enclosed pockets of {1} empty cells."),
                        &[&pockets.len(), &cells],
                    ));
                }
                if *hollow > 0 {
                    text.push(' ');
                    text.push_str(&fill(
                        tr_mark!("Hollow: {0} sealed interiors of {1} cells, likely intentional."),
                        &[hollow, hollow_cells],
                    ));
                }
                text
            }
            Kind::Asymmetric {
                axis,
                unmatched,
                recolored,
            } => fill(
                tr_mark!(
                    "{0}: {1} voxels have no mirror across {2}, {3} mirrored pairs differ in colour."
                ),
                &[name, &unmatched.len(), &AXES[*axis], recolored],
            ),
            Kind::Failed(error) => fill(tr_mark!("{0} could not be checked: {1}"), &[name, error]),
            Kind::Stopped => fill(
                tr_mark!("Scene could not be checked: the check stopped"),
                &[],
            ),
        }
    }

    /// The cells to pick when the finding is selected.
    fn picks(&self, cells: &HashMap<Cell, u8>) -> Vec<Cell> {
        match &self.kind {
            Kind::Disconnected { stray, .. } => stray.clone(),
            Kind::Asymmetric { unmatched, .. } => unmatched.clone(),
            // The walls around each pocket: the pocket itself is empty.
            Kind::Cavities { pockets, .. } => {
                let mut walls: Vec<Cell> = pockets
                    .iter()
                    .flatten()
                    .flat_map(|c| face_neighbours(*c))
                    .filter(|n| cells.contains_key(n))
                    .collect();
                walls.sort_unstable();
                walls.dedup();
                walls
            }
            _ => Vec::new(),
        }
    }

    /// Cells to frame: the picks, or the empty pockets themselves.
    fn frames(&self, cells: &HashMap<Cell, u8>) -> Vec<Cell> {
        match &self.kind {
            Kind::Cavities { pockets, .. } if !pockets.is_empty() => {
                pockets.iter().flatten().copied().collect()
            }
            _ => self.picks(cells),
        }
    }
}

fn face_neighbours(c: Cell) -> [Cell; 6] {
    [
        (c.0 + 1, c.1, c.2),
        (c.0 - 1, c.1, c.2),
        (c.0, c.1 + 1, c.2),
        (c.0, c.1 - 1, c.2),
        (c.0, c.1, c.2 + 1),
        (c.0, c.1, c.2 - 1),
    ]
}

/// A fix a finding offers. It is previewed first, then applied as one undo
/// step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repair {
    /// Remove parts under `DETAIL_CELLS` voxels, keeping separate details.
    RemoveStray,
    /// Remove every voxel outside the largest part.
    KeepLargest,
    /// Fill each pocket with the colour most of its walls have.
    FillPockets,
}

impl Repair {
    /// Every repair, in the order the panel offers them.
    pub const ALL: [Repair; 3] = [
        Repair::RemoveStray,
        Repair::KeepLargest,
        Repair::FillPockets,
    ];

    /// The repair's name in MCP and Rhai.
    pub fn name(self) -> &'static str {
        match self {
            Repair::RemoveStray => "remove_stray",
            Repair::KeepLargest => "keep_largest",
            Repair::FillPockets => "fill_pockets",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Repair::RemoveStray => tr_mark!("Remove stray voxels"),
            Repair::KeepLargest => tr_mark!("Keep largest part"),
            Repair::FillPockets => tr_mark!("Fill pockets"),
        }
    }
}

/// A repair worked out but not applied: the cells it removes and fills.
#[derive(Clone, Debug, PartialEq)]
pub struct Preview {
    pub finding: usize,
    pub repair: Repair,
    pub remove: Vec<Cell>,
    pub fill: Vec<(Cell, u8)>,
}

impl Preview {
    /// The repair's effect in English, as the status line gives it.
    pub fn text(&self) -> String {
        self.describe(self.repair.label(), crate::i18n::message)
    }

    /// The repair's effect in the interface language, as the panel shows it.
    pub fn shown_text(&self) -> String {
        self.describe(crate::i18n::tr(self.repair.label()), |template, args| {
            crate::i18n::fill(crate::i18n::tr(template), args)
        })
    }

    fn describe(&self, label: &str, fill: impl Fn(&'static str, &[&dyn Arg]) -> String) -> String {
        match (self.remove.len(), self.fill.len()) {
            (n, 0) => fill(tr_mark!("{0}: removes {1} voxels."), &[&Name(label), &n]),
            (0, n) => fill(tr_mark!("{0}: fills {1} cells."), &[&Name(label), &n]),
            (r, f) => fill(
                tr_mark!("{0}: removes {1} voxels, fills {2}."),
                &[&Name(label), &r, &f],
            ),
        }
    }
}

impl Finding {
    /// The repairs this finding offers.
    pub fn repairs(&self) -> Vec<Repair> {
        match &self.kind {
            Kind::Disconnected { parts, details, .. } => {
                let mut list = Vec::new();
                if parts - 1 > *details {
                    list.push(Repair::RemoveStray);
                }
                if *details > 0 {
                    list.push(Repair::KeepLargest);
                }
                list
            }
            Kind::Cavities { pockets, .. } if !pockets.is_empty() => vec![Repair::FillPockets],
            _ => Vec::new(),
        }
    }

    /// The cells `repair` would remove and fill in `cells`.
    pub(crate) fn plan(
        &self,
        repair: Repair,
        cells: &HashMap<Cell, u8>,
    ) -> Result<RepairPlan, String> {
        use crate::tools::{components, ComponentOp, ComponentSpec};
        if !self.repairs().contains(&repair) {
            return Err(tr_fmt!("{0} does not apply here.", Name(repair.label())));
        }
        match (&self.kind, repair) {
            (Kind::Disconnected { stray, .. }, Repair::KeepLargest) => {
                Ok((stray.clone(), Vec::new()))
            }
            (Kind::Disconnected { stray, .. }, Repair::RemoveStray) => {
                let small = components(
                    cells,
                    &ComponentSpec {
                        op: ComponentOp::RemoveSmall { min: DETAIL_CELLS },
                        connectivity: 26,
                        seed: None,
                        anchor: None,
                        reach: 0.,
                        radius: None,
                    },
                )?;
                // Never the largest part, even when it is small itself.
                let outside: std::collections::HashSet<_> = stray.iter().collect();
                let mut remove: Vec<Cell> = small
                    .selected
                    .into_iter()
                    .filter(|c| outside.contains(c))
                    .collect();
                remove.sort_unstable();
                Ok((remove, Vec::new()))
            }
            (Kind::Cavities { pockets, .. }, Repair::FillPockets) => {
                let mut fill = Vec::new();
                for pocket in pockets {
                    let mut votes = [0usize; 256];
                    for c in pocket {
                        for n in face_neighbours(*c) {
                            if let Some(&slot) = cells.get(&n) {
                                votes[slot as usize] += 1;
                            }
                        }
                    }
                    let slot = (1..256)
                        .max_by_key(|&s| (votes[s], std::cmp::Reverse(s)))
                        .filter(|&s| votes[s] > 0)
                        .ok_or(tr_mark!("A pocket has no walls."))?
                        as u8;
                    fill.extend(pocket.iter().map(|c| (*c, slot)));
                }
                Ok((Vec::new(), fill))
            }
            _ => Err(tr_mark!("Nothing to repair.").into()),
        }
    }
}

/// What the check looks for besides parts and cavities.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Options {
    /// Compare each object with its mirror across the middle of this axis.
    pub symmetry: Option<usize>,
}

/// Enclosed empty regions of `cells`: `(pockets, hollow interiors, their
/// cells)`. Memory is two bits a cell of the box one cell larger than the
/// cells on each side, refused past `MAX_CAVITY_BOX`.
pub fn cavities(cells: &HashMap<Cell, u8>) -> Result<(Vec<Vec<Cell>>, usize, usize), String> {
    let Some((min, max)) = super::occupied_bounds(cells) else {
        return Ok((Vec::new(), 0, 0));
    };
    let lo = [min.0 - 1, min.1 - 1, min.2 - 1];
    let dims = [
        (max.0 - min.0 + 3) as u64,
        (max.1 - min.1 + 3) as u64,
        (max.2 - min.2 + 3) as u64,
    ];
    let volume = dims[0] * dims[1] * dims[2];
    if volume > MAX_CAVITY_BOX {
        return Err(tr_fmt!(
            "its box of {0} cells is too large to scan for cavities",
            volume
        ));
    }
    let n = volume as usize;
    let index =
        |x: i64, y: i64, z: i64| ((z as u64 * dims[1] + y as u64) * dims[0] + x as u64) as usize;
    // Bit 0: solid. Bit 1: reached.
    let mut bits = vec![0u64; n.div_ceil(32)];
    let get = |bits: &[u64], i: usize, b: usize| bits[i / 32] >> ((i % 32) * 2 + b) & 1 == 1;
    let set = |bits: &mut [u64], i: usize, b: usize| bits[i / 32] |= 1 << ((i % 32) * 2 + b);
    for c in cells.keys() {
        let i = index(
            i64::from(c.0 - lo[0]),
            i64::from(c.1 - lo[1]),
            i64::from(c.2 - lo[2]),
        );
        set(&mut bits, i, 0);
    }
    let dims_i = dims.map(|d| d as i64);
    let unpack = |i: usize| {
        let i = i as i64;
        [
            i % dims_i[0],
            i / dims_i[0] % dims_i[1],
            i / (dims_i[0] * dims_i[1]),
        ]
    };
    // Flood one region of empty cells from `start`, marking it reached.
    // Returns its size and, while it stays under `keep`, its cells.
    let flood = |bits: &mut Vec<u64>, start: usize, keep: usize| {
        let mut stack = vec![start];
        set(bits, start, 1);
        let (mut size, mut kept) = (0usize, Vec::new());
        while let Some(i) = stack.pop() {
            size += 1;
            let p = unpack(i);
            if kept.len() <= keep {
                kept.push((
                    p[0] as i32 + lo[0],
                    p[1] as i32 + lo[1],
                    p[2] as i32 + lo[2],
                ));
            }
            for axis in 0..3 {
                for step in [-1i64, 1] {
                    let mut q = p;
                    q[axis] += step;
                    if q[axis] < 0 || q[axis] >= dims_i[axis] {
                        continue;
                    }
                    let j = index(q[0], q[1], q[2]);
                    if !get(bits, j, 0) && !get(bits, j, 1) {
                        set(bits, j, 1);
                        stack.push(j);
                    }
                }
            }
        }
        (size, kept)
    };
    // The padding makes the corner cell outside.
    flood(&mut bits, 0, 0);
    let limit = cells.len() / 4;
    let (mut pockets, mut hollow, mut hollow_cells) = (Vec::new(), 0, 0);
    for i in 0..n {
        if !get(&bits, i, 0) && !get(&bits, i, 1) {
            let (size, mut kept) = flood(&mut bits, i, limit);
            if size > limit {
                hollow += 1;
                hollow_cells += size;
            } else {
                kept.sort_unstable();
                pockets.push(kept);
            }
        }
    }
    Ok((pockets, hollow, hollow_cells))
}

/// Cells without a mirror across the middle plane of `axis`, and the
/// number of mirrored pairs (counted once) whose colours differ.
pub fn asymmetry(cells: &HashMap<Cell, u8>, axis: usize) -> (Vec<Cell>, usize) {
    let Some((min, max)) = super::occupied_bounds(cells) else {
        return (Vec::new(), 0);
    };
    let sum = [min.0 + max.0, min.1 + max.1, min.2 + max.2][axis];
    let mirror = |c: Cell| match axis {
        0 => (sum - c.0, c.1, c.2),
        1 => (c.0, sum - c.1, c.2),
        _ => (c.0, c.1, sum - c.2),
    };
    let mut unmatched = Vec::new();
    let mut recolored = 0;
    for (&c, &slot) in cells {
        let m = mirror(c);
        match cells.get(&m) {
            None => unmatched.push(c),
            Some(&other) if other != slot && c < m => recolored += 1,
            Some(_) => {}
        }
    }
    unmatched.sort_unstable();
    (unmatched, recolored)
}

/// Find the problems of `objects`: (index, name, hidden, cells).
pub fn check(objects: Vec<(usize, String, bool, Cells)>, options: Options) -> Vec<Finding> {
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
        let mut push = |kind| {
            findings.push(Finding {
                object,
                name: name.clone(),
                kind,
            })
        };
        if hidden {
            push(Kind::Hidden);
            continue;
        }
        if cells.is_empty() {
            push(Kind::Empty);
            continue;
        }
        match components(&cells, &spec) {
            Ok(parts) if parts.components.len() > 1 => {
                let mut stray = parts.selected;
                stray.sort_unstable();
                push(Kind::Disconnected {
                    parts: parts.components.len(),
                    details: parts.components[1..]
                        .iter()
                        .filter(|part| part.cells >= DETAIL_CELLS)
                        .count(),
                    stray,
                });
            }
            Ok(_) => {}
            Err(error) => push(Kind::Failed(error)),
        }
        match cavities(&cells) {
            Ok((pockets, hollow, hollow_cells)) if !pockets.is_empty() || hollow > 0 => {
                push(Kind::Cavities {
                    pockets,
                    hollow,
                    hollow_cells,
                })
            }
            Ok(_) => {}
            Err(error) => push(Kind::Failed(error)),
        }
        if let Some(axis) = options.symmetry {
            let (unmatched, recolored) = asymmetry(&cells, axis);
            if !unmatched.is_empty() || recolored > 0 {
                push(Kind::Asymmetric {
                    axis,
                    unmatched,
                    recolored,
                });
            }
        }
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
    job: Option<Job<Vec<Finding>>>,
    seen: Vec<Seen>,
    /// `None` until a check finishes.
    pub findings: Option<Vec<Finding>>,
    /// What the next check looks for.
    pub options: Options,
    /// A repair shown but not applied.
    pub preview: Option<Preview>,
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
        let options = self.model_check.options;
        let job = crate::job::spawn("model-check", None, move || check(input, options))
            .map_err(|e| e.to_string())?;
        self.model_check = ModelCheck {
            job: Some(job),
            seen,
            findings: None,
            options,
            preview: None,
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
                kind: Kind::Stopped,
            }]
        }));
        true
    }

    /// Select finding `index`'s object in Model mode, pick the cells outside
    /// its largest part and frame them. Refused once the scene has changed.
    pub fn focus_finding(&mut self, index: usize) -> Result<(), String> {
        if self.model_check.stale(&self.objects) {
            return Err(tr_mark!("The scene changed since the check. Check again.").into());
        }
        self.model_check.preview = None;
        let finding = self
            .model_check
            .findings
            .as_ref()
            .and_then(|list| list.get(index))
            .cloned()
            .ok_or(tr_mark!("No such finding."))?;
        self.select_object(finding.object);
        self.editor_mode = EditorMode::Model;
        let cells = &self.objects[finding.object].cells;
        let picks = finding.picks(cells);
        let frames = finding.frames(cells);
        self.set_picked(picks.iter().copied().collect());
        let t = self.objects[finding.object].translation;
        if let Some((min, max)) = super::occupied_bounds(
            &frames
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
            self.distance = (ext * 3.0).clamp(6.0, super::framing::MAX_DISTANCE);
        }
        self.status = match finding.kind {
            Kind::Disconnected { .. } => tr_fmt!(
                "{0} Picked {1} voxels outside the largest part of {2}. {3}",
                finding.text(),
                picks.len(),
                finding.name,
                CONTACT
            ),
            Kind::Cavities { .. } if !picks.is_empty() => tr_fmt!(
                "{0} Picked the {1} voxels walling them in; a hole through a face opens a pocket.",
                finding.text(),
                picks.len()
            ),
            _ => finding.text(),
        };
        Ok(())
    }
}

impl Session {
    /// Work out `repair` for finding `index`, focus it and pick the cells
    /// it removes (or the walls of the cells it fills). Nothing changes until
    /// `apply_repair`.
    pub fn preview_repair(&mut self, index: usize, repair: Repair) -> Result<Preview, String> {
        self.focus_finding(index)?;
        let finding = self.model_check.findings.as_ref().expect("focused")[index].clone();
        let cells = &self.objects[finding.object].cells;
        let (remove, fill) = finding.plan(repair, cells)?;
        let preview = Preview {
            finding: index,
            repair,
            remove,
            fill,
        };
        if !preview.remove.is_empty() {
            self.set_picked(preview.remove.iter().copied().collect());
        }
        self.status = tr_fmt!("{0} Apply to change the model, or Cancel.", preview.text());
        self.model_check.preview = Some(preview.clone());
        Ok(preview)
    }

    /// Apply the previewed repair as one undo step. Refused, and nothing
    /// changes, once the scene differs from the check.
    pub fn apply_repair(&mut self) -> Result<usize, String> {
        let preview = self
            .model_check
            .preview
            .take()
            .ok_or(tr_mark!("Preview a repair first."))?;
        if self.model_check.stale(&self.objects) {
            self.clear_picked();
            return Err(tr_mark!("The scene changed since the check. Check again.").into());
        }
        let object = self.model_check.findings.as_ref().expect("checked")[preview.finding].object;
        self.transaction(|doc| {
            let cells = &mut doc.objects[object].cells;
            for c in &preview.remove {
                cells
                    .remove(c)
                    .ok_or(tr_mark!("A cell to remove is gone."))?;
            }
            for (c, slot) in &preview.fill {
                if cells.insert(*c, *slot).is_some() {
                    return Err(tr_mark!("A cell to fill is already solid.").into());
                }
            }
            Ok(())
        })?;
        self.clear_picked();
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        let changed = preview.remove.len() + preview.fill.len();
        self.status = tr_fmt!(
            "{0} Done; Undo reverts it. Check again to update the findings.",
            preview.text()
        );
        Ok(changed)
    }

    /// Drop the previewed repair and its highlight.
    pub fn cancel_repair(&mut self) {
        if self.model_check.preview.take().is_some() {
            self.clear_picked();
            self.status = tr_mark!("Repair cancelled; the model is unchanged.").into();
        }
    }
}

#[cfg(test)]
#[path = "../../tests/model_check.rs"]
mod tests;
