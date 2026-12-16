# Modifiers

The Inspector's **Modifiers** section keeps an object's voxels as a source
and runs a stack of operations over them. Every change to the stack runs it
again from that source, so nothing is lost: turning the stack off shows the
source exactly, and the order of the operations matters.

- **Add modifier stack** copies the object's current voxels as the source.
- **Add Mirror** adds the mirror image across a plane on X, Y or Z. With
  **Touching** the plane sits just past the far side, so the copy touches the
  original; otherwise **at** is the plane's cell edge. Where the copy lands
  on a voxel, the voxel stays.
- **Add Recolor** gives every voxel of slot **from** slot **to**
  (**Active** picks the active palette slot).
- **Add Array** repeats the input **count** times in all, each copy
  **x y z** cells on from the one before (it starts one source width apart
  on X). Where copies overlap, the earlier copy stays. A stack that would
  make more voxels than one full 256³ model (16,777,216) is refused, and
  the object keeps its cells.

A stack holds at most 256 modifiers, enabled or not; adding past that is
refused and nothing changes. A file an older Froxel wrote with a longer
stack opens with its voxels and without the stack, with a warning.
- **Add Bevel** rounds outside edges and corners off: **size** passes of
  the Smooth filter that only removes (a voxel with at most 12 solid
  neighbours goes), so flat faces stay.
- **Add Noise** pushes the surface in and out with fractal noise, the
  Deform tool's displace: **amount** is the most it moves in cells, **scale**
  the bump size, and the same **seed** always gives the same voxels.
- **Add Smooth** runs the Smooth tool's majority filter over the whole
  input: **passes**, **fill at** and **remove at** as in that tool.
- No modifier makes a new colour: every voxel keeps a slot from the input,
  so materials and emission stay with their slots.
- Each modifier has a checkbox to turn it off, **Up** and **Down** to
  reorder it, and **Remove**. **Stack on** turns the whole stack off.
- **Bake** keeps the voxels as they are, hand edits included, and drops the
  stack, so its modifiers can no longer be changed. **Remove stack** goes
  back to the source and drops it, with what the modifiers made and any
  hand edits since. Undo brings either back.

Every change is one undo step; a drag on a number is one step when it ends.
In the window a change is evaluated on a worker thread, so a large stack
does not hold the editor: the panel shows **Applying the modifiers…** with
the seconds so far and **Cancel**, which keeps the voxels as they were.
Further changes meanwhile build on the one running. The result lands only
on the voxels it was made from; after an Undo or a hand edit meanwhile it is
dropped. MCP, Rhai, and recipes evaluate at once.
A stack that is invalid or would put voxels outside the editor's world is
refused and nothing changes. Bevel, Noise, and Smooth work on the box
around the voxels made so far, so after an Array with copies far apart that
box can pass their limit; the refusal names the modifier, and moving it
before Array and Mirror, or the copies closer, fixes it.

While an object has a stack, its voxels are the stack's result. Painting or
sculpting them by hand is allowed and not lost, but the stack then refuses
to run over the edit until it is baked (keeping the edit) or removed
(discarding it for the source).

## Files, scripts and tools

The stack is saved in the `.vox` (the `MVMD` chunk) with its source, so it
survives saving, reopening and crash recovery. An object whose result is
empty (a lone voxel under Bevel) is still written, as an empty model in its
box, so its stack and source come back; no voxel is added for it. MagicaVoxel and other readers
skip the chunk and see the result voxels, and mesh export writes the result.
A file whose voxels no longer match its stack (edited elsewhere) opens with
the stack waiting, as after a hand edit.

A stack belongs to its object's node in the file, not to its name, so
objects may share a name. Files from Froxel 0.6 and earlier kept stacks by
name: such a stack opens on the one object of that name, and when several
objects share it, on none, with a warning; the voxels stay as saved, and
setting the stack again on the right object saves it the new way.

When a script regenerates an object with a stack, the cells the script
writes become the new source and the stack runs over them in the same undo
step. Scripts and recipes use the same operations as MCP, with the same defaults: `set_modifiers`,
`clear_modifiers` and `get_modifiers` ([MCP](mcp.md), [scripting](scripting.md)).
A JSON recipe layer is `{"tool": "set_modifiers", "arguments": {...}}`.
