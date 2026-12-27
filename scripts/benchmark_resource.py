"""Measure fresh Windows MCP processes on one unchanged FiveM add-on folder."""
import argparse
import base64
from collections import Counter
import ctypes as c
from ctypes import wintypes as w
import hashlib
import json
from pathlib import Path
import statistics
import subprocess
import tempfile
import time


class Counters(c.Structure):
    _fields_ = [('cb', w.DWORD), ('faults', w.DWORD), ('peak', c.c_size_t),
                ('remaining', c.c_size_t * 7)]


memory = c.WinDLL('psapi', use_last_error=True).GetProcessMemoryInfo
memory.argtypes = [w.HANDLE, c.POINTER(Counters), w.DWORD]
memory.restype = w.BOOL


def assets(root):
    return Counter((p.suffix.lower(), hashlib.sha256(p.read_bytes()).hexdigest())
                   for p in root.rglob('*') if p.suffix.lower() in ('.ydd', '.ytd'))


def trial(exe, source, work, expected):
    samples = {}

    def call(tool, **arguments):
        packet = (json.dumps(dict(jsonrpc='2.0', id=1, method='tools/call',
                  params=dict(name=tool, arguments=arguments)))+'\n').encode()
        start = time.perf_counter()
        with subprocess.Popen([exe, '--mcp'], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE) as proc:
            try:
                output, errors = proc.communicate(packet, timeout=300)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.communicate()
                raise
            elapsed = time.perf_counter()-start
            assert proc.returncode == 0, errors[:500]
            stats = Counters()
            stats.cb = c.sizeof(stats)
            if not memory(int(proc._handle), c.byref(stats), stats.cb):
                raise c.WinError(c.get_last_error())
            samples[tool] = (round(elapsed*1000, 2), round(stats.peak/1048576, 2))
        result = json.loads(output)['result']
        assert not result.get('isError'), str(result)[:500]
        return result['content'][0]

    imported = work/'imported'
    call('import_project', source=str(source), destination=str(imported), gender='female', addon=True)
    project, = imported.glob('*.vcloth')
    assert assets(imported) == expected
    edited = work/'edited'
    call('edit_project', project=str(project), destination=str(edited), item=0, tags=['timed'])
    revision, = edited.glob('*.vcloth')
    assert 'timed' in json.loads(revision.read_bytes())['items'][0]['tags']
    preview = call('preview_item', project=str(revision), item=0, width=512, height=512)
    image = base64.b64decode(preview['data'], validate=True)
    assert image.startswith(b'\x89PNG\r\n\x1a\n') and len(image) > 2048
    call('build_project', project=str(revision), output=str(work), name='timed')
    assert (work/'timed'/'fxmanifest.lua').is_file()
    assert assets(work/'timed') == expected
    return samples


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source', type=Path)
    parser.add_argument('executables', type=Path, nargs='+')
    parser.add_argument('--runs', type=int, default=3)
    args = parser.parse_args()
    expected = assets(args.source)
    assert expected and args.runs > 0
    print('Asset counts', Counter(ext for ext, digest in expected.elements()))
    results = {exe: [] for exe in args.executables}
    for n in range(args.runs):
        for exe in args.executables[::1 if n % 2 == 0 else -1]:
            with tempfile.TemporaryDirectory() as folder:
                result = trial(exe.resolve(), args.source.resolve(), Path(folder), expected)
            print(exe.name, n+1, result, flush=True)
            results[exe].append(result)
    assert assets(args.source) == expected
    for exe, runs in results.items():
        print(hashlib.sha256(exe.read_bytes()).hexdigest()[:8], 'median ms / max working set MiB')
        for tool in runs[0]:
            print(tool, statistics.median(r[tool][0] for r in runs), max(r[tool][1] for r in runs))
