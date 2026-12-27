"""Offline Windows packaged MCP soak. Run with py scripts/test_soak.py (requires Pillow)."""
import argparse
import base64
import ctypes as ct
from ctypes import wintypes as win
import hashlib
import io
import json
import logging
import os
from pathlib import Path
import shutil
from statistics import median
import subprocess
import tempfile
import threading
import time

from PIL import Image


TARGET = Path(__file__).resolve().parents[1] / "target"
DURATION = 3 * 3600
INTERVAL = 15
MIB = 1024 ** 2


class Counters(ct.Structure):
    _fields_ = [("cb", win.DWORD), ("PageFaultCount", win.DWORD)] + [
        (name, ct.c_size_t) for name in (
            "PeakWorkingSetSize", "WorkingSetSize", "QuotaPeakPagedPoolUsage",
            "QuotaPagedPoolUsage", "QuotaPeakNonPagedPoolUsage", "QuotaNonPagedPoolUsage",
            "PagefileUsage", "PeakPagefileUsage", "PrivateUsage")]


get_memory = ct.WinDLL("psapi", use_last_error=True).GetProcessMemoryInfo
get_memory.argtypes = [win.HANDLE, ct.POINTER(Counters), win.DWORD]
get_memory.restype = win.BOOL


def private_bytes(process):
    counters = Counters()
    counters.cb = ct.sizeof(counters)
    if not get_memory(int(process._handle), ct.byref(counters), counters.cb):
        raise ct.WinError(ct.get_last_error())
    return counters.PrivateUsage


def snapshot(folder):
    return {p.relative_to(folder): hashlib.sha256(p.read_bytes()).digest()
            for p in folder.rglob("*") if p.is_file()}


def prepare(root):
    projects, originals = {}, {}
    for name, gender, slot, suffix, count in [
        ("rencloth", "female", "lowr", "r", 12), ("rencloth2", "male", "jbib", "u", 4)
    ]:
        source = TARGET / name
        originals[source] = snapshot(source)
        folder = shutil.copytree(source, root / name)
        model, = folder.glob("*.ydd")
        textures = sorted(p.name for p in folder.glob("*.ytd"))
        if len(textures) != count or snapshot(folder) != originals[source]:
            raise ValueError(f"Unexpected fixture or copy mismatch in {name}")
        item = dict(gender=gender, slot=slot, index=0, suffix=suffix,
                    model=model.name, textures=textures)
        project = folder / "soak.vcloth"
        project.write_text(json.dumps(dict(addon=True, items=[item])), encoding="utf8")
        projects[project] = count
        originals[folder] = snapshot(folder)
    return projects, originals


def call(process, number, project, name, **options):
    params = dict(name=name, arguments=dict(project=str(project), **options))
    msg = dict(jsonrpc="2.0", id=number, method="tools/call", params=params)
    try:
        process.stdin.write((json.dumps(msg) + "\n").encode())
        process.stdin.flush()
        line = process.stdout.readline()
        if not line:
            raise EOFError("MCP closed stdout before replying")
        reply = json.loads(line)
    except (OSError, EOFError, ValueError):
        logging.error("MCP request failed pid=%d id=%d method=%s project=%s options=%s",
                      process.pid, number, name, project, options)
        raise
    if reply.get("id") != number or "error" in reply or reply["result"].get("isError"):
        raise RuntimeError(f"{project} {name} {number}: {str(reply)[:500]}")
    return reply["result"]["content"][0]


def render_hash(entry):
    with Image.open(io.BytesIO(base64.b64decode(entry["data"], validate=True))) as png:
        if png.format != "PNG" or png.size != (256, 256):
            raise ValueError("Unexpected render format or size")
        image = png.convert("RGBA")
        if image.getchannel("A").getextrema() != (0, 255):
            raise ValueError("Missing opaque garment or transparent background")
        return hashlib.sha256(image.tobytes()).digest()


def exercise(process, projects, burst):
    frames, audits, samples = {}, {}, []
    start = time.monotonic()
    cycle = 0
    while True:
        # Bound blocked pipe reads even if the server stops replying.
        def timeout():
            logging.error("MCP watchdog elapsed after 90 s pid=%d cycle=%d", process.pid, cycle + 1)
            process.kill()
        watchdog = threading.Timer(90, timeout)
        watchdog.start()
        try:
            for i, (project, count) in enumerate(projects.items()):
                variation = cycle % count
                number = 4 * cycle + 2 * i + 1
                entry = call(process, number, project, "preview_item", item=0,
                             texture=variation, width=256, height=256)
                digest = render_hash(entry)
                if frames.setdefault((project, variation), digest) != digest:
                    raise ValueError(f"Render changed for {project} texture {variation}")
                audit = json.loads(call(process, number + 1, project, "check_project",
                                        refresh=True)["text"])
                if not audit["valid"] or audit["errors"]:
                    raise ValueError(str(audit)[:1000])
                if audits.setdefault(project.parent.name, audit["warnings"]) != audit["warnings"]:
                    raise ValueError(f"Warning count changed for {project}")
        finally:
            watchdog.cancel()
            watchdog.join()
        cycle += 1
        elapsed = time.monotonic() - start
        usage = private_bytes(process)
        samples.append((elapsed, usage))
        logging.info("elapsed=%.3fs cycles=%d renders=%d validations=%d private_bytes=%d",
                     elapsed, cycle, cycle * 2, cycle * 2, usage)
        if (cycle >= 1000 if burst else elapsed >= DURATION):
            break
        if not burst:
            time.sleep(min(INTERVAL, DURATION - elapsed))

    # Burst tests compare equal cycle counts. The long soak uses ten-minute windows.
    if burst:
        baseline = median(b for _, b in samples[100:200])
        final = median(b for _, b in samples[-100:])
    else:
        baseline = median(b for t, b in samples if 600 <= t < 1200)
        final = median(b for t, b in samples if t >= DURATION - 600)
    peak = max(b for _, b in samples)
    logging.info("baseline=%.2f MiB final=%.2f MiB growth=%.2f MiB peak=%.2f MiB "
                 "texture_cases=%d unique_frames=%d warnings=%s", baseline / MIB,
                 final / MIB, (final - baseline) / MIB, peak / MIB, len(frames),
                 len(set(frames.values())), audits)
    if final - baseline > 32 * MIB or peak - baseline > 128 * MIB:
        raise RuntimeError("Possible leak: median growth >32 MiB or sampled peak >128 MiB above baseline")
    if len(frames) != sum(projects.values()):
        raise RuntimeError("Not all texture variations were rendered")
    if not burst and cycle < DURATION / INTERVAL * 0.95:
        raise RuntimeError("Insufficient coverage, check for sleep or slow calls")


def run_session(proc, stderr, projects, burst):
    # Popen.__exit__ can flush a broken pipe a second time and hide the
    # original exception. Close it explicitly, after the child has exited.
    logging.info("MCP pid=%d", proc.pid)
    try:
        exercise(proc, projects, burst)
        proc.stdin.close()
        if proc.wait(timeout=30):
            raise RuntimeError(f"MCP exit {proc.returncode}")
        proc.stdout.close()
    except BaseException:
        try:
            try:
                code = proc.wait(timeout=1)
            except subprocess.TimeoutExpired:
                logging.error("MCP still running after failure, stopping pid=%d", proc.pid)
                proc.kill()
                code = proc.wait(timeout=10)
            end = stderr.seek(0, os.SEEK_END)
            stderr.seek(max(0, end - 8192))
            logging.error("MCP pid=%d exit=%d (0x%08X) stderr tail=%r",
                          proc.pid, code, code & 0xffffffff, stderr.read().decode("utf8", "replace"))
        except Exception:
            logging.exception("MCP failure diagnostics unavailable")
        for stream in (proc.stdin, proc.stdout):
            try:
                stream.close()
            except OSError as error:
                logging.warning("MCP pipe cleanup failed: %s", error)
        raise


def verify_sources(originals):
    changed = [str(folder) for folder, before in originals.items() if snapshot(folder) != before]
    if changed:
        raise RuntimeError(f"Sources changed: {changed}")
    logging.info("SHA-256 verified originals, copies and projects unchanged")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", nargs="?", type=Path, default=TARGET.parent / "dist/vClothTool.exe")
    parser.add_argument("--burst", action="store_true", help="Run 1,000 continuous cycles instead of the three-hour soak")
    args = parser.parse_args()
    exe = args.exe.resolve(strict=True)
    mode = "burst" if args.burst else "soak"
    logfile = TARGET / f"{exe.stem}-{mode}-{os.getpid()}.log"
    print(logfile, flush=True)
    logging.basicConfig(filename=logfile, level=logging.INFO,
                        format="%(asctime)s %(levelname)s %(message)s")
    logging.info("START mode=%s exe=%s sha256=%s", mode, exe, hashlib.sha256(exe.read_bytes()).hexdigest())
    with tempfile.TemporaryDirectory(dir=TARGET) as tmp:
        root = Path(tmp)
        local = root / "local"
        local.mkdir()
        projects, originals = prepare(root)
        try:
            # A file cannot fill a pipe buffer while the test waits for an RPC.
            with tempfile.TemporaryFile(dir=root) as stderr:
                proc = subprocess.Popen([str(exe), "--mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        stderr=stderr, env=dict(os.environ, LOCALAPPDATA=str(local)), cwd=root,
                                        creationflags=subprocess.CREATE_NO_WINDOW | subprocess.BELOW_NORMAL_PRIORITY_CLASS)
                run_session(proc, stderr, projects, args.burst)
        except BaseException:
            try:
                verify_sources(originals)
            except Exception:
                logging.exception("Source verification also failed")
            raise
        verify_sources(originals)
    logging.info("PASS")


if __name__ == "__main__":
    try:
        main()
    except BaseException:
        logging.exception("FAIL")
        raise
