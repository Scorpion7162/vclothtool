"""Windows 12k FiveM audit. Run from the repository root after cargo build --release."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import tempfile
import zipfile

import benchmark_50k as benchmark


def fingerprint(entries):
    files = {}
    for name, data in entries:
        if name in files:
            raise ValueError(f"Duplicate output {name}")
        files[name] = hashlib.sha256(data).hexdigest()
    return hashlib.sha256(json.dumps(files, sort_keys=True).encode()).hexdigest()


def run():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, default=Path("target/release/vclothtool.exe"))
    parser.add_argument("--parity", action="store_true",
                        help="Hash every folder and ZIP entry with the same resource name outside timed requests")
    parser.add_argument("--folder-runs", type=int, choices=range(1, 11), default=2)
    parser.add_argument("--profile", action="store_true")
    parser.add_argument("--distinct-bytes", action="store_true",
                        help="Append distinct trailing bytes to force cache misses without changing decoded geometry")
    parser.add_argument("--textures", type=int, choices=range(1, 27), default=1)
    args = parser.parse_args()
    if args.profile:
        os.environ["VCLOTH_PROFILE"] = "1"
    exe = args.exe.resolve(strict=True)
    fixture = Path("target/compare-hats")
    print("Release", hashlib.sha256(exe.read_bytes()).hexdigest(), flush=True)
    benchmark.N = 12_000
    benchmark.LABELS = benchmark.LABELS[:args.textures]
    with tempfile.TemporaryDirectory(dir=Path("target").resolve()) as directory:
        root = Path(directory)
        project = benchmark.generate(root, fixture)
        if args.distinct_bytes:
            for i, path in enumerate(sorted(root.rglob("*.y??"))):
                with path.open("ab") as f:
                    f.write(i.to_bytes(8, "little"))
        print("Measured input bytes", sum(p.stat().st_size for p in root.rglob("*.y??")))
        expected = [benchmark.N, benchmark.N * args.textures]
        audit = json.loads(benchmark.call(exe, "check_project", project=project, limit=50)["text"])
        expected_warnings = 0 if args.distinct_bytes else benchmark.N - 3
        if not audit["valid"] or audit["errors"] or audit["warnings"] != expected_warnings:
            raise ValueError(f"Unexpected findings: {audit['errors']} errors, {audit['warnings']} warnings")
        baseline = None
        for i in range(args.folder_runs):
            name = f"bench{i}"
            output = root / name
            output.mkdir()
            resource = "speed" if args.parity else name
            benchmark.call(exe, "build_project", project=project, output=str(output), name=resource)
            folder = output / resource
            counts = [sum(1 for _ in folder.rglob(ext)) for ext in ("*.ydd", "*.ytd")]
            print("Folder counts", counts, flush=True)
            if counts != expected:
                raise ValueError(counts)
            if args.parity:
                digest = fingerprint((p.relative_to(folder).as_posix(), p.read_bytes())
                                     for p in folder.rglob("*") if p.is_file())
                print("Folder digest", digest, flush=True)
                if baseline is not None and baseline != digest:
                    raise ValueError("Folder outputs differ")
                baseline = digest
        archive = root / "bench.zip"
        benchmark.call(exe, "export_resource_zip", project=project, name="speed" if args.parity else "bench",
                       destination=str(archive))
        with zipfile.ZipFile(archive) as z:
            counts = [sum(n.endswith(ext) for n in z.namelist()) for ext in (".ydd", ".ytd")]
            if args.parity:
                digest = fingerprint((info.filename, z.read(info)) for info in z.infolist())
                print("ZIP contents digest", digest, flush=True)
                if digest != baseline:
                    raise ValueError("Folder and ZIP outputs differ")
            bad = None if args.parity else z.testzip()
            print("ZIP counts", counts, "first bad entry", bad)
            if counts != expected or bad is not None:
                raise ValueError((counts, bad))


if __name__ == "__main__":
    run()
