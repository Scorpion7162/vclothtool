"""Run with a packaged EXE and VCLOTH_SAMPLE pointing to the Legacy jbib fixture."""
import json
import os
from pathlib import Path
import shutil
import struct
import tempfile
import zlib

from PIL import ImageChops, ImageStat

from test_uv_repack import call, digest_tree, expanded


GRID = 128


def uv_slots(data, system_size, positions=None, buffers=None):
    """Return all UV0 offsets and formats, and the subset referenced by faces."""
    def read(fmt, at):
        return struct.unpack_from("<" + fmt, data, at)[0]

    def pointer(at):
        address = read("Q", at)
        offset = address & 0x0FFFFFFF
        if address >> 28 == 5:
            assert offset < system_size
            return offset
        assert address >> 28 == 6 and system_size + offset < len(data)
        return system_size + offset

    def pointers(at):
        start = pointer(at)
        return [pointer(start + 8 * i) for i in range(read("H", at + 8))]

    slots = {}
    indexed = set()
    sizes = {1: 4, 2: 4, 3: 8, 5: 8, 6: 12, 7: 16, 8: 4, 9: 4, 10: 4}
    for drawable in pointers(0x30):
        for level in range(4):
            lod_slot = drawable + 0x50 + 8 * level
            if not read("Q", lod_slot):
                continue
            lod = pointer(lod_slot)
            if not read("H", lod + 8):
                continue
            for model in pointers(lod):
                for geometry in pointers(model + 8):
                    vertices = pointer(geometry + 0x18)
                    indices = pointer(geometry + 0x38)
                    stride = read("H", vertices + 8)
                    count = read("I", vertices + 0x18)
                    streams = {pointer(vertices + field) for field in (0x10, 0x20)
                               if read("Q", vertices + field)}
                    assert len(streams) == 1
                    base = streams.pop()
                    layout = pointer(vertices + 0x30)
                    flags, types = read("I", layout), read("Q", layout + 8)
                    assert flags & ~0xC03E == 0x41 and types & 15 == 6
                    offset = sum(sizes[(types >> (4 * i)) & 15]
                                 for i in range(6) if flags & (1 << i))
                    fmt = {1: "<ee", 5: "<ff"}[(types >> 24) & 15]
                    assert offset + struct.calcsize(fmt) <= stride
                    assert base + count * stride <= system_size
                    for i in range(count):
                        if positions is not None:
                            positions.add(base + i * stride)
                        slots[base + i * stride + offset] = fmt
                    faces = pointer(indices + 0x10)
                    if buffers is not None:
                        buffers.add((base, count, stride, faces, read("I", indices + 8)))
                    for i in range(read("I", indices + 8)):
                        vertex = read("H", faces + i * 2)
                        assert vertex < count
                        indexed.add(base + vertex * stride + offset)
    assert indexed
    return slots, indexed


def mesh_data(path, positions=None, buffers=None):
    header = path.read_bytes()[:16]
    version, flags = struct.unpack_from("<II", header, 4)
    assert version == 165, path
    fields = ((27, 1), (26, 1), (25, 1), (24, 1), (17, 127),
              (11, 63), (7, 15), (5, 3), (4, 1))
    pages = sum(((flags >> shift) & mask) << i
                for i, (shift, mask) in enumerate(fields))
    data = bytearray(expanded(path))
    slots, indexed = uv_slots(data, pages * (512 << (flags & 15)), positions, buffers)
    return header, data, slots, indexed


def compress_uv(path, origin):
    header, data, slots, _ = mesh_data(path)
    for at, fmt in slots.items():
        uv = struct.unpack_from(fmt, data, at)
        assert all(0 <= value <= 1 for value in uv), (path, uv)
        struct.pack_into(fmt, data, at, *(origin + value / 16 for value in uv))
    compressor = zlib.compressobj(wbits=-15)
    path.write_bytes(header + compressor.compress(data) + compressor.flush())


def indexed_uvs(path):
    _, data, slots, indexed = mesh_data(path)
    return {at: struct.unpack_from(slots[at], data, at) for at in sorted(indexed)}


def padded_rect(points):
    axes = list(zip(*points.values()))
    lo = [int(min(axis) * GRID) - 2 for axis in axes]
    end = [int(max(axis) * GRID) + 3 for axis in axes]
    return lo, end


def check_adjacent(before, after):
    rects = [padded_rect(points) for points in before]
    assert all(rects[0][1][axis] < rects[1][0][axis] for axis in (0, 1)), rects
    sizes = [[end[axis] - lo[axis] for axis in (0, 1)] for lo, end in rects]
    assert all(old.keys() == new.keys() for old, new in zip(before, after, strict=True))

    # Accept either shelf orientation and either ordering. Check every indexed
    # UV against the corresponding translation and atlas normalization.
    for along in (0, 1):
        atlas = [max(size[axis] for size in sizes) for axis in (0, 1)]
        atlas[along] = sum(size[along] for size in sizes)
        for first in (0, 1):
            error = max(
                abs(new[at][axis] -
                    (uv[axis] * GRID - rects[i][0][axis] +
                     (sizes[first][axis] if axis == along and i != first else 0)) /
                    atlas[axis])
                for i, (old, new) in enumerate(zip(before, after, strict=True))
                for at, uv in old.items() for axis in (0, 1)
            )
            if error < 0.0005:
                return
    raise AssertionError("Packed UVs do not match two adjacent padded rectangles")


def main():
    sample = Path(os.environ["VCLOTH_SAMPLE"])
    model, *textures = [next(sample.glob(pattern)) for pattern in (
        "*jbib_000_u.ydd", "*jbib_diff_000_a_uni.ytd", "*jbib_diff_000_b_uni.ytd")]
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        source = root / "source"
        source.mkdir()
        models = [source / model.name, source / "alternate.ydd"]
        # Both variations have visible fabric in the lower-right of the map.
        for copy, origin in zip(models, (100.25 / GRID, 115.25 / GRID), strict=True):
            shutil.copyfile(model, copy)
            compress_uv(copy, origin)
        for texture in textures:
            shutil.copyfile(texture, source / texture.name)
        manifest = source / "pack.vcloth"
        garment = dict(gender="female", slot="jbib", suffix="u", index=0,
                       model=models[0].name, alternates=[models[1].name],
                       textures=[p.name for p in textures])
        manifest.write_text(json.dumps(dict(addon=True, items=[garment])), encoding="utf-8")
        original = digest_tree(source)

        target = root / "packed"
        result = call("repack_uv", manifest, item=0, destination=str(target))
        saved = Path(result["project"])
        assert saved == target / "pack.vcloth" and result["item"] == 0
        assert digest_tree(source) == original
        packed, = json.loads(saved.read_bytes())["items"]
        alternate, = packed["alternates"]
        outputs = [(target / name).resolve(strict=True) for name in (packed["model"], alternate)]
        assert all(path.is_relative_to(target.resolve()) for path in outputs)
        check_adjacent([indexed_uvs(path) for path in models],
                       [indexed_uvs(path) for path in outputs])

        for selection in ({}, {"alternate": 0}):
            for lod in (0, 1, 2):
                args = dict(item=0, lod=lod, **selection)
                old, new = [call("inspect_drawable", p, **args) for p in (manifest, saved)]
                assert old["lods"] == new["lods"] == [0, 1, 2]
                for field in ("lod_stats", "vertices", "triangles", "bounds",
                              "missingUV", "collapsedUV", "outsideUV", "entries", "embedded"):
                    assert old[field] == new[field], (selection, lod, field)
                for variation in (0, 1):
                    a, b = [call("preview_item", p, **args, texture=variation,
                                 width=256, height=256, transparent=True)
                            for p in (manifest, saved)]
                    visible = ImageChops.lighter(a.getchannel("A"), b.getchannel("A"))
                    assert visible.getbbox(), (selection, lod, variation)
                    error = ImageStat.Stat(ImageChops.difference(a, b), visible).mean
                    assert sum(error) / 4 < 12, (selection, lod, variation, error)
        print("UV repack placed both islands side by side and preserved geometry and appearance")


if __name__ == "__main__":
    main()
