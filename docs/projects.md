# Projects

A project lists the files a game takes from Froxel, each as a recipe: a
tool, a source `.vox`, and the tool's arguments. Every path is relative to
the project file, so the folder can move to another place or computer (a
git checkout, a shared drive) and rebuild there.

`froxel-project.json`:

```json
{
  "version": 1,
  "outputs": [
    {"name": "tree", "tool": "export_mesh", "source": "models/tree.vox",
     "args": {"path": "build/tree.glb", "profile": "profiles/mobile.json"}},
    {"name": "kit", "tool": "export_tileset", "source": "models/kit.vox",
     "args": {"path": "build/kit.glb", "tileSize": [8, 8, 8], "collision": true}},
    {"name": "hero", "tool": "export_sprites", "source": "models/hero.vox",
     "args": {"path": "build/hero.png", "preset": "rpg8"}}
  ]
}
```

- `tool` is `export_mesh`, `export_tileset`, `export_sprites`,
  `export_sprite_animation`, `render`, or `model_view`; `args` are its MCP
  arguments.
- `source`, `args.path`, and a `profile` ending in `.json` are relative,
  with `/` between folders, and stay inside the project folder: an absolute
  path or `..` is refused.
- Output names are unique.

## Fresh and stale

`froxel-project.state.json`, written beside the project on every build,
keeps a hash of each output's source, recipe (its tool, source path,
arguments, and profile file), and file as last built. Hashes of the
contents, not file times: a copied or checked-out folder keeps its state.
An output is stale when it was never built, its source or its file is
missing, or the source, the recipe, or the file changed (an output edited
by hand is rebuilt rather than kept). Commit the state file with the
project to share what was built.

## Building

MCP `build_project` and the Project section's **Build stale** build each
stale output: its source is opened in a session of its own, and its tool runs
with the project's paths made absolute. The open document is not touched.
`all` (**Rebuild all**) builds every output; `only` names some. An output
that fails, such as one over a strict budget, keeps its previous file and
record, and the others still build.

MCP `project_status` reports each output's state and reason without building.
The Project section (**Open project…**) shows the same list: ✓ for fresh,
• for stale, the reason in the tooltip.

```sh
froxel run build_project --json '{"project": "my_game/art"}'
```
