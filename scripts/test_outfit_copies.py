"""Verify project outfit portability through the packaged MCP server."""
import base64
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import zipfile

from PIL import Image


def call(tool, reject=False, **args):
    request = dict(jsonrpc="2.0", id=1, method="tools/call",
                   params=dict(name=tool, arguments={k: str(v) if isinstance(v, Path) else v
                                                     for k, v in args.items()}))
    raw = subprocess.check_output(
        [sys.argv[1], "--mcp"], input=(json.dumps(request) + "\n").encode(),
        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0), timeout=90)
    reply = json.loads(raw)
    assert "error" not in reply, (tool, str(reply)[:400])
    result = reply["result"]
    if reject:
        assert result.get("isError"), (tool,str(result)[:400])
        return
    assert not result.get("isError"), (tool, str(result)[:400])
    entry, = result["content"]
    if entry["type"] == "image":
        assert entry["mimeType"] == "image/png"
        return base64.b64decode(entry["data"], validate=True)
    return json.loads(entry["text"])


def look(project):
    return project.with_name(project.name + ".outfits") / "Look.voutfit"


def preview(project):
    png = call("preview_outfit", project=project, outfit=look(project),
               size=256, transparent=True)
    with Image.open(io.BytesIO(png)) as image:
        assert image.size == (256, 256) and image.getchannel("A").getbbox(), project
        return image.convert("RGBA").tobytes()


with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    sample = Path(os.environ["VCLOTH_SAMPLE"])
    source = root / "source"
    source.mkdir()
    for pattern in ("*jbib_000_u.ydd", "*jbib_diff_000_a_uni.ytd"):
        asset = next(sample.glob(pattern))
        shutil.copyfile(asset, source / asset.name)
    project = Path(call("import_project", source=source, destination=root / "original",
                        gender="female", addon=True)["project"])
    assert project == root / "original" / "pack.vcloth"
    look(project).parent.mkdir(exist_ok=True)
    call("save_outfit", project=project, destination=look(project), item=0, texture=0,
         camera=[0.55, -0.15, 0.85], pan=[0.04, 0.01])
    original = look(project).read_bytes()
    pixels = preview(project)
    snapshot = Path(call("snapshot_project", project=project, destination=root / "snapshot")["project"])
    archive = root / "portable.zip"
    call("export_project_zip", project=project, destination=archive)
    assert look(project).read_bytes() == original
    with zipfile.ZipFile(archive) as bundle:
        entry, = [name for name in bundle.namelist() if name.endswith(".vcloth.outfits/Look.voutfit")]
        assert bundle.read(entry) == original
    for tool, options in [("export_project_zip", dict(items=[0])),
                          ("export_resource_zip", dict(name="uniform"))]:
        output=root/f"{tool}.zip"
        call(tool, project=project, destination=output, **options)
        with zipfile.ZipFile(output) as bundle:
            assert all(".outfits/" not in name and not name.endswith(".voutfit")
                       for name in bundle.namelist())
    for index,leaf in enumerate(["Bad.voutfit","Nested/Look.voutfit","other.txt"]):
        corrupted=root/f"bad-{index}.zip"
        shutil.copyfile(archive,corrupted)
        with zipfile.ZipFile(corrupted,"a") as bundle:
            bundle.writestr("project.vcloth.outfits/"+leaf,b"invalid")
        target=root/f"rejected-{index}"
        call("import_project_zip",reject=True,source=corrupted,destination=target)
        assert not target.exists()
    print("Marked and game archives excluded looks. Invalid outfit entries left no partial project.")
    source.rename(root / "source-offline")
    project.parent.rename(root / "original-offline")
    assert look(snapshot).read_bytes() == original and preview(snapshot) == pixels
    snapshot.parent.rename(root / "snapshot-offline")
    restored = Path(call("import_project_zip", source=archive, destination=root / "restored")["project"])
    archive.rename(root / "archive-offline.zip")
    assert look(restored).read_bytes() == original and preview(restored) == pixels
    print("Snapshot and ZIP retained the exact project look and rendered identical offline pixels")
