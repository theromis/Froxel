# Local asset library

## Inside the editor

Select **Library** on the status bar or choose **File → Model Library**.
The shortcut is Cmd+Shift+L on macOS and Ctrl+Shift+L on Windows and Linux.
On touch devices, open the file sheet and tap the books icon (**Library**).
Return with the back arrow (**Back to editor**) or Escape. The built-in collection works offline without
Python, a catalog build or a browser.

![The built-in models at their default parameters](images/model-library.jpg)

The built-in models at their default parameters, path traced from the same
angle (`froxel run render` on each one's `.vox`).

- Click a preview to turn it 90 degrees. The editor renders visible cards
  in the background. Search matches all words across names and categories.
- Search for **Rhai** or **Parametric**, or tick **Parametric**, to find the
  scripted starters: **Lily Pad**, **Hollow Log**, **Clustered Tree**,
  **Faceted Boulder**, **Gabled Cottage**, **Plank Dock**, and the scene kit
  **Pine Grove**, **Sedge Tuft**, **Fallen Tree**, **Speckled Pebble**,
  **Stone Well**, **Oak Barrel**, **Picket Fence** and **Fluted Column**. Search **vegetation**, **building** or **prop** to
  find a kind. **Island Hamlet** (category **Scene**) is a whole small
  location: an island terrain with a road, a cottage, and linked pines
  ([Scenes](scenes.md#library-scene-kit)). **Pine Grove** is a small environment: one pine and linked
  copies of it placed from its seed, at least **spacing** cells apart inside
  **area** ([Scenes](scenes.md)); editing any tree edits them all. Its
  placement is drawn on the first run, so a new seed in **Customize
  parameters** shows a new grove, while **Regenerate** in an opened copy
  reshapes the trees where they stand. **Fluted Column** cuts at most
  2 (side − 1) flutes. Higher requests are capped to fit the shaft.
  Choose **Customize parameters** to preview a variation before using it:
  the Script panel's sliders change the radius, seed and the other declared
  parameters, and the preview regenerates in the background once a change
  settles. An error keeps the last valid preview; **Reset** restores the
  defaults. **Open copy** opens the variation with its script and values, so
  **Regenerate** in **Script** gives the same model. **Insert voxels** adds
  its visible cells as one undoable edit. **Cancel** or Escape returns to the
  library and leaves the scene, selection and Undo as they were. **Random
  seed** appears when the script declares an integer `seed`; it draws a
  value inside that parameter's range. **Save to My models** keeps the
  variation with its script and values. Saved scripted models are templates
  too: they show **Customize parameters**, rerun their first scripted object
  with the new values and keep the other objects as saved. Models in a chosen
  folder or catalog never run their scripts. Use **Add current** to keep an
  edited scene in **My models**. A name that differs from a saved one only in
  case is taken.
- Select the star on a card to mark a favorite. **Favorites** and
  **Parametric** narrow the list together with the search and **Needs
  review**. Favorites are kept in `favorites.json` beside My models; a
  favorite whose file was removed is no longer listed.
- **Check current** (and **Check scene** in the Inspector's **Model
  check** section) takes a snapshot of the open scene. It checks visible
  objects in the background and reports empty objects, disconnected parts
  and the number of voxels outside each largest part; hidden objects are
  listed as not checked. Face, edge and corner contact (26 neighbours) all
  count as connected. A part of at least 8 voxels other than the largest
  is a separate detail (an eye, a button); smaller ones are stray voxels.
  Enclosed cavities are empty cells no path through faces reaches from
  outside: an opening keeps a cup from being one, small sealed pockets are
  listed as likely mistakes, and an interior of a quarter of the solid or
  more is a hollow model, likely intentional. Objects whose box exceeds
  134 million cells are reported as too large to scan instead. Choose an
  axis under **Symmetry** to also list voxels with no mirror across the
  middle of that axis and mirrored pairs of different colours. Select a finding to select its object in Model mode,
  pick the voxels it is about (outside the largest part, around a pocket,
  without a mirror), the same highlight as **Marquee**, and frame them; Delete then removes them as one undo step.
  The palette and the document stay unchanged. Under a finding,
  **Remove stray voxels** (parts under 8 voxels), **Keep largest part** and
  **Fill pockets** (each pocket in the colour most of its walls have)
  preview first: the cells to remove are picked and the count is shown.
  **Apply** changes the model as one undo step; **Cancel** leaves it as it
  was, and a repair is refused once the scene changed since the check. Any edit, rename, show or
  hide makes the findings stale until the next check; Undo back to the
  checked state makes them current again.
- **Add current** writes a separate VOX snapshot under **My models**.
  This keeps the original document path and its unsaved state. Existing
  names are protected. The folder is stored beside the recent-files list.
- **Open copy** loads the whole model, including its skeleton and clips,
  into a new unsaved document. Save or discard any current changes first.
- **Insert voxels** adds the visible voxel cells as separate static objects
  beside the scene along X. It matches colours and materials, then uses
  free palette slots. If the scene is full, the operation fails without
  changing it. Undo removes the insertion and restores the palette.
  For bones, animation, procedural scripts, skin, strands, markers or hidden
  objects, use **Open copy** instead.

On desktop, **Choose folder** takes a directory containing VOX files
directly or the directory containing a generated `library.json`. The editor
remembers the location. **Refresh** reloads files and **Disconnect**
forgets the folder without changing any files. Sandbox builds may require
renewing folder access. A generated catalog adds object-name search,
triangle counts and **Needs review** based on the last generated report.
Rebuild the catalog to refresh its measurements. External recipes are
never executed by the editor.

## Parameters of the built-in models

Each scripted model declares its parameters with a default and a range. The
**Customize parameters** sliders stay inside the range, MCP `set_params`
refuses a value outside it, and the same values give the same model. A `seed` draws the random choices
(**Random seed** picks one inside its range); a model without one, such as
**Gabled Cottage**, changes only with its sizes. **Island Hamlet**, **Alpine**,
**Porcini** and **Frog** take no parameters.

| Model | Parameter | Default | Range |
| --- | --- | --- | --- |
| Lily Pad | `radius` | 8.0 | 3.0 to 16.0 |
| Lily Pad | `notch` | 0.45 | 0.0 to 1.4 |
| Lily Pad | `direction` | 25.0 | 0.0 to 360.0 |
| Lily Pad | `seed` | 1 | 0 to 9999 |
| Hollow Log | `length` | 40 | 16 to 96 |
| Hollow Log | `radius` | 5.0 | 2.5 to 10.0 |
| Hollow Log | `wall` | 1.5 | 1.0 to 4.0 |
| Hollow Log | `roots` | 4 | 0 to 8 |
| Hollow Log | `ground` | true | on or off |
| Hollow Log | `seed` | 3 | 0 to 9999 |
| Clustered Tree | `height` | 30 | 16 to 48 |
| Clustered Tree | `spread` | 15.0 | 8.0 to 24.0 |
| Clustered Tree | `size` | 5.0 | 3.0 to 8.0 |
| Clustered Tree | `masses` | 4 | 0 to 8 |
| Clustered Tree | `seed` | 3 | 0 to 9999 |
| Faceted Boulder | `size` | 28 | 8 to 96 |
| Faceted Boulder | `rings` | 6 | 3 to 12 |
| Faceted Boulder | `lumps` | 0.22 | 0.0 to 0.5 |
| Faceted Boulder | `seed` | 3 | 0 to 9999 |
| Gabled Cottage | `width` | 17 | 9 to 41 |
| Gabled Cottage | `depth` | 14 | 6 to 48 |
| Gabled Cottage | `height` | 8 | 4 to 20 |
| Gabled Cottage | `overhang` | 1 | 0 to 4 |
| Gabled Cottage | `chimney` | 6 | 3 to 12 |
| Plank Dock | `length` | 72 | 24 to 128 |
| Plank Dock | `width` | 32 | 12 to 64 |
| Plank Dock | `ragged` | 0.3 | 0.0 to 1.0 |
| Plank Dock | `seed` | 3 | 0 to 9999 |
| Pine Grove | `height` | 26 | 14 to 48 |
| Pine Grove | `tiers` | 4 | 2 to 7 |
| Pine Grove | `spread` | 7.0 | 4.0 to 14.0 |
| Pine Grove | `trees` | 6 | 0 to 24 |
| Pine Grove | `area` | 40 | 16 to 96 |
| Pine Grove | `spacing` | 14 | 8 to 32 |
| Pine Grove | `seed` | 7 | 0 to 9999 |
| Sedge Tuft | `leaves` | 11 | 3 to 40 |
| Sedge Tuft | `height` | 14.0 | 4.0 to 40.0 |
| Sedge Tuft | `lean` | 6.0 | 0.0 to 20.0 |
| Sedge Tuft | `seed` | 4 | 0 to 9999 |
| Fallen Tree | `length` | 64 | 32 to 128 |
| Fallen Tree | `radius` | 7.0 | 4.0 to 12.0 |
| Fallen Tree | `roots` | 6 | 0 to 10 |
| Fallen Tree | `lumps` | 1.5 | 0.5 to 4.0 |
| Fallen Tree | `ground` | true | on or off |
| Fallen Tree | `seed` | 5 | 0 to 9999 |
| Speckled Pebble | `size` | 28 | 12 to 96 |
| Speckled Pebble | `colors` | 3 | 1 to 12 |
| Speckled Pebble | `passes` | 2 | 0 to 8 |
| Speckled Pebble | `seed` | 5 | 0 to 9999 |
| Stone Well | `diameter` | 11 | 7 to 25 |
| Stone Well | `wall` | 5 | 3 to 10 |
| Stone Well | `posts` | 8 | 0 to 16 |
| Stone Well | `seed` | 4 | 0 to 9999 |
| Oak Barrel | `height` | 16 | 6 to 40 |
| Oak Barrel | `radius` | 5.0 | 2.5 to 12.0 |
| Oak Barrel | `bulge` | 1.2 | 0.0 to 4.0 |
| Oak Barrel | `hoops` | 4 | 2 to 4 |
| Picket Fence | `length` | 30 | 8 to 120 |
| Picket Fence | `height` | 8 | 4 to 20 |
| Picket Fence | `gap` | 1 | 1 to 4 |
| Picket Fence | `seed` | 3 | 0 to 9999 |
| Fluted Column | `side` | 8 | 6 to 40 |
| Fluted Column | `height` | 66 | 12 to 200 |
| Fluted Column | `flutes` | 14 | 4 to 64 |
| Fluted Column | `round` | 0 | 0 to 1 |
| Fluted Column | `depth` | 1.0 | 0.5 to 4.0 |
| Fluted Column | `profile` | 0 | 0 to 2 |

## Build an optional offline catalog

Build Froxel with `cargo build --release --bin froxel`. Use Python 3.9+
with Pillow 9.1+ installed (`python3 -m pip install Pillow`). The builder runs the local executable. Pass
`--binary /path/to/froxel` to select another build.

```sh
python3 tools/asset_library.py examples --output target/my-library
python3 tests/asset_library.py
```

Open the generated `index.html` locally. Search by model, parent folder or
object name. **Needs review** filters the cards. The image opens four views.
**Inspect sprites** changes direction and pose. Links give the editable VOX,
GLB, transparent atlas, frame metadata, review report and recipe. Keep all
subdirectories next to the index. No network connection is needed.

## Review

Each visible nonempty object is checked for disconnected parts with
26-neighbour connectivity. The report counts cells outside its largest
part. Other findings flag empty visible objects, a world minimum Z away
from zero, and GLB triangle counts above `--budget` (20,000 by default).
These are prompts for visual inspection. Separate details and elevated
models can be intentional. The checks do not measure structural strength,
intersections or artistic quality. Models without visible voxels fail.
A failed build leaves no partial catalog. Each build needs a new output
directory, preferably outside the input tree.

## Reversible recipes

Use `.froxel.json` for standalone recipes, and `.json` overlays with
`--recipe`. Recipes are JSON only: a `.froxel.yaml`, `.froxel.yml`,
`.yaml`, or `.yml` recipe is refused with a note to save it as JSON. The
[tree](../examples/library/Alpine.froxel.json) is an example. The Model Library's
recipes of tool `steps` are the editor's: a folder's are skipped with a note.

```sh
python3 tools/asset_library.py examples/library/Alpine.froxel.json --output target/tree
```

In the offline catalog, **Edit layers** switches operations on or off.
**Save JSON** downloads the current settings. Rebuild the variant to see
the changes. The catalog always includes `recipe.json` for existing
clients. Export preserves values and layer order.

For changes to an existing VOX, save a regular JSON recipe such as this
one in `tint.json`. The optional object index defaults to zero.

```json
{
  "object": 0,
  "layers": [
    {"tool": "recolor", "arguments": {"from": 1, "to": 2}},
    {"enabled": false, "tool": "recolor", "arguments": {"from": 3, "to": 4}}
  ],
  "poses": [{}, {"head": [0, 0, 0.130526, 0.991445]}]
}
```

```sh
python3 tools/asset_library.py examples/frog.vox --recipe tint.json --output target/tinted
```

Keep the source model alongside its recipe. To change layer order or
parameters, edit the JSON and rebuild from the same source. Only operations
supported by Froxel's batch tool can run. The stack lives in the recipe.
The generated VOX holds the resulting geometry.

## Sprites

Choose `--directions 4`, `8` (default) or `16`, `--pitch` in degrees and
`--size` in pixels (64 to 1024, default 256). An atlas is at most 8192
pixels on either side. Each row represents one explicit bone pose. Columns
start at front (yaw -90 degrees) and turn by 360 divided by the column
count. The sheet is Froxel's `export_sprites`, the same as the editor's
[Sprite Studio](sprites.md): every frame shares one orthographic scale and
one pivot (the middle of the model's footprint on its lowest voxel), so
nothing moves between frames but the model. `sprites.json` is the
Aseprite-style frame list described there, with the pivot measured from the
upper left of each frame. For clips, use the Sprite Studio or
`export_sprites` `rows` with a clip. The four-view sheet shows the first pose.
