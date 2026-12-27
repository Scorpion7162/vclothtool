"""Recover hat settings from a real resource whose streamed assets are incomplete."""
import json
from pathlib import Path
import shutil
import struct
import sys
import tempfile
import zlib

from mcp_driver import mcp_client

exe, source = map(Path, sys.argv[1:])

call = mcp_client(exe.resolve(), timeout=90)


def expressions(path, count):
    data = zlib.decompress(path.read_bytes()[16:], -15)
    table = struct.unpack_from("<Q", data, 48)[0] - 0x50000000
    blocks = struct.unpack_from("<H", data, 76)[0]
    props = []
    for n in range(blocks):
        kind, size, address = struct.unpack_from("<IIQ", data, table + 16*n)
        if kind == 0x05a2b494 and size:
            assert size >= count*56
            props.append(address - 0x50000000)
    start, = props
    for i in range(count):
        assert data[start+56*i+50:start+56*i+52] == bytes([0,i])
    return [struct.unpack_from("<f", data, start + 56 * i + 4)[0]
            for i in range(count)]


with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    subset = root / "subset"
    selected = [source / "fxmanifest.lua", source / "mp_m_freemode_01_mp_m_mega.meta",
                source / "stream/mp_m_freemode_01_mp_m_mega.ymt"]
    for path in source.rglob("*"):
        if path.is_file() and path.name.startswith("mp_m_freemode_01_p_mp_m_mega^"):
            if any(token in path.name for token in ("p_head_000.", "p_head_003.",
                                                    "p_head_diff_000_", "p_head_diff_003_")):
                selected.append(path)
    assert sum(p.suffix == ".ydd" for p in selected) == 2, selected
    assert any(p.suffix == ".ytd" for p in selected), selected
    for path in selected:
        target = subset / path.relative_to(source)
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(path, target)
    report = call("import_project", source=str(subset), destination=str(root / "managed"),
                  gender="male", addon=True)
    print(json.dumps(report, indent=2), flush=True)
    assert report["count"] == 2, report
    call("build_project", project=str(root / "managed/pack.vcloth"),
         output=str(root / "build"), name="partialtest")
    rebuilt = expressions(next((root / "build").rglob("mp_m_freemode_01*.ymt")), 2)
    assert rebuilt == [-1.0, -0.5], rebuilt
    warnings = report.get("warnings", [])
    grouped = [warning for warning in warnings if "YMT settings" in str(warning)]
    assert len(grouped) == 1, warnings
    print("Verified partial resource hair scales 1 and 0.5 and one grouped YMT settings warning")

