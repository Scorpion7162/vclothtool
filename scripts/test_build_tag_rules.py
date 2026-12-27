"""Verify saved tag rules and size splits through the packaged MCP executable."""

import json
from hashlib import sha256
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
from zipfile import ZipFile


exe = Path(sys.argv[1]).resolve()


def call(tool, *, expected_error=None, **arguments):
    request = dict(jsonrpc="2.0", id=1, method="tools/call",
                   params=dict(name=tool, arguments=arguments))
    raw = subprocess.check_output([exe, "--mcp"], input=json.dumps(request) + "\n",
                                  text=True, timeout=30,
                                  creationflags=subprocess.CREATE_NO_WINDOW)
    result = json.loads(raw)["result"]
    if expected_error is not None:
        assert result.get("isError") and expected_error in result["content"][0]["text"], result
        return
    assert not result.get("isError"), result
    return json.loads(result["content"][0]["text"])


with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    models = ("omit.ydd", "keep.ydd")
    for model in models:
        (root / model).write_bytes(b"RSC7abcdefghijklm")
    original = root / "source.vcloth"
    original.write_text(json.dumps({
        "addon": True,
        "items": [
            dict(model=model, gender="male", slot="jbib", index=index, textures=[], suffix="u",
                 tags=["Draft"] if index == 0 else [])
            for index, model in enumerate(models)
        ],
    }), encoding="utf-8")
    before = original.read_bytes()
    revision = call("set_tag_build_rule", project=str(original), tag="draft",
                    remove_from_build=True, destination=str(root / "revision"))["project"]
    options = dict(project=revision, name="demo")
    assert call("preview_build", **options)["included_items"] == [1]
    assert call("build_project", output=str(root), **options)["included_items"] == [1]
    assert len(list((root / "demo" / "stream").rglob("*.ydd"))) == 1
    assert original.read_bytes() == before

    sample = Path(os.environ["VCLOTH_SAMPLE"])
    model_bytes = next(sample.glob("*jbib_000_u.ydd")).read_bytes()
    for model in models:
        (root / model).write_bytes(model_bytes)
    paired_rules = call("set_tag_build_rule", project=str(original), tag="draft",
                        remove_from_build=True, keep_as_empty_slot=True,
                        destination=str(root / "empty-slot"))["project"]
    options = dict(project=paired_rules, name="reserved")
    assert call("preview_build", **options)["included_items"] == [0, 1]
    assert call("build_project", output=str(root), **options)["included_items"] == [0, 1]
    generated = list((root / "reserved" / "stream").rglob("*.ydd"))
    slot_zero = next(path for path in generated if path.name.endswith("^jbib_000_u.ydd"))
    slot_one = next(path for path in generated if path.name.endswith("^jbib_001_u.ydd"))
    assert len(generated) == 2
    assert slot_zero.read_bytes() != model_bytes and slot_one.read_bytes() == model_bytes

    # Distinct payloads verify which file each edition receives.
    enhanced = root / "enhanced-input"
    enhanced.mkdir()
    items = json.loads(Path(paired_rules).read_bytes())["items"]
    blank_name = Path(items[0]["model"]).with_suffix(".keep-slot.ydd").name
    (enhanced / Path(items[1]["model"]).name).write_bytes(b"supplied filled model")
    call("build_project", project=paired_rules, name="paired", output=str(root),
         enhanced_folder=str(enhanced), expected_error="Missing explicit Enhanced Keep slot blank")
    assert not (root / "paired").exists()
    blank_bytes = bytes([0x24]) * 32
    (enhanced / blank_name).write_bytes(blank_bytes)
    call("build_project", project=paired_rules, name="paired", output=str(root),
         enhanced_folder=str(enhanced))
    enhanced_output = root / "paired" / "Enhanced"
    assert next(enhanced_output.rglob("*^jbib_000_u.ydd")).read_bytes() == blank_bytes
    assert next(enhanced_output.rglob("*^jbib_001_u.ydd")).read_bytes() == b"supplied filled model"

    texture = next(sample.glob("*jbib_diff_000_a_uni.ytd"))
    (root / "sample.ytd").write_bytes(texture.read_bytes())
    metadata_source = root / "metadata.vcloth"
    data = json.loads(before)
    for index, item in enumerate(data["items"]):
        item["textures"] = ["sample.ytd"]
        item["shop_entries"] = {"0": (
            f'<Item><uniqueNameHash>CLO_TEST_{index}</uniqueNameHash>'
            '<eCompType>PV_COMP_JBIB</eCompType><textureIndex value="0"/>'
            '<drawableIndex value="0"/><localDrawableIndex value="0"/>'
            '<cost value="100"/></Item>'
        )}
    metadata_source.write_text(json.dumps(data), encoding="utf-8")
    metadata_revision = call("set_tag_build_rule", project=str(metadata_source), tag="draft",
                             omit_shop=True, omit_clothes_dump=True,
                             destination=str(root / "filtered-metadata"))["project"]
    options = dict(project=metadata_revision, name="metadata", clothes_dump=True)
    preview = call("preview_build", **options)
    call("build_project", output=str(root), **options)
    output = root / "metadata"
    shop = ET.parse(output / "mp_m_freemode_01_metadata.meta")
    assert len(shop.find(".//pedComponents")) == 1, ET.tostring(shop.getroot())[:1500]
    assert shop.findtext(".//pedComponents/Item/uniqueNameHash") == "CLO_TEST_1"
    page, = json.loads((output / "clothes_dump.json").read_bytes())
    assert page["PedName"] == "mp_m_freemode_01" and page["Props"] == []
    kept, = page["ComponentVariations"]
    assert (kept["DrawableName"], kept["ComponentType"], kept["RelativeCollectionDrawableId"],
            kept["TextureId"]) == ("keep", "PV_COMP_JBIB", 1, 0), kept
    assert len(preview["files"]) == sum(path.is_file() for path in output.rglob("*"))
    assert len(list((output / "stream").rglob("*.ydd"))) == 2
    assert original.read_bytes() == before

    cap = len(model_bytes) + len(model_bytes) // 2
    capped = dict(project=str(original), name="capped", resource_size_cap_bytes=cap)
    call("build_project", output=str(root), **capped)
    capped_root = root / "capped"
    resources = sorted(p.parent for p in capped_root.rglob("fxmanifest.lua"))
    assert {p.name for p in resources} == {"capped", "capped_assets_01", "capped_assets_02"}
    for resource in resources:
        assert sum(p.stat().st_size for p in resource.rglob("*") if p.is_file()) <= cap
    drawables = sorted(capped_root.rglob("*.ydd"))
    assert {p.name.split("^")[-1] for p in drawables} == {"jbib_000_u.ydd", "jbib_001_u.ydd"}
    assert all(p.read_bytes() == model_bytes for p in drawables)
    call("build_project", project=str(original), name="too_small", output=str(root),
         resource_size_cap_bytes=len(model_bytes) - 1, expected_error="exceeding the")
    assert not (root / "too_small").exists()

    archive = root / "capped.zip"
    reopened = root / "reopened"
    rebuilt = root / "rebuilt.zip"
    call("export_resource_zip", destination=str(archive), **capped)
    call("import_project_zip", source=str(archive), destination=str(reopened))
    call("export_resource_zip", project=str(reopened), name="capped", destination=str(rebuilt))
    with ZipFile(archive) as split_zip, ZipFile(rebuilt) as rebuilt_zip:
        split_models = {name.split("/", 1)[1]: split_zip.read(name)
                        for name in split_zip.namelist() if name.endswith(".ydd")}
        rebuilt_models = {name.removeprefix("capped/"): rebuilt_zip.read(name)
                          for name in rebuilt_zip.namelist() if name.endswith(".ydd")}
        assert len(split_models) == 2 and split_models == rebuilt_models

    paired_source = root / "paired-input"
    paired_source.mkdir()
    for index, model in enumerate(models):
        # Distinct stand-ins exercise edition routing without a runtime dependency.
        (paired_source / model).write_bytes(b"RSC8" + bytes([index]) * 64)
    for both_split in (False, True):
        if both_split:
            for index, model in enumerate(models):
                (paired_source / model).write_bytes(b"RSC8" + bytes([index]) * (len(model_bytes) - 4))
        archive = root / f"paired-{both_split}.zip"
        reopened = root / f"paired-reopened-{both_split}"
        rebuilt = root / f"paired-rebuilt-{both_split}.zip"
        call("export_resource_zip", destination=str(archive), enhanced_folder=str(paired_source), **capped)
        call("import_project_zip", source=str(archive), destination=str(reopened))
        call("export_resource_zip", project=str(reopened), name="capped", destination=str(rebuilt),
             enhanced_folder=str(reopened / "Enhanced"))
        with ZipFile(archive) as split_zip, ZipFile(rebuilt) as rebuilt_zip:
            for edition in ("Legacy", "Enhanced"):
                def drawables(archive):
                    return {path.split("/", 2)[2]: archive.read(path) for path in archive.namelist()
                            if path.startswith(edition + "/") and path.endswith(".ydd")}

                assert len(drawables(split_zip)) == 2
                assert drawables(split_zip) == drawables(rebuilt_zip), edition
                assert any(path.startswith(edition + "/capped_assets_") for path in split_zip.namelist()) == (
                    edition == "Legacy" or both_split)

    snapshot_options = dict(project=str(original), name="snapshot")
    audit = call("check_project", project=str(original))
    preview = call("preview_build", **snapshot_options)
    model_path = next(entry["path"] for entry in preview["files"]
                      if entry["path"].endswith("^jbib_000_u.ydd"))
    (root / models[0]).write_bytes(b"invalid external asset")
    assert not call("check_project", project=str(original))["valid"]
    cached_audit = call("check_project", project=str(original), report_id=audit["report_id"])
    assert audit["valid"] and cached_audit["valid"]
    call("preview_build", expected_error="Build blocked", **snapshot_options)
    cached_file = call("preview_file", **snapshot_options, preview_id=preview["preview_id"], file=model_path)
    assert cached_file["sha256"] == sha256(model_bytes).hexdigest()
    call("preview_file", **snapshot_options, refresh=True, file=model_path, expected_error="Build blocked")
print("Packaged tag rules and split ZIP roundtrips preserved drawables in both editions.")
print("Fresh MCP checks detected an external edit and existing handles retained their snapshots.")
