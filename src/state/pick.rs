//! Marquee, box, and flood selection, plus keyboard shortcuts.

use std::collections::{HashMap, HashSet};

use glam::Vec3;

use super::geom::*;
use super::*;

use super::selection::Cmd;

impl Session {
    /// Take Tab out of a frame's input for [`Self::take_keys`], where it
    /// switches the mode. egui would move the keyboard's focus to a button
    /// besides, and that button then has every other key.
    pub fn take_tab(&mut self, events: &mut Vec<egui::Event>) {
        events.retain(|event| match event {
            egui::Event::Key {
                key: egui::Key::Tab,
                pressed,
                ..
            } => {
                self.tab_pressed |= pressed;
                false
            }
            _ => true,
        });
    }

    pub fn deselect(&mut self) {
        if self.picked.is_empty() {
            return;
        }
        self.clear_picked();
        self.status = idle().into();
    }

    pub fn brush_cell_count(&self) -> i32 {
        footprint(self.brush_size, self.brush_shape, self.brush_3d).len() as i32
    }

    pub fn take_keys(&mut self, ctx: &egui::Context) {
        let tab = std::mem::take(&mut self.tab_pressed);
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let object_mode = self.editor_mode == EditorMode::Object;
        let strand = self.strand_tool_active();
        let mut cmd: Option<Cmd> = None;
        // On macOS the application menu owns the menu shortcuts. Consuming
        // them here as well would undo or save twice when AppKit also delivers
        // the key to the window.
        let menu_shortcuts = !crate::menu::native();
        let picked = !self.picked.is_empty();
        ctx.input_mut(|i| {
            let command = i.modifiers.command;
            let action = if menu_shortcuts {
                crate::menu::consume_shortcut(i, picked)
            } else {
                crate::menu::consume_window_key(i)
            };
            if let Some(action) = action {
                cmd = Some(Cmd::Menu(action));
            } else if tab {
                cmd = Some(Cmd::Tab);
            } else if let Some(tool) = Tool::ALL
                .into_iter()
                .find(|tool| !command && i.key_pressed(tool.key()))
            {
                cmd = Some(Cmd::Tool(tool));
            } else if !object_mode && !command && i.key_pressed(egui::Key::T) {
                cmd = Some(Cmd::Mode(ToolMode::Add));
            } else if !object_mode && !command && i.key_pressed(egui::Key::R) {
                cmd = Some(Cmd::Mode(ToolMode::Remove));
            } else if !object_mode && !command && i.key_pressed(egui::Key::G) {
                cmd = Some(Cmd::Mode(ToolMode::Paint));
            } else if object_mode
                && !command
                && !i.modifiers.alt
                && !i.modifiers.ctrl
                && (i.key_pressed(egui::Key::X)
                    || i.key_pressed(egui::Key::Y)
                    || i.key_pressed(egui::Key::Z))
            {
                let axis = if i.key_pressed(egui::Key::X) {
                    Axis::X
                } else if i.key_pressed(egui::Key::Y) {
                    Axis::Y
                } else {
                    Axis::Z
                };
                cmd = Some(if i.modifiers.shift {
                    Cmd::FlipObject(axis)
                } else {
                    Cmd::RotateObject(axis)
                });
            } else if let Some(key) = (strand && !command)
                .then(|| {
                    [
                        egui::Key::Enter,
                        egui::Key::Escape,
                        egui::Key::Delete,
                        egui::Key::Backspace,
                    ]
                    .into_iter()
                    .find(|key| i.key_pressed(*key))
                })
                .flatten()
            {
                cmd = Some(Cmd::Strand(key));
            } else if !command
                && (i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace))
            {
                cmd = Some(Cmd::DeletePicked);
            }
        });
        match cmd {
            Some(Cmd::Menu(action)) => action.run(self, ctx),
            Some(Cmd::Tab) => {
                self.editor_mode = if self.editor_mode == EditorMode::Model {
                    EditorMode::Object
                } else {
                    EditorMode::Model
                };
            }
            Some(Cmd::Tool(tool)) => self.tool = tool,
            Some(Cmd::Mode(mode)) => self.tool_mode = mode,
            Some(Cmd::DeletePicked) => self.delete_picked(),
            Some(Cmd::RotateObject(axis)) => self.rotate_object(axis, false),
            Some(Cmd::FlipObject(axis)) => self.flip_object(axis),
            Some(Cmd::Strand(egui::Key::Enter)) => self.finish_strand(),
            Some(Cmd::Strand(egui::Key::Escape)) => self.cancel_strand(),
            Some(Cmd::Strand(_)) => self.delete_strand_part(),
            None => {}
        }
    }

    pub(super) fn clear_picked(&mut self) {
        if self.picked.is_empty() {
            return;
        }
        self.picked.clear();
        self.selection_epoch = self.selection_epoch.wrapping_add(1);
    }

    pub(super) fn set_picked(&mut self, next: HashSet<Cell>) {
        if next == self.picked {
            return;
        }
        self.picked = next;
        self.note_selection();
    }

    pub(super) fn note_selection(&mut self) {
        self.selection_epoch = self.selection_epoch.wrapping_add(1);
        let n = self.picked.len();
        self.status = if n == 0 {
            idle().into()
        } else {
            tr_fmt!("{0} voxels selected.", n)
        };
    }

    pub(super) fn begin_select(&mut self, ray: Option<(Vec3, Vec3)>) {
        match self.tool {
            Tool::FloodSelect => {
                if let Some(hit) = self.hit_cell(ray) {
                    self.flood_at(hit);
                } else {
                    self.set_picked(HashSet::new());
                }
            }
            Tool::BoxSelect => {
                self.select_anchor = self.hit_cell(ray);
                if self.select_anchor.is_none() {
                    self.set_picked(HashSet::new());
                } else {
                    self.drag_box(ray);
                }
            }
            Tool::Marquee => {}
            _ => {}
        }
    }

    pub(super) fn drag_select(&mut self, ray: Option<(Vec3, Vec3)>) {
        if self.tool == Tool::BoxSelect {
            self.drag_box(ray);
        }
    }

    pub(super) fn finish_select(&mut self, ray: Option<(Vec3, Vec3)>, drag: &ToolDrag) {
        match self.tool {
            Tool::Marquee => {
                if let Some(cells) = &drag.marquee {
                    self.set_picked(cells.iter().copied().collect());
                }
            }
            Tool::BoxSelect => self.drag_box(ray),
            _ => {}
        }
        self.select_anchor = None;
    }

    pub(super) fn drag_box(&mut self, ray: Option<(Vec3, Vec3)>) {
        let Some(anchor) = self.select_anchor else {
            return;
        };
        let Some(end) = self.hit_cell(ray) else {
            return;
        };
        self.set_picked(cells_in_aabb(&self.active().cells, anchor, end));
    }

    pub(super) fn flood_at(&mut self, seed: Cell) {
        let Some(&slot) = self.active().cells.get(&seed) else {
            self.set_picked(HashSet::new());
            return;
        };
        self.set_picked(flood_same(&self.active().cells, seed, slot));
    }

    pub(super) fn local_ray(&self, ray: Option<(Vec3, Vec3)>) -> Option<(Vec3, Vec3)> {
        let (origin, dir) = ray?;
        Some(self.ray_to_local(self.selected, origin, dir))
    }

    pub(super) fn pick_object(&self, origin: Vec3, dir: Vec3) -> Option<(usize, Hit)> {
        let mut best: Option<(f32, usize, Hit)> = None;
        for (index, object) in self.objects.iter().enumerate() {
            if object.hidden {
                continue;
            }
            let (local, local_dir) = self.ray_to_local(index, origin, dir);
            if let Some(hit) = raycast(&object.cells, local, local_dir) {
                let center = self.object_to_world(index).transform_point3(Vec3::new(
                    hit.cell.0 as f32 + 0.5,
                    hit.cell.1 as f32 + 0.5,
                    hit.cell.2 as f32 + 0.5,
                ));
                let distance = (center - origin).length_squared();
                if best.is_none_or(|(so_far, _, _)| distance < so_far) {
                    best = Some((distance, index, hit));
                }
            }
            if let Some((distance, hit)) = self.pick_strand(index, origin, dir) {
                if best.is_none_or(|(so_far, _, _)| distance < so_far) {
                    best = Some((distance, index, hit));
                }
            }
        }
        best.map(|(_, index, hit)| (index, hit))
    }

    /// The nearest strand box of one object under a world ray: the squared
    /// distance to the hit and the local cell just inside the face it hit,
    /// with that face's normal rounded to an axis.
    pub(super) fn pick_strand(&self, index: usize, origin: Vec3, dir: Vec3) -> Option<(f32, Hit)> {
        let dir = dir.normalize_or_zero();
        let mut best: Option<(f32, Vec3)> = None;
        for b in self.strand_world_boxes(index) {
            if let Some((t, normal)) = crate::tools::ray_box(&b.inverse, &b.matrix, origin, dir) {
                if t > 0.0 && best.is_none_or(|(so_far, _)| t < so_far) {
                    best = Some((t, normal));
                }
            }
        }
        let (t, normal) = best?;
        let point = origin + dir * t;
        let to_local = self.object_to_world(index).inverse();
        let local = to_local.transform_point3(point - normal * 1.0e-3);
        let n = to_local.transform_vector3(normal);
        let a = n.abs();
        let axis = if a.x >= a.y && a.x >= a.z {
            0
        } else if a.y >= a.z {
            1
        } else {
            2
        };
        let mut step = [0, 0, 0];
        step[axis] = if n[axis] >= 0.0 { 1 } else { -1 };
        Some((
            t * t,
            Hit {
                cell: (
                    local.x.floor() as i32,
                    local.y.floor() as i32,
                    local.z.floor() as i32,
                ),
                normal: (step[0], step[1], step[2]),
            },
        ))
    }

    /// Copy the palette index of the voxel under `ray` into the active slot.
    /// A miss leaves the slot alone. Nothing is checkpointed.
    pub(super) fn sample_color(&mut self, ray: Option<(Vec3, Vec3)>) -> bool {
        let Some((origin, dir)) = ray else {
            return false;
        };
        let Some((index, hit)) = self.pick_object(origin, dir) else {
            return false;
        };
        let Some(&slot) = self.objects[index].cells.get(&hit.cell) else {
            return false;
        };
        if slot == 0 {
            return false;
        }
        self.select_palette_slot(slot, false);
        self.status = tr_fmt!("Color {0}.", slot);
        true
    }

    pub(super) fn hit_cell(&self, ray: Option<(Vec3, Vec3)>) -> Option<Cell> {
        let (origin, dir) = ray?;
        raycast(&self.active().cells, origin, dir).map(|hit| hit.cell)
    }

    pub(super) fn map_picked(&mut self, mut map: impl FnMut(Cell) -> Cell) {
        if self.picked.is_empty() {
            return;
        }
        self.checkpoint();
        let cells = std::mem::take(&mut self.active_mut().cells);
        let picked = std::mem::take(&mut self.picked);
        let mut next = HashMap::with_capacity(cells.len());
        for (cell, slot) in &cells {
            if !picked.contains(cell) {
                next.insert(*cell, *slot);
            }
        }
        let mut moved = HashSet::with_capacity(picked.len());
        for (cell, slot) in cells {
            if picked.contains(&cell) {
                let at = map(cell);
                next.insert(at, slot);
                moved.insert(at);
            }
        }
        *self.active_mut().cells = next;
        self.picked = moved;
        self.commit();
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        self.note_selection();
    }
}
