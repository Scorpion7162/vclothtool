"""Packaged MCP regression for unlocked Durty facial overlays (argv[1]: exe)."""
import hashlib
import json
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import uuid
import zlib

sys.path.insert(0, "target/dctinspect")
import msgpack
import lz4.block
from makeup_fixture import create_overlays, write_rgba_png

exe = Path(sys.argv[1]).resolve()


def call(tool, reject=False, **arguments):
    request = dict(jsonrpc="2.0", id=1, method="tools/call",
                   params=dict(name=tool, arguments=arguments))
    run = subprocess.run([str(exe), "--mcp"], input=(json.dumps(request)+"\n").encode(),
                         capture_output=True, check=True, timeout=180)
    reply = json.loads(run.stdout)
    assert "error" not in reply, reply
    result = reply["result"]
    assert bool(result.get("isError")) == reject, result
    return result["content"][0]["text"] if reject else json.loads(result["content"][0]["text"])


def png(path):
    write_rgba_png(path, (255, 0, 0, 128))


def dds(path, alpha=128):
    header = bytearray(128)
    header[:4] = b"DDS "
    for offset, value in [(4,124),(8,0x100f),(12,4),(16,4),(20,16),
                          (76,32),(80,0x41),(88,32),(92,0xff),
                          (96,0xff00),(100,0xff0000),(104,0xff000000),
                          (108,0x1000)]:
        struct.pack_into("<I", header, offset, value)
    path.write_bytes(header + bytes([255,0,0,alpha])*16)


def save(path, rows, decorations=(), **settings):
    data = msgpack.packb(dict(SaveVersion=5, ClothData=[], DecorationData=decorations, FacialoverlayData=rows, **settings))
    path.write_bytes(msgpack.packb([msgpack.ExtType(98,msgpack.packb(len(data))),
                                   lz4.block.compress(data,store_size=False)]))


with tempfile.TemporaryDirectory() as temporary:
    root = Path(temporary)
    art = root/"art"
    art.mkdir()
    png(art/"mp_fm_faov_eyebrowm_006.png")
    dds(art/"mp_fm_faov_eyebrowm_010.dds")
    result = call("makeup_folder", action="png_only", source=str(art),
                  destination=str(root/"converted"))
    assert result["count"] == 2, result
    assert {f.stem for f in (root/"converted").rglob("*.ytd")} == {f.stem for f in art.iterdir()}
    assets = root/"assets"
    assets.mkdir()
    from PIL import Image
    ink = assets / (str(uuid.uuid4())+".dds")
    dds(ink)
    tattoo = dict(Id=str(uuid.uuid4()), Type=1, MainPath=ink.name, NameHash="red_ink",
                  FileContentChecksum=hashlib.md5(ink.read_bytes()).hexdigest(),
                  CreatorInfoData=dict(IsLocked=False), TargetGender=1, Zone=5,
                  UvPos=dict(X=.4,Y=.6), Scale=dict(X=.25,Y=.3), Rotation=12.)
    tattoo.update(TxdHash="red_dictionary", TxtHash="red_art")
    badge = dict(tattoo, Id=str(uuid.uuid4()), Type=0, NameHash="red_badge",
                 TxdHash="badge_dictionary", TxtHash="badge_art")
    project_source = root/"ink.dctproj"
    save(project_source, [], [tattoo,badge,dict(tattoo,IsDummy=True),
                              dict(tattoo,CreatorInfoData=dict(IsLocked=True))])
    report = call("inspect_durty_project",source=str(project_source))
    assert report["supported_tattoos"] == report["supported_badges"] == 1, report
    def import_ink(dest, reject=False):
        return call("import_durty_project",source=str(project_source),root=str(assets),
                    destination=str(root/dest),reject_changed=True,reject=reject)
    assert import_ink("designs")["migration"]["verified_assets"] == 2
    managed = root/"designs/pack.vcloth"
    designs = json.loads(managed.read_bytes())["tattoos"]
    assert len(designs)==2 and sum(d["spec"].get("badge",False) for d in designs)==1
    for design in designs:
        assert design["spec"]["position"]==[.4,.6] and design["spec"]["rotation"]==12.
        with Image.open(managed.parent/design["png"]) as image:
            assert image.convert("RGBA").getpixel((0,0))==(255,0,0,128)
    configured = root/"configs.dctproj"
    files = {"CreateXnTattoosConfigFile":["AllTattoos.json"],
             "CreateQbTattooShopConfigFile":["AllTattoos.json"],
             "CreateIlleniumAppearanceConfigFile":["illenium-tattoos.lua.txt"],
             "CreateEsxTattooShopConfigFile":["esx-tattooshop.lua.txt"],
             "CreateRcoreTattoosConfigFile":["rcoreAddonTattoos_vcloth.json","rcore-tattooNames.lua.txt"],
             "CreateMenyooPedDecalOverlaysFile":["PedDecalOverlays.xml"]}
    for index,selected in enumerate([None,*files]):
        save(configured,[],[tattoo,badge],**{key:key==selected for key in files})
        dest=root/f"configured{index}"
        call("import_durty_project",source=str(configured),root=str(assets),destination=str(dest))
        output=root/f"export{index}"
        call("build_project",project=str(dest),output=str(root),name=output.name)
        assert not list(output.rglob("shop_tattoo.meta"))
        found={f.name:f.read_text() for f in output.rglob("*") if f.name in sum(files.values(),[])}
        assert set(found)==set(files.get(selected,[])),(selected,found.keys())
        if selected:
            contents="".join(found.values()).lower()
            assert "red_ink" in contents and "red_badge" not in contents,contents[:500]
    print("Durty companion files exported independently without badge or native shop entries")
    def mode(label,project,**options):
        dest=root/label
        call("edit_tattoo",project=str(project),tattoo=0,destination=str(dest),**options)
        call("build_project",project=str(dest),output=str(root),name=label+"pack")
        return {f.name for f in (root/(label+"pack")).rglob("*") if f.is_file()}
    outputs=mode("companions",managed,configs_only=True,cost=371,labels={"en":"Scarlet","fr":"Rouge"})
    assert set(sum(files.values(),[]))<=outputs and "shop_tattoo.meta" not in outputs,outputs
    selected_outputs=mode("selected_formats",root/"companions",companion_formats=["esx"])
    assert selected_outputs.intersection(sum(files.values(),[]))=={"esx-tattooshop.lua.txt"},selected_outputs
    empty_outputs=mode("empty_formats",root/"selected_formats",companion_formats=[])
    assert not empty_outputs.intersection(sum(files.values(),[])),empty_outputs
    inherited_outputs=mode("inherited_formats",root/"empty_formats",inherit_formats=True)
    assert set(sum(files.values(),[]))<=inherited_outputs,inherited_outputs
    call("build_project",project=str(root/"selected_formats"),output=str(root),
         name="filtered_formats",tattoo_outputs=["xn_qb"])
    assert not {f.name for f in (root/"filtered_formats").rglob("*")}.intersection(sum(files.values(),[]))
    call("edit_tattoo",project=str(managed),tattoo=0,destination=str(root/"conflicting_formats"),
         companion_formats=[],inherit_formats=True,reject=True)
    resource=root/"companionspack"
    settings=resource/"vcloth-tattoo-configs.json"
    entries=json.loads(settings.read_bytes())
    assert len(entries)==1 and entries[0]["preset"]=="red_ink"
    call("build_project",project=str(root/"companions"),output=str(root),name="zipconfigs",
         tattoo_outputs=["esx","xn_qb"],tattoos_dump=True)
    archive=shutil.make_archive(str(root/"companions_export"),"zip",root/"zipconfigs")
    call("import_project_zip",source=archive,destination=str(root/"fromzip"))
    saved,=(root/"fromzip").glob("*.vcloth")
    restored=json.loads(saved.read_bytes())
    assert set(restored["tattoo_outputs"])=={"esx","xn_qb"} and restored["tattoos_dump"]
    recovered=restored["tattoos"]
    assert {row["spec"]["name"] for row in recovered if row["spec"].get("configs_only")}=={"red_ink"}
    selected,=[row["spec"] for row in recovered if row["spec"].get("configs_only")]
    assert selected["cost"]==371 and selected["labels"]=={"en":"Scarlet","fr":"Rouge"}
    for n,invalid in enumerate([entries[0],dict(entries[0],preset="red_badge"),dict(entries[0],preset="absent")]):
        settings.write_text(json.dumps(entries+[invalid]))
        dest=root/f"bad_settings{n}"
        result=call("import_project",source=str(resource),destination=str(dest),gender="male",addon=True)
        assert "Skipped vcloth-tattoo-configs.json" in str(result["warnings"]),result
        assert not any(d["spec"].get("configs_only") for d in json.loads((dest/"pack.vcloth").read_bytes())["tattoos"])
    print("Resource ZIP restored only the tattoo and rejected stale settings atomically")
    private=mode("private",root/"companions",configs_only=False)
    assert not private.intersection(sum(files.values(),[])+["shop_tattoo.meta"]),private
    listed=mode("listed",root/"companions",shop=True)
    assert "shop_tattoo.meta" in listed and "AllTattoos.json" in listed
    for index,options in enumerate([dict(shop=True),dict(badge=True)]):
        call("edit_tattoo",project=str(managed),tattoo=0,destination=str(root/f"invalid{index}"),
             configs_only=True,reject=True,**options)
    print("Companion-only, private and native shop transitions passed")
    dds(ink,alpha=64)
    assert "checksum" in import_ink("changed",True).lower()
    assert not (root/"changed").exists()
    call("build_project",project=str(managed),output=str(root),name="inkpack")
    def check_names(resource):
        metadata = "".join(p.read_text(encoding="utf-8-sig") for p in resource.rglob("*.xml"))
        for row in [tattoo, badge]:
            assert len(list(resource.rglob(row["TxdHash"]+".ytd"))) == 1
            assert f'<txdHash>{row["TxdHash"]}</txdHash>' in metadata, metadata[:300]
            assert f'<txtHash>{row["TxtHash"]}</txtHash>' in metadata
    check_names(root/"inkpack")
    if "--review-art" in sys.argv:
        review=root/"review_art"
        shutil.copytree(root/"inkpack",review)
        for slot in ("006","007","008"):
            png(review/"stream"/f"mp_fm_faov_eyebrowm_{slot}.png")
        subprocess.run([sys.executable,"scripts/test_windows_dialog.py",str(exe),"--managed-makeup","--folder-ink","--review-art",str(review)],check=True)
    if "--folder-ink" in sys.argv:
        subprocess.run([sys.executable,"scripts/test_windows_dialog.py",str(exe),"--managed-makeup","--folder-ink",str(root/"inkpack")],check=True)

    if "--mixed-ink" in sys.argv:
        import os
        sample=Path(os.environ["VCLOTH_SAMPLE"])
        mixed=json.loads(managed.read_bytes())
        for leaf in ["jbib_000_u.ydd","jbib_diff_000_a_uni.ytd"]:
            shutil.copyfile(next(sample.glob("*"+leaf)),managed.parent/leaf)
        mixed["items"]=[dict(slot="jbib",gender="female",index=0,suffix="u",
                             model="jbib_000_u.ydd",textures=["jbib_diff_000_a_uni.ytd"])]
        mixfile=managed.with_name("mixed.vcloth")
        mixfile.write_text(json.dumps(mixed),encoding="utf-8")
        call("build_project",project=str(mixfile),output=str(root),name="mixedink")
        check_names(root/"mixedink")
        subprocess.run([sys.executable,"scripts/test_windows_dialog.py",str(exe),"--managed-makeup","--folder-ink","--mixed-ink",str(root/"mixedink")],check=True)
    listed = managed.with_name("listed.vcloth")
    shop_project = json.loads(managed.read_bytes())
    for design in shop_project["tattoos"]:
        design["spec"]["shop"] = not design["spec"].get("badge", False)
    listed.write_text(json.dumps(shop_project),encoding="utf-8")
    call("build_project",project=str(listed),output=str(root),name="splitink",
         split_collections=True,tattoo_outputs=["esx"],tattoos_dump=True)
    split=root/"splitink"/"splitink_tattoos"
    check_names(split)
    assert (split/"esx-tattooshop.lua.txt").is_file(),list(split.iterdir())
    for excluded in ("AllTattoos.json","illenium-tattoos.lua.txt","rcoreAddonTattoos_vcloth.json",
                     "rcore-tattooNames.lua.txt","PedDecalOverlays.xml"):
        assert not (split/excluded).exists(),excluded
    dumps=list(split.glob("tattoos_dump*.json"))
    assert len(dumps)==2 and all(json.loads(f.read_bytes()) for f in dumps),dumps
    print("Split tattoo resource preserved ESX-only output and enabled dumps")
    call("import_project",source=str(root/"inkpack"),destination=str(root/"reopened"),
         gender="female",addon=True)
    reopened=json.loads((root/"reopened/pack.vcloth").read_bytes())["tattoos"]
    assert len(reopened)==2 and sum(d["spec"].get("badge",False) for d in reopened)==1
    call("build_project", project=str(root/"reopened/pack.vcloth"),output=str(root),name="roundtrip")
    check_names(root/"roundtrip")
    shared = json.loads(managed.read_bytes())
    for design in shared["tattoos"]:
        design["spec"]["dictionary"] = "shared"
    shared_project = managed.with_name("shared.vcloth")
    shared_project.write_text(json.dumps(shared))
    call("build_project", project=str(shared_project), output=str(root), name="distinct")
    assert len(list((root/"distinct").rglob("*.ytd"))) == 2
    assert call("verify_resource",source=str(root/"distinct"))["valid"]
    for design in reopened:
        assert design["spec"]["position"]==[.4,.6] and design["spec"]["rotation"]==12.
        with Image.open(root/"reopened"/design["png"]) as image:
            assert image.convert("RGBA").getpixel((0,0))[3]==128
    print("DDS tattoos and badges preserved RGBA and placement and rejected changed artwork")
    # Build a two-entry BC3 fixture from the generated single-entry templates.
    templates = [(managed.parent/d["template"]).read_bytes() for d in designs]
    parts = sorted((bytearray(zlib.decompress(t[16:], -15)) for t in templates),
                   key=lambda buf: struct.unpack_from("<I", buf, 128)[0])
    buf, second = parts
    for offset, value in [(40,0x20002),(56,0x20002),(152,0x50000180)]:
        struct.pack_into("<I",buf,offset,value)
    buf[132:136] = second[128:132]
    buf[384:512] = second[256:384]
    buf[640:768] = second[512:640]
    struct.pack_into("<I",buf,384+40,0x50000280)
    struct.pack_into("<I",buf,384+112,0x60000100)
    buf[8448:8576] = second[8192:8320]
    buf[8192:8208] = bytes(16)
    texture_name = second[512:640].split(b"\0")[0].decode()
    dictionary = assets/(str(uuid.uuid4())+".ytd")
    dictionary.write_bytes(templates[0][:16]+zlib.compress(buf)[2:-4])
    record = dict(tattoo, MainPath=dictionary.name, TxtHash=texture_name.upper(),
                  FileContentChecksum=hashlib.md5(dictionary.read_bytes()).hexdigest())
    save(project_source, [], [record])
    import_ink("dictionary")
    linked = root/"dictionary/pack.vcloth"
    design = json.loads(linked.read_bytes())["tattoos"][0]
    assert design["entry"]==1
    assert (linked.parent/design["template"]).read_bytes()==dictionary.read_bytes()
    with Image.open(linked.parent/design["png"]) as image:
        assert image.convert("RGBA").getpixel((0,0))[3]==128
    call("build_project",project=str(linked),output=str(root),name="dictionarypack")
    packed, = (root/"dictionarypack").rglob("red_dictionary.ytd")
    assert packed.read_bytes() == dictionary.read_bytes(), "Unedited YTD was recompressed"
    Image.new("RGBA",(4,4),(0,255,0,96)).save(linked.parent/design["png"])
    call("build_project",project=str(linked),output=str(root),name="editedpack")
    changed, = (root/"editedpack").rglob("red_dictionary.ytd")
    edited = zlib.decompress(changed.read_bytes()[16:],-15)
    assert edited[:8448] == buf[:8448], "Unselected entry or headers changed"
    assert edited[8448:8464] != buf[8448:8464], "Selected texture stayed unchanged"
    assert (linked.parent/design["template"]).read_bytes() == dictionary.read_bytes()
    call("import_project",source=str(root/"editedpack"),destination=str(root/"editedcopy"),
         gender="female",addon=True)
    restored, = json.loads((root/"editedcopy/pack.vcloth").read_bytes())["tattoos"]
    assert restored["entry"] == 1
    with Image.open(root/"editedcopy"/restored["png"]) as image:
        assert image.convert("RGBA").getpixel((0,0)) == (0,255,0,96)
    print("Untouched YTD byte identity and isolated second-entry edit survived export and reimport")
    # Two entries that differ only in case cannot be distinguished by txtHash.
    duplicate = bytearray(buf)
    duplicate[512:640] = buf[640:768].upper()
    duplicate[128:132] = buf[132:136]
    duplicate_bytes = templates[0][:16]+zlib.compress(duplicate)[2:-4]
    packed.write_bytes(duplicate_bytes)
    invalid = call("verify_resource",source=str(root/"dictionarypack"))
    assert not invalid["valid"] and "ambiguous" in str(invalid).lower(), invalid
    (linked.parent/design["template"]).write_bytes(duplicate_bytes)
    error = call("build_project",project=str(linked),output=str(root),name="conflict",reject=True)
    assert "blocked" in error.lower() and not (root/"conflict").exists(), error
    findings = call("check_project",project=str(linked))
    assert "ambiguous" in str(findings).lower(), findings
    # A bad preset should not prevent recovery of the separate badge.
    red, = (root/"inkpack").rglob("red_dictionary.ytd")
    src = zlib.decompress(red.read_bytes()[16:],-15)
    duplicate[512:640] = src[512:640].upper()
    duplicate[640:768] = src[512:640]
    duplicate[128:136] = src[128:132]*2
    red.write_bytes(templates[0][:16]+zlib.compress(duplicate)[2:-4])
    partial = call("import_project",source=str(root/"inkpack"),destination=str(root/"partial"),
                   gender="female",addon=True)
    assert partial["tattoo_count"] == 1 and "ambiguous" in str(partial["warnings"]).lower(), partial
    remaining, = json.loads((root/"partial/pack.vcloth").read_bytes())["tattoos"]
    assert remaining["spec"]["name"] == "red_badge"
    print("Ambiguous texture failed verification and build, reimport recovered the separate badge")
    for name in ("", "missing"):
        save(project_source, [], [dict(record,TxtHash=name)])
        import_ink("ambiguous",True)
        assert not (root/"ambiguous").exists()
    print("YTD second entry selected by name, template retained, missing targets rejected")
    create_overlays(root/"fixtures")
    rows = []
    for index, extension in [(6,"png"),(7,"ytd"),(10,"dds")]:
        local = assets/(str(uuid.uuid4())+"."+extension)
        if extension == "png":
            png(local)
        elif extension == "dds":
            dds(local)
        else:
            shutil.copyfile(root/"fixtures"/f"mp_fm_faov_eyebrowm_{index:03}.ytd",local)
        rows.append(dict(Id=str(uuid.uuid4()), Position=index, TargetGender=1, IsDummy=False,
                         CreatorInfoData=dict(IsLocked=False), MainPath=local.name,
                         OriginalFileName=f"mp_fm_faov_eyebrowm_{index:03}.{extension}",
                         FileContentChecksum=hashlib.md5(local.read_bytes()).hexdigest()))
    locked = dict(rows[0], CreatorInfoData=dict(IsLocked=True), MainPath="absent.png",
                  OriginalFileName="mp_fm_faov_eyebrowm_008.png")
    unknown = dict(rows[0], CreatorInfoData={}, MainPath="absent.png",
                   OriginalFileName="mp_fm_faov_eyebrowm_009.png")
    source = root/"makeup.dctproj"
    opaque = dict(rows[1], OriginalFileName="stored.ytd")
    save(source,[dict(opaque,CreatorInfoData=dict(IsLocked=True)),opaque])
    report=call("inspect_durty_project",source=str(source),include_artwork=True)
    assert report["supported_makeup"]==1,report
    page=report["garments_page"]
    assert len(page)==1 and page[0]["slot"]=="Makeup" and "YTD" in page[0]["name"],page
    def recover(name,reject=False):
        return call("import_durty_project",source=str(source),root=str(assets),
                    destination=str(root/name),reject_changed=True,reject=reject,items=[0])
    recover("embedded_slot")
    recovered=root/"embedded_slot/pack.vcloth"
    slot="mp_fm_faov_eyebrowm_007.ytd"
    entries=json.loads(recovered.read_bytes())["makeup"]
    assert list(entries)==[slot]
    original=(assets/opaque["MainPath"]).read_bytes()
    assert (recovered.parent/entries[slot]).read_bytes()==original
    call("build_project",project=str(recovered),output=str(root),name="opaque_build")
    assert next((root/"opaque_build").rglob(slot)).read_bytes()==original
    save(source,[dict(opaque,FileContentChecksum="1"*32)])
    assert "checksum" in recover("wrong_digest",True).lower()
    assert not (root/"wrong_digest").exists()
    save(source,[dict(opaque,OriginalFileName="mp_fm_faov_eyebrowm_006.ytd")])
    assert "missing diffuse" in recover("wrong_slot",True).lower()
    assert not (root/"wrong_slot").exists()
    unrelated=assets/"unrelated.ytd"
    unrelated.write_bytes(original[:16]+zlib.compress(zlib.decompress(original[16:],-15).replace(
        b"mp_fm_faov_",b"unrelated__"))[2:-4])
    save(source,[dict(opaque,MainPath=unrelated.name,FileContentChecksum=hashlib.md5(unrelated.read_bytes()).hexdigest())])
    assert "no mp_fm_faov_" in recover("unrelated",True).lower()
    assert not (root/"unrelated").exists()
    save(source,[opaque,rows[1]])
    duplicate=call("import_durty_project",source=str(source),root=str(assets),
                   destination=str(root/"duplicate_slot"),reject=True)
    assert "duplicate makeup slot" in duplicate.lower(),duplicate
    assert not (root/"duplicate_slot").exists()
    print("Opaque YTD selection, embedded slot, exact export and conflicting metadata passed")
    # Managed filenames can be UUIDs. Require a unique explicit slot across
    # all candidate fields, including the original name when available.
    named = []
    for index, row in enumerate(rows):
        stem = Path(row["OriginalFileName"]).stem
        field = "TxtHash" if index == 1 else "TxdHash"
        named.append(dict(row, OriginalFileName="opaque", **{field:stem.upper()}))
    conflict = dict(named[0], TxtHash="mp_fm_faov_eyebrowm_099")
    unsafe = dict(named[0], TxdHash="../mp_fm_faov_eyebrowm_099")
    numeric = dict(named[0], TxdHash=1234)
    save(source, named+[conflict, unsafe, numeric, dict(named[0], CreatorInfoData=dict(IsLocked=True))])
    report = call("inspect_durty_project",source=str(source),include_artwork=True)
    assert report["supported_makeup"] == 3, report
    call("import_durty_project", source=str(source),root=str(assets),
         destination=str(root/"named"),reject_changed=True)
    saved = root/"named/pack.vcloth"
    expected = {Path(row["OriginalFileName"]).stem.lower()+".ytd" for row in rows}
    assert set(json.loads(saved.read_bytes())["makeup"]) == expected
    call("build_project",project=str(saved),output=str(root),name="namedslots")
    assert {f.name for f in (root/"namedslots").rglob("*.ytd")} == expected
    print("Explicit Durty texture and dictionary slot names survived save and build")
    mixed = root/"mixed.dctproj"
    dds(ink)
    save(mixed, [locked]+rows, [tattoo,dict(tattoo,IsDummy=True),badge])
    page = call("inspect_durty_project",source=str(mixed),include_artwork=True)
    assert [r["slot"] for r in page["garments_page"]] == ["Tattoo","Badge","Makeup","Makeup","Makeup"]
    page = call("inspect_durty_project",source=str(mixed),include_artwork=True,query="makeup",limit=1,offset=1)
    assert page["matched"]==3 and page["garments_page"][0]["index"]==3
    call("import_durty_project",source=str(mixed),root=str(assets),destination=str(root/"subset"),items=[3,1])
    subset=json.loads((root/"subset/pack.vcloth").read_bytes())
    assert set(subset["makeup"])=={"mp_fm_faov_eyebrowm_007.ytd"}
    assert len(subset["tattoos"])==1 and subset["tattoos"][0]["spec"]["badge"]
    save(source, [rows[2]])
    import zipfile
    archive=root/"face_dds.zip"
    with zipfile.ZipFile(archive,"w") as package:
        package.write(source,"project.dctproj")
        package.write(assets/rows[2]["MainPath"],"textures/"+rows[2]["MainPath"])
    call("import_durty_project",source=str(archive),destination=str(root/"face_dds"),reject_changed=True)
    assert list(json.loads((root/"face_dds/pack.vcloth").read_bytes())["makeup"])==["mp_fm_faov_eyebrowm_010.ytd"]
    save(source, rows+[locked,unknown])
    report = call("inspect_durty_project", source=str(source))
    assert report["supported_makeup"] == 3 and report["facial_overlays"]==5, report
    assert any("2 locked or unrecognized" in message for message in report["warnings"])
    destination = root/"managed"
    imported = call("import_durty_project",source=str(source),root=str(assets),destination=str(destination),reject_changed=True)
    assert imported["migration"]["supported_makeup"] == 3, imported
    project = destination/"pack.vcloth"
    data = json.loads(project.read_bytes())
    expected = {f"mp_fm_faov_eyebrowm_{index:03}.ytd" for index in (6,7,10)}
    assert set(data["makeup"]) == expected, data
    assert not data.get("items"), data
    assert imported["migration"]["verified_assets"]==3
    assets.rename(root/"offline")
    call("build_project", project=str(project),output=str(root),name="built")
    for name, file in data["makeup"].items():
        built, = (root/"built").rglob(name)
        assert built.read_bytes() == (destination/file).read_bytes()
    (root/"offline").rename(assets)
    opaque = assets/(str(uuid.uuid4())+".dds")
    dds(opaque, alpha=255)
    opaque_row = dict(rows[2], MainPath=opaque.name,
                      FileContentChecksum=hashlib.md5(opaque.read_bytes()).hexdigest())
    save(source, [opaque_row])
    rejected = root/"opaque"
    message = call("import_durty_project", reject=True, source=str(source),
                   root=str(assets), destination=str(rejected), reject_changed=True)
    assert "transparen" in message.lower() or "alpha" in message.lower(), message
    assert not rejected.exists()
    for label, bad_rows in [("duplicate",[rows[0],dict(rows[0],Id=str(uuid.uuid4()))]),
                            ("checksum",[dict(rows[0],FileContentChecksum="0"*32)])]:
        save(source,bad_rows)
        rejected = root/label
        message=call("import_durty_project",reject=True,source=str(source),root=str(assets),
             destination=str(rejected),reject_changed=True)
        assert label in message.lower(),message
        assert not rejected.exists()
print("Durty PNG/DDS/YTD makeup import, build, trust filtering and rejection checks passed")
