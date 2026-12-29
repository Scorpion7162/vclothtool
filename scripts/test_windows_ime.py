"""Exercise Windows composition messages in a disposable Studio session.

py scripts/isolated_desktop.py scripts/test_windows_ime.py target/debug/vclothtool.exe
"""
import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from test_windows_accessibility import powershell, press, read_tree
from win32_fixture import post, u, windows_for_pid


def expect_command(hwnd, expected):
    query = r"""
    $ErrorActionPreference = 'Stop'
    [Console]::OutputEncoding = [Text.Encoding]::UTF8
    Add-Type -AssemblyName UIAutomationClient
    $root = [Windows.Automation.AutomationElement]::FromHandle([IntPtr]::new(HANDLE_VALUE))
    $name = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty, "Command search")
    $inputField = $root.FindFirst([Windows.Automation.TreeScope]::Descendants, $name)
    if (!$inputField) { throw ("Command search closed. " + $root.Current.ItemStatus) }
    $b = $inputField.Current.BoundingRectangle
    $value = $inputField.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value
    @($value, ($b.Left + 1), ($b.Top + $b.Height / 2)) | ConvertTo-Json -Compress
    """
    actual, left, middle = json.loads(powershell(hwnd, query))
    assert actual == expected, (actual, expected)
    return wintypes.POINT(round(left), round(middle))


def run(exe, home):
    proc = subprocess.Popen([exe], env=dict(os.environ, LOCALAPPDATA=home, APPDATA=home))
    try:
        deadline = time.monotonic() + 15
        while proc.poll() is None and time.monotonic() < deadline:
            hwnd = next((h for h, name, _ in windows_for_pid(proc.pid) if name.startswith("vClothTool")), None)
            if hwnd and u.IsWindowVisible(hwnd):
                break
            time.sleep(.08)
        else:
            raise AssertionError("Studio window unavailable")
        press(hwnd, 0x70)  # F1
        expect_command(hwnd, "")
        start, char, end = 0x10D, 0x286, 0x10E
        post(hwnd, start, 0)
        press(hwnd, 13)  # Selecting a candidate must leave Commands open.
        post(hwnd, char, 13)
        expect_command(hwnd, "")
        text = "衣服🧵"
        raw = text.encode("utf-16-le")
        for i in range(0, len(raw), 2):
            post(hwnd, char, int.from_bytes(raw[i:i + 2], "little"))
        post(hwnd, end, 0)
        expect_command(hwnd, text)
        press(hwnd, 8)
        press(hwnd, ord("7"))
        expect_command(hwnd, "衣服7")
        post(hwnd, start, 0)
        post(hwnd, char, 0xD83E)
        press(hwnd, 0x1B)
        post(hwnd, end, 0)
        post(hwnd, start, 0)
        post(hwnd, char, 0xDDF5)  # Never pair with a cancelled high surrogate.
        post(hwnd, end, 0)
        # Use UIA bounds and local messages, never the desktop cursor.
        point = expect_command(hwnd, "衣服7")
        assert u.ScreenToClient(wintypes.HWND(hwnd), ctypes.byref(point))
        position = point.x | point.y << 16
        post(hwnd, 0x200, 0, position)
        post(hwnd, 0x201, 1, position)
        post(hwnd, 0x202, 0, position)
        press(hwnd, ord("8"))
        expect_command(hwnd, "8衣服7")
        post(hwnd, 0x201, 1, position)
        # Release beyond the right edge without an intermediate move in the field.
        rect = wintypes.RECT()
        assert u.GetClientRect(wintypes.HWND(hwnd), ctypes.byref(rect))
        post(hwnd, 0x202, 0, (rect.right - 5) | point.y << 16)
        press(hwnd, ord("9"))
        expect_command(hwnd, "9")
        press(hwnd, 0x1B)
        press(hwnd, 0x70)
        press(hwnd, 0x28)
        def focused():
            return [node["name"] for node in read_tree(hwnd)[1:] if node["focused"]]

        selected = focused()
        press(hwnd, 0x76)  # F7 moves focus off the editor.
        assert selected and focused() != selected
        post(hwnd, start, 0)
        post(hwnd, char, ord("衣"))
        press(hwnd, 0x1B)
        post(hwnd, end, 0)
        expect_command(hwnd, "")
        assert focused() == selected, "IME swallowed the key to leave F7 navigation"
        press(hwnd, 0x1B)
        post(hwnd, 0x10, 0)
        assert proc.wait(timeout=15) == 0
        print("IME messages passed for Enter, CJK, surrogate pairs, Backspace, typing, cancellation, pointer caret, drag selection and F7")
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()


if __name__ == "__main__":
    if not os.environ.get("VCLOTH_TEST_DESKTOP", "").startswith("vcloth-test-"):
        raise SystemExit("Run through scripts/isolated_desktop.py")
    with tempfile.TemporaryDirectory() as temp:
        run(Path(sys.argv[1]).resolve(strict=True), temp)
