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
