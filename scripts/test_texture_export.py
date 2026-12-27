"""Export every entry from a local grzy project and verify index coverage."""
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import zlib

def call(tool, **args):
    request = dict(jsonrpc="2.0", id=1, method="tools/call", params=dict(name=tool, arguments=args))
    run = subprocess.run([Path(sys.argv[1]).resolve(), "--mcp"], input=(json.dumps(request)+"\n").encode(),
                         capture_output=True, timeout=1800, check=True)
    reply = json.loads(run.stdout)["result"]
    assert not reply.get("isError"), str(reply)[:600]
    return json.loads(reply["content"][0]["text"])

def dictionary_entries(path):
    # Read the Legacy pointer lists independently of the exporter's index.
    raw = path.read_bytes()
    assert raw[:4] == b"RSC7", path
    data = zlib.decompress(raw[16:], -15)

    def pointer(offset):
        address, = struct.unpack_from("<Q", data, offset)
        if not address:
            return None
        assert address >> 28 == 5, (path, offset)
        return address - 0x50000000

    def pointers(offset):
        count, = struct.unpack_from("<H", data, offset + 8)
        table = pointer(offset)
        return [pointer(table + 8 * i) for i in range(count)]

    descriptors = pointers(0x30)
    if path.suffix.lower() == ".ydd":
        # Drawables can share a texture descriptor. Its first occurrence sets its ordinal.
        embedded = {}
        for drawable in descriptors:
            group = pointer(drawable + 0x10)
            dictionary = pointer(group + 8) if group is not None else None
            if dictionary is not None:
                embedded.update(dict.fromkeys(pointers(dictionary + 0x30)))
        descriptors = list(embedded)
    else:
        assert descriptors, path
    for ordinal, descriptor in enumerate(descriptors):
        start = pointer(descriptor + 40)
        name = data[start:data.index(b"\0", start)].decode(errors="replace") if start is not None else ""
        width, height = struct.unpack_from("<HH", data, descriptor + 80)
        yield name or f"Texture {ordinal + 1}", (height, width)

with tempfile.TemporaryDirectory() as directory:
    temp = Path(directory)
    project = call("import_grzy_project", source=os.environ["VCLOTH_GRZY_SAVE"],
                   root=os.environ["VCLOTH_GRZY_ROOT"], destination=str(temp/"copy"), relocate=True)
    manifest = Path(project["project"])
    rows = json.loads(manifest.read_bytes())["items"]
    expected = {}
    for i, row in enumerate(rows):
        sources = [("model", 0, row["model"])]
        sources.extend(("alternate", j, p) for j, p in enumerate(row.get("alternates", []), 1))
        sources.extend(("variation", j, p) for j, p in enumerate(row["textures"]))
        for kind, position, asset in sources:
            path = manifest.parent / asset
            for ordinal, (name, size) in enumerate(dictionary_entries(path)):
                expected[i, kind, position, ordinal] = (path.name, name, size)
    print(len(rows), "garments and", len(expected), "dictionary entries")
    output = temp/"originals"
    result = call("export_textures", project=project["project"], destination=str(output),
                  format="dds", items=list(range(len(rows))))
    files = set()
    embedded = 0
    with Path(result["index"]).open(encoding="utf8") as index:
        for line in index:
            entry = json.loads(line)
            key = (entry["item"], entry["kind"], entry["position"], entry["entry"])
            assert key in expected, ("Unexpected or duplicate entry", key)
            source, name, size = expected.pop(key)
            assert (entry["source"], entry["name"]) == (source, name), (key, entry)
            path = (output/entry["file"]).resolve(strict=True)
            assert path not in files and path.is_relative_to(output.resolve())
            files.add(path)
            if entry["kind"] != "variation":
                embedded += 1
            with path.open("rb") as image:
                header = image.read(128)
                assert header[:8] == b"DDS "+(124).to_bytes(4,"little") and path.stat().st_size > 128
                assert struct.unpack_from("<II", header, 12) == size, key
    assert not expected, ("Missing dictionary entries", list(expected)[:10])
    assert len(files) == result["count"] > 0
    print(len(files), "DDS files verified including", embedded, "embedded textures")
