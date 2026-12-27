"""Verify paired unpacked resources import into a self-contained project."""
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from file_snapshot import snapshot
from mcp_driver import mcp_client

exe, source = map(Path, sys.argv[1:3])

call = mcp_client(exe.resolve(), timeout=90)


def assert_pair(folder, name):
    for edition in ("Legacy", "Enhanced"):
        resource = folder / edition / name
        assert (resource / "fxmanifest.lua").is_file(), resource
        assert list(resource.rglob("*.ydd")), resource
        assert list(resource.rglob("*.ytd")), resource


with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    inputs = root / "inputs"
    assets = inputs / "assets"
    assets.mkdir(parents=True)
    for pattern in ("*jbib_000_u.ydd", "*jbib_diff_000_a_uni.ytd"):
        original = next(source.glob(pattern))
        shutil.copyfile(original, assets / original.name)
    seed = root / "seed"
    call("import_project", source=str(assets), destination=str(seed), gender="female", addon=True)
    project = seed / "pack.vcloth"
    data = json.loads(project.read_bytes())
    enhanced = inputs / "enhanced"
    enhanced.mkdir()
    # Copies stand in for Enhanced assets; this checks pairing and ownership, not rendering.
    for row in data["items"]:
        for asset in [row["model"], *row["textures"]]:
            path = project.parent / asset
            shutil.copyfile(path, enhanced / path.name)
    before = snapshot(inputs)
    bundle = inputs / "bundle"
    call("build_project", project=str(project), enhanced_folder=str(enhanced),
         output=str(bundle), name="pair")
    bundle = bundle / "pair"
    assert_pair(bundle, "pair")
    bundle_before = snapshot(bundle)
    destination = root / "imported"
    report = call("import_project", source=str(bundle), destination=str(destination),
                  gender="female", addon=True)
    assert report["count"] == 1, report
    imported = Path(report["project"])
    data = json.loads(imported.read_bytes())
    assert len(data["items"]) == 1 and not data.get("link_assets"), data
    managed_enhanced = Path(report["enhanced_folder"]).resolve()
    assert managed_enhanced.is_relative_to(destination.resolve()) and managed_enhanced.is_dir()
    for row in data["items"]:
        for asset in [row["model"], *row["textures"]]:
            path = (imported.parent / asset).resolve()
            assert path.is_relative_to(destination.resolve()) and path.is_file(), path
    if "--desktop" in sys.argv:
        subprocess.run([sys.executable, str(Path(__file__).with_name("test_windows_dialog.py")), str(exe),
                        "--paired-reopen", str(imported)],check=True,timeout=70)
        subprocess.run([sys.executable, str(Path(__file__).with_name("test_windows_dialog.py")), str(exe),
                        "--multi-folder", str(bundle), "--pair"],check=True,timeout=70)
    assert snapshot(bundle) == bundle_before
    assert {k: v for k, v in snapshot(inputs).items() if not k.startswith("bundle/")
            and not k.startswith("bundle\\")} == before
    shutil.move(str(inputs), str(root / "unavailable"))
    rebuilt = root / "rebuilt"
    call("build_project", project=str(imported), enhanced_folder=str(managed_enhanced),
         output=str(rebuilt), name="roundtrip")
    assert_pair(rebuilt / "roundtrip", "roundtrip")
    revision=root/"revision"
    call("edit_project", project=str(imported),destination=str(revision),item=0,tags=["paired"])
    assert snapshot(revision/"Enhanced")==snapshot(managed_enhanced)
    history = root / "history"
    enhanced_before = snapshot(managed_enhanced)
    published = call("publish_project_revision", project=str(imported), root=str(history), expected=0)
    assert published["revision"] == 1, published
    published = call("publish_project_revision", project=str(revision / "pack.vcloth"),
                     root=str(history), expected=1)
    assert published["revision"] == 2, published
    call("publish_project_revision", reject="History advanced to 2", project=str(imported),
         root=str(history), expected=1)
    listed = call("list_project_revisions", root=str(history))
    assert listed["revisions"] == [1, 2] and listed["latest"] == 2, listed
    destination.rename(root/"original-offline")
    revision.rename(root / "edited-offline")
    for requested, label in ((1, "first"), (None, "latest")):
        checkout = root / ("checkout-" + label)
        arguments = dict(root=str(history), destination=str(checkout))
        if requested is not None:
            arguments["revision"] = requested
        checked = call("checkout_project_revision", **arguments)
        assert checked["revision"] == (requested or 2), checked
        checked_project = Path(checked["project"])
        assert checked_project.resolve() == (checkout / "pack.vcloth").resolve(), checked
        assert snapshot(checkout / "Enhanced") == enhanced_before
        checked_data = json.loads(checked_project.read_bytes())
        assert checked_data["items"][0].get("tags", []) == ([] if requested == 1 else ["paired"])
        call("build_project", project=str(checked_project), enhanced_folder=str(checkout / "Enhanced"),
             output=str(rebuilt), name="history-" + label)
        assert_pair(rebuilt / ("history-" + label), "history-" + label)
    revision = root / "edited-offline"
    call("build_project",project=str(revision/"pack.vcloth"), enhanced_folder=str(revision/"Enhanced"),
         output=str(rebuilt), name="edited")
    assert_pair(rebuilt/"edited","edited")
    print("Edited MCP revision rebuilt both editions without the original project")
    broken = root / "broken"
    shutil.copytree(root / "unavailable" / "bundle" / "pair", broken)
    next((broken / "Enhanced").rglob("*.ytd")).unlink()
    rejected = root / "rejected"
    call("import_project", reject="Missing Enhanced counterpart", source=str(broken), destination=str(rejected),
         gender="female", addon=True)
    assert not rejected.exists(), rejected
    print("Paired folder import, managed assets, independent rebuild and missing counterpart rejection passed")
