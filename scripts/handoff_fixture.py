"""Create a shared project from two linked garments for test_native_viewport."""
import json
from pathlib import Path
import shutil
import tempfile

if __package__:
    from .mcp_driver import mcp_client
    from .test_bc7 import digest, preview, validate
else:
    from mcp_driver import mcp_client
    from test_bc7 import digest, preview, validate


def look(project):
    return project.with_name(project.name + ".outfits") / "Weekend.voutfit"


def inspect(call, project):
    validate(call, project)
    rows = json.loads(project.read_bytes())["items"]
    assert len(rows) == 2 and {row["gender"] for row in rows} == {"female", "male"}
    assets, images = [], []
    for index, row in enumerate(rows):
        for name in [row["model"], *row["textures"]]:
            path = (project.parent / name).resolve(strict=True)
            assert path.is_relative_to(project.parent.resolve()), path
            assets.append(digest(path))
        variations = [preview(call, project, i, item=index) for i in range(len(row["textures"]))]
        assert variations and len(set(variations)) == len(variations)
        images.extend(variations)
    outfit = call("preview_outfit", project=project, outfit=look(project), size=256, transparent=True)
    assert outfit.startswith(b"\x89PNG")
    return assets, images, outfit


def transfer(exe, folders, root, env, cwd, sender_exe=None):
    archive = root / "Vêtements 服装.zip"
    env = env.copy()
    env.pop("VCLOTH_PROFILE", None)
    with tempfile.TemporaryDirectory() as temp:
        sender = Path(temp)
        profile = dict(env)
        for key in ("LOCALAPPDATA", "APPDATA", "USERPROFILE", "HOME", "TEMP", "TMP"):
            (sender / key).mkdir()
            profile[key] = str(sender / key)
        sender_app = shutil.copyfile(sender_exe or exe, sender / "vClothTool.exe")
        call = mcp_client(sender_app, timeout=120, env=profile, cwd=sender)
        source = sender / "linked"
        source.mkdir()
        for folder in folders:
            for asset in folder.iterdir():
                if asset.suffix.lower() in (".ydd", ".ytd"):
                    assert not (source / asset.name).exists()
                    shutil.copyfile(asset, source / asset.name)
        project = sender / "sender.vcloth"
        imported = call("import_project", source=source, destination=project,
                        gender="female", addon=True, link_assets=True)
        assert imported["link_assets"] and imported["count"] == 2
        look(project).parent.mkdir(exist_ok=True)
        call("save_outfit", project=project, destination=look(project), item=1,
             texture=1, camera=[0.55, -0.15, 0.85], pan=[0.04, 0.01])
        # The original 0.1.1 renderer cannot decode BC7. For that exact sender
        # compare both sets of pixels with the recipient's decoder. The old
        # binary still owns project creation, the saved look and ZIP export.
        reader = call
        if digest(sender_app).hex() == "2c08f3b20d71686e9beebd7e9b9936e79dff706c7e9b4af87264aec36fa0d914":
            report = call("check_project", project=project, refresh=True)
            failures = sum("Unsupported texture format" in f["detail"] for f in report["findings"])
            print(f"0.1.1 sender reported {failures} unsupported textures. Comparing with recipient decoder.")
            reader = mcp_client(exe, timeout=120, env=profile, cwd=sender)
        original = inspect(reader, project)
        assert sorted(original[0]) == sorted(digest(p) for p in source.iterdir())
        call("export_project_zip", project=project, destination=archive)

    # The sender, linked files and profile have gone. Import with the recipient's
    # standalone executable and remove the disposable ZIP before reopening.
    assert not sender.exists()
    call = mcp_client(exe, timeout=120, env=env, cwd=cwd)
    restored = call("import_project_zip", source=archive, destination=root / "Received 服装")
    project = Path(restored["project"])
    assert project.resolve(strict=True).is_relative_to((root / "Received 服装").resolve())
    assert restored["count"] == 2 and not json.loads(project.read_bytes()).get("link_assets")
    archive.unlink()
    assert original == inspect(call, project), "Assets, texture previews or saved look changed"
    call("build_project", project=project, output=root, name="weekend")
    resource = root / "weekend"
    assert call("verify_resource", source=resource)["valid"]
    rebuilt = [digest(p) for p in resource.rglob("*") if p.suffix.lower() in (".ydd", ".ytd")]
    assert sorted(rebuilt) == sorted(original[0])
    print(f"Offline handoff passed for two garments, {len(original[1])} variations, outfit and build")
    return project
