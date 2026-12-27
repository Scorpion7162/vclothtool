"""Compare Durty placement metadata with its saved project and edited copy."""
import argparse
from pathlib import Path
import json
import os
import subprocess
import sys
import tempfile

parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
parser.add_argument("exe", type=Path)
parser.add_argument("--desktop", action="store_true")
parser.add_argument("--mesh-test", action="store_true")
args = parser.parse_args()
if args.mesh_test and not args.desktop:
    parser.error("--mesh-test requires --desktop")
if args.mesh_test and not os.getenv("VCLOTH_SAMPLE"):
    parser.error("Set VCLOTH_SAMPLE for --mesh-test")

root = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(root / "target/dctinspect"))
import msgpack
import lz4.block

exe = args.exe.resolve()
source = root / "target/durty-badge-ui/groups.dctproj"
encoded = msgpack.unpackb(source.read_bytes(), strict_map_key=False)
sizes = msgpack.Unpacker()
sizes.feed(encoded[0].data)
data = msgpack.unpackb(b"".join(lz4.block.decompress(b, n) for b, n in zip(encoded[1:], sizes)),
                       strict_map_key=False)
expected = {row["NameHash"].lower(): (row["TattooFacing"], row["UpdateGroup"])
            for row in data["DecorationData"]}
assert len(expected) == 91

def call(tool, reject=False, **arguments):
    request = dict(jsonrpc="2.0", id=1, method="tools/call", params=dict(name=tool, arguments=arguments))
    reply = json.loads(subprocess.check_output([str(exe), "--mcp"],
                      input=(json.dumps(request)+"\n").encode(), timeout=180))
    assert "error" not in reply, reply
    result = reply["result"]
    if reject:
        assert result.get("isError"),result
        return result["content"][0]["text"]
    assert not result.get("isError"), result
    return result

def check(path):
    specs = [d["spec"] for d in json.loads(path.read_bytes())["tattoos"]]
    assert len(specs) == len(expected)
    assert {s["name"]: (s["durty_facing"], s["durty_update_group"]) for s in specs} == expected
    return specs

def check_overlays(dump):
    rows = dump["Overlays"]
    assert len(rows) == len(expected), len(rows)
    names = {row["OverlayName"].lower() for row in rows}
    assert names == expected.keys(), names ^ expected.keys()

with tempfile.TemporaryDirectory() as work:
    folder = Path(work)
    call("import_durty_project", source=str(source), root=str(source.parent/"clothproject_jj/data"),
         destination=str(folder/"managed"), items=list(range(1,92)), reject_changed=True)
    original = folder/"managed/pack.vcloth"
    specs = check(original)
    for spec in specs:
        assert spec.get("facing") == ("TATTOO_FRONT" if spec["durty_facing"] == 2 else None)
        assert spec.get("update_group") == ("torsoDecal" if spec["durty_update_group"] == 90 else None)
    call("edit_tattoo", project=str(original), destination=str(folder/"edited"),
         tattoo=0, facing="TATTOO_BACK", update_group="ARM_LEFT_UPPER", shop=True)
    edited = folder/"edited/pack.vcloth"
    assert check(edited)[0]["facing"] == "TATTOO_BACK"
    call("edit_tattoo", project=str(edited), destination=str(folder/"matched"),
         tattoo=0, apply_matching_facing=True, apply_matching_update_group=True)
    matched = check(folder/"matched/pack.vcloth")
    before = check(edited)
    for old, new in zip(before, matched):
        for field in ("facing", "update_group"):
            code = "durty_" + field
            value = old.get(field)
            if value is None and old[code] == before[0][code]:
                value = before[0][field]
            assert new.get(field) == value, (field, old, new)
    assert any(a.get("facing") != b.get("facing") for a,b in zip(before, matched))
    print("Batch placement filled matching unset fields and preserved other entries.")
    assert check(original) == specs
    call("build_project", project=str(edited), output=str(folder), name="placement")
    shop = next((folder/"placement").rglob("shop_tattoo.meta")).read_text()
    assert "TATTOO_BACK" in shop and "ARM_LEFT_UPPER" in shop
    print("91 Durty placement pairs survived import and edit. Facing and group overrides exported.")

    import shutil
    # Use the native save's identities with controlled placement tokens.
    assets=folder/"placement_assets"
    shutil.copytree(source.parent/"clothproject_jj/data",assets)
    call("build_project",project=str(original),output=str(folder),name="reference",tattoos_dump=True)
    dump=json.loads((folder/"reference/tattoos_dump.json").read_bytes())
    check_overlays(dump)
    for row in dump["Overlays"]:
        row.update(Facing="TATTOO_RIGHT",UpdateGroup="ARM_RIGHT_FULL_SLEEVE")
    def migrate(label):
        (assets/"tattoos_dump.json").write_text(json.dumps(dump))
        result=call("import_durty_project",source=str(source),root=str(assets),
                    destination=str(folder/label),items=list(range(1,92)),reject_changed=True)
        return check(folder/label/"pack.vcloth"),json.loads(result["content"][0]["text"])["warnings"]
    recovered,warnings=migrate("recovered")
    assert any("Recovered placement" in w for w in warnings),warnings
    for spec in recovered:
        assert spec["facing"]==("TATTOO_FRONT" if spec["durty_facing"]==2 else "TATTOO_RIGHT")
        assert spec["update_group"]==("torsoDecal" if spec["durty_update_group"]==90 else "ARM_RIGHT_FULL_SLEEVE")
    call("build_project",project=str(folder/"recovered"),output=str(folder),name="restored",tattoos_dump=True)
    exported=json.loads((folder/"restored/tattoos_dump.json").read_bytes())
    check_overlays(exported)
    by_name={s["name"]:s for s in recovered}
    for row in exported["Overlays"]:
        spec=by_name[row["OverlayName"].lower()]
        assert (row["Facing"],row["UpdateGroup"])==(spec["facing"],spec["update_group"])
    def selective(label):
        (assets/"tattoos_dump.json").write_text(json.dumps(dump))
        call("import_durty_project",source=str(source),root=str(assets),
             destination=str(folder/label),items=[1,4],reject_changed=True)
        rows=json.loads((folder/label/"pack.vcloth").read_bytes())["tattoos"]
        return [r["spec"] for r in rows]
    def placement(s):
        return s["name"],s.get("facing"),s.get("update_group")
    selected=selective("selected")
    assert [placement(s) for s in selected]==[placement(recovered[i]) for i in (0,3)]
    import zipfile
    def archive(label,duplicate=False):
        path=folder/(label+".zip")
        with zipfile.ZipFile(path,"w") as z:
            z.writestr("pack/data/TATTOOS_DUMP.JSON",json.dumps(dump))
            z.writestr("old/tattoos_dump.json","unrelated")
            z.write(source,"pack/groups.dctproj")
            if duplicate:z.writestr("pack/tattoos_dump.json",json.dumps(dump))
            for asset in assets.iterdir():
                if asset.suffix.lower()!=".json":z.write(asset,"pack/data/"+asset.name)
        return str(path)
    def zip_specs(tool,src,label):
        dest=folder/label
        options=dict(items=[1,4]) if tool=="import_durty_project" else {}
        reply=call(tool,source=src,destination=str(dest),**options)
        manifest=Path(json.loads(reply["content"][0]["text"])["project"])
        assert manifest.is_relative_to(dest)
        return [placement(r["spec"]) for r in json.loads(manifest.read_bytes())["tattoos"]]
    packed=archive("nested")
    assert zip_specs("import_durty_project",packed,"picked_zip")==list(map(placement,selected))
    assert zip_specs("import_project_zip",packed,"all_zip")==list(map(placement,recovered))
    ambiguous=archive("ambiguous",duplicate=True)
    for tool in ("import_project_zip","import_durty_project"):
        dest=folder/("duplicate_"+tool)
        error=call(tool,reject=True,source=ambiguous,destination=str(dest))
        assert "Multiple tattoo dumps" in error and not dest.exists(),error
    print("Selective Durty and automatic project ZIP imports preserved placement")
    call("build_project",project=str(folder/"selected"),output=str(folder),name="subset",tattoos_dump=True)
    subset=json.loads((folder/"subset/tattoos_dump.json").read_bytes())
    assert len(subset["Overlays"])==2
    assert {r["OverlayName"].lower() for r in subset["Overlays"]}=={s["name"] for s in selected}
    full=dump["Overlays"]
    dump["Overlays"]=list(reversed(subset["Overlays"]))
    assert [placement(s) for s in selective("trimmed")]==[placement(s) for s in selected]
    dump["Overlays"]=full[:-1]+[full[-2]]
    assert [placement(s) for s in selective("duplicate_other")]==[placement(specs[i]) for i in (0,3)]
    dump["Overlays"]=full
    assert dump["Overlays"][-1]["OverlayName"].lower() not in {s["name"] for s in selected}
    dump["Overlays"][-1]["OverlayHash"]^=1
    stale_zip=archive("stale_pack")
    assert zip_specs("import_durty_project",stale_zip,"stale_zip")==[placement(specs[i]) for i in (0,3)]
    assert [placement(s) for s in selective("invalid_other")]==[placement(specs[i]) for i in (0,3)]
    print("Selective placement recovery checked an unselected final preset before applying changes")
    stale,warnings=migrate("stale")
    assert any("Skipped tattoos_dump.json" in w for w in warnings),warnings
    assert [(s.get("facing"),s.get("update_group")) for s in stale]==[(s.get("facing"),s.get("update_group")) for s in specs]
    print("91 overlay placements exported, known codes preserved and stale final hash rejected atomically")
    duplicate=folder/"duplicate"
    shutil.copytree(edited.parent,duplicate)
    result=call("resource_report",resources=[dict(project=str(edited),name="one"),
                dict(project=str(duplicate),name="two")],limit=500)
    duplicates=json.loads(result["content"][0]["text"])["duplicates"]
    for kind,count in [("overlay_preset",91),("overlay_dictionary",91),("tattoo_shop_id",1)]:
        assert sum(row["kind"]==kind for row in duplicates)==count,kind
    print("Report found 91 shared presets, 91 dictionaries and one listed shop ID")
    if args.mesh_test:
        source_mesh = next(Path(os.environ["VCLOTH_SAMPLE"]).glob("*jbib_000_u.ydd"))
        mesh = edited.with_name(edited.name+".assets")/"placement.ydd"
        shutil.copyfile(source_mesh,mesh)
        project=json.loads(edited.read_bytes())
        project["zone_meshes"]=[dict(female=True,zone="LeftArm",path=mesh.relative_to(edited.parent).as_posix())]
        edited.write_text(json.dumps(project))
    if args.desktop:
        # Give two native rows a shared group code and protect one explicit override.
        project=json.loads(edited.read_bytes())
        for i in (1,2):
            spec=project["tattoos"][i]["spec"]
            spec["durty_update_group"]=0
            expected[spec["name"]]=(spec["durty_facing"],0)
        project["tattoos"][2]["spec"]["update_group"]="keepGroup"
        edited.write_text(json.dumps(project))
        subprocess.run([sys.executable, str(root/"scripts/test_windows_dialog.py"), str(exe),
                        "--tattoo-group",*(["--mesh-test"] if args.mesh_test else []),str(edited)],check=True,timeout=90)
        assert check(edited)[0]["update_group"] == "testgroup"
        call("build_project",project=str(edited),output=str(folder),name="desktopgroup")
        shop = next((folder/"desktopgroup").rglob("shop_tattoo.meta")).read_text()
        assert "TATTOO_LEFT" in shop and "testgroup" in shop
        print("Desktop overrides reached FiveM shop metadata")
