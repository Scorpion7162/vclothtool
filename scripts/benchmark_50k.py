"""Windows full-scale MCP audit using independent copies of three real hat assets."""
import argparse
import base64
from collections import Counter
import ctypes
from ctypes import wintypes
import hashlib
import json
import os
import shutil
import subprocess
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from benchmark_resource import Counters, memory

N = 50_000
LABELS = [*'abcdefghijklmnopqrstuvwxyz', 'aa', 'ab']
io_counters = ctypes.WinDLL('kernel32', use_last_error=True).GetProcessIoCounters
io_counters.argtypes = [wintypes.HANDLE, ctypes.POINTER(ctypes.c_ulonglong)]
io_counters.restype = wintypes.BOOL


def call(exe, tool, **args):
    packet = json.dumps(dict(jsonrpc="2.0", id=1, method="tools/call",
                             params=dict(name=tool, arguments=args))) + "\n"
    print('Starting', tool, args.get('offset', ''), flush=True)
    start = time.perf_counter()
    with subprocess.Popen([exe, '--mcp'], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE) as proc:
        out, err = proc.communicate(packet.encode())
        elapsed = time.perf_counter() - start
        stats = Counters()
        stats.cb = ctypes.sizeof(stats)
        if not memory(int(proc._handle), ctypes.byref(stats), stats.cb):
            raise ctypes.WinError(ctypes.get_last_error())
        print(tool, elapsed, 's', round(stats.peak / 1048576, 2), 'MiB', flush=True)
        io = (ctypes.c_ulonglong * 6)()
        if io_counters(int(proc._handle), io):
            print('OS read/write bytes', io[3], io[4], flush=True)
        if os.environ.get('VCLOTH_PROFILE'):
            print(err.decode(errors='replace'), flush=True)
        if proc.returncode:
            raise RuntimeError(err[:500])
    result = json.loads(out)['result']
    if result.get('isError'):
        raise ValueError(str(result)[:500])
    return result['content'][0]


def generate(root, fixture):
    models = sorted(fixture.rglob('*.ydd'))
    textures = sorted(fixture.rglob('*.ytd'))
    assert len(models) == len(textures) == 3
    pairs = [(m.read_bytes(), t.read_bytes()) for m, t in zip(models, textures)]
    assert all(b.startswith(b'RSC7') for pair in pairs for b in pair)
    size = sum(len(pairs[i % 3][0]) + len(LABELS) * len(pairs[i % 3][1]) for i in range(N))
    print('Payload bytes', size, 'scratch', root, flush=True)
    if shutil.disk_usage(root).free < size + 30 * 1024**3:
        raise RuntimeError('Insufficient free scratch space')
    assets = root / 'pack.vcloth.assets'
    assets.mkdir()

    def group(g):
        folder = assets / str(g)
        folder.mkdir()
        rows = []
        for i in range(g * 20, g * 20 + 20):
            model, texture = pairs[i % 3]
            name = f'p_head_{i % 20:03d}'
            files = [name + '.ydd', *[f'p_head_diff_{i % 20:03d}_{label}.ytd' for label in LABELS]]
            for j, filename in enumerate(files):
                data = texture if j else model
                with (folder / filename).open('xb') as f:
                    if f.write(data) != len(data):
                        raise IOError(filename)
            paths = [str(Path(assets.name) / str(g) / f) for f in files]
            rows.append(dict(gender='female', slot='p_head', index=i % 20, tags=[],
                             source_group=f'group_{g:04d}', model=paths[0], textures=paths[1:],
                             alternates=[], suffix='', physics=None))
        return rows

    start = time.perf_counter()
    project = root / 'pack.vcloth'
    with project.open('x', encoding='utf8') as stream, ThreadPoolExecutor(8) as pool:
        stream.write('{"addon":true,"female":true,"items":[')
        for g, rows in enumerate(pool.map(group, range(N // 20))):
            if g:
                stream.write(',')
            stream.write(json.dumps(rows)[1:-1])
            if g % 100 == 99 or g == 0:
                print('Created', (g+1)*20, 'models in', round(time.perf_counter()-start, 2), 's', flush=True)
        stream.write(']}')
    print('Manifest bytes', project.stat().st_size, flush=True)
    return str(project)


def measure(exe, project):
    for offset in [0, N//2, N-50]:
        page = json.loads(call(exe, 'inspect_project', project=project, offset=offset, limit=50)['text'])
        assert page['item_count'] == N and len(page['items']) == 50
        assert all(len(row['textures']) == 28 for row in page['items'])
    image = call(exe, 'preview_item', project=project, item=N-1, width=512, height=512)
    assert base64.b64decode(image['data']).startswith(b'\x89PNG')
    audit = json.loads(call(exe, 'check_project', project=project, limit=50)['text'])
    print({k: v for k, v in audit.items() if k != 'findings'}, flush=True)
    print('Examples', sorted({f['detail'] for f in audit['findings']})[:6], flush=True)
    assert audit['valid'] and audit['errors'] == 0


def workflow(exe, root, fixture):
    if shutil.disk_usage(root).free < 150 * 1024**3:
        raise RuntimeError('Insufficient space for independent import, revision and export')
    generate(root, fixture)
    source = root / 'pack.vcloth.assets'
    imported = json.loads(call(exe, 'import_project', source=str(source), gender='female',
                               addon=True, destination=str(root / 'managed'))['text'])
    print('Imported', imported['count'], 'warnings', len(imported['warnings']), flush=True)
    assert imported['count'] == N and not imported['warnings']
    source.rename(root / 'offline')
    original = Path(imported['project'])
    before = hashlib.sha256(original.read_bytes()).digest()
    edited = json.loads(call(exe, 'edit_project', project=str(original), item=N-1, move_to=0,
                             tags=['moved'], destination=str(root / 'revision'))['text'])
    assert before == hashlib.sha256(original.read_bytes()).digest()
    original.parent.rename(root / 'previous')
    project = edited['project']
    page = json.loads(call(exe, 'inspect_project', project=project, offset=0, limit=1)['text'])
    assert page['item_count'] == N and page['items'][0]['tags'] == ['moved']
    for folder in ('previous', 'revision'):
        counts = Counter(Path(f).suffix for _, _, files in os.walk(root / folder) for f in files)
        print(folder, counts, flush=True)
    built = json.loads(call(exe, 'build_project', project=project, output=str(root),
                            target='fivem', name='stress', split_collections=True)['text'])
    counts = Counter()
    expected = Counter()
    for ext, repeats in [('.ydd', 2), ('.ytd', 28)]:
        for i, path in enumerate(sorted(fixture.rglob('*' + ext))):
            expected[ext, path.stat().st_size] += len(range(i, N, 3)) * repeats
    sizes = Counter()
    folders = [built['resource']]
    while folders:
        with os.scandir(folders.pop()) as entries:
            for entry in entries:
                if entry.is_dir(follow_symlinks=False):
                    folders.append(entry.path)
                else:
                    ext = os.path.splitext(entry.name)[1]
                    counts[ext] += 1
                    if ext in ('.ydd', '.ytd'):
                        sizes[ext, entry.stat().st_size] += 1
    print('Export', counts, 'warnings', built['warning_count'], flush=True)
    assert counts['.ydd'] == N * 2 and counts['.ytd'] == N * 28
    assert sizes == expected, sizes
    print('Verified file sizes, total asset bytes', sum(s*n for (_, s), n in sizes.items()), flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('exe', type=Path)
    parser.add_argument('fixture', type=Path)
    parser.add_argument('scratch', type=Path)
    parser.add_argument('--workflow', action='store_true', help='Run import, edit and split build')
    args = parser.parse_args()
    if not __debug__:
        raise RuntimeError('Enable assertions')
    with tempfile.TemporaryDirectory(dir=args.scratch, prefix='vcloth-audit-') as folder:
        exe = Path(folder) / 'bench.exe'
        shutil.copyfile(args.exe, exe)
        print('SHA256', hashlib.sha256(exe.read_bytes()).hexdigest(), flush=True)
        if args.workflow:
            workflow(exe, Path(folder), args.fixture)
        else:
            measure(exe, generate(Path(folder), args.fixture))
    print('Scratch removed', flush=True)
