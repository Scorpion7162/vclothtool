"""Use a one-garment Durty save, its model and its single texture."""
from pathlib import Path
import json, shutil, subprocess, sys, tempfile

exe, source, model, texture = map(Path, sys.argv[1:])
with tempfile.TemporaryDirectory() as temp:
    root=Path(temp)
    for sub in ["a","b"]:
        (root/"assets"/sub).mkdir(parents=True)
    def attempt(name, valid, allow=False):
        dest=root/name
        args=dict(source=str(source),root=str(root/"assets"),destination=str(dest))
        if allow:
            args["allow_original_names"]=True
        msg=dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name="import_durty_project",arguments=args))
        result=json.loads(subprocess.check_output([exe,"--mcp"],input=(json.dumps(msg)+"\n").encode(),timeout=60))["result"]
        assert bool(result.get("isError")) != valid, result
        assert dest.exists()==valid
        if valid:
            if allow:
                report=json.loads(result["content"][0]["text"])
                assert report["migration"]["checksum_matches"]==2, report
                assert report["original_name_matches"]==0
            for asset in (model,texture):
                assert any(p.read_bytes()==asset.read_bytes() for p in dest.rglob("*"+asset.suffix))
    for asset, good, bad in [(model,"a","b"),(texture,"b","a")]:
        shutil.copy(asset,root/"assets"/good)
        (root/"assets"/bad/asset.name).write_bytes(b"unrelated")
    attempt("resolved",True)
    shutil.copy(model,root/"assets"/"b")
    attempt("ambiguous",False)
    (root/"assets"/"a"/model.name).write_bytes(b"unknown")
    (root/"assets"/"b"/model.name).write_bytes(b"another")
    attempt("unmatched",False)
    print("Durty model and texture matched independently. Ties and missing matches rejected.")

    for copy in (root/"assets").glob("*/*"):
        copy.unlink()
    shutil.copy(model,root/"assets/a/renamed.ydd")
    shutil.copy(texture,root/"assets/b/different.ytd")
    shutil.copy(texture,root/"assets/b/wrong_type.ydd")
    attempt("denied",False)
    attempt("renamed",True,True)
    shutil.copy(model,root/"assets/b/another.ydd")
    attempt("tied",False,True)
    print("Renamed assets recovered with permission, wrong extensions ignored, ties blocked")

    import zipfile
    def call(name, reject=False, **args):
        msg=dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name=name,arguments=args))
        reply=json.loads(subprocess.check_output([exe,"--mcp"],input=(json.dumps(msg)+"\n").encode(),timeout=60))["result"]
        assert bool(reply.get("isError"))==reject,reply
        if not reject:
            return json.loads(reply["content"][0]["text"])
    exact=root/"exact"
    exact.mkdir()
    for original in (model,texture):
        shutil.copy(original,exact/original.name)
    options=dict(source=str(source),root=str(exact))
    clean=call("import_durty_project",**options,destination=str(root/"checked"),reject_changed=True)["migration"]
    assert (clean["verified_assets"],clean["changed_assets"],clean["unverified_assets"])==(2,0,0),clean
    with (exact/texture.name).open("ab") as f:
        f.write(b"test change")
    blocked=root/"blocked"
    call("import_durty_project",True,**options,destination=str(blocked),reject_changed=True)
    assert not blocked.exists()
    accepted=root/"accepted"
    report=call("import_durty_project",**options,destination=str(accepted))["migration"]
    assert report["verified_assets"]==1 and report["changed_assets"]==1
    assert "durty-changed" in report["warnings"][0]
    item=call("inspect_project",project=str(accepted))["items"][0]
    assert item["durty_origin"]["changed_at_import"]==["Texture 00"]
    assert Path(item["textures"][0]).read_bytes()==(exact/texture.name).read_bytes()
    print("Exact filenames, changed texture history and strict rejection before publication passed")
    for ext in ("zip","dctpackage","dctexport"):
        archive=root/("portable."+ext)
        with zipfile.ZipFile(archive,"w",zipfile.ZIP_DEFLATED) as z:
            z.write(source,"project/"+source.name)
            for f in (model,texture):
                z.write(f,"project/data/"+f.name)
            z.writestr("project/unrelated.lua","ignored")
        assert call("inspect_durty_project",source=str(archive))["garments"]==1
        dest=root/("converted_"+ext)
        call("import_durty_project",source=str(archive),destination=str(dest))
        archive.unlink()
        item=call("inspect_project",project=str(dest))["items"][0]
        for path,expected in [(item["model"],model),(item["textures"][0],texture)]:
            assert Path(path).resolve().is_relative_to(dest.resolve())
            assert Path(path).read_bytes()==expected.read_bytes()
        assert not list(dest.rglob("*.lua"))
    print("ZIP-backed v5 saves reopened offline with byte-identical clothing")
    for case in ("missing","unsafe","ambiguous","unknown"):
        archive=root/(case+".dctexport")
        with zipfile.ZipFile(archive,"w") as z:
            if case!="unknown":
                z.write(source,source.name)
            if case=="unsafe":
                z.writestr("../outside.ytd",b"x")
            if case=="ambiguous":
                z.write(source,"other.dctproj")
        if case!="missing":
            call("inspect_durty_project",True,source=str(archive))
        dest=root/("blocked_"+case)
        call("import_durty_project",True,source=str(archive),root=str(model.parent),destination=str(dest))
        assert not dest.exists()
    print("Archive checks rejected traversal, multiple saves, missing assets and absent saves")
