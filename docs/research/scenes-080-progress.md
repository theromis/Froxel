# Scene editor 0.8.0 — progress log

The 0.8.0 milestone of [the development plan](../development-plan.md#080--build-scenes-from-reusable-models):
linked instances, hierarchy and snapping, library environments, and
large-scene performance. Newest milestone last. The user-facing behaviour is
in [Scenes](../scenes.md).

This work was done in an isolated worktree beside the Vision Pro track. It
leaves `visionos/`, `src/tabletop`, `src/state/tabletop.rs`, and the
tabletop tests untouched; the tabletop tests ran in every full suite below
and pass.

## Milestone 1 — linked instances (2026-12-16)

A vertical slice through state, file, MCP, Rhai, CLI, window, locales, and
docs.

- **Model.** `Volume.link: Option<links::Link>` (`src/state/links.rs`).
  A link holds an `Arc<Template>` (stable id `tpl-` + 16 hex digits, name,
  cells in template space), the instance's turn (`rot`, a signed
  permutation), `offset`, and a sorted recolor list. The object's `cells`
  stay the template drawn in that pose, so the mesh, tracer, picking,
  export, recovery, and the tabletop see ordinary voxels and needed no
  change. The template lives only in the links, so undo, redo, the
  unsaved-changes check, and recovery copy it with the objects; no new
  session or snapshot field.
- **Propagation.** `Session::commit` calls `sync_links` before it records
  the undo step: an instance whose cells differ from its materialization has
  its difference mapped back to template space (inverse turn, inverse
  recolor), the template is rebuilt, and every instance is drawn again,
  sharing one `Cells` map per pose. Untouched objects are skipped by storage
  identity, or by the deferred checkpoint's journal for large objects
  (`Cells::unwritten_since_checkpoint`).
- **Local transforms.** Object mode rotate and flip
  (`transform_object`) update the instance's pose (`Session::turn_link`), so
  the template stays. The pose is derived from the map itself, not from the
  axis matrix, so rotate and flip cannot disagree with it.
- **Overrides.** Recolor per instance; an edit painted with an override's
  colour goes back as the template slot. The template name is shared.
- **Make independent.** Drops the link, keeps the voxels.
- **Restrictions.** No modifier stack on a linked object, either way
  round. Strands, skins, scripts, and bones stay per object; copies do not
  take the script.
- **File.** `MVLK` v1 (`src/state/vox/links.rs`): templates, then per
  instance its transform node, name, template id, turn, offset, saved local
  minimum, recolor. Every instance is still a model with its own voxels.
  `writes_model`, `model_box`, and `pack_model` keep an instance whose
  template is empty. Opening: links are checked against the voxels; a
  mismatch (edited elsewhere) opens independent with a warning; a missing
  template is rebuilt from the instance with a warning. `CHUNK_VERSIONS`
  lists `MVLK`, so an older build skips a newer chunk with a warning.
- **MCP / CLI.** `instance_object`, `set_instance`, `make_independent`,
  `list_templates` (`src/remote/links.rs`, `ops`, `schema`);
  `inspect_document` names each object's template. `froxel run` gets them
  from the registry.
- **Rhai.** `instance_object`, `set_instance`, `make_independent`
  (`src/script/document.rs`), recorded and replayed on the object being
  written; `list_templates` is in `NOT_IN_SCRIPTING` (a read of the open
  document, as `get_modifiers`).
- **Window.** Inspector section Linked instance
  (`src/panels/instances.rs`): Place linked copy, Template name, Instances
  count, Recolor rows, Select instances, Make independent. Eleven new
  strings, translated in all 22 catalogs.
- **Docs.** `docs/scenes.md` (new), `docs/mcp.md` (tools and the window
  table), `docs/scripting.md`, `skills/froxel/SKILL.md`, `CHANGELOG.md`.

Tests (`tests/links.rs`, 12): one edit across a forest and its single undo
and redo step, removal propagation, a turned instance's edits in template
space, recolor overrides and template rename, bad arguments refused without
a change, make independent and its undo, refusal with modifier stacks, an
offline reopen with turn and recolor and a byte-identical second save, a
reader without Froxel chunks seeing every placement, a missing template
rebuilt, an instance edited elsewhere opening independent, an emptied
template keeping its instances in the file, a script placing instances and
its rerun growing the forest in one undo step, `inspect_document`.
`tests/vox_round_trip.rs` `a_current_project_survives_save_reopen_and_recovery`
now holds a linked forest (one turned, one recolored) through save over a
loaded graph, reopen, second save, and a recovery copy.

Results: `cargo test --offline --bin froxel -- --skip ping_round_trips`
(target `target/vision-integrated`) passed 1060 tests, 5 ignored, before
the round-trip addition; the targeted run afterwards passed 29 of 29
(`vox_round_trip`, `links`, `recovery`). `cargo clippy --all-targets`
reports nothing in the new code; it stops on existing
`clippy::not_unsafe_ptr_arg_deref` errors in `src/tabletop/ffi.rs`, which
this track must not edit (left for the tabletop track).

See the integration audit below for the follow-up on live strokes, template names and Clippy.

## Milestone 2 — hierarchy, groups, and snapping (2026-12-16)

- **Model.** `Volume.parent: Option<String>`, the parent's name, as markers
  name their object (`src/state/hierarchy.rs`). Positions stay world cells,
  so parenting, unparenting, grouping, and ungrouping never move anything;
  the world transform is kept by construction rather than recomputed.
  `parent_indices` resolves names once per call; `descendants` is safe on a
  cycle a damaged file may carry.
- **Following.** `set_object` (position), Object mode drags
  (`state/drag.rs`), turns and flips (`transform_object`, linked instances
  included), and snaps take every descendant along. Renaming a parent
  renames its children's link; removing one hands its children to its own
  parent.
- **Refusals.** Self-parenting, a parent inside the child (a cycle), and a
  name two objects share.
- **Groups.** `group_objects` adds an object without voxels at the lowest
  corner of the members' cells, keeps a member under another member, and
  takes the members' common parent (nesting). `ungroup` hands the children
  up and removes the group when it holds nothing. Both are one undo step
  (`Session::transaction`).
- **Snapping.** `snap_to_grid` (lowest occupied corner to the nearest
  multiple, 1..=256) and `snap_connector` (one connector marker onto
  another object's, rounded to cells, with `opposed`).
- **File.** `MVHR` v1 (`src/state/vox/hierarchy.rs`): per child its
  transform node and name, and its parent's node and name. A parent without
  voxels is written as a one-cell empty model (`write.rs` `with_box`), so
  its node and position survive other readers. A missing parent or a cycle
  in a file opens with a warning and that link dropped. `CHUNK_VERSIONS`
  lists `MVHR`. The save reply's `objects` count now matches what is
  written (`Session::saved_models`: links, stacks, and kept parents too).
- **MCP / CLI.** `set_parent`, `group_objects`, `ungroup`, `snap_object`
  (`src/remote/hierarchy.rs`); `inspect_document` names each object's
  parent.
- **Rhai.** The same four, recorded and replayed after the run on the
  object being written (a connector snap moves the connector's own object).
- **Window.** Inspector section Hierarchy (`src/panels/hierarchy.rs`):
  Parent combo (None or any object not below this one), Children count,
  Group selection, Ungroup, Grid and Snap to grid, Connector, the target
  connector, Meet. Twelve new strings in all 22 catalogs.
- **Docs.** `docs/scenes.md` (Hierarchy and groups, Snapping, Files),
  `docs/mcp.md`, `docs/scripting.md`, the skill, `CHANGELOG.md`, the plan.

Tests (`tests/hierarchy.rs`, 11): parenting keeps every world cell and
refuses cycles and self-parenting, with undo; a shared name refused; a
parent's move takes children and grandchildren in one undo step and a
child's move leaves the parent; rename and removal keep the chain; group and
ungroup as single undo steps, with a group move; nested groups; grid snap of
a tree; connector snap of a tree; the `.vox` round trip of parents and an
empty group (fixpoint, no warnings, model count); the four MCP tools and
`inspect_document`; a script that parents and connector-snaps the object it
writes, its rerun, and its undo.

Results: full suite (`target/vision-integrated`) 1071 passed, 0 failed, 5
ignored; `cargo fmt --check` clean. `cargo clippy` could not run this time:
the clippy driver's rustc differs from the cached dependencies' compiler,
and a full rebuild was not started with about 1 GiB of disk free.

Limits: a parent is found by name, so two objects sharing the parent's name
cannot be a parent (refused, with a message); the window's Objects tree
still lists objects flat (the Hierarchy section shows the parent and the
child count); rotating a parent turns the children about the selection's
pivot as one group, but scaling is not a parent operation; not checked by
hand in the window.

## Milestone 3 — library scene kit (2026-12-16, started)

- **Pine Grove** (`tests/fixtures/examples/pine_grove.rhai`), a small
  environment: the script's object is one pine (trunk, drooping tiers,
  noise-shaded needles), and the first run places `trees` linked copies by
  rejection sampling inside `area`, each trunk at least `spacing` from the
  others. Placement is reproducible from `seed`; a rerun reshapes every
  tree in place and places none. Parameters: height, tiers, spread, trees,
  area, spacing, seed, each with a declared range.
- **Rhai `instance_count()`** (`src/script/document.rs`, `DocView.templates`):
  how many objects shared the host's template when the run started; the
  rerun guard the grove uses. Documented in `docs/scripting.md` and the
  skill.
- **Library.** Pine Grove, Sedge Tuft, Fallen Tree, Speckled Pebble, and
  Fluted Column join the built-in parametric starters
  (`src/state/library/mod.rs`, `tagged`), searchable by `vegetation`,
  `building`, `prop`, and their own words. The library renders their
  preview cards (`library_starters_render_and_fit_phone_and_desktop` renders
  every starter).
- **Tests.** `the_pine_grove_is_one_template_placed_from_its_seed` (seven
  linked trees, spacing held, same seed same grove, another seed another,
  rerun reshapes all and places none); `the_scene_kit_is_searchable_by_kind`;
  the new starters in `collection_starters_are_deterministic_and_vary_usefully`.

Fluted Column now caps dense grooves to the shaft width. Pine Grove
reads the initial host position with `host_position()` so translated
groves retain the same offsets, including elevation. Sedge Tuft's seed
varies strands, not cells.

## Milestone 4 — large-scene performance (2026-12-16, first measurement)

`a_large_forest_shares_one_map_and_edits_in_one_step` (`tests/links.rs`):
1000 linked trees of 767 voxels each (767 000 shown voxels), optimized test
build on this machine while other builds ran:

| Step | Time |
| --- | --- |
| Place 999 linked copies (`instance_object`) | 34–43 ms |
| One voxel edit carried to all 1000 trees (commit) | 0.2–0.4 ms |
| Undo of that edit | < 5 µs |
| Save (`vox_bytes`, 3.2 MiB) | 22–32 ms |
| Open (`import_bytes`, links checked) | 112–185 ms |

Instances in one pose share one voxel map after placement and after an
edit. The measurement found that a reopened forest held 1000 separate maps;
`Session::share_instance_maps` (called by the loader) now shares them, and
the test asserts one map after reopening.

Not yet measured: mesh build and draw of 1000 objects in the window, the
tracer, glTF export of a large scene, and memory in bytes. Levels of detail
are not started.

## Integration audit

The shared tabletop catalog uses all 14 models. A live brush stroke
previews linked edits inside the same undo checkpoint. Cancel restores
the template and the copies. The template name is applied on focus loss.
Parents keep unique names, and ungrouping retains scripts, skins, bone
bindings and markers. The combined Clippy check uses the rustup toolchain
for both cargo and clippy-driver.

## Remaining work and next steps

1. Window: an indented Objects tree for the hierarchy, and drag-to-parent.
2. Object brush and seeded scattering of library models with bounds for
   spacing, scale, and rotation (the next plan item), reusing
   `instance_object` for linked placement.
3. Scene performance: mesh and draw timings for 1000+ objects, export
   size, memory; then levels of detail.
4. Library: more buildings and props, documentation preview images, and the
   acceptance exercise (a small playable location baked into Godot).
5. Check the Linked instance and Hierarchy sections by hand in the window.
