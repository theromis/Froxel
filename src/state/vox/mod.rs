//! MagicaVoxel `.vox` read and write, including the `MVRG` rig chunk
//! and the `MVAN` animation chunk.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::geom::*;
use super::*;

mod hierarchy;
mod links;
mod modifiers;
mod read;
mod skin;
mod strands;
mod write;

pub(crate) use read::*;
pub(crate) use write::*;

pub(super) struct LoadedObject {
    pub(super) name: String,
    pub(super) cells: HashMap<Cell, u8>,
    pub(super) translation: Cell,
    pub(super) box_min: Cell,
    pub(super) dims: (i32, i32, i32),
    pub(super) rot: [[i32; 3]; 3],
    pub(super) pivot: Cell,
    pub(super) model_dims: (i32, i32, i32),
    pub(super) hidden: bool,
    pub(super) file: Option<FileLink>,
    pub(super) bone: Option<String>,
    pub(super) script: crate::script::ObjectScript,
    pub(super) strands: Vec<crate::tools::Strand>,
    pub(super) skin: Option<crate::tools::Skin>,
    pub(super) modifiers: Option<crate::state::modifiers::StoredStack>,
    /// The linked-instance record (`MVLK`), checked against the voxels.
    pub(super) link: Option<crate::state::links::Link>,
    /// The parent object's name (`MVHR`).
    pub(super) parent: Option<String>,
}

/// Which loaded object a record of a Froxel chunk (`MVSC`, `MVST`, `MVSK`,
/// `MVMD`) belongs to.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Owner {
    At(usize),
    /// No object: a record of an object the file has no model for (only
    /// strands or a script) makes one.
    Missing,
    /// This many objects have the record's name, and the record does not
    /// say which: binding it to any could give one object another's data.
    Ambiguous(usize),
}

/// The owner of a record saved for transform node `trn` and object `name`.
/// A node id (`Some(id >= 0)`) names the object written as that node; `-1`
/// one written without a model, so only the objects made from records so
/// far are candidates; `None` (a version that kept names alone) any object.
/// Without a unique node match, the name must be unique among candidates.
pub(super) fn owner(objects: &[LoadedObject], trn: Option<i32>, name: &str) -> Owner {
    if let Some(id) = trn.filter(|id| *id >= 0) {
        let hits: Vec<usize> = (0..objects.len())
            .filter(|&i| objects[i].file.as_ref().is_some_and(|link| link.trn == id))
            .collect();
        if let [one] = hits[..] {
            return Owner::At(one);
        }
    }
    let modelless = trn == Some(-1);
    let hits: Vec<usize> = (0..objects.len())
        .filter(|&i| objects[i].name == name && (!modelless || objects[i].file.is_none()))
        .collect();
    match hits[..] {
        [one] => Owner::At(one),
        [] => Owner::Missing,
        _ => Owner::Ambiguous(hits.len()),
    }
}

/// The warning for a record [`owner`] could not place; `what` is a marked
/// word for it.
pub(super) fn ambiguous_warning(what: &str, name: &str, count: usize) -> String {
    tr_fmt!(
        "{0} objects are named `{1}`, and the file does not say which one owns its {2}; it was left out and the voxels kept. Rename one and set it again.",
        count,
        name,
        crate::i18n::Name(what)
    )
}

pub(super) struct Loaded {
    pub(super) objects: Vec<LoadedObject>,
    pub(super) palette: Option<[[u8; 4]; 256]>,
    pub(super) materials: [Material; 256],
    pub(super) graph: Option<VoxGraph>,
    pub(super) skeleton: Skeleton,
    pub(super) clips: Vec<crate::rig::Clip>,
    /// The `MVMK` body, placed once the objects are installed.
    pub(super) markers: Option<Vec<u8>>,
    /// The `MVFU` face UVs.
    pub(super) face_uv: Option<crate::export::face_uv::FaceUv>,
    /// What was left out of the file, in words, such as a newer chunk.
    pub(super) warnings: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum VoxKind {
    Transform,
    Group,
    Shape,
}

#[derive(Clone, PartialEq)]
pub(super) struct VoxGraph {
    pub(super) nodes: Vec<VoxNode>,
    pub(super) models: Vec<StoredModel>,
    pub(super) layers: Vec<VoxLayer>,
    /// Editor position minus file position. Foreign imports are recentred;
    /// Froxel saves persist this shift in MVOR and subtract it from nodes.
    pub(super) shift: [i32; 3],
}

#[derive(Clone, PartialEq)]
pub(super) struct StoredModel {
    pub(super) dims: [i32; 3],
    pub(super) voxels: Vec<(i32, i32, i32, u8)>,
}

#[derive(Clone, PartialEq)]
pub(super) struct VoxLayer {
    pub(super) id: i32,
    pub(super) attrs: Vec<(String, String)>,
}

#[derive(Clone, PartialEq)]
pub(super) struct VoxNode {
    pub(super) id: i32,
    pub(super) kind: VoxKind,
    pub(super) child: i32,
    pub(super) children: Vec<i32>,
    pub(super) model_id: i32,
    pub(super) models: Vec<(i32, Vec<(String, String)>)>,
    pub(super) t: [i32; 3],
    pub(super) rot: u8,
    pub(super) layer: i32,
    pub(super) name: String,
    pub(super) attrs: Vec<(String, String)>,
    pub(super) frames: Vec<Vec<(String, String)>>,
}

pub(super) const ROT_IDENTITY: [[i32; 3]; 3] = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];

pub(super) fn rot_from_byte(rot: u8) -> [[i32; 3]; 3] {
    let c0 = (rot & 3) as i32;
    let c1 = ((rot >> 2) & 3) as i32;
    let c2 = 3 - c0 - c1;
    if c0 == c1 || !(0..=2).contains(&c2) {
        return ROT_IDENTITY;
    }
    let sign = |bit: u8| if rot & (1 << bit) == 0 { 1 } else { -1 };
    let mut matrix = [[0; 3]; 3];
    matrix[0][c0 as usize] = sign(4);
    matrix[1][c1 as usize] = sign(5);
    matrix[2][c2 as usize] = sign(6);
    matrix
}

pub(super) fn rot_mul(a: [[i32; 3]; 3], b: [[i32; 3]; 3]) -> [[i32; 3]; 3] {
    let mut out = [[0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            out[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
        }
    }
    out
}

pub(super) fn rot_apply(matrix: [[i32; 3]; 3], v: [i32; 3]) -> [i32; 3] {
    [
        matrix[0][0] * v[0] + matrix[0][1] * v[1] + matrix[0][2] * v[2],
        matrix[1][0] * v[0] + matrix[1][1] * v[1] + matrix[1][2] * v[2],
        matrix[2][0] * v[0] + matrix[2][1] * v[1] + matrix[2][2] * v[2],
    ]
}

pub(super) fn rot_transpose(matrix: [[i32; 3]; 3]) -> [[i32; 3]; 3] {
    let mut out = [[0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            out[j][i] = matrix[i][j];
        }
    }
    out
}

pub(super) fn rot_is_identity(matrix: [[i32; 3]; 3]) -> bool {
    matrix == ROT_IDENTITY
}

pub(super) fn rot_to_byte(matrix: [[i32; 3]; 3]) -> u8 {
    let mut c0 = 0;
    let mut c1 = 1;
    let mut s0 = 1;
    let mut s1 = 1;
    let mut s2 = 1;
    for (column, &first) in matrix[0].iter().enumerate() {
        if first != 0 {
            c0 = column;
            s0 = first;
        }
        if matrix[1][column] != 0 {
            c1 = column;
            s1 = matrix[1][column];
        }
        if matrix[2][column] != 0 {
            s2 = matrix[2][column];
        }
    }
    let sign = |value: i32, bit: u8| if value < 0 { 1 << bit } else { 0 };
    (c0 as u8) | ((c1 as u8) << 2) | sign(s0, 4) | sign(s1, 5) | sign(s2, 6)
}

/// Every canonical `_r` byte whose decode is a signed permutation must encode back to itself.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn rotation_codec_errors() -> Vec<String> {
    let mut errors = Vec::new();
    let mut checked = 0u32;
    for byte in 0..128u8 {
        let c0 = (byte & 3) as i32;
        let c1 = ((byte >> 2) & 3) as i32;
        let c2 = 3 - c0 - c1;
        if c0 == c1 || c0 > 2 || c1 > 2 || !(0..=2).contains(&c2) {
            continue;
        }
        let encoded = rot_to_byte(rot_from_byte(byte));
        if encoded != byte {
            errors.push(format!("rotation codec: byte {byte} encodes to {encoded}"));
        }
        checked += 1;
    }
    if checked == 0 {
        errors.push("rotation codec: no valid bytes".into());
    }
    errors
}

pub(super) fn axis_matrix(axis: Axis, clockwise: bool) -> [[i32; 3]; 3] {
    match (axis, clockwise) {
        (Axis::Z, false) => [[0, -1, 0], [1, 0, 0], [0, 0, 1]],
        (Axis::Z, true) => [[0, 1, 0], [-1, 0, 0], [0, 0, 1]],
        (Axis::X, false) => [[1, 0, 0], [0, 0, -1], [0, 1, 0]],
        (Axis::X, true) => [[1, 0, 0], [0, 0, 1], [0, -1, 0]],
        (Axis::Y, false) => [[0, 0, 1], [0, 1, 0], [-1, 0, 0]],
        (Axis::Y, true) => [[0, 0, -1], [0, 1, 0], [1, 0, 0]],
    }
}

pub(super) fn mirror_matrix(axis: Axis) -> [[i32; 3]; 3] {
    let mut matrix = ROT_IDENTITY;
    match axis {
        Axis::X => matrix[0][0] = -1,
        Axis::Y => matrix[1][1] = -1,
        Axis::Z => matrix[2][2] = -1,
    }
    matrix
}

pub(super) struct Placement {
    pub(super) model_id: i32,
    pub(super) world_t: [i32; 3],
    pub(super) world_r: [[i32; 3]; 3],
    pub(super) name: String,
    pub(super) hidden: bool,
    pub(super) trn: i32,
    pub(super) parent_rot: [[i32; 3]; 3],
    pub(super) parent_t: [i32; 3],
}

pub(super) fn default_palette() -> [[u8; 4]; 256] {
    let mut out = [[0u8; 4]; 256];
    for (i, v) in DEFAULT_PALETTE.iter().enumerate() {
        out[i] = [
            (v & 0xff) as u8,
            ((v >> 8) & 0xff) as u8,
            ((v >> 16) & 0xff) as u8,
            ((v >> 24) & 0xff) as u8,
        ];
    }
    out
}

// MagicaVoxel default palette, same table as src/Palette.cpp.
// Little-endian byte order of each word is R, G, B, A.
pub(super) const DEFAULT_PALETTE: [u32; 256] = [
    0x00000000, 0xffffffff, 0xffccffff, 0xff99ffff, 0xff66ffff, 0xff33ffff, 0xff00ffff, 0xffffccff,
    0xffccccff, 0xff99ccff, 0xff66ccff, 0xff33ccff, 0xff00ccff, 0xffff99ff, 0xffcc99ff, 0xff9999ff,
    0xff6699ff, 0xff3399ff, 0xff0099ff, 0xffff66ff, 0xffcc66ff, 0xff9966ff, 0xff6666ff, 0xff3366ff,
    0xff0066ff, 0xffff33ff, 0xffcc33ff, 0xff9933ff, 0xff6633ff, 0xff3333ff, 0xff0033ff, 0xffff00ff,
    0xffcc00ff, 0xff9900ff, 0xff6600ff, 0xff3300ff, 0xff0000ff, 0xffffffcc, 0xffccffcc, 0xff99ffcc,
    0xff66ffcc, 0xff33ffcc, 0xff00ffcc, 0xffffcccc, 0xffcccccc, 0xff99cccc, 0xff66cccc, 0xff33cccc,
    0xff00cccc, 0xffff99cc, 0xffcc99cc, 0xff9999cc, 0xff6699cc, 0xff3399cc, 0xff0099cc, 0xffff66cc,
    0xffcc66cc, 0xff9966cc, 0xff6666cc, 0xff3366cc, 0xff0066cc, 0xffff33cc, 0xffcc33cc, 0xff9933cc,
    0xff6633cc, 0xff3333cc, 0xff0033cc, 0xffff00cc, 0xffcc00cc, 0xff9900cc, 0xff6600cc, 0xff3300cc,
    0xff0000cc, 0xffffff99, 0xffccff99, 0xff99ff99, 0xff66ff99, 0xff33ff99, 0xff00ff99, 0xffffcc99,
    0xffcccc99, 0xff99cc99, 0xff66cc99, 0xff33cc99, 0xff00cc99, 0xffff9999, 0xffcc9999, 0xff999999,
    0xff669999, 0xff339999, 0xff009999, 0xffff6699, 0xffcc6699, 0xff996699, 0xff666699, 0xff336699,
    0xff006699, 0xffff3399, 0xffcc3399, 0xff993399, 0xff663399, 0xff333399, 0xff003399, 0xffff0099,
    0xffcc0099, 0xff990099, 0xff660099, 0xff330099, 0xff000099, 0xffffff66, 0xffccff66, 0xff99ff66,
    0xff66ff66, 0xff33ff66, 0xff00ff66, 0xffffcc66, 0xffcccc66, 0xff99cc66, 0xff66cc66, 0xff33cc66,
    0xff00cc66, 0xffff9966, 0xffcc9966, 0xff999966, 0xff669966, 0xff339966, 0xff009966, 0xffff6666,
    0xffcc6666, 0xff996666, 0xff666666, 0xff336666, 0xff006666, 0xffff3366, 0xffcc3366, 0xff993366,
    0xff663366, 0xff333366, 0xff003366, 0xffff0066, 0xffcc0066, 0xff990066, 0xff660066, 0xff330066,
    0xff000066, 0xffffff33, 0xffccff33, 0xff99ff33, 0xff66ff33, 0xff33ff33, 0xff00ff33, 0xffffcc33,
    0xffcccc33, 0xff99cc33, 0xff66cc33, 0xff33cc33, 0xff00cc33, 0xffff9933, 0xffcc9933, 0xff999933,
    0xff669933, 0xff339933, 0xff009933, 0xffff6633, 0xffcc6633, 0xff996633, 0xff666633, 0xff336633,
    0xff006633, 0xffff3333, 0xffcc3333, 0xff993333, 0xff663333, 0xff333333, 0xff003333, 0xffff0033,
    0xffcc0033, 0xff990033, 0xff660033, 0xff330033, 0xff000033, 0xffffff00, 0xffccff00, 0xff99ff00,
    0xff66ff00, 0xff33ff00, 0xff00ff00, 0xffffcc00, 0xffcccc00, 0xff99cc00, 0xff66cc00, 0xff33cc00,
    0xff00cc00, 0xffff9900, 0xffcc9900, 0xff999900, 0xff669900, 0xff339900, 0xff009900, 0xffff6600,
    0xffcc6600, 0xff996600, 0xff666600, 0xff336600, 0xff006600, 0xffff3300, 0xffcc3300, 0xff993300,
    0xff663300, 0xff333300, 0xff003300, 0xffff0000, 0xffcc0000, 0xff990000, 0xff660000, 0xff330000,
    0xff0000ee, 0xff0000dd, 0xff0000bb, 0xff0000aa, 0xff000088, 0xff000077, 0xff000055, 0xff000044,
    0xff000022, 0xff000011, 0xff00ee00, 0xff00dd00, 0xff00bb00, 0xff00aa00, 0xff008800, 0xff007700,
    0xff005500, 0xff004400, 0xff002200, 0xff001100, 0xffee0000, 0xffdd0000, 0xffbb0000, 0xffaa0000,
    0xff880000, 0xff770000, 0xff550000, 0xff440000, 0xff220000, 0xff110000, 0xffeeeeee, 0xffdddddd,
    0xffbbbbbb, 0xffaaaaaa, 0xff888888, 0xff777777, 0xff555555, 0xff444444, 0xff222222, 0xff111111,
];

pub(super) fn ensure_glb(mut path: PathBuf) -> PathBuf {
    let ok = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("glb"));
    if !ok {
        path.set_extension("glb");
    }
    path
}

pub(super) fn remember(list: &mut Vec<PathBuf>, path: &Path) {
    let path = path.to_path_buf();
    list.retain(|stored| stored != &path);
    list.insert(0, path);
    list.truncate(10);
}

pub(super) fn recent_store_path() -> Option<PathBuf> {
    Some(crate::paths::support_dir()?.join("egui-recent.txt"))
}

pub(super) fn load_recent() -> Vec<PathBuf> {
    let Some(file) = recent_store_path() else {
        return Vec::new();
    };
    let Ok(text) = crate::fs::read_to_string(file) else {
        return Vec::new();
    };
    parse_recent(&text)
}

fn parse_recent(text: &str) -> Vec<PathBuf> {
    if let Ok(mut paths) = serde_json::from_str::<Vec<PathBuf>>(text) {
        paths.truncate(10);
        return paths;
    }
    text.lines()
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .take(10)
        .collect()
}

pub(super) fn store_recent(paths: &[PathBuf]) {
    let Some(file) = recent_store_path() else {
        return;
    };
    if let Some(parent) = file.parent() {
        let _ = crate::fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec(paths) {
        let _ = super::storage::replace(&file, &bytes);
    }
}

#[test]
fn recent_paths_preserve_whitespace_and_read_legacy_lists() {
    let paths = [PathBuf::from("one\ntwo "), PathBuf::from(" three")];
    assert_eq!(parse_recent(&serde_json::to_string(&paths).unwrap()), paths);
    assert_eq!(
        parse_recent("first\nsecond\n"),
        [PathBuf::from("first"), PathBuf::from("second")]
    );
}
