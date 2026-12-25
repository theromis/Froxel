"""Checks of tools/windows_launch.py with Python as the started program."""
import contextlib
import ctypes
import io
import os
import pathlib
import shutil
import sys
import tempfile
import unittest
from unittest import mock

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import windows_launch


def run(*args, launched=None, schtasks=None):
    """`main`'s exit code and output, with a made-up `launch` or `schtasks`."""
    patches = contextlib.ExitStack()
    with patches, contextlib.redirect_stdout(io.StringIO()) as printed:
        if launched:
            patches.enter_context(mock.patch.object(windows_launch, "launch", lambda *_: launched))
        if schtasks:
            patches.enter_context(mock.patch.object(windows_launch.subprocess, "run", schtasks))
        return windows_launch.main([sys.executable, *args]), printed.getvalue()


class Schtasks:
    """Runs a task's `run.cmd` itself: `inner` is what the program did there."""

    def __init__(self, inner):
        self.inner, self.calls = inner, []

    def __call__(self, command, check):
        assert check
        self.calls.append(command[1])
        if command[1] == "/create":
            assert command[command.index("/ru") + 1] == "SYSTEM"
            self.script = pathlib.Path(command[command.index("/tr") + 1].strip('"'))
        if command[1] == "/run":
            start, end = self.script.read_text().splitlines()
            line, log = start.removesuffix(" 2>&1").split(" > ")
            assert line.startswith(str(sys.executable)), line
            if self.inner:
                _, options = line.split(" --seconds ")
                run("--seconds", *options.split(), launched=self.inner)
            else:
                pathlib.Path(log.strip('"')).write_text("Access is denied")
            pathlib.Path(end.removeprefix("echo done > ").strip('"')).write_text("done")


class Launch(unittest.TestCase):
    def test_a_program_that_keeps_running_passes(self):
        code = "import sys, time; print('up', flush=True); time.sleep(60)"
        kept_running, exit_code, output = windows_launch.launch([sys.executable, "-c", code], 2)
        self.assertTrue(kept_running)
        self.assertIsNone(exit_code)
        self.assertIn("up", output)

    def test_a_program_that_ends_fails_with_its_error(self):
        code = "import sys; sys.stderr.write('Invalid surface'); sys.exit(101)"
        kept_running, exit_code, output = windows_launch.launch([sys.executable, "-c", code], 30)
        self.assertFalse(kept_running)
        self.assertEqual(exit_code, 101)
        self.assertIn("Invalid surface", output)

    @unittest.skipUnless(sys.platform == "win32", "needs Windows")
    def test_a_missing_dll_is_a_failure_and_shows_no_box(self):
        old = ctypes.windll.kernel32.SetErrorMode(0)
        self.addCleanup(ctypes.windll.kernel32.SetErrorMode, old)
        with tempfile.TemporaryDirectory() as folder, mock.patch.dict(os.environ, PATH=""):
            # Python's own DLL lies beside it, so a copy elsewhere does not find it.
            program = shutil.copy(sys.executable, folder)
            kept_running, exit_code, _ = windows_launch.launch([program], 10)
        self.assertFalse(kept_running)
        self.assertEqual(exit_code & 0xFFFFFFFF, 0xC0000135)

    def test_ending_without_an_error_is_a_failure_too(self):
        code, printed = run(launched=(False, 0, ""))
        self.assertEqual(code, 1)
        self.assertIn("ended by itself with exit code 0 (0x00000000)", printed)

    def test_a_program_that_goes_on_with_an_error_passes_only_without_a_desktop(self):
        undrawn = (True, None, "egui_wgpu::winit: Failed to configure the surface")
        code, printed = run(launched=undrawn)
        self.assertEqual(code, 1)
        self.assertIn("Failed to configure the surface", printed)
        self.assertIn("printed an error", printed)
        code, printed = run("--no-desktop", schtasks=Schtasks(undrawn))
        self.assertEqual(code, 0)
        self.assertIn("still running without a desktop", printed)

    def test_a_healthy_start_passes(self):
        code, printed = run(launched=(True, None, ""))
        self.assertEqual((code, printed), (0, f"{sys.executable} was still running after 20 seconds\n"))

    def test_without_a_desktop_a_task_starts_the_program_and_is_deleted(self):
        schtasks = Schtasks((False, 101, "Invalid surface"))
        code, printed = run("--no-desktop", schtasks=schtasks)
        self.assertEqual(code, 1)
        self.assertEqual(schtasks.calls, ["/create", "/run", "/delete"])
        self.assertIn("Invalid surface", printed)
        self.assertIn("without a desktop with exit code 101 (0x00000065)", printed)

    def test_a_task_that_cannot_start_the_program_says_why(self):
        schtasks = Schtasks(None)
        with self.assertRaisesRegex(SystemExit, "Access is denied"):
            run("--no-desktop", schtasks=schtasks)
        self.assertEqual(schtasks.calls, ["/create", "/run", "/delete"])

    def test_a_missing_program_is_an_error_at_once(self):
        with self.assertRaises(SystemExit), contextlib.redirect_stderr(io.StringIO()) as printed:
            windows_launch.main(["no-such-program.exe", "--no-desktop"])
        self.assertIn("there is no no-such-program.exe", printed.getvalue())


if __name__ == "__main__":
    unittest.main()
