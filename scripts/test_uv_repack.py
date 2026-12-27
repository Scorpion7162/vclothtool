"""Run with a packaged EXE and VCLOTH_SAMPLE pointing to the Legacy jbib fixture."""
import base64
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import zlib

from PIL import Image, ImageChops, ImageStat


def digest_tree(folder):
    return {p.relative_to(folder): hashlib.sha256(p.read_bytes()).digest()
            for p in folder.rglob("*") if p.is_file()}


def call(tool, project, *, reject=False, **params):
    request = dict(jsonrpc="2.0", id=1, method="tools/call",
                   params=dict(name=tool, arguments=dict(project=str(project), **params)))
    raw = subprocess.check_output(
        [str(Path(sys.argv[1]).resolve(strict=True)), "--mcp"],
        input=(json.dumps(request) + "\n").encode(), timeout=120,
        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    result = json.loads(raw)["result"]
    assert bool(result.get("isError")) == reject, str(result)[:400]
    if reject:
        return
    content = result["content"][0]
    if content["type"] == "image":
        return Image.open(io.BytesIO(base64.b64decode(content["data"]))).convert("RGBA")
    return json.loads(content["text"])


def expanded(path):
    raw = path.read_bytes()
    assert raw.startswith(b"RSC7")
    return zlib.decompress(raw[16:], -15)


def check_combined(root, old, saved, assets):
    destination = root / "optimized"
    result = call("repack_uv", old, item=0, texture_limit=512, destination=str(destination))
    assert result["texture_limit"] == 512
    project = Path(result["project"])
    assert project == destination / "pack.vcloth"
    untouched = json.loads(project.read_bytes())["items"][1]
    for name, original in zip([untouched["model"], *untouched["textures"]], assets, strict=True):
        assert expanded(destination / name) == expanded(original)

    def entries(manifest, fmt):
        folder = root / fmt
        exported = call("export_textures", manifest, items=[0], format=fmt, destination=str(folder))
        rows = Path(exported["index"]).read_text(encoding="utf-8").splitlines()
        return {(r["kind"], r["position"], r["entry"], r["name"]): folder / r["file"]
                for r in map(json.loads, rows)}

    # Compare against packed pixels before optimization. AutoAlpha chooses its
    # format from those pixels, not from the source dictionary's compression.
    before = entries(saved, "png")
    after = entries(project, "dds")
    assert before.keys() == after.keys()
    assert {key[1] for key in after if key[0] == "variation"} == {0, 1}
    resized = 0
    resized_variations = set()
    for key, path in after.items():
        with Image.open(before[key]) as original:
            width, height = original.size
            opaque = original.convert("RGBA").getchannel("A").getextrema()[0] == 255
        if max(width, height) > 512:
            resized += 1
            if key[0] == "variation":
                resized_variations.add(key[1])
        while max(width, height) > 512:
            width, height = max(width // 2, 1), max(height // 2, 1)
        with path.open("rb") as stream:
            header = stream.read(128)
        assert header[:4] == b"DDS " and struct.unpack_from("<II", header, 12) == (height, width), key
        codec = header[84:88]
        if key[0] == "variation" or codec not in (b"ATI1", b"ATI2"):
            assert codec == (b"DXT1" if opaque else b"DXT5"), (key, codec, opaque)
    assert resized_variations == {0, 1}, ("Expected both jbib variations to shrink", resized_variations)
    for lod in (0, 1, 2):
        packed, optimized = [call("inspect_drawable", p, item=0, lod=lod) for p in (saved, project)]
        assert packed["uvBounds"] == optimized["uvBounds"] and packed["lod_stats"] == optimized["lod_stats"]
    invalid = root / "invalid-limit"
    call("repack_uv", old, item=0, texture_limit=123, destination=str(invalid), reject=True)
    assert not invalid.exists()
    print(f"Combined UV repack resized {resized} maps, checked compression and rejected invalid limits")


def main():
    sample = Path(os.environ["VCLOTH_SAMPLE"])
    assets = [next(sample.glob(pattern)) for pattern in (
        "*jbib_000_u.ydd", "*jbib_diff_000_a_uni.ytd", "*jbib_diff_000_b_uni.ytd")]
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        source = root / "original"
        source.mkdir()
        copies = [source / p.name for p in assets]
        for asset, copy in zip(assets, copies):
            shutil.copyfile(asset, copy)
        project = source / "pack.vcloth"
        garment = dict(gender="female", slot="jbib", suffix="u", index=0,
                       model=copies[0].name, textures=[p.name for p in copies[1:]])
        # An unselected garment sharing the exact same inputs must remain intact.
        project.write_text(json.dumps(dict(addon=True, items=[garment, dict(garment, index=1)])))
        original = digest_tree(source)
        target = root / "repacked"
        result = call("repack_uv", project, item=0, destination=str(target))
        saved = Path(result["project"])
        assert saved == target / "pack.vcloth" and result["item"] == 0
        assert digest_tree(source) == original
        moved = source.rename(root / "offline")
        selected, untouched = json.loads(saved.read_bytes())["items"]
        for item, changed in [(selected, True), (untouched, False)]:
            for name, asset in zip([item["model"], *item["textures"]], assets, strict=True):
                output = (target / name).resolve(strict=True)
                assert output.is_relative_to(target.resolve()), output
                assert (expanded(output) != expanded(asset)) == changed, name

        old = moved / project.name
        for level in (0, 1, 2):
            before, after = [call("inspect_drawable", p, item=0, lod=level)
                             for p in (old, saved)]
            assert before["lods"] == after["lods"] == [0, 1, 2]
            for field in ("lod_stats", "vertices", "triangles", "bounds",
                          "missingUV", "collapsedUV", "outsideUV", "entries", "embedded"):
                assert before[field] == after[field], (level, field)
            assert before["uvBounds"] != after["uvBounds"], level
            rendered = []
            for variation in (0, 1):
                a, b = [call("preview_item", p, item=0, lod=level, texture=variation,
                             width=256, height=256, transparent=True) for p in (old, saved)]
                visible = ImageChops.lighter(a.getchannel("A"), b.getchannel("A"))
                assert visible.getbbox(), (level, variation)
                error = ImageStat.Stat(ImageChops.difference(a, b), visible).mean
                assert sum(error) / 4 < 12, (level, variation, error)
                rendered.append(b.tobytes())
            assert rendered[0] != rendered[1], level
        frozen = digest_tree(target)
        check_combined(root, old, saved, assets)
        call("repack_uv", old, item=0, destination=str(target), reject=True)
        assert digest_tree(target) == frozen
        failed = root / "failed"
        call("repack_uv", old, item=2, destination=str(failed), reject=True)
        assert not failed.exists() and digest_tree(moved) == original
        # Fail late, after writing the mesh and first dictionary into staging.
        damaged = root / "damaged"
        shutil.copytree(moved, damaged)
        (damaged / copies[-1].name).write_bytes(b"invalid dictionary")
        damaged_before = digest_tree(damaged)
        call("repack_uv", damaged / project.name, item=0, destination=str(failed), reject=True)
        assert not failed.exists() and digest_tree(damaged) == damaged_before
        assert digest_tree(moved) == original and digest_tree(target) == frozen
        print("UV repack preserved 3 LODs, 2 variations, shared originals and atomic rejection")


if __name__ == "__main__":
    main()
