"""Regression checks for the repository and build gates."""
import pathlib
import sys
import tempfile
import unittest
import zipfile

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "tools"))
import privacy


class PrivacyTests(unittest.TestCase):
    def test_paths(self):
        for root in ["/" + "Users/", "/" + "home/", "C:" + "\\Users\\"]:
            path = root + "sample user" + root[-1] + "file.rs"
            for encoding in ["utf8", "utf-16-le"]:
                self.assertIn("home path", privacy.findings(path.encode(encoding)))

    def test_rules(self):
        for value, category in [
            ("sample@" + "gmail.com", "personal email"),
            ("aaaabbbb-" + "1111-2222-3333-abcdefabcdef", "device"),
            ("frog" + "-world", "internal project"),
            ("Claude" + " Code", "assistant text"),
            ("ghp_" + "x" * 36, "credential"),
            ("~/" + "work/private", "private layout"),
        ]:
            self.assertIn(category, privacy.findings(value.encode()))
        self.assertFalse(list(privacy.findings(b"/src/cargo/registry/src/lib.rs")))
        self.assertFalse(list(privacy.findings(b"Claude" + b" Code", "README.md")))

    def test_apk(self):
        with tempfile.TemporaryDirectory() as work:
            apk = pathlib.Path(work) / "sample.apk"
            with zipfile.ZipFile(apk, "w") as out:
                out.writestr("lib/arm64-v8a/libfroxel.so", b"/" + b"home/example/file")
            program, = privacy.programs([apk])
            name, data, binary = program
            self.assertIn("home path", privacy.findings(data, name, binary))


if __name__ == "__main__":
    unittest.main()
