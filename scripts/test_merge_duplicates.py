"""Packaged MCP duplicate merge regression. Usage: script APPLICATION.exe."""
import hashlib
import zipfile
import os
import json
from pathlib import Path
import sys
import tempfile

from file_snapshot import snapshot
from merge_fixture import create_pair
from mcp_driver import mcp_client

exe = Path(sys.argv[1]).resolve()

call = mcp_client(exe, timeout=90)

with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    seed, project, data, model, textures = create_pair(root)
    rows = data["items"]
    before = snapshot(seed)
    destination = root / "merged"
    pages = [call("preview_duplicate_merge", project=str(project), items=[0,1], keep=1,
                  offset=offset, limit=11) for offset in (0,11,22)]
    assert [page["next_offset"] for page in pages] == [11,22,None]
    assert all(page["mapping_count"]==28 for page in pages)
    mappings = [entry for page in pages for entry in page["impact"]["mappings"]]
    assert len(mappings)==28 and snapshot(seed)==before and not destination.exists()
    for old, entry in enumerate(mappings):
        new = (old+14)%28
        assert entry["source_row"]==old//14 and entry["source_variation"]==old%14
        assert entry["before"]["drawable"]==old//14 and entry["before"]["texture"]==old%14
        assert entry["target_variation"]==new
        assert (entry["after"]["drawable"],entry["after"]["texture"])==divmod(new,26)
    result = call("merge_duplicate_models", project=str(project), destination=str(destination),
         items=[0, 1], keep=1)
    report = json.loads(Path(result["impact"]).read_bytes())
    assert report["mappings"]==mappings and report["keep_before"]==1 and report["keep_after"]==0
    assert result["removed"]==1 and result["reserved"]==0
    merged = destination / "pack.vcloth"
    saved = json.loads(merged.read_bytes())
    row, = saved["items"]
    assert row["tags"] == ["row-1","row-0"]
    for key in ("source_group", "gender", "slot", "suffix"):
        assert row[key] == rows[1][key], (key, row)
    assert (destination / row["model"]).read_bytes() == model
    # Kept garment leads, followed by the other selected garment.
    expected = list(range(14, 28)) + list(range(14))
    assert [(destination / path).read_bytes() for path in row["textures"]] == [textures[i] for i in expected]
    assert snapshot(seed) == before
    call("build_project", project=str(merged), output=str(root / "build"), name="merged")
    stream = root / "build" / "merged" / "stream"
    assert len(list(stream.rglob("*.ydd"))) == 2
    assert len(list(stream.rglob("*.ytd"))) == 28
    for index, value in enumerate(expected):
        drawable, texture = divmod(index, 26)
        path = stream / f"mp_m_freemode_01_merged^jbib_diff_{drawable:03}_{chr(97 + texture)}_uni.ytd"
        assert path.read_bytes() == textures[value], path
    assert snapshot(seed) == before
    data["keep_ids_on_remove"]=True
    project.write_text(json.dumps(data))
    stable = root/"stable"
    result=call("merge_duplicate_models", project=str(project), items=[0,1], keep=1,
                destination=str(stable))
    assert result["reserved"]==1 and result["removed"]==0 and result["keep"]==1
    reserved, kept = json.loads((stable/"pack.vcloth").read_bytes())["items"]
    assert reserved["reserved_drawable"] and (stable/reserved["model"]).is_file()
    assert len(kept["textures"])==28
    report = json.loads(Path(result["impact"]).read_bytes())
    assert report["reserve_blanks"] and report["keep_after"]==1
    assert report["mappings"][14]["after"]["drawable"]==1
    call("build_project", project=str(stable/"pack.vcloth"), output=str(root/"reserved_build"), name="stable")
    print("Paged impact matched all 28 slots. Stable merge retained its blank and built after staging.")
    del data["keep_ids_on_remove"]
    for field,value in (("gender","female"), ("texture_gaps",[1])):
        snapshot_row = rows[0].copy()
        rows[0][field]=value
        project.write_text(json.dumps(data))
        rejected = root/field
        before=snapshot(seed)
        call("preview_duplicate_merge",reject=True,project=str(project),items=[0,1],keep=1)
        call("merge_duplicate_models",reject=True,project=str(project),destination=str(rejected),
             items=[0,1],keep=1)
        assert snapshot(seed)==before and not rejected.exists()
        rows[0]=snapshot_row
    print("Rejected cross-gender and gapped selections in preview and apply.")
    rows[0]["source_group"] = "other"
    project.write_text(json.dumps(data))
    rejected = root / "group-conflict"
    call("merge_duplicate_models", reject=True, project=str(project),
         destination=str(rejected), items=[0, 1], keep=1)
    assert not rejected.exists()
    rows[0]["source_group"] = "source"
    rows[0]["collection"] = "first_collection"
    rows[1]["collection"] = "second_collection"
    project.write_text(json.dumps(data))
    before = snapshot(seed)
    rejected = root / "conflict"
    call("merge_duplicate_models", reject=True, project=str(project),
         destination=str(rejected), items=[0, 1], keep=1)
    assert not rejected.exists()
    assert snapshot(seed) == before
    print("Duplicate merge preserved kept metadata, ordered 28 textures, built 26 + 2 and rejected collection conflicts.")
    rows[0].pop("collection")
    rows[1].pop("collection")
    project.write_text(json.dumps(data))
    outfits = seed / "pack.vcloth.outfits"
    outfits.mkdir()
    piece = {key: rows[0][key] for key in ("source_group", "gender", "slot", "index", "suffix")}
    piece.update(model=dict(name="model0.ydd", sha256=hashlib.sha256(model).hexdigest()),
                 texture=dict(name="texture0.ytd", sha256=hashlib.sha256(textures[0]).hexdigest()))
    with zipfile.ZipFile(outfits / "Test.voutfit", "w") as archive:
        archive.writestr("outfit.json", json.dumps(dict(version=1, active=piece, marked=[],
                         bodies=[], camera=[0, 0, 1], wire=False, heel=False, hair=False, tint=False)))
    before = snapshot(seed)
    rejected = root / "protected"
    call("merge_duplicate_models", reject=True, project=str(project),
         destination=str(rejected), items=[0, 1], keep=1)
    assert not rejected.exists() and snapshot(seed) == before
    print("Merge protected the saved outfit and left both original garments intact.")

    for stable_ids in (False, True):
        data["keep_ids_on_remove"] = stable_ids
        project.write_text(json.dumps(data))
        original = snapshot(seed)
        saved_target = root / ("saved-stable" if stable_ids else "saved-compact")
        call("preview_duplicate_merge", reject="Test", project=project, items=[0,1], keep=1)
        preview = call("preview_duplicate_merge", project=project, items=[0,1], keep=0)
        assert preview["mapping_count"] == 28 and preview["outfit_count"] == 1
        result = call("merge_duplicate_models", project=project, items=[0,1], keep=0,
                      destination=saved_target)
        assert result["reserved"] == int(stable_ids)
        new_project = saved_target / "pack.vcloth"
        saved_rows = json.loads(new_project.read_bytes())["items"]
        kept = saved_rows[0]
        assert len(saved_rows) == 1 + int(stable_ids)
        assert [(saved_target / f).read_bytes() for f in kept["textures"]] == textures
        look, = call("list_outfits", project=new_project, include_gaps=True)["outfits"]
        assert look["name"] == "Test" and not look["missing"]
        assert Path(look["path"]).read_bytes() == (outfits / "Test.voutfit").read_bytes()
        assert snapshot(seed) == original
    del data["keep_ids_on_remove"]
    print("Saved survivor retained all 28 textures in compact and stable revisions.")

    # The saved garment is outside the selected pair. Compacting earlier
    # rows would still move its exported drawable from 2 to 1.
    (seed/"extra.ydd").write_bytes(model)
    data["items"] = [dict(rows[1],index=1,textures=["texture14.ytd"]),
                     dict(rows[1],index=2,model="extra.ydd",textures=["texture15.ytd"]),rows[0]]
    project.write_text(json.dumps(data))
    before = snapshot(seed)
    call("preview_duplicate_merge", reject="protected export ID", project=str(project),items=[0,1],keep=0)
    call("merge_duplicate_models", reject="protected export ID", project=str(project),
         destination=str(rejected), items=[0,1],keep=0)
    assert not rejected.exists() and snapshot(seed)==before
    data["keep_ids_on_remove"]=True
    project.write_text(json.dumps(data))
    before = snapshot(seed)
    preview = call("preview_duplicate_merge",project=str(project),items=[0,1],keep=0)
    assert preview["outfit_count"]==1 and "Test" in preview["impact"]["outfits"][0][0]
    protected = root/"protected-stable"
    result=call("merge_duplicate_models",project=str(project),destination=str(protected),items=[0,1],keep=0)
    assert json.loads(Path(result["impact"]).read_bytes())==preview["impact"]
    assert (protected/"pack.vcloth.outfits"/"Test.voutfit").read_bytes()==(outfits/"Test.voutfit").read_bytes()
    assert snapshot(seed)==before
    print("Protected the unselected outfit ID during compaction and retained its archive in stable mode.")
