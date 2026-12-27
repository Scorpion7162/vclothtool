"""Compare every real male Durty hat hair expression with its original and rebuilt YMT."""
import json
import math
from pathlib import Path
import struct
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
hats = sorted((r for r in save["ClothData"] if r["TargetGender"] == 0 and r["DrawableType"] == 12),
              key=lambda r: r["Position"])
assert len(hats) == 24, len(hats)


def expressions(path):
    data = zlib.decompress(path.read_bytes()[16:], -15)
    # Locate the entire prop record sequence, avoiding isolated coincidental bytes.
    starts = [offset - 50 for offset in range(50, len(data) - 56 * (len(hats) - 1) - 1)
              if all(data[offset + 56 * i:offset + 56 * i + 2] == bytes([0, i])
                     for i in range(len(hats))) ]
    assert len(starts) == 1, (path, starts)
    return [struct.unpack_from("<f", data, starts[0] + 56 * i + 4)[0]
            for i in range(len(hats))]

call = mcp_client(exe, timeout=90)

original = expressions(ymt)
expected = []
for index, row in enumerate(hats):
    options = row["PedPropOptions"]
    value = float(options["HairCutValue"])
    expected.append(value)
    assert math.isclose(original[index], expected[-1], abs_tol=1e-6), (index, original[index], expected[-1], options)
    model = next(ymt.parent.rglob(f"{ymt.stem.replace('_01_mp_', '_01_p_mp_')}^p_head_{index:03}.ydd"), None)
    if model is None:
        assert index == 23  # Original stream lacks the last model but its YMT record exists.
        continue
    assert model.read_bytes() == (assets / row["MainPath"]).read_bytes(), index

with tempfile.TemporaryDirectory() as temp:
    base = Path(temp)
    save["ClothData"] = hats
    raw = msgpack.packb(save)
    subset = base / "hats.dctproj"
    subset.write_bytes(msgpack.packb([msgpack.ExtType(98, msgpack.packb(len(raw))),
                                     lz4.block.compress(raw, store_size=False)]))
    result = call("import_durty_project", source=str(subset), root=str(assets), destination=str(base / "managed"))
    project = base / "managed/pack.vcloth"
    managed = json.loads(project.read_bytes())
    assert len(managed["items"]) == 24
    for item in managed["items"]:
        assert item["slot"] == "p_head"
        serialized = json.dumps(item.get("durty_options", {}))
        assert "Hide hair under prop" not in serialized, item
        assert "Default hat hair cut" not in serialized, item
    call("build_project", project=str(project), output=str(base / "build"), name="hattest")
    rebuilt = expressions(next((base / "build").rglob("mp_m_freemode_01*.ymt")))
    for index, (before, after, value) in enumerate(zip(original, rebuilt, expected)):
        assert after == before == value, (index, before, after, value)
    print("Verified 23 original hat models and all 24, signed hair expressions and rebuilt YMT; no pending hair switches")

