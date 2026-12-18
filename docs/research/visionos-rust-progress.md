# visionOS tabletop: Rust core progress

Started 2026-12-16. It replaced an earlier prototype that built a
self-contained Swift editor core; that core and its progress log were
deleted on 2026-12-16.

## Decision (user direction, 2026-12-16)

- The production Froxel Rust `Session` is the only editor core on Vision Pro:
  document state, voxel edits and transactions, palette, Undo/Redo, VOX
  read and write, meshing, picking and recovery.
- Swift keeps only what visionOS requires: the app lifecycle, the mixed
  `ImmersiveSpace`, minimal SwiftUI controls, and the RealityKit and ARKit
  adapters.
- Spatial math (room placement, the 2 cm grid, rays into cells, plane
  frames, the anchor pose), targeting, the pinch state machine,
  tracking-loss handling and editing live in Rust.
- Swift talks to Rust through one small, versioned C ABI with opaque
  ownership, checked status codes and documented buffer lifetimes.
- There is no Swift document fallback: when the core does not start, the
  app shows the error and edits nothing. The earlier pure-Swift engine
  (`TabletopCore` and its tests) was deleted on 2026-12-16 at the user's
  request; Rust is the only core.

## Labels

**[host]** covered by host tests on macOS, **[abi]** checked against the C
header, **[sim-build]** compiles for the generic visionOS Simulator,
**[device]** needs a Vision Pro (none in this session).

## Checklist

- [x] R0 Disk, toolchain and dependency check.
- [x] R1 `src/tabletop`: tabletop core over the real `Session` [host].
- [x] R2 C ABI (`froxel_tt_*`, ABI version 1), header, ABI tests [host][abi].
- [x] R3 Swift shell wired to the ABI; the Swift engine is out of the app.
- [x] R4 Builds: `libfroxel.a` for `aarch64-apple-visionos-sim`, the Xcode
      app target, an unsigned simulator build, install and launch on the
      Apple Vision Pro simulator, a scripted pass through the immersive
      space [sim-build] (below, and [Launch](#launch-on-the-simulator)).
- [x] R5 Hardware test plan: [Hardware checklist](#hardware-checklist) (the
      file once named for it, `visionos/FroxelTabletop/README.md`, was never
      written).
- [x] R6 Direct hand control: ARKit hand skeletons into Rust, fingertip
      cursors, hover, pinch strokes, opt-in and fallback (ABI version 2)
      [host][abi][sim-build]; synthetic joints only, no real hand
      ([R6](#r6-2026-12-16-direct-hand-control)).
- [x] R7 System pinches and the shell's texts in Rust (ABI version 4)
      [host][abi]; see [R7](#r7-2026-12-17-system-pinches-and-texts-in-rust)
      for what the simulator checked.

## Architecture

```
visionOS app (App/FroxelTabletopApp.swift, Info.plist)
 └─ TabletopUI (Swift, visionOS only)
     ├─ TabletopViews: control window, mixed ImmersiveSpace, SpatialEventGesture
     ├─ TabletopModel: forwards events and numbers; no document, no pinch ids
     ├─ ChunkRenderer: chunk buffers → MeshDescriptor/ModelEntity, root transform
     └─ ARKitAdapter: one ARKitSession: world tracking, planes, world anchor,
        provider state, and (opt-in) hand tracking polled once per frame
 └─ FroxelRuntime (Swift): FroxelCore, the checked wrapper of the C ABI
 └─ CFroxelTabletop: froxel_tabletop.h
      ⇣ C ABI (libfroxel.a, `cargo rustc --lib --features tabletop --crate-type staticlib`)
src/tabletop/ffi.rs      froxel_tt_*: handle, codes, panics caught, buffers
src/tabletop/mod.rs      Tabletop: stages, pinch machine, files, recovery
src/tabletop/spatial.rs  spatial event ids → hands, status lines (tr!)
src/tabletop/hands.rs    hand skeletons → cursors, aim, hover, pinch, ownership
src/tabletop/placement.rs room ⇄ cells, table filter, manual pose, 15° snaps, 1/2/4 cm
src/tabletop/meshes.rs   dirty chunks via gpu::ChunkIndex + mesh::mesh_listed, per slot
src/state/tabletop.rs    Session hooks: blank document, Brush aim, pointer phases
src/state/recovery.rs    headless Recovery (tick, offered copies, recover, keep)
```

How a pinch edits: the shell sends `froxel_tt_pinch(begin|move|end|cancel)`
with a room ray. Rust maps it into cells (`room_from_cells` =
anchor · yaw · 2 cm · glTF axis map · −focus), aims it exactly as the Brush
aims (`Session::tabletop_target`: `raycast` on the stroke's base, then
`ground_pick`), refuses writes outside the build box (which stands on
z = 0, so nothing goes into the table), and after the 80 ms arm delay (or a
move to another cell) drives `Session::pointer` as the primary button: press
checkpoints and stamps, drags stamp, release commits one undo step. A tap
is press and release in one call. Cancel, tracking loss, a second hand,
locking and mode changes call `Session::cancel_stroke`, which restores the
checkpoint.

## Log

### R0 (2026-12-16)

- 4.2 GiB free at the start, 0.2 GiB at the end of the session (the host
  test build in `target/vision-host` takes 4.4 GiB with the default dev
  profile's debug info, which this session could not turn off without
  environment variables or `cargo --config`, both refused).
- Rust targets installed: macOS, iOS, iOS simulator, Android, Linux,
  Windows, wasm. **No `aarch64-apple-visionos` or `-sim` target**, and no
  toolchain installs are allowed, so the static library could not be built
  for visionOS. The tabletop code itself is `std` and `glam` only.
- Xcode has the visionOS 27.3 SDK and simulator SDK.
- ARKit C API in the SDK (`ARKit.framework/Headers`): `ar_session_*`,
  `ar_world_tracking_provider_*`, `ar_plane_detection_provider_*`,
  `ar_hand_tracking_provider_*`, with `_f` variants (function pointer and
  context) of every update handler, so Rust could use ARKit without Objective-C
  blocks. It was not used: without a visionOS Rust target such code could be
  neither compiled nor tested. The adapter stays a thin Swift layer that
  passes plain numbers; every decision on them is in Rust. Moving the
  polling parts (`ar_world_tracking_provider_query_device_anchor_at_timestamp`,
  `ar_hand_tracking_provider_get_latest_anchors`) into Rust is the next step
  once the target exists.
- `Session` depends on most of the crate (`remote`, `ops`, `tools`, `script`,
  `trace`, `export`, `rig`), so the core is the whole crate built as a
  library with the `tabletop` feature, not an extracted subset. Nothing is
  forked or copied.

### R1 and R2 (2026-12-16)

- `src/tabletop` and `src/state/tabletop.rs`, compiled under
  `cfg(any(test, feature = "tabletop"))`; the desktop, iOS and Android builds
  do not change. `src/paths.rs` gives visionOS the Apple support folder.
- `tests/tabletop.rs`, 21 tests, all passing:
  `lockf -k "$HOME/.cache/one-build.lock" cargo test --offline --bin froxel --target-dir target/vision-host tabletop`.
  They cover taps, strokes as one undo step, Paint and Erase, Undo/Redo,
  refusal before confirming, tracking loss mid-stroke restoring the cells
  and ignoring the rest of the pinch, a second hand, a system cancel, the
  build box and the table floor, speed and lock gates, the arm delay, the
  2 cm grid and facing, ray round trips, placement snaps, table filtering
  and ARKit extent frames with the normal on Y or Z, a save reopened by the
  desktop `Session::open_vox` with the same world cells and palette and a
  save fixpoint, chunk meshes equal to `mesh::mesh_cells` and only dirty
  chunks resent, recovery copies offered to the next launch, and the C ABI:
  every header constant and struct size against Rust, every declared
  function defined, and the end-to-end slice through the `extern "C"`
  functions alone (place, preview, pinch, mesh buffers, undo, redo, palette,
  save, a failed open with its message, reopen, bad arguments, NULL handles).
- The whole suite still passes: 1030 passed, 5 ignored
  (`cargo test --offline --bin froxel --target-dir target/vision-host -- --skip ping_round_trips`).
- `cargo fmt` and `cargo fmt --check` were refused by this session's
  permissions; the new Rust files need `cargo fmt` before a commit.

### R3 (2026-12-16)

- `visionos/FroxelTabletop/Package.swift`: `CFroxelTabletop` (the header),
  `FroxelRuntime` (the Swift wrapper: checks the ABI version and every
  struct size at start-up, throws `FroxelError` with Rust's message, copies
  chunk buffers out before the next call), `TabletopUI` (now depends only on
  `FroxelRuntime`). `FroxelRuntimeTests` (Swift → C → Rust) exist only when
  `FROXEL_RUST_LIB` points at a built `libfroxel.a`.
- `TabletopUI`: control window (placement, mode, palette, Undo/Redo, Lock,
  Save, Open, New, recovery prompt), mixed `ImmersiveSpace`, one input box
  entity with `SpatialEventGesture().targetedToAnyEntity()` converted with
  `EntityTargetValue.convert(_:from: .local, to: .scene)`, the chunk
  renderer (one `ModelEntity` per chunk, one `SimpleMaterial` per palette
  slot through `MeshDescriptor.materials = .perFace`), and the ARKit
  adapter (world tracking, horizontal planes after a world sensing request,
  `WorldAnchor` on confirm, anchor and provider-state updates as tracking).
  A placement record (anchor UUID plus `froxel_tt_placement`) is kept in
  `UserDefaults` and restored when ARKit delivers that anchor again.
- `App/FroxelTabletopApp.swift` and `App/Info.plist` (usage strings) are the
  app target's files. There is no `.xcodeproj` yet.
- The Swift sources were checked by reading against the visionOS 27.3
  `.swiftinterface` files (`SpatialEventCollection.Event`,
  `EntityTargetValue.convert`, `targetedToAnyEntity`, ARKit
  `PlaneAnchor.surfaceClassification`, `Extent.anchorFromExtentTransform`,
  `WorldTrackingProvider.queryDeviceAnchor`, `removeAnchor(forID:)`,
  `ARKitSession.Event`), not by a compiler: see R4.

### R4, first attempt (2026-12-16): blocked

The first session could run neither the Swift compiler nor a visionOS
Rust build (no `aarch64-apple-visionos-sim` target, 0.2 GiB free). The
second session (below) had the target installed and about 13 GiB free.

### R4 (2026-12-16): simulator build and launch

Rust for visionOS:

- winit has no visionOS backend (`vendor/winit` treats it as a non-Apple
  Unix and pulls `calloop`, which fails to compile), so visionOS gets no
  eframe at all. `Cargo.toml` excludes visionOS from the desktop section and
  gives it `egui-wgpu` (no `winit` feature; `macos-window-resize-jitter-fix`
  turns on wgpu's Metal backend) and `log`.
- The GPU code now names `crate::wgpu` and `crate::egui_wgpu` (`gpu.rs`,
  `trace_gpu.rs`, `viewport.rs`, `mobile.rs`): re-exported from eframe on
  every other target and from `egui-wgpu` on visionOS. On visionOS
  `src/main.rs` compiles out the window (`main`, `window_icon`,
  `impl eframe::App for Shell`) and has a `Frame` with no render state.
- `state/dialog.rs` and `paths::documents_dir` treat visionOS as iOS (no
  native dialogs; the Swift shell picks files).
- `cargo` and `rustc` on this machine's `PATH` are Homebrew's, which has no
  visionOS standard library: the build runs rustup's toolchain explicitly
  (`RUSTUP_TOOLCHAIN=stable RUSTC=~/.cargo/bin/rustc ~/.cargo/bin/cargo`).
- `libfroxel.a` (dev profile, no debug info): 75 MB, 39 `froxel_tt_*`
  symbols. The host suite still passes (1030 passed, 5 ignored), the iOS
  simulator `cargo check --bin froxel` is clean, and `cargo fmt --check` is
  clean (the new tabletop files were formatted in this step).

Swift and the app:

- `visionos/FroxelTabletop.xcodeproj`: one app target
  (`com.lonje.froxel.tabletop`, visionOS 26.0+, device family 7) whose only
  source is `App/FroxelTabletopApp.swift`; it depends on the `TabletopUI`
  product of the local package and links `-lfroxel` from
  `target/visionos/$(FROXEL_RUST_TRIPLE)/debug` (`-sim` for the simulator
  SDK). No other frameworks had to be named: RealityKit's imports bring
  Metal and QuartzCore, which wgpu needs.
- Compiler fixes: `TabletopScenes` is `@MainActor` (its `@State` model is
  main-actor isolated) and says `SwiftUI.Scene` (RealityKit has a `Scene`
  too); `open`/`save` discard the result of
  `withUnsafeFileSystemRepresentation`. No other Swift errors or warnings.
- The base plate and the target cursor were drawn opaque: RealityKit
  ignores a colour's alpha unless the material blends. They now use
  `UnlitMaterial.blending = .transparent(opacity:)`.
- `TabletopUI/SelfTest.swift`: with the launch argument `-froxel-selftest`
  the control window opens the immersive space and drives the model's own
  calls (manual placement, confirm, a tap, a stroke, Undo, Redo, Save),
  printing one `FROXEL_SELFTEST` line per step on stderr. Without the
  argument nothing changes. `placeInFront(head:)` takes an optional head
  pose for it.

Simulator results (Apple Vision Pro simulator, visionOS 27.2;
Xcode 27.3):

- **Launch**: the app installs and launches, the process stays alive, and
  the control window shows Placement and Edit, which it shows only when
  `FroxelCore()` passed the ABI version and every struct-size check and
  `froxel_tt_new` returned a handle. The palette has 256 entries from Rust.
- **Mixed ImmersiveSpace**: `openImmersiveSpace` returned `opened`; the
  window switched to "Leave the table".
- **ARKit in the simulator**: world tracking runs and reports a device pose
  at (0, 1.6, 0) m, so manual placement used the tracked head, not the
  fallback. Plane detection, world anchors and hand tracking were not
  exercised (the simulator room has no detected tables in this run, and the
  self-test confirms a manual placement).
- **Scripted interaction** (self-test; synthesized rays straight down onto
  the base, not `SpatialEventGesture` input):

  ```
  FROXEL_SELFTEST immersive opened
  FROXEL_SELFTEST start available=true palette=256 status=
  FROXEL_SELFTEST head arkit position=SIMD3<Float>(0.0, 1.6, 0.0)
  FROXEL_SELFTEST place stage=candidate cells=0 undo=0 redo=0 anchor=(0.0, 1.45, -0.5) cell=0.04 chunks=0
  FROXEL_SELFTEST confirm stage=placed cells=0 undo=0 redo=0
  FROXEL_SELFTEST tap stage=placed cells=1 undo=1 redo=0 unsaved=true chunks=1
  FROXEL_SELFTEST stroke stage=placed cells=6 undo=2 redo=0 chunks=2
  FROXEL_SELFTEST undo stage=placed cells=1 undo=1 redo=1 chunks=1
  FROXEL_SELFTEST redo stage=placed cells=6 undo=2 redo=0 chunks=2
  FROXEL_SELFTEST save stage=placed cells=6 undo=2 redo=0 unsaved=false status=Saved Tabletop.vox.
  ```

  A tap is one cell and one undo step; a 150 ms hold and four moves add
  five cells as one undo step; Undo and Redo restore both the cells and
  the RealityKit chunk entities. The screenshot shows the Rust-meshed
  cubes (one cell and a five-cell bar, palette slot red) on the
  translucent base in the simulator room.
- **Not tested**: real pinches (the session had no way to send simulator
  input, and opening the Simulator window was refused by its permissions,
  though the device itself was booted and running), plane-based placement,
  turn and cell-size buttons by hand, the file importer, recovery prompts,
  and reopening the simulator's `Tabletop.vox` on the Mac (the file is
  outside the checkout; `tests/tabletop.rs` covers the save and reopen).
- The PointerInput `private_interfaces` warning in the library build is
  unrelated to visionOS (`Session::pointer` is `pub`, its argument type
  `pub(crate)`).

### R4, real input in the simulator (2026-12-16)

Driven through the simulator panel (clicks are indirect
pinches, a drag is a pinch-drag), with `-froxel-trace` (or the self-test)
printing every spatial event and the core's answer as `FROXEL_TRACE` lines.

- Window controls by click: Build on a table (opens the space), Place in
  front of me (candidate), Paint/Add mode, palette slot (`setSlot 6`) all
  reach Rust.
- **Bug found and fixed: the input box swallowed the window.** It was a
  collision box the size of the whole build volume (32³ cells), so once the
  base was a candidate every click, on the window too, went to the
  immersive gesture: the cell-size and mode pickers and scrolling did
  nothing. Now the pinch targets are a slab one cell under the table top
  and each chunk's own static mesh collision (`ShapeResource.generateStaticMesh`).
  After the fix the trace shows clicks on the base landing on `input-box`
  and clicks on a cube on `chunk 0:0,0,0`.
- **Bug found and fixed: indirect pinches had a backwards ray.** The
  simulator sends `indirectPinch` with `selectionRay == nil`; the fallback
  took the hand pose's −Z, which pointed back at the viewer
  (dir ≈ (0, 0.003, 1)), so placement aiming and edits went nowhere. An
  indirect pinch without a selection ray now uses the gaze ray: from the
  ARKit head through the point the system hit.
- After both fixes, real clicks: a click on an empty spot of the base adds
  a cell exactly there (yellow, the picked slot); a click on its top face
  stacks one above it.
- **Bug found and fixed in Rust: a fast stroke left gaps.** An indirect
  pinch-drag moves its point about 0.137 m per event here (3.4 cells at
  4 cm), and the core stamped one cell per event. `Tabletop::drag` now
  interpolates the rays between the last stamped one and the new one, one
  cell apart (at most `MAX_STROKE_STEPS` = 64 per event), aiming at the
  stroke's base so it never climbs onto itself. Test:
  `a_stroke_that_jumps_between_events_fills_the_cells_between`; the 22
  tabletop tests pass. Rechecked in the simulator after the rebuild: the
  same 5-event drag now adds one solid row (6 → 21 cells: 4, 4, 3, 4 per
  event) where it left 5 separate cubes before, and Undo in the window
  removes the whole stroke in one step (21 → 6 cells).
- Window scrolling by drag works now that the input box no longer covers
  the window.
- **Bug found and fixed: two buttons in one Form row.** A `Form` row with
  several default-style buttons fires all of them on any click. Undo and
  Redo: a click on Redo ran undo then redo (no visible change). Turn left
  and Turn right: both turns ran and cancelled out, so the base never
  turned. All four are `.buttonStyle(.borderless)` now. After the fix, by
  real clicks: each Turn right is one 15° step (`FROXEL_TRACE turn 1`,
  the base's edge visibly turned 30° after two).
- Real clicks, also checked: the 4 cm segment before confirming makes the
  base twice as large (`setCellSize 0.04`); Confirm placement; at 4 cm a
  drag adds a solid row (13 → 24 cells); in Erase a click on the row's top
  face removes exactly the one cell under it (24 → 23), the row splits in
  two.
- **Bug found and fixed: Place again crashed the app.** `NSInternalInconsistencyException`:
  "It is not possible to re-run a stopped data provider". `ARKitAdapter.start`
  stops the session and runs it again, but the `WorldTrackingProvider` was
  created once. On a device the same restart happens on Confirm (to drop
  plane detection) and on turning hand building on or off. A new world
  tracking provider is now made on every start (world anchors persist, and
  the model matches the placed one by id). After the fix: Place again turns
  the model into a see-through candidate, Turn right twice turns it with the
  base by 30°, Confirm makes it solid again; no crash.
- **Bug found and fixed: New left the old model on screen.** The cell count
  went to 0 but the chunk entities stayed: unlike `open` and `recover`,
  `newDocument` did not clear the renderer and reset the meshes. It does now;
  after the fix New empties the table.
- Files by real clicks: Save to Documents writes `Documents/Tabletop.vox`
  (1357 bytes, 14 cells); Open… shows the system picker. Drilling into the
  app's folder in the picker did not respond to simulator clicks; its search
  found the file, and picking it opened it ("Opened Tabletop.vox.", 14 cells,
  the model back on the table).
- Paint and Redo by real clicks (11-cell red row): in Paint with a yellow
  slot, a click on the row's top recolours exactly the cell under it, and a
  drag recolours a run of cells; the count stays 11. Undo takes the whole
  paint stroke back in one step, and Redo (now clickable on its own)
  restores it.
- The self-test lifts the head 0.15 m (was 0.3) so the base sits below
  the window's controls; at 0.3 the base slab was in front of the palette.

### R6 (2026-12-16): direct hand control

Goal: build with bare hands on the table in the mixed immersive space, the
Rust `Session` still the only editor.

**Where the hand data comes from.** The installed SDK (XRSimulator 27.3,
read through `clang -E` of `<ARKit/ARKit.h>` and `swift-api-digester`)
has the ARKit C API for hands (`ar_hand_tracking_provider_create`,
`ar_hand_tracking_provider_get_latest_anchors`,
`ar_hand_anchor_get_origin_from_anchor_transform`,
`ar_hand_skeleton_get_joint_named`,
`ar_skeleton_joint_get_anchor_from_joint_transform`, the 27
`ar_hand_skeleton_joint_name_t`, `ar_session_request_authorization_f`), but
no public bridge from the Swift `ARKitSession`/`HandTrackingProvider` the
app already runs (world tracking, planes, world anchors) to those C
handles. Polling hands from Rust would need a second `ar_session_t` next
to the Swift one: two sessions running world tracking and asking for
permission separately, which the task ruled out. So the one Swift session
adds `HandTrackingProvider`; once per rendered frame
(`SceneEvents.Update`) the adapter copies each hand's raw numbers, in the C
API's layout, into `FxHandSkeleton` (the anchor's room transform, all 27
anchor-from-joint transforms in `ar_hand_skeleton_joint_name_t` order, the
tracking flags) and calls `froxel_tt_hand_frame`. The adapter computes
nothing; a later Rust poller over the C API can fill the same struct.

**What Rust does with it** (`src/tabletop/hands.rs`):

- Room points of the thumb and index tips (anchor · joint); a joint that is
  untracked or not finite is no joint.
- Cursor: the index tip, slid toward the thumb tip as the gap closes from
  6 cm to 1.5 cm (at most to the midpoint), so pinching does not jump it;
  smoothed by a One Euro filter (min cutoff 1.5 Hz, beta 8, on the frame
  times; a repeated or out-of-order frame changes nothing). Its speed feeds
  the existing 1.5 m/s arm gate.
- Aim: a ray from the eyes (the head pose sent each frame) through the
  cursor, starting one cell behind it, so a fingertip on or just inside a
  face targets that face; the ray is kept until the cursor moves 0.3 cell
  (dead band). The target is the one `Session::tabletop_target` gives (the
  Brush's aim), shown only when its edit cell is within 2.5 cells (or 3 cm)
  of the cursor, and kept up to 1.25 times that once shown.
- Pinch: thumb-index gap below 1.5 cm closes, above 3 cm opens
  (hysteresis), and a close must last 50 ms before it counts. A refused or
  interrupted pinch is *spent*: nothing until the hand opens.
- Ownership: the first hand to pinch owns the edit; the other is ignored
  (spent) until it opens. Both in one frame: the right hand, always (the
  frame is processed right then left).
- Edits: the owner drives `pinch_begin`/`pinch_move`/`pinch_end` with ids
  of its own (`0xFFFFFF00` left, `…01` right), the same path the system's
  pinches take, so arming, the stroke fill between frames, the build box
  and one undo step per stroke are shared. The release uses the last ray
  sent, so opening the fingers never adds a cell.
- Loss: a hand gone for 0.1 s cancels its stroke (cells restored);
  shorter dropouts keep it. Mode change, lock, Undo/Redo, anchor or device
  tracking loss, leaving the space, and hand tracking stopping all go
  through `cancel_all`, which also spends a closed hand.
- No double edits: while hand tracking runs and a hand is seen,
  `pinch_begin` refuses the system's spatial pinches with
  `FX_OUTCOME_HANDS_ACTIVE` (9); with tracking off, denied, unsupported or
  stopped, or no hand in view, they edit as before.

**A bug found on the simulator and fixed in Rust.** `froxel_tt_state`
reports `unsaved`, and `Session::has_unsaved_changes` commits the pending
undo checkpoint first. The shell reads the state after every event, so mid
stroke it closed the stroke's undo step early: the first simulator run
showed a lost hand's stroke kept and counted as an undo step (`hands-lost
during=+4 after=+4 undoSteps=1`), and system-pinch strokes were exposed to
the same split. `Tabletop::has_unsaved_changes` now answers `true` without
asking the Session while a stroke is held, and `Tabletop::tick` (recovery)
waits for the release. The test
`reading_the_state_mid_stroke_keeps_one_undo_step_and_a_clean_cancel` reads
the state and ticks recovery after every frame.

**ABI version 2**: `FxHandSkeleton` (1824 bytes), `FxHandReport` (68),
`FxHands` (144), `froxel_tt_set_hand_tracking`, `froxel_tt_hand_frame`,
`froxel_tt_hands`, `FX_HANDS_*`, `FX_HAND_*`, `FX_HAND_PHASE_*`,
`FX_JOINT_*`, `FX_OUTCOME_HANDS_ACTIVE`. `FroxelCore` checks the three new
sizes at launch.

**Swift** (kept to glue): `ARKitAdapter.setHands` (support check,
`requestAuthorization(for: [.handTracking])`, then the provider joins the
running session), `latestHands()` (`latestAnchors` → numbers), and hand
provider state reported apart from world tracking (a paused hand provider
never freezes the table). `TabletopModel`: the opt-in (`Build with my
hands`, kept in `UserDefaults`; denied or unsupported turns it back off and
says why), `frameTick` and `applyHandFrame` (the one call real and
synthetic frames share). `ChunkRenderer.showHands`: a 6 mm fingertip sphere
per hand (white open, orange closing, yellow held, grey spent) and a
see-through box on each hand's target (red outside the box, stronger for
the owner). `Info.plist` already had `NSHandsTrackingUsageDescription`.
Undo and Redo in the Edit row are borderless buttons now (a Form row of
plain buttons sent every tap to Undo; found by the other Vision Pro
session).

**Tests** ([host], `tests/tabletop_hands.rs`, 17 tests, synthetic
skeletons at 90 Hz): hover shows the target and edits nothing (also out of
reach); a pinch adds one cell as one undo step, Undo/Redo; a held pinch
strokes a row as one step; Paint and Erase strokes; short (33 ms) and
half pinches edit nothing, a loosened held pinch stays held; 1 mm jitter on
a cell border keeps one target for 90 frames; a lost hand mid-stroke puts
the cells back, returns spent and edits only after reopening; a 44 ms
dropout keeps the stroke; ownership and the same-frame tie; system pinches
refused while a hand is seen and accepted when none is, or when tracking
is denied, unsupported or off; mode change, lock, Undo, anchor loss and
exit each cancel the stroke and the closed hand writes nothing more;
nothing before placement; a fast pinch is refused; the same frames give
the same log, cells and history (determinism); eyes off to the side aim
through the fingertip; the ABI (`froxel_tt_hand_frame`, both reports,
`HandsActive`, two skeletons for one hand, three hands, NULL, NaN time, a
bad chirality, a broken joint as an untracked hand, `froxel_tt_hands`).
`the_header_agrees_with_the_rust_side` checks every new constant and size.
All 39 `tabletop` tests pass, and the whole suite: 1048 passed, 5 ignored
(`cargo test --offline --bin froxel --target-dir target/vision-host --
--skip ping_round_trips`). The test that reads the state mid-stroke covers
the commit bug below.

**Simulator** (Apple Vision Pro, visionOS 27.2; ABI 2 library and
unsigned build, `-froxel-selftest`; stderr in
`target/visionos-xcode/hands2.err` and `hands3.err`, screenshots
`hands-hold.png` and `hands-cursor.png`). The simulator has no hand
tracking, so the real path could only be shown to fall back; every hand
line marked SYNTHETIC is made-up joints through `applyHandFrame`, the
call the per-frame poll makes:

```
FROXEL_TRACE hands unsupported
FROXEL_SELFTEST hands-optin real status=unsupported wanted=false
FROXEL_SELFTEST hands-fallback system pinch added=1 ... cells=7 undo=3
FROXEL_SELFTEST hands-hover SYNTHETIC target=(-3, -1, 0) phase=open edited=0
FROXEL_SELFTEST hands-tap SYNTHETIC added=1 undoSteps=1 ... cells=8 undo=4
FROXEL_SELFTEST hands-stroke SYNTHETIC added=6 undoSteps=1 ... cells=14 undo=5
FROXEL_SELFTEST hands-lost SYNTHETIC during=+4 after=+0 returnedClosed=spent final=+0 undoSteps=0
FROXEL_SELFTEST hands-mode SYNTHETIC added=0 mode=paint ... cells=14 undo=5
FROXEL_SELFTEST hands-duplicate SYNTHETIC claimsIndirect=true added=0
FROXEL_SELFTEST hands-undo ... cells=8 undo=4 redo=1
FROXEL_SELFTEST hands-redo ... cells=14 undo=5 redo=0
FROXEL_SELFTEST hands-done real status=unsupported ... cells=14
```

The hover target is column −2 + 1 because the eyes look down at the
fingertip from 0.45 m above and 0.5 m back, so the aim passes the tip and
meets the table one 4 cm cell further. `hands-cursor.png` shows the white
fingertip sphere and the yellow target box beside the Rust-meshed cubes.
The "Recover unsaved work?" prompt in the screenshots is the recovery copy
of the previous killed run, as designed.

### R7 (2026-12-17): system pinches and texts in Rust

First written on 2026-12-16 against ABI 2 in the 0.8.0 scenes worktree, and
ported onto the tabletop that meanwhile reached ABI 3 (grab, dock, library,
USDZ; `docs/research/spatial-080-progress.md`). The last pinch logic and
English status lines in `TabletopModel.swift` moved to
`src/tabletop/spatial.rs` (tested by `tests/tabletop_spatial.rs`):

- `froxel_tt_spatial_pinch(id, phase, time, origin, dir)`: SwiftUI's
  spatial event id (its hash) gets a hand number in Rust; the first event
  of an id begins it, an id first seen at its end is a tap (begin, then
  end), its end or cancel forgets it, and a cancel of an unknown id is
  `FX_OUTCOME_IGNORED`. While the stage is unplaced or candidate a begin or
  move aims the candidate and edits nothing. Once placed, a second id down
  is the two-pinch grab, as before. The numbers wrap before the hand
  skeletons' own ids (`hands::LEFT_ID`). `froxel_tt_pinch` stays for
  callers that number hands themselves.
- The status lines (outside the build area, finding the table, two hands),
  the hands-toggle note for each `FX_HANDS_*`, and "Saved"/"Opened" are
  `tr!` strings in every `locales/*.tsv` catalog:
  `froxel_tt_outcome_text`, `froxel_tt_hands_note`, `froxel_tt_file_text`.
  `froxel_tt_set_language` takes a locale name (`ru-RU`); the shell passes
  `Locale.preferredLanguages` at start (`i18n::system` reads
  AppleLanguages only on macOS and iOS). The core's own "Hold still" on
  tracking loss goes through `tr!` too. `copy_text`, shared by every text
  out of the ABI, never cuts inside a UTF-8 character.
- Swift: `FroxelCore.spatialPinch`, `outcomeText`, `handsNote`, `fileText`,
  `setLanguage`; `TabletopModel` lost its id map, hand counter and those
  English strings. Since Swift no longer sees which event began a pinch,
  the grab hint shows on the first `grabbed` outcome (the state before it
  was not grabbing). `FroxelCoreTests.testSpatialIdsTapAndTextsComeFromTheCore`
  covers the calls when the library is linked.
- Still English in Swift: the grab, export, library and recovery status
  lines (`Move, turn or scale with both hands.`, `Exported …`, `Opened a
  copy of …`, `Recovered unsaved work.`), the grab texts `grab.rs` and
  `library.rs` keep in `Tabletop::status`, the SwiftUI view labels in
  `TabletopViews.swift`, "The Froxel core did not start", and error
  descriptions.

## Hardware checklist

Nothing below has run on a Vision Pro; every item needs one, a signed
development build and the `aarch64-apple-visionos` Rust target.

Placement and tracking:
- [ ] Plane detection offers a real table (height, size, classification);
      a pinch on it places the candidate; Turn and cell size work; Confirm
      creates the world anchor.
- [ ] Relaunch restores the placement from the saved anchor record.
- [ ] Covering the sensors or leaving the room freezes edits ("Hold still")
      and a stroke in progress is put back; tracking returns and edits work.

Hands (real ARKit hand tracking):
- [ ] The toggle asks for hand tracking once with the usage text; Allow
      starts it; Don't Allow says why, turns the toggle off, and pinches you
      look at keep editing. Revoking in Settings while running falls back.
- [ ] Fingertip cursors follow both index tips without visible lag or
      shake; the target box stays still while the finger rests on a border.
- [ ] Hover over the model edits nothing, for minutes.
- [ ] A thumb-index pinch on a face adds one cell; a held drag strokes a
      row; Paint and Erase strokes; each is one Undo step; Redo restores.
- [ ] Opening the fingers never adds a cell; a half-closed hand never
      pinches; a fast swipe while pinching does not edit.
- [ ] Two hands: the first to pinch edits, the other does nothing until it
      opens; a resting other hand does not cancel the stroke.
- [ ] No double edits: with hands on and visible, a look-and-pinch at the
      model edits nothing; hands out of view, it edits.
- [ ] Hiding the pinching hand (behind the other, out of view) for over
      0.1 s puts the stroke back; reappearing closed writes nothing.
- [ ] A mode change, Lock, Undo, leaving the space, or the app going to
      the background mid-stroke puts the stroke back.
- [ ] Tune on device: `PINCH_ON`/`PINCH_OFF`, `PINCH_CONFIRM`,
      `LOSS_GRACE`, the One Euro settings, `REACH_CELLS`, `DEAD_BAND_CELLS`,
      `BACKOFF_CELLS` (all in `src/tabletop/hands.rs`); record a few real
      frame sequences as fixtures for `tests/tabletop_hands.rs`.
- [ ] Frame cost of `froxel_tt_hand_frame` plus `refresh` at 90 Hz during a
      long stroke.

Files: Save, Open, New, and the recovery prompt after a forced quit, with
cells built by hand.

Release build (the `store-<version>-visionos` ipa through TestFlight,
`docs/releasing.md`, Froxel Space):
- [ ] TestFlight installs Froxel Space; the home view and the App Store show
      the name Froxel Space and the layered icon; About shows Froxel's version.
- [ ] The first launch asks for world sensing with the usage text; Don't
      Allow leaves manual placement working and says why.
- [ ] A model built by hand is saved, opened in Froxel on a Mac and on an
      iPad (through Files or iCloud Drive), edited there, and reopened in
      Froxel Space with the same cells.
- [ ] A library model, a USDZ export opened in Quick Look, and a forced quit
      with the recovery prompt on relaunch.
- [ ] Ten minutes of editing a dense library model: no dropped frames
      visible, no thermal warning, memory stays flat (Xcode's gauges on a
      development build of the same version).
- [ ] The interface is shown in a second language (Settings, Apps, Froxel
      Space, Language) with no English left in it.
- [ ] With a keyboard connected, Command-Z and Shift-Command-Z undo and redo
      a stroke, Command-S saves, Command-O opens the file picker, and
      Command-N asks before replacing unsaved work.
- [ ] Screenshots for the listing are taken on the device (visionOS asks for
      3840x2160) from the same build.

## Gaps after R6

- Real hand input has not run anywhere: the simulator has no hand
  tracking. Every hand edit seen so far used synthetic joints.
- Hand data is polled in Swift (one `ARKitSession`), not in Rust through
  the ARKit C API: there is no public bridge between the two, and a second
  session was ruled out. Moving all providers (world, planes, anchors,
  hands) to one Rust-owned `ar_session_t` would allow it.
- The head pose is queried at the frame's time, not predicted to the hand
  anchors' timestamps; `handAnchors(at:)` prediction is unused.
- The aim is through the eyes; there is no "under the fingertip" mode, and
  placing the candidate base with a hand is not supported (system pinches
  place it).
- The device build links (2026-12-17: `packaging/visionos/bundle.sh device`,
  arm64 `xros`, 16 MB stripped, visionOS 26.0 or later) but is unsigned
  here and has not run on a device; signing waits for the App ID and its
  profile (`docs/releasing.md`, Froxel Space).

## Launch on the simulator

On Apple silicon with Xcode and the visionOS SDK, install the Rust target
with `rustup target add --toolchain stable aarch64-apple-visionos-sim`.
Run `visionos/build-simulator.sh` for Debug or `visionos/build-simulator.sh Release`
for Release. Both commands take the shared lock, verify versions and build
the library and app together. Continue with step 3 using the simulator ID
from `xcrun simctl list devices available`. The ID below is local to the
original test machine.

Equivalent manual commands from the repository root:

```sh
# 1. The Rust core for the simulator (rustup's toolchain, not Homebrew's).
lockf -k "$HOME/.cache/one-build.lock" env RUSTUP_TOOLCHAIN=stable \
  RUSTC=$HOME/.cargo/bin/rustc CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 \
  $HOME/.cargo/bin/cargo rustc --offline --lib --features tabletop \
  --crate-type staticlib --target aarch64-apple-visionos-sim --target-dir target/visionos

# 2. Set SIMULATOR_ID from xcrun simctl list devices first.
: "${SIMULATOR_ID:?Select a visionOS simulator}"
lockf -k "$HOME/.cache/one-build.lock" env xcodebuild \
  -project visionos/FroxelTabletop.xcodeproj -scheme FroxelTabletop -configuration Debug \
  -destination "id=$SIMULATOR_ID" \
  -derivedDataPath target/visionos-xcode CODE_SIGNING_ALLOWED=NO build -quiet

# 3. Boot, install, launch (add -froxel-selftest for the scripted pass, or
#    -froxel-screenshot "Gabled Cottage" to stage a store screenshot).
xcrun simctl boot "$SIMULATOR_ID"
open -a /Applications/Xcode.app/Contents/Developer/Applications/Simulator.app
xcrun simctl install "$SIMULATOR_ID" \
  target/visionos-xcode/Build/Products/Debug-xrsimulator/FroxelTabletop.app
xcrun simctl launch --terminate-running-process \
  --stderr=$PWD/target/visionos-xcode/app.err \
  "$SIMULATOR_ID" com.lonje.froxel.space -froxel-selftest
cat target/visionos-xcode/app.err
xcrun simctl io "$SIMULATOR_ID" screenshot target/visionos-xcode/shot.png
```

Step 1 must be rerun after any Rust change: Xcode links whatever
`libfroxel.a` is there and does not rebuild it.

Release: add `--release` to step 1 (it writes
`target/visionos/aarch64-apple-visionos-sim/release/libfroxel.a`, which the
Release configuration links), use `-configuration Release` in step 2, and
install `Build/Products/Release-xrsimulator/FroxelTabletop.app`.

Release build, checked 2026-12-16: the library takes 1 min 44 s
(`codegen-units = 1`, thin LTO) and is 18 MB (debug 75 MB); the app is
3.2 MB (debug 32 MB); the Xcode step 14 s. In the simulator the whole
self-test passes, including the hand steps, with no crash; by real clicks a
drag adds a solid row (+11 cells), an Erase click removes one cell
(25 → 24), and Place again and Confirm work. `-froxel-selftest` and
`-froxel-trace` work in Release too.

App Store files: the app icon is the asset catalog's
`AppIcon.solidimagestack` (Back, Middle, Front, 1024 px), and
`visionos/FroxelTabletop/App/PrivacyInfo.xcprivacy` is the privacy
manifest (no tracking, no collected data; required-reason APIs: file
timestamps C617.1 and `mach_absolute_time` 35F9.1 from the Rust core,
UserDefaults CA92.1 for the anchor and the hands setting). Both are in the
target's Resources; the Release bundle has `Assets.car` with the three
layers and `PrivacyInfo.xcprivacy`.

Version and build number: `tools/sync_versions.py` writes the Xcode
project's `MARKETING_VERSION` (the version without a prerelease suffix, as
the iOS and Mac App Store bundles do) and `CURRENT_PROJECT_VERSION` (from
`packaging/build_number.sh`) in both configurations; `--check`, which the
release workflow runs, covers them. 0.7.0 builds as `CFBundleShortVersionString`
0.7.0, `CFBundleVersion` 70099; 0.8.0-rc.2 would be 0.8.0 and 80002.

## Next

1. Complete the [hardware checklist](#hardware-checklist) on a signed
   device build. Verify real hand tracking, anchors and tracking loss.
2. Verify recovery after interruption and open the resulting VOX on desktop.
3. Consider a direct Xcode build phase for IDE users. The simulator script
   already builds Rust before linking the Swift app.
4. Evaluate moving all ARKit providers into one Rust-owned session before
   changing the hand polling adapter.
5. Isolate chunk indexing from the desktop GPU dependencies.
6. Confirm R7 with real clicks in the simulator.
7. Done 2026-12-17: every SwiftUI label and status line goes through
   `L(...)` and `froxel_tt_text` into the core's catalogs
   (`src/tabletop/shell.rs`, `tests/tabletop_shell.rs`); library
   categories are translated as on the desktop. Errors the core passes on
   as `"\(error)"` are still English.
   Checked by real clicks in a simulator set to Russian (2026-12-17):
   placement, the library (categories read after the language is set),
   the status lines, USDZ export, and Share.
