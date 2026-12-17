"""Check tracked content or compiled Froxel programs without printing matching data."""
import argparse
import collections
import pathlib
import re
import subprocess
import sys
import zipfile

RULES = {
    "home path": rb"[/\\](?:users|home)[/\\]+[\w. -]{1,128}[/\\]|/root/\.(?:cargo|rustup)/|/var[/]folders/",
    "personal email": rb"@(?:gmail|icloud|outlook)\.com\b",
    "internal project": rb"frog[ _-]?world|pumpy[ _-]?zoo|bubble[ _-]?stop|jumpy[ _-]?arcade|lonje[ _-]?games",
    "private layout": rb"~[/]work/|scripts[/]player/pond_camera|themes[/]world/level_|scenes[/]regions/old_pond",
    "device": rb"\b(?:ZY[0-9A-Z]{8}|[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12})\b",
    "assistant text": rb"\b(?:code[x]|chat[g]pt|claude[ ]code)\b",
    "credential": rb"-----BEGIN (?:RSA |EC |OPENSSH )?PRIVATE KEY-----|gh[pousr]_[a-z0-9]{35,}|github_pat_[a-z0-9_]{70,}|AKIA[A-Z0-9]{16}|AIza[0-9A-Za-z_-]{35}|sk-proj-[a-z0-9_-]{40,}",
}
PATTERNS = {k: re.compile(v, re.I) for k, v in RULES.items()}
# Public plugin installation, packaging and registry references.
PLUGIN_DOCS = {"README.md", "CHANGELOG.md", "docs/mcp.md", "docs/registries.md",
               "docs/releasing.md", "tools/sync_versions.py", ".github/workflows/release.yml"}


def findings(data, name="", binary=False):
    if b"\x00" in data:
        # Windows paths and metadata can be UTF-16.
        data = data.replace(b"\x00", b"")
    for label, pattern in PATTERNS.items():
        if label == "assistant text" and name in PLUGIN_DOCS:
            if not re.search(rb"\b(?:code[x]|chat[g]pt)\b", data):
                continue
        if label == "device" and binary:
            continue  # Executables contain unrelated build UUIDs.
        if label in {"personal email", "home path", "device"} and name in {
            "vendor/eframe/Cargo.toml", "vendor/egui-wgpu/Cargo.toml", "vendor/winit/Cargo.toml",
            "vendor/eframe/src/native/file_storage.rs", "vendor/eframe/src/web/web_logger.rs",
            "vendor/winit/src/event.rs",
        }:
            continue
        if pattern.search(data):
            yield label


def tracked():
    for item in subprocess.check_output(["git", "ls-files", "-z"]).split(b"\0"):
        if not item:
            continue
        path = pathlib.Path(item.decode())
        if path.is_symlink():
            raise SystemExit(f"Unexpected symlink: {path}")
        if not path.is_file():
            raise SystemExit(f"Missing tracked file: {path}")
        yield path.as_posix(), item + b"\n" + path.read_bytes(), False


def programs(paths):
    for path in paths:
        if path.suffix == ".apk":
            with zipfile.ZipFile(path) as apk:
                libs = [n for n in apk.namelist() if n.endswith("/libfroxel.so")]
                if not libs:
                    raise SystemExit("Missing Froxel native library")
                for lib in libs:
                    yield lib, apk.read(lib), True
        else:
            yield path.name, path.read_bytes(), True


def history():
    # Only report object ids and categories. Never print matching secret values.
    names = {}
    for row in subprocess.check_output(["git", "rev-list", "--objects", "--all"]).splitlines():
        oid, _, name = row.partition(b" ")
        names[oid] = name.decode(errors="replace")
    with subprocess.Popen(["git", "cat-file", "--batch"], stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE) as proc:
        for oid, name in names.items():
            proc.stdin.write(oid + b"\n")
            proc.stdin.flush()
            _, kind, size = proc.stdout.readline().split()
            data = proc.stdout.read(int(size))
            assert proc.stdout.read(1) == b"\n"
            if kind == b"tree":
                continue
            if kind != b"blob":
                data = data.partition(b"\n\n")[2]
            yield name, name.encode() + b"\n" + data, kind.decode(), oid.decode()[:12]
        proc.stdin.close()
        if proc.wait():
            raise SystemExit("Git object scan failed")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--history", action="store_true")
    parser.add_argument("programs", nargs="*", type=pathlib.Path)
    args = parser.parse_args()
    counts = collections.Counter()
    if args.history:
        for name, data, kind, oid in history():
            for label in findings(data, name):
                counts[kind, label] += 1
                if label == "credential" or counts[kind, label] == 1:
                    print(kind, oid, label)
        for key, count in sorted(counts.items()):
            print(*key, count)
    else:
        for name, data, binary in programs(args.programs) if args.programs else tracked():
            if not data:
                raise SystemExit(f"Empty program: {name}")
            for label in findings(data, name, binary):
                print(name, label)
                counts[label] += 1
    return int(bool(counts))


if __name__ == "__main__":
    sys.exit(main())
