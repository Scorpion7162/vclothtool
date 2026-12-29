use super::*;
use crate::{
    fit::{batch::BatchReport, bvh::NUM_REGIONS, session::FitSession},
    outfit::digest,
};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, path::PathBuf};

// In RegionId order.
const REGIONS: [&str; NUM_REGIONS] = [
    "pelvis",
    "left_thigh",
    "right_thigh",
    "left_calf",
    "right_calf",
    "torso",
    "left_arm",
    "right_arm",
];

pub(super) fn tools() -> Vec<Value> {
    let path = json!({"type":"string","minLength":1});
    let common = json!({
        "source_body":path, "target_body":path,
        "pair_map":{"type":"string","minLength":1,"description":"Optional validated PairMap JSON for this body pair."},
        "project":path,
        "items":{"type":"array","minItems":1,"uniqueItems":true,"items":{"type":"integer","minimum":0}},
        "garment":path,
        "strength":{"type":"number","minimum":0,"maximum":1,"default":1},
        "clearance_mm":{"type":"number","minimum":0,"maximum":10,"default":2},
        "regions":{"type":"array","minItems":1,"uniqueItems":true,"items":{"type":"string","enum":REGIONS},"description":"Active regions. Omit for all."},
        "enhanced_contact":{"type":"boolean","default":false},
        "include_parts":{"type":"boolean","description":"Include quality metrics for each reopened geometry and LOD."}
    });
    let mut preview = common.clone();
    preview["render"] = json!({"type":"boolean","description":"For one garment, return its fitted base model as a PNG instead of a report."});
    let mut apply = common;
    apply["destination"] = path;
    apply["review_id"] = json!({"type":"string","pattern":"^[0-9a-f]{64}$","description":"Pass after reviewing preview_fit warnings. A stale ID always blocks publication."});
    let mut tools = vec![
        tool(
            "preview_fit",
            "Fit Legacy YDDs in scratch storage. Supply project + zero-based items (including their alternates), or one garment path. Returns verdicts, warnings and review_id.",
            true,
            preview,
            &["source_body", "target_body"],
        ),
        tool(
            "fit_to_body",
            "Fit Legacy YDDs to a new body. Supply project + zero-based items for a new managed folder, or garment for a new .ydd file. Review results require preview_fit's review_id.",
            false,
            apply,
            &["source_body", "target_body", "destination"],
        ),
    ];
    for definition in &mut tools {
        definition["inputSchema"]["dependentRequired"] =
            json!({"project":["items"],"items":["project"]});
    }
    tools
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    source_body: PathBuf,
    target_body: PathBuf,
    pair_map: Option<PathBuf>,
    project: Option<String>,
    items: Option<Vec<usize>>,
    garment: Option<String>,
    strength: Option<f64>,
    clearance_mm: Option<f64>,
    regions: Option<Vec<String>>,
    #[serde(default)]
    enhanced_contact: bool,
    #[serde(default)]
    include_parts: bool,
    #[serde(default)]
    render: bool,
    destination: Option<PathBuf>,
    review_id: Option<String>,
}

fn summary(batch: &BatchReport, include_parts: bool) -> Value {
    let mut items = Vec::with_capacity(batch.items.len());
    for row in &batch.items {
        let mut item = json!({"item":row.item_index,"status":row.status});
        if let Some(error) = &row.error {
            item["error"] = json!(error);
        }
        let mut models = Vec::with_capacity(row.reports.len());
        for (i, report) in row.reports.iter().enumerate() {
            let mut model = json!({
                "alternate":i.checked_sub(1), "verdict":report.verdict,
                "correspondence":report.correspondence_mode, "warnings":report.warnings,
            });
            if include_parts {
                model["parts"] = json!(report.parts);
            }
            models.push(model);
        }
        item["models"] = Value::Array(models);
        items.push(item);
    }
    let mut out = json!({"passed":batch.passed,"review":batch.review,"failed":batch.failed,"skipped":batch.skipped,"elapsed_ms":batch.elapsed_ms});
    out["items"] = Value::Array(items);
    out
}

fn review_id<'a>(mut hash: Sha256, paths: impl Iterator<Item = &'a Path>) -> Result<String> {
    for path in paths {
        crate::progress::checkpoint()?;
        hash.update(digest(path)?);
    }
    Ok(format!("{:x}", hash.finalize()))
}

pub(super) fn call(name: &str, args: &Value) -> Result<Value> {
    let req: Request = serde::Deserialize::deserialize(args)?;
    let apply = name == "fit_to_body";
    ensure!(
        req.destination.is_some() == apply && (apply || req.review_id.is_none()),
        "Use destination and review_id only with fit_to_body"
    );
    if let Some(dest) = &req.destination {
        crate::grzy::local(dest)?;
        ensure!(
            !dest.try_exists()? && !dest.is_symlink(),
            "Destination already exists"
        );
        if req.garment.is_some() {
            ensure!(
                dest.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("ydd")),
                "Choose a new .ydd destination"
            );
        }
    }
    let (source, mut p, selected) = match (req.project, req.items, req.garment) {
        (Some(input), Some(indices), None) => {
            ensure!(
                !indices.is_empty()
                    && indices.iter().collect::<BTreeSet<_>>().len() == indices.len(),
                "Select distinct garment indices"
            );
            let file = project_file(&input)?;
            ensure!(
                !project::enhanced_folder(&file).try_exists()?,
                "Fit requires a Legacy-only project"
            );
            let p = project::open(&file)?;
            (Some(file), p, indices)
        }
        (None, None, Some(model)) => {
            models::asset(Path::new(&model), &["ydd"])?;
            let item = pack::Item {
                model,
                ..Default::default()
            };
            (
                None,
                project::Project {
                    items: vec![item],
                    ..Default::default()
                },
                vec![0],
            )
        }
        _ => anyhow::bail!("Supply project and items together, or one standalone garment path"),
    };
    ensure!(
        !req.render || (!apply && selected.len() == 1 && !req.include_parts),
        "Render one garment with preview_fit and omit include_parts"
    );
    let items = selected
        .iter()
        .map(|&idx| {
            let item = p
                .items
                .get(idx)
                .with_context(|| format!("Unknown garment {idx}"))?;
            Ok((idx, item))
        })
        .collect::<Result<Vec<_>>>()?;
    models::asset(&req.source_body, &["ydd"])?;
    models::asset(&req.target_body, &["ydd"])?;
    if let Some(path) = &req.pair_map {
        models::asset(path, &["json"])?;
    }
    let mut session = FitSession::default();
    session.source_body = Some(req.source_body);
    session.target_body = Some(req.target_body);
    session.map_path = req.pair_map;
    let settings = &mut session.settings;
    if let Some(strength) = req.strength {
        ensure!(
            (0.0..=1.0).contains(&strength),
            "Expected strength from 0 to 1"
        );
        settings.strength = strength;
    }
    if let Some(clearance) = req.clearance_mm {
        ensure!(
            (0.0..=10.0).contains(&clearance),
            "Expected clearance_mm from 0 to 10"
        );
        settings.clearance_mm = clearance;
    }
    settings.enhanced_contact = req.enhanced_contact;
    if let Some(regions) = req.regions {
        settings.active_regions.fill(false);
        for region in regions {
            let index = REGIONS
                .iter()
                .position(|&r| r == region)
                .with_context(|| format!("Unknown region {region}"))?;
            ensure!(!settings.active_regions[index], "Repeated region {region}");
            settings.active_regions[index] = true;
        }
    }
    let scratch = tempfile::tempdir()?;
    let samples = if items.len() == 1 { 4000 } else { 2000 };
    // Keep warning-bearing files private until the entire batch matches the reviewed bytes.
    let (batch, staged, bodies) =
        session.stage_batch(&items, scratch.path(), samples, |_, _, _, _| true)?;
    if req.render {
        batch.require_complete(staged.len())?;
        let texture = items[0].1.preview_texture().map(Path::new);
        let preview = Preview::load_at(&staged[0].1, texture, None, 0)?;
        let file = scratch.path().join("fit.png");
        preview.save_with_background(
            &file,
            crate::preview::ViewportCamera::new(DEFAULT_PREVIEW_CAMERA, [0.; 2]),
            [512; 2],
            true,
            crate::preview::Backdrop::Studio,
        )?;
        return png_content(&file);
    }
    let mut output = summary(&batch, req.include_parts);
    if let Err(error) = batch.require_complete(staged.len()) {
        if apply {
            return Err(error);
        }
        return text_content(&output);
    }
    let settings = &session.settings;
    let mut hash = Sha256::new();
    serde_json::to_writer(
        &mut hash,
        &(
            batch.algo_version,
            bodies,
            &selected,
            settings.strength,
            settings.clearance_mm,
            settings.active_regions,
            settings.enhanced_contact,
        ),
    )?;
    for row in &batch.items {
        serde_json::to_writer(&mut hash, &(row.item_index, row.status, &row.staged_files))?;
        for report in &row.reports {
            serde_json::to_writer(
                &mut hash,
                &(&report.garment_sha256, &report.parts, &report.warnings),
            )?;
        }
    }
    let id = review_id(
        hash.clone(),
        staged.iter().flat_map(|(_, model, alternates)| {
            std::iter::once(model)
                .chain(alternates)
                .map(PathBuf::as_path)
        }),
    )?;
    output["review_id"] = json!(id);
    let Some(dest) = req.destination else {
        return text_content(&output);
    };
    if let Some(expected) = req.review_id {
        ensure!(
            expected == id,
            "Fit review_id changed. Run preview_fit again"
        );
    } else {
        ensure!(
            batch.review == 0,
            "Review warnings with preview_fit, then pass its review_id to fit_to_body"
        );
    }
    if let Some(file) = source {
        for (index, model, alternates) in staged {
            let item = &mut p.items[index];
            let utf8 = |path: PathBuf| {
                path.into_os_string()
                    .into_string()
                    .map_err(|_| anyhow::anyhow!("Expected UTF-8 fitted path"))
            };
            item.model = utf8(model)?;
            item.alternates = alternates.into_iter().map(utf8).collect::<Result<_>>()?;
        }
        create_directory(&dest, |dir| {
            project::stage_revision(dir, p, &file)?;
            let saved = project::open(&dir.join("pack.vcloth"))?;
            ensure!(
                selected.iter().all(|&i| i < saved.items.len()),
                "Missing fitted garment"
            );
            let fitted = batch
                .items
                .iter()
                .filter(|row| !row.staged_files.is_empty());
            let saved_id = review_id(
                hash,
                fitted.flat_map(|row| {
                    let item = &saved.items[row.item_index];
                    std::iter::once(&item.model)
                        .chain(&item.alternates)
                        .map(Path::new)
                }),
            )?;
            ensure!(id == saved_id, "Fitted YDDs changed during project copy");
            Ok(())
        })?;
        output["project"] = json!(dest.join("pack.vcloth"));
    } else {
        let parent = dest
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        crate::progress::copy(std::fs::File::open(&staged[0].1)?, &mut temp)?;
        ensure!(
            id == review_id(hash, std::iter::once(temp.path()))?,
            "Fitted YDD changed during copy"
        );
        crate::progress::begin_commit()?;
        temp.persist_noclobber(&dest)?;
        output["garment"] = json!(dest);
    }
    text_content(&output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::legacy_mesh::synth::{SynthOptions, build_synthetic_ydd};

    fn mesh(dir: &Path, name: &str, z: f32) -> Result<String> {
        let path = dir.join(name);
        let points = if name.ends_with("body.ydd") {
            vec![[0., 0., z], [1., 0., z], [0., 1., z]]
        } else {
            vec![[0.1, 0.1, z], [0.4, 0.1, z], [0.1, 0.4, z]]
        };
        let part = (0, points, vec![[0., 0., 1.]; 3], vec![[0, 1, 2]], 1);
        std::fs::write(&path, build_synthetic_ydd(&[part], SynthOptions::default()))?;
        Ok(path.to_str().unwrap().into())
    }

    fn run(name: &str, args: &Value) -> Result<Value> {
        let result = super::super::call(&json!({"name":name,"arguments":args}))?;
        if result["type"] == "image" {
            return Ok(result);
        }
        Ok(serde_json::from_str(result["text"].as_str().unwrap())?)
    }

    #[test]
    fn fitted_standalone_moves_garment_to_target_and_keeps_original() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let source = mesh(root, "body.ydd", 0.)?;
        let target = mesh(root, "target_body.ydd", 0.005)?;
        let garment = mesh(root, "garment.ydd", 0.01)?;
        let copy = root.join("fitted.ydd");
        let mut args = json!({"source_body":source,"target_body":target,"garment":garment,"strength":1.0,"clearance_mm":2,"enhanced_contact":true});
        let preview = run("preview_fit", &args)?;
        assert_eq!(preview["failed"], 0, "{preview}");
        args["destination"] = json!(root.join("fitted.ytd"));
        assert!(run("fit_to_body", &args).is_err());
        args["destination"] = json!(copy);
        args["review_id"] = preview["review_id"].clone();
        run("fit_to_body", &args)?;
        let check = |path: &Path, z: f64| -> Result<()> {
            let mesh = crate::preview::legacy_mesh::inspect(path)?;
            for p in &mesh.parts[0].positions {
                assert!((p[2] - z).abs() < 1e-5, "{p:?}");
            }
            Ok(())
        };
        check(&copy, 0.015)?;
        check(Path::new(&garment), 0.01)
    }

    #[test]
    fn standalone_review_binds_settings_and_bytes_and_never_overwrites() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let body = mesh(root, "body.ydd", 0.)?;
        let garment = mesh(root, "garment.ydd", 0.)?;
        let copy = root.join("copy.ydd");
        let mut args = json!({"source_body":body,"target_body":body,"garment":garment,"strength":0,"regions":["pelvis"],"enhanced_contact":true});
        for invalid in [
            json!({"project":"x"}),
            json!({"items":[0]}),
            json!({"regions":[]}),
            json!({"regions":["unknown"]}),
            json!({"regions":["torso","torso"]}),
            json!({"strength":1.01}),
            json!({"clearance_mm":-1}),
            json!({"pair_map":body}),
            json!({"destination":copy}),
        ] {
            let mut bad = args.clone();
            bad.as_object_mut()
                .unwrap()
                .extend(invalid.as_object().unwrap().clone());
            assert!(run("preview_fit", &bad).is_err(), "{bad}");
        }
        args["render"] = json!(true);
        let image = run("preview_fit", &args)?;
        assert_eq!(image["mimeType"], "image/png");
        assert!(
            STANDARD
                .decode(image["data"].as_str().unwrap())?
                .starts_with(b"\x89PNG")
        );
        args.as_object_mut().unwrap().remove("render");
        args["include_parts"] = json!(true);
        let preview = run("preview_fit", &args)?;
        assert_eq!(preview["review"], 1, "{preview}");
        let model = &preview["items"][0]["models"][0];
        assert_eq!(model["correspondence"], "indexed");
        assert_eq!(model["parts"][0]["quality"]["verdict"], "Review");
        assert!(!model["warnings"].as_array().unwrap().is_empty());
        args["destination"] = json!(copy);
        args["include_parts"] = json!(false);
        assert!(
            run("fit_to_body", &args)
                .unwrap_err()
                .to_string()
                .contains("review_id")
        );
        args["review_id"] = preview["review_id"].clone();
        args["enhanced_contact"] = json!(false);
        assert!(run("fit_to_body", &args).is_err());
        args["enhanced_contact"] = json!(true);
        let original = std::fs::read(&garment)?;
        mesh(root, "garment.ydd", 0.01)?;
        assert!(run("fit_to_body", &args).is_err());
        std::fs::write(&garment, &original)?;
        assert!(!copy.exists());
        let applied = run("fit_to_body", &args)?;
        assert_eq!(applied["garment"], json!(copy));
        assert_eq!(std::fs::read(&copy)?, original);
        assert!(run("fit_to_body", &args).is_err());
        assert_eq!(std::fs::read(&garment)?, original);
        Ok(())
    }

    #[test]
    fn project_batch_preserves_alternates_and_rejects_partial_publication() -> Result<()> {
        use crate::fit::pipeline::{ALGO_VERSION, PAIR_MAP_VERSION, PairMap};
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let body = mesh(root, "body.ydd", 0.)?;
        let map = root.join("pair.json");
        PairMap {
            version: PAIR_MAP_VERSION,
            algo_version: ALGO_VERSION,
            source_hash: digest(Path::new(&body))?,
            target_hash: digest(Path::new(&body))?,
            anchors: vec![(0, [1., 0., 0.]), (0, [0., 1., 0.]), (0, [0., 0., 1.])],
        }
        .save(&map)?;
        let project = root.join("test.vcloth");
        let mut p = project::Project {
            link_assets: true,
            addon: true,
            ..Default::default()
        };
        for index in 0..2 {
            p.items.push(pack::Item {
                model: mesh(root, &format!("jbib_{index:03}_u.ydd"), 0.01)?,
                gender: "female".into(),
                slot: "jbib".into(),
                index,
                ..Default::default()
            });
        }
        p.items.push(pack::Item {
            model: mesh(root, "jbib_002_u.ydd", 0.01)?,
            gender: "female".into(),
            slot: "jbib".into(),
            index: 2,
            reserved_drawable: true,
            ..Default::default()
        });
        let alt = mesh(root, "alt.ydd", 0.012)?;
        p.items[1].alternates.push(alt.clone());
        project::save(&project, &p)?;
        let original = std::fs::read(&project)?;
        let dest = root.join("fitted");
        let mut args = json!({"project":project,"items":[1,2,0],"source_body":body,"target_body":body,"pair_map":map});
        for bad in [json!([]), json!([1, 1]), json!([9])] {
            let mut invalid = args.clone();
            invalid["items"] = bad;
            assert!(run("preview_fit", &invalid).is_err());
        }
        let mut reserved = args.clone();
        reserved["items"] = json!([2]);
        let skipped = run("preview_fit", &reserved)?;
        assert_eq!(skipped["skipped"], 1);
        assert!(skipped.get("review_id").is_none());
        reserved["destination"] = json!(dest);
        assert!(run("fit_to_body", &reserved).is_err());
        let paired = root.join("Enhanced");
        std::fs::create_dir(&paired)?;
        assert!(run("preview_fit", &args).is_err());
        std::fs::remove_dir(paired)?;
        let mut render = args.clone();
        render["render"] = json!(true);
        assert!(run("preview_fit", &render).is_err());
        let preview = run("preview_fit", &args)?;
        assert_eq!(preview["passed"], 2, "{preview}");
        assert_eq!(preview["skipped"], 1);
        assert_eq!(preview["items"][0]["item"], 1);
        let alternate = &preview["items"][0]["models"][1];
        assert_eq!(alternate["alternate"], 0);
        assert_eq!(alternate["correspondence"], "mapped");
        assert!(alternate.get("parts").is_none());
        let saved_alt = std::fs::read(&alt)?;
        std::fs::write(&alt, b"damaged")?;
        let blocked = run("preview_fit", &args)?;
        assert_eq!(blocked["failed"], 1, "{blocked}");
        assert!(blocked.get("review_id").is_none());
        args["destination"] = json!(dest);
        assert!(run("fit_to_body", &args).is_err());
        std::fs::write(&alt, &saved_alt)?;
        let cancel = crate::progress::Cancellation::default();
        cancel.cancel();
        assert!(
            crate::progress::with_cancellation(Some(cancel), || run("fit_to_body", &args)).is_err()
        );
        assert!(!dest.exists());
        let result = run("fit_to_body", &args)?;
        let fitted = project::open(Path::new(result["project"].as_str().unwrap()))?;
        assert!(!fitted.link_assets);
        assert_eq!(fitted.items.len(), 3);
        assert!(fitted.items[2].reserved_drawable);
        assert!(Path::new(&fitted.items[1].alternates[0]).is_file());
        assert_eq!(std::fs::read(&project)?, original);
        assert_eq!(std::fs::read(&alt)?, saved_alt);
        Ok(())
    }
}
