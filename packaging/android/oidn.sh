#!/bin/sh
# Adds Open Image Denoise to an APK or App Bundle tree that apk.sh or
# bundle.sh is packing, when OIDN_ANDROID names a folder with the builds of
# tools/build_oidn.py:
#
#   python3 tools/build_oidn.py dist/oidn-android/android-arm64 --platform android-arm64
#   python3 tools/build_oidn.py dist/oidn-android/android-armv7 --platform android-armv7
#   OIDN_ANDROID=dist/oidn-android packaging/android/apk.sh
#
#   packaging/android/oidn.sh <tree>
#
# <tree> holds lib/<abi>/libfroxel.so from cargo-apk. Each ABI there gets the
# build's lib*.so beside libfroxel.so (src/denoise.rs loads
# libOpenImageDenoise.so by name from the app's native library folder), and
# the licences go to assets/licenses/oidn/. An ABI without a build is an
# error, so a release never ships the denoiser on one architecture only.
# Without OIDN_ANDROID it does nothing (F-Droid's build: the edge filter).
set -eu

tree=$1
[ -n "${OIDN_ANDROID:-}" ] || exit 0

for abi_dir in "$tree"/lib/*/; do
  abi=$(basename "$abi_dir")
  case $abi in
    arm64-v8a) build=android-arm64 ;;
    armeabi-v7a) build=android-armv7 ;;
    *)
      echo "oidn.sh: no Open Image Denoise build for $abi" >&2
      exit 1
      ;;
  esac
  libs="$OIDN_ANDROID/$build/lib"
  if [ ! -f "$libs/libOpenImageDenoise.so" ]; then
    echo "oidn.sh: $libs has no libOpenImageDenoise.so (tools/build_oidn.py --platform $build)" >&2
    exit 1
  fi
  cp "$libs"/*.so "$abi_dir"
  doc="$OIDN_ANDROID/$build/doc"
done

mkdir -p "$tree/assets/licenses/oidn"
for name in LICENSE.txt third-party-programs.txt third-party-programs-oneTBB.txt; do
  cp "$doc/$name" "$tree/assets/licenses/oidn/"
done
echo "oidn.sh: Open Image Denoise added for $(cd "$tree/lib" && echo *)" >&2
