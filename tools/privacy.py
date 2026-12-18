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
    "device": rb"\bZY[0-9A-Z]{8}\b",
    "device UUID": rb"\b[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}\b",
    "assistant text": rb"\b(?:code[x]|chat[g]pt|claude[ ]code)\b",
    "credential": rb"-----BEGIN (?:RSA |EC |OPENSSH )?PRIVATE KEY-----|gh[pousr]_[a-z0-9]{35,}|github_pat_[a-z0-9_]{70,}|AKIA[A-Z0-9]{16}|AIza[0-9A-Za-z_-]{35}|sk-proj-[a-z0-9_-]{40,}",
}
PATTERNS = {k: re.compile(v, re.I) for k, v in RULES.items()}
# Only the reviewed plugin references are public. Other text in those
# files, including another mention on the same line, still gets checked.
PLUGIN_REFERENCES = {
    "README.md": ("In {}, the plugin adds the server",),
    "CHANGELOG.md": ("and {} keeps only the first 4096", "The repository is a {} plugin marketplace"),
    "docs/mcp.md": ("For {}, the repository is also a plugin", "server (in {}, `/mcp` and reconnect)"),
    "docs/registries.md": ("| {} plugin marketplace |", "## {} plugin marketplace",
                           "repository in {} does not start it as a project server"),
    "docs/releasing.md": ("`server.json`, the {}\n`.claude-plugin/plugin.json`",
                          "{} plugin is read from `main`"),
    "tools/sync_versions.py": ("the {} plugin.json",),
    ".github/workflows/release.yml": ("server.json, and the {}\n      # plugin carry",),
}
# Extract just ASCII-range UTF-16 runs in either byte order, even at odd offsets.
# Removing every NUL would join unrelated strings and destroy word boundaries.
# Reviewed third-party text in executables, blanked before the rules run there.
# Rust stores string literals end to end, so std's panic text "unreachable code"
# can run into the next literal (on x86_64 Linux, an X11 atom starting with "x").
# The Wayland title-bar font that sctk-adwaita embeds (Cantarell, SIL OFL) carries
# its author's public credit, as plain text and in UTF-16.
BINARY_TEXT = {
    "assistant text": (b"entered unreachable code",),
    "personal email": (b"Jakub Steiner (jimmac@" + b"gmail.com)",),
}
WIDE = re.compile(rb"[ -~](?:\x00[ -~]){3,}")
CLAUDE_TRAILER = re.compile(
    rb"(?im)^Co-Authored-By:[ \t]+Claude(?: [a-z0-9.\-]+)* <noreply@anthropic\.com>[ \t]*\r?$"
)


def findings(data, name="", binary=False):
    wide = b""
    if b"\x00" in data:
        wide = b"\n".join(m[0][::2] for m in WIDE.finditer(data))
    for label, pattern in PATTERNS.items():
        raw = data
        if label == "assistant text" and not binary and name in PLUGIN_REFERENCES:
            raw = raw.replace(b"\r\n", b"\n")
            for reference in PLUGIN_REFERENCES[name]:
                raw = raw.replace(reference.format("Claude" + " Code").encode(), b" ", 1)
        if label == "device UUID" and binary:
            continue  # Executables contain unrelated build UUIDs.
        text = wide
        if binary:
            for reference in BINARY_TEXT.get(label, ()):
                raw = raw.replace(reference, b" ")
                text = text.replace(reference, b" ")
        if label in {"personal email", "home path", "device", "device UUID"} and name in {
            "vendor/eframe/Cargo.toml", "vendor/egui-wgpu/Cargo.toml", "vendor/winit/Cargo.toml",
            "vendor/eframe/src/native/file_storage.rs", "vendor/eframe/src/web/web_logger.rs",
            "vendor/winit/src/event.rs",
        }:
            continue
        if pattern.search(raw) or pattern.search(text):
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
            if kind == b"commit":
                data = CLAUDE_TRAILER.sub(b"", data)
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
