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

    def test_sprite_sidecars_are_json_and_preserve_recipe(self):
        image = self.base / "hero.froxel.png"
        recipe = image.with_suffix(".json")
        recipe.write_text('{"layers":[]}')
        def export(**options):
            command = [ROOT / "target/release/froxel", "run", "export_sprites",
                       "--input", ROOT / "examples/frog.vox", "--json",
                       json.dumps({"path": str(image), "directions": 4, **options})]
            return json.loads(subprocess.check_output(command))["metadata"]

        original = Path(export())
        self.assertEqual(original, image.with_suffix(".sprites.json"))
        self.assertIsInstance(json.loads(original.read_text())["frames"], list)
        before = original.read_bytes()
        self.assertIsNone(export(metadataFormat="none", directions=8))
        self.assertEqual(before, original.read_bytes())
        self.assertFalse(image.with_suffix(".sprites.yaml").exists())
        self.assertEqual(recipe.read_text(), '{"layers":[]}')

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
            self.assertEqual(info["meta"]["image"], "sprites.png")
            with Image.open(folder / "sprites.png") as image:
                self.assertEqual(image.size, (16 * 96, 96))
                for frame in info["frames"]:
                    x = frame["frame"]["x"]
                    tile = image.crop((x, 0, x + 96, 96)).getchannel("A")
                    box = tile.getbbox()
                    # Inside the 2-pixel padding, on a clear background.
                    self.assertTrue(box[0] >= 2 and box[1] >= 2 and box[2] <= 94 and box[3] <= 94, box)
                    self.assertEqual(tile.getpixel((0, 0)), 0)
                    self.assertEqual(frame["pivot"], info["meta"]["pivot"])

    def test_a_step_recipe_named_alone_is_refused(self):
        self.build(ROOT / "examples/library/Island_Hamlet.froxel.json", ok=False)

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

    def test_catalog_saves_json_only(self):
        page = (self.build(ROOT / "examples/library/Alpine.froxel.json") / "index.html").read_text()
        self.assertIn("Save JSON", page)
        self.assertNotIn("YAML", page)

    def test_modifier_layers_build(self):
        recipe = {"layers": [
            {"tool": "fill_box", "arguments": {"min": [0, 0, 0], "max": [3, 1, 2], "palette": 1}},
            {"tool": "set_modifiers", "arguments": {"modifiers": [
                {"type": "mirror", "axis": "x"},
                {"type": "recolor", "from": 1, "to": 2, "enabled": False}]}},
        ]}
        path = self.base / "A.froxel.json"
        path.write_text(json.dumps(recipe))
        folder = self.build(path, "--directions", "4") / "asset-0001"
        self.assertEqual(json.loads((folder / "recipe.json").read_text()), recipe)
        self.assertIn(b"MVMD", (folder / "model.vox").read_bytes())

    def test_yaml_recipes_are_refused_with_what_to_do(self):
        standalone = self.base / "old.froxel.yaml"
        standalone.write_text("layers: []\n")
        overlay = self.base / "tint.yml"
        overlay.write_text("layers: []\n")
        for args in [[standalone], [ROOT / "examples/frog.vox", "--recipe", overlay]]:
            with self.subTest(args=args):
                output = self.base / "out"
                result = subprocess.run([sys.executable, TOOL, *args, "--output", output],
                                        text=True, capture_output=True)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("save the recipe as JSON", result.stderr)
                self.assertFalse(output.exists())

    def test_failed_layer_leaves_no_partial_library(self):
        recipe = self.base / "bad.froxel.json"
        recipe.write_text('{"layers":[{"tool":"missing","arguments":{}}]}')
        self.assertFalse(self.build(recipe, ok=False).exists())


if __name__ == "__main__":
    unittest.main()
