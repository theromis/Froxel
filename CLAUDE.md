# Froxel

The editor is the Rust crate at the repository root. `cargo run` opens it.
The binary is `froxel`.

## Editor roadmap

When asked to continue the editor plan, follow [docs/editor-roadmap.md](docs/editor-roadmap.md).
Start at its first unchecked item and update it after each verified step.
For the stability audit or after completing the feature roadmap, follow
[the 2026-12-15 audit](docs/audit-2026-12-15.md). Reproduce the open
persistence bugs with `python3 tests/audit_modifiers.py -v` on a fresh
release build before implementing fixes.

## Layout

`src/main.rs` is the window. `i18n.rs` is the interface language: `tr!`, `trf!`,
and `tr_mark!` around window text, catalogs in `locales/<code>.tsv`
(`docs/localization.md`); a new window string goes through them and into
every catalog (`sync_catalogs` in `tests/i18n.rs`). `state/` is the session: `document` (palette and
camera), `files` (open and save), `objects` (bones, the preview pose, clips,
and undo), `joints` (MCP `place_joints`, pivots at the joints between rig
parts), `pointer`,
`selection`, `drag`, `pick`, `geom`, `strands` (the world boxes of an
object's strands, and `SkinCache`, an object's skin bricks kept until its
cells change), `strand_tool` (the Strand tool), and `vox/` (`.vox` read,
write, the `MVRG` rig chunk, the `MVAN` clip chunk, the `MVST` strand
chunk, the `MVSK` skin chunk, and the `MVMD` modifier chunk), `modifiers`
(an object's non-destructive modifier stack, `docs/modifiers.md`; MCP
`set_modifiers`, `remote/modifiers.rs`), and `check` (the model check).
`viewport.rs` is orbit and pointer input. `background.rs` builds a slow value off the window's
thread (Render mode's tracer, so a phone's shader compiler does not freeze it).
`web.rs`, `web/`, and the page in `web/` at the root are the browser version
(`docs/web.md`). Code that also runs there uses `crate::fs`, `crate::clock`,
and `crate::job` in place of `std::fs`, `std::time`, and `std::thread`:
`tests/web.rs` fails otherwise. `panels/` is the side
UI. `tools/` is brush shapes, generators (`generate.rs`: MCP `generate`,
the Generator tool), and the MCP sculpt shapes
(`sculpt.rs`: `fill_tube`, `carve`, `smooth`; `loft.rs`, `deform.rs`, and
`brush.rs`: `loft`, `deform` (with `scale`, a part grown about a point), and the sculpt `brush`;
`blend.rs`: MCP `blend_shapes`, signed distance fields of simple shapes joined by a smooth minimum;
`thin.rs`: the `minFeature` thin-part report; `polygon.rs`: MCP
`fill_polygon`, an outline extruded along an axis; `generate.rs` also holds
the `wall` shell of the closed kinds; `collision.rs`: the box cover of MCP
`collision_from_voxels`; `fit.rs`: MCP `fit_to_views`, the views-fitting
search; `sheet_measure.rs`: MCP `measure_sheet`, a views sheet's crops,
cube pitch, checks, and parts; `mask_edit.rs`: the mask edits of `compare_silhouette` and the views,
`excludeColors`, `flood`, `mask`, `erase`, `keepLargest`; `paint_views.rs`: MCP `paint_from_views`; `pixelate.rs`: MCP `pixelate_views` and
the `downscale` of `carve_from_views` and `paint_from_views`;
`reduce.rs`: MCP `reduce_palette` and `import_mesh` `clean`; `colors.rs`: Oklab, median cut,
k-means, and the accent guard they share; `rig_split.rs`: MCP `split_parts`, the geodesic
split into rig parts; `upright.rs`: `import_mesh` `orient: "upright"`, the PCA stand-up;
`strand.rs`: strands, chains of turned cubes along a curve, MCP
`add_strand` and the rest, `remote/strands.rs`; `skin.rs`: MCP `skin`,
irregular staggered bricks over an object's surface, derived from its
cells and drawn with the strand boxes, `remote/skin.rs`). `mesh.rs` and `gpu.rs` draw the
edit-mode mesh. `trace/` is the CPU path tracer (`trace/boxes.rs` is the BVH of strand
boxes it and `trace.wgsl` walk beside the grid). `trace_gpu.rs` plus
`trace.wgsl` and `blit.wgsl` are the wgpu tracer used by Render mode. MCP `render` and `model_view`, their framing, and the named views are
`remote/render.rs`.
`import/` reads `.glb`, `.gltf`, and `.obj` meshes and voxelizes them (every touched
cell, or by `coverage` on a finer pass with `keepThin`)
(MCP `import_mesh`, `remote/import.rs`; Rhai `voxelize`, `script/import.rs`;
fixtures and their generator in `tests/fixtures/mesh`). `sprites.rs` is sprite sheets (MCP `export_sprites`, `remote/sprites.rs`;
the Sprite Studio, `panels/sprite_studio.rs`, `docs/sprites.md`; `sprite_anim.rs`:
MCP `export_sprite_animation`, a sheet row as GIF, WebP, APNG, or video through ffmpeg).
`preview.rs` is the fast lit CPU raster of the viewport mesh behind MCP
`preview` and `froxel run preview` (`docs/preview.md`). `export/` writes glTF (MCP `export_mesh`, `export_models`, and `bake_scene` in `remote/export.rs`;
`export/profile.rs`: export profiles and budgets, `profile` and `budget`;
`remote/tileset.rs`: MCP `export_tileset`, objects as grid tiles). `project.rs` is projects
(MCP `project_status` and `build_project`, `docs/projects.md`; the Project
section, `panels/project.rs`). `native_menu.rs` is the macOS menu. `skills/froxel` is the agent skill for the MCP tools. `ops/` is the
operation registry: `OPS` in `ops/mod.rs` names every MCP tool, its
`remote::apply` method, its annotation hints, and whether it takes `batch`,
`space`, and `mirror`; `ops/schema.rs` is each tool's argument schema, including a property's
panel label, hint, hard and soft range, and toggle item (`ui`, `hard`,
`soft`, `toggle`; `docs/op-properties.md`): `panels/props.rs` (`op_slider`,
`op_toggle`, `op_choice`) draws a widget from it over the panel's
`Session::op_args` (`state/op_args.rs`, the tool's MCP arguments, checked by
`Session::op_call` as `remote::apply` checks them), and `ops::rhai_options` derives a Rhai
function's option list from it (`script/bind.rs` registers the functions declared in
each file's `BINDINGS` from their positional arguments, and their options
map allows every other schema argument). `ops/panel.rs` is the label, hint, and range table
of the panel-struct sections, drawn by `prop_label`, `prop_slider`,
`prop_drag`, and `prop_check`. MCP
`tools/list`, the tool-to-method map, `control.methods`, `froxel run`
(any tool from the command line, with `--list` and `<tool> --help`), and the argument
check at the top of `remote::apply` (for MCP, the control port, the CLI,
Rhai, and the panels alike) all read it. `mcp.rs`,
`remote.rs`, and `control.rs` are the MCP server and the `--control` port
(`remote.rs` dispatches; `remote/shapes.rs` holds the fills, `generate`,
`fill_tube`, `carve`, `break`, `scatter`, and `smooth` arguments and writes);
`mcp/reload.rs` is MCP `reload` and `froxel mcp --watch` (the server
re-executes a rebuilt binary in place, keeps the document, and sends
`notifications/tools/list_changed`).
`bridge.rs` is the Godot/Blender loopback server (`froxel bridge` and
`--bridge`). Its `evaluate` runs inside `Session::transaction`: one undo step,
and the document is restored if a value or a script fails. The clients live in `godot/addons/froxel_bridge` and
`blender/froxel_bridge`. Unit tests live in `tests/` and are included from
the module they cover.

## .vox

Index 0 is empty. Hand sculpting is described in
`docs/hand-sculpting.md`. A loaded scene keeps its node graph (`VoxGraph` on the
session): groups, layers, every animation frame, and `_hidden`. Save writes
that graph back. Froxel saves also write `MVOR` v1 (the editor-to-file shift),
so their world cells and markers do not recenter on reopening. Files without
it retain import centring/floor placement, unless they carry `MVSC` or `MVMK`
(older Froxel files, which keep their node positions). A nonzero shift is stated
as `sceneShift` on open and export. Local cells may still rebase to the SIZE
corner. Frame 0 is the edited pose. Objects created in the editor
are appended. Hidden objects stay in the file and are omitted from the mesh,
the tracer, and mesh export.

Cells of a rotated model are baked into world space for editing. `Volume.rot`,
`pivot`, and `model_dims` put them back into model space on save.

## Mesh export

`export_glb` merges coplanar faces of one palette slot, then
`split_junctions` cuts an edge where a corner of another face lands in the
open span. The same plane and the same slot is not a cut. Positions are glTF
Y-up `(x, z, -y)`. The menu export uses a palette texture. `COLOR_0` is
linear. MCP `export_mesh` leaves merge off unless the caller sets it.
`colorAtlas` (`color_atlas`, `froxel bridge --color-atlas`) merges across
slots of one motion and opacity, paints cells into a per-mesh atlas, and
closes T-junctions by inserting the corner into the face outline and
ear-clipping it (`emit_atlas`), not by `split_junctions`.
`exportHidden` and `splitObjects` default to false. `aoStrength` (off at 0)
bakes per-corner ambient occlusion (`export/occlusion.rs`) into `COLOR_0`:
multiplied into vertex colours, or a grey `COLOR_0` beside the texture. A
shade is a function of the lattice point and the face only, and greedy merge
keeps apart faces whose corner shades differ. `aoTarget` `texture` (the
default with `colorAtlas`) darkens each cell's atlas texel instead (mean of
the corners), so the atlas merge and triangle count stay as without it;
`vertex` and `both` are the other choices. `froxel run export_mesh` is the same
export from the command line. `bake` (`export/bake.rs`, with `colorAtlas`)
paints occlusion from real rays and a sun with shadows into the atlas texels,
for a game to draw unshaded: the material is `KHR_materials_unlit`, every face
uses one fixed ray pattern so there is no noise, and off leaves the file byte
for byte. `export/scene.rs` is MCP `bake_scene` and `froxel run bake_scene`: placed
`.vox` files, in the frame of the glb they export to, plus occluders, into one
merged mesh and atlas; rays enter a placement through its inverse transform, over
one grid per source and a BVH. Face UVs
(`export/face_uv.rs`, MCP `set_face_uv`, the `MVFU` chunk, `Session::face_uv`)
write a `TEXCOORD_0` step per face, a hash of seed, world cell, and face, with
`vertexColors` only; the export's `faceUv` options override the document's.
Strands
(`export/polys.rs`) export as six faces per turned box, never merged with
cell faces, one atlas texel per face. `bevel` (`bevel.rs`, shared with
`preview` and the viewport's Bevel box) replaces the greedy quads with each
cell's cube cut along its edges: `cubes` cuts every edge touching open space,
`edges` only the outward ones, and the corners a neighbour's cut uncovers on a
shared face are closed with triangles; `tests/bevel.rs` checks it closed by
ray parity. Clips are glTF
animations on the joint nodes. The preview pose is not the bind pose:
it is a local quaternion per bone, and an empty pose leaves the mesh and
the tracer unchanged. A bone's `rest` is a saved local turn between the
bind rotation and the pose: parts are drawn, edited, and exported at it
(the glTF node rotation is bind times rest, the inverse bind stays the
bind frame), and `MVRG` is version 2 only when a bone has one.

## Render

Render mode dispatches `trace.wgsl`. The CPU tracer in `src/trace` is the
fallback, also on a software GPU (WARP, lavapipe) and, on a computer, while the
GPU tracer is built, and the tested algorithm; the shader uses the same sky and
BSDF.
Atmospheric sky is Nishita single-scatter (Rayleigh and Mie), lit by a fixed
irradiance times the sun colour and Sky intensity, not by the Sun slider or
disc size. Below the horizon it fades into the flat sky's ground colour. The
sun disc is added in both skies. Off, the sky is the flat horizon gradient. Metal samples a GGX visible normal with probability
`metallic` and otherwise uses the diffuse estimator. Glass roughness samples
that normal, then Fresnel and Snell; roughness 0 is a single delta ray.
Absorption glass stays a tinted straight ray. A glass slot is one body:
`march` from inside glass (`World::glass`) crosses cells of that slot and
stops where it leaves them, the normal pointing out; a ray entering the
world box takes the face normal of its entry axis. `Hit::at` is the exact
point, used by glass; `Hit::point` stays the face centre for diffuse
shading. Probabilistic glass filters by its colour on entering and is its
diffuse surface with chance `1 - transparency`; shadow rays pass glass
straight and tinted (`transmittance`); emission counts after a specular
(glass, metal) event, not after a diffuse one, whose NEE sampled it; the
denoiser guides look through smooth glass (`guides_of`). Random numbers come from
`trace/sampler.rs` (Owen-scrambled Sobol, Sobol-Burley; `trace.wgsl` has
the same functions): each draw is a new dimension pair, `next_2d` for a
pair that shapes one direction, keyed by pixel, seed, and sample only, so a
seed gives the same frame every time. `render` `animatedSeed` mixes
`frameNumber` into the seed (`trace::frame_seed`). Save Render writes the PNG once
the frame reaches Samples; leaving Render mode or an edit that restarts the
frame cancels it. Denoise is the edge-aware filter unless the crate is built
with `--features oidn`, which links Open Image Denoise and applies it to the
finished frame from the albedo and normal guides. That feature needs the
Open Image Denoise library on the build machine (`pkg-config`); the default
build does not. The Render panel names the denoiser that is linked. Yaw 0 places the camera on +X looking toward −X; a model facing −Y is face-on at yaw −90. `froxel run render` is the same still with no window:
CPU by default, `gpu` (`--gpu true`) for the wgpu tracer. Its `frames`,
`turntable`, and `cells` (`remote/sequence.rs`) write a numbered sequence in
one call, each frame byte for byte the single still, reusing the GPU device
and scene (`trace_gpu::Headless`) or the CPU world (`trace::StillWorld`). `froxel voxrt` checks a `.vox`
round trip, the save fixpoint, and the rotation codec. MCP `model_view` is the flat model
view: each pixel is the palette colour of the first cell hit, with no light
or tonemap. MCP `set_view` moves the window camera; its `orthographic` also
switches the edit viewport.

Every tool has a key (`Tool::key`, also its strip tooltip): **V** **L** **C**
**Q** **B** **F** **N** **P** **H** **S** **U** **M** **K** **W** select brush,
line, circle, square, box, face, generator, tube, strand, sculpt, mutator,
marquee, box select, and flood select. **T** **R** **G** select Add, Remove, and Paint, in Model mode only.
**Tab** switches Model and Object mode. In Object mode **X** **Y** **Z** rotate
and Shift flips. **.** and **Home** (View > Frame Selected and Frame All,
`state/framing.rs`) are window keys with no modifier: `take_keys` takes them,
not the macOS menu, so a text field keeps them.

## Tests

```sh
cargo test --offline --bin froxel -- --skip ping_round_trips
```

`tests/panels.rs` lays the window out headless (`panels::desktop`, the
same function the window calls) and fails when a dock moves: every
Inspector section must fit the narrowest panel (`INSPECTOR_WIDTH`), and
the tool options, viewport, and palette must stay between the tool strip
and the Inspector for every tool down to a 1024x700 window. A failure
names the section. A row of buttons or toggles in the Inspector is
`horizontal_wrapped`, never `horizontal`; groups that must wrap as one go
through `panels::row`. A new Inspector section goes into
`INSPECTOR_SECTIONS`.
`click_button` (by AccessKit label) and `drag_in_window` there drive the
window with egui pointer events, for a control's effect, not only its layout.

The tests named `ping_round_trips_*` (`tests/control.rs`) need a socket the
sandbox does not allow; a new socket test takes that prefix.
Do not filter on the substring `ping`: `save_round_trips` matches it too.
The package is a binary, so `--lib` does not apply.

A change to the window's code has to compile for the browser too, with
rustup's Cargo (Homebrew's has no such target):

```sh
cargo check --offline --bin froxel --target wasm32-unknown-unknown
python3 tests/build_web.py
```

`python3 tests/web_page.py` (after `python3 tools/build_web.py`, with
`CHROME_PATH`; it skips without it) draws, saves, exports, and reloads in a
Chrome without a window, with WebGPU, WebGL 2, and a phone's screen.

The bridge clients have their own checks:

```sh
python3 tests/bridge_protocol.py
cargo build && python3 tests/bridge_live.py
```

`python3 tests/sprites_godot.py` (after `cargo build`, with `GODOT_PATH`;
it skips without it) imports an `export_sprites` sheet into Godot and checks
its alpha, frame order, pivot, alignment, and clip timing.

`python3 tests/bridge_blender.py` (after `cargo build`, with `BLENDER_PATH`;
it skips without it) loads the add-on into a background Blender and checks
refresh on save against a headless bridge whose input is replaced.

Direct3D 12 compiles `trace.wgsl` and `blit.wgsl` with FXC, which takes less
than Metal and Vulkan do: no `v[i] = x` on a vector, for example. Only Windows
has it: `fxc_compiles_the_shaders` (`tests/trace_gpu.rs`) runs there, in
`.github/workflows/windows-shaders.yml` when a shader changes on `main`, or by
`gh workflow run windows-shaders.yml`.

`python3 tests/mcp_reload.py` (after `cargo build`) reloads a running
`froxel mcp` by the tool and by `--watch` and checks the document and the
`tools/list_changed` notification survive.

`bridge_live.py` starts `target/debug/froxel bridge` (or `FROXEL_BIN`) on the
frog and asks for a glb. `bridge_godot.py` bakes the lily pad through the Godot node
when `GODOT_PATH` names Godot 4.3+ (it skips without it) and checks the
scenes with the bridge stopped:

```sh
cargo build && GODOT_PATH=/path/to/godot python3 tests/bridge_godot.py
```

## MCP parity

A capability added to MCP goes, in the same change, into:
- Rhai scripting, on the same code path;
- the editor UI;
- everything that describes it: UI tooltips and hints, the MCP server
  instructions and tool descriptions, `froxel --help` and command help, docs
  (mcp.md, scripting.md, hand-sculpting.md), the skill, and examples.

A new tool is one `op(...)` row in `src/ops/mod.rs`, its schema in
`src/ops/schema.rs`, and its arm in `remote::apply`. `tests/ops.rs` and
`every_tool_is_described_wherever_the_parity_rule_asks` in `tests/mcp.rs`
fail until the registry, the schema, docs/mcp.md, and docs/scripting.md
(or its exemption list) agree. A plain default goes in the schema as
`with_default(prop, json!(value))`: `remote::apply` and Rhai fill it in,
the panel's `Default` reads it with `crate::ops::default_*`, and a test
checks it against the "Defaults to" of its description.

MCP-only plumbing (screenshots, ui_inspect, ui_click, session handling) is
exempt, and so are the tools that write files (render, model_view, preview,
export_mesh, export_models, bake_scene): scripts never write files. A feature is not done
until all of these exist. (User decision, 2026-11-02.)

## Releases

Before changing any version number or building a new release or prerelease,
follow the [GitHub check](docs/releasing.md#github-check). Review and resolve
every open issue and pull request in `theromis/Froxel`, including drafts.
Verify fixes and confirm both lists are empty. Repeat the check before
dispatch and publication. If GitHub cannot be checked, stop the release.

Before dispatching `release.yml`, set `version` in `Cargo.toml` (and the
`froxel` entry in `Cargo.lock`) to the release version, sync the winget fork
(`docs/releasing.md`, winget), move the `Unreleased`
entries of `CHANGELOG.md` under that version, add its `<release>` to
`packaging/linux/com.lonje.Froxel.metainfo.xml`, set `version_code` and its
F-Droid changelog, run `python3 tools/sync_versions.py`, commit, and push. Then run
`gh workflow run release.yml` without `-f version`, so the build takes the
version from `Cargo.toml` and the binary reports the same one
(`docs/releasing.md`).

## Git

`main` is the branch for development (user decision, 2026-12-18): commit
straight to it, and keep no other lasting branch, here or on GitHub.

A check that needs GitHub's machines may run on a temporary branch of this
repository (user decision, 2026-12-24); do not use a fork of another project
for it. Its temporary commits stay out of `main`. Delete the branch, here and
on GitHub, when the check is over.

A separate worktree works on a detached HEAD (`git worktree add --detach`).
When its work is done, rebase it on `origin/main` and fast-forward `main` to
it. A branch that a tool makes anyway is merged into `main` and deleted, here
and on GitHub, in the same task; check first that
`git merge-base --is-ancestor <branch> origin/main` holds.

## Formatting

Style is `rustfmt.toml`. Run `cargo fmt` before every commit and keep
`cargo fmt --check` clean; do not hand-format against it.

Comments, docs, and UI strings are English.

## Privacy reviews

Git author and committer email addresses and automatic Claude co-author
trailers are expected attribution. Keep them as configured. The exception
applies only to Git attribution. Check tracked files and distribution
binaries as described in docs/releasing.md.
