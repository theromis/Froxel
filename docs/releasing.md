# Releasing

## GitHub check

Before changing version files or generating any release or prerelease build,
check all open issues and pull requests on GitHub, including drafts, across
all branches and milestones. Run both commands and check their exit status.

```sh
gh api --paginate 'repos/theromis/Froxel/issues?state=open&per_page=100' --jq '.[] | select(has("pull_request") | not) | [.number, .title, .html_url] | @tsv'
gh api --paginate 'repos/theromis/Froxel/pulls?state=open&per_page=100' --jq '.[] | [.number, .title, .html_url] | @tsv'
```

Review each item, including comments, review threads and failing checks.
Fix the reported problems, test the fixes and resolve each PR on its merits.
Never close an item just to empty the list. Obtain any required approvals
for GitHub actions. If a decision or permission is missing, keep the release
blocked and report the affected links.

Proceed only when both commands succeed and return no rows. Repeat both
checks immediately before dispatching the release workflow and before
publishing. If new work appears, resolve it and rebuild with the fixes.

## Source and binary privacy

Run `python3 tests/privacy.py` and `python3 tools/privacy.py` before packaging.
For local distribution builds use `python3 tools/public_build.py build --release --locked --bin froxel`
from the repository root. The wrapper remaps Rust source prefixes and checks
the executable before signing. A plain Cargo invocation bypasses this check.
Use `python3 tools/privacy.py PATH` to inspect an existing executable or APK.
The release workflow checks each Rust target before packaging. Third-party
libraries, store metadata and signed installers still need separate review.

For an audit, fetch all branches and tags in a full clone and run
`python3 tools/privacy.py --history`. This read-only report counts distinct
Git objects by category, not occurrences. Historical matches cause a nonzero
exit. Git author and committer fields and automatic Claude co-author
trailers are expected attribution and excluded from findings. File contents
remain subject to the checks. Only the specific plugin references listed in
`tools/privacy.py` are exempt from the assistant text check.

## Prepare the version

Before a release, move the `Unreleased` entries in `CHANGELOG.md` under the
new version and set `version` in `Cargo.toml`. Then run

```sh
python3 tools/sync_versions.py
```

which copies that version into the Godot `plugin.cfg`, the Blender
`blender_manifest.toml` and `bl_info`, `server.json`, the Claude Code
`.claude-plugin/plugin.json`, and the `Dockerfile`'s default
`FROXEL_VERSION`. The `addons` job runs it with `--check` and fails when one
is behind.

For Android, also set `version_code` under `[package.metadata.store]` in
`Cargo.toml` to `packaging/build_number.sh <version>`, and for a release
(not a prerelease) write its What's new for F-Droid, 500 characters at
most, to `fastlane/metadata/android/en-US/changelogs/<version_code>.txt`.
The `Version` job fails without them ([F-Droid](#f-droid)).

`.github/workflows/release.yml` builds every platform. It runs only on request:

```sh
gh workflow run release.yml                      # version from Cargo.toml
gh workflow run release.yml -f version=0.1.0-rc.1
gh workflow run release.yml -f draft-release=false  # artifacts only
gh workflow run release.yml -f upload-stores=true   # also App Store Connect and Google Play
```

It builds macOS universal (`.dmg`, `.zip`), Windows x64, x86 and arm64
(`.zip`), Linux x86_64, aarch64 and riscv64 (`.tar.gz`, `.deb`, `.rpm`) and FreeBSD
x86_64 (`.tar.gz`), Android (`.apk`, arm64 and armv7) and iOS (`.ipa` for devices, a
zipped `Froxel.app` for the simulator), and the browser version (`web.zip`,
[web.md](web.md)), then creates or updates the draft release `v<version>`
with a `SHA256SUMS.txt`. It also zips the Godot plugin (`godot-addon.zip`,
and `godot-assetlib.zip` for the Asset Library) and builds the Blender
extension (`blender-addon.zip`) with Blender 4.2 LTS.
The Android App Bundle, an App Store-signed ipa, and the Mac App Store pkg are
workflow artifacts named `store-<version>-android`, `store-<version>-ios`, and
`store-<version>-macos`, not release files; see [Store builds](#store-builds).
The Microsoft Store bundle is `store-<version>-windows`; see
[Windows channels](#windows-channels).
The Linux x86_64 and aarch64 builds run in an AlmaLinux 8 container, so they
need only glibc 2.28; riscv64 is cross-compiled on Ubuntu 24.04 (glibc 2.39).
`packaging/linux/package.sh` makes the three Linux files from a built binary
and reads the minimum glibc for the package dependencies from it.
The release notes are the version's section of `CHANGELOG.md`; without one,
GitHub generates them from the commits.

For a release (not a prerelease), also add
`<release version="<version>" date="YYYY-MM-DD">` at the top of `<releases>` in
`packaging/linux/com.lonje.Froxel.metainfo.xml`: Flathub, GNOME Software, and
KDE Discover read it, and the `Version` job fails without it
([Linux channels](#linux-channels)).

## Open Image Denoise

`release.yml` runs `tools/fetch_oidn.py`, which downloads the official Open
Image Denoise release (pinned version and SHA-256 in the script) and copies
the CPU device's libraries into every build OIDN has an official release
for, and builds it from source for those that have none, Linux aarch64,
Windows arm64, and (with `mobile-oidn`) Android and iOS:

- the macOS app's `Contents/Frameworks`, Developer ID and Mac App Store
  alike (universal, lipo'd, each signed before the app; the licences go to
  `Contents/Resources`);
- beside `froxel.exe` in the Windows x64 and arm64 zips and MSIX packages
  (`msix.ps1 -Oidn` for x64, `-OidnPackage <folder>` for arm64), so the
  Microsoft Store bundle has it too;
- `lib/` in the Linux x86_64 and aarch64 tarballs, and `/usr/lib/froxel/lib`
  in their deb and rpm (the folder keeps the name `lib`, which the
  libraries' RPATH `$ORIGIN/../lib` needs; the rpm neither provides nor
  requires their sonames);
- only with the release's `mobile-oidn` input (off by default: it adds
  about 50 MB per architecture to a phone app), `lib/<abi>/` beside
  `libfroxel.so` in the Android APK and the Play bundle, for arm64-v8a and
  armeabi-v7a (`packaging/android/oidn.sh`, called by `apk.sh` and
  `bundle.sh` when `OIDN_ANDROID` names the builds), with the licences in
  `assets/licenses/oidn/`, and `Frameworks/OpenImageDenoise.framework` in the
  iOS app (`OIDN_IOS`, below).

`tools/build_oidn.py` is the source build: OIDN's CPU device with the ISPC
and oneTBB versions OIDN's own `scripts/build.py` names (each download
pinned by SHA-256 in the script), installed as the official archives lay it
out (`OIDN_ZIP_MODE`), then checked to be aarch64 code. The Linux aarch64
job builds it in its AlmaLinux 8 container (GCC 8, so glibc 2.28 as the
binary), and the Windows arm64 job, which runs on a `windows-11-arm` runner
for this, with MSVC and the x64 ISPC under emulation. Each job caches the
result under a key of the script's hash, so it builds once per change of
the script; `tools/fetch_oidn.py --package oidn-build` installs it from
there. A cold build (a cache miss) takes about a minute in the Linux job and
four in the Windows one (`windows-11-arm`: 3 min 48 s, oneTBB and OIDN with
MSVC); a cache hit restores it in a second. The Windows build copies
`tbb12.dll` from its oneTBB itself, since `OIDN_INSTALL_DEPENDENCIES` installs
oneTBB only on Linux.

The channels built from those files carry it on: Steam and itch.io (the
zips and the tarball), winget, Scoop, and Chocolatey (the zips), the
Homebrew cask (the dmg), and the COPR/openSUSE rpm, the AUR package, the
Homebrew Linux formula, Gentoo, and the Snap, which install each tarball's
`lib/` to `lib/froxel/lib` (the Snap to its `lib/`), x86_64 and aarch64
alike. The Flatpak builds from source: for x86_64 it takes the same official
archive as an `oidn` module (its URL and digest must follow
`tools/fetch_oidn.py`), and for aarch64 the `ispc`, `onetbb`, and
`oidn-source` modules build what `tools/build_oidn.py` builds, from the same
URLs and digests (`tests/denoise.rs` checks both; about 45 s on Flathub's
SDK). Nix depends on nixpkgs' `openimagedenoise`: its wrapper puts the
library on `LD_LIBRARY_PATH` on Linux and sets `FROXEL_OIDN` (unless the
user has) to its dylib on macOS; `nix.yml` runs `tools/check_oidn.py` on both.

For Android, `tools/build_oidn.py --platform android-arm64` and
`android-armv7` cross-compile the same sources with the NDK (the release
job's NDK, `ANDROID_NDK_ROOT`), `ANDROID_STL=c++_shared` (the NDK's
`libc++_shared.so` goes beside the libraries), and the ISPC of the machine
that builds (Linux x86_64 on CI, or macOS arm64). OIDN 2.5.1 does not build
or run there as released, so it first applies `tools/oidn/android.patch`
(Bionic has no `pthread_setaffinity_np`; the NDK names libraries without a
version, so the device module must be looked up by its plain name; ISPC
needs `--target-os=android`) and for armv7 `tools/oidn/arm32.patch` (OIDN
refuses 32-bit platforms). They are RenderKit/oidn#309 and #310: delete them
and their names in `ANDROID` once an OIDN release has them. oneTBB links with
`-Wl,--undefined-version` for the NDK's lld. The libraries are stripped and
16 KB aligned; each architecture is about 49 MB (47 MB compressed, almost all
OIDN's weights). The Android job caches both builds under the hash of the
script and the patches; a cold build is about half a minute per ABI on a
Mac. A Moto G(6) (armv7, Snapdragon 450) denoises 640 × 480 in 7.5 s and
320 × 240 in 1.9 s; the result matches the Linux aarch64 build exactly.
F-Droid builds without them (its recipe does not set `OIDN_ANDROID`; ISPC
would have to be built from source there).

For iOS, `tools/build_oidn.py --platform ios-arm64` and `ios-arm64-simulator`
build on an arm64 Mac with Xcode. An iOS app embeds frameworks, not loose
libraries, so OIDN (`OIDN_STATIC_LIB`, the CPU device and the Metal one, which
OIDN uses on an A13 or newer), and oneTBB are built static and linked into one
`OpenImageDenoise.framework` that exports the `oidn*` API only (about 51 MB;
it also links Accelerate and the Metal frameworks). The Metal shaders need
Xcode's Metal toolchain, a separate download (`xcodebuild -downloadComponent
MetalToolchain`, about 840 MB), which the iOS job fetches only when its cache
of the two builds misses. It applies `tools/oidn/ios.patch` (ISPC targets iOS,
RenderKit/oidn#311) and `android.patch`. ISPC has no simulator target: for
the simulator a wrapper makes ISPC emit LLVM bitcode and clang compiles it
for `arm64-apple-ios16.0-simulator`. `packaging/ios/bundle.sh` copies the
framework into `Frameworks/` and the licences into `licenses/oidn/` when
`OIDN_IOS` names the builds; the job signs the framework before the app and
checks both the ipa and the simulator app for it. Both mobile builds run
only with `mobile-oidn`; without it the jobs neither build nor download them.

`tools/check_oidn.py` renders the frog with `denoiser: "oidn"` and fails the
job if the library does not load: for the macOS app, the Windows x64 and
arm64 zips, the x86_64 and aarch64 tarballs, the unpacked deb and rpm, the
installed x64 and arm64 MSIX (`msix_check.ps1`, each on a runner of its
architecture), and, inside the sandbox, the ad-hoc Mac App Store app.
Froxel loads the library at run time (`src/denoise.rs`), so the builds OIDN
does not support (Linux riscv64, Windows x86, FreeBSD) and the apps that
leave it out (Android and iOS without `mobile-oidn`, and F-Droid) still
start and use the edge filter, or a system OIDN when one is installed. The
browser version always uses the edge filter. To
move to a new OIDN, change `VERSION` and the digests in `tools/fetch_oidn.py`
(the release page lists them) and the `oidn` module of
`packaging/flatpak/com.lonje.Froxel.yml`, and `VERSION`, the source digest,
and the ISPC and oneTBB versions its `scripts/build.py` names in
`tools/build_oidn.py` (`tests/denoise.rs` checks the two scripts name one
version).

## macOS signing

The macOS app (`com.lonje.froxel`) and its dmg are signed with Developer ID,
notarized, and stapled when these repository secrets are set. Without them the
app has an ad-hoc signature and Gatekeeper blocks the first launch. Android and
iOS have their own secrets, below. Windows, Linux, FreeBSD, and browser builds
are not signed; see
[CODE_SIGNING.md](../CODE_SIGNING.md).

| Secret | Value |
|---|---|
| `MACOS_CERTIFICATE` | The Developer ID Application certificate and its private key as a `.p12`, base64: `base64 -i froxel.p12 \| pbcopy` |
| `MACOS_CERTIFICATE_PASSWORD` | The password the `.p12` was exported with |
| `APPLE_API_KEY` | The text of the App Store Connect API key, `AuthKey_<id>.p8` |
| `APPLE_API_KEY_ID` | That key's ID |
| `APPLE_API_ISSUER_ID` | The Issuer ID shown above the key list |

The certificate comes from Certificates, Identifiers & Profiles in the Apple
Developer account (Developer ID Application, created by the Account Holder).
The API key comes from App Store Connect, Users and Access, Integrations, Team
Keys, with the Developer role.

## Mac App Store

Set up on 2026-11-20 through the App Store Connect API: the Mac Installer
Distribution certificate `44N4TNRZPJ` (expires 2027-11-20), the profile
`H79LZWF5F8` "Froxel Mac App Store" with the Apple Distribution certificate
`39LYAR27BK`, both identities in `MAS_CERTIFICATE` (and
`secrets/macos/mas-certificates.p12`), and the macOS version 0.3.4 with its
description, two 1440x900 screenshots, and review notes. Build 30499 (0.3.4)
was submitted on 2026-11-20 and rejected on 2026-11-21 for winit's private
`CGSSetWindowBackgroundBlurRadius` (2.5.1) and the `network.server`
entitlement (2.4.5); both are gone, and the same version, renamed 0.3.5 with
build 30599, was resubmitted that day. China mainland is
off in the app's availability (it would need a security assessment and an
AIGC filing there). A store-signed app is killed when it is started before
Apple re-signs it, so the job checks it with `codesign --verify` instead of
running it.

The `Mac App Store` job builds a second, sandboxed `Froxel.app` on `macos-26`
with `packaging/macos/appstore.sh`: the same universal binary and bundle id
`com.lonje.froxel`, the App Sandbox entitlements in
`packaging/macos/Froxel.entitlements` (user-selected files read-write,
and app-scoped bookmarks; no network entitlements, so `--control`, `froxel mcp`
`--connect` and `--launch`, and the bridge fail with a hint to use the dmg or
Homebrew build), the profile's application and team identifiers,
`CFBundleVersion` from `packaging/build_number.sh`,
`LSApplicationCategoryType` graphics-design, `ITSAppUsesNonExemptEncryption`
false, an asset catalog icon, and the privacy manifest. `productbuild` wraps
it in `froxel-<version>-macos.pkg`, signed with the installer identity, the
`store-<version>-macos` artifact. Without the secrets the app is ad-hoc signed,
still sandboxed, and checked with `--help`; no pkg is made and the artifact is
empty. The Developer ID dmg is not sandboxed and does not change.

| Secret | Value |
|---|---|
| `MAS_CERTIFICATE` | One `.p12` with two identities and their private keys, base64: an Apple Distribution (or 3rd Party Mac Developer Application) and a Mac Installer Distribution (or 3rd Party Mac Developer Installer) certificate. Select both in Keychain Access and export them together. |
| `MAS_CERTIFICATE_PASSWORD` | The password the `.p12` was exported with |
| `MAS_PROVISIONING_PROFILE` | A Mac App Store Connect profile for `com.lonje.froxel` made with that Apple Distribution certificate, base64: `base64 -i Froxel.provisionprofile \| pbcopy` |

The iOS `IOS_CERTIFICATE` may hold the same Apple Distribution certificate;
the Developer ID certificate signs neither.

With `upload-stores`, the `Mac App Store upload` job validates and uploads the
pkg with `xcrun altool` and the `APPLE_API_KEY` secrets, like the iOS ipa. With
`submit-review`, it runs `tools/asc_release.py --platform MAC_OS` with the
`ASC_RELEASE_KEY` secrets ([Store builds](#store-builds)): the macOS version
of the same app record is edited and submitted on its own, so a macOS
rejection does not hold back iOS. iOS and macOS builds of one version share the
build number; App Store Connect keeps them apart by platform.

One-time setup:

1. Certificates, Identifiers & Profiles: in the explicit App ID
   `com.lonje.froxel`, keep the capabilities the iOS app has; the sandbox
   needs no capability there.
2. Certificates: create a Mac Installer Distribution certificate (and an
   Apple Distribution one if the iOS one is not to be shared). Install both,
   then export them together as the `MAS_CERTIFICATE` `.p12`.
3. Profiles: create a Mac App Store Connect profile (Distribution, macOS) for
   `com.lonje.froxel` with the Apple Distribution certificate, download it,
   and store it as `MAS_PROVISIONING_PROFILE`.
4. App Store Connect: open the existing Froxel app, Add Platform, macOS. Fill
   in the macOS version's screenshots (at least one at 1280x800 or larger),
   description, and App Privacy (already done for iOS: no data collected); in
   App Review Information, note that the MCP server and the Godot/Blender
   bridge listen on 127.0.0.1 only and that File > Grant Folder Access… is how
   MCP clients reach a folder.
5. Run `gh workflow run release.yml -f upload-stores=true` once; the first
   macOS build appears in TestFlight for Mac. The first submission for review
   can then be made with `submit-review` or by hand.

To try the sandbox locally, without any certificate:

```sh
python3 tools/public_build.py build --release --bin froxel
packaging/macos/appstore.sh          # target/appstore/Froxel.app, ad-hoc, sandboxed
open target/appstore/Froxel.app
target/appstore/Froxel.app/Contents/MacOS/froxel mcp
```

The app's container is `~/Library/Containers/com.lonje.froxel/Data`. macOS
ties a container to the signature that created it, so delete it after local
tests (`rm -rf ~/Library/Containers/com.lonje.froxel`) before installing the
store build.

## Froxel Space (Apple Vision Pro)

Froxel Space, the Apple Vision Pro app in `visionos/`, is an App Store app of
its own (the user, 2026-12-17): bundle id `com.lonje.froxel.space`, its own
record, listing, ratings, and review, free, with Froxel's version and build
number (`tools/sync_versions.py`). Its store name is Froxel Space. The iPad
Froxel stays available on Apple Vision Pro beside it. Apple asks visionOS
apps not to call themselves AR, VR, XR, or MR, nor the device a headset:
the listing says "spatial" and "Apple Vision Pro".

The `Apple Vision Pro` job of every release run builds it with
`packaging/visionos/bundle.sh`: the Rust core as a static library through
`tools/public_build.py`, then the Xcode project, stripped in Release, with the
privacy check on the app's binary. It uploads the simulator app as the
`space-<version>-visionos` artifact (not part of the GitHub Release) and signs
the device app when the secrets below are set; with an App Store profile the
ipa is the `store-<version>-visionos` artifact. Last it runs
`tools/visionos_selftest.py` when the runner has a visionOS simulator runtime:
check that the job passed before using the ipa. The job runs on the `xcode-27`
image with Xcode 27.2, since from April 2027 App Store Connect takes only
visionOS apps built with the visionOS 27 SDK or later.

| Secret | Value |
| --- | --- |
| `IOS_CERTIFICATE`, `IOS_CERTIFICATE_PASSWORD` | The Apple Distribution certificate the iOS app uses; it signs any app of the team |
| `VISIONOS_PROVISIONING_PROFILE` | An App Store Connect profile (Distribution, visionOS) for `com.lonje.froxel.space`, base64 |

`vision-store` uploads that ipa to App Store Connect with `altool -t
visionos` and the `APPLE_API_KEY` secrets; with `submit-review` it also runs
`tools/asc_release.py --platform VISION_OS --bundle com.lonje.froxel.space`.
It is a separate input from `upload-stores`, so Froxel's own uploads never
wait on it:

```sh
gh workflow run release.yml -f vision-store=true
```

Set up once (2026-12-17, each step with the user's go-ahead; the store
record is configured in Terraform in the private infrastructure repository,
`infra/appstore/app_froxel_space.tf`):

1. Certificates, Identifiers & Profiles: the explicit App ID
   `com.lonje.froxel.space` is registered. World sensing and hand tracking
   need only the usage texts in `Info.plist`, no capability.
2. Profiles: the App Store Connect profile "Froxel Space App Store"
   (Distribution, visionOS, the Apple Distribution certificate, expires
   2027-10-26) is stored base64 as `VISIONOS_PROVISIONING_PROFILE`.
3. App Store Connect: the visionOS app Froxel Space (6848886191, SKU
   `froxel-space`), free, everywhere but mainland China, 4+, no third-party
   content, no high motion, with the listing that repository keeps
   in 33 locales, and App Privacy "Data Not Collected" (room and hand data
   stay on the device, `PrivacyInfo.xcprivacy`). Screenshots: four 3840x2160
   frames, kept there too, staged in the simulator
   with `-froxel-screenshot` (`visionos/CLAUDE.md`) and placed by that repository's
   `infra/appstore/screenshots.tf`. The
   record's first version is 1.0 until `asc_release.py` renames it to the
   build's version, Froxel's own.

The infrastructure repository holds the listing in each of the
studio's 33 App Store locales (English and 32 translations; the App Store has
no Bulgarian), also where the app's interface has no catalog yet: `name`,
`subtitle`, `promotional_text`, `description`, and `keywords`. A check
beside it covers App Store Connect's lengths (keywords in UTF-8
bytes), that every locale is there, that no text
says AR, VR, XR, MR, headset, or another platform, and that Apple Vision Pro
is always named in full with no ending on it.
4. Run `gh workflow run release.yml -f vision-store=true`; the build appears
   in TestFlight. Go through the [hardware checklist](research/visionos-rust-progress.md#hardware-checklist)
   on a Vision Pro with that build before `submit-review`.

Locally, under the machine's build lock and with rustup's `cargo`:

```sh
PATH="$HOME/.cargo/bin:$PATH" packaging/visionos/bundle.sh simulator
python3 tools/visionos_selftest.py      # a simulator of its own, deleted after
PATH="$HOME/.cargo/bin:$PATH" packaging/visionos/bundle.sh device    # unsigned
```

## Android signing

The APK and the Play App Bundle (`com.lonje.froxel`) are signed with the
keystore in these secrets; for Google Play it is the upload key. Without
them the job makes a throwaway debug key: the APK installs, but it cannot
update an install signed with another key.

| Secret | Value |
|---|---|
| `ANDROID_KEYSTORE` | The keystore, base64: `base64 -i froxel.keystore \| pbcopy` |
| `ANDROID_KEYSTORE_PASSWORD` | Its password |
| `PLAY_SERVICE_ACCOUNT_JSON` | The Google Play service account key (JSON), for `upload-stores` only |

`apksigner` is given only the store password, so the keystore holds one key
and that key has the same password:

```sh
keytool -genkeypair -keystore froxel.keystore -alias froxel -keyalg RSA \
  -keysize 4096 -validity 10000 -dname "CN=Froxel"
```

## iOS signing

With these secrets the device app is signed and the job uploads
`froxel-<version>-ios.ipa`. Without them it is
`froxel-<version>-ios-unsigned.ipa` with an ad-hoc signature, which a
sideloading tool re-signs. The simulator app is always ad-hoc.

| Secret | Value |
|---|---|
| `IOS_CERTIFICATE` | An Apple Development or Apple Distribution certificate and its private key as a `.p12`, base64 |
| `IOS_CERTIFICATE_PASSWORD` | The password the `.p12` was exported with |
| `IOS_PROVISIONING_PROFILE` | A profile for `com.lonje.froxel` made with that certificate, base64: `base64 -i Froxel.mobileprovision \| pbcopy` |

A Development or Ad Hoc profile installs on the devices it lists. An App
Store profile with an Apple Distribution certificate makes the TestFlight and
App Store build; that ipa goes to the `store-<version>-ios` artifact, and
`upload-stores` sends it to App Store Connect with the `APPLE_API_KEY`
secrets above. The Developer ID certificate used for macOS does not sign iOS
apps.

## Store builds

Both stores want a build number that grows with each upload.
`packaging/build_number.sh` derives it from the version and the workflow uses
it for the iOS `CFBundleVersion` and the Android `versionCode`:
`major * 1000000 + minor * 10000 + patch * 100 + stage`, where the stage is
the last number of a prerelease (1 to 98) and 99 for a release. `0.2.0-rc.1`
is 20001 and `0.2.0` is 20099. So every store upload needs a new version;
number prereleases across their kinds (`alpha.1`, `beta.2`, `rc.3`), keep
minor and patch below 100, and end each prerelease in a number. The `Version`
job fails early on a version without a build number.

iOS: the `ios` job runs on the `xcode-27` image with Xcode 27.2, since from April 2027
App Store Connect takes only iOS apps built with the iOS 27 SDK or later (its
warning ITMS-90725 on 0.8.0). The job opens the app in an iOS 27 simulator and keeps a
screenshot in the `check-<version>-ios` artifact. The `App Store` upload job and the two
Mac App Store jobs run on `macos-26`. The app carries
`packaging/ios/PrivacyInfo.xcprivacy`: no tracking, no collected data, and
the required-reason APIs the binary links (file timestamps, `C617.1`; system
boot time, `35F9.1`). After a dependency update, check the list again:

```sh
nm -u target/aarch64-apple-ios/release/froxel | grep -E '_(f|l)?stat$|_mach_absolute_time|_statfs|_getattrlist'
```

Android: cargo-apk sets the APK's versionCode from the version alone
(`1 << 24 | major << 16 | minor << 8 | patch`), so a prerelease and its
release share one. `packaging/android/apk.sh` links cargo-apk's manifest and
resources again with the build number above, adds the native library
uncompressed and 16 KB-aligned, and signs the result. That APK is the
release download and what F-Droid, the Amazon Appstore, and the Galaxy
Store get; it is also `froxel-<version>-android.apk` in the
`store-<version>-android` artifact. The `android` job pins Rust 1.100.0
and NDK 29.0.14206865, as the F-Droid recipe does.

Android: Play takes only App Bundles. `packaging/android/bundle.sh` turns
cargo-apk's output into `target/release/apk/froxel.aab` (aapt2 in proto
format, bundletool, jarsigner; it needs a JDK). For Play, `ANDROID_KEYSTORE`
is the upload key and Play App Signing holds the app signing key. Play
requires `targetSdkVersion` 36 and 16 KB-aligned native libraries; check the
second with `llvm-readelf -lW target/release/apk/lib/arm64-v8a/libfroxel.so`
(alignment `0x4000`).

With `upload-stores`, two more jobs take the builds' `store-<version>-*`
artifacts (`Mac App Store upload` and the other stores have sections of their
own). `App Store` validates the ipa and uploads it to App Store Connect
with `xcrun altool` and the `APPLE_API_KEY` secrets; the ipa needs an Apple
Distribution certificate and an App Store profile. `Google Play` sends the
bundle to the internal track as a draft with `tools/play_upload.py` and
`PLAY_SERVICE_ACCOUNT_JSON`. They are separate from the builds, so a store
failure fails only its own job: the artifacts and the draft GitHub Release
are made anyway. Play's API updates
only an app that exists, so the first bundle is uploaded by hand in Play
Console, and it accepts only drafts until the app has passed its first
review.

`submit-review` (with `upload-stores`, release versions only) also sends the
build for review in both stores:

```sh
gh workflow run release.yml -f upload-stores=true -f submit-review=true
```

`Google Play` then releases the bundle on the internal and production
tracks as complete, which sends production for review. `App Store` runs
`tools/asc_release.py`: it waits until App Store Connect has processed the
build, reuses the editable iOS version or creates one, sets its version and
What's New, attaches the build, and submits it. A version left in an open
review submission counts as editable: the new build replaces the old one in
that submission, which is sent again. That includes one where App Review
asked a question and left the submission with unresolved issues, but not one
holding a rejected item: App Store Connect refuses to send that again (a 409,
"Version is not ready to be submitted yet"), so the script cancels it and
makes a new submission. A reply App Review asked for still goes in App Store
Connect by hand. The version's release type
(manual or after approval) is kept. The App Store takes its release notes from
the version's `CHANGELOG.md` section through `tools/release_notes.py`; without
one it gets "Bug fixes and improvements." Google Play takes
`fastlane/metadata/android/en-US/changelogs/<versionCode>.txt`, as F-Droid
does; more than 500 characters fails the `Version` job. A
version still in review or waiting for release stops the iOS step; finish it
first.

A bundle that is already in Play Console, such as the internal draft, goes to
more tracks without a build or an upload (0.8.1 went to production this way):

```sh
python3 tools/play_upload.py --version-code 80199 --version 0.8.1 \
  --track internal --track production --status completed \
  --notes-file fastlane/metadata/android/en-US/changelogs/80199.txt
```

This sends the release for Google's review and then to every user, so it needs
the owner's go-ahead like a submission from the workflow.

The App Store descriptions live only in App Store Connect. They name no
non-Apple platform: iOS 0.3.3 (build 30399) was rejected on 2026-11-26 under
guideline 2.3.10 for "also runs on macOS, Windows, Linux, and FreeBSD", and
that line was removed (Froxel for Mac may still be named). The same version,
renamed 0.4.0 with build 40099 (the `store-0.4.0-ios` ipa of the release run,
uploaded by hand with `altool`), went back for review that day. The old
submission, in `UNRESOLVED_ISSUES` with the rejected item, refused the new
build with a 409 "Version is not ready to be submitted yet" however long it
waited; cancelling it (`canceled: true`) and running `asc_release.py` again
made a fresh submission that went through, and the script now does that
itself. The macOS
description, then waiting for review as 0.3.5, still listed Windows, Linux,
FreeBSD, and Android.

| Secret | Value |
|---|---|
| `ASC_RELEASE_KEY` | The text of an App Store Connect API key with the App Manager role, `AuthKey_<id>.p8` |
| `ASC_RELEASE_KEY_ID` | That key's ID |

The issuer is `APPLE_API_ISSUER_ID`. A Developer key, like the notarization
key, uploads builds but cannot submit them.

Then publish the draft on the Releases page. Publishing creates the tag.

## Android stores

Besides Google Play, Froxel's APK goes to F-Droid, the Amazon Appstore, and
the Samsung Galaxy Store. All of them get the APK from
`packaging/android/apk.sh` (see [Store builds](#store-builds)); none of them
has been run with a store account yet.

### F-Droid

F-Droid builds the app from source and signs it with its own key, so its
install does not update one from the other channels. The listing it reads is in
this repository, in the Fastlane layout, a copy of the texts that the
infrastructure repository holds for Google Play (edit them there, then copy):
`fastlane/metadata/android/en-US/` (and since 2026-12-15 the same three texts
in 33 more languages, `fastlane/metadata/android/<language>/`) holds `title.txt`, `short_description.txt`
(80 characters), `full_description.txt` (4000), `images/icon.png`,
`images/featureGraphic.png`, `images/phoneScreenshots/`,
`images/tenInchScreenshots/`, and
`changelogs/<versionCode>.txt` (500 characters), the What's new of each
release. The `Version` job fails a release without that file, or with
`version_code` in `Cargo.toml` behind the version.

The build recipe is `packaging/android/fdroid/com.lonje.froxel.yml`. It is
submitted once, as `metadata/com.lonje.froxel.yml` in a merge request to
[fdroiddata](https://gitlab.com/fdroid/fdroiddata), and from then on F-Droid
finds new releases itself: `UpdateCheckMode: Tags` takes release tags
(`v1.2.3`, not prereleases), reads `version` and `version_code` from that
tag's `Cargo.toml`, and `AutoUpdateMode: Version` adds the build. The recipe
installs Rust 1.100.0 with the `rustup` srclib, builds the pinned cargo-apk,
builds with NDK 29.0.14206865, and runs `apk.sh` without a key, which leaves
the APK unsigned for F-Droid to sign. Change the toolchain and the NDK there
and in the `android` job together.

The first recipe names the first release tag that has `apk.sh` and
`version_code` (written as `v0.4.0`, `40099`); correct its `versionName`,
`versionCode`, `commit`, and the `Current*` fields to the real one before the
merge request. To try it, with a checkout of fdroiddata next to this one:

```sh
cp packaging/android/fdroid/com.lonje.froxel.yml ../fdroiddata/metadata/
cd ../fdroiddata
docker run --rm -v "$PWD:/repo" registry.gitlab.com/fdroid/fdroidserver:buildserver \
  fdroid lint com.lonje.froxel
docker run --rm -v "$PWD:/repo" registry.gitlab.com/fdroid/fdroidserver:buildserver \
  fdroid build -v -l com.lonje.froxel
```

Status: the recipe for 0.3.4 is pushed to the `froxel` branch of the fork
`theromis/fdroiddata`, and the merge request is not open yet. F-Droid's
inclusion policy asks for an app developed for at least three months, and
Froxel's first commit is 2026-10-24, so the merge request waits until after
2027-01-24. Before opening it, rebase the branch on fdroiddata, point the
recipe at the latest release, and say in the description that Froxel and the
recipe were written with AI assistants.

The dependency tree for Android has no prebuilt binaries and no non-free
code (no Google Play Services; wgpu, winit, egui, and the `vendor/` patches
are all source). The only binary in the tree, the test fixture
`tests/fixtures/mesh/quad.bin`, is removed by the recipe before F-Droid's
scanner runs. The app asks for no permissions, so it carries no
anti-features.

### Amazon Appstore

The `Amazon Appstore` job (`upload-stores`) runs `tools/amazon_upload.py`
with the App Submission API: it reuses the app's open edit or opens one,
replaces its APK (keeping the device targeting), sets the en-US "What's new"
from `tools/release_notes.py`, and validates the edit. The edit stays a
draft in the Developer Console; with `submit-review` it is committed, which
sends the version for review. Amazon's API takes APKs, not App Bundles, and
updates only an app that exists: create the app and submit its first
version by hand in the Developer Console (upload
`froxel-<version>-android.apk` from the `store-<version>-android`
artifact). An app in review cannot be changed; the job then fails with 412.
Amazon signs the APK again with its own key, so a copy from another store
does not update from this one. The listing and the secrets below are
configured in Terraform, outside this repository.

| Secret | Value |
|---|---|
| `AMAZON_CLIENT_ID` | The client ID of a security profile (Developer Console, Settings, API Access, App Submission API), `amzn1.application-oa2-client.<id>` |
| `AMAZON_CLIENT_SECRET` | That profile's client secret |
| `AMAZON_APP_ID` | The app's ID, `amzn1.devportal.mobileapp.<id>` (the app's page, App Setup, Policies and Compliance, Additional information) |

### Galaxy Store

The `Galaxy Store` job (`upload-stores`) runs `tools/galaxy_upload.py` with
the Content Publish API: it uploads the APK, opens an update of the app with
the release notes as New features, adds the new binary with the device
settings of the current one, and removes the older binaries from the update.
The rest of the store page goes back as it was.
The update stays in the Registering state in Seller Portal; with
`submit-review` it is submitted for review. The API changes only an app that
is registered and for sale, so register the app (`com.lonje.froxel`, no
Google Mobile Services) and submit its first version by hand in
[Seller Portal](https://seller.samsungapps.com). Samsung takes Android
apps, free ones too, only from a corporate commercial seller, which needs a
D-U-N-S number; the check takes several days. An app needs target API level 33 or higher, a 64-bit binary,
and 16 KB page alignment. The store page and the secrets below are configured
in Terraform, outside this repository.

| Secret | Value |
|---|---|
| `GALAXY_SERVICE_ACCOUNT_ID` | A service account with the Publishing scope (Seller Portal, Assistance, API Service) |
| `GALAXY_PRIVATE_KEY` | The private key downloaded when the account was made (PEM text); Samsung does not keep a copy |
| `GALAXY_CONTENT_ID` | The app's content ID in Seller Portal |

Both jobs skip with a notice when their secrets are not set, and fail
without `ANDROID_KEYSTORE`: a store app must keep one signing key, and the
throwaway key changes with every run.

## itch.io and Steam

`.github/workflows/game-stores.yml` uploads a published release to itch.io
and Steam. It starts when the draft is published, or by hand for a tag that is
already published:

```sh
gh workflow run game-stores.yml -f tag=v0.4.0                 # itch.io
gh workflow run game-stores.yml -f tag=v0.4.0 -f steam=true   # also Steam
gh workflow run game-stores.yml -f tag=v0.4.0 -f steam=true -f dry-run=true
```

Both jobs download the release files, check them against `SHA256SUMS.txt`,
and unpack them. Each one notes a missing secret in the run summary and
stops without failing. `dry-run` needs no secrets: it unpacks, runs
`butler validate` on every itch.io folder and renders the Steam VDFs, and
uploads nothing. Not run yet against real accounts: the itch.io project, the
Steamworks app, and the secrets below do not exist yet.

### itch.io

`packaging/itch/push.sh` pushes one butler channel per platform, with
`--userversion` set to the release version and `--if-changed`:

| Channel | From |
|---|---|
| `osx-universal` | `froxel-<version>-macos-universal.zip` (`Froxel.app`) |
| `windows-x64`, `windows-x86`, `windows-arm64` | `froxel-<version>-windows-<arch>.zip` |
| `linux-x86_64`, `linux-aarch64` | `froxel-<version>-linux-<arch>.tar.gz` |
| `android` | `froxel-<version>-android-arm64.apk` (arm64 and armv7 in one APK; the name is kept for existing links), as a download |

Each folder gets the channel's manifest from `packaging/itch/` as
`.itch.toml`, so the itch app launches `froxel.exe`, `froxel`, or
`Froxel.app` and offers the README as the manual. The x64 and x86 manifests
ask the itch app for the Visual C++ runtime (`vcredist-v14-*`); itch has
none for ARM64. Prereleases are skipped: the itch.io page lists releases
only, and testers get prereleases from the GitHub Releases page or the Steam
beta branch. The script runs locally too:

```sh
DRY_RUN=1 packaging/itch/push.sh dist/release 0.4.0   # prints the pushes
```

One-time setup:

1. On itch.io, create the project (Dashboard → Create new project), kind
   **Downloadable**, classification **Tools**, with the store text
   kept in the infrastructure repository. Leave it as a draft until the first push has
   landed, then set its visibility.
2. Create an API key (Settings → API keys, or `butler login` and copy
   `~/.config/itch/butler_creds`) and add it as the `BUTLER_API_KEY`
   repository secret.
3. The project is `theromis/froxel` unless the repository variable
   `ITCH_PROJECT` names another `user/game`. `BUTLER_VERSION` pins butler
   (default `LATEST`).
4. After the first push, mark the `android` upload as Android in the
   project's upload list if itch did not; the channel names tag the others.

### Steam

`packaging/steam/build.sh` unpacks Windows x64, macOS universal, and Linux
x86_64 into one depot each, fills in the SteamPipe scripts
(`packaging/steam/app_build.vdf` and `depot_*.vdf`), and runs
`steamcmd +login <user> +run_app_build`. Every `@NAME@` in the VDFs is a
placeholder; there are no real IDs in the repository. The build is set live
on `STEAM_BRANCH` (default `beta`); the script refuses `default` and
`public`, so a build reaches players only when it is set live on default by
hand in Steamworks (Builds) after testing the beta. The job runs on a
published release only when the repository variable `STEAM_ON_RELEASE` is
`true`, and by hand with `steam=true`. The steamcmd logs and the rendered
VDFs are kept as the `steam-<version>-logs` artifact.

```sh
DRY_RUN=1 packaging/steam/build.sh dist/release 0.4.0   # stages and renders
```

One-time setup:

1. Join Steamworks (steamworks.com, a Steam Direct fee of $100 per app,
   with the tax and bank forms) and create the app. Its type is
   **Software**.
2. In App Admin → SteamPipe → Depots, add three depots and set their
   operating systems: Windows (64-bit), macOS, and Linux. Steam numbers
   them after the app ID; `build.sh` assumes app ID + 1, + 2, + 3 unless
   the variables say otherwise.
3. In Installation → General, add the launch options: `froxel.exe` for
   Windows, `Froxel.app` for macOS, and `froxel` for Linux (no Steam Linux
   Runtime container is needed; it uses the system's Vulkan driver). Publish
   the changes.
4. Add a beta branch named `beta` in SteamPipe → Builds (a password is
   optional), and publish.
5. Repository variables: `STEAM_APP_ID`, and if they differ from the
   convention `STEAM_DEPOT_WINDOWS_X64`, `STEAM_DEPOT_MACOS`,
   `STEAM_DEPOT_LINUX_X86_64`; optionally `STEAM_BRANCH` and
   `STEAM_ON_RELEASE`.
6. Make a Steam account for builds only, give it the Steamworks permission
   to edit app metadata and publish builds (not to set the default branch
   live), and log it in once with steamcmd on a trusted machine so Steam
   Guard caches the login:

   ```sh
   steamcmd +login froxel_builder +quit   # asks for the password and the Steam Guard code
   base64 -i ~/Library/Application\ Support/Steam/config/config.vdf | pbcopy
   ```

   On Linux the file is `config/config.vdf` in the steamcmd folder
   (`~/Steam` or `~/.steam/steam`), and `base64 -w0` prints it.

   Add the account name as `STEAM_USERNAME` and the base64 text as
   `STEAM_CONFIG_VDF`. The workflow never sees the password. Steam drops a
   cached login after a long time unused or after a password change; then
   log in again and replace the secret.
7. Fill in the store page from the text in the infrastructure repository and submit it
   and the build for Valve's review before the first release.

## Windows channels

Windows reaches four channels besides the release zips. Each publish step is
skipped, with a notice, until its secret is set. The Partner Center app exists
(Store ID `9NZZHD2J1JJZ`, identity `RomanVasilyev.Froxel`, set in the
`MSSTORE_*` variables) and its first submission, 0.3.4-rc.2, went to
certification by hand on 2026-11-20. The Partner Center API works through
the Entra app "Lonje Store Submission" (Manager role, shared by all of
Lonje's apps; its secret expires 2028-12-09): `tools/msstore_submit.py
--status` shows the app's submissions from this machine, with the key in
`secrets/microsoft/partner-center.json`; `tools/msstore_submit.py
<package> [--notes ...]` puts a package into a draft submission and
`--commit` sends it to certification, only on the user's yes. The same
key is in the `PARTNER_CENTER_*` secrets of this repository (2026-12-09),
so the `Microsoft Store` job runs. Winget and
Chocolatey are not set up yet.

| Channel | Made by | Published by | Prereleases |
|---|---|---|---|
| Microsoft Store | `release.yml`, jobs `windows` and `Microsoft Store bundle` | `release.yml` job `Microsoft Store`, with `upload-stores` | Skipped: `tools/msstore_submit.py` has no package flights |
| winget | `windows-repos.yml` from the release zips | a pull request to `microsoft/winget-pkgs` | Skipped: winget has no prerelease track |
| Scoop | `windows-repos.yml` | a commit of `bucket/froxel.json` to `main` | Skipped: the bucket follows releases |
| Chocolatey | `windows-repos.yml` | `choco push` to the community repository | Pushed as a prerelease (`0.4.0-rc.1` is `0.4.0-rc01`) |

`.github/workflows/windows-repos.yml` runs when a release is published. By
hand it takes a tag and is a dry run unless `dry-run` is off; the dry run
writes and checks every manifest, installs from each (winget when the runner
has it, Scoop, Chocolatey), builds the MSIX from the release's x64 zip,
installs a test-signed copy, and publishes nothing:

```sh
gh workflow run windows-repos.yml -f tag=v0.3.3                  # dry run
gh workflow run windows-repos.yml -f tag=v0.3.3 -f dry-run=false # publish again
```

`-f channel=chocolatey` (or `winget`, `scoop`) publishes to that channel only,
for example to resubmit a Chocolatey package after a moderator's fix without
opening a second winget pull request; the checks still run for every channel:

```sh
gh workflow run windows-repos.yml -f tag=v0.3.4 -f dry-run=false -f channel=chocolatey
```

`packaging/windows/channels.py <version> SHA256SUMS.txt` writes the winget,
Scoop, and Chocolatey files from the release checksums, and
`packaging/windows/check_manifests.py` checks the winget and Scoop ones
against their JSON schemas on any system.

### Microsoft Store

The `windows` job packs each build into an unsigned MSIX
(`packaging/windows/msix.ps1`: `AppxManifest.xml`, the logos in
`packaging/windows/Assets`, `makepri` and `makeappx` from the Windows SDK) and
installs a test-signed copy of the x64 one (`msix_check.ps1`). `Microsoft
Store bundle` joins the three into `froxel-<version>-windows.msixbundle` and
the `.msixupload` Partner Center takes, the `store-<version>-windows`
artifact. The package is a full-trust desktop app (`runFullTrust`), declares
`internetClientServer` and `privateNetworkClientServer` for the loopback
`--control` and bridge ports, opens `.vox` files, and puts `froxel` on the
PATH through an execution alias (console subsystem, so `froxel mcp` keeps
stdio). The MSIX version is `major.minor.(patch * 100 + stage).0` from
`packaging/build_number.sh`: `0.3.3` is `0.3.399.0`, `0.4.0-rc.1` is
`0.4.1.0`, and `0.4.0` is `0.4.99.0`, so every upload is newer than the last. A store package failure does not hold
back the zips or the draft release.

The logos come from `packaging/icons/froxel.png`; after `make_icons.py`, run
`uv run --with pillow python packaging/windows/make_logos.py`.

One-time setup:

1. Register as an app developer in
   [Partner Center](https://partner.microsoft.com/dashboard) (an individual
   account is free) and reserve the name Froxel.
2. Under the app, Product management, Product identity, copy
   `Package/Identity/Name`, `Package/Identity/Publisher`, and
   `Package/Properties/PublisherDisplayName` into the repository variables
   below, and the Store ID (`9N…`) into `MSSTORE_PRODUCT_ID`.
3. Fill in the first submission (pricing, properties, age rating, store
   listing, and the `runFullTrust` justification: Froxel is a desktop editor
   that reads and writes the user's model files and runs a local MCP server)
   and upload the first `.msixupload` from the `store-<version>-windows`
   artifact by hand.
4. In Partner Center, Account settings, User management, Microsoft Entra
   applications, add an Entra ID (Azure AD) app with the Manager role, and
   create a client secret for it. Its tenant ID, client ID, and secret, and
   the Seller ID from Account settings, Legal info, are the secrets below.
5. For prereleases, create a package flight under the app and set its ID as
   `MSSTORE_FLIGHT_ID`.

| Repository variable | Value |
|---|---|
| `MSSTORE_IDENTITY_NAME` | `Package/Identity/Name`, as in `12345Lonje.Froxel` |
| `MSSTORE_PUBLISHER` | `Package/Identity/Publisher`, as in `CN=…` |
| `MSSTORE_PUBLISHER_DISPLAY_NAME` | `Package/Properties/PublisherDisplayName` |
| `MSSTORE_PRODUCT_ID` | The Store ID of the app |
| `MSSTORE_FLIGHT_ID` | Optional: the package flight for prereleases |

| Secret | Value |
|---|---|
| `PARTNER_CENTER_TENANT_ID` | The Entra ID tenant |
| `PARTNER_CENTER_SELLER_ID` | The Partner Center Seller ID |
| `PARTNER_CENTER_CLIENT_ID` | The Entra ID app's client (application) ID |
| `PARTNER_CENTER_CLIENT_SECRET` | Its client secret; it expires, so renew it before then |

Without the variables the MSIX carries a placeholder identity: it installs
test-signed, and Partner Center refuses it. With `upload-stores`, the
`Microsoft Store` job sends the `.msixupload` with `tools/msstore_submit.py`,
the same tool as from a workstation: the package replaces the pending
draft's, or goes into a new draft copied from the last published submission,
with the version's notes as What's new; with `submit-review` it commits the
submission, which sends it to certification. The Microsoft Store Developer
CLI's `msstore publish --inputFile`, used before, lost that option (0.4.1
failed on it). The API cannot change a draft started by hand in Partner
Center (409 "in the state 'None'"): delete such a draft, or finish it there,
before a release uploads. Prereleases are not sent; the tool has no package
flights.

### winget

The manifests are `Lonje.Froxel`, schema 1.10: the release zip of each
architecture with the nested portable `froxel.exe` and the `froxel` command.
The first version is reviewed by the winget maintainers like any other;
later ones are merged by their bots once validation passes.

1. Make a classic personal access token with the `public_repo` scope on an
   account that may fork `microsoft/winget-pkgs` (wingetcreate forks it and
   opens the pull request from the fork).
2. Save it as the `WINGET_TOKEN` secret.

Set up on 2026-11-20: a classic token of `theromis` with `public_repo`,
expiring 2027-11-20 (renew it then; a copy is in `secrets/microsoft`). The
first pull request, for 0.3.4 (microsoft/winget-pkgs#485518), was closed in
favour of the 0.3.5 one, microsoft/winget-pkgs#485839, and that one on
2026-11-30 in favour of 0.4.0, microsoft/winget-pkgs#489695, so the new
package has one pull request in review. On 2026-12-14 the 0.4.1 and 0.5.0
requests (microsoft/winget-pkgs#502278, #504907) were closed by hand in
favour of 0.6.0, microsoft/winget-pkgs#506709: winget's checklist allows one
open pull request per manifest, and moderators leave the others waiting.

The job now does that itself: after `wingetcreate submit` it searches
`microsoft/winget-pkgs` for the token account's open pull requests titled
`New version: Lonje.Froxel version ...`, and closes every one but the new
request with the comment "Superseded by #<new>". If the search or a close
fails it only warns; then close the older request by hand.

winget's validation starts `froxel.exe` on each architecture and labels the
request `Validation-Executable-Error` if it ends within 10 seconds with an
error. The label has named only x86 and arm64, even while x64 failed too, so
its absence says nothing about x64. By the logs Froxel ended for two reasons:

- 0.4.0 to 0.7.0, on all three architectures: `0xC0000135`, a missing DLL. The
  executables up to 0.8.1 import `VCRUNTIME140.dll`. Since 0.9.0
  `tools/public_build.py` links the runtime into `froxel.exe` (`+crt-static`)
  and stops a build that imports it again (`tools/pe_imports.py`). The
  manifests keep the dependency, which Open Image Denoise's DLLs may still
  need.
- 0.8.0 to 0.9.0, on x86 and arm64 (these logs leave x64 out): a panic in
  wgpu, exit code 101. On x86 every render pipeline fails with "The parameter
  is incorrect": wgpu aligned Direct3D 12's pipeline data for 64 bits only
  (fixed by the `wgpu-hal` copy in `vendor/`,
  [gfx-rs/wgpu#11071](https://github.com/gfx-rs/wgpu/pull/11071)). On arm64
  it was "Invalid surface". With a desktop 0.9.0 runs on arm64; in a session
  without one Direct3D shows no window (0x887A0022), and 0.9.0 ends with this
  error on x64 as well. So the validation seems to start arm64 programs in
  such a session (fixed by the `egui-wgpu` copy in `vendor/`, which tries
  again, [emilk/egui#9386](https://github.com/emilk/egui/pull/9386)).

The logs are in the `ArtifactDownloadUrl` of the pull request's check
"10. Validation Completed", kept for 30 days: `*-exeruninfo.json` has the exit
code and what the program printed, for the architectures that the label names.
The release build starts Froxel on each architecture itself, with a desktop
and without one (`tools/windows_launch.py`).
`gh workflow run windows-launch.yml` does it for a commit, and with
`-f tag=v<version>` for a published release.

For the older versions, declare
`Microsoft.VCRedist.2015+.<arch>` per installer. In [WinGet PR #508626](https://github.com/microsoft/winget-pkgs/pull/508626)
the validator launched the alias with dependencies skipped and reported
`0xC0000135` (DLL missing) on all three architectures. The logs do not name
the missing DLL. Verify on clean Windows with dependencies enabled. If the
validator still skips them, request manual review with the install logs.

The x64 Defender scan failed to start because another scan was running
(`0x8050111c`). Request a fresh scan. Check the validation artifact's
`MpCmdRunanalysis.log` and `Log_InstallationClient` for each new failure.

Rules for the fork, [theromis/winget-pkgs](https://github.com/theromis/winget-pkgs):

- wingetcreate opens the pull request from the token's fork and stops with
  "The repository could not be synced with the upstream commits. Sync your
  fork manually and try again" when the fork is behind `microsoft/winget-pkgs`
  and it cannot fast-forward it. It falls behind by thousands of commits
  between releases (2,810 by 0.4.0).
- The job syncs the fork itself before `wingetcreate submit`. Upstream
  commits that change `.github/workflows` need the `workflow` scope to merge,
  which a `public_repo` token lacks: then the job warns and goes on, and the
  submit fails as above. Give `WINGET_TOKEN` the `workflow` scope when it is
  renewed, and the sync needs no hand.
- Until then, sync it by hand before publishing a release: **Sync fork** >
  **Update branch** on the fork's page, or `gh repo sync theromis/winget-pkgs`
  with a `gh` login that has the `workflow` scope (`gh auth refresh -s
  workflow`). The fork has no commits of its own, so a sync only
  fast-forwards it.
- After a failed submit: sync the fork, then rerun only the `winget` job
  (`gh run rerun <run id> --job <job id>`), or
  `gh workflow run windows-repos.yml -f tag=v<version> -f dry-run=false -f channel=winget`.
  Either opens one pull request; do not run both.

### Scoop

The bucket is this repository's `bucket/` folder, not a repository of its
own: Scoop reads manifests from a `bucket/` folder of any repository, so
there is no second repository to keep or token to store, and the manifest is
reviewed with the code. `windows-repos.yml` commits the new
`bucket/froxel.json` to `main` with `GITHUB_TOKEN` when a release is
published. The manifest also has `checkver` and `autoupdate` (from the
release's `SHA256SUMS.txt`), so `scoop`'s own `checkver.ps1 -u` updates it
by hand too, and it can move to the Extras bucket unchanged if Froxel gets
in there. Nothing to set up; a branch protection rule on `main` would have
to let `github-actions[bot]` push.

### Chocolatey

`packaging/windows/chocolatey` is the package: `froxel.nuspec` and
`tools/chocolateyinstall.ps1`, which downloads the release zip (x86, x64,
or arm64 on an ARM64 Windows) and checks its SHA-256; Chocolatey shims
`froxel.exe` onto the PATH. `channels.py` fills in the version and checksums.

1. Make an account on [community.chocolatey.org](https://community.chocolatey.org).
2. Copy the API key from the account page into the `CHOCOLATEY_API_KEY`
   secret.

Every version waits in the community moderation queue (automatic checks,
then a human for new packages) before `choco install froxel` finds it.

While the package's first version is still in moderation, a push of a newer
one is refused with `403 (Forbidden)` (0.4.0 on 2026-11-26, with 0.3.4 not yet
approved). It is not the API key. After the first version is approved,
publish the release's package again with `-f channel=chocolatey` (above).
0.3.4 was approved on 2026-11-30, and 0.4.0 was pushed that day by rerunning
the failed Chocolatey job of its run; 0.3.5 was skipped.

## Registries

Publishing the draft release starts `.github/workflows/mcp-registry.yml`: it
pushes the `ghcr.io/theromis/froxel-mcp` image and publishes `server.json` to
the official MCP Registry with GitHub OIDC; pre-releases are skipped. The
Claude Code plugin is read from `main`, so it needs nothing beyond the version
bump. Then, by hand:

- Godot Asset Library:
  `python3 tools/godot_assetlib.py --asset-id <id> --version <version>`
  (with `GODOT_ASSETLIB_USER` and `GODOT_ASSETLIB_PASSWORD`), then wait for a
  moderator.

The first listings, the web forms, and what each registry needs are in
[registries.md](registries.md).

## Browser version

The `web` job of `release.yml` runs `tools/build_web.py` and puts
`froxel-<version>-web.zip` into the draft, a folder for any web server with
`index.html` at its top. `web.yml` builds the same page on every push that
changes what is in it. After a change of wasm-bindgen in `Cargo.lock`, add
the new version's digests to `tools/build_web.py`.

The public page is <https://theromis.github.io/Froxel/app/>. It is a folder in the
GitHub Pages site of the apt repository, which each publish replaces as a
whole, so the `apt` job of `linux-repos.yml` puts it there: the release's
`web.zip`, or the page that a run of `web.yml` on `main` built. The job stops
when it has neither, and the site stays as it was. To publish the page of
`main` without a release, take the number of a finished run of `web.yml`:

```sh
gh run list --workflow web.yml --branch main --status success --limit 1
gh workflow run linux-repos.yml -f channels=apt -f web-run=<number>
```

It puts the latest release's packages into the apt repository again and
starts no other channel. The address must not change, since a browser ties
the files people save to it ([web.md](web.md#put-it-on-a-site)).

## Linux channels

Publishing the draft release starts `.github/workflows/linux-repos.yml`
(also `gh workflow run linux-repos.yml -f tag=v<version>`). It downloads the
release's Linux files, checks them against `SHA256SUMS.txt`, and sends them to
every channel whose secret is set; a channel without its secret is skipped.
Prereleases go only to the Snap Store's `beta` channel.

| Channel | Users run | Secrets and variables | Files |
|---|---|---|---|
| apt on GitHub Pages | the commands on `https://theromis.github.io/Froxel/` | `APT_GPG_PRIVATE_KEY`, optional `APT_GPG_PASSPHRASE` | `packaging/linux/apt` |
| COPR | `sudo dnf copr enable theromis/froxel && sudo dnf install froxel` | `COPR_CONFIG`; variable `COPR_PROJECT` (default `theromis/froxel`) | `packaging/linux/copr` |
| openSUSE Build Service | `zypper addrepo` of the project's repository | `OBS_TOKEN`, `OBS_USER`; variable `OBS_PROJECT` (default `home:<user>`) | `packaging/linux/copr` (the same spec), `packaging/linux/obs/_service` |
| AUR | `yay -S froxel-bin` | `AUR_SSH_KEY`; variable `PACKAGE_MAINTAINER` | `packaging/linux/aur` |
| Snap Store | `sudo snap install froxel` | `SNAPCRAFT_STORE_CREDENTIALS` | `packaging/snap` |
| Flathub | `flatpak install flathub com.lonje.Froxel` | `FLATHUB_TOKEN` | `packaging/flatpak` |
| Homebrew tap | `brew install --cask theromis/froxel/froxel` (macOS), `brew install theromis/froxel/froxel` (Linux) | `HOMEBREW_TAP_DEPLOY_KEY`; variable `HOMEBREW_TAP` (default `<owner>/homebrew-froxel`) | `packaging/homebrew` |
| Gentoo GURU, Void, FreeBSD ports, nixpkgs | by hand, from the `recipes-<version>` artifact | variables `PACKAGE_MAINTAINER` (`Name <email>`), `PACKAGE_MAINTAINER_NAME`, `PACKAGE_MAINTAINER_EMAIL` | `packaging/{gentoo,void,freebsd,nix}` |
| Nix flake | `nix run github:theromis/Froxel` | none, it builds `main` or a tag | `flake.nix`, `flake.lock`, `packaging/nix` |

Set up on 2026-11-20: the apt repository (key in `secrets/linux`), COPR
`theromis/froxel` (Fedora 43–45 and rawhide, EPEL 8–10; the `COPR_CONFIG`
token expires on 2027-05-19, renew it from <https://copr.fedorainfracloud.org/api/>),
OBS `home:theromis/froxel` (Tumbleweed x86_64, Tumbleweed ARM as
`openSUSE_Factory_ARM`, Leap 16.0 and 15.6 for x86_64 and aarch64; token
13232 in `OBS_TOKEN` and `secrets/linux/obs-token`; the package holds only the
`_service` and must not have `scmsync` in its meta), and the Homebrew tap. Not yet: the Snap name
(`snapcraft register froxel`, then `export-login`), the AUR (registration is
closed), and Flathub (needs a release with the metainfo).

The AUR, COPR, OBS, Gentoo, and Homebrew packages repack the release
tarballs, which carry the binary, `froxel.desktop`, the AppStream metadata,
and the hicolor icons. Flathub, Void, FreeBSD, and Nix build from source.

The flake pins nixpkgs in `flake.lock`. `nix.yml` builds the flake on
x86_64 and aarch64 Linux and on aarch64-darwin whenever `flake.nix`,
`flake.lock`, or `packaging/nix` changes, and uploads the lock it used as
`flake-lock-<system>`. To move nixpkgs forward, run it from the Actions tab
with `update` and commit the artifact's `flake.lock` once every job passes.

### apt repository

1. Make a signing key with no expiry you will forget about, for example
   `gpg --quick-gen-key "Froxel apt <noreply@github.com>" ed25519 sign 5y`,
   and store `gpg --armor --export-secret-keys <fingerprint>` in
   `APT_GPG_PRIVATE_KEY`.
2. Settings → Pages → Source: **GitHub Actions**.
3. Settings → Environments → github-pages: allow the tag pattern `v*` beside
   `main`, or the run a published release starts cannot deploy (done).

Each publish replaces the site with the latest release; `froxel.gpg` there is
the public key users install. A new key needs the users to fetch it again.

### COPR

1. Sign in at [copr.fedorainfracloud.org](https://copr.fedorainfracloud.org)
   with a Fedora account and create the project `froxel` with the chroots
   `fedora-*-x86_64`, `fedora-*-aarch64`, `epel-8-*`, `epel-9-*`, and
   `epel-10-*`.
2. Copy the API text from <https://copr.fedorainfracloud.org/api/> into
   `COPR_CONFIG`.

The source rpm carries the three tarballs, so the build needs no network
access.

### openSUSE Build Service

1. Make an account on [build.opensuse.org](https://build.opensuse.org),
   create the package `froxel` in `home:<user>` (or the `OBS_PROJECT`), and add
   the repositories `openSUSE_Tumbleweed` and `15.6` for x86_64 and aarch64.
2. Add `packaging/linux/obs/_service` to the package as its only file (the
   web editor, or `osc add`); it fetches `froxel.spec` from the latest
   release and the tarballs that the spec's Source lines name.
3. Profile, Tokens: create a token of type `service` for the package and put
   it in `OBS_TOKEN`; set `OBS_USER` (it only names the default project).

The job attaches the filled-in `froxel.spec` to the release, then triggers
the service with the token (`/trigger/runservice`), so no account password is
stored. OBS takes only Basic auth from `osc`, not SSH keys, which is why the
upload goes through the service. The service always reads the latest
release, so a rerun for an older tag rebuilds the latest one.

### AUR

1. Make an account on [aur.archlinux.org](https://aur.archlinux.org) and add
   an SSH public key to it; put the private key in `AUR_SSH_KEY`.
2. Set the variable `PACKAGE_MAINTAINER` to `Name <email>`.

The first push creates `froxel-bin`. `packaging/linux/aur/generate.sh` writes
the PKGBUILD and the `.SRCINFO` that `makepkg --printsrcinfo` would print.

### Snap Store

1. `snapcraft register froxel`, then
   `snapcraft export-login --snaps froxel --channels stable,beta -` into
   `SNAPCRAFT_STORE_CREDENTIALS`.

The snap repacks the tarball on core24 with the GNOME extension (Mesa and
Vulkan come from it), strictly confined with `home`, `removable-media`,
`network`, and `network-bind`. Every run builds the amd64 and arm64 snaps as
`snap-<arch>` artifacts, with or without the secret.

### Flathub

The app id is `com.lonje.Froxel`. The first submission is by hand:

1. Put the verification token Flathub shows into
   `https://lonje.com/.well-known/org.flathub.VerifiedApps.txt`.
2. `packaging/flatpak/flathub.sh v<version> <dir>` writes the manifest for the
   tag and its `cargo-sources.json`. Open a pull request with both against
   the `new-pr` branch of [flathub/flathub](https://github.com/flathub/flathub),
   following its submission guide.
3. Once it is accepted, Flathub makes `flathub/com.lonje.Froxel`. A token with
   push access to it in `FLATHUB_TOKEN` lets later releases open the update
   pull request; without it, the `flathub-<version>` artifact holds the files.

The tag has to contain `packaging/linux/com.lonje.Froxel.metainfo.xml`, so
v0.3.3 and older cannot be submitted. To build locally:
`packaging/flatpak/flathub.sh --local`, then
`flatpak-builder --user --install --force-clean build packaging/flatpak/com.lonje.Froxel.yml`.
The sandbox has `--share=network` for the loopback MCP control port and
bridges, and `--filesystem=home` because MCP tools take file paths.

### Homebrew

1. Create the public repository `<owner>/homebrew-froxel` (done:
   `theromis/homebrew-froxel`).
2. Add a deploy key with write access to it and store the private key in
   `HOMEBREW_TAP_DEPLOY_KEY` (done; the key is in `secrets/macos`):
   `ssh-keygen -t ed25519 -f tap-key`, then
   `gh repo deploy-key add tap-key.pub -R <owner>/homebrew-froxel --allow-write`
   and `gh secret set HOMEBREW_TAP_DEPLOY_KEY < tap-key`.

The cask installs the notarized dmg and links `froxel` onto the PATH; the
formula is the Linux tarball.

### Gentoo, Void, FreeBSD, nixpkgs

These take a pull request by hand from the `recipes-<version>` artifact:

- Gentoo GURU: `gentoo/media-gfx/froxel-bin` (ebuild, thin Manifest,
  `metadata.xml`), pushed to GURU's `dev` branch once you have GURU access.
- Void: `void/srcpkgs/froxel/template`, a pull request to
  [void-linux/void-packages](https://github.com/void-linux/void-packages); test it
  there with `./xbps-src pkg froxel`.
- FreeBSD: `freebsd/graphics/froxel`; on FreeBSD run `make makesum` (writes
  `distinfo`) and `make stage check-plist package`, then file it on
  [bugs.freebsd.org](https://bugs.freebsd.org). The `FreeBSD port` job of
  `linux-repos.yml` does all of that in a FreeBSD VM and uploads
  `freebsd-port-<version>`, whose `out/froxel-new-port.patch` is the patch to
  attach (set its `From:` to the maintainer first). The new port, at 0.3.5, is
  [PR 301031](https://bugs.freebsd.org/bugzilla/show_bug.cgi?id=301031); a
  later version goes into that report as a new attachment until it is
  committed, then as an update PR.
- nixpkgs: `nixpkgs/package.nix` goes to `pkgs/by-name/fr/froxel/package.nix`
  with `src` replaced by `fetchFromGitHub` at the tag and `cargoLock` by
  `cargoHash`; `nix-build -A froxel` prints the hash to put there.

