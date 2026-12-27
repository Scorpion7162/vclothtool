"""Exercise edit_makeup with explicit target dictionaries on the packaged EXE."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import zlib
from PIL import Image
from makeup_fixture import create_overlays

exe = Path(sys.argv[1]).resolve()


def call(tool, reject=False, **args):
    request = dict(jsonrpc="2.0", id=1, method="tools/call",
                   params=dict(name=tool, arguments=args))
    raw = subprocess.check_output([exe, "--mcp"], input=(json.dumps(request)+chr(10)).encode(), timeout=60)
    result = json.loads(raw)["result"]
    assert bool(result.get("isError")) == reject, result
    text = result["content"][0]["text"]
    return text if reject else json.loads(text)


with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    create_overlays(root/"slots")
    first, second = sorted((root/"slots").glob("*.ytd"))
    opaque = root/"generic.ytd"
    opaque.write_bytes(first.read_bytes())
    image = Image.new("RGBA", (4, 4), (0, 0, 0, 0))
    image.paste((255, 40, 90, 255), (0, 0, 2, 4))
    png, dds = root/"look.png", root/"revision.dds"
    image.save(png)
    revision = Image.new("RGBA", (4, 4), (0, 0, 0, 0))
    revision.paste((30, 90, 255, 255), (2, 0, 4, 4))
    revision.save(dds)
    sources = {f: f.read_bytes() for f in (first, second, opaque, png, dds)}
    a = dict(source=str(opaque), template=str(first))
    b = dict(source=str(png), template=str(second))
    c = dict(source=str(dds), template=str(second))
    base = root/"base"
    result = call("edit_makeup", assignments=[a, b], destination=str(base))
    assert result["makeup_count"] == 2
    def assigned(folder):
        slots = json.loads((folder/"pack.vcloth").read_bytes())["makeup"]
        return (folder/slots[second.name]).read_bytes()

    def check_mask(payload, artwork):
        # create_overlays uses one 512-byte system page and one 4x4 BC1 block.
        data = zlib.decompress(payload[16:], -15)
        assert data[168:172] == b"DXT1"
        decoded = Image.frombytes("RGBA", (4, 4), data[512:520], "bcn", 1)
        assert decoded.getchannel("A").tobytes() == artwork.getchannel("A").tobytes()

    base_payload = assigned(base)
    check_mask(base_payload, image)
    original = {f: f.read_bytes() for f in base.rglob("*") if f.is_file()}
    for i, args in enumerate([dict(assignments=[]), dict(assignments=[b,c]),
                              dict(assignments=[a],remove=first.name),
                              dict(assignments=[b,dict(a,template=str(second))]),
                              dict(assignments=[b,dict(a,source=str(root/"missing.png"))])]):
        dest = root/f"failed{i}"
        call("edit_makeup", reject=True, project=str(base), destination=str(dest), **args)
        assert not dest.exists()
    revised = root/"revision"
    result = call("edit_makeup", project=str(base), assignments=[c], destination=str(revised))
    assert result["makeup_count"] == 2
    revised_payload = assigned(revised)
    assert revised_payload != base_payload
    check_mask(revised_payload, revision)
    assert all(f.read_bytes()==raw for f,raw in {**original, **sources}.items())
    for path in sources:
        path.unlink()
    call("build_project", project=str(revised), output=str(root), name="published")
    built = {f.name:f.read_bytes() for f in (root/"published").rglob("*.ytd")}
    assert set(built)=={first.name, second.name} and built[first.name]==sources[first]
    assert built[second.name] == revised_payload != sources[second]
    print("MCP assignment, revision isolation, rollback and offline export passed")
