// The visionOS shell of the tabletop: SwiftUI scenes, RealityKit rendering
// and the ARKit providers around the Rust core (`FroxelRuntime`, the C ABI
// over Froxel's editor Session). It does no editing, picking, undo, meshing
// or file work of its own. Every other file in this target is compiled only
// for visionOS; on the macOS host the module is empty.
@_exported import FroxelRuntime
