"""Real native Durty export/package regression. Usage: script APPLICATION.exe [--desktop]."""
import argparse
from collections import Counter
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from file_snapshot import digest

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('exe', type=Path)
parser.add_argument('--desktop', action='store_true')
args = parser.parse_args()
exe = args.exe.resolve()
fixture = Path(__file__).resolve().parents[1] / 'target/durty-native-export'
sources = [fixture / 'export/jj.dctexport', fixture / 'export/single.dctpackage']
assets = fixture / 'clothproject_jj/data'
assert exe.is_file() and assets.is_dir()
assert all(source.is_file() for source in [*sources, fixture / 'single.dctproj'])


def call(tool, reject=False, **arguments):
    request = dict(jsonrpc='2.0', id=1, method='tools/call',
                   params=dict(name=tool, arguments=arguments))
    response = json.loads(subprocess.check_output(
        [str(exe), '--mcp'], input=(json.dumps(request) + '\n').encode(), timeout=180))
    assert 'error' not in response, response
    result = response['result']
    if reject:
        assert result.get("isError"),result
        return result['content'][0]['text']
    assert not result.get('isError'), result
    return json.loads(result['content'][0]['text'])


def verify(project, inspection):
    data = json.loads(project.read_text(encoding='utf-8'))
    assert len(data['items']) == inspection['garments'] > 0
    originals = {digest(path) for path in assets.rglob('*') if path.is_file()}
    for item, entry in zip(data['items'], inspection['garments_page']):
        assert item['index'] == entry['position']
        assert item['slot'] == entry['slot'] and item['gender'] == entry['gender']
        assert item.get('durty_origin'), item
        for leaf in [item['model'], *item['textures']]:
            assert digest(project.parent / leaf) in originals, leaf
    return data


# The retained native save has one garment followed by a tattoo. A
# filtered artwork-only page must keep the original source index.
def inspect_mixed(**arguments):
    return call('inspect_durty_project', source=str(fixture / 'single.dctproj'),
                include_artwork=True, **arguments)


mixed = inspect_mixed(limit=2)
assert 'source_revision' not in mixed
revision = inspect_mixed(include_revision=True, limit=1)['source_revision']
assert len(revision) == 64 and all(c in '0123456789abcdef' for c in revision)
stale = ('1' if revision[0] == '0' else '0') + revision[1:]
assert 'Project changed' in inspect_mixed(reject=True, expected_revision=stale, offset=1, limit=1)
for invalid in [revision[:-1], 'A' * 64, 'g' * 64, 1]:
    inspect_mixed(reject=True, expected_revision=invalid)
inspect_mixed(reject=True, include_revision='true')
assert mixed['garments'] == 1 and mixed['matched'] == 2
assert [row['index'] for row in mixed['garments_page']] == [0, 1]
assert mixed['garments_page'][1]['slot'] == 'Tattoo'
for offset in range(3):
    page = inspect_mixed(offset=offset, limit=1, expected_revision=revision)
    assert page['source_revision'] == revision
    assert page['matched'] == 2
    assert page['garments_page'] == mixed['garments_page'][offset:offset + 1]
    assert page['next_offset'] == (1 if offset == 0 else None)
filtered = inspect_mixed(query='tattoo', limit=1, expected_revision=revision)
assert filtered['source_revision'] == revision
assert filtered['matched'] == 1 and filtered['next_offset'] is None
assert filtered['garments_page'] == mixed['garments_page'][1:]


with tempfile.TemporaryDirectory(prefix='vcloth-native-') as temporary:
    root = Path(temporary)
    inspected = []
    imported = []
    for index, source in enumerate(sources):
        inspection = call('inspect_durty_project', source=str(source), limit=500, include_revision=True)
        assert len(inspection['garments_page']) == inspection['garments']
        inspected.append(inspection)
        destination = root / f'import{index}'
        token = inspection['source_revision']
        wrong = ('1' if token[0] == '0' else '0') + token[1:]
        error = call('import_durty_project', source=str(source), destination=str(destination),
                     expected_revision=wrong, reject=True)
        assert 'Project changed' in error and not destination.exists(), error
        call('import_durty_project', source=str(source), destination=str(destination),
             expected_revision=token, reject_changed=True)
        imported.append(verify(destination / 'pack.vcloth', inspection))
    assert inspected[0]['garments_page'] == inspected[1]['garments_page']
    for first, second in zip(imported[0]['items'], imported[1]['items']):
        for key in ('index', 'slot', 'gender', 'suffix'):
            assert first.get(key) == second.get(key), key
    merged = root / 'merged'
    call('merge_projects', project=str(root / 'import0/pack.vcloth'),
         other=str(sources[1]), destination=str(merged))
    project = merged / 'pack.vcloth'
    rows = json.loads(project.read_text(encoding='utf-8'))['items']
    assert len(rows) == sum(len(data['items']) for data in imported)
    expected = Counter(digest(merged / leaf) for row in rows
                       for leaf in [row['model'], *row['textures']])
    call('build_project', project=str(project), output=str(root / 'build'), name='native')
    stream = root / 'build/native/stream'
    built = Counter(digest(path) for path in stream.rglob('*')
                    if path.suffix.lower() in ('.ydd', '.ytd'))
    assert built == expected, (built, expected)
    assert call("verify_resource",source=str(stream.parent))["valid"]
    for name,payload in [("short",sources[1].read_bytes()[:-32]),("extra",sources[1].read_bytes()+b"extra")]:
        bad=root/(name+".dctpackage")
        bad.write_bytes(payload)
        call("import_durty_project",reject=True,source=str(bad),destination=str(root/name))
        assert not (root/name).exists()
    if args.desktop:
        for native in sources:
            subprocess.run([sys.executable, str(Path(__file__).with_name('test_windows_dialog.py')),
                        str(exe), '--native-package', str(native)], check=True)
print('Native Durty export/package inspection, import, merge and build passed.')
