//! Pointer, camera orbit, and tool strokes.

use std::collections::{HashMap, HashSet};

use glam::Vec3;

use super::geom::*;
use super::*;

impl Session {
    pub(crate) fn pointer(
        &mut self,
        PointerInput {
            inside,
            primary_down,
            primary_pressed,
            primary_released,
            secondary_down,
            secondary_pressed,
            middle_down,
            middle_pressed,
            space,
            delta,
            scroll,
            ray,
        }: PointerInput,
        drag: &ToolDrag,
        command: bool,
        alt: bool,
    ) {
        let world_ray = ray;
        self.settle_strand_tool();
        let aimed = world_ray.and_then(|(origin, dir)| self.pick_object(origin, dir));
        let ray = self.local_ray(world_ray);
        if inside && scroll.abs() > 0.0 {
            self.distance =
                (self.distance * (1.0 - scroll * 0.0014)).clamp(2.0, framing::MAX_DISTANCE);
        }

        if secondary_pressed && inside {
            self.grab = Grab::Orbit;
        } else if middle_pressed && inside {
            self.grab = Grab::Pan;
        } else if primary_pressed && inside {
            // Alt-click copies the voxel's palette index, as in MagicaVoxel.
            // The phone has no Alt key: a long-press on the color swatch arms
            // the same sample for the next tap.
            if alt || self.sample_armed {
                if self.sample_color(ray) {
                    self.sample_armed = false;
                }
                self.grab = Grab::None;
            } else if space {
                self.grab = Grab::Pan;
            } else if self.editor_mode == EditorMode::Object {
                if self.render_mode != RenderMode::Edit {
                    self.grab = Grab::None;
                    self.status = self.blocked_reason();
                } else if self.instance_scatter.brush {
                    self.grab = if self.brush_press(world_ray) {
                        Grab::ObjectBrush
                    } else {
                        Grab::None
                    };
                } else {
                    match self.begin_object_move(world_ray, drag.shift) {
                        ObjectPress::Drag => self.grab = Grab::Object,
                        ObjectPress::Marquee => self.grab = Grab::ObjectMarquee,
                        ObjectPress::Idle => self.grab = Grab::None,
                    }
                }
            } else if self.strand_tool_active() {
                // Points go on any surface, so another object under the
                // pointer does not become active.
                self.grab = if self.strand_press(world_ray, drag.shift) {
                    Grab::Strand
                } else {
                    Grab::None
                };
            } else if let Some((index, _)) = aimed.filter(|(index, _)| *index != self.selected) {
                self.select_object(index);
                self.grab = Grab::None;
            } else if command && self.begin_move(ray) {
                self.grab = Grab::Move;
            } else if self.can_edit() {
                self.grab = Grab::Paint;
                self.checkpoint();
                if self.status_is_blocked() {
                    self.status = idle().into();
                }
            } else if self.can_select() {
                self.grab = Grab::Select;
                self.begin_select(ray);
            } else {
                self.grab = Grab::None;
                self.status = self.blocked_reason();
            }
        }

        match self.grab {
            Grab::Orbit if secondary_down => self.orbit(delta.x, delta.y),
            Grab::Pan if middle_down || primary_down => self.pan(delta.x, delta.y),
            Grab::Paint if primary_down => {
                let epoch = self.mesh_epoch;
                self.apply_stroke(ray, drag);
                if self.mesh_epoch != epoch {
                    self.preview_linked_stroke();
                }
            }
            Grab::Select if primary_down => self.drag_select(ray),
            Grab::Move if primary_down => self.drag_move(ray),
            Grab::Object if primary_down => self.drag_object(world_ray),
            Grab::Strand if primary_down => self.strand_drag(world_ray),
            Grab::ObjectBrush if primary_down => self.brush_drag(world_ray),
            _ => {}
        }
        if primary_released && self.grab == Grab::ObjectBrush {
            self.brush_drag(world_ray);
            self.brush_release();
            self.grab = Grab::None;
        }

        if primary_released && self.grab == Grab::Paint {
            // The release frame is not "down", but it carries the end of the drag.
            self.apply_stroke(ray, drag);
            if self.tool == Tool::Tube {
                self.finish_tube_drag();
            }
            if self.tool == Tool::Sculpt {
                self.finish_sculpt();
            }
            self.stroke = None;
            self.commit();
            self.grab = Grab::None;
        }
        if primary_released && self.grab == Grab::Strand {
            self.strand_drag(world_ray);
            self.strand_release();
            self.grab = Grab::None;
        }
        if primary_released && self.grab == Grab::Select {
            self.finish_select(ray, drag);
            self.grab = Grab::None;
        }
        if primary_released && self.grab == Grab::Move {
            self.drag_move(ray);
            self.move_drag = None;
            self.commit();
            self.grab = Grab::None;
        }
        if primary_released && self.grab == Grab::Object {
            self.drag_object(world_ray);
            let changed = self.object_drag.as_ref().is_some_and(|drag| drag.changed);
            self.object_drag = None;
            if changed {
                self.commit();
            }
            self.grab = Grab::None;
        }
        if primary_released && self.grab == Grab::ObjectMarquee {
            if let Some(band) = &drag.object_band {
                self.finish_object_band(band, drag.shift);
            }
            self.grab = Grab::None;
        }
        if !secondary_down && self.grab == Grab::Orbit {
            self.grab = Grab::None;
        }
        if !middle_down && !primary_down && self.grab == Grab::Pan {
            self.grab = Grab::None;
        }

        self.hover = None;
        if inside && self.grab != Grab::Orbit && self.grab != Grab::Pan {
            if let Some((origin, dir)) = ray {
                self.hover = raycast(&self.active().cells, origin, dir)
                    .or_else(|| self.ground_pick(origin, dir));
            }
        }
    }

    pub(super) fn can_select(&self) -> bool {
        matches!(
            self.tool,
            Tool::Marquee | Tool::BoxSelect | Tool::FloodSelect
        ) && self.editor_mode == EditorMode::Model
            && self.render_mode == RenderMode::Edit
    }

    pub(super) fn can_edit(&self) -> bool {
        self.edits_voxels()
            && self.editor_mode == EditorMode::Model
            && self.render_mode == RenderMode::Edit
    }

    pub(super) fn edits_voxels(&self) -> bool {
        matches!(
            self.tool,
            Tool::Brush
                | Tool::Line
                | Tool::Circle
                | Tool::Square
                | Tool::Box
                | Tool::Face
                | Tool::Generator
                | Tool::Tube
                | Tool::Sculpt
                | Tool::Mutator
        )
    }

    pub(super) fn status_is_blocked(&self) -> bool {
        self.status.contains("does not edit") || self.status.contains("Switch to Edit")
    }

    pub(super) fn blocked_reason(&self) -> String {
        if self.render_mode == RenderMode::Render {
            tr_mark!("Render mode shows the path-traced frame. Switch to Edit to change voxels.")
                .into()
        } else {
            tr_fmt!(
                "{0} does not edit voxels in this preview yet.",
                crate::i18n::Name(self.tool.name())
            )
        }
    }

    /// Drop a stroke in progress and put the voxels back, for when a second
    /// finger turns a one-finger stroke into a camera gesture.
    pub fn cancel_stroke(&mut self) {
        if self.grab == Grab::Paint {
            if let Some(before) = self.take_pending() {
                self.restore(before);
                self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
            }
            self.stroke = None;
            self.sculpt_stroke = None;
        }
        if self.grab == Grab::ObjectBrush {
            self.brush_cancel();
        }
        self.grab = Grab::None;
    }

    /// Two fingers orbit and pinch to zoom; three fingers pan. Deltas are in
    /// points, `zoom` is the pinch factor (above 1 spreads, so moves closer).
    pub fn touch_view(&mut self, orbit: glam::Vec2, zoom: f32, pan: glam::Vec2) {
        if orbit != glam::Vec2::ZERO {
            self.orbit(orbit.x, orbit.y);
        }
        if pan != glam::Vec2::ZERO {
            self.pan(pan.x, pan.y);
        }
        if zoom.is_finite() && zoom > 0.0 && zoom != 1.0 {
            self.distance = (self.distance / zoom).clamp(2.0, framing::MAX_DISTANCE);
        }
    }

    /// Anchor of a face stroke, so the viewport can turn mouse movement
    /// into an extrusion distance.
    pub fn stroke_face(&self) -> Option<(Cell, i32, i32)> {
        self.stroke
            .as_ref()
            .filter(|_| self.tool == Tool::Face)
            .map(|stroke| (stroke.anchor.cell, stroke.axis, stroke.sign))
    }

    pub(super) fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx * 0.008;
        self.pitch = (self.pitch + dy * 0.008).clamp(-1.15, 1.15);
    }

    pub(super) fn pan(&mut self, dx: f32, dy: f32) {
        let eye = self.eye();
        let forward = (self.target - eye).normalize_or_zero();
        let right = forward.cross(camera_up(forward)).normalize_or_zero();
        let up = right.cross(forward).normalize_or_zero();
        // The scene follows the pointer, so the target moves against it.
        let scale = self.distance * 0.0022;
        self.target += right * -dx * scale + up * dy * scale;
    }

    pub(super) fn apply_stroke(&mut self, ray: Option<(Vec3, Vec3)>, drag: &ToolDrag) {
        let Some((origin, dir)) = ray else {
            return;
        };
        if self.tool == Tool::Sculpt {
            self.sculpt_drag(origin, dir);
            return;
        }
        if self.tool == Tool::Brush {
            // Aim at the model as it was when the stroke began. A click spans
            // several frames, and aiming at the live cells would stack a voxel
            // on the one this stroke just added (or dig past the one it just
            // removed) on every frame. A drag paints one layer.
            let cells = match &self.stroke {
                Some(stroke) => &stroke.base,
                None => &self.active().cells,
            };
            let hit = raycast(cells, origin, dir).or_else(|| self.ground_pick(origin, dir));
            if let Some(hit) = hit {
                if self.stroke.is_none() {
                    self.begin_stroke(hit);
                }
                self.stamp(hit);
            }
        } else {
            self.preview_tool(origin, dir, &drag.rays, drag.face_steps);
        }
    }

    pub(super) fn preview_tool(
        &mut self,
        origin: Vec3,
        dir: Vec3,
        rays: &[(Vec3, Vec3)],
        face_steps: i32,
    ) {
        let hit = self.pick_for_stroke(origin, dir);
        let Some(hit) = hit else {
            return;
        };
        if self.stroke.is_none() {
            self.begin_stroke(hit);
        }
        let Some(stroke) = self.stroke.as_ref() else {
            return;
        };
        let end = self.place(hit);
        let stamp = self.drag_stamp();
        if stroke.key == Some((end, face_steps, stamp)) {
            return;
        }
        let anchor = self.place(stroke.anchor);
        let axis = stroke.axis;
        let sign = stroke.sign;
        let seeds = stroke.seeds.clone();
        let base = stroke.base.clone();
        let stroke_id = stroke.id;
        let centers = match self.tool {
            Tool::Line if self.line_mode == LineMode::Project && !rays.is_empty() => {
                self.project_line(&base, rays)
            }
            Tool::Line => crate::tools::bresenham(anchor, end),
            Tool::Circle => {
                crate::tools::circle(anchor, end, axis, self.circle_fill, self.circle_even)
            }
            Tool::Square => {
                crate::tools::square(anchor, end, axis, self.square_fill, self.square_even)
            }
            Tool::Box => crate::tools::cube(anchor, end, self.box_fill),
            Tool::Face => {
                let steps = if self.tool_mode == ToolMode::Add {
                    if face_steps == 0 {
                        1
                    } else {
                        face_steps
                    }
                } else {
                    face_steps.abs().max(1)
                };
                let outward = self.tool_mode == ToolMode::Add && steps > 0;
                let n = steps.abs();
                crate::tools::extrude(&seeds, axis, sign, n, outward)
            }
            Tool::Generator | Tool::Tube => Vec::new(),
            Tool::Mutator => {
                let offsets = footprint(self.brush_size, self.brush_shape, self.brush_3d);
                let mapped = map_footprint(&offsets, axis);
                crate::tools::foliage(
                    &base,
                    hit.cell,
                    &mapped,
                    self.foliage_seed.clamp(1, 255) as u8,
                    self.foliage_density.clamp(0.0, 1.0),
                    stroke_id,
                )
            }
            _ => Vec::new(),
        };
        if self.tool == Tool::Tube {
            self.preview_tube(base, anchor, end);
            if let Some(stroke) = self.stroke.as_mut() {
                stroke.key = Some((end, face_steps, stamp));
            }
            return;
        }
        let edits = if self.tool == Tool::Generator {
            let min = (
                anchor.0.min(end.0),
                anchor.1.min(end.1),
                anchor.2.min(end.2),
            );
            let max = (
                anchor.0.max(end.0),
                anchor.1.max(end.1),
                anchor.2.max(end.2),
            );
            // The panel's options as MCP generate arguments, through the
            // same check and generator as the tool.
            let mut extra = super::op_args::OpArgs::new();
            for (key, value) in ["x0", "y0", "z0", "x1", "y1", "z1"]
                .into_iter()
                .zip([min.0, min.1, min.2, max.0, max.1, max.2])
            {
                extra.insert(key.into(), value.into());
            }
            extra.insert("palette".into(), self.active_slot.into());
            match self
                .op_call("generate", extra)
                .and_then(|args| crate::remote::generate_cells(&args))
            {
                Ok(filled) => filled,
                Err(error) => {
                    self.status = tr_fmt!("Generator: {0}.", error);
                    Vec::new()
                }
            }
        } else if self.tool == Tool::Mutator {
            let seed = self.foliage_seed.clamp(1, 255) as u8;
            centers.into_iter().map(|cell| (cell, seed)).collect()
        } else if self.tool == Tool::Face {
            centers
                .into_iter()
                .map(|cell| {
                    let slot = if self.tool_mode == ToolMode::Add && face_steps < 0 {
                        0
                    } else if self.face_with == FaceWith::Geometry
                        && self.tool_mode == ToolMode::Add
                    {
                        let back = match axis {
                            0 => (-sign, 0, 0),
                            1 => (0, -sign, 0),
                            _ => (0, 0, -sign),
                        };
                        let mut cursor = cell;
                        for _ in 0..64 {
                            if seeds.contains(&cursor) {
                                break;
                            }
                            cursor = crate::tools::add(cursor, back);
                        }
                        base.get(&cursor).copied().unwrap_or(self.active_slot)
                    } else {
                        self.paint_slot()
                    };
                    (cell, slot)
                })
                .collect()
        } else {
            let expanded = expand_centers(
                &centers,
                &footprint(self.brush_size, self.brush_shape, self.brush_3d),
                axis,
            );
            expanded
                .into_iter()
                .map(|cell| (cell, self.paint_slot()))
                .collect()
        };
        self.write_preview(base, edits);
        if let Some(stroke) = self.stroke.as_mut() {
            stroke.key = Some((end, face_steps, stamp));
        }
    }

    /// One Tube drag: a tube from `anchor` to `end`, or with Chain on, the
    /// chain so far plus `end`, drawn over the cells from before the chain.
    fn preview_tube(&mut self, base: Cells, anchor: Cell, end: Cell) {
        let point = |cell: Cell, radius: f32| crate::tools::TubePoint {
            at: [f64::from(cell.0), f64::from(cell.1), f64::from(cell.2)],
            radius: f64::from(radius),
        };
        let continuing = self.tube_chain
            && !self.tube_points.is_empty()
            && self.tube_after.as_ref() == Some(&base);
        let (points, under) = if continuing {
            let mut points = self.tube_points.clone();
            points.push(point(end, self.tube_end));
            (points, self.tube_base.clone().unwrap_or(base))
        } else {
            (
                vec![point(anchor, self.tube_start), point(end, self.tube_end)],
                base,
            )
        };
        let edits = match self.tube_cells(&points) {
            Ok(edits) => edits,
            Err(err) => {
                self.status = err;
                return;
            }
        };
        self.tube_preview = Some((points, under.clone()));
        self.write_preview(under, edits);
    }

    /// The cells of a tube through `points` with the Tube tool's options
    /// (`op_args["fill_tube"]`) and colours: the arguments of an MCP
    /// `fill_tube` call, checked and parsed by the same code
    /// ([`Session::op_call`], `remote::tube_writes`).
    pub(crate) fn tube_cells(
        &self,
        points: &[crate::tools::TubePoint],
    ) -> Result<Vec<(Cell, u8)>, String> {
        let mut extra = super::op_args::OpArgs::new();
        let points: Vec<_> = points
            .iter()
            .map(|point| {
                let [x, y, z] = point.at;
                serde_json::json!([x, y, z, point.radius])
            })
            .collect();
        extra.insert("points".into(), points.into());
        // A pattern lays out the active slot and the second slot; Remove
        // erases with both.
        let patterned = !self.op_arg("fill_tube", "pattern").is_null();
        if patterned && self.tool_mode != ToolMode::Remove {
            let second = self.tube_second.clamp(1, 255);
            extra.insert(
                "palettes".into(),
                serde_json::json!([self.paint_slot(), second]),
            );
        } else {
            extra.insert("palette".into(), self.paint_slot().into());
        }
        let args = self.op_call("fill_tube", extra)?;
        Ok(crate::remote::tube_writes(&args)?
            .into_iter()
            .map(|(x, y, z, slot)| ((x, y, z), slot as u8))
            .collect())
    }

    /// The end of a Tube drag: with Chain on, its points become the chain.
    fn finish_tube_drag(&mut self) {
        let preview = self.tube_preview.take();
        if !self.tube_chain {
            self.finish_tube();
            return;
        }
        if let Some((points, under)) = preview {
            self.tube_points = points;
            self.tube_base = Some(under);
            self.tube_after = Some(self.active().cells.clone());
        }
    }

    /// Forget the Tube chain. The next drag starts a new tube.
    pub fn finish_tube(&mut self) {
        self.tube_points.clear();
        self.tube_base = None;
        self.tube_after = None;
        self.tube_preview = None;
    }

    pub(super) fn begin_stroke(&mut self, hit: Hit) {
        let (axis, sign) = face_axis(hit.normal);
        let base = self.active().cells.clone();
        let seeds = if self.tool == Tool::Face {
            if base.contains_key(&hit.cell) {
                let match_color = if self.face_extrude == FaceExtrude::Color {
                    base.get(&hit.cell).copied().unwrap_or(0)
                } else {
                    0
                };
                crate::tools::flood_face(&base, hit.cell, axis, sign, match_color, self.face_eight)
            } else if let Some((min, max)) = cell_bounds(base.keys().copied()) {
                let (u_axis, v_axis) = crate::tools::plane_axes(axis);
                let flooded = crate::tools::flood_empty(
                    &base,
                    hit.cell,
                    axis,
                    [
                        crate::tools::coord(min, u_axis),
                        crate::tools::coord(max, u_axis),
                    ],
                    [
                        crate::tools::coord(min, v_axis),
                        crate::tools::coord(max, v_axis),
                    ],
                    self.face_eight,
                );
                let back = crate::tools::axis_delta(axis, -sign);
                flooded
                    .into_iter()
                    .map(|cell| crate::tools::add(cell, back))
                    .collect()
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };
        self.stroke_serial = self.stroke_serial.wrapping_add(1);
        self.stroke = Some(Stroke {
            anchor: hit,
            base,
            seeds,
            axis,
            sign,
            id: self.stroke_serial,
            key: None,
        });
    }

    pub(super) fn pick_for_stroke(&self, origin: Vec3, dir: Vec3) -> Option<Hit> {
        let cells = if let Some(stroke) = &self.stroke {
            &stroke.base
        } else {
            &self.active().cells
        };
        if let Some(hit) = raycast(cells, origin, dir) {
            return Some(hit);
        }
        if let Some(stroke) = &self.stroke {
            return plane_hit(origin, dir, stroke.anchor);
        }
        if self.tool == Tool::Face {
            if let Some(hit) = wall_hit(cells, origin, dir) {
                return Some(hit);
            }
        }
        self.ground_pick(origin, dir)
    }

    /// The ground a placing tool falls back to when its ray misses every
    /// voxel, so an empty object can get its first one. Only Add mode with a
    /// tool that places voxels: there is nothing on the ground to remove or
    /// paint, and the other tools aim at cells that exist.
    pub(super) fn ground_pick(&self, origin: Vec3, dir: Vec3) -> Option<Hit> {
        let places = matches!(
            self.tool,
            Tool::Brush | Tool::Line | Tool::Circle | Tool::Square | Tool::Box | Tool::Face
        );
        if self.tool_mode == ToolMode::Add && places {
            ground_hit(origin, dir)
        } else {
            None
        }
    }

    pub(super) fn project_line(
        &self,
        base: &HashMap<Cell, u8>,
        rays: &[(Vec3, Vec3)],
    ) -> Vec<Cell> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for (origin, dir) in rays {
            // The drag's rays are world rays; the base is local cells.
            let (origin, dir) = self.ray_to_local(self.selected, *origin, *dir);
            let Some(hit) = raycast(base, origin, dir) else {
                continue;
            };
            let cell = self.place(hit);
            if seen.insert(cell) {
                out.push(cell);
            }
        }
        out
    }

    pub(super) fn place(&self, hit: Hit) -> Cell {
        match self.tool_mode {
            ToolMode::Add => crate::tools::add(hit.cell, hit.normal),
            ToolMode::Remove | ToolMode::Paint => hit.cell,
        }
    }

    pub(super) fn paint_slot(&self) -> u8 {
        match self.tool_mode {
            ToolMode::Remove => 0,
            ToolMode::Add | ToolMode::Paint => self.active_slot,
        }
    }

    pub(crate) fn write_preview(&mut self, base: Cells, mut edits: Vec<(Cell, u8)>) {
        if let Some(mirror) = self.edit.viewport_mirror.plane(&base) {
            let mirrored: Vec<(Cell, u8)> = edits
                .iter()
                .map(|(cell, slot)| (mirror.cell(*cell), *slot))
                .collect();
            edits.extend(mirrored);
        }
        let mode = if self.tool == Tool::Mutator {
            ToolMode::Add
        } else {
            self.tool_mode
        };
        // Which edited cells the base had, read before `base` becomes the
        // result, so the base is not copied a second time.
        let had: Vec<bool> = edits
            .iter()
            .map(|(cell, _)| base.contains_key(cell))
            .collect();
        let mut next = base;
        for ((cell, slot), had) in edits.into_iter().zip(had) {
            match mode {
                ToolMode::Add => {
                    if slot == 0 {
                        next.remove(&cell);
                    } else if !had {
                        next.insert(cell, slot);
                    }
                }
                ToolMode::Remove => {
                    next.remove(&cell);
                }
                ToolMode::Paint => {
                    if had && slot != 0 {
                        next.insert(cell, slot);
                    }
                }
            }
        }
        if next != self.active().cells {
            self.active_mut().cells = next;
            self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        }
    }

    pub(super) fn drag_stamp(&self) -> u64 {
        let mode = match self.tool_mode {
            ToolMode::Add => 1u64,
            ToolMode::Remove => 2,
            ToolMode::Paint => 3,
        };
        let mut h = mode;
        h = h
            .wrapping_mul(16777619)
            .wrapping_add(self.brush_size as u64);
        h = h
            .wrapping_mul(16777619)
            .wrapping_add(self.active_slot as u64);
        h = h
            .wrapping_mul(16777619)
            .wrapping_add(self.circle_fill as u64);
        h = h.wrapping_mul(16777619).wrapping_add(self.box_fill as u64);
        for value in [self.tube_start, self.tube_end] {
            h = h
                .wrapping_mul(16777619)
                .wrapping_add(u64::from(value.to_bits()));
        }
        h = h
            .wrapping_mul(16777619)
            .wrapping_add((self.tube_second as u64) << 8 | self.tube_chain as u64);
        // Every tool's panel options, as the MCP arguments they are.
        for (tool, args) in &self.op_args {
            for byte in tool
                .bytes()
                .chain(serde_json::to_string(args).unwrap_or_default().into_bytes())
            {
                h = h.wrapping_mul(16777619).wrapping_add(u64::from(byte));
            }
        }
        h = h
            .wrapping_mul(16777619)
            .wrapping_add(self.foliage_seed as u64);
        h
    }

    pub(super) fn stamp(&mut self, hit: Hit) {
        let base = match self.tool_mode {
            ToolMode::Add => (
                hit.cell.0 + hit.normal.0,
                hit.cell.1 + hit.normal.1,
                hit.cell.2 + hit.normal.2,
            ),
            ToolMode::Remove | ToolMode::Paint => hit.cell,
        };
        let axis = if hit.normal.0 != 0 {
            0
        } else if hit.normal.1 != 0 {
            1
        } else {
            2
        };
        let slot = match self.tool_mode {
            ToolMode::Remove => 0,
            ToolMode::Add | ToolMode::Paint => self.active_slot,
        };
        let mirror = self.edit.viewport_mirror.plane(&self.active().cells);
        let mut changed = false;
        for (u, v, w) in footprint(self.brush_size, self.brush_shape, self.brush_3d) {
            let (dx, dy, dz) = match axis {
                0 => (w, u, v),
                1 => (u, w, v),
                _ => (u, v, w),
            };
            let cell = (base.0 + dx, base.1 + dy, base.2 + dz);
            changed |= self.write_cell(cell, slot);
            if let Some(mirror) = mirror {
                changed |= self.write_cell(mirror.cell(cell), slot);
            }
        }
        if changed {
            self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        }
    }

    pub(super) fn write_cell(&mut self, cell: Cell, slot: u8) -> bool {
        let map = &mut self.active_mut().cells;
        if slot == 0 {
            map.remove(&cell).is_some()
        } else if map.get(&cell).copied() == Some(slot) {
            false
        } else {
            map.insert(cell, slot);
            true
        }
    }
}
