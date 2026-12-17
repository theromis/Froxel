# Vision Pro tabletop: 0.8.0 spatial editor track

Progress log for the second native Vision Pro step: the model library on the
table, the two-hand grab, the hand dock, brush size and mirror, files, USDZ,
and device build readiness. The first step (placement, hand editing, the C
ABI) is `docs/research/visionos-rust-progress.md`.

Labels: **[host]** Rust tests on the Mac; **[sim]** the visionOS simulator
(no hands: SYNTHETIC joints and synthesized system pinches); **[device]**
needs a Vision Pro. Nothing here has been seen on real hardware.

## Rules kept

- Rust `Session` is the only editor core. Every new decision (grab, dock,
  brush footprint and clipping, mirror plane, library opening, file naming,
  USDZ) is in `src/tabletop/` or `src/state/tabletop.rs`; Swift passes
  numbers in and draws what Rust reports.
- The C ABI was version 3 (`FROXEL_TT_ABI_VERSION`) for this track; `ffi.rs`,
  the header and `FroxelRuntime` changed together, sizes are checked on both
  sides. R7 (`visionos-rust-progress.md`) took it to version 4.
- `src/state/library` now supplies the shared list (see "Integration").

## Milestones

### 2026-12-16

1. **Library on the table [host][sim].** `src/tabletop/library.rs` lists the
   editor library's nine starters in the editor's order (Frog, Alpine,
   Porcini, and the six scripted ones) and opens one with
   `Session::open_library_copy`: an unsaved copy with no path, so a save
   never writes into the bundle. With unsaved changes it is refused
   (`FX_ERR_STATE`) and the window asks "Replace the unsaved model?" (Save
   first / Discard changes / Cancel). The model is fitted to 0.3 m across
   (cell clamped to 0.5–8 cm) and the placement epoch rises so the shell
   re-anchors. Scripted starters run with a 30 s limit.
2. **Two-hand grab [host][sim].** `src/tabletop/grab.rs`. A second pinch
   while the first is held (system pinches or tracked hands) cancels the
   first hand's stroke (its cells go back) and holds the model: the
   similarity of the two grip points on the table level moves, turns (about
   the vertical) and scales it (cell 0.5–8 cm). Release commits the new
   placement (epoch + 1, `FX_OUTCOME_MOVED`); a lost hand, tracking loss,
   mode change, Undo, unplace or the app going inactive restores the start.
   The grab is not an edit and adds no undo step. Pinches older than 20 s do
   not pair, and a third pinch does nothing.
3. **No accidental painting [host][sim].** A hand that is closed when it
   becomes the only hand edits nothing until reopened; a hand carrying the
   dock never edits; a pinch on a dock item is `FX_OUTCOME_PICKED`; a
   system pinch while a tracked hand is seen is ignored (no double edit).
4. **Hand dock [host].** `src/tabletop/dock.rs`. With a palm turned to the
   eyes (palm normal from wrist and the index and little knuckles; shown at
   cos ≥ 0.6, hidden below 0.35) eight swatches around the active slot and
   size −/+ and mirror X/Y float 6 cm above that palm. The other hand's
   fingertip hovers (1.4 cm) and pinches an item. Drawn by
   `ChunkRenderer.showDock`. Not exercised in the simulator self-test: the
   synthetic skeleton has no palm pose yet (`withPalm` exists for it).
5. **Brush size and mirror [host][sim].** Size 1–8 is a cube footprint along
   the hit face (`tabletop_footprint`), clipped to the build box after each
   stamp (`tabletop_clip`), shown as the target box's extent
   (`brushMin/brushMax`). Mirror X/Y writes through the editor's
   `viewport_mirror` about the model's centre (or the build focus when
   empty). Window: a Stepper and a segmented picker; dock: −/+ and X/Y.
6. **Save and reopen [host][sim].** `save_in(folder)` writes the document's
   own file when it lives in that folder, otherwise the first free name
   (`Frog copy.vox`, `Tabletop 2.vox`, case-insensitive); it never replaces
   another file. Reopening gives the same cell count.
7. **USDZ export [host][sim].** `src/tabletop/usdz.rs`: one USDA root layer,
   one `Mesh` and `UsdPreviewSurface` per palette slot (sRGB to linear),
   Y-up metres at the table scale, about the model's base centre, packed as
   a stored zip with 64-byte-aligned data. Written by Rust under a free name
   in Documents and offered by a `ShareLink`. RealityKit loads it in the
   simulator (below).
8. **Device build readiness [host].** The device Rust library
   (`aarch64-apple-visionos`, release) and the app (`generic/platform=visionOS`,
   Release, `CODE_SIGNING_ALLOWED=NO`) build; the product is
   `target/visionos-xcode/Build/Products/Release-xros/FroxelTabletop.app`.
   Not signed, not installed, not run.

## Results (2026-12-16)

- `cargo test --bin froxel ... tabletop` **[host]**: 55 passed.
- Full suite (`-- --skip ping_round_trips`, `target/vision-integrated`)
  **[host]**: 1064 passed, 0 failed, 5 ignored.
- `cargo fmt`: applied; only this track's files changed.
- Simulator build (the steps of `visionos/build-simulator.sh` under one lock,
  Debug, unsigned): no errors.
- Launch on simulator `23BB8FD6-A07D-45B9-A01B-C9726272B8EA` (visionOS 27.2)
  with `-froxel-selftest` **[sim]**. An earlier `com.lonje.froxel.tabletop`
  was running there with a "Recover unsaved work?" prompt; to leave its
  container and recovery files alone this build was installed as
  `com.lonje.froxel.tabletop.spatial080` (`PRODUCT_BUNDLE_IDENTIFIER`
  override, separate container). Self-test lines:

  ```
  library-list entries=9 names=Frog,Alpine,Porcini,Lily Pad,Hollow Log,Clustered Tree,Faceted Boulder,Gabled Cottage,Plank Dock
  library-open epoch=0->1 cells=2122 cell=0.015 unsaved=true chunks=11
  grab-begin grabbing=true cells=2122
  grab-end moved=(0.1, 0.0, 0.05) scale=1.25 epoch=2 undo=0 cell=0.01875
  brush-mirror size=2 mirror=x at=0.0 added=12 undo=1
  library-save file=Frog copy.vox unsaved=false
  library-reopen cells=2134 expected=2134 same=true
  usdz file=Frog copy.usdz bytes=463546 realitykit=loaded meshes=11 extents=(0.58, 0.36, 0.41)
  hands-hover SYNTHETIC target=(-3,-1,0) edited=0
  hands-tap SYNTHETIC added=1 undoSteps=1
  hands-stroke SYNTHETIC added=6 undoSteps=1
  hands-lost SYNTHETIC during=+4 after=+0 final=+0 undoSteps=0
  hands-mode SYNTHETIC added=0
  hands-duplicate SYNTHETIC claimsIndirect=true added=0
  ```

  The grab is synthesized system pinches (two ids), not
  `SpatialEventGesture` events; real two-finger input in the simulator
  (Option-drag) was not tried. Screenshot of the end state:
  `target/spatial080-shots/hands-hold.png` (not checked in).
- Confirmed in the integration test: the original 20-cell span at
  0.01875 m is 0.375 m. The mirrored edit near the build-box corner
  extends the occupied bounds to 31 × 19 × 22 cells in USD axis order.
  The exported vertices and RealityKit agree at 0.58125 × 0.35625 × 0.4125 m.

## Gaps and next steps

- **[device]** Everything with real hands: pinch thresholds, the grab feel
  (scale sensitivity, jitter of two grip points), the dock's palm-facing
  thresholds and item spacing, hover radius. No Vision Pro here.
- **[sim]** Try the simulator's two-pointer input for a real two-pinch grab.
- Brush size applies to Add/Paint/Erase taps and strokes alike; there is no
  sphere shape yet.
- Grab turns about the vertical only (the table level), by design.
- USDZ has no textures and no animation; `Frog copy.usdz` round trip is checked by RealityKit loading,
  not by Quick Look or `usdchecker` (not available offline here).
- Device: signing team, provisioning, and the entitlements for hand and
  world sensing on hardware; then install, anchors, tracking loss.

## Integration

The desktop and spatial editors now use the same 14 starters and the same
recipe and script loaders in `src/state/library`. External catalogs and
personal files are excluded from the bundled list. The simulator self-test
also presents a synthetic left palm and pinches Size Up with the right hand.

Integration check on the visionOS simulator, 2026-12-16. The app reported
14 models, moved Frog by 0.10 m and 0.05 m along the table and scaled it
by 1.25. A mirrored brush added 12 cells. VOX reopened with all 2134 cells
and RealityKit loaded 11 meshes from the USDZ. Synthetic hands displayed
12 palm controls and increased the brush to size 2 without painting.
The separate Rust round trip reopened Pine Grove in the desktop editor
core with all seven instances linked. New and Open now offer the same
unsaved-work choices as the library. Failed opens retain the visible model.
