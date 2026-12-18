//! glTF 2.0 binary (.glb) of exposed faces.
//!
//! Coplanar faces of one palette slot become one rectangle when merging is
//! on. Translations are baked into the vertices. Positions are glTF Y-up
//! `(x, z, -y)`. The default material is a 256-wide palette texture;
//! `vertex_colors` stores a linear `COLOR_0` instead, and `color_atlas`
//! merges across slots and paints each cell into a per-mesh texture.
//! Markers become nodes with `extras.froxel`, listed again in the scene's
//! `extras.froxelMarkers`.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{json, Value};

use crate::state::{Cell, Session};

pub mod bake;
pub mod face_uv;
pub mod lod;
pub mod occlusion;
mod polys;
pub mod profile;
mod quads;
pub mod scene;
pub mod view;

use quads::build_with;

#[derive(Clone, Debug)]
pub struct MeshExport {
    /// `COLOR_0` on each vertex. Otherwise a palette texture and `TEXCOORD_0`.
    pub vertex_colors: bool,
    /// Greedy-merge coplanar faces that share a palette slot.
    pub merge: bool,
    /// Include objects marked hidden. Default export leaves them out.
    pub export_hidden: bool,
    /// One mesh node per object, still sharing one skin. Default is one mesh.
    pub split_objects: bool,
    /// With `split_objects` and no skeleton: each object's node stands at the
    /// bottom centre of its cells and its vertices are relative to it, so a
    /// game moves and turns a prop about itself. Off, every node is at the
    /// origin and its vertices are in the scene's frame.
    pub object_pivots: bool,
    /// Greedy-merge coplanar faces whatever their palette slot and paint each
    /// cell into a per-mesh colour atlas instead of the 256-wide palette. Faces
    /// with different motion or opacity still stay apart. One rigid mesh only.
    pub color_atlas: bool,
    /// Baked ambient occlusion, 0..1. 0 leaves the export unchanged. Each face
    /// corner is darkened by the cells around it, into `COLOR_0`: multiplied
    /// into the vertex colour, or a grey `COLOR_0` that glTF multiplies with
    /// the palette texture. Greedy merge keeps faces apart whose corners
    /// differ. The colour atlas darkens each cell's texel instead.
    pub ao_strength: f32,
    /// Cells beyond the four that touch a corner that also occlude it, as a
    /// cosine-weighted hemisphere. 0 or 1 is the corner term alone.
    pub ao_radius: u32,
    /// Where the occlusion goes: vertex colours, the colour atlas texels, or
    /// both. `Auto` is the atlas with `color_atlas`, else vertex colours.
    pub ao_target: AoTarget,
    /// Light baked by rays into the colour atlas texels, to draw unshaded.
    /// `None` leaves the export unchanged. Needs `color_atlas`.
    pub bake: Option<bake::Bake>,
    /// Leave out the faces a fixed game camera never sees: back faces,
    /// undersides, and, with its occlusion, faces the model's own cells
    /// hide from it (MCP `gameView`). `None` writes every exposed face.
    pub game_view: Option<view::View>,
    /// Bevelled cells (`bevel.rs`) instead of merged faces: every cell's
    /// polygons, with no greedy merge. Strand boxes are bevelled too.
    pub bevel: Option<crate::bevel::Bevel>,
    /// Face UVs over the document's (`Session::face_uv`). Only with
    /// `vertex_colors`, where `TEXCOORD_0` is free.
    pub face_uv: FaceUvExport,
}

/// An export's override of the document's face UVs. Every field left
/// `None` takes the document's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FaceUvExport {
    /// `Some(false)` writes none; `Some(true)` writes them, with the default
    /// seed and steps when the document has no face UVs.
    pub on: Option<bool>,
    pub seed: Option<u32>,
    pub steps: Option<u32>,
}

impl FaceUvExport {
    /// The face UVs this override leaves on, over the document's `doc`.
    pub fn resolve(&self, doc: Option<face_uv::FaceUv>) -> Option<face_uv::FaceUv> {
        if !self.on.unwrap_or(doc.is_some()) {
            return None;
        }
        let base = doc.unwrap_or_default();
        Some(face_uv::FaceUv {
            seed: self.seed.unwrap_or(base.seed),
            steps: self.steps.unwrap_or(base.steps),
        })
    }
}

/// What an export reply says of face UVs: the seed and steps written, or
/// why the document's were not, or nothing when there are none.
pub fn face_uv_reply(session: &Session, options: &MeshExport) -> Option<Value> {
    if let Some(face_uv) = options.face_uvs(session) {
        return Some(json!({"seed": face_uv.seed, "steps": face_uv.steps}));
    }
    (options.face_uv.resolve(session.face_uv).is_some()).then(|| {
        json!("not written: TEXCOORD_0 holds the palette texture or colour atlas coordinates; export with vertexColors to write face UVs")
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AoTarget {
    Auto,
    /// A per-corner `COLOR_0`. Faces whose corners shade differently stay
    /// unmerged, so it costs triangles.
    Vertex,
    /// Each cell's colour atlas texel, darkened by the mean of its corners.
    /// The faces merge as without occlusion. Needs `color_atlas`.
    Texture,
    /// Both at once, for a shader that picks one. A material that multiplies
    /// the texture by `COLOR_0` darkens twice.
    Both,
}

impl AoTarget {
    pub const NAMES: &'static str = "auto, vertex, texture, or both";

    pub fn parse(text: &str) -> Option<AoTarget> {
        match text {
            "auto" => Some(AoTarget::Auto),
            "vertex" => Some(AoTarget::Vertex),
            "texture" => Some(AoTarget::Texture),
            "both" => Some(AoTarget::Both),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            AoTarget::Auto => tr_mark!("auto"),
            AoTarget::Vertex => tr_mark!("vertex"),
            AoTarget::Texture => tr_mark!("texture"),
            AoTarget::Both => tr_mark!("both"),
        }
    }
}

impl MeshExport {
    /// The face UVs this export writes: the override over the document's,
    /// and only with vertex colours. [`check`] refuses an explicit one
    /// without them; the document's alone is left out.
    pub fn face_uvs(&self, session: &Session) -> Option<face_uv::FaceUv> {
        if !self.vertex_colors {
            return None;
        }
        self.face_uv.resolve(session.face_uv)
    }

    /// Occlusion in `COLOR_0`, and in the atlas texels.
    fn ao_targets(&self) -> (bool, bool) {
        if self.ao_strength <= 0.0 {
            return (false, false);
        }
        match self.ao_target {
            AoTarget::Auto => (!self.color_atlas, self.color_atlas),
            AoTarget::Vertex => (true, false),
            AoTarget::Texture => (false, true),
            AoTarget::Both => (true, true),
        }
    }
}

struct Built {
    positions: Vec<f32>,
    normals: Vec<f32>,
    /// Vertex colors (`VEC4`) or texture coordinates (`VEC2`).
    extra: Vec<f32>,
    /// Ambient occlusion per vertex, 0..1, for a texture material. Empty
    /// without vertex occlusion, or with vertex colours, which carry it.
    shade: Vec<f32>,
    indices: Vec<u32>,
    /// Four joint indices per vertex. Empty when the document has no bones,
    /// so the rigid exporter does not read it.
    joints: Vec<u16>,
    /// `TEXCOORD_1` pairs (sway, bob). Empty when no slot has motion, so the
    /// glTF bytes stay the same as a still document.
    motion: Vec<f32>,
    /// Face UV `TEXCOORD_0` pairs. Empty without face UVs.
    face_uv: Vec<f32>,
    /// The colour atlas: width, height and sRGB RGBA bytes. Empty unless
    /// `color_atlas` is set.
    atlas: (u32, u32, Vec<u8>),
    min: [f32; 3],
    max: [f32; 3],
    blend: bool,
}

/// The options `encode` refuses, before anything is built.
fn check(session: &Session, options: &MeshExport) -> Result<(), String> {
    if options.color_atlas
        && (options.split_objects || options.vertex_colors || !session.skeleton.bones.is_empty())
    {
        return Err(
            "The colour atlas needs one rigid mesh: no skeleton, splitObjects or vertexColors."
                .into(),
        );
    }
    if options.object_pivots && !options.split_objects {
        return Err("objectPivots places each object's node: set splitObjects.".into());
    }
    if options.object_pivots && !session.skeleton.bones.is_empty() {
        return Err(
            "objectPivots needs a document without a skeleton: a skinned mesh stays in the bind frame."
                .into(),
        );
    }
    if options.ao_targets().1 && !options.color_atlas {
        return Err("aoTarget texture and both paint the colour atlas: set colorAtlas.".into());
    }
    if options.bake.is_some() && !options.color_atlas {
        return Err("bake paints the colour atlas: set colorAtlas.".into());
    }
    if options.face_uv.on == Some(true) && !options.vertex_colors {
        return Err("faceUv writes TEXCOORD_0, which the palette texture and the colour atlas use for their colours: set vertexColors.".into());
    }
    Ok(())
}

/// Triangles and quads of the mesh an export with `options` writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counts {
    /// Every triangle in the glb's index buffers.
    pub triangles: usize,
    /// The `quads` that `export_mesh` replies: index count / 6 of the one
    /// built mesh. With the colour atlas a face is an ear-clipped polygon,
    /// so `triangles` is the exact figure.
    pub quads: usize,
}

/// What [`export_with`] would write with `options`, counted without
/// encoding it: the same meshes, so the same numbers as the glb.
pub fn counts(session: &Session, options: &MeshExport) -> Result<Counts, String> {
    check(session, options)?;
    // The bake changes texels, not triangles, and it is the slow part.
    let options = &without_bake(options);
    if !options.merge
        && !options.color_atlas
        && options.game_view.is_none()
        && options.bevel.is_none()
    {
        // Unmerged, every exposed face is one quad of its own whatever the
        // other options, so counting faces is enough and much faster.
        let quads = quads::unmerged_faces(session, options.export_hidden);
        if quads == 0 {
            return Err("Nothing to export.".into());
        }
        return Ok(Counts {
            triangles: quads * 2,
            quads,
        });
    }
    let built = build_with(session, options);
    let quads = built.indices.len() / 6;
    if quads == 0 {
        return Err("Nothing to export.".into());
    }
    let triangles = if options.split_objects {
        (0..session.objects.len())
            .filter(|&index| {
                let object = &session.objects[index];
                polys::has_geometry(object) && (!object.hidden || options.export_hidden)
            })
            .map(|index| quads::build_one(session, options, index).indices.len() / 3)
            .sum()
    } else {
        built.indices.len() / 3
    };
    Ok(Counts { triangles, quads })
}

fn without_bake(options: &MeshExport) -> MeshExport {
    MeshExport {
        bake: None,
        ..options.clone()
    }
}

/// Triangles in a `.glb`: the index counts of every primitive, or its
/// vertex count where a primitive has no indices.
pub fn glb_triangles(bytes: &[u8]) -> Result<usize, String> {
    let root = gltf_json(bytes)?;
    let accessors = root.get("accessors").and_then(Value::as_array);
    let count = |index: Option<u64>| {
        index
            .and_then(|index| accessors?.get(index as usize))
            .and_then(|accessor| accessor.get("count"))
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize
    };
    let mut triangles = 0;
    for mesh in root
        .get("meshes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        for primitive in mesh
            .get("primitives")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let indices = primitive.get("indices").and_then(Value::as_u64);
            let positions = primitive
                .get("attributes")
                .and_then(|attributes| attributes.get("POSITION"))
                .and_then(Value::as_u64);
            triangles += count(indices.or(positions)) / 3;
        }
    }
    Ok(triangles)
}

fn encode(session: &Session, options: &MeshExport) -> Result<Vec<u8>, String> {
    check(session, options)?;
    if options.split_objects {
        return encode_split(session, options);
    }
    if !session.skeleton.bones.is_empty() {
        return encode_skinned(session, options);
    }
    let built = build_with(session, options);
    let quads = (built.indices.len() / 6) as u32;
    if quads == 0 {
        return Err("Nothing to export.".into());
    }
    let png = if options.vertex_colors {
        Vec::new()
    } else if options.color_atlas {
        let (width, height, pixels) = &built.atlas;
        rgba_png(*width, *height, pixels)?
    } else {
        palette_png(&session.palette)?
    };
    let material_name = if options.vertex_colors {
        "voxel-vertex-color"
    } else if options.bake.is_some() {
        "voxel-baked"
    } else if options.color_atlas {
        "voxel-atlas"
    } else {
        "voxel-palette"
    };
    rigid_glb(
        &built,
        png,
        options.vertex_colors,
        material_name,
        |root, bin| {
            append_shade(root, bin, 0, &built.shade);
            append_face_uv(root, bin, 0, &built.face_uv);
            if let Some(bake) = &options.bake {
                mark_baked(root, bake.json());
            }
            crate::state::append_gltf_markers(session, root);
        },
    )
}

/// The merged mesh of a scene bake: one rigid mesh, its atlas, and an unlit
/// material. `extras` goes on the scene.
fn encode_scene(built: &Built, bake: &bake::Bake, extras: Value) -> Result<Vec<u8>, String> {
    let (width, height, pixels) = &built.atlas;
    let png = rgba_png(*width, *height, pixels)?;
    rigid_glb(built, png, false, "voxel-baked", |root, _| {
        mark_baked(root, bake.json());
        root["scenes"][0]["extras"] = json!({ "froxelScene": extras });
    })
}

/// The one-mesh file: `png` is its base colour texture unless `vertex_colors`,
/// and `finish` adds to the document last.
fn rigid_glb(
    built: &Built,
    png: Vec<u8>,
    vertex_colors: bool,
    material_name: &str,
    finish: impl FnOnce(&mut Value, &mut Vec<u8>),
) -> Result<Vec<u8>, String> {
    let verts = (built.positions.len() / 3) as u32;
    let pos_bytes = built.positions.len() * 4;
    let nrm_bytes = built.normals.len() * 4;
    let extra_bytes = built.extra.len() * 4;
    let motion_bytes = built.motion.len() * 4;
    let idx_bytes = built.indices.len() * 4;
    let mut bin = Vec::with_capacity(
        pos_bytes + nrm_bytes + extra_bytes + motion_bytes + idx_bytes + png.len(),
    );
    push_f32s(&mut bin, &built.positions);
    push_f32s(&mut bin, &built.normals);
    push_f32s(&mut bin, &built.extra);
    if motion_bytes > 0 {
        push_f32s(&mut bin, &built.motion);
    }
    for index in &built.indices {
        bin.extend_from_slice(&index.to_le_bytes());
    }
    let image_off = bin.len();
    bin.extend_from_slice(&png);
    pad(&mut bin, 0);

    let nrm_off = pos_bytes;
    let extra_off = nrm_off + nrm_bytes;
    let idx_off = extra_off + extra_bytes + motion_bytes;
    let color_name = if vertex_colors {
        "COLOR_0"
    } else {
        "TEXCOORD_0"
    };
    let extra_type = if vertex_colors { "VEC4" } else { "VEC2" };
    let alpha = if built.blend { "BLEND" } else { "OPAQUE" };
    let mut material = json!({
        "name": material_name,
        "pbrMetallicRoughness": {
            "baseColorFactor": [1.0, 1.0, 1.0, 1.0],
            "metallicFactor": 0.0,
            "roughnessFactor": 1.0
        },
        "alphaMode": alpha
    });
    if !vertex_colors {
        material["pbrMetallicRoughness"]["baseColorTexture"] = json!({"index": 0});
    }
    let mut attributes = serde_json::Map::new();
    attributes.insert("POSITION".into(), json!(0));
    attributes.insert("NORMAL".into(), json!(1));
    attributes.insert(color_name.into(), json!(2));
    if motion_bytes > 0 {
        attributes.insert("TEXCOORD_1".into(), json!(4));
    }
    let mut root = json!({
        "asset": {"version": "2.0", "generator": "Froxel"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"name": "voxels", "mesh": 0}],
        "materials": [material],
        "meshes": [{
            "name": "voxels",
            "primitives": [{
                "attributes": attributes,
                "indices": 3,
                "material": 0,
                "mode": 4
            }]
        }],
        "accessors": [
            {
                "bufferView": 0,
                "componentType": 5126,
                "count": verts,
                "type": "VEC3",
                "min": built.min,
                "max": built.max
            },
            {"bufferView": 1, "componentType": 5126, "count": verts, "type": "VEC3"},
            {"bufferView": 2, "componentType": 5126, "count": verts, "type": extra_type},
            {
                "bufferView": 3,
                "componentType": 5125,
                "count": built.indices.len(),
                "type": "SCALAR"
            }
        ],
        "bufferViews": [
            {"buffer": 0, "byteOffset": 0, "byteLength": pos_bytes, "target": 34962},
            {"buffer": 0, "byteOffset": nrm_off, "byteLength": nrm_bytes, "target": 34962},
            {"buffer": 0, "byteOffset": extra_off, "byteLength": extra_bytes, "target": 34962},
            {"buffer": 0, "byteOffset": idx_off, "byteLength": idx_bytes, "target": 34963}
        ],
        "buffers": [{"byteLength": bin.len()}]
    });
    if motion_bytes > 0 {
        root["accessors"]
            .as_array_mut()
            .expect("accessors")
            .push(json!({
                "bufferView": 4,
                "componentType": 5126,
                "count": verts,
                "type": "VEC2"
            }));
        root["bufferViews"]
            .as_array_mut()
            .expect("buffer views")
            .push(json!({
                "buffer": 0,
                "byteOffset": extra_off + extra_bytes,
                "byteLength": motion_bytes,
                "target": 34962
            }));
    }
    if !vertex_colors {
        root["textures"] = json!([{"sampler": 0, "source": 0}]);
        root["samplers"] = json!([{
            "magFilter": 9728,
            "minFilter": 9728,
            "wrapS": 33071,
            "wrapT": 33071
        }]);
        let image_view = if motion_bytes > 0 { 5 } else { 4 };
        root["images"] = json!([{"bufferView": image_view, "mimeType": "image/png"}]);
        root["bufferViews"]
            .as_array_mut()
            .expect("buffer views")
            .push(json!({
                "buffer": 0,
                "byteOffset": image_off,
                "byteLength": png.len()
            }));
    }
    finish(&mut root, &mut bin);
    let json = root;
    let mut json_bytes = serde_json::to_vec(&json).map_err(|err| err.to_string())?;
    pad(&mut json_bytes, b' ');

    let total = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&json_bytes);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    Ok(out)
}

fn encode_skinned(session: &Session, options: &MeshExport) -> Result<Vec<u8>, String> {
    for object in &session.objects {
        if !polys::has_geometry(object) {
            continue;
        }
        if object.hidden && !options.export_hidden {
            continue;
        }
        session.skeleton.joint_or_root(object.bone.as_deref())?;
    }
    let built = build_with(session, options);
    let quads = (built.indices.len() / 6) as u32;
    if quads == 0 {
        return Err("Nothing to export.".into());
    }
    let verts = (built.positions.len() / 3) as u32;
    let poses = crate::rig::bind_pose(&session.skeleton)?;
    let pos_bytes = built.positions.len() * 4;
    let nrm_bytes = built.normals.len() * 4;
    let extra_bytes = built.extra.len() * 4;
    let motion_bytes = built.motion.len() * 4;
    let joint_bytes = built.joints.len() * 2;
    let weight_bytes = verts as usize * 16;
    let idx_bytes = built.indices.len() * 4;
    let ibm_bytes = poses.len() * 64;
    let png = if options.vertex_colors {
        Vec::new()
    } else {
        palette_png(&session.palette)?
    };
    let mut bin = Vec::new();
    push_f32s(&mut bin, &built.positions);
    push_f32s(&mut bin, &built.normals);
    push_f32s(&mut bin, &built.extra);
    if motion_bytes > 0 {
        push_f32s(&mut bin, &built.motion);
    }
    for joint in &built.joints {
        bin.extend_from_slice(&joint.to_le_bytes());
    }
    for _ in 0..verts {
        push_f32s(&mut bin, &[1.0, 0.0, 0.0, 0.0]);
    }
    for index in &built.indices {
        bin.extend_from_slice(&index.to_le_bytes());
    }
    for pose in &poses {
        push_f32s(&mut bin, &pose.inverse_bind);
    }
    let image_off = bin.len();
    bin.extend_from_slice(&png);
    pad(&mut bin, 0);

    let nrm_off = pos_bytes;
    let extra_off = nrm_off + nrm_bytes;
    let joint_off = extra_off + extra_bytes + motion_bytes;
    let weight_off = joint_off + joint_bytes;
    let idx_off = weight_off + weight_bytes;
    let ibm_off = idx_off + idx_bytes;
    let color_name = if options.vertex_colors {
        "COLOR_0"
    } else {
        "TEXCOORD_0"
    };
    let extra_type = if options.vertex_colors {
        "VEC4"
    } else {
        "VEC2"
    };
    let alpha = if built.blend { "BLEND" } else { "OPAQUE" };
    let material_name = if options.vertex_colors {
        "voxel-vertex-color"
    } else {
        "voxel-palette"
    };
    let mut material = json!({
        "name": material_name,
        "pbrMetallicRoughness": {
            "baseColorFactor": [1.0, 1.0, 1.0, 1.0],
            "metallicFactor": 0.0,
            "roughnessFactor": 1.0
        },
        "alphaMode": alpha
    });
    if !options.vertex_colors {
        material["pbrMetallicRoughness"]["baseColorTexture"] = json!({"index": 0});
    }
    let mut attributes = serde_json::Map::new();
    attributes.insert("POSITION".into(), json!(0));
    attributes.insert("NORMAL".into(), json!(1));
    attributes.insert(color_name.into(), json!(2));
    attributes.insert("JOINTS_0".into(), json!(3));
    attributes.insert("WEIGHTS_0".into(), json!(4));
    if motion_bytes > 0 {
        attributes.insert("TEXCOORD_1".into(), json!(7));
    }

    let mut nodes = vec![json!({"name": "voxels", "mesh": 0, "skin": 0})];
    for (index, pose) in poses.iter().enumerate() {
        let mut node = json!({
            "name": session.skeleton.bones[index].name,
            "translation": pose.translation,
            "rotation": pose.rotation
        });
        let children: Vec<usize> = session
            .skeleton
            .child_indices(index)
            .into_iter()
            .map(|child| child + 1)
            .collect();
        if !children.is_empty() {
            node["children"] = json!(children);
        }
        nodes.push(node);
    }
    let mut scene_nodes = vec![0usize];
    let roots: Vec<usize> = session
        .skeleton
        .root_indices()
        .into_iter()
        .map(|index| index + 1)
        .collect();
    scene_nodes.extend(roots.iter().copied());
    let joints: Vec<usize> = (1..=session.skeleton.bones.len()).collect();
    let mut skin = json!({
        "joints": joints,
        "inverseBindMatrices": 6
    });
    if let Some(root) = roots.first() {
        skin["skeleton"] = json!(root);
    }

    let mut root = json!({
        "asset": {"version": "2.0", "generator": "Froxel"},
        "scene": 0,
        "scenes": [{"nodes": scene_nodes}],
        "nodes": nodes,
        "skins": [skin],
        "materials": [material],
        "meshes": [{
            "name": "voxels",
            "primitives": [{
                "attributes": attributes,
                "indices": 5,
                "material": 0,
                "mode": 4
            }]
        }],
        "accessors": [
            {
                "bufferView": 0,
                "componentType": 5126,
                "count": verts,
                "type": "VEC3",
                "min": built.min,
                "max": built.max
            },
            {"bufferView": 1, "componentType": 5126, "count": verts, "type": "VEC3"},
            {"bufferView": 2, "componentType": 5126, "count": verts, "type": extra_type},
            {"bufferView": 3, "componentType": 5123, "count": verts, "type": "VEC4"},
            {"bufferView": 4, "componentType": 5126, "count": verts, "type": "VEC4"},
            {
                "bufferView": 5,
                "componentType": 5125,
                "count": built.indices.len(),
                "type": "SCALAR"
            },
            {
                "bufferView": 6,
                "componentType": 5126,
                "count": poses.len(),
                "type": "MAT4"
            }
        ],
        "bufferViews": [
            {"buffer": 0, "byteOffset": 0, "byteLength": pos_bytes, "target": 34962},
            {"buffer": 0, "byteOffset": nrm_off, "byteLength": nrm_bytes, "target": 34962},
            {"buffer": 0, "byteOffset": extra_off, "byteLength": extra_bytes, "target": 34962},
            {"buffer": 0, "byteOffset": joint_off, "byteLength": joint_bytes, "target": 34962},
            {"buffer": 0, "byteOffset": weight_off, "byteLength": weight_bytes, "target": 34962},
            {"buffer": 0, "byteOffset": idx_off, "byteLength": idx_bytes, "target": 34963},
            {"buffer": 0, "byteOffset": ibm_off, "byteLength": ibm_bytes}
        ],
        "buffers": [{"byteLength": bin.len()}]
    });
    if motion_bytes > 0 {
        root["accessors"]
            .as_array_mut()
            .expect("accessors")
            .push(json!({
                "bufferView": 7,
                "componentType": 5126,
                "count": verts,
                "type": "VEC2"
            }));
        root["bufferViews"]
            .as_array_mut()
            .expect("buffer views")
            .push(json!({
                "buffer": 0,
                "byteOffset": extra_off + extra_bytes,
                "byteLength": motion_bytes,
                "target": 34962
            }));
    }
    if !options.vertex_colors {
        root["textures"] = json!([{"sampler": 0, "source": 0}]);
        root["samplers"] = json!([{
            "magFilter": 9728,
            "minFilter": 9728,
            "wrapS": 33071,
            "wrapT": 33071
        }]);
        let image_view = if motion_bytes > 0 { 8 } else { 7 };
        root["images"] = json!([{"bufferView": image_view, "mimeType": "image/png"}]);
        root["bufferViews"]
            .as_array_mut()
            .expect("buffer views")
            .push(json!({
                "buffer": 0,
                "byteOffset": image_off,
                "byteLength": png.len()
            }));
    }
    append_animations(&mut root, &mut bin, session, 1)?;
    append_shade(&mut root, &mut bin, 0, &built.shade);
    append_face_uv(&mut root, &mut bin, 0, &built.face_uv);
    crate::state::append_gltf_markers(session, &mut root);
    let mut json_bytes = serde_json::to_vec(&root).map_err(|err| err.to_string())?;
    pad(&mut json_bytes, b' ');
    let total = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&json_bytes);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    Ok(out)
}

fn encode_split(session: &Session, options: &MeshExport) -> Result<Vec<u8>, String> {
    let skinned = !session.skeleton.bones.is_empty();
    let mut parts = Vec::new();
    for index in 0..session.objects.len() {
        let object = &session.objects[index];
        if !polys::has_geometry(object) {
            continue;
        }
        if object.hidden && !options.export_hidden {
            continue;
        }
        if skinned {
            session.skeleton.joint_or_root(object.bone.as_deref())?;
        }
        let built = quads::build_one(session, options, index);
        if built.indices.is_empty() {
            continue;
        }
        parts.push((object.name.clone(), built));
    }
    if parts.is_empty() {
        return Err("Nothing to export.".into());
    }
    let poses = if skinned {
        crate::rig::bind_pose(&session.skeleton)?
    } else {
        Vec::new()
    };
    let png = if options.vertex_colors {
        Vec::new()
    } else {
        palette_png(&session.palette)?
    };
    let with_motion = parts.iter().any(|(_, built)| !built.motion.is_empty());
    let color_name = if options.vertex_colors {
        "COLOR_0"
    } else {
        "TEXCOORD_0"
    };
    let extra_type = if options.vertex_colors {
        "VEC4"
    } else {
        "VEC2"
    };
    let mut bin = Vec::new();
    let mut accessors = Vec::new();
    let mut views = Vec::new();
    let mut meshes = Vec::new();
    let mut nodes = Vec::new();
    let mut blend = false;
    // Node names must not repeat a joint's or another part's: Godot makes every node name in
    // the scene unique and would rename the bone (`jaw` -> `jaw_2`), so the mesh node gives way.
    let mut taken: std::collections::HashSet<String> = if skinned {
        session
            .skeleton
            .bones
            .iter()
            .map(|bone| bone.name.clone())
            .collect()
    } else {
        Default::default()
    };
    for (name, built) in &parts {
        blend |= built.blend;
        let verts = (built.positions.len() / 3) as u32;
        // The node's pivot: the bottom centre of the part (glTF is Y-up).
        let pivot = if options.object_pivots {
            [
                (built.min[0] + built.max[0]) * 0.5,
                built.min[1],
                (built.min[2] + built.max[2]) * 0.5,
            ]
        } else {
            [0.0; 3]
        };
        let shifted: Vec<f32>;
        let (positions, min, max) = if options.object_pivots {
            shifted = built
                .positions
                .iter()
                .enumerate()
                .map(|(i, v)| v - pivot[i % 3])
                .collect();
            (
                &shifted,
                std::array::from_fn::<f32, 3, _>(|axis| built.min[axis] - pivot[axis]),
                std::array::from_fn::<f32, 3, _>(|axis| built.max[axis] - pivot[axis]),
            )
        } else {
            (&built.positions, built.min, built.max)
        };
        let pos_off = bin.len();
        push_f32s(&mut bin, positions);
        let nrm_off = bin.len();
        push_f32s(&mut bin, &built.normals);
        let extra_off = bin.len();
        push_f32s(&mut bin, &built.extra);
        let motion_off = bin.len();
        if with_motion {
            push_f32s(&mut bin, &built.motion);
        }
        let joint_off = bin.len();
        if skinned {
            for joint in &built.joints {
                bin.extend_from_slice(&joint.to_le_bytes());
            }
        }
        let weight_off = bin.len();
        if skinned {
            for _ in 0..verts {
                push_f32s(&mut bin, &[1.0, 0.0, 0.0, 0.0]);
            }
        }
        let idx_off = bin.len();
        for index in &built.indices {
            bin.extend_from_slice(&index.to_le_bytes());
        }
        let mut attributes = serde_json::Map::new();
        attributes.insert("POSITION".into(), json!(accessors.len()));
        views.push(json!({"buffer": 0, "byteOffset": pos_off, "byteLength": built.positions.len() * 4, "target": 34962}));
        accessors.push(json!({
            "bufferView": views.len() - 1,
            "componentType": 5126,
            "count": verts,
            "type": "VEC3",
            "min": min,
            "max": max
        }));
        attributes.insert("NORMAL".into(), json!(accessors.len()));
        views.push(json!({"buffer": 0, "byteOffset": nrm_off, "byteLength": built.normals.len() * 4, "target": 34962}));
        accessors.push(json!({"bufferView": views.len() - 1, "componentType": 5126, "count": verts, "type": "VEC3"}));
        attributes.insert(color_name.into(), json!(accessors.len()));
        views.push(json!({"buffer": 0, "byteOffset": extra_off, "byteLength": built.extra.len() * 4, "target": 34962}));
        accessors.push(json!({"bufferView": views.len() - 1, "componentType": 5126, "count": verts, "type": extra_type}));
        if skinned {
            attributes.insert("JOINTS_0".into(), json!(accessors.len()));
            views.push(json!({"buffer": 0, "byteOffset": joint_off, "byteLength": built.joints.len() * 2, "target": 34962}));
            accessors.push(json!({"bufferView": views.len() - 1, "componentType": 5123, "count": verts, "type": "VEC4"}));
            attributes.insert("WEIGHTS_0".into(), json!(accessors.len()));
            views.push(json!({"buffer": 0, "byteOffset": weight_off, "byteLength": verts as usize * 16, "target": 34962}));
            accessors.push(json!({"bufferView": views.len() - 1, "componentType": 5126, "count": verts, "type": "VEC4"}));
        }
        if with_motion {
            attributes.insert("TEXCOORD_1".into(), json!(accessors.len()));
            views.push(json!({"buffer": 0, "byteOffset": motion_off, "byteLength": built.motion.len() * 4, "target": 34962}));
            accessors.push(json!({"bufferView": views.len() - 1, "componentType": 5126, "count": verts, "type": "VEC2"}));
        }
        let indices = accessors.len();
        views.push(json!({"buffer": 0, "byteOffset": idx_off, "byteLength": built.indices.len() * 4, "target": 34963}));
        accessors.push(json!({"bufferView": views.len() - 1, "componentType": 5125, "count": built.indices.len(), "type": "SCALAR"}));
        meshes.push(json!({
            "name": name,
            "primitives": [{
                "attributes": attributes,
                "indices": indices,
                "material": 0,
                "mode": 4
            }]
        }));
        let mut node = json!({"name": part_node_name(name, &mut taken), "mesh": nodes.len()});
        if options.object_pivots {
            node["translation"] = json!(pivot);
        }
        if skinned {
            node["skin"] = json!(0);
        }
        nodes.push(node);
    }
    let mut skins = Vec::new();
    let mut scene_nodes: Vec<usize> = (0..parts.len()).collect();
    if skinned {
        let ibm_off = bin.len();
        for pose in &poses {
            push_f32s(&mut bin, &pose.inverse_bind);
        }
        let ibm = accessors.len();
        views.push(json!({"buffer": 0, "byteOffset": ibm_off, "byteLength": poses.len() * 64}));
        accessors.push(json!({"bufferView": views.len() - 1, "componentType": 5126, "count": poses.len(), "type": "MAT4"}));
        for (index, pose) in poses.iter().enumerate() {
            let mut node = json!({
                "name": session.skeleton.bones[index].name,
                "translation": pose.translation,
                "rotation": pose.rotation
            });
            let children: Vec<usize> = session
                .skeleton
                .child_indices(index)
                .into_iter()
                .map(|child| parts.len() + child)
                .collect();
            if !children.is_empty() {
                node["children"] = json!(children);
            }
            nodes.push(node);
        }
        let joints: Vec<usize> = (parts.len()..parts.len() + poses.len()).collect();
        let roots: Vec<usize> = session
            .skeleton
            .root_indices()
            .into_iter()
            .map(|index| parts.len() + index)
            .collect();
        let mut skin = json!({"joints": joints, "inverseBindMatrices": ibm});
        if let Some(root) = roots.first() {
            skin["skeleton"] = json!(root);
        }
        skins.push(skin);
        scene_nodes.extend(roots);
    }
    let image_off = bin.len();
    bin.extend_from_slice(&png);
    pad(&mut bin, 0);
    let alpha = if blend { "BLEND" } else { "OPAQUE" };
    let material_name = if options.vertex_colors {
        "voxel-vertex-color"
    } else {
        "voxel-palette"
    };
    let mut material = json!({
        "name": material_name,
        "pbrMetallicRoughness": {
            "baseColorFactor": [1.0, 1.0, 1.0, 1.0],
            "metallicFactor": 0.0,
            "roughnessFactor": 1.0
        },
        "alphaMode": alpha
    });
    if !options.vertex_colors {
        material["pbrMetallicRoughness"]["baseColorTexture"] = json!({"index": 0});
        views.push(json!({"buffer": 0, "byteOffset": image_off, "byteLength": png.len()}));
    }
    let mut root = json!({
        "asset": {"version": "2.0", "generator": "Froxel"},
        "scene": 0,
        "scenes": [{"nodes": scene_nodes}],
        "nodes": nodes,
        "materials": [material],
        "meshes": meshes,
        "accessors": accessors,
        "bufferViews": views,
        "buffers": [{"byteLength": bin.len()}]
    });
    if skinned {
        root["skins"] = json!(skins);
    }
    if !options.vertex_colors {
        let image_view = views.len() - 1;
        root["textures"] = json!([{"sampler": 0, "source": 0}]);
        root["samplers"] = json!([{
            "magFilter": 9728,
            "minFilter": 9728,
            "wrapS": 33071,
            "wrapT": 33071
        }]);
        root["images"] = json!([{"bufferView": image_view, "mimeType": "image/png"}]);
    }
    if skinned {
        append_animations(&mut root, &mut bin, session, parts.len())?;
    }
    for (mesh, (_, built)) in parts.iter().enumerate() {
        append_shade(&mut root, &mut bin, mesh, &built.shade);
        append_face_uv(&mut root, &mut bin, mesh, &built.face_uv);
    }
    crate::state::append_gltf_markers(session, &mut root);
    let mut json_bytes = serde_json::to_vec(&root).map_err(|err| err.to_string())?;
    pad(&mut json_bytes, b' ');
    let total = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&json_bytes);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    Ok(out)
}

/// `name`, or `name_mesh`, `name_mesh2`, ... when a joint or an earlier part already has it.
fn part_node_name(name: &str, taken: &mut std::collections::HashSet<String>) -> String {
    let mut candidate = name.to_string();
    let mut n = 1;
    while taken.contains(&candidate) {
        candidate = if n == 1 {
            format!("{name}_mesh")
        } else {
            format!("{name}_mesh{n}")
        };
        n += 1;
    }
    taken.insert(candidate.clone());
    candidate
}

fn append_animations(
    root: &mut serde_json::Value,
    bin: &mut Vec<u8>,
    session: &Session,
    joint_base: usize,
) -> Result<(), String> {
    if session.clips.is_empty() {
        return Ok(());
    }
    let bind = crate::rig::bind_pose(&session.skeleton)?;
    let mut animations = Vec::new();
    for clip in &session.clips {
        let mut samplers = Vec::new();
        let mut channels = Vec::new();
        for track in &clip.tracks {
            let bone = session.skeleton.index_of(&track.bone).ok_or_else(|| {
                format!("clip `{}` names unknown bone `{}`", clip.name, track.bone)
            })?;
            if track.keys.is_empty() {
                continue;
            }
            let times: Vec<f32> = track.keys.iter().map(|key| key.time).collect();
            // A track whose keys never set a translation (or a rotation) leaves the joint at
            // its bind offset (or rotation): no channel, so an importer keeps the rest value.
            // A key without one in a track that has some repeats the bind value.
            let moves = track.keys.iter().any(|key| key.translation.is_some());
            let turns = track.keys.iter().any(|key| key.rotation.is_some());
            let mut rotation: Vec<[f32; 4]> = track
                .keys
                .iter()
                .map(|key| {
                    key.rotation
                        .map_or(bind[bone].rotation, crate::rig::gltf_rotation)
                })
                .collect();
            let translation: Vec<[f32; 3]> = track
                .keys
                .iter()
                .map(|key| {
                    key.translation
                        .map_or(bind[bone].translation, crate::rig::gltf_vector)
                })
                .collect();
            let scale: Vec<[f32; 3]> = track
                .keys
                .iter()
                .map(|key| crate::rig::gltf_scale(key.scale))
                .collect();
            let interpolation = track.interpolation;
            if interpolation == crate::rig::Interpolation::Smooth {
                // A cubic spline interpolates the numbers themselves: keep
                // each rotation on the side of the one before.
                rotation = crate::rig::aligned_rotations(&rotation);
            }
            let time_acc = push_anim(root, bin, &times, "SCALAR", times.len(), true);
            let node = joint_base + bone;
            let mut channel = |root: &mut serde_json::Value,
                               bin: &mut Vec<u8>,
                               values: Vec<f32>,
                               ty: &str,
                               path: &str| {
                let count = values.len() / if ty == "VEC4" { 4 } else { 3 };
                let output = push_anim(root, bin, &values, ty, count, false);
                samplers.push(json!({
                    "input": time_acc,
                    "output": output,
                    "interpolation": interpolation.gltf()
                }));
                channels.push(
                    json!({"sampler": samplers.len() - 1, "target": {"node": node, "path": path}}),
                );
            };
            if moves {
                channel(
                    root,
                    bin,
                    sampler_values(&times, &translation, interpolation),
                    "VEC3",
                    "translation",
                );
            }
            if turns {
                channel(
                    root,
                    bin,
                    sampler_values(&times, &rotation, interpolation),
                    "VEC4",
                    "rotation",
                );
            }
            channel(
                root,
                bin,
                sampler_values(&times, &scale, interpolation),
                "VEC3",
                "scale",
            );
        }
        animations.push(json!({
            "name": clip.name,
            "samplers": samplers,
            "channels": channels
        }));
    }
    root["animations"] = json!(animations);
    root["buffers"][0]["byteLength"] = json!(bin.len());
    Ok(())
}

/// A sampler's output: the key values, or for a cubic spline each key's
/// in-tangent, value, and out-tangent (`rig::smooth_tangents`, the curve
/// the preview draws).
fn sampler_values<const N: usize>(
    times: &[f32],
    values: &[[f32; N]],
    interpolation: crate::rig::Interpolation,
) -> Vec<f32> {
    if interpolation != crate::rig::Interpolation::Smooth {
        return values.iter().flatten().copied().collect();
    }
    let tangents = crate::rig::smooth_tangents(times, values);
    let mut out = Vec::with_capacity(values.len() * N * 3);
    for (value, tangent) in values.iter().zip(&tangents) {
        out.extend_from_slice(tangent);
        out.extend_from_slice(value);
        out.extend_from_slice(tangent);
    }
    out
}

fn push_anim(
    root: &mut serde_json::Value,
    bin: &mut Vec<u8>,
    values: &[f32],
    ty: &str,
    count: usize,
    bounds: bool,
) -> usize {
    let offset = bin.len();
    let mut min = f32::MAX;
    let mut max = f32::MIN;
    for value in values {
        min = min.min(*value);
        max = max.max(*value);
        bin.extend_from_slice(&value.to_le_bytes());
    }
    let views = root["bufferViews"].as_array().expect("buffer views").len();
    let accessors = root["accessors"].as_array().expect("accessors").len();
    root["bufferViews"]
        .as_array_mut()
        .expect("buffer views")
        .push(json!({"buffer": 0, "byteOffset": offset, "byteLength": values.len() * 4}));
    let mut accessor = json!({
        "bufferView": views,
        "componentType": 5126,
        "count": count,
        "type": ty
    });
    if bounds {
        accessor["min"] = json!([min]);
        accessor["max"] = json!([max]);
    }
    root["accessors"]
        .as_array_mut()
        .expect("accessors")
        .push(accessor);
    accessors
}

/// The texture already holds the light: `KHR_materials_unlit` tells an
/// importer to draw it unshaded, and `extras.froxelBake` says what was baked.
fn mark_baked(root: &mut Value, info: Value) {
    root["materials"][0]["extensions"] = json!({"KHR_materials_unlit": {}});
    root["materials"][0]["extras"] = json!({ "froxelBake": info });
    // Added to any extensions already declared, never in place of them.
    let mut used: Vec<Value> = root["extensionsUsed"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if !used.iter().any(|name| name == "KHR_materials_unlit") {
        used.push(json!("KHR_materials_unlit"));
    }
    root["extensionsUsed"] = Value::Array(used);
}

/// A grey `COLOR_0` with the baked occlusion on primitive 0 of `mesh`. glTF
/// multiplies it with the base colour texture; Godot's importer turns on
/// vertex colour as albedo for a primitive that has one.
fn append_shade(root: &mut serde_json::Value, bin: &mut Vec<u8>, mesh: usize, shade: &[f32]) {
    if shade.is_empty() {
        return;
    }
    pad(bin, 0);
    let offset = bin.len();
    for value in shade {
        push_f32s(bin, &[*value, *value, *value, 1.0]);
    }
    let views = root["bufferViews"].as_array().expect("buffer views").len();
    let accessors = root["accessors"].as_array().expect("accessors").len();
    root["bufferViews"]
        .as_array_mut()
        .expect("buffer views")
        .push(json!({"buffer": 0, "byteOffset": offset, "byteLength": shade.len() * 16, "target": 34962}));
    root["accessors"].as_array_mut().expect("accessors").push(
        json!({"bufferView": views, "componentType": 5126, "count": shade.len(), "type": "VEC4"}),
    );
    root["meshes"][mesh]["primitives"][0]["attributes"]["COLOR_0"] = json!(accessors);
    root["buffers"][0]["byteLength"] = json!(bin.len());
}

/// Face UVs as `TEXCOORD_0` of mesh `mesh`. Only vertex-colour meshes
/// carry them, so no texture coordinate is replaced.
fn append_face_uv(root: &mut serde_json::Value, bin: &mut Vec<u8>, mesh: usize, uvs: &[f32]) {
    if uvs.is_empty() {
        return;
    }
    pad(bin, 0);
    let offset = bin.len();
    push_f32s(bin, uvs);
    let views = root["bufferViews"].as_array().expect("buffer views").len();
    let accessors = root["accessors"].as_array().expect("accessors").len();
    root["bufferViews"]
        .as_array_mut()
        .expect("buffer views")
        .push(json!({"buffer": 0, "byteOffset": offset, "byteLength": uvs.len() * 4, "target": 34962}));
    let (mut min, mut max) = ([f32::MAX; 2], [f32::MIN; 2]);
    for pair in uvs.chunks(2) {
        for axis in 0..2 {
            min[axis] = min[axis].min(pair[axis]);
            max[axis] = max[axis].max(pair[axis]);
        }
    }
    root["accessors"]
        .as_array_mut()
        .expect("accessors")
        .push(json!({
            "bufferView": views,
            "componentType": 5126,
            "count": uvs.len() / 2,
            "type": "VEC2",
            "min": min,
            "max": max,
        }));
    let attributes = &mut root["meshes"][mesh]["primitives"][0]["attributes"];
    debug_assert!(attributes.get("TEXCOORD_0").is_none());
    attributes["TEXCOORD_0"] = json!(accessors);
    root["buffers"][0]["byteLength"] = json!(bin.len());
}

fn push_f32s(out: &mut Vec<u8>, values: &[f32]) {
    for value in values {
        out.extend_from_slice(&value.to_le_bytes());
    }
}

fn pad(buf: &mut Vec<u8>, fill: u8) {
    while !buf.len().is_multiple_of(4) {
        buf.push(fill);
    }
}

/// The menu export, with the options from the Export panel, its level of
/// detail included. A new session writes a palette texture, greedy-merged.
/// Returns the quads and, for a coarser level, its comparison with the
/// full model.
pub fn export_glb(session: &Session, path: &Path) -> Result<(u32, Option<Value>), String> {
    lod::export_level(
        session,
        path,
        &session.export,
        session.export_lod,
        session.export_lod_fill,
    )
}

/// Nodes, meshes, skins and animations in a `.glb`, plus warnings for an empty
/// mesh, a skin with no joints, or an animation with no channels. This reads
/// the JSON chunk only. It does not load the vertex buffer.
pub fn gltf_structure(bytes: &[u8]) -> Result<Value, String> {
    let root = gltf_json(bytes)?;
    let mut warnings = Vec::new();
    let nodes = root
        .get("nodes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if nodes.is_empty() {
        warnings.push("the glb has no nodes".to_string());
    }
    let mut names = BTreeMap::<String, usize>::new();
    let mut node_report = Vec::new();
    for node in &nodes {
        let name = node
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if name.is_empty() {
            warnings.push("a node has no name".to_string());
        } else {
            *names.entry(name.clone()).or_default() += 1;
        }
        let children = node
            .get("children")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        node_report.push(json!({
            "name": name,
            "mesh": node.get("mesh").cloned().unwrap_or(Value::Null),
            "skin": node.get("skin").cloned().unwrap_or(Value::Null),
            "children": children,
        }));
    }
    for (name, count) in &names {
        if *count > 1 {
            warnings.push(format!("node name `{name}` is used {count} times"));
        }
    }
    let meshes = root
        .get("meshes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if meshes.is_empty() {
        warnings.push("the glb has no meshes".to_string());
    }
    let accessors = root.get("accessors").and_then(Value::as_array);
    let mut mesh_report = Vec::new();
    for mesh in &meshes {
        let primitives = mesh
            .get("primitives")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if primitives.is_empty() {
            warnings.push(format!(
                "mesh `{}` has no primitives",
                mesh.get("name").and_then(Value::as_str).unwrap_or("")
            ));
        }
        let mut primitive_report = Vec::new();
        for primitive in &primitives {
            let position = primitive
                .pointer("/attributes/POSITION")
                .and_then(Value::as_u64);
            let Some(position) = position else {
                warnings.push("a primitive has no POSITION".to_string());
                primitive_report.push(json!({"vertices": 0, "indices": 0}));
                continue;
            };
            let vertices = accessor_count(accessors, position);
            if vertices == 0 {
                warnings.push("a primitive has no vertices".to_string());
            }
            let indices = primitive
                .get("indices")
                .and_then(Value::as_u64)
                .map(|index| accessor_count(accessors, index))
                .unwrap_or(0);
            if indices == 0 {
                warnings.push("a primitive has no indices".to_string());
            }
            let bounds = accessors
                .and_then(|items| items.get(position as usize))
                .map(|accessor| json!({"min": accessor.get("min"), "max": accessor.get("max")}))
                .unwrap_or(Value::Null);
            primitive_report
                .push(json!({"vertices": vertices, "indices": indices, "bounds": bounds}));
        }
        mesh_report.push(json!({
            "name": mesh.get("name").cloned().unwrap_or(Value::Null),
            "primitives": primitive_report,
        }));
    }
    let mut skins = Vec::new();
    for skin in root
        .get("skins")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let joints = skin
            .get("joints")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        if joints == 0 {
            warnings.push("a skin has no joints".to_string());
        }
        skins.push(json!({"joints": joints}));
    }
    let mut animations = Vec::new();
    for animation in root
        .get("animations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let channels = animation
            .get("channels")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        if channels == 0 {
            warnings.push(format!(
                "animation `{}` has no channels",
                animation.get("name").and_then(Value::as_str).unwrap_or("")
            ));
        }
        animations.push(json!({
            "name": animation.get("name").cloned().unwrap_or(Value::Null),
            "channels": channels,
        }));
    }
    Ok(json!({
        "generator": root.pointer("/asset/generator").cloned().unwrap_or(Value::Null),
        "nodes": node_report,
        "meshes": mesh_report,
        "skins": skins,
        "animations": animations,
        "images": root.get("images").and_then(Value::as_array).map(Vec::len).unwrap_or(0),
        "warnings": warnings,
    }))
}

fn accessor_count(accessors: Option<&Vec<Value>>, index: u64) -> u64 {
    accessors
        .and_then(|items| items.get(index as usize))
        .and_then(|accessor| accessor.get("count"))
        .and_then(Value::as_u64)
        .unwrap_or(0)
}

/// `bytes`, a `.glb`, with its JSON chunk replaced by `root`; the binary
/// chunk is kept as it is.
pub(crate) fn with_gltf_json(bytes: &[u8], root: &Value) -> Result<Vec<u8>, String> {
    gltf_json(bytes)?;
    let json_len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    let rest = &bytes[20 + json_len..];
    let mut text = serde_json::to_vec(root).map_err(|err| err.to_string())?;
    while !text.len().is_multiple_of(4) {
        text.push(b' ');
    }
    let total = 12 + 8 + text.len() + rest.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(text.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&text);
    out.extend_from_slice(rest);
    Ok(out)
}

pub(crate) fn gltf_json(bytes: &[u8]) -> Result<Value, String> {
    if bytes.len() < 20 || &bytes[0..4] != b"glTF" {
        return Err("not a glb".into());
    }
    let json_len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    if &bytes[16..20] != b"JSON" {
        return Err("a glb JSON chunk is missing".into());
    }
    let end = 20 + json_len;
    if end > bytes.len() {
        return Err("the glb JSON chunk is truncated".into());
    }
    let mut json_end = end;
    while json_end > 20 && matches!(bytes[json_end - 1], 0x00 | b' ') {
        json_end -= 1;
    }
    serde_json::from_slice(&bytes[20..json_end]).map_err(|err| format!("glb JSON: {err}"))
}

/// Write a `.glb` and return the quad count. An empty scene is an error
/// and does not create the file.
pub fn export_with(session: &Session, path: &Path, options: &MeshExport) -> Result<u32, String> {
    let rigid = !options.split_objects && session.skeleton.bones.is_empty();
    let quads = if rigid {
        // The rigid file holds the same mesh: count it there instead of
        // building it a second time (a bake changes texels, not triangles).
        None
    } else {
        let built = build_with(session, &without_bake(options));
        Some((built.indices.len() / 6) as u32)
    };
    if quads == Some(0) {
        return Err("Nothing to export.".into());
    }
    let bytes = encode(session, options)?;
    let quads = match quads {
        Some(quads) => quads,
        None => (glb_triangles(&bytes)? / 2) as u32,
    };
    crate::state::storage::replace(path, &bytes)
        .map_err(|err| format!("Could not write {}: {err}", path.display()))?;
    Ok(quads)
}

/// 256×1 sRGB PNG. glTF samples `baseColorTexture` as sRGB, so the swatch
/// bytes are stored unchanged.
fn palette_png(palette: &[[u8; 4]; 256]) -> Result<Vec<u8>, String> {
    let mut pixels = Vec::with_capacity(256 * 4);
    for color in palette {
        pixels.extend_from_slice(color);
    }
    rgba_png(256, 1, &pixels)
}

/// sRGB RGBA PNG of `width` by `height` pixels.
fn rgba_png(width: u32, height: u32, pixels: &[u8]) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    let mut encoder = png::Encoder::new(&mut buf, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut writer = encoder
        .write_header()
        .map_err(|err| format!("texture image: {err}"))?;
    writer
        .write_image_data(pixels)
        .map_err(|err| format!("texture image: {err}"))?;
    writer
        .finish()
        .map_err(|err| format!("texture image: {err}"))?;
    Ok(buf)
}

#[cfg(test)]
#[path = "../../tests/export.rs"]
mod tests;
