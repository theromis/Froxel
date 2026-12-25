//! Open, save and export documents.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::geom::*;
use super::vox::*;
use super::*;

use super::dialog::{self, CloseAnswer};
use crate::paths::shown;

/// The document that replaces the open one.
pub enum NextDocument {
    New,
    Open(PathBuf),
    /// An unsaved copy of a library model: its name and `.vox` bytes.
    Library(String, Vec<u8>),
}

/// What the window is to ask, where no system dialog can
/// ([`Session::asks_in_window`]).
pub enum FileRequest {
    /// Go to another document, after its unsaved changes.
    Document(NextDocument),
    SaveAs,
    /// Show the files kept in the browser.
    Files,
}

/// With One frame on, how long a changed view holds still before a new
/// frame starts from it.
pub(crate) const RENDER_SETTLE_SECS: f64 = 0.4;

impl Session {
    pub fn new_document(&mut self) {
        self.commit();
        self.objects.clear();
        self.objects.push(Volume {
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
        self.selected = 0;
        self.focus_object();
        self.next_object = 2;
        self.path = None;
        self.name_hint = None;
        self.graph = None;
        self.skeleton = Skeleton::default();
        self.pose.clear();
        self.clips.clear();
        self.markers.clear();
        self.face_uv = None;
        self.selected_bone = None;
        self.palette = default_palette();
        self.materials = [Material::default(); 256];
        self.undo.clear();
        self.redo.clear();
        self.pending = None;
        self.mark_clean();
        self.clear_picked();
        self.script_error.clear();
        self.cancel_script();
        self.script_due = None;
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        self.frame_camera();
        self.status = idle().into();
    }

    pub fn open_dialog(&mut self) {
        dialog::pick_open(self, "MagicaVoxel", &["vox"], |session, path| {
            session.request_open(&path);
        });
    }

    pub fn request_open(&mut self, path: &Path) {
        if let Err(e) = self.request_document(NextDocument::Open(path.to_path_buf())) {
            self.status = e;
        }
    }

    /// Go to another document once the open one's unsaved changes are saved
    /// or given up. False when the user keeps the open one.
    pub fn request_document(&mut self, next: NextDocument) -> Result<bool, String> {
        if self.asks_in_window {
            self.file_request = Some(FileRequest::Document(next));
            return Ok(true);
        }
        if !self.confirm_close() {
            return Ok(false);
        }
        self.switch_document(next).map(|()| true)
    }

    /// Go to another document without asking.
    pub(crate) fn switch_document(&mut self, next: NextDocument) -> Result<(), String> {
        match next {
            NextDocument::New => {
                self.new_document();
                Ok(())
            }
            NextDocument::Library(name, bytes) => self.open_library_copy(&name, &bytes),
            NextDocument::Open(path) => {
                let opened = self.open_vox(&path);
                if opened.is_err() {
                    self.recent.retain(|stored| *stored != path);
                    store_recent(&self.recent);
                }
                opened
            }
        }
    }

    pub(crate) fn open_vox(&mut self, path: &Path) -> Result<(), String> {
        self.read_vox(path, true)
    }

    /// [`Session::open_vox`], or with `own` off a file that a session of its
    /// own only reads: for an export or a picture, a project's build, a
    /// command, or the bridge. That one does not go to Open Recent, nor to
    /// the files a browser keeps.
    pub(crate) fn read_vox(&mut self, path: &Path, own: bool) -> Result<(), String> {
        let bytes = crate::fs::read(path)
            .map_err(|e| tr_fmt!("Could not read {0}: {1}", shown(path), e))?;
        let loaded = load_vox(&bytes).map_err(|e| format!("{}: {e}", shown(path)))?;
        #[cfg(target_arch = "wasm32")]
        let kept = own.then(|| crate::web::keep(path, &bytes));
        #[cfg(target_arch = "wasm32")]
        let path = kept.as_deref().unwrap_or(path);
        self.commit();
        let n: usize = loaded.objects.iter().map(|object| object.cells.len()).sum();
        let models = loaded.objects.len();
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Model".into());
        self.install(loaded, &stem);
        self.path = Some(path.to_path_buf());
        self.name_hint = None;
        self.undo.clear();
        self.redo.clear();
        self.pending = None;
        self.mark_clean();
        self.frame_camera();
        let file = path.file_name().unwrap_or_default().to_string_lossy();
        self.script_error.clear();
        self.cancel_script();
        self.script_due = None;
        self.status = if models > 1 {
            tr_fmt!(
                "Loaded {0} voxels in {1} objects from {2}.",
                n,
                models,
                file
            )
        } else {
            tr_fmt!("Loaded {0} voxels from {1}.", n, file)
        };
        if !self.load_warnings.is_empty() {
            self.status.push(' ');
            self.status.push_str(&self.shown_warnings());
        }
        if self
            .objects
            .iter()
            .any(|object| !object.script.source.is_empty())
        {
            self.status
                .push_str(tr_mark!(" This file carries a script."));
        }
        if let Some(note) = self.scene_shift_note() {
            self.status.push(' ');
            self.status.push_str(&note);
        }
        if own {
            self.remember_path(path);
        }
        Ok(())
    }

    /// The load warnings as the status line has room for them. A file may
    /// have thousands, one for each linked copy: of those the last ones,
    /// which are still known to the translator.
    pub(super) fn shown_warnings(&self) -> String {
        const SHOWN: usize = 20;
        let more = self.load_warnings.len().saturating_sub(SHOWN);
        let mut shown = self.load_warnings[more..].join(" ");
        if more > 0 {
            shown.push(' ');
            shown.push_str(&tr_fmt!("{0} more warnings.", more));
        }
        shown
    }

    fn install(&mut self, loaded: Loaded, stem: &str) {
        let models = loaded.objects.len();
        self.objects.clear();
        for (index, object) in loaded.objects.into_iter().enumerate() {
            let name = if !object.name.is_empty() {
                object.name
            } else if models == 1 {
                stem.to_string()
            } else {
                format!("Object {}", index + 1)
            };
            let mut file = object.file;
            if let Some(link) = file.as_mut() {
                link.name = name.clone();
            }
            let stack = object.modifiers;
            self.objects.push(Volume {
                name,
                cells: object.cells.into(),
                translation: object.translation,
                box_min: object.box_min,
                dims: object.dims,
                rot: object.rot,
                pivot: object.pivot,
                model_dims: object.model_dims,
                hidden: object.hidden,
                file,
                bone: object.bone,
                script: object.script,
                strands: object.strands,
                skin: object.skin,
                modifiers: None,
                link: object.link,
                parent: object.parent,
            });
            if let Some(stack) = stack {
                let volume = self.objects.last_mut().expect("pushed");
                volume.modifiers = Some(stack.attach(&volume.cells, volume.translation));
            }
        }
        if self.objects.is_empty() {
            self.objects.push(Volume {
                name: stem.to_string(),
                cells: HashMap::new().into(),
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
        }
        self.share_instance_maps();
        self.selected = 0;
        self.focus_object();
        self.next_object = (self.objects.len() as u32).saturating_add(1).max(2);
        self.palette = loaded.palette.unwrap_or_else(default_palette);
        self.materials = loaded.materials;
        self.graph = loaded.graph;
        self.skeleton = loaded.skeleton;
        self.clips = loaded.clips;
        self.face_uv = loaded.face_uv;
        self.markers.clear();
        self.load_warnings = loaded.warnings;
        if let Some(body) = loaded.markers {
            if let Err(err) = self.decode_markers(&body) {
                self.status = tr_fmt!("Markers were not loaded: {0}", err);
            }
        }
        self.pose.clear();
        self.selected_bone = None;
        self.clear_picked();
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
    }

    /// How far world positions are from the node positions in the file, when
    /// they differ: an import was centred, or a save kept such a centring.
    pub(crate) fn scene_shift(&self) -> Option<[i32; 3]> {
        self.graph
            .as_ref()
            .map(|graph| graph.shift)
            .filter(|shift| *shift != [0, 0, 0])
    }

    /// The scene shift in words, for an open or an export to state plainly.
    pub(crate) fn scene_shift_note(&self) -> Option<String> {
        let [x, y, z] = self.scene_shift()?;
        Some(tr_fmt!(
            "World positions, markers, and exports are shifted by ({0}, {1}, {2}) from the node positions in the file, by an import's centring or a save that kept it. A glb or manifest written in the file's own frame will not line up; subtract the shift from each object's position to return to it.",
            x,
            y,
            z
        ))
    }

    pub(crate) fn export_bytes(&self) -> Result<Vec<u8>, String> {
        save_document(
            &self.objects,
            &self.palette,
            &self.materials,
            self.graph.as_ref(),
            (&self.skeleton, &self.clips),
            self.encode_markers(),
            self.face_uv,
        )
    }

    pub(crate) fn import_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        let loaded = load_vox(bytes)?;
        self.install(loaded, "Object");
        self.undo.clear();
        self.redo.clear();
        self.pending = None;
        self.mark_clean();
        Ok(())
    }

    /// Differences a second load of a save should not have.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn round_trip_differences(&self, other: &Self) -> Vec<String> {
        let mut out = Vec::new();
        if self.objects.len() != other.objects.len() {
            out.push(format!(
                "object count: {} -> {}",
                self.objects.len(),
                other.objects.len()
            ));
        }
        for (index, (left, right)) in self.objects.iter().zip(&other.objects).enumerate() {
            if left.name != right.name {
                out.push(format!(
                    "object {index} name: '{}' -> '{}'",
                    left.name, right.name
                ));
            }
            if left.hidden != right.hidden {
                out.push(format!("object {index} _hidden changed"));
            }
            if left.translation != right.translation {
                out.push(format!(
                    "object {index} translation: {:?} -> {:?}",
                    left.translation, right.translation
                ));
            }
            if left.rot != right.rot {
                out.push(format!("object {index} rotation changed"));
            }
            if left.cells != right.cells {
                out.push(format!("object {index} cells differ"));
            }
            if left.bone != right.bone {
                out.push(format!(
                    "object {index} bone: {:?} -> {:?}",
                    left.bone, right.bone
                ));
            }
            if left.script.source != right.script.source
                || left.script.params != right.script.params
                || left.script.auto != right.script.auto
            {
                out.push(format!("object {index} script differs"));
            }
            if left.modifiers != right.modifiers {
                out.push(format!("object {index} modifier stack differs"));
            }
            if left.strands != right.strands {
                out.push(format!("object {index} strands differ"));
            }
            // A link's offset is local: compare where the template's origin
            // lands in the world.
            let link_key = |object: &Volume| {
                object.link.as_ref().map(|link| {
                    (
                        link.template.clone(),
                        link.rot,
                        link.recolor.clone(),
                        (
                            link.offset.0 + object.translation.0,
                            link.offset.1 + object.translation.1,
                            link.offset.2 + object.translation.2,
                        ),
                    )
                })
            };
            if link_key(left) != link_key(right) {
                out.push(format!("object {index} link differs"));
            }
            if left.parent != right.parent {
                out.push(format!(
                    "object {index} parent: {:?} -> {:?}",
                    left.parent, right.parent
                ));
            }
            if left.skin != right.skin {
                out.push(format!("object {index} skin differs"));
            }
        }
        if self.palette != other.palette {
            out.push("palette differs".into());
        }
        if self.materials != other.materials {
            out.push("materials or motion differ".into());
        }
        if self.skeleton != other.skeleton {
            out.push("bones differ".into());
        }
        if self.clips != other.clips {
            out.push("clips differ".into());
        }
        // A load may move an object's local origin, so compare where the
        // markers are in the world.
        let placed = |session: &Self| -> Vec<serde_json::Value> {
            session
                .markers_json()
                .as_array()
                .into_iter()
                .flatten()
                .map(|m| serde_json::json!([m["name"], m["object"], m["world"], m["scripted"]]))
                .collect()
        };
        if placed(self) != placed(other) {
            out.push("markers differ".into());
        }
        out.extend(graph_differences(self.graph.as_ref(), other.graph.as_ref()));
        out
    }

    /// Empty one-object document. The window's File → New still builds the demo tree.
    pub(crate) fn replace_empty(&mut self) {
        self.commit();
        self.objects.clear();
        self.objects.push(Volume {
            name: "Object".into(),
            cells: HashMap::new().into(),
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
        self.selected = 0;
        self.focus_object();
        self.next_object = 2;
        self.path = None;
        self.name_hint = None;
        self.graph = None;
        self.skeleton = Skeleton::default();
        self.pose.clear();
        self.clips.clear();
        self.markers.clear();
        self.selected_bone = None;
        self.palette = default_palette();
        self.materials = [Material::default(); 256];
        self.undo.clear();
        self.redo.clear();
        self.pending = None;
        self.mark_clean();
        self.script_error.clear();
        self.cancel_script();
        self.script_due = None;
        self.clear_picked();
        self.hover = None;
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        self.frame_camera();
        self.status = tr_mark!("Empty document.").into();
    }

    pub(crate) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub(crate) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Write cells of the active object. Palette 0 erases. One undo step.
    /// Coordinates are local to that object and must lie in `[-1024, 1024)`.
    /// MCP `smooth` and the Smooth panel: the majority filter of
    /// [`crate::tools::smooth_checked`] over an inclusive box of the active object,
    /// written as one undo step.
    pub(crate) fn smooth_region(
        &mut self,
        min: Cell,
        max: Cell,
        iterations: u32,
        fill_at: i32,
        remove_at: i32,
    ) -> Result<crate::tools::Smoothed, String> {
        let report = crate::tools::smooth_checked(
            &self.active().cells,
            min,
            max,
            iterations,
            fill_at,
            remove_at,
        )?;
        self.write_cells(&report.writes)?;
        Ok(report)
    }

    /// MCP `break_end` and the Break panel: [`crate::tools::break_end`] on
    /// the active object as one undo step.
    /// The Break panel's Break button.
    pub fn break_from_panel(&mut self) {
        let panel = self.break_panel.clone();
        let slot = |value: i32| (value > 0).then(|| value.clamp(1, 255) as u8);
        let sapwood = match parse_slots(&panel.sapwood) {
            Ok(slots) => slots,
            Err(err) => {
                self.status = tr_fmt!("Sapwood: {0}", err);
                return;
            }
        };
        let spec = crate::tools::BreakSpec {
            point: panel.point.map(f64::from),
            normal: panel.normal.map(f64::from),
            depth: f64::from(panel.depth),
            splinters: crate::tools::Splinters::Count(panel.splinters.clamp(0, 512) as u32),
            length: (
                f64::from(panel.length[0]),
                f64::from(panel.length[1].max(panel.length[0])),
            ),
            thickness: f64::from(panel.thickness),
            taper: f64::from(panel.taper),
            rim_bias: f64::from(panel.rim_bias),
            bark: slot(panel.bark),
            sapwood,
            tips: slot(panel.tips),
            seed: panel.seed.max(0) as u64,
        };
        self.status = match self.break_active(&spec) {
            Ok(broken) => tr_fmt!(
                "Broke off {0} cells; {1} splinters.",
                broken.removed,
                broken.splinters
            ),
            Err(err) => err,
        };
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
    }

    /// Put the Break plane's point at the middle of the selection, or of the
    /// active object.
    pub fn break_point_at_selection(&mut self) {
        let bounds = if self.picked.is_empty() {
            cell_bounds(self.active().cells.keys().copied())
        } else {
            cell_bounds(self.picked.iter().copied())
        };
        if let Some((min, max)) = bounds {
            self.break_panel.point = [
                (min.0 + max.0) as f32 / 2.0,
                (min.1 + max.1) as f32 / 2.0,
                (min.2 + max.2) as f32 / 2.0,
            ];
        }
    }

    /// MCP `scatter` and the Scatter panel: [`crate::tools::scatter`] into
    /// the active object as one undo step.
    pub(crate) fn scatter_active(
        &mut self,
        spec: &crate::tools::ScatterSpec,
    ) -> Result<crate::tools::Scattered, String> {
        let scattered = crate::tools::scatter(&self.active().cells, spec)?;
        self.write_cells(&scattered.writes)?;
        Ok(scattered)
    }

    /// The Scatter panel's button: over the selection's box, or the active
    /// object's box raised by the largest piece so pieces can land on top.
    pub fn scatter_from_panel(&mut self) {
        let panel = self.scatter_panel.clone();
        let exclude = match self.stone.exclude_arg().and_then(|boxes| {
            crate::remote::exclude_boxes(&serde_json::json!({ "exclude": boxes }))
        }) {
            Ok(exclude) => exclude,
            Err(err) => {
                self.status = err;
                return;
            }
        };
        let palettes = match parse_slots(&panel.palettes) {
            Ok(slots) if slots.is_empty() => vec![self.active_slot.max(1)],
            Ok(slots) => slots,
            Err(err) => {
                self.status = tr_fmt!("Palettes: {0}", err);
                return;
            }
        };
        let region = if self.picked.is_empty() {
            cell_bounds(self.active().cells.keys().copied())
                .map(|(min, max)| (min, crate::tools::add(max, (0, 0, panel.size[1] * 2))))
        } else {
            cell_bounds(self.picked.iter().copied())
        };
        let Some((min, max)) = region else {
            self.status = tr_mark!("Select a region or add voxels to scatter onto.").into();
            return;
        };
        let kinds: Vec<_> = crate::tools::PieceKind::ALL
            .into_iter()
            .zip(panel.kinds)
            .filter(|(_, on)| *on)
            .map(|(kind, _)| kind)
            .collect();
        let spec = crate::tools::ScatterSpec {
            min,
            max,
            count: panel.count.clamp(0, crate::tools::MAX_PIECES as i32) as u32,
            kinds,
            size: (panel.size[0], panel.size[1].max(panel.size[0])),
            palettes,
            seed: panel.seed.max(0) as u64,
            floor: None,
            clump: f64::from(panel.clump),
            exclude,
        };
        self.status = match self.scatter_active(&spec) {
            Ok(done) => tr_fmt!(
                "Scattered {0} pieces; {1} found no room.",
                done.placed,
                done.skipped
            ),
            Err(err) => err,
        };
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
    }

    pub(crate) fn break_active(
        &mut self,
        spec: &crate::tools::BreakSpec,
    ) -> Result<crate::tools::Broken, String> {
        let broken = crate::tools::break_end(&self.active().cells, spec)?;
        self.write_cells(&broken.writes)?;
        Ok(broken)
    }

    pub(crate) fn write_cells(&mut self, writes: &[(i32, i32, i32, i32)]) -> Result<i64, String> {
        let mut deduped: HashMap<Cell, u8> = HashMap::new();
        for (x, y, z, palette) in writes {
            if !in_world(*x, *y, *z) {
                return Err("coordinate outside the world [-1024, 1024)".into());
            }
            if !(0..=255).contains(palette) {
                return Err("palette must be 0..255".into());
            }
            deduped.insert((*x, *y, *z), *palette as u8);
        }
        let mut next = self.active().cells.clone();
        let mut changed = 0i64;
        for (cell, palette) in deduped {
            let old = next.get(&cell).copied().unwrap_or(0);
            if old == palette {
                continue;
            }
            changed += 1;
            if palette == 0 {
                next.remove(&cell);
            } else {
                next.insert(cell, palette);
            }
        }
        if changed == 0 {
            return Ok(0);
        }
        if let Some((min, max)) = cell_bounds(next.keys().copied()) {
            let sx = max.0 - min.0 + 1;
            let sy = max.1 - min.1 + 1;
            let sz = max.2 - min.2 + 1;
            if sx > 256 || sy > 256 || sz > 256 {
                return Err(format!(
                    "edit would make the active object {sx}x{sy}x{sz}; .vox models are at most 256 per axis"
                ));
            }
        }
        self.commit();
        self.checkpoint();
        self.active_mut().cells = next;
        self.clear_picked();
        self.commit();
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        Ok(changed)
    }

    pub(crate) fn write_palette(&mut self, slots: &[PaletteChange]) -> i64 {
        // Each slot as the change leaves it: colour, motion, and material.
        let after = |session: &Session, change: &PaletteChange| {
            let index = change.index as usize;
            let mut material = change.material.apply(session.materials[index]);
            material.motion = change.motion.unwrap_or(material.motion);
            if let Some(amount) = change.amount {
                material.motion_amount = amount.clamp(0.0, 4.0);
            }
            (change.rgba.unwrap_or(session.palette[index]), material)
        };
        let changed = slots
            .iter()
            .filter(|change| {
                let index = change.index as usize;
                after(self, change) != (self.palette[index], self.materials[index])
            })
            .count() as i64;
        if changed == 0 {
            return 0;
        }
        self.commit();
        self.checkpoint();
        for change in slots {
            let index = change.index as usize;
            let (rgba, material) = after(self, change);
            self.palette[index] = rgba;
            self.materials[index] = material;
        }
        self.commit();
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        changed
    }

    /// Set the document's face UVs (`None` is off) as one undo step.
    /// False when they were already so.
    pub(crate) fn set_face_uv(&mut self, face_uv: Option<crate::export::face_uv::FaceUv>) -> bool {
        if self.face_uv == face_uv {
            return false;
        }
        self.commit();
        self.checkpoint();
        self.face_uv = face_uv;
        self.commit();
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        true
    }

    /// Count the document as edited since its last save, as a reloaded MCP
    /// server's document that had unsaved changes is.
    pub(crate) fn mark_unsaved(&mut self) {
        self.clean = None;
    }

    /// Remember the current document as saved. The preview pose is not saved
    /// in the file, so it does not count as a change.
    pub(super) fn mark_clean(&mut self) {
        self.saved_epoch = self.saved_epoch.wrapping_add(1);
        self.unstored = false;
        let mut snapshot = self.snapshot();
        snapshot.pose.clear();
        self.clean = Some(Box::new(history::Clean::new(snapshot, &mut self.objects)));
    }

    /// Edits since the document was opened, saved, or created.
    pub fn has_unsaved_changes(&mut self) -> bool {
        self.commit();
        let Some(clean) = self.clean.as_deref().filter(|_| !self.unstored) else {
            return true;
        };
        let objects = clean.objects_differ(&mut self.objects);
        let clean = &clean.snapshot;
        objects
            || clean.palette != self.palette
            || clean.materials != self.materials
            || clean.graph != self.graph
            || clean.skeleton != self.skeleton
            || clean.clips != self.clips
            || clean.markers != self.markers
            || clean.face_uv != self.face_uv
    }

    /// True when the window may close. Unsaved edits ask Save, Don't Save,
    /// or Cancel. Save that is cancelled or fails keeps the window open.
    pub fn confirm_close(&mut self) -> bool {
        if !self.has_unsaved_changes() {
            return true;
        }
        self.resolve_close(dialog::ask_close(&self.document_label()))
    }

    fn resolve_close(&mut self, answer: CloseAnswer) -> bool {
        match answer {
            CloseAnswer::Save => {
                self.save();
                !self.has_unsaved_changes()
            }
            CloseAnswer::DontSave => true,
            CloseAnswer::Cancel => false,
        }
    }

    /// Save every object. An untitled document asks for a path.
    pub fn save(&mut self) {
        match self.path.clone() {
            Some(path) => {
                let _ = self.write_vox(&path);
            }
            None => self.save_as(),
        }
    }

    /// The file name a save dialog starts with.
    fn suggested_file(&self) -> String {
        match self.path.as_ref().and_then(|p| p.file_name()) {
            Some(name) => name.to_string_lossy().into_owned(),
            None => format!("{}.vox", self.suggested_name()),
        }
    }

    /// The name of a document that has no file yet.
    pub(crate) fn suggested_name(&self) -> &str {
        self.name_hint.as_deref().unwrap_or(&self.active().name)
    }

    /// File > Download in a browser: the document as a file, with the file
    /// kept in the browser left as it is.
    pub fn download(&mut self) {
        let name = self.suggested_file();
        let Some(path) = dialog::pick_save(None, "MagicaVoxel", &["vox"], &name) else {
            return;
        };
        self.status = match self.write_vox_copy(&path) {
            Ok(()) => tr_fmt!("Downloaded {0}.", name),
            Err(e) => e,
        };
    }

    /// Hand the person a copy of one of the files kept in the browser.
    pub(crate) fn download_file(&mut self, path: &Path) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let Some(copy) = dialog::pick_save(None, "MagicaVoxel", &["vox"], &name) else {
            return;
        };
        self.status = match crate::fs::copy(path, &copy) {
            Ok(_) => tr_fmt!("Downloaded {0}.", name),
            Err(e) => tr_fmt!("Could not read {0}: {1}", name, e),
        };
    }

    /// Delete one of the files kept in the browser. The open document stays
    /// open, and is then one that was never saved.
    pub(crate) fn delete_file(&mut self, path: &Path) {
        let name = crate::paths::shown(path);
        if let Err(e) = crate::fs::remove_file(path) {
            self.status = tr_fmt!("Could not delete {0}: {1}", name, e);
            return;
        }
        self.recent.retain(|stored| stored != path);
        store_recent(&self.recent);
        if self.path.as_deref() == Some(path) {
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            self.name_hint = Some(stem.into_owned());
            self.path = None;
            self.mark_unsaved();
        }
        self.status = tr_fmt!("Deleted {0}.", name);
    }

    pub fn save_as(&mut self) {
        if self.asks_in_window {
            self.file_request = Some(FileRequest::SaveAs);
            return;
        }
        let name = self.suggested_file();
        let Some(path) = dialog::pick_save(None, "MagicaVoxel", &["vox"], &name) else {
            return;
        };
        #[cfg(any(target_os = "ios", target_os = "android"))]
        if Path::new(&name).file_name() != Some(name.as_ref()) {
            self.status = tr_mark!("Choose a file name without a path.").into();
            return;
        }
        let _ = self.save_document_to(
            &ensure_vox_extension(path),
            cfg!(any(target_os = "ios", target_os = "android")),
        );
    }

    /// The document as `.vox` file bytes, as a save writes them.
    pub(crate) fn vox_bytes(&self) -> Result<Vec<u8>, String> {
        save_document(
            &self.objects,
            &self.palette,
            &self.materials,
            self.graph.as_ref(),
            (&self.skeleton, &self.clips),
            self.encode_markers(),
            self.face_uv,
        )
    }

    /// Write a copy of the document to `path` without making it the
    /// document's file: the path, the clean mark, and the status stay.
    pub(crate) fn write_vox_copy(&self, path: &Path) -> Result<(), String> {
        let bytes = self.vox_bytes()?;
        super::create_parent(path)?;
        super::storage::snapshot(path, &bytes)
            .map_err(|e| tr_fmt!("Could not write {0}: {1}", shown(path), e))
    }

    pub(crate) fn write_vox(&mut self, path: &Path) -> Result<(), String> {
        self.save_document_to(path, false)
    }

    pub(crate) fn save_document_to(
        &mut self,
        path: &Path,
        create_only: bool,
    ) -> Result<(), String> {
        let count: usize = self.objects.iter().map(|object| object.cells.len()).sum();
        let saved = self
            .objects
            .iter()
            .filter(|object| !object.cells.is_empty() || object.modifiers.is_some())
            .count();
        let bytes = match self.vox_bytes() {
            Ok(bytes) => bytes,
            Err(e) => {
                self.status = e.clone();
                return Err(e);
            }
        };
        if let Err(e) = super::create_parent(path).and_then(|()| {
            if create_only {
                super::storage::snapshot(path, &bytes)
            } else {
                super::storage::replace(path, &bytes)
            }
            .map_err(|e| tr_fmt!("Could not write {0}: {1}", shown(path), e))
        }) {
            self.status = e.clone();
            return Err(e);
        }
        self.path = Some(path.to_path_buf());
        self.name_hint = None;
        self.mark_clean();
        self.saves += 1;
        let file = crate::paths::shown_name(path);
        self.status = if saved > 1 {
            tr_fmt!(
                "Saved {0} voxels in {1} objects to {2}.",
                count,
                saved,
                file
            )
        } else {
            tr_fmt!("Saved {0} voxels to {1}.", count, file)
        };
        if cfg!(target_arch = "wasm32") {
            self.status.push_str(tr_mark!(
                " It is kept in this browser. Download makes it a file."
            ));
        }
        self.remember_path(path);
        Ok(())
    }

    pub fn export_mesh_dialog(&mut self) {
        let name = format!("{}.glb", self.active().name);
        let Some(path) = dialog::pick_save(Some(&self.export_summary()), "glTF", &["glb"], &name)
        else {
            return;
        };
        let path = ensure_glb(path);
        if self.export_budget.is_some() {
            self.export_budgeted(&path);
            return;
        }
        match crate::export::export_glb(self, &path) {
            Ok((quads, level)) => {
                let file = crate::paths::shown_name(&path);
                self.status = match level {
                    None => tr_fmt!("Exported {0} quads to {1}.", quads, file),
                    Some(level) => tr_fmt!("Exported {0} quads to {1} at 1/{2} detail (silhouette {3} top, {4} front, {5} side).", quads, file, self.export_lod, level["silhouette"]["top"], level["silhouette"]["front"], level["silhouette"]["side"]),
                };
            }
            Err(err) => self.status = err,
        }
    }

    /// Export Mesh with the Export section's budget: the status says whether
    /// the glb is within it; a strict budget it passes writes nothing.
    fn export_budgeted(&mut self, path: &Path) {
        let mut params = self.export_params();
        params["path"] = path.to_string_lossy().into_owned().into();
        self.status = match crate::remote::apply(self, "mesh.export", &params) {
            Ok(reply) => {
                let file = crate::paths::shown_name(path);
                let verdict = crate::export::profile::summary(&reply["budget"])
                    .unwrap_or_else(|| tr_fmt!("within budget"));
                tr_fmt!(
                    "Exported {0} triangles to {1}, {2}.",
                    reply["triangles"],
                    file,
                    verdict
                )
            }
            Err(err) => err,
        };
    }

    /// The export dialog's message: what kind of file, with the Export panel options.
    pub fn export_summary(&self) -> String {
        let options = &self.export;
        let mut parts = vec![
            if options.merge {
                "merged faces"
            } else {
                "unmerged faces"
            },
            if options.vertex_colors {
                "vertex colors"
            } else {
                "palette texture"
            },
        ];
        if options.split_objects {
            parts.push("one mesh per object");
        }
        if options.export_hidden {
            parts.push("hidden objects included");
        }
        if options.color_atlas {
            parts.push("colour atlas");
        }
        let lod = format!("1/{} detail", self.export_lod);
        if self.export_lod > 1 {
            parts.push(&lod);
        }
        format!("Export Mesh — glTF binary (.glb): {}", parts.join(", "))
    }

    /// Save Render: pick a file for [`Self::save_render_to`].
    pub fn save_render(&mut self) {
        if self.render_mode != RenderMode::Render {
            self.status = tr_mark!("Switch to Render and wait for a sample.").into();
            return;
        }
        if let Some(path) = self.pick_render_path() {
            self.save_render_to(path);
        }
    }

    /// Queue a PNG of the Render-mode frame. The file is written once the
    /// preview has reached `max_samples`. A finished CPU frame is written now.
    /// Leaving Render mode, or an edit that starts the frame over, cancels it.
    pub(crate) fn save_render_to(&mut self, path: PathBuf) {
        if let Some(image) = self.finished_cpu_frame().cloned() {
            self.write_saved_render(&path, &image);
            return;
        }
        // Of a view that has just changed, the new frame starts now.
        self.request_render_frame();
        let cap = self.render_sample_cap();
        let replaced = self.render_save_path.replace(path).is_some();
        self.render_save_seen = None;
        self.status = if replaced {
            tr_fmt!(
                "Replaced the pending save. Saving when the frame reaches {0} samples.",
                cap
            )
        } else {
            tr_fmt!("Saving when the frame reaches {0} samples.", cap)
        };
    }

    /// The CPU's frame, once it has all its samples. Not after a change: until
    /// the next frame starts, it shows the view from before.
    fn finished_cpu_frame(&self) -> Option<&crate::trace::Image> {
        let image = self.render_preview.as_ref()?;
        let key = crate::trace::frame_key(self, [image.width, image.height]);
        let sampled = !self.trace_on_gpu && image.samples >= self.render_sample_cap();
        (sampled && self.render_key == key).then_some(image)
    }

    /// Drop a queued Save Render, saying why in the status line.
    pub(crate) fn cancel_pending_render(&mut self, why: &str) {
        if self.render_save_path.take().is_some() {
            self.render_save_seen = None;
            self.status = tr_fmt!("Save Render cancelled: {0}.", crate::i18n::Name(why));
        }
    }

    /// Whether Render mode traces this paint. Live render always does. With
    /// One frame on, a requested frame starts from the view now, and it keeps
    /// tracing while the view is unchanged. A changed view is drawn as the
    /// edit view while it keeps changing (an orbit, a slider drag, an edit);
    /// once it has held still for [`RENDER_SETTLE_SECS`] with nothing pressed
    /// (`held` false), a new frame starts from it. `now` is in seconds.
    pub(crate) fn render_traces(&mut self, now: f64, held: bool) -> bool {
        if !self.render_one_frame {
            return true;
        }
        let key = crate::trace::frame_key(self, [0, 0]);
        if !self.render_requested && key != self.render_frame_key {
            if key != self.render_settle_key || held {
                self.render_settle_key = key;
                self.render_settle_since = now;
            } else if now - self.render_settle_since >= RENDER_SETTLE_SECS {
                self.render_requested = true;
            }
        }
        if self.render_requested {
            self.render_requested = false;
            self.render_frame_key = key;
            return true;
        }
        key == self.render_frame_key
    }

    /// Render frame: trace the view as it is now (One frame on).
    pub(crate) fn request_render_frame(&mut self) {
        self.render_requested = true;
    }

    pub(crate) fn render_sample_cap(&self) -> u32 {
        self.max_samples.clamp(1, 8192) as u32
    }

    /// Hand back the pending PNG path once `samples` has reached the cap.
    /// A sample count lower than the last one seen means the frame started
    /// over, so the save is cancelled rather than written from a new picture.
    pub(crate) fn take_finished_render(&mut self, samples: u32) -> Option<PathBuf> {
        self.render_save_path.as_ref()?;
        if self.render_save_seen.is_some_and(|seen| samples < seen) {
            self.cancel_pending_render(tr_mark!("the picture changed before it finished"));
            return None;
        }
        self.render_save_seen = Some(samples);
        if samples < self.render_sample_cap() {
            return None;
        }
        self.render_save_seen = None;
        self.render_save_path.take()
    }

    pub(crate) fn write_saved_render(&mut self, path: &Path, image: &crate::trace::Image) {
        let written = crate::trace::write_png(path, image, self);
        self.note_saved_render(path, written);
    }

    /// Say how writing the finished render to `path` went.
    pub(crate) fn note_saved_render(&mut self, path: &Path, written: Result<(), String>) {
        match written {
            Ok(()) => {
                let file = crate::paths::shown_name(path);
                self.status = tr_fmt!("Saved render to {0}.", file);
            }
            Err(err) => self.status = err,
        }
    }

    /// The Smooth panel: MCP `smooth` over the selection's box, or the whole
    /// active object and one cell around it.
    pub fn smooth_picked(&mut self) {
        let region = if self.picked.is_empty() {
            cell_bounds(self.active().cells.keys().copied()).map(|(min, max)| {
                (
                    crate::tools::add(min, (-1, -1, -1)),
                    crate::tools::add(max, (1, 1, 1)),
                )
            })
        } else {
            cell_bounds(self.picked.iter().copied())
        };
        let Some((min, max)) = region else {
            self.status = tr_mark!("Nothing to smooth.").into();
            return;
        };
        let result = self.smooth_region(
            min,
            max,
            self.smooth_iterations.clamp(1, 8) as u32,
            self.smooth_fill_at,
            self.smooth_remove_at,
        );
        self.status = match result {
            Ok(report) if report.iterations == 1 => tr_fmt!(
                "Smoothed: {0} filled, {1} removed in 1 pass.",
                report.filled,
                report.removed
            ),
            Ok(report) => tr_fmt!(
                "Smoothed: {0} filled, {1} removed in {2} passes.",
                report.filled,
                report.removed,
                report.iterations
            ),
            Err(err) => err,
        };
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
    }

    /// Save Preview and Save Model View: MCP `preview` and `model_view` from
    /// the window's camera angles and projection.
    pub fn save_still(&mut self, method: &str) {
        let Some(path) = self.pick_render_path() else {
            return;
        };
        let mut params = serde_json::json!({
            "path": path.to_string_lossy(),
            "yaw": self.yaw.to_degrees(),
            "pitch": self.pitch.to_degrees(),
            "orthographic": self.orthographic,
        });
        if method == "render.preview" {
            if self.preview_overlay {
                params["overlay"] = serde_json::json!(true);
            }
            // Counted with the Export panel's options, as File > Export writes.
            params["export"] = crate::remote::mesh_params(&self.export);
            params["countsLabel"] = serde_json::json!(self.preview_counts_label);
            self.add_preview_lighting(&mut params);
        }
        self.status = match crate::remote::apply(self, method, &params) {
            Ok(reply) if method == "render.preview" => {
                tr_fmt!("Saved {0}. {1}", shown(&path), counts_status(&reply))
            }
            Ok(_) => tr_fmt!("Saved {0}.", shown(&path)),
            Err(err) => err,
        };
    }

    /// Save Contact Sheet: MCP `preview` with `inputs` (picked .vox files) or
    /// `variants` (a picked variants JSON file baked from the open
    /// document), with the Reference PNG when one is set, from the window's
    /// camera angles and projection.
    pub fn save_sheet(&mut self, variants: bool) {
        if variants {
            let filter = tr_mark!("Variants JSON");
            dialog::pick_open(self, filter, &["json"], |session, sets| {
                match crate::variants::read_sets(&sets) {
                    Ok(list) => session.write_sheet("variants", list),
                    Err(err) => session.status = err,
                }
            });
        } else {
            dialog::pick_open_many(self, "MagicaVoxel", &["vox"], |session, files| {
                let files = files
                    .iter()
                    .map(|path| serde_json::json!(path.to_string_lossy()))
                    .collect();
                session.write_sheet("inputs", files);
            });
        }
    }

    /// The contact sheet of `value`, the preview argument `key`.
    fn write_sheet(&mut self, key: &str, value: serde_json::Value) {
        let mut params = serde_json::json!({
            "yaw": self.yaw.to_degrees(),
            "pitch": self.pitch.to_degrees(),
            "orthographic": self.orthographic,
        });
        params[key] = value;
        if self.preview_overlay {
            params["overlay"] = serde_json::json!(true);
        }
        params["export"] = crate::remote::mesh_params(&self.export);
        params["countsLabel"] = serde_json::json!(self.preview_counts_label);
        self.add_preview_lighting(&mut params);
        if let Some(reference) = &self.sheet_reference {
            params["reference"] = serde_json::json!(reference.to_string_lossy());
        }
        let Some(path) = self.pick_render_path() else {
            return;
        };
        params["path"] = serde_json::json!(path.to_string_lossy());
        self.status = match crate::remote::apply(self, "render.preview", &params) {
            Ok(reply) => tr_fmt!(
                "Saved a contact sheet of {0} tiles to {1}.",
                reply["tiles"].as_array().map_or(0, Vec::len),
                shown(&path)
            ),
            Err(err) => err,
        };
    }

    /// The Render section's Preview light and Light presets…: MCP preview
    /// lighting and lightingPresets.
    fn add_preview_lighting(&self, params: &mut serde_json::Value) {
        if self.preview_lighting != crate::lighting::VIEWPORT {
            params["lighting"] = serde_json::json!(self.preview_lighting);
            if let Some(file) = &self.preview_lighting_file {
                params["lightingPresets"] = serde_json::json!(file.to_string_lossy());
            }
            // The window's angle is kept: only the sun turns with the asset.
            if self.placement_yaw != 0.0 {
                params["placementYaw"] = serde_json::json!(self.placement_yaw);
                let yaw = params["yaw"].as_f64().unwrap_or_default();
                params["yaw"] = serde_json::json!(yaw + f64::from(self.placement_yaw));
            }
        }
    }

    /// The lighting presets the Preview light menu offers: the project
    /// file's, the user's, and the built-in ones.
    pub fn preview_lighting_names(&self) -> Result<Vec<String>, String> {
        let file = self
            .preview_lighting_file
            .as_ref()
            .map(|file| serde_json::json!(file.to_string_lossy()));
        Ok(crate::lighting::Presets::load(file.as_ref())?.names())
    }

    /// Light presets…: a project's lighting presets JSON file, which may
    /// name LUT images.
    pub fn pick_preview_lighting_file(&mut self) {
        let filter = tr_mark!("Lighting presets");
        dialog::pick_open_with(self, filter, &["json"], &["png"], |session, path| {
            let file = serde_json::json!(path.to_string_lossy());
            session.status = match crate::lighting::Presets::load(Some(&file)) {
                Ok(presets) => {
                    session.preview_lighting_file = Some(path);
                    tr_fmt!("Lighting presets: {0}.", presets.names().join(", "))
                }
                Err(err) => err,
            };
        });
    }

    /// The contact sheet's Reference… button: a concept PNG for the first
    /// tile.
    pub fn pick_sheet_reference(&mut self) {
        dialog::pick_open(self, "PNG", &["png"], |session, path| {
            session.sheet_reference = Some(path);
        });
    }

    /// The Camera section's Game view: MCP `set_view` with preset `game`, the
    /// Camera presets… file, and the Placement turn.
    pub fn game_view(&mut self) {
        let mut params = serde_json::json!({"preset": "game"});
        self.add_camera_presets(&mut params);
        self.status = match crate::remote::apply(self, "view.set", &params) {
            Ok(reply) => {
                let yaw = format!("{:.1}", reply["yaw"].as_f64().unwrap_or_default());
                let pitch = format!("{:.1}", reply["pitch"].as_f64().unwrap_or_default());
                if self.orthographic {
                    tr_fmt!("Game view: yaw {0}, pitch {1}, orthographic.", yaw, pitch)
                } else {
                    tr_fmt!("Game view: yaw {0}, pitch {1}, perspective.", yaw, pitch)
                }
            }
            Err(err) => err,
        };
    }

    /// The Camera section's Camera presets… and Placement turn: MCP `presets`
    /// and `placementYaw` for a call that names preset `game`.
    pub(crate) fn add_camera_presets(&self, params: &mut serde_json::Value) {
        if let Some(file) = &self.camera_presets_file {
            params["presets"] = serde_json::json!(file.to_string_lossy());
        }
        if self.placement_yaw != 0.0 {
            params["placementYaw"] = serde_json::json!(self.placement_yaw);
        }
    }

    /// Camera presets…: a project's camera presets JSON file. Every preset
    /// in it is checked so a typo shows now.
    pub fn pick_camera_presets_file(&mut self) {
        let filter = tr_mark!("Camera presets");
        dialog::pick_open(self, filter, &["json"], |session, path| {
            let file = serde_json::json!(path.to_string_lossy());
            let names = crate::sheet::preset_names(Some(&file)).and_then(|names| {
                for name in &names {
                    crate::sheet::preset(name, Some(&file))?;
                }
                Ok(names)
            });
            session.status = match names {
                Ok(names) => {
                    session.camera_presets_file = Some(path);
                    tr_fmt!("Camera presets: {0}.", names.join(", "))
                }
                Err(err) => err,
            };
        });
    }

    /// File > Export Models: MCP `export_models` for .vox files on disk, each
    /// to a .glb of the same name in one folder, with the Export panel's
    /// options. The open document is left as it is.
    /// Export > Export variants: MCP `export_variants` with a variants JSON
    /// file and the Export panel's mesh settings, into a folder. The folder's
    /// manifest is updated by variant name unless Replace manifest is on.
    pub fn export_variants_dialog(&mut self) {
        let filter = tr_mark!("Variants JSON");
        dialog::pick_open(
            self,
            filter,
            &["json"],
            |session, sets| match crate::variants::read_sets(&sets) {
                Ok(variants) => session.export_variants_of(variants),
                Err(err) => session.status = err,
            },
        );
    }

    fn export_variants_of(&mut self, variants: serde_json::Value) {
        let title = tr_mark!("Export the variants to");
        let Some(folder) = dialog::pick_folder(title, "variants") else {
            return;
        };
        let mut params = crate::remote::mesh_params(&self.export);
        params["variants"] = variants;
        params["dir"] = folder.to_string_lossy().into_owned().into();
        params["replace"] = self.variants_replace.into();
        self.status = match crate::remote::apply(self, "mesh.export_variants", &params) {
            Ok(reply) => tr_fmt!(
                "Exported variants to {0}: {1}.",
                reply["manifest"]
                    .as_str()
                    .map_or_else(|| tr_fmt!("the manifest"), str::to_owned),
                crate::variants::summary(&reply)
            ),
            Err(err) => err,
        };
    }

    pub fn bake_scene_dialog(&mut self) {
        let filter = tr_mark!("Scene JSON");
        dialog::pick_open(self, filter, &["json"], |session, scene| {
            session.bake_scene_of(&scene);
        });
    }

    fn bake_scene_of(&mut self, scene: &Path) {
        let name = scene
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| "scene".into());
        let Some(path) = dialog::pick_save(None, "glTF", &["glb"], &format!("{name}.glb")) else {
            return;
        };
        let path = if path.extension().is_some() {
            path
        } else {
            path.with_extension("glb")
        };
        let mut params = serde_json::json!({
            "scene": scene.to_string_lossy(),
            "path": path.to_string_lossy(),
        });
        if let Some(bake) = &self.export.bake {
            params["bake"] = bake.json();
        }
        self.status = match crate::remote::bake_scene(&params) {
            Ok(reply) => tr_fmt!(
                "Baked {0} instances to {1}: {2} triangles.",
                reply["instances"],
                shown(&path),
                reply["triangles"]
            ),
            Err(err) => err,
        };
    }

    pub fn export_models_dialog(&mut self) {
        dialog::pick_open_many(self, "MagicaVoxel", &["vox"], |session, sources| {
            session.export_models_of(&sources);
        });
    }

    fn export_models_of(&mut self, sources: &[PathBuf]) {
        let title = tr_mark!("Export the models to");
        let Some(folder) = dialog::pick_folder(title, "models") else {
            return;
        };
        let options = self.export_params();
        let mut written = 0;
        let mut over = 0;
        let mut errors = Vec::new();
        for chunk in sources.chunks(16) {
            let models: Vec<serde_json::Value> = chunk
                .iter()
                .map(|source| {
                    let stem = source
                        .file_stem()
                        .map(|stem| stem.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "model".into());
                    let mut model = options.clone();
                    model["source"] = source.to_string_lossy().into_owned().into();
                    model["path"] = folder
                        .join(format!("{stem}.glb"))
                        .to_string_lossy()
                        .into_owned()
                        .into();
                    model
                })
                .collect();
            match crate::remote::apply(
                self,
                "mesh.export_batch",
                &serde_json::json!({"models": models}),
            ) {
                Ok(reply) => {
                    for item in reply["models"].as_array().into_iter().flatten() {
                        match item["error"].as_str() {
                            Some(error) => errors.push(error.to_string()),
                            None => {
                                written += 1;
                                over += usize::from(item["budget"]["ok"] == false);
                            }
                        }
                    }
                }
                Err(err) => errors.push(err),
            }
        }
        let over = if over > 0 {
            tr_fmt!(" {0} over budget.", over)
        } else {
            String::new()
        };
        self.status = match errors.first() {
            None => tr_fmt!(
                "Exported {0} models to {1}.{2}",
                written,
                shown(&folder),
                over
            ),
            Some(first) => tr_fmt!(
                "Exported {0} models; {1} failed: {2}",
                written,
                errors.len(),
                first
            ),
        };
    }

    pub(super) fn pick_render_path(&self) -> Option<PathBuf> {
        let name = format!("{}.png", self.active().name);
        let path = dialog::pick_save(None, "PNG", &["png"], &name)?;
        Some(if path.extension().is_some() {
            path
        } else {
            path.with_extension("png")
        })
    }

    pub fn recent_paths(&self) -> Vec<PathBuf> {
        self.recent.clone()
    }

    /// File > Grant Folder Access… in the App Sandbox: pick a folder that MCP
    /// tools may read and write from now on (`sandbox.rs`).
    pub fn grant_folder_dialog(&mut self) {
        let title = tr_mark!("Grant Froxel access to a folder");
        let Some(folder) = dialog::pick_folder(title, "") else {
            return;
        };
        self.status = match crate::sandbox::grant_folder(&folder) {
            Ok(()) => tr_fmt!(
                "Froxel can now read and write {0} and everything in it.",
                folder.display()
            ),
            Err(err) => err,
        };
    }

    pub(super) fn remember_path(&mut self, path: &Path) {
        remember(&mut self.recent, path);
        store_recent(&self.recent);
        crate::sandbox::keep_recent(&self.recent);
    }

    pub fn take_drops(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if dropped.is_empty() {
            return;
        }
        #[cfg(target_arch = "wasm32")]
        crate::web::take_drops(dropped, &["vox"], |session, files| {
            session.request_open(&files[0]);
        });
        #[cfg(not(target_arch = "wasm32"))]
        self.request_open(dropped[0].path());
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn graph_differences(left: Option<&VoxGraph>, right: Option<&VoxGraph>) -> Vec<String> {
    let (Some(left), Some(right)) = (left, right) else {
        return if left.is_none() && right.is_none() {
            Vec::new()
        } else {
            vec!["scene graph presence differs".into()]
        };
    };
    let mut out = Vec::new();
    if left.layers != right.layers {
        out.push(format!(
            "layer count or attributes: {} -> {}",
            left.layers.len(),
            right.layers.len()
        ));
    }
    if left.nodes.len() != right.nodes.len() {
        out.push(format!(
            "scene node count: {} -> {}",
            left.nodes.len(),
            right.nodes.len()
        ));
        return out;
    }
    for (index, (a, b)) in left.nodes.iter().zip(&right.nodes).enumerate() {
        if a.frames != b.frames {
            out.push(format!("node {index} frames differ"));
        }
        if a.name != b.name || a.attrs != b.attrs {
            out.push(format!("node {index} name or attributes differ"));
        }
        if a.t != b.t || a.rot != b.rot {
            out.push(format!("node {index} file transform differs"));
        }
        if a.kind != b.kind
            || a.child != b.child
            || a.children != b.children
            || a.models != b.models
        {
            out.push(format!("node {index} links differ"));
        }
    }
    // A model's voxels are a set: the order a file lists them in is not
    // part of the model, and other writers list them in other orders.
    let sorted = |graph: &VoxGraph| {
        graph
            .models
            .iter()
            .map(|model| {
                let mut voxels = model.voxels.clone();
                voxels.sort_unstable();
                (model.dims, voxels)
            })
            .collect::<Vec<_>>()
    };
    if sorted(left) != sorted(right) {
        out.push("stored model voxels differ".into());
    }
    if left.shift != right.shift {
        out.push(format!(
            "scene shift: {:?} -> {:?}",
            left.shift, right.shift
        ));
    }
    out
}

/// The two triangle counts of a preview reply for the status line.
fn counts_status(reply: &serde_json::Value) -> String {
    let preview = &reply["previewTriangles"];
    let export = &reply["export"];
    match export["error"].as_str() {
        Some(err) => tr_fmt!("Preview {0} triangles (unmerged); export: {1}", preview, err),
        None if export.is_null() => tr_fmt!("Preview {0} triangles (unmerged).", preview),
        None => tr_fmt!(
            "Preview {0} triangles (unmerged); export {1} triangles, {2} quads with the Export panel's options.",
            preview,
            export["triangles"],
            export["quads"]
        ),
    }
}

#[cfg(test)]
#[test]
fn replacement_requires_discard_or_successful_save() {
    let mut session = Session::new();
    session.mark_unsaved();
    assert!(!session.resolve_close(CloseAnswer::Cancel));
    let dir = tempfile::tempdir().unwrap();
    session.path = Some(dir.path().to_owned());
    assert!(!session.resolve_close(CloseAnswer::Save));
    assert!(session.has_unsaved_changes());
    assert!(session.resolve_close(CloseAnswer::DontSave));
    session.path = Some(dir.path().join("saved.vox"));
    assert!(session.resolve_close(CloseAnswer::Save));
    assert!(!session.has_unsaved_changes());
    // A browser may refuse the file later, and take it at another try.
    session.unstored = true;
    assert!(session.has_unsaved_changes());
    session.unstored = false;
    assert!(!session.has_unsaved_changes());
    session.unstored = true;
    assert!(session.resolve_close(CloseAnswer::Save), "a new save");
}
