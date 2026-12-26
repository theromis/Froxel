# SPDX-License-Identifier: MIT
"""Use the browser version in a Chrome that shows no window.

    python3 tools/build_web.py
    CHROME_PATH=/usr/bin/google-chrome python3 tests/web_page.py

CHROME_PATH names a Chrome or Chromium; without it everything skips. The
editor's own checks need the build in dist/web (or FROXEL_WEB); those of the
page's scripts do not. CHROME_FLAGS adds flags, such as the software GPU of a
machine without one, and FROXEL_SHOTS names a folder for the pictures. Chrome
gets a new profile in a temporary folder and is driven through a pipe. Unix
only.
"""

import base64
import collections
import fcntl
import functools
import http.server
import json
import os
import pathlib
import re
import select
import shutil
import struct
import sys
import tempfile
import threading
import time
import unittest
import zlib

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import build_web

CHROME = os.environ.get("CHROME_PATH")
BUILD = pathlib.Path(os.environ.get("FROXEL_WEB", ROOT / "dist" / "web"))
SHOTS = os.environ.get("FROXEL_SHOTS")
FLAGS = [
    "--headless=new",
    "--remote-debugging-pipe",
    "--window-size=1280,800",
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-background-networking",
    "--disable-component-update",
    "--disable-default-apps",
    "--disable-extensions",
    "--disable-sync",
    # A new profile must not ask for the person's keychain.
    "--use-mock-keychain",
    "--password-store=basic",
    # Chrome without a window finds no mouse on Linux, and the editor asks for
    # one: these say that there is one, which hovers and points finely.
    "--blink-settings=primaryHoverType=2,availableHoverTypes=2,primaryPointerType=4,availablePointerTypes=4",
    *os.environ.get("CHROME_FLAGS", "").split(),
    "about:blank",
]
ALT, CTRL, SHIFT = 1, 2, 8


class Chrome:
    """A browser of its own, driven through the DevTools protocol."""

    def __init__(self, profile):
        commands, self.commands = os.pipe()
        self.replies, replies = os.pipe()
        # Chrome reads from 3 and writes to 4; neither may be in the way.
        ends = [fcntl.fcntl(fd, fcntl.F_DUPFD_CLOEXEC, 10) for fd in (commands, replies)]
        os.close(commands)
        os.close(replies)
        self.pid = os.posix_spawn(
            CHROME,
            [CHROME, f"--user-data-dir={profile}", *FLAGS],
            os.environ,
            file_actions=[
                (os.POSIX_SPAWN_DUP2, ends[0], 3),
                (os.POSIX_SPAWN_DUP2, ends[1], 4),
                (os.POSIX_SPAWN_OPEN, 1, os.devnull, os.O_WRONLY, 0),
                (os.POSIX_SPAWN_OPEN, 2, os.devnull, os.O_WRONLY, 0),
            ],
        )
        for fd in ends:
            os.close(fd)
        self.last, self.arrived, self.events = 0, b"", collections.defaultdict(list)

    def post(self, method, params=None, session=None):
        self.last += 1
        message = {"id": self.last, "method": method, "params": params or {}}
        if session:
            message["sessionId"] = session
        data = json.dumps(message).encode() + b"\0"
        while data:
            data = data[os.write(self.commands, data) :]
        return self.last

    def send(self, method, params=None, session=None):
        number = self.post(method, params, session)
        while True:
            message = self.read()
            if message.get("id") == number:
                if "error" in message:
                    raise AssertionError(f"{method}: {message['error']['message']}")
                return message["result"]

    def read(self, seconds=90):
        """The next message. An event is kept for its page too."""
        end = time.monotonic() + seconds
        while b"\0" not in self.arrived:
            if not select.select([self.replies], [], [], max(end - time.monotonic(), 0))[0]:
                raise AssertionError("Chrome does not answer")
            data = os.read(self.replies, 1 << 20)
            if not data:
                raise AssertionError("Chrome has ended")
            self.arrived += data
        line, self.arrived = self.arrived.split(b"\0", 1)
        message = json.loads(line)
        if "method" in message:
            session = message.get("sessionId")
            self.events[session].append(message)
            if message["method"] == "Page.javascriptDialogOpening":
                self.post("Page.handleJavaScriptDialog", {"accept": True}, session)
        return message

    def listen(self, seconds):
        """Take the events of the next moment."""
        end = time.monotonic() + seconds
        while b"\0" in self.arrived or select.select([self.replies], [], [], max(end - time.monotonic(), 0))[0]:
            self.read()

    def close(self):
        self.post("Browser.close")
        os.waitpid(self.pid, 0)
        os.close(self.commands)
        os.close(self.replies)


class Page:
    """A window of the browser."""

    def __init__(self, chrome, url, phone=False):
        self.chrome = chrome
        new = {"url": "about:blank", "newWindow": True}
        self.target = chrome.send("Target.createTarget", new)["targetId"]
        attach = {"targetId": self.target, "flatten": True}
        self.session = chrome.send("Target.attachToTarget", attach)["sessionId"]
        for domain in ("Page", "Runtime", "Log", "DOM"):
            self.send(f"{domain}.enable")
        self.send("Page.setInterceptFileChooserDialog", {"enabled": True})
        # The page itself is this large: the browser's window has bars too.
        screen = {"width": 1280, "height": 800, "deviceScaleFactor": 1, "mobile": False}
        if phone:
            # Not a scale of 2: Chrome only pretends it, and the canvas gets
            # half the pixels that the page is told of.
            screen = {"width": 390, "height": 844, "deviceScaleFactor": 1, "mobile": True}
            self.send("Emulation.setTouchEmulationEnabled", {"enabled": True, "maxTouchPoints": 5})
        self.send("Emulation.setDeviceMetricsOverride", screen)
        self.send("Page.navigate", {"url": url})

    def send(self, method, params=None):
        return self.chrome.send(method, params, self.session)

    def events(self, method):
        found = [event["params"] for event in self.chrome.events[self.session] if event["method"] == method]
        return found

    def run(self, script):
        """The value of an expression, which may be a promise."""
        ask = {"expression": script, "awaitPromise": True, "returnByValue": True, "userGesture": True}
        answer = self.send("Runtime.evaluate", ask)
        if "exceptionDetails" in answer:
            raise AssertionError(f"{script}: {answer['exceptionDetails']}")
        return answer["result"].get("value")

    def until(self, ready, what, seconds=60):
        """Wait for `ready`, an expression or a function, to give something."""
        ask = ready if callable(ready) else lambda: self.run(ready)
        end = time.monotonic() + seconds
        while True:
            try:
                if value := ask():
                    return value
            except AssertionError as error:
                # The page is on its way to another document.
                if not re.search("execution context|navigated", str(error), re.I):
                    raise
            if time.monotonic() > end:
                self.shot("failed")
                raise AssertionError(f"no {what} after {seconds} s; {self.problems()}")
            self.chrome.listen(0.1)

    def problems(self):
        """What the console calls an error."""
        found = [event["exceptionDetails"] for event in self.events("Runtime.exceptionThrown")]
        found += [event["args"] for event in self.events("Runtime.consoleAPICalled") if event["type"] == "error"]
        found += [event["entry"] for event in self.events("Log.entryAdded") if event["entry"]["level"] == "error"]
        return found

    def shot(self, name=None, clip=None):
        """A PNG of the page, or of the box (x, y, width, height) in it."""
        ask = {"format": "png"}
        if clip:
            ask["clip"] = dict(zip(("x", "y", "width", "height"), clip), scale=1)
        png = base64.b64decode(self.send("Page.captureScreenshot", ask)["data"])
        if SHOTS and name:
            folder = pathlib.Path(SHOTS)
            folder.mkdir(parents=True, exist_ok=True)
            (folder / f"{name}.png").write_bytes(png)
        return png

    def drawn(self):
        """Let the page draw. The editor takes what comes within one frame
        together, and a person's next key is not in that frame."""
        self.run("new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)))")

    def click(self, x, y):
        self.mouse("mouseMoved", x, y, "none")
        self.mouse("mousePressed", x, y)
        self.mouse("mouseReleased", x, y)
        self.drawn()

    def mouse(self, kind, x, y, button="left"):
        event = {"type": kind, "x": x, "y": y, "button": button, "clickCount": 1}
        self.send("Input.dispatchMouseEvent", event)

    def touch(self, kind, *points):
        fingers = [{"x": x, "y": y, "id": number} for number, (x, y) in enumerate(points)]
        self.send("Input.dispatchTouchEvent", {"type": kind, "touchPoints": fingers})
        self.drawn()

    def key(self, key, modifiers=0, command=None):
        """Press a key. `command` is what the browser itself does for it, such
        as "paste", which gives the page an event of that name. This Chrome
        has a clipboard of its own."""
        code = f"Key{key.upper()}" if len(key) == 1 else key
        number = {"Tab": 9, "Enter": 13, "Escape": 27}.get(key) or ord(key.upper())
        event = {"key": key, "code": code, "modifiers": modifiers, "windowsVirtualKeyCode": number}
        commands = [command] if command else []
        self.send("Input.dispatchKeyEvent", event | {"type": "rawKeyDown", "commands": commands})
        self.send("Input.dispatchKeyEvent", event | {"type": "keyUp"})
        self.drawn()

    def choose(self, *files):
        """Pick the files in the picker that the page has opened."""
        opened = self.until(lambda: self.events("Page.fileChooserOpened"), "file picker")[-1]
        chosen = {"files": [str(file) for file in files], "backendNodeId": opened["backendNodeId"]}
        self.send("DOM.setFileInputFiles", chosen)

    def close(self):
        self.chrome.send("Target.closeTarget", {"targetId": self.target})


def colours(png):
    """How many pixels of an 8-bit PNG have each colour, as (r, g, b)."""
    at, data = 8, b""
    while at < len(png):
        size, kind = struct.unpack_from(">I4s", png, at)
        body = png[at + 8 : at + 8 + size]
        if kind == b"IHDR":
            width, height, _, colour = struct.unpack_from(">IIBB", body)
        elif kind == b"IDAT":
            data += body
        at += size + 12
    step = {2: 3, 6: 4}[colour]
    raw, stride = zlib.decompress(data), width * step
    count, above = collections.Counter(), bytearray(stride)
    for y in range(height):
        start = y * (stride + 1)
        kind, row = raw[start], bytearray(raw[start + 1 : start + 1 + stride])
        for x in range(stride):
            left, corner = (row[x - step], above[x - step]) if x >= step else (0, 0)
            up = above[x]
            if kind == 1:
                guess = left
            elif kind == 2:
                guess = up
            elif kind == 3:
                guess = (left + up) // 2
            elif kind == 4:
                far = [abs(up - corner), abs(left - corner), abs(left + up - 2 * corner)]
                guess = (left, up, corner)[far.index(min(far))]
            else:
                guess = 0
            row[x] = (row[x] + guess) & 255
        count.update(zip(row[::step], row[1::step], row[2::step]))
        above = row
    return count


def voxels(vox):
    """How many voxels the models of a .vox file have together."""
    total, at = 0, 20
    while at < len(vox):
        kind, size = vox[at : at + 4], struct.unpack_from("<I", vox, at + 4)[0]
        if kind == b"XYZI":
            total += struct.unpack_from("<I", vox, at + 12)[0]
        at += 12 + size
    return total


class Files(build_web.Handler):
    def end_headers(self):
        # As a site sends them: `no-store` keeps a page out of the Back cache.
        self.send_header("Cache-Control", "no-cache")
        http.server.SimpleHTTPRequestHandler.end_headers(self)

    def log_message(self, *_):
        pass


@unittest.skipUnless(CHROME, "CHROME_PATH names no browser")
class BrowserTest(unittest.TestCase):
    """A browser and a folder it opens pages from, new for every test."""

    def setUp(self):
        scratch = pathlib.Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, scratch, ignore_errors=True)
        self.site, self.downloads = scratch / "site", scratch / "downloads"
        self.profile = scratch / "profile"
        self.site.mkdir()
        self.downloads.mkdir()
        handler = functools.partial(Files, directory=self.folder())
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        self.address = f"http://localhost:{server.server_port}/"
        self.launch()
        self.addCleanup(lambda: self.chrome.close())

    def launch(self):
        self.chrome = Chrome(self.profile)
        save = {"behavior": "allow", "downloadPath": str(self.downloads)}
        self.chrome.send("Browser.setDownloadBehavior", save)

    def folder(self):
        return self.site

    def open(self, path="", **how):
        return Page(self.chrome, self.address + path, **how)


class PageTests(BrowserTest):
    """`web/` with no program, or with one that only says it has started."""

    def program(self, script, size=100_000):
        """The page around a program whose JavaScript is `script`."""
        build_web.write_page(self.site, "0.0.0", size)
        (self.site / "froxel-0_0_0.js").write_text(script)
        (self.site / "froxel-0_0_0_bg.wasm").write_bytes(bytes(size))

    def state(self, page):
        return page.until("document.documentElement.dataset.froxel", "start or stop")

    def test_the_page_loads_a_program_and_goes_away(self):
        self.program(
            """export default async function start({ module_or_path: program }) {
                window.bytes = (await program.arrayBuffer()).byteLength;
                document.documentElement.dataset.froxel = "started";
            }"""
        )
        page = self.open()
        self.assertEqual(self.state(page), "started")
        self.assertEqual(page.run("bytes"), 100_000)
        self.assertEqual(page.run("document.getElementById('progress').value"), 1)
        self.assertEqual(page.run("getComputedStyle(document.getElementById('notice')).display"), "none")
        size = page.run("(({ width, height }) => [width, height])(froxel.getBoundingClientRect())")
        self.assertEqual(size, page.run("[innerWidth, innerHeight]"))
        self.assertEqual(page.problems(), [])
        # The policy in the page: nothing from elsewhere, not even by a script.
        self.assertFalse(page.run("fetch('https://example.com/').then(() => true, () => false)"))

    def test_a_page_without_its_program_says_why(self):
        self.program("export default async function start() {}")
        (self.site / "froxel-0_0_0_bg.wasm").unlink()
        page = self.open()
        self.assertEqual(self.state(page), "stopped")
        self.assertIn("404", page.run("document.getElementById('reason').textContent"))
        self.assertGreater(page.run("document.getElementById('reload').offsetHeight"), 0)
        self.assertEqual(page.run("document.getElementById('progress').offsetHeight"), 0)

    def test_a_program_that_traps_is_over(self):
        self.program(
            """export default async function start() {
                document.documentElement.dataset.froxel = "started";
                setTimeout(() => { throw new WebAssembly.RuntimeError("unreachable"); }, 100);
            }"""
        )
        page = self.open()
        page.until("document.documentElement.dataset.froxel === 'stopped'", "message")
        self.assertIn("unreachable", page.run("document.getElementById('reason').textContent"))

    def script(self):
        """A page that has only `web/page.js`, with its storage read."""
        (self.site / "index.html").write_text("<!doctype html><canvas id=froxel></canvas>")
        shutil.copyfile(ROOT / "web" / "page.js", self.site / "page.js")
        page = self.open()
        page.until("document.readyState === 'complete'", "page")
        page.run("import('/page.js').then((script) => { window.page = script; })")
        return page

    LOAD = """page.load('/own/').then((files) =>
        files.map(([path, bytes, time]) => [path, bytes && Array.from(bytes), time]))"""
    SIZES = """page.load('/own/').then((files) =>
        Object.fromEntries(files.map(([path, bytes]) => [path, bytes && bytes.length])))"""

    def store(self, page, path, data, time=1):
        """Store a file's bytes, or as many random ones as `data` says, or
        delete it without data. The error or None."""
        if isinstance(data, int):
            size = data
            data = f"""((bytes) => {{
                for (let i = 0; i < {size}; i += 65536) crypto.getRandomValues(bytes.subarray(i, i + 65536));
                return bytes;
            }})(new Uint8Array({size}))"""
        elif data is not None:
            data = f"new Uint8Array({data})"
        ask = f"page.store({json.dumps(path)}, {data or 'null'}, {time}, done)"
        return page.run(f"new Promise((done) => {ask})")

    def test_two_tabs_share_the_files_and_keep_their_own_copies(self):
        first = self.script()
        self.assertEqual(first.run(self.LOAD), [])
        self.assertIsNone(self.store(first, "/a", [1, 2], 5))
        self.assertIsNone(self.store(first, "/own/x", [3], 6))
        # The copy belongs to the first tab, which still runs.
        second = self.script()
        self.assertEqual(second.run(self.LOAD), [["/a", [1, 2], 5]])
        second.run(
            """window.seen = [];
            page.watch(([path, bytes, time]) => seen.push([path, bytes && Array.from(bytes), time]));"""
        )
        self.assertIsNone(self.store(first, "/own/x", [4], 8))
        self.assertIsNone(self.store(first, "/a", [9], 7))
        second.until("seen.length", "file from the other tab")
        self.assertEqual(second.run("seen.splice(0)"), [["/a", [9], 7]])
        self.assertIsNone(self.store(first, "/a", None))
        second.until("seen.length", "deletion from the other tab")
        self.assertEqual(second.run("seen"), [["/a", None, 0]])
        # Once it is closed, the next one to open takes the copy over.
        first.close()
        third, fourth = self.script(), self.script()
        self.assertEqual(third.run(self.LOAD), [["/own/x", [4], 8]])
        self.assertEqual(fourth.run(self.LOAD), [])
        third.close()
        # Of two that open at once only one gets it. Two copies of the script
        # are two tabs.
        got = fourth.run(
            """Promise.all(["/page.js?1", "/page.js?2"].map((name) => import(name)))
                .then((tabs) => Promise.all(tabs.map((tab) => tab.load("/own/"))))
                .then((found) => found.map((files) => files.length).sort())"""
        )
        self.assertEqual(got, [0, 1])

    def test_a_tab_lets_go_of_the_copies_it_does_not_want(self):
        first, second = self.script(), self.script()
        first.run(self.LOAD)
        second.run(self.LOAD)
        for page, path in ((first, "/own/x"), (first, "/own/y"), (second, "/own/z")):
            self.assertIsNone(self.store(page, path, [1]))
        # The third is not the first tab's to give away.
        first.run("page.release(['/own/x', '/own/z', '/own/gone'])")
        self.assertEqual(self.script().run(self.LOAD), [["/own/x", [1], 1]])

    def test_a_page_that_has_read_nothing_writes_nothing(self):
        page = self.script()
        self.assertIn("no storage", self.store(page, "/a", [1]))

    def test_a_full_storage_takes_what_fits_and_hides_nothing(self):
        first = self.script()
        first.run(self.LOAD)
        room = {"origin": self.address.rstrip("/"), "quotaSize": 4_000_000}
        first.send("Storage.overrideQuotaForOrigin", room)
        self.assertIsNone(self.store(first, "/large", 2_500_000))
        self.assertIsNone(self.store(first, "/own/x", 1_000_000))
        self.assertIn("quota", self.store(first, "/more", 2_000_000).lower())
        self.assertIsNone(self.store(first, "/small", [1]))
        first.close()
        # There is no room for the copy with its new owner. It comes all the same.
        second = self.script()
        second.send("Storage.overrideQuotaForOrigin", room)
        found = {"/large": 2_500_000, "/own/x": 1_000_000, "/small": 1}
        self.assertEqual(second.run(self.SIZES), found)
        # To delete a file makes room.
        self.assertIsNone(self.store(second, "/large", None))
        self.assertIsNone(self.store(second, "/more", 2_000_000))

    def test_a_tab_stores_again_after_the_browser_closed_its_storage(self):
        first, second = self.script(), self.script()
        first.run(self.LOAD)
        second.run(self.LOAD)
        second.run("window.seen = []; page.watch(([path]) => seen.push(path));")
        self.assertIsNone(self.store(first, "/a", [1]))
        second.until("seen.length", "file from the other tab")
        origin = {"origin": self.address.rstrip("/"), "storageTypes": "indexeddb"}
        first.send("Storage.clearDataForOrigin", origin)
        # Several at once wait for one new connection and keep their order.
        for path in ("/b", "/c"):
            first.run(f"void page.store('{path}', new Uint8Array(1), 1, () => {{}})")
        self.assertIsNone(self.store(first, "/d", [1]))
        second.until("seen.length === 4", "files stored afterwards")
        self.assertEqual(second.run("seen"), ["/a", "/b", "/c", "/d"])

    def test_a_damaged_file_does_not_hide_the_others(self):
        page = self.script()
        page.run(self.LOAD)
        for path, data in (("/a", [1]), ("/b", 300_000), ("/c", [2]), ("/own/x", [3]), ("/own/y", 300_000)):
            self.assertIsNone(self.store(page, path, data))
        self.chrome.close()
        # Chrome keeps a large value in a file of its own.
        files = [path for path in self.profile.glob("**/IndexedDB/**/*") if path.is_file()]
        values = [path for path in files if path.stat().st_size >= 300_000]
        for path in values:
            path.unlink()
        self.launch()
        if len(values) != 2:
            self.skipTest("this Chrome keeps its values in another way")
        page = self.script()
        self.assertEqual(page.run(self.SIZES), {"/a": 1, "/b": None, "/c": 1, "/own/x": 1, "/own/y": None})
        # One can be written over, and the other goes.
        self.assertIsNone(self.store(page, "/b", [4]))
        self.assertIsNone(self.store(page, "/own/y", None))
        page.close()
        self.assertEqual(self.script().run(self.SIZES), {"/a": 1, "/b": 1, "/c": 1, "/own/x": 1})

    def test_a_lost_connection_is_not_a_damaged_file(self):
        page = self.script()
        page.run(self.LOAD)
        for path in ("/a", "/b", "/own/x"):
            self.assertIsNone(self.store(page, path, [1]))
        page.close()
        page = self.script()
        # When Safari's storage has started anew, all fails that is asked of
        # the connection from before.
        page.run(
            """{
                const get = IDBObjectStore.prototype.get;
                let lost = null;
                IDBObjectStore.prototype.get = function (path) {
                    const request = get.call(this, path);
                    lost ??= this.transaction.db;
                    if (lost === this.transaction.db) this.transaction.abort();
                    return request;
                };
            }"""
        )
        self.assertEqual(page.run(self.SIZES), {"/a": 1, "/b": 1, "/own/x": 1})

    def test_a_page_left_for_another_one_gives_its_copy_away(self):
        (self.site / "other.html").write_text("<!doctype html>")
        first = self.script()
        first.run(self.LOAD)
        self.assertIsNone(self.store(first, "/own/x", [1]))
        locks = "navigator.locks.query().then(({ held }) => held.length)"
        self.assertEqual(first.run(locks), 1)
        first.send("Page.navigate", {"url": self.address + "other.html"})
        first.until("location.pathname === '/other.html'", "other page")
        second = self.script()
        self.assertEqual(second.run(self.LOAD), [["/own/x", [1], 1]])
        # Gone back to, the page runs on and is a running tab again.
        first.run("void setTimeout(() => history.back())")
        first.until("location.pathname === '/' && document.readyState === 'complete'", "first page")
        if first.run("!!window.page"):
            first.until(f"{locks[:-1]} === 2)", "lock of the page gone back to")
            self.assertIsNone(self.store(first, "/own/y", [2]))
            self.assertEqual(self.script().run(self.LOAD), [])
        else:
            print("this Chrome did not keep the page", file=sys.stderr)

    def test_files_go_out_and_come_in(self):
        page = self.script()
        page.run("page.download('two words.vox', new Uint8Array([86, 79, 88]))")
        got = self.downloads / "two words.vox"
        page.until(got.exists, "download")
        self.assertEqual(got.read_bytes(), b"VOX")
        page.run(
            """page.pick('.vox', true, 'Open', 'Cancel',
                (files) => { window.got = files.map(([name, bytes]) => [name, Array.from(bytes)]); },
                (error) => { window.got = error; })"""
        )
        page.choose(got)
        page.until("window.got", "picked file")
        self.assertEqual(page.run("got"), [["two words.vox", [86, 79, 88]]])
        self.assertEqual(page.run("document.querySelectorAll('input').length"), 0)

    def test_the_time_is_the_persons(self):
        page = self.script()
        page.send("Emulation.setTimezoneOverride", {"timezoneId": "Asia/Kolkata"})
        self.assertEqual(page.run("page.localTime(Date.UTC(2026, 0, 2, 3, 4))"), "2026-01-02 08:34")


@unittest.skipUnless((BUILD / "index.html").is_file(), f"no build in {BUILD}")
class EditorTests(BrowserTest):
    """The build itself."""

    # Places in the window, which `tests/viewport.rs` checks: a box in the
    # middle of the edit view, its middle, where a press meets the model, and
    # the button of Render mode.
    VIEW = (358, 208, 320, 240)
    MODEL = (518, 328)
    RENDER = (869, 127)
    # A box of the phone's edit view, with the model and the ground.
    PHONE = (45, 250, 300, 400)

    def folder(self):
        return BUILD

    def start(self, path="", **how):
        page = self.open(path, **how)
        self.started(page)
        return page

    def started(self, page):
        state = page.until("document.documentElement.dataset.froxel", "start or stop")
        self.assertEqual(state, "started", page.run("document.getElementById('reason').textContent"))

    def kept(self, page, folder="/Documents/"):
        """The files the browser keeps, by path, as bytes."""
        files = page.run(
            """new Promise((done, failed) => {
                const open = indexedDB.open("froxel");
                open.onerror = () => failed(open.error);
                open.onsuccess = () => {
                    const files = open.result.transaction("files").objectStore("files");
                    const [names, all] = [files.getAllKeys(), files.getAll()];
                    files.transaction.oncomplete = () => {
                        open.result.close();
                        done(names.result.map((name, i) => [name, Array.from(all.result[i].bytes)]));
                    };
                };
            })"""
        )
        return {name: bytes(data) for name, data in files if name.startswith(folder)}

    def saved(self, page, name, wanted):
        """Press Save until the kept file's voxels are as `wanted` says."""
        page.key("s", CTRL)
        path = f"/Documents/{name}.vox"

        def fits():
            data = self.kept(page).get(path)
            return data and wanted(voxels(data)) and data

        return voxels(page.until(fits, f"saved {name}", 20))

    def test_draw_save_export_and_come_back(self):
        page = self.start()
        kind = "WebGPU" if page.run("!!froxel.getContext('webgpu')") else "WebGL 2"
        print(f"drawn with {kind}", file=sys.stderr)
        page.until(lambda: len(colours(page.shot("start", self.VIEW))) > 8, "model in the view", 20)
        page.shot("window")
        # A new document asks for a name: Tab goes to it, Enter takes it.
        page.key("s", CTRL)
        page.shot("name")
        page.key("Tab")
        page.key("Enter")
        page.until("document.title.endsWith('.vox')", "saved document")
        name = page.run("document.title").split(" — ")[1].removesuffix(".vox")
        before = self.saved(page, name, bool)
        page.click(*self.MODEL)
        after = self.saved(page, name, lambda count: count > before)
        page.shot("drawn")
        page.key("z", CTRL)
        self.assertEqual(self.saved(page, name, lambda count: count < after), before)
        # An export is a download.
        page.key("E", CTRL | SHIFT)
        page.until(lambda: list(self.downloads.glob("*.glb")), "exported mesh")
        [mesh] = self.downloads.glob("*.glb")
        self.assertEqual(mesh.read_bytes()[:4], b"glTF")
        # A picked file is copied in.
        self.frog(page)
        self.assertEqual(self.kept(page)["/Documents/frog.vox"], (ROOT / "examples" / "frog.vox").read_bytes())
        # Leaving with a change asks first and keeps a copy of it.
        page.click(*self.MODEL)
        self.assertEqual(page.events("Page.javascriptDialogOpening"), [])
        page.run("window.before = true")
        page.chrome.post("Page.reload", {}, page.session)
        asked = page.until(lambda: page.events("Page.javascriptDialogOpening"), "question", 20)
        self.assertEqual(asked[0]["type"], "beforeunload")
        page.until("!window.before && document.readyState === 'complete'", "new page")
        self.started(page)
        time.sleep(0.5)
        page.shot("recovery")
        self.assertEqual(len(self.kept(page, "/Support/recovery/")), 1)
        self.assertEqual(set(self.kept(page)), {f"/Documents/{name}.vox", "/Documents/frog.vox"})
        self.assertEqual(page.problems(), [])

    def frog(self, page):
        """Open the example, and return how many voxels it has. The first
        press on another part of a model only makes that part the active one,
        so this presses once: the next press edits."""
        path = ROOT / "examples" / "frog.vox"
        page.key("o", CTRL)
        page.choose(path)
        page.until("document.title.endsWith('frog.vox')", "opened file")
        page.click(*self.MODEL)
        return voxels(path.read_bytes())

    def test_voxels_are_pasted_once(self):
        page = self.start()
        before = self.frog(page)
        # The row of this tool's options is taller and moves the view, so
        # another part is under the pointer: the first press makes it active.
        page.key("w")
        page.click(*self.MODEL)
        page.click(*self.MODEL)
        page.key("c", CTRL, "copy")
        page.key("v", CTRL, "paste")
        after = self.saved(page, "frog", lambda count: count != before)
        page.shot("pasted")
        # A second paste would take a second step back.
        page.key("z", CTRL)
        self.assertEqual(self.saved(page, "frog", lambda count: count != after), before)
        self.assertEqual(page.problems(), [])

    def test_render_mode_draws_light(self):
        for path in ("", "?webgl"):
            page = self.start(path)
            page.until(lambda: len(colours(page.shot(clip=self.VIEW))) > 8, "model in the view", 20)
            flat = len(colours(page.shot(clip=self.VIEW)))
            page.click(*self.RENDER)
            # Traced light has a colour of its own in almost every pixel.
            page.until(lambda: len(colours(page.shot(clip=self.VIEW))) > 10 * flat, "traced picture", 60)
            page.shot(f"render{path.replace('?', '_')}")
            self.assertEqual(page.problems(), [])
            page.close()

    def test_webgl_shows_the_same_picture(self):
        def view(path, name):
            page = self.start(path)
            page.until(lambda: len(colours(page.shot(clip=self.VIEW))) > 8, "model in the view", 20)
            page.shot(name)
            found = colours(page.shot(clip=self.VIEW))
            self.assertEqual(page.problems(), [])
            page.close()
            total = sum(found.values())
            return [sum(colour[i] * count for colour, count in found.items()) / total for i in range(3)]

        other, webgl = view("", "gpu"), view("?webgl", "webgl")
        for a, b in zip(other, webgl):
            self.assertAlmostEqual(a, b, delta=2)

    def test_a_finger_draws_on_a_phone(self):
        page = self.start(phone=True)
        page.until(lambda: len(colours(page.shot("phone", self.PHONE))) > 8, "model in the view", 20)
        before = page.shot(clip=self.PHONE)
        page.touch("touchStart", (195, 380))
        page.touch("touchEnd")
        page.until(lambda: page.shot(clip=self.PHONE) != before, "change by the finger", 10)
        page.shot("phone_drawn")
        self.assertEqual(page.problems(), [])


if __name__ == "__main__":
    unittest.main()
