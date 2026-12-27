"""Check a real Durty v5 folder with at least three unlocked garments."""
import json,subprocess,sys,tempfile,zipfile
from pathlib import Path

exe,folder=map(Path,sys.argv[1:3])
backup=folder/"lastautobackup.dctproj"
def call(name,fail=False,**args):
    message=dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name=name,arguments=args))
    reply=json.loads(subprocess.check_output([exe,"--mcp"],input=json.dumps(message).encode()+bytes([10]),timeout=90))["result"]
    assert bool(reply.get("isError"))==fail, str(reply)[:450]
    if not fail:
        return json.loads(reply["content"][0]["text"])

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    expected=call("inspect_durty_project",source=str(backup))["garments"]
    assert call("inspect_durty_project",source=str(folder))["garments"]==expected
    managed=root/"managed"
    call("import_durty_project",source=str(folder),items=[0,2],destination=str(managed),reject_changed=True)
    merged=root/"merged"
    call("merge_projects",project=str(managed/"pack.vcloth"),other=str(folder),durty_items=[1],destination=str(merged))
    rows=json.loads((merged/"pack.vcloth").read_bytes())["items"]
    assert len(rows)==3
    for row in rows:
        for path in [row["model"],*row["textures"]]:
            assert (merged/path).is_file()
    for order in (0,1):
        path=root/f"primary{order}.dctpackage"
        files=[("actual.dctproj",backup.read_bytes()),("clothproject/save/lastautobackup.dctproj",b"damaged backup")]
        with zipfile.ZipFile(path,"w") as archive:
            for name,data in (files if order else reversed(files)):
                archive.writestr(name,data)
        assert call("inspect_durty_project",source=str(path))["garments"]==expected
    for leaf in ("lastautobackup.dctproj","another.dctproj"):
        path=root/(leaf+".zip")
        with zipfile.ZipFile(path,"w") as archive:
            for prefix in ("a/","b/"):
                archive.write(backup,prefix+leaf)
        call("inspect_durty_project",True,source=str(path))
    print(f"Inspected {expected} garments, selected and merged three. Archive priority and ambiguity checks passed.")
