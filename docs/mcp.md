# Froxel MCP

`froxel` speaks the [Model Context Protocol](https://modelcontextprotocol.io)
on stdin/stdout. It is the editor in this repository.

| Server | Binary | Window | What an agent can do |
|---|---|---|---|
| Froxel | `froxel` | optional | Edit voxels, export glTF, and path-trace a PNG with `render`. Screenshot, inspect, and click the live window when connected. |

## Editor

`froxel mcp` is the Rust editor. Build it from the repository root:

```sh
cargo build
```

The binary is `target/debug/froxel` (or the path Cargo prints). Logs and
usage go to stderr. Stdout carries only protocol messages.

### Headless

```sh
froxel mcp
```

The session lives in this process. It starts empty: one object, the default
palette, no file path. No window opens. `screenshot`, `ui_inspect`, and `ui_click` fail and say how to connect.
`froxel mcp --help`
prints usage and exits. Any other argument is an error, so a client that meant
to reach the window does not silently edit a private document.

```json
{
  "mcpServers": {
    "froxel": {
      "command": "/absolute/path/froxel",
      "args": ["mcp"]
    }
  }
}
```

Registering the server does not install the agent skill
(`skills/froxel/SKILL.md`). For Claude Code, the repository is also a plugin
marketplace whose `froxel` plugin brings both, the server (`froxel mcp`, with
`froxel` on `PATH`) and the skill:

```sh
claude plugin marketplace add theromis/Froxel
claude plugin install froxel@froxel
```

Its tools are then `mcp__plugin_froxel_froxel__<tool>`. Without the plugin,
copy the `skills/froxel` folder into `~/.claude/skills/` (the README has a
one-line download).

### Docker

The `Dockerfile` at the repository root runs the headless server from a
release build, checked against `SHA256SUMS.txt`, on x86_64 or ARM64 Linux.
`FROXEL_VERSION` picks the release.

```sh
docker build -t froxel-mcp .
docker run -i --rm froxel-mcp
```

Files the server opens or writes are inside the container; mount a folder
with `-v` to reach them.

Each published release (not a pre-release) is also built as
`ghcr.io/theromis/froxel-mcp:<version>` for amd64 and arm64 by
`.github/workflows/mcp-registry.yml`, which then publishes `server.json` to
the official MCP Registry as `io.github.theromis/froxel`, so registry clients
start it as

```sh
docker run -i --rm ghcr.io/theromis/froxel-mcp:<version>
```

The image carries the label `io.modelcontextprotocol.server.name` the
registry checks. Glama builds the same `Dockerfile` (`glama.json` names the
maintainer). Listings and what is still to be done by hand are in
[registries.md](registries.md).

### Connected to the window

Start the editor with a control port. It listens on `127.0.0.1` only.

```sh
froxel --control 7979
froxel --control 7979 path/to/model.vox
```

`FROXEL_CONTROL_PORT` is the port when `--control` is omitted. A port on the
command line wins. A file that cannot be opened is printed on stderr and the
editor exits with status 1. `froxel --version` prints the version.

```sh
froxel mcp --connect 127.0.0.1:7979
```

`--connect` takes `HOST:PORT`, or a bare `PORT` for `127.0.0.1:PORT`. Without it, or with an unknown argument, the
process exits instead of falling back to a headless session. If nothing is
listening, startup fails. The host must be a loopback address, since the
token goes to whatever answers. On connecting, the server asks the window's
version and warns on stderr when it differs from its own, as the tools may
then differ.

`--launch` opens this same binary with `--control PORT` when the port is
closed, then waits up to 20 seconds. If the editor is already listening, it
connects and does not open a second window.

```json
{
  "mcpServers": {
    "froxel": {
      "command": "/absolute/path/froxel",
      "args": ["mcp", "--connect", "127.0.0.1:7979", "--launch"]
    }
  }
}
```

The editor writes an unguessable token to an owner-only file,
`froxel-control-<port>.token`, under `$XDG_RUNTIME_DIR` or `~/.cache`. The
MCP bridge reads that file itself. A request without the token is refused.
The path is printed on stderr when the port opens; the token is not.

Edits from a connected client appear in the open window. The headless session
and the window are different documents.

### Mac App Store build

The Mac App Store Froxel runs in the App Sandbox; the dmg, Homebrew, and every
other build do not. Its binary is `/Applications/Froxel.app/Contents/MacOS/froxel`,
and `froxel mcp` works as above with that path as the `command`, on its own
document. It cannot open a port, so `--control`, `--connect`, and `--launch`
(and the bridge) fail with a hint; use the dmg or Homebrew Froxel to drive the
window. Its `HOME` and `TMPDIR` are the app's container
(`~/Library/Containers/com.lonje.froxel/Data`).

Tools that take a path reach only:

- the container, and
- the folders granted with **File > Grant Folder Access…** in the window, and
  the files opened or saved through the window's panels (Open Recent keeps
  those across launches).

Grants are security-scoped bookmarks in the container's
`Library/Application Support/Froxel/bookmarks.json`; every `froxel` process of
the app, headless or not, starts using them when it starts, so a `reload`
picks up a folder granted since. Grant the project folder once and relative
paths from the client's working directory work too. Any other path fails with
"Operation not permitted" and a note naming the menu item. When the server runs
sandboxed, its `initialize` instructions end with the container and the
granted folders.

### Protocol

Newline-delimited JSON-RPC 2.0: one message per line, 16 MiB limit,
`initialize` first, `ping` before that, tool failures as `isError: true`.
A `tools/call` that names no listed tool, or whose `params` or `arguments`
are not objects, is a JSON-RPC error `-32602` instead.
The default revision is `2025-06-18`.
`2026-07-28`, `2025-03-26`, and `2024-11-05` are accepted and echoed back.
The server declares `capabilities.tools.listChanged: true` and sends
`notifications/tools/list_changed` after a reload.

The `initialize` instructions are short (under 2400 characters, so a client
that cuts long instructions, for example at 4096 characters, gets them whole,
the sandbox note included): the active object and `space`, `batch`, `preview`
for every check, and where the rest lives. The rest is
[agent-guide.md](agent-guide.md), which tool for which job, served as the
resource `froxel://guide`; [hand-sculpting.md](hand-sculpting.md) is
`froxel://hand-sculpting`. `resources/list` names both and `resources/read`
returns either as Markdown; an unknown uri is error `-32602`.

### Any tool from the command line

`froxel run <tool>` runs one tool on a `.vox` with no server or window:

```sh
froxel run fill_box --x0 0 --y0 0 --z0 0 --x1 7 --y1 7 --z1 7 --palette 5 --out box.vox
froxel run fill_ellipsoid --input box.vox --min 1,1,1 --max 6,6,6 --palette 2 --out box.vox
froxel run smooth --input box.vox --json '{"x0": 0, "y0": 0, "z0": 0, "x1": 7, "y1": 7, "z1": 7}' --out box.vox
froxel run --list
froxel run deform --help
```

`--input` opens a file (without it the document starts empty), `--object`
makes an object active by index or name, and `--out` saves the result. The
reply prints as JSON on stdout. Arguments come from `--args` (a JSON file),
`--json` (a JSON object), and `--<argument> <value>` flags, later ones
winning: `--min-feature 2` is `minFeature: 2`, `a,b,c` is a list of
numbers, `true` and `false` are booleans, and `{...}` or `[...]` is JSON.
They are checked against the tool's schema as MCP checks them. `--list` and
`<tool> --help` come from the same schemas as `tools/list`. The window's
tools (screenshots, `ui_inspect`, `ui_click`) and `reload` are refused.

### Reloading the server

A client lists the tools once, when it starts the server, so a tool added
by a rebuild of `froxel` stays invisible to a running agent until the server
restarts, and usually only the user can restart it. `reload` restarts it
from inside:

```json
{"name": "reload", "arguments": {}}
```

1. Without `force`, nothing happens unless the binary on disk changed since
   the server started (its size or time): the reply is `reloaded: false`
   with the reason.
2. The new binary is asked `froxel mcp --reload-check`. A build without
   reload, a broken binary, or one still being written does not answer
   `froxel-mcp-resume 1`, so the call fails and this server keeps running.
3. The open document is written to a temporary `.vox` with a small state
   file (its path, the active object, each object's frame, unsaved changes,
   the protocol version, and any input already read past the request).
   Connected to an editor (`--connect`), the document stays in the window.
4. The reply goes out (`reloaded: true`), then the server re-executes the
   binary in place (`exec`): the same process and PID, the same stdin and
   stdout, so the client's connection is not broken.
5. The new server reopens the document, answers as an initialized server,
   and sends `notifications/tools/list_changed`; a request sent right after
   `reload` is answered by the new server.

Kept: every object's cells in its own local frame, the palette, materials,
bones, clips, markers, scripts, the file path, the active object, and the
unsaved state. Not kept: undo history and a preview pose.

`froxel mcp --watch` does the same by itself before the first request after
the binary changes: start the server with it in the client's configuration
(`"args": ["mcp", "--watch"]`) and a `cargo build` is all a new tool needs.

What the client must do: honour `listChanged`, that is, ask `tools/list`
again when `notifications/tools/list_changed` arrives, and keep the same
stdio pipes (it does nothing else). A client that ignores the notification
keeps working with its old list: the reloaded server still runs the old
tools, but the new ones appear only after the client reconnects to the
server (in Claude Code, `/mcp` and reconnect), which is still no restart by
hand. Reload needs Unix (`exec`); on Windows the tool says to restart.
`python3 tests/mcp_reload.py` (after `cargo build`) checks a reload by the
tool, by `--watch`, and the refusal of a broken binary.

### Coordinates

Edits from the voxel tools apply to the **active object**, in that object's
**local** cells. `x` and `y` are horizontal, `z` is up. Add the object's
world `position` (the same three integers as `translation`) to a local cell
to get its world cell. `add_object` and `set_object` take that world
position; moving an object moves its voxels in the world and leaves the local
cells where they are. `position` is the world cell of local `(0, 0, 0)`, in a
new document and in a file just opened. MagicaVoxel stores `nTRN` `_t` at
the model centre, `SIZE / 2` with integer division. A rotation `_r`, and a
parent group's translation, turn that centre. Loading subtracts the rotated
centre offset so the SIZE corner stays local `(0, 0, 0)`. Saving adds the
offset back, so MagicaVoxel still opens the parts in place. Bone pivots are
fractional world coordinates: a joint may sit on a corner, a cell centre, or
anywhere between cells. Palette
index `0` is empty and erases a cell. Indices `1..255` are colors. A cell
must lie in `[-1024, 1024)`.

A box is inclusive. Every tool that takes one (`fill_box`, `fill_ellipsoid`,
`fill_rounded_box`, `generate`, `get_voxels`, `carve`, `smooth`,
`recolor`, `deform`, `blend_shapes`, the stone and wood tools,
`set_marker` `box`, and the rest that list `x0`..`z1` below) takes it in
either of two forms with the same meaning: the corners `x0`, `y0`, `z0`,
`x1`, `y1`, `z1`, or the lists `min: [x, y, z]` and `max: [x, y, z]`.
`planks`' rectangle is `x0`, `y0`, `x1`, `y1` or `min: [x, y]` and
`max: [x, y]`. Give one form: both are taken only when they agree, and
`min` without `max`, part of the corners, or a tool that needs a box with
neither is refused. A `batch` item, the control port, `froxel run`, and a
Rhai options map take both forms alike (one shared parser,
`src/ops/bounds.rs`).

```json
{"min": [0, 0, 0], "max": [9, 5, 4], "palette": 2}
```

`space: "world"` gives a tool world cells instead. The handler subtracts the
active object's position (for `split_object`, the source's) before the tool
runs, and the reply's `x`, `y`, `z`, `cells`, `bounds`, and `origin` come
back in world cells, with `space` and `position` stated. So the same box
lands on the same place whichever part it is sent to, and stays right after
a save and reopen has moved the objects. `get_voxel`, `set_voxel`,
`set_voxels`, `get_voxels`, `fill_box`, `fill_ellipsoid`,
`fill_rounded_box`, `fill_tube`, `generate`, `fill_polygon`, `carve`, `smooth`, `loft`, `blend_shapes`, `brush`,
`carve_from_views`, `project_paint`, `paint_from_views`, `decal`, `radial_relief`, and `split_object` take it;
it moves corners `x0`..`z1`, cells `x`, `y`, `z`, `points`, `cells`,
`origin`, `boxes`, `exclude`, a decal's `point` and `ray` origin,
`radial_relief`'s `center` (across its axis) and `from` and `to` (along it),
`blend_shapes`' shapes' `center`, `from`, `to`, and `points`,
`fill_polygon`'s `points` (on its plane's axes) and `from` and `to` (along
the third), and a `mirror`'s `at`. `space: "local"` is the default. Other tools refuse
`world`. In a `batch` each item takes its own `space`.

`mirror` paints or edits both sides of a plane in one call. `set_voxels`,
`fill_box`, `fill_ellipsoid`, `fill_rounded_box`, `fill_tube`, `generate`, `fill_polygon`, `blend_shapes` (any `mode`
but `intersect`), `recolor`, `surface_stroke`, `project_paint`, and `decal`
take it:
`true` (across x), an axis `"x"`, `"y"`, or `"z"`, or `{"axis": "x", "at":
16}`. `at` is the plane's coordinate in local cells (world cells with
`space` `world`), a multiple of 0.5: cell `c` spans `c..c+1`, so `at` 16
swaps cells 15 and 16 and `at` 16.5 keeps cell 16 on itself. Without `at`
the plane is the middle of the object's bounds along the axis. The tool
runs once on the object and once on the object reflected across the plane,
whose writes are reflected back: the far side's own surface is painted (a
head one cell fuller on the right still gets its stripe on its own skin),
and a picture comes out mirrored, a left eye for a right one. A cell both
sides write keeps the first side's slot. The reply adds `mirrored`, the
cells only the far side wrote. One undo step covers both.

```json
{"points": [[1, 8, 12], [3, 1, 13]], "palette": 3, "width": 1.5, "only": [2], "mirror": true}
```

```json
{"x0": 12, "y0": -6, "z0": 4, "x1": 15, "y1": -3, "z1": 6, "palette": 7, "mode": "paint", "space": "world"}
``` A write that would make the active object longer
than 256 on any axis is refused and changes nothing.

Every tool that writes a file (`save_file`, `render`, `model_view`,
`preview`, `compare_silhouette`, `export_mesh`, `export_models`,
`export_variants`, `bake_scene`, and the screenshots) creates the missing folders of its
path before writing, so a save into a fresh folder does not fail.

`save_file` writes every non-empty object, and every object with a modifier
stack even when its result is empty: that object is an empty model in its
box, so its stack and source reopen with it (no voxel is added). A save
that could not keep a stack stops with an error and leaves the old file.
A new object is a normal model:
its own `SIZE`/`XYZI`, an `nTRN`/`nSHP` pair under the scene group, `_name`
on the transform, and the model centre in that transform, so MagicaVoxel
opens the parts in place. The reply is `path`, `voxels` (solid cells in the
whole file, not only the active object), and `objects` (models written).
An object with no voxels is omitted. A file that
had a scene graph is written back with that graph: groups, layers, hidden
objects, and animation frames after the first stay. Frame 0 takes the edited
translation, rotation, name, and `_hidden`. Each model is at most 256 cells
on an axis. A rotation read from the file is baked into the cells for editing
and written back as `_r`. Resizing that object keeps the rotation. A new
document, or a file with no scene graph, is saved as one group of objects.
`open_file` loads every object. `nTRN` translation and rotation are applied,
and `_hidden` on a node or an ancestor hides that object in the mesh and the
tracer. A file with no scene graph still loads its first model.

### Tools

| Tool | Required arguments | What it does |
|---|---|---|
| `new_document` | — | Empty document, default palette, cleared path and undo stack |
| `open_file` | `path` | Open a `.vox`, replacing the session. The reply is short: `path`, `objectCount`, `voxels`, `bounds`, `activeObject`, `canUndo`, `canRedo`, `bones` (a count), `paletteSlots` (used slots), `motionSlots`, the first 20 `objectNames`, `moreObjects`, and `warnings` (what the file left out, such as an `MVRG`, `MVAN`, `MVSC`, or `MVMK` chunk from a newer Froxel, which is skipped so the voxels still open and is dropped by a save), plus `sceneShift` and `sceneShiftNote` when world positions differ from the file's (see Saved scene coordinates). `detail` `full` replies with the `inspect_document` result instead (optional `fullPalette`) |
| `save_file` | — | Write every non-empty object, and every object with a modifier stack (an empty result too). `path` overwrites the open file when omitted; its folder is created. Replies with `voxels` and `objects` |
| `inspect_document` | — | Path, counts, world bounds, objects (name, world position, and any `skin` with its `bricks`), the used palette slots, and the slots with motion. `fullPalette` lists all 256 slots |
| `get_voxel` | `x`, `y`, `z` | Palette index of one **local** cell of the active object. `0` is empty |
| `batch` | `operations` | Apply a list of editing tools in order as one undo step. Stops at the first error, names the item, and leaves the document as it was. Replies with `items`, `changed`, `voxels`, and each item's result in short form. Tools that write files are refused. See [Batch](#batch) |
| `set_voxel` | `x`, `y`, `z`, `palette` | Write one **local** cell. One undo step |
| `set_voxels` | `cells` | Write up to 200000 **local** cells as one undo step |
| `fill_box` | `x0`, `y0`, `z0`, `x1`, `y1`, `z1`, `palette` | Fill an inclusive box of **local** cells, at most 2000000, one undo step |
| `fill_ellipsoid` | `x0`, `y0`, `z0`, `x1`, `y1`, `z1`, `palette` | Fill the ellipsoid inscribed in that box. The box volume is checked first, even when the solid is smaller. One undo step |
| `fill_rounded_box` | `x0`, `y0`, `z0`, `x1`, `y1`, `z1`, `palette`, `radius` | Same box, with an edge bevel of `radius` voxels. `radius` 0 is the full box. The radius is clamped to half the shortest side |
| `fill_tube` | `points`, `palette` or `palettes` | Fill a tube through 2..=1024 **local** points, each with its own radius. Optional `radius`, `curve` (`polyline`, `smooth`), `caps` (`round`, `flat`), `aspect`, `roll`, `profile` (`round`, `blade`), `pattern` (`rings`, `stripes`, `random`), `period`, `sectors`, `seed`, `mode`. At most 2000000 cells, one undo step |
| `generate` | `x0`, `y0`, `z0`, `x1`, `y1`, `z1`, `kind` | Fill the editor's Generator shape fitted to the box: `ellipsoid`, `rounded_box`, `cylinder`, `cone`, `pyramid`, `wedge`, `prism`, `torus`, `perlin`, `tree`, `helix`, or `conifer`, with that kind's options (below). Optional `palette` (default 1), `mode`, `axis`, `apex`, and `wall` and `open` to hollow a closed kind into a shell. At most 2000000 cells, one undo step |
| `fill_polygon` | `points`, `from`, `to` | Fill a closed 2D outline of 3..=1024 `[u, v]` points in `plane` (`xy`, `xz` (the default), or `yz`), extruded along the remaining axis from depth `from` to `to`: a gable roof, a sail, a windmill blade, a ramp. Optional `palette` (default 1; `0` erases), `mode`, `mirror`, `space`. At most 2000000 cells, one undo step. See [Outlines](#outlines) |
| `sweep` | `points`, `profile` or `width` and `height`, `palette` or `palettes` | Fill a 2D cross-section along 2..=1024 **local** points, kept perpendicular to the path, for curved walls, banks, and ledges. Each point may carry `twist` and `scale`. Optional `radius`, `curve` (`polyline`, `smooth`), `pattern` (`bands`, `rings`, `random`), `period`, `seed`, `mode`. `palette` `0` erases the solid cells it covers instead, for a slanted cut along a closed or curved outline (`mode` `empty` is refused with it). Replies with `cells` and `length`, and `removed` when erasing. At most 2000000 cells, one undo step |
| `trim_outline` | `outline` | Remove every solid cell outside a surface: a closed plan outline of `[x, y]` points moved inward by `inset`, one number or `[z, inset]` pairs per height. Optional `curve` (`polyline`, `smooth`), a box `x0`..`z1`, `only`, `skin` (a slot), `thickness`. Replies with `removed`, `painted`, `added`, and a `warning` when nothing was outside. One undo step |
| `blend_shapes` | `shapes` | Fill simple shapes blended as signed distance fields with a smooth minimum, so they flow into each other like clay: statues, creatures, topiary, roots. Each shape is `{shape: sphere | ellipsoid | box | capsule | torus, ...}` with `op` (`union`, `subtract`, `intersect`), `k`, `palette`, and `rotate`. Optional `k` (fillet in cells, default 3), `palette`, `grow`, `colors` (`nearest`, `last`), `seam`, `seed`, box `x0`..`z1`, `mode` (`replace`, `empty`, `paint`, `intersect`), `mirror`, `space`. Replies with `cells`, `changed`, `shapes`, `evaluated`, `bounds`. One undo step. See [Blended shapes](#blended-shapes) |
| `loft` | `points`, `palette` or `palettes` | Fill a solid along 2..=1024 **local** points whose cross-section changes per point: an ellipse (`rx`, `ry`) turned by `roll`, cut flat by `flatTop`, with outline `noise` and `frequency`. Optional `radius` and the section fields as defaults, `curve` (`polyline`, `smooth`), `caps` (`flat`, `round`), `pattern` (`rings`, `stripes`, `random`), `period`, `sectors`, `seed`, `mode`. `palette` `0` erases the solid cells it covers instead, for a slanted cut along a closed or curved outline (`mode` `empty` is refused with it). Replies with `cells` and `length`, and `removed` when erasing. At most 2000000 cells, one undo step |
| `deform` | `op` | `bend`, `taper`, or `twist` the active object (or the cells of a box `x0`..`z1`) along `axis`, `displace` its surface with 3D noise, or `scale` a part about a `point` with a smooth falloff. Optional `axis`, `origin`, `length`, `center`, `angle`, `direction`, `start`, `end`, `amplitude`, `scale`, `octaves`, `seed`, `bias`, `point`, `factor`, `radius`, `falloff`, `minFeature`. Slots are kept. Replies with `cells`, `result`, `added`, `removed`, and `thin` with `minFeature`. One undo step |
| `brush` | `op`, `points` | Sculpt brush dabs along **local** points: `inflate`, `deflate` (`dig`), `smooth`, `flatten`, or `grab` (`drag`). Optional `radius`, `strength`, `falloff` (`smooth`, `linear`, `constant`), `only`, `palette`, `vector` (grab), `spacing`. Replies with `dabs`, `added`, `removed`. One undo step |
| `carve_from_views` | `views` | Fill the visual hull of 2 to 6 orthographic views (front, side, top) of a concept's turnaround sheet into the active object: each view's silhouette is extruded along its depth axis and the cells every view covers are kept. A view's `depth` (or the top-level `depthPath`), a grey depth map with white near, carves away the cells in front of its surface, so a round head is round; one view with depth is enough. See [Depth maps](#depth-maps). A view is a PNG `path` with `crop`, `background` (`auto`, `alpha`, or a key colour with `tolerance`), and `cellsPerPixel` or `size`, or `rows` with a `legend`. Optional `path`, `background`, `tolerance`, `alphaThreshold` (for every view without its own), `depthPath`, `depthTolerance`, `size`, `origin`, `cellsPerPixel`, `palette` or `slots`, `coverage`, `shell`, `smooth`, `mode`, `downscale` (pixelate the views at `size` first, see [Pixel art for small creatures](#pixel-art-for-small-creatures)). Replies with `cells`, `bounds`, `size`, and each view's `grid`, `covered`, and `depth` (its calibration and the cells it carved). At most 4000000 cells in the box, one undo step. See [Silhouettes](#silhouettes) |
| `orient_to_views` | `views` or `path` | Turn the active object to the axis-aligned turn (of 24, or 4 with `turns` `upright`), plus fine steps (`yawStep`, `yawRange`, `fineAxes`), whose silhouettes best match a views sheet by IoU, and scale it (`size`, `height`, or `scale`). Views as `fit_to_views` takes them, with `weight`, or only the sheet's `path` (its `measure_sheet` layout). Optional `resolution`, `apply` (false only reports). Replies with `before` and `after` (`score`, per-view `iou`), `rotation` (`euler`, `axes`, `yaw`, `fine`, `matrix`), `candidates`, `margin`, `scale`, `cells`, `bounds`. One undo step. See [Turning a mesh to the views](#turning-a-mesh-to-the-views) |
| `import_mesh` | `path` | Voxelize a `.glb`, `.gltf`, or `.obj` (with its `.mtl` and textures) into the active object, or a new one with `newObject` (and `name`). Optional `size`, `scale`, or `voxelSize`; `upAxis`, `rotation`, `position`, `anchor` (`min`, `center`, `bottom`), `fill` (`solid`, `parity`, `shell`), `colors` (`auto`, `vertex`), `palette` or `slots`, `maxNewSlots`, `tolerance`, `mode`, `clean` (reduce and despeckle the colours first, see [Cleaning up colours](#cleaning-up-colours)), `coverage` with `keepThin` (keep cells by their solid share, thin parts one cell thick), `minFeature`, `orient` (`"upright"` stands a tilted mesh level from its shape, or (turn the mesh to a views sheet first, see [Turning a mesh to the views](#turning-a-mesh-to-the-views)). Replies with `cells`, `shell`, `interior`, `openEdges`, `written`, `changed`, `slots`, `newSlots`, `bounds`, `scale`, `triangles`, `primitives`, `textures`, `warnings`, `coverage`, `thin`. At most 256 cells per axis and 2000000 cells, one undo step |
| `check_model` | | What is wrong with the model, as the Model check section finds it: empty and hidden objects, disconnected parts, enclosed pockets and sealed hollows, and with `symmetry` (`X`, `Y`, `Z`) voxels with no mirror. Optional `object`. Changes nothing. Replies with `count`, `contact`, and `findings` (`object`, `name`, `kind`, `text`, `repairs`, and per kind `parts`, `details`, `strayVoxels`, `pockets`, `pocketCells`, `hollow`, `hollowCells`, `axis`, `unmatched`, `recolored`, or `error`). See [Checking and repairing a model](#checking-and-repairing-a-model) |
| `list_library` | | The Model Library's bundled models (optional `name`: that one alone): `count` and `models` (`name`, `category`, `tags`, `parametric`, and for a parametric model `params`: `name`, `kind`, `value` (the default), `min`, `max`). See [Building a scene from the library](#building-a-scene-from-the-library) |
| `insert_library` | `name` | Insert a library model as new static objects, its palette remapped so the scene's colours stay. `params` (by name) builds a parametric model first; `at` (`[x, y, z]`) puts the bottom centre of its box on that cell. `dryRun` (default false) only reports where it would land. Replies with `model`, `objects` (`index`, `name`, `voxels`, `min`, `max`, `size`), `sceneVoxels`. One undo step |
| `repair_model` | | One `check_model` repair of `object` (default the active one): `remove_stray`, `keep_largest`, or `fill_pockets`; `dryRun` (default false) only reports it. Replies with `object`, `name`, `repair`, `finding`, `removed`, `filled`, `text`, `applied`, `voxels`. One undo step |
| `components` | | The connected parts of the active object, for a generated mesh that came with extras. `op` `list` (default), `keep_largest` (`keep`, default 1), `remove_small` (`minCells`), or `delete`, `move` (`offset`), `split` (`name` or `into`, `copy`, `makeActive`, `index`) of the part holding `seed`; with `anchor`, that part is first cut at its thinnest neck from the anchor's. Optional `connectivity` (6, 18, 26, the default), `reach` (default 8), `radius`. Replies with `count`, `largest`, `components`, `selected`, `seed`, `anchor`, `cut`, `changed`, `voxels`. One undo step. See [Cleaning up a generated mesh](#cleaning-up-a-generated-mesh) |
| `deterrace` | | Remove the one-cell contour terraces of a voxelized smooth mesh: `mode` `blocks` (default) re-quantizes the active object into cubes of `size` cells (2..=4, default 2) on a grid through `origin`, solid where at least `fill` (default 0.5) of a cube is, within `tolerance` cells of the surface (default `size`); `stagger` moves the edges of one-cell steps on the top surface in teeth `run` cells long (default 2), `jitter` (default 0.3) of them left in place, by `seed`. Optional box `x0`..`z1`. Replies with `added`, `removed`, `steps` and `longestRun` before and after, `kept`, `changed`, `voxels`. One undo step. See [Terraces](#terraces) |
| `reduce_palette` | | Clean up the colours of a voxelized mesh on the active object: `colors` clusters them into N (median cut and k-means in Oklab over the surface) with an accent guard (`accents`, `minShare`, `contrast`, `maxAccents`) that keeps eyes and mouths, or `palette` snaps them to slots or `#rrggbb` colours; `despeckle` passes of a surface majority filter (`minSame`, default 2) then recolour lone specks. `protect` slots stay. Optional box `x0`..`z1`. Replies with `slots` (before, after), `clusters`, `accents`, `despeckled`, `recolored`, `newSlots`, `changed`, `voxels`. One undo step. See [Cleaning up colours](#cleaning-up-colours) |
| `surface_stroke` | `points`, `palette` | Paint a stroke through 2..=1024 **local** points that snaps to the active object's nearest surface cells: seams between shell plates, markings on a curved body. Optional `curve` (`polyline`, `smooth`), `width` (cells across, default 1), `depth` (cells into the solid, default 1), `reach` (default 8), `only`, `mirror`. `palette` `0` cuts a groove. Replies with `cells`, `changed`, `samples`, `missed`, `snap`, `length`, `voxels`. One undo step |
| `shell_plates` | `palettes` | Paint a turtle-shell plate pattern over the active object's dome: a central plate, `rings` of plates, an outer `band` of `bandCount` plates, and a `rim`, split by seams `seamWidth` wide in the `seam` slot or grooved `seamDepth` deep with `seam` 0. Placed by distance along the surface from the apex, on the surface cells facing up within `facing` (default 80). Optional `layout` (`rings`, `voronoi`), `central`, `band`, `bandCount`, `rim`, `center`, `depth`, `zRange`, `x0`..`z1`, `only`, `jitter`, `symmetric`, `seed`. Replies with `cells`, `changed`, `taken`, `unreached`, `plates`, `seams`, `apex`, `kinds`, `voxels`. One undo step |
| `recolor` | `from` and `to`, or `map` | Replace palette slot `from` with `to` (or every pair of `map`, `{"3": 5}` or `[[3, 5]]`) in the active object's solid cells, inside an inclusive box `x0`..`z1` or everywhere (with `mirror`, the box and its mirror). No cell is added; `to` `0` erases. Replies with `matched`, `changed`, `voxels`. One undo step |
| `carve` | `shape` | Remove the solid cells inside a `box`, `ellipsoid`, `rounded_box`, or `tube`, given as for the fill tools. To cut a polygon or rounded rectangle along a path, call `sweep` with `palette` `0`. Replies with `removed`. One undo step |
| `break_end` | `point`, `normal` | Break the active object across a plane: a jagged face, bark on its rim, sapwood inside, and tapered splinters out along the normal. Optional `depth`, `splinters` or `density`, `length`, `thickness`, `taper`, `rimBias`, `bark`, `sapwood`, `tips`, `seed`. One undo step |
| `scatter` | `x0`, `y0`, `z0`, `x1`, `y1`, `z1`, `palettes` | Drop small pieces (shard, chip, pebble, chunk) that settle on what is below into a heap. Optional `count`, `kinds`, `size`, `seed`, `floor`, `clump`, `exclude`. One undo step |
| `terrain` | — | Build ground in the active object: a heightfield of columns over the box whose floor is `origin` (default `[0, 0, 0]`) and whose columns are `size` `[x, y]` (each 1..=256, default `[64, 64]`), `kind` `hills` (default) or `island` (a noisy mound falling to the floor toward the box's edge), at most `height` (1..=128, default 16) above the floor, `feature` cells across a hill (default 24), `roughness` 0..=1 (default 0.5), from `seed` (default 1). `water` fills empty cells up to `waterLevel` (default 0); `sand` tops columns at most one cell above the water; `rock` tops and sides columns two or more above a neighbour; `soil` (default `palette`) fills under the top (`palette`, default 1), down to the floor or `depth` cells. `roads`, polylines of `[x, y]` local cells, level the ground along them, `roadWidth` wide (default 3), topped with `road` (default `palette`). Cells already in the box are cleared first. At most 2000000 cells. Replies with `ground`, `water`, `roadColumns`, `peak`, and `voxels`. See [Scenes](scenes.md). One undo step |
| `column_relief` | `x0`, `y0`, `z0`, `x1`, `y1`, `z1`, `facing`, `palette` | Break a cliff face into columns of random width that stand out of it and end at uneven heights around the crown. Optional `width`, `out`, `crown`, `top`, `lower`, `depth`, `exclude`, `seed`. Replies with `columns`, `added`, `removed`, `crown`. One undo step |
| `joints` | `x0`, `y0`, `z0`, `x1`, `y1`, `z1`, `pattern` | Cut real joint gaps into the solid cells of the box: `columns`, `courses` (running bond), or `cracks`. Optional `spacing`, `course`, `width`, `depth`, `dirt`, `only`, `exclude`, `density`, `seed`. Replies with `removed` and `dirtied`. One undo step |
| `weather` | `x0`, `y0`, `z0`, `x1`, `y1`, `z1` | Chip edges and corners, dent pits into flat faces, and add subtle colour noise on the exposed cells of the box. Optional `chip`, `chipSize`, `pits`, `pitDepth`, `broken`, `noise`, `noiseDensity`, `noiseScale`, `only`, `exclude`, `seed`. Replies with `chips`, `pits`, `removed`, `broken`, `recoloured`. One undo step |
| `bark` | `x0`, `y0`, `z0`, `x1`, `y1`, `z1`, `axis` or `points`, `palettes` | Bark on wood along the grain: long plates of varied width, offset like real bark, split by fissures cut 1 to 2 cells deep with `dirt` at their bottom, and now and then a crack across a plate; a flat plate gets them across its surface. Optional `curve`, `dirt`, `width`, `length`, `depth`, `cracks`, `only`, `exclude`, `seed`. Replies with `plates`, `removed`, `dirtied`, `painted`, `cracks`, and `warning` when a shape could not be cut. One undo step |
| `planks` | `x0`, `y0`, `x1`, `y1`, `z`, `axis`, `palettes` | A deck of separate boards over a rectangle at a height: rows of varied width, end joints staggered between neighbouring rows, gaps open down to a `dirt` cell, a tone per board, never one uniform stripe. Optional `dirt`, `dark`, `width`, `length`, `gap`, `thickness`, `ragged`, `nails`, `knots`, `only`, `exclude`, `seed`. Replies with `rows`, `boards`, `joints`, `added`, `painted`, `removed`, `dirtied`, `nails`, `knots`, `changed`, `voxels`. One undo step |
| `cavity_tint` | `x0`, `y0`, `z0`, `x1`, `y1`, `z1` | Darken exposed cells in concave spots and crevices, and with `lighten` lighten ridges, by neighbour occupancy, to the slots in `pairs` or to shades it makes in free slots. Optional `radius`, `dark`, `lighten`, `light`, `pairs`, `darken`, `brighten`, `only`, `exclude`. Replies with `darkened`, `lightened`, `shades`. One undo step with the palette |
| `radial_relief` | `kind`, `count` | Regular shallow recesses repeated evenly round an axis: `kind` `flutes` (grooves along a column, vase, urn, or barrel side, spaced along each slice's ring of surface cells and following the outer surface, round or square) or `gores` (a dome's segments dished toward their middle between proud meridian ribs, fading at the crown and over `fade` cells at the foot). Optional `axis` (`z`), `center` `[a, b]` across it, `phase` degrees, `width` (flutes; 0.6 of the pitch), `from` and `to` along the axis, box `x0`..`z1` (each corner optional), `ends` (`round`, `taper`, `square`), `fade`, `profile` (`u`, `v`, `flat`), `depth` (0.5..=4, default 1), `shade` and `light` (a slot, or `true` for a shade of each cell's own slot; `shade` defaults to `true`), `darken`, `brighten`, `ribs` (slot), `ribWidth` (gores, default 2), `ribHeight` (0..=4), `only`, `exclude`, `jitter` (default 0), `seed`, `space`. Replies with `cells`, `recesses`, `removed`, `painted`, `added`, `shades`, and a `warning` when nothing matched. One undo step with the palette. See [Radial relief](#radial-relief) |
| `foliage` | `palettes`, and `ellipsoids`, `boxes`, or `from` | A clustered broadleaf crown: separate leaf clumps packed over the volume's surface, each a flattened ragged ellipsoid shaded as one piece (sunlit top, dark underside, a darker seam where two meet), with a dark `core` inside that shows in the gaps; the wood is left alone. Optional box `x0`..`z1`, `core`, `size`, `gap`, `flatten`, `ragged`, `light`, `dark`, `sun`, `masses`, `groove`, `protect`, `exclude`, `seed`. Replies with `clumps`, `masses`, `added`, `recoloured`, `removed`, `core`. One undo step |
| `moss` | `x0`, `y0`, `z0`, `x1`, `y1`, `z1`, `palettes` | Moss caps on tops and curtains with a ragged end down the side faces below them, or with `style` `cushions` separate cushions on exposed cells with drapes from overhangs. Optional `style`, `amount`, `noise`, `faces`, `facing`, `band`, `only`, `exclude`, `layer`, `curtains`, `length`, `thickness`, `size`, `gap`, `exposure`, `drapes`, `seed`. `faces` defaults to top and side, or every face when `facing` is set; caps take undersides with `bottom`, and a `facing` that no face in `faces` points along is an error. Replies with `added`, `painted`, and `curtains`, or `cushions` and `drapes`, plus `warning` (why) when nothing grew. One undo step |
| `algae` | `x0`, `y0`, `z0`, `x1`, `y1`, `z1`, `palettes` | An algae band, dense at the bottom of `band` and thinning upward in clumps. Optional `band`, `amount`, `noise`, `faces`, `facing`, `only`, `exclude`, `layer`, `seed`. Replies with `added`, `painted`. One undo step |
| `vines` | `x0`, `y0`, `z0`, `x1`, `y1`, `z1`, `palettes` | Vine strands hanging from top edges, graded through `palettes` to the tip, with optional `blooms`. Optional `amount`, `length`, `bloomChance`, `noise`, `faces`, `facing`, `band`, `only`, `exclude`, `seed`. Replies with `added`, `strands`, `blooms`. One undo step |
| `smooth` | `x0`, `y0`, `z0`, `x1`, `y1`, `z1` | Majority filter in an inclusive box of at most 2000000 cells that keeps colours. Optional `iterations` (1..=8), `fillAt`, `removeAt`. Replies with `filled`, `removed`, `iterations`. One undo step |
| `get_voxels` | `x0`, `y0`, `z0`, `x1`, `y1`, `z1` | Non-empty **local** cells inside an inclusive box, at most 100000 |
| `set_palette` | `index` and `color` or `r`, `g`, `b`; or `entries` | Replace one slot, or many via `entries`, as one undo step. `color` is `"#rrggbb"` or `"#rrggbbaa"` (or `[r, g, b, a?]`), as the other tools take colours. `a` defaults to 255. Optional `motion` (`none`, `sway`, `bob`) and `motionAmount` (0..4; the older `motion_amount` still works), and the slot's Render material: `material` (`diffuse`, `metal`, `emissive`, `glass`), `roughness` and `metallic` (0..1), `transparency` (0..1), `ior` (1..3), `emission` (0..100), `power` (1..5). Leave the colour out to change only the motion or material |
| `set_face_uv` | none | Give every exposed face its own UV for a game shader to read: `TEXCOORD_0` x = k / `steps` for one k in 0..=`steps`, y = 1 − x, the same on all of the face's vertices. Froxel only sets the coordinate; a shader that lights a face while a running time is near its x makes the model twinkle face by face. `seed` (0..=4294967295, default 0) and `steps` (1..=1000, default 10); `off: true` turns it off. A document setting, saved in the `.vox` and one undo step. Vertex-colour exports write it (see *Face UVs* below). Replies with `changed` and `faceUv` (null when off); `inspect_document` lists it as `faceUv` |
| `set_active_object` | `index` | Edit a different object. Later voxel tools use its local cells |
| `add_object` | — | Empty object. Optional `name`, world `position` `[x, y, z]` (default `[0, 0, 0]`), `size` `[x, y, z]` (capacity hint, each axis 1..=256), `makeActive` (default true; the older `make_active` still works). Returns the index. One undo step |
| `set_object` | `index` | Optional `name`, world `position`, `hidden`. Moving changes the scene-graph translation, so voxels move in the world. One undo step |
| `remove_object` | `index` | Remove the object and its voxels. Its bone stays; the binding goes. Later indices decrease by one. Refuses the last object. One undo step |
| `mirror_object` | `index`, `axis`, `name` | Copy the object, with its strands, mirrored across `x`, `y`, or `z` through the origin. Optional world `position` and `mirrorBones` (default false). Replies with the copy's `index`, `name`, `bones`, and world `position`. One undo step |
| `clear_object` | — | Empty an object (`index`, an index or a name; default the active one) of every cell, strand, and its skin, with no box limit. Its name, position, bone, script, and markers stay. Replies with `index`, `name`, `removed`, `voxels`. One undo step; an empty object adds none |
| `add_strand` | `points` | Add a strand to an object (`object`, default the active one): a chain of cubes along a curve through 2..=256 local `points` (`[x, y, z, twist?, scale?]`, a whole number is a cell centre), each cube turned along the path. `curve` `smooth` (default) or `polyline`; `width` (to the path's left), `thickness` (up), and `step` (cube length) in cells, 0.125..=64, default 1; `palette`, or `palettes` with `pattern` `gradient` (default), `rings` (`period`), or `random` (`seed`). Stored as its definition, drawn, traced, and exported as the same turned boxes everywhere; see [Strands](#strands). Replies with `object`, `name`, `strands`, `boxes`, `strand`. One undo step |
| `edit_strand` | `index` | Change a strand: any `add_strand` field replaces it; `point` + `at` moves one point (a position alone keeps its twist and scale), `insert` + `at` adds one, `remove` deletes one, `move` `[dx, dy, dz]` shifts it whole. Replies as `add_strand`. One undo step |
| `remove_strand` | `index` or `all` | Remove one strand, or every strand of the object. Replies with `removed`. One undo step |
| `list_strands` | — | The object's strands with their definitions, `boxes`, and `length` |
| `bake_strands` | — | Write a grid copy of strands (`strands`, default all) into the object's cells: every cell whose centre is inside a box. `skin` bakes the skin's bricks too. They are removed unless `keep`. Replies with `cells`, `changed`, `baked`. One undo step |
| `set_modifiers` | `modifiers` | Give an object (`object`, default the active one) a non-destructive modifier stack, or replace its modifiers. The first call keeps the voxels as the stack's source; every call runs the enabled modifiers again from it in order, so `enabled: false` shows the source exactly and order matters. Each modifier is `{"type": "mirror", "axis": "x", "at": 0}` (the mirror image across the plane at cell edge `at`; omitted, just past the far side so the copy touches; voxels where the copy lands stay) or `{"type": "recolor", "from": 1, "to": 4}`, `{"type": "array", "count": 3, "offset": [8, 0, 0]}` (earlier copies win overlaps), `{"type": "bevel", "size": 1}` (1..=4 passes rounding outside edges off), `{"type": "noise", "amplitude": 2, "scale": 8, "seed": 0}` (the `deform` displace, two octaves), `{"type": "smooth", "iterations": 1, "fillAt": 17, "removeAt": 9}` (the `smooth` filter over the whole input), each with optional `enabled`, at most 256 modifiers, enabled or not; the numbers shown are the defaults except array's, which are required. A script's run into an object with a stack becomes its new source. Refused when the voxels were edited since the stack ran. Saved in the `.vox` (`MVMD`); other readers see the result. See [Modifiers](modifiers.md). One undo step |
| `clear_modifiers` | — | Drop an object's stack: `keep: "result"` (default) keeps the voxels, `"source"` restores the source. One undo step |
| `get_modifiers` | — | An object's stack in `set_modifiers`' shape (null without one), `voxels`, `sourceVoxels`, and `edited` (voxels changed since the stack ran) |
| `instance_object` | `positions` | Place linked instances of an object (`object`, default the active one): each `[x, y, z]` world position adds a copy that shares the object's template, named after it with a number; `makeActive` selects the last. The first call makes the object a template with a stable id. Editing the voxels of any instance changes every one in the same undo step; each keeps its own position, Object mode turn or flip, and recolor. Refused for an object with a modifier stack or no voxels. Saved in the `.vox` (`MVLK`) beside every instance's own voxels. Replies with `object`, `name`, `template` (`id`, `name`, `voxels`), `turn`, `recolor`, `instances`, and `created`. See [Scenes](scenes.md). One undo step |
| `scatter_instances` | — | Scatter linked copies of an object (`object`, default the active one) from `seed` (default 1): base points are drawn in the world box `min`..`max` (default 16 cells around the object's base in X and Y, at its base height), a point closer than `spacing` (default 0) in X and Y to a kept point or to a standing instance of the template is skipped, and each kept point gets `count` (default 10, 1..=4096) or fewer copies with its base (the middle of its footprint, at its lowest cell) on the point, turned a random multiple of 90° about Z inside `rotation` `[min, max]` degrees (default `[0, 0]`), at a whole-number scale inside `scale` `[min, max]` (1..=8, default `[1, 1]`; each template cell is shown as a block, and an edit anywhere in a block changes that template cell). `surface` (an object index or name, such as a terrain) stands the copies on that object: each base point drops to one cell above the top of its column there, the box's Z bounds are ignored, and a point over no cell is skipped; `avoidSlots` (palette indices, needs `surface`) skips points whose top cell is one of them, such as water or a road. The same seed in the same document gives the same placement. `previewOnly` replies with the placements and changes nothing; `makeActive` selects the last copy. Replies as `instance_object` (`created` with `object` and `name`, and each instance's `scale`) plus `requested`, `placed`, `seed`, and `placements` (`base`, `rotation`, `scale`). See [Scenes](scenes.md). One undo step |
| `set_instance` | `recolor` or `templateName` | A linked instance's overrides: `recolor` `[{"from": 2, "to": 7}]` shows template slot `from` as `to` in this instance only (replaces the list; `[]` clears it); `templateName` renames the shared template. One undo step |
| `make_independent` | — | Unlink an object (`object`, default the active one): it keeps the voxels it shows and stops following its template. `changed` is false for an object that was not linked. One undo step |
| `list_templates` | — | The templates in use: `id`, `name`, `voxels`, and `instances` (`object`, `name`) |
| `set_parent` | `parent` | Parent an object (`object`, default the active one) to another by index or name, or unparent it with `null`. Nothing moves; afterwards the parent's moves, turns, flips, and snaps take the child along. Refused for a cycle, the object itself, or a name two objects share. Saved in the `.vox` (`MVHR`). Replies with `object`, `name`, `parent`, `children`, and `position`. See [Scenes](scenes.md). One undo step |
| `group_objects` | — | Group `objects` (default the Object mode selection) under a new empty object at the lowest corner of their cells, named `name` (default `Group N`); it takes their common parent. Nothing moves. Replies as `set_parent`. One undo step |
| `ungroup` | — | Hand an object's (`object`, default the active one) children to its parent and remove it when it holds nothing. Replies with `name`, `removed`, and `children`. One undo step |
| `snap_object` | `grid`, or `connector` and `to` | Move an object and its descendants so the lowest corner of its cells lands on a multiple of `grid` (1..=256), or so its connector marker `connector` meets `to` on another object. Replies as `set_parent` with `moved` and, for connectors, `opposed`. One undo step |
| `skin` | — | Cover an object (`object`, default the active one) with irregular bricks in staggered rows along `axis` (`auto`, `x`, `y`, `z`): `length` `[shortest, longest]` (default `[2, 4]`), `width` (row spacing, 1.5), `height` (0.4) and `depth` (0.75), `stagger` (0.5), `relief` (0.3), `tilt` (2°), `follow` (0, square to the grid; 1, on the surface), `gap` (0.12), `smooth` (2), `thin` (3: thinner parts stay cells), `bare` slots, `seed`. Each call sets the whole skin; `off` removes it. See [Skin](#skin). Replies with `skin` and `bricks`. One undo step |
| `split_object` | `boxes` or `slots` | Move (or `copy`) the cells of an object (`index`, an index or a name; default the active one) inside one or more inclusive local boxes, or of some `slots`, or both, into a new object (`name`) or an existing one (`into`), each cell keeping its world position. `invert` takes the rest. `makeActive` selects the target. Replies with `target`, `name`, `created`, `cells`, `replaced`, `position`, `sourceVoxels`, `targetVoxels`, `bounds`. One undo step |
| `split_parts` | `parts` | Cut an object (`object`, default the active one) into its rig parts in one call: `parts` `[{name, point \| points \| bone \| marker, planes?}]`; every cell goes to the part whose seed is nearest through the solid (`metric` `geodesic`, `connectivity` 26 or 6; `euclidean` is the other metric and the fallback for unreached cells), on the kept side of its `planes` `[{normal, at}]`. Each part becomes its own object at world `[0, 0, 0]` with world cells; the source is removed unless a part has its name or `removeSource` is false; `bind` (default true) binds a part to the bone of its name. Optional `reach` (default 8), `space`. Replies with `parts` (`name`, `index`, `cells`, `seeds`, `bone`, `bounds`), `unreached`, `metric`, `sourceRemoved`, `objects`. One undo step. See [Splitting into rig parts](#splitting-into-rig-parts) |
| `add_bone` | `name`, `pivot` | Add a bone. `pivot` is a fractional world coordinate `[x, y, z]`. Optional `parent` (omit or null for a root) and `rotation` quaternion `[x, y, z, w]` (default identity `[0, 0, 0, 1]`), and `rest`, the saved turn its parts sit at (see [Rest turn](#rest-turn)). One undo step |
| `set_bone` | `name` | Optional `parent` (null makes a root; omit leaves it), world `pivot`, `rotation` `[x, y, z, w]`, `rest` `[x, y, z, w]` (identity clears it) or `restFromPose: true` (keep the preview turn as the rest), `rename`. `joint: true` measures the pivot at the joint with the parent's part instead, as `place_joints` does (with `snap` and `band`). One undo step |
| `place_joints` | — | Put bone pivots (`bones`, default every bone) at the joints between their bound parts and their parents' parts: the overlap, the contact faces, or the nearest band (`band`, default 0.5 cells past the closest gap). `snap` `none`, `corner`, `center`, or `half`. Replies with `placed` [{`name`, `parent`, `pivot`, `previous`, `method`, `samples`, `gap`}] and `skipped` [{`name`, `reason`}]. One undo step |
| `remove_bone` | `name` | Delete a bone. Objects bound to it become unbound. Children keep its parent. One undo step |
| `bind_object` | `index`, `bone` | Bind an object to one bone, or `bone: null` to unbind. Rigid: one bone, weight 1. One undo step |
| `list_bones` | — | Each bone's parent, world pivot, quaternion, `rest` turn, and the object indices bound to it |
| `set_pose` | `pose` | Preview pose. Map of bone name to a local quaternion `[x, y, z, w]`, or `{rotation, scale, offset}`, on top of the bind pose and the rest turn. One undo step. Does not write the bind rotation. The window draws a posed part turned and its tools edit it there, on its own grid; local cell coordinates do not change |
| `clear_pose` | — | Remove the preview pose. One undo step |
| `move_clip_key` | `name`, `time`, `to`, optional `bone` | Move a clip's keys at `time` (every bone's, or `bone`'s) to `to`, as dragging a key mark on the Clips timeline does; refused where that bone already has a key at `to`. One undo step. Replies with `keys` moved |
| `remove_clip_key` | `name`, `time`, optional `bone` | Remove a clip's keys at `time` (every bone's, or `bone`'s), as Delete key does; a bone left with no key leaves the clip. One undo step. Replies with `keys` removed |
| `set_clip_interpolation` | `name`, `interpolation`, optional `bone` | How a clip's bones (or `bone`) move between keys: `linear` (default; rotations slerped, the rest straight), `step` (each key held until the next), or `smooth` (a curve through the keys, flat at the first and last). The preview, `pose_at_clip`, sprite sheets, and the glTF export (`LINEAR`, `STEP`, `CUBICSPLINE`) sample it alike. One undo step. `list_clips` shows each bone's |
| `solve_ik` | `bone`, `target`, optional `chain` (default 2), `pole` | Inverse kinematics: turn the `chain` parents of `bone` in the preview pose so its joint reaches world point `target`, the middle joint bent toward `pole`. Out of reach stretches toward it. One undo step. Replies with `chain`, `end`, `distance`, `reached` |
| `walk_cycle` | `name`, `feet` `[left, right]`, optional `hips`, `chain`, `forward`, `stride`, `lift`, `bob`, `duration`, `keys` | A looping walk in place: feet slide back on the ground, then swing forward; hips drop and bob. Every key is an IK solve; defaults scale with the leg length. Makes the clip if missing. One undo step. Replies with `leg`, `stride`, `lift`, `drop`, `bob`, `hips`, `bones`, `error` |
| `retarget_clip` | `clip`, optional `path`, `name`, `bones`, `scale` | Key a clip of another `.vox` (or of this document, under a new `name`) onto this rig. Bones pair by name or the `bones` map; turns carry over on top of each bind and rest, translation moves grow by `scale` (default: this rig's size over the source's). One undo step. Replies with `name`, `bones`, `skipped`, `scale` |
| `pose_at_clip` | `name`, optional `time`, `loop` | Pose the preview as clip `name` has it at `time` seconds (default 0), as the Clips timeline's playhead does: keys interpolated, held before the first and after the last; `loop` wraps the time into the clip's length. Selects the clip. One undo step. Replies with `name`, `time` shown, `length`, and `bones` posed |
| `add_clip` | `name` | Empty named clip. One undo step. Saved in the `.vox` `MVAN` chunk |
| `set_clip_keys` | `name`, `bone`, `keys` | Replace one bone's keys. Each key is `time`, optional `rotation`, `translation`, `scale`. One undo step |
| `list_clips` | — | Clips and their bone keys |
| `remove_clip` | `name` | Remove a clip. One undo step |
| `undo` | — | Undo the last edit |
| `redo` | — | Redo the last undone edit |
| `render` | `path` | Path-trace the scene to a PNG. The camera fits the visible cells (or `target`) in the frame. `width` and `height` default to 256 (up to 4096, 4096 × 2048 pixels in all); one alone and the other follows the model. `samples` defaults to 16. `bounces` defaults to 4. `denoise` defaults to true; `denoiser` is `auto` (Open Image Denoise when it loads, else the edge filter), `oidn`, or `filter`, and the reply's `denoiser` says which ran; `denoiseQuality` is OIDN's `high` (default), `balanced`, or `fast` (about half the time, for a phone CPU). `yaw` defaults to 30°, `pitch` to 25°. Optional `zoom`, `margin`, `target`, `distance`, `orthographic`, `views`, `pose`, `showBones`, `frames` or `turntable` (a numbered sequence, `out/%04d.png`, in one call), `cells` (the first N cells, bottom up), and the Render panel's light, which otherwise keeps the document's (a new one has `sunIntensity` 2 and `skyIntensity` 0.5): `atmospheric`, `skyIntensity`, `horizon`, `sunElevation`, `sunAzimuth`, `sunDisc`, `sunIntensity`, `sunColor`, `nee`, `ris`, `clampDirect`, `clampIndirect` (firefly clamping, see [Firefly clamping](#firefly-clamping)), `bloom`, `bloomThreshold`, `bloomIntensity`, `bloomRadius` (glow round bright light, see [Bloom](#bloom)), `stochasticGi`; `background` (a flat colour or a `{top, bottom}` gradient behind the model, written exactly as given, see below); `seed` (1), `animatedSeed` (false), and `frameNumber` (0) choose the noise, see below. A still is the plain mean of all its samples: the window's Temporal smooth does not apply. `adaptive` (off by default) samples adaptively as Blender Cycles does: every 4 samples from `minSamples` (default 16) on, a pixel whose noise estimate (the gap between the mean of all its samples and of every other one, over the square root of its brightness) is under `noiseThreshold` (default 0.01) for it and its 8 neighbours stops, so `samples` is the most a pixel takes. Replies `meanSamples` (samples per pixel, on average) and `seconds`; see [Adaptive sampling](#adaptive-sampling) |
| `model_view` | `path` | Flat model view PNG: each pixel is the palette colour of the first cell hit, no light, no tonemap. Fitted like `render`. `width` and `height` default to 512 (up to 4096). Orthographic by default. Optional `view`, `yaw`, `pitch`, `zoom`, `margin`, `target`, `pixelsPerVoxel`, `distance`, `orthographic`, `background`, `views`, `pose`, `showBones` |
| `preview` | `path` | Fast lit PNG: the viewport's mesh and light rasterised on the CPU in well under a second, fitted to the model or one object with a margin. `width` and `height` default to 1024 (up to 4096). Optional `view`, `yaw`, `pitch`, `preset` (`game`: orthographic, yaw −135, pitch 32), `presets` (an object or a JSON file; the user's `camera_presets.json` is read too), `placementYaw` (the asset's turn about up where it is placed in a level), `orthographic`, `fov`, `margin`, `object`, `isolate`, `background`, `antialias`, `pose`. `inputs`, `variants`, or `reference` (with `columns`, `labels`) make a labelled contact sheet of several models and a concept image. `overlay` (`true`, or `boxes`, `points`, `connectors`) draws the markers over the model with their names (`overlayLabels`). `lighting` (`old_pond`, or a name from `lightingPresets` or the user's `lighting_presets.json`, or fields: sun direction, colour, and energy, ambient colour and energy, exposure, background, a LUT) lights it as a game does. Replies `previewTriangles` (the unmerged mesh it draws) and `export` (`triangles` and `quads` that `export_mesh` writes with the options in `export`, such as `colorAtlas`); `countsLabel` writes both on the image. See [preview.md](preview.md). `glb` draws a written `.glb` instead of the document, unlit, as a game draws a baked file |
| `project_paint` | `view` or `yaw` + `pitch`, `path` or `rows` | Recolour the active object's existing surface from one image projected along a view: never adds or removes cells. The image is a PNG `path` with `crop`, `background`, `tolerance`, `alphaThreshold`, `flip`, or `rows` with a `legend`; background pixels leave the surface alone. Optional `origin` and `size` (the box that may be painted; defaults to the object's bounds), `cellsPerPixel` or `imageSize`, `palette` or `slots`, `coverage`, `depth` (cells below the visible surface, default 1), `normalLimit` (degrees; steeper surfaces are skipped), `only` (slots that may be repainted), `mirror` (both sides of a plane). Replies with `cells`, `changed`, `bounds`, `origin`, `size`, `grid`, `covered`, `rays`, and `steep`. One undo step. See [Silhouettes](#silhouettes) |
| `paint_from_views` | `views` or `path` | Recolour every surface cell of the active object (or of `objects`, painted together) from a whole orthographic views sheet in one call: each cell from the views that see it (first solid cell of its column), by the view its normal faces most. `views` as `carve_from_views` takes them, or over MCP a lone `path` read with `measure_sheet`'s layout. Optional `blend` (`nearest` with `seam` degrees, `soft` with `sharpness`), `fit` (`ink`, `crop`), `inset`, `reach`, `mirror` (a missing right view from the left, default true), `slots` or `newSlots` (with `accents`, `minShare`, `contrast`, `maxAccents`), `only`, box `x0`..`z1`, `space`, `downscale`. Never adds or removes cells. Replies with `painted`, `surface`, `unseen`, `blended`, `views`, `slots`, `newSlots`, `accents`, `changed`, `objects`, `voxels`. One undo step. See [Painting from a whole sheet](#painting-from-a-whole-sheet) |
| `decal` | `point` or `ray`, `size`, `path` or `rows` | Lay one picture onto the active object's curved surface around a point, so it keeps its size and shape on a round head: the surface is unrolled around the point and each surface cell takes the picture's ink under it. `ray` `{origin, direction}` takes the first solid cell instead. Optional `up` (default +Z), `crop`, `background`, `tolerance`, `flip`, `legend`, `palette` or `slots`, `coverage`, `depth` (cells into the solid, default 1), `reach` (default 8), `normalLimit` (degrees from the point's normal, default 90), `only`, `mirror`. Never adds or removes cells. Replies with `cells`, `changed`, `bounds`, `centre`, `normal`, `grid`, `covered`, `missed`, `reached`. One undo step. See [Silhouettes](#silhouettes) |
| `compare_silhouette` | `path`, `concept` | Compare the model's `preview` silhouette from a camera (`preset`, `presets`, `placementYaw`, `view`, `yaw`, `pitch`, `orthographic`, `fov`, `margin`, `object`, `isolate`, `pose`) with a mask cut from a concept PNG (`crop`, `background`, `tolerance`, `alphaThreshold`, `flip`) and cleaned by the [mask edits](#masking-a-concept) (`excludeColors`, `excludeTolerance`, `flood`, `mask`, `erase`, `keepLargest`; the reply's `maskEdits` counts them). `align` `fit` (default), `height`, `width`, or `{scale, offset}` places the concept with one uniform scale. Replies with `iou`, `missing`, `excess`, `pixels`, `align`, `conceptBounds`, `modelBounds`, and `aspect`, and writes an overlay PNG. Optional `width`, `height`, `lighting`, `antialias`. See [Silhouettes](#silhouettes) |
| `pixelate_views` | `views` or `path`, `size` | Turn a views sheet into pixel art at the cell grid, writing no cells: one small shared Oklab palette (`colors`, accent guard), the majority colour per cell, small salient `features` kept at least a cell, `thin` parts kept inked, drawn `lines` thinner than a cell kept as a line of cells (`outline` for the silhouette's, `mergeLines` for one outline colour), `despeckle`; `fillHoles` brings back white eyes keyed out as background. Replies with `size`, `colors`, `legend`, and per view `rows`, `legend`, `grid`, `inked`, `thin`, `lines`, `source`, `stretch`, `features`; `png` writes the pixel art. See [Pixel art for small creatures](#pixel-art-for-small-creatures) |
| `optimize_to_views` | `views` or `path` | Iterate a small creature (20 to 60 cells long) until its orthographic views match its pixel-art views (see Optimizing to pixel-art views): an excess ray's column goes, a missing ray gains a cell touching the body inside every other view, within `band` cells (default 3) of the starting surface, connected, never thinner than `minFeature`; then every surface cell takes the slot the views that see it agree on, weighted by how squarely each faces it, with a smoothness term (`smooth`) and the accent guard (`accents`, `accentShare`), and `colorCarve` removes an edge cell two views paint differently when both still meet the body. Views are `pixelate_views` rows, or crops pixelated at the object's box (`downscale`). Replies with each view's `agreement`, `iou`, `color`, and `colorError` before and after, `added`, `removed`, `recolored`, `iterations`, `blocked`. Deterministic, one undo step |
| `measure_sheet` | `path` | Read a views sheet image, writing nothing: each view's tight `crop` (connected inked regions under the background rule and the mask edits, merged within `gap` pixels, regions under `minShare` of the largest in `ignored`), the 2 x 2 `layout` names (front, side, top, back), the cube pitch per view (`pitchX`, `pitchY`, `strength`, `cubes`, `square`) from the autocorrelation of the cube seams, `checks` (front height = side height, front width = top width, side length = top length, in percent of pixels and of cubes, `ok` within `checkTolerance`), `fitViews` for `carve_from_views` and `fit_to_views`, and with `parts` the top view's parts sticking out of its body. See [Measuring a sheet](#measuring-a-sheet) |
| `reload` | — | Restart this server on the rebuilt binary in place, keeping the connection and the open document, then send `notifications/tools/list_changed`. `force` reloads an unchanged binary. See [Reloading the server](#reloading-the-server) |
| `set_tool` | — | Pick the window's `tool` (`brush` … `flood_select`, and `strand`), `mode` (`add`, `remove`, `paint`), active `slot`, and tool options: `size` (1..63) and `shape` (`square`, `circle`) of the brush, `seedColor` (1..255) and `density` (0..1) of the Mutator, so a `ui_click` on the viewport then stamps that tool. Replies with them as they now are. Not an edit |
| `set_view` | — | Move the session camera; connected, the window's. Optional `view`, `yaw`, `pitch`, `preset`, `presets`, `placementYaw`, `frame`, `frameSelection`, `distance`, `onionSkin`, `onionBefore`, `onionAfter`, `orthographic`, `bones`, and the window's Render mode refresh: `oneFrame` (trace one frame and again once the view holds still) and `temporalSmooth` (0..1, the live render's least weight for a new frame; `render` stills ignore it and average every sample). Not an edit |
| `screenshot` | — | PNG of the whole editor window, the 3D viewport with its mode chips (`region: "viewport"`), or a rectangle (`x`, `y`, `width`, `height` in window points). Connected mode only. The old names `screenshot_viewport` and `screenshot_region` still run it, unlisted |
| `ui_inspect` | — | Previous frame's controls, tool, mode, active object, voxel count, and status. Connected mode only |
| `ui_click` | `id`, or `x`, `y` | Click a control by its `ui_inspect` `id` (a slider at `value`), or the topmost registered control at a point. A viewport hit stamps the active tool. A slider sets its value from the point. A palette cell selects that slot. Elsewhere, a real pointer click. Connected mode only |
| `set_marker` | `name` | Name a point, a collision box, or a connector on an object: `kind` (`point`, `box`, `connector`), `point`, the box's inclusive cells `x0`..`z1`, `direction`, `object`, and `space` (`world`: the point and corners in world cells, as `insert_library` replies, shifted by the marker object's position). Saved in the `.vox` and exported as a glTF node. A marker of the same name is replaced. One undo step |
| `remove_marker` | `name` or `all` | Remove one marker, or every marker. One undo step |
| `list_markers` | — | Markers with `local`, `world`, and `gltf` coordinates |
| `collision_from_voxels` | — | Collision box markers from an object's solid cells, keeping hollows open: `prefix` (default `<object>_collider`), `holeSize` (default 3), `layer` or `zBands`, `minFeature`, `only`, `exclude` (slots), `maxBoxes`, `object`. A rerun replaces that prefix's boxes on the object. One undo step. Replies with `boxes`, `coveredPercent`, `emptyFilledCells`, `emptyFilledPercent`, `dropped`, and the cell counts |
| `export_sprites` | `path` | Write a sprite sheet PNG with optional `metadataFormat` (`json` by default for `.sprites.json`, `none` for PNG alone with a null `metadata` reply). Render the document drawn by the preview raster from `directions` (default 8) yaws from `yaw` (default −90, face-on) at `pitch` (default 30), one row per entry of `rows` (`{"pose": "current"}` by default, `{"pose": "rest"}`, a pose map `{"pose": {bone: [x, y, z, w]}}` as `preview` takes it, or `{"clip": name, "fps": 12, "loop": true}`), each frame `width` x `height` (default 128) with `padding` (2). One orthographic scale (`pixelsPerVoxel`, fitted unless given; refused when a frame would not fit) and one pivot, the middle of the footprint on the lowest voxel, for every frame. `preset` (`rpg8`, `topdown4`, `isometric8`, `side2`) sets the directions, camera, frame size, and rows (the rest pose, then every clip looping at the preset's rate) as the Sprite Studio's Preset… does; arguments beside it win. `background` (default transparent), `antialias`, `lighting`, `lightingPresets`, and `object` as in `preview`. The JSON is Aseprite's array layout with each frame's direction, yaw, source, time, duration, and pivot, and one `frameTags` entry per row source and direction. The exporter stages both files and rolls back the metadata if publishing the PNG fails. See [Sprite Studio](sprites.md). Replies with `path`, `metadata`, `width`, `height`, `frameWidth`, `frameHeight`, `directions`, `rows`, `frames`, `pixelsPerVoxel`, `pivot` |
| `export_mesh` | `path` | Write a glTF 2.0 `.glb` of every object. `merge` defaults to false. `vertexColors` defaults to false. `exportHidden` and `splitObjects` default to false; `objectPivots` (with `splitObjects`) puts each object's node at its bottom centre. A slot with motion adds `TEXCOORD_1`. Clips become glTF animations. Markers become nodes. The reply includes `quads`, `triangles` (every triangle in the glb), `structure`, and `markers` counted by kind (`{"box": 22, "connector": 2}`); `reply: "full"` lists each marker as `list_markers` does. `bake` (with `colorAtlas`) paints ray-traced occlusion and a sun with shadows into the atlas, to draw unshaded. `bevel` (0..0.4 cells, off at 0) exports every cell bevelled instead of flat faces: `bevelMode` `cubes` (the default) rounds each cube where it meets open space, with shallow grooves between neighbours on the surface, the toy-block look of a low-resolution concept; `edges` rounds only the shape's outward edges, so flat runs stay whole and the silhouette softens. Faces are then not merged, so expect three to four times the triangles; strand boxes are bevelled too. `preview` with `export: {bevel, bevelMode}` draws it as the glb holds it, and the window's Bevel box draws the Export section's bevel in the viewport. `profile` (`desktop`, `mobile`, `web`, or a path to a profile `.json`, as the Export section's Save… writes it) sets the options first; arguments beside it win. `budget` `{triangles?, bytes?, texture?, strict?}` (over the profile's) is checked on the written glb: the reply's `profile` and `budget` give each limit with what the glb uses and `over` the ones passed; `strict` refuses the export and keeps the previous file. See [export profiles](export-profiles.md). `lod` (2, 4, or 8; default 1) writes a level of detail: the cells on a grid that many times coarser (a coarse cell filled when at least `lodFill`, default 0.125, of its cells are; 0 keeps thin parts) in the most common slot of its exposed cells, under one root node scaled back by the factor; the reply adds `lod` with `factor`, `fill`, `cells`, `fullCells`, and `silhouette` (`top`, `front`, `side`: the overlap with the full model's outline, 1 the same) and `bytes`. Strands and skin are baked into the cells they cover first; a rig's joints and clip offsets shrink with its parts, so clips play on the level. Not with `bake`, `bevel`, or `gameView`. See [Levels of detail](levels-of-detail.md). |
| `export_sprite_animation` | `path` | An animated preview of one row source in one direction of the sheet `export_sprites` draws with the same arguments, at the sheet's frame durations, looping: `.gif`, `.webp` (lossless, alpha), `.png` (APNG), or `.mp4`/`.webm` through ffmpeg over `background`. Optional `source` (default the first clip row), `direction` (0), `scale` (1..8). See [Sprite Studio](sprites.md). Replies with `path`, `format`, `source`, `direction`, `yaw`, `frames`, `width`, `height`, `durations`, `pivot` |
| `export_tileset` | `path` | Objects as the tiles of a grid: one `.glb` with a mesh node per tile, named after its object and moved so the tile's origin (`origin` `bottom_center`, the default, `center`, or `corner`) is at the node's origin, and `<name>.tileset.json` beside it. `objects` (names or indices; default every shown object with cells), `tileSize` `[x, y, z]` cells (each tile placed in a box that size from its low corner; larger is refused), `collision` (true or `collision_from_voxels` options: each tile's boxes as child nodes with `extras.froxel` box `min`, `max`, `size`), the `export_mesh` options, `profile`, and `budget`. Static tiles: no rig, links, or modifiers; `lod` is refused; the document stays. The Godot add-on's `mesh_library.gd` builds a GridMap MeshLibrary of it. See [export profiles](export-profiles.md#tilesets). Replies with `path`, `manifest`, `origin`, `tiles` (name, node, size, origin, collision), `quads`, `triangles`, `bytes`, `budget` |
| `project_status` | `project` | A project's outputs (a `froxel-project.json` or its folder: recipes of `export_mesh`, `export_tileset`, `export_sprites`, `export_sprite_animation`, `render`, or `model_view` on a source `.vox`, every path relative to the project) and whether each is fresh, by hashes of its source, recipe, and file in `froxel-project.state.json`. See [projects](projects.md). Replies with `project`, `outputs` (`name`, `tool`, `source`, `path`, `state`, `reason`), and `stale` |
| `build_project` | `project` | Build the stale outputs, each from its source in a session of its own, with the project's relative paths made absolute; the open document stays. `only` (names) and `all` (every output). A failed output keeps its file and record. Replies with `built`, `failed`, `fresh`, `ok` |
| `export_variants` | `variants`, `dir` | Bake the scripted document once per parameter set `{name?, params}` and write `<name>.vox` and `<name>.glb` into `dir` with the `export_mesh` options, then merge them by name into a manifest (default `dir/variants.json`) of each set's parameters, markers, and bounds; the reply names the entries `added`, `replaced`, and `kept` and sums up each set exported now (files, `bounds`, `voxels`, `quads`, markers counted by kind); `reply: "full"` returns the whole manifest. Optional `manifest`, `replace` (a fresh manifest), `vox`, `reply`, `timeoutSeconds`. The document and its undo history stay as they were |
| `export_models` | `models` | Write 1 to 16 `.glb` files. Each item is `{path, source?, profile?, budget?, merge?, vertexColors?, exportHidden?, splitObjects?, objectPivots?, colorAtlas?, aoStrength?, aoRadius?, aoTarget?, bake?, gameView?, faceUv?, faceUvSeed?, faceUvSteps?}`. `source` is a `.vox` opened in its own session, so the open document stays. Each file's reply has `quads`, `triangles`, `structure` (nodes, meshes, skins, animations, and warnings), and `markers` counted by kind; `reply: "full"` lists each marker |
| `bake_scene` | `scene`, `path` | Bake a placement of many `.vox` files together into one `.glb` with one colour atlas, each shaded by its neighbours and by ground, to draw unshaded. Optional `bake`. Replies with `triangles`, `vertices`, `atlas`, `texels`, `bytes`, `memory`, `bake`, and `structure` |
| `set_script` | `source`, optional `object` | Store a Rhai script and read its parameters. One undo step. Does not rebuild voxels |
| `get_script` | optional `object` | Source, auto flag, and parameters |
| `set_params` | `values`, optional `object` | Set parameter values by name. One undo step. Does not run the script |
| `list_params` | optional `object` | Parameters from the last successful run |
| `regenerate` | optional `object` | Run the script. One undo step. A failure leaves voxels unchanged and names the script line |

`set_voxels` accepts each cell as `{"x","y","z","palette"}` or as
`[x, y, z, palette]`. A later duplicate of the same coordinate wins. Cells
that already hold the requested index are not an undo step.

A number outside the range a tool's schema gives it (`minimum` and
`maximum`, the range its description states) is refused before the tool
runs, naming the argument and the range, from MCP, the control port,
`froxel run`, the panels, and Rhai alike.

`fill_box` corners may arrive in either order. The box is inclusive.
By default every fill writes every cell inside its shape, empty ones
included. `mode` changes that on `fill_box`, `fill_ellipsoid`,
`fill_rounded_box`, `fill_tube`, `generate`, and `fill_polygon`: `replace` (the default) writes every
cell, `empty` writes only empty cells so existing detail stays, `paint`
recolours only cells that are already solid, and `intersect` keeps only the
object's solid cells inside the shape, as they are, and erases every other
solid cell (`palette` is not needed then): a boxy visual hull cut to an
ellipsoid dome, or a blockout trimmed to a rounded box. `intersect` never
adds a cell, so a shape larger than the object changes nothing.

```json
{"x0": 0, "y0": 0, "z0": -9, "x1": 21, "y1": 27, "z1": 8, "mode": "intersect"}
```
`fill_ellipsoid` and `fill_rounded_box` use that same inclusive box. A cell
is solid when its centre lies inside the shape. The ellipsoid is centred on
the box and touches the middle of each face. `fill_rounded_box` measures
the distance from the cell centre to the box inset by `radius`. Both refuse
a box larger than 2000000 cells before writing, and both are one undo step.

`generate` is the window's Generator tool: one call fills the shape of
`kind` fitted to the inclusive box, so its size is the box's. `axis` (`x`, `y`
(the default), or `z`) is the long axis of every kind but
`ellipsoid`, `rounded_box`, and `perlin` (a wedge rises along it), and
`apex` `min` puts a cone's or pyramid's point, a wedge's tall edge, or a
tree's crown, at the low end. Each kind reads only its own options; the
others are ignored.

| `kind` | Options (defaults) |
|---|---|
| `ellipsoid` | none: the inscribed ellipsoid, as `fill_ellipsoid` |
| `rounded_box` | `radius` (2), as `fill_rounded_box` |
| `cylinder`, `cone`, `pyramid` | `axis` (`y`), and `apex` (`max`) for the point |
| `wedge` | `axis` (the height), `apex` (`max`: standing on the box's low face), `slope` (`+x`, `-x`, `+y`, `-y`, `+z`, `-z`: the axis across `axis` it climbs along and which way; by default the first axis across, toward its max). A right-triangle prism: a ramp, a lean-to roof, a buttress. The slope runs from the first cell's centre to the last's, so its low edge is one cell high and its tall side fills the box |
| `prism` | `axis`, `sides` (6, 3..=64): a regular polygon with one side flat at the low end of the second axis across `axis` (z, or y when `axis` is z), stretched to fill the box across `axis`; 3 is a tent or a gable, 4 the whole box, 6 a hexagonal tower |
| `torus` | `axis`, `torusTube` (0.3, the tube's share of the radius) |
| `perlin` | `scale` (8 cells), `threshold` (0.5), `octaves` (4), `seed` (1), `paletteLow` (1) to `paletteHigh` (8) by noise height; `palette` is not used |
| `tree` | `axis`, `apex`, `depth` (3), `wildness` (0.35), `treeTrunk` (0.45), `leaf` (1, the leaves' slot), `seed`; the wood is `palette` |
| `helix` | `axis`, `turns` (2), `helixRadius` (0.75), `helixTube` (0.16), `clockwise` (false) |
| `conifer` | `axis`, `tiers` (3), `raggedness` (0.25), `clump` (6), `coniferTrunk` (0.4), `crown` (0.5), `needle` (1, the needles' slot), `seed`; the trunk is `palette` |

```json
{"x0": 0, "y0": 0, "z0": 0, "x1": 23, "y1": 23, "z1": 40, "kind": "conifer", "axis": "z", "palette": 5, "needle": 9, "seed": 7}
```

`wall` (cells, 0..=128, default 0: solid) hollows `ellipsoid`, `rounded_box`,
`cylinder`, `cone`, `pyramid`, `wedge`, `prism`, and `torus` into a shell: a
cell stays when its centre is within `wall` of the centre of a cell outside
the shape (a Euclidean distance, so a wall is as thick on a diagonal), so a
hollow tower, pot, or dome is one call instead of a fill and a carve. The
box's surroundings count as outside, so every end is capped, except the
ends of `axis` that `open` names (`none`, the default; `min`, `max`, or
`both`): a pot open at the top is `open` `max`. Other kinds ignore both.

```json
{"x0": 0, "y0": 0, "z0": 0, "x1": 11, "y1": 11, "z1": 13, "kind": "cylinder", "axis": "z", "wall": 1, "open": "max", "palette": 5}
```

Noise and branching follow the cells and the seed, so the same arguments
give the same shape. The reply is `changed` and `voxels` (and `mirrored`).

`surface_stroke` draws on the surface instead of through space, so a seam or
a marking on a curved body needs no tube radius guessed to reach it. The
path through `points` (straight, or a Catmull-Rom curve with `curve`
`smooth`) is sampled every half cell, and each sample snaps to the nearest
surface cell, a solid cell with an empty face neighbour, within `reach`
cells (default 8): the points may float above the shell or sink into it.
Where two snapped cells do not touch, as on a steep side, the cells between
them snap too, so the line has no gap. Every solid cell within `width / 2`
of a snapped cell (`width` 1, the default, is a one-cell line) and at most
`depth` cells into the solid (1, the default, is the surface alone) takes
`palette`; `palette` `0` erases them, a groove `depth` deep. `only` limits
it to cells of those slots, so a seam on the shell stops at the skin.
Nothing is added. `missed` counts samples with no surface within reach and
`snap` is the farthest a sample moved.

```json
{"points": [[2, 14, 9], [11, 14, 11], [20, 14, 9]], "curve": "smooth", "palette": 5, "width": 1, "only": [3]}
```

`shell_plates` paints a turtle-shell-like plate pattern over a dome in one
call, instead of one `surface_stroke` per seam: a central plate (`central`,
its share of the dome's radius, default 0.22; 0 for none), rings of plates
(`rings`, plates per ring from the centre out, default `[6]`), an outer
band (`band`, its share, default 0.15, of `bandCount` plates, default twice
the last ring's; 0 is one unbroken band), and a rim (`rim`, cells at the
edge, default 1). `palettes` gives each kind its slot or slots (`ring` and
`seam` required; `central` and `band` default to `ring`, `rim` to `band`),
and each plate picks one by `seed`. Seams are `seamWidth` cells wide
(default 1) in the `seam` slot, or with `seam` 0 a groove `seamDepth` cells
deep; the rim takes none. It works on the surface, not on a view: the cells
taken are the surface cells whose normal is within `facing` degrees of
straight up (default 80), optionally inside a box `x0`..`z1`, a `zRange`
`[z0, z1]`, and the `only` slots. Each one's place is its distance along
the surface from the apex (the highest cell near `center`, default the
middle of the taken cells in plan) over that distance out to the dome's
edge in its direction, so the rings keep their width down the steep sides
of a tall or oval dome and nothing streaks as a top projection does.
`layout` `rings` cuts each ring into sectors whose boundaries `jitter`
moves (default 0.25 of a plate) and staggers ring to ring; `voronoi` gives
each cell the nearest of seeds laid out in the rings, for rounder,
irregular plates. `symmetric` (default true) mirrors boundaries, seeds, and
slot picks across the plane through the centre along y, so a shell facing
−Y has matching left and right plates. `depth` paints plates that many
cells in along the normal. `unreached` counts taken cells not joined to the
apex along the surface, which are left alone; `kinds` counts the surface
cells of each kind.

```json
{"palettes": {"ring": [3, 4, 5], "central": 7, "band": [4, 5], "rim": 8, "seam": 6},
 "rings": [5, 9], "bandCount": 16, "jitter": 0.3, "seed": 3}
```

`recolor` changes slots, never the shape: every solid cell whose slot is in
the map takes its new slot, so a blockout slot becomes the shell slot or two
shades merge without `weather` noise or a fill in `paint` mode. `from` and
`to` replace one slot; `map` gives several, as `{"3": 5, "4": 6}` or
`[[3, 5], [4, 6]]`, each slot at most once. The map applies to the cells as
they were, so `{"3": 4, "4": 3}` swaps two slots. All six corners `x0`..`z1`
limit it to an inclusive box; none is the whole object. `to` `0` erases those
cells. `matched` counts the cells of a mapped slot, `changed` those that
changed.

```json
{"map": {"3": 6, "4": 6}, "x0": 0, "y0": 0, "z0": 0, "x1": 21, "y1": 27, "z1": 1}
```

`fill_tube` takes `points` as `[x, y, z]`, `[x, y, z, radius]`, or
`{"x","y","z","radius"}` in local cells; numbers may be fractional, and a
whole number is the centre of that cell. A point without a radius uses
`radius`; one with neither is an error. Radii are 0.5..=128, and 0.5 is one
cell thick. A cell is filled when its centre is within the radius of the
axis, the radius running linearly from point to point, so the tube tapers
and its joints are round. The cells the axis passes through are
always filled, so a thin sloped tube stays connected. `curve` `smooth` runs
a Catmull-Rom curve through every point instead of straight segments.
`caps` `round` (the default) ends the tube in half balls, so it runs its
radius past the first and last points. `caps` `flat` cuts it square there,
by the planes through those points across the path: a cell is filled only
when its centre lies between them (on a plane counts), and that cut beats
the always-filled axis cells. Joints between segments stay round. Points
`[0, 0, 0]` and `[0, 13, 0]` at radius 12 fill exactly the cells with y
0..=13 inside the circle of radius 12; the same call at `palette` 0 and
radius 11 then hollows it to a pipe with a one-cell wall and square ends.
Two points half a cell apart along the axis are a disc one cell thick (a
rim, a wheel, a manhole lid). Flat caps refuse a path whose points are all
in one place, which has no direction to cut across; with round caps that
path is a ball.
`palette` colours the whole tube; `palettes` (1..=64 indices, repeat one to
weight it) cycles by `pattern`: `rings` (the default) bands along the length
every `period` cells (default 2), `stripes` divides the circumference into
`sectors` (default one per index) that run along the tube and do not twist
at bends, and `random` picks per cell from `seed`. `aspect` (0.05..=1, default 1)
flattens the cross-section: the width stays the radius and the thickness is
`aspect` of it, at least one cell. The thickness runs along the frame's
normal, which is up for a level tube, so a flat tube lies flat; `roll`
(degrees) turns it about the axis. `profile` `blade` tapers the thickness
across the width from full at one edge to one cell at the other, a wedge.
With a taper in the radii this makes splinters, shards, and broken plank
ends. A carved `tube` takes the same three. A tube over 2000000 cells, or
with over 512000000 cells in the boxes around its segments, is refused before
any cell is written; a closed path counts like an open one.

`trim_outline` reshapes a finished form from outside. The surface at height
`z` is the plan `outline` moved inward by `inset(z)`, and a cell stays when its
centre is at least that far inside the outline. `inset` is linear between its
`[z, inset]` pairs and holds the end value beyond them; a negative inset stands
outside the outline. `sweep` with `palette` `0` cuts a band along a path;
`trim_outline` removes everything outside a surface, however far out it lies.
`skin` lays that slot along the new surface, `thickness` cells inward (default
1), measured across a layer and into the layers above and below on a slope, and
closed face to face. It acts only where the cut reached: an empty cell is filled
when the way out from it crosses a removed cell of its own layer, so a hollow the
cut opened is sealed while a rim stays at its height and a port stays open, and
a solid cell is recoloured. `only` and the box limit both the cut and the skin,
the skin never leaves the box of the cells tested, and at most 2000000 solid
cells are tested.

```json
{"name": "trim_outline", "arguments": {
  "outline": [[0, 11], [15, 0], [45, 0], [59, 11], [45, 23], [15, 23]],
  "inset": [[0, 7], [9, 0]],
  "curve": "smooth", "skin": 2
}}
```

`carve` removes cells and never paints. `shape` `box`, `ellipsoid`, and
`rounded_box` take the corners (and `radius`) of their fill tools; `tube`
takes `points`, `radius`, `curve`, `caps`, `aspect`, `roll`, and `profile`
of `fill_tube`, so `caps` `flat` bores a hole with square ends. `removed` counts the
cells that were solid.

`break_end` snaps the active object across the plane through `point` with
`normal` pointing out of the wood, toward the part that breaks off. Every
cell beyond a jagged surface goes. The surface sits on the plane and dips up
to `depth` cells (default 3) into the wood: blocks of 2 by 3 cells across the
face, a quarter of them deep pits, plus a per-cell jitter, as wood tears
along its grain. The cells left facing the cut take `bark` on the rim of the
section and the `sapwood` indices inside; either omitted keeps the cells'
colour. `splinters` (0..=512) or `density` (splinters per cell of the new
face, default 0.15) grow from the face: flat tubes `length` [min, max]
cells long (default [4, 12], at most 64), `thickness` at the base (default
1), thinning to one cell with `taper` 1, leaning a little off the normal.
`rimBias` (0..=1, default 0.5) makes them more common and longer near the
rim. A splinter is sapwood near its base, `bark` for its first two cells on
the rim, and `tips` beyond the middle. Splinters fill only empty cells. The
same `seed` gives the same break. The reply counts `removed`, `recoloured`,
and `splinters`.

`scatter` drops `count` pieces (default 20, at most 2000) into the active
object, one after another. Each starts at a point inside the box's x and y,
at its top, and falls straight down until the next step would touch a solid
cell of the active object (the model or a piece before it) or pass `floor`
(default the box's bottom); other objects do not stop it. `kinds` mixes
`shard` (a flat wedge), `chip` (a flake one cell thick), `pebble` (a
squashed ellipsoid), and `chunk` (a block with chipped corners), all four by
default. `size` is [min, max] cells (1..=16, default [1, 3]). Each piece
takes one of `palettes`. `clump` 0 spreads the points evenly over the box
and 1 piles them in its middle (default 0.5). A piece that meets a solid
cell at the top of the box, or would come to rest with a cell in an
`exclude` box, is skipped and counted in `skipped`. Only empty
cells are written, at most 200000; the same `seed` gives the same pile.

`exclude` on `scatter`, `joints`, `weather`, `bark`, `planks`, `cavity_tint`,
`radial_relief`, `foliage`, `moss`, `algae`, and `vines` keeps walking surfaces whole: one inclusive box `[x0, y0, z0, x1, y1, z1]`
or a list of up to 64, in the object's cells, of any size. No cell inside a
box is removed, recoloured, or written, no plant grows from a cell inside
one, and no debris comes to rest in one. Cover a ledge top, a cave floor,
or a river bed with its solid top layer and the air above it, and the
stone around it weathers and grows moss while the top stays flat, with no
refill afterwards. The editor's Protect section holds the same boxes for
the Scatter, Joints, Weather, Bark, Cavity, and Growth sections.

`sweep` moves a cross-section along a path, perpendicular to it. Points
are `[x, y, z]`, `[x, y, z, twist]`, `[x, y, z, twist, scale]`, or
`{x, y, z, twist?, scale?}`; a whole number is a cell centre, `twist` turns
the profile in degrees (counter-clockwise looking along the path, default
0), and `scale` multiplies it (0.05..=16, default 1), both interpolated
along the path. The profile's `u` runs to the left of the path, seen from
above walking along it, and `v` up, so a wall stands on its path. `profile`
is a closed polygon of 3..=256 `[u, v]` points; without it `width` (across,
centred on the path), `height` (up from it), and `radius` (rounded corners)
make a rounded rectangle. `curve` `smooth` passes a Catmull-Rom curve
through the points; extra slabs turn about a sharp corner or a fast twist,
so the outside of a bend is filled. A cell is in when its centre is inside
the profile at the slab nearest it, so a flat top stays one flat layer
through the points of a smooth path. With `palettes`, `pattern` `bands` (the default)
lays them in layers `period` cells high by `v`, like strata; `rings` lays
them along the path; `random` picks per cell from `seed`.

`loft` is the trunk and limb tool: one call makes a solid that tapers,
bends, and is egg-shaped and knobbly, where a `fill_tube` is a round pipe.
Each point carries a section: `rx` is the half-width across the path, `ry`
the half-height along the frame's normal (up for a level path), `roll`
turns both about the path in degrees, `flatTop` (-1..=1) cuts the top flat
at `ry * (1 - flatTop)` (1 halves it; below 0 cuts the bottom, for a log
lying on the ground), `noise` (0..=0.9, a fraction of the radius) makes the
outline knobbly with about `frequency` lumps around, and lumps about as
long as they are wide along the path. Points are `[x, y, z]`,
`[x, y, z, r]`, `[x, y, z, rx, ry]`, `[x, y, z, rx, ry, roll]`, or a map
`{x, y, z, radius?, rx?, ry?, roll?, flatTop?, noise?, frequency?}`; a value
a point leaves out takes the call's own (`radius`, `rx`, `ry`, `roll`,
`flatTop`, `noise`, `frequency`, default 5). Radii are 0.5..=128. Sections
run linearly between the points; `curve` `smooth` passes a Catmull-Rom curve
through them. A cell is in when its centre is inside the section at the
nearest point of the path. `caps` `flat` (the default) cuts the ends square
at the end points; `round` rounds them. `palettes` lay out as `fill_tube`'s:
`rings` along the length every `period` cells, `stripes` in `sectors`
around it (bark grooves), `random` per cell. `seed` picks the outline noise
and the random pattern, so a loft is the same for the same arguments.

```json
{"name": "loft", "arguments": {"points": [
  {"x": 0, "y": 0, "z": 6, "rx": 8, "ry": 6.5, "flatTop": -0.3},
  {"x": 20, "y": 1.5, "z": 5.5, "rx": 7, "ry": 6, "flatTop": -0.25},
  {"x": 42, "y": -1, "z": 5, "rx": 5, "ry": 4.5},
  {"x": 64, "y": 1, "z": 4, "rx": 3.5, "ry": 3}],
  "curve": "smooth", "noise": 0.14, "frequency": 7, "seed": 5,
  "palettes": [3, 4], "pattern": "stripes", "sectors": 12}}
```

`deform` reshapes what is there. With no box it acts on every solid cell
of the active object; with `x0`..`z1` (all six) only the cells inside move,
and the rest stay. `bend`, `taper`, and `twist` run along `axis` (`x`, `y`,
or `z`, default `z`) from `origin` (default the cells' lowest along it) for
`length` cells (default their extent), about `center`, the two other
coordinates in x, y, z order (default the cells' mean):

- `bend` curls the cells toward `direction` (`+x`, `-y`, ...; across the
  axis; default `+x` for `z`, else `+z`) by `angle` degrees (-180..=180)
  along a circle of radius `length / angle`; past the length they carry on
  straight. A negative angle bends the other way. A limb bent 40° at its
  middle, or a root bent down where it meets the ground.
- `taper` scales across the axis from `start` (default 1) at the origin to
  `end` (default 0.5) at the end of the length, 0.05..=16.
- `twist` turns about the axis by `angle` degrees over the length.
- `displace` pushes the surface in and out with fractal 3D noise: at most
  `amplitude` cells (0.5..=32, default 2), bumps about `scale` cells wide
  (default 8), `octaves` finer layers (1..=6, default 2), `seed`, and
  `bias` (-1 only dents, 0 both, the default, 1 only bulges). Bulges, burls,
  and lumps at a chosen scale; a low positive bias keeps a thin limb from
  thinning to a hole. Only cells in the box change.
- `scale` enlarges (or shrinks) a part about `point` `[x, y, z]` by
  `factor` (0.25..4, or `[x, y, z]` per axis; default 1.5): the cells within
  `radius` cells are scaled as one rigid piece, and over the next `falloff`
  cells (default `radius`, measured before scaling) the scale eases back to
  none, so the rest of the object stays where it is and the part stays
  attached. It is the exaggeration step of caricature at low resolution: a
  creature 20 to 60 cells long needs its head, eyes, and fins larger than
  life to read, so grow them before painting. With a box only its cells
  move, so a head is scaled without dragging the body along. A falloff too
  short for the factor would fold cells over and is refused. Scaled cells
  are sampled from their nearest source cell, so a factor of 2 doubles a
  one-cell eye only when `point` sits on a cell corner (a `.5` coordinate).

`minFeature` N (2..16) with any op adds `thin` to the reply: the object's
cells after the deform whose shortest solid run along x, y, or z is under N
cells (a fin one cell thick, a leg one cell wide), grouped into connected
parts `{cells, min, max, thickness}`, the 16 largest with `count` of all.
Check it before a fin or an ear vanishes at a smaller size, or reads as
noise.

Each target cell takes the slot of the cell it came from (`displace` grows
a cell from the nearest solid one), so palette slots are kept. Replies with
`cells` (read), `result` (left), `added`, `removed`, and `thin` with
`minFeature`.

`brush` refines a silhouette after the rough form, like Blender's clay and
grab brushes. It lays dabs along `points` (`[x, y, z]`,
`[x, y, z, radius]`, `[x, y, z, radius, strength]`, or a map), extra ones
between points farther apart than `spacing` (default half the radius; 0
lays one per point), each reading what the dabs before it left. `radius`
(0.5..=64, default 3) and `strength` (0..=1, default 0.5, grab 1) are the
defaults of points that leave them out. `falloff` is `smooth` (default),
`linear`, or `constant`. `op`:

- `inflate` pushes the surface out by up to `strength * radius / 2` cells
  at a dab's centre, fading with the falloff; `deflate` (or `dig`) pushes
  it in the same way.
- `smooth` blurs solid and empty cells under the dab so bumps and pits
  melt; strength sets the passes.
- `flatten` cuts bumps and fills pits toward the mean plane of the surface
  under the dab; strength 1 levels it.
- `grab` (or `drag`) moves the cells under each dab by `vector` cells times
  strength at its centre, less toward its radius; the move may not exceed
  the radius. Grab lays one dab per point.

`only` limits the brush to cells of those slots: others never change, and
inflate grows only from them. Added cells take the nearest solid cell's
slot, or `palette`. Replies with `dabs`, `added`, and `removed`.

`tests/fixtures/examples/fallen_tree.rhai` builds a fallen trunk with a root flare and a
forked limb with `loft`, `deform` `displace`, and `brush`.

`import_mesh` brings a form made elsewhere (sculpted in Blender, or made
from a concept by an image-to-3D tool) into the voxel workflow, where the
stone, moss, bark, and sculpt tools finish it. It reads binary `.glb`, and
`.gltf` with embedded (`data:`) or external buffers and images; every
triangle primitive (triangles, strips, fans) of every mesh node of the
default scene is placed under its node's world transform (TRS or
`matrix`). Skins and morph targets are ignored, so a rigged mesh comes in
its bind pose; Draco and meshopt compression are refused (export without
them). A material gives its `baseColorFactor` and `baseColorTexture` (PNG,
JPEG, or WebP, through a plain `source` or `EXT_texture_webp` as image-to-3D
tools such as TRELLIS write it, with its sampler's wrap and
`KHR_texture_transform`), or the
diffuse of `KHR_materials_pbrSpecularGlossiness`; `COLOR_0` multiplies it.
An `.obj` reads `v` (with optional `r g b` vertex colours), `vt`, faces of
any size, and its `.mtl`'s `Kd`, `d`, and `map_Kd`. A texture it cannot
read (KTX2/Basis through `KHR_texture_basisu`) is skipped with a line in
`warnings`.

The file is Y-up (glTF, and OBJ as Blender writes it) and becomes Z-up:
file `(x, y, z)` is cell `(x, -z, y)`, the inverse of the glTF export, so a
model exported by Froxel comes back the same way round. `upAxis` `z` keeps
the file's axes. `rotation` then turns it, in degrees about x, then y, then
z. Size it with one of `size` (cells along the longest axis, 1..=256, the
default 64), `scale` (cells per file unit), or `voxelSize` (metres per
cell: `0.08` keeps a glTF's real size at 0.08 m voxels). `position` is
where `anchor` lands, in the active object's local cells: `min` (the
default) the low corner of the mesh's box, `center`, or `bottom` (the
centre of its bottom face). With `newObject`, `position` is the new
object's world position and the anchor is its local origin.

Every cell a triangle touches is the shell. `fill` `solid` (the default)
adds the inside: every cell that a flood of the outside, from the border of
the shell's box through cells off the shell, cannot reach. A hollow or
double-walled mesh (an outer and an inner surface, as image-to-3D tools
often make) therefore comes out solid. A mesh with open edges (an edge of
one triangle once equal positions are welded; the reply's `openEdges`)
first has its openings sealed: a cell off the shell whose lines towards at
least 17 of its 26 neighbours meet the shell before the box border also
stops the flood. 17 is the upper hemisphere plus the horizon, so a dome
open underneath (a turtle shell) is filled up to its rim plane and nothing
below the rim is, and a hole or seam a few cells wide is closed. A deep
pocket of an open mesh (a cup) is filled too; pass `shell` or `parity` for
those. `parity` is the older rule: a cell is in when at least two of the
three rays through its centre along x, y, and z have crossed the surface an
odd number of times; it fills only the wall of a double-walled mesh.
`shell` writes only the surface. A face that lands exactly on a cell
boundary goes to the cell behind it, so a 1 m cube at `voxelSize` `0.25`
is exactly 4 cells a side.

Keeping every touched cell keeps every part but fattens it by up to a cell
on each side: at 20 to 60 cells a creature's legs merge with its belly and
its fins into lumps. `coverage` (a share, such as 0.5) keeps a cell only
when that share of it is solid, measured on a voxelization of the same
mesh 2 to 4 times finer (a fine surface cell counts half), so the form is
as tight as the mesh. A part thinner than a cell would then fall under the
share and vanish; `keepThin` (default true with `coverage`) keeps it as the
one cell its midline crosses, as meshoptimizer's voxel remesher keeps thin
sheets: a fine cell in a solid run shorter than a cell along an axis, in a
cell the share dropped, marks the cell its run's middle falls in, and the
marks count only for a thin part that reaches a whole cell (a fin, an ear,
a leg, a tail), not for a bump that pokes out of a kept cell. A fin a third
of a cell thick comes out one cell thick all along, where every touched
cell makes it two and coverage alone loses it. The reply adds `coverage`
`{share, keepThin, fine, touched, kept, thin}`: the fine cells per cell, the
cells every touched cell would give, the cells kept, and those only the
thin rule kept. At most 256 cells along the longest axis with coverage.
`minFeature` N (2..16) adds `thin`, the imported parts thinner than N
cells, as `deform` reports it.

Each shell cell takes the colour at the nearest point of its nearest
triangle: the base-colour texture (bilinear) times the factor times the
vertex colours, or the vertex colours alone with `colors` `vertex`. Inside
cells take the colour of the nearest shell cell. The colours then go into
the palette: one within `tolerance` (sRGB distance, default 12) of a
palette slot reuses it; the others are reduced by median cut to at most
`maxNewSlots` colours (default 32), each written into a slot no cell of
the document uses, from 255 down, unless it too is close to a slot; every
colour then takes the nearest slot. `maxNewSlots` `0` maps onto the
palette as it is. `slots` maps only to the slots given and leaves the
palette alone, and `palette` paints every cell one slot. `mode` is the
fill tools' `replace`, `empty`, or `paint` (`paint` recolours the cells
that are already there, projecting a textured mesh onto a voxel form).

The size is checked before anything changes: at most 256 cells per axis
and 2000000 cells. The reply's `bounds` are the voxelized cells' `min`,
`max`, and `size` in local cells; `scale` is cells per file unit and
`unitsPerCell` its inverse; `slots` are the slots written and `newSlots`
the ones given new colours. Object creation, palette slots, and cells are
one undo step. Scripts read no files, so `import_mesh` has no script form;
Rhai `voxelize` runs the same voxelizer and palette mapping on a mesh the
script builds. `froxel run import_mesh` is the same import from the command line.

#### Turning a mesh to the views

An image-to-3D mesh arrives turned any way: lying on its side, facing +Y,
Y-up read as Z-up. `orient_to_views` finds the turn from the views sheet
instead of guessing it by eye. It takes the sheet's crops as `fit_to_views`
does (a top-level `path`, `background`, `tolerance`, and `alphaThreshold`
for all of them;
`flip`; and a `weight` per view, default 1). Each candidate turn projects
the object's surface cells onto each view's image axes as `model_view`
draws them (the model facing −Y with +Z up), places the view's mask over
the projection with its own scale and offset (the `fit` placement of
`compare_silhouette`), and scores the weighted mean IoU. The 24
axis-aligned turns are tried, or the 4 about up with `turns` `upright`.
With `yawStep` (degrees, default 0, off) fine steps about up within
`yawRange` (default 45) of each of the six best turns follow; `fineAxes`
`xyz` adds steps about x and y, one axis at a time, for a mesh tilted off
its axes (a coordinate search: it can stop short for a large tilt). The
object is then resampled to the best turn, each new cell taking the
nearest source cell's slot, and scaled to `size` cells on its longest
axis, `height` cells up, or by `scale` (default 1), with the bottom centre
where it was; `apply` `false` only reports.

The reply's `before` and `after` hold the `score` and each view's `iou`;
`rotation` has `euler` (degrees about x, then y, then z, as `import_mesh`
`rotation` takes them), `axes` (where the object's x, y, and z went, such
as `["-x", "-y", "z"]` for a half turn), `yaw`, `fine`, and the `matrix`;
`candidates` lists the six best axis-aligned turns. Read `margin`, the
best score minus the runner-up's: a turtle's front and back look alike, so
a margin under 0.01 means the views barely decide, and a `left` or `back`
view (or a larger `weight` on the side view) settles it.

`import_mesh` takes the same search as `orient` (`{views, path,
background, tolerance, alphaThreshold, turns, yawStep, yawRange, fineAxes, resolution}`):
a coarse shell of the mesh is scored, and the turn found is folded into
`rotation` before the mesh is voxelized, so it is voxelized once, already
turned, and `size` or `voxelSize` apply to the turned mesh. The reply's
`orientation` is the account above, with the rotation applied.

```json
{"views": [{"view": "front", "crop": [40, 201, 547, 275]},
           {"view": "left", "crop": [646, 199, 595, 280]},
           {"view": "top", "crop": [40, 637, 537, 575]},
           {"view": "back", "crop": [672, 773, 541, 276]}],
 "path": "views.png", "background": "#ff00ff", "tolerance": 90,
 "yawStep": 3, "yawRange": 15, "size": 64}
```

Over MCP the views may be left out: a top-level `path` alone reads the
sheet's 2 x 2 layout as `measure_sheet` does (`{"path": "views.png",
"background": "#ff00ff", "yawStep": 3}`).

An image-to-3D mesh also comes in tilted a few degrees off level, which no
axis-aligned turn fixes. `import_mesh` `orient: "upright"` stands it level
from its shape alone, with no sheet: up is the thinnest principal axis of
the vertices (as `upAxis` and `rotation` place them), signed so the form
narrows upward (the third moment along it is positive, as for a dome; when
that is too small to say, the sign nearer the file's up), and the end of
the long level axis whose cross-section stands taller (the vertices beyond
its 92nd percentile against those below the 8th) is the head, turned to
−Y. Up moves at most `maxTilt` degrees (default 40) from the file's up: a
fish is thinner side to side than top to bottom, so its thinnest axis lies
flat and a larger tilt would lay it on its side. Two principal spreads
within 8% of each other do not pick an axis, so a round toad keeps the
file's up (`keptUp`) or yaw (`keptYaw`). The turn is folded into `rotation`
before voxelizing, like the views search; the reply's `orientation.upright`
gives `up` (in the file's frame), `spread`, `skew`, `headRise`, `keptUp`,
`keptYaw`, `rotation`, and `axes`. The head rule suits a creature whose
head end stands taller (a turtle, a toad, a slug); a fish's tall tail fin
can win it, so turn a fish with the views. `{"upright": true, "maxTilt":
40, "path": "views.png", ...}` does both: the mesh is stood up first, then
only its yaw is searched against the sheet (`turns` `upright`).

```json
{"path": "turtle.glb", "size": 64, "anchor": "bottom", "orient": "upright"}
{"path": "toad.glb", "size": 28, "orient": {"upright": true, "path": "views.png", "background": "#ff00ff", "yawStep": 5}}
```

`froxel run orient_to_views` runs it on a `.vox` from a JSON file like that one, and
`froxel run import_mesh --orient` (a JSON object, or `upright`) on a mesh.

#### Terraces

A smooth mesh voxelized on a gentle slope comes out as contour terraces:
one-cell steps running in long even bands, which read as stripes on a
shell or a boulder. `deterrace` takes them out in one of two ways.

`mode` `blocks` (the default) re-quantizes the object into cubes of `size`
cells (2, 3, or 4) on a grid through `origin` (default `[0, 0, 0]`). A cube
is solid when at least `fill` of its cells are (default 0.5), and its cells
then take its most common slot, so every step is `size` cells tall: the
chunky look of a concept drawn in cubes. A cube whose decision would move
the surface more than `tolerance` cells (default `size`; Chebyshev distance
to the nearest cell of the original that agrees) is left as it was, so a
thin part (a tail, a horn) survives a tight tolerance; `kept` counts them.

`mode` `stagger` keeps the cell size and breaks the bands instead. It works
on the top surface, each column's highest cell: where a column stands one
cell above a face neighbour, the edge of that step moves by one cell, the
low side up or the high side down, in teeth `run` cells long. A
checkerboard of `run`-cell squares, from a seeded phase per height, says
which, so teeth along a step alternate out and in whichever way it faces;
`jitter` (default 0.3) of the teeth stay in place, never two side by side,
and `seed` picks which. A straight run still longer than `run + 1` is
broken at its middle. No column moves more than one cell.

The reply's `steps` counts the one-cell steps of the top surface and
`longestRun` the longest straight run of them (steps facing the same way
at the same height, side by side along a line), `before` and `after`. An
optional box `x0`..`z1` limits the change.

```json
{"mode": "stagger", "run": 2, "seed": 4}
{"mode": "blocks", "size": 3, "tolerance": 2}
```

`froxel run deterrace` runs it on a `.vox`.

#### Cleaning up colours

An image-to-3D texture voxelizes into a score of slots a shade or two apart,
scattered cell by cell: an SF3D toad comes in with 20 to 50 noisy oranges.
`reduce_palette` cleans the active object's colours in two passes, with no
cell added or removed.

The reduction, `colors` N, clusters the object's colours into N: median cut
then k-means in the Oklab perceptual space, each slot weighted by its
surface cells (the interior is not seen). A small but distinct colour (an
eye, a mouth, a nostril) would melt into a big cluster, so the accent guard
keeps up to `maxAccents` (default 4) of them a slot of their own when they
hold at least `minShare` (default 0.002) of the surface and lie further than
`contrast` (an Oklab distance, default 0.12) from every cluster; `accents:
false` turns it off. Each cluster takes over in place the commonest of its
slots that no cell outside the call uses (so the palette does not grow),
or else a free slot; `recolored` and `newSlots` in the reply list them.
`palette` instead snaps every colour to the nearest of a list of slots or
`#rrggbb` colours (a colour not yet in the palette takes a free slot).

The despeckle, `despeckle` passes (default 0; `true` is 1), is a majority
filter on the surface: a surface cell whose slot fewer than `minSame`
(default 2) of its 26 surface neighbours share takes the slot more than
half of them hold. A lone speck or a pair goes; a line one cell wide or a 2
x 2 eye keeps its slot. `protect` lists slots both passes leave alone, and
a box `x0`..`z1` limits the call.

```json
{"colors": 6, "despeckle": 2}
{"palette": [3, 4, "#e8822a", "#3a2a1c"], "despeckle": 1, "protect": [9]}
```

`import_mesh` takes the same options as `clean` (`true` is `{"colors": 8,
"despeckle": 1}`), run over the imported cells before they are written, in
the same undo step; the import's new slots are then taken over in place, so
only the cleaned colours reach the palette. `froxel run reduce_palette` runs it on
a `.vox`, and `froxel run import_mesh --clean true` at import.

#### Checking and repairing a model

`check_model` runs the Model check section's check without the window:
every object, or `object`, checked for being empty or hidden, for parts
that touch nothing (26 neighbours: a shared face, edge, or corner joins
cells), for pockets of empty cells walled in on every side (likely
mistakes) and sealed hollow interiors at least a quarter of the solid
(likely intentional), and with `symmetry` for voxels with no mirror across
the middle of that axis. Each finding has its `text`, its `kind`, the
counts of that kind, and the `repairs` it offers.

`repair_model` applies one of them as one undo step, after a fresh check
of the object, so it never acts on stale findings:

- `remove_stray` erases parts under 8 voxels outside the largest part,
  keeping separate details such as eyes and buttons;
- `keep_largest` erases every voxel outside the largest part;
- `fill_pockets` fills each pocket with the colour most of its walls have.

Look first with `dryRun: true`: it replies with `removed`, `filled`, and
`text` and changes nothing. When no finding offers the repair, nothing
changes either: `applied` is false, `finding` is null, and `text` says what
the check found, so a generator can end with a repair it may not need.

```json
{"name": "check_model", "arguments": {"symmetry": "X"}}
{"name": "repair_model", "arguments": {"repair": "remove_stray", "dryRun": true}}
{"name": "repair_model", "arguments": {"repair": "remove_stray"}}
```

#### Building a scene from the library

`list_library` lists the Model Library's starters, the same the window's
Library and Froxel Space offer, with each parametric model's parameters,
their defaults, and ranges. `insert_library` adds one to the open document
as the Library's Insert voxels does: its visible cells as new static
objects, its colours moved to free palette slots so the scene's own stay
(refused when none is free). `params` builds a parametric model first,
with `set_params` values by name; a value out of range is refused with the
range. `at` stands the model on a cell: the centre of its box in X and Y
and its lowest cell on `at`. Insert one model again with another `seed`, or
another `height`, for variations. The reply's `min`, `max`, and `size` are
the world box of each new object, to place the next one beside it. With
`dryRun: true` it replies the same and inserts nothing, so the size of a
model with given parameters is known before choosing `at`.

```json
{"name": "list_library", "arguments": {}}
{"name": "insert_library", "arguments": {"name": "Clustered Tree", "params": {"seed": 3, "height": 20, "spread": 9, "size": 4}, "at": [20, 14, 2]}}
{"name": "insert_library", "arguments": {"name": "Oak Barrel", "params": {"height": 8, "radius": 3}, "at": [-4, -12, 2]}}
```

Pieces that join, such as fence runs, get a `connector` each with
`set_marker` and `space: "world"`, so the reply's `min` and `max` give its
point directly, and `snap_object` brings one to the other.

A scene for a game is then `check_model`, and `export_mesh` with
`splitObjects` and `objectPivots`: each prop its own node, standing at its
bottom centre, so the game moves and turns it about itself.

#### Cleaning up a generated mesh

An image-to-3D tool models what the concept shows, so a creature comes
with what sits on it or flies around it: a frog riding the shell, moss
tufts, foam splashes. `components` finds the connected parts of the active
object (cells joined by faces with `connectivity` 6, faces and edges with
18, and faces, edges, and corners with 26, the default) and removes or
separates them:

- `op` `list` (the default) changes nothing and replies with `count`,
  `largest`, and `components`, up to 32 parts largest first with `cells`,
  `min`, `max`, and a `seed` cell of each.
- `keep_largest` erases every part but the `keep` largest (default 1).
- `remove_small` erases the parts with fewer than `minCells` cells: the
  floaters.
- `delete`, `move` (by whole cells `offset`), and `split` act on the part
  holding `seed`, which snaps to the nearest solid cell within `reach`
  (default 8). `split` moves it into a new object (`name`, default
  `<object>_part`) or an existing one (`into`), keeping world positions as
  `split_object` does; `copy` leaves it in the source too, `index` names
  the source. A split changes the document, so it is not a `batch` item.

A rider usually touches the body, so it is in the body's part. Give
`anchor`, a cell of the part that stays, and the seed's part is first cut
at its neck: the fewest cells whose removal separates the seed from the
anchor, a minimum vertex cut found by max flow. Cells within `radius`
geodesic steps of either point (default 0.3 of their geodesic distance)
are never cut, so the cut is not the few cells around the seed itself.
The cut cells stay with the anchor, and `cut` reports how many there were;
a part with no neck thinner than 65536 cells is refused.

```json
{"op": "remove_small", "minCells": 40}
{"op": "split", "seed": [30, 22, 41], "anchor": [30, 22, 10], "name": "frog"}
```

`tests/fixtures/examples/cleaned_blockout.rhai` cleans a boulder that came with a snail
and foam bits.

#### Splitting into rig parts

A creature imported or carved in one piece has to be cut into its rig parts
(head, jaw, body, four limbs, tail) before it is bound to bones. `split_parts`
does it in one call, instead of a `split_object` box per part fought into
the corners. `parts` names each part and its seed: `point` (a cell of the
source object, or a world cell with `space` `world`), `points` (several
seeds of one part, such as along a leg), `bone` (that bone's pivot), or
`marker` (a point marker). A seed snaps to the nearest solid cell within
`reach` (default 8); one further off is refused.

Every solid cell goes to the part whose seed is nearest along a path
through the solid: `metric` `geodesic` (the default) runs a multi-source
Dijkstra over the cells, joined by faces, edges, and corners
(`connectivity` 26) or faces only (6), so a jaw seed does not take the
cheek across the mouth and a leg ends where it meets the body. `metric`
`euclidean` takes the straight-line distance; it is also the fallback for
cells no path reaches (`unreached` counts them). A part's `planes`
`[{normal, at}]` keep it on the side its normal points to (cells whose
centre `c` has `(c - at) . normal >= 0`; `at` is a cell like `point`): its
wave stops at the plane, to cut a neck or a tail root at a set place.

Each part is written as its own object at world `[0, 0, 0]` with its cells
in world cells, the [hand-sculpting](hand-sculpting.md) rig convention, so
`add_bone` pivots read straight off the cells and `bind_object` needs no
cell moves. An existing object of a part's name is replaced and moved to
`[0, 0, 0]`. The source (`object`, default the active one) is removed unless
a part has its name or `removeSource` is false. `bind` (default true) binds
each part to the bone of its name when there is one, so seeding by `bone`
then `place_joints` rigs it.

```json
{"parts": [
  {"name": "body", "point": [16, 20, 12]},
  {"name": "head", "point": [16, 2, 18]},
  {"name": "jaw", "point": [16, 1, 10], "planes": [{"normal": [0, 0, -1], "at": [0, 0, 12]}]},
  {"name": "tail", "points": [[16, 40, 8], [16, 46, 6]]},
  {"name": "leg_fl", "point": [6, 8, 1]}, {"name": "leg_fr", "point": [26, 8, 1]},
  {"name": "leg_bl", "point": [6, 32, 1]}, {"name": "leg_br", "point": [26, 32, 1]}
]}
```

`froxel run split_parts` runs it on a `.vox` from a JSON file of its arguments.
`tests/fixtures/examples/split_critter.rhai` cuts a made-up critter into eight parts.

`column_relief` breaks a cliff face into columns for a fractured cliff.
`facing` is the face's outward direction along x or y (`+x`, `-x`, `+y`,
`-y`, or a vector such as `[0, -1, 0]`). The face is found in the box's
cells: for each step along it, the frontmost solid cell of every row from
the box's bottom up to `crown` (default the highest solid cell in the box),
and the median of those, so a ledge does not pull it forward and a swept,
curved wall gives a curved face. Walking along the face, each column takes
a width from `width` ([6, 12], 1..=64), stands `out` cells in front of the
face ([1, 4], 0..=16), and ends at `crown` plus a value from `top` ([-8, 4],
-256..=256). It fills empty cells with `palette` from `depth` cells behind
the face (3, 1..=16) to its front, from the box's bottom to its top. With
`lower` (the default), a column that ends below the crown cuts the wall
above it, `depth` cells back from the face, so the crown is uneven; `lower`
false only adds cells. A step with no wall gets no column. Writes stay
inside the box and out of `exclude` boxes. Run it after `sweep` and before
`joints` and `weather`, which then cut and chip the columns too.

`joints` splits the solid cells of the box into stones and removes the cells
on the boundary between two stones, `width` cells wide (1..=3, default 1),
down to `depth` cells under the surface (1..=16, default 2), so the gaps are
real. Whether a cell is on a joint is decided where it meets the surface and
the cut runs straight in from there; a boundary that runs along the surface
is skipped, so a face never peels off in a layer. The solid cell at the
bottom of each gap takes `dirt` when given. `pattern` `columns` splits the
box into vertical columns of random widths (seen from above, the cells of a
jittered grid `spacing` wide) with a bed joint every `course` cells or so,
for fractured limestone. `courses` lays horizontal courses `course` cells
high, each split into blocks `spacing` long whose joints shift from one
course to the next, a running bond; it follows a curved wall. `cracks` is an
irregular network between jagged pieces `spacing` across, `density` (default
0.8) of their boundaries cracked. `spacing` defaults to [4, 9], [6, 11], and
[6, 11]; `course` to [10, 24] for columns and [3, 5] for courses. `only`
limits the cut to some slots, so moss or plants added before stay. The same
`seed` gives the same joints.

`weather` reads the shape as it is when called. An edge or corner cell
(exposed on two sides that are not opposite) starts a chip with chance
`chip` (default 0.15; corners up to twice that), which takes up to
`chipSize` exposed cells (1..=8, default 2) in an irregular chunk. A flat
face cell (exposed on one side) starts a pit with chance `pits` (default
0.02), a dent `pitDepth` cells deep at most (1..=4, default 1), half of
them two cells wide. Every solid cell a chip or pit uncovers takes `broken`
when given: a slightly darker stone, about 0.9 x, not dirt. Then the
remaining exposed cells take `noise` slots in soft patches `noiseScale`
cells across (default 3) with a little speckle, `noiseDensity` of them
(default 0.35); give a few tones within a few units of the stone so it does
not look blotchy. `only` limits it to some slots. The same `seed` gives the
same result.

`bark` cuts bark into wood along its grain, for trunks, branches, roots,
and logs; use it instead of painted stripes, which read as a pipe with a
stripe. The grain runs along `axis` (`x`, `y`, `z`, or a vector, through
the middle of the box's solid cells) or along `points`: the same points as
the `fill_tube` or `sweep` that made the wood (`[x, y, z]`, and a tube's
radius or a sweep's twist and scale, which are ignored), with the same
`curve`, so the plates follow its bend. The surface is unrolled around the
grain. Columns of plates `width` cells wide ([3, 6], 1..=64) tile the way
around and wander a little; each column is split into plates `length`
cells long ([8, 20], 2..=256) whose ends sit at other heights than the next
column's, as on a real trunk, and narrow toward their ends. The fissures
between columns are cut `depth` cells into the wood ([1, 2], 1..=4), plate
ends and cracks the smaller depth, and the cell at the bottom of each takes
`dirt` when given. `cracks` (default 0.25) of the plates have a crack part
way across. Each plate takes one of `palettes`, never the slot of the plate
before it, so the tone changes plate by plate. End grain, faces looking
along the grain such as a log's cut end, is left alone, and so is the
inside of a hollow: a cell open toward the grain's axis is never cut, so
bark a hollow log after carving it and a thin wall keeps its inner layer. `only` limits it to
the wood's slots. The same `seed` gives the same plates.

A flat or gently curved plate, such as a deck, a plank, or a wall, has no way
round. When the section across the grain is at least three times as wide as it
is deep and most of its surface does not face away from the axis, the columns
run across the width from rim to rim, with no fissure along the rim. A plate
at least `2 * depth + 1` cells thick is cut on both faces. A thinner one is cut
from one face, the freer one, or the upper one when both are free (on a
standing plate, the one toward the positive axis); its fissures stop one cell
short of the back, where `dirt` goes, and the back is left as it is. A plate
one cell thick only takes its plate tones. Round wood stays as it was.

`warning` in the reply says why when a shape could not be cut: nothing in the
box to act on, most of the surface being end grain, most of it facing the
axis, one cell thick, or no fissure landing on the wood at this `width` and
`length`.

`cavity_tint` gives depth by shading. Each exposed cell of the box counts
the solid cells in a ball of `radius` around it (1..=4, default 2), a
curvature or ambient occlusion estimate: a flat face has about half the
ball solid, a crevice, fissure, or the crook of a root more, a ridge or a
corner less. A cell more concave than `dark` (0 a flat face, 1 a closed
pocket; default 0.12) takes a darker slot; with `lighten`, a cell more
convex than `light` (0 a flat face, 1 a lone spike; default 0.25) takes a
lighter one. `pairs` names them per slot, `[slot, darker]` or
`[slot, darker, lighter]` (0 leaves that tint out; slots without a pair
stay). Without `pairs` each slot gets shades of its own colour, `darken`
(default 0.72) and `brighten` (default 1.18) times it, with its material,
in a slot that already holds exactly that shade or the highest free slot
(one no cell of any object uses); the reply's `shades` lists the slots it
made, and the palette changes are part of the same undo step. Run it after
`bark`, `joints`, or `weather`, and before `moss`.

### Outlines

`fill_polygon` fills a flat-sided shape from its outline instead of a
`set_voxels` list: a closed polygon of `points` in one axis plane, extruded
straight through a range of depths along the axis the plane leaves out.

| `plane` | A point is | Extruded along |
|---|---|---|
| `xy` | `[x, y]` | z, from `from` to `to` |
| `xz` (default) | `[x, z]`: a front view, z up | y |
| `yz` | `[y, z]`: a side view | x |

Each point is the centre of a local cell (fractions are allowed), in order;
the last joins the first. A cell is filled when its centre lies inside the
outline or on it, and every cell an edge passes through is filled too, so a
steep, thin, or one-cell-wide outline (a blade, a mast stay) stays
connected. `from` and `to` are inclusive and may come in either order; equal
gives a one-cell-thick plate, such as a sail. `palette` `0` erases, a
slanted cut through what is there; `mode`, `mirror`, and `space` work as on
the other fills (with `space` `world`, the points move by the object's
position on the plane's axes, `from` and `to` on the third). At most 1024
points, and the outline's box times its depth at most 2000000 cells.

A gable roof two cells thick, run along y from -1 to 14 over a house 17
cells wide whose walls are 8 high:

```json
{"plane": "xz", "points": [[-1, 7], [8, 16], [17, 7], [17, 8], [8, 18], [-1, 8]], "from": -1, "to": 14, "palette": 3}
```

A triangular sail in the yz plane, one cell thick at x 4:

```json
{"plane": "yz", "points": [[0, 2], [0, 20], [9, 3]], "from": 4, "to": 4, "palette": 7}
```

### Blended shapes

`blend_shapes` builds an organic form from simple shapes that melt into
each other like clay, where `fill_ellipsoid` and `fill_rounded_box` calls
stick together as separate balls and bricks and smoothing afterwards only
blurs them. Every shape is a signed distance field (negative inside, in
cells), and the list is combined in order: a `union` takes the smooth
minimum of the result so far and the shape, a `subtract` carves the shape
softly out of it, an `intersect` keeps only what is inside the shape. `k`
is the width of the fillet in cells, per shape or for the call (default 3):
0 is the hard union, 2 to 6 melts a head into a body, a leg into a haunch.
A cell is filled when the blended distance at its centre is at most `grow`
(default 0; above 0 thickens the whole form). A whole-number point is the
centre of that cell, as for `fill_tube`.

| Shape | Keys |
|---|---|
| `sphere` | `center`, `radius` |
| `ellipsoid` | `center`, `radii` `[rx, ry, rz]` (or `radius`), `rotate` |
| `box` | `center`, `size` `[sx, sy, sz]` (full extent in cells), `round` (edge radius), `rotate` |
| `capsule` | `from`, `to`, and `radius`, or `radii` `[r0, r1]` for a taper; or `points` `[[x, y, z, r], ...]` (1..=64) for a bent, tapering limb |
| `torus` | `center`, `radius` (to the middle of the ring), `thickness` (the ring's own radius), `rotate`; the ring lies across z |

`rotate` is `[x, y, z]` degrees about the shape's centre, x first, then y,
then z (a number turns about all three). Every shape takes `op`, `k`, and
`palette`; the first must be a `union`, and a union needs a `palette` (or
the call's). Lengths and radii are above 0 and at most 4096 cells; at most
256 shapes.

Colour: `colors` `nearest` (the default) gives a filled cell the slot of the
union shape it is deepest inside, so seams fall halfway through the fillets;
`last` the last listed union shape whose own body holds it (else the
nearest), so eyes, buttons, and spots listed after the body keep their
colour where they sink into it. `seam` (0..=32, with `nearest`) dithers the
boundary between two slots over that many cells, by `seed`. A `subtract` or
`intersect` shape with a `palette` paints the cells along its cut (within
0.6 + k / 8 cells of its surface): a dark mouth line in a softly carved
groove.

Only the shapes' box grown by `k` is evaluated (at most 16000000 cells;
pass all of `x0`..`z1` to clip it), and at most 2000000 cells are filled.
`mode` `replace` (the default), `empty`, `paint`, or `intersect` (erase the
solid cells outside the blend), as the fills. `mirror` blends the whole list
again across the plane, so one arm or one eye is drawn once (not with
`intersect`).

```json
{"name": "blend_shapes", "arguments": {"k": 4, "colors": "last",
  "mirror": {"axis": "x", "at": 0.5},
  "shapes": [
    {"shape": "ellipsoid", "center": [0, 1, 9], "radii": [10, 12, 8], "rotate": [-15, 0, 0], "palette": 1},
    {"shape": "ellipsoid", "center": [0, -7, 17], "radii": [9, 7, 5.5], "palette": 1},
    {"shape": "sphere", "center": [4.5, -8, 21.5], "radius": 3, "palette": 2, "k": 1.5},
    {"shape": "capsule", "points": [[6, -6, 10, 3], [8, -11, 4, 2.2], [8, -13, 1, 2]], "palette": 1},
    {"shape": "box", "center": [0, 0, 30], "size": [80, 80, 61], "op": "intersect", "k": 0},
    {"shape": "capsule", "from": [-7, -12, 15.5], "to": [7, -12, 15.5], "radius": 0.8, "op": "subtract", "k": 1.5, "palette": 3}
  ]}}
```

`froxel run blend_shapes --args blend.json --out out.vox [--input in.vox]` runs it from
the command line (a new document without `--input`).
`tests/fixtures/examples/blob_snowman.rhai` builds a snowman from it.

### Radial relief

`radial_relief` cuts regular, shallow, sloped recesses repeated `count`
times evenly round an axis, for architecture and turned or coopered
pieces, where `surface_stroke` would cut one flat groove at a time.
`axis` (`x`, `y`, or `z`, default `z`) runs through `center`, `[a, b]` as
the two other coordinates in x, y, z order (cell centres are whole
numbers); without it, through the middle of the solid's extent in the box
and range. The range along the axis is `from` to `to`, by default the
solid's extent; box corners `x0`..`z1` are each optional, so `z0` and `z1`
alone bound a column's height, and writes stay inside them.

- `kind` `flutes`: grooves along the side of a column, pilaster, vase, urn,
  or barrel. Each slice's outline is traced through its outermost cells
  and the flutes are spaced evenly along it, so a square shaft gets as
  many per face and a round one evenly by angle, and every cell is placed
  by the nearest point on the outline, so flutes keep their place on a
  face instead of drifting toward the corners. A square shaft of side `s`
  has `4 (s - 1)` surface cells round, so `2 (s - 1)` flutes (14 on an 8
  by 8 pillar) alternate flute and ridge all the way round; other counts
  give an uneven rhythm, with a flute too narrow to cut a cell carried by
  its shade alone. Each flute is `width` cells across (default 0.6 of the
  pitch, the outline's length over `count`), and over `fade` cells
  (default the width, at least 2) from each end it narrows and shallows:
  `ends` `round` (a cupped end, the default), `taper`, or `square`.
- `kind` `gores`: the segments of a dome between two meridian lines dish
  toward their middle while the ribs between them, `ribWidth` cells wide
  (default 2, which keeps a rib whole down a steep side), stay proud. The
  gores fade out toward the crown, where the segments narrow to nothing,
  and over `fade` cells (default 6) from the foot, `from`. The dome's
  centre is the centre of a sphere through its foot circle and its top.

`phase` turns the pattern in degrees (for flutes a share of the outline's
length, 360 a whole turn; half a pitch is `180 / count`); at 0 a ridge or
rib lies at angle 0 (+x for axis `z`). `profile` `u` (round-bottomed, the
default), `v`, or `flat` (a flat floor over the middle half, sloped sides)
is the section; `depth` (0.5..=4 cells, default 1) is its deepest point,
measured in from the outer surface along the outward direction (straight
out from the axis for flutes, out from the dome's centre for gores). A cell
is cut when the recess floor lies a quarter cell below its centre.

Because cells can only step, the slope is carried by colour too. `shade`
(default `true`) tones the floor cells left open in the middle of each
recess and `light` (default `false`) the slope cells by the ridges: a slot,
`true` for a shade of each cell's own slot (`darken`, default 0.72, and
`brighten`, default 1.18, times its colour, with its material, in free
slots from 255 down as `cavity_tint` makes them, reused on later calls), or
`false`. `ribs` paints the lines between recesses (a dome's ribs, a
column's fillets) with a slot, and `ribHeight` (0..=4) raises them by that
many cells, straight out. `only`, `exclude`, and the box keep other cells
whole. `jitter` (default 0, since architecture is regular) varies each
recess's depth and place by that share, from `seed`.

The reply holds `cells` (surface cells the recesses and ribs cover),
`recesses` (those that cut or toned a cell), `removed`, `painted`, `added`
(raised rib cells), `shades`, and a `warning` when nothing matched. One
undo step with the palette. `froxel run radial_relief --args relief.json --input
in.vox --out out.vox` runs it on a file. `tests/fixtures/examples/fluted_column.rhai`
and `tests/fixtures/examples/gored_dome.rhai` use it.

`planks` lays a deck, floor, or dock of separate boards, instead of dozens of
`fill_box` and `carve` calls or painted stripes. The boards cover the inclusive
rectangle `x0`, `y0`, `x1`, `y1`, with their top layer at `z` and `thickness`
layers ([2], 1..=16), running along `axis` (`x` or `y`). Rows `width` cells wide
([3, 6], 1..=64) tile the rectangle across the axis; each row is split into
boards `length` cells long ([8, 20], 2..=256). A row's first and last boards are
sawn pieces, so they may be shorter, and the last may run over by what no
further joint has room for. Between rows and at end joints is a gap of `gap`
cells (a number or `[min, max]`, default 1, 1..=8), empty down through every
layer of board, with a `dirt` cell under it; without `dirt` that cell stays as
it is, so a gap over nothing is open. An end joint keeps clear of those of the
rows beside it; a board gives way by a few cells rather than line up.

`palettes` are at least two different board tones, ideally three or more close
ones. Each board takes one, never that of the board before it in the row and as
seldom as it can that of the boards beside it, and a row with room for a joint
always has one however long `length` is, so no layout runs as one uniform
stripe. `ragged` (0..=1, default 0, about 0.3 for old wood) is the chance per
cell across a board's end that it is cut back 1 or 2 cells. `dark` is the slot
of a few dark cells in the top layer: `nails` of the boards (default 0.25) have
a nail near each end, and `knots` (default 0.15) a knot along the middle; without
`dark` there are neither, and passing `nails` or `knots` is an error.

Every cell of the rectangle takes a board or a gap, solid or not, so boards
paint what was there and gaps cut it. To fit a curved hull, fill its deck to the
outline in one slot and pass that slot as `only`: only solid cells of it change,
and only columns holding one get dirt. `exclude` boxes stay as they are, such as
a hatch. The same `seed` gives the same boards.

```json
{"name": "planks", "arguments": {
  "x0": 0, "y0": 0, "x1": 71, "y1": 31, "z": 14, "axis": "x",
  "palettes": [3, 4, 5], "dirt": 6, "dark": 7, "length": [10, 24],
  "ragged": 0.3, "nails": 0.3, "knots": 0.2, "seed": 3}}
```

![tests/fixtures/examples/plank_dock.rhai in the fast preview: separate boards of three tones, staggered end joints, dark gaps, ragged ends, nails and knots, and a hatch left whole](images/plank-dock.png)

`foliage` builds a tree crown the way pixel-art broadleaf trees are drawn:
many separate leaf clumps with sunlit tops, darker undersides, and dark gaps
between them, instead of one smooth blob of `fill_ellipsoid` calls. The
crown volume is `ellipsoids` (`[x, y, z, radius]` or
`[x, y, z, rx, ry, rz]`), `boxes` (`[x0, y0, z0, x1, y1, z1]`), up to 64
shapes, and `from`: the existing cells of those slots, so a crown already
sculpted can be re-clustered (its cells that no clump or core keeps are
removed). Clump centres are packed over the volume's surface with
Poisson-like spacing: no two closer than 0.6 times the sum of their radii
plus `gap` cells (default 1), height counted over `flatten`. Each clump is
an ellipsoid of a radius from `size` ([3, 6] cells, 1..=32), `flatten`
(default 0.7) as tall as it is wide and a little flatter underneath,
turned at random about Z, sunk a third into the volume so it bulges out of
it, with a leafy outline moved in and out by `ragged` (default 0.4). A cell
belongs to the clump it lies deepest in. The volume one cell under its
surface takes `core` (default the first of `palettes`), so the gaps show
dark and nothing is see-through; cells inside the crown take it too.

`palettes` are 1 to 8 leaf slots from the darkest to the lightest (shade,
mid, light, sunlit tips). A clump is shaded as one piece: its own light
comes from its height in the crown and how the crown faces `sun` there
(default `[-0.35, -0.45, 1]`, high at the front left), varied a little per
clump; inside it each cell's tone follows the way the clump's own surface
faces the sun, so the top is light and the underside dark, and a cell
beside another clump's is darker, a seam. `light` and `dark` (0..=2,
default 1) set how far tones reach toward the last and the first slot.
There is no per-cell colour noise. `masses` (0..=16, default 0) spreads
that many lobe seeds over the surface; each clump joins the nearest, takes
some of its tone, and near the border between two lobes sinks `groove`
cells deeper (default 2), shrinks, and darkens, and the core under the
border is cut back, so the lobes read as separate masses.

Only empty cells and cells of the crown's own slots (`palettes`, `core`,
`from`) are written, never a `protect` slot, so trunk and branches stay
whole and show through the gaps; `exclude` boxes keep a space open, such
as in front of the trunk. The box is optional: without it the writes stay
inside the shapes and `from` cells grown by room for the clumps to bulge.
Slots keep their motion: give the leaf slots and the core the same sway.
The same `seed` gives the same crown; at most 4096 clumps.

```json
{"name": "foliage", "arguments": {
  "palettes": [3, 4, 5, 6, 7], "core": 3,
  "ellipsoids": [[1, 0, 30, 15, 13.5, 9], [-7, 4, 34, 9, 9, 7], [7, -4, 34, 9, 8, 7]],
  "size": [3, 5], "gap": 1, "flatten": 0.7, "ragged": 0.4, "masses": 4, "seed": 3}}
```

![tests/fixtures/examples/clustered_tree.rhai in the fast preview: separate leaf clumps with sunlit tops, dark undersides, and the dark core in the gaps](images/clustered-tree.png)

`moss`, `algae`, and `vines` grow on the exposed faces of the solid cells
in the box whose face passes the filter: `faces` (`top`, `side`, `bottom`,
`all`, or a list), `facing` (only faces whose outward normal points within
60 degrees of a direction, such as `[0, -1, 0]` for the front), and `band`
(only cells with z in `[low, high]`). `only` limits the host cells to some
slots, usually the stone. `amount` and `noise` set how much grows and how
ragged it is (0 smooth patches, 1 speckle); the same `seed` gives the same
growth. `layer` `grow` adds the plant on the empty side of each face and
writes only empty cells; `paint` recolours the surface cells. The caller
gives the plant slots and their motion: set `set_palette` `motion` `sway`
on vine slots, rising from the anchor (about 0.1) to the tip (about 1), and
leave moss and algae still. At most 400000 cells per call.

- `moss` (default `faces` top and side, `amount` 0.5, `layer` grow) caps
  the tops that pass in soft patches, a second or third layer where it is
  densest (`thickness` 1..=3), and runs curtains down the side faces below
  a capped top edge: `curtains` (default 0.3) of the edges, `length` [2, 8]
  cells, neighbouring columns starting together and ending raggedly.
  `palettes` are picked in patches.
- `moss` with `style` `cushions` (default `amount` 0.45) grows separate
  cushions instead, so it never forms a continuous band. A cell takes moss
  where its surface normal faces up (or `facing`) by at least `exposure`, a
  cosine (-1..=1, default 0.35: the upper part of a log; 0 its upper half,
  0.7 its crown). Seeds are picked in a stable random order; each cushion
  grows over the neighbouring exposed cells out to a ragged radius from
  `size` ([2, 5], 1..=16) and stays `gap` cells (1..=8, default 2) from
  every other, until `amount` of the exposed cells is covered. In `layer`
  grow a cushion is a low dome, `thickness` (1..=4, default 2) at its
  middle, and `drapes` (default 0.25) of its edges over a drop hang a drape
  `length` cells long ([2, 6], 1..=32) that runs down the side, stepping
  out where the wood bulges, and hangs free below an overhang. Each cushion
  takes one of `palettes`, a step lighter or darker in patches. The reply
  has `cushions` and `drapes` instead of `curtains`.
- `algae` (default `amount` 0.9, `layer` paint) covers the faces inside
  `band` (the box's height without one) densest at its bottom and thinning
  to nothing at its top in noisy clumps, stone peeking through.
  `palettes` go from the bottom of the band to its top.
- `vines` (default `faces` side, `amount` 0.08) starts a strand beside
  `amount` of the top edge cells whose side passes, and lets it fall
  through empty cells for `length` [4, 16] cells, wandering a little along
  the edge with `noise`, until something solid is below. `palettes` are
  graded from the anchor to the tip; `blooms` puts a bloom cell beside a
  strand cell with chance `bloomChance` (default 0.06).

`smooth` reads each cell's 26 neighbours inside the box (cells outside it
are read, never changed). An empty cell with at least `fillAt` solid
neighbours (default 17) is filled with the colour most of them hold; ties go
to the colour more face neighbours hold, then the lower index. A solid cell
with at most `removeAt` solid neighbours (default 9) is removed. The
defaults fill single-cell pits and inside corners and remove single-cell
spikes and outside corners; flat faces and straight edges stay. `fillAt` 14
and `removeAt` 12 also round edges. `fillAt` 27 never fills, `removeAt` -1
never removes. Each pass reads the one before; `iterations` (1..=8) stops
early when a pass changes nothing. Features one cell thick (a twig, a thin
wall) have few neighbours and are removed, so keep them out of the box.

`set_palette` takes either one slot (`index` with `color`, or `r`, `g`, `b`;
optional `a`) or `entries`: an array of those objects, at most 256. Pass one
form or the other, not both. `color` is a hex string, `"#rrggbb"` or
`"#rrggbbaa"` (the `#` may be left out), or `[r, g, b]` or `[r, g, b, a]` in
0..255, as `background` and a legend take colours; give it or `r`, `g`, `b`,
not both. `a` sets the alpha of a six-digit `color` and is refused beside an
eight-digit one.

```json
{"entries": [{"index": 2, "color": "#5c6838"}, {"index": 3, "color": "#685c32"}, {"index": 9, "color": "#78c8ff60"}]}
``` Optional `motion` is `none`, `sway`, or `bob`. Optional
`motionAmount` (formerly `motion_amount`, still accepted) is a number from 0 to 4. Omit either field to leave it.
A call that changes nothing does not push undo. Motion is stored on the
slot's material and is one undo step together with the color.

`inspect_document` returns:

- `path`, `activeObject`, `objectCount`, `voxels` (every object)
- `bounds` of every object in world space and `activeBounds` of the object
  being edited (`null` when empty). Each box is `{min: [x,y,z], max: [x,y,z]}`
- `unsynced` (always false; edits are already in the window), `canUndo`, `canRedo`
- `objects`: `index`, `name`, `hidden`, `active`, `model`,
  `voxels`, local `bounds`, world `position` `[x,y,z]`, and `translation`
  (the same three integers as `position`). `bone` is the bound bone name, or
  null. `bounds` is local cells; add `position` for the world box.
- `palette`: an object keyed by palette index (`"12": "#rrggbbaa"`) with the
  slots some cell of any object uses, hidden objects included. A slot that is
  not listed is unused. `fullPalette: true` lists all 256 slots, `"0"` first
- `motion`: an object keyed by palette index (`"36": {kind, amount}`) with
  only the slots whose motion is not the default `none` at amount 1, so a
  still document has `{}`. `kind` is `none`, `sway`, or `bob`. `amount` is
  0..4 and defaults to 1. `none` is still

`screenshot` returns a text block with `width`, `height`, and `path`, plus
an MCP `image` block (`image/png`). `path` also writes that file. Omit it to
keep the picture only in the reply. A rectangle is measured in window
points from the top-left of the client area, not the title bar. On a retina
display the PNG is larger than the point size. A rectangle outside the window
is an error.

`ui_inspect` describes the previous frame. `window` is the client area.
`regions` lists the tool buttons, Add/Remove/Paint, the outliner New,
Duplicate, and Delete buttons, the sliders, the palette cells, the
Model/Object and Edit/Render chips, and the viewport. Desktop navigation
includes workspace buttons such as `workspace.scene`, tabs such as
`inspector.generate`, and visible section headers such as
`section.terrain::terrain`. Use `ui_click` with their IDs, then inspect
again after the next frames to find newly exposed controls. On touch layouts
use `mobile.inspector` to toggle the dock or sheet and `mobile.scene` for
files and objects. Each region is `id`,
`label`, `x`, `y`, `width`, `height` in window points from the top-left of
the client area. The reply also includes `tool`, `toolMode`, `editorMode`,
`renderMode`, `activeObject`, `voxels`, and `status`.

`ui_click` takes a region's `id`, or `x` and `y` in those same points. With
an `id` the click lands on that control wherever it is now (its centre, a
point `x`, `y` inside it, or for a slider `value` along its track, so
`{"id": "slider.tree-depth", "value": 4}` sets 4), and a redraw that moved
the control does not send it astray; an `id` that is not on screen is
refused. With only a point it activates the topmost region that contains
it. Items of an open drop-down (`op.generate.kind.conifer` once the
Generator box is open) come before whatever lies under them, and picking
one closes the drop-down. A hit on the viewport is a press and release
of the active tool. A hit on a slider sets that slider from how far `x` is
along the track. A hit on a palette cell selects that slot. A point on no
region gets a real pointer press and release in the next two frames, so any
widget there (a checkbox, a combo box, a button) is clicked; the reply is
`pointer` `[x, y]`. A request the window has not taken within 5 seconds,
with no frame drawn meanwhile (the window is hidden, minimised, or covered),
is withdrawn and answered with `state` `not-run`: it does not run later
when the window shows again, so it is safe to send again. Both tools need the connected window; headless they fail
like the screenshots.

`render` path-traces every visible object and writes a PNG. It does not need a
window. `width` and `height` are 1..4096, at most 4096 × 2048 pixels in
all, and default to 256 × 256. Pass only one of them and the other follows
the shape of the framed model at the angles of the call, so `width: 2048`
on a long log gives a wide, short picture. `samples` is 1..128 and
defaults to 16. `bounces` is 0..8 and defaults to 4. `seed` defaults to 1.

The camera orbits at `yaw` (default 30 degrees) and `pitch` (default 25,
−90..90) and is fitted to the subject: it slides and backs off until every
corner of every posed visible cell is inside the picture, with `margin`
(default 0.05, 0..0.45) of the width and height left empty on each side,
and the silhouette centred. Perspective fits the near end, which looms
larger, as well as the far one. Hidden objects are left out of the fit.
`target` picks the subject: `all` (the default), `active` (the active
object), an object index, or `{"min": [x, y, z], "max": [x, y, z]}`, an
inclusive box of world cells to frame a part. Other visible objects are
still drawn. `zoom` (0.01..100, default 1) magnifies the fitted frame: 2
is twice as large and crops the subject. `distance` (greater than 0, at
most 100, default 1) multiplies the fitted distance; below 1 is closer.
Yaw 0 puts the camera on the +X side of the target, looking toward −X. A
model whose face points along −Y is face-on at yaw −90. `orthographic`
defaults to false; true uses parallel rays, fitted the same way. `pose` is an optional map of bone name to quaternion
`[x, y, z, w]` or `{rotation, scale, offset}` (see `set_pose`), applied on top of
the bind pose for this still only. The
window's preview pose and the bind rotation are unchanged when the call
returns. `showBones` defaults to false; true draws joint points and parent
links on the PNG after tonemapping. `views` is a list of
`{yaw, pitch, path}` or `{view, path}`. The required `path` is still
written with the top-level yaw and pitch, and each view is an extra PNG.
With views, every picture of the call shares one centre (the middle of the
subject's bounds) and the farthest fitted distance, so the subject keeps
its scale from view to view. An empty `views` list is an error. The file is ACES tonemapped.
`denoise` defaults to true. `denoiser` picks which: `auto` (the default)
is Open Image Denoise (OIDN, the neural denoiser of Blender Cycles) when its
library loads, else the edge-aware 3 × 3 filter; `oidn` asks for OIDN and is
an error without it; `filter` is the edge filter. OIDN runs on the finished
frame, guided by the first-hit albedo and normal averaged over the same
samples as the colour (antialiased, the hit mean on a background's rim),
with `cleanAux`. Those guides are noise-free in a voxel scene (smooth glass
is looked through), so they are prefiltered by OIDN only when `aperture` is
above 0. OIDN runs on its GPU device where it has one (Metal on Apple
silicon, CUDA, HIP, SYCL), else the CPU, and a `frames` or `turntable`
sequence keeps its filters from frame to frame. `denoiseQuality` (the Render
panel's Quality) picks OIDN's network: `high` (the default), `balanced`, or
`fast`, which takes about half the time with a little less fine detail (a
Moto G(6) CPU: 640 × 480 in 3.9 s against 7.5 s, 1280 × 720 in 11.7 s against
23.5 s); `balanced` differs from `high` only on a GPU device. The library is
loaded at run time from `FROXEL_OIDN` (a folder or the file), beside the
binary, its `lib/`, the app's `Contents/Frameworks`, `../lib/froxel/lib`
(the Linux packages), `../lib/froxel`, or the system's library path. Every
build on a CPU OIDN supports ships it: the macOS app (Developer ID and Mac
App Store), the Windows x64 and arm64 zips and MSIX packages, and on Linux
x86_64 and aarch64 the tarball, the deb and rpm, COPR, the AUR, Homebrew,
Gentoo, the Snap, and the Flatpak (the arm64 and aarch64 builds carry an
OIDN built from source, `tools/build_oidn.py`, since OIDN releases none for
them; Linux riscv64, Windows x86, and FreeBSD have no OIDN, and there a
system package of it, such as Nix's, is loaded by name). The Android and iOS
apps leave it out to stay small: `tools/build_oidn.py` builds it for them,
and with `OIDN_ANDROID` or `OIDN_IOS` (the release's `mobile-oidn` input) the
APK carries it under `lib/<abi>/` and the iOS app as
`Frameworks/OpenImageDenoise.framework`, where Froxel loads it. `python3
tools/fetch_oidn.py <folder>` fetches it for a build from source (on Linux
aarch64 and Windows arm64, `tools/build_oidn.py` builds it first and
`--package` installs that). `FROXEL_NO_OIDN` keeps the filter. `atmospheric`,
`sky-intensity`, `sun-intensity`, `glass-mode` (`probabilistic` or
`absorption`), `aperture`, and `focus` use the same names as
`froxel run render` and change the still only when present. An empty scene
is an error. The call does not move the editor camera. The reply is
`path`, `width`, `height`, `samples`, `framed` (the subject's world box,
`min` and `max` corners), `distance` (the camera distance used), and
`denoiser` (`oidn`, `filter`, or `off`: what ran), plus
`views` when that list was sent, and `background` when one was set.

Glass (`set_palette` `material: "glass"`) is one body per slot: cells of
the same glass slot have no faces between them, so a ray refracts where it
enters the body and where it leaves it into air (or meets another slot),
with Fresnel reflections, and total internal reflection past the critical
angle. With the default `glassMode` `probabilistic`, the light a ray brings
out of a body it entered is filtered by the slot's colour (#d8efff is a
faint blue, #ff4d4d red glass), `ior` bends it, `roughness` frosts it, and
`transparency` is the share of the surface that is glass: the rest is the
slot's diffuse surface, so 0 is opaque. A slot made glass with no
transparency becomes 1. `absorption` sends rays straight through, the colour
mixed toward white by `transparency` once per body. Shadow rays (the sun,
emissive cells) pass glass in a straight line, tinted the same way (by the
colour times `transparency` with `probabilistic`), so glass casts a coloured
shadow and an emissive cell inside glass lights the scene; they do not
refract, so there are no caustics. An emissive cell seen through glass or in
metal shows at full brightness. The denoiser guides look through smooth
glass (`roughness` 0) to what it shows, as Cycles' denoising passes do, so
OIDN keeps that detail; `albedoPath` and `normalPath` show it there too.
Through glass the sky shows, not `background`.

`seed` (0..2147483647, default 1) chooses the noise. Every pixel draws its
random numbers from a scrambled Sobol sequence (Owen-scrambled by a hash,
the sampler Blender Cycles calls Sobol-Burley): its points cover each pair
of dimensions evenly at every power of two of samples, so 16 to 32 samples
are less noisy than with independent random numbers. A pixel's numbers
depend only on its position, the seed, and the sample, so a call writes the
same PNG every time (on the CPU and with `gpu`), and with the default
`animatedSeed` false every frame of a sequence, and every separate call,
uses the same noise: a camera and model that hold still give identical
frames, and nothing boils. The noise stays fixed on the screen, as in
Cycles, so a turning model slides under it. `animatedSeed` true mixes
`frameNumber` into the seed so every frame has its own noise (for a denoiser
or encoder that prefers it); in `frames` and `turntable`, frame k's number
is `frameNumber` + k unless the item sets its own, so a sequence split over
several calls keeps each frame's noise. A `frames` item may also set its own
`seed`. The Render panel's Seed is the window's Render mode and Save Render
seed.

`background` chooses what the camera sees where its ray hits no cell,
without changing the light: `"#rrggbb"` or `[r, g, b]` (0..255) for a flat
colour, or `{"top": colour, "bottom": colour}` for a vertical gradient from
the frame's top row to its bottom row, mixed in sRGB. Left out, the
document's sky shows there as before, pixel for pixel. Only camera rays that
escape show it: the sky still lights the model, and bounces, reflections,
and rays through glass still see the sky, so a white model looks as it did,
only on another backdrop. The colour is written into the PNG as given: it
is not lit, not tonemapped, and ACES does not shift it, so `#ffd84a` comes
out `#ffd84a` on every background pixel, on the CPU and with `gpu`. A pixel
the model covers in part (the antialiased rim) mixes the model's mean over
the samples that hit it with the background, by the share of samples that
hit, in linear light. The edge-aware denoiser weighs each neighbour by that
share, so the backdrop does not bleed into the model and leaves no halo;
pixels whose whole 3 x 3 neighbourhood is covered come out exactly as
without `background`. `albedoPath` and `normalPath` stay black where no
cell is hit. A frame of `frames` may set its own `background`.

```json
{"path": "snowman.png", "width": 1080, "height": 1920, "samples": 128,
 "gpu": true, "background": {"top": "#7ec8ff", "bottom": "#ffe08a"}}
```

`render` also writes a sequence of frames in one call, for turntables and
build-up videos. `frames` is a list of overrides, one PNG each: an item may
set `yaw`, `pitch`, `view`, `zoom`, `distance`, `margin`, `target`,
`background`, `seed`, and `frameNumber`, and may trace another model: `input` (a `.vox` file, opened once while
consecutive frames name it and drawn as `froxel run render --input` draws
it) or `cells` (only the first N cells, see below). Every other argument of
the call holds for all frames. `turntable` is the shorthand for frames that
only turn: `{"from": -90, "to": 270, "count": 120}` writes `count` frames
from yaw `from` toward `to`, end exclusive, so a full turn loops with no
repeated frame. `path` takes the frame number, from 0: `%d`, `%4d`, or
`%04d` (`%%` is a percent sign), and an item's own `path` replaces it.
`albedoPath` and `normalPath` take the number too. Frame k is, pixel for
pixel, the still a single call with the call's arguments and frame k's
overrides writes, fitted anew at its own angle; only the size is shared:
the first frame's `width` and `height` hold for every frame. The GPU device,
its compiled shaders, and the uploaded scene and BVH (or, on the CPU, the
traced world) are made once and reused while the model stays the same, and
the PNGs are compressed on another thread while the next frame traces.
`frames` and `turntable` do not go together, nor with `views`. The reply
is `path` (the pattern), `frames`, `width`, `height`, `samples`, `framed`
(the first frame's), `meanSamples` (over all frames), `files` (each
frame's `path`, `yaw`, `pitch`, `distance`, and `meanSamples`), and
`seconds`. An error names the frame; the frames before it
are written.

`cells` (also top level, for one still) traces only the document's first N
cells, bottom up: by world z, then y, then x, then object. The camera fits
the whole model (or `target` on the whole model), so it holds still while
the model grows; `cells: 0` is the empty scene. The document is unchanged.

### Firefly clamping

`clampDirect` and `clampIndirect` are Blender Cycles' Light Paths >
Clamping. Every time a path adds light (a lamp or the sun sampled at a
hit, an emissive cell it meets, the sky it escapes to), that light times
the path's colour so far is what the pixel will get from it; if its
luminance (Rec. 709) is over the limit it is scaled down to the limit, so
the hue stays. The camera ray's own hit and the sky it sees take
`clampDirect`; everything after the first bounce takes `clampIndirect`.
0 is off for either; both accept 0..1000 and keep the document's value
when left out. A new document has `clampDirect` 0 and `clampIndirect` 10,
Cycles' defaults: a direct cap shows as dimmer lamps and sunlit faces,
while an indirect cap of 10 only catches a sample brighter than ten times
white. The CPU tracer and `gpu` clamp the same way, in every frame of
`frames` and `turntable`, with or without `background`.

Measured with the release build at 270 x 480 with a
`{top: "#7ec8ff", bottom: "#ffe08a"}` background, against a 1024-sample
frame with both clamps off; a firefly is a pixel whose luma is 0.15 over
both the median of its 8 neighbours and the reference. The showcase scene
has an emissive cone beside a red ball and a glass lantern with a lamp in
it, lit by the sky, the sun off:

| showcase, GPU | firefly pixels at 16 / 24 / 32, raw | with OIDN | 1024 samples: mean luma, pixels darker by over 4/255 |
|---|---|---|---|
| off | 321 / 155 / 120 | 10 / 9 / 8 | ±0.00%, 191 (the noise of two 1024-sample frames) |
| `clampIndirect` 10 (default) | 328 / 155 / 101 | 8 / 9 / 6 | ±0.00%, 230 |
| 4 | 317 / 146 / 109 | 9 / 10 / 5 | −0.01%, 294 |
| 3 | 283 / 135 / 82 | 9 / 9 / 4 | −0.02%, 379 |
| 2 | 131 / 87 / 34 | 3 / 3 / 0 | −0.16%, 2933 |
| 1 | 102 / 55 / 33 | 0 / 1 / 0 | −0.38% |

The CPU tracer agrees (showcase at 135 x 240: off 101 / 39 / 27, with
OIDN 15 / 4 / 5; at 2: 46 / 17 / 14 and 0 / 1 / 1). A lighthouse with a
very bright lamp in its lantern and a sky-lit tree (as the shorts render
them) do not change at any setting, and `clampDirect` 4 or 16 changes
nothing measurable on any of them (it only dims the lamps themselves).

So the specks are mostly samples two to four times white, not rare
outliers: the light an emissive cell throws on a cell beside it, seen
through a bounce. A clamp of 2 removes most of them but visibly dims that
light (the cone's glow on the ball); 3 is the lowest that leaves the
picture as it was within a few pixels and still takes a third of the specks
off at 32 samples. 10, Cycles' default, changes nothing measurable on these
scenes and stays the default; set `clampIndirect` to 3 for scenes lit by
emissive cells, and leave the rest to the denoiser. Filter Glossy is not
offered: in Froxel a ray that leaves a diffuse bounce never finds the sun
disc or an emissive cell (both reach a bounce only through light sampling),
so the glossy caustic paths it softens in Cycles do not exist.

### Adaptive sampling

`adaptive: true` stops each pixel once it is clean enough, the way
Blender Cycles does. Every pixel keeps a second sum of its odd samples.
Every 4 samples from `minSamples` (4..8192, default 16) on, its noise
estimate is the gap between the mean of all its samples and the mean of the
odd ones, summed over red, green, and blue and divided by the square root of
its brightness; with a `background` the gap in coverage (the share of
samples that hit a cell) is added, so a rim keeps sampling even where the
model is dark. A pixel stops when it and its 8 neighbours are under
`noiseThreshold` (0.001..1, default 0.01, Cycles' default), so a single
lucky pixel in a noisy patch keeps going. `samples` is then the most a
pixel takes; a stopped pixel's colour is the mean of the samples it took,
and its albedo and normal guides (sample 0) are unchanged, so the denoiser
sees the same guides. The CPU tracer and `gpu` run the same check
(`trace/adaptive.rs` and `adapt_main` in `trace.wgsl`). Each frame of
`frames` and `turntable` starts over. Off (the default), every pixel takes
every sample and the frame is the same byte for byte as before. Every
`render` reply gives `meanSamples` and `seconds`. The Render panel's
Adaptive, Noise threshold, and Min samples are the same settings for Render
mode and Save render.

The odd samples are half of the pixel's Sobol-Burley sequence (each sample
is uniform on its own, so their mean is unbiased), but half a stratified
set is less even than the whole of it, so the gap overstates the noise a
little: a pixel stops late rather than early.

Measured on `examples/frog.vox` at 1080 x 1920, yaw -60, pitch 20, a
`{top: "#7ec8ff", bottom: "#ffe08a"}` background (45% of the frame is the
model), against a 1024-sample frame (CPU: 512), RMS difference in 8-bit
sRGB over the model's pixels, `noiseThreshold` 0.01, `minSamples` 16:

| | 32 | 64 | 128 |
|---|---|---|---|
| GPU fixed: s/frame, model RMS | 0.31, 2.98 | 0.70, 1.99 | 1.30, 1.34 |
| GPU adaptive: s/frame, meanSamples, model RMS | 0.39, 23.2, 2.98 | 0.65, 37.5, 1.99 | 1.24, 66.0, 1.34 |
| GPU + Open Image Denoise, fixed / adaptive: model RMS | 1.01 / 1.01 | 0.87 / 0.87 | 0.76 / 0.76 |
| CPU fixed: s, model RMS | 4.4, 3.00 | 8.7, 1.99 | 17.3, 1.29 |
| CPU adaptive: s, meanSamples, model RMS | 4.1, 23.2, 3.00 | 7.1, 37.5, 1.99 | 13.7, 66.0, 1.29 |

At 0.01 only the backdrop and its border stop (at 16 samples); every
pixel of the model takes every sample, so the picture is as clean as the
fixed one. The CPU saves 5 to 20%; on the GPU a backdrop pixel costs
almost nothing anyway, so the time is about the same (a little more at 32
samples, for the checks). `noiseThreshold` 0.03 stops parts of the model
too (128 samples: 58.7 mean, model RMS 1.39 against 1.34); 0.1 stops most of
it (27.1 mean, 2.64). That is why `adaptive` is off by default: on the GPU
path, where it is no faster, it buys nothing at the same `samples`. Turn
it on for CPU renders, for large backdrops, or with a high `samples` cap
and a threshold to spend the time where the noise is.

```json
{"path": "out/%04d.png", "width": 1080, "height": 1920, "samples": 128,
 "gpu": true, "pitch": 16, "turntable": {"from": -90, "to": 270, "count": 360}}
```

Every tool refuses an argument its schema does not list, naming the
arguments it takes, so a misspelt option is an error instead of being
ignored. The same check runs for every caller of a tool's method: the
control port, the command line, Rhai scripts, and the editor's panels.
An argument whose schema gives a JSON Schema `default` takes that value
when it is left out, from every caller, and the editor's panel for the
tool starts from it.

`model_view` writes the flat model view: for each pixel, the palette colour
of the first visible cell under the pixel centre, byte for byte, with alpha
255. There is no light, no sky, no tonemap, no denoise, no lens, and no
anti-aliasing, so every pixel is a palette entry or `background`, and the
picture compares directly with a turnaround sheet. It does not use the path
tracer. `width` and `height` are 1..4096 and default to 512 × 512; one
alone and the other follows the model, as in `render`. The camera is
fitted as `render` does, with the same `yaw` (default 30), `pitch`
(default 25), `target`, `margin`, `zoom`, and `distance`. `orthographic`
defaults to true. `pixelsPerVoxel` (0.05..256, orthographic only, not
with `zoom` or `distance`) sets the scale instead of the fit: one voxel
edge covers that many pixels, and an omitted `width` or `height` is sized
to the subject plus the margin, so `{"view": "front", "pixelsPerVoxel": 6}`
on a 209-cell log is a 1360-pixel-wide picture with no empty band. A size
over 4096 is an error. A whole number draws every cell exactly that many
pixels wide and high where the view looks along the grid, as the named views
do; a view may move by up to half a pixel for it.
`view` names a side of a model whose face points along −Y with +Z up, in
place of `yaw` and `pitch`:

| `view` | yaw | pitch | camera |
|---|---|---|---|
| `front` | −90 | 0 | on −Y |
| `back` | 90 | 0 | on +Y |
| `left` | 0 | 0 | on +X, the model's left |
| `right` | 180 | 0 | on −X, the model's right |
| `top` | −90 | 90 | above; +X right, +Y up the image |
| `bottom` | −90 | −90 | below; −X right, +Y up the image |

Passing `view` with `yaw` or `pitch` is an error. `background` is
`#rrggbb`, `#rrggbbaa`, or `[r, g, b]` / `[r, g, b, a]` for pixels that hit
nothing, and defaults to transparent. `pose` and `showBones` work as in
`render`; hidden objects are left out. `views` is a list of `{view, path}`
or `{yaw, pitch, path}`, each an extra PNG with the same centre, scale,
size, and background, so six turnaround views are one call:

```json
{"path": "front.png", "view": "front", "background": "#ffffff",
 "views": [{"view": "back", "path": "back.png"},
           {"view": "left", "path": "left.png"},
           {"view": "right", "path": "right.png"},
           {"view": "top", "path": "top.png"},
           {"view": "bottom", "path": "bottom.png"}]}
```

The reply is `path`, `width`, `height`, `orthographic`, `views` when sent,
and, when orthographic, `pixelsPerVoxel`: how many pixels one voxel edge
covers, the same for every view of the call. The editor camera does not
move. Connected, the window draws the PNG; headless, this process does.
`render` and its `views` items accept `view` too.

`preview` draws the model as the edit viewport lights it, rasterised on
the CPU with no path tracer and no window, and fits the posed model, or the
object named by `object`, inside the image less `margin`. It is the quick
look after an edit; [preview.md](preview.md) describes the light, the
framing, the arguments, and `froxel run preview`, the same image from the
command line. `lighting` swaps the viewport light for a game's sun, ambient, exposure,
and grade, so colour can be judged as the game shows it. Its
`previewTriangles` is that unmerged mesh, not the game's: `export` gives the `triangles` and `quads` that `export_mesh`
writes with the export options passed in `export`.

`set_view` moves the session camera. Connected to a window, that is the
editor's camera, so the next `screenshot` with `region: "viewport"` shows an exact front,
side, or top view. `frame` defaults to true: the camera first centres on
every shown object at the editor's framing distance (hidden objects count
only when nothing is shown; the window's Frame All, not the tighter fit of
`render`). `frameSelection` centres on the selection instead, as View >
Frame Selected does: the picked voxels in Model mode, the chosen objects in
Object mode, else the active object; it is refused when that is empty or
with `frame: false`. `distance`
multiplies that distance (greater than 0, at most 100; an error without
`frame`). `view`, or `yaw` and `pitch` in degrees, sets the angle; an
omitted angle keeps the current one. Pitch may reach ±90 here, past the
mouse orbit limit. `orthographic` switches the edit viewport and Render mode
to a parallel projection whose frame matches the perspective view at the
target. `bones: false` hides the skeleton overlay in the viewport until
`bones: true`. The edit viewport still shades faces by their normal and draws
its overlays, so its colours are not palette entries; use `model_view` for
that. `set_view` is not an undo step. The reply is `yaw`, `pitch`,
`distance`, `target`, `orthographic`, and `bones`. Headless it only changes
the session camera, which `render` and `model_view` reframe anyway.

`export_mesh` writes every solid voxel of every visible object, exposed faces
only. Hidden objects are left out. `merge` defaults to false, one quad per
exposed face. `true` greedy-merges coplanar faces that share a palette slot,
then splits an edge where a corner of a neighbouring face on a different
plane or palette slot lands in the open span, so the seam is not a
T-junction. Slots are never merged together, so different motion stays on
separate faces. `vertexColors` defaults to false:
one material, a 256-wide palette texture, and each face's UVs point at its
palette slot. `true` stores a linear `COLOR_0` and no image. The palette
texture keeps the sRGB bytes. `COLOR_0` is converted with the sRGB transfer
curve. When any palette slot has motion, every vertex also gets
`TEXCOORD_1`: x is the sway amount and y is the bob amount, or 0 for a still
slot. Godot imports that as UV2, which is also where its lightmap baker
puts lightmap UVs: a mesh with motion cannot be lightmapped in Godot as it
is, so leave motion off (or regenerate UV2 and lose the motion data) for a
lightmapped mesh. A document with no motion omits
`TEXCOORD_1`. `colorAtlas` defaults to false. `true` merges coplanar faces
whatever their slot and stores each cell's colour in a per-mesh atlas
texture (nearest filtering, one texel per cell face) that `TEXCOORD_0`
points into; faces of different motion or opacity stay apart. Instead of
cutting a face where another face's corner lands on its edge, that corner
becomes a vertex of the face's outline, which is ear-clipped into triangles,
so there are no T-junctions and far fewer triangles. It needs one rigid
mesh: not with a skeleton, `splitObjects`, or `vertexColors`.
`aoStrength` defaults to 0, off, and leaves the file byte for byte as
before. From 0 to 1 it bakes ambient occlusion, so crevices, joints and the
undersides of overhangs export darker at no run-time cost. Every face corner
gets a shade from the opaque cells of the exported objects around it: the
corner term counts the four cells in front of the corner (two sides and the
diagonal; two sides alone count as three) and keeps a quarter less light per
count, and when `aoRadius` (0 to 8 cells, default 3) reaches past those four,
a cosine-weighted hemisphere of cells out to that radius takes away its share
of the rest. Translucent slots do not occlude. A corner that loses all its
light keeps `1 − aoStrength` of its colour. With `vertexColors` the shade is
multiplied into `COLOR_0`; with the palette texture it is a grey `COLOR_0`,
which glTF multiplies with the base colour texture and Godot's importer
applies through `StandardMaterial3D` vertex colour as albedo. There, merging
keeps faces apart whose corners shade differently, and grows a rectangle only
along an axis the shades do not change on, so a merged face interpolates to
the same shades as its cells. Each face is cut along its lighter diagonal.
`aoTarget` says where the shade goes. `vertex` is the `COLOR_0` above; on
noisy surfaces the shades differ almost everywhere, so it can double the
triangles. `texture` darkens each cell's colour atlas texel by the mean of
its four corner shades (in linear light), writes no `COLOR_0`, and merges the
faces exactly as without occlusion, so the triangle count does not change;
it needs `colorAtlas` and is an error without it. `both` writes the two, for
a shader that uses one of them: a material that multiplies the texture by
`COLOR_0`, as Godot's import does, darkens twice. `auto`, the default, is
`texture` with `colorAtlas` and `vertex` without it.
`froxel run export_mesh --ao-strength 0.8 --ao-radius 3` is the same from the command line.

#### Face UVs

`set_face_uv` gives every exposed face a UV of its own, for a game shader to
read, and vertex-colour exports write it as `TEXCOORD_0`: x is `k / steps`
for one `k` in `0..=steps` and y is `1 − x`, on every vertex of the face (both
of its triangles). What the coordinate does is the shader's. One that
multiplies a face's colour while `fract(TIME * speed)` is near `UV.x` makes
the model twinkle face by face like a glass ornament, instead of flashing as a
whole.

`k` is a hash of `seed`, the face's world cell, and its direction (not a
running random number), so editing one part of a model leaves every other
face's value alone, and a re-export is byte for byte the same.

- `merge`: one value per quad written. A merged rectangle takes the value of
  its first cell (the lowest along both of its axes), and a rectangle cut at a
  T-junction is several quads, each with its own value. Leave `merge` off for
  one value per cell face.
- `splitObjects`: each object's mesh carries its own faces' values, the same
  ones a single mesh gets.
- A skeleton: the skinned mesh keeps them; each vertex still has one bone.
- Strand boxes and `bevel`: each polygon gets one value, from its centre and
  normal.
- The palette texture and `colorAtlas` use `TEXCOORD_0` for colour, so they
  never write face UVs. With the document's setting alone the export leaves
  them out and the reply's `faceUv` says why. An explicit `faceUv: true`
  without `vertexColors` is an error.

The export options override the document per call. `faceUv: false` writes
none, `faceUv: true` writes them even when the document has none (seed 0,
10 steps), and `faceUvSeed` and `faceUvSteps` replace the seed and steps of
face UVs that are on. The reply's `faceUv` is `{seed, steps}` when written.
`froxel run export_mesh --vertex-colors true --face-uv true` is the same from
the command line. `export_models` items and `export_variants` take the same
three options.

#### Baked light

`bake` paints light into the colour atlas by real rays, one texel per cell
face, for a game to draw unshaded. It needs `colorAtlas`. Absent or `false` is
off and leaves the file byte for byte as before; `true` is every default.
`export_mesh`, `export_models`, `export_variants`, the `export` of `preview`,
`froxel run export_mesh`, `froxel run export_variants`, `froxel run preview`, `froxel bridge`, and the
Export panel all take it. On the command line `--bake` takes the same object as
JSON, or the path of a JSON file; `--bake '{}'` is occlusion alone.

```json
{"bake": {
  "occlusion": 1, "distance": 16, "rays": 64,
  "sunDirection": [0.35, -0.45, 0.82], "sunColor": [1, 0.76, 0.48], "sunEnergy": 1.45,
  "ambientColor": [0.62, 0.72, 0.9], "ambientEnergy": 1.1,
  "sunSoftness": 2, "sunRays": 16
}}
```

| Field | Default | Meaning |
| --- | --- | --- |
| `occlusion` | 1 | 0 to 1, how much ambient a fully blocked face loses |
| `distance` | 16 | How far occlusion rays reach, in cells, up to 4096 |
| `rays` | 64 | Occlusion rays per cell face, 1 to 1024 |
| `preset` | | A lighting preset such as `old_pond` (`preview`'s `lighting` presets); the fields here go over it |
| `lightingPresets` | | Presets for `preset`, an object or a JSON file, as `preview` takes them |
| `sunDirection` or `godotSunBasis` | `[0.35, -0.45, 0.82]` | Toward the sun, Froxel's Z up; or the 9 or 12 numbers of a `DirectionalLight3D`'s `Transform3D` from a `.tscn` |
| `sunColor`, `ambientColor` | white | `[r, g, b]` 0 to 16, sRGB as an engine's picker stores it, or `#rrggbb` |
| `sunEnergy` | 0, or 1 with any sun field or preset | The sun's strength |
| `ambientEnergy` | 1, or 0.3 with any sun field or preset | The ambient's strength |
| `sunSoftness` | 0 | The sun disc's half angle in degrees, 0 to 45. 0 is a hard shadow |
| `sunRays` | 1, or 16 when soft | Shadow rays per cell face, 1 to 256 |

**What a texel means.** It is the final colour, sRGB, with the light already in it:

```
texel = albedo × ( ambient × ambientEnergy × (1 − occlusion × blocked)
                 + sun × sunEnergy × max(n·l, 0) × open )
```

in linear light, each channel clamped to 1 with no tonemap, then encoded to
sRGB. `albedo` is the palette colour. `blocked` is the cosine-weighted share of
`rays` hemisphere rays that hit an opaque cell within `distance`; a hit at `t`
counts `1 − (t / distance)²`, so the end of the reach leaves no band. `open` is
the share of `sunRays` shadow rays that reach the bounds. Translucent slots and
hidden objects let light through. There is no bounce light. An open face under
a white ambient of 1 keeps its palette colour exactly, so `--bake '{}'` only
ever darkens.

**How to draw it.** Unshaded. The material has `KHR_materials_unlit`, which
Godot's importer turns into an unshaded material, and a `name` of
`voxel-baked`; a loader that replaces materials must use an unlit one, or the
game's light lands on top of the baked light. `extras.froxelBake` on the
material records the values used. A preset's `exposure`, `background` and `lut`
are not baked, and `bake` refuses them as fields, because a game's tonemapper
and grade reach unshaded surfaces too. If `aoStrength` is also set, its texture
shade multiplies in. The file's vertices, triangles and atlas layout are the
ones `colorAtlas` writes without `bake`.

**Cost.** Time is cell faces × (`rays` + `sunRays`), on every core; the 8 408
cells of `tests/fixtures/examples/stacked_blocks.vox` take well under a second. The same input
gives the same bytes: every face uses one fixed pattern of rays, so there is no
seed and no noise. To look at the result, `preview` with `glb` (`froxel run preview
--glb file.glb --path look.png`) draws the written file unlit.

#### Faces the game camera never sees

`gameView` leaves out of the mesh the faces a game with one fixed view never
shows, for fewer triangles and a smaller colour atlas, with the picture from
that camera unchanged. `export_mesh`, `export_models`, `export_variants`, the
`export` of `preview`, and `froxel run export_mesh` take it. Absent or `false`
is off and writes every exposed face, as before.

```json
{"gameView": {"yaw": -90, "pitch": 32, "spread": [25, 14], "occlusion": true,
  "solid": [[-40, 0, 3, -4, 120, 50]]}}
```

| Field | Default | Meaning |
| --- | --- | --- |
| `yaw`, `pitch` | required | The camera's direction in degrees in the asset's own frame, as `preview` takes them (0 is +X, -90 the front, -Y; pitch 90 looks straight down). Take a level's turn of the asset off: a camera at yaw -135 over an asset turned 45 degrees is yaw -180 here |
| `spread` | `[25, 14]` | Half-angles in degrees about up and up or down, 0 to 80, or one number for both: every direction a perspective lens and the camera's pan can see the asset from |
| `occlusion` | `true` | Also leave out faces hidden behind the model's own cells or the `solid` boxes |
| `solid` | none | Up to 256 inclusive boxes `[x0, y0, z0, x1, y1, z1]` of cells in the document's frame that hide like cells and are not written: where a neighbour piece stands against this one. Shrink them a few cells, so the neighbour's joints and chips stay open |

A face is kept when one of the directions within the spread (sampled at most
5 degrees apart about up and 7 up or down) sees its front, so back faces and
undersides go; with `occlusion`, it is kept only when a ray from it toward the
camera along one of those directions, from its centre or a corner, leaves the
model without passing through an opaque cell or a `solid` box. The faces go
before the greedy merge, so what stays merges as before. Occlusion
(`aoStrength`) and `bake` still read every cell, so the faces that stay shade
as before. The mesh is open where faces went: seen from another side, or
lighting by a sun behind the asset in a game that casts shadows from back
faces, shows holes. Check the result at the game's camera.

#### Baking a scene

`bake_scene` (`froxel run bake_scene`, Export section's Bake scene…) bakes one
placement of many `.vox` files together, so each is shaded by its neighbours and
by ground, into **one merged `.glb` with one colour atlas**: one mesh node, one
draw call, the level's island as a single file. It writes that one form because
every placement's light is its own anyway, so a mesh per instance would save no
texels. The open document is not touched.

```json
{
  "instances": [
    {"source": "stone.vox", "translation": [2.0, 0.0, -1.0], "yaw": 7, "scale": 0.1},
    {"source": "stone.vox", "translation": [3.1, 0.2, 0.5], "yaw": -12, "scale": 0.1},
    {"source": "reed.vox", "translation": [1.4, 0.0, 2.2], "yaw": 40, "scale": 0.1,
     "lean": {"degrees": 12, "toward": 180}, "sway": 1.6}
  ],
  "occluders": [
    {"mesh": "ground.glb", "translation": [0, 0, 0], "yaw": 0, "scale": 1},
    {"plane": 0},
    {"height": {"origin": [-4, -4], "cell": 1, "rows": [[0, 0, 0], [0, 1, 0], [0, 0, 0]]}}
  ],
  "bake": {"preset": "old_pond", "distance": 2.5, "sunSoftness": 2},
  "exportHidden": false
}
```

`bake_scene` takes `scene` (that object, or the path of a JSON file of it,
whose folder its relative paths start from), `path` (the `.glb`), and optional
`bake`, which replaces the scene's. The command line is `froxel run bake_scene
--scene scene.json --path level.glb [--bake JSON]`. A scene holds 1 to
32768 instances; the atlas, at most 16384 texels a side, is the other bound.

- **A placement** is the frame of the glb `export_mesh` writes, as a game places
  it: `world = translation + Lean × scale × Ry(yaw) × (x, z, −y)` of a cell
  corner, Y up, with `yaw` in degrees about +Y counter-clockwise from above
  (Godot's `rotation.y`, so yaw 0 faces −Z) and one uniform `scale` above 0. So
  a level's transforms copy across, and the file sits where the separate glbs
  sat. Each defaults to no change. Any yaw works: cells stay on their own
  lattice, and a ray enters a placement through the inverse transform, so 7
  degrees costs what 0 does and nothing is resampled.
- **`lean`** `{"degrees": a, "toward": y}` tilts a placement (an instance or a
  `mesh` occluder), as a plant leans toward water: by `a` degrees (−90 to 90)
  about the horizontal axis square to the direction `y`, so its top moves toward
  `y` and its base, `translation`, stays put. `y` is a yaw in the same convention
  as `yaw`: 0 is toward −Z, 90 toward −X, 180 toward +Z. `Lean` is applied after
  yaw and scale, and its inverse is exact, so a leaned placement keeps its own
  lattice like any yaw. Both fields are required; without `lean` the placement is
  upright and the file is byte for byte what it was. The glb's
  `froxelScene` extras repeat the `lean` of each leaned instance.
- **`sway`** (instances only, 0 to 4, default 1) multiplies the sway amount of
  the instance's moving slots (`TEXCOORD_1` x, see `set_palette` `motion`) in
  the written mesh, so in one baked mesh thin reeds can sway more than a bush and
  a flat mat not at all. Bob is left as the asset has it, and 1 writes the same
  bytes as no `sway`. The extras repeat a `sway` other than 1.
- **Occluders** stop light and are not written. `mesh` is a `.glb`, `.gltf` or
  `.obj` placed like an instance, two-sided. `plane` is solid below that height,
  so a face under it goes dark. `height` is a surface through grid points,
  `rows[z][x]` at `origin + cell × (x, z)`, with `origin` `[x, z]`. Translucent
  slots and hidden objects stop nothing. Ground is not lit by the stones on it,
  because it is not in the file: to bake the ground too, place it as a `.vox`
  instance.
- **`bake`** is the option above, with `distance` in scene units, not cells, so
  at scale 0.1 a `distance` of 1.6 is 16 cells. `sunDirection` stays in Froxel's Z
  up, as everywhere: `(x, y, z)` is the scene's `(x, z, −y)`, and `godotSunBasis`
  or a preset says the same sun for a Y-up level. Without one it is occlusion
  alone. It cannot be off.
- **What comes out** follows [Baked light](#baked-light): the material is
  `voxel-baked` with `KHR_materials_unlit`, and `extras.froxelBake` on it records
  the values. `extras.froxelScene.instances` on the scene lists each placement's
  `firstIndex` and `indexCount`. Markers and collision boxes are not carried:
  read them from each model's own export. A model with bones is refused.

**Costs.** One placement of `tests/fixtures/examples/stacked_blocks_scene.json` is 3 702
triangles and 3 780 texels. Triangles are the sum of what each placement
writes with `colorAtlas`, since nothing merges across placements and faces that a
neighbour or the ground buries are kept (they come out dark). The atlas is one
RGBA texel per exposed cell face of every placement, 4 bytes each in memory and
compressed in the file; it must stay within 16 384 a side, or the bake refuses
and the scene has to be split. Repeats of a `.vox` share one grid: 512 bytes per
16³ brick of cells it touches, and 4 bytes per brick of its box. Occluder
triangles take about 112 bytes each, tree included. The reply's `memory` gives
`grids`, `occluders`, and `atlas` in bytes, with `triangles`, `vertices`, `atlas`,
`texels`, and `bytes`. Measured: 400 placements of that model at scale 0.1 over a
28 322-triangle height field, 64 rays and 16 sun rays a face, 10 cores: 5.3 s,
435 MB peak, 1 480 800 triangles, a 2048×748 atlas, and a 103 MB file. Time is
texels × rays; `rays` is the first thing to lower.

The file is Y-up, positions `(x, z, −y)`. File → Export Mesh… uses the Export panel
options. An empty scene is an error.
The reply's `structure` is the JSON chunk: node names, mesh primitive vertex
and index counts, position bounds, skin joint counts, and animation channel
counts. A warning names an empty mesh, a skin with no joints, a missing or
repeated node name, or an animation with no channels.

`export_models` is the same write, for 1 to 16 files, and each model takes
the same options, `aoStrength`, `aoRadius` and `bake` included. A `source` path loads
that `.vox` into a separate session. The open document is not replaced and is
what a model without `source` exports. One file's error is that model's
`error`; the other files are still written. `ok` is false when any model
failed.

When the document has a skeleton, `export_mesh` writes a skinned mesh
instead of a rigid one. Each bone is a joint node (name, translation,
rotation) parented as in the skeleton. The mesh node carries `skin` 0. That
skin lists every joint and an `inverseBindMatrices` accessor, the inverse of
each bone's bind-pose matrix. Every vertex has `JOINTS_0` (one joint index,
the other three 0) and `WEIGHTS_0` (`[1, 0, 0, 0]`). Binding is rigid: an
object uses one bone, weight 1. An unbound object follows the skeleton root.
A merged quad never shares a vertex between two bones; faces are grouped by
bone before the T-junction split. `TEXCOORD_1` is still written when any slot
has motion.

`exportHidden` defaults to false, so a hidden object stays out of the file.
`true` includes it. `splitObjects` defaults to false, one mesh named
`voxels`. `true` writes one mesh node per object, named with the object
name, still sharing a single skin when the document has a skeleton. A node
name never repeats a bone's or an earlier part's: the clash gets `_mesh`
(then `_mesh2`, ...), so an object `jaw` bound to bone `jaw` is node
`jaw_mesh` and the joint stays `jaw`. Godot makes node names unique and
would otherwise rename the bone. The mesh itself keeps the object name. A game
can then hide one part, such as an alternate face, without a second export.
`objectPivots` (with `splitObjects`, no skeleton; default false; the Export
section's Pivot per object) stands each object's node at the bottom centre of
its cells, its vertices relative to it, so a scene of props imports as nodes a
game can move, turn, and replace one by one. Off, every node is at the origin.
When the document has a skeleton, clips are written as a glTF `animations` array. Each clip is one animation
whose name is the clip name. Channels target the joint nodes
(scale, linear, plus rotation and translation when any key of that bone sets
them). A bone whose keys never set `rotation` or `translation` has no such
channel, so it stays at its rest rotation or bind offset. Godot 4 imports that array as
an AnimationLibrary on the AnimationPlayer. A document with no clips omits
`animations`, so the bytes match a rig-only export.

`add_object` appends an empty object and returns its index. `position` is
the world voxel coordinate of local cell `(0, 0, 0)` and defaults to
`[0, 0, 0]`. `size` is an optional local SIZE box, each axis `1..=256`. It
does not stop later edits from growing the object up to the 256-per-axis
limit. `makeActive` defaults to true; `false` leaves the previous object
active, so `fill_box` still edits that one. `set_object` changes the name,
the world position, or `hidden`. A new position replaces the translation;
local cells are not rewritten, and the world bounds move by the same offset.
`remove_object` deletes the object and its voxels. The bone it was bound to
stays in the skeleton. Object indices after the removed one decrease by one,
and the reply sets `indicesShifted` with a `note` when that happens. The
last remaining object cannot be removed.

`mirror_object` copies one object. `axis` is `x`, `y`, or `z`. A cell at
world coordinate `c` on that axis lands at `-c - 1` (cell `(2, 0, 0)`
mirrored on X becomes world x −3). The other axes stay. Omit `position`
and the copy's translation is the minimum corner of those mirrored cells;
local cells are relative to it, so they are not the source's local cells
with a sign: the reply's `position` is that corner. Edit the copy with
`space: "world"` to aim at the mirrored world cells without subtracting it. A `position` is that corner instead, and
the locals are the mirrored world cells minus it. `mirrorBones` defaults
to false, and the copy is unbound. `true` requires a bound object and
copies that bone plus its descendants. A name ending in `_l` becomes
`_r`, and the reverse; any other name gains `_r`. A parent inside the
copied subtree is the mirrored parent. A parent outside it stays, so a
limb remains on the spine. The pivot's component on the axis is negated
(a fractional pivot stays fractional). The local quaternion flips the two
axes that are not the mirror axis. The new bone name must not already
exist. Objects and bones are one undo step.

`clear_object` empties an object at once, whatever its size: `fill_box`
with palette `0` refuses a box of more than 2000000 cells, and a 256-cell
object can hold more. The object stays where it is, with its name, bone,
script, and markers, ready to be carved or filled again; `remove_object`
deletes it instead. It runs in `batch`.

`split_object` cuts one object into parts: a `carve_from_views` blockout of
a creature into its head, flippers, and tail, without carving each part
again and erasing its complement. It takes the cells of the source
(`index`, an index or a name, default the active object) that lie inside
any of `boxes` (one inclusive box `[x0, y0, z0, x1, y1, z1]` in the source's
local cells, or a list of up to 64) and hold one of `slots` (one index or a
list; omit for every slot). Give `boxes`, `slots`, or both; `invert` takes
every other cell instead. The cells move, or stay in the source too with
`copy`. Without `into` they go into a new object named `name` (default the
source's name with `_part`) at the source's world position, so the part's
local cells are the source's local cells. With `into` (an index or a name)
they go into that object at its own offset, `world - position`, replacing
any cell it holds there (`replaced` counts the changed ones). Either way
each cell keeps its world cell. A selection with no cell, a target that is
the source, or a target longer than 256 on an axis is refused before
anything changes. The new object is not active unless `makeActive` is true.

```json
{"index": "turtle", "boxes": [[0, 30, 6, 23, 41, 20]], "name": "head"}
{"index": "turtle", "boxes": [[-14, 6, 4, -1, 20, 9], [24, 6, 4, 37, 20, 9]], "name": "flippers_front"}
```

`set_pose` replaces the window preview. `pose` maps a bone name to a
quaternion `[x, y, z, w]` in voxel space, or to an object with optional
`rotation` (that quaternion), `scale` `[x, y, z]` (each 0 to 16, default
1), and `offset` `[x, y, z]` (cells, default 0, within 4096). The offset
moves the joint from its bind place, in the frame a clip key's
`translation` is in: world axes for a root bone, the parent's bind frame
otherwise, so a hip drops and bobs in a walk and its children follow. A
clip's translation keys are drawn as this offset, and Key pose keys a
moved joint's place as a translation. The rotation is multiplied on the right of that bone's bind rotation
and rest turn, then the parent chain is applied, so a posed parent orbits its children.
The scale is local, about the joint, and the bone's children inherit it,
as in glTF. A scaled part is resampled into the voxel grid, so a grown part
has no holes; a zero axis flattens it, and the tracer leaves it out, the way
a game hides a part with a zero bone scale. A bone omitted from the map
stays at its rest. An entry with identity rotation and scale 1 is
dropped. The bind pose in the skeleton is not
written. `clear_pose` removes the preview. Both are undo steps, separate
from `set_bone`. The window draws joint points and parent links whenever
the skeleton is not empty. That overlay is not a tool default.

### Rest turn

A bone's `rest` (`add_bone`, `set_bone`, the Bone section's Rest, or Keep
as rest in the Pose section) is a local turn on top of its bind rotation
that its parts sit at. Model a thin fin, an ear, or a swing's seat flat, as
its own object, bind it to a bone pivoted where it meets the body, and give
the bone a rest: the window, `render`, `preview`, and `model_view` draw the
part turned, the window's tools edit it where it is drawn, and its cells
stay flat on its own grid, so a one-cell sheet stays one cell thick. Cell
coordinates in tools and scripts stay the part's local cells. The `.vox`
keeps it (`MVRG` version 2, written only when a bone has a rest, so other
files stay version 1). The glTF joint node's rotation is the bind rotation
times the rest while the inverse bind matrix stays the bind frame, so a game
shows the part at its angle with no clip. Baked occlusion (`aoStrength`,
`bake`) and `bake_scene` shade the cells at the bind pose. `set_pose` and
clips turn on top of the rest. `set_bone` `restFromPose: true` folds the
preview turn into the rest and drops it from the pose, so the part stays
where it is drawn.

`add_clip` creates an empty clip. `set_clip_keys` replaces the keys of one
bone in that clip. A key's `time` is seconds, finite and ≥ 0, and times
must increase. `rotation` is the bone's full local quaternion (the bind rotation times
the rest turn times any turn of the key; Key pose writes it so). Omit it to
keep the rest rotation, the same way as `translation` below: no rotation
channel when no key of that bone sets one, and the rest rotation on a key
that leaves it out in a track that has some.
`translation` is the full local offset from the parent in voxel units, not
a delta from the bind pose. Omit it to keep the bind offset: a track with no
translation writes no glTF translation channel, and a key without one in a
track that has some repeats the bind offset. `list_clips` shows an omitted
one as `null`. `scale` is local
(default `[1, 1, 1]`). A rest key that should match the bind pose sets neither. `list_clips` returns the clips.
`remove_clip` deletes one. Each of these is one undo step.
`solve_ik` is inverse kinematics on the preview pose: it turns the `chain`
parents of `bone` (2 by default: a knee and a hip above a foot, an elbow
and a shoulder above a hand) so that bone's joint lands on the world point
`target`. A chain of two is solved exactly (the law of cosines), a longer
one by cyclic coordinate descent. `pole` is a world point the chain's
middle joint bends toward, set in front of a knee or behind an elbow;
without it the chain keeps the side it bends to. A target past the chain's
length stretches the chain straight at it, and the reply's `distance` and
`reached` (within 0.001 cells) say how near it got. Bones outside the
chain keep their pose. It is one undo step, as `set_pose`; Key pose keys
the result into the selected clip. In the window it is the Pose section's
Reach: Target (starting at the selected bone's joint), Chain, and Pole.

`walk_cycle` keys a looping walk in place into clip `name` (made if
missing; the legs' and hips' tracks are replaced). `feet` names the left and
right foot bones; each leg is the `chain` bones above its foot (2 by
default). Over one cycle of `duration` seconds each foot slides back along
the ground from half a `stride` in front of its bind place to half a stride
behind, then swings forward over an arc `lift` high, the two feet half a
cycle apart. The `hips` (by default the nearest bone above both legs) drop
until a leg straightened to 97% of its length reaches both ends of the
stride, and bob `bob` lower when both feet are down. `stride`, `lift`, and
`bob` default to 0.6, 0.15, and 0.03 of the leg length, so one call fits a
small and a large character. `forward` (default `[0, -1, 0]`, the way a
Froxel model faces) is the walking direction; up is +Z. Each of the
`keys` keys (an even number, 8 by default, plus a last key equal to the
first) is a `solve_ik` per foot with the knee bent forward and the foot
turned back to its bind angle, so it stays flat on the ground instead of
tipping with the shin; the tracks are smooth. The reply gives the leg length, the values used, the hip drop,
the bones keyed, and `error`, the farthest a foot landed from its path at a
key. In the window it is the Clips section's Walk cycle (Left foot, Right
foot, guessed as the two lowest end bones; Duration; Keys; Generate walk).

`retarget_clip` reuses a motion: it keys clip `clip` of the rig in the
`.vox` at `path` (or of this document) onto this rig as a new clip `name`
(by default the same name; a name already taken is refused). Bones pair
by name, or through `bones`, a map from the source's bone names to this
rig's; source bones with no pair are left out and listed in `skipped`, and
a clip with no pair at all is refused. A rotation key carries over as the
turn on top of the source bone's bind rotation and rest, put on top of the
target bone's, so a knee bends the same on both. A translation key carries
over as the joint's move from its bind place, turned from the source
parent's bind frame into the target's and grown by `scale`. By default
`scale` is the height the paired joints span on this rig over that on the
source (a character's hips over its feet), or for a flat rig the summed
lengths between paired joints, so a walk made on a small character keeps a
large one's feet on the ground. Interpolation carries over. It is one undo
step. In the window, the Clips section's Import clips… brings every clip
of a chosen `.vox` by bone name, renaming a clash with a number.

`pose_at_clip` poses the preview as a clip has it at a time, the pose the
Clips timeline shows under its playhead: each bone's keys interpolated as
`set_clip_interpolation` says (linear by default), the first key held before it and the last after it, translation
keys moving the joint (the pose's `offset`). `loop: true` wraps the time into `0..length`, so 1.25 s
of a 1 s clip shows 0.25 s; without it the time holds at the ends. It is one
undo step and selects the clip. In the window, the timeline under the clip's
key list marks every key time; clicking or dragging it moves the playhead,
and Play runs the clip from there (Loop starts it over at the end, off stops
there). The playhead and playback change the preview without undo steps. A click
on a key mark picks that time (Delete key then removes it from every bone,
MCP `remove_clip_key`), and dragging a mark moves those keys to where it is
released, on a hundredth of a second (MCP `move_clip_key`); a key cannot
land on another key of its bone. Times match within 0.0001 s.

`set_clip_interpolation` sets how a bone moves between its keys, the
choice at the start of each bone row in the Clips section: `linear`
(rotations slerped, scale and translation straight), `step` (each key held
until the next), or `smooth`, a cubic curve through the keys whose slope at
a key is the difference of its neighbours over their time apart and is flat
at the first and last key, so the clip eases in and out of its ends. The
export writes it as glTF `CUBICSPLINE` with those slopes as the in- and
out-tangents, so an engine plays the curve the viewport shows; rotations
are written each on the side of the one before. `list_clips` gives each
bone's `interpolation`.

Onion skinning (the Clips section's Onion skin, or `set_view` `onionSkin`,
`onionBefore`, `onionAfter`, 0 to 4 each, 1 by default) outlines, in the
edit viewport, the selected clip's poses at the keys around the playhead:
the box of every part that pose moves and its skeleton, red for keys before
the playhead and green for keys after it, fainter the further away. A key
under the playhead is the current pose and gets no outline. It is hidden
while the clip plays and is drawn in no render or export. Save writes
them in an `MVAN` chunk (version 3: a flag byte per key says whether it
has a rotation and a translation; version 4, written only when a track is
not linear, adds a byte per track for its interpolation; version 2 files, with a translation flag
only, and version 1 files, with both always set, still load) next to `MVRG`. MagicaVoxel skips the chunk.

`add_bone` requires `name` and a world `pivot` `[x, y, z]`. The components
are fractional, so the joint can sit between cells. `parent` omitted
or null is a root. `rotation` is a quaternion `[x, y, z, w]` in voxel space
and defaults to `[0, 0, 0, 1]`. `set_bone` edits one bone; omit a field to
leave it, and pass `parent: null` to make it a root. `remove_bone` unbinds
every object that used that bone and reparents its children to its parent.
`bind_object` takes an object `index` and `bone` (a name, or null to unbind).
One object has one bone. `list_bones` returns `parent`, `pivot`, `rotation`,
and the object indices currently bound to each bone.

`place_joints` puts pivots where the parts meet, so a creature cut into
parts with `split_object` and bound with `bind_object` needs no pivots placed
by eye. A bone's part is the world cells of the objects bound to it; its
parent part is the cells bound to the nearest ancestor bone that has any, so
a hip bone with no object of its own is passed over. The pivot is, in order:

- `overlap`: the centroid of the cells both parts hold (a `copy` split);
- `contact`: the centroid of the faces where a cell of one part touches a
  cell of the other (a leg under a body gets the centre of its top face);
- `nearest`: for parts apart, the midpoints between each surface cell of the
  child and the parent's nearest surface cell, for the child cells within
  `band` cells (default 0.5) of the closest gap, averaged. `gap` is the empty
  cells between the parts.

`snap` rounds the pivot to cell corners (`corner`, integers), cell centres
(`center`, `n + 0.5`), or half cells (`half`). With no `bones` every bone is
tried and roots and bones with no part are listed in `skipped`; a named bone
that cannot be placed is an error and nothing moves. One undo step.
`set_bone` with `joint: true` does the same for one bone (with the new
`parent` when the call gives one), and replies with the same fields.

```json
{"name": "place_joints", "arguments": {"snap": "half"}}
{"name": "set_bone", "arguments": {"name": "head", "joint": true}}
```

A two-part character, headless:

```
new_document
set_voxel            x=0 y=0 z=0 palette=1          # body, local cell of object 0
add_object           name="leg" position=[2, 0, 0]  # becomes active, index 1
fill_box             x0=0 y0=0 z0=0 x1=0 y1=2 z1=0 palette=2
add_bone             name="root" pivot=[0, 0, 0]
add_bone             name="leg" parent="root" pivot=[2, 0, 0]
bind_object          index=0 bone="root"
bind_object          index=1 bone="leg"
export_mesh          path="character.glb"
```

The body voxel is local to object 0. The leg box is local to the new object,
so those cells sit at world x = 2. The glTF has joint nodes `root` and
`leg`, a skin, `inverseBindMatrices`, and `JOINTS_0` / `WEIGHTS_0`.

`set_script` stores `source` on `object` (the active object when `object` is
omitted) and runs it once only to discover parameters. The voxels stay as
they were. A script that does not run is still stored, and the error text
includes the line. `set_params` takes `values`, an object whose keys are
parameter names. Numbers fill float and int parameters, booleans fill bool
parameters, and `[r, g, b]` fills a color. A color's channels are whole numbers
0..255, as `param_color`, `list_params`, and a variants manifest write them. They
are read as 0..1 only when every channel is at most 1 and at least one is written
with a decimal point, as Godot sends a `Color`: `[1, 1, 1]` is near black,
`[1.0, 1.0, 1.0]` is white, and `[0.5, 0, 0]` is a dark red. A JSON writer that
drops the point on a whole float (JavaScript) has to send white as `[255, 255, 255]`.
`[r, g, b, a]` is accepted and its alpha ignored. `export_variants`, `preview`
inputs and variants, `froxel run export_variants`, and the bridge read colors the same way.
A list of numbers fills a
`floats` parameter, and a list of `[x, y]` or `[x, y, z]` arrays fills `vec2s`
or `vec3s`. Values outside the declared range, and a list with more than
`maxLen` entries, are an error that names the parameter and the entry; nothing
is written. `list_params` and `get_script` return each parameter as
`{name, kind, value}` plus `min` and `max` for float, int, and the lists, and
`maxLen` for the lists. `kind` is `float`, `int`, `bool`, `color`, `floats`,
`vec2s`, or `vec3s`. The script calls are in `docs/scripting.md`. Scripts
call the voxel, shape, object, rig, pose, clip, and palette tools by the
same names (`set_voxels`, `fill_tube`, `mirror_object`, `add_bone`,
`set_clip_keys`, `set_palette`, …) with the optional arguments in a trailing
map; object, rig, clip, and palette calls apply after the script, in order,
in the regenerate's undo step. Only the tools that write files (`render`,
`model_view`, `preview`, `compare_silhouette`, `export_mesh`,
`export_models`, `bake_scene`), `import_mesh` (scripts read no files; `voxelize`
runs its voxelizer on a mesh the script builds), and the session and UI
tools have no script form. A
script reads no files either, so its `carve_from_views` and
`project_paint` take `rows` instead of PNG paths.

A script run is already one undo step that changes nothing when it fails, so
`batch` has no script form: call the tools in order.

`regenerate` runs the stored script in the sandbox and, on success, replaces
every object the script wrote. That is one undo step. There is no operation
or voxel cap; the run stops after `timeoutSeconds` (default 300, `0` for no
deadline). A timeout, a call-depth limit, or any other runtime error leaves the
voxels, palette, and parameters as they were. The error includes the script
line. Opening a `.vox` never regenerates; call `regenerate` yourself. The
language and the `MVSC` chunk are described in `docs/scripting.md`.
`tests/fixtures/examples/lily_pad.rhai` is a pad with `radius`, `notch`, `direction`, and
`seed`.

A creature or other one-off shape is modelled without a script: see
[hand-sculpting.md](hand-sculpting.md).

### Batch

`batch` applies a list of editing tools in order as one undo step, so a deck
of separate boards or a row of cuts is one call instead of fifty.

```json
{"name": "batch", "arguments": {"operations": [
  {"tool": "set_palette", "arguments": {"index": 7, "r": 112, "g": 76, "b": 44}},
  {"tool": "fill_box", "arguments": {"x0": 0, "y0": 0, "z0": 0, "x1": 23, "y1": 2, "z1": 0, "palette": 7}},
  {"tool": "carve", "arguments": {"shape": "box", "x0": 11, "y0": 0, "z0": 0, "x1": 11, "y1": 2, "z1": 0}}
]}}
```

Each item is `{tool, arguments}`, with the arguments the tool itself takes, at
most 4096 items. The reply holds `items`, `changed` (the sum of the items'
`changed` or `removed`), `voxels`, and `results`: one short entry per item
with its `tool` and counts, a list as its length, without the running voxel
total.

```json
{"items": 3, "changed": 76, "voxels": 69, "results": [
  {"tool": "set_palette", "changed": 1},
  {"tool": "fill_box", "changed": 72},
  {"tool": "carve", "removed": 3}]}
```

`snapshots` names a folder that gets the whole document after each item, as
`0001.vox` (after item 0), `0002.vox`, and so on: the frames of a video where a
model builds itself step by step. The folder is created if needed. Existing snapshot
names stop the batch without overwriting those files. Each result then also carries its
`snapshot` path and `voxels`, the total after that item, and the reply lists
the paths as `snapshots`. The document's own path and saved state do not
change. A batch that fails removes the snapshots it wrote.

```json
{"name": "batch", "arguments": {"snapshots": "frames/house", "operations": [...]}}
```

```json
{"items": 2, "changed": 75, "voxels": 69, "snapshots": ["frames/house/0001.vox", "frames/house/0002.vox"],
 "results": [
  {"tool": "fill_box", "changed": 72, "snapshot": "frames/house/0001.vox", "voxels": 72},
  {"tool": "carve", "removed": 3, "snapshot": "frames/house/0002.vox", "voxels": 69}]}
```

The whole list is checked first: an unknown tool or misspelt option refuses
the batch before anything changes. An item that fails while running stops it,
the error says which (`batch item 2 (carve) failed, so nothing was changed:
…`, counting from 0), the document and palette are put back as they were, and
no undo step is added.

It runs `set_voxel`, `set_voxels`, `set_palette`, `fill_box`, `fill_ellipsoid`,
`fill_rounded_box`, `fill_tube`, `generate`, `fill_polygon`, `sweep`, `loft`, `blend_shapes`, `carve`, `shell_plates`, `trim_outline`, `smooth`, `deform`,
`brush`, `break_end`, `scatter`, `column_relief`, `joints`, `weather`, `bark`,
`planks`, `cavity_tint`, `radial_relief`, `foliage`, `moss`, `algae`, and `vines`, all on the active
object. Tools that write files (`save_file`, `render`, `preview`, `model_view`,
`export_mesh`, and the like) are refused as items (`snapshots` is the batch's
own way to write the steps), and so are the readers, `undo`,
`batch` itself, and the tools that change the active object or the document:
call `set_active_object` first, and save or preview afterwards.

A Rhai script is the same grouping, so it has no `batch`: a run is one undo
step and a failure anywhere leaves the document as it was (`scripting.md`).

### Silhouettes

Copying cells from flat sheet views gives blobs, and comparing heights
says little about whether a model reads like its concept. Four tools work
from the views instead (after `measure_sheet` has read the sheet's crops,
cube pitch, and agreement): `carve_from_views` makes the form, `project_paint`
paints one view's pattern onto it, `fit_to_views` refines a blockout until
its views match the sheet, and `compare_silhouette` measures it.

### Measuring a sheet

Read the sheet before carving it, instead of measuring it with scripts:
`measure_sheet` writes nothing and changes nothing.

```json
{"name": "measure_sheet", "arguments": {"path": "views.png", "parts": true}}
```

- **Views.** The inked pixels (the background rule of a view: auto keys
  transparency or the commonest border colour; the mask edits apply) split
  into 8-connected regions. Regions whose boxes come within `gap` pixels
  (default 12) merge, so a tail drawn apart from its body stays in its
  view; regions under `minShare` (default 0.02) of the largest are left out
  and listed in `ignored` (labels, specks). Each view's `crop` is its tight
  box `[x, y, width, height]` in image pixels (with `crop` given, only that
  part of the image is read).
- **Layout.** Four views in two rows and two columns take the `layout`
  names in reading order, `[front, side, top, back]` by default, and
  `fitViews` is then the list `carve_from_views` and `fit_to_views` take
  with the sheet's `path` and background. Any other arrangement leaves the
  views unnamed, in reading order, with no checks.
- **Pitch.** A cube's seams are thin lines darker than both sides. Their
  depth per column (`pitchX`) and per row (`pitchY`) repeats every cube, so
  the profile's autocorrelation peaks at the pitch: the peak with the best
  support at its first multiples, refined from the furthest multiple still
  a peak to a fraction of a pixel (`strength`, 0..1, is the autocorrelation
  at the pitch). `pitchRange` limits the search (default `[4, 96]` pixels).
  `cubes` is the crop in cubes (width by `pitchX`, height by `pitchY`), and
  `square` is false when the two pitches differ by more than 10%: the
  sheet, or an image generator, drew the cubes stretched (`notes` says so).
- **Checks.** `front height = side height`, `front width = top width`, and
  `side length = top length` (the side's width against the top's height),
  each with both sizes in pixels and cubes, `percent` (`|a - b| / max`) in
  pixels and `percentCubes`, and `ok` within `checkTolerance` (default 3%).
  `ok` at the top level is all of them.
- **Parts** (`parts: true`, or `{view, radius, minShare}`). The view (the
  top one by default, or an index on an unnamed sheet) is opened by
  `radius` pixels (default half its thickest point: erode, keep the largest
  core, grow it back) to find its body; every piece outside it bigger than
  `minShare` of the view (default 0.004) and reaching more than 0.42
  `radius` past the body is a part, with its `bounds`, `pixels`, and
  `direction` from the body (`n` is image up). A turtle's top view has six:
  four flippers, a head, and a tail; a count of eight shows a top view drawn
  with six flippers.

The rectangular-cell test in `tests/sheet_measure.rs` generates four views
with 13 × 18 pixel cells. The side spans 507 pixels and the top spans 702
pixels along the same axis. That is a 27.8% pixel discrepancy, yet both
measure 39 cells. Compare `percentCubes` when the pitches differ.
Run `froxel run measure_sheet --path views.png --parts true` on your sheet.

`carve_from_views` turns a turnaround sheet into the rough form. Each of
2 to 6 views is extruded through a box along its depth axis, and the cells
every view covers are kept (a visual hull). Views are named as
`model_view` names them, for a model facing −Y with +Z up:

| `view` | Seen from | Image right | Image down | Extruded along |
|---|---|---|---|---|
| `front` | −Y | +X | −Z | Y |
| `back` | +Y | −X | −Z | Y |
| `left`, `side` | +X | +Y | −Z | X |
| `right` | −X | −Y | −Z | X |
| `top` | +Z | +X | −Y | Z |
| `bottom` | −Z | −X | −Y | Z |

So in a `side` view the model's front is on the image's left; `flip: true`
mirrors a view drawn the other way. A view is a PNG `path` and a `crop`
`[x, y, width, height]` in pixels (several views can be crops of one
sheet), or `rows` and a `legend` as a script passes them. Its background
rule is `background` `auto` (the default: transparent pixels if the crop
has any, else the commonest colour of the whole image's border within
`tolerance`, default 40), `alpha` (alpha below `alphaThreshold`, default
128), or a key colour `#rrggbb` within `tolerance`. A top-level `path`,
`background`, `tolerance`, and `alphaThreshold` apply to every view without
its own. A view maps to cells
by its `cellsPerPixel` or `size` `[across, down]`, the top-level
`cellsPerPixel`, or the top-level `size` `[x, y, z]`, which also sets the
box (`null` on an axis takes the largest view along it). A view
smaller than the box is centred across and stands on its bottom. A cell is
in a view when at least `coverage` (default 0.5) of its footprint is
inked. Each cell takes the colour of the view whose visible surface is
nearest it, quantised to the nearest of `slots` (default every slot), or
`palette` fills one slot. `shell` keeps a hollow shell that many cells
thick and `smooth` runs `smooth` passes over the hull. The box's minimum
corner is `origin` (default `[0, 0, 0]`).

```json
{"views": [
  {"view": "front", "path": "sheet.png", "crop": [40, 60, 520, 300]},
  {"view": "side", "path": "sheet.png", "crop": [620, 60, 180, 300]},
  {"view": "top", "path": "sheet.png", "crop": [40, 420, 520, 180]}
 ],
 "size": [96, 34, 56], "slots": [3, 4, 5, 6], "smooth": 1}
```

The hull is the outer limit of the form: a concave part (the gap between
two legs seen from the side) stays filled until `carve` cuts it, and three
axis silhouettes cannot tell a sphere from the intersection of three
cylinders (its diagonal corners stay). A depth map per view fixes both; see
[Depth maps](#depth-maps). Shape it
from there with `carve`, `fill_tube`, `smooth`, and `set_voxels`. `mode`
`intersect` turns the call around: nothing is filled, and the object's solid
cells outside the hull are erased, so an existing form (a dome, an imported
mesh) is cut to the views and keeps its colours.

`project_paint` recolours the surface one view sees from a single image: a
turtle shell's plates from the top view, face markings from the front. It
never adds or removes cells. `view` names the side as in the table above,
or `yaw` and `pitch` in degrees, as `preview` takes them (yaw 0 looks from
+X, −90 from the front, pitch 90 from above), give an oblique projection
with `preview`'s image axes. The image is a `path` with a `crop` and the
background rule above, or `rows` and a `legend`; background pixels leave
the surface alone, and `background: "alpha"` on an opaque image inks every
pixel. The box `origin` and `size` (default: the object's bounds; `null` on
an axis reaches the object's far side) limits which cells may change, and
the image is placed on the box's projection as a `carve_from_views` view is
placed in its box: stretched over it, or at `cellsPerPixel` or `imageSize`
`[across, down]` cells, centred across and standing on the bottom (an
oblique view is centred both ways). So a sheet crop with the `origin` and
`cellsPerPixel` that carved the form lands on the same cells.

Each grid cell the image inks (at least `coverage` of its footprint) casts
a parallel ray along the view, or a 3 by 3 fan of rays for an oblique view.
A ray paints the solid cells within `depth` cells (default 1) of the first
solid cell it meets, so nothing behind the visible surface changes. Cells
outside the box, or of slots not in `only`, keep their slot and still hide
what is behind them. `normalLimit` (degrees, 0..90) skips a ray whose first
cell's surface normal (from the empty cells within two cells of it) is
further than that from the view direction, so a top view does not streak
down the steep sides; the reply's `steep` counts those rays. Colours
quantise to the nearest of `slots`, a legend's palette index is used as it
is, and `palette` paints one slot wherever the image is inked. A cell under
several pixels takes the commonest.

```json
{"view": "top", "path": "sheet.png", "crop": [40, 420, 520, 180],
 "cellsPerPixel": 0.18, "slots": [3, 4, 5], "only": [3], "normalLimit": 60}
```

#### Pixel art for small creatures

A creature 20 to 60 cells long carved or painted straight from a 480 pixel
view loses what makes it read: every cell averages 24 x 24 pixels, so a
pupil turns into a brown smear, teeth and nostrils vanish, spots land as
streaks, and a leg thinner than half a cell falls under `coverage` and
goes. `pixelate_views` turns the views into pixel art at the cell grid
first, in the spirit of content-adaptive image downscaling (Kopf, Shamir
and Peers, SIGGRAPH Asia 2013) and pixel-art abstraction (Gerstner et al.,
2012). It changes no cells.

- One small palette shared by every view: `colors` clusters (default 6) by
  median cut and k-means in Oklab, with the accent guard of
  `paint_from_views` (`accents`, `minShare`, `contrast`, `maxAccents`) so a
  small distinct colour (an eye) keeps its own.
- Each cell takes the colour that holds most of a centre-weighted kernel
  over its footprint, never a mean, so edges stay crisp and no in-between
  colour appears. Anti-aliased fringe pixels do not vote.
- A cell is inked when `coverage` (default 0.5) of its footprint is, or,
  with `thin` (a share, default 0.25; `false` turns it off), when it lies on
  the midline of a part thinner than a cell: a fin, a leg, a whisker.
- `features` (default on): every connected region of one colour from
  `minArea` to `maxArea` cells of area (defaults 0.15 and 6) whose colour
  lies `contrast` (Oklab, default 0.1) from the mean colour around it keeps
  at least `minCells` cells (default 1; about its area, up to 4), smallest
  first, so a pupil keeps its place inside the eye. Eyes, pupils, teeth,
  nostrils, and spots survive.
- `lines` (default on; `false`, or `{length, contrast}`): a drawn line
  thinner than a cell (an eye's ring, a mouth, a belly's edge) loses every
  cell's vote to the fill on both sides. A region of one colour thinner
  than a cell is a stroke; a cell its midline runs through for `length` of
  a cell (default 0.6) takes the stroke's colour when that lies `contrast`
  (Oklab, default 0.08) from the cell's vote, after the features, whose
  cells it never takes. A patch of one colour that lines would take whole
  (a small mouth between its strokes) stays. The anti-aliased fringe counts
  as background here, so the in-between shades along the silhouette are no
  strokes.
- `outline` (default `false`): the outline along the silhouette is a line
  too, but a dark rim painted onto a model's edge cells is seldom wanted,
  so without `outline` its pixels vote only where nothing else does, and no
  stray dark cell is left on the rim. With it the rim takes the outline's
  colour, as a sprite has.
- `mergeLines` (an Oklab distance, default 0.2; `false` keeps them apart):
  an anti-aliased outline blended into a shadow leaves shades that cluster
  apart from it, so the rim comes out in two dark colours. With `lines`,
  colours whose pixels lie mostly in strokes and within this distance of
  the commonest stroke colour are merged into it, and the palette loses
  them: one outline colour, as an artist draws it. The reply's
  `mergedLines` counts them.
- `despeckle` passes (default 1) of a majority filter then recolour a lone
  cell (fewer than two of its eight neighbours share its colour), leaving
  the kept features and lines alone.

A white eye or tooth on a white sheet is within the background tolerance,
so the background rule keys it out and the view gets a hole where the eye
was. The mask edit `fillHoles` (`true` is 0.1, or a share of the view's
ink) inks every enclosed background region up to that share again in its
own colour; pass it at the top level for every view.

`views` are `{view, path | rows, crop, legend, flip, background, ...}` as
`carve_from_views` takes them, or a top-level `path` alone reads the sheet's
2 x 2 layout as `measure_sheet` does. Each view's ink bounds become its
grid. `size` `[x, y, z]` gives the box in cells, with at least one axis; an
axis left out or `null` follows the views' ink proportions, so
`size: [null, 20, null]` makes a creature 20 cells long.

The reply holds `size`, `colors`, `accents`, `mergedLines`, `legend` (`{char: "#rrggbb"}`),
and `views`, each `{view, rows, legend, grid, inked, thin, lines, source,
features}`: `thin` counts the cells the thin rule kept, `lines` the cells a
drawn line holds, `source` is the ink
crop in pixels, `stretch` is the grid's aspect over the ink's (far from 1,
the views disagree: a top view turned 90 degrees, or a crop from another
sheet), and each feature gives its `colour` character, `area` in
cells, `cells`, `added` (cells it took from the vote), and `at` (column,
row). Its `views` go straight into `carve_from_views` (with the same
`size`) or `paint_from_views`. `png` writes the views side by side at
`pngScale` pixels a cell (default 8) for checking.

`carve_from_views` and `paint_from_views` take the same options as
`downscale` (`true`, or `{colors, coverage, thin, despeckle, features,
lines, outline, mergeLines, accents, ...}`) to do it in one call; their reply adds `downscale` with the
box, legend, and per-view counts. A carve pixelates at its `size` (at least
one axis; not with depth maps), a paint at the painted objects' box, and
then reads each pixelated view whole (`fit` `crop`, `inset` 0).

```json
{"path": "views.png", "size": [null, 20, null], "colors": 6, "png": "hopper-pixels.png"}
{"path": "views.png", "size": [null, 30, null], "colors": 8, "fillHoles": true, "outline": true}
{"views": [{"view": "front", "path": "front.png"}, {"view": "left", "path": "left.png"},
           {"view": "top", "path": "top.png"}],
 "size": [null, 20, null], "downscale": {"colors": 6}}
```

`froxel run pixelate_views --path views.png --size '[null, 20, null]' --png pixels.png` runs it
from the command line (`--lines false`, `--outline true`, `--merge-lines false`, `--fill-holes true`).

#### Optimizing to pixel-art views

A small creature carved from its views is the visual hull, a box where the
views do not see it, and one pass of `paint_from_views` gives each cell the
view its normal faces most, so colours streak at the seams and an eye can
land twice or not at all. `optimize_to_views` iterates the active object
until its orthographic projections (front, back, left, right, top, bottom;
the model facing −Y with +Z up, as `model_view` draws them) match the
pixel-art views, in the spirit of Voxify3D (Huang et al., "Voxify3D: Pixel
Art Meets Volumetric Rendering", CVPR 2026). It is an independent CPU
solver with no neural network: a bounded greedy search over the shape,
then a discrete labelling of the surface colours, deterministic, in one
undo step. Use it after `carve_from_views`, `import_mesh`, or hand
sculpting, on a creature 20 to 60 cells long.

The views are stretched over the object's box (each view's ink bounds onto
the box as the view sees it, as `paint_from_views` does), so a view pixel
is exactly one column of cells. Pass the `rows` and `legend` of
`pixelate_views` (made at the object's box), or crops of a sheet (`path`,
`crop`, the background rule, or a top-level `path` alone for
`measure_sheet`'s layout), which are pixelated at the object's box first:
`downscale` is on by default for any view that is not rows, and takes
`pixelate_views`' options. A missing right view is the left one mirrored
(`mirror`, default true).

Shape (`shape`, default on), up to `iterations` passes (default 8), each
move kept only when it lowers the energy of the rays it touches (1 per
missing or excess pixel, `depthWeight * min(|front - depth| -
depthTolerance, 4) / 4` against a depth map, and `surfaceWeight` per exposed
face), so a colour is never a reason to carve:

- an excess ray (the view empty, a cell covering it) has its column
  cleared;
- a missing ray gains one cell that touches the body and lies inside every
  other view's silhouette, nearest the neighbouring rays' depth (or the
  depth map's surface);
- with a depth map per view (`depth`, `depthPath`, calibrated against the
  views' hull as `carve_from_views` does), cells in front of its surface go
  and a front behind it is filled.

No move reaches more than `band` cells (default 3, at most 8) from the
starting surface, splits the object (`connected`, default true), or leaves
a cell thinner than `minFeature` (its shortest solid run along x, y, or z;
default 1, off; 2 keeps legs and fins two cells thick) unless it already
was. `keep` slots are never removed or recoloured.

Colour (`recolor`, default on): every surface cell takes the slot that best
agrees with the views that see it (the first solid cell of each of their
rays), each view weighted by `max(0, n · view) ^ sharpness` (default 2) so
the view facing the cell most squarely wins, plus `smooth` (default 0.6)
times the share of its surface neighbours with another slot, solved by
iterated conditional modes from the per-cell vote: colour regions stay as
patches and a speck the views disagree on joins its neighbours. A colour
under `accentShare` (default 0.04) of the views' coloured pixels is an
accent (an eye, a pupil, a nostril): a cell a view squarely paints with it
keeps it, and no cell takes one no view paints there (`accents: false`
turns this off). The views' colours land in slots of exactly those colours
(new slots in free palette entries) or, with `slots`, the nearest of those.
A view's `color: false` uses it for the shape only, and its `weight`
(default 1) lets a hero view win the edges it shares with another; the
first view listed wins a tie.

Three axis views see a boxy hull's edge cells twice: the top row of the
front view and the front row of the top view both land on them. With
`colorCarve` (default on, with shape and recolor), such a cell goes when
every ray that sees it still meets the body behind it, the cells it
uncovers take the colours of the rays that now meet them, and more of
those rays agree; then the colours are labelled again. Hard edges round
off where the views ask for it.

The reply holds, per view, `before` and `after` `{agreement, iou, color,
colorError, depthError, pixels}`: `agreement` is the pixels right in shape
and colour (within 0.06 in Oklab) over the pixels either covers, `iou` the
silhouette alone, `color` the right colour over the overlap; `agreement`
`{before, after}` is their mean. Also `iterations`, `moves`, `colorCarved`,
`added`, `removed`, `recolored`, `colorSweeps`, `surface`, `unseen`
(surface cells no view sees), `accentCells`, `blocked` (`band`, `keep`,
`connected`, `thin`, `gain`, `unreachable`: a missing ray with no cell
inside every other view, where the views disagree), `energy`, `colours`
(`{colour, slot, accent, pixels}`), `newSlots`, `downscale`, `origin`,
`size`, and `millis`.

```json
{"path": "views.png", "background": "#ff00ff", "tolerance": 90,
 "views": [{"view": "front", "crop": [86, 76, 485, 497]},
           {"view": "left", "crop": [666, 104, 498, 469]},
           {"view": "top", "crop": [119, 675, 416, 482]},
           {"view": "back", "crop": [671, 676, 496, 495]}]}
{"views": "<pixelate_views' views>", "band": 2, "minFeature": 2, "keep": [9]}
```

With `semantic` (`true` or `{weight, rounds, patches, model}`) a CLIP term
follows the colour step, so faces, eyes, and legs read as they do in the
views where the pixel counts alone are a tie. Each view and the model's view
(one pixel a cell, letterboxed onto 224 x 224 grey) go through the vision
tower of OpenAI's CLIP ViT-B/32; the tokens of its second-to-last layer give
7 x 7 patch vectors, and a patch's similarity is their cosine. Per round
(`rounds`, default 2) the views' votes in the least similar patches weigh up
to `1 + weight` (default 1) more for a recolouring, then in the `patches`
(default 8) least alike each view in turn shows its own colours there; every
change is kept only when the mean similarity rises (accents and `keep`
slots stay). The reply adds `semantic` `{scorer, start, before, after}`
(mean patch similarity of the starting model, after the colour step, and at
the end), per-view values, `rounds`, `kept`, `tried`, `patches`,
`recolored`, and `loadMs`. It needs froxel built with `--features
clip-metal` (Apple Metal; `clip` runs it on the CPU) and the weights,
`model.safetensors` of `openai/clip-vit-base-patch32` (MIT licence, about
605 MB, a separate download that Froxel never bundles), at
`models/clip-vit-base-patch32.safetensors` in Froxel's support folder, at
`FROXEL_CLIP_MODEL`, or at `semantic.model`. The model loads once per
process (about 0.6 s); a round of the views takes some 40 ms on Metal.

`froxel run optimize_to_views --args optimize.json --input blockout.vox --out fitted.vox`
runs it from the command line. Unlike `fit_to_views`, which places
full-resolution crops over a blockout of any size by a scale search and
colours from the object's slots, it works at the pixel-art grid of a small
creature and needs no placement.

#### Painting from a whole sheet

An image-to-3D shape (SF3D, TRELLIS, Hunyuan) is good from the view it was
made from and smeared on the sides it never saw. `paint_from_views` gives
every surface cell the approved sheet's colours in one call, instead of one
`project_paint` per view with their seams fought by hand. Cells are never
added or removed.

`views` is a list of `{view, path | rows, crop, legend, flip, background,
...}` as `carve_from_views` takes them, with the sheet-wide `path`,
`background`, `tolerance`, `alphaThreshold`, and mask edits at the top
level. Over MCP a
top-level `path` with no `views` reads the sheet's 2 x 2 layout (front,
side, top, back) as `measure_sheet` does. Each view's ink bounds (`fit`
`ink`, the default; `crop` takes the whole crop) are stretched over the
painted objects' box as that view sees it, so the sheet and the shape need
the same proportions, not the same size: turn and scale a mesh first
(`import_mesh` `orient`, `orient_to_views`, `fit_to_views`).

A surface cell (an empty face neighbour) is painted only from a view that
sees it: it is the first solid cell of its column from that side, so a
flipper never paints the shell behind it. Its outward normal (from the
empty cells within two cells, as `project_paint`'s `normalLimit` takes it)
picks the view. `blend` `nearest` (the default) takes the view the normal
faces most and blends the two best linearly within `seam` degrees (default
12; 0 is a hard seam) of the boundary between them, around 45 degree
normals; `blend` `soft` weights every view that sees the cell by
`max(0, normal . view)` to the power `sharpness` (default 4). A cell's colour
is the mean of the ink under its footprint, read `inset` pixels (default 2, 0 when every view is `rows`)
inside the silhouette's edge so anti-aliased background never lands on the
model; a footprint off the ink takes the nearest ink within `reach` cells
(default 3). `mirror` (default true) makes a missing right view from the
left one mirrored, and the other way. Cells no view sees with ink (a belly
with no bottom view) keep their slot; the reply's `unseen` counts them.

Colours are mixed in Oklab, then quantised: into `slots`, or by default the
slots the painted objects already use, or into `newSlots` new colours
clustered from the painted ones (median cut refined by k-means in Oklab) in
free slots, an existing slot of exactly the colour reused. With `newSlots`
the accent guard keeps up to `maxAccents` (default 4) small distinct colours
(eyes, a mouth) a slot of their own when they hold at least `minShare`
(default 0.002) of the painted cells and lie further than `contrast` (an
Oklab distance, default 0.12) from every cluster; `accents: false` turns it
off. `only` and a box `x0`..`z1` (local cells of the active object, or
world cells with `space` `world`) limit what is painted; every cell still
hides what is behind it. `objects` paints several objects together, so a
rig's parts hide each other from the views.

The reply gives `painted`, `surface`, `unseen`, `blended` (cells mixed from
two views), per view `visible`, `used`, `snapped` (footprints that took the
nearest ink), `missed` (past `reach`), and `mirrored`, the `slots` used
with their cell counts, `newSlots` (`slot`, `rgba`), and `accents`.

```json
{"path": "views.png", "background": "#ff00ff", "newSlots": 10}
{"views": [{"view": "front", "crop": [40, 201, 547, 275]},
           {"view": "side", "crop": [646, 199, 595, 280]},
           {"view": "top", "crop": [40, 636, 537, 576]},
           {"view": "back", "crop": [672, 773, 541, 276]}],
 "path": "views.png", "objects": ["body", "head"], "seam": 8, "slots": [3, 4, 5, 6, 9]}
```

`froxel run paint_from_views --args paint.json --input in.vox --out out.vox` runs it on a `.vox` from a JSON file.

`decal` lays one picture onto a curved surface around a point, so an eye,
a mouth, or a badge keeps its size and shape on a round head, where
`project_paint`'s parallel rays stretch it across the slopes (an eye drawn
from the front smears sideways on a cheek seen at 3/4). It unrolls the
surface around the point (a discrete exponential map): surface cells are
visited outward by their distance along the surface, and each takes picture
coordinates from its settled neighbours, stepped by the part of the step
in their own tangent plane, with the tangent frame carried from cell to
cell along the normal. Each surface cell then takes the picture's ink under
its footprint and paints `depth` cells (default 1, at most 16) into the
solid along its normal. Cells are never added or removed.

`point` `[x, y, z]` (a whole number is a cell's centre) snaps to the
nearest surface cell within `reach` (default 8); `ray` `{origin,
direction}` instead takes the first solid cell the ray meets, so a point
picked on screen is aimed from the camera. `size` is the width in cells
along the surface (the height follows the picture's aspect) or `[across,
down]`. `up` (default `[0, 0, 1]`) is laid onto the surface at the point;
image right is up × outward normal, so on a face looking along −Y image
right is +X, as in the front view. `normalLimit` (degrees, default 90)
stops the decal where the surface turns further than that from the point's
normal, so it never wraps round an ear or a thin fin. The picture is a
`path` with a `crop` and the background rule above (`flip` mirrors it), or
`rows` and a `legend`; colours quantise to `slots`, or `palette` paints one
slot. `only` keeps other slots as they are, and `mirror` lays the mirrored
picture on the far side of the plane too (a left eye for a right one).
The reply's `missed` counts inked picture cells no surface cell landed on,
so a decal that ran off the surface says so; `centre` is the surface cell
it is centred on and `normal` the outward normal there.

```json
{"rows": ["..llllll..", ".l......l.", "l.eeeeee.l", "..eeeeee.."], "legend": {"l": 3, "e": 4},
 "point": [9, 2, 18], "size": 10, "only": [2], "mirror": true}
```

`fit_to_views` refines the active object, a blockout from
`carve_from_views` or `import_mesh`, so that its orthographic views match
an approved views sheet, with colours from a palette. It follows the idea
of Voxify3D (Huang et al., "Voxify3D: Pixel Art Meets Volumetric
Rendering", CVPR 2026): orthographic parallel rays, so one view pixel is
one column of cells, and per view a colour loss on the first visible cell,
a mask loss that keeps the background empty, and an optional depth loss
against a reference. It is an independent implementation on the CPU with
no neural network: a deterministic discrete search instead of per-cell
Gumbel-Softmax logits.

`views` are 1 to 6 views, one per side, given as `carve_from_views` takes
them (a PNG `path` and `crop` with the background rule, or `rows` and a
`legend`; `flip`); a top-level `path`, `background`, `tolerance`, and
`alphaThreshold` apply to every view without its own. Each is placed once over the object's current projection
(cells along the view's two axes, over the object's bounds plus `margin`
empty cells, default 15% of the largest extent, at least 4) with
`compare_silhouette`'s `align`: `fit` (default), `height`, `width`, or
`{scale, offset}`, at the top level or on a view. The crop is then sampled
to one target per cell column: inside when at least `coverage` (default
0.5) of its footprint is inked, with the mean colour of the inked pixels (a
legend's slot gives its palette colour). The energy of one view pixel is:

| Case | Cost |
|---|---|
| target inside, no cell on the ray (missing) | `maskWeight` (default 1) |
| target background, a cell on the ray (excess) | `maskWeight` |
| both, with a `reference` covering the pixel | `depthWeight` (0.5) × min(\|d − dRef\|, 8) / 8 |
| both, in the colour pass | `colorWeight` (1) × min(RGB distance / 255, 1) |

where `d` is the first cell's distance from the camera side, and each
exposed cell face adds `smoothWeight` (0.1). The search has two phases.
Shape (`shape`, default on) counts mask, depth, and smoothness only, so a
colour is never a reason to carve: an excess ray is cleared; a missing ray
is filled with a run of cells every other view sees inside (within the
reference's depth span, or that of the rays around it), or one such cell
touching the body; with a reference, a covered ray's front is moved to the
reference's front; and a cell with four or more exposed faces may go, an
empty one with four or more solid neighbours may fill. A move is kept only
when it lowers the energy of what it touches, in sweeps whose order `seed`
shuffles, until a sweep keeps none or `iterations` (default 8, 0..64) run
out. Colour (`recolor`, default on) gives every cell a view sees the slot of
`slots` (default: the slots the object holds) with the least summed colour
cost over the views that see it and face it within `normalLimit` (default
60 degrees; a seen cell no view faces takes the view facing it most), the
exact optimum for that shape. A column's colour is the majority slot of
its pixels, so a sheet's thin outlines and cube bevels do not tint the
fill (and a line under half a cell drops out). A view with `color: false`
shapes the object but does not colour it, and `keep` lists slots whose
cells are never removed or recoloured. Views placed with `fit` share one
scale, the median of their own, with offsets refitted at it
(`sharedScale`, default on), since a sheet is drawn at one scale.

Three axis views cannot see the diagonal corners of a round form: the
visual hull keeps every cell no view rules out, so a round head comes out
a box with only its axis edges rounded, and those corner cells cost the
view terms nothing. `roundWeight` (default 0, off) adds a prior for them:
each cross-section along the `roundAxes` (default `yz`: front sections and
the plan) gets the superellipse inscribed in its bounds, with exponent
`roundness` (default 2.5; 2 is an ellipse), and a solid cell costs
`roundWeight` for each section it lies outside. After the shape sweeps,
surface cells outside are removed wherever no silhouette loses for it, so
every axis view stays as it was. With a `reference` object the prior is
the reference itself (cells outside it cost three times `roundWeight`), as
Voxify3D takes a mesh for the shape the views leave open. 0.3 suits a
round part such as a head; a flat-bottomed dome or a thin plate loses its
rim to it, so fit those parts without it. The reply's `rounded` counts the
cells it removed.

A feature that two views draw at places that do not meet on the model,
such as a face's eyes in the front and side views of a boxy head, comes out
twice. Fit such a part with `recolor: false` (its shape follows the sheet
and its hand-set face stays), `keep` its face slots, or turn the side
view's `color` off. Other
visible objects cover and hide in the views but never change, unless
`isolate`; `reference` (an object index or name, such as a mesh imported
with `import_mesh` `newObject`) gives the depth target. One undo step.

```json
{"views": [
  {"view": "front", "crop": [42, 178, 535, 265]},
  {"view": "left", "crop": [645, 177, 586, 266]},
  {"view": "top", "crop": [42, 568, 543, 590]},
  {"view": "back", "crop": [673, 775, 536, 269]}
 ],
 "path": "views.png", "background": "#ff00ff", "tolerance": 90, "slots": [2, 3, 4, 5, 6, 7], "reference": "mesh"}
```

The reply's `views` give each view's `grid`, its `align` (pass it back to
hold the placement), and `before` and `after`: `iou`, `missing`, `excess`,
`colorError` (mean RGB distance over the columns both cover), `depthError`
with a reference, and the pixel counts. It also has `energy` before and
after, `added`, `removed`, `recolored`, `changed`, `sweeps`, `moves`,
`palette` (`[{slot, cells}]` of the object after), and the box's `origin`
and `size`. The fit matches the views, not the sides none of them sees, so
look at a `preview` and refine by hand after it. `froxel run fit_to_views` runs it from a
JSON file on a copy of a `.vox`.

`compare_silhouette` scores the model against one concept view from a
camera, as a number and a picture. The model is drawn with `preview` and
its mask is every pixel it covers; the concept's mask is cut like a
`carve_from_views` view. The concept is placed with one uniform scale and
an offset, so its proportions are kept: `align` `fit` finds the placement
with the most overlap (from equal areas and centroids), `height` and
`width` match that extent with the bottoms and centres lined up, and
`{scale, offset: [x, y]}` gives it (concept pixel `p` lands on output
pixel `p * scale + offset`). Pass back a reply's `align` to hold the
placement still between edits, so a change in size shows. The reply has
`iou` (overlap over union), `missing` (the share of the concept the model
does not cover), `excess` (the share of the model outside the concept),
the pixel counts, the two bounds and their `aspect` (width over height),
and the overlay at `path`: the preview with the concept's outline in cyan,
the missing areas in magenta, the excess in orange, and the numbers in the
corner. `width` and `height` default to 512 tall at the concept crop's
aspect. Use an orthographic named `view` for a turnaround view and
`preset: "game"` for the hero view at the gameplay angle, with `presets` for a
project's own camera and `placementYaw` for an asset placed turned in a level
(see [preview.md](preview.md)). It writes a
file, so scripts do not have it. `froxel run compare_silhouette` is the same from the
command line, `froxel run carve_from_views` runs `carve_from_views` from a JSON file (depth
maps included; relative `path`, `depthPath`, and `depth` paths are relative
to it), and
`froxel run project_paint` runs `project_paint` (or `decal`, `shell_plates`, or
`paint_from_views` with `--tool`) from one on a copy of a `.vox`.

### Masking a concept

A turnaround sheet on a flat key colour cuts clean, but a hero view or a
photo has water, splashes, a rider, or a sky in it, and the background rule
alone leaves all of that inked: the IoU then measures the scene, not the
creature. `compare_silhouette`, `project_paint`, and every view of
`carve_from_views` and `fit_to_views` take mask edits, applied after the
background rule and before `flip`, in this order:

| Key | Default | Removes |
|---|---|---|
| `excludeColors` | none | Pixels within `excludeTolerance` (default 40, RGB distance) of any listed colour (`#rrggbb` or `[r, g, b]`): the water, a splash's white. With `rows`, the legend's `#rrggbb` colours. |
| `flood` | off | A flood fill from every pixel of the crop's border, stepping to a neighbour within this RGB distance of the pixel it comes from: a gradient sky or photo water reaches the creature's outline and stops. `true` is 24, or a number, or `{tolerance}`. Needs a `path`. |
| `mask` | none | A mask PNG, `path` or `{path, crop, background, tolerance, alphaThreshold, invert}`: it is cut as a view is and stretched over the crop, and only the pixels under its ink stay; `invert` drops them instead. A mask as large as the image shares the view's `crop`; any other covers the crop whole. Needs a `path`. |
| `erase` | none | Rectangles `[x, y, width, height]` in image pixels (the frame of `crop`): a rider, a label, a splash on the body. |
| `keepLargest` | `false` | Every inked region but the largest (8-connected): specks and a splash apart from the body. |
| `fillHoles` | off | Adds, last: every background region the ink encloses (not reaching the crop's border by 4-neighbours) that holds at most this share of the view's inked pixels is inked again in the image's colour: white eyes and teeth on a white sheet, which the background rule keys out. `true` is 0.1, or a share 0..1. Needs a `path`. |

`excludeColors`, `excludeTolerance`, `flood`, `keepLargest`, and
`fillHoles` at the top level of `carve_from_views`, `fit_to_views`, and the
other views tools apply to every view without its own (`flood` and
`fillHoles` not to `rows` views); `mask` and `erase` are per view.
Scripts pass `rows`, so they have `excludeColors`, `erase`, and
`keepLargest`. `compare_silhouette` replies with `maskEdits`: the inked
pixels `before`, the ones `excluded`, `flooded`, `masked`, `erased`, and
`dropped`, the `holes` and pixels `filled` by `fillHoles`, and `after`. A call that leaves nothing inked is an error.

How to make a mask:

- **Try the keys first.** Most hero views need only `flood: true` (raise it
  to 30 to 40 for a noisy photo, lower it to 12 if it leaks into the body),
  `keepLargest: true` for splashes apart from the body, and an `erase`
  rectangle over a rider. Read the overlay: cyan is the concept's outline
  after the edits.
- **Paint one** when the body touches the water or the rider overlaps it:
  open the concept in any editor, add a layer, fill the creature in white
  over black (or paint it opaque on a transparent layer), and export only
  that layer as a PNG of the same size. Pass it as `mask`; the auto
  background keys the black border or the transparency, so the white is
  what stays.
- **Mask the clutter instead** with `invert: true`: paint only the rider and
  the splashes, which is quicker when they are small.
- **From a matting tool:** a background remover (such as rembg or an image
  generator's alpha output) gives a PNG with transparency; pass it as the
  concept itself (`background: "alpha"`) or as `mask`.
- **Check it:** compare with the same `align` before and after; `maskEdits`
  says how many pixels each edit took, so a `flooded` count near the whole
  crop means the flood leaked through the outline.

```json
{"name": "compare_silhouette", "arguments": {"path": "hero-vs.png", "concept": "hero.png",
  "preset": "game", "flood": true, "keepLargest": true, "erase": [[412, 96, 80, 120]]}}
{"name": "compare_silhouette", "arguments": {"path": "hero-vs.png", "concept": "hero.png",
  "preset": "game", "mask": "hero-mask.png"}}
```

`froxel run compare_silhouette` takes them as `--exclude`, `--exclude-tolerance`,
`--flood N`, `--mask`, `--invert-mask`, `--erase X,Y,W,H` (repeated), and
`--keep-largest`.

### Depth maps

A silhouette says which rays meet the model; a depth map says where along
each ray the surface lies. A view of `carve_from_views` or `fit_to_views`
takes one as `depth`:

- `true`: the top-level `depthPath` at the view's crop. With `depthPath`
  given every view takes its depth from it unless it says `depth: false`.
- a PNG path, at the view's crop;
- `{path | values, crop, background, tolerance, alphaThreshold, invert,
  gamma, near, far, calibrate, back, regions, edge, detail}`.

The map is grey (its luma), white near the viewer and black far, placed
exactly as the view is: same crop (its own `crop` when the depth sheet is
laid out differently; a crop of another size is stretched over the view's),
same `flip`, same `cellsPerPixel` or `size`. Coloured pixels (saturation of
48 or more: a magenta background and its fringe) hold no depth. When the
view has a colour image (`path` or `rows`) the silhouette is the colour
image's and every grey pixel of the map holds a value; give the map a
`background` to key it as well. A view with `depth` and no `path` or
`rows` takes its silhouette from the map, keyed by the view's background
rule (pass `palette`, or give another view a colour image, for its
colour). `values` is the map as rows of numbers 0..1 (1 nearest) with
`null` for background, as a Rhai script passes it. Each ray reads the
median grey of its footprint, so outlines, eyes, and specks do not move it.

The depth is relative, so each view's map is calibrated to cells: shaped
grey `n` (after `invert`, then `n^gamma`) lies at `near + (far - near) *
(1 - n)` cells from the camera side of the box.

- `calibrate: "hull"` (the default) fits `near` and `far` by least squares
  from the silhouette hull: in each image row the nearest pixel lies where
  the hull is nearest in that row, because the view that looks along the
  row (a side view for a front view's rows, a top view for its columns)
  measures exactly that. Rows shorter than half the longest are left out
  (unless the long ones all meet one flat part), since a footprint on a
  steep surface near a pole is far from its nearest point. So a sphere's
  rim lands on its middle plane, not on the box's back. The reply gives
  the `pairs` fitted and their RMS `residual` in cells.
- `gamma: "auto"` picks the curve as well, from 0.25 to 4: the rows'
  nearest pixels cover only the near end of the map, so the curve is
  judged on the view's own silhouette contour, where a round body turns
  away at the middle of the hull along the ray; of the exponents within a
  tenth of a cell of the best, the one closest to linear wins. The reply's
  `gamma` is the one used. For a map that is not linear in depth, such as
  Depth Anything's inverse depth.
- `calibrate: "box"`: the map's lightest and darkest pixels span the box
  along the view's axis, for a relief on a flat back. Hull falls back to it
  when no view measures the map's rows or columns (a single view).
- `near` and `far` (both): the cells where white and black land; the reply
  of an earlier call gives them, to hold a calibration still.

A map that normalises each part on its own, as an image generator draws
depth like shading (a head as bright as the nearest point although it lies
behind the shell's flank), takes `regions: true`. The map is cut into
regions, one per peak (a part's nearest point) with the pixels that climb
to it, apart where neighbouring pixels jump by more than `edge` (default
0.06 of the grey range) or where the valley between two peaks is deeper
than `edge` below the lower one; a region under 6 rays joins the
neighbouring region whose value is closest. Each region is then calibrated
by the same row and column pairs, restricted to its own rays, so its
extent along the axis comes from the other views' silhouettes; a region
the lines cannot fit keeps the view's scale and meets the hull at its
nearest ray. The reply gives `regions` (calibrated on their own) and their
RMS `regionResidual`.

`detail` combines two maps: a path, or `{path | values, crop, invert,
gamma, edge}` read as a depth map at the view's crop. The view's own map
is calibrated as above and gives the order and offsets: each region of the
detail map is placed at the mean of that surface over the region. The
detail map gives the curvature: its scale is fitted per region against the
hull. So Depth Anything's map (right in order, flat inside each part) with
an image generator's (round inside each part, wrong in order) as its
detail gives one surface.

A cell stays when its centre is at or behind every depth surface less
`depthTolerance` cells (default 0); raise it to 0.5 to 1 for a noisy map.
`back: true` also removes the cells behind the surface mirrored about the
middle of the hull along the view (where a round body's rim lies), for a
view whose opposite has no map: three views (front, left, top) cannot see
the octant toward back, right, and bottom, and `back` closes it. Each
view's reply holds `depth` `{calibrate, near, far, gamma, rim, pairs,
residual, regions, regionResidual, carved}`.

In `fit_to_views` a view's map is placed with the view's `align` and
calibrated against the hull of the views' targets in the fit box; it gives
that view's depth target (in place of a `reference` object's front), so
`depthWeight` pulls each ray's first cell to the map and `depthError`
reports the mean distance.

Making the maps:

- **An image generator**: ask for the approved views sheet
  again as a depth pass, same layout and framing, flat grey, white nearest,
  black farthest, no lighting, on the sheet's key colour. Check that its
  crops line up with the colour sheet's; give `depth.crop` where they do
  not. Such maps tend to normalise each part on its own: use `regions:
  true`, and lower `edge` (0.03 to 0.04) if parts merge, raise it if moss
  and blocks become parts of their own. Read `regionResidual`.
- **Depth Anything V2** (relative, monocular): run it on the colour sheet
  itself, so the crops are identical, and save grayscale (`--grayscale` in
  its `run.py`; the default output is a coloured palette, which does not
  read as depth). Its output is relative inverse depth, white near, so no
  `invert`, and `gamma: "auto"` for its curve. On a flat-shaded sheet it
  sees parts and their order, not the roundness inside each: give it an
  image generator's map as `detail`.

```json
{"path": "views.png", "background": "#ff00ff", "cellsPerPixel": 0.1042,
 "views": [
   {"view": "front", "crop": [40, 201, 547, 275]},
   {"view": "left", "crop": [646, 199, 595, 280]},
   {"view": "top", "crop": [40, 637, 537, 575]},
   {"view": "back", "crop": [672, 773, 541, 276]}],
 "depthPath": "depth-da.png", "depthTolerance": 0.5}
```

with each view's `depth` set to `{"gamma": "auto", "detail":
"depth-generated.png"}` (the path comes from `depthPath`) for the combined
map, or to `{"regions": true}` with `depthPath` naming the generated map.

### Markers

`set_marker` names a place a game reads: a point (`ledge_top_4m`, a spawn),
a collision `box`, or a `connector`, a piece's joining end with the way it
faces. A marker belongs to an object (`object`, an index or a name; the
active object by default) and sits in its local **mesh units**: cell
`(x, y, z)` spans `x..x+1`, so the top centre of cell `(4, 4, 10)` is
`[4.5, 4.5, 11]`. A box takes inclusive cells like `fill_box` and spans
`x0..x1+1`. The marker moves with its object and follows a rename; removing
the object removes it.

The `.vox` keeps markers in an `MVMK` chunk. `export_mesh`, `export_models`,
and `froxel run export_mesh` write one glTF node per marker, named after it, at its
place in glTF axes (Y up, `(x, z, -y)`), with `extras.froxel`: `kind`,
`object`, `size`, `min`, and `max` for a box, and `direction` for a
connector, whose node `rotation` turns -Z toward the direction (Godot's
forward). The scene's `extras.froxelMarkers` lists them again with their
node index. `list_markers` gives each marker in `local`, `world`, and
`gltf` coordinates; the export replies count them by kind, so a model with
hundreds of collision boxes does not fill an agent's context, and
`reply: "full"` gives them as `list_markers` does. A script's `marker`,
`collision_box`, and `connector` make the same markers on the objects it
builds; a rerun replaces them and leaves markers placed by hand.

### Strands

A strand is a chain of cubes along a curve, each cube turned along the
path: a sedge leaf, a reed, a water weed, a catfish barbel, a fin ray. On the
grid such a shape steps; a strand bends. `add_strand` takes 2..=256 points
in the object's local cells (a whole number is a cell centre, as `sweep`
takes them), each with an optional `twist` (degrees counter-clockwise
looking along the path) and `scale` (of the section, so a leaf tapers to its
tip). `curve` `smooth` passes a Catmull-Rom curve through them. The section
is `width` to the path's left (seen from above, walking along it) by
`thickness` up, and the path is cut into the whole number of cubes nearest
its length over `step`, so the last cube ends on the last point. All three
go down to 0.125 cells, so a strand is also detail finer than the grid.
Colours are one `palette` slot, or `palettes` laid out as a `gradient`
from base to tip, `rings` every `period` cells, or `random` by `seed`.

A strand is stored as that definition, on its object, in its local cells:
it moves with the object, its bone, its rest turn, and the preview pose,
undo covers it, and `edit_strand` changes it later (a field, one point, a
new point, or a shift of the whole strand). It is never rasterized into
cells on the way to the screen or a file: the viewport, `preview`,
`model_view`, `render` (CPU and GPU), and `export_mesh` all draw the same
turned boxes, consecutive cubes of one frame and slot merged into one box.
The `.vox` keeps strands in an `MVST` chunk; MagicaVoxel skips it and shows
only cells, so `bake_strands` writes a grid copy (every cell whose centre is
inside a box) when one is wanted. An object holds at most 4096 strands and
20000 boxes. A script's `add_strand` gives strands to the object it writes,
and a rerun replaces them.

### Skin

These sculpted creatures are not drawn in grid voxels: their bodies are
irregular bricks of uneven length in staggered rows that run along the body,
each standing out a little differently. `skin` gives an object that look
without hand placing anything. The cells stay the shape (and the core under
the bricks); the skin is stored as its settings, and its bricks are derived
from the cells whenever they are drawn, so a sculpt, a script rerun, or an
undo reshapes it.

The cells are blurred (`smooth`) into a smoothed surface. Around the flow
`axis` (a body's length; `auto` takes the cells' longest spread) the surface
is cut into rows `width` apart; each row into bricks between the two
`length`s, offset from the next row by `stagger`. A brick stands `height`
past the cell faces under it, reaches `depth` in, gets a random `relief` and
`tilt`, and takes the commonest slot of the cells under it. With `follow` 0
its faces stay square to the grid, so a curve reads as steps of rows, as in
the concepts; toward 1 bricks lie on the surface like shingles. `gap` leaves
a groove between them. Parts thinner than `thin` (fins, whiskers) and the
`bare` slots (eyes, teeth) keep their cells.

The bricks are drawn, traced, and exported as turned boxes, like strands:
the viewport, `preview`, `model_view`, `render`, `export_mesh` (and its
bevel, atlas, occlusion, and bake), and `bake_scene` all show the same skin.
They move with the object, its bone, and the pose. For rig parts give every
part the same `axis`: the rows are laid out in the document's frame, so parts
that meet continue each other's rows. The `.vox` keeps the settings in an
`MVSK` chunk; MagicaVoxel skips it and shows only cells, so `bake_strands`
with `skin` writes the bricks as cells when a grid copy is wanted. At most
50000 bricks per object. A script's `skin(#{...})` sets the skin of the
object it writes (`tests/fixtures/examples/brick_fish.rhai`).

### Collision from voxels

`collision_from_voxels` writes the collision boxes instead of you, from the
object's solid cells, and running it again after an edit replaces them. A
walkable deck, a hold under it, and open holes need many boxes, not one hull.

```json
{"name": "collision_from_voxels", "arguments": {
  "prefix": "hull", "holeSize": 12, "minFeature": 2, "exclude": [14, 15, 16], "maxBoxes": 46
}}
```

The boxes are ordinary `box` markers named `hull_1`, `hull_2`, and so on, on
the active object or `object`, in its local mesh units. Only boxes with that
prefix and a number on that object are replaced; any other marker with one of
the new names is an error, so pass another prefix.

| Argument | Meaning |
|---|---|
| `holeSize` | The tolerance, default 3: the smallest empty block that stays open. No box holds an empty block this wide on each axis, clipped to the box's own size, so a hold counts, a hatch through a one-cell deck counts, and a dent in a thick wall does not. Set it a little under the smallest opening the player uses. 1 fills nothing, an exact cover |
| `layer` | Horizontal cuts between boxes lie on planes this many cells apart, from the lowest cell, unless only another height opens a hollow. Box faces stay on the cells either way, so a walking surface stays exact |
| `zBands` | Horizontal cuts by hand instead of `layer`: ascending z planes, one on each deck and walking level |
| `minFeature` | Ignore details thin on two axes, such as vines and rope: a cell needs a full square this wide in an axis plane. A deck or a wall thin on one axis stays. A one-cell diagonal holds no such square, so it goes too |
| `only`, `exclude` | Palette slots to cover or leave out. These are slots, not the boxes the stone tools take under `exclude` |
| `maxBoxes` | Most boxes. Spare boxes split the emptiest further; too many merge, cheapest added volume first, as far as `holeSize` allows. Then the boxes with the least solid are dropped, and `dropped` and `warning` say so: hollows win over coverage |

The reply is how to judge the result: `boxes`, `solidCells`, `ignoredBySlot`,
`ignoredThin`, `targetCells` (what the boxes aim to cover), `coveredCells`,
`missedCells`, `coveredPercent`, `boxCells`, `emptyFilledCells` and
`emptyFilledPercent` (empty cells inside boxes, as a share of their volume),
`merged`, `dropped`, `replaced`, and `markers`. Check the boxes with `preview`
and `overlay: "boxes"`. On a 133,000-cell hand-sculpted boat the arguments
above give 46 boxes that cover 98% of the solid with 71% of their volume empty,
where 46 boxes written by hand covered 88% with 75% empty, and the hold, the
hatch, and the hull's hole stay open.

![tests/fixtures/examples/collision_hull.rhai in the fast preview with overlay boxes: the boxes follow the stepped hull, and the hatch and the hold stay open](images/collision-hull.png)

A hollow is judged inside each box, so an opening that crosses a step of the
hull counts only the height a box sees. Keep `holeSize` a little under the
opening, and look at the overlay.

### Variants

`export_variants` turns one scripted document into a family of files. Each
item of `variants` is `{name?, params}`: `params` maps parameter names (or
`object/name`, as `set_params` does) to values, and `name` is the file stem
(letters, digits, `_`, `-`, `.`; default `variant_1`, …, unique ignoring
case). For each set the parameters are applied and every script runs, as
`regenerate` does, inside a scratch run: afterwards the document, its
parameters, and its undo history are as before. `<name>.glb` is written
with the `export_mesh` options (`merge`, `colorAtlas`, `aoStrength`,
`aoRadius`, `aoTarget`, `bake`, `gameView`, `vertexColors`, `exportHidden`, `splitObjects`,
`objectPivots`, `faceUv`, `faceUvSeed`, `faceUvSteps`) and
`<name>.vox` unless `vox` is false. The manifest JSON lists, per set,
`requested` (the values given), `params` (every parameter after clamping,
keyed `object/name`), `markers` (as `list_markers`), `bounds` (`voxel` mesh
units and `gltf`), `quads`, `voxels`, the file paths, the mesh
`options` it was written with, and `sceneShift` when the document opened
with one (see Saved scene coordinates). Every set is checked before a file is
written; a set that fails stops the call with its name and leaves the
manifest as it was.

An existing manifest is updated, not overwritten: an entry whose name
(ignoring case) is exported again is replaced in place, every other entry
is kept in its order, and new names are appended, so one piece of a family
can be redone without dropping the rest. The reply gives `manifest` (its
path), `added`, `replaced`, and `kept` (the names in each group), the
shared `options`, and under `variants` one line per set exported now:
`name`, `glb`, `vox`, `bounds`, `voxels`, `quads`, `sceneShift`, and
`markers` counted by kind (`{"box": 22, "connector": 2}`). Parameters and
marker places are read from the manifest file, which is complete either
way; `reply: "full"` returns the whole manifest instead, as written. The
top-level `options` is present while every entry was written with the same
options and omitted once they differ; each entry's own `options` is the
record (an entry kept from an older manifest without one takes that
manifest's top-level options). Other top-level fields of the old manifest
are kept. `replace: true` writes a fresh manifest with only the sets of
this call. A manifest path holding something that is not a manifest is an
error unless `replace` is set. `froxel run export_variants` is the same from the
command line, with `--replace`.

### In the editor

Every tool that edits or writes the document has a place in the editor
window, and the two share one code path. The window's Add, Remove, and
Paint modes are `mode` `empty`, a carve, and `mode` `paint`; `mode`
`intersect` is the Intersect section.

| Tool | Editor |
|---|---|
| `new_document`, `open_file`, `save_file` | File menu |
| `inspect_document`, `get_voxel`, `get_voxels` | Document section, the hovered cell |
| `batch` | Script section: a script calls the same tools in order, and Regenerate is one undo step that changes nothing when the script fails |
| `set_voxel`, `set_voxels` | Brush, Line, Circle, Square, Face, Mutator |
| `fill_box` | Box tool with Fill |
| `fill_ellipsoid`, `fill_rounded_box` | Generator: Ellipsoid, Rounded box |
| `generate` | Generator: every kind (Ellipsoid, Rounded box, Cylinder, Cone, Pyramid, Torus, Perlin, Tree, Helix, Conifer) and its options, drawn from the tool's schema; a drag is the box, the active slot is `palette`, and Add, Remove, and Paint apply the cells |
| `fill_tube` | Tube tool: drag from the start radius to the end radius; Chain adds a point per drag and Smooth curves through them until Finish; Flatten, Roll, and Blade shape it; Flat ends cuts it square (`caps` `flat`); Solid, Rings, Stripes, or Random with a second slot |
| `sweep` | Sweep section: Points (one per line, Point at selection adds the selection's centre), Smooth, Rectangle (Width, Height, Radius) or Polygon, Palettes, Bands, Rings, or Random, Period, Mode, Seed |
| `trim_outline` | Trim section: Outline (one point per line, Point at selection adds the selection's centre), Smooth, Inset, Only, New skin, Slot, Thickness; Trim inside the selection's box or on the whole object |
| `carve_from_views` | Carve from views section: three view rows (on, side, Image…, crop, Flip, depth map…), Cells / px, Size, Origin (World), Background (Auto, Alpha, Key with tolerance), Colour from views or the active slot, Shell, Smooth, Depth (Hull or Box, Invert, Back, tolerance), Depth parts (Auto curve, Regions, Edge), Depth detail…, Pixel art (Downscale, colours), Intersect (Keep inside only), Carve |
| `mode` `intersect` | Intersect section: Shape (Box, Ellipsoid, Rounded box with Radius) inscribed in the selection's box, Keep inside |
| `project_paint` | Paint from view section: View, Flip, Image…, Crop, Background, Scale (Fit box or Cells / px), Box origin and size, Depth, Normal limit, Only, Colour from image or the active slot, Mirror, Paint |
| `paint_from_views` | Paint from views section: Sheet… (empty takes the Carve from views views), Background, Blend (Nearest with Seam, Soft with Sharpness), Mirror missing side, Colours (Used, New with New slots and Keep accents, Slots), Pixel art (Downscale, colours), Inset, Reach, Only, Objects (All visible), Paint from views over the selection's box or the whole object |
| `decal` | Decal section: Image…, Flip, Crop, Background, Point (At selection, World), Up, Size, Depth, Reach, Normal limit, Only, Colour from image or the active slot, Mirror, Lay decal |
| `pixelate_views` | Pixelate views section: Sheet… (empty takes the Carve from views views), Background, Size, Colours, Keep (Features, Thin, Despeckle), Lines (Lines, Outline, Merge, Fill holes), PNG…, Pixelate (one line per view under it) |
| `optimize_to_views` | Optimize to views section (the views of Carve from views, pixelated at the object's box): Moves (Shape, Colour, Carve), Colour from (per Carve row), Colours, Passes, Band, Min feature, Smooth, Sharpness, Accents (Guard and share), Slots, Keep, Semantic (CLIP, rounds, patches; with the clip feature), Optimize (each view's agreement before and after in the status) |
| `measure_sheet` | Measure sheet section: Sheet …, Background, Count parts, Measure (views, checks, and parts listed under it), Use crops (into the Carve from views rows) |
| `compare_silhouette` | Compare silhouette section: Concept Image…, Crop, Background, Flip, Exclude (colours and tolerance), Flood (and its step), Mask (…, Invert), Erase (one rectangle per line), Largest only, Camera (Viewport, Game, Front, Left, Top), Align (Fit, Height, Width), Compare; the overlay shows in the viewport's bottom-right corner until Hide overlay; MCP `compare_silhouette` over the control port shows it there too |
| `import_mesh` | File > Import Mesh… and the Import mesh section: File, Size, Voxel, or Scale, File is Z-up, Rotation, Position, Anchor, Solid, Parity, or Shell, Texture or Vertex colour, Slots, New slots, Tolerance, Mode, New object, Orient to views (with the Orient to views options), Clean, Coverage (share, Keep thin), Min feature |
| `orient_to_views` | Orient to views section (the views of Carve from views): Turns (All 24 or Upright), Fine steps (step, range, Tilt), Size (Keep, Longest, Height), Orient |
| `carve` | Remove mode with Box, Generator, or Tube |
| `check_model` | Model check section: Symmetry, Check; each finding selects its object and picks its cells |
| `list_library` | Library window: the model list, its categories, search, and a parametric model's sliders |
| `insert_library` | Library window: Insert voxels, after the parameter sliders |
| `repair_model` | Model check section: a finding's repair buttons (Remove stray voxels, Keep largest part, Fill pockets) preview the change, then Apply or Cancel |
| `components` | Components section: Joined by, Keep, Min cells, Seed and Anchor (At selection), Offset, Name; List, Keep largest, Remove small, Delete, Move, Split |
| `deterrace` | De-terrace section: Mode (Blocks: Size, Fill, Tolerance; Stagger: Run, Jitter, Seed), De-terrace over the selection's box or the whole object |
| `reduce_palette` | Reduce palette section: Colours (Cluster with Colors and Keep accents, Snap with Palette, Despeckle only), Despeckle passes, Min same, Protect, Reduce palette over the selection's box or the whole object; Import mesh's Clean checkbox uses these options |
| `surface_stroke` | Surface stroke section: Points (one per line, Point at selection, World), Smooth, Width, Depth, Reach, Only, Groove, Mirror, Stroke with the active slot |
| `shell_plates` | Shell plates section: Layout (Rings, Voronoi), Rings, Central, Band and its plates, Rim, Plate slots (ring, central, band, rim), Seams (slot or Groove), Seam size, Depth, Facing, Only, Variation (Jitter, Symmetric, Seed), Paint plates over the selection's box or the whole object |
| `recolor` | Recolor section: Slots (pairs `from>to`), Mirror, Recolor over the selection's box or the whole object |
| `mirror` | Mirror row (on, X/Y/Z, At; empty At is the object's centre) in Paint from view, Surface stroke, and Recolor, and Mirror under the tool options for the viewport's brush and shape tools (`set_voxels` and the fills) |
| `blend_shapes` | Blend shapes section: Shapes (one per line: sphere x y z r, ellipsoid x y z rx ry rz, box x y z sx sy sz [round], capsule x0 y0 z0 x1 y1 z1 r0 [r1], torus x y z radius thickness, then sub or int, k=, slot=, rot=x,y,z; Shape at selection adds an ellipsoid over the selection's box), Smooth k, Grow, Nearest or Last, Seam, Mode, Mirror x |
| `loft` | Loft section: Points (one per line, x y z then optional rx ry roll flatTop noise frequency; Point at selection adds the selection's centre), Smooth, Round ends, Radii, Roll, Flat top, Noise, Lumps, Palettes, Rings, Stripes, or Random, Period, Mode, Seed |
| `deform` | Deform section: Bend, Taper, Twist, Displace, or Scale; Axis, Origin, Length; Angle and Toward, Start and End, Amplitude, Scale, Octaves, Bias, Seed, or Point (the selection's centre), Factor, Radius, Falloff; Min feature; over the selection's box or the whole object (Scale: about the selection's centre) |
| `brush` | Sculpt tool (**S**): Inflate, Deflate, Smooth, Flatten, or Grab; Radius, Strength, Falloff, Only. A drag lays dabs on the surface; Grab pulls the pressed point along the drag in the view plane. One undo step per drag |
| `break_end` | Break section: Point (or Point at selection), Normal with ±X/Y/Z, Depth, Splinters, Length, Thickness, Taper, Rim bias, Bark, Sapwood, and Tip slots, Seed |
| `exclude` (on the stone tools) | Protect section: one box per line, Add selection, Clear; Scatter, Joints, Weather, Bark, Planks, Cavity, Radial relief, Foliage, and Growth use it |
| `scatter` | Scatter section: Pieces, Kinds, Size, Palettes, Clump, Seed, over the selection's box or above the whole object |
| `column_relief` | Relief section: Facing ±X/±Y, Palette, Width, Out, Crown, Top, Lower, Depth, Seed, Raise columns on the selection's box or the whole object |
| `joints` | Joints section: Columns, Courses, or Cracks, Spacing, Course (or Density), Width, Depth, Dirt, Only, Seed, over the selection's box or the whole object |
| `weather` | Weather section: Chip, Chip size, Pits, Pit depth, Broken, Noise, Density, Patch, Only, Seed, over the selection's box or the whole object |
| `bark` | Bark section: Along X, Y, Z, or Points (Smooth, From Sweep), Palettes, Dirt, Width, Length, Depth, Cracks, Only, Seed, over the selection's box or the whole object; the status line carries `warning` |
| `planks` | Planks section: Along X or Y, Height, Palettes, Dirt, Width, Length, Gap, Thickness, Ragged, Dark, Nails, Knots, Only, Seed, over the selection's rectangle or the whole object's, keeping the Protect boxes |
| `cavity_tint` | Cavity section: Radius, Dark, Lighten, Pairs, Shades, Only, over the selection's box or the whole object |
| `radial_relief` | Radial relief section: Kind (flutes or gores), Count, Axis, Center, Phase, Width, Range, Ends, Fade, Profile, Depth, Shade, Light, Ribs (slot, width, height), Only, Jitter and Seed; Cut recesses on the selection's box or the whole object, keeping the Protect boxes |
| `foliage` | Foliage section: Volume (Ellipsoids, with Ellipsoid at selection, or From slots), Palettes, Core, Size, Gap, Flatten, Ragged, Light, Dark, Masses, Groove, Keep, Seed; Grow crown within the selection's box, or the whole crown with nothing selected |
| `moss`, `algae`, `vines` | Growth section: Moss (Caps or Cushions), Algae, or Vines, Palettes, Amount, Noise, Faces, Facing, Band, Only, Paint, Curtains, Thickness, Size, Gap, Exposure, Drapes, Length, Blooms, Bloom chance, Seed, over the selection's box or the whole object |
| `smooth` | Smooth section: Passes, Fill at, Remove at, over the selection or the whole object |
| `set_palette` | Palette dock (colour and alpha, and a hex field: `#rrggbb` or `#rrggbbaa` and Return) and the Material section (type, motion, and each type's sliders, labelled and ranged from its schema) |
| `set_face_uv` | Face UVs section: Face UVs on or off, Seed, Steps (labelled and ranged from its schema) |
| `set_tool` | The tool strip, Add/Remove/Paint, the palette's active slot, and the tool options row's Size, Shape, Seed color, and Density |
| `set_active_object`, `add_object`, `set_object`, `remove_object` | Objects tree and the Object inspector |
| `mirror_object` | Object inspector: Mirror X, Y, Z and Mirror bones too |
| `clear_object` | Clear object section: Clear empties the active object |
| `add_strand`, `edit_strand` | Strand tool (**H**): click points on cells, strands, or in the air facing the camera, then Enter or Finish; click a strand to select it and drag its handles or the strand, Shift-click inserts a point, Delete removes a point or the strand; Width, Thickness, Step, Straight, and Solid, Gradient, Rings, or Random with Slots apply to the selected strand and the next one |
| `list_strands`, `remove_strand`, `bake_strands` | Strands section: the active object's strands (a name selects it in the Strand tool), ✕ to remove, Bake, Remove all |
| `set_modifiers`, `clear_modifiers`, `get_modifiers` | Modifiers section: Add modifier stack, Stack on, each modifier's checkbox, Up, Down, Remove and settings (Mirror axis, Touching, at; Recolor from, to, Active; Array count, x, y, z; Bevel size; Noise amount, scale, seed; Smooth passes, fill at, remove at), Add Mirror, Add Recolor, Add Array, Add Bevel, Add Noise, Add Smooth, Bake (keep result), Remove stack (keep source) |
| `terrain` | Terrain section: Kind (Hills, Island), Size, Height, Feature, Roughness, Seed, Water level, the Ground, Sand, Rock, Water, and Road slots (0 leaves one out), Roads (one polyline per line), Road width, and Build terrain |
| `scatter_instances` | Scatter copies section: Brush (Object mode drags paint linked copies along the stroke, Spacing apart, placed as one undo step), Count, Reach (the box around the active object's base), Spacing, Seed and its dice, Scale min and max, Rotation min and max, On (Plane, or another object to stand the copies on, `surface`) and Avoid (`avoidSlots`), Preview (the planned copies as boxes in the viewport, with the Planned count), and Scatter |
| `instance_object`, `set_instance`, `make_independent`, `list_templates` | Linked instance section: Place linked copy, Template (its name), Instances count, Recolor (from, to, ✕, Add), Select instances, Make independent; Object mode X, Y, Z turn one instance |
| `set_parent`, `group_objects`, `ungroup`, `snap_object` | Objects tree (children indented; drag a row onto another to parent it, drop below the rows or Unparent to unparent); Hierarchy section: Parent (None or another object), Children count, Group selection, Ungroup, Grid and Snap to grid, Connector, the target connector, and Meet; the Object inspector's position and Object mode drags, turns, and flips take the children along |
| `skin` | Skin section: Bricks on or off, Axis, Length, Width, Height, Depth, Relief, Stagger, Tilt, Follow, Gap, Smooth, Thin, Seed, Bare (+ the active slot), Bake |
| `split_object` | Split object section: Boxes (one per line), World cells, Slots, Invert, Copy, Into (New object with a Name, or an existing object), Split |
| `split_parts` | Split parts section: Parts (one line per part: `name x y z`, `name bone=NAME`, `name marker=NAME`, with `\| nx ny nz ax ay az` planes), Seed at selection, World, Distance (through the solid), Source (Remove), Bind (to bones), Split parts |
| `space` | World cells in Split object, World beside Origin in Carve from views and beside Box in Paint from view; the viewport tools pick cells in place, so they need none |
| `add_bone`, `set_bone`, `remove_bone`, `bind_object`, `list_bones` | Bones tree, the Bone inspector, the Object inspector's Bone |
| `place_joints`, `set_bone` `joint` | Bones tree: Place joints and its snap; the Bone inspector's Pivot at joint |
| `set_pose`, `clear_pose` | Pose section |
| `solve_ik` | Pose section: Reach, with Target, Chain, and Pole |
| `walk_cycle` | Clips section: Walk cycle, Generate walk |
| `retarget_clip` | Clips section: Import clips… |
| `pose_at_clip` | Clips section: the timeline's playhead (click or drag), Time, Play, Loop |
| `move_clip_key`, `remove_clip_key` | Clips section: drag a key mark on the timeline; pick one and Delete key |
| `set_clip_interpolation` | Clips section: the Linear, Step, Smooth choice on each bone row |
| `add_clip`, `set_clip_keys`, `list_clips`, `remove_clip` | Clips section: Add, Key pose at a time, Delete |
| `undo`, `redo` | Edit menu |
| `render` | Render mode and Save render; the Render panel's Path tracer (Samples, Adaptive, Noise threshold, Min samples), Sky, and Sun sliders are its arguments, labelled and ranged from its schema |
| `preview`, `model_view` | Render section: Save preview, Save model view, from the window's camera; Camera section: Game view, Camera presets… for `presets`, Placement turn for `placementYaw`; Sheet of files…, Sheet of variants…, and Reference… for a contact sheet; Markers on preview for the overlay; Counts on preview for `countsLabel`, counted with the Export panel's options; Preview light and Light presets… for `lighting` and `lightingPresets` |
| `set_view` | Orbit, pan, and zoom in the viewport; View > Frame Selected (.) and Frame All (Home, Fn+Left Arrow on a Mac laptop), and a double click on an Objects row; Camera section: Orthographic, Game view (with Camera presets… and Placement turn); Render panel: One frame and Temporal smooth; Clips section: Onion skin, Before, After |
| `set_script`, `get_script`, `set_params`, `list_params`, `regenerate` | Script section |
| `set_marker`, `remove_marker`, `list_markers` | Markers section: the list with ✕ to remove, Name, Point, Box, or Connector with Facing, Add at selection |
| `collision_from_voxels` | Markers section, Collision from voxels: Prefix, Layer, Z bands, Min feature, Hole size, Only, Leave out, Max boxes, Build collision; the status gives the box count, the solid covered, and the empty cells filled |
| `export_variants` | Export section: Export variants… picks a variants JSON file and a folder and uses the section's options; Replace manifest is `replace` |
| `export_sprites` | File > Sprite Studio (and Sprites in the status bar): Preset…; Directions 2, 4, 8, 16, first yaw, pitch; Rows (Current pose, Rest pose, each clip with fps and Loop); Frame w, h, padding, Fit scale or px/voxel, Smooth edges, Active object only; Light (Viewport light or a preset) and Transparent or a colour; Metadata (JSON, None), Export PNG…, Cancel |
| `export_sprite_animation` | Sprite Studio: Export animation… (the player's row and direction) |
| `export_mesh` | Export section and File > Export Mesh, with Profile (desktop, mobile, web, Load…, Save…) and Budget (Triangles, Bytes, Texture, Strict), LOD (Full, 1/2, 1/4, 1/8) and LOD fill, Bevel and Bevel mode (Cubes or Edges; the viewport's Bevel box previews it), Occlusion, AO radius, AO target; Bake light with its occlusion, distance, rays, sun and ambient energy and colour, softness, Sun from Light, and Light preset |
| `export_models` | File > Export Models and the Export section's Export models: pick `.vox` files and a folder |
| `project_status`, `build_project` | Project section: Open project…, the outputs (✓ fresh, • stale with the reason), Build stale, Rebuild all, Refresh, Close |
| `export_tileset` | Export section: Origin (Bottom centre, Centre, Corner), Collision, Export tileset…, with the section's options and budget |
| `bake_scene` | Export section's Bake scene…: pick a scene JSON file and a `.glb`; Bake light's values replace the file's when it is on |

The screenshot, `ui_inspect`, and `ui_click` tools drive the window and have
no control of their own, and `reload` restarts this server, not the window.

### What this server does not do

Render mode in the window path-traces on the GPU; saving that frame is a window
command. `render` traces a frame of its own, on the CPU or with `gpu` on the
GPU, and `model_view` draws a flat one without lighting. It does not drive
every mouse tool by name. `ui_click` hits the controls `ui_inspect` lists,
including sliders and palette cells, plus a stamp in the viewport, and clicks
the pointer on any other widget. Voxel changes also go through `set_voxel`,
`set_voxels`, and `fill_box` on the active object. Screenshots need the
connected window.

Batch export checks all destinations before writing. Names that resolve to the
same path, including links, `..` aliases and case-only differences, are rejected
as a malformed batch. Other per-model failures remain independent: a failed
source does not prevent valid sources from exporting.

## Saved scene coordinates

Froxel-authored `.vox` saves keep world voxel positions and marker positions across
reopening, including negative cells below the ground plane and a deliberately moved
object. A small `MVOR` version 1 chunk stores the editor-to-file shift. Foreign files
without it still open centred horizontally and resting on the lowest voxel. Local
cells may be rebased to the model box on load; use the returned object position or
world/glTF marker coordinates rather than assuming the old local origin. This is
the shared file path for MCP, the editor and CLI saves; MagicaVoxel ignores MVOR.

So a document exported, saved, reopened, and exported again gives the same glTF
frame and marker values, and `export_variants` writes each `.vox` in the frame of
its `.glb` and manifest entry. A Froxel file older than `MVOR` that carries a script
or markers (`MVSC`, `MVMK`, which only Froxel writes) opens in the frame of its node
positions, the one its manifest and glb were written in, not centred.

The centring of a foreign import is kept by a later save, so such a document stays
in that frame. Whenever world positions differ from the file's node positions,
`open_file`, `inspect_document`, `export_mesh`, and `export_models` state it as
`sceneShift` `[x, y, z]` (world = file + shift) with `sceneShiftNote`; an
`export_variants` manifest entry records `sceneShift`; the editor adds it to the
status line after opening; and `froxel run export_mesh`, `froxel run export_variants`, and `froxel bridge`
print it. To return to the file's frame, subtract the shift from each object's
position.
