"""Real-asset packaged MCP selection regression (does not build the application).

Run: py scripts/test_dct_selection.py path/to/vcloth.exe path/to/SynergyLatest.dctproj
Requires msgpack/lz4 installed or available in target/dctinspect.
"""
import argparse
import shutil
import json
from pathlib import Path
import sys
import tempfile

from file_snapshot import digest
from mcp_driver import mcp_client

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "target/dctinspect"))
import msgpack
import lz4.block

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("exe", type=Path)
parser.add_argument("source", type=Path)
parser.add_argument("--root", type=Path, default=Path("D:/clothproject_synergylatest/data"))
args = parser.parse_args()
assert args.exe.is_file() and args.source.is_file() and args.root.is_dir()
encoded = msgpack.unpackb(args.source.read_bytes(), strict_map_key=False)
sizes = msgpack.Unpacker()
sizes.feed(encoded[0].data)
save = msgpack.unpackb(b"".join(lz4.block.decompress(block, size)
                              for block, size in zip(encoded[1:], sizes)), strict_map_key=False)
rows = save["ClothData"]

call = mcp_client(args.exe.resolve(), timeout=180)


def check_assets(folder, item, source_root, row):
    textures = sorted(row["Textures"], key=lambda texture: texture["Position"])
    originals = [row["MainPath"], *(t["FilePath"] for t in textures)]
    for current, original in zip([item["model"], *item["textures"]], originals, strict=True):
        managed = (folder / current).resolve(strict=True)
        assert managed.is_relative_to(folder.resolve()), managed
        assert digest(managed) == digest(source_root / original), original


page = []
for offset in range(0, len(rows), 100):
    report = call("inspect_durty_project", source=str(args.source), offset=offset, limit=100)
    if offset == 0:
        assert report["source_checks"] == [
            dict(id=key, enabled=rule["Enabled"], type=rule["Type"], threshold=rule["Threshold"])
            for key, rule in sorted(save["InformationControlSettings"].items())
        ]
    part = report["garments_page"]
    assert len(part) == min(100, len(rows) - offset), (offset, len(part))
    for expected, entry in enumerate(part, offset):
        assert entry["index"] == expected, entry
        assert all(key in entry for key in ("locked", "dummy", "position", "slot", "gender")), entry
        assert entry["position"] == rows[expected]["Position"], entry
    page.extend(part)
assert call("inspect_durty_project", source=str(args.source), offset=len(rows), limit=10)["garments_page"] == []
candidates = [entry["index"] for entry in page
              if not entry["locked"] and not entry["dummy"]
              and (args.root / rows[entry["index"]]["MainPath"]).is_file()]
assert len(candidates) >= 3, "Need three unlocked garments with real models"
selected = [candidates[0], candidates[len(candidates) // 2], candidates[-1]]
with tempfile.TemporaryDirectory(prefix="vcloth-selection-") as temporary:
    base = Path(temporary)
    destination = base / "selected"
    result = call("import_durty_project", source=str(args.source), root=str(args.root),
                  destination=str(destination), items=list(reversed(selected)))
    assert result["count"] == len(selected), result
    project = json.loads((destination / "pack.vcloth").read_text(encoding="utf-8"))
    assert len(project["items"]) == len(selected)
    for item, index in zip(project["items"], selected):
        assert item["index"] == page[index]["position"], (item, page[index])
        assert item["slot"] == page[index]["slot"] and item["gender"] == page[index]["gender"]
        check_assets(destination, item, args.root, rows[index])
    # Only the selected garment exists in this folder.
    subset = base / "assets"
    subset.mkdir()
    index = candidates[1]
    row = rows[index]
    names = [row.get(key) for key in ("MainPath", "MeshPhysicsFilePath",
             "FirstPersonModelFilePath", "AlternationModelFilePathTwo", "AlternationModelFilePathThree")]
    names.extend(t["FilePath"] for t in row["Textures"])
    for name in filter(None, names):
        shutil.copyfile(args.root / name, subset / name)
    merged = base / "merged"
    result = call("merge_projects", project=str(destination / "pack.vcloth"),
                  other=str(args.source), root=str(subset), durty_items=[index],
                  destination=str(merged))
    assert result["count"] == 4
    merged_items = json.loads((merged / "pack.vcloth").read_bytes())["items"]
    for item, original_index in zip(merged_items[:-1], selected, strict=True):
        check_assets(merged, item, args.root, rows[original_index])
    check_assets(merged, merged_items[-1], subset, row)
    print("Verified source checks and", sum(len(i["textures"]) for i in merged_items),
          "ordered managed textures across four merged garments")
    for number, (invalid, reason) in enumerate((
        ([selected[0], selected[0]], "Repeated garment index"),
        ([len(rows)], "Durty selection index out of range"),
        ([-1], "invalid value: integer `-1`, expected usize"),
    )):
        rejected = base / f"rejected-{number}"
        call("import_durty_project", reject=reason, source=str(args.source), root=str(args.root),
             destination=str(rejected), items=invalid)
        assert not rejected.exists(), rejected
print(f"Verified pagination of {len(rows)} garments, three selected real models in source order, and atomic rejection")
