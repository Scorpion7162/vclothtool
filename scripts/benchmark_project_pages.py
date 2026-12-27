"""Check warm page access, a same-size edit and a missing model in one local MCP session."""
import argparse
import json
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import time


def run(exe, root, count):
    project = root / "pages.vcloth"
    model = root / "sample.ydd"
    model.write_bytes(b"page fixture")
    rows = [dict(gender="female", slot="jbib", suffix="u", index=i, model=model.name,
                 labels={"en": f'Garment {i:06} · "items": [ ]'}, textures=[])
            for i in range(count)]
    raw = json.dumps(dict(addon=True, items=rows), ensure_ascii=False).encode()
    project.write_bytes(raw)
    with subprocess.Popen([exe, "--mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          env=dict(os.environ, LOCALAPPDATA=str(root))) as proc:
        def inspect(offset, error=False):
            packet = dict(jsonrpc="2.0", id=1, method="tools/call",
                          params=dict(name="inspect_project", arguments=dict(
                              project=str(project), offset=offset, limit=50)))
            start = time.perf_counter()
            proc.stdin.write(json.dumps(packet).encode() + b"\n")
            proc.stdin.flush()
            response = json.loads(proc.stdout.readline())["result"]
            ms = (time.perf_counter() - start) * 1000
            assert bool(response.get("isError")) == error, str(response)[:200]
            if error:
                return
            page = json.loads(response["content"][0]["text"])
            assert page["item_count"] == count and page["offset"] == min(offset, count)
            expected = rows[offset:offset+50]
            assert [r["labels"] for r in page["items"]] == [r["labels"] for r in expected]
            return ms

        cold = inspect(0)
        warm = [inspect(i) for i in [0, count // 2, count - 50, count + 1] * 3]
        stamp = project.stat().st_mtime_ns
        project.write_bytes(raw.replace(b"Garment 000000", b"Changed 000000", 1))
        os.utime(project, ns=(stamp, stamp))
        rows[0]["labels"]["en"] = rows[0]["labels"]["en"].replace("Garment", "Changed")
        inspect(0)
        model.unlink()
        inspect(0, error=True)
        proc.stdin.close()
        assert proc.wait(timeout=10) == 0
    print(f"{exe.name} · {count} garments · {len(raw)} bytes · first {cold:.2f} ms · "
          f"warm median {statistics.median(warm):.2f} ms · worst {max(warm):.2f} ms")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path, nargs="+")
    parser.add_argument("--count", type=int, default=50_000)
    args = parser.parse_args()
    if not __debug__ or args.count < 100:
        parser.error("Use assertions and at least 100 garments")
    for exe in args.exe:
        with tempfile.TemporaryDirectory() as directory:
            run(exe.resolve(), Path(directory), args.count)
