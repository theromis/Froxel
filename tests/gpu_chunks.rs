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

/// [`ChunkBenchmark`] over every object, as the viewport syncs each frame:
/// only dirty chunks of any object are rebuilt.
#[derive(Default)]
pub(crate) struct SceneChunks {
    previous: HashMap<(usize, (i32, i32, i32)), u64>,
    quads: HashMap<(usize, (i32, i32, i32)), usize>,
}

impl SceneChunks {
    /// Sync every object; returns the seconds taken, the chunks rebuilt and
    /// the total quads.
    pub(crate) fn sync(&mut self, session: &Session) -> (f64, usize, usize) {
        let started = std::time::Instant::now();
        let mut next = HashMap::new();
        let mut rebuilt = 0;
        for index in 0..session.objects.len() {
            let object = &session.objects[index];
            let (buckets, hashes) = chunk_hashes(session, index);
            let before: HashMap<(i32, i32, i32), u64> = self
                .previous
                .iter()
                .filter(|((i, _), _)| *i == index)
                .map(|((_, k), h)| (*k, *h))
                .collect();
            let base = mesh::motion_base(&object.cells);
            for key in mesh::dirty_chunks(&before, &hashes) {
                rebuilt += 1;
                let Some(listed) = buckets.get(&key) else {
                    self.quads.remove(&(index, key));
                    continue;
                };
                let built = mesh::mesh_listed(
                    &object.cells,
                    listed,
                    base,
                    |slot| session.color(slot),
                    |slot| session.motion_uv(slot),
                );
                self.quads.insert((index, key), built.indices.len() / 6);
            }
            next.extend(hashes.into_iter().map(|(k, h)| ((index, k), h)));
        }
        self.quads.retain(|(i, _), _| *i < session.objects.len());
        self.previous = next;
        (
            started.elapsed().as_secs_f64(),
            rebuilt,
            self.quads.values().sum(),
        )
    }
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
