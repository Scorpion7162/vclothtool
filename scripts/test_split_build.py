"""Verify FiveM build-only texture splitting with a real clothing sample."""
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from file_snapshot import snapshot

exe, source = map(Path, sys.argv[1:3])


def call(tool, **arguments):
    request = dict(jsonrpc="2.0", id=1, method="tools/call",
                   params=dict(name=tool, arguments=arguments))
    output = subprocess.check_output([str(exe.resolve()), "--mcp"],
                                    input=(json.dumps(request) + "\n").encode(), timeout=90)
    result = json.loads(output)["result"]
    assert not result.get("isError"), result
    if tool=="preview_outfit":
        return result["content"][0]["data"]
    return json.loads(result["content"][0]["text"])


with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    assets = root / "assets"
    assets.mkdir()
    model = next(source.glob("*jbib_000_u.ydd"))
    texture = next(source.glob("*jbib_diff_000_a_uni.ytd"))
    shutil.copyfile(model, assets / model.name)
    for letter in [*"abcdefghijklmnopqrstuvwxyz", "aa", "ab"]:
        shutil.copyfile(texture, assets / texture.name.replace("_a_uni", f"_{letter}_uni"))
    seed = root / "seed"
    call("import_project", source=str(assets), destination=str(seed), gender="female", addon=True)
    project = seed / "pack.vcloth"
    rows = json.loads(project.read_bytes())["items"]
    assert len(rows) == 1 and len(rows[0]["textures"]) == 28
    before = snapshot(seed)
    args = dict(project=str(project), output=str(root), name="split")
    call("build_project", **args)
    stream = root / "split" / "stream"
    assert len(list(stream.rglob("*.ydd"))) == 2
    assert len(list(stream.rglob("*.ytd"))) == 28
    assert snapshot(seed) == before
    print("FiveM add-on built 26 + 2 textures from one garment. Source project unchanged.")
    # Distinct stand-ins make every Enhanced input identifiable across the split.
    enhanced = root / "enhanced"
    enhanced.mkdir()
    expected = {}
    for index, asset in enumerate([rows[0]["model"], *rows[0]["textures"]]):
        payload = b"RSC8" + bytes([index]) * 64
        (enhanced / Path(asset).name).write_bytes(payload)
        editions = {"Legacy": (seed / asset).read_bytes(), "Enhanced": payload}
        if index == 0:
            expected["jbib_000_u.ydd"] = expected["jbib_001_u.ydd"] = editions
        else:
            drawable, slot = divmod(index - 1, 26)
            expected[f"jbib_diff_{drawable:03}_{chr(ord('a') + slot)}_uni.ytd"] = editions
    call("build_project", project=str(project), output=str(root),
         name="paired", enhanced_folder=str(enhanced))
    for edition in ("Legacy", "Enhanced"):
        stream = root / "paired" / edition / "paired" / "stream"
        files = [*stream.rglob("*.ydd"), *stream.rglob("*.ytd")]
        actual = {path.name.split("^")[-1]: path for path in files}
        assert len(files) == len(actual) and actual.keys() == expected.keys(), edition
        for name, path in actual.items():
            assert path.read_bytes() == expected[name][edition], (edition, name)
    assert snapshot(seed) == before
    print("Paired build preserved matching 26 + 2 texture assignments.")
    # Reuse the sample geometry as stand-ins to test metadata routing only.
    import copy
    import uuid
    import xml.etree.ElementTree as ET
    data = json.loads(project.read_bytes())
    target = data["items"][0]
    trigger = copy.deepcopy(target)
    trigger["slot"] = "uppr"
    identity = str(uuid.uuid4())
    trigger["tags"] = ["conditional-id:" + identity]
    target["tags"] = ["conditional-on:" + identity + ":2"]
    target["alternates"] = [target["model"]] * 2
    data["items"].append(trigger)
    linked = seed / "linked.vcloth"
    linked.write_text(json.dumps(data))
    before = snapshot(seed)
    call("build_project", project=str(linked), output=str(root), name="linked")
    meta = ET.parse(root / "linked" / "pedalternativevariations_linked.meta")
    switches = meta.findall(".//switches/Item")
    assert len(switches) == 2
    assert {s.find("index").get("value") for s in switches} == {"0", "1"}
    for switch in switches:
        assert switch.find("alt").get("value") == "2"
        assert {s.get("value") for s in switch.findall("sourceAssets/Item/index")} == {"0", "1"}
    assert snapshot(seed) == before
    print("Both split targets retained alternate 2 and both trigger IDs.")

    # Preserve explicit switches, then implicit hair links across three collections.
    for item in data["items"]:
        item["textures"]=item["textures"][:1]
    target["collection"]="a"
    trigger["collection"]="b"
    other=dict(trigger,slot="lowr",collection="unrelated",tags=[])
    data["items"].append(other)
    for mode in ("explicit","hair"):
        if mode=="hair":
            target.update(slot="hair",tags=[])
            trigger.update(slot="berd",tags=["hides-hair"])
            data["items"].append(dict(target,collection="c",index=1))
        linked.write_text(json.dumps(data))
        combined="joined_"+mode
        split_links="split_"+mode
        call("build_project",project=str(linked),output=str(root),name=combined)
        call("build_project",project=str(linked),output=str(root),name=split_links,split_collections=True)
        folder=root/split_links
        assert {d.name for d in folder.iterdir()}=={"a","unrelated"}
        actual=next((folder/"a").glob("pedalternativevariations_*.meta"))
        expected=next((root/combined).glob("pedalternativevariations_*.meta"))
        assert actual.read_bytes()==expected.read_bytes()
        assert len(ET.parse(actual).findall(".//switches/Item"))==(2 if mode=="hair" else 1)
        assert call("verify_resource",source=str(folder/"a"))["valid"]
        included = [0,1,3] if mode=="hair" else [0,1]
        for start in (1,0):
            name = f"marked_{mode}_{start}"
            options = dict(project=str(linked),items=[start])
            report = call("check_project",**options)
            assert report["included_items"] == included,report["included_items"]
            call("build_project",output=str(root),name=name,**options)
            marked = root/name
            assert next(marked.glob("pedalternativevariations_*.meta")).read_bytes()==expected.read_bytes()
            assert not list(marked.rglob("*lowr*.ydd"))
            assert call("verify_resource",source=str(marked))["valid"]
        print(mode,"links preserved across collections with the independent resource separate")

    # Keep unrelated hair, opposite-gender garments and ordinary masks independent.
    data["items"].extend([
        dict(trigger, index=1, collection="masktwo"),
        dict(target, index=2, alternates=[]),
        dict(target, gender="male"),
        dict(trigger, gender="male"),
        dict(trigger, index=2, tags=[]),
    ])
    linked.write_text(json.dumps(data))
    for start, group in enumerate([[0,1,3,4], [0,1,3,4], [2], [0,1,3,4], [0,1,3,4],
                                   [5], [6,7], [6,7], [8]]):
        result=call("check_project",project=str(linked),items=[start])
        assert result["included_items"]==group,(start,result["included_items"])
    print("Selection isolated male and female switches, plain masks and hair without alternates")

    if "--outfit" in sys.argv:
        for row in (target,trigger):
            slot=row["slot"]
            model=next((source.parent/slot).glob(f"*{slot}_000_u.ydd"))
            shutil.copyfile(model,seed/model.name)
            row["model"]=model.name
            row["textures"]=[]
            if slot=="hair":
                alt=model.with_name(model.stem+"_1.ydd")
                shutil.copyfile(alt,seed/alt.name)
                row["alternates"]=[alt.name]
        linked.write_text(json.dumps(data))
        def render(active,hidden,rules):
            path=root/f"outfit_{active}_{hidden}_{rules}.voutfit"
            call("save_outfit",project=str(linked),destination=str(path),item=active,
                 layers=[dict(item=1-active,hidden=hidden)],preview_rules=rules,render_mode="Clay")
            return call("preview_outfit",project=str(linked),outfit=str(path),size=256)
        for active in (0,1):
            assert render(active,False,True)!=render(active,False,False)
            assert render(active,True,True)==render(active,True,False)
        print("Saved outfits switched geometry only when both layers were visible, from either active layer")
