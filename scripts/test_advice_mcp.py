"""Check independent texture advice switches using a real jacket and dictionary."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def call(tool, project, **options):
    request = dict(jsonrpc="2.0", id=1, method="tools/call", params=dict(
        name=tool, arguments=dict(project=str(project), **options)))
    data = subprocess.check_output(
        [sys.argv[1], "--mcp"], input=(json.dumps(request) + "\n").encode(),
        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0), timeout=60)
    result = json.loads(data)["result"]
    assert not result.get("isError"), result
    return json.loads(result["content"][0]["text"])


with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    sample = Path(os.environ["VCLOTH_SAMPLE"])
    shutil.copyfile(next(sample.glob("*^jbib_007_u.ydd")), root / "coat.ydd")
    shutil.copyfile(next(sample.glob("*jbib_diff_000_a_uni.ytd")), root / "coat.ytd")
    item = dict(gender="female", slot="jbib", index=0, suffix="u",
                model="coat.ydd", textures=["coat.ytd"])
    source = root / "pack.vcloth"
    source.write_text(json.dumps(dict(addon=True, texture_limit=512, items=[item])))
    original = source.read_bytes()
    revision = source
    for index, (ytd, embedded) in enumerate([(False, False), (True, False),
                                               (True, True), (False, True), (False, False)]):
        if index:
            revision = Path(call("set_project_details", revision,
                                 destination=str(root / f"edit-{index}"),
                                 mute_ytd_advice=ytd, mute_embedded_advice=embedded)["project"])
        report = call("check_project", revision)
        assert report["valid"] and report["errors"] == 0, report
        expected = ([] if embedded else [None]) + ([] if ytd else [0])
        assert [f.get("variation") for f in report["findings"]] == expected, report
        assert report["warnings"] == len(expected), report
    assert source.read_bytes() == original
    assert call("check_project", source)["warnings"] == 2
    print("Both texture advice switches persisted across four revisions. Original unchanged.")
