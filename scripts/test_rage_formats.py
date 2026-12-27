"""Exercise the packaged viewer on temporary copies of the 12-variation lowr fixture."""
import os
from pathlib import Path
import shutil
import struct
import sys
import tempfile
import zlib
from PIL import Image
from test_bc7 import export, import_one, inventory, mcp_client, preview, validate


def colour(rgb565):
    return struct.pack("<HHI", rgb565, 0, 0)


def channel(value):
    return bytes([value]) + bytes(7)


# One constant-colour block or one pixel and its expected decoded RGBA.
CASES = [
    (b"DXT1", colour(0xf800), (255, 0, 0, 255)),
    (b"DXT3", b"\xaa"*8 + colour(0x07e0), (0, 255, 0, 170)),
    (b"DXT5", channel(180) + colour(31), (0, 0, 255, 180)),
    (b"ATI1", channel(90), (90, 90, 90, 255)),
    (b"ATI2", channel(120) + channel(180), (120, 180, 0, 255)),
    # Mode 6, blue endpoints set to zero. Avoid white, which is also A8's
    # visible colour on a material that uses alpha testing.
    (b"BC7 ", ((2**128 - 64) ^ (0x3fff << 35)).to_bytes(16, "little"), (255, 255, 1, 255)),
    (21, bytes([30, 80, 215, 211]), (215, 80, 30, 211)),
    (22, bytes([210, 154, 10, 0]), (10, 154, 210, 255)),
    (25, b"\x1f\xfc", (255, 0, 255, 255)),
    (28, bytes([133]), (255, 255, 255, 133)),
    (32, bytes([69, 42, 222, 230]), (69, 42, 222, 230)),
    (50, bytes([197]), (197, 197, 197, 255)),
]


def rewrite(path, tag, pattern):
    raw = path.read_bytes()
    flags = int.from_bytes(raw[8:12], "little")
    fields = [(27,1), (26,1), (25,1), (24,1), (17,127), (11,63), (7,15), (5,3), (4,1)]
    base = (512 << (flags & 15)) * sum(((flags >> shift) & mask) << i
                                        for i, (shift, mask) in enumerate(fields))
    data = bytearray(zlib.decompress(raw[16:], -15))
    def ptr(offset):
        return struct.unpack_from("<Q", data, offset)[0] & 0xfffffff
    desc = ptr(ptr(48))
    at = base + ptr(desc+112)
    block = isinstance(tag, bytes)
    unit = 16 if block else 1
    stride = 64 * len(pattern) // unit
    struct.pack_into("<HHHH4s", data, desc+80, 64, 64, 1, stride,
                     tag if block else tag.to_bytes(4, "little"))
    data[desc+93] = 1
    assert at + stride * 64 <= len(data)
    data[at:at+stride*64] = pattern * (4096 // unit)
    path.write_bytes(raw[:16] + zlib.compress(data, wbits=-15))


def check(exe, source, root):
    original = inventory(source)
    loose = root / "loose"
    shutil.copytree(source, loose)
    for path, (tag, pattern, _) in zip(sorted(loose.glob("*.ytd")), CASES, strict=True):
        rewrite(path, tag, pattern)
    call = mcp_client(exe, timeout=120, env=dict(os.environ, LOCALAPPDATA=str(root/"local"),
                                                  APPDATA=str(root/"roaming")))
    project = import_one(call, loose, root/"project", "female", len(CASES))
    validate(call, project)
    images = export(call, project, root/"images", "png", len(CASES))
    frames = set()
    for i, (tag, _, expected) in enumerate(CASES):
        with Image.open(images["variation", i, 0]) as image:
            assert image.convert("RGBA").getcolors() == [(4096, expected)], (tag, image.getpixel((0,0)))
        frames.add(preview(call, project, i))
        print("Rendered", tag, expected)
    assert len(frames) == len(CASES), len(frames)
    settings = call("set_texture_encoding", project=project, destination=root/"encoded",
                    items=[0], auto_compress=True, limit=512)
    call("build_project", project=settings["project"], output=root, name="converted")
    reopened = import_one(call, root/"converted"/"stream", root/"reopened", "female", len(CASES))
    validate(call, reopened)
    dds = export(call, reopened, root/"dds", "dds", len(CASES))
    for i, (tag, _, expected) in enumerate(CASES):
        code = dds["variation", i, 0].read_bytes()[84:88]
        assert code == (b"DXT1" if expected[3] == 255 else b"DXT5"), (tag,code)
        preview(call, reopened, i)
    assert inventory(source) == original
    print("PASS 12 distinct renders, exact RGBA, DXT1/5 rebuild and reimport, unchanged sources")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Enable Python assertions")
    with tempfile.TemporaryDirectory() as work:
        check(Path(sys.argv[1]).resolve(), Path(sys.argv[2]), Path(work))
