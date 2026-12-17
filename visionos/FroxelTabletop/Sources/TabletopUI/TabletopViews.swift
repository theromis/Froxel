#if os(visionOS)
import FroxelRuntime
import RealityKit
import SwiftUI
import UniformTypeIdentifiers

/// The app's scenes: the control window and the mixed immersive space.
/// `SwiftUI.Scene`, as RealityKit has a `Scene` too.
@MainActor
public struct TabletopScenes: SwiftUI.Scene {
    public static let immersiveID = "tabletop"
    @State private var model = TabletopModel()
    @Environment(\.scenePhase) private var phase

    public init() {}

    public var body: some SwiftUI.Scene {
        WindowGroup {
            ControlPanel()
                .environment(model)
                .onChange(of: phase) { _, now in model.scene(active: now == .active) }
        }
        .defaultSize(width: 520, height: 720)

        ImmersiveSpace(id: Self.immersiveID) {
            TabletopImmersiveView()
                .environment(model)
        }
        .immersionStyle(selection: .constant(.mixed), in: .mixed)
    }
}

/// The mixed immersive space: the model on the table and one input box.
struct TabletopImmersiveView: View {
    @Environment(TabletopModel.self) private var model

    var body: some View {
        RealityView { content in
            content.add(model.renderer.world)
            // Once per rendered frame: poll the hands (when on) into Rust.
            let model = self.model
            model.frameSubscription = content.subscribe(to: SceneEvents.Update.self) { _ in
                MainActor.assumeIsolated { model.frameTick() }
            }
        }
        .gesture(
            SpatialEventGesture()
                .targetedToAnyEntity()
                .onChanged { value in forward(value) }
                .onEnded { value in forward(value) }
        )
        .task { await model.immersiveAppeared() }
        .onDisappear { model.immersiveDisappeared() }
    }

    /// Each spatial event as a ray in room (scene) metres. An indirect pinch
    /// brings its selection ray. A direct pinch has none: its ray starts a
    /// little above the pinch point and looks along the hand's pose when
    /// there is one, or straight down onto the cells under the fingers.
    private func forward(_ value: EntityTargetValue<SpatialEventCollection>) {
        for event in value.gestureValue {
            model.trace("event \(event.phase) kind=\(event.kind) entity=\(value.entity.name) ray=\(String(describing: event.selectionRay)) at=\(event.location3D) scene=\(value.convert(event.location3D, from: .local, to: .scene)) pose=\(event.inputDevicePose != nil)")
            let phase: PinchPhase
            switch event.phase {
            case .active: phase = .move
            case .ended: phase = .end
            case .cancelled: phase = .cancel
            @unknown default: phase = .cancel
            }
            let origin: SIMD3<Float>
            let direction: SIMD3<Float>
            let at = value.convert(event.location3D, from: .local, to: .scene)
            if let ray = event.selectionRay {
                origin = value.convert(ray.origin, from: .local, to: .scene)
                direction = simd_normalize(value.convert(ray.direction, from: .local, to: .scene))
            } else if event.kind == .indirectPinch, let head = model.trackedHead {
                // An indirect pinch without a selection ray (the simulator
                // sends none): the gaze ray, from the head through the point
                // the system hit. The hand's pose points nowhere useful here.
                let eye = SIMD3(head.columns.3.x, head.columns.3.y, head.columns.3.z)
                origin = eye
                direction = simd_normalize(at - eye)
            } else {
                if let pose = event.inputDevicePose {
                    let turn = value.convert(pose.pose3D.rotation, from: .local, to: .scene)
                    direction = simd_normalize(turn.act(SIMD3<Float>(0, 0, -1)))
                } else {
                    direction = SIMD3(0, -1, 0)
                }
                origin = at - direction * 0.06
            }
            model.pinch(id: AnyHashable(event.id), phase: phase, origin: origin, direction: direction)
        }
    }
}

/// The control window: placement, tools, palette, history and files.
struct ControlPanel: View {
    @Environment(TabletopModel.self) private var model
    @Environment(\.openImmersiveSpace) private var openSpace
    @Environment(\.dismissImmersiveSpace) private var dismissSpace
    @State private var importing = false

    var body: some View {
        NavigationStack {
            Form {
                if !model.available {
                    Section("Froxel core") {
                        Text(model.status).foregroundStyle(.red)
                    }
                } else {
                    space
                    placement
                    editing
                    brush
                    library
                    files
                }
                if !model.status.isEmpty {
                    Section { Text(model.status).font(.footnote) }
                }
            }
            .navigationTitle("Froxel Tabletop")
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: [UTType(filenameExtension: "vox") ?? .data]) { result in
            if case .success(let url) = result { model.replace(.file(url)) }
        }
        .alert("Recover unsaved work?", isPresented: .constant(model.offeredRecovery > 0)) {
            Button("Recover") { model.recover() }
            Button("Later", role: .cancel) { model.keepRecoveryForLater() }
        }
        .alert("Replace the unsaved model?", isPresented: Binding(
            get: { model.pendingReplacement != nil && model.offeredRecovery == 0 },
            set: { if !$0 { model.pendingReplacement = nil } }), presenting: model.pendingReplacement) { action in
            Button("Save first") {
                if model.save() != nil { model.replace(action) }
            }
            Button("Discard changes", role: .destructive) { model.replace(action, discard: true) }
            Button("Cancel", role: .cancel) {}
        } message: { _ in
            Text("The table has changes that are not saved.")
        }
        .task {
            // The simulator's scripted pass (SelfTest.swift).
            guard TabletopModel.selfTestRequested else { return }
            let opened = await openSpace(id: TabletopScenes.immersiveID)
            FileHandle.standardError.write(Data("FROXEL_SELFTEST immersive \(opened)\n".utf8))
            try? await Task.sleep(for: .seconds(2))
            await model.selfTest()
        }
    }

    private var stage: Stage { model.state?.stage ?? .unplaced }

    private var space: some View {
        Section("Space") {
            if model.immersiveOpen {
                Button("Leave the table") { Task { await dismissSpace() } }
            } else {
                Button("Build on a table") { Task { _ = await openSpace(id: TabletopScenes.immersiveID) } }
            }
        }
    }

    @ViewBuilder
    private var placement: some View {
        Section("Placement") {
            switch stage {
            case .unplaced, .candidate:
                Text(model.worldSensingDenied || (model.state?.tableCount ?? 0) == 0
                     ? "Place the base in front of you, or pinch a highlighted table."
                     : "Pinch a table to place the base, then confirm.")
                    .font(.footnote)
                Button("Place in front of me") { model.placeInFront() }
                HStack {
                    // Borderless, or the Form row fires both buttons on
                    // every click and the turns cancel out.
                    Button("Turn left") { model.turn(-1) }
                        .buttonStyle(.borderless)
                    Button("Turn right") { model.turn(1) }
                        .buttonStyle(.borderless)
                }
                .disabled(stage != .candidate)
                Picker("Cell", selection: Binding(
                    get: { model.state?.cellSize ?? 0.02 },
                    set: { model.setCellSize($0) })) {
                    Text("1 cm").tag(Float(0.01))
                    Text("2 cm").tag(Float(0.02))
                    Text("4 cm").tag(Float(0.04))
                }
                .pickerStyle(.segmented)
                Button("Confirm placement") { model.confirm() }
                    .disabled(stage != .candidate)
            case .placed:
                Button("Place again") { model.replace() }
            case .lost:
                Text("Hold still, finding your table.")
            }
        }
    }

    private var editing: some View {
        Section("Edit") {
            Picker("Mode", selection: Binding(
                get: { model.state?.mode ?? .add },
                set: { model.setMode($0) })) {
                Text("Add").tag(EditMode.add)
                Text("Paint").tag(EditMode.paint)
                Text("Erase").tag(EditMode.erase)
            }
            .pickerStyle(.segmented)
            palette
            HStack {
                // Borderless: a Form row with several plain buttons sends
                // every tap to its first one.
                Button("Undo") { model.undo() }
                    .buttonStyle(.borderless)
                    .disabled((model.state?.undoCount ?? 0) == 0)
                Button("Redo") { model.redo() }
                    .buttonStyle(.borderless)
                    .disabled((model.state?.redoCount ?? 0) == 0)
                Toggle("Lock", isOn: Binding(
                    get: { model.state?.locked ?? false },
                    set: { model.setLocked($0) }))
            }
            Text("\(model.state?.cellCount ?? 0) cells").font(.footnote)
            Toggle("Build with my hands", isOn: Binding(
                get: { model.handsWanted },
                set: { model.setHandsWanted($0) }))
            Text(model.handsNote).font(.footnote)
        }
    }

    /// The first 32 slots of the document's palette as swatches.
    private var palette: some View {
        let slots = Array(1..<min(33, model.palette.count))
        return LazyVGrid(columns: Array(repeating: GridItem(.fixed(44)), count: 8)) {
            ForEach(slots, id: \.self) { slot in
                let c = model.palette[slot]
                Button { model.setSlot(UInt8(slot)) } label: {
                    RoundedRectangle(cornerRadius: 6)
                        .fill(Color(red: Double(c.x) / 255, green: Double(c.y) / 255, blue: Double(c.z) / 255))
                        .frame(width: 40, height: 40)
                        .overlay {
                            if model.state?.activeSlot == UInt8(slot) {
                                RoundedRectangle(cornerRadius: 6).stroke(.white, lineWidth: 3)
                            }
                        }
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Colour \(slot)")
            }
        }
    }

    private var brush: some View {
        Section("Brush") {
            Stepper(
                "Size \(model.state?.brushSize ?? 1) \((model.state?.brushSize ?? 1) == 1 ? "cell" : "cells")",
                value: Binding(
                    get: { model.state?.brushSize ?? 1 },
                    set: { model.setBrushSize($0) }),
                in: 1...8)
            Picker("Mirror", selection: Binding(
                get: { model.state?.mirror ?? .off },
                set: { model.setMirror($0) })) {
                Text("Off").tag(Mirror.off)
                Text("Left–right").tag(Mirror.x)
                Text("Front–back").tag(Mirror.y)
            }
            .pickerStyle(.segmented)
            Text("With hands on, turn your other palm toward you for colours, size and mirror.")
                .font(.footnote)
        }
    }

    /// The editor's bundled models, opened as unsaved copies.
    private var library: some View {
        Section("Library") {
            ForEach(model.library) { entry in
                Button {
                    model.replace(.library(entry))
                } label: {
                    HStack {
                        Text(entry.name)
                        Spacer()
                        Text(entry.category).font(.footnote).foregroundStyle(.secondary)
                    }
                }
                .accessibilityLabel("Place \(entry.name) on the table")
            }
            Text("Opens a copy on the base. Pinch with both hands to move, turn or scale it.")
                .font(.footnote)
        }
    }

    private var files: some View {
        Section("File") {
            Button("Save to Documents") { model.save() }
            Button("Open…") { importing = true }
            Button("New") { model.replace(.blank) }
            Button("Export USDZ") { model.exportUSDZ() }
                .disabled((model.state?.cellCount ?? 0) == 0)
            if let url = model.exported {
                ShareLink(item: url) { Label("Share \(url.lastPathComponent)", systemImage: "square.and.arrow.up") }
            }
        }
    }
}
#endif
