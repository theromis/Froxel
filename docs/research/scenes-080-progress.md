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

## Window: the Objects tree (2026-12-16)

- `Session::object_tree` (`src/state/hierarchy.rs`): objects in tree order
  with their depth, roots in object order, each child right under its
  parent; an object on a cycle a damaged file carries is listed as a root,
  so no object disappears from the list.
- The Objects tree (`src/panels/outliner.rs`) indents children. A row drags
  (egui drag and drop, payload `ObjectDrag`): dropped on another row it
  parents the dragged object there, dropped in the space under the rows it
  unparents; the row under the pointer is outlined while dragging. The row
  menu gains **Unparent**. All go through `set_parent` (one undo step, the
  refusals shown in the status line). Two new strings in all 22 catalogs.
- Docs: `docs/scenes.md`, the window table of `docs/mcp.md`, `CHANGELOG.md`.

Test: `the_object_tree_lists_children_under_their_parents`
(`tests/hierarchy.rs`). Full suite 1080 passed, 0 failed, 5 ignored
(`target/vision-integrated`, the `froxel` crate built without debug info to
fit the disk); `cargo fmt --check` clean. The drag itself was not checked
by hand in the window.

## Milestone 5 — scattering and the object brush (2026-12-16)

- **Scale in links.** `Link.scale` (1..=8): each template cell is shown as
  a block, `rot * (scale * cell + d) + offset`; an edit anywhere in a block
  maps back by floor division and writes that template cell (a removal in a
  block removes the cell). `PoseKey` includes the scale, so copies in one
  pose and scale still share one map. `MVLK` version 2 adds a scale byte per
  instance and is written only when a copy is scaled; an unscaled scene
  stays version 1 byte for byte, and `CHUNK_VERSIONS` reads up to 2.
- **Scatter** (`src/state/scatter.rs`). `ScatterSpec` (count, world box,
  spacing, scale and rotation bounds, seed); `scatter_plan` draws the same
  numbers for every candidate (SplitMix64), so a seed's sequence does not
  depend on which candidates were kept, and keeps spacing from standing
  instances of the template; `scatter_instances` places the plan as one
  undo step (`place_planned`, one map per turn and scale). A copy's base,
  the middle of its footprint at its lowest cell, lands on its point.
  `instance_object` now shares `check_linkable`, `ensure_template`, and
  `fresh_instance_names` with it.
- **Object brush.** `brush_press`, `brush_drag`, `brush_release`,
  `brush_cancel`, `Grab::ObjectBrush`: Object mode drags with Brush on plan
  a copy where the ray meets the source's base plane, at least Spacing (and
  one cell) from every kept base; turn and scale come from
  `brush_pose(seed, k)`. The stroke's boxes are drawn by
  `paint_scatter_preview` (`viewport.rs`) and placed on release as one undo
  step; a second finger cancels it.
- **MCP / CLI / Rhai / window.** `scatter_instances` (`remote/links.rs`,
  `ops`, `schema`, with `previewOnly`); replies now carry each instance's
  `scale`. Rhai `scatter_instances(#{...})` and `scatter_instances()`,
  recorded and replayed on the object being written. Inspector section
  Scatter copies (`panels/instances.rs`): Brush, Count, Reach, Spacing,
  Seed and its dice, Scale and Rotation bounds, Preview with the planned
  count, Scatter. Thirteen new strings in all 22 catalogs.
- **Docs.** `docs/scenes.md` (Scattering), `docs/mcp.md`,
  `docs/scripting.md`, the skill, `CHANGELOG.md`, the plan.

Tests (`tests/scatter.rs`, 10): a seed's placement is the same and inside
its bounds, spacing held, turns and scales vary; one undo step of linked
copies on their points; a second scatter keeps spacing from the first and
records no step when empty; an edit reaches scaled and turned copies (a
template cell as a 2×2×2 block, a painted block cell back to one template
cell); scaled copies reopen linked with a byte-identical second save, and
`MVLK` stays version 1 without them; bad specs refused; MCP with
`previewOnly` and bad arguments; a script scattering once and rerunning
without new copies, reproducible in a fresh document; the panel's preview
boxes equal the placed copies' boxes; a brush stroke paints spaced copies
in one step, the same stroke and seed repeat it, a stroke over standing
copies adds none, and a cancelled stroke places nothing.

Results: full suite 1090 passed, 0 failed, 5 ignored; `cargo fmt --check`
clean.

Limits: the brush paints on the source's base plane, not on other objects'
surfaces; the scatter box is flat or a slab (no terrain following yet);
scaled copies' blocks take the whole template cell on a partial edit; the
brush and preview were not checked by hand in the window.

## Milestone 6 — terrain prototype (2026-12-16)

- **Generator** (`src/tools/terrain.rs`): `TerrainSpec` (kind hills or
  island, origin, size up to 256 × 256, height up to 128, feature,
  roughness, seed, water level, depth, and the ground, soil, sand, rock,
  water, and road slots, roads and their width). Heights are four octaves
  of seeded value noise; an island multiplies in a radial fall-off with a
  noisy coast. Roads take, within half their width, the height along the
  line between their points' natural heights (never below the water), and
  blend over two cells beside them. Cells already in the box are cleared
  first, so a rerun replaces the ground. At most 2 000 000 cells.
- **MCP / CLI / Rhai / window.** `terrain` (`remote/shapes.rs`
  `terrain_spec`, `ops`, `schema` with panel labels), Rhai `terrain(#{...})`
  and `terrain()` on the same parser and generator, and the Inspector's
  Terrain section (`panels/terrain.rs`) over the tool's `op_args`, with a
  roads text box (`state/edit.rs` `parse_roads`) and Build terrain
  (`terrain_from_panel`). Thirty-one strings in all 22 catalogs (drafted
  translations; "Feature" in particular would gain from native review).
- **Docs.** `docs/scenes.md` (Terrain), `docs/mcp.md`,
  `docs/scripting.md`, the skill, `CHANGELOG.md`, the plan.

Tests (`tests/terrain.rs`, 6): the same arguments give the same ground and
another seed other ground; an island has a sea-floor rim, water on every
low column up to the level, sand, rock, and soil; a road is level across,
steps at most one cell per column along, and smoother than the bare row;
building again replaces the box in one undo step and refuses bad
arguments; a script builds the same cells as MCP; the panel's roads parse
and Build terrain writes road cells. Full suite 1096 passed, 0 failed, 5
ignored; `cargo fmt --check` clean.

Limits: columns are solid stacks (no caves, overhangs, or road bridges);
scattering and the object brush still place on a plane, not on the
terrain's surface; not checked by hand in the window.

## Milestone 7 — scene measurements and a faster export (2026-12-16)

The scene benchmark (`tests/scene_benchmark.rs`, `tools/scene_benchmark.py`)
gained the **level** scene (a 128 × 128 island with water, sand, rock, and a
road, plus 1,000 linked trees) and, for every scene, the glTF export time,
size, and triangles, and the level's forest edit. Numbers:
`docs/editor-benchmark.md` (Scenes and export, 2026-12-16).

The first run found the export the slowest step of a level: 3.3 s for
112,000 triangles. `split_junctions` rebuilt the hash of every corner of
the scene on every pass. It now keeps the corner index, re-examines only the
pieces of split quads and the quads whose edge lines gained corners (the
corner sets only grow, so the others cannot split), and hashes line keys
with a multiply-and-rotate hash; `export_with` also counts the written
file's triangles instead of building the rigid mesh twice. The level's
export went from 3,285 to 296 ms with the same triangles and bytes; the
512-object scene from 634 to 273 ms, dense from 1,642 to 783 ms.
`indexed_junction_split_matches_the_plane_scan` still compares the split
with the reference piece for piece, and the full suite passes.

The 78 ms chunk sync after a forest edit turned out to be the chunk index
reading every place of each small tree's face layer and chunk by map lookup;
small objects now filter their own cells, and one sync meshes each chunk
shape once and moves copies (`ShapedMeshes`). Forest sync 78 → 3.9 ms, the
level's full mesh 94 → 21 ms, the 512 objects' 38 → 15 ms
(`copies_in_different_places_share_chunk_shapes`).

## Viewport instancing and Godot (2026-12-17)

The viewport retains vertex and index buffers by chunk and shape across
syncs. Translations use one packed instance buffer. A skinned pose keeps
its baked transform in the key. The CPU benchmark still measures the
earlier per-object algorithm. Use `viewport_instances_on_device` for the
actual renderer (see [progress](../progress.md)).

| Scene | Visible chunk instances | Indexed draws | Cold sync |
| --- | ---: | ---: | ---: |
| 1,024 copies of a three-chunk object | 3,072 | 3 | 1.40 ms |
| Island with 1,000 trees | 4,075 | 79 | 21.39 ms |

The old path submitted one draw per visible chunk. The island took
0.85 ms to sync again without edits. These are single host-side sync
measurements in the optimized test profile, excluding GPU execution,
strands, grid and overlays. They do not measure FPS. The device test
also reads pixels from two separately placed copies and checks hiding,
moving, editing and removing copies.

Godot 4.8 passed the saved linked corridor test with triangle collisions
([acceptance check](../development-plan.md)). No manual offsets were needed.

## Scatter and brush on a surface (2026-12-17)

`scatter_instances` takes `surface` (an object index or name) and
`avoidSlots`: each base point drops to one cell above the top of that
object's column (`Session::surface_columns`, built once per scatter or
stroke), a point over no cell or over an avoided slot is skipped, and the
box's Z bounds are ignored. The object brush marches the pointer ray a
quarter cell at a time through the surface's column box and stands the copy
on the first column whose top it reaches. The Scatter copies section gains
**On** (Plane or another object) and **Avoid**; MCP, Rhai (the same schema
options), docs, the skill, and four strings in all 22 catalogs. Tests:
`copies_stand_on_a_surface_and_avoid_its_slots` and
`the_brush_and_mcp_stand_copies_on_a_surface` in `tests/scatter.rs`.

## Levels of detail (2026-12-17)

`export_mesh` and `export_models` take `lod` (2, 4, or 8) and `lodFill`
(`src/export/lod.rs`): the document is copied through its own `.vox` bytes,
each object's world cells are put on the coarse grid (a block filled when at
least `lodFill` of its cells are, in the most common slot of its exposed
cells), exported with the same options, and the glb's roots go under one
node scaled by the factor. The reply compares the level with the full
model: cells and the silhouette overlap from the top, front, and side. The
Export section gains LOD and LOD fill; File > Export Mesh and Export models
use them. The fill default, 0.125, was measured over the library against
0, 0.25, and 0.5 ([levels-of-detail.md](../levels-of-detail.md)). Not with
bake, bevel, or gameView; strands and skin are baked into the level's
cells, and a rig's joints and clip offsets shrink with its parts
(2026-12-17). Tests: `tests/lod.rs` (3,
plus the ignored `lod_table`).

## Island Hamlet (2026-12-17)

The library gains a third kind of bundled source besides `.vox` bytes, layer
recipes, and Rhai scripts: a scene recipe (`Source::Scene`), MCP tool calls
in order through `remote::apply`. Only the tools that build a document run
(`SCENE_TOOLS`: no file writes), and a `set_script` source `@Name` is the
bundled script of that library model, so the cottage stays a parametric
script. **Island Hamlet** is the first: `terrain` island with a road, a
pine (`generate` conifer, its trunk tip recoloured as needles) scattered in
three boxes round a clearing, and the cottage at the road's end, both
standing on the terrain off sand, water, and road. Test:
`the_island_hamlet_scene_stands_linked_copies_on_its_terrain` checks every
copy is linked and stands one cell over the terrain top under its base.

## Window checks (2026-12-17)

The window's own input is now under test, not only the session calls behind
it. `tests/panels.rs` lays out the whole window (`panels::desktop`) and sends
egui pointer events: `drag_in_window` drags a row of the Objects tree onto
another (reparent, one undo step), below the rows (unparent), and onto
itself (no change); `click_button` finds a button by its AccessKit label and
clicks it, in a window tall enough to show the whole Inspector: Terrain's
Build terrain, Linked instance's Place linked copy, Select instances, and
Make independent, Hierarchy's Group selection, Snap to grid, and Ungroup,
and Scatter copies' Preview, Scatter, and Brush. `tests/scatter.rs` paints a
brush stroke through `Session::pointer`, the call the viewport makes each
frame, and checks Render mode refuses it. The Island Hamlet recipe also ran
in a live window over the control port (`ui_inspect`, `ui_click`,
`screenshot`).

## Remaining work and next steps

1. Library: more props as levels need them.
2. A look by eye at the window on a real display: the tests check what the
   controls do, not how they read.
