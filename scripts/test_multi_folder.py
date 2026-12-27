"""Verify unpacked sibling resources retain collections and registered alternates."""
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

from mcp_driver import mcp_client

exe, source = map(Path, sys.argv[1:3])

call = mcp_client(exe.resolve(), timeout=90)


def selections(resource):
    result = {}
    for path in resource.rglob("first_person_alternates*.meta"):
        for row in ET.parse(path).findall("./alternates/Item"):
            result.setdefault(row.findtext("assetName"), []).append(row.find("alternate").get("value"))
    return result


with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    assets = root / "assets"
    assets.mkdir()
    model = next(source.glob("*jbib_000_u.ydd"))
    texture = next(source.glob("*jbib_diff_000_a_uni.ytd"))
    shutil.copyfile(model, assets / "jbib_000_u.ydd")
    shutil.copyfile(texture, assets / "jbib_diff_000_a_uni.ytd")
    seed = root / "seed"
    call("import_project", source=str(assets), destination=str(seed), gender="female", addon=True)
    bundle = root / "bundle"
    expected_names = set()
    expected_selections = {}
    for label, choice in (("alpha", 0), ("beta", 1)):
        revision = root / label
        call("edit_project", project=str(seed / "pack.vcloth"), destination=str(revision),
             item=0, attach_alternate=str(model), first_person_alt=choice)
        call("build_project", project=str(revision / "pack.vcloth"), output=str(bundle),
             name=label, collection_name=f"multi_{label}", female_collection_name=f"multi_{label}")
        resource = bundle / label
        assert (resource / "fxmanifest.lua").is_file()
        names = {p.name for p in resource.rglob("*.ymt")}
        assert len(names) == 1 and not expected_names.intersection(names), names
        expected_names.update(names)
        expected_selections.update(selections(resource))
    assert list(expected_selections.values()) == [["1"]], expected_selections
    # A third drawable outside either manifest's root must also survive.
    loose = bundle / "loose"
    loose.mkdir()
    shutil.copyfile(model, loose / "jbib_007_u.ydd")
    shutil.copyfile(texture, loose / "jbib_diff_007_a_uni.ytd")
    destination = root / "imported"
    report = call("import_project", source=str(bundle), destination=str(destination), gender="female", addon=True)
    assert report["count"] == 3, report
    project = Path(report["project"])
    data = json.loads(project.read_bytes())
    assert not data.get("link_assets"), data
    assert len(data["items"]) == 3, data
    for row in data["items"]:
        for asset in [row["model"], *row["textures"], *row.get("alternates", [])]:
            path = (project.parent / asset).resolve()
            assert path.is_relative_to(destination.resolve()) and path.is_file(), path
    rows = {row["collection"]: row for row in data["items"] if row.get("collection")}
    for label, choice in (("alpha", 0), ("beta", 1)):
        row = rows[f"multi_{label}"]
        assert row["first_person_alt"] == choice, row
        assert len(row["alternates"]) == 1, row
    call("build_project", project=str(project), output=str(root), name="roundtrip")
    resource = root / "roundtrip"
    assert expected_names.issubset({p.name for p in resource.rglob("*.ymt")})
    assert selections(resource) == expected_selections, selections(resource)
    if "--desktop" in sys.argv:
        subprocess.run([sys.executable, str(Path(__file__).with_name("test_windows_dialog.py")),
                        str(exe), "--multi-folder", str(bundle)], check=True, timeout=60)
    print("Multi-resource folder import, loose assets, managed paths, collections and exact alternate roundtrip passed")
