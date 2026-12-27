"""Real-asset backup recovery regression.

Run: py scripts/test_grzy_backups.py path/to/vcloth.exe
Requires VCLOTH_SAMPLE pointing to the female sample folder (or a sibling slot).
"""
import json
import os
from pathlib import Path
import shutil
import subprocess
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
texture = sorted(sample.glob("*jbib_diff_*.ytd"))[0]

call = mcp_client(exe, timeout=180, capture_stderr=True)

with tempfile.TemporaryDirectory(prefix="vcloth-grzy-backups-") as temporary:
    root = Path(temporary)
    source = root / "original"
    assets = source / "project_assets"
    assets.mkdir(parents=True)
    shutil.copyfile(model, assets / "model.ydd")
    shutil.copyfile(texture, assets / "texture.ytd")
    backups = source / "save-backups"
    backups.mkdir()
    row = dict(TypeName="jbib", SexName="female", Number=7,
               Group="Recovered garments", DisplayName="Recovered garment",
               FilePath="model.ydd",
               Textures=[dict(FilePath="texture.ytd", Number=7, TxtNumber=0)])
    data = dict(ProjectName="Backup regression", Addons=[dict(Name="Collection", Drawables=[row])])
    (source / "autosave.json").write_text('{"damaged":', encoding="utf-8")
    valid = backups / "autosave.20261219-120000-000.json"
    malformed = backups / "autosave.20261219-130000-000.json"
    external = backups / "autosave.external.20261219-140000-000.json"
    valid.write_text(json.dumps(data), encoding="utf-8")
    malformed.write_text('{"broken":', encoding="utf-8")
    row["Group"]="External garments"
    external.write_text(json.dumps(data), encoding="utf-8")
    originals = {p.relative_to(source): p.read_bytes() for p in source.rglob("*") if p.is_file()}
    listing = call("list_grzy_backups", source=str(source))["backups"]
    assert [Path(entry["path"]).resolve() for entry in listing] == [p.resolve() for p in (external, malformed, valid)], listing
    assert [entry["external"] for entry in listing] == [True, False, False], listing
    denied = root / "denied"
    call("import_grzy_project", reject="Invalid grzyClothTool save: EOF while parsing",
         source=str(malformed), root=str(source), destination=str(denied))
    assert not denied.exists(), denied
    if "--desktop" in sys.argv:
        subprocess.run([sys.executable,str(Path(__file__).with_name("test_windows_dialog.py")),
                        str(exe),"--grzy-folder",str(source),"--recover-grzy"],check=True)
    projects = []
    for name, backup, group in (("recovered", valid, "Recovered garments"),
                                ("external", external, "External garments")):
        project = root / name
        call("import_grzy_project", source=str(backup), root=str(assets if backup == external else source), destination=str(project))
        items = json.loads((project / "pack.vcloth").read_bytes())["items"]
        assert len(items) == 1, items
        assert items[0]["source_group"] == group, items
        assert (project / items[0]["model"]).read_bytes() == model.read_bytes()
        assert len(items[0]["textures"]) == 1, items
        assert (project / items[0]["textures"][0]).read_bytes() == texture.read_bytes()
        projects.append((name, project))
    assert {p.relative_to(source): p.read_bytes() for p in source.rglob("*") if p.is_file()} == originals
    source.rename(root / "original-moved")
    (root / "build").mkdir()
    for name, project in projects:
        call("build_project", project=str(project / "pack.vcloth"), output=str(root / "build"), name=name)
        built = root / "build" / name
        assert (built / "fxmanifest.lua").is_file(), built
        report = call("verify_resource", source=str(built))
        assert report["valid"] and not report["errors"], report
    print("Verified backup ordering, external classification, explicit recovery, malformed rejection, original preservation, and offline builds")
