"""Compare isolated renderers on identical frames.

--viewport tests VCL6 resident scenes on Windows. Compare legacy stdout
against shared memory at identical settings, then measure motion targets.
Timings include response copying. Pixel checks run outside the timed region.
"""
from pathlib import Path
import math,statistics,struct,subprocess,sys,time

def bench(exe, version, target=None, shared=False):
    pack=struct.pack
    w,h,ms=target or (800,800,1)
    tex=bytes([170,142,205,255])*(1024*1024)
    data=bytearray()
    for y in range(64):
        for x in range(64):
            for dx,dy in [(0,0),(1,0),(0,1),(1,0),(1,1),(0,1)]:
                u,v=(x+dx)/64,(y+dy)/64
                data.extend(pack("<38f",u*1.8-.9,v*1.8-.9,.5,u,v,*([1.]*3+[0.]*3+[1.]*6+[0.]*21)))
    count=len(data)//152
    if version in (b"VCL5", b"VCL6"):
        blocks = bytearray()
        for start in range(0, count, 192):
            vertices = data[start*152:(start+192)*152]
            geometry, bases = bytearray(), bytearray()
            for i in range(192):
                offset = i*152
                if i%3 == 0:
                    angle = (start+i)*0.01
                    basis = pack("<6f", math.cos(angle), math.sin(angle), 0,
                                 -math.sin(angle), math.cos(angle), 0)
                    bases.extend(basis)
                vertices[offset+80:offset+104] = basis
                geometry.extend(vertices[offset:offset+20]+vertices[offset+68:offset+80])
            if version == b"VCL5":
                blocks.extend(bytes([0])+vertices)
            else:
                blocks.extend(bytes([2])+vertices[:152]+geometry+bases)
        data = blocks
    base=pack("<4s6I",version,w,h,count,1,1,ms)+data+pack("<5I",0,count,0,0xffffffff,0xffffffff)
    full=base+(pack("<I",1) if version!=b"VCL3" else b"")+pack("<II",1024,1024)+tex
    if exe is None:
        return full
    repeat=base+pack("<III",0,1024,1024) if version!=b"VCL3" else full
    import mmap, os, uuid
    env=os.environ.copy()
    env.pop("VCLOTH_FRAME_MAP",None)
    mapping=None
    if shared:
        env["VCLOTH_FRAME_MAP"]="Local\\vcloth-"+str(uuid.uuid4())
        mapping=mmap.mmap(-1,2048*2048*4,tagname=env["VCLOTH_FRAME_MAP"])
    if target:
        camera=pack("<16f",1,0,0,0,0,1,0,0,0,0,1,0,1,1,1,0)
        full=b"O"+camera+full
        repeat=b"R"+camera
        if shared:
            repeat=pack("<cIII",b"T",w,h,ms)+repeat
    p=subprocess.Popen([str(Path(exe).resolve()),"--render-worker"],env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,creationflags=subprocess.CREATE_NO_WINDOW)
    timings=[]
    try:
        for i in range(55 if target else 24):
            start=time.perf_counter()
            p.stdin.write(full if i==0 else repeat)
            p.stdin.flush()
            magic,kind,n,size=struct.unpack("<4sIII",p.stdout.read(16))
            label=p.stdout.read(n).decode()
            assert magic==b"VCR3" and kind==(2 if shared else 0),label
            output=mapping[:size] if shared else p.stdout.read(size)
            timings.append((time.perf_counter()-start)*1000)
            assert len(output)==w*h*4 and output[(w*(h//2)+w//2)*4+3]==255
            if i==0: reference=output
            assert output==reference
        if target:
            warm=sorted(timings[5:])
            print(target, "shared" if shared else "pipe", "median/p95/p99/cold ms",
                  *(round(x,3) for x in (statistics.median(warm),warm[47],warm[49],timings[0])),
                  flush=True)
            return reference
        print(version,label,"warm median ms",round(statistics.median(timings[4:]),2),"request bytes",len(repeat))
        return reference
    finally:
        p.stdin.close()
        p.wait(timeout=10)
        if mapping: mapping.close()

if __name__=="__main__":
    if len(sys.argv)==3 and sys.argv[1]=="--fixture":
        Path(sys.argv[2]).write_bytes(bench(None,b"VCL6"))
    elif len(sys.argv)==4 and sys.argv[3] in ("--viewport","--shared"):

        for w,h in [(800,800),(1920,1080),(2048,2048)]:
            for ms in (1,4):
                old=bench(sys.argv[1],b"VCL6",(w,h,ms),sys.argv[3]=="--shared")
                new=bench(sys.argv[2],b"VCL6",(w,h,ms),True)
                assert old==new
        for size in [(400,400,1),(1280,720,1),(1280,1280,1)]:
            bench(sys.argv[2],b"VCL6",size,True)
    elif len(sys.argv) == 2:
        bench(sys.argv[1], b"VCL6")
    elif len(sys.argv) == 3 or (len(sys.argv) == 4 and sys.argv[3] == "--basis"):
        old, new = (b"VCL5", b"VCL6") if "--basis" in sys.argv else (b"VCL3", b"VCL4")
        before = bench(sys.argv[1], old)
        after = bench(sys.argv[2], new)
        assert before == after
    else:
        raise SystemExit("Usage: compare_gpu_worker.py EXE | OLD_EXE NEW_EXE [--basis | --viewport]")
