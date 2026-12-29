use super::*;
use crate::{progress, tools::State};

pub(super) fn tools() -> Vec<Value> {
    let mut preview = viewport::scene_schema();
    preview["between_garments"] = json!({"type":"boolean","default":false,"description":"Compare garments with one another instead of against the body."});
    preview["motion"] = viewport::motion_schema();
    let mut scan = preview.clone();
    let index = json!({"type":"integer","minimum":0});
    scan["sampling"] = json!({"type":"string","enum":["pose","quick","detailed"],"default":"pose","description":"Current pose or full motion (24 or 49–241 samples). Omit motion.phase for full scans."});
    scan["refine_sample"] = json!({"type":"integer","minimum":0,"maximum":240,"description":"Sample 25 poses around this zero-based quick or detailed sample."});
    scan["timeline_track"] = json!({"type":"integer","minimum":0,"description":"Include [phase, crossing faces] samples for this track. Track 0 counts unique garment faces across the outfit."});
    scan["offset"] = index.clone();
    scan["limit"] = json!({"type":"integer","minimum":1,"maximum":500,"default":32});
    preview["layer"] = index.clone();
    preview["partner"] = index;
    preview["frame_crossings"] = json!({"type":"boolean","default":false,"description":"Zoom to affected faces. Errors if none cross."});
    preview["size"] = json!({"type":"integer","minimum":128,"maximum":2048,"default":512});
    vec![
        tool(
            "scan_clipping",
            "Check visible outfit or scene layers for intersections. Returns paged totals, garment and crossing-pair tracks with peak poses. Pair counts overlap.",
            true,
            scan,
            &["project"],
        ),
        tool(
            "preview_clipping",
            "Highlight intersections as PNG. Supply outfit or scene. Copy layer and optional partner from scan_clipping. For motion, set motion.phase to peak_phase.",
            true,
            preview,
            &["project"],
        ),
    ]
}

pub(super) fn call(name: &str, args: &Value) -> Result<Value> {
    let project = project::open(&project_file(
        args["project"].as_str().context("Expected project")?,
    )?)?;
    let loaded = viewport::load_scene(args, &project.items)?;
    ensure!(
        !loaded.scene.appearance.only_active,
        "Show the other outfit layers before checking clipping"
    );
    let female = project.items[loaded.scene.index].gender == "female";
    let between = args["between_garments"].as_bool().unwrap_or(false);
    let (mut view, camera) = State::compose_outfit_for_scan(&project.items, loaded, between)?;
    if let Some(motion) = args.get("motion") {
        viewport::apply_motion(&mut view, motion, female)?;
    }
    if name == "scan_clipping" {
        return scan(&view, args);
    }
    ensure!(
        !view.clipping_layers.is_empty(),
        "Show a supported garment with a body, or two supported garments with between_garments"
    );
    let layer = args["layer"].as_u64().map(|n| n as usize);
    let partner = args["partner"].as_u64().map(|n| n as usize);
    let garment = |i: usize| view.clipping_layers.get(i) == Some(&Some(false));
    ensure!(
        layer.is_none_or(garment),
        "Choose a garment layer from scan_clipping"
    );
    if let Some(b) = partner {
        ensure!(
            between && garment(b) && layer.is_some_and(|a| a < b),
            "Use a layer and partner pair from a between_garments scan"
        );
    }
    view.clipping_focus = layer.map(|i| (i, partner));
    view.highlight_intersections = true;
    progress::checkpoint()?;
    if args["frame_crossings"] == true {
        view.frame_crossings(camera)?;
    }
    let size = args["size"].as_u64().unwrap_or(512) as u32;
    let temp = tempfile::tempdir()?;
    let file = temp.path().join("clipping.png");
    view.save_viewport_png(&file, camera, [size; 2], false)?;
    png_content(&file)
}

fn scan(view: &Preview, args: &Value) -> Result<Value> {
    let (offset, limit) = page_args(args, 32, 500)?;
    let sampling = args["sampling"].as_str().unwrap_or("pose");
    let token = progress::Cancellation::current();
    let cancelled = || {
        token
            .as_ref()
            .is_some_and(progress::Cancellation::is_cancelled)
    };
    progress::report(format_args!("Checking {sampling} intersections"));
    let tracks = if sampling == "pose" {
        ensure!(
            args.get("refine_sample").is_none(),
            "Refinement requires quick or detailed sampling"
        );
        view.scan_phases(vec![view.pose_phase], None, cancelled)?
    } else {
        let clip = view
            .animation
            .as_ref()
            .context("Choose a motion for a full scan")?;
        ensure!(
            args["motion"].get("phase").is_none(),
            "Omit motion.phase for a full scan"
        );
        let detailed = sampling == "detailed";
        if let Some(sample) = args["refine_sample"].as_u64() {
            let intervals = if detailed {
                clip.clipping_intervals()
            } else {
                24
            };
            ensure!(
                sample < (intervals + usize::from(detailed)) as u64,
                "Sample out of range"
            );
            view.scan_phases(
                crate::tools::refine_phases(sample as usize, intervals),
                None,
                cancelled,
            )?
        } else {
            view.scan_intersections(detailed, cancelled)?
        }
    };
    let rows: Vec<_> = tracks
        .iter()
        .enumerate()
        .skip(offset as usize)
        .take(limit as usize)
        .map(|(i, t)| {
            let (sample, &(phase, peak)) = t
                .frames
                .iter()
                .enumerate()
                .max_by_key(|(_, f)| f.1)
                .unwrap();
            let affected = t.frames.iter().filter(|f| f.1 > 0).count();
            let mut row = json!({"track":i, "affected_samples":affected, "peak_faces":peak});
            if peak > 0 {
                row["peak_sample"] = json!(sample);
                row["peak_phase"] = json!(phase);
            }
            if let Some(layer) = t.layer {
                row["layer"] = json!(layer);
                row["name"] = json!(view.clipping_names[layer]);
            }
            if let Some(partner) = t.partner {
                row["partner"] = json!(partner);
                row["partner_name"] = json!(view.clipping_names[partner]);
            }
            row
        })
        .collect();
    let next = offset.saturating_add(rows.len() as u64);
    let mut report = json!({
        "samples":tracks[0].frames.len(),"total":tracks.len(),"tracks":rows,
        "next_offset":(next < tracks.len() as u64).then_some(next)
    });
    if let Some(i) = args["timeline_track"].as_u64() {
        let track = tracks
            .get(i as usize)
            .context("Timeline track out of range")?;
        report["timeline"] = json!(track.frames);
    }
    if let Some(clip) = &view.animation {
        report["duration_seconds"] = json!(clip.duration());
    }
    text_content(&report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::animation::{AnimationLibrary, FittingPose};

    fn invoke(name: &str, args: &Value) -> Result<Value> {
        crate::mcp::call(&json!({"name":name, "arguments":args}))
    }

    fn fixture(root: &Path) -> Result<Value> {
        let mut project = project::Project::default();
        for (slot, vertices) in [
            ("jbib", "v 0.2 0.2 -0.5\nv 0.2 0.2 0.5\nv 0.6 0.2 0.5"),
            ("uppr", "v 0 0 0\nv 1 0 0\nv 0 1 0"),
        ] {
            let path = root.join(format!("{slot}.obj"));
            std::fs::write(&path, format!("{vertices}\nf 1 2 3\n"))?;
            project.items.push(pack::Item {
                model: path.to_string_lossy().into_owned(),
                slot: slot.into(),
                gender: "male".into(),
                ..Default::default()
            });
        }
        let path = root.join("pack.vcloth");
        project::save(&path, &project)?;
        Ok(json!({"project":path,"scene":{"item":0,"bodies":[{"model":root.join("uppr.obj")}]}}))
    }

    fn data(content: Value) -> Result<Value> {
        Ok(serde_json::from_str(
            content["text"].as_str().context("Expected text")?,
        )?)
    }

    #[test]
    fn scan_body_then_isolate_garment_pair() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut args = fixture(dir.path())?;
        let body = data(invoke("scan_clipping", &args)?)?;
        assert_eq!(body["tracks"][0]["peak_faces"], 1);
        assert_eq!(body["tracks"][1]["layer"], 0);
        args["between_garments"] = json!(true);
        assert!(invoke("scan_clipping", &args).is_err());
        args["scene"]["layers"] = json!([{"item":1}]);
        let page = data(invoke(
            "scan_clipping",
            &json!({
                "project":args["project"],"scene":args["scene"],"between_garments":true,
                "limit":1,"timeline_track":0
            }),
        )?)?;
        assert_eq!(page["next_offset"], 1);
        assert_eq!(page["timeline"], json!([[null, 2]]));
        let report = data(invoke("scan_clipping", &args)?)?;
        let pair = &report["tracks"][3];
        assert_eq!(pair["peak_faces"], 2);
        args["layer"] = pair["layer"].clone();
        args["partner"] = pair["partner"].clone();
        args["frame_crossings"] = json!(true);
        args["size"] = json!(128);
        let png = invoke("preview_clipping", &args)?;
        assert_eq!(png["mimeType"], "image/png");
        let image = image::load_from_memory(&STANDARD.decode(png["data"].as_str().unwrap())?)?;
        assert_eq!((image.width(), image.height()), (128, 128));
        args["partner"] = args["layer"].clone();
        assert!(invoke("preview_clipping", &args).is_err());
        args["layer"] = json!(1);
        assert!(invoke("preview_clipping", &args).is_err());
        args["size"] = json!(4096);
        assert!(
            invoke("preview_clipping", &args)
                .unwrap_err()
                .to_string()
                .contains("size")
        );
        Ok(())
    }

    #[test]
    fn scan_saved_outfit_with_bundled_motion() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut assets = zip::ZipArchive::new(std::io::Cursor::new(crate::FREEMODE_ZIP))?;
        let mut extract = |name: &str| -> Result<std::path::PathBuf> {
            let path = dir.path().join(name);
            std::io::copy(
                &mut assets.by_name(&format!("mp_f_freemode_01/{name}"))?,
                &mut std::fs::File::create(&path)?,
            )?;
            Ok(path)
        };
        let project = dir.path().join("pack.vcloth");
        let outfit = dir.path().join("running.voutfit");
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
            &project,
            &project::Project {
                items: vec![item],
                ..Default::default()
            },
        )?;
        invoke(
            "save_outfit",
            &json!({
                "project":project,"item":0,"destination":outfit,
                "bodies":[{"model":extract("uppr_000_r.ydd")?},{"model":extract("head_000_r.ydd")?}]
            }),
        )?;
        let report = data(invoke(
            "scan_clipping",
            &json!({
                "project":project, "outfit":outfit, "motion":{"name":"run_up","phase":0.125},
                "timeline_track":0
            }),
        )?)?;
        assert_eq!(report["timeline"][0][0], 0.125);
        assert_eq!(report["timeline"][0][1], report["tracks"][0]["peak_faces"]);
        Ok(())
    }

    #[test]
    fn timeline_bounds_refinement_and_cancellation() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let args = fixture(dir.path())?;
        let p = project::open(&dir.path().join("pack.vcloth"))?;
        let loaded = viewport::load_scene(&args, &p.items)?;
        let (mut view, _) = State::compose_outfit(&p.items, loaded)?;
        assert!(scan(&view, &json!({"sampling":"quick"})).is_err());
        assert!(scan(&view, &json!({"refine_sample":0})).is_err());
        assert!(scan(&view, &json!({"timeline_track":2})).is_err());
        view.animation = Some(AnimationLibrary::pose(FittingPose::Crouch).clips()[0].clone());
        assert!(scan(&view, &json!({"sampling":"quick","refine_sample":24})).is_err());
        assert!(scan(&view, &json!({"sampling":"quick","motion":{"phase":0.3}})).is_err());
        let quick = data(scan(&view, &json!({"sampling":"quick"}))?)?;
        assert_eq!(quick["samples"], 24);
        let full = data(scan(
            &view,
            &json!({"sampling":"detailed","timeline_track":0}),
        )?)?;
        let last = full["samples"].as_u64().unwrap() - 1;
        assert!(last >= 48);
        assert_eq!(full["timeline"][last as usize], json!([1.0, 1]));
        let refined = data(scan(
            &view,
            &json!({"sampling":"detailed","refine_sample":last,"timeline_track":1}),
        )?)?;
        assert_eq!(refined["samples"], 25);
        assert_eq!(refined["timeline"][24], json!([1.0, 1]));
        let token = progress::Cancellation::default();
        token.cancel();
        assert!(progress::with_cancellation(Some(token), || scan(&view, &json!({}))).is_err());
        Ok(())
    }
}
