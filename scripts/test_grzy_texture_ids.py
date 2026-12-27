"""Packaged MCP regression for grzy TxtNumber texture IDs.

Run: py scripts/test_grzy_texture_ids.py path/to/vcloth.exe
Requires VCLOTH_SAMPLE pointing to the female sample folder (or a sibling slot) with two distinct YTDs.
"""
import json
import os
from pathlib import Path
import shutil
import sys
import tempfile

from mcp_driver import mcp_client

exe = Path(sys.argv[1]).resolve()
sample = Path(os.environ["VCLOTH_SAMPLE"])
models = list(sample.glob("*jbib_000_u.ydd"))
if not models:
    sample = sample.parent / "jbib"
    models = list(sample.glob("*jbib_000_u.ydd"))
model = models[0]
textures = sorted(sample.glob("*jbib_diff_*.ytd"))
texture_a = textures[0]
bytes_a = texture_a.read_bytes()
texture_c = next((path for path in textures[1:] if path.read_bytes() != bytes_a), None)
assert texture_c is not None, "Need two byte-distinct jbib YTDs in VCLOTH_SAMPLE"

call = mcp_client(exe, timeout=180, capture_stderr=True)

with tempfile.TemporaryDirectory() as temporary:
    root = Path(temporary)
    assets = root / "assets"
    assets.mkdir()
    for source, name in [(model, "model.ydd"), (texture_a, "slot_a.ytd"),
                         (texture_c, "slot_c.ytd")]:
        shutil.copyfile(source, assets / name)
    row = dict(TypeName="jbib", SexName="female", Number=7, FilePath="model.ydd",
               Textures=[dict(FilePath="slot_c.ytd", Number=7, TxtNumber=2),
                         dict(FilePath="slot_a.ytd", Number=7, TxtNumber=0)])
    data = dict(ProjectName="Texture IDs", Groups=[],
                Addons=[dict(Name="Texture collection", Drawables=[row])])
    source = root / "grzy.json"
    source.write_text(json.dumps(data), encoding="utf-8")
    managed = root / "managed"
    call("import_grzy_project", source=str(source), root=str(assets),
         destination=str(managed))
    project = managed / "pack.vcloth"
    saved = json.loads(project.read_bytes())["items"]
    assert len(saved) == 1, saved
    item = saved[0]
    assert item["index"] == 7 and item["reserved_textures"] == [1], item
    assert len(item["textures"]) == 3, item
    paths = [(managed / name).resolve() for name in item["textures"]]
    assert all(path.is_relative_to(managed.resolve()) and path.is_file() for path in paths)
    assert "slot_a" in paths[0].stem and "slot_c" in paths[2].stem, paths
    assert paths[0].read_bytes() == bytes_a
    assert paths[2].read_bytes() == texture_c.read_bytes()
    blank = paths[1].read_bytes()
    assert blank and blank != paths[0].read_bytes() and blank != paths[2].read_bytes()
    assets.rename(root / "offline")
    call("build_project", project=str(project), name="textureids", output=str(root))
    stream = root / "textureids" / "stream"
    for label, path in zip("abc", paths):
        packed = stream / f"mp_f_freemode_01_textureids^jbib_diff_000_{label}_uni.ytd"
        assert packed.read_bytes() == path.read_bytes(), packed

    row["Textures"][1]["TxtNumber"] = 2
    source.write_text(json.dumps(data), encoding="utf-8")
    denied = root / "denied"
    call("import_grzy_project", reject="Duplicate or unordered texture IDs", source=str(source),
         root=str(root / "offline"), destination=str(denied))
    assert not denied.exists()
    print("grzy TxtNumber orders managed textures, reserves gaps, exports IDs, and rejects duplicates atomically")
