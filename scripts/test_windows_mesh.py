"""Inspect a bundled jacket with only the keyboard in Studio and Quick Look."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
from zipfile import ZipFile

from test_windows_accessibility import expect_status, press
from win32_fixture import post, u, windows_for_pid


def inspect(exe, source, initial, restored):
    env = dict(os.environ, LOCALAPPDATA=str(source.parent), APPDATA=str(source.parent))
    proc = subprocess.Popen([exe, source], env=env)
    try:
        deadline = time.monotonic() + 16
        while time.monotonic() < deadline and proc.poll() is None:
            hwnd = next((h for h, name, _ in windows_for_pid(proc.pid)
                         if name.startswith("vClothTool")), None)
            if hwnd:
                break
            time.sleep(.1)
        else:
            raise RuntimeError(f"No preview window for {source.name}")
        u.ShowWindow(hwnd, 5)
        expect_status(hwnd, initial)
        time.sleep(.8)  # Allow the asynchronous model preview to render.
        press(hwnd, ord("M"))
        expect_status(hwnd, "Mesh target")
        press(hwnd, 0x27)  # Right
        press(hwnd, 0x24)  # Home
        press(hwnd, 13)
        status = expect_status(hwnd, "Mesh target")[0]["status"]
        if "triangle" not in status:
            # The centre of a fitted jacket can fall in its neckline.
            for _ in range(34):
                press(hwnd, 0x28)
            press(hwnd, 13)
        status = expect_status(hwnd, "triangle")[0]["status"]
        assert "Mesh target" in status and "UV" in status, status
        press(hwnd, 0x1B)
        status = expect_status(hwnd, restored)[0]["status"]
        assert "Mesh target" not in status, status
        post(hwnd, 0x10, 0)
        assert proc.wait(timeout=15) == 0
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()


def main():
    if not os.environ.get("VCLOTH_TEST_DESKTOP", "").startswith("vcloth-test-"):
        raise SystemExit("Run through scripts/isolated_desktop.py")
    exe = Path(sys.argv[1]).resolve(strict=True)
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        model = "jbib_000_u.ydd"
        texture = "jbib_diff_000_a_uni.ytd"
        with ZipFile(Path(__file__).resolve().parents[1] / "assets/freemode.zip") as archive:
            for name in (model, texture):
                (root / name).write_bytes(archive.read("mp_f_freemode_01/" + name))
        project = root / "mesh.vcloth"
        item = dict(gender="female", slot="jbib", index=0, suffix="u", model=model,
                    textures=[texture], labels={"en": "Jacket"})
        project.write_text(json.dumps(dict(addon=True, items=[item])), encoding="utf8")
        original = {p: p.read_bytes() for p in (root / model, root / texture, project)}
        for case in [(project, "Jacket", "Jacket"), (root / model, "Quick preview", "jbib")]:
            inspect(exe, *case)
            for path, data in original.items():
                assert path.read_bytes() == data, path


if __name__ == "__main__":
    main()
