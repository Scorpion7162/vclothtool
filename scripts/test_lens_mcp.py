"""Check first-person effects with a Legacy hat and its YTD."""
from pathlib import Path
import json, shutil, sys, tempfile

from mcp_driver import mcp_client

exe, sample = map(Path, sys.argv[1:3])

call = mcp_client(exe, timeout=60)

with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    source = root/"source"
    source.mkdir()
    shutil.copy(next(sample.glob("*p_head_000.ydd")), source)
    texture = next(sample.glob("*p_head_diff_000_a.ytd"))
    for label in "abc":
        shutil.copy(texture, source/texture.name.replace("_a.ytd", f"_{label}.ytd"))
    call("import_project", source=str(source), destination=str(root/"original"), gender="female", addon=True)

    def revise(old, new, reject=False, **params):
        call("edit_project", reject, project=str(root/old), destination=str(root/new), item=0, **params)
        assert (root/new).exists() != reject

    revise("original", "invalid", True, lens=dict(name="glasses_blue"))
    revise("original", "blue", lens=dict(name="glasses_blue", intensity=0.4))
    revise("blue", "mixed", lens=dict(texture=1, name="glasses_red", intensity=0.7))
    call("build_project",project=str(root/"mixed"),name="lenspack",output=str(root))
    xml=(root/"lenspack"/"first_person_lenspack.meta").read_text()
    assert xml.count("glasses_blue")==2 and xml.count("glasses_red")==1, xml
    call("import_project", source=str(root/"lenspack"), destination=str(root/"again"), gender="female", addon=True)
    tags=call("inspect_project",project=str(root/"again"))["items"][0]["tags"]
    for i, effect in enumerate(["blue:0.4","red:0.7","blue:0.4"]):
        assert f"first-person-timecycle:{i}:glasses_{effect}" in tags, tags
    revise("again", "clear", lens={})
    call("build_project",project=str(root/"clear"),name="plain",output=str(root))
    assert not (root/"plain"/"first_person_plain.meta").exists()
    print("Lens batch, single override, reimport, clear and rejection passed")

    mask = dict(model="prop_mask_motobike_b", offset=[0.0, -0.023, -0.045])
    revise("mixed", "badslot", True, slot="p_ears")
    revise("mixed", "masked", first_person_mask=mask)
    revise("masked", "badmask", True, first_person_mask=mask, clear_first_person_mask=True)
    call("build_project", project=str(root/"masked"), name="visor", output=str(root))
    call("import_project", source=str(root/"visor"), destination=str(root/"reopened"), gender="female", addon=True)
    item = call("inspect_project", project=str(root/"reopened"))["items"][0]
    actual = item["first_person_mask"]
    assert actual["model"] == mask["model"]
    assert all(abs(a-b)<1e-7 for a,b in zip(actual["offset"],mask["offset"],strict=True)),actual
    assert item["tags"] == tags, item
    revise("reopened", "noeffects", lens={})
    revise("noeffects", "incompatible", True, slot="p_ears")
    revise("noeffects", "ears", clear_first_person_mask=True, slot="p_ears")
    call("build_project", project=str(root/"ears"), name="earpack", output=str(root))
    assert not (root/"earpack"/"first_person_earpack.meta").exists()
    print("Mask offset and lens round trip, category protection and mask removal passed")
    import zipfile
    revise("mixed","priced",shop_price={"texture":2,"price":815})
    call("build_project",project=str(root/"priced"),name="holes",output=str(root))
    damaged=root/"holes"
    next(damaged.rglob("*_b.ytd")).unlink()
    for mode in ("folder","zip"):
        target=root/("fixed"+mode)
        if mode=="folder":
            report=call("import_project",source=str(damaged),destination=str(target),gender="female",addon=True)
            assert any("Reserved missing texture IDs b" in w for w in report["warnings"]),report
        else:
            next(damaged.rglob("*_a.ytd")).unlink()
            archive=root/"holes.zip"
            with zipfile.ZipFile(archive,"w") as output:
                for asset in damaged.rglob("*"):
                    if asset.is_file():
                        output.write(asset,asset.relative_to(damaged).as_posix())
            call("import_project_zip",source=str(archive),destination=str(target))
        saved=str(next(target.glob("*.vcloth")))
        row=call("inspect_project",project=saved)["items"][0]
        assert row["reserved_textures"]==([1] if mode=="folder" else [0,1]),row
        assert len(row["textures"])==3 and Path(row["textures"][2]).read_bytes()==texture.read_bytes()
        assert 'value="815"' in row["shop_entries"]["2"]
        assert "first-person-timecycle:2:glasses_blue:0.4" in row["tags"],row["tags"]
        output_name="rebuilt"+mode
        call("build_project",project=saved,name=output_name,output=str(root))
        assert next((root/output_name).rglob("*_c.ytd")).read_bytes()==texture.read_bytes()
        assert next((root/output_name).rglob("*_b.ytd")).read_bytes()!=texture.read_bytes()
        directory=root/("catalog"+mode)
        call("export_catalog",project=saved,name=output_name,destination=str(directory))
        garment=json.loads((directory/"catalog.json").read_bytes())[0]
        choices=garment["variations"]
        assert garment["textureCount"]==3 and not garment["reserved"]
        assert [choice["texture"] for choice in choices]==([0,2] if mode=="folder" else [2])
        assert choices[-1]["price"]==815
    print("Missing colors preserved shop, lens and YTD positions across folder and ZIP imports")
    extended=root/"extended"
    shutil.copytree(source,extended)
    for label in [*"defghijklmnopqrstuvwxyz","aa","ab"]:
        shutil.copy(texture,extended/texture.name.replace("_a.ytd",f"_{label}.ytd"))
    call("import_project",source=str(extended),destination=str(root/"many"),gender="female",addon=True)
    call("reserve_slots",project=str(root/"many"),destination=str(root/"reserved28"),
         fill_reserved_ids=True,textures=[dict(item=0,texture=27,append=False)])
    reserved=call("inspect_project",project=str(root/"reserved28"))["items"][0]
    assert reserved["reserved_textures"]==[27]
    revise("reserved28","refilled28",attach_texture=str(texture))
    filled=call("inspect_project",project=str(root/"refilled28"))["items"][0]
    assert not filled.get("reserved_textures") and len(filled["textures"])==28
    assert Path(filled["textures"][27]).read_bytes()==texture.read_bytes()
    revise("many","lens28",lens=dict(texture=27,name="glasses_red",intensity=0.7),
           shop_price=dict(texture=27,price=815))
    call("bulk_edit_project",project=str(root/"lens28"),destination=str(root/"split28"),items=[0],split_overflow=True)
    call("build_project",project=str(root/"split28"),name="colors28",output=str(root),inspector=True,category_folders=True)
    resource=root/"colors28"
    assert not (root/"lenspack"/"clothes-info.json").exists()
    info=json.loads((resource/"clothes-info.json").read_bytes())
    assert isinstance(info["warnings"],list)
    assert len(info["textures"])==28
    assert (resource/"inspect.lua").is_file()
    guide=(resource/"INSTALL.md").read_text()
    assert "vcloth_colors28" in guide and "ensure colors28\n" in guide
    assert "vcloth_lenspack" not in (root/"lenspack"/"INSTALL.md").read_text()
    for row in info["textures"]:
        assert (resource/row["dictionary"]).is_file() and (resource/row["model"]).is_file()
        assert row["prop"] and row["component"]==0 and row["collection"]=="colors28"
    last=info["textures"][-1]
    assert (last["drawable"],last["texture"],last["price"])==(1,1,815)
    assert "first-person-timecycle:1:glasses_red:0.7" in last["tags"]
    print("Inspector matched 28 packed dictionaries, models, tags and a split shop price")
    call("import_project",source=str(root/"colors28"),destination=str(root/"again28"),gender="female",addon=True)
    rows=call("inspect_project",project=str(root/"again28"))["items"]
    assert [len(row["textures"]) for row in rows]==[26,2]
    assert "first-person-timecycle:1:glasses_red:0.7" in rows[1]["tags"],rows[1]["tags"]
    assert 'value="815"' in rows[1]["shop_entries"]["1"]
    call("export_catalog",project=str(root/"again28"),name="colors28",destination=str(root/"catalog28"))
    catalog=json.loads((root/"catalog28"/"catalog.json").read_bytes())
    assert [len(r["variations"]) for r in catalog]==[26,2]
    assert catalog[1]["variations"][1]["price"]==815
    print("Shop catalog preserved split prices and omitted reserved folder and ZIP colors")
    print("Color AB preserved its price and lens after split, build and reimport")
    sparse=root/"sparse"
    shutil.copytree(root/"lenspack",sparse)
    first=next(sparse.rglob("*_a.ytd"))
    shutil.copy(texture,first.with_name(first.name.replace("_a.ytd","_ab.ytd")))
    call("import_project",source=str(sparse),destination=str(root/"gaps28"),gender="female",addon=True)
    row=call("inspect_project",project=str(root/"gaps28"))["items"][0]
    assert row["reserved_textures"]==list(range(3,27))
    assert Path(row["textures"][27]).read_bytes()==texture.read_bytes()
    print("Sparse AB import reserved D through AA without moving AB")
    if len(sys.argv)>3:
        drawable=Path(sys.argv[3])
        assets=dict(drawable=drawable,archetypes=drawable.with_suffix(".ytyp"))
        if len(sys.argv)>4:
            assets["texture"]=Path(sys.argv[4])
        local=root/"input"
        local.mkdir()
        custom={k:shutil.copy(v, str(local/v.name)) for k,v in assets.items()}
        if "texture" in custom:
            incomplete = {k:v for k,v in custom.items() if k!="texture"}
            revise("mixed","missing_texture",True,first_person_mask=dict(model=drawable.stem,offset=mask["offset"],custom=incomplete))
        revise("mixed","custom",first_person_mask=dict(model=drawable.stem,offset=mask["offset"],custom=custom))
        for path in custom.values():
            Path(path).unlink()
        assert call("check_project",project=str(root/"custom"))["valid"]
        call("build_project",project=str(root/"custom"),name="authored",output=str(root))
        call("import_project",source=str(root/"authored"),destination=str(root/"portable"),gender="female",addon=True)
        recovered=call("inspect_project",project=str(root/"portable"))["items"][0]["first_person_mask"]
        for key, original_asset in assets.items():
            path=Path(recovered["custom"][key])
            assert path.is_relative_to(root/"portable") and path.read_bytes()==original_asset.read_bytes()
        # Stand-in counterparts keep valid archetypes but carry visibly different drawable bytes.
        paired=root/"dualvisor"
        modern=root/"counterparts"
        shutil.copytree(root/"authored"/"stream",modern)
        modern_model=modern/drawable.name
        modern_model.write_bytes(modern_model.read_bytes()+b"enhanced-fixture")
        args=dict(project=str(root/"portable"),name="dualvisor",enhanced_folder=str(modern))
        call("build_project",output=str(root),**args)
        assert (paired/"Enhanced/dualvisor/stream"/drawable.name).read_bytes()==modern_model.read_bytes()
        assert (paired/"Legacy/dualvisor/stream"/drawable.name).read_bytes()==drawable.read_bytes()
        paired_project=root/"pair_import"
        call("import_project",source=str(paired),destination=str(paired_project),gender="female",addon=True)
        call("port_resource",source=str(paired),output=str(root),name="maskport")
        for edition in ("Legacy","Enhanced"):
            for asset in assets.values():
                assert (root/"maskport"/edition/"maskport/stream"/asset.name).read_bytes()==(paired/edition/"dualvisor/stream"/asset.name).read_bytes()
        for kind in ("project","resource"):
            archive=root/(kind+"_visor.zip")
            inputs=dict(project=str(paired_project)) if kind=="project" else args
            call("export_"+kind+"_zip",destination=str(archive),**inputs)
            copy=root/(kind+"_reopened")
            call("import_project_zip",source=str(archive),destination=str(copy))
            destination=root/(kind+"_rebuilt")
            call("build_project",project=str(copy),output=str(destination),name="dualvisor",enhanced_folder=str(copy/"Enhanced/stream"))
            for edition in ("Legacy","Enhanced"):
                src=paired/edition/"dualvisor"
                for relative in [Path("stream")/a.name for a in assets.values()]+[Path("fxmanifest.lua"),Path("first_person_dualvisor.meta")]:
                    assert (src/relative).read_bytes()==(destination/"dualvisor"/edition/"dualvisor"/relative).read_bytes(),relative
        (paired/"Enhanced/dualvisor/stream"/drawable.name).unlink()
        call("port_resource",reject=True,source=str(paired),output=str(root),name="missingmask")
        assert not (root/"missingmask").exists()
        print("Paired custom mask folder, port, editable and resource ZIP rebuilds passed")
        print("Authored mask assets portable and byte-identical after reimport")
        if "texture" in custom:
            manifest=root/"portable"/"pack.vcloth"
            data=json.loads(manifest.read_bytes())
            del data["items"][0]["first_person_mask"]["custom"]["texture"]
            manifest.write_text(json.dumps(data), encoding="utf-8")
            report=call("check_project",project=str(root/"portable"))
            assert not report["valid"] and "Attach the matching YTD" in str(report),report
            print("Missing texture caught at assignment and when checking an older project")
