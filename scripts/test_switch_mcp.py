"""Packaged MCP switch editing and resource recovery using VCLOTH_SAMPLE assets."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


exe = Path(sys.argv[1]).resolve()


def call(tool, reject=False, **arguments):
    request = dict(jsonrpc="2.0", id=1, method="tools/call",
                   params=dict(name=tool, arguments=arguments))
    run = subprocess.run([str(exe), "--mcp"], input=json.dumps(request)+"\n",
                         text=True, capture_output=True, timeout=180, check=True)
    replies = [json.loads(line) for line in run.stdout.splitlines()]
    assert len(replies) == 1, run.stdout
    result = replies[0]["result"]
    assert bool(result.get("isError")) == reject, result
    if not reject:
        return json.loads(result["content"][0]["text"])


with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    source = root / "input"
    source.mkdir()
    sample = Path(os.environ["VCLOTH_SAMPLE"])
    slots = {"jbib":"tops", "uppr":"arms", "berd":"masks"}
    for slot in slots:
        assets = sample.parent / slot
        shutil.copy(next(assets.glob(f"*{slot}_000_?.ydd")),source)
        shutil.copy(next(assets.glob(f"*{slot}_diff_000_a_*.ytd")),source)
    base = root / "base"
    call("import_project", source=str(source), destination=str(base), gender="female", addon=True)
    manifest = base / "pack.vcloth"
    data = json.loads(manifest.read_text(encoding="utf8"))
    garments = {row["slot"]:row for row in data["items"]}
    data["items"] = [dict(garments[slot],collection=collection) for slot,collection in slots.items()]
    manifest.write_text(json.dumps(data), encoding="utf8")
    current = base
    revision = 0

    def edit(item, **options):
        global current, revision
        revision += 1
        destination = root / f"revision_{revision}"
        call("edit_project", project=str(current), item=item,
             destination=str(destination), **options)
        current = destination

    def switches(expected):
        report = call("list_switches", project=str(current))
        assert report["total"] == len(expected), report
        assert sorted(report["switches"], key=lambda r: (r["source"], r["target"])) == expected, report

    for number in range(1,4):
        model=next(sample.glob(f"*jbib_{number:03}_?.ydd"))
        edit(0, attach_alternate=str(model))
    edit(0, first_person_alt=3, conditional_switch=dict(source=1, alternate=3))
    edit(2, first_person_mask=dict(model="prop_mask_scuba01", offset=[0.0, 0.0, 0.0]))
    switches([dict(source=1, target=0, alternate=3)])
    edit(0, conditional_switch=dict(source=2, alternate=2))
    edit(0, detach_alternate=0)
    switches([dict(source=1, target=0, alternate=2),dict(source=2,target=0,alternate=1)])
    first=call("list_switches",project=str(current),limit=1)
    second=call("list_switches",project=str(current),limit=1,offset=first["next_offset"])
    assert first["next_offset"]==1 and second["next_offset"] is None
    assert {r["source"] for r in first["switches"]+second["switches"]}=={1,2}
    saved = json.loads((current / "pack.vcloth").read_text(encoding="utf8"))
    assert len(saved["items"][0]["alternates"]) == 2
    assert saved["items"][0]["first_person_alt"] == 2
    assert saved["items"][2]["first_person_mask"]
    # Invalid pairs must fail before publishing a destination.
    for trigger, alternate in ((0, 1), (1, 3), (99, 1)):
        destination = root / f"invalid_{trigger}_{alternate}"
        call("edit_project", reject=True, project=str(current), item=0,
             destination=str(destination), conditional_switch=dict(source=trigger, alternate=alternate))
        assert not destination.exists()
    call("build_project", project=str(current), name="switch_pack", output=str(root))
    recovered = root / "recovered"
    call("import_project", source=str(root / "switch_pack"), destination=str(recovered),
         gender="female", addon=True)
    recovered_data = json.loads((recovered / "pack.vcloth").read_text(encoding="utf8"))
    report = call("list_switches", project=str(recovered))
    assert report["total"] == 2, report
    by_slot={recovered_data["items"][r["source"]]["slot"]:r for r in report["switches"]}
    rule = by_slot["uppr"]
    assert by_slot["berd"]["alternate"]==1 and by_slot["berd"]["target"]==rule["target"]
    assert rule["alternate"] == 2
    target = recovered_data["items"][rule["target"]]
    assert target["slot"] == "jbib" and target["first_person_alt"] == 2
    assert any(i.get("first_person_mask") for i in recovered_data["items"])
    assert len({i["collection"] for i in recovered_data["items"]}) == 3
    call("build_project", project=str(recovered), name="switch_pack", output=str(root/"rebuilt"))
    def payloads(folder):
        return {f.relative_to(folder).as_posix():f.read_bytes() for f in folder.rglob("*")
                if f.is_file() and f.suffix in {".ydd",".ytd",".ymt",".meta"}}
    before = payloads(root/"switch_pack")
    after = payloads(root/"rebuilt/switch_pack")
    assert before == after, [path for path in set(before)|set(after) if before.get(path)!=after.get(path)]
    assert next(v for k,v in after.items() if k.endswith("jbib_000_u_2.ydd"))==model.read_bytes()
    edit(0, conditional_switch=dict(source=2, alternate=0))
    switches([dict(source=1,target=0,alternate=2)])
    edit(0, conditional_switch=dict(source=1, alternate=0))
    switches([])
    edit(0, conditional_switch=dict(source=1, alternate=2))
    edit(0, detach_alternate=1)
    switches([])
    assert json.loads((current / "pack.vcloth").read_text())["items"][0]["first_person_alt"] == 0
    print("MCP switches: collection recovery, mask, first-person selection, detach and removal passed.")

