"""Checks of tools/play_upload.py that need no Google Play account."""
import json
import pathlib
import sys
import tempfile
import unittest
from unittest import mock

ROOT = pathlib.Path(__file__).resolve().parents[1]
# This file has the tool's name, so the tool's folder has to come first.
sys.path.insert(0, str(ROOT / "tools"))
sys.modules.pop("play_upload", None)
import play_upload


class PlayUploadTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = pathlib.Path(folder.name)

    def run_tool(self, *args):
        """The requests one run of the tool sends, with Play answering yes."""
        calls = []

        def request(method, url, token=None, body=None, content_type="application/json"):
            calls.append((method, url, body))
            return {"versionCode": 7} if "/bundles" in url else {"id": "e"}

        with (
            mock.patch.object(play_upload, "request", request),
            mock.patch.object(sys, "argv", ["play_upload.py", *map(str, args)]),
            mock.patch.dict("os.environ", {"PLAY_ACCESS_TOKEN": "t"}),
            mock.patch("builtins.print"),
        ):
            try:
                play_upload.main()
            except SystemExit as stop:
                return calls, stop.code
        return calls, None

    def notes(self, text):
        path = self.folder / "notes.txt"
        path.write_text(text, encoding="utf-8")
        return path

    def test_releases_an_uploaded_bundle_without_uploading(self):
        calls, stop = self.run_tool(
            "--version-code", 80199, "--version", "0.8.1", "--track", "internal",
            "--track", "production", "--status", "completed", "--notes-file", self.notes("New.\n"),
        )
        self.assertIsNone(stop)
        self.assertFalse([url for _, url, _ in calls if "/bundles" in url])
        tracks = [json.loads(body) for method, _, body in calls if method == "PUT"]
        self.assertEqual([t["track"] for t in tracks], ["internal", "production"])
        for track in tracks:
            release = track["releases"][0]
            self.assertEqual(release["versionCodes"], ["80199"])
            self.assertEqual(release["status"], "completed")
            self.assertEqual(release["releaseNotes"][0]["text"], "New.")
        self.assertTrue(calls[-1][1].endswith(":commit"))

    def test_uploads_a_bundle_as_an_internal_draft(self):
        bundle = self.folder / "froxel.aab"
        bundle.write_bytes(b"aab")
        calls, stop = self.run_tool(bundle, "--version", "0.2.0")
        self.assertIsNone(stop)
        track = json.loads(next(body for method, _, body in calls if method == "PUT"))
        self.assertEqual(track["track"], "internal")
        self.assertEqual(track["releases"][0]["versionCodes"], ["7"])
        self.assertEqual(track["releases"][0]["status"], "draft")

    def test_long_notes_stop_before_any_request(self):
        for text in ("x" * 501, "  \n"):
            calls, stop = self.run_tool(
                "--version-code", 1, "--version", "0.1.0", "--notes-file", self.notes(text)
            )
            self.assertEqual(calls, [])
            self.assertIn("notes.txt", stop)

    def test_needs_one_source_of_the_bundle(self):
        for args in ([], ["a.aab", "--version-code", 1]):
            with mock.patch("sys.stderr"):
                calls, stop = self.run_tool(*args, "--version", "0.1.0")
            self.assertEqual((calls, stop), ([], 2))

    def test_the_committed_notes_fit(self):
        for path in (ROOT / "fastlane/metadata/android").glob("*/changelogs/*.txt"):
            play_upload.release_notes(path)


if __name__ == "__main__":
    unittest.main()
