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
    @State private var presenting = false

    var body: some View {
        NavigationStack {
            Form {
                if !model.available {
                    Section(L("Froxel core")) {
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
            }
            .navigationTitle("Froxel Space")
            // Always in view: at the end of the form nobody saw it.
            .safeAreaInset(edge: .bottom) {
                if model.available, !model.status.isEmpty {
                    Text(model.status)
                        .font(.footnote)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding()
                        .background(.regularMaterial)
                }
            }
        }
        .onChange(of: model.shown) { Task { await present() } }
        .fileImporter(isPresented: $importing, allowedContentTypes: [UTType(filenameExtension: "vox") ?? .data]) { result in
            if case .success(let url) = result { model.replace(.file(url)) }
        }
        .alert(L("Recover unsaved work?"), isPresented: .constant(model.offeredRecovery > 0)) {
            Button(L("Recover")) { model.recover() }
            Button(L("Later"), role: .cancel) { model.keepRecoveryForLater() }
        }
        .alert(L("Replace the unsaved model?"), isPresented: Binding(
            get: { model.pendingReplacement != nil && model.offeredRecovery == 0 },
            set: { if !$0 { model.pendingReplacement = nil } }), presenting: model.pendingReplacement) { action in
            Button(L("Save first")) {
                if model.save() != nil { model.replace(action) }
            }
            Button(L("Discard changes"), role: .destructive) { model.replace(action, discard: true) }
            Button(L("Cancel"), role: .cancel) {}
        } message: { _ in
            Text(L("The table has changes that are not saved."))
        }
        .task {
            // The store screenshots' staging (Screenshot.swift).
            if let name = TabletopModel.screenshotModel, !TabletopModel.selfTestRequested {
                _ = await openSpace(id: TabletopScenes.immersiveID)
                try? await Task.sleep(for: .seconds(2))
                await model.stageScreenshot(model: name)
                return
            }
            // The simulator's scripted pass (SelfTest.swift).
            guard TabletopModel.selfTestRequested else { return }
            let opened = await openSpace(id: TabletopScenes.immersiveID)
            FileHandle.standardError.write(Data("FROXEL_SELFTEST immersive \(opened)\n".utf8))
            try? await Task.sleep(for: .seconds(2))
            await model.selfTest()
        }
    }

    /// Show the model just opened: the immersive space, and a base in front
    /// of the person when there is none.
    private func present() async {
        guard !presenting else { return }
        presenting = true
        defer { presenting = false }
        if !model.immersiveOpen {
            guard case .opened = await openSpace(id: TabletopScenes.immersiveID) else {
                model.immersiveRefused()
                return
            }
        }
        await model.placeForModel()
    }

    private var stage: Stage { model.state?.stage ?? .unplaced }

    private var space: some View {
        Section(L("Space")) {
            if model.immersiveOpen {
                Button(L("Leave the table")) { Task { await dismissSpace() } }
            } else {
                Button(L("Build on a table")) { Task { _ = await openSpace(id: TabletopScenes.immersiveID) } }
            }
        }
    }

    @ViewBuilder
    private var placement: some View {
        Section(L("Placement")) {
            switch stage {
            case .unplaced, .candidate:
                Text(model.worldSensingDenied || (model.state?.tableCount ?? 0) == 0
                     ? L("Place the base in front of you, or pinch a highlighted table.")
                     : L("Pinch a table to place the base, then confirm."))
                    .font(.footnote)
                Button(L("Place in front of me")) { model.placeInFront() }
                HStack {
                    // Borderless, or the Form row fires both buttons on
                    // every click and the turns cancel out.
                    Button(L("Turn left")) { model.turn(-1) }
                        .buttonStyle(.borderless)
                    Button(L("Turn right")) { model.turn(1) }
                        .buttonStyle(.borderless)
                }
                .disabled(stage != .candidate)
                Picker(L("Cell"), selection: Binding(
                    get: { model.state?.cellSize ?? 0.02 },
                    set: { model.setCellSize($0) })) {
                    Text(L("{0} cm", "1")).tag(Float(0.01))
                    Text(L("{0} cm", "2")).tag(Float(0.02))
                    Text(L("{0} cm", "4")).tag(Float(0.04))
                }
                .pickerStyle(.segmented)
                Button(L("Confirm placement")) { model.confirm() }
                    .disabled(stage != .candidate)
            case .placed:
                Button(L("Place again")) { model.replace() }
            case .lost:
                Text(L("Hold still, finding your table."))
                // The table may be in another room: never a dead end.
                Button(L("Place again")) { model.replace() }
                    .disabled(!model.immersiveOpen)
            }
        }
    }

    private var editing: some View {
        Section(L("Edit")) {
            Picker(L("Mode"), selection: Binding(
                get: { model.state?.mode ?? .add },
                set: { model.setMode($0) })) {
                Text(L("Add")).tag(EditMode.add)
                Text(L("Paint")).tag(EditMode.paint)
                Text(L("Erase")).tag(EditMode.erase)
            }
            .pickerStyle(.segmented)
            palette
            HStack {
                // Borderless: a Form row with several plain buttons sends
                // every tap to its first one.
                Button(L("Undo")) { model.undo() }
                    .keyboardShortcut("z", modifiers: .command)
                    .buttonStyle(.borderless)
                    .disabled((model.state?.undoCount ?? 0) == 0)
                Button(L("Redo")) { model.redo() }
                    .keyboardShortcut("z", modifiers: [.command, .shift])
                    .buttonStyle(.borderless)
                    .disabled((model.state?.redoCount ?? 0) == 0)
                Toggle(L("Lock"), isOn: Binding(
                    get: { model.state?.locked ?? false },
                    set: { model.setLocked($0) }))
            }
            Text(L("Cells: {0}", "\(model.state?.cellCount ?? 0)")).font(.footnote)
            Toggle(L("Build with my hands"), isOn: Binding(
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
                .accessibilityLabel(L("Colour {0}", "\(slot)"))
            }
        }
    }

    private var brush: some View {
        Section(L("Brush")) {
            Stepper(
                L("Brush size: {0}", "\(model.state?.brushSize ?? 1)"),
                value: Binding(
                    get: { model.state?.brushSize ?? 1 },
                    set: { model.setBrushSize($0) }),
                in: 1...8)
            Picker(L("Mirror"), selection: Binding(
                get: { model.state?.mirror ?? .off },
                set: { model.setMirror($0) })) {
                Text(L("Off")).tag(Mirror.off)
                Text(L("Left–right")).tag(Mirror.x)
                Text(L("Front–back")).tag(Mirror.y)
            }
            .pickerStyle(.segmented)
            Text(L("With hands on, turn your other palm toward you for colours, size and mirror."))
                .font(.footnote)
        }
    }

    /// The editor's bundled models, opened as unsaved copies.
    private var library: some View {
        Section(L("Library")) {
            ForEach(model.library) { entry in
                Button {
                    model.replace(.library(entry))
                } label: {
                    HStack {
                        Text(entry.name)
                        if model.opened == entry { Image(systemName: "checkmark") }
                        Spacer()
                        Text(entry.category).font(.footnote).foregroundStyle(.secondary)
                    }
                }
                .accessibilityLabel(L("Place {0} on the table", entry.name))
                .accessibilityAddTraits(model.opened == entry ? .isSelected : [])
            }
            Text(L("Opens a copy on the base. Pinch with both hands to move, turn or scale it."))
                .font(.footnote)
        }
    }

    private var files: some View {
        Section(L("File")) {
            // A connected keyboard's usual file keys.
            Button(L("Save to Documents")) { model.save() }
                .keyboardShortcut("s", modifiers: .command)
            Button(L("Open…")) { importing = true }
                .keyboardShortcut("o", modifiers: .command)
            Button(L("New")) { model.replace(.blank) }
                .keyboardShortcut("n", modifiers: .command)
            Button(L("Export USDZ")) { model.exportUSDZ() }
                .disabled((model.state?.cellCount ?? 0) == 0)
            if let url = model.exported {
                ShareLink(item: url) { Label(L("Share {0}", url.lastPathComponent), systemImage: "square.and.arrow.up") }
            }
        }
    }
}
#endif
