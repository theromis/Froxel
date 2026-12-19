# 0.8.0 release checklist

Prepared 2026-12-17 from [releasing.md](releasing.md), against `main` after
`307d562`. Verification is done here; the version change, the release run,
store submission, and publication are separate steps, each with the owner's
go-ahead. Version 0.8.0 was set and the draft release run dispatched on 2026-12-17; nothing is published.

## Verified

- [x] GitHub check: no open issues and no open pull requests in
  `theromis/Froxel` (both `gh api` commands exited 0 with no rows). Repeat it
  before the version change, before dispatch, and before publication.
- [x] Privacy: `python3 tests/privacy.py` and `python3 tools/privacy.py`
  pass. The second found the private infrastructure repository named twice
  in the Froxel Space section of `releasing.md`; reworded.
- [x] Versions: `python3 tools/sync_versions.py --check` says 0.7.0 is in
  step everywhere (Godot, Blender, `server.json`, `.claude-plugin/plugin.json`, the
  Dockerfile, Xcode for iOS and Froxel Space).
- [x] Tests: `cargo test --bin froxel` (1223 passed), `cargo clippy
  --all-targets` with and without `--features tabletop`, `cargo fmt --check`.
- [x] Packaged add-ons: `tests/bridge_protocol.py`, `tests/bridge_live.py`,
  `tests/mcp_reload.py`, and with Godot 4.8 `tests/bridge_godot.py` (bakes,
  variants, the tileset MeshLibrary) and `tests/sprites_godot.py`.
- [x] Release notes: the `Unreleased` section of `CHANGELOG.md`, reviewed.
  Two Froxel Space entries that disagreed (prototype, App Store app) are one
  entry now, and a fix for `MVAN` version 4, which no release has written,
  is gone from the notes.
- [x] F-Droid What's new: `fastlane/metadata/android/en-US/changelogs/80099.txt`
  (465 characters of 500), for `version_code` 80099.
- [x] Store description: `full_description.txt` gains a Build scenes section
  (the library, linked copies, terrain and scattering).

## Upgrade paths

Checked with `v0.7.0` built from its tag, through MCP on both sides.

- [x] 0.7.0 to 0.8.0: a 0.7.0 file with a rig, a bound part, a clip, and a
  connector reopens with the same objects, bones, world positions, markers
  in world cells, and clip (read as `linear`). A part whose cells sat away
  from its origin is rebased to its own corner with its position moved to
  match, as `.vox` reading has done before.
- [x] 0.8.0 to 0.7.0: a 0.8.0 file with linked copies, a parent, and a
  smooth clip opens in 0.7.0 with its voxels, objects, and bones; the links,
  the parent, and the smooth clip are gone, with no warning. Linear clips
  survive, since 0.8.0 writes `MVAN` version 4 only for Step or Smooth. The
  notes say so under Changed.

## Version change (needs the go-ahead)

1. Repeat the GitHub check.
2. `Cargo.toml` `version = "0.8.0"` and `version_code = 80099`, and the
   `froxel` entry of `Cargo.lock`.
3. Move `Unreleased` in `CHANGELOG.md` under `## 0.8.0 – <date>`.
4. `<release version="0.8.0" date="<date>">` at the top of `<releases>` in
   `packaging/linux/com.lonje.Froxel.metainfo.xml`.
5. Sync the winget fork ([winget](releasing.md#winget)). Done
   2026-12-18: `gh repo sync theromis/winget-pkgs`, 0 commits behind.
6. `python3 tools/sync_versions.py`, then `--check`; commit and push.
7. `gh workflow run release.yml` without `-f version`.

## Platforms

Draft v0.8.0 comes from [run 50429453809](https://github.com/theromis/Froxel/actions/runs/50429453809)
on `8d95bdb` (2026-12-18): 20 files and `SHA256SUMS.txt`, every checksum
verified after download. The privacy check is clean on the executables of the
`.zip`, `.tar.gz`, and `.apk` files; the `.deb`, `.rpm`, and `.dmg` were not
unpacked.

| Platform | Release step | State |
| --- | --- | --- |
| macOS | `.dmg`, `.zip` from the release run; signing secrets | built; signed, notarized, starts with `--version` |
| Mac App Store | `store-0.8.0-macos` artifact, `upload-stores` | built, not uploaded |
| Windows | x64, x86, arm64 `.zip`; Microsoft Store bundle; winget, Scoop, Chocolatey | built, not run |
| Linux | `.tar.gz`, `.deb`, `.rpm`; apt, COPR, OBS, AUR, Snap, Flathub, Homebrew | built, not run |
| FreeBSD | `.tar.gz` | built, not run |
| Android | `.apk`; Google Play bundle; F-Droid, Amazon, Galaxy Store | runs on a moto g6 (below), not uploaded |
| iOS | `.ipa`; App Store Connect with `upload-stores` | built, not uploaded |
| Froxel Space | `vision-store=true`; `submit-review` for its first review | built, not uploaded |
| Godot | `godot-addon.zip`, `godot-assetlib.zip` | packaged |
| Blender | `blender-addon.zip` (Blender 4.2 LTS) | packaged |
| itch.io, Steam | after the GitHub release | not run |

## On the moto g6

The draft's `.apk` on a moto g6 (Android 9, `armeabi-v7a`), 2026-12-18:

- [x] Installs over 0.7.0; the saved file and the recovery copies 0.7.0 left
  are still there.
- [x] Draw, undo, save under a free name (the existing file is untouched),
  restart, reopen.
- [x] Library: insert a model. Object mode: the inserted part is selected.
- [x] Unsaved work is offered, and recovers, after a forced stop.
- [x] No crash in the log. An idle window draws no frames.
- [x] Render mode no longer stops the window. On the first draft (`86e9ead`)
  the first switch in each launch took one update of 15 s; with the shaders
  built off the window's thread (`b8177f1`) the longest was 0.3 to 0.95 s in
  two launches, and the menu opened and closed meanwhile.
- [x] On the final draft (`8d95bdb`) the edit view stays at "0 / 16", where the
  untraced rows were black.
- [ ] The final draft's change from the edit view to the first whole sample was
  seen on the Mac, not yet on the phone: another app took the screen.

## Not tested

- Physical devices: the 0.8.0 build has not run on an iPhone or Apple
  Vision Pro (Froxel Space is tested in the simulator only;
  its keyboard shortcuts are unverified). The plan's device item stays open.
- Store screenshots for Android, iOS, and macOS show 0.7.0's screens; the
  scene tools are not in them yet.
