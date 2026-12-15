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
- Each modifier has a checkbox to turn it off, **Up** and **Down** to
  reorder it, and **Remove**. **Stack on** turns the whole stack off.
- **Bake** keeps the voxels as they are and drops the stack. **Remove
  stack** goes back to the source and drops it.

Every change is one undo step; a drag on a number is one step when it ends.
A stack that is invalid or would put voxels outside the editor's world is
refused and nothing changes.

While an object has a stack, its voxels are the stack's result. Painting or
sculpting them by hand is allowed and not lost, but the stack then refuses
to run over the edit until it is baked (keeping the edit) or removed
(discarding it for the source).

## Files, scripts and tools

The stack is saved in the `.vox` (the `MVMD` chunk) with its source, so it
survives saving, reopening and crash recovery. MagicaVoxel and other readers
skip the chunk and see the result voxels, and mesh export writes the result.
A file whose voxels no longer match its stack (edited elsewhere) opens with
the stack waiting, as after a hand edit.

When a script regenerates an object with a stack, the cells the script
writes become the new source and the stack runs over them in the same undo
step. Scripts and recipes use the same operations as MCP: `set_modifiers`,
`clear_modifiers` and `get_modifiers` ([MCP](mcp.md), [scripting](scripting.md)).
A JSON or YAML recipe layer is `{"tool": "set_modifiers", "arguments": {...}}`.
