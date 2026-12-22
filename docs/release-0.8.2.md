# 0.8.2 release checklist

A patch on 0.8.1, made for Froxel Space: Apple rejected its 0.8.0 on
2026-12-22 (2.1(a)) because a picked model did not show. The changes are in
[CHANGELOG.md](../CHANGELOG.md).

## Before the build

- [x] No open issues or pull requests (2026-12-22).
- [x] Version 0.8.2 (store build 80299) in every file `tools/sync_versions.py`
  writes, the lockfile, the Linux metainfo, and the F-Droid What's new.
- [x] `cargo fmt --check`, `tests/privacy.py`, `tools/privacy.py`.
- [x] The full test suite with the `tabletop` feature: 1230 passed, 8 ignored.

## Froxel Space

- [x] Release build for the device, visionOS 27.3 SDK, minimum visionOS 26.0,
  signed for the App Store; the signature, bundle ID, version, and build number
  checked in the packed IPA (2026-12-22).
- [x] In the simulator, before the version number was raised (the code is the
  same): a second model with the table closed and open, "Save first",
  "Discard changes", leaving the table and coming back, recovery after a
  relaunch, and the scripted self-test.
- [ ] A real Apple Vision Pro.
- [ ] A file of one's own through "Open…".
- [x] The build delivered to App Store Connect and sent to review
  (2026-12-22).

## Other platforms

- [ ] GitHub issues and pull requests checked again before the dispatch and
  before publication.
- [ ] Release workflow, stores, and package catalogs.
