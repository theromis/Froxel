#!/usr/bin/env python3
"""Build the browser version: a folder that any web server can hand out.

    python3 tools/build_web.py                    # dist/web
    python3 tools/build_web.py --serve 8080       # and open http://localhost:8080
    python3 tools/build_web.py --zip dist/release/froxel-0.8.3-web.zip

It compiles the program for wasm32-unknown-unknown (`rustup target add
wasm32-unknown-unknown`), lets wasm-bindgen write the JavaScript around it,
and puts the page of `web/`, the icons, and the licences beside them.

wasm-bindgen has to be the version that Cargo.lock names. The official
program is downloaded once into ~/.cache/froxel/wasm-bindgen (or
$FROXEL_BINDGEN_CACHE) and its SHA-256 is checked; `--wasm-bindgen PATH`
takes one that is there already. A new version in Cargo.lock needs its
digests here, from the release page.
"""

import argparse
import hashlib
import http.server
import json
import os
import platform
import re
import shutil
import subprocess
import sys
import tarfile
import tomllib
import urllib.request
import zipfile
from pathlib import Path

import privacy
import public_build

ROOT = Path(__file__).resolve().parents[1]
TRIPLE = "wasm32-unknown-unknown"
URL = "https://github.com/wasm-bindgen/wasm-bindgen/releases/download/{v}/wasm-bindgen-{v}-{host}.tar.gz"

# The SHA-256 of each official archive, by version (the release page's).
DIGESTS = {
    "0.2.129": {
        "x86_64-unknown-linux-musl": "82d12bb940e2d4e72e0d5605387fc1b8ca179044e012b620f0ce4e7440e8320e",
        "aarch64-unknown-linux-musl": "2ed4351c35dd9440308bbb02767d47ea278efe851a52465300f3c94f5b6c2a87",
        "aarch64-apple-darwin": "81d4a23d56b3c3eb8187658329116d50e0b228a93b343825fb71f70179051cd1",
        "x86_64-apple-darwin": "7e028879a68ec53dae14048b55cc5215f6df75b17a9c1426fac8fa086d3202fd",
        "x86_64-pc-windows-msvc": "79e348c169d0c10c0b287647f1e753d0985353ca96800bc29be8f4261baf13e6",
    },
}

ICONS = {
    "favicon.ico": "packaging/icons/froxel.ico",
    "icon-192.png": "packaging/android/res/mipmap-xxxhdpi/ic_launcher.png",
    "icon-512.png": "packaging/icons/hicolor/512x512.png",
    "icon-opaque-512.png": "fastlane/metadata/android/en-US/images/icon.png",
}
# Fonts in the program with licences of their own.
ASSETS = ["assets/fonts/NOTICE", "assets/fonts/LICENSE", "assets/icons/NOTICE", "assets/icons/LICENSE"]
LICENSE_FILE = re.compile(r"(licen[cs]e|copying|copyright|notice|unlicense)", re.I)

MIT = """Copyright (c) {authors}

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
"""


def fail(message):
    sys.exit(f"build_web: {message}")


def versions():
    """Froxel's version, and the wasm-bindgen that Cargo.lock names."""
    froxel = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]
    locked = tomllib.loads((ROOT / "Cargo.lock").read_text())["package"]
    return froxel, next(p["version"] for p in locked if p["name"] == "wasm-bindgen")


def file_name(version):
    """The build's files. wasm-bindgen takes what follows a dot for an
    extension and writes another over it."""
    return "froxel-" + re.sub(r"[^0-9A-Za-z-]", "_", version)


def host():
    machine = {"arm64": "aarch64", "aarch64": "aarch64", "x86_64": "x86_64", "amd64": "x86_64"}.get(
        platform.machine().lower()
    )
    system = {"Darwin": "apple-darwin", "Linux": "unknown-linux-musl", "Windows": "pc-windows-msvc"}.get(
        platform.system()
    )
    return f"{machine}-{system}" if machine and system else None


def bindgen(version):
    """The official wasm-bindgen program, downloaded once."""
    name = host()
    expected = DIGESTS.get(version, {}).get(name)
    if not expected:
        fail(f"no digest for wasm-bindgen {version} on {name}; pass --wasm-bindgen, or add it to DIGESTS")
    cache = Path(os.environ.get("FROXEL_BINDGEN_CACHE") or Path.home() / ".cache/froxel/wasm-bindgen")
    folder = f"wasm-bindgen-{version}-{name}"
    archive = cache / f"{folder}.tar.gz"
    cache.mkdir(parents=True, exist_ok=True)
    if not archive.exists() or digest(archive) != expected:
        url = URL.format(v=version, host=name)
        print(f"build_web: downloading {url}", file=sys.stderr)
        part = archive.with_suffix(".part")
        with urllib.request.urlopen(url) as response, open(part, "wb") as out:
            shutil.copyfileobj(response, out)
        actual = digest(part)
        if actual != expected:
            part.unlink()
            fail(f"{url} has SHA-256 {actual}, expected {expected}")
        part.replace(archive)
    program = "wasm-bindgen.exe" if "windows" in name else "wasm-bindgen"
    # Only the program, from the archive that was just checked.
    with tarfile.open(archive) as tarred:
        tarred.extract(f"{folder}/{program}", cache, filter="data")
    return cache / folder / program


def digest(path):
    with open(path, "rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def check_imports(script):
    """rustc before 1.96 links a missing C function as an import from "env",
    which no browser has: the page would load everything and then fail."""
    names = set(re.findall(r"""^import .*? from ["']([^"']+)["']""", script, re.M))
    if wrong := sorted(name for name in names if not name.startswith("./snippets/")):
        fail(f"the program imports {', '.join(wrong)}, which a browser does not have")


def fill(text, values):
    """Put the values in for `@NAME@` and the like in the page's files."""
    return re.sub(r"@([A-Z]+)@", lambda match: str(values[match[1]]), text)


def write_page(out, version, size):
    """The page of web/ and its icons, for a program of `size` bytes."""
    values = {"VERSION": version, "NAME": file_name(version), "SIZE": size}
    for path in sorted((ROOT / "web").iterdir()):
        # wasm-bindgen copies the script that the program itself names.
        if path.name != "page.js":
            (out / path.name).write_text(fill(path.read_text(), values))
    for icon, source in ICONS.items():
        shutil.copyfile(ROOT / source, out / icon)


def crates():
    """Every crate in the program: what Froxel uses in a browser, without
    what only its build and its tests use."""
    metadata = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", TRIPLE],
        cwd=ROOT,
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    data = json.loads(metadata)
    packages = {package["id"]: package for package in data["packages"]}
    nodes = {node["id"]: node for node in data["resolve"]["nodes"]}
    root = data["resolve"]["root"]
    seen, todo = {root}, [root]
    while todo:
        for used in nodes[todo.pop()]["deps"]:
            if used["pkg"] not in seen and any(kind["kind"] is None for kind in used["dep_kinds"]):
                seen.add(used["pkg"])
                todo.append(used["pkg"])
    found = [packages[package] for package in seen - {root}]
    return sorted(found, key=lambda package: (package["name"], package["version"]))


def texts(package):
    """The licence texts in a crate's folder, with those of its fonts."""
    folder = Path(package["manifest_path"]).parent
    files = [path for path in folder.iterdir() if LICENSE_FILE.match(path.name) and path.is_file()]
    files += folder.glob("fonts/*.txt")
    return [path.read_text(encoding="utf-8", errors="replace") for path in sorted(files)]


def licenses(version, packages, own):
    """One text file with what the licences of everything in the program ask
    to hand on: each text once, under the names it covers. `own` are Froxel's
    own licence and those of the fonts it adds."""
    texts_of = {}
    lines = []
    without = []
    apache = None

    def add(name, text):
        nonlocal apache
        key = " ".join(text.split())
        texts_of.setdefault(key, ([], text.strip("\n")))[0].append(name)
        if apache is None and key.startswith("Apache License Version 2.0, January 2004"):
            apache = text

    for name, text in own:
        add(name, text)
    for package in packages:
        name = f"{package['name']} {package['version']}"
        license_name = package["license"] or "its own licence"
        source = package["repository"] or f"https://crates.io/crates/{package['name']}"
        lines.append(f"  {name}, {license_name}, {source}")
        found = texts(package)
        for text in found:
            add(name, text)
        if not found:
            without.append((name, license_name, package["authors"]))
    for name, license_name, authors in without:
        if "Apache-2.0" in license_name and apache:
            add(name, apache)
        elif "MIT" in license_name:
            add(name, MIT.format(authors=", ".join(authors) or f"the {name.split()[0]} authors"))
        else:
            fail(f"{name} is under {license_name} and has no licence file")
    rule = "-" * 72
    out = [f"Froxel {version} for the browser, and the software in it.", ""]
    out += ["Its source: https://github.com/theromis/Froxel", "", "It contains:", ""]
    out += [*lines, "", "The licences follow, each text once under the names it covers."]
    for names, text in texts_of.values():
        out += ["", rule, *dict.fromkeys(names), rule, "", text]
    return "\n".join(out) + "\n"


def compile_program(target):
    """The program as rustc leaves it."""
    # Homebrew's cargo knows no other targets than its own.
    os.environ["PATH"] = f"{Path.home() / '.cargo/bin'}{os.pathsep}{os.environ['PATH']}"
    if target:
        os.environ["CARGO_TARGET_DIR"] = str(target)
    # The library of the Android app would be another froxel.wasm.
    public_build.build(["build", "--release", "--locked", "--target", TRIPLE, "--bin", "froxel"])
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    return target / TRIPLE / "release" / "froxel.wasm"


def find_tool(path):
    """The wasm-bindgen at `path`, or the official one, of the version that
    Cargo.lock names."""
    _, wanted = versions()
    tool = path or bindgen(wanted)
    has = subprocess.run([tool, "--version"], check=True, capture_output=True, text=True).stdout.split()[-1]
    if has != wanted:
        fail(f"{tool} is version {has}, and Cargo.lock names {wanted}")
    return tool


def build(program, out, tool):
    """Fill `out` with the page, its icons, the licences, and `program`."""
    version, _ = versions()
    # wasm-bindgen leaves an older build's files where they are.
    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True)
    name = file_name(version)
    subprocess.run(
        [tool, "--target", "web", "--no-typescript", "--remove-name-section", "--remove-producers-section"]
        + ["--omit-default-module-path", "--out-dir", out, "--out-name", name, program],
        check=True,
    )
    wasm = out / f"{name}_bg.wasm"
    check_imports((out / f"{name}.js").read_text())
    write_page(out, version, wasm.stat().st_size)
    for path in sorted(out.rglob("*")):
        if path.suffix in (".js", ".wasm", ".html", ".css", ".webmanifest"):
            found = list(privacy.findings(path.read_bytes(), path.name, path.suffix == ".wasm"))
            if found:
                fail(f"{path} has {', '.join(found)}")
    own = [(f"Froxel {version}", (ROOT / "LICENSE").read_text())]
    own += [(asset, (ROOT / asset).read_text()) for asset in ASSETS]
    (out / "licenses.txt").write_text(licenses(version, crates(), own))


def pack(folder, path):
    """The folder as a zip with index.html at its top, the same bytes for the
    same files."""
    path.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
        for file in sorted(file for file in folder.rglob("*") if file.is_file()):
            entry = zipfile.ZipInfo(file.relative_to(folder).as_posix(), (1980, 1, 1, 0, 0, 0))
            entry.compress_type = zipfile.ZIP_DEFLATED
            entry.external_attr = 0o644 << 16
            archive.writestr(entry, file.read_bytes())


class Handler(http.server.SimpleHTTPRequestHandler):
    extensions_map = {
        **http.server.SimpleHTTPRequestHandler.extensions_map,
        ".js": "text/javascript",
        ".wasm": "application/wasm",
        ".webmanifest": "application/manifest+json",
    }

    def end_headers(self):
        # The next build has files of the same names.
        self.send_header("Cache-Control", "no-store")
        super().end_headers()


def serve(folder, port):
    """Hand the folder out on this machine only. A browser gives WebGPU and
    the clipboard to HTTPS and to localhost."""
    address = ("127.0.0.1", port)
    with http.server.ThreadingHTTPServer(address, lambda *args: Handler(*args, directory=folder)) as server:
        print(f"http://localhost:{port}", flush=True)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            pass


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--out", type=Path, default=ROOT / "dist/web", help="the folder, emptied first")
    parser.add_argument("--zip", type=Path, help="pack the folder into this file too")
    parser.add_argument("--serve", type=int, metavar="PORT", help="hand it out on this machine until Ctrl+C")
    parser.add_argument("--wasm-bindgen", type=Path, help="use this program instead of downloading it")
    parser.add_argument("--target-dir", type=Path, help="cargo's target folder")
    parser.add_argument("--no-build", action="store_true", help="only serve or pack what --out has")
    args = parser.parse_args()
    if not args.no_build:
        # First, so that nobody waits for the program and then has no tool.
        tool = find_tool(args.wasm_bindgen)
        build(compile_program(args.target_dir), args.out, tool)
        size = sum(file.stat().st_size for file in args.out.rglob("*") if file.is_file())
        print(f"{args.out}: {size / 1e6:.1f} MB")
    if args.zip:
        pack(args.out, args.zip)
        print(f"{args.zip}: {args.zip.stat().st_size / 1e6:.1f} MB")
    if args.serve:
        serve(args.out, args.serve)


if __name__ == "__main__":
    main()
