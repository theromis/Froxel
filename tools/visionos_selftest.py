#!/usr/bin/env python3
"""Run Froxel Space's scripted self-test in a visionOS simulator and check it.

    tools/visionos_selftest.py [--app PATH] [--timeout 300] [--keep]

The app is a simulator build (packaging/visionos/bundle.sh simulator; by
default target/visionos-xcode/Build/Products/Release-xrsimulator). A
simulator of its own is created for the run from the newest visionOS
runtime and deleted afterwards (--keep leaves it), so a simulator someone
else is using is never touched. The app is launched with -froxel-selftest,
which places a model, edits it, undoes, redoes, saves, opens the library,
exports USDZ, and drives synthetic hands, printing a FROXEL_SELFTEST line
per step. The run fails when a step is missing, a step reports a failure,
or the edit counts differ from the expected ones. Exits 0 on a pass.
"""

import argparse
import json
import pathlib
import re
import subprocess
import sys
import time

BUNDLE = "com.lonje.froxel.tabletop"
DEFAULT_APP = "target/visionos-xcode/Build/Products/Release-xrsimulator/FroxelTabletop.app"
# Every step the self-test reports, in order; the last ends the run.
STEPS = [
    "immersive", "start", "head", "place", "confirm", "tap", "stroke", "undo", "redo", "save",
    "reset", "library-list", "library-open", "grab-begin", "grab-end",
    "brush-mirror", "library-save", "library-reopen", "usdz", "hands-optin",
    "hands-fallback", "hands-hover", "hands-tap", "hands-stroke",
    "hands-lost", "hands-mode", "hands-duplicate", "hands-undo", "hands-redo",
    "hands-dock", "hands-hold", "hands-done",
]
# The editing core's counts after the scripted edits (docs/research/visionos-rust-progress.md).
EXPECT = {
    "place": ["stage=candidate"],
    "confirm": ["stage=placed"],
    "tap": ["cells=1 ", "undo=1 ", "redo=0"],
    "stroke": ["cells=6 ", "undo=2 "],
    "undo": ["cells=1 ", "undo=1 ", "redo=1"],
    "redo": ["cells=6 ", "undo=2 ", "redo=0"],
    "save": ["unsaved=false"],
}
# Steps reported only when something went wrong.
ERRORS = {"library", "hands-error"}
FAILURE = re.compile(r"\bfail(ed|s)?\b", re.I)


def run(*args, check=True):
    return subprocess.run(args, check=check, capture_output=True, text=True).stdout


def newest_runtime():
    runtimes = json.loads(run("xcrun", "simctl", "list", "runtimes", "available", "-j"))["runtimes"]
    vision = [r for r in runtimes if r.get("platform") == "visionOS" or "xrOS" in r["identifier"]]
    if not vision:
        sys.exit("visionos_selftest: no visionOS simulator runtime is installed")
    vision.sort(key=lambda r: [int(p) for p in r["version"].split(".")])
    runtime = vision[-1]
    types = [t["identifier"] for t in runtime.get("supportedDeviceTypes", [])]
    if not types:
        sys.exit(f"visionos_selftest: {runtime['name']} lists no device type")
    return runtime, types[0]


def check(lines):
    """The problems in the self-test's lines; empty when it passed."""
    steps = {}
    problems = []
    for line in lines:
        step, _, text = line.partition(" ")
        steps.setdefault(step, text)
        if step in ERRORS or FAILURE.search(text):
            problems.append(f"{step}: {text}")
    for step in STEPS:
        if step not in steps:
            problems.append(f"{step}: missing")
    for step, parts in EXPECT.items():
        text = steps.get(step, "") + " "
        for part in parts:
            if step in steps and part not in text:
                problems.append(f"{step}: expected {part.strip()} in {steps[step]!r}")
    return problems


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--app", type=pathlib.Path, default=pathlib.Path(DEFAULT_APP))
    parser.add_argument("--timeout", type=int, default=300, help="seconds to wait for the last step")
    parser.add_argument("--keep", action="store_true", help="keep the simulator for a look")
    parser.add_argument("--log", type=pathlib.Path, default=pathlib.Path("target/visionos-xcode/selftest.err"))
    args = parser.parse_args()
    if not (args.app / "FroxelTabletop").exists():
        sys.exit(f"visionos_selftest: no app at {args.app}; run packaging/visionos/bundle.sh simulator")

    runtime, device_type = newest_runtime()
    udid = run("xcrun", "simctl", "create", "Froxel Space self-test", device_type, runtime["identifier"]).strip()
    print(f"simulator {runtime['name']}, {device_type.rsplit('.', 1)[-1]}")
    try:
        run("xcrun", "simctl", "boot", udid)
        run("xcrun", "simctl", "bootstatus", udid, "-b")
        run("xcrun", "simctl", "install", udid, str(args.app))
        args.log.parent.mkdir(parents=True, exist_ok=True)
        args.log.write_text("")
        run(
            "xcrun", "simctl", "launch", "--terminate-running-process",
            f"--stderr={args.log.resolve()}", udid, BUNDLE, "-froxel-selftest",
        )
        deadline = time.monotonic() + args.timeout
        lines = []
        while time.monotonic() < deadline:
            lines = [
                l.split("FROXEL_SELFTEST ", 1)[1]
                for l in args.log.read_text(errors="replace").splitlines()
                if "FROXEL_SELFTEST " in l
            ]
            if any(l.startswith(STEPS[-1] + " ") or l == STEPS[-1] for l in lines):
                break
            time.sleep(1)
        for line in lines:
            print("  " + line)
        problems = check(lines)
    finally:
        if not args.keep:
            run("xcrun", "simctl", "shutdown", udid, check=False)
            run("xcrun", "simctl", "delete", udid, check=False)
        else:
            print(f"kept simulator {udid}")
    if problems:
        print("FAILED:")
        for problem in problems:
            print("  " + problem)
        return 1
    print(f"passed: {len(STEPS)} steps")
    return 0


if __name__ == "__main__":
    sys.exit(main())
