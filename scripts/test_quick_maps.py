from pathlib import Path
import os,sys,subprocess,tempfile,shutil
from PIL import Image,ImageChops
source=Path(os.environ["VCLOTH_LOD_SAMPLE"])
script=Path(__file__).with_name('test_windows_dialog.py')
with tempfile.TemporaryDirectory() as temp:
 root=Path(temp)
 model=root/'shirt.ydd'
 shutil.copyfile(source,model)
 def shot(label):
  file=root/(label+'.png')
  subprocess.run([sys.executable,str(script),sys.argv[1],'--quick-look','--quick-capture',str(file),str(model)],check=True,timeout=25)
  return Image.open(file).convert("RGB")
 base=shot("bare")
 shared=root/'shared.ytd'
 shutil.copyfile(next(source.parent.glob('*accs_diff_002_a*.ytd')),shared)
 textured=shot("shared")
 duplicate=root/'duplicate.ytd'
 shutil.copyfile(shared,duplicate)
 ambiguous=shot("ambiguous")
 duplicate.rename(root/'shirt+hi.ytd')
 direct=shot("direct")
 def diff(a,b):return sum(ImageChops.difference(a,b).convert("L").histogram()[8:])
 counts=diff(base,textured),diff(base,ambiguous),diff(textured,direct)
 print("Sibling changes, ambiguous vs bare, direct vs resolved",counts)
 assert counts[0]>500 and counts[1]<50 and counts[2]<50
