"""Real-asset grzy project-folder MCP regression.

Run: py scripts/test_grzy_folder.py path/to/vcloth.exe
Requires VCLOTH_SAMPLE pointing to the female sample folder (or a sibling slot).
"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

exe = Path(sys.argv[1]).resolve()
sample = Path(os.environ["VCLOTH_SAMPLE"])
models = list(sample.glob("*jbib_000_u.ydd"))
if not models:
    sample = sample.parent / "jbib"
    models = list(sample.glob("*jbib_000_u.ydd"))
model = models[0]
texture = sorted(sample.glob("*jbib_diff_*.ytd"))[0]


def call(method, reject=None, **arguments):
    request = dict(jsonrpc="2.0", id=1, method="tools/call",
                   params=dict(name=method, arguments=arguments))
    run = subprocess.run([str(exe), "--mcp"],
                         input=(json.dumps(request) + "\n").encode(),
                         capture_output=True, check=True, timeout=180,
                         creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    response = json.loads(run.stdout)
    assert "error" not in response and response["id"] == request["id"], response
    result = response["result"]
    if reject is not None:
        assert result.get("isError") is True, result
        assert reject in result["content"][0]["text"], (reject, result)
        return result
    assert not result.get("isError"), result
    return json.loads(result["content"][0]["text"])


def check_assets(project):
    items = json.loads((project / "pack.vcloth").read_bytes())["items"]
    assert items, items
    for item in items:
        assert (project / item["model"]).read_bytes() == model.read_bytes()
        assert len(item["textures"]) == 1, item
        assert (project / item["textures"][0]).read_bytes() == texture.read_bytes()
    return items


with tempfile.TemporaryDirectory(prefix="vcloth-grzy-folder-") as temporary:
    root = Path(temporary)
    source = root / "original"
    assets = source / "project_assets"
    assets.mkdir(parents=True)
    shutil.copyfile(model, assets / "model.ydd")
    shutil.copyfile(texture, assets / "texture.ytd")
    row = dict(TypeName="jbib", SexName="female", Number=7,
               Group="Folder garments", DisplayName="Folder garment",
               FilePath="model.ydd",
               Textures=[dict(FilePath="texture.ytd", Number=7, TxtNumber=0)])
    data = dict(ProjectName="Folder regression", Addons=[dict(Name="Collection", Drawables=[row])])
    autosave = source / "autosave.json"
    autosave.write_text(json.dumps(data), encoding="utf-8")
    inspected = call("inspect_grzy_project", source=str(source))
    assert len(inspected["garments_page"]) == 1, inspected
    assert inspected["garments_page"][0]["name"] == "Folder garment", inspected
    managed = root / "managed"
    call("import_grzy_project", source=str(source), destination=str(managed))
    assert len(check_assets(managed)) == 1
    merged = root / "merged"
    call("merge_projects", project=str(managed / "pack.vcloth"), other=str(source),
         destination=str(merged))
    assert len(check_assets(merged)) == 2
    if "--groups" in sys.argv:
        current=str(merged/"pack.vcloth")
        before=Path(current).read_bytes()
        assert call("list_garment_groups",project=current)["groups"]==[dict(name="Folder garments",count=2)]
        renamed=call("rename_garment_group",project=current,group="folder GARMENTS",new_name="Summer",destination=str(root/"summer"))
        assert renamed["count"]==2
        assert call("list_garment_groups",project=renamed["project"])["groups"]==[dict(name="Summer",count=2)]
        cleared=call("rename_garment_group",project=renamed["project"],group="Summer",new_name="",destination=str(root/"cleared"))
        assert cleared["count"]==2 and not call("list_garment_groups",project=cleared["project"])["groups"]
        assert len(check_assets(root/"cleared"))==2
        assert Path(current).read_bytes()==before
        print("MCP group counts, rename, clear and original preservation passed")
    if "--desktop" in sys.argv:
        subprocess.run([sys.executable, str(Path(__file__).with_name("test_windows_dialog.py")),
                        str(exe), "--grzy-folder", str(source)]+(["--groups"] if "--groups" in sys.argv else []), check=True)
    manual = autosave
    manual.write_text(json.dumps(data), encoding="utf-8")
    explicit = root / "explicit"
    call("import_grzy_project", source=str(manual), root=str(source), destination=str(explicit))
    assert len(check_assets(explicit)) == 1
    (root / "build").mkdir()
    external = source / "autosave.external.json"
    external.write_text(json.dumps(dict(data, IsExternalProject=True)), encoding="utf-8")
    assert call("inspect_grzy_project", source=str(external))["external"] is True
    assert inspected["external"] is False
    linked = root / "linked.vcloth"
    options = dict(source=str(external), root=str(assets), destination=str(linked))
    call("import_grzy_project", reject="Expected boolean link_assets", **options, link_assets="yes")
    assert not linked.exists()
    result = call("import_grzy_project", **options, link_assets=True)
    saved = json.loads(linked.read_bytes())
    assert result["link_assets"] and saved["link_assets"]
    item = saved["items"][0]
    assert (root / item["model"]).samefile(assets / "model.ydd")
    assert (root / item["textures"][0]).samefile(assets / "texture.ytd")
    original = linked.read_bytes()
    call("import_grzy_project", reject=f"Already exists: {linked}", **options, link_assets=True)
    assert linked.read_bytes() == original
    snapshot = root / "linked-snapshot"
    draft = Path(str(linked) + ".draft")
    draft.write_bytes(b"unsaved edits")
    result = call("snapshot_project", project=str(linked), destination=str(snapshot))
    assert result["count"] == 1 and Path(result["project"]) == snapshot / "pack.vcloth"
    assert not json.loads(Path(result["project"]).read_bytes()).get("link_assets")
    call("snapshot_project", reject="Destination already exists", project=str(linked), destination=str(snapshot))
    assert draft.read_bytes() == b"unsaved edits" and linked.read_bytes() == original
    call("build_project", project=str(linked), output=str(root / "build"), name="linkedpack")
    assert call("verify_resource", source=str(root / "build/linkedpack"))["valid"]
    copy = root / "independent"
    call("import_grzy_project", source=str(external), root=str(assets), destination=str(copy))
    assert not json.loads((copy / "pack.vcloth").read_bytes()).get("link_assets")
    print("External project links, collision rejection and independent copy passed")
    # Two suppliers use the same model and texture filenames. Preserve each pair
    # by its directory when the common parent moves.
    suppliers = root / "suppliers"
    rows = []
    for index, name in enumerate(("north", "south")):
        group = suppliers / name
        group.mkdir(parents=True)
        shutil.copyfile(model, group / "model.ydd")
        dictionary = next(sample.glob(f"*jbib_diff_000_{'ab'[index]}_uni.ytd"))
        shutil.copyfile(dictionary, group / "texture.ytd")
        rows.append(dict(row, Number=index, FilePath=f"{name}/model.ydd",
                         Textures=[dict(FilePath=f"{name}/texture.ytd",
                                        Number=index, TxtNumber=0)]))
    catalog = suppliers / "external.json"
    catalog.write_text(json.dumps(dict(ProjectName="Suppliers", IsExternalProject=True,
                                       Addons=[dict(Name="Pair", Drawables=rows)])))
    pair = root / "pair.vcloth"
    call("import_grzy_project", source=str(catalog), root=str(suppliers),
         destination=str(pair), link_assets=True)
    manifest = pair.read_bytes()
    moved = suppliers.rename(root / "new-suppliers")
    repaired = root / "recovered"
    repair = dict(project=str(pair), source=str(moved), destination=str(repaired))
    second = moved / "south/texture.ytd"
    second.rename(moved / "south/other.ytd")
    call("repair_project", reject=f"Choose the moved folder containing {second.relative_to(moved)}", **repair)
    assert not repaired.exists() and pair.read_bytes() == manifest
    (moved / "south/other.ytd").rename(second)
    result = call("repair_project", **repair)
    assert result["relinked"] == 4 and pair.read_bytes() == manifest
    saved_pair = json.loads(Path(result["project"]).read_bytes())
    assert not saved_pair.get("link_assets")
    for garment, name in zip(saved_pair["items"], ("north", "south"), strict=True):
        assert (repaired / garment["textures"][0]).read_bytes() == (moved / name / "texture.ytd").read_bytes()
    moved.rename(root / "moved-again")
    call("build_project", project=result["project"], output=str(root / "build"), name="recoveredpack")
    assert call("verify_resource", source=str(root / "build/recoveredpack"))["valid"]
    print("Linked recovery preserved duplicate filenames and rejected an incomplete hierarchy")
    ambiguous = "Two grzy saves found"
    call("inspect_grzy_project", reject=ambiguous, source=str(source))
    denied = root / "denied"
    call("import_grzy_project", reject=ambiguous, source=str(source), destination=str(denied))
    assert not denied.exists(), denied
    denied_merge = root / "denied-merge"
    call("merge_projects", reject=ambiguous, project=str(managed / "pack.vcloth"),
         other=str(source), destination=str(denied_merge))
    assert not denied_merge.exists(), denied_merge
    source.rename(root / "original-moved")
    check_assets(copy)
    check_assets(snapshot)
    failed = root / "missing-snapshot"
    call("snapshot_project", reject="Missing managed file", project=str(linked), destination=str(failed))
    assert not failed.exists()
    for name, project in (("folderimport", managed), ("foldermerge", merged),
                          ("manualimport", explicit), ("externalcopy", copy),
                          ("snapshotpack", snapshot)):
        call("build_project", project=str(project / "pack.vcloth"), output=str(root / "build"), name=name)
        built = root / "build" / name
        assert (built / "fxmanifest.lua").is_file(), built
        report = call("verify_resource", source=str(built))
        assert report["valid"] and not report["errors"], report
    print("Verified grzy folder inspection, import, merge, manual JSON root, ambiguity rejection, and offline managed builds")
