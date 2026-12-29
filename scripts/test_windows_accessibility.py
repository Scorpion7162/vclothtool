"""Check Windows UI Automation on an isolated vClothTool window.

py scripts/isolated_desktop.py scripts/test_windows_accessibility.py target/debug/vclothtool.exe
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
from zipfile import ZipFile

from win32_fixture import post, u, windows_for_pid


def powershell(hwnd, query, timeout=15):
    result = subprocess.run(
        ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", query.replace("HANDLE_VALUE", str(hwnd))],
        creationflags=subprocess.CREATE_NO_WINDOW, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=timeout)
    output = result.stdout.decode("utf-8-sig", errors="replace")
    if result.returncode:
        raise RuntimeError(output)
    return output


def check_controls(hwnd):
    # UIA delivers callbacks on a worker thread with no PowerShell runspace.
    query = r"""
    $ErrorActionPreference = 'Stop'
    Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase
    $refs = @([Windows.Automation.AutomationElement].Assembly.Location, [Windows.Automation.AutomationProperty].Assembly.Location,
              [Windows.Point].Assembly.Location)
    Add-Type -ReferencedAssemblies $refs -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Automation;
public static class Selection {
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr key, IntPtr bits);
    static AutomationElement Find(AutomationElement root, string name) {
        return root.FindFirst(TreeScope.Descendants,
            new PropertyCondition(AutomationElement.NameProperty, name));
    }
    static AutomationElement WaitFor(AutomationElement root, string name, ControlType role) {
        for (int i = 0; i < 100; ++i) {
            var node = Find(root, name);
            if (node != null && node.Current.ControlType == role && node.Current.IsEnabled) return node;
            Thread.Sleep(30);
        }
        throw new Exception("Missing enabled " + role.ProgrammaticName + " " + name);
    }
    static TogglePattern Mark(AutomationElement root, ToggleState state) {
        for (int i = 0; i < 100; ++i) {
            var mark = WaitFor(root, "Mark Morning jacket, row 1", ControlType.CheckBox);
            var toggle = (TogglePattern)mark.GetCurrentPattern(TogglePattern.Pattern);
            if (toggle.Current.ToggleState == state) return toggle;
            Thread.Sleep(30);
        }
        throw new Exception("Mark did not change to " + state);
    }
    static void Invoke(AutomationElement button) {
        ((InvokePattern)button.GetCurrentPattern(InvokePattern.Pattern)).Invoke();
    }
    static void RejectStale(TogglePattern mark) {
        try {
            mark.Toggle();
            throw new Exception("A stale checkbox still accepted an action");
        } catch (ElementNotAvailableException) {}
    }
    static void ExpectChange(AutomationElement node, AutomationProperty property, object before, object after, Action change) {
        var done = new ManualResetEventSlim();
        AutomationPropertyChangedEventHandler changed = (sender, args) => {
            if (Object.Equals(args.OldValue, before) && Object.Equals(args.NewValue, after)) done.Set();
        };
        Automation.AddAutomationPropertyChangedEventHandler(node, TreeScope.Element, changed, property);
        try {
            change();
            if (!done.Wait(5000)) throw new Exception("No change event for " + property.ProgrammaticName + " to " + after);
        } finally {
            Automation.RemoveAutomationPropertyChangedEventHandler(node, changed);
        }
    }
    static void Search(AutomationElement root, string field, string text) {
        var edit = WaitFor(root, field, ControlType.Edit);
        var value = (ValuePattern)edit.GetCurrentPattern(ValuePattern.Pattern);
        if (value.Current.IsReadOnly) throw new Exception(field + " should be writable");
        try {
            value.SetValue("first\nsecond");
            throw new Exception(field + " accepted multiple lines");
        } catch (ArgumentException) {}
        ExpectChange(edit, ValuePattern.ValueProperty, "", text, () => value.SetValue(text));
        for (int i = 0; i < 100; ++i) {
            var current = (ValuePattern)WaitFor(root, field, ControlType.Edit).GetCurrentPattern(ValuePattern.Pattern);
            if (current.Current.Value == text) return;
            Thread.Sleep(30);
        }
        throw new Exception("UI Automation could not change " + field);
    }
    public static void Check(IntPtr hwnd) {
        var target = AutomationElement.FromHandle(hwnd);
        var done = new ManualResetEventSlim();
        AutomationPropertyChangedEventHandler changed = (sender, args) => {
            if (Convert.ToString(args.OldValue).Contains("Morning jacket") &&
                Convert.ToString(args.NewValue).Contains("Evening jacket")) done.Set();
        };
        Automation.AddAutomationPropertyChangedEventHandler(target, TreeScope.Element, changed, AutomationElement.ItemStatusProperty);
        try {
            if (!PostMessage(hwnd, 0x100, (IntPtr)0x28, (IntPtr)0x01500001) ||
                !PostMessage(hwnd, 0x101, (IntPtr)0x28, (IntPtr)unchecked((int)0xC1500001)))
                throw new Exception("Could not send Down");
            if (!done.Wait(5000)) throw new Exception("No selection event. Current status is " + target.Current.ItemStatus);
        } finally {
            Automation.RemoveAutomationPropertyChangedEventHandler(target, changed);
        }
        var settings = WaitFor(target, "Settings", ControlType.Button);
        var save = Find(target, "Save");
        if (save == null || save.Current.ControlType != ControlType.Button ||
            save.Current.IsEnabled || save.Current.IsKeyboardFocusable)
            throw new Exception("Save must be a disabled button in an unchanged project");
        var bounds = settings.Current.BoundingRectangle;
        if (bounds.IsEmpty || bounds.Width < 1 || bounds.Height < 1 || !target.Current.BoundingRectangle.Contains(bounds))
            throw new Exception("Invalid Settings bounds " + bounds + " inside " + target.Current.BoundingRectangle);
        var point = new System.Windows.Point(bounds.X + bounds.Width / 2, bounds.Y + bounds.Height / 2);
        var hit = AutomationElement.FromPoint(point);
        if (hit == null || !Automation.Compare(settings, hit))
            throw new Exception("Settings centre at " + point + " hit " + (hit == null ? "nothing" : hit.Current.Name));
        var staleMark = Mark(target, ToggleState.Off);
        Invoke(settings);
        var doneButton = WaitFor(target, "Done", ControlType.Button);
        if (Find(target, "Search garments") != null || Find(target, "Mark Morning jacket, row 1") != null)
            throw new Exception("Settings exposed underlying library controls");
        RejectStale(staleMark);
        Invoke(doneButton);
        var freshMark = Mark(target, ToggleState.Off);
        RejectStale(staleMark);
        // UIAutomationClient passes the underlying Int32 in property events.
        ExpectChange(WaitFor(target, "Mark Morning jacket, row 1", ControlType.CheckBox),
            TogglePattern.ToggleStateProperty, (int)ToggleState.Off, (int)ToggleState.On, freshMark.Toggle);
        Mark(target, ToggleState.On).Toggle();
        Mark(target, ToggleState.Off);
        Search(target, "Search garments", "evening");
        WaitFor(target, "Mark Evening jacket, row 2", ControlType.CheckBox);
        if (Find(target, "Mark Morning jacket, row 1") != null)
            throw new Exception("Filtered garment remains accessible");
        Invoke(WaitFor(target, "Reset all filters", ControlType.Button));
        Mark(target, ToggleState.Off);
        Invoke(WaitFor(target, "Commands", ControlType.Button));
        Search(target, "Command search", "Settings");
        WaitFor(target, "Settings", ControlType.Button);
        if (Find(target, "New project") != null)
            throw new Exception("Filtered command remains accessible");
    }
}
'@
    [Selection]::Check([IntPtr]::new(HANDLE_VALUE))
    """
    # On an inactive desktop, Windows can wait two seconds for each pattern call.
    powershell(hwnd, query, timeout=50)
    expect_status(hwnd, "Commands. Settings", "Settings")
    press(hwnd, 0x1B)
    print("Selection event, disabled Save, bounds, hit test, Invoke, modal isolation, stale rejection and Toggle passed")
    print("Toggle and Value events, writable searches, multiline rejection, filtered rows and reset passed")


def read_tree(hwnd):
    query = r"""
    $ErrorActionPreference = 'Stop'
    [Console]::OutputEncoding = [Text.Encoding]::UTF8
    Add-Type -AssemblyName UIAutomationClient
    $app = [Windows.Automation.AutomationElement]::FromHandle([IntPtr]::new(HANDLE_VALUE))
    $nodes = $app.FindAll([Windows.Automation.TreeScope]::Subtree, [Windows.Automation.Condition]::TrueCondition)
    $info = foreach ($node in $nodes) {
        $c = $node.Current
        $entry = @{name=$c.Name; role=$c.ControlType.ProgrammaticName; focused=$c.HasKeyboardFocus}
        if ($node -eq $app) {
            $entry.enabled=$c.IsEnabled
            $entry.help=$c.HelpText
            $entry.status=$c.ItemStatus
        }
        if ($c.Name -eq "Search garments" -and $c.ControlType -eq [Windows.Automation.ControlType]::Edit) {
            $v=$node.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current
            $entry.value=$v.Value
            $entry.readOnly=$v.IsReadOnly
        }
        [PSCustomObject]$entry
    }
    ConvertTo-Json -InputObject @($info) -Compress
    """
    return json.loads(powershell(hwnd, query))


def expect_status(hwnd, text, focus=None):
    # Query the local tree without switching the user's foreground desktop.
    deadline = time.monotonic() + 10
    while True:
        tree = read_tree(hwnd)
        window = tree[0]
        if text.casefold() in (window["status"] or "").casefold():
            break
        if time.monotonic() >= deadline:
            raise AssertionError(f"Expected {text!r} in the window's ItemStatus, got {tree[:5]}")
        time.sleep(.1)
    assert window["role"] == "ControlType.Window" and window["enabled"], window
    assert window["name"] and window["help"], window
    assert any(node["role"] == "ControlType.Text" and text.casefold() in node["name"].casefold()
               for node in tree[1:]), tree
    if focus:
        focused = [node["name"] for node in tree[1:] if node["focused"]]
        assert len(focused) == 1 and focused[0].startswith(focus), (focus, focused, tree[:8])
    print(window["status"], "UIA descendants", len(tree) - 1)
    return tree


def press(hwnd, key):
    bits = 1 | (u.MapVirtualKeyW(key, 0) << 16)
    if key in (0x28, 0x23):
        bits |= 1 << 24
    post(hwnd, 0x100, key, bits)
    post(hwnd, 0x101, key, bits | 0xc0000000)


def check_control_navigation(hwnd):
    def focused():
        controls = [node for node in read_tree(hwnd)[1:] if node["focused"]]
        assert len(controls) == 1 and controls[0]["name"], controls
        return controls[0]

    previous = focused()
    press(hwnd, 0x76)  # F7
    first = focused()
    assert first != previous, first
    press(hwnd, 9)
    second = focused()
    assert first != second, first
    press(hwnd, 0x1B)
    assert focused() == previous, "Escape did not restore keyboard focus"
    powershell(hwnd, r"""
    $ErrorActionPreference = 'Stop'
    Add-Type -AssemblyName UIAutomationClient
    $app = [Windows.Automation.AutomationElement]::FromHandle([IntPtr]::new(HANDLE_VALUE))
    $condition = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty, "Settings")
    $app.FindFirst([Windows.Automation.TreeScope]::Descendants, $condition).SetFocus()
    """)
    button = focused()
    assert button["role"] == "ControlType.Button" and button["name"] == "Settings", button
    press(hwnd, 13)
    expect_status(hwnd, "Settings. Graphics", "Graphics")
    press(hwnd, 0x1B)
    print("F7, Tab, Escape and UI Automation SetFocus with Enter passed")


def run(exe, root):
    names = ["Morning jacket", "Evening jacket"]
    rows = []
    with ZipFile(Path(__file__).resolve().parents[1] / "assets/freemode.zip") as archive:
        for i, number in enumerate(["000", "014"]):
            model = f"jbib_{number}_u.ydd"
            texture = f"jbib_diff_{number}_a_uni.ytd"
            for filename in (model, texture):
                (root / filename).write_bytes(archive.read("mp_f_freemode_01/" + filename))
            rows.append(dict(gender="female", slot="jbib", index=i, model=model, suffix="u",
                             textures=[texture], labels={"en": names[i]}))
    project = root / "Wardrobe.vcloth"
    project.write_text(json.dumps(dict(addon=True, items=rows)))
    original = project.read_bytes()
    proc = subprocess.Popen([exe, project], env=dict(os.environ, LOCALAPPDATA=str(root), APPDATA=str(root)))
    try:
        deadline = time.monotonic() + 15
        while proc.poll() is None and time.monotonic() < deadline:
            hwnd = next((h for h, title, _ in windows_for_pid(proc.pid) if title.startswith("vClothTool")), None)
            if hwnd:
                break
            time.sleep(.08)
        else:
            raise AssertionError("Studio window unavailable")
        u.ShowWindow(hwnd, 5)
        initial = expect_status(hwnd, names[0])
        assert any(c["name"] == "Search garments" for c in initial[1:]), (
            "Project status arrived before its controls", initial[:5])
        check_controls(hwnd)
        expect_status(hwnd, names[1])
        # Only the active surface should own the status, including modal focus.
        down, f6, tab, f1, enter, end, escape = 0x28, 0x75, 9, 0x70, 13, 0x23, 0x1B
        for key, expected, focus in [
            (f6, "Library. Search", "Search"), (tab, "Previous item", "Previous item"),
            (f1, "Commands. New project", "New project"), (down, "Commands. Open project", "Open project"),
            (down, "Commands. Settings", "Settings"), (enter, "Settings. Graphics", "Graphics"),
            (down, "Texture quality", "Texture quality"), (tab, "Settings. Project", "Project"),
            (end, "Draft autosave, on", "Draft autosave"), (escape, names[1], names[1]),
            (f6, "Library. Search", "Search"), (enter, "Search garments", "Search garments"),
            (ord("E"), "Search garments. e", "Search garments"), (escape, names[1], names[1]),
        ]:
            press(hwnd, key)
            tree = expect_status(hwnd, expected, focus)
            if key == ord("E"):
                search = next(node for node in tree if node["name"] == "Search garments")
                assert not search["readOnly"] and search["value"] == "e", search
        check_control_navigation(hwnd)
        post(hwnd, 0x10, 0)
        assert proc.wait(timeout=15) == 0
        assert project.read_bytes() == original
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()


if __name__ == "__main__":
    if not os.environ.get("VCLOTH_TEST_DESKTOP", "").startswith("vcloth-test-"):
        raise SystemExit("Run through scripts/isolated_desktop.py")
    with tempfile.TemporaryDirectory() as temp:
        run(Path(sys.argv[1]).resolve(strict=True), Path(temp))
