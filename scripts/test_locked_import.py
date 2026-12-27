"""Packaged MCP regression for explicitly reserving locked Durty drawables.

Run: py scripts/test_locked_import.py path/to/vcloth.exe
Requires VCLOTH_SAMPLE and msgpack/lz4 in target/dctinspect.
"""
import copy
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

BASE = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(BASE / "target/dctinspect"))
import msgpack
import lz4.block

exe = Path(sys.argv[1]).resolve()
encoded = msgpack.unpackb((BASE / "scripts/fixtures/keep-ids.dctproj").read_bytes())
fixture = msgpack.unpackb(lz4.block.decompress(
    encoded[1], uncompressed_size=msgpack.unpackb(encoded[0].data)))

with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    assets = root / "assets"
    assets.mkdir()
    sample = Path(os.environ["VCLOTH_SAMPLE"]).parent / "jbib"
    for pattern, name in [("*jbib_000_u.ydd", "model.ydd"),
                          ("*jbib_diff_000_a_uni.ytd", "diffuse.ytd")]:
        shutil.copyfile(next(sample.glob(pattern)), assets / name)

    def write_save(name, rows):
        data = copy.deepcopy(fixture)
        data["ClothData"] = rows
        raw = msgpack.packb(data, use_bin_type=True)
        path = root / name
        path.write_bytes(msgpack.packb([
            msgpack.ExtType(98, msgpack.packb(len(raw))),
            lz4.block.compress(raw, store_size=False)], use_bin_type=True))
        return path

    def call(source, destination, reserve=False, reject=False):
        args = dict(source=str(source), root=str(assets), destination=str(destination))
        if reserve:
            args["reserve_locked"] = True
        request = dict(jsonrpc="2.0", id=1, method="tools/call",
                       params=dict(name="import_durty_project", arguments=args))
        output = subprocess.check_output([str(exe), "--mcp"],
            input=(json.dumps(request) + "\n").encode(), timeout=90)
        result = json.loads(output)["result"]
        assert bool(result.get("isError")) == reject, result
        assert destination.exists() != reject, result

    unlocked = copy.deepcopy(fixture["ClothData"][1])
    locked = copy.deepcopy(unlocked)
    locked["Position"] = 7
    locked["CreatorInfoData"]["IsLocked"] = True
    locked["CreatorInfoData"]["Name"] = "Sample studio"
    locked["Name"] = "Future jacket"
    locked["OriginalFileName"] = "original/jacket.ydd"
    locked["Textures"][0]["OriginalFileName"] = "original/blue.ytd"
    locked["MainPath"] = "locked-missing.ydd"
    locked["Textures"][0]["FilePath"] = "locked-missing.ytd"
    source = write_save("mixed.dctproj", [unlocked, locked])
    call(source, root / "denied", reject=True)
    destination = root / "reserved"
    call(source, destination, reserve=True)
    rows = json.loads((destination / "pack.vcloth").read_text())["items"]
    reserved = [row for row in rows if row.get("reserved_drawable")]
    assert len(rows) == 2 and len(reserved) == 1, rows
    assert reserved[0]["index"] == 7, reserved
    assert reserved[0].get("labels")=={"en":"Future jacket"}, reserved
    origin=reserved[0]["durty_origin"]
    assert origin["drawable"]==7 and origin["creator"]["name"]=="Sample studio"
    assert origin["model"]=="jacket.ydd" and origin["textures"]==[[0,"blue.ytd"]]
    assert not reserved[0].get("textures"), reserved
    assert not any("locked-missing" in p.name for p in destination.rglob("*"))
    for suffix, name in [(".ydd", "model.ydd"), (".ytd", "diffuse.ytd")]:
        copied = list(destination.rglob("*" + suffix))
        assert len(copied) == (2 if suffix == ".ydd" else 1), copied
        assert sum(f.read_bytes() == (assets / name).read_bytes() for f in copied) == 1, copied
    all_locked = write_save("all-locked.dctproj", [locked])
    call(all_locked, root / "all-denied", reserve=True, reject=True)
    dummy=dict(fixture["ClothData"][0],Name="Reserved uniform")
    sparse=copy.deepcopy(unlocked)
    variation=sparse["Textures"][0]
    sparse["Textures"]=[dict(variation,Position=7,OriginalFileName="blue.ytd"),
                        dict(variation,Position=1,OriginalFileName="green.ytd"),
                        dict(variation,Position=3)]
    sparse_dest=root/"sparse"
    call(write_save("sparse.dctproj",[dummy,sparse]),sparse_dest)
    blank,garment=json.loads((sparse_dest/"pack.vcloth").read_bytes())["items"]
    assert blank["labels"]=={"en":"Reserved uniform"}
    assert garment["durty_origin"]["textures"]==[[1,"green.ytd"],[7,"blue.ytd"]]
    assert garment["texture_labels"]=={"0":"green.ytd","1":"","2":"blue.ytd"},garment
    inspect=dict(jsonrpc="2.0",id=2,method="tools/call",params=dict(
        name="inspect_drawable",arguments=dict(project=str(sparse_dest),item=1,texture=0)))
    result=json.loads(subprocess.check_output([str(exe),"--mcp"],
        input=(json.dumps(inspect)+"\n").encode(),timeout=90))["result"]
    assert not result.get("isError"), result
    assert json.loads(result["content"][0]["text"])["texture_labels"]==["green.ytd",None,"blue.ytd"]
    print("Durty dummy labels and sparse variation names preserved independently of source IDs")
    print("Locked Durty rows require opt-in, preserve reserved IDs without assets, and reject all-locked saves")

    if "--desktop" in sys.argv:
        subprocess.run([sys.executable, str(BASE / "scripts/test_windows_dialog.py"), str(exe), "--locked-import"],
                       env=dict(os.environ, VCLOTH_MIXED=str(source)), check=True, timeout=90)
