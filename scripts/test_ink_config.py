"""Check generated tattoo config with a stock Lua runtime and synthetic artwork."""
import json
import struct
import xml.etree.ElementTree as ET
import subprocess
import sys
import tempfile
import zlib
from pathlib import Path
from PIL import Image

with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    raw = bytearray(1024)
    for at, ptr in [(48, 0x50000040), (64, 0x50000050), (120, 0x500000F0), (192, 0x60000000)]:
        struct.pack_into("<I", raw, at, ptr)
    raw[56] = raw[173] = 1
    raw[160] = raw[162] = 4
    raw[166] = 16
    raw[168] = 21
    raw[240:244] = b"mark"
    template = root / "template.ytd"
    template.write_bytes(struct.pack("<4sIII", b"RSC7", 13, 0x08000000, 0xd8000000) + zlib.compress(raw)[2:-4])
    png = root / "ink.png"
    image = Image.new("RGBA", (4, 4), (50, 60, 70, 128))
    image.putpixel((0, 0), (0, 0, 0, 0))
    image.save(png)
    designs = []
    for name, female, zone in [("rose", True, "LeftArm"), ("oak", False, "Torso"), ("private", True, "Head")]:
        spec = dict(name=name, female=female, zone=zone, cost=175 if female else 50, position=[0.5]*2,
                    scale=[0.15]*2, rotation=0, shop=name!="private",
                    labels={"en":'Rose "ink" & <leaf>'} if female else {})
        designs.append(dict(png=png.name, template=template.name, entry=0, spec=spec))
    project = root / "ink.vcloth"
    project.write_text(json.dumps(dict(tattoos=designs, addon=True)))
    req = dict(jsonrpc="2.0", id=1, method="tools/call", params=dict(name="build_project",
               arguments=dict(project=str(project), output=str(root/"output"), name="ink", inspector=True)))
    result = json.loads(subprocess.check_output([str(Path(sys.argv[1]).resolve()), "--mcp"], input=(json.dumps(req)+"\n").encode()))
    assert not result["result"].get("isError"), result
    config, = root.rglob("illenium-tattoos.lua.txt")
    guide=(config.parent/"INSTALL.md").read_text()
    assert "ensure ink\n" in guide and "rcoreAddonTattoos_vcloth.json" in guide
    assert "vcloth_ink" not in guide
    info = json.loads((config.parent/"tattoos-info.json").read_bytes())
    assert [r["preset"] for r in info]==["rose","oak","private"]
    assert info[0]["price"]==175 and info[0]["labels"]==designs[0]["spec"]["labels"]
    assert not info[-1]["shop"]
    assert all((config.parent/r["dictionary"]).is_file() for r in info)
    print("Tattoo inspector matched shop and unlisted designs to packed dictionaries")
    assert "private" not in config.read_text()
    rows = json.loads((config.parent/"AllTattoos.json").read_bytes())
    assert rows == [
        dict(Collection="rose_overlays",Name="ROSE",HashNameMale="",HashNameFemale="rose",Zone="ZONE_LEFT_ARM",Price=175),
        dict(Collection="oak_overlays",Name="OAK",HashNameMale="oak",HashNameFemale="",Zone="ZONE_TORSO",Price=50)
    ], rows
    assert "private" not in (config.parent/"esx-tattooshop.lua.txt").read_text()
    xml = ET.parse(config.parent / "PedDecalOverlays.xml")
    assert xml.getroot().tag == "PedDecalOverlays"
    assert len(xml.findall(".//OVERLAY")) == 2
    for model, game_hash, zone, name, caption in [
        ("mp_f_freemode_01","0x9c9effd8","ZONE_LEFT_ARM","rose",'Rose "ink" & <leaf>'),
        ("mp_m_freemode_01","0x705e61f2","ZONE_TORSO","oak","oak"),
    ]:
        ped, = xml.findall(f"./Ped[@name='{model}']")
        assert ped.get("hash") == game_hash
        entry, = ped.findall(f"./TYPE_TATTOO/{zone}/OVERLAY")
        assert entry.attrib == dict(collection=name+"_overlays",name=name,caption=caption)
    assert "PedDecalOverlays" not in (config.parent / "fxmanifest.lua").read_text()
    print("Menyoo XML matched both ped hashes, zones and escaped captions.")
    rcore_file="rcoreAddonTattoos_vcloth.json"
    names_file="rcore-tattooNames.lua.txt"
    shop=json.loads((config.parent/rcore_file).read_bytes())
    assert len(shop)==2 and shop[0]["name"]!=shop[1]["name"]
    for row,reference in zip(shop,rows,strict=True):
        assert row["permissions"]=={"jobs":[],"identifiers":[]}
        assert row["name"].startswith("VCT_")
        for field,source in [("collection","Collection"),("hashFemale","HashNameFemale"),
                             ("hashMale","HashNameMale"),("price","Price"),("zone","Zone")]:
            assert row[field]==reference[source]
    names=(config.parent/names_file).read_text()
    check_names="local names={"+names+"}\n"
    for row,label in zip(shop,[designs[0]["spec"]["labels"]["en"],"oak"],strict=True):
        check_names+=f'assert(names["{row["name"]}"]=={json.dumps(label)})\n'
    subprocess.run(["lua","-"],input=check_names.encode(),check=True)
    designs[0]["spec"]["labels"]["en"]="Renamed"
    project.write_text(json.dumps(dict(tattoos=designs[::-1],addon=True)))
    req["params"]["arguments"]["output"]=str(root/"renamed")
    result=json.loads(subprocess.check_output([str(Path(sys.argv[1]).resolve()),"--mcp"],input=(json.dumps(req)+"\n").encode()))
    assert not result["result"].get("isError"),result
    assert json.loads(next((root/"renamed").rglob(rcore_file)).read_bytes())==shop[::-1]
    assert "Renamed" in next((root/"renamed").rglob(names_file)).read_text()
    print("rcore list, display names, stable purchase keys and unlisted designs verified")
    check = """
Config = {TattooList={old={{nameHash="retained"}}},TattooCategories={{value="old"}}}
dofile("esx-tattooshop.lua.txt")
dofile("esx-tattooshop.lua.txt")
assert(#Config.TattooCategories==3 and Config.TattooList.old[1].nameHash=="retained")
assert(Config.TattooCategories[2].name=='Rose "ink" & <leaf> (F)')
assert(Config.TattooCategories[3].value=="oak_overlays")
local rose=Config.TattooList.rose_overlays[1]
assert(rose.nameHash=="rose" and rose.price==175 and rose.addedX<0 and type(rose.rotZ)=="number")
assert(Config.TattooList.oak_overlays[1].price==50)
assert(not Config.TattooList.private_overlays)

Config = {Tattoos={ZONE_TORSO={{name="existing"}}}}
dofile("illenium-tattoos.lua.txt")
dofile("illenium-tattoos.lua.txt")
local t = Config.Tattoos
assert(#t.ZONE_TORSO==2 and t.ZONE_TORSO[1].name=="existing")
assert(t.ZONE_TORSO[2].hashMale=="oak" and t.ZONE_TORSO[2].hashFemale=="")
assert(#t.ZONE_LEFT_ARM==1 and not t.ZONE_HEAD)
local a=t.ZONE_LEFT_ARM[1]
assert(a.hashFemale=="rose" and a.hashMale=="" and a.label=='Rose "ink" & <leaf>')
assert(a.collection=="rose_overlays" and a.zone=="ZONE_LEFT_ARM")
"""
    subprocess.run(["lua", "-"], cwd=config.parent, input=check.encode(), check=True)
    print("ESX, illenium and AllTattoos JSON verified with prices, gender, zones and quoted labels.")
    for design in designs:
        design["spec"]["shop"] = False
    project.write_text(json.dumps(dict(tattoos=designs, addon=True)))
    output = root/"private-output"
    req["params"]["arguments"]["output"] = str(output)
    result = json.loads(subprocess.check_output([str(Path(sys.argv[1]).resolve()), "--mcp"], input=(json.dumps(req)+"\n").encode()))
    assert not result["result"].get("isError"), result
    assert list(output.rglob("*.ytd"))
    for filename in (rcore_file,names_file,"PedDecalOverlays.xml", "AllTattoos.json", "esx-tattooshop.lua.txt", "illenium-tattoos.lua.txt"):
        assert not list(output.rglob(filename))
    assert "Tattoo shops" not in next(output.rglob("INSTALL.md")).read_text()
    print("No shop files for private-only packs.")

