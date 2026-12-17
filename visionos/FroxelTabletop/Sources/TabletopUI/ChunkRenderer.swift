#if os(visionOS)
import FroxelRuntime
import RealityKit
import UIKit

/// RealityKit entities for the chunk meshes Rust builds: one entity per
/// 16³ chunk under one root that carries `room_from_cells`. It only turns
/// buffers into entities; which chunks change, and their faces, come from
/// the Rust core.
@MainActor
final class ChunkRenderer {
    /// The room-space parent the immersive view adds.
    let world = Entity()
    /// The model root: its transform is the core's `room_from_cells`, so
    /// every child is in Froxel world cells.
    let root = Entity()
    /// The build box's collision target for pinches, in cells.
    let inputBox = Entity()
    private let floor = ModelEntity()
    private let cursor = ModelEntity()
    private var chunks: [String: ModelEntity] = [:]
    private var materials: [UInt32: SimpleMaterial] = [:]
    private var materialColors: [UInt32: SIMD3<Float>] = [:]
    private var boxKey: [Int32] = []

    init() {
        world.name = "tabletop-world"
        root.name = "model-root"
        inputBox.name = "input-box"
        cursor.name = "cursor"
        world.addChild(root)
        root.addChild(inputBox)
        root.addChild(floor)
        root.addChild(cursor)
        cursor.isEnabled = false
        inputBox.components.set(InputTargetComponent())
    }

    /// Place the root, size the box, and dim the model while tracking is lost.
    func update(state: CoreState) {
        root.transform = Transform(matrix: state.root)
        root.isEnabled = state.stage != .unplaced
        let key = [state.boxMin.x, state.boxMin.y, state.boxMin.z, state.boxMax.x, state.boxMax.y, state.boxMax.z]
        if key != boxKey {
            boxKey = key
            let lo = SIMD3<Float>(Float(state.boxMin.x), Float(state.boxMin.y), Float(state.boxMin.z))
            let hi = SIMD3<Float>(Float(state.boxMax.x), Float(state.boxMax.y), Float(state.boxMax.z))
            let size = hi - lo
            // Pinches land on the base slab (one cell under the table top)
            // and on the cells themselves (each chunk's own mesh), never on
            // the empty build volume: a box that size stands in front of the
            // control window and takes its clicks. Rust aims the ray; this
            // only routes events to the immersive gesture.
            inputBox.position = SIMD3((lo.x + hi.x) / 2, (lo.y + hi.y) / 2, lo.z - 0.5)
            inputBox.components.set(CollisionComponent(shapes: [.generateBox(size: SIMD3(size.x, size.y, 1))]))
            floor.model = ModelComponent(
                mesh: .generateBox(size: SIMD3(size.x, size.y, 0.05)),
                materials: [Self.seeThrough(.white, opacity: 0.12)])
            floor.position = SIMD3((lo.x + hi.x) / 2, (lo.y + hi.y) / 2, lo.z - 0.03)
        }
        let dimmed = state.stage == .lost || state.stage == .candidate
        root.components.set(OpacityComponent(opacity: dimmed ? 0.5 : 1))
        showMirror(state)
    }

    /// A see-through sheet on the mirror plane across the build box.
    private let mirrorSheet = ModelEntity()
    private var mirrorKey: [Float] = []

    private func showMirror(_ state: CoreState) {
        if mirrorSheet.parent == nil {
            mirrorSheet.name = "mirror-plane"
            root.addChild(mirrorSheet)
        }
        guard state.mirror != .off else {
            mirrorSheet.isEnabled = false
            return
        }
        let lo = SIMD3<Float>(Float(state.boxMin.x), Float(state.boxMin.y), Float(state.boxMin.z))
        let hi = SIMD3<Float>(Float(state.boxMax.x), Float(state.boxMax.y), Float(state.boxMax.z))
        let key = [Float(state.mirror.rawValue), state.mirrorAt, lo.x, lo.y, hi.x, hi.y, hi.z]
        if key != mirrorKey {
            mirrorKey = key
            let height = min(hi.z - lo.z, 12)
            let size = state.mirror == .x
                ? SIMD3<Float>(0.05, hi.y - lo.y, height)
                : SIMD3<Float>(hi.x - lo.x, 0.05, height)
            mirrorSheet.model = ModelComponent(
                mesh: .generateBox(size: size),
                materials: [Self.seeThrough(.systemTeal, opacity: 0.18)])
            mirrorSheet.position = state.mirror == .x
                ? SIMD3(state.mirrorAt, (lo.y + hi.y) / 2, lo.z + height / 2)
                : SIMD3((lo.x + hi.x) / 2, state.mirrorAt, lo.z + height / 2)
        }
        mirrorSheet.isEnabled = true
    }

    /// The box a target's brush covers, in cells: its centre and size.
    private static func brushBox(_ target: Target, mode: EditMode) -> (SIMD3<Float>, SIMD3<Float>) {
        let lo = SIMD3<Float>(Float(target.brushMin.x), Float(target.brushMin.y), Float(target.brushMin.z))
        let hi = SIMD3<Float>(Float(target.brushMax.x), Float(target.brushMax.y), Float(target.brushMax.z)) + 1
        if hi - lo == SIMD3<Float>(repeating: 1) {
            let cell = mode == .add ? target.write : target.cell
            return (SIMD3(Float(cell.x) + 0.5, Float(cell.y) + 0.5, Float(cell.z) + 0.5), SIMD3(repeating: 1.04))
        }
        return ((lo + hi) / 2, hi - lo + 0.04)
    }

    // MARK: Dock

    private let dockRoot = Entity()
    private var dockItems: [ModelEntity] = []
    private var dockLooks: [String] = []

    /// The palette beside a hand, where the core laid it out (room metres).
    func showDock(_ dock: DockState?) {
        if dockRoot.parent == nil {
            dockRoot.name = "dock"
            world.addChild(dockRoot)
        }
        guard let dock else {
            dockRoot.isEnabled = false
            return
        }
        dockRoot.isEnabled = true
        while dockItems.count < dock.items.count {
            let e = ModelEntity()
            e.name = "dock-item-\(dockItems.count)"
            dockRoot.addChild(e)
            dockItems.append(e)
            dockLooks.append("")
        }
        let turn = simd_quatf(dock.frame)
        for (i, entity) in dockItems.enumerated() {
            guard i < dock.items.count else {
                entity.isEnabled = false
                continue
            }
            let item = dock.items[i]
            entity.isEnabled = true
            entity.position = item.centre
            entity.orientation = turn
            entity.scale = SIMD3(repeating: item.hovered ? 1.3 : 1)
            let look = "\(item.kind)-\(item.rgba)-\(item.active)-\(item.disabled)"
            guard look != dockLooks[i] else { continue }
            dockLooks[i] = look
            let r = dock.itemRadius
            let color: UIColor
            let mesh: MeshResource
            switch item.kind {
            case .swatch:
                color = UIColor(red: CGFloat(item.rgba.x) / 255, green: CGFloat(item.rgba.y) / 255, blue: CGFloat(item.rgba.z) / 255, alpha: 1)
                mesh = .generateBox(size: SIMD3(r * 1.8, r * 1.8, r * (item.active ? 1.6 : 0.8)), cornerRadius: r * 0.3)
            case .sizeDown:
                color = item.disabled ? .systemGray : .white
                mesh = .generateBox(size: r * 0.8)
            case .sizeUp:
                color = item.disabled ? .systemGray : .white
                mesh = .generateBox(size: r * 1.6)
            case .mirrorX:
                color = item.active ? .systemTeal : .lightGray
                mesh = .generateBox(size: SIMD3(r * 0.3, r * 1.8, r * 0.6))
            case .mirrorY:
                color = item.active ? .systemTeal : .lightGray
                mesh = .generateBox(size: SIMD3(r * 1.8, r * 0.3, r * 0.6))
            }
            entity.model = ModelComponent(mesh: mesh, materials: [UnlitMaterial(color: color)])
        }
    }

    /// Replace the chunks that changed.
    func apply(_ updates: [ChunkUpdate]) {
        for update in updates {
            chunks.removeValue(forKey: update.id)?.removeFromParent()
            guard !update.removed, !update.indices.isEmpty, let entity = makeEntity(update) else { continue }
            chunks[update.id] = entity
            root.addChild(entity)
        }
    }

    /// The chunk entities shown now.
    var chunkCount: Int { chunks.count }

    func removeAll() {
        for entity in chunks.values { entity.removeFromParent() }
        chunks.removeAll()
    }

    /// The cell a pinch would write, or the face it would paint or erase.
    func showTarget(_ target: Target?, mode: EditMode) {
        guard let target else {
            cursor.isEnabled = false
            return
        }
        let color: UIColor = !target.inside ? .systemRed : (mode == .erase ? .systemOrange : .systemYellow)
        let (centre, size) = Self.brushBox(target, mode: mode)
        cursor.model = ModelComponent(
            mesh: .generateBox(size: size),
            materials: [Self.seeThrough(color, opacity: 0.4)])
        cursor.position = centre
        cursor.isEnabled = true
    }

    /// Fingertip cursors in room metres (children of `world`) and the cells
    /// each hand targets (children of `root`), [left, right]. What they
    /// show is the core's report; nothing is decided here.
    private lazy var fingertips: [ModelEntity] = (0..<2).map { i in
        let e = ModelEntity(mesh: .generateSphere(radius: 0.006), materials: [Self.seeThrough(.white, opacity: 0.9)])
        e.name = "fingertip-\(i)"
        e.isEnabled = false
        world.addChild(e)
        return e
    }
    private lazy var handTargets: [ModelEntity] = (0..<2).map { i in
        let e = ModelEntity(mesh: .generateBox(size: 1.04), materials: [Self.seeThrough(.systemYellow, opacity: 0.35)])
        e.name = "hand-target-\(i)"
        e.isEnabled = false
        root.addChild(e)
        return e
    }
    private var handLooks: [String] = ["", ""]

    /// Draw both hands as the core reports them; nil hides them.
    func showHands(_ hands: HandsState?, mode: EditMode) {
        let reports = hands?.both ?? []
        for i in 0..<2 {
            let report = i < reports.count ? reports[i] : nil
            let tip = fingertips[i]
            let box = handTargets[i]
            guard let report, report.tracked, let at = report.cursor else {
                tip.isEnabled = false
                box.isEnabled = false
                continue
            }
            tip.position = at
            tip.isEnabled = true
            let tipColor: UIColor
            switch report.phase {
            case .held: tipColor = .systemYellow
            case .closing: tipColor = .systemOrange
            case .spent: tipColor = .systemGray
            case .open: tipColor = .white
            }
            let boxColor: UIColor = report.target.map { !$0.inside } == true
                ? .systemRed : (mode == .erase ? .systemOrange : .systemYellow)
            let look = "\(report.phase)-\(boxColor)-\(report.owner)"
            if look != handLooks[i] {
                handLooks[i] = look
                tip.model?.materials = [Self.seeThrough(tipColor, opacity: 0.9)]
                box.model?.materials = [Self.seeThrough(boxColor, opacity: report.owner ? 0.55 : 0.3)]
            }
            if let target = report.target {
                let (centre, size) = Self.brushBox(target, mode: mode)
                box.position = centre
                box.scale = size / 1.04
                box.isEnabled = true
            } else {
                box.isEnabled = false
            }
        }
    }

    /// An unlit colour the table shows through. RealityKit ignores a
    /// colour's alpha unless the material blends.
    private static func seeThrough(_ color: UIColor, opacity: Float) -> UnlitMaterial {
        var material = UnlitMaterial(color: color)
        material.blending = .transparent(opacity: .init(floatLiteral: opacity))
        return material
    }

    private func material(slot: UInt32, color: SIMD3<Float>) -> SimpleMaterial {
        if let cached = materials[slot], materialColors[slot] == color { return cached }
        let ui = UIColor(red: CGFloat(color.x), green: CGFloat(color.y), blue: CGFloat(color.z), alpha: 1)
        let made = SimpleMaterial(color: ui, roughness: 0.85, isMetallic: false)
        materials[slot] = made
        materialColors[slot] = color
        return made
    }

    private func makeEntity(_ update: ChunkUpdate) -> ModelEntity? {
        var descriptor = MeshDescriptor(name: update.id)
        descriptor.positions = MeshBuffers.Positions(update.positions)
        descriptor.normals = MeshBuffers.Normals(update.normals)
        descriptor.primitives = .triangles(update.indices)
        var faces: [UInt32] = []
        faces.reserveCapacity(update.indices.count / 3)
        var used: [RealityKit.Material] = []
        for (i, part) in update.parts.enumerated() {
            faces.append(contentsOf: repeatElement(UInt32(i), count: part.count / 3))
            let first = Int(update.indices[part.first])
            used.append(material(slot: part.slot, color: update.colors[first]))
        }
        descriptor.materials = .perFace(faces)
        guard let mesh = try? MeshResource.generate(from: [descriptor]) else { return nil }
        let entity = ModelEntity(mesh: mesh, materials: used)
        entity.name = "chunk \(update.id)"
        entity.components.set(InputTargetComponent())
        Task { @MainActor [weak entity] in
            guard let shape = try? await ShapeResource.generateStaticMesh(from: mesh) else { return }
            entity?.components.set(CollisionComponent(shapes: [shape], isStatic: true))
        }
        return entity
    }
}
#endif
