#if os(visionOS)
import Foundation
import FroxelRuntime
import QuartzCore
import RealityKit
import simd

/// A scripted pass over the shell, for the simulator, where no hand can
/// pinch: the launch argument `-froxel-selftest` (`simctl launch <device>
/// com.lonje.froxel.tabletop -froxel-selftest`) or `FROXEL_TABLETOP_SELFTEST=1`
/// (`SIMCTL_CHILD_FROXEL_TABLETOP_SELFTEST=1`) opens the immersive space and
/// drives the same model calls the controls and the spatial gesture make,
/// so every decision is still the Rust core's. Each step is one
/// `FROXEL_SELFTEST` line on stderr. It is not a gesture test: the rays are
/// synthesized, not produced by `SpatialEventGesture`.
extension TabletopModel {
    public static var selfTestRequested: Bool {
        ProcessInfo.processInfo.arguments.contains("-froxel-selftest")
            || ProcessInfo.processInfo.environment["FROXEL_TABLETOP_SELFTEST"] == "1"
    }

    /// `-froxel-trace` (or the self-test): each spatial event and the core's
    /// answer as a `FROXEL_TRACE` line on stderr.
    static let tracing = selfTestRequested || ProcessInfo.processInfo.arguments.contains("-froxel-trace")

    func trace(_ text: @autoclosure () -> String) {
        guard Self.tracing else { return }
        FileHandle.standardError.write(Data("FROXEL_TRACE \(text())\n".utf8))
    }

    func selfTest() async {
        report("start", "available=\(available) palette=\(palette.count) status=\(status)")
        guard available else { return }
        // The manual placement puts the base 0.5 m ahead and 0.45 m below
        // the head, at the lower edge of the simulator camera's view. For
        // the screenshot the tracked head is lifted 0.15 m, so the base is
        // in view but below the window's controls; the cells are 4 cm.
        let tracked = trackedHead
        report("head", tracked.map { "arkit position=\(SIMD3($0.columns.3.x, $0.columns.3.y, $0.columns.3.z))" } ?? "none (no world tracking)")
        var head = tracked ?? matrix_identity_float4x4
        if tracked == nil { head.columns.3.y = 1.5 }
        head.columns.3.y += 0.15
        placeInFront(head: head)
        setCellSize(0.04)
        report("place", describe())
        confirm()
        report("confirm", describe())
        guard let s = state else { return }
        // Straight down onto the middle of the base, from 40 cm above it.
        let down = SIMD3<Float>(0, -1, 0)
        let above = s.anchorPosition + SIMD3(0, 0.4, 0)
        pinch(id: AnyHashable("tap"), phase: .end, origin: above, direction: down)
        report("tap", describe())
        // A stroke: press, hold past the arm delay, drag across four cells.
        pinch(id: AnyHashable("stroke"), phase: .begin, origin: above + SIMD3(s.cellSize * 3, 0, 0), direction: down)
        try? await Task.sleep(for: .milliseconds(150))
        for step in 1...4 {
            let at = above + SIMD3(s.cellSize * 3, 0, s.cellSize * Float(step))
            pinch(id: AnyHashable("stroke"), phase: .move, origin: at, direction: down)
            try? await Task.sleep(for: .milliseconds(30))
        }
        pinch(id: AnyHashable("stroke"), phase: .end, origin: above + SIMD3(s.cellSize * 3, 0, s.cellSize * 4), direction: down)
        report("stroke", describe())
        undo()
        report("undo", describe())
        redo()
        report("redo", describe())
        save()
        report("save", describe())
        await spatialSelfTest(head: head)
        // The hand steps expect a near-empty table at 4 cm cells.
        newDocument()
        replace()
        placeInFront(head: head)
        setCellSize(0.04)
        confirm()
        report("reset", describe())
        await handSelfTest(head: head)
    }

    // MARK: Library, grab, brush, files (synthesized system pinches)

    /// A ray straight down onto a room point, from 40 cm above it.
    private func downOnto(_ p: SIMD3<Float>) -> (SIMD3<Float>, SIMD3<Float>) {
        (p + SIMD3(0, 0.4, 0), SIMD3(0, -1, 0))
    }

    /// The room point of a cell-space point under the current root.
    private func roomPoint(_ c: SIMD3<Float>) -> SIMD3<Float> {
        guard let root = state?.root else { return .zero }
        let p = root * SIMD4(c.x, c.y, c.z, 1)
        return SIMD3(p.x, p.y, p.z)
    }

    private func tapColumn(_ id: String, x: Int32, y: Int32) {
        let (o, d) = downOnto(roomPoint(SIMD3(Float(x) + 0.5, Float(y) + 0.5, 0)))
        pinch(id: AnyHashable(id), phase: .end, origin: o, direction: d)
    }

    private func spatialSelfTest(head: simd_float4x4) async {
        // 1. A bundled model on the placed table, as an unsaved copy.
        guard let frog = library.first(where: { $0.name == "Frog" }) else {
            report("library", "no Frog in \(library.map(\.name))")
            return
        }
        report("library-list", "entries=\(library.count) names=\(library.map(\.name).joined(separator: ","))")
        let epoch0 = state?.placementEpoch ?? 0
        openLibrary(frog)
        report("library-open", "pending=\(pendingReplacement != nil) epoch=\(epoch0)->\(state?.placementEpoch ?? 0) " + describe())
        try? await Task.sleep(for: .milliseconds(300))

        // 2. Two system pinches hold the model: move it 10 cm right, 5 cm
        //    nearer, and spread the hands to scale it by 1.25.
        guard let s = state else { return }
        let a0 = s.anchorPosition + SIMD3(-0.1, 0, 0)
        let b0 = s.anchorPosition + SIMD3(0.1, 0, 0)
        let cell0 = s.cellSize
        var (o, d) = downOnto(a0)
        pinch(id: AnyHashable("grab-a"), phase: .move, origin: o, direction: d)
        (o, d) = downOnto(b0)
        pinch(id: AnyHashable("grab-b"), phase: .move, origin: o, direction: d)
        report("grab-begin", "grabbing=\(state?.grabbing ?? false) cells=\(state?.cellCount ?? 0)")
        let shift = SIMD3<Float>(0.1, 0, 0.05)
        for i in 1...10 {
            let t = Float(i) / 10
            let spread = SIMD3<Float>(0.025 * t, 0, 0)
            (o, d) = downOnto(a0 + shift * t - spread)
            pinch(id: AnyHashable("grab-a"), phase: .move, origin: o, direction: d)
            (o, d) = downOnto(b0 + shift * t + spread)
            pinch(id: AnyHashable("grab-b"), phase: .move, origin: o, direction: d)
            try? await Task.sleep(for: .milliseconds(30))
        }
        (o, d) = downOnto(a0 + shift - SIMD3(0.025, 0, 0))
        pinch(id: AnyHashable("grab-a"), phase: .end, origin: o, direction: d)
        pinch(id: AnyHashable("grab-b"), phase: .end, origin: o, direction: d)
        let moved = (state?.anchorPosition ?? .zero) - s.anchorPosition
        report("grab-end", "moved=\(moved) scale=\((state?.cellSize ?? 0) / cell0) epoch=\(state?.placementEpoch ?? 0) undo=\(state?.undoCount ?? 0) " + describe())
        try? await Task.sleep(for: .milliseconds(300))

        // 3. Edits resume on the moved model: a 2-cell brush mirrored
        //    left-right, on an empty column near the box's corner.
        guard let m = state else { return }
        setBrushSize(2)
        setMirror(.x)
        let before = m.cellCount
        tapColumn("brush", x: m.boxMin.x + 1, y: m.boxMin.y + 1)
        report("brush-mirror", "size=\(state?.brushSize ?? 0) mirror=\(String(describing: state?.mirror)) at=\(state?.mirrorAt ?? 0) added=\((state?.cellCount ?? 0) - before) undo=\(state?.undoCount ?? 0)")
        setMirror(.off)
        setBrushSize(1)

        // 4. Save beside earlier files, reopen, compare.
        let cells = state?.cellCount ?? 0
        guard let saved = save() else { report("library-save", "failed " + describe()); return }
        report("library-save", "file=\(saved.lastPathComponent) unsaved=\(state?.unsaved ?? true)")
        newDocument()
        open(saved)
        report("library-reopen", "cells=\(state?.cellCount ?? 0) expected=\(cells) same=\((state?.cellCount ?? -1) == cells) " + describe())

        // 5. USDZ: written by Rust, read back by RealityKit.
        if let url = exportUSDZ() {
            let size = (try? FileManager.default.attributesOfItem(atPath: url.path)[.size] as? Int) ?? 0
            do {
                let entity = try await Entity(contentsOf: url)
                var meshes = 0
                func count(_ e: Entity) {
                    if e.components.has(ModelComponent.self) { meshes += 1 }
                    e.children.forEach(count)
                }
                count(entity)
                let bounds = entity.visualBounds(relativeTo: nil)
                report("usdz", "file=\(url.lastPathComponent) bytes=\(size) realitykit=loaded meshes=\(meshes) extents=\(bounds.extents)")
            } catch {
                report("usdz", "file=\(url.lastPathComponent) bytes=\(size) realitykit=FAILED \(error)")
            }
        } else {
            report("usdz", "export failed " + describe())
        }
    }

    // MARK: Hands (synthetic)

    /// The hand path with SYNTHETIC joints: the simulator has no hand
    /// tracking, so first the real opt-in runs (and must fall back), then
    /// made-up skeletons go through `applyHandFrame`, the call the per-frame
    /// poll makes with ARKit's, so the Rust core decides every cursor,
    /// target and edit. Nothing here was seen by a real hand.
    private func handSelfTest(head: simd_float4x4) async {
        // 1. The real opt-in, as the toggle does it.
        setHandsWanted(true)
        for _ in 0..<40 where handStatus == .off || handStatus == .requesting {
            try? await Task.sleep(for: .milliseconds(50))
        }
        report("hands-optin", "real status=\(handStatus) wanted=\(handsWanted)")
        // The fallback: a system pinch still edits.
        guard let s = state else { return }
        let before = s.cellCount
        let above = s.anchorPosition + SIMD3(s.cellSize * -5, 0.4, s.cellSize * -5)
        pinch(id: AnyHashable("fallback"), phase: .end, origin: above, direction: SIMD3(0, -1, 0))
        report("hands-fallback", "system pinch added=\((state?.cellCount ?? 0) - before) " + describe())

        // 2. SYNTHETIC skeletons through the same core path.
        syntheticHands = true
        do { try setSyntheticHandTracking(.running) } catch { report("hands-error", "\(error)"); return }
        let root = s.root
        var clock = CACurrentMediaTime()
        func room(_ c: SIMD3<Float>) -> SIMD3<Float> {
            let p = root * SIMD4(c.x, c.y, c.z, 1)
            return SIMD3(p.x, p.y, p.z)
        }
        func over(_ x: Int, _ y: Int) -> SIMD3<Float> { SIMD3(Float(x) + 0.5, Float(y) + 0.5, 1.2) }
        @discardableResult
        func frames(_ n: Int, from a: SIMD3<Float>, to b: SIMD3<Float>? = nil, gap: Float, hands: Bool = true) async -> HandsState? {
            var last: HandsState?
            for i in 1...n {
                clock += 1.0 / 90.0
                let tip = b.map { a + ($0 - a) * Float(i) / Float(n) } ?? a
                let index = room(tip)
                let skeleton = HandSkeletonInput.synthetic(side: .right, index: index, thumb: index - SIMD3(0, gap, 0))
                last = applyHandFrame(time: clock, head: head, hands: hands ? [skeleton] : [])
                try? await Task.sleep(for: .milliseconds(11))
            }
            return last
        }
        let open: Float = 0.08, shut: Float = 0.005

        // Hover: a cursor and a target, no edit.
        var count = state?.cellCount ?? 0
        let hover = await frames(30, from: over(-3, -2), gap: open)
        report("hands-hover", "SYNTHETIC target=\(String(describing: hover?.right.target?.write)) phase=\(String(describing: hover?.right.phase)) edited=\((state?.cellCount ?? 0) - count) " + describe())

        // A pinch: one cell, one undo step.
        count = state?.cellCount ?? 0
        var steps = state?.undoCount ?? 0
        await frames(10, from: over(-3, -2), gap: open)
        await frames(12, from: over(-3, -2), gap: shut)
        await frames(4, from: over(-3, -2), gap: open)
        report("hands-tap", "SYNTHETIC added=\((state?.cellCount ?? 0) - count) undoSteps=\((state?.undoCount ?? 0) - steps) " + describe())

        // A stroke across six columns: one undo step.
        count = state?.cellCount ?? 0
        steps = state?.undoCount ?? 0
        await frames(10, from: over(-3, 2), gap: open)
        await frames(12, from: over(-3, 2), gap: shut)
        await frames(40, from: over(-3, 2), to: over(2, 2), gap: shut)
        await frames(4, from: over(2, 2), gap: open)
        report("hands-stroke", "SYNTHETIC added=\((state?.cellCount ?? 0) - count) undoSteps=\((state?.undoCount ?? 0) - steps) " + describe())

        // Tracking lost mid-stroke: the stroke's cells go back.
        count = state?.cellCount ?? 0
        steps = state?.undoCount ?? 0
        await frames(10, from: over(-3, 4), gap: open)
        await frames(12, from: over(-3, 4), gap: shut)
        await frames(20, from: over(-3, 4), to: over(0, 4), gap: shut)
        let during = state?.cellCount ?? 0
        await frames(15, from: over(0, 4), gap: shut, hands: false)
        let after = state?.cellCount ?? 0
        let back = await frames(15, from: over(0, 4), gap: shut)
        await frames(4, from: over(0, 4), gap: open)
        report("hands-lost", "SYNTHETIC during=+\(during - count) after=+\(after - count) returnedClosed=\(String(describing: back?.right.phase)) final=+\((state?.cellCount ?? 0) - count) undoSteps=\((state?.undoCount ?? 0) - steps)")

        // A mode change mid-stroke cancels it; the closed hand writes nothing.
        count = state?.cellCount ?? 0
        await frames(10, from: over(-3, 6), gap: open)
        await frames(12, from: over(-3, 6), gap: shut)
        await frames(15, from: over(-3, 6), to: over(-1, 6), gap: shut)
        setMode(.paint)
        await frames(15, from: over(-1, 6), to: over(1, 6), gap: shut)
        await frames(4, from: over(1, 6), gap: open)
        report("hands-mode", "SYNTHETIC added=\((state?.cellCount ?? 0) - count) mode=\(String(describing: state?.mode)) " + describe())
        setMode(.add)

        // A system pinch while the hand is seen edits nothing (no double edit).
        await frames(5, from: over(4, -4), gap: open)
        count = state?.cellCount ?? 0
        pinch(id: AnyHashable("duplicate"), phase: .end, origin: above, direction: SIMD3(0, -1, 0))
        report("hands-duplicate", "SYNTHETIC claimsIndirect=\(handsState?.claimsIndirect ?? false) added=\((state?.cellCount ?? 0) - count)")

        // Undo and redo of the hand stroke.
        undo()
        report("hands-undo", describe())
        redo()
        report("hands-redo", describe())

        // Show the dock on one synthetic palm. Pinch Size Up with the other.
        count = state?.cellCount ?? 0
        let palm = s.anchorPosition + SIMD3<Float>(-0.15, 0.15, 0.1)
        let eye = head.columns.3
        let left = HandSkeletonInput.synthetic(side: .left, index: palm + SIMD3(0, 0.07, 0),
                                                thumb: palm - SIMD3(0, 0.01, 0))
            .withPalm(at: palm, toward: SIMD3(eye.x, eye.y, eye.z))
        for _ in 0..<15 {
            clock += 1.0 / 90.0
            _ = applyHandFrame(time: clock, head: head, hands: [left])
        }
        if let dock = currentDock(), let tip = dock.items.first(where: { $0.kind == .sizeUp })?.centre {
            for i in 0..<40 {
                let gap = (15...33).contains(i) ? shut : open
                let right = HandSkeletonInput.synthetic(side: .right, index: tip, thumb: tip - SIMD3(0, gap, 0))
                clock += 1.0 / 90.0
                _ = applyHandFrame(time: clock, head: head, hands: [left, right])
                try? await Task.sleep(for: .milliseconds(11))
            }
            report("hands-dock", "SYNTHETIC items=\(dock.items.count) size=\(state?.brushSize ?? 0) added=\((state?.cellCount ?? 0) - count)")
            setBrushSize(1)
        } else {
            report("hands-dock", "FAILED missing Size Up")
        }

        // Hold a hovering cursor for a screenshot, then hand the app back
        // to its real hand tracking state.
        await frames(30, from: over(1, -2), gap: open)
        report("hands-hold", "SYNTHETIC cursor shown for 20 s")
        for _ in 0..<40 {
            try? await Task.sleep(for: .milliseconds(500))
            await frames(1, from: over(1, -2), gap: open)
        }
        syntheticHands = false
        do { try setSyntheticHandTracking(handStatus) } catch {}
        renderer.showHands(nil, mode: .add)
        report("hands-done", "real status=\(handStatus) " + describe())
    }

    private func describe() -> String {
        guard let s = state else { return "state=nil status=\(status)" }
        return "stage=\(s.stage) cells=\(s.cellCount) undo=\(s.undoCount) redo=\(s.redoCount) "
            + "anchor=\(s.anchorPosition) cell=\(s.cellSize) unsaved=\(s.unsaved) "
            + "chunks=\(renderer.chunkCount) status=\(status)"
    }

    private func report(_ step: String, _ text: String) {
        FileHandle.standardError.write(Data("FROXEL_SELFTEST \(step) \(text)\n".utf8))
    }
}
#endif
