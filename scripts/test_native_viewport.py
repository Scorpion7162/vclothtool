"""Windows viewport smoke test. Run against a release executable at 100% DPI.
Uses a temporary project and posts mouse events to the test-owned window only.
Pass --stress for a 240 Hz input stream and accepted-frame timing.
These timings include the UI round trip but do not measure monitor refresh.
Requires Pillow. Defaults to a bundled head unless VCLOTH_RIG_SAMPLE is set.
Pass --female --full-hd --shirt MODEL.ydd --texture DIFFUSE.ytd for a
textured female garment. Use --output DIR to isolate captures between runs.
Use --direct-playback to require direct GPU delivery and a settled pause frame.
Use --stress --display-probe for visible motion checks (scripts/display_probe.md).
Use --handoff target/rencloth target/rencloth2 to open an offline shared project.
"""
import argparse, ctypes as c, time, subprocess, tempfile, pathlib, os, json, zipfile
from ctypes import wintypes as w
if not __debug__:
 raise SystemExit("Run viewport checks with Python assertions enabled")
if __package__:
 from .win32_fixture import capture, post, windows_for_pid
else:
 from win32_fixture import capture, post, windows_for_pid
u=c.windll.user32
startup=subprocess.STARTUPINFO()
startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
startup.wShowWindow=0
parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument("exe",type=pathlib.Path)
parser.add_argument("--turntable-seconds",type=int,choices=range(1,61),metavar="SECONDS",
                    help="Measure turntable throughput separately from mouse orbit and playback.")
parser.add_argument("--stress-seconds",type=int,choices=range(2,121),metavar="SECONDS",
                    help="Duration of mouse orbit and run measurements in an isolated test")
parser.add_argument("--check-rate",action="store_true",help="Compare the viewport meter to distinct GPUI draw traces.")
parser.add_argument("--min-accepted",type=float,default=0,help="Minimum accepted fps for timed stages")
parser.add_argument("--min-drawn",type=float,default=0,help="Minimum distinct GPUI image sets drawn per second")
parser.add_argument("--pin-shirt",type=pathlib.Path,help="Pin a second garment for clipping layer navigation.")
parser.add_argument("--expect-pair",action="store_true",help="Require a crossing and check the pair view.")
parser.add_argument("--frame-crossings",action="store_true",help="Require a crossing, focus it and verify that Clear restores the camera.")
parser.add_argument("--clipping-scan",action="store_true",help="Scan the paused run and navigate its crossing samples.")
parser.add_argument("--fitting-cycles",action="store_true",
                    help="Check held poses, animated fitting cycles, pause and a movement transition.")
parser.add_argument("--display-probe",action="store_true",
                    help="Measure visible orbit and playback on the primary display. Requires --stress.")
parser.add_argument("--empty-overrides",action="store_true",
                    help="Test standalone launch with empty and texture-only custom ped folders")
for option in ["stress","direct","direct-playback","adaptive-budget","skin-check","bundled","female","full-hd","standalone"]:
 parser.add_argument("--"+option,action="store_true")
garment=parser.add_mutually_exclusive_group()
garment.add_argument("--shirt",type=pathlib.Path)
garment.add_argument("--trousers",type=pathlib.Path)
garment.add_argument("--handoff",nargs=2,type=pathlib.Path,metavar=("FEMALE_DIR","MALE_DIR"))
parser.add_argument("--sender-exe",type=pathlib.Path,help="Use an older portable build for the sender")
parser.add_argument("--texture",type=pathlib.Path)
parser.add_argument("--output",type=pathlib.Path,default=pathlib.Path("target"))
args=parser.parse_args()
if args.check_rate and not (args.stress and args.min_drawn and (args.stress_seconds or 0)>=3):parser.error("--check-rate needs --stress, --min-drawn and at least 3 stress seconds")
if args.stress_seconds and args.display_probe:parser.error("The physical probe uses fixed timing")
if (args.min_accepted or args.min_drawn or args.stress_seconds) and not args.stress:parser.error("Rate thresholds require --stress")
if args.sender_exe and not args.handoff:parser.error("--sender-exe requires --handoff")
if args.handoff:
 if args.texture:parser.error("Handoff uses the supplied folders' textures")
 args.standalone=True
if args.display_probe:
 if not args.stress:parser.error("--display-probe requires --stress")
 probe_exe=pathlib.Path(__file__).resolve().parents[1]/"target/display_probe.exe"
 if not probe_exe.is_file():parser.error("Build target/display_probe.exe first (scripts/display_probe.md)")
 args.bundled=True
if args.empty_overrides:
 args.standalone=True
if args.frame_crossings:args.clipping_scan=True
if args.direct_playback or args.standalone or args.fitting_cycles or args.clipping_scan:
 args.bundled=True
exe=args.exe.resolve()
args.output.mkdir(parents=True,exist_ok=True)
sandbox=tempfile.TemporaryDirectory()
env=dict(os.environ,LOCALAPPDATA=sandbox.name)


import shutil, math, re, statistics
from PIL import ImageChops
env["VCLOTH_PROFILE"]="1"
root=pathlib.Path(sandbox.name)
cwd=None
if args.standalone:
 package=root/"Vêtements 你好"
 cwd=root/"empty working directory"
 package.mkdir()
 cwd.mkdir()
 exe=pathlib.Path(shutil.copyfile(exe,package/"vClothTool.exe"))
 windows=pathlib.Path(os.environ["SystemRoot"])
 env={k:v for k,v in env.items() if not k.upper().startswith("VCLOTH")}
 env.update(PATH=os.pathsep.join(map(str,[windows/"System32",windows])),
            VCLOTH_PROFILE="1", USERPROFILE=str(root), HOME=str(root),
            LOCALAPPDATA=str(root/"Local"), APPDATA=str(root/"Roaming"),
            TEMP=str(root/"Temp"), TMP=str(root/"Temp"))
 for key in ("LOCALAPPDATA","APPDATA","TEMP"):
  pathlib.Path(env[key]).mkdir()
if args.turntable_seconds or args.min_drawn:env["GPUI_TRACE_IMAGES"]="1"
gender="female" if args.female else "male"
if args.empty_overrides:
 name=f"mp_{gender[0]}_freemode_01"
 local=package/"peds"/name
 profile=pathlib.Path(env["LOCALAPPDATA"])/"vClothTool"/"peds"/name
 local.mkdir(parents=True)
 profile.mkdir(parents=True)
 sentinel=profile/"head_diff_000_a_uni.ytd"
 sentinel.write_bytes(b"preserve")
if args.handoff:
 if __package__:
  from .handoff_fixture import transfer
 else:
  from handoff_fixture import transfer
 project=transfer(exe,args.handoff,root,env,cwd,args.sender_exe)
 gender="shared project"
else:
 slot,suffix=("jbib","u") if args.shirt else ("head","r")
 if args.trousers:slot,suffix="lowr","r"
 model=args.shirt or args.trousers or env.get("VCLOTH_RIG_SAMPLE")
 if model:
  shutil.copyfile(model,root/"sample.ydd")
 else:
  with zipfile.ZipFile(pathlib.Path(__file__).resolve().parents[1]/"assets"/"freemode.zip") as rigs:
   (root/"sample.ydd").write_bytes(rigs.read(f"mp_{gender[0]}_freemode_01/head_000_r.ydd"))
 if args.texture:
  shutil.copyfile(args.texture,root/"sample.ytd")
 project=root/"native.vcloth"
 project.write_text(json.dumps(dict(addon=True,items=[dict(gender=gender,slot=slot,index=0,suffix=suffix,model="sample.ydd",textures=["sample.ytd"] if args.texture else [])])))
if args.expect_pair:assert args.pin_shirt
if args.pin_shirt:
 assert args.clipping_scan and args.trousers
 fixture=json.loads(project.read_bytes())
 shutil.copyfile(args.pin_shirt,root/"pinned.ydd")
 fixture["items"].append(dict(gender=gender,slot="jbib",index=0,suffix="u",model="pinned.ydd",textures=[],keep_preview=0))
 project.write_text(json.dumps(fixture))
log=open(args.output/"native-window-profile.log","wb")
p=subprocess.Popen([exe,project],startupinfo=startup,env=env,cwd=cwd,stderr=log,stdout=log)
def windows():
 return windows_for_pid(p.pid)

def waitfor(pred):
 for _ in range(80):
  for h,title,cls in windows():
   if pred(title,cls):return h
  if p.poll() is not None:break
  time.sleep(.1)
 raise RuntimeError((p.poll(),windows()))

def drawn(label,chunk,elapsed):
 # Only the viewport changes during a timed span. A redraw of the
 # same image set is not a fresh frame, even if draw() returned twice.
 if not (args.turntable_seconds or args.min_drawn):return
 rows=re.findall(rb"^gpui draw returned images=\[([0-9, ]+)\]$",chunk,re.MULTILINE)
 count=len(set(rows))
 rate=count/elapsed
 print(f"{label} GPUI: {count} distinct image sets in {elapsed:.3f}s, {rate:.1f}/s ({len(rows)} draws)")
 assert count and rate>=args.min_drawn,(label,rate,args.min_drawn)
 if args.check_rate and label in ("Orbit","Run"):
  # Skip the first, possibly partial, interval. Compare complete samples with
  # the independent set of images the platform drew over the same interval.
  markers=list(re.finditer(rb"^viewport rate draws=(\d+) elapsed_us=(\d+) fps=(\d+)",chunk,re.MULTILINE))
  assert len(markers)>=2,(label,"Missing complete viewport rate samples")
  for prev,now in zip(markers,markers[1:]):
   measured,micros,fps=map(int,now.groups())
   actual=len(set(re.findall(rb"^gpui draw returned images=\[([0-9, ]+)\]$",chunk[prev.end():now.start()],re.MULTILINE)))
   # One prior image may be repainted at the start of the sample.
   assert abs(actual-measured)<=1,(label,measured,actual)
   assert abs(measured*1_000_000/micros-fps)<=.51,(label,measured,micros,fps)
   print(f"{label} meter {fps} fps, {measured} draws, trace {actual}")

def check_display(path,spans):
 # CPython 3.10+ on Windows and DXGI LastPresentTime both use system-wide QPC.
 with path.open() as f:
  width,height,numerator,denominator=map(int,f.readline().split())
  rows=[tuple(map(float,line.split())) for line in f]
 hz=numerator/denominator
 print(f"Primary display {width}×{height} at {hz:.3f} Hz")
 failures=[]
 for name,begin,seconds in spans:
  frames=[row for row in rows if begin<=row[0]<begin+seconds]
  assert frames,f"No DXGI samples for {name}"
  assert all(clear for _,_,_,clear in frames),f"Test window moved or obscured during {name}"
  # Count only observed changes. Coalesced desktop updates cannot establish
  # that the garment changed, so never credit them towards the threshold.
  changes=sum(changed>=300 for _,_,changed,_ in frames)
  accumulated=sum(n for _,n,_,_ in frames)
  rate=changes/seconds
  print(f"{name} at QPC {begin:.9f}: {changes} changes in {seconds:.6f}s, "
        f"{rate:.2f} visible fps ({len(frames)} samples, {accumulated:.0f} accumulated)")
  if rate<120:failures.append(name)
 if hz<120:
  print("SKIP 120 fps requirement: primary refresh below 120 Hz")
 else:
  assert not failures,"Below 120 visible fps during "+", ".join(failures)

probe=probe_log=None
spans=[]
try:
 h=waitfor(lambda t,k:t=="vClothTool")
 u.ShowWindow(h,4)
 width,height=(1920,1080) if args.full_hd else (1280,900)
 if args.display_probe:
  # A powered-down monitor produces no DXGI desktop samples. Keep the
  # display awake only during this probe, then reset this thread's request.
  assert c.windll.kernel32.SetThreadExecutionState(0x80000003)
  # Position the window on the primary display without activating it.
  assert u.SetWindowPos(h,0,0,0,width,height,0x10)
  probe_log=open(args.output/"display-probe.log","wb")
  probe=subprocess.Popen([probe_exe,str(h),str(p.pid)],stdout=probe_log,
                         creationflags=subprocess.CREATE_NO_WINDOW)
 else:
  u.SetWindowPos(h,0,0,0,width,height,0x16)
 time.sleep(3)
 if probe:
  assert probe.poll() is None and os.fstat(probe_log.fileno()).st_size,"Display probe did not initialise"
 def play(command="PLAY ANIMATION"):
  for vk in [0x70,*map(ord,command),0x0d]:
   bits=(u.MapVirtualKeyW(vk,0)<<16)|1
   post(h,0x100,vk,bits)
   post(h,0x101,vk,bits|0xc0000000)
   time.sleep(.35 if vk==0x70 else .055)
 if args.adaptive_budget:
  for command in ("CYCLE GPU MEMORY BUDGET","CYCLE TEXTURE QUALITY","CYCLE TEXTURE QUALITY"):
   play(command)
   time.sleep(.7)
  updates=[line for line in pathlib.Path(log.name).read_bytes().splitlines() if line.startswith(b"viewport ") and b"moving=false" in line]
  assert updates and b"128 MiB" in updates[-1],updates[-1:]
  print("Auto texture test",updates[-1].decode(errors="replace"))
 before=capture(h)
 if not probe:before.save(args.output/"native-before.png")
 x,y=before.width//2-24,before.height//2
 region=(x-230,y-225,x+230,y+225)
 post(h,0x200,0,x|(y<<16))
 post(h,0x201,1,x|(y<<16))
 stress=args.stress
 profile_path=pathlib.Path(log.name)
 offset=profile_path.stat().st_size
 start=time.perf_counter()
 steps=1440 if probe else 480 if stress else 60
 j=0
 while (time.perf_counter()-start<args.stress_seconds if args.stress_seconds else j<steps):
  j+=1
  dx=int(145*math.sin(j/55)) if stress else 3*j
  post(h,0x200,1,(x+dx)|(y<<16))
  time.sleep(1/240 if stress else .025)
 duration=time.perf_counter()-start
 spans.append(("Orbit",start,duration))
 end=profile_path.stat().st_size
 if args.stress_seconds:
  # End at a known non-zero angle outside the measurement window.
  dx=130
  post(h,0x200,1,(x+dx)|(y<<16))
  time.sleep(.12)
 during=capture(h)
 if not probe:during.save(args.output/"native-during.png")
 post(h,0x202,0,(x+dx)|(y<<16))
 time.sleep(1.2)
 after=capture(h)
 if not probe:after.save(args.output/"native-after.png")
 def delta(a,b):
  return sum(ImageChops.difference(a,b).crop(region).convert("L").histogram()[12:])
 print("before-motion, before-after, motion-after",delta(before,during),delta(before,after),delta(during,after))
 assert delta(before,during)>300 and delta(before,after)>300
 orbit_end=profile_path.stat().st_size
 if args.turntable_seconds:
  def toggle_turntable():
   vk=ord("R")
   bits=(u.MapVirtualKeyW(vk,0)<<16)|1
   post(h,0x100,vk,bits)
   post(h,0x101,vk,bits|0xc0000000)
  toggle_turntable()
  time.sleep(.6)
  a=capture(h)
  if args.turntable_seconds%12==0:time.sleep(.3)
  first=profile_path.stat().st_size
  began=time.perf_counter()
  time.sleep(args.turntable_seconds)
  elapsed=time.perf_counter()-began
  stop=profile_path.stat().st_size
  b=capture(h)
  toggle_turntable()
  time.sleep(.65)
  still=capture(h)
  time.sleep(.35)
  assert delta(still,capture(h))<300,"Turntable kept moving after stop"
  assert delta(a,b)>300,"No rotation"
  chunk=profile_path.read_bytes()[first:stop]
  drawn("Turntable",chunk,elapsed)
  timed=chunk.splitlines()
  moving=[line for line in timed if line.startswith(b"viewport ") and b"moving=true" in line]
  assert moving and all(b"direct" in line for line in moving)
  print(f"Turntable: {len(moving)/elapsed:.1f} accepted fps over {elapsed:.2f}s")
  settled=[line for line in profile_path.read_bytes()[stop:].splitlines() if line.startswith(b"viewport ")]
  assert settled and b"moving=false" in settled[-1] and b"direct" not in settled[-1],"No full-quality still"
  assert len(moving)/elapsed>=args.min_accepted,"Turntable below requested rate"
 if args.bundled:
  cache=pathlib.Path(env["LOCALAPPDATA"])/"vClothTool/cache/freemode"
  assert len(list(cache.rglob("*.ydd")))==80 and len(list(cache.rglob("*.ytd")))==74, cache
  play()
  if args.check_rate and not args.turntable_seconds:
   # Opening the palette after a stationary mouse release must not finish
   # an orbit sample that includes the 1.2 second still above.
   gap=profile_path.read_bytes()[orbit_end:]
   assert b"viewport rate draws=" not in gap,"Orbit sample leaked into idle time"
   print("Orbit meter stopped on release")
  time.sleep(1)
  def viewport():
   return capture(h).crop(region).convert("L")
  a=viewport()
  time.sleep(.35)
  b=viewport()
  changed=sum(ImageChops.difference(a,b).histogram()[12:])
  print("Bundled run changed",changed,"pixels")
  assert changed>300
  if stress:
   first=profile_path.stat().st_size
   began=time.perf_counter()
   time.sleep(args.stress_seconds or (6 if probe else 2))
   elapsed=time.perf_counter()-began
   spans.append(("Run",began,elapsed))
   chunk=profile_path.read_bytes()[first:profile_path.stat().st_size]
   if args.check_rate:capture(h).save(args.output/"run-meter.png")
   drawn("Run",chunk,elapsed)
   animated=chunk.count(b"submit_to_accept_us=")
   assert animated>0, "Run stopped producing frames"
   print(f"Run: {animated/elapsed:.1f} accepted fps")
   assert animated/elapsed>=args.min_accepted,"Run below requested rate"
  pause_offset=profile_path.stat().st_size
  play()
  time.sleep(.6)
  paused=viewport()
  time.sleep(.35)
  assert sum(ImageChops.difference(paused,viewport()).histogram()[12:])<300, "Run failed to pause"
  if args.direct_playback:
   log_bytes=profile_path.read_bytes()
   assert any(b"GPU skinning" in line and b"direct" in line
              for line in log_bytes[orbit_end:pause_offset].splitlines()), "No direct animation frame"
   settled=[line for line in log_bytes[pause_offset:].splitlines() if line.startswith(b"viewport ")]
   assert settled and b"moving=false" in settled[-1] and b"direct" not in settled[-1], "No pause still"
  if args.skin_check:
   for mode in ("ORIGINAL","MATTE","SOFT"):
    play(mode+" SKIN HIGHLIGHTS")
    time.sleep(.6)
    frame=viewport()
    frame.save(args.output/(mode.lower()+"-shine.png"))
    delta=sum(ImageChops.difference(paused,frame).histogram()[5:])
    print(mode,"changed",delta,"pixels from paused Soft")
    assert (delta<100 if mode=="SOFT" else delta>100),mode
  if args.clipping_scan:
   import re
   scan_offset=profile_path.stat().st_size
   play("SCAN MOTION FOR CLIPPING")
   deadline=time.monotonic()+25
   while time.monotonic()<deadline:
    lines=[line for line in profile_path.read_bytes()[scan_offset:].splitlines() if line.startswith(b"clipping scan ")]
    if lines:break
    time.sleep(.1)
   assert lines,"Missing clipping results"
   counts=list(map(int,re.findall(rb"Some\([^)]+\), (\d+)",lines[-1])))
   assert len(counts)==24,lines
   print(gender,"intersecting garment faces",counts,flush=True)
   if args.frame_crossings:assert any(counts),"Test requires a garment that crosses the body"
   if any(counts):
    play("WORST CLIPPED POSE")
    time.sleep(.55)
    worst=viewport()
    play("NEXT CLIPPED POSE")
    time.sleep(.55)
    jumps=[(int(i),int(c)) for i,c in re.findall(rb"clipping jump (\d+) faces=(\d+)", profile_path.read_bytes()[scan_offset:])]
    assert len(jumps)==2 and jumps[0][1]==max(counts),jumps
    start=jumps[0][0]
    expected=next(i%24 for i in range(start+1,start+25) if counts[i%24])
    assert jumps[1]==(expected,counts[expected]),jumps
    if start!=expected:assert sum(ImageChops.difference(worst,viewport()).histogram()[12:])>300
    print(gender,"worst and next samples",jumps,flush=True)
    if args.frame_crossings:
     original=viewport()
     start_offset=profile_path.stat().st_size
     play("FRAME CROSSINGS")
     time.sleep(.6)
     focused=viewport()
     delta=sum(ImageChops.difference(original,focused).histogram()[12:])
     assert delta>300,("Camera did not reframe crossings",delta)
     play("TOGGLE WIREFRAME")
     play("NEXT CLIPPED POSE")
     time.sleep(.4)
     play("TOGGLE WIREFRAME")
     play("CLEAR CLIPPING SCAN")
     time.sleep(.6)
     focus_trace=profile_path.read_bytes()[start_offset:]
     cameras=re.findall(rb"clipping camera (before|focused|restored) ([^\r\n]+)",focus_trace)
     assert [k for k,v in cameras]==[b"before",b"focused",b"restored"],cameras
     assert cameras[0][1]==cameras[2][1] and b"frame=Some" in cameras[1][1],cameras
     assert b"clipping scan " not in focus_trace and b"clipping jump " in focus_trace
     print("Crossing focus changed",delta,"pixels, advanced pose and restored camera without rescanning",flush=True)
   detail_offset=profile_path.stat().st_size
   play("DETAILED CLIPPING SCAN")
   deadline=time.monotonic()+60
   while time.monotonic()<deadline:
    lines=[line for line in profile_path.read_bytes()[detail_offset:].splitlines() if line.startswith(b"clipping scan ") and line.endswith(b"])")]
    if lines:break
    time.sleep(.1)
   assert lines,"Missing detailed scan"
   poses=re.findall(rb"Some\(([^)]+)\), (\d+)",lines[-1])
   assert 49<=len(poses)<=241 and float(poses[0][0])==0 and float(poses[-1][0])==1,poses
   assert [int(n) for _,n in poses[::(len(poses)-1)//24]][:24]==counts, (poses,counts)
   print(gender,"detailed scan",len(poses),"poses including both endpoints",flush=True)
   time.sleep(.6)
   frame=capture(h)
   if not probe:frame.save(args.output/"clipping-timeline.png")
   # Locate the timeline by the repeated amber and grey bars, without fixed screen coordinates.
   from itertools import groupby
   columns=(len(poses)+25)//26
   width=(len(poses)+columns-1)//columns
   rgb=frame.convert("RGB")
   cells=[]
   for y in range(0,rgb.height):
    runs=[list(xs) for colour,xs in groupby(range(rgb.width//3,rgb.width),lambda x:rgb.getpixel((x,y)))
          if colour in ((255,207,122),(65,65,65))]
    runs=[r for r in runs if 5<=len(r)<=16]
    if len(runs)==width and 275<runs[-1][-1]-runs[0][0]<310:
     cells.append((y,runs))
   assert cells,"No scan timeline"
   y,runs=cells[0]
   x=runs[0][len(runs[0])//2]
   click_offset=profile_path.stat().st_size
   for msg,buttons in [(0x200,0),(0x201,1),(0x202,0)]:
    post(h,msg,buttons,x|(y<<16))
    time.sleep(.08)
   time.sleep(.5)
   jumped=re.findall(rb"clipping jump (\d+) faces=(\d+)",profile_path.read_bytes()[click_offset:])
   assert jumped==[(b"0",poses[0][1])],(jumped,poses[0],x,y)
   print(gender,"timeline click matched first sample",flush=True)
   if args.frame_crossings:
    # Refine must still use the current sample after camera-only changes.
    play("FIT VIEW")
    time.sleep(.35)
   offset=profile_path.stat().st_size
   play("REFINE CLIPPING AROUND POSE")
   deadline=time.monotonic()+30
   while time.monotonic()<deadline:
    trace=profile_path.read_bytes()[offset:]
    if b"clipping jump " in trace:break
    time.sleep(.1)
   fine=re.findall(rb"Some\(([^)]+)\), (\d+)",trace)
   assert len(fine)==25 and fine[0]==poses[0] and fine[-1]==poses[1],trace[-1200:]
   play("FULL CLIPPING TIMELINE")
   time.sleep(.5)
   trace=profile_path.read_bytes()[offset:]
   assert trace.count(b"clipping scan ")==1 and trace.count(b"clipping jump 0 faces=")==2,trace[-1200:]
   print(gender,"refined 25 poses and restored original sample without rescanning",flush=True)
   if args.pin_shirt:
    offset=profile_path.stat().st_size
    for direction in ("NEXT","NEXT","NEXT","PREVIOUS"):
     play(direction+" CLIPPING LAYER")
     time.sleep(.4)
    steps=[(int(i),int(n)) for i,n in re.findall(rb"clipping jump (\d+) faces=(\d+)",profile_path.read_bytes()[offset:])]
    assert len(steps)==4 and all(i==0 for i,n in steps),steps
    a,b,total,reverse=[n for i,n in steps]
    assert a+b==total==int(poses[0][1]) and b==reverse and total>0,steps
    assert profile_path.read_bytes()[offset:].count(b"clipping scan ")==0
    print("Same-frame clipping counts without rescanning",a,b,total,flush=True)
   play("CLEAR CLIPPING SCAN")
   time.sleep(.4)
   if args.pin_shirt:
    play("SWITCH CLIPPING BETWEEN BODY AND GARMENT PAIRS")
    time.sleep(.8)
    offset=profile_path.stat().st_size
    play("SCAN MOTION FOR CLIPPING")
    deadline=time.monotonic()+25
    while time.monotonic()<deadline:
     lines=[line for line in profile_path.read_bytes()[offset:].splitlines() if line.startswith(b"clipping scan ")]
     if lines:break
     time.sleep(.1)
    assert lines,"Missing garment pair scan"
    pairs=list(map(int,re.findall(rb"Some\([^)]+\), (\d+)",lines[-1])))
    assert len(pairs)==24 and pairs!=counts,(lines,counts)
    print("Between garments",pairs,flush=True)
    if args.expect_pair:assert any(pairs),"Expected overlapping garment samples"
    if any(pairs):
     for command in ("WORST CLIPPED POSE","NEXT CLIPPING LAYER","NEXT CLIPPING LAYER"):
      play(command)
      time.sleep(.45)
     steps=[(int(i),int(n)) for i,n in re.findall(rb"clipping jump (\d+) faces=(\d+)",profile_path.read_bytes()[offset:])]
     assert len(steps)==3 and len({i for i,n in steps})==1,steps
     total,a,b=[n for i,n in steps]
     assert a>0 and b>0 and a+b==total==max(pairs),steps
     if args.expect_pair:
      pair_offset=profile_path.stat().st_size
      play("TOGGLE CLIPPING PAIR VIEW")
      time.sleep(.6)
      pair_frame=capture(h)
      pair_frame.save(args.output/"clipping-pair.png")
      if not args.full_hd and not args.display_probe:
       assert pair_frame.size in ((1264,861),(1260,820)),pair_frame.size
       # The overlay should cover the side panel, leaving the paused canvas intact.
       post(h,0x100,0x1b,1)
       post(h,0x101,0x1b,0xc0000001)
       time.sleep(.55)
       closed=capture(h)
       difference=ImageChops.difference(pair_frame.convert("RGB"),closed.convert("RGB")).convert("L")
       def changed(box):return sum(difference.crop(box).histogram()[12:])
       canvas=changed((288,70,894,788))
       side=changed((915,150,1250,790))
       assert canvas<100 and side>1000,(canvas,side)
       print("Motion overlay changed pixels on canvas and sidebar",canvas,side)
       play("MOTION AND ANIMATION")
       time.sleep(.45)
      play("TOGGLE CLIPPING PAIR VIEW")
      time.sleep(.5)
      trace=profile_path.read_bytes()[pair_offset:]
      assert trace.count(b"clipping pair ")==1 and b"clipping scan " not in trace,trace[-500:]
      switched=[(int(i),int(n)) for i,n in re.findall(rb"clipping jump (\d+) faces=(\d+)",trace)]
      assert switched==[steps[0],steps[0]],switched
      print("Pair view and all garments shared the same peak and pose without rescanning",switched)
      play("TOGGLE CLIPPING PAIR VIEW")
      time.sleep(.6)
      pair_offset=profile_path.stat().st_size
      play("REFINE CLIPPING AROUND POSE")
      deadline=time.monotonic()+30
      while time.monotonic()<deadline:
       trace=profile_path.read_bytes()[pair_offset:]
       if b"clipping jump " in trace:break
       time.sleep(.1)
      play("FULL CLIPPING TIMELINE")
      time.sleep(.6)
      trace=profile_path.read_bytes()[pair_offset:]
      jumps=[(int(i),int(n)) for i,n in re.findall(rb"clipping jump (\d+) faces=(\d+)",trace)]
      assert jumps==[(12 if steps[0][0] else 0,total),steps[0]],jumps
      assert trace.count(b"clipping pair ")==2 and trace.count(b"clipping scan ")==1,trace[-500:]
      print("Pair and peak preserved across refinement",jumps,flush=True)
    play("CLEAR CLIPPING SCAN")
    time.sleep(.4)
  if args.fitting_cycles:
   def changes(a,b):
    return sum(ImageChops.difference(a,b).histogram()[12:])
   for name in ("FORWARD REACH POSE","OVERHEAD REACH POSE","TORSO TWIST POSE","CROUCH POSE","SIT POSE","RUN START"):
    play(name)
    time.sleep(.4)
    held=viewport()
    if name.endswith("POSE"):
     time.sleep(.25)
     assert changes(held,viewport())<300,(name,"pose moved before playback")
     play()
    cycle_offset=profile_path.stat().st_size
    time.sleep(.6)
    moving=viewport()
    time.sleep(.35)
    next_frame=viewport()
    assert changes(held,moving)>300 and changes(moving,next_frame)>300,(name,"animation stalled")
    if args.direct_playback:
     assert any(b"GPU skinning" in line and b"direct" in line
                for line in profile_path.read_bytes()[cycle_offset:].splitlines()),(name,"No direct skinning")
    play()
    time.sleep(.5)
    still=viewport()
    time.sleep(.3)
    assert changes(still,viewport())<300,(name,"failed to pause")
    print(name,"motion and pause passed",gender,flush=True)
 if args.standalone:
  with zipfile.ZipFile(pathlib.Path(__file__).resolve().parents[1]/"assets"/"freemode.zip") as rigs:
   for name in rigs.namelist():
    assert (cache/name).read_bytes()==rigs.read(name),name
   print("Verified",len(rigs.namelist()),"fresh character files for",gender)
  if args.empty_overrides:
   assert not list(local.iterdir()) and list(profile.iterdir())==[sentinel]
   assert sentinel.read_bytes()==b"preserve"
  else:
   assert list(package.iterdir())==[exe]
finally:
 try:
  if p.poll() is None:
   if "h" in globals():post(h,0x10,0)
   try:p.wait(timeout=4)
   except subprocess.TimeoutExpired:p.terminate();p.wait()
 finally:
  if args.display_probe:c.windll.kernel32.SetThreadExecutionState(0x80000000)
  log.close()
  if probe_log:probe_log.close()
  if probe:
   try:probe.wait(timeout=3)
   except subprocess.TimeoutExpired:probe.kill();probe.wait()

profile=profile_path.read_bytes()[:orbit_end].decode("utf8")
assert "moving=true" in profile and "moving=false" in profile
if args.direct:
 assert " · direct" in profile
 assert "moving=false" in profile.rsplit(" · direct",1)[1]

if stress:
 samples=profile_path.read_bytes()[offset:end]
 drawn("Orbit",samples,duration)
 rows=re.findall(rb"moving=true render_us=([0-9]+) submit_to_accept_us=([0-9]+)",samples)
 assert rows, "No moving frames accepted during drag"
 print(f"{len(rows)} frames in {duration:.3f}s, {len(rows)/duration:.1f} accepted fps")
 assert len(rows)/duration>=args.min_accepted,"Orbit below requested rate"
 for name,col in zip(("render","submit to accept"),zip(*rows)):
  values=sorted(int(v)/1000 for v in col)
  print(f"{name}: median {statistics.median(values):.3f} ms, p95 {values[math.ceil(.95*len(values))-1]:.3f} ms")
if probe:
 assert probe.returncode==0,f"Display probe exited with {probe.returncode}"
 check_display(pathlib.Path(probe_log.name),spans)
