"""Compare VCL6 shared-memory delivery with keyed Direct3D surface delivery.

Run after cargo test --no-run. Pass TEST_BINARY PREVIOUS_WORKER CURRENT_WORKER.
The client uses the same synthetic mesh and timer for all three paths.
For equal-path comparisons use --direct-pairs OLD_TEST OLD_WORKER NEW_TEST NEW_WORKER.
Pass the same test twice to isolate worker changes.
"""
import os
from pathlib import Path
import re
import statistics
import subprocess
import sys
import tempfile
from compare_gpu_worker import bench


def measure(test, worker, fixture, direct):
    env = dict(os.environ, VCLOTH_WORKER_EXE=str(worker.resolve()),
               VCLOTH_BENCH_FRAME=str(fixture))
    env.pop("VCLOTH_BENCH_BUFFERED", None)
    if not direct:
        env["VCLOTH_BENCH_BUFFERED"] = "1"
    result = subprocess.run([test.resolve(), "--ignored", "hardware_direct_surface",
                             "--nocapture", "--test-threads=1"], env=env,
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                            timeout=120)
    log = result.stdout.decode("utf8", errors="replace")
    rows = re.findall(r"(?:buffered|direct) (\d+x\d+) median (\S+) p95 (\S+)", log)
    if result.returncode or len(rows) != 5:
        raise RuntimeError(log)

    def ms(value):
        for unit, scale in [("ms", 1), ("µs", .001), ("ns", .000001), ("s", 1000)]:
            if value.endswith(unit):
                return float(value[:-len(unit)]) * scale
        raise ValueError(value)
    return {size: (ms(median), ms(p95)) for size, median, p95 in rows}


def direct_pairs(old_test, old_worker, new_test, new_worker):
    # Alternate order to reduce bias from startup, driver caches and clock changes.
    modes = [("before", old_test, old_worker), ("after", new_test, new_worker)]
    runs = {}
    with tempfile.TemporaryDirectory() as folder:
        fixture = Path(folder) / "grid.vcl"
        fixture.write_bytes(bench(None, b"VCL6"))
        for mode, test, worker in (modes + modes[::-1]) * 5:
            for size, pair in measure(test, worker, fixture, True).items():
                runs.setdefault((size, mode), []).append(pair)
    print("size,mode,median_ms,p95_ms")
    for (size, mode), samples in sorted(runs.items()):
        medians, tails = zip(*samples)
        print(size, mode, f"{statistics.median(medians):.5f}",
              f"{statistics.median(tails):.5f}", sep=",")


def main(test, previous, current):
    modes = [("previous", previous, False), ("direct", current, True),
             ("fallback", current, False)]
    runs = {}
    with tempfile.TemporaryDirectory() as folder:
        fixture = Path(folder) / "grid.vcl"
        fixture.write_bytes(bench(None, b"VCL6"))
        for i in range(3):
            for mode, worker, direct in modes[i:] + modes[:i]:
                data = measure(test, worker, fixture, direct)
                for size, pair in data.items():
                    runs.setdefault((size, mode), []).append(pair)
    print("size,mode,median_ms,p95_ms,run1_ms,run2_ms,run3_ms")
    for (size, mode), samples in runs.items():
        medians, tails = zip(*samples)
        print(size, mode, *(f"{v:.4f}" for v in
              (statistics.median(medians), statistics.median(tails), *medians)), sep=",")


if __name__ == "__main__":
    if sys.argv[1:2] == ["--direct-pairs"]:
        direct_pairs(*map(Path, sys.argv[2:]))
    else:
        main(*map(Path, sys.argv[1:]))
