"""Verify image replacement through the packaged MCP project revision workflow."""
import json, os, shutil, subprocess, sys, tempfile
from pathlib import Path
from PIL import Image

def call(tool, reject=False, **args):
    request = dict(jsonrpc="2.0", id=1, method="tools/call", params=dict(name=tool, arguments=args))
    response = subprocess.check_output([sys.argv[1], "--mcp"], input=(json.dumps(request)+"\n").encode(),timeout=60)
    result=json.loads(response)["result"]
    assert bool(result.get("isError")) == reject, result

with tempfile.TemporaryDirectory() as folder:
    root=Path(folder)
    sample=Path(os.environ["VCLOTH_SAMPLE"])
    source=root/"source"
    source.mkdir()
    for pattern in ["*jbib_000_u.ydd","*jbib_diff_000_a_uni.ytd","*jbib_diff_000_b_uni.ytd"]:
        shutil.copy(next(sample.glob(pattern)),source)
    original=root/"original"
    call("import_project",source=str(source),destination=str(original),gender="female",addon=True)
    project=original/"pack.vcloth"
    row=json.loads(project.read_bytes())["items"][0]
    assert len(row["textures"])==2
    before=[(original/p).read_bytes() for p in row["textures"]]
    for ext in ["png","jpg","dds"]:
        path=root/("blue."+ext)
        Image.new("RGB" if ext=="jpg" else "RGBA",(1024,1024),(10,30,240)).save(path)
        asset=path.read_bytes()
        dest=root/ext
        change=dict(index=0,path=str(path))
        if ext=="dds":
            change["entry"]=0
        call("edit_project",project=str(project),item=0,destination=str(dest),replace_texture=change)
        revised=json.loads((dest/"pack.vcloth").read_bytes())["items"][0]
        assert len(revised["textures"])==2 and path.read_bytes()==asset
        files=[(dest/p).read_bytes() for p in revised["textures"]]
        assert files[0]!=before[0] and files[1]==before[1]
        assert [k for k in set(row)|set(revised) if k not in ("textures","model") and row.get(k)!=revised.get(k)]==[]
        path.unlink()
        call("build_project",project=str(dest/"pack.vcloth"),output=str(root),name="built_"+ext)
        assert any(p.read_bytes()==files[0] for p in (root/("built_"+ext)).rglob("*.ytd"))
    bad=root/"wrong.png"
    Image.new("RGBA",(16,16)).save(bad)
    for i,change in enumerate([dict(index=0,path=str(bad)),dict(index=0,path=str(bad),entry=200)]):
        dest=root/("reject"+str(i))
        call("edit_project",True,project=str(project),item=0,destination=str(dest),replace_texture=change)
        assert not dest.exists()
    assert before==[(original/p).read_bytes() for p in row["textures"]]
    print("MCP PNG, JPEG, DDS slot replacement, offline build, neighbor and source preservation passed")
