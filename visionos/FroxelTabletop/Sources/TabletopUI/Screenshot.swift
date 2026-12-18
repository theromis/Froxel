#if os(visionOS)
import Foundation
import simd

/// The store screenshots' staging, for the simulator, whose camera stays at
/// eye height and cannot look down at a table: the launch argument
/// `-froxel-screenshot <library model>` (`simctl launch <device>
/// com.lonje.froxel.space -froxel-screenshot "Gabled Cottage"`) opens the
/// immersive space, places the base about 1 m ahead and 0.3 m below the
/// eyes, where the whole model is in view, confirms it and opens that model
/// from the library. `-froxel-screenshot-ahead`, `-below` and `-right`
/// (metres) move the base, for example out from under the window;
/// `-froxel-screenshot-cell <cm>` sets the cell size first (default: the
/// model's own). The core decides everything as on a
/// device; only the head pose given to the manual placement is moved.
extension TabletopModel {
    /// The library model named by `-froxel-screenshot`, or nil.
    public static var screenshotModel: String? {
        UserDefaults.standard.string(forKey: "froxel-screenshot")
    }

    static func screenshotNumber(_ key: String, default value: Float) -> Float {
        UserDefaults.standard.object(forKey: key) == nil
            ? value : Float(UserDefaults.standard.double(forKey: key))
    }

    func stageScreenshot(model name: String) async {
        guard available else { return }
        if offeredRecovery > 0 { keepRecoveryForLater() }
        guard let entry = library.first(where: { $0.name == name }) else {
            let names = library.map(\.name).joined(separator: ", ")
            FileHandle.standardError.write(Data("FROXEL_SCREENSHOT no library model \(name) in \(names)\n".utf8))
            return
        }
        // The manual placement puts the base 0.5 m ahead of the head and
        // 0.45 m below it. Handing it a head moved forward (a head looks
        // down its -z), up and to the side puts the base `ahead` metres in
        // front of the eyes, `below` metres under them and `right` metres
        // to the right (negative: left), clear of the window.
        let ahead = Self.screenshotNumber("froxel-screenshot-ahead", default: 1.0)
        let below = Self.screenshotNumber("froxel-screenshot-below", default: 0.3)
        let right = Self.screenshotNumber("froxel-screenshot-right", default: 0)
        var head = trackedHead ?? simd_float4x4(
            SIMD4(1, 0, 0, 0), SIMD4(0, 1, 0, 0), SIMD4(0, 0, 1, 0), SIMD4(0, 1.5, 0, 1))
        let forward = -simd_make_float3(head.columns.2)
        let side = simd_make_float3(head.columns.0)
        let shift = forward * (ahead - 0.5) + side * right + SIMD3(0, 0.45 - below, 0)
        head.columns.3 += SIMD4(shift, 0)
        placeInFront(head: head)
        // On a confirmed base the library copy fits its cell to the model;
        // a chosen size (1, 2 or 4 cm) replaces it, which the core allows
        // only before the placement is confirmed.
        let cm = UserDefaults.standard.double(forKey: "froxel-screenshot-cell")
        if cm > 0 {
            openLibrary(entry, discard: true)
            setCellSize(Float(cm / 100))
            confirm()
        } else {
            confirm()
            openLibrary(entry, discard: true)
        }
        let tracked = trackedHead.map { "\(SIMD3($0.columns.3.x, $0.columns.3.y, $0.columns.3.z))" } ?? "none"
        trace("screenshot \(name) cells=\(state?.cellCount ?? 0) head=\(tracked) "
            + "anchor=\(state?.anchorPosition ?? .zero) cell=\(state?.cellSize ?? 0)")
    }
}
#endif
