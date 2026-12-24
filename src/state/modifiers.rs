//! Non-destructive modifiers: a per-object stack of operations over an
//! immutable copy of the cells it started from. Every change to the stack
//! evaluates it again from that source, so turning the stack off gives the
//! source back exactly and reordering changes the result. While a stack
//! exists the object's `cells` are its result: an edit by hand is not lost,
//! but the stack refuses to run over it until it is baked or removed.
use super::{Cell, Cells, Session};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

/// The error of an evaluation stopped by its cancel flag.
pub const CANCELLED: &str = "The modifiers were cancelled.";

/// The axis names, for `Op::Mirror`.
pub const AXES: [&str; 3] = ["X", "Y", "Z"];

/// Most copies one Array makes.
pub const MAX_ARRAY: u16 = 64;

/// The most modifiers one stack holds, enabled or not. Edits past it are
/// refused before anything changes, the writer refuses a stack past it, and
/// the reader takes no more (`vox/modifiers.rs`).
pub const MAX_MODIFIERS: usize = 256;

fn too_long(count: usize) -> String {
    tr_fmt!(
        "A modifier stack holds at most {0} modifiers, not {1}.",
        MAX_MODIFIERS,
        count
    )
}

/// The most cells a stack may give: one full 256³ model. A modifier that
/// would pass it is refused before it allocates, so an Array of a large
/// model, or Arrays one after another, cannot exhaust memory.
pub const MAX_STACK_CELLS: usize = 256 * 256 * 256;

fn too_many(cells: usize, limit: usize) -> String {
    tr_fmt!(
        "The modifiers would make {0} or more voxels, over the limit of {1}.",
        cells,
        limit
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    /// Add the mirror image across the plane perpendicular to `axis` at
    /// cell edge `at`; `None` puts it just past the input's far side, so the
    /// copy touches it. Where the copy lands on a voxel, the voxel stays.
    Mirror { axis: u8, at: Option<i32> },
    /// Give every voxel of slot `from` slot `to`.
    Recolor { from: u8, to: u8 },
    /// `count` copies in all (the input is the first), each `offset` cells
    /// on from the one before. Where copies overlap, the earlier stays.
    Array { count: u16, offset: [i32; 3] },
    /// Round outside edges and corners off, `size` passes: MCP `smooth`
    /// with nothing filled and a voxel with at most 12 solid neighbours
    /// removed, so flat faces stay.
    Bevel { size: u8 },
    /// Push the surface in and out with fractal noise: MCP `deform`
    /// displace with two octaves. The same seed gives the same voxels.
    Noise {
        amplitude: f32,
        scale: f32,
        seed: u32,
    },
    /// MCP `smooth` over the whole input: `iterations` passes of the
    /// 26-neighbour majority filter with its `fill_at` and `remove_at`.
    Smooth {
        iterations: u8,
        fill_at: u8,
        remove_at: i8,
    },
}

// Noise's numbers are checked finite, so equality is total.
impl Eq for Op {}

impl Op {
    pub fn label(&self) -> &'static str {
        match self {
            Op::Mirror { .. } => tr_mark!("Mirror"),
            Op::Recolor { .. } => tr_mark!("Recolor"),
            Op::Array { .. } => tr_mark!("Array"),
            Op::Bevel { .. } => tr_mark!("Bevel"),
            Op::Noise { .. } => tr_mark!("Noise"),
            Op::Smooth { .. } => tr_mark!("Smooth"),
        }
    }

    fn check(&self) -> Result<(), String> {
        match *self {
            Op::Mirror { axis, .. } if axis > 2 => {
                Err(format!("mirror axis {axis} is not 0, 1 or 2"))
            }
            // A plane from a file is checked too: 2 * at must not overflow.
            Op::Mirror { at: Some(at), .. } if !(-4096..=4096).contains(&at) => {
                Err("mirror plane is a cell edge -4096 to 4096".into())
            }
            Op::Recolor { from, to } if from == 0 || to == 0 => {
                Err("recolor slots are 1 to 255".into())
            }
            Op::Array { count, offset }
                if !(2..=MAX_ARRAY).contains(&count) || offset == [0; 3] =>
            {
                Err(format!(
                    "array count is 2 to {MAX_ARRAY} and its offset is not [0, 0, 0]"
                ))
            }
            Op::Array { offset, .. } if offset.iter().any(|v| v.abs() > 1024) => {
                Err("array offset is -1024 to 1024 on each axis".into())
            }
            Op::Bevel { size } if !(1..=4).contains(&size) => Err("bevel size is 1 to 4".into()),
            Op::Noise {
                amplitude, scale, ..
            } if !(0.5..=32.0).contains(&amplitude) || !(1.0..=512.0).contains(&scale) => {
                Err("noise amplitude is 0.5 to 32 and scale 1 to 512".into())
            }
            Op::Smooth {
                iterations,
                fill_at,
                remove_at,
            } if !(1..=8).contains(&iterations)
                || !(1..=27).contains(&fill_at)
                || !(-1..=25).contains(&remove_at) =>
            {
                Err("smooth takes iterations 1 to 8, fillAt 1 to 27, removeAt -1 to 25".into())
            }
            _ => Ok(()),
        }
    }

    /// Apply to `cells`. `frame` is the corner of the stack's source:
    /// Noise samples its field from there, so the same stack gives the same
    /// voxels wherever a file rebases the object's local cells.
    fn apply(
        &self,
        cells: &mut HashMap<Cell, u8>,
        frame: Cell,
        limit: usize,
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        let smooth = |cells: &mut HashMap<Cell, u8>, passes: u8, fill: i32, remove: i32| {
            let Some((min, max)) = super::occupied_bounds(cells) else {
                return Ok(());
            };
            let grow = |c: Cell, by: i32| (c.0 + by, c.1 + by, c.2 + by);
            let done = crate::tools::smooth_checked(
                cells,
                grow(min, -1),
                grow(max, 1),
                u32::from(passes),
                fill,
                remove,
            )?;
            write(cells, &done.writes);
            Ok::<(), String>(())
        };
        match *self {
            Op::Mirror { axis, at } => {
                let axis = usize::from(axis);
                let get = |c: &Cell| [c.0, c.1, c.2][axis];
                let Some(far) = cells.keys().map(get).max() else {
                    return Ok(());
                };
                let at = at.unwrap_or(far + 1);
                if cells.len().saturating_mul(2) > limit {
                    // Copies may overlap the original; count exactly.
                    let added = cells
                        .keys()
                        .filter(|c| {
                            let mut p = [c.0, c.1, c.2];
                            p[axis] = 2 * at - 1 - p[axis];
                            !cells.contains_key(&(p[0], p[1], p[2]))
                        })
                        .count();
                    if cells.len() + added > limit {
                        return Err(too_many(cells.len() + added, limit));
                    }
                }
                let copies: Vec<(Cell, u8)> = cells
                    .iter()
                    .map(|(c, slot)| {
                        let mut p = [c.0, c.1, c.2];
                        p[axis] = 2 * at - 1 - p[axis];
                        ((p[0], p[1], p[2]), *slot)
                    })
                    .collect();
                for (c, slot) in copies {
                    cells.entry(c).or_insert(slot);
                }
            }
            Op::Recolor { from, to } => {
                for slot in cells.values_mut() {
                    if *slot == from {
                        *slot = to;
                    }
                }
            }
            Op::Array { count, offset } => {
                // Copies that clear the input's extent on some axis never
                // overlap, so their total is known: refuse it before any
                // allocation, or reserve it once instead of growing.
                if let Some((min, max)) = super::occupied_bounds(cells) {
                    let extent = [max.0 - min.0, max.1 - min.1, max.2 - min.2];
                    let disjoint =
                        (0..3).any(|a| i64::from(offset[a]).abs() > i64::from(extent[a]));
                    if disjoint {
                        let total = cells.len().saturating_mul(usize::from(count));
                        if total > limit {
                            return Err(too_many(total, limit));
                        }
                        cells.reserve(total - cells.len());
                    }
                }
                let input: Vec<(Cell, u8)> = cells.iter().map(|(c, s)| (*c, *s)).collect();
                for k in 1..i32::from(count) {
                    if cancel.load(Ordering::Relaxed) {
                        return Err(CANCELLED.into());
                    }
                    for &(c, slot) in &input {
                        let at = (
                            c.0 + offset[0] * k,
                            c.1 + offset[1] * k,
                            c.2 + offset[2] * k,
                        );
                        cells.entry(at).or_insert(slot);
                        // Copies may overlap, so the count is checked as
                        // it grows: the map never holds more than the
                        // limit and one cell.
                        if cells.len() > limit {
                            return Err(too_many(cells.len(), limit));
                        }
                    }
                }
            }
            Op::Bevel { size } => smooth(cells, size, 27, 12)?,
            Op::Smooth {
                iterations,
                fill_at,
                remove_at,
            } => smooth(cells, iterations, i32::from(fill_at), i32::from(remove_at))?,
            Op::Noise {
                amplitude,
                scale,
                seed,
            } => {
                if cells.is_empty() {
                    return Ok(());
                }
                let spec = crate::tools::DeformSpec {
                    op: crate::tools::DeformOp::Displace(crate::tools::Displace {
                        amplitude: f64::from(amplitude),
                        scale: f64::from(scale),
                        octaves: 2,
                        seed: u64::from(seed),
                        bias: 0.0,
                    }),
                    region: None,
                    axis: 2,
                    origin: None,
                    length: None,
                    center: None,
                };
                let moved = |c: &Cell, by: i32| {
                    (c.0 + by * frame.0, c.1 + by * frame.1, c.2 + by * frame.2)
                };
                let local: HashMap<Cell, u8> =
                    cells.iter().map(|(c, s)| (moved(c, -1), *s)).collect();
                let done = crate::tools::deform(&local, &spec)?;
                let back: Vec<(i32, i32, i32, i32)> = done
                    .writes
                    .iter()
                    .map(|&(x, y, z, slot)| {
                        let c = moved(&(x, y, z), 1);
                        (c.0, c.1, c.2, slot)
                    })
                    .collect();
                write(cells, &back);
            }
        }
        Ok(())
    }
}

/// Apply `(x, y, z, slot)` writes; slot 0 removes.
fn write(cells: &mut HashMap<Cell, u8>, writes: &[(i32, i32, i32, i32)]) {
    for &(x, y, z, slot) in writes {
        if slot == 0 {
            cells.remove(&(x, y, z));
        } else {
            cells.insert((x, y, z), slot as u8);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Modifier {
    pub op: Op,
    pub enabled: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Stack {
    /// The cells the stack started from. Never edited.
    pub source: Cells,
    pub modifiers: Vec<Modifier>,
    /// Off, the object shows the source.
    pub enabled: bool,
    /// The last evaluation, sharing storage with the object's cells until
    /// they are edited by hand.
    result: Cells,
}

impl Stack {
    /// The cells the stack gives for its source at `translation`.
    pub fn evaluate(&self, translation: Cell) -> Result<Cells, String> {
        self.evaluate_within(translation, MAX_STACK_CELLS)
    }

    /// [`Stack::evaluate`] with a voxel limit other than one full 256³
    /// model, so tests reach it with small stacks.
    pub(crate) fn evaluate_within(&self, translation: Cell, limit: usize) -> Result<Cells, String> {
        self.evaluate_until(translation, limit, &AtomicBool::new(false))
    }

    /// [`Stack::evaluate_within`] that stops with [`CANCELLED`] soon after
    /// `cancel` is set: between modifiers and between Array copies.
    fn evaluate_until(
        &self,
        translation: Cell,
        limit: usize,
        cancel: &AtomicBool,
    ) -> Result<Cells, String> {
        if self.modifiers.len() > MAX_MODIFIERS {
            return Err(too_long(self.modifiers.len()));
        }
        if !self.enabled || !self.modifiers.iter().any(|m| m.enabled) {
            return Ok(self.source.clone());
        }
        let frame = super::occupied_bounds(&self.source)
            .map(|(min, _)| min)
            .unwrap_or((0, 0, 0));
        let mut cells: HashMap<Cell, u8> = (*self.source).clone();
        for (at, modifier) in self.modifiers.iter().enumerate().filter(|(_, m)| m.enabled) {
            modifier.op.check()?;
            if cancel.load(Ordering::Relaxed) {
                return Err(CANCELLED.into());
            }
            modifier
                .op
                .apply(&mut cells, frame, limit, cancel)
                .map_err(|error| {
                    if error == CANCELLED {
                        return error;
                    }
                    let name = modifier.op.label();
                    let place = format!("{name} (modifier {} of {})", at + 1, self.modifiers.len());
                    match modifier.op {
                        // Their own limits are on the box around the voxels so
                        // far, which earlier copies spread.
                        Op::Bevel { .. } | Op::Noise { .. } | Op::Smooth { .. } => format!(
                        "{place} works on the box around the voxels so far, and that box is too \
                         large ({error}). Move Array copies closer together, or put {name} before \
                         Array and Mirror."
                    ),
                        _ => format!("{place}: {error}"),
                    }
                })?;
            if cells.len() > limit {
                return Err(too_many(cells.len(), limit));
            }
        }
        let t = [translation.0, translation.1, translation.2];
        for c in cells.keys() {
            if ![c.0, c.1, c.2]
                .iter()
                .zip(t)
                .all(|(v, t)| (-1024..1024).contains(&(i64::from(*v) + i64::from(t))))
            {
                return Err(
                    tr_mark!("The modifiers would put voxels outside the editor's world.").into(),
                );
            }
        }
        Ok(cells.into())
    }
}

/// A stack read from a file, before it meets the object's cells.
pub(crate) struct StoredStack {
    pub source: HashMap<Cell, u8>,
    pub modifiers: Vec<Modifier>,
    pub enabled: bool,
}

impl StoredStack {
    /// Move the source and the mirror planes by `d` cells.
    pub(crate) fn shift(&mut self, d: [i32; 3]) {
        if d == [0; 3] {
            return;
        }
        self.source = self
            .source
            .iter()
            .map(|(c, s)| ((c.0 + d[0], c.1 + d[1], c.2 + d[2]), *s))
            .collect();
        for modifier in &mut self.modifiers {
            if let Op::Mirror { axis, at: Some(at) } = &mut modifier.op {
                *at += d[usize::from(*axis).min(2)];
            }
        }
    }

    /// The stack over `cells`. When they are not what it evaluates to (the
    /// file was edited elsewhere, or by hand before saving), they count as
    /// a hand edit and the stack waits for Bake or Remove.
    pub(crate) fn attach(self, cells: &Cells, translation: Cell) -> Stack {
        let mut stack = Stack {
            source: self.source.into(),
            modifiers: self.modifiers,
            enabled: self.enabled,
            result: Cells::default(),
        };
        stack.result = match stack.evaluate(translation) {
            Ok(result) if result == *cells => cells.clone(),
            Ok(result) => result,
            Err(_) => Cells::default(),
        };
        stack
    }
}

/// A stack change evaluated on a worker thread for the window.
pub(crate) struct ModifierJob {
    index: usize,
    /// The object's cells when the job began: the result lands only on them.
    cells: Cells,
    stack: Stack,
    cancel: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<Result<Cells, String>>>,
    started: Instant,
}

impl Drop for ModifierJob {
    fn drop(&mut self) {
        // A dropped job stops at its next check; its thread is not joined.
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Session {
    /// Start a stack on object `index` from its current cells. One undo step.
    pub fn add_modifier_stack(&mut self, index: usize) -> Result<(), String> {
        if let Some(object) = self.objects.get(index).filter(|o| o.link.is_some()) {
            return Err(format!(
                "`{}` is a linked instance; make it independent before adding modifiers",
                object.name
            ));
        }
        let object = self.objects.get(index).ok_or(tr_mark!("No such object."))?;
        if object.modifiers.is_some() {
            return Err(tr_mark!("This object already has a modifier stack.").into());
        }
        let cells = object.cells.clone();
        self.transaction(|doc| {
            doc.objects[index].modifiers = Some(Stack {
                source: cells.clone(),
                modifiers: Vec::new(),
                enabled: true,
                result: cells,
            });
            Ok(())
        })?;
        self.status =
            tr_mark!("Added a modifier stack. Its source is a copy of the cells now.").into();
        Ok(())
    }

    /// True when the object's cells were changed by hand since its stack
    /// last ran.
    pub fn modifiers_edited(&self, index: usize) -> bool {
        self.objects.get(index).is_some_and(|object| {
            object
                .modifiers
                .as_ref()
                .is_some_and(|stack| !stack.result.same(&object.cells))
        })
    }

    /// Change object `index`'s stack with `change` and evaluate it again from
    /// its source, as one undo step. Nothing changes if the stack is
    /// invalid, would leave the world, or the cells were edited by hand.
    pub fn edit_modifiers(
        &mut self,
        index: usize,
        change: impl FnOnce(&mut Stack) -> Result<(), String>,
    ) -> Result<(), String> {
        self.cancel_modifier_job();
        let stack = self.changed_stack(index, change)?;
        let result = stack.evaluate(self.objects[index].translation)?;
        self.commit_modifiers(index, stack, result)
    }

    /// Object `index`'s stack after `change`, checked but not run. While a
    /// job evaluates this object's stack, `change` applies to the job's
    /// stack, so quick edits in a row build on each other.
    fn changed_stack(
        &self,
        index: usize,
        change: impl FnOnce(&mut Stack) -> Result<(), String>,
    ) -> Result<Stack, String> {
        let object = self.objects.get(index).ok_or(tr_mark!("No such object."))?;
        let mut stack = match &self.modifier_job {
            Some(job) if job.index == index && job.cells.same(&object.cells) => job.stack.clone(),
            _ => object
                .modifiers
                .clone()
                .ok_or(tr_mark!("This object has no modifier stack."))?,
        };
        if self.modifiers_edited(index) {
            return Err(
                tr_mark!("The voxels were edited after the modifiers ran. Bake the stack to keep them, or remove it to go back to its source.")
                    .into(),
            );
        }
        change(&mut stack)?;
        if stack.modifiers.len() > MAX_MODIFIERS {
            return Err(too_long(stack.modifiers.len()));
        }
        Ok(stack)
    }

    /// Put `stack` and its evaluated `result` on object `index` as one undo
    /// step, or as part of a panel drag.
    fn commit_modifiers(
        &mut self,
        index: usize,
        mut stack: Stack,
        result: Cells,
    ) -> Result<(), String> {
        stack.result = result.clone();
        self.transaction(|doc| {
            let object = &mut doc.objects[index];
            object.cells = result;
            object.modifiers = Some(stack);
            Ok(())
        })?;
        self.clear_picked();
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        Ok(())
    }

    /// [`Session::edit_modifiers`] for the window: the stack is evaluated on
    /// a worker thread, so a large stack does not hold the window. The
    /// result lands when [`Session::poll_modifier_job`] finds it done, and
    /// only on the voxels the job started from. A newer edit replaces a
    /// pending one and builds on its stack.
    pub fn start_modifier_edit(
        &mut self,
        index: usize,
        change: impl FnOnce(&mut Stack) -> Result<(), String>,
    ) -> Result<(), String> {
        let stack = self.changed_stack(index, change)?;
        self.cancel_modifier_job();
        let object = &self.objects[index];
        let cancel = Arc::new(AtomicBool::new(false));
        let work = stack.clone();
        let translation = object.translation;
        let flag = cancel.clone();
        let handle = std::thread::Builder::new()
            .name("modifiers".into())
            .spawn(move || work.evaluate_until(translation, MAX_STACK_CELLS, &flag))
            .map_err(|e| tr_fmt!("Could not start the modifiers: {0}", e))?;
        self.modifier_job = Some(ModifierJob {
            index,
            cells: object.cells.clone(),
            stack,
            cancel,
            handle: Some(handle),
            started: Instant::now(),
        });
        Ok(())
    }

    /// Land a finished job, or drop one whose object changed under it.
    /// True while a job is still running, so the window keeps drawing.
    pub fn poll_modifier_job(&mut self) -> bool {
        let Some(job) = &self.modifier_job else {
            return false;
        };
        let current = self
            .objects
            .get(job.index)
            .is_some_and(|object| job.cells.same(&object.cells));
        if !current {
            self.cancel_modifier_job();
            self.status = tr_mark!(
                "The object changed while the modifiers ran; that stack change was dropped."
            )
            .into();
            return false;
        }
        if !job.handle.as_ref().is_some_and(|h| h.is_finished()) {
            return true;
        }
        let mut job = self.modifier_job.take().unwrap();
        let outcome = job
            .handle
            .take()
            .unwrap()
            .join()
            .unwrap_or_else(|_| Err(tr_mark!("The modifiers failed.").into()));
        let stack = job.stack.clone();
        match outcome.and_then(|result| self.commit_modifiers(job.index, stack, result)) {
            Ok(()) => {}
            Err(error) if error == CANCELLED => {}
            Err(error) => self.status = error,
        }
        false
    }

    /// Stop a pending job; the document does not change.
    pub fn cancel_modifier_job(&mut self) {
        self.modifier_job = None;
    }

    /// The object, the stack, and the start of a running job.
    pub fn modifier_job(&self) -> Option<(usize, &Stack, Instant)> {
        self.modifier_job
            .as_ref()
            .map(|job| (job.index, &job.stack, job.started))
    }

    /// Take the object's cells as its stack's new source and run the stack
    /// over them. Script regeneration calls this inside its transaction.
    pub(crate) fn rebase_modifiers(&mut self, index: usize) -> Result<(), String> {
        let object = &mut self.objects[index];
        let Some(stack) = object.modifiers.as_mut() else {
            return Ok(());
        };
        stack.source = object.cells.clone();
        let result = stack.evaluate(object.translation)?;
        stack.result = result.clone();
        object.cells = result;
        Ok(())
    }

    /// Keep the cells as they are and drop the stack. One undo step.
    pub fn bake_modifiers(&mut self, index: usize) -> Result<(), String> {
        let object = self.objects.get(index).ok_or(tr_mark!("No such object."))?;
        if object.modifiers.is_none() {
            return Err(tr_mark!("This object has no modifier stack.").into());
        }
        self.transaction(|doc| {
            doc.objects[index].modifiers = None;
            Ok(())
        })?;
        self.status = tr_mark!("Baked the modifiers into the voxels.").into();
        Ok(())
    }

    /// Go back to the stack's source and drop the stack. One undo step.
    pub fn remove_modifier_stack(&mut self, index: usize) -> Result<(), String> {
        let source = self
            .objects
            .get(index)
            .and_then(|object| object.modifiers.as_ref())
            .map(|stack| stack.source.clone())
            .ok_or(tr_mark!("This object has no modifier stack."))?;
        self.transaction(|doc| {
            let object = &mut doc.objects[index];
            object.cells = source;
            object.modifiers = None;
            Ok(())
        })?;
        self.clear_picked();
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        self.status = tr_mark!(
            "Removed the modifier stack; the source is back. Undo restores the modified voxels."
        )
        .into();
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/modifiers.rs"]
mod tests;
