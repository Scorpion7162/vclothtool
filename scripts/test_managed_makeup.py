"""Packaged MCP regression: managed makeup add, replace, remove and import."""
import base64, hashlib, json, subprocess, sys, tempfile, zipfile
from pathlib import Path

from makeup_fixture import assert_makeup_target, write_rgba_png

exe = Path(sys.argv[1])
def call(tool, reject=False, **args):
    req = dict(jsonrpc="2.0", id=1, method="tools/call", params=dict(name=tool, arguments=args))
    reply = json.loads(subprocess.check_output([str(exe), "--mcp"], input=(json.dumps(req)+"\n").encode(), timeout=60))["result"]
    if reject:
        assert reply.get("isError"),reply
        return reply["content"][0]["text"]
    assert not reply.get("isError"), reply
    return json.loads(reply["content"][0]["text"])


with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp); source=root/"png"; source.mkdir()
    name="mp_fm_faov_eyebrowm_006.ytd"
    write_rgba_png(source/Path(name).with_suffix(".png"), [255,0,0,128])
    call("makeup_folder",source=str(source),destination=str(root/"ytd"),action="png_only")
    created=call("edit_makeup",folder=str(root/"ytd"),destination=str(root/"managed"))["project"]
    data=json.loads(Path(created).read_text()); assert name in data["makeup"]
    call("build_project",project=created,output=str(root),name="built")
    built=list((root/"built").rglob(name)); assert len(built)==1
    assert built[0].read_bytes()==next((root/"ytd").rglob(name)).read_bytes()
    for target in ("altv", "ragemp", "single_player"):
        call("build_project", project=created, output=str(root), name=target, target=target)
        assert_makeup_target(root/target, target, name, built[0].read_bytes())
    imported=call("import_project",source=str(root/"built"),destination=str(root/"imported"),gender="male",addon=True)["project"]
    assert name in json.loads(Path(imported).read_text())["makeup"]
    assert call("verify_resource",source=str(root/"built"))["valid"]
    for kind in ("project","resource"):
        archive=root/(kind+".zip")
        args=dict(project=created,destination=str(archive))
        if kind=="resource":args["name"]="makeup"
        assert call("export_"+kind+"_zip",**args)["count"]==1
        unpacked=call("import_project_zip",source=str(archive),destination=str(root/(kind+"_copy")))
        assert unpacked["count"]==1
        project=Path(unpacked["project"])
        assert (project.parent/json.loads(project.read_bytes())["makeup"][name]).read_bytes()==built[0].read_bytes()
    art=root/"direct"
    art.mkdir()
    original=next((root/"ytd").rglob(name)).read_bytes()
    (art/name).write_bytes(original)
    other="mp_fm_faov_eyebrowm_007.ytd"
    layer=art/Path(other).with_suffix(".PNG")
    write_rgba_png(layer,[55,120,192,180])
    direct=Path(call("edit_makeup",folder=str(art),destination=str(root/"direct-copy"))["project"])
    slots=json.loads(direct.read_text())["makeup"]
    assert set(slots)=={name,other}
    assert (direct.parent/slots[name]).read_bytes()==original
    from PIL import Image
    import os
    dds=root/"mp_fm_faov_eyebrowm_008.DDS"
    Image.new("RGBA",(16,16),(45,65,125,155)).save(dds)
    loose=root/"loose.zip"
    with zipfile.ZipFile(loose,"w") as z:
        for asset in [art/name,layer,dds]:
            z.write(asset,"nested/"+asset.name)
        z.writestr("cover.png",b"not a makeup file")
    wrapper=root/"wrapped.zip"
    with zipfile.ZipFile(wrapper,"w") as z:
        z.write(loose,"contents.zip")
    def check_loose(archive,title,models):
        report=call("import_project_zip",source=str(archive),destination=str(root/title),gender="female")
        assert report["count"]==3+models and report["valid"],report
        manifest=Path(report["project"])
        saved=json.loads(manifest.read_bytes())
        assert len(saved["items"])==models and saved["female"]
        overlays=saved["makeup"]
        assert set(overlays)=={name,other,dds.with_suffix(".ytd").name}
        assert (manifest.parent/overlays[name]).read_bytes()==original
        assert (manifest.parent/overlays[other]).read_bytes()==(direct.parent/slots[other]).read_bytes()
        call("build_project",project=str(manifest),name=title+"_built",output=str(root))
        for slot,asset in overlays.items():
            assert next((root/(title+"_built")).rglob(slot)).read_bytes()==(manifest.parent/asset).read_bytes()
    check_loose(wrapper,"looseart",0)
    if "--loose-art-zip" in sys.argv:
        subprocess.run([sys.executable,"scripts/test_windows_dialog.py",str(exe),"--loose-art-zip",str(wrapper)],check=True)
    if "VCLOTH_SAMPLE" in os.environ:
        clothing=Path(os.environ["VCLOTH_SAMPLE"])
        with zipfile.ZipFile(loose,"a") as z:
            for suffix in ["jbib_000_u.ydd","jbib_diff_000_a_uni.ytd"]:
                z.write(next(clothing.glob("*"+suffix)),"models/"+suffix)
        check_loose(loose,"mixedpack",1)
    with zipfile.ZipFile(loose,"a") as z:
        z.write(layer,"conflict/"+Path(name).with_suffix(".png").name)
    conflict=root/"duplicatezip"
    assert "duplicate makeup" in call("import_project_zip",reject=True,source=str(loose),destination=str(conflict)).lower()
    assert not conflict.exists()
    print("Loose and wrapped makeup ZIPs preserved assets, counts and duplicate protection")
    folder_result=call("import_project",source=str(art),gender="female",addon=True,destination=str(root/"folderart"))
    assert folder_result["makeup_count"]==2 and folder_result["count"]==0,folder_result
    folder_project=Path(folder_result["project"])
    folder_slots=json.loads(folder_project.read_bytes())["makeup"]
    assert all((folder_project.parent/folder_slots[k]).read_bytes()==(direct.parent/v).read_bytes() for k,v in slots.items())
    if "--folder-art" in sys.argv:
        subprocess.run([sys.executable,"scripts/test_windows_dialog.py",str(exe),"--managed-makeup","--mixed-art","--folder-art",str(root/"ytd")],check=True)
    write_rgba_png(art/Path(name).with_suffix(".png"),[10,20,30,128])
    rejected=root/"duplicate"
    assert "duplicate" in call("edit_makeup",reject=True,folder=str(art),destination=str(rejected)).lower()
    assert not rejected.exists()
    art.rename(root/"unavailable")
    call("build_project",project=str(direct),output=str(root),name="offline")
    for key,file in slots.items():
        assert next((root/"offline").rglob(key)).read_bytes()==(direct.parent/file).read_bytes()
    if "--mixed-art" in sys.argv:
        subprocess.run([sys.executable,"scripts/test_windows_dialog.py",str(exe),"--managed-makeup","--mixed-art","--art-zip",str(root/"ytd")],check=True)
    if "--desktop" in sys.argv:
        subprocess.run([sys.executable,"scripts/test_windows_dialog.py",str(exe),"--managed-makeup",str(root/"ytd")],check=True)
    write_rgba_png(source/Path(name).with_suffix(".png"), [0,255,0,128])
    call("makeup_folder",source=str(source),destination=str(root/"green"),action="png_only")
    if "--paired-art" in sys.argv:
        subprocess.run([sys.executable,"scripts/test_windows_dialog.py",str(exe),"--managed-makeup","--mixed-art","--paired-art",str(root/"green"),str(root/"ytd")],check=True)
    revised=call("edit_makeup",project=created,folder=str(root/"green"),destination=str(root/"revised"))["project"]
    newfile=Path(revised).parent/json.loads(Path(revised).read_bytes())["makeup"][name]
    assert newfile.read_bytes()==next((root/"green").rglob(name)).read_bytes()!=built[0].read_bytes()
    assert (Path(created).parent/data["makeup"][name]).read_bytes()==built[0].read_bytes()
    # Distinct generated dictionaries expose accidental reuse of Legacy bytes.
    paired=dict(project=created,name="paired",enhanced_folder=str(root/"green"))
    call("build_project",**paired,output=str(root))
    def tree(folder):
        return {p.relative_to(folder).as_posix():p.read_bytes() for p in folder.rglob("*") if p.is_file()}
    expected=tree(root/"paired")
    assert (root/"paired"/"Legacy"/"paired"/"stream"/name).read_bytes()==built[0].read_bytes()
    assert (root/"paired"/"Enhanced"/"paired"/"stream"/name).read_bytes()==newfile.read_bytes()
    port=dict(source=str(root/"paired"),name="moved")
    report=call("preview_port",**port)
    assert report["manifests"]==[e+"/moved/fxmanifest.lua" for e in ("Legacy","Enhanced")]
    page=call("preview_port_file",**port,file="Enhanced/moved/stream/"+name,offset=8,limit=25)
    assert base64.b64decode(page["content"])==newfile.read_bytes()[8:33]
    call("port_resource",**port,output=str(root))
    moved=tree(root/"moved")
    assert moved=={k.replace("/paired/","/moved/"):v for k,v in expected.items() if k.startswith(("Legacy/","Enhanced/"))}
    assert {f["path"]:f["sha256"] for f in report["files"]}=={k:hashlib.sha256(v).hexdigest() for k,v in moved.items()}
    assert tree(root/"paired")==expected
    extra=root/"moved/Enhanced/moved/stream/extra.ytd"
    extra.write_bytes(newfile.read_bytes())
    failed=call("port_resource",reject=True,source=str(root/"moved"),output=str(root),name="partial")
    assert "Missing Legacy stream asset" in failed and not (root/"partial").exists(),failed
    assert extra.read_bytes()==newfile.read_bytes()
    direct=call("import_project",source=str(root/"paired"),destination=str(root/"paired_import"),gender="male",addon=True)["project"]
    call("build_project",project=direct,name="paired",enhanced_folder=str(Path(direct).parent/"Enhanced"/"stream"),output=str(root/"direct_rebuild"))
    actual = tree(root/"direct_rebuild"/"paired")
    assert actual==expected,[(k,len(actual.get(k,b"")),len(expected.get(k,b""))) for k in set(actual)|set(expected) if expected.get(k)!=actual.get(k)]
    archive=root/"paired_resource.zip"
    call("export_resource_zip",**paired,destination=str(archive))
    with zipfile.ZipFile(archive) as zipped:
        assert {n:zipped.read(n) for n in zipped.namelist()}==expected
    restored=call("import_project_zip",source=str(archive),destination=str(root/"paired_copy"))["project"]
    editable=root/"paired_project.zip"
    call("export_project_zip",project=restored,destination=str(editable))
    with zipfile.ZipFile(editable) as zipped:
        assert zipped.read("Enhanced/stream/"+name)==newfile.read_bytes()
    reopened=call("import_project_zip",source=str(editable),destination=str(root/"paired_editable"))["project"]
    for label,project in (("resource",restored),("editable",reopened)):
        call("build_project",project=project,name="paired",enhanced_folder=str(Path(project).parent/"Enhanced"/"stream"),output=str(root/(label+"_rebuild")))
        assert tree(root/(label+"_rebuild")/"paired")==expected
    missing=root/"missing_counterpart"; missing.mkdir()
    ambiguous=root/"ambiguous_counterpart"
    for child in ("one","two"):
        (ambiguous/child).mkdir(parents=True)
        (ambiguous/child/name).write_bytes(newfile.read_bytes())
    linked=str(root/"linked.vcloth")
    Path(linked).write_text(json.dumps(dict(data,link_assets=True,makeup={name:str(built[0].relative_to(root))})))
    error=call("build_project",reject=True,project=linked,name="paired",enhanced_folder=str(built[0].parent),output=str(root/"same_rejected"))
    assert "Choose separate Enhanced assets" in error,error
    truncated=root/"truncated"; truncated.mkdir()
    (truncated/name).write_bytes(b"RSC7")
    for folder,message in ((missing,"Missing Enhanced counterpart"),(ambiguous,"Multiple Enhanced files"),(truncated,"Empty or truncated Enhanced dictionary")):
        output=root/(folder.name+"_rejected")
        error=call("build_project",reject=True,project=created,name="paired",enhanced_folder=str(folder),output=str(output))
        assert message in error,(folder,error)
        assert not (output/"paired").exists()
    duplicate=root/"duplicate"
    for child in ("one","two"):
        (duplicate/child).mkdir(parents=True)
        (duplicate/child/name).write_bytes(newfile.read_bytes())
    rejected=root/"rejected"
    assert "Duplicate makeup slot" in call("edit_makeup",reject=True,folder=str(duplicate),destination=str(rejected))
    assert not rejected.exists()
    wrong=root/"wrong"
    wrong.mkdir()
    (wrong/"mp_fm_faov_eyebrowm_005.ytd").write_bytes(newfile.read_bytes())
    assert "diffuse" in call("edit_makeup",reject=True,folder=str(wrong),destination=str(rejected))
    assert not rejected.exists()
    assert "Both projects replace makeup" in call("merge_projects",reject=True,project=created,other=revised,destination=str(rejected))
    assert not rejected.exists()
    removed=call("edit_makeup",project=revised,remove=name,destination=str(root/"removed"))["project"]
    assert not json.loads(Path(removed).read_text()).get("makeup")
print("Managed makeup creation, export, reimport, replacement and removal passed")
