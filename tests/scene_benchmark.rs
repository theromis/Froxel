//! Scene baselines (docs/editor-benchmark.md): one scene per process, chosen
//! by FROXEL_BENCH_SCENE (dense, sparse, objects, stroke, level). Prints one
//! `BENCH {json}` line. `python3 tools/scene_benchmark.py` runs them all,
//! adds the machine's details, and writes the table.

use std::time::Instant;

use super::*;
use crate::gpu::tests::SceneChunks;

/// A stable pseudo-random number for a cell index, so every run builds the
/// same scene.
fn hash(i: u64) -> u64 {
    let mut x = i.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

pub(crate) fn scene(name: &str) -> Session {
    let mut s = Session::new();
    s.replace_empty();
    s.objects[0].cells.clear();
    match name {
        // One solid 128³ block in two slots.
        "dense" => {
            let mut cells = HashMap::new();
            for x in 0..128 {
                for y in 0..128 {
                    for z in 0..128 {
                        cells.insert((x, y, z), 1 + ((x / 16 + y / 16 + z / 16) % 2) as u8);
                    }
                }
            }
            s.objects[0].cells = cells.into();
        }
        // 250,000 scattered cells in a 256 x 256 x 128 box (a .vox model
        // is at most 256 a side), about 6% full.
        "sparse" => {
            let mut cells = HashMap::new();
            let mut i = 0;
            while cells.len() < 250_000 {
                let h = hash(i);
                i += 1;
                let cell = (
                    (h % 256) as i32 - 128,
                    ((h >> 16) % 256) as i32 - 128,
                    ((h >> 32) % 128) as i32,
                );
                cells.insert(cell, 1 + ((h >> 48) % 6) as u8);
            }
            s.objects[0].cells = cells.into();
        }
        // 512 objects of 8³ cells on an 8 x 8 x 8 grid.
        "objects" => {
            let block: HashMap<Cell, u8> = (0..512)
                .map(|i| ((i % 8, i / 8 % 8, i / 64), 1 + (i % 3) as u8))
                .collect();
            s.objects.clear();
            for i in 0..512 {
                let at = [(i % 8) * 12, (i / 8 % 8) * 12, (i / 64) * 12];
                let index = s
                    .add_object(Some(&format!("part{i}")), at, None, false)
                    .unwrap();
                s.objects[index].cells = block.clone().into();
            }
            s.selected = 0;
        }
        // A 256 x 256 floor in a 256³ object; the stroke draws above it.
        "stroke" => {
            s.objects[0].dims = (256, 256, 256);
            s.objects[0].cells = (0..256 * 256)
                .map(|i| ((i % 256, i / 256, 0), 2u8))
                .collect::<HashMap<_, _>>()
                .into();
        }
        // A level: a 128 x 128 island (terrain) and 1000 linked trees
        // scattered over it, 2 cells apart, in four quarter turns.
        "level" => {
            let spec = crate::tools::TerrainSpec {
                kind: crate::tools::TerrainKind::Island,
                size: (128, 128),
                height: 20,
                water_level: 3,
                palette: 2,
                sand: Some(3),
                rock: Some(4),
                water: Some(5),
                road: Some(6),
                roads: vec![vec![(8.0, 64.0), (120.0, 64.0)]],
                ..Default::default()
            };
            let done = crate::tools::terrain(&HashMap::new(), &spec).unwrap();
            s.objects[0].cells = done
                .writes
                .iter()
                .filter(|w| w.3 != 0)
                .map(|&(x, y, z, slot)| ((x, y, z), slot as u8))
                .collect::<HashMap<_, _>>()
                .into();
            let tree = s.add_object(Some("Tree"), [0, 0, 4], None, false).unwrap();
            let mut cells = HashMap::new();
            for z in 0..4 {
                cells.insert((0, 0, z), 7u8);
            }
            for x in -1..=1 {
                for y in -1..=1 {
                    for z in 4..7 {
                        cells.insert((x, y, z), 8u8);
                    }
                }
            }
            s.objects[tree].cells = cells.into();
            let scatter = crate::state::scatter::ScatterSpec {
                count: 999,
                min: (0, 0, 4),
                max: (127, 127, 4),
                spacing: 2.0,
                scale: (1, 1),
                rotation: (0, 270),
                seed: 3,
                ..Default::default()
            };
            let made = s.scatter_instances(tree, &scatter, false).unwrap();
            assert_eq!(made.len(), 999);
            s.selected = 0;
        }
        other => panic!("unknown scene {other}"),
    }
    s.mark_clean();
    s.undo.clear();
    s
}

fn ms(seconds: f64) -> f64 {
    (seconds * 1000.0 * 1000.0).round() / 1000.0
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    sorted[((sorted.len() - 1) as f64 * p).round() as usize]
}

fn peak_rss_mib() -> f64 {
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) };
    let raw = usage.ru_maxrss as f64;
    // Bytes on macOS, KiB elsewhere.
    let bytes = if cfg!(target_os = "macos") {
        raw
    } else {
        raw * 1024.0
    };
    (bytes / (1024.0 * 1024.0) * 10.0).round() / 10.0
}

#[test]
#[ignore = "manual performance measurements: tools/scene_benchmark.py"]
fn scene_benchmark() {
    let name = std::env::var("FROXEL_BENCH_SCENE").unwrap_or_else(|_| "sparse".into());
    let started = Instant::now();
    let mut s = scene(&name);
    let build = started.elapsed().as_secs_f64();
    let count = |s: &Session| s.objects.iter().map(|o| o.cells.len()).sum::<usize>();
    let cells = count(&s);
    let objects = s.objects.len();

    let started = Instant::now();
    let bytes = s.vox_bytes().unwrap();
    let save = started.elapsed().as_secs_f64();
    // How long the recovery writer shares the maps: its own copy of them
    // (it used to share them for the whole write, `saveMs`).
    let started = Instant::now();
    let held: Vec<HashMap<Cell, u8>> = s.objects.iter().map(|o| (*o.cells).clone()).collect();
    let recovery_hold = started.elapsed().as_secs_f64();
    drop(held);
    let started = Instant::now();
    let mut copy = Session::new();
    copy.import_bytes(&bytes).unwrap();
    let load = started.elapsed().as_secs_f64();
    assert_eq!(count(&copy), cells);
    drop(copy);

    let mut chunks = SceneChunks::default();
    let (mesh_full, chunks_full, quads_full) = chunks.sync(&s);
    // A second sync with nothing changed: no chunk, interior ones without
    // faces included, may be built again.
    let (resync, resync_chunks, _) = chunks.sync(&s);
    assert_eq!(resync_chunks, 0, "an unchanged second sync rebuilt chunks");

    let started = Instant::now();
    let preview = if cells > 0 {
        let frame = crate::preview::render(
            &s,
            &crate::preview::Preview {
                width: 512,
                height: 512,
                ..Default::default()
            },
        )
        .unwrap();
        std::hint::black_box(frame.rgba.len());
        Some(ms(started.elapsed().as_secs_f64()))
    } else {
        None
    };

    // The CPU tracer: building its world, then a 256² still at 4 samples.
    let (trace_world, trace_still) = if std::env::var("FROXEL_BENCH_TRACE").is_ok() && cells > 0 {
        let started = Instant::now();
        let world = crate::trace::StillWorld::new(&s);
        let built = started.elapsed().as_secs_f64();
        let started = Instant::now();
        let image = crate::trace::render_still_in(&world, &s, 256, 256, 4, 1);
        std::hint::black_box(&image);
        (Some(ms(built)), Some(ms(started.elapsed().as_secs_f64())))
    } else {
        (None, None)
    };

    // The menu's glTF export (greedy merge, palette texture).
    let started = Instant::now();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scene.glb");
    crate::export::export_glb(&s, &path).unwrap();
    let export = started.elapsed().as_secs_f64();
    let glb = std::fs::read(&path).unwrap();
    let triangles = crate::export::glb_triangles(&glb).unwrap();

    // A level: one voxel on the tree carried to every linked copy.
    let forest_edit = (name == "level").then(|| {
        let tree = s.objects.iter().position(|o| o.name == "Tree").unwrap();
        let started = Instant::now();
        s.checkpoint();
        s.objects[tree].cells.insert((0, 0, 7), 9);
        s.commit();
        let edit = started.elapsed().as_secs_f64();
        let sync = Instant::now();
        chunks.sync(&s);
        let total = (edit, sync.elapsed().as_secs_f64());
        s.undo();
        chunks.sync(&s);
        total
    });

    // Frames after an edit: the edit itself plus the chunk sync a frame does.
    let mut frames = Vec::new();
    // The edit part of a one-cell frame: checkpoint, write, and commit,
    // without the chunk sync.
    let mut edits = Vec::new();
    let mut stroke = None;
    let mut first = ((0, 0, 0), 0);
    if name == "stroke" {
        s.brush_size = 17;
        s.brush_shape = BrushShape::Circle;
        s.brush_3d = true;
        s.tool_mode = ToolMode::Add;
        s.active_slot = 1;
        s.checkpoint();
        let begun = Instant::now();
        for step in 0..2000 {
            let t = step as f32 * 0.02;
            let cell = (
                128 + (t.cos() * 90.0) as i32,
                128 + (t.sin() * 90.0) as i32,
                40 + step / 20,
            );
            let started = Instant::now();
            s.stamp(Hit {
                cell,
                normal: (0, 0, 1),
            });
            chunks.sync(&s);
            frames.push(started.elapsed().as_secs_f64());
        }
        s.commit();
        stroke = Some(ms(begun.elapsed().as_secs_f64()));
    } else {
        let at = *s.objects[0].cells.keys().next().unwrap();
        first = (at, s.objects[0].cells[&at]);
        for i in 0..30 {
            let started = Instant::now();
            s.checkpoint();
            s.objects[0].cells.insert(at, 3 + (i % 2) as u8);
            s.commit();
            edits.push(started.elapsed().as_secs_f64());
            chunks.sync(&s);
            frames.push(started.elapsed().as_secs_f64());
        }
    }
    frames.sort_by(f64::total_cmp);
    edits.sort_by(f64::total_cmp);
    let started = Instant::now();
    s.undo();
    let (undo_sync, undo_chunks, _) = chunks.sync(&s);
    let undo = started.elapsed().as_secs_f64();
    let started = Instant::now();
    s.redo();
    chunks.sync(&s);
    let redo = started.elapsed().as_secs_f64();
    let cells_after = count(&s);
    // The recovery copy's check, every 45 s while the document is edited.
    // Its worst case: the edits put back by hand, so every cell is compared.
    if name != "stroke" {
        let (at, saved) = first;
        s.checkpoint();
        s.objects[0].cells.insert(at, saved);
        s.commit();
    }
    let unsaved = (0..3)
        .map(|_| {
            let started = Instant::now();
            std::hint::black_box(s.has_unsaved_changes());
            started.elapsed().as_secs_f64()
        })
        .fold(0.0, f64::max);

    let report = serde_json::json!({
        "scene": name,
        "cells": cells,
        "cellsAfter": cells_after,
        "objects": objects,
        "buildMs": ms(build),
        "saveMs": ms(save),
        "recoveryHoldMs": ms(recovery_hold),
        "loadMs": ms(load),
        "unsavedMs": ms(unsaved),
        "fileBytes": bytes.len(),
        "meshFullMs": ms(mesh_full),
        "meshChunks": chunks_full,
        "resyncMs": ms(resync),
        "resyncChunks": resync_chunks,
        "quads": quads_full,
        "previewMs": preview,
        "frames": frames.len(),
        "frameP50Ms": ms(percentile(&frames, 0.5)),
        "frameP95Ms": ms(percentile(&frames, 0.95)),
        "frameMaxMs": ms(*frames.last().unwrap()),
        "editP50Ms": (!edits.is_empty()).then(|| ms(percentile(&edits, 0.5))),
        "editMaxMs": edits.last().map(|&t| ms(t)),
        "strokeMs": stroke,
        "undoMs": ms(undo),
        "undoSyncMs": ms(undo_sync),
        "undoChunks": undo_chunks,
        "redoMs": ms(redo),
        "traceWorldMs": trace_world,
        "traceStillMs": trace_still,
        "exportMs": ms(export),
        "glbBytes": glb.len(),
        "triangles": triangles,
        "forestEditMs": forest_edit.map(|(edit, _)| ms(edit)),
        "forestSyncMs": forest_edit.map(|(_, sync)| ms(sync)),
        "peakMiB": peak_rss_mib(),
    });
    println!("BENCH {report}");
}
