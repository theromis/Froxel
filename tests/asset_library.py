"""Offline end-to-end checks. Build Froxel in release mode first."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from PIL import Image

ROOT = Path(__file__).resolve().parents[1]
TOOL = ROOT / "tools/asset_library.py"


class LibraryTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.base = Path(temporary.name)

    def build(self, source, *extra, ok=True):
        output = self.base / "out"
        result = subprocess.run([sys.executable, TOOL, source, "--output", output,
                                 "--size", "96", *extra], text=True, capture_output=True)
        self.assertEqual(result.returncode == 0, ok, result.stderr)
        return output

    def test_standalone_models_and_atlas(self):
        output = self.build(ROOT / "examples/library", "--directions", "16")
        manifest = json.loads((output / "library.json").read_text())
        self.assertEqual([m["name"] for m in manifest], ["Alpine", "Porcini"])
        for item in manifest:
            folder = output / item["folder"]
            self.assertFalse(item["findings"])
            self.assertEqual((folder / "model.glb").read_bytes()[:4], b"glTF")
            info = json.loads((folder / "sprites.json").read_text())
            self.assertEqual(len(info["frames"]), 16)
            with Image.open(folder / "sprites.png") as image:
                self.assertEqual(image.size, (16 * 96, 96))
                for frame in info["frames"]:
                    x = frame["x"]
                    tile = image.crop((x, 0, x + 96, 96)).getchannel("A")
                    self.assertEqual(tile.getbbox()[3], 94)
                    self.assertEqual(tile.getpixel((0, 0)), 0)

    def test_source_kept_and_existing_output_refused(self):
        original = (ROOT / "examples/frog.vox").read_bytes()
        source = self.base / "a & b.vox"
        source.write_bytes(original)
        recipe = self.base / "recipe.json"
        recipe.write_text(json.dumps({"layers": [
            {"tool": "recolor", "arguments": {"from": 1, "to": 2}},
            {"enabled": False, "tool": "clear_object", "arguments": {}}],
            "poses": [{}, {"head": [0, 0, 0.130526, 0.991445]}]}))
        output = self.build(source, "--directions", "4", "--recipe", recipe, "--budget", "1")
        self.assertIn("a &amp; b", (output / "index.html").read_text())
        self.assertEqual(source.read_bytes(), original)
        folder = output / "asset-0001"
        self.assertNotEqual(original, (folder / "model.vox").read_bytes())
        self.assertIn("budget", (folder / "report.json").read_text())
        with Image.open(folder / "sprites.png") as image:
            self.assertEqual(image.size, (384, 192))
            self.assertNotEqual(image.crop((0, 0, 384, 96)).tobytes(),
                                image.crop((0, 96, 384, 192)).tobytes())
        marker = output / "keep.txt"
        marker.write_text("original")
        self.build(source, ok=False)
        self.assertEqual(marker.read_text(), "original")

    def test_failed_layer_leaves_no_partial_library(self):
        recipe = self.base / "bad.froxel.json"
        recipe.write_text('{"layers":[{"tool":"missing","arguments":{}}]}')
        self.assertFalse(self.build(recipe, ok=False).exists())


if __name__ == "__main__":
    unittest.main()
