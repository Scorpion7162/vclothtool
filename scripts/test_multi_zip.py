"""Verify multiple real FiveM resources survive ZIP import and project merge."""
import json
from pathlib import Path
import shutil
import struct
import zlib
import subprocess
import sys
import tempfile
import zipfile

from mcp_driver import mcp_client

exe, source = map(Path, sys.argv[1:3])

call = mcp_client(exe.resolve(), timeout=90)


def managed(project, destination, count):
    data = json.loads(project.read_bytes())
    assert not data.get("link_assets"), data
    assert len(data["items"]) == count, data
    for row in data["items"]:
        for asset in [row["model"], *row["textures"]]:
            path = (project.parent / asset).resolve()
            assert path.is_relative_to(destination.resolve()), path
            assert path.is_file(), path
    return data


def collections(resource):
    names = {path.name for path in resource.rglob("*.ymt")}
    return names


with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    assets = root / "assets"
    assets.mkdir()
    for pattern in ("*jbib_000_u.ydd", "*jbib_diff_000_a_uni.ytd"):
        shutil.copy(next(source.glob(pattern)), assets)
    seed = root / "seed"
    call("import_project", source=str(assets), destination=str(seed),
         gender="female", addon=True)
    expected = set()
    zipped = root / "bundle.zip"
    with zipfile.ZipFile(zipped, "w", zipfile.ZIP_DEFLATED) as archive:
        for label in ("alpha", "beta"):
            output = root / "builds"
            call("build_project", project=str(seed / "pack.vcloth"),
                 output=str(output), name=label, collection_name=f"multi_{label}",
                 female_collection_name=f"multi_{label}")
            resource = output / label
            assert (resource / "fxmanifest.lua").is_file(), resource
            names = {path.name for path in resource.rglob("*.ymt")}
            assert len(names) == 1, names
            assert not expected.intersection(names), names
            expected.update(names)
            for path in resource.rglob("*"):
                if path.is_file():
                    archive.write(path, f"bundle/{label}/{path.relative_to(resource).as_posix()}")
    destination = root / "imported"
    report = call("import_project_zip", source=str(zipped), destination=str(destination))
    assert report["count"] == 2, report
    project = Path(report["project"])
    managed(project, destination, 2)
    call("build_project", project=str(project), output=str(root), name="roundtrip")
    assert collections(root / "roundtrip") == expected

    merged = root / "merged"
    call("merge_projects", project=str(seed / "pack.vcloth"), other=str(zipped),
         destination=str(merged))
    merged_project, = merged.glob("*.vcloth")
    managed(merged_project, merged, 3)
    call("build_project", project=str(merged_project), output=str(root), name="mergedout")
    merged_names = {path.name for path in (root / "mergedout").rglob("*.ymt")}
    assert expected.issubset(merged_names), merged_names
    if "--desktop" in sys.argv:
        subprocess.run([sys.executable, str(Path(__file__).with_name("test_windows_dialog.py")),
                        str(exe), "--loose-zip", str(zipped), "--bundle"], check=True, timeout=60)
    print("Multi-resource ZIP import, managed assets, collection roundtrip and merge passed")
    from PIL import Image
    png = root / "emblem.png"
    Image.new("RGBA", (32,32), (35,90,180,190)).save(png)
    ink = root / "ink"
    call("edit_tattoo", destination=str(ink), name="emblem", png=str(png),
         configs_only=True, cost=731, labels={"en":"Blue emblem"})
    call("build_project", project=str(ink), output=str(output), name="zart",
         tattoo_outputs=["esx"], tattoos_dump=True)
    template = root / "template.ytd"
    raw = bytearray(1024)
    for at, pointer in [(48, 0x50000040), (64, 0x50000050), (120, 0x500000f0), (192, 0x60000000)]:
        struct.pack_into("<I", raw, at, pointer)
    for at, value in [(56, 1), (160, 4), (162, 4), (166, 16), (168, 21), (173, 1)]:
        raw[at] = value
    raw[240:244] = b"mark"
    template.write_bytes(bytes.fromhex("525343370d00000000000008000000d8") + zlib.compress(raw)[2:-4])
    wave_png = root / "wave.png"
    Image.new("RGBA", (4, 4), (35, 90, 180, 190)).save(wave_png)
    call("edit_tattoo", destination=str(root / "wave"), name="wave", png=str(wave_png),
         template=str(template), collection="waves", female=True, shop=True, cost=125)
    call("build_project", project=str(root / "wave"), output=str(output), name="wave",
         tattoo_outputs=["illenium"])
    mixed = shutil.make_archive(str(root/"mixed"), "zip", output)
    for label,method,path,kwargs in [
        ("mixedzip","import_project_zip",mixed,{}),
        ("mixedfolder","import_project",output,dict(gender="female",addon=True)),
    ]:
        result=call(method,source=str(path),destination=str(root/label),**kwargs)
        project=Path(result["project"])
        data=managed(project,root/label,2)
        assert len(data["tattoos"]) == 2, (label, data)
        rebuilt=root/(label+"out")
        call("build_project",project=str(project),output=str(root),name=rebuilt.name)
        assert collections(rebuilt)==expected
        references = {}
        for resource, filenames in [
            ("zart", ["esx-tattooshop.lua.txt"]),
            ("wave", ["illenium-tattoos.lua.txt", "shop_tattoo.meta"]),
        ]:
            for filename in filenames:
                references[filename] = (output/resource/filename).read_bytes()
        def check_files(folder):
            entries = json.loads(next(folder.rglob("vcloth-tattoo-configs.json")).read_bytes())
            assert {row["preset"]:row["formats"] for row in entries} == {"wave":["illenium"],"emblem":["esx"]}, entries
            original = (output/"zart"/"tattoos_dump.json").read_bytes()
            assert original in [file.read_bytes() for file in folder.rglob("tattoos_dump_*.json")]
            for filename, content in references.items():
                files = list(folder.rglob(filename))
                assert len(files) == 1, (label, filename, files)
                assert files[0].read_bytes() == content, (label, filename)
        check_files(rebuilt)
        recovered = root/(label+"reimport")
        result = call("import_project", source=str(rebuilt), destination=str(recovered),
                      gender="female", addon=True)
        managed(Path(result["project"]), recovered, 2)
        second = root/(label+"second")
        call("build_project", project=result["project"], output=str(root), name=second.name)
        assert collections(second) == expected
        check_files(second)
        print(label, "preserved sibling ESX config and native illenium tattoo through two builds")
        if "--desktop" in sys.argv:
            options=["--loose-zip",str(path),"--bundle"] if label=="mixedzip" else ["--multi-folder",str(path)]
            subprocess.run([sys.executable,str(Path(__file__).with_name("test_windows_dialog.py")),
                            str(exe),*options,"--mixed-settings"],check=True,timeout=60)

    for src, dest in [("wave","native"),("zart","config")]:
        call("import_project", source=str(output/src), destination=str(root/dest), gender="female", addon=True)
    for base, other in [("native","config"),("config","native")]:
        destination=root/("merged"+base)
        call("merge_projects", project=str(root/base), other=str(root/other), destination=str(destination))
        call("build_project", project=str(destination), output=str(root), name="check"+base)
        check_files(root/("check"+base))
    print("Direct tattoo project merges preserved both format selections in either order")
