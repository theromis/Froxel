# Froxel development plan

The [editor feature checklist](editor-roadmap.md) and the
[stability audit](audit-2026-12-15.md) are complete. The following milestones
are proposals. Version numbers and publication remain separate decisions.
The 0.7.0 release scope is recorded in [the changelog](../CHANGELOG.md). See [progress](progress.md) for verified work
since that release.

When asked to continue, read [CLAUDE.md](../CLAUDE.md), check the working
tree and start with the first open item in the requested milestone.
Reuse existing functionality. Record tests and remaining limitations beside
each completed item. Follow the project's MCP, Rhai, CLI and editor parity
rules. Commit verified steps on main. Push and release only on request.

## Stabilization follow-up after 0.7.0

- [x] Keep recovery copies for multiple documents. Give untitled documents
  distinct identities, bound disk use and expose the document name and time
  in the recovery picker. Test two unsaved documents across restarts, a
  deferred restore, a corrupt copy and a failed write. Verify that the
  other document and the last valid copy remain recoverable.
  - Done (2026-12-16, `src/state/recovery.rs`). A copy is named
    `recovery-<ns>-<id>-<name>.vox`: the id is an FNV-1a hash of a saved
    document's path, or a random number per untitled document, and a
    recovered document keeps its copy's id. A launch offers the newest
    intact copy (`MAIN` ends at the end of the file) of each document, up to
    `MAX_DOCUMENTS` (8) and `MAX_BYTES` (256 MiB, the newest always), and
    deletes the rest. The picker shows the name and the local time and age
    of each copy. After one is recovered, the others wait for the next
    launch. Copies named by 0.7.0 are each a document of their own.
  - Tests: `two_unsaved_documents_survive_restarts` (deferred choice,
    recovery of one, edit, crash, both offered again),
    `a_damaged_copy_leaves_the_last_valid_one_and_other_documents`,
    `recovery_restores_modifier_stacks_and_survives_failed_writes` (with
    another document's copy beside it), `a_launch_bounds_the_documents_and_disk_it_keeps`,
    `a_launch_offers_only_the_newest_copy_of_a_document`,
    `a_copy_from_an_earlier_version_is_still_offered`,
    `copy_names_and_times_read_back`.
  - Limits: a copy damaged inside its chunks passes the launch check and
    fails on **Recover** with the reader's error; it can then be deleted.
    The window holds one document, so the other copies are offered again
    only at the next launch. Two runs editing the same saved file share
    one identity and the newer copy wins. Without `localtime_r` (Windows)
    the time is shown in UTC. Not yet checked by hand on a phone.
- [x] Round-trip older VOX fixtures and current projects through save,
  reopen and recovery. Include rotated instances with empty modifier
  results, duplicate names, scripts, rigs and clips. Compare world geometry,
  palettes and editable sources after disabling modifiers.
  - Done (2026-12-16, `tests/vox_round_trip.rs`, included from
    `src/state/recovery.rs`). Each file is saved over itself, reopened,
    saved again (the bytes must repeat), and written as a recovery copy and
    restored; every step is compared with `round_trip_differences` (world
    cells, names, places, rotations, visibility, scripts, stacks, palette,
    materials, bones, clips, markers, node graph). Then every stack is
    cleared with its source kept, and the editable sources must agree.
  - `older_vox_fixtures_survive_save_reopen_and_recovery`: MagicaVoxel's
    own file, three Froxel files from before `MVOR` (`MVSC`, `MVMK`,
    `MATL`), the frog rig before `MVOR`, and both `MVMD` v1 fixtures.
  - `a_current_project_survives_save_reopen_and_recovery`: the frog with a
    clip, three objects named `twin` with stacks (one hidden), a scripted
    object with a stack, and MagicaVoxel's turned instance worn to one
    voxel under a bevel that leaves none.
  - Limits: a turn in Object mode is baked into the cells, so the only
    turned instances are those a file brings; the test takes one from
    `magicavoxel.vox`. Strands, skins and face UVs are covered by their own
    round-trip tests, not by this project.
- [x] Repeat the [editor benchmarks](editor-benchmark.md) on dense and
  sparse scenes. Record peak memory, first edit, undo, save and recovery
  latency against the previous build on the same hardware.
  - Done (2026-12-16): 0.7.0 (`c740dd5`) against `main` (`3e575b8`) on the
    M4 Mac and the moto g6, three alternating runs each under the build
    lock ([table](editor-benchmark.md#070-against-main-after-it-2026-12-16)).
    No regression; the phone's frame times are bimodal run to run in both
    builds. Not run on the iPhone.
- [ ] Test the latest build on iPhone, Android and desktop. Run catalog and
  layout checks for all 23 languages. Review long labels, missing glyphs
  and touch targets on real screens. Record untested devices and locales.
  - Partly done (2026-12-16, `main` at `9e7b3d5`). Catalog and layout
    checks: `tests/i18n.rs` (every string in every catalog, placeholders,
    glyphs in the fallback font) and `every_language_fits_the_inspector_and_a_small_window`
    pass for all 23 languages. Desktop (M4 Mac, 2560 x 1600): the window
    in each of the 23 languages, started with `FROXEL_LANG` and a
    temporary `HOME` and shot through the control port (`ui.screenshot`).
    Android (moto g6, release APK over 0.6.0, English): upgrade, the
    recovery list offering the 0.6.0 copy, deferring it, the main screen.
  - Fixed from that review: counts as labels (`Cells: {0}`, not
    "1 cells" or one plural form for every number, `60f00b2`); Greek
    capital headings without accents (`513fb9f`); the recovery list's age
    in hours and days and finger-sized buttons (`9e7b3d5`, checked on the
    phone again).
  - Not checked: the iPhone (not attached: `xcrun devicectl list devices`
    lists none), any tablet, Windows and Linux desktops, and the 22
    translations on a phone (the moto g6 runs in English; its system
    language was left alone). The desktop shots cover the default screen
    only: other tools, the Model Library, Sprite Studio, and dialogs were
    not looked at in every language.
  - Headless in every language (2026-12-17): the phone's screens (main,
    Object mode, the tool, colour, and scene sheets, and every tool's
    options sheet at 320 and 390 points), the Model Library (320, 1024,
    1280), and the Sprite Studio (1024, 1280) are drawn in all 23
    languages and fail on any text cut off by the window or its row
    (`every_language_fits_the_phone`, `every_language_fits_the_library`,
    `every_language_fits_the_studio`). They found the phone's Sculpt and
    Strand options cut off in 15 translations (rows of choices that did
    not wrap); fixed. The phone's file prompts and the recovery list (phone
    and desktop) are drawn in every language too
    (`every_language_fits_the_file_prompts`,
    `every_language_fits_the_recovery_list`) and fit. Desktop dialogs are
    the system's own (`rfd`), so they wrap their text; their texts were
    English (the save-before-closing question and its buttons, folder
    titles, file type names) and are now translated.
- [ ] Prepare release notes, screenshots and a platform checklist using
  [releasing.md](releasing.md). Check packaged add-ons and upgrade paths.
  Keep submission and publication separate from verification.
  - 0.8.0 prepared (2026-12-17): [release-0.8.0.md](release-0.8.0.md).
    GitHub check clean, privacy fixed, notes reviewed, F-Droid text, add-on
    checks, and both upgrade directions against a `v0.7.0` build. Open:
    the version change and the release run (the owner's go-ahead), store
    screenshots of the scene tools, and device runs.

## 0.8.0 — Build scenes from reusable models

- [x] Integrate the native [Vision Pro prototype](#apple-vision-pro--ship-froxel-on-visionos)
  into the same source tree and version checks as the desktop and mobile
  editors. Track the hardware and distribution milestones separately.

- [x] Expand the [Model Library](asset-library.md) with editable vegetation,
  buildings and props. Include preview images, reproducible seeds and
  parameter ranges. Start with one small environment for a game.
  - Started (2026-12-16): the scene kit in the built-in library, Pine Grove
    (a linked grove placed from a seed) plus four scripted vegetation,
    building, and prop starters, searchable by kind, with rendered preview
    cards.
  - Island Hamlet (2026-12-17): a whole small location, an island terrain
    with a road, a cottage, and 32 linked pines standing on the ground,
    built by a scene recipe of MCP tool calls, with a preview image in
    [scenes.md](scenes.md#library-scene-kit), and a sheet of every built-in
    model in [asset-library.md](asset-library.md); Stone Well, Oak Barrel,
    and Picket Fence as parametric building and prop starters.
  - Parameter ranges (2026-12-17): [asset-library.md](asset-library.md#parameters-of-the-built-in-models)
    lists every built-in model's parameters, defaults, and ranges, checked
    against the scripts by a test.
- [x] Add linked instances to the editor. Define template identity, local
  overrides, make-independent and missing-template behavior. Test editing
  one tree across a forest, undoing the change, and reopening offline.
  Preserve visible geometry for VOX readers without Froxel metadata.
  - Done (2026-12-16, `src/state/links.rs`, `src/state/vox/links.rs`,
    [scenes.md](scenes.md)). A template has a stable `tpl-` id; each
    instance keeps its position, Object mode turn or flip, and recolor; an
    edit to any instance reaches the template and every instance in the
    same undo step; `make_independent` keeps the voxels. `MVLK` adds the
    links beside every instance's own model; a mismatch opens independent
    and a missing template is rebuilt, both with a warning. MCP
    `instance_object`, `set_instance`, `make_independent`,
    `list_templates`, Rhai, and the Inspector's Linked instance section.
  - Tests: `tests/links.rs` and the linked forest in
    `a_current_project_survives_save_reopen_and_recovery`. Details and
    limits: [scenes-080-progress.md](research/scenes-080-progress.md).
- [x] Add hierarchy, grouping and snapping to grids and connectors.
  Reparenting must preserve the world transform. Reject cyclic references.
  - Done (2026-12-16, `src/state/hierarchy.rs`,
    `src/state/vox/hierarchy.rs`, [scenes.md](scenes.md)). Parents are
    named, positions stay world cells, so parenting never moves anything;
    moves, Object mode turns and flips, drags, and snaps take descendants
    along; cycles, self-parenting, and ambiguous names are refused. Groups
    are empty objects; `MVHR` saves the parents. MCP `set_parent`,
    `group_objects`, `ungroup`, `snap_object` (grid or connector), Rhai, and
    the Inspector's Hierarchy section.
  - Tests: `tests/hierarchy.rs` (11).
- [x] Add an object brush and seeded scattering with bounds for spacing,
  scale and rotation. Preview a stroke, undo it in one step and reproduce
  the same placement from its seed.
  - Done (2026-12-16, `src/state/scatter.rs`, [scenes.md](scenes.md)).
    `scatter_instances` draws base points in a world box from a seed, keeps
    a least spacing (also from standing instances), turns copies by quarter
    turns inside the rotation bounds, and scales them by whole numbers
    inside the scale bounds; scaled copies stay linked (`MVLK` version 2,
    written only when one is scaled). `previewOnly` and the panel's Preview
    show the plan first. The Scatter copies section's Brush paints linked
    copies along an Object mode stroke, drawn as boxes, placed as one undo
    step. MCP, Rhai, and the Inspector.
  - Tests: `tests/scatter.rs` (10).
- [x] Prototype terrain tools for islands, hills, roads and water. Measure
  scene performance before adding levels of detail for engine export.
  Compare silhouette, triangle count and memory at each level.
  - Terrain prototype done (2026-12-16, `src/tools/terrain.rs`,
    [scenes.md](scenes.md#terrain)): MCP and Rhai `terrain` and the
    Inspector's Terrain section build hills or an island with water, sand,
    rock, and roads, deterministic from a seed, replacing its box as one
    undo step. Tests: `tests/terrain.rs` (6). Open: performance
    measurements and levels of detail.
  - Levels of detail for engine export (2026-12-17,
    [levels-of-detail.md](levels-of-detail.md)): `export_mesh` `lod` and
    `lodFill`, compared by silhouette, triangles, and bytes over the
    library.
  - Scatter and the object brush stand copies on a terrain (2026-12-17):
    `scatter_instances` `surface` and `avoidSlots`, the panel's On and
    Avoid ([scenes.md](scenes.md#scattering)).

Godot acceptance check (2026-12-17, Godot 4.8): `tests/bridge_godot.py`
saves a floor and two linked walls, reopens the VOX through the bridge and
bakes a static scene with `--collision trimesh`. With the bridge stopped,
physics rays hit the floor at 0.25 m and both walls at 3.25 m. The corridor
is clear at 1 m. No manual corrections were needed. This tests the static
layout, not a player controller or animated collisions.

## 0.9.0 — Animation Studio

- [x] Extend the existing bones, poses and clips with a timeline, keyframe
  editing, interpolation curves and onion skinning. Test undo and playback
  across loop boundaries.
  - Timeline and playback (2026-12-17, `src/state/timeline.rs`): the Clips
    section draws the selected clip's key times with a playhead (click or
    drag), Play, Pause, and Loop; the viewport poses the clip at the
    playhead, wrapping at the end when looping. MCP and Rhai
    `pose_at_clip`. Tests: `tests/timeline.rs` (7).
  - Key editing (2026-12-17): pick a key mark, drag it to another time, or
    Delete key; MCP and Rhai `move_clip_key` and `remove_clip_key`. Tests:
    `tests/timeline.rs` (4 more) and the timeline drag in
    `tests/panels.rs`.
  - Interpolation curves (2026-12-17): Linear, Step, and Smooth per bone
    track, one sampler (`rig::sample_track`) for the preview and sprite
    sheets, and glTF `STEP` and `CUBICSPLINE` with the same tangents; MCP and
    Rhai `set_clip_interpolation`; `MVAN` version 4.
  - Onion skinning (2026-12-17): outlines of the moved parts and the
    skeleton at up to 4 keys before (red) and after (green) the playhead,
    in the edit viewport; the Clips section and MCP `set_view`. Tests:
    `tests/timeline.rs` (17 in all).
- [x] Add inverse kinematics, reusable motions, retargeting and a walk-cycle
  generator. Check foot placement on two characters of different sizes.
  - Inverse kinematics (2026-12-17): MCP and Rhai `solve_ik`, the Pose
    section's Reach (`state/ik.rs`): a two-bone chain by the law of cosines,
    longer ones by coordinate descent, a pole for the bend; tests in
    `tests/ik.rs` at two leg sizes and the window's Reach button.
  - Pose offsets (2026-12-17): a pose moves joints (`BonePose::offset`), so
    clips' translation keys are drawn and Key pose keys them.
  - Walk cycle (2026-12-17): MCP and Rhai `walk_cycle`, the Clips section's
    Walk cycle (`state/walk.rs`). Foot placement checked on two characters
    (legs of 8 and 30 cells) at every key and between keys
    (`tests/walk.rs`).
  - Reusable motions and retargeting (2026-12-17): MCP and Rhai
    `retarget_clip`, the Clips section's Import clips… (`state/retarget.rs`).
    A walk made on an 8-cell biped keeps a 30-cell biped's feet on the
    ground (`tests/retarget.rs`).
- [x] Extend [Sprite Studio](sprites.md) with character export presets and
  animated GIF, WebP and video previews. Keep PNG and JSON output compatible.
  Compare pivots, frame timing and direction order with an imported clip.
  - Character presets (2026-12-17): `rpg8`, `topdown4`, `isometric8`,
    `side2`, the studio's Preset… and `export_sprites` `preset`.
  - Animated previews (2026-12-17): GIF, WebP, APNG, MP4/WebM through
    ffmpeg (`sprite_anim.rs`, MCP `export_sprite_animation`, the studio's
    Export animation…). PNG and JSON output unchanged. A walk imported from
    a smaller rig keeps one pivot, 100 ms frames, and the direction order
    (`tests/sprite_anim.rs`).

Acceptance exercise: animate a character once and use the same loop in a
3D scene and a sprite sheet without hand-adjusting individual frames.

Checked (2026-12-17): `one_walk_drives_a_gltf_animation_and_a_sprite_sheet`
in `tests/sprite_anim.rs` makes one walk with `walk_cycle` and finds its keys
in the glb's cubic spline samplers and its poses and timing in the sheet.

## 1.0 — Game engine workflows

[Godot and Blender](bridges.md) already ship as add-ons. Keep both working.
Unity currently has a [sprite import workflow](sprites.md). The new deliverable
is a Unity Editor package using the existing Froxel Bridge protocol.

### Unity Froxel Bridge

Set aside (the user, 2026-12-17): no Unity work until it is asked for
again. The items stay as the plan for it.

- [ ] Choose supported Unity editor versions and a glTF importer. Document
  dependencies and licenses. Provide an installable Unity Package Manager
  package, a sample scene and setup instructions.
- [ ] Connect from an editor window using a trusted local session file.
  Follow the [protocol](bridges.md#protocol) for authentication, framing,
  request IDs and disconnects. Keep tokens out of logs and project files.
  Handle a busy server, expired session and editor reload cleanly.
- [ ] Show script parameters in the Inspector. Validate changes, debounce
  preview updates and retain the last successful preview on errors.
- [ ] Import meshes, palette materials, bones, clips and markers. Verify
  handedness, scale, pivots and animation timing with shared fixtures.
- [ ] Bake an independent prefab with optional colliders. Verify it works
  after closing Froxel and reopening Unity. A failed bake must preserve
  the last working prefab and its references.
- [ ] Run Unity Edit Mode tests and a sample project on each supported
  version. Check installation from a clean project, reconnect, parameter
  edits, offline playback and upgrade. Keep Unity verification separate
  from Godot tests. Add package validation to the release workflow.

### Shared workflows

- [x] Add opt-in refresh on save with conflict handling for local edits.
  Extend existing collision and batch export controls with reusable
  engine profiles, tilesets and mobile mesh budgets.
  - Refresh on save (2026-12-17): bridge `status` and `export`, the headless
    bridge reading its input again, Godot **Refresh On Save** and **On
    Conflict**, Blender **Refresh on save**; `tests/bridge_godot.py` and
    `tests/bridge_blender.py` save mid-session and check the merge. Unity
    items are set aside (the user, 2026-12-17).
  - Export profiles and mesh budgets (2026-12-17): `profile` and `budget` on
    `export_mesh` and `export_models`, the Export section's Profile and
    Budget ([export-profiles.md](export-profiles.md)).
  - Tilesets (2026-12-17): MCP `export_tileset`, Export tileset…, and the
    Godot add-on's `mesh_library.gd` (`tests/tileset.rs`,
    `tests/bridge_godot.py` builds a MeshLibrary with Godot 4.8).
- [x] Track source assets and generated files in a project view. Test moving
  a project between computers and rebuilding outputs from relative paths.
  - Projects (2026-12-17): `froxel-project.json`, MCP `project_status` and
    `build_project`, the Project section ([projects.md](projects.md));
    `tests/project.rs` moves a built project to another folder, checks it
    stays fresh by content hashes, and rebuilds it there.

## Apple Vision Pro — ship Froxel on visionOS

Distribution (the user, 2026-12-17): the visionOS app ships as a separate
App Store app with its own record and bundle id (`com.lonje.froxel.space`,
renamed from `com.lonje.froxel.tabletop` before any App ID existed), not as a platform of the Froxel record (`com.lonje.froxel`). It
has its own listing, ratings, and review. Its store name is Froxel Space,
the same as its `CFBundleDisplayName` (the user, 2026-12-17: not "VR",
which Apple asks visionOS apps not to use; the Xcode project and `src/tabletop`
keep the tabletop name). Its version stays Froxel's
(`tools/sync_versions.py`, `visionos/CLAUDE.md`). It is free. The iPad
Froxel stays available on Apple Vision Pro beside it, as the full editor in
a window.

The [native prototype](research/visionos-rust-progress.md) is part of
0.8.0 development. It uses the Rust editor in a mixed immersive space.
The simulator covers indirect gestures and synthetic hand joints. Real
table placement and direct hand input need a headset before choosing a
store release. The iPad compatibility window remains a separate baseline.

On 2026-12-16 the 0.7.0 iPad simulator build ran in a compatibility window
on visionOS 27.2. XCTest tapped the editor directly without the control port
or host pointer capture. Brush edits added three red voxels. Scene → Save
with the suggested name wrote Tree.vox (678 voxels). After terminating and
launching Froxel, Scene → Your files → Tree restored all three edits and
the same count. Selecting Line and a white palette swatch also worked.

For this simulator's 1194 × 834 window, XCTest taps at normalized offset
(0, 0) landed at the center. For top-left UI fractions (u, v), use
(u − 0.5, 0.5 − v) with the first window's coordinate(withNormalizedOffset:).
Scene was at (−0.476, 0.469). Recheck on other runtimes. Device Hub mouse
input, hardware gaze and pinch, and the store build remain unverified.

- [ ] Prototype a mixed immersive space. Place a voxel grid on a confirmed
  table, walk around it and edit the same object from multiple sides.
  Check the Rust targets, windowing, Metal renderer,
  file picker, app lifecycle and signing on both simulator and device.
  Record blockers and choose the distribution path. Track native support
  separately from availability as a compatible iPad app.
- [ ] Test gaze targeting and pinch selection with the system input model.
  Separate camera movement from painting. Support precise voxel selection,
  undo, text entry, accessible controls and keyboard and pointer input.
- [ ] Run a complete editing session on Apple Vision Pro. Open a library
  model, edit it, save and reopen VOX, export a mesh, suspend and recover.
  Measure sustained frame time, memory, heat and comfort on a dense scene.
  Verify that files round-trip with desktop and iPad.
- [ ] Verify hands-on editing on a physical headset. Add, remove and paint
  voxels, reposition the model without editing, interrupt tracking mid-stroke,
  undo and reopen the resulting VOX on desktop. Record targeting errors
  and comfort separately from simulator results.
- [ ] Add reproducible builds, regression checks and a device test checklist.
  Prepare localized App Store metadata, screenshots, privacy disclosures
  and release notes. Validate a signed build through TestFlight, address
  feedback, then submit for review and verify installation from the App
  Store on Apple Vision Pro. Obtain approval for each delivery and submission.
  - Done without a device (2026-12-17): `packaging/visionos/bundle.sh` and
    the release workflow's Apple Vision Pro job (stripped Release, privacy
    check, signing, `vision-store` upload, `asc_release.py --platform
    VISION_OS`); `tools/visionos_selftest.py` in a simulator of its own;
    the release-build checks in the [hardware checklist](research/visionos-rust-progress.md#hardware-checklist);
    the whole interface in 22 languages (`src/tabletop/shell.rs`); the
    listing in 22 App Store locales (`packaging/visionos/store/`); App
    Privacy is "no data collected". Open: the App ID, profile, and App
    Store Connect record (the user's go-ahead), screenshots from a device,
    TestFlight, and review.

## Further experiments

- [ ] Use existing MCP and Rhai tools to generate
  model variations, repair geometry and assemble scenes. Start with a
  preview and one undoable edit. Evaluate text, reference image and motion
  generation separately. Preserve offline editing.
  - Repair geometry, done 2026-12-17: MCP `check_model` and `repair_model`
    (Rhai `check_model()`, `repair_model()`) give the Model check section's
    findings and repairs to agents and scripts; a repair is checked afresh,
    shown by `dryRun`, and applied as one undo step.
  - Variations and scene assembly, trial done 2026-12-17: a small Godot
    scene (ground, Gabled Cottage, Stone Well, two Picket Fence runs, a
    Faceted Boulder, two Oak Barrels, two Clustered Trees) built through MCP
    alone, checked, rendered, exported, and loaded into Godot 4.8 headless.
    What it needed, now in Froxel: MCP `list_library` and `insert_library`
    (Rhai too) to place library models with seeds and parameters at a cell;
    `set_marker` `space: "world"` so connectors go where the replies' world
    boxes say, then `snap_object` joins fence runs; `export_mesh`
    `objectPivots`, each prop a node at its own base; parameter errors that
    name the range; short or narrow Oak Barrels no longer read as iron.
    `export_tileset` with collision loaded as five tiles with their boxes.
    `insert_library` `dryRun` then gave a model's `size` before placing it.
    Left open: text, reference-image, and motion generation.
- [ ] Explore material libraries, procedural generators, modular characters,
  interactive lessons and extensions. Validate ideas in a sample game with a small asset before expanding them.
- [ ] Evaluate optional cloud sync and model sharing after local recovery
  and portable projects are reliable. Define ownership, privacy, offline
  behavior and conflict resolution before introducing remote storage.
