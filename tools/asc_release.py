#!/usr/bin/env python3
"""Submit an uploaded iOS or macOS build for App Store review.

    tools/asc_release.py --version 0.3.1 --build 30199 [--platform IOS|MAC_OS|VISION_OS]
        [--bundle com.lonje.froxel] [--notes-file notes.txt] [--dry-run]

ASC_KEY is the App Store Connect API key's text (or a path to the .p8),
ASC_KEY_ID its ID, and ASC_ISSUER_ID the issuer. The key needs the App Manager
role; a Developer key uploads builds but cannot edit a version or submit it.
Only the standard library and the openssl command are used.

It waits until App Store Connect has processed the build, then takes the
version of --platform (IOS, MAC_OS for the Mac App Store pkg, or VISION_OS
for Froxel Space with --bundle com.lonje.froxel.space) that can
still be edited (or creates one), sets its version string to the marketing
version, sets What's New from --notes-file, attaches the build, and submits it
for review. The release type set on the version (manual or after approval) is
kept. --dry-run reads everything and changes nothing.
"""

import argparse
import base64
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

API = "https://api.appstoreconnect.apple.com"
BUNDLE = "com.lonje.froxel"
# Versions in these states take a new build and a new submission.
# READY_FOR_REVIEW is a version added to a review submission that is not sent yet, or one
# whose submission came back with unresolved issues (App Review asked for information).
EDITABLE = {
    "PREPARE_FOR_SUBMISSION",
    "READY_FOR_REVIEW",
    "DEVELOPER_REJECTED",
    "REJECTED",
    "METADATA_REJECTED",
    "INVALID_BINARY",
}
DEFAULT_NOTES = "Bug fixes and improvements."


def b64url(data):
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()


def der_to_raw(der):
    """An ECDSA signature from openssl (DER) as JWT wants it: r and s, 32 bytes each."""
    i = 2 if der[1] < 0x80 else 2 + (der[1] & 0x7F)
    out = b""
    for _ in range(2):
        length = der[i + 1]
        out += der[i + 2 : i + 2 + length].lstrip(b"\0").rjust(32, b"\0")
        i += 2 + length
    return out


def token():
    key = os.environ["ASC_KEY"].strip()
    if not key.startswith("-----"):
        key = pathlib.Path(key).read_text()
    now = int(time.time())
    header = b64url(json.dumps({"alg": "ES256", "kid": os.environ["ASC_KEY_ID"], "typ": "JWT"}).encode())
    claims = b64url(
        json.dumps(
            {"iss": os.environ["ASC_ISSUER_ID"], "iat": now, "exp": now + 1200, "aud": "appstoreconnect-v1"}
        ).encode()
    )
    message = f"{header}.{claims}".encode()
    with tempfile.NamedTemporaryFile("w", suffix=".p8") as file:
        os.chmod(file.name, 0o600)
        file.write(key)
        file.flush()
        der = subprocess.run(
            ["openssl", "dgst", "-sha256", "-sign", file.name], input=message, capture_output=True, check=True
        ).stdout
    return f"{header}.{claims}.{b64url(der_to_raw(der))}"


class Client:
    def __init__(self, dry_run):
        self.dry_run = dry_run
        self.token = token()
        self.issued = time.time()

    def call(self, method, path, body=None):
        if method != "GET" and self.dry_run:
            print(f"dry run: {method} {path} {json.dumps(body)[:200] if body else ''}")
            return {"data": {"id": "dry-run"}}
        if time.time() - self.issued > 900:
            self.token, self.issued = token(), time.time()
        data = json.dumps(body).encode() if body is not None else None
        req = urllib.request.Request(
            API + path,
            data=data,
            method=method,
            headers={"Authorization": f"Bearer {self.token}", "Content-Type": "application/json"},
        )
        try:
            with urllib.request.urlopen(req, timeout=120) as response:
                text = response.read()
        except urllib.error.HTTPError as err:
            sys.exit(f"asc_release: {method} {path}: {err.code} {err.read().decode()[:1000]}")
        return json.loads(text) if text else {}


def find_app(client, bundle):
    """The id of the app with exactly this bundle id: the filter also returns com.lonje.froxel.space for com.lonje.froxel."""
    apps = client.call("GET", f"/v1/apps?filter[bundleId]={bundle}&limit=200")["data"]
    for app in apps:
        if app["attributes"]["bundleId"] == bundle:
            return app["id"]
    sys.exit(f"asc_release: App Store Connect has no app {bundle}; create its record first")


def wait_for_build(client, app, platform, number, minutes):
    # The iOS and macOS builds of one version share the build number.
    deadline = time.time() + minutes * 60
    while True:
        builds = client.call(
            "GET",
            f"/v1/builds?filter[app]={app}&filter[version]={number}"
            f"&filter[preReleaseVersion.platform]={platform}&limit=1",
        )["data"]
        state = builds[0]["attributes"]["processingState"] if builds else "not uploaded yet"
        if state == "VALID":
            return builds[0]["id"]
        if state in ("FAILED", "INVALID"):
            sys.exit(f"asc_release: build {number} is {state}")
        if time.time() > deadline:
            sys.exit(f"asc_release: build {number} is still {state} after {minutes} minutes")
        print(f"build {number}: {state}; waiting")
        time.sleep(60)


def open_submission(client, app, platform, version_id):
    """An unsubmitted review submission of the platform to reuse, and whether it already holds the version.

    A version belongs to one submission at a time, so one left open by an earlier run or
    by App Store Connect is submitted instead of a new one. Prefer the one holding the
    version; otherwise any open one, so failed runs do not pile up empty drafts.

    A submission App Review rejected an item of stays UNRESOLVED_ISSUES, and App Store
    Connect refuses to send it again with a new build ("Version is not ready to be
    submitted yet", 409). Such a submission is cancelled, which frees its version for a
    new one; one where App Review only asked a question (no rejected item) is reused.
    """
    open_ones = client.call(
        "GET",
        f"/v1/reviewSubmissions?filter[app]={app}&filter[platform]={platform}"
        "&filter[state]=READY_FOR_REVIEW,UNRESOLVED_ISSUES&limit=20",
    )["data"]
    kept = []
    for sub in open_ones:
        items = client.call("GET", f"/v1/reviewSubmissions/{sub['id']}/items?include=appStoreVersion")["data"]
        if any(item["attributes"].get("state") == "REJECTED" for item in items):
            cancel_submission(client, sub["id"])
            continue
        kept.append(sub)
        for item in items:
            linked = (item.get("relationships", {}).get("appStoreVersion", {}).get("data") or {}).get("id")
            if linked == version_id:
                return sub["id"], True
    ready = [s for s in kept if s["attributes"]["state"] == "READY_FOR_REVIEW"]
    return (ready[0]["id"], False) if ready else (None, False)


def cancel_submission(client, submission):
    """Cancel a review submission and wait until it has let go of its items."""
    print(f"review submission {submission}: has a rejected item; cancelling it")
    client.call(
        "PATCH",
        f"/v1/reviewSubmissions/{submission}",
        {"data": {"type": "reviewSubmissions", "id": submission, "attributes": {"canceled": True}}},
    )
    if client.dry_run:
        return
    for _ in range(30):
        state = client.call("GET", f"/v1/reviewSubmissions/{submission}")["data"]["attributes"]["state"]
        if state != "CANCELING":
            return
        time.sleep(10)
    sys.exit(f"asc_release: review submission {submission} is still CANCELING after 5 minutes")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--version", required=True, help="marketing version, e.g. 0.3.1")
    parser.add_argument("--build", required=True, help="CFBundleVersion, e.g. 30199")
    parser.add_argument("--platform", choices=["IOS", "MAC_OS", "VISION_OS"], default="IOS")
    parser.add_argument("--bundle", default=BUNDLE, help="the app's bundle id")
    parser.add_argument("--notes-file", type=pathlib.Path)
    parser.add_argument("--wait-minutes", type=int, default=45)
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args()
    version = args.version.split("-")[0]
    notes = (args.notes_file.read_text().strip() if args.notes_file else "") or DEFAULT_NOTES

    client = Client(args.dry_run)
    app = find_app(client, args.bundle)
    platform = args.platform
    build = wait_for_build(client, app, platform, args.build, args.wait_minutes)
    print(f"build {args.build} is processed")

    versions = client.call("GET", f"/v1/apps/{app}/appStoreVersions?filter[platform]={platform}&limit=20")["data"]
    editable = [v for v in versions if v["attributes"]["appStoreState"] in EDITABLE]
    first_release = not any(v["attributes"]["appStoreState"] == "READY_FOR_SALE" for v in versions)
    if editable:
        target = editable[0]["id"]
        if editable[0]["attributes"]["versionString"] != version:
            client.call(
                "PATCH",
                f"/v1/appStoreVersions/{target}",
                {"data": {"type": "appStoreVersions", "id": target, "attributes": {"versionString": version}}},
            )
        print(f"version {version}: reusing the editable version")
    else:
        busy = [v["attributes"] for v in versions if v["attributes"]["appStoreState"] != "READY_FOR_SALE"]
        if busy:
            sys.exit(
                f"asc_release: version {busy[0]['versionString']} is {busy[0]['appStoreState']} "
                "(in review or pending release); finish it first"
            )
        target = client.call(
            "POST",
            "/v1/appStoreVersions",
            {
                "data": {
                    "type": "appStoreVersions",
                    "attributes": {"platform": platform, "versionString": version},
                    "relationships": {"app": {"data": {"type": "apps", "id": app}}},
                }
            },
        )["data"]["id"]
        print(f"version {version}: created")

    # What's New exists only on updates; the first version has none.
    if not first_release and target != "dry-run":
        for loc in client.call("GET", f"/v1/appStoreVersions/{target}/appStoreVersionLocalizations")["data"]:
            client.call(
                "PATCH",
                f"/v1/appStoreVersionLocalizations/{loc['id']}",
                {"data": {"type": "appStoreVersionLocalizations", "id": loc["id"], "attributes": {"whatsNew": notes[:4000]}}},
            )
        print("what's new set")

    client.call(
        "PATCH",
        f"/v1/appStoreVersions/{target}/relationships/build",
        {"data": {"type": "builds", "id": build}},
    )
    print(f"build {args.build} attached")

    submission, has_version = open_submission(client, app, platform, target)
    if submission:
        print(f"review submission {submission}: reusing the open one")
    else:
        submission = client.call(
            "POST",
            "/v1/reviewSubmissions",
            {
                "data": {
                    "type": "reviewSubmissions",
                    "attributes": {"platform": platform},
                    "relationships": {"app": {"data": {"type": "apps", "id": app}}},
                }
            },
        )["data"]["id"]
    if not has_version:
        client.call(
            "POST",
            "/v1/reviewSubmissionItems",
            {
                "data": {
                    "type": "reviewSubmissionItems",
                    "relationships": {
                        "reviewSubmission": {"data": {"type": "reviewSubmissions", "id": submission}},
                        "appStoreVersion": {"data": {"type": "appStoreVersions", "id": target}},
                    },
                }
            },
        )
    client.call(
        "PATCH",
        f"/v1/reviewSubmissions/{submission}",
        {"data": {"type": "reviewSubmissions", "id": submission, "attributes": {"submitted": True}}},
    )
    print(f"{args.bundle} {version} ({args.build}, {platform}) submitted for App Store review")


if __name__ == "__main__":
    main()
