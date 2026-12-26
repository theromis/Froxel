# Changelog

## Unreleased

### Added

- Desktop workspaces, a searchable Inspector with favorite sections and
  automatic or locked tabs, and bottom drawers for scripts and animation.
  Open Commands with Ctrl+K or Command+K. F10 toggles the interface.

### Fixed

- The scripted lily pad bridge example retains its origin when regenerated
  or resized. Its old VOX file lacked the generator frame metadata.
- Render mode and `render` with `gpu` draw with parallel rays when
  Orthographic is on, the same picture as on the CPU. They drew it in
  perspective without saying so.
- An orthographic render with an open aperture shows the whole model. A close
  view lost the part nearest to the camera, up to a black picture.
- An orthographic render of strands has no dark spots. The rays started
  thousands of voxels away, too far to meet a strand exactly.
- `showBones`: a close orthographic `render` or `model_view` shows the joints
  in the near part of the model too.
- `model_view` with a whole `pixelsPerVoxel` draws every voxel that many pixels
  wide and high. Where the model's width was odd and the picture's even, or the
  other way round, some columns of voxels were missing and others were drawn
  twice. In that case `export_sprites` without `antialias` drew the model a
  pixel too wide.
- `render`, `model_view`, and Render mode show the whole of a large scene. A ray
  ended after 384 voxels, so a field 400 voxels wide lost its far half under a
  high tower.
- Equal steps and walls have equal shadows in a render, the same on the CPU and
  on the GPU. With the sun at round angles, as it is by default, the edge of a
  shadow was a voxel wider in some places than in others.
- A scene with lamps has the same noise for the same `seed` on the GPU as on the
  CPU. The GPU picked other lamps for its samples.
- Frame All, and opening a file, show the whole of a wide scene. The camera
  went back 800 voxels at most, too near for a scene wider than about 500. It
  goes back 2,000 now, as far as the mouse wheel takes it.
- The window shows what is more than 4,000 voxels from the camera. After MCP
  `set_view` with a large `distance` a wide scene was not there.
- The window's view from far away, as of a scene 400 voxels wide, is exact: a
  wall hides what stands a few voxels behind it, and the pointer takes the voxel
  it is over.
- In an orthographic view of the window, and from more than 400 voxels away,
  the tools and the mouse reach the model. The pointer missed every voxel, so
  the Brush drew on the ground and a click picked nothing. A click of the
  Strand tool took a point up to 30 voxels away.
- Windows, 32-bit: Froxel starts where it draws with Direct3D 12. It ended
  right after the start with "The parameter is incorrect".
- Froxel keeps running while its window cannot be drawn to, and tries again
  every second. It ended with "Invalid surface", on Windows for example when it
  was started without a desktop.
- Windows: Render mode uses the GPU on a PC without a Vulkan driver, where
  Froxel draws with Direct3D 12. It used the processor there, because the older
  shader compiler of Windows refused the path tracer.
- Render: a scene with emissive voxels gives the same picture for the same
  seed every time the program runs, on the CPU and on the GPU. The lamps stood
  in an order that changed with every start, and the noise changed with it.
- Render mode and `render` with `gpu` use every lamp. Only 4,096 lit faces
  counted, so a scene with more of them, such as a large lit ceiling, came out
  darker than on the CPU.
- Save Render, pressed right after a change, saves the new picture. It was
  cancelled or, where the processor draws Render mode, saved the picture from
  before the change.
- Render mode starts a new frame for another Sun colour and, on the GPU, for
  ACES tonemap. The old one stayed until something else changed.
- Render mode: Adaptive works in the first frame after the start, and in a
  frame that goes on after Samples is raised. Such a frame could trace every
  pixel up to Samples, as if Adaptive were off.
- Render mode on the GPU: a finished frame that goes on after Samples is raised
  ends with its bloom and Open Image Denoise. It lost both.
- Render mode: no brighter line runs across the picture. Where the GPU traced a
  frame in several parts, up to seven rows at the edge of a part could take
  every sample twice.
- Render mode: the picture fills many times faster on a display of 75 Hz or
  less, and it stays whole while the view turns if the GPU traces it in about
  40 ms. The window took the display's pace for the GPU's and could trace as few
  as 32 rows at a time, and a turn left the rest black.
- The same model gives the same picture and the same file every time in these
  places too, where the order of the voxels decided: a bevelled `.glb`,
  tileset, or preview, a USDZ of Froxel Space, a skin whose axis is `auto`, a
  part that a pose turns (`render` and `model_view`), `preview` and
  `export_sprites` where two faces meet on a pixel, `place_joints` across a
  gap, and an edit that paints one block of a scaled linked copy in several
  colours.
- `preview` in perspective from far away, as of a scene 400 cells wide: a face
  no longer shows through a nearer one a few cells in front of it.
- `preview` markers: a marker counts as hidden only when the model covers it.
  In an orthographic view, as in the `game` preset, the outline of a collision
  box came out dashed on faces in full view, and from far away in perspective a
  marker showed through a wall in front of it.

### Changed

- In the desktop app, Render mode shows the processor's frame while the GPU gets
  ready, when that takes longer than half a second. On a Windows PC without a
  Vulkan driver, where the GPU is used now, it takes up to half a minute. Save
  Render waits for the GPU's frame.
- Render mode on the processor keeps the edit view until the first sample is
  whole. The picture started black and filled from the top.
- Render mode and `render` with `gpu` are about 10 to 20% faster on a Mac.
- On a computer, a graphics error's reason is printed to the terminal.
- Render mode uses the processor where the GPU is only software, as in most
  virtual machines. Windows' software GPU works on the path tracer for minutes
  and leaves the picture black, so `gpu` of `render` is an error there.

## 0.9.0 – 2026-12-24

### Store notes

- Save As asks for the name and the folder, and can make a new folder. The app
  opens in the folder you used last.
- Tools and menus: a press on a menu or a list no longer draws on the model
  under it, and every language in the Language list can be chosen.
- Messages, hints, and reports are translated into all 23 languages.
- Glass looks the same on every GPU, and Regenerate runs a script right after
  you type in it.

### Added

- Froxel runs in a web browser, at <https://theromis.github.io/Froxel/app/>,
  on the device and without a server: the editor, scripts, the model library,
  Sprite Studio, mesh import, glTF export, and Render mode, on the GPU where
  the browser has WebGPU. Files are kept in the browser's storage, and
  **File > Download** hands them out. `python3 tools/build_web.py --serve 8080`
  builds the page and opens it on this machine ([docs/web.md](docs/web.md)).
- Phones and tablets: Save As, in the Scene sheet, asks for the name and the
  folder, with a button for a new folder; the first save of a model asks the
  same. On Android 11 and newer the folders are `Documents` and `Download` and
  everything inside them, on Android 7 to 10 and on iOS the app's own folder.
  The Scene sheet opens the folders too, and the app begins in the one used
  last.

### Fixed

- Android: saved models, renders, and exports go to a folder you can open:
  `Documents/Froxel` on Android 11 and newer, and
  `Android/data/com.lonje.froxel/files/Documents` on Android 7 to 10. Before,
  they were in the app's private folder, which no file manager shows. Files
  saved by an earlier version move there on the first start. The Scene
  sheet and the message after a save or an export name the folder
  ([issue 9](https://github.com/theromis/Froxel/issues/9)).
- The status line is translated: its messages after an operation, its
  hints, and its errors from the panels' fields were English in every
  language (on a phone or tablet even the idle hint). Sprite Studio's and
  the Model Library's messages, a phone's file prompts, and two file dialog
  titles are translated too. MCP `ui_inspect` still reports the status in
  English.
- The reports under Measure sheet and Pixelate views, the reasons a save is
  refused, and the reasons the model check gives are translated too. MCP
  replies stay in English.
- A press on a menu, a list, or a window that lies over the model no longer
  draws on the model under it, and a press beside an open menu only closes
  the menu.
- Tab switches between Model and Object mode every time. It also moved the
  keyboard to a button, which then took the next keys.
- Ctrl+C, Ctrl+X, and Ctrl+V copy, cut, and paste the selected voxels on
  Windows and Linux. Only the Edit menu did.
- Render mode: glass is computed the same way on every GPU. The shader took a
  power of a negative number, which graphics drivers may answer differently.
- Open Recent lists the models that were opened. **Export Models…**, a contact
  sheet of files, renders of files, a project's build, a scene bake, and
  `froxel run` put theirs there too.
- The Inspector's rows and the Model Library's cards fit with the bundled
  font too, which Windows, Linux, and the phones use. Some were wider than
  their panel, more of them in languages with long words.
- The Edit and Render switch stays inside the view in every language, and a
  press on the end of a long word in the switches no longer draws under it.
- **Regenerate** right after typing in the Script field runs the script. The
  first press only checked it.
- MCP, scripts, and `froxel run` refuse a cell or a size beyond 1,000,000 with
  a message. Such numbers wrapped, could slip past a tool's own limits, and
  ended in an internal error. A render that failed inside no longer leaves its
  settings on the document.
- On a phone or tablet, a language in the upper part of the Language list
  (English among them) can be chosen again: a tap on it closed the menu
  without picking it, so the interface stayed in the language chosen before.

## 0.8.2 – 2026-12-22

### Fixed

- Froxel Space: picking a model from the library, opening a file or recovering
  work opens the table and puts the base beside the window. Before, nothing
  showed until "Build on a table" was chosen, so the list and the "Save first"
  and "Discard changes" buttons seemed to do nothing.
- Froxel Space: a library model you have not edited is replaced without a
  question about unsaved changes. The list marks the model on the table, and
  the status line is always in view.
- Froxel Space: leaving the table and opening it again, or picking a model in
  between, could leave the model see-through and locked. While the table is
  being looked for, "Place again" puts the base down anew.
- The Model Library's cards fill the row on a large phone; an empty strip was
  left beside them.
- The Inspector no longer draws two lines in a row for a model without bones.
- `froxel.exe` starts on a Windows without the Visual C++ runtime; it is linked
  in.

## 0.8.1 – 2026-12-18

### Added

- The phone's Render mode has a Sun button: its sheet sets the sun's
  strength, azimuth, and elevation, and the sky's strength.

### Changed

- A new document has a sun (intensity 2) over a sky at half strength, so a
  render shows each cube's lit and shaded faces and a shadow. Before, the sun
  was off and the sky lit every face nearly alike. MCP, Rhai, and
  `froxel run` renders that leave `sunIntensity` and `skyIntensity` out
  change with it; `sunIntensity: 0` and `skyIntensity: 1` give the old light.
  The edit viewport and `preview` look as before.
- The starter tree's crown is a calmer green.

### Fixed

- On narrow phones the Save Render button no longer runs past the edge in
  languages whose Denoise label is long.

## 0.8.0 – 2026-12-17

### Added

- MCP `list_library` and `insert_library`, and Rhai `list_library()` and
  `insert_library()`: the Model Library's starters, with their parameters
  and ranges, inserted into a scene with parameters and a cell to stand on;
  `dryRun` gives a model's size before it is placed.
- `objectPivots` on `export_mesh` (Pivot per object in the Export section):
  with one mesh per object, each node stands at its object's bottom centre,
  so a scene of props imports into a game as nodes it can move one by one.
- `set_marker` takes `space: "world"`: a point, connector, or box in world
  cells, shifted by the marker object's own position.
- MCP `check_model` and `repair_model`, and Rhai `check_model()` and
  `repair_model()`: the Model check section's findings (disconnected parts,
  pockets, hollows, asymmetry) and its repairs (remove stray voxels, keep
  the largest part, fill pockets) without the window, a repair checked
  afresh, shown by `dryRun`, and applied as one undo step.
- Projects: a `froxel-project.json` of output recipes with paths relative
  to it, MCP `project_status` and `build_project`, and the Project section.
  Outputs are fresh or stale by content hashes, so a project moved to
  another computer keeps its state and rebuilds in its new folder.
- Tilesets: MCP `export_tileset` and the Export section's Export tileset…
  write objects as grid tiles (one glb node per tile at its origin, optional
  collision boxes, a `.tileset.json` manifest), and the Godot add-on's
  `mesh_library.gd` makes a GridMap MeshLibrary of it.
- Export profiles and mesh budgets: `profile` on `export_mesh` and
  `export_models` (`desktop`, `mobile`, `web`, or a saved `.json`), and
  `budget` limits on triangles, file size, and texture side, reported in the
  reply or refused when strict. The Export section has Profile (Load…,
  Save…) and Budget. See docs/export-profiles.md.
- Refresh on save for the Godot and Blender bridges, opt-in: the client
  imports the document again when Froxel saves it (or when the input of
  `froxel bridge` changes on disk), keeps the parameters it edited when the
  save changed them too (or takes Froxel's, by On Conflict), and names the
  conflicts. The bridge protocol gains `status` and `export`.
- Clips timeline: the Clips section draws the selected clip's keys on a
  timeline with a playhead (click or drag), Play and Pause, and Loop; the
  viewport shows the clip's pose at the playhead, looping across the end
  without a hold. MCP and Rhai `pose_at_clip` pose the preview at a time.
- Clip key editing: click a key mark on the timeline to pick it, drag it to
  another time, or Delete key; MCP and Rhai `move_clip_key` and
  `remove_clip_key`, each one undo step.
- Clip interpolation: each bone of a clip moves Linear, Step, or Smooth (a
  curve through its keys that eases in and out of the ends), chosen on its
  row in the Clips section or with MCP and Rhai `set_clip_interpolation`;
  the glTF export writes `LINEAR`, `STEP`, and `CUBICSPLINE` samplers that
  play as the viewport shows. `MVAN` version 4 stores it.
- A pose moves joints as well as turning and scaling them: `set_pose` and
  the Pose section's Offset take an `offset` per bone, clips' translation
  keys are drawn in the viewport, `pose_at_clip`, and sprite sheets, and Key
  pose keys a moved joint's place.
- Inverse kinematics: the Pose section's Reach and MCP and Rhai `solve_ik`
  turn a bone's parents (2 by default) so its joint reaches a world point,
  bent toward an optional pole; a two-bone chain is solved exactly, a
  longer one by coordinate descent. One undo step; Key pose keys it.
- Walk cycle generator: the Clips section's Walk cycle and MCP and Rhai
  `walk_cycle` key a looping walk in place for two feet, every key an IK
  solve: feet slide flat on the ground and swing over an arc, the hips drop
  and bob, and the sizes follow the leg length.
- Reusable motions and retargeting: MCP and Rhai `retarget_clip` and the
  Clips section's Import clips… key a clip made on another rig (another
  `.vox`, or this document under a new name) onto this one, bones paired by
  name or a map, turns kept on top of each bind and rest, and moves grown to
  this rig's size.
- Sprite Studio character presets: Preset… and MCP `export_sprites`
  `preset` set an RPG (8 directions), top-down (4), 2:1 isometric (8), or
  side view (2) camera, frame, and rate, with the rest pose and every clip
  as rows. The studio offers 2 directions.
- Animated sprite previews: the Sprite Studio's Export animation… and MCP
  `export_sprite_animation` write the player's row and direction as an
  animated GIF, a lossless animated WebP or PNG, or an MP4 or WebM video
  through ffmpeg, frame for frame the sheet's pixels at its durations.
- Onion skinning: the Clips section's Onion skin outlines the parts and the
  skeleton at the clip's keys before (red) and after (green) the playhead,
  1 to 4 each way; MCP `set_view` `onionSkin`, `onionBefore`, `onionAfter`.
- View > Frame Selected (**.**) and Frame All (**Home**, Fn+← on a Mac
  laptop) aim the camera at the selection or at every shown object and keep
  the angle; a double click on an Objects row frames that object; MCP
  `set_view` `frameSelection`.
- The asset library docs list every built-in model's parameters with their
  defaults and ranges; a test keeps the table in step with the scripts.
- Model Library: **Stone Well** (stone courses shaded from a seed, posts, a roof, and a bucket), **Oak Barrel** (bulging staves, iron hoops, a board lid), and **Picket Fence** (posts, rails, and weathered pickets from a seed), each a parametric script; docs/asset-library.md opens with a sheet of every built-in model.

- Model Library **Island Hamlet**, a whole small location to start a level from: an island terrain with a beach, water, and a road to a cottage, and 32 pines standing on the ground as linked copies off the sand, water, and road. Its recipe is a list of MCP tool calls; edit the hidden pine to change every tree ([docs/scenes.md](docs/scenes.md#library-scene-kit)).

- Levels of detail for engine export: `export_mesh` and `export_models` `lod` (2, 4, or 8; the Export section's LOD) write the model on a coarser grid, scaled back to size, keeping each surface's colour; `lodFill` sets how full a block must be (0 keeps thin parts). Strands and skin are baked into the level's cells, and a rigged model's joints and clips shrink with it, so its animations play on the level. The reply compares each level's silhouette with the full model's. Measured over the library: 1/2 keeps 0.87 of the outline for 31% of the triangles, 1/4 0.74 for 9% ([docs/levels-of-detail.md](docs/levels-of-detail.md)).

- Scattered and brushed copies can stand on a terrain: `scatter_instances` `surface` (the Scatter copies section's On) drops each copy onto the top of another object's column, and `avoidSlots` (Avoid) keeps copies off chosen slots such as water or a road. The object brush paints onto the first column the pointer reaches ([docs/scenes.md](docs/scenes.md#scattering)).

- Froxel Space, voxel modelling on a real table with Apple Vision Pro, a free App Store app of its own (`com.lonje.froxel.space`). It runs the same Rust editor as the desktop: spatial editing with hand gestures, undo, `.vox` files, the model library, two-hand placement, a palm palette, brush size, mirroring, keyboard shortcuts, and static USDZ export, in Froxel's 22 languages. The release workflow builds, self-tests, signs, and uploads it. Tested in the simulator; testing on a physical Apple Vision Pro is pending.

- `froxel --version` (and `-V`) prints the version and exits (#7).

- Linked instances: place copies of a model that share one template, so editing any tree of a forest changes every tree in one undo step. Each copy keeps its own position, turn or flip, and recolor, and can be made independent. MCP `instance_object`, `set_instance`, `make_independent`, and `list_templates`, the same calls in Rhai, and the Inspector's Linked instance section. Files keep every copy's voxels for other readers and add the links in a new `MVLK` chunk, which reopens offline ([docs/scenes.md](docs/scenes.md)).

- Terrain: build a level's ground as rolling hills or an island, with water up to a level, sand at the shore, rock on steep sides, and roads that level the ground along polylines; deterministic from a seed, one undo step, and a rerun reshapes the same box. MCP `terrain`, Rhai `terrain`, and the Inspector's Terrain section ([docs/scenes.md](docs/scenes.md)).

- Seeded scattering: place linked copies of a model at random places in a box, with bounds for spacing (also from the copies already standing), quarter turns about Z, and whole-number scale; the same seed gives the same layout, a preview shows it first, and the whole scatter is one undo step. Scaled copies stay linked (`MVLK` version 2, written only when a copy is scaled). MCP `scatter_instances`, Rhai `scatter_instances`, and the Inspector's Scatter copies section, whose Brush paints linked copies along an Object mode stroke, previewed as boxes and placed as one undo step ([docs/scenes.md](docs/scenes.md)).

- Scene hierarchy: parent an object to another, group objects under an empty one, and ungroup, without moving anything; moving, turning, flipping, or snapping a parent takes its children along, and a parent that would make a cycle is refused. Snap an object to a grid or bring two connector markers together. MCP `set_parent`, `group_objects`, `ungroup`, and `snap_object`, the same calls in Rhai, and the Inspector's Hierarchy section. The Objects tree indents children under their parents; drag a row onto another object to parent it, or below the list to unparent. Files keep the parents in a new `MVHR` chunk; an empty group is saved as a one-cell empty model ([docs/scenes.md](docs/scenes.md)).

- Model Library scene kit: **Pine Grove**, a small environment of one pine and linked copies placed from a seed with a least spacing, plus **Sedge Tuft**, **Fallen Tree**, **Speckled Pebble**, and **Fluted Column** as parametric starters; search **vegetation**, **building**, or **prop**. Rhai `instance_count()` guards a script's `instance_object` for reruns.

### Changed

- Files keep working with 0.7.0, except what is new: 0.7.0 opens a 0.8.0
  file with its voxels, objects, bones, markers, and linear clips, but
  without linked copies (each copy stays an ordinary object), parents and
  groups, and clips that use Step or Smooth, and saving it there drops
  them. Keep 0.8.0 for files that use them.
- Framing on opening a file and MCP `set_view` `frame` leave hidden objects
  out, such as a scene's templates; a double click on an Objects row frames
  that object instead of the whole scene.
- Faster meshing of solid models: a mesh finds a neighbour among its own cells in a bit set instead of a hash lookup, so `preview` of a solid 128³ block takes 0.2 s instead of 0.86 s and the viewport meshes it in 0.18 s instead of 0.49 s; the CPU tracer on a level of 1,000 linked trees was measured and needs nothing ([docs/editor-benchmark.md](docs/editor-benchmark.md)).

- Faster mesh export and scene meshing: the junction split of a glTF export only re-examines quads whose edges gained corners (a level of an island and 1,000 linked trees exports in 0.3 s instead of 3.3 s, the same file), the export no longer builds the mesh twice, and the viewport meshes a chunk shape once for linked copies and reads a small object's own cells instead of every place of its chunk (the level's full mesh 94 → 21 ms, an edit carried to 1,000 trees 78 → 4 ms). The scene benchmark gained the level scene and the export's time, size, and triangles ([docs/editor-benchmark.md](docs/editor-benchmark.md)).

- A file named on the command line that cannot be opened is an error: `froxel missing.vox` prints `Could not read missing.vox: …` on stderr and exits with status 1, instead of opening the default scene with the error in the status bar (#8).

- Recovery keeps a copy of each unsaved document, not only the newest one: two untitled documents left in two runs are both offered on the next launch, with the document's name and the time of the copy. A launch offers up to eight documents and 256 MiB, deletes damaged and older copies, and keeps the other copies for the next launch after one is recovered. A recovered document is offered for saving as "<name> (recovered)".

### Fixed

- Render mode no longer freezes the window when it first opens. The path
  tracer's shaders are built in the background while the edit view stays
  and answers; a phone such as the Moto G6 stopped for 15 s at each launch.
  The edit view also stays until the first sample is traced, where the
  viewport was empty or half black.
- Short or narrow Oak Barrels (under 14 or 10 cells tall, under 4.5 cells
  in radius) are oak again: fewer hoops, and no iron rim on the ends.
- Library parameter errors name the value and the range it must be in.
- The desktop's system dialogs speak the interface language: the question
  to save before closing and its Save, Don't Save, and Cancel buttons,
  folder titles, and file type names were English in every language.
- On a phone, the Sculpt options (mode and falloff) and every choice row of
  a tool's options wrap instead of running off the screen in long
  translations (Bulgarian, Greek, Hungarian, and 12 more); a test draws the
  phone, the Model Library, and the Sprite Studio in every language.
- The Faceted Boulder, Clustered Tree, and Gabled Cottage starters (and the
  Island Hamlet's cottage) no longer wall in empty pockets, which exported
  as hidden faces; a test keeps every starter free of stray voxels and
  pockets.
- Counts in the window read "Voxels: 675", "(cells: 1)", or "Finish (points: 3)" instead of "1 cells", and take a correct form in every language: before, Russian, Ukrainian, Polish, Bulgarian, and the other translations put a single plural form after any number.
- The recovery list gives a copy's age in hours after the first hour and in days after two ("16 h ago", not "1008 min ago"), and its buttons are finger-sized on phones and tablets.
- Inspector section headings in Greek are written in capitals without accents (ΑΝΤΙΚΕΙΜΕΝΟ, ΣΕΝΑΡΙΟ), as Greek capitals are.

## 0.7.0 – 2026-12-16

### Added

- `FROXEL_FRAME_STATS=1` (on Android `adb shell setprop debug.froxel.frame_stats 1`) writes the window's frame times, peak memory, and the code that asked for the frames to the log every 240 frames, to measure the editor on a phone (docs/editor-benchmark.md).
- The editor window is translated into 22 languages (Bulgarian, Czech, Danish, Dutch, Finnish, French, German, Greek, Hungarian, Indonesian, Italian, Norwegian Bokmål, Polish, Portuguese (Brazil), Romanian, Russian, Slovak, Spanish, Swedish, Turkish, Ukrainian, Vietnamese). It follows the system language; the Language menu (the application menu on macOS, File elsewhere) or `FROXEL_LANG` picks another. MCP, the command line, and Rhai stay English (docs/localization.md).
- Read JSON recipes in the offline library builder and save edited layers as JSON.
- Open Lily Pad and Hollow Log as editable Rhai templates in the Model Library.
- Preview Lily Pad and Hollow Log variations in the Model Library: change their parameters, reset them, then open or insert the result.
- Draw a random seed, save a variation to My models as a reusable template, mark favorites, and filter the Model Library by favorites or parametric models.
- Check the current scene for empty objects and disconnected parts in the background.
- Clustered Tree, Faceted Boulder, Gabled Cottage and Plank Dock join the Model Library as editable Rhai templates.
- Select a model check finding to pick the voxels outside the object's largest part; the Inspector's Model check section runs the same check, lists hidden objects, and marks findings stale after an edit.
- The model check finds enclosed cavities (small pockets apart from hollow interiors), tells separate details from stray voxels, and compares mirror symmetry on a chosen axis.
- Repair model check findings from the Inspector: remove stray voxels, keep the largest part, or fill pockets, each previewed with its cell count before it is applied as one undo step.
- A modifier stack in the Inspector mirrors and recolors an object non-destructively: reorder, turn off, bake, or remove it to get the source back (docs/modifiers.md).
- Modifier stacks are saved in the `.vox` (`MVMD`) and recovery copies, follow script regeneration (the run's cells are the new source), and have MCP and Rhai tools: `set_modifiers`, `clear_modifiers`, `get_modifiers`, usable as JSON recipe layers.
- Array, Bevel, Noise and Smooth modifiers join Mirror and Recolor in the modifier stack, the `.vox`, MCP and Rhai.
- Sprite Studio (File > Sprite Studio): sprite sheets in 4, 8 or 16 directions of the current pose, the rest pose and animation clips, with a fixed scale and pivot, light, transparency, frame size and padding, a live preview, cancellation, and PNG plus Aseprite-style JSON export. MCP `export_sprites` and `froxel run export_sprites` write the same sheet.

### Changed

- The phone's scene sheet drops its Examples list, and the iOS app no longer carries the frog model for it: the Model Library offers the same models and more.
- The first edit after opening or saving a large model no longer stalls: it rebuilt every mesh chunk and copied all the voxels, 1.3 s on a moto g6 for 2M voxels, and is now one 9 ms frame.
- The check for unsaved changes behind the recovery copy, every 45 seconds, no longer compares an edited model voxel by voxel: each object keeps a digest of its voxels instead. It took up to 0.5 s on a moto g6 for 2M voxels and now takes under 0.1 ms, and the saved state no longer keeps a second copy of large models.
- The recovery copy waits for a pause of a second in pressing and typing, and lets go of the model before it writes, so an edit no longer stalls while a copy is written (a second's window of a 135 ms stall on a moto g6 with 2M voxels).
- Recovery keeps one copy, the newest, instead of three, and a launch offers only the newest copy an earlier run left, deleting older ones.
- Editing a large object no longer copies all its voxels at the start of every stroke or tap: the undo step logs the first value of each changed voxel and rebuilds the old object only when it needs it whole. A one-voxel edit in a 2M-voxel object takes 8 ms a frame on a moto g6 instead of 149 ms, and 0.3 ms instead of 2.9 ms on an M4 Mac (docs/editor-benchmark.md).
- Buttons with a well-known symbol are icons now, on the desktop and the phone alike, with the old label as their hover text and accessible name: the brush's Square and Circle, New, Save, and Library in the phone's scene sheet, an object's Show/Hide eye, the render strip's Save Render, the library's and the Sprite Studio's Back to editor, the library's Refresh, Choose folder, Close, and Dismiss, and the recovery list's Delete copy. Dialog answers and modes without a common symbol keep their words. `tools/icon_font.py` rebuilds the Phosphor subset from the glyphs `src/icons.rs` names.
- The phone layout draws the desktop's own controls instead of copies: the tool grid is the desktop tool strip's icons and now offers all fourteen tools (Tube, Strand, and Sculpt were missing), the tool settings sheet is the desktop tool options panel with touch-sized controls, the colour sheet has the desktop's colour picker and hex field, and the Model/Object and Edit/Render switches and the tool modes read the same tables as the desktop. The scene button shows a menu icon (…) instead of a folder.
- The window evaluates a modifier stack change on a worker thread, with progress and **Cancel**, so a large stack no longer freezes the editor (64 overlapping Array copies of a 2M-voxel model held it about 5.5 s).
- Froxel writes JSON only. `export_sprites` and the Sprite Studio drop the YAML metadata format (`metadataFormat` is `json` or `none`; `yaml` is refused), and the asset library builder drops **Save YAML** and YAML recipes: a `.froxel.yaml` or `.yml` recipe is refused with a note to save it as JSON, and PyYAML is no longer needed.
- A refused modifier stack names the modifier and its place in the stack; a Bevel, Noise, or Smooth over too large a box says to move it before Array and Mirror. The Bake and Remove stack tooltips say what each drops and that Undo brings it back.
- Sprite Studio and `export_sprites` write the frame metadata as `name.sprites.json` by default, so it no longer overwrites a recipe named like the sheet. `metadataFormat` (Metadata in the studio) picks JSON or no metadata (`none`). The offline catalogue keeps its `sprites.json` name.
- A sprite export stages both files and puts the old metadata back if writing the PNG fails.
- Edits in large models redraw faster: the viewport rehashes and rebuilds only the chunks an edit changed, not their neighbours (a one-cell edit in a 2M-cell model went from 55 ms to 2.6 ms per frame).
- The offline library builder draws its sprite sheets with `export_sprites`, so they share the Sprite Studio's fixed scale and pivot and its Aseprite-style `sprites.json`.
- `export_sprites` rows take an explicit pose map, `{"pose": {bone: [x, y, z, w]}}`.

### Fixed

- New rotated objects whose modifiers hide every voxel keep their rotation, pivot and model dimensions across saves.

- An object whose modifier stack left no voxel (a lone voxel under Bevel, for example) was dropped from the saved `.vox` and the recovery copy, and its stack and source with it. Such an object is now written as an empty model in its box, without an added voxel, and reopens with its stack, source, place, and name; a save that could not keep a stack stops before replacing the old file.
- `froxel mcp --connect 7979` passed the argument check and then reported the window as not answering, since the probe needs a full address. A bare port now means `127.0.0.1:PORT`.
- The library's favourite star drew as an empty box: the bundled fonts have no ☆ or ★. It is Phosphor's star now, highlighted on a favourite.
- iPhone: the library, the Sprite Studio, and the recovery list began under the notch, so "Back to editor" sat behind it, above the clock. On a phone these full-screen pages now keep to the safe area.
- Android: coming back to Froxel from the background closed it. The first frame back could lay the viewport out unbounded, and the editor asked the GPU for a 4294967295-pixel texture, which wgpu treats as fatal (seen on a moto g6). The viewport now skips a frame whose rect is not a finite area, and its GPU targets never exceed the device's texture limit.
- Phones could not keep Froxel's own files. Folders were derived from `HOME`: on iOS that put recovery copies, the chosen language, presets, and the recent list in `~/.local/share`, which the sandbox refuses ("Recovery copy failed: Operation not permitted"), and Android gives an app no `HOME`, so recovery was off and saving a model failed ("Could not create ./Documents: Read-only file system"). One module (`src/paths.rs`) now names the folders: `Library/Application Support/Froxel` and `Documents` in the container on iOS, the app's data folder on Android, and `%LOCALAPPDATA%\Froxel` on Windows, where settings and the recent list were not kept either. macOS and Linux keep their folders. On Android the recovery copy's lock calls `flock` directly, since Rust's standard library has no file locks there ("try_lock() not supported"); a killed Froxel on a moto g6 now offers its unsaved work on the next launch. A phone or tablet also writes the copy the moment the app goes to the background (its window loses focus), not at the next 45 s tick: the system may stop a background app without another frame, and the last edits went with it.
- An idle window no longer draws 60 frames a second: the window title was sent on every frame, and every viewport command asks egui for another frame. It is sent only when it changes, which saves the battery on a laptop or phone.
- On a phone the status line's hint describes touch (one finger edits, two orbit and pinch, three pan) instead of the mouse. The Mirror plane field is wide enough for its hint.
- Objects added or duplicated after a file was opened moved to the end of the list when it was saved and reopened. They now keep their place.
- A removed object's voxels stayed in a saved file, and came back on reopening when no other model was left. A save now writes only the models of the objects it keeps.
- A modifier stack, script, strands, or skin could move to another object of the same name on reopening, and a script could shift that object's voxels. They are now saved by the object's node (`MVMD` 2, `MVSC` 3, `MVST` 2, `MVSK` 2). An older file's record opens on the one object of its name, or, when several share it, on none with a warning, keeping the voxels.
- `froxel run --input` prints the warnings of opening the file.
- A Noise modifier counted as hand-edited after reopening, because reopening moves an object's local cells and Noise sampled them where they were. It now samples from its source's corner, so the voxels match. A Noise stack saved by an earlier build may open as hand-edited; its voxels are kept.
- A stack of more than 256 modifiers was saved into a file that then would not open. Such a stack is now refused when set, from every interface, and when saved; a file already written with one opens with its voxels and a warning.
- A modifier stack refused for passing the voxel limit no longer fills memory to the limit first, and a stack at the limit takes a third less memory. A Mirror plane from a file is checked like one set by hand.
- The viewport built a model's inside chunks, which show no faces, again after every edit. It now keeps them as built, like any other unchanged chunk.
- A modifier stack could use up memory (an Array of a large model, or one Array after another) before its result was checked. A stack past one full 256³ model of voxels is now refused as it grows.
- A solid `import_mesh` or Rhai `voxelize` gave inside cells the same colour on every run only by chance: a cell as near to two shell colours took either. The choice now follows cell order.

## 0.6.0 – 2026-12-14

### Store notes

- Browse the new Model Library, rotate previews and save your own models. Open a copy or insert voxels into your scene in one undo step.
- Recover unsaved work after an interruption. Froxel keeps up to three recent copies.
- Small edits on large models use less undo memory.
- Safer saves and exports help protect your files. Rendering is more reliable on slower devices.

### Added

- Model Library in the editor with built-in models, personal snapshots,
  rotating previews, connected desktop catalogs and one-step voxel insertion.
- The editor keeps three recovery copies for unsaved documents, checking
  every 45 seconds. After a crash, open a copy under a fresh name.
- The optional asset library builder creates searchable offline catalogs,
  geometry reports, editable recipes and directional sprite sheets.
- Render: Open Image Denoise's quality, `high` (the default, as before),
  `balanced`, or `fast`: the Render panel's Quality beside Denoise and MCP
  `render` `denoiseQuality`. Fast takes about half the time with a little
  less fine detail, for a phone (a Moto G(6) denoises 640 × 480 in 3.9 s
  instead of 7.5 s). Changing the denoiser or its quality now denoises a
  finished frame again.
- Android and iOS: Render mode's strip has a Denoise button beside Samples
  and Save; a tap steps Off, Fast, and High (Open Image Denoise), or Off and
  the edge filter where OIDN is missing (the released apps). Where it is
  there, it loads on a thread at start, so the window does not stop while
  its 50 MB load.
- Android and iOS: Render mode starts at 16 samples instead of 1024; a
  phone GPU traces a full-screen frame at seconds a sample.

- Open Image Denoise now ships in the Linux aarch64 and Windows arm64
  builds too: the aarch64 tarball, deb, rpm, COPR, AUR, Homebrew, Gentoo,
  Snap, and Flatpak packages, and the arm64 zip and MSIX. OIDN releases no
  binaries for them, so `tools/build_oidn.py` builds its CPU device from
  source (OIDN 2.5.1 with the ISPC and oneTBB versions its own build names),
  and `tools/fetch_oidn.py --package` installs the result.

### Changed

- Small cell edits on large models store reversible changes in undo history.
  Large or untracked edits still use full snapshots.
- Android and iOS: Open Image Denoise builds for the phones, but the
  released apps leave it out (it adds about 50 MB per architecture) and keep
  the edge filter. `tools/build_oidn.py --platform android-arm64`,
  `android-armv7`, `ios-arm64`, and `ios-arm64-simulator` build it with the
  fixes sent upstream (`tools/oidn/`, RenderKit/oidn#309, #310, and #311);
  for iOS as one `OpenImageDenoise.framework` with the CPU and Metal devices.
  `packaging/android/apk.sh`, `bundle.sh`, and `packaging/ios/bundle.sh` put
  it into the app when `OIDN_ANDROID` or `OIDN_IOS` is set, and the release
  workflow's `mobile-oidn` input does so; Froxel loads it there.

### Fixed

- New, Open, recent files and dropped files now check for unsaved changes.
  Cancelling a save or failing to write it keeps the current document open.
- On phones and tablets, new models and edited examples get a suggested
  unused name. Saving under an existing name asks for a different name.
- GLB and PNG exports finish writing a temporary file before replacing
  the destination, so an interrupted write leaves the previous file intact.
- Android: the app is built for 32-bit ARM (armeabi-v7a) as well as arm64.
  Phones with a 64-bit CPU but a 32-bit Android, such as the Motorola Moto
  G(6), were listed as not compatible on Google Play. The Play bundle and the
  APK carry both libraries.
- Render mode no longer resets a slow phone GPU. The GPU tracer used to trace
  the whole frame in one submission, which took longer than the driver
  allows on an Adreno 506 (Moto G(6)); the device was lost and the app
  stopped. The window now traces in bands of rows, each sized from how long
  the last one took, and a slow GPU shows the frame filling from the top.
  `froxel run render --gpu` still traces whole frames.
- Android: after the app stops, its process exits, so the next launch starts
  it again instead of showing an empty grey window.
- `froxel mcp --connect` (and `--launch`) no longer loses the editor after a
  while of editing by hand: the window closes a control connection idle for
  10 minutes, and the client now checks its connection before each request
  and opens a new one when it was closed or reset (on Windows, socket error
  10053), without sending any request twice. The client also waits past
  the window's own 60-second reply timeout, so a slow request's `timeout`
  reply is no longer read as the answer to the next one, and a reply for
  another request is refused (theromis/Froxel#5).
- A regression test checks that moving an object rebuilds every chunk of
  its viewport mesh; the move itself was fixed in 0.4.1 (theromis/Froxel#5).
- Nix: `nix build` and `nix run github:theromis/Froxel` evaluate again. The
  package asked for an `oidn` argument, which nixpkgs does not have; it now
  takes `openimagedenoise`, in the flake and in the nixpkgs recipe alike
  (theromis/Froxel#6). The flake now pins nixpkgs in `flake.lock`, and CI
  builds it on x86_64 and aarch64 Linux and on Apple silicon macOS.
- Nix on macOS: the Render denoiser uses Open Image Denoise. The wrapper
  set the library path on Linux only, so the macOS build fell back to the
  edge filter; it now points `FROXEL_OIDN` at nixpkgs' `openimagedenoise`.

## 0.5.0 – 2026-12-12

### Added

- Bloom, as Blender's Glare node (Bloom) and EEVEE's Bloom: `render` (MCP,
  `froxel run render`, every frame of `frames` and `turntable`, CPU and
  `gpu`) takes `bloom`, `bloomThreshold` (default 1), `bloomIntensity`
  (default 0.6), and `bloomRadius` (default 0.04 of the frame height), and
  the Render panel has a Bloom section for Render mode and Save Render.
  Light above the threshold glows round itself (lamps, emissive cells, the
  sun disc), drawn on the finished frame after the denoiser and before the
  tonemap; with a `background` only the model's light glows and its glow
  spreads over the background. Off by default, and off leaves frames byte
  for byte.

- Adaptive sampling for path-traced stills, as Blender Cycles does it:
  `render` (MCP, `froxel run render`, every frame of `frames` and
  `turntable`, CPU and `gpu`) takes `adaptive`, `noiseThreshold` (default
  0.01, Cycles' default), and `minSamples` (default 16). Every 4 samples
  from `minSamples` on, each pixel compares the mean of all its samples
  with the mean of every other one; once that gap, over the square root of
  its brightness, is under the threshold for it and its 8 neighbours, the
  pixel stops tracing, so a flat backdrop or plain face settles early and
  the time goes to edges, shadows, and glass. `samples` is then the most a
  pixel takes. The reply gives `meanSamples` and `seconds` for every
  render. The Render panel has the same Adaptive toggle, Noise threshold,
  and Min samples, used by Render mode and Save render. Off by default:
  on the frog at 1080 x 1920 it is as clean at the same `samples` (the
  model keeps every sample at 0.01, the backdrop stops at 16) and saves
  5 to 20% on the CPU, but on the GPU the time is about the same
  (docs/mcp.md, Adaptive sampling). Off, frames are unchanged byte for
  byte.
- `render` (MCP, `froxel run render`, and its `frames` and `turntable`
  sequences) takes `background`: a flat colour (`"#rrggbb"` or `[r, g, b]`)
  or a vertical gradient (`{"top": colour, "bottom": colour}`) that camera
  rays hitting no cell show instead of the sky. The sky still lights the
  model and shows in reflections, so only the backdrop changes. The colour
  is written exactly as given (not tonemapped), the model's rim is
  antialiased against it, and the denoiser keeps it out of the model. A
  frame may set its own. The Render panel's Sky section has the same
  Background toggle with top and bottom colours. Left out, renders are
  unchanged.
- Release builds denoise with Open Image Denoise, the neural denoiser of
  Blender Cycles: every build OIDN has an official release for ships its
  libraries (the macOS app, Developer ID and Mac App Store; the Windows x64
  zip and MSIX; the Linux x86_64 tarball, deb, rpm, COPR, AUR, Homebrew,
  Gentoo, Snap, and Flatpak packages; Steam and itch.io), and Froxel loads
  them at run time (no
  `--features oidn` build needed; a build from source gets them with
  `python3 tools/fetch_oidn.py target/release`). Where it is missing,
  `denoise` keeps the edge-aware filter. `render` takes `denoiser` (`auto`,
  `oidn`, `filter`) and replies with the one that ran; the Render panel has
  the same choice. OIDN is guided by the albedo and normal averaged over all
  the frame's samples, CPU and `gpu` alike (they were the first sample's,
  not antialiased), so silhouettes and voxel edges stay sharp at 8 to 24
  samples. The guides are noise-free in a voxel scene and are prefiltered
  only with a lens (`aperture` above 0); OIDN runs on its GPU device (Metal
  on Apple silicon) and a `frames` or `turntable` sequence keeps its filters
  from frame to frame. A 1080 x 1920 frame denoises in about 0.5 s on an
  Apple M4 instead of 2.4 s (prefiltering both guides and building the
  filters again for every frame), with the same picture.
- `render` takes `animatedSeed` and `frameNumber`. With the default
  `animatedSeed` false every frame of a sequence and every separate call
  uses `seed`, so a still camera gives identical frames and an animation
  does not boil (as Blender Cycles with its animated seed off); true mixes
  the frame number into the seed, frame k of `frames` or `turntable` being
  `frameNumber` + k. A `frames` item may set its own `seed` or
  `frameNumber`. The Render panel has a Seed for the window's Render mode
  and Save Render.

- Firefly clamping, as Cycles' Light Paths > Clamping: `render` (MCP,
  `froxel run render`, every frame of `frames` and `turntable`, CPU and
  `gpu`) takes `clampDirect` and `clampIndirect`, and the Render panel's
  Path tracer section has Clamp direct and Clamp indirect sliders. The
  light each path vertex adds is scaled down, hue kept, so its luminance
  as the pixel sees it is at most the limit for one sample: `clampDirect`
  for the camera ray's own hit (its emission, sun, and sampled lamps),
  `clampIndirect` for every later bounce. 0 is off. A new document has
  direct off and indirect 10.

### Changed

- `indirectClamp` is now `clampIndirect` (the old name is still accepted)
  and clamps the luminance of a bounce's light as the pixel sees it, after
  the path's colour, instead of the brightest channel of the light arriving
  at the bounce; its default is 10 instead of 8.
- The path tracer (CPU and `gpu`) draws its random numbers from a scrambled
  Sobol sequence per pixel (Sobol-Burley, as in Cycles) instead of an
  independent random stream, so stills at 16 to 32 samples are less noisy.
  Renders with the same arguments are not pixel for pixel the ones of
  earlier versions.
- Picking an emissive face for a light sample by its power (the `nee`
  option, on by default) is a binary search over the running power instead
  of a walk over every face, on the CPU and in `gpu`. The faces are picked
  as before, so the picture is unchanged; a model with many emissive cells
  renders up to twice as fast.

### Fixed

- Emissive cells light their surroundings, CPU and `gpu`: the light a
  diffuse hit sampled from them was not divided by the chance of picking
  that face (nor by π, as a matte surface reflects it), so a lamp of N
  faces lit about N/π times too little and a lamp on a dark slab left it
  unlit. Each sample is now a point on the face, divided by its pick
  chance, with resampling (`ris`) unbiased; the light falls off with the
  square of the distance. The emission scale is 20 rather than 8 (`emission`
  20 shines at 4 times its colour), so lamps look bright under the tonemap.
  Scenes with emissive cells are brighter than before; others are unchanged
  byte for byte.

- Glass renders as glass in Render mode, `render` (CPU and `gpu`), and Save
  render; it was black. A ray that refracted into glass stopped on the cell
  it started in until its bounces ran out. Now cells of one glass slot are
  one body: a ray refracts where it enters and where it leaves into air,
  with Fresnel reflections and total internal reflection, from the point it
  meets the face (not the face centre), so what is behind and inside the
  glass shows, refracted. Probabilistic glass filters the light by its
  colour (red glass is red) and is its diffuse surface with chance
  `1 - transparency`; a slot made glass with no transparency (MCP
  `set_palette`, the Render panel) becomes 1, clear. Shadow rays pass glass
  tinted, so it casts a coloured shadow and an emissive cell inside glass
  lights the scene; an emissive cell seen through glass or in metal is no
  longer dark. The denoiser guides look through smooth glass, so OIDN keeps
  what shows through it. Absorption glass goes on from the hit point too.
- A face on the edge of the scene's box had the camera ray's direction as
  its normal in the tracers; it has its own now, so such faces shade as the
  rest (the fixed CPU still's hash changed).
- `render` and `froxel run render` stills (and every frame of `frames` and
  `turntable`), on the CPU and with `gpu`, accumulated with the window's
  Temporal smooth (0.05 by default): past about 20 samples each new sample
  kept 5% of the weight, so raising `samples` stopped lowering the noise.
  A still is now the plain mean of all its samples; the window's live
  Render mode keeps Temporal smooth. Renders of 20 samples or fewer are
  unchanged.

## 0.4.1 – 2026-12-09

### Fixed

- Fields of a list argument's items were not checked as a call's arguments
  are: a `set_palette` entry, an `export_models` model, an `export_variants`
  variant, or an `add_strand`/`edit_strand` point with a misspelt key (such
  as `colour` or `vertexColor`) was accepted and the key ignored. They are
  refused now, naming the field and the item. Unknown top-level arguments of
  every tool, such as `add_object` `x`, `y`, `z` for `position`, have been
  refused since 0.4.0.
- The MCP server's `initialize` instructions were about 15,000 characters,
  and Claude Code keeps only the first 4096, so agents never saw most of
  them. They are now a short summary (under 1,900 characters); the rest is
  `docs/agent-guide.md`, served as the MCP resource `froxel://guide`
  (`docs/hand-sculpting.md` is `froxel://hand-sculpting`).
- `carve_from_views`' tool description was over the same 4096-character
  limit; its depth-map options are now described under `views`.
- Moving or turning an object (with `set_object`, the Position fields, or a
  drag or turn in Object mode) left its cells drawn at the old place in the
  viewport until another edit touched them.
- A new, empty object could not get its first voxel from the viewport, since
  every tool aims at existing cells. In Add mode, Brush, Line, Circle,
  Square, Box, and Face now land on the object's z = 0 plane when the ray
  misses every voxel, and the hover outline shows where.
- The viewport rolled by 90 degrees when the camera came within about 18
  degrees of looking straight down or up (`set_view` `top` and `bottom`,
  presets). The up vector is now continuous through both poles and shared
  by the viewport, `preview`, and Render, so they agree there; `bottom`
  keeps the roll an orbit from the front arrives with, turned 180 degrees
  from before.
- A control-port request the window does not take within 5 seconds, because
  it draws no frames (hidden, minimised, or covered), is withdrawn with
  `state` `not-run` instead of waiting a minute and running whenever the
  window next draws.
- Every number argument whose description states a range now has it in the
  schema (218 of them), so a value outside it is refused the same way by
  every frontend instead of by some handlers and clamped by others.
- A number argument outside the range its tool's schema states
  (`minimum`/`maximum`) is refused by the argument check of MCP, the control
  port, `froxel run`, the panels, and Rhai, naming the argument; before,
  only tools whose handler checked it refused it, and the others clamped it.
- With **One frame** on, Render mode traces a new frame once an orbit, a
  slider drag, or an edit has held still for a moment; before, it stayed on
  the edit view until **Render frame** was pressed.
- The viewport **Motion** checkbox has a tooltip and is disabled in Render
  mode: it previews palette slot sway and bob in the edit view only.
- Scripts can loop over `a..=b`; it stopped with "For loop expects iterable
  type" at the top level and inside a `fn`.

### Added

- `render` (MCP and `froxel run render`) writes a sequence of frames in one
  call: `frames`, a list of per-frame overrides (`yaw`, `pitch`, `view`,
  `zoom`, `distance`, `margin`, `target`, and another model by `input`, a
  `.vox` file, or `cells`), or the `turntable` shorthand `{from, to, count}`,
  numbered into a `path` pattern such as `out/%04d.png`. Each frame is
  byte for byte the PNG a single call writes; the GPU device, shaders, and
  uploaded scene (or the CPU world) are made once, and PNGs are compressed
  while the next frame traces. `cells` traces only the first N cells, bottom
  up, framed on the whole model, for build-up videos.
- A GPU `render` no longer reads back the 64-byte-a-pixel albedo and normal
  buffer unless `albedoPath` or `normalPath` asks for it, and runs the
  display passes only for the finished frame; a 1080 x 1920 still is about
  10% faster with the same pixels.

- `fill_polygon`: a closed 2D outline of `[u, v]` points in the `xy`, `xz`,
  or `yz` plane, extruded along the remaining axis between two depths, so a
  gable roof, a sail, a windmill blade, or a ramp is one call instead of a
  long `set_voxels` list. Cells on the outline and every cell an edge
  crosses are filled, so a thin outline stays connected; palette 0 cuts,
  with `mode`, `mirror`, `space`, and `batch` as on the other fills. Rhai
  `fill_polygon(plane, points, from, to, slot)` and the Inspector's Fill
  polygon section (with **Outline from selection**, the convex hull of the
  selected cells) run the same code.
- `generate` kinds `wedge` (a right-triangle prism: `axis` is its height,
  `apex` its standing end, `slope` the way it climbs) and `prism` (a regular
  polygon of `sides`, one side flat, stretched to the box), and `wall` with
  `open` on the closed kinds (`ellipsoid`, `rounded_box`, `cylinder`, `cone`,
  `pyramid`, `wedge`, `prism`, `torus`): a shell that many cells thick, with
  the ends of `axis` that `open` names left uncapped, so a hollow tower,
  pot, or chimney is one call. The Generator tool has Slope, Sides, Wall,
  and Open. `tests/fixtures/examples/gabled_cottage.rhai` builds a cottage
  with them.

- Face UVs: MCP `set_face_uv` (Rhai `set_face_uv`, the Inspector's Face UVs
  section) gives every exposed face its own `TEXCOORD_0`, x = k / steps for
  one k in 0..=steps (default 10) and y = 1 - x, for a game shader to read;
  one that lights a face while a running time is near x makes a model
  twinkle face by face. k is a hash of the seed, the face's cell, and its
  direction, so an edit elsewhere keeps every other face's value and a
  re-export is byte for byte the same. The setting is saved in the `.vox`
  (`MVFU` chunk) and undone as one step. Vertex-colour exports write it
  (`export_mesh`, `export_models`, `export_variants`, `froxel run`), one
  value per quad with `merge`, per mesh with `splitObjects`, and with a
  skin; `faceUv`, `faceUvSeed`, and `faceUvSteps` override it per export.
  The palette texture and colour atlas, which use `TEXCOORD_0` for colour,
  leave it out and say so in the reply.

- Skin: an object's surface covered with irregular bricks of uneven length
  in staggered rows along a flow axis, each with its own relief, slight
  tilt, and the colour of the cells under it, for creature bodies that read
  as built from blocks instead of grid steps. The skin is stored as its
  settings (the `.vox` keeps them in an `MVSK` chunk) and its bricks are
  derived from the cells, so edits reshape it; thin parts and `bare` slots
  keep their cells. The viewport, `preview`, `model_view`, Render, and every
  export draw the same bricks. MCP `skin`, Rhai `skin` and `clear_skin`, the
  Skin section, `bake_strands` `skin`, and `inspect_document` lists each
  object's skin.
- Bevelled export: `export_mesh` `bevel` (0..0.4 cells) and `bevelMode`
  (`cubes`, every cube rounded with grooves between them; `edges`, only the
  shape's outer edges) write cut cube edges instead of flat faces, with every
  export option (vertex colours, colour atlas, occlusion, bake, split,
  skinned) and strand boxes bevelled too. `preview` draws it with
  `export: {bevel}`, the Export section has Bevel and Bevel mode, and the
  viewport's Bevel box shows it while editing. Also on `export_models` and
  `export_variants`.
- Strands: chains of cubes along a curve, each cube turned along the path,
  for leaves, reeds, weeds, barbels, and fin rays that bend instead of
  stepping, and detail finer than a cell. A strand is stored as its
  definition on its object (the `.vox` keeps it in an `MVST` chunk), moves
  with the object, its bone, and the pose, and is drawn, traced (CPU and
  GPU), and exported as the same turned boxes. MCP and Rhai `add_strand`,
  `edit_strand`, `remove_strand`, `list_strands`, and `bake_strands`; the
  Strand tool (**H**) places, selects, and drags them in the window, and the
  Strands section lists, removes, and bakes them. `mirror_object` mirrors
  strands and `clear_object` clears them.
- MCP `set_palette` (and Rhai `set_palette`) sets a slot's Render material:
  `material` (`diffuse`, `metal`, `emissive`, `glass`), `roughness`,
  `metallic`, `transparency`, `ior`, `emission`, and `power`, with the colour
  optional. The Material section draws its sliders from those arguments.
- MCP `set_tool` picks the window's tool, mode, active slot, brush size and
  shape, and the Mutator's seed colour and density, so a `ui_click` on the
  viewport stamps with a known tool; the tool options row draws Size, Seed
  color, and Density from it.
- MCP `ui_click` takes a control's `id` from `ui_inspect` instead of a
  point (a slider with `value`), so a redraw that moved the control cannot
  send the click astray; picking an item of an open drop-down closes it.
- MCP `render` (and `froxel run render`) takes the Render panel's light:
  `sunElevation`, `sunAzimuth`, `sunDisc`, `sunColor`, `horizon`, `nee`,
  `ris`, and `indirectClamp`; `set_view` takes the window's `oneFrame` and
  `temporalSmooth`. The panel draws those rows from the same schema.
- The phone's Generator sheet shows the kind's options, as the desktop does.
- Every tool has a key: **C** circle, **Q** square, **N** generator,
  **P** tube, **K** box select, and **W** flood select join **V** **L** **B**
  **F** **S** **U** **M**, and each tool strip tooltip names its key.
- MCP `generate` (also Rhai `generate(x0, y0, z0, x1, y1, z1, kind, #{...})`
  and `froxel run generate`) is the Generator tool: an ellipsoid, rounded
  box, cylinder, cone, pyramid, torus, Perlin noise block, tree, helix, or
  conifer fitted to an inclusive box, with each kind's options (axis, apex,
  seed, depth, leaf, tiers, needle, ...), `mode`, `space`, `mirror`, and
  `batch`. The Generator panel draws those options from the tool's schema and
  a drag runs through the same argument check and generator.
- `export_mesh`, `export_models`, `export_variants`, and `preview`'s `export`
  take `gameView` `{yaw, pitch, spread?, occlusion?, solid?}`: the faces a
  game's fixed camera never sees are left out of the mesh and the colour
  atlas (back faces, undersides, and faces the model's own cells or the
  `solid` boxes of its neighbours hide from every direction within the
  spread). A wall kit for a fixed-camera game lost about half its triangles
  and two thirds of its atlas texels with the picture unchanged.
- `fill_tube` (MCP, Rhai, and `carve` `tube`) takes `caps`: `round` (the
  default, as before) or `flat`, which cuts the tube square at its first and
  last points, so two points make an exact cylinder and a flat tube hollowed
  by a thinner one is a pipe with square ends. Flat caps refuse points that
  are all in one place. The Tube tool has **Flat ends**.
  `tests/fixtures/examples/flanged_pipe.rhai` is a pipe with a flange and a
  valve wheel.
- Scripts have `range(a, b)`, `range(a, b, step)`, `atan(x)`, `atan(y, x)`,
  `asin`, and `acos`; `atan2` takes integers too.

### Changed

- MCP `screenshot` takes `region: "viewport"` or a rectangle (`x`, `y`,
  `width`, `height`), and `screenshot_viewport` and `screenshot_region` are
  no longer listed (their names still run it), so `tools/list` is shorter.
- MCP tool and argument descriptions say the same in fewer words: tool
  descriptions are a quarter shorter and `tools/list` about a tenth smaller
  (318 KB to 287 KB).
- MCP `fill_tube` and `carve` list a `title` for the Tube tool's options and
  `minimum`/`maximum` for `radius`, `aspect`, and `sectors`; `froxel run
  fill_tube --help` prints each option's short hint. The Tube tool's labels,
  slider ranges, and tooltips come from the same schema, so its tooltips now
  name the MCP argument they set.
- The Tube tool keeps its options as `fill_tube` arguments and runs them
  through the same argument check and parser as MCP `fill_tube`.
- Every tool panel (Foliage, Stone, Organic, Silhouette, Import, the edit
  sections, Break, Scatter, Smooth, and the Sculpt brush) takes its labels,
  tooltips, and slider ranges from the tool schema; the tooltips end with the
  MCP argument they set. Rhai functions take every option their MCP tool
  lists, from the same schema.
- The Export options and the Render, Camera, Path tracer, and Sky rows that
  `render` takes have tooltips from `export_mesh` and `render`; so do the
  Bake light sliders, colours, and preset, from `export_mesh` `bake`.
- MCP `ui_click` presses the Tube tool's toggles (Blade, Flat ends, Smooth)
  and its colour buttons; `ui_inspect` lists them as `op.fill_tube.*`.
- MCP `ui_click` on a point with no listed control sends the window a real
  pointer press and release, so any widget there (a checkbox, a combo box,
  a button) is clicked; before, it was an error.
- Rhai `set_palette(#{...})` refuses a key `set_palette` does not take when
  the script runs, naming it, instead of when the run is replayed.

## 0.4.0 – 2026-11-25

### Removed

- The tool-shaped subcommands are gone; `froxel run <tool>` does each with
  the tool's own arguments: `render` (`froxel run render`), `preview`,
  `export` (`export_mesh`), `bake-scene` (`bake_scene`), `carve`
  (`carve_from_views`), `paint` (`project_paint`, `decal`, `shell_plates`,
  `paint_from_views`), `fit` (`fit_to_views`), `optimize`
  (`optimize_to_views`), `compare` (`compare_silhouette`), `measure`
  (`measure_sheet`), `pixelate` (`pixelate_views`), `import`
  (`import_mesh`), `orient` (`orient_to_views`), `deterrace`, `deform`,
  `blend` (`blend_shapes`), `relief` (`radial_relief`), `split-parts`
  (`split_parts`), `reduce-palette` (`reduce_palette`), `components`, and
  `variants` (`export_variants`). The file a tool writes is `--path` (not
  `--out` or `--output`), flags are the MCP arguments (`--color-atlas true`,
  `--ao-strength 0.8`, `--glb file.glb`), and the reply prints as JSON. An
  old name exits with the command that replaces it. `froxel voxrt`,
  `froxel mcp`, and `froxel bridge` stay.

### Added

- Tool schemas carry JSON Schema `default` values (smooth, deterrace,
  reduce_palette, split_parts, orient_to_views, brush, deform, loft,
  blend_shapes, column_relief, bark, planks, cavity_tint, radial_relief,
  foliage). A left-out argument takes it from every caller (MCP, the
  control port, `froxel run`, Rhai, the panels), and the panels start from
  it instead of numbers of their own. Three panels start differently as a
  result, now as MCP always did: Reduce palette's despeckle at 0 (was 1),
  Orient's yaw step at 0 (was 5), and Loft's noise at 0 (was 0.15).

- MCP `render` (and `froxel run render`) takes what `froxel render` did:
  `gpu` for the wgpu tracer, `albedoPath` and `normalPath` for the guides,
  `aces`, `stochasticGi`, and up to 8192 samples. `glassMode`,
  `skyIntensity`, and `sunIntensity` are its camelCase names; the hyphenated
  ones still work. `export_variants` takes `variants` as the path of a JSON
  file too, as `preview` does. In an `--args` file, `froxel run` reads paths
  relative to the file.

- `froxel run <tool>` runs any MCP tool on a `.vox` from the command line,
  with `--input`, `--object`, `--out`, and its arguments from `--args`,
  `--json`, or `--<argument> <value>` flags, checked against the tool's
  schema. `froxel run --list` and `froxel run <tool> --help` are generated
  from the same schemas as MCP `tools/list`.

- Render panel **One frame**, on by default: Render mode traces one frame of
  the view as it was when Render was entered or **Render frame** was
  pressed, instead of starting over on every orbit and edit. A changed view
  shows the edit view with a note until the next Render frame. Off is the
  live render as before.

### Changed

- Debug builds optimize dependencies fully and Froxel's own code at
  opt-level 1, so `cargo run` and the tests are many times faster (the unit
  tests went from about 58 s to 5 s). Release builds use thin LTO and one
  codegen unit.
- `eframe` and `winit` are pinned to the exact versions in `vendor/`, and a
  test fails if `Cargo.lock` ever takes them from crates.io, which would
  drop the iOS and App Store fixes those copies carry.
- Editing is lighter on large models. The viewport remesh gathers each
  chunk's cells once per edit instead of scanning the whole object for every
  chunk; a brush stroke copies the object once per pointer move instead of
  twice; a move drag no longer copies its base each step; and a transaction
  copies the document once. Render mode's CPU fallback keeps its world while
  the scene is unchanged instead of rebuilding it every frame, and
  `froxel render`, MCP `render`, and Save Render trace rows on every core
  (the same image as before).
- An object's cells are shared until written: undo history, transactions,
  and stroke and drag bases no longer copy objects an edit did not touch,
  so history on a many-object document takes a fraction of the memory, and
  a stroke's base is no longer copied when it starts.
- Mesh export's T-junction split looks up only the corners on each quad's
  own edges instead of every corner on its plane, so large flat terrain and
  walls export much faster, with the same triangles.

- A `.vox` with an `MVRG`, `MVAN`, `MVSC`, or `MVMK` chunk newer than this
  Froxel reads opens with that chunk left out, instead of refusing the whole
  file. The status line and MCP `open_file` `warnings` say what was left out
  and that a save drops it. A newer `MVOR` still refuses the file, since the
  objects would land in the wrong place without it.

- MCP `add_object` `makeActive` and `set_palette` `motionAmount` (and in
  Rhai `set_palette`) are spelt in camelCase like every other option. The
  older `make_active` and `motion_amount` still work; passing both names is
  an error.

- MCP `tools/call` of a tool that is not listed, or with `params` or
  `arguments` that are not objects, is a JSON-RPC error `-32602`, as MCP
  asks, instead of a tool result with `isError`.

- An argument a tool's schema does not list is refused for every caller,
  not only MCP: the `--control` port, the command line, Rhai document
  calls, and the panels go through the same check. `control.methods` lists
  every method with its tool, arguments, and description, taken from the
  tool schemas instead of a separate table.

### Fixed

- MCP `pixelate_views` lists `despeckle` in its schema. The tool read it,
  the docs and Rhai named it, but MCP refused it as unknown. A test now
  checks that every option a Rhai function takes is an argument of its MCP
  tool.
- A damaged or hostile `.vox` no longer hangs or exhausts memory: a scene
  graph that shares groups or nests deeper than 256 nodes is refused, and
  counts read from the file reserve only what its bytes can hold.
- A glTF accessor whose `count` is beyond what the importer reads is refused
  before anything is allocated, and buffer view and stride sums are checked.
- glTF buffers and images and OBJ `mtllib` and `map_Kd` must be paths
  relative to the mesh; an absolute path, a drive letter, or a URI scheme is
  refused (a warning for OBJ).
- The `--control` port reads at most 16 MiB a line without buffering past
  it, gives a connection 5 s in all to authenticate, closes it on a wrong
  token, serves at most 16 at once, and compares tokens in constant time.
  `froxel mcp --connect` sends its token only to a loopback address. The
  token file is created anew, owner-only, instead of rewritten in place.
- The Godot/Blender bridge serves up to 8 clients at once, so a connected
  Godot no longer locks Blender out, and the 5 s to authenticate is a
  deadline rather than a per-read timeout. A wrong protocol version and a
  wrong token have their own errors, and the session directory name no
  longer contains part of the token.
- `froxel mcp --connect` warns on stderr when the window is another Froxel
  version, whose tools may differ from the schema it checks against.
- On Android, an error that stops the app from starting is logged instead
  of dropped.
- A bridge reply too long for the clients' 64 KiB frame, such as the schema
  of very many parameters, is an error that says so instead of a frame the
  client drops and disconnects on. `describe` replies name the `server`
  version.
- A panic inside a tool no longer kills the MCP server, the control port,
  or the window: the call returns an internal error and the document is put
  back as it was before the call.
- MCP `reload` hands its state over in a new owner-only directory with a
  random name, in files it creates owner-only, not at a predictable path in
  the shared temporary folder.

## 0.3.5 – 2026-11-21

### Changed

- The Mac App Store build has no network entitlements, as App Review asked:
  `--control`, `froxel mcp --connect` and `--launch`, and the Godot/Blender
  bridge say to use the dmg or Homebrew Froxel. Headless `froxel mcp` works
  as before.

### Fixed

- The macOS window no longer calls the private
  `CGSSetWindowBackgroundBlurRadius` (from winit), which App Review rejects.

## 0.3.4 – 2026-11-20

### Added

- Linux channels: a signed apt repository on GitHub Pages, COPR (Fedora,
  RHEL, EPEL), the openSUSE Build Service, the AUR (`froxel-bin`), the Snap
  Store, Flathub (`com.lonje.Froxel`), and a Homebrew tap (macOS cask, Linux
  formula), filled from a published release by `linux-repos.yml`; ebuild,
  Void template, FreeBSD port, and nixpkgs recipes as an artifact; and a Nix
  flake (`nix run github:theromis/Froxel`). Linux packages now carry AppStream
  metadata (`com.lonje.Froxel.metainfo.xml`) and the release tarball the
  hicolor icons. Not run yet: every channel needs its account and secret
  (docs/releasing.md, "Linux channels").
- A Mac App Store build: the `Mac App Store` job of `release.yml` makes a
  sandboxed `Froxel.app` (`packaging/macos/appstore.sh`, App Sandbox
  entitlements in `packaging/macos/Froxel.entitlements`) signed for the store
  and its installer `.pkg`, the `store-<version>-macos` artifact; with
  `upload-stores` it goes to App Store Connect beside the iOS build, and with
  `submit-review` to review (`tools/asc_release.py --platform MAC_OS`). In the
  sandbox, **File > Grant Folder Access…** gives MCP tools a folder for good
  (security-scoped bookmarks, also kept for Open Recent), and a path outside
  the container and the granted folders fails with a note saying so. Not run
  yet: the store certificates, profile, and the macOS platform of the App
  Store Connect record are still to be set up.
- Android stores: store metadata for F-Droid in
  `fastlane/metadata/android/en-US` and its build recipe
  (`packaging/android/fdroid`), and `upload-stores` jobs for the Amazon
  Appstore and the Samsung Galaxy Store. The APK now has the same
  versionCode as the Play bundle (`packaging/android/apk.sh`), so a
  release updates its prereleases.
- Windows channels: a Microsoft Store MSIX for x64, x86, and arm64 and an
  `.msixbundle` (`packaging/windows`; `froxel` on the PATH through an
  execution alias, `.vox` files open in it), built unsigned for the Store
  to sign and sent to Partner Center by `upload-stores`; and, when a
  release is published, a winget manifest (`Lonje.Froxel`), the Scoop
  bucket in this repository (`bucket/froxel.json`), and a portable
  Chocolatey package, all from the release zips and their checksums
  (`.github/workflows/windows-repos.yml`).
- Registry listings for the add-ons and the MCP server (`docs/registries.md`).
  The repository is a Claude Code plugin marketplace: `claude plugin
  marketplace add theromis/Froxel`, then `claude plugin install froxel@froxel`
  installs the `froxel mcp` server and the agent skill together. The Blender
  add-on is now an extension (`blender_manifest.toml`, Blender 4.2+, network
  and files permissions), built and validated with Blender 4.2 LTS by the
  `addons` job, ready for extensions.blender.org. Releases also carry
  `froxel-<version>-godot-assetlib.zip` for the Godot Asset Library, and
  `tools/godot_assetlib.py` posts a new version to it. A published release
  pushes the `ghcr.io/theromis/froxel-mcp` image and publishes `server.json`
  (`io.github.theromis/froxel`) to the official MCP Registry
  (`mcp-registry.yml`, GitHub OIDC); `glama.json` lets the owner claim the
  Glama listing. `tools/sync_versions.py` keeps all of these at the
  `Cargo.toml` version, and the release fails when one is behind. Not done
  yet: the first Blender, Godot, and Glama submissions, which need accounts,
  and the first registry run, which needs a release.
- itch.io and Steam uploads: the `game-stores.yml` workflow pushes a
  published release to itch.io with butler, one channel per platform
  (`osx-universal`, `windows-x64`, `windows-x86`, `windows-arm64`,
  `linux-x86_64`, `linux-aarch64`, `android`) with an `.itch.toml` launch
  manifest, and uploads the Windows x64, macOS, and Linux x86_64 depots to
  Steam with steamcmd, live on a beta branch only. Prereleases skip itch.io.
  The Steam store text is `packaging/steam/store.md`. Not run yet: the
  itch.io project and the Steamworks app are still to be set up.
- Linux `.rpm` packages for Fedora, RHEL, CentOS Stream, Rocky, Alma, and
  openSUSE (x86_64, aarch64, riscv64). The x86_64 and aarch64 Linux builds
  now need glibc 2.28 instead of 2.35, so they also run on RHEL 8 and its
  rebuilds, Debian 10 and 11, and Ubuntu 20.04.
- Blended shapes: spheres, ellipsoids, rounded boxes, capsules (tapered, or
  bent through points), and tori as signed distance fields joined by a
  smooth minimum, so they flow into each other like clay (MCP
  `blend_shapes`, Rhai the same, `froxel blend`, and the Blend shapes
  section). Each shape is a union, a soft subtract (a groove its palette
  lines), or an intersect, with its own fillet `k`, slot, and turn; cells
  take the slot of the shape they are deepest inside, or of the last listed
  shape that holds them, with an optional dithered seam. It takes `grow`, a
  box, `mode`, `mirror`, and `space` world. Example: `blob_snowman.rhai`.
- Radial relief: regular, shallow, sloped recesses repeated evenly round an
  axis (MCP `radial_relief`, Rhai the same, `froxel relief`, and the
  Radial relief section). Flutes groove a column, vase, urn, or barrel
  side, spaced along each slice's ring of surface cells and following the
  outer surface, round or square, with cupped or tapered ends; gores dish
  a dome's segments between proud, optionally raised ribs, fading at the
  crown and the foot. A `u`, `v`, or `flat` section 0.5 to 4 cells deep,
  with the slope carried by shade and light tones made from each cell's
  own slot. Examples: `fluted_column.rhai` and `gored_dome.rhai`.
- Edit a posed part where it is drawn. With a preview pose (the Pose section
  or `set_pose`), the brush, line, box, face, sculpt, and selection tools,
  the hover cursor, the selection shell, and the object outlines follow
  each object's bone, so a fin or a seat sculpted flat on its own grid can
  be shaped at its angle on the body without baking it. Object mode drags a
  posed part with the pointer.
- A bone's rest turn: the saved angle its parts sit at, on top of its bind
  rotation (`set_bone` and `add_bone` `rest`, `set_bone` `restFromPose`,
  Rhai the same, the Bone section's Rest, and Keep as rest in the Pose
  section). The window, render, preview, and model view draw the part
  turned and its tools edit it there while its cells stay flat on their own
  grid. The `.vox` keeps it (`MVRG` version 2, only when a bone has one),
  `list_bones` reports it, and the glTF joint node rests at it, so a fin
  sculpted flat sits at its angle in a game with no clip.

### Changed

- `bake_scene` and `froxel bake-scene` take up to 32768 instances, not 4096,
  so a zone of many small path stones bakes as one file.
- MCP `export_variants` replies with a summary instead of the whole manifest:
  per set exported now its files, bounds, voxels, quads, and markers counted
  by kind, plus the manifest path and the names added, replaced, and kept.
  Six curve walls with collision boxes went from about 115,000 characters
  to 5,500. `reply: "full"` returns the manifest as before; the manifest
  file is unchanged. `export_mesh` and `export_models` count the markers by
  kind the same way, with `reply: "full"` for every marker.

### Fixed

- The marquee and the Project line hit a moved object's cells where they
  are drawn, not as if the object sat at the origin.

## 0.3.3 – 2026-11-12

### Fixed

- iOS: the app launches on iOS 27. It now adopts the UIScene lifecycle
  (a scene delegate in a patched winit and a scene manifest in `Info.plist`);
  built with the iOS 26 SDK, it used to stop at launch.

### Added

- Pixel-art lines: `pixelate_views` (and `downscale` on `carve_from_views`,
  `paint_from_views`, and `optimize_to_views`; Rhai `pixelate_views`, the
  Pixelate views section's Lines, `froxel pixelate`) keeps a drawn line
  thinner than a cell (an eye's ring, a mouth, a belly's edge) as a line of
  cells in its colour (`lines`, on by default), where the vote used to give
  every cell to the fill around it. `outline` keeps the silhouette's outline
  too; without it the outline's pixels vote only where nothing else does,
  so no stray dark cell is left on the rim. `mergeLines` (default 0.2)
  merges the stroke colours near the commonest one, such as an outline
  blended into a shadow, so a view has one outline colour.
- Fill holes: the mask edit `fillHoles` (every views tool and
  `compare_silhouette`, the Compare section's and Pixelate views' Fill
  holes, `froxel pixelate --fill-holes`) inks again, in the image's colour,
  the background regions a view encloses, so white eyes and teeth on a
  white sheet are no longer keyed out as background.

## 0.3.2 – 2026-11-10

### Fixed

- MCP `carve_from_views` takes the top-level `tolerance` and `alphaThreshold`
  its description promises, and `orient_to_views` and `optimize_to_views`
  the top-level `alphaThreshold`: the handlers already applied them to every
  view without its own, but the schemas left them out, so the calls were
  refused as unknown arguments.
- A colour parameter reads one way everywhere (`set_params`, `export_variants`,
  `preview`, `froxel variants`, `froxel bridge`): whole numbers 0..255, or 0..1
  when every channel is at most 1 and one has a decimal point. `[1, 1, 1]` is
  near black and `[1.0, 1.0, 1.0]` white. The bridge used to take only 0..1 and
  `set_params` only whole numbers, so a client sending whole 0..1 values such as
  `[1, 0, 0]` must now write `[1.0, 0.0, 0.0]`; Godot and the addon already do.
- `objectName/param` keys now resolve, as documented, so a variants manifest's
  `params` can be passed back unchanged.

### Added

- Coverage import: `import_mesh` `coverage` (Rhai `voxelize`, the Import
  mesh section's Coverage, `froxel import --coverage`) keeps a cell only
  when that share of it is solid on a voxelization 2 to 4 times finer,
  instead of every cell the surface touches, so a small creature's legs and
  fins do not merge into lumps; `keepThin` (default true) keeps a part
  thinner than a cell as the one cell its midline crosses, as a voxel
  remesher keeps thin sheets. `minFeature` reports the imported parts
  thinner than N cells.
- Deform scale: MCP `deform` `op: "scale"` (Rhai `deform("scale", ...)`, the
  Deform section's Scale, `froxel deform`) enlarges or shrinks a part about
  `point` by `factor` (or per axis): the cells within `radius` as one rigid
  piece, easing back to none over `falloff` cells, so a small creature's
  head, eyes, or fins get the cells they need without moving the rest. A
  falloff that would fold cells is refused. `minFeature` N on any deform
  reports the parts of the result thinner than N cells (`thin`: cells,
  count, and the largest parts with bounds and thickness).
- Pixelate views: MCP `pixelate_views`, Rhai `pixelate_views(views, opts)`,
  the Pixelate views section, and `froxel pixelate` turn an orthographic
  views sheet into pixel art at the cell grid before it is carved or
  painted, for creatures 20 to 60 cells long: one small palette shared by
  every view (k-means in Oklab with the accent guard), each cell the colour
  that holds most of a centre-weighted kernel over its footprint (never a
  mean), small salient features (eyes, pupils, teeth, nostrils, spots) kept
  at least `minCells` cells, cells on the midline of parts thinner than a
  cell kept inked (`thin`), and a `despeckle` pass. The reply's views
  (rows and legend) go straight into `carve_from_views` and
  `paint_from_views`, which also take the options as `downscale`; `png`
  writes the pixel art for checking.
- Upright import: `import_mesh` `orient: "upright"` (Rhai `voxelize`, the
  Import mesh panel's Orient, `froxel import --orient upright`) stands a
  tilted image-to-3D mesh level from its shape before voxelizing it: the
  thinnest principal axis up within `maxTilt` (default 40 degrees), signed
  so the form narrows upward, and the taller end of its long axis toward
  −Y; round shapes keep their up or yaw. `{upright: true, ...views}` stands
  it up and then searches only the yaw against the sheet, and the views
  search of `orient` and `orient_to_views` takes a lone sheet `path` (its
  `measure_sheet` layout).
- Split parts: MCP `split_parts`, Rhai `split_parts(object, parts, opts)`,
  the Split parts section, and `froxel split-parts` cut one blockout into
  its rig parts in one undo step: every cell goes to the part whose seed
  (a point, a bone's pivot, or a point marker) is nearest through the solid
  (geodesic, Euclidean as the other metric and the fallback), on the kept
  side of the part's cutting planes, and each part becomes its own object
  at world [0, 0, 0], bound to the bone of its name.
- Reduce palette: MCP `reduce_palette`, Rhai `reduce_palette(opts)`, the
  Reduce palette section, `froxel reduce-palette`, and `import_mesh` `clean`
  (Rhai `voxelize`, the Import mesh panel's Clean, `froxel import --clean`)
  clean up the noisy colours of a voxelized mesh in one undo step: `colors`
  clusters them in Oklab with an accent guard that keeps eyes and mouths
  (clusters take over their own slots in place), or `palette` snaps them to
  slots or `#rrggbb` colours, then `despeckle` passes of a surface majority
  filter recolour lone specks; `protect` keeps slots as they are.
- Paint from views: MCP `paint_from_views`, Rhai `paint_from_views(views,
  opts)`, the Paint from views section, and `froxel paint --tool
  paint_from_views` recolour every surface cell of an object (or of several
  objects together) from a whole views sheet in one undo step: each cell
  from the views that see it (the first solid cell of its column), by the
  view its normal faces most, blended within a seam angle or softly, mixed
  in Oklab and quantised into the object's slots, given slots, or a few new
  slots clustered from the sheet with an accent guard for eyes and mouths.
  A lone sheet path reads the `measure_sheet` layout; a missing right view
  is the left one mirrored.
- De-terrace: MCP `deterrace`, Rhai `deterrace(opts)`, the De-terrace
  section, and `froxel deterrace` take the one-cell contour terraces out of a
  voxelized smooth mesh, in one undo step: `blocks` re-quantizes the object
  into cubes of 2 to 4 cells within a tolerance of its surface, and `stagger`
  breaks the step edges of its top surface into seeded teeth, reporting the
  one-cell steps and the longest straight run before and after. It runs in
  `batch`.
- Orient to views: MCP `orient_to_views`, Rhai `orient_to_views(views,
  opts)`, the Orient to views section, and `froxel orient` turn an object to
  the axis-aligned turn (24, or 4 upright) and fine yaw (or tilt) steps whose
  silhouettes best match a views sheet by IoU, report each view's IoU before
  and after and the runner-up's margin, and scale it to a size, in one undo
  step. `import_mesh` (and Rhai `voxelize`, the Import mesh section, and
  `froxel import --orient`) take the same search as `orient` and voxelize
  the mesh already turned. Quarter-turn `rotation`s are now exact, so faces
  on cell boundaries stay there.
- Components: MCP `components`, Rhai `components(op, opts)`, and the
  Components section list an object's connected parts (6, 18, or 26
  neighbours), keep the largest, remove floaters under `minCells`, and
  delete, move, or split out the part holding a `seed`, first cut at its
  thinnest neck from an `anchor` (a minimum cut by max flow), in one undo
  step: a rider, moss tufts, and foam bits off an image-to-3D blockout.
- Hex palette colours: MCP `set_palette` (and its `entries`, and Rhai
  `set_palette`) takes `color` as `"#rrggbb"` or `"#rrggbbaa"`, or
  `[r, g, b, a?]`, besides `r`, `g`, `b`, as `background` and legends take
  colours. Rhai `set_slot(index, "#rrggbb")` and a hex field beside the
  palette dock's active colour do the same.
- Surface stroke: MCP `surface_stroke`, Rhai `surface_stroke(points, slot,
  opts)`, and the Surface stroke section paint a stroke through points that
  snaps to the object's nearest surface cells, with a `width`, a `depth`,
  `only` slots, and a smooth curve, or cut a groove with slot 0, in one undo
  step: seams between shell plates and markings on curved bodies, without a
  tube radius guessed to reach the surface. It takes `space` and runs in
  `batch`.
- Intersect mode: `mode: "intersect"` on MCP `fill_box`, `fill_ellipsoid`,
  `fill_rounded_box`, `fill_tube`, and `carve_from_views` (and their Rhai
  options) keeps only the object's solid cells inside the shape and erases
  the rest, as they are, so a boxy visual hull becomes an ellipsoid dome in
  one call. The Intersect section cuts the active object to a box, an
  ellipsoid, or a rounded box over the selection, and Carve from views has
  Keep inside only. `palette` is no longer required by the box fills in that
  mode; other tools refuse it.
- Clear object: MCP `clear_object`, Rhai `clear_object()` and
  `clear_object(object)`, and the Clear object section empty an object of
  every cell in one undo step, with no 2000000-cell box limit; its name,
  position, bone, script, and markers stay. It runs in `batch`.
- Recolor: MCP `recolor`, Rhai `recolor(from, to, opts)` and
  `recolor(pairs, opts)`, and the Recolor section replace one palette slot
  with another, or a map of several (a swap included), in a box or the whole
  object, in one undo step and with no shape change. It runs in `batch`.
- World cells: `space: "world"` on MCP `get_voxel`, `set_voxel`,
  `set_voxels`, `get_voxels`, `fill_box`, `fill_ellipsoid`,
  `fill_rounded_box`, `fill_tube`, `carve`, `smooth`, `loft`, `brush`,
  `carve_from_views`, `project_paint`, and `split_object` (and the same key
  in their Rhai options) takes world cells and subtracts the object's
  position first; the reply's coordinates come back in world cells. The
  Split object, Carve from views, and Paint from view sections have a World
  switch. `mirror_object` replies with the copy's `position`.
- Split object: MCP `split_object`, Rhai `split_object(object, opts)`, and
  the Split object section move (or copy) the cells of an object inside one
  or more boxes, or of some slots, into a new or an existing object, each
  keeping its world position, in one undo step: one `carve_from_views`
  blockout is cut into its rig parts. `invert` takes the rest.
- Baked light: the export option `bake` (MCP `export_mesh`, `export_models`,
  `export_variants`; `--bake` on `froxel export`, `variants`, `preview`, and
  `bridge`; Bake light in the Export panel) paints occlusion from real rays
  and a sun with shadows into the colour atlas, one texel per cell face. The
  material is `KHR_materials_unlit`, off by default, and deterministic. MCP
  `preview` `glb` and `froxel preview --input file.glb` draw a written file
  unlit. `examples/stacked_blocks.rhai` is a model to try it on.
- Fit to views: MCP `fit_to_views`, Rhai `fit_to_views(views, opts)`,
  `froxel fit`, and the Fit to views section refine the active object so its
  orthographic views match an approved views sheet (the crops of
  `carve_from_views`), with colours from a palette, in one undo step:
  excess rays are cleared, missing rays filled with cells every other view
  sees inside, a `reference` object's depth followed, rough cells tidied,
  and every seen cell recoloured to the nearest slot. Other visible objects
  count as cover and never change. `normalLimit`, a view's `color: false`,
  and `keep` decide which views colour which cells; a part with a hand-set
  face is fitted with `recolor: false`. `roundWeight` rounds the diagonal
  corners three axis views cannot see (a round head that the hull leaves a
  box) with superellipses in each section, or a `reference` object, while
  every silhouette stays. The reply gives each view's IoU,
  missing, excess, and colour error before and after. Inspired by Voxify3D
  (CVPR 2026), as a deterministic CPU search with no neural network.
  `examples/fitted_beetle.rhai` fits a boxy blockout to a beetle's views.
- Projected paint: MCP `project_paint`, Rhai `project_paint(view, rows,
  opts)`, `froxel paint`, and the Paint from view section recolour the
  active object's existing surface from one image projected along a view
  (the six sheet views, or `yaw` and `pitch`), in one call and one undo
  step: `depth` cells below the surface, `normalLimit` to leave steep sides,
  `only` to keep other slots, and a box. No cell is added or removed.
  `examples/painted_shell.rhai` paints a shell's plates onto a dome.
- Scene bake: MCP `bake_scene`, `froxel bake-scene`, and Bake scene… in the
  Export panel bake one placement of many `.vox` files together, at any yaw and
  scale, with mesh, plane, or height field occluders, into one merged `.glb`
  with one atlas (`examples/stacked_blocks_scene.json`).

- Silhouette tools: MCP `carve_from_views`, Rhai `carve_from_views(views,
  opts)`, `froxel carve`, and the Carve from views section fill the visual
  hull of 2 or 3 orthographic views (PNG crops with a background rule, or
  rows in a script) into the active object, coloured from the nearest
  view, optionally hollow and smoothed. MCP `compare_silhouette`, `froxel
  compare`, and the Compare silhouette section score the model's preview
  silhouette from a camera against a concept view (IoU, missing, excess,
  with a fitted or given uniform scale and offset) and write an overlay;
  the editor shows it over the viewport. `examples/carved_stump.rhai`
  carves a stump from three views.

- Mesh import: MCP `import_mesh`, File > Import Mesh… with the Import mesh
  section, and `froxel import` voxelize a `.glb`, `.gltf` (embedded or
  external buffers and textures), or `.obj` (with `.mtl` and textures) into
  the active object or a new one: every primitive under its node
  transforms, sized by cells, scale, or metres per voxel, rotated and
  anchored, solid (a vote of ray parity on three axes, so small holes do not
  empty it) or shell, coloured from the base-colour texture, factor, and
  vertex colours, and quantized into the palette (close slots reused, at
  most `maxNewSlots` added, or mapped to given `slots`). One undo step. Rhai
  `voxelize` runs the same voxelizer on a mesh the script builds
  (`examples/faceted_boulder.rhai`); scripts read no files.

- Preview overlays: MCP `preview` `overlay` (and `froxel preview
  --overlay`) draws collision boxes, points, and connectors over the model
  with their names, faded and dashed where the model hides them, and
  replies with each marker's pixel. The Render section's Markers on preview
  adds it to Save preview and contact sheets.

- Contact sheets and camera presets: MCP `preview` and `froxel preview`
  take `inputs` (several `.vox` files, or the open document with
  parameters), `variants` (parameter sets of the scripted document), and a
  `reference` concept PNG, and lay them out in one labelled PNG grid.
  `preset` names a camera (`game`: orthographic, yaw −60, pitch 25), and
  `presets` / `--presets` define or override presets; `set_view` takes
  them too. The Render section has Sheet of files…, Sheet of variants…, and
  Reference…, and the Camera section a Game view button.

- Rhai strings: `"ledge_" + 4`, a number or bool on either side of `+`
  with a string, `+=`, `to_string`, and `len`, so loops name markers and
  objects; backtick interpolation (`` `ledge_${i}` ``) works too.

- Column relief: MCP `column_relief`, Rhai `column_relief(box, facing,
  palette, opts)`, and the Relief section break a cliff face into columns
  of random width that stand out of it and end at uneven heights around a
  crown, cutting the crown above short ones unless `lower` is false. The
  face is found in the cells, so swept, curved walls work.
  `examples/gorge_wall.rhai` uses it and keeps its ledge flat with
  `exclude`.

- Protected boxes: `exclude` on MCP and Rhai `scatter`, `joints`,
  `weather`, `moss`, `algae`, and `vines` (one inclusive box or a list of
  up to 64) keeps walking surfaces whole: no cell inside is cut, chipped,
  recoloured, or grown on, and no debris rests in one. The Protect section
  holds the boxes for the Scatter, Joints, Weather, and Growth sections.

- `examples/gorge_wall.rhai`: a fractured, mossy gorge wall swept along a
  curve, with algae, vines, and markers, and
  `examples/gorge_wall_variants.json` for variant export.

- Variant export: MCP `export_variants`, `froxel variants`, and the Export
  panel's Export variants… bake a scripted document once per parameter set
  and write a `.vox` and a `.glb` per set with the `export_models` mesh
  options, plus a manifest of each set's parameters, markers, and bounds.
  The document and its undo history stay as they were.

- Markers: MCP `set_marker`, `remove_marker`, and `list_markers`, Rhai
  `marker`, `collision_box`, and `connector`, and the Markers section name
  points, collision boxes, and connectors on an object. The `.vox` keeps
  them (`MVMK`), the export replies list them, and mesh export writes each as
  a glTF node with `extras.froxel` and the scene's `extras.froxelMarkers`.

- Sweep: MCP `sweep`, Rhai `sweep(points, profile, slots, opts)`, and the
  Sweep section fill a polygon or rounded-rectangle cross-section along a
  polyline or smooth curve, perpendicular to it, with twist and scale per
  point and strata bands, for curved walls, banks, and ledges.

- Growth: MCP `moss`, `algae`, and `vines`, the Rhai functions of the same
  names, and the Growth section grow plants on exposed faces filtered by
  face, facing, and a height band: moss cushions and ragged curtains, an
  algae band that thins upward in clumps, and vine strands graded to the tip
  with blooms. The caller gives the slots and their motion.

- Weather: MCP `weather`, Rhai `weather(x0, y0, z0, x1, y1, z1, opts)`, and
  the Weather section chip edges and corners, dent pits into flat faces,
  and add subtle colour noise on exposed stone; uncovered faces take a
  `broken` slot.

- Joints: MCP `joints`, Rhai `joints(x0, y0, z0, x1, y1, z1, pattern, opts)`,
  and the Joints section cut real joint gaps into stone: vertical columns of
  random widths, running bond courses, or a crack network, `width` wide and
  `depth` deep under the surface, with a `dirt` slot at the bottom.

- Script document tools: `get_voxels`, `set_voxels`, `set_palette` (alpha
  and motion), `set_object`, `remove_object`, `mirror_object`, `add_bone`,
  `set_bone`, `remove_bone`, `bind_object`, `list_bones`, `set_pose`,
  `clear_pose`, `add_clip`, `set_clip_keys`, `list_clips`, and
  `remove_clip`, plus `has_bone`, `has_clip`, and `has_object`. Object, rig,
  clip, and palette calls are recorded and replayed through the MCP tools
  after the script, in order, in the regenerate's undo step; a failing call
  names its line and puts the document back.

- Script shape tools: Rhai scripts have `fill_ellipsoid`, `fill_rounded_box`,
  `fill_tube`, `fill_box` with a mode, `carve_box`, `carve_ellipsoid`,
  `carve_rounded_box`, `carve_tube`, `smooth`, `break_end`, and `scatter`.
  They run the MCP tools' argument checks and shape code, with the MCP
  options in a trailing map such as `#{mode: "empty", aspect: 0.5}`. Scripts
  also gain `sqrt`, `pow`, `PI`, `min`, `max`, `clamp`, `ceil`, `round`,
  `tan`, and `push`, `pop`, `insert`, and `remove` on arrays.
  `examples/hollow_log.rhai` is a hollow log with roots and a snapped end.

- Colour atlas mesh export: MCP `export_mesh` and `export_models` take
  `colorAtlas`, the Export panel has **Colour atlas**, and `froxel bridge`
  takes `--color-atlas`. Coplanar faces merge whatever their palette slot, and
  each cell's colour goes into a per-mesh texture with nearest filtering.
  Faces of different motion or opacity still stay apart. Where a corner of
  another face lands on an edge, it becomes a vertex of the merged face's
  outline instead of cutting the face, so seams stay closed without
  multiplying quads. On noisy palettes this roughly halves the triangles
  (a pond bed 79.5k to 34.2k). One rigid mesh only: not with a skeleton,
  `splitObjects`, or `vertexColors`.

- Script list parameters: `param_floats`, `param_vec2s`, and `param_vec3s`
  declare a list of numbers or of 2D or 3D points with a range and a longest
  length, for a polyline or a curve. The `.vox` keeps them with the other
  parameters (`MVSC` kind 4). The Script panel edits a list as one line of
  text. MCP `set_params`, the bridge `evaluate`, Godot `set_parameter`, and
  `variants.json` take a JSON list and refuse one that is too long or out of
  range. The Godot inspector shows them as packed arrays and Blender as a
  JSON text field. Scripts can loop over an array with `for` and call `len()`.
- Hand sculpting is a named workflow, described in `docs/hand-sculpting.md`:
  block out with fills, refine with `set_voxels`, render after every step.
  The MCP server instructions point to it.
- The release workflow builds an Android arm64 APK, an iOS ipa, and an iOS
  simulator app. They are signed when the signing secrets in
  `docs/releasing.md` are set.
- Store builds: the release workflow makes a Google Play App Bundle and, with
  an App Store profile, an App Store ipa, and with `upload-stores` sends them
  to Google Play's internal track and TestFlight. The iOS app carries a
  privacy manifest. Both stores get the build number from
  `packaging/build_number.sh`. See `docs/releasing.md`.
- The release workflow's `submit-review` input sends the build for App Store
  review and Google Play production review, with release notes from this
  changelog.
- The Godot **FroxelBridge** node has Bake settings: **Bake Voxel Size**
  (metres per voxel), **Bake Origin** (Source, Center or Bottom Center of the
  geometry), **Bake Apply Transform** (keep the node's own transform) and
  **Bake Collision** (none, a box or an upright capsule around the geometry).
  With any of them set, the baked scene is ready to place: an unscaled root
  with a `Visual` child and a `Collision` StaticBody3D. The preview shows the
  voxel size and origin too. The headless `bake.gd` takes `--voxel-size`,
  `--origin` and `--collision`. The defaults bake the raw import as before.
- `tests/bridge_godot.py` bakes through the Godot node with `GODOT_PATH` and
  checks the scenes with the bridge stopped.

### Changed

- The Android package is `com.lonje.froxel`, as on iOS and macOS, and
  targets Android 16 (API 36). An APK from an earlier release installs beside
  it instead of updating.

### Fixed

- A failed Godot bake leaves the previous scene in place. The scene is written
  beside the target first and moved over it only when it is complete.
- The Godot plugin embeds the palette texture when it imports a model. In the
  editor it used to extract the texture as a file beside the glb, which failed
  outside `res://`, so the preview and **Bake standalone scene** came out
  untextured.
- The Godot inspector shows a script's parameters under one object heading
  instead of the same heading twice.
- `examples/lily_pad.rhai` lays the lily pad flat. It used to stand on its
  edge, because `.vox` has Z up.
- `froxel render --gpu` renders large frames such as 3840x1646 and 5244x2950.
  It used to panic, because the headless device kept wgpu's default buffer
  limits. It now asks for the adapter's limits, and a frame that still does
  not fit exits with an error that suggests the CPU tracer. Render mode
  falls back to the CPU tracer for such a frame instead of panicking.

## 0.2.0

Froxel models can now live inside Godot and Blender. Open a scripted `.vox`
with `froxel bridge`, and the Godot plugin or the Blender add-on shows its
parameters as sliders. Move one and the model is rebuilt and reimported, bones
and animation clips included. When it looks right, bake it into an ordinary
scene that no longer needs Froxel.

### Added

- **Godot and Blender bridge.** `froxel bridge --input model.vox` serves a
  document on `127.0.0.1`, and `froxel --bridge PORT` serves the open editor,
  so edits in the window show up in the next import. Each change is one undo
  step, and a rejected value or a failing script leaves the model as it was.
  See [docs/bridges.md](https://github.com/theromis/Froxel/blob/v0.2.0/docs/bridges.md).
- **Godot plugin**, `froxel-0.2.0-godot-addon.zip`. It adds a FroxelBridge node
  with live sliders and **Bake standalone scene**. A headless script bakes one
  `.tscn` per entry of a `variants.json`. Tested with Godot 4.5; needs 4.3+.
- **Blender add-on**, `froxel-0.2.0-blender-addon.zip`. It adds a Froxel tab in
  the 3D View sidebar, with sliders clamped to each parameter's range and
  **Bake into scene**, which keeps the rig working. Tested with Blender 5.2;
  needs 4.2+.
- `examples/lily_pad.vox`, a scripted lily pad with four parameters to try the
  bridge on.

### Fixed

- A click with the brush adds or removes one voxel. Held for a few frames, it
  used to stack a column toward the camera in Add mode, or dig a hole in
  Remove mode. A drag now paints one layer over the model as it was when the
  stroke began.
- The `--control` port now starts on Windows. Its token used to come from
  `/dev/urandom`, which Windows does not have.

## 0.1.0 – 2026-10-24

First release.

- Opens and saves MagicaVoxel `.vox`, including groups, layers, hidden objects,
  animation frames, and materials.
- Brush, shape, face, generator, mutator, and selection tools, plus object mode.
- Bones, poses, and animation clips, exported to glTF.
- Path-traced Render mode on the GPU (wgpu), with a CPU fallback.
  `froxel render` renders headless.
- glTF export with merged faces and a palette texture or vertex colours.
- Rhai generator scripts with sliders for their parameters.
- MCP server for AI agents, headless or connected to the window.
- Builds for macOS (universal, signed and notarized), Windows (x64, x86, ARM64),
  Linux (x86_64, aarch64, riscv64), and FreeBSD (x86_64).
