"""Compare two single export requests with the two-frame staging pipeline."""
import mmap
import os
from pathlib import Path
import statistics
import struct
import subprocess
import sys
import time
import uuid

from compare_gpu_worker import bench


def measure(exe, samples, paired, shared):
    size = 512 * 512 * 4
    full = bench(None, b"VCL6", (512, 512, samples))
    repeat = full[:-(1024 * 1024 * 4 + 12)] + struct.pack("<III", 0, 1024, 1024)
    name = "Local\\vcloth-" + str(uuid.uuid4())
    env = os.environ.copy()
    env.pop("VCLOTH_FRAME_MAP", None)
    if shared:
        env["VCLOTH_FRAME_MAP"] = name
    with mmap.mmap(-1, 2048 * 2048 * 4, tagname=name) as view, subprocess.Popen(
        [Path(exe).resolve(), "--render-worker"], env=env,
        stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        creationflags=subprocess.CREATE_NO_WINDOW
    ) as proc:
        def request(data, frames):
            proc.stdin.write(data)
            proc.stdin.flush()
            magic, kind, length, count = struct.unpack("<4sIII", proc.stdout.read(16))
            label = proc.stdout.read(length).decode()
            assert magic == b"VCR3" and kind == (2 if shared else 0), label
            assert count == size * frames
            return view[:count] if shared else proc.stdout.read(count)

        reference = request(b"D" + full, 1)
        assert reference[(256 * 512 + 256) * 4 + 3] == 255
        single = b"D" + repeat
        pair = b"P" + single + repeat
        times = []
        for i in range(35):
            start = time.perf_counter()
            if paired:
                data = request(pair, 2)
            else:
                a = request(single, 1)
                b = request(single, 1)
            elapsed = (time.perf_counter() - start) * 1000
            if i >= 5:
                times.append(elapsed)
            assert (data == reference * 2) if paired else (a == b == reference)
        proc.stdin.close()
        assert proc.wait(timeout=10) == 0
        return reference, statistics.median(times)


if __name__ == "__main__":
    for ms in (1, 4):
        old, before = measure(sys.argv[1], ms, False, True)
        single, after = measure(sys.argv[2], ms, False, True)
        batch, paired = measure(sys.argv[2], ms, True, True)
        pipe, _ = measure(sys.argv[2], ms, True, False)
        assert old == single == batch == pipe
        print(f"{ms}x pair ms previous={before:.3f} current_single={after:.3f} current_pair={paired:.3f}")
