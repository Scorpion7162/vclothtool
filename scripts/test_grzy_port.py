"""Packaged grzy-compatible static port regression: py scripts/test_grzy_port.py EXE [RESOURCE]."""
import base64
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def snapshot(root):
    return {p.relative_to(root).as_posix(): p.read_bytes()
            for p in root.rglob('*') if p.is_file()}


def main():
    exe = str(Path(sys.argv[1]).resolve())
    fixture = Path(sys.argv[2] if len(sys.argv) > 2 else 'target/compare-hats').resolve()
    assert fixture.is_dir(), fixture

    def request(method, **params):
        run = subprocess.run([exe, '--mcp'], input=json.dumps(dict(
            jsonrpc='2.0', id=1, method=method, params=params)) + '\n',
            capture_output=True, text=True, check=True, timeout=120)
        return json.loads(run.stdout)['result']

    def call(tool, reject=False, **arguments):
        result = request('tools/call', name=tool, arguments=arguments)
        assert bool(result.get('isError')) == reject, result
        return result if reject else json.loads(result['content'][0]['text'])

    schemas = {t['name']: t['inputSchema'] for t in request('tools/list')['tools']}
    for tool in ('port_resource', 'preview_port', 'preview_port_file'):
        assert schemas[tool]['properties']['grzy_shop_names']['type'] == 'boolean'
        assert 'grzy_shop_names' not in schemas[tool].get('required', [])

    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        for paired in (False, True):
            source = root / ('paired' if paired else 'single')
            if paired:
                for edition in ('Legacy', 'Enhanced'):
                    shutil.copytree(fixture, source / edition / 'wardrobe')
            else:
                shutil.copytree(fixture, source)
            before = snapshot(source)
            for enabled in (False, True):
                options = dict(grzy_shop_names=True) if enabled else {}
                output = root / ('out_' + str(paired) + '_' + str(enabled))
                call('port_resource', source=str(source), output=str(output), name='ported', **options)
                actual = snapshot(output / "ported")
                expected = {}
                resources = [(edition + '/ported/', source / edition / 'wardrobe')
                             for edition in ('Legacy', 'Enhanced')] if paired else [('', source)]
                for prefix, resource in resources:
                    original = snapshot(resource)
                    replacements = {p: p[:-10] + '.meta' for p in original if p.endswith('_shop.meta')}
                    assert replacements
                    for path, data in original.items():
                        if enabled and path == 'fxmanifest.lua':
                            for old, new in replacements.items():
                                data = data.replace(old.encode(), new.encode())
                        expected[prefix + (replacements.get(path, path) if enabled else path)] = data
                assert actual == expected, (actual.keys(), expected.keys())
                preview = call('preview_port', source=str(source), name='ported', limit=500, **options)
                assert preview['file_count'] == len(actual)
                assert preview['total_bytes'] == sum(map(len, actual.values()))
                assert {f['path'] for f in preview['files']} == set(actual)
                for item in preview['files']:
                    data = actual[item['path']]
                    digest = hashlib.sha256(data).hexdigest()
                    assert item['bytes'] == len(data) and item['sha256'] == digest
                    page = call('preview_port_file', source=str(source), name='ported',
                                file=item['path'], offset=1, limit=37, **options)
                    decoded = (base64.b64decode(page['content']) if page['encoding'] == 'base64'
                               else page['content'].encode('utf-8'))
                    assert decoded == data[1:38]
                    assert page['sha256'] == digest and page['bytes'] == len(data)
                    assert page['page_bytes'] == len(decoded)
                assert snapshot(source) == before
            resource = source / 'Legacy/wardrobe' if paired else source
            old = next(resource.glob('*_shop.meta'))
            old.with_name(old.name[:-10] + '.meta').write_bytes(b'collision')
            for tool in ('port_resource', 'preview_port', 'preview_port_file'):
                args = dict(source=str(source), name='ported', grzy_shop_names=True)
                if tool == 'port_resource':
                    args['output'] = str(root / ('collision_' + str(paired)))
                if tool == 'preview_port_file':
                    args['file'] = ('Legacy/ported/' if paired else '') + 'fxmanifest.lua'
                call(tool, reject=True, **args)
        print('Verified default and grzy ports, paired editions, previews, source bytes and collisions')


if __name__ == '__main__':
    main()
