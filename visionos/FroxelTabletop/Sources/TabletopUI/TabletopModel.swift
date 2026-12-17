#if os(visionOS)
import Foundation
import FroxelRuntime
import Observation
import QuartzCore
import RealityKit
import simd

/// The shell's glue: it forwards ARKit numbers and pinch rays to the Rust
/// core, and the core's chunk meshes and state to RealityKit and SwiftUI.
/// It keeps no document: when the core cannot start, the app shows the
/// error and edits nothing.
@MainActor
@Observable
public final class TabletopModel {
    public private(set) var state: CoreState?
    public private(set) var palette: [SIMD4<UInt8>] = []
    public private(set) var status = ""
    public private(set) var offeredRecovery = 0
    public private(set) var worldSensingDenied = false
    public private(set) var immersiveOpen = false
    /// The person's choice to build with bare hands (kept across launches).
    public private(set) var handsWanted = UserDefaults.standard.bool(forKey: TabletopModel.handsKey)
    public private(set) var handStatus: HandTrackingStatus = .off
    /// The bundled models (the editor library's starters).
    public let library = FroxelCore.library()
    enum Replacement {
        case blank
        case file(URL)
        case library(LibraryEntry)
    }
    var pendingReplacement: Replacement?

    func replace(_ action: Replacement, discard: Bool = false) {
        guard discard || state?.unsaved == false else {
            pendingReplacement = action
            return
        }
        switch action {
        case .blank: newDocument()
        case .file(let url): open(url)
        case .library(let entry): openLibrary(entry, discard: discard)
        }
    }

    /// The last USDZ written, for the share link.
    public private(set) var exported: URL?

    @ObservationIgnored let renderer = ChunkRenderer()
    /// The last hand frame the core reported.
    @ObservationIgnored private(set) var handsState: HandsState?
    @ObservationIgnored var frameSubscription: EventSubscription?
    /// Synthetic joints are being fed (the simulator self-test): real
    /// polling stays off meanwhile.
    @ObservationIgnored var syntheticHands = false
    @ObservationIgnored private let core: FroxelCore?
    @ObservationIgnored private let arkit = ARKitAdapter()
    @ObservationIgnored private var hands: [AnyHashable: UInt32] = [:]
    @ObservationIgnored private var nextHand: UInt32 = 1
    @ObservationIgnored private var anchorID: UUID?
    @ObservationIgnored private var restoring: (UUID, PlacementRecord)?
    @ObservationIgnored private var ticker: Task<Void, Never>?
    /// The placement epoch the world anchor was made for.
    @ObservationIgnored private var anchoredEpoch: UInt32 = 0

    private static let anchorKey = "tabletop.anchor"
    private static let placementKey = "tabletop.placement"
    static let handsKey = "tabletop.hands"

    public init() {
        do {
            core = try FroxelCore()
        } catch {
            core = nil
            status = "The Froxel core did not start: \(error)"
            return
        }
        run { core in
            self.palette = try core.palette()
            let folder = try Self.supportFolder().appendingPathComponent("Recovery", isDirectory: true)
            self.offeredRecovery = try core.startRecovery(in: folder)
        }
        if let raw = UserDefaults.standard.string(forKey: Self.anchorKey),
           let id = UUID(uuidString: raw),
           let data = UserDefaults.standard.data(forKey: Self.placementKey),
           let record = try? JSONDecoder().decode(PlacementRecord.self, from: data) {
            restoring = (id, record)
        }
        arkit.onEvent = { [weak self] event in self?.arkitEvent(event) }
        ticker = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(1))
                self?.run { try $0.tick() }
            }
        }
    }

    public var available: Bool { core != nil }

    /// The device pose from ARKit world tracking, when it runs.
    var trackedHead: simd_float4x4? { arkit.head() }

    /// Run a core call, show its error, and refresh what the views show.
    private func run(_ body: (FroxelCore) throws -> Void) {
        guard let core else { return }
        do {
            try body(core)
        } catch {
            status = "\(error)"
            trace("error \(error)")
        }
        refresh()
    }

    private func refresh() {
        guard let core else { return }
        do {
            let next = try core.state()
            state = next
            renderer.update(state: next)
            renderer.apply(try core.syncMeshes())
            if next.placementEpoch != anchoredEpoch {
                anchoredEpoch = next.placementEpoch
                // A grab or a library model moved the placement: the world
                // anchor follows (only once placed; a candidate has none).
                if next.stage == .placed || next.stage == .lost { reanchor() }
            }
        } catch {
            status = "\(error)"
        }
    }

    /// Move the world anchor to the core's placement and keep the record.
    /// The old anchor stops reporting at once, so its stale pose never
    /// reaches the core.
    private func reanchor() {
        guard let core else { return }
        let old = anchorID
        anchorID = nil
        trace("reanchor epoch=\(anchoredEpoch)")
        Task {
            if let old { await arkit.removeAnchor(old) }
            guard let record = try? core.placement(), let pose = try? core.anchorPose() else { return }
            anchorID = await arkit.addAnchor(at: pose)
            Self.keepRecord(anchorID, record)
        }
    }

    private static func keepRecord(_ id: UUID?, _ record: PlacementRecord) {
        guard let id, let data = try? JSONEncoder().encode(record) else { return }
        UserDefaults.standard.set(id.uuidString, forKey: anchorKey)
        UserDefaults.standard.set(data, forKey: placementKey)
    }

    // MARK: Immersive space and ARKit

    func immersiveAppeared() async {
        immersiveOpen = true
        refresh()
        if handsWanted {
            // Asks once; the answer decides whether start adds the provider.
            await arkit.setHands(true)
        }
        await arkit.start(planes: state?.stage != .placed)
    }

    func immersiveDisappeared() {
        immersiveOpen = false
        arkit.stop()
        renderer.showHands(nil, mode: .add)
        run { core in
            try core.setTracking(false)
            try core.flush()
        }
    }

    /// The scene went to the background (or came back).
    public func scene(active: Bool) {
        run { core in
            if !active {
                try core.setTracking(false)
                try core.flush()
            }
        }
    }

    private func arkitEvent(_ event: ARKitAdapter.Event) {
        run { core in
            if let head = self.arkit.head() {
                try core.setHead(head)
            }
            switch event {
            case let .plane(id, frame, width, height, surface):
                try core.updatePlane(id: id, roomFromPlane: frame, width: width, depth: height, surface: surface)
            case let .planeRemoved(id):
                try core.removePlane(id: id)
            case let .anchor(id, pose, tracked):
                if let restoring = self.restoring, restoring.0 == id {
                    try core.restorePlacement(restoring.1)
                    self.anchorID = id
                    self.restoring = nil
                }
                if id == self.anchorID {
                    try core.updateAnchor(pose, tracked: tracked)
                }
            case let .anchorRemoved(id):
                if id == self.anchorID {
                    try core.setTracking(false)
                }
            case let .tracking(running):
                try core.setTracking(running)
            case .worldSensingDenied:
                self.worldSensingDenied = true
            case let .hands(status):
                self.handStatus = status
                try core.setHandTracking(status)
                if status == .denied || status == .unsupported {
                    self.handsWanted = false
                    UserDefaults.standard.set(false, forKey: Self.handsKey)
                }
                if status != .running {
                    self.handsState = nil
                    self.renderer.showHands(nil, mode: .add)
                }
                trace("hands \(status)")
            }
        }
    }

    // MARK: Hands

    /// Turn building with bare hands on or off. On asks for hand tracking;
    /// denied or unsupported leaves the system's pinches editing as before.
    public func setHandsWanted(_ on: Bool) {
        handsWanted = on
        UserDefaults.standard.set(on, forKey: Self.handsKey)
        Task { await arkit.setHands(on) }
    }

    /// What the hands toggle says under it.
    public var handsNote: String {
        switch handStatus {
        case .off: return "Pinch with your eyes and fingers, or turn on hands to touch the cells you build."
        case .requesting: return "Waiting for permission to follow your hands."
        case .running: return "Point with an index fingertip; pinch thumb and index to build. Pinches you look at are not used."
        case .denied: return "Hand tracking is off for Froxel (Settings, Privacy & Security). Pinch with your eyes and fingers instead."
        case .unsupported: return "Hand tracking is not available here. Pinch with your eyes and fingers instead."
        case .stopped: return "Hand tracking paused. It resumes in the table space."
        }
    }

    /// The core's hand tracking state without ARKit (the simulator
    /// self-test's synthetic joints); `handStatus` keeps the real one.
    func setSyntheticHandTracking(_ status: HandTrackingStatus) throws {
        try core?.setHandTracking(status)
        refresh()
    }

    /// Once per rendered frame: the head and both hands into the core.
    func frameTick() {
        guard handStatus == .running, !syntheticHands, core != nil else { return }
        let hands = arkit.latestHands()
        applyHandFrame(time: CACurrentMediaTime(), head: arkit.head(), hands: hands)
    }

    func currentDock() -> DockState? { try? core?.dock() }

    /// One hand frame through the core, real or synthetic: it decides the
    /// cursors, targets and edits; this draws them.
    @discardableResult
    func applyHandFrame(time: Double, head: simd_float4x4?, hands: [HandSkeletonInput]) -> HandsState? {
        guard let core else { return nil }
        do {
            if let head { try core.setHead(head) }
            let next = try core.handFrame(time: time, hands: hands)
            handsState = next
            renderer.showHands(next, mode: state?.mode ?? .add)
            renderer.showDock(try core.dock())
            let events = next.both.compactMap(\.outcome)
            if !events.isEmpty {
                trace("hand-events \(events) cells=\(state?.cellCount ?? 0)")
                if events.contains(.outside) { status = "Outside the build area." }
                if events.contains(.blocked), state?.stage == .lost { status = "Hold still, finding your table." }
                if events.contains(.grabbed) { status = "Move, turn or scale with both hands." }
                if events.contains(.moved) || events.contains(.picked) { status = "" }
                if events.contains(.cancelled), !next.grabbing, state?.grabbing == true { status = "The move was cancelled." }
                refresh()
            } else if next.grabbing {
                // The model follows the hands every frame.
                refresh()
            }
            return next
        } catch {
            status = "\(error)"
            return nil
        }
    }

    // MARK: Placement

    /// The base in front of the person: the simulator's placement, and the
    /// fallback when world sensing is denied.
    public func placeInFront(head given: simd_float4x4? = nil) {
        // Without world tracking the head is taken at standing eye height
        // over the space's origin, looking ahead.
        let head = given ?? arkit.head() ?? simd_float4x4(
            SIMD4(1, 0, 0, 0), SIMD4(0, 1, 0, 0), SIMD4(0, 0, 1, 0), SIMD4(0, 1.5, 0, 1))
        run { try $0.placeManually(head: head) }
    }

    public func turn(_ steps: Int32) {
        trace("turn \(steps)")
        run { try $0.turn(steps: steps) }
    }
    public func setCellSize(_ metres: Float) {
        trace("setCellSize \(metres)")
        run { try $0.setCellSize(metres) }
    }

    public func confirm() {
        guard let core, (try? core.confirm()) == true else {
            refresh()
            return
        }
        refresh()
        Task {
            guard let record = try? core.placement(), let pose = try? core.anchorPose() else { return }
            if let old = anchorID { await arkit.removeAnchor(old) }
            anchorID = await arkit.addAnchor(at: pose)
            Self.keepRecord(anchorID, record)
            await arkit.stopPlanes()
        }
    }

    /// Place again (the table moved). The document is not touched.
    public func replace() {
        run { try $0.unplace() }
        Task { await arkit.start(planes: true) }
    }

    // MARK: Editing

    public func setMode(_ mode: EditMode) {
        trace("setMode \(mode)")
        run { try $0.setMode(mode) }
    }
    public func setSlot(_ slot: UInt8) {
        trace("setSlot \(slot)")
        run { try $0.setSlot(slot) }
    }
    public func setLocked(_ locked: Bool) { run { try $0.setLocked(locked) } }
    public func setBrushSize(_ size: Int) {
        trace("setBrushSize \(size)")
        run { try $0.setBrushSize(size) }
    }
    public func setMirror(_ mirror: Mirror) {
        trace("setMirror \(mirror)")
        run { try $0.setMirror(mirror) }
    }
    public func undo() { run { try $0.undo() } }
    public func redo() { run { try $0.redo() } }

    /// One spatial event on an entity, already in scene (room) metres.
    /// Spatial events have no begin phase: the first sight of an id begins
    /// a pinch, and an id first seen at its end is a begin and an end.
    func pinch(id: AnyHashable, phase: PinchPhase, origin: SIMD3<Float>, direction: SIMD3<Float>) {
        trace("pinch \(phase) id=\(id) origin=\(origin) dir=\(direction) stage=\(String(describing: state?.stage))")
        guard core != nil, let stage = state?.stage else { return }
        let hand: UInt32
        var phase = phase
        if let known = hands[id] {
            hand = known
        } else {
            if phase == .cancel { return }
            hand = nextHand
            nextHand &+= 1
            hands[id] = hand
            if phase == .end {
                pinch(id: id, phase: .begin, origin: origin, direction: direction)
                hands[id] = hand
            } else {
                phase = .begin
            }
        }
        if phase == .end || phase == .cancel {
            hands[id] = nil
        }
        if stage == .unplaced || stage == .candidate {
            // Placing: a pinch on a table or on the base moves the candidate.
            if phase == .begin || phase == .move {
                run { try $0.aimCandidate(origin: origin, direction: direction) }
            }
            return
        }
        run { core in
            let outcome = try core.pinch(phase, hand: hand, time: CACurrentMediaTime(), origin: origin, direction: direction)
            trace("outcome \(outcome) cells=\(String(describing: try? core.state().cellCount))")
            switch outcome {
            case .armed, .edited:
                renderer.showTarget(try core.preview(origin: origin, direction: direction), mode: state?.mode ?? .add)
            case .blocked:
                renderer.showTarget(nil, mode: .add)
                if self.state?.stage == .lost { status = "Hold still, finding your table." }
            case .outside:
                status = "Outside the build area."
                renderer.showTarget(nil, mode: .add)
            case .secondHand:
                status = "Two hands: the stroke was cancelled."
                renderer.showTarget(nil, mode: .add)
            case .handsActive:
                // The same pinch reaches the core from the hand skeleton.
                renderer.showTarget(nil, mode: .add)
            case .grabbed:
                // Two pinches hold the model: no edit target.
                if phase == .begin { status = "Move, turn or scale with both hands." }
                renderer.showTarget(nil, mode: .add)
            case .moved:
                status = ""
                renderer.showTarget(nil, mode: .add)
            default:
                renderer.showTarget(nil, mode: .add)
            }
        }
    }

    // MARK: Files

    /// Like `open`: the old document's chunks are not reported as removed,
    /// so the renderer drops them and the core sends every mesh again.
    public func newDocument() {
        run { core in
            try core.newDocument()
            status = ""
            renderer.removeAll()
            exported = nil
            try core.resetMeshes()
        }
    }

    /// Save to Documents: the document's own file when it lives there,
    /// otherwise a new name; the core never replaces another file.
    @discardableResult
    public func save() -> URL? {
        var saved: URL?
        run { core in
            let url = try core.save(in: Self.documentsFolder())
            saved = url
            status = "Saved \(url.lastPathComponent)."
        }
        trace("save \(saved?.lastPathComponent ?? "failed")")
        return saved
    }

    /// The model as USDZ in Documents, under a free name.
    @discardableResult
    public func exportUSDZ() -> URL? {
        var written: URL?
        run { core in
            let url = try core.exportUSDZ(in: Self.documentsFolder())
            written = url
            exported = url
            status = "Exported \(url.lastPathComponent)."
        }
        return written
    }

    /// Put library model `entry` on the table as an unsaved copy. With
    /// unsaved changes the window asks first (`pendingReplacement`).
    public func openLibrary(_ entry: LibraryEntry, discard: Bool = false) {
        guard let core else { return }
        trace("library \(entry.name) discard=\(discard)")
        do {
            if entry.parametric { status = "Building \(entry.name)…" }
            try core.openLibrary(entry.index, discard: discard)
            renderer.removeAll()
            exported = nil
            try core.resetMeshes()
            pendingReplacement = nil
            status = "Opened a copy of \(entry.name). Pinch with both hands to move, turn or scale it."
        } catch let error as FroxelError where error.refusedInState {
            pendingReplacement = .library(entry)
        } catch {
            status = "\(error)"
        }
        refresh()
    }

    public func open(_ url: URL) {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        run { core in
            try core.open(url)
            renderer.removeAll()
            exported = nil
            try core.resetMeshes()
            status = "Opened \(url.lastPathComponent)."
        }
    }

    public func recover() {
        run { core in
            try core.recover(index: 0)
            status = "Recovered unsaved work."
            renderer.removeAll()
            exported = nil
            try core.resetMeshes()
        }
        offeredRecovery = 0
    }

    public func keepRecoveryForLater() {
        run { try $0.keepRecovery() }
        offeredRecovery = 0
    }

    static func documentsFolder() throws -> URL {
        try FileManager.default.url(for: .documentDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
    }

    static func supportFolder() throws -> URL {
        try FileManager.default.url(for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
    }
}
#endif
