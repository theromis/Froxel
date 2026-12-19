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

## Not checked

- [ ] A real iPhone, Android phone, or Apple Vision Pro with 0.8.1.
- [ ] Store screenshots still show 0.7.0.
