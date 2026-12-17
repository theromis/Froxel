# Document benchmark

Build with `cargo test --offline --bin froxel --no-run`. Use the test binary
printed by Cargo in place of TEST_BINARY below. Run each size in a fresh
process. On macOS, /usr/bin/time reports peak resident bytes with -l.

```sh
for n in 1000 10000 100000 1000000 5000000; do
  FROXEL_BENCH_CELLS=$n /usr/bin/time -l TEST_BINARY document_benchmark --ignored --nocapture
done
```

The fixture is one dense, single-colour volume. Encode and decode use memory.
Mesh measures a full CPU rebuild. Edit changes the same cell between two
palette slots and includes checkpoint and commit. Undo and redo traverse
the retained history. Each operation shows its mean time in milliseconds.
The first four sizes use 40 edits, the last uses four to limit memory.
Peak RSS includes the test harness, loading and meshing. These figures
do not measure viewport FPS, GPU memory, touch latency or disk throughput.

## Baseline on macOS, 2026-12-14

One run of the optimized test profile at f597d88 with the benchmark added.

| Cells | Encode | Decode | Mesh | Edit | Undo | Redo | Peak MiB |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1,000 | 0.08 | 0.18 | 0.11 | 0.010 | 0.007 | 0.006 | 17.8 |
| 10,000 | 0.46 | 0.88 | 0.87 | 0.096 | 0.083 | 0.083 | 27.6 |
| 100,000 | 4.56 | 7.76 | 9.80 | 0.37 | 0.22 | 0.22 | 110.0 |
| 1,000,000 | 48.31 | 103.75 | 325.32 | 8.38 | 5.60 | 5.52 | 1497.0 |
| 5,000,000 | 241.87 | 606.95 | 2580.98 | 20.09 | 13.24 | 13.26 | 1102.1 |

## With reversible cell patches, 2026-12-14

| Cells | Encode | Decode | Mesh | Edit | Undo | Redo | Peak MiB |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1,000 | 0.26 | 0.29 | 0.14 | 0.013 | 0.008 | 0.007 | 17.7 |
| 10,000 | 0.46 | 0.87 | 0.93 | 0.006 | 0.002 | 0.001 | 17.0 |
| 100,000 | 4.48 | 7.86 | 10.99 | 0.061 | 0.002 | 0.001 | 30.2 |
| 1,000,000 | 48.39 | 103.48 | 356.52 | 0.940 | 0.002 | 0.001 | 204.7 |
| 5,000,000 | 249.70 | 586.29 | 2765.45 | 4.496 | 0.004 | 0.001 | 828.8 |

The number of retained steps stayed the same. Small insertions, removals
and repaints on large objects record the first value at each touched cell.
An untracked mutable borrow, intermediate copy or large change falls back
to the complete snapshot. Copy-on-write still copies a shared map on the
first change. Mesh rebuild time remains substantial. Repeat measurements
before drawing conclusions about small differences.

## Incremental chunk benchmark

Run `cargo test --offline --bin froxel edit_speed_of_a_256_object -- --ignored --nocapture`
alone. A standalone run on the same Mac measured the following CPU times.

| Operation | Edit ms | Chunk synchronization ms | Total quads |
| --- | ---: | ---: | ---: |
| 200 brush stamps, radius 8 | 21 | 6 | 15,266 |
| Fill a 128³ box | 310 | 467 | 109,618 |
| Extrude a 128 × 128 face | 2 | 107 | 109,858 |

The test now uses the viewport's chunk lists and hashes, retains previous
occupancy and counts quads in unchanged chunks. It includes grouping,
hashing and rebuilding dirty chunks without bevel or GPU upload. The old
test rescanned all cells separately for every chunk and started with an
empty cache on each step. Its 21.7 seconds after extrusion was a test
artifact. The editor already used the incremental path.

## Scene baselines

`python3 tools/scene_benchmark.py` builds the test binary and runs the
ignored `scene_benchmark` test (tests/scene_benchmark.rs) once per scene in a
fresh process, three times each, and prints the medians with the machine's
details. `--scenes` picks scenes and `--runs` the count. The scenes are fixed,
so runs on another commit or machine compare directly:

- **dense**: one solid 128³ object in two slots.
- **sparse**: 250,000 scattered cells in a 256 × 256 × 128 box (one object).
- **objects**: 512 objects of 8³ cells on a grid.
- **stroke**: a 256 × 256 floor, then one 2,000-stamp stroke of a radius-8
  round 3D brush along a rising helix, as one undo step.
- **level**: a 128 × 128 island (MCP `terrain`, with water, sand, rock, and a
  road) and 1,000 linked trees (`scatter_instances`, four quarter turns).
  It also reports the forest edit: one voxel on the tree carried to every
  copy (`forestEditMs`) and the chunk sync after it (`forestSyncMs`).

Every scene also reports the menu's glTF export (`exportMs`, greedy merge
and palette texture), its size (`glbBytes`), and its triangles.

Save and load are the `.vox` bytes in memory. Full mesh is the viewport's CPU
chunk meshing of every object from nothing (no bevel, no GPU upload). Preview
is MCP `preview` at 512 × 512. A frame is an edit plus the chunk sync the
viewport runs before drawing: a single-cell repaint (30 of them), or one
stamp of the stroke (2,000). Undo and redo include the sync after them. Peak
is the process's resident maximum, test harness included. GPU frame time,
upload, and touch latency are not measured here.

### macOS, Apple M4, 2026-12-15

Mac16,12, Apple M4, 10 cores, 16 GiB, Darwin 27.2.0; commit d2412af with the
benchmark added; median of 3 runs, test profile. Times in milliseconds.

| Scene | Cells | Objects | Save | Load | Full mesh | Quads | Preview 512² | Frame p50 | Frame p95 | Frame max | Undo | Redo | Peak MiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| dense | 2,097,152 | 1 | 97.57 | 216 | 407 | 98,304 | 818 | 54.74 | 55.31 | 55.42 | 51.27 | 50.45 | 494 |
| sparse | 250,000 | 1 | 10.33 | 23.87 | 59.99 | 1,454,904 | 715 | 7.25 | 7.50 | 7.79 | 7.03 | 7.06 | 526 |
| objects | 262,144 | 512 | 5.05 | 24.56 | 29.38 | 196,608 | 174 | 4.95 | 5.16 | 5.17 | 4.95 | 4.93 | 138 |
| stroke | 65,536 | 1 | 2.30 | 6.02 | 9.94 | 132,096 | 77.29 | 12.78 | 20.75 | 25.42 | 1.77 | 121 | 117 |

The stroke made 869,816 cells in 24,984 ms in all.

What stands out, for the profiling step:

- A one-cell edit in the dense object costs about 55 ms of chunk sync, under
  20 frames a second, though only a few chunks change: the sync hashes every
  chunk of the edited object each frame. Undo and redo pay the same.
- A stroke stamp costs 13 ms at the median and rises to 25 ms as the object
  grows, for the same reason; the stroke's redo (121 ms) rewrites 870,000
  cells.
- Preview is 0.7 to 0.8 s for the dense and sparse scenes, dominated by the
  unmerged mesh it rasterises (1.45 million quads for the sparse cells).

Mobile was not measured: no phone or tablet is attached to this machine.

### With a kept chunk index, 2026-12-15

Same machine and scenes, after `Cells` began logging the cells each edit
changes (`Cells::trace`) and the viewport began keeping each object's
chunks and hashes between syncs (`gpu::ChunkIndex`): an edit rehashes only
the chunks its cells are in (and the ring around them when bevelled), not
every chunk of the object.

| Scene | Cells | Objects | Save | Load | Full mesh | Quads | Preview 512² | Frame p50 | Frame p95 | Frame max | Undo | Redo | Peak MiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| dense | 2,097,152 | 1 | 103 | 245 | 442 | 98,304 | 978 | 11.55 | 13.65 | 54.44 | 8.69 | 7.80 | 522 |
| sparse | 250,000 | 1 | 10.75 | 25.17 | 63.29 | 1,454,904 | 737 | 1.12 | 1.34 | 8.16 | 0.85 | 0.85 | 531 |
| objects | 262,144 | 512 | 5.93 | 26.81 | 35.97 | 196,608 | 196 | 1.59 | 2.88 | 3.04 | 1.26 | 1.08 | 136 |
| stroke | 65,536 | 1 | 2.29 | 6.03 | 9.68 | 132,096 | 77.74 | 2.87 | 4.32 | 19.09 | 1.55 | 133 | 135 |

The stroke now takes 5,752 ms instead of 24,984. The frame maximum is the
first edit of a freshly loaded map, which has no log yet and rebuilds once.
What remains of a dense frame (about 11 ms) is the edit copying the shared
2M-cell map on its first write after a checkpoint, not the chunk sync. The
kept chunk lists add about 28 MiB at 2M cells. Geometry is unchanged: the
index is checked against hashing from nothing after edits, Undo, Redo, a
change through the map, a palette edit, a move, and a log overflow, with
and without bevel (tests/gpu_chunks.rs), and full mesh quads match the
earlier table. Variance between the two tables' unchanged columns (save,
load, preview) is run-to-run noise of about 10%.

### Rebuilding only chunks whose inputs changed, 2026-12-15

A split of the dense frame showed the chunk sync, not the copy on the first
write after a checkpoint, was most of the 11.6 ms: every edit rebuilt its
chunk and all six neighbours, and the benchmark helper also found the motion
base by reading every cell. Each chunk hash now covers the layer of cells
just past its six faces (bevelled, the ring with edges and corners, as
before), so `mesh::dirty_chunks` rebuilds only chunks whose hash changed;
an edit inside a chunk rebuilds that chunk alone. The motion base is read
only when a palette slot moves (`gpu::motion_base`), in the viewport and the
benchmark alike.

| Scene | Cells | Objects | Save | Load | Full mesh | Quads | Preview 512² | Frame p50 | Frame p95 | Frame max | Undo | Redo | Peak MiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| dense | 2,097,152 | 1 | 97.88 | 210 | 448 | 98,304 | 865 | 2.61 | 3.14 | 84.30 | 0.52 | 0.51 | 522 |
| sparse | 250,000 | 1 | 10.35 | 23.70 | 103 | 1,454,904 | 722 | 0.52 | 0.62 | 54.24 | 0.26 | 0.26 | 531 |
| objects | 262,144 | 512 | 5.08 | 22.36 | 37.66 | 196,608 | 174 | 0.84 | 0.85 | 0.87 | 0.75 | 0.74 | 134 |
| stroke | 65,536 | 1 | 2.27 | 5.81 | 13.89 | 132,096 | 77.97 | 1.35 | 2.20 | 55.04 | 6.42 | 165 | 136 |

The stroke takes 3,159 ms (from 5,752). Of a dense frame's 2.6 ms, about
1.9 ms is the copy of the shared 2M-cell map on the first write after a
checkpoint; avoiding it would mean the undo checkpoint not holding the map,
a change to history and restore not worth 2 ms here. The price is the first
sync of a model (frame max, and full mesh in the sparse scene, 63 to 103
ms), which now also hashes each chunk's face layer. A randomised test edits
cells on chunk faces, edges, and corners and compares the kept meshes with a
fresh build after every edit (tests/gpu_chunks.rs); it fails when the face
layer is left out of the hash.

An audit the same day found the viewport differed from this benchmark:
`gpu.rs` dropped a chunk whose mesh came out empty, so every interior chunk
of a solid model (216 of the dense scene's 512) was built again on each
sync. The viewport and the benchmark now keep chunks in one structure,
`gpu::KeptChunks`, which holds empty meshes with their hash, and
`interior_chunks_without_faces_are_not_rebuilt` checks it. The benchmark
numbers above were measured on the corrected path and still hold (dense
frame p50 2.5 ms).

### Audit rerun, 2026-12-15

Same machine (Mac16,12, Apple M4, 10 cores, 16 GiB, Darwin 27.2.0), commit
f735371, median of 3 runs, test profile. Resync is a second chunk sync
right after the full mesh with nothing changed, and Rebuilt the chunks it
built again; the benchmark now fails if that is not zero. It is the check
of the `9cb3b4e` fix: before it, the viewport built the 216 interior
chunks of the dense scene again on every sync.

| Scene | Cells | Objects | Save | Load | Full mesh | Resync | Rebuilt | Quads | Preview 512² | Frame p50 | Frame p95 | Frame max | Undo | Redo | Peak MiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| dense | 2,097,152 | 1 | 100 | 212 | 446 | 0.03 | 0 | 98,304 | 855 | 2.51 | 3.15 | 84.62 | 0.48 | 0.47 | 522 |
| sparse | 250,000 | 1 | 10.44 | 23.57 | 103 | 0.09 | 0 | 1,454,904 | 717 | 0.43 | 0.53 | 53.33 | 0.19 | 0.18 | 531 |
| objects | 262,144 | 512 | 4.97 | 22.50 | 37.08 | 0.43 | 0 | 196,608 | 173 | 0.60 | 0.61 | 0.63 | 0.53 | 0.53 | 138 |
| stroke | 65,536 | 1 | 2.28 | 5.87 | 14.38 | 0.01 | 0 | 132,096 | 77.58 | 1.33 | 2.16 | 55.23 | 6.36 | 161 | 135 |

The stroke made 869,816 cells in 3,109 ms. Everything else is within the
noise of the previous table. Input latency and GPU frame time are not
measured by this benchmark, and no iPhone or Android device was run: none
is attached to this machine.

### Moto g6 (Android), 2026-12-15

The same `scene_benchmark` test, run on the phone itself: the test binary
is cross-compiled for `armv7-linux-androideabi` (the moto g6 runs a 32-bit
Android 9 on a Snapdragon 450), pushed with `adb`, and run from
`/data/local/tmp` with `FROXEL_BENCH_SCENE` set, one scene per process.
Same build profile and scenes as the macOS table above.

| Scene | Cells | Objects | Save | Load | Full mesh | Resync | Rebuilt | Quads | Preview 512² | Frame p50 | Frame p95 | Frame max | Undo | Redo | Peak MiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| dense | 2,097,152 | 1 | 1,365 | 5,526 | 8,327 | 0.52 | 0 | 98,304 | 12,929 | 160 | 167 | 1,701 | 15.41 | 14.96 | 326 |
| sparse | 250,000 | 1 | 138 | 606 | 2,799 | 2.14 | 0 | 1,454,904 | 21,295 | 25.69 | 25.94 | 1,306 | 8.02 | 7.97 | 501 |
| objects | 262,144 | 512 | 104 | 545 | 899 | 4.36 | 0 | 196,608 | 4,610 | 9.66 | 9.84 | 9.85 | 6.42 | 6.43 | 106 |
| stroke | 65,536 | 1 | 34.49 | 149 | 367 | 0.35 | 0 | 132,096 | 2,292 | 34.81 | 54.40 | 1,129 | 161 | 3,600 | 81 |

The stroke made 869,816 cells in 79,436 ms. The unchanged second sync
rebuilt no chunk in any scene. Most figures are 10 to 30 times the Mac's,
but a one-cell edit in the dense object is 64 times (160 ms against 2.51):
under 7 frames a second, so that frame is the first to profile on a phone.
Undo and Redo stay within a frame.

`editP50Ms` splits that frame: 135 ms was the edit itself and 14 ms the
undo step. The edit's first write copied the whole 2M-cell map, because the
undo checkpoint held it. The checkpoint now keeps a stand-in for a large
object, and the live cells a log of the first value of each cell they
change; the old map is rebuilt only when it is needed whole (a change too
large to log, a failed edit put back, or the cells replaced outright;
`src/state/history.rs`). After the change, on the phone and on the Mac:

| Device | Edit p50 | Frame p50 | Frame p95 | Undo | Redo | Peak MiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| moto g6 | 0.103 | 8.33 | 8.71 | 8.22 | 8.24 | 325 |
| M4 Mac | 0.002 | 0.27 | 0.37 | 0.30 | 0.27 | 521 |

A one-cell edit in the dense object is now 8.3 ms on the moto g6 (from
149), the chunk sync being the rest.

The first edit after opening was still 1,282 ms on the phone (54 ms on the
Mac), and `editMaxMs` showed only 1.7 ms of it on the Mac was the edit. The
rest was the chunk index rebuilding all 512 chunks: a freshly loaded map has
change log id 0, and the first write began a new log the index had never
seen. A log begun at an unchanged map now names that map, and the index
reads on from it (`Cells::trace_began_at`). The edit's own share was the
map copy: the clean copy, kept to tell unsaved changes, shared the live
map. It now takes its own copy of a large object when the document is
opened or saved, and a stamp of each live map tells cells not written since
without comparing them (`history::Clean`).

| Device | Edit max | Frame max | Load | Save | Peak MiB |
| --- | ---: | ---: | ---: | ---: | ---: |
| moto g6 | 0.35 | 8.85 | 3,764 | 1,100 | 393 |
| M4 Mac | 0.027 | 0.47 | 163 | 83 | 559 |

Opening and saving the dense scene took 60 to 90 ms longer on the phone for
the copy, and the peak grew by the copy (393 MiB).

The recovery copy asks every 45 s whether the document has unsaved
changes. Once a large object was edited, that compared its cells one by
one with the clean copy on the window's thread: `unsavedMs`, the worst case
(an edit put back by hand, so every cell is equal), was 535 ms on the
phone and 20 ms on the Mac. Each map now keeps a content digest, the
wrapping sum of a 128-bit hash of every cell and slot, which a write
updates by one term; the clean copy holds each object's digest and count
instead of its cells, so neither the copy nor the compare is needed:

| Device | Unsaved check | Load | Save | Peak MiB |
| --- | ---: | ---: | ---: | ---: |
| moto g6 | 0.045 | 3,854 | 1,041 | 325 |
| M4 Mac | 0.002 | 157 | 82 | 491 |

Opening computes the digest once (about the copy's former cost).

The recovery writer shared the live maps for the whole write (`saveMs`,
1,047 ms on the phone), so an edit in that second copied a large object
(135 ms). The writer now copies the maps first and lets the shared ones go
(`recoveryHoldMs`: 119 ms on the phone, 4.1 ms on the Mac), and a copy
starts only after a second without a press or key, or one interval late at
the most (`src/state/recovery.rs`).

### 0.7.0 against main after it, 2026-12-16

The stabilization step after 0.7.0: the dense and sparse scenes on the same
hardware, the 0.7.0 release commit (`c740dd5`) against `main` at `3e575b8`
(multi-document recovery and the VOX round-trip tests on top). Both test
binaries were built first and copied aside, then run alternately, three
times each, one scene per process, under the machine's build lock so no
other build ran beside them; medians. Mac: test profile. moto g6: the
release armv7 test binary run from `/data/local/tmp`, as above. Times in
milliseconds. First edit is `editMaxMs` and first frame `frameMaxMs` (the
first edit after opening and its chunk sync); Recovery hold is
`recoveryHoldMs` (how long the recovery writer shares the live maps);
Unsaved is the unsaved-changes check behind it.

| Device | Scene | Build | Peak MiB | Save | Load | First edit | First frame | Frame p50 | Undo | Redo | Recovery hold | Unsaved |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| M4 Mac | dense | 0.7.0 | 492.8 | 98.19 | 219 | 0.016 | 1.51 | 0.62 | 0.62 | 0.62 | 4.12 | 0.007 |
| M4 Mac | dense | main | 492.8 | 100.03 | 222 | 0.011 | 1.03 | 0.51 | 0.52 | 0.53 | 4.00 | 0.009 |
| M4 Mac | sparse | 0.7.0 | 534.5 | 10.33 | 24.23 | 0.020 | 0.41 | 0.25 | 0.25 | 0.26 | 0.53 | 0.006 |
| M4 Mac | sparse | main | 534.5 | 10.56 | 24.33 | 0.012 | 0.31 | 0.18 | 0.18 | 0.18 | 0.55 | 0.007 |
| moto g6 | dense | 0.7.0 | 325.1 | 1,047 | 3,899 | 0.355 | 8.92 | 8.52 | 8.62 | 8.43 | 118 | 0.034 |
| moto g6 | dense | main | 325.1 | 1,048 | 3,841 | 0.369 | 12.25 | 10.96 | 11.52 | 10.79 | 117 | 0.035 |
| moto g6 | sparse | 0.7.0 | 499.5 | 107 | 413 | 0.300 | 4.79 | 4.40 | 4.40 | 4.25 | 14.04 | 0.035 |
| moto g6 | sparse | main | 499.5 | 106 | 405 | 0.303 | 4.17 | 3.60 | 3.57 | 3.70 | 14.20 | 0.036 |

No regression. Peak memory is identical; save, load, and the recovery hold
are within 3%; the first edit stays under 0.4 ms on the phone and the
unsaved check under 0.04 ms. The commits after 0.7.0 do not touch the
edit, mesh, or save paths. The phone's frame, undo, and redo
are bimodal from run to run in both builds (dense frame p50 runs: 0.7.0
8.5, 8.4, 11.3; main 8.3, 11.4, 11.0), so the medians of three differ by
the mode a run landed in, the phone's CPU clock rather than the build. The
Mac's sub-millisecond frames are about twice the 0.27 ms of the earlier
table in both builds, from other load on the machine that day; compare
rows within this table only.

### Scenes and export, 2026-12-16

Apple M4 under other builds' load, the optimized test profile, one run each
(`FROXEL_BENCH_SCENE=<scene>`), times in milliseconds. Export before is the
same build without the two export changes below.

| Scene | Cells | Objects | Save | Load | Full mesh | Export before | Export | Triangles | glb MiB | Peak MiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| level | 147,854 | 1,001 | 6.07 | 17.2 | 93.6 | 3,285 | 296 | 111,910 | 4.9 | 163 |
| objects | 262,144 | 512 | 4.96 | 22.8 | 37.8 | 634 | 273 | 393,216 | 23.9 | 379 |
| dense | 2,097,152 | 1 | 99.6 | 213 | 494 | 1,642 | 783 | 768 | 0.04 | 496 |
| sparse | 250,000 | 1 | 10.2 | 24.0 | 105 | — | 3,781 | 2,890,596 | 208.8 | 2,178 |
| stroke | 65,536 | 1 | 2.29 | 5.84 | 13.8 | — | 47.0 | 12 | 0.002 | 139 |

The level's forest edit took 0.09 ms and its chunk sync 77.5 ms (the 1,000
trees' chunks rebuilt). Two changes made the export faster with the same
file: `split_junctions` (`export/quads.rs`) no longer rebuilds every
corner of the scene on every pass, only looks again at the pieces of a
split and the quads whose edge lines gained corners, and hashes its line
keys with a multiply-and-rotate hash; and `export_with` counts the rigid
file's triangles instead of building the mesh a second time. The junction
split stays checked against the plane-scan reference
(`indexed_junction_split_matches_the_plane_scan`). Sparse, a worst case of
isolated cells, still writes a 209 MiB file at a 2.2 GiB peak.

The level's 78 ms chunk sync after a forest edit was the chunk index, not
meshing: each tree's chunks read their face layer (1,536 places), and the
incremental path its chunk (4,096 places), one map lookup per place. An
object with fewer cells than that now filters its own cells instead (the
chunk hash ignores order, and listed cells keep the z, y, x order). One sync
also meshes a chunk shape once and moves copies of it, keyed by a shape hash
that leaves out the placement (`ShapedMeshes`, `ChunkIndex::update_shapes`),
so linked copies in one turn share the work. After both:

| Scene | Full mesh before | Full mesh | Forest sync before | Forest sync |
| --- | ---: | ---: | ---: | ---: |
| level | 93.6 | 20.9 | 77.5 | 3.9 |
| objects | 37.8 | 14.7 | — | — |

### CPU tracer on the scenes, 2026-12-17

With `FROXEL_BENCH_TRACE=1` the benchmark also builds the CPU tracer's
world (`trace::StillWorld`) and traces a 256² still at 4 samples from the
document camera (`traceWorldMs`, `traceStillMs`). Same machine and profile
as above, one run each:

| Scene | Cells | Objects | Tracer world | Still 256², 4 samples | Preview 512² |
| --- | ---: | ---: | ---: | ---: | ---: |
| level | 147,854 | 1,001 | 6.4 | 11.9 | 104 |
| objects | 262,144 | 512 | 12.5 | 11.5 | 178 |
| dense | 2,097,152 | 1 | 103 | 8.3 | 855 |

A level of 1,000 linked trees is not a tracer problem: its world builds in
6 ms and a still costs about what a single object's does.

The slow path was `preview`'s mesh, the same `mesh::mesh_listed` the
viewport's chunks use: six hashed neighbour lookups per cell, 12 million
for the dense block. It now sets the listed cells as bits over their box
and looks up only a neighbour missing from it (an exposed face), so a
solid's inside costs no hash. Same quads:

| Scene | Preview before | Preview | Full mesh before | Full mesh |
| --- | ---: | ---: | ---: | ---: |
| dense | 855 | 204 | 494 | 183 |
| level | 104 | 95 | 20.9 | 12.8 |
| objects | 178 | 165 | 14.7 | 6.0 |
| sparse | 715 | 722 | 105 | 129 |
| stroke | 77 | 74 | 13.8 | 13.5 |

Sparse is isolated cells, every face exposed, so the bits save nothing
there (its full mesh is within run-to-run spread).

## Frame times on a device

The benchmark has no window. To time the window itself on a phone, start
Froxel with frame reports on (`src/frame_stats.rs`): every 240 drawn
frames it writes one line with the update's CPU time, the interval between
frames (intervals over 0.25 s are the window idle and are only counted),
the peak memory, and the code that asked for the most frames (egui's
repaint causes, `file:line`). An idle window should print nothing: a
report while nothing moves names what keeps it drawing. That is how the
window title, sent on every frame, was found to keep every idle window at
60 frames a second.

- Desktop or iOS: set `FROXEL_FRAME_STATS=1`. On an iPhone,
  `xcrun devicectl device process launch --console --environment-variables
  '{"FROXEL_FRAME_STATS":"1"}' --device <id> com.lonje.froxel` prints the
  lines.
- Android: `adb shell setprop debug.froxel.frame_stats 1`, start Froxel,
  and read `adb logcat -s froxel`.

Orbit or edit while it runs: an idle window draws no frames. Input latency
is not measured.

On the moto g6 (2026-12-15, release APK, the Untitled tree scene),
one-finger strokes report an update of 1.7 ms at the median and 3.7 ms at
p95, with frames 33 ms apart: 30 frames a second, bound by the GPU or the
display rather than the editor's CPU work. An idle window prints no report
in 25 s. Before the title fix it drew 30 to 60 frames a second idle.
