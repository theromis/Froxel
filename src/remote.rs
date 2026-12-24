//! Document operations shared by the headless MCP session and the window's
//! control port. Screenshots are not applied here: only a live window can
//! take one.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use serde_json::{json, Map, Value};

type PaletteEdit = (stone::Writes, Vec<(u8, [u8; 3])>, Value);

mod batch;
mod blend;
mod collision;
mod edit;
mod export;
mod foliage;
pub(crate) mod hierarchy;
mod import;
pub(crate) mod links;
mod markers;
mod model_check;
pub(crate) use model_check::{
    finding_json, options as model_check_options, plan as repair_plan, repair_arg,
};
mod modifiers;
mod organic;
mod preview;
mod render;
pub(crate) mod sprites;
mod tileset;
pub(crate) use preview::{export_counts_json, overlay_json, MESH_OPTION_KEYS};
use preview::{preview, preview_camera, preview_lighting, preview_object};
mod sequence;
mod shapes;
mod silhouette;
mod skin;
mod space;
mod stone;
mod strands;
pub(crate) use batch::{batch_items, batch_tool_names, MAX_BATCH_ITEMS};
pub(crate) use blend::blend_writes as blend_shape_writes;
pub(crate) use collision::{collision_build, finish_reply as collision_reply};
pub(crate) use edit::{
    components_run, components_spec, mirror_prop, plates_writes, recolor_writes, reduce_writes,
    stroke_writes, terrace_writes,
};
pub use export::mesh_params;
pub(crate) use export::{bake_scene, lod_fill_option, lod_option, mesh_options};
use export::{export_batch, export_mesh, state_scene_shift};
pub(crate) use import::{
    import_plan, used_slots, DEFAULT_IMPORT_SIZE, DEFAULT_MAX_NEW_SLOTS, DEFAULT_TOLERANCE,
};
pub(crate) use markers::{marker_kind, marker_to_local};
pub(crate) use organic::{organic_writes, Organic};
pub(crate) use render::background;
#[cfg(test)]
pub(crate) use render::render_background;
use render::*;
use shapes::*;
pub(crate) use shapes::{
    break_spec, carve_writes, exclude_boxes, fill_writes_mirrored, generate_cells, scatter_spec,
    smooth_args, terrain_spec, tube_writes,
};
pub(crate) use silhouette::{
    decal_writes, fit_writes, hull_writes, optimize_writes, orient_writes, paint_writes,
    pixelate_writes, session_palette, views_paint_writes,
};
pub(crate) use skin::{skin_arg, skin_json};
pub(crate) use space::{is_world, space_prop, to_local, to_world_reply};
pub(crate) use stone::{cavity_writes, radial_writes, stone_writes, ShadedWrites, Stone};
pub(crate) use strands::{
    add_to as strand_add, bake_choice as strand_bake_choice, edit_in as strand_edit,
    list_json as strand_list, new_strand, remove_from as strand_remove,
};

use crate::state::{Cell, GlassMode, Session};

pub const NO_WINDOW: &str = "No window. Start the editor with `froxel --control PORT`, then `froxel mcp --connect 127.0.0.1:PORT`. Add `--launch` to open the window.";

/// Move the window camera. frame re-centres on every object first, so a
/// named view always shows the whole model.
fn set_view(session: &mut Session, params: &Value) -> Result<Value, String> {
    let (mut yaw, mut pitch) = view_angles(params)?;
    let preset = match opt_str(params, "preset")? {
        Some(name) => Some(crate::sheet::preset(&name, params.get("presets"))?),
        None => None,
    };
    if let Some(preset) = preset {
        yaw = yaw.or(Some(f64::from(preset.yaw)));
        pitch = pitch.or(Some(f64::from(preset.pitch)));
    }
    let placement = opt_f64(params, "placementYaw")?;
    if let Some(turn) = placement {
        // With no angle given this would turn further on every call.
        yaw = Some(yaw.ok_or("placementYaw needs yaw, view, or preset")? - turn);
    }
    let frame_selection = opt_bool(params, "frameSelection")?.unwrap_or(false);
    let frame = frame_selection || opt_bool(params, "frame")?.unwrap_or(true);
    if frame_selection && opt_bool(params, "frame")? == Some(false) {
        return Err("frameSelection frames the selection and needs frame".into());
    }
    let distance = opt_f64(params, "distance")?;
    if let Some(distance) = distance {
        if !frame {
            return Err("distance multiplies the framing distance and needs frame".into());
        }
        if distance.partial_cmp(&(0.0)) != Some(std::cmp::Ordering::Greater) || distance > 100.0 {
            return Err("distance is out of range".into());
        }
    }
    let orthographic =
        opt_bool(params, "orthographic")?.or(preset.map(|preset| preset.orthographic));
    let bones = opt_bool(params, "bones")?;
    let onion = opt_bool(params, "onionSkin")?;
    let onion_before = opt_f64(params, "onionBefore")?;
    let onion_after = opt_f64(params, "onionAfter")?;
    let one_frame = opt_bool(params, "oneFrame")?;
    let temporal = opt_f64(params, "temporalSmooth")?;
    let (old_yaw, old_pitch) = (session.yaw, session.pitch);
    if frame_selection {
        let (min, max) = session
            .selection_bounds()
            .ok_or("Nothing to frame: the selection is empty.")?;
        session.frame_camera();
        session.aim_box(min, max);
        session.distance *= distance.unwrap_or(1.0) as f32;
    } else if frame {
        session.frame_camera();
        session.distance *= distance.unwrap_or(1.0) as f32;
    }
    session.yaw = yaw.map_or(old_yaw, |deg| (deg as f32).to_radians());
    session.pitch = pitch.map_or(old_pitch, |deg| (deg as f32).to_radians());
    if let Some(orthographic) = orthographic {
        session.orthographic = orthographic;
    }
    if let Some(bones) = bones {
        session.view_bones = bones;
    }
    if let Some(on) = onion {
        session.onion.on = on;
    }
    if let Some(before) = onion_before {
        session.onion.before = before.clamp(0.0, 4.0) as u8;
    }
    if let Some(after) = onion_after {
        session.onion.after = after.clamp(0.0, 4.0) as u8;
    }
    if let Some(one_frame) = one_frame {
        session.render_one_frame = one_frame;
    }
    if let Some(temporal) = temporal {
        session.ema_floor = temporal as f32;
    }
    Ok(json!({
        "yaw": session.yaw.to_degrees(),
        "pitch": session.pitch.to_degrees(),
        "distance": session.distance,
        "target": session.target.to_array(),
        "orthographic": session.orthographic,
        "bones": session.view_bones,
        "onionSkin": session.onion.on,
        "onionBefore": session.onion.before,
        "onionAfter": session.onion.after,
        "oneFrame": session.render_one_frame,
        "temporalSmooth": session.ema_floor
    }))
}

/// MCP `set_tool`: the window's tool, mode, slot, and tool options. Ranges
/// are the schema's (`ops::check_arguments`).
fn set_tool(session: &mut Session, params: &Value) -> Result<Value, String> {
    use crate::state::{BrushShape, Tool, ToolMode};
    let tool = match opt_str(params, "tool")? {
        None => None,
        Some(name) => Some(
            Tool::ALL
                .into_iter()
                .find(|tool| tool.id() == name)
                .ok_or_else(|| format!("no tool `{name}`"))?,
        ),
    };
    let mode = match opt_str(params, "mode")?.as_deref() {
        None => None,
        Some("add") => Some(ToolMode::Add),
        Some("remove") => Some(ToolMode::Remove),
        Some("paint") => Some(ToolMode::Paint),
        Some(other) => return Err(format!("mode must be add, remove, or paint, not `{other}`")),
    };
    let shape = match opt_str(params, "shape")?.as_deref() {
        None => None,
        Some("square") => Some(BrushShape::Square),
        Some("circle") => Some(BrushShape::Circle),
        Some(other) => return Err(format!("shape must be square or circle, not `{other}`")),
    };
    let slot = params
        .get("slot")
        .map(|_| opt_i32_or(params, "slot", 0))
        .transpose()?;
    let size = params
        .get("size")
        .map(|_| opt_i32_or(params, "size", 1))
        .transpose()?;
    let seed = params
        .get("seedColor")
        .map(|_| opt_i32_or(params, "seedColor", 1))
        .transpose()?;
    let density = opt_f64(params, "density")?;
    if let Some(tool) = tool {
        session.tool = tool;
    }
    if let Some(mode) = mode {
        session.tool_mode = mode;
    }
    if let Some(slot) = slot {
        session.active_slot = slot as u8;
    }
    if let Some(size) = size {
        session.brush_size = size;
    }
    if let Some(shape) = shape {
        session.brush_shape = shape;
    }
    if let Some(seed) = seed {
        session.foliage_seed = seed;
    }
    if let Some(density) = density {
        session.foliage_density = density as f32;
    }
    Ok(json!({
        "tool": session.tool.id(),
        "mode": match session.tool_mode {
            ToolMode::Add => "add",
            ToolMode::Remove => "remove",
            ToolMode::Paint => "paint",
        },
        "slot": session.active_slot,
        "size": session.brush_size,
        "shape": match session.brush_shape {
            BrushShape::Square => "square",
            BrushShape::Circle => "circle",
        },
        "seedColor": session.foliage_seed,
        "density": session.foliage_density
    }))
}

/// How `render` traces its frames, and where the main view's albedo and
/// normal guides go.
struct RenderTo<'a> {
    width: u32,
    height: u32,
    samples: u32,
    seed: u32,
    gpu: bool,
    albedo: Option<&'a str>,
    normal: Option<&'a str>,
}

/// What the frames of one `render` call share: the GPU device and its
/// uploaded scene, and the CPU tracer's world. A single still starts from an
/// empty cache, so it traces exactly as before. `model` names the traced
/// model; a sequence bumps it when a frame swaps in another file or another
/// cell count, so nothing built for the last model is reused.
#[derive(Default)]
struct RenderCache {
    gpu: Option<crate::trace_gpu::Headless>,
    gpu_model: u64,
    world: Option<((u64, u64), crate::trace::StillWorld)>,
    model: u64,
    writer: Option<PngWriter>,
}

impl RenderCache {
    /// The next frame traces another model.
    fn model_changed(&mut self) {
        self.model = self.model.wrapping_add(1);
    }

    /// Encode and write the GPU frames' PNGs on another thread, so the next
    /// frame traces while the last one is compressed. [`Self::finish`]
    /// waits for them. The browser has no such thread.
    fn write_in_background(&mut self) {
        if !cfg!(target_arch = "wasm32") {
            self.writer.get_or_insert_with(PngWriter::new);
        }
    }

    /// Wait for the PNGs written in the background; the first error.
    fn finish(&mut self) -> Result<(), String> {
        match self.writer.take() {
            Some(writer) => writer.finish(),
            None => Ok(()),
        }
    }

    fn write_rgba(
        &mut self,
        path: &str,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    ) -> Result<(), String> {
        match &self.writer {
            Some(writer) => writer.send(path, width, height, rgba),
            None => crate::trace::write_rgba_png(Path::new(path), width, height, &rgba),
        }
    }
}

/// RGBA PNGs written in file order by one thread. At most two frames wait,
/// so a long sequence does not hold every frame in memory.
struct PngWriter {
    queue: std::sync::mpsc::SyncSender<(String, u32, u32, Vec<u8>)>,
    thread: std::thread::JoinHandle<Result<(), String>>,
}

impl PngWriter {
    fn new() -> Self {
        let (queue, frames) = std::sync::mpsc::sync_channel::<(String, u32, u32, Vec<u8>)>(2);
        let thread = std::thread::spawn(move || {
            let mut first_error = Ok(());
            for (path, width, height, rgba) in frames {
                let written = crate::trace::write_rgba_png(Path::new(&path), width, height, &rgba);
                if first_error.is_ok() {
                    first_error = written;
                }
            }
            first_error
        });
        Self { queue, thread }
    }

    fn send(&self, path: &str, width: u32, height: u32, rgba: Vec<u8>) -> Result<(), String> {
        self.queue
            .send((path.to_string(), width, height, rgba))
            .map_err(|_| "the PNG writer stopped".to_string())
    }

    fn finish(self) -> Result<(), String> {
        drop(self.queue);
        self.thread
            .join()
            .map_err(|_| "the PNG writer panicked".to_string())?
    }
}

/// Run one method on the session. A panic inside it is caught and becomes
/// an error: the edits since the last undo step are put back, so the MCP
/// server, the control port, and the window keep the document instead of
/// dying with it.
pub fn apply(session: &mut Session, method: &str, params: &Value) -> Result<Value, String> {
    let mark = session.undo_mark();
    let run = std::panic::AssertUnwindSafe(|| apply_unguarded(session, method, params));
    match std::panic::catch_unwind(run) {
        Ok(result) => result,
        Err(payload) => {
            session.recover_from_panic(mark);
            let detail = payload
                .downcast_ref::<&str>()
                .map(|text| text.to_string())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "no message".into());
            Err(format!(
                "internal error in {method}: {detail}. The document is as it was before the call; please report this."
            ))
        }
    }
}

fn apply_unguarded(session: &mut Session, method: &str, params: &Value) -> Result<Value, String> {
    let params = if params.is_null() {
        Value::Object(Map::new())
    } else {
        params.clone()
    };
    // A box given as min and max becomes the corners every tool reads,
    // before the world-space hand-off moves them.
    let mut params = params;
    if let Some(args) = params.as_object() {
        crate::ops::check_far(method, args)?;
    }
    crate::ops::bounds::normalize_method(method, &mut params)?;
    // split_parts reads its own space: its points are in the source's frame;
    // set_marker shifts by its marker object, which need not be the active one.
    if is_world(&params)? && !matches!(method, "object.split_parts" | "marker.set") {
        return apply_world(session, method, &params);
    }
    // After the world-space hand-off, which says so itself when a method
    // takes no space world, and which calls back here with local arguments.
    crate::ops::check_arguments(method, &params)?;
    crate::ops::fill_defaults(method, &mut params);
    #[cfg(test)]
    if method == "test.panic_after_edit" {
        session.write_cells(&[(0, 0, 0, 3)])?;
        panic!("a test panic");
    }
    match method {
        "document.new" => {
            session.replace_empty();
            Ok(json!({"ok": true}))
        }
        "document.open" => {
            let path = req_str(&params, "path")?;
            session.open_vox(Path::new(&path))?;
            match opt_str(&params, "detail")?.as_deref() {
                None | Some("summary") => Ok(open_summary(session)),
                Some("full") => inspect(session, &params),
                Some(_) => Err("detail must be summary or full".to_string()),
            }
        }
        "document.save" => {
            let path = match opt_str(&params, "path")? {
                Some(path) => path,
                None => session
                    .path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .ok_or_else(|| "document has no path; pass path".to_string())?,
            };
            session.write_vox(Path::new(&path))?;
            let voxels: usize = session
                .objects
                .iter()
                .map(|object| object.cells.values().filter(|slot| **slot != 0).count())
                .sum();
            // Models written: an object with a modifier stack or a link, or
            // a parent its children name, is one even without voxels.
            let objects = session.saved_models();
            Ok(json!({"path": path, "voxels": voxels, "objects": objects}))
        }
        "document.inspect" => inspect(session, &params),
        "voxel.batch" => batch::apply_batch(session, &params),
        "voxel.get" => {
            let (x, y, z) = xyz(&params)?;
            let palette = session.active().cells.get(&(x, y, z)).copied().unwrap_or(0);
            Ok(json!({"x": x, "y": y, "z": z, "palette": palette}))
        }
        "voxel.set" => {
            let (x, y, z) = xyz(&params)?;
            let palette = req_i32(&params, "palette")?;
            let changed = session.write_cells(&[(x, y, z, palette)])?;
            Ok(json!({"x": x, "y": y, "z": z, "palette": palette, "changed": changed}))
        }
        "voxel.set_many" => {
            let (writes, mirrored) = set_many_writes(&session.active().cells, &params)?;
            let changed = session.write_cells(&writes)?;
            let mut reply = json!({"changed": changed, "voxels": session.voxel_count()});
            if let Some(mirrored) = mirrored {
                reply["mirrored"] = json!(mirrored);
            }
            Ok(reply)
        }
        "voxel.fill" => sculpt_fill(session, &params, Sculpt::Box),
        "voxel.ellipsoid" => sculpt_fill(session, &params, Sculpt::Ellipsoid),
        "voxel.rounded" => sculpt_fill(session, &params, Sculpt::RoundedBox),
        "voxel.tube" => sculpt_fill(session, &params, Sculpt::Tube),
        "voxel.generate" => sculpt_fill(session, &params, Sculpt::Generate),
        "voxel.polygon" => sculpt_fill(session, &params, Sculpt::Polygon),
        "voxel.carve" => carve(session, &params),
        "voxel.recolor" => edit::recolor(session, &params),
        "voxel.surface_stroke" => edit::surface_stroke(session, &params),
        "voxel.shell_plates" => edit::shell_plates(session, &params),
        "voxel.components" => edit::components(session, &params),
        "model.check" => model_check::check_model(session, &params),
        "library.list" => {
            crate::state::library::list_tool(opt_str(&params, "name")?.as_deref(), true)
        }
        "library.insert" => crate::state::library::insert_tool(session, &params),
        "model.repair" => model_check::repair_model(session, &params),
        "voxel.deterrace" => edit::deterrace(session, &params),
        "voxel.reduce_palette" => edit::reduce_palette(session, &params),
        "object.split_parts" => edit::split_parts(session, &params),
        "voxel.smooth" => smooth(session, &params),
        "voxel.break" => break_end(session, &params),
        "voxel.scatter" => scatter(session, &params),
        "voxel.terrain" => terrain(session, &params),
        "voxel.joints" => stone::apply_stone(session, &params, Stone::Joints),
        "voxel.column_relief" => stone::apply_stone(session, &params, Stone::Relief),
        "voxel.weather" => stone::apply_stone(session, &params, Stone::Weather),
        "voxel.moss" => stone::apply_stone(session, &params, Stone::Moss),
        "voxel.algae" => stone::apply_stone(session, &params, Stone::Algae),
        "voxel.vines" => stone::apply_stone(session, &params, Stone::Vines),
        "voxel.sweep" => stone::apply_stone(session, &params, Stone::Sweep),
        "voxel.trim_outline" => stone::apply_stone(session, &params, Stone::Trim),
        "voxel.deform" => organic::apply_organic(session, &params, Organic::Deform),
        "voxel.loft" => organic::apply_organic(session, &params, Organic::Loft),
        "voxel.blend_shapes" => blend::apply_blend(session, &params),
        "voxel.brush" => organic::apply_organic(session, &params, Organic::Brush),
        "voxel.carve_from_views" => silhouette::carve_from_views(session, &params),
        "voxel.project_paint" => silhouette::project_paint(session, &params),
        "voxel.paint_from_views" => silhouette::paint_from_views(session, &params),
        "voxel.decal" => silhouette::decal(session, &params),
        "voxel.fit_to_views" => silhouette::fit_to_views(session, &params),
        "voxel.optimize_to_views" => silhouette::optimize_to_views(session, &params),
        "voxel.orient_to_views" => silhouette::orient_to_views(session, &params),
        "render.compare_silhouette" => silhouette::compare_silhouette(session, &params),
        "image.measure_sheet" => silhouette::measure_sheet(&params),
        "image.pixelate_views" => silhouette::pixelate_views(session, &params),
        "mesh.import" => import::apply_import(session, &params),
        "voxel.bark" => stone::apply_stone(session, &params, Stone::Bark),
        "voxel.planks" => stone::apply_stone(session, &params, Stone::Planks),
        "voxel.cavity_tint" => stone::apply_cavity(session, &params),
        "voxel.radial_relief" => stone::apply_radial(session, &params),
        "voxel.foliage" => stone::apply_stone(session, &params, Stone::Foliage),
        "marker.set" => markers::set_marker(session, &params),
        "marker.remove" => markers::remove_marker(session, &params),
        "marker.list" => Ok(markers::list_markers(session)),
        "marker.collision" => collision::collision_from_voxels(session, &params),
        "voxel.get_box" => {
            let cells: Vec<Value> = box_cells(&session.active().cells, &params)?
                .into_iter()
                .map(|(x, y, z, palette)| json!({"x": x, "y": y, "z": z, "palette": palette}))
                .collect();
            Ok(json!({"cells": cells}))
        }
        "face_uv.set" => {
            let face_uv = if opt_bool(&params, "off")?.unwrap_or(false) {
                None
            } else {
                let whole = |key: &str| {
                    params
                        .get(key)
                        .and_then(Value::as_u64)
                        .and_then(|value| u32::try_from(value).ok())
                        .ok_or_else(|| format!("{key} must be a whole number"))
                };
                Some(crate::export::face_uv::FaceUv {
                    seed: whole("seed")?,
                    steps: whole("steps")?,
                })
            };
            let changed = session.set_face_uv(face_uv);
            Ok(json!({"changed": changed, "faceUv": face_uv_json(session.face_uv)}))
        }
        "palette.set" => {
            let slots = palette_slots(&params)?;
            let changed = session.write_palette(&slots);
            Ok(json!({"changed": changed}))
        }
        "object.set_active" => {
            let index = req_i32(&params, "index")?;
            if index < 0 || index as usize >= session.objects.len() {
                return Err(format!(
                    "object index {index} is out of range ({} objects)",
                    session.objects.len()
                ));
            }
            session.select_object(index as usize);
            Ok(json!({"activeObject": session.selected}))
        }
        "object.add" => {
            let name = opt_str(&params, "name")?;
            let position = opt_ivec3(&params, "position")?.unwrap_or([0, 0, 0]);
            let size = opt_ivec3(&params, "size")?;
            let key = alias(&params, "makeActive", "make_active")?;
            let make_active = opt_bool(&params, key)?.unwrap_or(true);
            let index = session.add_object(name.as_deref(), position, size, make_active)?;
            Ok(json!({
                "index": index,
                "name": session.objects[index].name,
                "position": position,
                "activeObject": session.selected,
            }))
        }
        "object.set" => {
            let index = object_index(&params, session)?;
            let name = opt_str(&params, "name")?;
            let position = opt_ivec3(&params, "position")?;
            let hidden = opt_bool(&params, "hidden")?;
            session.set_object(index, name.as_deref(), position, hidden)?;
            let object = &session.objects[index];
            Ok(json!({
                "index": index,
                "name": object.name,
                "position": [object.translation.0, object.translation.1, object.translation.2],
                "hidden": object.hidden,
            }))
        }
        "object.remove" => {
            let index = object_index(&params, session)?;
            let count = session.objects.len();
            session.remove_object(index)?;
            let shifted = index + 1 < count;
            let mut body = json!({
                "removed": index,
                "objectCount": session.objects.len(),
                "activeObject": session.selected,
                "indicesShifted": shifted,
            });
            if shifted {
                body["note"] = json!(format!("object indices after {index} decreased by 1"));
            }
            Ok(body)
        }
        "edit.undo" => {
            if !session.can_undo() {
                return Err("nothing to undo".into());
            }
            session.undo();
            Ok(json!({"canUndo": session.can_undo(), "canRedo": session.can_redo()}))
        }
        "edit.redo" => {
            if !session.can_redo() {
                return Err("nothing to redo".into());
            }
            session.redo();
            Ok(json!({"canUndo": session.can_undo(), "canRedo": session.can_redo()}))
        }
        "rig.add" => {
            let name = req_str(&params, "name")?;
            let parent = opt_str(&params, "parent")?;
            let pivot = req_vec3(&params, "pivot")?;
            let rotation = opt_vec4(&params, "rotation")?;
            let rest = opt_vec4(&params, "rest")?;
            session.transaction(|session| {
                session.add_bone(&name, parent.as_deref(), pivot, rotation)?;
                if let Some(rest) = rest {
                    session.set_bone_rest(&name, rest)?;
                }
                Ok(())
            })?;
            Ok(json!({"name": name, "count": session.skeleton.bones.len()}))
        }
        "rig.set" => {
            let name = req_str(&params, "name")?;
            let parent = parent_update(&params)?;
            let mut pivot = opt_vec3(&params, "pivot")?;
            let rotation = opt_vec4(&params, "rotation")?;
            let rename = opt_str(&params, "rename")?;
            let rest = opt_vec4(&params, "rest")?;
            let rest_from_pose = opt_bool(&params, "restFromPose")?.unwrap_or(false);
            if rest.is_some() && rest_from_pose {
                return Err("give rest or restFromPose, not both".into());
            }
            let joint = opt_bool(&params, "joint")?.unwrap_or(false);
            if !joint && (params.get("snap").is_some() || params.get("band").is_some()) {
                return Err("snap and band need joint: true".into());
            }
            let report = if joint {
                if pivot.is_some() {
                    return Err("give pivot or joint, not both".into());
                }
                let report =
                    session.measure_joint(&name, parent.clone(), joint_options(&params)?)?;
                pivot = Some(report.joint.pivot);
                Some(report)
            } else {
                None
            };
            let current = rename.clone().unwrap_or_else(|| name.clone());
            let touches_bone =
                parent.is_some() || pivot.is_some() || rotation.is_some() || rename.is_some();
            session.transaction(|session| {
                if touches_bone || (rest.is_none() && !rest_from_pose) {
                    session.set_bone(&name, parent, pivot, rotation, rename.as_deref())?;
                }
                if let Some(rest) = rest {
                    session.set_bone_rest(&current, rest)?;
                }
                if rest_from_pose {
                    session.pose_to_rest(&current)?;
                }
                Ok(())
            })?;
            let mut reply = json!({"name": current});
            if rest.is_some() || rest_from_pose {
                if let Some(index) = session.skeleton.index_of(&current) {
                    reply["rest"] = json!(session.skeleton.bones[index].rest);
                }
            }
            if let Some(report) = report {
                let mut joint = report.to_json();
                joint["name"] = json!(current);
                reply = joint;
            }
            Ok(reply)
        }
        "rig.joints" => {
            let bones = match params.get("bones") {
                None | Some(Value::Null) => None,
                Some(Value::Array(items)) => Some(
                    items
                        .iter()
                        .map(|item| {
                            item.as_str()
                                .map(str::to_string)
                                .ok_or_else(|| "bones must be bone names".to_string())
                        })
                        .collect::<Result<Vec<String>, String>>()?,
                ),
                Some(_) => return Err("bones must be an array of bone names".into()),
            };
            let (placed, skipped) =
                session.place_joints(bones.as_deref(), joint_options(&params)?)?;
            Ok(json!({
                "placed": placed.iter().map(|r| r.to_json()).collect::<Vec<_>>(),
                "skipped": skipped.iter().map(|(name, reason)| json!({"name": name, "reason": reason})).collect::<Vec<_>>(),
            }))
        }
        "rig.remove" => {
            let name = req_str(&params, "name")?;
            session.remove_bone(&name)?;
            Ok(json!({"removed": name}))
        }
        "rig.bind" => {
            let index = req_i32(&params, "index")?;
            if index < 0 {
                return Err(format!(
                    "object index {index} is out of range ({} objects)",
                    session.objects.len()
                ));
            }
            let bone = bind_name(&params)?;
            session.bind_object(index as usize, bone.as_deref())?;
            Ok(json!({"index": index, "bone": bone}))
        }
        "rig.list" => Ok(bones_json(session)),
        "pose.set" => {
            let pose = render_pose(&params)?.ok_or("pose is required")?;
            session.set_pose(pose)?;
            Ok(json!({"bones": session.pose.len()}))
        }
        "pose.clip" => {
            let name = req_str(&params, "name")?;
            let time = opt_f64(&params, "time")?.unwrap_or(0.0) as f32;
            let looping = opt_bool(&params, "loop")?.unwrap_or(false);
            let (shown, length) = session.pose_at_clip(&name, time, looping)?;
            Ok(json!({
                "name": name,
                "time": shown,
                "length": length,
                "bones": session.pose.len(),
            }))
        }
        "pose.ik" => {
            let bone = req_str(&params, "bone")?;
            let target = glam::Vec3::from_array(req_vec3(&params, "target")?);
            let pole = opt_vec3(&params, "pole")?.map(glam::Vec3::from_array);
            let chain = opt_f64(&params, "chain")?.unwrap_or(2.0) as usize;
            let reach = session.solve_ik(&bone, chain, target, pole)?;
            let names: Vec<String> = crate::state::ik::chain_of(&session.skeleton, &bone, chain)?
                .into_iter()
                .map(|index| session.skeleton.bones[index].name.clone())
                .collect();
            Ok(json!({
                "bone": bone,
                "chain": names,
                "end": reach.end.to_array(),
                "distance": reach.distance,
                "reached": reach.distance < crate::state::ik::REACHED,
            }))
        }
        "pose.clear" => {
            session.clear_pose();
            Ok(json!({"bones": 0}))
        }
        "clip.add" => {
            let name = req_str(&params, "name")?;
            session.add_clip(&name)?;
            Ok(json!({"name": name}))
        }
        "clip.keys" => {
            let name = req_str(&params, "name")?;
            let bone = req_str(&params, "bone")?;
            let keys = clip_keys(&params)?;
            session.set_clip_keys(&name, &bone, keys)?;
            Ok(json!({"name": name, "bone": bone}))
        }
        "clip.list" => Ok(clips_json(session)),
        "clip.move_key" => {
            let name = req_str(&params, "name")?;
            let time = opt_f64(&params, "time")?.ok_or("time is required")? as f32;
            let to = opt_f64(&params, "to")?.ok_or("to is required")? as f32;
            let bone = opt_str(&params, "bone")?;
            let keys = session.move_clip_key(&name, time, to, bone.as_deref())?;
            Ok(json!({"name": name, "time": time, "to": to, "keys": keys}))
        }
        "clip.walk" => {
            let name = req_str(&params, "name")?;
            let feet: Vec<String> = params
                .get("feet")
                .and_then(Value::as_array)
                .map(|feet| {
                    feet.iter()
                        .filter_map(|foot| foot.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let [left, right] = &feet[..] else {
                return Err("feet must be two bone names [left, right]".into());
            };
            let mut spec = crate::state::walk::WalkSpec::new(&name, left, right);
            spec.hips = opt_str(&params, "hips")?;
            spec.chain = opt_f64(&params, "chain")?.unwrap_or(2.0) as usize;
            if let Some(forward) = opt_vec3(&params, "forward")? {
                spec.forward = glam::Vec3::from_array(forward);
            }
            spec.stride = opt_f64(&params, "stride")?.map(|value| value as f32);
            spec.lift = opt_f64(&params, "lift")?.map(|value| value as f32);
            spec.bob = opt_f64(&params, "bob")?.map(|value| value as f32);
            spec.duration = opt_f64(&params, "duration")?.unwrap_or(1.0) as f32;
            spec.keys = opt_f64(&params, "keys")?.unwrap_or(8.0) as usize;
            let report = session.walk_cycle(&spec)?;
            Ok(json!({
                "name": name,
                "leg": report.leg,
                "stride": report.stride,
                "lift": report.lift,
                "drop": report.drop,
                "bob": report.bob,
                "hips": report.hips,
                "bones": report.bones,
                "error": report.error,
            }))
        }
        "clip.retarget" => {
            let clip = req_str(&params, "clip")?;
            let path = opt_str(&params, "path")?.map(std::path::PathBuf::from);
            let name = opt_str(&params, "name")?;
            let mut map = std::collections::HashMap::new();
            if let Some(bones) = params.get("bones").filter(|bones| !bones.is_null()) {
                let bones = bones
                    .as_object()
                    .ok_or("bones must be an object of source bone to target bone")?;
                for (from, to) in bones {
                    let to = to
                        .as_str()
                        .ok_or_else(|| format!("bones `{from}` must name a bone"))?;
                    map.insert(from.clone(), to.to_string());
                }
            }
            let scale = opt_f64(&params, "scale")?.map(|scale| scale as f32);
            let made =
                session.retarget_clip(&clip, path.as_deref(), name.as_deref(), &map, scale)?;
            Ok(json!({
                "name": made.clip.name,
                "bones": made.clip.tracks.len(),
                "skipped": made.skipped,
                "scale": made.scale,
            }))
        }
        "clip.interpolation" => {
            let name = req_str(&params, "name")?;
            let kind = req_str(&params, "interpolation")?;
            let interpolation = crate::rig::Interpolation::from_name(&kind)
                .ok_or("interpolation must be linear, step, or smooth")?;
            let bone = opt_str(&params, "bone")?;
            let tracks = session.set_clip_interpolation(&name, interpolation, bone.as_deref())?;
            Ok(json!({"name": name, "interpolation": kind, "tracks": tracks}))
        }
        "clip.remove_key" => {
            let name = req_str(&params, "name")?;
            let time = opt_f64(&params, "time")?.ok_or("time is required")? as f32;
            let bone = opt_str(&params, "bone")?;
            let keys = session.remove_clip_key(&name, time, bone.as_deref())?;
            Ok(json!({"name": name, "time": time, "keys": keys}))
        }
        "clip.remove" => {
            let name = req_str(&params, "name")?;
            session.remove_clip(&name)?;
            Ok(json!({"name": name}))
        }
        "object.split" => edit::split_object(session, &params),
        "object.clear" => edit::clear_object(session, &params),
        "strand.add" => strands::add_strand(session, &params),
        "strand.edit" => strands::edit_strand(session, &params),
        "strand.remove" => strands::remove_strand(session, &params),
        "strand.list" => strands::list_strands(session, &params),
        "strand.bake" => strands::bake_strands(session, &params),
        "skin.set" => skin::set_skin(session, &params),
        "modifiers.set" => modifiers::set(session, &params),
        "modifiers.clear" => modifiers::clear(session, &params),
        "modifiers.get" => modifiers::get(session, &params),
        "object.instance" => links::instance(session, &params),
        "object.scatter" => links::scatter(session, &params),
        "object.set_instance" => links::set(session, &params),
        "object.make_independent" => links::independent(session, &params),
        "object.templates" => links::list(session, &params),
        "object.set_parent" => hierarchy::set_parent(session, &params),
        "object.group" => hierarchy::group(session, &params),
        "object.ungroup" => hierarchy::ungroup(session, &params),
        "object.snap" => hierarchy::snap(session, &params),
        "object.mirror" => {
            let index = req_i32(&params, "index")?;
            if index < 0 {
                return Err(format!(
                    "object index {index} is out of range ({} objects)",
                    session.objects.len()
                ));
            }
            let axis = match req_str(&params, "axis")?.as_str() {
                "x" => 0,
                "y" => 1,
                "z" => 2,
                _ => return Err("axis must be x, y, or z".into()),
            };
            let name = req_str(&params, "name")?;
            let position = opt_ivec3(&params, "position")?;
            let mirror_bones = opt_bool(&params, "mirrorBones")?.unwrap_or(false);
            let (created, bones) =
                session.mirror_object(index as usize, axis, &name, position, mirror_bones)?;
            let at = session.objects[created].translation;
            Ok(
                json!({"index": created, "name": name, "bones": bones, "position": [at.0, at.1, at.2]}),
            )
        }
        "render" => render_scene(session, &params),
        "render.flat" => model_view(session, &params),
        "render.preview" => preview(session, &params),
        "view.set" => set_view(session, &params),
        "view.tool" => set_tool(session, &params),
        "script.set" => {
            let index = script_index(session, &params)?;
            let source = req_str(&params, "source")?;
            session.set_script(index, &source)?;
            Ok(script_json(session, index))
        }
        "script.get" => {
            let index = script_index(session, &params)?;
            Ok(script_json(session, index))
        }
        "script.params" => {
            let index = script_index(session, &params)?;
            let values = params
                .get("values")
                .and_then(Value::as_object)
                .ok_or("values must be an object")?;
            let mut updates = Vec::new();
            for (name, value) in values {
                let Some(spec) = session.objects[index]
                    .script
                    .params
                    .iter()
                    .find(|param| param.name == *name)
                else {
                    return Err(format!("unknown parameter `{name}`"));
                };
                let parsed = crate::script::parse_param(&spec.value, value)
                    .map_err(|err| format!("`{name}`: {err}"))?;
                updates.push((name.clone(), parsed));
            }
            session.set_script_params(index, &updates)?;
            Ok(serde_json::json!({
                "params": session.objects[index]
                    .script
                    .params
                    .iter()
                    .map(crate::script::param_json)
                    .collect::<Vec<_>>()
            }))
        }
        "script.params.list" => {
            let index = script_index(session, &params)?;
            Ok(serde_json::json!({
                "params": session.objects[index]
                    .script
                    .params
                    .iter()
                    .map(crate::script::param_json)
                    .collect::<Vec<_>>()
            }))
        }
        "script.regenerate" => {
            let index = script_index(session, &params)?;
            let timeout = match params.get("timeoutSeconds") {
                None | Some(Value::Null) => Some(crate::script::SCRIPT_TIMEOUT),
                Some(value) => {
                    let seconds = value
                        .as_f64()
                        .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
                        .ok_or("timeoutSeconds must be a number >= 0")?;
                    std::time::Duration::try_from_secs_f64(seconds)
                        .ok()
                        .filter(|_| seconds > 0.0)
                }
            };
            session.regenerate_script_within(index, timeout)?;
            Ok(serde_json::json!({
                "object": index,
                "voxels": session.objects[index].cells.len(),
                "objects": session.objects.len(),
            }))
        }
        "mesh.export" => export_mesh(session, &params),
        "sprites.export" => sprites::export(session, &params),
        "sprites.animate" => sprites::animate(session, &params),
        "mesh.export_batch" => export_batch(session, &params),
        "mesh.export_tileset" => tileset::export_tileset(session, &params),
        "project.status" => crate::project::status_tool(&params),
        "project.build" => crate::project::build_tool(&params),
        "mesh.bake_scene" => bake_scene(&params),
        "mesh.export_variants" => crate::variants::export_variants(session, &params),
        "ui.screenshot" | "ui.inspect" | "ui.click" => Err(NO_WINDOW.into()),
        "control.methods" => Ok(crate::ops::methods_help()),
        "ping" => Ok(json!("pong")),
        "server.version" => Ok(json!(env!("CARGO_PKG_VERSION"))),
        other => Err(format!(
            "unknown method `{other}`; `control.methods` lists them"
        )),
    }
}

/// A tool with `space: "world"`: its world cells become the local cells of
/// the object it edits (the active one; `split_object`'s source), and the
/// reply's coordinates world cells again.
fn apply_world(session: &mut Session, method: &str, params: &Value) -> Result<Value, String> {
    let object = match method {
        "object.split" => edit::object_arg(session, params, "index")?.unwrap_or(session.selected),
        _ => session
            .selected
            .min(session.objects.len().saturating_sub(1)),
    };
    let offset = session.objects[object].translation;
    let local = to_local(method, params, offset)?;
    let mut reply = apply(session, method, &local)?;
    let reply_offset = match method {
        // The bounds of a split are the target's local cells.
        "object.split" => {
            let at = &reply["position"];
            let axis = |i: usize| at[i].as_i64().unwrap_or(0) as i32;
            (axis(0), axis(1), axis(2))
        }
        _ => offset,
    };
    space::to_world_reply(&mut reply, reply_offset);
    Ok(reply)
}

/// The `reply` option of the export tools: `compact` (the default) counts
/// the markers by kind, `full` lists each one.
pub(crate) fn full_reply(params: &Value) -> Result<bool, String> {
    match params.get("reply") {
        None | Some(Value::Null) => Ok(false),
        Some(Value::String(mode)) if mode == "compact" => Ok(false),
        Some(Value::String(mode)) if mode == "full" => Ok(true),
        Some(_) => Err("reply must be \"compact\" or \"full\"".into()),
    }
}

/// Markers as `{kind: count}`, from a `markers_json` list.
pub(crate) fn marker_counts(markers: &Value) -> Value {
    let mut kinds = Map::new();
    for marker in markers.as_array().into_iter().flatten() {
        let kind = marker["kind"].as_str().unwrap_or("other").to_string();
        let count = kinds.get(&kind).and_then(Value::as_u64).unwrap_or(0);
        kinds.insert(kind, json!(count + 1));
    }
    Value::Object(kinds)
}

/// An export reply's markers: every one with `full`, else counted by kind.
fn reply_markers(session: &Session, full: bool) -> Value {
    let markers = session.markers_json();
    if full {
        markers
    } else {
        marker_counts(&markers)
    }
}

/// Object names listed by the `document.open` summary before it gives a count.
const SUMMARY_OBJECT_NAMES: usize = 20;

/// The short `document.open` reply: counts and bounds, and the first object
/// names, without per-object rows or palette entries.
fn open_summary(session: &Session) -> Value {
    let voxels: usize = session
        .objects
        .iter()
        .map(|object| object.cells.len())
        .sum();
    let names: Vec<&str> = session
        .objects
        .iter()
        .take(SUMMARY_OBJECT_NAMES)
        .map(|object| object.name.as_str())
        .collect();
    let palette = palette_rows(session, false);
    let motion = motion_rows(session);
    let mut reply = json!({
        "path": session.path.as_ref().map(|p| p.display().to_string()),
        "activeObject": session.selected,
        "objectCount": session.objects.len(),
        "voxels": voxels,
        "bounds": bounds_json(session.world_bounds().into_iter().flat_map(|(min, max)| [min, max])),
        "canUndo": session.can_undo(),
        "canRedo": session.can_redo(),
        "bones": session.skeleton.bones.len(),
        "paletteSlots": palette.as_object().map_or(0, |rows| rows.len()),
        "motionSlots": motion.as_object().map_or(0, |rows| rows.len()),
        "objectNames": names,
        "warnings": session.load_warnings,
        "moreObjects": session.objects.len().saturating_sub(SUMMARY_OBJECT_NAMES),
    });
    state_scene_shift(session, &mut reply);
    reply
}

fn inspect(session: &Session, params: &Value) -> Result<Value, String> {
    let full_palette = opt_bool(params, "fullPalette")?.unwrap_or(false);
    let objects: Vec<Value> = session
        .objects
        .iter()
        .enumerate()
        .map(|(index, object)| {
            json!({
                "index": index,
                "name": object.name,
                "hidden": object.hidden,
                "active": index == session.selected,
                "model": index,
                "voxels": object.cells.len(),
                "bounds": bounds_json(object.cells.keys().copied()),
                "position": [object.translation.0, object.translation.1, object.translation.2],
                "translation": [object.translation.0, object.translation.1, object.translation.2],
                "bone": object.bone,
                "skin": object.skin.as_ref().map(skin_json),
                "bricks": if object.skin.is_some() { session.skin_boxes(index).len() } else { 0 },
                "template": object.link.as_ref().map(|link| json!({"id": link.template.id, "name": link.template.name})),
                "parent": object.parent,
            })
        })
        .collect();
    let voxels: usize = session
        .objects
        .iter()
        .map(|object| object.cells.len())
        .sum();
    let mut reply = json!({
        "path": session.path.as_ref().map(|p| p.display().to_string()),
        "activeObject": session.selected,
        "objectCount": session.objects.len(),
        "voxels": voxels,
        "bounds": bounds_json(session.world_bounds().into_iter().flat_map(|(min, max)| [min, max])),
        "activeBounds": bounds_json(session.active().cells.keys().copied()),
        "unsynced": false,
        "canUndo": session.can_undo(),
        "canRedo": session.can_redo(),
        "objects": objects,
        "bones": bone_rows(session),
        "palette": palette_rows(session, full_palette),
        "motion": motion_rows(session),
        "faceUv": face_uv_json(session.face_uv),
        "markers": session.markers_json(),
    });
    state_scene_shift(session, &mut reply);
    Ok(reply)
}

/// The document's face UVs as `set_face_uv` takes them, or null when off.
pub(crate) fn face_uv_json(face_uv: Option<crate::export::face_uv::FaceUv>) -> Value {
    match face_uv {
        Some(face_uv) => json!({"seed": face_uv.seed, "steps": face_uv.steps}),
        None => Value::Null,
    }
}

/// Palette colours keyed by index: the slots some cell uses, or every slot.
fn palette_rows(session: &Session, full: bool) -> Value {
    let mut used = [full; 256];
    for object in &session.objects {
        for slot in object.cells.values() {
            used[*slot as usize] = true;
        }
    }
    used[0] = full;
    let rows: serde_json::Map<String, Value> = (0..256)
        .filter(|&index| used[index])
        .map(|index| (index.to_string(), json!(hex_color(session.palette[index]))))
        .collect();
    Value::Object(rows)
}

/// Slots whose motion is not the default (`none` at amount 1), keyed by index.
fn motion_rows(session: &Session) -> Value {
    let rows: serde_json::Map<String, Value> = session
        .materials
        .iter()
        .enumerate()
        .filter(|(_, material)| {
            material.motion != crate::state::Motion::None || material.motion_amount != 1.0
        })
        .map(|(index, material)| {
            (
                index.to_string(),
                json!({"kind": material.motion.as_str(), "amount": short_f32(material.motion_amount)}),
            )
        })
        .collect();
    Value::Object(rows)
}

fn bounds_json(cells: impl IntoIterator<Item = crate::state::Cell>) -> Value {
    let mut iter = cells.into_iter();
    let Some(first) = iter.next() else {
        return Value::Null;
    };
    let mut min = first;
    let mut max = first;
    for cell in iter {
        min.0 = min.0.min(cell.0);
        min.1 = min.1.min(cell.1);
        min.2 = min.2.min(cell.2);
        max.0 = max.0.max(cell.0);
        max.1 = max.1.max(cell.1);
        max.2 = max.2.max(cell.2);
    }
    json!({"min": [min.0, min.1, min.2], "max": [max.0, max.1, max.2]})
}

/// The f64 that prints like the f32, so 0.3 is not 0.30000001192092896.
fn short_f32(value: f32) -> f64 {
    value.to_string().parse().unwrap_or(value as f64)
}

fn hex_color(rgba: [u8; 4]) -> String {
    format!(
        "#{:02x}{:02x}{:02x}{:02x}",
        rgba[0], rgba[1], rgba[2], rgba[3]
    )
}

fn xyz(params: &Value) -> Result<(i32, i32, i32), String> {
    Ok((
        req_i32(params, "x")?,
        req_i32(params, "y")?,
        req_i32(params, "z")?,
    ))
}

pub(crate) fn rgba_value(value: &Value, what: &str) -> Result<([u8; 4], bool), String> {
    let bad = || format!("{what} must be #rrggbb, #rrggbbaa, or [r, g, b, a?] in 0..255");
    match value {
        Value::String(text) => {
            let hex = text.trim();
            let hex = hex.strip_prefix('#').unwrap_or(hex);
            if !(hex.len() == 6 || hex.len() == 8) || !hex.is_ascii() {
                return Err(bad());
            }
            let mut rgba = [0, 0, 0, 255];
            for (i, channel) in rgba.iter_mut().enumerate().take(hex.len() / 2) {
                *channel = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).map_err(|_| bad())?;
            }
            Ok((rgba, hex.len() == 8))
        }
        Value::Array(items) if items.len() == 3 || items.len() == 4 => {
            let mut rgba = [0, 0, 0, 255];
            for (channel, item) in rgba.iter_mut().zip(items) {
                *channel = item
                    .as_u64()
                    .filter(|value| *value <= 255)
                    .ok_or_else(bad)? as u8;
            }
            Ok((rgba, items.len() == 4))
        }
        _ => Err(bad()),
    }
}

/// A pose map: each bone is a quaternion `[x, y, z, w]`, or an object with
/// optional `rotation` and `scale` `[x, y, z]`.
pub(super) fn render_pose(params: &Value) -> Result<Option<crate::rig::Pose>, String> {
    match params.get("pose") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(map)) => {
            let mut pose = crate::rig::Pose::new();
            for (name, value) in map {
                let extra = match value {
                    Value::Object(_) => crate::rig::BonePose {
                        rotation: opt_vec4(value, "rotation")?
                            .unwrap_or(crate::rig::IDENTITY_ROTATION),
                        scale: opt_vec3(value, "scale")?.unwrap_or([1.0, 1.0, 1.0]),
                        offset: opt_vec3(value, "offset")?.unwrap_or([0.0; 3]),
                    },
                    _ => {
                        let rotation = as_vec(value, 4).ok_or_else(|| {
                            format!(
                                "pose `{name}` must be [x, y, z, w] or {{rotation, scale, offset}}"
                            )
                        })?;
                        crate::rig::BonePose::rotation([
                            rotation[0],
                            rotation[1],
                            rotation[2],
                            rotation[3],
                        ])
                    }
                };
                pose.insert(name.clone(), extra);
            }
            Ok(Some(pose))
        }
        Some(_) => Err("pose must be an object of bone poses".into()),
    }
}

/// A shape of MCP `fill_box`, `fill_ellipsoid`, `fill_rounded_box`,
/// `fill_tube`, and `carve`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Sculpt {
    Box,
    Ellipsoid,
    RoundedBox,
    Tube,
    /// MCP `generate`: the editor's Generator tool.
    Generate,
    /// MCP `fill_polygon`: an outline extruded along an axis.
    Polygon,
}

/// `mode` of a fill: `replace` writes every cell of the shape, `empty` only
/// the empty ones, `paint` only the solid ones, and `intersect` erases the
/// solid cells outside the shape, keeping those inside as they are.
#[derive(Clone, Copy, PartialEq)]
enum FillMode {
    Replace,
    Empty,
    Paint,
    Intersect,
}

/// One palette index, or a list of them, under `key`.
fn slot_list(params: &Value, key: &str) -> Result<Vec<u8>, String> {
    let bad = || format!("{key} must be a palette index 1..=255 or a list of them");
    let values: Vec<Value> = match params.get(key) {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(list)) => list.clone(),
        Some(one) => vec![one.clone()],
    };
    if values.len() > 64 {
        return Err(format!("{key} takes at most 64 indices"));
    }
    values
        .iter()
        .map(|v| {
            as_i32(v)
                .filter(|slot| (1..=255).contains(slot))
                .map(|slot| slot as u8)
                .ok_or_else(bad)
        })
        .collect()
}

fn clip_keys(params: &Value) -> Result<Vec<crate::rig::ClipKey>, String> {
    let keys = params
        .get("keys")
        .and_then(Value::as_array)
        .ok_or("keys must be a list")?;
    let mut out = Vec::new();
    for key in keys {
        let time = key
            .get("time")
            .and_then(Value::as_f64)
            .ok_or("key time is required")? as f32;
        let rotation = opt_vec4(key, "rotation")?;
        let translation = opt_vec3(key, "translation")?;
        let scale = opt_vec3(key, "scale")?.unwrap_or([1.0, 1.0, 1.0]);
        out.push(crate::rig::ClipKey {
            time,
            rotation,
            translation,
            scale,
        });
    }
    Ok(out)
}

pub(crate) fn clips_json(session: &Session) -> Value {
    json!({
        "clips": session.clips.iter().map(|clip| json!({
            "name": clip.name,
            "bones": clip.tracks.iter().map(|track| json!({
                "bone": track.bone,
                "interpolation": track.interpolation.name(),
                "keys": track.keys.iter().map(|key| json!({
                    "time": key.time,
                    "rotation": key.rotation,
                    "translation": key.translation,
                    "scale": key.scale
                })).collect::<Vec<_>>()
            })).collect::<Vec<_>>()
        })).collect::<Vec<_>>()
    })
}

fn box_corners(params: &Value) -> Result<(i32, i32, i32, i32, i32, i32), String> {
    let x0 = req_i32(params, "x0")?;
    let y0 = req_i32(params, "y0")?;
    let z0 = req_i32(params, "z0")?;
    let x1 = req_i32(params, "x1")?;
    let y1 = req_i32(params, "y1")?;
    let z1 = req_i32(params, "z1")?;
    Ok((
        x0.min(x1),
        y0.min(y1),
        z0.min(z1),
        x0.max(x1),
        y0.max(y1),
        z0.max(z1),
    ))
}

/// The writes of MCP `set_voxels` against `cells`: its `cells`, and with
/// `mirror` each one again across the plane (a cell written on both sides
/// keeps the slot given for it). Also the count only the mirror wrote. Rhai
/// scripts call this.
pub(crate) fn set_many_writes(
    cells: &HashMap<Cell, u8>,
    params: &Value,
) -> Result<(stone::Writes, Option<usize>), String> {
    let writes = cell_writes(params)?;
    let mirror = edit::mirror_arg(cells, params)?;
    let (writes, _, mirrored) =
        crate::tools::mirrored(cells, mirror, |_| Ok((writes.clone(), ())))?;
    Ok((writes, mirror.map(|_| mirrored)))
}

/// The writes of MCP `set_voxels` from its `cells`.
pub(crate) fn cell_writes(params: &Value) -> Result<stone::Writes, String> {
    let cells = params
        .get("cells")
        .and_then(Value::as_array)
        .ok_or("missing array cells")?;
    if cells.len() > 200_000 {
        return Err("too many cells (limit 200000)".into());
    }
    cells.iter().map(read_cell).collect()
}

/// The solid cells of MCP `get_voxels` in the box of `params`, sorted by
/// x, then y, then z. Rhai scripts call this.
pub(crate) fn box_cells(
    cells: &HashMap<Cell, u8>,
    params: &Value,
) -> Result<Vec<(i32, i32, i32, u8)>, String> {
    let (x0, y0, z0, x1, y1, z1) = box_corners(params)?;
    let mut found: Vec<_> = cells
        .iter()
        .filter(|(&(x, y, z), _)| {
            (x0..=x1).contains(&x) && (y0..=y1).contains(&y) && (z0..=z1).contains(&z)
        })
        .map(|(&(x, y, z), &palette)| (x, y, z, palette))
        .collect();
    if found.len() > 100_000 {
        return Err("too many cells (limit 100000)".into());
    }
    found.sort_unstable();
    Ok(found)
}

fn read_cell(value: &Value) -> Result<(i32, i32, i32, i32), String> {
    if let Some(arr) = value.as_array() {
        if arr.len() != 4 {
            return Err("cell array must be [x, y, z, palette]".into());
        }
        return Ok((
            as_i32(&arr[0]).ok_or("cell x must be an integer")?,
            as_i32(&arr[1]).ok_or("cell y must be an integer")?,
            as_i32(&arr[2]).ok_or("cell z must be an integer")?,
            as_i32(&arr[3]).ok_or("cell palette must be an integer")?,
        ));
    }
    Ok((
        req_i32(value, "x")?,
        req_i32(value, "y")?,
        req_i32(value, "z")?,
        req_i32(value, "palette")?,
    ))
}

fn script_index(session: &Session, params: &Value) -> Result<usize, String> {
    match params.get("object") {
        None | Some(Value::Null) => Ok(session
            .selected
            .min(session.objects.len().saturating_sub(1))),
        Some(value) => {
            let index = value.as_i64().ok_or("object must be an integer")?;
            if index < 0 || index as usize >= session.objects.len() {
                return Err(format!(
                    "object index {index} is out of range ({} objects)",
                    session.objects.len()
                ));
            }
            Ok(index as usize)
        }
    }
}

fn script_json(session: &Session, index: usize) -> Value {
    let script = &session.objects[index].script;
    json!({
        "object": index,
        "source": script.source,
        "auto": script.auto,
        "params": script.params.iter().map(crate::script::param_json).collect::<Vec<_>>(),
    })
}

fn palette_slots(params: &Value) -> Result<Vec<crate::state::PaletteChange>, String> {
    let one = params.get("index").is_some();
    let many = params.get("entries").is_some();
    if one == many {
        return Err("pass index with color or r, g, b, or entries, not both".into());
    }
    if one {
        return Ok(vec![one_slot(params)?]);
    }
    let entries = params
        .get("entries")
        .and_then(Value::as_array)
        .ok_or("entries must be an array")?;
    if entries.len() > 256 {
        return Err("too many palette entries (limit 256)".into());
    }
    let mut slots = Vec::with_capacity(entries.len());
    let keys = crate::ops::tool_keys("set_palette", &["entries"]);
    for (n, entry) in entries.iter().enumerate() {
        if let Some(map) = entry.as_object() {
            crate::ops::check_item_keys(&format!("set_palette entry {n}"), map, &keys)?;
        }
        slots.push(one_slot(entry)?);
    }
    Ok(slots)
}

fn one_slot(value: &Value) -> Result<crate::state::PaletteChange, String> {
    // index and motionAmount are in their schema ranges: a call's by
    // ops::check_arguments, an entry's by check_tool_ranges below.
    let index = req_i32(value, "index")?;
    // An entry's numbers are checked against the schema as a call's are.
    if let Some(map) = value.as_object() {
        crate::ops::check_tool_ranges("set_palette", map)?;
    }
    let channels = ["r", "g", "b"].iter().any(|key| value.get(*key).is_some());
    let keeps_colour = !channels && value.get("color").is_none() && value.get("a").is_none();
    let [r, g, b, a] = match value.get("color") {
        Some(color) => {
            if channels {
                return Err("pass color or r, g, b, not both".into());
            }
            let (rgba, has_alpha) = rgba_value(color, "color")?;
            match value.get("a") {
                Some(_) if has_alpha => {
                    return Err("color #rrggbbaa already gives alpha; leave out a".into())
                }
                Some(_) => [rgba[0], rgba[1], rgba[2], byte(value, "a")?],
                None => rgba,
            }
        }
        None if keeps_colour => [0; 4],
        None if !channels => return Err("pass color (\"#rrggbb\") or r, g, b".into()),
        None => [
            byte(value, "r")?,
            byte(value, "g")?,
            byte(value, "b")?,
            match value.get("a") {
                None => 255,
                Some(_) => byte(value, "a")?,
            },
        ],
    };
    let motion = match value.get("motion") {
        None => None,
        Some(found) => {
            let text = found.as_str().ok_or("motion must be none, sway, or bob")?;
            Some(crate::state::Motion::parse(text).ok_or("motion must be none, sway, or bob")?)
        }
    };
    let key = alias(value, "motionAmount", "motion_amount")?;
    let amount = opt_f64(value, key)?.map(|number| number as f32);
    let number = |key: &str| -> Result<Option<f32>, String> {
        Ok(opt_f64(value, key)?.map(|found| found as f32))
    };
    let material = crate::state::MaterialChange {
        ty: match opt_str(value, "material")? {
            None => None,
            Some(text) => Some(crate::state::MaterialType::from_key(&text).ok_or_else(|| {
                format!("material must be diffuse, metal, emissive, or glass, not `{text}`")
            })?),
        },
        roughness: number("roughness")?,
        metallic: number("metallic")?,
        transparency: number("transparency")?,
        ior: number("ior")?,
        // Shown 0..100, kept as a share.
        emission: number("emission")?.map(|value| value / 100.0),
        power: match value.get("power") {
            None | Some(Value::Null) => None,
            Some(found) => Some(found.as_i64().ok_or("power must be a whole number")? as i32),
        },
    };
    if keeps_colour && motion.is_none() && amount.is_none() && material_is_empty(&material) {
        return Err(
            "pass color (\"#rrggbb\") or r, g, b, or a motion or material to change".into(),
        );
    }
    Ok(crate::state::PaletteChange {
        index: index as u8,
        rgba: (!keeps_colour).then_some([r, g, b, a]),
        motion,
        amount,
        material,
    })
}

fn material_is_empty(material: &crate::state::MaterialChange) -> bool {
    material.ty.is_none()
        && material.roughness.is_none()
        && material.metallic.is_none()
        && material.transparency.is_none()
        && material.ior.is_none()
        && material.emission.is_none()
        && material.power.is_none()
}

fn byte(value: &Value, key: &str) -> Result<u8, String> {
    let n = req_i32(value, key)?;
    u8::try_from(n).map_err(|_| format!("{key} must be 0..255"))
}

pub fn req_str(value: &Value, key: &str) -> Result<String, String> {
    opt_str(value, key)?.ok_or_else(|| format!("missing string {key}"))
}

/// A whole-number argument, or `fallback` when it is left out. Its range is
/// the schema's, which `ops::check_arguments` has already checked.
pub(crate) fn opt_i32_or(value: &Value, key: &str, fallback: i32) -> Result<i32, String> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(fallback),
        Some(found) => as_i32(found).ok_or_else(|| format!("{key} must be a whole number")),
    }
}

fn opt_i32_range(value: &Value, key: &str, fallback: i32, lo: i32, hi: i32) -> Result<i32, String> {
    match value.get(key) {
        None => Ok(fallback),
        Some(found) => {
            let Some(number) = as_i32(found) else {
                return Err(format!("{key} is out of range"));
            };
            if number < lo || number > hi {
                return Err(format!("{key} is out of range"));
            }
            Ok(number)
        }
    }
}

fn opt_f64(value: &Value, key: &str) -> Result<Option<f64>, String> {
    match value.get(key) {
        None => Ok(None),
        Some(found) => {
            let Some(number) = found.as_f64() else {
                return Err(format!("{key} must be a number"));
            };
            if !number.is_finite() {
                return Err(format!("{key} must be a number"));
            }
            Ok(Some(number))
        }
    }
}

fn object_index(params: &Value, session: &Session) -> Result<usize, String> {
    let index = req_i32(params, "index")?;
    if index < 0 || index as usize >= session.objects.len() {
        return Err(format!(
            "object index {index} is out of range ({} objects)",
            session.objects.len()
        ));
    }
    Ok(index as usize)
}

fn opt_ivec3(value: &Value, key: &str) -> Result<Option<[i32; 3]>, String> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(found) => Ok(Some(ivec3(found, key)?)),
    }
}

fn ivec3(value: &Value, key: &str) -> Result<[i32; 3], String> {
    let items = value
        .as_array()
        .ok_or_else(|| format!("{key} must be [x, y, z]"))?;
    if items.len() != 3 {
        return Err(format!("{key} must be [x, y, z]"));
    }
    let mut out = [0; 3];
    for (axis, item) in items.iter().enumerate() {
        let number = if let Some(number) = item.as_i64() {
            number
        } else if let Some(number) = item.as_f64() {
            if !number.is_finite() || number.fract() != 0.0 {
                return Err(format!("{key} must be integer voxel coordinates"));
            }
            number as i64
        } else {
            return Err(format!("{key} must be integer voxel coordinates"));
        };
        out[axis] = i32::try_from(number).map_err(|_| format!("{key} is out of range"))?;
    }
    Ok(out)
}

/// The key to read for an option spelt `key`, or `old` from before it was
/// renamed. Both names still work; passing both is an error.
pub(crate) fn alias<'a>(value: &Value, key: &'a str, old: &'a str) -> Result<&'a str, String> {
    match (value.get(key).is_some(), value.get(old).is_some()) {
        (true, true) => Err(format!("pass {key} or {old} (its older name), not both")),
        (false, true) => Ok(old),
        _ => Ok(key),
    }
}

fn opt_bool(value: &Value, key: &str) -> Result<Option<bool>, String> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(flag)) => Ok(Some(*flag)),
        Some(_) => Err(format!("{key} must be a boolean")),
    }
}

pub(crate) fn bones_json(session: &Session) -> Value {
    json!({"bones": bone_rows(session)})
}

fn bone_rows(session: &Session) -> Vec<Value> {
    session
        .skeleton
        .bones
        .iter()
        .map(|bone| {
            let objects: Vec<usize> = session
                .objects
                .iter()
                .enumerate()
                .filter(|(_, object)| object.bone.as_deref() == Some(bone.name.as_str()))
                .map(|(index, _)| index)
                .collect();
            json!({
                "name": bone.name,
                "parent": bone.parent,
                "pivot": bone.pivot,
                "rotation": bone.rotation,
                "rest": bone.rest,
                "objects": objects,
            })
        })
        .collect()
}

/// `snap` and `band` of `place_joints` and `set_bone` `joint`.
fn joint_options(value: &Value) -> Result<crate::state::JointOptions, String> {
    let mut options = crate::state::JointOptions::default();
    if let Some(snap) = opt_str(value, "snap")? {
        options.snap = crate::state::JointSnap::parse(&snap)?;
    }
    if let Some(band) = opt_f64(value, "band")? {
        if !(0.0..=64.0).contains(&band) {
            return Err(format!("band must be 0 to 64 cells ({band})"));
        }
        options.band = band as f32;
    }
    Ok(options)
}

fn parent_update(value: &Value) -> Result<Option<Option<String>>, String> {
    match value.get("parent") {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(text)) => Ok(Some(Some(text.clone()))),
        Some(_) => Err("parent must be a bone name or null".into()),
    }
}

fn bind_name(value: &Value) -> Result<Option<String>, String> {
    match value.get("bone") {
        None => Err("missing bone".into()),
        Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err("bone must be a name or null".into()),
    }
}

fn req_vec3(value: &Value, key: &str) -> Result<[f32; 3], String> {
    let found = value.get(key).ok_or_else(|| format!("missing {key}"))?;
    as_vec(found, 3)
        .ok_or_else(|| format!("{key} must be [x, y, z]"))
        .map(|v| [v[0], v[1], v[2]])
}

fn opt_vec3(value: &Value, key: &str) -> Result<Option<[f32; 3]>, String> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(found) => as_vec(found, 3)
            .map(|v| Some([v[0], v[1], v[2]]))
            .ok_or_else(|| format!("{key} must be [x, y, z]")),
    }
}

fn opt_vec2(value: &Value, key: &str) -> Result<Option<[f32; 2]>, String> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(found) => as_vec(found, 2)
            .map(|v| Some([v[0], v[1]]))
            .ok_or_else(|| format!("{key} must be [x, y]")),
    }
}

fn opt_vec4(value: &Value, key: &str) -> Result<Option<[f32; 4]>, String> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(found) => as_vec(found, 4)
            .map(|v| Some([v[0], v[1], v[2], v[3]]))
            .ok_or_else(|| format!("{key} must be [x, y, z, w]")),
    }
}

fn as_vec(value: &Value, len: usize) -> Option<Vec<f32>> {
    let array = value.as_array()?;
    if array.len() != len {
        return None;
    }
    array
        .iter()
        .map(|item| {
            let number = item.as_f64()?;
            let number = number as f32;
            number.is_finite().then_some(number)
        })
        .collect()
}

pub fn opt_str(value: &Value, key: &str) -> Result<Option<String>, String> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("{key} must be a string")),
    }
}

pub fn req_i32(value: &Value, key: &str) -> Result<i32, String> {
    let found = value
        .get(key)
        .ok_or_else(|| format!("missing integer {key}"))?;
    as_i32(found).ok_or_else(|| format!("{key} must be an integer"))
}

fn as_i32(value: &Value) -> Option<i32> {
    let number = value.as_i64().or_else(|| {
        let f = value.as_f64()?;
        (f.fract() == 0.0).then_some(f as i64)
    })?;
    i32::try_from(number).ok()
}

/// Crop `pixels` (row-major RGBA, `width` wide) to an inclusive-exclusive
/// pixel rectangle and encode a PNG. `None` keeps the whole image.
pub fn png_region(
    pixels: &[[u8; 4]],
    width: usize,
    height: usize,
    region: Option<(i32, i32, i32, i32)>,
) -> Result<(Vec<u8>, u32, u32), String> {
    if pixels.len() != width.saturating_mul(height) || width == 0 || height == 0 {
        return Err("screenshot is empty".into());
    }
    let (x, y, w, h) = region.unwrap_or((0, 0, width as i32, height as i32));
    if w <= 0 || h <= 0 {
        return Err("screenshot region is empty".into());
    }
    if x < 0 || y < 0 || x as usize + w as usize > width || y as usize + h as usize > height {
        return Err(format!(
            "region {x},{y} {w}x{h} is outside the {width}x{height} window"
        ));
    }
    let mut rgba = Vec::with_capacity((w as usize) * (h as usize) * 4);
    for row in y..y + h {
        let start = (row as usize) * width + x as usize;
        for pixel in &pixels[start..start + w as usize] {
            rgba.extend_from_slice(pixel);
        }
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w as u32, h as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| format!("png: {e}"))?;
    writer
        .write_image_data(&rgba)
        .map_err(|e| format!("png: {e}"))?;
    drop(writer);
    Ok((out, w as u32, h as u32))
}

pub fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    let mut i = 0;
    while i + 3 <= bytes.len() {
        let n =
            (u32::from(bytes[i]) << 16) | (u32::from(bytes[i + 1]) << 8) | u32::from(bytes[i + 2]);
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
        out.push(TABLE[(n & 63) as usize] as char);
        i += 3;
    }
    if i < bytes.len() {
        let left = bytes.len() - i;
        let b0 = u32::from(bytes[i]);
        let b1 = if left == 2 {
            u32::from(bytes[i + 1])
        } else {
            0
        };
        let n = (b0 << 16) | (b1 << 8);
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if left == 2 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
            out.push('=');
        } else {
            out.push('=');
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
#[path = "../tests/remote.rs"]
mod tests;
