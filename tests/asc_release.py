"""Checks of tools/asc_release.py that need no App Store Connect account."""
import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "tools"))
import asc_release


class Apps:
    """App Store Connect's answer to a bundle id filter: longer ids match too, and come first."""

    def __init__(self, *bundles):
        self.bundles = bundles

    def call(self, method, path, body=None):
        return {"data": [{"id": f"id of {b}", "attributes": {"bundleId": b}} for b in self.bundles]}


class FindAppTests(unittest.TestCase):
    def test_takes_the_exact_bundle_id(self):
        client = Apps("com.lonje.froxel.space", "com.lonje.froxel")
        for bundle in client.bundles:
            self.assertEqual(asc_release.find_app(client, bundle), f"id of {bundle}")

    def test_refuses_another_app(self):
        with self.assertRaises(SystemExit):
            asc_release.find_app(Apps("com.lonje.froxel.space"), "com.lonje.froxel")


if __name__ == "__main__":
    unittest.main()
