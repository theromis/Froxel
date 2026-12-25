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

/// Per-object CPU baseline using the viewport index and quad counts.
/// The device test below measures the instanced path separately.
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

#[test]
fn motion_follows_the_cell_even_when_colours_match() {
    let mut s = session();
    s.palette[2] = s.palette[1];
    s.materials[1].motion = crate::state::Motion::Sway;
    s.materials[1].motion_amount = 1.0;
    s.objects[0].cells.insert((0, 1, 0), 2);
    let before = chunk_hashes(&s, 0).1;
    s.objects[0].cells.insert((0, 0, 0), 2);
    s.objects[0].cells.insert((0, 1, 0), 1);
    assert_ne!(before, chunk_hashes(&s, 0).1);
}

/// The 256 by 256 pixels of the view `gpu` has drawn.
fn drawn(gpu: &SceneGpu, device: &wgpu::Device, queue: &wgpu::Queue) -> Vec<u8> {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 256 * 256 * 4,
        mapped_at_creation: false,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    gpu.encode(&mut encoder);
    encoder.copy_texture_to_buffer(
        gpu.color.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(1024),
                rows_per_image: Some(256),
            },
        },
        gpu.color.size(),
    );
    queue.submit([encoder.finish()]);
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, |result| result.unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let pixels = buffer.slice(..).get_mapped_range().unwrap().to_vec();
    buffer.unmap();
    pixels
}

/// OpenGL and WebGL 2 draw into a target that does not encode sRGB, and the
/// shader does it.
#[test]
fn a_target_without_srgb_shows_the_same_picture() {
    use crate::trace_gpu::block_on;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let Ok(adapter) = block_on(instance.request_adapter(&Default::default())) else {
        return;
    };
    let (device, queue) = block_on(adapter.request_device(&Default::default())).unwrap();
    let mut cubes = session();
    for (slot, rgb) in [[255, 255, 255], [200, 60, 20], [20, 90, 160], [6, 4, 9]]
        .into_iter()
        .enumerate()
    {
        cubes.palette[slot + 1] = [rgb[0], rgb[1], rgb[2], 255];
    }
    cubes.objects[0].cells = (0..4).map(|x| ((x, 0, x % 2), x as u8 + 1)).collect();
    let view = Mat4::orthographic_rh(-1.5, 5.5, -3., 5., -10., 10.)
        * Mat4::from_rotation_x(0.6)
        * Mat4::from_rotation_y(0.4);
    let uniforms = Uniforms {
        view_proj: view.to_cols_array_2d(),
        sun: [0.3, 0.5, 0.8, 0.9],
        anim: [0.; 4],
    };
    let [srgb, plain] = [false, true].map(|encoded| {
        let mut gpu = SceneGpu::with_target(&device, encoded);
        gpu.resize(&device, 256, 256);
        queue.write_buffer(&gpu.uniforms, 0, bytemuck::bytes_of(&uniforms));
        gpu.sync_chunks(&device, &cubes);
        drawn(&gpu, &device, &queue)
    });
    let colours: std::collections::HashSet<_> = srgb.as_chunks::<4>().0.iter().collect();
    assert!(colours.len() > 8, "the cubes are in the picture");
    let off = |(a, b): (&u8, &u8)| a.abs_diff(*b);
    assert!(srgb.iter().zip(&plain).map(off).max() <= Some(1));
}

/// A wall hides what stands two cells behind it, from as far as the camera
/// goes.
#[test]
fn a_far_wall_hides_what_stands_behind_it() {
    use crate::trace_gpu::block_on;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let Ok(adapter) = block_on(instance.request_adapter(&Default::default())) else {
        return;
    };
    let (device, queue) = block_on(adapter.request_device(&Default::default())).unwrap();
    let mut walls = Session::new();
    walls.palette[1] = [220, 30, 30, 255];
    walls.palette[2] = [30, 220, 30, 255];
    let wall = |x: i32, rim: i32, slot: u8| {
        let side = rim..200 - rim;
        side.clone()
            .flat_map(move |y| side.clone().map(move |z| ((x, y, z), slot)))
    };
    walls.objects[0].cells = wall(2, 0, 1).chain(wall(0, 5, 2)).collect();
    walls.target = Vec3::new(3.0, 100.0, 100.0);
    let mut gpu = SceneGpu::new(&device, &adapter);
    gpu.resize(&device, 256, 256);
    gpu.sync_chunks(&device, &walls);
    let mut leaks = Vec::new();
    for (yaw, pitch) in [(0.0, 0.0), (0.4, 0.3), (-0.7, 0.6)] {
        for distance in [200.0, 800.0, 2000.0] {
            (walls.yaw, walls.pitch, walls.distance) = (yaw, pitch, distance);
            let view = crate::viewport::gpu_view_proj(&walls, 1.0);
            let uniforms = Uniforms {
                view_proj: view.to_cols_array_2d(),
                sun: [0.6, 0.3, 0.7, 0.9],
                anim: [0.; 4],
            };
            queue.write_buffer(&gpu.uniforms, 0, bytemuck::bytes_of(&uniforms));
            let pixels = drawn(&gpu, &device, &queue);
            let count = |a: usize, b: usize| {
                let pixels = pixels.as_chunks::<4>().0.iter();
                pixels.filter(|p| p[a] > p[b].saturating_add(40)).count()
            };
            let (front, behind) = (count(0, 1), count(1, 0));
            assert!(front + behind > 300, "no wall is in the picture");
            leaks.push(behind);
        }
    }
    assert_eq!(leaks, [0; 9]);
}

#[test]
#[ignore = "requires a GPU adapter"]
fn viewport_instances_on_device() {
    use crate::trace_gpu::block_on;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = block_on(adapter.request_device(&Default::default())).unwrap();
    let mut gpu = SceneGpu::new(&device, &adapter);
    gpu.resize(&device, 256, 256);
    // Read the image back: two cubes must land in different columns,
    // leaving the centre empty even though their geometry is shared.
    let mut cubes = session();
    cubes.objects[0].cells = HashMap::from([((0, 0, 0), 1u8)]).into();
    let mut right = cubes.objects[0].clone();
    right.translation = (4, 0, 0);
    cubes.objects.push(right);
    let view = Mat4::orthographic_rh(-1.5, 6.5, -3., 5., -10., 10.);
    let uniforms = Uniforms {
        view_proj: view.to_cols_array_2d(),
        sun: [0., 0., 1., 1.],
        anim: [0.; 4],
    };
    queue.write_buffer(&gpu.uniforms, 0, bytemuck::bytes_of(&uniforms));
    gpu.sync_chunks(&device, &cubes);
    let pixels = drawn(&gpu, &device, &queue);
    let mut columns = [0; 3];
    for (i, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
        if pixel[..] != pixels[..4] {
            columns[(i % 256) * 3 / 256] += 1;
        }
    }
    assert_eq!(columns, [1024, 0, 1024]);

    let mut s = session();
    for x in 1..1024 {
        let mut copy = s.objects[0].clone();
        copy.translation = (x, 0, 0);
        s.objects.push(copy);
    }
    let start = std::time::Instant::now();
    gpu.sync_chunks(&device, &s);
    eprintln!(
        "1024 objects, 3072 visible chunks, {} batches, sync {:?}",
        gpu.chunks.len(),
        start.elapsed()
    );
    assert_eq!(gpu.chunks.len(), 3);
    for batch in gpu.chunks.values() {
        assert_eq!(batch.instances.len(), 1024);
        assert_eq!(batch.offsets[1023], [1023., 0., 0.]);
    }
    let mut encoder = device.create_command_encoder(&Default::default());
    gpu.encode(&mut encoder);
    queue.submit([encoder.finish()]);
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    s.objects[0].hidden = true;
    s.objects[1].translation = (-1, 2, 3);
    s.objects[2].cells.insert((1, 0, 0), 1);
    gpu.sync_chunks(&device, &s);
    assert_eq!(gpu.chunks.len(), 4);
    assert_eq!(
        gpu.chunks
            .values()
            .map(|b| b.instances.len())
            .sum::<usize>(),
        3069
    );
    assert_eq!(
        gpu.chunks
            .values()
            .filter(|b| b.offsets.contains(&[-1., 2., 3.]))
            .count(),
        3
    );
    s.objects.truncate(1);
    gpu.sync_chunks(&device, &s);
    assert!(gpu.chunks.is_empty());

    let level = crate::state::scene_benchmark::scene("level");
    let start = std::time::Instant::now();
    gpu.sync_chunks(&device, &level);
    let elapsed = start.elapsed();
    let draws = gpu.chunks.values().filter(|b| b.mesh.is_some()).count();
    let chunks = gpu
        .chunks
        .values()
        .map(|b| b.instances.len())
        .sum::<usize>();
    let start = std::time::Instant::now();
    gpu.sync_chunks(&device, &level);
    eprintln!(
        "island: {chunks} visible chunks, {draws} draws, cold {elapsed:?}, warm {:?}",
        start.elapsed()
    );
    assert!(chunks > 1000 && draws < chunks / 4);
    let mut encoder = device.create_command_encoder(&Default::default());
    gpu.encode(&mut encoder);
    queue.submit([encoder.finish()]);
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
}
