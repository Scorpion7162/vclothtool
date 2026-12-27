"""Create a temporary one-row ZIP from a real v5 save with its linked data."""
import json, sys, subprocess, tempfile, zipfile
from pathlib import Path
import msgpack, lz4.block

exe,save,assets=map(Path,sys.argv[1:4])
data=msgpack.unpackb(save.read_bytes(),strict_map_key=False)
sizes=msgpack.Unpacker()
sizes.feed(data[0].data)
project=msgpack.unpackb(b"".join(lz4.block.decompress(b,n) for b,n in zip(data[1:],sizes)),strict_map_key=False)
row=project["ClothData"][0]
project["ClothData"]=[row]
# This fixture copies only the selected garment and its textures.
project["DecorationData"]=[]
project["FacialoverlayData"]=[]
raw=msgpack.packb(project)
payload=msgpack.packb([msgpack.ExtType(98,msgpack.packb(len(raw))),lz4.block.compress(raw,store_size=False)])

def call(name,**args):
    req=dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name=name,arguments=args))
    res=json.loads(subprocess.check_output([exe,"--mcp"],input=json.dumps(req).encode()+bytes([10])))["result"]
    assert not res.get("isError"),str(res)[:300]
    return json.loads(res["content"][0]["text"])

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    path=root/"durty.zip"
    with zipfile.ZipFile(path,"w") as z:
        z.writestr("pack/lastautobackup.dctproj",b"invalid")
        z.writestr("pack/project.dctproj",payload)
        for leaf in [row["MainPath"],*[t["FilePath"] for t in row["Textures"]]]:
            z.write(assets/leaf,"pack/data/"+leaf)
    dest=root/"wardrobe"
    result=call("import_project_zip",source=str(path),destination=str(dest))
    project=Path(result["project"])
    item,=json.loads(project.read_bytes())["items"]
    assert item["durty_origin"]
    assert (dest/item["model"]).read_bytes()==(assets/row["MainPath"]).read_bytes()
    assert len(item["textures"])==len(row["Textures"])
    for current,original in zip(item["textures"],sorted(row["Textures"],key=lambda t:t["Position"])):
        assert (dest/current).read_bytes()==(assets/original["FilePath"]).read_bytes()
    merged=root/"merged"
    call("merge_projects",project=str(project),other=str(path),destination=str(merged))
    assert len(json.loads((merged/"pack.vcloth").read_bytes())["items"])==2
    if "--desktop" in sys.argv:
        subprocess.run([sys.executable,Path(__file__).with_name("test_windows_dialog.py"),exe,"--durty-zip",path],check=True)
    print("Durty ZIP import and merge passed with",len(item["textures"]),"ordered textures")
