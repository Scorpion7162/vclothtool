"""Use a local ShopPedApparel record and sample garment to exercise the packaged app."""
import json, os, shutil, subprocess, sys, tempfile
from pathlib import Path
import xml.etree.ElementTree as ET

exe = Path(sys.argv[1]).resolve()
sample = Path(os.environ["VCLOTH_SAMPLE"])
entry = next(e for e in ET.parse(sys.argv[2]).findall("pedComponents/Item")
             if e.findtext("eCompType") == "PV_COMP_JBIB"
             and e.find("localDrawableIndex").get("value") == "0"
             and e.find("textureIndex").get("value") == "0")

def call(tool, **arguments):
    message = dict(jsonrpc="2.0", id=1, method="tools/call", params=dict(name=tool, arguments=arguments))
    result = json.loads(subprocess.check_output([exe, "--mcp"], input=(json.dumps(message)+"\n").encode(), timeout=60))
    assert not result["result"].get("isError"), result

def fields(item):
    return (item.tag, item.attrib, (item.text or "").strip(), [fields(c) for c in item])

with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    source = root/"source"
    source.mkdir()
    for pattern in ["*jbib_000_u.ydd", "*jbib_diff_000_a_uni.ytd"]:
        shutil.copy(next(sample.glob(pattern)), source)
    for n, name in enumerate(["original", "rebuilt"]):
        dest = root/f"project{n}"
        call("import_project",source=str(source),destination=str(dest),gender="female",addon=True)
        project = dest/"pack.vcloth"
        if n:
            assert "0" in json.loads(project.read_bytes())["items"][0]["shop_entries"]
        call("build_project", project=str(project),name=name,output=str(root))
        source = root/name
        meta = next(source.glob("mp_f*.meta"))
        tree = ET.parse(meta)
        if n:
            assert fields(tree.find("pedComponents/Item")) == fields(entry)
        else:
            tree.find("pedComponents").append(entry)
            tree.write(meta,encoding="utf-8",xml_declaration=True)
    print("Shop entry fields matched after packaged MCP import and rebuild")


    revision = root/"priced"
    original = project.read_bytes()
    call("edit_project", project=str(project), item=0, slot="uppr", destination=str(revision),
         shop_restrictions={"texture":0,"tags":["ALLOW_TIES","HAT"]},
         shop_price={"texture":0,"price":1250},shop_store={"texture":0,"store":"CLO_SHOP_CAR_MEET"})
    assert original == project.read_bytes()
    call("build_project",project=str(revision/"pack.vcloth"),name="edited",output=str(root))
    edited = ET.parse(next((root/"edited").glob("mp_f*.meta"))).find("pedComponents/Item")
    entry.find("eCompType").text="PV_COMP_UPPR"
    entry.find("cost").set("value","1250")
    entry.find("eShopEnum").text="CLO_SHOP_CAR_MEET"
    tags=entry.find("restrictionTags")
    tags.clear()
    for tag in ("ALLOW_TIES","HAT"):
        ET.SubElement(tags,"Item").text=tag
    assert fields(edited) == fields(entry)
    print("MCP restriction, store and price revision preserved other shop fields and source project")
    reopened = root/"reopened"
    call("import_project",source=str(root/"edited"),destination=str(reopened),gender="female",addon=True)
    garment = json.loads((reopened/"pack.vcloth").read_bytes())["items"][0]
    assert garment["slot"] == "uppr"
    assert fields(ET.fromstring(garment["shop_entries"]["0"])) == fields(entry)
    print("Updated shop category survived resource reimport")
    batch_source = root/"batch"
    batch_source.mkdir()
    for asset in (root/"source").iterdir():
        for number in range(3):
            shutil.copy(asset,batch_source/asset.name.replace("_000_",f"_{number:03}_"))
    call("import_project",source=str(batch_source),destination=str(root/"three"),gender="female",addon=True)
    call("bulk_edit_project",project=str(root/"three"),destination=str(root/"marked"),items=[0,2],slot="uppr",shop={"price":375})
    call("build_project",project=str(root/"marked"),name="markedpack",output=str(root))
    call("import_project",source=str(root/"markedpack"),destination=str(root/"again"),gender="female",addon=True)
    garments = json.loads((root/"again"/"pack.vcloth").read_bytes())["items"]
    assert sorted(g["slot"] for g in garments)==["jbib","uppr","uppr"]
    for g in garments:
        if g["slot"]=="uppr":
            shop = ET.fromstring(g["shop_entries"]["0"])
            assert shop.findtext("eCompType")=="PV_COMP_UPPR" and shop.find("cost").get("value")=="375"
        else:
            assert not g.get("shop_entries")
    print("Bulk category and pricing survived export and reimport with unmarked garment intact")
    call("reserve_slots",project=str(root/"three"),destination=str(root/"reserved"),append_drawables=[2])
    blocked=root/"blocked"
    try:
        call("bulk_edit_project",project=str(root/"reserved"),destination=str(blocked),items=[0,3],slot="uppr")
    except AssertionError as error:
        assert "Unmark reserved drawable" in str(error),error
    else:
        raise AssertionError("Changed a reserved drawable")
    assert not blocked.exists()
    assert json.loads((root/"reserved"/"pack.vcloth").read_bytes())["items"][0]["slot"]=="jbib"
    print("Reserved drawable blocked the complete revision")
