"""Recover a pending Durty audio preset from a real built resource via MCP.

Run with the packaged exe as argv[1] and VCLOTH_SAMPLE set to female assets.
"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from mcp_driver import mcp_client

exe = Path(sys.argv[1]).resolve()
sample = Path(os.environ["VCLOTH_SAMPLE"])
if not list(sample.glob("*jbib_000_u.ydd")):
    sample = sample.parent / "jbib"
model = next(sample.glob("*jbib_000_u.ydd"))
texture = next(sample.glob("*jbib_diff_000_a*.ytd"))

call = mcp_client(exe, timeout=180, capture_stderr=True)

with tempfile.TemporaryDirectory() as temporary:
    root = Path(temporary)
    assets = root / "assets"
    assets.mkdir()
    shutil.copyfile(model, assets / "model.ydd")
    shutil.copyfile(texture, assets / "texture.ytd")
    grzy = root / "grzy.json"
    grzy.write_text(json.dumps(dict(ProjectName="Audio recovery", Groups=[], Addons=[
        dict(Name="Audio", Drawables=[dict(TypeName="jbib", SexName="female",
             Number=0, FilePath="model.ydd", Audio="cloth_scuba",
             Textures=[dict(FilePath="texture.ytd", Number=0, TxtNumber=0)])])])),
        encoding="utf-8")
    managed = root / "managed"
    call("import_grzy_project", source=str(grzy), root=str(assets), destination=str(managed))
    project = managed / "pack.vcloth"
    if "--usual-batch" in sys.argv:
        data=json.loads(project.read_bytes())
        item=data["items"][0]
        item["behavior"]["flags"]=514
        slots={"hand":34, "head":65538, "p_head":65571, "jbib":514}
        data["items"]=[dict(item,slot=k) for k in slots]
        project.write_text(json.dumps(data))
        output=root/"usual"
        result=call("bulk_edit_project",project=str(project),destination=str(output),items=list(range(4)),usual_flags=True)
        assert result["changed"]==3,result
        call("build_project",project=str(output),output=str(root),name="defaults")
        call("import_project",source=str(root/"defaults"),destination=str(root/"reopen"),gender="female",addon=True)
        rows=json.loads((root/"reopen/pack.vcloth").read_bytes())["items"]
        flags={r["slot"]:r["behavior"]["flags"] for r in rows}
        assert flags==slots,flags
        print("Mixed default flags survived FiveM export and reimport")
        sys.exit(0)
    if "--usual-flags" in sys.argv:
        data=json.loads(project.read_bytes())
        item=data["items"][0]
        item["slot"]="hand"
        item["behavior"]["flags"]=514
        project.write_text(json.dumps(data))
        subprocess.run([sys.executable,str(Path(__file__).with_name("test_windows_dialog.py")),str(exe),"--usual-flags",str(project)],check=True)
        sys.exit(0)
    saved = json.loads(project.read_bytes())
    assert saved["items"][0]["behavior"]["audio"] == "cloth_scuba"
    call("build_project", project=str(project), output=str(root), name="audiofixture")
    resource = root / "audiofixture"
    assert (resource / "fxmanifest.lua").is_file()
    assert list(resource.rglob("*.ymt"))
    behavior = saved["items"][0]["behavior"]
    behavior.pop("audio", None)
    behavior["pending_durty_audio"] = 42
    project.write_text(json.dumps(saved), encoding="utf-8")
    original = project.read_bytes()
    preview = call("recover_durty_audio", project=str(project), source=str(resource))
    assert preview["report"]["matched"] == 1, preview
    assert project.read_bytes() == original
    destination = root / "recovered"
    result = call("recover_durty_audio", project=str(project), source=str(resource),
                  destination=str(destination))
    assert result["report"]["matched"] == 1, result
    recovered = json.loads((destination / "pack.vcloth").read_bytes())
    behavior = recovered["items"][0]["behavior"]
    assert behavior["audio"] == "cloth_scuba", behavior
    assert behavior.get("pending_durty_audio") is None, behavior
    assert project.read_bytes() == original
    parent=root/"resources"
    shutil.copytree(resource,parent/"[clothes]"/"one")
    shutil.copytree(resource,parent/"two"/"Legacy"/"pack")
    shutil.copytree(resource,parent/"two"/"Enhanced"/"pack")
    shutil.copy(model,parent/"loose.ydd")
    recovery="recover_durty_audio"
    report=call(recovery,project=str(project),source=str(parent))["report"]
    assert report["resources"]==2 and report["matched"]==1 and report["conflicts"]==0,report
    # Same geometry, different behavior. A conflicting default must also veto recovery.
    alternate=json.loads(original)
    alternate["items"][0]["behavior"]={}
    alternate["items"][0].pop("durty_options",None)
    alternate_project=project.parent/"other.vcloth"
    alternate_project.write_text(json.dumps(alternate))
    call("build_project",project=str(alternate_project),output=str(parent),name="conflict")
    denied=root/"ambiguous"
    report=call(recovery,project=str(project),source=str(parent),destination=str(denied))["report"]
    assert report["resources"]==3 and report["matched"]==0 and report["conflicts"]==1,report
    assert not denied.exists() and project.read_bytes()==original
    (parent/"conflict").rename(root/"away")
    print("audio multiple resources, paired edition selection and conflict rejection passed")
    if "--desktop" in sys.argv:
        subprocess.run([sys.executable,str(Path(__file__).with_name("test_windows_dialog.py")),
                        str(exe),"--recover-sound",str(project),str(parent)],check=True)
    print("Audio recovery preview and managed copy passed; original preserved.")
