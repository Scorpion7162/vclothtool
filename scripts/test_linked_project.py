"""Verify MCP linked sources and independent archives in the packaged app."""
import json
from pathlib import Path
import shutil
import sys
import tempfile

from mcp_driver import mcp_client

exe, source = map(Path, sys.argv[1:3])

call = mcp_client(exe.resolve(), timeout=90)

with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    folder = root / "assets"
    folder.mkdir()
    model = folder / "jbib_000_u.ydd"
    texture = folder / "jbib_diff_000_a_uni.ytd"
    shutil.copyfile(next(source.glob("*jbib_000_u.ydd")), model)
    shutil.copyfile(next(source.glob("*jbib_diff_000_a_uni.ytd")), texture)
    project = root / "linked.vcloth"
    args = dict(source=str(folder), destination=str(project), gender="female", addon=True, link_assets=True)
    report = call("import_project", **args)
    assert report["link_assets"] and report["count"] == 1, report
    saved = project.read_bytes()
    assert not project.with_suffix(".vcloth.assets").exists()
    call("import_project", reject=True, **args)
    assert saved == project.read_bytes()
    row, = json.loads(saved)["items"]
    assert root / row["model"] == model and root / row["textures"][0] == texture
    shutil.copyfile(next(source.glob("*jbib_diff_000_b_uni.ytd")), texture)
    expected = texture.read_bytes()
    archive = root / "copy.zip"
    call("export_project_zip", project=str(project), destination=str(archive))
    folder.rename(root / "offline")
    call("inspect_project", project=str(project), reject=True)
    restored = call("import_project_zip", source=str(archive), destination=str(root / "restored"))
    portable = Path(restored["project"])
    data = json.loads(portable.read_bytes())
    assert not data.get("link_assets")
    assert (portable.parent / data["items"][0]["textures"][0]).read_bytes() == expected
    call("build_project", project=str(portable), output=str(root / "build"), name="linkedtest")
    print("Linked MCP import, overwrite refusal, changed texture and portable offline rebuild passed")
