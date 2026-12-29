"""Exercise wrapped Project details text on a temporary Windows desktop.

py scripts/isolated_desktop.py scripts/test_windows_notes.py target/debug/vclothtool.exe
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from test_windows_accessibility import expect_status, powershell, press
from win32_fixture import post, u, windows_for_pid


def open_notes(hwnd):
    press(hwnd, 0x70)
    for char in "NOTES":
        press(hwnd, ord(char))
    expect_status(hwnd, "Project details and notes")
    press(hwnd, 13)
    for _ in range(3):
        press(hwnd, 9)
    expect_status(hwnd, "Project details. Notes. Jacket", "Notes")


def select_word(hwnd):
    powershell(hwnd, r"""
    $ErrorActionPreference = 'Stop'
    Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase
    $root = [Windows.Automation.AutomationElement]::FromHandle([IntPtr]::new(HANDLE_VALUE))
    $name = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty, 'Notes')
    $edit = $root.FindFirst([Windows.Automation.TreeScope]::Descendants, $name)
    $value = $edit.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value
    $text = $null
    if (!$edit.TryGetCurrentPattern([Windows.Automation.TextPattern]::Pattern, [ref]$text)) {
        throw 'Notes lacks TextPattern'
    }
    $doc = $text.DocumentRange
    if ($doc.GetText(-1) -cne $value) { throw 'Notes text differs from its value' }
    $rows = $doc.GetBoundingRectangles()
    if ($rows.Length -lt 3 -or $rows[0].Top -ge $rows[1].Top -or $rows[1].Top -ge $rows[2].Top) {
        throw "Missing distinct bounds for newlines and wrapping ($($rows.Length) rectangles)"
    }
    $line = $doc.Clone()
    if ($line.Move([Windows.Automation.Text.TextUnit]::Line, 1) -ne 1 -or
        !$line.GetText(-1).StartsWith('Indigo jacket')) { throw 'Line movement missed newline' }
    $paragraph = $line.Clone()
    $paragraph.ExpandToEnclosingUnit([Windows.Automation.Text.TextUnit]::Paragraph)
    if (!$paragraph.GetText(-1).EndsWith('hem') -or
        $line.GetText(-1).Length -ge $paragraph.GetText(-1).Length) { throw 'Wrap ignored' }
    if ($line.Move([Windows.Automation.Text.TextUnit]::Line, 1) -ne 1 -or
        $line.GetBoundingRectangles()[0].Top -ne $rows[2].Top) { throw 'Wrong wrapped line' }
    $start = [Windows.Automation.Text.TextPatternRangeEndpoint]::Start
    $end = [Windows.Automation.Text.TextPatternRangeEndpoint]::End
    $line.MoveEndpointByRange($end, $line, $start)
    $line.Select()
    for ($i = 0; $i -lt 100; $i++) {
        if ($text.GetSelection()[0].Compare($line)) { break }
        Start-Sleep -Milliseconds 30
    }
    $caret = $text.GetSelection()[0].GetBoundingRectangles()
    if ($caret.Length -ne 1 -or $caret[0].Top -ne $rows[2].Top) {
        throw 'Caret at a wrap appeared on the wrong row'
    }
    $word = $doc.FindText('Indigo', $false, $false)
    $box = $word.GetBoundingRectangles()[0]
    if ($box.Top -ne $rows[1].Top) { throw 'Wrong second-line word bounds' }
    $hit = $text.RangeFromPoint([Windows.Point]::new($box.Left + .5, $box.Top + $box.Height / 2))
    if ($hit.CompareEndpoints($start, $word, $start) -ne 0) { throw 'Wrong second-line hit' }
    $word.Select()
    for ($i = 0; $i -lt 100; $i++) {
        if ($text.GetSelection()[0].Compare($word)) { return }
        Start-Sleep -Milliseconds 30
    }
    throw 'Notes selection did not update'
    """)


def scroll_notes(hwnd):
    powershell(hwnd, r"""
    $ErrorActionPreference = 'Stop'
    Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase
    $root = [Windows.Automation.AutomationElement]::FromHandle([IntPtr]::new(HANDLE_VALUE))
    $name = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty, 'Notes')
    $edit = $root.FindFirst([Windows.Automation.TreeScope]::Descendants, $name)
    $value = $edit.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern)
    $text = $edit.GetCurrentPattern([Windows.Automation.TextPattern]::Pattern)
    $long = "First seam" + [char]10 + (("Pattern" + [char]10) * 100) + "Final seam"
    $value.SetValue($long)
    function WaitFor($check, $reason) {
        for ($i = 0; $i -lt 100; $i++) {
            if (& $check) { return }
            Start-Sleep -Milliseconds 30
        }
        throw $reason
    }
    WaitFor { $text.DocumentRange.GetText(-1) -ceq $long } 'Long notes not applied'
    $first = $text.DocumentRange.FindText('First seam', $false, $false)
    $last = $text.DocumentRange.FindText('Final seam', $false, $false)
    WaitFor { $last.GetBoundingRectangles().Length -gt 0 } 'Caret did not follow the last line'
    $before = $text.GetSelection()[0]
    if ($first.GetBoundingRectangles().Length) { throw 'Offscreen line reported visible' }
    $first.ScrollIntoView($true)
    WaitFor { $first.GetBoundingRectangles().Length -gt 0 } 'Did not scroll up'
    if (!$text.GetSelection()[0].Compare($before)) { throw 'Scrolling moved the caret' }
    $last.ScrollIntoView($false)
    WaitFor { $last.GetBoundingRectangles().Length -gt 0 } 'Did not scroll down'
    if (!$text.GetSelection()[0].Compare($before)) { throw 'Scrolling changed selection' }
    $trailing = ("a" + [char]10) * 80
    $value.SetValue($trailing)
    WaitFor { $text.DocumentRange.GetText(-1) -ceq $trailing } 'Lost final line break'
    WaitFor { $text.GetSelection()[0].GetBoundingRectangles().Length -eq 1 } 'No caret on final blank line'
    if (!$text.GetVisibleRanges()[0].GetText(-1).EndsWith([string][char]10)) {
        throw 'Last empty line missing'
    }
    """)


def run(exe, root):
    notes = "Jacket\nIndigo jacket " + "stitching " * 18 + "hem"
    project = root / "Notes.vcloth"
    project.write_text(json.dumps(dict(addon=True, items=[], details=dict(notes=notes))))
    original = project.read_bytes()
    env = dict(os.environ, LOCALAPPDATA=str(root), APPDATA=str(root))
    proc = subprocess.Popen([exe, project], env=env)
    try:
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline and proc.poll() is None:
            hwnd = next((h for h, name, _ in windows_for_pid(proc.pid) if name.startswith("vClothTool")), None)
            if hwnd and u.IsWindowVisible(hwnd):
                break
            time.sleep(.08)
        else:
            raise AssertionError("Studio window unavailable")
        expect_status(hwnd, "Project setup.")
        open_notes(hwnd)
        select_word(hwnd)
        press(hwnd, ord("7"))
        expect_status(hwnd, notes.replace("Indigo", "7"), "Notes")
        press(hwnd, 0x1B)
        open_notes(hwnd)
        expect_status(hwnd, notes, "Notes")
        scroll_notes(hwnd)
        press(hwnd, 0x1B)
        open_notes(hwnd)
        for key in [0x26] * 5 + [0x24, 0x28, 0x23, 0x24, ord("7")]:
            press(hwnd, key)
        expect_status(hwnd, notes.replace("Indigo", "7Indigo"), "Notes")
        press(hwnd, 0x1B)
        post(hwnd, 0x10, 0)
        assert proc.wait(timeout=15) == 0
        assert project.read_bytes() == original
        print("Notes line movement, wrapping, scrolling, hit testing, selection, typing and cancellation passed")
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()


if __name__ == "__main__":
    if not os.environ.get("VCLOTH_TEST_DESKTOP", "").startswith("vcloth-test-"):
        raise SystemExit("Run through scripts/isolated_desktop.py")
    with tempfile.TemporaryDirectory() as temp:
        run(Path(sys.argv[1]).resolve(strict=True), Path(temp))
