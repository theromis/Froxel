//! Levels of detail for engine export (MCP `export_mesh` `lod`): the scene's
//! cells on a grid `factor` times coarser, exported under one root node
//! scaled by `factor`, so the level stands where the full model stands.
//!
//! A coarse cell is filled when at least `fill` of its `factor`³ cells are
//! (at least one; 0 fills it when any is, which keeps thin parts such as a
//! trunk or a railing but swells the outline); its slot is the
//! most common slot of the block's exposed cells (those with an empty
//! neighbour), so a solid's inside colour does not show through. The reply
//! compares each level with the full model: triangles, file bytes, cells,
//! and the silhouette, the overlap of the two along each axis.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde_json::{json, Value};

use super::{export_with, MeshExport};
use crate::state::{Cell, Session};

/// The coarsening factors a level may use.
pub const FACTORS: [u32; 4] = [1, 2, 4, 8];

/// The default share of a block's cells that fills its coarse cell: the
/// best mean silhouette over the bundled library at 1/4 and 1/8
/// (docs/levels-of-detail.md).
pub const DEFAULT_FILL: f64 = 0.125;

/// The cells of a coarse grid: a block whose filled share is at least
/// `fill` (and at least one cell) takes the most common slot among its
/// exposed cells, or among all of them when none is exposed.
pub fn downsample(
    cells: &HashMap<Cell, u8>,
    offset: Cell,
    factor: i32,
    fill: f64,
) -> HashMap<Cell, u8> {
    let need = ((fill * f64::from(factor.pow(3))).ceil() as u32).max(1);
    let exposed = |c: &Cell| {
        crate::mesh::OFFSETS
            .iter()
            .any(|(dx, dy, dz)| !cells.contains_key(&(c.0 + dx, c.1 + dy, c.2 + dz)))
    };
    // Per coarse cell: counts of exposed slots, then of all slots.
    let mut blocks: HashMap<Cell, ([u32; 256], [u32; 256])> = HashMap::new();
    for (cell, &slot) in cells {
        let world = (cell.0 + offset.0, cell.1 + offset.1, cell.2 + offset.2);
        let coarse = (
            world.0.div_euclid(factor),
            world.1.div_euclid(factor),
            world.2.div_euclid(factor),
        );
        let entry = blocks.entry(coarse).or_insert(([0; 256], [0; 256]));
        if exposed(cell) {
            entry.0[slot as usize] += 1;
        }
        entry.1[slot as usize] += 1;
    }
    blocks
        .into_iter()
        .filter(|(_, (_, all))| all.iter().sum::<u32>() >= need)
        .map(|(coarse, (outside, all))| {
            let counts = if outside.iter().any(|&n| n > 0) {
                outside
            } else {
                all
            };
            // The most common slot; the lowest index on a tie.
            let slot = (1..256)
                .max_by_key(|&s| (counts[s], std::cmp::Reverse(s)))
                .unwrap_or(1) as u8;
            (coarse, slot)
        })
        .collect()
}

/// The overlap of two cell sets seen along each axis: the area both cover
/// over the area either covers, from above (Z), the front (Y), and the side
/// (X). 1 is the same outline.
pub fn silhouette(full: &HashSet<Cell>, coarse: &HashSet<Cell>, factor: i32) -> [f64; 3] {
    let mut out = [1.0; 3];
    for (axis, value) in out.iter_mut().enumerate() {
        let flat = |c: &Cell| match axis {
            0 => (c.0, c.1),
            1 => (c.0, c.2),
            _ => (c.1, c.2),
        };
        let a: HashSet<(i32, i32)> = full.iter().map(flat).collect();
        let mut b: HashSet<(i32, i32)> = HashSet::new();
        for (u, v) in coarse.iter().map(flat) {
            for du in 0..factor {
                for dv in 0..factor {
                    b.insert((u * factor + du, v * factor + dv));
                }
            }
        }
        let union = a.union(&b).count();
        if union > 0 {
            *value = a.intersection(&b).count() as f64 / union as f64;
        }
    }
    out
}

/// The world cells an export of `session` shows: every object, hidden ones
/// only with `export_hidden`.
fn shown_cells(session: &Session, export_hidden: bool) -> HashSet<Cell> {
    let mut out = HashSet::new();
    for (index, object) in session.objects.iter().enumerate() {
        if object.hidden && !export_hidden {
            continue;
        }
        let t = object.translation;
        out.extend(
            solid_cells(session, index)
                .into_keys()
                .map(|c| (c.0 + t.0, c.1 + t.1, c.2 + t.2)),
        );
    }
    out
}

/// An object's local cells with its strands and skin baked into the cells
/// they cover, as MCP `bake_strands` does.
fn solid_cells(session: &Session, index: usize) -> HashMap<Cell, u8> {
    let object = &session.objects[index];
    let mut cells: HashMap<Cell, u8> = object.cells.iter().map(|(c, s)| (*c, *s)).collect();
    if !object.strands.is_empty() {
        cells.extend(crate::tools::strand_cells(&object.strands, &[]));
    }
    if object.skin.is_some() {
        cells.extend(crate::tools::box_cells(
            session.skin_boxes(index).iter().copied(),
        ));
    }
    cells
}

/// The refusal for a level of `session`, if any.
fn check(factor: u32, fill: f64, options: &MeshExport) -> Result<(), String> {
    if !FACTORS.contains(&factor) {
        return Err("lod must be 1, 2, 4, or 8".into());
    }
    if !(0.0..=1.0).contains(&fill) {
        return Err("lodFill must be 0..=1".into());
    }
    if factor == 1 {
        return Ok(());
    }
    if options.bake.is_some() || options.bevel.is_some() || options.game_view.is_some() {
        return Err("lod does not combine with bake, bevel, or gameView".into());
    }
    Ok(())
}

/// The document with every object's cells on the coarse grid: a copy read
/// back from the document's own `.vox` bytes, so palette, materials, and
/// names come along, with links and stacks dropped (their cells are kept).
/// Strands and skin are first baked into the cells they cover
/// ([`solid_cells`]), so a grass tuft's blades or a wall's bricks stay in the
/// level as cells.
fn coarse_document(session: &Session, factor: i32, fill: f64) -> Result<Session, String> {
    let bytes = session.vox_bytes()?;
    let mut coarse = Session::new();
    coarse.import_bytes(&bytes)?;
    if coarse.objects.len() != session.objects.len() {
        return Err("lod: the document's copy lost objects".into());
    }
    for (index, (copy, object)) in coarse.objects.iter_mut().zip(&session.objects).enumerate() {
        let t = object.translation;
        let cells = solid_cells(session, index);
        let at = (
            t.0.div_euclid(factor),
            t.1.div_euclid(factor),
            t.2.div_euclid(factor),
        );
        let world = downsample(&cells, t, factor, fill);
        copy.cells = world
            .into_iter()
            .map(|(c, slot)| ((c.0 - at.0, c.1 - at.1, c.2 - at.2), slot))
            .collect::<HashMap<_, _>>()
            .into();
        copy.translation = at;
        copy.hidden = object.hidden;
        copy.link = None;
        copy.modifiers = None;
        copy.strands.clear();
        copy.skin = None;
    }
    // A rig shrinks with its parts: joints and clip offsets are in cells.
    // The scaled root node puts the joints back where they were, and the
    // inverse binds are taken in the level's own frame, so a part still
    // turns about its joint.
    let k = factor as f32;
    for bone in &mut coarse.skeleton.bones {
        bone.pivot = bone.pivot.map(|v| v / k);
    }
    for clip in &mut coarse.clips {
        for track in &mut clip.tracks {
            for key in &mut track.keys {
                if let Some(t) = &mut key.translation {
                    *t = t.map(|v| v / k);
                }
            }
        }
    }
    Ok(coarse)
}

/// Put every root node of a `.glb` under one node scaled by `factor`.
fn scale_roots(bytes: &[u8], factor: f64) -> Result<Vec<u8>, String> {
    let mut root = super::gltf_json(bytes)?;
    let json_len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    let rest = &bytes[20 + json_len..];
    let nodes = root["nodes"]
        .as_array_mut()
        .ok_or("lod: the glb has no nodes")?;
    let index = nodes.len();
    let scene = root["scene"].as_u64().unwrap_or(0) as usize;
    let children = root["scenes"][scene]["nodes"].clone();
    root["nodes"].as_array_mut().expect("checked").push(json!({
        "name": "lod",
        "scale": [factor, factor, factor],
        "children": children,
    }));
    root["scenes"][scene]["nodes"] = json!([index]);
    let mut text = serde_json::to_vec(&root).map_err(|err| err.to_string())?;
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

/// Write the level `factor` of `session` to `path` and return its quads
/// and the comparison with the full model (`None` at factor 1).
pub fn export_level(
    session: &Session,
    path: &Path,
    options: &MeshExport,
    factor: u32,
    fill: f64,
) -> Result<(u32, Option<Value>), String> {
    check(factor, fill, options)?;
    if factor == 1 {
        return Ok((export_with(session, path, options)?, None));
    }
    let k = factor as i32;
    let coarse = coarse_document(session, k, fill)?;
    let quads = export_with(&coarse, path, options)?;
    let bytes = std::fs::read(path).map_err(|err| err.to_string())?;
    let scaled = scale_roots(&bytes, f64::from(factor))?;
    crate::state::storage::replace(path, &scaled)
        .map_err(|err| format!("Could not write {}: {err}", path.display()))?;
    let full = shown_cells(session, options.export_hidden);
    let reduced = shown_cells(&coarse, options.export_hidden);
    let [top, front, side] = silhouette(&full, &reduced, k);
    let round = |v: f64| (v * 10_000.0).round() / 10_000.0;
    Ok((
        quads,
        Some(json!({
            "factor": factor,
            "fill": fill,
            "cells": reduced.len(),
            "fullCells": full.len(),
            "silhouette": {"top": round(top), "front": round(front), "side": round(side)},
        })),
    ))
}

#[cfg(test)]
#[path = "../../tests/lod.rs"]
mod tests;
