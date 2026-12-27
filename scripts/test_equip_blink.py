"""Check real Durty equip blink import and export through the packaged MCP EXE."""
import json
from pathlib import Path
import sys
import tempfile
import xml.etree.ElementTree as ET

from mcp_driver import mcp_client

exe = Path(sys.argv[1]).resolve()
base = Path(__file__).resolve().parents[1] / 'target/hat-evidence'

call = mcp_client(exe, timeout=180, capture_stderr=True)


def blink(project):
    rows = json.loads((project / 'pack.vcloth').read_bytes())['items']
    assert len(rows) == 3, rows
    assert rows[2].get('equip_blink') is True, rows[2]
    assert all(not r.get('equip_blink', False) for r in rows[:2]), rows


def animations(resource):
    found = []
    for path in resource.rglob('*.meta'):
        tree = ET.parse(path)
        if tree.getroot().tag != 'FirstPersonAssetDataManager':
            continue
        for row in tree.findall('.//objects/Item'):
            if row.find('putOnAnim') is None:
                continue
            assert row.find('localIndex').get('value') == '2', ET.tostring(row)
            found.append(tuple((anim, row.findtext(anim + '/timeCycleMod'),
                                tuple(float(row.find(anim + '/' + field).get('value'))
                                      for field in ('maxIntensity', 'duration', 'delay')))
                               for anim in ('putOnAnim', 'takeOffAnim')))
    assert len(found) == 1, found
    return found[0]


reference = next((base / 'hairbuild').rglob('fxmanifest.lua')).parent
expected = animations(reference)
assert expected == (('putOnAnim', 'DefaultBlinkIntro', (1.0, 0.4, 0.6)),
                    ('takeOffAnim', 'DefaultBlinkOutro', (1.0, 0.4, 0.1))), expected
with tempfile.TemporaryDirectory() as temporary:
    root = Path(temporary)
    for name in ('durty', 'native'):
        managed = root / name
        if name == 'durty':
            call('import_durty_project', source=str(base / 'hair.dctproj'),
                 root=str(base / 'clothproject_hatcheck/data'), destination=str(managed),
                 reject_changed=True)
        else:
            call('import_project', source=str(reference), destination=str(managed),
                 gender='female', addon=True)
        blink(managed)
        call('build_project', project=str(managed), output=str(root), name=name + '_build')
        resource = root / (name + '_build')
        assert animations(resource) == expected
        verified = call('verify_resource', source=str(resource))
        assert verified['valid'], verified
        reopened = root / (name + '_again')
        call('import_project', source=str(resource), destination=str(reopened),
             gender='female', addon=True)
        blink(reopened)
        cleared = root / (name + '_clear')
        call('bulk_edit_project',project=str(reopened),destination=str(cleared),items=[2],equip_blink=False)
        assert not any(r.get('equip_blink') for r in json.loads((cleared / 'pack.vcloth').read_bytes())['items'])
        restored = root / (name + '_restore')
        call('bulk_edit_project',project=str(cleared),destination=str(restored),items=[2],equip_blink=True)
        blink(restored)
    print('Durty and native equip blink imports, XML timings, verification and reimport passed')
    for name, effects in [
        ('paired',dict(put_on=dict(name='Intro_1',intensity=.35,duration=.7,delay=.25),
                       take_off=dict(name='Outro_2',intensity=.65,duration=.8,delay=.05))),
        ('single',dict(take_off=dict(name='OnlyOutro',intensity=.9,duration=.2,delay=0))),
    ]:
        edited=root/name
        call('bulk_edit_project',project=str(restored),destination=str(edited),items=[2],equip_effects=effects)
        call('build_project',project=str(edited),output=str(root),name=name+'_build')
        resource=root/(name+'_build')
        assert call('verify_resource',source=str(resource))['valid']
        data=[ET.parse(f) for f in resource.rglob('*.meta')]
        obj,=[o for tree in data for o in tree.findall('.//objects/Item') if o.find('takeOffAnim') is not None]
        for field,tag in [('put_on','putOnAnim'),('take_off','takeOffAnim')]:
            node=obj.find(tag)
            if field not in effects:
                assert node is None
                continue
            expected=effects[field]
            assert node.findtext('timeCycleMod')==expected['name']
            for key,xmlkey in [('intensity','maxIntensity'),('duration','duration'),('delay','delay')]:
                assert float(node.find(xmlkey).get('value'))==expected[key]
        reimport=root/(name+'_port')
        call('import_project',source=str(resource),destination=str(reimport),gender='female',addon=True)
        item=json.loads((reimport/'pack.vcloth').read_bytes())['items'][2]
        assert {k:v for k,v in item['equip_effects'].items() if v is not None}==effects,item
        reset=root/(name+'_reset')
        call('bulk_edit_project',project=str(reimport),destination=str(reset),items=[2],equip_blink=False)
        assert 'equip_effects' not in json.loads((reset/'pack.vcloth').read_bytes())['items'][2]
    print('Custom paired and removal-only effects survived MCP edit, XML export, verification, FiveM port and reset')
    for build in ('countsbuild','compbuild'):
        source=base/build/'hatcheck'
        project=root/build
        result=call('import_project',source=str(source),destination=str(project),gender='female',addon=True)
        rows=json.loads((project/'pack.vcloth').read_bytes())['items']
        active={(r['gender'],r['slot']) for r in rows if r.get('equip_blink')}
        if build=='compbuild':
            assert active=={('female','berd')},active
            assert any('/lowr/0' in w for w in result['warnings']),result['warnings']
            print('Unmatched legs entry reported without modifying shirt or undershirt')
            continue
        assert active=={(g,s) for g in ('male','female') for s in ('lowr','berd')},(active,result['warnings'])
        call('build_project',project=str(project),output=str(root),name='component_test')
        built=root/'component_test'
        report=call('verify_resource',source=str(built))
        assert report['valid'],report
        documents=[(f,ET.parse(f)) for f in built.rglob('*.meta')]
        entries=[(f,obj) for f,doc in documents for obj in doc.findall('.//objects/Item')
                 if obj.findtext('eCompType')=='PV_COMP_LOWR' and obj.find('putOnAnim') is not None]
        assert len(entries)==2,entries
        again=root/'component_reimport'
        call('import_project',source=str(built),destination=str(again),gender='female',addon=True)
        rows=json.loads((again/'pack.vcloth').read_bytes())['items']
        assert {(r['gender'],r['slot']) for r in rows if r.get('equip_blink')}==active
        file,obj=entries[0]
        obj.find('putOnAnim/duration').set('value','-1')
        dict(documents)[file].write(file,encoding='utf-8')
        report=call('verify_resource',source=str(built))
        assert not report['valid'] and 'equip animation' in str(report['errors']),report
        print('Both genders preserved leg effects, negative duration rejected')
