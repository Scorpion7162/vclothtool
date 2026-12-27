"""Preserve first-person settings when a real resource has missing drawables."""
import json
from pathlib import Path
import shutil
import sys
import tempfile
import xml.etree.ElementTree as ET

from mcp_driver import mcp_client

exe, source = map(Path, sys.argv[1:])

call = mcp_client(exe.resolve(), timeout=90)

with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    subset = root / "subset"
    names = {"mp_m_freemode_01_mp_m_mega^" + name for name in
             ("task_013_u.ydd", "task_013_u_1.ydd", "task_diff_013_a_uni.ytd")}
    assets = [path for path in source.rglob("*") if path.is_file() and path.name in names]
    assert len(assets) == 3 and {path.name for path in assets} == names, assets
    for path in [source / "fxmanifest.lua", source / "first_person_alternates.meta", *assets]:
        target = subset / path.relative_to(source)
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(path, target)
    assert not list(subset.rglob("*task_030*"))
    report = call("import_project", source=str(subset), destination=str(root / "managed"),
                  gender="male", addon=True)
    print(json.dumps(report, indent=2), flush=True)
    assert report["count"] == 1, report
    project = root / "managed/pack.vcloth"
    item, = json.loads(project.read_bytes())["items"]
    assert item.get("first_person_alt") == 1, item
    warnings = report.get("warnings", [])
    grouped = [warning for warning in warnings if "first-person" in str(warning).lower()]
    assert len(grouped) == 1 and "030" in str(grouped[0]), warnings
    call("build_project", project=str(project), output=str(root / "build"), name="partialfps")
    metadata, = (root / "build").rglob("first_person_alternates*.meta")
    entry, = ET.parse(metadata).findall("./alternates/Item")
    asset = entry.findtext("assetName")
    assert asset.lower().endswith("/task_000_u"), asset
    exported, = (root / "build").rglob(asset.replace("/", "^") + "_1.ydd")
    original, = [p for p in assets if p.name.endswith("_1.ydd")]
    assert exported.read_bytes() == original.read_bytes()
    assert entry.find("alternate").get("value") == "1"
    print("Verified partial first-person recovery, grouped missing-030 warning and reassigned XML")
