"""Exercise Windows UI Automation text ranges on an isolated Studio window.

py scripts/isolated_desktop.py scripts/test_windows_text.py target/debug/vclothtool.exe
"""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from test_windows_accessibility import powershell, press
from win32_fixture import post, u, windows_for_pid


def check_text(hwnd):
    # Keep COM ranges alive across edits and closing/reopening the same field.
    query = r"""
    $ErrorActionPreference = 'Stop'
    Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase
    $refs = @([Windows.Automation.AutomationElement].Assembly.Location,
              [Windows.Automation.AutomationProperty].Assembly.Location,
              [Windows.Point].Assembly.Location)
    Add-Type -ReferencedAssemblies $refs -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Automation;
using System.Windows.Automation.Text;

public static class TextCheck {
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr key, IntPtr bits);
    [DllImport("user32.dll")] static extern uint MapVirtualKey(uint key, uint type);
    static void Press(IntPtr hwnd, uint key) {
        int bits = 1 | (int)(MapVirtualKey(key, 0) << 16);
        if (key == 0x24 || key == 0x25 || key == 0x27) bits |= 1 << 24;
        if (!PostMessage(hwnd, 0x100, (IntPtr)key, (IntPtr)bits) ||
            !PostMessage(hwnd, 0x101, (IntPtr)key, (IntPtr)(bits | unchecked((int)0xc0000000))))
            throw new Exception("Failed to post key " + key);
    }
    static void Require(bool ok, string message) {
        if (!ok) throw new Exception(message);
    }
    static void WaitFor(Func<bool> ready, string message) {
        for (int i = 0; i < 100; ++i) {
            if (ready()) return;
            Thread.Sleep(30);
        }
        throw new Exception(message);
    }
    static TextPatternRange Selected(TextPattern text) {
        var selected = text.GetSelection();
        Require(selected.Length == 1, "Expected one selection or caret");
        return selected[0];
    }
    static void ExpectEvent(AutomationElement edit, AutomationEvent id, Action change) {
        var observed = new ManualResetEventSlim();
        AutomationEventHandler handler = (sender, e) => observed.Set();
        Automation.AddAutomationEventHandler(id, edit, TreeScope.Element, handler);
        try {
            change();
            Require(observed.Wait(5000), "No " + id.ProgrammaticName + " event");
        } finally {
            Automation.RemoveAutomationEventHandler(id, edit, handler);
        }
    }
    static string Prefix(TextPattern text) {
        var caret = Selected(text);
        if (caret.GetText(-1) != "") return null;  // A posted key may still be waiting for repaint.
        var prefix = text.DocumentRange;
        prefix.MoveEndpointByRange(TextPatternRangeEndpoint.End, caret, TextPatternRangeEndpoint.Start);
        return prefix.GetText(-1);
    }
    public static void Check(IntPtr hwnd) {
        var root = AutomationElement.FromHandle(hwnd);
        var name = new PropertyCondition(AutomationElement.NameProperty, "Command search");
        Func<AutomationElement> find = () => root.FindFirst(TreeScope.Descendants, name);
        WaitFor(() => find() != null, "Commands did not open");
        var edit = find();
        object pattern;
        Require(edit.TryGetCurrentPattern(TextPattern.Pattern, out pattern), "Command search lacks TextPattern");
        var text = (TextPattern)pattern;
        var value = (ValuePattern)edit.GetCurrentPattern(ValuePattern.Pattern);
        Require(text.SupportedTextSelection == SupportedTextSelection.Single, "Selection unavailable");
        Require(Prefix(text) == "", "Initial caret not empty");

        const string needle = "\u8863\U0001F9F5";
        const string sample = "hat " + needle + " coat";
        ExpectEvent(edit, TextPattern.TextChangedEvent, () => value.SetValue(sample));
        WaitFor(() => text.DocumentRange.GetText(-1) == sample, "TextPattern did not receive SetValue");
        var doc = text.DocumentRange;
        Require(Prefix(text) == sample, "Caret did not move to end");
        Require(doc.GetText(3) == "hat" && doc.GetText(0) == "", "GetText length incorrect");
        Require(doc.GetText(6) == "hat \u8863" && doc.GetText(7) == "hat " + needle,
                "GetText split a surrogate pair");
        Require(Automation.Compare(doc.GetEnclosingElement(), edit), "Wrong enclosing field");
        Require(doc.Compare(doc.Clone()), "Clone changed the range");
        Require(Object.Equals(doc.GetAttributeValue(TextPattern.IsReadOnlyAttribute), false),
                "Command search must report editable text");
        Require(Object.Equals(doc.GetAttributeValue(TextPattern.BulletStyleAttribute), AutomationElement.NotSupported),
                "Unsupported attributes must return the UIA sentinel");
        var visible = text.GetVisibleRanges();
        Require(visible.Length == 1 && visible[0].Compare(doc), "Missing visible command text");
        var word = doc.FindText("COAT", true, true);
        Require(word != null && word.GetText(-1) == "coat", "Backward case-insensitive search failed");
        Require(doc.FindText("shoe", false, false) == null, "Found absent text");
        var part = doc.FindText(needle, false, false);
        Require(part != null && part.GetText(-1) == needle, "Unicode search failed");
        var previous = word.Clone();
        Require(previous.Move(TextUnit.Word, -1) == -1 && previous.GetText(-1).Trim() == needle,
                "Word movement skipped Unicode text");
        var next = doc.Clone();
        Require(next.Move(TextUnit.Word, 1) == 1 && next.Compare(previous),
                "Moving a document range did not normalize to one word");
        Require(previous.MoveEndpointByUnit(TextPatternRangeEndpoint.End, TextUnit.Character, -1) == -1 &&
                previous.Compare(part), "Moving an endpoint selected the wrong characters");
        var character = part.Clone();
        character.ExpandToEnclosingUnit(TextUnit.Character);
        Require(character.GetText(-1) == "\u8863", "Wrong first character");
        Require(character.Move(TextUnit.Character, 1) == 1 &&
                character.GetText(-1) == "\U0001F9F5", "Character movement split a surrogate pair");
        Require(character.Move(TextUnit.Character, -1) == -1 &&
                character.GetText(-1) == "\u8863", "Reverse character movement failed");

        var rects = word.GetBoundingRectangles();
        Require(rects.Length == 1 && rects[0].Width > 0 && rects[0].Height > 0 &&
                edit.Current.BoundingRectangle.Contains(rects[0]), "Invalid word bounds");
        var point = new System.Windows.Point(rects[0].Left + 0.5, rects[0].Top + rects[0].Height / 2);
        var hit = text.RangeFromPoint(point);
        Require(hit.CompareEndpoints(TextPatternRangeEndpoint.Start, word, TextPatternRangeEndpoint.Start) == 0,
                "Point at start of word maps to a different character");
        ExpectEvent(edit, TextPattern.TextSelectionChangedEvent, part.Select);
        WaitFor(() => Selected(text).Compare(part), "Select did not update the editor");
        Press(hwnd, 0x37);
        WaitFor(() => value.Current.Value == "hat 7 coat", "Typing failed to replace just the selection");
        Require(Prefix(text) == "hat 7", "Incorrect caret after replacement");
        Press(hwnd, 0x25);
        WaitFor(() => Prefix(text) == "hat ", "Left arrow did not move caret");

        const string accent = "e\u0301";
        const string joined = "\U0001F469\u200D\U0001F4BB";
        const string combined = accent + joined + "\u00A0coat";
        value.SetValue(combined);
        WaitFor(() => text.DocumentRange.GetText(-1) == combined, "Missing combined characters");
        var cluster = text.DocumentRange;
        cluster.ExpandToEnclosingUnit(TextUnit.Character);
        Require(cluster.GetText(-1) == accent, "Character movement split a combining accent");
        Require(cluster.Move(TextUnit.Character, 1) == 1 && cluster.GetText(-1) == joined,
                "Character movement split a joined emoji");
        Require(cluster.MoveEndpointByUnit(TextPatternRangeEndpoint.Start, TextUnit.Character, -1) == -1 &&
                cluster.GetText(-1) == accent + joined, "Backward endpoint split a combined character");
        Require(cluster.Move(TextUnit.Word, 1) == 1 && cluster.GetText(-1) == "coat",
                "Word movement skipped a nonbreaking space");
        text.DocumentRange.FindText("e", false, false).Select();
        WaitFor(() => Selected(text).GetText(-1) == accent, "Partial match lost its combining mark");
        Press(hwnd, 0x24);
        WaitFor(() => Prefix(text) == "", "Home failed on combined text");
        Press(hwnd, 0x27);
        WaitFor(() => Prefix(text) == accent, "Right arrow split a combining accent");
        Press(hwnd, 0x27);
        WaitFor(() => Prefix(text) == accent + joined, "Right arrow split a joined emoji");
        Press(hwnd, 0x08);
        WaitFor(() => value.Current.Value == accent + "\u00A0coat", "Backspace left part of an emoji");

        string wide = "begin" + new string('W', 52) + "end";
        value.SetValue(wide);
        WaitFor(() => text.DocumentRange.GetText(-1) == wide, "Missing long command text");
        string suffix = text.GetVisibleRanges()[0].GetText(-1);
        Require(suffix.Length < wide.Length && suffix.EndsWith("end") && wide.EndsWith(suffix),
                "Visible range did not follow the trailing caret");
        var begin = text.DocumentRange.FindText("begin", false, false);
        Require(begin.GetBoundingRectangles().Length == 0, "Clipped leading text exposed a hit target");
        Press(hwnd, 0x24);
        WaitFor(() => Prefix(text) == "", "Home did not move caret");
        string start = text.GetVisibleRanges()[0].GetText(-1);
        Require(start.Length < wide.Length && start.StartsWith("begin") && wide.StartsWith(start),
                "Visible range did not follow Home");
        Require(begin.GetBoundingRectangles().Length == 1, "Home did not reveal leading text");
        var stale = text.DocumentRange;
        Press(hwnd, 0x1B);
        WaitFor(() => find() == null, "Commands did not close");
        Press(hwnd, 0x70);
        WaitFor(() => find() != null, "Commands did not reopen");
        try {
            stale.Select();
            throw new Exception("A range from the closed field could still select text");
        } catch (ElementNotAvailableException) {}
    }
}
'@
    [TextCheck]::Check([IntPtr]::new(HANDLE_VALUE))
    """
    powershell(hwnd, query, timeout=60)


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
        press(hwnd, 0x70)
        check_text(hwnd)
        press(hwnd, 0x1B)
        post(hwnd, 0x10, 0)
        assert proc.wait(timeout=15) == 0
        print("TextPattern passed for Unicode, ranges, bounds, clipping, hit testing, events, selection, typing, caret and stale fields")
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()


if __name__ == "__main__":
    if not os.environ.get("VCLOTH_TEST_DESKTOP", "").startswith("vcloth-test-"):
        raise SystemExit("Run through scripts/isolated_desktop.py")
    with tempfile.TemporaryDirectory() as temp:
        run(Path(sys.argv[1]).resolve(strict=True), temp)
