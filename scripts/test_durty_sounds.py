"""Exercise all captured Durty sound presets through the packaged MCP server.

Usage: py scripts/test_durty_sounds.py path/to/vclothtool.exe
Requires the native single-v5 fixture and target/dctinspect dependencies.
"""
from collections import Counter, defaultdict
from copy import deepcopy
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import uuid

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "target/dctinspect"))
import msgpack
import lz4.block

EXE = Path(sys.argv[1]).resolve()
SOURCE = ROOT / "target/durty-native-export/single.dctproj"
ASSETS = SOURCE.parent / "clothproject_jj/data"
SLOTS = "head berd hair uppr lowr hand feet teef accs task decl jbib p_head p_eyes p_ears".split()


def call(tool, **args):
    request = dict(jsonrpc="2.0", id=1, method="tools/call",
                   params=dict(name=tool, arguments=args))
    output = subprocess.check_output([str(EXE), "--mcp"],
                                    creationflags=subprocess.CREATE_NO_WINDOW if sys.platform == "win32" else 0,
                                    input=(json.dumps(request) + "\n").encode(), timeout=180)
    result = json.loads(output)["result"]
    assert not result.get("isError"), result
    return json.loads(result["content"][0]["text"])


def sounds(project):
    items = json.loads(project.read_bytes())["items"]
    assert all(not item.get("behavior", {}).get("pending_durty_audio") for item in items), items
    return Counter((item["slot"], item.get("behavior", {}).get("audio")) for item in items)


presets = []
for line in (ROOT / "docs/durty-audio-v5.tsv").read_text().splitlines():
    if line.strip():
        kind, preset, name = line.split()
        presets.append((int(kind), int(preset), name.lower()))
assert presets and len({(k, p) for k, p, _ in presets}) == len(presets)
encoded = msgpack.unpackb(SOURCE.read_bytes(), strict_map_key=False)
sizes = msgpack.Unpacker()
sizes.feed(encoded[0].data)
save = msgpack.unpackb(b"".join(lz4.block.decompress(b, n) for b, n in zip(encoded[1:], sizes)),
                       strict_map_key=False)
native = call("inspect_durty_project", source=str(SOURCE))
assert native["source_checks"] == [
    dict(id=key, enabled=row["Enabled"], type=row["Type"], threshold=row["Threshold"])
    for key, row in sorted(save["InformationControlSettings"].items())
]
assert len(native["source_checks"]) == 34
assert not native["source_disabled_options"]
template = save["ClothData"][0]
rows = []
positions = defaultdict(int)
for kind, preset, name in presets:
    row = deepcopy(template)
    row.update(DrawableType=kind, AudioPreset=preset, Position=positions[kind],
               Id=str(uuid.uuid4()), Name=f"sound_{kind}_{preset}", TargetGender=0, ClothType=0)
    positions[kind] += 1
    for texture in row["Textures"]:
        texture["Id"] = str(uuid.uuid4())
    rows.append(row)
save["ClothData"] = rows
# An unknown source target must survive both inspection and migration.
save["TargetResourceType"] = 98765
save["DecorationData"][0]["UsesTintColor"] = True
save["FacialoverlayData"] = []
expected = Counter((SLOTS[kind], name) for kind, _, name in presets)
with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    filtered = deepcopy(save)
    filtered["DisableExtraAlternateVariationFeatures"] = True
    filtered["DisableMaxPropsPerGenderWarning"] = True
    filtered["InformationControlSettings"][7].update(Enabled=False, Threshold=11.5)
    for i in (1, 3):
        filtered["ClothData"][i]["CreatorInfoData"]["Name"] = "Atelier Été"
    search_file = root / "creators.dctproj"
    payload = msgpack.packb(filtered)
    search_file.write_bytes(msgpack.packb([msgpack.ExtType(98, msgpack.packb(len(payload))),
                                          lz4.block.compress(payload, store_size=False)]))
    for offset, index in enumerate((1, 3)):
        page = call("inspect_durty_project", source=str(search_file), query="ÉTÉ sound_ atelier",
                    offset=offset, limit=1)
        assert page["matched"] == 2 and page["garments_page"][0]["index"] == index
        assert page["source_target_resource_type"] == save["TargetResourceType"]
        assert page["source_disabled_options"] == [
            "DisableExtraAlternateVariationFeatures", "DisableMaxPropsPerGenderWarning"]
        check = next(c for c in page["source_checks"] if c["id"] == 7)
        assert not check["enabled"] and check["threshold"] == 11.5
        assert any("suppressed extra output" in w for w in page["warnings"])
        assert any("disabled some checks" in w for w in page["warnings"])
        assert page["next_offset"] == (1 if offset == 0 else None)
    raw = msgpack.packb(save)
    fixture = root / "sounds.dctproj"
    fixture.write_bytes(msgpack.packb([msgpack.ExtType(98, msgpack.packb(len(raw))),
                                      lz4.block.compress(raw, store_size=False)]))
    result = call("import_durty_project", source=str(fixture), root=str(ASSETS),
                  destination=str(root / "managed"))
    assert result["migration"]["restored_audio"] == len(presets), result
    assert result["migration"]["source_target_resource_type"] == save["TargetResourceType"]
    assert sounds(root / "managed/pack.vcloth") == expected
    managed = root / "managed/pack.vcloth"
    model = json.loads(managed.read_bytes())
    assert save["AlwaysImportDuplicatesWithoutConfirmation"] is False
    assert model["review_duplicates"] is True
    assert model.get("disable_draft_autosave", False) == (save.get("AutoSaveProjectEnabled") is False)
    assert model["tattoo_outputs"] == []
    for mode in ("always", "absent"):
        variant = dict(save, ClothData=[rows[0]], DecorationData=[], CreateQbTattooShopConfigFile=True, CreateMenyooPedDecalOverlaysFile=True)
        if mode == "always":
            variant["AlwaysImportDuplicatesWithoutConfirmation"] = True
            variant["AutoSelectDx11CompressionFormats"] = True
            variant["AutoSaveProjectEnabled"] = False
        else:
            del variant["AlwaysImportDuplicatesWithoutConfirmation"]
            variant.pop("AutoSaveProjectEnabled", None)
        raw = msgpack.packb(variant)
        other = root / f"{mode}.dctproj"
        other.write_bytes(msgpack.packb([msgpack.ExtType(98, msgpack.packb(len(raw))),
                                        lz4.block.compress(raw, store_size=False)]))
        call("import_durty_project", source=str(other), root=str(ASSETS),
             destination=str(root / mode))
        settings = json.loads((root / mode / "pack.vcloth").read_bytes())
        assert settings.get("review_duplicates", False) is False
        assert settings.get("disable_draft_autosave", False) == (mode == "always")
        assert set(settings["tattoo_outputs"]) == {"xn_qb", "menyoo"}
        assert settings.get("auto_compress_imports", False) == (mode == "always")
        assert settings["items"][0].get("auto_compress", False) == (mode == "always")
        if mode == "always":
            project_file = root / mode / "pack.vcloth"
            before_build = project_file.read_bytes()
            revised = root / "disable_future_dxt"
            call("edit_project", project=str(project_file), item=0, destination=str(revised),
                 auto_compress_imports=False)
            edited = json.loads((revised / "pack.vcloth").read_bytes())
            assert not edited.get("auto_compress_imports", False)
            assert edited["items"][0]["auto_compress"]
            call("build_project", project=str(project_file), output=str(root), name="auto_dxt")
            assert call("verify_resource", source=str(root / "auto_dxt"))["valid"]
            assert project_file.read_bytes() == before_build
            assert list((root / "auto_dxt/stream").rglob("*.ytd"))
    assert model["tattoos"][0]["spec"]["uses_tint_color"]
    # Older vCloth saves stored these same IDs as unresolved. Verify migration
    # during open and ensure the source file stays unchanged.
    codes = {(SLOTS[k], name): p for k, p, name in presets}
    for item in model["items"]:
        behavior = item["behavior"]
        behavior["pending_durty_audio"] = codes[item["slot"], behavior.pop("audio")]
    managed.write_text(json.dumps(model))
    before = managed.read_bytes()
    call("build_project", project=str(root / "managed/pack.vcloth"), output=str(root), name="sounds")
    assert call("verify_resource", source=str(root / "sounds"))["valid"]
    native = save["DecorationData"][0]
    metadata = "".join(p.read_text(encoding="utf-8-sig") for p in (root/"sounds").rglob("*.xml"))
    for tag in ("TxdHash", "TxtHash"):
        key = tag[0].lower()+tag[1:]
        assert f"<{key}>{native[tag]}</{key}>" in metadata
    call("import_project", source=str(root / "sounds"), destination=str(root / "reopened"),
         gender="male", addon=True)
    assert managed.read_bytes() == before
    assert json.loads((root / "reopened/pack.vcloth").read_bytes())["tattoos"][0]["spec"]["uses_tint_color"]
    actual = sounds(root / "reopened/pack.vcloth")
    assert actual == expected, {"missing": expected - actual, "unexpected": actual - expected}
print(f"Verified {len(presets)} Durty sounds through native import, build and resource reimport")
