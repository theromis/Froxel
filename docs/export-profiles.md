# Export profiles, budgets, and tilesets

An export profile is a set of `export_mesh` options and a budget, made for a
kind of game and reused across documents and machines. The Export section's
**Profile** row picks one; MCP `export_mesh` and each `export_models` item take
it as `profile`. Arguments given beside a profile win over its options.

| Profile | Options | Budget |
| --- | --- | --- |
| `desktop` | `merge`, `colorAtlas`, `aoStrength` 0.4, `aoRadius` 2 | none |
| `mobile` | as desktop | 10000 triangles, 1 MB, 1024-pixel textures |
| `web` | as desktop | 50000 triangles, 4 MB, 2048-pixel textures |

The budgets are starting points, not engine limits: a phone game with many
models on screen needs less per model. Save the profile that fits a game
with **Save…** and keep it with the project.

## Profile files

**Save…** writes the Export section (its options, level of detail, and
budget) as a `.json` file, and **Load…** sets the section from one. A path
ending in `.json` works as `profile` anywhere a built-in name does:

```json
{
  "name": "godot-mobile",
  "options": {"merge": true, "colorAtlas": true, "aoStrength": 0.4, "lod": 2},
  "budget": {"triangles": 8000, "bytes": 800000, "texture": 1024, "strict": true}
}
```

`options` takes the `export_mesh` options: `merge`, `vertexColors`,
`exportHidden`, `splitObjects`, `colorAtlas`, `aoStrength`, `aoRadius`,
`aoTarget`, `bake`, `gameView`, `bevel`, `bevelMode`, `faceUv`, `faceUvSeed`,
`faceUvSteps`, `lod`, and `lodFill`. An unknown key is refused by name.

## Budgets

A budget is checked on the written glb: its triangles, its size in bytes, and
the largest side of its textures. Each limit is optional. The reply's
`budget` gives each limit beside what the glb uses, `ok`, and `over`, the
limits passed; the window's status says the same. Over budget, the file is
still written unless the budget is `strict`: then the export is refused, the
previous file stays, and the error names what is over. A `budget` given to
`export_mesh` replaces the profile's.

With the **Budget** box on, File → Export Mesh and Export models… are checked
against the section's limits (0 is no limit). To get under a budget, turn on
`merge` or `colorAtlas`, export a coarser `lod`, or drop faces a fixed camera
never sees with `gameView`.

```sh
froxel run export_mesh --input tree.vox --json '{"path": "tree.glb", "profile": "mobile"}'
```

## Tilesets

MCP `export_tileset` and the Export section's **Export tileset…** write
objects as the tiles of a grid: a GridMap's MeshLibrary in Godot, or the
palette of any engine's tile tool.

- The `.glb` has one mesh node per tile, named after its object. The node
  is moved so the tile's origin is at the node's origin: the bottom centre of
  the tile (the default, as a GridMap with cells centred on X and Z places an
  item), its centre, or its low corner.
- `tileSize` `[x, y, z]` (in voxels, Z up) is the grid cell: each tile sits
  in a box of that size from its lowest corner, so a one-voxel wall at the
  edge of its cell stays at the edge. A tile larger than the cell is refused.
- `collision` adds each tile's `collision_from_voxels` boxes as child nodes
  (`extras.froxel` kind `box`, `min`, `max`, and `size` in the tile's glTF
  space). The open document keeps no markers from it.
- `<name>.tileset.json` beside the glb lists every tile: its name, node,
  size in cells, origin in the document's cells, and collision boxes. Use it
  where an engine has no importer of its own.
- The export options, `profile`, and `budget` apply as for `export_mesh`; the
  budget is checked on the finished glb. The tiles are static: bones, clips,
  links, and modifiers are left out, and `lod` is refused.
- The colour atlas needs one mesh, so a tileset uses the palette texture or
  `vertexColors`: `colorAtlas` is refused, and a profile's is turned off
  (the reply's `notes` and the window's status say so).

In Godot, the bridge add-on builds the MeshLibrary headless, one item per
tile with its box shapes, scaled to metres:

```sh
godot --headless --path my_game --script res://addons/froxel_bridge/mesh_library.gd -- \
  --glb /path/kit.glb --out res://tiles/kit.meshlib --voxel-size 0.25
```

Set the GridMap's cell size to `tileSize` times the voxel size. A failed run
leaves the previous library in place.

```sh
froxel run export_tileset --input kit.vox --json '{"path": "kit.glb", "tileSize": [8, 8, 8], "collision": true, "profile": "mobile"}'
```
