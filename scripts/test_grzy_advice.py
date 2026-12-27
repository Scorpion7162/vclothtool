"""Exercise per-garment advice on the same YTD and preserve errors."""
import json, os, shutil, subprocess, sys, tempfile
from pathlib import Path
from PIL import Image

def call(tool, **args):
    req = dict(jsonrpc="2.0", id=1, method="tools/call", params=dict(name=tool, arguments=args))
    result = json.loads(subprocess.check_output([sys.argv[1], "--mcp"], input=(json.dumps(req)+"\n").encode()))["result"]
    assert not result.get("isError"), str(result)[:500]
    return json.loads(result["content"][0]["text"])

with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    png = root/"art"
    png.mkdir()
    image = Image.new("RGBA", (2048, 128), (55, 111, 66, 255))
    image.putpixel((0,0),(0,0,0,0))
    image.save(png/"mp_fm_faov_000.png")
    assets = root/"files"
    call("makeup_folder", action="png_only", source=str(png), destination=str(assets))
    ytd = next(assets.rglob("*.ytd"))
    shutil.copy(next(Path(os.environ["VCLOTH_SAMPLE"]).glob("*jbib_000_u.ydd")), ytd.parent/"shirt.ydd")
    source = root/"grzy.json"
    source.write_text(json.dumps({"Addons":[dict(Name="test", Drawables=[
        dict(TypeName="jbib", SexName="female", Number=i, FilePath="shirt.ydd",
             IgnoreWarnings=(i==0), Textures=[dict(FilePath=ytd.name, TxtNumber=0)]) for i in range(2)])]}))
    dest = root/"project"
    call("import_grzy_project", source=str(source), root=str(ytd.parent), destination=str(dest))
    report = call("check_project", project=str(dest))
    tips = [f["item"] for f in report["findings"] if "over 1024px" in f["detail"]]
    assert tips == [1], report
    project = json.loads((dest/"pack.vcloth").read_bytes())
    first, second = project["items"]
    assert first["hide_texture_advice"] and not second.get("hide_texture_advice")
    texture = dest/first["textures"][0]
    texture.write_bytes(b"broken")
    report = call("check_project", project=str(dest))
    assert any(f["item"] == 0 and f["fatal"] and f["variation"] == 0 for f in report["findings"]), report
    print("Only the opted-out item's size advice was suppressed. Broken texture still blocks export.")

