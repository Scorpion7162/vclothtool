"""Recover two dated native saves with their original sibling data folder."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile

exe = Path(sys.argv[1]).resolve()
folder = Path(__file__).resolve().parents[1] / "target/durty-native-export/clothproject_jj"


def call(tool, **arguments):
    request = dict(jsonrpc="2.0", id=1, method="tools/call", params=dict(name=tool, arguments=arguments))
    response = json.loads(subprocess.check_output(
        [str(exe), "--mcp"], input=(json.dumps(request)+"\n").encode(), timeout=60))
    result = response["result"]
    assert not result.get("isError"), result
    return json.loads(result["content"][0]["text"])


def snapshot():
    return {p: hashlib.sha256(p.read_bytes()).digest() for p in folder.rglob("*") if p.is_file()}


original = snapshot()
paths = [Path(row["path"]) for row in call("list_durty_backups", source=str(folder))["backups"]]
assert paths == sorted((folder/"backups").glob("backup_*.dctproj"), reverse=True)
assert len(paths) >= 2
with tempfile.TemporaryDirectory() as work:
    versions = []
    for index, source in enumerate([folder, *paths]):
        destination = Path(work)/str(index)
        call("import_durty_project", source=str(source), destination=str(destination))
        project = json.loads((destination/"pack.vcloth").read_bytes())
        assets = sorted(hashlib.sha256(p.read_bytes()).hexdigest() for p in destination.rglob("*")
                        if p.suffix.lower() in (".ydd", ".ytd", ".png"))
        assert assets and project["items"]
        versions.append((assets, len(project["items"]), len(project.get("tattoos", []))))
        print(source.name, len(assets), "managed assets")
    assert versions[0] == versions[1]
    assert versions[1] != versions[2]
    for label, extra, expected in [
        ("dated", {}, 1),
        ("auto", {"lastautobackup.dctproj":paths[1]}, 2),
        ("primary", {"main.dctproj":paths[0], "lastautobackup.dctproj":paths[1]}, 1),
    ]:
        archive=Path(work)/(label+".zip")
        with zipfile.ZipFile(archive,"w") as z:
            for path in [*paths, *(folder/"data").rglob("*")]:
                if path.is_file():
                    z.write(path,"pack/"+path.relative_to(folder).as_posix())
            for name,path in extra.items():
                z.write(path,"pack/"+name)
        for tool in ("import_durty_project","import_project_zip"):
            dest=Path(work)/(label+tool)
            response=call(tool,source=str(archive),destination=str(dest))
            manifest=Path(response["project"])
            imported=json.loads(manifest.read_bytes())
            assets=sorted(hashlib.sha256(p.read_bytes()).hexdigest() for p in dest.rglob("*")
                          if p.suffix.lower() in (".ydd",".ytd",".png"))
            assert (assets,len(imported["items"]),len(imported.get("tattoos",[])))==versions[expected],(label,tool)
            call("build_project",project=str(manifest),output=work,name=label+tool.lower()+"_out")
        if label=="dated" and "--desktop" in sys.argv:
            subprocess.run([sys.executable,Path(__file__).with_name("test_windows_dialog.py"),exe,
                            "--durty-zip",archive],check=True,timeout=90)
        print(label,"ZIP imports and FiveM builds passed")
assert snapshot() == original
print("Newest fallback, historical imports and unchanged source hashes passed")
