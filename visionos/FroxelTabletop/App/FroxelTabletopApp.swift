// The app target's only source. Everything else is in the package
// (`TabletopUI` over `FroxelRuntime`, over the Rust core in libfroxel.a).
// The app target is ../../FroxelTabletop.xcodeproj; how to build and launch
// it is in docs/research/visionos-rust-progress.md.
import SwiftUI
import TabletopUI

@main
struct FroxelTabletopApp: App {
    var body: some Scene {
        TabletopScenes()
    }
}
