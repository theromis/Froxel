use super::*;

fn session() -> Session {
    let mut session = Session::new();
    session.replace_empty();
    // Cells in three chunks, so a move must rebuild every one of them, not
    // only the chunk an edit touches.
    let step = mesh::CHUNK;
    for x in [0, step, 2 * step] {
        session.objects[0].cells.insert((x, 0, 0), 1);
    }
    session
}

#[test]
fn moving_an_object_rebuilds_every_chunk_of_it() {
    let mut session = session();
    let (_, before) = chunk_hashes(&session, 0);
    assert_eq!(before.len(), 3);
    session.set_object(0, None, Some([5, 0, 0]), None).unwrap();
    let (_, after) = chunk_hashes(&session, 0);
    let dirty = mesh::dirty_chunks(&before, &after);
    for key in before.keys() {
        assert!(dirty.contains(key), "chunk {key:?} kept its old position");
    }
}

#[test]
fn an_unchanged_object_rebuilds_nothing() {
    let session = session();
    let (_, before) = chunk_hashes(&session, 0);
    let (_, after) = chunk_hashes(&session, 0);
    assert!(mesh::dirty_chunks(&before, &after).is_empty());
}

/// Exercise the viewport's un-bevelled CPU path, including the cost of
/// grouping and hashing. Retain occupancy between strokes as the GPU does.
#[derive(Default)]
pub(crate) struct ChunkBenchmark {
    previous: HashMap<(i32, i32, i32), u64>,
    quads: HashMap<(i32, i32, i32), usize>,
}

impl ChunkBenchmark {
    pub(crate) fn rebuild(&mut self, session: &Session) -> (u128, usize) {
        let started = std::time::Instant::now();
        let object = session.active();
        let (buckets, next) = chunk_hashes(session, session.selected);
        let base = mesh::motion_base(&object.cells);
        for key in mesh::dirty_chunks(&self.previous, &next) {
            let Some(listed) = buckets.get(&key) else {
                self.quads.remove(&key);
                continue;
            };
            let built = mesh::mesh_listed(
                &object.cells,
                listed,
                base,
                |slot| session.color(slot),
                |slot| session.motion_uv(slot),
            );
            self.quads.insert(key, built.indices.len() / 6);
        }
        self.previous = next;
        (started.elapsed().as_millis(), self.quads.values().sum())
    }
}

/// The viewport's chunk sync without a GPU: the same index and the same
/// kept chunks (`KeptChunks`), holding quad counts for meshes, so the
/// benchmark rebuilds exactly the chunks the viewport does.
#[derive(Default)]
pub(crate) struct SceneChunks {
    index: ChunkIndex,
    kept: KeptChunks<usize>,
}

impl SceneChunks {
    /// Sync every object; returns the seconds taken, the chunks rebuilt and
    /// the total quads.
    pub(crate) fn sync(&mut self, session: &Session) -> (f64, usize, usize) {
        let started = std::time::Instant::now();
        let mut rebuilt = 0;
        let mut shaped = ShapedMeshes::default();
        for index in 0..session.objects.len() {
            let object = &session.objects[index];
            let (buckets, hashes, shapes) = self.index.update_shapes(session, index);
            let base = motion_base(session, index);
            for key in self.kept.dirty(index, hashes) {
                rebuilt += 1;
                let (Some(listed), Some(&hash)) = (buckets.get(&key), hashes.get(&key)) else {
                    self.kept.remove(index, key);
                    continue;
                };
                let built = shaped.get(key, shapes.get(&key).copied(), || {
                    mesh::mesh_listed(
                        &object.cells,
                        listed,
                        base,
                        |slot| session.color(slot),
                        |slot| session.motion_uv(slot),
                    )
                });
                let quads = built.indices.len() / 6;
                self.kept
                    .put(index, key, hash, (quads > 0).then_some(quads));
            }
        }
        let count = session.objects.len();
        self.kept.retain(|index| index < count);
        self.index.retain(count);
        (
            started.elapsed().as_secs_f64(),
            rebuilt,
            self.kept.meshes().sum(),
        )
    }

    fn quads(&self) -> HashMap<(usize, (i32, i32, i32)), usize> {
        self.kept
            .built()
            .into_iter()
            .map(|(key, quads)| (key, quads.copied().unwrap_or(0)))
            .collect()
    }
}

/// A solid block's interior chunks have no faces. They are kept as built,
/// so a sync after an edit far from them does not build them again.
#[test]
fn interior_chunks_without_faces_are_not_rebuilt() {
    let mut session = Session::new();
    session.replace_empty();
    let side = 4 * mesh::CHUNK;
    session.objects[0].cells = (0..side * side * side)
        .map(|i| ((i % side, i / side % side, i / (side * side)), 1u8))
        .collect::<HashMap<_, _>>()
        .into();
    let mut kept = SceneChunks::default();
    assert_eq!(kept.sync(&session).1, 64);
    assert_eq!(
        kept.sync(&session).1,
        0,
        "an unchanged model rebuilt chunks"
    );
    session.objects[0].cells.insert((0, 0, 0), 2);
    assert_eq!(kept.sync(&session).1, 1);
}

#[test]
fn incremental_benchmark_matches_full_mesh_across_a_boundary() {
    let mut model = session();
    let mut cache = ChunkBenchmark::default();
    for slot in [Some(1), Some(2), None] {
        let cells = &mut model.objects[0].cells;
        let edge = (mesh::CHUNK - 1, 0, 0);
        if let Some(value) = slot {
            cells.insert(edge, value);
        } else {
            cells.remove(&edge);
        }
        let full = mesh::mesh_cells(cells, |_| [0; 3], |_| [0.; 2]);
        assert_eq!(cache.rebuild(&model).1, full.indices.len() / 6);
    }
}

/// After every kind of change the kept index agrees with hashing the
/// object from nothing, and an edit rehashes only its own chunk.
#[test]
fn the_kept_index_matches_a_fresh_hash_after_every_change() {
    let mut session = Session::new();
    session.replace_empty();
    let mut cells = HashMap::new();
    for x in 0..40 {
        for y in 0..40 {
            for z in 0..8 {
                cells.insert((x, y, z), 1 + ((x + y) % 3) as u8);
            }
        }
    }
    session.objects[0].cells = cells.into();
    let mut index = ChunkIndex::default();
    let check = |index: &mut ChunkIndex, session: &Session, what: &str| {
        let (buckets, hashes) = index.update(session, 0);
        let (fresh_buckets, fresh) = chunk_hashes(session, 0);
        assert_eq!(hashes, &fresh, "{what}");
        let sorted = |b: &ChunkCells| {
            let mut all: Vec<_> = b.values().flatten().copied().collect();
            all.sort();
            all
        };
        assert_eq!(sorted(buckets), sorted(&fresh_buckets), "{what}");
    };
    check(&mut index, &session, "start");
    for bevel in [false, true] {
        session.bevel_preview = bevel;
        session.export.bevel = bevel.then_some(crate::bevel::Bevel {
            size: 0.2,
            mode: crate::bevel::BevelMode::Cubes,
        });
        check(&mut index, &session, "bevel");
        session
            .transaction(|doc| {
                doc.objects[0].cells.insert((15, 15, 3), 4);
                doc.objects[0].cells.insert((16, 0, 8), 2);
                doc.objects[0].cells.remove(&(31, 31, 7));
                Ok(())
            })
            .unwrap();
        check(&mut index, &session, "edits");
        session.undo();
        check(&mut index, &session, "undo");
        session.redo();
        check(&mut index, &session, "redo");
        session.objects[0].cells.retain(|cell, _| cell.0 != 20);
        check(&mut index, &session, "a change through the map");
        session.palette[2] = [9, 99, 199, 255];
        check(&mut index, &session, "palette");
        session.set_object(0, None, Some([3, 0, 0]), None).unwrap();
        check(&mut index, &session, "move");
        for i in 0..70_000 {
            session.objects[0]
                .cells
                .insert((100 + i % 300, i / 300, 0), 1);
        }
        check(&mut index, &session, "past the log's cap");
    }
}

#[test]
fn an_edit_rehashes_only_its_chunk() {
    let mut session = Session::new();
    session.replace_empty();
    session.objects[0].cells = (0..64 * 64)
        .map(|i| ((i % 64, i / 64, 0), 1u8))
        .collect::<HashMap<_, _>>()
        .into();
    let mut index = ChunkIndex::default();
    let before = index.update(&session, 0).1.clone();
    session.objects[0].cells.insert((5, 5, 0), 2);
    let after = index.update(&session, 0).1.clone();
    let changed: Vec<_> = after
        .iter()
        .filter(|(key, hash)| before.get(*key) != Some(*hash))
        .map(|(key, _)| *key)
        .collect();
    assert_eq!(changed, vec![(0, 0, 0)]);
}

/// Edits on and next to chunk faces, edges, and corners: after each, the
/// kept chunk meshes are the ones a sync from nothing builds, though only
/// chunks whose hash changed were rebuilt.
#[test]
fn kept_chunk_meshes_match_a_fresh_build_after_edits_on_chunk_faces() {
    let mut session = Session::new();
    session.replace_empty();
    let c = mesh::CHUNK;
    session.objects[0].cells = (0..3 * c)
        .flat_map(|x| (0..2 * c).map(move |y| ((x, y, 0), 1u8)))
        .collect::<HashMap<_, _>>()
        .into();
    let mut kept = SceneChunks::default();
    kept.sync(&session);
    let mut seed = 12345u64;
    let mut next = |n: i32| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 33) % n as u64) as i32
    };
    let near = [c - 2, c - 1, c, c + 1, 2 * c - 1, 2 * c];
    for step in 0..500 {
        let cell = (
            near[next(6) as usize],
            near[next(6) as usize] % (2 * c),
            next(3) - 1,
        );
        session
            .transaction(|doc| {
                if next(3) == 0 {
                    doc.objects[0].cells.remove(&cell);
                } else {
                    doc.objects[0].cells.insert(cell, 1 + next(3) as u8);
                }
                Ok(())
            })
            .unwrap();
        if step % 50 == 49 {
            session.undo();
        }
        let (_, rebuilt, _) = kept.sync(&session);
        assert!(rebuilt <= 7, "step {step}: {rebuilt} chunks for one cell");
        let mut fresh = SceneChunks::default();
        fresh.sync(&session);
        assert_eq!(kept.quads(), fresh.quads(), "step {step}, cell {cell:?}");
    }
    // One cell inside a chunk rebuilds that chunk alone.
    session.objects[0].cells.insert((c + 5, 5, 0), 3);
    assert_eq!(kept.sync(&session).1, 1);
}

/// The first edit after opening a file starts the object's change log: the
/// map was unchanged since it was made, and the clean copy shares it. The
/// sync reads on from the log instead of rebuilding every chunk, and the
/// kept meshes are the ones a sync from nothing builds.
#[test]
fn the_first_edit_after_opening_rebuilds_only_its_chunks() {
    let mut session = Session::new();
    session.replace_empty();
    let c = mesh::CHUNK;
    session.objects[0].cells = (0..4 * c)
        .flat_map(|x| (0..4 * c).map(move |y| ((x, y, 0), 1u8)))
        .collect::<HashMap<_, _>>()
        .into();
    // What the clean copy holds after opening.
    let opened = session.objects[0].cells.clone();
    let mut kept = SceneChunks::default();
    let (_, all, _) = kept.sync(&session);
    assert!(all >= 16, "{all}");
    session
        .transaction(|doc| {
            doc.objects[0].cells.insert((1, 1, 0), 2);
            Ok(())
        })
        .unwrap();
    let (_, rebuilt, _) = kept.sync(&session);
    assert!(rebuilt <= 7, "{rebuilt} chunks for one cell");
    let mut fresh = SceneChunks::default();
    fresh.sync(&session);
    assert_eq!(kept.quads(), fresh.quads());
    drop(opened);
}

/// Two objects with the same cells in different places share each chunk's
/// shape hash, so one sync meshes it once; a recoloured copy does not.
#[test]
fn copies_in_different_places_share_chunk_shapes() {
    let mut session = Session::new();
    session.replace_empty();
    let cells: HashMap<_, _> = (0..40).map(|i| ((i % 5, i / 5 % 4, i / 20), 1u8)).collect();
    session.objects[0].cells = cells.clone().into();
    let second = session
        .add_object(Some("Copy"), [30, -7, 2], None, false)
        .unwrap();
    session.objects[second].cells = cells.clone().into();
    let third = session
        .add_object(Some("Recoloured"), [60, 0, 0], None, false)
        .unwrap();
    session.objects[third].cells = cells
        .keys()
        .map(|&c| (c, 2u8))
        .collect::<HashMap<_, _>>()
        .into();
    let mut index = ChunkIndex::default();
    let shapes = |index: &mut ChunkIndex, i| index.update_shapes(&session, i).2.clone();
    let (a, b, c) = (
        shapes(&mut index, 0),
        shapes(&mut index, second),
        shapes(&mut index, third),
    );
    assert_eq!(a, b);
    assert_ne!(a, c);
    let hashes = |index: &mut ChunkIndex, i| index.update(&session, i).1.clone();
    assert_ne!(hashes(&mut index, 0), hashes(&mut index, second));

    // The shared mesh, placed, is what meshing the copy itself gives.
    let mut shaped = ShapedMeshes::default();
    let mut builds = 0;
    let mut placed = Vec::new();
    for i in [0, second] {
        let (buckets, _, shapes) = index.update_shapes(&session, i);
        for (key, listed) in buckets {
            let mut built = shaped.get(*key, shapes.get(key).copied(), || {
                builds += 1;
                mesh::mesh_listed(
                    &session.objects[i].cells,
                    listed,
                    0,
                    |slot| session.color(slot),
                    |slot| session.motion_uv(slot),
                )
            });
            mesh::translate_mesh(&mut built, session.objects[i].translation);
            placed.push(built);
        }
    }
    assert_eq!(builds, placed.len() / 2);
    let (_, _, _) = index.update_shapes(&session, second);
    let mut direct = mesh::mesh_listed(
        &session.objects[second].cells,
        &index
            .update(&session, second)
            .0
            .values()
            .next()
            .unwrap()
            .clone(),
        0,
        |slot| session.color(slot),
        |slot| session.motion_uv(slot),
    );
    mesh::translate_mesh(&mut direct, session.objects[second].translation);
    let positions = |m: &Mesh| m.verts.iter().map(|v| v.pos).collect::<Vec<_>>();
    assert_eq!(positions(placed.last().unwrap()), positions(&direct));
}
