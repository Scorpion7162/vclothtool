"""Real-asset grzy project ZIP MCP regression.

Run: py scripts/test_grzy_zip.py path/to/vcloth.exe
Requires VCLOTH_SAMPLE pointing to the female sample folder (or a sibling slot).
"""
import json
import os
from pathlib import Path
import zipfile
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


def check_assets(project):
    items = json.loads(next(project.glob("*.vcloth")).read_bytes())["items"]
    for item in items:
        assert item["source_group"] == "Folder garments", item
        assert item["labels"]["en"] == "Folder garment", item
        assert (project / item["model"]).read_bytes() == model.read_bytes()
        assert len(item["textures"]) == 1, item
        assert (project / item["textures"][0]).read_bytes() == texture.read_bytes()
    return items


def archive(path, data, *, missing=False, ambiguous=False, traversal=False):
    with zipfile.ZipFile(path, "w") as zipped:
        prefix = "nested/saved-project/"
        zipped.writestr(prefix + "autosave.json", json.dumps(data))
        if ambiguous:
            zipped.writestr(prefix + "autosave.external.json", json.dumps(data))
        zipped.write(model, prefix + "project_assets/model.ydd")
        if not missing:
            zipped.write(texture, prefix + "project_assets/texture.ytd")
        if traversal:
            zipped.writestr("../escaped.txt", "must not escape")


with tempfile.TemporaryDirectory(prefix="vcloth-grzy-zip-") as temporary:
    # Keep the traversal target inside this run's private temporary directory.
    root = Path(temporary) / "workspace"
    root.mkdir()
    row = dict(TypeName="jbib", SexName="female", Number=7,
               Group="Folder garments", DisplayName="Folder garment",
               FilePath="model.ydd",
               Textures=[dict(FilePath="texture.ytd", Number=7, TxtNumber=0)])
    data = dict(ProjectName="ZIP regression", Addons=[dict(Name="Collection", Drawables=[row])])
    source = root / "original.zip"
    archive(source, data)
    managed = root / "managed"
    imported = call("import_project_zip", source=str(source), destination=str(managed))["project"]
    assert len(check_assets(managed)) == 1
    merged = root / "merged"
    call("merge_projects", project=imported, other=str(source),
         destination=str(merged))
    assert len(check_assets(merged)) == 2
    if "--desktop" in sys.argv:
        subprocess.run([sys.executable, str(Path(__file__).with_name("test_windows_dialog.py")),
                        str(exe), "--grzy-zip", str(source)], check=True)
    for label, options, reason in (
        ("ambiguous", dict(ambiguous=True), "Multiple project saves in ZIP"),
        ("missing", dict(missing=True), f"Missing asset: {Path('project_assets/texture.ytd')}"),
        ("traversal", dict(traversal=True), "Unsafe ZIP path ../escaped.txt"),
    ):
        bad = root / (label + ".zip")
        archive(bad, data, **options)
        denied = root / (label + "-import")
        call("import_project_zip", reject=reason, source=str(bad), destination=str(denied))
        assert not denied.exists(), denied
        assert not (root.parent / "escaped.txt").exists()
        denied_merge = root / (label + "-merge")
        call("merge_projects", reject=reason, project=imported,
             other=str(bad), destination=str(denied_merge))
        assert not denied_merge.exists(), denied_merge
        assert not (root.parent / "escaped.txt").exists()
    source.unlink()
    (root / "build").mkdir(exist_ok=True)
    for name, project in (("zipimport", managed), ("zipmerge", merged)):
        call("build_project", project=str(next(project.glob("*.vcloth"))), output=str(root / "build"), name=name)
        built = root / "build" / name
        assert (built / "fxmanifest.lua").is_file(), built
        report = call("verify_resource", source=str(built))
        assert report["valid"] and not report["errors"], report
    print("Verified nested grzy ZIP import, merge, names, groups, rejection, and offline builds")
