"""Checks of tools/build_web.py and of the page in web/, without a build."""
import json
import pathlib
import re
import sys
import tempfile
import unittest
import zipfile
from unittest import mock

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
sys.modules.pop("build_web", None)
import build_web

VALUES = {"VERSION": "0.8.3", "NAME": "froxel-0_8_3", "SIZE": 1234}


def page(name):
    return (ROOT / "web" / name).read_text()


class BuildTests(unittest.TestCase):
    def test_the_locked_wasm_bindgen_has_its_digests(self):
        _, wanted = build_web.versions()
        digests = build_web.DIGESTS[wanted]
        self.assertEqual(len(digests), 5)
        for digest in digests.values():
            self.assertRegex(digest, r"^[0-9a-f]{64}$")

    def test_each_kind_of_computer_finds_its_digest(self):
        _, wanted = build_web.versions()
        for system, machine in (("Darwin", "arm64"), ("Linux", "x86_64"), ("Windows", "AMD64")):
            with mock.patch("platform.system", return_value=system):
                with mock.patch("platform.machine", return_value=machine):
                    self.assertIn(build_web.host(), build_web.DIGESTS[wanted])

    def test_a_missing_tool_stops_it_before_the_long_build(self):
        with mock.patch.object(sys, "argv", ["build_web.py"]):
            with mock.patch.object(build_web, "host", return_value=None):
                with mock.patch.object(build_web, "compile_program") as compiled:
                    with self.assertRaises(SystemExit):
                        build_web.main()
        compiled.assert_not_called()

    def test_the_files_have_no_dot_in_their_names(self):
        self.assertEqual(build_web.file_name("0.8.3"), "froxel-0_8_3")
        self.assertEqual(build_web.file_name("1.0.0-beta.1"), "froxel-1_0_0-beta_1")

    def test_an_import_from_c_is_refused(self):
        own = "import { load } from './snippets/froxel-1/web/page.js';\nfunction env() {}\n"
        build_web.check_imports(own)
        for text in ('import * as __wbg_star0 from "env";', "import * as import1 from 'env';"):
            with self.assertRaises(SystemExit):
                build_web.check_imports(own + text)

    def test_every_name_in_the_page_is_filled_in(self):
        for path in (ROOT / "web").iterdir():
            if path.name == "page.js":
                continue
            text = build_web.fill(path.read_text(), VALUES)
            self.assertNotRegex(text, r"@[A-Z]+@", path.name)
        self.assertIn('"froxel-0_8_3"', build_web.fill(page("start.js"), VALUES))

    def test_the_page_names_only_files_that_are_there(self):
        there = {path.name for path in (ROOT / "web").iterdir()} | set(build_web.ICONS) | {"licenses.txt"}
        html = page("index.html")
        named = set(re.findall(r'(?:src|href)="([^"?]+)', html))
        named |= {icon["src"] for icon in json.loads(page("froxel.webmanifest"))["icons"]}
        self.assertLessEqual(named, there)
        for source in [*build_web.ICONS.values(), *build_web.ASSETS]:
            self.assertTrue((ROOT / source).is_file(), source)
        # The parts that the scripts look for.
        for name in re.findall(r'getElementById\("(\w+)"\)', page("page.js") + page("start.js")):
            self.assertIn(f'id="{name}"', html)

    def test_the_page_may_load_nothing_from_elsewhere(self):
        policy = re.search(r'Content-Security-Policy" content="([^"]+)"', page("index.html"))[1]
        rules = dict(rule.split(" ", 1) for rule in policy.split("; "))
        self.assertEqual(rules.pop("default-src"), "'none'")
        self.assertEqual(rules.pop("script-src"), "'self' 'wasm-unsafe-eval'")
        self.assertLessEqual(set(rules.values()), {"'self'", "'none'"})
        # The policy refuses these, so the page would come out without them.
        self.assertNotRegex(page("index.html"), r"<script(?![^>]* src=)|<style| style=| on\w+=")

    def test_a_zip_has_the_page_on_top_and_the_same_bytes_again(self):
        with tempfile.TemporaryDirectory() as scratch:
            folder = pathlib.Path(scratch) / "web"
            (folder / "snippets").mkdir(parents=True)
            (folder / "index.html").write_text("page")
            (folder / "snippets" / "page.js").write_text("script")
            packed = []
            for name in ("one.zip", "two.zip"):
                path = pathlib.Path(scratch) / "new" / name
                build_web.pack(folder, path)
                packed.append(path.read_bytes())
            self.assertEqual(*packed)
            with zipfile.ZipFile(path) as archive:
                self.assertEqual(archive.namelist(), ["index.html", "snippets/page.js"])

    def test_every_licence_is_handed_on_once(self):
        with tempfile.TemporaryDirectory() as scratch:

            def crate(name, license_name, files, authors=()):
                folder = pathlib.Path(scratch) / name
                folder.mkdir()
                for file, text in files.items():
                    (folder / file).write_text(text)
                return {
                    "name": name,
                    "version": "1.0.0",
                    "license": license_name,
                    "repository": None,
                    "authors": list(authors),
                    "manifest_path": str(folder / "Cargo.toml"),
                }

            apache = "Apache License\n  Version 2.0, January 2004\nterms"
            packages = [
                crate("a", "MIT", {"LICENSE-MIT": "mit of a"}),
                crate("b", "MIT", {"license.md": "mit  of\na", "README.md": "no"}),
                crate("c", "MIT OR Apache-2.0", {}),
                crate("d", "Apache-2.0", {"LICENSE": apache}),
                crate("e", "MIT", {}, ["Ann"]),
            ]
            text = build_web.licenses("0.8.3", packages, [("Froxel 0.8.3", "own")])
            self.assertIn("  a 1.0.0, MIT, https://crates.io/crates/a\n", text)
            self.assertIn("\na 1.0.0\nb 1.0.0\n", text)
            self.assertIn("\nd 1.0.0\nc 1.0.0\n", text)
            self.assertIn("\ne 1.0.0\n" + "-" * 72 + "\n\nCopyright (c) Ann\n", text)
            self.assertNotIn("no", text.split())
            with self.assertRaises(SystemExit):
                build_web.licenses("0.8.3", [crate("f", "MPL-2.0", {})], [])


if __name__ == "__main__":
    unittest.main()
