"""Time Windows launch to managed project acceptance. Use a clean saved fixture."""
import ctypes as c
from ctypes import wintypes as w
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time


class Memory(c.Structure):
    _fields_ = [("size", w.DWORD), ("faults", w.DWORD), ("peak", c.c_size_t),
                ("working", c.c_size_t), ("other", c.c_size_t * 6)]


def checksum(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").digest()


exe, project = (Path(p).resolve(strict=True) for p in sys.argv[1:])
before = checksum(project)
startup = subprocess.STARTUPINFO()
startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
startup.wShowWindow = 0
u = c.windll.user32
with tempfile.TemporaryDirectory() as profile:
    marker = Path(profile) / "vClothTool" / "last-project.txt"
    start = time.perf_counter()
    process = subprocess.Popen([exe, project], startupinfo=startup, env=dict(os.environ, LOCALAPPDATA=profile))
    print("Launched", process.pid, exe.name, project.stat().st_size, "manifest bytes")
    try:
        while not marker.exists() or marker.stat().st_size == 0:
            assert process.poll() is None, process.returncode
            if time.perf_counter() - start > 1800:
                raise TimeoutError("Project open exceeded 30 minutes")
            time.sleep(.05)
        elapsed = time.perf_counter() - start
        assert Path(marker.read_text(encoding="utf8")) == project
        memory = Memory()
        memory.size = c.sizeof(memory)
        assert c.windll.psapi.GetProcessMemoryInfo(w.HANDLE(process._handle), c.byref(memory), memory.size)
        print(f"Accepted in {elapsed:.2f}s, peak working set {memory.peak / 2**20:.1f} MiB")
        @c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
        def close(hwnd, _):
            pid = w.DWORD()
            u.GetWindowThreadProcessId(hwnd, c.byref(pid))
            if pid.value == process.pid:
                title = c.create_unicode_buffer(256)
                u.GetWindowTextW(hwnd, title, len(title))
                if title.value == "vClothTool":
                    u.PostMessageW(hwnd, 0x10, 0, 0)
            return True
        time.sleep(1)
        u.EnumWindows(close, 0)
        assert process.wait(timeout=60) == 0
        assert checksum(project) == before
        print("Clean exit, unchanged manifest")
    finally:
        if process.poll() is None:
            process.terminate()
            process.wait()
