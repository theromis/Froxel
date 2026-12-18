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
            ("aaaabbbb-" + "1111-2222-3333-abcdefabcdef", "device UUID"),
            ("frog" + "-world", "internal project"),
            ("Claude" + " Code", "assistant text"),
            ("ghp_" + "x" * 36, "credential"),
            ("~/" + "work/private", "private layout"),
        ]:
            self.assertIn(category, privacy.findings(value.encode()))
        self.assertFalse(list(privacy.findings(b"/src/cargo/registry/src/lib.rs")))

    def test_binary_boundaries(self):
        for word in ["Code" + "x", "Chat" + "GPT", "Claude" + " Code"]:
            for encoding in ["ascii", "utf-16-le", "utf-16-be"]:
                data = ("prefix\0" + word + "\0suffix").encode(encoding)
                self.assertIn("assistant text", privacy.findings(data, binary=True))
        self.assertNotIn("assistant text", privacy.findings(b"Clau\0de Code", binary=True))
        self.assertIn("device", privacy.findings(b"ZY" + b"12345678", binary=True))

    def test_reviewed_binary_text(self):
        seam = b"entered unreachable code" + b"x-kde-passwordManagerHint"
        credit = "Jakub Steiner (jimmac@" + "gmail.com)"
        for data in [seam, credit.encode(), credit.encode("utf-16-be"), credit.encode("utf-16-le")]:
            self.assertFalse(list(privacy.findings(b"\0" + data + b"\0", binary=True)), data)
        self.assertIn("assistant text", privacy.findings(seam))
        self.assertIn("personal email", privacy.findings(credit.encode()))
        for other in [b"Code" + b"x-kde", b"Steiner (other@" + b"gmail.com)"]:
            self.assertTrue(list(privacy.findings(seam + b"\0" + other, binary=True)), other)

    def test_plugin_references_are_scoped(self):
        plugin = b"Claude" + b" Code"
        text = b"In " + plugin + b", the plugin adds the server"
        self.assertFalse(list(privacy.findings(text, "README.md")))
        self.assertIn("assistant text", privacy.findings(text, "other.md"))
        for word in [plugin, b"Code" + b"x", b"Chat" + b"GPT"]:
            self.assertIn("assistant text", privacy.findings(text + b" " + word, "README.md"))
        self.assertIn("assistant text", privacy.findings(text, "README.md", binary=True))

    def test_commit_attribution(self):
        trailer = b"Co-Authored-By: Claude" + b" Code <noreply@anthropic.com>"
        self.assertEqual(privacy.CLAUDE_TRAILER.sub(b"", trailer), b"")
        self.assertIn("assistant text", privacy.findings(trailer))
        self.assertIn("assistant text", privacy.findings(
            privacy.CLAUDE_TRAILER.sub(b"", b"Body: " + trailer)))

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
