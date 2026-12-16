# Froxel editor roadmap

Updated 2026-12-15. The proposed focus for 0.7.0 is parametric assets,
model checks and reversible editing. Version numbers and publication are
separate release decisions.

## Follow-up after the feature pass

The completed feature checklist does not cover the persistence failures
found in the [2026-12-15 stability audit](audit-2026-12-15.md). Continue
with its first unchecked P0 item. Track fixes and verification there.

## How to continue

When asked to continue this plan, read CLAUDE.md and this file. Check Git
status and the implementation before starting. Take the first unchecked
item in order, implement it, run the relevant checks, update this file and
commit the verified step on main. Continue with subsequent items when the
request covers the whole plan. Preserve unrelated edits. Report concrete
blockers and continue independent work. A roadmap command does not request
a store submission, a release or a push.

## Baseline

- [x] Autosave and recovery, safer writes and incremental Undo.
- [x] Built-in Model Library with search, rotating previews, personal
  copies, desktop catalogs and undoable static insertion.
- [x] Offline JSON recipe import, layer toggles and export. Recipes are
  JSON only; a YAML recipe is refused with a note to save it as JSON.
  See [the catalog guide](asset-library.md) and
  [Alpine](../examples/library/Alpine.froxel.json).
- [x] Parametric Lily Pad and Hollow Log starters. Open a copy to use
  the existing Script controls and Regenerate. Add current saves a snapshot.
- [x] Check current reports empty visible objects and disconnected parts
  on a background snapshot. The offline catalog also reports ground offset
  and triangle budget. These checks do not repair geometry.
- [x] The offline builder exports direction and pose atlases. Large scenes
  already benefit from incremental meshing and shared cell storage.

## 1. Parametric library

- [x] Interactive preview for the two bundled Rhai models (2026-12-14).
  **Customize parameters** on a parametric card draws the Script panel's
  widgets over a temporary document; a worker regenerates and renders each
  change after a 0.35 s pause, drops results for outdated values and keeps
  the last valid preview on error. Open copy and Insert voxels use the
  model for the current values (the preview's bytes, or a fresh run of the
  same settings). Tests: `variation_*` in src/state/library. Limitation: a
  running preview is not interrupted, it finishes and is discarded.
- [x] Random seed, templates, favorites and filters (2026-12-14). **Random
  seed** shows only for an integer `seed` parameter and draws inside its
  range. **Save to My models** stores the variation; scripted files in My
  models (never chosen folders or catalogs) are templates that rerun their
  first scripted object. Favorites are stored in `favorites.json`;
  **Favorites** and **Parametric** filter the list. Names differing only in
  case are refused. Tests cover search, duplicate names, missing files,
  reopening a saved variation and the seed range. Limitation: a file is
  marked parametric by its `MVSC` chunk without parsing it; a false match
  only shows an error when customized.
- [x] Collection of trees, rocks and buildings (2026-12-14). The bundled
  Clustered Tree, Faceted Boulder, Gabled Cottage and Plank Dock example
  scripts are now parametric starters; existing starter names and VOX files
  are unchanged. A test reruns each with fixed settings and checks that
  another seed (width for the seedless cottage) changes over 5% of cells.
  It found that solid `voxelize` coloured inside cells in hash order;
  fixed in src/import/mod.rs with a regression test in tests/import.rs.

Entry points are src/state/library/mod.rs, src/state/library/panel.rs,
src/script.rs and [the scripting guide](scripting.md). Use Rhai for logic,
JSON and YAML for declarative operations and JSON for MCP. Preserve the
external catalog trust boundary. Browsing a folder must never execute
commands or scripts supplied by that folder.

## 2. Model quality

- [x] Selectable findings (2026-12-15). `src/state/check.rs` checks every
  object on a worker (26-neighbour `components`, keep largest) and lists
  empty, hidden (not checked) and disconnected objects. A finding selects
  the object in Model mode, picks the voxels outside the largest part as
  the Marquee highlight and frames them, without touching the palette or
  Undo. The library's Check current and the Inspector's Model check share
  it. Findings go stale when an object is added, removed, renamed, shown,
  hidden or edited (shared cell storage, so Undo makes them current
  again). tools/asset_library.py also counts with connectivity 26.
  Tests: tests/model_check.rs.
- [x] Cavities, symmetry and classification (2026-12-15). `cavities`
  floods empty cells from outside the padded box through faces, two bits a
  cell, refusing boxes past 2^27 cells; sealed regions under a quarter of
  the solid are pockets, larger ones hollow interiors. Openings make no
  finding. Parts of 8 or more voxels are separate details, smaller ones
  stray. `asymmetry` mirrors across the middle of a chosen axis. Selecting
  a pocket picks its walls. Fixtures are built in tests/model_check.rs
  (hollow box, cup, bubbles, diagonal gap, sparse pair).
- [x] Repairs with preview (2026-12-15). A finding offers Remove stray
  voxels (parts under 8 voxels, via `components` RemoveSmall), Keep largest
  part and Fill pockets (majority wall slot). Preview picks the cells and
  shows the count; Apply runs in `Session::transaction`, one undo step,
  rolled back on error; Cancel and a stale scene leave the model as it was.
  Limitation: the model check is editor-only, not an MCP or Rhai tool; the
  same removals exist there as `components`.

Reuse src/tools/components.rs and the edit panel. Keep the editor and
tools/asset_library.py consistent where they measure the same property.

## 3. Non-destructive modifiers

- [x] Prototype stack (2026-12-15). `src/state/modifiers.rs`: a
  `Volume::modifiers` stack keeps an immutable source `Cells`, ordered
  Mirror and Recolor modifiers with enable switches, and re-evaluates from
  the source on each change in one transaction. Off returns the source's
  own storage; reordering two Recolors changes the result
  (tests/modifiers.rs). Hand edits are detected by shared storage and
  block the stack until Bake or Remove. Inspector section:
  src/panels/modifier_stack.rs; guide: [modifiers](modifiers.md).
- [x] Persistence and interactions (2026-12-15). The `MVMD` chunk
  (src/state/vox/modifiers.rs) stores each stack by object name with its
  source and the local minimum, so the XYZI rebase shifts the source and
  planes; save, reopen and recovery (same writer) keep it, and saving again
  is a fixpoint. Other readers skip the chunk and export uses the result. A
  file whose voxels differ from its stack opens with the stack waiting.
  Script runs rebase the stack (their cells become the source) before the
  run's recorded calls replay. Hand edits block the stack until Bake
  (`clear_modifiers` keep result) or Remove (keep source). MCP and Rhai
  `set_modifiers`, `clear_modifiers`, `get_modifiers` share one shape;
  tests/asset_library.py builds the same model from a JSON and a YAML
  recipe layer. Tests: tests/modifiers_tool.rs.
- [x] Array, Bevel, Noise and Smooth (2026-12-15). Bevel and Smooth call
  the `smooth` filter (Bevel: removeAt 12, nothing filled), Noise the
  `deform` displace with two octaves, so the tools and modifiers agree; MVMD
  kinds 2 to 5, the `set_modifiers` item fields, the panel rows. Tests in
  tests/modifiers.rs and tests/modifiers_tool.rs: same seed same voxels,
  only input slots in the result, an array leaving the world refused and
  rolled back, out-of-range settings refused, Undo, file and `get` round
  trips of every kind.

## 4. Sprite Studio

- [x] Sprite Studio in the editor (2026-12-15). File > Sprite Studio
  (src/panels/sprite_studio.rs) over src/sprites.rs: 4, 8 or 16
  directions, the current pose, the rest pose and clips sampled at an fps
  (`clip_pose` slerps keys into the preview pose; translation keys are not
  drawn). One fixed orthographic camera (`preview::Fixed`) for every frame:
  one scale (fitted or fixed) and one pivot, the footprint's middle on the
  lowest voxel. Light (viewport or a preset), transparency, frame size,
  padding, supersampling. A change rebuilds on a worker after 0.3 s; a newer
  change or Cancel stops it and keeps the last sheet. MCP `export_sprites`
  writes the same sheet. Tests: tests/sprites.rs, tests/sprite_studio.rs;
  guide: [sprites](sprites.md).
- [x] PNG sheets and frame metadata (2026-12-15). `Sheet::write` writes the
  PNG and its metadata, JSON or none (`metadataFormat`), through
  temporary files with rollback. tests/sprites_godot.py
  imports a rigged sheet (rest row and an 8 fps clip, 4 directions) into a
  headless Godot project and checks the imported texture's size and alpha,
  Sprite2D grid order against the metadata, the documented pivot offset,
  the same lowest row per direction, and the clip tags' play length; it
  passes on Godot 4.5.1 and 4.8. Not verified in Unity: no Unity editor on
  this machine. docs/sprites.md gives the Unity grid slice and pivot.

## 5. Large scenes

- [x] Scene baselines (2026-12-15). tools/scene_benchmark.py runs the
  ignored `scene_benchmark` test per scene in a fresh process (dense 128³,
  250,000 sparse cells, 512 objects, a 2,000-stamp stroke) and reports save,
  load, full mesh, preview, frame (edit plus chunk sync) p50/p95/max, Undo,
  Redo and peak memory with the machine's details; results in
  [editor-benchmark](editor-benchmark.md#scene-baselines). Mobile not
  measured: no device attached. Main finding: a one-cell edit in a 2M-cell
  object costs about 55 ms of chunk sync.
- [x] Profiled chunk updates (2026-12-15). The baseline showed every edit
  rehashing every chunk of its object (55 ms per frame at 2M cells).
  `Cells` now logs the cells each in-place edit changes (`Cells::trace`,
  a new id when changed through the map or past 65,536 cells), and
  `gpu::ChunkIndex` keeps each object's chunk lists and hashes, rehashing
  only logged chunks. Frame p50 fell to 11.6 ms (dense), 1.1 (sparse), 1.6
  (512 objects), 2.9 per stroke stamp; Undo to 8.7 ms dense. Geometry and
  hashes match a fresh build after every kind of change
  (tests/gpu_chunks.rs); peak memory rose about 28 MiB at 2M cells.
  Cancellation and rapid edits: the Sprite Studio's cancel tests and the
  2,000-stamp stroke. Not done: low-memory recovery was not exercised (no
  way to constrain memory in the test harness). Follow-up the same day:
  chunk hashes cover the cells past their faces and only changed chunks
  rebuild, so a dense frame takes 2.6 ms and Undo 0.5 ms; 1.9 ms of the
  frame is the copy of the shared map on the first write after a
  checkpoint, left as is (docs/editor-benchmark.md).

## 6. Architecture

- [x] Extracted shared operations as features needed them (2026-12-15).
  The catalog's sprite sheets (`tools/asset_library.py`) were a second
  implementation drawn frame by frame through `preview` and pasted in
  Python; they now come from `export_sprites`, the Sprite Studio's code,
  whose `rows` gained explicit pose maps (`{"pose": {bone: rotation}}`) for
  the recipe's poses. Every tool already runs through one `remote::apply`
  with one argument check (`ops::check_arguments`) for MCP, the control
  port, `froxel run`, Rhai, and the panels' `op_call`; document mutation,
  validation, and Undo (`Session::transaction`, the `Cells` journal) stay
  in `state/` and `remote/`, apart from `panels/` and `gpu.rs`.
- [x] Added a regression test that runs one operation through each
  interface: `one_generate_builds_the_same_cells_through_every_interface`
  (tests/ops.rs) builds the same tree through MCP, `froxel run`, Rhai,
  and the Generator panel's call and compares cells. Rhai and MCP parity
  per tool stays in tests/script.rs; the bridge in
  tests/bridge_protocol.py and bridge_live.py; schemas, help, and docs in
  `every_tool_is_described_wherever_the_parity_rule_asks`. A visual node
  editor remains a future idea outside this plan.

## Verification

Run from the Froxel repository. The Python suite needs Pillow for full
coverage and Node for the catalog export round trip.

```sh
cargo fmt --check
cargo test --locked --bin froxel library
cargo test --locked --bin froxel
cargo build --locked --release --bin froxel
python3 tests/asset_library.py
git diff --check
```

Use .venv/bin/python when the packages are installed there. Run socket
tests in an environment allowing local listeners. Record any skipped
tests. Check narrow phone and desktop layouts, save and reopen an edited
copy, and verify that errors leave the source untouched. Record measured
results and remaining limitations before marking each item complete.

Final pass, 2026-12-15, at ce9bb5b (Apple M4): `cargo fmt --check` and
`git diff --check` clean; `cargo test --locked --bin froxel`, socket tests
included, 949 passed and 3 ignored; release build; tests/asset_library.py
(9), bridge_protocol.py, bridge_live.py, mcp_reload.py, and
sprites_godot.py on Godot 4.5.1 passed. tests/panels.rs checks the narrow
desktop layouts; no phone was attached. `froxel run fill_box --out` on a
copy of the frog left the source byte for byte, `froxel voxrt` passed on
the edited copy, and a refused argument wrote no output. Not covered:
Unity, phones, and low-memory recovery.
