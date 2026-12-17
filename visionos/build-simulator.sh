#!/bin/sh
# Run from any directory on Apple silicon. Install the rustup target
# aarch64-apple-visionos-sim and the visionOS SDK first.
set -eu
cd "$(dirname "$0")/.."
case "${1:-Debug}" in
    Debug) config=Debug; set -- ;;
    Release) config=Release; set -- --release ;;
    *) echo "Usage: $0 [Debug|Release]" >&2; exit 2 ;;
esac
mkdir -p "$HOME/.cache"
# Keep both steps under one lock so Xcode links the library just built.
exec lockf -k "$HOME/.cache/one-build.lock" sh -eu -c '
    config=$1
    shift
    export RUSTUP_TOOLCHAIN=stable RUSTC="$HOME/.cargo/bin/rustc"
    export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
    python3 tools/sync_versions.py --check
    "$HOME/.cargo/bin/cargo" rustc --locked --lib --features tabletop \
        --crate-type staticlib --target aarch64-apple-visionos-sim \
        --target-dir target/visionos "$@"
    xcodebuild -project visionos/FroxelTabletop.xcodeproj -scheme FroxelTabletop \
        -configuration "$config" -destination "generic/platform=visionOS Simulator" \
        -derivedDataPath target/visionos-xcode ARCHS=arm64 CODE_SIGNING_ALLOWED=NO build -quiet
' sh "$config" "$@"
