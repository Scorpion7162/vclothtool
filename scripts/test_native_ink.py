"""Requires the local Durty 3.2.0.5 single-garment save with testmark_M."""
from pathlib import Path
import json,sys,subprocess,tempfile
tinted='--tint' in sys.argv
badge='--badge' in sys.argv
src=Path('target/durty-badge-ui/single.dctproj' if badge else 'target/durty-audio-ui/single.dctproj' if tinted else 'target/durty-native-export/single.dctproj').resolve()
data=src.parent/'clothproject_jj/data'
def call(tool,**args):
 req=dict(jsonrpc='2.0',id=1,method='tools/call',params=dict(name=tool,arguments=args))
 r=json.loads(subprocess.check_output([sys.argv[1],'--mcp'],input=(json.dumps(req)+'\n').encode()))['result']
 assert not r.get('isError'),str(r)[:400]
 return json.loads(r['content'][0]['text'])
with tempfile.TemporaryDirectory() as folder:
 root=Path(folder)
 dest=root/'managed'
 if '--dump' in sys.argv:
  source=Path('target/durty-badge-ui/dec.dctproj').resolve()
  call('import_durty_project',source=str(source),root=str(source.parent/'clothproject_jj/data'),destination=str(dest),reject_changed=True)
  saved=json.loads((dest/'pack.vcloth').read_bytes())
  assert saved['tattoos_dump'] and len(saved['tattoos'])==2
  call('build_project',project=str(dest),output=str(root),name='art')
  expected=json.loads((source.parent/'decbuild/jj/tattoos_dump.json').read_bytes())
  actual=json.loads((root/'art/tattoos_dump.json').read_bytes())
  assert actual==expected,(actual,expected)
  assert (root/'art/jj_overlays.xml').is_file()
  assert call('verify_resource',source=str(root/'art'))['valid']
  call('import_project',source=str(root/'art'),destination=str(root/'recovered'),gender='male',addon=True)
  reopened=json.loads((root/'recovered/pack.vcloth').read_bytes())
  assert reopened['tattoos_dump']
  call('build_project',project=str(root/'recovered'),output=str(root),name='roundtrip')
  assert json.loads((root/'roundtrip/tattoos_dump.json').read_bytes())==expected
  # A stale final row must not apply any earlier rows in the same collection.
  actual['Overlays'][-1]['OverlayHash']=0
  (root/'art/tattoos_dump.json').write_text(json.dumps(actual))
  result=call('import_project',source=str(root/'art'),destination=str(root/'stale'),gender='male',addon=True)
  stale=json.loads((root/'stale/pack.vcloth').read_bytes())
  assert not stale.get('tattoos_dump') and any('tattoos_dump.json' in w for w in result['warnings'])
  assert all(not d['spec'].get('source_preset') for d in stale['tattoos'])
  print('Resource reimport preserved tattoo dump and rejected stale hashes atomically')
  call('build_project',project=str(dest),output=str(root),name='disabled',tattoos_dump=False)
  assert not list((root/'disabled').glob('tattoos_dump*.json'))
  assert json.loads((dest/'pack.vcloth').read_bytes())['tattoos_dump']
  print('Durty tattoo and badge dump matched all reference fields. Disable override preserved project settings.')
  sys.exit(0)
 report=call('inspect_durty_project',source=str(src))
 assert report['supported_tattoos']==int(not badge) and report['supported_badges']==int(badge) and report['decorations']==1
 assert not any('Excluded' in w and 'decorations' in w for w in report['warnings'])
 call('import_durty_project',source=str(src),root=str(data),destination=str(dest),reject_changed=True)
 saved=json.loads((dest/'pack.vcloth').read_bytes())
 tattoo,=saved['tattoos']
 spec=tattoo["spec"]
 assert spec["badge"] is badge
 assert spec["uses_tint_color"] is tinted
 assert (spec["name"],spec["female"],spec["zone"],spec["position"],spec["scale"],spec["rotation"])==("testmark_m",False,"Torso",[.845,.68],[.05,.05],0)
 assert (dest/tattoo["png"]).read_bytes()==(src.parent/"testmark.png").read_bytes()
 assert (dest/tattoo["template"]).is_file() and not spec["shop"]
 if "--configs-click" in sys.argv:
  assert not badge
  project=dest/"pack.vcloth"
  for enabled,name in [(True,"enabled"),(False,"disabled")]:
   subprocess.run([sys.executable,"scripts/test_windows_dialog.py",sys.argv[1],"--tattoo-group",
                   "--configs-click",str(project)],check=True,timeout=45)
   current=json.loads(project.read_bytes())["tattoos"][0]["spec"]
   assert current.get("configs_only",False)==enabled and not current["shop"],current
   call("build_project",project=str(dest),output=str(root),name=name,tattoo_outputs=["esx"])
   assert not list((root/name).rglob("shop_tattoo.meta"))
   configs=list((root/name).rglob("esx-tattooshop.lua.txt"))
   assert len(configs)==int(enabled),configs
   if enabled:
    assert "testmark_m" in configs[0].read_text()
    call("import_project",source=str(root/name),destination=str(root/"restored"),gender="male",addon=True)
    restored=json.loads((root/"restored/pack.vcloth").read_bytes())
    assert restored["tattoos"][0]["spec"].get("configs_only"),restored["tattoos"][0]["spec"]
    assert restored["tattoo_outputs"]==["esx"]
    call("build_project",project=str(root/"restored"),output=str(root),name="rebuilt")
    assert next((root/"rebuilt").rglob(configs[0].name)).read_bytes()==configs[0].read_bytes()
    assert not list((root/"rebuilt").rglob("shop_tattoo.meta"))
   else:
    assert not list((root/name).rglob("vcloth-tattoo-configs.json"))
  print("Native tattoo mouse toggle, save, reopen, ESX inclusion and removal passed")
  sys.exit(0)
 call('build_project',project=str(dest),output=str(root),name='ink')
 import xml.etree.ElementTree as ET
 presets=[row for f in (root/'ink').rglob('*.xml') for row in ET.parse(f).findall('.//presets/Item') if row.findtext('nameHash')=="testmark_m"]
 assert len(presets)==1
 assert presets[0].findtext("type")==("TYPE_BADGE" if badge else "TYPE_TATTOO")
 if badge:
  for filename in ["shop_tattoo.meta","esx-tattooshop.lua.txt","illenium-tattoos.lua.txt","AllTattoos.json"]:
   assert not list((root/"ink").rglob(filename)),filename
  call("edit_tattoo",project=str(dest),destination=str(root/"listed"),tattoo=0,badge=False,shop=True)
  call("edit_tattoo",project=str(root/"listed"),destination=str(root/"badge"),tattoo=0,badge=True)
  converted=json.loads((root/"badge/pack.vcloth").read_bytes())["tattoos"][0]["spec"]
  assert converted["badge"] and not converted["shop"]
 flag=presets[0].find("usesTintColor")
 assert (flag is not None and flag.get("value")=="true") is tinted
 assert call('verify_resource',source=str(root/'ink'))['valid']
 call('import_project',source=str(root/'ink'),destination=str(root/'reopen'),gender='male',addon=True)
 restored,=json.loads((root/'reopen/pack.vcloth').read_bytes())['tattoos']
 for key in ['name','female','zone','position','scale','rotation','shop','uses_tint_color','badge']:
  assert restored['spec'][key]==spec[key],(key,restored)
 import zipfile
 archive=root/'copy.dctexport'
 with zipfile.ZipFile(archive,'w') as z:
  z.write(src,src.name)
  for asset in data.iterdir():
   if asset.is_file():z.write(asset,"data/"+asset.name)
 call("import_durty_project",source=str(archive),destination=str(root/"archive"))
 assert json.loads((root/"archive/pack.vcloth").read_bytes())["tattoos"][0]["spec"]==spec
 call("import_durty_project",source=str(archive),destination=str(root/"selected"),items=[0])
 assert not json.loads((root/"selected/pack.vcloth").read_bytes()).get("tattoos")
 if '--desktop' in sys.argv:
  subprocess.run([sys.executable,"scripts/test_windows_dialog.py",sys.argv[1],"--native-ink",str(src),str(data)],check=True)
 print("Native Durty decoration import, managed artwork, resource and ZIP round trips, selection passed")
