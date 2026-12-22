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
    /// The bundled models (the editor library's starters), read after the
    /// language is set so their categories are translated.
    public let library: [LibraryEntry]
    enum Replacement {
        case blank
        case file(URL)
        case library(LibraryEntry)
    }
    var pendingReplacement: Replacement?
    /// The library model on the table, marked in the list.
    public private(set) var opened: LibraryEntry?
    /// Counts the models put on the table. The window follows it and opens
    /// the immersive space: outside it a new model is nowhere to be seen.
    private(set) var shown = 0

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
    @ObservationIgnored private var anchorID: UUID?
    @ObservationIgnored private var restoring: (UUID, PlacementRecord)?
    @ObservationIgnored private var ticker: Task<Void, Never>?
    /// ARKit's start (with its permission question) is over.
    @ObservationIgnored private var arkitReady = false
    /// The placement epoch the world anchor was made for.
    @ObservationIgnored private var anchoredEpoch: UInt32 = 0

    private static let anchorKey = "tabletop.anchor"
    private static let placementKey = "tabletop.placement"
    static let handsKey = "tabletop.hands"

    public init() {
        // The core's status lines in the person's language (locales/).
        FroxelCore.setLanguage(Locale.preferredLanguages)
        library = FroxelCore.library()
        do {
            core = try FroxelCore()
        } catch {
            core = nil
            status = L("The Froxel core did not start: {0}", "\(error)")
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
            // Not before world tracking runs: with the space closed (a model
            // picked there moves the placement too) the new anchor would
            // not be made and the table never found again. The next refresh,
            // within a second, sees the difference still.
            if next.placementEpoch != anchoredEpoch, trackedHead != nil {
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
            // Its first report can come before its id is known here and be
            // dropped; the anchor was just made where the table is.
            if state?.stage == .lost { run { try $0.setTracking(true) } }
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
        arkitReady = true
        // A table without a world anchor (the simulator makes none, and a
        // device can refuse one) has nothing to be found by: it is where it
        // was as soon as the head is tracked. One with an anchor waits for
        // its report.
        for _ in 0..<50 where immersiveOpen && state?.stage == .lost && anchorID == nil {
            if trackedHead != nil {
                run { try $0.setTracking(true) }
                return
            }
            try? await Task.sleep(for: .milliseconds(100))
        }
    }

    /// The immersive space for a model did not open.
    func immersiveRefused() { status = L("The table did not open. Try again.") }

    /// Put the base in front of the person when a model came before any
    /// placement, so the model shows at once and takes edits; "Place again"
    /// moves it. A placement from an earlier launch gets a moment to return,
    /// and one the person has begun stays theirs.
    func placeForModel() async {
        // The space reports itself open a moment after the system says so;
        // ARKit then waits for the person's answer, however long it takes.
        var closed = 0
        while !arkitReady {
            closed = immersiveOpen ? 0 : closed + 1
            guard closed < 50 else { return }
            try? await Task.sleep(for: .milliseconds(100))
        }
        for _ in 0..<20 {
            guard immersiveOpen, state?.stage == .unplaced else { return }
            if restoring == nil, trackedHead != nil { break }
            try? await Task.sleep(for: .milliseconds(100))
        }
        guard immersiveOpen, state?.stage == .unplaced else { return }
        if let (old, _) = restoring {
            restoring = nil
            await arkit.removeAnchor(old)
        }
        // Handing the core a head moved right, ahead and up puts the base
        // beside the window, 0.8 m ahead and 0.35 m below the eyes. Nearer,
        // a tall model hides the window's list and a low one is under the
        // view of a person looking at the window.
        if var head = trackedHead {
            let right = simd_normalize(SIMD3(head.columns.0.x, 0, head.columns.0.z))
            let ahead = SIMD3(right.z, 0, -right.x)
            head.columns.3 += SIMD4(right * 0.4 + ahead * 0.3 + SIMD3(0, 0.1, 0), 0)
            placeInFront(head: head)
        } else {
            placeInFront()
        }
        confirm()
        // Again on the placed base, where its cells are fitted to it.
        if let opened, state?.unsaved == false { openLibrary(opened) }
    }

    func immersiveDisappeared() {
        immersiveOpen = false
        arkitReady = false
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
                trace("anchor known=\(id == self.anchorID) tracked=\(tracked)")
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
        FroxelCore.handsNote(handStatus)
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
                for event in [PinchOutcome.outside, .blocked, .grabbed] where events.contains(event) {
                    if let line = core.outcomeText(event) { status = line }
                }
                if events.contains(.moved) || events.contains(.picked) { status = "" }
                if events.contains(.cancelled), !next.grabbing, state?.grabbing == true { status = L("The move was cancelled.") }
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
    /// The core numbers the ids, makes a tap of an id first seen at its
    /// end, and aims the candidate while placing.
    func pinch(id: AnyHashable, phase: PinchPhase, origin: SIMD3<Float>, direction: SIMD3<Float>) {
        trace("pinch \(phase) id=\(id) origin=\(origin) dir=\(direction) stage=\(String(describing: state?.stage))")
        guard core != nil, state != nil else { return }
        run { core in
            let outcome = try core.spatialPinch(id: id, phase, time: CACurrentMediaTime(), origin: origin, direction: direction)
            trace("outcome \(outcome) cells=\(String(describing: try? core.state().cellCount))")
            if outcome != .grabbed || self.state?.grabbing != true {
                if let line = core.outcomeText(outcome) { status = line }
            }
            switch outcome {
            case .armed, .edited:
                renderer.showTarget(try core.preview(origin: origin, direction: direction), mode: state?.mode ?? .add)
            case .moved:
                status = ""
                renderer.showTarget(nil, mode: .add)
            default:
                // Blocked, outside, a second hand, or hands active (the same
                // pinch reaches the core from the hand skeleton).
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
            opened = nil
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
            status = FroxelCore.fileText(opened: false, name: url.lastPathComponent)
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
            status = L("Exported {0}.", url.lastPathComponent)
        }
        return written
    }

    /// Put library model `entry` on the table as a copy. With unsaved
    /// changes the window asks first (`pendingReplacement`).
    public func openLibrary(_ entry: LibraryEntry, discard: Bool = false) {
        guard let core else { return }
        trace("library \(entry.name) discard=\(discard)")
        do {
            if entry.parametric { status = L("Building {0}…", entry.name) }
            try core.openLibrary(entry.index, discard: discard)
            renderer.removeAll()
            exported = nil
            try core.resetMeshes()
            pendingReplacement = nil
            opened = entry
            shown += 1
            status = L("Opened a copy of {0}. Pinch with both hands to move, turn or scale it.", entry.name)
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
            opened = nil
            shown += 1
            status = FroxelCore.fileText(opened: true, name: url.lastPathComponent)
        }
    }

    public func recover() {
        run { core in
            try core.recover(index: 0)
            status = L("Recovered unsaved work.")
            shown += 1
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
