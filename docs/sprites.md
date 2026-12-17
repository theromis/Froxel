# Sprite Studio

Choose **File → Sprite Studio** (Cmd+Shift+P on Mac, Ctrl+Shift+P
elsewhere) or select **Sprites** in the status bar. The studio draws the
open document from a ring of directions into one sprite sheet: one column
per direction, one row per pose or animation frame. The back arrow (**Back to
editor**) or Escape returns.

## Settings

**Preset…** sets the studio for a kind of game in one choice: its
directions, camera, and frame, the rest pose as the first row, and every
clip looping at its rate. Any setting can be changed after it.

| Preset | Directions | First yaw | Pitch | Frame | fps |
| --- | --- | --- | --- | --- | --- |
| RPG, 8 directions (`rpg8`) | 8 | −90 | 30 | 64 × 64 | 10 |
| Top-down, 4 directions (`topdown4`) | 4 | −90 | 60 | 48 × 48 | 8 |
| Isometric, 8 directions (`isometric8`) | 8 | −45 | 26.565 (2:1) | 64 × 64 | 10 |
| Side view, 2 directions (`side2`) | 2 | 0 | 0 | 64 × 64 | 12 |

- **Directions**: 2, 4, 8 or 16 columns, evenly spaced from **first yaw**
  (−90 is face-on for a model that faces −Y). **Pitch** is degrees above
  level; 90 looks straight down.
- **Rows**: **Current pose** (the editor's preview pose), **Rest pose**, and
  each animation clip with its **fps** and **Loop**. A clip is sampled from
  0 to its last key; a looped clip leaves the last key out, since the first
  frame follows it. Clip translation keys move their joints, as in the
  viewport.
- **Frame**: each frame's width and height in pixels and the **padding**
  kept clear inside its edge. **Fit scale** fills the frame with the largest
  frame; off, a fixed **px/voxel** is used and refused if a frame would not
  fit. **Smooth edges** is 2x2 supersampling; off keeps hard pixel edges.
  **Active object only** draws one object.
- **Light and background**: the viewport light or a game lighting preset
  (as MCP `preview` `lighting`), and a transparent or solid background.

Every frame shares one camera scale and one pivot, the middle of the
model's footprint on its lowest voxel, so the sprite does not jump or
breathe between directions and frames. The pivot is drawn as a ring on the
player above the sheet, which plays one row source in one direction at the
frame durations.

A change rebuilds the sheet on a worker after a short pause. A newer change
or **Cancel** stops a build; nothing of it is kept, and the last finished
sheet stays shown.

## Export

Select **Metadata** and click **Export PNG…**. For `name.png`, **JSON**
(the default) writes `name.sprites.json`, and **None** writes only the PNG.
Froxel writes metadata as JSON only. A `name.sprites.json` left from an
earlier export stays untouched with **None** and may describe that older
export, as does a `name.sprites.yaml` from a build that still wrote YAML.
Legacy `name.json` files are never replaced. The offline
library keeps its own `sprites.json` link.

The exporter stages the files and publishes the PNG last. If the PNG
rename fails it restores the previous metadata or removes the new sidecar.
A crash between the two file replacements can still interrupt the pair.

MCP and CLI clients can pass `metadataFormat` (`json`, `none`).
Read the returned `metadata` path instead of deriving it from the image.
With `none` the reply contains `"metadata": null`.

```sh
froxel run export_sprites --input examples/frog.vox --json '{"path":"frog.png","metadataFormat":"none"}'
```

`export_sprites` uses the same settings as the studio, and `preset` names
one of the presets above; arguments given beside it win. Its `rows` also take a pose map, `{"pose": {bone: [x, y,
z, w]}}` as `preview` takes it, for a row in a pose the document does not
hold; the offline library builder draws its catalogue sheets that way.

## Animated previews

**Export animation…** writes the row and direction the player shows as
an animation, looping forever, at the sheet's frame durations: the frames
are cut from the sheet itself, so the preview plays exactly what a game
loading the PNG and JSON draws. The file name's extension picks the
format:

- `.gif`: an animated GIF. A pixel is opaque or clear (alpha at half or
  more is opaque), and delays round to hundredths of a second.
- `.webp`: an animated WebP, lossless, with alpha.
- `.png`: an animated PNG (APNG), lossless, with alpha; viewers that do not
  play APNG show the first frame.
- `.mp4` or `.webm`: a video through `ffmpeg` on the PATH, laid over the
  solid background (or a dark grey when it is transparent), its sides
  rounded up to even. A video needs frames of one duration, as a clip row
  has.

A pose row is one frame held for half a second. MCP `export_sprite_animation`
writes the same file from the `export_sprites` arguments plus `source` (a
clip's name, `current`, `rest`, or `pose`; by default the first clip row),
`direction` (the column, from 0), and `scale` (1 to 8, each pixel grown to a
square with hard edges):

```sh
froxel run export_sprite_animation --input walker.vox --json '{"path":"walk.gif","preset":"rpg8","direction":2,"scale":2}'
```

The JSON follows Aseprite's array layout, which Godot and Unity sprite
importers read:

- `frames[]`: `frame` `{x, y, w, h}` in the sheet, `duration` in
  milliseconds (0 for a pose row), and Froxel's `row`, `direction`, `yaw`,
  `source` (`current`, `rest`, `pose`, or the clip name), `step`, `time`, and `pivot`
  (pixels from the frame's top-left corner).
- `meta`: `image`, `size`, `cell`, `directions`, `rows`, `pixelsPerVoxel`,
  `pivot`, `pivotWorld`, and `frameTags`: one tag per row source and
  direction, listing its frame indices in play order.

In Godot, slice the PNG with `hframes` = directions and `vframes` = rows,
or build `SpriteFrames` from the tags, and set the sprite's offset so the
pivot sits on the node's origin: `offset = (w / 2 - pivot.x, h / 2 -
pivot.y)` with `centered` on. In Unity, slice the texture as a grid of
`cell` and set each sprite's custom pivot to `(pivot.x / w, 1 - pivot.y /
h)`.
