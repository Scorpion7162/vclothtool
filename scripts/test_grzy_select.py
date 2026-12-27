"""Real-asset grzy selection MCP regression.

Run: py scripts/test_grzy_select.py path/to/vcloth.exe
Requires VCLOTH_SAMPLE pointing to the female sample folder (or a sibling slot).
"""
import json
import os
from pathlib import Path
import re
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

with tempfile.TemporaryDirectory(prefix="vcloth-grzy-select-") as temporary:
    root = Path(temporary)
    assets = root / "assets"
    assets.mkdir()
    shutil.copyfile(model, assets / "model.ydd")
    shutil.copyfile(texture, assets / "texture.ytd")
    rows = [dict(TypeName="jbib", SexName="female", Number=number,
                 Group=f"Garment group {number}", DisplayName=f"Display {number}",
                 Name=f"Legacy name {number}",
                 FilePath="missing.ydd" if index == 1 else "model.ydd",
                 Textures=[dict(FilePath="missing.ytd" if index == 1 else "texture.ytd",
                                Number=number, TxtNumber=0, DisplayName=f"Été {number}")])
            for index, number in enumerate((7, 11, 19))]
    source = root / "grzy.json"
    source.write_text(json.dumps(dict(ProjectName="Selection", Groups=["Garment group 7", "Garment group 11", "Garment group 19"],
                      Addons=[dict(Name="Collection", Drawables=rows)])), encoding="utf-8")
    inspected = call("inspect_grzy_project", source=str(source))
    assert [item["index"] for item in inspected["garments_page"]] == [0, 1, 2], inspected
    for item, number in zip(inspected["garments_page"], (7, 11, 19)):
        assert item["group"] == f"Garment group {number}", item
        assert item["name"] == f"Display {number}", item
        assert item["texture_names"] == [f"Été {number}"], item
    page = call("inspect_grzy_project", source=str(source), offset=1, limit=1)
    assert page["next_offset"] == 2 and page["garments_page"] == [inspected["garments_page"][1]]
    assert "source_revision" not in inspected
    first = call("inspect_grzy_project", source=str(source), limit=1, include_revision=True)
    revision = first["source_revision"]
    assert re.fullmatch(r"[0-9a-f]{64}", revision), revision
    checked = call("inspect_grzy_project", source=str(source), offset=first["next_offset"],
                   limit=1, expected_revision=revision)
    assert checked.pop("source_revision") == revision and checked == page, checked
    call("inspect_grzy_project", reject="Expected boolean include_revision",
         source=str(source), include_revision="false")
    for bad in ("a" * 63, "A" * 64, "g" * 64):
        call("inspect_grzy_project", reject="expected_revision must contain 64 lowercase hexadecimal digits",
             source=str(source), expected_revision=bad)

    seed = root / "seed"
    call("import_grzy_project", source=str(source), root=str(assets),
         destination=str(seed), items=[0])
    seed_bytes = (seed / "pack.vcloth").read_bytes()
    # Change metadata without changing length or timestamps between page requests.
    original = source.read_bytes()
    stamp = source.stat()
    changed = original.replace(b"Display 19", b"Display 99")
    assert changed != original and len(changed) == len(original)
    source.write_bytes(changed)
    os.utime(source, ns=(stamp.st_atime_ns, stamp.st_mtime_ns))
    stale = root / "stale-import"
    for method, args in [
        ("inspect_grzy_project", dict(source=str(source), offset=1, limit=1)),
        ("import_grzy_project", dict(source=str(source), root=str(assets), destination=str(stale), items=[2])),
        ("merge_projects", dict(project=str(seed / "pack.vcloth"), other=str(source),
                                root=str(assets), destination=str(stale), grzy_items=[2])),
    ]:
        call(method, reject="Project changed", expected_revision=revision, **args)
        assert not stale.exists()
        assert (seed / "pack.vcloth").read_bytes() == seed_bytes and source.read_bytes() == changed
    refreshed = call("inspect_grzy_project", source=str(source), include_revision=True)
    assert refreshed["source_revision"] != revision
    assert refreshed["garments_page"][2]["name"] == "Display 99"
    source.write_bytes(original)
    os.utime(source, ns=(stamp.st_atime_ns, stamp.st_mtime_ns))
    print("grzy revision paging and stale selection rejection passed")
    tagged = root / "tagged.json"
    data = json.loads(source.read_bytes())
    for i in (0, 2):
        data["Addons"][0]["Drawables"][i]["Tags"] = ["Winter"]
    tagged.write_text(json.dumps(data))
    for offset, index in enumerate((0, 2)):
        page = call("inspect_grzy_project", source=str(tagged), query="winter COLLECTION été",
                    offset=offset, limit=1)
        assert page["total"] == 3 and page["matched"] == 2
        assert page["garments_page"][0]["index"] == index
        assert page["next_offset"] == (1 if offset == 0 else None)
    fallback = root / "fallback.json"
    for n, groups in enumerate((None, [], ["Other"])):
        row = dict(rows[0], Group=" ", DisplayName="")
        fallback.write_text(json.dumps(dict(Groups=groups, Addons=[
            dict(Name="Fallback collection", Drawables=[row])])), encoding="utf-8")
        imported = root / f"fallback-{n}"
        call("import_grzy_project", source=str(fallback), root=str(assets), destination=str(imported))
        garment = json.loads((imported / "pack.vcloth").read_bytes())["items"][0]
        assert garment["source_group"] == "Fallback collection", garment
        assert garment["labels"]["en"] == "Legacy name 7", garment
    managed = root / "selected"
    call("import_grzy_project", source=str(source), root=str(assets),
         destination=str(managed), items=[2, 0], expected_revision=revision)
    saved = json.loads((managed / "pack.vcloth").read_bytes())["items"]
    assert [item["index"] for item in saved] == [7, 19], saved
    for item in saved:
        assert item["texture_labels"] == {"0":f"Été {item['index']}"},item
        assert item["source_group"] == f"Garment group {item['index']}", item
        assert item["labels"]["en"] == f"Display {item['index']}", item
        assert (managed / item["model"]).read_bytes() == model.read_bytes()
        assert len(item["textures"]) == 1, item
        assert (managed / item["textures"][0]).read_bytes() == texture.read_bytes()
    merged = root / "merged"
    call("merge_projects", project=str(seed / "pack.vcloth"), other=str(source),
         root=str(assets), destination=str(merged), grzy_items=[2], expected_revision=revision)
    joined = json.loads((merged / "pack.vcloth").read_bytes())["items"]
    assert [item["index"] for item in joined] == [7, 19], joined
    for item in joined:
        assert item["texture_labels"] == {"0":f"Été {item['index']}"},item
        assert item["source_group"] == f"Garment group {item['index']}", item
        assert item["labels"]["en"] == f"Display {item['index']}", item
    assert (merged / joined[-1]["model"]).read_bytes() == model.read_bytes()
    for index, (selection, reason) in enumerate((
        ([0, 0], "Select distinct grzy garments"),
        ([3], "Grzy garment index out of range"),
        ([-1], "invalid value: integer `-1`, expected usize"),
        ([1], "Missing asset: missing.ydd"),
    )):
        denied = root / f"denied-{index}"
        call("import_grzy_project", reject=reason, source=str(source), root=str(assets),
             destination=str(denied), items=selection)
        assert not denied.exists(), denied
    print("Verified zero-based grzy inspection, selected import and merge, source order, missing unselected assets, and atomic rejection")
    sparse = root / "sparse.json"
    variants = [dict(FilePath="texture.ytd", Number=7, TxtNumber=i, DisplayName=name)
                for i,name in [(2,"Indigo"),(0,"Été")]]
    sparse.write_text(json.dumps(dict(Addons=[dict(Name="Sparse", Drawables=[dict(rows[0], Textures=variants)])])))
    linked=root/"sparse-project"
    call("import_grzy_project",source=str(sparse),root=str(assets),destination=str(linked))
    assert call("inspect_drawable",project=str(linked),item=0,texture=0)["texture_labels"]==["Été",None,"Indigo"]
    call("build_project",project=str(linked),name="sparsepack",output=str(root),clothes_dump=True)
    exported=json.loads((root/"sparsepack/clothes_dump.json").read_bytes())[0]["ComponentVariations"]
    assert [exported[i]["TextureName"] for i in (0,2)]==["Été","Indigo"]
    assert exported[1]["IsDummyPlaceholder"]
    print("Out-of-order grzy texture names survived reserved gaps and export")

    for row in rows:
        row["FilePath"]="model.ydd"
        row["Textures"][0]["FilePath"]="texture.ytd"
    data=json.loads(source.read_bytes())
    data["Addons"]=[dict(Name=f"Addon {n}", Drawables=[row]) for n,row in enumerate(rows,1)]
    source.write_text(json.dumps(data), encoding="utf-8")
    selected=root/"numbered"
    call("import_grzy_project",source=str(source),root=str(assets),items=[0,2],destination=str(selected))
    built=root/"build"
    call("build_project",project=str(selected),output=str(built),name="wardrobe")
    stream=built/"wardrobe"/"stream"
    names={path.stem for path in stream.rglob("*.ymt")}
    assert names=={"mp_f_freemode_01_selection_01","mp_f_freemode_01_selection_03"},names
    assert call("verify_resource",source=str(stream.parent))["valid"]
    print("Verified separate collections 01 and 03 after skipping the middle add-on")
    split_args=dict(project=str(selected),name="separate",split_collections=True)
    preview=call("preview_build",**split_args)
    call("build_project",output=str(built),**split_args)
    separate=built/"separate"
    assert {d.name for d in separate.iterdir()}=={"selection_01","selection_03"}
    for folder in separate.iterdir():
        assert call("verify_resource",source=str(folder))["valid"]
        ymt,=(folder/"stream").rglob("*.ymt")
        assert ymt.read_bytes()==next(stream.rglob(ymt.name)).read_bytes()
    import hashlib
    actual={f.relative_to(separate).as_posix():hashlib.sha256(f.read_bytes()).hexdigest() for f in separate.rglob("*") if f.is_file()}
    assert actual=={f["path"]:f["sha256"] for f in preview["files"]}
    call("build_project",reject="Choose a new output folder",output=str(built),**split_args)
    print("Split builds verified independent resources, original YMT bytes, preview hashes and overwrite protection")
    # Nested group folders must work within a single slot and in separate resources.
    for n, group in enumerate(["Police/Patrol","Police\\Traffic","EMS"]):
        rows[n]["Group"]=group
    grouped_source=root/"grouped.json"
    grouped_source.write_text(json.dumps(dict(Addons=[dict(Name="Test",Drawables=rows)])))
    grouped=root/"grouped"
    call("import_grzy_project",source=str(grouped_source),root=str(assets),destination=str(grouped))
    call("build_project",project=str(grouped),output=str(built),name="nested",group_folders=True)
    nested=built/"nested"
    for group in ["Police/Patrol","Police/Traffic","EMS"]:
        folder=nested/"stream"/"[female]"/group/"jbib"
        assert len(list(folder.glob("*.ydd")))==len(list(folder.glob("*.ytd")))==1,folder
    assert call("verify_resource",source=str(nested))["valid"]
    reopened=root/"reopened"
    call("import_project",source=str(nested),destination=str(reopened),gender="female",addon=True)
    restored=json.loads((reopened/"pack.vcloth").read_bytes())
    assert restored.get("group_folders"),[(r["index"],r.get("source_group")) for r in restored["items"]]
    assert [r["source_group"] for r in restored["items"]]==["Police/Patrol","Police/Traffic","EMS"]
    call("build_project",project=str(reopened),output=str(root/"round"),name="nested")
    def stream_hashes(folder):
        return {f.relative_to(folder).as_posix():hashlib.sha256(f.read_bytes()).hexdigest()
                for f in folder.rglob("*") if f.is_file()}
    assert stream_hashes(root/"round"/"nested"/"stream")==stream_hashes(nested/"stream")
    print("Nested group import, saved project and rebuild preserved stream paths and bytes")
    zipped=root/"nested.zip"
    call("export_resource_zip",project=str(reopened),name="nested",destination=str(zipped))
    unzipped=root/"unzipped"
    call("import_project_zip",source=str(zipped),destination=str(unzipped))
    back=json.loads(next(unzipped.glob("*.vcloth")).read_bytes())
    assert back.get("group_folders") and [r["source_group"] for r in back["items"]]==["Police/Patrol","Police/Traffic","EMS"]
    if "--desktop" in sys.argv:
        call("build_project",project=str(selected),output=str(built),name="second",group_folders=True)
        subprocess.run([sys.executable,str(Path(__file__).with_name("test_windows_dialog.py")),
                        str(exe),"--multi-folder",str(nested),"--nested-groups",str(built/"second")],check=True)
    rows[0]["Group"]="../escape"
    grouped_source.write_text(json.dumps(dict(Addons=[dict(Name="Test",Drawables=rows)])))
    unsafe=root/"unsafe"
    call("import_grzy_project",source=str(grouped_source),root=str(assets),destination=str(unsafe))
    call("build_project",reject='Invalid group folder "../escape"',project=str(unsafe),output=str(built),name="unsafe",group_folders=True)
    assert not (built/"unsafe").exists()
    print("Nested group and gender layout verified. Unsafe group path rejected.")
    if "--desktop" in sys.argv:
        subprocess.run([sys.executable, str(Path(__file__).with_name("test_windows_dialog.py")),
                        str(exe), "--pick-durty", str(source), str(assets), "--merge-picked", "--numbered-addons"], check=True)
