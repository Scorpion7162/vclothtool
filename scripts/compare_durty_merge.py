"""Compare two Windows builds using the same Durty project and linked assets."""
from pathlib import Path
import json, subprocess, sys, tempfile, time

before, after, save, assets = map(Path, sys.argv[1:])
def merge(exe, project, output):
    arguments = dict(project=str(project), other=str(save), root=str(assets),
                     destination=str(output))
    request = dict(jsonrpc="2.0", id=1, method="tools/call",
                   params=dict(name="merge_projects", arguments=arguments))
    started = time.perf_counter()
    result = json.loads(subprocess.check_output([exe, "--mcp"],
                        input=(json.dumps(request)+"\n").encode(),timeout=600))["result"]
    elapsed = time.perf_counter() - started
    if result.get("isError"):
        raise RuntimeError(str(result)[:500])
    response = json.loads(result["content"][0]["text"])
    print(exe.parent.name, response["count"], "garments", round(elapsed,2), "s", flush=True)
    return json.loads(Path(response["project"]).read_bytes()), response["warnings"]

with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    seed = root/"seed.vcloth"
    seed.write_text('{"addon":true,"items":[]}')
    a,b = root/"previous",root/"candidate"
    old, old_warnings = merge(before,seed,a)
    new, new_warnings = merge(after,seed,b)
    if old_warnings != new_warnings:
        raise AssertionError("Import warnings differ")
    if old != new:
        raise AssertionError("Imported project records differ")
    if not old["items"]:
        raise AssertionError("No imported garments to compare")
    total=0
    for item in old["items"]:
        for path in [item["model"],*item["textures"],*item.get("alternates",[])]:
            if Path(path).is_absolute():
                raise AssertionError(f"Expected a relative asset path, got {path}")
            if (a/path).read_bytes() != (b/path).read_bytes():
                raise AssertionError(f"Asset bytes differ for {path}")
            total+=1
    print("Identical project records, warnings and",total,"model, texture and alternate references.")
