# Progress and hand-off

State of the work as of 2026-12-24, for a contributor who
picks it up. Read [CLAUDE.md](../CLAUDE.md) first: its layout, test, parity,
formatting, release and Git rules apply to every agent. Update this file
when the state below changes.

## Where things stand

- Render shadows (#10). CPU and GPU trace sunlight, emissive lighting and
  diffuse bounces from the surface intersection. A shadow can cross a voxel
  face without changing the silhouette of the casting model. Keep the
  half-face shadow and off-centre emitter sampling tests in sync.

- Android Activity relaunch: the startup ANR trace showed
  `NativeActivity.onDestroy` waiting for the native thread, which had
  returned to polling after Destroy. See the winit patch in `vendor/README.md`.
  Froxel returns from android_main instead of terminating the process.
  Change the Android decor view only on the Java UI thread. Activity
  relaunch may overlap pending fullscreen requests from the old window.
  To reproduce on a dedicated Android 14 emulator, open an empty editor,
  dismiss the fullscreen hint, and run
  `python3 tests/android_relaunch.py <emulator-serial>`. This changes and
  restores the system font scale. Check that touch works afterwards.
  On ARM64 the previous APK hung on the first change. The fixed debug APK
  passed 40 replacements in one process (`--cycles 20`) and another 16
  after a cold launch. Recover restored an unsaved voxel edit. No ANR,
  crash or view-thread exception was logged for either process.

- File, Edit and View share the egui workspace bar. Only application visibility
  and Quit use the macOS menu. Editor shortcuts run through egui.

- Desktop workspaces and the contextual Inspector are in
  `src/panels/workspace.rs`. Register new sections in `src/panels/registry.rs`.
  All keeps the continuous Inspector available for the full row tests.
  Mobile uses the same workspace state and section registry. In
  `src/mobile.rs`, Form::fit chooses a tablet dock, a landscape side
  sheet or a bottom sheet using the safe area. The spatial editor retains
  its own layout.

- The OhMyGame integration probe uncovered an origin shift in the shipped
  scripted lily pad: the old `MVSC` v1 file lacked its occupied local minimum.
  Migrated only that chunk to v2 (retaining compatibility with older readers);
  the scene, voxels, and palette are unchanged. The current script test
  checks all world cells at radius 8, resizes to 14, saves/reopens and returns
  to 8. On this Mac, the actual 0.8.1 MCP also exported matching GLB bounds
  before and after the radius round trip. The current native suite passed
  1357 tests (11 ignored); rustup needed `RUST_MIN_STACK=33554432` to avoid
  a compiler SIGBUS in the test build. The OhMyGame plugin is under review in WhiteTowerAI/ohmygame#2100. Other
  legacy v1 files lack origin information; their documented migration remains
  unchanged.

- The browser version ([web.md](web.md)) is new in 0.9.0.
  It is tested on this Mac: the native suite, Clippy for
  `wasm32-unknown-unknown`, `tests/build_web.py`, and the built page in Chrome,
  by `tests/web_page.py` with WebGPU and WebGL 2 and by hand. Build it with
  `lockf -k "$HOME/.cache/one-build.lock" python3 tools/build_web.py`. Not
  tried yet: Firefox, Safari, a real touch screen, a trackpad, and Save Render
  with Bloom.
  Its address is <https://theromis.github.io/Froxel/app/>, chosen on
  2026-12-24; it must stay, or people lose sight of their files. The `apt` job
  of `linux-repos.yml` publishes it
  ([releasing.md](releasing.md#browser-version)).
- 0.9.0 (store build 90099) was published on GitHub and to the package
  catalogs on 2026-12-24 and sent to Google Play's production track and to App
  Store review (iPhone and iPad); [release-0.9.0.md](release-0.9.0.md) has its
  checklist. Still to send: the Mac build, which is in App Store Connect, once
  0.7.0 is reviewed; the Microsoft Store once its 0.6.0 is out; Froxel Space
  once 0.8.2 is reviewed.
- winget refuses 0.9.0: it ends at its start on 32-bit Windows, and on arm64 in
  winget's validation ([releasing.md](releasing.md), winget). Both are fixed
  after 0.9.0 in the patched `wgpu-hal` and `egui-wgpu`
  ([vendor/README.md](../vendor/README.md)) and checked on GitHub's x64, x86,
  and arm64 Windows machines. The next release has to carry the fix. The change
  for egui, [emilk/egui#9386](https://github.com/emilk/egui/pull/9386), waits
  for egui's review.
- Render mode uses the GPU with Direct3D 12 after 0.9.0. Not tried yet on a real
  graphics card: GitHub's Windows machines have only a software one (WARP),
  whose picture is black. To try it, start Froxel with `WGPU_BACKEND=dx12` on a
  Windows PC and open Render mode. The processor draws the frame while FXC
  compiles the shader. That takes 22 s on one of GitHub's machines, and took
  30 s there with wgpu's loop counters.
- 0.8.2 (store build 80299) went only to Froxel Space, which is in review;
  [release-0.8.2.md](release-0.8.2.md) has its checklist. Froxel Space goes to
  the current version when Apple has answered.
- 0.8.1 (store build 80199) is out on GitHub, the App Store (iPhone and iPad),
  and Google Play; [release-0.8.1.md](release-0.8.1.md) lists what was checked.
- Apple rejected Froxel Space 0.8.0 on 2026-12-22 (2.1(a): "Save first" and
  "Discard changes" seemed to do nothing, a second library model did not show).
  Fixed in 0.8.2, checked by taps in the simulator and the self-test, not on a
  device.
- New Mac App Store screenshots wait in the infrastructure repository. The next
  step is a run on a real iPhone, then the Mac version's review (the owner's
  go-ahead).

- The [privacy checks](releasing.md#source-and-binary-privacy) cover tracked
  content and Rust distribution builds. The scanner preserves NUL boundaries,
  checks UTF-16 strings separately and allows only reviewed plugin references.
  Git attribution is outside the scope of privacy findings. The four-view measurement test now
  generates rectangular cells locally and runs on every checkout.

- The viewport now instances repeated chunk geometry. Run
  `cargo test --offline --bin froxel on_device -- --ignored --nocapture`
  with a GPU for pixel readback and island draw counts. The CPU scene
  benchmark retains the previous per-object reference for comparison.
- The [Godot bridge](bridges.md) supports static triangle collisions. Set
  `GODOT_PATH` and `FROXEL_BIN` and run `python3 tests/bridge_godot.py` for
  the linked corridor regression. Godot 4.8 also passed the sprite import.
- Both tabletop input paths use the translated two-hand movement hint.

- The [scene editor](scenes.md) and [spatial editor](research/spatial-080-progress.md)
  share the same 14 built-in models. Linked edits, hierarchy, grid and
  connector snapping are integrated. Use the rustup toolchain for both
  Cargo and Clippy on this Mac (`PATH="$HOME/.cargo/bin:$PATH"`).

- The 0.8.0 development tree includes the native [Froxel Space](research/visionos-rust-progress.md)
  prototype alongside the iPad app. Run `visionos/build-simulator.sh` from
  the repository root on Apple silicon. It takes the shared build lock itself.
  Test changes to the shared Session with the tabletop tests as well.
  Hand input in the simulator uses synthetic joint data. Hardware validation,
  signing and App Store distribution are still pending.

- The [Vision Pro simulator check](development-plan.md#apple-vision-pro--ship-froxel-on-visionos)
  passed for brush edits, saving and reopening via the iPad UI on visionOS 27.2.
  Use XCTest without capturing the Mac pointer. Run the simulator alone
  under the shared build lock and shut it down before starting a build.

- The modifier save fix in `2770fcf` now also covers rotated instances.
- The [editor roadmap](editor-roadmap.md) and the
  [2026-12-15 audit](audit-2026-12-15.md) have no unchecked item. The
  [development plan](development-plan.md) proposes the next milestones.
  Its first two items, recovery for multiple documents and the VOX
  round-trip pass over older fixtures and a current project
  (`tests/vox_round_trip.rs`), are done (unreleased), and the benchmark
  repeat against 0.7.0 on the Mac and the moto g6 found no regression
  ([editor-benchmark.md](editor-benchmark.md)). The device and locale
  check is partly done (desktop in 23 languages, the moto g6 in English;
  three interface fixes came of it); the iPhone was not attached, so it
  stays open. The plan entry lists what is left.
- Recovery in 0.7.0 keeps one copy, since 0.8.0 one per document.
- `cargo test --offline --bin froxel` passes 1296 tests (9 ignored).
  `cargo clippy --offline --all-targets` is clean with Homebrew's clippy and
  with rustup's (`PATH=$HOME/.cargo/bin:$PATH`, the Android toolchain's).
- The moto g6 runs a release build of `9e7b3d5` (2026-12-16); the iPhone
  last ran `f21ee83`.

## Rules this machine adds

- One heavy build at a time on this machine, across every session and
  agent: run each `cargo build`, `cargo test`, `cargo apk`, iOS bundle,
  Godot export, or long render as
  `lockf -k "$HOME/.cache/one-build.lock" <command>`.
- Push only when the user says so, each time. Commit straight to `main`.
- Talk to the user in Russian; everything in the repository is English.
- Never run a plain `cargo clean`: `target/release/froxel` must survive
  (copy it aside, or delete only other parts of `target/`).
- Signing keys and store credentials live in `secrets/<platform>/`, which
  Git ignores. Never commit or print them.

## What changed in the last days

Newest first. Each commit message says why; the docs named hold the
details.

### Modifier sources kept on save (2026-12-15, docs/modifier-save-review.md)

- **Bug (release blocker).** An object whose modifier stack left no voxel
  (one voxel under Bevel 1) was not written: `save_scene` skipped objects
  without voxels, `pack_model` skipped new empty objects, and
  `modifiers::encode` silently dropped a stack without a transform id. The
  stack and its source were lost on save and in recovery copies; a sole
  such object made the save fail with "cannot save an empty grid".
- **Fix.** `write::writes_model` (voxels or a stack) decides which objects
  become models; `write::model_box` gives an empty object with a stack its
  resolved box, or one cell at its local origin. The model is empty (no
  dummy voxel), its transform is the box centre, so name, place, and box
  size survive. `MVMD` records the box minimum as the local minimum of an
  empty object, and `install` rebases the source against the loaded box
  minimum. `encode` now refuses a stack whose object has no transform node,
  so such a save fails before the old file is replaced. Ordinary empty
  objects are still left out.
- **Tests.** `tests/modifiers_tool.rs`:
  `a_stack_with_an_empty_result_survives_saving` (fresh scene and loaded
  graph, moved or not, second save), `a_sole_object_with_an_empty_result_survives_saving`,
  `an_empty_result_keeps_its_box_and_blank_objects_stay_out`;
  `src/state/recovery.rs` `recovery_keeps_a_stack_with_an_empty_result`
  (the real writer and reader); `src/state/vox/modifiers.rs`
  `a_stack_without_a_transform_node_stops_the_save`;
  `tests/audit_modifiers.py` `test_empty_result_keeps_its_stack` (CLI).
  `tests/stateful.rs` now drops only objects with no voxels *and* no stack
  before comparing a reopened document, so a lost stack fails it.
- `tests/mcp.rs` writes into a `tempfile::tempdir()` per test instead of
  fixed names under the temp folder (`froxel-mcp-variants`,
  `froxel-mcp-variants-roundtrip`, `froxel-mcp-frame-*`, and the fixed
  single-file paths), so parallel runs of the test binary do not collide.
  Other test files (`tests/edit.rs`, `export.rs`, `script.rs`, `state.rs`,
  `skin.rs`, `strand_tools.rs`, `trace.rs`, `face_uv.rs`, `remote.rs`) still
  use fixed temp file names.
- Docs: the roadmap's recipe line links the real
  `examples/library/Alpine.froxel.json`, sprite metadata is JSON or none,
  PyYAML is gone from its verification setup; `CHANGELOG.md` Unreleased no
  longer promises YAML recipes or metadata.
- Verified after fixing a test assertion that required Debug on Stack.
  997 Rust tests passed, 5 ignored. Two concurrent MCP test runs passed
  82 tests each. The release build passed all four modifier audits and
  seven asset library tests. An independent MCP check saved and reopened
  both fresh and loaded scenes twice. Disabling Bevel restored the voxel
  at world (4, 0, 0) with palette slot 2 in both.
- Follow-up: a new rotated instance with an empty modifier result lost
  its rotation on save. Preserve the model-space SIZE and pivot together
  with the rotation. The regression test rotated_empty_instance_keeps_its_frame
  checks two saves in both fresh and loaded scenes. The full Rust suite
  passed with 998 tests and 5 ignored.

### Editing speed on phones (2026-12-15)

Measured with the dense scene (one solid 128³ object, 2,097,152 cells) of
`tests/scene_benchmark.rs`, on an M4 Mac and on the moto g6
([editor-benchmark.md](editor-benchmark.md) has the tables).

| Commit | Problem | Fix | moto g6 before → after |
| --- | --- | --- | ---: |
| `5ad6c5c` | The undo checkpoint held the live map, so the first write of every stroke or tap copied the whole object. | A large object's checkpoint is a stand-in; the live cells log the first value of each changed cell, and the old map is rebuilt only when needed (`src/state/history.rs`, `Deferred`, `Slot`, `Cells::settle`). | edit frame 149 → 8.3 ms |
| `9830ccd` | The first edit after opening rebuilt all 512 mesh chunks: a fresh map has change-log id 0, and its first write began a log the chunk index had never seen. | A log begun at an unchanged map names that map (`Trace::from`, `Cells::trace_began_at`), and the chunk index reads on from it (`src/gpu.rs`, `ChunkIndex::update`). | first edit 1,282 → 8.9 ms |
| `8339cf1` | The unsaved-changes check behind the recovery copy (every 45 s) compared an edited object cell by cell on the window's thread, and the clean copy held a second map. | Each map keeps a running content digest (a wrapping sum of a 128-bit hash per cell, `Trace::digest`, `Cells::digest`); the clean copy (`history::Clean`) holds per-object stamps and digests, no cells. | check 535 → 0.045 ms; peak 393 → 325 MiB |
| `f21ee83` | The recovery writer shared the live maps for the whole write (about 1 s), so an edit meanwhile copied the object. | The writer copies the maps first and lets the shared ones go; a copy starts only after a second without a press or key, at most one interval late (`src/state/recovery.rs`, `QUIET`, `wake`). | shared window 1,047 → 119 ms |

`tests/scene_benchmark.rs` reports `editP50Ms`, `editMaxMs`, `unsavedMs`,
and `recoveryHoldMs` for these. Run it with
`FROXEL_BENCH_SCENE=dense cargo test --offline --release --bin froxel scene_benchmark -- --ignored --nocapture`
(scenes: `dense`, `sparse`, `objects`, `stroke`). On the phone, see
[Phones](#phones).

Things to know before touching `src/state/history.rs`:

- Every path that puts the pending checkpoint back must go through
  `Session::take_pending` (transaction failure, `recover_from_panic`,
  `cancel_stroke`); `commit` resolves the deferred objects itself.
- A `Cells` that leaves `session.objects` while a checkpoint is deferred
  must be dropped before the next `commit` (its `Drop` settles the old map
  into the slot). `remove_object` and `delete_object` take only the name
  for that reason.
- A write through `DerefMut` ends the journal and forgets the digest; prefer
  `insert` and `remove` on large maps.
- The history tests (`state::history::tests`), `tests/gpu_chunks.rs`
  `the_first_edit_after_opening_rebuilds_only_its_chunks`, and the recovery
  tests cover these paths.

### Recovery

- Multi-document recovery (2026-12-16, after 0.7.0): each document keeps
  one copy (`KEEP = 1`), named `recovery-<ns>-<id>-<name>.vox`. The id is
  the FNV-1a hash of a saved document's path, or a random number for each
  untitled one (`identity`, recomputed when `saved_epoch` changes; a
  recovered document takes its copy's id). A launch (`offered`) lists the
  newest intact copy of each document, at most 8 documents and 256 MiB,
  and deletes the rest. The picker shows name, local time and age;
  `Recovery::recover`, `defer`, and `delete` are what its buttons call, so
  the tests drive them. The plan entry lists the tests and limits.
- `f21ee83`, `8339cf1`: one recovery copy (`KEEP = 1`), the newest (the
  user's choice, 2026-12-15). The README section "Recover unsaved work"
  describes the current behaviour.
- `28ccc75`, `ac513e8`: the copy is written when a phone sends Froxel to
  the background (`App::suspended`, a patch in `vendor/eframe`, also on
  focus loss on Android and iOS). The moto g6 sends no `Suspended` on Home.
- `28ccc75`: returning from the background crashed on Android (an infinite
  viewport rect made a 4294967295-wide texture); `viewport::pixel_size` and
  a texture clamp in `gpu.rs` fix it.
- `b45f642`: recovery copies are locked with `flock` on Android, where
  `File::try_lock` is unsupported.
- `6641366`: `src/paths.rs` picks the support and documents folders each
  platform allows (iOS and Android had none writable before).

### Phone and desktop interface

- `65cd8c2`: the phone's Examples list is gone; the Model Library covers it.
  `examples/` stays in the repository (the library's frog, tests, docs).
- `3405787`: buttons with a well-known symbol are Phosphor icons
  (`src/icons.rs`, `icons::sized`), with the old label as hover text and
  accessible name. `tools/icon_font.py` rebuilds the font subset
  `assets/icons/Phosphor.ttf` from the glyphs `icons.rs` names (needs the
  full Phosphor 2.1.2 TTF from the npm package `@phosphor-icons/web`).
- `0577ebf`: full-screen pages (library, Sprite Studio, recovery) keep out
  of the iPhone notch (`mobile::reserve_safe_area`).
- `0cfd612`, `959388d`: the phone layout draws the desktop's own controls;
  an idle window draws no frames.
- `fb304f1`, `bcfd018`: the window is translated into 22 languages
  ([localization.md](localization.md)); a new window string goes through
  `tr!` and every `locales/*.tsv` (`sync_catalogs`, an ignored test, adds
  and drops entries).

### Tools and other

- `4143583`: `froxel mcp --connect` takes `HOST:PORT` or a bare port.
- `148b235`: clippy fixes for rustup's older clippy.
- `1845614`: modifier stack changes evaluate on a worker thread.
- `b55597e`: Froxel writes JSON only (no YAML sprite metadata or recipes).

## Known trade-offs, not bugs

- Opening a large file computes the content digest once (about 0.1 s for
  2M cells on the moto g6).
- Two runs editing the same saved file share one recovery identity; the
  later copy replaces the earlier at the next launch.
- The recovery writer still shares the maps for the time of its own copy
  (119 ms on the moto g6); an edit in that window copies the object once.

## Phones

Devices attached to this Mac: a moto g6 (armv7,
Android 9, the slowest target) and an iPhone (`xcrun devicectl list devices`;
it must be unlocked).

Android release APK, installed on the phone:

```sh
export PATH="$HOME/.cargo/bin:/opt/homebrew/opt/openjdk@17/bin:$PATH" \
  JAVA_HOME=/opt/homebrew/opt/openjdk@17 \
  ANDROID_HOME=$HOME/Library/Android/sdk \
  ANDROID_NDK_ROOT=$HOME/Library/Android/sdk/ndk/29.0.14206865 \
  CARGO_APK_RELEASE_KEYSTORE=$PWD/secrets/android/froxel-upload.keystore \
  CARGO_APK_RELEASE_KEYSTORE_PASSWORD="$(cat secrets/android/froxel-upload.keystore.password)"
CARGO_NET_OFFLINE=true lockf -k "$HOME/.cache/one-build.lock" \
  python3 tools/public_build.py apk build --lib --features android-lib --release
KEYSTORE=$CARGO_APK_RELEASE_KEYSTORE KEYSTORE_PASSWORD=$CARGO_APK_RELEASE_KEYSTORE_PASSWORD \
  packaging/android/apk.sh
adb install -r target/release/apk/froxel-store.apk
```

The release APK is not debuggable: `adb run-as` cannot reach its data, so
recovery copies are managed from the app itself. `adb shell input tap X Y`
and `adb exec-out screencap -p > shot.png` drive and read the screen
(1080 x 2160). `adb shell setprop debug.froxel.frame_stats 1` and
`adb logcat -s froxel` report window frame times
([editor-benchmark.md](editor-benchmark.md), "Frame times on a device").

The benchmark on the phone itself (a test binary, no APK):

```sh
NDK=$HOME/Library/Android/sdk/ndk/29.0.14206865/toolchains/llvm/prebuilt/darwin-x86_64/bin
PATH="$HOME/.cargo/bin:$PATH" \
CC_armv7_linux_androideabi=$NDK/armv7a-linux-androideabi24-clang \
AR_armv7_linux_androideabi=$NDK/llvm-ar \
CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER=$NDK/armv7a-linux-androideabi24-clang \
CARGO_PROFILE_RELEASE_DEBUG=0 lockf -k "$HOME/.cache/one-build.lock" \
  cargo test --offline --release --target armv7-linux-androideabi --bin froxel --no-run
adb push target/armv7-linux-androideabi/release/deps/froxel-<hash> /data/local/tmp/froxel-bench
adb shell "cd /data/local/tmp && chmod 755 froxel-bench && \
  FROXEL_BENCH_SCENE=dense ./froxel-bench scene_benchmark --ignored --nocapture"
adb shell rm /data/local/tmp/froxel-bench
```

iPhone development build:

```sh
TARGET=aarch64-apple-ios PROFILE=release lockf -k "$HOME/.cache/one-build.lock" \
  packaging/ios/bundle.sh
IOS_SIGN_IDENTITY=<identity> IOS_PROFILE=<development .mobileprovision> \
  IOS_DEVICE=<device id> tools/ios_device.sh
```

`tools/ios_device.sh` explains its variables. The development profile is
under `~/Library/Developer/Xcode/UserData/Provisioning Profiles/`.

Desktop: `cargo run` opens the editor; `./target/debug/froxel --control
PORT` with `froxel mcp --connect PORT` drives it over MCP (sockets need a
sandbox that allows them).

## Pitfalls met recently

- A stale `target/release` build of `vendor/eframe` once stayed "Fresh"
  after the `suspended` hook was added, and the release build failed with
  "method `suspended` is not a member of trait `eframe::App`". Deleting
  `target/release/.fingerprint/eframe-*` and `target/release/deps/libeframe-*`
  forced the rebuild.
- `target/debug` grows past 20 GiB; when the disk fills, it can be deleted
  (under the build lock), keeping `target/release/froxel`.
- Editing sources while a build runs leaves it unclear which version went
  into that build; rebuild after the change before checking on a device.
