//! USDZ export of the table's model, for Quick Look, Messages and other
//! visionOS apps: the same faces the table draws ([`super::meshes`]), one
//! mesh and one `UsdPreviewSurface` per palette slot, at the size the model
//! has on the table, Y up in metres, standing on its base.
//!
//! The package is what the USDZ specification asks for: an uncompressed
//! zip whose first file is the root layer (here a text `.usda` layer, which
//! the specification allows), every file's data starting on a 64-byte
//! boundary. No dependency is needed: the zip records and CRC-32 are
//! written here.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use glam::Vec3;

use super::meshes::Meshes;
use super::placement::axis_map;
use super::Tabletop;

/// The root layer's name inside the package.
pub const ROOT_LAYER: &str = "model.usda";

/// One palette slot's faces in room metres.
#[derive(Default)]
struct SlotMesh {
    color: [f32; 3],
    points: Vec<Vec3>,
    normals: Vec<Vec3>,
    indices: Vec<u32>,
}

impl Tabletop {
    /// The model as a USDZ package: what the table shows, at its size.
    pub fn usdz_bytes(&self) -> Result<Vec<u8>, String> {
        let layer = self.usda()?;
        Ok(package(&[(ROOT_LAYER, layer.as_bytes())]))
    }

    /// Write [`Tabletop::usdz_bytes`] to `path`, replacing it.
    pub fn export_usdz(&self, path: &Path) -> Result<(), String> {
        let bytes = self.usdz_bytes()?;
        crate::state::storage::replace(path, &bytes)
            .map_err(|e| format!("Could not write {}: {e}", path.display()))
    }

    /// The root layer: one Mesh per palette slot under `/Model`, and one
    /// material per slot under `/Model/Materials`.
    pub fn usda(&self) -> Result<String, String> {
        let mut meshes = Meshes::default();
        let chunks = meshes.sync(&self.session);
        // Cells to metres: the table's scale and axis map about the focus,
        // so the model stands on y = 0 with its base centred on the origin.
        let p = self.placement;
        let map = glam::Mat4::from_scale(Vec3::splat(p.cell))
            * axis_map()
            * glam::Mat4::from_translation(-p.focus);
        let mut slots: BTreeMap<u32, SlotMesh> = BTreeMap::new();
        for chunk in chunks.iter().filter(|c| !c.removed) {
            for part in &chunk.parts {
                let mesh = slots.entry(part.slot).or_default();
                let range = part.first as usize..(part.first + part.count) as usize;
                let mut remap: BTreeMap<u32, u32> = BTreeMap::new();
                for &i in &chunk.indices[range] {
                    let next = mesh.points.len() as u32;
                    let at = *remap.entry(i).or_insert_with(|| {
                        let v = chunk.vertices[i as usize];
                        mesh.color = v.color;
                        mesh.points
                            .push(map.transform_point3(Vec3::from_array(v.position)));
                        mesh.normals.push(
                            axis_map()
                                .transform_vector3(Vec3::from_array(v.normal))
                                .normalize_or_zero(),
                        );
                        next
                    });
                    mesh.indices.push(at);
                }
            }
        }
        if slots.is_empty() {
            return Err("There is nothing on the table to export.".into());
        }
        let mut out = String::new();
        let w = &mut out;
        let _ = writeln!(w, "#usda 1.0");
        let _ = writeln!(w, "(");
        let _ = writeln!(w, "    defaultPrim = \"Model\"");
        let _ = writeln!(w, "    metersPerUnit = 1");
        let _ = writeln!(w, "    upAxis = \"Y\"");
        let _ = writeln!(
            w,
            "    customLayerData = {{ string creator = \"Froxel Tabletop\" }}"
        );
        let _ = writeln!(w, ")");
        let _ = writeln!(w);
        let _ = writeln!(w, "def Xform \"Model\" (");
        let _ = writeln!(w, "    kind = \"component\"");
        let _ = writeln!(w, ")");
        let _ = writeln!(w, "{{");
        let _ = writeln!(w, "    def Scope \"Materials\"");
        let _ = writeln!(w, "    {{");
        for (slot, mesh) in &slots {
            let [r, g, b] = mesh.color.map(linear);
            let _ = writeln!(w, "        def Material \"slot_{slot}\"");
            let _ = writeln!(w, "        {{");
            let _ = writeln!(
                w,
                "            token outputs:surface.connect = </Model/Materials/slot_{slot}/Surface.outputs:surface>"
            );
            let _ = writeln!(w, "            def Shader \"Surface\"");
            let _ = writeln!(w, "            {{");
            let _ = writeln!(
                w,
                "                uniform token info:id = \"UsdPreviewSurface\""
            );
            let _ = writeln!(
                w,
                "                color3f inputs:diffuseColor = ({r:.6}, {g:.6}, {b:.6})"
            );
            let _ = writeln!(w, "                float inputs:roughness = 0.85");
            let _ = writeln!(w, "                float inputs:metallic = 0");
            let _ = writeln!(w, "                token outputs:surface");
            let _ = writeln!(w, "            }}");
            let _ = writeln!(w, "        }}");
        }
        let _ = writeln!(w, "    }}");
        for (slot, mesh) in &slots {
            let [r, g, b] = mesh.color.map(linear);
            let _ = writeln!(w);
            let _ = writeln!(w, "    def Mesh \"slot_{slot}\" (");
            let _ = writeln!(w, "        prepend apiSchemas = [\"MaterialBindingAPI\"]");
            let _ = writeln!(w, "    )");
            let _ = writeln!(w, "    {{");
            let (lo, hi) = bounds(&mesh.points);
            let _ = writeln!(
                w,
                "        float3[] extent = [{}, {}]",
                tuple(lo),
                tuple(hi)
            );
            let _ = write!(w, "        int[] faceVertexCounts = [");
            join(w, (0..mesh.indices.len() / 3).map(|_| "3".to_string()));
            let _ = writeln!(w, "]");
            let _ = write!(w, "        int[] faceVertexIndices = [");
            join(w, mesh.indices.iter().map(u32::to_string));
            let _ = writeln!(w, "]");
            let _ = write!(w, "        point3f[] points = [");
            join(w, mesh.points.iter().map(|p| tuple(*p)));
            let _ = writeln!(w, "]");
            let _ = write!(w, "        normal3f[] normals = [");
            join(w, mesh.normals.iter().map(|n| tuple(*n)));
            let _ = writeln!(w, "] (");
            let _ = writeln!(w, "            interpolation = \"vertex\"");
            let _ = writeln!(w, "        )");
            let _ = writeln!(
                w,
                "        color3f[] primvars:displayColor = [({r:.6}, {g:.6}, {b:.6})] ("
            );
            let _ = writeln!(w, "            interpolation = \"constant\"");
            let _ = writeln!(w, "        )");
            let _ = writeln!(w, "        uniform token subdivisionScheme = \"none\"");
            let _ = writeln!(
                w,
                "        rel material:binding = </Model/Materials/slot_{slot}>"
            );
            let _ = writeln!(w, "    }}");
        }
        let _ = writeln!(w, "}}");
        Ok(out)
    }
}

/// sRGB (0..1) to linear, for `UsdPreviewSurface`.
fn linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn tuple(v: Vec3) -> String {
    format!("({}, {}, {})", num(v.x), num(v.y), num(v.z))
}

/// A float the shortest way that reads back the same, `-0` as `0`.
fn num(v: f32) -> String {
    if v == 0.0 {
        "0".into()
    } else {
        format!("{v}")
    }
}

fn join(w: &mut String, items: impl Iterator<Item = String>) {
    for (n, item) in items.enumerate() {
        if n > 0 {
            w.push_str(", ");
        }
        w.push_str(&item);
    }
}

fn bounds(points: &[Vec3]) -> (Vec3, Vec3) {
    points.iter().fold(
        (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
        |(lo, hi), p| (lo.min(*p), hi.max(*p)),
    )
}

/// CRC-32 (IEEE), as zip records it.
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// The extra-field id the padding is written under (the one Pixar's
/// `usdzip` uses).
const PAD_ID: u16 = 0x1986;

/// An uncompressed zip of `files`, the first one first, each file's data
/// on a 64-byte boundary.
pub fn package(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    let u16le = |v: &mut Vec<u8>, x: u16| v.extend_from_slice(&x.to_le_bytes());
    let u32le = |v: &mut Vec<u8>, x: u32| v.extend_from_slice(&x.to_le_bytes());
    for (name, data) in files {
        let offset = out.len() as u32;
        let crc = crc32(data);
        let start = out.len() + 30 + name.len();
        let mut pad = (64 - start % 64) % 64;
        if pad != 0 && pad < 4 {
            pad += 64;
        }
        // Local file header: stored, no data descriptor, 1980-01-01.
        u32le(&mut out, 0x0403_4b50);
        u16le(&mut out, 20);
        u16le(&mut out, 0);
        u16le(&mut out, 0);
        u16le(&mut out, 0);
        u16le(&mut out, 0x21);
        u32le(&mut out, crc);
        u32le(&mut out, data.len() as u32);
        u32le(&mut out, data.len() as u32);
        u16le(&mut out, name.len() as u16);
        u16le(&mut out, pad as u16);
        out.extend_from_slice(name.as_bytes());
        if pad > 0 {
            u16le(&mut out, PAD_ID);
            u16le(&mut out, (pad - 4) as u16);
            out.resize(out.len() + pad - 4, 0);
        }
        debug_assert_eq!(out.len() % 64, 0);
        out.extend_from_slice(data);

        u32le(&mut central, 0x0201_4b50);
        u16le(&mut central, 20);
        u16le(&mut central, 20);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u16le(&mut central, 0x21);
        u32le(&mut central, crc);
        u32le(&mut central, data.len() as u32);
        u32le(&mut central, data.len() as u32);
        u16le(&mut central, name.len() as u16);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u32le(&mut central, 0);
        u32le(&mut central, offset);
        central.extend_from_slice(name.as_bytes());
    }
    let central_at = out.len() as u32;
    out.extend_from_slice(&central);
    u32le(&mut out, 0x0605_4b50);
    u16le(&mut out, 0);
    u16le(&mut out, 0);
    u16le(&mut out, files.len() as u16);
    u16le(&mut out, files.len() as u16);
    u32le(&mut out, central.len() as u32);
    u32le(&mut out, central_at);
    u16le(&mut out, 0);
    out
}
