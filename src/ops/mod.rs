//! The operation registry: every MCP tool, the `remote::apply` method it
//! runs, its annotation hints, and what it takes. MCP `tools/list`, the
//! tool-to-method map, the batch, `space`, and `mirror` lists, the
//! `control.methods` help, and the argument check every frontend goes
//! through (MCP, the control port, the CLI, Rhai, the panels) all read this
//! one table, so they cannot drift apart. The argument schemas are in
//! [`schema`].

pub(crate) mod bounds;
mod panel;
mod ranges;
pub(crate) mod schema;

use serde_json::{json, Value};

/// What a tool does to the session, for the MCP annotation hints.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Access {
    /// Reads only: read-only, idempotent.
    Read,
    /// Moves the selection or the camera: not destructive, idempotent.
    Settle,
    /// Adds something new each call: not destructive, not idempotent.
    Add,
    /// May replace or remove, and a repeat does more: destructive.
    Replace,
    /// Writes cells, settings, or a file; a repeat changes nothing more.
    Write,
}

impl Access {
    /// `readOnlyHint`, `destructiveHint`, and `idempotentHint`.
    pub(crate) fn hints(self) -> [bool; 3] {
        match self {
            Access::Read => [true, false, true],
            Access::Settle => [false, false, true],
            Access::Add => [false, false, false],
            Access::Replace => [false, true, false],
            Access::Write => [false, true, true],
        }
    }
}

/// The tool may be an item of MCP `batch`.
pub(crate) const BATCH: u8 = 1;
/// The tool takes `space` (`local` or `world`).
pub(crate) const SPACE: u8 = 2;
/// The tool takes `mirror`.
pub(crate) const MIRROR: u8 = 4;

/// One operation.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Op {
    /// The MCP tool name.
    pub tool: &'static str,
    /// The `remote::apply` method it runs.
    pub method: &'static str,
    pub access: Access,
    flags: u8,
}

impl Op {
    pub(crate) fn batch(&self) -> bool {
        self.flags & BATCH != 0
    }

    pub(crate) fn space(&self) -> bool {
        self.flags & SPACE != 0
    }

    pub(crate) fn mirror(&self) -> bool {
        self.flags & MIRROR != 0
    }
}

const fn op(tool: &'static str, method: &'static str, access: Access, flags: u8) -> Op {
    Op {
        tool,
        method,
        access,
        flags,
    }
}

use Access::*;

/// Every MCP tool, in `tools/list` order.
pub(crate) const OPS: &[Op] = &[
    op("batch", "voxel.batch", Replace, 0),
    op("new_document", "document.new", Write, 0),
    op("open_file", "document.open", Write, 0),
    op("save_file", "document.save", Write, 0),
    op("inspect_document", "document.inspect", Read, 0),
    op("get_voxel", "voxel.get", Read, SPACE),
    op("set_voxel", "voxel.set", Write, BATCH | SPACE),
    op(
        "set_voxels",
        "voxel.set_many",
        Write,
        BATCH | SPACE | MIRROR,
    ),
    op("fill_box", "voxel.fill", Write, BATCH | SPACE | MIRROR),
    op("get_voxels", "voxel.get_box", Read, SPACE),
    op("set_palette", "palette.set", Write, BATCH),
    op("set_face_uv", "face_uv.set", Write, BATCH),
    op("set_active_object", "object.set_active", Settle, 0),
    op("add_object", "object.add", Add, 0),
    op("set_object", "object.set", Write, 0),
    op("remove_object", "object.remove", Replace, 0),
    op(
        "fill_ellipsoid",
        "voxel.ellipsoid",
        Write,
        BATCH | SPACE | MIRROR,
    ),
    op(
        "fill_rounded_box",
        "voxel.rounded",
        Write,
        BATCH | SPACE | MIRROR,
    ),
    op("fill_tube", "voxel.tube", Write, BATCH | SPACE | MIRROR),
    op("generate", "voxel.generate", Write, BATCH | SPACE | MIRROR),
    op(
        "fill_polygon",
        "voxel.polygon",
        Write,
        BATCH | SPACE | MIRROR,
    ),
    op("recolor", "voxel.recolor", Write, BATCH | SPACE | MIRROR),
    op("deterrace", "voxel.deterrace", Write, BATCH),
    op("split_parts", "object.split_parts", Replace, 0),
    op("reduce_palette", "voxel.reduce_palette", Write, BATCH),
    op("components", "voxel.components", Write, BATCH),
    op("check_model", "model.check", Read, 0),
    op("repair_model", "model.repair", Write, 0),
    op("list_library", "library.list", Read, 0),
    op("insert_library", "library.insert", Write, 0),
    op(
        "surface_stroke",
        "voxel.surface_stroke",
        Write,
        BATCH | SPACE | MIRROR,
    ),
    op("carve", "voxel.carve", Write, BATCH | SPACE),
    op("smooth", "voxel.smooth", Write, BATCH | SPACE),
    op("break_end", "voxel.break", Write, BATCH),
    op("scatter", "voxel.scatter", Write, BATCH),
    op("terrain", "voxel.terrain", Write, BATCH),
    op("joints", "voxel.joints", Write, BATCH),
    op("column_relief", "voxel.column_relief", Write, BATCH),
    op("weather", "voxel.weather", Write, BATCH),
    op("moss", "voxel.moss", Write, BATCH),
    op("algae", "voxel.algae", Write, BATCH),
    op("vines", "voxel.vines", Write, BATCH),
    op("bark", "voxel.bark", Write, BATCH),
    op("planks", "voxel.planks", Write, BATCH),
    op("cavity_tint", "voxel.cavity_tint", Write, BATCH),
    op("radial_relief", "voxel.radial_relief", Write, BATCH | SPACE),
    op("foliage", "voxel.foliage", Write, BATCH),
    op("sweep", "voxel.sweep", Write, BATCH),
    op("trim_outline", "voxel.trim_outline", Write, BATCH),
    op("deform", "voxel.deform", Write, BATCH),
    op(
        "blend_shapes",
        "voxel.blend_shapes",
        Write,
        BATCH | SPACE | MIRROR,
    ),
    op("loft", "voxel.loft", Write, BATCH | SPACE),
    op("brush", "voxel.brush", Write, BATCH | SPACE),
    op("carve_from_views", "voxel.carve_from_views", Write, SPACE),
    op(
        "project_paint",
        "voxel.project_paint",
        Write,
        SPACE | MIRROR,
    ),
    op("paint_from_views", "voxel.paint_from_views", Write, SPACE),
    op("shell_plates", "voxel.shell_plates", Write, BATCH | SPACE),
    op("decal", "voxel.decal", Write, SPACE | MIRROR),
    op("orient_to_views", "voxel.orient_to_views", Write, 0),
    op("fit_to_views", "voxel.fit_to_views", Write, 0),
    op("optimize_to_views", "voxel.optimize_to_views", Write, 0),
    op("pixelate_views", "image.pixelate_views", Write, 0),
    op("measure_sheet", "image.measure_sheet", Read, 0),
    op("compare_silhouette", "render.compare_silhouette", Write, 0),
    op("set_marker", "marker.set", Write, 0),
    op("remove_marker", "marker.remove", Write, 0),
    op("collision_from_voxels", "marker.collision", Write, 0),
    op("list_markers", "marker.list", Read, 0),
    op("import_mesh", "mesh.import", Replace, 0),
    op("mirror_object", "object.mirror", Add, 0),
    op("clear_object", "object.clear", Write, BATCH),
    op("add_strand", "strand.add", Add, BATCH),
    op("edit_strand", "strand.edit", Write, BATCH),
    op("remove_strand", "strand.remove", Replace, BATCH),
    op("list_strands", "strand.list", Read, 0),
    op("bake_strands", "strand.bake", Replace, BATCH),
    op("skin", "skin.set", Write, BATCH),
    op("set_modifiers", "modifiers.set", Write, BATCH),
    op("clear_modifiers", "modifiers.clear", Replace, BATCH),
    op("get_modifiers", "modifiers.get", Read, 0),
    op("instance_object", "object.instance", Add, 0),
    op("scatter_instances", "object.scatter", Add, 0),
    op("set_instance", "object.set_instance", Write, 0),
    op("make_independent", "object.make_independent", Write, 0),
    op("list_templates", "object.templates", Read, 0),
    op("set_parent", "object.set_parent", Write, 0),
    op("group_objects", "object.group", Add, 0),
    op("ungroup", "object.ungroup", Replace, 0),
    op("snap_object", "object.snap", Write, 0),
    op("split_object", "object.split", Replace, SPACE),
    op("add_bone", "rig.add", Add, 0),
    op("set_bone", "rig.set", Write, 0),
    op("place_joints", "rig.joints", Write, 0),
    op("remove_bone", "rig.remove", Write, 0),
    op("bind_object", "rig.bind", Write, 0),
    op("list_bones", "rig.list", Read, 0),
    op("set_pose", "pose.set", Write, 0),
    op("clear_pose", "pose.clear", Write, 0),
    op("pose_at_clip", "pose.clip", Write, 0),
    op("solve_ik", "pose.ik", Write, 0),
    op("add_clip", "clip.add", Add, 0),
    op("set_clip_keys", "clip.keys", Write, 0),
    op("list_clips", "clip.list", Read, 0),
    op("move_clip_key", "clip.move_key", Write, 0),
    op("remove_clip_key", "clip.remove_key", Write, 0),
    op("set_clip_interpolation", "clip.interpolation", Write, 0),
    op("walk_cycle", "clip.walk", Write, 0),
    op("retarget_clip", "clip.retarget", Add, 0),
    op("remove_clip", "clip.remove", Write, 0),
    op("undo", "edit.undo", Replace, 0),
    op("redo", "edit.redo", Replace, 0),
    op("render", "render", Write, 0),
    op("model_view", "render.flat", Write, 0),
    op("preview", "render.preview", Write, 0),
    op("reload", "server.reload", Add, 0),
    op("set_view", "view.set", Settle, 0),
    op("set_tool", "view.tool", Settle, 0),
    op("screenshot", "ui.screenshot", Write, 0),
    op("ui_inspect", "ui.inspect", Read, 0),
    op("ui_click", "ui.click", Replace, 0),
    op("set_script", "script.set", Write, 0),
    op("get_script", "script.get", Read, 0),
    op("set_params", "script.params", Write, 0),
    op("list_params", "script.params.list", Read, 0),
    op("regenerate", "script.regenerate", Replace, 0),
    op("export_mesh", "mesh.export", Write, 0),
    op("export_sprites", "sprites.export", Write, 0),
    op("export_sprite_animation", "sprites.animate", Write, 0),
    op("export_variants", "mesh.export_variants", Write, 0),
    op("export_models", "mesh.export_batch", Write, 0),
    op("export_tileset", "mesh.export_tileset", Write, 0),
    op("project_status", "project.status", Read, 0),
    op("build_project", "project.build", Write, 0),
    op("bake_scene", "mesh.bake_scene", Write, 0),
];

/// The operation of an MCP tool.
pub(crate) fn by_tool(tool: &str) -> Option<&'static Op> {
    OPS.iter().find(|op| op.tool == tool)
}

/// Every operation that runs `method`: one, or several for the screenshot
/// tools, which share `ui.screenshot`.
pub(crate) fn by_method(method: &str) -> impl Iterator<Item = &'static Op> + '_ {
    OPS.iter().filter(move |op| op.method == method)
}

/// Whether `method` takes `space`.
pub(crate) fn takes_space(method: &str) -> bool {
    by_method(method).any(|op| op.space())
}

/// The tools MCP `batch` can run.
pub(crate) fn batch_tools() -> impl Iterator<Item = &'static Op> {
    OPS.iter().filter(|op| op.batch())
}

/// Refuse an argument that no tool running `method` lists, so a misspelt
/// or unsupported option is an error from every frontend rather than
/// silently ignored. A method no tool runs (`ping`) and the window's `ui.*`
/// helpers, which MCP checks and fills before they reach the window, are
/// not checked here.
pub(crate) fn check_arguments(method: &str, args: &Value) -> Result<(), String> {
    let Some(args) = args.as_object() else {
        return Ok(());
    };
    if method.starts_with("ui.") {
        return Ok(());
    }
    let mut ops = by_method(method).peekable();
    let Some(first) = ops.peek().copied() else {
        return Ok(());
    };
    let mut known: Vec<&str> = Vec::new();
    for op in ops {
        if let Some(properties) = schema::properties(op.tool) {
            known.extend(properties.keys().map(String::as_str));
        }
    }
    let unknown: Vec<&str> = args
        .keys()
        .map(String::as_str)
        .filter(|key| !known.contains(key))
        .collect();
    if unknown.is_empty() {
        return check_ranges(method, args);
    }
    known.sort_unstable();
    known.dedup();
    Err(format!(
        "{} has no argument {}; it takes {}",
        first.tool,
        unknown
            .iter()
            .map(|key| format!("`{key}`"))
            .collect::<Vec<_>>()
            .join(", "),
        if known.is_empty() {
            "none".to_string()
        } else {
            known.join(", ")
        }
    ))
}

/// An item of a list argument (a `set_palette` entry, an `export_models`
/// model, a strand point) whose keys are not all in `allowed` is refused,
/// naming the keys and the item, as [`check_arguments`] refuses a call's.
pub(crate) fn check_item_keys(
    what: &str,
    item: &serde_json::Map<String, Value>,
    allowed: &[&str],
) -> Result<(), String> {
    let unknown: Vec<String> = item
        .keys()
        .filter(|key| !allowed.contains(&key.as_str()))
        .map(|key| format!("`{key}`"))
        .collect();
    if unknown.is_empty() {
        return Ok(());
    }
    let mut allowed = allowed.to_vec();
    allowed.sort_unstable();
    Err(format!(
        "{what} has no field {}; it takes {}",
        unknown.join(", "),
        allowed.join(", ")
    ))
}

/// The argument names of `tool` but `except`, for [`check_item_keys`].
pub(crate) fn tool_keys(tool: &str, except: &[&str]) -> Vec<&'static str> {
    schema::properties(tool)
        .map(|properties| {
            properties
                .keys()
                .map(String::as_str)
                .filter(|key| !except.contains(key))
                .collect()
        })
        .unwrap_or_default()
}

/// A number argument outside its schema `minimum` and `maximum` (the
/// `hard` range, Blender's `min` and `max`) is refused, naming the argument.
fn check_ranges(method: &str, args: &serde_json::Map<String, Value>) -> Result<(), String> {
    ranges_of(args, |key| {
        by_method(method)
            .filter_map(|op| schema::properties(op.tool)?.get(key))
            .next()
    })
}

/// No model reaches this far. The volume of a box between two such corners
/// still fits an `i64`.
const FAR: f64 = 1_000_000.0;

/// Refuse a cell or a size beyond [`FAR`], anywhere in the arguments. The
/// arithmetic on one would wrap, slip past a tool's own limits, and fill
/// the memory. A seed may be any number.
pub(crate) fn check_far(method: &str, args: &serde_json::Map<String, Value>) -> Result<(), String> {
    fn walk(key: &str, value: &Value) -> Result<(), String> {
        match value {
            Value::Number(n) if n.as_f64().is_none_or(|n| n.abs() > FAR) => Err(format!(
                "{key} has {n}, but every number there must be within -{FAR}..={FAR}"
            )),
            Value::Array(items) => items.iter().try_for_each(|item| walk(key, item)),
            Value::Object(map) => walk_map(map),
            _ => Ok(()),
        }
    }
    fn walk_map(map: &serde_json::Map<String, Value>) -> Result<(), String> {
        map.iter()
            .filter(|(key, value)| !(value.is_number() && key.to_lowercase().ends_with("seed")))
            .try_for_each(|(key, value)| walk(key, value))
    }
    let cells = [
        "voxel.",
        "marker.",
        "modifiers.",
        "object.",
        "strand.",
        "rig.",
        "image.",
    ];
    let here = cells.iter().any(|group| method.starts_with(group))
        || matches!(method, "mesh.import" | "render.compare_silhouette");
    // The calls of a batch are checked one by one.
    if !here || method == "voxel.batch" {
        return Ok(());
    }
    walk_map(args)
}

/// [`check_ranges`] and [`check_far`] for the arguments of `tool` (a Rhai
/// call's).
pub(crate) fn check_tool_ranges(
    tool: &str,
    args: &serde_json::Map<String, Value>,
) -> Result<(), String> {
    if let Some(op) = by_tool(tool) {
        check_far(op.method, args)?;
    }
    ranges_of(args, |key| schema::properties(tool)?.get(key))
}

fn ranges_of(
    args: &serde_json::Map<String, Value>,
    property: impl Fn(&str) -> Option<&'static Value>,
) -> Result<(), String> {
    for (key, value) in args {
        let (Some(number), Some(property)) = (value.as_f64(), property(key)) else {
            continue;
        };
        let min = property["minimum"].as_f64();
        let max = property["maximum"].as_f64();
        if min.is_some_and(|min| number < min) || max.is_some_and(|max| number > max) {
            let show = |bound: Option<f64>| bound.map_or(String::new(), |bound| bound.to_string());
            return Err(format!(
                "{key} must be {}..={}, not {value}",
                show(min),
                show(max)
            ));
        }
    }
    Ok(())
}

/// The schema `default` of a tool's argument: the value it takes when the
/// argument is left out, and the value its panel starts from.
pub(crate) fn default(tool: &str, key: &str) -> &'static Value {
    schema::properties(tool)
        .and_then(|properties| properties.get(key))
        .and_then(|property| property.get("default"))
        .unwrap_or_else(|| panic!("`{tool}` argument `{key}` has no default in ops::schema"))
}

/// [`default`] as a number.
pub(crate) fn default_f32(tool: &str, key: &str) -> f32 {
    default(tool, key).as_f64().expect("a number default") as f32
}

/// [`default`] as a whole number.
pub(crate) fn default_i32(tool: &str, key: &str) -> i32 {
    default(tool, key).as_i64().expect("a whole default") as i32
}

/// [`default`] as a boolean.
pub(crate) fn default_bool(tool: &str, key: &str) -> bool {
    default(tool, key).as_bool().expect("a boolean default")
}

/// How a panel shows one tool argument, read from its schema property (the
/// way Blender's `layout.prop` reads an RNA property): see
/// `docs/op-properties.md`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PropUi {
    pub tool: &'static str,
    pub key: &'static str,
    /// The panel label, the property's `title`.
    pub label: &'static str,
    /// The tooltip and short help.
    pub hint: &'static str,
    /// The slider range (`x-ui.soft`), for a number.
    pub soft: Option<(f64, f64)>,
    /// Digits a slider shows; 0 for an integer.
    pub digits: usize,
    /// Decimals a slider or drag shows when the schema sets them.
    pub decimals: Option<usize>,
    /// Drag speed per point, when the schema sets it.
    pub speed: Option<f64>,
    /// An enum option drawn as a toggle: the item it means when on.
    pub on: Option<&'static str>,
    /// The JSON Schema type is `integer`.
    pub integer: bool,
    /// The `enum` items, for a string option.
    pub items: Vec<&'static str>,
}

impl PropUi {
    /// The label in the interface language.
    pub(crate) fn shown_label(&self) -> &'static str {
        crate::i18n::tr(self.label)
    }

    /// The hint in the interface language.
    pub(crate) fn shown_hint(&self) -> &'static str {
        crate::i18n::tr(self.hint)
    }

    /// The tooltip: the hint in the interface language, then the MCP
    /// argument it sets.
    pub(crate) fn tooltip(&self) -> String {
        match self.on {
            Some(on) => format!(
                "{} (MCP {} {} {on})",
                self.shown_hint(),
                self.tool,
                self.key
            ),
            None => format!("{} (MCP {} {})", self.shown_hint(), self.tool, self.key),
        }
    }
}

/// The panel metadata of a tool's argument. Panics when the property has no
/// `title` and hint (`schema::ui`), as [`default`] does on a missing
/// default, so a panel cannot draw an option the schema does not describe.
pub(crate) fn prop_ui(tool: &str, key: &str) -> PropUi {
    let (tool, property) = by_tool(tool)
        .and_then(|op| {
            let (key, property) = schema::properties(op.tool)?.get_key_value(key)?;
            Some((op.tool, (key.as_str(), property)))
        })
        .unwrap_or_else(|| panic!("`{tool}` has no argument `{key}` in ops::schema"));
    let (key, property) = property;
    let meta = &property[schema::UI];
    let label = property["title"].as_str();
    let hint = meta["hint"].as_str();
    let (Some(label), Some(hint)) = (label, hint) else {
        panic!("`{tool}` argument `{key}` has no label and hint (schema::ui)");
    };
    let integer = property["type"] == "integer";
    PropUi {
        tool,
        key,
        label,
        hint,
        soft: meta["soft"]
            .as_array()
            .and_then(|range| Some((range.first()?.as_f64()?, range.get(1)?.as_f64()?))),
        digits: meta["digits"].as_u64().unwrap_or(0) as usize,
        decimals: meta["digits"].as_u64().map(|digits| digits as usize),
        speed: meta["speed"].as_f64(),
        on: meta["on"].as_str(),
        integer,
        items: property["enum"]
            .as_array()
            .map(|items| items.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default(),
    }
}

/// A field of an object argument as a panel shows it (`ops::panel::FIELDS`,
/// such as `export_mesh` `bake.occlusion`), in the shape [`prop_ui`]
/// returns. Panics on an unknown field.
pub(crate) fn field_ui(tool: &str, path: &str) -> PropUi {
    let field = panel::FIELDS
        .iter()
        .find(|field| field.tool == tool && field.path == path)
        .unwrap_or_else(|| panic!("ops::panel has no field `{path}` of `{tool}`"));
    PropUi {
        tool: field.tool,
        key: field.path,
        label: field.label,
        hint: field.hint,
        soft: field.soft,
        digits: field.digits.unwrap_or(0) as usize,
        decimals: field.digits.map(|digits| digits as usize),
        speed: None,
        on: None,
        integer: field.integer,
        items: Vec::new(),
    }
}

/// A panel's choice row of `tool` (`ops::panel::CHOICES`): its label and
/// tooltip in the interface language, the hint then the MCP arguments it sets. Panics on an unknown
/// row, as [`prop_ui`] does.
pub(crate) fn choice_ui(tool: &str, id: &str) -> (&'static str, String) {
    let choice = panel::CHOICES
        .iter()
        .find(|choice| choice.tools[0] == tool && choice.id == id)
        .unwrap_or_else(|| panic!("ops::panel has no choice `{id}` of `{tool}`"));
    let names = if choice.keys.is_empty() {
        choice.tools.join(", ")
    } else {
        format!("{} {}", choice.tools[0], choice.keys.join(", "))
    };
    (
        crate::i18n::tr(choice.label),
        format!("{} (MCP {names})", crate::i18n::tr(choice.hint)),
    )
}

/// Every label, hint, and enum item a panel shows from the registry: the
/// schema properties with a `title`, `ops::panel::CHOICES`, and
/// `ops::panel::FIELDS`. `tests/i18n.rs` asks each catalog for them.
#[cfg(test)]
pub(crate) fn panel_strings() -> Vec<String> {
    let mut found = Vec::new();
    for tool in schema::tools() {
        let Some(properties) = tool["inputSchema"]["properties"].as_object() else {
            continue;
        };
        for property in properties.values() {
            let Some(title) = property["title"].as_str() else {
                continue;
            };
            found.push(title.to_owned());
            if let Some(hint) = property[schema::UI]["hint"].as_str() {
                found.push(hint.to_owned());
            }
            for item in property["enum"].as_array().into_iter().flatten() {
                if let Some(item) = item.as_str() {
                    found.push(title_case(item));
                }
            }
        }
    }
    for choice in panel::CHOICES {
        found.push(choice.label.to_owned());
        found.push(choice.hint.to_owned());
    }
    for field in panel::FIELDS {
        found.push(field.label.to_owned());
        found.push(field.hint.to_owned());
    }
    found
}

/// `stripes` as a panel button shows an enum item: `Stripes`.
pub(crate) fn title_case(item: &str) -> String {
    let mut chars = item.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// The options map keys of a Rhai function that runs MCP `tool`: every
/// argument except the ones it takes positionally, so a new schema argument
/// is a new Rhai option with no edit in `src/script`.
pub(crate) fn rhai_options(tool: &str, positional: &[&str]) -> Vec<&'static str> {
    let properties =
        schema::properties(tool).unwrap_or_else(|| panic!("`{tool}` is not in ops::schema"));
    for key in positional {
        assert!(
            properties.contains_key(*key),
            "`{tool}` has no argument `{key}` to take positionally"
        );
    }
    properties
        .keys()
        .map(String::as_str)
        .filter(|key| !positional.contains(key))
        .collect()
}

/// Add every schema `default` the caller left out, for the tool `tool`.
pub(crate) fn fill_tool_defaults(tool: &str, args: &mut serde_json::Map<String, Value>) {
    let Some(properties) = schema::properties(tool) else {
        return;
    };
    for (key, property) in properties {
        if let Some(default) = property.get("default") {
            if !args.contains_key(key) {
                args.insert(key.clone(), default.clone());
            }
        }
    }
}

/// [`fill_tool_defaults`] for the tool that runs `method`, so the value a
/// left-out argument takes is the schema's for every caller.
pub(crate) fn fill_defaults(method: &str, args: &mut Value) {
    let (Some(op), Some(map)) = (by_method(method).next(), args.as_object_mut()) else {
        return;
    };
    fill_tool_defaults(op.tool, map);
}

/// `control.methods`: each method, its arguments (optional ones with `?`),
/// and what it does, from the tools that run it, then the control port's
/// own helpers.
pub(crate) fn methods_help() -> Value {
    let mut out = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for op in OPS {
        if seen.contains(&op.method) {
            continue;
        }
        seen.push(op.method);
        let tool = schema::tool(op.tool).expect("every op has a schema");
        let required: Vec<&str> = tool["inputSchema"]["required"]
            .as_array()
            .map(|list| list.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let params: Vec<String> = tool["inputSchema"]["properties"]
            .as_object()
            .map(|map| {
                map.keys()
                    .map(|key| {
                        if required.contains(&key.as_str()) {
                            key.clone()
                        } else {
                            format!("{key}?")
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.push(json!({
            "method": op.method,
            "tool": op.tool,
            "params": params.join(", "),
            "description": tool["description"],
        }));
    }
    for (method, description) in [
        ("ping", "Replies \"pong\""),
        (
            "server.version",
            "The Froxel version of the window, which froxel mcp --connect compares with its own",
        ),
        ("control.methods", "This list"),
        (
            "ui.inspect",
            "The window's widgets and their rectangles (MCP ui_inspect)",
        ),
        ("ui.click", "Click a point of the window (MCP ui_click)"),
    ] {
        if !seen.contains(&method) {
            out.push(json!({"method": method, "params": "", "description": description}));
        }
    }
    Value::Array(out)
}

#[cfg(test)]
#[path = "../../tests/ops.rs"]
mod tests;
