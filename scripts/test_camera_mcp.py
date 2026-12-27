"""Exercise saved project camera slots through the packaged MCP server."""
import base64
import io
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from PIL import Image

sample = Path(os.environ["VCLOTH_SAMPLE"])
cpu_only = "--cpu-only" in sys.argv
with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    project = root / "views.vcloth"
    for extension, pattern in [("ydd", "*jbib_000_u.ydd"), ("ytd", "*jbib_diff_000_a_uni.ytd")]:
        (root / f"shirt.{extension}").write_bytes(next(sample.glob(pattern)).read_bytes())
    camera = dict(angles_zoom=[0, 0, 0.65], pan=[0, 0])
    project.write_text(json.dumps(dict(
        addon=True, camera=camera, detail_views=[None, dict(camera, pan=[0.15, 0])],
        items=[dict(gender="female", slot="jbib", index=0, suffix="u",
                    model="shirt.ydd", textures=["shirt.ytd"])])))
    before = project.read_bytes()
    requests = []

    def call(name, source=project, **args):
        params = dict(name=name, arguments=dict(project=str(source), **args))
        requests.append(json.dumps(dict(jsonrpc="2.0", id=len(requests), method="tools/call", params=params)))

    def png(i):
        return Image.open(io.BytesIO(base64.b64decode(replies[i]["content"][0]["data"]))).convert("RGBA")

    # Exercise the same angular steps as the GIF encoder without a GPU worker.
    call("preview_item", item=0, width=256, height=256)
    for step in range(60):
        view = root / f"orbit-{step}.vcloth"
        data = json.loads(before)
        data["camera"]["angles_zoom"] = [0.35 + math.tau * step / 60, 0.1, 1.]
        view.write_text(json.dumps(data))
        call("preview_item", source=view, item=0, camera_slot=1, width=256, height=256)
    result = subprocess.run([sys.argv[1], "--mcp"], input="\n".join(requests)+"\n",
                            capture_output=True, text=True, timeout=90, check=True,
                            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    replies = [json.loads(line)["result"] for line in result.stdout.splitlines()]
    assert len(replies)==61 and not any(r.get("isError") for r in replies)
    assert png(0).tobytes()==png(1).tobytes(), "Default and explicit fit cameras differ"
    margins=[]
    for step in range(60):
        frame=png(step+1)
        left,top,right,bottom=frame.getchannel("A").getbbox()
        margins.append(min(left,top,frame.width-right,frame.height-bottom))
        assert margins[-1]>0, (step,"clipped",margins[-1])
        assert abs(left+right-frame.width)<=4 and abs(top+bottom-frame.height)<=4, (step,"off center",frame.getbbox())
    assert png(1).tobytes()!=png(16).tobytes(), "Quarter turn did not change the garment"
    print("60 centered CPU views, minimum clear margin",min(margins),"pixels")
    requests.clear()

    for slot in [1, 3]:
        call("preview_item", item=0, camera_slot=slot, width=256, height=256)
    call("export_thumbnails", camera_slot=3, destination=str(root / "thumbs"))
    call("preview_item", item=0, width=640, height=320, transparent=False)
    if not cpu_only:
        call("export_turntable", item=0, camera_slot=3, destination=str(root / "spin.gif"))
    valid_count = len(requests)
    for slot in [0, 2, 4, "3"]:
        call("preview_item", item=0, camera_slot=slot)
    call("export_turntable", item=0, camera_slot=1, yaw=0, destination=str(root / "bad.gif"))
    call("preview_item", item=0, height=2049)
    result = subprocess.run([sys.argv[1], "--mcp"], input="\n".join(requests)+"\n",
                            capture_output=True, text=True, timeout=90, check=True)
    replies = [json.loads(line)["result"] for line in result.stdout.splitlines()]
    assert len(replies) == len(requests)
    for i, reply in enumerate(replies):
        assert bool(reply.get("isError")) == (i >= valid_count), (i, str(reply)[:250])

    first, shifted = png(0), png(1)
    assert abs(shifted.getbbox()[0] - first.getbbox()[0] - 0.15 * 256) < 2
    assert Image.open(root / "thumbs/jbib_0000.png").convert("RGBA").tobytes() == shifted.tobytes()
    assert png(3).size == (640, 320) and png(3).getchannel("A").getextrema() == (255, 255)
    if not cpu_only:
        assert Image.open(root / "spin.gif").n_frames == 60
        print("Saved camera GIF passed")
    assert not (root / "bad.gif").exists() and project.read_bytes() == before
    print("Saved pan, batch thumbnails, opaque landscape PNG and invalid requests passed")
    data = json.loads(before)
    (root / "second.ydd").write_bytes((root / "shirt.ydd").read_bytes())
    (root / "other.ytd").write_bytes(next(sample.glob("*jbib_diff_000_b_uni.ytd")).read_bytes())
    data["items"].append(dict(data["items"][0], model="second.ydd", index=1,
                              textures=["shirt.ytd", "other.ytd"] * 14))
    project.write_text(json.dumps(data))
    requests.clear()
    batch = root / "batch"
    call("export_thumbnails", camera_slot=3, items=[1], all_variations=True, destination=str(batch))
    call("export_thumbnails", items=[1], destination=str(root / "single"))
    for texture in (0, 1):
        call("preview_item", item=1, texture=texture, camera_slot=3)
    for invalid in [[], [2], [0, 0]]:
        call("export_thumbnails", items=invalid, all_variations=True, destination=str(root / "bad"))
    run = subprocess.run([sys.argv[1], "--mcp"], input="\n".join(requests)+"\n",
                         capture_output=True, text=True, timeout=90, check=True)
    replies = [json.loads(line)["result"] for line in run.stdout.splitlines()]
    assert len(replies) == len(requests)
    for i, reply in enumerate(replies):
        assert bool(reply.get("isError")) == (i >= 4), (i, str(reply)[:300])
    assert not (root / "bad").exists()
    assert [p.name for p in (root / "single").iterdir()] == ["jbib_0001.png"]
    rows = [json.loads(line) for line in (batch / "thumbnails.jsonl").read_text().splitlines()]
    assert len(rows) == len(list(batch.glob("*.png"))) == 28
    references = [png(i).tobytes() for i in (2, 3)]
    assert references[0] != references[1]
    for i, row in enumerate(rows):
        assert row["row"] == 2 and row["variation"] == i
        assert (row["drawable_id"], row["texture_id"]) == (1+i//26, i%26), row
        with Image.open(batch / row["file"]) as rendered:
            assert rendered.size == (512, 512)
            assert rendered.convert("RGBA").tobytes() == references[i % 2], i
    print("Subset retained original IDs across 28 variations and rejected invalid selections")
    original = (root / "single/jbib_0001.png").read_bytes()
    (root / "second.ydd").write_bytes(b"invalid second model")
    requests.clear()
    call("export_thumbnails", destination=str(root / "incomplete"))
    call("export_thumbnails", items=[0], destination=str(root / "single"))
    run = subprocess.run([sys.argv[1], "--mcp"], input="\n".join(requests)+"\n",
                         capture_output=True, text=True, timeout=30, check=True)
    errors = [json.loads(line)["result"] for line in run.stdout.splitlines()]
    assert len(errors) == 2 and all(r.get("isError") for r in errors), errors
    assert "Garment 2" in str(errors[0]), errors[0]
    assert not (root / "incomplete").exists()
    assert [p.name for p in (root / "single").iterdir()] == ["jbib_0001.png"]
    assert (root / "single/jbib_0001.png").read_bytes() == original
    print("Invalid second model left no partial folder and existing exports stayed unchanged")
