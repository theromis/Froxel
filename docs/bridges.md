# Godot and Blender

The bridge is new in 0.2.0. Each release has the Godot plugin and the Blender
add-on as zips next to the Froxel downloads.

Froxel can serve the open document on `127.0.0.1`. Godot and Blender connect
as clients, edit the script parameters, and import a glTF. Bake keeps a plain
scene or a Blender object after Froxel stops.

The export is the same glTF as File → Export Mesh: Y-up, a palette texture,
bones, and clips when the document has them. From the editor, the bridge uses
the options on the Export panel. The headless command uses the defaults
(merged faces, palette texture, hidden objects left out, one mesh);
`--color-atlas` switches it to the colour atlas (see `export_mesh` in
`docs/mcp.md`), which needs a model without bones. `--ao STRENGTH` (0 to 1)
and `--ao-radius CELLS` bake ambient occlusion, and `--ao-target
vertex|texture|both` says where it goes, as the `export_mesh` options
`aoStrength`, `aoRadius` and `aoTarget`. `--bake JSON|FILE` paints ray-traced
occlusion and a sun with shadows into the atlas (with `--color-atlas`), as the
`export_mesh` option `bake`; the glb's material is then unlit.

An `evaluate` reruns every object script, then writes the glTF. Hand edits on
a scripted object are replaced by that run. An object with no script is
exported as it is. Sending no values still reruns the scripts at their
current parameters. If a value is rejected or a script fails, the document
stays as it was.

## Headless

```sh
froxel bridge --input tests/fixtures/examples/lily_pad.vox
froxel bridge --input model.vox --port 0
```

`tests/fixtures/examples/lily_pad.vox` has a script with four parameters, so it is a good first
test. A model with no script, like `examples/frog.vox`, still imports but shows
no sliders.

The default port is 29771. `--port 0` binds a free port. The process prints

```text
FROXEL_SESSION=/tmp/froxel-bridge-…/session.json
```

and serves until it exits. Copy that path into Godot or Blender. Do not open
a session file from someone else: it contains the token, and the token is
checked on every request.

## Editor

```sh
froxel --bridge 29771 tests/fixtures/examples/lily_pad.vox
```

`FROXEL_BRIDGE_PORT` is the port when `--bridge` is omitted. The session path
is printed on stderr and shown in the status bar. The Mac App Store build
cannot open the bridge port; use the dmg or Homebrew Froxel. Each
`evaluate` from a client is one undo step in the window. Voxel edits made in
the window are included in the next import.

## Markers

A baked glb carries the document's markers (`set_marker`, or a script's
`marker`, `collision_box`, and `connector`) as nodes named after them, with
`extras.froxel` (`kind`, and `size`, `min`, `max` for a box or `direction`
for a connector) and the scene's `extras.froxelMarkers` list. Read collision
and ledges from there instead of computing them again.

## Godot

![The FroxelBridge node in Godot 4.5: the lily pad in the 3D view and its radius, notch, direction, and seed sliders in the inspector](images/godot-bridge.jpg)

Unzip `froxel-<version>-godot-addon.zip` into the project folder. It creates
`addons/froxel_bridge`. Then enable Froxel Bridge in Project Settings →
Plugins. Once the Asset Library listing is accepted, the AssetLib tab finds it
as Froxel Bridge and installs the same files (see
[registries.md](registries.md#godot-asset-library)). From a clone, copy `godot/addons/froxel_bridge` instead; `godot/` is
an example project with the plugin already enabled.

Create a Node3D of type **FroxelBridge**. Set **Session File** to the printed
path and click **Connect / Refresh**. Parameters show up under the object
name. A `floats`, `vec2s`, or `vec3s` parameter is a PackedFloat32Array,
PackedVector2Array, or PackedVector3Array in the inspector; a list that is too
long or out of range is reported in **Bridge Status**. Edits update the preview after a short pause. Set **Bake Path** and
click **Bake standalone scene**. The `.tscn` is a normal scene with embedded
resources. The bridge node does not poll during a running game.

### Bake settings

By default a bake is the glTF as it was imported: one unit per voxel, the
document's origin, and no collision. The **Bake** group on the node makes a
scene that is ready to place instead:

| Setting | Default | Effect |
|---|---|---|
| **Bake Voxel Size** | 1 | Metres per voxel. 0.04 makes a 25-voxel model 1 m. |
| **Bake Origin** | Source | Source keeps the document's origin. Center and Bottom Center use the bounds of the geometry, so a tree or a rock stands on its origin. |
| **Bake Apply Transform** | off | Bakes the node's own position, rotation and scale. The scene placed at the origin of another scene looks as the preview looks here. |
| **Bake Collision** | None | Adds a StaticBody3D. Box and Capsule enclose the entire scene. Trimesh follows the static triangles, leaving doorways open. |

The preview uses the voxel size and the origin, so what you see is what is
baked. With any setting changed, the scene has an unscaled root named
`BakedFroxel` with a `Visual` child (the geometry, carrying the scale and the
offset) and, with collision, a `Collision` child whose `Shape` is not scaled.
Placing the scene sets the root's position, so the offset is kept. Do not set
a voxel size and also scale the node with **Bake Apply Transform** on, or the
scale applies twice. The collision layer and mask are Godot's defaults; set
them on the instance. Choose Trimesh when the player must walk between
objects or along uneven ground. Box and Capsule are cheaper for simple props.

A bake is written beside the target as `<name>.baking.tscn` and moved over it
only when it is complete, so a bake that fails leaves the previous scene in
place.

Headless, one scene per object in `variants.json`. A value may be a parameter
name, `objectName/name`, or the id `index/name`. A bare name has to be unique.

```sh
godot --headless --path godot \
  --script res://addons/froxel_bridge/bake.gd -- \
  --session "$FROXEL_SESSION" \
  --out res://baked/pad_%d.tscn \
  --variants variants.json
```

```json
[
  {"radius": 8, "seed": 1},
  {"radius": 14, "seed": 2}
]
```

A list parameter takes a JSON list, for example
`{"shore": [[0, 0], [12, 4], [20, 3]]}` for a `vec2s`. A variant that is too
long or out of range stops the bake with the reason, and no scene is written
for it.

The same bake settings, headless. Without them the scenes are the raw import.
The headless node has no transform of its own.

```sh
godot --headless --path godot \
  --script res://addons/froxel_bridge/bake.gd -- \
  --session "$FROXEL_SESSION" \
  --out res://baked/pad_%d.tscn \
  --variants variants.json \
  --voxel-size 0.04 --origin bottom_center --collision box
```

`--origin` is `source`, `center` or `bottom_center`; `--collision` is `none`,
`box`, `capsule` or `trimesh`. Use `--collision trimesh` for a static
level. It costs more memory than a bounding shape and does not follow animation.

From a script on a node that is already in the tree:

```gdscript
bridge.session_file = session_path
bridge.connect_bridge()
var error := await bridge.wait_schema()
error = bridge.set_parameter("radius", 12.0)
error = bridge.set_parameter("shore", [[0, 0], [12, 4]])
error = await bridge.bake_to("res://baked/pad.tscn")
```

The settings are properties of the node (`bake_voxel_size`, `bake_origin`,
`bake_apply_transform`, `bake_collision`), so a script sets them before
`bake_to`.

`wait_schema` and `bake_to` return `""` on success, or the error text,
including the server's own message. They wait up to 420 seconds, a minute
longer than the server waits for a reply; pass `timeout_msec` to change it.

`mesh_library.gd` turns an `export_tileset` glb into a GridMap MeshLibrary;
see [tilesets](export-profiles.md#tilesets).

Godot 4.3+ is the target; 4.5 and 4.8 are tested. The glTF import uses
`GLTFDocument`.

## Blender

![The Froxel tab in Blender 5.2: the lily pad in the 3D view and its sliders and Bake into scene in the sidebar](images/blender-bridge.jpg)

The add-on is a Blender extension (`blender_manifest.toml`). Install
`froxel-<version>-blender-addon.zip` from Preferences → Get Extensions →
Install from Disk (or drop it on the Blender window), then enable Froxel
Bridge. It asks for two permissions: network, for the bridge on `127.0.0.1`,
and files, for the session file and the glTF. Once it is on
extensions.blender.org, Get Extensions finds it as Froxel Bridge (see
[registries.md](registries.md#blender-extensions)). From a clone, build the
same zip with

```sh
blender --command extension build --source-dir blender/froxel_bridge --output-dir dist
```

and install `dist/froxel_bridge-<version>.zip`. In the 3D View sidebar, open the **Froxel**
tab, choose the session file, and click **Connect / Refresh**. Sliders match
the script parameters and stop at their range. A list parameter is a text
field holding JSON, such as `[[0, 0], [12, 4]]`; the label gives its longest
length. **Bake into scene** duplicates
the current import under an empty named `FroxelBake` and leaves the live
preview in place.

Blender 4.2+ is the target; 5.2 and 5.3 are tested. The glTF importer add-on has to
be enabled, which it is by default.

## Refresh on save

Off by default. Turn on **Refresh On Save** (Godot: the node's **Refresh**
group) or **Refresh on save** (Blender: the Froxel tab) and the client asks
the bridge once a second how many times the document was saved. A save is
File → Save in the window, or, for `froxel bridge --input`, the input file
written by any program: the headless bridge reads it again before the next
request (a file that does not open keeps the document as it was and is
reported on stderr). When the count changes the client asks for the schema
again and imports the saved document:

- a parameter not edited in the client takes the saved value;
- a parameter edited in the client since the last refresh that the save also
  changed is a conflict. **On Conflict** settles it: Keep Mine (the default)
  keeps the client's value and sends it back, so Froxel's document has it
  again; Use Froxel's takes the saved value. The status names the
  conflicting parameters, and Godot also warns in the Output panel;
- with nothing of the client's to send back, the import is an `export`: the
  document as saved, with no script run, so hand edits on a scripted object
  stay.

A Froxel without `status` answers it with an error; the client then says so
once and stops asking. The bake settings and Bake are unchanged.

## Protocol

One client at a time. The first request has to arrive within 5 seconds and
carry the right token, or the connection is closed, so a silent or unknown
peer cannot hold the slot. UTF-8 JSON objects separated by a newline, at most
65536 bytes per frame. TCP fragments are accepted. There are no shell
commands and no client-supplied paths.

The session file is mode 0600 on Unix:

```json
{"v":1,"host":"127.0.0.1","port":29771,"token":"…","root":"/tmp/froxel-bridge-…"}
```

Every request carries `v`, `id`, and `token`. `id` is a nonnegative integer
and must increase on that connection. A malformed frame closes the
connection. A well-formed request that fails returns `error` and leaves the
connection open.

```json
{"v":1,"id":1,"token":"…","op":"describe"}
{"v":1,"id":2,"token":"…","op":"evaluate","values":{"0/radius":8.0}}
```

Replies echo `v` and `id`:

- `status` (asked with `{"op":"status"}`): `saves`, how many times the
  document was saved since the bridge started (the headless bridge counts
  each change of its input file), and `unsaved`, whether it has edits since
- `export` (asked with `{"op":"export"}`) is answered with `result`: the glb
  of the document as it is, with no values and no script run
- `schema`: `parameters`, each `{id, name, object, objectName, type, value, min?, max?, maxLen?}`, and `server`, the Froxel version that answered
- `result`: absolute `path` of a glb inside the session directory
- `error`: `message`

`id` on a parameter is `objectIndex/name`. A bare name is accepted when only
one parameter has it.

Types:

| type | JSON | notes |
|---|---|---|
| `bool` | `true` / `false` | not coerced from a number |
| `int` | integer | inclusive `min` / `max` |
| `float` | number | inclusive `min` / `max` |
| `color` | `[r, g, b]` or `[r, g, b, a]` | whole 0..255, or 0..1 when every component is at most 1 and one has a decimal point; alpha is ignored |
| `floats` | `[a, b, …]` | every number in `min` / `max`; at most `maxLen` entries |
| `vec2s` | `[[x, y], …]` | each coordinate in `min` / `max`; at most `maxLen` points |
| `vec3s` | `[[x, y, z], …]` | each coordinate in `min` / `max`; at most `maxLen` points |

A frame is at most 65536 bytes, so keep the lists of one `evaluate` below
about 4000 numbers in all. A reply that would be longer, such as the schema
of very many parameters, is an `error` that says so.

Up to eight clients can be connected at once, each on its own connection,
so Godot and Blender can share one bridge. A wrong `v` and a wrong token
have their own `error` messages, and a connection has 5 seconds in all to
send its first valid request.

The scripts of one `evaluate` share a 300-second limit. A run past it
returns `error` with `bake timed out after 300 s`. The server answers every
request within 360 seconds, the limit plus a minute for a request queued
behind the editor and for the export; past that the message is `bake timed
out after 360 s` (or `describe timed out after 360 s`).

Omitted keys keep their current values. Unknown keys, a wrong type, or a
value outside the range is an error and does not write a new glb. The latest
eight glbs are kept. Stopping Froxel deletes the session directory, so bake
before stopping. On macOS, Linux, and FreeBSD that includes Ctrl-C and
SIGTERM. On Windows, Ctrl-C in the console leaves the directory in the temp
folder.

Refresh reconnects and asks for the schema again. The client does not
reconnect on its own.
