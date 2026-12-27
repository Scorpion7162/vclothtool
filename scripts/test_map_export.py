"""Check independent normal/specular export caps with a real Legacy YDD."""
import tempfile,sys,json,subprocess,shutil
import os,struct,zlib,pathlib
def entries(path):
 b=zlib.decompress(path.read_bytes()[16:],-15)
 ptr=lambda at:struct.unpack_from('<Q',b,at)[0]&0xfffffff
 def array(at):return [ptr(ptr(at)+8*i) for i in range(struct.unpack_from('<H',b,at+8)[0])]
 result={}
 for d in array(48):
  g=ptr(d+16)
  if not g or not ptr(g+8):continue
  for t in array(ptr(g+8)+48):
   n=ptr(t+40)
   result[b[n:b.index(b'\0',n)].decode()]=struct.unpack_from('<HH',b,t+80)
 return result

source=next(pathlib.Path(os.environ["VCLOTH_SAMPLE"]).glob("*^jbib_007_u.ydd"))
original=source.read_bytes()
assert entries(source)=={"normal":(1024,1024),"spec":(1024,1024)}
with tempfile.TemporaryDirectory() as temp:
 root=pathlib.Path(temp)
 shutil.copyfile(source,root/"coat.ydd")
 project=root/"pack.vcloth"
 for role in ("normal","spec"):
  limits=[1024,512,2048] if role=="normal" else [1024,2048,512]
  item=dict(gender="female",slot="jbib",index=0,suffix="u",model="coat.ydd",textures=[],build_map_limits=limits)
  project.write_text(json.dumps(dict(addon=True,items=[item])))
  request=dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name="build_project",arguments=dict(project=str(project),output=temp,name=role)))
  result=json.loads(subprocess.check_output([sys.argv[1],"--mcp"],input=(json.dumps(request)+"\n").encode(),timeout=90))["result"]
  assert not result.get("isError"),result
  output=next((root/role).rglob("*.ydd"))
  expected=entries(source)
  expected[role]=(512,512)
  assert entries(output)==expected,entries(output)
  print(role,entries(output))
 assert original==(root/"coat.ydd").read_bytes()==source.read_bytes()
