// The Swift side of the C ABI in froxel_tabletop.h: ownership of the Rust
// handle, error codes as Swift errors, and simd conversions. It holds no
// document, edit or placement logic of its own; every call goes to Rust.

import CFroxelTabletop
import Foundation
import simd

public struct FroxelError: Error, CustomStringConvertible, Sendable {
    public let code: Int32
    public let message: String
    public var description: String { "Froxel error \(code): \(message)" }
    /// `FX_ERR_STATE`: refused in this state (e.g. unsaved changes).
    public var refusedInState: Bool { code == FX_ERR_STATE }
}

public enum EditMode: UInt32, Sendable, CaseIterable {
    case add = 0, paint = 1, erase = 2
}

public enum Stage: Int32, Sendable {
    case unplaced = 0, candidate = 1, placed = 2, lost = 3
}

public enum PinchPhase: UInt32, Sendable {
    case begin = 0, move = 1, end = 2, cancel = 3
}

public enum PinchOutcome: Int32, Sendable {
    case ignored = 0, armed, edited, committed, cancelled, blocked, outside, tooFast, secondHand, handsActive
    /// Two pinches hold the model; it moves, turns and scales with them.
    case grabbed
    /// A grab ended: the model stays where it was left.
    case moved
    /// A hand pinched a dock item.
    case picked
}

/// The mirror (`FX_MIRROR_*`).
public enum Mirror: UInt32, Sendable, CaseIterable {
    case off = 0, x = 1, y = 2
}

/// One bundled library model.
public struct LibraryEntry: Sendable, Identifiable, Equatable {
    public var id: Int { index }
    public var index: Int
    public var name: String
    public var category: String
    public var parametric: Bool
}

/// What a dock item does (`FX_DOCK_*`).
public enum DockKind: UInt8, Sendable {
    case swatch = 0, sizeDown, sizeUp, mirrorX, mirrorY
}

public struct DockItem: Sendable, Equatable {
    public var centre: SIMD3<Float>
    public var rgba: SIMD4<UInt8>
    public var kind: DockKind
    public var slot: UInt8
    public var active: Bool
    public var hovered: Bool
    public var disabled: Bool
}

/// The palette beside a hand, as the core lays it out (room metres).
public struct DockState: Sendable, Equatable {
    public var frame: simd_float4x4
    public var items: [DockItem]
    public var hand: HandSide
    public var itemRadius: Float
}

/// Hand tracking as the shell reports it to the core (`FX_HANDS_*`).
public enum HandTrackingStatus: UInt32, Sendable {
    case off = 0, requesting, running, denied, unsupported, stopped
}

public enum HandSide: UInt8, Sendable {
    case left = 0, right = 1
}

/// A hand's pinch (`FX_HAND_PHASE_*`).
public enum HandPinchPhase: UInt8, Sendable {
    case open = 0, closing, held, spent
}

/// One hand's skeleton in one frame, as ARKit's `HandAnchor` gives it:
/// joints in `HandSkeleton.JointName` C order (`ar_hand_skeleton_joint_name_t`).
public struct HandSkeletonInput: Sendable {
    public static let jointCount = Int(FX_JOINT_COUNT)
    public var side: HandSide
    public var tracked: Bool
    public var originFromAnchor: simd_float4x4
    /// `jointCount` anchor-from-joint transforms.
    public var joints: [simd_float4x4]
    public var jointTracked: [Bool]

    public init(side: HandSide, tracked: Bool, originFromAnchor: simd_float4x4, joints: [simd_float4x4], jointTracked: [Bool]) {
        self.side = side
        self.tracked = tracked
        self.originFromAnchor = originFromAnchor
        self.joints = joints
        self.jointTracked = jointTracked
    }

    /// A synthetic hand (simulator self-test only): the anchor at the room
    /// origin and only the thumb and index tips tracked, at room points.
    public static func synthetic(side: HandSide, index: SIMD3<Float>, thumb: SIMD3<Float>) -> HandSkeletonInput {
        var joints = [simd_float4x4](repeating: matrix_identity_float4x4, count: jointCount)
        var tracked = [Bool](repeating: false, count: jointCount)
        for (j, p) in [(Int(FX_JOINT_INDEX_TIP), index), (Int(FX_JOINT_THUMB_TIP), thumb)] {
            joints[j].columns.3 = SIMD4(p.x, p.y, p.z, 1)
            tracked[j] = true
        }
        return HandSkeletonInput(side: side, tracked: true, originFromAnchor: matrix_identity_float4x4, joints: joints, jointTracked: tracked)
    }

    /// The synthetic hand with a palm (wrist, index and little knuckles)
    /// centred at `palm`, facing `toward`, fingers up: the joints the core
    /// reads to show the dock. Simulator self-test only.
    public func withPalm(at palm: SIMD3<Float>, toward: SIMD3<Float>) -> HandSkeletonInput {
        var s = self
        let n = simd_normalize(toward - palm)
        let up = SIMD3<Float>(0, 1, 0)
        let across = simd_normalize(simd_cross(up, n))
        let side: Float = self.side == .right ? 1 : -1
        let points: [(Int, SIMD3<Float>)] = [
            (0, palm - up * 0.04),
            (6, palm + up * 0.02 + across * 0.03 * side),
            (21, palm + up * 0.02 - across * 0.03 * side),
        ]
        for (j, p) in points {
            s.joints[j].columns.3 = SIMD4(p.x, p.y, p.z, 1)
            s.jointTracked[j] = true
        }
        return s
    }

    var fx: FxHandSkeleton {
        var s = FxHandSkeleton()
        s.origin_from_anchor = originFromAnchor.fx
        withUnsafeMutableBytes(of: &s.joints) { raw in
            let out = raw.bindMemory(to: FxMat4.self)
            for i in 0..<min(joints.count, out.count) { out[i] = joints[i].fx }
        }
        withUnsafeMutableBytes(of: &s.joint_tracked) { raw in
            for i in 0..<min(jointTracked.count, raw.count) { raw[i] = jointTracked[i] ? 1 : 0 }
        }
        s.tracked = tracked ? 1 : 0
        s.chirality = side.rawValue
        return s
    }
}

/// What one hand shows and did in the last frame (the core's decision).
public struct HandReport: Sendable, Equatable {
    public var tracked: Bool
    public var cursor: SIMD3<Float>?
    public var gap: Float
    public var target: Target?
    public var phase: HandPinchPhase
    public var owner: Bool
    public var outcome: PinchOutcome?
    /// The dock item the cursor is on.
    public var docked: Int?
}

public struct HandsState: Sendable, Equatable {
    public var left: HandReport
    public var right: HandReport
    public var status: HandTrackingStatus
    /// System pinches edit nothing while this holds.
    public var claimsIndirect: Bool
    /// Both hands hold the model.
    public var grabbing: Bool

    public var both: [HandReport] { [left, right] }
}

public enum Surface: UInt32, Sendable {
    case unknown = 0, table = 1, floor = 2, other = 3
}

public enum PlaneVerdict: Int32, Sendable {
    case table = 0, notHorizontal, notTable, tooSmall, wrongHeight
}

/// A snapshot of the core's state for the UI.
public struct CoreState: Sendable, Equatable {
    public var root: simd_float4x4
    public var anchorPosition: SIMD3<Float>
    public var yaw: Float
    public var cellSize: Float
    public var boxMin: SIMD3<Int32>
    public var boxMax: SIMD3<Int32>
    public var stage: Stage
    public var mode: EditMode
    public var undoCount: Int
    public var redoCount: Int
    public var cellCount: Int
    public var tableCount: Int
    public var activeSlot: UInt8
    public var locked: Bool
    public var stroking: Bool
    public var armed: Bool
    public var unsaved: Bool
    public var grabbing: Bool
    public var brushSize: Int
    public var mirror: Mirror
    /// The mirror plane along its axis, world cells.
    public var mirrorAt: Float
    /// Changed when a grab or a library model moved the placement.
    public var placementEpoch: UInt32
}

/// What a pinch would edit, in world cells.
public struct Target: Sendable, Equatable {
    public var cell: SIMD3<Int32>
    public var normal: SIMD3<Int32>
    public var write: SIMD3<Int32>
    public var ground: Bool
    public var inside: Bool
    /// The brush's cells, inclusive, clipped to the build box.
    public var brushMin: SIMD3<Int32>
    public var brushMax: SIMD3<Int32>
}

/// The placement record the shell keeps beside its world anchor's UUID.
public struct PlacementRecord: Codable, Sendable, Equatable {
    public var at: [Float]
    public var yaw: Float
    public var focus: [Float]
    public var cellSize: Float
}

/// A chunk that changed, copied out of Rust's buffers.
public struct ChunkUpdate: Sendable {
    public struct Part: Sendable, Equatable {
        public var slot: UInt32
        public var first: Int
        public var count: Int
    }

    public var object: UInt32
    public var key: SIMD3<Int32>
    public var removed: Bool
    public var positions: [SIMD3<Float>]
    public var normals: [SIMD3<Float>]
    public var colors: [SIMD3<Float>]
    public var indices: [UInt32]
    public var parts: [Part]

    public var id: String { "\(object):\(key.x),\(key.y),\(key.z)" }
}

extension simd_float4x4 {
    init(fx: FxMat4) {
        var m = fx.m
        self = withUnsafeBytes(of: &m) { raw in
            let f = raw.bindMemory(to: Float.self)
            return simd_float4x4(
                SIMD4(f[0], f[1], f[2], f[3]),
                SIMD4(f[4], f[5], f[6], f[7]),
                SIMD4(f[8], f[9], f[10], f[11]),
                SIMD4(f[12], f[13], f[14], f[15]))
        }
    }

    var fx: FxMat4 {
        let c = columns
        return FxMat4(m: (
            c.0.x, c.0.y, c.0.z, c.0.w,
            c.1.x, c.1.y, c.1.z, c.1.w,
            c.2.x, c.2.y, c.2.z, c.2.w,
            c.3.x, c.3.y, c.3.z, c.3.w))
    }
}

extension SIMD3 where Scalar == Float {
    var fx: FxVec3 { FxVec3(x: x, y: y, z: z) }
}

/// The Rust tabletop core. Use it from one actor (the main actor in the app).
public final class FroxelCore {
    private let handle: OpaquePointer

    /// Checks the ABI version and the struct layouts this module was
    /// compiled against, then opens a blank document.
    public init() throws {
        guard froxel_tt_abi_version() == FROXEL_TT_ABI_VERSION else {
            throw FroxelError(code: FX_ERR_VERSION, message: "libfroxel has ABI \(froxel_tt_abi_version()), the header \(FROXEL_TT_ABI_VERSION)")
        }
        let layouts: [(UInt32, Int)] = [
            (FX_SIZE_TARGET, MemoryLayout<FxTarget>.size),
            (FX_SIZE_VERTEX, MemoryLayout<FxVertex>.size),
            (FX_SIZE_PART, MemoryLayout<FxPart>.size),
            (FX_SIZE_CHUNK, MemoryLayout<FxChunk>.size),
            (FX_SIZE_STATE, MemoryLayout<FxState>.size),
            (FX_SIZE_PLACEMENT, MemoryLayout<FxPlacement>.size),
            (FX_SIZE_MAT4, MemoryLayout<FxMat4>.size),
            (FX_SIZE_VEC3, MemoryLayout<FxVec3>.size),
            (FX_SIZE_HAND_SKELETON, MemoryLayout<FxHandSkeleton>.size),
            (FX_SIZE_HAND_REPORT, MemoryLayout<FxHandReport>.size),
            (FX_SIZE_HANDS, MemoryLayout<FxHands>.size),
            (FX_SIZE_DOCK, MemoryLayout<FxDock>.size),
            (FX_SIZE_DOCK_ITEM, MemoryLayout<FxDockItem>.size),
        ]
        for (key, size) in layouts where froxel_tt_struct_size(key) != size {
            throw FroxelError(code: FX_ERR_VERSION, message: "struct \(key) is \(froxel_tt_struct_size(key)) bytes in Rust, \(size) in Swift")
        }
        guard let h = froxel_tt_new(FROXEL_TT_ABI_VERSION) else {
            throw FroxelError(code: FX_ERR_VERSION, message: "froxel_tt_new refused this ABI version")
        }
        handle = h
    }

    deinit {
        froxel_tt_free(handle)
    }

    private func lastError() -> String {
        var buffer = [CChar](repeating: 0, count: 512)
        _ = froxel_tt_last_error(handle, &buffer, buffer.count)
        return String(cString: buffer)
    }

    /// The call's result, or a thrown error for a negative code.
    @discardableResult
    private func check(_ code: Int32) throws -> Int32 {
        if code < 0 {
            throw FroxelError(code: code, message: lastError())
        }
        return code
    }

    // MARK: State

    public func state() throws -> CoreState {
        var s = FxState()
        try check(froxel_tt_state(handle, &s))
        return CoreState(
            root: simd_float4x4(fx: s.root),
            anchorPosition: SIMD3(s.at.0, s.at.1, s.at.2),
            yaw: s.yaw,
            cellSize: s.cell_size,
            boxMin: SIMD3(s.box_min.0, s.box_min.1, s.box_min.2),
            boxMax: SIMD3(s.box_max.0, s.box_max.1, s.box_max.2),
            stage: Stage(rawValue: s.stage) ?? .unplaced,
            mode: EditMode(rawValue: UInt32(s.mode)) ?? .add,
            undoCount: Int(s.undo_count),
            redoCount: Int(s.redo_count),
            cellCount: Int(s.cell_count),
            tableCount: Int(s.table_count),
            activeSlot: s.active_slot,
            locked: s.locked != 0,
            stroking: s.stroking != 0,
            armed: s.armed != 0,
            unsaved: s.unsaved != 0,
            grabbing: s.grabbing != 0,
            brushSize: Int(s.brush_size),
            mirror: Mirror(rawValue: UInt32(s.mirror)) ?? .off,
            mirrorAt: s.mirror_at,
            placementEpoch: s.placement_epoch)
    }

    // MARK: Placement

    public func setHead(_ roomFromHead: simd_float4x4) throws {
        var m = roomFromHead.fx
        try check(froxel_tt_set_head(handle, &m))
    }

    @discardableResult
    public func updatePlane(id: UInt64, roomFromPlane: simd_float4x4, width: Float, depth: Float, surface: Surface) throws -> PlaneVerdict {
        var m = roomFromPlane.fx
        let verdict = try check(froxel_tt_update_plane(handle, id, &m, width, depth, surface.rawValue))
        return PlaneVerdict(rawValue: verdict) ?? .notTable
    }

    public func removePlane(id: UInt64) throws {
        try check(froxel_tt_remove_plane(handle, id))
    }

    @discardableResult
    public func aimCandidate(origin: SIMD3<Float>, direction: SIMD3<Float>) throws -> Bool {
        try check(froxel_tt_aim_candidate(handle, origin.fx, direction.fx)) == 1
    }

    @discardableResult
    public func placeManually(head: simd_float4x4) throws -> Bool {
        var m = head.fx
        return try check(froxel_tt_place_manually(handle, &m)) == 1
    }

    @discardableResult
    public func turn(steps: Int32) throws -> Bool {
        try check(froxel_tt_turn(handle, steps)) == 1
    }

    @discardableResult
    public func setCellSize(_ metres: Float) throws -> Bool {
        try check(froxel_tt_set_cell_size(handle, metres)) == 1
    }

    @discardableResult
    public func confirm() throws -> Bool {
        try check(froxel_tt_confirm(handle)) == 1
    }

    public func unplace() throws {
        try check(froxel_tt_unplace(handle))
    }

    public func updateAnchor(_ roomFromAnchor: simd_float4x4?, tracked: Bool) throws {
        if var m = roomFromAnchor?.fx {
            try check(froxel_tt_update_anchor(handle, &m, tracked ? 1 : 0))
        } else {
            try check(froxel_tt_update_anchor(handle, nil, tracked ? 1 : 0))
        }
    }

    public func setTracking(_ tracked: Bool) throws {
        try check(froxel_tt_set_tracking(handle, tracked ? 1 : 0))
    }

    public func placement() throws -> PlacementRecord {
        var p = FxPlacement()
        try check(froxel_tt_placement(handle, &p))
        return PlacementRecord(at: [p.at.0, p.at.1, p.at.2], yaw: p.yaw, focus: [p.focus.0, p.focus.1, p.focus.2], cellSize: p.cell_size)
    }

    /// Where to create the world anchor for the current placement.
    public func anchorPose() throws -> simd_float4x4 {
        var m = FxMat4()
        try check(froxel_tt_anchor_pose(handle, &m))
        return simd_float4x4(fx: m)
    }

    public func restorePlacement(_ r: PlacementRecord) throws {
        guard r.at.count == 3, r.focus.count == 3 else {
            throw FroxelError(code: FX_ERR_ARG, message: "placement record is malformed")
        }
        var p = FxPlacement(at: (r.at[0], r.at[1], r.at[2]), yaw: r.yaw, focus: (r.focus[0], r.focus[1], r.focus[2]), cell_size: r.cellSize)
        try check(froxel_tt_restore_placement(handle, &p))
    }

    // MARK: Editing

    public func setMode(_ mode: EditMode) throws {
        try check(froxel_tt_set_mode(handle, mode.rawValue))
    }

    public func setSlot(_ slot: UInt8) throws {
        try check(froxel_tt_set_slot(handle, UInt32(slot)))
    }

    public func setLocked(_ locked: Bool) throws {
        try check(froxel_tt_set_locked(handle, locked ? 1 : 0))
    }

    public func preview(origin: SIMD3<Float>, direction: SIMD3<Float>) throws -> Target? {
        var t = FxTarget()
        guard try check(froxel_tt_preview(handle, origin.fx, direction.fx, &t)) == 1 else { return nil }
        return Self.target(t)
    }

    private static func target(_ t: FxTarget) -> Target {
        Target(
            cell: SIMD3(t.cell.0, t.cell.1, t.cell.2),
            normal: SIMD3(t.normal.0, t.normal.1, t.normal.2),
            write: SIMD3(t.write.0, t.write.1, t.write.2),
            ground: t.ground != 0,
            inside: t.inside != 0,
            brushMin: SIMD3(t.brush_min.0, t.brush_min.1, t.brush_min.2),
            brushMax: SIMD3(t.brush_max.0, t.brush_max.1, t.brush_max.2))
    }

    // MARK: Brush, mirror and dock

    @discardableResult
    public func setBrushSize(_ size: Int) throws -> Bool {
        try check(froxel_tt_set_brush_size(handle, Int32(clamping: size))) == 1
    }

    @discardableResult
    public func setMirror(_ mirror: Mirror) throws -> Bool {
        try check(froxel_tt_set_mirror(handle, mirror.rawValue)) == 1
    }

    /// The palette beside a hand, or nil when no hand carries it.
    public func dock() throws -> DockState? {
        var d = FxDock()
        try check(froxel_tt_dock(handle, &d))
        guard d.shown != 0 else { return nil }
        let count = Int(min(d.count, UInt32(FX_DOCK_ITEMS)))
        let items: [DockItem] = withUnsafeBytes(of: &d.items) { raw in
            let all = raw.bindMemory(to: FxDockItem.self)
            return (0..<count).map { i in
                let it = all[i]
                return DockItem(
                    centre: SIMD3(it.centre.0, it.centre.1, it.centre.2),
                    rgba: SIMD4(it.rgba.0, it.rgba.1, it.rgba.2, it.rgba.3),
                    kind: DockKind(rawValue: it.kind) ?? .swatch,
                    slot: it.slot,
                    active: it.active != 0,
                    hovered: it.hovered != 0,
                    disabled: it.disabled != 0)
            }
        }
        return DockState(
            frame: simd_float4x4(fx: d.frame),
            items: items,
            hand: HandSide(rawValue: d.hand) ?? .left,
            itemRadius: Float(d.item_radius_mm) / 1000)
    }

    // MARK: Library

    /// The bundled models (no document needed).
    public static func library() -> [LibraryEntry] {
        (0..<Int(froxel_tt_library_count())).compactMap { i in
            var name = [CChar](repeating: 0, count: 128)
            var category = [CChar](repeating: 0, count: 64)
            let code = froxel_tt_library_entry(UInt32(i), &name, name.count, &category, category.count)
            guard code >= 0 else { return nil }
            return LibraryEntry(index: i, name: String(cString: name), category: String(cString: category), parametric: code == 1)
        }
    }

    /// Open library model `index` as an unsaved copy. Without `discard`,
    /// unsaved changes refuse it with `FX_ERR_STATE`.
    public func openLibrary(_ index: Int, discard: Bool) throws {
        try check(froxel_tt_open_library(handle, UInt32(index), discard ? 1 : 0))
    }

    // MARK: Hands

    public func setHandTracking(_ status: HandTrackingStatus) throws {
        try check(froxel_tt_set_hand_tracking(handle, status.rawValue))
    }

    /// One frame of hand tracking: at most one skeleton per hand, `time` on
    /// the clock of `pinch` (`CACurrentMediaTime`).
    @discardableResult
    public func handFrame(time: Double, hands: [HandSkeletonInput]) throws -> HandsState {
        let skeletons = hands.map(\.fx)
        var out = FxHands()
        _ = try skeletons.withUnsafeBufferPointer { buffer in
            try check(froxel_tt_hand_frame(handle, time, buffer.baseAddress, UInt32(buffer.count), &out))
        }
        return Self.hands(out)
    }

    public func hands() throws -> HandsState {
        var out = FxHands()
        try check(froxel_tt_hands(handle, &out))
        return Self.hands(out)
    }

    private static func hands(_ h: FxHands) -> HandsState {
        func report(_ r: FxHandReport) -> HandReport {
            HandReport(
                tracked: r.tracked != 0,
                cursor: r.has_cursor != 0 ? SIMD3(r.cursor.0, r.cursor.1, r.cursor.2) : nil,
                gap: r.gap,
                target: r.has_target != 0 ? target(r.target) : nil,
                phase: HandPinchPhase(rawValue: r.phase) ?? .open,
                owner: r.owner != 0,
                outcome: r.has_outcome != 0 ? PinchOutcome(rawValue: r.outcome) : nil,
                docked: r.docked != 0 ? Int(r.docked) - 1 : nil)
        }
        return HandsState(
            left: report(h.hand.0),
            right: report(h.hand.1),
            status: HandTrackingStatus(rawValue: h.status) ?? .off,
            claimsIndirect: h.claims_indirect != 0,
            grabbing: h.grabbing != 0)
    }

    @discardableResult
    public func pinch(_ phase: PinchPhase, hand: UInt32, time: Double, origin: SIMD3<Float>, direction: SIMD3<Float>, speed: Float = 0) throws -> PinchOutcome {
        let code = try check(froxel_tt_pinch(handle, phase.rawValue, hand, time, origin.fx, direction.fx, speed))
        return PinchOutcome(rawValue: code) ?? .ignored
    }

    /// A SwiftUI spatial event: the core gives its id a hand, turns an id
    /// first seen at its end into a tap, and aims the candidate while placing.
    @discardableResult
    public func spatialPinch(id: AnyHashable, _ phase: PinchPhase, time: Double, origin: SIMD3<Float>, direction: SIMD3<Float>) throws -> PinchOutcome {
        let key = UInt64(bitPattern: Int64(id.hashValue))
        let code = try check(froxel_tt_spatial_pinch(handle, key, phase.rawValue, time, origin.fx, direction.fx))
        return PinchOutcome(rawValue: code) ?? .ignored
    }

    // MARK: Texts (the catalogs in locales/, chosen by setLanguage)

    /// Show the core's texts in the first of `preferred` that has a catalog.
    public static func setLanguage(_ preferred: [String]) {
        for locale in preferred where locale.withCString({ froxel_tt_set_language($0) }) == 1 {
            return
        }
        _ = froxel_tt_set_language("en")
    }

    private static func text(_ read: (UnsafeMutablePointer<CChar>, Int) -> Int32) -> String {
        var buffer = [CChar](repeating: 0, count: 512)
        guard read(&buffer, buffer.count) >= 0 else { return "" }
        return String(cString: buffer)
    }

    /// The status line for a pinch outcome, or nil for none.
    public func outcomeText(_ outcome: PinchOutcome) -> String? {
        let line = Self.text { froxel_tt_outcome_text(handle, outcome.rawValue, $0, $1) }
        return line.isEmpty ? nil : line
    }

    /// What the hands toggle says for `status`.
    public static func handsNote(_ status: HandTrackingStatus) -> String {
        text { froxel_tt_hands_note(status.rawValue, $0, $1) }
    }

    /// A shell text (the core's list, src/tabletop/shell.rs) in the language
    /// shown, `{0}` filled with `arg`. A text the list lacks shows in English
    /// and fails `tests/tabletop_shell.rs`.
    public static func text(_ english: String, _ arg: String = "") -> String {
        let shown = english.withCString { cEnglish in
            arg.withCString { cArg in text { froxel_tt_text(cEnglish, cArg, $0, $1) } }
        }
        return shown.isEmpty ? english.replacingOccurrences(of: "{0}", with: arg) : shown
    }

    /// The status line after saving (`opened` false) or opening `name`.
    public static func fileText(opened: Bool, name: String) -> String {
        name.withCString { cName in
            text { froxel_tt_file_text(opened ? FX_FILE_OPENED : FX_FILE_SAVED, cName, $0, $1) }
        }
    }

    @discardableResult
    public func undo() throws -> Bool { try check(froxel_tt_undo(handle)) == 1 }

    @discardableResult
    public func redo() throws -> Bool { try check(froxel_tt_redo(handle)) == 1 }

    /// The 256 palette entries as RGBA bytes.
    public func palette() throws -> [SIMD4<UInt8>] {
        var bytes = [UInt8](repeating: 0, count: 1024)
        try check(froxel_tt_palette(handle, &bytes, bytes.count))
        return (0..<256).map { SIMD4(bytes[$0 * 4], bytes[$0 * 4 + 1], bytes[$0 * 4 + 2], bytes[$0 * 4 + 3]) }
    }

    // MARK: Files and recovery

    public func newDocument() throws { try check(froxel_tt_new_document(handle)) }

    public func open(_ url: URL) throws {
        _ = try url.withUnsafeFileSystemRepresentation { path in
            try check(froxel_tt_open(handle, path))
        }
    }

    public func save(_ url: URL) throws {
        _ = try url.withUnsafeFileSystemRepresentation { path in
            try check(froxel_tt_save(handle, path))
        }
    }

    /// Save into `folder` without replacing another file; returns the file.
    @discardableResult
    public func save(in folder: URL) throws -> URL {
        try writeInto(folder) { froxel_tt_save_in(handle, $0, $1, $2) }
    }

    /// Export USDZ into `folder` under a free name; returns the file.
    @discardableResult
    public func exportUSDZ(in folder: URL) throws -> URL {
        try writeInto(folder) { froxel_tt_export_usdz_in(handle, $0, $1, $2) }
    }

    private func writeInto(_ folder: URL, _ call: (UnsafePointer<CChar>, UnsafeMutablePointer<CChar>, Int) -> Int32) throws -> URL {
        var out = [CChar](repeating: 0, count: 4096)
        let capacity = out.count
        _ = try folder.withUnsafeFileSystemRepresentation { dir in
            guard let dir else { throw FroxelError(code: FX_ERR_NULL, message: "folder has no path") }
            return try out.withUnsafeMutableBufferPointer { buffer in
                try check(call(dir, buffer.baseAddress!, capacity))
            }
        }
        return URL(fileURLWithPath: String(cString: out))
    }

    /// Keep recovery copies in `folder`; returns how many copies an earlier
    /// run left to offer.
    public func startRecovery(in folder: URL) throws -> Int {
        try folder.withUnsafeFileSystemRepresentation { path in
            Int(try check(froxel_tt_start_recovery(handle, path)))
        }
    }

    public func recover(index: Int) throws { try check(froxel_tt_recover(handle, UInt32(index))) }
    public func keepRecovery() throws { try check(froxel_tt_keep_recovery(handle)) }
    public func tick() throws { try check(froxel_tt_tick(handle)) }
    public func flush() throws { try check(froxel_tt_flush(handle)) }

    // MARK: Meshes

    /// The chunks that changed since the last call, copied into Swift.
    public func syncMeshes() throws -> [ChunkUpdate] {
        let count = try check(froxel_tt_sync_meshes(handle))
        var out: [ChunkUpdate] = []
        out.reserveCapacity(Int(count))
        for i in 0..<UInt32(count) {
            var c = FxChunk()
            try check(froxel_tt_chunk(handle, i, &c))
            let vertices = c.vertices.map { UnsafeBufferPointer(start: $0, count: Int(c.vertex_count)) } ?? UnsafeBufferPointer(start: nil, count: 0)
            let indices = c.indices.map { Array(UnsafeBufferPointer(start: $0, count: Int(c.index_count))) } ?? []
            let parts = c.parts.map { Array(UnsafeBufferPointer(start: $0, count: Int(c.part_count))) } ?? []
            out.append(ChunkUpdate(
                object: c.object,
                key: SIMD3(c.key.0, c.key.1, c.key.2),
                removed: c.removed != 0,
                positions: vertices.map { SIMD3($0.position.0, $0.position.1, $0.position.2) },
                normals: vertices.map { SIMD3($0.normal.0, $0.normal.1, $0.normal.2) },
                colors: vertices.map { SIMD3($0.color.0, $0.color.1, $0.color.2) },
                indices: indices,
                parts: parts.map { ChunkUpdate.Part(slot: $0.slot, first: Int($0.first), count: Int($0.count)) }))
        }
        return out
    }

    public func resetMeshes() throws { try check(froxel_tt_reset_meshes(handle)) }
}
