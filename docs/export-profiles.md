# Export profiles and budgets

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
