//! Editor session.
//!
//! Geometry, palette, and panel values live here. Brush strokes edit this
//! in-memory volume.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use glam::Vec3;

use crate::rig::{Clip, Skeleton};

pub type Cell = (i32, i32, i32);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Brush,
    Line,
    Circle,
    Square,
    Box,
    Face,
    Generator,
    Tube,
    Sculpt,
    Mutator,
    Marquee,
    BoxSelect,
    FloodSelect,
    Strand,
}

impl Tool {
    /// Every tool, in tool strip order.
    pub const ALL: [Tool; 14] = [
        Tool::Brush,
        Tool::Line,
        Tool::Circle,
        Tool::Square,
        Tool::Box,
        Tool::Face,
        Tool::Generator,
        Tool::Tube,
        Tool::Strand,
        Tool::Sculpt,
        Tool::Mutator,
        Tool::Marquee,
        Tool::BoxSelect,
        Tool::FloodSelect,
    ];

    /// The key that selects the tool (without Cmd or Ctrl).
    pub fn key(self) -> egui::Key {
        use egui::Key;
        match self {
            Tool::Brush => Key::V,
            Tool::Line => Key::L,
            Tool::Circle => Key::C,
            Tool::Square => Key::Q,
            Tool::Box => Key::B,
            Tool::Face => Key::F,
            Tool::Generator => Key::N,
            Tool::Tube => Key::P,
            Tool::Strand => Key::H,
            Tool::Sculpt => Key::S,
            Tool::Mutator => Key::U,
            Tool::Marquee => Key::M,
            Tool::BoxSelect => Key::K,
            Tool::FloodSelect => Key::W,
        }
    }

    /// The MCP `set_tool` `tool` of this tool.
    pub fn id(self) -> &'static str {
        match self {
            Tool::Brush => "brush",
            Tool::Line => "line",
            Tool::Circle => "circle",
            Tool::Square => "square",
            Tool::Box => "box",
            Tool::Face => "face",
            Tool::Generator => "generator",
            Tool::Tube => "tube",
            Tool::Strand => "strand",
            Tool::Sculpt => "sculpt",
            Tool::Mutator => "mutator",
            Tool::Marquee => "marquee",
            Tool::BoxSelect => "box_select",
            Tool::FloodSelect => "flood_select",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Tool::Brush => tr_mark!("Brush"),
            Tool::Line => tr_mark!("Line"),
            Tool::Circle => tr_mark!("Circle"),
            Tool::Square => tr_mark!("Square"),
            Tool::Box => tr_mark!("Box"),
            Tool::Face => tr_mark!("Face"),
            Tool::Generator => tr_mark!("Generator"),
            Tool::Tube => tr_mark!("Tube"),
            Tool::Strand => tr_mark!("Strand"),
            Tool::Sculpt => tr_mark!("Sculpt"),
            Tool::Mutator => tr_mark!("Mutator"),
            Tool::Marquee => tr_mark!("Marquee"),
            Tool::BoxSelect => tr_mark!("Box Select"),
            Tool::FloodSelect => tr_mark!("Flood Select"),
        }
    }
}

/// The Break panel: the fields of MCP `break_end`.
#[derive(Clone, PartialEq)]
pub struct BreakPanel {
    pub point: [f32; 3],
    pub normal: [f32; 3],
    pub depth: f32,
    pub splinters: i32,
    pub length: [f32; 2],
    pub thickness: f32,
    pub taper: f32,
    pub rim_bias: f32,
    /// 0 keeps the cells' colour.
    pub bark: i32,
    /// Palette indices separated by commas or spaces; empty keeps colours.
    pub sapwood: String,
    /// 0 uses the sapwood.
    pub tips: i32,
    pub seed: i32,
}

impl Default for BreakPanel {
    fn default() -> Self {
        Self {
            point: [0.0; 3],
            normal: [1.0, 0.0, 0.0],
            depth: 3.0,
            splinters: 24,
            length: [4.0, 12.0],
            thickness: 1.0,
            taper: 1.0,
            rim_bias: 0.5,
            bark: 0,
            sapwood: String::new(),
            tips: 0,
            seed: 0,
        }
    }
}

/// The Scatter panel: the fields of MCP `scatter`.
#[derive(Clone, PartialEq)]
pub struct ScatterPanel {
    pub count: i32,
    /// Shard, chip, pebble, chunk, in [`crate::tools::PieceKind::ALL`] order.
    pub kinds: [bool; 4],
    pub size: [i32; 2],
    /// Palette indices separated by commas or spaces; empty is the active slot.
    pub palettes: String,
    pub seed: i32,
    pub clump: f32,
}

impl Default for ScatterPanel {
    fn default() -> Self {
        Self {
            count: 30,
            kinds: [true; 4],
            size: [1, 3],
            palettes: String::new(),
            seed: 0,
            clump: 0.5,
        }
    }
}

/// Palette indices in `text`, separated by commas or spaces.
pub fn parse_slots(text: &str) -> Result<Vec<u8>, String> {
    text.split(|c: char| c == ',' || c.is_whitespace())
        .filter(|part| !part.is_empty())
        .map(|part| {
            part.parse::<u8>()
                .ok()
                .filter(|slot| *slot > 0)
                .ok_or_else(|| tr_fmt!("`{0}` is not a palette index 1..255", part))
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToolMode {
    Add,
    Remove,
    Paint,
}

impl ToolMode {
    /// Every mode, in the order the tool strips show them.
    pub const ALL: [ToolMode; 3] = [ToolMode::Add, ToolMode::Remove, ToolMode::Paint];

    pub fn name(self) -> &'static str {
        match self {
            ToolMode::Add => tr_mark!("Add"),
            ToolMode::Remove => tr_mark!("Remove"),
            ToolMode::Paint => tr_mark!("Paint"),
        }
    }

    /// The key that selects the mode, in Model mode.
    pub fn key(self) -> egui::Key {
        match self {
            ToolMode::Add => egui::Key::T,
            ToolMode::Remove => egui::Key::R,
            ToolMode::Paint => egui::Key::G,
        }
    }

    /// The id of its button: `mode.add` on the desktop strip.
    pub fn id(self) -> &'static str {
        match self {
            ToolMode::Add => "add",
            ToolMode::Remove => "remove",
            ToolMode::Paint => "paint",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BrushShape {
    Square,
    Circle,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LineMode {
    Straight,
    Project,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    Z,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FaceExtrude {
    Color,
    Geometry,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FaceWith {
    Geometry,
    Palette,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GeneratorKind {
    Ellipsoid,
    RoundedBox,
    Cylinder,
    Cone,
    Pyramid,
    Wedge,
    Prism,
    Torus,
    Perlin,
    Tree,
    Helix,
    Conifer,
}

impl GeneratorKind {
    /// Every generator, in the panel's order.
    pub const ALL: [GeneratorKind; 12] = [
        GeneratorKind::Ellipsoid,
        GeneratorKind::RoundedBox,
        GeneratorKind::Cylinder,
        GeneratorKind::Cone,
        GeneratorKind::Pyramid,
        GeneratorKind::Wedge,
        GeneratorKind::Prism,
        GeneratorKind::Torus,
        GeneratorKind::Perlin,
        GeneratorKind::Tree,
        GeneratorKind::Helix,
        GeneratorKind::Conifer,
    ];

    /// The MCP `generate` `kind` of this generator.
    pub fn key(self) -> &'static str {
        match self {
            GeneratorKind::Ellipsoid => "ellipsoid",
            GeneratorKind::RoundedBox => "rounded_box",
            GeneratorKind::Cylinder => "cylinder",
            GeneratorKind::Cone => "cone",
            GeneratorKind::Pyramid => "pyramid",
            GeneratorKind::Wedge => "wedge",
            GeneratorKind::Prism => "prism",
            GeneratorKind::Torus => "torus",
            GeneratorKind::Perlin => "perlin",
            GeneratorKind::Tree => "tree",
            GeneratorKind::Helix => "helix",
            GeneratorKind::Conifer => "conifer",
        }
    }

    /// The generator of an MCP `kind`.
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.key() == key)
    }

    /// A closed solid, which `wall` can hollow into a shell.
    pub fn is_closed(self) -> bool {
        !matches!(
            self,
            GeneratorKind::Perlin
                | GeneratorKind::Tree
                | GeneratorKind::Helix
                | GeneratorKind::Conifer
        )
    }

    pub fn name(self) -> &'static str {
        match self {
            GeneratorKind::Ellipsoid => tr_mark!("Ellipsoid"),
            GeneratorKind::RoundedBox => tr_mark!("Rounded box"),
            GeneratorKind::Cylinder => tr_mark!("Cylinder"),
            GeneratorKind::Cone => tr_mark!("Cone"),
            GeneratorKind::Pyramid => tr_mark!("Pyramid"),
            GeneratorKind::Wedge => tr_mark!("Wedge"),
            GeneratorKind::Prism => tr_mark!("Prism"),
            GeneratorKind::Torus => tr_mark!("Torus"),
            GeneratorKind::Perlin => tr_mark!("Perlin"),
            GeneratorKind::Tree => tr_mark!("Tree"),
            GeneratorKind::Helix => tr_mark!("Helix"),
            GeneratorKind::Conifer => tr_mark!("Conifer"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EditorMode {
    Model,
    Object,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RenderMode {
    Edit,
    Render,
}

impl EditorMode {
    /// Both modes, in the order their switch shows them.
    pub const ALL: [EditorMode; 2] = [EditorMode::Model, EditorMode::Object];

    pub fn name(self) -> &'static str {
        match self {
            EditorMode::Model => tr_mark!("Model"),
            EditorMode::Object => tr_mark!("Object"),
        }
    }

    /// The id of its switch: `editor.model`.
    pub fn id(self) -> &'static str {
        match self {
            EditorMode::Model => "model",
            EditorMode::Object => "object",
        }
    }
}

impl RenderMode {
    /// Both modes, in the order their switch shows them.
    pub const ALL: [RenderMode; 2] = [RenderMode::Edit, RenderMode::Render];

    pub fn name(self) -> &'static str {
        match self {
            RenderMode::Edit => tr_mark!("Edit"),
            RenderMode::Render => tr_mark!("Render"),
        }
    }

    /// The id of its switch: `render.edit`.
    pub fn id(self) -> &'static str {
        match self {
            RenderMode::Edit => "edit",
            RenderMode::Render => "render",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GlassMode {
    Probabilistic,
    Absorption,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterialType {
    Diffuse,
    Metal,
    Emissive,
    Glass,
}

impl MaterialType {
    /// The MCP `set_palette` `material` of this type.
    pub fn key(self) -> &'static str {
        match self {
            MaterialType::Diffuse => "diffuse",
            MaterialType::Metal => "metal",
            MaterialType::Emissive => "emissive",
            MaterialType::Glass => "glass",
        }
    }

    /// The type of an MCP `material`.
    pub fn from_key(key: &str) -> Option<Self> {
        [
            MaterialType::Diffuse,
            MaterialType::Metal,
            MaterialType::Emissive,
            MaterialType::Glass,
        ]
        .into_iter()
        .find(|ty| ty.key() == key)
    }

    pub fn name(self) -> &'static str {
        match self {
            MaterialType::Diffuse => tr!("Diffuse"),
            MaterialType::Metal => tr!("Metal"),
            MaterialType::Emissive => tr!("Emissive"),
            MaterialType::Glass => tr!("Glass"),
        }
    }
}

/// How a game shader may move vertices of this palette slot.
/// `None` is still. The amount is unused while the kind is `None`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Motion {
    #[default]
    None,
    Sway,
    Bob,
}

impl Motion {
    pub fn label(self) -> &'static str {
        match self {
            Motion::None => tr!("None"),
            Motion::Sway => tr!("Sway"),
            Motion::Bob => tr!("Bob"),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Motion::None => "none",
            Motion::Sway => "sway",
            Motion::Bob => "bob",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "none" => Some(Motion::None),
            "sway" => Some(Motion::Sway),
            "bob" => Some(Motion::Bob),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    pub ty: MaterialType,
    pub roughness: f32,
    pub metallic: f32,
    pub emission: f32,
    pub emission_power: i32,
    pub transparency: f32,
    pub ior: f32,
    pub motion: Motion,
    /// Strength of [`Motion`], from 0 to 4. Ignored when `motion` is `None`.
    pub motion_amount: f32,
}

/// One `set_palette` slot. Omitted motion fields leave the slot as it is.
#[derive(Clone, Copy)]
pub struct PaletteChange {
    pub index: u8,
    /// `None` keeps the slot's colour.
    pub rgba: Option<[u8; 4]>,
    pub motion: Option<Motion>,
    pub amount: Option<f32>,
    pub material: MaterialChange,
}

/// The material fields one `set_palette` slot sets; `None` keeps the slot's.
#[derive(Clone, Copy, Default)]
pub struct MaterialChange {
    pub ty: Option<MaterialType>,
    pub roughness: Option<f32>,
    pub metallic: Option<f32>,
    pub transparency: Option<f32>,
    pub ior: Option<f32>,
    pub emission: Option<f32>,
    pub power: Option<i32>,
}

impl MaterialChange {
    /// `material` with these fields set.
    pub fn apply(&self, mut material: Material) -> Material {
        if let Some(ty) = self.ty {
            material.set_type(ty);
        }
        material.roughness = self.roughness.unwrap_or(material.roughness);
        material.metallic = self.metallic.unwrap_or(material.metallic);
        material.transparency = self.transparency.unwrap_or(material.transparency);
        material.ior = self.ior.unwrap_or(material.ior);
        material.emission = self.emission.unwrap_or(material.emission);
        material.emission_power = self.power.unwrap_or(material.emission_power);
        material
    }
}

impl Material {
    /// Turn the slot into `ty`. A slot made glass with no transparency
    /// becomes clear (1): transparency is the share of light the glass lets
    /// through, and at 0 it would render as its diffuse surface.
    pub fn set_type(&mut self, ty: MaterialType) {
        if ty == MaterialType::Glass && self.ty != MaterialType::Glass && self.transparency <= 0.0 {
            self.transparency = 1.0;
        }
        self.ty = ty;
    }
}

impl Default for Material {
    fn default() -> Self {
        Self {
            ty: MaterialType::Diffuse,
            roughness: 1.0,
            metallic: 0.0,
            emission: 0.0,
            emission_power: 1,
            transparency: 0.0,
            ior: 1.5,
            motion: Motion::None,
            motion_amount: 1.0,
        }
    }
}

/// An object's cells, shared until written. Cloning one (an undo snapshot,
/// a transaction's backup, a stroke's base) costs a pointer; the first write
/// to a shared copy copies the map, so history only pays for the objects an
/// edit touched. It reads and writes as the `HashMap` it holds.
#[derive(Default)]
pub struct Cells(
    std::sync::Arc<HashMap<Cell, u8>>,
    Option<Box<history::Journal>>,
    history::Trace,
);

impl std::ops::Deref for Cells {
    type Target = HashMap<Cell, u8>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for Cells {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.settle();
        self.2.digest = None;
        self.2.reach.take();
        // Changes through the map itself are not logged.
        self.2.restart();
        std::sync::Arc::make_mut(&mut self.0)
    }
}

impl Cells {
    /// True when both share one storage: neither was edited since one was
    /// cloned from the other. Cheap, and false for equal copies.
    pub fn same(&self, other: &Cells) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }

    /// The change log: its id and the cells changed since it began. A
    /// reader that saw the same id earlier needs only the cells logged since
    /// then. Id 0 is a map that has not been changed since it was made or
    /// cloned: it is never changed in place without getting a new id.
    pub(crate) fn trace(&self) -> (u64, &[Cell]) {
        (self.2.id, &self.2.cells)
    }

    /// True when the change log began at `weak`'s storage while it was
    /// unchanged at id 0 ([`Self::trace`]): its cells are every change since.
    pub(crate) fn trace_began_at(&self, weak: &std::sync::Weak<HashMap<Cell, u8>>) -> bool {
        self.2
            .from
            .as_ref()
            .is_some_and(|from| std::sync::Weak::ptr_eq(from, weak))
    }

    /// A handle that tells whether a later `Cells` holds the same storage,
    /// without keeping the map alive or forcing a copy on its next write.
    pub(crate) fn storage(&self) -> std::sync::Weak<HashMap<Cell, u8>> {
        std::sync::Arc::downgrade(&self.0)
    }

    pub(crate) fn is_storage(&self, weak: &std::sync::Weak<HashMap<Cell, u8>>) -> bool {
        weak.upgrade()
            .is_some_and(|map| std::sync::Arc::ptr_eq(&map, &self.0))
    }
}

impl PartialEq for Cells {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
            || self
                .equals_base(other)
                .or_else(|| other.equals_base(self))
                .unwrap_or_else(|| self.0 == other.0)
    }
}

impl Eq for Cells {}

impl PartialEq<HashMap<Cell, u8>> for Cells {
    fn eq(&self, other: &HashMap<Cell, u8>) -> bool {
        *self.0 == *other
    }
}

impl From<HashMap<Cell, u8>> for Cells {
    fn from(cells: HashMap<Cell, u8>) -> Self {
        Self(std::sync::Arc::new(cells), None, Default::default())
    }
}

impl FromIterator<(Cell, u8)> for Cells {
    fn from_iter<I: IntoIterator<Item = (Cell, u8)>>(iter: I) -> Self {
        Self::from(iter.into_iter().collect::<HashMap<Cell, u8>>())
    }
}

impl<'a> IntoIterator for &'a Cells {
    type Item = (&'a Cell, &'a u8);
    type IntoIter = std::collections::hash_map::Iter<'a, Cell, u8>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl IntoIterator for Cells {
    type Item = (Cell, u8);
    type IntoIter = std::collections::hash_map::IntoIter<Cell, u8>;

    fn into_iter(self) -> Self::IntoIter {
        self.into_map().into_iter()
    }
}

impl PartialEq<Cells> for HashMap<Cell, u8> {
    fn eq(&self, other: &Cells) -> bool {
        *self == *other.0
    }
}

impl std::fmt::Debug for Cells {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl Cells {
    /// The map itself, copied only when another holder shares it.
    pub fn into_map(mut self) -> HashMap<Cell, u8> {
        self.settle();
        std::sync::Arc::unwrap_or_clone(std::mem::take(&mut self.0))
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Volume {
    pub name: String,
    pub cells: Cells,
    /// World offset of local cell (0, 0, 0). Copies are placed beside the
    /// source so they do not occupy the same voxels.
    pub translation: Cell,
    /// Minimum corner of the SIZE box, in local cells. `dims` of `(0, 0, 0)`
    /// means the box is just the occupied span.
    pub box_min: Cell,
    pub dims: (i32, i32, i32),
    /// Orientation from the file, kept so a save can write `_r` again.
    /// Identity means the cells already are the model that gets saved.
    pub rot: [[i32; 3]; 3],
    /// World position of the model center. Moves with the object's translation.
    pub pivot: Cell,
    /// File SIZE that `rot` was applied to. `(0, 0, 0)` saves an identity `_r`.
    pub model_dims: (i32, i32, i32),
    /// Any `_hidden` on the node or an ancestor. Hidden objects stay in the
    /// file and the outliner, and are left out of the mesh and the tracer.
    pub hidden: bool,
    /// Leaf transform this object was loaded from. `None` for objects the
    /// editor created. Save uses it to write the original graph back.
    pub file: Option<FileLink>,
    /// Bone this object is rigidly bound to. `None` follows the skeleton
    /// root when the document has bones, and means no skin otherwise.
    pub bone: Option<String>,
    /// Procedural generator. Empty source means this object has no script.
    /// Opening a file does not run it.
    pub script: crate::script::ObjectScript,
    /// Chains of turned cubes along curves (`tools/strand.rs`), in local
    /// cell coordinates. Drawn, traced, and exported as boxes, never as cells.
    pub strands: Vec<crate::tools::Strand>,
    /// Irregular bricks over the surface (`tools/skin.rs`), derived from the
    /// cells; drawn, traced, and exported with the strand boxes.
    pub skin: Option<crate::tools::Skin>,
    /// Non-destructive modifiers (`modifiers.rs`): while there is a stack,
    /// `cells` is its result, evaluated from the stack's own source.
    pub modifiers: Option<modifiers::Stack>,
    /// Linked instance (`links.rs`): the shared template, this object's
    /// pose and recolor. `cells` holds the template drawn in that pose.
    pub link: Option<links::Link>,
    /// The parent object's name (`hierarchy.rs`). Positions stay world
    /// cells; moving, turning, or snapping a parent takes its descendants.
    pub parent: Option<String>,
}

impl Volume {
    /// Equal in everything but the cells.
    pub(super) fn same_but_cells(&self, other: &Self) -> bool {
        let Volume {
            name,
            cells: _,
            translation,
            box_min,
            dims,
            rot,
            pivot,
            model_dims,
            hidden,
            file,
            bone,
            script,
            strands,
            skin,
            modifiers,
            link,
            parent,
        } = self;
        *name == other.name
            && *translation == other.translation
            && *box_min == other.box_min
            && *dims == other.dims
            && *rot == other.rot
            && *pivot == other.pivot
            && *model_dims == other.model_dims
            && *hidden == other.hidden
            && *file == other.file
            && *bone == other.bone
            && *script == other.script
            && *strands == other.strands
            && *skin == other.skin
            && *modifiers == other.modifiers
            && *link == other.link
            && *parent == other.parent
    }
}

/// Where a loaded object sits in the `.vox` graph.
#[derive(Clone, PartialEq, Eq)]
pub struct FileLink {
    pub trn: i32,
    pub model: i32,
    pub parent_rot: [[i32; 3]; 3],
    pub parent_t: [i32; 3],
    /// Name stored on the node when the file was opened, after the editor's
    /// fallback. Save writes `_name` only when the object name changes.
    pub name: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Grab {
    None,
    Orbit,
    Pan,
    Paint,
    Select,
    Move,
    Object,
    ObjectMarquee,
    /// A Strand tool drag: a point or a whole strand.
    Strand,
    /// An object brush stroke (`scatter.rs`).
    ObjectBrush,
}

enum ObjectPress {
    Drag,
    Marquee,
    Idle,
}

#[derive(Clone, Copy)]
pub struct Hit {
    pub cell: Cell,
    pub normal: Cell,
}

pub struct ToolDrag {
    pub rays: Vec<(Vec3, Vec3)>,
    pub face_steps: i32,
    /// Occupied cells inside a marquee, computed on release. `None` when
    /// the gesture is not a marquee.
    pub marquee: Option<Vec<Cell>>,
    pub shift: bool,
    /// Objects whose screen box meets the rubber band. `None` outside an
    /// Object-mode drag. `click` is a press that never grew past 2px.
    pub object_band: Option<ObjectBand>,
}

pub struct ObjectBand {
    pub click: bool,
    pub hits: Vec<usize>,
}

struct Stroke {
    anchor: Hit,
    base: Cells,
    seeds: Vec<Cell>,
    axis: i32,
    sign: i32,
    id: u32,
    key: Option<(Cell, i32, u64)>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum UiAction {
    None,
    /// Activate a desktop navigation widget.
    Navigation,
    Tool(Tool),
    Mode(ToolMode),
    Editor(EditorMode),
    Render(RenderMode),
    NewObject,
    Duplicate,
    DeleteObject,
    /// Show or hide one object.
    ObjectHidden(usize),
    /// Mirror the active object across x, y, or z (0, 1, 2).
    Mirror(usize),
    MirrorBones,
    ClearPose,
    AddClip,
    KeyPose,
    RemoveClip,
    ShowBones,
    Export(ExportFlag),
    /// The viewport's Bevel box.
    BevelPreview,
    Viewport,
    Palette(u8),
    Slider(SliderSpec),
    /// A toggle over a tool argument in `Session::op_args` (`panels/props.rs`
    /// `op_toggle`): flips it between its `on` item and left out.
    OpToggle(&'static str, &'static str),
    /// A choice button over a tool argument (`op_choice`): sets it to the
    /// item, or leaves it out for `None`.
    OpChoice(&'static str, &'static str, Option<&'static str>),
}

/// A checkbox in the Export panel.
#[derive(Clone, Copy, PartialEq)]
pub enum ExportFlag {
    Merge,
    VertexColors,
    Hidden,
    Split,
    Pivots,
    Atlas,
    Bake,
}

/// A slider `ui_click` can set. `min` and `max` match the widget range.
#[derive(Clone, Copy, PartialEq)]
pub struct SliderSpec {
    pub target: SliderTarget,
    pub min: f32,
    pub max: f32,
}

#[derive(Clone, Copy, PartialEq)]
pub enum SliderTarget {
    BrushSize,
    StrandWidth,
    StrandThickness,
    StrandStep,
    StrandPeriod,
    FoliageSeed,
    FoliageDensity,
    TorusTube,
    RoundRadius,
    NoiseScale,
    NoiseThreshold,
    NoiseOctaves,
    NoiseSeed,
    PerlinLo,
    PerlinHi,
    TreeDepth,
    TreeWildness,
    TreeTrunk,
    TreeLeaf,
    TreeSeed,
    HelixTurns,
    HelixRadius,
    HelixTube,
    ConiferTiers,
    ConiferRagged,
    ConiferClump,
    ConiferTrunk,
    ConiferCrown,
    ConiferNeedle,
    ConiferSeed,
    PrismSides,
    GenWall,
    MaxSamples,
    AdaptiveThreshold,
    AdaptiveMinSamples,
    Aperture,
    FocusDistance,
    MaterialRoughness,
    MaterialMetallic,
    MaterialTransparency,
    MaterialIor,
    MaterialEmission,
    MaterialPower,
    MotionAmount,
    MaxBounces,
    NeeRis,
    DirectClamp,
    IndirectClamp,
    BloomThreshold,
    BloomIntensity,
    BloomRadius,
    EmaFloor,
    SkyIntensity,
    HorizonSoftness,
    SunElevation,
    SunAzimuth,
    SunDisc,
    SunIntensity,
    TubeStart,
    TubeEnd,
    TubeSecond,
    TubePeriod,
    TubeSectors,
    TubeAspect,
    TubeRoll,
    SmoothIterations,
    SmoothFillAt,
    SmoothRemoveAt,
    ExportAo,
    ExportBevel,
    ExportAoRadius,
    BakeOcclusion,
    BakeDistance,
    BakeRays,
    BakeSunEnergy,
    BakeAmbientEnergy,
    BakeSunSoftness,
}

impl SliderTarget {
    pub(crate) fn id(self) -> &'static str {
        match self {
            SliderTarget::BrushSize => "slider.brush-size",
            SliderTarget::FoliageSeed => "slider.foliage-seed",
            SliderTarget::FoliageDensity => "slider.foliage-density",
            SliderTarget::TorusTube => "slider.torus-tube",
            SliderTarget::RoundRadius => "slider.round-radius",
            SliderTarget::NoiseScale => "slider.noise-scale",
            SliderTarget::NoiseThreshold => "slider.noise-threshold",
            SliderTarget::NoiseOctaves => "slider.noise-octaves",
            SliderTarget::NoiseSeed => "slider.noise-seed",
            SliderTarget::PerlinLo => "slider.perlin-lo",
            SliderTarget::PerlinHi => "slider.perlin-hi",
            SliderTarget::TreeDepth => "slider.tree-depth",
            SliderTarget::TreeWildness => "slider.tree-wildness",
            SliderTarget::TreeTrunk => "slider.tree-trunk",
            SliderTarget::TreeLeaf => "slider.tree-leaf",
            SliderTarget::TreeSeed => "slider.tree-seed",
            SliderTarget::HelixTurns => "slider.helix-turns",
            SliderTarget::HelixRadius => "slider.helix-radius",
            SliderTarget::HelixTube => "slider.helix-tube",
            SliderTarget::ConiferTiers => "slider.conifer-tiers",
            SliderTarget::ConiferRagged => "slider.conifer-ragged",
            SliderTarget::ConiferClump => "slider.conifer-clump",
            SliderTarget::ConiferTrunk => "slider.conifer-trunk",
            SliderTarget::ConiferCrown => "slider.conifer-crown",
            SliderTarget::ConiferNeedle => "slider.conifer-needle",
            SliderTarget::ConiferSeed => "slider.conifer-seed",
            SliderTarget::PrismSides => "slider.prism-sides",
            SliderTarget::GenWall => "slider.generator-wall",
            SliderTarget::MaxSamples => "slider.samples",
            SliderTarget::AdaptiveThreshold => "slider.noise-threshold-render",
            SliderTarget::AdaptiveMinSamples => "slider.min-samples",
            SliderTarget::Aperture => "slider.aperture",
            SliderTarget::FocusDistance => "slider.focus",
            SliderTarget::MaterialRoughness => "slider.roughness",
            SliderTarget::MaterialMetallic => "slider.metallic",
            SliderTarget::MaterialTransparency => "slider.transparency",
            SliderTarget::MaterialIor => "slider.ior",
            SliderTarget::MaterialEmission => "slider.emission",
            SliderTarget::MaterialPower => "slider.power",
            SliderTarget::MotionAmount => "slider.motion-amount",
            SliderTarget::MaxBounces => "slider.bounces",
            SliderTarget::NeeRis => "slider.ris",
            SliderTarget::DirectClamp => "slider.direct-clamp",
            SliderTarget::IndirectClamp => "slider.indirect-clamp",
            SliderTarget::BloomThreshold => "slider.bloom-threshold",
            SliderTarget::BloomIntensity => "slider.bloom-intensity",
            SliderTarget::BloomRadius => "slider.bloom-radius",
            SliderTarget::EmaFloor => "slider.temporal-smooth",
            SliderTarget::SkyIntensity => "slider.sky-intensity",
            SliderTarget::HorizonSoftness => "slider.horizon",
            SliderTarget::SunElevation => "slider.sun-elevation",
            SliderTarget::SunAzimuth => "slider.sun-azimuth",
            SliderTarget::SunDisc => "slider.sun-disc",
            SliderTarget::SunIntensity => "slider.sun-intensity",
            SliderTarget::TubeStart => "slider.tube-start",
            SliderTarget::TubeEnd => "slider.tube-end",
            SliderTarget::TubeSecond => "slider.tube-second",
            SliderTarget::TubePeriod => "slider.tube-period",
            SliderTarget::TubeSectors => "slider.tube-sectors",
            SliderTarget::TubeAspect => "slider.tube-aspect",
            SliderTarget::StrandWidth => "slider.strand-width",
            SliderTarget::StrandThickness => "slider.strand-thickness",
            SliderTarget::StrandStep => "slider.strand-step",
            SliderTarget::StrandPeriod => "slider.strand-period",
            SliderTarget::TubeRoll => "slider.tube-roll",
            SliderTarget::SmoothIterations => "slider.smooth-iterations",
            SliderTarget::SmoothFillAt => "slider.smooth-fill-at",
            SliderTarget::SmoothRemoveAt => "slider.smooth-remove-at",
            SliderTarget::ExportAo => "slider.export-ao",
            SliderTarget::ExportBevel => "slider.export-bevel",
            SliderTarget::ExportAoRadius => "slider.export-ao-radius",
            SliderTarget::BakeOcclusion => "slider.bake-occlusion",
            SliderTarget::BakeDistance => "slider.bake-distance",
            SliderTarget::BakeRays => "slider.bake-rays",
            SliderTarget::BakeSunEnergy => "slider.bake-sun-energy",
            SliderTarget::BakeAmbientEnergy => "slider.bake-ambient-energy",
            SliderTarget::BakeSunSoftness => "slider.bake-sun-softness",
        }
    }

    fn is_material(self) -> bool {
        matches!(
            self,
            SliderTarget::MaterialRoughness
                | SliderTarget::MaterialMetallic
                | SliderTarget::MaterialTransparency
                | SliderTarget::MaterialIor
                | SliderTarget::MaterialEmission
                | SliderTarget::MaterialPower
                | SliderTarget::MotionAmount
        )
    }
}

#[derive(Clone)]
pub struct UiRegion {
    pub id: String,
    pub label: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub action: UiAction,
    /// Drawn in a popup (an open drop-down's items), above every panel and
    /// the viewport, so a click there reaches it first.
    pub popup: bool,
}

impl UiRegion {
    fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}
pub(crate) mod check;
pub(crate) mod dialog;
mod document;
pub use document::DEFAULT_SUN;
mod drag;
pub(crate) mod edit;
mod export_profile;
mod project_view;
pub use project_view::ProjectView;
mod files;
mod foliage;
mod framing;
mod geom;
pub(crate) mod hierarchy;
mod history;
pub(crate) mod ik;
mod import;
mod joints;
pub(crate) mod library;
pub(crate) mod links;
mod markers;
pub(crate) mod modifiers;
mod objects;
mod op_args;
mod organic;
mod pick;
mod pointer;
pub(crate) mod recovery;
pub(crate) mod retarget;
pub(crate) mod scatter;

/// Button transitions, motion and picking ray from one viewport update.
pub(crate) struct PointerInput {
    pub inside: bool,
    pub primary_down: bool,
    pub primary_pressed: bool,
    pub primary_released: bool,
    pub secondary_down: bool,
    pub secondary_pressed: bool,
    pub middle_down: bool,
    pub middle_pressed: bool,
    pub space: bool,
    pub delta: glam::Vec2,
    pub scroll: f32,
    pub ray: Option<(Vec3, Vec3)>,
}
mod selection;
mod silhouette;
mod stone;
pub(crate) mod storage;
mod strand_tool;
mod strands;
#[cfg(any(test, feature = "tabletop"))]
pub(crate) mod tabletop;
pub(crate) mod timeline;
mod ui;
mod vox;
pub(crate) mod walk;
pub use strands::WorldBox;

use vox::VoxGraph;

#[derive(Clone, PartialEq)]
pub(super) struct Snapshot {
    objects: Vec<Volume>,
    palette: [[u8; 4]; 256],
    materials: [Material; 256],
    graph: Option<VoxGraph>,
    skeleton: Skeleton,
    pose: crate::rig::Pose,
    clips: Vec<Clip>,
    markers: Vec<Marker>,
    face_uv: Option<crate::export::face_uv::FaceUv>,
}

#[derive(Clone)]
pub(super) struct VoxelClipboard {
    origin: Cell,
    cells: Vec<(Cell, u8)>,
}

pub(super) struct MoveDrag {
    axis: i32,
    plane: f32,
    anchor: Vec3,
    base_cells: Cells,
    base_picked: Vec<Cell>,
    applied: Cell,
}

#[derive(Clone)]
pub(super) struct ObjectDrag {
    index: usize,
    locked: Option<i32>,
    plane_axis: i32,
    plane: f32,
    anchor: Vec3,
    normal: Vec3,
    base: Cell,
    bases: Vec<(usize, Cell, Cell)>,
    changed: bool,
}

pub struct Session {
    pub tool: Tool,
    pub tool_mode: ToolMode,
    pub brush_size: i32,
    pub brush_shape: BrushShape,
    pub brush_3d: bool,
    pub line_mode: LineMode,
    pub circle_fill: bool,
    pub circle_even: bool,
    pub square_fill: bool,
    pub square_even: bool,
    pub box_fill: bool,
    pub face_extrude: FaceExtrude,
    pub face_with: FaceWith,
    pub face_eight: bool,
    pub foliage_seed: i32,
    pub foliage_density: f32,
    /// Tube tool: the radius at the start and at the end of a drag.
    pub tube_start: f32,
    pub tube_end: f32,
    /// Tube tool: each drag adds a point to one tube until Finish.
    pub tube_chain: bool,
    /// The Strand tool's points being placed and its selection.
    pub strand_tool: strand_tool::StrandTool,
    /// Each skinned object's bricks, kept until its cells, translation, or
    /// skin change (`Session::skin_boxes`).
    pub skin_cache: strands::SkinCache,
    /// Tube tool: the second slot of a `pattern`, with the active slot.
    pub tube_second: i32,
    /// The chain so far, the cells before it, and the cells after its last
    /// drag. A stroke continues the chain only when it starts from those
    /// cells, so an undo or any other edit starts a new tube.
    pub(crate) tube_points: Vec<crate::tools::TubePoint>,
    pub(crate) tube_base: Option<Cells>,
    pub(crate) tube_after: Option<Cells>,
    pub(crate) tube_preview: Option<(Vec<crate::tools::TubePoint>, Cells)>,
    /// The options a tool's panel edits, as that tool's MCP arguments, keyed
    /// by tool (`fill_tube` for the Tube tool): Blender's operator
    /// properties. A left-out key takes its schema default, and a drag runs
    /// them through the same argument check and parser as MCP
    /// (`docs/op-properties.md`).
    pub op_args: std::collections::BTreeMap<&'static str, op_args::OpArgs>,
    pub break_panel: BreakPanel,
    pub scatter_panel: ScatterPanel,
    /// The Terrain section's roads: one road per line, `x y` pairs.
    pub terrain_roads: String,
    /// The Inspector's Scatter copies section (`scatter.rs`).
    pub instance_scatter: scatter::ScatterPanel,
    /// The contact sheet's reference PNG, the first tile when set.
    pub sheet_reference: Option<PathBuf>,
    /// Draw the markers over Save preview and the contact sheets.
    pub preview_overlay: bool,
    /// Save preview and the contact sheets write the preview and export
    /// triangle counts in the corner (MCP preview countsLabel).
    pub preview_counts_label: bool,
    /// The lighting preset of Save preview and the contact sheets (MCP
    /// preview lighting); `viewport` is the editor's light.
    pub preview_lighting: String,
    /// A project's lighting presets file (MCP preview lightingPresets).
    pub preview_lighting_file: Option<PathBuf>,
    /// A project's camera presets file (MCP preview, compare_silhouette, and
    /// set_view presets): Game view and Compare's Game camera use it.
    pub camera_presets_file: Option<PathBuf>,
    /// Degrees: the asset's turn about up where it is placed in a level
    /// (MCP placementYaw), for Game view and Compare's Game camera.
    pub placement_yaw: f32,
    /// Export variants… writes a fresh manifest instead of merging into the
    /// one on disk (MCP `export_variants` `replace`).
    pub variants_replace: bool,
    /// The panels of the stone tools.
    pub stone: StonePanels,
    /// The Deform and Loft panels.
    pub organic: OrganicPanels,
    /// The Sculpt tool's brush (MCP `brush`) and the drag in progress.
    pub sculpt: SculptBrush,
    pub(crate) sculpt_stroke: Option<organic::SculptStroke>,
    /// Carve from views and Compare silhouette, and the overlay.
    pub silhouette: SilhouettePanels,
    pub edit: EditPanels,
    /// The Import mesh panel.
    pub import: ImportPanel,
    /// Smooth: passes and the neighbour thresholds of MCP `smooth`.
    pub smooth_iterations: i32,
    pub smooth_fill_at: i32,
    pub smooth_remove_at: i32,

    pub palette: [[u8; 4]; 256],
    pub materials: [Material; 256],
    pub active_slot: u8,
    /// The next press on a voxel copies its palette index into `active_slot`
    /// and does not edit. The phone arms this from a long-press on the color
    /// swatch. A desktop Alt-click samples without arming it.
    pub sample_armed: bool,

    pub objects: Vec<Volume>,
    /// Primary object. Tools and the gizmo use this one.
    pub selected: usize,
    /// Object-mode selection, including `selected`. A rubber band fills it.
    pub object_selection: Vec<usize>,
    pub next_object: u32,
    pub path: Option<PathBuf>,
    /// The title while `path` is empty, such as a bundled example that saves
    /// to a new file. Save As offers it as the file name.
    pub name_hint: Option<String>,
    /// Scene graph from the last opened `.vox`. Save writes it back, including
    /// groups, layers, hidden flags, and animation frames past the first.
    graph: Option<VoxGraph>,
    pub skeleton: Skeleton,
    /// Local rotations and scales on top of the bind pose. Empty leaves the
    /// bind pose. Undo restores this preview; it does not write `Bone.rotation`.
    pub pose: crate::rig::Pose,
    /// Named clips. Saved in the `MVAN` chunk and exported as glTF animations.
    pub clips: Vec<Clip>,
    /// Named points, collision boxes, and connectors for a game. Saved in the
    /// `MVMK` chunk and exported as glTF nodes.
    pub markers: Vec<Marker>,
    /// Face UVs: a `TEXCOORD_0` step on every exposed face of a
    /// vertex-colour export (MCP `set_face_uv`, the `MVFU` chunk).
    pub face_uv: Option<crate::export::face_uv::FaceUv>,
    /// Bone highlighted in the viewport. Not part of undo.
    pub selected_bone: Option<usize>,
    /// Parallel rays. A still sets it for one frame; MCP `set_view` sets it
    /// for the edit viewport and Render mode.
    pub orthographic: bool,
    /// Draw joints on a still PNG and on Save render.
    pub show_bones: bool,
    /// Draw joints in the viewport when a skeleton exists. MCP `set_view`
    /// clears it for a clean screenshot.
    pub view_bones: bool,
    /// Clip highlighted in the Clips panel. Not part of undo.
    pub selected_clip: Option<usize>,
    /// Name typed for the next clip.
    pub clip_draft: String,
    /// Time in seconds that Key pose writes.
    pub clip_time: f32,
    /// The timeline's Play and Loop (`state/timeline.rs`). Not part of undo.
    pub playback: timeline::Playback,
    /// The key time picked on the timeline. Not part of undo.
    pub selected_key: Option<f32>,
    /// Onion skinning of the selected clip. Not part of undo.
    pub onion: timeline::Onion,
    /// The Pose section's Reach (inverse kinematics). Not part of undo.
    pub reach: ik::ReachPanel,
    /// The Clips section's Walk cycle. Not part of undo.
    pub walk: walk::WalkPanel,
    /// Mirror copies the bound bone subtree too.
    pub mirror_bones: bool,
    /// Options for File > Export Mesh.
    pub export: crate::export::MeshExport,

    pub editor_mode: EditorMode,
    pub render_mode: RenderMode,
    pub stochastic_gi: bool,
    pub glass_mode: GlassMode,
    pub max_samples: i32,
    /// Adaptive sampling: a pixel stops tracing once its noise estimate is
    /// under `noise_threshold`, after at least `adaptive_min_samples`
    /// (`trace::Adaptive`). `max_samples` is then the most a pixel takes.
    pub adaptive_sampling: bool,
    pub noise_threshold: f32,
    pub adaptive_min_samples: i32,
    /// Render mode traces one frame and does not start over on every step of
    /// an orbit or edit: a changed view shows the edit view until it holds
    /// still, then a new frame starts (or at once on Render frame). Off is
    /// the live render.
    pub render_one_frame: bool,
    /// Trace a fresh frame at the next viewport paint (One frame on).
    pub(crate) render_requested: bool,
    /// The view the one frame was started from, from [`crate::trace::frame_key`].
    pub(crate) render_frame_key: u64,
    /// The changed view waiting to settle, and when it last changed.
    pub(crate) render_settle_key: u64,
    pub(crate) render_settle_since: f64,
    pub aces: bool,
    pub denoise: bool,
    /// Which denoiser `denoise` runs; Auto is Open Image Denoise when it loads.
    pub denoiser: crate::denoise::Denoiser,
    /// Open Image Denoise's quality: High, Balanced, or Fast.
    pub denoise_quality: crate::denoise::Quality,
    /// Viewport-only sway and bob. Off leaves the mesh still. Not saved.
    pub motion_preview: bool,
    /// The viewport draws the Export section's bevel.
    pub bevel_preview: bool,
    /// The Export section's bevel mode, kept while its Bevel is 0.
    pub bevel_mode: crate::bevel::BevelMode,
    /// The Export section's level of detail (MCP `export_mesh` `lod`): 1,
    /// 2, 4, or 8 times coarser.
    pub export_lod: u32,
    /// The export profile last applied in the Export section, by name.
    pub export_profile: Option<String>,
    /// Limits the window's exports are checked against.
    pub export_budget: Option<crate::export::profile::Budget>,
    /// The Export section's tileset origin, an `export_tileset` `origin`.
    pub tileset_origin: &'static str,
    /// The Export section's tileset collision boxes on or off.
    pub tileset_collision: bool,
    /// The project open in the Project section.
    pub project: Option<ProjectView>,
    /// The share of a block's cells that fills a coarse cell (`lodFill`).
    pub export_lod_fill: f64,
    /// Last script error for the panel. Not part of undo.
    pub script_error: String,
    /// `(object index, time)` when an auto-regenerate should run.
    pub script_due: Option<(usize, f64)>,
    /// The script running on a worker thread, collected by `poll_script`.
    pub script_job: Option<crate::script::ScriptJob>,
    /// The model check in flight and its last findings.
    pub model_check: check::ModelCheck,
    pub aperture: f32,
    pub focus_distance: f32,
    pub max_bounces: i32,
    pub power_weighted_nee: bool,
    pub nee_ris: i32,
    /// Firefly clamp of the light a camera ray's own hit adds (luminance
    /// per sample, 0 off): Cycles' Clamping > Direct Light.
    pub direct_clamp: f32,
    /// Firefly clamp of the light every later bounce adds: Cycles'
    /// Clamping > Indirect Light.
    pub indirect_clamp: f32,
    /// Bloom on the finished frame (`trace::bloom`): the glow of light
    /// above `bloom_threshold`, spread by `bloom_radius` (a share of the
    /// frame's height) times `bloom_intensity`.
    pub bloom: bool,
    pub bloom_threshold: f32,
    pub bloom_intensity: f32,
    pub bloom_radius: f32,
    pub ema_floor: f32,
    /// The window's Render mode sampling seed (the Render panel's Seed).
    pub render_seed: u32,
    pub atmospheric_sky: bool,
    pub sky_intensity: f32,
    pub horizon_softness: f32,
    pub sun_elevation: f32,
    pub sun_azimuth: f32,
    pub sun_disc: f32,
    pub sun_intensity: f32,
    pub sun_color: [f32; 3],
    /// What a camera ray that hits no cell shows instead of the sky: a
    /// flat colour or a vertical gradient, written as given. `None` shows
    /// the sky. Lighting always uses the sky. Not saved.
    pub render_background: Option<crate::trace::Background>,
    /// The Render panel's background colours, kept while it is off.
    pub render_background_pick: crate::trace::Background,
    /// Latest CPU frame. Once the GPU has a frame this is empty, and Save
    /// Render reads the texture.
    pub(crate) render_preview: Option<crate::trace::Image>,
    pub(crate) render_key: u64,
    /// Set while the viewport is showing the compute shader, or the CPU's
    /// frame until that is ready, so Save Render reads that texture instead of
    /// the CPU frame.
    pub(crate) trace_on_gpu: bool,
    pub(crate) render_save_path: Option<PathBuf>,
    /// Sample count of the frame when the pending save last looked at it.
    pub(crate) render_save_seen: Option<u32>,

    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: Vec3,

    pub mesh_epoch: u64,
    pub status: String,
    pub library_open: bool,
    /// The Sprite Studio replaces the editor while true.
    pub sprites_open: bool,
    pub hover: Option<Hit>,
    /// Occupied cells of the active object chosen by Marquee, Box Select,
    /// or Flood Select. Rotate, flip, and delete act on this set when it
    /// is not empty.
    pub picked: HashSet<Cell>,
    pub selection_epoch: u64,
    select_anchor: Option<Cell>,
    clipboard: Option<VoxelClipboard>,
    move_drag: Option<MoveDrag>,
    object_drag: Option<ObjectDrag>,
    /// Axis under the cursor in Object mode. The viewport sets this before
    /// the pointer handler, so a press on an arrow locks that axis.
    pub hover_gizmo: Option<i32>,
    stroke: Option<Stroke>,
    stroke_serial: u32,
    pub(crate) grab: Grab,
    /// Slots highlighted in the palette. The active slot is always one of them.
    pub palette_slots: HashSet<u8>,
    color_clipboard: Option<[u8; 4]>,
    palette_press: Option<(i32, i32)>,
    palette_current: Option<(i32, i32)>,
    palette_shift: bool,
    pub palette_anchor: u8,
    pending: Option<Snapshot>,
    /// The pending checkpoint's large objects, held as stand-ins
    /// (`history::Deferred`).
    pending_deferred: Vec<history::Deferred>,
    /// Document as last opened, saved, or created. Compared only when the
    /// window asks to close, so edits are not hashed every frame.
    clean: Option<Box<history::Clean>>,
    /// The browser has refused the file of the last save: it is only in this
    /// page, so the document counts as unsaved.
    pub(crate) unstored: bool,
    saved_epoch: u64,
    /// Saves of the document since this session began, for the bridge's
    /// `status`: a client refreshes when the count changes.
    pub(crate) saves: u64,
    /// A panel drag in progress: edits gather into one undo step until it ends.
    gesture: bool,
    /// A stack change the window is evaluating on a worker thread.
    pub(crate) modifier_job: Option<modifiers::ModifierJob>,
    undo: Vec<history::Step>,
    /// Undo steps ever pushed, so a caller can tell how many one call added
    /// even when the history is at its cap.
    undo_pushed: u64,
    /// What the last opened file left out, such as a chunk from a newer
    /// Froxel. MCP `open` replies with it as `warnings`.
    pub(crate) load_warnings: Vec<String>,
    redo: Vec<history::Step>,
    /// Controls drawn last frame, in paint order. A click hits the last match.
    pub ui_regions: Vec<UiRegion>,
    /// [`Session::take_tab`] took a press for the next `take_keys`.
    tab_pressed: bool,
    recent: Vec<PathBuf>,
    /// The window asks about unsaved changes and a new file's name itself
    /// (`mobile/files.rs`): a browser has no dialogs for it.
    pub(crate) asks_in_window: bool,
    /// What it is to ask in the next frame.
    pub(crate) file_request: Option<FileRequest>,
}

const IDLE_DESKTOP: &str = tr_mark!(
    "Right-drag orbits, scroll zooms, left-drag edits with the active tool. Render mode path-traces the scene."
);
const IDLE_TOUCH: &str =
    tr_mark!("One finger edits with the active tool, two orbit and pinch to zoom, three pan.");

/// The status line's hint when nothing is going on, for the mouse or for
/// touch.
pub(super) fn idle() -> &'static str {
    if crate::mobile::touch_only() {
        IDLE_TOUCH
    } else {
        IDLE_DESKTOP
    }
}

pub use edit::{EditPanels, MirrorField, SplitInto, SplitSpec, INTERSECT_SHAPES};
pub(crate) use files::{FileRequest, NextDocument};
pub use foliage::{FoliagePanel, FOLIAGE_SOURCES};
pub use geom::camera_up;
pub use geom::palette_slot_at;
#[allow(unused_imports)] // keeps `crate::state::raycast` after the move into geom
pub use geom::raycast;
pub(crate) use geom::{occupied_bounds, resolved_box};
pub use import::ImportPanel;
pub use joints::{JointOptions, JointSnap};
pub(crate) use markers::append_gltf_markers;
pub(crate) use markers::replace_collision_markers;
pub use markers::{
    cell_box, check_direction, check_marker_name, check_point, Marker, MarkerKind, MAX_MARKERS,
};
pub use organic::{OrganicPanels, SculptBrush, DEFORM_OPS, POLYGON_PLANES, SCULPT_OPS};
pub use silhouette::{BackgroundField, SilhouettePanels, CAMERAS, SIDES};
pub use stone::{
    Plant, StonePanels, BARK_ALONG, DIRECTIONS, FACINGS, RADIAL_AXES, RADIAL_ENDS, RADIAL_KINDS,
    RADIAL_PROFILES, RELIEF_FACINGS,
};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use vox::rotation_codec_errors;

/// Create the folder a file is about to be written into, with every missing
/// parent, so a tool that writes a file never fails on a fresh folder.
pub fn create_parent(path: &std::path::Path) -> Result<(), String> {
    match path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        Some(parent) => crate::fs::create_dir_all(parent).map_err(|err| {
            tr_fmt!(
                "Could not create {0}: {1}",
                crate::paths::shown(parent),
                err
            )
        }),
        None => Ok(()),
    }
}

#[cfg(test)]
#[path = "../../tests/state.rs"]
mod tests;

#[cfg(test)]
#[path = "../../tests/scene_benchmark.rs"]
pub(crate) mod scene_benchmark;

#[cfg(test)]
#[path = "../../tests/stateful.rs"]
mod stateful;
