"""Packaged Durty custom mask migration. The YDR is a packaging fixture only."""
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import zlib
import zipfile

sys.path.insert(0, "target/dctinspect")
import msgpack
import lz4.block

exe = Path(sys.argv[1]).resolve()


def call(tool, **args):
    request = dict(jsonrpc="2.0", id=1, method="tools/call", params=dict(name=tool, arguments=args))
    raw = subprocess.check_output([exe, "--mcp"], input=(json.dumps(request)+chr(10)).encode(), timeout=90)
    result = json.loads(raw)["result"]
    assert not result.get("isError"), result
    return json.loads(result["content"][0]["text"])


def game_id(name):
    h = 0
    for byte in name.encode():
        h = ((h+byte)*1025) & 0xffffffff
        h ^= h >> 6
    h = h*9 & 0xffffffff
    return (h ^ (h >> 11))*32769 & 0xffffffff


def archetype(model, texture, other=None):
    data = bytearray(1024)
    def put(i, n):
        struct.pack_into("<I",data,i,n)
    put(16,int.from_bytes(b"0DRP","little"))
    put(28,2)
    put(48,0x50000080)
    put(76,3)
    for i,(kind,size,addr) in enumerate([(7,32,176),(3649811809,80,208),(2195127427,160,288)]):
        struct.pack_into("<III",data,128+16*i,kind,size,0x50000000+addr)
    put(232,65537)
    put(240,65537)
    put(192,65539)
    put(392,game_id(model))
    put(396,game_id(texture))
    put(412,2)
    put(416,game_id(model))
    if other:
        put(240,0x20002)
        put(164,304)
        put(200,(160<<12)|3)
        data[448:592]=data[304:448]
        put(536,game_id(other))
        put(560,game_id(other))
    return struct.pack("<4sIII",b"RSC7",2,0x04000000,0x20000000)+zlib.compress(data)[2:-4]


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    source = root/"assets"
    source.mkdir()
    sample = Path(os.environ["VCLOTH_SAMPLE"]).parent/"p_head"
    shutil.copyfile(next(sample.glob("*p_head_000.ydd")),source/"hat.ydd")
    shutil.copyfile(next(sample.glob("*p_head_diff_000_a.ytd")),source/"hat.ytd")
    row = dict(IsDummy=False, CreatorInfoData=dict(IsLocked=False),ClothType=1,DrawableType=12,
               DrawableSkinType=0,TargetGender=1,Position=0,MainPath="hat.ydd",
               Textures=[dict(Position=0,FilePath="hat.ytd",IsDummy=False)],
               PedPropOptions=dict(FirstPersonData=dict(FpsPropModel="studio_visor")))
    data = msgpack.packb(dict(SaveVersion=5,ClothData=[row],DecorationData=[],FacialoverlayData=[]))
    save = root/"visor.dctproj"
    save.write_bytes(msgpack.packb([msgpack.ExtType(98,msgpack.packb(len(data))),
                                   lz4.block.compress(data,store_size=False)]))
    def migrate(name):
        call("import_durty_project",source=str(save),root=str(source),destination=str(root/name))
        return json.loads((root/name/"pack.vcloth").read_bytes())["items"][0]
    def pending(name):
        state=migrate(name)
        assert not state.get("first_person_mask")
        assert any("studio_visor" in option for option in state["durty_options"]["switches"])
    pending("absent")
    visor = source/"studio_visor.ydr"
    visor.write_bytes(b"RSC7"+bytes(28))
    meta = source/"studio_visor.ytyp"
    meta.write_bytes(archetype("studio_visor","visor_tex"))
    pending("missing_texture")
    texture = source/"visor_tex.ytd"
    shutil.copyfile(source/"hat.ytd",texture)
    duplicate = source/"duplicate"
    duplicate.mkdir()
    shutil.copyfile(visor,duplicate/visor.name)
    pending("ambiguous")
    (duplicate/visor.name).unlink()
    meta.write_bytes(archetype("different_visor","visor_tex"))
    pending("wrong_archetype")
    meta.write_bytes(archetype("studio_visor","visor_tex"))
    saved = migrate("complete")
    assert saved["first_person_mask"]["model"]=="studio_visor",saved
    assert not saved.get("durty_options")
    originals = {f.name:f.read_bytes() for f in (visor,meta,texture)}
    meta=meta.rename(source/"pack-definitions.ytyp")
    competing=source/"another.ytyp"
    shutil.copyfile(meta,competing)
    pending("duplicate_archetypes")
    competing.write_bytes(archetype("unrelated","visor_tex"))
    renamed=migrate("renamed")
    assert renamed["first_person_mask"]["custom"]["archetypes"]
    archive=root/"visor.zip"
    with zipfile.ZipFile(archive,"w") as package:
        for path in [save,*source.iterdir()]:
            if path.is_file():
                package.write(path,"pack/"+path.name)
    meta.write_bytes(archetype("studio_visor","visor_tex","second_visor"))
    shutil.copyfile(visor,source/"second_visor.ydr")
    shutil.copyfile(source/"hat.ydd",source/"second.ydd")
    second=dict(row,Position=1,MainPath="second.ydd",
                PedPropOptions=dict(FirstPersonData=dict(FpsPropModel="second_visor")))
    data=msgpack.packb(dict(SaveVersion=5,ClothData=[row,second],DecorationData=[],FacialoverlayData=[]))
    save.write_bytes(msgpack.packb([msgpack.ExtType(98,msgpack.packb(len(data))),
                                   lz4.block.compress(data,store_size=False)]))
    migrate("shared")
    shared=json.loads((root/"shared/pack.vcloth").read_bytes())["items"]
    assert [r["first_person_mask"]["model"] for r in shared]==["studio_visor","second_visor"]
    source.rename(root/"offline")
    call("import_durty_project",source=str(archive),destination=str(root/"zip_project"))
    packed=json.loads((root/"zip_project/pack.vcloth").read_bytes())["items"][0]
    assert packed["first_person_mask"]["custom"]["texture"]
    call("build_project",project=str(root/"complete"),output=str(root),name="visorpack")
    for name,raw in originals.items():
        out, = (root/"visorpack").rglob(name)
        assert out.read_bytes()==raw
    def invalid(pack, expected):
        report=call("verify_resource",source=str(pack))
        assert not report["valid"] and any(expected.lower() in error.lower() for error in report["errors"]), (expected, report)
    resource=root/"visorpack"
    external=next(resource.rglob("visor_tex.ytd"))
    external.unlink()
    invalid(resource,"texture dictionary")
    external.write_bytes(originals[external.name])
    definition=next(resource.rglob("studio_visor.ytyp"))
    definition.write_bytes(archetype("another_model","visor_tex"))
    invalid(resource,"archetype")
    definition.write_bytes(originals[definition.name])
    drawable=next(resource.rglob("studio_visor.ydr"))
    drawable.write_bytes(b"not a drawable!!")
    invalid(resource,"RSC7")
    drawable.write_bytes(originals[drawable.name])
    streamed=next((root/"visorpack").rglob("studio_visor.ytyp"))
    streamed.rename(streamed.with_name("collection-meta.ytyp"))
    manifest=root/"visorpack/fxmanifest.lua"
    manifest.write_bytes(manifest.read_bytes().replace(b"studio_visor.ytyp",b"collection-meta.ytyp"))
    report=call("verify_resource",source=str(root/"visorpack"))
    assert report["valid"],report
    registered=manifest.read_bytes()
    manifest.write_bytes(b"".join(line for line in registered.splitlines(True) if b"DLC_ITYP_REQUEST" not in line))
    report=call("verify_resource",source=str(root/"visorpack"))
    assert not report["valid"] and any("DLC_ITYP_REQUEST" in e for e in report["errors"]),report
    duplicate_definition=resource/"stream"/"also_visor.ytyp"
    duplicate_definition.write_bytes(originals["studio_visor.ytyp"])
    manifest.write_bytes(registered+b"\ndata_file 'DLC_ITYP_REQUEST' 'stream/also_visor.ytyp'\n")
    invalid(resource,"ambiguous")
    duplicate_definition.unlink()
    manifest.write_bytes(registered)
    call("import_project",source=str(root/"visorpack"),destination=str(root/"again"),gender="female",addon=True)
    again=json.loads((root/"again/pack.vcloth").read_bytes())["items"][0]
    assert again["first_person_mask"]["custom"]["texture"]
    call("build_project",project=str(root/"again"),output=str(root),name="rewritten")
    assert next((root/"rewritten").rglob("studio_visor.ytyp")).read_bytes()==originals["studio_visor.ytyp"]
    call("build_project",project=str(root/"shared"),output=str(root),name="twovisors")
    assert len(list((root/"twovisors").rglob("*.ytyp")))==1,[i["first_person_mask"]["custom"] for i in shared]
    assert (root/"twovisors/fxmanifest.lua").read_text().count("DLC_ITYP_REQUEST")==1
    report=call("verify_resource",source=str(root/"twovisors"))
    assert report["valid"],report
    second_file=next((root/"twovisors").rglob("second_visor.ydr"))
    second_file.unlink()
    invalid(root/"twovisors","second_visor.ydr")
    second_file.write_bytes(originals["studio_visor.ydr"])
    print("Rejected missing external texture, mismatched declaration, bad YDR and missing shared drawable")
    call("import_project",source=str(root/"twovisors"),destination=str(root/"pair"),gender="female",addon=True)
    pair=json.loads((root/"pair/pack.vcloth").read_bytes())["items"]
    assert {item["first_person_mask"]["model"] for item in pair}=={"studio_visor","second_visor"}
    print("Two custom visors shared one registered YTYP through export and reimport")
    print("Renamed YTYP survived folder, ZIP and FiveM import and rebuild")
    print("Custom mask recovered, exported offline and reimported. Missing and ambiguous assets stayed pending.")
