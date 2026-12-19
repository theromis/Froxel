# 0.8.1 release checklist

A patch on 0.8.0: the light of new scenes, the phone's Sun sheet, and the
iOS 27 SDK. The changes are in [CHANGELOG.md](../CHANGELOG.md).

## Before the draft

- [x] No open issues or pull requests; the winget fork is in step.
- [x] Version 0.8.1 (store build 80199) in every file `tools/sync_versions.py`
  writes, the lockfile, the Linux metainfo, and the F-Droid What's new.
- [x] Tests (1227), Clippy (also with `tabletop`), `cargo fmt --check`, the
  privacy checks, and the bridge and MCP reload checks.

## Checked

- [x] iPhone 17 simulator, iOS 26.5, app built with the iOS 27.3 SDK: the
  starter tree renders with lit and shaded faces and a shadow, and the Sun
  sheet's azimuth turns the light.
- [x] iOS 27 simulator in CI: the app opens and stays open
  ([run 50455523957](https://github.com/theromis/Froxel/actions/runs/50455523957)).
- [x] The draft's 20 files match `SHA256SUMS.txt`
  ([run 50457969639](https://github.com/theromis/Froxel/actions/runs/50457969639)).

## Delivered

- [x] GitHub, Homebrew, Scoop, Snap, COPR, apt, the MCP Registry, and itch.io
  (2026-12-19); winget and Chocolatey wait for their moderators.
- [x] App Store Connect (iPhone and Mac, both processed) and Google Play's
  internal track as a draft, without review
  ([run 50467943139](https://github.com/theromis/Froxel/actions/runs/50467943139)).
- [ ] Microsoft Store: refused while 0.6.0 is still being released.
- [x] Google Play: build 80199 released to all users and internal testers on
  2026-12-19, which sends it to Google's review. The API does not show the
  review's state.
- [x] App Store (iPhone and iPad): submitted for review on 2026-12-19 with the new
  screenshots; released automatically once approved.
- [ ] Mac App Store: waits until Apple has reviewed 0.7.0.

## Checked after the release

- [x] Android 14 emulator at a phone's 1080 x 2160 (2026-12-19), with an arm64
  release APK built from `main`, which is 0.8.1 plus the two unreleased layout
  fixes, not the store's own file: start, draw, undo, Render with the sun's
  shadow, the Sun sheet, Save Render, recovery after a kill, save, reopen after
  a restart, background and back, the Model Library, the language list, and
  Render's buttons in German. No crash. The only arm64 image on this Mac is
  Android TV's: boot it in landscape and then set `adb shell wm size 1080x2160`
  and `wm density 420`; its system shell crashes in a loop when it starts in
  portrait and blanks the screen. Not covered: armv7.
- [x] Upgrade on that emulator (2026-12-19): 0.7.0 built from its tag, a file
  saved, a stroke left unsaved, the new APK installed over it. The unsaved copy
  was offered and recovered whole; `Tree.vox` opened with its 683 voxels and
  old palette, and rendered.

## Not checked

- [ ] A real iPhone, Android phone, or Apple Vision Pro with 0.8.1.
- [ ] Store screenshots on the Mac App Store and Google Play still show 0.7.0. The App
  Store's new ones went in with 0.8.1; the Mac App Store's wait in
  [fastlane/screenshots-next](../fastlane/screenshots-next/README.md); Google
  Play's are in `fastlane/metadata/android/en-US/images/` and not yet sent.
