use super::*;
use std::fs;

fn invoke(name: &str, args: Value) -> Result<Value> {
    let content = crate::mcp::call(&json!({"name":name,"arguments":args}))?;
    if let Some(text) = content["text"].as_str() {
        return Ok(serde_json::from_str(text)?);
    }
    Ok(content)
}

fn triangle(root: &Path) -> Result<std::path::PathBuf> {
    let path = root.join("triangle.obj");
    fs::write(
        &path,
        "v -1 0 -1\nv 1 0 -1\nv 0 0 1\nvt 0 0\nvt 1 0\nvt 0.5 1\nf 1/1 2/2 3/3\n",
    )?;
    Ok(path)
}

#[test]
fn cancelled_preset_writes_leave_no_output() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let outfit = dir.path().join("cancelled.voutfit");
    let motion = dir.path().join("cancelled.vmotion");
    let model = triangle(dir.path())?;
    let items = [pack::Item {
        model: model.to_string_lossy().into_owned(),
        slot: "jbib".into(),
        gender: "male".into(),
        ..Default::default()
    }];
    let token = crate::progress::Cancellation::default();
    token.cancel();
    crate::progress::with_cancellation(Some(token), || {
        let err = outfit::save(&json!({"destination":outfit,"item":0}), &items).unwrap_err();
        assert!(err.to_string().contains("Cancelled"), "{err}");
        let err =
            motion::save(&json!({"gender":"male","pose":"sit","destination":motion})).unwrap_err();
        assert!(err.to_string().contains("Cancelled"), "{err}");
    });
    assert!(!outfit.exists() && !motion.exists());
    Ok(())
}

#[test]
fn pick_and_render_loose_model() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let model = triangle(dir.path())?;
    let mut view = json!({"model":model,"yaw":0,"pitch":0,"width":160,"height":128,"solo_section":0,"render_mode":"Normals","hour":6,"wire":true});
    let result = invoke("preview_item", view.clone())?;
    let png = image::load_from_memory(&STANDARD.decode(result["data"].as_str().unwrap())?)?;
    assert_eq!([png.width(), png.height()], [160, 128]);
    view["point"] = json!([0.5, 0.5]);
    let hit = invoke("pick_viewport", view.clone())?;
    assert_eq!(hit["hit"]["section"], 0);
    assert_eq!(hit["hit"]["vertices"], json!([0, 1, 2]));
    assert!(hit["hit"]["uv"].is_array());
    view["point"] = json!([0.01, 0.01]);
    assert!(invoke("pick_viewport", view.clone())?["hit"].is_null());
    view["point"] = json!([1., 0.4]);
    assert!(invoke("pick_viewport", view).is_err());
    for mut args in [
        json!({"solo_section":1}),
        json!({"solo_section":0,"hide_section":0}),
        json!({"motion":{"name":"walk"}}),
        json!({"motion":{"pose":"sit"}}),
        json!({"motion":{"clip":0,"expression":1}}),
        json!({"motion":{"name":"run","uv":{"target":1,"shader":0,"drawable":0}}}),
        json!({"hour":2,"lighting":"Studio"}),
        json!({"camera_slot":1}),
        json!({"pan":[0.,5.]}),
        json!({"texture":0}),
        json!({"yaw":7}),
        json!({"zoom":0}),
        json!({"render_mode":"unknown"}),
    ] {
        args["model"] = json!(model);
        assert!(invoke("preview_item", args.clone()).is_err(), "{args}");
    }
    Ok(())
}

#[test]
fn bookmarks_scene_and_preset_workflow() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let mut assets = zip::ZipArchive::new(std::io::Cursor::new(crate::FREEMODE_ZIP))?;
    let mut extract = |file: &str| -> Result<std::path::PathBuf> {
        let dest = root.join(file);
        std::io::copy(
            &mut assets.by_name(&format!("mp_f_freemode_01/{file}"))?,
            &mut fs::File::create(&dest)?,
        )?;
        Ok(dest)
    };
    let source = root.join("pack.vcloth");
    let item = pack::Item {
        model: extract("jbib_000_u.ydd")?.to_string_lossy().into_owned(),
        textures: vec![
            extract("jbib_diff_000_a_uni.ytd")?
                .to_string_lossy()
                .into_owned(),
        ],
        slot: "jbib".into(),
        gender: "female".into(),
        ..Default::default()
    };
    project::save(
        &source,
        &project::Project {
            items: vec![item],
            ..Default::default()
        },
    )?;
    let original = fs::read(&source)?;
    let target = root.join("revision");
    let create = json!({"project":source,"destination":target,"camera_slot":2,"camera":[0.0,0.1,1.2],"pan":[0.1,-0.1],"garment_focus":true});
    let revision = invoke("set_camera", create.clone())?["project"].clone();
    assert!(invoke("set_camera", create).is_err());
    assert_eq!(original, fs::read(&source)?);
    let inline = json!({"project":revision,"item":0,"width":128,"height":128,"yaw":0.0,"pitch":0.1,"zoom":1.2,"pan":[0.1,-0.1]});
    let mut stored = json!({"project":revision,"item":0,"width":128,"height":128,"camera_slot":2});
    assert_eq!(
        invoke("preview_item", inline)?,
        invoke("preview_item", stored.clone())?
    );
    stored["pan"] = json!([0, 0]);
    assert!(invoke("preview_item", stored).is_err());
    let cleared = invoke(
        "set_camera",
        json!({"project":revision,"destination":root.join("cleared"),"camera_slot":2,"clear":true}),
    )?;
    assert!(
        invoke(
            "preview_item",
            json!({"project":cleared["project"],"item":0,"camera_slot":2})
        )
        .is_err()
    );
    for mut args in [
        json!({"camera":[0,0,0]}),
        json!({"camera":[0,0,2],"clear":true}),
        json!({"clear":true}),
        json!({}),
    ] {
        args["project"] = json!(source);
        args["destination"] = json!(root.join("blocked"));
        args["camera_slot"] = json!(1);
        assert!(invoke("set_camera", args).is_err());
        assert!(!root.join("blocked").exists());
    }
    let head = extract("head_000_r.ydd")?;
    let scene = json!({"item":0,"bodies":[{"model":extract("uppr_000_r.ydd")?},{"model":head}],"render_mode":"Clay","lighting":"Soft","hide_default_ped":true,"bulk_only":true});
    let outfit = root.join("saved.voutfit");
    let mut save = scene.clone();
    save["project"] = revision.clone();
    save["destination"] = json!(outfit);
    invoke("save_outfit", save)?;
    let look = invoke(
        "inspect_outfit",
        json!({"project":revision,"outfit":outfit}),
    )?;
    assert_eq!(look["lighting"], "Soft");
    assert_eq!(look["hide_default_ped"], true);
    assert_eq!(look["bulk_only"], true);
    assert_eq!(look["bodies"][1]["name"], "head_000_r.ydd");
    assert!(
        invoke(
            "inspect_outfit",
            json!({"project":revision,"outfit":source})
        )
        .is_err()
    );
    let pose = root.join("sit.vmotion");
    invoke(
        "save_motion",
        json!({"destination":pose,"gender":"female","pose":"sit","phase":0.5}),
    )?;
    let a = invoke(
        "preview_outfit",
        json!({"project":revision,"outfit":outfit,"motion":{"source":pose},"camera_slot":2,"size":128}),
    )?;
    let b = invoke(
        "preview_outfit",
        json!({"project":revision,"scene":scene,"motion":{"pose":"sit","phase":0.5},"camera_slot":2,"size":128}),
    )?;
    assert!(a["data"] == b["data"]);
    let c = invoke(
        "preview_outfit",
        json!({"project":revision,"scene":scene,"motion":{"name":"walk","phase":0.15},"camera_slot":2,"size":128}),
    )?;
    assert!(a["data"] != c["data"]);
    let xml = root.join("face.xml");
    fs::write(
        &xml,
        r#"<ClipDictionary><Animations><Item>
          <Hash>face</Hash><FrameCount value="1"/><SequenceFrameLimit value="1"/><Duration value="0"/>
          <BoneIds><Item><BoneId value="31086"/><Track value="24"/></Item></BoneIds>
          <Sequences><Item><SequenceData>
            <Item><Channels><Item><Type value="StaticFloat"/><Value value="2"/></Item></Channels></Item>
          </SequenceData></Item></Sequences>
        </Item></Animations></ClipDictionary>"#,
    )?;
    let dest = root.join("face.json");
    let template = json!({"model":head,"source":xml,"clip":0,"destination":dest});
    let library = crate::preview::animation::AnimationLibrary::open(&xml)?;
    let view = Preview::load(&head, None)?;
    let token = crate::progress::Cancellation::default();
    token.cancel();
    let cancelled = crate::progress::with_cancellation(Some(token), || {
        crate::preview::animation::FacialRetarget::template(&library.clips()[0], &view, &dest)
    });
    assert!(cancelled.unwrap_err().to_string().contains("Cancelled"));
    assert!(!dest.exists());
    let result = invoke("export_facial_mapping", template.clone())?;
    assert_eq!(result["sources"], 1);
    assert!(invoke("export_facial_mapping", template).is_err());
    invoke(
        "preview_item",
        json!({"model":head,"width":128,"height":128,"motion":{"source":xml,"clip":0,"facial_mapping":dest}}),
    )?;
    assert!(
        invoke(
            "preview_outfit",
            json!({"project":revision,"outfit":outfit,"scene":scene})
        )
        .is_err()
    );
    assert!(
        invoke(
            "preview_outfit",
            json!({"project":revision,"scene":{"item":0,"layers":[{"item":0}]}})
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn dictionaries_and_motion_presets() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("run.vmotion");
    let source = dir.path().join("male.ycd");
    fs::write(
        &source,
        crate::preview::animation::AnimationLibrary::bundled_bytes(false),
    )?;
    let page = invoke(
        "list_animations",
        json!({"query":"RUN","limit":1,"source":source}),
    )?;
    assert_eq!(page["next_offset"], 1);
    assert_eq!(page["poses"].as_array().unwrap().len(), 7);
    let clip = &page["clips"][0];
    let args = json!({"clip":clip["clip"],"gender":"male","phase":0.125,"source":source,"destination":file});
    let saved = invoke("save_motion", args.clone())?;
    assert_eq!(saved["name"], clip["name"]);
    let bytes = fs::read(&file)?;
    assert!(invoke("save_motion", args).is_err());
    assert_eq!(fs::read(&file)?, bytes);
    let next = invoke(
        "list_animations",
        json!({"offset":1,"limit":1,"query":"run"}),
    )?;
    assert_ne!(next["clips"][0]["clip"], clip["clip"]);
    assert!(invoke("list_animations", json!({"limit":0})).is_err());
    assert!(invoke("list_animations", json!({"offset":u64::MAX}))?["next_offset"].is_null());
    assert!(
        invoke(
            "save_motion",
            json!({"source":file,"gender":"female","destination":dir.path().join("wrong.vmotion")})
        )
        .is_err()
    );
    for mut args in [
        json!({"pose":"sit","clip":0}),
        json!({"name":"unknown"}),
        json!({"name":"walk","clip":1}),
        json!({"clip":u64::MAX}),
        json!({"phase":1.5,"name":"walk"}),
        json!({"pose":"bad"}),
    ] {
        args["gender"] = json!("male");
        args["destination"] = json!(dir.path().join("no.vmotion"));
        assert!(invoke("save_motion", args).is_err());
    }
    assert!(!dir.path().join("no.vmotion").exists());
    Ok(())
}

#[test]
fn turntables_reject_existing_files_and_invalid_settings() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let model = triangle(root)?;
    let source = root.join("pack.vcloth");
    project::save(
        &source,
        &project::Project {
            items: vec![pack::Item {
                model: model.to_string_lossy().into_owned(),
                slot: "jbib".into(),
                gender: "male".into(),
                ..Default::default()
            }],
            ..Default::default()
        },
    )?;
    let mut pick = json!({"project":source,"scene":{"item":0,"hide_default_ped":true},"point":[0.5,0.5],"size":128,"yaw":0,"pitch":0});
    assert_eq!(invoke("pick_viewport", pick.clone())?["hit"]["triangle"], 0);
    pick["width"] = json!(128);
    assert!(invoke("pick_viewport", pick).is_err());
    for (name, mut args) in [
        ("export_turntable", json!({"model":model})),
        (
            "export_outfit_turntable",
            json!({"project":source,"scene":{"item":0}}),
        ),
    ] {
        let file = root.join(format!("{name}.gif"));
        args["destination"] = json!(file);
        args["yaw"] = json!(0.2);
        args["lighting"] = json!("Rim");
        let report = invoke(name, args.clone())?;
        assert_eq!(report["frames"], 60);
        let result = fs::read(&file)?;
        assert!(result.starts_with(b"GIF"));
        assert!(invoke(name, args.clone()).is_err());
        assert_eq!(fs::read(&file)?, result);
        args["zoom"] = json!(9);
        args["destination"] = json!(root.join("invalid.gif"));
        assert!(invoke(name, args).is_err());
        assert!(!root.join("invalid.gif").exists());
    }
    Ok(())
}
