#!/usr/bin/env python3
"""Send an MSIX to the Microsoft Store through the Partner Center submission API from this machine (the release workflow's Microsoft Store job does the same in CI).

    python3 tools/msstore_submit.py --status          the app and its pending submission; changes nothing
    python3 tools/msstore_submit.py Froxel.msixupload [--notes "..."] [--commit]
    python3 tools/msstore_submit.py --new-draft           start a draft copied from the published submission
    python3 tools/msstore_submit.py --submit-draft        send that draft, as edited in Partner Center, to certification

Partner Center fields the API does not carry (the Properties URLs; the package itself while a paid app uses advanced
pricing, which a PUT cannot keep) are edited by hand: start the draft with
--new-draft, edit it in Partner Center, send it with --submit-draft. The API commits only a submission the API
created; one started in Partner Center is sent there.

The Microsoft Entra application Partner Center knows (Account settings, User management, Microsoft Entra
applications, Manager role) signs in with PARTNER_CENTER_TENANT_ID, PARTNER_CENTER_CLIENT_ID and
PARTNER_CENTER_CLIENT_SECRET, else with secrets/microsoft/partner-center.json (secrets/ links to ~/work/secrets/froxel, git-crypt):
{"tenantId": "...", "clientId": "...", "clientSecret": "..."}. The secret expires; renew it before then.
Only the standard library is used.

Without --commit the package goes into a draft submission: the pending one if there is one, else a new one
copied from the last published submission (the API cannot start one while another is in certification). Its old
packages are replaced by the new one, the listing, pricing and the rest are kept, and --notes sets the en-us
"What's new". --commit then sends the submission to certification and waits for Partner Center to accept it: only
on the user's yes. The publishing hold set in the submission is kept (manual: "Publish now" in Partner Center).
"""

import argparse
import io
import json
import os
import pathlib
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import zipfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
SECRETS = ROOT / "secrets/microsoft/partner-center.json"
API = "https://manage.devcenter.microsoft.com/v1.0/my"
APP_ID = "9NZZHD2J1JJZ"


def credentials():
    env = {k: os.environ.get(f"PARTNER_CENTER_{k.upper()}", "").strip() for k in ("tenant_id", "client_id", "client_secret")}
    if all(env.values()):
        return env["tenant_id"], env["client_id"], env["client_secret"]
    if not SECRETS.is_file():
        sys.exit(f"msstore_submit: set PARTNER_CENTER_TENANT_ID, _CLIENT_ID and _CLIENT_SECRET, or write {SECRETS}")
    data = json.loads(SECRETS.read_text())
    return data["tenantId"], data["clientId"], data["clientSecret"]


def token():
    tenant, client, secret = credentials()
    form = urllib.parse.urlencode(
        {
            "grant_type": "client_credentials",
            "client_id": client,
            "client_secret": secret,
            "resource": "https://manage.devcenter.microsoft.com",
        }
    ).encode()
    req = urllib.request.Request(f"https://login.microsoftonline.com/{tenant}/oauth2/token", data=form, method="POST")
    try:
        with urllib.request.urlopen(req, timeout=60) as response:
            return json.loads(response.read())["access_token"]
    except urllib.error.HTTPError as err:
        sys.exit(f"msstore_submit: sign-in failed: {err.code} {err.read().decode()[:500]}")


class Client:
    def __init__(self):
        self.token = token()

    def call(self, method, path, body=None):
        data = json.dumps(body).encode() if body is not None else None
        req = urllib.request.Request(
            f"{API}/{path}",
            data=data,
            method=method,
            headers={"Authorization": f"Bearer {self.token}", "Content-Type": "application/json"},
        )
        try:
            with urllib.request.urlopen(req, timeout=120) as response:
                text = response.read()
        except urllib.error.HTTPError as err:
            sys.exit(f"msstore_submit: {method} {path}: {err.code} {err.read().decode()[:1000]}")
        return json.loads(text) if text else {}


def upload_blob(url, path):
    """The packages go up as one zip to the submission's Azure blob URL."""
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w", zipfile.ZIP_STORED) as archive:
        archive.write(path, path.name)
    req = urllib.request.Request(
        url.replace("+", "%2B"), data=buffer.getvalue(), method="PUT", headers={"x-ms-blob-type": "BlockBlob"}
    )
    try:
        with urllib.request.urlopen(req, timeout=1800):
            pass
    except urllib.error.HTTPError as err:
        sys.exit(f"msstore_submit: package upload failed: {err.code} {err.read().decode()[:500]}")


def show(client):
    app = client.call("GET", f"applications/{APP_ID}")
    print(app.get("primaryName"), APP_ID)
    for key in ("lastPublishedApplicationSubmission", "pendingApplicationSubmission"):
        sub = app.get(key)
        if sub:
            status = client.call("GET", f"applications/{APP_ID}/submissions/{sub['id']}/status")
            print(f"{key}: {sub['id']} {status.get('status')}")
    return app


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("package", type=pathlib.Path, nargs="?")
    parser.add_argument("--status", action="store_true", help="print the app's submissions and change nothing")
    parser.add_argument("--notes", help="en-us What's new")
    parser.add_argument("--commit", action="store_true", help="send the submission to certification")
    parser.add_argument(
        "--new-draft",
        action="store_true",
        help="start a draft copied from the published submission, changing nothing (to edit in Partner Center)",
    )
    parser.add_argument(
        "--submit-draft",
        action="store_true",
        help="send the pending draft submission to certification as it stands (no package, nothing changed)",
    )
    args = parser.parse_args()
    if not args.status and not args.package and not args.submit_draft and not args.new_draft:
        parser.error("a package (.msix) is needed, or --status, --new-draft or --submit-draft")

    client = Client()
    app = show(client)
    if args.status:
        return

    if args.new_draft:
        if app.get("pendingApplicationSubmission"):
            sys.exit("msstore_submit: a submission is already pending; use it or delete it in Partner Center")
        sub = client.call("POST", f"applications/{APP_ID}/submissions")
        print(f"new draft submission {sub['id']}: edit it in Partner Center, then --submit-draft")
        return

    if args.submit_draft:
        pending = app.get("pendingApplicationSubmission")
        if not pending:
            sys.exit("msstore_submit: no pending draft submission to send")
        state = client.call("GET", f"applications/{APP_ID}/submissions/{pending['id']}/status").get("status")
        if state not in ("PendingCommit", "CommitFailed"):
            sys.exit(f"msstore_submit: submission {pending['id']} is {state}, not a draft")
        commit(client, pending["id"])
        return

    pending = app.get("pendingApplicationSubmission")
    if pending:
        state = client.call("GET", f"applications/{APP_ID}/submissions/{pending['id']}/status").get("status")
        if state not in ("PendingCommit", "CommitFailed"):
            sys.exit(f"msstore_submit: submission {pending['id']} is {state}; wait for it or cancel it in Partner Center")
        sub = client.call("GET", f"applications/{APP_ID}/submissions/{pending['id']}")
        print(f"reusing the draft submission {sub['id']}")
    else:
        sub = client.call("POST", f"applications/{APP_ID}/submissions")
        print(f"new submission {sub['id']}")

    # A previous, unfinished upload has no Partner Center ID. Omit it from
    # the replacement list. Only existing packages can be marked for deletion.
    sub["applicationPackages"] = [
        dict(package, fileStatus="PendingDelete")
        for package in sub.get("applicationPackages", [])
        if package.get("id") or package.get("fileStatus") != "PendingUpload"
    ]
    sub.setdefault("applicationPackages", []).append(
        {"fileName": args.package.name, "fileStatus": "PendingUpload", "minimumDirectXVersion": "None", "minimumSystemRam": "None"}
    )
    if args.notes:
        for lang, listing in sub.get("listings", {}).items():
            if lang.lower().startswith("en"):
                listing.setdefault("baseListing", {})["releaseNotes"] = args.notes[:1500]
    pricing = sub.get("pricing") or {}
    if pricing.get("isAdvancedPricingModel") and pricing.get("priceId") == "Base":
        # Partner Center's advanced pricing (a base price with prices per market) cannot pass through a PUT: the API
        # reads it back as priceId "Base" and refuses that value ("'Base' is not a valid PriceId"), wants pricing
        # present, and a pricing without priceId turns the draft Free (found in Bubble Stop on 2026-12-10).
        sys.exit(
            f"msstore_submit: submission {sub['id']} uses advanced pricing, which the API cannot keep in a PUT: "
            "upload the package to this draft in Partner Center (Packages), then --submit-draft"
        )
    # A new submission carries its upload URL; a draft read back with GET does not,
    # but the PUT's reply does.
    upload_url = sub.pop("fileUploadUrl", None)
    try:
        sub = client.call("PUT", f"applications/{APP_ID}/submissions/{sub['id']}", sub)
    except SystemExit as err:
        if "InvalidState" in str(err):
            sys.exit(
                f"{err}\nmsstore_submit: the API cannot change submission {sub['id']}, a draft started in Partner "
                "Center; delete it there (or finish it) and run again"
            )
        raise
    upload_url = sub.get("fileUploadUrl") or upload_url
    if not upload_url:
        sys.exit(f"msstore_submit: submission {sub['id']} gave no fileUploadUrl")
    upload_blob(upload_url, args.package)
    print(f"{args.package.name} uploaded to submission {sub['id']} (a draft)")
    if not args.commit:
        return

    commit(client, sub["id"])


def commit(client, sub_id):
    """Send a submission to certification and wait until Partner Center has accepted it."""
    client.call("POST", f"applications/{APP_ID}/submissions/{sub_id}/commit")
    for _ in range(60):
        status = client.call("GET", f"applications/{APP_ID}/submissions/{sub_id}/status")
        if status.get("status") != "CommitStarted":
            break
        time.sleep(30)
    print(f"submission {sub_id}: {status.get('status')}")
    if status.get("status") == "CommitFailed":
        sys.exit(json.dumps(status.get("statusDetails"), indent=1))


if __name__ == "__main__":
    main()
