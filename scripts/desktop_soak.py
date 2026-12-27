"""Desktop companion to test_soak. Called from the isolated first-visits fixture."""
import ctypes as ct
from ctypes import wintypes as win
import hashlib
import json
import os
from pathlib import Path
import re
from statistics import median
import subprocess
import threading
import time

from test_soak import Counters, get_memory, MIB, DURATION

kernel = ct.WinDLL("kernel32", use_last_error=True)
kernel.OpenProcess.restype = win.HANDLE
user = ct.WinDLL("user32", use_last_error=True)
user.SendMessageTimeoutW.argtypes = (win.HWND, win.UINT, win.WPARAM, win.LPARAM,
                                     win.UINT, win.UINT, ct.POINTER(ct.c_size_t))
user.SendMessageTimeoutW.restype = win.LPARAM


def monitor(stop, hwnd, editor, worker, delays, failures):
    """Bound synchronous PrintWindow calls as well as slow navigation cycles."""
    deadline = time.monotonic() + 45
    result = ct.c_size_t()
    while not stop.is_set():
        sent = time.monotonic()
        # WM_NULL, SMTO_ABORTIFHUNG. The editor runs on another UI thread.
        ok = user.SendMessageTimeoutW(hwnd, 0, 0, 0, 2, 1000, ct.byref(result))
        now = time.monotonic()
        delays.append((now - sent) * 1000)
        if not ok or now >= deadline:
            failures.append("Editor unresponsive" if not ok else "Desktop cycle exceeded 45 s")
            # Never kill by name or enumerate unrelated processes. These handles
            # refer to the fixture's own Popen and its original render child.
            for handle in (editor, worker):
                if kernel.WaitForSingleObject(handle, 0) == 258:
                    kernel.TerminateProcess(handle, 1)
            return
        stop.wait(.02)


def navigate(profile, sequence, frames, key, centre, diff):
    times = []
    draws = 0
    for index, vk in sequence:
        # Earlier draws (including validation and the previous switch) cannot
        # satisfy this check. The reference image identifies the selected row.
        profile.seek(0, 2)
        key(vk)
        sent = time.monotonic()
        while diff(centre(), frames[index]) >= 100:
            if time.monotonic() - sent > 3:
                raise AssertionError(("Wrong desktop preview", index))
            time.sleep(.01)
        elapsed = time.monotonic() - sent
        if elapsed > 3:
            raise AssertionError(("Late desktop preview", index, elapsed))
        times.append(elapsed * 1000)
        time.sleep(.06)
        renders = [line for line in profile.readlines()
                   if re.match(rb"viewport [0-9]+x[0-9]+ moving=", line)]
        if not any(b"moving=false" in line for line in renders) or any(
                b" GPU " not in line for line in renders):
            raise AssertionError(("Missing GPU still for switch", index, renders[-3:]))
        draws += len(renders)
    time.sleep(.25)
    assert diff(centre(), frames[0]) < 100
    return times, draws


def usage(handle):
    if kernel.WaitForSingleObject(handle, 0) != 258:
        raise RuntimeError("Editor or original render worker exited during navigation")
    counters, handles = Counters(), win.DWORD()
    counters.cb = ct.sizeof(counters)
    if not (get_memory(handle, ct.byref(counters), counters.cb)
            and kernel.GetProcessHandleCount(handle, ct.byref(handles))):
        raise ct.WinError(ct.get_last_error())
    return counters.PrivateUsage / MIB, handles.value


def summarise(samples, duration, trial=False):
    # Compare fixed windows at the same point in the navigation cycle.
    first = [row for row in samples if 600 <= row[0] < 1200]
    last = [row for row in samples if row[0] >= duration - 600]
    if trial:
        assert len(samples) == 20
        first, last = samples[:5], samples[-5:]
    elif len(first) < 18 or len(last) < 18 or len(samples) < duration / 30 * .95:
        raise RuntimeError("Insufficient desktop coverage, check for sleep or stalled cycles")
    result = {}
    for i, name in enumerate(("editor_mib", "editor_handles", "worker_mib", "worker_handles"), 1):
        base = median(row[i] for row in first)
        growth = median(row[i] for row in last) - base
        peak = max(row[i] for row in samples)
        result[name] = dict(baseline=base, growth=growth, peak=peak)
        if growth > (32 if name.endswith("mib") else 16) or peak - base > 128:
            raise RuntimeError(f"Possible resource leak in {name}: {result[name]}")
    return result


def exercise(process, hwnd, exe, trace, project, frames, key, centre, diff, validate, trial,
             close):
    assert os.environ["VCLOTH_TEST_DESKTOP"].startswith("vcloth-test-")
    assert len(frames) == 13
    assets = [project, *project.parent.glob("*.ydd"), *project.parent.glob("*.ytd")]
    def fingerprints():
        return {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in assets}

    initial = fingerprints()
    pid = int(subprocess.check_output([
        "powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
        f"""Get-CimInstance Win32_Process -Filter 'ParentProcessId = {process.pid}' |
            Where-Object CommandLine -Match '--render-worker$' | Select-Object -ExpandProperty ProcessId"""
    ], timeout=20, creationflags=subprocess.CREATE_NO_WINDOW))
    editor = win.HANDLE(int(process._handle))
    worker = win.HANDLE(kernel.OpenProcess(0x100000 | 0x400 | 0x10 | 1, False, pid))
    if not worker:
        raise ct.WinError(ct.get_last_error())
    log = Path("target") / f"desktop-soak-{process.pid}-{time.time_ns()}.jsonl"
    sequence = [(i, 0x28) for i in range(1, 13)] + [(i, 0x26) for i in range(11, -1, -1)]
    samples = []
    try:
        with log.open("x", encoding="utf8", buffering=1) as out, trace.open("rb") as profile:
            def record(**data):
                print(json.dumps(data), file=out)
            record(editor=process.pid, worker=pid, sha256=hashlib.sha256(exe.read_bytes()).hexdigest(),
                   trial=trial, assets=initial)
            start = time.monotonic()
            while True:
                delays, failures = [], []
                stop = threading.Event()
                observer = threading.Thread(target=monitor,
                    args=(stop, hwnd, editor, worker, delays, failures))
                observer.start()
                try:
                    checked = len(samples) % 4 == 0
                    if checked:
                        validate()
                    times, draws = navigate(profile, sequence, frames, key, centre, diff)
                finally:
                    stop.set()
                    observer.join()
                    if failures or not delays:
                        error = failures[0] if failures else "Missing UI probes"
                        record(passed=False, cycle=len(samples)+1, error=error)
                        raise RuntimeError(error)
                elapsed = time.monotonic() - start
                samples.append((elapsed, *usage(editor), *usage(worker)))
                record(cycle=len(samples), elapsed=elapsed, resources=samples[-1][1:],
                       validated=checked, switches=len(times), max_switch_ms=max(times),
                       median_switch_ms=median(times), draws=draws, ui_samples=len(delays),
                       ui_p95_ms=sorted(delays)[(len(delays)*95-1)//100], ui_max_ms=max(delays))
                if max(samples[-1][1], samples[-1][3]) > 3072:
                    raise RuntimeError("Private memory exceeded 3 GiB for the 13-garment fixture")
                if (len(samples) >= 20 if trial else elapsed >= DURATION):
                    break
                if not trial:
                    time.sleep(max(0, min(DURATION, len(samples)*30) - elapsed))
            summary = summarise(samples, DURATION, trial)
            close()
            if kernel.WaitForSingleObject(worker, 10000) != 0:
                raise RuntimeError("The original render worker did not exit with the editor")
            assert fingerprints() == initial, "Navigation modified project or assets"
            record(passed=True, switches=len(samples)*len(sequence), summary=summary)
            print("Desktop trial" if trial else "Desktop soak", log, samples[0], samples[-1], summary)
    finally:
        kernel.CloseHandle(worker)
