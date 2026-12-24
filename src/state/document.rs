//! New session, palette edits, materials, and the camera frame.

use std::collections::{HashMap, HashSet};

use glam::Vec3;

use super::geom::*;
use super::vox::*;
use super::*;

/// Render mode's Samples in a new session. A phone GPU traces a full-screen
/// frame at a few seconds a sample (an Adreno 506: about 7 s), so phones and
/// tablets start at 16, the strip's lowest step, and leave the rest to the
/// denoiser; the desktop keeps 1024.
fn default_samples() -> i32 {
    let phone = match () {
        #[cfg(target_arch = "wasm32")]
        () => crate::mobile::touch_only(),
        #[cfg(not(target_arch = "wasm32"))]
        () => cfg!(any(target_os = "android", target_os = "ios")),
    };
    if phone {
        16
    } else {
        1024
    }
}

/// A new document's light: a sun over a sky at half strength, so a render
/// shows each cube's lit and shaded faces and a shadow. A sky alone lights
/// every face alike.
pub const DEFAULT_SUN: f32 = 2.0;
const DEFAULT_SKY: f32 = 0.5;

impl Session {
    pub fn new() -> Self {
        let mut session = Self {
            tool: Tool::Brush,
            tool_mode: ToolMode::Add,
            brush_size: 1,
            brush_shape: BrushShape::Square,
            brush_3d: true,
            line_mode: LineMode::Straight,
            circle_fill: false,
            circle_even: false,
            square_fill: false,
            square_even: false,
            box_fill: false,
            face_extrude: FaceExtrude::Color,
            face_with: FaceWith::Geometry,
            face_eight: false,
            foliage_seed: 1,
            foliage_density: 0.30,
            tube_start: 3.0,
            tube_end: 1.0,
            tube_chain: false,
            strand_tool: Default::default(),
            skin_cache: Default::default(),
            tube_second: 1,
            tube_points: Vec::new(),
            op_args: Self::panel_op_args(),
            instance_scatter: Default::default(),
            terrain_roads: String::new(),
            tube_base: None,
            tube_after: None,
            tube_preview: None,
            break_panel: BreakPanel::default(),
            scatter_panel: ScatterPanel::default(),
            sheet_reference: None,
            preview_overlay: false,
            preview_counts_label: false,
            preview_lighting: crate::lighting::VIEWPORT.into(),
            preview_lighting_file: None,
            camera_presets_file: None,
            placement_yaw: 0.0,
            variants_replace: false,
            stone: StonePanels::default(),
            organic: OrganicPanels::default(),
            sculpt: SculptBrush::default(),
            sculpt_stroke: None,
            silhouette: SilhouettePanels::default(),
            edit: EditPanels::default(),
            import: ImportPanel::default(),
            smooth_iterations: crate::ops::default_i32("smooth", "iterations"),
            smooth_fill_at: crate::ops::default_i32("smooth", "fillAt"),
            smooth_remove_at: crate::ops::default_i32("smooth", "removeAt"),
            palette: default_palette(),
            materials: [Material::default(); 256],
            active_slot: 36,
            sample_armed: false,
            objects: Vec::new(),
            selected: 0,
            object_selection: vec![0],
            next_object: 2,
            path: None,
            name_hint: None,
            graph: None,
            skeleton: Skeleton::default(),
            pose: HashMap::new(),
            clips: Vec::new(),
            markers: Vec::new(),
            face_uv: None,
            selected_bone: None,
            orthographic: false,
            show_bones: false,
            view_bones: true,
            selected_clip: None,
            clip_draft: String::new(),
            clip_time: 0.0,
            playback: super::timeline::Playback::default(),
            selected_key: None,
            onion: super::timeline::Onion::default(),
            reach: super::ik::ReachPanel::default(),
            walk: super::walk::WalkPanel::default(),
            mirror_bones: false,
            export: crate::export::MeshExport {
                vertex_colors: false,
                merge: true,
                export_hidden: false,
                split_objects: false,
                object_pivots: false,
                color_atlas: false,
                ao_strength: 0.0,
                ao_radius: crate::bridge::DEFAULT_AO_RADIUS,
                ao_target: crate::export::AoTarget::Auto,
                bake: None,
                game_view: None,
                bevel: None,
                face_uv: Default::default(),
            },
            editor_mode: EditorMode::Model,
            render_mode: RenderMode::Edit,
            stochastic_gi: true,
            glass_mode: GlassMode::Probabilistic,
            max_samples: default_samples(),
            adaptive_sampling: crate::ops::default_bool("render", "adaptive"),
            noise_threshold: crate::ops::default_f32("render", "noiseThreshold"),
            adaptive_min_samples: crate::ops::default_i32("render", "minSamples"),
            render_one_frame: true,
            render_requested: true,
            render_frame_key: 0,
            render_settle_key: 0,
            render_settle_since: 0.0,
            aces: true,
            denoise: false,
            denoiser: crate::denoise::Denoiser::Auto,
            denoise_quality: crate::denoise::Quality::High,
            motion_preview: false,
            bevel_preview: false,
            bevel_mode: crate::bevel::BevelMode::Cubes,
            export_lod: crate::ops::default_i32("export_mesh", "lod") as u32,
            export_profile: None,
            export_budget: None,
            tileset_origin: "bottom_center",
            tileset_collision: true,
            project: None,
            export_lod_fill: crate::ops::default_f32("export_mesh", "lodFill").into(),
            script_error: String::new(),
            script_due: None,
            script_job: None,
            model_check: Default::default(),
            aperture: 0.0,
            focus_distance: 30.0,
            max_bounces: 5,
            power_weighted_nee: true,
            nee_ris: 8,
            direct_clamp: crate::trace::CLAMP_DIRECT,
            indirect_clamp: crate::trace::CLAMP_INDIRECT,
            bloom: false,
            bloom_threshold: crate::trace::BLOOM_THRESHOLD,
            bloom_intensity: crate::trace::BLOOM_INTENSITY,
            bloom_radius: crate::trace::BLOOM_RADIUS,
            ema_floor: 0.05,
            render_seed: 1,
            atmospheric_sky: false,
            sky_intensity: DEFAULT_SKY,
            horizon_softness: 3.0,
            sun_elevation: 30.0,
            sun_azimuth: 30.0,
            sun_disc: 30.0,
            sun_intensity: DEFAULT_SUN,
            sun_color: [1.0, 0.95, 0.85],
            render_background: None,
            render_background_pick: crate::trace::Background {
                top: [0x8e, 0xcb, 0xff],
                bottom: [0xff, 0xf1, 0xb8],
            },
            render_preview: None,
            render_key: 0,
            trace_on_gpu: false,
            render_save_path: None,
            render_save_seen: None,
            yaw: -0.8,
            pitch: 0.55,
            distance: 28.0,
            target: Vec3::new(0.0, 0.0, 4.0),
            mesh_epoch: 1,
            status: idle().into(),
            library_open: false,
            sprites_open: false,
            hover: None,
            picked: HashSet::new(),
            selection_epoch: 1,
            select_anchor: None,
            clipboard: None,
            move_drag: None,
            object_drag: None,
            hover_gizmo: None,
            stroke: None,
            stroke_serial: 1,
            grab: Grab::None,
            palette_slots: HashSet::from([36]),
            color_clipboard: None,
            palette_press: None,
            palette_current: None,
            palette_shift: false,
            palette_anchor: 36,
            pending: None,
            pending_deferred: Vec::new(),
            clean: None,
            unstored: false,
            saved_epoch: 0,
            saves: 0,
            gesture: false,
            modifier_job: None,
            undo: Vec::new(),
            undo_pushed: 0,
            load_warnings: Vec::new(),
            redo: Vec::new(),
            ui_regions: Vec::new(),
            tab_pressed: false,
            recent: load_recent(),
            asks_in_window: cfg!(target_arch = "wasm32"),
            file_request: None,
        };
        session.objects.push(Volume {
            name: "Tree".into(),
            cells: demo_tree().into(),
            translation: (0, 0, 0),
            box_min: (0, 0, 0),
            dims: (0, 0, 0),
            rot: ROT_IDENTITY,
            pivot: (0, 0, 0),
            model_dims: (0, 0, 0),
            hidden: false,
            file: None,
            bone: None,
            script: Default::default(),
            strands: Vec::new(),
            skin: None,
            modifiers: None,
            link: None,
            parent: None,
        });
        session.frame_camera();
        session.mark_clean();
        session
    }

    pub fn active(&self) -> &Volume {
        &self.objects[self.selected]
    }

    pub(super) fn active_mut(&mut self) -> &mut Volume {
        let i = self.selected.min(self.objects.len().saturating_sub(1));
        self.selected = i;
        &mut self.objects[i]
    }

    pub fn voxel_count(&self) -> usize {
        self.active().cells.len()
    }

    pub fn bounds(&self) -> Option<(Cell, Cell)> {
        let mut iter = self.active().cells.keys().copied();
        let first = iter.next()?;
        let mut min = first;
        let mut max = first;
        for c in iter {
            min.0 = min.0.min(c.0);
            min.1 = min.1.min(c.1);
            min.2 = min.2.min(c.2);
            max.0 = max.0.max(c.0);
            max.1 = max.1.max(c.1);
            max.2 = max.2.max(c.2);
        }
        Some((min, max))
    }

    pub fn world_bounds(&self) -> Option<(Cell, Cell)> {
        self.objects_bounds(0..self.objects.len())
    }

    /// The world box of the cells and strands of the objects `indices`.
    pub fn objects_bounds(&self, indices: impl IntoIterator<Item = usize>) -> Option<(Cell, Cell)> {
        let mut min = (i32::MAX, i32::MAX, i32::MAX);
        let mut max = (i32::MIN, i32::MIN, i32::MIN);
        let mut any = false;
        for index in indices {
            let Some(object) = self.objects.get(index) else {
                continue;
            };
            for cell in object.cells.keys() {
                any = true;
                let world = (
                    cell.0 + object.translation.0,
                    cell.1 + object.translation.1,
                    cell.2 + object.translation.2,
                );
                min.0 = min.0.min(world.0);
                min.1 = min.1.min(world.1);
                min.2 = min.2.min(world.2);
                max.0 = max.0.max(world.0);
                max.1 = max.1.max(world.1);
                max.2 = max.2.max(world.2);
            }
            for b in self.strand_world_boxes(index) {
                let (lo, hi) = b.aabb();
                any = true;
                min.0 = min.0.min(lo.x.floor() as i32);
                min.1 = min.1.min(lo.y.floor() as i32);
                min.2 = min.2.min(lo.z.floor() as i32);
                max.0 = max.0.max(hi.x.ceil() as i32 - 1);
                max.1 = max.1.max(hi.y.ceil() as i32 - 1);
                max.2 = max.2.max(hi.z.ceil() as i32 - 1);
            }
        }
        any.then_some((min, max))
    }

    pub fn size_xyz(&self) -> Option<(i32, i32, i32)> {
        let object = self.active();
        if stored_rotation(object) {
            return Some(object.model_dims);
        }
        let (_, dims) = resolved_box(object)?;
        Some((dims[0], dims[1], dims[2]))
    }

    pub fn document_label(&self) -> String {
        match &self.path {
            Some(p) => crate::paths::shown(p),
            None => self.name_hint.clone().unwrap_or_else(|| "Untitled".into()),
        }
    }

    /// The file name without its folder, for the narrow phone header.
    pub fn document_name(&self) -> String {
        match self.path.as_ref().and_then(|p| p.file_name()) {
            Some(name) => name.to_string_lossy().into_owned(),
            None => self.document_label(),
        }
    }

    /// Sway in x and bob in y. A still slot is `(0, 0)`.
    pub fn motion_uv(&self, slot: u8) -> [f32; 2] {
        let material = self.materials[slot as usize];
        match material.motion {
            Motion::Sway => [material.motion_amount, 0.0],
            Motion::Bob => [0.0, material.motion_amount],
            Motion::None => [0.0, 0.0],
        }
    }

    pub fn has_motion(&self) -> bool {
        self.materials
            .iter()
            .any(|material| material.motion != Motion::None)
    }

    pub fn color(&self, slot: u8) -> [u8; 3] {
        let c = self.palette[slot as usize];
        [c[0], c[1], c[2]]
    }

    /// The palette as MCP `cavity_tint` makes shades in it: every slot a
    /// cell of any object uses is taken.
    pub(crate) fn shades(&self) -> crate::tools::Shades {
        let mut used = [false; 256];
        used[0] = true;
        for object in &self.objects {
            for slot in object.cells.values() {
                used[*slot as usize] = true;
            }
        }
        crate::tools::Shades {
            colors: self.palette,
            materials: self.materials,
            used,
            created: Vec::new(),
        }
    }

    /// [`Session::shades`] of a new document: the default palette, no
    /// slot used.
    pub(crate) fn blank_shades() -> crate::tools::Shades {
        let mut used = [false; 256];
        used[0] = true;
        crate::tools::Shades {
            colors: default_palette(),
            materials: [Material::default(); 256],
            used,
            created: Vec::new(),
        }
    }

    /// A slot's colour and alpha, as MCP `set_palette`'s `a`.
    pub fn set_rgba(&mut self, slot: u8, next: [u8; 4]) {
        if slot == 0 {
            return;
        }
        if self.palette[slot as usize] == next {
            return;
        }
        self.palette[slot as usize] = next;
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
    }

    /// Remember the document before a color or material drag. A second call
    /// in the same gesture does nothing.
    pub fn begin_edit(&mut self) {
        self.checkpoint();
    }

    /// Push the color or material gesture if it changed anything.
    pub fn end_edit(&mut self) {
        self.commit();
    }

    pub fn palette_drag(&self) -> Option<((i32, i32), (i32, i32))> {
        Some((self.palette_press?, self.palette_current?))
    }

    pub fn begin_palette_drag(&mut self, cell: (i32, i32), shift: bool) {
        self.palette_press = Some(cell);
        self.palette_current = Some(cell);
        self.palette_shift = shift;
    }

    pub fn update_palette_drag(&mut self, cell: (i32, i32)) {
        if self.palette_press.is_some() {
            self.palette_current = Some(cell);
        }
    }

    pub fn finish_palette_drag(&mut self) {
        let Some(start) = self.palette_press.take() else {
            return;
        };
        let cell = self.palette_current.take().unwrap_or(start);
        let shift = self.palette_shift;
        if start == cell {
            let slot = palette_slot_at(cell.0, cell.1);
            if slot != 0 {
                self.select_palette_slot(slot, shift);
            }
        } else {
            self.select_palette_range(start.0, start.1, cell.0, cell.1, shift);
        }
    }

    pub fn select_palette_slot(&mut self, slot: u8, extend: bool) {
        if slot == 0 {
            return;
        }
        if !extend {
            self.palette_slots.clear();
            self.palette_slots.insert(slot);
        } else if !self.palette_slots.remove(&slot) || self.palette_slots.is_empty() {
            self.palette_slots.insert(slot);
        }
        self.active_slot = slot;
    }

    pub fn select_palette_range(&mut self, c0: i32, r0: i32, c1: i32, r1: i32, shift: bool) {
        if !shift {
            self.palette_slots.clear();
        }
        let min_c = c0.min(c1);
        let max_c = c0.max(c1);
        let min_r = r0.min(r1);
        let max_r = r0.max(r1);
        for row in min_r..=max_r {
            for col in min_c..=max_c {
                let slot = palette_slot_at(col, row);
                if slot == 0 {
                    continue;
                }
                if shift {
                    if !self.palette_slots.remove(&slot) {
                        self.palette_slots.insert(slot);
                    }
                } else {
                    self.palette_slots.insert(slot);
                }
            }
        }
        let end = palette_slot_at(c1, r1);
        if end != 0 {
            self.palette_slots.insert(end);
            self.active_slot = end;
        }
    }

    pub fn note_palette_anchor(&mut self, slot: u8) {
        if slot != 0 {
            self.palette_anchor = slot;
        }
    }

    pub(super) fn ensure_palette_anchor(&mut self, anchor: u8) {
        if anchor == 0 {
            return;
        }
        if !self.palette_slots.contains(&anchor) {
            self.palette_slots.clear();
            self.palette_slots.insert(anchor);
            self.active_slot = anchor;
        }
    }

    pub fn palette_action_count(&self, anchor: u8) -> usize {
        if anchor == 0 {
            return 0;
        }
        if self.palette_slots.contains(&anchor) {
            self.palette_slots.len()
        } else {
            1
        }
    }

    pub fn has_color_clipboard(&self) -> bool {
        self.color_clipboard.is_some()
    }

    pub fn copy_palette_color(&mut self, slot: u8) {
        if slot == 0 {
            return;
        }
        self.color_clipboard = Some(self.palette[slot as usize]);
        self.status = tr_fmt!("Copied palette {0}.", slot);
    }

    pub fn paste_palette_color(&mut self, anchor: u8) {
        let Some(color) = self.color_clipboard else {
            return;
        };
        self.ensure_palette_anchor(anchor);
        self.checkpoint();
        for slot in self.palette_slots.iter().copied() {
            if slot != 0 {
                self.palette[slot as usize] = color;
            }
        }
        self.commit();
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        self.status = tr_mark!("Pasted the copied color.").into();
    }

    pub fn make_palette_gradient(&mut self, anchor: u8) {
        self.ensure_palette_anchor(anchor);
        let mut indices: Vec<u8> = self
            .palette_slots
            .iter()
            .copied()
            .filter(|s| *s != 0)
            .collect();
        indices.sort_unstable();
        let Some(&lo) = indices.first() else {
            return;
        };
        let Some(&hi) = indices.last() else {
            return;
        };
        if hi.saturating_sub(lo) < 2 {
            return;
        }
        let c0 = self.palette[lo as usize];
        let c1 = self.palette[hi as usize];
        let span = (hi - lo) as f32;
        self.checkpoint();
        for slot in indices {
            if slot == lo || slot == hi {
                continue;
            }
            let t = (slot - lo) as f32 / span;
            self.palette[slot as usize] = lerp_color(c0, c1, t);
        }
        self.commit();
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        self.status = tr_fmt!("Gradient from {0} to {1}.", lo, hi);
    }

    pub fn select_voxels_by_color(&mut self, anchor: u8) {
        self.ensure_palette_anchor(anchor);
        let slots = self.palette_slots.clone();
        let matched = self
            .active()
            .cells
            .iter()
            .filter(|(_, slot)| slots.contains(*slot))
            .map(|(cell, _)| *cell)
            .collect();
        self.set_picked(matched);
    }

    pub fn paint_picked_with_color(&mut self, anchor: u8) {
        if self.picked.is_empty() {
            return;
        }
        self.ensure_palette_anchor(anchor);
        if self.palette_slots.len() != 1 {
            return;
        }
        let Some(slot) = self.palette_slots.iter().copied().find(|slot| *slot != 0) else {
            return;
        };
        self.recolor_picked(|_| slot);
    }

    pub fn paint_picked_with_random_colors(&mut self, anchor: u8) {
        if self.picked.is_empty() {
            return;
        }
        self.ensure_palette_anchor(anchor);
        let mut slots: Vec<u8> = self
            .palette_slots
            .iter()
            .copied()
            .filter(|s| *s != 0)
            .collect();
        slots.sort_unstable();
        if slots.len() < 2 {
            return;
        }
        self.recolor_picked(|cell| {
            let h = (cell.0 as u32).wrapping_mul(73856093)
                ^ (cell.1 as u32).wrapping_mul(19349663)
                ^ (cell.2 as u32).wrapping_mul(83492791);
            slots[(h as usize) % slots.len()]
        });
    }

    pub(super) fn recolor_picked(&mut self, mut choose: impl FnMut(Cell) -> u8) {
        if self.picked.is_empty() {
            return;
        }
        self.checkpoint();
        let picked: Vec<Cell> = self.picked.iter().copied().collect();
        {
            let map = &mut self.active_mut().cells;
            for cell in picked {
                let slot = choose(cell);
                if slot != 0 {
                    map.insert(cell, slot);
                }
            }
        }
        self.commit();
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        self.status = tr_fmt!("Recolored {0} voxels.", self.picked.len());
    }

    pub fn material_mut(&mut self) -> &mut Material {
        &mut self.materials[self.active_slot as usize]
    }

    pub fn sun_dir(&self) -> Vec3 {
        let e = self.sun_elevation.to_radians();
        let a = self.sun_azimuth.to_radians();
        Vec3::new(a.cos() * e.cos(), a.sin() * e.cos(), e.sin()).normalize_or_zero()
    }

    pub fn eye(&self) -> Vec3 {
        self.target
            + Vec3::new(
                self.yaw.cos() * self.pitch.cos(),
                self.yaw.sin() * self.pitch.cos(),
                self.pitch.sin(),
            ) * self.distance
    }

    /// Frame every shown object from the starting angle, as on opening a
    /// file (`state/framing.rs`).
    pub fn frame_camera(&mut self) {
        match self.shown_bounds() {
            Some((min, max)) => self.aim_box(min, max),
            None => {
                self.target = Vec3::ZERO;
                self.distance = 24.0;
            }
        }
        self.yaw = -0.8;
        self.pitch = 0.55;
    }
}
