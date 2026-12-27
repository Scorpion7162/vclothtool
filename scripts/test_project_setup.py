"""Check no-clobber project setup and reuse through the packaged MCP server."""
import json, subprocess, sys, tempfile
from pathlib import Path

def call(reject=False, **args):
    msg = dict(jsonrpc="2.0", id=1, method="tools/call", params=dict(name="create_project", arguments=args))
    output=subprocess.check_output([sys.argv[1],"--mcp"],input=(json.dumps(msg)+"\n").encode(),timeout=30)
    result=json.loads(output)["result"]
    assert bool(result.get("isError"))==reject,result
    if not reject:
        return Path(json.loads(result["content"][0]["text"])["project"])

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    first=call(destination=str(root/"first"),gender="female",author="Artist",title="Summer",
               fill_reserved_ids=True,keep_ids_on_remove=True,category_folders=True)
    before=first.read_bytes()
    call(True,destination=str(first.parent))
    assert first.read_bytes()==before
    for invalid in [dict(gender="x"),dict(title="a"*129),dict(addon="false")]:
        call(True,destination=str(root/"bad"),**invalid)
        assert not (root/"bad").exists()
    next_file=call(template=str(first.parent),destination=str(root/"next"),title="Autumn")
    data=json.loads(next_file.read_bytes())
    assert data["details"]["title"]=="Autumn" and data["details"]["author"]=="Artist"
    assert all(data[key] for key in ("female","addon","fill_reserved_ids","keep_ids_on_remove","category_folders"))
    assert data["items"]==[] and first.read_bytes()==before
    other=call(template=str(first),destination=str(root/"other"),addon=False,gender="male")
    data=json.loads(other.read_bytes())
    assert not data["female"] and not data["addon"] and not data["details"]["title"]
    print("Empty projects, settings reuse, overrides, existing destinations and invalid fields passed")
