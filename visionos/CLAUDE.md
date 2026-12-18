# Froxel Space (Apple Vision Pro)

Building voxel models by hand on a real table. Progress, findings, and the
launch commands: `docs/research/visionos-rust-progress.md`.

## Architecture

- Froxel's Rust `Session` is the only editor core: document, edits, Undo and
  Redo, palette, picking, strokes, placement, hand gestures, meshing, `.vox`
  read and write, recovery. The tabletop half lives in `src/tabletop/`
  (`mod.rs`, `placement.rs`, `hands.rs`, `spatial.rs` the system pinch ids
  and the shell's status texts, `meshes.rs`, `grab.rs` the two-hand
  move/turn/scale, `dock.rs` the palm dock, `library.rs` the starters,
  `shell.rs` the SwiftUI texts, `usdz.rs` the USDZ export, the C ABI in
  `ffi.rs`), tested by `tests/tabletop.rs`, `tests/tabletop_hands.rs`,
  `tests/tabletop_spatial.rs`, `tests/tabletop_grab.rs`,
  `tests/tabletop_library.rs` and `tests/tabletop_shell.rs`. Text the shell
  shows from the core goes through `tr!` and every `locales/*.tsv` catalog.
  A SwiftUI label or status line is `L("...")` (`L("... {0}", value)`),
  listed in `src/tabletop/shell.rs`; `tests/tabletop_shell.rs` fails on a
  bare literal. The 0.8.0 track's log is
  `docs/research/spatial-080-progress.md`.
- Swift is the visionOS shell only: the app and its scenes, the mixed
  `ImmersiveSpace`, RealityKit entities, ARKit providers, and turning
  spatial events and hand joints into numbers for Rust. Do not add Swift
  logic for editing, document state, undo, picking, meshing, or files; put
  it in Rust behind the C ABI.
- `FroxelTabletop/Sources/CFroxelTabletop/include/froxel_tabletop.h` is the
  C ABI (`froxel_tt_*`, versioned by `FROXEL_TT_ABI_VERSION`). A change to
  it changes `src/tabletop/ffi.rs`, the header, and `FroxelRuntime` together
  and bumps the version when the layout changes.
- `FroxelRuntime` wraps the ABI (ownership, errors, buffers). `TabletopUI`
  is the shell; on other platforms it compiles to nothing.

## Build and run

Every build runs under the shared lock (`lockf -k
"$HOME/.cache/one-build.lock" ...`), one at a time. The Rust library:

```sh
lockf -k "$HOME/.cache/one-build.lock" env RUSTUP_TOOLCHAIN=stable \
  RUSTC=$HOME/.cargo/bin/rustc CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 \
  $HOME/.cargo/bin/cargo rustc --offline --lib --features tabletop \
  --crate-type staticlib --target aarch64-apple-visionos-sim \
  --target-dir target/visionos
```

Homebrew's `cargo` comes first on `PATH` and has no visionOS standard
library, so call rustup's. The app (`FroxelTabletop.xcodeproj`, unsigned,
DerivedData in `target/visionos-xcode`) and the simulator launch are in the
progress file's "Launch on the simulator" section. Launch arguments:
`-froxel-selftest` runs the scripted check and prints `FROXEL_SELFTEST`
lines; `-froxel-trace` prints every spatial event and the core's answer as
`FROXEL_TRACE` lines on stderr; `-froxel-screenshot "<library model>"`
(`-froxel-screenshot-ahead`, `-below`, `-right` in metres move the base,
`-froxel-screenshot-cell <cm>` sets the cell size) stages the store
screenshots: it opens the immersive space, places the base about 1 m ahead
and 0.3 m below the eyes, where the simulator's level camera sees all of
it, and opens that library model (`Screenshot.swift`).

## Version

The app shows the same version as every other Froxel platform. Do not edit
`MARKETING_VERSION` or `CURRENT_PROJECT_VERSION` in the Xcode project by
hand: `python3 tools/sync_versions.py` writes them from `Cargo.toml` (the
number part of the version, and the store build number from
`packaging/build_number.sh`, 70099 for 0.7.0), and the release workflow's
`--check` fails when they differ.

## Lessons from the simulator

- A `Form` row with several default-style buttons fires all of them on any
  click; buttons that share a row are `.buttonStyle(.borderless)`.
- ARKit cannot re-run a stopped data provider; make new providers on every
  `ARKitSession.run` after a `stop`.
- Collision boxes for the immersive gesture stay small (the base slab and
  the chunks' own meshes): a box in front of the window takes its clicks.
- The simulator sends indirect pinches without a `selectionRay`; the shell
  aims from the head through the hit point.
- Check a change by real clicks in the simulator, not only by the self-test.
