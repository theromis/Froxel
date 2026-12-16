# Froxel on a real table

Research brief · 2026-12-16 · Source snapshot `513fb9f`

The user sees their own desk through Apple Vision Pro. They choose a spot,
confirm a grid and build directly with their hands. The model stays on the
desk as they move around it. The editing surface lives in the room. A small
palette may sit beside it.

## First experiment

Place a base on a desk and build a small tree. Add the trunk, paint the
crown, step around the tree and remove one voxel on the far side. Undo the
removal. Rotate and scale the tree without painting. Interrupt tracking
during a stroke and recover without stray edits. Save and reopen the VOX
on a Mac and compare the geometry and palette. Keep room coordinates local.

## Questions for the prototype

- Compare a mixed ImmersiveSpace with RealityKit and ARKit to Compositor
  Services with Metal. Identify which parts of the Rust editor can be reused.
- Compare system gestures and optional hand joints. Specify the preview,
  commit and cancel rules, including accidental pinches and tracking loss.
- Test automatic table placement and manual positioning. Keep fingers clear
  of the real surface. Include left-handed and one-handed workflows.
- Measure placement drift, selection errors, latency and fatigue. Separate
  simulator results from physical device observations.

Start with Apple's [plane placement sample](https://developer.apple.com/documentation/visionos/placing-content-on-detected-planes)
and [ARKit on visionOS](https://developer.apple.com/documentation/arkit/arkit-in-visionos).
