# Froxel on Apple Vision Pro: building voxel models by hand on a real table

Research note, 2026-12-16. I read the source snapshot only. I wrote no files, ran no builds and used no simulator or device. The Apple facts come from primary Apple Developer pages, which I fetched as their `.json`/`.md` forms because the HTML pages need JavaScript.

Each claim carries a label:
- **[V]**: confirmed in Apple or Rust documentation.
- **[H]**: an engineering hypothesis.
- **[D]**: needs a test on a Vision Pro.

## 1. Platform APIs and the MVP choice

### Confirmed facts

- **ARKit only works inside an immersive space.** "ARKit data is available only when your app presents a Full Space and other apps are hidden." [V] — https://developer.apple.com/documentation/visionos/setting-up-access-to-arkit-data
- **Mixed immersion keeps the real room visible.** The `mixed` style "displays unbounded content intermixed with other app content, along with passthrough video." [V] — https://developer.apple.com/documentation/swiftui/immersionstyle
- **Permissions.**
  - `NSHandsTrackingUsageDescription` is required for hand tracking. `NSWorldSensingUsageDescription` is required for plane detection and scene reconstruction. [V]
  - "World tracking — unlike world sensing — doesn't require authorization." [V] (same setup page)
  - The prompt can be timed with `ARKitSession.requestAuthorization(for:)`, or it appears implicitly on `run`. `queryAuthorization` checks status without prompting. `events` reports changes to authorization and to provider state. [V] — https://developer.apple.com/documentation/arkit/arkitsession
- **Apps never see gaze.** The system highlights what the person looks at "without your app ever knowing what the user is looking at." [V] — https://developer.apple.com/documentation/visionos/adopting-best-practices-for-privacy
  - The app receives an event only when the person pinches. Without hand tracking, there is no per-voxel hover before a pinch.
- **Plane detection.**
  - `PlaneDetectionProvider(alignments:)` delivers `PlaneAnchor`s with `originFromAnchorTransform`, `alignment`, `geometry` and `surfaceClassification` [V] — https://developer.apple.com/documentation/arkit/planeanchor
  - The older `PlaneAnchor.Classification` (which has a `.table` case) is deprecated in visionOS 26. Its replacement, `SurfaceClassification`, also has `table`. [V] — https://developer.apple.com/documentation/arkit/surfaceclassification
  - `AnchorEntity(.plane(.horizontal, classification: .table, minimumBounds:))` attaches content to a table "without prompting the person for world-sensing permission." [V] — https://developer.apple.com/documentation/visionos/placing-content-on-detected-planes
- **World anchors persist.** "ARKit persists world anchor UUIDs and transforms across multiple runs of your app." [V] — https://developer.apple.com/documentation/arkit/worldanchor
  - ARKit restores anchors "when the person returns to your app in the same location". Only nearby anchors are delivered. When the person recentres with the Digital Crown, anchors move relative to the new origin. [V] — https://developer.apple.com/documentation/visionos/tracking-points-in-world-space
- **Hand tracking.** `HandTrackingProvider` provides `latestAnchors`, `anchorUpdates` and `handAnchors(at:)` (a query at a target timestamp). [V] — https://developer.apple.com/documentation/arkit/handtrackingprovider
  - `HandAnchor` has `isTracked`, `chirality`, `fidelity` and a `handSkeleton` with 26 joints. [V] — https://developer.apple.com/documentation/arkit/handanchor, https://developer.apple.com/documentation/visionos/tracking-and-visualizing-hand-movement
- **System gesture events.** `SpatialEventGesture` events carry `kind`, `phase`, `location3D`, `selectionRay`, `inputDevicePose`, `chirality` and `targetedEntity`. [V] — https://developer.apple.com/documentation/swiftui/spatialeventcollection/event
- **Fast mesh updates.** `LowLevelMesh` (visionOS 2+) is meant for custom vertex formats and data that changes often. It can be updated from the CPU or from Metal compute. [V] — https://developer.apple.com/documentation/realitykit/lowlevelmesh
  - Apple's drawing sample builds on it, and its drawing does not work in the simulator. [V] — https://developer.apple.com/documentation/realitykit/creating-a-spatial-drawing-app-with-realitykit
- **One- and two-hand move, rotate and scale.** `ManipulationComponent` (visionOS 26) gives one-hand translation, two-hand scale and rotation, and handoff between hands. [V] — https://developer.apple.com/documentation/realitykit/manipulationcomponent
- **Real objects can hide virtual ones.** `SceneReconstructionProvider` meshes with `OcclusionMaterial` hide virtual content behind real objects. This needs world sensing. [V] — https://developer.apple.com/documentation/visionos/obscuring-virtual-items-in-a-scene-behind-real-world-items
- **Compositor Services** lets an app "draw directly to the device's displays using Metal." [V] — https://developer.apple.com/documentation/compositorservices
  - Mixed immersion with passthrough exists since visionOS 2: https://developer.apple.com/documentation/compositorservices/interacting-with-virtual-content-blended-with-passthrough
  - Gaze works only through `addTrackingArea` hover effects, without the app learning where the person looks. [V]
  - `upperLimbVisibility` is only a preference. [V] — https://developer.apple.com/documentation/swiftui/view/upperlimbvisibility(_:)
- **Rust supports visionOS.** `aarch64-apple-visionos` and `-sim` are Tier 2 targets installed with rustup. [V] — https://doc.rust-lang.org/nightly/rustc/platform-support/apple-visionos.html (Rust's own documentation, not Apple's)

### Comparing the two approaches

| | Mixed `ImmersiveSpace` + RealityKit + ARKit | Compositor Services + Metal (Rust/wgpu bridge) |
|---|---|---|
| Passthrough, hands visible over content, lighting | Provided by the system | Built by us (depth, hand layering) [H] |
| Targeting and gestures | `SpatialEventGesture` with `targetedEntity` and `selectionRay` | Tracking areas only, plus our own hit testing |
| Floating palette | Plain SwiftUI or RealityView attachments | Separate window or our own UI |
| Mesh updates | `LowLevelMesh` per chunk | Our own buffers; existing `gpu.rs` path [H] |
| Risk | Material and vertex-colour path [D] | wgpu on a `LayerRenderer` is unproven; stereo, foveation and frame pacing are all ours [H] |

**Decision: use a mixed ImmersiveSpace with RealityKit and ARKit.** Rust owns the document and the chunk meshes, and Swift owns rendering and input. Compositor Services stays a fallback, considered only if RealityKit cannot keep a dense model at frame rate.

**Simulator caveat.** Forum reports from 2023 say that only `WorldTrackingProvider` works in the simulator (https://developer.apple.com/forums/thread/738512). This is [H] for visionOS 27.2 and should be checked with `isSupported` there.

## 2. Placement on the table and coordinate frames

**Steps to place the model:**
1. **Ask for permission when it is needed.** Open the immersive space. When the person presses "Place on table", request world sensing with `requestAuthorization([.worldSensing])`, not at app launch.
2. **Find a table.** Run plane detection for horizontal planes. Keep planes classified as `table` that are at least 0.3 × 0.3 m and 0.5–1.2 m below the head. The head pose comes from `WorldTrackingProvider.queryDeviceAnchor`. Highlight the candidate planes faintly.
3. **Manual placement.** The person pinches on a highlighted plane. A 32×32 base outline appears there and follows a drag, then a second pinch confirms it. There is a yaw handle with 15° snaps and a scale chip offering 1, 2 or 4 cm per voxel (default 2 cm). Nothing is editable until the person presses Confirm.
4. **Anchor it.** On confirm, create a `WorldAnchor` at the plane point with the yaw applied, and drop the plane dependency. A table plane can merge, grow or be removed, but the anchor stays fixed in the room.
5. **If world sensing is denied:**
   - Place a base in front of the person, about 0.45 m below eye level and 0.5 m ahead. Make it movable with `ManipulationComponent`, then anchor it with a `WorldAnchor`, which needs no permission.
   - A table `AnchorEntity` works without permission too. The model can be a child of it, and RealityKit can convert gesture rays into the entity's space, but that anchor cannot be persisted.

**From room to voxels.** The model root is:

`room_from_root = anchor · R_yaw · S(s) · B`

- `s` is metres per voxel.
- `B` maps Froxel's Z-up cells to RealityKit's Y-up frame as (x, z, −y), the same mapping glTF export uses.

Rays coming from the hands go back through `root_from_room` into Froxel world cells. From there they enter the existing code:
- `Session::pointer` (`src/state/pointer.rs`)
- `Session::ray_to_local` and `object_to_world` (`src/state/objects.rs:663-692`). These already apply each object's translation and the bone pose (`skin_delta`).
- Objects with a rotated file orientation are already stored in world cells (`Volume.rot`), so they need nothing extra.

Room scale is **uniform only**, so the voxel-stepping `raycast` (`src/state/geom.rs:543`) and the face normals stay valid. The table top is Froxel's z = 0. `ground_hit` (`geom.rs:239`) already turns a miss over empty ground into a first-layer cell at z = 0, so the first brick needs no special case.

**Picking a face and the build limits.**
- A `Hit {cell, normal}` comes from `pick_for_stroke`. `place()` adds the normal for Add, and Remove and Paint use the hit cell itself.
- The editable space is a build box, default 48³ cells (0.96 m at 2 cm). It is drawn as a faint wireframe only while a hand is inside it.
- Edits outside the box are refused, and so are edits below z = 0, so nothing goes into the table.

**When things go wrong:**
- **Tracking lost** (`WorldAnchor.isTracked == false`, or a provider state event): freeze editing, cancel any stroke, dim the model to 50 %, and show "Hold still, finding your table". Resume when tracking returns. Any drift is reported, never silently corrected.
- **Table moved:** while a table plane is visible, compare its height with the base. If they differ by more than 2 cm, or by more than 3 cm sideways at the edge, offer "Re-seat on table". Re-seating creates a new anchor and is a placement change, not an edit to the document.
- **Coming back later:**
  - Save a placement record outside the `.vox` file: anchor UUID, yaw, scale, offset and the document's recovery identity, which is `identity` in `src/state/recovery.rs`.
  - On launch, wait up to 5 s for that UUID in `anchorUpdates`. If it does not arrive, ask the person to place the model again.
  - `.vox` files and recovery copies never contain room data.
- **Occlusion:**
  - The model sits on the table, so the table never covers it.
  - Optionally, scene reconstruction with `OcclusionMaterial` can hide the model behind mugs or a laptop.
  - Whether the person's hands appear over the model in mixed immersion is [D]. Draw the cursor as a 3D marker that does not depend on depth.
- **Privacy:** no camera frames, and no hand or room data stored or sent. Plane geometry is used only during placement. The usage strings explain this.
- **Safe reach near a real table:**
  - Edits never require touching the table.
  - In direct mode the cursor sits 6 cm ahead of the pinch point, and it is clamped to at least 2 cm above z = 0. Fingers therefore stay above the surface.
  - An amber edge appears when a fingertip comes within 3 cm of the table plane.

## 3. Hand interaction

**Two input layers:**
1. **System gestures (default, no hand-tracking permission).**
   - The build box is a single entity with an `InputTargetComponent` and a box `CollisionComponent`, and `SpatialEventGesture` is attached to it. There are no per-voxel entities and no per-chunk colliders.
   - An indirect pinch gives `selectionRay`; Rust casts it against the voxels.
   - A direct pinch gives `location3D`; Rust uses it as a short ray along the hand's forward direction from `inputDevicePose`.
   - Because gaze is hidden, the preview starts at pinch-down.
2. **Joint tracking (opt-in, `handTracking` permission).**
   - The cursor is the midpoint between thumb tip and index tip, read with `handAnchors(at:)` at the display time.
   - It gives a hover preview before the pinch, and is precise for small voxels.

**Choice:** ship system gestures in the first build. Joint tracking is an "Precise hands" toggle that turns on only after the person grants permission.

**Hand-tracking filters (joint layer):**
- A One-Euro filter on the cursor, roughly min cutoff 1 Hz and β 0.02.
- Pinch hysteresis: closed below 1.5 cm between fingertips, open above 3.0 cm.
- The selected cell changes only after the cursor is 0.25 cell past the boundary.
- A hand with `isTracked == false`, or fingertip joints not tracked for more than 150 ms, counts as a cancel, not a release.

**State machine.** Each state calls an existing `Session` function.

| State | Enter on | Action |
|---|---|---|
| Idle | — | Joint layer: `hover` updated on each frame (`raycast` / `ground_pick`) |
| Armed | pinch down inside the box, hand speed below 1.5 m/s | `checkpoint()`; ghost cells only |
| Stroking | held 80 ms, or moved at least 1 cell | `begin_stroke`, `apply_stroke` on each move; Line/Box tools show a ghost |
| Commit | pinch up | final `apply_stroke`, then `stroke = None`, `commit()`, giving one undo step |
| Cancel | tracking lost, second hand pinches, or the person exits | `cancel_stroke()`, which restores `take_pending`, exactly as the phone does when a second finger arrives (`pointer.rs:210`) |
| Transform | both hands pinch on the box | rotate on the table plane (15° snaps), move in the plane, scale with snaps; changes only the room placement |

- **Tap versus stroke:** a release before 250 ms with less than one cell of movement places one cell. Armed-then-released that quickly still commits that one cell.
- **Paint and Erase** are the existing `ToolMode` Paint and Remove. The palette sets them, and `paint_slot()` supplies the colour.
- **Undo and Redo** are palette buttons that call `Session::undo`/`redo` (40 steps). There is no custom undo gesture.
- **Transform has its own short history** (last 10 placements), kept apart from the document's undo.

**Avoiding accidental edits:**
- The Armed delay and the speed gate above.
- No edits while the palette or a window has focus.
- A "Lock edits" toggle.
- Every commit ends with a 200 ms flash that tints the new cells.

**Comfort and accessibility:**
- Work at table height; the person turns the model instead of reaching. Indirect pinch lets hands rest in the lap.
- System gestures also work with Pointer Control, Dwell Control, trackpad and keyboard. Apple asks apps to keep such alternatives (setup page above).
- Undo, redo, tool and colour have keyboard shortcuts.
- **Left-handed use:** a dominant-hand setting chooses which hand strokes and which hand holds the palette. `chirality` comes from both layers.
- **System gesture conflicts:** never assign meaning to a palm-up pose, which visionOS reserves for its own controls. Ignore joint pinches while a system event is running on a window.

## 4. Froxel code paths and the Swift/Rust boundary

**Where each concern lives in the code:**

| Concern | Code |
|---|---|
| Session | `Session` (`src/state/mod.rs:1177`): objects, `palette`, `materials`, `mesh_epoch` |
| Editing and undo | `transaction`, `checkpoint`, `commit`, `take_pending`, `undo`, `redo` (`src/state/objects.rs:773-1232`); `Deferred`/`Slot` large-object checkpoints (`src/state/history.rs`) |
| Picking | `pick_object`, `local_ray` (`src/state/pick.rs:202-232`); `pick_for_stroke`, `ground_pick`, `place` (`pointer.rs:583-645`); `raycast` (`geom.rs:543`) |
| Meshing | `mesh::CHUNK = 16`, `chunk_key`, `mesh_listed`, `Vert` (52 bytes) (`src/mesh.rs`); `ChunkIndex::update` (`src/gpu.rs:740`), which rehashes only the chunks a logged edit touched |
| Materials | `Material` (roughness, metallic, emission, transparency, ior) (`mod.rs:482`) |
| `.vox` files | `open_vox`, `save_document_to` (`src/state/files.rs`); `save_scene` (`vox/write.rs:709`) |
| Recovery | `Recovery::flush` (`recovery.rs:445`). Its `update` needs an `egui::Ui`. |
| Everything else | `remote::apply(session, method, params)` (`src/remote.rs:317`), which goes through the `OPS` registry |

**Proposed boundary: a C ABI static library, `froxel_core`.**
- Build a `staticlib` from the same crate behind a `visionos-core` feature. The feature leaves out eframe, wgpu, rfd and candle.
- egui is pure Rust and can stay, because `Session` uses its types.
- The crate's only `[lib]` today is a `cdylib` gated on `android-lib`, so this needs a second lib configuration or a small `froxel-core` crate.

| Function | Implementation |
|---|---|
| `fx_new`, `fx_open(path)`, `fx_save(path)` | `files.rs` |
| `fx_pointer(phase, origin, dir, tool, mode, slot)` | Builds a `PointerInput` and calls `Session::pointer`. Phase `cancel` calls `cancel_stroke`. |
| `fx_hover(origin, dir) -> {cell, normal, ok}` | `pick_for_stroke` |
| `fx_undo`, `fx_redo` | `Session` |
| `fx_call(method, json) -> json` | `remote::apply` (palette, `set_voxels`, `fill_box`, …), keeping MCP parity |
| `fx_dirty_chunks(since_epoch) -> [(object, key, hash)]` and `fx_chunk_mesh(object, key, out)` | `ChunkIndex` and `chunk_hash`, moved from `gpu.rs` into a wgpu-free module; `mesh_listed` |
| `fx_recovery_tick`, `fx_flush` | `Recovery` with a headless tick; flush when the scene goes to the background |

**Threading.**
- One Rust worker owns the `Session`. Swift sends commands through a serial queue.
- After each commit, the worker produces vertex and index buffers for only the dirty chunks, as positions, normals and a palette UV.
- On the main actor, Swift copies them into one `LowLevelMesh` per chunk with `withUnsafeMutableBytes`. That is one entity per 16³ chunk and never one per voxel.
- Chunk vertices are in Froxel world cells. The single root entity carries the room transform.
- **Materials:** a 256×1 palette texture with per-vertex UVs, as the menu export already does. The colour path through PBR versus ShaderGraph is [D]. Metallic, emission and glass show as their base colour in the MVP.

**One document state.** The Rust `Session` is the only document; Swift holds only meshes and the room placement record. Save, recovery and desktop opening use the existing writer unchanged.

**Tests:**
- **Rust, on the host:**
  - A ray replay test: recorded hand rays in, then `fx_pointer`, compared with the expected cells and undo steps.
  - A boundary test checking that `fx_chunk_mesh` equals `mesh_cells` for the same object.
  - A `.vox` round trip.
- **Swift, in the simulator:** XCTest on the state machine with synthetic events.
- **Device:** the script in section 5.

## 5. Prototype stages, acceptance criteria and risks

**Stages:**
- **P0 — Rust core on visionOS.** Build `froxel_core` for `aarch64-apple-visionos-sim` and the device. A stub Swift app opens a `.vox` and shows its chunks in a volume.
- **P1 — Table spike.** Mixed space, plane selection, confirm, `WorldAnchor`, and a static 16³ model.
- **P2 — Building.** System-gesture state machine, Add/Remove/Paint, palette, undo, save and recovery.
- **P3 — Precise hands.** Opt-in joint cursor, hover, filtering.
- **P4 — Robustness.** Re-entry, a moved table, occlusion, denied permissions, comfort.

**Acceptance criteria:**

| Criterion | Target |
|---|---|
| Base height vs a physical 10 cm ruler | Within ±3 mm |
| Confirm to first brick | Under 15 s |
| Anchor drift after walking a full circle at 1.5 m, then 10 min | Under 5 mm |
| Anchor restored after relaunch in the same room | Within 1 cm in at least 9 of 10 trials |
| Pinch release to voxel visible | At most 2 frames (90 Hz), p95, on a 32³ model |
| Main-thread mesh upload on a dense 128³ object | At most 4 ms |
| Intended face hit, 2 cm voxels at 40–70 cm | Direct/joint: at least 95 %. Indirect: at least 90 %. |
| Accidental commits in a scripted 10-minute session | 0 |
| Thermals and frame rate over 20 minutes | No drop below 90 fps, no thermal warning |
| Saved `.vox` on desktop | Same voxel count; `froxel voxrt` passes; no room data in the file |
| App killed mid-session | Recovery copy offered and correct |

**Device test script (Vision Pro, one person):**
1. Fresh install and launch. Pick a document, then "Build on table". The immersive space opens, and the world sensing prompt appears only now. Deny it, check that the fallback base appears in front of you, then grant permission in Settings and relaunch.
2. Look at the desk. Check that the table plane is highlighted, pinch to place, rotate by 15°, choose 2 cm and confirm. Lay a ruler against the base edge.
3. Build a 5×5 base by tapping. Draw a 3-high wall with a stroke, then paint one face blue and erase one cell.
4. Pinch with the second hand mid-stroke and check that the stroke is cancelled and the voxels are restored. Then rotate and scale with two hands.
5. Undo ×3 and redo ×1, checking the cell counts.
6. Walk all the way around the table. Crouch, and check the anchor holds and occlusion behind a mug.
7. Enable "Precise hands" and grant the hand prompt. Check hover, add 20 single cells at precise spots and record the misses.
8. Cover the cameras briefly, then dim the room. Check that edits freeze and resume. Recentre with the Digital Crown.
9. Physically move the desk 5 cm and check the "Re-seat" prompt.
10. Save as `Desk.vox`. Kill the app, relaunch, and check the anchor is restored and the recovery copy is offered.
11. Copy the file to a Mac, open it in desktop Froxel, compare the counts and run `froxel voxrt`.

**Simulator coverage:** the Rust core, the immersive space opening, chunk rendering, system-gesture events through simulator input, palette, undo, save and recovery, and the placement fallback. Device only: planes, hand joints, anchor persistence, occlusion, accuracy, latency and comfort.

**The first experiment that could sink the plan (run it in P1, before P2):** a static 32³ grid of 2 cm voxels on a real table.
- Measure face-hit accuracy with system indirect pinch, using only `selectionRay` with no hover, against direct pinch.
- Also measure `LowLevelMesh` latency from pinch to visible on one chunk.
- If indirect accuracy is below 80 %, or latency is above 3 frames, the default input must move to the joint cursor or larger voxels. If both fail, revisit Compositor Services.

**Risks:**
- No hover without permission, so targeting may be blind [D].
- The vertex-colour path in RealityKit materials [D].
- Hands covered or not covered by content in mixed immersion [D].
- Anchors not restored in changed lighting [D].
- egui and other dependencies failing to build for visionOS [H].
- Main-actor cost of copying meshes on big edits [H].
- `Recovery` is tied to egui and needs a headless path.

## Recommendation

Build a native SwiftUI app with a **mixed ImmersiveSpace, RealityKit and ARKit**, around one Rust `Session` behind a small C ABI.
- One `LowLevelMesh` per 16³ chunk.
- A single input box using system gestures by default, with opt-in joint tracking for precision.
- The table location is a persisted `WorldAnchor`, never stored in `.vox`.
- Reuse `Session::pointer`, `cancel_stroke`, `commit` and undo exactly as the phone does.

Run the accuracy and latency spike first.

## Backlog

1. Add the `visionos-core` feature and `staticlib` build, excluding eframe and wgpu; check rhai and egui build for `aarch64-apple-visionos`.
2. Move `ChunkIndex` and `chunk_hash` out of `gpu.rs` into a wgpu-free module, without changing behaviour (`tests/gpu_chunks.rs`).
3. Write the C ABI (`fx_*`) and its host tests: ray replay, mesh equivalence and round trip.
4. Give `Recovery` a headless tick, with a flush on background.
5. Create the Swift app shell: document window, mixed ImmersiveSpace, Info.plist usage strings.
6. Placement: plane filter, confirm step, `WorldAnchor`, placement record, re-entry, re-seat.
7. Run the P1 spike and record the measurements in `docs/`.
8. `LowLevelMesh` chunk renderer with the palette texture; settle the material path.
9. System-gesture input box and the state machine, with XCTests.
10. Palette: colours, Add/Paint/Erase, Undo/Redo, Lock, dominant hand, scale.
11. Opt-in joint cursor: filtering, hysteresis, `handAnchors(at:)`.
12. Two-hand transform of the placement, with its own history.
13. Tracking loss and permission states; optional occlusion.
14. Run the device test script, measure the criteria, write the results.
15. Update the visionOS section of `docs/development-plan.md` to replace the window-first route with this one, and keep the iPad compatibility build as it is.

**Gaps I could not verify:**
- Which ARKit providers the 27.2 simulator supports.
- The members of the `SpatialEventCollection.Event.Kind` cases.
- How Compositor Services handles hands in mixed immersion beyond its abstract.
- Exact hand-tracking rates and latency.

All of these are device or [D] items.
