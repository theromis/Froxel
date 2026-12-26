# Patched crates

`eframe` and `egui-wgpu` 0.37.0 from crates.io, with one change each so the
iOS build does not stretch: they size the wgpu surface from
`Window::inner_size`, which on iOS is only the safe area, while egui-winit
sizes egui's screen from `Window::outer_size` (the whole display). The patch
uses `outer_size` on iOS in both places and changes nothing elsewhere.

- `eframe/src/native/wgpu_integration.rs`: `surface_size` for `Resized`.
- `egui-wgpu/src/winit.rs`: the two surface creations.

A second eframe change lets Froxel write a recovery copy when a phone sends
it to the background: `epi::App::suspended`, called from the wgpu
integration's `suspended` (winit's `Suspended`) before Android drops the
window, and on Android and iOS from its `window_event` when the window loses
focus: a moto g6 on Android 9 keeps the window through Pause and Stop and
sends no `Suspended`. Upstream tells the app only through
`App::save`, and only with the `persistence` feature, which Froxel leaves
off.

An egui-wgpu change keeps Froxel running while its window cannot be drawn to,
in `egui-wgpu/src/winit.rs`, each part marked `Froxel patch`. When
`Surface::configure` fails, upstream ends the program with wgpu's panic. On
Windows Direct3D fails it with 0x887A0022 (`DXGI_ERROR_NOT_CURRENTLY_AVAILABLE`)
in a session without a desktop, such as that of the services. The copy logs the
error, draws no frame, and tries again with a new surface every second. As on
egui's main, the old surface is dropped before the new one is made: Android's
Vulkan allows one per window. A lost graphics device still ends Froxel. The
same change for egui's main is
[emilk/egui#9386](https://github.com/emilk/egui/pull/9386); drop this copy's
once a release has it.

A third set of eframe changes is for the browser version (`docs/web.md`), in
`eframe/src/web/events.rs`, each marked `Froxel:`. Upstream (0.37) misses
presses and saves that a voxel editor needs:

- `App::save` runs when the page may end: `beforeunload` (upstream listens
  for "onbeforeunload", which is no event), `pagehide`, and a tab that gets
  hidden. The page can stay open after each, so none calls `on_exit`.
- The mouse is read from `mousedown` and `mouseup`. `pointerdown` and
  `pointerup` come only for the first button pressed and the last one let
  go, so a click with the left button while the right one is held was lost,
  and they come for a touch too, which then pressed twice.
- Only the finger that pressed presses, moves, and releases the pointer. A
  second finger was another press, and a finger lifted outside the canvas or
  cancelled by the system never let go.
- The app logic runs inside the event of a shortcut and of a lifted finger,
  as it already does for a mouse button: a browser opens a file picker or
  starts a download only there.
- Froxel's shortcuts, and Alt with a letter, keep the browser's own action
  from running. Those that Froxel has with Shift only (E, I, L, M) stay the
  browser's without it.
- The middle button pastes nothing in Firefox on Linux: its `auxclick` is
  prevented.
- A wheel's notch in Chrome is 40 points, as in a native window, not the 100
  or 120 pixels of the event, at every zoom of the page; a trackpad's pixels
  stay as they are.

On Android, `eframe/src/native/wgpu_integration.rs` waits for the initial
surface when a window event arrives before Resumed. A pending app creator
distinguishes startup from shutdown. Treating both as an exit request can
close the new window during Activity recreation.

`winit` 0.30.13 from crates.io, with the UIScene lifecycle added. iOS 27
stops an app built with the iOS 26 SDK or later at launch unless it adopts
UIScene, and winit 0.30 has none (eframe 0.37 needs winit 0.30).

- `winit/src/platform_impl/android/mod.rs` exits the event loop on
  `MainEvent::Destroy`. NativeActivity waits for the native thread to
  return before it can replace the Activity. Release the single-loop guard
  after `LoopExiting` so the replacement can create a loop on its new
  thread. `winit/src/event_loop.rs` exposes the existing reset inside
  winit on Android too.
- `winit/src/platform_impl/ios/scene.rs`: `WinitSceneDelegate`, the scene
  delegate that `packaging/ios/bundle.sh` names in the `Info.plist`
  `UIApplicationSceneManifest`. When UIKit connects the scene, winit windows
  created before then move into it and are made key; later windows join it
  at creation (`window.rs`). `event_loop.rs` registers the class before
  `UIApplicationMain`.
- The examples and tests are left out of the copy and its `Cargo.toml`.
- `winit/src/platform_impl/macos/window_delegate.rs`: `set_blur` is a no-op,
  and `ffi.rs` no longer declares `CGSMainConnectionID` and
  `CGSSetWindowBackgroundBlurRadius`. Upstream calls that private API for
  every window, and Mac App Store review rejects the binary for it
  (guideline 2.5.1).

`wgpu-hal` 30.0.1 with the fix that lets the 32-bit Windows build start:
`src/dx12/pipeline_desc.rs` starts each subobject of a pipeline state stream
at pointer alignment, as Direct3D 12 reads it, not always at 8 bytes.
Upstream's `CreatePipelineState` fails on x86 with 0x80070057 ("The parameter
is incorrect") for every render pipeline. `src` is that of the branch
`v30.0.1-dx12-pointer-alignment` of [Lonje/wgpu](https://github.com/Lonje/wgpu),
which has the commits of
[gfx-rs/wgpu#11071](https://github.com/gfx-rs/wgpu/pull/11071), open since
2026-11-22, on 30.0.1; the rest is from crates.io, without the examples. Drop
the copy once a wgpu release that eframe uses has the fix.

`Cargo.toml` points at these copies through `[patch.crates-io]`. Drop the
eframe and egui-wgpu copies once upstream sizes the surface the same way,
gives the app a suspend hook, survives a surface it cannot configure, and
handles a page's events as above, and the
winit copy once eframe moves to a winit with UIScene support and without the
private blur call, and can recreate an Android Activity without hanging.
