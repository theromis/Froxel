"""Black-box checks for docs/audit-2026-12-15.md. Use a freshly built CLI."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
BIN = Path(os.environ.get("FROXEL_BIN", ROOT / "target/release/froxel")).resolve()


class ModifierAudit(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.call("fill_box", {"min": [-5] * 3, "max": [5] * 3, "palette": 2}, dest="cube")

    def invoke(self, name, args, src=None, dest=None):
        cmd = [BIN, "run", name, "--json", json.dumps(args)]
        if src:
            cmd.extend(["--input", self.root / (src + ".vox")])
        if dest:
            cmd.extend(["--out", self.root / (dest + ".vox")])
        return subprocess.run(cmd, capture_output=True, text=True, timeout=30)

    def call(self, *args, **kwargs):
        result = self.invoke(*args, **kwargs)
        self.assertEqual(result.returncode, 0, result.stderr)
        return json.loads(result.stdout)

    def test_noise_reload(self):
        for seed in [1, 2, 11, 99]:
            with self.subTest(seed=seed):
                stack = {"modifiers": [{"type": "noise", "amplitude": 3, "scale": 5, "seed": seed}]}
                before = self.call("set_modifiers", stack, "cube", "noise")
                self.assertFalse(before["edited"])
                state = self.call("get_modifiers", {}, "noise")
                self.assertEqual(state["voxels"], before["voxels"])
                self.assertFalse(state["edited"], "An untouched noise stack was classified as hand-edited")
                self.call("set_modifiers", stack, "noise", "again")
                self.assertFalse(self.call("get_modifiers", {}, "again")["edited"])

    def test_same_name(self):
        shutil.copyfile(ROOT / "examples/frog.vox", self.root / "frog.vox")
        self.call("set_object", {"index": 1, "name": "body"}, "frog", "two")
        operation = {"object": 1, "modifiers": [{"type": "recolor", "from": 1, "to": 2}]}
        before = self.call("set_modifiers", operation, "two", "result")
        objects = [self.call("get_modifiers", {"object": i}, "result") for i in [0, 1]]
        self.assertEqual([i for i, obj in enumerate(objects) if obj["modifiers"]], [1])
        self.assertEqual(objects[1]["sourceVoxels"], before["sourceVoxels"])
        self.assertFalse(objects[1]["edited"])

    def test_empty_result_keeps_its_stack(self):
        # One voxel under Bevel 1 leaves no voxel; the save must keep the
        # object, its stack, and its source (docs/modifier-save-review.md).
        self.call("fill_box", {"min": [4, 0, 0], "max": [4, 0, 0], "palette": 2}, dest="lone")
        bevel = {"type": "bevel", "size": 1}
        made = self.call("set_modifiers", {"modifiers": [bevel]}, "lone", "kept")
        self.assertEqual((made["sourceVoxels"], made["voxels"]), (1, 0))
        for name in ["kept", "again"]:
            state = self.call("get_modifiers", {}, name)
            self.assertEqual((state["sourceVoxels"], state["voxels"]), (1, 0), name)
            self.assertEqual([m["type"] for m in state["modifiers"]["modifiers"]], ["bevel"])
            self.assertFalse(state["edited"])
            if name == "kept":
                # A second save of the reopened file keeps it too.
                self.call("set_modifiers", {"modifiers": [bevel]}, "kept", "again")
        off = dict(bevel, enabled=False)
        back = self.call("set_modifiers", {"modifiers": [off]}, "again", "off")
        self.assertEqual(back["voxels"], 1)

    def test_stack_limit(self):
        layer = {"type": "recolor", "from": 1, "to": 2, "enabled": False}
        for count in [256, 257]:
            with self.subTest(count=count):
                dest = f"stack-{count}"
                result = self.invoke("set_modifiers", {"modifiers": [layer] * count}, "cube", dest)
                if count == 257 and result.returncode:
                    # Refusal before writing is a valid fix. A crash or unrelated error is not.
                    self.assertGreater(result.returncode, 0)
                    self.assertRegex(result.stderr.lower(), r"modifier|stack")
                    self.assertRegex(result.stderr.lower(), r"256|limit|too many|maximum")
                    self.assertFalse((self.root / (dest + ".vox")).exists())
                    continue
                self.assertEqual(result.returncode, 0, result.stderr)
                data = self.call("get_modifiers", {}, dest)
                self.assertEqual(len(data["modifiers"]["modifiers"]), count)


if __name__ == "__main__":
    unittest.main()
