"""Synthetic UUID sidecar fixture. Run from repo root with msgpack, lz4 and the native test package."""
import sys,pathlib

import msgpack,lz4.block
f=pathlib.Path('target/durty-native-export/export/single.dctpackage')
x=msgpack.unpackb(f.read_bytes(),strict_map_key=False)
u=msgpack.Unpacker();u.feed(x[0].data)
d=msgpack.unpackb(b''.join(lz4.block.decompress(b,n) for b,n in zip(x[1:],u)),strict_map_key=False)

import subprocess,tempfile,copy,uuid,json
from pathlib import Path
a=d['AppearanceItemsData']
row=d['ClothData'][0]
second=copy.deepcopy(row)
second['Position']+=1
def uid():return str(uuid.uuid4())
for item,key,ext in [(second,"MainPath","ydd"),(second["Textures"][0],"FilePath","ytd")]:
 old=item["Id"]
 item["Id"]=uid()
 a[item["Id"]]=a[old]
 item[key]=uid()+"."+ext
d['ClothData'].append(second)
for key in ['FirstPersonModelFilePath','AlternationModelFilePathTwo','AlternationModelFilePathThree']:
 k=uid()
 second[key]=k+'.ydd'
 a[k]=a[row['Id']]
physics=uid()
second['MeshPhysicsFilePath']=physics+'.yld'
a[physics]=b'synthetic physics payload'
def check(items,ok=True):
 b=msgpack.packb(d,use_bin_type=True)
 blocks=[b[i:i+65536] for i in range(0,len(b),65536)]
 with tempfile.TemporaryDirectory() as tmp:
  src=Path(tmp)/'test.dctpackage'
  src.write_bytes(msgpack.packb([msgpack.ExtType(98,b''.join(msgpack.packb(len(z)) for z in blocks)),*[lz4.block.compress(z,store_size=False) for z in blocks]],use_bin_type=True))
  out=Path(tmp)/'project'
  req=dict(jsonrpc='2.0',id=1,method='tools/call',params=dict(name='import_durty_project',arguments=dict(source=str(src),destination=str(out),items=items)))
  res=json.loads(subprocess.check_output([sys.argv[1],'--mcp'],input=(json.dumps(req)+'\n').encode()))
  if not ok:
   assert res['result']['isError'] and not out.exists(),str(res)[:250]
   return
  assert (out/'pack.vcloth').exists(),str(res)[:350]
  saved=json.loads((out/'pack.vcloth').read_text(encoding='utf8'))['items']
  assert len(saved)==len(items)
  if 1 in items:
   garment=next(i for i in saved if i['index']==second['Position'])
   assert len(garment['alternates'])==3
   assert all((out/path).read_bytes()==a[row['Id']] for path in garment['alternates'])
   assert (out/garment['physics']).read_bytes()==a[physics]
check([0,1])
check([1])
del a[physics]
check([1],False)
check([0])
print('Package multi-select, three alternates, physics, missing asset and independent selection passed')

