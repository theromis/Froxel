#if os(visionOS)
import ARKit
import Foundation
import FroxelRuntime
import QuartzCore
import simd

/// The ARKit providers the tabletop needs, reduced to numbers for the Rust
/// core: the head pose, plane extent frames, the world anchor's transform
/// and tracking, provider state, and (when the person turns it on) raw hand
/// skeletons. It decides nothing: which planes are tables, where the model
/// goes, when editing freezes, and what a hand points at or pinches are the
/// core's.
///
/// One `ARKitSession` runs every provider, hand tracking included, so the
/// app never has two sessions competing for world tracking or asking for
/// permission twice. (The ARKit C API has the same providers, but no public
/// bridge from these Swift providers to its handles: polling hands from Rust
/// would need a second session.)
@MainActor
final class ARKitAdapter {
    enum Event {
        case plane(id: UInt64, roomFromExtent: simd_float4x4, width: Float, height: Float, surface: FroxelRuntime.Surface)
        case planeRemoved(id: UInt64)
        case anchor(id: UUID, roomFromAnchor: simd_float4x4, tracked: Bool)
        case anchorRemoved(id: UUID)
        case tracking(Bool)
        case worldSensingDenied
        case hands(HandTrackingStatus)
    }

    private let session = ARKitSession()
    /// A new one on every `start`: ARKit cannot re-run a stopped provider
    /// (it throws), and every restart stops the session first. World
    /// anchors persist, so the new provider reports the placed one again.
    private var world = WorldTrackingProvider()
    private var planes: PlaneDetectionProvider?
    private var handTracking: HandTrackingProvider?
    private var tasks: [Task<Void, Never>] = []
    private var planeIDs: [UUID: UInt64] = [:]
    private var wantPlanes = false
    private var running = false
    private(set) var worldTracking = false
    /// The person turned hand building on and hand tracking was allowed.
    private(set) var wantHands = false
    var onEvent: (Event) -> Void = { _ in }

    /// `ar_hand_skeleton_joint_name_t` order, which the core's skeleton uses.
    static let jointOrder: [HandSkeleton.JointName] = [
        .wrist,
        .thumbKnuckle, .thumbIntermediateBase, .thumbIntermediateTip, .thumbTip,
        .indexFingerMetacarpal, .indexFingerKnuckle, .indexFingerIntermediateBase, .indexFingerIntermediateTip, .indexFingerTip,
        .middleFingerMetacarpal, .middleFingerKnuckle, .middleFingerIntermediateBase, .middleFingerIntermediateTip, .middleFingerTip,
        .ringFingerMetacarpal, .ringFingerKnuckle, .ringFingerIntermediateBase, .ringFingerIntermediateTip, .ringFingerTip,
        .littleFingerMetacarpal, .littleFingerKnuckle, .littleFingerIntermediateBase, .littleFingerIntermediateTip, .littleFingerTip,
        .forearmWrist, .forearmArm,
    ]

    /// Start world tracking, plane detection when `planes` is asked for and
    /// world sensing is granted, and hand tracking when it is wanted.
    /// Unsupported providers (the simulator) are left out; the shell then
    /// offers manual placement and the system's own pinches.
    func start(planes wantPlanes: Bool) async {
        stopProviders()
        self.wantPlanes = wantPlanes
        running = true
        var providers: [any DataProvider] = []
        if WorldTrackingProvider.isSupported {
            world = WorldTrackingProvider()
            providers.append(world)
            worldTracking = true
        }
        if wantPlanes && PlaneDetectionProvider.isSupported {
            let result = await session.requestAuthorization(for: [.worldSensing])
            if result[.worldSensing] == .allowed {
                let provider = PlaneDetectionProvider(alignments: [.horizontal])
                planes = provider
                providers.append(provider)
            } else {
                onEvent(.worldSensingDenied)
            }
        }
        if wantHands && HandTrackingProvider.isSupported {
            let provider = HandTrackingProvider()
            handTracking = provider
            providers.append(provider)
        }
        guard !providers.isEmpty else { return }
        do {
            try await session.run(providers)
        } catch {
            onEvent(.tracking(false))
            if handTracking != nil { onEvent(.hands(.stopped)) }
            return
        }
        if handTracking != nil { onEvent(.hands(.running)) }
        tasks.append(Task { [weak self] in await self?.watchSession() })
        if worldTracking {
            tasks.append(Task { [weak self] in await self?.watchAnchors() })
        }
        if planes != nil {
            tasks.append(Task { [weak self] in await self?.watchPlanes() })
        }
    }

    func stop() {
        stopProviders()
        running = false
        if wantHands { onEvent(.hands(.stopped)) }
    }

    private func stopProviders() {
        for task in tasks { task.cancel() }
        tasks.removeAll()
        session.stop()
        planes = nil
        handTracking = nil
        planeIDs.removeAll()
    }

    /// Stop plane detection once the model is placed: the anchor holds it.
    func stopPlanes() async {
        guard planes != nil else { return }
        await start(planes: false)
    }

    /// Turn hand building on or off. On asks for hand tracking (once; the
    /// system remembers the answer) and adds the provider to the running
    /// session. Reports the resulting status; nothing else changes on
    /// denied or unsupported, so the system's pinches keep editing.
    func setHands(_ on: Bool) async {
        guard on else {
            let was = wantHands
            wantHands = false
            onEvent(.hands(.off))
            if was && running { await start(planes: wantPlanes) }
            return
        }
        guard HandTrackingProvider.isSupported else {
            wantHands = false
            onEvent(.hands(.unsupported))
            return
        }
        onEvent(.hands(.requesting))
        let result = await session.requestAuthorization(for: [.handTracking])
        guard result[.handTracking] == .allowed else {
            wantHands = false
            onEvent(.hands(.denied))
            return
        }
        wantHands = true
        if running {
            await start(planes: wantPlanes)
        }
    }

    /// The device pose now, when world tracking runs.
    func head() -> simd_float4x4? {
        guard worldTracking, world.state == .running else { return nil }
        return world.queryDeviceAnchor(atTimestamp: CACurrentMediaTime())?.originFromAnchorTransform
    }

    /// Both hands' latest skeletons as raw numbers; empty when hand
    /// tracking does not run.
    func latestHands() -> [HandSkeletonInput] {
        guard let handTracking, handTracking.state == .running else { return [] }
        let anchors = handTracking.latestAnchors
        return [anchors.leftHand, anchors.rightHand].compactMap { anchor in
            guard let anchor else { return nil }
            let side: HandSide = anchor.chirality == .left ? .left : .right
            var joints = [simd_float4x4](repeating: matrix_identity_float4x4, count: HandSkeletonInput.jointCount)
            var tracked = [Bool](repeating: false, count: HandSkeletonInput.jointCount)
            if let skeleton = anchor.handSkeleton {
                for (i, name) in Self.jointOrder.enumerated() {
                    let joint = skeleton.joint(name)
                    joints[i] = joint.anchorFromJointTransform
                    tracked[i] = joint.isTracked
                }
            }
            return HandSkeletonInput(
                side: side, tracked: anchor.isTracked, originFromAnchor: anchor.originFromAnchorTransform,
                joints: joints, jointTracked: tracked)
        }
    }

    /// A persisted world anchor at `pose`; nil where world tracking does not run.
    func addAnchor(at pose: simd_float4x4) async -> UUID? {
        guard worldTracking else { return nil }
        let anchor = WorldAnchor(originFromAnchorTransform: pose)
        do {
            try await world.addAnchor(anchor)
            return anchor.id
        } catch {
            return nil
        }
    }

    func removeAnchor(_ id: UUID) async {
        guard worldTracking else { return }
        try? await world.removeAnchor(forID: id)
    }

    private func watchSession() async {
        for await event in session.events {
            switch event {
            case .dataProviderStateChanged(let providers, let newState, _):
                // Hand tracking's own state never freezes the table; the
                // other providers' state does.
                let isHands: (any DataProvider) -> Bool = { [handTracking] provider in
                    guard let handTracking else { return false }
                    return (provider as AnyObject) === handTracking
                }
                if providers.contains(where: isHands) {
                    onEvent(.hands(newState == .running ? .running : .stopped))
                }
                if providers.contains(where: { !isHands($0) }) {
                    onEvent(.tracking(newState == .running))
                }
            case .authorizationChanged(let type, let status):
                if type == .worldSensing && status != .allowed {
                    onEvent(.worldSensingDenied)
                }
                if type == .handTracking && status != .allowed && wantHands {
                    wantHands = false
                    onEvent(.hands(.denied))
                }
            @unknown default:
                break
            }
        }
    }

    private func watchAnchors() async {
        for await update in world.anchorUpdates {
            let anchor = update.anchor
            switch update.event {
            case .added, .updated:
                onEvent(.anchor(id: anchor.id, roomFromAnchor: anchor.originFromAnchorTransform, tracked: anchor.isTracked))
            case .removed:
                onEvent(.anchorRemoved(id: anchor.id))
            @unknown default:
                break
            }
        }
    }

    private func watchPlanes() async {
        guard let planes else { return }
        for await update in planes.anchorUpdates {
            let anchor = update.anchor
            let id = planeID(anchor.id)
            switch update.event {
            case .added, .updated:
                let extent = anchor.geometry.extent
                onEvent(.plane(
                    id: id,
                    roomFromExtent: anchor.originFromAnchorTransform * extent.anchorFromExtentTransform,
                    width: extent.width,
                    height: extent.height,
                    surface: surface(anchor.surfaceClassification)))
            case .removed:
                onEvent(.planeRemoved(id: id))
            @unknown default:
                break
            }
        }
    }

    private func planeID(_ uuid: UUID) -> UInt64 {
        if let id = planeIDs[uuid] { return id }
        let id = UInt64(planeIDs.count + 1)
        planeIDs[uuid] = id
        return id
    }

    private func surface(_ classification: SurfaceClassification) -> FroxelRuntime.Surface {
        switch classification {
        case .table: return .table
        case .floor: return .floor
        default: return .other
        }
    }
}
#endif
