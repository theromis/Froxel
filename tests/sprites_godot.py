# SPDX-License-Identifier: MIT
"""Import an export_sprites sheet into Godot and check it there.

Builds a small rigged model with a clip through `froxel run`, writes its
sheet, imports the PNG into a temporary Godot project, and checks from
GDScript: the imported texture's size and alpha, frame order (a Sprite2D
with hframes = directions and vframes = rows shows the metadata's frame
rectangles in index order), timing (SpriteFrames built from frameTags play
for the clip's length), the pivot (with the documented offset the pivot
pixel sits on the node's origin), and alignment (in each direction the
lowest opaque row is the same in every frame).

Needs Godot 4.3+ in GODOT_PATH (skipped without it) and a froxel binary
(FROXEL_BIN, default target/debug/froxel).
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

CHECK = """extends SceneTree

func _initialize() -> void:
\tvar meta: Dictionary = JSON.parse_string(FileAccess.get_file_as_string("res://sheet.sprites.json"))
\tvar texture := load("res://sheet.png") as Texture2D
\tvar report := {}
\tvar image := texture.get_image()
\tif image.is_compressed():
\t\timage.decompress()
\treport["size"] = [texture.get_width(), texture.get_height()]
\treport["alpha"] = image.detect_alpha() != Image.ALPHA_NONE
\treport["corner"] = image.get_pixel(0, 0).a
\tvar cell: Dictionary = meta["meta"]["cell"]
\tvar w := int(cell["w"])
\tvar h := int(cell["h"])
\tvar pivot := Vector2(meta["meta"]["pivot"]["x"], meta["meta"]["pivot"]["y"])
\t# Frame order: a Sprite2D grid shows frame i at the metadata's rectangle.
\tvar sprite := Sprite2D.new()
\tsprite.texture = texture
\tsprite.hframes = int(meta["meta"]["directions"])
\tsprite.vframes = int(meta["meta"]["rows"])
\tsprite.centered = true
\tsprite.offset = Vector2(w / 2.0 - pivot.x, h / 2.0 - pivot.y)
\tvar order_ok := true
\tvar pivot_ok := true
\tfor frame in meta["frames"]:
\t\tvar i := int(frame["index"])
\t\tsprite.frame = i
\t\tvar column := i % sprite.hframes
\t\tvar row := i / sprite.hframes
\t\tif column * w != int(frame["frame"]["x"]) or row * h != int(frame["frame"]["y"]):
\t\t\torder_ok = false
\t\t# The pivot pixel, in the node's space, is its origin.
\t\tvar at := sprite.get_rect().position + Vector2(frame["pivot"]["x"], frame["pivot"]["y"])
\t\tif at.length() > 0.01:
\t\t\tpivot_ok = false
\treport["order"] = order_ok
\treport["pivot"] = pivot_ok
\t# Alignment: the lowest opaque row of each frame, by direction.
\tvar bottoms := {}
\tfor frame in meta["frames"]:
\t\tvar rect := Rect2i(int(frame["frame"]["x"]), int(frame["frame"]["y"]), w, h)
\t\tvar used := image.get_region(rect).get_used_rect()
\t\tvar d := str(frame["direction"])
\t\tif not bottoms.has(d):
\t\t\tbottoms[d] = []
\t\tbottoms[d].append(used.end.y)
\treport["bottoms"] = bottoms
\t# Timing: SpriteFrames from the tags, one animation per tag.
\tvar frames := SpriteFrames.new()
\tvar lengths := {}
\tfor tag in meta["meta"]["frameTags"]:
\t\tvar name: String = tag["name"]
\t\tframes.add_animation(name)
\t\tvar first: Dictionary = meta["frames"][int(tag["frames"][0])]
\t\tvar ms := float(first["duration"])
\t\tframes.set_animation_speed(name, 1000.0 / ms if ms > 0 else 1.0)
\t\tfor index in tag["frames"]:
\t\t\tvar f: Dictionary = meta["frames"][int(index)]
\t\t\tvar atlas := AtlasTexture.new()
\t\t\tatlas.atlas = texture
\t\t\tatlas.region = Rect2(f["frame"]["x"], f["frame"]["y"], w, h)
\t\t\tframes.add_frame(name, atlas, float(f["duration"]) / ms if ms > 0 else 1.0)
\t\tvar total := 0.0
\t\tfor k in frames.get_frame_count(name):
\t\t\ttotal += frames.get_frame_duration(name, k) / frames.get_animation_speed(name)
\t\tlengths[name] = total
\treport["lengths"] = lengths
\tprint("REPORT=", JSON.stringify(report))
\tquit(0)
"""


def run(*args):
    proc = subprocess.run([str(BIN), "run", *args], capture_output=True, text=True)
    if proc.returncode:
        raise SystemExit(f"froxel run {args[0]}: {proc.stderr or proc.stdout}")
    return json.loads(proc.stdout)


def main() -> int:
    godot = os.environ.get("GODOT_PATH")
    if not godot:
        print("skipped: set GODOT_PATH to Godot 4.3+")
        return 0
    if not BIN.is_file():
        print(f"build froxel first: {BIN} is missing", file=sys.stderr)
        return 1
    work = pathlib.Path(tempfile.mkdtemp(prefix="froxel-sprites-godot-"))
    try:
        model = str(work / "figure.vox")

        def step(tool, args, first=False, object=None):
            extra = [] if first else ["--input", model]
            if object is not None:
                extra += ["--object", str(object)]
            return run(tool, *extra, "--out", model, "--json", json.dumps(args))

        step("fill_box", {"min": [0, 0, 0], "max": [3, 3, 5], "palette": 1}, first=True)
        step("fill_box", {"min": [4, 1, 4], "max": [7, 1, 4], "palette": 2})
        step("split_object", {"slots": [2], "name": "Arm"})
        step("add_bone", {"name": "root", "pivot": [2, 2, 0]})
        step("add_bone", {"name": "arm", "parent": "root", "pivot": [4, 1.5, 4.5]})
        step("bind_object", {"index": 1, "bone": "arm"})
        step("add_clip", {"name": "wave"})
        step("set_clip_keys", {"name": "wave", "bone": "arm", "keys": [
            {"time": 0}, {"time": 0.5, "rotation": [0, -0.3826834, 0, 0.9238795]}, {"time": 1}]})
        project = work / "project"
        project.mkdir()
        (project / "project.godot").write_text("config_version=5\n[application]\nconfig/name=\"sprites\"\n")
        reply = run("export_sprites", "--input", model, "--json", json.dumps({
            "path": str(project / "sheet.png"), "directions": 4, "width": 64, "height": 64,
            "rows": [{"pose": "rest"}, {"clip": "wave", "fps": 8}]}))
        meta = json.loads((project / "sheet.sprites.json").read_text())
        (project / "check.gd").write_text(CHECK)
        subprocess.run([godot, "--headless", "--path", str(project), "--import"],
                       capture_output=True, text=True, timeout=300)
        proc = subprocess.run([godot, "--headless", "--path", str(project), "--script", "res://check.gd"],
                              capture_output=True, text=True, timeout=300)
        lines = [l for l in proc.stdout.splitlines() if l.startswith("REPORT=")]
        if not lines:
            print(proc.stdout, proc.stderr, file=sys.stderr)
            return 1
        report = json.loads(lines[0][len("REPORT="):])
        failures = []
        if report["size"] != [reply["width"], reply["height"]]:
            failures.append(f"size {report['size']} is not {reply['width']} x {reply['height']}")
        if not report["alpha"] or report["corner"] != 0:
            failures.append("the sheet lost its transparent background")
        if not report["order"]:
            failures.append("Sprite2D frames are not in the metadata's order")
        if not report["pivot"]:
            failures.append("the documented offset does not put the pivot on the origin")
        for direction, bottoms in report["bottoms"].items():
            if len(set(bottoms)) != 1:
                failures.append(f"direction {direction} moves: bottoms {bottoms}")
        rows = reply["rows"]
        if rows != 9:
            failures.append(f"expected 1 rest row and 8 clip frames, got {rows}")
        for direction in range(4):
            length = report["lengths"][f"wave d{direction}"]
            if abs(length - 1.0) > 1e-3:
                failures.append(f"wave d{direction} plays {length} s, not 1 s")
        if len(meta["frames"]) != 36:
            failures.append(f"{len(meta['frames'])} frames, not 36")
        for failure in failures:
            print("FAIL:", failure, file=sys.stderr)
        if failures:
            return 1
        print(f"ok: {reply['width']}x{reply['height']} sheet, 36 frames, imported by Godot")
        return 0
    finally:
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
