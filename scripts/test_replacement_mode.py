"""Packaged resource import regression. Set VCLOTH_SAMPLE to a real jbib folder."""
import base64
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import zipfile


def call(tool, **arguments):
    query = dict(jsonrpc="2.0", id=1, method="tools/call",
                 params=dict(name=tool, arguments=arguments))
    output = subprocess.check_output([sys.argv[1], "--mcp"],
                                     input=(json.dumps(query)+"\n").encode(), timeout=90)
    result = json.loads(output)["result"]
    assert not result.get("isError"), result
    if tool == "preview_item":
        content = result["content"][0]
        assert content["mimeType"] == "image/png", content
        return base64.b64decode(content["data"], validate=True)
    return json.loads(result["content"][0]["text"])


with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    sample = Path(os.environ["VCLOTH_SAMPLE"])
    source = root/"original"
    stream = source/"stream"
    assets = {
        "jbib/mp_f_freemode_01^jbib_042_u.ydd": next(sample.glob("*jbib_000_u.ydd")),
        "jbib/mp_f_freemode_01^jbib_diff_042_b_uni.ytd": next(sample.glob("*jbib_diff_000_a_uni.ytd")),
        "jbib/mp_f_freemode_01^jbib_diff_042_d_uni.ytd": next(sample.glob("*jbib_diff_040_a_uni.ytd")),
        "p_head/mp_m_freemode_01_p^p_head_017.ydd": next(sample.glob("*jbib_040_u.ydd")),
    }
    for name, asset in assets.items():
        (stream/name).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(asset, stream/name)
    (source/"fxmanifest.lua").write_text("fx_version 'cerulean'\ngame 'gta5'\n")
    archive = shutil.make_archive(str(root/"pack"), "zip", source)
    pair = root/"pair"
    for edition in ("Legacy", "Enhanced"):
        shutil.copytree(source, pair/edition/"original")
    for label in ("zip", "folder", "pair", "override"):
        destination = root/label
        if label == "pair":
            destination = root/"paired_import"
        if label == "zip":
            call("import_project_zip", source=archive, destination=str(destination))
        else:
            call("import_project", source=str(pair if label=="pair" else source),
                 destination=str(destination), gender="male", **({"addon":True} if label=="override" else {}))
        project, = destination.glob("*.vcloth")
        data = json.loads(project.read_bytes())
        assert data.get("addon", False) == (label=="override"), label
        assert data["category_folders"]
        assert sorted(i["index"] for i in data["items"]) == [17, 42]
        row = next(i for i, item in enumerate(data["items"]) if item["slot"] == "jbib")
        assert data["items"][row]["texture_gaps"] == [0, 2]
        if label == "folder":
            preview = call("preview_item", project=str(project), item=row)
            assert preview.startswith(b"\x89PNG\r\n\x1a\n")
            assert preview == call("preview_item", project=str(project), item=row, texture=1), \
                "Default sparse preview must select texture B (index 1)"
            assert preview != call("preview_item", project=str(project), item=row, texture=0)
            single = root/"default_thumbnail"
            call("export_thumbnails", project=str(project), items=[row], destination=str(single))
            thumbnail, = single.glob("*.png")
            assert thumbnail.read_bytes() == call("preview_item", project=str(project), item=row,
                                                   texture=1, width=256, height=256)
            outfit = root/"sparse.voutfit"
            call("save_outfit", project=str(project), destination=str(outfit), item=row)
            with zipfile.ZipFile(outfit) as saved:
                active = json.loads(saved.read("outfit.json"))["active"]
            assert active["variation"] == 1, active
            assert active["texture"]["name"].endswith("_b_uni.ytd"), active
            thumbs = root/"sparse_thumbnails"
            result = call("export_thumbnails", project=str(project), items=[row],
                          destination=str(thumbs), all_variations=True)
            records = [json.loads(line) for line in (thumbs/"thumbnails.jsonl").read_text().splitlines()]
            assert [record["variation"] for record in records] == [1, 3], records
            assert [record["texture_id"] for record in records] == [1, 3], records
            assert result["count"] == 2 and len(list(thumbs.glob("*.png"))) == 2, result
            assert all((thumbs/record["file"]).is_file() for record in records)
            fills = root/"filled"
            call("edit_project", project=str(project), destination=str(fills), item=row,
                 replace_texture={"index":0, "path":str(next(sample.glob("*jbib_diff_040_b_uni.ytd")))})
            call("build_project", project=str(fills), name="filledout", output=str(root))
            assert sorted(p.name.split("_042_")[1] for p in (root/"filledout").rglob("*.ytd")) == [
                "a_uni.ytd", "b_uni.ytd", "d_uni.ytd"]
            cleared = root/"cleared"
            call("reserve_slots", project=str(project), destination=str(cleared),
                 textures=[dict(item=row,texture=1,append=False)])
            call("build_project", project=str(cleared), name="clearout", output=str(root))
            blanks = sorted((root/"clearout").rglob("*.ytd"))
            assert len(blanks)==2 and blanks[0].name.endswith("_b_uni.ytd")
            assert blanks[0].read_bytes()!=assets["jbib/"+blanks[0].name].read_bytes()
        if label == "pair":
            call("build_project", project=str(project), name="both", output=str(root),
                 enhanced_folder=str(destination/"Enhanced"))
            for edition in ("Legacy", "Enhanced"):
                rebuilt = root/"both"/edition/"both"/"stream"
                assert {p.relative_to(rebuilt).as_posix() for p in rebuilt.rglob("*") if p.is_file()} == set(assets)
        if label == "override":
            call("build_project", project=str(project), name="addonout", output=str(root))
            assert len(list((root/"addonout").rglob("*.ytd"))) == 4
        if label != "override":
            target = label+"_rebuilt"
            call("build_project", project=str(project), name=target, output=str(root))
            output = root/target/"stream"
            unexpected = [p.name for p in output.rglob("*.ytd") if p.relative_to(output).as_posix() not in assets]
            assert not unexpected, unexpected
            assert {p.relative_to(output).as_posix():p.read_bytes() for p in output.rglob("*") if p.is_file()} == {
                name:asset.read_bytes() for name, asset in assets.items()
            }, label
        print(label, "passed")
    shutil.copyfile(next(iter(assets.values())), stream/"mp_f_freemode_01_extra^jbib_005_u.ydd")
    result = call("import_project", source=str(source), destination=str(root/"mixed"), gender="male")
    assert any("base-game replacements" in text for text in result["warnings"]), result
    print("Mixed replacement and add-on warning passed")
