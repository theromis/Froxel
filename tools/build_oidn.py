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
"""

import argparse
import hashlib
import os
import platform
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
}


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
        return {183: "aarch64", 62: "x86_64"}.get(int.from_bytes(head[18:20], "little"), "other")
    if head[:2] == b"MZ":
        pe = int.from_bytes(head[0x3C:0x40], "little")
        machine = int.from_bytes(head[pe + 4 : pe + 6], "little")
        return {0xAA64: "aarch64", 0x8664: "x86_64"}.get(machine, "other")
    return "unknown"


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


def configure(source, build, prefix, family, extra):
    args = ["cmake", "-S", source, "-B", build, "-D", "CMAKE_BUILD_TYPE=Release"]
    args += ["-D", f"CMAKE_INSTALL_PREFIX={prefix}"]
    if family == "windows":
        # The newest Visual Studio CMake finds, building for ARM64.
        args += ["-A", "ARM64"]
    run(*args, *extra)


def build_install(build, jobs):
    run("cmake", "--build", build, "--config", "Release", "--parallel", str(jobs))
    run("cmake", "--install", build, "--config", "Release")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("out", type=Path, help="the package folder to write (replaced)")
    parser.add_argument(
        "--platform",
        choices=["linux-aarch64", "windows-arm64"],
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
    ispc_dir = fetch("ispc-linux-aarch64" if family == "linux" else "ispc-windows")
    ispc = ispc_dir / "bin" / ("ispc.exe" if family == "windows" else "ispc")

    work = cache_dir() / f"build-{VERSION}"
    shutil.rmtree(work, ignore_errors=True)
    tbb = work / "tbb"
    configure(
        tbb_source,
        work / "tbb-build",
        tbb,
        family,
        ["-D", "TBB_TEST=OFF", "-D", "TBB_EXAMPLES=OFF", "-D", "TBB_STRICT=OFF"],
    )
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
    configure(oidn, work / "oidn-build", out, family, extra)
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
    missing = [name for name in EXPECTED[family] if not (libs / name).exists()]
    if missing:
        sys.exit(f"build_oidn: the build has no {', '.join(missing)} in {libs}")
    for file in EXPECTED[family]:
        built_for = machine_of((libs / file).resolve())
        if built_for != "aarch64":
            sys.exit(f"build_oidn: {file} is built for {built_for}, not aarch64")
    shutil.rmtree(work, ignore_errors=True)
    done = time.monotonic()
    print(
        f"build_oidn: downloads and oneTBB {fetched - started:.0f} s, OIDN {done - fetched:.0f} s, into {out}",
        file=sys.stderr,
    )


if __name__ == "__main__":
    main()
