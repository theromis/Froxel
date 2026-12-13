#!/usr/bin/env python3
"""Build Open Image Denoise from source where it has no official release.

OIDN 2.5.1 runs on ARM64 CPUs on Linux and Windows, but its releases carry
binaries for x86_64 Linux, x64 Windows, and macOS only. This script builds the
CPU device on Linux aarch64 and Windows arm64 (on such a machine: the result
is checked by running it) and lays the libraries out as the official archives
do, so tools/fetch_oidn.py installs them with `--package`:

    python3 tools/build_oidn.py dist/oidn
    python3 tools/fetch_oidn.py target/release --package dist/oidn

The output has `lib/` (Linux, RUNPATH `$ORIGIN/../lib`) or `bin/` (Windows)
and `doc/` with the licences. It needs CMake, a C++17 compiler (GCC or
MSVC) with Make or Visual Studio; it downloads, checks the SHA-256 of, and caches
the OIDN source, the ISPC compiler, and the oneTBB source in
~/.cache/froxel/oidn (or $FROXEL_OIDN_CACHE). The versions are the ones
OIDN's own scripts/build.py names for 2.5.1. The release workflow caches the
output by the version line below and this file's hash.

`--platform android-arm64` and `android-armv7` cross-compile with the Android
NDK (ANDROID_NDK_ROOT, or the newest under ANDROID_HOME/ndk) from a Linux
x86_64 or aarch64 or a macOS arm64 machine, for packaging/android/apk.sh and
bundle.sh (OIDN_ANDROID). They apply tools/oidn/android.patch, and for armv7
tools/oidn/arm32.patch, which are RenderKit/oidn#309 and #310: drop them once
an OIDN release has them. The output is `lib/` with plain `lib*.so` names
(an APK holds no others), stripped, libc++_shared.so from the NDK beside them,
and `doc/`.

`--platform ios-arm64` and `ios-arm64-simulator` build on macOS with Xcode
and its Metal toolchain (`xcodebuild -downloadComponent MetalToolchain`), for
packaging/ios/bundle.sh (OIDN_IOS). OIDN, its CPU and Metal devices, and
oneTBB are built static and linked into one `OpenImageDenoise.framework`
that exports the `oidn*` C API only: an iOS app embeds frameworks, not loose
libraries. They apply tools/oidn/ios.patch (ISPC objects for iOS, a part of
RenderKit/oidn#311), and android.patch, whose affinity shim is harmless
there. ISPC has no simulator target: for the simulator a wrapper compiles
its LLVM bitcode with clang. The output is the
framework and `doc/`.
"""

import argparse
import hashlib
import os
import platform
import plistlib
import shutil
import subprocess
import sys
import tarfile
import time
import urllib.request
import zipfile
from pathlib import Path

VERSION = "2.5.1"
ISPC = "1.30.0"
TBB = "2023.1.0"

SOURCES = {
    "oidn": (
        f"https://github.com/RenderKit/oidn/releases/download/v{VERSION}/oidn-{VERSION}.src.tar.gz",
        "e71fd043a70f1cc80e301d1b90df6c1f536098c4dd94baa612742f6db3369c36",
    ),
    "tbb": (
        f"https://github.com/uxlfoundation/oneTBB/archive/refs/tags/v{TBB}.tar.gz",
        "191288b52e1e6b17198000b64d77d194bb65e791be46ebc606e9b091781e2070",
    ),
    # Windows has only an x64 ISPC; Windows on ARM runs it emulated, and it
    # compiles for aarch64 as OIDN's build asks.
    "ispc-linux-aarch64": (
        f"https://github.com/ispc/ispc/releases/download/v{ISPC}/ispc-v{ISPC}-linux.aarch64.tar.gz",
        "509399c399ec162d746889458a10cc13797a1aed1c0164b2bd3faddf7d023f13",
    ),
    # The hosts that cross-compile for Android.
    "ispc-linux-x86_64": (
        f"https://github.com/ispc/ispc/releases/download/v{ISPC}/ispc-v{ISPC}-linux.tar.gz",
        "63e7d61037849fa1ed644f0398d21740ee9f880b9bf81f017c65eebe1d42c02b",
    ),
    "ispc-macos-arm64": (
        f"https://github.com/ispc/ispc/releases/download/v{ISPC}/ispc-v{ISPC}-macOS.arm64.tar.gz",
        "01b05547ee3bed3a428c1ba2e72ec98743c8ad848c7db11c725bcd1e77889626",
    ),
    "ispc-windows": (
        f"https://github.com/ispc/ispc/releases/download/v{ISPC}/ispc-v{ISPC}-windows.zip",
        "e126a78fd15f12475bac6204f2536b3986e07973127e4f8e7336c3d304c4a69f",
    ),
}

# The libraries tools/fetch_oidn.py takes from the output (its FILES).
EXPECTED = {
    "linux": [
        "libOpenImageDenoise.so.2",
        f"libOpenImageDenoise_core.so.{VERSION}",
        f"libOpenImageDenoise_device_cpu.so.{VERSION}",
        "libtbb.so.12",
    ],
    "windows": [
        "OpenImageDenoise.dll",
        "OpenImageDenoise_core.dll",
        "OpenImageDenoise_device_cpu.dll",
        "tbb12.dll",
    ],
    "android": [
        "libOpenImageDenoise.so",
        "libOpenImageDenoise_core.so",
        "libOpenImageDenoise_device_cpu.so",
        "libtbb.so",
        "libc++_shared.so",
    ],
}

# Android platform: (NDK ABI, clang target triple, ELF machine, the patches).
ANDROID = {
    "android-arm64": ("arm64-v8a", "aarch64-linux-android", "aarch64", ["android.patch"]),
    "android-armv7": ("armeabi-v7a", "arm-linux-androideabi", "arm", ["android.patch", "arm32.patch"]),
}
# iOS platform: (Xcode SDK, the compiler's minimum-version flag, Info.plist platform).
IOS = {
    "ios-arm64": ("iphoneos", "-miphoneos-version-min", "iPhoneOS"),
    "ios-arm64-simulator": ("iphonesimulator", "-mios-simulator-version-min", "iPhoneSimulator"),
}
# MinimumOSVersion of packaging/ios/bundle.sh.
IOS_MIN = "16.0"
IOS_FRAMEWORKS = ["Foundation", "Accelerate", "Metal", "MetalPerformanceShaders", "MetalPerformanceShadersGraph"]
# Froxel's min_sdk_version (Cargo.toml).
ANDROID_API = 24
PATCHES = Path(__file__).resolve().parent / "oidn"


def host():
    system = platform.system()
    machine = platform.machine().lower()
    if machine not in ("aarch64", "arm64"):
        return None
    return {"Linux": "linux-aarch64", "Windows": "windows-arm64"}.get(system)


def machine_of(path):
    """The CPU a shared library is built for: ELF e_machine or PE Machine."""
    with open(path, "rb") as handle:
        head = handle.read(4096)
    if head[:4] == b"\x7fELF":
        return {183: "aarch64", 62: "x86_64", 40: "arm"}.get(int.from_bytes(head[18:20], "little"), "other")
    if head[:2] == b"MZ":
        pe = int.from_bytes(head[0x3C:0x40], "little")
        machine = int.from_bytes(head[pe + 4 : pe + 6], "little")
        return {0xAA64: "aarch64", 0x8664: "x86_64"}.get(machine, "other")
    return "unknown"


def android_ispc():
    """The ISPC download that runs on this machine, for an Android build."""
    system = platform.system()
    machine = platform.machine().lower()
    key = {
        ("Linux", "x86_64"): "ispc-linux-x86_64",
        ("Linux", "amd64"): "ispc-linux-x86_64",
        ("Linux", "aarch64"): "ispc-linux-aarch64",
        ("Darwin", "arm64"): "ispc-macos-arm64",
    }.get((system, machine))
    if key is None:
        sys.exit(f"build_oidn: no ISPC to cross-compile for Android from {system} {machine}")
    return key


def ndk_root():
    for name in ("ANDROID_NDK_ROOT", "ANDROID_NDK_HOME"):
        value = os.environ.get(name)
        if value and Path(value).is_dir():
            return Path(value)
    home = os.environ.get("ANDROID_HOME") or os.environ.get("ANDROID_SDK_ROOT")
    if home and (Path(home) / "ndk").is_dir():
        versions = sorted(
            (entry for entry in (Path(home) / "ndk").iterdir() if entry.is_dir()),
            key=lambda entry: [int(part) if part.isdigit() else 0 for part in entry.name.split(".")],
        )
        if versions:
            return versions[-1]
    sys.exit("build_oidn: set ANDROID_NDK_ROOT (or ANDROID_HOME with an NDK under ndk/)")


def ndk_bin(ndk, name):
    (prebuilt,) = (ndk / "toolchains" / "llvm" / "prebuilt").iterdir()
    return prebuilt / "bin" / name, prebuilt / "sysroot"


def cache_dir():
    base = os.environ.get("FROXEL_OIDN_CACHE")
    return Path(base) if base else Path.home() / ".cache" / "froxel" / "oidn"


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for block in iter(lambda: handle.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def fetch(key):
    """The checked download for `key`, extracted once; returns its top folder."""
    url, expected = SOURCES[key]
    root = cache_dir() / "src"
    root.mkdir(parents=True, exist_ok=True)
    archive = root / f"{key}-{url.rsplit('/', 1)[1]}"
    if not archive.exists() or sha256(archive) != expected:
        print(f"build_oidn: downloading {url}", file=sys.stderr)
        part = archive.with_name(archive.name + ".part")
        with urllib.request.urlopen(url) as response, open(part, "wb") as out:
            shutil.copyfileobj(response, out)
        actual = sha256(part)
        if actual != expected:
            part.unlink()
            sys.exit(f"build_oidn: {url} has SHA-256 {actual}, expected {expected}")
        part.replace(archive)
    folder = root / f"{key}-{expected[:12]}"
    if not folder.is_dir():
        scratch = root / f"{folder.name}.part"
        shutil.rmtree(scratch, ignore_errors=True)
        scratch.mkdir()
        if archive.name.endswith(".zip"):
            with zipfile.ZipFile(archive) as zipped:
                zipped.extractall(scratch)
        else:
            with tarfile.open(archive) as tarred:
                tarred.extractall(scratch, filter="tar")
        scratch.replace(folder)
    (top,) = [entry for entry in folder.iterdir() if entry.is_dir()]
    return top


def run(*args, cwd=None):
    print("build_oidn:", " ".join(str(arg) for arg in args), file=sys.stderr, flush=True)
    subprocess.run([str(arg) for arg in args], check=True, cwd=cwd)


def configure(source, build, prefix, family, extra, android=None, ios=None):
    args = ["cmake", "-S", source, "-B", build, "-D", "CMAKE_BUILD_TYPE=Release"]
    args += ["-D", f"CMAKE_INSTALL_PREFIX={prefix}"]
    if ios:
        args += [
            "-D", "CMAKE_SYSTEM_NAME=iOS",
            "-D", f"CMAKE_OSX_SYSROOT={ios}",
            "-D", "CMAKE_OSX_ARCHITECTURES=arm64",
            "-D", f"CMAKE_OSX_DEPLOYMENT_TARGET={IOS_MIN}",
            "-D", "BUILD_SHARED_LIBS=OFF",
        ]  # fmt: skip
    if family == "windows":
        # The newest Visual Studio CMake finds, building for ARM64.
        args += ["-A", "ARM64"]
    if android:
        ndk, abi = android
        args += [
            "-D", f"CMAKE_TOOLCHAIN_FILE={ndk / 'build' / 'cmake' / 'android.toolchain.cmake'}",
            "-D", f"ANDROID_ABI={abi}",
            "-D", f"ANDROID_PLATFORM=android-{ANDROID_API}",
            # One C++ runtime for OIDN's libraries and oneTBB, shipped beside them.
            "-D", "ANDROID_STL=c++_shared",
        ]  # fmt: skip
    run(*args, *extra)


def simulator_ispc(work, ispc):
    """A wrapper for OIDN's build: ISPC has no iOS simulator target, and the
    linker refuses its iOS objects in a simulator library. It emits LLVM
    bitcode instead, which clang compiles for the simulator."""
    wrapper = work / "ispc-simulator"
    work.mkdir(parents=True, exist_ok=True)
    wrapper.write_text(
        f"""#!/bin/sh
out=""
prev=""
for arg in "$@"; do
  if [ "$prev" = -o ]; then out=$arg; fi
  prev=$arg
done
if [ -z "$out" ]; then exec "{ispc}" "$@"; fi
"{ispc}" "$@" --emit-llvm -o "$out.bc" || exit 1
exec xcrun -sdk iphonesimulator clang -c -target arm64-apple-ios{IOS_MIN}-simulator -O3 "$out.bc" -o "$out"
"""
    )
    wrapper.chmod(0o755)
    return wrapper


def ios_framework(out, libs, tbb_libs, sdk, min_flag, plist_platform, source):
    """Links the static OIDN and oneTBB into out/OpenImageDenoise.framework."""
    framework = out / "OpenImageDenoise.framework"
    framework.mkdir(parents=True)
    binary = framework / "OpenImageDenoise"
    exports = out / "exports.txt"
    exports.write_text("_oidn*\n")
    oidn_libs = [libs / f"libOpenImageDenoise{part}.a" for part in ["", "_core", "_device_cpu", "_device_metal"]]
    args = ["xcrun", "-sdk", sdk, "clang++", "-dynamiclib", "-arch", "arm64", f"{min_flag}={IOS_MIN}"]
    args += ["-o", binary, "-install_name", "@rpath/OpenImageDenoise.framework/OpenImageDenoise"]
    args += [f"-Wl,-exported_symbols_list,{exports}", "-Wl,-dead_strip", f"-Wl,-force_load,{oidn_libs[0]}"]
    args += [*oidn_libs[1:], tbb_libs / "libtbb.a"]
    for name in IOS_FRAMEWORKS:
        args += ["-framework", name]
    run(*args)
    exports.unlink()
    run("xcrun", "strip", "-x", binary)
    plist = {
        "CFBundleIdentifier": "com.lonje.froxel.oidn",
        "CFBundleName": "OpenImageDenoise",
        "CFBundleExecutable": "OpenImageDenoise",
        "CFBundlePackageType": "FMWK",
        "CFBundleShortVersionString": VERSION,
        "CFBundleVersion": VERSION,
        "CFBundleSupportedPlatforms": [plist_platform],
        "MinimumOSVersion": IOS_MIN,
    }
    with open(framework / "Info.plist", "wb") as handle:
        plistlib.dump(plist, handle)
    doc = out / "doc"
    doc.mkdir()
    for name in ["LICENSE.txt", "third-party-programs.txt", "third-party-programs-oneTBB.txt"]:
        shutil.copyfile(source / name, doc / name)
    built = subprocess.run(["lipo", "-archs", binary], check=True, capture_output=True, text=True).stdout.split()
    if built != ["arm64"]:
        sys.exit(f"build_oidn: the framework is built for {built}, not arm64")
    symbols = subprocess.run(["nm", "-gU", binary], check=True, capture_output=True, text=True).stdout
    if " _oidnNewDevice" not in symbols:
        sys.exit("build_oidn: the framework does not export oidnNewDevice")


def build_install(build, jobs):
    run("cmake", "--build", build, "--config", "Release", "--parallel", str(jobs))
    run("cmake", "--install", build, "--config", "Release")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("out", type=Path, help="the package folder to write (replaced)")
    parser.add_argument(
        "--platform",
        choices=["linux-aarch64", "windows-arm64", *ANDROID, *IOS],
        help="defaults to this machine (pass it where Python runs emulated)",
    )
    parser.add_argument("--jobs", type=int, default=os.cpu_count() or 2)
    args = parser.parse_args()
    name = args.platform or host()
    if name is None:
        sys.exit("build_oidn: run on Linux aarch64 or Windows arm64 (the platforms without an official OIDN build)")
    family = name.split("-")[0]
    started = time.monotonic()
    oidn = fetch("oidn")
    tbb_source = fetch("tbb")
    if family == "android":
        abi, triple, cpu, patches = ANDROID[name]
        ndk = ndk_root()
        android = (ndk, abi)
        ispc_key = android_ispc()
    elif family == "ios":
        if (platform.system(), platform.machine()) != ("Darwin", "arm64"):
            sys.exit("build_oidn: the iOS platforms build on an arm64 Mac with Xcode")
        sdk, min_flag, plist_platform = IOS[name]
        cpu, patches, android = "arm64", ["android.patch", "ios.patch"], None
        ispc_key = "ispc-macos-arm64"
    else:
        cpu, patches, android = "aarch64", [], None
        ispc_key = "ispc-linux-aarch64" if family == "linux" else "ispc-windows"
    ispc_dir = fetch(ispc_key)
    ispc = ispc_dir / "bin" / ("ispc.exe" if family == "windows" else "ispc")

    work = cache_dir() / f"build-{VERSION}"
    shutil.rmtree(work, ignore_errors=True)
    if patches:
        # The cached source stays as released; the patched copy is this build's.
        source = work / "oidn-src"
        shutil.copytree(oidn, source)
        for patch in patches:
            run("git", "apply", "-p1", PATCHES / patch, cwd=source)
        oidn = source
    if name == "ios-arm64-simulator":
        ispc = simulator_ispc(work, ispc)
    tbb = work / "tbb"
    tbb_extra = ["-D", "TBB_TEST=OFF", "-D", "TBB_EXAMPLES=OFF", "-D", "TBB_STRICT=OFF"]
    if android:
        # The NDK's lld refuses version script entries oneTBB does not define.
        tbb_extra += ["-D", "CMAKE_SHARED_LINKER_FLAGS=-Wl,--undefined-version"]
    ios = sdk if family == "ios" else None
    configure(tbb_source, work / "tbb-build", tbb, family, tbb_extra, android, ios)
    build_install(work / "tbb-build", args.jobs)
    fetched = time.monotonic()

    out = args.out.resolve()
    shutil.rmtree(out, ignore_errors=True)
    extra = [
        "-D", f"TBB_ROOT={tbb}",
        "-D", f"ISPC_EXECUTABLE={ispc}",
        "-D", "OIDN_APPS=OFF",
        # As the official archives: RUNPATH $ORIGIN/../lib, oneTBB installed beside.
        "-D", "OIDN_ZIP_MODE=ON",
        "-D", "OIDN_INSTALL_DEPENDENCIES=ON",
    ]  # fmt: skip
    if family == "windows":
        # LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, as upstream.
        extra += ["-D", "OIDN_DEPENDENTLOADFLAG=0x00001100"]
    if android:
        # The NDK toolchain searches packages under the sysroot only.
        extra += ["-D", f"CMAKE_FIND_ROOT_PATH={tbb}"]
    if ios:
        # Static libraries, linked into one framework below; Metal for Apple GPUs.
        prefix = work / "oidn"
        extra += ["-D", f"CMAKE_FIND_ROOT_PATH={tbb}", "-D", "OIDN_STATIC_LIB=ON", "-D", "OIDN_DEVICE_METAL=ON"]
        configure(oidn, work / "oidn-build", prefix, family, extra, ios=ios)
        build_install(work / "oidn-build", args.jobs)
        ios_framework(out, prefix / "lib", tbb / "lib", sdk, min_flag, plist_platform, oidn)
        shutil.rmtree(work, ignore_errors=True)
        print(f"build_oidn: OIDN for {name} in {time.monotonic() - started:.0f} s, into {out}", file=sys.stderr)
        return
    configure(oidn, work / "oidn-build", out, family, extra, android)
    build_install(work / "oidn-build", args.jobs)

    doc = out / "doc"
    doc.mkdir(exist_ok=True)
    for name in ["LICENSE.txt", "third-party-programs.txt", "third-party-programs-oneTBB.txt"]:
        if not (doc / name).exists():
            shutil.copyfile(oidn / name, doc / name)
    libs = out / ("bin" if family == "windows" else "lib")
    if family == "windows" and not (libs / "tbb12.dll").exists():
        # OIDN_INSTALL_DEPENDENCIES installs oneTBB on Linux, but not on Windows,
        # where OIDN finds it without its CMake package: copy it as the archives have it.
        shutil.copyfile(tbb / "bin" / "tbb12.dll", libs / "tbb12.dll")
    if android:
        strip, sysroot = ndk_bin(ndk, "llvm-strip")
        shutil.copyfile(sysroot / "usr" / "lib" / triple / "libc++_shared.so", libs / "libc++_shared.so")
        # An APK holds the libraries alone: no headers, CMake files, or symbols.
        for extra_dir in (out / "include", libs / "cmake"):
            shutil.rmtree(extra_dir, ignore_errors=True)
        for file in EXPECTED[family]:
            run(strip, "--strip-unneeded", libs / file)
    missing = [name for name in EXPECTED[family] if not (libs / name).exists()]
    if missing:
        sys.exit(f"build_oidn: the build has no {', '.join(missing)} in {libs}")
    for file in EXPECTED[family]:
        built_for = machine_of((libs / file).resolve())
        if built_for != cpu:
            sys.exit(f"build_oidn: {file} is built for {built_for}, not {cpu}")
    shutil.rmtree(work, ignore_errors=True)
    done = time.monotonic()
    print(
        f"build_oidn: downloads and oneTBB {fetched - started:.0f} s, OIDN {done - fetched:.0f} s, into {out}",
        file=sys.stderr,
    )


if __name__ == "__main__":
    main()
