"""Packaged MCP regression for grzy reserved drawable rows.

Run: py scripts/test_grzy_reservations.py path/to/vcloth.exe
Requires VCLOTH_SAMPLE pointing to the female sample folder (or a sibling slot).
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
    models = list((sample.parent / "jbib").glob("*jbib_000_u.ydd"))
model = models[0]

call = mcp_client(exe, timeout=180, capture_stderr=True)

with tempfile.TemporaryDirectory() as temporary:
    root = Path(temporary)
    assets = root / "assets"
    assets.mkdir()
    shutil.copyfile(model, assets / "model.ydd")
    missing = root / "outside-missing"
    common = dict(TypeName="jbib", SexName="female", Textures=[])
    rows = [
        dict(common, Number=7, IsReserved=True,
             DisplayName="Future uniform", Name="Old name", IgnoreWarnings=True,
             Tags=[" Uniform ", "uniform", "high-heels:2"],
             FilePath=str(missing / "explicit.ydd")),
        dict(common, Number=8, FilePath="model.ydd", Tags=["Template"]),
        dict(common, Number=9, FilePath=str(missing / "reservedDrawable.ydd"),
             Name="Future coat", Tags=["Winter"]),
    ]
    source = root / "grzy.json"
    data = dict(ProjectName="Reservations", Groups=[],
                Addons=[dict(Name="Reserved collection", Drawables=rows)])
    source.write_text(json.dumps(data), encoding="utf-8")
    managed = root / "managed"
    result = call("import_grzy_project", source=str(source), root=str(assets),
                  destination=str(managed))
    assert result["count"] == 3, result
    project = managed / "pack.vcloth"
    saved = json.loads(project.read_bytes())["items"]
    assert [row["index"] for row in saved] == [7, 8, 9], saved
    assert [row.get("reserved_drawable", False) for row in saved] == [True, False, True], saved
    assert all(row["source_group"] == "Reserved collection" for row in saved), saved
    assert saved[0].get("labels")=={"en":"Future uniform"},saved[0]
    assert saved[0]["tags"]==["Uniform","grzy high-heels:2"] and saved[0]["hide_texture_advice"]
    assert saved[1]["tags"]==["Template"]
    assert saved[2]["labels"]=={"en":"Future coat"} and saved[2]["tags"]==["Winter"]
    assert not saved[2].get("hide_texture_advice", False)
    for index, row in enumerate(saved):
        path = (managed / row["model"]).resolve()
        assert path.is_relative_to(managed.resolve()) and path.is_file(), row
        content = path.read_bytes()
        if index == 1:
            assert content == model.read_bytes(), path
        else:
            assert content and content != model.read_bytes(), path
            assert not row["textures"], row
    assert not missing.exists()
    # Remove every source asset so building must use the managed files.
    assets.rename(root / "offline")
    archive = root / "reserved.zip"
    call("export_project_zip", project=str(project), destination=str(archive))
    restored = root / "restored"
    call("import_project_zip", source=str(archive), destination=str(restored))
    reopened, = restored.glob("*.vcloth")
    roundtrip = json.loads(reopened.read_bytes())["items"]
    assert len(roundtrip) == len(saved)
    for before, after in zip(saved, roundtrip):
        for key in ("index", "source_group", "tags", "labels", "hide_texture_advice", "reserved_drawable"):
            assert before.get(key) == after.get(key), (key, before, after)
    call("build_project", project=str(reopened), name="reserved", output=str(root))
    assert (root / "reserved" / "fxmanifest.lua").is_file()
    for number, row in enumerate(saved):
        packed = root / "reserved" / "stream" / f"mp_f_freemode_01_reserved^jbib_{number:03}_u.ydd"
        assert packed.read_bytes() == (managed / row["model"]).read_bytes()

    assets.mkdir()
    shutil.copyfile(model, assets / "model.ydd")
    rows[1]["IsEncrypted"] = True
    source.write_text(json.dumps(data), encoding="utf-8")
    denied = root / "denied"
    call("import_grzy_project", reject="encrypted grzy garments cannot be imported", source=str(source),
         root=str(assets), destination=str(denied))
    assert not denied.exists()
    print("grzy reservations preserved IDs, labels, tags and warning settings through ZIP, built offline and rejected encrypted rows")
