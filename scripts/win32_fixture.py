"""Window operations shared by the Windows desktop regression scripts."""
import ctypes as c
import time
from ctypes import wintypes as w

u = c.windll.user32


def capture(hwnd):
    # A window can exist before its client surface is ready to copy.
    deadline = time.monotonic() + 2
    while True:
        frame = _capture_once(hwnd)
        if frame is not None:
            return frame
        if not u.IsWindow(hwnd) or time.monotonic() >= deadline:
            raise RuntimeError(f"Could not capture client area for window {hwnd}")
        time.sleep(.04)


def _capture_once(hwnd):
    from PIL import Image

    g = c.windll.gdi32
    rect = w.RECT()
    if not u.GetClientRect(hwnd, c.byref(rect)) or not rect.right or not rect.bottom:
        return None
    width, height = rect.right, rect.bottom
    for f in (u.GetDC, g.CreateCompatibleDC, g.CreateCompatibleBitmap, g.SelectObject):
        f.restype = w.HANDLE
    dc = w.HANDLE(u.GetDC(hwnd))
    mem = w.HANDLE(g.CreateCompatibleDC(dc))
    bmp = w.HANDLE(g.CreateCompatibleBitmap(dc, width, height))
    old = w.HANDLE(g.SelectObject(mem, bmp))
    try:
        if not u.PrintWindow(hwnd, mem, 3):
            return None
        buf = c.create_string_buffer(width * height * 4)
        if g.GetBitmapBits(bmp, len(buf), buf) != len(buf):
            raise RuntimeError("GetBitmapBits returned an incomplete viewport capture")
        return Image.frombytes("RGB", (width, height), buf.raw, "raw", "BGRX")
    finally:
        g.SelectObject(mem, old)
        g.DeleteObject(bmp)
        g.DeleteDC(mem)
        u.ReleaseDC(hwnd, dc)


def windows_for_pid(process_id):
    out = []

    @c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    def visit(hwnd, _):
        pid = w.DWORD()
        u.GetWindowThreadProcessId(hwnd, c.byref(pid))
        if pid.value == process_id:
            title = c.create_unicode_buffer(256)
            cls = c.create_unicode_buffer(256)
            u.GetWindowTextW(hwnd, title, 256)
            u.GetClassNameW(hwnd, cls, 256)
            out.append((hwnd, title.value, cls.value))
        return True

    u.EnumWindows(visit, 0)
    return out


def post(h, m, k, l=0):
    if not u.PostMessageW(w.HWND(h), m, k, l) and m in (0x100, 0x101, 0x20A):
        raise RuntimeError(f"Windows rejected input message {m:#x} for window {h}: {c.WinError()}")
