"""Run against a Windows EXE and a directory containing a multi-shader jacket."""
from pathlib import Path
import shutil, sys, tempfile

from mcp_driver import mcp_client

exe, sample = map(Path, sys.argv[1:])

call = mcp_client(exe, timeout=60)


def read(project):
    return call("inspect_project", project=str(project), shader_item=0)["shaders"]

with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    source = root/"source"
    source.mkdir()
    for pattern in ["*jbib_000_u.ydd", "*jbib_diff_000_a_uni.ytd"]:
        shutil.copy(next(sample.glob(pattern)), source)
    original, edited = root/"original", root/"edited"
    call("import_project", source=str(source), destination=str(original), gender="female", addon=True)
    before = read(original)
    assert len(before) >= 2
    expected = [dict(s) for s in before]
    expected[0]["intensity"] = 0.375
    expected[1]["falloff"] = 19.5
    changes = [dict(index=0, intensity=0.375), dict(index=1, falloff=19.5)]
    for bad in [changes*2, [dict(index=0, intensity=-1)], [dict(index=len(before), falloff=2)], [dict(index=0)]]:
        call("edit_project", True, project=str(original), item=0, destination=str(edited), shaders=bad)
        assert not edited.exists()
    call("edit_project", project=str(original), item=0, destination=str(edited), shaders=changes)
    assert read(edited) == expected and read(original) == before
    call("build_project", project=str(edited), name="shaderpack", output=str(root))
    call("import_project", source=str(root/"shaderpack"), destination=str(root/"again"), gender="female", addon=True)
    assert read(root/"again") == expected
    print("Verified shader edits, rollback, original revision and resource round trip", len(before))
