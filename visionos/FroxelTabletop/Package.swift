// swift-tools-version: 6.0
// The Froxel tabletop for Apple Vision Pro.
//
// The editor core is Froxel's Rust `Session`, linked as a static library
// (`libfroxel.a`, built with `cargo rustc --lib --features tabletop
// --crate-type staticlib`) and called through the C ABI in
// `CFroxelTabletop/include/froxel_tabletop.h`.
//
// - `CFroxelTabletop`: the C header as a Swift module.
// - `FroxelRuntime`: the thin Swift wrapper over that ABI (ownership,
//   errors, simd conversions). No editing logic.
// - `TabletopUI`: the visionOS shell (SwiftUI, RealityKit, ARKit). It uses
//   only `FroxelRuntime`; on other platforms it compiles to nothing.
//
// Set `FROXEL_RUST_LIB` to the folder holding `libfroxel.a` to link it and
// run the Swift tests that call into Rust (`FroxelRuntimeTests`).
import Foundation
import PackageDescription

let rustLib = ProcessInfo.processInfo.environment["FROXEL_RUST_LIB"]
let linkRust: [LinkerSetting] = rustLib.map {
    [.unsafeFlags(["-L\($0)"]), .linkedLibrary("froxel")]
} ?? []
let rustDefines: [SwiftSetting] = rustLib == nil ? [] : [.define("FROXEL_RUST_LINKED")]

// The Rust-calling tests exist only when the library is there to link:
// SwiftPM links module objects directly, so without it every test bundle
// would fail on the undefined `froxel_tt_*` symbols.
let runtimeTests: [Target] = rustLib == nil ? [] : [
    .testTarget(
        name: "FroxelRuntimeTests",
        dependencies: ["FroxelRuntime"],
        swiftSettings: [.swiftLanguageMode(.v5)] + rustDefines,
        linkerSettings: linkRust
    ),
]

let package = Package(
    name: "FroxelTabletop",
    platforms: [.macOS(.v15), .visionOS("26.0")],
    products: [
        .library(name: "FroxelRuntime", targets: ["FroxelRuntime"]),
        .library(name: "TabletopUI", targets: ["TabletopUI"]),
    ],
    targets: [
        .target(name: "CFroxelTabletop"),
        .target(
            name: "FroxelRuntime",
            dependencies: ["CFroxelTabletop"],
            swiftSettings: [.swiftLanguageMode(.v5)],
            linkerSettings: linkRust
        ),
        .target(
            name: "TabletopUI",
            dependencies: ["FroxelRuntime"],
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
    ] + runtimeTests
)
