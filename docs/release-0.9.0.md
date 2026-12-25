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
- [x] The Windows builds (x64, x86, arm64) import no Visual C++ runtime. Not
  started on a clean Windows.
- [x] The draft's files match `SHA256SUMS.txt`; the Mac app is notarized, and
  the APK has the signing key of 0.8.1
  ([run 51639038339](https://github.com/theromis/Froxel/actions/runs/51639038339)).

## Not checked

- [ ] The move of a user's files on Android 7 to 10 to
  `Android/data/com.lonje.froxel/files/Documents`: only its unit tests ran, on
  a Mac. The owner chose to release without a run on such a device
  (2026-12-24).
- [ ] A real iPhone or Android phone with 0.9.0.

## Delivered

- [x] GitHub, Homebrew, Scoop, Snap, COPR, openSUSE, apt, the MCP Registry,
  itch.io, Chocolatey, and the browser version (2026-12-24). The first Pages
  deployment failed on GitHub's side ("No artifacts named github-pages"); a
  second run of `linux-repos.yml` with `channels=apt` went through.
- [ ] winget: its validation failed, because 0.9.0 ends at its start on 32-bit
  Windows and in the arm64 validation ([releasing.md](releasing.md), winget).
  It needs the next release.
- [x] The live browser page passes the five editor checks of
  `tests/web_page.py`, and the apt packages match `SHA256SUMS.txt`.
- [x] Google Play: build 90099 sent to the internal and production tracks
  (2026-12-24), which sends it to Google's review.
- [x] App Store (iPhone and iPad): submitted for review on 2026-12-24;
  released automatically once approved.
- [ ] The iOS simulator zip is not among the release's files: GitHub had no
  free runner with Xcode 27 for the first two tries, and the owner chose not
  to wait.
- [ ] Mac App Store: build 90099 is in App Store Connect; its review waits
  until Apple has reviewed 0.7.0.
- [ ] Microsoft Store: waits until 0.6.0 is out.
- [ ] Froxel Space: waits until Apple has reviewed 0.8.2.
