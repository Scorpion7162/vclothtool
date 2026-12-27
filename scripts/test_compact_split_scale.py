"""Exercise the packaged compact split ZIP path using deterministic synthetic model payloads."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
from zipfile import ZipFile


def run(exe, root, count):
    assert 100 <= count <= 100_000
    assert shutil.disk_usage(root).free > max(2**30, count * 131072)
    started = time.monotonic()
    def call(tool, **arguments):
        request = dict(jsonrpc="2.0", id=1, method="tools/call", params=dict(name=tool, arguments=arguments))
        begin = time.monotonic()
        result = subprocess.run([exe, "--mcp"], input=(json.dumps(request)+"\n").encode(),
                                capture_output=True, check=True)
        response = json.loads(result.stdout)["result"]
        assert not response.get("isError"), str(response)[:600]
        print(tool, round(time.monotonic()-begin, 3), flush=True)
        return json.loads(response["content"][0]["text"])

    def payload(i):
        return (b"RSC7abcdefghijklm" + i.to_bytes(4,"little")).ljust(8192,b"\0")

    print("exe", sha256(exe.read_bytes()).hexdigest(), "count", count, flush=True)
    original = root / "source.vcloth"
    assets = root / "loose"
    assets.mkdir()
    rows = []
    for i in range(count):
        path = assets / f"source{i}.ydd"
        path.write_bytes(payload(i))
        rows.append(dict(model=str(path.relative_to(root)), gender="male", slot="jbib", index=i, textures=[], suffix="u"))
    original.write_text(json.dumps(dict(addon=True,items=rows)),encoding="utf-8")
    del rows
    digest = sha256(original.read_bytes()).digest()
    cap = 6144*count
    name = "stress"
    options = dict(name=name)
    archive = root/"split.zip"
    reopened = root/"reopened"
    rebuilt = root/"rebuilt.zip"
    call("export_resource_zip", destination=str(archive), project=str(original),
         resource_size_cap_bytes=cap, **options)

    def check_models(path, split):
        paths = set()
        with ZipFile(path) as z:
            if split:
                metadata = json.loads(z.read("vcloth-split-v2.json"))
                assert metadata["summary"]["entries"] == len(z.infolist())-1
                assert not metadata.get("files")
            sizes = {}
            index_hash = sha256()
            for entry in z.infolist():
                if split and entry.filename != "vcloth-split-v2.json":
                    encoded = entry.filename.encode("utf-8")
                    index_hash.update(len(encoded).to_bytes(8, "little"))
                    index_hash.update(encoded)
                    index_hash.update(entry.file_size.to_bytes(8, "little"))
                if "/" not in entry.filename:
                    continue
                folder, rel = entry.filename.split("/",1)
                sizes[folder] = sizes.get(folder,0) + entry.file_size
                if not rel.endswith(".ydd"):
                    continue
                if not split:
                    rel = entry.filename.removeprefix(name + "/")
                assert rel not in paths, rel
                data = z.read(entry)
                i = int.from_bytes(data[17:21],"little")
                assert 0 <= i < count and data == payload(i), (i,rel)
                collection, slot = divmod(i, 128)
                suffix = f"_{collection + 1:02}" if collection else ""
                assert rel == f"stream/mp_m_freemode_01_{name}{suffix}^jbib_{slot:03}_u.ydd", (i, rel)
                paths.add(rel)
            print(path.name,len(paths),len(sizes),max(sizes.values()),flush=True)
            if split:
                assert index_hash.digest() == bytes(metadata["summary"]["digest"])
                assert len(sizes)>1 and max(sizes.values())<=cap
            assert len(paths)==count

    check_models(archive, True)
    call("import_project_zip", source=str(archive),destination=str(reopened))
    call("export_resource_zip",project=str(reopened),destination=str(rebuilt),**options)
    check_models(rebuilt, False)
    assert sha256(original.read_bytes()).digest()==digest
    for i in range(count):
        assert (assets/f"source{i}.ydd").read_bytes()==payload(i)
    print("PASS",count,"synthetic models, original bytes, compact index and rebuilt paths",round(time.monotonic()-started,2),flush=True)


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe",type=Path)
    parser.add_argument("--models",type=int,default=1000)
    args=parser.parse_args()
    with tempfile.TemporaryDirectory(dir=Path("target").resolve(),prefix="compact-") as folder:
        run(args.exe.resolve(strict=True),Path(folder),args.models)
