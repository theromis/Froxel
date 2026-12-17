#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Run the scene baselines, one scene per process, and print a Markdown
report with the machine's details (docs/editor-benchmark.md).

    python3 tools/scene_benchmark.py [--scenes dense,sparse,objects,stroke,level] [--runs 3]

Builds the test binary with `cargo test --no-run` (under the machine's
shared build lock when there is one) and runs the ignored
`scene_benchmark` test with FROXEL_BENCH_SCENE set. With several runs the
median of each figure is reported.
"""

import argparse
import json
import os
import pathlib
import platform
import shutil
import statistics
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[1]
LOCK = pathlib.Path.home() / ".cache" / "one-build.lock"
SCENES = ["dense", "sparse", "objects", "stroke", "level"]


def locked(command):
    if shutil.which("lockf") and LOCK.parent.is_dir():
        return ["lockf", "-k", str(LOCK), *command]
    return command


def test_binary():
    out = subprocess.run(
        locked(["cargo", "test", "--offline", "--bin", "froxel", "--no-run", "--message-format=json"]),
        cwd=ROOT, capture_output=True, text=True, check=True).stdout
    for line in out.splitlines():
        try:
            item = json.loads(line)
        except json.JSONDecodeError:
            continue
        if item.get("reason") == "compiler-artifact" and item.get("executable") and item["target"]["name"] == "froxel":
            return item["executable"]
    raise SystemExit("no test binary in cargo's output")


def machine():
    def sysctl(key):
        try:
            return subprocess.run(["sysctl", "-n", key], capture_output=True, text=True).stdout.strip()
        except FileNotFoundError:
            return ""
    rev = subprocess.run(["git", "rev-parse", "--short", "HEAD"], cwd=ROOT,
                         capture_output=True, text=True).stdout.strip()
    memory = sysctl("hw.memsize")
    return {
        "model": sysctl("hw.model") or platform.machine(),
        "cpu": sysctl("machdep.cpu.brand_string") or platform.processor(),
        "cores": os.cpu_count(),
        "memoryGiB": round(int(memory) / 2**30) if memory.isdigit() else None,
        "os": f"{platform.system()} {platform.release()}",
        "commit": rev,
    }


def run(binary, scene):
    env = dict(os.environ, FROXEL_BENCH_SCENE=scene)
    out = subprocess.run([binary, "--exact", "state::scene_benchmark::scene_benchmark",
                          "--ignored", "--nocapture", "--test-threads", "1"],
                         env=env, capture_output=True, text=True)
    for line in out.stdout.splitlines():
        # libtest may print its "test ... " status on the same line.
        if "BENCH {" in line:
            return json.loads(line[line.index("BENCH {") + 6:].split("}\n")[0])
    raise SystemExit(f"{scene}: no result\n{out.stdout}\n{out.stderr}")


def median(results, key):
    values = [r[key] for r in results if r.get(key) is not None]
    return statistics.median(values) if values else None


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--scenes", default=",".join(SCENES))
    parser.add_argument("--runs", type=int, default=3)
    args = parser.parse_args()
    binary = test_binary()
    rows = []
    for scene in args.scenes.split(","):
        results = [run(binary, scene) for _ in range(args.runs)]
        first = results[0]
        row = {key: median(results, key) if isinstance(value, (int, float)) else value
               for key, value in first.items()}
        rows.append(row)
    info = machine()
    print(f"Machine: {info['model']}, {info['cpu']}, {info['cores']} cores, "
          f"{info['memoryGiB']} GiB, {info['os']}; commit {info['commit']}; "
          f"median of {args.runs} runs, test profile.\n")
    columns = [("Scene", "scene"), ("Cells", "cells"), ("Objects", "objects"),
               ("Save", "saveMs"), ("Load", "loadMs"), ("Full mesh", "meshFullMs"),
               ("Resync", "resyncMs"), ("Rebuilt", "resyncChunks"),
               ("Quads", "quads"), ("Preview 512²", "previewMs"),
               ("Frame p50", "frameP50Ms"), ("Frame p95", "frameP95Ms"),
               ("Frame max", "frameMaxMs"), ("Undo", "undoMs"), ("Redo", "redoMs"),
               ("Peak MiB", "peakMiB")]
    print("| " + " | ".join(c[0] for c in columns) + " |")
    print("| --- |" + " ---: |" * (len(columns) - 1))
    for row in rows:
        cells = []
        for _, key in columns:
            value = row.get(key)
            if isinstance(value, float):
                cells.append(f"{value:,.2f}" if value < 100 else f"{value:,.0f}")
            elif isinstance(value, int):
                cells.append(f"{value:,}")
            else:
                cells.append(str(value) if value is not None else "—")
        print("| " + " | ".join(cells) + " |")
    stroke = next((r for r in rows if r["scene"] == "stroke"), None)
    if stroke:
        print(f"\nStroke: 2,000 stamps of a radius-8 round brush made "
              f"{stroke['cellsAfter']:,} cells in {stroke['strokeMs']:,.0f} ms.")
    print("\n```json")
    print(json.dumps({"machine": info, "results": rows}, indent=1))
    print("```")


if __name__ == "__main__":
    sys.exit(main())
