"""Packaged Windows MCP regression; argv[1] is exe, VCLOTH_SAMPLE supplies assets."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


exe = Path(sys.argv[1]).resolve()


def call(tool, **arguments):
    request = dict(jsonrpc="2.0", id=1, method="tools/call",
                   params=dict(name=tool, arguments=arguments))
    run = subprocess.run([str(exe), "--mcp"], input=json.dumps(request) + "\n",
                         capture_output=True, text=True, timeout=120, check=True)
    replies = [json.loads(line) for line in run.stdout.splitlines()]
    assert len(replies) == 1, (run.stdout, run.stderr)
    assert replies[0]["id"] == 1, replies
    return replies[0]["result"]


def success(reply):
    assert not reply.get("isError"), reply
    return json.loads(reply["content"][0]["text"])


with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    assets = root / "assets"
    assets.mkdir()
    sample = Path(os.environ["VCLOTH_SAMPLE"])
    model = next(sample.glob("*jbib_000_u.ydd"))
    texture = next(sample.glob("*jbib_diff_000_a_uni.ytd"))
    shutil.copy(model, assets / model.name)
    shutil.copy(texture, assets / texture.name)
    unlocked = dict(TypeName="jbib", SexName="female", Number=0,
                    FilePath=model.name,
                    Textures=[dict(TxtNumber=0, FilePath=texture.name)])
    locked = dict(TypeName="jbib", SexName="female", Number=1,
                  DisplayName="Reserved jacket", Tags=["Winter"], IgnoreWarnings=True,
                  IsEncrypted=True, FilePath="unavailable/encrypted.ydd",
                  Textures=[dict(TxtNumber=0, FilePath="unavailable/encrypted.ytd")])
    save = root / "save.json"
    save.write_text(json.dumps(dict(Addons=[dict(Name="Encrypted", Drawables=[unlocked, locked])])),
                    encoding="utf-8")
    options = dict(source=str(save), root=str(assets))
    rejected = root / "rejected"
    assert call("import_grzy_project", **options, destination=str(rejected)).get("isError")
    assert not rejected.exists()

    selected = root / "selected"
    success(call("import_grzy_project", **options, destination=str(selected), items=[0]))
    selected_items = success(call("inspect_project", project=str(selected)))["items"]
    assert len(selected_items) == 1 and not selected_items[0].get("reserved_drawable", False)

    managed = root / "managed"
    success(call("import_grzy_project", **options, destination=str(managed), reserve_locked=True))
    items = success(call("inspect_project", project=str(managed)))["items"]
    assert [item["index"] for item in items] == [0, 1], items
    assert not items[0].get("reserved_drawable", False) and items[1]["reserved_drawable"], items
    assert items[1]["gender"] == "female" and items[1]["slot"] == "jbib", items

    base = root / "base"
    merged = root / "merged"
    success(call("create_project", destination=str(base)))
    success(call("merge_projects", project=str(base), other=str(save), root=str(assets),
                 reserve_locked=True, destination=str(merged)))
    merged_items=success(call("inspect_project", project=str(merged)))["items"]
    assert len(merged_items)==2 and merged_items[1]["reserved_drawable"], merged_items
    for folder in (managed, merged):
        placeholder=json.loads((folder/"pack.vcloth").read_bytes())["items"][1]
        assert placeholder["labels"]=={"en":"Reserved jacket"}
        assert placeholder["tags"]==["Winter"] and placeholder["hide_texture_advice"]
        assert not placeholder["textures"] and "unavailable" not in placeholder["model"]
    # Both the original assets and save disappear before the managed build.
    shutil.rmtree(assets)
    save.unlink()
    success(call("build_project", project=str(managed), name="encrypted_slots", output=str(root)))
    built = root / "encrypted_slots"
    assert (built / "fxmanifest.lua").is_file()
    assert len(list(built.rglob("*.ydd"))) == 2

    assets.mkdir()
    save.write_text(json.dumps(dict(Addons=[dict(Name="Encrypted", Drawables=[locked])])),
                    encoding="utf-8")
    missing = root / "missing_template"
    assert call("import_grzy_project", **options, destination=str(missing), reserve_locked=True).get("isError")
    assert not missing.exists()
    print("Encrypted grzy rows require opt-in, reserve IDs, build offline, and require a matching template.")
