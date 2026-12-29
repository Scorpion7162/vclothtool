"""Interrupt managed import mid-copy, retry, and check private staging cleanup."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
from zipfile import ZipFile

from mcp_driver import mcp_client


def run(exe, root, archive=False):
    env = dict(os.environ, LOCALAPPDATA=str(root), APPDATA=str(root), TMP=str(root), TEMP=str(root))
    call = mcp_client(exe, timeout=60, env=env)
    source = root / "assets"
    source.mkdir()
    payload = bytes(2048)
    count = 1200
    for index in range(count):
        (source / f"jbib_{index:04}_u.ydd").write_bytes(payload)
    parent = root / "projects"
    parent.mkdir()
    destination = parent / "copy"
    tool = "import_project_zip" if archive else "import_project"
    inputs = source
    if archive:
        inputs = root / "source.zip"
        with ZipFile(inputs, "w") as data:
            for path in source.glob("*.ydd"):
                data.write(path, path.name)
        original = inputs.read_bytes()
    args = dict(source=str(inputs), destination=str(destination), gender="male")
    request = dict(jsonrpc="2.0", id=1, method="tools/call",
                   params=dict(name=tool, arguments=args))
    with subprocess.Popen([exe, "--mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, env=env) as app:
        try:
            app.stdin.write((json.dumps(request) + "\n").encode())
            app.stdin.flush()
            until = time.monotonic() + 45
            while app.poll() is None and time.monotonic() < until:
                file = next(parent.glob(".vci-*/*.vcloth.assets/*/*.ydd"), None)
                if file is not None:
                    app.terminate()
                    app.wait(5)
                    break
                time.sleep(0.005)
            else:
                raise RuntimeError("Unable to interrupt managed import during staging")
        finally:
            if app.poll() is None:
                app.terminate()

    stage = file.parents[2]
    assert not destination.exists() and stage.is_dir()
    assert len(list(source.glob("*.ydd"))) == count
    assert all(f.read_bytes() == payload for f in source.glob("*.ydd"))
    # A similarly named directory is never proof of ownership.
    lookalike = parent / (".vci-" + "a" * 24)
    lookalike.mkdir()
    note = lookalike / "keep.txt"
    note.write_bytes(b"unrelated")
    report = call(tool, **args)
    assert report["count"] == count
    assert len(list(destination.rglob("*.ydd"))) == count
    assert all(f.read_bytes() == payload for f in destination.rglob("*.ydd"))
    assert note.read_bytes() == b"unrelated"
    assert not stage.exists(), stage
    if archive:
        assert inputs.read_bytes() == original
    assert set(parent.iterdir()) == {lookalike, destination}, list(parent.iterdir())
    assert not list((root / "vClothTool/imports").iterdir())
    print(tool, "interruption, clean retry, matching bytes and untouched lookalike passed")


if __name__ == "__main__":
    for archive in [False, True]:
        with tempfile.TemporaryDirectory() as directory:
            run(Path(sys.argv[1]).resolve(strict=True), Path(directory), archive)
