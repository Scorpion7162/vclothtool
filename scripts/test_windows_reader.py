"""Check the UIA announcements offered to screen readers on an isolated desktop.

py scripts/isolated_desktop.py scripts/test_windows_reader.py target/debug/vclothtool.exe
Requires the Windows SDK and MSVC used by the Windows build. No speech output.
"""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

from test_windows_accessibility import expect_status
from win32_fixture import post, u, windows_for_pid


# The .NET Framework client used by the other tests lacks IUIAutomation5.
LISTENER = r"""
#include <windows.h>
#include <UIAutomation.h>
#include <wrl.h>
#include <cstdio>
#include <string>
#include <mutex>
#include <condition_variable>
#include <deque>

using namespace Microsoft::WRL;

bool press(HWND window, int key) {
    LPARAM bits = 1 | MapVirtualKeyW(key, MAPVK_VK_TO_VSC) << 16;
    if (key == VK_DOWN || key == VK_END || key == VK_HOME) bits |= 1 << 24;
    return PostMessageW(window, WM_KEYDOWN, key, bits) &&
           PostMessageW(window, WM_KEYUP, key, bits | 0xc0000000);
}

struct Listener : RuntimeClass<RuntimeClassFlags<ClassicCom>, IUIAutomationNotificationEventHandler> {
    std::mutex lock;
    std::condition_variable ready;
    std::deque<std::wstring> messages;

    HRESULT STDMETHODCALLTYPE HandleNotificationEvent(IUIAutomationElement*, NotificationKind,
        NotificationProcessing mode, BSTR text, BSTR activity) override {
        std::lock_guard guard(lock);
        if (mode != NotificationProcessing_MostRecent || !activity || wcscmp(activity, L"GPUI.Focus"))
            messages.emplace_back(L"Unexpected notification processing or activity");
        else
            messages.emplace_back(text ? text : L"");
        ready.notify_one();
        return S_OK;
    }

    bool check(HWND window, int key, const wchar_t* expected) {
        if (!press(window, key)) return false;
        std::unique_lock guard(lock);
        if (!ready.wait_for(guard, std::chrono::seconds(5), [&]{return !messages.empty();})) {
            wprintf(L"Missing notification for %ls\n", expected);
            return false;
        }
        auto message = messages.front();
        messages.pop_front();
        if (message.find(expected) == std::wstring::npos) {
            wprintf(L"Expected %ls, received %ls\n", expected, message.c_str());
            return false;
        }
        wprintf(L"Received %ls\n", expected);
        return true;
    }
};

#define CHECK(call) if (HRESULT hr = (call); FAILED(hr)) { \
    printf("%s failed with HRESULT 0x%08lx\n", #call, hr); return 1; }

int check_caret(HWND window, IUIAutomation5* client, IUIAutomationElement* root) {
    VARIANT type{};
    type.vt = VT_I4;
    type.lVal = UIA_EditControlTypeId;
    ComPtr<IUIAutomationCondition> condition;
    ComPtr<IUIAutomationElement> input;
    ComPtr<IUIAutomationTextPattern2> text;
    CHECK(client->CreatePropertyCondition(UIA_ControlTypePropertyId, type, &condition));
    CHECK(root->FindFirst(TreeScope_Descendants, condition.Get(), &input));
    if (!input) return 1;
    CHECK(input->GetCurrentPatternAs(UIA_TextPattern2Id, IID_PPV_ARGS(&text)));
    if (!text) { puts("Missing TextPattern2"); return 1; }
    ComPtr<IUIAutomationTextRange> origin;
    BOOL active = FALSE;
    CHECK(text->GetCaretRange(&active, &origin));
    if (!active || !origin) { puts("Missing initial caret"); return 1; }
    struct Step { int key; bool active, atStart; };
    // Leave matching commands available for F7 to explore.
    for (auto step : {Step{'S', true, false}, {VK_HOME, true, true},
                      {VK_F7, false, true}, {VK_F7, true, true}}) {
        if (!press(window, step.key)) return 1;
        for (int i = 0;; ++i) {
            ComPtr<IUIAutomationTextRange> caret;
            CHECK(text->GetCaretRange(&active, &caret));
            if (!caret) return 1;
            int cmp = 0;
            CHECK(caret->CompareEndpoints(TextPatternRangeEndpoint_Start, origin.Get(),
                                         TextPatternRangeEndpoint_Start, &cmp));
            if (!!active == step.active && (cmp == 0) == step.atStart) break;
            if (i == 100) {
                printf("Caret mismatch after key %d, active=%d, position=%d\n", step.key, active, cmp);
                return 1;
            }
            Sleep(30);
        }
    }
    puts("TextPattern2 caret moved with typing and Home, suspended and resumed with F7");
    return press(window, VK_ESCAPE) ? 0 : 1;
}

int run(HWND window) {
    ComPtr<IUIAutomation5> client;
    ComPtr<IUIAutomationElement> root;
    CHECK(CoCreateInstance(__uuidof(CUIAutomation8), nullptr, CLSCTX_INPROC_SERVER,
                           IID_PPV_ARGS(&client)));
    CHECK(client->ElementFromHandle(window, &root));
    auto sink = Make<Listener>();
    CHECK(client->AddNotificationEventHandler(root.Get(), TreeScope_Element, nullptr, sink.Get()));
    bool ok = sink->check(window, VK_F1, L"Commands. New project.") &&
              sink->check(window, VK_DOWN, L"Commands. Open project.") &&
              sink->check(window, VK_DOWN, L"Commands. Settings.") &&
              sink->check(window, VK_RETURN, L"Settings. Graphics.") &&
              sink->check(window, VK_DOWN, L"Texture quality") &&
              sink->check(window, VK_TAB, L"Settings. Project.") &&
              sink->check(window, VK_END, L"Draft autosave, on");
    // Repeating End keeps the same selection. The next message must be the
    // restored project context, never a stale or duplicate announcement.
    ok = ok && press(window, VK_END) && sink->check(window, VK_ESCAPE, L"Project setup.");
    ok = ok && sink->check(window, VK_F1, L"Commands. New project.");
    CHECK(client->RemoveNotificationEventHandler(root.Get(), sink.Get()));
    return ok ? check_caret(window, client.Get(), root.Get()) : 1;
}

int wmain(int argc, wchar_t** argv) {
    if (argc != 2) return 1;
    CHECK(CoInitializeEx(nullptr, COINIT_MULTITHREADED));
    int result = run(reinterpret_cast<HWND>(_wcstoui64(argv[1], nullptr, 10)));
    CoUninitialize();
    return result;
}
"""


def build_listener(root):
    source = root / "reader.cpp"
    source.write_text(LISTENER, encoding="ascii")
    compile_command = "cl /nologo /EHsc /std:c++17 reader.cpp user32.lib ole32.lib"
    if not shutil.which("cl"):
        vswhere = Path(os.environ["ProgramFiles(x86)"]) / "Microsoft Visual Studio/Installer/vswhere.exe"
        vs = subprocess.check_output([vswhere, "-latest", "-products", "*", "-requires",
                                      "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
                                      "-property", "installationPath"], text=True).strip()
        tools = Path(vs) / "Common7/Tools/VsDevCmd.bat"
        compile_command = f'call "{tools}" -no_logo -arch=x64 && {compile_command}'
    subprocess.run(compile_command, shell=True, cwd=root, check=True, timeout=60,
                   stdout=sys.stdout, stderr=subprocess.STDOUT)
    return root / "reader.exe"


def run(exe, root):
    listener = build_listener(root)
    project = root / "Announcements.vcloth"
    project.write_text('{"addon":true,"items":[]}', encoding="ascii")
    proc = subprocess.Popen([exe, project], env=dict(os.environ, LOCALAPPDATA=str(root), APPDATA=str(root)))
    try:
        deadline = time.monotonic() + 15
        while proc.poll() is None and time.monotonic() < deadline:
            hwnd = next((h for h, title, _ in windows_for_pid(proc.pid)
                         if title.startswith("vClothTool") and u.IsWindowVisible(h)), None)
            if hwnd:
                break
            time.sleep(.08)
        else:
            raise AssertionError("Studio window unavailable")
        expect_status(hwnd, "Project setup")
        subprocess.run([listener, str(hwnd)], check=True, timeout=50,
                       stdout=sys.stdout, stderr=subprocess.STDOUT)
        post(hwnd, 0x10, 0)
        assert proc.wait(timeout=15) == 0
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()


if __name__ == "__main__":
    if not os.environ.get("VCLOTH_TEST_DESKTOP", "").startswith("vcloth-test-"):
        raise SystemExit("Run through scripts/isolated_desktop.py")
    with tempfile.TemporaryDirectory() as temp:
        run(Path(sys.argv[1]).resolve(strict=True), Path(temp))
