//! The model's meshes for RealityKit, one per 16³ chunk, rebuilt only when
//! a chunk changes: the viewport's own path (`gpu.rs` `sync_chunks`) with
//! the same [`crate::gpu::ChunkIndex`], hashes and [`mesh::mesh_listed`]
//! faces, minus the wgpu upload. Each chunk's faces are grouped by palette
//! slot so the shell can give every slot its own material.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::mesh;
use crate::state::{Cell, Session};

/// One vertex as the C ABI hands it over (`FxVertex` in the header):
/// positions in world cells (the model root carries the room transform),
/// the face normal, and the slot's sRGB colour in 0..1.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 3],
    pub slot: u32,
}

const _: () = assert!(std::mem::size_of::<Vertex>() == 40);

/// A run of triangles that share one palette slot.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub slot: u32,
    /// First index and index count in the chunk's index list.
    pub first: u32,
    pub count: u32,
}

/// A chunk that changed since the last sync: its new faces, or `removed`
/// when it has none left.
#[derive(Clone, Debug, Default)]
pub struct ChunkMesh {
    pub object: u32,
    pub key: (i32, i32, i32),
    pub removed: bool,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub parts: Vec<Part>,
}

/// The chunks the shell holds, and their hashes when it got them.
#[derive(Default)]
pub struct Meshes {
    index: crate::gpu::ChunkIndex,
    kept: HashMap<usize, HashMap<(i32, i32, i32), u64>>,
    changed: Vec<ChunkMesh>,
}

impl Meshes {
    /// Forget what the shell holds, so the next sync sends every chunk.
    pub fn reset(&mut self) {
        self.kept.clear();
        self.changed.clear();
    }

    /// The list the last [`Meshes::sync`] returned.
    pub fn last(&self) -> &[ChunkMesh] {
        &self.changed
    }

    /// The chunks that changed since the last sync. The list stays valid
    /// until the next call.
    pub fn sync(&mut self, session: &Session) -> &[ChunkMesh] {
        self.changed.clear();
        let mut live = HashSet::new();
        for (index, object) in session.objects.iter().enumerate() {
            if object.hidden {
                continue;
            }
            live.insert(index);
            let (buckets, next) = self.index.update(session, index);
            let kept = self.kept.entry(index).or_default();
            let mut dirty = mesh::dirty_chunks(kept, next);
            // A fixed order, so a sync is the same list every time.
            dirty.sort_unstable();
            for key in dirty {
                match next.get(&key) {
                    Some(&hash) => {
                        let listed = buckets.get(&key).map(Vec::as_slice).unwrap_or(&[]);
                        let built = chunk_mesh(session, index, key, listed);
                        kept.insert(key, hash);
                        self.changed.push(built);
                    }
                    None => {
                        kept.remove(&key);
                        self.changed.push(removed(index, key));
                    }
                }
            }
        }
        // Objects hidden or gone since: every chunk they had goes.
        let gone: Vec<usize> = self
            .kept
            .keys()
            .copied()
            .filter(|index| !live.contains(index))
            .collect();
        for index in gone {
            if let Some(chunks) = self.kept.remove(&index) {
                let mut keys: Vec<_> = chunks.into_keys().collect();
                keys.sort_unstable();
                self.changed
                    .extend(keys.into_iter().map(|key| removed(index, key)));
            }
        }
        self.index.retain(session.objects.len());
        &self.changed
    }
}

fn removed(index: usize, key: (i32, i32, i32)) -> ChunkMesh {
    ChunkMesh {
        object: index as u32,
        key,
        removed: true,
        ..Default::default()
    }
}

/// One chunk's faces in world cells, grouped by slot: for each slot, the
/// faces [`mesh::mesh_listed`] makes for that slot's cells against every
/// cell of the object, carried through the object's translation and pose
/// as the viewport carries them.
pub fn chunk_mesh(
    session: &Session,
    index: usize,
    key: (i32, i32, i32),
    listed: &[(Cell, u8)],
) -> ChunkMesh {
    let object = &session.objects[index];
    let base = mesh::motion_base(&object.cells);
    let delta = session.skin_delta(index);
    let mut by_slot: BTreeMap<u8, Vec<(Cell, u8)>> = BTreeMap::new();
    for &(cell, slot) in listed {
        by_slot.entry(slot).or_default().push((cell, slot));
    }
    let mut out = ChunkMesh {
        object: index as u32,
        key,
        ..Default::default()
    };
    for (slot, mut cells) in by_slot {
        // A fixed order, so a USDZ of the same model has the same bytes.
        cells.sort_unstable();
        let mut built = mesh::mesh_listed(
            &object.cells,
            &cells,
            base,
            |slot| session.color(slot),
            |slot| session.motion_uv(slot),
        );
        if built.is_empty() {
            continue;
        }
        mesh::translate_mesh(&mut built, object.translation);
        if let Some(delta) = delta {
            mesh::transform_mesh(&mut built, delta);
        }
        let start = out.vertices.len() as u32;
        let first = out.indices.len() as u32;
        out.vertices.extend(built.verts.iter().map(|v| Vertex {
            position: v.pos,
            normal: v.normal,
            color: v.color,
            slot: u32::from(slot),
        }));
        out.indices.extend(built.indices.iter().map(|i| i + start));
        out.parts.push(Part {
            slot: u32::from(slot),
            first,
            count: built.indices.len() as u32,
        });
    }
    out
}
