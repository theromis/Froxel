#!/usr/bin/env python3
"""Put the Open Image Denoise runtime libraries where Froxel loads them.

Froxel loads Open Image Denoise (OIDN) at run time (src/denoise.rs), so a
binary without it still starts and keeps the edge-aware filter. This script
downloads the official OIDN release for a platform, checks its SHA-256, and
copies the libraries the CPU device needs (plus Metal on Apple silicon) into
a folder:

    python3 tools/fetch_oidn.py target/release            # beside the binary
    python3 tools/fetch_oidn.py Froxel.app/Contents/Frameworks --platform macos-universal
    python3 tools/fetch_oidn.py dist/stage/froxel --platform windows-x64
    python3 tools/fetch_oidn.py target/release --package dist/oidn   # built here

On Linux the libraries go into `<dest>/lib/` (their RUNPATH is
`$ORIGIN/../lib`), on Windows beside the executable, on macOS into `<dest>`
itself, with `@loader_path` added to each library's rpaths and an ad-hoc
signature (the release job signs them again with the app). The download is
cached in ~/.cache/froxel/oidn (or $FROXEL_OIDN_CACHE).

Linux aarch64 and Windows arm64 have no official build: tools/build_oidn.py
builds one from source, and `--package <its output>` installs it here
(`--platform linux-aarch64` or `windows-arm64`). Linux riscv64, Windows x86,
FreeBSD, and phones have no OIDN at all; Froxel uses the filter there.
The Flatpak manifest (packaging/flatpak/com.lonje.Froxel.yml) names the same
Linux archive and digest: change both together.
"""

import argparse
import hashlib
import os
import platform
import shutil
import subprocess
import sys
import tarfile
import tempfile
import urllib.request
import zipfile
from pathlib import Path

VERSION = "2.5.1"
URL = "https://github.com/RenderKit/oidn/releases/download/v{v}/oidn-{v}.{suffix}"

# The SHA-256 of each official archive (the release page's digests).
ARCHIVES = {
    "macos-arm64": (
        "arm64.macos.tar.gz",
        "98e0aca8e7ab69e9f4f0191582a500fd8b0d9085d68662f18ab6469e934a6efd",
    ),
    "macos-x86_64": (
        "x86_64.macos.tar.gz",
        "a4341639005a33ce0d944bd7c771ce34de1465be7eb3189b7c3b5b0064429832",
    ),
    "linux-x86_64": (
        "x86_64.linux.tar.gz",
        "743c3e2aff8c220d5d70fe6cb970fb3d36f2702d2693c61d1d148e404cf37cd6",
    ),
    "windows-x64": (
        "x64.windows.zip",
        "f11f91bc072a5e3a564515724cb72ab8fcfbc445c84a84c197ff9b16cc01396f",
    ),
}

V = VERSION
# The files each platform ships, named as the libraries ask for them.
FILES = {
    "macos": [
        "libOpenImageDenoise.2.dylib",
        f"libOpenImageDenoise_core.{V}.dylib",
        f"libOpenImageDenoise_device_cpu.{V}.dylib",
        "libtbb.12.dylib",
    ],
    "linux": [
        "libOpenImageDenoise.so.2",
        f"libOpenImageDenoise_core.so.{V}",
        f"libOpenImageDenoise_device_cpu.so.{V}",
        "libtbb.so.12",
    ],
    "windows": [
        "OpenImageDenoise.dll",
        "OpenImageDenoise_core.dll",
        "OpenImageDenoise_device_cpu.dll",
        "tbb12.dll",
    ],
}
# Built by tools/build_oidn.py, installed only with --package.
BUILT = ["linux-aarch64", "windows-arm64"]
# Apple silicon also gets the Metal device, which OIDN prefers there.
METAL = f"libOpenImageDenoise_device_metal.{V}.dylib"


def host_platform():
    system = platform.system()
    machine = platform.machine().lower()
    if system == "Darwin":
        return "macos-arm64" if machine in ("arm64", "aarch64") else "macos-x86_64"
    if system == "Linux" and machine in ("x86_64", "amd64"):
        return "linux-x86_64"
    if system == "Linux" and machine in ("aarch64", "arm64"):
        return "linux-aarch64"
    if system == "Windows" and machine in ("amd64", "x86_64"):
        return "windows-x64"
    if system == "Windows" and machine in ("arm64", "aarch64"):
        return "windows-arm64"
    return None


def cache_dir():
    base = os.environ.get("FROXEL_OIDN_CACHE")
    return Path(base) if base else Path.home() / ".cache" / "froxel" / "oidn"


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for block in iter(lambda: handle.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def package(name):
    """The extracted official package for `name`, downloaded once."""
    suffix, expected = ARCHIVES[name]
    root = cache_dir()
    root.mkdir(parents=True, exist_ok=True)
    archive = root / f"oidn-{V}.{suffix}"
    if not archive.exists() or sha256(archive) != expected:
        url = URL.format(v=V, suffix=suffix)
        print(f"fetch_oidn: downloading {url}", file=sys.stderr)
        part = archive.with_suffix(archive.suffix + ".part")
        with urllib.request.urlopen(url) as response, open(part, "wb") as out:
            shutil.copyfileobj(response, out)
        actual = sha256(part)
        if actual != expected:
            part.unlink()
            sys.exit(f"fetch_oidn: {url} has SHA-256 {actual}, expected {expected}")
        part.replace(archive)
    folder = root / f"oidn-{V}.{suffix.split('.tar')[0].removesuffix('.zip')}"
    if not folder.is_dir():
        with tempfile.TemporaryDirectory(dir=root) as scratch:
            if suffix.endswith(".zip"):
                with zipfile.ZipFile(archive) as zipped:
                    zipped.extractall(scratch)
            else:
                with tarfile.open(archive) as tarred:
                    tarred.extractall(scratch, filter="tar")
            (Path(scratch) / folder.name).replace(folder)
    return folder


def run(*args):
    subprocess.run(args, check=True)


def macos_finish(path):
    """Let the library find its siblings in any folder, and sign it ad hoc."""
    rpaths = subprocess.run(["otool", "-l", str(path)], capture_output=True, text=True).stdout
    if "path @loader_path " not in rpaths:
        run("install_name_tool", "-add_rpath", "@loader_path", str(path))
    run("codesign", "--force", "--sign", "-", str(path))


def licenses(folder, dest):
    """OIDN's Apache-2.0 licence and its third-party notices (oneTBB)."""
    names = []
    for file, out in [
        ("LICENSE.txt", "OIDN-LICENSE.txt"),
        ("third-party-programs.txt", "OIDN-third-party-programs.txt"),
        ("third-party-programs-oneTBB.txt", "OIDN-third-party-programs-oneTBB.txt"),
    ]:
        if (folder / "doc" / file).exists():
            shutil.copyfile(folder / "doc" / file, dest / out)
            names.append(out)
    return names


def install(name, dest, built=None):
    family = name.split("-")[0]
    files = list(FILES[family])
    if family == "linux":
        dest = dest / "lib"
    dest.mkdir(parents=True, exist_ok=True)
    if name == "macos-universal":
        arm, intel = package("macos-arm64"), package("macos-x86_64")
        for file in files:
            out = dest / file
            out.unlink(missing_ok=True)
            run(
                "lipo",
                "-create",
                str((arm / "lib" / file).resolve()),
                str((intel / "lib" / file).resolve()),
                "-output",
                str(out),
            )
            macos_finish(out)
        return dest, files + licenses(arm, dest)
    folder = built or package(name)
    if name == "macos-arm64":
        files.append(METAL)
    source = folder / ("bin" if family == "windows" else "lib")
    for file in files:
        out = dest / file
        out.unlink(missing_ok=True)
        shutil.copyfile((source / file).resolve(), out)
        os.chmod(out, 0o755)
        if family == "macos":
            macos_finish(out)
    return dest, files + licenses(folder, dest)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("dest", type=Path, help="the folder of the froxel binary (or the app's Frameworks)")
    parser.add_argument(
        "--platform",
        choices=sorted(ARCHIVES) + ["macos-universal"] + BUILT,
        help="defaults to this machine",
    )
    parser.add_argument(
        "--package",
        type=Path,
        help="install from this folder (tools/build_oidn.py's output, or an extracted archive) instead of downloading",
    )
    args = parser.parse_args()
    name = args.platform or host_platform()
    if name is None:
        sys.exit("fetch_oidn: no Open Image Denoise build for this platform; Froxel keeps the edge filter")
    if name in BUILT and args.package is None:
        sys.exit(f"fetch_oidn: {name} has no official Open Image Denoise build; make one with tools/build_oidn.py and pass --package")
    if args.package is not None and name == "macos-universal":
        sys.exit("fetch_oidn: --package takes one architecture, not macos-universal")
    dest, files = install(name, args.dest, args.package)
    for file in files:
        print(dest / file)


if __name__ == "__main__":
    main()
