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

`winit` 0.30.13 from crates.io, with the UIScene lifecycle added. iOS 27
stops an app built with the iOS 26 SDK or later at launch unless it adopts
UIScene, and winit 0.30 has none (eframe 0.37 needs winit 0.30).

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

`Cargo.toml` points at these copies through `[patch.crates-io]`. Drop the
eframe and egui-wgpu copies once upstream sizes the surface the same way
and gives the app a suspend hook, and the winit copy once eframe moves to a winit with UIScene support and
without the private blur call.
