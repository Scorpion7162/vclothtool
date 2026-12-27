"""Compare cold Direct3D worker renders using one release test binary and a real YDD."""
import argparse
import os
from pathlib import Path
import re
from statistics import median
import subprocess

parser = argparse.ArgumentParser()
parser.add_argument("harness", type=Path)
parser.add_argument("model", type=Path)
parser.add_argument("workers", type=Path, nargs="+")
parser.add_argument("--runs", type=int, default=3)
args = parser.parse_args()
samples = {worker: [] for worker in args.workers}
for run in range(args.runs):
    for worker in args.workers[::1 if run % 2 == 0 else -1]:
        env = dict(os.environ, VCLOTH_WORKER_EXE=str(worker.resolve(strict=True)),
                   VCLOTH_REPLACE_SAMPLE=str(args.model.resolve(strict=True)))
        result = subprocess.run([args.harness, "--ignored", "--exact",
                                 "acceptance::hardware_gpu_recovery", "--nocapture"],
                                env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                timeout=60, encoding="utf8", errors="replace")
        match = re.search(r"Recovered on GPU .*? (\d+) ms", result.stdout)
        if result.returncode or not match:
            raise RuntimeError(result.stdout)
        samples[worker].append(int(match[1]))
for worker, times in samples.items():
    print(f"{worker.name}  median {median(times)} ms  samples {times}")
