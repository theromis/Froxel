// Swift through the C ABI into the Rust core: the end-to-end slice the app
// runs. Built only with FROXEL_RUST_LIB set (see Package.swift).
#if FROXEL_RUST_LINKED
import Foundation
import simd
import XCTest
@testable import FroxelRuntime

final class FroxelCoreTests: XCTestCase {
    /// A ray straight down onto cell column (x, y), in room metres.
    private func down(_ state: CoreState, _ x: Int32, _ y: Int32) -> (SIMD3<Float>, SIMD3<Float>) {
        let m = state.root
        let from = m * SIMD4<Float>(Float(x) + 0.5, Float(y) + 0.5, 20.5, 1)
        let dir = m * SIMD4<Float>(0, 0, -1, 0)
        return (SIMD3(from.x, from.y, from.z), simd_normalize(SIMD3(dir.x, dir.y, dir.z)))
    }

    func testSpatialIdsTapAndTextsComeFromTheCore() throws {
        let core = try FroxelCore()
        XCTAssertTrue(try core.placeManually(head: matrix_identity_float4x4))
        XCTAssertTrue(try core.confirm())
        let ray = down(try core.state(), 0, 0)
        // An id first seen at its end is a whole tap.
        XCTAssertEqual(try core.spatialPinch(id: AnyHashable("tap"), .end, time: 1, origin: ray.0, direction: ray.1), .committed)
        XCTAssertEqual(try core.state().cellCount, 1)
        XCTAssertEqual(try core.spatialPinch(id: AnyHashable("never"), .cancel, time: 2, origin: ray.0, direction: ray.1), .ignored)
        FroxelCore.setLanguage(["en-US"])
        XCTAssertEqual(core.outcomeText(.outside), "Outside the build area.")
        XCTAssertNil(core.outcomeText(.committed))
        XCTAssertEqual(FroxelCore.handsNote(.requesting), "Waiting for permission to follow your hands.")
        XCTAssertEqual(FroxelCore.fileText(opened: false, name: "Tabletop.vox"), "Saved Tabletop.vox.")
        FroxelCore.setLanguage(["ru-RU"])
        XCTAssertEqual(FroxelCore.fileText(opened: true, name: "a.vox"), "Открыт a.vox.")
        FroxelCore.setLanguage(["en"])
    }

    func testPlaceTapUndoSaveAndReopen() throws {
        let core = try FroxelCore()
        XCTAssertEqual(try core.state().stage, .unplaced)
        XCTAssertTrue(try core.placeManually(head: matrix_identity_float4x4))
        XCTAssertTrue(try core.confirm())
        let state = try core.state()
        XCTAssertEqual(state.stage, .placed)
        XCTAssertEqual(state.cellSize, 0.02)

        let ray = down(state, 0, 0)
        let target = try XCTUnwrap(try core.preview(origin: ray.0, direction: ray.1))
        XCTAssertEqual(target.write, SIMD3(0, 0, 0))
        XCTAssertEqual(try core.pinch(.begin, hand: 0, time: 0, origin: ray.0, direction: ray.1), .armed)
        XCTAssertEqual(try core.pinch(.end, hand: 0, time: 0.05, origin: ray.0, direction: ray.1), .committed)
        XCTAssertEqual(try core.state().cellCount, 1)

        let chunks = try core.syncMeshes()
        XCTAssertEqual(chunks.count, 1)
        XCTAssertEqual(chunks[0].indices.count, 36)

        XCTAssertTrue(try core.undo())
        XCTAssertEqual(try core.state().cellCount, 0)
        XCTAssertTrue(try core.redo())

        let url = FileManager.default.temporaryDirectory.appendingPathComponent("froxel-swift-\(UUID()).vox")
        defer { try? FileManager.default.removeItem(at: url) }
        try core.save(url)
        try core.newDocument()
        XCTAssertEqual(try core.state().cellCount, 0)
        try core.open(url)
        XCTAssertEqual(try core.state().cellCount, 1)

        XCTAssertThrowsError(try core.open(url.appendingPathExtension("missing"))) { error in
            XCTAssertEqual((error as? FroxelError)?.code, -4)
        }
    }

    func testTrackingLossFreezesEdits() throws {
        let core = try FroxelCore()
        try core.placeManually(head: matrix_identity_float4x4)
        try core.confirm()
        let ray = down(try core.state(), 1, 1)
        try core.pinch(.begin, hand: 3, time: 0, origin: ray.0, direction: ray.1)
        try core.pinch(.move, hand: 3, time: 0.2, origin: ray.0, direction: ray.1)
        XCTAssertEqual(try core.state().cellCount, 1)
        try core.setTracking(false)
        XCTAssertEqual(try core.state().stage, .lost)
        XCTAssertEqual(try core.state().cellCount, 0)
        XCTAssertEqual(try core.pinch(.end, hand: 3, time: 0.3, origin: ray.0, direction: ray.1), .ignored)
    }

    func testMatrixConversionIsColumnMajor() {
        let m = simd_float4x4(
            SIMD4(1, 2, 3, 4), SIMD4(5, 6, 7, 8), SIMD4(9, 10, 11, 12), SIMD4(13, 14, 15, 16))
        XCTAssertEqual(simd_float4x4(fx: m.fx), m)
        XCTAssertEqual(m.fx.m.12, 13)
    }
}
#endif
