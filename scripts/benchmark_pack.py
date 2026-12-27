"""Measure the same local grzy collection and compare the complete audit and output."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

exe = Path(sys.argv[1]).resolve()
results = Path(sys.argv[2])
results.mkdir(exist_ok=False)
def call(method, **arguments):
    req = dict(jsonrpc="2.0", id=1, method="tools/call",
               params=dict(name=method, arguments=arguments))
    start = time.perf_counter()
    run = subprocess.run([exe, "--mcp"], input=(json.dumps(req)+"\n").encode(),
                         capture_output=True, timeout=900, check=True)
    print(method, round(time.perf_counter()-start, 3), "seconds")
    reply = json.loads(run.stdout)["result"]
    if reply.get("isError"):
        raise RuntimeError(str(reply)[:650])
    return json.loads(reply["content"][0]["text"])

with tempfile.TemporaryDirectory() as tmp:
    work = Path(tmp)
    result = call("import_grzy_project", source=os.environ["VCLOTH_GRZY_SAVE"],
                  root=os.environ["VCLOTH_GRZY_ROOT"], destination=str(work/"managed"), relocate=True)
    project = result["project"]
    page = call("check_project", project=project, limit=500)
    if not page["valid"]:
        raise RuntimeError("Project failed its audit")
    if page["next_offset"] is not None:
        raise RuntimeError("Select a fixture with at most 500 findings for a single timed audit")
    print(result["count"], "models", page["total"], "findings")
    def record(name, value):
        raw = json.dumps(value, sort_keys=True).replace(json.dumps(tmp)[1:-1], "<temp>")
        (results/name).write_text(raw, encoding="utf-8")
        if len(sys.argv)>3:
            if raw != (Path(sys.argv[3])/name).read_text(encoding="utf-8"):
                raise AssertionError(f"{name} differs from baseline")
            print(name, "matches baseline")
    record("audit.json",page)
    call("build_project", project=project, output=tmp, name="wardrobe")
    pack = work/"wardrobe"
    files = {p.relative_to(pack).as_posix():hashlib.sha256(p.read_bytes()).hexdigest()
             for p in pack.rglob("*") if p.is_file()}
    print(len(files), "output files")
    record("files.json", files)
