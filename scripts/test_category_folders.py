"""Test Durty folder preference and FiveM preview paths."""
import hashlib
from pathlib import Path
import json, shutil, sys, tempfile

from mcp_driver import mcp_client

exe, sample = map(Path, sys.argv[1:])

call = mcp_client(exe, timeout=60)

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    assets=root/"assets"
    assets.mkdir()
    shutil.copy(next(sample.glob("*jbib_000_u.ydd")),assets/"model.ydd")
    shutil.copy(next(sample.glob("*jbib_diff_000_a_uni.ytd")),assets/"diffuse.ytd")
    fixture=Path(__file__).parent/"fixtures"/"category-folders.dctproj"
    project=str(root/"project")
    call("import_durty_project",source=str(fixture),root=str(assets),destination=project)
    assert call("inspect_project",project=project)["category_folders"]
    for name,settings in [("nested",{}),("flat",dict(category_folders=False))]:
        args=dict(project=project,name=name,items=[0],**settings)
        preview=call("preview_build",**args)
        call("build_project",output=str(root),**args)
        built=root/name
        paths={p.relative_to(built).as_posix():hashlib.sha256(p.read_bytes()).hexdigest() for p in built.rglob("*") if p.is_file()}
        assert paths=={f["path"]:f["sha256"] for f in preview["files"]}
        for ext in ("ydd","ytd"):
            path=next(p for p in paths if p.endswith("."+ext))
            assert Path(path).parent.as_posix()==("stream/jbib" if name=="nested" else "stream"),path
            call("preview_file",file=path,limit=16,**args)
        imported=str(root/(name+"-opened"))
        call("import_project",source=str(built),destination=imported,gender="female",addon=True)
        assert len(call("inspect_project",project=imported)["items"][0]["textures"])==1
    print("Saved Durty category layout and flat override matched previews and reopened")
    assert call("inspect_project",project=project)["single_player_order"]==300
    for name,order,settings in [("saved",300,{}),("override",421,dict(single_player_order=421)),("rage",100,{})]:
        args=dict(project=project,items=[0],name=name,target="ragemp" if name=="rage" else "single_player",**settings)
        preview=call("preview_build",**args)
        call("build_project",output=str(root),**args)
        archive=next((root/name).rglob("dlc.rpf"))
        content=archive.read_bytes()
        assert f'<order value="{order}"/>'.encode() in content
        assert hashlib.sha256(content).hexdigest()==next(f["sha256"] for f in preview["files"] if f["path"].endswith("dlc.rpf"))
    call("preview_build",True,project=project,name="invalid",target="single_player",single_player_order=-1)
    assert call("inspect_project",project=project)["single_player_order"]==300
    print("Single-player saved order, override, preview and RAGE MP isolation passed")
    for gender,expected in [("male","shared_pack"),("female","women_pack")]:
        dest=str(root/gender)
        call("edit_project",project=project,item=0,gender=gender,destination=dest)
        call("build_project",project=dest,name=gender+"out",output=str(root))
        built=root/(gender+"out")
        prefix=f"mp_{gender[0]}_freemode_01_{expected}"
        assert (built/"stream"/(prefix+".ymt")).exists()
        assert next(built.rglob("*.ydd")).name.startswith(prefix+"^")
        assert any(f"<dlcName>{expected}</dlcName>" in p.read_text() for p in built.glob("*.meta"))
        catalog=root/(gender+"catalog")
        call("export_catalog",project=dest,name=gender+"out",destination=str(catalog))
        assert json.loads((catalog/"catalog.json").read_bytes())[0]["collection"]==expected
    override=call("preview_build",project=dest,name="overrideid",collection_name="common",female_collection_name="")
    assert any("mp_f_freemode_01_common^" in f["path"] for f in override["files"])
    call("preview_build",True,project=dest,name="unsafe",collection_name="../bad")
    print("Male and female collection names agree with catalogs, shop metadata and stream files")
    import zipfile
    combined=root/"combined"
    call("merge_projects",project=str(root/"male"),other=str(root/"female"),destination=str(combined))
    call("build_project",project=str(combined),name="sourcepack",output=str(root))
    resource=root/"sourcepack"
    archive=root/"clothes.zip"
    with zipfile.ZipFile(archive,"w") as z:
        for path in resource.rglob("*"):
            if path.is_file():
                z.write(path,path.relative_to(resource).as_posix())
    for mode in ["folder","zip"]:
        restored=root/("restored"+mode)
        if mode=="zip":
            call("import_project_zip",source=str(archive),destination=str(restored))
        else:
            call("import_project",source=str(resource),destination=str(restored),gender="male",addon=True)
        saved=next(restored.glob("*.vcloth"))
        state=call("inspect_project",project=str(saved))
        assert state["collection_name"]=="shared_pack" and state["female_collection_name"]=="women_pack"
        assert state["category_folders"]
        call("build_project",project=str(saved),name="renamed"+mode,output=str(root))
        def files(folder):
            return {p.relative_to(folder).as_posix():p.read_bytes() for p in folder.rglob("*") if p.is_file()}
        assert files(resource/"stream")==files(root/("renamed"+mode)/"stream")
    print("Renamed folder and ZIP builds preserved both collection IDs and every stream byte")
    model=next(resource.rglob("mp_m*.ydd"))
    shutil.copy(model,model.with_name(model.name.replace("shared_pack","another")))
    result=call("import_project",source=str(resource),destination=str(root/"ambiguous"),gender="male",addon=True)
    assert any("Several male collections" in warning for warning in result["warnings"]),result
    state=call("inspect_project",project=str(root/"ambiguous"))
    assert not state.get("collection_name") and state["female_collection_name"]=="women_pack"
    print("Ambiguous male collection warned without losing the female collection")
    call("edit_project",project=str(root/"male"),item=0,collection="another",destination=str(root/"second"))
    call("merge_projects",project=str(root/"male"),other=str(root/"second"),destination=str(root/"many"))
    call("build_project",project=str(root/"many"),name="originalgroups",output=str(root))
    original=root/"originalgroups"
    expected={"shared_pack","another"}
    for key in expected:
        assert (original/"stream"/"jbib"/f"mp_m_freemode_01_{key}^jbib_000_u.ydd").exists()
    restored=str(root/"manyrestored")
    call("import_project",source=str(original),destination=restored,gender="male",addon=True)
    state=call("inspect_project",project=restored)
    assert {i["collection"] for i in state["items"]}==expected
    call("build_project",project=restored,name="regrouped",output=str(root))
    assert files(original/"stream")==files(root/"regrouped"/"stream")
    call("export_catalog",project=restored,name="regrouped",destination=str(root/"manycatalog"))
    entries=json.loads((root/"manycatalog"/"catalog.json").read_bytes())
    assert {(row["collection"],row["drawable"]) for row in entries}=={(key,0) for key in expected}
    call("edit_project",project=restored,item=0,collection="",destination=str(root/"reset"))
    assert not call("inspect_project",project=str(root/"reset"))["items"][0].get("collection")
    print("Independent male collections kept both drawable zeros, stream bytes and catalog IDs")
    assigned=str(root/"assigned")
    call("bulk_edit_project",project=restored,items=[0,1],collection="Uniforms",destination=assigned)
    assert [i["collection"] for i in call("inspect_project",project=assigned)["items"]]==["uniforms"]*2
    call("build_project",project=assigned,name="uniformpack",output=str(root))
    assert sorted(p.name for p in (root/"uniformpack").rglob("*.ydd"))==[f"mp_m_freemode_01_uniforms^jbib_{v:03}_u.ydd" for v in range(2)]
    rejected=root/"rejected"
    call("bulk_edit_project",True,project=restored,items=[0,1],collection="../invalid",destination=str(rejected))
    assert not rejected.exists()
    assert {i["collection"] for i in call("inspect_project",project=restored)["items"]}==expected
    print("Bulk assignment, sequential IDs and invalid-name rollback passed")
    call("build_project",project=str(root/"male"),name="donor",output=str(root),collection_name="donor_collection")
    call("import_project",source=str(root/"donor"),destination=str(root/"donorproject"),gender="male",addon=True)
    call("merge_projects",project=str(root/"male"),other=str(root/"donorproject"),destination=str(root/"joined"))
    joined=call("inspect_project",project=str(root/"joined"))["items"]
    assert joined[1]["collection"]=="donor_collection" and joined[1]["index"]==0,joined
    call("reserve_slots",project=str(root/"joined"),destination=str(root/"spares"),append_drawables=[1])
    spares=call("inspect_project",project=str(root/"spares"))["items"]
    assert spares[2]["collection"]=="donor_collection" and spares[2]["index"]==1
    call("build_project",project=str(root/"spares"),name="withspare",output=str(root))
    names={p.name for p in (root/"withspare").rglob("*.ydd")}
    assert names=={f"mp_m_freemode_01_{name}^jbib_{idx:03}_u.ydd" for name,idx in [("shared_pack",0),("donor_collection",0),("donor_collection",1)]},names
    print("Merge retained donor collection and reservation without renumbering the original")
