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

The stack is an editor prototype: saving writes the result voxels, and the
stack itself is not stored in the file yet. See the
[roadmap](editor-roadmap.md) for persistence and more operations.
