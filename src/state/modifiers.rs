//! Non-destructive modifiers: a per-object stack of operations over an
//! immutable copy of the cells it started from. Every change to the stack
//! evaluates it again from that source, so turning the stack off gives the
//! source back exactly and reordering changes the result. While a stack
//! exists the object's `cells` are its result: an edit by hand is not lost,
//! but the stack refuses to run over it until it is baked or removed.
use super::{Cell, Cells, Session};
use std::collections::HashMap;

/// The axis names, for `Op::Mirror`.
pub const AXES: [&str; 3] = ["X", "Y", "Z"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// Add the mirror image across the plane perpendicular to `axis` at
    /// cell edge `at`; `None` puts it just past the input's far side, so the
    /// copy touches it. Where the copy lands on a voxel, the voxel stays.
    Mirror { axis: u8, at: Option<i32> },
    /// Give every voxel of slot `from` slot `to`.
    Recolor { from: u8, to: u8 },
}

impl Op {
    pub fn label(&self) -> &'static str {
        match self {
            Op::Mirror { .. } => "Mirror",
            Op::Recolor { .. } => "Recolor",
        }
    }

    fn check(&self) -> Result<(), String> {
        match *self {
            Op::Mirror { axis, .. } if axis > 2 => {
                Err(format!("mirror axis {axis} is not 0, 1 or 2"))
            }
            Op::Recolor { from, to } if from == 0 || to == 0 => {
                Err("recolor slots are 1 to 255".into())
            }
            _ => Ok(()),
        }
    }

    fn apply(&self, cells: &mut HashMap<Cell, u8>) {
        match *self {
            Op::Mirror { axis, at } => {
                let axis = usize::from(axis);
                let get = |c: &Cell| [c.0, c.1, c.2][axis];
                let Some(far) = cells.keys().map(get).max() else {
                    return;
                };
                let at = at.unwrap_or(far + 1);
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
        if !self.enabled || !self.modifiers.iter().any(|m| m.enabled) {
            return Ok(self.source.clone());
        }
        let mut cells: HashMap<Cell, u8> = (*self.source).clone();
        for modifier in self.modifiers.iter().filter(|m| m.enabled) {
            modifier.op.check()?;
            modifier.op.apply(&mut cells);
        }
        let t = [translation.0, translation.1, translation.2];
        for c in cells.keys() {
            if ![c.0, c.1, c.2]
                .iter()
                .zip(t)
                .all(|(v, t)| (-1024..1024).contains(&(i64::from(*v) + i64::from(t))))
            {
                return Err("The modifiers would put voxels outside the editor's world.".into());
            }
        }
        Ok(cells.into())
    }
}

impl Session {
    /// Start a stack on object `index` from its current cells. One undo step.
    pub fn add_modifier_stack(&mut self, index: usize) -> Result<(), String> {
        let object = self.objects.get(index).ok_or("No such object.")?;
        if object.modifiers.is_some() {
            return Err("This object already has a modifier stack.".into());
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
        self.status = "Added a modifier stack. Its source is a copy of the cells now.".into();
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
        let object = self.objects.get(index).ok_or("No such object.")?;
        let mut stack = object
            .modifiers
            .clone()
            .ok_or("This object has no modifier stack.")?;
        if self.modifiers_edited(index) {
            return Err(
                "The voxels were edited after the modifiers ran. Bake the stack to keep them, or remove it to go back to its source."
                    .into(),
            );
        }
        change(&mut stack)?;
        let result = stack.evaluate(object.translation)?;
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

    /// Keep the cells as they are and drop the stack. One undo step.
    pub fn bake_modifiers(&mut self, index: usize) -> Result<(), String> {
        let object = self.objects.get(index).ok_or("No such object.")?;
        if object.modifiers.is_none() {
            return Err("This object has no modifier stack.".into());
        }
        self.transaction(|doc| {
            doc.objects[index].modifiers = None;
            Ok(())
        })?;
        self.status = "Baked the modifiers into the voxels.".into();
        Ok(())
    }

    /// Go back to the stack's source and drop the stack. One undo step.
    pub fn remove_modifier_stack(&mut self, index: usize) -> Result<(), String> {
        let source = self
            .objects
            .get(index)
            .and_then(|object| object.modifiers.as_ref())
            .map(|stack| stack.source.clone())
            .ok_or("This object has no modifier stack.")?;
        self.transaction(|doc| {
            let object = &mut doc.objects[index];
            object.cells = source;
            object.modifiers = None;
            Ok(())
        })?;
        self.clear_picked();
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        self.status = "Removed the modifier stack; the source is back.".into();
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/modifiers.rs"]
mod tests;
