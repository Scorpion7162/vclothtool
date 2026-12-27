"""Verify loose clothing ZIP imports through the packaged MCP executable."""
import io
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile

from mcp_driver import mcp_client

exe, source = map(Path, sys.argv[1:3])

call = mcp_client(exe.resolve(), timeout=90)


def archive(entries):
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w", zipfile.ZIP_DEFLATED) as output:
        for name, content in entries.items():
            output.writestr(name, content)
    return buffer.getvalue()


model = next(source.glob("*jbib_000_u.ydd")).read_bytes()
texture = next(source.glob("*jbib_diff_000_a_uni.ytd")).read_bytes()
loose = archive({
    "clothes/nested/mp_f_freemode_01_demo^jbib_000_u.ydd": model,
    "clothes/nested/mp_f_freemode_01_demo^jbib_diff_000_a_uni.ytd": texture,
    "docs/readme.txt": b"Unrelated documentation",
    "scripts/client.lua": b"print('unrelated')",
})

with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    for label, payload in (
        ("loose", loose),
        ("wrapped", archive({"download/clothes.zip": loose})),
    ):
        zipped = root / f"{label}.zip"
        zipped.write_bytes(payload)
        destination = root / label
        report = call("import_project_zip", source=str(zipped), destination=str(destination))
        assert report["count"] == 1, report
        project = Path(report["project"])
        data = json.loads(project.read_bytes())
        assert not data.get("link_assets"), data
        row, = data["items"]
        assert row["gender"] == "female", row
        managed_model = (project.parent / row["model"]).resolve()
        managed_texture, = [(project.parent / path).resolve() for path in row["textures"]]
        for path, expected in ((managed_model, model), (managed_texture, texture)):
            assert path.is_relative_to(destination.resolve()), path
            assert path.read_bytes() == expected, path
        assert not any(path.suffix.lower() in (".txt", ".lua")
                       for path in destination.rglob("*") if path.is_file())
        call("build_project", project=str(project), output=str(root / f"{label}-build"),
             name="looseziptest")

    for label, payload in (
        ("deep", archive({"inner.zip":archive({"clothes.zip":loose})})),
        ("unsafe", archive({"../escaped.txt":b"escape","jbib_000_u.ydd":model})),
        ("mixed", archive({"first.zip": loose, "nested/second.zip": loose})),
        ("traversal", archive({"../escaped.txt": b"escape", "clothing.zip": loose})),
    ):
        zipped = root / f"{label}.zip"
        zipped.write_bytes(payload)
        destination = root / label
        call("import_project_zip", reject=True, source=str(zipped), destination=str(destination))
        assert not destination.exists(), destination
        assert not (root / "escaped.txt").exists()
    plain=root/"plain.zip"
    plain.write_bytes(archive({"jbib_001_u.ydd":model,"jbib_diff_001_a_uni.ytd":texture}))
    single=call("import_project_zip",source=str(plain),destination=str(root/"plain"),gender="female")
    assert json.loads(Path(single["project"]).read_bytes())["items"][0]["gender"]=="female"
    call("merge_projects",project=str(project),other=str(plain),destination=str(root/"merged"))
    merged,=(root/"merged").glob("*.vcloth")
    assert len(json.loads(merged.read_bytes())["items"])==2
    if "--desktop" in sys.argv:
        subprocess.run([sys.executable, str(Path(__file__).with_name("test_windows_dialog.py")), str(exe),
                        "--loose-zip", str(root/"wrapped.zip")], check=True, timeout=60)
    print("Loose and wrapped female ZIP imports, managed bytes, builds and invalid ZIP rejection passed")
