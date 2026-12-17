# Scenes

Froxel 0.8.0 builds scenes from reusable models. This page describes what
is implemented; [the progress log](research/scenes-080-progress.md) lists
what is still open.

## Linked instances

A linked instance is an object that shows a shared **template**'s voxels.
Placing a forest from one tree makes every tree an instance of the same
template: painting a leaf on any of them paints it on all of them.

- **Template identity.** The first `instance_object` call (or **Place
  linked copy** in the Inspector's Linked instance section) turns the object
  into a template with a stable id, `tpl-` and 16 hex digits. The id is saved
  and kept across saves, reopening, and recovery copies. The template's name
  starts as the object's name; `set_instance` `templateName` renames it.
- **Placements.** Each `positions` entry adds an object at that world
  position (the world cell of local `(0, 0, 0)`), named after the source
  with a number (`Tree 2`, `Tree 3`).
- **Editing.** A hand edit of any instance — a brush stroke, an MCP fill, a
  script run, a split — goes back into template space when the edit is
  committed, and every instance is drawn again from the new template. During a brush stroke all copies preview the edit. Cancelling the stroke
  restores the template and its copies. The
  whole forest changes in the same undo step, and one undo puts every tree
  back. Instances that differ only in position share one voxel map, so a
  large forest costs one map per pose, not per tree.
- **Local transforms.** Each instance keeps its own position and its own
  90° turns and flips (Object mode **X**, **Y**, **Z**, and Shift to flip).
  Turning an instance turns only that instance; an edit made in a turned
  instance lands in the template at the matching cell.
- **Overrides.** `set_instance` `recolor` shows a template slot as another
  slot in one instance only (an autumn tree in a green forest). An edit
  painted with an override's colour is stored as the template's slot.
- **Make independent.** `make_independent` (or **Make independent** in the
  Inspector) drops the link: the object keeps the voxels it shows, with its
  turn and recolor, and is edited on its own. The other instances stay
  linked. Undo links it again.
- **Restrictions.** An object with a modifier stack cannot be linked, and an
  instance cannot get a modifier stack; bake or remove the stack, or make the
  instance independent, first. Strands, skins, scripts, and bones stay per
  object: the template holds voxels only. Copies do not take the source's
  script, so a script reruns into its own object only.

## Scattering

`scatter_instances` (or the Inspector's **Scatter copies** section) places
linked copies of an object at seeded places, as one undo step:

- **Where.** Base points are drawn in a world box (`min`..`max`; in the
  window a square of **Reach** cells around the active object's base). Each
  copy's base, the middle of its footprint at its lowest cell, lands on its
  point.
- **Spacing.** A point closer than `spacing` in X and Y to a point already
  kept, or to an instance of the template already standing, is skipped, so
  a second scatter over a full area places nothing. A scatter that runs out
  of room places fewer than `count` and says so.
- **Rotation.** Each copy is turned a random multiple of 90° about Z inside
  the `rotation` bounds (`[0, 270]` for any quarter turn, `[90, 90]` for one).
- **Scale.** Each copy gets a whole-number scale inside the `scale` bounds,
  1 to 8: every template cell is shown as a block of that size. An edit
  anywhere in a block changes the template cell, so the block, and the same
  cell in every other copy, follows. Scaled copies stay linked; the file
  writes their scale in `MVLK` version 2, and a scene without scaled copies
  stays version 1, byte for byte.
- **Surface.** With `surface` (the panel's **On**, another object such as
  a terrain) each base point drops to one cell above the top of that
  object's column there, so copies stand on hills instead of a plane; the
  box's Z bounds are ignored, and a point over no cell is skipped.
  `avoidSlots` (the panel's **Avoid**, palette indices apart by spaces)
  skips points whose top cell is one of those slots, such as water or a
  road.
- **Seed.** The same seed in the same document gives the same placement;
  **Preview** (or `previewOnly`) shows the planned copies, as boxes in the
  viewport, before anything is placed.

**Object brush.** With **Brush** on in the Scatter copies section, a drag
in Object mode paints linked copies of the active object instead of moving
objects: where the pointer meets the plane of the object's base (or, with
**On** set, the first column of that object it reaches), a copy is
planned whenever it is at least **Spacing** (and one cell) from every
planned copy and every standing instance. The planned copies show as boxes
while the stroke is drawn and are placed as one undo step when it ends.
Each copy's turn and scale come from the seed and its order in the stroke,
so the same stroke with the same seed paints the same copies. A second
finger cancels the stroke. Scripts and MCP place the same copies with
`instance_object` or `scatter_instances`.

## Terrain

`terrain` (or the Inspector's **Terrain** section, or Rhai `terrain`) builds
the ground of a level in the active object, as one undo step:

- **Shape.** `hills` is rolling noise over the whole box; `island` is a
  mound whose coast the noise roughens, falling to the floor toward the
  box's edge. `height`, `feature` (cells across one hill), `roughness`, and
  `seed` shape it; the same arguments give the same ground.
- **Water and shore.** With a `water` slot, empty cells up to `waterLevel`
  fill with water (a glass or emissive slot reads as water in Render mode);
  `sand` tops the columns at most one cell above it.
- **Rock.** `rock` tops and faces the columns two or more cells above a
  neighbour, so cliffs read apart from grass.
- **Roads.** Each road is a polyline of `[x, y]` local cells. Columns
  within `roadWidth / 2` of it take the height along the line between its
  points' ground heights (never below the water) and the `road` slot; two
  cells beside it blend into the slope.
- **Rerun.** Cells already in the box are cleared first, so building again
  with other arguments reshapes the same ground; scatter linked trees or
  paint them with the object brush afterwards.

Limits: a column is a solid stack (no caves or overhangs). The brush and
`scatter_instances` stand copies on the terrain with **On** (`surface`) and
keep them off chosen slots with **Avoid** (`avoidSlots`).

## Library scene kit

The [Model Library](asset-library.md) holds editable, seeded starters for
scenes: **Pine Grove** (one pine and its linked copies, placed from the
seed with a least spacing; a small environment to start a level from),
**Sedge Tuft**, **Fallen Tree**, **Speckled Pebble**, **Stone Well**,
**Oak Barrel**, **Picket Fence**, and **Fluted Column**,
beside the older **Clustered Tree**, **Faceted Boulder**, **Gabled
Cottage**, and **Plank Dock**. Each has declared parameter ranges and a
seed or size to vary, and the library renders its preview card.

**Island Hamlet** (category **Scene**, search **environment** or **island**)
is a whole small location to start a game level from: a 96 by 96 island
terrain with a beach, water, and a road, a cottage at the road's end, and
32 pines standing on the ground as linked copies, kept off the sand, water,
and road. The Pine and Cottage templates are hidden objects: edit the pine
to change every tree, or change the cottage's script parameters and
**Regenerate** it. Its recipe, `examples/library/Island_Hamlet.froxel.json`,
is a list of MCP tool calls (`terrain`, `generate`, `scatter_instances`,
and the rest), so the same location can be built over MCP step by step.

![Island Hamlet](images/island-hamlet.png)

## Hierarchy and groups

An object may name a **parent** object (by name, as markers name their
object). Positions stay world cells, so parenting, unparenting, grouping,
and ungrouping never move anything. Afterwards moving the parent (the
Object inspector's position, an Object mode drag, `set_object` `position`),
turning or flipping it in Object mode, or snapping it takes everything below
it along; moving a child leaves the parent alone.

- `set_parent` (or the Hierarchy section's **Parent**) refuses the object
  itself, a parent inside the object (a cycle), and a name two objects
  share. `null` (**None**) unparents.
- The Objects tree lists every child indented under its parent. Dragging a
  row onto another object makes that object its parent; dropping it below
  the rows, or **Unparent** in the row's menu, unparents it. Each is one
  undo step, and a refusal is shown in the status line.
- `group_objects` (**Group selection**) adds an object without voxels at the
  lowest corner of the members' cells and parents the members to it. A
  member whose parent is another member keeps it, and the group takes the
  members' common parent, so groups nest.
- `ungroup` (**Ungroup**) hands the children to the group's own parent and
  removes the group when it holds nothing (voxels, a stack, a link, strands,
  skin, a script, a bone binding or markers).
- Parent names must remain unique. Renaming a parent renames the children's link to it; removing a parent
  hands its children to its own parent.

## Snapping

`snap_object` moves an object and its descendants, as one undo step:

- `grid` (**Snap to grid**): the lowest corner of the object's occupied
  cells (its position, for a group) lands on the nearest multiple of the
  grid, 1 to 256 cells.
- `connector` and `to` (**Meet**): the object owning connector marker
  `connector` moves so that connector meets connector `to` of another
  object, rounded to whole cells. The reply's `opposed` says whether the
  two connectors face each other, as a door's and a wall's should.

## Files

The `MVHR` chunk ([source](../src/state/vox/hierarchy.rs)) holds each
child's transform node and its parent's name. An empty group is written as a
one-cell empty model, so other readers keep its node and position. A file
whose chunk names a missing parent, or a cycle, opens with a warning and that
link dropped. MagicaVoxel's own group nodes are kept as before (the node
graph); the parent links are Froxel's, on top of them.

Every instance is still written as an ordinary model with its own voxels,
so MagicaVoxel and other readers that know nothing of Froxel see the whole
scene. The `MVLK` chunk ([source](../src/state/vox/links.rs)) adds the
templates and, per instance, its transform node, template id, turn, offset,
and recolor. Opening a file:

- links each instance back to its template, offline, from the file alone;
- keeps an instance whose voxels no longer match its template (edited by
  another program) as an independent object, with a warning;
- rebuilds a template that is missing from the chunk from the first
  instance that names it, with a warning; later instances of that id link to
  the rebuilt template.

An older Froxel skips the chunk with a "newer chunk" warning and opens each
instance as an independent object.

## Tools

| MCP | Rhai | Window |
| --- | --- | --- |
| `instance_object` | `instance_object([[x, y, z], ...])` | Linked instance: Place linked copy |
| `set_instance` | `set_instance(#{recolor, templateName})` | Linked instance: Template, Recolor |
| `make_independent` | `make_independent()` | Linked instance: Make independent |
| `list_templates` | — (reads the document) | Linked instance: Instances count, Select instances |
| `set_parent` | `set_parent(#{object, parent})` | Hierarchy: Parent |
| `group_objects` | `group_objects([...], #{name})` | Hierarchy: Group selection |
| `ungroup` | `ungroup()` | Hierarchy: Ungroup |
| `snap_object` | `snap_object(#{grid})`, `snap_object(#{connector, to})` | Hierarchy: Grid, Snap to grid, Connector, Meet |

`froxel run instance_object --help` and the other tools work from the
command line as every MCP tool does. `inspect_document` names each object's
template and parent.
