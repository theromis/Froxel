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
- [ ] Review for the App Store and the Mac App Store.

## Not checked

- [ ] A real iPhone, Android phone, or Apple Vision Pro with 0.8.1.
- [ ] Store screenshots still show 0.7.0. New ones of 0.8.1 for the App Store
  and the Mac App Store wait in
  [fastlane/screenshots-next](../fastlane/screenshots-next/README.md); Google
  Play's are in `fastlane/metadata/android/en-US/images/` and not yet sent.
