"""Offline end-to-end checks. Build Froxel in release mode first."""

import importlib.util
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

from PIL import Image

ROOT = Path(__file__).resolve().parents[1]
TOOL = ROOT / "tools/asset_library.py"


requires_yaml = unittest.skipUnless(importlib.util.find_spec("yaml"), "Install PyYAML to test YAML recipes")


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

    @requires_yaml
    def test_sprite_sidecars_match_and_preserve_recipe(self):
        import yaml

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
        alternative = Path(export(metadataFormat="yaml"))
        self.assertEqual(alternative, image.with_suffix(".sprites.yaml"))
        self.assertEqual(json.loads(original.read_text()), yaml.safe_load(alternative.read_text()))
        before = [p.read_bytes() for p in (original, alternative)]
        self.assertIsNone(export(metadataFormat="none", directions=8))
        self.assertEqual(before, [p.read_bytes() for p in (original, alternative)])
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

    @requires_yaml
    def test_yaml_and_json_tree_match(self):
        folder = self.base / "mixed"
        folder.mkdir()
        original = (ROOT / "examples/library/Alpine.froxel.json").read_text()
        (folder / "A.froxel.json").write_text(original)
        (folder / "B.froxel.yaml").write_bytes((ROOT / "docs/recipes/Alpine.froxel.yaml").read_bytes())
        output = self.build(folder, "--directions", "4")
        self.assertEqual([item["name"] for item in json.loads((output / "library.json").read_text())], ["A", "B"])
        first, second = output / "asset-0001", output / "asset-0002"
        self.assertEqual(json.loads((second / "recipe.json").read_text()), json.loads(original))
        self.assertEqual((first / "sprites.png").read_bytes(), (second / "sprites.png").read_bytes())
        self.assertIn("Save YAML", (output / "index.html").read_text())

    @requires_yaml
    def test_modifier_layers_match_in_json_and_yaml(self):
        recipe = {"layers": [
            {"tool": "fill_box", "arguments": {"min": [0, 0, 0], "max": [3, 1, 2], "palette": 1}},
            {"tool": "set_modifiers", "arguments": {"modifiers": [
                {"type": "mirror", "axis": "x"},
                {"type": "recolor", "from": 1, "to": 2, "enabled": False}]}},
        ]}
        folder = self.base / "mods"
        folder.mkdir()
        (folder / "A.froxel.json").write_text(json.dumps(recipe))
        (folder / "B.froxel.yaml").write_text(
            "layers:\n"
            "  - tool: fill_box\n"
            "    arguments: {min: [0, 0, 0], max: [3, 1, 2], palette: 1}\n"
            "  - tool: set_modifiers\n"
            "    arguments:\n"
            "      modifiers:\n"
            "        - {type: mirror, axis: x}\n"
            "        - {type: recolor, from: 1, to: 2, enabled: false}\n")
        output = self.build(folder, "--directions", "4")
        first, second = output / "asset-0001", output / "asset-0002"
        self.assertEqual(json.loads((second / "recipe.json").read_text()), recipe)
        model = (first / "model.vox").read_bytes()
        self.assertEqual(model, (second / "model.vox").read_bytes())
        self.assertIn(b"MVMD", model)

    @unittest.skipUnless(shutil.which("node"), "Node runs the catalog export code")
    @requires_yaml
    def test_save_yaml_and_rebuild(self):
        original = ROOT / "examples/library/Alpine.froxel.json"
        page = (self.build(original) / "index.html").read_text()
        code = page[page.index("function recipeYaml"):page.index("for(const stack")]
        recipe = json.loads(original.read_text())
        for layer in recipe["layers"]:
            layer["enabled"] = True
        code += "process.stdout.write(recipeYaml(" + json.dumps(recipe) + "));"
        variant = self.base / "variant.froxel.yml"
        variant.write_bytes(subprocess.check_output(["node", "-e", code]))
        self.base = self.base / "rebuilt"
        rebuilt = self.build(variant) / "asset-0001"
        self.assertEqual(json.loads((rebuilt / "recipe.json").read_text()), recipe)

    @requires_yaml
    def test_yml_overlay(self):
        path = self.base / "tint.yml"
        path.write_text("layers:\n  - tool: recolor\n    arguments: {from: 1, to: 2}\n")
        folder = self.build(ROOT / "examples/frog.vox", "--recipe", path) / "asset-0001"
        self.assertEqual(json.loads((folder / "recipe.json").read_text())["layers"][0]["arguments"]["to"], 2)

    @requires_yaml
    def test_unsafe_or_ambiguous_yaml_is_rejected(self):
        path = self.base / "invalid.froxel.yml"
        for text in ["layers: [", "layers: []\nlayers: []", "layers: &x [*x]", "!!python/object:os.system {}"]:
            with self.subTest(text=text):
                path.write_text(text)
                self.assertFalse(self.build(path, ok=False).exists())

    def test_failed_layer_leaves_no_partial_library(self):
        recipe = self.base / "bad.froxel.json"
        recipe.write_text('{"layers":[{"tool":"missing","arguments":{}}]}')
        self.assertFalse(self.build(recipe, ok=False).exists())


if __name__ == "__main__":
    unittest.main()
