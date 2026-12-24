# 0.9.0 release checklist

The browser version, Save As with a folder on phones and tablets, Android
files where a file manager shows them, and fixes. The changes are in
[CHANGELOG.md](../CHANGELOG.md).

## Before the draft

- [x] No open issues or pull requests (2026-12-24); the winget fork is synced.
- [x] Version 0.9.0 (store build 90099) in every file `tools/sync_versions.py`
  writes, the lockfile, the Linux metainfo, and the F-Droid What's new.
- [x] Tests (1296), Clippy, the browser check, `cargo fmt --check`, the privacy
  checks, and the bridge, MCP reload, Godot, modifier, and asset library checks.
- [ ] The first Windows build with the Visual C++ runtime linked in.

## Not checked

- [ ] The move of a user's files on Android 7 to 10 to
  `Android/data/com.lonje.froxel/files/Documents`: only its unit tests ran, on
  a Mac. The owner chose to release without a run on such a device
  (2026-12-24).
- [ ] A real iPhone or Android phone with 0.9.0.

## Delivered

- [ ] GitHub, the package catalogs, itch.io, and the browser version.
- [ ] App Store (iPhone and iPad) and Google Play.
- [ ] Mac App Store: waits until Apple has reviewed 0.7.0.
- [ ] Microsoft Store: waits until 0.6.0 is out.
- [ ] Froxel Space: waits until Apple has reviewed 0.8.2.
