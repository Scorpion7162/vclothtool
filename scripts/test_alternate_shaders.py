"""Packaged MCP alternate shader regression. Usage: python script.py EXE [YDD].

YDD defaults to VCLOTH_YDD and must be an owned Legacy garment.
Use --compare-model OTHER_YDD for a distinct garment. --with-textures and
--turntable add checks to that comparison. The GIF byte comparison uses CPU rendering.
Append --auto-dxt for a fixture with convertible maps or --mixed-dxt
for one containing unsupported maps that may all be preserved.
Append --alternate-limits for a large embedded map fixture; add --limit-entry
to verify an embedded normal map override.
Append --alternate-encoding and set VCLOTH_REPLACE_NAME to an embedded
texture name to exercise per-alternate export encoding and reset.
Append --repair-overrides with VCLOTH_REPLACE_NAME=normal to verify stale override repair.
"""
import argparse
import base64
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile

parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
parser.add_argument('exe', type=Path)
parser.add_argument('ydd', nargs='?', type=Path, default=os.getenv('VCLOTH_YDD'))
parser.add_argument('--compare-model', type=Path)
for flag in ('--with-textures', '--turntable', '--alternate-limits', '--limit-entry',
             '--alternate-encoding', '--repair-overrides', '--auto-dxt', '--mixed-dxt'):
    parser.add_argument(flag, action='store_true')
options = parser.parse_intermixed_args()
if (options.with_textures or options.turntable) and not options.compare_model:
    parser.error('--with-textures and --turntable require --compare-model OTHER_YDD')
if options.limit_entry and not options.alternate_limits:
    parser.error('--limit-entry requires --alternate-limits')
if (options.alternate_encoding or options.repair_overrides) and not os.getenv('VCLOTH_REPLACE_NAME'):
    parser.error('Set VCLOTH_REPLACE_NAME for --alternate-encoding or --repair-overrides')
if not options.ydd or not options.ydd.is_file():
    parser.error('Supply a YDD file or set VCLOTH_YDD')
if options.compare_model and not options.compare_model.is_file():
    parser.error(f'Comparison model not found: {options.compare_model}')
exe = options.exe.resolve()
fixture = options.ydd.resolve()


def call(tool, reject=False, **arguments):
    request = dict(jsonrpc='2.0', id=1, method='tools/call',
                   params=dict(name=tool, arguments=arguments))
    # Repeated GPU renders of the same model can quantize to different GIF palettes.
    env = dict(os.environ, VCLOTH_CPU_ONLY='1') if tool == 'export_turntable' else None
    output = subprocess.check_output([str(exe), '--mcp'],
                                    input=(json.dumps(request)+'\n').encode(), timeout=90, env=env)
    result = json.loads(output)['result']
    assert bool(result.get('isError')) == reject, result
    if not reject:
        if result['content'][0]['type'] == 'image':
            image = base64.b64decode(result['content'][0]['data'], validate=True)
            assert image.startswith(b'\x89PNG\r\n\x1a\n')
            return image
        return json.loads(result['content'][0]['text'])


def shaders(project, alternate=None):
    args = dict(project=str(project), shader_item=0)
    if alternate is not None:
        args['shader_alternate'] = alternate
    return call('inspect_project', **args)['shaders']


def row(project):
    return call('inspect_project', project=str(project))['items'][0]


with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    source = root/'source'
    source.mkdir()
    shutil.copyfile(fixture, source/'jbib_000_u.ydd')
    original = root/'original'
    call('import_project', source=str(source), destination=str(original), gender='female', addon=True)
    first, second = root/'first', root/'second'
    call('edit_project', project=str(original), item=0, destination=str(first), attach_alternate=str(fixture))
    if options.compare_model:
        other = options.compare_model.resolve()
        distinct, reference = root/'distinct', root/'reference'
        call('edit_project', project=str(first), item=0, destination=str(distinct),
             attach_alternate=str(other), first_person_alt=2)
        other_source = root/'other'
        other_source.mkdir()
        shutil.copyfile(other, other_source/'jbib_000_u.ydd')
        call('import_project', source=str(other_source), destination=str(reference), gender='female', addon=True)
        def outfit(project, name, **extra):
            file = root/(name+'.voutfit')
            call('save_outfit', project=str(project), item=0, destination=str(file), **extra)
            if extra.get('reject'):
                assert not file.exists()
                return
            with zipfile.ZipFile(file) as z:
                saved = json.loads(z.read('outfit.json'))
            image = call('preview_outfit', project=str(project), outfit=str(file), transparent=True)
            return saved, image
        outfit_options = dict(lod=0, lighting='Rim', flat_maps=True, only_active=True,
                              heel=True, hair=True, tint=True)
        saved, alternate = outfit(distinct, 'selected', alternate=1, **outfit_options)
        assert saved['alternate'] and saved['lod'] == 0
        assert all(saved[k] for k in ('heel', 'hair', 'tint'))
        assert saved['appearance']['lighting']['preset'] == 'Rim'
        assert saved['appearance']['flat_maps'] and saved['appearance']['only_active']
        assert alternate == outfit(reference, 'standalone', **outfit_options)[1]
        assert alternate != outfit(distinct, 'primary', **outfit_options)[1]
        hdr = root/'light.hdr'
        hdr.write_bytes(b'#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 2 +X 4\n'+bytes([200, 120, 80, 129])*8)
        embedded, lit = outfit(distinct, 'lit', hour=18, panorama=str(hdr))
        hdr.unlink()
        lighting = embedded['appearance']['lighting']
        assert lighting['preset'] == {'Hour':18} and lighting['panorama']
        assert lit == call('preview_outfit', project=str(distinct), outfit=str(root/'lit.voutfit'), transparent=True)
        for case, bad in enumerate((dict(hour=24), dict(hour=9, lighting='Soft'), dict(alternate=2),
                                    dict(lod=4), dict(entry=1), dict(panorama=str(other)))):
            outfit(distinct, f'bad{case}', reject=True, **bad)
        print('Reopened active alternate, fixed LOD, fitting controls and portable HDR lighting')
        grid, clean = outfit(distinct, 'grid', pinned_floor=-0.125)
        assert grid['appearance']['floor'] and grid['appearance']['pinned_floor'] == -0.125
        assert clean == outfit(distinct, 'no-grid')[1]
        highlighted, _ = outfit(distinct, 'highlight', highlight_missing=True)
        assert highlighted['appearance']['highlight_missing']
        outfit(distinct, 'invalid-grid', floor=False, pinned_floor=0.5, reject=True)
        print('Saved inspection preferences and kept the fitting grid out of image exports')
        from PIL import Image
        body = root/'torso.obj'
        body.write_text('v -2 -1 -2\nv 2 -1 -2\nv 0 -1 2\nvt 0.5 0.5\nf 1/1 2/1 3/1\n')
        skins = [root/'red.png', root/'blue.png']
        for skin in skins:
            Image.new('RGB', (8, 8), skin.stem).save(skin)
        mesh = dict(model=str(body), textures=list(map(str, skins)))
        hidden = dict(model=str(other), hidden=True)
        def fitted(name, layers, **args):
            return outfit(distinct, name, bodies=layers, render_mode='Unlit', **args)
        _, plain = fitted('plain', [])
        _, red = fitted('red', [mesh, hidden])
        packed, blue = fitted('blue', [dict(mesh, texture=1), hidden])
        assert len({plain, red, blue}) == 3
        assert packed['body_choices']['0'] == 1 and packed['hidden_bodies'] == [1]
        assert fitted('hidden', [dict(mesh, hidden=True), hidden])[1] == plain
        bad_skin = root/'broken.png'
        bad_skin.write_bytes(b'bad')
        for i, layers in enumerate(([dict(mesh, texture=2)], [mesh]*32,
                                    [dict(mesh, textures=[str(skins[0]), str(bad_skin)])],
                                    [dict(hidden, model=str(bad_skin))])):
            fitted(f'bad-body-{i}', layers, reject=True)
        for source_file in [body, *skins]:
            source_file.unlink()
        assert blue == call('preview_outfit', project=str(distinct), outfit=str(root/'blue.voutfit'), transparent=True)
        print('Body meshes, visibility and skin choices survived removal of original OBJ and PNGs')
        for tool in ('inspect_drawable', 'preview_item', 'uv_template'):
            def read(project, **extra):
                return call(tool, project=str(project), item=0, lod=0, **extra)
            expected = read(reference)
            base = read(original)
            assert expected != base, (tool, 'Use visually distinct models')
            assert read(distinct) == read(distinct, alternate=0) == base, tool
            assert read(distinct, alternate=1) == expected, tool
            for invalid in (-1, 2, None, '0'):
                read(distinct, alternate=invalid, reject=True)
            print(tool, 'matched independent base and alternate outputs')
        for full in (False, True):
            def thumbnails(project, name, **extra):
                dest = root/f'{name}-{full}'
                result = call('export_thumbnails', project=str(project), items=[0],
                              all_variations=full, destination=str(dest), **extra)
                paths = sorted(dest.glob('*.png'))
                assert len(paths) == result['count']
                return [path.read_bytes() for path in paths]
            base, = thumbnails(distinct, 'default')
            expected, = thumbnails(reference, 'expected')
            assert base != expected
            assert thumbnails(distinct, 'all', include_alternates=True) == [base, base, expected]
        rows = [json.loads(line) for line in (root/'all-True/thumbnails.jsonl').read_text(encoding='utf8').splitlines()]
        assert [row.get('alternate') for row in rows] == [None, 0, 1]
        for key in ('row', 'gender', 'slot', 'drawable_id', 'texture_id', 'variation', 'collection'):
            assert len({row[key] for row in rows}) == 1, key
        assert len({row['file'] for row in rows}) == 3
        assert all((root/'all-True'/row['file']).is_file() for row in rows)
        print('Both thumbnail sizes matched standalone models and preserved catalog IDs')
        if options.with_textures:
            textured = distinct
            for i, letter in enumerate('ab'):
                ytd = fixture.with_name(fixture.name.replace('jbib_040_u.ydd', f'jbib_diff_040_{letter}_uni.ytd'))
                assert ytd.is_file() and ytd.suffix == '.ytd'
                dest = root/f'textured-{i}'
                call('edit_project', project=str(textured), item=0, destination=str(dest), attach_texture=str(ytd))
                textured = dest
            catalog = root/'catalog'
            result = call('export_thumbnails', project=str(textured), items=[0], all_variations=True,
                          include_alternates=True, destination=str(catalog))
            assert result['count'] == 6
            records = [json.loads(line) for line in (catalog/'thumbnails.jsonl').read_text(encoding='utf8').splitlines()]
            for variation in range(2):
                group = [r for r in records if r['variation'] == variation]
                assert [r.get('alternate') for r in group] == [None, 0, 1]
                assert all(r['texture_id'] == variation and r['drawable_id'] == 0 for r in group), group
                assert len({r['texture'] for r in group}) == 1
                assert all((catalog/r['file']).is_file() for r in group)
            print('Six indexed thumbnails preserved both real YTD assignments')
        if options.turntable:
            def turntable(project, name, **extra):
                dest = root/(name+'.gif')
                result = call('export_turntable', project=str(project), item=0,
                              destination=str(dest), lod=0, **extra)
                if extra.get('reject'):
                    assert not dest.exists()
                    return
                assert result['frames'] == 60
                return dest.read_bytes()
            turntable(distinct, 'invalid', alternate=2, reject=True)
            rendered = turntable(distinct, 'alternate', alternate=1)
            assert rendered.startswith(b'GIF')
            assert rendered == turntable(reference, 'reference')
            assert rendered != turntable(distinct, 'base')
            print('Turntable matched independent alternate and differed from base')
    call('edit_project', project=str(first), item=0, destination=str(second), attach_alternate=str(fixture), first_person_alt=2)
    before = shaders(second, 0)
    assert before, 'Fixture must have shaders'
    base = shaders(second)
    sibling = shaders(second, 1)
    original_row = row(second)
    original_bytes = [Path(original_row[k]).read_bytes() for k in ['model']]
    original_bytes += [Path(p).read_bytes() for p in original_row['alternates']]
    if options.repair_overrides:
        entry = os.environ['VCLOTH_REPLACE_NAME']
        assert entry == 'normal', 'Use jbib_040 with VCLOTH_REPLACE_NAME=normal'
        manifest = second/'pack.vcloth'
        clean_manifest = manifest.read_bytes()
        saved = json.loads(clean_manifest)
        item = saved['items'][0]
        valid_encoding = dict(dimensions=[32,16], compression='Dxt5', mip_levels=3)
        item['build_embedded_encoding'] = {entry:valid_encoding, 'old_map':valid_encoding}
        item['build_alternate_limits'] = {'0':dict(model=1024, entries={entry:512, 'old_map':2048})}
        manifest.write_text(json.dumps(saved), encoding='utf8')
        stale_manifest = manifest.read_bytes()
        report = call('check_project', project=str(second))
        assert not report['valid'] and 'old_map' in json.dumps(report), report
        call('build_project', reject=True, project=str(second), name='stalerepair', output=str(root))
        assert not (root/'stalerepair').exists()
        repaired = root/'repaired-overrides'
        call('set_texture_encoding', project=str(second), destination=str(repaired),
             items=[0], repair_missing=True)
        repaired_item = json.loads((repaired/'pack.vcloth').read_bytes())['items'][0]
        assert repaired_item['build_embedded_encoding'] == {entry:valid_encoding}
        assert repaired_item['build_alternate_limits'] == {'0':dict(model=1024, entries={entry:512})}
        assert 'old_map' not in json.dumps(repaired_item)
        assert manifest.read_bytes() == stale_manifest
        repaired_row = row(repaired)
        assert [Path(repaired_row['model']).read_bytes(),
                *[Path(p).read_bytes() for p in repaired_row['alternates']]] == original_bytes
        assert all(Path(p).resolve().is_relative_to(repaired.resolve())
                   for p in [repaired_row['model'], *repaired_row['alternates']])
        report = call('check_project', project=str(repaired))
        assert report['valid'], report
        call('build_project', project=str(repaired), name='repairedoverrides', output=str(root))
        assert len(list((root/'repairedoverrides').rglob('*.ydd'))) == 3
        assert manifest.read_bytes() == stale_manifest
        manifest.write_bytes(clean_manifest)
        print('Repaired stale base encoding and alternate limits while preserving valid overrides and model limit')

    def build_models(project, name):
        call('build_project', project=str(project), name=name, output=str(root))
        files = list((root/name).rglob('*.ydd'))
        assert len(files) == 3, files
        return {('first' if p.stem.endswith('_1') else
                 'second' if p.stem.endswith('_2') else 'base'):p.read_bytes()
                for p in files}

    if options.alternate_limits:
        import struct

        def dds_sizes(data, name):
            folder = root/name
            folder.mkdir()
            (folder/'model.ydd').write_bytes(data)
            project = folder/'sample.vcloth'
            project.write_text(json.dumps(dict(addon=True, items=[dict(model='model.ydd',
                               textures=[], gender='female', slot='jbib', index=0, suffix='u')])))
            dump = folder/'dds'
            call('export_textures', project=str(project), destination=str(dump), items=[0], format='dds')
            records = [json.loads(line) for line in (dump/'textures.jsonl').read_text().splitlines()]
            sizes = {}
            for record in records:
                header = (dump/record['file']).read_bytes()[:128]
                assert header[:4] == b'DDS '
                sizes[record['name']] = struct.unpack_from('<II', header, 12)[::-1]
            return sizes

        expected_bytes = dict(base=original_bytes[0], first=original_bytes[1], second=original_bytes[2])
        original_sizes = dds_sizes(original_bytes[1], 'limit-original')
        assert any(max(size) > 512 for size in original_sizes.values()), 'Use a large embedded texture fixture'
        limited = root/'alternate-limit'
        call('set_texture_encoding', project=str(second), destination=str(limited),
             items=[0], alternate=0, limit=512)
        output = build_models(limited, 'limitedalternate')
        assert output['base'] == expected_bytes['base'] and output['second'] == expected_bytes['second']
        sizes = dds_sizes(output['first'], 'limit-model')
        assert sizes.keys() == original_sizes.keys()
        assert all(max(size) <= 512 for size in sizes.values()), sizes
        for name, (width, height) in original_sizes.items():
            actual_width, actual_height = sizes[name]
            scale = min(1, 512 / max(width, height))
            assert (actual_width, actual_height) == (max(1, int(width * scale)), max(1, int(height * scale))), (name, sizes[name])
        active = limited
        if options.limit_entry:
            entry = os.environ.get('VCLOTH_LIMIT_NAME', 'normal')
            normal, = [name for name in original_sizes if name.casefold() == entry.casefold()]
            assert max(original_sizes[normal]) > 512, original_sizes
            active = root/'alternate-entry-limit'
            call('set_texture_encoding', project=str(limited), destination=str(active),
                 items=[0], alternate=0, embedded=entry, limit=1024)
            overridden = build_models(active, 'entrylimitedalternate')
            entry_sizes = dds_sizes(overridden['first'], 'limit-entry')
            assert 512 < max(entry_sizes[normal]) <= 1024, entry_sizes
            assert {k:v for k,v in entry_sizes.items() if k != normal} == {k:v for k,v in sizes.items() if k != normal}
            assert overridden['base'] == expected_bytes['base'] and overridden['second'] == expected_bytes['second']
            cleared_entry = root/'clear-entry-limit'
            call('set_texture_encoding', project=str(active), destination=str(cleared_entry),
                 items=[0], alternate=0, embedded=entry, limit=0)
            assert build_models(cleared_entry, 'entryclearedalternate') == output
            active = cleared_entry
            rectangle = root/'rectangular'
            call('set_texture_encoding',project=str(second),destination=str(rectangle),
                 items=[0],alternate=0,embedded=entry,dimensions=[1024,512])
            rectangle_model = build_models(rectangle,'rectangularout')['first']
            assert dds_sizes(rectangle_model,'rect-before')[normal] == (1024,512)
            (root/'rect.ydd').write_bytes(rectangle_model)
            rect_project = root/'rect-project'
            call('edit_project',project=str(first),item=0,destination=str(rect_project),
                 attach_alternate=str(root/'rect.ydd'),first_person_alt=2)
            rect_limited = root/'rect-limit'
            call('set_texture_encoding',project=str(rect_project),destination=str(rect_limited),
                 items=[0],alternate=1,limit=512)
            rect_output = build_models(rect_limited,'rectlimitout')
            assert dds_sizes(rect_output['second'],'rect-after')[normal] == (512,256)
            assert rect_output['base'] == expected_bytes['base']
            assert rect_output['first'] == expected_bytes['first']
            print('Alternate 2 resized 1024x512 to 512x256 without changing base or first alternate')
        cleared = root/'clear-model-limit'
        call('set_texture_encoding', project=str(active), destination=str(cleared),
             items=[0], alternate=0, limit=0)
        assert build_models(cleared, 'limitclearedalternate') == expected_bytes
        reset = root/'reset-model-limit'
        call('set_texture_encoding', project=str(limited), destination=str(reset),
             items=[0], alternate=0, reset=True)
        assert build_models(reset, 'limitresetalternate') == expected_bytes
        for invalid in (-1, 2, '0'):
            rejected = root/f'invalid-limit-{invalid}'
            call('set_texture_encoding', reject=True, project=str(second), destination=str(rejected),
                 items=[0], alternate=invalid, limit=512)
            assert not rejected.exists()
        assert [Path(p).read_bytes() for p in original_row['alternates']] == original_bytes[1:]
        print('Alternate limits verified from DDS dimensions, isolated, cleared and reset')
    if options.alternate_encoding:
        entry = os.environ['VCLOTH_REPLACE_NAME']
        encoded_project = root/'alternate-encoding'
        call('set_texture_encoding', project=str(second), destination=str(encoded_project),
             items=[0], alternate=0, embedded=entry.swapcase(), dimensions=[32,16],
             compression='Dxt5', mip_levels=3)
        saved = json.loads((encoded_project/'pack.vcloth').read_bytes())['items'][0]
        overrides = saved['build_alternate_encoding']['0']
        key, = [key for key in overrides if key.casefold() == entry.casefold()]
        assert overrides[key]['dimensions'] == [32,16]
        assert overrides[key]['compression'] == 'Dxt5'
        assert overrides[key]['mip_levels'] == 3
        assert not saved.get('build_embedded_encoding')
        assert '1' not in saved['build_alternate_encoding']

        output = build_models(encoded_project, 'encodedalternate')
        assert output['first'] != original_bytes[1], 'Use a fixture changed by 32x16 DXT5 encoding'
        assert output['base'] == original_bytes[0]
        assert output['second'] == original_bytes[2]
        # Read the shipped dictionary independently of the saved project settings.
        import struct
        (root/'built.ydd').write_bytes(output['first'])
        built = root/'built.vcloth'
        built.write_text(json.dumps(dict(addon=True,items=[dict(model='built.ydd',textures=[],
                         gender='female',slot='jbib',index=0,suffix='u')])))
        dump = root/'built-dds'
        call('export_textures', project=str(built), destination=str(dump), items=[0], format='dds')
        records = [json.loads(line) for line in (dump/'textures.jsonl').read_text().splitlines()]
        record, = [r for r in records if r['name'] == key]
        header = (dump/record['file']).read_bytes()[:128]
        assert header[:4] == b'DDS ' and header[84:88] == b'DXT5', header
        assert struct.unpack_from('<II',header,12) == (16,32), header
        assert struct.unpack_from('<I',header,28) == (3,), header
        renamed = root/'renamed-alternate'
        call('edit_project',project=str(encoded_project),item=0,destination=str(renamed),
             embedded_textures=[dict(alternate=0,name=key,new_name='renamed_map')])
        settings = json.loads((renamed/'pack.vcloth').read_bytes())['items'][0]
        assert settings['build_alternate_encoding']['0'] == {'renamed_map':overrides[key]}
        for invalid in (-1, 2, '0'):
            rejected = root/f'invalid-alternate-encoding-{invalid}'
            call('set_texture_encoding', reject=True, project=str(second),
                 destination=str(rejected), items=[0], alternate=invalid,
                 embedded=entry, dimensions=[32,16])
            assert not rejected.exists()
        cleared = root/'cleared-alternate-encoding'
        call('set_texture_encoding', project=str(encoded_project), destination=str(cleared),
             items=[0], alternate=0, embedded=entry, reset=True)
        reset_item = json.loads((cleared/'pack.vcloth').read_bytes())['items'][0]
        assert not reset_item.get('build_alternate_encoding', {}).get('0', {})
        reset_output = build_models(cleared, 'resetalternate')
        assert reset_output == dict(base=original_bytes[0], first=original_bytes[1],
                                    second=original_bytes[2])
        assert [Path(p).read_bytes() for p in original_row['alternates']] == original_bytes[1:]
        print('Alternate encoding persisted, changed only alternate zero, rejected invalid indices and reset')
    if options.auto_dxt or options.mixed_dxt:
        compressed = root/'compressed'
        call('set_texture_encoding', project=str(second), destination=str(compressed),
             items=[0], auto_compress=True)
        call('build_project', project=str(compressed), name='autodxt', output=str(root))
        outputs = list((root/'autodxt').rglob('*.ydd'))
        assert len(outputs) == 3, outputs
        primary, = [p for p in outputs if not p.stem.endswith(('_1', '_2'))]
        encoded = primary.read_bytes()
        if options.auto_dxt:
            assert encoded != fixture.read_bytes(), 'Use a YDD with convertible embedded maps'
        for output in outputs:
            assert output.read_bytes() == encoded, output
        assert [Path(p).read_bytes() for p in original_row['alternates']] == original_bytes[1:]
        print('Auto DXT matched on base and both alternates')
    changes = [dict(index=0, intensity=0.375 if before[0]['intensity'] != 0.375 else 0.625)]
    expected = [dict(s) for s in before]
    expected[0]['intensity'] = changes[0]['intensity']
    edited = root/'edited'
    for extra in [dict(shader_alternate=2, shaders=changes),
                  dict(shader_alternate=0),
                  dict(shader_alternate=0, shaders=changes,
                       replace_alternate=dict(index=0, path=str(fixture)))]:
        call('edit_project', reject=True, project=str(second), item=0,
             destination=str(edited), **extra)
        assert not edited.exists(), 'Rejected edit left output behind'
    call('inspect_project', reject=True, project=str(second), shader_item=0, shader_alternate=2)
    call('inspect_project', reject=True, project=str(second), shader_alternate=0)
    call('edit_project', reject=True, project=str(second), item=0, destination=str(edited),
         tags=['unchanged'], shader_alternate=0)
    assert not edited.exists()
    call('edit_project', project=str(second), item=0, shader_alternate=0,
         destination=str(edited), shaders=changes)
    assert shaders(edited, 0) == expected
    assert shaders(edited) == base and shaders(edited, 1) == sibling
    assert shaders(second, 0) == before
    edited_row = row(edited)
    assert Path(edited_row['model']).read_bytes() == original_bytes[0]
    assert Path(edited_row['alternates'][1]).read_bytes() == original_bytes[2]
    archive = root/'managed.zip'
    call('export_project_zip', project=str(edited), destination=str(archive))
    copied = root/'copied'
    call('import_project_zip', source=str(archive), destination=str(copied))
    assert shaders(copied, 0) == expected
    assert shaders(copied) == base and shaders(copied, 1) == sibling
    assert row(copied)['first_person_alt'] == 2
    report = call('check_project', project=str(copied))
    assert report['valid'], report
    call('build_project', project=str(copied), name='alternatepack', output=str(root))
    exported = list((root/'alternatepack').rglob('*.ydd'))
    expected_bytes = Path(edited_row['alternates'][0]).read_bytes()
    assert expected_bytes != original_bytes[1], 'Shader edit did not change alternate bytes'
    assert len(exported) == 3, exported
    edited_alt, = [p for p in exported if p.stem.endswith('_1')]
    assert edited_alt.read_bytes() == expected_bytes, 'Export lost edited alternate'
    for path in exported:
        if path != edited_alt:
            assert path.read_bytes() == fixture.read_bytes(), path
    print('Verified alternate shader isolation, persistence, export and invalid request rollback')
