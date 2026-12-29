"""Test import and build failures. Pass --large to also stream a 256 MiB + 512 B fixture."""
import argparse
import json
import os
from pathlib import Path
import struct
import tempfile
from zipfile import ZipFile
import zlib

from mcp_driver import mcp_client


def check_streams(call, root, source, texture):
    # Only the declared page lengths and DEFLATE stream are valid in this size fixture.
    pages = bytearray(struct.pack("<4sIII", b"RSC7", 13, (1 << 17) | 15, 1 << 27))
    encoder = zlib.compressobj(1, zlib.DEFLATED, -15)
    block = bytes(1 << 20)
    for _ in range(256):
        pages.extend(encoder.compress(block))
    pages.extend(encoder.compress(bytes(512)))
    pages.extend(encoder.flush())
    original = texture.read_bytes()
    unknown = original[:4] + struct.pack("<I", 999) + original[8:]
    for label, payload, expected in [
        ("large", pages, "256 MiB"),
        ("unknown", unknown, "version 999"),
        ("damaged", pages[:1024], "Invalid Legacy payload"),
    ]:
        texture.write_bytes(payload)
        saved = call("import_project", source=source, destination=root / label, gender="female")
        project = saved["project"]
        report = call("check_project", project=project, refresh=True)
        assert any(expected in row["detail"] for row in report["findings"]), report
        if label == "damaged":
            assert not report["valid"]
            call("build_project", project=project, name="blocked", output=root, reject=True)
            assert not (root / "blocked").exists()
        else:
            assert report["valid"], report
            output = root / ("out_" + label)
            call("build_project", project=project, name=output.name, output=root)
            result = call("verify_resource", source=output)
            assert result["valid"], result
            if label == "unknown":
                assert any(expected in text for text in result["warnings"]), result
            else:
                next(output.rglob("*.ytd")).write_bytes(pages[:1024])
                result = call("verify_resource", source=output)
                assert not result["valid"] and any("Invalid Legacy payload" in e for e in result["errors"])
        assert texture.read_bytes() == payload
    print("Oversized streams, damaged payloads and unrecognised version warnings passed")


def run(exe, root, large=False):
    call = mcp_client(exe, timeout=60, env=dict(os.environ, LOCALAPPDATA=str(root)))
    ydd, ytd = "jbib_000_u.ydd", "jbib_diff_000_a_uni.ytd"
    with ZipFile(Path(__file__).resolve().parents[1] / "assets/freemode.zip") as archive:
        model, texture = (archive.read("mp_f_freemode_01/" + name) for name in (ydd, ytd))

    source = root / "assets"
    source.mkdir()
    (source / "dress.fbx").write_bytes(b"unsupported")
    call("import_project", source=source, destination=root / "unsupported", gender="female",
         reject="YDD")
    assert not (root / "unsupported").exists()
    broken = root / "broken.zip"
    broken.write_bytes(b"PK\x03\x04incomplete")
    call("import_project_zip", source=broken, destination=root / "unzipped",
         reject="Cannot read broken.zip")
    assert not (root / "unzipped").exists()
    with ZipFile(broken, "w") as archive:
        archive.writestr(ydd, model)
    corrupt = bytearray(broken.read_bytes())
    corrupt[corrupt.index(b"RSC7") + 128] ^= 1
    broken.write_bytes(corrupt)
    call("import_project_zip", source=broken, destination=root / "unzipped",
         reject=f"Cannot extract {ydd}")
    assert not (root / "unzipped").exists() and broken.read_bytes() == corrupt

    for label, drawable, dictionary in [
        ("swapped", texture, model),
        ("short_model", model[:128], texture),
        ("short_texture", model, texture[:128]),
        ("valid", model, texture),
    ]:
        (source / ydd).write_bytes(drawable)
        (source / ytd).write_bytes(dictionary)
        saved = call("import_project", source=source, destination=root / label, gender="female")
        project = Path(saved["project"])
        assert project.resolve() == (root / label / "pack.vcloth").resolve()
        original = project.read_bytes()
        report = call("check_project", project=project)
        missing = None
        if label == "valid":
            assert report["valid"], report
            missing = project.parent / json.loads(original)["items"][0]["textures"][0]
            assert missing.resolve().is_relative_to(project.parent.resolve())
            missing.unlink()
            call("check_project", project=project, reject=ytd)
        else:
            assert not report["valid"] and report["errors"], report
        call("build_project", project=project, name="blocked", output=root, reject=True)
        assert not (root / "blocked").exists()
        if missing:
            missing.write_bytes(texture)
            call("build_project", project=project, name="good", output=root)
            assert (root / "good/fxmanifest.lua").is_file()
        assert project.read_bytes() == original
        assert (source / ydd).read_bytes() == drawable and (source / ytd).read_bytes() == dictionary
    print("Unsupported input, damaged ZIP, swapped and truncated assets, valid build and missing YTD passed")
    if large:
        check_streams(call, root, source, source / ytd)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("--large", action="store_true")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as temp:
        run(args.exe.resolve(strict=True), Path(temp), args.large)
