"""Exercise the packaged Windows exe with a local clothing sample and temporary outputs."""
import base64
import hashlib
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import zipfile
import zlib

from makeup_fixture import assert_makeup_target, create_ink, write_rgba_png

exe = Path(sys.argv[1]).resolve()
if "--distinct-variations" in sys.argv and {"--manifest-glob", "--manifest-calls"}.intersection(sys.argv):
    raise SystemExit("Run the distinct variation and manifest tests separately with test_release.py --mcp-only EXE")
with tempfile.TemporaryDirectory() as folder:
    root = Path(folder).resolve()
    source = root / "input"
    source.mkdir()
    sample = Path(os.environ["VCLOTH_SAMPLE"])
    model = next(sample.glob("*jbib_000_u.ydd"))
    original_model_digest = hashlib.sha256(model.read_bytes()).digest()
    tex = next(sample.glob("*jbib_diff_000_a_uni.ytd"))
    for asset in (model, tex):
        shutil.copy(asset, source)
    dest = root / "collection"
    project = str(dest / "pack.vcloth")
    requests = []
    def send(method, **params):
        requests.append(json.dumps(dict(jsonrpc="2.0", id=len(requests), method=method, params=params)))
    def call(tool, **arguments):
        send("tools/call", name=tool, arguments=arguments)
    send("initialize", protocolVersion="2025-06-18")
    send("tools/list")
    call("import_project", source=str(source), destination=str(dest), gender="female", addon=True)
    call("inspect_project", project=project)
    call("check_project", project=project)
    call("preview_item", project=project, item=0, texture=0)
    call("build_project", project=project, name="sample", output=str(root))
    revision = root / "revision"
    revised = str(revision / "pack.vcloth")
    call("edit_project", project=project, item=0, destination=str(revision),
         tags=["sample"], gender="male", slot="uppr", detach_texture=0,
         attach_texture=str(tex), move_to=0)
    call("inspect_project", project=revised)
    call("export_thumbnails", project=revised, destination=str(root / "thumbs"))
    call("port_resource", source=str(root / "sample"), name="ported", output=str(root))
    call("inspect_drawable",project=project,item=0,texture=0)
    call("uv_template",project=project,item=0)
    call("verify_resource",source=str(root/"ported"))
    call("preview_item",project=project,item=0,texture=0,lod=0,entry=0)
    for target in ("altv","ragemp","single_player"):
        call("build_project",project=project,name=target,output=str(root),target=target)
    call("export_catalog",project=project,name="sample",destination=str(root/"catalog"))
    call("import_translations",project=project,name="sample",translations=str(root/"catalog"/"translations.json"),destination=str(root/"translations"))
    cases={"fivem":"sample","altv":"altv","ragemp":"ragemp","single_player":"single_player"}
    start=len(requests)
    for target,name in cases.items():
        call("preview_build",project=project,name=name,target=target)
    call("preview_build",project=project,name="sample",limit=1,offset=1)
    result = subprocess.run([exe, "--mcp"], input="\n".join(requests)+"\n", capture_output=True, text=True, timeout=60, check=True)
    replies = [json.loads(line) for line in result.stdout.splitlines()]
    assert len(replies) == len(requests),result.stderr
    tattoo_schema = next(tool for tool in replies[1]["result"]["tools"] if tool["name"] == "edit_tattoo")["inputSchema"]["properties"]
    assert tattoo_schema["apply_matching_facing"]["type"] == "boolean"
    assert tattoo_schema["apply_matching_update_group"]["type"] == "boolean"
    for i,reply in enumerate(replies):
        assert reply["id"] == i and not reply["result"].get("isError"), str(reply)[:500]
    assert base64.b64decode(replies[5]["result"]["content"][0]["data"]).startswith(b"\x89PNG")
    assert (root/"sample"/"fxmanifest.lua").is_file()
    item = json.loads(replies[8]["result"]["content"][0]["text"])["items"][0]
    assert (item["tags"], item["gender"], item["slot"]) == (["sample"], "male", "uppr")
    assert len(item["textures"]) == 1 and Path(item["textures"][0]).is_relative_to(revision)
    assert json.loads(Path(project).read_text())["items"][0]["tags"] == []
    assert (root/"thumbs"/"uppr_0000.png").read_bytes().startswith(b"\x89PNG")
    assert (root/"ported"/"fxmanifest.lua").read_bytes() == (root/"sample"/"fxmanifest.lua").read_bytes()
    stats=json.loads(replies[11]["result"]["content"][0]["text"])
    assert stats["vertices"]>0 and stats["entries"] and 0 in stats["lods"]
    assert [row["level"] for row in stats["lod_stats"]] == stats["lods"]
    assert stats["lod_stats"][0]["vertices"] == stats["vertices"]
    assert stats["lod_stats"][0]["triangles"] == stats["triangles"]
    for i in (12,14):
        assert base64.b64decode(replies[i]["result"]["content"][0]["data"]).startswith(b"\x89PNG")
    report=json.loads(replies[13]["result"]["content"][0]["text"])
    assert report["valid"] and report["collections"]==1, report
    if "--manifest-calls" in sys.argv:
        def reviewed_port(tool, **options):
            batch = [
                dict(jsonrpc="2.0", id=0, method="initialize", params=dict(protocolVersion="2025-06-18")),
                dict(jsonrpc="2.0", id=1, method="tools/call", params=dict(name=tool,
                     arguments=dict(source=str(root/"sample"), name="reviewed", **options))),
            ]
            proc = subprocess.run([exe, "--mcp"], input="\n".join(map(json.dumps, batch))+"\n",
                                  capture_output=True, text=True, timeout=60, check=True)
            return json.loads(proc.stdout.splitlines()[-1])["result"]

        review = json.loads(reviewed_port("preview_port", review=True, limit=1)["content"][0]["text"])
        assert review["next_offset"] == 1 and len(review["review_id"]) == 64
        texture = next((root/"sample"/"stream").rglob("*.ytd"))
        assert review["files"][0]["path"] != texture.relative_to(root/"sample").as_posix()
        original = texture.read_bytes()
        texture.write_bytes(original[:-1] + bytes([original[-1] ^ 1]))
        args = dict(output=str(root), review_id=review["review_id"])
        failed = reviewed_port("port_resource", **args)
        assert failed.get("isError") and "changed" in failed["content"][0]["text"], failed
        assert not (root/"reviewed").exists()
        texture.write_bytes(original)
        published = reviewed_port("port_resource", **args)
        assert not published.get("isError"), published
        assert (root/"reviewed"/texture.relative_to(root/"sample")).read_bytes() == original
        print("Reviewed port caught an equal-size off-page texture edit and accepted restored bytes")
    if "--manifest-calls" in sys.argv or "--manifest-glob" in sys.argv:
        import re
        manifest = root/"sample"/"fxmanifest.lua"
        rewritten, count = re.subn(
            r"data_file 'SHOP_PED_APPAREL_META_FILE' '([^']+)'",
            r"data_file('SHOP_PED_APPAREL_META_FILE',\n    [=[\1]=])",
            manifest.read_text())
        assert count == 1
        if "--manifest-glob" in sys.argv:
            rewritten, count = re.subn(r"\[=\[[^\]]+\.meta\]=\]", "[=[mp_f_*.meta]=]", rewritten)
            assert count == 1
        rewritten = ("author('Atelier')\nversion '3.2'\ndescription [=[Winter collection\nSecond line]=]\n" + rewritten)
        manifest.write_text(rewritten, encoding="utf8")
        archive_path = shutil.make_archive(str(root/"clothes"), "zip", manifest.parent)
        requests.clear()
        send("initialize", protocolVersion="2025-06-18")
        call("port_resource", source=str(manifest.parent), name="static_calls", output=str(root))
        copied = root/"static_calls"
        call("verify_resource", source=str(copied))
        call("import_project", source=str(copied), destination=str(root/"editable"), gender="female", addon=True)
        call("import_project_zip", source=archive_path, destination=str(root/"archive_import"))
        call("build_project", project=str(root/"editable"), name="private_check", output=str(root))
        run = subprocess.run([exe, "--mcp"], input="\n".join(requests)+"\n", capture_output=True,
                             text=True, timeout=60, check=True)
        responses = [json.loads(line)["result"] for line in run.stdout.splitlines()]
        assert len(responses)==6 and all(not r.get("isError") for r in responses),str(responses)[-700:]
        check = json.loads(responses[2]["content"][0]["text"])
        assert check["valid"] and check["collections"]==1,check
        assert manifest.read_bytes()==(copied/manifest.name).read_bytes()
        details = dict(title="", author="Atelier", version="3.2", notes="Winter collection\nSecond line")
        for folder_name in ("editable","archive_import"):
            file, = (root/folder_name).glob("*.vcloth")
            assert json.loads(file.read_bytes()).get("details")==details, folder_name
        rebuilt = (root/"private_check/fxmanifest.lua").read_bytes()
        assert b"Atelier" not in rebuilt and b"Winter collection" not in rebuilt
        print("Folder and ZIP retained static metadata, direct port preserved bytes and rebuild omitted private details")
        items = json.loads((root/"editable"/"pack.vcloth").read_text())["items"]
        assert len(items)==1 and items[0]["slot"]=="jbib" and len(items[0]["textures"])==1
        print("Real garment port, multiline manifest verification and editable reimport passed")
        mixed = copied / "fxmanifest.lua"
        mixed.write_text("name 'Wardrobe'\nui_page 'web/index.html'\n"
                         "files { 'web/index.html', 'web/*.js' }\n"
                         "client_script 'client.lua'\n" + rewritten, encoding="utf8")
        (copied/"client.lua").write_text("error('must never be run')", encoding="utf8")
        (copied/"web").mkdir()
        (copied/"web/index.html").write_text("wardrobe", encoding="utf8")
        requests.clear()
        send("initialize", protocolVersion="2025-06-18")
        editable = root/"mixed_editable"
        call("import_project", source=str(copied), destination=str(editable), gender="female", addon=True)
        call("port_resource", source=str(copied), name="mixed_port", output=str(root))
        run = subprocess.run([exe, "--mcp"], input="\n".join(requests)+"\n", capture_output=True,
                             text=True, timeout=60, check=True)
        responses = [json.loads(line)["result"] for line in run.stdout.splitlines()]
        assert len(responses)==3 and not responses[1].get("isError"),str(responses)[:500]
        assert responses[2].get("isError") and not (root/"mixed_port").exists()
        assert json.loads((editable/"pack.vcloth").read_text())["items"] == items
        assert json.loads((editable/"pack.vcloth").read_bytes())["details"] == dict(details,title="Wardrobe")
        assert not any(p.suffix in (".lua",".html",".js") for p in editable.rglob("*"))
        print("Editable mixed-resource import matched clothing-only items and excluded scripts and UI")
        if "--manifest-glob" in sys.argv:
            broken = rewritten.replace("mp_f_*.meta", "missing/*.meta")
            manifest.write_text(broken, encoding="utf8")
            requests.clear()
            send("initialize", protocolVersion="2025-06-18")
            args = dict(source=str(manifest.parent), name="missing_glob")
            call("preview_port", **args)
            call("preview_port_file", **args, file="fxmanifest.lua")
            call("port_resource", **args, output=str(root))
            run = subprocess.run([exe, "--mcp"], input="\n".join(requests)+"\n",
                                 capture_output=True, text=True, timeout=60, check=True)
            responses = [json.loads(line)["result"] for line in run.stdout.splitlines()]
            assert len(responses)==4
            for response in responses[1:]:
                assert response.get("isError") and "missing/*.meta" in response["content"][0]["text"], response
            assert not (root/"missing_glob").exists()
            print("Missing wildcard rejected by both previews and export before publication")
        sys.exit(0)
    assert (root/"altv"/"stream.toml").is_file()
    for target,layout in (("ragemp","client_packages/game_resources/dlcpacks"),("single_player","mods/update/x64/dlcpacks")):
        with (root/target/layout/target/"dlc.rpf").open("rb") as file:
            assert file.read(4)==b"7FPR"
    catalog=json.loads((root/"catalog"/"catalog.json").read_text())
    assert catalog[0]["collection"]=="sample" and catalog[0]["drawable"]==0
    assert (root/"catalog"/"labels-en.gxt2").read_bytes().startswith(b"2TXG")
    assert "en" in json.loads((root/"translations"/"pack.vcloth").read_text())["items"][0]["labels"]
    for i,(target,name) in enumerate(cases.items(),start):
        report=json.loads(replies[i]["result"]["content"][0]["text"])
        actual={p.relative_to(root/name).as_posix():(p.stat().st_size,hashlib.sha256(p.read_bytes()).hexdigest()) for p in (root/name).rglob("*") if p.is_file()}
        listed={f["path"]:(f["bytes"],f["sha256"]) for f in report["files"]}
        assert report["target"]==target and listed==actual,(target,listed,actual)
        assert report["file_count"]==len(actual) and report["next_offset"] is None
        assert report["total_bytes"]==sum(v[0] for v in actual.values())
    page=json.loads(replies[-1]["result"]["content"][0]["text"])
    full=json.loads(replies[start]["result"]["content"][0]["text"])
    assert page["files"]==full["files"][1:2] and page["next_offset"]==2
    called={json.loads(req)["params"].get("name") for req in requests}
    advertised={tool["name"] for tool in replies[1]["result"]["tools"]}
    assert len(advertised)==len(replies[1]["result"]["tools"]), "Duplicate MCP tool names"
    def backup_call(name,/,reject=False,**args):
        query=dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name=name,arguments=args))
        result=json.loads(subprocess.check_output([exe,"--mcp"],input=(json.dumps(query)+"\n").encode(),timeout=60))["result"]
        assert bool(result.get("isError"))==reject,str(result)[:450]
        if not reject:
            called.add(name)
            return json.loads(result["content"][0]["text"])
    checkpoint=root/"checkpoint"
    saved=backup_call("snapshot_project",project=str(dest),destination=str(checkpoint))
    assert Path(saved["project"])==checkpoint/"pack.vcloth"
    assert saved["count"]==len(json.loads((dest/"pack.vcloth").read_bytes())["items"])
    backup_call("snapshot_project",True,project=str(dest),destination=str(checkpoint))
    damaged_copy=root/"local-history"
    shutil.copytree(dest,damaged_copy)
    broken=damaged_copy/"pack.vcloth"
    snapshot=json.loads(broken.read_bytes())
    broken.write_bytes(b"damaged current manifest")
    history=damaged_copy/"pack.vcloth.history"
    history.mkdir()
    versions=[damaged_copy/"pack.vcloth.draft",damaged_copy/"pack.vcloth.bak",history/"vcloth-save-00000000000000000001.bak"]
    for depth,file in enumerate(versions):
        snapshot["items"][0]["tags"]=[f"backup-{depth}"]
        file.write_text(json.dumps(snapshot))
    entries=backup_call("list_project_backups",project=str(broken))["backups"]
    assert [entry["depth"] for entry in entries]==[0,1,2]
    for entry,file in zip(entries,versions):
        depth=entry["depth"]
        assert entry["sha256"]==hashlib.sha256(file.read_bytes()).hexdigest()
        assert entry["bytes"]==file.stat().st_size
        recovered=root/f"restored-{depth}"
        args=dict(project=str(broken),destination=str(recovered),depth=depth,sha256=entry["sha256"])
        backup_call("restore_project_backup",True,**dict(args,sha256="0"*64))
        assert not recovered.exists()
        output=backup_call("restore_project_backup",**args)
        backup_call("restore_project_backup",True,**args)
        row=json.loads(Path(output["project"]).read_bytes())["items"][0]
        assert row["tags"]==[f"backup-{depth}"]
        for relative in [row["model"],*row["textures"]]:
            assert not Path(relative).is_absolute() and (recovered/relative).is_file()
            assert (recovered/relative).resolve().is_relative_to(recovered.resolve())
    assert broken.read_bytes()==b"damaged current manifest"
    broken.unlink()
    assert backup_call("list_project_backups",project=str(damaged_copy))["backups"]==entries
    for entry,file in zip(entries,versions):
        depth=entry["depth"]
        output=backup_call("restore_project_backup",project=str(damaged_copy),
                           destination=str(root/f"orphan-{depth}"),depth=depth,sha256=entry["sha256"])
        assert json.loads(Path(output["project"]).read_bytes())["items"][0]["tags"]==[f"backup-{depth}"]
        assert not broken.exists()
        file.unlink()
    assert backup_call("list_project_backups",True,project=str(damaged_copy)) is None
    damaged_copy.rename(root/"moved-history")
    def stream_hashes(resource):
        stream=resource/"stream"
        return {p.relative_to(stream):hashlib.sha256(p.read_bytes()).digest()
                for p in stream.rglob("*") if p.is_file()}
    expected_stream=stream_hashes(root/"sample")
    assert {p.suffix.lower() for p in expected_stream} >= {".ydd",".ytd"}
    for entry in entries:
        depth=entry["depth"]
        restored=root/f"orphan-{depth}"
        build=root/f"rebuild-{depth}"
        build.mkdir()
        backup_call("build_project",project=str(restored),name="sample",output=str(build))
        verified=backup_call("verify_resource",source=str(build/"sample"))
        assert verified["valid"] and verified["collections"]==1,verified
        assert stream_hashes(build/"sample")==expected_stream,depth
    print("All three recovered projects rebuilt identical FiveM streams after moving the source folder")
    repacked=root/"repacked"
    source_hashes={p:hashlib.sha256(p.read_bytes()).digest() for p in dest.rglob("*") if p.is_file()}
    repack_args=dict(project=project,item=0,destination=str(repacked))
    repacked_file=Path(backup_call("repack_uv",**repack_args)["project"])
    backup_call("repack_uv",True,**repack_args)
    repacked_item=json.loads(repacked_file.read_bytes())["items"][0]
    assert (repacked/repacked_item["model"]).read_bytes()!=model.read_bytes()
    assert (repacked/repacked_item["textures"][0]).read_bytes()!=tex.read_bytes()
    assert source_hashes=={p:hashlib.sha256(p.read_bytes()).digest() for p in dest.rglob("*") if p.is_file()}
    backup_call("build_project",project=str(repacked_file),name="uvcopy",output=str(root))
    assert backup_call("verify_resource",source=str(root/"uvcopy"))["valid"]
    print("Repacked garment built a valid FiveM copy and preserved its source project")
    print("Recovered draft, previous and history-only folders without recreating a missing manifest")
    print("MCP draft, previous and archived saves recovered independently, stale digests and overwrites refused")
    outfit = root / "sample.voutfit"
    outfit_item = json.loads(Path(project).read_bytes())["items"][0]
    def outfit_asset(relative):
        path = dest / relative
        return dict(name=path.name, sha256=hashlib.sha256(path.read_bytes()).hexdigest())
    piece = {key: outfit_item[key] for key in ("source_group", "gender", "slot", "index", "suffix")}
    piece.update(model=outfit_asset(outfit_item["model"]),
                 texture=outfit_asset(outfit_item["textures"][0]))
    preset = dict(version=1, active=piece, marked=[], bodies=[],
                  camera=[0.6, -0.4, 2.0], wire=False, heel=False, hair=False, tint=False)
    def write_outfit(manifest):
        with zipfile.ZipFile(outfit, "w") as archive:
            archive.writestr("outfit.json", json.dumps(manifest))
            if manifest["bodies"]:
                archive.writestr("body-0.obj", "v -1 0 -1\nv 1 0 -1\nv 0 0 1\nvt 0.25 0.25\nf -3/1 -2/1 -1/1")
    write_outfit(preset)
    before = {path: path.read_bytes() for path in dest.rglob("*") if path.is_file()}
    saved_outfit = outfit.read_bytes()
    def outfit_preview(**arguments):
        query = dict(jsonrpc="2.0", id=1, method="tools/call",
                     params=dict(name="preview_outfit", arguments=dict(project=project, outfit=str(outfit), **arguments)))
        return json.loads(subprocess.check_output([exe, "--mcp"], input=(json.dumps(query)+"\n").encode(), timeout=90))["result"]
    for options, expected in [({}, 512), ({"size": 128}, 128), ({"size": 2048}, 2048)]:
        response = outfit_preview(**options)
        assert not response.get("isError"), str(response)[:450]
        content = response["content"][0]
        assert content["type"] == "image" and content["mimeType"] == "image/png"
        png = base64.b64decode(content["data"], validate=True)
        assert png.startswith(b"\x89PNG\r\n\x1a\n")
        assert struct.unpack_from(">II", png, 16) == (expected, expected)
        offset, compressed = 8, bytearray()
        while offset < len(png):
            length = struct.unpack_from(">I", png, offset)[0]
            if png[offset+4:offset+8] == b"IDAT":
                compressed.extend(png[offset+8:offset+8+length])
            offset += length + 12
        pixels = zlib.decompress(compressed)
        assert len(pixels) >= expected * expected * 3 and len(set(pixels)) > 8
    for size in (127, 2049):
        assert outfit_preview(size=size).get("isError")
    assert outfit.read_bytes() == saved_outfit
    def rendered(**options):
        reply=outfit_preview(**options)
        assert not reply.get("isError"), str(reply)[:320]
        return reply["content"][0]["data"]
    original=rendered()
    assert rendered(transparent=True)!=original
    write_outfit(dict(preset,pan=[0.15,0.0]))
    assert rendered()!=original
    write_outfit(dict(preset,bodies=["body-0.obj"]))
    assert rendered()!=original
    write_outfit(dict(preset,bodies=["body-0.obj"],hidden_bodies=[0]))
    assert rendered()==original
    write_outfit(dict(preset,active=dict(piece,model=dict(piece["model"],sha256="0"*64))))
    assert outfit_preview().get("isError")
    write_outfit(dict(preset, version=999))
    assert outfit_preview().get("isError")
    assert {path: path.read_bytes() for path in dest.rglob("*") if path.is_file()} == before
    def outfit_tool(tool_name, **arguments):
        query = dict(jsonrpc="2.0", id=1, method="tools/call",
                     params=dict(name=tool_name, arguments=arguments))
        response = json.loads(subprocess.check_output(
            [exe, "--mcp"], input=(json.dumps(query)+"\n").encode(), timeout=90))
        assert "error" not in response and response["id"] == query["id"], response
        return response["result"]
    from io import BytesIO
    from PIL import Image
    def check_framing(image, label):
        box = image.getchannel("A").getbbox()
        assert box, label
        margins = box[0], box[1], image.width-box[2], image.height-box[3]
        print(label, image.size, "garment margins", margins, flush=True)
        return min(margins) > 0 and abs(margins[0]-margins[2]) <= 3 and abs(margins[1]-margins[3]) <= 3
    fitted = []
    for width,height in [(256,512),(512,512),(512,256)]:
        reply = outfit_tool("preview_item",project=project,item=0,width=width,height=height)
        with Image.open(BytesIO(base64.b64decode(reply["content"][0]["data"]))) as image:
            assert image.size==(width,height)
            fitted.append(check_framing(image,"Item"))
    with Image.open(root/"thumbs"/"uppr_0000.png") as image:
        fitted.append(check_framing(image,"Thumbnail"))
    default_outfit=root/"default.voutfit"
    assert not outfit_tool("save_outfit",project=project,item=0,destination=str(default_outfit)).get("isError")
    reply=outfit_tool("preview_outfit",project=project,outfit=str(default_outfit),size=512,transparent=True)
    with Image.open(BytesIO(base64.b64decode(reply["content"][0]["data"]))) as image:
        fitted.append(check_framing(image,"Outfit"))
    assert all(fitted), "Default preview cropped or off center"
    with tempfile.TemporaryDirectory(dir=root) as private:
        look_root = Path(private)/"working"
        shutil.copytree(dest, look_root)
        look_project = str(look_root/"pack.vcloth")
        library = look_root/"pack.vcloth.outfits"
        assert backup_call("list_outfits", project=look_project) == dict(
            total=0, outfits=[], next_offset=None)
        assert not library.exists(), "Listing an empty library created a folder"
        library.mkdir()
        for name in ("Zulu", "alpha", "Bravo"):
            shutil.copyfile(default_outfit, library/f"{name}.voutfit")
        (library/"notes.txt").write_text("not an outfit")
        def look_snapshot():
            return {p: p.read_bytes() for p in look_root.rglob("*") if p.is_file()}
        saved_looks = look_snapshot()
        found = []
        for offset, expected, following in [(0, ["alpha", "Bravo"], 2), (2, ["Zulu"], None), (3, [], None)]:
            page = backup_call("list_outfits", project=look_project, offset=offset, limit=2)
            assert page["total"] == 3 and page["next_offset"] == following, page
            assert [row["name"] for row in page["outfits"]] == expected, page
            for row in page["outfits"]:
                assert Path(row["path"]) == library/f'{row["name"]}.voutfit'
                found.append(row)
        listed = outfit_tool("preview_outfit", project=look_project, outfit=found[-1]["path"],
                             size=512, transparent=True)
        assert not listed.get("isError"), str(listed)[:250]
        assert listed["content"][0]["data"] == reply["content"][0]["data"]
        assert look_snapshot() == saved_looks
        print("Empty and paged outfit listings preserved files and returned a directly usable preview path")
    duplicate = root/"report-copy"
    shutil.copytree(dest, duplicate)
    resources = [dict(project=project,name="sample"),dict(project=str(duplicate),name="SAMPLE")]
    def cross_report(**options):
        result=outfit_tool("resource_report",resources=resources,**options)
        assert not result.get("isError"),result
        return json.loads(result["content"][0]["text"])
    first=cross_report(limit=2)
    assert first["next_offset"]==2 and first["export_conflicts"]>2,first
    last=cross_report(offset=2)
    duplicates=first["duplicates"]+last["duplicates"]
    planned={d["name"] for d in duplicates if d["kind"] in ("streamed_model_name","streamed_texture_name")}
    actual={p.name for p in (root/"sample").rglob("*") if p.suffix in (".ydd",".ytd")}
    assert planned==actual,(planned,actual)
    resources[1]["name"]="different"
    independent=cross_report()
    assert independent["export_conflicts"]==0 and independent["shared_source_names"]==1,independent
    assert independent==cross_report(view="duplicates")
    assert outfit_tool("resource_report",resources=resources,view="unknown").get("isError")
    assets=cross_report(view="assets",limit=1)
    rows=assets["assets"]+cross_report(view="assets",offset=assets["next_offset"],limit=500)["assets"]
    assert len(rows)==assets["total"]==sum(p["assets"] for p in assets["projects"])
    for index,summary in enumerate(assets["projects"]):
        group=[r for r in rows if r["project_index"]==index]
        assert sum(r["bytes"] for r in group)==summary["total_bytes"]
        assert all(Path(r["path"]).stat().st_size==r["bytes"] for r in group)
    assert not cross_report(view="missing")["assets"]
    absent=Path(next(r["path"] for r in rows if r["project_index"]==1))
    assert absent.resolve().is_relative_to(duplicate.resolve())
    hidden=absent.with_name(absent.name+".test-hidden")
    absent.rename(hidden)
    try:
        missing=cross_report(view="missing")
        assert missing["total"]==1 and missing["next_offset"] is None
        row=missing["assets"][0]
        assert row["project_index"]==1 and row["error"] and row["bytes"] is None
        assert Path(row["path"])==absent
        assert not cross_report(view="missing",offset=1)["assets"]
        assert outfit_tool("inspect_project",project=str(duplicate)).get("isError")
    finally:
        hidden.rename(absent)
    probe=root/"missing_paths.vcloth"
    fixture=json.loads((duplicate/"pack.vcloth").read_bytes())
    for name in ("absent/subfolder/model.ydd", "absent/../model.ydd",str(absent.resolve())):
        fixture["items"][0]["model"]=name
        probe.write_text(json.dumps(fixture),encoding="utf8")
        reply=outfit_tool("resource_report",resources=[dict(project=str(probe))],view="missing")
        if name.startswith("absent/subfolder/"):
            assert not reply.get("isError"),reply
            rows=json.loads(reply["content"][0]["text"])["assets"]
            assert any(Path(row["path"])==root/name for row in rows)
        else:
            assert reply.get("isError"),reply
    assert outfit_tool("resource_report",resources=[resources[0],resources[0]]).get("isError")
    called.add("resource_report")
    print("Cross-project report matched FiveM filenames, distinct resources and pagination")
    created = root / "created.voutfit"
    save_args = dict(project=project, destination=str(created), item=0, texture=0,
                     camera=[0.6, -0.4, 2.0], pan=[0.15, 0.0], wire=True)
    response = outfit_tool("save_outfit", **save_args)
    assert not response.get("isError") and created.is_file(), str(response)[:450]
    created_bytes = created.read_bytes()
    turntable = root/"saved-outfit.gif"
    result = outfit_tool("export_outfit_turntable",project=project,outfit=str(created),destination=str(turntable))
    assert not result.get("isError"),result
    with Image.open(turntable) as gif:
        assert gif.size==(512,512) and gif.n_frames==60
    called.add("export_outfit_turntable")
    response = outfit_tool("preview_outfit", project=project, outfit=str(created), size=128)
    assert not response.get("isError"), str(response)[:450]
    assert base64.b64decode(response["content"][0]["data"]).startswith(b"\x89PNG")
    assert outfit_tool("save_outfit", **save_args).get("isError")
    assert created.read_bytes() == created_bytes
    layered = root / "outfit-layers"
    shutil.copytree(dest,layered)
    layered_file=layered/"pack.vcloth"
    data=json.loads(layered_file.read_bytes())
    data["items"].append(dict(data["items"][0],index=1,collection="outer"))
    layered_file.write_text(json.dumps(data),encoding="utf-8")
    preset_file=root/"layered.voutfit"
    response=outfit_tool("save_outfit",**dict(save_args,project=str(layered_file),
        destination=str(preset_file),layers=[dict(item=1,texture=0,hidden=True)],render_mode="Clay"))
    assert not response.get("isError"),str(response)[:400]
    with zipfile.ZipFile(preset_file) as archive:
        metadata=json.loads(archive.read("outfit.json"))
        assert metadata["marked"][0]["hidden"] and metadata["marked"][0]["collection"]=="outer"
        assert metadata["appearance"]["render_mode"]=="Clay"
    data["items"].reverse()
    layered_file.write_text(json.dumps(data),encoding="utf-8")
    response=outfit_tool("preview_outfit",project=str(layered_file),outfit=str(preset_file))
    assert not response.get("isError"),str(response)[:400]
    # Keep two visible, real garments so a reserved layer leaves something to render.
    available_preset = root/"available-layers.voutfit"
    response = outfit_tool("save_outfit", **dict(save_args, project=str(layered_file),
        item=0, destination=str(available_preset), layers=[dict(item=1, texture=0, hidden=False)]))
    assert not response.get("isError"), response
    library = layered/"pack.vcloth.outfits"
    library.mkdir()
    shutil.copyfile(available_preset, library/"layers.voutfit")
    for reservation in ("reserved_drawable", "reserved_textures"):
        fixture = json.loads(layered_file.read_bytes())
        fixture["items"][0][reservation] = True if reservation == "reserved_drawable" else [0]
        layered_file.write_text(json.dumps(fixture), encoding="utf8")
        snapshot = {p: p.read_bytes() for p in layered.rglob("*") if p.is_file()}
        preset_bytes = available_preset.read_bytes()
        page = backup_call("list_outfits", project=str(layered_file), include_gaps=True)
        row, = page["outfits"]
        assert row["garment_count"] == 2 and len(row["missing"]) == 1, row
        assert all(isinstance(label, str) and label for label in row["missing"]), row
        args = dict(project=str(layered_file), outfit=str(available_preset), size=128)
        assert outfit_tool("preview_outfit", **args).get("isError")
        partial = outfit_tool("preview_outfit", **args, available_only=True)
        assert not partial.get("isError"), partial
        with Image.open(BytesIO(base64.b64decode(partial["content"][0]["data"]))) as image:
            assert image.size == (128,128) and image.convert("RGB").getextrema()[0][0] != image.convert("RGB").getextrema()[0][1]
        if reservation == "reserved_drawable":
            partial_gif = root/"available-layers.gif"
            export = dict(project=str(layered_file), outfit=str(available_preset), destination=str(partial_gif))
            assert outfit_tool("export_outfit_turntable", **export).get("isError")
            assert not partial_gif.exists()
            result = outfit_tool("export_outfit_turntable", **export, available_only=True)
            assert not result.get("isError"), result
            with Image.open(partial_gif) as gif:
                assert gif.n_frames == 60 and gif.size == (512,512)
        assert snapshot == {p: p.read_bytes() for p in layered.rglob("*") if p.is_file()}
        assert available_preset.read_bytes() == preset_bytes
        del fixture["items"][0][reservation]
        layered_file.write_text(json.dumps(fixture), encoding="utf8")
    print("Missing garments and reserved textures reported, strict loads rejected, partial PNG and GIF preserved source files")
    for number, invalid in enumerate((dict(layers=[dict(item=0, texture=0, hidden=False)]),
                                      dict(texture=999), dict(camera=[0.0, 0.0]),
                                      dict(camera=[0.0, 0.0, -1.0]))):
        rejected = root / f"invalid-outfit-{number}.voutfit"
        assert outfit_tool("save_outfit", **dict(save_args, destination=str(rejected), **invalid)).get("isError")
        assert not rejected.exists()
    renamed = root / "renamed-outfit-project"
    shutil.copytree(dest, renamed)
    renamed_manifest = renamed / "pack.vcloth"
    renamed_data = json.loads(renamed_manifest.read_bytes())
    renamed_row = renamed_data["items"][0]
    for field, value in (("model", renamed_row["model"]), ("texture", renamed_row["textures"][0])):
        old_path = renamed / value
        new_path = old_path.with_name("renamed-" + old_path.name)
        old_path.rename(new_path)
        relative = new_path.relative_to(renamed).as_posix()
        if field == "model":
            renamed_row["model"] = relative
        else:
            renamed_row["textures"][0] = relative
    renamed_manifest.write_text(json.dumps(renamed_data), encoding="utf-8")
    response = outfit_tool("preview_outfit", project=str(renamed_manifest), outfit=str(created), size=128)
    assert not response.get("isError"), str(response)[:450]
    changed = renamed / renamed_row["textures"][0]
    changed.write_bytes(changed.read_bytes() + b"changed content")
    assert outfit_tool("preview_outfit", project=str(renamed_manifest), outfit=str(created)).get("isError")
    assert created.read_bytes() == created_bytes
    assert {path: path.read_bytes() for path in dest.rglob("*") if path.is_file()} == before
    called.add("save_outfit")
    print("MCP outfit creation, collision and argument rejection, renamed assets and content checks passed")
    called.add("preview_outfit")
    print("MCP outfit preview PNG dimensions, content, size bounds, invalid preset and read-only checks passed")
    damaged=root/"missing_texture"
    shutil.copytree(dest,damaged)
    manifest=damaged/"pack.vcloth"
    row=json.loads(manifest.read_bytes())["items"][0]
    existing=damaged/row["model"]
    missing=damaged/row["textures"][0]
    originals=(manifest.read_bytes(),existing.read_bytes(),missing.read_bytes())
    recovery=root/"recovery"
    recovery.mkdir()
    shutil.move(missing,recovery/missing.name)
    (recovery/existing.name).write_bytes(b"never replace a present model")
    repaired=root/"repaired"
    def repair_call(reject=False, **args):
        params=dict(name="repair_project",arguments=dict(project=str(damaged),source=str(recovery),**args))
        query=dict(jsonrpc="2.0",id=1,method="tools/call",params=params)
        result=json.loads(subprocess.check_output([exe,"--mcp"],input=(json.dumps(query)+"\n").encode(),timeout=90))["result"]
        assert bool(result.get("isError"))==reject,str(result)[:450]
        if not reject:
            called.add(params["name"])
            return json.loads(result["content"][0]["text"])
    preview=repair_call()
    assert preview["relinked"]==1 and preview["audit"]["valid"] and "project" not in preview
    conflict=recovery/"duplicate"
    conflict.mkdir()
    shutil.copy(recovery/missing.name,conflict/missing.name)
    repair_call(True,destination=str(repaired))
    assert not repaired.exists()
    (conflict/missing.name).unlink()
    models=root/"model backups"
    models.mkdir()
    repair_call(True,additional_sources=[str(conflict)])
    repair_call(True,additional_sources=[""])
    shutil.move(recovery/existing.name,models/"unrelated.ydd")
    shutil.move(existing,models/existing.name)
    split=root/"split_repair"
    repair_call(True,destination=str(split))
    assert not split.exists()
    shutil.copy(recovery/missing.name,models/missing.name.upper())
    repair_call(True,additional_sources=[str(models)],destination=str(split))
    assert not split.exists()
    (models/missing.name.upper()).unlink()
    assert repair_call(additional_sources=[str(models)])["relinked"]==2
    restored=repair_call(additional_sources=[str(models)],destination=str(split))
    split_row=json.loads(Path(restored["project"]).read_bytes())["items"][0]
    assert (split/split_row["model"]).read_bytes()==originals[1]
    assert (split/split_row["textures"][0]).read_bytes()==originals[2]
    assert manifest.read_bytes()==originals[0] and not existing.exists() and not missing.exists()
    shutil.move(models/existing.name,existing)
    print("Split-folder repair, overlap and cross-folder ambiguity checks passed")
    fixed=repair_call(destination=str(repaired))
    assert fixed["relinked"]==1
    repair_call(True,destination=str(repaired))
    assert not missing.exists() and (manifest.read_bytes(),existing.read_bytes())==originals[:2]
    recovery.rename(root/"offline_recovery")
    damaged.rename(root/"offline_original")
    restored=json.loads(Path(fixed["project"]).read_bytes())["items"][0]
    assert (repaired/restored["model"]).read_bytes()==originals[1]
    assert (repaired/restored["textures"][0]).read_bytes()==originals[2]
    def rebuild_repaired(path,name):
        query=dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name="build_project",arguments=dict(project=str(path),name=name,output=str(root))))
        reply=json.loads(subprocess.check_output([exe,"--mcp"],input=(json.dumps(query)+"\n").encode(),timeout=90))["result"]
        assert not reply.get("isError") and (root/name/"fxmanifest.lua").is_file(),str(reply)[:400]
    rebuild_repaired(repaired,"repaired_resource")
    shutil.copytree(dest,damaged)
    recovery.mkdir()
    managed_tree=damaged/"pack.vcloth.assets"
    shutil.move(managed_tree,recovery/managed_tree.name)
    mirror=repair_call(destination=str(root/"mirror_repair"))
    assert mirror["relinked"]==2 and mirror["audit"]["valid"]
    recovery.rename(root/"offline_mirror")
    rebuild_repaired(mirror["project"],"mirror_resource")
    print("MCP missing-only repair preview, ambiguous rejection, source preservation and managed copy passed")
    requests.clear()
    call("preview_port",source=str(root/"sample"),name="ported")
    call("export_project_zip",project=str(dest),destination=str(root/"work.zip"))
    call("import_project_zip",source=str(root/"work.zip"),destination=str(root/"unpacked"))
    call("inspect_project",project=str(root/"unpacked"))
    call("export_resource_zip",project=str(root/"unpacked"),destination=str(root/"resource.zip"),name="sample")
    replacement=root/"replaced"
    moved=root/"moved"
    alt=root/"alternate.ydd"
    second=root/"other.ytd"
    shutil.copy(model,alt)
    shutil.copy(tex,second)
    call("edit_project",project=str(dest),destination=str(replacement),item=0,
         replace_model=str(model),replace_texture={"index":0,"path":str(tex)},
         attach_alternate=str(alt),attach_texture=str(second))
    call("edit_project",project=str(replacement),destination=str(moved),item=0,
         move_texture={"from":1,"to":0},replace_alternate={"index":0,"path":str(alt)})
    call("inspect_project",project=str(moved))
    original = Path(revised).read_bytes()
    bulk = root / "bulk"
    call("bulk_edit_project", project=revised, destination=str(bulk), items=[0], add_tags=["studio"])
    call("compare_projects", project=revised, other=str(bulk))
    call("compare_projects", project=revised, other=str(revision))
    grzy = root / "grzy.json"
    migrated = root / "migrated"
    grzy.write_text(json.dumps({"ProjectName":"Summer collection","Tags":["Summer","Future","future"],"Groups":["Summer","Unused"],"Addons":[{"Name":"Summer","Drawables":[{
        "Tags":[" Summer ","summer","hides-hair"],"Audio":"cloth_default","SelectedFlags":[{"Value":512,"IsSelected":True}],"TypeName":"jbib","SexName":"female","Number":0,"FilePath":str(root/"former"/model.name),
        "Textures":[{"FilePath":str(root/"former"/tex.name),"Number":0}]}]}]}))
    call("import_grzy_project",source=str(grzy),root=str(source),destination=str(migrated),relocate=True)
    call("inspect_project",project=str(migrated))
    durty_assets=root/"durty-assets"
    durty_assets.mkdir()
    shutil.copy(model,durty_assets/"model.ydd")
    shutil.copy(tex,durty_assets/"diffuse.ytd")
    durty=root/"durty-managed"
    call("inspect_durty_project",source=str(Path(__file__).resolve().parent/"fixtures"/"shirt.dctproj"))
    reserved=root/"reserved"
    call("import_durty_project",source=str(Path(__file__).resolve().parent/"fixtures"/"reserved.dctproj"),
         root=str(durty_assets),destination=str(reserved))
    dct_index=len(requests)
    call("import_durty_project",source=str(Path(__file__).resolve().parent/"fixtures"/"shirt.dctproj"),
         root=str(durty_assets),destination=str(durty))
    call("inspect_project",project=str(durty))
    extract=root/"extract"
    selection=root/"collection.json"
    embedded=Path(os.environ.get("VCLOTH_REPLACE_SAMPLE",model))
    shutil.copy(embedded,durty_assets/"embedded.ydd")
    selection.write_text(json.dumps({"Addons":[{"Name":"Copies","Drawables":[
        dict(TypeName="jbib",SexName="female",Number=n,FilePath="embedded.ydd",
             FirstPersonPath="embedded.ydd",Textures=[dict(FilePath="diffuse.ytd",Number=0,DisplayName=f"Été {n}")])
        for n in range(3)]}]}))
    call("import_grzy_project",source=str(selection),root=str(durty_assets),destination=str(extract))
    extraction_index=len(requests)
    for ext in ("dds","png"):
        call("export_textures",project=str(extract),destination=str(root/ext),items=[2,0],format=ext)
    models_index=len(requests)
    call("export_models",project=str(extract),destination=str(root/"models"),items=[2,0])
    dictionaries_index=len(requests)
    call("export_textures",project=str(extract),destination=str(root/"dictionaries"),items=[2,0],format="ytd")
    originals_index = len(requests)
    call("export_models", project=str(extract), destination=str(root/"originals"),
         items=[2,0], include_related=True)
    project_details_index=len(requests)
    detailed=root/"with-details"
    call("set_project_details",project=str(migrated),destination=str(detailed),author="Example",version="1.2",notes="A\r\nB")
    call("inspect_project",project=str(detailed),offset=0,limit=1)
    merge_index=len(requests)
    merged=root/"combined"
    call("merge_projects",project=str(extract),other=str(extract),destination=str(merged))
    call("inspect_project",project=str(merged))
    zip_merge_index=len(requests)
    for archive in ("work","resource"):
        target=root/(archive+"_merged")
        call("merge_projects",project=str(dest),other=str(root/(archive+".zip")),destination=str(target))
        call("inspect_project",project=str(target))
    direct_index=len(requests)
    durty_save=Path(__file__).resolve().parent/"fixtures"/"shirt.dctproj"
    for incoming,assets in [(durty_save,durty_assets),(grzy,source)]:
        target=root/(incoming.stem+"_direct")
        call("merge_projects",project=str(dest),other=str(incoming),root=str(assets),destination=str(target),relocate=True)
        call("inspect_project",project=str(target))
    selected_index=len(requests)
    pair=root/"work_merged"
    call("check_project",project=str(pair),items=[1])
    call("preview_build",project=str(pair),items=[1],name="selected")
    call("preview_file",project=str(pair),items=[1],name="selected",file="fxmanifest.lua")
    call("build_project",project=str(pair),items=[1],name="selected",output=str(root))
    archive_selection=len(requests)
    call("export_project_zip",project=str(pair),items=[1],destination=str(root/"selection.zip"))
    call("export_resource_zip",project=str(pair),items=[1],name="selected",destination=str(root/"selection_resource.zip"))
    call("import_project_zip",source=str(root/"selection.zip"),destination=str(root/"reopened_selection"))
    dual_index=len(requests)
    other_edition=root/"counterparts"
    other_edition.mkdir()
    for asset in (model,tex):
        shutil.copy(asset,other_edition/asset.name)
    dual=dict(project=str(pair),items=[1],name="twins",enhanced_folder=str(other_edition))
    call("preview_build",**dual)
    call("preview_file",**dual,file="Enhanced/twins/fxmanifest.lua")
    call("build_project",**dual,output=str(root))
    call("export_resource_zip",**dual,destination=str(root/"twins.zip"))
    recovered=root/"paired_import"
    call("import_project_zip",source=str(root/"twins.zip"),destination=str(recovered))
    call("export_resource_zip",project=str(recovered),name="twins",enhanced_folder=str(recovered/"Enhanced"),destination=str(root/"rebuilt.zip"))
    paired_merge_index=len(requests)
    second_zip=root/"another.zip"
    call("export_resource_zip",project=str(pair),items=[0],name="another",enhanced_folder=str(other_edition),destination=str(second_zip))
    joined=root/"paired_merge"
    call("merge_projects",project=str(recovered),other=str(second_zip),destination=str(joined))
    call("export_resource_zip",project=str(joined),name="joined",enhanced_folder=str(joined/"Enhanced"),destination=str(root/"joined.zip"))
    call("merge_projects",project=str(dest),other=str(second_zip),destination=str(root/"partial"))
    editable_index=len(requests)
    for label,opts in [("entire",{}),("picked",{"items":[1]})]:
        call("export_project_zip",project=str(joined),destination=str(root/(label+".zip")),**opts)
        call("import_project_zip",source=str(root/(label+".zip")),destination=str(root/label))
        call("export_resource_zip",project=str(root/label),name="joined",enhanced_folder=str(root/label/"Enhanced"),destination=str(root/(label+"_build.zip")))
    call("merge_projects",project=str(recovered),other=str(root/"picked.zip"),destination=str(root/"editable_merge"))
    ink_png, ink_ytd = create_ink(root)
    first_ink,second_ink=root/"inkproject",root/"movedink"
    call("edit_tattoo",destination=str(first_ink),png=str(ink_png),template=str(ink_ytd),name="arm_ink",zone="LeftArm",female=True,collection="shared_designs",shop_id=412,uses_tint_color=True,facing="TATTOO_BACK",update_group="ARM_LEFT_UPPER")
    call("edit_tattoo",project=str(first_ink),destination=str(second_ink),tattoo=0,position=[0.25,0.75],cost=325,rotation=45)
    call("edit_tattoo",project=str(second_ink),destination=str(root/"pairink"),png=str(ink_png),template=str(ink_ytd),name="arm_two",zone="RightArm",female=True,collection="shared_designs",shop_id=413)
    call("build_project",project=str(root/"pairink"),output=str(root),name="inkexport")
    call("edit_tattoo",project=str(dest),destination=str(root/"combinedink"),name="leg_ink",zone="LeftLeg",png=str(ink_png),template=str(ink_ytd))
    call("edit_tattoo",project=str(root/"combinedink"),destination=str(root/"withoutink"),tattoo=0,remove=True)
    call("import_project",source=str(root/"inkexport"),destination=str(root/"backink"),gender="male",addon=True)
    call("export_resource_zip",project=str(root/"combinedink"),name="mixed",destination=str(root/"mixedink.zip"))
    call("import_project_zip",source=str(root/"mixedink.zip"),destination=str(root/"backmixed"))
    call("edit_tattoo",destination=str(root/"otherink"),png=str(ink_png),template=str(ink_ytd),name="arm_ink",collection="other_set",shop_id=421)
    call("merge_projects",project=str(first_ink),other=str(root/"otherink"),destination=str(root/"mergedink"))
    call("build_project",project=str(root/"mergedink"),output=str(root),name="inksets")
    call("import_project",source=str(root/"inksets"),destination=str(root/"importedsets"),gender="male",addon=True)
    call("export_catalog",project=str(root/"importedsets"),name="inksets",destination=str(root/"inklabels"))
    call("reserve_slots",project=project,destination=str(root/"slots"),keep_ids_on_remove=True,fill_reserved_ids=True,append_drawables=[0],textures=[dict(item=0,texture=0,append=True)])
    call("edit_project",project=str(root/"slots"),destination=str(root/"cleared"),item=0,detach_texture=0)
    call("edit_project",project=str(root/"cleared"),destination=str(root/"refill"),item=0,attach_texture=str(tex))
    call("reserve_slots",project=str(root/"refill"),destination=str(root/"emptyids"),clear_drawables=[0,1])
    call("bulk_edit_project",project=str(root/"slots"),destination=str(root/"shopbatch"),items=[0,1],shop=dict(price=725,store="CLO_SHOP_HIGH",restrictions=["ALLOW_TIES"]))
    call("create_project",template=str(dest),destination=str(root/"empty_setup"),title="New wardrobe",review_duplicates=True,auto_compress_imports=True,disable_draft_autosave=True,tattoo_outputs=["esx"])
    overlays=root/"face_input"
    from makeup_fixture import create_overlays
    create_overlays(overlays)
    call("makeup_folder",action="extract",source=str(overlays),destination=str(root/"artwork"))
    call("makeup_folder",action="build",source=str(root/"artwork"),destination=str(root/"faces"))
    dualfaces = root/"dual_faces"
    shutil.copytree(other_edition,dualfaces)
    for face in overlays.glob("*.ytd"):
        shutil.copy(face,dualfaces/face.name)
    call("edit_makeup",project=str(dest),folder=str(root/"faces"),destination=str(root/"outfitface"))
    for platform in ("altv","ragemp","single_player"):
        call("build_project",project=str(root/"outfitface"),name="mixed_"+platform,output=str(root),target=platform)
    call("build_project",project=str(root/"outfitface"),output=str(root),name="pairedface",enhanced_folder=str(dualfaces))
    call("port_resource",source=str(root/"pairedface"),output=str(root),name="bothmoved")
    call("import_project",source=str(root/"pairedface"),destination=str(root/"faceagain"),gender="female",addon=True)
    call("build_project",project=str(root/"faceagain"),output=str(root/"checkface"),name="pairedface",enhanced_folder=str(root/"faceagain/Enhanced/stream"))
    call("edit_makeup",project=str(root/"combinedink"),folder=str(root/"faces"),destination=str(root/"faceproject"))
    call("build_project",project=str(root/"faceproject"),output=str(root),name="clothtattooface")
    call("edit_tattoo",destination=str(root/"badgeproject"),png=str(ink_png),template=str(ink_ytd),name="studio_badge",badge=True)
    call("build_project",project=str(root/"badgeproject"),output=str(root),name="badgeref")
    for tattoo_target in ("altv", "ragemp", "single_player"):
        call("build_project",project=str(root/"badgeproject"),output=str(root),name="badge_"+tattoo_target,target=tattoo_target)
        for tattoo_project, tattoo_prefix in ((root/"pairink", "inkonly_"), (root/"faceproject", "inkmixed_")):
            call("build_project",project=str(tattoo_project),output=str(root),name=tattoo_prefix+tattoo_target,target=tattoo_target)
    call("import_project",source=str(root/"clothtattooface"),destination=str(root/"mixedface"),gender="male",addon=True)
    call("edit_tattoo",project=str(root/"backink"),destination=str(root/"zonechange"),tattoo=0,zone="Head")
    call("list_switches",project=str(moved))
    integration_start = len(requests)
    history_dir=root/"group-history"
    backup_dir=root/"save-backups"
    backup_dir.mkdir()
    backup_file=backup_dir/"autosave.20261219-120000-000.json"
    shutil.copy(grzy,backup_file)
    call("list_durty_backups",source=str(root))
    call("list_grzy_backups",source=str(root))
    call("inspect_grzy_project",source=str(backup_file))
    call("list_garment_groups",project=str(migrated))
    call("list_garment_tags",project=str(migrated))
    group_copy=root/"group-copy"
    call("rename_garment_group",project=str(migrated),group="Summer",new_name="Holiday",destination=str(group_copy))
    call("publish_project_revision",project=str(group_copy/"pack.vcloth"),root=str(history_dir),expected=0)
    call("list_project_revisions",root=str(history_dir))
    call("checkout_project_revision",root=str(history_dir),destination=str(root/"group-checkout"))
    gif_path=root/"rotation.gif"
    call("export_turntable",project=str(migrated),item=0,destination=str(gif_path))
    call("recover_durty_audio",project=str(migrated),source=str(root/"sample"))
    call("recover_durty_flags",project=str(migrated),source=str(root/"sample"))
    seed=root/"duplicate-seed"
    seed.mkdir()
    rows=[]
    for n in range(2):
        shutil.copy(model,seed/f"model{n}.ydd")
        shutil.copy(tex,seed/f"tex{n}.ytd")
        rows.append(dict(model=f"model{n}.ydd",slot="jbib",gender="female",suffix="u",
                         index=n,textures=[f"tex{n}.ytd"],tags=[f"row-{n}"]))
    (seed/"pack.vcloth").write_text(json.dumps(dict(addon=True,items=rows)))
    seed_bytes={p.name:p.read_bytes() for p in seed.iterdir()}
    merge_preview=backup_call("preview_duplicate_merge",project=str(seed),items=[0,1],keep=1)
    assert merge_preview["mapping_count"]==2 and merge_preview["next_offset"] is None
    assert {p.name:p.read_bytes() for p in seed.iterdir()}==seed_bytes
    call("merge_duplicate_models",project=str(seed),items=[0,1],keep=1,destination=str(root/"group-duplicates"))
    previews = len(requests)
    for offset in (0, 16):
        call("preview_port_file", source=str(root/"sample"), name="ported",
             file="fxmanifest.lua", offset=offset, limit=16)
    for i,(target,name) in enumerate(cases.items(),start):
        listed=json.loads(replies[i]["result"]["content"][0]["text"])["files"]
        for f in listed:
            call("preview_file",project=str(dest),name=name,target=target,file=f["path"],limit=256)
    encoding_source = {p: p.read_bytes() for p in dest.rglob("*") if p.is_file()}
    encoded = root / "texture-encoding"
    response = outfit_tool("set_texture_encoding", project=project, destination=str(encoded),
                           items=[0], texture=0, auto_compress=False,
                           compression="Dxt3", dimensions=[16, 8], mip_levels=2)
    assert not response.get("isError"), str(response)[:450]
    response = outfit_tool("build_project", project=str(encoded), name="encoded", output=str(root))
    assert not response.get("isError"), str(response)[:450]
    dictionaries = list((root / "encoded").rglob("*.ytd"))
    assert len(dictionaries) == 1
    binary = dictionaries[0].read_bytes()
    assert binary[:4] == b"RSC7"
    decoded = zlib.decompress(binary[16:], -15)
    def virtual_offset(at):
        return struct.unpack_from("<Q",decoded,at)[0] - 0x50000000
    count = struct.unpack_from("<H",decoded,56)[0]
    assert count > 0
    for slot in range(count):
        descriptor = virtual_offset(virtual_offset(48)+8*slot)
        assert decoded[descriptor+88:descriptor+92] == b"DXT3"
        assert struct.unpack_from("<HH", decoded, descriptor+80) == (16,8)
        assert decoded[descriptor+93] == 2
    reset = root / "texture-encoding-reset"
    response = outfit_tool("set_texture_encoding", project=str(encoded), destination=str(reset),
                           items=[0], texture=0, reset=True)
    assert not response.get("isError"), str(response)[:450]
    assert not json.loads((reset/"pack.vcloth").read_bytes())["items"][0].get("build_ytd_encoding")
    invalid_encoding = [
        (dict(items=[]), "Choose one or more distinct garments"),
        (dict(items=[999]), "Unknown garment 999"),
        (dict(items=[0,999]), "Unknown garment 999"),
        (dict(items=[0,0]), "Choose one or more distinct garments"),
        (dict(limit=4096), "Limit must be 0, 512, 1024 or 2048"),
        (dict(texture=999), "Garment 0 has no variation 999"),
        (dict(compression="DXT3"), "unknown variant `DXT3`"),
        (dict(dimensions=[0, 8]), "Expected dimensions from 1 to 4096"),
        (dict(dimensions=[16]), "invalid length 1, expected an array of length 2"),
        (dict(mip_levels=0), "Expected 1 to 15 mip levels"),
        (dict(mip_levels=16), "Expected 1 to 15 mip levels"),
        (dict(reset=True, compression="Dxt1"), "Reset cannot be combined with new encoding values"),
        (dict(embedded="missing", texture=0), "Choose a variation or an embedded texture"),
        (dict(embedded="missing", compression="Bc5"), "Missing embedded texture missing on garment 0"),
    ]
    for number, (invalid, reason) in enumerate(invalid_encoding):
        rejected = root / f"invalid-encoding-{number}"
        arguments = dict(project=project, destination=str(rejected), items=[0], compression="Dxt3")
        if "embedded" not in invalid:
            arguments["texture"] = 0
        arguments.update(invalid)
        response = outfit_tool("set_texture_encoding", **arguments)
        assert response.get("isError") is True and reason in response["content"][0]["text"], (invalid, response)
        assert not rejected.exists()
    assert encoding_source == {p: p.read_bytes() for p in dest.rglob("*") if p.is_file()}
    for number, (arguments, reason) in enumerate((
        (dict(auto_compress=True), "missing field `items`"),
        (dict(items=[0], texture=0), "Choose a texture export setting"),
    )):
        rejected = root / f"invalid-encoding-required-{number}"
        response = outfit_tool("set_texture_encoding", project=project,
                               destination=str(rejected), **arguments)
        assert response.get("isError") is True and reason in response["content"][0]["text"], response
        assert not rejected.exists()
    called.add("set_texture_encoding")
    print("Texture encoding revision, exported YTD format/dimensions/mips, reset and invalid arguments passed.")
    result=subprocess.run([exe,"--mcp"],input="\n".join(requests)+"\n",capture_output=True,text=True,timeout=90,check=True)
    batch=[json.loads(line) for line in result.stdout.splitlines()]
    assert len(batch)==len(requests),result.stderr
    payload=[]
    for i,reply in enumerate(batch):
        assert reply["id"]==i and not reply["result"].get("isError"),str(reply)[:500]
        payload.append(json.loads(reply["result"]["content"][0]["text"]))
    called.update(json.loads(req)["params"]["name"] for req in requests)
    applied_merge=json.loads(Path(payload[previews-1]["impact"]).read_bytes())
    assert applied_merge["mappings"]==merge_preview["impact"]["mappings"]
    assert {p.name:p.read_bytes() for p in seed.iterdir()}==seed_bytes
    original_catalog=(migrated/"pack.vcloth").read_bytes()
    original_shop = (durty/"pack.vcloth").read_bytes()
    import xml.etree.ElementTree as ET
    shop_source = root/"shop-source"
    backup_call("bulk_edit_project", project=str(durty), destination=str(shop_source),
                items=[0], shop=dict(price=725, store="CLO_SHOP_HIGH", restrictions=["ALLOW_TIES"]))
    backup_call("build_project", project=str(shop_source), output=str(root), name="shopreference")
    shop_reference = root/"shopreference"
    original_item, = json.loads(original_shop)["items"]
    assert original_item["durty_origin"]
    assert not original_item.get("shop_entries")
    recovery_args = dict(project=str(durty), source=str(shop_reference))
    preview = backup_call("recover_durty_shop", **recovery_args)
    assert preview["report"]["matched"] == 1 and preview["report"]["conflicts"] == 0
    assert preview["report"]["changes"] == [dict(item=0, variation=0, price=725,
        store="CLO_SHOP_HIGH", restrictions=["ALLOW_TIES"])], preview
    assert "project" not in preview
    assert (durty/"pack.vcloth").read_bytes() == original_shop

    existing_shop = root/"existing-shop"
    backup_call("bulk_edit_project", project=str(durty), destination=str(existing_shop),
                items=[0], shop=dict(price=450, store="CLO_SHOP_LOW"))
    existing_manifest = (existing_shop/"pack.vcloth").read_bytes()
    for shop_input, expected in ((durty, ("725", "CLO_SHOP_HIGH", ["ALLOW_TIES"])),
                                 (existing_shop, ("450", "CLO_SHOP_LOW", ["ALLOW_TIES"]))):
        target = root/f"recovered-shop-{shop_input.name}"
        recovered_shop = backup_call("recover_durty_shop", project=str(shop_input),
                                     source=str(shop_reference), destination=str(target))
        assert recovered_shop["report"]["conflicts"] == 0
        assert recovered_shop["report"]["matched"] == 1
        manifest = target/"pack.vcloth"
        assert Path(recovered_shop["project"]) == manifest
        item, = json.loads(manifest.read_bytes())["items"]
        listing = ET.fromstring(item["shop_entries"]["0"])
        assert (listing.find("cost").get("value"), listing.findtext("eShopEnum"),
                [tag.text for tag in listing.findall("restrictionTags/Item")]) == expected
        assert item["durty_origin"] == original_item["durty_origin"]
        repeated = backup_call("recover_durty_shop", project=str(target), source=str(shop_reference))
        assert repeated["report"]["matched"] == 0 and not repeated["report"]["changes"]
        for asset in [item["model"], *item["textures"]]:
            assert (manifest.parent/asset).is_file()
    assert (existing_shop/"pack.vcloth").read_bytes() == existing_manifest
    assert (durty/"pack.vcloth").read_bytes() == original_shop

    different_texture = root/"different-shop-texture"
    shutil.copytree(durty, different_texture)
    variation = different_texture/original_item["textures"][0]
    variation.write_bytes(variation.read_bytes() + b"\x00")
    mismatch_target = root/"unmatched-shop"
    mismatch = backup_call("recover_durty_shop", project=str(different_texture),
                           source=str(shop_reference), destination=str(mismatch_target))
    assert mismatch["report"]["matched"] == mismatch["report"]["conflicts"] == 0
    assert "project" not in mismatch and not mismatch_target.exists()
    references = root/"shop-conflicts"
    references.mkdir()
    shutil.copytree(shop_reference, references/"first")
    backup_call("build_project", project=str(existing_shop), output=str(references), name="second")
    conflict = backup_call("recover_durty_shop", project=str(durty), source=str(references))
    assert conflict["report"]["conflicts"] == 1 and not conflict["report"]["changes"], conflict
    print("Shop recovery verified preview, copy, existing values, repeat, texture mismatch and conflicts")
    def revise_catalog(tool,source,label,reject=False,**options):
        target=root/("catalog-"+label)
        response=outfit_tool(tool,project=str(source),destination=str(target),**options)
        assert bool(response.get("isError"))==reject,response
        if reject:
            assert not target.exists()
            return
        called.add(tool)
        return target,json.loads((target/"pack.vcloth").read_bytes())
    a,one=revise_catalog("create_garment_group",migrated,"group",group=" Winter ")
    assert "Winter" in one["catalog_groups"]
    b,two=revise_catalog("create_garment_tag",a,"tag",tag="New arrivals")
    assert "New arrivals" in two["catalog_tags"]
    c,three=revise_catalog("rename_garment_tag",b,"merge",tag="summer",new_name="grzy hides-hair")
    assert three["items"][0]["tags"]==["grzy hides-hair"]
    d,four=revise_catalog("rename_garment_tag",c,"unused",tag="future",new_name="Later")
    assert "Later" in four["catalog_tags"]
    _,five=revise_catalog("rename_garment_tag",d,"clear",tag="grzy hides-hair",new_name="")
    assert not five["items"][0].get("tags") and "grzy hides-hair" not in five["catalog_tags"]
    revise_catalog("create_garment_tag",b,"duplicate",True,tag="SUMMER")
    revise_catalog("create_garment_group",b,"duplicate-group",True,group="winter")
    revise_catalog("rename_garment_tag",b,"protected",True,tag="Summer",new_name="hides-hair")
    revise_catalog("rename_garment_tag",b,"unknown",True,tag="Missing",new_name="Winter")
    assert (migrated/"pack.vcloth").read_bytes()==original_catalog
    _, ruled=revise_catalog("set_tag_build_rule",b,"exclude",tag="Summer",remove_from_build=True)
    assert ruled["remove_from_build_tags"]==["Summer"]
    print("Managed catalog creation, merge, unused tag rename, removal and source preservation passed")
    for platform in ("altv","ragemp","single_player"):
        for face in (root/"faces/stream").glob("mp_fm_faov_*.ytd"):
            assert_makeup_target(root/("mixed_"+platform),platform,face.name,face.read_bytes())
    for tattoo_target in ("altv", "ragemp", "single_player"):
        for tattoo_prefix, tattoo_reference, stems in (("inkonly_", root/"inkexport", ["arm_ink","arm_two"]), ("inkmixed_", root/"clothtattooface", ["leg_ink"]),("badge_",root/"badgeref",["studio_badge"])):
            for stem in stems:
                tattoo_texture=tattoo_reference/"stream"/(stem+".ytd")
                assert_makeup_target(root/(tattoo_prefix+tattoo_target),tattoo_target,tattoo_texture.name,tattoo_texture.read_bytes(),tattoo=True,reference=tattoo_reference)
        for makeup_texture in (root/"faces/stream").glob("mp_fm_faov_*.ytd"):
            assert_makeup_target(root/("inkmixed_"+tattoo_target),tattoo_target,makeup_texture.name,makeup_texture.read_bytes())
    mixedface=json.loads((root/"mixedface/pack.vcloth").read_bytes())
    assert mixedface["items"] and mixedface["tattoos"] and mixedface["makeup"]
    for edition in ("Legacy","Enhanced"):
        edition_source=root/"pairedface"/edition/"pairedface"
        copied=root/"bothmoved"/edition/"bothmoved"
        for asset in edition_source.rglob("*"):
            if asset.is_file() and asset.suffix in {".lua",".ydd",".ytd",".yld",".ymt",".meta",".xml"}:
                assert asset.read_bytes()==(copied/asset.relative_to(edition_source)).read_bytes(),asset
    for folder in (root/"pairedface",root/"checkface/pairedface"):
        for edition,face_source in (("Legacy",root/"faces"),("Enhanced",overlays)):
            stream=folder/edition/"pairedface/stream"
            assert list(stream.rglob("*.ydd"))
            for face in face_source.rglob("mp_fm_faov_*.ytd"):
                assert (stream/face.name).read_bytes()==face.read_bytes()
    durty_history,backups,inspection,groups,tags,renamed,published,listed,checkout,gif,audio,flags,combined=payload[integration_start:previews]
    assert durty_history["backups"] == []
    assert Path(backups["backups"][0]["path"])==backup_file
    assert inspection["garments_page"][0]["group"]=="Summer"
    assert groups["groups"]==[dict(name="Summer",count=1),dict(name="Unused",count=0)] and renamed["count"]==1
    assert tags["tags"]==[dict(name=name,count=count,remove_from_build=False)
                         for name,count in (("Future",0),("grzy hides-hair",1),("Summer",1))],tags
    assert json.loads(Path(checkout["project"]).read_bytes())["catalog_groups"]==["Holiday","Unused"]
    assert published["revision"]==listed["latest"]==checkout["revision"]==1
    assert json.loads(Path(checkout["project"]).read_bytes())["items"][0]["source_group"]=="Holiday"
    assert gif["frames"]==60 and gif_path.read_bytes().startswith(b"GIF89a")
    assert audio["report"]["matched"]==flags["report"]["matched"]==0
    combined_row,=json.loads(Path(combined["project"]).read_bytes())["items"]
    assert combined_row["tags"]==["row-1","row-0"]
    for overlay in overlays.glob("*.ytd"):
        assert (root/"artwork"/overlay.with_suffix(".png").name).read_bytes().startswith(bytes.fromhex("89504e47"))
        assert (root/"faces/stream"/overlay.name).read_bytes()==overlay.read_bytes()
    setup=json.loads((root/"empty_setup"/"pack.vcloth").read_bytes())
    assert setup["review_duplicates"] is True
    assert setup["auto_compress_imports"] is True
    assert setup["disable_draft_autosave"] is True
    assert setup["tattoo_outputs"]==["esx"]
    assert setup["items"]==[] and setup["details"]["title"]=="New wardrobe"
    assert "ensure sample\n" in (root/"sample/INSTALL.md").read_text()
    with zipfile.ZipFile(root/"twins.zip") as z:
        guide=z.read("INSTALL.md").decode()
        assert "Legacy/twins" in guide and "Enhanced/twins" in guide and "ensure twins\n" in guide
    def rows(folder):
        return json.loads((root/folder/"pack.vcloth").read_bytes())["items"]
    changed=rows("shopbatch")
    assert list(changed[0]["shop_entries"])==["0"] and not changed[1].get("shop_entries")
    listing=ET.fromstring(changed[0]["shop_entries"]["0"])
    assert listing.find("cost").get("value")=="725" and listing.findtext("eShopEnum")=="CLO_SHOP_HIGH"
    assert listing.findtext("restrictionTags/Item")=="ALLOW_TIES"
    print("Bulk shop edit skipped reserved textures and drawables")
    assert rows("slots")[0]["reserved_textures"]==[1] and rows("slots")[1]["reserved_drawable"]
    assert rows("cleared")[0]["reserved_textures"]==[0,1]
    assert rows("refill")[0]["reserved_textures"]==[1]
    assert (root/"refill"/rows("refill")[0]["textures"][0]).read_bytes()==tex.read_bytes()
    assert len(rows("emptyids"))==2 and all(r["reserved_drawable"] for r in rows("emptyids"))
    print("MCP append, automatic keep, refill and bulk drawable reservations passed")
    first_design=json.loads((first_ink/"pack.vcloth").read_bytes())["tattoos"][0]
    moved_design=json.loads((second_ink/"pack.vcloth").read_bytes())["tattoos"][0]
    assert first_design["spec"]["position"]==[0.5,0.5]
    assert moved_design["spec"]["position"]==[0.25,0.75] and moved_design["spec"]["cost"]==325
    for key in ("png","template"):
        assert (second_ink/moved_design[key]).resolve().is_relative_to(second_ink)
        assert (second_ink/moved_design[key]).is_file()
    assert (root/"inkexport/stream/arm_ink.ytd").is_file()
    restored_ink=json.loads((root/"backink/pack.vcloth").read_bytes())["tattoos"][0]
    designs=json.loads((root/"backink/pack.vcloth").read_bytes())["tattoos"]
    assert [(d["spec"]["collection"],d["spec"]["shop_id"]) for d in designs]==[("shared_designs",412),("shared_designs",413)]
    assert restored_ink["spec"]["uses_tint_color"] and not designs[1]["spec"]["uses_tint_color"]
    assert restored_ink["spec"]["facing"]=="TATTOO_BACK"
    assert restored_ink["spec"]["update_group"]=="ARM_LEFT_UPPER"
    changed=json.loads((root/"zonechange/pack.vcloth").read_bytes())["tattoos"][0]["spec"]
    assert json.loads((root/"zonechange/pack.vcloth").read_bytes())["tattoos"][1]["spec"]==designs[1]["spec"]
    assert "facing" not in changed and "update_group" not in changed
    esx=(root/"inkexport/esx-tattooshop.lua.txt").read_text()
    tattoo_output_files={
        "xn_qb":{"AllTattoos.json"},
        "illenium":{"illenium-tattoos.lua.txt"},
        "esx":{"esx-tattooshop.lua.txt"},
        "rcore":{"rcoreAddonTattoos_vcloth.json","rcore-tattooNames.lua.txt"},
        "menyoo":{"PedDecalOverlays.xml"},
    }
    all_tattoo_output_files=set().union(*tattoo_output_files.values())
    for output_index, selected_outputs in enumerate((list(tattoo_output_files), ["rcore","esx"], [])):
        output_name="filteredink"+str(output_index)
        reply=outfit_tool("build_project",project=str(root/"pairink"),output=str(root),name=output_name,tattoo_outputs=selected_outputs)
        assert not reply.get("isError"), reply
        output_folder=root/output_name
        expected=set().union(*(tattoo_output_files[key] for key in selected_outputs))
        assert {filename for filename in all_tattoo_output_files if (output_folder/filename).is_file()}==expected
        assert (output_folder/"shop_tattoo.meta").read_bytes()==(root/"inkexport/shop_tattoo.meta").read_bytes()
        assert (output_folder/"stream/arm_ink.ytd").is_file()
        guide=(output_folder/"INSTALL.md").read_text()
        assert {f for f in all_tattoo_output_files if f in guide}==expected
        recovered_ink_folder=root/("recovered_ink_folder"+output_name)
        reply=outfit_tool("import_project",source=str(output_folder),destination=str(recovered_ink_folder),gender="male",addon=True)
        assert not reply.get("isError"), reply
        restored=json.loads((recovered_ink_folder/"pack.vcloth").read_bytes())
        assert set(restored.get("tattoo_outputs", tattoo_output_files))==set(selected_outputs), restored.keys()
    invalid_outputs = outfit_tool("build_project", project=str(root/"pairink"), output=str(root),
                                  name="invalidinkoutputs", tattoo_outputs=["unknown_shop"])
    assert invalid_outputs.get("isError") is True, invalid_outputs
    assert "unknown variant `unknown_shop`" in invalid_outputs["content"][0]["text"], invalid_outputs
    assert not (root/"invalidinkoutputs").exists()
    assert esx.count('value = "shared_designs"')==2
    if shutil.which("lua"):
        lua="Config={TattooList={},TattooCategories={}}\n"+(esx+"\n")*2+"assert(#Config.TattooList.shared_designs==2 and #Config.TattooCategories==1)"
        subprocess.run(["lua","-"],input=lua,text=True,check=True)
        print("ESX registered both tattoos in one collection without duplicates")
    for key in ("female","zone","position","scale","rotation","shop","cost"):
        assert restored_ink["spec"][key]==moved_design["spec"][key],key
    split_request=dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name="build_project",arguments=dict(project=str(root/"combinedink"),output=str(root),name="splitink",split_collections=True)))
    split_result=json.loads(subprocess.check_output([exe,"--mcp"],input=(json.dumps(split_request)+"\n").encode()))["result"]
    assert not split_result.get("isError"),split_result
    folders=list((root/"splitink").iterdir())
    assert len(folders)==2 and all((folder/"fxmanifest.lua").is_file() for folder in folders)
    assert any((root/"splitink"/"splitink_tattoos").rglob("*.ytd"))
    print("Mixed build published clothing and tattoos separately")
    def split_faces(project, name, **options):
        arguments = split_request["params"]["arguments"]
        arguments.update(project=str(root/project),name=name,**options)
        return json.loads(subprocess.check_output([exe,"--mcp"],input=(json.dumps(split_request)+"\n").encode(),timeout=60))["result"]
    result=split_faces("faceproject","splitart")
    assert not result.get("isError"),result
    art=root/"splitart"
    assert (art/"splitart_tattoos/fxmanifest.lua").is_file() and list(art.rglob("*.ydd"))
    def check_faces(folder, source):
        assert (folder/"fxmanifest.lua").is_file()
        faces={f.name:f.read_bytes() for f in source.rglob("mp_fm_faov_*.ytd")}
        assert faces and faces=={f.name:f.read_bytes() for f in (folder/"stream").rglob("*.ytd")}
        return len(faces)
    assert len(list(art.rglob("mp_fm_faov_*.ytd")))==check_faces(art/"splitart_makeup",root/"faces")
    result=split_faces("outfitface","bothart",enhanced_folder=str(dualfaces))
    assert not result.get("isError"),result
    both=root/"bothart"
    total=0
    for edition,files in (("Legacy",root/"faces"),("Enhanced",overlays)):
        total+=check_faces(both/"bothart_makeup"/edition/"bothart_makeup",files)
        assert list(both.glob("*/"+edition+"/**/*.ydd"))
    assert len(list(both.rglob("mp_fm_faov_*.ytd")))==total
    result=split_faces("outfitface","abortart",enhanced_folder=str(other_edition))
    assert result.get("isError") and "Missing Enhanced counterpart" in str(result) and not (root/"abortart").exists(),result
    print("Split makeup passed Legacy, paired editions and rollback on missing counterpart")
    def paired_ink_call(tool_name, **arguments):
        request=dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name=tool_name,arguments=arguments))
        return json.loads(subprocess.check_output([exe,"--mcp"],input=(json.dumps(request)+"\n").encode(),timeout=60))["result"]
    enhanced_ink=root/"enhanced_ink_input"
    shutil.copytree(other_edition,enhanced_ink)
    enhanced_ink_bytes={stem: ("Enhanced tattoo payload "+stem).encode()*3 for stem in ("arm_ink","arm_two","leg_ink","studio_badge")}
    for stem,content in enhanced_ink_bytes.items():
        (enhanced_ink/(stem+".ytd")).write_bytes(content)
    for ink_source,ink_name,ink_stems in (("pairink","pairedink",("arm_ink","arm_two")),("combinedink","pairedmixedink",("leg_ink",)),("badgeproject","pairedbadge",("studio_badge",))):
        ink_options=dict(project=str(root/ink_source),name=ink_name,enhanced_folder=str(enhanced_ink))
        ink_result=paired_ink_call("build_project",output=str(root),**ink_options)
        assert not ink_result.get("isError"),ink_result
        for stem in ink_stems:
            assert (root/ink_name/"Enhanced"/ink_name/"stream"/(stem+".ytd")).read_bytes()==enhanced_ink_bytes[stem]
            assert (root/ink_name/"Legacy"/ink_name/"stream"/(stem+".ytd")).read_bytes()!=enhanced_ink_bytes[stem]
        ink_import=root/(ink_name+"_paired_import")
        ink_result=paired_ink_call("import_project",source=str(root/ink_name),destination=str(ink_import),gender="female",addon=True)
        assert not ink_result.get("isError"),ink_result
        for archive_tool,archive_suffix in (("export_project_zip","editable"),("export_resource_zip","resource")):
            ink_archive=root/(ink_name+archive_suffix+".zip")
            archive_options=dict(ink_options)
            if archive_tool=="export_project_zip":
                archive_options=dict(project=str(ink_import))
            ink_result=paired_ink_call(archive_tool,destination=str(ink_archive),**archive_options)
            assert not ink_result.get("isError"),ink_result
            with zipfile.ZipFile(ink_archive) as ink_zip:
                for stem in ink_stems:
                    members=[member for member in ink_zip.namelist() if member.startswith("Enhanced/") and member.endswith("/"+stem+".ytd")]
                    assert len(members)==1 and ink_zip.read(members[0])==enhanced_ink_bytes[stem]
                    if archive_tool=="export_project_zip":
                        assert members[0].startswith("Enhanced/stream/")
            reopened_ink=root/(ink_name+archive_suffix+"_reopened")
            ink_result=paired_ink_call("import_project_zip",source=str(ink_archive),destination=str(reopened_ink))
            assert not ink_result.get("isError"),ink_result
            ink_result=paired_ink_call("build_project",project=str(reopened_ink),output=str(root/(ink_name+archive_suffix+"_rebuilt")),name=ink_name,enhanced_folder=str(reopened_ink/"Enhanced"))
            assert not ink_result.get("isError"),ink_result
            for stem in ink_stems:
                rebuilt_root=root/(ink_name+archive_suffix+"_rebuilt")/ink_name
                assert (rebuilt_root/"Enhanced"/ink_name/"stream"/(stem+".ytd")).read_bytes()==enhanced_ink_bytes[stem]
                assert (rebuilt_root/"Legacy"/ink_name/"stream"/(stem+".ytd")).read_bytes()!=enhanced_ink_bytes[stem]
            for ink_meta in (root/ink_name/"Legacy"/ink_name).glob("*.xml"):
                if ink_meta.name!="PedDecalOverlays.xml":
                    for ink_edition in ("Legacy","Enhanced"):
                        assert (rebuilt_root/ink_edition/ink_name/ink_meta.name).read_bytes()==ink_meta.read_bytes()
        ink_result=paired_ink_call("build_project",output=str(root),split_collections=True,**dict(ink_options,name=ink_name+"split"))
        assert not ink_result.get("isError"),ink_result
        for stem in ink_stems:
            split_matches=list((root/(ink_name+"split")).glob("**/Enhanced/**/"+stem+".ytd"))
            assert len(split_matches)==1 and split_matches[0].read_bytes()==enhanced_ink_bytes[stem]
    ink_result=paired_ink_call("build_project",project=str(root/"combinedink"),output=str(root),name="missingpairedink",enhanced_folder=str(other_edition),split_collections=True)
    assert ink_result.get("isError") and "Missing Enhanced counterpart" in str(ink_result) and not (root/"missingpairedink").exists(),ink_result
    print("Paired tattoo builds, archives, reimports and split rollback passed")
    mixed_file=next((root/"backmixed").glob("*.vcloth"))
    mixed=json.loads(mixed_file.read_bytes())
    assert len(mixed["items"])==len(mixed["tattoos"])==1
    assert mixed["tattoos"][0]["spec"]["zone"]=="LeftLeg"
    for key in ("png","template"):
        local=(mixed_file.parent/mixed["tattoos"][0][key]).resolve()
        assert local.is_file() and local.is_relative_to(mixed_file.parent)
    print("Tattoo-only folder and clothing plus tattoo ZIP reopened with managed artwork")
    catalog_rows=json.loads((root/"inklabels/catalog.json").read_bytes())
    assert len(catalog_rows)==2 and len({r["label"] for r in catalog_rows})==2
    assert {(r["preset"],r["collection"],r["shop_id"]) for r in catalog_rows}=={("arm_ink","other_set",421),("arm_ink","shared_designs",412)}
    shop=ET.parse(root/"inksets/shop_tattoo.meta")
    assert {r.text for r in shop.findall(".//textLabel")}=={r["label"] for r in catalog_rows}
    assert len(list((root/"inksets/stream").glob("*.ytd")))==2
    print("Same-name presets survived merge, export, reimport and catalog with distinct labels")
    stripped=json.loads((root/"withoutink/pack.vcloth").read_bytes())
    assert len(stripped["items"])==1 and not stripped.get("tattoos")
    print("MCP tattoo creation, placement revision, export, combined project and removal passed")
    assert payload[dct_index]["count"]==1 and payload[dct_index]["original_name_matches"]==0
    assert payload[dct_index-1]["migration"]["dummy_textures"]==2
    assert json.loads((reserved/"pack.vcloth").read_bytes())["items"][0]["reserved_textures"]==[0,2]
    slots=json.loads((reserved/"pack.vcloth").read_bytes())["items"][0]["textures"]
    a,b,cslot=[(reserved/path).read_bytes() for path in slots]
    assert a==cslot and a!=b and b==tex.read_bytes()
    print("Durty reserved slots A and C preserved around real texture B")
    inspection=payload[dct_index-2].copy()
    assert inspection.pop("matched")==1
    assert inspection.pop("next_offset") is None
    scanned,=inspection.pop("garments_page")
    assert (scanned["index"],scanned["slot"],scanned["gender"],scanned["position"],scanned["textures"])==(0,"jbib","female",3,1)
    assert inspection["verified_assets"]==inspection["changed_assets"]==inspection["unverified_assets"]==0
    assert dict(inspection,unverified_assets=2)==payload[dct_index]["migration"],payload[dct_index]["migration"]
    assert payload[dct_index-2]["textures"]==1 and payload[dct_index-2]["garments"]==1
    imported=payload[dct_index+1]["items"][0]
    assert (imported["slot"],imported["gender"],imported["index"])==("jbib","female",3)
    for asset,original_file in [(imported["model"],model),(imported["textures"][0],tex)]:
        assert Path(asset).is_relative_to(durty) and Path(asset).read_bytes()==original_file.read_bytes()
    for offset,archive in enumerate(("work","resource")):
        result=payload[zip_merge_index+offset*2]
        assert result["count"]==2 and isinstance(result["warnings"],list),result
        pair=payload[zip_merge_index+offset*2+1]["items"]
        # A FiveM ZIP carries its own collection. Only the project ZIP
        # collides with drawable zero in the destination's default collection.
        expected=[("",0),("sample",0) if archive=="resource" else ("",1)]
        assert [(i.get("collection",""),i["index"]) for i in pair]==expected
        for item in pair:
            for f in [item["model"],*item["textures"]]:
                assert Path(f).is_relative_to(root/(archive+"_merged")) and Path(f).is_file()
    print("Project and FiveM ZIP merges reopened with independent assets.")
    for offset,incoming in enumerate([durty_save,grzy]):
        result=payload[direct_index+offset*2]
        assert result["count"]==2 and bool(result["warnings"])==(offset==0)
        item=payload[direct_index+offset*2+1]["items"][1]
        assert item["index"]==[3,1][offset]
        for f in [item["model"],*item["textures"]]:
            assert Path(f).is_relative_to(root/(incoming.stem+"_direct")) and Path(f).is_file()
    for incoming,options in [(durty_save,{}),(grzy,{}),(grzy,{"root":str(source)})]:
        blocked=root/"unauthorized"
        request=dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name="merge_projects",arguments=dict(project=str(dest),other=str(incoming),destination=str(blocked),**options)))
        reply=json.loads(subprocess.check_output([exe,"--mcp"],input=(json.dumps(request)+"\n").encode()))
        assert reply["result"]["isError"] and not blocked.exists()
    print("Direct Durty and grzy merges passed, missing roots and unapproved relocation rejected.")
    checked,listed,manifest,built=payload[selected_index:selected_index+4]
    assert all(result["included_items"]==[1] for result in (checked,listed,manifest,built))
    selected=root/"selected"
    assert len(list(selected.rglob("*.ydd")))==len(list(selected.rglob("*.ytd")))==1
    assert {f["path"]:f["sha256"] for f in listed["files"]}=={f.relative_to(selected).as_posix():hashlib.sha256(f.read_bytes()).hexdigest() for f in selected.rglob("*") if f.is_file()}
    assert manifest["sha256"]==hashlib.sha256((selected/"fxmanifest.lua").read_bytes()).hexdigest()
    editable,resource_zip,restored=payload[archive_selection:archive_selection+3]
    assert all(result["included_items"]==[1] and result["count"]==1 for result in (editable,resource_zip))
    assert restored["count"]==1 and restored["valid"]
    with zipfile.ZipFile(root/"selection_resource.zip") as z:
        assert {f:hashlib.sha256(z.read(f)).hexdigest() for f in z.namelist()}=={f["path"]:f["sha256"] for f in listed["files"]}
    print("Marked project ZIP reopened and resource ZIP matched every preview hash.")
    pair_report,enhanced_manifest,dual_build,dual_zip=payload[dual_index:dual_index+4]
    assert all(part["included_items"]==[1] for part in (pair_report,enhanced_manifest,dual_build,dual_zip))
    hashes={f["path"]:f["sha256"] for f in pair_report["files"]}
    assert hashes["Enhanced/twins/fxmanifest.lua"]==enhanced_manifest["sha256"]
    assert hashes=={f.relative_to(root/"twins").as_posix():hashlib.sha256(f.read_bytes()).hexdigest() for f in (root/"twins").rglob("*") if f.is_file()}
    with zipfile.ZipFile(root/"twins.zip") as z:
        assert hashes=={f:hashlib.sha256(z.read(f)).hexdigest() for f in z.namelist()}
        assert {f.removeprefix("Legacy/") for f in hashes if f.startswith("Legacy/")}=={f.removeprefix("Enhanced/") for f in hashes if f.startswith("Enhanced/")}
    paired_import=payload[dual_index+4]
    assert paired_import["count"]==1 and Path(paired_import["enhanced_folder"])==recovered/"Enhanced"
    with zipfile.ZipFile(root/"rebuilt.zip") as z:
        assert hashes=={f:hashlib.sha256(z.read(f)).hexdigest() for f in z.namelist()}
    _,both,joined_zip,partial=payload[paired_merge_index:paired_merge_index+4]
    assert both["count"]==2 and both["enhanced_complete"] and Path(both["enhanced_folder"])==joined/"Enhanced",both
    assert partial["count"]==2 and not partial["enhanced_complete"] and any("missing Enhanced" in w for w in partial["warnings"]),partial
    with zipfile.ZipFile(root/"joined.zip") as z:
        for prefix in ("Legacy/","Enhanced/"):
            assert sum(f.startswith(prefix) and f.endswith(".ydd") for f in z.namelist())==2
    conflicting=root/"conflict.zip"
    with zipfile.ZipFile(root/"twins.zip") as source_zip,zipfile.ZipFile(conflicting,"w") as out_zip:
        for f in source_zip.namelist():
            content=source_zip.read(f)
            if f.startswith("Enhanced/") and f.endswith(".ydd"):content+=b"different"
            out_zip.writestr(f,content)
    bad_merge=root/"conflicting_merge"
    req=dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name="merge_projects",arguments=dict(project=str(recovered),other=str(conflicting),destination=str(bad_merge))))
    reply=json.loads(subprocess.check_output([exe,"--mcp"],input=(json.dumps(req)+"\n").encode()))
    assert reply["result"]["isError"] and "Conflicting Enhanced" in str(reply) and not bad_merge.exists(),reply
    print("Conflicting Enhanced files rejected before publication.")
    print("Paired merge rebuilt both garments in both editions. Partial merge reported missing counterparts.")
    for i,(label,n) in enumerate([("entire",2),("picked",1)]):
        archived,opened,rebuilt=payload[editable_index+i*3:editable_index+i*3+3]
        assert archived["enhanced_assets"]==2*n and opened["count"]==n,(archived,opened)
        with zipfile.ZipFile(root/(label+".zip")) as z:
            paired=[f for f in z.namelist() if f.startswith("Enhanced/stream/")]
            assert len(paired)==n*2
            if n==1:assert all("another" in f for f in paired),paired
        with zipfile.ZipFile(root/(label+"_build.zip")) as z:
            assert len([f for f in z.namelist() if f.startswith("Enhanced/") and f.endswith(".ydd")])==n
            if n==2:
                with zipfile.ZipFile(root/"joined.zip") as original_archive:
                    assert {f:z.read(f) for f in z.namelist()}=={f:original_archive.read(f) for f in original_archive.namelist()}
    assert payload[editable_index+6]["enhanced_complete"]
    for extra in ["Enhanced/stream/unrelated.ydd","Enhanced/stream/client.lua","Enhanced/stream/../unsafe.ytd"]:
        corrupt=root/"invalid_paired.zip"
        shutil.copy(root/"picked.zip",corrupt)
        with zipfile.ZipFile(corrupt,"a") as z:z.writestr(extra,b"unrelated")
        out=root/"bad_editable"
        req=dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name="import_project_zip",arguments=dict(source=str(corrupt),destination=str(out))))
        reply=json.loads(subprocess.check_output([exe,"--mcp"],input=(json.dumps(req)+"\n").encode()))
        assert reply["result"]["isError"] and not out.exists()
    print("Full and marked editable paired ZIPs rebuilt, merged and rejected unrelated payloads.")
    print("Paired ZIP imported and rebuilt with identical file hashes.")
    print("Paired preview, file read, directory build and ZIP matched with stand-in counterparts.")
    print("Selective check, resource preview, manifest preview and FiveM output matched.")
    assert payload[merge_index]["count"]==6
    combined=payload[merge_index+1]["items"]
    assert [item["index"] for item in combined]==list(range(6))
    for item in combined:
        for f in [item["model"], *item["alternates"], *item["textures"]]:
            assert Path(f).is_relative_to(merged) and Path(f).is_file()
    assert len(json.loads((extract/"pack.vcloth").read_bytes())["items"])==3
    source_items=json.loads((extract/"pack.vcloth").read_bytes())["items"]
    for export_id in [models_index,dictionaries_index,originals_index,extraction_index,extraction_index+1]:
        for line in Path(payload[export_id]["index"]).read_text(encoding="utf-8").splitlines():
            record=json.loads(line)
            item=source_items[record["item"]]
            assert record["drawable_id"]==item["index"]
            assert record["collection"]==item.get("collection","")
            assert record["reserved_drawable"] is False
            if record["kind"]=="variation":
                assert record["texture_label"]==f'Été {record["item"]}' and not record["reserved"]
            else:
                assert "texture_label" not in record
    print("All five export indexes preserved garment identity and applicable variation labels")
    exported=payload[models_index]
    rows=[json.loads(line) for line in Path(exported["index"]).read_text().splitlines()]
    assert [(r["item"],r["kind"]) for r in rows]==[(i,k) for i in (0,2) for k in ("model","alternate")]
    assert all((root/"models"/r["file"]).read_bytes()==embedded.read_bytes() for r in rows)
    dictionaries = payload[dictionaries_index]
    rows = [json.loads(line) for line in Path(dictionaries["index"]).read_text(encoding="utf-8").splitlines()]
    assert dictionaries["count"] == 2
    assert [(r["item"], r["position"], r["reserved"]) for r in rows] == [(0,0,False),(2,0,False)]
    for row in rows:
        file = root/"dictionaries"/row["file"]
        assert file.suffix == ".ytd" and file.read_bytes() == tex.read_bytes()
        assert row["bytes"] == tex.stat().st_size
    print("Selected original YTD dictionaries matched the imported texture bytes")
    originals = payload[originals_index]
    assert Path(originals["index"]).name == "assets.jsonl"
    rows = [json.loads(line) for line in Path(originals["index"]).read_text(encoding="utf-8").splitlines()]
    assert [(r["item"], r["kind"]) for r in rows] == [
        (item, kind) for item in (0, 2) for kind in ("model", "alternate", "variation")]
    for row in rows:
        source_asset = tex if row["kind"] == "variation" else embedded
        assert (root/"originals"/row["file"]).read_bytes() == source_asset.read_bytes()
    print("Combined source export preserved selected base, alternate and dictionary bytes")
    for j,ext in enumerate(("dds","png")):
        extraction=payload[extraction_index+j]
        rows=[json.loads(line) for line in Path(extraction["index"]).read_text(encoding="utf-8").splitlines()]
        assert len(rows)==extraction["count"]==len({row["file"] for row in rows})
        assert sorted(set(r["item"] for r in rows))==[0,2]
        assert any(r["kind"]=="variation" for r in rows)
        if os.getenv("VCLOTH_REPLACE_SAMPLE"):
            assert {r["kind"] for r in rows}=={"variation","model","alternate"}
        for r in rows:
            file=root/ext/r["file"]
            assert file.suffix=="."+ext and file.read_bytes().startswith(b"DDS " if j==0 else b"\x89PNG")
        assert [r["name"] for r in rows if r["item"]==0]==[r["name"] for r in rows if r["item"]==2]
    print("Marked source PNG and DDS exports preserved names and duplicate entries.")
    assert payload[project_details_index+1]["details"]==dict(title="Summer collection",author="Example",version="1.2",notes="A\nB")
    assert payload[12]["details"]["title"]=="Summer collection" and payload[12]["details"]["notes"]==""
    assert payload[11]["count"] == 1
    garment = payload[12]["items"][0]
    assert garment["tags"]==["Summer","grzy hides-hair"],garment
    assert garment["behavior"]=={"audio":"cloth_default","flags":512,"render":0}
    assert garment["gender"]=="female" and garment["slot"]=="jbib"
    for path,original_file in [(garment["model"],model),(garment["textures"][0],tex)]:
        assert Path(path).is_relative_to(migrated) and Path(path).read_bytes()==original_file.read_bytes()
    port=payload[0]
    assert port["manifest"]=="fxmanifest.lua"
    assert {f["path"]:f["sha256"] for f in port["files"]}=={
        p.relative_to(root/"ported").as_posix():hashlib.sha256(p.read_bytes()).hexdigest()
        for p in (root/"ported").rglob("*") if p.is_file()}
    unpacked=payload[3]["items"][0]
    assert Path(unpacked["model"]).is_relative_to(root/"unpacked")
    assert Path(unpacked["model"]).read_bytes()==model.read_bytes()
    assert Path(unpacked["textures"][0]).read_bytes()==tex.read_bytes()
    with zipfile.ZipFile(root/"resource.zip") as archive:
        assert {n:archive.read(n) for n in archive.namelist() if not n.endswith("/")}=={
            p.relative_to(root/"sample").as_posix():p.read_bytes()
            for p in (root/"sample").rglob("*") if p.is_file()}
    updated=payload[7]["items"][0]
    assert len(updated["alternates"])==1 and len(updated["textures"])==2
    assert Path(updated["textures"][0]).name=="other.ytd",updated["textures"]
    assert all(Path(f).is_relative_to(moved) for f in updated["textures"]+updated["alternates"]+[updated["model"]])
    assert len(json.loads(Path(project).read_text())["items"][0]["textures"])==1
    assert Path(revised).read_bytes() == original
    persisted = json.loads((bulk / "pack.vcloth").read_bytes())["items"][0]
    assert sorted(persisted["tags"]) == ["sample", "studio"]
    assert "tags" in json.dumps(payload[9]["changes"]), payload[9]
    assert payload[10]["changes"] == []
    for req,part in zip(requests[previews:],payload[previews:],strict=True):
        args=json.loads(req)["params"]["arguments"]
        raw=(root/args["name"]/args["file"]).read_bytes()
        decoded=part["content"].encode() if part["encoding"]=="utf-8" else base64.b64decode(part["content"],validate=True)
        offset = args.get("offset", 0)
        end = offset + args["limit"]
        assert decoded==raw[offset:end] and part["sha256"]==hashlib.sha256(raw).hexdigest()
        assert part["next_offset"]==(end if len(raw)>end else None)
    # Compare planned names and bytes with a genuine export without modifying it.
    resources = root / "existing_resources"
    shutil.copytree(root / "sample", resources / "sample")
    stream = resources / "extra" / "stream"
    stream.mkdir(parents=True)
    for index, extension in enumerate(("ydd", "ytd", "yld", "ymt", "ydr", "ytyp"), 1):
        (stream / f"unrelated.{extension}").write_bytes(bytes([index]) * (index * 13))
    snapshot = {p.relative_to(resources).as_posix(): p.read_bytes()
                for p in resources.rglob("*") if p.is_file()}
    extensions = {".ydd", ".ytd", ".yld", ".ymt", ".ydr", ".ytyp"}
    expected_server = sum(len(data) for path, data in snapshot.items()
                          if Path(path).suffix.lower() in extensions)
    expected_planned = sum(p.stat().st_size for p in (root / "sample").rglob("*")
                           if p.is_file() and p.suffix.lower() in extensions)
    requests.clear()
    for options in ({}, {"enhanced": False}):
        call("check_server", project=project, source=str(resources), name="sample", **options)
    result = subprocess.run([exe, "--mcp"], input="\n".join(requests)+"\n",
                            capture_output=True, text=True, timeout=90, check=True)
    checks = [json.loads(line)["result"] for line in result.stdout.splitlines()]
    assert len(checks) == 2 and all(not r.get("isError") for r in checks), checks
    for reply in checks:
        checked = json.loads(reply["content"][0]["text"])
        assert isinstance(checked["report"], str) and checked["report"]
        assert isinstance(checked["conflicts"], list) and checked["conflicts"]
        assert all(isinstance(conflict, str) for conflict in checked["conflicts"])
        assert checked["planned_bytes"] == expected_planned, checked
        assert checked["server_bytes"] == expected_server, checked
        for asset in (root / "sample").rglob("*"):
            if asset.is_file() and asset.suffix.lower() in extensions:
                assert any(asset.name.lower() in conflict.lower()
                           for conflict in checked["conflicts"]), asset
    assert snapshot == {p.relative_to(resources).as_posix(): p.read_bytes()
                        for p in resources.rglob("*") if p.is_file()}
    called.update(json.loads(req)["params"]["name"] for req in requests)
    print("Server check matched exported collisions and six stream file byte totals without writes.")
    for project_name, resource, options in [
        ("faceproject","clothtattooface",{}),
        ("faceproject","splitart",dict(split_collections=True)),
        ("outfitface","pairedface",dict(enhanced_folder=str(dualfaces))),
        ("outfitface","bothart",dict(enhanced_folder=str(dualfaces),split_collections=True)),
        ("badgeproject","badgeref",{}),
    ]:
        folder=root/resource
        targets=[f for f in folder.rglob("*") if f.is_file() and f.suffix.lower() in extensions
                 and "Legacy" not in f.relative_to(folder).parts]
        response=outfit_tool("check_server",project=str(root/project_name),source=str(folder),name=resource,**options)
        assert not response.get("isError"),str(response)[:350]
        report=json.loads(response["content"][0]["text"])
        assert not report["estimated"] and targets
        assert report["server_bytes"]==report["planned_bytes"]==sum(f.stat().st_size for f in targets),report
        for f in targets:
            assert any(f.name.lower() in c.lower() for c in report["conflicts"]),(resource,f)
    print("Server checks matched mixed, split, Enhanced and badge-only exports")
    restored=root/"restored"
    rebuilt=root/"rebuilt"
    rebuilt.mkdir()
    requests.clear()
    call("build_project",project=str(migrated),name="sounds",output=str(root))
    call("import_project",source=str(root/"sounds"),destination=str(restored),gender="female",addon=True)
    call("inspect_project",project=str(restored))
    call("build_project",project=str(restored),name="sounds",output=str(rebuilt))
    result=subprocess.run([exe,"--mcp"],input="\n".join(requests)+"\n",capture_output=True,text=True,timeout=90,check=True)
    replies=[json.loads(line)["result"] for line in result.stdout.splitlines()]
    assert len(replies)==4 and all(not r.get("isError") for r in replies),str(replies)[:1500]
    assert json.loads(replies[2]["content"][0]["text"])["items"][0]["behavior"]==garment["behavior"]
    ymt=Path("sounds/stream/mp_f_freemode_01_sounds.ymt")
    assert (root/ymt).read_bytes()==(rebuilt/ymt).read_bytes()
    print("FiveM sound and flags survived resource import with byte-identical YMT.")
    mixed=root/"mixed"
    mixed_save=root/"mixed.json"
    rows=[dict(TypeName=slot,FilePath=model.name,SexName="female",Number=0,
               SelectedFlags=[dict(Value=previous,IsSelected=True)]) for slot,previous in [("feet",1),("jbib",4)]]
    mixed_save.write_text(json.dumps(dict(Addons=[dict(Name="mix",Drawables=rows)])))
    requests.clear()
    call("import_grzy_project",source=str(mixed_save),root=str(source),destination=str(mixed))
    call("bulk_edit_project",project=str(mixed),items=[0,1],sound="shoe_high_heels",destination=str(root/"incompatible"))
    call("bulk_edit_project",project=str(mixed),items=[0,1],set_flags=512,clear_flags=1,destination=str(root/"uniform"))
    call("inspect_project",project=str(root/"uniform"))
    call("inspect_project",project=str(mixed))
    result=subprocess.run([exe,"--mcp"],input="\n".join(requests)+"\n",capture_output=True,text=True,timeout=90,check=True)
    replies=[json.loads(line)["result"] for line in result.stdout.splitlines()]
    assert [bool(r.get("isError")) for r in replies]==[False,True,False,False,False],str(replies)[:800]
    assert not (root/"incompatible").exists()
    for reply,flags in zip(replies[3:],[[512,516],[1,4]],strict=True):
        assert [i["behavior"]["flags"] for i in json.loads(reply["content"][0]["text"])["items"]]==flags
    print("Mixed sound selection rejected atomically. Selective flag edit preserved unrelated flags and source.")
    batch = root / "mixed_encoding"
    response = outfit_tool("set_texture_encoding", project=str(mixed), items=[0,1],
                           destination=str(batch), auto_compress=True, limit=1024)
    assert not response.get("isError"), response
    batch_items = json.loads((batch/"pack.vcloth").read_bytes())["items"]
    assert len(batch_items)==2 and all(i["auto_compress"] and i["build_ydd_limit"]==1024 for i in batch_items)
    response = outfit_tool("set_texture_encoding", project=str(batch), items=[1],
                           destination=str(root/"one_override"), limit=0)
    assert not response.get("isError"), response
    cleared = json.loads((root/"one_override/pack.vcloth").read_bytes())["items"]
    assert cleared[0]["build_ydd_limit"]==1024 and not cleared[1].get("build_ydd_limit")
    assert all(i["auto_compress"] for i in cleared)
    if os.getenv("VCLOTH_REPLACE_SAMPLE") or os.getenv("VCLOTH_REPLACE_NAME"):
        sample_model = Path(os.environ["VCLOTH_REPLACE_SAMPLE"])
        entry_name = os.environ["VCLOTH_REPLACE_NAME"]
        assert entry_name.strip()
        original_model = sample_model.read_bytes()
        replaced = root / "embedded_copy"

        def run_embedded_requests():
            result = subprocess.run([exe, "--mcp"], input="\n".join(requests)+"\n",
                                    capture_output=True, text=True, timeout=120, check=True)
            replies = [json.loads(line)["result"] for line in result.stdout.splitlines()]
            assert len(replies)==len(requests) and not any(r.get("isError") for r in replies), str(replies)[:800]
            return [json.loads(r["content"][0]["text"]) for r in replies]

        with tempfile.TemporaryDirectory(dir=root) as staging:
            assets = Path(staging)
            ydd = assets / "jbib_000_u.ydd"
            ydd.write_bytes(original_model)
            png = assets / "normal.png"
            write_rgba_png(png, (128, 180, 245, 255), size=64)
            revision = root / "edited_embedded"
            requests.clear()
            call("inspect_drawable", project=str(extract), item=0)
            call("edit_project", project=str(extract), item=0, destination=str(revision),
                 embedded_textures=[dict(name=entry_name, path=str(png)),
                                    dict(name=entry_name, path=str(png), alternate=0)])
            call("inspect_project", project=str(revision))
            call("inspect_project", project=str(extract))
            info, _, edited, before = run_embedded_requests()
            assert entry_name in info["embedded"]
            for group in [before, edited]:
                for n, garment in enumerate(group["items"]):
                    for path in [garment["model"], garment["alternates"][0]]:
                        assert (Path(path).read_bytes() != original_model) == (group is edited and n == 0)
            print("MCP embedded base and alternate edits isolated to selected garment")
            replacement = dict(OriginalName=entry_name, ReplacementFilePath=str(png))
            drawable = dict(TypeName="jbib", SexName="female", Number=0, FilePath=str(ydd),
                            Details=dict(EmbeddedTextures=dict(Normal=replacement)))
            save = assets / "source.json"
            save.write_text(json.dumps(dict(Addons=[dict(Name="Embedded", Drawables=[drawable])])))
            snapshot = {f.name:f.read_bytes() for f in assets.iterdir()}
            requests.clear()
            call("import_grzy_project",source=str(save),root=str(assets),destination=str(replaced))
            assert run_embedded_requests()[0]["count"] == 1
            assert snapshot == {f.name:f.read_bytes() for f in assets.iterdir()}
        assert not assets.exists()
        requests.clear()
        call("inspect_project",project=str(replaced))
        call("inspect_drawable",project=str(replaced),item=0)
        offline, mesh = run_embedded_requests()
        selected = root / "named_encoding"
        response = outfit_tool("set_texture_encoding", project=str(replaced), destination=str(selected),
                               items=[0], embedded=entry_name.swapcase(), dimensions=[32,16],
                               compression="Dxt5", limit=512, mip_levels=3)
        assert not response.get("isError"), response
        saved = json.loads((selected/"pack.vcloth").read_bytes())["items"][0]
        assert saved["build_embedded_limits"][entry_name] == 512
        assert saved["build_embedded_encoding"][entry_name]["dimensions"] == [32,16]
        response = outfit_tool("build_project", project=str(selected), output=str(root), name="namedout")
        assert not response.get("isError"), response
        encoded_model = next((root/"namedout").rglob("*.ydd"))
        data = zlib.decompress(encoded_model.read_bytes()[16:], -15)
        assert any(data[i+5]==3 and struct.unpack_from("<HH",data,i-8)==(32,16)
                   for i in range(8,len(data)-6) if data[i:i+4]==b"DXT5")
        managed_model = Path(offline["items"][0]["model"]).resolve()
        assert managed_model.is_relative_to(replaced.resolve())
        assert managed_model.read_bytes() != original_model
        assert managed_model.read_bytes() == Path(edited["items"][0]["model"]).read_bytes()
        assert managed_model.read_bytes() == Path(edited["items"][0]["alternates"][0]).read_bytes()
        assert mesh["vertices"] > 0 and mesh["triangles"] > 0
        assert sample_model.read_bytes() == original_model
        print("Embedded PNG replacement changed the managed YDD and reopened offline with intact source files.")
    overflow = root / "overflow"
    overflow.mkdir()
    shutil.copy(model, overflow/"jbib_000_u.ydd")
    labels = [*"abcdefghijklmnopqrstuvwxyz", "aa", "ab"]
    distinct="--distinct-variations" in sys.argv
    samples={}
    if distinct:
        for path in sorted(sample.glob("*jbib_diff_*_uni.ytd")):
            samples.setdefault(hashlib.sha256(path.read_bytes()).digest(),path)
            if len(samples)==28:break
        assert len(samples)==28,"Need 28 distinct YTDs in VCLOTH_SAMPLE"
    expected_textures=list(samples) if distinct else [hashlib.sha256(tex.read_bytes()).digest()]*28
    for label,source_ytd in zip(labels,samples.values() if distinct else [tex]*28):
        shutil.copy(source_ytd, overflow/f"jbib_diff_000_{label}_uni.ytd")
    full = root / "full"
    split = root / "split"
    requests.clear()
    call("import_project",source=str(overflow),destination=str(full),gender="female",addon=True)
    call("bulk_edit_project",project=str(full),destination=str(split),items=[0],split_overflow=True)
    call("inspect_project",project=str(split),offset=1,limit=1)
    call("build_project",project=str(split),name="overflow_pack",output=str(root))
    result=subprocess.run([exe,"--mcp"],input="\n".join(requests)+"\n",capture_output=True,text=True,timeout=180,check=True)
    replies=[json.loads(line)["result"] for line in result.stdout.splitlines()]
    assert len(replies)==4 and all(not r.get("isError") for r in replies),str(replies)[:1500]
    page=json.loads(replies[2]["content"][0]["text"])
    assert page["item_count"]==2 and page["next_offset"] is None
    assert [Path(t).name for t in page["items"][0]["textures"]]==[f"jbib_diff_000_{t}_uni.ytd" for t in ("aa","ab")]
    assert len(json.loads((full/"pack.vcloth").read_bytes())["items"][0]["textures"])==28
    exported=list((root/"overflow_pack").rglob("*.ytd"))
    assert len(exported)==28
    def check_export(folder):
        drawables = list(folder.rglob("*.ydd"))
        assert len(drawables) == 2, drawables
        for drawable in drawables:
            assert hashlib.sha256(drawable.read_bytes()).digest() == original_model_digest, drawable
        by_suffix={p.name.split("^")[-1]:p for p in folder.rglob("*.ytd")}
        assert len(by_suffix)==28
        for index,digest in enumerate(expected_textures):
            name=f"jbib_diff_{index//26:03}_{labels[index%26]}_uni.ytd"
            assert hashlib.sha256(by_suffix[name].read_bytes()).digest()==digest,(folder,name,index)
    check_export(root/"overflow_pack")
    before=(full/"pack.vcloth").read_bytes()
    built=outfit_tool("build_project",project=str(full),name="automatic",output=str(root))
    assert not built.get("isError"),built
    check_export(root/"automatic")
    assert (full/"pack.vcloth").read_bytes()==before
    recovered=root/"reimport_overflow"
    imported=outfit_tool("import_project",source=str(root/"automatic"),destination=str(recovered),gender="female",addon=True)
    assert not imported.get("isError"),imported
    garments=json.loads((recovered/"pack.vcloth").read_bytes())["items"]
    assert [len(row["textures"]) for row in garments]==[26,2]
    assert [hashlib.sha256((recovered/t).read_bytes()).digest() for row in garments for t in row["textures"]]==expected_textures
    print("Automatic split, manual split and reimport matched",len(set(expected_textures)),"distinct texture digests")
    labeled=shutil.copytree(full,root/"labeled")/"pack.vcloth"
    fixture=json.loads(before)
    fixture["items"][0].update(keep_preview=27,texture_labels={"25":"Zinc","26":"Été","27":"Azure"},
                               build_ytd_limits={"25":512,"26":1024,"27":2048})
    labeled.write_text(json.dumps(fixture),encoding="utf8")
    edited=root/"labeled_split"
    result=outfit_tool("bulk_edit_project",project=str(labeled),destination=str(edited),items=[0],split_overflow=True)
    assert not result.get("isError"),result
    head,tail=json.loads((edited/"pack.vcloth").read_bytes())["items"]
    assert head.get("keep_preview") is None and tail["keep_preview"]==1
    assert head["texture_labels"]=={"25":"Zinc"} and tail["texture_labels"]=={"0":"Été","1":"Azure"}
    assert head["build_ytd_limits"]=={"25":512} and tail["build_ytd_limits"]=={"0":1024,"1":2048}
    assert json.loads(labeled.read_bytes())==fixture
    print("Z, AA and AB retained their labels and individual export limits")
    resources=[dict(project=str(pack),name="overflow_pack") for pack in (full,split)]
    collisions=cross_report(limit=100)
    names={d["name"] for d in collisions["duplicates"] if d["kind"] in ("streamed_model_name","streamed_texture_name")}
    actual={file.name for file in (root/"overflow_pack").rglob("*") if file.suffix in (".ydd",".ytd")}
    assert len(names)==30 and names==actual,(names,actual)
    print("28 variations split and built as two drawables with 26 and 2 textures.")
    # Place the only blocking garment beyond the default response boundary.
    paged = full / "paged.vcloth"
    data = json.loads((full / "pack.vcloth").read_bytes())
    last = data["items"][0]
    first = dict(last, textures=last["textures"][:1])
    # Add-on exports split overflow automatically. Replacement slots must
    # retain their IDs, so the last replacement alone must block export.
    data["addon"] = False
    data["items"] = [dict(first,index=n) for n in range(502)] + [dict(last,index=502)]
    paged.write_text(json.dumps(data), encoding="utf8")
    requests.clear()
    for options in ({}, {"offset":500}, {"severity":"error","limit":1},
                    {"severity":"warning","limit":1}, {"limit":501}, {"severity":"invalid"}):
        call("check_project",project=str(paged),**options)
    call("build_project", project=str(paged), name="late_blocker", output=str(root))
    run=subprocess.run([exe,"--mcp"],input="\n".join(requests)+"\n",capture_output=True,text=True,timeout=180,check=True)
    replies=[json.loads(line)["result"] for line in run.stdout.splitlines()]
    assert len(replies)==7 and all(r.get("isError") for r in replies[4:])
    start,end,errors,warnings=[json.loads(r["content"][0]["text"]) for r in replies[:4]]
    assert len(start["findings"])==500 and start["next_offset"]==500
    assert not any(f["fatal"] for f in start["findings"])
    assert end["next_offset"] is None and start["total"]==500+len(end["findings"])
    assert all(not page["valid"] and page["errors"]==1 for page in (start,end,errors,warnings))
    assert errors["total"]==1 and errors["findings"][0]["item"]==502
    assert "variation Z" in errors["findings"][0]["detail"]
    assert warnings["total"]==start["warnings"] and not warnings["findings"][0]["fatal"]
    assert not (root/"late_blocker").exists()
    print("Paged validation found a blocking garment beyond the first 500 findings.")
    # Makeup is a project error even when a clothing row occupies index zero.
    mixed = full / "mixed.vcloth"
    makeup_name = "mp_fm_faov_eyebrowm_008.ytd"
    data["items"] = data["items"][:2]
    data["addon"] = True
    data["makeup"] = {makeup_name: first["textures"][0]}
    mixed.write_text(json.dumps(data), encoding="utf8")
    requests.clear()
    call("check_project", project=str(mixed), severity="error")
    call("check_project", project=str(mixed), severity="warning")
    call("build_project", project=str(mixed), name="blocked_makeup", output=str(root))
    run=subprocess.run([exe,"--mcp"],input="\n".join(requests)+"\n",capture_output=True,text=True,timeout=60,check=True)
    error,warning,build=[json.loads(line)["result"] for line in run.stdout.splitlines()]
    project_errors=json.loads(error["content"][0]["text"])["findings"]
    assert any(f["asset"]==makeup_name and f["fatal"] and f["project_level"] and f["item"]==0
               for f in project_errors),project_errors
    garment_warnings=json.loads(warning["content"][0]["text"])["findings"]
    assert garment_warnings and all("project_level" not in f for f in garment_warnings)
    assert build.get("isError") and not (root/"blocked_makeup").exists()
    print("Project makeup errors stayed separate from garment findings and blocked publication.")
    # test_mcp_agent.py covers the expanded catalogue. Keep all original calls discoverable.
    legacy = called - {None}
    assert len(legacy) == 66 and legacy <= advertised, (len(legacy), legacy - advertised)
    print(f"All {len(legacy)} original MCP tools passed. Four targets, file previews, port and ZIP round trip matched actual files.")
