"""Run with Pillow and Python 3.10+.

py scripts/test_bc7.py EXE target/rencloth target/rencloth2
Add --require-luac to require Lua syntax checks for every generated manifest.

Use the original female lowr_079 and male jbib_029 folders. Each call starts a
fresh process so saved edits, builds and exports cannot rely on in-memory data.
"""
import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import xml.etree.ElementTree as ET

from PIL import Image, ImageChops, ImageStat

if __package__:
    from .mcp_driver import mcp_client
else:
    from mcp_driver import mcp_client


def digest(path):
    return hashlib.sha256(path.read_bytes()).digest()


def inventory(folder):
    return {p.relative_to(folder): digest(p) for p in folder.rglob("*") if p.is_file()}


def import_one(call, source, dest, gender, count):
    result = call("import_project", source=source, destination=dest, gender=gender, addon=True)
    assert result["count"] == 1, result
    project = Path(result["project"])
    row, = json.loads(project.read_bytes())["items"]
    assert row["gender"] == gender and len(row["textures"]) == count
    return project


def validate(call, project):
    report = call("check_project", project=project, refresh=True)
    assert report["valid"] and not report["errors"], report["findings"][:2]
    issues = [f for f in report["findings"] if any(
        term in f["detail"].lower() for term in ("decode", "unsupported", "preview")
    )]
    assert not issues, (len(issues), issues[0]["detail"])


def preview(call, project, index, *, item=0):
    png = call("preview_item", project=project, item=item, texture=index, width=384, height=384)
    with Image.open(io.BytesIO(png)) as image:
        assert image.format == "PNG" and image.size == (384, 384)
        pixels = image.convert("RGBA")
        assert pixels.getbbox() and any(lo != hi for lo, hi in pixels.getextrema()[:3])
        return hashlib.sha256(pixels.tobytes()).digest()


def export(call, project, folder, fmt, count):
    result = call("export_textures", project=project, items=[0], destination=folder, format=fmt)
    files = {}
    for line in Path(result["index"]).read_text(encoding="utf8").splitlines():
        record = json.loads(line)
        key = (record["kind"], record["position"], record["entry"])
        path = (folder / record["file"]).resolve(strict=True)
        assert path.is_relative_to(folder.resolve()) and key not in files
        files[key] = path
    expected = {("variation", i, 0) for i in range(count)} | {("model", 0, 0), ("model", 0, 1)}
    assert set(files) == expected and len(set(files.values())) == result["count"]
    return files


def check_dds(files, male, optimised=False):
    for key, path in files.items():
        data = path.read_bytes()
        assert data[:8] == b"DDS |\0\0\0", key
        bc7 = key[0] == "variation" or (male and key == ("model", 0, 1))
        if bc7 and not optimised:
            assert data[84:88] == b"DX10" and int.from_bytes(data[128:132], "little") == 98, key
        else:
            assert data[84:88] in (b"DXT1", b"DXT5"), (key, data[84:88])
        with Image.open(path) as image:
            image.load()
            edge = 256 if key == ("model", 0, 0) else 512
            if male and key == ("model", 0, 1) and not optimised:
                edge = 1024
            assert image.size == (edge, edge), (key, image.size)


def check_png(files, dds, male):
    # Pillow's independent DX10 decoder catches channel swaps and opaque fallbacks.
    for key, path in files.items():
        if key[0] != "variation" and not (male and key == ("model", 0, 1)):
            continue
        with Image.open(path) as image, Image.open(dds[key]) as ref:
            assert image.format == "PNG" and image.size == ref.size
            diff = ImageChops.difference(image.convert("RGBA"), ref.convert("RGBA"))
            assert max(hi for _, hi in diff.getextrema()) <= 1, (key, diff.getextrema())


def check_resource(resource, gender, count, luac):
    # Independent of the application's own manifest and shop metadata parsers.
    ped = f"mp_{gender[0]}_freemode_01"
    full = f"{ped}_{resource.name}"
    manifest = resource / "fxmanifest.lua"
    if luac:
        subprocess.run([luac, "-p", manifest], check=True, timeout=15)
    declarations = [s.strip() for s in manifest.read_text(encoding="utf8").splitlines() if s.strip()]
    for declaration in ("fx_version 'cerulean'", "game 'gta5'", f"file '{full}.meta'",
                        f"data_file 'SHOP_PED_APPAREL_META_FILE' '{full}.meta'"):
        assert declarations.count(declaration) == 1, declaration
    shop = ET.parse(resource / f"{full}.meta").getroot()
    assert shop.tag == "ShopPedApparel"
    assert shop.findtext("pedName") == ped and shop.findtext("dlcName") == resource.name
    assert shop.findtext("fullDlcName") == full
    assert shop.findtext("eCharacter") == ("SCR_CHAR_MULTIPLAYER_F" if gender == "female"
                                           else "SCR_CHAR_MULTIPLAYER")
    slot, model, colour = ("lowr", "r", "whi") if gender == "female" else ("jbib", "u", "uni")
    expected = [f"{full}.ymt", f"{full}^{slot}_000_{model}.ydd"]
    expected.extend(f"{full}^{slot}_diff_000_{chr(97 + i)}_{colour}.ytd" for i in range(count))
    stream = sorted(p.name for p in (resource / "stream").rglob("*") if p.is_file())
    assert stream == sorted(expected), stream


def exercise(exe, folder, gender, count, root, failures, luac=None):
    call = mcp_client(exe, timeout=120, env=dict(os.environ, LOCALAPPDATA=str(root / "local"),
                                                 APPDATA=str(root / "roaming")))

    def run(label, check):
        try:
            result = check()
        except Exception as error:
            failures.append(f"{gender} {label}")
            print("FAIL", failures[-1], repr(error)[:500], flush=True)
        else:
            print("PASS", gender, label, flush=True)
            return result

    source = root / "source"
    shutil.copytree(folder, source)
    original = inventory(source)
    project = import_one(call, source, root / "managed", gender, count)
    before = inventory(project.parent)
    male = gender == "male"
    run("validation", lambda: validate(call, project))
    previews = [run(f"preview {i + 1}", lambda: preview(call, project, i)) for i in range(count)]
    if len(set(previews) - {None}) != count:
        failures.append(f"{gender} expected {count} distinct rendered variations")
    dds = export(call, project, root / "dds", "dds", count)
    run("DDS export", lambda: check_dds(dds, male))
    run("PNG pixels against DDS", lambda: check_png(
        export(call, project, root / "png", "png", count), dds, male))

    def edit():
        replacement = root / "red.png"
        Image.new("RGBA", (512, 512), (209, 35, 49, 255)).save(replacement)
        call("edit_project", project=project, item=0, destination=root / "edited",
             replace_texture=dict(index=0, path=replacement, entry=0))
        replacement.unlink()
        edited = root / "edited" / "pack.vcloth"
        validate(call, edited)
        assert preview(call, edited, 0) != previews[0], "Edited colour did not change"
        assert preview(call, edited, 1) == previews[1], "Adjacent colour changed"
        updated = export(call, edited, root / "edited-dds", "dds", count)
        check_dds(updated, male)
        for key, path in updated.items():
            assert (digest(path) != digest(dds[key])) == (key == ("variation", 0, 0)), key
        files = export(call, edited, root / "edited-png", "png", count)
        with Image.open(files["variation", 0, 0]) as image:
            mean = ImageStat.Stat(image.convert("RGB")).mean
            assert max(abs(a - b) for a, b in zip(mean, (209, 35, 49))) <= 8, mean

    def round_trip(source_project, name):
        call("build_project", project=source_project, output=root, name=name)
        resource = root / name
        check_resource(resource, gender, count, luac)
        assert call("verify_resource", source=resource)["valid"]
        reopened = import_one(call, resource, root / f"reopened-{name}", gender, count)
        validate(call, reopened)
        rendered = [preview(call, reopened, i) for i in range(count)]
        assert len(set(rendered)) == count, "Reimport lost distinct variations"
        if name == "regular":
            assert rendered == previews, "Appearance or texture order changed after reimport"
        else:
            loose = import_one(call, resource / "stream", root / "loose", gender, count)
            validate(call, loose)
            assert rendered == [preview(call, loose, i) for i in range(count)], "Stream order changed"
        print(f"PASS {gender} {name} manifest, shop, stream and {count} reimport previews")
        return reopened

    def build():
        round_trip(project, "regular")
        resource = root / "regular"
        for suffix in (".ydd", ".ytd"):
            expected = sorted(v for p, v in original.items() if p.suffix.lower() == suffix)
            assert sorted(digest(p) for p in resource.rglob("*" + suffix)) == expected, suffix

    def replace_dds():
        # Replace the light first variation with the dark second variation.
        # BC7 re-encoding is lossy, so compare decoded pixels, not file hashes.
        dark = dds["variation", 1, 0]
        call("edit_project", project=project, item=0, destination=root / "dds-edit",
             replace_texture=dict(index=0, path=dark, entry=0))
        revised = root / "dds-edit" / "pack.vcloth"
        updated = export(call, revised, root / "dds-edit-export", "dds", count)
        check_dds(updated, male)
        with Image.open(dark) as expected, Image.open(updated["variation", 0, 0]) as image:
            delta = ImageChops.difference(expected.convert("RGBA"), image.convert("RGBA"))
            assert max(ImageStat.Stat(delta).mean) < 8, ImageStat.Stat(delta).mean

    def optimise():
        settings = call("set_texture_encoding", project=project, destination=root / "encoding",
                        items=[0], auto_compress=True, limit=512)
        reopened = round_trip(settings["project"], "optimised")
        converted = export(call, reopened, root / "converted", "dds", count)
        check_dds(converted, male, optimised=True)

    run("PNG edit and reopen", edit)
    run("BC7 DDS replacement and reopen", replace_dds)
    run("original build and verification", build)
    run("optimise, build, reimport and verify", optimise)
    assert inventory(source) == original and inventory(project.parent) == before, "Source changed"


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run with assertions enabled")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--require-luac", action="store_true")
    for name in ("exe", "female", "male"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    luac = shutil.which("luac")
    if args.require_luac and not luac:
        parser.error("Install luac on PATH to check Lua syntax")
    print("Manifest syntax checker:", luac or "skipped (luac not on PATH)")
    failures = []
    for gender, count in (("female", 12), ("male", 4)):
        with tempfile.TemporaryDirectory() as temp:
            exercise(args.exe.resolve(strict=True), getattr(args, gender), gender, count,
                     Path(temp), failures, luac)
    if failures:
        raise SystemExit("Failed checks: " + ", ".join(failures))
    print("Both garments and all 16 variations passed. Original project and source bytes unchanged.")
