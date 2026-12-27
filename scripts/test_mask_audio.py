"""Verify a real Durty mask against its original FiveM build and a fresh export."""
import json
from pathlib import Path
import sys
import tempfile
import zlib

from mcp_driver import mcp_client

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "target/dctinspect"))
import msgpack
import lz4.block

exe, source, ymt = map(Path, sys.argv[1:])
assets = source.parent / "data"
encoded = msgpack.unpackb(source.read_bytes(), strict_map_key=False)
sizes = msgpack.Unpacker()
sizes.feed(encoded[0].data)
save = msgpack.unpackb(b"".join(lz4.block.decompress(b, n) for b, n in zip(encoded[1:], sizes)),
                       strict_map_key=False)
masks = sorted((r for r in save["ClothData"] if r["TargetGender"] == 0 and r["DrawableType"] == 1),
               key=lambda r: r["Position"])
index, row = next((i, r) for i, r in enumerate(masks) if r["AudioPreset"] == 38)
original = next(ymt.parent.rglob(f"{ymt.stem}^berd_{index:03}_*.ydd"))
assert original.read_bytes() == (assets / row["MainPath"]).read_bytes()

def check_sound(path, slot):
    data = zlib.decompress(path.read_bytes()[16:], -15)
    # Little-endian JOAAT of cloth_scuba and CPVComponentInfo component/drawable bytes.
    sound = bytes.fromhex("8ad05e33")
    offset = data.index(sound)
    assert data.count(sound) == 1 and data[offset+44:offset+46] == bytes([1, slot])

call = mcp_client(exe, timeout=90)

check_sound(ymt, index)
with tempfile.TemporaryDirectory() as temp:
    base = Path(temp)
    hair = next(r for r in save["ClothData"] if r["DrawableType"] == 2 and r["TargetGender"] == 0 and r.get("AlternationModelFilePathTwo"))
    save["ClothData"] = [row, hair]
    raw = msgpack.packb(save)
    single = base/"mask.dctproj"
    single.write_bytes(msgpack.packb([msgpack.ExtType(98, msgpack.packb(len(raw))),
                                     lz4.block.compress(raw, store_size=False)]))
    result = call("import_durty_project", source=str(single), root=str(assets), destination=str(base/"managed"))
    assert result["migration"]["restored_audio"] == 1
    assert not any("audio-pending" in w for w in result["migration"]["warnings"])
    project = base/"managed/pack.vcloth"
    item = next(i for i in json.loads(project.read_bytes())["items"] if i["slot"] == "berd")
    assert item["behavior"]["audio"] == "cloth_scuba"
    call("build_project", project=str(project), output=str(base/"build"), name="masktest")
    check_sound(next((base/"build").rglob("mp_m_freemode_01*.ymt")), 0)
    print("Verified matching original model, Durty mask 38, managed audio and exported YMT")
