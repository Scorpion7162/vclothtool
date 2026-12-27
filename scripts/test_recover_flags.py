"""Recover pending Durty behavior flags from a real built resource via MCP.

Run with the packaged exe as argv[1]. The four native comparisons use
target/hat-evidence. Other modes need VCLOTH_SAMPLE set to female assets.
"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from mcp_driver import mcp_client

exe = Path(sys.argv[1]).resolve()

call = mcp_client(exe, timeout=180, capture_stderr=True)

with tempfile.TemporaryDirectory() as temporary:
    root = Path(temporary)
    if "--clothes-dump" in sys.argv:
        base = Path("target/hat-evidence").resolve()
        def dump(folder):
            path, = folder.rglob("clothes_dump.json")
            return sorted(json.loads(path.read_bytes()), key=lambda group: group["PedName"])
        for fixture in ("counts", "shopname"):
            managed = root / fixture
            call("import_durty_project", source=str(base / (fixture + ".dctproj")),
                 root=str(base / "clothproject_hatcheck/data"), destination=str(managed),
                 reject_changed=True)
            assert json.loads((managed / "pack.vcloth").read_bytes())["clothes_dump"]
            output = fixture + "build"
            call("build_project", project=str(managed), output=str(root), name=output)
            actual, expected = dump(root / output), dump(base / output)
            for ext in ("ydd", "ytd"):
                names = lambda folder: sorted(path.name for path in folder.rglob("*." + ext))
                assert names(root / output) == names(base / output), (ext, names(root / output)[:2], names(base / output)[:2])
            assert len(actual) == len(expected)
            for left, right in zip(actual, expected):
                assert left.keys() == right.keys()
                for key in right:
                    if isinstance(right[key], list):
                        assert len(left[key]) == len(right[key])
                        for a, b in zip(left[key], right[key]):
                            assert a == b, (a,b)
                    else:
                        assert left[key] == right[key], (key,left[key],right[key])
            assert call("verify_resource", source=str(root / output))["valid"]
            restored = root / (fixture + "restored")
            result = call("import_project", source=str(root / output), destination=str(restored),
                          gender="female", addon=True)
            state = json.loads((restored / "pack.vcloth").read_bytes())
            assert state.get("clothes_dump"), result["warnings"]
            call("build_project", project=str(restored), output=str(root), name=fixture+"again")
            rebuilt = dump(root / (fixture+"again"))
            assert rebuilt == expected, (rebuilt[0]["Props"][:1], expected[0]["Props"][:1])
            if fixture=="shopname":
                named = root / "renamed"
                call("edit_project", project=str(managed), item=0, destination=str(named),
                     texture_label={"texture":0,"name":"Café indigo"})
                info=call("inspect_drawable",project=str(named),item=0,texture=0)
                assert info["texture_labels"]==["Café indigo"],info
                call("build_project",project=str(named),output=str(root),name="named")
                assert dump(root/"named")[0]["Props"][0]["TextureName"]=="Café indigo"
                assert call("inspect_drawable",project=str(managed),item=0,texture=0)["texture_labels"]==["custom_hat_0"]
                print("MCP Unicode texture label overrides the imported name and preserves source")
            bad = actual[0]["Props"][0]
            bad["DrawableId"] += 1
            (root / output / "clothes_dump.json").write_text(json.dumps(actual))
            stale = root / (fixture+"stale")
            result = call("import_project", source=str(root / output), destination=str(stale),
                          gender="female", addon=True)
            state = json.loads((stale / "pack.vcloth").read_bytes())
            assert not state.get("clothes_dump") and any("clothes_dump.json" in w for w in result["warnings"])
            assert all(not item.get("texture_labels") for item in state["items"])
            print(fixture, "resource reimport preserved names and rejected stale IDs")
            call("build_project", project=str(managed), output=str(root), name=fixture+"off",
                 clothes_dump=False)
            assert not (root / (fixture+"off") / "clothes_dump.json").exists()
            print(fixture, "Durty clothing dump matched all fields and disable override passed")
        sys.exit(0)
    if "--shop-names" in sys.argv:
        import xml.etree.ElementTree as ET
        base = Path("target/hat-evidence").resolve()
        def shop_rows(folder):
            meta, = (path for path in folder.rglob("*.meta")
                     if ET.parse(path).getroot().tag == "ShopPedApparel")
            return [(item.findtext("uniqueNameHash"), item.findtext("eShopEnum"))
                    for item in ET.parse(meta).iter("Item") if item.find("uniqueNameHash") is not None]
        expected = shop_rows(base / "shopnamebuild")
        assert expected == [(f"custom_hat_{i}", "CLO_SHOP_CASINO") for i in range(3)], expected
        managed = root / "managed"
        call("import_durty_project", source=str(base / "shopname.dctproj"),
             root=str(base / "clothproject_hatcheck/data"), destination=str(managed),
             reject_changed=True)
        call("build_project", project=str(managed), output=str(root), name="rebuilt")
        actual = shop_rows(root / "rebuilt")
        assert actual == expected, actual
        assert call("verify_resource", source=str(root / "rebuilt"))["valid"]
        print("Durty and Studio shop hashes and stores matched", actual)
        sys.exit(0)
    if "--hair-values" in sys.argv:
        import struct, zlib
        base = Path("target/hat-evidence").resolve()
        def check(resource, values):
            ymt, = resource.rglob("mp_f_freemode*.ymt")
            data = zlib.decompress(ymt.read_bytes()[16:], -15)
            starts = [i for i in range(0, len(data)-167, 4)
                      if all(data[i+j*56+50:i+j*56+52] == bytes([0,j]) for j in range(3))]
            assert len(starts)==1, (resource,starts)
            actual=[data[starts[0]+j*56+4:starts[0]+j*56+8] for j in range(3)]
            assert actual==[struct.pack("<f",v) for v in values], (resource,actual)
        for key, values in [("hair", [0,0,0]), ("signed", [.37,-.37,-.65]), ("off", [.41,.42,.43])]:
            work = root / key
            work.mkdir()
            reference = next((base / (key+"build")).rglob("fxmanifest.lua")).parent
            check(reference,values)
            for origin in ("project","resource"):
                managed = work / origin
                if origin=="project":
                    call("import_durty_project", source=str(base / (key+".dctproj")),
                         root=str(base / "clothproject_hatcheck/data"), destination=str(managed),
                         reject_changed=True)
                else:
                    call("import_project", source=str(reference), destination=str(managed),
                         gender="female", addon=True)
                call("build_project",project=str(managed),output=str(work),name=origin+"build")
                rebuilt = work / (origin+"build")
                check(rebuilt,values)
                assert call("verify_resource", source=str(rebuilt))["valid"]
                for original in reference.rglob("*.ydd"):
                    suffix = original.name.split("^")[-1]
                    model, = rebuilt.rglob("*^"+suffix)
                    assert model.read_bytes()==original.read_bytes()
            print(key, "Durty project and resource imports matched binary hair values and models", values)
        sys.exit(0)
    if "--durty-output" in sys.argv:
        # Two v5 fixtures built independently with Durty 3.2.0.5.
        base = Path("target/hat-evidence").resolve()
        for project_name, folder, expected in [
            ("typed", "output", [0, 512, 262144]),
            ("extra", "output2", [32, 4096, 332320]),
        ]:
            work = root / project_name
            work.mkdir()
            reference = next((base / folder).rglob("fxmanifest.lua")).parent
            managed = work / "managed"
            call("import_durty_project", source=str(base / (project_name + ".dctproj")),
                 root=str(base / "clothproject_hatcheck/data"), destination=str(managed),
                 reject_changed=True)
            call("build_project", project=str(managed), output=str(work), name="studio")
            for name, resource in [("original", reference), ("rebuilt", work / "studio")]:
                # Check the three 56-byte prop records independently of Studio's reader.
                import struct, zlib
                ymt, = resource.rglob("*.ymt")
                buf = zlib.decompress(ymt.read_bytes()[16:], -15)
                anchor = struct.pack("<I", expected[2])
                candidates = [n for n in range(112, len(buf)-7) if buf.startswith(anchor, n)]
                assert any(all(struct.unpack_from("<I", buf, n-112+56*i)[0] == flags
                               and buf[n-106+56*i:n-104+56*i] == bytes([0,i])
                               for i, flags in enumerate(expected)) for n in candidates), name
                dest = work / name
                call("import_project", source=str(resource), destination=str(dest),
                     gender="female", addon=True)
                rows = json.loads((dest / "pack.vcloth").read_bytes())["items"]
                assert [r["slot"] for r in rows] == ["p_head"] * 3
                actual = [r.get("behavior", {}).get("flags", 0) for r in rows]
                assert actual == expected, (name, actual)
            print(project_name, "Durty and Studio FiveM flags matched", expected)
        sys.exit(0)
    sample = Path(os.environ["VCLOTH_SAMPLE"])
    if not list(sample.glob("*p_head_000.ydd")):
        sample = sample.parent / "p_head"
    model = next(sample.glob("*p_head_000.ydd"))
    texture = next(sample.glob("*p_head_diff_000_a*.ytd"))
    assets = root / "assets"
    assets.mkdir()
    shutil.copyfile(model, assets / "model.ydd")
    shutil.copyfile(texture, assets / "texture.ytd")
    if "--head-switches" in sys.argv:
        import uuid
        sys.path.insert(0, "target/dctinspect")
        import msgpack
        import lz4.block
        hats = []
        expected = [65536 | (32 if i & 1 else 0) | (4096 if i & 2 else 0)
                    | (512 if i & 4 else 0) | (262144 if i & 8 else 0) for i in range(16)]
        for i in range(16):
            props = dict(PropFlags=65536, RemoveHatInVehicle=bool(i & 1),
                         IsMotorcycleHelmet=bool(i & 2), IsBulletproofHelmet=bool(i & 4),
                         IsAirplaneHat=bool(i & 8))
            hats.append(dict(Id=str(uuid.uuid4()), Position=i, Name=f"Hat {i}",
                             TargetGender=1, DrawableType=12, ClothType=1, DrawableSkinType=0,
                             MainPath="model.ydd", IsDummy=False, CreatorInfoData=dict(IsLocked=False),
                             PedPropOptions=props, Textures=[dict(Position=0, FilePath="texture.ytd",
                             Id=str(uuid.uuid4()), IsDummy=False)]))
        hats[0]["ShopData"] = dict(Shop=6, RestrictionTags=["ALLOW_TIES"])
        hats[0]["Textures"].extend([
            dict(Position=1, Id=str(uuid.uuid4()), IsDummy=True),
            dict(Position=2, Id=str(uuid.uuid4()), FilePath="texture.ytd", IsDummy=False),
        ])
        def check_shop(item):
            entries = item["shop_entries"]
            assert set(entries) == {"0", "2"}, entries
            assert all("CLO_SHOP_CASINO" in xml and "ALLOW_TIES" in xml
                       for xml in entries.values()), entries
        source = root / "hats.dctproj"
        data = msgpack.packb(dict(SaveVersion=5, ClothData=hats, DecorationData=[], FacialoverlayData=[]))
        source.write_bytes(msgpack.packb([msgpack.ExtType(98,msgpack.packb(len(data))),
                                          lz4.block.compress(data,store_size=False)]))
        managed = root / "managed"
        report = call("import_durty_project", source=str(source), root=str(assets),
                      destination=str(managed))["migration"]
        assert (report["restored_head_flags"],report["advanced_options"]) == (15,0), report
        rows = json.loads((managed/"pack.vcloth").read_bytes())["items"]
        assert [r["behavior"]["flags"] for r in rows] == expected
        assert all(not r.get("durty_options") for r in rows)
        assert rows[0]["reserved_textures"] == [1]
        check_shop(rows[0])
        call("build_project",project=str(managed),output=str(root),name="hats")
        call("import_project",source=str(root/"hats"),destination=str(root/"again"),
             gender="female",addon=True)
        rows = json.loads((root/"again/pack.vcloth").read_bytes())["items"]
        assert [r["behavior"]["flags"] for r in rows] == expected
        check_shop(rows[0])
        print("Durty shop assignments skipped reserved texture through FiveM reimport")
        print("All 16 head switch combinations and original FP flag survived FiveM reimport")
        sys.exit(0)
    grzy = root / "grzy.json"
    grzy.write_text(json.dumps(dict(ProjectName="Flag recovery", Groups=[], Addons=[
        dict(Name="Flags", Drawables=[dict(TypeName="head", IsProp=True, SexName="female",
             Number=0, FilePath="model.ydd",
             SelectedFlags=[dict(Value=value, IsSelected=True) for value in (4096, 512)],
             Textures=[dict(FilePath="texture.ytd", Number=0, TxtNumber=0)])])])),
        encoding="utf-8")
    managed = root / "managed"
    call("import_grzy_project", source=str(grzy), root=str(assets), destination=str(managed))
    project = managed / "pack.vcloth"
    saved = json.loads(project.read_bytes())
    assert saved["items"][0]["slot"] == "p_head", saved["items"][0]
    assert saved["items"][0]["behavior"]["flags"] == 4608
    call("build_project", project=str(project), output=str(root), name="flagsfixture")
    resource = root / "flagsfixture"
    assert (resource / "fxmanifest.lua").is_file()
    assert list(resource.rglob("*.ymt"))
    behavior = saved["items"][0]["behavior"]
    behavior["flags"] = 2
    options = dict(switches=["Motorcycle helmet"], reviewed=False)
    saved["items"][0]["durty_options"] = options
    project.write_text(json.dumps(saved), encoding="utf-8")
    original = project.read_bytes()
    preview = call("recover_durty_flags", project=str(project), source=str(resource))
    assert preview["report"]["matched"] == 1, preview
    assert project.read_bytes() == original
    destination = root / "recovered"
    result = call("recover_durty_flags", project=str(project), source=str(resource),
                  destination=str(destination))
    assert result["report"]["matched"] == 1, result
    recovered = json.loads((destination / "pack.vcloth").read_bytes())
    behavior = recovered["items"][0]["behavior"]
    assert behavior["flags"] == 4610, behavior
    assert recovered["items"][0]["durty_options"] == options
    repeated = call("recover_durty_flags", project=str(destination / "pack.vcloth"),
                    source=str(resource))
    assert repeated["report"]["matched"] == 0, repeated
    assert project.read_bytes() == original
    call("build_project",project=str(destination/"pack.vcloth"),output=str(root),name="updatedflags")
    verified=call("verify_resource",source=str(root/"updatedflags"))
    assert verified["valid"],verified
    second=call("recover_durty_flags",project=str(project),source=str(root/"updatedflags"))
    assert second["report"]["changes"]==[{"item":0,"added":4608}],second
    parent=root/"resources"
    shutil.copytree(resource,parent/"[clothes]"/"one")
    shutil.copytree(resource,parent/"two"/"Legacy"/"pack")
    shutil.copytree(resource,parent/"two"/"Enhanced"/"pack")
    shutil.copy(model,parent/"loose.ydd")
    recovery="recover_durty_flags"
    report=call(recovery,project=str(project),source=str(parent))["report"]
    assert report["resources"]==2 and report["matched"]==1 and report["conflicts"]==0,report
    # Same geometry, different behavior. A conflicting default must also veto recovery.
    alternate=json.loads(original)
    alternate["items"][0]["behavior"]={}
    alternate["items"][0].pop("durty_options",None)
    alternate_project=project.parent/"other.vcloth"
    alternate_project.write_text(json.dumps(alternate))
    call("build_project",project=str(alternate_project),output=str(parent),name="conflict")
    denied=root/"ambiguous"
    report=call(recovery,project=str(project),source=str(parent),destination=str(denied))["report"]
    assert report["resources"]==3 and report["matched"]==0 and report["conflicts"]==1,report
    assert not denied.exists() and project.read_bytes()==original
    (parent/"conflict").rename(root/"away")
    print("flags multiple resources, paired edition selection and conflict rejection passed")
    if "--desktop" in sys.argv:
        subprocess.run([sys.executable,str(Path(__file__).with_name("test_windows_dialog.py")),
                        str(exe),"--recover-flags",str(project),str(parent)],check=True)
    print("Flag recovery preview and managed copy passed; original preserved.")
