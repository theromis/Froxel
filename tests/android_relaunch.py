"""Regression test for NativeActivity.onDestroy waiting on the Rust event loop.

Run with an idle Froxel editor in the foreground on a disposable emulator.
The test changes the emulator's font scale twice and restores it on exit.
Use a new document: Android destroys the current Activity.
"""
import argparse
import re
import subprocess
import time

PACKAGE = "com.lonje.froxel"


def check(serial, cycles):
    def shell(*args):
        return subprocess.check_output(
            ["adb", "-s", serial, "shell", *args], text=True, timeout=6
        ).strip()

    if shell("getprop", "ro.kernel.qemu") != "1":
        raise SystemExit("Use a test emulator")
    pid = shell("pidof", PACKAGE)
    activity = PACKAGE + "/android.app.NativeActivity"

    def window():
        if not pid or shell("pidof", PACKAGE) != pid:
            raise RuntimeError("Froxel did not survive in the same process")
        for line in shell("dumpsys", "window", "displays").splitlines():
            if "mCurrentFocus=Window{" in line and activity in line:
                return line.split("Window{")[1].split()[0]
        return None

    def replace(previous, scale):
        shell("settings", "put", "system", "font_scale", scale)
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline:
            time.sleep(0.3)
            current = window()
            if current and current != previous:
                # A focused window alone does not prove the main thread responds.
                top = shell("dumpsys", "activity", "top")
                for block in re.split(r"(?m)^  ACTIVITY ", top):
                    if (
                        block.startswith(activity + " ")
                        and "mResumed=true" in block
                        and "TIMEOUT" not in block
                    ):
                        return current
        raise RuntimeError("No responsive replacement Activity at scale " + scale)

    start = window()
    if not start:
        raise SystemExit("Open the editor and dismiss system prompts first")
    saved = shell("settings", "get", "system", "font_scale")
    scale = "1.0" if saved == "null" else saved
    try:
        for _ in range(cycles):
            second = replace(start, "1.15" if float(scale) != 1.15 else "1.0")
            start = replace(second, scale)
        time.sleep(1)
        if window() != start:
            raise RuntimeError("The last Activity lost focus after resuming")
    finally:
        if saved == "null":
            shell("settings", "delete", "system", "font_scale")
        else:
            shell("settings", "put", "system", "font_scale", saved)
    print(f"{cycles * 2} Activity replacements completed in the original process")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("serial")
    parser.add_argument("--cycles", type=int, default=1)
    args = parser.parse_args()
    if args.cycles < 1:
        parser.error("--cycles must be positive")
    check(args.serial, args.cycles)
