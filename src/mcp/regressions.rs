use super::*;
use std::fs;

fn run(name: &str, arguments: Value) -> Result<Value> {
    let content = call(&json!({"name":name, "arguments":arguments}))?;
    Ok(serde_json::from_str(
        content["text"].as_str().context("Expected JSON text")?,
    )?)
}

fn fixture(root: &Path) -> Result<std::path::PathBuf> {
    let model = root.join("shirt.ydd");
    fs::write(&model, b"RSC7abcdefghijklm")?;
    let path = root.join("shirt.vcloth");
    let p = project::Project {
        addon: true,
        items: vec![pack::Item {
            gender: "male".into(),
            slot: "jbib".into(),
            model: model.display().to_string(),
            source_group: "Winter".into(),
            first_person_alt: Some(0),
            ..Default::default()
        }],
        ..Default::default()
    };
    project::create_linked(&path, p, None)?;
    Ok(path)
}

#[test]
fn preview_handle_binds_manifest_and_options_but_freezes_asset_bytes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = fixture(dir.path())?;
    let options = json!({"project":path, "name":"test"});
    let preview = run("preview_build", options.clone())?;
    let mut request = options;
    request["preview_id"] = preview["preview_id"].clone();
    request["target"] = json!("fivem");
    fs::write(dir.path().join("shirt.ydd"), b"changed")?;
    assert_eq!(
        run("preview_build", request.clone())?["files"],
        preview["files"]
    );
    let other = dir.path().join("other.vcloth");
    fs::copy(&path, &other)?;
    for (key, value) in [
        ("project", json!(other)),
        ("name", json!("other")),
        ("target", json!("altv")),
        ("items", json!([0])),
        ("inspector", json!(true)),
    ] {
        let mut wrong = request.clone();
        wrong[key] = value;
        assert!(run("preview_build", wrong).is_err(), "{key}");
    }
    let model = preview["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["path"].as_str().unwrap().ends_with(".ydd"))
        .context("No model")?;
    request["file"] = model["path"].clone();
    let page = run("preview_file", request.clone())?;
    assert_eq!(page["sha256"], model["sha256"]);
    assert_eq!(page["content"], STANDARD.encode(b"RSC7abcdefghijklm"));
    let mut manifest = fs::read(&path)?;
    manifest.push(b' ');
    fs::write(&path, manifest)?;
    assert!(run("preview_file", request).is_err());
    Ok(())
}

#[test]
fn audit_target_controls_saved_build_rules_and_report_scope() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = fixture(dir.path())?;
    let mut p = project::open(&path)?;
    let mut other = p.items[0].clone();
    other.tags.push("off".into());
    p.items.push(other);
    p.set_remove_from_build("off", true)?;
    let saved = dir.path().join("filtered.vcloth");
    project::save(&saved, &p)?;
    let first = run("check_project", json!({"project":saved}))?;
    assert_eq!(first["included_items"], json!([0]));
    run(
        "check_project",
        json!({"project":saved,"target":"fivem","report_id":first["report_id"]}),
    )?;
    for target in ["altv", "ragemp", "single_player"] {
        let args = json!({"project":saved,"target":target});
        assert!(
            run("check_project", args.clone())?
                .get("included_items")
                .is_none()
        );
        let mut mismatched = args;
        mismatched["report_id"] = first["report_id"].clone();
        assert!(run("check_project", mismatched).is_err());
    }
    assert!(run("check_project", json!({"project":saved,"target":"typo"})).is_err());
    Ok(())
}

#[test]
fn first_person_mode_distinguishes_omitted_auto_off_and_alternate() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = fixture(dir.path())?;
    let alternate = dir.path().join("alternate.ydd");
    fs::write(&alternate, b"RSC7abcdefghijklm")?;
    let mut p = project::open(&path)?;
    p.items[0].alternates.push(alternate.display().to_string());
    let source = dir.path().join("with_alternate.vcloth");
    project::save(&source, &p)?;
    let mut args = json!({"project":source,"item":0,"destination":dir.path().join("tagged"),"tags":["winter"]});
    let attached = run("edit_project", args.clone())?;
    let path = Path::new(attached["project"].as_str().unwrap());
    assert_eq!(project::open(path)?.items[0].first_person_alt, Some(0));
    args = json!({"project":path, "item":0});
    for (label, choice) in [("one", Some(1u8)), ("auto", None), ("off", Some(0))] {
        let dest = dir.path().join(label);
        args["first_person_alt"] = json!(choice);
        args["destination"] = json!(dest);
        let saved = run("edit_project", args.clone())?;
        assert_eq!(
            project::open(&dest.join("pack.vcloth"))?.items[0].first_person_alt,
            choice
        );
        args["project"] = saved["project"].clone();
    }
    let dest = dir.path().join("invalid");
    args["destination"] = json!(dest);
    for invalid in [json!(2), json!(-1), json!("auto"), json!(256)] {
        args["first_person_alt"] = invalid;
        assert!(run("edit_project", args.clone()).is_err());
        assert!(!dest.exists());
    }
    Ok(())
}

#[test]
fn rename_requires_a_member_or_declaration() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = fixture(dir.path())?;
    let target = dir.path().join("renamed");
    let mut args = json!({"project":path,"group":"typo","new_name":"Spring","destination":target});
    assert!(run("rename_garment_group", args.clone()).is_err());
    assert!(!target.exists());
    args["group"] = json!("WINTER");
    assert_eq!(run("rename_garment_group", args.clone())?["count"], 1);
    assert_eq!(
        project::open(&target.join("pack.vcloth"))?.items[0].source_group,
        "Spring"
    );
    let unused = run(
        "create_garment_group",
        json!({"project":path,"group":"Unused","destination":dir.path().join("created")}),
    )?;
    args["project"] = unused["project"].clone();
    args["group"] = json!("unused");
    let dest = dir.path().join("empty");
    args["destination"] = json!(dest);
    assert_eq!(run("rename_garment_group", args)?["count"], 0);
    assert_eq!(
        project::open(&dest.join("pack.vcloth"))?.catalog_groups,
        ["Spring"]
    );
    Ok(())
}

#[test]
fn merge_never_drops_row_filters_or_source_guards() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = fixture(dir.path())?;
    let target = dir.path().join("merged");
    let grzy = dir.path().join("save.json");
    fs::write(
        &grzy,
        serde_json::to_vec(&json!({"Addons":[{"Name":"Test","Drawables":[
            {"TypeName":"jbib","SexName":"male","Number":0,"FilePath":"missing.ydd"},
            {"TypeName":"jbib","SexName":"male","Number":1,"FilePath":"shirt.ydd"}
        ]}]}))?,
    )?;
    let base = json!({"project":path,"other":path,"destination":target});
    for (field, value) in [
        ("grzy_items", json!([0])),
        ("durty_items", json!([0])),
        ("relocate", json!(true)),
        ("root", json!(dir.path())),
        ("allow_original_names", json!(true)),
        ("reserve_locked", json!(true)),
        ("expected_revision", json!("a".repeat(64))),
    ] {
        let mut args = base.clone();
        args[field] = value;
        assert!(run("merge_projects", args).is_err(), "{field}");
        assert!(!target.exists());
    }
    let mut args = json!({"project":path,"other":grzy,"destination":target,"root":dir.path(),"grzy_items":[1],"durty_items":[0]});
    assert!(run("merge_projects", args.clone()).is_err());
    assert!(!target.exists());
    args.as_object_mut().unwrap().remove("durty_items");
    assert_eq!(run("merge_projects", args)?["count"], 2);
    Ok(())
}

#[test]
fn durty_zip_merge_checks_the_review_and_selection() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let project = fixture(dir.path())?;
    let archive = dir.path().join("durty.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create(&archive)?);
    for (name, data) in [
        (
            "project.dctproj",
            include_bytes!("../../scripts/fixtures/shirt.dctproj").as_slice(),
        ),
        ("data/model.ydd", b"RSC7abcdefghijklm".as_slice()),
        ("data/diffuse.ytd", b"RSC7abcdefghijklm".as_slice()),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())?;
        std::io::Write::write_all(&mut zip, data)?;
    }
    zip.finish()?;
    let page = run(
        "inspect_durty_project",
        json!({"source":archive,"include_revision":true}),
    )?;
    let target = dir.path().join("merged");
    let mut args = json!({"project":project,"other":archive,"destination":target,
        "durty_items":[0],"expected_revision":"0".repeat(64)});
    assert!(run("merge_projects", args.clone()).is_err());
    args["expected_revision"] = page["source_revision"].clone();
    args["durty_items"] = json!([1]);
    assert!(run("merge_projects", args.clone()).is_err());
    assert!(!target.exists());
    args["durty_items"] = json!([0]);
    args["relocate"] = json!(true);
    args["root"] = json!(dir.path());
    let merged = run("merge_projects", args)?;
    assert_eq!(merged["count"], 2);
    assert!(merged["warnings"].to_string().contains("relocate"));
    assert!(merged["warnings"].to_string().contains("root was ignored"));
    Ok(())
}
