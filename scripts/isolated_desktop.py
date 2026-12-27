"""Run a local Windows UI test on a new, non-interactive desktop.

Usage: py scripts/isolated_desktop.py scripts/test_native_viewport.py EXE [flags]
There is no switch to the test desktop and no fallback to the user's desktop.
"""
import ctypes as c
from ctypes import wintypes as w
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import uuid

user = c.WinDLL("user32", use_last_error=True)
kernel = c.WinDLL("kernel32", use_last_error=True)
user.CreateDesktopW.restype = w.HANDLE
user.GetThreadDesktop.restype = w.HANDLE


class Startup(c.Structure):
    _fields_ = [("cb", w.DWORD), ("reserved", w.LPWSTR), ("desktop", w.LPWSTR),
                ("title", w.LPWSTR), ("geometry_flags", w.DWORD * 8),
                ("show", w.WORD), ("extra", w.WORD), ("data", c.c_void_p),
                ("handles", w.HANDLE * 3)]


class Process(c.Structure):
    _fields_ = [("process", w.HANDLE), ("thread", w.HANDLE),
                ("pid", w.DWORD), ("tid", w.DWORD)]


def check(result):
    if not result:
        raise c.WinError(c.get_last_error())
    return result


def launch(args):
    if "--display-probe" in args:
        raise SystemExit("Desktop duplication requires a visible display")
    name = "vcloth-test-" + uuid.uuid4().hex
    # The test needs to create windows and inspect its own controls.
    # Never request DESKTOP_SWITCHDESKTOP.
    desk = w.HANDLE(check(user.CreateDesktopW(name, None, None, 0, 0x7f, None)))
    try:
        with tempfile.TemporaryDirectory() as folder:
            output = Path(folder) / "test.log"
            command = subprocess.list2cmdline([sys.executable, "-B", __file__,
                                               "--child", name, str(output), *args])
            startup = Startup(cb=c.sizeof(Startup), desktop=name)
            proc = Process()
            check(kernel.CreateProcessW(sys.executable, c.create_unicode_buffer(command),
                                        None, None, False, 0x08000000, None, None,
                                        c.byref(startup), c.byref(proc)))
            kernel.CloseHandle(w.HANDLE(proc.thread))
            handle = w.HANDLE(proc.process)
            try:
                if kernel.WaitForSingleObject(handle, -1) != 0:
                    raise c.WinError(c.get_last_error())
                status = w.DWORD()
                check(kernel.GetExitCodeProcess(handle, c.byref(status)))
                if output.exists():
                    sys.stdout.buffer.write(output.read_bytes())
                return status.value
            finally:
                kernel.CloseHandle(handle)
    finally:
        user.CloseDesktop(desk)


def child(name, log, args):
    sys.stdout = sys.stderr = open(log, "w", encoding="utf-8", buffering=1)
    desk = w.HANDLE(check(user.GetThreadDesktop(kernel.GetCurrentThreadId())))
    actual = c.create_unicode_buffer(128)
    check(user.GetUserObjectInformationW(desk, 2, actual, c.sizeof(actual), c.byref(w.DWORD())))
    if actual.value != name or not name.startswith("vcloth-test-"):
        raise RuntimeError("Isolation unavailable")
    print("Verified isolated desktop", name)
    os.environ["VCLOTH_TEST_DESKTOP"] = name
    if Path(args[0]).suffix.lower() == ".ps1":
        result = subprocess.run(["pwsh.exe", "-NoProfile", "-NonInteractive", "-File", *args],
                                stdout=sys.stdout, stderr=subprocess.STDOUT,
                                stdin=subprocess.DEVNULL, creationflags=subprocess.CREATE_NO_WINDOW)
        raise SystemExit(result.returncode)
    sys.argv = args
    sys.path[0] = str(Path(args[0]).resolve().parent)
    runpy.run_path(args[0], run_name="__main__")


if __name__ == "__main__":
    if sys.argv[1] == "--child":
        child(sys.argv[2], sys.argv[3], sys.argv[4:])
    else:
        sys.exit(launch(sys.argv[1:]))
