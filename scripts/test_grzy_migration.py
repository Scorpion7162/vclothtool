"""Read a linked grzy save and check the managed copy and resulting FiveM pack."""
import base64
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

exe = Path(sys.argv[1]).resolve()
source = Path(os.environ["VCLOTH_GRZY_SAVE"])
assets = Path(os.environ["VCLOTH_GRZY_ROOT"])
save = json.loads(source.read_text(encoding="utf-8-sig"))
rows = [r for g in save["Groups"] + save["Addons"] for r in g["Drawables"]]
base = Path(os.path.commonpath([r["FilePath"] for r in rows]))

expected = assets/"stream"/base.name if (assets/"stream"/base.name).is_dir() else assets

def call(method, **args):
    start = time.perf_counter()
    req = dict(jsonrpc="2.0", id=1, method="tools/call",
               params=dict(name=method, arguments=args))
    run = subprocess.run([exe, "--mcp"], input=(json.dumps(req)+"\n").encode(),
                         capture_output=True, timeout=900, check=True)
    reply = json.loads(run.stdout)["result"]
    print(method, round(time.perf_counter()-start, 3), "seconds")
    assert not reply.get("isError"), str(reply)[:650]
    first = reply["content"][0]
    if method == "preview_item":
        assert first["mimeType"] == "image/png"
        assert base64.b64decode(first["data"], validate=True).startswith(b"\x89PNG\r\n\x1a\n")
        return None
    return json.loads(first["text"])

with tempfile.TemporaryDirectory() as tmp:
    managed = Path(tmp)/"managed"
    result = call("import_grzy_project", source=str(source), root=str(assets),
                  destination=str(managed), relocate=True)
    assert result["count"] == len(rows)
    project = str(managed/"pack.vcloth")
    saved = json.loads(Path(project).read_bytes())
    total = textures = 0
    for before, after in zip(rows, saved["items"], strict=True):
        assert after["gender"] == before["SexName"].lower()
        assert after["index"] == before["Number"]
        assert after["slot"].removeprefix("p_") == before["TypeName"].lower().removeprefix("p_")
        bindings = [(before["FilePath"], after["model"])]
        textures_before = sorted(before["Textures"], key=lambda t: t["TxtNumber"] if "TxtNumber" in t else t["Number"])
        for t, dst in zip(textures_before, after["textures"], strict=True):
            bindings.append((t["FilePath"],dst))
            textures += 1
        for src, dst in bindings:
            target = (managed/dst).resolve()
            assert target.is_relative_to(managed.resolve())
            original = (expected/Path(src).relative_to(base)).read_bytes()
            assert original == target.read_bytes(), dst
            total += len(original)
    print(len(rows), "garments,", textures, "textures,", total, "bytes matched")
    for i in sorted({0, len(rows)//2, len(rows)-1}):
        call("preview_item", project=project, item=i, texture=0, lod=0, entry=0)
    call("build_project", project=project, name="wardrobe", output=tmp)
    built = Path(tmp)/"wardrobe"
    assert (built/"fxmanifest.lua").is_file()
    report = call("verify_resource", source=str(built))
    assert report["valid"] and not report["errors"], report["errors"][:3]
    restored = call("import_project", source=str(built), destination=str(Path(tmp)/"again"),
                    gender="male", addon=True)
    assert restored["count"] == len(rows)
    reopened = json.loads((Path(tmp)/"again"/"pack.vcloth").read_bytes())
    assert sum(len(r["textures"]) for r in reopened["items"]) == textures
    print("Reimport passed")
