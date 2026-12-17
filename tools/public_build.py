"""Run a Cargo build with portable Rust source paths, then inspect the output."""
import os
from pathlib import Path
import subprocess
import sys

import privacy


def build(args):
    env = os.environ.copy()
    encoded = env.get("CARGO_ENCODED_RUSTFLAGS")
    flags = encoded.split("\x1f") if encoded else env.get("RUSTFLAGS", "").split()
    # rustc uses the last matching prefix. Map the checkout last when nested.
    home = Path.home()
    root = Path(__file__).resolve().parents[1]
    for key, path in [
        ("host", home),
        ("toolchain", Path(env.get("RUSTUP_HOME", home / ".rustup"))),
        ("cargo", Path(env.get("CARGO_HOME", home / ".cargo"))),
        ("froxel", root),
    ]:
        for prefix in dict.fromkeys([str(path), str(path.resolve()), path.as_posix()]):
            flags.append(f"--remap-path-prefix={prefix}=/src/{key}")
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
    subprocess.run(["cargo", *args], env=env, check=True)
    target = Path(env.get("CARGO_TARGET_DIR", root / "target"))
    if "--target-dir" in args:
        target = Path(args[args.index("--target-dir") + 1])
    triple = args[args.index("--target") + 1] if "--target" in args else ""
    profile = "release" if "--release" in args else "debug"
    if args[:2] == ["apk", "build"]:
        output = target / profile / "apk" / "froxel.apk"
    elif "staticlib" in args:
        # The visionOS core (packaging/visionos/bundle.sh): `cargo rustc --crate-type staticlib`.
        output = target / triple / profile / "libfroxel.a"
    else:
        suffix = ".exe" if "windows" in triple or (not triple and os.name == "nt") else ""
        output = target / triple / profile / ("froxel" + suffix)
    for name, data, binary in privacy.programs([output]):
        labels = list(privacy.findings(data, name, binary))
        if not data or labels:
            raise SystemExit(f"Unsafe or empty build: {name} {labels}")
        print(f"Checked {name}")


if __name__ == "__main__":
    build(sys.argv[1:])
