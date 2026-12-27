"""Verify the component audio channels against real FiveM assets."""
import shutil, sys, tempfile
from pathlib import Path

from mcp_driver import mcp_client

exe, sample = map(Path, sys.argv[1:3])

call = mcp_client(exe, timeout=60)

with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    source = root/"source"
    source.mkdir()
    for slot in ("jbib","p_head"):
        for pattern in (f"*{slot}_000*.ydd",f"*{slot}_diff_000_a*.ytd"):
            shutil.copy(sorted((sample/slot).glob(pattern),key=lambda p:len(p.name))[0],source)
    def load(path):
        return call("inspect_project",project=str(path))["items"]
    def build(path,folder):
        call("build_project",project=str(path),name="sounds",output=str(root/folder))
        return root/folder/"sounds"
    def reopen(path,label):
        call("import_project",source=str(path),destination=str(root/label),gender="female",addon=True)
        return root/label
    original=reopen(source,"original")
    index=next(i for i,row in enumerate(load(original)) if row["slot"]=="jbib")
    call("bulk_edit_project",True,project=str(original),destination=str(root/"invalid"),items=[0,1],secondary_sound="cloth_upper_leather")
    assert not (root/"invalid").exists()
    call("bulk_edit_project",project=str(original),destination=str(root/"dual"),items=[index],sound="cloth_default",secondary_sound="cloth_upper_leather")
    first=build(root/"dual","first")
    saved=reopen(first,"again")
    row=next(i for i in load(saved) if i["slot"]=="jbib")
    assert row["behavior"]["audio"]=="cloth_default"
    assert row["behavior"]["secondary_audio"]==load(root/"dual")[index]["behavior"]["secondary_audio"]
    second=build(saved,"second")
    assert next(first.rglob("*.ymt")).read_bytes()==next(second.rglob("*.ymt")).read_bytes()
    index=next(i for i,r in enumerate(load(saved)) if r["slot"]=="jbib")
    call("bulk_edit_project",project=str(saved),destination=str(root/"clear"),items=[index],secondary_sound="none")
    cleared=reopen(build(root/"clear","third"),"cleared")
    behavior=next(i for i in load(cleared) if i["slot"]=="jbib")["behavior"]
    assert behavior["audio"]=="cloth_default" and not behavior.get("secondary_audio")
    print("Two sounds round-tripped through identical YMT, independent clear and mixed prop rejection passed.")

