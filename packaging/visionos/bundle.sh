#!/bin/sh
# Builds Froxel Space, the Apple Vision Pro app (visionos/), and prints its
# .app path: the Rust core as a static library through tools/public_build.py,
# then the Xcode project, unsigned.
#
#   packaging/visionos/bundle.sh device|simulator [Release|Debug]
#
# Run from the repository root on Apple silicon with Xcode's visionOS SDK and
# the rustup targets aarch64-apple-visionos and aarch64-apple-visionos-sim.
# `cargo` must be rustup's (Homebrew's has no visionOS standard library). It
# takes no build lock: run it under the machine's lock where there is one.
# The release workflow signs the device app itself.
set -eu
cd "$(dirname "$0")/../.."
case "${1:-}" in
    device) triple=aarch64-apple-visionos sdk=xros dest="generic/platform=visionOS" ;;
    simulator) triple=aarch64-apple-visionos-sim sdk=xrsimulator dest="generic/platform=visionOS Simulator" ;;
    *) echo "Usage: $0 device|simulator [Release|Debug]" >&2; exit 2 ;;
esac
config=${2:-Release}
case "$config" in
    Release) profile=--release ;;
    Debug) profile= ;;
    *) echo "Usage: $0 device|simulator [Release|Debug]" >&2; exit 2 ;;
esac
python3 tools/sync_versions.py --check >&2
# shellcheck disable=SC2086
python3 tools/public_build.py rustc --locked $profile --lib --features tabletop \
    --crate-type staticlib --target "$triple" --target-dir target/visionos >&2
# Xcode links whatever libfroxel.a is there; the step above just wrote it.
xcodebuild -project visionos/FroxelTabletop.xcodeproj -scheme FroxelTabletop \
    -configuration "$config" -sdk "$sdk" -destination "$dest" \
    -derivedDataPath target/visionos-xcode ARCHS=arm64 CODE_SIGNING_ALLOWED=NO \
    build -quiet >&2
app="target/visionos-xcode/Build/Products/$config-$sdk/FroxelTabletop.app"
test -x "$app/FroxelTabletop" || { echo "bundle.sh: no $app" >&2; exit 1; }
# The Release app is stripped (the project's Release settings): no source
# paths from this machine go into a store build.
if [ "$config" = Release ]; then
    python3 tools/privacy.py "$app/FroxelTabletop" >&2
fi
echo "$app"
