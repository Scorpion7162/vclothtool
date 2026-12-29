"""Windows release regression. Exercise actual native dialogs in a test-owned process.
Use --project-frame --full-check 1470 (or 100000) with VCLOTH_SAMPLE at 100% DPI
to time repeated validation of 28 shared textures per garment. No real project is edited.
Add --startup-bounds to report the first silhouette sampling interval and capture
overhead without changing the legacy launch clock or the polling cadence.
"""
import ctypes as c, time, subprocess, tempfile, pathlib, sys, os, json
from ctypes import wintypes as w
if not __debug__:
 raise SystemExit("Run desktop checks with Python assertions enabled")
partial_pack="--partial-pack" in sys.argv
workspace_colour="--workspace-colour" in sys.argv
shared_favourite="--ux-shared-favourite" in sys.argv
if shared_favourite:
 assert os.environ.get("VCLOTH_TEST_DESKTOP","").startswith("vcloth-test-")
 if set(sys.argv[2:])!={"--project-frame","--ux-shared-favourite"}:
  raise SystemExit("Use --project-frame --ux-shared-favourite on the isolated desktop")
if workspace_colour:
 assert os.environ.get("VCLOTH_TEST_DESKTOP","").startswith("vcloth-test-")
 if set(sys.argv[2:])!={"--project-frame","--workspace-colour"}:
  raise SystemExit("Use --project-frame --workspace-colour on the isolated desktop")
if "--mixed-ytd" in sys.argv:
 assert os.environ.get("VCLOTH_TEST_DESKTOP","").startswith("vcloth-test-")
 if set(sys.argv[2:])!={"--project-frame","--ux-optimize","--mixed-ytd"}:
  raise SystemExit("Use --project-frame --ux-optimize --mixed-ytd on the isolated desktop")
if "--batch-pages" in sys.argv:
 assert os.environ.get("VCLOTH_TEST_DESKTOP","").startswith("vcloth-test-")
 if set(sys.argv[2:])!={"--project-frame","--ux-optimize","--batch-pages"}:
  raise SystemExit("Use --project-frame --ux-optimize --batch-pages on the isolated desktop")
if partial_pack and not {"--project-frame","--ux-pack-supplied"}.issubset(sys.argv):
 raise SystemExit("Use --partial-pack with --project-frame --ux-pack-supplied")
if "--invalidate-shared" in sys.argv and not {"--project-frame","--browse-outfit","--shared-browse"}.issubset(sys.argv):
 raise SystemExit("Use --invalidate-shared with --project-frame --browse-outfit --shared-browse")
if __package__:
 from .win32_fixture import capture, post, windows_for_pid
else:
 from win32_fixture import capture, post, windows_for_pid
u=c.windll.user32
startup=subprocess.STARTUPINFO()
startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
startup.wShowWindow=0
exe=pathlib.Path(sys.argv[1]).resolve()
# Compare managed assets and temporary roots on the same side of Windows junctions.
sandbox=tempfile.TemporaryDirectory(dir=pathlib.Path(tempfile.gettempdir()).resolve())
env=dict(os.environ,LOCALAPPDATA=sandbox.name)
switch_update="--switch-update" in sys.argv
if switch_update:
 assert os.environ.get("VCLOTH_TEST_DESKTOP","").startswith("vcloth-test-")
 if set(sys.argv[2:])!={"--project-frame","--ux-updates","--saved-channel","--switch-update"}:
  raise SystemExit("Use --project-frame --ux-updates --saved-channel --switch-update on the isolated desktop")
if "--desktop-soak" in sys.argv:
 assert os.environ.get("VCLOTH_TEST_DESKTOP","").startswith("vcloth-test-")
 assert {"--project-frame","--first-visits","--require-gpu"}.issubset(sys.argv)
if "--ux-locked-save" in sys.argv:
 assert os.environ.get("VCLOTH_TEST_DESKTOP","").startswith("vcloth-test-")
 if "--project-frame" not in sys.argv or {"--ux-offline-save","--restart-offline"}.intersection(sys.argv):
  raise SystemExit("Use --project-frame --ux-locked-save on the isolated desktop")
if "--cleanup-migrate" in sys.argv and not {"--ux-clean-all","--cleanup-map"}.issubset(sys.argv):
 raise SystemExit("Use --cleanup-migrate with --project-frame --ux-clean-all --cleanup-map")
if "--cleanup-missing" in sys.argv and set(sys.argv[2:])!={"--project-frame","--ux-clean-all","--cleanup-missing"}:
 raise SystemExit("Use --project-frame --ux-clean-all --cleanup-missing alone on the isolated desktop")
if "--cleanup-look" in sys.argv and set(sys.argv[2:])!={"--project-frame","--ux-clean-all","--cleanup-look"}:
 raise SystemExit("Use --project-frame --ux-clean-all --cleanup-look alone on the isolated desktop")
if "--ux-clean-all" in sys.argv:
 assert os.environ.get("VCLOTH_TEST_DESKTOP","").startswith("vcloth-test-")
 if set(sys.argv[2:])-{"--cleanup-map","--cleanup-migrate","--cleanup-missing","--cleanup-look"}!={"--project-frame","--ux-clean-all"}:
  raise SystemExit("Use --project-frame --ux-clean-all [--cleanup-map [--cleanup-migrate]] on the isolated desktop")
if "--ux-diagnostics" in sys.argv:
 assert os.environ.get("VCLOTH_TEST_DESKTOP","").startswith("vcloth-test-")
 if "--project-frame" not in sys.argv:
  raise SystemExit("Use --project-frame --ux-diagnostics on the isolated desktop")
if "--digest-live" in sys.argv and (not {"--project-frame","--locate-live"}.issubset(sys.argv) or {"--retry-live","--distinct-models"}.intersection(sys.argv)):
 raise SystemExit("Use --project-frame --locate-live --digest-live with the default two different textures")
if "--ux-browser-keys" in sys.argv and not {"--project-frame","--distinct-models"}.issubset(sys.argv):
 raise SystemExit("Use --ux-browser-keys with --project-frame --distinct-models")
repeat_look="--repeat-look" in sys.argv
single_look="--single-look" in sys.argv or repeat_look
if single_look:
 assert os.environ.get("VCLOTH_TEST_DESKTOP","").startswith("vcloth-test-")
 if not {"--project-frame","--ux-optimise-look","--distinct-models"}.issubset(sys.argv):
  raise SystemExit("Use --single-look with --project-frame --ux-optimise-look --distinct-models")
if "--ux-context" in sys.argv and ("--project-frame" not in sys.argv or "--distinct-models" in sys.argv):
 raise SystemExit("Use --project-frame --ux-context with the default two different textures")
if "--repair-makeup" in sys.argv and not {"--map-limits","--profile-art"}.issubset(sys.argv):
 raise SystemExit("Use --repair-makeup with --map-limits --profile-art")
if "--wire-selection" in sys.argv and not {"--ped-fixture","--preview-pins","--project-frame"}.issubset(sys.argv):
 raise SystemExit("Use --wire-selection with --project-frame --ped-fixture --preview-pins")
if "--split-pin" in sys.argv and "--project-frame" not in sys.argv:
 raise SystemExit("Use --split-pin with --project-frame")
if "--pinned-slot" in sys.argv:
 assert os.environ.get("VCLOTH_TEST_DESKTOP","").startswith("vcloth-test-")
 if set(sys.argv[2:])!={"--project-frame","--pinned-slot"}:
  raise SystemExit("Use --project-frame --pinned-slot on the isolated desktop")
if "--ped-variant" in sys.argv and not {"--ped-fixture","--preview-pins","--project-frame"}.issubset(sys.argv):
 raise SystemExit("Use --ped-variant with --project-frame --ped-fixture --preview-pins")
if "--pin-ui" in sys.argv and not {"--preview-pins","--project-frame"}.issubset(sys.argv):
 raise SystemExit("Use --pin-ui WIDTH with --project-frame --preview-pins")
if "--outfit-page" in sys.argv and "--library-pace" not in sys.argv:
 raise SystemExit("Use --outfit-page with --project-frame --library-pace COUNT")
if "--ped-fixture" in sys.argv:
 import shutil
 ped=pathlib.Path(os.environ["VCLOTH_PED_DIR"])
 dest=pathlib.Path(sandbox.name)/"vClothTool"/"peds"/"mp_f_freemode_01"
 dest.mkdir(parents=True)
 for f in ped.iterdir():
  if f.is_file() and f.suffix.lower() in (".ydd",".ytd"):shutil.copyfile(f,dest/f.name)
 assert any(dest.glob("head_*.ydd")),"Provide female freemode components"
 print("ped files",len(list(dest.iterdir())),flush=True)
if "--ux-updates" in sys.argv:
 from hashlib import sha256
 test_updates_root=pathlib.Path(sandbox.name)
 channel=test_updates_root/"private channel"
 channel.mkdir()
 payload=b"staging fixture - do not execute"
 if switch_update:
  # Use the candidate itself with a distinct inert overlay and synthetic version.
  payload=exe.read_bytes()+b"\nprivate staged startup test\n"
 new_hash=sha256(payload).hexdigest()
 new_version="97.0.0"
 (channel/"vClothTool.exe").write_bytes(payload)
 manifest=json.dumps(dict(channel="vclothtool-private-windows-x64-v1",version=new_version,sha256=new_hash)).encode()
 (channel/"update.json").write_bytes(manifest)
 if "--saved-channel" in sys.argv:
  env.pop("VCLOTH_UPDATE_FOLDER",None)
  env.pop("VCLOTH_UPDATE_SHA256",None)
 else:env.update(VCLOTH_UPDATE_FOLDER=str(channel),VCLOTH_UPDATE_SHA256=sha256(manifest).hexdigest())
launch=[exe]
if "--shop-recovery-desktop" in sys.argv:
 from test_shop_recovery_desktop import build_fixture, verify_recovery
 shop_project,shop_resource=build_fixture(exe,pathlib.Path(sandbox.name),env)
 launch.append(shop_project)
if "--map-limits" in sys.argv:
 import shutil,struct,zlib
 project=pathlib.Path(sandbox.name)/"limits.vcloth"
 shutil.copyfile(pathlib.Path("target/base-head.ydd"),project.with_name("head.ydd"))
 body=bytearray(512+524288)
 struct.pack_into("<QB",body,48,0x50000040,1)
 struct.pack_into("<Q",body,64,0x50000050)
 struct.pack_into("<Q",body,120,0x50000150)
 struct.pack_into("<HH",body,160,1024,512)
 body[168:172]=b"DXT1"
 body[173]=2
 struct.pack_into("<Q",body,192,0x60000000)
 names=[]
 for role in ["diffuse","normal","specular"]:
  body[336:352]=("cloth_"+role).encode().ljust(16,b"\0")
  names.append(role+".ytd")
  project.with_name(names[-1]).write_bytes(struct.pack("<4sIII",b"RSC7",13,0x08000000,0xd800000a)+zlib.compress(body,wbits=-15))
 project.write_text(json.dumps(dict(addon=True,items=[dict(gender="male",slot="head",index=0,suffix="r",model="head.ydd",textures=names)])))
 if "--map-mark" in sys.argv:
  jacket=next(pathlib.Path(os.environ["VCLOTH_SAMPLE"]).glob("*^jbib_007_u.ydd"))
  shutil.copyfile(jacket,project.with_name("coat.ydd"))
  items=[dict(gender="male",slot="head",index=i,suffix="r",model="head.ydd",textures=[name])
         for i,name in enumerate(names)]
  items.append(dict(gender="female",slot="jbib",index=0,suffix="u",model="coat.ydd",textures=[]))
  project.write_text(json.dumps(dict(addon=True,items=items,map_limits=[512,1024,512])))
 if "--profile-art" in sys.argv:
  body[336:368]=b"mp_fm_faov_eyebrowm_008".ljust(32,b"\0")
  project.with_name("diffuse.ytd").write_bytes(struct.pack("<4sIII",b"RSC7",13,0x08000000,0xd800000a)+zlib.compress(body,wbits=-15))
  project.write_text(json.dumps(dict(addon=True,items=[],makeup={"mp_fm_faov_eyebrowm_008.ytd":"diffuse.ytd"})))
 launch.append(project)
if "--native-face" in sys.argv:
 import shutil
 face_root=pathlib.Path(os.environ["VCLOTH_FACE_FIXTURES"]).resolve()
 project=pathlib.Path(sandbox.name)/"face.vcloth"
 shutil.copyfile(face_root/"base-head.ydd",project.with_name("head.ydd"))
 project.write_text(json.dumps(dict(addon=True,items=[dict(gender="male",slot="head",index=0,suffix="r",model="head.ydd",textures=[])])))
 launch.append(project)
if "--outfit-perf" in sys.argv:
 root=pathlib.Path(sandbox.name)
 sample=pathlib.Path(os.environ["VCLOTH_SAMPLE"]).parent
 project=root/"layers.vcloth"
 outfit=root/"look.voutfit"
 items=[]
 for slot in ["jbib","lowr","feet","hair","accs","teef","berd","hand"]:
  folder=sample/slot
  model=next(folder.glob("*"+slot+"_000_?.ydd"),None)
  tex=next(folder.glob("*"+slot+"_diff_000_a_*.ytd"),None)
  if slot=="jbib" and ("--rig-orbit" in sys.argv or "--live-pose" in sys.argv):
   model=pathlib.Path(os.environ["VCLOTH_RIG_SAMPLE"])
   tex=next(folder.glob("*jbib_diff_"+model.stem.split("_")[-2]+"_a_*.ytd"))
  if not model or not tex:continue
  for asset in [model,tex]:(root/(slot+asset.suffix)).write_bytes(asset.read_bytes())
  items.append(dict(gender="female",slot=slot,index=0,suffix=model.stem[-1],model=slot+".ydd",textures=[slot+".ytd"]))
 assert len(items)>=3
 project.write_text(json.dumps(dict(addon=True,items=items)))
 args=dict(project=str(project),destination=str(outfit),item=0,texture=0,camera=[0.,0.,1.],pan=[0.,0.],
           layers=[dict(item=i,texture=0,hidden=False) for i in range(1,len(items))])
 msg=dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name="save_outfit",arguments=args))
 response=subprocess.check_output([exe,"--mcp"],input=(json.dumps(msg)+chr(10)).encode(),env=env,timeout=60)
 assert outfit.exists(),response
 launch.append(project)
if "--tattoo-group" in sys.argv:
 group_project=pathlib.Path(sys.argv[-1])
 launch.append(group_project)
if "--layer-roundtrip" in sys.argv and ("--paint-cycles" in sys.argv or not {"--project-frame","--ux-editor"}.issubset(sys.argv)):
 raise SystemExit("Use --layer-roundtrip with --project-frame --ux-editor without --paint-cycles")
if "--paint-cycles" in sys.argv and not {"--project-frame","--ux-editor"}.issubset(sys.argv):
 raise SystemExit("Use --paint-cycles COUNT with --project-frame --ux-editor")
project_probes={"--library-drag","--library-pace","--draft-tabs","--library-scroll","--close-clean","--close-save","--full-check","--close-tabs","--tab-cycles"}.intersection(sys.argv)
if project_probes and ("--project-frame" not in sys.argv or len(project_probes)>1):
 raise SystemExit("Use --project-frame with just one project probe")
if "--project-frame" in sys.argv or "--port-review" in sys.argv:
 sample=pathlib.Path(os.environ["VCLOTH_SAMPLE"])
 test_root=pathlib.Path(sandbox.name)
 project_file=test_root/"viewport.vcloth"
 if "--ux-diagnostics" in sys.argv:
  project_file=test_root/"PrivateWardrobe874.vcloth"
 for asset,pattern in [("shirt.ydd","*jbib_000_u.ydd"),("shirt.ytd","*jbib_diff_000_a_uni.ytd")]:
  (test_root/asset).write_bytes(next(sample.glob(pattern)).read_bytes())
 (test_root/"second.ydd").write_bytes((test_root/"shirt.ydd").read_bytes())
 # An identical mesh can completely hide the recovered layer in the pixel check.
 if {"--preview-pins","--distinct-models","--broken-pin"}.intersection(sys.argv):
  (test_root/"second.ydd").write_bytes(pathlib.Path(os.environ["VCLOTH_RIG_SAMPLE"]).read_bytes())
 (test_root/"second.ytd").write_bytes(next(sample.glob("*jbib_diff_000_b_uni.ytd")).read_bytes())
 if "--distinct-models" in sys.argv:
  assert (test_root/"second.ydd").read_bytes()!=(test_root/"shirt.ydd").read_bytes()
  # Keep texture bytes identical so the pixel difference must come from the YDD.
  (test_root/"second.ytd").write_bytes((test_root/"shirt.ytd").read_bytes())
  print("Distinct YDD fixtures with identical external texture dictionaries")
 project_file.write_text(json.dumps(dict(addon=True,items=[dict(gender="female",slot="jbib",index=i,
     suffix="u",model=name+".ydd",textures=[name+".ytd"]) for i,name in enumerate(("shirt","second"))])))
 if shared_favourite:
  fixture=json.loads(project_file.read_bytes())
  fixture["items"][1]["model"]=fixture["items"][0]["model"]
  project_file.write_text(json.dumps(fixture))
 if workspace_colour:
  # Two rows share the very same YDD path and default look. Only row two
  # can show the other colour. Restoring either index alone must fail.
  fixture=json.loads(project_file.read_bytes())
  fixture["items"][1].update(model="shirt.ydd",textures=["shirt.ytd","second.ytd"])
  project_file.write_text(json.dumps(fixture))
 if "--mixed-ytd" in sys.argv:
  import struct,zlib
  def largest_map(path):
   data=zlib.decompress(path.read_bytes()[16:],-15)
   def pointer(offset):return struct.unpack_from("<I",data,offset)[0]&0xfffffff
   entries=pointer(48)
   count=struct.unpack_from("<H",data,56)[0]
   return max(max(struct.unpack_from("<HH",data,pointer(entries+8*i)+80)) for i in range(count))
  small=test_root/"small.ytd"
  small.write_bytes(next(sample.glob("*jbib_diff_080_a_uni.ytd")).read_bytes())
  assert largest_map(small)<512<largest_map(test_root/"shirt.ytd")
  fixture=json.loads(project_file.read_bytes())
  # Linked files let us assert the exact original path even after saving.
  fixture.update(link_assets=True,texture_limit=512)
  fixture["items"][0]["textures"].append(small.name)
  project_file.write_text(json.dumps(fixture))
 if "--batch-pages" in sys.argv:
  fixture=json.loads(project_file.read_bytes())
  fixture["texture_limit"]=512
  for n in range(1,9):
   name=f"page-{n}.ytd"
   (test_root/name).write_bytes((test_root/"shirt.ytd").read_bytes())
   fixture["items"][0]["textures"].append(name)
  project_file.write_text(json.dumps(fixture))
 if "--ux-clean-all" in sys.argv:
  # Separate filenames ensure cleanup compares contents, including the
  # repeated A dictionary and the byte-identical model for the other gender.
  fixture=json.loads(project_file.read_bytes())
  fixture["keep_ids_on_remove"]=False
  first=fixture["items"][0]
  for index,name,gender in [(2,"repeat","female"),(3,"male","male")]:
   for suffix in (".ydd",".ytd"):
    (test_root/(name+suffix)).write_bytes((test_root/("shirt"+suffix)).read_bytes())
   fixture["items"].append(dict(first,index=index,gender=gender,model=name+".ydd",textures=[name+".ytd"]))
  if "--cleanup-missing" in sys.argv:
   # Project open validates every asset. Simulate losing a file only after
   # the first garment is visible, and only inside this temporary project.
   missing_model=test_root/"unavailable.ydd"
   missing_model.write_bytes((test_root/"shirt.ydd").read_bytes())
   missing_textures=["unavailable_a.ytd","unavailable_b.ytd"]
   for name,source in zip(missing_textures,["second.ytd","shirt.ytd"]):
    (test_root/name).write_bytes((test_root/source).read_bytes())
   missing_row=dict(first,slot="lowr",index=7,model=missing_model.name,textures=missing_textures,
                    tags=["KeepMissing"],texture_labels={"0":"Original B","1":"Original A"})
   fixture["items"].append(missing_row)
  project_file.write_text(json.dumps(fixture))
  cleanup_original=project_file.read_bytes()
  cleanup_sources={f:f.read_bytes() for f in test_root.glob("*.y?d")}
  assert cleanup_sources[test_root/"shirt.ytd"]!=cleanup_sources[test_root/"second.ytd"],"Use distinct A and B textures"
  if "--cleanup-look" in sys.argv:
   from mcp_driver import mcp_client
   check_cleanup=mcp_client(exe,timeout=30,env=env)
   cleanup_look=test_root/"viewport.vcloth.outfits"/"Original.voutfit"
   cleanup_look.parent.mkdir()
   # Keep the comparison outfit outside the project library so only row 0
   # is protected. A gap-free outfit alone would not prove colour A survived.
   comparison_look=test_root/"ColourB.voutfit"
   for row,path in enumerate((cleanup_look,comparison_look)):
    check_cleanup("save_outfit",project=project_file,destination=path,item=row,texture=0,
                  camera=[0,0,1],pan=[0,0],layers=[])
   def cleanup_pixels(path):
    import io
    from PIL import Image
    png=check_cleanup("preview_outfit",project=project_file,outfit=path,size=512)
    return Image.open(io.BytesIO(png)).convert("RGB").tobytes()
   original_archive=cleanup_look.read_bytes()
   original_colour=cleanup_pixels(cleanup_look)
   assert original_colour!=cleanup_pixels(comparison_look),"Expected visually distinct A and B colours"
   def verify_cleanup_look():
    saved,=check_cleanup("list_outfits",project=project_file,include_gaps=True)["outfits"]
    assert saved["name"]=="Original" and not saved["missing"],saved
    assert cleanup_look.read_bytes()==original_archive,"Cleanup rewrote the saved outfit"
    assert cleanup_pixels(cleanup_look)==original_colour,"Saved outfit changed colour"
 if "--ux-diagnostics" in sys.argv:
  fixture=json.loads(project_file.read_bytes())
  fixture["items"][0].update(labels={"en":"PrivateJacket874"},tags=["PrivateTag874"],
                             texture_labels={"0":"PrivateColour874"})
  project_file.write_text(json.dumps(fixture))
  diagnostics_original=project_file.read_bytes()
 if "--ux-page-keys" in sys.argv:
  fixture=json.loads(project_file.read_bytes())
  first=fixture["items"][0]
  fixture["items"]=[]
  for n in range(48):
   model=test_root/f"shirt{n:02}.ydd"
   model.write_bytes((test_root/"shirt.ydd").read_bytes())
   fixture["items"].append(dict(first,index=n,model=model.name))
  project_file.write_text(json.dumps(fixture))
 if "--ux-journal" in sys.argv:
  fixture=json.loads(project_file.read_bytes())
  fixture["link_assets"]=True
  project_file.write_text(json.dumps(fixture))
 if "--ux-compare-marked" in sys.argv:
  fixture=json.loads(project_file.read_bytes())
  from test_rage_formats import rewrite
  alt=test_root/"alt.ytd"
  alt.write_bytes((test_root/"shirt.ytd").read_bytes())
  rewrite(alt,21,bytes((12,235,12,255)))
  for item in fixture["items"]:
   item["textures"].append(alt.name)
  for ix in range(2,5):
   source=fixture["items"][ix%2]
   name=f"garment{ix}.ydd"
   (test_root/name).write_bytes((test_root/source["model"]).read_bytes())
   fixture["items"].append(dict(source,index=ix,model=name))
  project_file.write_text(json.dumps(fixture))
 if "--retry-live" in sys.argv:
  assert "--locate-live" in sys.argv
  fixture=json.loads(project_file.read_bytes())
  same_name=test_root/"healthy"/"shirt.ytd"
  same_name.parent.mkdir()
  same_name.write_bytes((test_root/"second.ytd").read_bytes())
  fixture["items"][1]["textures"]=["healthy/shirt.ytd"]
  project_file.write_text(json.dumps(fixture))
 if "--ux-layer-pages" in sys.argv:
  fixture=json.loads(project_file.read_bytes())
  first=fixture["items"][0]
  fixture["items"]=[first]
  source=pathlib.Path(os.environ["VCLOTH_PED_DIR"])/"jbib_015_u.ydd"
  for n in range(1,40):
   name=f"layer{n:02}.ydd"
   (test_root/name).write_bytes(source.read_bytes())
   fixture["items"].append(dict(first,index=n,model=name,textures=[],keep_preview=0))
  project_file.write_text(json.dumps(fixture))
 if "--ux-rename-series" in sys.argv:
  fixture=json.loads(project_file.read_bytes())
  fixture["items"]=[dict(fixture["items"][i%2],index=i,labels={"en":f"Original {i}","fr":f"Test {i}"}) for i in range(19)]
  project_file.write_text(json.dumps(fixture))
 if "--ux-browser-keys" in sys.argv:
  # The folder contains project row 1. Folding it leaves two different
  # meshes with identical texture dictionaries, so only geometry can pass.
  fixture=json.loads(project_file.read_bytes())
  (test_root/"variant.ydd").write_bytes((test_root/"shirt.ydd").read_bytes())
  (test_root/"variant.ytd").write_bytes(next(sample.glob("*jbib_diff_000_b_uni.ytd")).read_bytes())
  fixture["items"][1]["index"]=2
  fixture["items"].insert(1,dict(fixture["items"][0],index=1,model="variant.ydd",
      textures=["variant.ytd"],source_group="Variants"))
  project_file.write_text(json.dumps(fixture))
 if "--mesh-matches" in sys.argv:
  from test_uv_islands import mesh_data
  import struct,zlib
  models=[test_root/(name+".ydd") for name in ("shirt","second","third")]
  positions=set()
  buffers=set()
  header,original,_,_=mesh_data(models[0],positions,buffers)
  reordered="--reordered-geometry" in sys.argv
  assert len(positions)>100
  for model,delta in zip(models[1:],(0. if reordered else .002,.04)):
   data=bytearray(original)
   for pos in positions:
    x,=struct.unpack_from("<f",data,pos)
    struct.pack_into("<f",data,pos,x+delta)
   if "--rendered-matches" not in sys.argv:
    # Permute faces, then optionally reverse vertex storage and remap indices.
    seen=set()
    for base,count,stride,start,length in buffers:
     assert length%3==0
     if reordered and base not in seen:
      seen.add(base)
      data[base:base+count*stride]=b"".join(data[p:p+stride] for p in reversed(range(base,base+stride*count,stride)))
     for j in range(0,length,3):
      ia,ib,ic=struct.unpack_from("<3H",original,start+2*j)
      face=[count-1-v if reordered else v for v in (ib,ic,ia)]
      struct.pack_into("<3H",data,start+2*(length-3-j),*face)
    assert buffers and data!=original
   compressor=zlib.compressobj(wbits=-15)
   model.write_bytes(header+compressor.compress(data)+compressor.flush())
  fixture=json.loads(project_file.read_bytes())
  fixture["items"].append(dict(fixture["items"][1],model="third.ydd",index=2))
  if "--rendered-matches" in sys.argv:
   from test_rage_formats import rewrite,colour
   for name,rgb in (("shirt",0xf800),("second",31)):
    rewrite(test_root/(name+".ytd"),b"DXT1",colour(rgb))
   fixture["items"][0]["textures"]=["shirt.ytd","second.ytd"]
   fixture["items"][1]["textures"]=["second.ytd","shirt.ytd"]
  project_file.write_text(json.dumps(fixture))
 supplied_pack=bool({"--ux-pack-supplied","--ux-optimised-migration"}.intersection(sys.argv))
 if single_look:
  # The supplied Rencloth maps are already 512 px. Use two different shirts
  # sharing the same oversized texture bytes to expose accidental bulk edits.
  fixture=json.loads(project_file.read_bytes())
  if repeat_look:
   # Use the same 2048 px texture on both rows, then reduce only row one twice.
   large=next(sample.glob("*jbib_diff_085_b_uni.ytd")).read_bytes()
   for name in ("shirt.ytd","second.ytd"):(test_root/name).write_bytes(large)
  fixture["texture_limit"]=1024 if repeat_look else 512
  project_file.write_text(json.dumps(fixture))
 elif supplied_pack or "--ux-optimise-look" in sys.argv or "--ux-motion-library" in sys.argv:
  items=[]
  for folder,gender,slot,suffix,count in (("rencloth","female","lowr","r",12),("rencloth2","male","jbib","u",4)):
   src=pathlib.Path("target")/folder
   model,=src.glob("*.ydd")
   textures=sorted(src.glob("*.ytd"))
   assert len(textures)==count
   for asset in [model,*textures]:(test_root/asset.name).write_bytes(asset.read_bytes())
   items.append(dict(gender=gender,slot=slot,index=0,suffix=suffix,model=model.name,textures=[f.name for f in textures]))
  if partial_pack:
   # Both otherwise identical rows reference one unreadable dictionary. The
   # optimiser must report it once, preserve both rows and convert valid maps.
   malformed=test_root/"partial_bad.ytd"
   malformed.write_bytes(b"RSC7\x00truncated")
   items[1]["textures"].append(malformed.name)
   items.append(dict(items[1],index=1))
  project_file.write_text(json.dumps(dict(addon=True,texture_limit=512,items=items)))
 if "--ux-pack-plan" in sys.argv or "--ux-pack-merge" in sys.argv:
  from test_rage_formats import rewrite
  rewrite(test_root/"shirt.ytd",21,bytes((12,50,200,255)))
  rewrite(test_root/"second.ytd",21,bytes((12,50,200,127)))
  if "--map-wipe" in sys.argv:
   # Each 4x4 block has 16 alpha values but DXT5 can retain only eight.
   # Keep this map at native size. The solid shirt still shrinks to 4x4.
   import zlib
   path=test_root/"second.ytd"
   raw=path.read_bytes()
   data=zlib.decompress(raw[16:],-15)
   solid=bytes((12,50,200,127))*4096
   assert data.count(solid)==1
   pattern=b"".join(bytes((12,50,200,120+x%4+4*(y%4))) for y in range(64) for x in range(64))
   path.write_bytes(raw[:16]+zlib.compress(data.replace(solid,pattern),wbits=-15))
  # The third row shares its resources with the first. Count the garment
  # twice for comparison but count its stored bytes only once.
  fixture=json.loads(project_file.read_bytes())
  fixture["keep_ids_on_remove"]=False
  assert (test_root/"shirt.ydd").read_bytes()==(test_root/"second.ydd").read_bytes()
  fixture["items"].append(dict(fixture["items"][0],index=2))
  if "--ux-skipped" in sys.argv:
   fixture["items"][1]["collection"]="different"
  if "--cross-gender" in sys.argv:
   assert "--ux-pack-merge" in sys.argv
   fixture["items"].append(dict(fixture["items"][0],gender="male"))
  project_file.write_text(json.dumps(fixture))
 if "--ux-alternate" in sys.argv:
  fixture=json.loads(project_file.read_bytes())
  fixture["items"]=fixture["items"][:1]
  (test_root/"broken.ydd").write_bytes(b"not a drawable")
  fixture["items"][0]["alternates"]=["second.ydd","broken.ydd"]
  project_file.write_text(json.dumps(fixture))
 if "--compare-issues" in sys.argv:
  import zipfile
  items=[]
  with zipfile.ZipFile(pathlib.Path(__file__).resolve().parents[1]/"assets"/"freemode.zip") as rigs:
   (test_root/"pinned.ytd").write_bytes(rigs.read("mp_m_freemode_01/jbib_diff_000_a_uni.ytd"))
   for i,slot in enumerate(["lowr"]+["jbib","hair"]*15):
    name=f"{slot}_{i:03}_u.ydd"
    source="lowr_000_r.ydd" if i==0 else f"{slot}_000_u.ydd"
    (test_root/name).write_bytes(rigs.read("mp_m_freemode_01/"+source))
    items.append(dict(gender="male",slot=slot,index=i,suffix="u",model=name,
                      textures=["pinned.ytd"] if slot=="jbib" else []))
  items[1]["keep_preview"]=0
  project_file.write_text(json.dumps(dict(addon=True,items=items)))
 if "--project-issue" in sys.argv:
  fixture=json.loads(project_file.read_bytes())
  fixture["makeup"]={"mp_fm_faov_eyebrowm_008.ytd":"shirt.ytd"}
  project_file.write_text(json.dumps(fixture))
  original=project_file.read_bytes()
 if "--split-pin" in sys.argv:
  fixture=json.loads(project_file.read_bytes())
  names=["shirt.ytd","second.ytd"]*27
  fixture["items"][0].update(textures=names,keep_preview=53,texture_labels={i:f"Variation {i}" for i in range(54)})
  project_file.write_text(json.dumps(fixture))
  originals={path:path.read_bytes() for path in test_root.glob("*.y?d")}
 if "--ux-conflict" in sys.argv:
  fixture=json.loads(project_file.read_bytes())
  fixture["addon"]=False
  fixture["items"][1]["index"]=0
  project_file.write_text(json.dumps(fixture))
 if "--ux-damaged" in sys.argv:
  (test_root/"second.ytd").write_bytes(b"not a texture dictionary")
 if "--selection-burst" in sys.argv and "--distinct-models" not in sys.argv:
  fixture=json.loads(project_file.read_bytes())
  # Both rows use the same mesh. The first row is an independent reference
  # for the second variation on the second row, at the exact orbit angle.
  fixture["items"][1]["textures"].append("shirt.ytd")
  project_file.write_text(json.dumps(fixture))
 if "--repack-uv" in sys.argv or "--ux-context" in sys.argv:
  fixture=json.loads(project_file.read_bytes())
  fixture["items"][0]["textures"].append("second.ytd")
  project_file.write_text(json.dumps(fixture))
 if "--repair-overrides" in sys.argv:
  fixture=json.loads(project_file.read_bytes())
  (test_root/"shirt.ydd").write_bytes(pathlib.Path(os.environ["VCLOTH_RIG_SAMPLE"]).read_bytes())
  fixture["items"][0].update(build_embedded_limits={"normal":512,"missing_map":1024})
  project_file.write_text(json.dumps(fixture))
 if "--sparse-preview" in sys.argv:
  fixture=json.loads(project_file.read_bytes())
  first,second=fixture["items"]
  fixture["addon"]=False
  fixture["items"].append(dict(first,index=2))
  # A contrasting texture stands in for blank A so a wrong selection is measurable.
  first.update(textures=["shirt.ytd","second.ytd"],reserved_textures=[0],texture_gaps=[0])
  project_file.write_text(json.dumps(fixture))
 if "--marked-thumbs" in sys.argv:
  fixture=json.loads(project_file.read_bytes())
  fixture["items"][1]["textures"]*=28
  project_file.write_text(json.dumps(fixture))
 if "--equip-effects" in sys.argv:
  fixture=json.loads(project_file.read_bytes())
  fixture["items"][0]["slot"]="lowr" if "--leg-effects" in sys.argv else "accs"
  project_file.write_text(json.dumps(fixture))
 if project_probes.intersection({"--library-drag","--library-pace","--draft-tabs","--library-scroll","--close-clean","--close-save","--full-check"}):
  count=int(sys.argv[sys.argv.index(next(iter(project_probes)))+1])
  assert 256<=count<=100_000
  fixture=json.loads(project_file.read_bytes())
  row=fixture["items"][0]
  if "--close-clean" in sys.argv or "--full-check" in sys.argv:row["textures"]=["shirt.ytd"]*28
  # Exercise new thumbnail requests without replicating a full creator library.
  for n in range(64):
   (test_root/f"shirt{n:02}.ydd").write_bytes((test_root/"shirt.ydd").read_bytes())
  fixture["items"]=[dict(row,index=n,model=f"shirt{n%64:02}.ydd") for n in range(count)]
  if "--real-library" in sys.argv:
   import re,shutil
   assert "--full-check" in sys.argv
   fixture["items"]=[]
   validation_folders=count if "--per-garment-folders" in sys.argv else 128
   if "--per-garment-folders" in sys.argv:
    assert "--validation-folders" in sys.argv
   for gender in ("female","male"):
    parent=sample.parent.parent/f"[{gender}]"
    for category in sorted(parent.iterdir()):
     if len(fixture["items"])==count:break
     if not category.is_dir():continue
     maps={}
     for texture in sorted(category.glob("*.ytd")):
      match=re.fullmatch(r"(.+\^.+)_diff_(\d+)_.*",texture.stem)
      if match:maps.setdefault(match.groups(),[]).append(texture)
     for model in sorted(category.glob("*.ydd")):
      if len(fixture["items"])==count:break
      match=re.fullmatch(r"(.+\^.+)_(\d+)(?:_([a-z]))?",model.stem)
      if not match:continue
      prefix,idx,suffix=match.groups()
      textures=maps.get((prefix,idx),[])
      group=pathlib.Path()
      if "--validation-folders" in sys.argv:
       group=pathlib.Path(f"collection-{len(fixture['items'])%validation_folders:03}")
       (test_root/group).mkdir(exist_ok=True)
      for asset in [model,*textures]:
       dest=test_root/group/asset.name
       assert not dest.exists()
       shutil.copyfile(asset,dest)
      fixture["items"].append(dict(gender=gender,slot=prefix.split("^")[-1],index=int(idx),
           suffix=suffix or "",model=str(group/model.name),textures=[str(group/t.name) for t in textures]))
   assert len(fixture["items"])==count
   if "--dense-variations" in sys.argv:
    # Use distinct files, not hard links, for a split-drawable stress pack.
    # Only the temporary project is written. Padding copies share map content.
    assert count==1500 and "--validation-folders" in sys.argv
    padding=min(sample.glob("*.ytd"),key=lambda p:p.stat().st_size).read_bytes()
    for index,item in enumerate(fixture["items"]):
     parent=pathlib.Path(item["model"]).parent
     for n in range(len(item["textures"]),28):
      name=parent/f"extra_{index}_{n}.ytd"
      with (test_root/name).open("xb") as f:f.write(padding)
      item["textures"].append(str(name))
    print("Padded to at least 28 distinct texture paths per garment",flush=True)
   print("Real garment copies",count,"external textures",sum(len(r["textures"]) for r in fixture["items"]),flush=True)
  if "--library-pace" in sys.argv and "--grouped-fixture" in sys.argv:
   for n,item in enumerate(fixture["items"]):
    item["source_group"]=f"collection-{n%100}"
  project_file.write_text(json.dumps(fixture))
 if "--first-visits" in sys.argv:
  fixture=json.loads(project_file.read_bytes())
  fixture["items"].pop()
  for n in range(1,13):
   model=next(sample.glob(f"*jbib_{n:03}_u.ydd"))
   tex=next(sample.glob(f"*jbib_diff_{n:03}_a_*.ytd"))
   for asset in (model,tex):(test_root/asset.name).write_bytes(asset.read_bytes())
   fixture["items"].append(dict(fixture["items"][0],index=n,model=model.name,textures=[tex.name]))
  project_file.write_text(json.dumps(fixture))
 if "--pinned-slot" in sys.argv:
  # Start with a head-only character. Add a matching default lower body
  # later so the scene section count catches even coincident geometry.
  test_ped=test_root/"vClothTool"/"peds"/"mp_f_freemode_01"
  test_ped.mkdir(parents=True)
  for name in ("head_000_r.ydd","head_diff_000_a_whi.ytd"):
   (test_ped/name).write_bytes((pathlib.Path(os.environ["VCLOTH_PED_DIR"])/name).read_bytes())
  leg_folder=sample.parent/"lowr"
  leg_mesh=test_root/"trousers.ydd"
  leg_map=test_root/"trousers.ytd"
  leg_mesh.write_bytes(next(leg_folder.glob("*lowr_000_u.ydd")).read_bytes())
  leg_map.write_bytes(next(leg_folder.glob("*lowr_diff_000_a_uni.ytd")).read_bytes())
  fixture=json.loads(project_file.read_bytes())
  fixture["items"][1]=dict(gender="female",slot="lowr",index=0,suffix="u",model=leg_mesh.name,
                            textures=[leg_map.name],keep_preview=0)
  project_file.write_text(json.dumps(fixture))
  pinned_files={f:f.read_bytes() for f in (project_file,leg_mesh,leg_map,test_root/"shirt.ydd",test_root/"shirt.ytd")}
 if "--browse-outfit" in sys.argv:
  fixture=json.loads(project_file.read_bytes())
  for slot in ["lowr","feet","hair","accs","teef","berd","hand"]:
   folder=sample.parent/slot
   model=next(folder.glob("*"+slot+"_000_?.ydd"),None)
   tex=next(folder.glob("*"+slot+"_diff_000_a_*.ytd"),None)
   if not model or not tex:continue
   for asset in [model,tex]:(test_root/(slot+asset.suffix)).write_bytes(asset.read_bytes())
   fixture["items"].append(dict(gender="female",slot=slot,index=0,suffix=model.stem[-1],model=slot+".ydd",textures=[slot+".ytd"],keep_preview=0))
  assert len(fixture["items"])>=5
  if "--invalidate-shared" in sys.argv:
   accessory=sample.parent.parent/os.environ.get("VCLOTH_ACCESSORY","[male]")/"accs"
   fixture["items"]=fixture["items"][:2]
   (test_root/"second.ydd").write_bytes(next(accessory.glob("*accs_002_u.ydd")).read_bytes())
   fixture["items"][1].update(slot="accs",textures=[])
  project_file.write_text(json.dumps(fixture))
 if "--broken-pin" in sys.argv:
  fixture=json.loads(project_file.read_bytes())
  fixture["items"][1]["keep_preview"]=0
  (test_root/"broken.ydd").write_bytes(b"not a drawable")
  fixture["items"].append(dict(gender="female",slot="jbib",index=2,suffix="u",model="broken.ydd",textures=[],keep_preview=0))
  if "--multiple-broken" in sys.argv:
   valid=fixture["items"].pop(1)
   for n in [3,4]:
    name=f"broken{n}.ydd"
    (test_root/name).write_bytes(b"bad model")
    fixture["items"].append(dict(fixture["items"][1],model=name,index=n))
   fixture["items"].append(valid)
  project_file.write_text(json.dumps(fixture))
 if "--obj-sequence" in sys.argv:
  fixture=json.loads(project_file.read_bytes())
  fixture["items"][0]["textures"]=[]
  project_file.write_text(json.dumps(fixture))
  sequence=test_root/"sequence"
  sequence.mkdir()
  for filename,apex in [("frame_10.obj",1),("FRAME_2.OBJ",0),("frame_1.obj",-1)]:
   (sequence/filename).write_text(f"v -1 0 -1\nv 1 0 -1\nv {apex} 0 1\nf 1 2 3\n")
 if "--ux-offline-save" in sys.argv:
  drive=test_root/"removable"
  drive.mkdir()
  for src in [project_file,*test_root.glob("*.ydd"),*test_root.glob("*.ytd")]:
   src.rename(drive/src.name)
  project_file=drive/project_file.name
 if {"--migrate-merged","--migrate-combined","--migrate-automatic"}.intersection(sys.argv):
  from merge_fixture import create_pair
  from mcp_driver import mcp_client
  from file_snapshot import snapshot
  source=test_root/"migration-input"
  source.mkdir()
  seed,project,_,merge_model,merge_textures=create_pair(source)
  call=mcp_client(exe,timeout=90,cwd=source,env=env)
  resources={"old":"summer","new":"winter"} if "--renamed-collections" in sys.argv else {"old":"pack","new":"pack"}
  automatic="--migrate-automatic" in sys.argv
  combined=automatic or "--migrate-combined" in sys.argv
  mixed="--fixed-collection" in sys.argv
  if mixed:assert automatic and "--renamed-collections" in sys.argv
  def collection_for(which,i):return "pack" if mixed and i>=14 else resources[which]
  def previous_id(i):return divmod(i%14 if mixed else i,7 if automatic else 14)
  def final_id(i):return divmod(i%14 if mixed else i,14) if automatic else divmod((i+14)%28,26)
  if automatic:
   # Two independent merges. Both final drawables have identical bytes
   # so matching on the converted variation fingerprint alone is ambiguous.
   fixture=json.loads(project.read_bytes())
   base=fixture["items"][0]
   merge_textures=merge_textures[:14]*2
   fixture["items"]=[dict(base,index=i,collection="pack" if mixed and i>=2 else "",tags=[f"group-{i//2}"],
      textures=base["textures"][7*(i%2):7*(i%2+1)]) for i in range(4)]
   fixture["keep_ids_on_remove"]=False
   project.write_text(json.dumps(fixture))
  call("build_project",project=project,output=source/"old",name=resources["old"])
  if automatic:
   project_file=project
  else:
   merged=source/"merged"
   result=call("merge_duplicate_models",project=project,destination=merged,items=[0,1],keep=1)
   impact=pathlib.Path(result["impact"])
   project_file=merged/"pack.vcloth"
  if combined:
   fixture=json.loads(project_file.read_bytes())
   fixture["texture_limit"]=512
   before_save=json.dumps(fixture).encode()
   project_file.write_bytes(before_save)
 launch.append(project_file)
 if "--invalid-manifest" in sys.argv:
  invalid=json.loads(project_file.read_bytes())
  invalid["texture_limit"]=256
  invalid_bytes=json.dumps(invalid).encode()
  project_file.write_bytes(invalid_bytes)
 if "--older-recovery" in sys.argv:
  archived=project_file.read_bytes()
  history=test_root/"viewport.vcloth.history"
  history.mkdir()
  (history/"vcloth-save-00000000000000000001.bak").write_bytes(archived)
  missing=json.loads(archived)
  missing["items"][0]["model"]="absent.ydd"
  (history/"vcloth-save-00000000000000000002.bak").write_text(json.dumps(missing))
  (test_root/"viewport.vcloth.bak").write_bytes(b"corrupt previous save")
  draft=json.loads(archived)
  draft["items"].pop()
  (test_root/"viewport.vcloth.draft").write_text(json.dumps(draft))
  project_file.write_bytes(b"corrupt current save")
if "--compare-panel" in sys.argv:
 sample=pathlib.Path(os.environ["VCLOTH_SAMPLE"])
 base=pathlib.Path(sandbox.name)
 (base/"shirt.ydd").write_bytes(next(sample.glob("*jbib_000_u.ydd")).read_bytes())
 comparison_projects=[base/"before.vcloth",base/"after.vcloth"]
 for version,project in enumerate(comparison_projects):
  project.write_text(json.dumps(dict(addon=True,review_duplicates=bool(version),items=[dict(gender="female",slot="jbib",index=i,
      suffix="u",model="shirt.ydd",textures=[],labels={"en":"Saffron" if i==31 else f"Garment {i}"},
      tags=[f"tag-{version}-{i}"]) for i in (range(32) if version==0 else reversed(range(32)))])))
 comparison_originals=[project.read_bytes() for project in comparison_projects]
 launch.append(comparison_projects[0])
if "--quick-look" in sys.argv:
 quick_model=pathlib.Path(sys.argv[-1]).resolve()
 quick_source=quick_model.read_bytes()
 launch.append(quick_model)
if "--loose-art-zip" in sys.argv:
 launch.append(pathlib.Path(sys.argv[-1]).resolve())
if "--review-models" in sys.argv:
 model_project=pathlib.Path(sandbox.name)/"review.vcloth"
 model_project.write_text(json.dumps(dict(addon=True,items=[])))
 launch.append(model_project)
if "--managed-makeup" in sys.argv:
 makeup_source=pathlib.Path(sys.argv[-1]).resolve()
 if "--mixed-art" in sys.argv:
  from PIL import Image
  import shutil
  supplied=list(makeup_source.rglob("*.ytd"))
  assert len(supplied)==1,"Supply a folder containing exactly one makeup YTD"
  mixed_source=pathlib.Path(sandbox.name)/"mixed-art"
  mixed_source.mkdir()
  shutil.copyfile(supplied[0],mixed_source/supplied[0].name)
  makeup_expected={supplied[0].name:supplied[0].read_bytes()}
  for extension,slot in zip(("png","dds"),("mp_fm_faov_eyebrowm_008","mp_fm_faov_eyebrowm_007")):
   assert slot+".ytd" not in makeup_expected,"Fixture slot conflicts with generated artwork"
   image=Image.new("RGBA",(256,128),(128,30,10,0))
   image.paste((128,30,10,255),(0,0,128,128))
   image.save(mixed_source/(slot+"."+extension))
   makeup_expected[slot+".ytd"]=None
  makeup_source=mixed_source
 makeup_project=pathlib.Path(sandbox.name)/"makeup.vcloth"
 makeup_project.write_text(json.dumps(dict(addon=True,items=[])))
 launch.append(makeup_project)
if "--detached-recovery" in sys.argv:
 import uuid,hashlib,shutil
 base=pathlib.Path(sandbox.name)
 sample=pathlib.Path(os.environ["VCLOTH_SAMPLE"])
 offline=base/"disconnected"/"original.vcloth"
 keydir=base/"vClothTool"/"recovery"/hashlib.sha256(str(offline).encode()).hexdigest()
 keydir.mkdir(parents=True)
 (keydir/"source.json").write_text(json.dumps(str(offline)))
 emergency=keydir/(str(uuid.uuid4())+".pending")
 moved=base/"moved"
 moved.mkdir()
 names=["jbib_000_u.ydd","jbib_diff_000_a_uni.ytd"]
 for name in names:shutil.copy(next(sample.glob("*"+name)),moved/name)
 missing=offline.parent/"stream"
 item=dict(model=str(missing/names[0]),textures=[str(missing/names[1])],gender="female",slot="jbib",suffix="u",index=0,tags=["Recovered"])
 contents=json.dumps(dict(addon=True,link_assets=True,items=[item])).encode()
 emergency.write_bytes(contents)
 if "--mixed-recovery" in sys.argv:
  import msvcrt
  damaged=keydir/(str(uuid.uuid4())+".pending")
  damaged.write_bytes(b'{"items":[')
  locked=keydir/(str(uuid.uuid4())+".pending")
  locked.write_bytes(contents)
  now=time.time()
  for f,age in [(emergency,30),(damaged,20),(locked,10)]:
   os.utime(f,(now-age,now-age))
  held=locked.open("r+b")
  msvcrt.locking(held.fileno(),msvcrt.LK_NBLCK,1)
if "--repair-retry" in sys.argv:
 import shutil
 sample=pathlib.Path(os.environ["VCLOTH_SAMPLE"])
 base=pathlib.Path(sandbox.name)
 project=base/"repair.vcloth"
 assets=base/"repair.vcloth.assets"/"0"
 assets.mkdir(parents=True)
 existing=assets/"jbib_000_u.ydd"
 shutil.copy(next(sample.glob("*jbib_000_u.ydd")),existing)
 original=existing.read_bytes()
 backup=base/"replacement"
 backup.mkdir()
 replacement=backup/"JBIB_DIFF_000_A_UNI.YTD"
 shutil.copy(next(sample.glob("*jbib_diff_000_a_uni.ytd")),replacement)
 (backup/existing.name).write_bytes(b"Do not replace the present model")
 wrong=base/"ambiguous"
 wrong.mkdir()
 for n in ("a","b"):
  (wrong/n).mkdir()
  shutil.copy(replacement,wrong/n/(replacement.name if n=="a" else replacement.name.lower()))
 item=dict(model=existing.relative_to(base).as_posix(),textures=[(assets/replacement.name.lower()).relative_to(base).as_posix()],
           gender="female",slot="jbib",suffix="u",index=0)
 if "--split-repair" in sys.argv:
  second=base/"other textures"
  second.mkdir()
  extra=second/"jbib_diff_000_b_uni.ytd"
  shutil.copy(next(sample.glob("*jbib_diff_000_b_uni.ytd")),extra)
  item["textures"].append((assets/extra.name).relative_to(base).as_posix())
 project.write_text(json.dumps(dict(addon=True,items=[item])))
 if "--draft-repair" in sys.argv:
  draft=pathlib.Path(str(project)+".draft")
  draft_bytes=project.read_bytes()
  if "--local-repair" in sys.argv:
   import uuid,hashlib
   draft=base/"vClothTool"/"recovery"/hashlib.sha256(str(project).encode("utf8")).hexdigest()/(str(uuid.uuid4())+".pending")
   draft.parent.mkdir(parents=True)
   pending=dict(item,model=str(existing),textures=[str(base/name) for name in item["textures"]])
   draft_bytes=json.dumps(dict(addon=True,items=[pending])).encode()
  project.write_text(json.dumps(dict(addon=True,items=[dict(item,textures=[])])))
  time.sleep(.1)
  draft.write_bytes(draft_bytes)
  assert draft.stat().st_mtime_ns>project.stat().st_mtime_ns
 before=project.read_bytes()
 launch.append(project)
if "--turntable-gif" in sys.argv:
 arg=sys.argv.index("--turntable-gif")
 launch.append(pathlib.Path(sys.argv[arg+1]).resolve())
 gif_output=pathlib.Path(sys.argv[arg+2]).resolve()
if any(mode in sys.argv for mode in ("--recover-sound","--recover-flags","--usual-flags")):
 import shutil
 flags_mode="--recover-flags" in sys.argv
 arg=sys.argv.index("--usual-flags" if "--usual-flags" in sys.argv else "--recover-flags" if flags_mode else "--recover-sound")
 project_path=pathlib.Path(sys.argv[arg+1]).resolve()
 if "--usual-flags" not in sys.argv:sound_reference=pathlib.Path(sys.argv[arg+2]).resolve()
 sound_project=pathlib.Path(sandbox.name)/"sound"/project_path.name
 shutil.copytree(project_path.parent,sound_project.parent)
 launch.append(sound_project)
if "--advice-ui" in sys.argv or "--embedded-ui" in sys.argv or "--split-thumbnails" in sys.argv or "--makeup-preview" in sys.argv:
 sample=pathlib.Path(os.environ["VCLOTH_SAMPLE"])
 import shutil
 split_project=pathlib.Path(sandbox.name)/"wardrobe.vcloth"
 files=split_project.with_suffix(".assets")
 files.mkdir()
 def asset(pattern):
  src=next(sample.glob(pattern))
  shutil.copyfile(src,files/src.name)
  return (files/src.name).relative_to(split_project.parent).as_posix()
 garment=dict(gender="female",slot="jbib",index=0,suffix="u",model=asset("*jbib_000_u.ydd"),
              textures=[asset("*jbib_diff_000_a_uni.ytd")]*28)
 if "--makeup-preview" in sys.argv:
  # A real UV-mapped garment supplies a deterministic stand-in for a head.
  garment["slot"]="head"
  garment["textures"]=garment["textures"][:1]
 if "--embedded-ui" in sys.argv:garment["textures"]=garment["textures"][:1]
 if "--shared-alternate" in sys.argv:garment["alternates"]=[garment["model"]]
 split_project.write_text(json.dumps(dict(addon=True,items=[garment])))
 launch.append(split_project)
if "--option-review" in sys.argv:
 import copy, shutil
 sample=pathlib.Path(os.environ["VCLOTH_SAMPLE"])
 option_project=pathlib.Path(sandbox.name)/"options.vcloth"
 files=option_project.with_suffix(".assets")
 files.mkdir()
 def option_asset(pattern):
  src=next(sample.glob(pattern))
  shutil.copyfile(src,files/src.name)
  return (files/src.name).relative_to(option_project.parent).as_posix()
 seed=dict(gender="female",slot="jbib",index=0,suffix="u",
           model=option_asset("*jbib_000_u.ydd"),
           textures=[option_asset("*jbib_diff_000_a_uni.ytd")],
           durty_options=dict(switches=["Motorcycle helmet"],reviewed=False))
 option_rows=[copy.deepcopy(seed) for _ in range(5)]
 for index,row in enumerate(option_rows):row["index"]=index
 option_rows[2]["slot"]="feet"
 option_rows[3]["durty_options"]["switches"]=["Remove hat in vehicles"]
 option_rows[4]["durty_options"]["reviewed"]=True
 option_project.write_text(json.dumps(dict(addon=True,items=option_rows)))
 launch.append(option_project)
if "--duplicate-groups" in sys.argv:
 duplicate_project=pathlib.Path(sandbox.name)/"duplicates.vcloth"
 files=duplicate_project.with_suffix(".assets")
 files.mkdir()
 duplicate_rows=[]
 for group in range(2):
  model=files/("group%d.ydd"%group)
  sample=pathlib.Path(os.environ["VCLOTH_SAMPLE"])
  model.write_bytes(next(sample.glob(f"*jbib_{group:03}_u.ydd")).read_bytes())
  for offset in range(3):
   duplicate_rows.append(dict(gender="female",slot="jbib",index=group*3+offset,
    suffix="u",model=model.relative_to(duplicate_project.parent).as_posix(),
    textures=[],tags=["keep"] if offset==2 else []))
 duplicate_project.write_text(json.dumps(dict(addon=True,items=duplicate_rows)))
 if "--saved-keeper" in sys.argv:
  from mcp_driver import mcp_client
  inspect_merge=mcp_client(exe,timeout=30,env=env)
  keeper=duplicate_project.parent/"duplicates.vcloth.outfits"/"Keeper.voutfit"
  keeper.parent.mkdir()
  inspect_merge("save_outfit",project=duplicate_project,destination=keeper,item=0,texture=0,
                camera=[0,0,1],pan=[0,0],layers=[])
  keeper_bytes=keeper.read_bytes()
 launch.append(duplicate_project)
if "--paired-reopen" in sys.argv:
 launch.append(pathlib.Path(sys.argv[sys.argv.index("--paired-reopen")+1]).resolve())
if "--fps-model" in sys.argv:
 fps_project=pathlib.Path(sys.argv[sys.argv.index("--fps-model")+1])
 launch.append(fps_project)
if "--cancel-open" in sys.argv:
 import shutil
 moved=pathlib.Path(sandbox.name)/"moved.vcloth"
 shutil.copyfile(sys.argv[sys.argv.index("--cancel-open")+1],moved)
 launch.append(moved)
if "--ped-defaults" in sys.argv:
 import shutil
 fixtures=pathlib.Path(os.environ.get("VCLOTH_FACE_FIXTURES","target/face-female"))
 root=pathlib.Path(sandbox.name)
 body_folder=root/"body"
 body_folder.mkdir()
 for source,name in [("base-head.ydd","head_000_r.ydd"),("head_021_r.ydd","head_021_r.ydd")]:
  shutil.copyfile(fixtures/source,body_folder/name)
 project=root/"defaults.vcloth"
 # The active project layer occupies a different slot and stays in the preview.
 model=next(pathlib.Path("target/hat-evidence/countsbuild").rglob("*lowr_000_u.ydd"))
 shutil.copyfile(model,root/"pants.ydd")
 project.write_text(json.dumps(dict(addon=True,items=[dict(gender="female",slot="lowr",
  index=0,suffix="u",model="pants.ydd",textures=[])])))
 launch.append(project)
if project_probes or "--desktop-soak" in sys.argv or "--cache-cycles" in sys.argv or "--posed-visits" in sys.argv:initial_manifest=project_file.read_bytes()
if project_probes.intersection({"--close-clean","--close-save","--full-check"}):
 def fingerprint(asset):
  if "--real-library" in sys.argv:
   import hashlib
   return hashlib.sha256(asset.read_bytes()).digest()
  return asset.read_bytes()
 initial_assets={asset:fingerprint(asset) for asset in test_root.glob("collection-*/*.y*" if "--validation-folders" in sys.argv else "*.y*")}
startup_bounds="--startup-bounds" in sys.argv
launched=time.perf_counter()
if any(opt in sys.argv for opt in ("--outfit-drawn","--tab-settle","--require-gpu","--renderer-badge","--trace-validation")):
 if "--tab-settle" in sys.argv:assert "--tab-cycles" in sys.argv
 pathlib.Path("target").mkdir(exist_ok=True)
 trace=pathlib.Path("target")/f"tab-frames-{os.getpid()}-{time.time_ns()}.log"
 print("Viewport trace",trace,flush=True)
 env["VCLOTH_PROFILE"]="1"
 if "--outfit-drawn" in sys.argv:
  assert "--outfit-perf" in sys.argv and "--hdr-orbit" in sys.argv
  env["GPUI_TRACE_IMAGES"]="1"
 if "--trace-switch" in sys.argv:
  assert "--require-gpu" in sys.argv and ("--browse-outfit" in sys.argv or {"--first-visits","--warm-visits"}.issubset(sys.argv))
  env["GPUI_TRACE_IMAGES"]="1"
 with trace.open("xb") as stream:
  spawn_start=time.perf_counter()
  p=subprocess.Popen(launch,startupinfo=startup,env=env,stderr=stream)
else:
 spawn_start=time.perf_counter()
 p=subprocess.Popen(launch, startupinfo=startup,env=env)
def check_variation_bursts(first,second,advance,read,delay):
 from PIL import ImageChops
 def delta(a,b):
  return sum(ImageChops.difference(a,b).convert("L").histogram()[10:])
 assert delta(first,second)>1000,"Texture references must be visually distinct"
 slot=0
 for count in (1,3,8,15,6,9):
  for index in range(count):
   advance()
   slot^=1
   if index%4==2:delay(.018)
  expected=(second,first)[slot]
  stable=0
  deadline=time.monotonic()+2
  while time.monotonic()<deadline:
   delay(.05)
   current=read()
   stable=stable+1 if delta(current,expected)<500 else 0
   if stable==3:break
  else:
   raise AssertionError(("Texture burst failed to settle",count,slot,delta(current,expected)))
  deadline=time.monotonic()+.25
  while time.monotonic()<deadline:
   delay(.025)
   difference=delta(read(),expected)
   assert difference<500,("Late texture replacement",count,slot,difference)

def viewport_panel(screen):
 # Both toolbars can wrap. Find the backdrop just inside the left edge,
 # then exclude the rounded corners without trimming the garment.
 def backdrop(y):return screen.getpixel((300,y))[:3]==(24,24,24)
 top=next((y for y in range(55,240) if backdrop(y)),None)
 bottom=next((y for y in range(screen.height-35,screen.height-240,-1) if backdrop(y)),None)
 if top is None or bottom is None or bottom<=top+4:return None
 return screen.crop((292,top+2,screen.width-370,bottom-1)).convert("RGB"),top+2

def resize_sample(screen):
 from PIL import Image,ImageChops
 viewport=viewport_panel(screen)
 if viewport is None:return None
 panel,origin_y=viewport
 background=Image.new("RGB",panel.size,panel.getpixel((10,10)))
 contrast=ImageChops.difference(panel,background).convert("L")
 box=contrast.point(lambda x:255 if x>3 else 0).getbbox()
 if not box:return None
 if min(box[0],box[1],panel.width-box[2],panel.height-box[3])<=3:return None
 if abs(box[0]+box[2]-panel.width)>=18 or abs(box[1]+box[3]-panel.height)>=18:return None
 fill=max((box[2]-box[0])/panel.width,(box[3]-box[1])/panel.height)
 if not .87<fill<.96:return None
 x,y=panel.width//2,box[1]+(box[3]-box[1])*3//4
 if contrast.crop((x-2,y-2,x+3,y+3)).getextrema()[0]<=3:return None
 return panel,box,fill,x,y,292,origin_y

def windows():
 return windows_for_pid(p.pid)

def waitfor(pred,*,visible=False):
 for _ in range(80):
  for h,title,cls in windows():
   if pred(title,cls) and (not visible or u.IsWindowVisible(h)):return h
  if p.poll()!=None:break
  time.sleep(.1)
 raise RuntimeError((p.poll(),windows()))

def close_and_wait(process,hwnd,timeout=10):
 post(hwnd,0x10,0)
 code=process.wait(timeout=timeout)
 assert code==0,("Unexpected desktop exit",code)

def staged_child(expected):
 # The launcher has exited. Only attach to the exact executable in our
 # disposable staging folder, with its window on this isolated desktop.
 import _winapi
 class Child:
  def __init__(self,pid,handle):
   self.pid,self.handle=pid,handle
  def poll(self):
   return None if _winapi.WaitForSingleObject(self.handle,0)==_winapi.WAIT_TIMEOUT else _winapi.GetExitCodeProcess(self.handle)
  def kill(self):
   _winapi.TerminateProcess(self.handle,1)
  def wait(self,timeout=10):
   assert _winapi.WaitForSingleObject(self.handle,round(timeout*1000))==_winapi.WAIT_OBJECT_0
   return _winapi.GetExitCodeProcess(self.handle)
  def __del__(self):
   _winapi.CloseHandle(self.handle)
 assert expected.resolve(strict=True).is_relative_to(test_updates_root.resolve())
 u.FindWindowW.restype=w.HWND
 deadline=time.monotonic()+15
 while time.monotonic()<deadline:
  hwnd=u.FindWindowW(None,"vClothTool")
  if hwnd:
   pid=w.DWORD()
   assert u.GetWindowThreadProcessId(w.HWND(hwnd),c.byref(pid))
   handle=_winapi.OpenProcess(0x1000|0x100000|1,False,pid.value)
   child=Child(pid.value,handle)
   image=c.create_unicode_buffer(32768)
   assert c.windll.kernel32.QueryFullProcessImageNameW(w.HANDLE(handle),0,image,c.byref(w.DWORD(len(image))))
   assert pathlib.Path(image.value)==expected,(image.value,expected)
   return child
  time.sleep(.1)
 raise AssertionError("Staged editor did not open")

def wait_cleanup_review(h):
 scale=u.GetDpiForWindow(h)/96
 deadline=time.monotonic()+12
 while time.monotonic()<deadline:
  frame=capture(h)
  if all(frame.getpixel((frame.width//2,round(y*scale)))[:3]==(v,)*3
         for y,v in [(60,17),(180,28),(240,17),(284,28)]):return frame
  time.sleep(.1)
 raise AssertionError("Exact copy review did not appear")

def optimisation_outputs(project):
 return set(project.with_name(project.name+".assets").glob("optimised-*"))

def await_optimisation(project,previous,*,report=True):
 deadline=time.monotonic()+20
 while time.monotonic()<deadline:
  added=optimisation_outputs(project)-previous
  if added:
   output,=added
   assert output.name!="optimised-" and output.is_dir() and not output.is_symlink()
   ready=(output/"optimisation.json").is_file() if report else any(output.rglob("*.ytd"))
   if ready:
    return output
  time.sleep(.1)
 raise AssertionError(("No new project optimisation output",project,previous))

def check_badges_visible(h,require_warnings=True):
 frame=capture(h)
 scale=u.GetDpiForWindow(h)/96
 banner=frame.crop((int(frame.width-350*scale),int(97*scale),frame.width,int(130*scale)))
 colors={rgb:n for n,rgb in banner.getcolors(banner.width*banner.height)}
 return colors.get((24,48,36),0)>400 and (not require_warnings or colors.get((54,41,23),0)>400)

def wait_for_check_results(h,timeout=15,require_warnings=True):
 # The small relink project can be ready without amber recommendations.
 # During a background check these are replaced by the Cancel button.
 deadline=time.monotonic()+timeout
 while time.monotonic()<deadline:
  if check_badges_visible(h,require_warnings):return
  time.sleep(.008)
 raise AssertionError("Pack health badges did not appear")

def check_angle_fit(h,x,y,snapshot):
 from PIL import ImageChops
 time.sleep(.45)
 rotated=snapshot()
 def await_frame(zoomed):
  for _ in range(60):
   time.sleep(.05)
   delta=sum(ImageChops.difference(rotated,snapshot()).convert("L").histogram()[25:])
   if (delta>1000 if zoomed else delta<500):return
  raise AssertionError(("Zoom" if zoomed else "Fit at current angle",delta))
 pos=w.POINT(x,y)
 post(h,0x200,0,x|(y<<16))
 time.sleep(.1)
 assert u.ClientToScreen(w.HWND(h),c.byref(pos))
 # Windows GPUI maps Shift+wheel to horizontal scrolling.
 unmodified_input("zoom",True)
 assert u.PostMessageW(w.HWND(h),0x20a,120<<16,(pos.x&65535)|((pos.y&65535)<<16))
 await_frame(True)
 key(ord("F"))
 await_frame(False)
 print("Fit restored the rotated model after zoom")
def unmodified_input(label,guard_ctrl):
 modifiers=(0x10,0x12,0x5b,0x5c)+((0x11,) if guard_ctrl else ())
 for i in range(300):
  held=[hex(mod) for mod in modifiers if u.GetAsyncKeyState(mod)&0x8000]
  if not held:return
  if i==0:print("Waiting for physical modifiers",held,"before",label,flush=True)
  time.sleep(.05)
 raise AssertionError(("Physical modifier held",label,held))
def key(vk,*,repeat=False):
 # Ctrl+Escape does not dispatch the turntable stop shortcut.
 unmodified_input(hex(vk),vk==0x71 or "--review-picker" in sys.argv or
      ("--project-frame" in sys.argv and vk in (0x1b,0x20,0x26,0x28,ord("R"))))
 bits=(u.MapVirtualKeyW(vk,0)<<16)|1
 # Navigation keys on the dedicated arrow cluster carry the E0 prefix.
 if vk in (0x25,0x26,0x27,0x28):bits|=1<<24
 post(h,0x100,vk,bits)
 # WM_KEYDOWN bit 30 distinguishes auto-repeat from a fresh press.
 if repeat:post(h,0x100,vk,bits|0x40000000)
 post(h,0x101,vk,bits|0xc0000000)

def replay_command(text,*,open_delay=.35,key_delay=.055,ctrl_aware=False):
 key(ord("K") if ctrl_aware and u.GetAsyncKeyState(0x11)&0x8000 else 0x70)
 time.sleep(open_delay)
 for ch in text:
  key(ord(ch))
  time.sleep(key_delay)
 key(0x0d)

def filename(d,path,expected_name=None):
 time.sleep(.5)
 assert u.GetWindowThreadProcessId(d,None)!=u.GetWindowThreadProcessId(h,None)
 edits=[]
 @c.WINFUNCTYPE(w.BOOL,w.HWND,w.LPARAM)
 def find(control,l):
  cls=c.create_unicode_buffer(80)
  u.GetClassNameW(control,cls,80)
  if cls.value=="Edit" and u.IsWindowVisible(control):edits.append(control)
  return True
 for _ in range(60):
  u.EnumChildWindows(d,find,0)
  if edits:break
  time.sleep(.1)
 assert len(edits)==1,(edits,windows())
 if expected_name is not None:
  current=c.create_unicode_buffer(256)
  u.SendMessageW(edits[0],13,len(current),current)
  assert current.value==expected_name,(current.value,expected_name)
 u.SendMessageW(edits[0],12,0,c.c_wchar_p(str(path)))
 post(d,0x111,1)
def batch_review(accept,*,pages=False,change_input=None,impact=None):
 # Check the in-app panel, table header, summary and at least one populated
 # row before sending a key. A native confirmation or busy panel must fail.
 scale=u.GetDpiForWindow(h)/96
 def panel():
  screen=capture(h)
  width=round(min(760,max(540,screen.width/scale-24))*scale)
  x=max(0,(screen.width-width)//2)
  y=max(0,(screen.height-round(420*scale))//2)
  def crop(l,t,r,b):
   return screen.crop((x+round(l*scale),y+round(t*scale),x+round(r*scale),y+round(b*scale)))
  def ink(t,b):
   return sum(crop(16,t,480,b).convert("L").histogram()[115:])
  header=crop(18,92,470,111).convert("RGB")
  if not any(rgb==(48,48,48) and n>header.width*header.height*.65
             for n,rgb in header.getcolors(header.width*header.height)):return None
  if ink(10,40)<55 or ink(41,84)<45 or ink(118,145)<20:return None
  return crop(16,88 if impact else 117,width/scale-16 if change_input or impact else 480,349).convert("L")
 def wait_table(visible=True,previous=None):
  deadline=time.monotonic()+30
  while time.monotonic()<deadline:
   table=panel()
   if (table is not None)==visible and (previous is None or table.tobytes()!=previous.tobytes()):
    return table
   time.sleep(.06)
  capture(h).save("target/batch-review-timeout.png")
  raise AssertionError(("Batch review did not change",visible,windows()))
 first=wait_table()
 if impact:
  def has_values(table):
   # Empty tabs have a single left-aligned message, with no further cells.
   area=table.crop((table.width//2,round(30*scale),table.width,table.height))
   return sum(area.histogram()[115:])>10
  assert has_values(first),"Garment table lacks collection or ID values"
  key(ord("2"))
  ids=wait_table(previous=first)
  assert not has_values(ids),"No existing drawable IDs should move"
  key(ord("3"))
  looks=wait_table(previous=ids)
  assert looks.tobytes()!=first.tobytes(),"Saved outfits returned to Garments"
  if has_values(looks)!=(impact=="saved"):
   for name,table in [("rows",first),("ids",ids),("looks",looks)]:
    table.save("target/folder-review-"+name+".png")
   raise AssertionError("Unexpected saved outfit impact")
  if accept:
   key(ord("1"))
   assert wait_table(previous=looks).tobytes()==first.tobytes(),"Garments did not return to page one"
 if pages:
  key(0x27)
  second=wait_table(previous=first)
  key(0x25)
  assert wait_table(previous=second).tobytes()==first.tobytes(),"Left did not restore the first page"
  key(0x27)
  assert wait_table(previous=first).tobytes()==second.tobytes(),"Right did not restore the second page"
  if change_input:
   change_input()
   key(0x0d)
   refreshed=wait_table(previous=second)
   assert refreshed.tobytes()!=first.tobytes(),"Changed texture count did not refresh the preview"
   # A fresh two-page review must remain navigable before a second approval.
   key(0x27)
   assert wait_table(previous=refreshed).tobytes()==second.tobytes(),"Refreshed review did not reopen at page one"
   key(0x25)
   assert wait_table(previous=second).tobytes()==refreshed.tobytes()
 key(0x0d if accept else 0x1b)
 wait_table(False)

def plan_dialog(name,accept,*,expected_text=None):
 dialog=waitfor(lambda title,cls:cls=="#32770" and title==name)
 # TaskDialog Apply and Cancel, scoped to this test process.
 time.sleep(.4)
 buttons={}
 @c.WINFUNCTYPE(w.BOOL,w.HWND,w.LPARAM)
 def find_button(control,_):
  title=c.create_unicode_buffer(4096)
  u.GetWindowTextW(control,title,len(title))
  buttons[title.value.replace("&","")]=control
  return True
 u.EnumChildWindows(dialog,find_button,0)
 if expected_text:
  assert any(expected_text in text for text in buttons),list(buttons)
 if accept:
  name=next((label for label in ("Apply","OK","Yes") if label in buttons),"Apply")
 else:name="Cancel"
 assert name in buttons,list(buttons)
 post(buttons[name],0xf5,0)
 for _ in range(80):
  if not u.IsWindow(dialog):break
  time.sleep(.05)
 assert not u.IsWindow(dialog),windows()
 time.sleep(.7)

def await_command_palette(query,*,single):
 # The shell window can exist before GPUI accepts keys. Never send the
 # command text to the start screen or Enter to the unfiltered palette.
 deadline=time.monotonic()+8
 retry=time.monotonic()+1
 while p.poll() is None and time.monotonic()<deadline:
  frame=capture(h).convert("L")
  scale=u.GetDpiForWindow(h)/96
  x=frame.width//2
  def strip(y):
   return frame.crop((x-round(90*scale),round(y*scale),x+round(90*scale),round(y*scale)+1))
  # The palette header has a flat input background and keyboard hints.
  hints=frame.crop((x+round(100*scale),round(82*scale),x+round(264*scale),round(109*scale)))
  opened=strip(78).getextrema()==(37,37) and sum(hints.histogram()[100:])>50
  if opened:
   if not single:return
   # A single highlighted result ends the card just below its first row.
   # Allow for DPI rounding and the pointer hovering over that row.
   row=strip(130)
   if row.getextrema()[0]>=45 and any(strip(y).getextrema()==(96,96) for y in range(160,169)):
    return
  elif not single and time.monotonic()>=retry:
   # F1 only opens the palette. Never retry text, Enter or a dialog action.
   unmodified_input("command palette",True)
   key(0x70)
   retry=time.monotonic()+1
  time.sleep(.05)
 raise AssertionError(("Expected one palette result" if single else "Palette did not open",query,windows()))

def artwork_command(query,*,wait_for_single=False):
 unmodified_input("command palette",True)
 key(0x70)
 if wait_for_single:await_command_palette(query,single=False)
 else:time.sleep(.35)
 for ch in query.upper():
  unmodified_input("palette text",True)
  key(ord(ch))
  time.sleep(.055)
 if wait_for_single:await_command_palette(query,single=True)
 unmodified_input("execute command",True)
 key(0x0d)

def artwork_archives(project):
 import zipfile
 original=project.read_bytes()
 source=json.loads(original)
 for portable in (True,False):
  artwork_command("Export project ZIP" if portable else "Export FiveM ZIP")
  path=pathlib.Path(sandbox.name)/("portable.zip" if portable else "resource.zip")
  filename(waitfor(lambda t,k:k=="#32770" and t=="Save As"),path)
  if not portable:
   post(waitfor(lambda t,k:k=="#32770" and t=="Create resource ZIP"),0x111,1)
  for _ in range(150):
   if path.is_file() and zipfile.is_zipfile(path):break
   time.sleep(.1)
  with zipfile.ZipFile(path) as archive:
   assert archive.testzip() is None
   if portable:
    saved=json.loads(archive.read("project.vcloth"))
    assert len(saved.get("items",[]))==len(source.get("items",[]))
    for item,row in zip(saved.get("items",[]),source.get("items",[])):
     assert archive.read(item["model"].replace(chr(92),"/"))==(project.parent/row["model"]).read_bytes()
    assert set(saved.get("makeup",{}))==set(source.get("makeup",{}))
    for name,ref in saved.get("makeup",{}).items():
     assert archive.read(ref.replace(chr(92),"/"))==(project.parent/source["makeup"][name]).read_bytes()
    assert len(saved.get("tattoos",[]))==len(source.get("tattoos",[]))
    for artwork,design in zip(saved.get("tattoos",[]),source.get("tattoos",[])):
     assert archive.read(artwork["png"].replace(chr(92),"/"))==(project.parent/design["png"]).read_bytes()
   else:
    assert "fxmanifest.lua" in archive.namelist(),archive.namelist()
    assert sum(f.endswith(".ytd") for f in archive.namelist())==len(source.get("makeup",{}))+len(source.get("tattoos",[]))+sum(len(i["textures"]) for i in source.get("items",[]))
  assert project.read_bytes()==original
  time.sleep(.5)
 print("Artwork project and resource ZIPs passed")

def build_artwork(query,project):
 original=project.read_bytes()
 if "--art-zip" in sys.argv:artwork_archives(project)
 artwork_command(query)
 resource=pathlib.Path(sandbox.name)/"isolated_art"
 filename(waitfor(lambda t,k:k=="#32770" and t.startswith("Build FiveM resource for")),resource)
 paired="--paired-art" in sys.argv
 legacy=resource
 if paired:
  folder=pathlib.Path(sys.argv[sys.argv.index("--paired-art")+1]).resolve()
  title="Select matching Enhanced assets"
  select_folder(waitfor(lambda t,k:k=="#32770" and t==title),folder,title)
  legacy=resource/"Legacy"/resource.name
 for _ in range(150):
  if (legacy/"fxmanifest.lua").is_file():break
  time.sleep(.1)
 else:raise AssertionError(("No artwork resource",windows()))
 assert original==project.read_bytes()
 assert not list(resource.rglob("*.ydd"))
 files=list(legacy.rglob("*.ytd"))
 assert len(files)==1,files
 if paired:
  enhanced=resource/"Enhanced"/resource.name
  assert (enhanced/"fxmanifest.lua").is_file()
  asset,=enhanced.rglob("*.ytd")
  assert asset.name==files[0].name
  assert asset.read_bytes()==next(folder.rglob(asset.name)).read_bytes()!=files[0].read_bytes()
  print("Separate Legacy and Enhanced artwork payloads verified")
 print("Isolated artwork build preserved project and exported",files[0].name)
 return files[0]
def select_folder(d,folder,title):
 fields=[]
 @c.WINFUNCTYPE(w.BOOL,w.HWND,w.LPARAM)
 def folder_edit(control,l):
  name=c.create_unicode_buffer(100)
  u.GetClassNameW(control,name,100)
  if name.value=="Edit" and u.IsWindowVisible(control):
   fields.append((control,u.GetDlgCtrlID(control)))
  return True
 for _ in range(50):
  u.EnumChildWindows(d,folder_edit,0)
  if fields:break
  time.sleep(.1)
 assert len(fields)==1,fields
 if isinstance(folder,tuple):
  parent=folder[0].parent
  assert all(p.parent==parent for p in folder)
  u.SendMessageW(fields[0][0],12,0,c.c_wchar_p(str(parent)+os.sep))
  post(d,0x111,1)
  time.sleep(.8)
  assert u.IsWindow(d)
  script="""
  Add-Type -AssemblyName UIAutomationClient
  $dialog=[Windows.Automation.AutomationElement]::FromHandle([IntPtr]::new(DIALOG_ID))
  $all=$dialog.FindAll([Windows.Automation.TreeScope]::Descendants,[Windows.Automation.Condition]::TrueCondition)
  $first=$true
  foreach($name in @('replacement','other textures')){
   $item=$all | Where-Object {$_.Current.Name -eq $name -and $_.Current.ControlType.ProgrammaticName -eq 'ControlType.ListItem'} | Select-Object -First 1
   if(!$item){throw ($all.Current.Name -join ',')}
   $sel=$item.GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern)
   if($first){$sel.Select();$first=$false}else{$sel.AddToSelection()}
  }
  """
  subprocess.run(["powershell.exe","-NoProfile","-Command",script.replace("DIALOG_ID",str(d))],check=True,creationflags=subprocess.CREATE_NO_WINDOW)
  time.sleep(.4)
  post(d,0x111,1)
  time.sleep(.8)
  return
 assert u.SendMessageW(fields[0][0],12,0,c.c_wchar_p(str(folder)))
 time.sleep(.4)
 post(d,0x111,1)
 time.sleep(.8)
 if any(hwnd==d and t.startswith(title) for hwnd,t,_ in windows()):
  # Windows may first navigate into the typed directory.
  u.SendMessageW(fields[0][0],12,0,c.c_wchar_p(""))
  post(d,0x111,1)
def bytes_read():
 counters=(c.c_ulonglong*6)()  # IO_COUNTERS.ReadTransferCount
 if not c.windll.kernel32.GetProcessIoCounters(w.HANDLE(int(p._handle)),c.byref(counters)):
  raise c.WinError()
 return counters[3]
def gpu_check(path,sessions,with_project):
   global p,h
   # Launch a project with a known simple surface and identify only this
   # test instance's render worker, independent of any user-opened editor.
   (path.parent/"model.obj").write_text("v -1 0 -1\nv 1 0 -1\nv 0 0 1\nf 1 2 3\n")
   path.write_text(json.dumps({"items":[dict(model="model.obj",textures=[],gender="male",slot="jbib",index=0,suffix="u")],"addon":True}))
   profile=pathlib.Path(sandbox.name)/"gpu-redraw.log"
   with profile.open("wb") as log:
    p=subprocess.Popen([exe,path],startupinfo=startup,env=dict(env,VCLOTH_PROFILE="1"),stderr=log)
   h=waitfor(lambda t,k:t=="vClothTool")
   with_project()
   # A hidden GPUI window may defer the viewport layout and GPU draw.
   u.ShowWindow(h,4)
   # F1 and Ctrl+K share the palette handler. Posting VK_CONTROL does not
   # change Win32 modifier state, and SendInput would target the user's app.
   def render_command(search):
    # Pipe reads can finish before GPUI commits the preceding redraw.
    # Space key events so the Windows message pump translates each letter
    # before the next key reaches the hidden window.
    time.sleep(.35)
    key(ord("K") if u.GetAsyncKeyState(0x11)&0x8000 else 0x70)
    time.sleep(.2)
    # Unique fragments avoid keys bound to shell dialogs.
    query={"antialiasing":"alia","budget":"dge","quality":"qual","renderer":"renderer"}[search]
    for letter in query.upper():
     key(ord(letter))
     time.sleep(.055)
    # Shared surfaces and mapped frames bypass pipe byte counters.
    # Require a newly accepted GPU frame after each palette command.
    time.sleep(.5)
    before=profile.stat().st_size
    key(0x0d)
    for _ in range(160):
     if p.poll() is not None:raise RuntimeError(p.returncode)
     lines=profile.read_bytes()[before:].decode("utf8","replace").splitlines()
     if any(line.startswith("viewport ") and " GPU " in line for line in lines):
      print("Palette redraw passed",search,flush=True)
      return
     time.sleep(.1)
    raise AssertionError(("No accepted GPU frame",search,lines,windows()))
   time.sleep(1)
   render_command("antialiasing")
   render_command("budget")
   render_command("quality")
   query=r"""
$ErrorActionPreference='Stop'
$children=Get-CimInstance Win32_Process -Filter "ParentProcessId = $env:TEST_STUDIO_PID"
foreach($child in $children){
 if($child.ExecutablePath -eq $env:TEST_STUDIO_EXE -and $child.CommandLine -match '--render-worker$'){
  $process=Get-Process -Id $child.ProcessId -ErrorAction Stop
  if($process.Path -ne $env:TEST_STUDIO_EXE){throw 'Unexpected worker path'}
  $process.Kill()
  if(!$process.WaitForExit(15000)){throw 'Worker did not exit'}
  exit 0
 }
}
exit 2
"""
   for attempt in range(8):
    check=subprocess.run(["powershell.exe","-NoProfile","-NonInteractive","-Command",query],
       env=dict(env,TEST_STUDIO_PID=str(p.pid),TEST_STUDIO_EXE=str(exe)),creationflags=subprocess.CREATE_NO_WINDOW,timeout=30)
    if check.returncode==0:break
    assert check.returncode==2 and p.poll() is None
    time.sleep(.25)
   else:raise AssertionError("No isolated renderer for test project")
   # Verify accepted frames, not just that the window survives a dead worker.
   for expected in ("CPU","GPU"):
    if expected=="GPU":render_command("renderer")
    before=profile.stat().st_size
    post(h,0x100,0x74,0x003f0001)  # F5 reloads and renders the project.
    post(h,0x101,0x74,0xc03f0001)
    deadline=time.monotonic()+5
    while time.monotonic()<deadline:
     if p.poll() is not None:raise RuntimeError(p.returncode)
     lines=profile.read_bytes()[before:].decode("utf8","replace").splitlines()
     if any(line.startswith("viewport ") and f" {expected} " in line for line in lines):break
     time.sleep(.02)
    else:raise AssertionError(("No accepted reload frame",expected,lines))
    print("Reload accepted",expected,"frame",flush=True)
   assert p.poll() is None
   close_and_wait(p,h,timeout=15)
   assert not list(sessions.glob("*.session"))
   assert not (sessions.parent/"last-crash.json").exists()
   print("Desktop remained responsive after test-owned GPU worker termination")
try:
 if "--invalid-manifest" in sys.argv:
  plan_dialog("Cannot open project",True)
  h=waitfor(lambda t,k:t=="vClothTool")
  time.sleep(.8)
  assert not any(cls=="#32770" and u.IsWindowVisible(hwnd) for hwnd,_,cls in windows()),windows()
  close_and_wait(p,h)
  assert project_file.read_bytes()==invalid_bytes
  print("Invalid setting reported without relinking or overwriting the project")
  sys.exit(0)
 if "--older-recovery" in sys.argv:
  prompt=waitfor(lambda t,k:k=="#32770" and t=="Open an older backup?")
  post(prompt,0x111,6)
 h=waitfor(lambda t,k:t=='vClothTool')
 window_observed=time.perf_counter()
 if "--ped-defaults" in sys.argv:
  from PIL import ImageChops
  import hashlib

  u.ShowWindow(h,4)
  assert u.SetWindowPos(h,0,0,0,1280,1080,0x16)
  time.sleep(2)
  assert capture(h).size==(1264,1041),"This GUI scenario requires a 100% DPI desktop"
  artwork_command("Add body folder")
  title="Choose a body component folder"
  select_folder(waitfor(lambda t,k:k=="#32770" and t==title),body_folder,title)
  time.sleep(1)

  def ped_click(x,y):
   post(h,0x200,0,x|(y<<16))
   post(h,0x201,1,x|(y<<16))
   post(h,0x202,0,x|(y<<16))

  def preview():
   frame=capture(h)
   return frame.crop((310,180,930,930))

  def delta(a,b):
   return sum(ImageChops.difference(a,b).convert("L").histogram()[20:])

  def expect_preview(reference,changed,label):
   consecutive=0
   for _ in range(60):
    time.sleep(.1)
    difference=delta(reference,preview())
    matches=difference>1000 if changed else difference<250
    consecutive=consecutive+1 if matches else 0
    if consecutive==3:
     print(f"{label}: {difference} changed preview pixels",flush=True)
     return
   capture(h).save("target/ped-defaults-failure.png")
   raise AssertionError((label,difference))

  def confirm(query,title):
   artwork_command(query)
   dialog=waitfor(lambda t,k:k=="#32770" and t==title)
   post(dialog,0x111,6)
   for _ in range(60):
    if not u.IsWindow(dialog):return
    time.sleep(.1)
   raise AssertionError(f"{title} did not close")

  ped_click(1115,140)  # Outfit tab
  time.sleep(1.5)
  initial=preview()
  settings=root/"vClothTool"/"ped-defaults.json"
  assert not settings.exists()
  confirm("Save visible ped defaults","Replace female ped defaults?")
  for _ in range(60):
   if settings.is_file():break
   time.sleep(.1)
  saved=settings.read_bytes()
  choices=json.loads(saved)
  assert set(choices)=={"female:head"},choices
  choice=choices["female:head"]
  expected_model=body_folder/"head_000_r.ydd"
  assert pathlib.Path(choice["model"])==expected_model,choice
  assert choice["texture"] is None,choice
  assert bytes(choice["model_hash"])==hashlib.sha256(expected_model.read_bytes()).digest()
  expect_preview(initial,False,"Save preserved the preview")
  print("Saved exactly the visible head with its model hash",flush=True)

  ped_click(1092,895)  # Next face variant
  expect_preview(initial,True,"Next face changed the preview")
  changed=preview()
  artwork_command("Restore ped defaults")
  expect_preview(initial,False,"Restore returned to the saved face")
  assert settings.read_bytes()==saved

  ped_click(1092,895)
  expect_preview(changed,False,"Next face returned to the alternate")
  confirm("Clear ped defaults","Clear female ped defaults?")
  for _ in range(60):
   if json.loads(settings.read_bytes())=={}:break
   time.sleep(.1)
  else:raise AssertionError("Clear did not remove the persisted default")
  expect_preview(changed,False,"Clear preserved the alternate face")
  artwork_command("Restore ped defaults")
  expect_preview(changed,False,"Restore after clear preserved the alternate face")
  assert json.loads(settings.read_bytes())=={}
  close_and_wait(p,h)
  assert json.loads(settings.read_bytes())=={}
  print("Packaged ped defaults desktop regression passed",flush=True)
  sys.exit(0)
 if "--shop-recovery-desktop" in sys.argv:
  u.ShowWindow(h,4)
  verify_recovery(shop_project,shop_resource,h,key,artwork_command,waitfor,select_folder,capture)
  close_and_wait(p,h)
  sys.exit(0)
 if "--port-review" in sys.argv:
  from PIL import ImageChops
  u.ShowWindow(h,4)
  time.sleep(5)
  capture(h).save("target/port-start.png")
  time.sleep(3)
  source=test_root/"wardrobe"
  dest=test_root/"my_port"
  for edition in ["Legacy","Enhanced"]:
   folder=source/edition/"clothes"
   (folder/"stream").mkdir(parents=True)
   (folder/"fxmanifest.lua").write_text("game 'gta5'")
   (folder/"stream/shirt.ydd").write_bytes((test_root/"shirt.ydd").read_bytes())
   for n in range(7):
    (folder/"stream"/f"texture{n}.ytd").write_bytes((test_root/"shirt.ytd").read_bytes())
  def review_port():
   artwork_command("Port for grzy" if "--grzy-port" in sys.argv else "Port FiveM resource")
   title="Choose a FiveM resource or a Legacy + Enhanced folder"
   select_folder(waitfor(lambda t,k:k=="#32770" and t.startswith(title)),source,title)
   filename(waitfor(lambda t,k:k=="#32770" and t=="Choose a new resource folder name"),dest)
   time.sleep(1.5)
   assert not dest.exists()
   return capture(h).convert("RGB")
  if "--grzy-port" in sys.argv:
   source=pathlib.Path("target/compare-hats").resolve()
   assert source.is_dir()
   review_port().save("target/grzy-port-review.png")
   key(0x0d)
   for _ in range(100):
    if dest.exists():break
    time.sleep(.1)
   old=next(source.glob("*_shop.meta"))
   new=dest/(old.name[:-10]+".meta")
   assert new.read_bytes()==old.read_bytes()
   assert (dest/"fxmanifest.lua").read_bytes()==(source/"fxmanifest.lua").read_bytes().replace(old.name.encode(),new.name.encode())
   assert not (dest/old.name).exists()
   for f in (source/"stream").rglob("*"):
    if f.is_file():assert (dest/f.relative_to(source)).read_bytes()==f.read_bytes()
   print("Windows Port for grzy updated the manifest and preserved metadata and stream bytes")
   sys.exit(0)
  first=review_port()
  first.save("target/port-review.png")
  key(0x27)
  time.sleep(.6)
  assert ImageChops.difference(first,capture(h).convert("RGB")).getbbox()
  key(0x1b)
  time.sleep(.6)
  assert not dest.exists()
  original=review_port()
  key(0x71) # F2 sorts by size
  time.sleep(.5)
  largest=capture(h).convert("RGB")
  assert ImageChops.difference(original,largest).getbbox()
  for ch in "ENHANCED SHIRT":
   key(ord(ch))
   time.sleep(.055)
  time.sleep(.5)
  filtered=capture(h).convert("RGB")
  filtered.save("target/port-filter.png")
  assert ImageChops.difference(largest,filtered).getbbox()
  assert not dest.exists()
  key(0x0d)
  for _ in range(100):
   if dest.exists():break
   time.sleep(.1)
  assert dest.is_dir(),windows()
  for f in source.rglob("*"):
   if f.is_file():
    edition,_,*parts=f.relative_to(source).parts
    assert f.read_bytes()==dest.joinpath(edition,dest.name,*parts).read_bytes()
  print("Paired preview, paging, cancellation, sort and filtered copy of all 18 files passed")
  sys.exit(0)
 if "--gpu-only" in sys.argv:
  close_and_wait(p,h)
  path=pathlib.Path(sandbox.name)/"gpu.vcloth"
  sessions=path.parent/"vClothTool"/"sessions"
  gpu_check(path,sessions,lambda:time.sleep(1))
  sys.exit(0)
 if "--outfit-perf" in sys.argv:
  from PIL import ImageChops
  u.ShowWindow(h,4)
  if "--outfit-drawn" in sys.argv:
   # Allow space for window chrome and panels. Verify the actual draw size below.
   size=(2588,1251) if "--full-canvas" in sys.argv else (1920,1080)
   assert u.SetWindowPos(h,0,0,0,*size,0x16)
  # Allow initial GPU worker startup before sending the command palette keys.
  time.sleep(8)
  artwork_command("Load outfit")
  filename(waitfor(lambda t,k:k=="#32770"),outfit)
  time.sleep(3)
  still=capture(h)
  still.save("target/"+exe.parent.name+"-outfit.png")
  x,y=still.width//2,still.height//2
  def measure_draws(stage):
   import math,re
   def measure(label):
    drag=label=="orbit"
    if label=="run":
     artwork_command("Play animation")
     time.sleep(1)
     area=(x-160,y-160,x+160,y+160)
     pose=capture(h).crop(area).convert("L")
     time.sleep(.35)
     assert sum(ImageChops.difference(pose,capture(h).crop(area).convert("L")).histogram()[12:])>300
    elif drag:
     post(h,0x200,0,x|(y<<16))
     post(h,0x201,1,x|(y<<16))
    else:
     key(ord("R"))
     time.sleep(.7)
    offset=trace.stat().st_size
    start=time.perf_counter()
    while (elapsed:=time.perf_counter()-start)<5:
     if drag:
      dx=int(145*math.sin(elapsed*4))
      post(h,0x200,1,(x+dx)|(y<<16))
     time.sleep(1/240 if drag else .02)
    end=trace.stat().st_size
    if drag:post(h,0x202,0,(x+dx)|(y<<16))
    elif label=="run":artwork_command("Play animation")
    else:key(0x1b)
    chunk=trace.read_bytes()[offset:end]
    sizes=set(re.findall(rb"viewport (\d+x\d+) moving=(?:true|false) render_us=",chunk))
    print("Canvas",sizes,flush=True)
    if "--full-canvas" in sys.argv:assert sizes=={b"1920x1080"},sizes
    frames=re.findall(rb"^gpui draw returned images=\[([0-9, ]+)\]$",chunk,re.MULTILINE)
    rate=len(set(frames))/elapsed
    print(stage,label,len(items),"layers",len(set(frames)),"distinct draws in",round(elapsed,3),"s",round(rate,1),"fps",flush=True)
    time.sleep(.6)
    assert p.poll() is None and rate>0
    return rate
   return [measure(label) for label in ("orbit","turntable","run")]
  if "--shadow-orbit" in sys.argv:
   artwork_command("Ground shadow")
   time.sleep(.8)
   delta=ImageChops.difference(still.convert("L"),capture(h).convert("L"))
   changed=sum(delta.crop((x-370,y+80,x+370,still.height-70)).histogram()[2:])
   assert changed>200,changed
   print("Ground shadow changed",changed,"lower viewport pixels",flush=True)
  if "--full-canvas" in sys.argv:
   artwork_command("Toggle native motion resolution")
   time.sleep(.8)
  if "--outfit-drawn" in sys.argv:
   print("Outfit window",still.size,flush=True)
   rates=measure_draws("Studio")
   still=capture(h)
  if "--hdr-orbit" in sys.argv:
   hdr=root/"directional.hdr"
   hdr.write_bytes(b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 2 +X 4\n"+
                   bytes([220,60,20,129,60,90,110,126,40,60,160,127,20,50,90,126])*2)
   if "--outfit-drawn" in sys.argv:
    # Full preview resolution, four differently coloured light panels.
    row=b"".join(bytes(rgb)*64 for rgb in [(220,60,20,129),(60,90,110,126),(40,60,160,127),(20,50,90,126)])
    hdr.write_bytes(b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 128 +X 256\n"+row*128)
   artwork_command("Load HDR lighting")
   filename(waitfor(lambda t,k:k=="#32770" and "panorama" in t.lower()),hdr)
   time.sleep(1.5)
   region=(x-160,y-160,x+160,y+160)
   lit=capture(h).crop(region).convert("RGB")
   lit.save("target/"+exe.parent.name+"-hdr.png")
   delta=ImageChops.difference(still.crop(region).convert("RGB"),lit)
   changed=sum(delta.convert("L").histogram()[10:])
   assert changed>1000,changed
   print("HDR lighting changed",changed,"viewport pixels")
  if "--outfit-drawn" in sys.argv:
   rates.extend(measure_draws("HDR"))
   close_and_wait(p,h)
   assert min(rates)>=120,rates
   sys.exit(0)
  if "--rig-orbit" in sys.argv:
   def rig_frame():
    return capture(h).crop((x-200,y-230,x+200,y+230)).convert("RGB")
   def rig_change(before,command):
    artwork_command(command)
    time.sleep(.8)
    after=rig_frame()
    delta=sum(ImageChops.difference(before,after).convert("L").histogram()[10:])
    assert delta>50,(command,delta)
    return after
   rest=rig_frame()
   posed=rig_change(rest,"Toggle mesh pose")
   overlay=rig_change(posed,"Toggle skeleton")
   overlay.save("target/rig-overlay.png")
   wire=rig_change(overlay,"Toggle wireframe")
   restored=rig_change(wire,"Toggle wireframe")
   assert sum(ImageChops.difference(restored,overlay).convert("L").histogram()[10:])<100
   print("Pose, skeleton and wireframe commands passed")
  if "--floor-inspection" in sys.argv:
   def floor_frame():
    return capture(h).crop((x-180,y-220,x+180,y+300)).convert("RGB")
   def expect_floor_frame(expected,label):
    deadline=time.perf_counter()+4
    matches=0
    while time.perf_counter()<deadline:
     time.sleep(.1)
     difference=sum(ImageChops.difference(floor_frame(),expected).convert("L").histogram()[10:])
     matches=matches+1 if difference<50 else 0
     if matches==3:return
    capture(h).save("target/floor-"+label+"-timeout.png")
    raise AssertionError((label,difference))
   baseline=floor_frame()
   artwork_command("Pin or release fitting floor")
   time.sleep(1)
   pinned=floor_frame()
   delta=sum(ImageChops.difference(pinned,baseline).convert("L").histogram()[10:])
   assert delta>50,delta
   artwork_command("Toggle floor grid")
   expect_floor_frame(baseline,"restored")
   print("Pinned floor changed",delta,"pixels and cleared cleanly")
   if "--floor-preset" in sys.argv:
    import zipfile
    def save_look(name):
     target=root/(name+".voutfit")
     artwork_command("Save outfit")
     filename(waitfor(lambda t,k:k=="#32770"),target)
     for _ in range(100):
      if target.is_file():break
      time.sleep(.1)
     with zipfile.ZipFile(target) as archive:
      return target,json.loads(archive.read("outfit.json"))["appearance"]
    artwork_command("Pin or release fitting floor")
    time.sleep(.8)
    saved,settings=save_look("pinned")
    assert settings["floor"] and settings["pinned_floor"] is not None
    legacy=root/"legacy.voutfit"
    with zipfile.ZipFile(outfit) as source,zipfile.ZipFile(legacy,"w") as archive:
     manifest=json.loads(source.read("outfit.json"))
     for name in ("floor","pinned_floor","highlight_missing"):
      manifest["appearance"].pop(name,None)
     archive.writestr("outfit.json",json.dumps(manifest))
    damaged=root/"damaged.voutfit"
    with zipfile.ZipFile(damaged,"w") as archive:
     manifest.update(bodies=["body-0.obj"],body_names=["damaged.obj"],camera=[1.5,0.3,2.])
     archive.writestr("outfit.json",json.dumps(manifest))
     archive.writestr("body-0.obj",b"broken geometry")
    artwork_command("Load outfit")
    filename(waitfor(lambda t,k:k=="#32770"),damaged)
    time.sleep(1)
    expect_floor_frame(pinned,"damaged")
    intact,_=save_look("after-damaged")
    with zipfile.ZipFile(intact) as current,zipfile.ZipFile(saved) as original:
     assert json.loads(current.read("outfit.json"))==json.loads(original.read("outfit.json"))
    print("Failed mesh decode preserved the live viewport and complete outfit manifest")
    for path,expected in [(legacy,baseline),(saved,pinned)]:
     artwork_command("Load outfit")
     filename(waitfor(lambda t,k:k=="#32770"),path)
     expect_floor_frame(expected,path.stem)
    _,reopened=save_look("reopened")
    assert reopened["pinned_floor"]==settings["pinned_floor"]
    artwork_command("Toggle floor grid")
    time.sleep(.8)
    print("Desktop save, load, and resave preserved floor pixels and exact pinned height")
  if "--mesh-inspection" in sys.argv:
   def garment():
    return capture(h).crop((x-160,y-160,x+160,y+160)).convert("RGB")
   def changed(a,b):
    return sum(ImageChops.difference(a,b).convert("L").histogram()[10:])
   prior=initial=garment()
   for mode in ["Unlit preview","UV grid","Clay preview","Show mesh normals","Lit preview"]:
    artwork_command(mode)
    time.sleep(.7)
    current=garment()
    difference=changed(prior,current)
    assert difference>100,(mode,difference)
    prior=current
   assert changed(initial,current)<100
   print("All five inspection modes switched and restored the original outfit")
   artwork_command("Show mesh normals")
   time.sleep(.7)
  if "--floor-orbit" in sys.argv:
   def floor_sample():
    return capture(h).crop((x-180,y-220,x+180,y+300)).convert("RGB")
   prior=floor_sample()
   artwork_command("Pin or release fitting floor")
   time.sleep(.8)
   assert sum(ImageChops.difference(prior,floor_sample()).convert("L").histogram()[10:])>50
   print("Fitting floor active during orbit")
  live_pose="--live-pose" in sys.argv
  if live_pose:
   artwork_command("Play animation")
   if "--motion-rates" in sys.argv:
    import bisect
    from PIL import ImageStat
    for rate,period in (("double",1.2),("normal",2.4),("half",4.8),("quarter",9.6)):
     time.sleep(.4)
     artwork_command("Animation speed "+rate)
     time.sleep(.4)
     times,frames=[],[]
     start=time.perf_counter()
     while time.perf_counter()-start<period*1.45:
      image=capture(h).crop((x-160,y-160,x+160,y+160)).convert("L").resize((96,96))
      times.append(time.perf_counter()-start)
      frames.append(image)
      time.sleep(.025)
     def distance(lag):
      diffs=[]
      for i,t in enumerate(times):
       if t>period*.4:break
       j=bisect.bisect_left(times,t+lag)
       j=min((j-1,j),key=lambda n:abs(times[n]-t-lag))
       diffs.append(ImageStat.Stat(ImageChops.difference(frames[i],frames[j])).mean[0])
      return sum(diffs)/len(diffs)
     same,opposite=distance(period),distance(period/2)
     print(rate,period,"s cycle, mean pixel delta at cycle and half cycle",same,opposite,flush=True)
     assert opposite>0 and same<opposite*.4,(rate,same,opposite)
    # The frame-change threshold below is calibrated for normal motion.
    artwork_command("Animation speed normal")
  else:
   key(ord("R"))
  time.sleep(1)
  previous=None
  samples=changes=0
  begin=time.perf_counter()
  while time.perf_counter()-begin<5:
   frame=capture(h).crop((x-160,y-160,x+160,y+160))
   if previous is not None and sum(ImageChops.difference(frame,previous).convert("L").histogram()[10:])>100:changes+=1
   previous=frame
   samples+=1
  elapsed=time.perf_counter()-begin
  print(len(items),"layers",changes/elapsed,"visible changes/s",samples/elapsed,"captures/s")
  if live_pose:
   artwork_command("Play animation")
   time.sleep(.8)
   stopped=capture(h).crop((x-160,y-160,x+160,y+160))
   for _ in range(4):
    time.sleep(.2)
    check=capture(h).crop((x-160,y-160,x+160,y+160))
    assert sum(ImageChops.difference(check,stopped).convert("L").histogram()[10:])<=100,"Pose still moving after pause"
   print("Fixed-camera animation stopped")
  else:
   key(0x1b)
  close_and_wait(p,h)
  assert changes>10
  sys.exit(0)
 if "--map-limits" in sys.argv:
  u.ShowWindow(h,4)
  time.sleep(1.6)
  def map_click(x,y):
   point=x|(y<<16)
   post(h,0x200,0,point)
   time.sleep(.12)
   post(h,0x201,1,point)
   post(h,0x202,0,point)
   time.sleep(.6)
  if "--repair-makeup" in sys.argv:
   base=project.parent
   slot="mp_fm_faov_eyebrowm_008.ytd"
   asset,repair=base/"diffuse.ytd",base/"valid-repair.ytd"
   good,bad=asset.read_bytes(),(base/"normal.ytd").read_bytes()
   repair.write_bytes(good)
   asset.write_bytes(bad)
   original=project.read_bytes()
   pathlib.Path("target").mkdir(exist_ok=True)
   # The setup heading stays fixed across edits. The header can change with
   # hover, and files can reach disk before the worker restores the editor.
   def setup_heading(frame):
    return frame.crop((310,130,540,161)).tobytes()
   def commands_header(frame):
    return frame.crop((frame.width-125,8,frame.width-10,40)).tobytes()
   initial=capture(h)
   ready=setup_heading(initial)
   commands_ready=commands_header(initial)
   def await_repair_ui(palette=False):
    deadline=time.monotonic()+5
    while True:
     frame=capture(h)
     if palette:
      # Keyboard hints are independent of pointer hover and caret blink.
      x=frame.width//2
      hints=frame.crop((x+100,82,x+264,109)).convert("L")
      if sum(hints.histogram()[100:])>50 and setup_heading(frame)!=ready:return
     elif setup_heading(frame)==ready and commands_header(frame)==commands_ready:return
     if time.monotonic()>=deadline:
      frame.save("target/repair-sync-failed.png")
      raise AssertionError(("Expected palette" if palette else "Expected setup",windows()))
     time.sleep(.025)
   def repair_command(query,dialog=False):
    await_repair_ui()
    key(0x70)
    await_repair_ui(palette=True)
    for ch in query.upper():key(ord(ch))
    key(0x0d)
    # Dialog callers synchronize on the exact native title, then wait
    # for setup after responding. Waiting here would block the dialog.
    if not dialog:await_repair_ui()
   def repair_report(label,broken):
    output=base/(label+".json")
    repair_command("Save validation report",dialog=True)
    filename(waitfor(lambda t,k:k=="#32770" and t=="Save As"),output)
    deadline=time.monotonic()+6
    while not output.is_file():
     assert time.monotonic()<deadline,(label,windows())
     time.sleep(.05)
    fatal=[i for i in json.loads(output.read_bytes())["findings"] if i["fatal"]]
    if broken:
     assert len(fatal)==1 and fatal[0]["asset"]==slot and "Missing diffuse" in fatal[0]["detail"],fatal
    else:assert not fatal,fatal
    assert project.read_bytes()==original and asset.read_bytes()==bad and repair.read_bytes()==good
    await_repair_ui()
    if label in ("before","repaired"):
     if broken:
      status=capture(h).crop((120,780,850,815)).tobytes()
      key(0x77)
      deadline=time.monotonic()+5
      while capture(h).crop((120,780,850,815)).tobytes()==status:
       assert time.monotonic()<deadline,"F8 did not present the makeup issue"
       time.sleep(.025)
     else:repair_command("Validate project")
     await_repair_ui()
     capture(h).save(f"target/repair-makeup-{label}.png")
   repair_report("before",True)
   for accept in (False,True):
    repair_command("Replace selected makeup YTD",dialog=True)
    filename(waitfor(lambda t,k:k=="#32770" and t=="Replace "+slot),repair)
    prompt=waitfor(lambda t,k:k=="#32770" and t=="Replace makeup slots?")
    post(prompt,0x111,6 if accept else 7)
    deadline=time.monotonic()+5
    while u.IsWindow(prompt):
     assert time.monotonic()<deadline,windows()
     time.sleep(.05)
    repair_report("repaired" if accept else "cancelled",not accept)
   repair_command("Undo project edit")
   repair_report("undo",True)
   repair_command("Redo project edit")
   repair_report("redo",False)
   repair_command("Save project")
   deadline=time.monotonic()+8
   while project.read_bytes()==original:
    assert time.monotonic()<deadline,"Repaired project was not saved"
    time.sleep(.05)
   saved=json.loads(project.read_bytes())
   assert not saved["items"] and set(saved["makeup"])=={slot},saved
   assert (base/saved["makeup"][slot]).read_bytes()==good
   output=base/"published"
   output.mkdir()
   repair_command("Build resource",dialog=True)
   select_folder(waitfor(lambda t,k:k=="#32770"),output,"")
   post(waitfor(lambda t,k:k=="#32770" and t=="Build resource"),0x111,1)
   published=output/"limits"/"stream"/slot
   deadline=time.monotonic()+10
   while not published.is_file():
    assert time.monotonic()<deadline,windows()
    time.sleep(.05)
   assert published.read_bytes()==good and repair.read_bytes()==good and asset.read_bytes()==bad
   close_and_wait(p,h)
   print("Makeup-only repair, cancellation, undo, redo, save and build preserved source files")
   sys.exit(0)
  if "--profile-copy" in sys.argv:
   base=pathlib.Path(sandbox.name)
   enhanced,other,first,second=[base/name for name in ("paired","other","original","copy")]
   for folder in (enhanced,other,first,second):folder.mkdir()
   for name in ("head.ydd","diffuse.ytd","normal.ytd","specular.ytd"):
    shutil.copyfile(base/name,enhanced/name)
   shutil.copyfile(base/"normal.ytd",enhanced/"diffuse.ytd")
   def choose(query,folder):
    artwork_command(query)
    d=waitfor(lambda t,k:k=="#32770")
    time.sleep(.45)
    select_folder(d,folder,"")
    time.sleep(.7)
   def check_dialog(title,accept,destination=None):
    review=waitfor(lambda t,k:k=="#32770" and t==title)
    text=[]
    @c.WINFUNCTYPE(w.BOOL,w.HWND,w.LPARAM)
    def read_summary(control,l):
     field=c.create_unicode_buffer(4096)
     u.SendMessageW(control,13,len(field),field)
     text.append(field.value)
     return True
    u.EnumChildWindows(review,read_summary,0)
    assert any(str(enhanced) in value for value in text) and not any(str(other) in value for value in text),text
    if destination:
     assert any(str(destination/"limits") in value for value in text),text
    post(review,0x111,1 if accept else 2)
    time.sleep(1)
   def snapshot(parent):
    root=parent/"limits"
    for _ in range(100):
     if len(list(root.rglob("fxmanifest.lua")))==2:break
     time.sleep(.1)
    files={f.relative_to(root):f.read_bytes() for f in root.rglob("*") if f.is_file()}
    for edition in ("Legacy","Enhanced"):
     maps=[data for name,data in files.items() if edition in name.parts and name.suffix==".ytd"]
     assert len(maps)==3 and ((base/"diffuse.ytd").read_bytes() in maps)==(edition=="Legacy"),list(files)
    return files
   if "--profile-art" in sys.argv:
    if "--invalid-art" in sys.argv:
     asset=base/"diffuse.ytd"
     good=asset.read_bytes()
     asset.write_bytes((base/"normal.ytd").read_bytes())
     artwork_command("Build resource")
     time.sleep(1)
     assert not any(k=="#32770" for _,_,k in windows()),windows()
     capture(h).crop((0,728,1260,820)).save("target/artwork-blocked.png")
     key(0x77)
     time.sleep(.7)
     capture(h).crop((0,728,1260,820)).save("target/artwork-issue.png")
     artwork_command("Save validation report")
     report=base/"validation.json"
     filename(waitfor(lambda t,k:k=="#32770"),report)
     for _ in range(60):
      if report.is_file():break
      time.sleep(.1)
     issues=json.loads(report.read_bytes())["findings"]
     assert any(i["fatal"] and i["asset"]=="mp_fm_faov_eyebrowm_008.ytd" and "Missing diffuse" in i["detail"] for i in issues),issues
     asset.write_bytes(good)
     time.sleep(.7)
     artwork_command("Validate project")
     time.sleep(.8)
     capture(h).crop((0,728,1260,820)).save("target/artwork-fixed.png")
    for query,title,parent in (("Build resource","Build resource",first),("Build copy elsewhere","Build new resource from profile",second)):
     choose(query,parent)
     post(waitfor(lambda t,k:k=="#32770" and t==title),0x111,1)
     asset=parent/"limits/stream/mp_fm_faov_eyebrowm_008.ytd"
     for _ in range(100):
      if asset.is_file():break
      time.sleep(.1)
     assert asset.read_bytes()==(base/"diffuse.ytd").read_bytes()
     time.sleep(.7)
    close_and_wait(p,h)
    print("Makeup-only managed profile copy passed")
    sys.exit(0)
   choose("Choose Enhanced folder",enhanced)
   choose("Build resource",first)
   check_dialog("Build resource",True)
   original=snapshot(first)
   choose("Choose Enhanced folder",other)
   map_click(1100,180)
   map_click(1195,230)
   map_click(1100,418)
   select_folder(waitfor(lambda t,k:k=="#32770" and t.startswith("Choose a parent folder")),second,"")
   check_dialog("Build new resource from profile",False)
   assert not list(second.iterdir())
   choose("Build copy elsewhere",second)
   check_dialog("Build new resource from profile",True)
   assert snapshot(second)==original==snapshot(first)
   artwork_command("Update managed resource")
   check_dialog("Update managed resource",False,second)
   artwork_command("Next export profile")
   time.sleep(.6)
   artwork_command("Update managed resource")
   check_dialog("Update managed resource",False,first)
   assert snapshot(second)==original==snapshot(first)
   if "--profile-history" in sys.argv:
    # The active profile is now the original destination. Change a real,
    # valid Enhanced dictionary so the managed update has different content.
    shutil.copyfile(base/"specular.ytd",enhanced/"diffuse.ytd")
    artwork_command("Update managed resource")
    check_dialog("Update managed resource",True,first)
    newer=snapshot(first)
    assert newer!=original,"Managed update did not change exported bytes"
    assert snapshot(second)==original,"Update changed the other profile"
    def await_resource(expected):
     root=first/"limits"
     for _ in range(100):
      try:
       actual={f.relative_to(root):f.read_bytes() for f in root.rglob("*") if f.is_file()}
       if actual==expected:return
      except FileNotFoundError:pass
      time.sleep(.1)
     raise AssertionError("Export history did not restore the expected resource content")
    for command,title,expected in (
      ("Roll back export","Restore previous resource?",original),
      ("Redo export","Restore newer resource?",newer)):
     if command=="Redo export":
      close_and_wait(p,h)
      p=subprocess.Popen([exe,project],startupinfo=startup,env=env)
      h=waitfor(lambda t,k:t=="vClothTool")
      u.ShowWindow(h,4)
      time.sleep(1.6)
      artwork_command(command)
      review=waitfor(lambda t,k:k=="#32770" and t==title)
      post(review,0x111,7) # IDNO
      time.sleep(.6)
      assert snapshot(first)==original
     artwork_command(command)
     review=waitfor(lambda t,k:k=="#32770" and t==title)
     post(review,0x111,6) # IDYES
     await_resource(expected)
     time.sleep(.7)
    assert snapshot(second)==original
    print("Managed update, Roll back export and Redo export restored both byte versions")
   close_and_wait(p,h)
   print("Profile copy, cancellation, Enhanced source and both resource trees passed")
   sys.exit(0)
  artwork_command("Validate project")
  time.sleep(1)
  map_click(1050,178)
  def apply_limits():
   map_click(980,453)
   batch_review(True)
   time.sleep(.6)
  if "--map-mark" in sys.argv:
   map_click(1050,482)
   time.sleep(1)
   capture(h).save("target/map-marked.png")
   apply_limits()
   artwork_command("Save project")
   time.sleep(1.4)
   rows=json.loads(project.read_bytes())["items"]
   assert [i for i,row in enumerate(rows) if row.get("build_map_limits")]==[0,2,3],rows
   msg=dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name="build_project",arguments=dict(project=str(project),output=sandbox.name,name="marked")))
   result=json.loads(subprocess.check_output([exe,"--mcp"],input=(json.dumps(msg)+"\n").encode(),env=env,timeout=60))["result"]
   assert not result.get("isError"),result
   outputs=sorted((project.parent/"marked").rglob("*^head_diff_*.ytd"))
   widths=[struct.unpack_from("<H",zlib.decompress(path.read_bytes()[16:],-15),160)[0] for path in outputs]
   assert widths==[512,1024,512],widths
   assert outputs[1].read_bytes()==project.with_name("normal.ytd").read_bytes()
   coat=next((project.parent/"marked").rglob("*^jbib_*.ydd"))
   data=zlib.decompress(coat.read_bytes()[16:],-15)
   def system_pointer(at):
    return struct.unpack_from("<Q",data,at)[0]&0xfffffff
   def resource_list(at):
    return [system_pointer(system_pointer(at)+8*i) for i in range(struct.unpack_from("<H",data,at+8)[0])]
   embedded={}
   for drawable in resource_list(48):
    dictionary=system_pointer(system_pointer(drawable+16)+8)
    for entry in resource_list(dictionary+48):
     start=system_pointer(entry+40)
     embedded[data[start:data.index(b"\0",start)]]=struct.unpack_from("<HH",data,entry+80)
   assert embedded=={b"normal":(1024,1024),b"spec":(512,512)},embedded
   print("Mark over limits selected two external dictionaries and one embedded model, skipped matching normal size",widths)
   close_and_wait(p,h)
   sys.exit(0)
  def map_report(label):
   wait_for_check_results(h,5)
   map_click(1030,143)
   output=pathlib.Path(sandbox.name)/(label+".json")
   filename(waitfor(lambda t,k:k=="#32770"),output)
   for _ in range(60):
    if output.exists(): break
    time.sleep(.1)
   time.sleep(.3)
   return output.read_text(encoding="utf8")
  map_click(966,294)
  wait_for_check_results(h,5)
  map_click(966,400)
  baseline=map_report("diffuse-specular")
  assert "diffuse over 512px" in baseline and "specular over 512px" in baseline,baseline[:700]
  assert "normal over" not in baseline,baseline[:650]
  map_click(966,347)
  capture(h).crop((947,0,1260,820)).save("target/map-selected.png")
  warning=map_report("normal")
  assert "normal over 512px" in warning,warning[:650]
  map_click(928,347)
  restored=map_report("auto")
  assert json.loads(restored)==json.loads(baseline)
  assert "normal over" not in restored,restored[:650]
  print("Independent diffuse, specular and normal thresholds and Auto verified via JSON reports")
  capture(h).crop((947,0,1260,820)).save("target/map-check.png")
  artwork_command("Undo project edit")
  time.sleep(.65)
  assert json.loads(map_report("undo"))==json.loads(warning)
  artwork_command("Redo project edit")
  time.sleep(.65)
  artwork_command("Save project")
  time.sleep(1.4)
  assert json.loads(project.read_bytes())["map_limits"]==[512,None,512]
  close_and_wait(p,h)
  p=subprocess.Popen(launch,startupinfo=startup,env=env)
  h=waitfor(lambda t,k:t=="vClothTool")
  u.ShowWindow(h,4)
  time.sleep(1.6)
  artwork_command("Validate project")
  after=json.loads(map_report("reopened"))
  # Saving stages linked files under the project's managed assets directory.
  expected=json.loads(baseline)
  for finding in expected["findings"]:
   finding["asset"]=str(project.parent/json.loads(project.read_bytes())["items"][0]["model"])
  assert after==expected,after
  def limits_mcp(tool,source,**args):
   msg=dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name=tool,arguments=dict(project=str(source),**args)))
   reply=json.loads(subprocess.check_output([exe,"--mcp"],input=(json.dumps(msg)+"\n").encode(),env=env,timeout=45))["result"]
   assert not reply.get("isError"),reply
   return json.loads(reply["content"][0]["text"])
  assert limits_mcp("check_project",project)["findings"]==after["findings"]
  revision=limits_mcp("set_project_details",project,destination=str(project.parent/"revision"),
                      texture_limit=512,map_limits=[None,2048,2048])["project"]
  findings=limits_mcp("check_project",revision)["findings"]
  assert len(findings)==1 and "diffuse over 512px" in findings[0]["detail"],findings
  assert limits_mcp("check_project",project)["findings"]==after["findings"]
  print("Undo, redo, restart, MCP report agreement and independent revised limits passed")
  map_click(1050,178)
  capture(h).crop((947,0,1260,820)).save("target/map-export.png")
  apply_limits()
  artwork_command("Save project")
  time.sleep(1.3)
  saved=json.loads(project.read_bytes())
  assert saved["items"][0].get("build_map_limits")==[512,1024,512],saved["items"][0]
  def build_dimensions(file,label,expected):
   limits_mcp("build_project",file,output=str(project.parent),name=label)
   outputs=sorted((project.parent/label).rglob("*.ytd"))
   assert len(outputs)==3,outputs
   for out,width in zip(outputs,expected):
    data=zlib.decompress(out.read_bytes()[16:],-15)
    assert struct.unpack_from("<HH",data,160)==(width,width//2),out
    if width==1024:
     assert out.read_bytes()==project.with_name(names[outputs.index(out)]).read_bytes(),out
  build_dimensions(project,"desktoplimits",[512,1024,512])
  adjusted=limits_mcp("set_texture_encoding",revision,items=[0],apply_map_limits=True,
                      destination=str(project.parent/"adjusted"))["project"]
  build_dimensions(adjusted,"mcplimits",[512,1024,1024])
  reset=limits_mcp("set_texture_encoding",adjusted,items=[0],apply_map_limits=False,
                   destination=str(project.parent/"reset"))["project"]
  build_dimensions(reset,"resetlimits",[1024,1024,1024])
  print("Windows and MCP per-map exports resized only oversized entries. Reset restored original bytes.")
  close_and_wait(p,h)
  sys.exit(0)
 if "--native-face" in sys.argv:
  u.ShowWindow(h,4)
  time.sleep(1.8)
  artwork_command("Motion and animation")
  time.sleep(.8)
  def face_click(x,y):
   point=x|(y<<16)
   post(h,0x200,0,point)
   time.sleep(.12)
   post(h,0x201,1,point)
   post(h,0x202,0,point)
   time.sleep(.5)
  face_click(1040,505)
  filename(waitfor(lambda t,k:k=="#32770" and "YCD" in t),face_root/"base-face.ycd")
  time.sleep(.9)
  from PIL import ImageChops
  def face_frame():
   return capture(h).crop((450,180,785,700)).convert("RGB")
  def face_delta(a,b):
   return sum(ImageChops.difference(a,b).convert("L").histogram()[8:])
  direct=face_frame()
  face_click(1140,660)
  filename(waitfor(lambda t,k:k=="#32770"),face_root/"ambient.yed")
  time.sleep(1)
  pos=w.POINT(1090,637)
  post(h,0x200,0,1090|(637<<16))
  assert u.ClientToScreen(w.HWND(h),c.byref(pos))
  time.sleep(.15)
  post(h,0x20a,(-720&65535)<<16,(pos.x&65535)|((pos.y&65535)<<16))
  time.sleep(.6)
  capture(h).save("target/session-motion.png")
  first=face_frame()
  assert face_delta(first,direct)>100,face_delta(first,direct)
  face_click(1090,641)
  second=face_frame()
  capture(h).save("target/session-next.png")
  assert face_delta(first,second)>100,face_delta(first,second)
  assert face_delta(direct,second)>100,face_delta(direct,second)
  face_click(1000,641)
  restored=face_frame()
  assert face_delta(first,restored)<50,face_delta(first,restored)
  face_click(1020,590)
  time.sleep(.9)
  cleared=face_frame()
  assert face_delta(direct,cleared)<50,face_delta(direct,cleared)
  print("Native face map next, previous and clear passed. Changed pixels",face_delta(first,second))
  key(0x1b)
  time.sleep(.4)
  close_and_wait(p,h)
  sys.exit(0)
 if "--tattoo-group" in sys.argv:
  u.ShowWindow(h,4)
  time.sleep(1.2)
  artwork_command("Create tattoo")
  time.sleep(.9)
  key(ord("1"))
  time.sleep(.9)
  if "--configs-click" in sys.argv:
   point=880|(750<<16)
   post(h,0x200,0,point)
   time.sleep(.15)
   post(h,0x201,1,point)
   post(h,0x202,0,point)
   time.sleep(.5)
   capture(h).crop((735,650,1260,790)).save("target/config-click.png")
   key(ord("U"))
   time.sleep(.8)
   key(0x1b)
   time.sleep(.6)
   artwork_command("Save project")
   time.sleep(1)
   close_and_wait(p,h)
   sys.exit(0)
  key(ord("C"))
  key(ord("G"))
  time.sleep(.4)
  capture(h).save("target/group-field.png")
  for code in [0x08]*14+list(map(ord,"TESTGROUP"))+[0x0d,ord("G"),ord("X"),0x1b,ord("U")]:
   key(code)
   time.sleep(.07)
  time.sleep(1)
  screen=capture(h)
  screen.save("target/group-after.png")
  from PIL import Image,ImageChops
  if "--mesh-test" in sys.argv:
   def model(frame):return frame.crop((18,266,742,716)).convert("RGB")
   before=model(screen)
   assert sum(before.convert("L").histogram()[60:])>4000,"Missing placement mesh"
   post(h,0x204,2,330|(460<<16))
   for x in range(330,470):
    post(h,0x200,2,x|(460<<16))
   post(h,0x205,0,470|(460<<16))
   time.sleep(.75)
   after=capture(h)
   after.save("target/placement-orbit.png")
   changed=sum(ImageChops.difference(before,model(after)).convert("L").histogram()[18:])
   assert changed>4000,changed
   print("3D placement orbit changed",changed,"pixels")
  else:
   left=screen.crop((0,0,screen.width-510,screen.height))
   rgb=left.convert("RGB")
   mask=ImageChops.difference(rgb,Image.new("RGB",rgb.size,(183,158,143))).convert("L")
   box=mask.point(lambda v:255 if v<3 else 0).getbbox()
   assert box and box[3]<screen.height-65 and abs(box[2]-box[0]-box[3]+box[1])<5,box
   assert abs(box[0]+box[2]-left.width)<20,box
   print("Tattoo grid fits and is centered",box)
  if "--mesh-test" in sys.argv:
   key(0x1b)
   time.sleep(.6)
   artwork_command("Save project")
   time.sleep(1.5)
  else:
   pos=w.POINT(990,620)
   post(h,0x200,0,990|(620<<16))
   time.sleep(.15)
   assert u.ClientToScreen(w.HWND(h),c.byref(pos))
   post(h,0x20a,(-480&65535)<<16,(pos.x&65535)|((pos.y&65535)<<16))
   time.sleep(.6)
   capture(h).crop((735,0,1260,820)).save("target/batch-controls.png")
   for y in (616,667):
    point=940|(y<<16)
    post(h,0x200,0,point)
    time.sleep(.15)
    post(h,0x201,1,point)
    post(h,0x202,0,point)
    time.sleep(.5)
   key(0x1b)
   time.sleep(.6)
   def verify_placement(facing,group):
    artwork_command("Save project")
    time.sleep(1.5)
    rows=[d["spec"] for d in json.loads(group_project.read_bytes())["tattoos"]]
    assert rows[4].get("facing")==facing,rows[4]
    assert rows[1].get("update_group")==group,rows[1]
    assert rows[2]["update_group"]=="keepGroup",rows[2]
    assert rows[2]["facing"]=="TATTOO_FRONT",rows[2]
   verify_placement("TATTOO_LEFT","testgroup")
   for action,facing,group in [("Undo","TATTOO_LEFT",None),("Undo",None,None),
                               ("Redo","TATTOO_LEFT",None),("Redo","TATTOO_LEFT","testgroup")]:
    artwork_command(action+" project edit")
    time.sleep(.65)
    verify_placement(facing,group)
   print("Both placement buttons, independent undo/redo and manual overrides passed")
  spec=json.loads(group_project.read_bytes())["tattoos"][0]["spec"]
  assert spec["update_group"]=="testgroup" and spec["facing"]=="TATTOO_LEFT",spec
  close_and_wait(p,h)
  print("Windows group editing, cancel, facing, update and save passed")
  sys.exit(0)
 if "--review-models" in sys.argv:
  import shutil
  folder=model_project.parent/"incoming"
  folder.mkdir()
  sample=pathlib.Path(os.environ["VCLOTH_SAMPLE"])
  for i,slot in enumerate(["jbib","jbib","lowr"]):
   directory=sample.parent/slot
   for suffix in ["_u.ydd","_a_uni.ytd"]:
    stem=slot+("_diff" if suffix.endswith(".ytd") else "")
    src=next(directory.glob(f"*{stem}_000{suffix}"))
    shutil.copyfile(src,folder/f"{stem}_{i:03}{suffix}")
  u.ShowWindow(h,4)
  time.sleep(1)
  def review_keys(keys):
   artwork_command("Review folder")
   title="Review a clothing folder"
   select_folder(waitfor(lambda t,k:k=="#32770" and t.startswith(title)),folder,title)
   time.sleep(1.4)
   capture(h).save("target/review-models.png")
   for code in keys:
    if code=="hold-enter":
     key(0x0d,repeat=True)
    else:key(code)
    if code==ord("M"):
     batch_review(True)
    time.sleep(.2)
   time.sleep(1.4)
   artwork_command("Save project")
   time.sleep(1.1)
   return json.loads(model_project.read_bytes())["items"]
  rows=review_keys([ord("X"),0x0d,ord("K"),ord("M")])
  assert len(rows)==1 and rows[0]["index"]==1 and rows[0]["slot"]=="jbib",rows
  artwork_command("Undo project edit")
  time.sleep(.8)
  rows=review_keys([ord("X"),0x23,0x20,0x0d])
  assert len(rows)==1 and rows[0]["slot"]=="lowr",rows
  artwork_command("Undo project edit")
  time.sleep(.8)
  # The preceding case also saves one lowr. Establish an empty disk
  # baseline so a missed import or save cannot satisfy the same assertion.
  artwork_command("Save project")
  deadline=time.monotonic()+5
  while json.loads(model_project.read_bytes())["items"]:
   assert time.monotonic()<deadline,"Undo was not saved before the filter test"
   time.sleep(.05)
  rows=review_keys([0x72,*map(ord,"JBIB"),"hold-enter",ord("X"),0x1b,0x0d])
  assert len(rows)==1 and rows[0]["slot"]=="lowr",rows
  artwork_command("Undo project edit")
  time.sleep(.8)
  folder=model_project.parent/"linked"
  folder.mkdir()
  stream=folder/"stream"
  stream.mkdir()
  for slot in ("hair","berd"):
   directory=sample.parent/slot
   for suffix in (["_u.ydd","_u_1.ydd"] if slot=="hair" else ["_u.ydd"]):
    leaf=slot+"_000"+suffix
    shutil.copyfile(next(directory.glob("*"+leaf)),stream/leaf)
  items=[]
  for slot in ("hair","berd"):
   tex=next((sample.parent/slot).glob("*"+slot+"_diff_000_a_*.ytd"))
   shutil.copyfile(tex,stream/tex.name)
   items.append(dict(gender="female",slot=slot,model=f"stream/{slot}_000_u.ydd",textures=["stream/"+tex.name],index=0,suffix="u"))
  items[0]["alternates"]=["stream/hair_000_u_1.ydd"]
  items[1]["tags"]=["hides-hair"]
  linked=folder/"links.vcloth"
  linked.write_text(json.dumps(dict(addon=True,items=items)))
  query=dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name="build_project",
   arguments=dict(project=str(linked),output=str(folder),name="linkedpack")))
  result=json.loads(subprocess.check_output([exe,"--mcp"],input=(json.dumps(query)+chr(10)).encode(),timeout=60))
  assert not result["result"].get("isError"),result
  folder=folder/"linkedpack"
  artwork_command("Review folder")
  title="Review a clothing folder"
  select_folder(waitfor(lambda t,k:k=="#32770" and t.startswith(title)),folder,title)
  time.sleep(1.4)
  key(0x20)
  time.sleep(.25)
  key(0x0d)
  time.sleep(1.2)
  capture(h).save("target/review-linked.png")
  key(ord("G"))
  time.sleep(.25)
  key(0x0d)
  time.sleep(1.2)
  artwork_command("Save project")
  time.sleep(1.1)
  rows=json.loads(model_project.read_bytes())["items"]
  assert len(rows)==2 and {row["slot"] for row in rows}=={"hair","berd"},rows
  assert any(tag.startswith("conditional-on:") for row in rows for tag in row.get("tags",[]))
  rebuilt=model_project.parent/"rebuild"
  rebuilt.mkdir()
  query["params"]["arguments"].update(project=str(model_project),output=str(rebuilt))
  result=json.loads(subprocess.check_output([exe,"--mcp"],input=(json.dumps(query)+chr(10)).encode(),timeout=60))
  assert not result["result"].get("isError"),result
  meta="pedalternativevariations_linkedpack.meta"
  assert (folder/meta).read_bytes()==(rebuilt/"linkedpack"/meta).read_bytes()
  print("Partial mask and hair selection blocked, both linked models then imported")
  close_and_wait(p,h)
  print("Skipped original preserved its selected duplicate. Unique model selection, empty guard and undo passed.")
  sys.exit(0)
 if "--loose-art-zip" in sys.argv:
  destination=pathlib.Path(sandbox.name)/"fromzip"
  filename(waitfor(lambda t,k:k=="#32770" and t.startswith("Choose a new folder for the imported project")),destination)
  for _ in range(120):
   manifests=list(destination.glob("*.vcloth"))
   if manifests:break
   time.sleep(.1)
  project,=manifests
  data=json.loads(project.read_bytes())
  assert len(data["makeup"])==3 and not data["items"]
  for ref in data["makeup"].values():
   assert (project.parent/ref).read_bytes().startswith(b"RSC7")
  time.sleep(.8)
  u.ShowWindow(h,4)
  time.sleep(.8)
  img=capture(h)
  img.crop((0,img.height-65,img.width, img.height)).save("target/loose-art-status.png")
  artwork_archives(project)
  close_and_wait(p,h)
  print("Windows wrapped ZIP to editable makeup project and both exports passed")
  sys.exit(0)
 if "--compare-panel" in sys.argv:
  time.sleep(1.2)
  u.ShowWindow(h,4)
  replay_command("COMPARE PROJECTS", ctrl_aware=True)
  filename(waitfor(lambda t,k:k=="#32770" and t=="Open"),comparison_projects[1])
  time.sleep(1)
  initial=capture(h)
  key(0x23)  # End
  time.sleep(.4)
  assert capture(h).tobytes()!=initial.tobytes()
  key(0x24)  # Home
  time.sleep(.4)
  assert capture(h).tobytes()==initial.tobytes()
  for ch in "TAGS":key(ord(ch))
  time.sleep(.3)
  assert capture(h).tobytes()!=initial.tobytes()
  capture(h).save("target/compare-panel.png")
  key(0x08)
  time.sleep(.25)
  def comparison_area():
   shot=capture(h)
   width,height=shot.size
   return shot.crop((0,0,width,int(height*.88))).tobytes()
  filtered=comparison_area()
  key(0x71)  # F2 exports every row while the query remains active.
  changes=pathlib.Path(sandbox.name)/"changes.json"
  filename(waitfor(lambda t,k:k=="#32770" and t=="Save As"),changes)
  for _ in range(50):
   if changes.exists():break
   time.sleep(.1)
  rows=json.loads(changes.read_bytes())
  assert len(rows)==65,rows
  for before_index in range(32):
   after_index=31-before_index
   position,tag=rows[before_index*2:before_index*2+2]
   assert position==dict(path=f"/items/{before_index}/@position",before=before_index,after=after_index,
       before_index=before_index,after_index=after_index),position
   assert tag==dict(path=f"/items/{before_index}/tags/0",before=f"tag-0-{before_index}",
       after=f"tag-1-{before_index}",before_index=before_index,after_index=after_index),tag
  assert rows[-1]==dict(path="/review_duplicates",before=False,after=True)
  # The worker publishes the file before GPUI restores keyboard handling.
  for _ in range(60):
   time.sleep(.1)
   if comparison_area()==filtered:break
  else:raise AssertionError("Comparison did not return after export")
  for _ in "tag":
   key(0x08)
   time.sleep(.06)
  for ch in "SAFFRON":
   key(ord(ch))
   time.sleep(.06)
  time.sleep(.4)
  named=capture(h)
  assert named.tobytes()!=initial.tobytes()
  key(0x0d)  # Jump to the only garment matching its English name.
  time.sleep(1)
  jumped=capture(h)
  jumped.save("target/compare-jump.png")
  assert jumped.tobytes()!=named.tobytes()
  assert [project.read_bytes() for project in comparison_projects]==comparison_originals
  requests=[dict(jsonrpc="2.0",id=i,method="tools/call",params=dict(name="compare_projects",
      arguments=dict(project=str(comparison_projects[0]),other=str(comparison_projects[1]),
          offset=offset,limit=17))) for i,offset in enumerate(range(0,len(rows),17))]
  output=subprocess.run([exe,"--mcp"],input="".join(json.dumps(r)+"\n" for r in requests),
      text=True,capture_output=True,check=True,timeout=45)
  pages=[json.loads(json.loads(line)["result"]["content"][0]["text"]) for line in output.stdout.splitlines()]
  assert all(page["change_count"]==len(rows) for page in pages)
  assert [page["next_offset"] for page in pages]==[17,34,51,None]
  assert [row for page in pages for row in page["changes"]]==rows
  print("MCP pagination matched all 65 desktop changes across four pages")
  print("Comparison panel navigation, tag and name queries, garment jump, full JSON export and unchanged sources passed")
  sys.exit(0)
 if "--tab-cycles" in sys.argv:pathlib.Path("target").mkdir(exist_ok=True)
 if "--project-frame" in sys.argv and not any(mode in sys.argv for mode in ("--grzy-catalog","--durty-history","--pick-durty")):
  u.ShowWindow(h,4)
  window_shown=time.perf_counter()
  if "--pinned-slot" in sys.argv:
   def pin_sections(label,failed):
    if label!="baseline":key(0x74) # F5 reassembles the active shirt and pins.
    time.sleep(1.6)
    artwork_command("Export diagnostics",wait_for_single=True)
    report=test_root/(label+".json")
    filename(waitfor(lambda t,k:k=="#32770" and t=="Export diagnostics"),report)
    deadline=time.monotonic()+10
    while time.monotonic()<deadline:
     try:
      view=json.loads(report.read_bytes())["viewport"]
      break
     except (FileNotFoundError,PermissionError,json.JSONDecodeError):time.sleep(.1)
    else:raise AssertionError(("Missing diagnostics",label))
    assert not view["loading"] and view["backend"] and view["failed_pins"]==failed,(label,view)
    return view["scene"]["sections"]
   baseline=pin_sections("baseline",0)
   (test_ped/"lowr_000_u.ydd").write_bytes(pinned_files[leg_mesh])
   (test_ped/"lowr_diff_000_a_uni.ytd").write_bytes(pinned_files[leg_map])
   assert pin_sections("covered",0)==baseline,"Default trousers still drawn under the pinned layer"
   leg_mesh.write_bytes(b"unreadable test pin")
   assert pin_sections("failed",1)==baseline,"Failed pin did not restore the default trousers"
   leg_mesh.write_bytes(pinned_files[leg_mesh])
   assert pin_sections("recovered",0)==baseline,"Recovered pin left duplicate trousers"
   close_and_wait(p,h)
   assert all(f.read_bytes()==data for f,data in pinned_files.items())
   print("Pinned trousers replaced the default lower body, restored it on failure and recovered without duplicates",baseline)
   sys.exit(0)
  if workspace_colour:
   from PIL import ImageChops
   originals={f:f.read_bytes() for f in test_root.iterdir() if f.suffix in (".vcloth",".ydd",".ytd")}
   def change(a,b):
    return sum(ImageChops.difference(a,b).convert("L").histogram()[10:])
   def settled(label,reference=None,different=False):
    # Inspect the highlighted garment and rendered mesh independently of
    # workspace JSON. Wait for the final-quality frame after each selection.
    last=None
    deadline=time.monotonic()+10
    while time.monotonic()<deadline:
     time.sleep(.1)
     frame=capture(h).convert("RGB")
     assert frame.size==(1260,820),"Use 100% DPI for this desktop check"
     mesh=frame.crop((333,122,843,684))
     if max(high-low for low,high in mesh.getextrema())<45:continue
     if reference is not None:
      delta=change(mesh,reference)
      if (different and delta<1000) or (not different and delta>250):continue
     if last is None or change(mesh,last)>100:
      last=mesh
      since=time.monotonic()
     elif time.monotonic()-since>.4:
      return mesh,frame.crop((10,217,242,407))
    frame.save("target/workspace-colour-"+label+"-failed.png")
    raise AssertionError(("Workspace preview did not settle",label))
   first,initial=settled("first")
   key(0x28) # Down to the second garment
   _,selected=settled("selected",first)
   assert change(initial,selected)>1000,"Down did not move the highlighted row"
   key(0x20) # Next colour
   second,_=settled("second",first,True)
   close_and_wait(p,h)
   p=subprocess.Popen(launch,startupinfo=startup,env=env)
   h=waitfor(lambda t,k:t=="vClothTool")
   u.ShowWindow(h,4)
   _,reopened=settled("reopened",second)
   assert change(reopened,selected)<change(reopened,initial),"Wrong garment highlighted on reopen"
   key(0x20)
   settled("cycle-back",first)
   close_and_wait(p,h)
   assert all(f.read_bytes()==data for f,data in originals.items()),"Workspace changed source files"
   print("Reopened the second garment and colour on a shared model, cycled back and verified unchanged sources")
   sys.exit(0)
  if any(flag.startswith("--ux-") for flag in sys.argv):
   from PIL import ImageChops
   time.sleep(1.6)
   assert capture(h).size==(1260,820),"Use 100% DPI for this mouse test"
   evidence=pathlib.Path("target/ux-checks")
   evidence.mkdir(exist_ok=True)
   def shot(label):
    time.sleep(.6)
    frame=capture(h)
    frame.save(evidence/(label+".png"))
    return frame
   def tap(x,y):
    for m,k in [(512,0),(513,1),(514,0)]:
     post(h,m,k,x|(y<<16))
     time.sleep(.08)
    time.sleep(.4)
   def command(query):
    artwork_command(query)
    time.sleep(1.2)
   def savefiles():
    if single_look or "--batch-pages" in sys.argv:
     # The optimised files can be published before the foreground editor
     # accepts its worker result. Never send Save into a busy viewport.
     key(0x70)
     await_command_palette("Save project",single=False)
     for ch in "SAVE PROJECT":
      key(ord(ch))
      time.sleep(.055)
     key(0x0d)
     time.sleep(1.2)
    else:command("Save project")
    rows=json.loads(project_file.read_bytes())["items"]
    return [[(test_root/row["model"]).read_bytes(),(test_root/row["textures"][0]).read_bytes()] for row in rows]
   if "--ux-clean-all" in sys.argv:
    def cleanup_snapshot(rows):
     def linked(name):
      path=(test_root/name).resolve(strict=True)
      assert path.is_relative_to(test_root),name
      return path.read_bytes()
     return [(row["gender"],row["slot"],row["index"],linked(row["model"]),
              [linked(name) for name in row["textures"]]) for row in rows]
    before=cleanup_snapshot(json.loads(cleanup_original)["items"])
    missing="--cleanup-missing" in sys.argv
    assert len(before)==4+int(missing)
    first,second,repeat,male=before[:4]
    assert first[3:]==repeat[3:]==male[3:] and first[3]==second[3]
    def save_cleanup(count):
     command("Save project")
     deadline=time.monotonic()+10
     while time.monotonic()<deadline:
      rows=json.loads(project_file.read_bytes())["items"]
      if len(rows)==count:
       assert all(f.read_bytes()==data for f,data in cleanup_sources.items())
       if missing:
        assert all(rows[-1][key]==missing_row[key] for key in ("slot","index","gender","suffix","tags","texture_labels")),rows[-1]
       return cleanup_snapshot(rows)
      time.sleep(.1)
     shot("clean-all-save-failure")
     raise AssertionError(("Unexpected number of saved garments",len(rows),count))
    if "--cleanup-migrate" in sys.argv:
     from mcp_driver import mcp_client
     from file_snapshot import snapshot
     resources=test_root/"cleanup-resources"
     resources.mkdir()
     build=mcp_client(exe,timeout=90,cwd=resources,env=env)
     build("build_project",project=project_file,output=resources/"old",name="viewport")
     assert project_file.read_bytes()==cleanup_original
    if missing:
     offline=missing_model.rename(missing_model.with_suffix(".offline"))
     assert not missing_model.exists()
    command("Remove all duplicates")
    review=wait_cleanup_review(h)
    review.save(evidence/"clean-all-review.png")
    assert project_file.read_bytes()==cleanup_original
    if "--cleanup-map" in sys.argv:
     # Posting Ctrl does not set Windows keyboard state on a private desktop.
     # Use the same Export mapping action as a marked merge.
     mapping_path=project_file.with_name("cleanup-impact.json")
     assert not mapping_path.exists()
     scale=u.GetDpiForWindow(h)/96
     tap(review.width-round(275*scale),round(66*scale))
     filename(waitfor(lambda t,k:k=="#32770" and t=="Export merge mapping"),mapping_path)
     deadline=time.monotonic()+10
     while not mapping_path.exists() and time.monotonic()<deadline:time.sleep(.05)
     assert mapping_path.is_file(),"Cleanup mapping was not exported"
     report=json.loads(mapping_path.read_bytes())
     assert report["version"]==2 and not report["reserve_blanks"],report
     previous,current=report["merge_layout"]
     assert previous==current and set(current)=={"female","male"},report
     group,=report["merge_groups"]
     assert (group["gender"],group["slot"],group["keep_before"])==("female","jbib",0),group
     mappings=sorted(group["mappings"],key=lambda m:m["source_row"])
     assert [(m["source_row"],m["source_variation"],m["target_variation"]) for m in mappings]==[
      (0,0,0),(1,0,1),(2,0,0)],mappings
     for m in mappings:
      src,dest=m["before"],m["after"]
      assert (src["drawable"],src["texture"])==(m["source_row"],0),m
      assert (dest["drawable"],dest["texture"])==(0,m["target_variation"]),m
      assert src["collection"]==dest["collection"]==mappings[0]["before"]["collection"],m
     assert project_file.read_bytes()==cleanup_original
     assert all(f.read_bytes()==data for f,data in cleanup_sources.items())
     review=wait_cleanup_review(h)
     def cleanup_tabs(frame):
      return frame.crop(tuple(round(v*scale) for v in (12,120,525,155))).tobytes()
     tabs=[cleanup_tabs(review)]
     for step in range(1,6):
      key(0x71) # F2
      deadline=time.monotonic()+4
      while time.monotonic()<deadline:
       frame=capture(h)
       current_tab=cleanup_tabs(frame)
       if current_tab!=tabs[-1]:break
       time.sleep(.05)
      else:raise AssertionError(("Cleanup review did not advance with F2",step))
      if step==5:
       assert current_tab==tabs[0],"F2 did not return to Copies"
       break
      assert current_tab not in tabs,("Missing cleanup review tab",step)
      tabs.append(current_tab)
      if step==4:
       frame.save(evidence/"clean-all-texture-ids.png")
       assert all(frame.getpixel((frame.width//2,round(y*scale)))[:3]==(v,)*3
                  for y,v in [(284,28),(318,28),(352,28),(386,17)]),"Expected three texture ID rows"
     print("Cleanup mapping retained A, redirected B to variation 1 and repeated A to 0, excluding the male row",flush=True)
    tap(review.width-95,65)
    if missing:
     # Keep the YDD unavailable through Apply. Saving requires all the
     # source files again, so restore the same bytes before explicit Save.
     scale=u.GetDpiForWindow(h)/96
     deadline=time.monotonic()+10
     while time.monotonic()<deadline:
      frame=capture(h)
      if not all(frame.getpixel((frame.width//2,round(y*scale)))[:3]==(v,)*3
                 for y,v in [(60,17),(180,28),(240,17),(284,28)]):break
      time.sleep(.1)
     else:raise AssertionError("Cleanup did not leave the review with a missing model")
     assert not missing_model.exists() and offline.read_bytes()==cleanup_sources[missing_model]
     assert all(f.read_bytes()==data for f,data in cleanup_sources.items() if f!=missing_model)
     offline.rename(missing_model)
    after=save_cleanup(2+int(missing))
    assert after[0]==(*first[:4],first[4]+second[4]),"Expected both distinct textures exactly once"
    assert after[1]==male,"Cleanup changed the other gender"
    if missing:assert after[2]==before[4],"Cleanup changed the unavailable model or its textures"
    if "--cleanup-look" in sys.argv:
     verify_cleanup_look()
     close_and_wait(p,h)
     p=subprocess.Popen(launch,startupinfo=startup,env=env)
     h=waitfor(lambda t,k:t=="vClothTool")
     u.ShowWindow(h,4)
     time.sleep(1.6)
     assert cleanup_snapshot(json.loads(project_file.read_bytes())["items"])==after
     verify_cleanup_look()
    if "--cleanup-migrate" in sys.argv:
     build("build_project",project=project_file,output=resources/"new",name="viewport")
    command("Undo project edit")
    assert save_cleanup(len(before))==before,"Undo did not restore the original rows and textures"
    if "--cleanup-look" in sys.argv:
     verify_cleanup_look()
     print("Saved outfit retained colour A while merging B, after restart and after Undo",flush=True)
    if "--cleanup-migrate" in sys.argv:
     def appearance(gender,drawable,texture):
      return dict(model=f"mp_{gender[0]}_freemode_01",components=[
       dict(component_id=11,collection="viewport",drawable=drawable,texture=texture)])
     def exported_pair(which,gender,drawable,texture):
      stream=resources/which/"viewport"/"stream"
      prefix=f"mp_{gender[0]}_freemode_01_viewport^jbib"
      ydd,=stream.rglob(f"{prefix}_{drawable:03}_u.ydd")
      ytd,=stream.rglob(f"{prefix}_diff_{drawable:03}_{chr(97+texture)}_*.ytd")
      return ydd.read_bytes(),ytd.read_bytes()
     old_ids=[("female",0,0),("female",1,0),("female",2,0),("male",0,0)]
     new_ids=[("female",0,0),("female",0,1),("female",0,0),("male",0,0)]
     for old,new,row in zip(old_ids,new_ids,before,strict=True):
      assert exported_pair("old",*old)==exported_pair("new",*new)==(row[3],row[4][0]),(old,new)
     db=resources/"outfits.json"
     db.write_text(json.dumps([appearance(*entry) for entry in old_ids]))
     original=snapshot(resources)
     saved_project=project_file.read_bytes()
     saved_map=mapping_path.read_bytes()
     dest=test_root/"cleanup-migration"
     artwork_command("Migrate merged clothing IDs")
     for which in ("old","new"):
      title=f"Select the {which} FiveM clothing resource"
      select_folder(waitfor(lambda t,k:k=="#32770" and t==title),resources/which/"viewport",title)
     for prefix,path in [("Select the trusted merge mapping",mapping_path),("Appearance JSON export",db)]:
      filename(waitfor(lambda t,k:k=="#32770" and t.startswith(prefix)),path)
     post(waitfor(lambda t,k:k=="#32770" and t.startswith("Collection offsets JSON")),0x10,0)
     filename(waitfor(lambda t,k:k=="#32770" and t.startswith("Save private migration")),dest)
     deadline=time.monotonic()+20
     while not (dest/"migration.json").is_file() and time.monotonic()<deadline:time.sleep(.1)
     assert (dest/"migration.json").is_file(),windows()
     migration=json.loads((dest/"migration.json").read_bytes())
     assert migration["merge_groups"]==1 and migration["merged"]==3 and migration["changed"]==2,migration
     assert not migration["review"] and migration["unresolved"]==0,migration
     def address(slot):
      assert slot["collection"]=="viewport" and slot["slot"]=="jbib",slot
      return slot["gender"],slot["drawable"],slot["texture"]
     assert len(migration["mapping"])==4
     assert {address(m["old"]):address(m["new"]) for m in migration["mapping"]}==dict(zip(old_ids,new_ids)),migration
     assert json.loads((dest/"candidate.json").read_bytes())==[appearance(*entry) for entry in new_ids]
     assert (dest/"rollback"/"original.json").read_bytes()==db.read_bytes()
     assert (dest/migration["merge_report"]).read_bytes()==mapping_path.read_bytes()==saved_map
     assert snapshot(resources)==original and project_file.read_bytes()==saved_project
     print("Migrated two female clothing IDs, verified all four exported model and texture pairs, preserved the male ID and rollback input",flush=True)
    close_and_wait(p,h)
    assert all(f.read_bytes()==data for f,data in cleanup_sources.items())
    if missing:
     print("Cleanup skipped the missing YDD, preserved its metadata and both textures, merged valid duplicates and restored five rows on Undo")
    else:
     print("Remove all duplicates kept both textures once, preserved the other gender and restored four rows on Undo")
    sys.exit(0)
   if "--ux-auto-clipping" in sys.argv:
    import re
    assert os.environ.get("VCLOTH_TEST_DESKTOP","").startswith("vcloth-test-")
    assert "--trace-validation" in sys.argv,"Pass --trace-validation to capture VCLOTH_PROFILE"
    originals={f:f.read_bytes() for f in test_root.iterdir() if f.suffix in (".vcloth",".ydd",".ytd")}
    assert len(json.loads(originals[project_file])["items"])==2
    def clipping_results(offset):
     lines=trace.read_bytes()[offset:].rpartition(b"\n")[0].splitlines()
     return [int(line.removeprefix(b"auto clipping faces=")) for line in lines
             if re.fullmatch(rb"auto clipping faces=[0-9]+",line)]
    def wait_clipping(offset):
     deadline=time.monotonic()+15
     while time.monotonic()<deadline:
      result=clipping_results(offset)
      if result:return result[-1]
      time.sleep(.1)
     raise AssertionError(("No automatic clipping result for current selection",trace))
    def title():
     return capture(h).crop((285,36,460,63))
    def wait_selection(offset,first,back=False):
     deadline=time.monotonic()+15
     while time.monotonic()<deadline:
      lines=trace.read_bytes()[offset:].splitlines()
      if any(line.startswith(b"viewport ") and b"moving=false" in line for line in lines):
       delta=sum(ImageChops.difference(title(),first).convert("L").histogram()[10:])
       if (delta<10 if back else delta>30):return
      time.sleep(.1)
     raise AssertionError(("Garment selection did not render",back,trace))
    deadline=time.monotonic()+15
    while not any(line.startswith(b"viewport ") and b"moving=false" in line for line in trace.read_bytes().splitlines()):
     assert time.monotonic()<deadline,"No initial garment frame"
     time.sleep(.1)
    assert not clipping_results(0),"Automatic clipping unexpectedly enabled in clean workspace"
    # Match the words in Auto-check clipping without injecting a keyboard-layout-specific hyphen.
    command("Auto check clipping")
    first_count=wait_clipping(0)
    first=title()
    offset=trace.stat().st_size
    key(0x28)
    wait_selection(offset,first)
    second_count=wait_clipping(offset)
    if "--distinct-models" in sys.argv:assert first_count!=second_count,(first_count,second_count)
    command("Auto check clipping")
    offset=trace.stat().st_size
    key(0x26)
    wait_selection(offset,first,back=True)
    time.sleep(1.5)
    close_and_wait(p,h)
    assert not clipping_results(offset),"Automatic clipping still ran after switching off"
    assert all(f.read_bytes()==data for f,data in originals.items()),"Clipping changed project data"
    print("Automatic clipping checked both garments, then stopped without editing the project",first_count,second_count)
    sys.exit(0)
   if "--ux-diagnostics" in sys.argv:
    import math,re
    target=test_root/"diagnostics.json"
    assert not target.exists()
    # Wait for a real character frame before the palette snapshots telemetry.
    deadline=time.monotonic()+15
    while time.monotonic()<deadline:
     centre=capture(h).crop((400,200,805,690)).convert("L")
     if sum(centre.histogram()[65:])>2000:break
     time.sleep(.1)
    else:raise AssertionError("No rendered character before diagnostics export")
    artwork_command("Export diagnostics",wait_for_single=True)
    try:dialog=waitfor(lambda t,k:k=="#32770" and t=="Export diagnostics")
    except RuntimeError:
     shot("diagnostics-dialog-failure")
     raise
    filename(dialog,target)
    deadline=time.monotonic()+10
    while time.monotonic()<deadline:
     try:
      report=json.loads(target.read_bytes())
      break
     except (FileNotFoundError,PermissionError,json.JSONDecodeError):
      time.sleep(.1)
    else:raise AssertionError("Diagnostics export did not produce JSON")
    version=report["version"]
    assert isinstance(version,str) and version
    packaged=re.fullmatch(r"vclothtool-v(.+)-windows-x64\.exe",exe.name,re.I)
    if packaged:assert version==packaged.group(1),"Diagnostics version differs from the packaged app"
    rows=json.loads(diagnostics_original)["items"]
    project=report["project"]
    assert project["garments"]==len(rows)==2
    assert project["texture_slots"]==sum(len(row["textures"]) for row in rows)==2
    viewport=report["viewport"]
    assert viewport["loading"] is False and viewport["comparing"] is False
    assert viewport["backend"] in ("GPU","CPU","CPU fallback")
    # Some backends report whole milliseconds, including zero for sub-ms frames.
    ms=viewport["render_ms"]
    assert type(ms) in (float,int) and math.isfinite(ms) and ms>=0,"Missing ready-frame timing"
    size=viewport["render_size"]
    assert len(size)==2 and all(type(n) is int and n>0 for n in size)
    assert viewport["failed_pins"]==0
    scene=viewport["scene"]
    assert scene and scene["sections"]>0
    maps=scene["map_counts_diffuse_normal_specular"]
    assert len(maps)==3 and all(type(n) is int and n>=0 for n in [*maps,scene["missing_maps"]])
    def strings(value):
     if isinstance(value,dict):
      for k,v in value.items():
       yield k
       yield from strings(v)
     elif isinstance(value,list):
      for v in value:yield from strings(v)
     elif isinstance(value,str):yield value
    private=(project_file.stem,"PrivateJacket874","PrivateTag874","PrivateColour874",
             "shirt.ydd","shirt.ytd","second.ydd","second.ytd",test_root.name)
    for text in strings(report):
     normal=text.replace("\\","/").casefold()
     assert not any(token.casefold() in normal for token in private),"Diagnostics leaked a private name"
     assert not re.search(r"[a-z]:/|//[^/]+/|/(?:users|home|mnt|tmp)/",normal),"Diagnostics leaked an absolute path"
    assert project_file.read_bytes()==diagnostics_original,"Diagnostics changed the project"
    close_and_wait(p,h)
    print("Diagnostics checked version, garment and texture counts, ready-frame timing, scene and privacy without editing the project")
    sys.exit(0)
   if "--ux-page-keys" in sys.argv:
    original=project_file.read_bytes()
    settings=pathlib.Path(env["LOCALAPPDATA"])/"vClothTool"/"workspace"
    def navigate(vk):
     key(vk)
     time.sleep(.35)
     command("Toggle favourite")
     saved,=settings.glob("*.json")
     return int(pathlib.Path(json.loads(saved.read_bytes())["selected"]).stem[-2:])
    for mode in ("Garment list","Garment grid"):
     command(mode)
     sequence=[navigate(vk) for vk in (0x24,0x22,0x21,0x23,0x24)]
     print(mode,sequence,flush=True)
     assert sequence[0]==0 and 1<sequence[1]<47 and sequence[2:]==[0,47,0],sequence
    close_and_wait(p,h)
    assert project_file.read_bytes()==original
    print("List and grid page navigation and boundaries passed")
    sys.exit(0)
   if "--ux-size-review" in sys.argv:
    from PIL import Image
    from mcp_driver import mcp_client
    inspect=mcp_client(exe,timeout=45,env=env)
    target_size=(1024,1024)
    matching=4
    sizes=[(64,64),(128,128),(256,256),(512,512),target_size,
           (512,256),(128,256),(256,64),(128,128),(64,256)]
    colours=[(32+46*(i%5),52+136*(i//5),92) for i in range(len(sizes))]
    marker=(16,32,232)
    images=[]
    for i,(width,height) in enumerate(sizes):
     image=Image.new("RGB",(width,height),colours[i])
     # A crop or letterbox would lose the marker on the long axis.
     if width>height:image.paste(marker,(0,0,width//4,height))
     if height>width:image.paste(marker,(0,0,width,height//4))
     path=test_root/f"size-{i:02}.png"
     image.save(path)
     images.append(path)
    source={path:path.read_bytes() for path in [*images,*test_root.glob("*.y?d")]}
    def saved_rows():
     return json.loads(project_file.read_bytes())["items"]
    originals=[[source[test_root/f] for f in [row["model"],*row["textures"]]] for row in saved_rows()]
    def check_saved(added):
     command("Save project")
     rows=saved_rows()
     counts=[len(row["textures"]) for row in rows]
     assert counts==[1+added,1],(counts,added,windows())
     for row,original in zip(rows,originals,strict=True):
      assert [(test_root/f).read_bytes() for f in [row["model"],row["textures"][0]]]==original
     assert all(path.read_bytes()==original for path,original in source.items())
    def check_pixels(label,expected):
     folder=test_root/("export-"+label)
     result=inspect("export_textures",project=project_file,items=[0],destination=folder,format="png")
     entries=[json.loads(line) for line in pathlib.Path(result["index"]).read_text(encoding="utf8").splitlines()]
     maps={e["position"]:folder/e["file"] for e in entries if e["kind"]=="variation" and e["entry"]==0}
     assert set(maps)==set(range(1+len(expected))),maps
     seen=[]
     def near(a,b):
      return max(abs(x-y) for x,y in zip(a,b))<=12
     for pos,path in maps.items():
      with Image.open(path) as image:
       assert image.size==target_size,(pos,image.size)
       if not pos:continue
       rgb=image.convert("RGB")
       centre=rgb.getpixel((512,512))
       matches=[i for i in expected if near(centre,colours[i])]
       assert len(matches)==1,(pos,centre,expected)
       i=matches[0]
       seen.append(i)
       w0,h0=sizes[i]
       if w0!=h0:
        edge=rgb.getpixel((128,512) if w0>h0 else (512,128))
        assert near(edge,marker),(pos,i,edge)
     assert sorted(seen)==list(expected),seen
    def delta(a,b,rect):
     return sum(ImageChops.difference(a.crop(rect).convert("L"),b.crop(rect).convert("L")).histogram()[15:])
    body=(335,270,925,540)
    status=(12,735,255,764)
    def review(label,choice):
     idle=capture(h)
     manifest=project_file.read_bytes()
     artwork_command("Add texture variations")
     dialog=waitfor(lambda t,k:k=="#32770" and t=="Add texture variations")
     filename(dialog," ".join(f'"{path}"' for path in images))
     deadline=time.monotonic()+15
     while any(d==dialog for d,_,_ in windows()):
      assert time.monotonic()<deadline,windows()
      time.sleep(.05)
     first=shot("size-review-"+label)
     while delta(idle,first,body)<=1000:
      assert time.monotonic()<deadline,("Size review missing",windows())
      first=shot("size-review-"+label)
     if choice==0x1b:
      # The eighth row must clear the footer even with the default column gap.
      strip=first.crop((871,544,916,575)).convert("RGB")
      assert all(lo==hi for lo,hi in strip.getextrema()),"Last row overlaps the size review footer"
      unmodified_input("texture size paging",True)
      key(0x22) # Page down
      last=shot("size-review-last")
      assert delta(first,last,body)>500,"Expected a second page"
      key(0x21) # Page up
      again=shot("size-review-return")
      assert delta(first,again,body)<100,"Page up did not restore the review"
     if label=="selective":
      tap(894,292)
      selected=shot("size-review-selective-first")
      assert delta(first,selected,(840,270,930,317))>60,"Failed to toggle first row"
      key(0x22)
      time.sleep(.4)
      key(0x21)
      returned=shot("size-review-selective-return")
      assert delta(first,returned,(840,270,930,317))>60,"Row decision lost on paging"
     assert project_file.read_bytes()==manifest
     unmodified_input("texture size decision",True)
     key(choice)
     deadline=time.monotonic()+60
     while True:
      time.sleep(.35)
      frame=capture(h)
      if delta(first,frame,body)>1000 and delta(idle,frame,status)<60:break
      assert time.monotonic()<deadline,("Texture review did not finish",label,windows())
     time.sleep(.6)
     assert project_file.read_bytes()==manifest
    review("cancel",0x1b)
    check_saved(0)
    print("Paged nine mismatches and cancelled without attaching any textures",flush=True)
    for label,choice,expected in [("skip",ord("S"),[matching]),("resize",ord("R"),range(10)),("selective",ord("R"),range(1,10))]:
     review(label,choice)
     check_saved(len(expected))
     check_pixels(label,expected)
     command("Undo project edit")
     check_saved(0)
     print("Size review",label,"verified 1024x1024 output, colours and single undo",flush=True)
    close_and_wait(p,h)
    sys.exit(0)
   if "--ux-texture-worker" in sys.argv:
    from PIL import Image
    images=[]
    for i in range(12):
     path=test_root/f"sample{i:02}.png"
     Image.new("RGB",(1024,1024),(18*i,220,70)).save(path)
     images.append(path)
    title=(285,35,550,64)
    def title_pixels():
     return capture(h).crop(title).convert("L")
    def different(a,b):
     return sum(ImageChops.difference(a,b).histogram()[15:])
    first=title_pixels()
    key(0x28)
    time.sleep(.7)
    second=title_pixels()
    idle=capture(h).crop((12,735,255,764)).convert("L")
    assert different(first,second)>30
    key(0x26)
    time.sleep(.7)
    assert different(first,title_pixels())<25
    def start_batch():
     artwork_command("Add texture variations")
     dialog=waitfor(lambda t,k:k=="#32770" and t=="Add texture variations")
     filename(dialog," ".join(f'"{path}"' for path in images))
     deadline=time.monotonic()+10
     while any(d==dialog for d,_,_ in windows()):
      assert time.monotonic()<deadline,windows()
      time.sleep(.03)
     time.sleep(.1)
     frame=capture(h)
     frame.save(evidence/"worker-start.png")
     assert different(frame.crop((12,735,255,764)).convert("L"),idle)>200,"Expected active conversion"
    start_batch()
    key(0x1b)
    time.sleep(.9)
    command("Save project")
    assert [len(i["textures"]) for i in json.loads(project_file.read_bytes())["items"]]==[1,1]
    print("Cancelled multi-image import without adding partial textures",flush=True)
    start_batch()
    start=time.monotonic()
    key(0x28)
    while different(second,title_pixels())>25:
     assert time.monotonic()-start<1.5,("Navigation blocked",windows())
     time.sleep(.05)
    print("Selected second row during import",round(time.monotonic()-start,3),flush=True)
    deadline=time.monotonic()+45
    while True:
     time.sleep(.35)
     assert different(second,title_pixels())<25,"Import moved the selection"
     frame=capture(h)
     # The job's Cancel button disappears after conversion.
     if different(frame.crop((12,735,255,764)).convert("L"),idle)<60:break
     assert time.monotonic()<deadline,"Conversion did not finish"
    command("Save project")
    capture(h).save(evidence/"worker-done.png")
    def counts():
     return [len(i["textures"]) for i in json.loads(project_file.read_bytes())["items"]]
    assert counts()==[13,1],counts()
    command("Undo project edit")
    command("Save project")
    assert counts()==[1,1]
    close_and_wait(p,h)
    print("Background conversion committed only to the original garment and undid as one edit")
    sys.exit(0)
   if "--ux-layer-pages" in sys.argv:
    original=project_file.read_bytes()
    command("Outfit layers")
    def first_layer():
     post(h,512,0,600|(50<<16))
     time.sleep(.25)
     frame=capture(h)
     frame.crop((900,215,1260,330)).save(evidence/"layer-navigation.png")
     return frame.crop((912,265,1120,310)).convert("L").tobytes()
    first=first_layer()
    tap(1204,246)
    second=first_layer()
    assert first!=second
    tap(963,246)
    assert first_layer()==first
    tap(1234,246)
    last=first_layer()
    assert last not in (first,second)
    tap(930,246)
    assert first_layer()==first
    tap(1234,246)
    assert first_layer()==last and project_file.read_bytes()==original
    tap(982,327)
    time.sleep(.8)
    capture(h).crop((900,0,1260,820)).save(evidence/"outfit-pager.png")
    command("Keep preview")
    command("Save project")
    def pins():
     return [idx for idx,item in enumerate(json.loads(project_file.read_bytes())["items"]) if "keep_preview" in item]
    assert pins()==[i for i in range(1,40) if i!=33],pins()
    command("Undo project edit")
    command("Save project")
    assert pins()==list(range(1,40)),pins()
    close_and_wait(p,h)
    print("Paged 39 layers, selected and unpinned layer 33, saved and restored every pin with undo")
    sys.exit(0)
   if "--ux-skin-highlights" in sys.argv:
    original=project_file.read_bytes()
    def skin_frame(query):
     command(query)
     return capture(h).crop((310,110,865,685)).convert("L")
    def delta(x,y):
     return sum(ImageChops.difference(x,y).histogram()[2:])
    skin_frame("Studio lighting")
    matte=skin_frame("Matte skin highlights")
    soft=skin_frame("Soft skin highlights")
    authored=skin_frame("Original skin highlights")
    repeat=skin_frame("Matte skin highlights")
    changes=delta(matte,soft),delta(soft,authored),delta(matte,repeat)
    lower=(180,315,395,555)
    leg_pixels=delta(matte.crop(lower),authored.crop(lower))
    assert leg_pixels>30,("Default lower body unchanged",leg_pixels)
    # Isolated desktop screenshots can differ on a handful of edge pixels.
    # Bound the noise against both the crop size and the visible lighting change.
    tolerance=min(matte.width*matte.height//10000,min(changes[:2])//50)
    def repeat_evidence(label,first,second):
     difference=ImageChops.difference(first,second)
     print(label,"repeat difference bounds",difference.point(lambda x:255 if x>=2 else 0).getbbox(),
           "max intensity",difference.getextrema()[1],"tolerance",tolerance,flush=True)
     first.save(evidence/(label+"-initial.png"))
     second.save(evidence/(label+"-repeat.png"))
    repeat_evidence("skin-matte",matte,repeat)
    assert min(changes[:2])>15 and changes[2]<=tolerance,changes
    command("Camera and lighting")
    shot("skin-controls")
    key(0x1b)
    game=skin_frame("Game preview lighting")
    game_repeat=skin_frame("Soft skin highlights")
    repeat_evidence("skin-game",game,game_repeat)
    game_delta=delta(game,game_repeat)
    assert game_delta<=tolerance,(game_delta,tolerance)
    assert project_file.read_bytes()==original
    close_and_wait(p,h)
    print("Skin highlights changed in studio and respected game preview",changes,game_delta,"lower body pixels",leg_pixels)
    sys.exit(0)
   if "--ux-rename-series" in sys.argv:
    original=project_file.read_bytes()
    before=json.loads(original)["items"]
    sources={f:(test_root/f).read_bytes() for a in before for f in [a["model"],*a["textures"]]}
    command("Mark search results")
    def checkboxes(frame):
     rgb=frame.convert("RGB")
     ys=[y for y in range(150,750) if sum(rgb.getpixel((x,y))==(69,100,137) for x in range(902,980))>=7]
     starts=[y for y in ys if y-1 not in ys]
     return [y for y in starts if y+8 in ys]
    for apply in (False,True):
     command("Rename marked garments")
     for ch in "COAT":key(ord(ch))
     key(0x22)
     frame=shot("rename-middle")
     rows=checkboxes(frame)
     assert len(rows)==8,rows
     tap(961,rows[2]+6)
     key(0x23)
     end=shot("rename-last")
     assert len(checkboxes(end))==3,checkboxes(end)
     key(0x21)
     assert len(checkboxes(shot("rename-back")))==7
     key(13 if apply else 27)
     time.sleep(.7)
     assert project_file.read_bytes()==original
    command("Save project")
    after=json.loads(project_file.read_bytes())["items"]
    for i,(a,b) in enumerate(zip(before,after,strict=True)):
     assert a["labels"]["fr"]==b["labels"]["fr"],(i,a,b)
     for f,g in zip([a["model"],*a["textures"]],[b["model"],*b["textures"]],strict=True):
      assert sources[f]==(test_root/g).read_bytes()==(test_root/f).read_bytes(),(i,f,g)
     expected=a["labels"]["en"] if i==10 else f"coat {i+1:03}"
     assert b["labels"]["en"].lower()==expected.lower(),(i,b["labels"])
    command("Undo project edit")
    command("Save project")
    assert [i["labels"] for i in json.loads(project_file.read_bytes())["items"]]==[i["labels"] for i in before]
    close_and_wait(p,h)
    print("Reviewed three rename pages, cancelled, kept row 11, preserved French labels and undid in one step")
    sys.exit(0)
   if "--ux-layouts" in sys.argv:
    original=project_file.read_bytes()
    other=test_root/"another.vcloth"
    other.write_bytes(original)
    settings=pathlib.Path(env["LOCALAPPDATA"])/"vClothTool"
    def layout():
     files=list((settings/"workspace").glob("*.json"))
     return json.loads(max(files,key=lambda x:x.stat().st_mtime_ns).read_bytes())["layout"]
    def reopen_layout(path):
     global h,p
     close_and_wait(p,h)
     p=subprocess.Popen([exe,path],startupinfo=startup,env=env)
     h=waitfor(lambda t,k:t=="vClothTool")
     u.ShowWindow(h,4)
     time.sleep(1.6)
    command("Keyboard shortcuts")
    key(8)
    for letter in "BROWSE WORKSPACE":key(ord(letter))
    key(13)
    time.sleep(.4)
    for letter in "CK":
     key(ord(letter))
     key(13)
     time.sleep(.35)
     assert not (settings/"shortcuts.json").exists(),"Claimed reserved or occupied key"
    key(ord("J"))
    key(13)
    time.sleep(.5)
    assert json.loads((settings/"shortcuts.json").read_bytes())["Browse workspace"]=="j"
    key(0x1b)
    time.sleep(.4)
    print("Rejected occupied and reserved shortcuts and assigned Ctrl+Shift+J")
    command("Keyboard shortcuts")
    key(8)
    for letter in "NEXT ISSUE":key(ord(letter))
    key(13)
    time.sleep(.4)
    key(9)
    key(0x76)
    key(13)
    time.sleep(.5)
    shortcuts=json.loads((settings/"shortcuts.json").read_bytes())
    assert shortcuts["Next issue"]=="ctrl+f7" and shortcuts["Browse workspace"]=="j",shortcuts
    key(0x1b)
    time.sleep(.4)
    print("Assigned Ctrl+F7 alongside the legacy Ctrl+Shift+J binding")
    command("Browse workspace")
    browser=layout()
    assert browser["mode"]=="Grid" and browser["folded"]==[False,True],browser
    command("Textures workspace")
    textures=layout()
    assert textures["page"]==3 and textures["widths"]==[240,408],textures
    command("Save current layout as browse workspace")
    assert json.loads((settings/"layout-browse.json").read_bytes())==textures
    command("Issues workspace")
    issues=layout()
    assert issues["page"]==2 and issues["widths"]==[256,448],issues
    issue_frame=capture(h)
    reopen_layout(project_file)
    def inspector(frame):return frame.crop((840,55,1230,92)).convert("L")
    delta=sum(ImageChops.difference(inspector(issue_frame),inspector(capture(h))).histogram()[15:])
    assert delta<200,("Inspector changed on reopen",delta)
    reopen_layout(other)
    command("Browse workspace")
    assert layout()==textures,layout()
    command("Reset browse workspace")
    assert layout()==browser,layout()
    close_and_wait(p,h)
    assert project_file.read_bytes()==other.read_bytes()==original
    print("Recalled layouts across projects, restored the inspector after restart and reset a customised slot")
    sys.exit(0)
   if "--ux-look-history" in sys.argv:
    def restart_look():
     global p,h
     command("Save project")
     journal,=(test_root/"vClothTool"/"recovery").glob("*/history.bin")
     assert journal.read_bytes().startswith(b"VCTUNDO4")
     close_and_wait(p,h)
     p=subprocess.Popen(launch,startupinfo=startup,env=env)
     h=waitfor(lambda t,k:t=="vClothTool")
     u.ShowWindow(h,4)
     time.sleep(1.6)
    look=test_root/"viewport.vcloth.outfits"/"Uniform.voutfit"
    artwork_command("Save look in project")
    filename(waitfor(lambda t,k:k=="#32770" and t=="Name this project outfit"),look)
    for _ in range(100):
     if look.is_file():break
     time.sleep(.06)
    original=look.read_bytes()
    assert original.startswith(b"PK")
    restart_look()
    command("Undo project edit")
    assert not look.exists(),"Reopened undo did not remove saved outfit"
    restart_look()
    assert not look.exists()
    command("Redo project edit")
    assert look.read_bytes()==original,"Redo did not restore original outfit"
    close_and_wait(p,h)
    print("Saved look undone after restart and restored byte for byte after second restart.",flush=True)
    sys.exit(0)
   if "--ux-journal" in sys.argv:
    def relaunch_journal():
     process=subprocess.Popen(launch,startupinfo=startup,env=env)
     return process
    def saved_imports(expected):
     command("Save project")
     data=json.loads(project_file.read_bytes())
     assert data.get("auto_compress_imports",False)==expected and data["link_assets"],data
     return data
    def journal_step():
     frame=capture(h).convert("RGB")
     frame.crop((270,280,990,540)).save(evidence/"history.png")
     # With only one operation the footer has one enabled action.
     ys=[y for y in range(410,640) if sum(frame.getpixel((x,y))==(17,17,17) for x in range(330,850,5))>94]
     assert ys,windows()
     tap(940,(min(ys)+max(ys))//2)
     time.sleep(.4)
    command("Toggle Auto DXT on import")
    saved=saved_imports(True)
    history,=(test_root/"vClothTool"/"recovery").glob("*/history.bin")
    assert history.read_bytes().startswith(b"VCTUNDO3")
    close_and_wait(p,h)
    p=relaunch_journal()
    h=waitfor(lambda t,k:t=="vClothTool")
    u.ShowWindow(h,4)
    time.sleep(2)
    command("Operation history")
    journal_step()
    key(0x1b)
    time.sleep(.5)
    saved_imports(False)
    command("Operation history")
    journal_step()
    key(0x1b)
    time.sleep(.5)
    saved=saved_imports(True)
    close_and_wait(p,h)
    model=test_root/saved["items"][0]["model"]
    assert model.is_relative_to(test_root) and model.name=="shirt.ydd"
    # Edit only the sandbox copy. Restore the old timestamp to exercise the file version.
    old=model.stat()
    with model.open("r+b") as stream:
     stream.seek(-1,2)
     last=stream.read(1)[0]
     stream.seek(-1,2)
     stream.write(bytes([last ^ 1]))
    os.utime(model,ns=(old.st_atime_ns,old.st_mtime_ns))
    assert model.stat().st_mtime_ns==old.st_mtime_ns and model.stat().st_size==old.st_size
    untouched=project_file.read_bytes()
    p=relaunch_journal()
    h=waitfor(lambda t,k:t=="vClothTool")
    u.ShowWindow(h,4)
    time.sleep(2)
    command("Operation history")
    frame=capture(h).convert("RGB").crop((275,260,985,560))
    frame.save(evidence/"history-warning.png")
    pixels=getattr(frame,"get_flattened_data",frame.getdata)
    assert sum(1 for r,g,b in pixels() if r>200 and 135<g<225 and b<140)>60
    key(0x1b)
    time.sleep(.5)
    command("Undo project edit")
    assert project_file.read_bytes()==untouched
    close_and_wait(p,h)
    print("History panel undid and redid after restart. A changed linked model showed a warning and left the project intact.",flush=True)
    sys.exit(0)
   if "--ux-shadow" in sys.argv:
    original=project_file.read_bytes()
    def frame():
     return capture(h).crop((320,130,850,728)).convert("L")
    def toggle_and_check():
     time.sleep(2)
     before=frame()
     command("Ground shadow")
     after=frame()
     delta=ImageChops.difference(before,after)
     changed=sum(delta.histogram()[2:])
     print("Shadow changed",changed,"pixels",delta.getbbox(),flush=True)
     # Allow sparse shading noise on redraw. A shifted silhouette changes hundreds of pixels.
     upper=delta.crop((0,0,530,500))
     assert sum(delta.crop((0,500,530,598)).histogram()[3:])>100
     assert sum(upper.histogram()[3:])<20 and upper.getextrema()[1]<20
     command("Ground shadow")
     assert sum(ImageChops.difference(before,frame()).histogram()[2:])<20
    toggle_and_check()
    command("Find animation clip")
    for ch in "RUN UP":
     key(ord(ch))
     time.sleep(.055)
    key(13)
    time.sleep(1)
    run=frame()
    time.sleep(.3)
    assert sum(ImageChops.difference(run,frame()).histogram()[12:])>300
    command("Play animation")
    toggle_and_check()
    assert project_file.read_bytes()==original
    print("Shadow toggled at rest and during a paused run without shifting the upper body or editing the project",flush=True)
    close_and_wait(p,h)
    sys.exit(0)
   if "--ux-motion-library" in sys.argv:
    original=project_file.read_bytes()
    region=(314,128,864,704)
    def pose():
     return capture(h).crop(region).convert("L")
    def changes(a,b):
     return sum(ImageChops.difference(a,b).histogram()[12:])
    def motion(expected):
     first=pose()
     time.sleep(.32)
     different=changes(first,pose())
     assert different>300 if expected else different<300,(expected,different)
    def find_clip(name,label):
     command("Find animation clip")
     key(8) # An empty search must stay inside the clip picker.
     for ch in name:
      key(ord(ch))
      time.sleep(.055)
     shot("clip-"+label)
     key(13)
     time.sleep(.85)
    before=pose()
    find_clip("RUN UP","female")
    motion(True)
    command("Play animation")
    motion(False)
    female_pose=pose()
    assert changes(before,female_pose)>500
    key(0x28)
    for _ in range(60):
     time.sleep(.1)
     if changes(female_pose,pose())>500: break
    else: raise AssertionError("Male character did not appear")
    time.sleep(.4)
    motion(False)
    find_clip("SPRINT","male")
    motion(True)
    command("Play animation")
    motion(False)
    def preset(name,save):
     path=test_root/(name+".vmotion")
     title="Save motion preset" if save else "Open motion preset"
     command(title)
     filename(waitfor(lambda t,k:k=="#32770" and t==title),path)
     time.sleep(1.3)
     assert path.read_bytes().startswith(b"VMM1")
    sprint=pose()
    preset("Sprint stride",True)
    dictionary=pathlib.Path("assets/motion/move_m@generic.ycd").resolve()
    saved=dictionary.read_bytes()
    command("Load YCD")
    filename(waitfor(lambda t,k:k=="#32770" and t=="Select YCD or CodeWalker XML"),dictionary)
    time.sleep(1.25)
    find_clip("WALK DOWN","loaded")
    motion(False)
    command("Play animation")
    motion(True)
    command("Play animation")
    motion(False)
    held=pose()
    preset("Walking fit",True)
    preset("Sprint stride",False)
    motion(False)
    assert changes(sprint,pose())<300 and changes(held,pose())>500
    preset("Walking fit",False)
    motion(False)
    assert changes(held,pose())<300
    print("Restored independent bundled and imported motion frames from named files")
    command("Use current clip for sit")
    slot=pathlib.Path(env["LOCALAPPDATA"])/"vClothTool"/"male-sit.motion"
    assert slot.is_file() and slot.read_bytes().endswith(saved)
    command("Crouch pose")
    assert changes(held,pose())>500
    command("Sit pose")
    motion(False)
    assert changes(held,pose())<300
    command("Reset sit shortcut")
    assert not slot.exists()
    command("Sit pose")
    assert changes(held,pose())>500
    print("Saved the imported frame, recalled it after crouching and reset the male sit shortcut")
    for idle in ("Crouched idle","Seated idle"):
     command(idle)
     motion(False)
     command("Play animation")
     motion(True)
     command("Play animation")
     motion(False)
     frozen=pose()
     preset(idle,True)
     assert (test_root/(idle+".vmotion")).stat().st_size<100
     command("Sit pose" if idle=="Crouched idle" else "Crouch pose")
     assert changes(frozen,pose())>500
     preset(idle,False)
     motion(False)
     assert changes(frozen,pose())<300
    print("Played and restored both built-in idle loops at their saved frames")
    library=pathlib.Path(env["LOCALAPPDATA"])/"vClothTool"/"Motions"/"Male"
    assert library.is_dir()
    for name in ("Sprint stride","Walking fit","Seated idle"):
     (library/(name+".vmotion")).write_bytes((test_root/(name+".vmotion")).read_bytes())
    def find_preset(query,reference):
     command("Find motion preset")
     key(8)
     for ch in query:
      key(ord(ch))
      time.sleep(.04)
     key(13)
     time.sleep(1.1)
     motion(False)
     difference=changes(reference,pose())
     if difference>=300: shot("preset-recall-failure")
     assert difference<300,(query,difference)
    find_preset("FIT WALK",held)
    find_preset("STRIDE",sprint)
    close_and_wait(p,h)
    p=subprocess.Popen([exe,project_file],startupinfo=startup,env=env)
    h=waitfor(lambda t,k:t=="vClothTool")
    u.ShowWindow(h,4)
    # The last male garment is restored. Arrow down would wrap to female.
    time.sleep(1.8)
    find_preset("WALKING FIT",held)
    find_preset("SEATED",frozen)
    print("Searched saved imported, bundled and fitting frames with keyboard recall across restart")
    close_and_wait(p,h)
    assert original==project_file.read_bytes() and saved==dictionary.read_bytes()
    print("Searched female and male movement clips, played and paused an imported dictionary without editing the project")
    sys.exit(0)
   if "--ux-background-resource" in sys.argv:
    original=project_file.read_bytes()
    resource=test_root/"wardrobe"
    stream=resource/"stream"/"mp_f_freemode_01"
    stream.mkdir(parents=True)
    (resource/"fxmanifest.lua").write_text("fx_version 'cerulean'\ngame 'gta5'\n")
    (stream/"jbib_000_u.ydd").write_bytes((test_root/"shirt.ydd").read_bytes())
    (stream/"jbib_diff_000_a_uni.ytd").write_bytes((test_root/"shirt.ytd").read_bytes())
    command("From FiveM resource")
    d=waitfor(lambda t,k:k=="#32770" and t.startswith("Choose a clothing resource"))
    select_folder(d,resource,"Choose a clothing resource")
    target=test_root/"copied_pack"
    filename(waitfor(lambda t,k:k=="#32770" and t.startswith("Save editable add-on")),target)
    manifest=target/"copied_pack.vcloth"
    for _ in range(150):
     if manifest.is_file():break
     time.sleep(.1)
    row,=json.loads(manifest.read_bytes())["items"]
    assert row["gender"]=="female" and row["slot"]=="jbib"
    for relative,src in [(row["model"],"jbib_000_u.ydd"),(row["textures"][0],"jbib_diff_000_a_uni.ytd")]:
     asset=(target/relative).resolve()
     assert asset.is_relative_to(target) and asset.read_bytes()==(stream/src).read_bytes()
    time.sleep(1)
    shot("background-resource")
    close_and_wait(p,h)
    assert project_file.read_bytes()==original
    print("Background FiveM import published independent model and texture copies with the original tab intact")
    sys.exit(0)
   if "--ux-background-zip" in sys.argv:
    import zipfile
    original=project_file.read_bytes()
    archive=test_root/"loose.zip"
    with zipfile.ZipFile(archive,"w",compression=zipfile.ZIP_DEFLATED) as z:
     z.write(test_root/"shirt.ydd","mp_f_freemode_01_test^jbib_000_u.ydd")
     z.write(test_root/"shirt.ytd","mp_f_freemode_01_test^jbib_diff_000_a_uni.ytd")
    saved=archive.read_bytes()
    command("import five zip")
    filename(waitfor(lambda t,k:k=="#32770" and t=="Open"),archive)
    target=test_root/"unwrapped"
    filename(waitfor(lambda t,k:k=="#32770" and t.startswith("Choose a new folder for the imported project")),target)
    manifest=target/"unwrapped.vcloth"
    for _ in range(150):
     if manifest.is_file():break
     time.sleep(.1)
    row,=json.loads(manifest.read_bytes())["items"]
    assert row["gender"]=="female"
    assert (target/row["model"]).read_bytes()==(test_root/"shirt.ydd").read_bytes()
    assert (target/row["textures"][0]).read_bytes()==(test_root/"shirt.ytd").read_bytes()
    time.sleep(1)
    shot("background-zip")
    close_and_wait(p,h)
    assert project_file.read_bytes()==original and archive.read_bytes()==saved
    print("Background ZIP published a standalone garment and kept the open project and archive unchanged")
    sys.exit(0)
   if "--ux-updates" in sys.argv:
    saved=project_file.read_bytes()
    original=sha256(exe.read_bytes()).hexdigest()
    auto=test_updates_root/"vClothTool"/"updates"/("v"+new_version)
    if "--saved-channel" in sys.argv:
     release_list=test_updates_root/"trusted.txt"
     config=auto.parent/"channel.json"
     def configure(digest,expected):
      release_list.write_text(f"{digest}  vclothtool-v97.0.0-windows-x64.exe\n")
      command("Configure private updates")
      title="Choose a private update folder"
      select_folder(waitfor(lambda t,k:k=="#32770" and t==title),channel,title)
      filename(waitfor(lambda t,k:k=="#32770" and t=="Choose an independently trusted SHA256SUMS.txt"),release_list)
      plan_dialog("Private update status",True,expected_text=expected)
     configure("0"*64,"No matching portable build")
     assert not config.exists() and not auto.exists()
     configure(new_hash,"Startup checks enabled")
     assert json.loads(config.read_bytes())["manifest_sha256"]==sha256(manifest).hexdigest()
     previous=config.read_bytes()
     configure("0"*64,"No matching portable build")
     assert config.read_bytes()==previous
     if switch_update:
      reference=capture(h)
      def check_reopened_project():
       u.ShowWindow(h,4)
       deadline=time.monotonic()+12
       while time.monotonic()<deadline:
        time.sleep(.15)
        frame=capture(h)
        def changed(box):
         return sum(ImageChops.difference(reference.crop(box),frame.crop(box)).convert("L").histogram()[10:])
        if changed((285,36,460,63))<15 and changed((333,122,843,684))<500:return
       raise AssertionError("Reopened editor did not restore the project garment")
      command("Use staged update on startup")
      plan_dialog("Use staged update?",True)
      plan_dialog("Private update status",True,expected_text="will open")
      close_and_wait(p,h)
      assert project_file.read_bytes()==saved
      # Simulate a previous start that never acknowledged its first window.
      pending=auto.parent/"starting.json"
      pending.write_text(new_hash,encoding="ascii")
      p=subprocess.Popen([exe,project_file],startupinfo=startup,env=env)
      h=waitfor(lambda t,k:t=="vClothTool")
      check_reopened_project()
      command("Check private update")
      plan_dialog("Private update status",True,expected_text="did not finish opening")
      command("Use staged update on startup")
      plan_dialog("Use staged update?",True)
      plan_dialog("Private update status",True,expected_text="will open")
      assert not pending.exists()
      close_and_wait(p,h)
      print("Interrupted launch fell back to the original and accepted a verified retry")
      p=subprocess.Popen([exe,project_file],startupinfo=startup,env=env)
      assert p.wait(timeout=15)==0,"Original launcher did not hand off to the stage"
      p=staged_child(auto/"vClothTool.exe")
      h=waitfor(lambda t,k:t=="vClothTool")
      check_reopened_project()
      assert not pending.exists(),"The staged window did not acknowledge launch"
      command("Use original version on startup")
      plan_dialog("Private update status",True,expected_text="original version")
      close_and_wait(p,h)
      assert project_file.read_bytes()==saved
      p=subprocess.Popen([exe,project_file],startupinfo=startup,env=env)
      h=waitfor(lambda t,k:t=="vClothTool")
      check_reopened_project()
      close_and_wait(p,h)
      assert project_file.read_bytes()==saved and sha256(exe.read_bytes()).hexdigest()==original
      print("Verified staged startup, project handoff and return to the original executable")
      sys.exit(0)
     close_and_wait(p,h)
     auto.rename(test_updates_root/"initial stage")
     p=subprocess.Popen([exe,project_file],startupinfo=startup,env=env)
     h=waitfor(lambda t,k:t=="vClothTool")
     u.ShowWindow(h,4)
     time.sleep(1.6)
    deadline=time.monotonic()+15
    while not auto.exists() and time.monotonic()<deadline:time.sleep(.1)
    def verify_pair(directory):
     assert (directory/"vClothTool.exe").read_bytes()==payload
     assert sha256((directory/"rollback.exe").read_bytes()).hexdigest()==original
     assert (directory/"rollback.sha256").read_text().strip()==original+"  rollback.exe"
    verify_pair(auto)
    def pick(title,path):
     filename(waitfor(lambda t,k:k=="#32770" and t==title),path)
    def status(message):
     command("Check private update")
     plan_dialog("Private update status",True,expected_text=message)
    status("Update 97.0.0 ready")
    (auto/"rollback.exe").write_bytes(b"wrong build")
    (auto/"rollback.sha256").write_text(sha256(b"wrong build").hexdigest()+"  rollback.exe\n")
    status("Rollback copy does not match this build")
    assert (auto/"rollback.exe").read_bytes()==b"wrong build"
    print("Automatic staging verified both files and rejected a replaced backup and receipt")
    if "--saved-channel" in sys.argv:
     (channel/"update.json").write_bytes(manifest+b" ")
     status("Manifest SHA-256 mismatch")
     command("Disable private updates")
     plan_dialog("Private update status",True,expected_text="Startup checks disabled")
     status("No private channel configured")
     assert not config.exists() and (auto/"vClothTool.exe").read_bytes()==payload
     print("Saved channel rejected wrong checksums and a changed manifest, disabling retained staged files")
    newer=channel/"vclothtool-v97.0.0-windows-x64.exe"
    sums=test_updates_root/"SHA256SUMS.txt"
    import tomllib
    version=tomllib.loads(pathlib.Path("Cargo.toml").read_text())["package"]["version"]
    sums.write_text(f"{original}  vclothtool-v{version}-windows-x64.exe\n{new_hash}  {newer.name}\n")
    stage=test_updates_root/"manual update"
    def prepare():
     command("Prepare portable update")
     pick("Choose a newer portable release",newer)
     pick("Choose an independently trusted SHA256SUMS.txt",sums)
    newer.write_bytes(b"bad")
    prepare()
    plan_dialog("Portable build unavailable",True,expected_text="No matching portable build")
    assert not stage.exists()
    newer.write_bytes(payload)
    prepare()
    pick("Choose a new folder for the update and rollback copy",stage)
    plan_dialog("Portable build ready",True,expected_text="Prepared 97.0.0")
    verify_pair(stage)
    restored=test_updates_root/"restored.exe"
    command("Restore previous build")
    pick("Choose rollback.exe",stage/"rollback.exe")
    pick("Choose an independently trusted SHA256SUMS.txt",sums)
    pick("Restore portable build to a new file",restored)
    plan_dialog("Portable build ready",True,expected_text="Restored")
    assert sha256(restored.read_bytes()).hexdigest()==original==sha256(exe.read_bytes()).hexdigest()
    close_and_wait(p,h)
    assert project_file.read_bytes()==saved
    print("Rejected mismatched update, staged a trusted copy and restored the original executable byte for byte")
    sys.exit(0)
   if supplied_pack or {"--ux-pack-plan","--ux-pack-merge","--ux-optimise-look"}.intersection(sys.argv):
    source={f:f.read_bytes() for f in test_root.glob("*.y?d")}
    original=project_file.read_bytes()
    merge="--ux-pack-merge" in sys.argv
    preserve_look="--ux-optimise-look" in sys.argv
    merge_look="--merge-look" in sys.argv
    if merge_look:assert merge
    if preserve_look or merge_look:
     import zipfile,hashlib
     look=test_root/"viewport.vcloth.outfits"/"Before.voutfit"
     def project_look(save,path):
      artwork_command("Save look in project" if save else "Open look or repair missing garments")
      title="Name this project outfit" if save else "Open a project outfit"
      filename(waitfor(lambda t,k:k=="#32770" and t==title),path)
      deadline=time.monotonic()+15
      while time.monotonic()<deadline:
       time.sleep(.12)
       dialogs=[t for _,t,k in windows() if k=="#32770"]
       assert not any("missing" in t.lower() for t in dialogs),("Saved outfit needs repair",dialogs)
       if not dialogs and path.is_file():break
      else:raise AssertionError(("Outfit dialog did not finish",windows()))
     def active_piece(path):
      with zipfile.ZipFile(path) as archive:
       assert archive.testzip() is None
       return json.loads(archive.read("outfit.json"))["active"]
     project_look(True,look)
     saved_look=look.read_bytes()
     piece=active_piece(look)
     assert (piece["gender"],piece["slot"],piece["variation"])==("female","jbib" if merge_look or single_look else "lowr",0)
     texture=test_root/json.loads(original)["items"][0]["textures"][0]
     assert piece["texture"]["sha256"]==hashlib.sha256(source[texture]).hexdigest()
     if merge_look:
      look=look.rename(look.with_suffix(".VOUTFIT"))
     if merge_look or single_look:
      def verify_saved_look():
       assert look.read_bytes()==saved_look
       args=dict(project=str(project_file),include_gaps=True)
       msg=dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name="list_outfits",arguments=args))
       raw=subprocess.check_output([exe,"--mcp"],input=(json.dumps(msg)+chr(10)).encode(),env=env,timeout=20)
       result=json.loads(raw)["result"]
       entry,=json.loads(result["content"][0]["text"])["outfits"]
       assert entry["name"]=="Before" and entry["garment_count"]==1 and not entry["missing"],entry
    # The centred 860x600 GPUI review replaces the old native confirmation.
    left,top=(1260-860)//2,(820-600)//2
    def review_click(x,y=568):
     tap(left+x,top+y)
    def review_visible(visible):
     deadline=time.monotonic()+45
     while time.monotonic()<deadline:
      time.sleep(.12)
      frame=capture(h)
      # Bright heading over the normally empty upper-left viewport plus
      # footer buttons. The progress indicator alone cannot satisfy both.
      def ink(x,y,w,height):
       return sum(frame.crop((left+x,top+y,left+x+w,top+y+height)).convert("L").histogram()[145:])
      if (ink(90,5,240,42)>55 and ink(605,546,230,44)>70)==visible:return frame
     frame.save(evidence/"pack-review-timeout.png")
     raise AssertionError(("Pack review visibility",visible))
    def review_delta(a,b,area):
     return sum(ImageChops.difference(a.crop(area),b.crop(area)).convert("L").histogram()[15:])
    previous_outputs=optimisation_outputs(project_file)
    for apply in ([True] if preserve_look else [False,True]):
     if single_look:
      artwork_command("Optimise YDD and YTD textures together")
      batch_review(True)
      output=await_optimisation(project_file,previous_outputs,report=False)
      assert project_file.read_bytes()==original and look.read_bytes()==saved_look
      break
     command("Optimise entire pack")
     review_visible(True)
     first=shot("pack-review-first")
     if partial_pack and not apply:
      area=(left+16,top+244,left+844,top+335)
      key(0x26)
      skipped=shot("partial-skipped")
      assert review_delta(first,skipped,area)>250,"Skipped tab did not open"
      review_click(315,25)
      for letter in "PARTIAL":key(ord(letter))
      filtered=shot("partial-filter")
      assert review_delta(skipped,filtered,area)>90,"Expected only the unavailable YTD"
      for letter in "ZZZ":key(ord(letter))
      assert review_delta(filtered,shot("partial-empty"),area)>90,"No matching file in Skipped"
      key(0x1b);time.sleep(.35)
      key(0x28);time.sleep(.45)
      assert review_delta(first,capture(h),area)<100,"Failed to return to map review"
      print("Skipped tab, malformed texture filter and return to map review passed")
     if "--sort-savings" in sys.argv and not apply:
      assert supplied_pack
      area=(left+16,top+244,left+844,top+510)
      def sort_header(x):
       review_click(x,229)
       # Move off the header so the hover tooltip cannot obscure the first row.
       post(h,0x200,0,(left+180)|((top+32)<<16))
       time.sleep(.4)
      for x in (685,790):
       sort_header(x)
       ascending=shot("pack-sorted-"+str(x))
       sort_header(x)
       descending=capture(h)
       assert review_delta(ascending,descending,area)>300,"Savings order did not reverse"
       sort_header(x)
       assert review_delta(first,capture(h),area)<100,"Source order not restored"
      print("Sorted proposed VRAM and file savings in both directions and reset")
     if "--bulk-pages" in sys.argv and not apply:
      assert supplied_pack
      if "--size-filter" in sys.argv:
       review_click(808,154)
       time.sleep(.45)
       filtered=shot("pack-both-smaller")
       assert review_delta(first,filtered,(left+268,top+12,left+491,top+41))>50,"Size query did not change"
      else:
       review_click(315,25)
       for letter in "DXT":key(ord(letter))
       key(13);time.sleep(.4)
      rows=(left+16,top+244,left+844,top+510)
      page1=capture(h)
      review_click(260);time.sleep(.35)
      page2=capture(h)
      assert review_delta(page1,page2,rows)>500
      review_click(386);time.sleep(.35)
      assert review_delta(page2,shot("bulk-page-two"),rows)>150
      review_click(78);time.sleep(.4)
      assert review_delta(page1,shot("bulk-page-one"),rows)>150
      review_click(500);time.sleep(.4)
      assert review_delta(page1,capture(h),rows)<100
      review_click(260);time.sleep(.4)
      assert review_delta(page2,capture(h),rows)<100
      key(0x1b);time.sleep(.4)
      assert review_delta(first,capture(h),rows)<100
      print("Filtered bulk choice and reversal affected both supplied pages")
     if "--sample-wipe" in sys.argv and not apply:
      assert supplied_pack
      for term in ("LOWR","JBIB"):
       review_click(315,25)
       for letter in term:key(ord(letter))
       key(13)
       time.sleep(.35)
       filtered=capture(h)
       key(0x20)
       deadline=time.monotonic()+18
       while time.monotonic()<deadline:
        time.sleep(.1)
        current=capture(h)
        if sum(current.getpixel((630,y))[0]>240 for y in range(312,400))>75:break
       else:
        current.save(evidence/"sample-wipe-timeout.png")
        raise AssertionError(("Map comparison missing",term))
       current.save(evidence/("sample-wipe-"+term+".png"))
       key(0x1b);time.sleep(.4)
       area=(left+16,top+246,left+844,top+510)
       assert review_delta(filtered,capture(h),area)<100,"Filtered review lost on return"
       key(0x1b);time.sleep(.4)
       assert review_delta(first,capture(h),area)<100,"Filter did not clear"
       assert optimisation_outputs(project_file)==previous_outputs and all(f.read_bytes()==data for f,data in source.items())
      print("Both supplied Rencloth groups previewed from filtered rows without publication")
     if "--bulk-decisions" in sys.argv and apply:
      assert "--ux-pack-plan" in sys.argv
      review_click(315,25)
      for letter in "SECOND":key(ord(letter))
      time.sleep(.35)
      if "--disk-growth" in sys.argv:
       before=capture(h)
       review_click(746,154)
       time.sleep(.35)
       assert review_delta(before,capture(h),(left+268,top+12,left+491,top+41))>50,"Disk filter did not update search"
       print("Combined a filename with the disk growth filter",flush=True)
      filtered=shot("pack-bulk-filtered")
      review_click(386)
      time.sleep(.3)
      selected=shot("pack-bulk-selected")
      area=(left+16,top+238,left+844,top+279)
      assert review_delta(filtered,selected,area)>80,"Keep matches did not affect first row"
      review_click(500)
      time.sleep(.3)
      assert review_delta(filtered,capture(h),area)<60,"Use matches did not reverse keep"
      review_click(386)
      key(0x1b);time.sleep(.4)
      assert review_delta(first,capture(h),(left+16,top+275,left+844,top+302))<60,"Keep changed unmatched file"
     if "--keep-original" in sys.argv and apply:
      review_click(31,257)
      kept=shot("pack-kept")
      area=(left+16,top+235,left+844,top+275)
      assert review_delta(first,kept,area)>80,"No selection change"
      review_click(295,257)
      time.sleep(.65)
      key(ord("K"));time.sleep(.25);key(0x1b);time.sleep(.4)
      assert review_delta(first,capture(h),area)<100,"Wipe did not restore file"
      review_click(31,257)
     if "--map-wipe" in sys.argv and not apply:
      assert "--ux-pack-plan" in sys.argv
      # Embedded YDD maps vary by fixture. Compare the two authored YTDs only.
      review_click(315,25)
      for letter in "YTD":key(ord(letter))
      key(13);time.sleep(.35)
      filtered=capture(h)
      review_click(295,257)
      def wait_wipe():
       deadline=time.monotonic()+10
       while time.monotonic()<deadline:
        frame=capture(h)
        if any(frame.getpixel((x,360))[0]>240 for x in range(628,633)):return frame
        time.sleep(.08)
       frame.save(evidence/"wipe-timeout.png")
       raise AssertionError("No staged texture divider")
      preview=wait_wipe()
      preview.save(evidence/"pack-wipe.png")
      for m,k,x in [(513,1,630),(512,1,695),(512,1,730),(514,0,730)]:
       post(h,m,k,x|(412<<16))
       time.sleep(.12)
      moved=shot("pack-wipe-moved")
      assert any(moved.getpixel((x,360))[0]>240 for x in range(728,733)),"Drag did not move divider"
      key(ord("D"))
      diff=shot("pack-wipe-diff")
      assert review_delta(moved,diff,(510,320,750,480))>5000,"Difference image missing"
      def difference_pixels(image):
       pixels=image.crop((510,320,750,480))
       assert pixels.getchannel(0)==pixels.getchannel(1)==pixels.getchannel(2),"Expected greyscale difference"
       return sum(pixels.getchannel(0).histogram()[32:])
      assert difference_pixels(diff)>8000,"Native alpha changes disappeared"
      key(ord("D"))
      key(0x27)
      other=shot("pack-wipe-next")
      assert review_delta(moved,other,(120,35,1120,113))>50,"Arrow did not change map"
      key(ord("D"))
      scaled=shot("pack-wipe-scaled-diff")
      assert difference_pixels(scaled)==0,"Expected a small scaled colour difference"
      assert review_delta(diff,scaled,(510,320,750,480))>8000,"Comparison did not switch modes"
      key(0x1b)
      time.sleep(.5)
      area=(left+16,top+246,left+844,top+510)
      assert review_delta(filtered,capture(h),area)<100,"Wipe lost filtered review"
      key(0x1b);time.sleep(.4)
      assert review_delta(first,capture(h),area)<100,"YTD filter did not clear"
      assert optimisation_outputs(project_file)==previous_outputs and all(f.read_bytes()==data for f,data in source.items())
      print("Staged map wipe, difference view, keyboard navigation and return passed")
     if "--ux-pack-plan" in sys.argv and not apply:
      area=(left+16,top+246,left+844,top+510)
      review_click(315,25)
      for letter in "ZZZ999":key(ord(letter))
      empty=shot("pack-search-empty")
      assert review_delta(first,empty,area)>300,"Filter did not hide rows"
      key(0x1b);time.sleep(.45)
      assert review_delta(first,capture(h),area)<100,"Escape did not clear filter"
      def step_pack_tab(direction,label):
       previous=capture(h)
       key(direction)
       deadline=time.monotonic()+5
       while time.monotonic()<deadline:
        current=capture(h)
        if review_delta(previous,current,(left+16,top+177,left+390,top+208))>100:
         return current
        time.sleep(.05)
       current.save(evidence/(label+"-timeout.png"))
       raise AssertionError(("Pack tab did not change",label))
      step_pack_tab(0x26,"pack-impact")
      findings=step_pack_tab(0x26,"pack-findings")
      assert review_delta(first,findings,(left+16,top+216,left+844,top+340))>300,"Findings missing"
      step_pack_tab(0x28,"pack-back-impact")
      textures=step_pack_tab(0x28,"pack-back-textures")
      assert review_delta(first,textures,area)<100,"Return from findings"
      print("Filtered texture rows, cleared search and navigated findings")
     if "--ux-skipped" in sys.argv:
      key(0x26)
      skipped=shot("pack-skipped")
      area=(left+16,top+216,left+844,top+340)
      assert review_delta(first,skipped,area)>240,"Skipped page missing"
      review_click(315,25)
      for letter in "COLLECTION":key(ord(letter))
      assert review_delta(skipped,shot("pack-reason"),area)<100,"Reason search hid the matching pair"
      for letter in "ZZZ":key(ord(letter))
      assert review_delta(skipped,shot("pack-no-match"),area)>120,"Reason search did not filter"
      key(0x1b);time.sleep(.3)
      key(0x28);time.sleep(.4)
      assert review_delta(first,capture(h),area)<100,"Did not return to Textures"
     elif merge or preserve_look:
      key(0x26)  # Up from Textures wraps to Impact.
      impact=shot("look-impact" if preserve_look else "merge-impact")
      assert review_delta(first,impact,(left+16,top+220,left+844,top+340))>240,"Impact missing"
      key(0x28)
      time.sleep(.45)
      assert review_delta(first,capture(h),(left+16,top+220,left+844,top+340))<100,"Return from Impact"
      print("Impact page opened and returned to the original changes")
     if "--select-merge" in sys.argv:
      assert merge
      key(0x28)
      time.sleep(.4)
      pairs=capture(h)
      if "--filter-merge" in sys.argv:
       review_click(315,25)
       for letter in "SECOND":key(ord(letter))
       key(13)
       time.sleep(.35)
       review_click(386)
       key(0x1b)
       time.sleep(.35)
       changed=capture(h)
       assert review_delta(pairs,changed,(left+16,top+245,left+844,top+269))>40
       assert review_delta(pairs,changed,(left+16,top+272,left+844,top+297))<35
       review_click(42,257)
      review_click(42,284)
      time.sleep(.4)
      area=(left+16,top+272,left+844,top+297)
      assert review_delta(pairs,capture(h),area)>40,"Second merge did not change"
      if not apply:
       review_click(42,284)
       time.sleep(.4)
       assert review_delta(pairs,capture(h),area)<35,"Second merge did not restore"
     if supplied_pack:
      rows_area=(left+12,top+235,left+845,top+535)
      review_click(260)
      last=shot("pack-review-next")
      assert review_delta(first,last,rows_area)>500,"Next did not advance the 18-file review"
      for x,expected in [(78,first),(300,last),(40,first),(260,last)]:
       review_click(x)
       assert review_delta(expected,capture(h),rows_area)<100,("Incorrect pack review page",x)
      key(ord("1"))
      key(13)
      time.sleep(.4)
      assert review_delta(first,capture(h),rows_area)<100,"Typing page 1 did not navigate"
      key(ord("2"))
      key(13)
      time.sleep(.4)
      assert review_delta(last,capture(h),rows_area)<100,"Typing page 2 did not navigate"
     elif not merge and not preserve_look:
      review_click(720,192)
      toggle=(left+585,top+168,left+850,top+215)
      assert review_delta(first,capture(h),toggle)>30,"Merge toggle did not change"
      if "--bulk-decisions" in sys.argv:
       time.sleep(.45)
       unmerged=shot("pack-unmerged")
       assert review_delta(first,unmerged,(left+565,top+12,left+844,top+41))>6,"Exact duplicate count did not update"
     assert optimisation_outputs(project_file)==previous_outputs,"Review published before Apply"
     review_click(775 if apply else 650)
     review_visible(False)
     if apply:
      output=await_optimisation(project_file,previous_outputs)
     else:
      assert optimisation_outputs(project_file)==previous_outputs,"Cancelled review published files"
     assert all(f.read_bytes()==data for f,data in source.items())
     assert project_file.read_bytes()==original
    if not single_look:
     report=json.loads((output/"optimisation.json").read_bytes())
     formats={m["output"] for f in report["files"] for m in f["maps"] if m["output"]}
    def verify_saved_copies():
     # Save can move assets into numbered folders. Follow the manifest and
     # compare the actual linked bytes with the approved copies or originals.
     command("Save project")
     saved=json.loads(project_file.read_bytes())["items"]
     approved={pathlib.Path(f["source"]):output/f["copy"] for f in report["files"] if f["copy"]}
     assert approved
     for row,before in zip(saved,json.loads(original)["items"],strict=True):
      for name,old in zip([row["model"],*row["textures"]],[before["model"],*before["textures"]],strict=True):
       assert not pathlib.Path(name).is_absolute(),name
       linked=(project_file.parent/name).resolve(strict=True)
       previous=test_root/old
       assert linked.is_relative_to(test_root) and linked.read_bytes()==approved.get(previous,previous).read_bytes(),name
       if previous in approved:
        assert linked.samefile(approved[previous]),"Save duplicated an approved texture"
     assert all(f.read_bytes()==data for f,data in source.items())
    if preserve_look:
     if single_look:
      converted,=output.rglob(texture.name)
      updated=converted.read_bytes()
      assert updated!=source[texture]
      before=[[source[test_root/row["model"]],source[test_root/row["textures"][0]]]
              for row in json.loads(original)["items"]]
      applied=savefiles()
      assert applied[0][1]==updated and applied[1]==before[1],(
       "Original manifest",project_file.read_bytes()==original,
       "First unchanged",applied[0]==before[0],"Second unchanged",applied[1]==before[1])
      verify_saved_look()
      # Undo history is session-local. Exercise it before restarting, then
      # publish the same change again via Redo for the cold reopen check.
      command("Undo project edit")
      assert savefiles()==before
      verify_saved_look()
      command("Redo project edit")
      assert savefiles()==applied
      verify_saved_look()
      print("Single garment saved look resolved after Apply, Undo and Redo. Second garment unchanged.")
     else:
      assert not report["merged_rows"] and report["duplicate_rows_before"]==[]
      converted,=[f for f in report["files"] if pathlib.Path(f["source"])==texture]
      assert converted["copy"] and any(m["output"] in ("DXT1","DXT5") for m in converted["maps"])
      updated=(output/converted["copy"]).read_bytes()
      command("Save project")
     assert updated!=source[texture]
     close_and_wait(p,h,timeout=25)
     saved=project_file.read_bytes()
     rows=json.loads(saved)["items"]
     assert len(rows)==2 and (test_root/rows[0]["textures"][0]).read_bytes()==updated
     approved_path=converted if single_look else output/converted["copy"]
     assert (test_root/rows[0]["textures"][0]).samefile(approved_path),"Converted file copied again on save"
     print("Save retained the project-owned optimised file directly")
     if repeat_look:
      # Simulate taking the archive away, then returning it after a second conversion.
      external=test_root/"Away.voutfit"
      look.rename(external)
      fixture=json.loads(saved)
      fixture["texture_limit"]=512
      project_file.write_text(json.dumps(fixture))
      previous_outputs=optimisation_outputs(project_file)
      p=subprocess.Popen([exe,project_file],startupinfo=startup,env=env)
      h=waitfor(lambda t,k:t=="vClothTool")
      u.ShowWindow(h,4)
      time.sleep(1.6)
      artwork_command("Optimise YDD and YTD textures together")
      batch_review(True)
      output=await_optimisation(project_file,previous_outputs,report=False)
      applied=savefiles()
      close_and_wait(p,h,timeout=25)
      saved=project_file.read_bytes()
      rows=json.loads(saved)["items"]
      assert applied[0][1]!=updated and applied[1]==before[1]
      updated=applied[0][1]
      assert (test_root/rows[0]["textures"][0]).resolve().is_relative_to(output.resolve())
      external.rename(look)
      verify_saved_look()
      print("Returned external look resolved after two separate optimisations")
     assert look.read_bytes()==saved_look
     p=subprocess.Popen([exe,project_file],startupinfo=startup,env=env)
     h=waitfor(lambda t,k:t=="vClothTool")
     u.ShowWindow(h,4)
     time.sleep(1.6)
     # Establish both references in the new process with managed filenames.
     tap(115,281)
     first=shot("optimise-look-first")
     tap(115,335 if single_look else 389)
     other=shot("optimise-look-other")
     mesh=(333,122,843,684)
     title=(285,36,650,63)
     assert review_delta(first,other,mesh)>1000 and review_delta(first,other,title)>30
     project_look(False,look)
     deadline=time.monotonic()+12
     stable=0
     while time.monotonic()<deadline:
      time.sleep(.15)
      frame=capture(h)
      assert not any("missing" in t.lower() and k=="#32770" for _,t,k in windows()),windows()
      same=review_delta(first,frame,mesh)<500 and review_delta(first,frame,title)<15
      stable=stable+1 if same else 0
      if stable>=4:break
     else:
      frame.save(evidence/"optimise-look-failed.png")
      raise AssertionError(("Saved outfit did not restore the correct model",windows()))
     frame.save(evidence/"optimise-look-restored.png")
     # Capture what the app actually loaded, including the converted YTD.
     after=look.with_name("After.voutfit")
     project_look(True,after)
     restored=active_piece(after)
     assert (restored["gender"],restored["slot"],restored["variation"])==("female","jbib" if single_look else "lowr",0)
     assert restored["texture"]["sha256"]==hashlib.sha256(updated).hexdigest()
     assert restored["model"]["sha256"]==hashlib.sha256((test_root/rows[0]["model"]).read_bytes()).hexdigest()
     close_and_wait(p,h,timeout=25)
     assert look.read_bytes()==saved_look and project_file.read_bytes()==saved
     assert all(f.read_bytes()==data for f,data in source.items())
     print("Saved look restored its converted YTD and garment after optimisation, save and restart. Original archive intact.")
     sys.exit(0)
    if supplied_pack:
     files=report["files"]
     assert report["linked_disk_bytes_saved"]==report["before_disk"]-report["after_disk"]
     assert report["linked_vram_bytes_saved"]==report["before_vram"]-report["after_vram"]
     assert report["linked_oversized_after"]==report["oversized_after"]
     assert report["linked_incomplete_mips_after"]==report["incomplete_mips_after"]
     assert len(files)==18 and report["role_limits"]==[512]*3
     assert formats and formats<={"DXT1","DXT5"} and report["after_vram"]<report["before_vram"]
     if partial_pack:
      (bad,reason),=report["unavailable"]
      assert pathlib.Path(bad)==malformed and isinstance(reason,str) and reason.strip(),(bad,reason)
      assert report["duplicate_rows_before"] is None and report["duplicate_rows_after"] is None
      assert report["duplicate_check_error"] and report["merge_groups"]==report["merged_rows"]==[]
      assert not list(output.rglob(malformed.name)) and malformed.read_bytes()==source[malformed]
      initial_rows=json.loads(original)["items"]
      valid={test_root/name for item in initial_rows
             for name in [item["model"],*item["textures"]]}-{malformed}
      assert {pathlib.Path(f["source"]) for f in files}==valid
      assert any(f["copy"] and pathlib.Path(f["source"]).name in initial_rows[1]["textures"] for f in files)
     else:
      assert report["duplicate_rows_before"]==report["duplicate_rows_after"]==[]
     assert report["before_disk"]==sum(len(source[pathlib.Path(f["source"])]) for f in files)
     assert report["after_disk"]==sum((output/f["copy"] if f["copy"] else pathlib.Path(f["source"])).stat().st_size for f in files)
     assert sum(f["source"].endswith(".ytd") for f in files)==16
     for f in files:
      if not f["copy"]:
       assert all(m["output"] is None and m["bytes"]==m["old_bytes"] for m in f["maps"])
      else:
       assert any(m["output"] for m in f["maps"])
     if "--map-roles" in sys.argv:
      proposed=[m for f in files for m in f["maps"] if m["output"]]
      assert all(m["reason"] in ("Compression","Resolution limit","Solid colour","Repeated pixels") for m in proposed)
      assert all(not m["opacity_weighted"] or (m["role"]=="Diffuse" and m["alpha"] and m["output"]=="DXT5") for m in proposed)
      print("Roles",sorted(set(m["role"] for m in proposed)),"weighted",sum(m["opacity_weighted"] for m in proposed),"of",len(proposed))
     print("Checked",report["changed"],"optimised copies and",18-report["changed"],"unchanged resources")
     if "--ux-optimised-migration" in sys.argv:
      # Use bytes produced by the actual optimiser, with new collection,
      # drawable and texture IDs. No deployed resource is opened or edited.
      garment=json.loads(original)["items"][0]
      assert garment["gender"]=="female" and garment["slot"]=="lowr"
      copies={pathlib.Path(f["source"]):output/f["copy"] for f in files if f["copy"]}
      model=test_root/garment["model"]
      texture=next(test_root/t for t in garment["textures"] if test_root/t in copies)
      assert copies[texture].read_bytes()!=source[texture]
      old,new=test_root/"original",test_root/"replacement"
      inputs={}
      for folder,index,letter in [(old,2,"a"),(new,3,"b")]:
       stream=folder/"stream"
       stream.mkdir(parents=True)
       inputs[folder/"fxmanifest.lua"]=b"fx_version 'cerulean'\ngame 'gta5'\n"
       prefix=f"mp_f_freemode_01_{folder.name}^lowr"
       inputs[stream/f"{prefix}_{index:03}_r.ydd"]=source[model] if folder==old else copies.get(model,model).read_bytes()
       inputs[stream/f"{prefix}_diff_{index:03}_{letter}_whi.ytd"]=source[texture] if folder==old else copies[texture].read_bytes()
      db=test_root/"appearances.json"
      inputs[db]=json.dumps([dict(model="mp_f_freemode_01",components=[
       dict(component_id=4,collection="original",drawable=2,texture=0)])]).encode()
      for path,data in inputs.items():path.write_bytes(data)
      trusted=output/"optimisation.json"
      inputs[trusted]=trusted.read_bytes()
      selection=trusted
      if "--ux-report-chain" in sys.argv:
       # Simulate an earlier lossless container pass, then follow the real
       # optimiser report. The old and new resource trees are test copies.
       import zlib,hashlib
       raw=source[texture]
       prior=raw[:16]+zlib.compress(zlib.decompress(raw[16:],-15),level=0,wbits=-15)
       assert prior!=raw
       old_tex,=(old/"stream").glob("*.ytd")
       inputs[old_tex]=prior
       old_tex.write_bytes(prior)
       def digest(data):return hashlib.sha256(data).digest()
       def fingerprint(data):return digest(b"female\0lowr\0"+digest(source[model])+digest(data)).hex()
       earlier=output/"earlier.json"
       inputs[earlier]=json.dumps({"variation_links":[[fingerprint(prior),fingerprint(raw)]]}).encode()
       earlier.write_bytes(inputs[earlier])
       selection=f'"{trusted}" "{earlier}"'
      dest=test_root/"migration"
      artwork_command("Migrate optimised clothing IDs")
      for which,folder in [("old",old),("new",new)]:
       label=f"Select the {which} FiveM clothing resource"
       select_folder(waitfor(lambda t,k:k=="#32770" and t==label),folder,label)
      for prefix,path in [("Select the trusted optimisation report",selection),("Appearance JSON export",db)]:
       filename(waitfor(lambda t,k:k=="#32770" and t.startswith(prefix)),path)
      post(waitfor(lambda t,k:k=="#32770" and t.startswith("Collection offsets JSON")),0x10,0)
      filename(waitfor(lambda t,k:k=="#32770" and t.startswith("Save private migration")),dest)
      for _ in range(140):
       if dest.is_dir():break
       time.sleep(.1)
      assert dest.is_dir(),windows()
      migration=json.loads((dest/"migration.json").read_bytes())
      mapping,=migration["mapping"]
      assert mapping["status"]=="optimised" and migration["changed"]==1 and not migration["review"],migration
      assert json.loads((dest/"candidate.json").read_bytes())==[dict(model="mp_f_freemode_01",components=[
       dict(component_id=4,collection="replacement",drawable=3,texture=1)])]
      rollback=dest/"rollback"
      assert (rollback/"original.json").read_bytes()==inputs[db]
      if "--ux-report-chain" in sys.argv:
       chain=[(dest/migration["optimisation_reports"][n-1]).read_bytes() for n in mapping["report_steps"]]
       assert chain==[inputs[earlier],inputs[trusted]]
       print("Two-pass picker, candidate and rollback reports verified",flush=True)
      else:
       assert (rollback/"optimisation.json").read_bytes()==inputs[trusted]
      for path,data in inputs.items():
       assert path.read_bytes()==data,path
       if path.is_relative_to(old):
        assert (rollback/"resource"/path.relative_to(old)).read_bytes()==data,path
      assert all(f.read_bytes()==data for f,data in source.items()) and project_file.read_bytes()==original
      print("Migrated an optimised texture across collections and IDs. Original assets, report and appearance rollback matched.",flush=True)
      time.sleep(.5);key(0x1b);time.sleep(.3)
     verify_saved_copies()
     command("Undo project edit")
     command("Save project")
     rows=json.loads(project_file.read_bytes())["items"]
     for row,old in zip(rows,json.loads(original)["items"],strict=True):
      assert len(row["textures"])==len(old["textures"])
      for current,previous in zip([row["model"],*row["textures"]],[old["model"],*old["textures"]],strict=True):
       assert (test_root/current).read_bytes()==source[test_root/previous]
     close_and_wait(p,h)
     print("Partial pack, malformed YTD preserved, no merges, disk" if partial_pack else "Supplied pack 16 variations, disk",report["before_disk"],report["after_disk"],
           "texture memory",report["before_vram"],report["after_vram"],"undo verified")
     sys.exit(0)
    if {"--keep-original","--bulk-decisions"}.intersection(sys.argv):
     kept_source,=report["kept_originals"]
     if "--bulk-decisions" in sys.argv:assert pathlib.Path(kept_source).name=="second.ytd"
     skipped,=[f for f in report["files"] if f["source"]==kept_source]
     assert skipped["copy"] is None and all(m["output"] is None and m["bytes"]==m["old_bytes"] for m in skipped["maps"])
     assert len(formats)==1 and report["changed"]==len(list(output.rglob("*.ytd")))==1
     print("One optimised copy, one original, no rejected output")
    else:
     assert formats=={"DXT1","DXT5"} and report["after_vram"]<report["before_vram"],report
    if "--ux-skipped" in sys.argv:
     assert report["merged_rows"]==[[1,3]],report
     assert report["skipped_pairs"]==[{"pair":[1,2],"reason":"Different collections"}],report
     assert report["skipped_merges"]==1
     command("Undo project edit")
     command("Save project")
     assert len(json.loads(project_file.read_bytes())["items"])==3
     close_and_wait(p,h)
     print("Skipped model search, cancel, apply and one-based pair report passed")
     sys.exit(0)
    if merge:
     assert report["duplicate_rows_before"]==[[3,1]] and report["duplicate_rows_after"]==[],report
     if "--select-merge" in sys.argv:
      assert report["merged_rows"]==[[1,2]],report
      assert report["skipped_pairs"]==[{"pair":[1,3],"reason":"Kept by user"}]
     else:
      assert report["merged_rows"]==[[1,2],[1,3]],report
      assert report["linked_disk_after"]<report["after_disk"],report
      assert report["linked_disk_bytes_saved"]>report["disk_bytes_saved"]
      assert report["linked_vram_bytes_saved"]>=report["vram_bytes_saved"]
     converted={pathlib.Path(f["source"]).name:(output/f["copy"]).read_bytes()
                for f in report["files"] if f["copy"] and f["source"].endswith(".ytd")}
     assert converted["shirt.ytd"]!=converted["second.ytd"]
     if "--select-merge" in sys.argv:
      time.sleep(1)
      command("Save project")
      for _ in range(80):
       time.sleep(.1)
       if project_file.read_bytes()!=original:break
      assert project_file.read_bytes()!=original,windows()
     else:
      command("Save project")
     saved_rows=json.loads(project_file.read_bytes())["items"]
     if "--select-merge" in sys.argv:
      merged,other=saved_rows
      assert len(other["textures"])==1 and (test_root/other["textures"][0]).read_bytes()==converted["shirt.ytd"]
      print("Selective merge retained the third model and recorded its decision")
     elif "--cross-gender" in sys.argv:
      merged,other=saved_rows
      assert merged["gender"]=="female" and other["gender"]=="male"
      assert len(other["textures"])==1 and (test_root/other["textures"][0]).read_bytes()==converted["shirt.ytd"]
      assert report["skipped_merges"]==0
      print("Identical male model retained separately without a duplicate or skipped merge")
     else:
      merged,=saved_rows
     assert [(test_root/f).read_bytes() for f in merged["textures"]]==[converted["shirt.ytd"],converted["second.ytd"]]
     if merge_look:verify_saved_look()
     command("Undo project edit")
     command("Save project")
     if merge_look:
      verify_saved_look()
      print("Saved look resolved after merge and undo with original archive intact")
     restored=json.loads(project_file.read_bytes())["items"]
     for row,old in zip(restored,json.loads(original)["items"],strict=True):
      assert row["index"]==old["index"]
      assert (test_root/row["model"]).read_bytes()==source[test_root/old["model"]]
      assert [(test_root/f).read_bytes() for f in row["textures"]]==[source[test_root/f] for f in old["textures"]]
     close_and_wait(p,h)
     assert all(f.read_bytes()==data for f,data in source.items())
     if "--cross-gender" in sys.argv:
      print("Undo restored all four original garments across genders")
     else:
      print("Default merge retained both distinct textures and undo restored all three original garments")
     sys.exit(0)
    import struct,zlib
    assert report["duplicate_rows_before"]==report["duplicate_rows_after"]==[[3,1]],report
    assert report["duplicate_check_error"] is None
    assert len(report["files"])==len(source)==4
    before_disk=after_disk=0
    for resource in report["files"]:
     src=pathlib.Path(resource["source"])
     dst=output/resource["copy"] if resource["copy"] else src
     assert resource["before_disk"]==len(source[src])
     assert resource["after_disk"]==dst.stat().st_size
     before_disk+=len(source[src])
     after_disk+=dst.stat().st_size
     if src.suffix==".ytd" and resource["copy"]:
      data=zlib.decompress(dst.read_bytes()[16:],-15)
      def pointer(address):
       return struct.unpack_from("<Q",data,address)[0]&0xfffffff
      desc=pointer(pointer(48))
      width,height=struct.unpack_from("<HH",data,desc+80)
      tag=data[desc+88:desc+92].decode("ascii")
      levels=data[desc+93]
      entry=resource["maps"][0]
      edge=64 if "--map-wipe" in sys.argv and src.name=="second.ytd" else 4
      assert tag==entry["output"] and [width,height]==entry["after"]==[edge,edge]
      assert levels==entry["levels"]==edge.bit_length()
      blocks=sum(max(1,(edge>>n)//4)**2 for n in range(levels))
      assert entry["bytes"]==blocks*(8 if tag=="DXT1" else 16)
    assert report["before_disk"]==before_disk and report["after_disk"]==after_disk
    assert report["disk_bytes_saved"]==before_disk-after_disk
    savings=sum(m["old_bytes"]-m["bytes"] for f in report["files"] for m in f["maps"])
    assert savings==report["vram_bytes_saved"]==report["before_vram"]-report["after_vram"]
    print("Verified duplicate rows, disk bytes",before_disk,after_disk,"and texture savings",savings)
    verify_saved_copies()
    command("Undo project edit")
    command("Save project")
    rows=json.loads(project_file.read_bytes())["items"]
    assert all((test_root/row["textures"][0]).read_bytes()==source[test_root/name] for row,name in zip(rows,["shirt.ytd","second.ytd","shirt.ytd"],strict=True))
    close_and_wait(p,h)
    decision="DXT1 and DXT5" if formats=={"DXT1","DXT5"} else "reviewed choices"
    print(f"Whole-pack review cancelled, applied {decision}, undid links and saved original bytes")
   elif "--ux-game-capture" in sys.argv:
    from PIL import Image
    original=project_file.read_bytes()
    reference=test_root/"game capture.png"
    fixture=Image.new("RGB",(320,180),(17,192,39))
    fixture.paste((243,19,71),(160,0,320,180))
    fixture.save(reference)
    source=reference.read_bytes()
    def colours(frame,area):
     pixels=frame.crop(area).convert("RGB")
     data=getattr(pixels,"get_flattened_data",None) or pixels.getdata
     return [sum(1 for rgb in data() if all(abs(x-y)<4 for x,y in zip(rgb,target))) for target in [(17,192,39),(243,19,71)]]
    def choose():
     command("Compare game screenshot")
     return waitfor(lambda t,k:k=="#32770" and t=="Compare game screenshot")
    def export_pair(name):
     target=test_root/(name+".png")
     command("Save comparison PNG")
     filename(waitfor(lambda t,k:k=="#32770" and t=="Save As"),target,"comparison.png")
     for _ in range(80):
      if target.is_file():break
      time.sleep(.1)
     with Image.open(target) as png:
      assert png.format=="PNG"
      w,hgt=png.size
      a=colours(png,(0,0,w//2,hgt))
      b=colours(png,(w//2,0,w,hgt))
      assert b==[0,0] and a[0]>4000,(name,png.size,a,b)
      if name=="split":assert a[1]>4000,a
      else:assert a[1]<a[0]//20,a
     assert project_file.read_bytes()==original and reference.read_bytes()==source
    before=shot("game-capture-before")
    post(choose(),0x10,0)
    cancel=shot("game-capture-cancel")
    area=(290,108,871,670)
    assert colours(before,area)==colours(cancel,area)==[0,0]
    filename(choose(),reference)
    split=shot("game-capture-split")
    left=colours(split,(290,101,576,685))
    assert min(left)>13000 and max(left)<30000,left
    assert colours(split,(600,101,866,685))==[0,0]
    export_pair("split")
    command("after wipe")
    wipe=shot("game-capture-wipe")
    assert colours(wipe,area)[0]>left[0]*2
    export_pair("wipe")
    print("Split and wipe PNG exports kept the reference on the left and the live view on the right")
    key(27)
    assert colours(shot("game-capture-live"),area)==[0,0]
    command("Clear pinned render")
    close_and_wait(p,h)
    assert project_file.read_bytes()==original and reference.read_bytes()==source
    print("Game screenshot retained both colour channels, split, wipe, Escape and cancel passed")
    sys.exit(0)
   elif "--ux-viewport" in sys.argv:
    from test_viewport_roadmap import verify_viewport
    verify_viewport(command,shot,key,lambda msg,k,point:post(h,msg,k,point),project_file)
   elif "--ux-context" in sys.argv:
    originals={f:f.read_bytes() for f in test_root.iterdir() if f.suffix in (".vcloth",".ydd",".ytd")}
    tap(1030,50)  # Textures
    first=shot("texture-context-first")
    mesh=(333,122,843,684)
    def changed(a,b,box):
     return sum(ImageChops.difference(a.crop(box),b.crop(box)).convert("L").histogram()[10:])
    def expect_mesh(reference,label):
     for _ in range(60):
      time.sleep(.1)
      frame=capture(h)
      if changed(reference,frame,mesh)<250:return frame
     frame.save(evidence/(label+"-failed.png"))
     raise AssertionError((label,"Wrong rendered texture"))
    # Find the 34x50 selected tile by its bright outline. The next tile is
    # 38 pixels to its right, regardless of the height of the header above.
    pixels=first.convert("RGB").load()
    edges=[(x,y) for x in range(895,975) for y in range(135,280)
           if all(min(pixels[x+dx,y+dy])>160 for dx in (0,33) for dy in (8,20,40))]
    assert edges,"Missing variation 1 focus outline"
    left,top=edges[0]
    x,y=left+38+17,top+25
    menu=(x+6,y+6,x+130,y+76)
    # Space provides an independent rendering of variation 2.
    key(0x20)
    second=shot("texture-context-second")
    assert changed(first,second,mesh)>1000,"Sample variations look identical"
    key(0x20)
    expect_mesh(first,"texture-context-reset")
    def open_menu(label):
     for msg,k in [(512,0),(516,2),(517,0)]:
      post(h,msg,k,x|(y<<16))
      time.sleep(.08)
     opened=shot(label)
     assert changed(first,opened,menu)>350,"Texture menu did not open"
     assert changed(first,opened,mesh)<250,"Right click selected the variation"
    open_menu("texture-context-menu")
    key(27)
    post(h,512,0,1030|(50<<16))  # Restore the original hover state.
    cancelled=shot("texture-context-cancel")
    assert changed(first,cancelled,menu)<100,"Escape left the texture menu open"
    assert changed(first,cancelled,mesh)<250,"Escape changed the preview"
    open_menu("texture-context-reopen")
    tap(x+65,y+18)  # Preview texture
    expect_mesh(second,"texture-context-preview").save(evidence/"texture-context-preview.png")
    close_and_wait(p,h)
    assert all(f.read_bytes()==data for f,data in originals.items()),"Preview modified project or assets"
    print("Texture menu Escape cancelled, Preview rendered variation 2 and project closed unchanged.")
   elif "--ux-browser-keys" in sys.argv:
    from itertools import groupby
    originals={f:f.read_bytes() for f in test_root.iterdir() if f.suffix in (".vcloth",".ydd",".ytd")}
    references={}
    # The filters can wrap. Anchor to the category header, independently of
    # the selected garment, so the assertion still detects a wrong row.
    initial=capture(h)
    headers=[]
    for colour,run in groupby(range(170,350),lambda y:initial.getpixel((152,y))[:3]):
     ys=list(run)
     if colour==(35,35,35) and len(ys)==40:
      headers.append(ys[0]+len(ys)//2)
    assert len(headers)==1,("Missing or ambiguous category header",headers)
    first_row=headers[0]
    def row_y(index):
     return first_row+54*index
    def changed(a,b):
     return sum(ImageChops.difference(a,b).convert("L").histogram()[10:])
    def expect_garment(label,index,row=None):
     # Establish references by direct row selection, independently of arrow handling.
     # Match both the filename and rendered mesh, allowing the GPU time to settle.
     start=time.monotonic()
     last=None
     while time.monotonic()-start<6:
      time.sleep(.1)
      frame=capture(h)
      title=frame.crop((285,36,460,63))
      mesh=frame.crop((333,122,843,684))
      if row is not None:
       r,_,b=frame.getpixel((220,row_y(row)))[:3]
       if b-r<15:continue
      if index in references:
       expected_title,expected_mesh=references[index]
       if changed(title,expected_title)>10 or changed(mesh,expected_mesh)>250:continue
      elif any(changed(title,t)<30 or changed(mesh,m)<1000 for t,m in references.values()):
       continue
      if last is None or changed(mesh,last)>100:
       last=mesh
       since=time.monotonic()
      elif time.monotonic()-since>.3 and time.monotonic()-start>.8:
       references.setdefault(index,(title,mesh))
       frame.save(evidence/("browser-keys-"+label+".png"))
       return
     frame.save(evidence/("browser-keys-"+label+"-failed.png"))
     raise AssertionError((label,"Wrong selected row, title or preview",index))
    def step(vk,label,index,row=None):
     key(vk)
     expect_garment(label,index,row)
    down,up=0x28,0x26
    # Category, folder, variant (1), shirt (0), second mesh (2).
    expect_garment("shirt",0,3)
    tap(115,row_y(4))
    expect_garment("second",2,4)
    tap(115,row_y(2))
    expect_garment("variant",1,2)
    tap(55,row_y(1))
    step(down,"hidden-anchor",0,2)
    step(down,"skip-folder",2,3)
    step(up,"skip-folder-back",0,2)
    tap(28,row_y(0))
    step(down,"all-folded",0)
    # Flat list, then visit 1 and 2. Recent must freeze [2,1,0] while
    # navigation records new visits. This order differs from project order.
    tap(108,51)
    tap(115,row_y(1))
    expect_garment("visit-variant",1,1)
    tap(115,row_y(2))
    expect_garment("visit-second",2,2)
    tap(130,first_row-45)
    expect_garment("recent",2,0)
    step(down,"recent-middle",1,1)
    step(down,"recent-last",0,2)
    step(down,"recent-wrap",2,0)
    step(up,"recent-reverse-wrap",0,2)
    step(up,"recent-reverse",1,1)
    assert all(f.read_bytes()==data for f,data in originals.items())
    print("Up and Down followed folded folders and frozen Recent order, matching row, filename and rendered garment.")
   elif "--ux-offline-save" in sys.argv or "--ux-locked-save" in sys.argv:
    original=project_file.read_bytes()
    command("Toggle draft autosave")
    locked_save="--ux-locked-save" in sys.argv
    recovery=test_root/"vClothTool"/"recovery"
    def wait_for_save_state(ready,description):
     deadline=time.monotonic()+10
     while not ready():
      if p.poll() is not None or time.monotonic()>=deadline:
       raise AssertionError((description,p.poll(),windows()))
      time.sleep(.05)
    if locked_save:
     import msvcrt
     assert project_file.parent==test_root
     # Hold the same sidecar as a second Studio writer. Closing releases the lock.
     with project_file.with_name(project_file.name+".lock").open("a+b") as lock:
      lock.seek(0)
      msvcrt.locking(lock.fileno(),msvcrt.LK_NBLCK,1)
      artwork_command("Save project")
      wait_for_save_state(lambda:any(recovery.glob("*/*.pending")),"No recovery copy while locked")
      assert project_file.read_bytes()==original and not list(test_root.glob("*.draft"))
    else:
     disconnected=test_root/"unplugged"
     drive.rename(disconnected)
     command("Save project")
     assert not drive.exists() and (disconnected/project_file.name).read_bytes()==original
     assert not list(disconnected.glob("*.draft"))
    pending=list(recovery.glob("*/*.pending"))
    assert len(pending)==1,(pending,windows())
    saved=json.loads(pending[0].read_bytes())
    assert saved["disable_draft_autosave"] and len(saved["items"])==2
    restart="--restart-offline" in sys.argv
    if restart:
     p.kill()
     p.wait(timeout=15)
    if not locked_save:disconnected.rename(drive)
    if restart:
     p=subprocess.Popen(launch,startupinfo=startup,env=env)
     h=waitfor(lambda t,k:t=="vClothTool")
     post(waitfor(lambda t,k:k=="#32770" and t=="Recover local edits?"),0x111,6)
     u.ShowWindow(h,4)
     time.sleep(2)
    assert project_file.read_bytes()==original
    artwork_command("Save project")
    wait_for_save_state(lambda:pending[0].exists()==restart and project_file.read_bytes()!=original,
                        "Retry did not update the manifest and settle recovery files")
    current=json.loads(project_file.read_bytes())
    assert current["disable_draft_autosave"] and len(current["items"])==2
    assert pending[0].exists()==restart,"Only the current process may retire its local copy"
    close_and_wait(p,h)
    print("Failed manual save preserved edits with autosave off, then recovered after", "lock release" if locked_save else "restart" if restart else "reconnection")
    sys.exit(0)
   elif "--ux-compare-marked" in sys.argv:
    from itertools import groupby
    manifest=project_file.read_bytes()
    command("Garment grid")
    command("Mark search results")
    command("Compare marked garments")
    def comparison(label):
     time.sleep(.65)
     return shot("compare-marked-"+label).convert("RGB")
    def header(frame):
     candidates=[]
     for y in range(38,112):
      spans=[]
      for colour,xs in groupby(range(265,866),lambda x:frame.getpixel((x,y))):
       run=list(xs)
       if colour in ((48,48,48),(65,65,65)) and 24<=len(run)<=105:
        spans.append((run[0]+run[-1])//2)
      if len(spans)>=7:
       candidates.append((y,spans))
     assert candidates,"Missing comparison controls"
     return candidates[0][0]+8,candidates[0][1]
    front=comparison("front")
    y,x=header(front)
    print("Comparison controls",x,y,flush=True)
    def changed(a,b,box):
     return sum(ImageChops.difference(a.crop(box),b.crop(box)).convert("L").histogram()[14:])
    tap(724,390)
    selected=comparison("selected")
    inspector=(910,90,1250,230)
    assert changed(front,selected,inspector)>45,"Selection did not update the inspector"
    assert changed(front,selected,(310,155,820,670))<100,"Selection disturbed the pair"
    left,right=(295,170,525,650),(600,170,820,650)
    for msg,pressed in [(512,0),(516,2),(517,0)]:
     post(h,msg,pressed,367|(240<<16))
     time.sleep(.08)
    context=comparison("menu")
    assert changed(selected,context,(370,250,562,540))>1000,"Tile menu did not open"
    key(0x1b)
    dismissed=comparison("dismissed")
    assert changed(selected,dismissed,left)<100 and changed(selected,dismissed,right)<100
    print("Comparison menu opened and dismissed without losing the pair",flush=True)
    tap(573,774)
    varied=comparison("left-alt")
    assert changed(selected,varied,left)>1000,"First garment texture did not change"
    assert changed(selected,varied,right)<100,"Other garment changed"
    assert changed(selected,varied,inspector)<45,"Texture step stole selection"
    tap(879,774)
    both=comparison("both-alt")
    assert changed(varied,both,right)>1000 and changed(varied,both,left)<100
    tap(573,774)
    tap(879,774)
    restored=comparison("wrapped")
    for box in (left,right):
     assert changed(selected,restored,box)<100,"Texture wrap did not restore the preview"
    print("Independent texture steps and wrap passed",flush=True)
    tap(x[1],y)
    side=comparison("side")
    panes=[(295,170,525,650),(580,170,820,650)]
    for pane in panes:
     assert changed(front,side,pane)>1000,"Side view did not update both garments"
    tap(x[2],y)
    back=comparison("back")
    for pane in panes:
     assert changed(side,back,pane)>1000,"Back view did not update both garments"
    tap(x[1],y)
    tap(x[3],y)
    body=comparison("character")
    for pane in panes:
     assert changed(side,body,pane)>1000,"Character missing from comparison"
    tap(x[4],y)
    four=comparison("four")
    for pane in panes:
     assert changed(body,four,pane)>1000
    tap(x[-2],y)
    last=comparison("last")
    assert changed(four,last,panes[1])>1000
    key(0x26)
    previous=comparison("previous")
    assert changed(last,previous,panes[1])>1000
    key(0x1b)
    closed=comparison("closed")
    assert changed(previous,closed,panes[0])>1000
    close_and_wait(p,h)
    assert project_file.read_bytes()==manifest
    print("Compared five garments, changed shared angle and body, paged four views and returned with Escape")
    sys.exit(0)
   elif shared_favourite:
    original=project_file.read_bytes()
    key(0x28) # Select the second garment, sharing the first garment's YDD.
    time.sleep(.4)
    command("Toggle favourite")
    workspace,=(test_root/"vClothTool"/"workspace").glob("*.json")
    favourite,=json.loads(workspace.read_bytes())["favourite_garments"]
    assert favourite["source_id"]==1,favourite
    def favourite_rows(label):
     frame=shot("shared-favourite-"+label).convert("RGB")
     # Capture the filename and source ID independently of the thumbnail.
     return [frame.crop((90,y,200,y+43)) for y in (260,314)]
    def populated(row):
     return sum(row.convert("L").histogram()[125:])>60
    both=favourite_rows("before")
    assert all(map(populated,both)),"Expected both garments before filtering"
    tap(65,182) # Favourites
    shown,empty=favourite_rows("filtered")
    assert populated(shown) and not populated(empty),"Expected exactly one favourite"
    assert not ImageChops.difference(shown,both[1]).getbbox(),"Wrong shared garment retained"
    tap(65,182)
    assert all(map(populated,favourite_rows("restored"))),"Clearing Favourites did not restore both garments"
    close_and_wait(p,h)
    assert project_file.read_bytes()==original
    print("Favourites kept only the second garment sharing a model and restored both when cleared")
    sys.exit(0)
   elif "--ux-wardrobe" in sys.argv:
    manifest=project_file.read_bytes()
    sidebar=(3,85,270,710)
    def browser(label):
     return shot("wardrobe-"+label).crop(sidebar).convert("RGB")
    def changed(a,b):
     return sum(ImageChops.difference(a,b).convert("L").histogram()[11:])
    initial=browser("list")
    command("Garment grid")
    grid=browser("grid")
    assert changed(initial,grid)>2500,"Grid did not replace the list"
    def tile_stamps():
     return {file.read_bytes()[:32]:file.stat().st_mtime_ns for file in (test_root/"vClothTool"/"tiles-v1").glob("*.tile")}
    before=tile_stamps()
    command("Garment catalogue")
    catalogue=browser("catalogue")
    assert changed(grid,catalogue)>500,"Catalogue did not show character tiles"
    if "--catalogue-cache" in sys.argv:
     stored=tile_stamps()
     added=stored.keys()-before.keys()
     assert len(added)==2,("Expected two new character tiles",len(added))
     for refresh in (False,True):
      close_and_wait(p,h)
      if refresh:
       rig=test_root/"vClothTool"/"cache"/"freemode"/"mp_f_freemode_01"
       heads=list(rig.glob("head_*.ydd"))
       assert heads
       for head in heads:
        old=head.stat()
        if "--keep-tile-time" in sys.argv:
         # Replace a sandbox copy with identical artwork and metadata.
         replacement=head.with_suffix(".replacement")
         replacement.write_bytes(head.read_bytes())
         os.utime(replacement,ns=(old.st_atime_ns,old.st_mtime_ns))
         replacement.replace(head)
         assert head.stat().st_mtime_ns==old.st_mtime_ns
        else:
         stamp=old.st_mtime_ns+2_000_000_000
         os.utime(head,ns=(stamp,stamp))
      p=subprocess.Popen(launch,startupinfo=startup,env=env)
      h=waitfor(lambda t,k:t=="vClothTool")
      u.ShowWindow(h,4)
      time.sleep(1.6)
      command("Garment catalogue")
      again=browser("refreshed" if refresh else "cached")
      assert changed(again,catalogue)<100,("Catalogue changed",changed(again,catalogue))
      current=tile_stamps()
      if refresh:
       assert len(current.keys()-stored.keys())==2,"Character change reused stale catalogue tiles"
      else:
       assert all(current.get(key)==stored[key] for key in added),"Unchanged tiles were rewritten"
     print("Both catalogue tiles persisted across restart and refreshed after the character changed")
    command("Toggle favourite")
    starred=browser("favourite")
    assert changed(starred,catalogue)>5,"Favourite was not marked"
    command("Garment list")
    assert changed(browser("returned"),grid)>2500
    assert project_file.read_bytes()==manifest
    print("Wardrobe list, grid, catalogue and favourite changes verified on screen")
   elif "--ux-alternate" in sys.argv:
    inputs=[test_root/name for name in ("shirt.ydd","second.ydd","broken.ydd")]
    originals=[path.read_bytes() for path in inputs]
    replacement=test_root/"replacement.ydd"
    replacement.write_bytes(pathlib.Path(os.environ["VCLOTH_RIG_SAMPLE"]).read_bytes())
    assert replacement.read_bytes() not in originals
    command("Validate project")
    tap(1195,52)
    shot("alternate-issues")
    tap(1180,325)
    shot("alternate-files")
    tap(1000,455)
    filename(waitfor(lambda t,k:k=="#32770" and t=="Replace alternate drawable"),replacement)
    time.sleep(1)
    def saved_models():
     command("Save project")
     item=json.loads(project_file.read_bytes())["items"][0]
     return [(test_root/name).read_bytes() for name in [item["model"],*item["alternates"]]]
    assert saved_models()==[originals[0],originals[1],replacement.read_bytes()]
    command("Undo project edit")
    assert saved_models()==originals
    assert [path.read_bytes() for path in inputs]==originals
    close_and_wait(p,h)
    print("Files replaced only alternate 2, undo restored all three models and sources stayed intact")
   elif "--ux-tools" in sys.argv:
    original=project_file.read_bytes()
    before=shot("tools-closed")
    tap(900,16)
    opened=shot("tools-open")
    strip=(300,38,635,72)
    def changed(a,b,box):
     delta=ImageChops.difference(a.crop(box),b.crop(box)).convert("L")
     return sum(delta.histogram()[25:])
    assert changed(before,opened,strip)>400
    tap(1025,55) # Project panel, after Optimise entire pack
    project=shot("tools-project")
    assert changed(opened,project,(905,125,1250,570))>1500
    assert changed(opened,project,strip)<60
    tap(960,94) # Garment
    garment=shot("tools-garment")
    assert changed(project,garment,(905,125,1250,570))>1500
    assert changed(opened,garment,strip)<60
    key(27)
    closed=shot("tools-dismissed")
    assert changed(before,closed,strip)<60
    close_and_wait(p,h)
    assert project_file.read_bytes()==original
    print("Tools stayed open across Project and Garment, Escape dismissed it")
   elif "--ux-optimize" in sys.argv or "--ux-row-actions" in sys.argv:
    row_actions="--ux-row-actions" in sys.argv
    def row_menu(y):
     for m,k in [(512,0),(516,2),(517,0)]:
      post(h,m,k,142|(y<<16))
      time.sleep(.08)
     shot(f"context-menu-{y}")
    def mark_second():
     row_menu(330)
     tap(205,387)
     marked=shot("second-marked").crop((16,327,32,343))
     assert sum(n for n,rgb in marked.convert("RGB").getcolors() if rgb==(69,100,137))>=50,"Missing second mark"
     return marked
    # Wait for the project before sending input. "Save project" typed during
    # startup can otherwise reach the library shortcuts instead of the palette.
    deadline=time.monotonic()+15
    while time.monotonic()<deadline:
     if capture(h).convert("RGB").getpixel((12,275))==(41,54,70):break
     time.sleep(.1)
    else:raise AssertionError("First garment was not selected")
    if "--mixed-ytd" in sys.argv:
     original=json.loads(project_file.read_bytes())["items"]
     sources={f:f.read_bytes() for f in test_root.glob("*.y?d")}
     prior=optimisation_outputs(project_file)
     tap(1030,50) # Textures
     tap(1054,668) # Optimise YTDs only, with two variations visible
     batch_review(True)
     output=await_optimisation(project_file,prior,report=False)
     def save_mixed():
      key(0x70)
      await_command_palette("Save project",single=False)
      for ch in "SAVE PROJECT":
       key(ord(ch))
       time.sleep(.055)
      key(0x0d)
      time.sleep(1.2)
      rows=json.loads(project_file.read_bytes())["items"]
      assert all(f.read_bytes()==raw for f,raw in sources.items())
      assert [r["model"] for r in rows]==[r["model"] for r in original]
      assert rows[1]["textures"]==original[1]["textures"]
      assert rows[0]["textures"][1:]==[small.name],rows[0]["textures"]
      return rows[0]["textures"][0]
     changed=test_root/save_mixed()
     assert changed.resolve(strict=True).is_relative_to(test_root)
     assert changed!=test_root/"shirt.ytd" and largest_map(changed)==512
     assert any(f.read_bytes()==changed.read_bytes() for f in output.rglob("*.ytd"))
     command("Undo project edit")
     assert save_mixed()==original[0]["textures"][0]
     close_and_wait(p,h)
     print("YTD-only Apply resized 1024 to 512, kept the 64 px link and original bytes, and restored both links on Undo")
     sys.exit(0)
    if "--batch-pages" in sys.argv:
     original_manifest=project_file.read_bytes()
     def batch_files():
      return [[(test_root/path).read_bytes() for path in row["textures"]]
              for row in json.loads(project_file.read_bytes())["items"]]
     original_links=batch_files()
     assert list(map(len,original_links))==[9,1]
     prior=optimisation_outputs(project_file)
     for accept in (False,True):
      artwork_command("Optimise YDD and YTD textures together")
      batch_review(accept,pages=True)
      if not accept:
       assert optimisation_outputs(project_file)==prior
       assert project_file.read_bytes()==original_manifest and batch_files()==original_links
       continue
      await_optimisation(project_file,prior,report=False)
      savefiles()
      updated=batch_files()
      assert len(updated[0])==9 and updated[1:]==original_links[1:]
      sizes=[(len(old),len(new)) for old,new in zip(original_links[0],updated[0])]
      assert all(new<old for old,new in sizes),(sizes,json.loads(project_file.read_bytes())["items"][0]["textures"])
      command("Undo project edit")
      savefiles()
      assert batch_files()==original_links
     close_and_wait(p,h)
     print("Batch review navigated both pages, cancelled and applied from page two, verified all nine dictionaries and Undo")
     sys.exit(0)
    original=[[(test_root/row["model"]).read_bytes(),(test_root/row["textures"][0]).read_bytes()]
              for row in json.loads(project_file.read_bytes())["items"]]
    tap(1030,50)  # Textures tab
    tap(1055,437)  # 512 px for the single-variation fixture
    shot("optimise-512")
    if row_actions:
     marked=mark_second()
    previous_outputs=optimisation_outputs(project_file)
    if not row_actions:
     tap(1054,584) # Optimise YTDs only
     batch_review(False)
     assert optimisation_outputs(project_file)==previous_outputs and savefiles()==original
    for accept in (False,True):
     if row_actions:
      row_menu(275)
      tap(216,590)  # Optimise textures on the unmarked first garment.
     else:tap(1054,496)  # Optimise garment
     batch_review(accept)
     if not accept:
      assert optimisation_outputs(project_file)==previous_outputs
      assert savefiles()==original
      continue
     output=await_optimisation(project_file,previous_outputs,report=False)
     after=savefiles()
     changes=[i for i in range(len(after)) if original[i]!=after[i]]
     assert changes==[0],("Unexpected optimized garment indices",changes)
     assert len(after[0][1])<len(original[0][1]) and original[1]==after[1]
     assert any(path.read_bytes()==after[0][1] for path in output.rglob("*.ytd"))
     if row_actions:
      current=shot("row-optimized").crop((16,327,32,343))
      assert not ImageChops.difference(marked,current).getbbox(),"Optimization changed the second mark"
     command("Undo project edit")
     assert original==savefiles()
    print("Texture preview cancel, apply to one garment, save and byte-exact undo passed")
    if row_actions:
     mark_second()  # Undo resets marks.
     row_menu(275)
     tap(218,516)  # Set subfolder
     shot("row-group")
     for ch in "ONLY":
      key(ord(ch))
      time.sleep(.08)
     key(13)
     time.sleep(.4)
     savefiles()
     rows=json.loads(project_file.read_bytes())["items"]
     assert [row.get("source_group","").lower() for row in rows]==["only",""]
     print("Right-click group changed only the first garment")
   elif "--ux-editor" in sys.argv:
    if {"--layer-roundtrip","--paint-cycles"}.intersection(sys.argv):
     manifest=project_file.read_bytes()
     source=(test_root/"shirt.ytd").read_bytes()
    tap(1047,85)
    panel=(935,162,1245,425)
    baseline=shot("textures").crop(panel)
    tap(985,336)  # Edit / Paint
    tap(985,388)  # Paint on model
    clean=shot("clean-editor").crop(panel)
    assert ImageChops.difference(baseline,clean).getbbox(),"Editor did not open"
    # Restore the same hover state before comparing every inspector pixel.
    post(h,0x200,0,1047|(85<<16))
    key(27)
    restored=shot("back").crop(panel)
    assert not ImageChops.difference(baseline,restored).getbbox(),"Clean Escape did not restore Textures"
    tap(985,336)
    tap(985,388)
    sample=(610,545,650,585)
    before=capture(h).crop(sample)
    tap(630,565)
    painted=capture(h).crop(sample)
    assert ImageChops.difference(before,painted).getbbox(),"Stroke did not reach the garment"
    key(27)
    edited=shot("stroke").crop(panel)
    assert ImageChops.difference(baseline,edited).getbbox(),"Escape lost painted layers"
    if "--layer-roundtrip" in sys.argv:
     archive=test_root/"brush.vclayers"
     def await_crop(reference,label):
      deadline=time.monotonic()+5
      while time.monotonic()<deadline:
       if capture(h).crop(sample).tobytes()==reference.tobytes():return
       time.sleep(.05)
      shot(label)
      raise AssertionError(label)
     def layer_dialog(save,path):
      tap(980 if save else 1090,625)
      dialog=waitfor(lambda t,k:k=="#32770" and t==("Save As" if save else "Open"))
      if path is None:post(dialog,0x10,0)
      else:filename(dialog,path)
      for _ in range(100):
       if not u.IsWindow(dialog):return
       time.sleep(.05)
      raise AssertionError(("layer dialog still open",windows()))
     layer_dialog(True,None)
     await_crop(painted,"cancel-save")
     layer_dialog(True,archive)
     for _ in range(100):
      if archive.exists():break
      time.sleep(.05)
     raw=archive.read_bytes()
     assert raw[:8]==b"VCLAYER\x01" and int.from_bytes(raw[48:52],"little")==1
     tap(970,575)
     await_crop(before,"undo-before-load")
     shot("undone")
     layer_dialog(False,archive)
     await_crop(painted,"reloaded")
     tap(970,575)
     await_crop(before,"undo-reload")
     broken=test_root/"truncated.vclayers"
     broken.write_bytes(raw[:-1])
     layer_dialog(False,broken)
     # A failed load must preserve the redo entry from undoing the import.
     tap(1075,575)
     await_crop(painted,"redo-after-truncation")
     tap(985,240)
     await_crop(before,"compare-original")
     tap(985,240)
     await_crop(painted,"compare-edits")
     tap(970,575)
     await_crop(before,"final-undo")
     assert broken.read_bytes()==raw[:-1]
     assert archive.read_bytes()==raw
     assert project_file.read_bytes()==manifest and (test_root/"shirt.ytd").read_bytes()==source
     print("Layer archive save cancellation, reload and undo passed")
    if "--paint-cycles" in sys.argv:
     cycles=int(sys.argv[sys.argv.index("--paint-cycles")+1])
     assert 1<=cycles<=500
     print("Paint PID",p.pid,flush=True)
     def stroke_visible(expected):
      deadline=time.monotonic()+5
      while time.monotonic()<deadline:
       reference=painted if expected else before
       if capture(h).crop(sample).tobytes()==reference.tobytes():return
       time.sleep(.05)
      raise AssertionError(("stroke visibility",expected,cycle))
     tap(980,388)  # Resume painting after Escape
     for cycle in range(1,cycles+1):
      tap(970,575)  # Undo layer
      stroke_visible(False)
      if cycle<cycles:
       tap(630,565)
       stroke_visible(True)
      print("Paint cycle",cycle,flush=True)
     assert project_file.read_bytes()==manifest
     assert (test_root/"shirt.ytd").read_bytes()==source
    print("Clean Escape returned to Textures. A stroke kept the editor open.")
   else:
    original=project_file.read_bytes()
    label="conflict" if "--ux-conflict" in sys.argv else "damaged" if "--ux-damaged" in sys.argv else "valid"
    tap(1200,24)
    before=shot(label+"-quick")
    key(27)
    time.sleep(.4)
    command("Validate project")
    tap(1200,24)
    after=shot(label+"-checked")
    assert ImageChops.difference(before,after).getbbox()
    assert project_file.read_bytes()==original
    print(label,"wizard before and after check captured, manifest unchanged")
   sys.exit(0)
  def silhouette(area):
   # Include dark fabric by measuring contrast against the viewport background.
   from PIL import Image,ImageChops
   background=Image.new(area.mode,area.size,area.getpixel((10,10)))
   return ImageChops.difference(area,background).convert("L").point(lambda x:255 if x>3 else 0).getbbox()
  def garment_bounds(screen=None):
   if screen is None:
    try:
     screen=capture(h)
    except RuntimeError as error:
     raise AssertionError(("Garment capture failed",h,p.poll(),windows())) from error
   # A proportional crop cuts off the straps and can sample fabric as background.
   viewport=viewport_panel(screen)
   if viewport is None:return screen,None
   area,_=viewport
   if "--broken-pin" in sys.argv:
    # Exclude the warning banner at the upper edge of the viewport.
    area=area.crop((0,58,area.width,area.height-58))
   return area,silhouette(area)
  attempts=0
  last_miss_start=spawn_start
  deadline=time.perf_counter()+16
  while time.perf_counter()<deadline:
   time.sleep(.025 if time.perf_counter()-launched<2 else .2)
   if startup_bounds:
    attempts+=1
    sample_start=time.perf_counter()
    screen=capture(h)
    captured=time.perf_counter()
    area,box=garment_bounds(screen)
   else:
    area,box=garment_bounds()
   if box and box[3]-box[1]>area.height//2:break
   if startup_bounds:last_miss_start=sample_start
  else:
   capture(h).save("target/project-mesh-timeout.png")
   raise AssertionError(("Project mesh did not appear",area.size,box))
  detected=time.perf_counter()
  print("Launch to first captured garment %.0f ms"%((detected-launched)*1000))
  if startup_bounds:
   # PrintWindow samples at an unknown point in the call. Use the start
   # of the last miss and end of the first hit, not the end of the miss.
   def since_spawn(t):return round((t-spawn_start)*1000,2)
   print("Startup sampling",json.dumps(dict(
    attempts=attempts,pre_spawn_ms=round((spawn_start-launched)*1000,2),
    window_observed_ms=since_spawn(window_observed),show_window_return_ms=since_spawn(window_shown),
    silhouette_interval_ms=[since_spawn(last_miss_start),since_spawn(captured)],
    final_capture_ms=round((captured-sample_start)*1000,2),
    final_analysis_ms=round((detected-captured)*1000,2))),flush=True)
  if "--compare-issues" in sys.argv:
   from PIL import ImageChops
   original=project_file.read_bytes()
   assert capture(h).size==(1260,820),"Use 100% DPI for the issue table test"
   def tap_issue(x,y):
    for msg,buttons in [(512,0),(513,1),(514,0)]:
     post(h,msg,buttons,x|(y<<16))
     time.sleep(.08)
    time.sleep(.6)
   time.sleep(1)
   # Open Issues, choose Duplicate and advance to page two.
   for point in [(1190,50),(1060,275),(998,345),(1060,275),(995,305)]:
    tap_issue(*point)
   def changes(a,b):
    return sum(ImageChops.difference(a,b).convert("L").histogram()[12:])
   # Record the unfiltered count and filter controls before comparing. Unlike
   # a fixed row screenshot these stay identical when the list scrolls.
   library_header=(5,70,273,139)
   full_library=capture(h)
   full_header=full_library.crop(library_header)
   def compare_at(y):
    before=capture(h)
    border=(145,180,223)
    repeated=before.getpixel((905,y))[:3]==border
    previous_title=before.crop((285,35,500,63))
    tap_issue(1195,y)
    deadline=time.monotonic()+6
    while time.monotonic()<deadline:
     screen=capture(h)
     # Both sides of a pair share the same active border. Wait for the
     # posted click to switch the title before sampling the other side.
     title_crop=screen.crop((285,35,500,63))
     if screen.getpixel((905,y))[:3]==border and (not repeated or changes(previous_title,title_crop)>10):
      return screen.crop((300,70,880,735)),title_crop
     time.sleep(.1)
    screen.save("target/compare-issue-timeout.png")
    raise AssertionError(("Compare did not switch title" if repeated else "Compare did not select issue",y))
   shirt,_=compare_at(360)
   hair,label=compare_at(386)
   source,source_label=compare_at(386)
   assert changes(shirt,hair)>1000,"Ped still shows the previous garment"
   assert changes(hair,source)<500 and changes(label,source_label)>10,"Original was not selected"
   # The hair pair has identical meshes. Its title must switch without
   # moving the inspected region, even after real wheel and drag input.
   def issue_view():
    return capture(h).crop((300,70,880,735))
   duplicate,duplicate_label=compare_at(386)
   assert changes(duplicate_label,label)<10 and changes(duplicate,hair)<500
   x,y=570,390
   pos=w.POINT(x,y)
   assert u.ClientToScreen(w.HWND(h),c.byref(pos))
   unmodified_input("zoom duplicate",True)
   post(h,0x200,0,x|(y<<16))
   time.sleep(.1)
   post(h,0x20a,120<<16,(pos.x&65535)|((pos.y&65535)<<16))
   deadline=time.monotonic()+5
   while time.monotonic()<deadline:
    time.sleep(.1)
    zoomed=issue_view()
    if changes(duplicate,zoomed)>1000:break
   else:
    capture(h).save("target/compare-zoom-failed.png")
    raise AssertionError("Wheel did not zoom the duplicate")
   post(h,0x204,2,x|(y<<16))
   for step in range(1,13):
    post(h,0x200,2,(x+4*step)|((y+2*step)<<16))
    time.sleep(.015)
   post(h,0x205,0,(x+48)|((y+24)<<16))
   time.sleep(.7)
   inspected=issue_view()
   assert changes(zoomed,inspected)>1000,"Right drag did not pan the duplicate"
   for side,expected in [("original",source_label),("duplicate",label)]:
    view,title_crop=compare_at(386)
    assert changes(expected,title_crop)<10,("Wrong garment title",side)
    assert changes(inspected,view)<500,("Lost zoom or pan",side,changes(inspected,view))
   next_shirt,_=compare_at(360)
   assert changes(shirt,next_shirt)<500,"Next issue inherited the previous pair's framing"
   print("Original and duplicate preserved zoom and pan, changed titles and reset framing on the next pair")
   def exit_pair(method):
    paired=capture(h)
    count=(221,76,268,99)
    marked=(8,716,269,785)
    assert changes(paired.crop(count),full_library.crop(count))>20,"Missing pair filter"
    if method=="button":
     tap_issue(136,122)
    else:
     key(0x1b)
    # Move off the filters before comparing their unhovered appearance.
    post(h,0x200,0,700|(510<<16))
    deadline=time.monotonic()+6
    while time.monotonic()<deadline:
     time.sleep(.1)
     restored=capture(h)
     if (changes(full_header,restored.crop(library_header))<10
         and changes(paired.crop(marked),restored.crop(marked))>300
         and restored.getpixel((905,360))[:3]!=(145,180,223)):
      break
    else:
     restored.save("target/compare-exit-"+method+"-failed.png")
     raise AssertionError(("Exit did not restore the full count, filters and unmarked library",method))
    # Navigation wraps. In a two-row filter two presses return to the start.
    titles=[restored.crop((285,35,500,63))]
    for _ in range(2):
     key(0x28)
     deadline=time.monotonic()+6
     while time.monotonic()<deadline:
      time.sleep(.1)
      current=capture(h)
      heading=current.crop((285,35,500,63))
      if all(changes(heading,previous)>10 for previous in titles):
       assert changes(full_header,current.crop(library_header))<10
       titles.append(heading)
       break
     else:raise AssertionError(("Navigation still limited to two compared garments",method))
   exit_pair("button")
   compare_at(360)
   if "--compare-camera" in sys.argv:
    assert not json.loads(original).get("camera")
    artwork_command("Save camera")
    time.sleep(.6)
   exit_pair("escape")
   if "--compare-camera" in sys.argv:
    assert project_file.read_bytes()==original
    artwork_command("Save project")
    deadline=time.monotonic()+8
    while time.monotonic()<deadline:
     time.sleep(.1)
     if json.loads(project_file.read_bytes()).get("camera"):break
    else:raise AssertionError("Camera was not saved during comparison")
    print("Saved a camera during comparison and restored the full browser with Escape")
    sys.exit(0)
   print("Exit comparison and Escape cleared both marks, restored all 31 garments and allowed navigation")
   if "--search-issue-step" in sys.argv:
    compare_at(386)
    compare_at(386)
    artwork_command("Find garment")
    time.sleep(.5)
    key(ord("H"))
    time.sleep(.4)
    before=capture(h)
    def counter(frame):
     return frame.crop((45,790,151,817))
    def title(frame):
     return frame.crop((285,35,500,63))
    unmodified_input("step issue during search",True)
    key(0x77)
    deadline=time.monotonic()+10
    while time.monotonic()<deadline:
     time.sleep(.15)
     after=capture(h)
     if changes(counter(before),counter(after))>5 and changes(title(before),title(after))>10:
      print("F8 advanced the filtered issue counter and garment during library search")
      break
    else:
     before.save("target/search-issue-before.png")
     after.save("target/search-issue-after.png")
     raise AssertionError("F8 did not advance the filtered issue during library search")
   assert project_file.read_bytes()==original
   print("Filtered page two changed the rendered garment and switched to the original")
   sys.exit(0)
  if "--tab-cycles" in sys.argv:
   def fabric():
    return capture(h).crop((400,215,850,710)).resize((90,99))
   # The first native frame may still be a 1x moving preview. Reopening
   # restores a settled 4x frame, so compare like for like across workers.
   deadline=time.monotonic()+5
   while time.monotonic()<deadline:
    if "--require-gpu" in sys.argv and not any(
      line.startswith(b"viewport ") and b"moving=false" in line and b" GPU " in line
      for line in trace.read_bytes().splitlines()):
     time.sleep(.02)
     continue
    initial_character=fabric()
    time.sleep(.3)
    if (sum(initial_character.convert("L").histogram()[65:])>500
        and initial_character.tobytes()==fabric().tobytes()):break
   else:raise AssertionError("No stable initial character for restart comparison")
   initial_character.save("target/tab-initial-character.png")
  if any(flag in sys.argv for flag in ("--resize-frame","--selection-burst","--side-view","--tab-cycles","--project-looks")):
   # Fabric hit tests and texture comparisons need the garment on its own.
   # A bundled character otherwise puts the centre probe between the legs.
   artwork_command("Preview garment only")
   time.sleep(.8)
   area,box=garment_bounds()
   assert box,"Garment-only view failed to load"
  if "--repack-uv" in sys.argv:
   from test_uv_repack import expanded
   from PIL import ImageChops
   files=[project_file,*(test_root/name for name in ("shirt.ydd","shirt.ytd","second.ydd","second.ytd"))]
   original={file:file.read_bytes() for file in files}
   destination=test_root/"uv-copy.vcloth"
   active=test_root/"vClothTool"/"last-project.txt"
   artwork_command("Repack UVs in a project copy")
   dialog=waitfor(lambda t,k:k=="#32770" and t=="Repack UVs in a new Legacy project")
   filename(dialog,destination)
   for _ in range(600):
    if destination.is_file() and active.is_file() and active.read_text(encoding="utf-8")==str(destination):break
    assert p.poll() is None,"Studio exited while repacking"
    time.sleep(.1)
   else:raise AssertionError(("Repacked project did not open",windows()))
   data=json.loads(destination.read_bytes())
   assert not data.get("link_assets",False)
   managed=test_root/"uv-copy.vcloth.assets"
   source=json.loads(original[project_file])
   for index,(before,after) in enumerate(zip(source["items"],data["items"],strict=True)):
    for src,dst in zip([before["model"],*before["textures"]],[after["model"],*after["textures"]],strict=True):
     saved=(test_root/dst).resolve(strict=True)
     assert saved.is_relative_to(managed.resolve()),saved
     assert (expanded(saved)!=expanded(test_root/src))==(index==0),(index,src,dst)
   assert all(file.read_bytes()==before for file,before in original.items())
   # Only the repacked item has a second variation. Cycle it and return to A.
   time.sleep(.6)
   initial,bounds=garment_bounds()
   assert bounds,"Copied garment did not render"
   for same in (False,True):
    key(0x20)
    stable=0
    for _ in range(100):
     time.sleep(.06)
     current,bounds=garment_bounds()
     delta=sum(ImageChops.difference(initial,current).convert("L").histogram()[10:])
     stable=stable+1 if bounds and (delta<500 if same else delta>1000) else 0
     if stable==4:break
    else:raise AssertionError(("Repacked variation failed to settle",same,delta))
   print("UV project copy opened with both remapped variations, unchanged second row and intact originals")
   close_and_wait(p,h)
   sys.exit(0)
  if "--project-looks" in sys.argv:
   import hashlib,zipfile
   from PIL import ImageChops
   original=project_file.read_bytes()
   library=test_root/"viewport.vcloth.outfits"
   def wait_look_frame(reference,same=True):
    stable=0
    initial=reference is None
    delta=None
    for _ in range(100):
     time.sleep(.06)
     screen=capture(h)
     current,bounds=garment_bounds(screen)
     # A tall silhouette can include the loading badge. Establish the first
     # reference only from consecutive fitted frames within the same deadline.
     if initial and resize_sample(screen) is None:
      stable=0
      reference=None
      continue
     if reference is None:
      reference=current
      continue
     delta=sum(ImageChops.difference(reference,current).convert("L").histogram()[10:])
     ready=bounds and (delta<500 if same else delta>1000)
     if initial and not ready:reference=current
     stable=stable+1 if ready and not any(k=="#32770" for _,_,k in windows()) else 0
     if stable>=4:return current
    screen.save("target/look-timeout.png")
    raise AssertionError(("Look did not settle",same,delta,windows()))
   def look_dialog(save,target):
    artwork_command("Save look in project" if save else "Open look or repair missing garments")
    title="Name this project outfit" if save else "Open a project outfit"
    filename(waitfor(lambda t,k:k=="#32770" and t==title),target)
   def look_manifest(path):
    with zipfile.ZipFile(path) as archive:
     assert archive.testzip() is None
     return json.loads(archive.read("outfit.json"))
   first_frame=wait_look_frame(None)
   look=library/"Uniform.voutfit"
   look_dialog(True,look)
   for _ in range(100):
    if look.is_file():break
    time.sleep(.06)
   assert look.is_file(),windows()
   saved=look.read_bytes()
   assert look_manifest(look)["active"]["index"]==0
   wait_look_frame(first_frame)
   key(0x28)
   second_frame=wait_look_frame(first_frame,False)
   look_dialog(False,look)
   wait_look_frame(first_frame)
   assert look.read_bytes()==saved
   key(0x28)
   wait_look_frame(second_frame)
   # Remove only the temporary copy of the first texture while row two is active.
   texture=test_root/"shirt.ytd"
   offline=texture.rename(test_root/"shirt.offline")
   try:
    for answer in (7,6):  # No preserves the preset, Yes replaces its missing row.
     look_dialog(False,look)
     dialog=waitfor(lambda t,k:k=="#32770" and t=="Uniform · 1 missing")
     post(dialog,0x111,answer)
     wait_look_frame(second_frame)
     if answer==7:assert look.read_bytes()==saved
    active=look_manifest(look)["active"]
    assert active["index"]==1 and active["texture"]["sha256"]==hashlib.sha256((test_root/"second.ytd").read_bytes()).hexdigest()
   finally:
    offline.rename(texture)
   key(0x26)
   wait_look_frame(first_frame)
   look_dialog(False,look)
   wait_look_frame(second_frame)
   repaired=look.read_bytes()
   renamed=library/"Renamed.voutfit"
   artwork_command("Rename saved look")
   filename(waitfor(lambda t,k:k=="#32770" and t=="Choose a look to rename"),look)
   filename(waitfor(lambda t,k:k=="#32770" and t=="Rename saved look"),renamed)
   for _ in range(100):
    if renamed.is_file() and not look.exists():break
    time.sleep(.06)
   assert renamed.read_bytes()==repaired and not look.exists()
   artwork_command("Undo project edit")
   for _ in range(100):
    if look.is_file() and not renamed.exists():break
    time.sleep(.06)
   assert look.read_bytes()==repaired and not renamed.exists()
   artwork_command("Delete saved look")
   filename(waitfor(lambda t,k:k=="#32770" and t=="Choose a look to delete"),look)
   post(waitfor(lambda t,k:k=="#32770" and t=="Delete saved look?"),0x111,7)
   time.sleep(.3)
   assert look.read_bytes()==repaired
   artwork_command("Delete saved look")
   filename(waitfor(lambda t,k:k=="#32770" and t=="Choose a look to delete"),look)
   post(waitfor(lambda t,k:k=="#32770" and t=="Delete saved look?"),0x111,6)
   for _ in range(100):
    if not look.exists():break
    time.sleep(.06)
   assert not look.exists()
   artwork_command("Undo project edit")
   for _ in range(100):
    if look.is_file():break
    time.sleep(.06)
   assert look.read_bytes()==repaired
   assert project_file.read_bytes()==original
   print("Named look saved, reopened, repaired, renamed and deleted with undo")
   close_and_wait(p,h)
   sys.exit(0)
  if "--gif-edit" in sys.argv:
   from PIL import Image
   def export_rotation(name):
    artwork_command("Export turntable GIF")
    dialog=waitfor(lambda t,k:k=="#32770" and t=="Save As")
    output=test_root/name
    filename(dialog,output)
    for _ in range(100):
     if not u.IsWindow(dialog):break
     time.sleep(.03)
    assert not u.IsWindow(dialog)
    return output
   def is_gold(frame):
    r,g,b=frame.convert("RGBA").resize((1,1)).getpixel((0,0))[:3]
    return r>g+6
   assert is_gold(area)
   cancelled=export_rotation("cancelled.gif")
   time.sleep(.4)
   panel=capture(h)
   panel.crop((0,panel.height-54,panel.width,panel.height)).save("target/turntable-progress.png")
   key(0x1b)
   time.sleep(.7)
   assert not cancelled.exists()
   clicked=export_rotation("cancel-button.gif")
   for _ in range(40):
    time.sleep(.05)
    panel=capture(h)
    if panel.getpixel((349,panel.height-39))[:3]==panel.getpixel((20,panel.height-39))[:3]:break
   else:raise AssertionError("Cancel GIF did not appear in the status bar")
   point=374|((panel.height-24)<<16)
   post(h,0x200,0,point)
   post(h,0x201,1,point)
   post(h,0x202,0,point)
   time.sleep(.7)
   assert not clicked.exists()
   output=export_rotation("rotation.gif")
   key(0x28)
   for _ in range(60):
    frame,bounds=garment_bounds()
    if bounds and not is_gold(frame):break
    time.sleep(.05)
   else:raise AssertionError("Could not change garment during GIF render")
   assert not output.exists(),"Selection only appeared after export"
   for _ in range(600):
    if output.exists():break
    assert p.poll() is None
    time.sleep(.1)
   assert not cancelled.exists() and not clicked.exists()
   with Image.open(output) as gif:
    assert gif.size==(512,512) and gif.n_frames==60 and gif.info["loop"]==0
    for index in range(60):
     gif.seek(index)
     assert gif.info["duration"]==50 and is_gold(gif),index
   assert not is_gold(garment_bounds()[0]),"Export completion restored the original selection"
   print("GIF cancelled and retried. All 60 frames kept the original garment while selection changed.")
   sys.exit(0)
  if "--png-edit" in sys.argv:
   from PIL import Image
   def shirt(frame):
    r,g,b=frame.resize((1,1)).getpixel((0,0))[:3]
    return r>g+6
   assert shirt(area)
   artwork_command("Save preview PNG")
   pending=waitfor(lambda t,k:k=="#32770" and t=="Save As")
   post(h,0x10,0)
   time.sleep(.4)
   assert p.poll() is None and u.IsWindow(pending),"Close interrupted the export"
   post(pending,0x111,2)
   for _ in range(60):
    if not u.IsWindow(pending):break
    time.sleep(.1)
   assert not u.IsWindow(pending)
   time.sleep(.4)
   for sheet in (False,True):
    if sheet:
     artwork_command("Toggle 4K PNG")
     time.sleep(.45)
    artwork_command("Save four views PNG" if sheet else "Save preview PNG")
    dialog=waitfor(lambda t,k:k=="#32770" and t=="Save As")
    key(0x26 if sheet else 0x28)
    for _ in range(60):
     time.sleep(.08)
     if shirt(garment_bounds()[0])==sheet:break
    else:raise AssertionError("Garment selection blocked during PNG save")
    name="four-views.png" if sheet else "preview.png"
    output=test_root/name
    filename(dialog,output)
    for _ in range(200):
     if output.exists():break
     time.sleep(.1)
    with Image.open(output) as png:
     assert png.size==((3840,2160) if sheet else (1600,1600)),png.size
     assert png.mode=="RGBA" and png.getpixel((0,0))[3]==0
     for tile in range(4 if sheet else 1):
      x,y=(tile%2)*1920,(tile//2)*1080
      frame=png.crop((x,y,x+1920,y+1080)) if sheet else png
      assert frame.getbbox() and shirt(frame)!=sheet,(name,tile)
    time.sleep(.5)
   print("PNG and 4K four-view exports retained the original garment during selection changes")
   sys.exit(0)
  if "--sparse-preview" in sys.argv:
   from PIL import ImageChops
   def changed_pixels(reference):
    return sum(ImageChops.difference(reference,garment_bounds()[0]).convert("L").histogram()[10:])
   time.sleep(.5)
   initial=garment_bounds()[0]
   for arrow,same in [(0x28,True),(0x28,False),(0x26,True),(0x26,True)]:
    key(arrow)
    time.sleep(.55)
    pixels=changed_pixels(initial)
    assert (pixels<500 if same else pixels>1000),(arrow,same,pixels)
   print("Sparse initial and reselected frames match B and differ from A")
   sys.exit(0)
  if "--broken-pin" not in sys.argv:
   assert box[1]>0 and box[3]<area.height and abs(box[1]+box[3]-area.height)<area.height*.12,(area.size,box)
  if "--reopen-index" in sys.argv:
   import hashlib,statistics
   assert project_probes and len(initial_manifest)>=1024*1024
   close_and_wait(p,h)
   index,=test_root.rglob("project-index-v1/*.idx")
   index_bytes=index.read_bytes()
   assert index_bytes[:32]==hashlib.sha256(initial_manifest).digest() and len(index_bytes)==32+count*4
   stamp=index.stat().st_mtime_ns
   timings=[]
   for _ in range(3):
    started=time.perf_counter()
    p=subprocess.Popen(launch,startupinfo=startup,env=env)
    h=waitfor(lambda t,k:t=="vClothTool")
    u.ShowWindow(h,4)
    while time.perf_counter()-started<12:
     area,box=garment_bounds()
     if box and box[3]-box[1]>area.height//2:break
     time.sleep(.02)
    else:raise AssertionError("The indexed project did not reopen")
    timings.append(round((time.perf_counter()-started)*1000,1))
    close_and_wait(p,h)
    assert project_file.read_bytes()==initial_manifest
    assert index.read_bytes()==index_bytes and index.stat().st_mtime_ns==stamp,"Index rebuilt on reopen"
   print("Indexed project",count,"rows, relaunch to visible garment ms",timings,"median",statistics.median(timings),flush=True)
   sys.exit(0)
  if "--startup-only" in sys.argv:
   close_and_wait(p,h)
   sys.exit(0)
  if "--repair-overrides" in sys.argv:
   for command,expected in [("Repair texture overrides",{"normal":512}),
                            ("Undo project edit",{"normal":512,"missing_map":1024})]:
    artwork_command(command)
    time.sleep(.8)
    artwork_command("Save project")
    for _ in range(50):
     time.sleep(.1)
     saved=json.loads(project_file.read_bytes())
     limits=saved["items"][0].get("build_embedded_limits",{})
     if limits==expected:break
    else:raise AssertionError((command,limits,expected))
   print("Repair and Undo preserved the matching normal map and restored the missing override")
   sys.exit(0)
  if "--dxt-imports" in sys.argv:
   for command,expected in [("Toggle Auto DXT on import",True),("Undo project edit",False)]:
    artwork_command(command)
    time.sleep(.5)
    artwork_command("Save project")
    for _ in range(40):
     time.sleep(.1)
     saved=json.loads(project_file.read_bytes())
     if saved.get("auto_compress_imports",False)==expected:break
    else:raise AssertionError(("Import preference not saved",command))
    assert not any(i.get("auto_compress") for i in saved["items"])
   print("Auto DXT import default saved and undone without changing existing garments")
   sys.exit(0)
  capture(h).save("target/project-viewport.png")
  if "--equip-effects" in sys.argv:
   artwork_command("Edit put on effect")
   time.sleep(.7)
   capture(h).save("target/equip-effects.png")
   for n,value in enumerate(["TEST","1","2","3"]):
    if n:key(9)
    key(0x2e)
    for ch in value:key(ord(ch))
   key(13)
   time.sleep(.6)
   artwork_command("Save project")
   time.sleep(.8)
   row=json.loads(project_file.read_bytes())["items"][0]
   pair=row["equip_effects"]
   assert pair["take_off"] is None and pair["put_on"]["name"].lower()=="test",pair
   assert [pair["put_on"][k] for k in ("intensity","duration","delay")]==[1,2,3],pair
   artwork_command("Edit take off effect")
   time.sleep(.6)
   key(0x1b)
   time.sleep(.4)
   artwork_command("Save project")
   time.sleep(.7)
   assert json.loads(project_file.read_bytes())["items"][0]["equip_effects"]==pair
   print("Desktop put-on fields, tab navigation, save and take-off cancel passed")
   close_and_wait(p,h)
   sys.exit(0)
  if "--project-issue" in sys.argv:
   # The makeup error must stay in the report without flagging garment zero.
   artwork_command("Save validation report")
   report=test_root/"validation.json"
   filename(waitfor(lambda t,k:k=="#32770"),report)
   until=time.monotonic()+8
   while not report.is_file():
    assert p.poll() is None and time.monotonic()<until
    time.sleep(.02)
   findings=json.loads(report.read_bytes())["findings"]
   assert any(i.get("project_level") and i["fatal"] and "Missing diffuse" in i["detail"] for i in findings),findings
   assert any(i["item"]==1 and "project_level" not in i for i in findings),findings
   assert not any(i["item"]==0 and not i.get("project_level") for i in findings),findings
   post(h,0x10,0)
   assert p.wait(timeout=10)==0 and project_file.read_bytes()==original
   print("Palette report separated the makeup error from garment findings")
   sys.exit(0)
  if "--draft-tabs" in sys.argv:
   # Hold a real native dialog across the first autosave tick. A busy
   # placeholder has no tabs, so the tick must wait for the editor to return.
   sibling=test_root/"sibling.vcloth"
   sibling.write_bytes(initial_manifest)
   projects=[project_file,sibling]
   drafts=[pathlib.Path(str(path)+".draft") for path in projects]
   artwork_command("Toggle Auto DXT on import")
   time.sleep(.5)
   artwork_command("Open project")
   filename(waitfor(lambda t,k:k=="#32770"),sibling)
   time.sleep(1.2)
   artwork_command("Toggle Auto DXT on import")
   time.sleep(.5)
   artwork_command("Open project")
   dialog=waitfor(lambda t,k:k=="#32770")
   assert time.perf_counter()-launched<40 and not any(path.exists() for path in drafts)
   while time.perf_counter()-launched<48:
    assert p.poll() is None and u.IsWindow(dialog)
    time.sleep(.25)
   assert not any(path.exists() for path in drafts)
   post(dialog,0x10,0)
   start=time.perf_counter()
   while time.perf_counter()-start<12:
    if all(path.is_file() for path in drafts):break
    assert p.poll() is None
    time.sleep(.05)
   else:raise AssertionError(("Missed autosave after native dialog", [path.exists() for path in drafts]))
   print("Both drafts published after dialog in seconds",round(time.perf_counter()-start,3))
   for path in drafts:
    draft=json.loads(path.read_bytes())
    assert draft["auto_compress_imports"] and len(draft["items"])==count
   assert all(path.read_bytes()==initial_manifest for path in projects)
   post(h,0x10,0)
   prompt=waitfor(lambda t,k:t=="Save project changes?" and k=="#32770")
   post(prompt,0x111,7)
   assert p.wait(timeout=20)==0 and not any(path.exists() for path in drafts)
   assert all(path.read_bytes()==initial_manifest for path in projects)
   print("Two-tab recovery drafts verified, discarded and original projects unchanged")
   sys.exit(0)
  if "--tab-cycles" in sys.argv:
   cycles=int(sys.argv[sys.argv.index("--tab-cycles")+1])
   assert "--distinct-models" in sys.argv and 1<=cycles<=200
   assert capture(h).size==(1260,820)
   sibling=test_root/"other.vcloth"
   manifest=json.loads(initial_manifest)
   manifest["items"].reverse()
   sibling.write_text(json.dumps(manifest))
   originals={f:f.read_bytes() for f in test_root.iterdir() if f.suffix in (".vcloth",".ydd",".ytd")}
   print("Tabs PID",p.pid,flush=True)
   # Sample the actual rendered garment, excluding tab labels and adornments.
   from PIL import ImageChops
   def settled(frame):
    deadline=time.monotonic()+.30
    while time.monotonic()<deadline:
     time.sleep(.05)
     if frame.tobytes()!=fabric().tobytes():return False
    return True
   sole=fabric()
   assert settled(sole),"Initial mesh still changing"
   def expect_model(label,expected=None):
    start=time.perf_counter()
    while time.perf_counter()-start<5:
     frame=fabric()
     if expected is not None:
      # Resizing the GPUI surface can vary antialiased edges by a few
      # RGB levels. Require stable pixels and a large gap between models.
      delta=ImageChops.difference(expected,frame)
      if max(hi for _,hi in delta.getextrema())<=12:
       elapsed=time.perf_counter()-start
       if settled(frame):
        if delta.getbbox():print("Tab RGB variation",cycle,label,delta.getextrema(),flush=True)
        break
     elif sum(frame.convert("L").histogram()[65:])>500 and frame.tobytes()!=sole.tobytes():
      elapsed=time.perf_counter()-start
      if settled(frame):break
     time.sleep(.01)
    else:
     capture(h).save("target/tab-failed.png")
     delta=ImageChops.difference(expected or sole,frame)
     print(delta.getextrema(),sum(v>0 for v in delta.tobytes()),sum(v>10 for v in delta.tobytes()))
     raise AssertionError((cycle,label,windows()))
    if cycle==1:frame.save("target/tab-"+label+".png")
    print("Tab frame",cycle,label,round(1000*elapsed,2),flush=True)
    return frame
   def click_tab(x):
    for m,k in [(512,0),(513,1),(514,0)]:post(h,m,k,x|(50<<16))
   first=second=None
   for cycle in range(1,cycles+1):
    original_title=capture(h).crop((163,7,235,26))
    artwork_command("Open project")
    filename(waitfor(lambda t,k:k=="#32770"),sibling)
    started=time.perf_counter()
    # Wait until the new tab is actually active before addressing a command
    # to it. The original editor accepts keystrokes while the sibling loads.
    while time.perf_counter()-started<6:
     frame=capture(h)
     if (ImageChops.difference(original_title,frame.crop((163,7,235,26))).getbbox()
         and frame.getpixel((141,42))!=frame.getpixel((43,42))):
      print("Saved project to active tab ms",round((time.perf_counter()-started)*1000,1),flush=True)
      break
     time.sleep(.01)
    else:
     capture(h).save("target/tab-open-timeout.png")
     raise AssertionError("Second project did not become active")
    artwork_command("Preview garment only")
    time.sleep(.8)
    seen=expect_model("reopen",second)
    if second is None:second=seen
    click_tab(50)
    seen=expect_model("first",first)
    if first is None:first=seen
    assert sum(v>35 for v in ImageChops.difference(first,second).convert("L").tobytes())>1000
    click_tab(135)
    expect_model("second",second)
    if "--tab-settle" in sys.argv and cycle==cycles:
     def accepted():
      return [line for line in trace.read_bytes().splitlines() if line.startswith(b"viewport ")]
     def wait_frame(count,mode):
      deadline=time.monotonic()+2
      while time.monotonic()<deadline:
       frames=accepted()[count:]
       if any(mode in line for line in frames):return
       time.sleep(.005)
      raise AssertionError((mode,frames))
     start=len(accepted())
     post(h,0x201,1,610|(425<<16))
     post(h,0x200,1,670|(425<<16))
     post(h,0x202,0,670|(425<<16))
     wait_frame(start,b"moving=true")
     click_tab(50)
     expect_model("away",first)
     assert not any(b"moving=false" in line for line in accepted()[start:]),"Missed timer window"
     resume=len(accepted())
     click_tab(135)
     wait_frame(resume,b"moving=false")
     if "--require-gpu" in sys.argv:
      assert any(b"moving=false" in line and b"GPU" in line and "4×".encode() in line for line in accepted()[resume:])
     deadline=time.monotonic()+2
     while time.monotonic()<deadline:
      rotated=fabric()
      if (sum(v>35 for v in ImageChops.difference(rotated,second).convert("L").tobytes())>500
          and sum(v>35 for v in ImageChops.difference(rotated,first).convert("L").tobytes())>500
          and sum(rotated.convert("L").histogram()[65:])>500
          and settled(rotated)):break
     else:raise AssertionError("Rotated garment did not settle")
     print("Full frame after returning to interrupted orbit")
    click_tab(1198)
    expect_model("close",sole)
    print("Tab cycle",cycle,flush=True)
   if "--tab-retire" in sys.argv:
    def gpu_pid():
     return int(subprocess.check_output(["powershell.exe","-NoProfile","-Command",
      f'''Get-CimInstance Win32_Process -Filter 'ParentProcessId = {p.pid}' |
      Where-Object CommandLine -Match '--render-worker$' | Select-Object -ExpandProperty ProcessId'''],
      startupinfo=startup,timeout=20))
    # Keep a handle to this specific worker so PID reuse cannot mask a failure.
    worker=gpu_pid()
    kernel=c.windll.kernel32
    kernel.OpenProcess.restype=w.HANDLE
    handle=kernel.OpenProcess(0x100000,False,worker)
    assert handle
    try:
     artwork_command("Close project tab")
     assert kernel.WaitForSingleObject(w.HANDLE(handle),12000)==0,"Idle GPU worker stayed alive"
    finally:
     kernel.CloseHandle(w.HANDLE(handle))
    # Cancel after warmup. A second Open must not inherit a leaked worker.
    artwork_command("Open project")
    picker=waitfor(lambda t,k:k=="#32770")
    pending=gpu_pid()
    handle=kernel.OpenProcess(0x100000,False,pending)
    assert handle
    try:
     # Keep the picker open beyond the ordinary five-second idle deadline.
     assert kernel.WaitForSingleObject(w.HANDLE(handle),5500)==258,"GPU worker retired while choosing a project"
     post(picker,0x111,2)
     assert kernel.WaitForSingleObject(w.HANDLE(handle),12000)==0,"Cancelled Open kept GPU worker"
    finally:
     kernel.CloseHandle(w.HANDLE(handle))
    assert not u.IsWindow(picker)
    print("Cancelling Open released the prewarmed worker")
    artwork_command("Open project")
    picker=waitfor(lambda t,k:k=="#32770")
    warm=gpu_pid()
    filename(picker,project_file)
    expect_model("restart",initial_character)
    assert gpu_pid()==warm
    print("Last tab released GPU worker and reopened the same garment")
   close_and_wait(p,h)
   assert all(path.read_bytes()==raw for path,raw in originals.items())
   sys.exit(0)
  if "--close-tabs" in sys.argv:
   first=initial_manifest
   sibling=test_root/"other.vcloth"
   sibling.write_bytes(first)
   artwork_command("Toggle draft autosave")
   time.sleep(.5)
   artwork_command("Open project")
   filename(waitfor(lambda t,k:k=="#32770"),sibling)
   time.sleep(1.2)
   artwork_command("Toggle draft autosave")
   time.sleep(.5)
   def close_tab():
    for m,k in [(512,0),(513,1),(514,0)]:
     post(h,m,k,1198|(86<<16))
     time.sleep(.08)
    return waitfor(lambda t,k:t=="Save project changes?" and k=="#32770")
   def queued_close(d,choice):
    post(h,0x10,0)
    result=c.c_size_t()
    assert u.SendMessageTimeoutW(w.HWND(h),0,0,0,2,500,c.byref(result))
    assert u.IsWindow(d)
    post(d,0x111,choice)
    for _ in range(80):
     if not u.IsWindow(d):return
     time.sleep(.05)
    raise AssertionError("First close prompt stayed open")
   capture(h).save("target/both-dirty.png")
   queued_close(close_tab(),2)
   time.sleep(.5)
   assert p.poll() is None and not any(t=="Save project changes?" for _,t,_ in windows())
   assert sibling.read_bytes()==first==project_file.read_bytes()
   queued_close(close_tab(),6)
   d=waitfor(lambda t,k:t=="Save project changes?" and k=="#32770")
   assert json.loads(sibling.read_bytes())["disable_draft_autosave"]
   assert project_file.read_bytes()==first
   post(d,0x111,7)
   assert p.wait(timeout=15)==0 and project_file.read_bytes()==first
   print("Queued close cancelled, then second tab saved and first discarded")
   sys.exit(0)
  if project_probes.intersection({"--close-clean","--close-save","--full-check"}):
   original=initial_manifest
   assets=initial_assets
   def probe(timeout):
    begin=time.perf_counter()
    result=c.c_size_t()
    ok=u.SendMessageTimeoutW(w.HWND(h),0,0,0,2,timeout,c.byref(result))
    return bool(ok),round((time.perf_counter()-begin)*1000,2)
   if "--full-check" in sys.argv:
    import math,statistics,threading
    assert capture(h).size==(1260,820),"Use 100% DPI"
    def tap_tab(x):
     for msg,buttons in [(512,0),(513,1),(514,0)]:
      post(h,msg,buttons,x|(50<<16))
      time.sleep(.04)
    tap_tab(1190)
    wait_for_check_results(h,60)
    if "--validation-idle" in sys.argv:
     assert "--real-library" in sys.argv
     print("Keeping project open for 31 s before validation",flush=True)
     time.sleep(31)
    print("Validation fixture",count,"real garments" if "--real-library" in sys.argv else "rows × 28 variations, 64 shared model paths",flush=True)
    repeats=int(sys.argv[sys.argv.index("--validation-repeats")+1]) if "--validation-repeats" in sys.argv else (3 if count<10000 else 2)
    assert 1<=repeats<=100
    timings=[]
    for _ in range(repeats):
     tap_tab(949) # Leave Issues so that stale results cannot satisfy the wait.
     time.sleep(.2)
     assert not check_badges_visible(h), "Previous health badges still visible"
     key(0x70)
     time.sleep(.35)
     for ch in "VALIDATE PROJECT":
      key(ord(ch))
      time.sleep(.055)
     time.sleep(.2)
     done=threading.Event()
     samples=[]
     def sample_check():
      while not done.is_set():
       samples.append(probe(1000))
       done.wait(.003)
     observer=threading.Thread(target=sample_check)
     observer.start()
     try:
      start=time.perf_counter()
      key(13)
      wait_for_check_results(h)
      elapsed=1000*(time.perf_counter()-start)
     finally:
      done.set()
      observer.join()
     assert samples and all(ok for ok,_ in samples) and p.poll() is None, samples
     times=sorted(ms for _,ms in samples)
     timings.append(elapsed)
     print("Validate project Enter to results ms",round(elapsed,1),
           "WM_NULL n / median / p95 / max ms",len(times),round(statistics.median(times),2),
           times[math.ceil(.95*len(times))-1],max(times),flush=True)
    if "--validation-edit" in sys.argv or "--validation-auto" in sys.argv:
     # Operate only on the temporary copy, never on the fixture library.
     changed=test_root/json.loads(original)["items"][-1]["model"]
     expected=pathlib.Path(sandbox.name).resolve()
     if "--validation-folders" in sys.argv:
      expected=expected/f"collection-{(count-1)%validation_folders:03}"
      assert len({asset.parent for asset in assets})==validation_folders
     assert changed.resolve().parent==expected
     assert changed in assets and not changed.is_symlink() and changed.stat().st_nlink==1
     raw=changed.read_bytes()
     stamp=changed.stat()
     assert raw.startswith(b"RSC7")
     try:
      changed.write_bytes(b"BAD!"+raw[4:])
      os.utime(changed,ns=(stamp.st_atime_ns,stamp.st_mtime_ns))
      if "--validation-auto" not in sys.argv:
       tap_tab(949)
       artwork_command("Validate project")
      deadline=time.monotonic()+10
      while time.monotonic()<deadline:
       frame=capture(h)
       badge=frame.crop((frame.width-350,97,frame.width,130))
       if any(rgb==(59,28,34) and n>400 for n,rgb in badge.getcolors(badge.width*badge.height)):break
       time.sleep(.05)
      else:raise AssertionError("Missing blocker after same-length external model edit")
     finally:
      changed.write_bytes(raw)
      os.utime(changed,ns=(stamp.st_atime_ns,stamp.st_mtime_ns))
     if "--validation-auto" not in sys.argv:
      tap_tab(949)
      artwork_command("Validate project")
     wait_for_check_results(h)
     print("Same-size model edit with restored timestamp blocked the pack. Repair cleared the blocker.",flush=True)
    print("Validation ms median / p95 / max",*(round(t,1) for t in (statistics.median(timings),sorted(timings)[math.ceil(.95*repeats)-1],max(timings))),flush=True)
    if "--capture-health" in sys.argv:
     frame=capture(h)
     frame.crop((frame.width-370,34,frame.width,250)).save("target/pack-health.png")
    close_and_wait(p,h)
    assert project_file.read_bytes()==original and all(fingerprint(f)==b for f,b in assets.items())
    if "--check-incremental" in sys.argv:
     assert {"--trace-validation","--validation-auto","--real-library"}.issubset(sys.argv)
     counts={row[1]:int(row[2]) for line in trace.read_text(errors="replace").splitlines()
             if (row:=line.split()) and row[0]=="profile"}
     textures=sum(len(row["textures"]) for row in json.loads(original)["items"])
     # One cold scan, one deliberately damaged YDD and its repair.
     # Requires local watchable assets and uninterrupted monitoring.
     assert counts["watch.finish"]>=repeats+3,counts
     if "--check-reuse" in sys.argv:
      # Damage and repair must both miss even if the timestamp was restored.
      assert counts.get("watch.project_hit",0)==repeats,counts
      print("Verified unchanged project results",repeats,flush=True)
     assert counts["ydd"]==count+2 and counts["ytd"]==textures,counts
     assert counts["open.stat"]==count+textures+2,counts
     print("Verified incremental opens",counts["open.stat"],flush=True)
    if "--restart-check" in sys.argv:
     assert {"--trace-validation","--real-library"}.issubset(sys.argv)
     summary=test_root/"vClothTool"/"asset-summaries.bin"
     assert 32<summary.stat().st_size<=8*1024*1024+32
     print("Saved summary bytes",summary.stat().st_size,flush=True)
     def scan_trace(log):
      stats={r[1]:(int(r[2]),float(r[3])) for line in log.read_text(errors="replace").splitlines()
             if (r:=line.split()) and r[0]=="profile"}
      return stats.get("summary.hit",(0,0))[0],stats["prepare.wall"][1],stats["open.stat"][0]
     print("Initial scan hits, preparation ms, opens",scan_trace(trace),flush=True)
     changed=test_root/json.loads(original)["items"][1]["model"]
     expected=pathlib.Path(sandbox.name).resolve()
     if "--validation-folders" in sys.argv:
      expected=expected/"collection-001"
      assert len({asset.parent for asset in assets})==validation_folders
     assert changed.resolve().parent==expected and changed.stat().st_nlink==1
     raw=changed.read_bytes()
     stamp=changed.stat()
     for mode in ("cached","verify","modified","corrupt","recovered"):
      if mode=="corrupt":
       data=bytearray(summary.read_bytes())
       data[-1]^=1
       summary.write_bytes(data)
      if mode=="modified":
       changed.write_bytes(b"BAD!"+raw[4:])
       os.utime(changed,ns=(stamp.st_atime_ns,stamp.st_mtime_ns))
      log=trace.with_suffix("."+mode+".log")
      started=time.perf_counter()
      with log.open("xb") as stream:
       p=subprocess.Popen(launch,startupinfo=startup,env=env,stderr=stream)
      h=waitfor(lambda t,k:t=="vClothTool")
      u.ShowWindow(h,4)
      time.sleep(.55)
      tap_tab(1190)
      if mode=="modified":
       deadline=time.monotonic()+20
       while time.monotonic()<deadline:
        badge=capture(h).crop((910,97,1260,130))
        if any(rgb==(59,28,34) and n>400 for n,rgb in badge.getcolors(badge.width*badge.height)):break
        time.sleep(.04)
       else:raise AssertionError("Cached launch missed a changed model")
      else:wait_for_check_results(h,30)
      elapsed=round((time.perf_counter()-started)*1000)
      if mode=="verify":
       tap_tab(949)
       time.sleep(.25)
       artwork_command("Verify project from disk")
       wait_for_check_results(h,30)
      close_and_wait(p,h)
      if mode=="modified":
       changed.write_bytes(raw)
       os.utime(changed,ns=(stamp.st_atime_ns,stamp.st_mtime_ns))
      hits,wall,opens=scan_trace(log)
      print(mode,"launch to badge ms",elapsed,"summary hits",hits,"preparation ms",wall,"opens",opens,flush=True)
      assert opens>=count+sum(len(row["textures"]) for row in json.loads(original)["items"])
      assert hits==0 if mode=="corrupt" else hits>count
      if mode=="cached":baseline_hits=hits
      if mode=="verify":
       assert hits==baseline_hits and opens==2*(count+sum(len(row["textures"]) for row in json.loads(original)["items"]))
       assert "profile inflate.ytd " in log.read_text(errors="replace")
      if mode=="modified":assert hits==baseline_hits-1
      if mode=="recovered":assert hits==baseline_hits
     assert project_file.read_bytes()==original and all(fingerprint(f)==b for f,b in assets.items())
    print("Validation preserved the manifest and assets")
    sys.exit(0)
   if "--close-clean" in sys.argv:
    import threading
    assert capture(h).size==(1260,820)
    markers=list(test_root.rglob("*.session"))
    assert len(markers)==1 and markers[0].stat().st_size>0
    def panel():return capture(h).crop((20,130,300,660)).resize((56,106)).tobytes()
    initial=panel()
    key(0x70)
    time.sleep(.35)
    for ch in "CLOSE PROJECT TAB":
     key(ord(ch))
     time.sleep(.055)
    samples=[]
    done=threading.Event()
    def sample_close():
     while not done.is_set():
      samples.append(probe(500))
      done.wait(.002)
    observer=threading.Thread(target=sample_close)
    observer.start()
    try:
     start=time.perf_counter()
     key(13)
     while time.perf_counter()-start<5:
      # Each save publishes a fresh locked marker before retiring its predecessor.
      current=list(markers[0].parent.glob("*.session"))
      try:
       empty=len(current)==1 and current[0].stat().st_size==0
      except FileNotFoundError:
       empty=False
      if empty and sum(abs(a-b)>10 for a,b in zip(initial,panel()))>3000:break
      time.sleep(.01)
     else:raise AssertionError("Project still open or library still visible")
     print("Clean tab close to changed panel ms",round(1000*(time.perf_counter()-start),2))
    finally:
     done.set()
     observer.join()
    print("Close WM_NULL",samples)
    assert samples and all(ok for ok,_ in samples) and p.poll() is None
    close_and_wait(p,h)
    assert project_file.read_bytes()==original and all(f.read_bytes()==b for f,b in assets.items())
    print("Clean close returned to Welcome with unchanged manifest and assets")
    sys.exit(0)
   artwork_command("Toggle draft autosave")
   def prompt():
    post(h,0x10,0)
    return waitfor(lambda t,k:t=="Save project changes?" and k=="#32770")
   from PIL import ImageChops
   def moving():
    def center():return capture(h).crop((400,225,850,680)).convert("RGB")
    previous=center()
    changes=0
    start=time.monotonic()
    while time.monotonic()-start<2:
     time.sleep(.08)
     frame=center()
     if ImageChops.difference(previous,frame).getbbox():
      changes+=1
     if changes>=5:return True
     previous=frame
    return False
   if count==256:
    key(ord("R"))
    assert moving(),"Turntable failed to start"
   d=prompt()
   responsiveness=probe(500)
   print("Prompt WM_NULL",responsiveness,flush=True)
   post(d,0x10,0)
   for _ in range(80):
    if not u.IsWindow(d) and probe(500)[0]:break
    time.sleep(.05)
   assert not u.IsWindow(d) and p.poll() is None and project_file.read_bytes()==original
   if count==256:
    assert moving(),"Turntable failed to resume after Cancel"
    key(27)
   d=prompt()
   start=time.perf_counter()
   post(d,0x111,6)
   samples=[]
   while u.IsWindow(h) and time.perf_counter()-start<60:
    ok,elapsed=probe(500)
    if not ok and not u.IsWindow(h):break
    samples.append((ok,elapsed))
    time.sleep(.02)
   print("Close save seconds",round(time.perf_counter()-start,3),"WM_NULL",samples,flush=True)
   assert not u.IsWindow(h) and p.wait(timeout=20)==0
   saved=json.loads(project_file.read_bytes())
   assert saved["disable_draft_autosave"] and len(saved["items"])==len(json.loads(original)["items"])
   assert assets and all(asset.read_bytes()==data for asset,data in assets.items())
   assert responsiveness[0] and all(ok for ok,_ in samples)
   print("Responsive close, cancelled edits retained, saved setting and unchanged assets")
   sys.exit(0)
  if project_probes.intersection({"--library-scroll","--library-pace","--library-drag"}):
   import statistics
   from PIL import ImageChops
   assert capture(h).size==(1260,820)
   original=initial_manifest
   def labels():
    # Ignore thumbnail completion and the scroll indicator.
    return capture(h).crop((105,260,287,697)).convert("L")
   def different(a,b):
    return sum(ImageChops.difference(a,b).histogram()[20:])
   if "--search-pace" in sys.argv:
    import re
    assert "--require-gpu" in sys.argv
    artwork_command("Find garment")
    time.sleep(.45)
    before=labels()
    samples=[]
    query="SHIRT03"
    for end,letter in enumerate(query,1):
     offset=trace.stat().st_size
     key(ord(letter))
     time.sleep(.17)
     events=re.findall(rb"library rows=(\d+) matches=(\d+) search_us=(\d+)",trace.read_bytes()[offset:])
     prefix=query[:end].lower()
     expected=sum(len(range(n,count,64)) for n in range(64) if f"shirt{n:02}".startswith(prefix))
     assert events and all((int(total),int(matches))==(count,expected) for total,matches,_ in events),(prefix,events,expected)
     samples.extend(events)
    print("Search results and microseconds",samples,flush=True)
    print("Cold search ms",int(samples[0][2])/1000,"worst ms",max(int(t[2]) for t in samples)/1000,flush=True)
    assert different(before,labels())>500
    print("Search median ms",statistics.median(int(t[2]) for t in samples)/1000)
    close_and_wait(p,h)
    assert project_file.read_bytes()==original
    sys.exit(0)
   pos=w.POINT(180,454)
   post(h,0x200,0,pos.x|(pos.y<<16))
   assert u.ClientToScreen(w.HWND(h),c.byref(pos))
   location=(pos.x&65535)|((pos.y&65535)<<16)
   def wheel(delta):
    post(h,0x20a,(delta&65535)<<16,location)
   if "--library-drag" in sys.argv:
    def mouse(msg,y):
     post(h,msg,0 if msg==514 else 1,306|(y<<16))
    def observe(name,expected):
     time.sleep(.32)
     frame=capture(h)
     frame.save("target/scrollbar-"+name+".png")
     thumb=[y for y in range(197,761) if frame.getpixel((306,y))[0]>68]
     assert 40<=len(thumb)<=48 and abs(thumb[0]-expected)<=2,(name,thumb)
     return frame.crop((105,260,287,697)).convert("L")
    # SetCapture may deliver the stationary physical cursor as an extra
    # no-button move. Position only our test window away from that cursor.
    rect=w.RECT()
    pointer=w.POINT()
    assert u.GetWindowRect(h,c.byref(rect)) and u.GetCursorPos(c.byref(pointer))
    if rect.left<=pointer.x<rect.right and rect.top<=pointer.y<rect.bottom:
     width=rect.right-rect.left
     x=pointer.x-width-16 if pointer.x>=u.GetSystemMetrics(0)//2 else pointer.x+16
     assert u.SetWindowPos(h,0,x,rect.top,0,0,0x15)
    start=observe("initial",197)
    mouse(513,224)
    pressed=observe("press",197)
    assert different(start,pressed)<100, "Pressing the thumb jumped the list"
    mouse(512,484)
    middle=observe("middle",456)
    mouse(512,755)
    bottom=observe("bottom",716)
    assert different(start,middle)>500 and different(middle,bottom)>500
    mouse(512,224)
    returned=observe("return",197)
    mouse(514,224)
    post(h,512,0,505|(35<<16))
    end=observe("end",197)
    assert different(start,returned)<100 and different(start,end)<100
    print("Library scrollbar held its grip, reached bottom and returned to the original labels")
   elif "--library-pace" in sys.argv:
    # Finite 60 Hz input stream. Keep the hover tooltip outside the
    # reference crop, and measure only main process kernel + user CPU.
    if "--outfit-page" in sys.argv:
     artwork_command("Outfit preview")
     time.sleep(.8)
    def cpu():
     times=[c.c_ulonglong() for _ in range(4)]
     assert c.windll.kernel32.GetProcessTimes(w.HANDLE(int(p._handle)),*[c.byref(t) for t in times])
     return (times[2].value+times[3].value)/10000
    post(h,0x200,0,500|(36<<16))
    time.sleep(.5)
    first=labels()
    post(h,0x200,0,180|(454<<16))
    initial=cpu()
    begin=time.perf_counter()
    delays=[]
    for step in range(240):
     deadline=begin+step/60
     time.sleep(max(0,deadline-time.perf_counter()))
     wheel(-120 if step<120 else 120)
     if step==119:assert different(first,labels())>500
     if step%4==0:
      result=c.c_size_t()
      start=time.perf_counter()
      assert u.SendMessageTimeoutW(w.HWND(h),0,0,0,2,1000,c.byref(result))
      delays.append(round((time.perf_counter()-start)*1000,3))
    post(h,0x200,0,500|(36<<16))
    until=time.perf_counter()+2
    while different(first,labels())>100:
     assert time.perf_counter()<until
     time.sleep(.03)
    print(json.dumps(dict(cpu_ms=round(cpu()-initial,2),elapsed_s=round(time.perf_counter()-begin,3),wm_null_ms=delays)))
   else:
    times=[]
    first=labels()
    for step in range(32):
     previous=labels()
     begin=time.perf_counter()
     wheel(-120)
     while time.perf_counter()-begin<2:
      if different(previous,labels())>500:break
      time.sleep(.01)
     else:
      capture(h).save("target/library-scroll-timeout.png")
      raise AssertionError(("No visible library movement",step))
     times.append(round((time.perf_counter()-begin)*1000,2))
    assert different(first,labels())>500
    for _ in range(36):wheel(120)
    begin=time.perf_counter()
    while time.perf_counter()-begin<3:
     if different(first,labels())<100:break
     time.sleep(.02)
    else:raise AssertionError("Library did not return to initial labels")
    print("Library wheel to changed labels including capture, ms",statistics.median(times),sorted(times)[30],times)
   post(h,0x10,0)
   assert p.wait(timeout=20)==0 and project_file.read_bytes()==original
   sys.exit(0)
  if "--trace-switch" in sys.argv:
   ready=[]
   painted=[]
   expected_ids={}
   def wait_for_draw(n,start,offset,*,cold=False):
    # Only count a completed platform draw containing the selected image.
    # PrintWindow is synchronous and can delay the draw if polled early.
    import re
    data=b""
    image=None
    with trace.open("rb") as events:
     events.seek(offset)
     while time.perf_counter()-start<3:
      data+=events.read()
      while b"\n" in data:
       line,data=data.split(b"\n",1)
       if (b"moving=false render_us=" in line if cold else b"selection=hit" in line):
        assert b" GPU " in line,line
        image=int(re.search(rb" image=(\d+)",line)[1])
        if not cold:
         assert expected_ids.setdefault(n,image)==image
         ready.append(round((time.perf_counter()-start)*1000,2))
       elif image is not None and line.startswith(b"gpui draw returned images="):
        if image in json.loads(line.split(b"=",1)[1]):
         (cold_draws if cold else painted).append(round((time.perf_counter()-start)*1000,2))
         return
      time.sleep(.001)
    raise AssertionError(("No draw for selected image",n,image))
  if "--first-visits" in sys.argv:
   import statistics
   from PIL import ImageChops
   def center():
    return capture(h).crop((430,240,820,650)).convert("L")
   def diff(a,b):
    return sum(ImageChops.difference(a,b).histogram()[10:])
   time.sleep(.8)
   if "--posed-visits" in sys.argv:
    rest=center()
    artwork_command("Crouched idle")
    time.sleep(.8)
    assert diff(rest,center())>1500,"Crouched idle was not applied"
    assert "--warm-visits" not in sys.argv,"Animated selections do not reuse stills"
    if "--require-gpu" in sys.argv:posed_start=trace.stat().st_size
   frames=[center()]
   stalls=[]
   switches=[]
   cold_draws=[]
   for n in range(12):
    if "--trace-cold" in sys.argv:
     assert "--trace-switch" in sys.argv
     offset=trace.stat().st_size
    start=time.perf_counter()
    key(0x28)
    if "--trace-cold" in sys.argv:
     wait_for_draw(n,start,offset,cold=True)
    delays=[]
    while time.perf_counter()-start<3:
     time.sleep(.003)
     sent=time.perf_counter()
     result=c.c_size_t()
     assert u.SendMessageTimeoutW(w.HWND(h),0,0,0,2,2000,c.byref(result))
     delays.append((time.perf_counter()-sent)*1000)
     frame=center()
     if diff(frame,frames[-1])>1500:break
    else:raise AssertionError(n)
    switches.append(round((time.perf_counter()-start)*1000,1))
    stalls.append(round(max(delays),1))
    time.sleep(.2)
    final=center()
    assert diff(frame,final)<100,(n,diff(frame,final))
    frames.append(final)
   if "--trace-cold" in sys.argv:
    assert len(cold_draws)==12
    print("Cold key to matching window draw ms",cold_draws,"median",statistics.median(cold_draws),"max",max(cold_draws))
   print("First visits ms",switches,"worst",max(switches),"under 150 ms",sum(v<150 for v in switches))
   print("First visits median ms",statistics.median(switches),"window stall median peak ms",statistics.median(stalls),"peaks",stalls)
   for _ in range(12):key(0x26)
   time.sleep(2)
   assert diff(center(),frames[0])<100
   print("Rapid reverse navigation returned to first garment")
   if "--desktop-soak" in sys.argv:
    from desktop_soak import exercise
    def validate_desktop():
     # A previous Ready badge cannot prove that a new validation finished.
     assert capture(h).size==(1260,820),"Use 100% DPI for the desktop soak"
     for msg,buttons in [(512,0),(513,1),(514,0)]:
      post(h,msg,buttons,949|(50<<16))
      time.sleep(.04)
     time.sleep(.2)
     assert not check_badges_visible(h,require_warnings=False),"Old validation still visible"
     artwork_command("Validate project")
     wait_for_check_results(h,require_warnings=False)
    def close_desktop():
     close_and_wait(p,h)
     assert project_file.read_bytes()==initial_manifest
    exercise(p,h,exe,trace,project_file,frames,key,center,diff,validate_desktop,"--trial" in sys.argv,
             close_desktop)
    sys.exit(0)
   if "--cache-cycles" in sys.argv:
    from test_soak import private_bytes
    cycles=int(sys.argv[sys.argv.index("--cache-cycles")+1])
    assert 4<=cycles<=500
    # Walk past the eight-frame cache in both directions. Check the actual
    # garment, including on eviction and re-entry, before sending another key.
    sequence=[(i,0x28) for i in range(1,13)]+[(i,0x26) for i in range(11,-1,-1)]
    memory=[]
    for cycle in range(cycles):
     for n,vk in sequence:
      key(vk)
      end=time.monotonic()+3
      while time.monotonic()<end:
       if diff(center(),frames[n])<100:break
       time.sleep(.004)
      else:raise AssertionError(("Preview mismatch",cycle,n))
     time.sleep(.25)
     assert diff(center(),frames[0])<100
     memory.append(round(private_bytes(p)/(1024**2),2))
     print("Cache cycle",cycle+1,"editor private MiB",memory[-1],flush=True)
    print("Verified",len(sequence)*cycles,"switches, peak editor private MiB",max(memory))
    assert project_file.read_bytes()==initial_manifest
   if "--posed-visits" in sys.argv:
    if "--require-gpu" in sys.argv:
     renders=[line for line in trace.read_bytes()[posed_start:].splitlines()
              if line.startswith(b"viewport ") and b"moving=false" in line]
     assert len(renders)>=13 and all(b" GPU " in line and b"selection=hit" not in line for line in renders),renders
    assert project_file.read_bytes()==initial_manifest
   if "--warm-visits" in sys.argv:
    warm=[]
    ready=[]
    pairs=int(sys.argv[sys.argv.index("--warm-pairs")+1]) if "--warm-pairs" in sys.argv else 6
    assert 1<=pairs<=500
    if "--require-gpu" in sys.argv:
     # Rapid reverse traversal can skip the second garment. Populate both
     # entries before measuring a hit-only run, then verify every event.
     for n in (1,0):
      key(0x28 if n else 0x26)
      deadline=time.monotonic()+3
      while diff(center(),frames[n])>=100:
       if time.monotonic()>=deadline:raise AssertionError(("Warmup failed",n))
       time.sleep(.005)
      time.sleep(.15)
     baseline=trace.read_bytes().count(b"selection=hit")
    capture_times=[]
    for n in [1,0]*pairs:
     if "--trace-switch" in sys.argv:offset=trace.stat().st_size
     start=time.perf_counter()
     key(0x28 if n else 0x26)
     if "--trace-switch" in sys.argv:
      wait_for_draw(n,start,offset)
     elif "--require-gpu" in sys.argv:
      while time.perf_counter()-start<3:
       if trace.read_bytes().count(b"selection=hit")>baseline+len(ready):break
       time.sleep(.001)
      else:raise AssertionError(("Missing still cache hit",n))
      ready.append(round((time.perf_counter()-start)*1000,2))
     while time.perf_counter()-start<3:
      before=time.perf_counter()
      correct=diff(center(),frames[n])<100
      capture_times.append((time.perf_counter()-before)*1000)
      if correct:break
      time.sleep(.001)
     else:raise AssertionError(("Wrong garment on repeat visit",n))
     warm.append(round((time.perf_counter()-start)*1000,1))
     time.sleep(.15)
    print("Repeat visits including capture median ms",statistics.median(warm),"samples",warm)
    print("Repeat p95 ms",sorted(warm)[(len(warm)*95-1)//100],"over 30 ms",sum(t>=30 for t in warm),
          "capture and compare median ms",round(statistics.median(capture_times),2))
    if "--require-gpu" in sys.argv:
     hits=trace.read_bytes().count(b"selection=hit")-baseline
     print("Verified selection cache hits",hits,"of",len(warm))
     assert hits==len(warm),"Repeated switches bypassed the still cache"
     print("Key to cache result before presentation ms, median",statistics.median(ready),
           "p95",sorted(ready)[(len(ready)*95-1)//100],"max",max(ready))
     if "--trace-switch" in sys.argv:
      assert len(set(expected_ids.values()))==2 and len(painted)==len(warm)
      print("Key to matching window draw ms, median",statistics.median(painted),
            "p95",sorted(painted)[(len(painted)*95-1)//100],"max",max(painted),
            "at least 30 ms",sum(t>=30 for t in painted))
    if "--replace-warm" in sys.argv:
     # Replace only the temporary copies. A row-index cache would still show
     # the old garment even though both files now belong to the next row.
     one,two=json.loads(project_file.read_bytes())["items"][1:3]
     assert diff(frames[1],frames[2])>1500
     for dst,src in [(one["model"],two["model"]),(one["textures"][0],two["textures"][0])]:
      path=test_root/dst
      assert path.resolve().parent==test_root.resolve()
      path.write_bytes((test_root/src).read_bytes())
     key(0x28)
     end=time.monotonic()+3
     while time.monotonic()<end:
      if diff(center(),frames[2])<100:break
      time.sleep(.015)
     else:raise AssertionError("Replaced assets showed stale garment")
     time.sleep(.25)
     assert diff(center(),frames[2])<100
     key(0x26)
     time.sleep(.5)
     assert diff(center(),frames[0])<100
     print("Replacing cached model and texture refreshed the viewport")
   if "--switch-during-load" in sys.argv:
    sibling=test_root/"other.vcloth"
    sibling.write_text(json.dumps(dict(addon=True,items=[fixture["items"][3]])))
    artwork_command("Open project")
    filename(waitfor(lambda t,k:k=="#32770"),sibling)
    time.sleep(1.2)
    # Opening a second tab adds a row above the viewport. Collect references
    # with that row visible, including the same garment in both documents.
    other=center()
    def tab(x):
     for msg,pressed in [(512,0),(513,1),(514,0)]:
      post(h,msg,pressed,x+(54<<16))
    tab(45)
    time.sleep(.8)
    first=center()
    assert diff(first,other)>1500
    for n in range(1,6):
     key(0x28)
     time.sleep(.4)
     if n==3:assert diff(center(),other)<100
    fifth=center()
    assert diff(fifth,first)>1500 and diff(fifth,other)>1500
    for _ in range(5):key(0x26)
    time.sleep(.8)
    assert diff(center(),first)<100
    for _ in range(5):key(0x28)
    tab(132)
    time.sleep(.7)
    assert diff(center(),other)<100
    tab(45)
    time.sleep(.8)
    assert diff(center(),fifth)<100
    print("Switching tabs during a selection burst preserved both models")
   close_and_wait(p,h)
   sys.exit(0)
  if "--browse-outfit" in sys.argv:
   import statistics
   from PIL import ImageChops
   time.sleep(1)
   def outfit_crop():
    return capture(h).crop((430,230,820,670)).convert("L")
   def delta(a,b):
    return sum(ImageChops.difference(a,b).histogram()[10:])
   if "--shared-browse" in sys.argv:
    maps=test_root/"shared"
    maps.mkdir()
    dictionary=next(accessory.glob("*accs_diff_002_a*.ytd")) if "--invalidate-shared" in sys.argv else test_root/"shirt.ytd"
    (maps/"shared.ytd").write_bytes(dictionary.read_bytes())
    artwork_command("Choose shared YTD folder")
    title="Choose a shared YTD folder"
    select_folder(waitfor(lambda t,k:k=="#32770" and t==title),maps,title)
    time.sleep(1)
   first=outfit_crop()
   key(0x28)
   time.sleep(1)
   second=outfit_crop()
   assert delta(first,second)>300,delta(first,second)
   key(0x74)
   time.sleep(.8)
   assert delta(second,outfit_crop())<100,"Background outfit differs from a fresh F5 load"
   times=[]
   read=[]
   peaks=[]
   for step in range(12):
    target=first if step%2==0 else second
    before=bytes_read()
    # F5 invalidates layers. Allow two fresh renders before timing cache hits.
    traced="--trace-switch" in sys.argv and step>=2
    if traced:offset=trace.stat().st_size
    start=time.perf_counter()
    key(0x26 if step%2==0 else 0x28)
    if traced:wait_for_draw(step%2,start,offset)
    delays=[]
    while True:
     time.sleep(.003)
     sent=time.perf_counter()
     result=c.c_size_t()
     assert u.SendMessageTimeoutW(w.HWND(h),0,0,0,2,2000,c.byref(result))
     delays.append((time.perf_counter()-sent)*1000)
     if delta(target,outfit_crop())<=100:break
     if time.perf_counter()-start>=3:
      capture(h).save("target/pin-load-mismatch.png")
      raise AssertionError((step,delta(target,outfit_crop())))
    peaks.append(round(max(delays),1))
    times.append(round((time.perf_counter()-start)*1000,1))
    read.append(bytes_read()-before)
    time.sleep(.1)
   if "--trace-switch" in sys.argv:
    assert len(set(expected_ids.values()))==2 and len(painted)==10
    print("Pinned key to matching window draw ms, median",statistics.median(painted),"max",max(painted),"samples",painted)
   print("Browse",len(fixture["items"])-2,"pins, median ms",statistics.median(times),"median process read bytes",statistics.median(read),"samples",times)
   print("Peak window delay per selection, median ms",statistics.median(peaks),"samples",peaks)
   if "--invalidate-shared" in sys.argv:
    shared=maps/"shared.ytd"
    original=shared.read_bytes()
    shared.write_bytes(b"invalid shared texture")
    key(0x26)
    time.sleep(.6)
    key(0x28)
    time.sleep(1)
    altered=outfit_crop()
    print("Shared texture changed pixels",delta(second,altered))
    assert delta(second,altered)>300,"Changed shared YTD did not affect the active accessory"
    shared.write_bytes(original)
    key(0x26)
    time.sleep(.7)
    key(0x28)
    time.sleep(.9)
    if delta(second,outfit_crop())>=100:
     capture(h).save("target/shared-restore-mismatch.png")
     print("Shared restore differences",delta(second,outfit_crop()),delta(altered,outfit_crop()))
    assert delta(second,outfit_crop())<100
    print("Shared dictionary replacement and restoration refreshed the active accessory")
   if "--invalidate-layer" in sys.argv:
    mesh=test_root/"lowr.ydd"
    original=mesh.read_bytes()
    mesh.write_bytes(b"invalid mesh")
    key(0x26)
    time.sleep(.9)
    assert delta(first,outfit_crop())>500
    mesh.write_bytes(original)
    key(0x28)
    time.sleep(.9)
    assert delta(second,outfit_crop())<100
    print("Invalidated changed lower-body mesh and recovered original outfit")
    shirt=test_root/"shirt.ytd"
    saved=shirt.read_bytes()
    shirt.write_bytes((test_root/"second.ytd").read_bytes())
    key(0x26)
    time.sleep(.9)
    assert delta(second,outfit_crop())<100
    shirt.write_bytes(saved)
    key(0x74)
    time.sleep(.9)
    assert delta(first,outfit_crop())<100
    print("Switched to a changed active YTD and restored the original via F5")
   close_and_wait(p,h)
   sys.exit(0)
  if "--mesh-matches" in sys.argv:
   import zipfile
   originals=[path.read_bytes() for path in models]
   manifest=project_file.read_bytes()
   if "--rendered-matches" in sys.argv:
    def check_colour(red):
     for _ in range(40):
      time.sleep(.1)
      colours=capture(h).crop((330,145,845,710)).convert("RGB").getcolors(1000000)
      warm=sum(n for n,(r,g,b) in colours if r>g+70 and r>b+70)
      cool=sum(n for n,(r,g,b) in colours if b>g+70 and b>r+70)
      if (warm-cool if red else cool-warm)>1000:return
     raise AssertionError((red,warm,cool))
    artwork_command("Visual matches")
    time.sleep(1)
    check_colour(True)
    key(0x28)
    time.sleep(.6)
    check_colour(True)
    artwork_command("Next duplicate group")
    check_colour(False)
    key(0x28)
    time.sleep(.6)
    check_colour(False)
    artwork_command("Previous duplicate group")
    check_colour(True)
    print("Visual review followed both colour pairs across opposite variation orders",flush=True)
   else:
    artwork_command("Shared geometry" if reordered else "Similar meshes")
    time.sleep(1)
    capture(h).save("target/shared-geometry.png" if reordered else "target/similar-meshes.png")
   if "--batch-panel" in sys.argv:
    def batch_click(x,y,end=None):
     for msg,state,point in [(512,0,x),(513,1,x),(512,1,end or x),(514,0,end or x)]:
      post(h,msg,state,point+(y<<16))
      time.sleep(.05)
     post(h,512,0,500+(210<<16))
     time.sleep(.25)
    def batch_headers(width):
     screen=capture(h).convert("RGB")
     # Find full-width section strips away from header glyphs and labels.
     ys=[y for y in range(108,screen.height-28)
         if sum(screen.getpixel((screen.width-x,y))==(35,35,35) for x in range(6,65))>52]
     runs=[]
     for y in ys:
      if not runs or y>runs[-1][-1]+1:runs.append([])
      runs[-1].append(y)
     return [run[0] for run in runs if len(run)>=22]
    width=capture(h).width
    # Export originals should be visible while a duplicate group is active.
    sections=batch_headers(width)
    assert len(sections)==5,sections
    batch_click(width-42,sections[1]+12)
    folded=batch_headers(width)
    assert len(folded)==5 and folded[2]<sections[2]-80,(sections,folded)
    batch_click(width-42,folded[1]+12)
    assert batch_headers(width)==sections
    batch_click(width-359,320,width-220)
    narrow=capture(h)
    narrow.save("target/batch-narrow.png")
    assert narrow.getpixel((width-263,310))[:3]==(52,52,52)
    print("Batch sections folded and reopened before resizing to 260 pixels",flush=True)
   artwork_command("Export marked FiveM ZIP")
   target=test_root/"matched.zip"
   filename(waitfor(lambda t,k:k=="#32770" and t=="Save marked FiveM ZIP"),target)
   post(waitfor(lambda t,k:k=="#32770" and t=="Build marked garments?"),0x111,1)
   for _ in range(120):
    if target.exists():break
    time.sleep(.1)
   with zipfile.ZipFile(target) as z:
    exported=[z.read(name) for name in sorted(z.namelist()) if name.endswith(".ydd")]
   assert len(exported)==2 and exported==originals[:2],"Expected original and first variant only"
   assert project_file.read_bytes()==manifest and originals==[path.read_bytes() for path in models]
   print("Shared geometry matched renumbered vertices and reordered faces" if reordered else "Visual review exported only the two matching garments" if "--rendered-matches" in sys.argv else "Similar meshes selected the 2 mm edit, excluded the 40 mm edit and left source bytes intact",flush=True)
   close_and_wait(p,h)
   sys.exit(0)
  if {"--migrate-merged","--migrate-combined","--migrate-automatic"}.intersection(sys.argv):
   import hashlib
   if combined:
    previous_outputs=optimisation_outputs(project_file)
    input_assets={project_file.parent/name for row in json.loads(before_save)["items"]
                  for name in [row["model"],*row["textures"]]}
    source_bytes={path:path.read_bytes() for path in input_assets}
    time.sleep(1.6)
    assert capture(h).size==(1260,820)
    artwork_command("Optimise entire pack")
    deadline=time.monotonic()+60
    while time.monotonic()<deadline:
     time.sleep(.15)
     frame=capture(h).convert("L")
     if sum(frame.crop((290,115,530,157)).histogram()[145:])>55 and sum(frame.crop((805,656,1035,700)).histogram()[145:])>70:break
    else:raise AssertionError("Optimisation review did not open")
    assert optimisation_outputs(project_file)==previous_outputs
    for msg,buttons in [(512,0),(513,1),(514,0)]:
     post(h,msg,buttons,975|(678<<16))
     time.sleep(.08)
    output=await_optimisation(project_file,previous_outputs)
    trusted=output/"optimisation.json"
    assert project_file.read_bytes()==before_save
    assert all(path.read_bytes()==data for path,data in source_bytes.items())
    optimisation=json.loads(trusted.read_bytes())
    formats={m["output"] for f in optimisation["files"] for m in f["maps"] if m["output"]}
    assert formats and formats<={"DXT1","DXT5"},formats
    time.sleep(.6)
    artwork_command("Save project")
    for _ in range(120):
     time.sleep(.1)
     if project_file.read_bytes()!=before_save:break
    assert project_file.read_bytes()!=before_save,"Optimised project was not saved"
    assert all(path.read_bytes()==data for path,data in source_bytes.items())
    print("Applied desktop optimisation",formats,len(optimisation["variation_links"]),"links",flush=True)
   call("build_project",project=project_file,output=source/"new",name=resources["new"])
   def appearance(drawable,texture,collection):
    return dict(model="mp_m_freemode_01",components=[
     dict(component_id=11,collection=collection,drawable=drawable,texture=texture)])
   db=source/"outfits.json"
   db.write_text(json.dumps([appearance(*previous_id(i),collection_for("old",i)) for i in range(28)]))
   original=snapshot(source)
   dest=test_root/"migration"
   artwork_command("Migrate optimised clothing IDs" if automatic else "Migrate merged and optimised IDs" if combined else "Migrate merged clothing IDs")
   for which in ("old","new"):
    label=f"Select the {which} FiveM clothing resource"
    select_folder(waitfor(lambda t,k:k=="#32770" and t==label),source/which/resources[which],label)
   if combined:
    filename(waitfor(lambda t,k:k=="#32770" and t.startswith("Select the trusted optimisation report")),trusted)
   picks=[] if automatic else [("Select the trusted merge mapping",impact)]
   for prefix,path in picks+[("Appearance JSON export",db)]:
    filename(waitfor(lambda t,k:k=="#32770" and t.startswith(prefix)),path)
   post(waitfor(lambda t,k:k=="#32770" and t.startswith("Collection offsets JSON")),0x10,0)
   filename(waitfor(lambda t,k:k=="#32770" and t.startswith("Save private migration")),dest)
   for _ in range(160):
    if dest.is_dir():break
    time.sleep(.1)
   assert dest.is_dir(),windows()
   report=json.loads((dest/"migration.json").read_bytes())
   # Independently check the exported bytes. The kept garment occupies the
   # first 14 slots, followed by the other 14 across the drawable split.
   expected_bytes={}
   if combined:
    for entry in optimisation["files"]:
     raw=pathlib.Path(entry["source"]).read_bytes()
     updated=(output/entry["copy"]).read_bytes() if entry["copy"] else raw
     assert expected_bytes.setdefault(raw,updated)==updated
   def exported_pair(folder,index):
    stream=source/folder/resources[folder]/"stream"
    number,texture=previous_id(index) if folder=="old" else final_id(index)
    letter=chr(97+texture)
    name=collection_for(folder,index)
    model,=stream.rglob(f"*_{name}^jbib_{number:03}_u.ydd")
    ytd,=stream.rglob(f"*_{name}^jbib_diff_{number:03}_{letter}_*.ytd")
    return model.read_bytes(),ytd.read_bytes()
   unchanged=0
   mappings={(m["old"]["collection"],m["old"]["drawable"],m["old"]["texture"]):m for m in report["mapping"]}
   assert len(mappings)==len(report["mapping"])==28
   def variation_digest(pair):
    model,texture=pair
    return hashlib.sha256(b"male\0jbib\0"+hashlib.sha256(model).digest()+hashlib.sha256(texture).digest()).hexdigest()
   for index,texture in enumerate(merge_textures):
    before=(merge_model,texture)
    assert exported_pair("old",index)==before
    after=exported_pair("new",index)
    assert after==tuple(expected_bytes.get(raw,raw) for raw in before),index
    mapping=mappings[collection_for("old",index),*previous_id(index)]
    target=mapping["new"]
    assert mapping["old"]["collection"]==collection_for("old",index) and target["collection"]==collection_for("new",index)
    assert (target["drawable"],target["texture"])==final_id(index)
    if before==after:
     unchanged+=1
     assert not mapping.get("report_steps")
    else:
     assert combined and mapping["report_steps"]==[1]
     assert [variation_digest(before),variation_digest(after)] in optimisation["variation_links"]
   assert unchanged==28-report["optimised"]
   print("Verified all 28 exported pairs against independent source and output bytes,",unchanged,"unchanged",flush=True)
   if combined:
    assert report["optimised"]>0
    print("Verified",report["optimised"],"converted variations against actual FiveM files",flush=True)
    assert (dest/report["optimisation_report"]).read_bytes()==trusted.read_bytes()
   assert report["merged"]==28 and not report["review"],report
   assert report["changed"]==sum(collection_for("old",i)!=collection_for("new",i) or previous_id(i)!=final_id(i) for i in range(28)),report
   if automatic:
    assert report["merge_groups"]==len(optimisation["merge_groups"])==2
    assert optimisation["merged_rows"]==[[1,2],[3,4]]
   assert report["unresolved"]==0 and all(m["status"]=="merged" for m in report["mapping"])
   expected=[appearance(*final_id(i),collection_for("new",i)) for i in range(28)]
   assert json.loads((dest/"candidate.json").read_bytes())==expected
   if not automatic:assert (dest/report["merge_report"]).read_bytes()==impact.read_bytes()
   assert (dest/"rollback"/"original.json").read_bytes()==db.read_bytes()
   restored=snapshot(dest/"rollback"/"resource")
   exported=snapshot(source/"old"/resources["old"])
   print("Additional output files outside resource snapshot",sorted(exported.keys()-restored.keys()),flush=True)
   assert restored=={k:v for k,v in exported.items() if k!="INSTALL.md"},sorted(set(exported.items())^set(restored.items()))
   assert snapshot(source)==original
   print("Collections",resources,"fixed",mixed,flush=True)
   print("Merged migration verified all 28 outfit records across the drawable split, inputs and rollback",flush=True)
   close_and_wait(p,h)
   sys.exit(0)
  if "--verify-export" in sys.argv:
   from test_fivem_manifest import fixture, mcp_client
   import shutil
   source=test_root/"verification"
   source.mkdir()
   folders=[pathlib.Path(v).resolve() for v in sys.argv[sys.argv.index("--verify-export")+1:][:2]]
   project,groups,cap=fixture(source,*folders)
   counterpart=shutil.copytree(source/"loose",source/"counterpart")
   call=mcp_client(exe,timeout=90,cwd=source,env=env)
   call("build_project",project=project,output=source,name="qa",resource_size_cap_bytes=cap,enhanced_folder=counterpart)
   base=source/"qa"
   if "--migrate-split" in sys.argv:
    call("build_project",project=project,output=source,name="after",resource_size_cap_bytes=cap)
    db=source/"outfits.json"
    offsets=source/"offsets.json"
    dest=source/"migration"
    records=[dict(model=-1667301416,components=[dict(component_id=4,drawable=0,texture=i,collection="qa") for i in range(12)]),
             dict(model="1885233650",appearance=json.dumps(dict(components=[dict(component_id=11,drawable=0,texture=i,collection="qa") for i in range(4)]))),
             dict(sex=1,skin=json.dumps(dict(pants_1=500,pants_2=1)))]
    namespaces="--collection-names" in sys.argv
    if namespaces:
     records[0]["components"][0]=dict(componentId=4,drawable="0500",texture="00",collectionName="mp_f_freemode_01_qa",collectionIndex="000")
     records[0]["components"][1]=dict(component_id=4,drawable="00",texture=1,collection_name="mp_f_freemode_01_qa")
    mixed="--mixed-outfits" in sys.argv
    if mixed:
     records[2]["props"]=[dict(prop_id=0,drawable=12,texture=0,collection="unknown")]
    delimiter="\t" if "--tsv-appearance" in sys.argv else ";" if "--semicolon-appearance" in sys.argv else ","
    csv_mode="--csv-appearance" in sys.argv or delimiter!=","
    if csv_mode:
     import csv
     db=db.with_suffix(".tsv" if delimiter=="\t" else ".csv")
     with db.open("w",newline="") as stream:
      writer=csv.writer(stream,delimiter=delimiter)
      if "--record-review" in sys.argv:
       writer.writerow(["account","outfit","outfit_name"])
       writer.writerows((f"00{i}",json.dumps(row),["Patrol","Patrol","Summer"][i]) for i,row in enumerate(records))
      else:
       writer.writerow(["account","outfit"])
       writer.writerows((f"00{i}",json.dumps(row)) for i,row in enumerate(records))
    else:db.write_text(json.dumps(records))
    offsets.write_text(json.dumps(dict(old=[dict(gender="female",slot="lowr",collection="qa",first=500,count=1)],
                                       new=[dict(gender="female",slot="lowr",collection="after",first=600,count=1)])))
    artwork_command("Migrate clothing IDs")
    for which,folder in [("old",base/"Enhanced"),("new",source/"after")]:
     label=f"Select the {which} FiveM clothing resource"
     select_folder(waitfor(lambda t,k:k=="#32770" and t==label),folder,label)
    for prefix,path in [("Appearance JSON export",db),("Collection offsets JSON",offsets),("Save private migration",dest)]:
     filename(waitfor(lambda t,k:k=="#32770" and t.startswith(prefix)),path)
    for _ in range(140):
     if dest.exists():break
     time.sleep(.1)
    assert dest.is_dir(),windows()
    report=json.loads((dest/"migration.json").read_bytes())
    assert report["moved"]==16 and report["changed"]==17 and bool(report["review"])==mixed,report
    if csv_mode:
     with (dest/("candidate"+db.suffix)).open(newline="") as stream:
      users=list(csv.DictReader(stream,delimiter=delimiter))
     assert [u["account"] for u in users]==["000","001","002"]
     result=[json.loads(u["outfit"]) for u in users]
    else:result=json.loads((dest/"candidate.json").read_bytes())
    for i,items in enumerate([result[0]["components"],json.loads(result[1]["appearance"])["components"]]):
     if namespaces and i==0:
      assert items[0]==dict(componentId=4,drawable="0600",texture="00",collectionName="mp_f_freemode_01_after",collectionIndex="000")
      assert items[1]==dict(component_id=4,drawable="00",texture=1,collection_name="mp_f_freemode_01_after")
      assert [r["texture"] for r in items[2:]]==list(range(2,12))
      assert all(r["collection"]=="after" and r["drawable"]==0 for r in items[2:])
      print("Full namespaces, field spelling and padded global and local IDs verified",flush=True)
      continue
     assert [r["texture"] for r in items]==list(range([12,4][i]))
     assert all(r["collection"]=="after" and r["drawable"]==0 for r in items)
    assert json.loads(result[2]["skin"])==dict(pants_1=600,pants_2=1)
    if mixed:
     assert report["held_records"]==(["/row/3"] if csv_mode else ["/2"]) and report["held_edits"]==1
     strict=dest/("complete-records"+db.suffix)
     if csv_mode:
      with strict.open(newline="") as stream:
       complete=[json.loads(u["outfit"]) for u in csv.DictReader(stream,delimiter=delimiter)]
     else:complete=json.loads(strict.read_bytes())
     assert complete==result[:2]+records[2:]
     edits=json.loads((dest/"appearance-edits.json").read_bytes())
     assert [e["held_back"] for e in edits]==[False]*16+[True]
     time.sleep(.4)
     capture(h).save("target/mixed-outfits.png")
     print("Both candidates checked. All 16 clean edits applied, one mixed outfit preserved",flush=True)
    rollback=dest/"rollback"
    assert (rollback/("original"+db.suffix)).read_bytes()==db.read_bytes()
    assert (rollback/"offsets.json").read_bytes()==offsets.read_bytes()
    assert len(json.loads((dest/"appearance-edits.json").read_bytes()))==17
    assert (rollback/"resource"/"INSTALL.md").read_bytes()==(base/"INSTALL.md").read_bytes()
    assert not (rollback/"resource"/"Legacy").exists()
    for file in (base/"Enhanced").rglob("*"):
     if file.is_file() and file.suffix in {".ydd",".ytd",".ymt",".meta",".lua",".md"}:
      assert file.read_bytes()==(rollback/"resource"/file.relative_to(base)).read_bytes(),file
    print("Migrated all 16 split variations and a global ID. Selected edition and appearance rollback matched.",flush=True)
    time.sleep(.6)
    if "--record-review" in sys.argv:
     assert csv_mode and mixed
     assert [u["outfit_name"] for u in users]==["Patrol","Patrol","Summer"]
     assert b"Summer" not in (dest/"migration.json").read_bytes()
     for _ in range(4):
      key(0x71)
      time.sleep(.15)
     capture(h).save("target/migration-records.png")
     for ch in "SUMMER":key(ord(ch))
     time.sleep(.35)
     capture(h).save("target/migration-filtered.png")
    for vk in (0x27,0x71,0x23,0x1b):
     key(vk);time.sleep(.2)
    if "--restore-migration" in sys.argv:
     import hashlib
     def inventory(folder):
      return {f.relative_to(folder).as_posix():[f.stat().st_size,hashlib.sha256(f.read_bytes()).hexdigest()]
              for f in folder.rglob("*") if f.is_file()}
     index=json.loads((dest/"rollback-checks.json").read_bytes())
     original=inventory(rollback)
     assert index==dict(version=1,files=original)
     label="Choose the migration folder with rollback-checks.json"
     for command in ("Verify migration backup","Restore migration backup"):
      artwork_command(command)
      select_folder(waitfor(lambda t,k:k=="#32770" and t==label),dest,label)
      time.sleep(.7)
     restored=source/"fresh-copy"
     filename(waitfor(lambda t,k:k=="#32770" and t.startswith("Restore backup into")),restored)
     for _ in range(120):
      if restored.is_dir():break
      time.sleep(.1)
     assert inventory(restored)==original==inventory(rollback)
     print("Verified and restored",len(original),"rollback files byte for byte",flush=True)
     time.sleep(.6)
   title="Choose a FiveM resource or the top-level export folder"
   def verification_report(name):
    artwork_command("Verify resource")
    select_folder(waitfor(lambda t,k:k=="#32770" and t==title),base,title)
    result=source/(name+".txt")
    filename(waitfor(lambda t,k:k=="#32770" and t=="Save As"),result)
    for _ in range(80):
     if result.exists() and result.stat().st_size:break
     time.sleep(.1)
    time.sleep(.6)
    return result.read_text(encoding="utf8")
   clean=verification_report("clean")
   assert "4 collections" in clean and "40 assets" in clean and "0 errors" in clean,clean
   damaged=next((base/"Enhanced"/"qa_assets_02"/"stream").rglob("*.ytd"))
   damaged.write_bytes(damaged.read_bytes()[:128])
   bad=verification_report("damaged")
   assert "1 errors" in bad and "Enhanced: "+damaged.name in bad and "Invalid Legacy payload" in bad,bad
   print("Desktop verified 40 assets across both editions and identified the damaged texture",flush=True)
   close_and_wait(p,h)
   sys.exit(0)
  if "--older-recovery" in sys.argv:
   snapshot=test_root/"recovered.vcloth"
   artwork_command("Save snapshot")
   filename(waitfor(lambda t,k:k=="#32770" and t=="Save a snapshot"),snapshot)
   for _ in range(80):
    if snapshot.exists():break
    time.sleep(.1)
   assert len(json.loads(snapshot.read_bytes())["items"])==2
   assert project_file.read_bytes()==b"corrupt current save"
   assert (test_root/"viewport.vcloth.bak").read_bytes()==b"corrupt previous save"
   time.sleep(.7)
   if "--browse-versions" in sys.argv:
    from PIL import ImageChops
    artwork_command("Browse project backups")
    time.sleep(.9)
    versions=capture(h)
    versions.save("target/recovery-browser.png")
    key(ord("1"))
    time.sleep(.9)
    comparison=capture(h)
    comparison.save("target/recovery-compare.png")
    assert sum(ImageChops.difference(versions.convert("L"),comparison.convert("L")).histogram()[20:])>10000
    key(0x1b)
    time.sleep(.4)
    assert project_file.read_bytes()==b"corrupt current save"
    artwork_command("Browse project backups")
    time.sleep(.9)
    key(ord("R"))
    time.sleep(.9)
    refreshed=capture(h)
    assert sum(ImageChops.difference(versions.convert("L"),refreshed.convert("L")).histogram()[20:])<8000
    # Press Restore on the first row of the centred four-version dialog.
    point=((refreshed.height//2-54)<<16)|(refreshed.width//2+286)
    for msg,state in [(0x200,0),(0x201,1),(0x202,0)]:
     post(h,msg,state,point)
     time.sleep(.09)
    print("Compared the autosave and refreshed backup history without saving",flush=True)
   else:
    artwork_command("Restore autosaved draft")
   # Restoring a backup reloads the preview on a worker. F1 can be ignored
   # until the editor takes the document back, so wait before sending text.
   key(0x70)
   await_command_palette("Save project",single=False)
   assert project_file.read_bytes()==b"corrupt current save"
   for ch in "SAVE PROJECT":
    unmodified_input("palette text",True)
    key(ord(ch))
    time.sleep(.055)
   key(0x0d)
   for _ in range(80):
    if project_file.read_bytes()!=b"corrupt current save":break
    time.sleep(.1)
   else:raise AssertionError(("Explicit save did not replace the damaged manifest",windows()))
   assert len(json.loads(project_file.read_bytes())["items"])==1
   print("Recovered third backup past corrupt and missing assets, preserved original until explicit draft save")
   close_and_wait(p,h)
   sys.exit(0)
  if "--broken-pin" in sys.argv:
   from PIL import ImageChops
   time.sleep(.5)
   capture(h).save("target/broken-pin.png")
   def garment():
    return capture(h).crop((400,265,840,665)).convert("RGB")
   def changes(a,b):
    return sum(ImageChops.difference(a,b).convert("L").histogram()[12:])
   combined=garment()
   panel,origin=viewport_panel(capture(h))
   bad=[1,2,3] if "--multiple-broken" in sys.argv else [2]
   valid=4 if "--multiple-broken" in sys.argv else 1
   for step,idx in enumerate(bad):
    # The skipped-layer action is anchored to the top right of the viewport.
    assert capture(h).size==(1260,820),"Use 100% DPI for this mouse test"
    x,y=292+panel.width-24,origin+17
    for msg,pressed in [(512,0),(513,1),(514,0)]:
     post(h,msg,pressed,x+(y<<16))
     time.sleep(.08)
    time.sleep(.8)
    artwork_command("Save project")
    time.sleep(1)
    rows=json.loads(project_file.read_bytes())["items"]
    assert rows[valid]["keep_preview"]==0
    assert [i for i in bad if "keep_preview" in rows[i]]==bad[step+1:],rows
    current,top=viewport_panel(capture(h))
    assert (top,current.size)==(origin,panel.size),"Removing a warning resized the viewport"
    assert changes(combined,garment())<500
    print("Removed broken row",idx+1,"while preserving the healthy layer")
   artwork_command("Clear preview pins")
   time.sleep(1)
   assert changes(combined,garment())>1000
   artwork_command("Save project")
   time.sleep(1)
   print("Broken pin removed independently, valid layered garment preserved")
   close_and_wait(p,h)
   sys.exit(0)
  if "--split-pin" in sys.argv:
   for command,split in [("Split all over 26 textures",True),("Undo project edit",False),("Redo project edit",True)]:
    def title_state():
     return capture(h).crop((192,12,254,40)).tobytes()
    clean=title_state()
    artwork_command(command)
    deadline=time.monotonic()+6
    while True:
     area,box=garment_bounds()
     if title_state()!=clean and box and box[3]-box[1]>area.height//2:break
     assert time.monotonic()<deadline,command
     time.sleep(.05)
    capture(h).save("target/split-pin-"+command.split()[0]+".png")
    artwork_command("Save project")
    deadline=time.monotonic()+8
    while True:
     rows=json.loads(project_file.read_bytes())["items"]
     sizes=[len(row["textures"]) for row in rows]
     if sizes==([26,1,26,2] if split else [54,1]): break
     assert time.monotonic()<deadline,(command,sizes)
     time.sleep(.05)
    pins=[(i,row["keep_preview"]) for i,row in enumerate(rows) if row.get("keep_preview") is not None]
    assert pins==([(3,1)] if split else [(0,53)]),(command,pins)
    parts=[rows[0],*rows[2:]]
    assert [row["texture_labels"][str(i)] for row in parts for i in range(len(row["textures"]))]==[f"Variation {i}" for i in range(54)]
    assert all(path.read_bytes()==data for path,data in originals.items())
    while title_state()!=clean:
     assert time.monotonic()<deadline,command
     time.sleep(.05)
    print(command,sizes,pins)
   close_and_wait(p,h)
   sys.exit(0)
  if "--ped-variant" in sys.argv:
   from PIL import ImageChops
   assert capture(h).size==(1260,820)
   def character_frame(label):
    deadline=time.monotonic()+5
    previous=None
    since=time.monotonic()
    while time.monotonic()<deadline:
     screen=capture(h)
     crop=screen.crop((515,120,765,235))
     if previous is None or previous.tobytes()!=crop.tobytes():
      previous=crop
      since=time.monotonic()
     elif time.monotonic()-since>.35:
      screen.save("target/ped-"+label+".png")
      return crop
     time.sleep(.05)
    raise AssertionError(("Character did not settle",label))
   def tap_character(x,y):
    for m,k in [(512,0),(513,1),(514,0)]:
     post(h,m,k,x|(y<<16))
     time.sleep(.06)
   def changed_pixels(a,b):
    return sum(ImageChops.difference(a,b).convert("L").histogram()[12:])
   artwork_command("Outfit preview")
   original=character_frame("default")
   tap_character(1243,310)  # Next hair variant
   chosen=character_frame("chosen")
   assert changed_pixels(original,chosen)>1000,"Use visually distinct hair variants"
   tap_character(990,187)  # Keep in preview
   assert changed_pixels(chosen,character_frame("pinned"))<500
   artwork_command("Save project")
   for _ in range(100):
    if json.loads(project_file.read_bytes())["items"][0].get("keep_preview")==0:break
    time.sleep(.05)
   else:raise AssertionError("Pin was not saved")
   def garment_area(label):
    from PIL import Image
    with Image.open("target/ped-"+label+".png") as screen:
     return screen.crop((480,235,785,425))
   for label,direction in [("other",0x28),("returned",0x26)]:
    key(direction)
    current=character_frame(label)
    difference=changed_pixels(garment_area("pinned"),garment_area(label))
    assert (difference>1000 if label=="other" else difference<500),(label,difference)
    assert changed_pixels(current,chosen)<500,(label,"Lost selected hair variant")
    assert changed_pixels(current,original)>1000
   close_and_wait(p,h)
   print("Pinned selection retained the chosen character variant")
   sys.exit(0)
  if "--wire-selection" in sys.argv:
   assert capture(h).size==(1260,820)
   artwork_command("Keep preview")
   time.sleep(.8)
   def tap(x,y):
    for m,k in [(512,0),(513,1),(514,0)]:post(h,m,k,x|(y<<16))
   tap(510,741)
   time.sleep(.8)
   from PIL import ImageChops
   def shot(label):
    deadline=time.monotonic()+5
    previous=None
    while time.monotonic()<deadline:
     img=capture(h)
     crop=img.crop((350,130,885,625))
     if previous is None or crop.tobytes()!=previous:
      previous=crop.tobytes()
      since=time.monotonic()
     elif time.monotonic()-since>.4:
      img.save("target/wire-"+label+".png")
      return crop
     time.sleep(.05)
    raise AssertionError(("Unstable viewport",label))
   def diff(a,b):return sum(ImageChops.difference(a,b).convert("L").histogram()[12:])
   key(0x28)
   plain=shot("plain")
   tap(475,741)
   wire=shot("wire")
   assert diff(wire,plain)>1000
   tap(475,741)
   time.sleep(.4)
   key(0x26)
   first=shot("first")
   assert diff(first,plain)>1000
   key(0x28)
   tap(475,741)
   actual=shot("actual")
   print("delta to plain and wire",diff(actual,plain),diff(actual,wire))
   assert diff(actual,wire)<500
   key(0x26)
   tap(475,741)
   assert diff(shot("off"),first)<500
   artwork_command("Save project")
   for _ in range(100):
    if json.loads(project_file.read_bytes())["items"][0].get("keep_preview")==0:break
    time.sleep(.05)
   else:raise AssertionError("Missing saved pin")
   close_and_wait(p,h)
   print("Wireframe on and off matched references across pinned selections")
   sys.exit(0)
  if "--preview-pins" in sys.argv:
   from PIL import ImageChops
   def pin_frame():
    time.sleep(.85)
    return garment_bounds()[0].convert("RGB")
   def delta(a,b):
    return sum(ImageChops.difference(a,b).convert("L").histogram()[12:])
   if "--pin-ui" in sys.argv:
    width=int(sys.argv[sys.argv.index("--pin-ui")+1])
    assert width in (1000,1260,1920,2560)
    height={1000:640,1260:820,1920:1080,2560:1440}[width]
    if "--pin-height" in sys.argv:
     height=int(sys.argv[sys.argv.index("--pin-height")+1])
     assert 640<=height<=2160
    outer=w.RECT()
    assert u.GetWindowRect(h,c.byref(outer))
    client=capture(h)
    dw=outer.right-outer.left-client.width
    dh=outer.bottom-outer.top-client.height
    assert u.SetWindowPos(h,0,0,0,width+dw,height+dh,0x16)
    artwork_command("Outfit preview")
    time.sleep(.6)
    layout=capture(h)
    assert layout.size==(width,height),layout.size
    print("Pin client",layout.size,flush=True)
    layout.save(f"target/pin-{width}.png")
   key(0x28)
   solo=pin_frame()
   key(0x26)
   time.sleep(.8)
   if "--pin-ui" in sys.argv:
    for m,k in [(512,0),(513,1),(514,0)]:
     post(h,m,k,(layout.width-271)|(252<<16))
     time.sleep(.06)
   else:artwork_command("Keep preview")
   time.sleep(.7)
   artwork_command("Save project")
   time.sleep(.9)
   assert json.loads(project_file.read_bytes())["items"][0]["keep_preview"]==0
   key(0x28)
   layered=pin_frame()
   artwork_command("Clear preview pins")
   restored=pin_frame()
   print("Pinned and cleared RGB pixel differences",delta(solo,layered),delta(solo,restored))
   assert delta(solo,layered)>1000 and delta(solo,restored)<500
   if "--pin-undo" in sys.argv:
    artwork_command("Undo project edit")
    assert delta(layered,pin_frame())<500
    artwork_command("Redo project edit")
    assert delta(solo,pin_frame())<500
    print("Pin membership and viewport restored through Undo and Redo")
   artwork_command("Save project")
   time.sleep(.9)
   assert all("keep_preview" not in item for item in json.loads(project_file.read_bytes())["items"])
   close_and_wait(p,h)
   sys.exit(0)
  if "--obj-sequence" in sys.argv:
   from PIL import ImageChops
   def mesh():
    return capture(h).crop((380,235,860,650)).convert("L")
   def changed(a,b):
    return sum(ImageChops.difference(a,b).histogram()[12:])
   original=mesh()
   artwork_command("Load OBJ frame sequence")
   title="Select a Blender OBJ frame sequence"
   select_folder(waitfor(lambda t,k:k=="#32770" and t==title),sequence,title)
   time.sleep(.8)
   views=[]
   for index in range(3):
    frame=mesh()
    frame.save(f"target/sequence-{index}.png")
    views.append(frame)
    artwork_command("Next OBJ frame")
    time.sleep(.45)
   assert changed(mesh(),views[0])<100,"Next did not wrap"
   assert min(changed(views[0],views[1]),changed(views[1],views[2]))>10000
   assert changed(views[0],views[2])>changed(views[0],views[1])
   artwork_command("Previous OBJ frame")
   time.sleep(.5)
   assert changed(mesh(),views[2])<100,"Previous did not wrap"
   print("Numeric frame order and both wrap directions passed",flush=True)
   artwork_command("Play animation")
   for rate,hz in (("quarter",6),("half",12),("normal",24),("double",48)):
    time.sleep(.4)
    artwork_command("Animation speed "+rate)
    time.sleep(.5)
    last=mesh()
    changes=0
    start=time.perf_counter()
    while time.perf_counter()-start<2:
     current=mesh()
     changes+=changed(last,current)>10000
     last=current
    actual=changes/(time.perf_counter()-start)
    print(rate,round(actual,1),"visible OBJ changes/s",flush=True)
    assert .75*hz<=actual<=1.15*hz,(rate,actual)
   artwork_command("Play animation")
   time.sleep(.5)
   paused=mesh()
   for _ in range(6):
    time.sleep(.08)
    assert changed(paused,mesh())<100
   artwork_command("Close OBJ frame sequence")
   time.sleep(.8)
   assert changed(original,mesh())<100
   print("Pause and garment restoration passed")
   sys.exit(0)
  def renderer_badge(screen):
   import re
   footer=screen.crop((screen.width-154,screen.height-25,screen.width,screen.height))
   colors=footer.convert("RGB").getcolors(10000) or []
   # CPU and GPU use the same neutral text. Verify the accepted frame's
   # actual backend as well as visible telemetry. Fallback is amber.
   # stderr can be partway through writing the next frame during capture.
   complete,_,_=trace.read_bytes().rpartition(b"\n")
   # Rate summaries also start with "viewport " but have no renderer.
   frame=next((line for line in reversed(complete.splitlines())
               if re.match(rb"viewport [0-9]+x[0-9]+ moving=",line)),b"")
   fallback=any(r>220 and r-b>55 for _,(r,g,b) in colors)
   white=sum(n for n,(r,g,b) in colors if min(r,g,b)>155)
   status=frame.split(maxsplit=5)[-1] if frame else b""
   backend=None
   if not fallback:
    if status.startswith(b"GPU "):backend="gpu"
    elif re.fullmatch(rb"CPU \xc2\xb7 \d+ ms",status):backend="cpu"
   return footer,backend,white
  if "--renderer-badge" in sys.argv:
   def badge(label):
    expected="cpu" if label=="cpu" else "gpu"
    for _ in range(35):
     screen=capture(h)
     footer,backend,white=renderer_badge(screen)
     if backend==expected and white>10:break
     time.sleep(.15)
    footer.save(f"target/renderer-{label}.png")
    assert backend==expected and white>10,(label,backend,white)
   badge("gpu")
   for label in ("cpu","restored"):
    artwork_command("Switch CPU or GPU renderer")
    time.sleep(.7)
    badge(label)
   print("Desktop GPU, CPU and restored GPU indicators passed")
  if "--resource-report" in sys.argv:
   import shutil
   second=test_root/"copy"
   second.mkdir()
   for name in ["viewport.vcloth","shirt.ydd","shirt.ytd","second.ydd","second.ytd"]:
    shutil.copyfile(test_root/name,second/name)
   artwork_command("Open project")
   filename(waitfor(lambda t,k:k=="#32770"),second/"viewport.vcloth")
   time.sleep(1.4)
   artwork_command("Resource report")
   report=test_root/"diagnostics.json"
   filename(waitfor(lambda t,k:k=="#32770"),report)
   for _ in range(60):
    if report.exists():break
    time.sleep(.2)
   data=json.loads(report.read_bytes())
   assert len(data["projects"])==2,data
   for kind in ("streamed_model_name","streamed_texture_name","slot_assignment"):
    assert len([d for d in data["duplicates"] if d["kind"]==kind])==2,data
   time.sleep(.6)
   artwork_command("Validate project")
   time.sleep(1.5)
   capture(h).save("target/open-tab-validation.png")
   close_and_wait(p,h)
   print("Desktop resource report found both shared drawable slots, models and textures")
   sys.exit(0)
  if "--backgrounds" in sys.argv:
   for rgb in [(128,128,128),(255,255,255),(0,0,0),(25,22,25)]:
    artwork_command("Cycle background color")
    time.sleep(.45)
    screen=capture(h).convert("RGB")
    color=screen.getpixel((310,180))
    assert color==rgb,(color,rgb)
    panel=screen.crop((304,174,screen.width-320,screen.height-114))
    bounds=silhouette(panel)
    assert bounds and bounds[3]-bounds[1]>.8*panel.height,(rgb,bounds)
    assert abs(bounds[0]+bounds[2]-panel.width)<18 and abs(bounds[1]+bounds[3]-panel.height)<18,(rgb,bounds)
    print(rgb,bounds)
   close_and_wait(p,h)
   print("Desktop viewer cycled gray, white, black and studio backgrounds")
   sys.exit(0)
  if "--locate-live" in sys.argv:
   # Compare the settled frame at both ends, after the initial low-resolution draw.
   time.sleep(1)
   original=project_file.read_bytes()
   source=test_root/"shirt.ytd"
   contents=source.read_bytes()
   search_root=moved=test_root/"moved"
   if "--digest-live" in sys.argv:
    other_bytes=(test_root/"second.ytd").read_bytes()
    assert contents!=other_bytes,"The two sample textures must differ"
    artwork_command("Verify project from disk")
    wait_for_check_results(h,timeout=30,require_warnings=False)
    assert project_file.read_bytes()==original and source.read_bytes()==contents
    decoy=search_root/"a-wrong"/source.name
    decoy.parent.mkdir(parents=True)
    decoy.write_bytes(other_bytes)
    moved=search_root/"z-correct"
   moved.mkdir()
   area,_=garment_bounds()
   source.rename(moved/source.name)
   title="Locate missing assets"
   artwork_command(title)
   dialog=waitfor(lambda t,k:k=="#32770" and t.startswith(title))
   assert u.GetWindowThreadProcessId(dialog,None)!=u.GetWindowThreadProcessId(h,None)
   if "--retry-live" in sys.argv:
    healthy=same_name.read_bytes()
    assert healthy!=contents
    for wrong in [same_name.parent,test_root/"ambiguous"]:
     if not wrong.exists():
      for folder in ["one","two"]:
       (wrong/folder).mkdir(parents=True)
       (wrong/folder/source.name).write_bytes(contents)
     select_folder(dialog,wrong,title)
     prompt=waitfor(lambda t,k:k=="#32770" and t=="Choose another asset folder?")
     assert project_file.read_bytes()==original and same_name.read_bytes()==healthy
     post(prompt,0x111,6)
     dialog=waitfor(lambda t,k:k=="#32770" and t.startswith(title))
    print("Rejected a healthy asset and ambiguous copies before retrying")
   if "--digest-live" in sys.argv:
    select_folder(dialog,decoy.parent,title)
    prompt=waitfor(lambda t,k:k=="#32770" and t=="Choose another asset folder?")
    assert project_file.read_bytes()==original and not source.exists()
    assert decoy.read_bytes()==other_bytes and (moved/source.name).read_bytes()==contents
    post(prompt,0x111,6)
    dialog=waitfor(lambda t,k:k=="#32770" and t.startswith(title))
    print("Rejected the wrong same-name YTD after verification from disk",flush=True)
   select_folder(dialog,search_root,title)
   # Wait for the native picker and operation overlay to leave the viewport.
   from PIL import ImageChops
   ready=0
   for _ in range(100):
    time.sleep(.1)
    if u.IsWindow(dialog):continue
    current,_=garment_bounds()
    delta=sum(ImageChops.difference(area,current).convert("L").histogram()[10:])
    ready=ready+1 if delta<500 else 0
    if ready>=3:break
   else:
    current,_=garment_bounds()
    diff=ImageChops.difference(area,current).convert("L")
    diff.save("target/relink-difference.png")
    raise AssertionError(("The repaired garment preview did not return",windows(),area.size,current.size,diff.getbbox(),sum(diff.histogram()[10:])))
   capture(h).save("target/live-located.png")
   assert project_file.read_bytes()==original
   artwork_command("Save project")
   for _ in range(50):
    time.sleep(.1)
    if project_file.read_bytes()!=original:break
   saved=json.loads(project_file.read_bytes())
   restored=test_root/saved["items"][0]["textures"][0]
   capture(h).save("target/live-saved.png")
   assert restored.is_file() and restored.read_bytes()==contents and moved not in restored.parents,(restored,windows())
   assert (moved/source.name).read_bytes()==contents and not source.exists()
   if "--digest-live" in sys.argv:
    other=test_root/saved["items"][1]["textures"][0]
    assert search_root not in restored.parents and not other.samefile(restored)
    assert other.read_bytes()==other_bytes==decoy.read_bytes()==(test_root/"second.ytd").read_bytes()
    print("Recovered the unique digest from two same-name YTDs, restored the preview and saved the correct managed texture",flush=True)
   if "--retry-live" in sys.argv:
    other=test_root/saved["items"][1]["textures"][0]
    assert not other.samefile(restored) and other.read_bytes()==healthy
    assert same_name.read_bytes()==healthy
   close_and_wait(p,h)
   print("Located a moved YTD in an open project and saved a managed copy")
   sys.exit(0)
  if "--replace-image" in sys.argv:
   from PIL import Image
   def replace_command(query):
    replay_command(query.upper())
    time.sleep(.8)
   original_path=test_root/"shirt.ytd"
   original_bytes=original_path.read_bytes()
   # The first save normalizes sparse fields and imports loose paths into managed storage.
   replace_command("Save project")
   original_row=json.loads(project_file.read_text())["items"][0]
   assert (test_root/original_row["textures"][0]).read_bytes()==original_bytes
   blue=test_root/"replacement-blue.png"
   Image.new("RGBA",(1024,1024),(12,35,240,255)).save(blue)
   blue_bytes=blue.read_bytes()
   replace_command("Replace texture variation")
   filename(waitfor(lambda t,k:k=="#32770" and t=="Replace texture in its current slot"),blue)
   for _ in range(60):
    time.sleep(.2)
    rgb=capture(h).crop((550,510,685,620)).resize((1,1)).convert("RGB").getpixel((0,0))
    if rgb[2]>max(rgb[:2])*2:break
   else:
    capture(h).save("target/replace-image-failed.png")
    raise AssertionError(("Replacement garment is not blue",rgb))
   replace_command("Save project")
   row=json.loads(project_file.read_text())["items"][0]
   assert len(row["textures"])==len(original_row["textures"])
   generated=test_root/row["textures"][0]
   assert generated.suffix.lower()==".ytd" and generated!=original_path
   assert generated.read_bytes().startswith(b"RSC7")
   assert generated.read_bytes()!=original_bytes
   assert original_path.read_bytes()==original_bytes and blue.read_bytes()==blue_bytes
   replace_command("Undo project edit")
   capture(h).save("target/slot-undo.png")
   replace_command("Save project")
   for _ in range(30):
    if json.loads(project_file.read_text())["items"][0]!=row:break
    time.sleep(.1)
   restored_row=json.loads(project_file.read_text())["items"][0]
   assert (test_root/restored_row["textures"][0]).read_bytes()==original_bytes,(original_row["textures"],row["textures"],restored_row["textures"])
   assert restored_row==original_row,{k:(original_row.get(k),restored_row.get(k)) for k in set(original_row)|set(restored_row) if original_row.get(k)!=restored_row.get(k)}
   assert original_path.read_bytes()==original_bytes
   restored=capture(h).crop((550,510,685,620)).resize((1,1)).convert("RGB").getpixel((0,0))
   assert restored!=rgb,(restored,rgb)
   post(h,0x10,0)
   print("PNG replaced texture in its current slot; blue garment, saved YTD, unchanged source and saved Undo passed")
   sys.exit(0)
  if "--marked-thumbs" in sys.argv:
   from PIL import Image
   for command in ["Mark over 26 textures","Export thumbnails"]:
    replay_command(command.upper())
    time.sleep(.8)
   d=waitfor(lambda t,k:k=="#32770" and t=="Choose a new folder for thumbnails")
   folder=test_root/"marked"
   filename(d,folder)
   for _ in range(100):
    if folder.exists():break
    time.sleep(.1)
   assert [f.name for f in folder.iterdir()]==["jbib_0001.png"],list(folder.iterdir())
   with Image.open(folder/"jbib_0001.png") as image:
    assert image.size==(256,256) and image.convert("L").getextrema()[1]>65
   print("Marked second garment exported alone with original row and visible pixels")
   time.sleep(.6)
   close_and_wait(p,h,timeout=8)
   sys.exit(0)
  if "--camera-slots" in sys.argv:
   from PIL import ImageChops
   def camera_command(query):
    replay_command(query.upper(), open_delay=.3, key_delay=.05)
    time.sleep(.75)
   def model():
    return garment_bounds()[0].crop((40,60,360,450))
   def different(a,b):
    return sum(ImageChops.difference(a,b).convert("L").histogram()[30:])>1000
   views=[model()]
   camera_command("Save camera")
   for slot in [2,3]:
    camera_command(f"Camera view {slot}")
    if slot==3:camera_command("Fit view")
    post(h,0x201,1,610|(410<<16))
    post(h,0x200,1,690|(410<<16))
    post(h,0x202,0,690|(410<<16))
    time.sleep(.65)
    assert different(views[-1],model())
    views.append(model())
    camera_command("Save camera")
   camera_command("Save project")
   stored=json.loads(project_file.read_bytes())
   assert stored["camera"] and all(stored["detail_views"])
   assert not stored["camera"].get("garment_focus",False) and stored["detail_views"][1]["garment_focus"]
   close_and_wait(p,h,timeout=8)
   p=subprocess.Popen(launch,startupinfo=startup,env=env)
   h=waitfor(lambda t,k:t=="vClothTool")
   u.ShowWindow(h,4)
   time.sleep(1.5)
   views[0].save("target/view-initial.png")
   model().save("target/view-reopen.png")
   # Local workspace restores the last view. Saving it again must not overwrite view 1.
   assert not different(views[2],model()),"Reopen lost the last fitted camera"
   camera_command("Save camera")
   camera_command("Save project")
   saved=json.loads(project_file.read_bytes())
   assert saved["camera"]==stored["camera"] and saved["detail_views"]==stored["detail_views"],"Reopen switched the active bookmark"
   camera_command("Camera view 1")
   assert not different(views[0],model())
   for slot in [3,2,1]:
    camera_command(f"Camera view {slot}")
    assert not different(views[slot-1],model()),slot
   print("Three saved camera angles matched their rendered views after reopening")
   close_and_wait(p,h,timeout=8)
   sys.exit(0)
  if "--side-view" in sys.argv:
   from PIL import ImageChops
   assert capture(h).size==(1260,820)
   def halves(screen=None):
    if screen is None:screen=capture(h)
    mid=(screen.width-78)//2
    return screen.crop((292,114,mid-3,711)),screen.crop((mid+3,114,screen.width-370,711))
   def rendered(panel):
    box=panel.crop((0,40,panel.width,panel.height)).convert("L").point(lambda x:255 if x>65 else 0).getbbox()
    return box and box[3]-box[1]>panel.height//3
   def await_layout(label,split,changed_from=None):
    # The comparison button appears only after pinning. The full-height
    # divider distinguishes an actual split from a centered single render.
    start=time.perf_counter()
    previous=None
    samples=[]
    while time.perf_counter()-start<(.8 if changed_from is None else 1):
     try:
      screen=capture(h)
     except RuntimeError as error:
      raise AssertionError((label, "Comparison capture failed", h, p.poll(), windows())) from error
     mid=(screen.width-78)//2
     button=any(screen.getpixel((x,48))[:3]==(48,48,48) for x in range(600,800))
     divider=any(all(screen.getpixel((x,y))[:3]==(80,80,80) for y in range(155,680,25)) for x in range(mid-3,mid+4))
     view=screen.crop((292,114,screen.width-370,711))
     stable=previous is not None and not ImageChops.difference(previous,view).convert("RGB").getbbox()
     ready=all(rendered(panel) for panel in halves(screen)) if split else bool(rendered(view))
     if changed_from is not None:
      row_y=333 if label=="down" else 278
      diff=ImageChops.difference(changed_from,halves(screen)[1]).crop(fabric).convert("L")
      ready=ready and screen.getpixel((220,row_y))[:3]==(41,54,70) and sum(diff.histogram()[30:])>1000
     samples.append((round(1000*(time.perf_counter()-start)),button,divider,stable,ready))
     if button and divider==split and stable and ready:
      print(label,"captured ms, button, divider, stable, ready",samples)
      return screen
     previous=view
     time.sleep(.025)
    screen.save("target/side-view-"+label+"-timeout.png")
    raise AssertionError((label,samples))
   def visible(panel):
    assert rendered(panel),panel.size
   linked="--linked-pin" in sys.argv
   if linked:
    artwork_command("Pin 3D reference")
    time.sleep(.5)
   else:
    artwork_command("Pin render")
    await_layout("pin",False)
    artwork_command("Side by side")
   before=await_layout("split",True)
   before.save("target/side-view-before.png")
   left,right=halves(before)
   def model_height(panel):
    box=panel.crop((0,40,panel.width,panel.height)).convert("L").point(lambda v:255 if v>65 else 0).getbbox()
    return box[3]-box[1]
   assert abs(model_height(left)-model_height(right))<10,(model_height(left),model_height(right))
   x,y=780,440
   post(h,0x201,1,x|(y<<16))
   for offset in range(1,101):
    post(h,0x200,1,(x+offset)|(y<<16))
    time.sleep(.01)
   post(h,0x202,0,(x+100)|(y<<16))
   for _ in range(60):
    time.sleep(.05)
    after_left,after_right=halves()
    if ImageChops.difference(right,after_right).convert("RGB").getbbox():break
   else:raise AssertionError("Dragging live side did not change its render")
   assert not ImageChops.difference(left,after_left).convert("RGB").getbbox(),"Pinned side changed during live drag"
   visible(after_right)
   time.sleep(.6)
   settled_left,settled_right=halves()
   if linked:
    diff=ImageChops.difference(left,settled_left).convert("L")
    assert sum(diff.histogram()[30:])>1000,"Linked reference failed to orbit"
    left=settled_left
    print("3D reference followed the settled camera")
   else:
    assert not ImageChops.difference(left,settled_left).convert("RGB").getbbox(),"Pinned side did not stay fixed"
   visible(settled_right)
   fabric=(20,100,right.width-20,right.height-80)
   movement=ImageChops.difference(right.crop(fabric),settled_right.crop(fabric)).convert("L")
   assert sum(movement.histogram()[30:])>1000,"Live garment returned to its original angle"
   capture(h).save("target/side-view-dragged.png")
   key(0x28)
   switched=await_layout("down",True,settled_right)
   selected_left,selected_right=halves(switched)
   assert not ImageChops.difference(left,selected_left).convert("RGB").getbbox()
   switched.save("target/side-view-switched.png")
   key(0x26)
   returned=await_layout("up",True,selected_right)
   assert not ImageChops.difference(left,halves(returned)[0]).convert("RGB").getbbox()
   # A changed frame alone could be a different garment or a reset camera.
   reference=settled_right.crop(fabric)
   stable_until=time.perf_counter()+.25
   while True:
    pinned,live=halves(returned)
    actual=live.crop(fabric)
    difference=ImageChops.difference(reference,actual).convert("L")
    changed=sum(difference.histogram()[10:])
    if changed>=500 or ImageChops.difference(left,pinned).convert("RGB").getbbox() or returned.getpixel((220,278))[:3]!=(41,54,70):
     reference.save("target/side-view-reference.png")
     actual.save("target/side-view-actual.png")
     difference.save("target/side-view-difference.png")
     returned.save("target/side-view-return-failure.png")
     raise AssertionError(("Side by side lost the pin, selection or orbit after Up",changed))
    if time.perf_counter()>=stable_until:break
    returned=capture(h)
   print("Side by side retained the selected garment and orbit after Up")
   if linked:
    from PIL import ImageStat
    def aligned(screen):
     # These two regions share the same local coordinates in the 1260 x 820 layout.
     a=screen.crop((310,165,565,650))
     b=screen.crop((615,165,870,650))
     error=ImageStat.Stat(ImageChops.difference(a,b).convert("RGB")).mean
     assert max(error)<1.5,error
    aligned(before)
    aligned(returned)
    artwork_command("Zoom in")
    time.sleep(.8)
    zoomed=capture(h)
    aligned(zoomed)
    assert sum(ImageChops.difference(halves(zoomed)[0],left).convert("L").histogram()[30:])>1000
    artwork_command("Zoom out")
    time.sleep(.6)
    print("Linked reference and live model aligned after orbit and zoom")
   key(0x1b)
   restored=await_layout("restore",False)
   area,box=garment_bounds(restored)
   assert box and box[3]-box[1]>area.height//2,"Escape did not restore the centered single viewport"
   assert min(box[0],box[1],area.width-box[2],area.height-box[3])>3,"Split panel edges remain visible"
   assert abs(box[0]+box[2]-area.width)<18 and abs(box[1]+box[3]-area.height)<18
   restored_left,_=halves(restored)
   assert ImageChops.difference(left,restored_left).convert("RGB").getbbox(),"Escape left the split viewport visible"
   restored.save("target/side-view-restored.png")
   if linked:
    artwork_command("after wipe")
    time.sleep(.8)
    def divider():
     image=capture(h).convert("RGB")
     return [x for x in range(310,860) if all(min(image.getpixel((x,y)))>140 for y in (145,175,650,685))]
    bar=divider()
    assert bar and abs(bar[0]-591)<6,bar
    x=bar[0]
    for msg,buttons,dx in ((512,0,0),(513,1,0),(512,1,100),(514,0,100)):
     post(h,msg,buttons,(x+dx)|(400<<16))
     time.sleep(.12)
    bar=divider()
    assert bar and abs(bar[0]-x-100)<5,bar
    artwork_command("Clear pinned render")
    time.sleep(.6)
    assert not divider()
    close_and_wait(p,h)
    print("Dragged the linked wipe and cleared the reference")
    sys.exit(0)
   close_and_wait(p,h)
   print("Persistent side by side: pinned left stayed visible and fixed, right drag changed live render, Escape restored single viewport")
   sys.exit(0)
  if "--image-links" in sys.argv:
   from PIL import Image
   import struct,zlib
   source=(test_root/"shirt.ytd").read_bytes()
   dictionary=zlib.decompress(source[16:],-15)
   def pointer(offset):return struct.unpack_from("<I",dictionary,offset)[0]&0xfffffff
   width,height=struct.unpack_from("<HH",dictionary,pointer(pointer(48))+80)
   title=f"Link image · New layers require {width}×{height} pixels"
   def tap(x,y):
    for m,k in [(512,0),(513,1),(514,0)]:
     post(h,m,k,x|(y<<16))
     time.sleep(.08)
    time.sleep(.6)
   def swatch():
    # Centre of the shirt with the default character visible.
    return capture(h).crop((565,277,617,348)).resize((1,1)).convert("RGB").getpixel((0,0))
   def await_swatch(expected):
    deadline=time.monotonic()+5
    while time.monotonic()<deadline:
     actual=swatch()
     if actual==expected:return
     time.sleep(.1)
    raise AssertionError((actual,expected))
   assert capture(h).size==(1260,820),"Use 100% DPI for this mouse test"
   tap(1025,50) # Textures
   tap(965,345) # Edit / paint
   # The metadata and format hint can shift the Link image row. Find the
   # gap beside Export PNG and the full-width DDS button just underneath.
   deadline=time.monotonic()+5
   while time.monotonic()<deadline:
    frame=capture(h).convert("RGB")
    def button(x,y):return frame.getpixel((x,y))==(48,48,48)
    link_y=next((y+10 for y in range(140,325) if button(908,y) and not button(982,y)
                 and button(990,y) and not button(1070,y) and button(1150,y+38)),None)
    if link_y is not None:break
    time.sleep(.1)
   else:raise AssertionError("Link image button did not appear in the texture editor")
   original=swatch()
   for ext,color,channel in [("jpg",(12,35,240),2),("dds",(20,240,30),1)]:
    path=test_root/("linked."+ext)
    Image.new("RGB" if ext=="jpg" else "RGBA",(width,height),color).save(path)
    before=path.read_bytes()
    tap(1024,link_y)
    filename(waitfor(lambda t,k:k=="#32770" and t==title),path)
    for _ in range(60):
     time.sleep(.2)
     rgb=swatch()
     if rgb[channel]>max(v for i,v in enumerate(rgb) if i!=channel)*2:break
    else:
     capture(h).save("target/link-failed.png")
     raise AssertionError((ext,original,rgb))
    assert path.read_bytes()==before
    print(ext,rgb)
   tap(948,link_y-38) # Show original
   await_swatch(original)
   tap(948,link_y-38) # Return to edits
   await_swatch(rgb)
   tap(1064,80)
   plan_dialog("Discard texture layers?",False)
   await_swatch(rgb)
   tap(1064,80)
   plan_dialog("Discard texture layers?",True)
   await_swatch(original)
   assert (test_root/"shirt.ytd").read_bytes()==source
   close_and_wait(p,h)
   print("Linked JPEG and DDS, compared original/edited pixels, cancelled then confirmed discard and preserved the YTD")
   sys.exit(0)
  require_gpu="--require-gpu" in sys.argv
  def check_renderer(screen,label):
   if require_gpu:
    footer,backend,white=renderer_badge(screen)
    if backend!="gpu" or white<=10:
     footer.save("target/orbit-gpu-badge-failed.png")
     raise AssertionError((label,"GPU indicator missing",backend,white))
  def capture_checked(label):
   screen=capture(h)
   check_renderer(screen,label)
   return screen
  if "--resize-frame" in sys.argv:
   rect=w.RECT()
   assert u.GetWindowRect(h,c.byref(rect))
   width,height=rect.right-rect.left,rect.bottom-rect.top
   client_w,client_h=capture(h).size
   from PIL import ImageChops
   def settle_resize(label,dw,dh):
    assert u.SetWindowPos(h,0,0,0,width+dw,height+dh,0x16)
    start=time.perf_counter()
    previous=None
    while time.perf_counter()-start<2:
     time.sleep(.05)
     # During SetWindowPos, PrintWindow can return an unpainted client.
     # Verify the badge on the same settled frame used for picking.
     screen=capture(h)
     sample=resize_sample(screen) if screen.size==(client_w+dw,client_h+dh) else None
     if sample is None:
      previous=None
      continue
     panel,box,fill,x,y,origin_x,origin_y=sample
     if previous is not None and previous.size==panel.size and not ImageChops.difference(previous,panel).getbbox():
      if time.perf_counter()-stable_since>=.2:
       check_renderer(screen,f"resize {label}")
       break
     else:
      previous=panel
      stable_since=time.perf_counter()
    else:
     screen.save(f"target/project-{label}-timeout.png")
     raise AssertionError((label,"viewport did not settle with centered fabric at the pick point",screen.size))
    screen.save(f"target/project-{label}.png")
    return sample
   for label,dw,dh in [("portrait",-140,190),("wide",210,-65),("restored",0,0)]:
    panel,box,fill,x,y,origin_x,origin_y=settle_resize(label,dw,dh)
    def status_crop():
     frame=capture_checked(f"mesh inspection {label}")
     # Exclude the timer. A middle click on fabric prints the layer,
     # triangle and UV. Empty space leaves the previous status alone.
     return frame.crop((frame.width-252,frame.height-98,frame.width-8,frame.height-72))
    def inspect_at(x,y,reference,expect_hit):
     point=(origin_x+x)|((origin_y+y)<<16)
     post(h,0x200,0,point)
     post(h,0x207,16,point)
     post(h,0x208,0,point)
     start=time.perf_counter()
     last=None
     while time.perf_counter()-start<2:
      time.sleep(.08)
      current=status_crop()
      changed=ImageChops.difference(reference,current).getbbox() is not None
      # A disappearing toast also changes pixels. Require the notice border
      # and its text, excluding any toolbar labels behind the notice.
      border=current.crop((0,current.height-1,current.width,current.height))
      has_details=(border.convert("L").histogram()[96]>200
                   and sum(current.convert("L").histogram()[125:])>30)
      if changed==expect_hit and (not expect_hit or has_details):
       if last is not None and not ImageChops.difference(last,current).getbbox():
        return current
       last=current
      else:last=None
     capture(h).save("target/inspect-"+label+"-timeout.png")
     raise AssertionError((label,"inspection timed out",x,y,expect_hit))
    empty=inspect_at(2,2,status_crop(),False)
    # A resize preserves the previous hit. The same normalized point can
    # legitimately yield the identical triangle and rounded UV again.
    # Prove a second, off-centre hit before checking the centre each time.
    probe=x+(box[2]-box[0])//6
    assert all(panel.getpixel((probe+dx,y))!=panel.getpixel((10,10)) for dx in range(-2,3))
    off_center=inspect_at(probe,y,empty,True)
    hit=inspect_at(x,y,off_center,True)
    inspect_at(2,2,hit,False)
    print(label,panel.size,box,round(fill,3))
    if label=="restored":
     # Force a different rendered size before coalescing rapid resize events.
     settle_resize("pick-wide",210,-65)
     for dx,dy in [(-140,190),(210,-65),(-140,190)]:
      assert u.SetWindowPos(h,0,0,0,width+dx,height+dy,0x16)
     again=settle_resize("pick-return",0,0)
     assert again[0].size==panel.size and again[3:]==(x,y,origin_x,origin_y)
     delta_pixels=ImageChops.difference(panel,again[0]).crop(box).convert("L")
     assert sum(delta_pixels.histogram()[10:])<500,"Resize changed the original garment view"
     repeated=inspect_at(probe,y,status_crop(),True)
     centered=inspect_at(x,y,repeated,True)
     for name,expected,actual in [("probe",off_center,repeated),("center",hit,centered)]:
      if ImageChops.difference(expected,actual).getbbox():
       expected.save(f"target/pick-{name}-expected.png")
       actual.save(f"target/pick-{name}-actual.png")
       raise AssertionError(("Mesh inspection changed after resize",name))
     print("Both mesh inspection results matched after rapid resize")
    if "--resize-orbit" in sys.argv:
     previous=panel
     for direction in [1,1,1,-1,-1,-1]:
      x,y=origin_x+panel.width//2,origin_y+panel.height//2
      end=(x+direction*68)|((y+direction*19)<<16)
      post(h,0x201,1,x|(y<<16))
      post(h,0x200,1,end)
      post(h,0x202,0,end)
      time.sleep(.45)
      rotated=capture_checked(f"resized orbit {label}").crop((origin_x,origin_y,origin_x+panel.width,origin_y+panel.height))
      assert sum(ImageChops.difference(previous,rotated).convert("L").histogram()[30:])>1000,label
      bounds=silhouette(rotated)
      assert bounds,(label,"missing garment")
      left,top,right,bottom=bounds
      assert min(left,top,panel.width-right,panel.height-bottom)>3,(label,bounds)
      assert max(abs(left+right-panel.width),abs(top+bottom-panel.height))<18,(label,bounds)
      previous=rotated
     print(label,"six centered orbit views passed")
   area,box=garment_bounds(capture_checked("orbit"))
  from PIL import ImageChops
  x,y=[n//2 for n in capture(h).size]
  started=time.perf_counter()
  post(h,0x201,1,x|(y<<16))
  for offset in range(1,101):post(h,0x200,1,(x+offset)|(y<<16))
  post(h,0x202,0,(x+100)|(y<<16))
  for _ in range(60):
   time.sleep(.03)
   after,_=garment_bounds(capture_checked("orbit"))
   if sum(ImageChops.difference(area,after).convert("L").histogram()[30:])>1000:break
  else:raise AssertionError("Project orbit did not redraw")
  print("Project viewport centered. First visible change after 100 mouse events in %.0f ms"%((time.perf_counter()-started)*1000))
  if "--fit-key" in sys.argv:check_angle_fit(h,x,y,lambda:garment_bounds(capture_checked("orbit"))[0])
  if "--camera-burst" in sys.argv:
   time.sleep(.45)
   before,_=garment_bounds(capture_checked("orbit"))
   key(0x27)
   time.sleep(.5)
   target,_=garment_bounds(capture_checked("orbit"))
   def camera_difference(a,b):
    return sum(ImageChops.difference(a,b).convert("L").histogram()[25:])
   assert camera_difference(before,target)>1000
   key(0x25)
   time.sleep(.5)
   assert camera_difference(before,garment_bounds(capture_checked("orbit"))[0])<500
   start=time.perf_counter()
   for vk in [0x27]*40+[0x25]*39:key(vk)
   while time.perf_counter()-start<10:
    time.sleep(.025)
    if camera_difference(target,garment_bounds(capture_checked("orbit"))[0])<500:
     elapsed=time.perf_counter()-start
     stable_until=time.perf_counter()+.3
     while time.perf_counter()<stable_until:
      time.sleep(.025)
      if camera_difference(target,garment_bounds(capture_checked("orbit"))[0])>=500:break
     else:break
   else:raise AssertionError("Camera burst lost the final angle")
   print("79 arrow inputs to matching final angle in %.0f ms"%(elapsed*1000))
  if os.environ.get("VCLOTH_INPUT_TIMING"):
   import statistics
   timings=[]
   for turn in range(10):
    time.sleep(.15)
    before,_=garment_bounds(capture_checked("orbit"))
    end=x+(40 if turn%2 else -40)
    started=time.perf_counter()
    post(h,0x201,1,x|(y<<16))
    post(h,0x200,1,end|(y<<16))
    post(h,0x202,0,end|(y<<16))
    while time.perf_counter()-started<2:
     after,_=garment_bounds(capture_checked("orbit"))
     if sum(ImageChops.difference(before,after).convert("L").histogram()[30:])>1000:
      timings.append(round((time.perf_counter()-started)*1000,1))
      break
    else:raise AssertionError("Single orbit move did not redraw")
   print("Single move to captured change including capture cost, ms",timings,"median",statistics.median(timings))
  import statistics
  if require_gpu:capture_checked("before input latency test")
  latencies=[]
  for turn in range(12):
   direction=1 if turn%2 else -1
   post(h,0x201,1,x|(y<<16))
   for offset in range(1,41):
    post(h,0x200,1,(x+offset*direction)|(y<<16))
    time.sleep(.001)
    sent=time.perf_counter()
    result=c.c_size_t()
    assert u.SendMessageTimeoutW(w.HWND(h),0,0,0,2,2000,c.byref(result))
    latencies.append((time.perf_counter()-sent)*1000)
   post(h,0x202,0,(x+40*direction)|(y<<16))
  print("Window message response during orbit, ms p50 %.2f p95 %.2f max %.2f" %
        (statistics.median(latencies),sorted(latencies)[int(.95*len(latencies))],max(latencies)))
  # Establish the first garment at the final orbit angle before switching.
  def delta(a,b):return sum(ImageChops.difference(a,b).convert("L").histogram()[10:])
  def selected_row(frame):
   # Sample blank space in the two list rows, away from labels and icons.
   def highlight(y):
    r,g,b=frame.getpixel((220,y))[:3]
    return b-r
   return highlight(278)-highlight(333)
  def preview_loading(screen):
   # The translucent top-right badge has a solid BORDER_SUBTLE outline.
   viewport=viewport_panel(screen)
   if viewport is None:return True
   panel,_=viewport
   corner=panel.crop((panel.width-160,2,panel.width-4,42))
   return corner.tobytes().find(bytes((0x34,0x34,0x34))*48)>=0
  def selection_frame(direction, label, previous=None, expected=None):
   start=time.perf_counter()
   last=None
   while time.perf_counter()-start<2:
    time.sleep(.05)
    screen=capture_checked(label)
    image,box=garment_bounds(screen)
    active=selected_row(screen)*direction
    if (active>15 and box and not preview_loading(screen)
        and (previous is None or delta(previous,image)>1000)
        and (expected is None or delta(expected,image)<500)):
     if last is None or delta(last,image)>=500:
      last=image
      since=time.perf_counter()
     elif time.perf_counter()-since>=.25 and time.perf_counter()-start>=.85:break
    else:last=None
   else:
    screen.save("target/orbit-"+label+"-timeout.png")
    raise AssertionError((label,"selection did not settle"))
   if "--selection-burst" in sys.argv:
    image.save("target/orbit-"+label+".png")
   return image
  first=selection_frame(1,"first")
  key(0x28)
  second=selection_frame(-1,"second",previous=first)
  key(0x26)
  selection_frame(1,"first-restored",previous=second,expected=first)
  key(0x28)
  selection_frame(-1,"reselected",previous=first,expected=second)
  print("Switching garments after orbit matched both stable reference views.")
  if "--selection-burst" in sys.argv:
   # Exercise both decoded and in-flight switches. Each odd burst must
   # finish on the opposite garment, with the same rotation and texture.
   for n,count in enumerate((3,7,15,31,5,9)):
    target=first if n%2==0 else second
    for i in range(count):
     key(0x26 if (i+n)%2==0 else 0x28)
     if i%3==1:time.sleep(.018)
    start=time.perf_counter()
    matches=0
    while time.perf_counter()-start<2:
     time.sleep(.05)
     screen=capture_checked(f"garment burst {count}")
     actual,_=garment_bounds(screen)
     active=selected_row(screen)*(1 if n%2==0 else -1)
     matches=matches+1 if active>15 and not preview_loading(screen) and delta(actual,target)<500 else 0
     if matches==3:break
    else:
     actual.save("target/orbit-mismatch.png")
     raise AssertionError((count,delta(actual,first),delta(actual,second)))
    stable_until=time.perf_counter()+.25
    while time.perf_counter()<stable_until:
     time.sleep(.025)
     screen=capture_checked(f"settled burst {count}")
     assert (selected_row(screen)*(1 if n%2==0 else -1)>15 and not preview_loading(screen)
             and delta(garment_bounds(screen)[0],target)<500),("late stale frame",count)
   print("70 rapid garment switches matched both reference frames without late replacement")
   if "--distinct-models" not in sys.argv:
    def read_variation():
     screen=capture_checked("variation burst")
     assert selected_row(screen)<-15,"Texture switching changed the selected garment"
     return garment_bounds(screen)[0]
    try:
     check_variation_bursts(first,second,lambda:key(0x20),read_variation,time.sleep)
    except AssertionError:
     capture(h).save("target/orbit-variation-mismatch.png")
     raise
    print("42 texture switches after orbit matched independent garment references")
   if require_gpu:print("All sampled switch frames showed the GPU renderer indicator")
  key(ord("R"))
  if os.environ.get("VCLOTH_MEASURE_FPS")=="1":
   def sample(seconds):
    previous=None
    samples=changes=0
    begin=time.perf_counter()
    while time.perf_counter()-begin<seconds:
     frame=capture_checked("turntable timing").crop((x-160,y-160,x+160,y+160))
     if previous is not None and delta(frame,previous)>100:changes+=1
     previous=frame
     samples+=1
    return changes,samples,time.perf_counter()-begin
   changes,samples,elapsed=sample(3)
   key(0x1b)
   time.sleep(.5)
   idle,_,_=sample(1)
   assert idle==0 and 0<changes<samples,(idle,changes,samples,elapsed)
   key(ord("R"))
   print(f"Turntable {changes/elapsed:.1f} visible changes/s over {elapsed:.2f}s at {samples/elapsed:.1f} captures/s. Zero changes while stopped. Capture overhead limits this estimate.")
  moving=[]
  for _ in range(12):
   time.sleep(.08)
   moving.append(garment_bounds(capture_checked("orbit"))[0])
  key(0x1b)
  changes=sum(delta(a,b)>500 for a,b in zip(moving,moving[1:]))
  assert changes>=3,changes
  time.sleep(.5)
  stopped,_=garment_bounds(capture_checked("orbit"))
  time.sleep(.5)
  assert delta(stopped,garment_bounds(capture_checked("orbit"))[0])<500
  print(f"Turntable changed across {changes}/11 samples and stopped on Escape.")
  if require_gpu:print("GPU badge present across sampled viewport and timing frames")
  close_and_wait(p,h,timeout=15)
  sys.exit(0)
 if "--quick-look" in sys.argv:
  from PIL import ImageChops
  u.ShowWindow(h,4)
  def viewport():
   image=capture(h)
   width,height=image.size
   return image.crop((width//4,height//4,3*width//4,3*height//4))
  def changed(a,b):
   return sum(ImageChops.difference(a,b).convert("L").histogram()[10:])
  texture_only=quick_model.suffix.lower()==".ytd"
  if "--quick-capture" in sys.argv:
   time.sleep(1.25)
   viewport().save(sys.argv[sys.argv.index("--quick-capture")+1])
   close_and_wait(p,h)
   assert quick_model.read_bytes()==quick_source
   sys.exit(0)
  previous=None
  for _ in range(40):
   time.sleep(.25)
   original=viewport()
   # The initial 800 px square render is replaced after GPUI measures the panel.
   settled=previous is not None and changed(previous,original)<500
   previous=original
   # A decal dictionary can be almost entirely transparent.
   if settled and sum(original.convert("L").histogram()[70:])>(1000 if texture_only else original.width*original.height//20):break
  else:
   capture(h).save("target/quick-failure.png")
   raise AssertionError("No stable textured preview in Quick Look")
  def check_fit(image):
   width,height=image.size
   # Follow the Studio backdrop at the panel edges. A fixed crop cuts off the hem.
   def backdrop(x,y):return image.getpixel((x,y))[:3]==(24,24,24)
   left=next(x for x in range(width//6) if backdrop(x,height//2))
   right=next(x for x in range(width-1,width*5//6,-1) if backdrop(x,height//2))+1
   top=next(y for y in range(height//2,-1,-1) if not backdrop(left,y))+1
   bottom=next(y for y in range(height//2,height) if not backdrop(left,y))
   area=image.crop((left,top,right,bottom))
   box=area.convert("L").point(lambda x:255 if abs(x-24)>3 else 0).getbbox()
   assert box and min(box[0],box[1],area.width-box[2],area.height-box[3])>1,(box,area.size)
   assert abs(box[0]+box[2]-area.width)<20,(box,area.size)
   assert abs(box[1]+box[3]-area.height)<20,(box,area.size)
   fill=max((box[2]-box[0])/area.width,(box[3]-box[1])/area.height)
   assert .87<fill<.96,(box,area.size,fill)
   print("Quick Look fit",area.size,box,round(fill,3))
   return width,height
  width,height=capture(h).size if texture_only else check_fit(capture(h))
  if "--resize-quick" in sys.argv:
   rect=w.RECT()
   assert u.GetWindowRect(h,c.byref(rect))
   outer=(rect.right-rect.left,rect.bottom-rect.top)
   for label,dw,dh in [("wide",180,-65),("tall",-200,720),("restored",0,0)]:
    assert u.SetWindowPos(h,0,0,0,outer[0]+dw,outer[1]+dh,0x16)
    time.sleep(.9)
    screen=capture(h)
    kind="texture" if texture_only else "model"
    screen.save(f"target/quick-{kind}-{label}.png")
    if label=="restored":
     assert screen.size==(width,height)
     assert changed(original,viewport())<500
    elif not texture_only:
     check_fit(screen)
    else:
     assert sum(viewport().convert("L").histogram()[70:])>1000
  def wait_change(reference, predicate):
   for _ in range(60):
    time.sleep(.2)
    shot=viewport()
    if predicate(changed(reference,shot)):return shot
   reference.save("target/quick-reference.png")
   shot.save("target/quick-actual.png")
   raise AssertionError(f"Quick Look redraw differed by {changed(reference,shot)} pixels")
  if texture_only:
   subprocess.run(["powershell.exe","-NoProfile","-Command",
    f"""$worker=Get-CimInstance Win32_Process -Filter 'ParentProcessId = {p.pid}' |
    Where-Object CommandLine -Match '--render-worker$'
    if (!$worker) {{exit 1}}"""],check=True,timeout=20)
   time.sleep(.5)
   original=viewport()
   assert sum(original.convert("L").histogram()[70:])>1000
   pos=w.POINT(width//2,height//2)
   post(h,0x200,0,pos.x|(pos.y<<16))
   time.sleep(.15)
   assert u.ClientToScreen(w.HWND(h),c.byref(pos))
   post(h,0x20a,120<<16,(pos.x&65535)|((pos.y&65535)<<16))
   wait_change(original,lambda n:n>1000)
   key(ord("R"))
   wait_change(original,lambda n:n<500)
  else:
   key(ord("W"))
   wire=wait_change(original,lambda n:n>500)
   key(ord("W"))
   wait_change(original,lambda n:n<changed(original,wire)//4)
  def point(x,y):return x|(y<<16)
  x,y=width//2,height//2
  post(h,0x201,1,point(x,y))
  for offset in range(1,101):
   post(h,0x200,1,point(x+offset,y+offset//4))
  post(h,0x202,0,point(x+100,y+25))
  wait_change(original,lambda n:n>1000)
  if "--fit-key" in sys.argv:
   if texture_only:
    key(ord("F"))
    wait_change(original,lambda n:n<500)
   else:check_angle_fit(h,x,y,viewport)
  key(ord("R"))
  wait_change(original,lambda n:n<500)
  if not texture_only:check_fit(capture(h))
  if "--mesh-controls" in sys.argv:
   from PIL import ImageFilter
   key(ord("B"))
   time.sleep(.4)
   assert capture(h).convert("RGB").getpixel((35,height//2))==(128,128,128)
   for _ in range(3):
    key(ord("B"))
    time.sleep(.25)
   wait_change(original,lambda n:n<500)
   post(h,0x204,2,point(x,y))
   for dx in range(1,95):
    post(h,0x200,2,point(x+dx,y))
   post(h,0x205,0,point(x+94,y))
   wait_change(original,lambda n:n>1000)
   key(ord("F"))
   wait_change(original,lambda n:n<500)
   # Pick the interior of a lit surface, avoiding cutouts.
   gray=original.convert("L").filter(ImageFilter.MinFilter(9))
   values=gray.tobytes()
   idx=values.index(max(values))
   pick=point(width//4+idx%gray.width,height//4+idx//gray.width)
   post(h,0x207,16,pick)
   post(h,0x208,0,pick)
   time.sleep(.65)
   capture(h).save("target/quick-inspect.png")
   selected=viewport()
   key(ord("H"))
   hidden=wait_change(selected,lambda n:n>500)
   key(ord("S"))
   wait_change(hidden,lambda n:n>500)
   key(ord("A"))
   wait_change(selected,lambda n:n<500)
   print("Quick Look background, pan, fit, surface pick, hide, solo and restore passed")
  key(0x1b)
  wait_change(original,lambda n:n>500)
  close_and_wait(p,h,timeout=15)
  assert quick_model.read_bytes()==quick_source
  assert not list(pathlib.Path(sandbox.name).rglob("*.vcloth"))
  print("YTD Quick Look started a GPU worker, zoomed, panned, reset and preserved the original." if texture_only else "Windows Quick Look rendered the model, toggled wireframe, restored shading and closed without creating a project.")
  sys.exit(0)
 if "--detached-recovery" in sys.argv:
  u.ShowWindow(h,4)
  time.sleep(1.5)
  artwork_command("Recover local edits")
  time.sleep(1)
  capture(h).save("target/detached-recovery.png")
  if "--mixed-recovery" in sys.argv:
   key(ord("1"))
   time.sleep(1)
   capture(h).save("target/damaged-recovery.png")
   msvcrt.locking(held.fileno(),msvcrt.LK_UNLCK,1)
   held.close()
   assert damaged.read_bytes()==b'{"items":[' and locked.read_bytes()==contents
   key(ord("2"))
  else:key(ord("1"))
  title="Choose the moved .assets"
  select_folder(waitfor(lambda t,k:k=="#32770" and t.startswith(title)),moved,title)
  target=base/"rescued"
  filename(waitfor(lambda t,k:k=="#32770" and t.startswith("Choose a new folder for the recovered project")),target)
  recovered=target/"rescued.vcloth"
  for _ in range(100):
   if recovered.is_file():break
   time.sleep(.1)
  data=json.loads(recovered.read_bytes())
  row,=data["items"]
  assert row["tags"]==["Recovered"] and not data.get("link_assets")
  for name,value in zip(names,[row["model"],*row["textures"]],strict=True):
   asset=(target/value).resolve()
   assert asset.is_relative_to(target) and asset.read_bytes()==(moved/name).read_bytes()
  time.sleep(1)
  close_and_wait(p,h)
  assert not offline.parent.exists() and emergency.read_bytes()==contents
  print("Recovered local edits to a managed project with the original folder disconnected")
  sys.exit(0)
 if "--repair-retry" in sys.argv:
  title="Choose the moved .assets"
  def repair_pick(folder):
   d=waitfor(lambda t,k:k=="#32770" and t.startswith(title))
   assert u.GetWindowThreadProcessId(d,None)!=u.GetWindowThreadProcessId(h,None)
   select_folder(d,folder,title)
  if "--draft-repair" in sys.argv:
   prompts=("Recover local edits?","Locate missing local assets?") if "--local-repair" in sys.argv else ("Recover unsaved edits?","Locate missing draft assets?")
   for dialog in prompts:
    post(waitfor(lambda t,k:k=="#32770" and t==dialog),0x111,6)
   if "--changed-draft-repair" in sys.argv:
    waitfor(lambda t,k:k=="#32770" and t.startswith(title))
    changed=draft_bytes.replace(b"jbib_000_u",b"jbib_001_u")
    assert changed!=draft_bytes and len(changed)==len(draft_bytes)
    draft.write_bytes(changed)
    repair_pick(backup)
    time.sleep(1.5)
    assert not any(k=="#32770" and u.IsWindowVisible(w) for w,_,k in windows()),windows()
    close_and_wait(p,h)
    assert project.read_bytes()==before and draft.read_bytes()==changed
    print("Concurrent same-size draft replacement preserved during folder selection")
    sys.exit(0)
   if "--cancel-draft-repair" in sys.argv:
    post(waitfor(lambda t,k:k=="#32770" and t.startswith(title)),0x10,0)
    post(waitfor(lambda t,k:k=="#32770" and t=="Open saved project instead?"),0x111,6)
    time.sleep(1.5)
    close_and_wait(p,h)
    assert project.read_bytes()==before and draft.read_bytes()==draft_bytes
    print("Cancelled draft repair and opened the saved project with both copies intact")
    sys.exit(0)
  repair_pick(wrong)
  prompt=waitfor(lambda t,k:k=="#32770" and t=="Choose another asset folder?")
  assert project.read_bytes()==before and existing.read_bytes()==original
  post(prompt,0x111,6)
  repair_pick((backup,second) if "--split-repair" in sys.argv else backup)
  u.ShowWindow(h,4)
  for _ in range(80):
   time.sleep(.2)
   if capture(h).crop((590,8,705,48)).convert("L").getextrema()[1]>100:break
  else:raise AssertionError("Project toolbar did not appear after recovery")
  time.sleep(1)
  assert project.read_bytes()==before
  if "--draft-repair" in sys.argv:
   assert draft.read_bytes()==draft_bytes
  capture(h).save("target/repaired-project.png")
  artwork_command("Save project")
  for _ in range(100):
   time.sleep(.1)
   if project.is_file():
    row=json.loads(project.read_bytes())["items"][0]
    if row["textures"] and (base/row["textures"][0]).is_file():break
  else:raise AssertionError(windows())
  assert (base/row["model"]).read_bytes()==original
  assert (base/row["textures"][0]).read_bytes()==replacement.read_bytes()
  if "--split-repair" in sys.argv:
   assert (base/row["textures"][1]).read_bytes()==extra.read_bytes()
   print("Both selected replacement folders recovered")
  assert (base/row["textures"][0]).is_relative_to(assets.parent)
  time.sleep(.6)
  close_and_wait(p,h)
  if "--draft-repair" in sys.argv:
   if "--local-repair" in sys.argv:
    assert draft.read_bytes()==draft_bytes
    print("Local emergency copy retained after explicit managed save")
   else:assert not draft.exists()
   saved=project.read_bytes()
   p=subprocess.Popen([exe,project],startupinfo=startup,env=env)
   h=waitfor(lambda t,k:t=="vClothTool")
   time.sleep(1.5)
   assert not any(k=="#32770" for _,_,k in windows()),windows()
   close_and_wait(p,h)
   assert project.read_bytes()==saved
   print("Missing draft textures restored, saved and reopened without another recovery prompt")
  print("Ambiguous folder retry, uppercase YTD recovery, intact YDD and managed save passed")
  sys.exit(0)
 if "--turntable-gif" in sys.argv:
  time.sleep(1.6)
  replay_command("EXPORT TURNTABLE GIF", open_delay=.4)
  filename(waitfor(lambda t,k:k=="#32770"),gif_output)
  for _ in range(1200):
   if gif_output.is_file():break
   assert p.poll() is None,(p.returncode,windows())
   time.sleep(.15)
  assert gif_output.is_file(),windows()
  time.sleep(.7)
  close_and_wait(p,h)
  print("Desktop exported a turntable GIF")
  sys.exit(0)
 if any(mode in sys.argv for mode in ("--recover-sound","--recover-flags","--usual-flags","--managed-makeup")):
  def sound_command(query):
   replay_command(query.upper())
   time.sleep(.8)
  time.sleep(1)
  if "--managed-makeup" in sys.argv:
   if "--assign-slot" in sys.argv:
    from PIL import Image
    from makeup_fixture import create_overlays
    makeup_source=pathlib.Path(sandbox.name)/"slot-fixtures"
    create_overlays(makeup_source)
    original={path:path.read_bytes() for path in makeup_source.glob("*.ytd")}
    template=next(makeup_source.glob("*006.ytd"))
    opaque=makeup_source/"artwork.ytd"
    opaque.write_bytes(original[template])
    def saved_slots():
     sound_command("Save project")
     return json.loads(makeup_project.read_bytes()).get("makeup",{})
    def assign_file(source,target):
     sound_command("Assign makeup file")
     filename(waitfor(lambda t,k:k=="#32770" and "artwork" in t.lower()),source)
     dialog=waitfor(lambda t,k:k=="#32770" and "target makeup" in t.lower())
     if target:filename(dialog,target)
     else:post(dialog,0x10,0)
     time.sleep(.9)
    assign_file(opaque,None)
    assert not saved_slots()
    assign_file(opaque,template)
    slots=saved_slots()
    assert list(slots)==[template.name],slots
    assert (makeup_project.parent/slots[template.name]).read_bytes()==original[template]
    sound_command("Undo project edit")
    assert not saved_slots()
    for ext in ("png","dds"):
     path=makeup_source/("design."+ext)
     img=Image.new("RGBA",(4,4),(160,10,80,0))
     img.paste((10,130,20,255),(0,0,2,4))
     img.save(path)
     assign_file(path,template)
     slots=saved_slots()
     assert list(slots)==[template.name],(ext,slots,windows())
     assert (makeup_project.parent/slots[template.name]).read_bytes()!=original[template]
     sound_command("Undo project edit")
     assert not saved_slots()
    assert all(path.read_bytes()==raw for path,raw in original.items())
    assert opaque.read_bytes()==original[template]
    close_and_wait(p,h)
    print("Makeup assignment cancelled, preserved YTD, converted PNG and DDS, saved and undid all three")
    sys.exit(0)
   def import_designs(review):
    sound_command("Review folder" if review else "Import folder")
    title="Review a clothing folder" if review else ""
    select_folder(waitfor(lambda t,k:k=="#32770" and t.startswith(title)),makeup_source,title)
    time.sleep(1.2)
   if "--folder-ink" in sys.argv:
    def saved_designs():
     sound_command("Save project")
     return json.loads(makeup_project.read_bytes()).get("tattoos",[])
    import_designs(True)
    key(0x1b)
    time.sleep(.4)
    assert not saved_designs()
    import_designs(True)
    if "--review-art" in sys.argv:
     u.ShowWindow(h,4)
     time.sleep(.65)
     capture(h).save("target/art-review.png")
     for vk in [ord("N"),0x0d,ord("A"),ord("N"),ord("1"),0x27,ord("1"),0x0d]:
      key(vk)
      time.sleep(.25)
     time.sleep(.8)
     designs=saved_designs()
     picked=json.loads(makeup_project.read_bytes())
     assert len(designs)==1 and not picked["items"],picked
     assert set(picked["makeup"])=={"mp_fm_faov_eyebrowm_008.ytd"},picked
     artwork_archives(makeup_project)
     sound_command("Undo project edit")
     assert not saved_designs() and not json.loads(makeup_project.read_bytes()).get("makeup")
     close_and_wait(p,h)
     print("Empty selection stayed open. Selected one design and one second-page slot, packaged and undid both.")
     sys.exit(0)
    key(0x0d)
    time.sleep(.8)
    designs=saved_designs()
    assert len(designs)==2 and sum(bool(d["spec"].get("badge")) for d in designs)==1,designs
    for d in designs:
     assert (makeup_project.parent/d["png"]).read_bytes().startswith(b"\x89PNG")
     assert (makeup_project.parent/d["template"]).read_bytes().startswith(b"RSC7")
    if "--mixed-ink" in sys.argv:
     assert len(json.loads(makeup_project.read_bytes())["items"])==1
     print("Mixed resource restored the garment together with both designs")
    else:
     import_designs(False)
     assert saved_designs()==designs
    sound_command("Undo project edit")
    assert not saved_designs()
    sound_command("Redo project edit")
    assert len(saved_designs())==2
    artwork_archives(makeup_project)
    close_and_wait(p,h)
    print("FiveM tattoo and badge folder review, cancellation, duplicate protection, save, undo and redo passed")
    sys.exit(0)
   if "--folder-art" in sys.argv:
    def saved_state():
     sound_command("Save project")
     return json.loads(makeup_project.read_bytes())
    import_designs(True)
    key(0x1b)
    time.sleep(.45)
    assert not saved_state().get("makeup")
    import_designs(True)
    key(0x0d)
    time.sleep(.8)
    saved=saved_state()
    assert not saved["items"] and set(saved["makeup"])==set(makeup_expected),saved
    preserved={name:(makeup_project.parent/ref).read_bytes() for name,ref in saved["makeup"].items()}
    sound_command("Undo project edit")
    assert not saved_state().get("makeup")
    sample=pathlib.Path(os.environ["VCLOTH_SAMPLE"])
    for pattern in ["jbib_000_u.ydd","jbib_diff_000_a_uni.ytd"]:
     shutil.copyfile(next(sample.glob("*"+pattern)),makeup_source/pattern)
    import_designs(False)
    saved=saved_state()
    assert len(saved["items"])==1 and set(saved["makeup"])==set(preserved),saved
    assert all((makeup_project.parent/ref).read_bytes()==preserved[name] for name,ref in saved["makeup"].items())
    sound_command("Undo project edit")
    undone=saved_state()
    assert not undone.get("items") and not undone.get("makeup"),undone
    sound_command("Redo project edit")
    restored=saved_state()
    assert len(restored["items"])==1 and set(restored["makeup"])==set(preserved)
    makeup_source=pathlib.Path(sandbox.name)/"conflicting-art"
    makeup_source.mkdir()
    for number in ("007","009"):
     Image.new("RGBA",(32,32),(0,255,64,120)).save(makeup_source/f"mp_fm_faov_eyebrowm_{number}.png")
    import_designs(False)
    combined=saved_state()
    assert set(combined["makeup"])==set(preserved)|{"mp_fm_faov_eyebrowm_009.ytd"}
    for slot,original in preserved.items():
     assert (makeup_project.parent/combined["makeup"][slot]).read_bytes()==original
    print("Existing makeup slots preserved alongside one new slot")
    close_and_wait(p,h)
    print("Folder review cancel, artwork-only import, mixed import, save, undo and redo passed")
    sys.exit(0)
   sound_command("Add makeup to project")
   title="Choose makeup replacement folder"
   select_folder(waitfor(lambda t,k:k=="#32770" and t.startswith(title)),makeup_source,title)
   time.sleep(1)
   sound_command("Save project")
   imported=json.loads(makeup_project.read_bytes())["makeup"]
   if "--mixed-art" in sys.argv:
    assert set(imported)==set(makeup_expected),imported
    for name,relative in imported.items():
     asset=makeup_project.parent/relative
     assert asset.resolve().is_relative_to(makeup_project.parent)
     data=asset.read_bytes()
     assert data.startswith(b"RSC7"),name
     if makeup_expected[name] is not None:assert data==makeup_expected[name],name
   else:
    slot,=imported.values()
    stored=makeup_project.parent/slot
    assert stored.resolve().is_relative_to(makeup_project.parent)
    assert stored.read_bytes()==next(makeup_source.rglob("*.ytd")).read_bytes()
   if "--paired-art" in sys.argv:sound_command("Toggle Legacy")
   built=build_artwork("Build selected makeup",makeup_project)
   if "--paired-art" in sys.argv:sound_command("Toggle Legacy")
   assert built.read_bytes()==(makeup_project.parent/imported[sorted(imported)[0]]).read_bytes()
   sound_command("Undo project edit")
   sound_command("Save project")
   assert not json.loads(makeup_project.read_bytes()).get("makeup")
   sound_command("Redo project edit")
   sound_command("Save project")
   assert json.loads(makeup_project.read_bytes())["makeup"]==imported
   out=pathlib.Path(sandbox.name)/"output"
   out.mkdir()
   sound_command("Build resource")
   select_folder(waitfor(lambda t,k:k=="#32770"),out,"")
   review=waitfor(lambda t,k:k=="#32770" and t=="Build resource")
   post(review,0x111,1)
   for _ in range(100):
    if (out/"makeup/fxmanifest.lua").is_file():break
    time.sleep(.15)
   if "--mixed-art" in sys.argv:
    built={asset.name:asset.read_bytes() for asset in (out/"makeup/stream").glob("mp_fm_faov_*.ytd")}
    assert set(built)==set(imported),built.keys()
    for name,relative in imported.items():
     assert built[name]==(makeup_project.parent/relative).read_bytes(),name
   else:
    assert next((out/"makeup/stream").glob("mp_fm_faov_*.ytd")).read_bytes()==stored.read_bytes()
   time.sleep(.6)
   close_and_wait(p,h)
   print("Windows managed makeup import, save, undo, redo and build passed")
   sys.exit(0)
  if "--usual-flags" in sys.argv:
   def read_behavior():
    return json.loads(sound_project.read_bytes())["items"][0]["behavior"]
   original=read_behavior()
   for button,expected in [(7,514),(6,34)]:
    sound_command("Preview GTA defaults")
    post(waitfor(lambda t,k:k=="#32770" and t=="Apply usual GTA flags?"),0x111,button)
    time.sleep(1)
    sound_command("Save project")
    assert read_behavior()==dict(original,flags=expected),read_behavior()
   sound_command("Undo project edit")
   sound_command("Save project")
   assert read_behavior()==original
   close_and_wait(p,h)
   print("GTA defaults preview, cancel, apply, save and undo passed")
   sys.exit(0)
  recovery_title="Recover Durty flags" if flags_mode else "Recover Durty sounds"
  sound_command(recovery_title)
  title="Choose a FiveM resource or parent folder"
  select_folder(waitfor(lambda t,k:k=="#32770" and t==title),sound_reference,title)
  post(waitfor(lambda t,k:k=="#32770" and t==recovery_title+"?"),0x111,6)
  time.sleep(1)
  sound_command("Save project")
  saved=json.loads(sound_project.read_bytes())["items"][0]["behavior"]
  if flags_mode:assert saved["flags"]==4610,saved
  else:assert saved["audio"]=="cloth_scuba" and not saved.get("pending_durty_audio"),saved
  sound_command("Undo project edit")
  sound_command("Save project")
  reverted=json.loads(sound_project.read_bytes())["items"][0]["behavior"]
  if flags_mode:assert reverted["flags"]==2,reverted
  else:assert reverted["pending_durty_audio"]==42 and not reverted.get("audio"),reverted
  close_and_wait(p,h)
  print(recovery_title,"Windows save and undo passed")
  sys.exit(0)
 if "--project-frame" in sys.argv and any(mode in sys.argv for mode in ("--grzy-catalog","--durty-history","--pick-durty")):
  u.ShowWindow(h,4)
  time.sleep(3)
  capture(h).save("target/import-open-project.png")
 if "--durty-history" in sys.argv:
  u.ShowWindow(h,4)
  source=pathlib.Path("target/durty-native-export/clothproject_jj").resolve()
  damaged="--damaged-primary" in sys.argv
  if damaged:
   import shutil
   source=shutil.copytree(source,pathlib.Path(sandbox.name)/"damaged")
   older_file,newer_file=sorted((source/"backups").glob("*.dctproj"))
   primary=source/newer_file.name
   primary.write_bytes(b"truncated")
   shutil.copyfile(older_file,source/"lastautobackup.dctproj")
  time.sleep(.9)
  artwork_command("Import Durty folder")
  title="Choose a Durty project folder"
  select_folder(waitfor(lambda t,k:k=="#32770" and t==title),source,title)
  time.sleep(1.5)
  capture(h).crop((0,0,900,355)).save("target/durty-history.png")
  def picker_rows():
   return capture(h).crop((24,104,360,274)).convert("RGB").tobytes()
  current=picker_rows()
  key(0x27)
  time.sleep(.65)
  older=picker_rows()
  assert current!=older
  for vk,expected in [(0x25,current),(0x27,older)]:
   key(vk)
   time.sleep(.65)
   assert picker_rows()==expected
  key(0x20)
  time.sleep(.3)
  key(0x25) # Changing versions must never discard a selection.
  time.sleep(.3)
  key(0x0d)
  post(waitfor(lambda t,k:k=="#32770" and t=="Import Durty clothing?"),0x111,6)
  target=pathlib.Path(sandbox.name)/"managed"
  filename(waitfor(lambda t,k:k=="#32770" and t.startswith("Save a managed copy")),target,"jj")
  managed=target/"managed.vcloth"
  for _ in range(100):
   if managed.is_file():break
   time.sleep(.1)
  project=json.loads(managed.read_bytes())
  assert len(project["items"])==1 and not project.get("tattoos")
  assert list(target.rglob("*.ydd")) and list(target.rglob("*.ytd"))
  if damaged:
   assert primary.read_bytes()==b"truncated"
   print("Recovered automatic backup beside unreadable primary without rewriting it")
  else:
   print("Dated save navigation and managed garment recovery passed")
  time.sleep(.7)
  close_and_wait(p,h)
  sys.exit(0)
 if "--grzy-folder" in sys.argv or "--grzy-catalog" in sys.argv:
  linked="--linked-grzy" in sys.argv
  if "--grzy-catalog" in sys.argv:
   sample=pathlib.Path(os.environ["VCLOTH_SAMPLE"])
   source=pathlib.Path(sandbox.name)/"grzy"
   assets=source/"project_assets"
   assets.mkdir(parents=True)
   (assets/"model.ydd").write_bytes(next(sample.glob("*jbib_000_u.ydd")).read_bytes())
   (assets/"texture.ytd").write_bytes(next(sample.glob("*jbib_diff_000_a_uni.ytd")).read_bytes())
   (source/"autosave.json").write_text(json.dumps(dict(Tags=["Future","future","hides-hair"],
    Groups=["Folder garments","Unused"],Addons=[dict(Name="Base",Drawables=[dict(
    FilePath="model.ydd",SexName="female",TypeName="jbib",Group="Folder garments",
    Number=0,Textures=[dict(FilePath="texture.ytd",Number=0)])])])))
   if "--grzy-image" in sys.argv:
    from PIL import Image
    Image.new("RGBA",(128,128),(225,10,80,120)).save(assets/"variation.png")
    save=source/"autosave.json"
    data=json.loads(save.read_bytes())
    data["Addons"][0]["Drawables"][0]["Textures"]=[dict(FilePath="variation.png",Number=0,
      IsOptimizedDuringBuild=True,OptimizeDetails=dict(Width=64,Height=64))]
    save.write_text(json.dumps(data))
   if "--reserve-grzy" in sys.argv:
    save=source/"autosave.json"
    data=json.loads(save.read_bytes())
    data["Addons"][0]["Drawables"].append(dict(FilePath="absent.ydd",SexName="female",
     TypeName="jbib",Number=1,IsEncrypted=True,Group="Folder garments"))
    save.write_text(json.dumps(data))
   if linked:
    save=source/"autosave.json"
    data=json.loads(save.read_bytes())
    data["IsExternalProject"]=True
    save.unlink()
    (source/"autosave.external.json").write_text(json.dumps(data))
    original_files={p:p.read_bytes() for p in source.rglob("*") if p.is_file()}
  else:source=pathlib.Path(sys.argv[sys.argv.index("--grzy-folder")+1]).resolve()
  time.sleep(.9)
  replay_command("IMPORT GRZY FOLDER", key_delay=.06, ctrl_aware=True)
  title="Choose a grzy project folder"
  select_folder(waitfor(lambda t,k:k=="#32770" and t==title),source,title)
  if linked:
   title="Choose the clothing folder"
   select_folder(waitfor(lambda t,k:k=="#32770" and t.startswith(title)),assets,title)
  if "--reserve-grzy" in sys.argv:
   post(waitfor(lambda t,k:k=="#32770" and t=="Reserve encrypted garment IDs?"),0x111,6)
  recovering="--recover-grzy" in sys.argv
  if recovering:
   post(waitfor(lambda t,k:k=="#32770" and t=="Recover grzy backup?"),0x111,6)
  if linked:
   post(waitfor(lambda t,k:k=="#32770" and t=="Keep grzy asset links?"),0x111,6)
   target=source
   managed=target/"linked.vcloth"
   filename(waitfor(lambda t,k:k=="#32770" and t.startswith("Save in or above")),managed)
  else:
   target=pathlib.Path(sandbox.name)/"managed"
   filename(waitfor(lambda t,k:k=="#32770" and t.startswith("Save a managed copy")),target)
   managed=target/"managed.vcloth"
  for _ in range(100):
   if managed.is_file():break
   assert p.poll() is None,(p.returncode,windows())
   time.sleep(.1)
  rows=json.loads(managed.read_bytes())["items"]
  if "--reserve-grzy" in sys.argv:
   row,blank=rows
   assert blank["reserved_drawable"] and blank["index"]==1 and blank["slot"]=="jbib",blank
   assert (target/blank["model"]).is_file() and blank["model"]!=row["model"]
   assert blank.get("collection","")==row.get("collection","")
  else:row,=rows
  if "--grzy-catalog" in sys.argv:
   metadata=json.loads(managed.read_bytes())
   assert metadata["catalog_tags"]==["Future","grzy hides-hair"],metadata
   assert metadata["catalog_groups"]==["Folder garments","Unused"],metadata
  assert row["source_group"]==("Recovered garments" if recovering else "Folder garments")
  for path,original in [(row["model"],"model.ydd"),(row["textures"][0],"texture.ytd")]:
   assert (target/path).resolve().is_relative_to(target.resolve())
   if "--grzy-image" in sys.argv and original=="texture.ytd":
    assert path.endswith(".ytd") and (target/path).read_bytes().startswith(b"RSC7")
    assert row["build_ytd_encoding"]["0"]["dimensions"]==[64,64]
    print("Desktop grzy PNG generated a managed dictionary with export dimensions")
   else:
    assert (target/path).read_bytes()==(source/"project_assets"/original).read_bytes()
  if linked:
   assert metadata["link_assets"]
   assert (target/row["model"]).resolve()==(assets/"model.ydd").resolve()
   copied=target/"linked.vcloth.assets"
   tex=(target/row["textures"][0]).resolve()
   if "--grzy-image" in sys.argv:
    assert tex.is_relative_to(copied.resolve()) and tex.is_file()
   else:
    assert tex==(assets/"texture.ytd").resolve() and not copied.exists()
   assert all(p.read_bytes()==data for p,data in original_files.items())
   print("Linked grzy import retained original paths and isolated generated textures")
  time.sleep(.6)
  if "--groups" in sys.argv:
   def group_command(text):
    replay_command(text.upper(), key_delay=.06, ctrl_aware=True)
    time.sleep(.8)
   def saved_group():
    group_command("Save project")
    return json.loads(managed.read_bytes())["items"][0].get("source_group","")
   group_command("Browse garment groups")
   group_command("Rename current group")
   for ch in "SUMMER":
    key(ord(ch))
    time.sleep(.06)
   key(0x0d)
   time.sleep(.5)
   assert saved_group().lower()=="summer"
   group_command("Clear current group")
   assert saved_group()==""
   group_command("Undo project edit")
   assert saved_group().lower()=="summer"
   if "--grzy-catalog" in sys.argv:
    assert [g.lower() for g in json.loads(managed.read_bytes())["catalog_groups"]]==["summer","unused"]
    for kind,label in [("tag","COATS"),("group","WINTER")]:
     group_command("New project "+kind)
     for ch in label:
      key(ord(ch))
      time.sleep(.06)
     key(0x0d)
     time.sleep(.5)
     assert saved_group().lower()=="summer"
     catalog=json.loads(managed.read_bytes())["catalog_"+kind+"s"]
     assert label.lower() in [entry.lower() for entry in catalog],catalog
    print("Desktop creation of unused project tags and groups preserved garment assignments")
   print("Group browse command, rename, clear and undo passed")
  close_and_wait(p,h)
  if not linked:print("Desktop opened grzy folder and copied managed assets without a second source prompt")
  sys.exit(0)
 if "--native-ink" in sys.argv:
  src,data=map(pathlib.Path,sys.argv[-2:])
  time.sleep(1)
  replay_command("IMPORT GRZYCLOTHTOOL")
  filename(waitfor(lambda t,k:k=="#32770" and t=="Choose a grzy or Durty project"),src)
  title="Choose the clothing folder"
  select_folder(waitfor(lambda t,k:k=="#32770" and t.startswith(title)),data,title)
  post(waitfor(lambda t,k:k=="#32770" and t=="Import Durty clothing?"),0x111,6)
  dest=pathlib.Path(sandbox.name)/"inked"
  filename(waitfor(lambda t,k:k=="#32770" and t.startswith("Save a managed copy")),dest)
  file=dest/"inked.vcloth"
  for _ in range(100):
   if file.is_file():break
   time.sleep(.1)
  saved=json.loads(file.read_bytes())
  tattoo,=saved["tattoos"]
  assert tattoo["spec"]["badge"] == (src.parent.name=="durty-badge-ui")
  assert tattoo["spec"]["uses_tint_color"] == (src.parent.name=="durty-audio-ui")
  assert tattoo["spec"]["name"]=="testmark_m" and len(saved["items"])==1
  assert (dest/tattoo["png"]).read_bytes()==(src.parent/"testmark.png").read_bytes()
  time.sleep(.7)
  close_and_wait(p,h)
  print("Windows imported native Durty decoration and garment together")
  sys.exit(0)
 if "--native-package" in sys.argv:
  source=pathlib.Path(sys.argv[sys.argv.index("--native-package")+1]).resolve()
  time.sleep(.95)
  replay_command("SELECT DURTY GARMENTS", key_delay=.06)
  filename(waitfor(lambda t,k:k=="#32770" and t=="Select Durty or grzy garments"),source)
  time.sleep(2.5)
  key(0x20)
  key(0x0d)
  post(waitfor(lambda t,k:k=="#32770" and t=="Import Durty clothing?"),0x111,6)
  target=pathlib.Path(sandbox.name)/"package_pick"
  filename(waitfor(lambda t,k:k=="#32770" and t.startswith("Save a managed copy")),target)
  managed=target/"package_pick.vcloth"
  for _ in range(120):
   if managed.is_file():break
   assert p.poll() is None,(p.returncode,windows())
   time.sleep(.1)
  row,=json.loads(managed.read_bytes())["items"]
  assert row["slot"]=="task" and row["gender"]=="male" and len(row["textures"])==1,row
  for leaf in [row["model"],*row["textures"]]:
   assert (target/leaf).resolve().is_relative_to(target.resolve()) and (target/leaf).is_file()
  time.sleep(.6)
  close_and_wait(p,h)
  print("Windows picker imported native",source.suffix)
  sys.exit(0)
 if "--pick-durty" in sys.argv:
  arg=sys.argv.index("--pick-durty")
  source=pathlib.Path(sys.argv[arg+1]).resolve()
  root=pathlib.Path(sys.argv[arg+2]).resolve()
  if "--review-picker" in sys.argv:
   root=pathlib.Path(sandbox.name)/"assets"
   root.mkdir()
   sample=pathlib.Path(os.environ["VCLOTH_SAMPLE"])
   (root/"shirt.ydd").write_bytes(next(sample.glob("*jbib_000_u.ydd")).read_bytes())
   (root/"shirt.ytd").write_bytes(next(sample.glob("*jbib_diff_000_a_uni.ytd")).read_bytes())
   source=pathlib.Path(sandbox.name)/"search.json"
   garments=[dict(TypeName="jbib",SexName="female",Number=i,DisplayName=f"Shirt {i}",
                  Tags=["Winter" if i!=1 else "Spring"],FilePath="missing.ydd" if i==1 else "shirt.ydd",
                  Textures=[dict(FilePath="shirt.ytd",TxtNumber=0,DisplayName="Blue")])
             for i in range(3)]
   source.write_text(json.dumps(dict(Addons=[dict(Name="Coats",Drawables=garments)])))
   originals={path:path.read_bytes() for path in (source,root/"shirt.ydd",root/"shirt.ytd")}
  folder_mode=source.is_dir()
  grzy=source.suffix.lower()==".json"
  def pick_source():
   if folder_mode:
    title="Choose a Durty project folder"
    select_folder(waitfor(lambda t,k:k=="#32770" and t==title),source,title)
   else:filename(waitfor(lambda t,k:k=="#32770" and t=="Select Durty or grzy garments"),source)
  time.sleep(.9)
  replay_command(("IMPORT DURTY FOLDER" if folder_mode else "SELECT GRZY GARMENTS" if grzy else "SELECT DURTY GARMENTS"), key_delay=.06)
  pick_source()
  time.sleep(2.5)
  if "--pick-art" in sys.argv:
   key(0x23)
   time.sleep(.3)
   key(0x20)
  elif "--review-picker" in sys.argv:
   for vk in (0x20,0x28,0x20,0x28,0x20):
    key(vk)
    time.sleep(.1)
   for ch in "WINTER BLUE":
    key(ord(ch))
    time.sleep(.07)
   # Holding Space on the missing middle garment must not also
   # deselect the last garment as it moves into the same review row.
   for vk in (9,0x28,0x20,9,9):
    key(vk,repeat=vk==0x20)
    time.sleep(.2)
  else:
   key(0x20)
   key(0x28)
   key(0x28)
   key(0x20)
  prior_manifests=set(pathlib.Path(sandbox.name).rglob("*.vcloth"))
  changed_picker="--changed-picker" in sys.argv
  cancel_picker="--cancel-picker" in sys.argv
  if changed_picker or cancel_picker:
   assert "--review-picker" in sys.argv
   u.ShowWindow(h,4)
   time.sleep(.35)
   capture(h).save("target/picker-selected.png")
  key(0x0d)
  title="Choose the clothing folder"
  if not folder_mode:
   dialog=waitfor(lambda t,k:k=="#32770" and t.startswith(title))
   if cancel_picker:
    from PIL import Image,ImageChops
    prior=Image.open("target/picker-selected.png").convert("RGB")
    panel=(24,70,900,500)
    post(dialog,0x111,2)
    deadline=time.monotonic()+6
    while any(w==dialog for w,_,_ in windows()) or ImageChops.difference(prior.crop(panel),capture(h).crop(panel)).getbbox():
     assert time.monotonic()<deadline,"Cancelled picker did not return"
     time.sleep(.1)
    key(0x0d)
    dialog=waitfor(lambda t,k:k=="#32770" and t.startswith(title))
    print("Cancelled import restored the reviewed picker and allowed retry")
   if changed_picker:
    metadata=source.stat()
    changed=originals[source].replace(b"Shirt 0",b"Shirt X")
    assert changed!=originals[source]
    source.write_bytes(changed)
    os.utime(source,ns=(metadata.st_atime_ns,metadata.st_mtime_ns))
    assert source.stat().st_mtime_ns==metadata.st_mtime_ns and source.stat().st_size==metadata.st_size
   select_folder(dialog,root,title)
  if changed_picker:
   from PIL import Image,ImageChops
   prior=Image.open("target/picker-selected.png").convert("RGB")
   panel=(24,70,900,500)
   status=(prior.width//2,prior.height-110,prior.width-8,prior.height-72) if "--project-frame" in sys.argv else (15,prior.height-38,900,prior.height-5)
   deadline=time.monotonic()+5
   while True:
    if any(t.startswith("Save a managed copy") for _,t,k in windows()):
     raise AssertionError("Changed selection reached publication")
    current=capture(h)
    if (not ImageChops.difference(prior.crop(panel),current.crop(panel)).getbbox()
        and ImageChops.difference(prior.crop(status),current.crop(status)).getbbox()):break
    assert time.monotonic()<deadline,"Picker and error status did not return"
    time.sleep(.05)
   current.save("target/picker-changed.png")
   assert source.read_bytes()==changed
   assert set(pathlib.Path(sandbox.name).rglob("*.vcloth"))==prior_manifests
   source.write_bytes(originals[source])
   os.utime(source,ns=(metadata.st_atime_ns,metadata.st_mtime_ns))
   key(0x0d)
   select_folder(waitfor(lambda t,k:k=="#32770" and t.startswith(title)),root,title)
   print("Changed source refused and reviewed selection retained")
  if not grzy:post(waitfor(lambda t,k:k=="#32770" and t=="Import Durty clothing?"),0x111,6)
  target=pathlib.Path(sandbox.name)/"picked"
  filename(waitfor(lambda t,k:k=="#32770" and t.startswith("Save a managed copy")),target)
  managed=target/"picked.vcloth"
  for _ in range(100):
   if managed.is_file():break
   assert p.poll() is None,(p.returncode,windows())
   time.sleep(.1)
  assert managed.is_file(),windows()
  if "--pick-art" in sys.argv:
   data=json.loads(managed.read_bytes())
   assert not data.get("items") and len(data["tattoos"])==1
   assert data["tattoos"][0]["spec"]["name"]=="testmark_m"
   assert (target/data["tattoos"][0]["png"]).is_file()
   time.sleep(.8)
   build_artwork("Build saved tattoo or badge",managed)
   close_and_wait(p,h)
   print("Desktop imported only the selected native decoration")
   sys.exit(0)
  rows=json.loads(managed.read_bytes())["items"]
  assert len(rows)==2,rows
  if "--review-picker" in sys.argv:
   assert [row["labels"]["en"] for row in rows]==["Shirt 0","Shirt 2"],rows
   assert all(path.read_bytes()==data for path,data in originals.items())
   print("Held Space removed only the middle selection and preserved both neighbors in source order")
  if source.stem=="SynergyLatest" or source.name=="clothproject_synergylatest":
   assert [row["durty_origin"]["drawable"] for row in rows]==[0,2],rows
  assert all((target/row["model"]).is_file() for row in rows)
  if "--numbered-addons" in sys.argv:
   assert [row["texture_labels"]["0"] for row in rows]==["Été 7","Été 19"]
   time.sleep(.8)
   replay_command("TOGGLE FIVEM GROUP FOLDERS")
   time.sleep(.7)
   replay_command("BUILD SEPARATE COLLECTIONS")
   split=pathlib.Path(sandbox.name)/"separate"
   filename(waitfor(lambda t,k:k=="#32770" and t=="Choose a new folder for separate resources"),split)
   for _ in range(150):
    if split.is_dir():break
    assert p.poll() is None
    time.sleep(.1)
   assert {f.name for f in split.iterdir()}=={"selection_01","selection_03"}
   assert all((f/"fxmanifest.lua").is_file() for f in split.iterdir())
   for group_id,number in [(1,7),(3,19)]:
    path=split/f"selection_{group_id:02}"/"stream"/"[female]"/f"Garment group {number}"/"jbib"
    assert len(list(path.glob("*.ydd")))==1,path
   time.sleep(.6)
   replay_command("SAVE PROJECT")
   for _ in range(80):
    if managed.is_file() and json.loads(managed.read_bytes()).get("group_folders"):break
    time.sleep(.1)
   else:raise AssertionError("Group setting was not saved")
   print("Desktop built independent FiveM folders with garment groups")
  if "--merge-picked" in sys.argv:
   if "--review-picker" in sys.argv:
    # The first import deliberately omitted this row. Supply its model for the merge.
    (root/"missing.ydd").write_bytes((root/"shirt.ydd").read_bytes())
   original=managed.read_bytes()
   time.sleep(2.5)
   capture(h).save('target/picker-before-merge.png')
   replay_command(("IMPORT DURTY FOLDER" if folder_mode else "SELECT GRZY GARMENTS" if grzy else "SELECT DURTY GARMENTS"), key_delay=.06, ctrl_aware=True)
   pick_source()
   time.sleep(2.5)
   key(0x28)
   key(0x20)
   key(0x2d)
   merged_target=pathlib.Path(sandbox.name)/"merged-picked"
   filename(waitfor(lambda t,k:k=="#32770" and t=="Save both projects in a new folder"),merged_target)
   title="Choose the clothing folder"
   if not folder_mode:select_folder(waitfor(lambda t,k:k=="#32770" and t.startswith(title)),root,title)
   if not grzy:post(waitfor(lambda t,k:k=="#32770" and t=="Import Durty clothing?"),0x111,6)
   merged=merged_target/"merged-picked.vcloth"
   for _ in range(100):
    if merged.is_file():break
    assert p.poll() is None,(p.returncode,windows())
    time.sleep(.1)
   assert merged.is_file(),windows()
   assert managed.read_bytes()==original
   merged_rows=json.loads(merged.read_bytes())["items"]
   assert len(merged_rows)==3,merged_rows
   if "--numbered-addons" in sys.argv:
    assert sorted(row["collection"] for row in merged_rows)==["selection_01","selection_02","selection_03"],merged_rows
    assert {row["texture_labels"]["0"] for row in merged_rows}=={"Été 7","Été 11","Été 19"}
    print("Desktop merge preserved all three numbered collections")
   if source.stem=="SynergyLatest" or source.name=="clothproject_synergylatest":
    assert [row["durty_origin"]["drawable"] for row in merged_rows]==[0,2,1],merged_rows
   for row in merged_rows:
    for asset in [row["model"], *row["textures"]]:
     copied=(merged_target/asset).resolve()
     assert copied.is_relative_to(merged_target.resolve()) and copied.is_file(),copied
   print("Desktop merged the second picked garment into a new copy and preserved the original")
  time.sleep(.6)
  close_and_wait(p,h)
  print("Desktop selected first and third garments and saved two items")
  sys.exit(0)
 if "--paired-reopen" in sys.argv:
  import zipfile
  def paired_command(query):
   # Publishing a file can finish before the project worker returns the editor.
   for _ in range(100):
    if u.IsWindowEnabled(w.HWND(h)) and not any(k=="#32770" for _,_,k in windows()):break
    time.sleep(.1)
   else:raise AssertionError((query,windows()))
   time.sleep(1.2)
   artwork_command(query)
  assert not any(k=="#32770" for _,_,k in windows()),windows()
  paired_command("Export FiveM ZIP")
  target=pathlib.Path(sandbox.name)/"paired-reopen.zip"
  filename(waitfor(lambda t,k:k=="#32770"),target)
  # The saved pair must supply Enhanced assets without another folder picker.
  prompt=waitfor(lambda t,k:k=="#32770" and t in ("Create resource ZIP","Select matching Enhanced assets"))
  assert any(hwnd==prompt and title=="Create resource ZIP" for hwnd,title,_ in windows()),windows()
  post(prompt,0x111,1)
  for _ in range(300):
   if target.exists() and not any(k=="#32770" for _,_,k in windows()):break
   assert p.poll() is None,(p.returncode,windows())
   time.sleep(.1)
  else:raise AssertionError((target.exists(),windows()))
  with zipfile.ZipFile(target) as archive:
   names=[name.replace("\\","/") for name in archive.namelist()]
   for edition in ("Legacy","Enhanced"):
    for suffix in (".ydd",".ytd"):
     assert any(edition in name.split("/") and name.lower().endswith(suffix) for name in names),(edition,suffix,names)
  original=pathlib.Path(sys.argv[sys.argv.index("--paired-reopen")+1]).resolve()
  source_stream=original.parent/"Enhanced"/"stream"
  paired={asset.relative_to(source_stream):asset.read_bytes() for asset in source_stream.rglob("*")
          if asset.is_file() and asset.suffix.lower() in (".ydd",".ytd")}
  assert any(path.suffix.lower()==".ydd" for path in paired),source_stream
  assert any(path.suffix.lower()==".ytd" for path in paired),source_stream
  copy=pathlib.Path(sandbox.name)/"copy"/"portable.vcloth"
  copy.parent.mkdir()
  paired_command("Save as")
  filename(waitfor(lambda t,k:k=="#32770" and t=="Save as and open in a new tab"),copy)
  copied_stream=copy.parent/(copy.name+".enhanced")/"stream"
  for _ in range(300):
   if copy.is_file() and copied_stream.is_dir() and not any(k=="#32770" for _,_,k in windows()):break
   assert p.poll() is None,(p.returncode,windows())
   time.sleep(.1)
  else:raise AssertionError((copy.exists(),copied_stream.exists(),windows()))
  copied={asset.relative_to(copied_stream):asset.read_bytes() for asset in copied_stream.rglob("*")
          if asset.is_file() and asset.suffix.lower() in (".ydd",".ytd")}
  assert copied==paired,(list(paired),list(copied))
  time.sleep(.7)
  snap=copy.parent/"snapshot.vcloth"
  paired_command("Save snapshot")
  filename(waitfor(lambda t,k:k=="#32770" and t=="Save a snapshot"),snap)
  for _ in range(100):
   if snap.is_file():break
   time.sleep(.1)
  assert snap.is_file(),windows()
  stream=snap.parent/(snap.name+".enhanced")/"stream"
  assert {f.relative_to(stream):f.read_bytes() for f in stream.rglob("*") if f.is_file()}==paired
  print("Independent Save As and snapshot Enhanced copies passed")
  def history_folder(query,folder):
   paired_command(query)
   select_folder(waitfor(lambda t,k:k=="#32770"),folder,"")
  history=copy.parent/"shared"
  history.mkdir()
  history_folder("PUBLISH SHARED REVISION",history)
  for _ in range(100):
   if (history/"r1/project.vcloth").is_file():break
   time.sleep(.1)
  assert (history/"r1/project.vcloth").is_file(),windows()
  history_folder("OPEN NUMBERED REVISION",history/"r1")
  checkout=copy.parent/"checkout"
  filename(waitfor(lambda t,k:k=="#32770" and t=="Save revision in a new working folder"),checkout)
  # Publication can precede the folder dialog releasing its owner and the
  # first render of the checked-out project. Close only an enabled window.
  deadline=time.monotonic()+30
  while time.monotonic()<deadline:
   assert p.poll() is None,(p.returncode,windows())
   if ((checkout/"pack.vcloth").is_file() and u.IsWindowEnabled(w.HWND(h))
       and not any(k=="#32770" and u.IsWindowVisible(hwnd) for hwnd,_,k in windows())):break
   time.sleep(.1)
  else:raise AssertionError(("Paired checkout did not finish",windows()))
  stream=checkout/"Enhanced"/"stream"
  assert {f.relative_to(stream):f.read_bytes() for f in stream.rglob("*") if f.is_file()}==paired
  print("Desktop shared publish and numbered checkout preserved both editions")
  assert u.PostMessageW(w.HWND(h),0x10,0,0),("Could not close paired checkout",windows())
  # The rendering worker may still be finishing its first frame (15 s timeout).
  try:code=p.wait(timeout=30)
  except subprocess.TimeoutExpired as exc:
   raise AssertionError(("Paired checkout did not exit",windows())) from exc
  assert code==0,code
  print("Desktop paired project reopen exported both editions and Save As preserved paired assets byte for byte")
  sys.exit(0)
 if "--loose-zip" in sys.argv or "--grzy-zip" in sys.argv or "--durty-zip" in sys.argv:
  mode=next(m for m in ("--grzy-zip","--durty-zip","--loose-zip") if m in sys.argv)
  archive=pathlib.Path(sys.argv[sys.argv.index(mode)+1])
  time.sleep(.9)
  replay_command("IMPORT LOOSE ZIP", open_delay=.4, key_delay=.06)
  select_folder(waitfor(lambda t,k:k=="#32770"),archive,"")
  target=pathlib.Path(sandbox.name)/"unwrapped"
  filename(waitfor(lambda t,k:k=="#32770" and t.startswith("Choose a new folder for the imported project")),target)
  for _ in range(100):
   if (target/"unwrapped.vcloth").exists():break
   time.sleep(.1)
  rows=json.loads((target/"unwrapped.vcloth").read_bytes())["items"]
  assert len(rows)==(2 if "--bundle" in sys.argv else 1)
  if "--mixed-settings" in sys.argv:
   saved=json.loads((target/"unwrapped.vcloth").read_bytes())
   assert set(saved["tattoo_outputs"])=={"esx","illenium"} and saved["tattoos_dump"]
   assert {d["spec"]["name"]:d["spec"]["companion_formats"] for d in saved["tattoos"]}=={"wave":["illenium"],"emblem":["esx"]}
  if mode=="--durty-zip":
   assert rows[0]["durty_origin"] and rows[0]["textures"]
  else:
   assert all(i["gender"]=="female" and len(i["textures"])==1 for i in rows)
   if mode=="--grzy-zip":assert rows[0]["source_group"]=="Folder garments"
  close_and_wait(p,h)
  print("Desktop ZIP import passed",len(rows),"garments")
  sys.exit(0)
 if "--fps-model" in sys.argv:
  time.sleep(1.2)
  def fps_command(query):
   replay_command(query, key_delay=.05)
   time.sleep(.7)
  def expect_choice(choice):
   fps_command("SAVE PROJECT")
   item=json.loads(fps_project.read_bytes())["items"][0]
   assert item.get("first_person_alt")==choice,(choice,item)
  fps_command("FIRST PERSON MODEL OFF")
  expect_choice(0)
  fps_command("UNDO PROJECT EDIT")
  expect_choice(2)
  fps_command("FIRST PERSON MODEL AUTOMATIC")
  expect_choice(None)
  close_and_wait(p,h)
  print("Desktop first-person Off, undo to alternate 2 and Automatic passed")
  sys.exit(0)
 if "--locked-import" in sys.argv:
  durty=pathlib.Path(os.environ["VCLOTH_MIXED"])
  root=durty.parent/"assets"
  target=pathlib.Path(sandbox.name)/"mixed"
  for answer in (7,6):
   time.sleep(.9)
   replay_command("DURTY", key_delay=.06)
   for title,value in [("Choose a grzy or Durty",durty),("Choose the clothing folder",root)]:
    d=waitfor(lambda t,k:k=="#32770" and t.startswith(title))
    time.sleep(.4)
    select_folder(d,value,title)
   prompt=waitfor(lambda t,k:k=="#32770" and t=="Import Durty clothing?")
   post(prompt,0x111,answer)
   if answer==7:
    time.sleep(.6)
    assert not any(k=="#32770" for _,_,k in windows())
    continue
   filename(waitfor(lambda t,k:k=="#32770" and t.startswith("Save a managed copy")),target)
   time.sleep(1.6)
   rows=json.loads((target/"mixed.vcloth").read_bytes())["items"]
   assert len(rows)==2 and [i["index"] for i in rows if i.get("reserved_drawable")]==[7],rows
   blank,=[i for i in rows if i.get("reserved_drawable")]
   assert blank["labels"]["en"]=="Future jacket" and blank["durty_origin"]["model"]=="jacket.ydd"
  close_and_wait(p,h)
  print("Mixed project cancel and confirmed blank ID 7 passed")
  sys.exit(0)
 if "--copy-check" in sys.argv:
  import shutil
  tmp=pathlib.Path(sandbox.name)
  root=tmp/"assets"
  root.mkdir()
  model=pathlib.Path(os.environ["VCLOTH_CHECK_MODEL"])
  texture=pathlib.Path(os.environ["VCLOTH_CHECK_TEXTURE"])
  shutil.copy(model,root)
  durty=pathlib.Path(os.environ["VCLOTH_DCT_SINGLE"])
  for answer in (7,6):
   shutil.copy(texture,root)
   time.sleep(.9)
   replay_command("DURTY", key_delay=.06)
   for title,value in [("Choose a grzy or Durty",durty),("Choose the clothing folder",root)]:
    d=waitfor(lambda t,k:k=="#32770" and t.startswith(title))
    time.sleep(.4)
    select_folder(d,value,title)
   post(waitfor(lambda t,k:k=="#32770" and t=="Import Durty clothing?"),0x111,6)
   d=waitfor(lambda t,k:k=="#32770" and t.startswith("Save a managed copy"))
   with (root/texture.name).open("ab") as f:f.write(b"changed after inspection")
   target=tmp/"checked"
   filename(d,target)
   d=waitfor(lambda t,k:k=="#32770" and t=="Import changed assets?")
   assert not target.exists()
   post(d,0x111,answer)
   time.sleep(1.3)
   assert target.exists()==(answer==6)
  garment=json.loads((target/"checked.vcloth").read_bytes())["items"][0]
  assert garment["durty_origin"]["changed_at_import"]==["Texture 00"]
  assert (target/garment["textures"][0]).read_bytes()==(root/texture.name).read_bytes()
  print("Windows changed-after-inspection detection, cancel rollback and confirmed copy passed")
  close_and_wait(p,h)
  sys.exit(0)
 if "--merge" in sys.argv or "--fit" in sys.argv:
  import shutil
  base=pathlib.Path(sandbox.name)
  source=base/"input"
  source.mkdir()
  sample=pathlib.Path(env["VCLOTH_SAMPLE"])
  slot="feet" if "--fit" in sys.argv else "jbib"
  if "--hat" in sys.argv:slot="p_head"
  if "--mask" in sys.argv:slot="berd"
  sample=sample.parent/slot
  patterns=("*p_head_000.ydd","*p_head_diff_000_a.ytd") if slot=="p_head" else (f"*{slot}_000_u.ydd",f"*{slot}_diff_000_a_uni.ytd")
  if "--combo" in sys.argv:
   sample=sample.parent/"task"
   patterns=("*task_049_u.ydd","*task_diff_049_a_uni.ytd")
  if "--zoom-lod" in sys.argv:
   shutil.copy(env["VCLOTH_LOD_SAMPLE"],source)
  else:
   for pattern in patterns:
    shutil.copy(next(sample.glob(pattern)),source)
  def mcp(tool_name,**args):
   req=dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name=tool_name,arguments=args))
   result=json.loads(subprocess.check_output([exe,"--mcp"],input=(json.dumps(req)+"\n").encode(),env=env))["result"]
   assert not result.get("isError"),str(result)[:200]
   return json.loads(result["content"][0]["text"])
  if "--repair-ids" in sys.argv:
   for asset in list(source.iterdir()):
    shutil.copy(asset,source/asset.name.replace("_000_","_003_"))
  if "--assign-collection" in sys.argv:
   for asset in list(source.iterdir()):
    shutil.copy(asset,source/asset.name.replace("_000_","_001_"))
  if "--variations" in sys.argv:
   shutil.copy(next(sample.glob("*jbib_diff_000_b_uni.ytd")),source)
  left,right=base/"left",base/"right"
  first,second=left/"pack.vcloth",right/"pack.vcloth"
  mcp("import_project",source=str(source),destination=str(left),gender="female",addon=True)
  mcp("edit_project",project=str(first),item=0,destination=str(right),tags=["second"])
  if "--model-slot" in sys.argv:
   shutil.copy(next(source.glob("*.ydd")),source/"model.ydd")
   shutil.copy(next(source.glob("*.ytd")),source/"diffuse.ytd")
   managed=base/"slots"
   report=mcp("import_durty_project",source=str(pathlib.Path(__file__).parent/"fixtures/keep-ids.dctproj"),root=str(source),destination=str(managed))
   assert report["migration"]["dummy_garments"]==1
   first=managed/"pack.vcloth"
  if "--channels" in sys.argv:
   import zlib,struct
   data=json.loads(first.read_bytes())
   for fmt,tag in [("Bc4",b"ATI1"),("Bc5",b"ATI2")]:
    data["items"][0]["build_ytd_encoding"]={"0":{"compression":fmt,"mip_levels":3,"dimensions":[128,128]}}
    first.write_text(json.dumps(data))
    out=base/fmt
    mcp("build_project",project=str(first),output=str(out),name="clothes")
    ytd,=out.rglob("*.ytd")
    content=zlib.decompress(ytd.read_bytes()[16:],-15)
    ptr=lambda pos:struct.unpack_from("<I",content,pos)[0]&0xfffffff
    desc=ptr(ptr(48))
    assert content[desc+88:desc+92]==tag and content[desc+93]==3
    assert struct.unpack_from("<HH",content,desc+80)==(128,128)
    print(fmt,"verified forced export format, dimensions and mip count in FiveM YTD")
   sys.exit(0)
  if "--search" in sys.argv:
   male=base/"male"
   mcp("edit_project",project=str(first),item=0,destination=str(male),gender="male",tags=["blue"])
   pair=base/"pair"
   mcp("merge_projects",project=str(right),other=str(male),destination=str(pair))
   first=pair/"pack.vcloth"
   if "--block" in sys.argv:
    triple=base/"triple"
    mcp("merge_projects",project=str(first),other=str(left),destination=str(triple))
    first=triple/"pack.vcloth"
    moved=base/"moved"
    report=mcp("bulk_edit_project",project=str(first),items=[2,0],move_to=1,destination=str(moved))
    def tag_order(path):
     return [i.get("tags",[]) for i in json.loads(path.read_bytes())["items"]]
    original=tag_order(first)
    expected=[original[1],original[0],original[2]]
    assert report["changed"]==1 and tag_order(moved/"pack.vcloth")==expected,(report,original)
    print("MCP grouped nonadjacent rows in project order")
  if "--paired-merge" in sys.argv:
   import zipfile
   archive=base/"first.zip"
   mcp("export_resource_zip",project=str(first),name="one",destination=str(archive),enhanced_folder=str(source))
   first=pathlib.Path(mcp("import_project_zip",source=str(archive),destination=str(left/"paired"))["project"])
   second=right/"two.zip"
   mcp("export_resource_zip",project=str(right/"pack.vcloth"),name="two",destination=str(second),enhanced_folder=str(source))
   archive.unlink()
  if "--grzy" in sys.argv:
   second=right/"grzy.json"
   second.write_text(json.dumps({"Addons":[{"Name":"Summer","Drawables":[{
    "Tags":["second"],"TypeName":"jbib","SexName":"female","Number":0,
    "FilePath":str(next(source.glob("*.ydd"))),
    "Textures":[{"FilePath":str(next(source.glob("*.ytd"))),"Number":0}]}]}]}))
  if "--durty" in sys.argv:
   second=right/"shirt.dctproj"
   shutil.copy(pathlib.Path(__file__).parent/"fixtures"/second.name,second)
   shutil.copy(next(source.glob("*.ydd")),source/"model.ydd")
   shutil.copy(next(source.glob("*.ytd")),source/"diffuse.ytd")
  if "--zip" in sys.argv:
   archive=right/"wardrobe.zip"
   mcp("export_project_zip",project=str(second),destination=str(archive))
   second=archive
  originals=[f.read_bytes() for f in (first,second)]
  def relaunch(path):
   global h,p
   assert u.PostMessageW(w.HWND(h),0x10,0,0)
   try:
    assert p.wait(timeout=25)==0
   except subprocess.TimeoutExpired:
    raise AssertionError(("Project relaunch blocked", windows()))
   p=subprocess.Popen([exe,path],startupinfo=startup,env=env)
   h=waitfor(lambda t,k:t=="vClothTool")
   time.sleep(1)
   assert not any(k=="#32770" for _,_,k in windows()),windows()
  if "--fit" in sys.argv:
   if "--mask" in sys.argv:
    hair=base/"hair"
    hair.mkdir()
    for pattern in ("*hair_000_u.ydd","*hair_000_u_1.ydd","*hair_diff_000_a_uni.ytd"):
     shutil.copy(next((sample.parent/"hair").glob(pattern)),hair)
    mcp("import_project",source=str(hair),destination=str(base/"styles"),gender="female",addon=True)
    pair=base/"outfit"
    mcp("merge_projects",project=str(first),other=str(base/"styles"),destination=str(pair))
    first=pair/"pack.vcloth"
   if "--batch" in sys.argv:
    pair=base/"pair"
    mcp("merge_projects",project=str(first),other=str(second),destination=str(pair))
    first=pair/"pack.vcloth"
   relaunch(first)
   def palette(query):
    replay_command(query, key_delay=.04)
    time.sleep(.75)
    assert p.poll() is None and not any(k=="#32770" for _,_,k in windows()),windows()
   if "--makeup-folder" in sys.argv:
    from makeup_fixture import create_overlays
    overlays=base/"overlays"
    create_overlays(overlays)
    artwork=base/"artwork"
    result=base/"result"
    def face_dialog(cmd,title,folder,target):
     replay_command(cmd, open_delay=.4, key_delay=.04)
     select_folder(waitfor(lambda t,k:k=="#32770" and t==title),folder,title)
     filename(waitfor(lambda t,k:k=="#32770" and t=="New output folder"),target)
     time.sleep(1)
     assert target.is_dir(),windows()
    face_dialog("EXTRACT MAKEUP FOLDER","Choose overlay YTD folder",overlays,artwork)
    assert len(list(artwork.glob("*.png")))==2
    overlays.rename(base/"offline")
    face_dialog("BUILD MAKEUP FOLDER","Choose editable makeup folder",artwork,result)
    assert (result/"fxmanifest.lua").is_file()
    for original in (base/"offline").glob("*.ytd"):
     assert original.read_bytes()==(result/"stream"/original.name).read_bytes()
    print("Desktop makeup extraction and offline two-overlay build passed")
    import io,zipfile
    from PIL import Image
    layers=base/"stacks"
    layers.mkdir()
    art=Image.new("RGBA",(64,64),(0,0,0,0))
    art.paste((200,60,20,255),(0,0,32,64))
    def make_stack(stem,opacity):
     with zipfile.ZipFile(layers/(stem+".vmakeup"),"w") as stack:
      stack.writestr("stack.json",json.dumps(dict(version=1,layers=[dict(name="paint",opacity=opacity,visible=True),dict(name="hidden",opacity=100,visible=False)])))
      for n,im in enumerate([art,Image.new("RGBA",art.size,(0,255,0,255))]):
       buf=io.BytesIO()
       im.save(buf,"PNG")
       stack.writestr(f"layers/{n}.png",buf.getvalue())
    stem="mp_fm_faov_eyebrowm_006"
    other="mp_fm_faov_eyebrowm_007"
    make_stack(stem,100)
    make_stack(other,50)
    shutil.copy(artwork/(stem+".ytd"),layers)
    output=base/"layersbuilt"
    face_dialog("BUILD MAKEUP FOLDER","Choose editable makeup folder",layers,output)
    extracted=base/"checked"
    assert mcp("makeup_folder",source=str(output),destination=str(extracted),action="extract")["count"]==2
    for keyname,size,alpha in [(stem,4,255),(other,64,128)]:
     im=Image.open(extracted/(keyname+".png")).convert("RGBA")
     assert im.size==(size,size),im.size
     pixel=im.getpixel((0,0))
     assert abs(pixel[3]-alpha)<6 and pixel[0]>pixel[1],pixel
     assert im.getpixel((size-1,0))[3]==0
    art.save(layers/(other+".png"))
    rejected=base/"conflict"
    try:mcp("makeup_folder",source=str(layers),destination=str(rejected),action="build")
    except AssertionError:assert not rejected.exists()
    else:raise AssertionError("Duplicate stack and PNG accepted")
    print("Layered batch preserved template dimensions, native dimensions, opacity and visibility. Ambiguous source rejected.")
    if "--png-only" in sys.argv:
     from makeup_fixture import verify_bc3
     standalone=base/"standalone"
     standalone.mkdir()
     name="mp_fm_faov_eyebrowm_006"
     artwork=Image.new("RGBA",(512,256),(70,10,20,0))
     artwork.paste((100,50,10,255),(0,0,256,256))
     artwork.save(standalone/(name+".png"))
     direct=base/"pngonly"
     face_dialog("BUILD MAKEUP FROM PNG FOLDER","Choose mp_fm_faov_ PNG folder",standalone,direct)
     ytd=direct/"stream"/(name+".ytd")
     verify_bc3(ytd)
     api=base/"apifaces"
     assert mcp("makeup_folder",source=str(standalone),destination=str(api),action="png_only")["count"]==1
     assert (api/"stream"/ytd.name).read_bytes()==ytd.read_bytes()
     print("PNG-only overlay, BC3 alpha, hash, mip levels and desktop/MCP match passed")
    close_and_wait(p,h)
    sys.exit(0)
   if "--batch-mask" in sys.argv:
    a=dict(model="prop_mask_flight",offset=[0.01,0.,0.])
    b=dict(model="prop_mask_scuba02",offset=[0.,0.02,0.])
    for idx,mask in enumerate([a,b]):
     dest=base/f"fitted{idx}"
     mcp("edit_project",project=str(first),item=idx,first_person_mask=mask,destination=str(dest))
     first=dest/"pack.vcloth"
    def masks(path):
     return [item.get("first_person_mask") for item in json.loads(path.read_bytes())["items"]]
    for action,expected in [("offset",[a,dict(b,offset=a["offset"])]),("both",[a,a]),("clear",[None,None])]:
     dest=base/action
     extra={} if action=="clear" else {"mask_source":0}
     mcp("bulk_edit_project",project=str(first),items=[0,1],mask_edit=action,destination=str(dest),**extra)
     assert masks(dest/"pack.vcloth")==expected
    relaunch(first)
    palette("MARK SEARCH RESULTS")
    palette("COPY MASK MODEL TO MARKED")
    palette("SAVE PROJECT")
    expected=[a,dict(b,model=a["model"])]
    assert masks(first)==expected,masks(first)
    palette("UNDO PROJECT EDIT")
    palette("SAVE PROJECT")
    assert masks(first)==[a,b]
    palette("REDO PROJECT EDIT")
    palette("SAVE PROJECT")
    assert masks(first)==expected
    out=base/"export-masks"
    mcp("build_project",project=str(first),output=str(out),name="visors")
    dest=base/"restored"
    mcp("import_project",source=str(next(out.rglob("fxmanifest.lua")).parent),destination=str(dest),gender="female",addon=True)
    assert masks(dest/"pack.vcloth")==expected,masks(dest/"pack.vcloth")
    print("Batch masks, independent offsets, undo, redo, MCP copy and clear, resource round trip passed")
    close_and_wait(p,h)
    sys.exit(0)
   if "--recover-ink" in sys.argv:
    from PIL import Image
    art=base/"wave.png"
    image=Image.new("RGBA",(128,128),(0,0,0,0))
    image.paste((10,15,30,255),(16,16,96,96))
    image.save(art)
    mixed=base/"sourceink"
    mcp("edit_tattoo",project=str(second),destination=str(mixed),png=str(art),name="wave",collection="waves",zone="LeftArm",female=True,shop_id=721,position=[.25,.75],cost=125)
    mcp("build_project",project=str(mixed),output=str(base),name="inkresource")
    resource=base/"inkresource"
    api=base/"api"
    assert mcp("edit_tattoo",project=str(first),folder=str(resource),destination=str(api))["added"]==1
    rejected=base/"rejected"
    try:mcp("edit_tattoo",project=str(api),folder=str(resource),destination=str(rejected))
    except AssertionError:assert not rejected.exists()
    else:raise AssertionError("Duplicate imported")
    palette("CREATE TATTOO")
    key(ord("F"))
    title="Choose tattoo PNG folder or FiveM resource"
    select_folder(waitfor(lambda t,k:k=="#32770" and t==title),resource,title)
    time.sleep(1)
    key(0x1b)
    time.sleep(.5)
    resource.rename(base/"offline")
    palette("SAVE PROJECT")
    for file in [first,api/"pack.vcloth"]:
     data=json.loads(file.read_bytes())
     assert len(data["items"])==1
     design,=data["tattoos"]
     spec=design["spec"]
     assert (spec["name"],spec["collection"],spec["female"],spec["zone"],spec["cost"],spec["shop_id"])==("wave","waves",True,"LeftArm",125,721),spec
     assert spec["position"]==[.25,.75]
     for attr in ("template","png"):assert (file.parent/design[attr]).is_file()
    palette("UNDO PROJECT EDIT")
    palette("SAVE PROJECT")
    assert not json.loads(first.read_bytes()).get("tattoos")
    palette("REDO PROJECT EDIT")
    palette("SAVE PROJECT")
    relaunch(first)
    mcp("build_project",project=str(first),output=str(base),name="restoredink")
    assert mcp("verify_resource",source=str(base/"restoredink"))["valid"]
    close_and_wait(p,h)
    print("Recovered registered tattoos without duplicate clothing, preserved placement, shop, offline assets, undo and redo")
    sys.exit(0)
   if "--ink-folder" in sys.argv:
    from PIL import Image
    source_ink=base/"designs"
    expected={"wave":(True,"LeftArm"),"star":(False,"RightLeg"),"sun":(False,"Torso")}
    for sub,name in [("Female/Left_Arm","wave"),("Male/Right-Leg","star"),("","sun")]:
     folder=source_ink/sub
     folder.mkdir(parents=True,exist_ok=True)
     im=Image.new("RGBA",(64,64),(0,0,0,0))
     im.paste((15,20,10,255),(10,10,55,55))
     im.save(folder/(name+".png"))
    rejected=base/"rejected"
    def reject():
     try:mcp("edit_tattoo",folder=str(source_ink),destination=str(rejected))
     except AssertionError:assert not rejected.exists()
     else:raise AssertionError("Invalid tattoo batch accepted")
    bad=source_ink/"zz.png"
    bad.write_bytes(b"invalid")
    reject()
    bad.unlink()
    duplicate=source_ink/"WAVE.png"
    shutil.copy(source_ink/"sun.png",duplicate)
    reject()
    duplicate.unlink()
    api=base/"ink_revision"
    assert mcp("edit_tattoo",destination=str(api),folder=str(source_ink),collection="waves",cost=125)["added"]==3
    palette("CREATE TATTOO")
    key(ord("F"))
    title="Choose tattoo PNG folder or FiveM resource"
    select_folder(waitfor(lambda t,k:k=="#32770" and t==title),source_ink,title)
    time.sleep(1)
    key(0x1b)
    time.sleep(.5)
    source_ink.rename(base/"offline_designs")
    palette("SAVE PROJECT")
    def check_folder(file):
     items=json.loads(file.read_bytes())["tattoos"]
     assert len(items)==3
     for d in items:
      spec=d["spec"]
      assert (spec["female"],spec["zone"])==expected[spec["name"]]
      if file!=first:assert spec["collection"]=="waves" and spec["cost"]==125
      for attr in ("png","template"):
       assert (file.parent/d[attr]).is_file()
    check_folder(first)
    check_folder(api/"pack.vcloth")
    palette("UNDO PROJECT EDIT")
    palette("SAVE PROJECT")
    assert not json.loads(first.read_bytes()).get("tattoos")
    palette("REDO PROJECT EDIT")
    palette("SAVE PROJECT")
    relaunch(first)
    check_folder(first)
    mcp("build_project",project=str(first),output=str(base),name="batchink")
    assert len(list((base/"batchink").rglob("*.ytd")))==3
    print("Tattoo folder, atomic rejection, gender and zone, offline save, undo, redo, reopen and three YTDs passed")
    close_and_wait(p,h)
    sys.exit(0)
   if "--auto-ink" in sys.argv:
    from PIL import Image
    art=base/"wave.png"
    image=Image.new("RGBA",(128,128),(0,0,0,0))
    image.paste((10,15,30,255),(16,16,96,96))
    image.save(art)
    reference=base/"autoink"
    mcp("edit_tattoo",destination=str(reference),name="wave",png=str(art))
    palette("CREATE TATTOO")
    key(ord("P"))
    filename(waitfor(lambda t,k:k=="#32770" and t=="Choose tattoo artwork"),art)
    time.sleep(1)
    key(ord("A"))
    time.sleep(1)
    key(0x1b)
    time.sleep(.6)
    palette("SAVE PROJECT")
    def verify_ink(path):
     tattoos=json.loads(path.read_bytes())["tattoos"]
     assert len(tattoos)==1,tattoos
     d=tattoos[0]
     assert d["spec"]["name"]=="wave" and d.get("entry",0)==0
     for field in ("png","template"):
      file=path.parent/d[field]
      assert file.is_file() and file.resolve().is_relative_to(path.parent.resolve())
     return (path.parent/d["template"]).read_bytes()
    assert verify_ink(first)==verify_ink(reference/"pack.vcloth")
    palette("UNDO PROJECT EDIT")
    palette("SAVE PROJECT")
    assert not json.loads(first.read_bytes()).get("tattoos")
    palette("REDO PROJECT EDIT")
    palette("SAVE PROJECT")
    art.unlink()
    relaunch(first)
    verify_ink(first)
    for proj,name in [(first,"mixedink"),(reference,"onlyink")]:
     mcp("build_project",project=str(proj),output=str(base),name=name)
     assert list((base/name).rglob("*.ytd"))
     assert "PED_OVERLAY_FILE" in (base/name/"fxmanifest.lua").read_text()
    print("Automatic tattoo YTD, Windows and MCP, save, undo, redo, offline reopen and both builds passed")
    close_and_wait(p,h)
    sys.exit(0)
   if "--first-diffuse" in sys.argv:
    from PIL import Image
    import zlib
    u.ShowWindow(h,4)
    time.sleep(.8)
    def viewport():
     return capture(h).crop((390,230,850,640)).tobytes()
    before=viewport()
    reference=None
    for fmt in ("png","jpg","dds"):
     art=base/("color."+fmt)
     Image.new("RGB",(256,256),(250,20,80)).save(art)
     rev=base/("image_"+fmt)
     mcp("edit_project",project=str(first),item=0,destination=str(rev),attach_texture=str(art))
     target=rev/json.loads((rev/"pack.vcloth").read_bytes())["items"][0]["textures"][0]
     assert b"accs_diff_000_a_uni"+bytes(1) in zlib.decompress(target.read_bytes()[16:],-15)
     if fmt=="png":reference=target.read_bytes()
     if fmt=="dds":assert target.read_bytes()==reference,"RGB DDS and PNG encoded different colors"
    replay_command("ADD TEXTURE VARIATIONS", open_delay=.4, key_delay=.04)
    filename(waitfor(lambda t,k:k=="#32770" and t=="Add texture variations"),base/"color.png")
    time.sleep(1.4)
    assert not any(k=="#32770" for _,_,k in windows()),windows()
    assert viewport()!=before
    (base/"color.png").unlink()
    palette("SAVE PROJECT")
    def saved():
     return json.loads(first.read_bytes())["items"][0]["textures"]
    assert (first.parent/saved()[0]).read_bytes()==reference
    palette("UNDO PROJECT EDIT")
    palette("SAVE PROJECT")
    assert not saved()
    palette("REDO PROJECT EDIT")
    palette("SAVE PROJECT")
    relaunch(first)
    out=base/"firstdiff"
    mcp("build_project",project=str(first),output=str(out),name="colors")
    assert next(out.rglob("*.ytd")).read_bytes()==reference
    print("First diffuse from PNG, JPEG and DDS, shader name, viewport, offline save, undo, redo and export passed")
    close_and_wait(p,h)
    sys.exit(0)
   if "--component-mask" in sys.argv:
    assert json.loads(first.read_bytes())["items"][0]["slot"]=="accs"
    palette("SET FIRST PERSON MASK MODEL")
    for ch in "VISOR":
     key(ord(ch))
     time.sleep(.06)
    key(0x0d)
    time.sleep(.5)
    palette("SAVE PROJECT")
    assigned=json.loads(first.read_bytes())["items"][0]["first_person_mask"]
    assert assigned["model"].lower()=="visor",assigned
    if "--stock-presets" in sys.argv:
     palette("SCUBA 3")
     palette("SAVE PROJECT")
     preset=json.loads(first.read_bytes())["items"][0]["first_person_mask"]
     assert preset["model"]=="prop_mask_scuba03",preset
     assert preset["offset"]==assigned["offset"]
     palette("UNDO PROJECT EDIT")
     palette("SAVE PROJECT")
     assert json.loads(first.read_bytes())["items"][0]["first_person_mask"]==assigned
     palette("REDO PROJECT EDIT")
     palette("SAVE PROJECT")
     assigned=preset
     print("Scuba preset, previous model restoration and redo passed")
    relaunch(first)
    palette("CLEAR FIRST PERSON MASK MODEL")
    palette("SAVE PROJECT")
    assert not json.loads(first.read_bytes())["items"][0].get("first_person_mask")
    palette("UNDO PROJECT EDIT")
    palette("SAVE PROJECT")
    out=base/"maskout"
    mcp("build_project",project=str(first),output=str(out),name="components")
    resource=next(out.rglob("first_person_components.meta")).parent
    imported=base/"reimported"
    mcp("import_project",source=str(resource),destination=str(imported),gender="female",addon=True)
    assert json.loads((imported/"pack.vcloth").read_bytes())["items"][0]["first_person_mask"]==assigned
    print("Undershirt stock model, save, reopen, clear, undo, FiveM build and reimport passed")
    close_and_wait(p,h)
    sys.exit(0)
   if "--review-options" in sys.argv:
    fixture=json.loads(first.read_bytes())
    switches=["Motorcycle helmet","Remove hat in vehicles"]
    fixture["items"][0]["durty_options"]=dict(switches=switches,reviewed=False)
    first.write_text(json.dumps(fixture),encoding="utf-8")
    relaunch(first)
    def verify_review(expected):
     palette("SAVE PROJECT")
     item=json.loads(first.read_bytes())["items"][0]
     assert item["durty_options"]==dict(switches=switches,reviewed=expected)
     assert item.get("behavior",{}).get("flags",0)==fixture["items"][0].get("behavior",{}).get("flags",0)
    palette("MARK DURTY SETTINGS REVIEWED")
    verify_review(True)
    palette("UNDO PROJECT EDIT")
    verify_review(False)
    palette("REDO PROJECT EDIT")
    verify_review(True)
    relaunch(first)
    palette("REOPEN DURTY SETTINGS REVIEW")
    verify_review(False)
    print("Durty review, save, undo, redo, reopen and unchanged flags passed")
    close_and_wait(p,h)
    sys.exit(0)
   if "--shared-maps" in sys.argv:
    u.ShowWindow(h,4)
    time.sleep(.9)
    maps=base/"maps"
    maps.mkdir()
    source_model=pathlib.Path(env["VCLOTH_LOD_SAMPLE"])
    ytd=next(source_model.parent.glob("*accs_diff_002_a*.ytd"))
    shutil.copy(ytd,maps/"shared.ytd")
    def viewport_bytes():
     return capture(h).crop((390,230,850,640)).tobytes()
    def choose_maps():
     replay_command("CHOOSE SHARED YTD FOLDER", open_delay=.4, key_delay=.04)
     title="Choose a shared YTD folder"
     d=waitfor(lambda t,k:k=="#32770" and t==title)
     select_folder(d,maps,title)
     time.sleep(1)
     assert p.poll() is None and not u.IsWindow(d),windows()
    initial=viewport_bytes()
    palette("HIGHLIGHT MISSING MAPS")
    marked=viewport_bytes()
    assert initial!=marked,"Unresolved shader was not highlighted"
    palette("HIGHLIGHT MISSING MAPS")
    assert viewport_bytes()==initial
    choose_maps()
    assert viewport_bytes()!=initial,"Matching external dictionary did not bind"
    shutil.copy(ytd,maps/"duplicate.ytd")
    choose_maps()
    assert viewport_bytes()==initial,"Ambiguous shared map was used"
    palette("CLEAR SHARED YTD FOLDER")
    assert viewport_bytes()==initial
    assert first.read_bytes()==originals[0]
    print("Missing material highlight, unique shared YTD, ambiguous names and clearing passed")
    if "--attach-shared" in sys.argv:
     (maps/"duplicate.ytd").unlink()
     choose_maps()
     rev=base/"attached"
     assert mcp("bulk_edit_project",project=str(first),destination=str(rev),shared_ytd_folder=str(maps),items=[0])["changed"]==1
     def attach(answer):
      replay_command("ATTACH SHARED YTD", key_delay=.04)
      d=waitfor(lambda t,k:k=="#32770" and t=="Attach shared textures?")
      post(d,0x111,answer)
      time.sleep(.9)
     attach(7)
     attach(6)
     palette("CLEAR SHARED YTD FOLDER")
     (maps/"shared.ytd").unlink()
     def textures(path):
      return mcp("inspect_project",project=str(path))["items"][0]["textures"]
     def verify_copy(path):
      saved=path.parent/textures(path)[0]
      assert saved.resolve().is_relative_to(path.parent.resolve()) and saved.read_bytes()==ytd.read_bytes()
     verify_copy(rev/"pack.vcloth")
     palette("SAVE PROJECT")
     verify_copy(first)
     palette("UNDO PROJECT EDIT")
     palette("SAVE PROJECT")
     assert not textures(first)
     palette("REDO PROJECT EDIT")
     palette("SAVE PROJECT")
     verify_copy(first)
     relaunch(first)
     out=base/"attached-build"
     mcp("build_project",project=str(first),output=str(out),name="attached")
     assert next(out.rglob("*.ytd")).read_bytes()==ytd.read_bytes()
     print("Shared YTD attachment, cancel, MCP, offline save, undo, redo, reopen and export passed")
     close_and_wait(p,h)
     sys.exit(0)
   if "--body-folder" in sys.argv:
    import zipfile
    body=base/"body-components"
    body.mkdir()
    body_sample=pathlib.Path(env["VCLOTH_SAMPLE"]).parent/"jbib"
    names=["jbib_000_u.ydd","jbib_001_u.ydd","jbib_diff_000_a_uni.ytd","jbib_diff_000_b_uni.ytd","jbib_diff_001_a_uni.ytd"]
    for name in names:
     shutil.copy(next(body_sample.glob("*"+name)),body/("mp_f_freemode_01^"+name))
    expected_textures=[[next(body.glob("*"+name)).read_bytes() for name in names[2:4]],[next(body.glob("*"+names[4])).read_bytes()]]
    u.ShowWindow(h,4)
    time.sleep(.8)
    def body_choose(command,title,path):
     replay_command(command, key_delay=.04)
     d=waitfor(lambda t,k:k=="#32770" and t==title)
     if path.is_dir():select_folder(d,path,title)
     else:filename(d,path)
     time.sleep(.9)
     assert p.poll() is None and not any(k=="#32770" for _,_,k in windows()),windows()
    def inspect_body_outfit(path):
     with zipfile.ZipFile(path) as archive:
      manifest=json.loads(archive.read("outfit.json"))
      assert len(manifest["bodies"])==2,manifest
      assert sorted(map(len,manifest["body_textures"].values()))==[1,2],manifest
      assert manifest["hidden_bodies"]==[1],manifest
      for index,expected in enumerate(expected_textures):
       assert [archive.read(name) for name in manifest["body_textures"][str(index)]]==expected
       assert manifest["body_choices"][str(index)]==0
    body_choose("ADD BODY FOLDER","Choose a body component folder",body)
    preset=base/"body.voutfit"
    body_choose("SAVE OUTFIT","Save As",preset)
    inspect_body_outfit(preset)
    body.rename(base/"body-components-offline")
    relaunch(first)
    u.ShowWindow(h,4)
    time.sleep(.8)
    body_choose("LOAD OUTFIT","Open",preset)
    reopened=base/"body-reopened.voutfit"
    body_choose("SAVE OUTFIT","Save As",reopened)
    inspect_body_outfit(reopened)
    print("Body folder variants and textures survived outfit save and offline restart")
   if "--outfit-look" in sys.argv:
    import zipfile
    u.ShowWindow(h,4)
    time.sleep(.8)
    def choose(command,title,path):
     replay_command(command, key_delay=.04)
     d=waitfor(lambda t,k:k=="#32770" and t==title)
     filename(d,path)
     time.sleep(.9)
     assert p.poll() is None and not any(k=="#32770" for _,_,k in windows()),windows()
    def image():
     return capture(h).crop((390,230,850,640)).tobytes()
    hdr=base/"light.hdr"
    hdr.write_bytes(b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 2 +X 4\n"+bytes([200,60,20,129])*8)
    palette("CLAY PREVIEW")
    choose("LOAD HDR LIGHTING","Choose a 2:1 environment panorama",hdr)
    preset=base/"studio.voutfit"
    expected=image()
    choose("SAVE OUTFIT","Save As",preset)
    with zipfile.ZipFile(preset) as archive:
     look=json.loads(archive.read("outfit.json"))["appearance"]
     assert look["render_mode"]=="Clay" and look["lighting"]["panorama"][0]==4
    hdr.unlink()
    relaunch(first)
    u.ShowWindow(h,4)
    time.sleep(.8)
    assert image()!=expected
    choose("LOAD OUTFIT","Open",preset)
    for _ in range(40):
     if image()==expected:break
     time.sleep(.1)
    assert image()==expected,"Saved HDR and shading did not reproduce the viewport"
    print("Reopened identical outfit after app restart and removal of the original HDR")
   if "--zoom-lod" in sys.argv:
    u.ShowWindow(h,4)
    time.sleep(1)
    def pixels():
     return capture(h).crop((390,230,850,640)).tobytes()
    original=pixels()
    point=w.POINT(610,420)
    u.ClientToScreen(h,c.byref(point))
    xy=(point.x&65535)|((point.y&65535)<<16)
    for _ in range(9):
     post(h,0x20a,(-120&65535)<<16,xy)
     time.sleep(.35)
    time.sleep(.8)
    assert pixels()!=original,"Zoom did not change the view"
    palette("RESET CAMERA")
    time.sleep(.8)
    assert pixels()==original,"Zoom reset did not restore original detail"
    close_and_wait(p,h)
    print("Native wheel zoom and reset restored the original multi-LOD preview")
    sys.exit(0)
   if "--mask" in sys.argv:
    u.ShowWindow(h,4)
    time.sleep(1)
    def viewport():
     return capture(h).crop((320,210,930,700)).tobytes()
    mask=viewport()
    palette("TRY WITH HAIR")
    normal=viewport()
    assert normal!=mask,"Adding hair had no effect"
    palette("HIDE HAIR WITH MASK")
    hidden=viewport()
    assert hidden!=normal,"Hair alternate had no effect"
    palette("KEEP HAIR WITH MASK")
    assert viewport()==normal,"Base hair did not return"
    palette("HIDE HAIR WITH MASK")
    assert viewport()==hidden,"Alternate preview changed"
    palette("SAVE PROJECT")
    items=json.loads(first.read_bytes())["items"]
    assert "hides-hair" in items[0]["tags"] and len(items[1]["alternates"])==1
    out=base/"export"
    mcp("build_project",project=str(first),output=str(out),name="masktest")
    manifest,=out.rglob("fxmanifest.lua")
    assert "ALTERNATE_VARIATIONS_FILE" in manifest.read_text()
    import xml.etree.ElementTree as ET
    xml,=out.rglob("pedalternativevariations_*.meta")
    ped,=ET.parse(xml).findall("./peds/Item")
    assert ped.findtext("name")=="mp_f_freemode_01"
    switch,=ped.findall("./switches/Item")
    trigger,=switch.findall("./sourceAssets/Item")
    assert [switch.find(k).get("value") for k in ("component","index","alt")]==["2","0","1"]
    assert [trigger.find(k).get("value") for k in ("component","index")]==["1","0"]
    print("Real mask, hair and alternate rendered, toggled twice, saved and exported with matching switch XML")
    close_and_wait(p,h)
    sys.exit(0)
   if "--heel-view" in sys.argv:
    from PIL import ImageChops
    u.ShowWindow(h,4)
    time.sleep(1)
    def viewport():
     return capture(h).crop((320,210,930,700))
    palette("PIN FLOOR")
    original=viewport()
    palette("INCREASE HEEL")
    raised=viewport()
    palette("UNDO")
    restored=viewport()
    palette("DECREASE HEEL")
    lowered=viewport()
    assert original.tobytes()==restored.tobytes(),"Undo changed the reference view"
    for name,im in [("raised",raised),("lowered",lowered)]:
     diff=ImageChops.difference(original,im)
     changed=sum(ImageChops.lighter(ImageChops.lighter(*diff.split()[:2]),diff.split()[2]).histogram()[5:])
     assert changed>100,(name,changed)
     print(name,changed,"changed viewport pixels")
    assert raised.tobytes()!=lowered.tobytes()
    palette("UNDO")
    assert viewport().tobytes()==original.tobytes()
    palette("SAVE PROJECT")
    close_and_wait(p,h)
    print("Signed heel preview and exact Undo passed")
    sys.exit(0)
   if "--signed" in sys.argv:
    def signed_fit(path,value):
     tags=json.loads(path.read_bytes())["items"][0]["tags"]
     assert [tag for tag in tags if tag.startswith("high-heels:")]==["high-heels:"+value],tags
    palette("DECREASE HEEL")
    palette("DECREASE HEEL")
    palette("SAVE PROJECT")
    signed_fit(first,"-0.02")
    palette("UNDO")
    palette("SAVE PROJECT")
    signed_fit(first,"-0.01")
    relaunch(first)
    palette("DECREASE HEEL")
    palette("SAVE PROJECT")
    signed_fit(first,"-0.02")
    print("Heel decreases below zero, Undo and Windows reopen passed")
    batch=base/"signed"
    mcp("bulk_edit_project",project=str(first),destination=str(batch),items=[0],fitting={"heel_height":-3.0})
    for path,amount in [(first,"-0.02"),(batch/"pack.vcloth","-3")]:
     signed_fit(path,amount)
     out=base/("build"+amount)
     mcp("build_project",project=str(path),output=str(out),name="shoes")
     manifest,=out.rglob("fxmanifest.lua")
     recovered=base/("recovered"+amount)
     mcp("import_project",source=str(manifest.parent),destination=str(recovered),gender="female",addon=True)
     signed_fit(recovered/"pack.vcloth",amount)
     print("Recovered heel height",amount,"from FiveM output")
    close_and_wait(p,h)
    sys.exit(0)
   palette("PIN FLOOR")
   for _ in range(2):palette("INCREASE HAIR" if slot=="p_head" else "INCREASE HEEL")
   palette("SAVE PROJECT")
   def check_fit(value):
    tags=json.loads(first.read_bytes())["items"][0]["tags"]
    assert ("hair-scale:" if slot=="p_head" else "high-heels:")+value in tags,tags
   check_fit("0.02")
   if "--batch" in sys.argv:
    palette("MARK SEARCH RESULTS")
    palette("COPY FIT TO MARKED")
    palette("SAVE PROJECT")
    def verify_copy(copied):
     other=json.loads(first.read_bytes())["items"][1]["tags"]
     assert "second" in other and ((("hair-scale:" if slot=="p_head" else "high-heels:")+"0.02") in other)==copied,other
    verify_copy(True)
    palette("UNDO")
    palette("SAVE PROJECT")
    check_fit("0.02")
    verify_copy(False)
    print("Copy fit to marked preserved tags and undid as one edit")
   palette("UNDO")
   palette("SAVE PROJECT")
   check_fit("0.01")
   relaunch(first)
   check_fit("0.01")
   close_and_wait(p,h)
   print(slot,"fitting, hundredth precision, undo, save and reopen passed")
   sys.exit(0)
  relaunch(first)
  def choose():
   replay_command("MERGE PROJECTS", key_delay=.05)
   return waitfor(lambda t,k:k=="#32770" and t=="Choose the project to add")
  if "--marked-build" in sys.argv:
   def command(query):
    replay_command(query, key_delay=.04)
    time.sleep(.7)
   if "--repair-ids" in sys.argv:
    def rows(path):
     return [(i["index"],i.get("reserved_drawable",False)) for i in json.loads(path.read_bytes())["items"]]
    if "--resolve-ids" in sys.argv:
     data=json.loads(first.read_bytes())
     data["items"].append(dict(data["items"][0],tags=["copy"]))
     first.write_text(json.dumps(data),encoding="utf-8")
     initial=[(0,False),(3,False),(0,False)]
     repaired=[(0,False),(1,False),(3,False)]
     relaunch(first)
     revision=base/"resolved"
     result=mcp("reserve_slots",project=str(first),destination=str(revision),resolve_ids_from=2)
     assert result["changes"]==[[2,0,1]] and result["item"]==1 and result["gaps"]==1,result
     assert rows(revision/"pack.vcloth")==repaired
     for answer in (7,6):
      command("RESOLVE SOURCE IDS")
      dlg=waitfor(lambda t,k:k=="#32770" and t=="Resolve source IDs?")
      post(dlg,0x111,answer)
      time.sleep(.8)
      command("SAVE PROJECT")
      assert rows(first)==(initial if answer==7 else repaired),rows(first)
     assert "copy" in json.loads(first.read_bytes())["items"][1]["tags"]
     command("UNDO PROJECT EDIT")
     command("SAVE PROJECT")
     assert rows(first)==initial
     command("REDO PROJECT EDIT")
     command("SAVE PROJECT")
     relaunch(first)
     assert rows(first)==repaired
     fill=base/"filled"
     assert mcp("reserve_slots",project=str(first),destination=str(fill),fill_missing_from=0)["inserted"]==1
     mcp("build_project",project=str(fill),output=str(base),name="repaired")
     out=base/"repaired"/"stream"
     assert len(list(out.rglob("*.ydd")))==4
     assert next(out.rglob("*jbib_003_u.ydd")).read_bytes()==next(source.glob("*jbib_003_u.ydd")).read_bytes()
     print("Scoped source ID repair, cancellation, undo, redo, gap fill and export passed")
     close_and_wait(p,h)
     sys.exit(0)
    before=[(0,False),(3,False)]
    after=[(0,False),(1,True),(2,True),(3,False)]
    assert rows(first)==before
    revision=base/"repaired"
    result=mcp("reserve_slots",project=str(first),destination=str(revision),fill_missing_from=1)
    assert result["inserted"]==2 and result["item"]==3,result
    assert rows(revision/"pack.vcloth")==after and rows(first)==before
    mcp("build_project",project=str(revision),name="gaptest",output=str(base))
    mcp("export_catalog",project=str(revision),name="gaptest",destination=str(base/"gapcatalog"))
    catalog=json.loads((base/"gapcatalog"/"catalog.json").read_bytes())
    assert [row["drawable"] for row in catalog]==[0,1,2,3]
    assert [row["reserved"] for row in catalog]==[False,True,True,False]
    assert [bool(row["variations"]) for row in catalog]==[True,False,False,True]
    out=base/"gaptest"/"stream"
    assert len(list(out.rglob("*.ydd")))==4
    assert next(out.rglob("*jbib_003_u.ydd")).read_bytes()==next(source.glob("*jbib_003_u.ydd")).read_bytes()
    print("MCP repair preserved drawable 003 and both placeholders")
    command("FILL MISSING DRAWABLE IDS")
    dlg=waitfor(lambda t,k:k=="#32770" and t=="Fill missing drawable IDs?")
    post(dlg,0x111,6)
    time.sleep(1.5)
    command("SAVE PROJECT")
    assert rows(first)==after,rows(first)
    command("UNDO")
    command("SAVE PROJECT")
    assert rows(first)==before,rows(first)
    command("REDO")
    command("SAVE PROJECT")
    relaunch(first)
    assert rows(first)==after
    close_and_wait(p,h)
    print("Native repair, undo, redo and reopen passed")
    sys.exit(0)
   if "--assign-collection" in sys.argv:
    def names():
     command("SAVE PROJECT")
     return [i.get("collection","") for i in json.loads(first.read_bytes())["items"]]
    def type_name(name,finish=13):
     for ch in name:
      key(ord(ch))
      time.sleep(.07)
     key(finish)
     time.sleep(.6)
    command("SET GARMENT COLLECTION")
    type_name("JACKETS")
    assert names()==["jackets",""],first.read_text()[:500]
    command("MARK SEARCH RESULTS")
    command("SET MARKED COLLECTION")
    type_name("WINTER")
    assert names()==["winter","winter"],first.read_text()[:500]
    command("UNDO")
    assert names()==["jackets",""]
    command("SET GARMENT COLLECTION")
    type_name("BAD",27)
    assert names()==["jackets",""]
    relaunch(first)
    assert names()==["jackets",""]
    close_and_wait(p,h)
    print("Native collection typing, mark, undo, cancel, save and reopen passed")
    sys.exit(0)
   if "--ink-details" in sys.argv:
    from makeup_fixture import create_ink
    root=base
    ink_png,ink_ytd=create_ink(root)
    first=pathlib.Path(mcp("edit_tattoo",destination=str(root/"inks"),png=str(ink_png),template=str(ink_ytd),name="wave")["project"])
    relaunch(first)
    before=json.loads(first.read_bytes())["tattoos"][0]["spec"]
    command("EDIT TATTOO DETAILS")
    key(ord("X"))
    key(0x1b)
    time.sleep(.4)
    command("EDIT TATTOO DETAILS")
    for i,value in enumerate(["STAR","SUMMER","711","325"]):
     if i:key(9)
     if i==3:
      for _ in range(2):key(8)
     for ch in value:
      key(ord(ch))
      time.sleep(.06)
    key(13)
    time.sleep(.6)
    command("SAVE PROJECT")
    after=json.loads(first.read_bytes())["tattoos"][0]["spec"]
    assert after["name"].lower()=="star" and after["collection"].lower()=="summer" and after["shop_id"]==711 and after["cost"]==325,after
    command("UNDO")
    command("SAVE PROJECT")
    assert json.loads(first.read_bytes())["tattoos"][0]["spec"]==before
    command("REDO")
    command("SAVE PROJECT")
    relaunch(first)
    mcp("build_project",project=str(first),output=str(root),name="design")
    import xml.etree.ElementTree as ET
    item=ET.parse(root/"design/shop_tattoo.meta").find(".//Item")
    assert item.find("id").get("value")=="711" and item.find("cost").get("value")=="325"
    assert item.findtext("collection").lower()=="summer" and item.findtext("preset").lower()=="star"
    print("Tattoo details cancel, edit, save, undo, redo, reopen and export passed")
    close_and_wait(p,h)
    sys.exit(0)
   if "--model-slot" in sys.argv:
    import zlib,struct
    def check_blank(path):
     packed=path.read_bytes()
     data=zlib.decompress(packed[16:],-15)
     flags=struct.unpack_from("<I",packed,8)[0]
     fields=[(4,1),(5,3),(7,15),(11,63),(17,127),(24,1),(25,1),(26,1),(27,1)]
     system=sum(((flags>>shift)&mask)*(512<<((flags&15)+8-i)) for i,(shift,mask) in enumerate(fields))
     word=lambda i:struct.unpack_from("<I",data,i)[0]
     ptr=lambda i:(word(i)&0xfffffff)+(system if word(i)>>28==6 else 0)
     entries=lambda i:[ptr(ptr(i)+8*k) for k in range(word(i+8)&65535)]
     seen=0
     for draw in entries(48):
      for level in range(4):
       lod=ptr(draw+80+level*8)
       if not lod:continue
       for model in entries(lod):
        for geo in entries(model+8):
         buf=ptr(geo+56)
         size=word(buf+8)*2
         start=ptr(buf+16)
         assert size>0 and start+size<=len(data) and not any(data[start:start+size])
         seen+=1
     assert seen
     print("Verified blank triangle buffers",seen)
    def items():
     return json.loads(first.read_bytes())["items"]
    assert items()[1]["behavior"]["flags"]==513
    check_blank(first.parent/items()[0]["model"])
    real=(first.parent/items()[1]["model"]).read_bytes()
    def confirm(action):
     if action:command(action)
     else:key(0x2e)
     d=waitfor(lambda t,k:k=="#32770" and t=="Reserve drawable ID?")
     post(d,0x111,6)
     time.sleep(1)
    assert json.loads(first.read_bytes())["keep_ids_on_remove"]
    command("TOGGLE KEEP IDS ON REMOVE")
    command("SAVE PROJECT")
    assert not json.loads(first.read_bytes()).get("keep_ids_on_remove")
    command("UNDO")
    command("SAVE PROJECT")
    assert json.loads(first.read_bytes())["keep_ids_on_remove"]
    confirm("RESERVE NEW DRAWABLE ID")
    command("SAVE PROJECT")
    assert len(items())==3,items()
    assert [r.get("reserved_drawable",False) for r in items()]==[True,False,True]
    command("UNDO")
    command("SAVE PROJECT")
    assert len(items())==2
    command("REDO")
    command("SAVE PROJECT")
    relaunch(first)
    out=base/"slot-out"
    mcp("build_project",project=str(first),output=str(out),name="slots")
    stream=next(out.rglob("stream"))
    check_blank(next(stream.glob("*jbib_000_u.ydd")))
    assert next(stream.glob("*jbib_001_u.ydd")).read_bytes()==real
    check_blank(next(stream.glob("*jbib_002_u.ydd")))
    replacement=base/"refilled"
    mcp("edit_project",project=str(first),destination=str(replacement),item=0,replace_model=str(source/"model.ydd"))
    row=json.loads((replacement/"pack.vcloth").read_bytes())["items"][0]
    assert not row.get("reserved_drawable")
    assert (replacement/row["model"]).read_bytes()==real
    u.ShowWindow(h,4)
    time.sleep(.8)
    before=items()
    for msg,flag in [(512,0),(513,1),(514,0)]:
     post(h,msg,flag,123+(370<<16))
     time.sleep(.12)
    time.sleep(.5)
    assert json.loads(first.read_bytes())["keep_ids_on_remove"]
    command("SET TEXTURE SHOP PRICE")
    for digit in "375":
     key(ord(digit))
     time.sleep(.1)
    key(0x0d)
    time.sleep(.5)
    command("SAVE PROJECT")
    import xml.etree.ElementTree as ET
    priced=items()
    assert ET.fromstring(priced[1]["shop_entries"]["0"]).find("cost").get("value")=="375"
    assert priced[0]==before[0] and priced[2]==before[2]
    command("ASSIGN TEXTURE STORE")
    for ch in "CASINO":
     key(ord(ch))
     time.sleep(.06)
    key(0x0d)
    time.sleep(.5)
    command("SAVE PROJECT")
    stored=ET.fromstring(items()[1]["shop_entries"]["0"])
    assert stored.findtext("eShopEnum")=="CLO_SHOP_CASINO"
    assert stored.find("cost").get("value")=="375"
    previous=items()
    command("EDIT SHOP RESTRICTIONS")
    for ch in "ALLOW TIES":
     key(ord(ch))
     time.sleep(.06)
    key(0x0d)
    time.sleep(.5)
    command("SAVE PROJECT")
    record=ET.fromstring(items()[1]["shop_entries"]["0"])
    assert [r.text for r in record.findall("restrictionTags/Item")]==["ALLOW_TIES"]
    assert record.findtext("eShopEnum")=="CLO_SHOP_CASINO"
    command("UNDO")
    command("SAVE PROJECT")
    assert items()==previous
    print("Shop restriction selection, save and undo passed")
    command("UNDO")
    command("SAVE PROJECT")
    assert items()==priced
    print("Store assignment, price retention and undo passed")
    command("UNDO")
    command("SAVE PROJECT")
    assert items()==before
    print("Shop price creation, save and undo passed")
    assert before[1]["behavior"]["pending_durty_audio"]==42
    command("MARK MATCHING DURTY AUDIO PRESETS")
    command("SWEATER")
    command("SAVE PROJECT")
    assigned=items()
    assert assigned[1]["behavior"]["audio"]=="cloth_upper_sweater",assigned[1]
    assert "pending_durty_audio" not in assigned[1]["behavior"]
    assert assigned[0]==before[0] and assigned[2]==before[2]
    command("UNDO")
    command("SAVE PROJECT")
    assert items()==before
    print("Durty pending preset, matching assignment, save and undo passed")
    confirm(None)
    command("SAVE PROJECT")
    cleared=items()
    assert all(r.get("reserved_drawable") for r in cleared)
    assert len(cleared)==3 and cleared[1]["textures"]==[] and cleared[1]["index"]==before[1]["index"]
    assert cleared[0]==before[0] and cleared[2]==before[2]
    check_blank(first.parent/cleared[1]["model"])
    command("UNDO")
    command("SAVE PROJECT")
    assert items()==before
    assert json.loads(first.read_bytes())["fill_reserved_ids"]
    incoming=base/"incoming"
    incoming.mkdir()
    sex=before[0]["gender"][0]
    other="m" if sex=="f" else "f"
    for gender,num in [(sex,5),(sex,6),(other,7)]:
     prefix=f"mp_{gender}_freemode_01^jbib"
     shutil.copy(source/"model.ydd",incoming/f"{prefix}_{num:03}_u.ydd")
     shutil.copy(source/"diffuse.ytd",incoming/f"{prefix}_diff_{num:03}_a_uni.ytd")
    command("IMPORT FOLDER")
    select_folder(waitfor(lambda t,k:k=="#32770"),incoming,"")
    time.sleep(1)
    command("SAVE PROJECT")
    filled=items()
    assert len(filled)==4 and filled[1]==before[1],filled
    assert [filled[j]["index"] for j in (0,2,3)]==[5,6,7],filled
    assert filled[3]["gender"]!=filled[0]["gender"]
    command("MARK SEARCH RESULTS")
    command("CLEAR MARKED GARMENTS AND KEEP IDS")
    d=waitfor(lambda t,k:k=="#32770" and t=="Reserve marked IDs?")
    post(d,0x111,6)
    time.sleep(1)
    command("SAVE PROJECT")
    blank=items()
    assert len(blank)==len(filled) and all(i["reserved_drawable"] and not i["textures"] for i in blank)
    assert [(r["gender"],r["slot"],r["index"]) for r in blank]==[(r["gender"],r["slot"],r["index"]) for r in filled]
    command("UNDO")
    command("SAVE PROJECT")
    assert items()==filled
    print("Marked clear preserved four IDs and Undo restored all garments")
    assert all(not r.get("reserved_drawable") for r in filled)
    command("UNDO")
    command("SAVE PROJECT")
    assert items()==before
    print("Durty import preference, two reserved IDs, gender isolation, append and undo passed")
    print("Durty dummy, reserve, clear, Undo, Redo, offline reopen, FiveM IDs and replacement passed")
    close_and_wait(p,h)
    sys.exit(0)
   if "--reserve" in sys.argv:
    def slots():
     return json.loads(first.read_bytes())["items"][0]["textures"]
    before=slots()
    assert len(before)==2
    command("SET TEXTURE SHOP PRICE")
    for digit in "815":
     key(ord(digit))
     time.sleep(.08)
    key(13)
    time.sleep(.5)
    command("SAVE PROJECT")
    def entries():
     return json.loads(first.read_bytes())["items"][0]["shop_entries"]
    original=entries()
    assert list(original)==["0"]
    command("COPY SHOP TO ALL VARIATIONS")
    dlg=waitfor(lambda t,k:k=="#32770" and t=="Copy shop settings?")
    post(dlg,0x111,6)
    time.sleep(.8)
    command("SAVE PROJECT")
    import xml.etree.ElementTree as ET
    records=[ET.fromstring(xml) for xml in entries().values()]
    assert len(records)==2 and all(r.find("cost").get("value")=="815" for r in records)
    assert len({r.findtext("uniqueNameHash") for r in records})==2
    command("UNDO")
    command("SAVE PROJECT")
    assert entries()==original
    print("GPUI shop copy preserved distinct IDs and one Undo restored the original entries")
    command("CLEAR TEXTURE AND KEEP SLOT")
    command("SAVE PROJECT")
    cleared=slots()
    assert cleared[0]!=before[0] and cleared[1:]==before[1:],cleared
    command("UNDO")
    command("SAVE PROJECT")
    assert slots()==before,(slots(),before)
    command("REDO")
    command("RESERVE NEW TEXTURE SLOT")
    command("SAVE PROJECT")
    after=slots()
    assert len(after)==3 and after[1]==before[1],after
    relaunch(first)
    assert slots()==after
    out=base/"reserved-output"
    mcp("build_project",project=str(first),output=str(out),name="reserve")
    a,b,cslot=[next(out.rglob("*_diff_000_"+letter+"_uni.ytd")) for letter in "abc"]
    assert b.read_bytes()==next(source.glob("*_b_uni.ytd")).read_bytes()
    assert a.read_bytes()==cslot.read_bytes()
    def current():
     return json.loads(first.read_bytes())["items"][0]
    assert current()["reserved_textures"]==[0,2]
    command("TOGGLE FILL RESERVED IDS ON IMPORT")
    command("SAVE PROJECT")
    assert json.loads(first.read_bytes())["fill_reserved_ids"]
    relaunch(first)
    original=next(source.glob("*_a_uni.ytd"))
    command("ADD TEXTURE VARIATIONS")
    filename(waitfor(lambda t,k:k=="#32770" and t=="Add texture variations"),original)
    time.sleep(1.5)
    command("SAVE PROJECT")
    assert current()["reserved_textures"]==[2],current()
    assert len(slots())==3 and slots()[1:]==after[1:]
    assert (first.parent/slots()[0]).read_bytes()==original.read_bytes()
    revised=base/"filled"
    mcp("edit_project",project=str(first),destination=str(revised),item=0,attach_texture=str(original))
    row=json.loads((revised/"pack.vcloth").read_bytes())["items"][0]
    assert not row.get("reserved_textures") and len(row["textures"])==3
    assert (revised/row["textures"][2]).read_bytes()==original.read_bytes()
    assert (revised/row["textures"][1]).read_bytes()==b.read_bytes()
    command("UNDO")
    command("SAVE PROJECT")
    assert current()["reserved_textures"]==[0,2] and slots()==after
    print("Desktop filled A, MCP filled C, B unchanged and Undo restored both reservations")
    close_and_wait(p,h)
    print("Reserved slots A and C, Undo, Redo, save and reopen, original B bytes verified")
    sys.exit(0)
   if "--channel-buttons" in sys.argv:
    import zlib,struct
    u.ShowWindow(h,4)
    time.sleep(.8)
    def click(x,y):
     for msg,flag in [(512,0),(513,1),(514,0)]:
      post(h,msg,flag,x+(y<<16))
      time.sleep(.1)
     time.sleep(.4)
    click(1010,180)
    click(1050,630)
    point=w.POINT(1100,600)
    u.ClientToScreen(h,c.byref(point))
    for _ in range(4):
     post(h,522,(-120&65535)<<16,(point.x&65535)+((point.y&65535)<<16))
     time.sleep(.2)
    for fmt,x,tag in [("Bc4",1010,b"ATI1"),("Bc5",1120,b"ATI2")]:
     click(x,542)
     command("SAVE PROJECT")
     item=json.loads(first.read_bytes())["items"][0]
     assert item.get("build_ytd_encoding",{}).get("0",{}).get("compression")==fmt,item
     assert "1" not in item["build_ytd_encoding"]
     print(fmt,"selected by mouse and saved on variation 1 only")
     out=base/fmt
     mcp("build_project",project=str(first),output=str(out),name="clothes")
     ytd,=out.rglob("*_a_uni.ytd")
     content=zlib.decompress(ytd.read_bytes()[16:],-15)
     ptr=lambda pos:struct.unpack_from("<I",content,pos)[0]&0xfffffff
     desc=ptr(ptr(48))
     assert content[desc+88:desc+92]==tag
     print(fmt,"saved setting reproduced by FiveM export")
    relaunch(first)
    command("SAVE PROJECT")
    assert json.loads(first.read_bytes())["items"][0]["build_ytd_encoding"]["0"]["compression"]=="Bc5"
    close_and_wait(p,h)
    print("BC5 persisted across Windows relaunch")
    sys.exit(0)
   if "--combo" in sys.argv:
    if os.environ.get("VCLOTH_TEST_DESKTOP","").startswith("vcloth-test-"):
     u.ShowWindow(h,4)
    def assets():
     return json.loads(first.read_bytes())["items"][0]
    before=assets()
    previous_outputs=optimisation_outputs(first)
    command("OPTIMISE YDD AND YTD TEXTURES TOGETHER")
    batch_review(True)
    dest=await_optimisation(first,previous_outputs,report=False)
    time.sleep(1)
    command("SAVE PROJECT")
    after=assets()
    assert before["textures"]!=after["textures"],(before,after)
    import zlib,struct
    def read_asset(path):
     packed=path.read_bytes()
     return zlib.decompress(packed[16:],-15)
    def ptr(data,offset):
     return struct.unpack_from("<I",data,offset)[0]&0xfffffff
    def size(data,desc):
     return struct.unpack_from("<HH",data,desc+80)
    model=read_asset(next(dest.rglob("*.ydd")))
    orig=read_asset(next(source.glob("*.ydd")))
    draw=ptr(model,ptr(model,48))
    table=ptr(model,ptr(model,ptr(model,draw+16)+8)+48)
    large=ptr(model,table+8)
    assert size(orig,large)==(2048,1024)
    assert size(model,large)==(1024,512)
    packed=next(source.glob("*.ydd")).read_bytes()
    flags=struct.unpack_from("<I",packed,8)[0]
    fields=[(4,1),(5,3),(7,15),(11,63),(17,127),(24,1),(25,1),(26,1),(27,1)]
    system=sum(((flags>>shift)&mask)*(512<<((flags&15)+8-i)) for i,(shift,mask) in enumerate(fields))
    neighbor=system+ptr(orig,ptr(orig,table)+112)
    assert neighbor<len(orig)-4096 and model[neighbor:]==orig[neighbor:]
    ytd=read_asset(next(dest.rglob("*.ytd")))
    assert size(ytd,ptr(ytd,ptr(ytd,48)))==(1024,1024)
    assert before["model"]!=after["model"]
    print("YDD 1024x512 and YTD 1024x1024, adjacent texture bytes unchanged")
    command("UNDO")
    command("SAVE PROJECT")
    assert assets()==before
    close_and_wait(p,h)
    print("Optimized real resources, saved new paths and restored originals with one Undo")
    sys.exit(0)
   if "--block" in sys.argv:
    command("FIND GARMENT")
    for ch in "FEMALE":
     key(ord(ch))
     time.sleep(.06)
    time.sleep(.4)
    command("MARK SEARCH RESULTS")
    command("MOVE MARKED GARMENTS TO POSITION")
    key(ord("2"))
    time.sleep(.2)
    key(0x0d)
    time.sleep(.8)
    command("SAVE PROJECT")
    assert tag_order(first)==expected,(original,expected,tag_order(first))
    command("UNDO")
    command("SAVE PROJECT")
    assert tag_order(first)==original
    close_and_wait(p,h)
    print("Desktop grouped filtered marks and Undo restored all three rows")
    sys.exit(0)
   if "--move" in sys.argv:
    u.ShowWindow(h,4)
    time.sleep(1)
    def order():
     return [i["gender"] for i in json.loads(first.read_bytes())["items"]]
    before=order()
    assert len(set(before))==len(before)==2
    command("MOVE GARMENT TO POSITION")
    key(ord("2"))
    time.sleep(.15)
    key(0x0d)
    time.sleep(.8)
    command("SAVE PROJECT")
    assert order()==before[::-1],(before,order())
    print("Direct position saved")
    command("UNDO")
    command("SAVE PROJECT")
    assert order()==before
    print("Undo saved")
    scale=u.GetDpiForWindow(h)/96
    def mouse(msg,pressed,y):
     post(h,msg,pressed,int(123*scale)+(int(y*scale)<<16))
     time.sleep(.09)
    mouse(512,0,305)
    mouse(513,1,305)
    for y in range(310,371,5): mouse(512,1,y)
    mouse(514,0,370)
    time.sleep(.8)
    command("SAVE PROJECT")
    assert order()==before[::-1],(before,order())
    print("Garment drag saved")
    command("FIND GARMENT")
    for ch in before[0].upper():
     key(ord(ch))
     time.sleep(.06)
    time.sleep(.4)
    mouse(512,0,305)
    mouse(513,1,305)
    mouse(514,0,305)
    time.sleep(.5)
    command("MOVE GARMENT TO POSITION")
    key(ord("1"))
    time.sleep(.15)
    key(0x0d)
    time.sleep(.8)
    command("SAVE PROJECT")
    assert order()==before,(before,order())
    print("Filtered garment moved to project position 1")
    close_and_wait(p,h)
    sys.exit(0)
   if "--variations" in sys.argv:
    from PIL import Image
    if "--drag" in sys.argv:
     u.ShowWindow(h,4)
     time.sleep(1)
     scale=u.GetDpiForWindow(h)/96
     rect=w.RECT()
     u.GetClientRect(h,c.byref(rect))
     x0=int(rect.right-275*scale)
     x1=x0+int(38*scale)
     y=int(526*scale)
     print("Drag fixture",rect.right,rect.bottom,scale,x0,x1,y)
     def mouse(msg,pressed,x):
      post(h,msg,pressed,x+(y<<16))
      time.sleep(.09)
     before=json.loads(first.read_bytes())["items"][0]["textures"]
     assert len(before)==2
     mouse(512,0,x0)
     time.sleep(.85)
     mouse(513,1,x0)
     for x in range(x0+5,x1,5):mouse(512,1,x)
     mouse(512,1,x1)
     mouse(514,0,x1)
     time.sleep(.9)
     command("SAVE PROJECT")
     after=json.loads(first.read_bytes())["items"][0]["textures"]
     assert after==before[::-1],(before,after,windows())
     print("Dragging tile 1 onto 2 swapped saved YTD paths.")
     command("UNDO")
     command("SAVE PROJECT")
     assert json.loads(first.read_bytes())["items"][0]["textures"]==before
     print("Undo restored the original texture order.")
     # Compare the rendered view after selecting each tile with the mouse.
     images=[]
     for x in (x0,x1,x0):
      mouse(512,0,x)
      mouse(513,1,x)
      mouse(514,0,x)
      time.sleep(.6)
      command("SAVE PREVIEW PNG")
      png=base/f"clicked{len(images)}.png"
      filename(waitfor(lambda t,k:k=="#32770"),png)
      for _ in range(100):
       if png.exists() and not any(k=="#32770" for _,_,k in windows()):break
       time.sleep(.1)
      time.sleep(.5)
      with Image.open(png) as im:images.append(im.convert("RGBA").tobytes())
     assert images[0]!=images[1] and images[0]==images[2]
     print("Pointer selection changed the preview and restored the original pixels.")
     close_and_wait(p,h)
     sys.exit(0)
    frames=[]
    for n in range(3):
     if n:
      key(0x20)
      time.sleep(.8)
     command("SAVE PREVIEW PNG")
     png=base/f"variation{n}.png"
     filename(waitfor(lambda t,k:k=="#32770"),png)
     for _ in range(100):
      if png.exists() and not any(k=="#32770" for _,_,k in windows()):break
      time.sleep(.1)
     time.sleep(.5)
     with Image.open(png) as im:frames.append(im.convert("RGBA").tobytes())
    assert frames[0]!=frames[1] and frames[0]==frames[2]
    close_and_wait(p,h)
    print("Windows variation cycling changed the rendered texture and returned to the original.")
    sys.exit(0)
   if "--search" in sys.argv:
    import zipfile
    for i,query in enumerate(["MALE","TOPS MALE BLUE","FEMALE TOPS"]):
     command("FIND GARMENT")
     for ch in query:
      key(ord(ch))
      time.sleep(.05)
     time.sleep(.3)
     command("MARK SEARCH RESULTS")
     command("PACKAGE MARKED PROJECT ZIP")
     target=base/f"selection{i}.zip"
     filename(waitfor(lambda t,k:k=="#32770"),target)
     for _ in range(100):
      if target.exists():break
      time.sleep(.1)
     with zipfile.ZipFile(target) as z:
      items=json.loads(z.read("project.vcloth"))["items"]
      assert [item["gender"] for item in items]==(["female"] if i==2 else ["male"]),items
     print(query,"selected and packaged one matching garment")
     key(0x1b)
     time.sleep(.5)
    close_and_wait(p,h)
    sys.exit(0)
   command("MARK SEARCH RESULTS")
   if "--marked-zip" in sys.argv:
    import zipfile
    target=base/"capsule.zip"
    if "--dual" in sys.argv:command("TOGGLE LEGACY")
    command("EXPORT MARKED FIVEM ZIP")
    filename(waitfor(lambda t,k:k=="#32770" and t=="Save marked FiveM ZIP"),target)
    if "--dual" in sys.argv:
     title="Select matching Enhanced assets"
     select_folder(waitfor(lambda t,k:k=="#32770" and t==title),source,title)
    prompt=waitfor(lambda t,k:k=="#32770" and t=="Build marked garments?")
    post(prompt,0x111,1)
    for _ in range(120):
     if target.exists():break
     time.sleep(.1)
    with zipfile.ZipFile(target) as z:
     prefixes=["Legacy/capsule/","Enhanced/capsule/"] if "--dual" in sys.argv else [""]
     for prefix in prefixes:
      assert prefix+"fxmanifest.lua" in z.namelist()
      for suffix in (".ymt",".ydd",".ytd"):
       assert any(f.startswith(prefix) and f.endswith(suffix) for f in z.namelist())
    assert first.read_bytes()==originals[0]
    time.sleep(.6)
    close_and_wait(p,h)
    if "--dual" in sys.argv:
     p=subprocess.Popen([exe,target],startupinfo=startup,env=env)
     h=waitfor(lambda t,k:t=="vClothTool")
     imported=base/"paired"
     filename(waitfor(lambda t,k:k=="#32770" and t.startswith("Choose a new folder for the imported project")),imported)
     for _ in range(120):
      if (imported/"paired.vcloth").exists():break
      time.sleep(.1)
     assert (imported/"paired.vcloth").is_file(),windows()
     enhanced=imported/"Enhanced"
     assert sorted(f.suffix for f in enhanced.rglob("*") if f.is_file())==[".ydd",".ytd"]
     time.sleep(.8)
     close_and_wait(p,h)
     target.unlink()
     shutil.rmtree(source)
     assert len(mcp("inspect_project",project=str(imported))["items"])==1
     mcp("export_resource_zip",project=str(imported),name="capsule",destination=str(base/"rebuilt.zip"),enhanced_folder=str(enhanced))
     reopened=subprocess.run([sys.executable,"-B",__file__,str(exe),"--paired-reopen",str(imported/"paired.vcloth")],
         stdout=subprocess.PIPE,stderr=subprocess.STDOUT,timeout=300)
     print(reopened.stdout.decode("utf8",errors="replace"),flush=True)
     reopened.check_returncode()
     print("Paired Windows ZIP import and independent rebuild passed.")
    print("Native marked FiveM ZIP published with YMT, YDD and YTD.")
    sys.exit(0)
   target=base/"selected_pack"
   for button in (2,1):
    command("BUILD MARKED")
    filename(waitfor(lambda t,k:k=="#32770" and t=="Choose a new resource folder"),target)
    prompt=waitfor(lambda t,k:k=="#32770" and t=="Build marked garments?")
    post(prompt,0x111,button)
    time.sleep(.8)
    if button==2:assert not target.exists()
   for _ in range(120):
    if (target/"fxmanifest.lua").exists():break
    time.sleep(.1)
   assert (target/"fxmanifest.lua").exists() and list(target.rglob("*.ymt")),windows()
   assert len(list(target.rglob("*.ydd")))==len(list(target.rglob("*.ytd")))==1
   assert first.read_bytes()==originals[0]
   close_and_wait(p,h)
   print("Native marked build cancelled, then published a resource with YMT, YDD and YTD.")
   sys.exit(0)
  post(choose(),0x10,0)
  time.sleep(.8)
  def destination():
   filename(choose(),second)
   return waitfor(lambda t,k:k=="#32770" and t=="Save both projects in a new folder")
  post(destination(),0x10,0)
  time.sleep(.8)
  assert [f.read_bytes() for f in (first,second)]==originals
  print("Both merge dialogs cancelled cleanly")
  dest=base/"together"
  merged=dest/"together.vcloth"
  filename(destination(),dest)
  if second.suffix in (".json",".dctproj"):
   title="Choose the clothing folder"
   d=waitfor(lambda t,k:k=="#32770" and t.startswith(title))
   select_folder(d,source,title)
   if second.suffix==".dctproj":
    prompt=waitfor(lambda t,k:k=="#32770" and t=="Import Durty clothing?")
    post(prompt,0x111,6)

  for _ in range(100):
   if merged.exists():break
   time.sleep(.1)
  assert merged.exists(),windows()
  time.sleep(.8)
  assert [f.read_bytes() for f in (first,second)]==originals
  close_and_wait(p,h)
  for folder in (source,left,right):shutil.rmtree(folder)
  items=mcp("inspect_project",project=str(merged))["items"]
  if "--paired-merge" in sys.argv:
   assert len(items)==2
   if "--portable" in sys.argv:
    archive=base/"portable.zip"
    mcp("export_project_zip",project=str(merged),destination=str(archive))
    shutil.rmtree(dest)
    p=subprocess.Popen([exe,archive],startupinfo=startup,env=env)
    h=waitfor(lambda t,k:t=="vClothTool")
    dest=base/"imported"
    filename(waitfor(lambda t,k:k=="#32770" and t.startswith("Choose a new folder for the imported project")),dest)
    merged=dest/"project.vcloth"
    for _ in range(120):
     if merged.exists():break
     time.sleep(.1)
    assert merged.exists(),windows()
    time.sleep(.7)
    close_and_wait(p,h)
    archive.unlink()
    items=mcp("inspect_project",project=str(merged))["items"]
    assert len(items)==2
    print("Portable paired project reopened in Windows without original files.")
   mcp("export_resource_zip",project=str(merged),name="joint",destination=str(base/"joint.zip"),enhanced_folder=str(dest/"Enhanced"))
   with zipfile.ZipFile(base/"joint.zip") as z:
    for edition in ["Legacy","Enhanced"]:
     assert sum(f.startswith(edition+"/joint/") and f.endswith(".ydd") for f in z.namelist())==2
   print("Paired Windows merge rebuilt both editions offline.")
  elif second.suffix==".dctproj":
   assert [it["index"] for it in items]==[0,3]
  else:
   assert [it["index"] for it in items]==[0,1] and "second" in items[1]["tags"]
  for it in items:
   for asset in [it["model"],*it["textures"]]:
    assert pathlib.Path(asset).is_relative_to(dest) and pathlib.Path(asset).is_file()
  p=subprocess.Popen([exe,merged],startupinfo=startup,env=env)
  h=waitfor(lambda t,k:t=="vClothTool")
  time.sleep(1)
  assert not any(k=="#32770" for _,_,k in windows()),windows()
  close_and_wait(p,h)
  print("Native merge, original preservation and offline reopen passed")
  sys.exit(0)
 if "--cancel-open" in sys.argv:
  for _ in range(500):
   if bytes_read()>8*1024*1024:break
   time.sleep(.01)
  else:raise AssertionError("Project load never started")
  key(0x1b)
  time.sleep(2)
  assert not any(k=="#32770" for _,_,k in windows()),windows()
  replay_command("NEW PROJECT", open_delay=.3, key_delay=.05)
  d=waitfor(lambda t,k:k=="#32770" and t.startswith("Save new project"))
  post(d,0x10,0)
  time.sleep(.5)
  close_and_wait(p,h)
  print("Escape interrupted opening before the repair dialog. New Project responded.")
  sys.exit(0)
 time.sleep(.7)
 r=w.RECT();u.GetClientRect(h,c.byref(r))
 scale=u.GetDpiForWindow(h)/96
 print(r.right,r.bottom,scale,flush=True)
 def click(x,y):
  xy=int(x)+(int(y)<<16)
  for m,k in [(512,0),(513,1),(514,0)]:post(h,m,k,xy);time.sleep(.06)
 def next_duplicate_tab(frame):
  scale=u.GetDpiForWindow(h)/96
  from PIL import ImageChops
  box=tuple(round(v*scale) for v in (16,248,800,305))
  before_tab=frame.crop(box).convert("L")
  key(0x71)
  deadline=time.monotonic()+5
  while time.monotonic()<deadline:
   time.sleep(.1)
   current=capture(h)
   if sum(ImageChops.difference(before_tab,current.crop(box).convert("L")).histogram()[20:])>100:break
  else:
   current.save("target/exact-review-tab-failure.png")
   raise AssertionError("F2 did not change the duplicate review table")
 def exact_review(confirm,check_tabs=False):
  scale=u.GetDpiForWindow(h)/96
  frame=wait_cleanup_review(h)
  if check_tabs:
   frame.crop((0,0,frame.width,390)).save("target/exact-review.png")
   next_duplicate_tab(frame)
   unmodified_input("Plain Enter",True)
   key(0x0d) # Plain Enter must not remove rows while searching.
   time.sleep(.3)
   wait_cleanup_review(h)
  if confirm:click(frame.width-95*scale,65*scale)
  else:key(0x1b)
 if "--advice-ui" in sys.argv:
  assert (r.right,r.bottom,scale)==(1260,820,1.0)
  u.ShowWindow(h,4)
  time.sleep(1)
  click(1195,142)
  time.sleep(.6)
  for x,y,hidden in [(1060,277,True),(720,32,False),(805,32,True)]:
   click(x,y)
   time.sleep(.5)
   prior=split_project.stat().st_mtime_ns
   click(640,32)
   for _ in range(80):
    time.sleep(.1)
    if split_project.exists() and split_project.stat().st_mtime_ns!=prior:break
   else:raise AssertionError("Project was not saved")
   saved=json.loads(split_project.read_bytes())["items"][0]
   assert bool(saved.get("hide_texture_advice")) == hidden
   time.sleep(.5)
  print("Texture advice switch, Undo, Redo and save passed")
  sys.exit(0)
 if "--embedded-ui" in sys.argv:
  assert (r.right,r.bottom,scale)==(1260,820,1.0)
  u.ShowWindow(h,4)
  time.sleep(8)
  src=split_project.parent/garment["model"]
  original=src.read_bytes()
  def title_pixels():
   return capture(h).crop((298,125,770,155)).tobytes()
  def verify_edit(output,changes):
   for _ in range(100):
    if output.is_file():break
    time.sleep(.1)
   time.sleep(.85)
   if "--shared-alternate" not in sys.argv:assert title_pixels()!=original_title
   dest=base/output.stem
   req=dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name="edit_project",arguments=dict(project=str(split_project),item=0,destination=str(dest),embedded_textures=changes)))
   result=json.loads(subprocess.check_output([exe,"--mcp"],input=(json.dumps(req)+"\n").encode()))
   assert (dest/"pack.vcloth").exists(),str(result)[:400]
   saved=json.loads((dest/"pack.vcloth").read_bytes())["items"][0]
   alternate="--shared-alternate" in sys.argv
   target=saved["alternates"][0] if alternate else saved["model"]
   assert original!=output.read_bytes()==(dest/target).read_bytes()
   def check_saved(expected):
    modified=split_project.stat().st_mtime_ns
    click(640,32)
    for _ in range(100):
     time.sleep(.1)
     if split_project.exists() and split_project.stat().st_mtime_ns!=modified:break
    else:raise AssertionError("Save did not update alternate")
    time.sleep(.75)
    item=json.loads(split_project.read_bytes())["items"][0]
    assert (base/item["model"]).read_bytes()==original
    assert (base/item["alternates"][0]).read_bytes()==expected
   if alternate:check_saved(output.read_bytes())
   click(717,31)
   time.sleep(1)
   if alternate:check_saved(original)
   else:assert title_pixels()==original_title
   assert src.read_bytes()==original
  click(1005,180)
  time.sleep(.6)
  pt=w.POINT(1120,550);u.ClientToScreen(h,c.byref(pt));post(h,512,0,1120+(550<<16));time.sleep(.1);post(h,522,(-1200&65535)<<16,pt.x+(pt.y<<16))
  time.sleep(.6)
  alternate="--shared-alternate" in sys.argv
  if alternate:
   capture(h).crop((940,115,1255,770)).save("target/embedded-switch.png")
   click(1110,362)
   time.sleep(.8)
   capture(h).crop((940,115,1255,770)).save("target/embedded-switched.png")
  click(1030,742 if alternate else 405)
  time.sleep(.75)
  if alternate:
   post(h,512,0,1120+(550<<16))
   time.sleep(.1)
   post(h,522,(-1200&65535)<<16,pt.x+(pt.y<<16))
   time.sleep(.6)
  original_title=title_pixels()
  from PIL import Image
  base=split_project.parent
  if "--rename-embedded" in sys.argv:
   def panel(label):
    capture(h).crop((940,115,1255,770)).save(f"target/embedded-{label}.png")
   panel("start")
   click(1045,538 if alternate else 612)
   time.sleep(.55)
   for char in "JACKETNORMAL":key(ord(char))
   time.sleep(.3)
   panel("draft")
   key(13)
   out=base/"renamed.ydd"
   filename(waitfor(lambda t,k:k=="#32770" and t.startswith("Save edited model")),out)
   edit=dict(name="jbib_normal_000",new_name="jacketnormal")
   if alternate:edit["alternate"]=0
   verify_edit(out,[edit])
   print("Desktop rename matched MCP bytes. Undo and original passed.")
   sys.exit(0)
  png=base/"sample.png"
  Image.new("RGBA",(64,64),(128,180,245,255)).save(png)
  click(1030,580)
  filename(waitfor(lambda t,k:k=="#32770" and t.startswith("Replace ")),png)
  out=base/"single.ydd"
  filename(waitfor(lambda t,k:k=="#32770" and t.startswith("Save edited model")),out)
  verify_edit(out,[dict(name="jbib_normal_000",path=str(png))])
  click(1040,406)
  time.sleep(.7)
  a=base/"texture_000.png"
  b=base/"texture_001.png"
  shutil.copy(png,a)
  Image.new("RGB",(64,64),(11,12,13)).save(b)
  (base/"names.json").write_text(json.dumps(["jbib_normal_000","jbib_spec_000_a"]))
  click(1150,580)
  filename(waitfor(lambda t,k:k=="#32770" and t.startswith("Select named images")),f'"{a}" "{b}"')
  batch=base/"multi.ydd"
  filename(waitfor(lambda t,k:k=="#32770" and t.startswith("Save edited model")),batch)
  verify_edit(batch,[dict(name="jbib_normal_000",path=str(a)),dict(name="jbib_spec_000_a",path=str(b))])
  assert batch.read_bytes()!=out.read_bytes()
  def save_and_check(expected):
   modified=split_project.stat().st_mtime_ns
   click(640,32)
   for _ in range(100):
    time.sleep(.1)
    if split_project.exists() and split_project.stat().st_mtime_ns!=modified:break
   else:raise AssertionError("Save did not update project")
   time.sleep(.75)
   saved=json.loads(split_project.read_bytes())["items"][0]
   assert (base/saved["model"]).read_bytes()==expected
  click(809,31)
  time.sleep(.9)
  save_and_check(batch.read_bytes())
  click(717,31)
  time.sleep(.9)
  save_and_check(original)
  assert p.poll() is None
  print("Both Windows replacement dialogs matched independent MCP edits. Undo restored original YDD after save.")
  sys.exit(0)
 def wait_for_new_project_button():
  u.ShowWindow(h,4)
  assert u.GetClientRect(h,c.byref(r))
  # Wait for the title inside the New clothing pack tile. The fill varies
  # with theme, hover and keyboard focus.
  title=tuple(int(origin+offset*scale) for origin,offset in (
   (r.right/2,-355),(r.bottom/2,-70),(r.right/2,-212),(r.bottom/2,-38)))
  for _ in range(100):
   if sum(capture(h).crop(title).convert("L").histogram()[170:])>50*scale**2:
    return
   time.sleep(.05)
  raise AssertionError(("New Project button did not return after cancellation",windows()))
 def new():
  artwork_command("New project")
  dialog=waitfor(lambda title,k:k=="#32770" and title.startswith("Save new project"))
  assert u.GetWindowThreadProcessId(dialog,None)!=u.GetWindowThreadProcessId(h,None)
  return dialog
 def submit(d,path,prefix):
  time.sleep(.4)
  edits=[]
  @c.WINFUNCTYPE(w.BOOL,w.HWND,w.LPARAM)
  def find(h,l):
   buf=c.create_unicode_buffer(512)
   u.SendMessageW(h,13,512,buf)
   if buf.value.startswith(prefix):edits.append(h)
   return True
  for _ in range(80):
   u.EnumChildWindows(d,find,0)
   if edits:break
   time.sleep(.1)
  assert edits,windows()
  for e in edits:u.SendMessageW(e,12,0,c.c_wchar_p(str(path)))
  print("edits",edits)
  check=c.create_unicode_buffer(1024)
  u.SendMessageW(edits[-1],13,1024,check)
  assert check.value==str(path),check.value
  assert u.GetWindowThreadProcessId(d,None)!=u.GetWindowThreadProcessId(h,None)
  post(d,0x111,1)
  for _ in range(50):
   if path.exists():break
   time.sleep(.1)
  assert path.exists(),windows()
 if "--start-keys" in sys.argv:
  u.ShowWindow(h,4)
  time.sleep(.65)
  capture(h).save("target/welcome-frame.png")
  def tabs(count):
   for _ in range(count):
    key(9)
    time.sleep(.15)
  tabs(1)
  capture(h).save("target/welcome-focus.png")
  key(13)
  dialog=waitfor(lambda title,k:k=="#32770" and title.startswith("Save new project"))
  path=pathlib.Path(sandbox.name)/"keyboard.vcloth"
  submit(dialog,path,"wardrobe")
  time.sleep(.85)
  tabs(2)
  key(13)
  time.sleep(.65)
  capture(h).save("target/setup-focus.png")
  artwork_command("Save project")
  time.sleep(.8)
  saved=json.loads(path.read_bytes())
  assert saved.get("addon") and saved.get("keep_ids_on_remove") and saved.get("fill_reserved_ids"),saved
  tabs(6)
  key(13)
  dialog=waitfor(lambda title,k:k=="#32770" and "folder" in title.lower())
  assert u.GetWindowThreadProcessId(dialog,None)!=u.GetWindowThreadProcessId(h,None)
  post(dialog,0x10,0)
  time.sleep(.6)
  assert p.poll() is None
  print("Keyboard New project, Stable IDs, save, and import folder cancellation passed")
  sys.exit(0)
 if "--new-names" in sys.argv:
  def names_command(query):
   time.sleep(1.2)
   u.ShowWindow(h,4)
   replay_command(query.upper(), ctrl_aware=True)
   time.sleep(.8)
  def enter_name(value):
   for ch in value:
    key(ord(ch))
    time.sleep(.055)
   key(0x0d)
   time.sleep(.8)
  base=pathlib.Path(sandbox.name)
  project=base/"new-names.vcloth"
  submit(new(),project,"wardrobe")
  names_command("New project tag")
  enter_name("SUMMER")
  names_command("New project group")
  enter_name("CASUAL")
  capture(h).save("target/new-names.png")
  names_command("Save project")
  actual=json.loads(project.read_bytes())
  assert [name.casefold() for name in actual["catalog_tags"]]==["summer"],actual
  assert [name.casefold() for name in actual["catalog_groups"]]==["casual"],actual
  assert actual["items"]==[],actual
  names_command("Undo project edit")
  names_command("Save project")
  actual=json.loads(project.read_bytes())
  assert [name.casefold() for name in actual["catalog_tags"]]==["summer"],actual
  assert actual.get("catalog_groups",[])==[],actual
  assert actual["items"]==[],actual
  close_and_wait(p,h)
  print("New project tag and group names persisted; undo removed only the group")
  sys.exit(0)
 if "--editor-preset" in sys.argv:
  def preset_command(query):
   time.sleep(1.2)
   u.ShowWindow(h,4)
   replay_command(query.upper(), ctrl_aware=True)
  base=pathlib.Path(sandbox.name)
  original=base/"original.vcloth"
  submit(new(),original,"wardrobe")
  original_bytes=original.read_bytes()
  defaults=json.loads(original_bytes)
  notices=base/"THIRD-PARTY-NOTICES.txt"
  preset_command("notices")
  submit(waitfor(lambda t,k:k=="#32770" and t=="Save As"),notices,notices.name)
  assert notices.read_bytes()==(pathlib.Path(__file__).resolve().parents[1]/"assets"/notices.name).read_bytes()
  print("Verified bundled notices via Ctrl+K")
  preset=base/"editor-preset.json"
  preset_command("Export editor preset")
  submit(waitfor(lambda t,k:k=="#32770" and t=="Save As"),preset,"editor-preset.json")
  exported=json.loads(preset.read_bytes())
  assert exported["version"]==1,exported
  # This launches the packaged desktop, whose defaults differ from cfg!(test).
  assert exported["samples"]==4 and exported["budget_mib"]==1024,exported
  assert exported["settings"]==defaults,exported
  exported["settings"]["female"]=True
  exported["settings"]["details"]={"author":"Preset Creator"}
  exported["samples"]=2
  preset.write_text(json.dumps(exported),encoding="utf8")
  preset_command("New from editor preset")
  filename(waitfor(lambda t,k:k=="#32770"),preset)
  created=base/"from-preset.vcloth"
  submit(waitfor(lambda t,k:k=="#32770" and t.startswith("Save new project")),created,"wardrobe")
  actual=json.loads(created.read_bytes())
  assert actual["female"] is True and actual["details"]["author"]=="Preset Creator",actual
  assert actual["items"]==[]
  exported["settings"]["details"]=actual["details"]
  assert original.read_bytes()==original_bytes
  again=base/"roundtrip.json"
  preset_command("Export editor preset")
  submit(waitfor(lambda t,k:k=="#32770" and t=="Save As"),again,"editor-preset.json")
  assert json.loads(again.read_bytes())==exported
  assert original.read_bytes()==original_bytes
  time.sleep(.6)
  close_and_wait(p,h)
  print("Editor preset defaults, native export/import, new project and viewer settings passed")
  sys.exit(0)
 if "--duplicate-groups" in sys.argv:
  u.ShowWindow(h,4)
  def duplicate_command(query):
   replay_command(query.upper())
   time.sleep(.8)
  originals={file:file.read_bytes() for file in duplicate_project.with_suffix(".assets").glob("*.ydd")}
  assert len(originals)==2
  time.sleep(1)
  duplicate_command("Save project")
  before=json.loads(duplicate_project.read_bytes())["items"]
  duplicate_command("Inspect duplicate groups")
  duplicate_command("Next duplicate group")
  duplicate_command("Remove exact copies in group")
  exact_review(True,True)
  time.sleep(2)
  duplicate_command("Save project")
  expected=[row for row in before if row["index"]!=4]
  for _ in range(100):
   actual=json.loads(duplicate_project.read_bytes())["items"]
   if actual==expected:break
   time.sleep(.1)
  assert actual==expected,[r["index"] for r in actual]
  duplicate_command("Undo project edit")
  duplicate_command("Save project")
  assert json.loads(duplicate_project.read_bytes())["items"]==before
  duplicate_command("Inspect duplicate groups")
  duplicate_command("Merge marked duplicates")
  review=capture(h)
  review.crop((0,0,review.width,390)).save("target/marked-merge.png")
  impact=duplicate_project.with_name("merge-impact.json")
  click(review.width-275,66)
  picker=waitfor(lambda t,k:k=="#32770" and t=="Export merge mapping")
  filename(picker,impact)
  deadline=time.monotonic()+10
  while u.IsWindow(picker) or not u.IsWindowEnabled(h) or not impact.is_file():
   assert time.monotonic()<deadline,"Export mapping dialog did not finish"
   time.sleep(.1)
  review=wait_cleanup_review(h)
  report=json.loads(impact.read_bytes())
  if "--saved-keeper" in sys.argv:
   assert "Keeper" in report["outfits"][0][0]
  assert len(report["mappings"])==3 and all(m["file"] is None for m in report["mappings"])
  assert {m["source_row"] for m in report["mappings"]}=={0,1,2}
  assert len({m["after"]["drawable"] for m in report["mappings"]})==1
  assert json.loads(duplicate_project.read_bytes())["items"]==before
  print("Exported all three model-only ID mappings before committing",flush=True)
  next_duplicate_tab(review)
  key(0x1b)
  time.sleep(.4)
  duplicate_command("Save project")
  assert json.loads(duplicate_project.read_bytes())["items"]==before
  duplicate_command("Merge marked duplicates")
  click(review.width-92,66)
  time.sleep(.8)
  duplicate_command("Save project")
  merged=json.loads(duplicate_project.read_bytes())["items"]
  assert len(merged)==4 and merged[0]["tags"]==["keep"] and merged[1:]==before[3:],merged
  if "--saved-keeper" in sys.argv:
   look,=inspect_merge("list_outfits",project=duplicate_project,include_gaps=True)["outfits"]
   assert look["name"]=="Keeper" and not look["missing"] and keeper.read_bytes()==keeper_bytes
   print("Desktop merge preserved the saved garment and archive",flush=True)
  duplicate_command("Undo project edit")
  duplicate_command("Save project")
  assert json.loads(duplicate_project.read_bytes())["items"]==before
  for confirmed,stable in [(False,False),(True,False),(True,True)]:
   if stable:duplicate_command("Toggle keep IDs on remove")
   duplicate_command("Remove exact duplicate copies")
   exact_review(confirmed,not confirmed)
   time.sleep(3 if stable else 2)
   duplicate_command("Save project")
   for _ in range(50):
    rows=json.loads(duplicate_project.read_bytes())["items"]
    if not confirmed or rows!=before:break
    time.sleep(.1)
   if not confirmed:
    assert rows==before,rows
    continue
   if stable:
    assert [i for i,r in enumerate(rows) if r.get("reserved_drawable")]==[1,4],rows
    assert [r["index"] for r in rows]==[r["index"] for r in before]
   assert [r for r in rows if not r.get("reserved_drawable")]==[before[i] for i in [0,2,3,5]],rows
   duplicate_command("Undo project edit")
   duplicate_command("Save project")
   assert json.loads(duplicate_project.read_bytes())["items"]==before
  assert all(file.read_bytes()==data for file,data in originals.items())
  print("Bulk cleanup cancelled, compacted and reserved IDs. Undo and source bytes passed.",flush=True)
  close_and_wait(p,h)
  print("Duplicate group navigation removed only the second group's exact copy; tagged rows and undo passed",flush=True)
  sys.exit(0)
 if "--option-review" in sys.argv:
  def option_command(query):
   replay_command(query.upper())
   time.sleep(.8)
  option_command("Save project")
  before=json.loads(option_project.read_bytes())["items"]
  if "--texture-name" in sys.argv:
   option_command("Edit texture name")
   for ch in "OCEAN":
    key(ord(ch))
    time.sleep(.08)
   key(13)
   time.sleep(.4)
   option_command("Save project")
   edited=json.loads(option_project.read_bytes())["items"]
   assert edited[0]["texture_labels"]["0"].lower()=="ocean",edited[0]
   assert edited[0]["textures"]==before[0]["textures"] and edited[1:]==before[1:]
   option_command("Undo project edit")
   option_command("Save project")
   assert json.loads(option_project.read_bytes())["items"]==before
   close_and_wait(p,h)
   print("Texture naming through F1, save and undo passed",flush=True)
   sys.exit(0)
  option_command("Mark matching Durty settings")
  option_command("Review marked Durty settings")
  option_command("Save project")
  reviewed=json.loads(option_project.read_bytes())["items"]
  expected=json.loads(json.dumps(before))
  for row in expected[:2]:row["durty_options"]["reviewed"]=True
  assert reviewed==expected,(reviewed,expected)
  option_command("Undo project edit")
  option_command("Save project")
  assert json.loads(option_project.read_bytes())["items"]==before
  close_and_wait(p,h)
  print("Matching Durty settings review changed only matching pending rows; one undo restored all rows",flush=True)
  sys.exit(0)
 if "--makeup-preview" in sys.argv:
  from PIL import Image, ImageChops
  makeup=split_project.parent/"makeup.png"
  Image.new("RGBA",(256,256),(255,0,220,210)).save(makeup)
  def makeup_command(query):
   replay_command(query.upper())
  def makeup_frame(name):
   time.sleep(.7)
   makeup_command("Save preview PNG")
   dest=split_project.parent/(name+".png")
   filename(waitfor(lambda t,k:k=="#32770"),dest)
   for _ in range(100):
    if dest.exists() and not any(k=="#32770" for _,_,k in windows()):break
    time.sleep(.1)
   time.sleep(.5)
   with Image.open(dest) as im:return im.convert("RGB")
  time.sleep(1)
  makeup_command("Save project")
  time.sleep(.8)
  original=split_project.read_bytes()
  before=makeup_frame("skin")
  makeup_command("Preview makeup layer")
  filename(waitfor(lambda t,k:k=="#32770" and t=="Choose makeup PNG, DDS or YTD"),makeup)
  after=makeup_frame("painted")
  assert sum(channel>30 for channel in ImageChops.difference(before,after).tobytes())>600
  if "--makeup-close" in sys.argv:
   from zipfile import ZipFile
   def close_makeup(choice):
    post(h,0x10,0)
    prompt=waitfor(lambda t,k:k=="#32770" and t=="Save makeup changes?")
    post(prompt,0x111,choice)
   close_makeup(2) # Cancel close.
   assert ImageChops.difference(after,makeup_frame("after-cancel")).getbbox() is None
   close_makeup(6) # Cancel the native Save As dialog.
   post(waitfor(lambda t,k:k=="#32770" and t=="Save makeup stack"),0x111,2)
   assert ImageChops.difference(after,makeup_frame("after-cancel-save")).getbbox() is None
   close_makeup(6)
   stack=split_project.parent/"close-makeup.vmakeup"
   filename(waitfor(lambda t,k:k=="#32770" and t=="Save makeup stack"),stack)
   assert p.wait(timeout=12)==0
   with ZipFile(stack) as z:
    assert json.loads(z.read("stack.json"))["layers"][0]["name"]==makeup.name
    with z.open("layers/0.png") as layer,Image.open(layer) as pixels:
     assert pixels.convert("RGBA").getpixel((0,0))==(255,0,220,210)
   assert split_project.read_bytes()==original
   print("Cancelled makeup close and save preserved preview pixels, then saved the stack on close without changing the clothing project")
   sys.exit(0)
  pngs=split_project.parent/"pngs"
  pngs.mkdir()
  output=split_project.parent/"overlays"
  Image.new("RGBA",(64,64),(0,255,0,160)).save(pngs/"mp_fm_faov_eyebrowm_006.png")
  request=dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name="makeup_folder",
   arguments=dict(source=str(pngs),destination=str(output),action="png_only")))
  reply=json.loads(subprocess.check_output([str(exe),"--mcp"],input=(json.dumps(request)+"\n").encode(),timeout=30))
  assert not reply["result"].get("isError"),reply
  makeup_command("Preview makeup layer")
  filename(waitfor(lambda t,k:k=="#32770" and t=="Choose makeup PNG, DDS or YTD"),next(output.rglob("*.ytd")))
  stacked=makeup_frame("stacked")
  assert sum(channel>30 for channel in ImageChops.difference(after,stacked).tobytes())>600
  makeup_command("Save makeup stack")
  stack=split_project.parent/"saved-makeup.vmakeup"
  filename(waitfor(lambda t,k:k=="#32770" and t=="Save makeup stack"),stack)
  for _ in range(100):
   if stack.exists() and not any(k=="#32770" for _,_,k in windows()):break
   time.sleep(.1)
  assert stack.is_file(),windows()
  makeup_command("Export makeup layers PNG")
  layered_png=split_project.parent/"layered-makeup.png"
  filename(waitfor(lambda t,k:k=="#32770" and t=="Save transparent makeup PNG"),layered_png)
  for _ in range(100):
   if layered_png.exists() and not any(k=="#32770" for _,_,k in windows()):break
   time.sleep(.1)
  with Image.open(layered_png) as im:
   assert im.size==(256,256),im.size
   assert im.mode=="RGBA",im.mode
   alpha=im.getchannel("A")
   assert all(abs(value-238)<=2 for value in alpha.tobytes()),alpha.getextrema()
  makeup_command("Build makeup layers")
  filename(waitfor(lambda t,k:k=="#32770" and t=="Choose replacement makeup YTD"),next(output.rglob("*.ytd")))
  layered_resource=split_project.parent/"layered-makeup-resource"
  filename(waitfor(lambda t,k:k=="#32770" and t=="Save layered makeup resource"),layered_resource)
  for _ in range(300):
   if (layered_resource/"fxmanifest.lua").exists() and list(layered_resource.rglob("*.ytd")):break
   time.sleep(.1)
  assert (layered_resource/"fxmanifest.lua").is_file()
  layered_ytds=list(layered_resource.rglob("*.ytd"))
  assert layered_ytds and all(path.stat().st_size>0 for path in layered_ytds),layered_ytds
  assert len(layered_ytds)==1 and layered_ytds[0].stem=="mp_fm_faov_eyebrowm_006"
  decoded=split_project.parent/"decoded-makeup"
  request["params"]["arguments"]=dict(action="extract",source=str(layered_ytds[0].parent),destination=str(decoded))
  result=json.loads(subprocess.check_output([str(exe),"--mcp"],input=(json.dumps(request)+"\n").encode(),timeout=30))
  assert not result["result"].get("isError"),result
  with Image.open(next(decoded.rglob("*.png"))) as im:
   assert im.size==(64,64)
   rgba=im.convert("RGBA").getpixel((32,32))
   assert all(abs(a-b)<=10 for a,b in zip(rgba,(84,171,72,238))),rgba
  makeup_command("Hide top makeup layer")
  assert ImageChops.difference(after,makeup_frame("hidden")).getbbox() is None
  makeup_command("Show top makeup layer")
  assert ImageChops.difference(stacked,makeup_frame("shown")).getbbox() is None
  makeup_command("Decrease makeup opacity")
  assert ImageChops.difference(stacked,makeup_frame("lower-opacity")).getbbox() is not None
  makeup_command("Increase makeup opacity")
  assert ImageChops.difference(stacked,makeup_frame("restored-opacity")).getbbox() is None
  makeup_command("Move top makeup layer down")
  assert ImageChops.difference(stacked,makeup_frame("reordered")).getbbox() is not None
  makeup_command("Move top makeup layer down")
  assert ImageChops.difference(stacked,makeup_frame("restored-order")).getbbox() is None
  makeup_command("Remove last makeup layer")
  assert ImageChops.difference(after,makeup_frame("unstacked")).getbbox() is None
  makeup_command("Remove last makeup layer")
  restored=makeup_frame("restored")
  assert ImageChops.difference(before,restored).getbbox() is None
  makeup.rename(makeup.with_suffix(".png.offline"))
  output.rename(output.with_name(output.name+".offline"))
  makeup_command("Open makeup stack")
  filename(waitfor(lambda t,k:k=="#32770" and t=="Open makeup stack"),stack)
  assert ImageChops.difference(stacked,makeup_frame("reopened-stack")).getbbox() is None
  makeup_command("Save project")
  time.sleep(.7)
  assert split_project.read_bytes()==original,"Preview makeup changed the project"
  close_and_wait(p,h)
  assert split_project.read_bytes()==original
  print("Makeup PNG and YTD changed the preview, removal restored it, saved stack reopened offline, and project stayed unchanged")
  sys.exit(0)
 if "--split-thumbnails" in sys.argv:
  time.sleep(1)
  replay_command("EXPORT VARIATION THUMBNAILS", open_delay=.4)
  d=waitfor(lambda t,k:k=="#32770" and t=="Choose a new folder for variation thumbnails")
  output=split_project.parent/"split-pngs"
  filename(d,output)
  for _ in range(600):
   if output.exists():break
   time.sleep(.1)
  rows=[json.loads(line) for line in (output/"thumbnails.jsonl").read_text(encoding="utf8").splitlines()]
  assert len(rows)==28
  for variation,row in enumerate(rows):
   assert (row["variation"],row["drawable_id"],row["texture_id"])==(variation,variation//26,variation%26),row
   assert (output/row["file"]).read_bytes().startswith(b"\x89PNG")
  close_and_wait(p,h)
  print("28 thumbnail records and PNGs matched 26 + 2 export IDs")
  sys.exit(0)
 if "--folder-merge" in sys.argv:
  assert os.environ.get("VCLOTH_TEST_DESKTOP","").startswith("vcloth-test-")
  wait_for_new_project_button()
  base=pathlib.Path(sandbox.name)
  project=base/"merge.vcloth"
  submit(new(),project,"wardrobe")
  time.sleep(.9)
  incoming=base/"duplicates"
  incoming.mkdir()
  for index in (21,22):
   (incoming/f"mp_f_freemode_01^jbib_{index:03}_u.ydd").write_bytes(b"identical model")
   (incoming/f"mp_f_freemode_01^jbib_diff_{index:03}_a_uni.ytd").write_bytes(f"texture {index}".encode())
  def merge_command(query):
   replay_command(query)
   time.sleep(1.2)
  before=json.loads(project.read_bytes())
  merge_command("REVIEW FOLDER")
  select_folder(waitfor(lambda t,k:k=="#32770"),incoming,"")
  time.sleep(1.8)
  def preview_merge(accept):
   key(ord("M"))
   batch_review(accept,impact="empty" if "--folder-pages" in sys.argv else None)
   time.sleep(.7)
  preview_merge(False)
  assert json.loads(project.read_bytes())==before
  preview_merge(True)
  merge_command("SAVE PROJECT")
  merged=json.loads(project.read_bytes())["items"]
  assert len(merged)==1,merged
  item=merged[0]
  assert item["gender"]=="female" and item["slot"]=="jbib",item
  assert len(item["textures"])==2,item
  assert {(project.parent/t).read_bytes() for t in item["textures"]}=={b"texture 21",b"texture 22"}
  assert (project.parent/item["model"]).read_bytes()==b"identical model"
  extra=base/"extra"
  extra.mkdir()
  for index in (23,24):
   (extra/f"mp_f_freemode_01^jbib_{index:03}_u.ydd").write_bytes(b"identical model")
   for letter in ("abcdefghijklmnopqrstuvwx" if index==23 else "a"):
    (extra/f"mp_f_freemode_01^jbib_diff_{index:03}_{letter}_uni.ytd").write_bytes(f"{index}{letter}".encode())
  merge_command("REVIEW FOLDER")
  select_folder(waitfor(lambda t,k:k=="#32770"),extra,"")
  time.sleep(1.8)
  preview_merge(True)
  merge_command("SAVE PROJECT")
  rows=json.loads(project.read_bytes())["items"]
  # Existing managed row stays intact. The incoming group has 24 + 1 colours.
  assert [len(row["textures"]) for row in rows]==[2,25],rows
  assert {(project.parent/t).read_bytes() for t in rows[1]["textures"]}=={p.read_bytes() for p in extra.glob("*.ytd")}
  assert rows[0]["textures"][:2]==item["textures"]
  merge_command("UNDO PROJECT EDIT")
  merge_command("SAVE PROJECT")
  assert json.loads(project.read_bytes())["items"]==merged
  merge_command("UNDO PROJECT EDIT")
  merge_command("SAVE PROJECT")
  assert json.loads(project.read_bytes())["items"]==before["items"]
  if "--folder-pages" in sys.argv:
   sample=pathlib.Path(os.environ["VCLOTH_SAMPLE"])
   pages=base/"paged"
   pages.mkdir()
   a,b=[next(sample.glob(f"*jbib_diff_000_{letter}_uni.ytd")).read_bytes() for letter in "ab"]
   assert a!=b
   # Two matching models and eight independent models give nine preview
   # rows. Change the second texture to A while page two is open.
   for n in range(10):
    model=next(sample.glob("*jbib_000_u.ydd")).read_bytes() if n<2 else f"unique model {n}".encode()
    (pages/f"mp_f_freemode_01^jbib_{n:03}_u.ydd").write_bytes(model)
    (pages/f"mp_f_freemode_01^jbib_diff_{n:03}_a_uni.ytd").write_bytes(b if n==1 else a)
   merge_command("REVIEW FOLDER")
   title="Review a clothing folder"
   select_folder(waitfor(lambda t,k:k=="#32770" and t.startswith(title)),pages,title)
   time.sleep(1.8)
   def change_texture():
    (pages/"mp_f_freemode_01^jbib_diff_001_a_uni.ytd").write_bytes(a)
   key(ord("M"))
   batch_review(True,pages=True,change_input=change_texture,impact="empty")
   time.sleep(.7)
   merge_command("SAVE PROJECT")
   paged=json.loads(project.read_bytes())["items"]
   assert len(paged)==9 and all(len(r["textures"])==1 for r in paged),paged
   assert all((project.parent/r["textures"][0]).read_bytes()==a for r in paged)
   # Save an actual outfit on the first garment. Adding B affects the
   # garment, while the outfit must continue to resolve its original A.
   from mcp_driver import mcp_client
   inspect_folder=mcp_client(exe,timeout=30,env=env)
   look=base/"merge.vcloth.outfits"/"Original.voutfit"
   look.parent.mkdir(exist_ok=True)
   inspect_folder("save_outfit",project=project,destination=look,item=0,texture=0,
                  camera=[0,0,1],pan=[0,0],layers=[])
   original_look=look.read_bytes()
   # The source group includes the scan root name. Keep it identical so
   # the variation can merge with the row referenced by Original.
   variation=base/"variation"/pages.name
   variation.mkdir(parents=True)
   (variation/"mp_f_freemode_01^jbib_020_u.ydd").write_bytes((project.parent/paged[0]["model"]).read_bytes())
   (variation/"mp_f_freemode_01^jbib_diff_020_a_uni.ytd").write_bytes(b)
   merge_command("REVIEW FOLDER")
   select_folder(waitfor(lambda t,k:k=="#32770" and t.startswith(title)),variation,title)
   time.sleep(1.8)
   key(ord("M"))
   batch_review(True,impact="saved")
   time.sleep(.7)
   merge_command("SAVE PROJECT")
   updated=json.loads(project.read_bytes())["items"]
   assert updated[1:]==paged[1:] and [(project.parent/t).read_bytes() for t in updated[0]["textures"]]==[a,b]
   saved,=inspect_folder("list_outfits",project=project,include_gaps=True)["outfits"]
   assert saved["name"]=="Original" and not saved["missing"] and look.read_bytes()==original_look
   merge_command("UNDO PROJECT EDIT")
   merge_command("SAVE PROJECT")
   assert json.loads(project.read_bytes())["items"]==paged
   print("Folder merge impact tabs covered empty Back and a retained saved outfit",flush=True)
   merge_command("UNDO PROJECT EDIT")
   merge_command("SAVE PROJECT")
   assert json.loads(project.read_bytes())["items"]==before["items"]
   print("Folder merge refreshed nine rows after a texture changed on page two and required a second approval",flush=True)
  close_and_wait(p,h)
  print("Folder duplicate Merge textures imported one garment with both textures and undo passed",flush=True)
  sys.exit(0)
 if "--multi-folder" in sys.argv:
  folder=pathlib.Path(sys.argv[sys.argv.index("--multi-folder")+1])
  path=pathlib.Path(sandbox.name)/"combined.vcloth"
  submit(new(),path,"wardrobe")
  time.sleep(.8)
  def folder_command(query):
   replay_command(query.upper())
   time.sleep(.65)
  folder_command("Import folder")
  select_folder(waitfor(lambda t,k:k=="#32770"),folder,"")
  if "--pair" in sys.argv:
   dest=path.parent/"paired"
   filename(waitfor(lambda t,k:k=="#32770" and t.startswith("Save editable add-on")),dest)
   for _ in range(100):
    if (dest/"paired.vcloth").is_file():break
    time.sleep(.1)
   rows=json.loads((dest/"paired.vcloth").read_bytes())["items"]
   assert len(rows)==1 and len(list((dest/"Enhanced").rglob("*.ydd")))==1, rows
   time.sleep(.7)
   close_and_wait(p,h)
   print("Desktop paired folder import passed")
   sys.exit(0)
  time.sleep(1.4)
  folder_command("Save project")
  rows=json.loads(path.read_bytes())["items"]
  if "--mixed-settings" in sys.argv:
   saved=json.loads(path.read_bytes())
   assert len(rows)==2 and {r["collection"] for r in rows}=={"multi_alpha","multi_beta"}
   assert set(saved["tattoo_outputs"])=={"esx","illenium"} and saved["tattoos_dump"],saved.keys()
   spec,=[d["spec"] for d in saved["tattoos"] if d["spec"]["name"]=="emblem"]
   assert spec["configs_only"] and spec["cost"]==731
   close_and_wait(p,h)
   print("Desktop folder import preserved mixed resource settings")
   sys.exit(0)
  if "--nested-groups" in sys.argv:
   assert json.loads(path.read_bytes()).get("group_folders")
   assert [(row["source_group"],row["collection"],row["index"]) for row in rows]==[(group,"nested",n) for n,group in enumerate(["Police/Patrol","Police/Traffic","EMS"])],rows
   second=pathlib.Path(sys.argv[sys.argv.index("--nested-groups")+1])
   folder_command("Import folder")
   select_folder(waitfor(lambda t,k:k=="#32770"),second,"")
   time.sleep(1.2)
   folder_command("Save project")
   saved=json.loads(path.read_bytes())
   assert saved.get("group_folders")
   assert [(row["source_group"],row["collection"]) for row in saved["items"][3:]]==[("Garment group 7","selection_01"),("Garment group 19","selection_03")],saved["items"]
   close_and_wait(p,h)
   print("Desktop created a project, imported both grouped folders and saved original collection IDs.")
   sys.exit(0)
  assert len(rows)==3,rows
  assert {i["collection"]:i["first_person_alt"] for i in rows if i.get("collection")}=={"multi_alpha":0,"multi_beta":1},rows
  close_and_wait(p,h)
  print("Desktop parent folder collections and first-person choices passed")
  sys.exit(0)
 if "--linked-assets" in sys.argv:
  import shutil
  base=pathlib.Path(sandbox.name)
  path=base/"linked.vcloth"
  folder=base/"originals"/"clothes"
  folder.mkdir(parents=True)
  sample=pathlib.Path(os.environ["VCLOTH_SAMPLE"])
  shutil.copy(next(sample.glob("*jbib_000_u.ydd")),folder/"jbib_007_u.ydd")
  shutil.copy(next(sample.glob("*jbib_diff_000_a_uni.ytd")),folder/"jbib_diff_007_a_uni.ytd")
  original={f.resolve():f.read_bytes() for f in folder.iterdir()}
  submit(new(),path,"wardrobe")
  time.sleep(.8)
  def linked_command(query):
   replay_command(query.upper())
   time.sleep(.65)
  linked_command("Toggle linked assets")
  linked_command("Import folder")
  select_folder(waitfor(lambda t,k:k=="#32770"),folder,"")
  time.sleep(1.3)
  linked_command("Save project")
  saved=json.loads(path.read_bytes())
  assert saved["link_assets"] is True,saved
  assert len(saved["items"])==1,saved
  item=saved["items"][0]
  references=[item["model"],*item["textures"]]
  assert len(references)==2,references
  assert all(not pathlib.Path(ref).is_absolute() for ref in references),references
  assert {(path.parent/ref).resolve() for ref in references}==set(original),references
  assert not any(f.is_file() for f in path.with_suffix(".vcloth.assets").rglob("*"))
  import zipfile
  archive=base/"portable.zip"
  request=dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name="export_project_zip",
               arguments=dict(project=str(path),destination=str(archive))))
  response=json.loads(subprocess.check_output([str(exe),"--mcp"],input=(json.dumps(request)+"\n").encode(),timeout=30))
  assert not response["result"].get("isError"),response
  with zipfile.ZipFile(archive) as z:
   manifest,=[name for name in z.namelist() if name.endswith(".vcloth")]
   portable=json.loads(z.read(manifest))
   assert not portable.get("link_assets",False)
   packed=portable["items"][0]
   for ref in [packed["model"],*packed["textures"]]:
    assert z.read(ref.replace("\\","/")) in original.values()
  linked_command("Toggle linked assets")
  linked_command("Save project")
  saved=json.loads(path.read_bytes())
  assert not saved.get("link_assets",False),saved
  item=saved["items"][0]
  references=[item["model"],*item["textures"]]
  managed=path.with_suffix(".vcloth.assets").resolve()
  assert len(references)==2,references
  for ref in references:
   asset=(path.parent/ref).resolve()
   assert asset.is_relative_to(managed),ref
   assert asset.read_bytes()==original[folder.resolve()/asset.name],ref
  assert {f.resolve():f.read_bytes() for f in folder.iterdir()}==original
  close_and_wait(p,h)
  print("Linked imports and conversion to managed assets passed",flush=True)
  sys.exit(0)
 if "--guided-setup" in sys.argv:
  path=pathlib.Path(sandbox.name)/"guided.vcloth"
  submit(new(),path,"wardrobe")
  time.sleep(.8)
  assert json.loads(path.read_bytes())["items"]==[]
  def setup_command(query):
   replay_command(query.upper())
   time.sleep(.65)
   assert p.poll() is None and not any(k=="#32770" for _,_,k in windows()),windows()
  def setup_saved(addon,keep=False,fill=False):
   setup_command("Save project")
   saved=json.loads(path.read_bytes())
   assert saved.get("addon",False)==addon,saved
   assert saved.get("keep_ids_on_remove",False)==keep,saved
   assert saved.get("fill_reserved_ids",False)==fill,saved
  setup_command("Setup replacement")
  setup_saved(False)
  setup_command("Setup stable IDs")
  setup_saved(True,True,True)
  u.ShowWindow(h,5)
  time.sleep(.8)
  screenshot=pathlib.Path(__file__).resolve().parent.parent/"target"/"guided-setup.png"
  screenshot.parent.mkdir(parents=True,exist_ok=True)
  capture(h).save(screenshot)
  setup_command("Undo project edit")
  setup_saved(False)
  setup_command("Redo project edit")
  setup_saved(True,True,True)
  setup_command("Setup add on")
  setup_saved(True)
  if "VCLOTH_SAMPLE" in os.environ:
   import shutil
   folder=path.parent/"clothes"
   folder.mkdir()
   sample=pathlib.Path(os.environ["VCLOTH_SAMPLE"])
   shutil.copy(next(sample.glob("*jbib_000_u.ydd")),folder/"jbib_007_u.ydd")
   shutil.copy(next(sample.glob("*jbib_diff_000_a_uni.ytd")),folder/"jbib_diff_007_a_uni.ytd")
   setup_command("Setup replacement")
   setup_command("Default to female for unprefixed imports")
   replay_command("IMPORT FOLDER")
   select_folder(waitfor(lambda t,k:k=="#32770"),folder,"")
   time.sleep(1.3)
   setup_saved(False)
   items=json.loads(path.read_bytes())["items"]
   assert [(i["index"],i["gender"]) for i in items]==[(7,"female")],items
   setup_command("Undo project edit")
   setup_saved(False)
   assert json.loads(path.read_bytes())["items"]==[]
   print("First replacement import and undo passed",flush=True)
  close_and_wait(p,h)
  print("Guided setup presets, save, undo and redo passed; screenshot:",screenshot,flush=True)
  sys.exit(0)
 u.ShowWindow(h,4)
 time.sleep(.65)
 artwork_command("From FiveM resource",wait_for_single=True)
 d=waitfor(lambda t,k:k=="#32770" and t.startswith("Choose a clothing resource"))
 assert u.GetWindowThreadProcessId(d,None)!=u.GetWindowThreadProcessId(h,None)
 post(d,0x10,0)
 for _ in range(80):
  if not u.IsWindow(d):break
  time.sleep(.1)
 assert not u.IsWindow(d),windows()
 time.sleep(.6)
 print("From FiveM opened a separate folder dialog and cancelled cleanly",flush=True)
 if "--resource" in sys.argv:
  base=pathlib.Path(sandbox.name)
  source=base/"wardrobe"
  stream=source/"stream"/"mp_f_freemode_01"
  stream.mkdir(parents=True)
  (source/"fxmanifest.lua").write_text("fx_version 'cerulean'\ngame 'gta5'\n")
  (stream/"jbib_000_u.ydd").write_bytes(b"test model")
  (stream/"jbib_diff_000_a_uni.ytd").write_bytes(b"test texture")
  def contents(root):
   return {f.relative_to(root):f.read_bytes() for f in root.rglob("*") if f.is_file()}
  original=contents(source)
  artwork_command("From FiveM resource",wait_for_single=True)
  d=waitfor(lambda t,k:k=="#32770" and t.startswith("Choose a clothing resource"))
  time.sleep(.5)
  select_folder(d,source,"Choose a clothing resource")
  d=waitfor(lambda t,k:k=="#32770" and t.startswith("Save editable add-on"))
  dest=base/"copied_pack"
  submit(d,dest,"wardrobe_project")
  project=dest/"copied_pack.vcloth"
  saved=json.loads(project.read_text())
  assert saved["addon"] and len(saved["items"])==1
  item=saved["items"][0]
  assert item["slot"]=="jbib" and item["gender"]=="female",item
  assert len(item["textures"])==1
  for relative,data in [(item["model"],b"test model"),(item["textures"][0],b"test texture")]:
   asset=(dest/relative).resolve()
   assert asset.is_relative_to(dest) and asset.read_bytes()==data
  assert contents(source)==original
  time.sleep(.6)
  close_and_wait(p,h)
  save=base/"wardrobe.json"
  save.write_text(json.dumps({"Groups":[],"Addons":[{"Name":"Summer","Drawables":[{
   "Audio":"cloth_default","SelectedFlags":[{"Value":512,"IsSelected":True}],"TypeName":"jbib","SexName":"female","Number":0,"FilePath":str(base/"former"/"stream"/"mp_f_freemode_01"/"jbib_000_u.ydd"),
   "Textures":[{"FilePath":str(base/"former"/"stream"/"mp_f_freemode_01"/"jbib_diff_000_a_uni.ytd"),"Number":0}]}]}]}))
  linked=bool(os.getenv("VCLOTH_REPLACE_SAMPLE"))
  if linked:
   import struct
   model_bytes=pathlib.Path(os.environ["VCLOTH_REPLACE_SAMPLE"]).read_bytes()
   (stream/"jbib_000_u.ydd").write_bytes(model_bytes)
   header=bytearray(128)
   header[:4]=b"DDS "
   for offset,value in [(4,124),(8,0x100f),(12,64),(16,64),(20,256),(28,1),(76,32),(80,65),(88,32),(92,255),(96,65280),(100,0xff0000),(104,0xff000000),(108,4096)]:
    struct.pack_into("<I",header,offset,value)
   (stream/"detail.dds").write_bytes(header+bytes([128,128,255,255])*4096)
   original=contents(source)
   data=json.loads(save.read_text())
   data["Addons"][0]["Drawables"][0]["Details"]={"EmbeddedTextures":{"Normal":{
    "OriginalName":os.environ["VCLOTH_REPLACE_NAME"],"ReplacementFilePath":str(base/"former"/"stream"/"mp_f_freemode_01"/"detail.dds")}}}
   save.write_text(json.dumps(data))
  p=subprocess.Popen([exe],startupinfo=startup,env=env)
  h=waitfor(lambda t,k:t=="vClothTool")
  time.sleep(.9)
  replay_command("GRZY", open_delay=.3, key_delay=.06)
  d=waitfor(lambda t,k:k=="#32770" and t.startswith("Choose a grzy or Durty"))
  time.sleep(.5)
  select_folder(d,save,"Choose a grzy or Durty")
  d=waitfor(lambda t,k:k=="#32770" and t.startswith("Choose the clothing folder"))
  time.sleep(.5)
  select_folder(d,source,"Choose the clothing folder")
  d=waitfor(lambda t,k:k=="#32770" and t.startswith("Reconnect moved clothing"))
  assert not (base/"former").exists()
  post(d,0x111,6)
  d=waitfor(lambda t,k:k=="#32770" and t.startswith("Save a managed copy"))
  migrated=base/"summer"
  submit(d,migrated,"clothing_project")
  managed=migrated/"summer.vcloth"
  record=json.loads(managed.read_text())["items"][0]
  assert record["behavior"]=={"audio":"cloth_default","flags":512,"render":0}
  migrated_bytes=(migrated/record["model"]).read_bytes()
  if linked:
   assert migrated_bytes.startswith(b"RSC7") and migrated_bytes!=model_bytes
   print("Relocated embedded DDS applied to managed model",flush=True)
  else:assert migrated_bytes==b"test model"
  assert (migrated/record["textures"][0]).read_bytes()==b"test texture"
  assert contents(source)==original
  time.sleep(.6)
  close_and_wait(p,h)
  example=json.loads(managed.read_text())
  example["items"].extend([dict(record,index=1),dict(record,index=2,tags=["keep"])])
  managed.write_text(json.dumps(example))
  source.rename(base/"offline")
  p=subprocess.Popen([exe,managed],startupinfo=startup,env=env)
  h=waitfor(lambda t,k:t=="vClothTool")
  for _ in range(80):
   if any(f.stat().st_size==len(str(managed).encode()) for f in (base/"vClothTool"/"sessions").glob("*.session")):break
   time.sleep(.1)
  else:raise AssertionError(("Migrated project failed to reopen",windows()))
  time.sleep(.7)
  u.ShowWindow(h,4)
  for answer in (7,6):
   replay_command("REMOVE EXACT DUPLICATE COPIES", open_delay=.4, key_delay=.06)
   exact_review(answer==6)
   time.sleep(.8)
  replay_command("SAVE PROJECT", open_delay=.3, key_delay=.06)
  for _ in range(100):
   if len(json.loads(managed.read_text())["items"])==2:break
   time.sleep(.1)
  assert [i["index"] for i in json.loads(managed.read_text())["items"]]==[0,2],windows()
  assert (migrated/record["model"]).read_bytes()==migrated_bytes
  print("Exact duplicate cancel, confirm, protected tag and save passed",flush=True)
  close_and_wait(p,h)
  print("grzyClothTool import and offline reopen passed",flush=True)
  if "VCLOTH_DCT_SINGLE" in os.environ:
   # Keep adjacent real project data out of this manual relocation exercise.
   durty=base/"relocated.dctproj"
   durty.write_bytes(pathlib.Path(os.environ["VCLOTH_DCT_SINGLE"]).read_bytes())
   inputs=base/"standins"
   inputs.mkdir()
   (inputs/"mp_m_freemode_01_mp_m_tls_avs2k^task_003_u.ydd").write_bytes(b"model stand-in")
   (inputs/"task_diff_003_b_uni.ytd").write_bytes(b"texture stand-in")
   p=subprocess.Popen([exe],startupinfo=startup,env=env)
   h=waitfor(lambda t,k:t=="vClothTool")
   time.sleep(.9)
   replay_command("DURTY", open_delay=.3, key_delay=.06)
   for title,value in [("Choose a grzy or Durty",durty),("Choose the clothing folder",inputs)]:
    d=waitfor(lambda t,k:k=="#32770" and t.startswith(title))
    time.sleep(.5)
    select_folder(d,value,title)
   d=waitfor(lambda t,k:k=="#32770" and t.startswith("Import Durty clothing"))
   post(d,0x111,6)
   d=waitfor(lambda t,k:k=="#32770" and t.startswith("Save a managed copy"))
   copy=base/"winter"
   filename(d,copy)
   post(waitfor(lambda t,k:k=="#32770" and t=="Import changed assets?"),0x111,6)
   time.sleep(1)
   garment=json.loads((copy/"winter.vcloth").read_text())["items"][0]
   assert (garment["gender"],garment["slot"],garment["index"])==("male","task",7)
   assert (copy/garment["model"]).read_bytes()==b"model stand-in"
   assert (copy/garment["textures"][0]).read_bytes()==b"texture stand-in"
   time.sleep(.7)
   close_and_wait(p,h)
   print("Durty v5 picker, original filenames, confirmation and managed copy passed",flush=True)
   if "VCLOTH_DCT_SINGLE_ASSETS" in os.environ:
    actual=pathlib.Path(os.environ["VCLOTH_DCT_SINGLE_ASSETS"])
    p=subprocess.Popen([exe,durty],startupinfo=startup,env=env)
    h=waitfor(lambda t,k:t=="vClothTool")
    title="Choose the clothing folder"
    d=waitfor(lambda t,k:k=="#32770" and t.startswith(title))
    time.sleep(.5)
    select_folder(d,actual,title)
    d=waitfor(lambda t,k:k=="#32770" and t.startswith("Import Durty clothing"))
    post(d,0x111,6)
    d=waitfor(lambda t,k:k=="#32770" and t.startswith("Save a managed copy"))
    real=base/"actual"
    submit(d,real,"clothing_project")
    record=json.loads((real/"actual.vcloth").read_text())["items"][0]
    for relative in [record["model"],*record["textures"]]:
     data=(real/relative).read_bytes()
     assert data.startswith(b"RSC7") and data==(actual/pathlib.Path(relative).name).read_bytes()
    time.sleep(1)
    close_and_wait(p,h,timeout=15)
    print("Direct Durty launch and managed copy matched original RSC7 files",flush=True)
  p=subprocess.Popen([exe,project],startupinfo=startup,env=env)
  h=waitfor(lambda t,k:t=="vClothTool")
  for _ in range(80):
   if any(f.stat().st_size==len(str(project).encode()) for f in (base/"vClothTool"/"sessions").glob("*.session")):break
   time.sleep(.1)
  else:raise AssertionError(("Managed project failed to reopen",windows()))
  assert not any(k=="#32770" for _,_,k in windows())
  review=base/"review"
  review.mkdir()
  for index in (21,22):
   (review/f"mp_f_freemode_01^jbib_{index:03}_u.ydd").write_bytes(b"test model")
  before=project.read_bytes()
  time.sleep(.8)
  replay_command("REVIEW FOLDER", open_delay=.3, key_delay=.06)
  title="Review a clothing folder"
  d=waitfor(lambda t,k:k=="#32770" and t.startswith(title))
  select_folder(d,review,title)
  time.sleep(1)
  key(0x1b)
  time.sleep(.4)
  assert p.poll() is None and before==project.read_bytes() and not any(k=="#32770" for _,_,k in windows()),windows()
  print("Review folder picker and Escape preserved saved project",flush=True)
  close_and_wait(p,h)
  print("From FiveM submitted both dialogs, copied assets and reopened offline",flush=True)
  moved=base/"moved"/project.name
  moved.parent.mkdir()
  moved.write_bytes(project.read_bytes())
  p=subprocess.Popen([exe,moved],startupinfo=startup,env=env)
  h=waitfor(lambda t,k:t=="vClothTool")
  title="Choose the moved .assets"
  d=waitfor(lambda t,k:k=="#32770" and t.startswith(title))
  assert u.GetWindowThreadProcessId(d,None)!=u.GetWindowThreadProcessId(h,None)
  time.sleep(.5)
  select_folder(d,dest/(project.name+".assets"),title)
  time.sleep(1)
  assert not u.IsWindow(d)
  assert moved.read_bytes()==project.read_bytes()
  replay_command("SAVE PROJECT", open_delay=.4, key_delay=.06)
  for _ in range(100):
   if (moved.parent/item["model"]).is_file() and (moved.parent/item["textures"][0]).is_file():break
   time.sleep(.1)
  else:raise AssertionError(("Relinked files were not saved",windows()))
  assert (moved.parent/item["model"]).read_bytes()==b"test model"
  assert (moved.parent/item["textures"][0]).read_bytes()==b"test texture"
  time.sleep(.6)
  close_and_wait(p,h)
  print("Moved manifest recovered through folder picker and saved with managed copies",flush=True)
  env=dict(env,LOCALAPPDATA=str(base/"next"))
  p=subprocess.Popen([exe],startupinfo=startup,env=env)
  h=waitfor(lambda t,k:t=="vClothTool")
  time.sleep(.8)
 if "--welcome-frame" in sys.argv:
  u.ShowWindow(h,4)
  time.sleep(.8)
  capture(h).save("target/welcome-frame.png")
  if "--new-burst" not in sys.argv and "--competing-recovery" not in sys.argv:sys.exit(0)
 if "--new-burst" in sys.argv:
  assert u.GetClientRect(h,c.byref(r))
  for cycle in range(3):
   wait_for_new_project_button()
   assert p.poll() is None and not any(k=="#32770" for _,_,k in windows()),windows()
   assert u.GetClientRect(h,c.byref(r))
   assert 0<r.right/2-190*scale<r.right and 0<r.bottom/2-2*scale<r.bottom
   u.SetForegroundWindow(h)
   for _ in range(2):
    click(r.right/2-250*scale,r.bottom/2-75*scale)
   try:
    dialog=waitfor(lambda title,k:k=="#32770" and title.startswith("Save new project"),visible=True)
   except RuntimeError:
    screenshot=pathlib.Path("target")/f"new-burst-timeout-{p.pid}-{cycle + 1}.png"
    if u.IsWindow(h):
     capture(h).save(screenshot)
    print(f"New Project timeout on cycle {cycle + 1}: "
          f"client={r.right}x{r.bottom}, scale={scale}, "
          f"foreground={u.GetForegroundWindow()}, app={h}, screenshot={screenshot}",flush=True)
    raise
   assert u.GetWindowThreadProcessId(dialog,None)!=u.GetWindowThreadProcessId(h,None)
   time.sleep(.4)
   assert [wnd for wnd,_,cls in windows() if cls=="#32770" and u.IsWindowVisible(wnd)]==[dialog],windows()
   result=c.c_size_t()
   assert u.SendMessageTimeoutW(w.HWND(h),0,0,0,2,2000,c.byref(result))
   post(dialog,0x10,0)
   for _ in range(80):
    if not u.IsWindow(dialog):break
    time.sleep(.1)
   time.sleep(.5)
   assert p.poll() is None and not any(k=="#32770" for _,_,k in windows()),windows()
  print("Three rapid New Project double clicks opened one worker dialog each. GPUI responded throughout.")
 d=new(); print('New dialog',d,flush=True)
 post(d,0x10,0)
 for _ in range(80):
  if not u.IsWindow(d):break
  time.sleep(.1)
 assert not u.IsWindow(d),windows()
 time.sleep(.5)
 d=new()
 with tempfile.TemporaryDirectory() as folder:
  path=pathlib.Path(folder)/'wardrobe.vcloth'
  submit(d,path,"wardrobe")
  assert json.loads(path.read_text())=={"items":[],"addon":True,"female":False}
  time.sleep(.6)
  assert p.poll() is None
  print("New, cancel, create and save passed")
  if "--new-burst" in sys.argv:
   # New and Open are text-only controls on the wide toolbar. Locate the
   # first two labels after the title, then verify the actual dialog below.
   rect=w.RECT()
   assert u.GetWindowRect(h,c.byref(rect))
   assert u.SetWindowPos(h,0,0,0,int(1480*scale),rect.bottom-rect.top,0x16)
   original=path.read_bytes()
   for _ in range(40):
    screen=capture(h).convert("L")
    buttons=[]
    if screen.width>=1280*scale:
     for x in range(int(350*scale),screen.width):
      if max(screen.getpixel((x,y)) for y in range(int(8*scale),int(25*scale)))<100:continue
      if not buttons or x-buttons[-1][1]>8*scale:buttons.append([x,x])
      else:buttons[-1][1]=x
     buttons=[b for b in buttons if b[1]-b[0]>16*scale]
     if len(buttons)>=5 and 16*scale<buttons[0][1]-buttons[0][0]<36*scale:break
    time.sleep(.1)
   else:raise AssertionError(("Editor toolbar not ready",buttons))
   left,right=buttons[0]
   assert not any(k=="#32770" for _,_,k in windows()),windows()
   click((left+right)/2,16*scale)
   dialog=waitfor(lambda title,k:k=="#32770" and title.startswith("Save new project"))
   assert u.GetWindowThreadProcessId(dialog,None)!=u.GetWindowThreadProcessId(h,None)
   result=c.c_size_t()
   assert u.SendMessageTimeoutW(w.HWND(h),0,0,0,2,2000,c.byref(result))
   post(dialog,0x10,0)
   for _ in range(80):
    if not u.IsWindow(dialog):break
    time.sleep(.1)
   time.sleep(.5)
   assert p.poll() is None and not any(k=="#32770" for _,_,k in windows()),windows()
   assert path.read_bytes()==original and list(path.parent.glob("*.vcloth"))==[path]
   assert json.loads((pathlib.Path(env["LOCALAPPDATA"])/"vClothTool"/"recent.json").read_text(encoding="utf8"))==[str(path)]
   print("Editor toolbar New opened a separate worker dialog. Cancel preserved the original project.")
  if "--details" in sys.argv:
   def run_command(text):
    replay_command(text, open_delay=.3, key_delay=.04, ctrl_aware=True)
    time.sleep(.45)
   run_command("PROJECT DETAILS")
   key(ord("X"))
   key(0x1b)
   time.sleep(.4)
   run_command("PROJECT DETAILS")
   for i,field in enumerate(["SUMMER","ARTIST","2","NOTES"]):
    if i:key(0x09)
    for ch in field:
     key(ord(ch))
     time.sleep(.05)
   time.sleep(.4)
   click(r.right/2+210*scale,r.bottom-74*scale)
   time.sleep(.5)
   run_command("SAVE PROJECT")
   for _ in range(50):
    data=json.loads(path.read_text())
    if "details" in data:break
    time.sleep(.1)
   assert {k:v.lower() for k,v in data.get("details",{}).items()}==dict(title="summer",author="artist",version="2",notes="notes"),(data,windows())
   print("Project details cancel, tab navigation, apply and save passed")
   run_command("NEW FROM SETTINGS")
   dialog=waitfor(lambda title,k:k=="#32770" and title.startswith("Save new project"))
   other=path.parent/"autumn.vcloth"
   submit(dialog,other,"wardrobe")
   time.sleep(.6)
   fresh=json.loads(other.read_bytes())
   assert fresh["details"]["author"]==data["details"]["author"],fresh
   assert not any(fresh["details"].get(k) for k in ("title","version","notes"))
   assert fresh["items"]==[] and json.loads(path.read_bytes())==data
   print("New from settings kept author, cleared project identity and preserved source")
   if "--restore-snapshot" in sys.argv:
    def restore(answer):
     run_command("RESTORE SNAPSHOT")
     chooser=waitfor(lambda t,k:k=="#32770" and t=="Choose a snapshot to restore")
     filename(chooser,path)
     confirm=waitfor(lambda t,k:k=="#32770" and t=="Restore snapshot?")
     post(confirm,0x111,answer)
     time.sleep(.7)
    restore(7)
    run_command("SAVE PROJECT")
    assert json.loads(other.read_bytes())==fresh
    restore(6)
    assert json.loads(other.read_bytes())==fresh
    run_command("COMPARE WITH SAVED")
    time.sleep(.6)
    key(0x71)
    changes=pathlib.Path(sandbox.name)/"changes.json"
    submit(waitfor(lambda t,k:k=="#32770" and t=="Save As"),changes,"changes.json")
    rows=json.loads(changes.read_bytes())
    assert len(rows)==3 and any(row["path"]=="/details/title" for row in rows),rows
    assert all({"path","before","after"}.issubset(row) for row in rows),rows
    key(0x1b)
    time.sleep(.6)
    run_command("UNDO PROJECT EDIT")
    run_command("SAVE PROJECT")
    assert json.loads(other.read_bytes())==fresh
    run_command("REDO PROJECT EDIT")
    run_command("SAVE PROJECT")
    assert json.loads(other.read_bytes())==data and json.loads(path.read_bytes())==data,(other.read_text(),path.read_text(),data,windows())
    run_command("RESTORE BACKUP")
    time.sleep(.6)
    run_command("SAVE PROJECT")
    for _ in range(50):
     if json.loads(other.read_bytes())==fresh:break
     time.sleep(.1)
    assert json.loads(other.read_bytes())==fresh
    print("Snapshot cancel, compare with saved, Undo, Redo, backup and save passed")
    run_command("TOGGLE LINKED ASSETS")
    run_command("SAVE PROJECT")
    time.sleep(.6)
    changed=json.loads(other.read_bytes())
    assert changed!=fresh and changed!=data
    run_command("RESTORE BACKUP 2 SAVES AGO")
    time.sleep(.6)
    assert json.loads(other.read_bytes())==changed
    run_command("SAVE PROJECT")
    for _ in range(50):
     if json.loads(other.read_bytes())==data:break
     time.sleep(.1)
    assert json.loads(other.read_bytes())==data
    print("Second automatic backup restored after explicit save")
  close_and_wait(p,h,timeout=5)
  p=subprocess.Popen([exe,path],startupinfo=startup,env=env)
  h=waitfor(lambda t,k:t=="vClothTool")
  time.sleep(.6)
  assert not any(k=="#32770" for _,_,k in windows())
  close_and_wait(p,h,timeout=5)
  print("Reopen and exit passed")
  if "--competing-recovery" in sys.argv:
   import uuid, hashlib
   workspace=pathlib.Path(env["LOCALAPPDATA"])/"vClothTool"/"recovery"
   for broken in (False,True):
    original=path.with_name(f"competing {broken}.vcloth")
    original.write_bytes(path.read_bytes())
    draft=pathlib.Path(str(original)+".draft")
    draft.write_text(json.dumps(dict(json.loads(original.read_bytes()),addon=False)))
    local=workspace/hashlib.sha256(str(original).encode("utf8")).hexdigest()/(str(uuid.uuid4())+".pending")
    local.parent.mkdir(parents=True)
    local.write_text("{" if broken else json.dumps(dict(json.loads(original.read_bytes()),female=True)))
    now=time.time()
    for f,age in [(original,30),(draft,20),(local,10)]:
     os.utime(f,(now-age,now-age))
    p=subprocess.Popen([exe,original],startupinfo=startup,env=env)
    h=waitfor(lambda t,k:t=="vClothTool")
    for title in ["Recover local edits?"]+(["Review the next recovery copy?","Recover unsaved edits?"] if broken else []):
     post(waitfor(lambda t,k:k=="#32770" and t==title),0x111,6)
    time.sleep(.8)
    assert original.read_bytes()==path.read_bytes() and draft.exists() and local.exists()
    post(h,0x10,0)
    post(waitfor(lambda t,k:k=="#32770" and t=="Save project changes?"),0x111,6)
    assert p.wait(timeout=12)==0
    result=json.loads(original.read_bytes())
    assert result["female"]==result["addon"]==(not broken),result
    assert local.exists() and draft.exists()==(not broken)
   print("Newest emergency copy won and damaged local copy fell back to draft after confirmation")
  if "--details" in sys.argv or "--stop-after-reopen" in sys.argv:sys.exit(0)
  sessions=pathlib.Path(env["LOCALAPPDATA"])/"vClothTool"/"sessions"
  assert json.loads((sessions.parent/"recent.json").read_text(encoding="utf8"))==[str(path)]
  assert not list(sessions.glob("*.session"))
  def with_project(previous=None, expected=path):
   for _ in range(80):
    if p.poll() is not None:raise RuntimeError(p.returncode)
    if previous is None or not previous.exists():
     for marker in sessions.glob("*.session"):
      try:
       if marker!=previous and marker.stat().st_size==len(str(expected).encode("utf8")):return
      except FileNotFoundError:continue
    time.sleep(.1)
   raise AssertionError("No active project marker")
  p=subprocess.Popen([exe,path.parent],startupinfo=startup,env=env)
  waitfor(lambda t,k:t=="vClothTool")
  with_project()
  p.kill()
  p.wait(timeout=30)
  old=list(sessions.glob("*.session"))
  assert len(old)==1 and old[0].read_text(encoding="utf8")==str(path)
  p=subprocess.Popen([exe],startupinfo=startup,env=env)
  h=waitfor(lambda t,k:t=="vClothTool")
  with_project(old[0])
  assert not old[0].exists()
  time.sleep(.5)
  close_and_wait(p,h,timeout=5)
  assert not list(sessions.glob("*.session"))
  print("Interrupted project recovered and clean exit cleared marker")
  import uuid
  sibling=path.with_name("second project.vcloth")
  sibling.write_bytes(path.read_bytes())
  missing=path.with_name("missing.vcloth")
  marker=sessions/(str(uuid.uuid4())+".session")
  marker.write_text(json.dumps([1,list(map(str,[missing,path,sibling]))]),encoding="utf8")
  expected_tabs=[0,[str(path),str(sibling)]]
  for attempt in range(2):
   p=subprocess.Popen([exe],startupinfo=startup,env=env)
   h=waitfor(lambda t,k:t=="vClothTool")
   with_project(marker,json.dumps(expected_tabs,separators=(",",":"),ensure_ascii=False))
   if attempt==0:
    p.kill()
    p.wait(timeout=30)
    marker,=sessions.glob("*.session")
    assert json.loads(marker.read_text(encoding="utf8"))==expected_tabs
   else:
    time.sleep(.5)
    close_and_wait(p,h,timeout=5)
    assert not list(sessions.glob("*.session"))
  marker=sessions/(str(uuid.uuid4())+".session")
  marker.write_text(json.dumps(expected_tabs),encoding="utf8")
  damaged=pathlib.Path(str(path)+".draft")
  valid=pathlib.Path(str(sibling)+".draft")
  saved=path.read_bytes()
  edited=json.loads(saved)
  edited["female"]=not edited.get("female",False)
  damaged.write_bytes(b"{broken")
  valid.write_text(json.dumps(edited),encoding="utf8")
  p=subprocess.Popen([exe],startupinfo=startup,env=env)
  h=waitfor(lambda t,k:t=="vClothTool")
  for title in ["Recover unsaved edits?","Open saved project instead?","Recover unsaved edits?"]:
   post(waitfor(lambda t,k:k=="#32770" and t==title),0x111,6)
  with_project(marker,json.dumps(expected_tabs,separators=(",",":"),ensure_ascii=False))
  time.sleep(.6)
  post(h,0x10,0)
  post(waitfor(lambda t,k:k=="#32770" and t=="Save project changes?"),0x111,6)
  assert p.wait(timeout=10)==0
  assert path.read_bytes()==saved and damaged.read_bytes()==b"{broken"
  assert json.loads(sibling.read_bytes())["female"]==edited["female"] and not valid.exists()
  damaged.unlink()
  print("Saved background draft while preserving damaged active draft and original project")
  sibling.unlink()
  print("Two tabs restored in order with original selection after missing file and forced exit")
  # Exercise the command palette on the test window only. Do not inject
  # system-wide modifier keys into the user's foreground application.
  p=subprocess.Popen([exe,path],startupinfo=startup,env=env)
  h=waitfor(lambda t,k:t=="vClothTool")
  with_project()
  time.sleep(.8)
  key(0x70)
  time.sleep(.25)
  external=json.loads(path.read_text())
  external["female"]=not external.get("female",False)
  path.write_text(json.dumps(external))
  for letter in "RELOAD FROM DISK":
   key(ord(letter))
   time.sleep(.06)
  key(0x0d)
  time.sleep(.9)
  replay_command("SAVE AS", open_delay=.25, key_delay=.08)
  d=waitfor(lambda t,k:k=="#32770" and t=="Save as and open in a new tab")
  copy=path.with_name("custom copy.vcloth")
  submit(d,copy,"wardrobe_copy")
  # The live session marker is exclusively locked. Check the expected
  # length and independently verify its path through the recent list.
  with_project(expected=json.dumps([1,[str(path),str(copy)]],separators=(",",":"),ensure_ascii=False))
  for _ in range(80):
   if json.loads((sessions.parent/"recent.json").read_text(encoding="utf8"))[:2]==[str(copy),str(path)]:break
   time.sleep(.1)
  else:raise AssertionError("Copy did not become the active project")
  assert json.loads(copy.read_text())==json.loads(path.read_text())
  # The recent list is persisted before the dialog worker hands back the tab.
  time.sleep(.6)
  close_and_wait(p,h)
  assert not list(sessions.glob("*.session"))
  print("Reload from disk, Save As dialog, active copy and clean exit passed")
  if "--resource" in sys.argv:
   import zipfile
   p=subprocess.Popen([exe,path.parent],startupinfo=startup,env=env)
   h=waitfor(lambda t,k:t=="vClothTool")
   d=waitfor(lambda t,k:k=="#32770" and t=="Choose a clothing project")
   # The shell creates the dialog before it starts processing cancellation.
   for _ in range(80):
    if u.IsWindowVisible(d) and u.IsWindowEnabled(d):break
    time.sleep(.1)
   post(d,0x10,0)
   for _ in range(80):
    if not u.IsWindow(d) or p.poll() is not None:break
    time.sleep(.1)
   assert not u.IsWindow(d) and p.poll() is None,(p.poll(),windows())
   close_and_wait(p,h)
   resource_zip=path.parent/"wardrobe.zip"
   with zipfile.ZipFile(resource_zip,"w",compression=zipfile.ZIP_DEFLATED) as z:
    z.writestr("wardrobe/fxmanifest.lua","fx_version 'cerulean'\ngame 'gta5'\nclient_script 'client.lua'\n")
    z.writestr("wardrobe/client.lua","-- not a managed asset")
    z.writestr("wardrobe/stream/mp_f_freemode_01/jbib_000_u.ydd",b"wrapped model")
    z.writestr("wardrobe/stream/mp_f_freemode_01/jbib_diff_000_a_uni.ytd",b"wrapped texture")
   p=subprocess.Popen([exe,resource_zip],startupinfo=startup,env=env)
   h=waitfor(lambda t,k:t=="vClothTool")
   d=waitfor(lambda t,k:k=="#32770" and t.startswith("Choose a new folder for the imported project"))
   unpacked=path.parent/"wrapped_pack"
   submit(d,unpacked,"imported_pack")
   managed=unpacked/(unpacked.name+".vcloth")
   with_project(expected=managed)
   time.sleep(.6)
   close_and_wait(p,h)
   resource_zip.unlink()
   p=subprocess.Popen([exe,managed],startupinfo=startup,env=env)
   h=waitfor(lambda t,k:t=="vClothTool")
   with_project(expected=managed)
   garment,=json.loads(managed.read_text(encoding="utf8"))["items"]
   assert garment["gender"]=="female" and garment["slot"]=="jbib"
   texture,=garment["textures"]
   for relative,data in [(garment["model"],b"wrapped model"),(texture,b"wrapped texture")]:
    asset=(unpacked/relative).resolve()
    assert asset.is_relative_to((unpacked/(managed.name+".assets")).resolve())
    assert asset.read_bytes()==data
   assert not list(unpacked.rglob("*.lua"))
   time.sleep(.6)
   close_and_wait(p,h)
   print("Wrapped FiveM ZIP reopened offline with managed clothing and no scripts",flush=True)
   archive=path.parent/"clothes.ZIP"
   model="project.vcloth.assets/0/jbib_000_u.ydd"
   rig=os.environ.get("VCLOTH_RIG_SAMPLE")
   model_bytes=pathlib.Path(rig).read_bytes() if rig else b"model from archive"
   pair=os.environ.get("VCLOTH_COMPARE_SAMPLES")
   textures={}
   if pair:
    for variation,source in zip("ab",pair.split(os.pathsep),strict=True):
     textures[f"project.vcloth.assets/0/jbib_diff_000_{variation}_uni.ytd"]=pathlib.Path(source).read_bytes()
   with zipfile.ZipFile(archive,"w") as z:
    z.writestr("project.vcloth",json.dumps(dict(addon=True,items=[dict(model=model,textures=list(textures),gender="female",slot="jbib",index=0,suffix="u")])))
    for name,data in textures.items():z.writestr(name,data)
    z.writestr(model,model_bytes)
   p=subprocess.Popen([exe,archive],startupinfo=startup,env=env)
   h=waitfor(lambda t,k:t=="vClothTool")
   d=waitfor(lambda t,k:k=="#32770" and t.startswith("Choose a new folder for the imported project"))
   imported=path.parent/"restored"
   submit(d,imported,"imported_pack")
   restored=imported/"project.vcloth"
   with_project(expected=restored)
   record=json.loads(restored.read_text())["items"][0]
   assert (imported/record["model"]).read_bytes()==model_bytes
   def type_and_accept(value):
    for letter in value:
     key(ord(letter))
     time.sleep(.06)
    key(0x0d)
    time.sleep(.5)
   time.sleep(.6)
   if pair:
    key(0x70)
    time.sleep(.3)
    if rig:
     output=path.parent/"build_review"
     output.mkdir()
     type_and_accept("BUILD RESOURCE")
     d=waitfor(lambda t,k:k=="#32770")
     time.sleep(.5)
     select_folder(d,output,"")
     review=waitfor(lambda t,k:k=="#32770" and t=="Build resource")
     text=[]
     @c.WINFUNCTYPE(w.BOOL,w.HWND,w.LPARAM)
     def read_summary(control,l):
      field=c.create_unicode_buffer(2048)
      u.SendMessageW(control,13,len(field),field)
      text.append(field.value)
      return True
     u.EnumChildWindows(review,read_summary,0)
     size=(len(model_bytes)+sum(map(len,textures.values())))/1048576
     assert any(f"3 source references · {size:.1f} MiB" in value for value in text),str(text)[:600]
     post(review,0x111,2)
     time.sleep(.6)
     assert not list(output.iterdir())
     print("Build source count, size and cancellation passed",flush=True)
     key(0x70)
     time.sleep(.3)
    type_and_accept("ADD TEXTURE VARIATIONS")
    d=waitfor(lambda t,k:k=="#32770" and t=="Add texture variations")
    assert u.GetWindowThreadProcessId(d,None)!=u.GetWindowThreadProcessId(h,None)
    post(d,0x10,0)
    for _ in range(80):
     if not u.IsWindow(d):break
     time.sleep(.1)
    assert not u.IsWindow(d)
    time.sleep(.6)
    key(0x70)
    time.sleep(.3)
    type_and_accept("PIN TEXTURE")
    key(0x20)
    time.sleep(.6)
    key(0x70)
    time.sleep(.3)
    type_and_accept("COMPARE TEXTURES")
    time.sleep(.8)
    key(0x1b)
    time.sleep(.5)
    key(0x70)
    time.sleep(.3)
    type_and_accept("EXPORT VARIATION THUMBNAILS")
    d=waitfor(lambda t,k:k=="#32770" and t=="Choose a new folder for variation thumbnails")
    output=path.parent/"variation-pngs"
    submit(d,output,"thumbnails")
    for _ in range(300):
     if output.exists():break
     time.sleep(.1)
    rows=[json.loads(line) for line in (output/"thumbnails.jsonl").read_text(encoding="utf8").splitlines()]
    assert [row["texture_id"] for row in rows]==[0,1]
    assert [row["drawable_id"] for row in rows]==[0,0]
    assert [row["texture"] for row in rows]==[pathlib.Path(name).name for name in textures]
    images=[(output/row["file"]).read_bytes() for row in rows]
    assert all(data.startswith(b"\x89PNG") and data[16:24]==(512).to_bytes(4,"big")*2 for data in images)
    assert images[0]!=images[1]
    print("Variation thumbnails and index passed",flush=True)
    time.sleep(.6)
    key(0x70)
    time.sleep(.3)
    type_and_accept("EXPORT SOURCE TEXTURES AS DDS")
    d=waitfor(lambda t,k:k=="#32770" and t.startswith("Choose a new folder for DDS images · "))
    originals=path.parent/"source-dds"
    submit(d,originals,"textures_dds")
    for _ in range(300):
     if originals.exists():break
     time.sleep(.1)
    decoded=[json.loads(s) for s in (originals/"textures.jsonl").read_text(encoding="utf-8").splitlines()]
    assert {r["position"] for r in decoded if r["kind"]=="variation"}=={0,1}
    assert all((originals/r["file"]).read_bytes().startswith(b"DDS ") for r in decoded)
    print("Source texture command exported both original DDS variations",flush=True)
    time.sleep(.6)
   if rig:
    key(0x70)
    time.sleep(.3)
    type_and_accept("SAVE FOUR VIEWS PNG")
    d=waitfor(lambda t,k:k=="#32770" and t=="Save As")
    assert u.GetWindowThreadProcessId(d,None)!=u.GetWindowThreadProcessId(h,None)
    sheet=imported/"views.png"
    submit(d,sheet,"four-views")
    for _ in range(400):
     if sheet.exists():break
     time.sleep(.1)
    data=sheet.read_bytes()
    assert data.startswith(b"\x89PNG") and data[16:24]==(1600).to_bytes(4,"big")*2
    print("Four-view PNG export passed",flush=True)
    time.sleep(.6)
   for command in ("OUTFIT PREVIEW","SHOW CHECKS","TEXTURE TOOLS","PROJECT SETTINGS","BATCH EDIT GARMENTS","EDIT ITEM","MODEL FILES AND PHYSICS","SOURCE AND EXPORT IDS","EDIT GARMENT NAME"):
    key(0x70)
    time.sleep(.3)
    type_and_accept(command)
   type_and_accept("FIELD JACKET")
   if rig:
    # Hold the worker in Save As while closing a dirty document.
    key(0x70)
    time.sleep(.3)
    type_and_accept("SAVE FOUR VIEWS PNG")
    d=waitfor(lambda t,k:k=="#32770" and t=="Save As")
    post(h,0x10,0)
    time.sleep(.4)
    assert p.poll() is None and u.IsWindow(d)
    post(d,0x10,0)
    prompt=waitfor(lambda t,k:k=="#32770" and t=="Save project changes?")
    post(prompt,0x10,0)
    time.sleep(.6)
    assert p.poll() is None and not u.IsWindow(prompt)
    assert json.loads(restored.read_text())["items"][0]==record
    print("Queued close preserved unsaved edits after Cancel",flush=True)
    # The image job may finish while a separate native operation owns the tabs.
    key(0x70)
    time.sleep(.3)
    type_and_accept("SAVE FOUR VIEWS PNG")
    image_dialog=waitfor(lambda t,k:k=="#32770" and t=="Save As")
    post(h,0x10,0)
    key(0x70)
    time.sleep(.3)
    type_and_accept("SAVE AS")
    project_dialog=waitfor(lambda t,k:k=="#32770" and t=="Save as and open in a new tab")
    post(image_dialog,0x10,0)
    for _ in range(100):
     if not u.IsWindow(image_dialog):break
     time.sleep(.05)
    assert not u.IsWindow(image_dialog) and u.IsWindow(project_dialog)
    post(project_dialog,0x10,0)
    prompt=waitfor(lambda t,k:k=="#32770" and t=="Save project changes?")
    post(prompt,0x10,0)
    time.sleep(.6)
    assert p.poll() is None and not u.IsWindow(prompt)
    assert json.loads(restored.read_text())["items"][0]==record
    print("Queued close survived overlapping image and project dialogs",flush=True)
    key(0x70)
    time.sleep(.3)
    type_and_accept("FRONT VIEW")
    key(ord("R"))
    time.sleep(1.4)
    key(ord("R"))
    time.sleep(.4)
    key(0x70)
    time.sleep(.3)
    type_and_accept("SAVE CAMERA")
    # Save the edits while export is open. The earlier close request must
    # not silently exit once the document becomes clean.
    key(0x70)
    time.sleep(.3)
    type_and_accept("SAVE FOUR VIEWS PNG")
    image_dialog=waitfor(lambda t,k:k=="#32770" and t=="Save As")
    post(h,0x10,0)
   key(0x70)
   time.sleep(.3)
   type_and_accept("SAVE PROJECT")
   for _ in range(100):
    saved=json.loads(restored.read_text())["items"][0]
    if saved.get("labels",{}).get("en","").lower()=="field jacket":break
    time.sleep(.1)
   else:raise AssertionError(saved)
   if rig:
    assert u.IsWindow(image_dialog)
    post(image_dialog,0x10,0)
    for _ in range(100):
     if not u.IsWindow(image_dialog):break
     time.sleep(.05)
    assert not u.IsWindow(image_dialog) and p.poll() is None
    yaw,pitch,zoom=json.loads(restored.read_text())["camera"]["angles_zoom"]
    assert 0.05<yaw<2.5 and abs(pitch)<.001,(yaw,pitch,zoom)
    print("Front view, R rotation and saved viewpoint passed",yaw,flush=True)
   # Windows can normalize ZIP separators when writing managed paths.
   assert (imported/saved["model"]).name==(imported/record["model"]).name
   assert (imported/saved["model"]).read_bytes()==model_bytes
   assert [(imported/t).read_bytes() for t in saved["textures"]]==list(textures.values())
   print("Keyboard name editing and save passed",flush=True)
   time.sleep(.5)
   for command in ("DUPLICATE GARMENT","EDIT GARMENT NAME"):
    key(0x70)
    time.sleep(.3)
    type_and_accept(command)
   type_and_accept("RAIN JACKET")
   key(0x70)
   time.sleep(.3)
   type_and_accept("SAVE PROJECT")
   for _ in range(100):
    copied=json.loads(restored.read_text())["items"]
    if len(copied)==2:break
    time.sleep(.1)
   else:raise AssertionError(copied)
   if rig:
    print("Saved during pending image close and continued editing",flush=True)
   assert copied[0]==saved
   assert copied[1]["index"]==1 and copied[1]["labels"]["en"].lower()=="rain jacket",copied
   assert (imported/copied[1]["model"]).read_bytes()==model_bytes
   time.sleep(.5)
   for command in ("FIND MATCHING MODELS","RENAME MARKED GARMENTS"):
    key(0x70)
    time.sleep(.3)
    type_and_accept(command)
   key(0x09)
   time.sleep(.2)
   type_and_accept("FR")
   type_and_accept("VESTE")
   key(0x70)
   time.sleep(.3)
   type_and_accept("SAVE PROJECT")
   for _ in range(100):
    renamed=json.loads(restored.read_text())["items"]
    if all("fr" in item["labels"] for item in renamed):break
    time.sleep(.1)
   else:raise AssertionError(renamed)
   for ordinal,(old,new) in enumerate(zip(copied,renamed,strict=True),1):
    assert new["labels"]["fr"].lower()==f"veste {ordinal:03d}"
    assert new["labels"]["en"]==old["labels"]["en"] and new["model"]==old["model"]
   print("Bulk names preserved source paths and English names",flush=True)
   time.sleep(.5)
   close_and_wait(p,h)
   p=subprocess.Popen([exe,restored],startupinfo=startup,env=env)
   h=waitfor(lambda t,k:t=="vClothTool")
   with_project(expected=restored)
   assert json.loads(restored.read_text())["items"]==renamed
   print("Independent garment copy and reopen passed",flush=True)
   # A single close during mesh loading must survive the worker handoff.
   close_and_wait(p,h,timeout=12)
   print("Multiple-project picker, project ZIP launch and renamed project reopen passed",flush=True)
  if "--cancel" in sys.argv:
   # Each unique path forces a full hash. Hard links keep the physical
   # fixture small while providing a measurable lower bound for completion.
   payload=path.parent/"payload.ydd"
   size=8*1024*1024
   payload.write_bytes(b"RSC7"+bytes(size-4))
   items=[]
   for i in range(512):
    asset=path.parent/f"sample{i}.ydd"
    os.link(payload,asset)
    items.append(dict(model=asset.name,textures=[],gender="male",slot="jbib",index=i,suffix="u"))
   original=json.dumps({"items":items,"addon":True}).encode()
   path.write_bytes(original)
   p=subprocess.Popen([exe,path],startupinfo=startup,env=env)
   h=waitfor(lambda t,k:t=="vClothTool")
   with_project()
   u.GetClientRect(h,c.byref(r))
   scale=u.GetDpiForWindow(h)/96
   u.ShowWindow(h,4)
   # Wait for the automatic scan, then trigger the command and the inline Recheck.
   time.sleep(.4)
   click(r.right-70*scale,50*scale)
   wait_for_check_results(h)
   for method in ("Validate project","Recheck"):
    if method=="Validate project":
     key(0x70)
     time.sleep(.35)
     for ch in method.upper():
      key(ord(ch))
      time.sleep(.055)
    before=bytes_read()
    if method=="Validate project":key(13)
    else:click(r.right-317*scale,143*scale)
    # Only click after both I/O and the actual Pack health button appear.
    for _ in range(100):
     frame=capture(h)
     x,y=int(r.right-34*scale),int(113*scale)
     button=frame.crop((x-18,y-11,x+18,y+11))
     if bytes_read()-before>=4*size and button.getpixel((1,1))==(48,48,48):break
     time.sleep(.01)
    else:raise AssertionError((method,"No background validation or Cancel button"))
    click(x,y)
    wait_for_check_results(h)
    # Save as also cancels outstanding checks, so prove reads stopped first.
    time.sleep(.3)
    read=bytes_read()-before
    assert read<len(items)*size,(method,"Validation reached the end",read)
    replay_command("SAVE AS")
    d=waitfor(lambda t,k:k=="#32770" and t=="Save as and open in a new tab")
    for _ in range(80):
     if u.IsWindowVisible(d) and u.IsWindowEnabled(d):break
     time.sleep(.1)
    post(d,0x10,0)
    for _ in range(80):
     if not u.IsWindow(d):break
     time.sleep(.1)
    assert not u.IsWindow(d)
    wait_for_check_results(h)
    assert path.read_bytes()==original
    print(method,"stopped validation after",read,"bytes. Save As responded.",flush=True)
   close_and_wait(p,h)
   assert path.read_bytes()==original
   assert not list(sessions.glob("*.session"))
   assert not (sessions.parent/"last-crash.json").exists()
  if "--gpu" in sys.argv:
   gpu_check(path,sessions,with_project)
finally:
 if p.poll()==None:p.kill();p.wait()
 crash=pathlib.Path(env["LOCALAPPDATA"])/"vClothTool"/"last-crash.json"
 if crash.exists():print(crash.read_text(),flush=True)
 sandbox.cleanup()

