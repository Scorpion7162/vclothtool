"""Import loose grzy image variations and build from the managed copy alone."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from PIL import Image

exe = Path(sys.argv[1]).resolve()
sample = Path(os.environ["VCLOTH_SAMPLE"])

def call(tool, **args):
    req = dict(jsonrpc="2.0", id=1, method="tools/call", params=dict(name=tool,arguments=args))
    out = json.loads(subprocess.check_output([str(exe),"--mcp"], input=(json.dumps(req)+"\n").encode(),timeout=90))
    assert "error" not in out, out
    result = out["result"]
    assert not result.get("isError"),result
    return json.loads(result["content"][0]["text"])

with tempfile.TemporaryDirectory() as td:
    root = Path(td)
    source = root/"original"
    assets = source/"project_assets"
    assets.mkdir(parents=True)
    shutil.copyfile(next(sample.glob("*jbib_000_u.ydd")),assets/"model.ydd")
    textures = []
    for i,ext in enumerate(["png","jpg","dds"]):
        name = f"shirt{i}.{ext}"
        Image.new("RGB",(128,128),[(255,0,0),(0,255,0),(0,0,255)][i]).save(assets/name)
        textures.append(dict(FilePath=name,TxtNumber=i,DisplayName=f"Style {i}",
                        IsOptimizedDuringBuild=True,OptimizeDetails=dict(Width=64,Height=64,
                        Compression="D3DFMT_DXT5",MipMapCount=2)))
    row = dict(TypeName="jbib",SexName="female",Number=0,FilePath="model.ydd",Textures=textures[::-1])
    (source/"autosave.json").write_text(json.dumps(dict(ProjectName="Image test",
                        Addons=[dict(Name="Collection",Drawables=[row])])))
    managed = root/"managed"
    call("import_grzy_project",source=str(source),destination=str(managed))
    source.rename(root/"offline")
    project = managed/"pack.vcloth"
    item = json.loads(project.read_bytes())["items"][0]
    assert all(name.endswith(".ytd") for name in item["textures"])
    call("build_project",project=str(project),output=str(root),name="imagepack")
    outputs = sorted((root/"imagepack").rglob("*.ytd"))
    assert len(outputs)==3,outputs
    assert len(item["build_ytd_encoding"])==3
    assert all(f.read_bytes().startswith(b"RSC7") for f in outputs)

    # Read the actual exported dictionary entries after resource import.
    reopened = root/"reopened"
    call("import_project",source=str(root/"imagepack"),destination=str(reopened),
         gender="female",addon=True)
    exported = root/"dds"
    call("export_textures",project=str(reopened/"pack.vcloth"),destination=str(exported),
         items=[0],format="dds")
    entries = [json.loads(line) for line in (exported/"textures.jsonl").read_text().splitlines()]
    entries = sorted((e for e in entries if e["kind"]=="variation"), key=lambda e:e["position"])
    assert len(entries)==3, entries
    for channel, entry in enumerate(entries):
        path = exported/entry["file"]
        raw = path.read_bytes()
        assert raw[84:88]==b"DXT5" and int.from_bytes(raw[28:32],"little")==3,raw[:100]
        with Image.open(path) as img:
            assert img.size==(64,64),img.size
            color = img.convert("RGB").getpixel((12,12))
            assert color[channel]>240 and sum(color)-color[channel]<15,color
    print("PNG, JPEG and DDS retained order, color, DXT5, 64x64 dimensions and three mip levels")

    # Existing dictionaries supply the template even when sorted after an image.
    (root/"offline").rename(source)
    shutil.copyfile(managed/item["textures"][0],assets/"base.ytd")
    row["Textures"] = [dict(FilePath="base.ytd",TxtNumber=1),dict(textures[1],TxtNumber=0)]
    (source/"autosave.json").write_text(json.dumps(dict(Addons=[dict(Name="Mixed",Drawables=[row])])))
    call("import_grzy_project",source=str(source),destination=str(root/"mixed"))
    mixed = root/"mixed/pack.vcloth"
    data = json.loads(mixed.read_bytes())["items"][0]
    assert (mixed.parent/data["textures"][1]).read_bytes()==(assets/"base.ytd").read_bytes()
    assert set(data["build_ytd_encoding"])=={"0"}
    call("build_project",project=str(mixed),output=str(root),name="mixedpack")
    assert len(list((root/"mixedpack").rglob("*.ytd")))==2
    print("Mixed YTD and JPEG built with original dictionary intact")
