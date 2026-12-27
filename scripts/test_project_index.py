"""Measure fresh processes reopening the same private fixture with a new local profile."""
import json
import os
import statistics
import sys
import tempfile
import time
from pathlib import Path
from mcp_driver import mcp_client


def measure(exe, model, texture, count):
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        local = root / "local"
        (root / "shirt.ydd").write_bytes(model.read_bytes())
        (root / "cloth.ytd").write_bytes(texture.read_bytes())
        item = dict(gender="male", slot="jbib", suffix="u", model="shirt.ydd",
                    textures=["cloth.ytd"] * 28)
        project = root / "test.vcloth"
        data = json.dumps(dict(addon=True, items=[dict(item, index=i % 128)
                                                for i in range(count)])).encode()
        project.write_bytes(data)
        client = mcp_client(exe, env=dict(os.environ, LOCALAPPDATA=str(local)), timeout=60)
        timings = []
        for _ in range(5):
            start = time.perf_counter()
            response = client("inspect_project", project=project, shader_item=count-1)
            timings.append((time.perf_counter()-start)*1000)
            assert response["item"] == count-1
        index, = (local / "vClothTool/project-index-v1").glob("*.idx")
        assert index.stat().st_size == 32 + count*4
        assert project.read_bytes() == data
        (root / "cloth.ytd").unlink()
        client("inspect_project", project=project, shader_item=count-1, reject=True)
        print(f"{count} rows, first {timings[0]:.1f} ms, warm median {statistics.median(timings[1:]):.1f} ms, missing asset rejected")


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Assertions required")
    folder = Path(sys.argv[2])
    measure(Path(sys.argv[1]).resolve(), next(folder.glob("*.ydd")), next(folder.glob("*.ytd")), 10000)
