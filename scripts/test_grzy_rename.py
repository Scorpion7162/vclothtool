"""Packaged Legacy embedded rename regression: py scripts/test_grzy_rename.py EXE.
Requires VCLOTH_REPLACE_SAMPLE pointing to a genuine Legacy YDD.
"""
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import zlib


def joaat(name):
    h = 0
    for c in name.lower().encode():
        h = (h + c) & 0xffffffff
        h = (h + (h << 10)) & 0xffffffff
        h ^= h >> 6
    h = (h + (h << 3)) & 0xffffffff
    h ^= h >> 11
    return (h + (h << 15)) & 0xffffffff


class Legacy:
    def __init__(self, path):
        raw = Path(path).read_bytes()
        assert raw[:4] == b'RSC7' and struct.unpack_from('<I', raw, 4)[0] == 165
        self.data = zlib.decompress(raw[16:], -15)

    def u(self, at, fmt='Q'):
        return struct.unpack_from('<' + fmt, self.data, at)[0]

    def ptr(self, at):
        p = self.u(at)
        assert p >> 28 == 5, hex(p)
        return p & 0xfffffff

    def items(self, at):
        n = self.u(at + 8, 'H')
        return [self.ptr(self.ptr(at) + i * 8) for i in range(n)] if n else []

    def name(self, descriptor):
        at = self.ptr(descriptor + 40)
        return self.data[at:self.data.index(b'\0', at)].decode()

    def inspect(self):
        dictionaries, links = [], []
        for drawable in self.items(0x30):
            group = self.ptr(drawable + 16)
            dictionary = self.ptr(group + 8)
            descriptors = self.items(dictionary + 48)
            names = [self.name(d) for d in descriptors]
            hashes = [self.u(self.ptr(dictionary + 32) + i * 4, 'I') for i in range(len(names))]
            assert hashes == sorted(hashes)
            assert hashes == [joaat(n) for n in names]
            dictionaries.append(names)
            for shader in self.items(group + 16):
                start = self.ptr(shader)
                for i in range(self.u(shader + 16, 'B')):
                    at = start + 16 * i
                    if self.u(at, 'B') == 0 and self.u(at + 8):
                        links.append(self.name(self.ptr(at + 8)))
        return dictionaries, links


def main():
    exe = str(Path(sys.argv[1]).resolve())
    sample = Path(os.environ['VCLOTH_REPLACE_SAMPLE'])
    original = sample.read_bytes()
    dictionaries, links = Legacy(sample).inspect()
    old = next(n for names in dictionaries for n in names if n in links)
    new = 'vcloth_regression_renamed_normal'
    assert all(new not in names for names in dictionaries)

    def call(tool, reject=False, **arguments):
        request = dict(jsonrpc='2.0', id=1, method='tools/call', params=dict(name=tool, arguments=arguments))
        run = subprocess.run([exe, '--mcp'], input=json.dumps(request)+'\n', text=True,
                             capture_output=True, timeout=120, check=True)
        reply = json.loads(run.stdout)['result']
        if reject:
            assert reply.get('isError'), reply
            return reply['content'][0]['text']
        assert not reply.get('isError'), reply
        return json.loads(reply['content'][0]['text'])

    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        assets = root/'assets'
        assets.mkdir()
        ydd = assets/'jbib_000_u.ydd'
        ydd.write_bytes(original)
        save = assets/'source.json'
        embedded = dict(OriginalName=old, Details=dict(Name=new), IsOptimizedDuringBuild=True,
                        OptimizeDetails=dict(Compression='D3DFMT_DXT5', Width=32, Height=16))
        row = dict(TypeName='jbib', SexName='female', Number=0, FilePath=str(ydd),
                   Details=dict(EmbeddedTextures=dict(Normal=embedded)))
        save.write_text(json.dumps(dict(ProjectName='Rename regression', Addons=[dict(Name='Test', Drawables=[row])])), encoding='utf8')
        snapshot = {p.name:p.read_bytes() for p in assets.iterdir()}
        destination = root/'imported'
        call('import_grzy_project', source=str(save), root=str(assets), destination=str(destination))
        assert snapshot == {p.name:p.read_bytes() for p in assets.iterdir()}
        project = json.loads((destination/'pack.vcloth').read_text(encoding='utf8'))
        item = project['items'][0]
        assert new in item['build_embedded_encoding'] and old not in item['build_embedded_encoding']
        assert item['build_embedded_encoding'][new]['dimensions'] == [32,16]
        reopened = call('inspect_project', project=str(destination))['items'][0]
        managed = Path(reopened['model'])
        after_dicts, after_links = Legacy(managed).inspect()
        assert after_dicts == [[new if n == old else n for n in names] if old not in names else
                               sorted([new if n == old else n for n in names], key=joaat)
                               for names in dictionaries]
        assert after_links == [new if n == old else n for n in links]
        assert sample.read_bytes() == original and ydd.read_bytes() == original
        call('inspect_drawable', project=str(destination), item=0)
        call('build_project', project=str(destination), output=str(root), name='renamed')
        built = next((root/'renamed').rglob('*.ydd'))
        assert Legacy(built).inspect() == (after_dicts, after_links)
        from PIL import Image
        image = assets/'replacement.png'
        Image.new('RGBA', (32,16), (120,80,255,255)).save(image)
        before = managed.read_bytes()
        for replace in (False, True):
            revision = root / ('direct_combined' if replace else 'direct')
            edit = dict(name=new, new_name=old)
            if replace:
                edit['path'] = str(image)
            call('edit_project', project=str(destination), item=0,
                 destination=str(revision), embedded_textures=[edit])
            updated = call('inspect_project', project=str(revision))['items'][0]
            assert Legacy(Path(updated['model'])).inspect() == (dictionaries, links)
            settings = json.loads((revision/'pack.vcloth').read_text(encoding='utf8'))['items'][0]
            assert settings['build_embedded_encoding'][old]['dimensions'] == [32,16]
            assert new not in settings['build_embedded_encoding']
            output = revision.name + '_export'
            call('build_project', project=str(revision), output=str(root), name=output)
            assert Legacy(next((root/output).rglob('*.ydd'))).inspect() == (dictionaries, links)
            assert managed.read_bytes() == before
        for invalid in ([dict(name=new)], [dict(name=new,new_name=old),dict(name=new,path=str(image))]):
            call('edit_project', reject=True, project=str(destination), item=0,
                 destination=str(root/'invalid_edit'), embedded_textures=invalid)
            assert not (root/'invalid_edit').exists()
        print('Direct MCP rename, combined edit, validation, settings and exports passed')
        # Base and alternate initially share the same managed file.
        item['alternates'] = [item['model']]
        fixture = destination/'shared.vcloth'
        fixture.write_text(json.dumps(project), encoding='utf8')
        alternate = root/'alternate'
        call('edit_project', project=str(fixture), item=0, destination=str(alternate),
             embedded_textures=[dict(name=new, new_name=old, alternate=0)])
        saved = call('inspect_project', project=str(alternate))['items'][0]
        assert Path(saved['model']).read_bytes() == before == managed.read_bytes()
        assert Legacy(Path(saved['alternates'][0])).inspect() == (dictionaries, links)
        settings = json.loads((alternate/'pack.vcloth').read_bytes())['items'][0]
        assert settings['build_embedded_encoding'] == item['build_embedded_encoding']
        call('build_project', project=str(alternate), output=str(root), name='alt_export')
        exported = list((root/'alt_export').rglob('*.ydd'))
        assert len(exported) == 2
        alt_file = next(path for path in exported if path.stem.endswith('_1'))
        base_file = next(path for path in exported if path != alt_file)
        assert Legacy(base_file).inspect() == (after_dicts, after_links)
        assert alt_file.read_bytes() == Path(saved['alternates'][0]).read_bytes()
        failed = root/'bad_alternate'
        call('edit_project', reject=True, project=str(fixture), item=0, destination=str(failed),
             embedded_textures=[dict(name=new,new_name=old),dict(name=new,new_name='bad/name',alternate=0)])
        assert not failed.exists() and managed.read_bytes() == before
        print('Shared alternate rename, base isolation, export and failed batch rollback passed')
        embedded['ReplacementFilePath'] = str(image)
        def import_variant(label, target, reject=False):
            embedded['Details']['Name'] = target
            save.write_text(json.dumps(dict(ProjectName='Rename regression', Addons=[dict(Name='Test', Drawables=[row])])), encoding='utf8')
            dest = root/label
            result = call('import_grzy_project', reject=reject, source=str(save), root=str(assets), destination=str(dest))
            if reject:
                assert not dest.exists(), result
                return result
            return Path(call('inspect_project', project=str(dest))['items'][0]['model'])
        combined = Legacy(import_variant('combined',new))
        assert combined.inspect() == (after_dicts,after_links)
        assert combined.data != Legacy(managed).data
        collision = next(n for names in dictionaries for n in names if n != old)
        assert 'already exists' in import_variant('collision',collision,True)
        assert 'Invalid embedded texture name' in import_variant('invalid','bad/name',True)
        assert ydd.read_bytes() == original
        print('Combined replacement and rename, collision and invalid-name rejection passed')
    print('Embedded rename, dictionary hashes, shader references, encoding and reopen passed')


if __name__ == '__main__':
    main()
