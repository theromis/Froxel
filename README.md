<p align="center"><img src="packaging/icons/hicolor/256x256.png" width="128" alt="Froxel"></p>

<h1 align="center">Froxel</h1>

<p align="center">
A voxel editor with a path tracer and an MCP server, written in Rust.<br>
macOS, Windows, Linux, FreeBSD, Android, iOS, and the browser.
</p>

<p align="center">
<a href="https://github.com/theromis/Froxel/releases/latest"><b>Download</b></a> ·
<a href="#mcp-let-an-agent-build-models">MCP</a> ·
<a href="#scripting">Scripting</a> ·
<a href="#godot-and-blender">Bridges</a> ·
<a href="#command-line">Command line</a> ·
<a href="#build-from-source">Build</a>
</p>

<p align="center">
<a href="https://glama.ai/mcp/servers/theromis/Froxel"><img src="https://glama.ai/mcp/servers/theromis/Froxel/badges/score.svg" alt="theromis/Froxel MCP server"></a>
</p>

![Froxel editing the frog: tools and palette on the left, the viewport with its skeleton, the inspector and the objects on the right](docs/images/editor.jpg)

Froxel opens and saves MagicaVoxel `.vox` files, edits them with brushes, shapes,
and selections, path-traces them on the GPU, and exports glTF with bones and
animation clips. An AI agent can drive all of it through the built-in
[Model Context Protocol](https://modelcontextprotocol.io) server.

## Features

- **`.vox` in and out.** Keeps groups, layers, hidden objects, animation frames,
  and materials (`_diffuse`, `_metal`, `_glass`, `_emit`). Files saved by Froxel open
  in MagicaVoxel.
- **Editing.** Brush, line, circle, square, box, face fill, generators, mutators,
  marquee, box select, and flood select. Add, remove, and paint modes. Object mode
  moves, rotates, mirrors, and flips whole objects. Each stroke undoes in one step.
- **Characters.** Bones, rigid binding of objects to bones, poses, and animation
  clips, saved in the `.vox` file and exported to glTF.
- **Render mode.** A path tracer with sky, sun, metal, glass, and emission. It
  accumulates on the GPU through wgpu (Metal, Vulkan, DX12, WebGPU) and falls
  back to the CPU. Denoising is built in. With One frame on (the default) an orbit or edit shows the
  edit view and a new frame starts once the view holds still; off, it renders
  live and starts over on every step of an orbit and edit.
- **glTF export.** `.glb` with merged coplanar faces, no T-junctions, and a palette
  texture or vertex colours.
- **Mesh import.** A `.glb`, `.gltf`, or `.obj` sculpted in Blender or made by an
  image-to-3D tool, voxelized solid or as a shell at a cell count or a voxel size
  in metres, its texture and vertex colours quantized into the palette.
- **Scripts.** Objects can carry a sandboxed [Rhai](https://rhai.rs/) script with
  sliders for its parameters.
- **Bridges.** Godot and Blender can drive those sliders and import the mesh
  live, then bake a standalone scene. See [docs/bridges.md](docs/bridges.md).
- **Automation.** An MCP server for agents and a command line for batch renders.

<p align="center"><img src="docs/images/turntable.gif" width="320" alt="The frog turning on a turntable, rendered frame by frame with froxel run render"></p>

## Asset library and sprites

Open **File → Model Library** (Cmd+Shift+L on Mac, Ctrl+Shift+L elsewhere)
or select **Library** in the status bar. On a phone or tablet, use the
folder button, then **Library**. Browse the built-in Frog, Alpine and
Porcini models or search for **Rhai** to find the 11 parametric models.
Open **Pine Grove** to edit a forest of linked trees. The
[scene tools](docs/scenes.md) also group objects and snap them to grids or connectors.
Turn previews and save your own models with **Add current**.
Use **Check current** to find empty objects and disconnected parts.
Choose **Open copy** for a complete editable document or **Insert voxels**
to place static parts alongside your current scene in one undo step.
On desktop, **Choose folder** connects a folder of VOX files or a catalog
built with the optional tool below.

Open **File → Sprite Studio** (Cmd+Shift+P on Mac, Ctrl+Shift+P elsewhere)
or select **Sprites** in the status bar to draw the model, its poses and
its animation clips from 4, 8 or 16 directions into a sprite sheet with a
fixed scale and pivot, and export the PNG with optional frame metadata in JSON
([Sprite Studio](docs/sprites.md)).

[Build a searchable offline library](docs/asset-library.md) from VOX files
and editable JSON recipes. Review disconnected parts, inspect four views,
export GLB models and make transparent sprite sheets in 4, 8 or 16 directions.

## Install

| System | Install |
|---|---|
| macOS 11+ | `brew install --cask theromis/froxel/froxel`, or the signed and notarized `.dmg` |
| Windows 10 1809+ | [Microsoft Store](https://apps.microsoft.com/detail/9NZZHD2J1JJZ), or `scoop bucket add froxel https://github.com/theromis/Froxel` then `scoop install froxel` |
| Debian, Ubuntu | Froxel's apt repository ([commands](docs/installation.md#debian-ubuntu-mint-pop_os)), or the `.deb` |
| Fedora, RHEL 8+ | `sudo dnf copr enable theromis/froxel && sudo dnf install froxel` |
| openSUSE | Froxel's OBS repository ([commands](docs/installation.md#opensuse)) |
| Any Linux | `sudo snap install froxel`, `brew install theromis/froxel/froxel`, `nix run github:theromis/Froxel`, or the `.tar.gz` |
| FreeBSD | the `.tar.gz` |
| Android 7.0+ | [Google Play](https://play.google.com/store/apps/details?id=com.lonje.froxel), or the `.apk` |
| Godot 4.3+, Blender 4.2+ | the add-on zips ([Godot and Blender](#godot-and-blender)) |

Files are on the [latest release](https://github.com/theromis/Froxel/releases/latest)
with a `SHA256SUMS.txt`. Froxel is not in any distribution's own repositories
yet: `apt` and `dnf` find it only after Froxel's repository is added.
[docs/installation.md](docs/installation.md) has every channel and system,
what is still in review (Mac App Store, iOS App Store, winget), and
how the builds are signed ([CODE_SIGNING.md](CODE_SIGNING.md)). Linux needs a
Vulkan driver (Mesa or the GPU vendor's).

Try it on the frog, [`examples/frog.vox`](examples/frog.vox), or on the scripted
lily pad, [`tests/fixtures/examples/lily_pad.vox`](tests/fixtures/examples/lily_pad.vox).

## Phones and tablets

<img src="docs/images/ios.jpg" width="240" align="right" alt="Froxel on an iPhone: the frog with its skeleton, the file button above, and the tool, mode, colour and undo strip below">

On Android and iOS the top-left menu opens files, the model library,
objects and language settings. The top-right button toggles the Inspector.
Use the same six tabs, filter and stars as on desktop. Script and clip
controls expand in place. The bottom strip keeps editing and undo in reach.

- **One finger** uses the active tool.
- **Two fingers** orbit and pinch to zoom. **Three fingers** pan.
- **Long-press the colour**, then tap a voxel, to pick its colour.

With at least 700 × 560 points of usable space, the workspace tabs sit
across the top and the Inspector and Objects/Bones tree dock on the right.
Swipe the workspace row if the labels extend beyond it. At 1024 × 680
points the tools and palette also dock around the viewport in Edit mode.

Smaller windows put the workspaces in a menu. Panels open below the model
in portrait and beside it in landscape when at least 620 points wide.
Resize the window or rotate the device to switch layouts. To preview on a
computer, set `FROXEL_MOBILE_UI` to `tablet`, `1` or `landscape`.

<br clear="right">

## In a browser

Open <https://theromis.github.io/Froxel/app/>. It is the same editor, compiled to
WebAssembly, and it keeps the files in the browser's storage. To build the
page and open it on this machine, use Python 3.12 or newer (the `python3`
that comes with macOS is older):

```sh
rustup target add wasm32-unknown-unknown
python3 tools/build_web.py --serve 8080     # http://localhost:8080
```

It has no MCP server, bridges, or command line. [docs/web.md](docs/web.md)
says what differs, and how to put the page on a site.

## Apple Vision Pro prototype

Froxel Space places a voxel grid in a mixed immersive space. The native
visionOS app shares the Rust editor, undo history logic and VOX format with
desktop Froxel. Choose a model from the shared library, move and scale it
with two pinches, or export a static USDZ. On an Apple silicon Mac with Xcode and the visionOS SDK,
install the simulator target and build from the repository root.

```sh
rustup target add --toolchain stable aarch64-apple-visionos-sim
visionos/build-simulator.sh
```

See the [simulator launch instructions](docs/research/visionos-rust-progress.md#launch-on-the-simulator).
The simulator supports indirect input. The direct hand tests use synthetic
joint positions. Physical headset validation is pending.

## Recover unsaved work

While the editor runs, it checks for unsaved changes every 45 seconds,
waiting for a second without a press or key so the copy does not slow an
edit.
It keeps one VOX copy of each document, the newest, in the recovery folder
next to the recent-files list. A saved document is known by its path; each
untitled document gets an identity of its own, so two untitled documents
left unsaved in two runs keep a copy each. On launch, Froxel lists the
newest intact copy of up to eight documents, together at most 256 MiB, with
the document's name and the time of the copy; older and damaged copies and
documents past those bounds are deleted. A normal save, document switch or
confirmed close retires the current copies. A running editor locks its
copies, and another running editor does not list them.

After an interruption, choose **Recover** to open a copy as an unsaved
document, **Decide next launch** to keep the copies for later, or **Delete
copy** and confirm to remove one. After recovering one copy, the others
wait for the next launch. Save the recovered document under a new name: it
is offered as the original name with "(recovered)".
The original stays untouched. Recovery has the same size and content
limits as a VOX save. It excludes undo history and preview poses.
Changes since the last completed copy can be lost.

## Desktop workspaces

Use **Model** for voxel edits, **Scene** for whole objects and **Sculpt**
for the sculpt brush. **Animate** opens the Bones tree and the clip timeline.
**Render** switches to the tracer. **Sprites** opens Sprite Studio.

The Inspector groups controls under Object, Modify, Generate, Render,
Animate and Advanced. Hover over an icon for its name. **Auto** follows
the selected tool, mode or bone. Click it to lock the current tab.
Pin frequently used sections with the star. The editor remembers pins,
expanded sections and the lock in its support folder (`layout.json`).
**All** shows the original continuous list.

Drag the divider above the tree to resize it. Double-click the Inspector,
Objects or Bones heading to expand that dock or bring the other one back.
Script and Timeline open below the viewport. Advanced opens the document,
project, model check, import and export controls in separate windows.

## Controls

- **⌘K** opens Commands. Type part of a workspace, tool, section or menu
  action name. Click a result or press Enter to take the first match.
- **/** focuses the Inspector filter. It accepts localized and English section names.
- **F10** hides or restores the desktop interface. Escape also restores it.

- **Right-drag** orbits. **Scroll** zooms. **Space-drag** or middle-drag pans.
- **Left-drag** uses the active tool.
- **V** brush, **L** line, **C** circle, **Q** square, **B** box, **F** face,
  **N** generator, **P** tube, **S** sculpt, **U** mutator, **M** marquee,
  **K** box select, **W** flood select. Each tool's tooltip names its key.
- **T** add, **R** remove, **G** paint. These three apply in Model mode.
- **Tab** switches Model and Object mode.
- **.** frames the selection (View > Frame Selected): the picked voxels, the
  chosen objects, or the active one. **Home** frames every shown object (View >
  Frame All); on a Mac laptop keyboard Home is **Fn+←**. A double click on a row
  of the Objects list frames that object.
- In Object mode, **X / Y / Z** rotates the active object. **Shift** flips it.
- **⌘Z / ⇧⌘Z** undo and redo. **⌘C / ⌘X / ⌘V** copy, cut, and paste.
- **⌘N / ⌘O / ⌘S / ⇧⌘S** new, open, save, and save as.
- **⇧⌘E** exports a glTF `.glb` with a palette texture and merged faces.

On Windows and Linux, use **Ctrl** in place of **⌘**.

## MCP: let an agent build models

`froxel mcp` is a [Model Context Protocol](https://modelcontextprotocol.io) server.
An agent can create objects, place voxels, fill boxes and ellipsoids, set the
palette, add bones and clips, run scripts, export `.glb`, and path-trace a PNG
to check its work. The frog in these pictures was built this way.

In Claude Code, the plugin adds the server and the agent skill together. It
runs `froxel` from `PATH`, so install Froxel first (on macOS, link the app's
binary: `ln -s /Applications/Froxel.app/Contents/MacOS/froxel /usr/local/bin/froxel`):

```sh
claude plugin marketplace add theromis/Froxel
claude plugin install froxel@froxel
```

Or in a session: `/plugin install froxel --marketplace theromis/Froxel`.

Without the plugin, add the server by path. On macOS, after installing from the dmg:

```sh
claude mcp add froxel -- /Applications/Froxel.app/Contents/MacOS/froxel mcp
```

Also install the agent skill, [skills/froxel/SKILL.md](skills/froxel/SKILL.md),
which tells the agent when and how to use the tools (block out, preview after
every step, fit to reference views). Adding the server does not install it:
copy the `skills/froxel` folder into `~/.claude/skills/`, or without a clone:

```sh
mkdir -p ~/.claude/skills/froxel && curl -fsSL https://raw.githubusercontent.com/theromis/Froxel/main/skills/froxel/SKILL.md -o ~/.claude/skills/froxel/SKILL.md
```

Or add it to any MCP client's config. Releases from 0.3.4 on also go to the
official MCP Registry as `io.github.theromis/froxel`, a container image that
runs it headless (`docker run -i --rm ghcr.io/theromis/froxel-mcp`); see
[docs/registries.md](docs/registries.md).

```json
{
  "mcpServers": {
    "froxel": {
      "command": "/path/to/froxel",
      "args": ["mcp"]
    }
  }
}
```

Then ask for a model:

> Build a 16-voxel-tall voxel frog with big eyes and pink cheeks, give it a head
> and jaw bone, render it from the front, and export it to `frog.glb`.

`froxel mcp` works headless, with no window. To watch the edits happen, and let
the agent take screenshots and click controls, connect it to an open editor:

```sh
froxel mcp --connect 127.0.0.1:7979 --launch
```

`--launch` opens the window if it is not already running. The full tool list and
the connected mode are in [docs/mcp.md](docs/mcp.md).

Creatures and other one-off shapes are made by **hand sculpting**: block out
with box and ellipsoid fills, refine single cells, render after every step,
and compare with the reference. No script is stored. See
[docs/hand-sculpting.md](docs/hand-sculpting.md).
## Scripting

An object can carry a [Rhai](https://rhai.rs/) script. The editor shows a slider
for each parameter, and **Regenerate** rebuilds the voxels. Scripts run in a
sandbox with no file, network, or clock access, and saved files keep the voxels,
so the `.vox` still opens in MagicaVoxel.

<img src="docs/images/lily-pad-script.jpg" width="200" align="right" alt="A lily pad generated by tests/fixtures/examples/lily_pad.rhai">

```rhai
let radius = param_float("radius", 8.0, 3.0, 16.0);
let seed = param_int("seed", 1, 0, 9999);

set_slot(1, [18, 72, 28]);   // a palette colour
// …for each cell inside a wobbly disc:
set(ix, 0, iz, slot);
```

The whole lily pad is [`tests/fixtures/examples/lily_pad.rhai`](tests/fixtures/examples/lily_pad.rhai).
Scripts also have the hand-sculpting tools (tubes, carving, smoothing, breaks,
and debris); [`tests/fixtures/examples/hollow_log.rhai`](tests/fixtures/examples/hollow_log.rhai) uses all of
them, and [`tests/fixtures/examples/fallen_tree.rhai`](tests/fixtures/examples/fallen_tree.rhai) shapes a
fallen tree with `loft`, `deform`, and `brush`. The API is in
[docs/scripting.md](docs/scripting.md).

## Godot and Blender

`froxel bridge` serves a `.vox` on `127.0.0.1`. A Godot node or the Blender
sidebar connects with the printed session file, shows a slider for each script
parameter, and imports the model as glTF, bones and clips included. Moving a
slider reruns the script. **Bake** writes an ordinary scene or Blender object
that no longer needs Froxel, and headless Godot can bake a list of variants in
one go. `--bridge PORT` serves the open editor instead, so edits in the window
show up in the next import.

```sh
froxel bridge --input tests/fixtures/examples/lily_pad.vox      # four sliders: radius, notch, direction, seed
froxel --bridge 29771 tests/fixtures/examples/lily_pad.vox
```

<p align="center">
<img src="docs/images/godot-bridge.jpg" width="49%" alt="The lily pad's script sliders in the Godot inspector">
<img src="docs/images/blender-bridge.jpg" width="49%" alt="The lily pad's script sliders in the Blender sidebar">
</p>

The Godot plugin is [`godot/addons/froxel_bridge`](godot/addons/froxel_bridge) and
the Blender add-on is [`blender/froxel_bridge`](blender/froxel_bridge). Both are
in every release since 0.2.0 as `froxel-<version>-godot-addon.zip` and
`froxel-<version>-blender-addon.zip`; the Blender one is an extension for
Blender 4.2+. Tested with Godot 4.5 and Blender 5.2. Listings on the Godot
Asset Library and extensions.blender.org are being submitted
([docs/registries.md](docs/registries.md)).
Setup, the variant baker, and the protocol are in [docs/bridges.md](docs/bridges.md).

## Command line

`froxel run <tool>` runs any MCP tool on a `.vox` with no window. `--input`
opens a file, `--object` makes an object active, `--out` saves the
document, and the tool's own arguments are flags (`--min-feature 2` is
`minFeature: 2`; `a,b,c` is a list, `true` and `false` are booleans, `{...}`
is JSON), a JSON object (`--json`), or a JSON file (`--args`, whose paths
are relative to it). A tool that writes a file takes it as `--path`. The
reply prints as JSON. `froxel run --list` names the tools and
`froxel run <tool> --help` lists a tool's arguments, from the same schemas
as MCP `tools/list`.

`froxel run render` path-traces a `.vox` file to a PNG. A given seed always
writes the same image, on the CPU (the default) and with `--gpu true` (the
wgpu tracer), and every frame of a sequence keeps that noise unless
`--animatedSeed true`.

```sh
froxel run render --input examples/frog.vox --path frog.png \
  --width 1440 --height 810 --samples 256 --denoise true --gpu true \
  --yaw -62 --pitch 16 --distance 0.72
```

![The frog, path-traced in Froxel](docs/images/hero.jpg)

That command made this picture. `froxel run render --help` lists every
option: camera, depth of field, sky, sun, glass mode, and the albedo and
normal passes (`--albedo-path`, `--normal-path`). The turntable above is 48
such renders, one every 7.5° of `--yaw`.

![Lily pad, lotus bank, reeds and a letter, rendered with froxel run render](docs/images/gallery.jpg)

`froxel run preview` draws the same `.vox` as the edit viewport lights it,
rasterised on the CPU in a fraction of a second, fitted to the model (or
`--object`) with a margin. [docs/preview.md](docs/preview.md) has the
options; MCP `preview` is the same image. `--preset game` is the gameplay
camera (orthographic, yaw −135, pitch 32; `--presets` redefines it for a
project). Its reply counts the triangles the preview draws and the ones
`export_mesh` writes with the `--export` options given.

```sh
froxel run preview --input model.vox --path preview.png --yaw -35 --pitch 30 --width 1600 --height 800
```

`froxel run compare_silhouette` scores the model's silhouette against a
concept view: IoU, the share of the concept missing, and the share of the
model in excess, with an overlay of the concept's outline and both in
colour. `froxel run carve_from_views` fills the visual hull of a turnaround
sheet's front, side, and top views, `froxel run project_paint` recolours
the surface one view sees from a single image (a shell's plates from the
top), `froxel run fit_to_views` refines a blockout so its orthographic
views match the sheet's, with colours from its palette slots, and
`froxel run optimize_to_views` iterates a small creature (20 to 60 cells)
until its views match its pixel-art views, shape and colours together;
built with `--features clip-metal`, its `semantic` option adds a CLIP
patch-similarity term on Apple Metal (weights downloaded separately; see
[docs/mcp.md](docs/mcp.md#optimizing-to-pixel-art-views)). See
[docs/mcp.md](docs/mcp.md#silhouettes).

```sh
froxel run compare_silhouette --input log.vox --concept log-sheet.png --crop 40,60,520,300 \
  --view front --orthographic true --path log-vs-front.png
froxel run fit_to_views --input blockout.vox --args fit.json --out fitted.vox
```

`froxel run export_mesh` writes the glTF with the `export_mesh` options:
`--merge`, `--vertex-colors`, `--color-atlas`, `--export-hidden`,
`--split-objects`, and `--ao-strength` with `--ao-radius` and `--ao-target
vertex|texture|both` for baked ambient occlusion in `COLOR_0` or the colour
atlas. `--bake` with `--color-atlas` paints ray-traced occlusion and a sun
with shadows into the atlas, for a game to draw unshaded;
`froxel run preview --glb model.glb` looks at the written file.
`froxel run bake_scene --scene scene.json --path level.glb` bakes a
placement of many `.vox` files together, each shaded by its neighbours and
by ground, into one mesh with one atlas
(`tests/fixtures/examples/stacked_blocks_scene.json`).

```sh
froxel run export_mesh --input ruins.vox --path ruins.glb --merge true --ao-strength 0.8 --ao-radius 3
froxel run export_mesh --input ruins.vox --path lit.glb --color-atlas true --bake '{"preset": "old_pond", "distance": 12}'
```

`froxel run import_mesh --path tree.glb --voxel-size 0.08 --out tree.vox`
voxelizes a mesh with the `import_mesh` options and prints the report:
cells, slots, and bounds.

`froxel run export_variants --input wall.vox --variants sets.json --dir variants/`
bakes a scripted document once per parameter set in `sets.json` (a list of
`{"name": "low", "params": {"height": 12}}`) and writes `low.vox`,
`low.glb`, and a `variants.json` manifest of each set's parameters,
markers, and bounds; it takes the `export_mesh` options and `--vox false`.
Exporting again into the same folder updates the manifest by variant name,
so a subset can be redone without dropping the others; `--replace true`
writes it fresh. The Export panel's **Export variants…** does the same.

`froxel voxrt --input model.vox` loads a file, saves it, loads the save, and
checks that nothing changed: objects, palette, materials, scene graph, bones,
scripts, and motion. `--dump` prints the chunk tree instead.

## Build from source

You need [Rust](https://rustup.rs). On Linux, the editor loads Wayland or X11 and
Vulkan at run time, so the build needs no `-dev` packages.

```sh
git clone https://github.com/theromis/Froxel
cd Froxel
cargo run --release -- examples/frog.vox
```

The binary is `target/release/froxel`. File, Edit and View share the workspace
bar on desktop platforms. On macOS the system menu handles hiding, showing
and quitting Froxel. Set `FROXEL_NO_NATIVE_MENU` to skip that menu.

`--denoise` runs [Open Image Denoise](https://www.openimagedenoise.org), the
neural denoiser of Blender Cycles, when its library is found at run time; the
macOS app, the Windows x64 and arm64 zips, and the Linux x86_64 and aarch64
tarballs ship it (the Android and iOS apps leave it out to stay small). A
build from source fetches it with `python3 tools/fetch_oidn.py target/release` (the official release for this platform,
checked by SHA-256); on Linux aarch64 and Windows arm64, which OIDN releases
no binaries for, `python3 tools/build_oidn.py oidn-build` builds it from
source first and `python3 tools/fetch_oidn.py target/release --package
oidn-build` installs it. Without it,
Froxel uses its built-in edge-aware filter; `--denoiser filter` picks that
filter on purpose, and the reply's `denoiser` says which one ran.

`--features clip-metal` (or `clip` on the CPU) adds the CLIP semantic term of
`optimize_to_views` through [candle](https://github.com/huggingface/candle). It
reads OpenAI's CLIP ViT-B/32 weights (MIT licence, about 605 MB), which are
not bundled: download `model.safetensors` of `openai/clip-vit-base-patch32` to
`~/Library/Application Support/Froxel/models/clip-vit-base-patch32.safetensors`
(or point `FROXEL_CLIP_MODEL` at it). The default build has no CLIP.

The phone builds need the [Android NDK](https://developer.android.com/ndk) and
[cargo-apk](https://github.com/parasyte/cargo-apk), or Xcode on macOS:

```sh
cargo apk build --lib --features android-lib --release   # target/release/apk/froxel.apk
packaging/android/bundle.sh                               # Play bundle, froxel.aab (needs a JDK)
packaging/ios/bundle.sh                                   # simulator Froxel.app
```

Tests:

```sh
cargo test --bin froxel
```

What changed in each version is in [CHANGELOG.md](CHANGELOG.md). Releases are built
by a GitHub workflow. See [docs/releasing.md](docs/releasing.md).

## Thanks

Inspired by [MacVoxel](https://tangled.org/pa.ulst.ar/MacVoxel).

## License

MIT. See [LICENSE](LICENSE).
