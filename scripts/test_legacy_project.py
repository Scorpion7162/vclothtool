"""Open a managed 0.1.1 project directly in a later Windows release.

py scripts/test_legacy_project.py dist/vClothTool.exe
Requires Pillow and the two extracted Rencloth fixture directories.
"""
import argparse
import io
import json
import os
from pathlib import Path
import shutil
import tempfile

from PIL import Image

if __package__:
    from .handoff_fixture import inspect, look
    from .mcp_driver import mcp_client
    from .test_bc7 import digest, inventory
else:
    from handoff_fixture import inspect, look
    from mcp_driver import mcp_client
    from test_bc7 import digest, inventory


ROOT = Path(__file__).resolve().parents[1]


def isolated_client(exe, folder):
    folder.mkdir()
    app = shutil.copyfile(exe, folder / "vClothTool.exe")
    assert digest(app) == digest(exe)
    print(exe.name, "SHA256", digest(app).hex(), flush=True)
    windows = Path(os.environ["SystemRoot"])
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith("VCLOTH")}
    env["PATH"] = os.pathsep.join(map(str, [windows / "System32", windows]))
    for key in ("HOME", "USERPROFILE", "LOCALAPPDATA", "APPDATA", "TEMP", "TMP"):
        (folder / key).mkdir()
        env[key] = str(folder / key)
    return mcp_client(app, timeout=120, env=env, cwd=folder)


def exercise(args, root):
    folder = root / "Vêtements 服装"
    with tempfile.TemporaryDirectory(dir=root) as temp:
        legacy = Path(temp)
        old = isolated_client(args.legacy, legacy / "original profile")
        source = legacy / "source"
        source.mkdir()
        for fixture in (args.female, args.male):
            for path in fixture.iterdir():
                if path.suffix.lower() in (".ydd", ".ytd"):
                    assert not (source / path.name).exists()
                    shutil.copyfile(path, source / path.name)
        expected = sorted(inventory(source).values())
        assert len(expected) == 18, "Expected two models and 16 textures"
        result = old("import_project", source=source, destination=folder,
                     gender="female", addon=True, link_assets=False)
        project = Path(result["project"]).resolve(strict=True)
        assert project.parent == folder and result["count"] == 2
        saved = json.loads(project.read_bytes())
        assert not saved.get("link_assets")
        assert {row["gender"]: len(row["textures"]) for row in saved["items"]} == {
            "female": 12, "male": 4}
        look(project).parent.mkdir(exist_ok=True)
        old("save_outfit", project=project, destination=look(project), item=1,
            texture=1, camera=[0.55, -0.15, 0.85], pan=[0.04, 0.01])
        assert look(project).stat().st_size > 0
        original = inventory(folder)
        print("Legacy managed project and named outfit saved", flush=True)

    assert not legacy.exists()
    current = isolated_client(args.exe, root / "new profile")
    assets, previews, outfit = inspect(current, project)
    assert sorted(assets) == expected and len(previews) == 16
    with Image.open(io.BytesIO(outfit)) as image:
        assert image.size == (256, 256) and image.getchannel("A").getbbox()
    assert inventory(folder) == original, "Reopening changed the legacy project"
    print("Direct offline reopen, 16 texture previews and saved outfit passed", flush=True)
    current("build_project", project=project, output=root, name="legacytest")
    resource = root / "legacytest"
    assert current("verify_resource", source=resource)["valid"]
    rebuilt = [digest(p) for p in resource.rglob("*") if p.suffix.lower() in (".ydd", ".ytd")]
    assert sorted(rebuilt) == expected, "Rebuilt model or texture bytes changed"
    assert inventory(folder) == original, "Build changed the legacy project"
    print("Rebuilt all 18 assets byte for byte. Original project and outfit unchanged.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("--legacy", type=Path,
                        default=ROOT / "dist/studio/vclothtool-v0.1.1-windows-x64.exe")
    parser.add_argument("--female", type=Path, default=ROOT / "target/rencloth")
    parser.add_argument("--male", type=Path, default=ROOT / "target/rencloth2")
    with tempfile.TemporaryDirectory() as directory:
        exercise(parser.parse_args(), Path(directory).resolve())
