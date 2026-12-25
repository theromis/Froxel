#!/usr/bin/env python3
"""Starts a program and checks that it keeps running without an error.

    python tools/windows_launch.py froxel.exe [--seconds 20] [--no-desktop]

Froxel prints errors only. Most graphics errors end it within a second or two of
its start; if the window cannot be drawn to, it goes on and tries again. So the
program must still run after `--seconds` and must have printed nothing.

winget's validation starts Froxel too, for 10 seconds, and on arm64, it seems, in
a session without a desktop, where no window can be drawn to (docs/releasing.md,
winget). `--no-desktop` starts the program in such a session, as a scheduled task
of the system's account, which needs an administrator. Then it only has to keep
running.
"""
import argparse
import ctypes
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import time


def launch(command, seconds):
    """(whether it kept running, exit code or None, what it printed)."""
    if sys.platform == "win32":
        # The program takes this over. Without it Windows can show a box about a missing DLL
        # or a crash, and the program counts as running until someone closes the box.
        SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX = 1, 2
        ctypes.windll.kernel32.SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX)
    process = subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    try:
        output, _ = process.communicate(timeout=seconds)
        return False, process.returncode, output.decode("utf-8", "replace")
    except subprocess.TimeoutExpired:
        process.kill()
        output, _ = process.communicate()
        return True, None, output.decode("utf-8", "replace")


def launch_without_desktop(program, seconds):
    """`launch` by a scheduled task, in the session of the Windows services."""
    task = f"froxel-launch-{os.getpid()}"
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as name:
        result, log, done, script = (pathlib.Path(name, file) for file in ("result", "log", "done", "run.cmd"))
        command = [sys.executable, pathlib.Path(__file__).resolve(), pathlib.Path(program).resolve()]
        command += ["--seconds", seconds, "--result", result]
        line = subprocess.list2cmdline(map(str, command))
        script.write_text(f'{line} > "{log}" 2>&1\necho done > "{done}"\n')
        create = ["/create", "/f", "/tn", task, "/sc", "once", "/st", "00:00", "/ru", "SYSTEM", "/tr", f'"{script}"']
        subprocess.run(["schtasks", *create], check=True)
        try:
            subprocess.run(["schtasks", "/run", "/tn", task], check=True)
            deadline = time.monotonic() + seconds + 60
            while not done.exists() and time.monotonic() < deadline:
                time.sleep(0.5)
        finally:
            subprocess.run(["schtasks", "/delete", "/f", "/tn", task], check=True)
        if not result.exists():
            reason = log.read_text("utf-8", "replace") if log.exists() else "it did not start"
            raise SystemExit(f"The scheduled task gave no result: {reason}")
        return json.loads(result.read_text("utf-8"))


def main(args=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("program")
    parser.add_argument("--seconds", type=float, default=20)
    parser.add_argument("--no-desktop", action="store_true")
    parser.add_argument("--result", type=pathlib.Path, help=argparse.SUPPRESS)
    options = parser.parse_args(args)
    if not pathlib.Path(options.program).is_file():
        parser.error(f"there is no {options.program}")
    if options.no_desktop:
        kept_running, code, output = launch_without_desktop(options.program, options.seconds)
    else:
        kept_running, code, output = launch([options.program], options.seconds)
    if options.result:
        options.result.write_text(json.dumps([kept_running, code, output]), "utf-8")
        return 0
    if output:
        print(output.rstrip())
    where = " without a desktop" if options.no_desktop else ""
    if not kept_running:
        print(f"{options.program} ended by itself{where} with exit code {code} ({code & 0xFFFFFFFF:#010x})")
        return 1
    if output and not options.no_desktop:
        print(f"{options.program} was still running after {options.seconds:g} seconds, but it printed an error")
        return 1
    print(f"{options.program} was still running{where} after {options.seconds:g} seconds")
    return 0


if __name__ == "__main__":
    # A Windows pipe has a code page that lacks characters a program may print.
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    sys.exit(main())
