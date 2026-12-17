# Modifier source persistence regression cases

## 1. Prevent data loss (release blocker)

Start with a failing regression in the repository. Create a document with
a nonempty first object. Add KeepSource with one voxel at (4,0,0), palette
2. Apply enabled Bevel size 1. Confirm one source voxel and zero evaluated
voxels. Save as VOX, reopen, locate KeepSource by identity, verify the stack
and source, disable Bevel and check the exact voxel and palette return.
Repeat after saving and reopening the first object before adding KeepSource.
Cover recovery through the actual recovery writer and reader. Also test a
sole object with an empty result and a second save after reload.

Inspect src/state/vox/write.rs (pack_model and fresh scene packing) and
src/state/vox/modifiers.rs (missing transform IDs). Preserve a valid model
and transform for each object with a stack even when evaluation is empty.
Keep source data separate from visible geometry. Never insert a dummy voxel.
Keep existing handling of ordinary empty objects and existing VOX files.
Check that transforms, dimensions, names and neighboring objects survive.
If encoding is impossible, fail before replacing the prior file.
Update tests/stateful.rs so its expected state catches lost stacks instead
of ignoring all objects with empty cells.

## 2. Isolate tests

Replace shared fixed output directories in tests/mcp.rs, including
froxel-mcp-variants, froxel-mcp-variants-roundtrip and froxel-mcp-frame-variants,
with unique per-test directories. Keep them alive through assertions and
clean up only their own contents. Check parallel runs of the test binaries
without starting concurrent builds.

## 3. Correct current documentation

Update docs/editor-roadmap.md and current guides for JSON-only recipes
and sprite metadata (json or none). Replace the stale Alpine link with
a real JSON example, verify links and remove obsolete PyYAML setup.
Keep historical audit records intact. Do not reintroduce YAML.
