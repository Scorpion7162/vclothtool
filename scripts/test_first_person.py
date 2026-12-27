"""Round-trip first-person selections through the packaged application."""
import json
from pathlib import Path
import shutil
import xml.etree.ElementTree as ET
import subprocess
import sys
import tempfile

from mcp_driver import mcp_client

exe, source = map(Path, sys.argv[1:3])

call = mcp_client(exe.resolve(), timeout=90)

with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    folder = root / "loose"
    folder.mkdir()
    model = next(source.glob("*jbib_000_u.ydd"))
    tex = next(source.glob("*jbib_diff_000_a_uni.ytd"))
    for suffix in ["", "_1"]:
        shutil.copyfile(model, folder / f"jbib_000_u{suffix}.ydd")
    shutil.copyfile(tex, folder / "jbib_diff_000_a_uni.ytd")

    def load(src, dst):
        report = call("import_project", source=str(src), destination=str(dst), gender="female", addon=True)
        assert report["count"] == 1 and not report["warnings"], report
        return dst / "pack.vcloth"

    def build(project, label, expected):
        output = root / label
        call("build_project", project=str(project), output=str(output), name="fpsdemo")
        resource = output / "fpsdemo"
        xml = list(resource.glob("first_person_alternates*.meta"))
        assert bool(xml) == bool(expected), xml
        if expected:
            assert ET.parse(xml[0]).find(".//alternate").get("value") == str(expected)
        assert len(list(resource.rglob("*.ydd"))) == (2 if label == "auto" else 3)
        return resource

    project = load(folder, root / "base")
    build(project, "auto", 1)
    for choice in (2, 0):
        dst = root / f"choice{choice}"
        call("edit_project", project=str(project), destination=str(dst), item=0, attach_alternate=str(model), first_person_alt=choice)
        resource = build(dst / "pack.vcloth", f"export{choice}", choice)
        reopened = load(resource, root / f"again{choice}")
        assert json.loads(reopened.read_bytes())["items"][0]["first_person_alt"] == choice
        build(reopened, f"roundtrip{choice}", choice)
    if "--desktop" in sys.argv:
        subprocess.run([sys.executable, str(Path(__file__).with_name("test_windows_dialog.py")), str(exe),
                        "--fps-model", str(root/"again2/pack.vcloth")], check=True, timeout=90)
    print("First-person automatic, alternate 2, off and managed FiveM round trips passed")
