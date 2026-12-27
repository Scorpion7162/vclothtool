"""Real-asset turntable regression: py scripts/test_turntable.py EXE [--desktop]."""
import base64
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from PIL import Image, ImageChops, ImageFilter

exe = Path(sys.argv[1]).resolve()
sample = Path(os.environ["VCLOTH_SAMPLE"])
models = list(sample.glob("*jbib_000_u.ydd"))
if not models:
    sample = sample.parent / "jbib"
    models = list(sample.glob("*jbib_000_u.ydd"))
model = models[0]
texture = sorted(sample.glob("*jbib_diff_*.ytd"))[0]


def call(method, reject=None, **arguments):
    request = dict(jsonrpc="2.0", id=1, method="tools/call",
                   params=dict(name=method, arguments=arguments))
    run = subprocess.run([str(exe), "--mcp"],
                         input=(json.dumps(request) + "\n").encode(),
                         capture_output=True, check=True, timeout=300)
    response = json.loads(run.stdout)
    assert "error" not in response and response["id"] == request["id"], response
    result = response["result"]
    if reject is not None:
        assert result.get("isError") is True, result
        assert reject in result["content"][0]["text"], (reject, result)
        return result
    assert not result.get("isError"), result
    return result


def verify_gif(path, transparent):
    with Image.open(path) as gif:
        assert gif.format == "GIF", gif.format
        assert gif.size == (512, 512), gif.size
        assert gif.n_frames == 60, gif.n_frames
        assert gif.info.get("loop") == 0, gif.info
        frames = set()
        for index in range(gif.n_frames):
            gif.seek(index)
            assert gif.info["duration"]==50,gif.info
            frame = gif.convert("RGBA")
            frames.add(hash(frame.tobytes()))
            low, high = frame.getchannel("A").getextrema()
            assert high == 255, (index, low, high)
            assert low == (0 if transparent else 255), (index, low, high)
        assert len(frames) == 60, ("Repeated frames", len(frames))


with tempfile.TemporaryDirectory(prefix="vcloth-turntable-") as temporary:
    root = Path(temporary)
    source = root / "original"
    assets = source / "project_assets"
    assets.mkdir(parents=True)
    shutil.copyfile(model, assets / "model.ydd")
    shutil.copyfile(texture, assets / "texture.ytd")
    row = dict(TypeName="jbib", SexName="female", Number=0,
               DisplayName="Turntable garment", FilePath="model.ydd",
               Textures=[dict(FilePath="texture.ytd", Number=0, TxtNumber=0)])
    (source / "autosave.json").write_text(json.dumps(dict(
        ProjectName="Turntable regression",
        Addons=[dict(Name="Collection", Drawables=[row])])), encoding="utf-8")
    managed = root / "managed"
    call("import_grzy_project", source=str(source), destination=str(managed))
    project = managed / "pack.vcloth"
    assert len(json.loads(project.read_bytes())["items"]) == 1
    for background,rgb in [("studio",(24,24,24)),("white",(255,255,255)),("black",(0,0,0)),("gray",(128,128,128))]:
        preview = call("preview_item",project=str(project),item=0,texture=0,
                       transparent=False,background=background)
        with Image.open(io.BytesIO(base64.b64decode(preview["content"][0]["data"]))) as img:
            assert img.convert("RGBA").getpixel((0,0))==rgb+(255,)
    call("preview_item",project=str(project),item=0,background="invalid",reject="Choose studio, gray, white or black")
    print("MCP garment background colors and unknown option rejection passed")
    destination = root / "transparent.gif"
    arguments = dict(project=str(project), item=0, variation=0,
                     transparent=True, background="white", destination=str(destination))
    call("export_turntable", **arguments)
    verify_gif(destination, transparent=True)
    original = destination.read_bytes()
    call("export_turntable", reject="Choose a new GIF filename", **arguments)
    assert destination.read_bytes() == original, "Existing GIF was changed"
    opaque = root / "opaque.gif"
    call("export_turntable", project=str(project), item=0, variation=0,
         transparent=False, background="white", destination=str(opaque))
    verify_gif(opaque, transparent=False)
    with Image.open(opaque) as gif:
        assert min(gif.convert("RGB").getpixel((0,0)))>245
    if "--outfit" in sys.argv:
        legs = sample.parent / "lowr"
        shutil.copyfile(next(legs.glob("*lowr_000_u.ydd")), assets / "legs.ydd")
        shutil.copyfile(next(legs.glob("*lowr_diff_000_a_uni.ytd")), assets / "legs.ytd")
        pants = dict(row, TypeName="lowr", DisplayName="Legs", FilePath="legs.ydd",
                     Textures=[dict(FilePath="legs.ytd", Number=0, TxtNumber=0)])
        (source / "autosave.json").write_text(json.dumps(dict(ProjectName="Layers",
            Addons=[dict(Name="Collection", Drawables=[row, pants])])), encoding="utf-8")
        call("import_grzy_project", source=str(source), destination=str(root / "layers"))
        layered = root / "layers" / "pack.vcloth"
        rows = json.loads(layered.read_bytes())["items"]
        assert len(rows) == 2
        silhouettes = []
        for hidden in [True, False]:
            preset = root / f"look{hidden}.voutfit"
            call("save_outfit", project=str(layered), destination=str(preset),
                 item=0, texture=0, layers=[dict(item=1, texture=0, hidden=hidden)],
                 camera=[.55, -.15, .85], pan=[.06, -.04], render_mode="Clay")
            args = dict(project=str(layered), outfit=str(preset), transparent=True)
            png = call("preview_outfit", **args)["content"][0]["data"]
            reference = Image.open(io.BytesIO(base64.b64decode(png))).convert("RGBA")
            gif = root / f"look{hidden}.gif"
            args["destination"] = str(gif)
            call("export_outfit_turntable", **args)
            verify_gif(gif, True)
            with Image.open(gif) as first:
                mask = first.convert("RGBA").getchannel("A")
                expected = reference.getchannel("A").point(lambda x: 255 if x>=128 else 0)
                # Hardware GIF and software PNG rasterizers can round triangle edges differently.
                delta = ImageChops.difference(mask,expected)
                edges = ImageChops.difference(expected.filter(ImageFilter.MaxFilter(3)),
                                             expected.filter(ImageFilter.MinFilter(3)))
                print("Silhouette differences",delta.histogram()[255],mask.getbbox(),expected.getbbox())
                assert delta.histogram()[255] < expected.histogram()[255] * .001
                assert ImageChops.subtract(delta, edges).getbbox() is None
                silhouettes.append(mask.tobytes())
            original = gif.read_bytes()
            call("export_outfit_turntable", reject="Choose a new GIF filename", **args)
            assert gif.read_bytes() == original
        assert silhouettes[0] != silhouettes[1]
        print("Saved camera, pan and layer visibility matched outfit PNGs in both GIFs")
    if "--desktop" in sys.argv:
        desktop = root / "desktop.gif"
        subprocess.run([sys.executable,
                        str(Path(__file__).with_name("test_windows_dialog.py")),
                        str(exe), "--turntable-gif", str(project), str(desktop)],
                       check=True, timeout=300)
        verify_gif(desktop, transparent=True)
    print("Verified turntable GIF frames, loop, transparency and overwrite refusal")

