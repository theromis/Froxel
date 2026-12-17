# SPDX-License-Identifier: MIT
"""Refresh on save through the Blender add-on, against a headless bridge.

Needs Blender 4.2+ in BLENDER_PATH (skipped without it) and a froxel binary
(FROXEL_BIN, default target/debug/froxel). The add-on is loaded from
blender/froxel_bridge into a factory-startup Blender in the background.
"""

import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
BIN = pathlib.Path(os.environ.get("FROXEL_BIN", ROOT / "target" / "debug" / "froxel"))
VOX = ROOT / "tests" / "fixtures" / "examples" / "lily_pad.vox"

# Runs inside Blender: argv after "--" is the add-on folder, the session file,
# the two saves, and the live input they replace.
CHECK = r'''
import json, os, shutil, sys, time
import bpy
addons, session, both, seed_only, live = sys.argv[sys.argv.index("--") + 1:]
sys.path.insert(0, addons)
import froxel_bridge
froxel_bridge.register()
client = froxel_bridge._client
scene = bpy.context.scene
scene.froxel_refresh_on_save = True

def pump(until, seconds):
    limit = time.monotonic() + seconds
    while time.monotonic() < limit:
        client.poll()
        if until():
            return True
        time.sleep(0.02)
    return False

def item(name):
    return next(i for i in scene.froxel_params if i.socket_id == "0/" + name)

def swap(source):
    shutil.copy(source, live + ".part")
    os.replace(live + ".part", live)

def settled():
    return not client.dirty and client.refresh_id < 0 and client.export_id < 0 and client.status.startswith("Applied")

report = {}
client.connect(session)
report["schema"] = pump(lambda: len(scene.froxel_params) > 0, 30)
report["first"] = pump(settled, 60)
item("radius").number = 9.0
report["edited"] = pump(lambda: settled() and client.status == "Applied revision %d" % client.wanted, 60)
report["seen"] = pump(lambda: client.saves_seen >= 0, 10)
client.status = ""
swap(both)
report["refreshed"] = pump(lambda: settled() and client.saves_seen == 1, 60)
report["conflicts"] = client.conflicts
report["radius"] = item("radius").number
report["seed"] = item("seed").integer
report["status"] = client.status
client.status = ""
swap(seed_only)
report["exported"] = pump(lambda: settled() and client.saves_seen == 2, 60)
report["conflicts2"] = client.conflicts
report["seed2"] = item("seed").integer
report["radius2"] = item("radius").number
report["previews"] = sum(1 for o in bpy.data.objects if o.get("froxel_preview") == 1)
print("REFRESH=" + json.dumps(report))
client.close()
'''


def mcp(steps):
    calls = [dict(jsonrpc="2.0", id=1, method="initialize", params={})]
    for i, (name, args) in enumerate(steps, 2):
        calls.append(dict(jsonrpc="2.0", id=i, method="tools/call", params=dict(name=name, arguments=args)))
    done = subprocess.run([str(BIN), "mcp"], text=True, capture_output=True, timeout=120,
                          input="".join(json.dumps(call) + "\n" for call in calls), check=True)
    for reply in map(json.loads, done.stdout.splitlines()):
        assert "error" not in reply and not reply["result"].get("isError"), reply


def main():
    blender = os.environ.get("BLENDER_PATH", "")
    if not blender or not pathlib.Path(blender).is_file():
        print("skipped: set BLENDER_PATH to a Blender 4.2+ executable")
        return
    if not BIN.is_file():
        raise SystemExit(f"missing binary: {BIN}")
    work = pathlib.Path(tempfile.mkdtemp(prefix="froxel-blender-"))
    live = work / "live.vox"
    shutil.copy(VOX, live)
    both = work / "saved_both.vox"
    seed_only = work / "saved_seed.vox"
    mcp([("open_file", dict(path=str(VOX))), ("set_params", dict(values={"radius": 12, "seed": 5})),
         ("regenerate", {}), ("save_file", dict(path=str(both)))])
    mcp([("open_file", dict(path=str(both))), ("set_params", dict(values={"radius": 9, "seed": 7})),
         ("regenerate", {}), ("save_file", dict(path=str(seed_only)))])
    script = work / "check.py"
    script.write_text(CHECK)
    bridge = subprocess.Popen([str(BIN), "bridge", "--input", str(live), "--port", "0"],
                              stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    try:
        session = next(row.strip().split("=", 1)[1] for row in bridge.stdout
                       if row.startswith("FROXEL_SESSION="))
        done = subprocess.run(
            [blender, "--background", "--factory-startup", "--python", str(script), "--",
             str(ROOT / "blender"), session, str(both), str(seed_only), str(live)],
            capture_output=True, text=True, timeout=300,
        )
    finally:
        bridge.terminate()
        bridge.wait(timeout=10)
    line = next((row for row in done.stdout.splitlines() if row.startswith("REFRESH=")), None)
    if line is None:
        raise SystemExit(f"no REFRESH line:\n{done.stdout}\n{done.stderr}")
    report = json.loads(line[len("REFRESH="):])
    assert report["schema"] and report["first"] and report["edited"] and report["seen"], report
    assert report["refreshed"], report
    assert report["conflicts"] == ["0/radius"], report
    assert abs(report["radius"] - 9) < 1e-6 and report["seed"] == 5, report
    assert "kept yours" in report["status"], report
    assert report["exported"] and report["conflicts2"] == [], report
    assert report["seed2"] == 7 and abs(report["radius2"] - 9) < 1e-6, report
    assert report["previews"] > 0, report
    shutil.rmtree(work, ignore_errors=True)
    print("ok: Blender refresh on save keeps edited values, takes the rest, and imports the export")


if __name__ == "__main__":
    sys.exit(main())
