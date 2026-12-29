use super::*;

pub(super) fn run(args: &Value) -> Result<Value> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Assignment {
        source: std::path::PathBuf,
        template: Option<std::path::PathBuf>,
        slot: Option<String>,
    }
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Edit {
        assignments: Option<Vec<Assignment>>,
        project: Option<String>,
        destination: std::path::PathBuf,
        folder: Option<std::path::PathBuf>,
        remove: Option<String>,
    }
    let e: Edit = serde_json::from_value(args.clone())?;
    ensure!(
        [
            e.folder.is_some(),
            e.remove.is_some(),
            e.assignments.is_some()
        ]
        .into_iter()
        .filter(|v| *v)
        .count()
            == 1,
        "Supply exactly one of folder, assignments or remove"
    );
    let source = e.project.as_deref().map(project_file).transpose()?;
    let mut p = match &source {
        Some(path) => project::open(path)?,
        None => project::Project::default(),
    };
    let mut generated = None;
    if let Some(folder) = e.folder {
        let incoming = crate::extras::import_makeup(&folder, &mut generated)?;
        ensure!(
            !incoming.is_empty(),
            "No makeup replacement PNG, DDS or YTD files found"
        );
        p.makeup.extend(incoming);
    }
    if let Some(assignments) = e.assignments {
        ensure!(
            !assignments.is_empty(),
            "Supply at least one makeup assignment"
        );
        let scratch = generated.get_or_insert(tempfile::tempdir()?);
        let mut incoming = std::collections::BTreeMap::new();
        for (i, pair) in assignments.into_iter().enumerate() {
            crate::progress::checkpoint()?;
            let folder = scratch.path().join(i.to_string());
            std::fs::create_dir(&folder)?;
            let files = match (pair.template, pair.slot) {
                (Some(template), None) => {
                    crate::extras::assign_makeup(&pair.source, &template, &folder)
                }
                (None, Some(slot)) => {
                    let slot = slot.to_ascii_lowercase();
                    ensure!(
                        p.makeup.contains_key(&slot),
                        "No existing makeup slot {slot} in project"
                    );
                    models::asset(&pair.source, &["ytd"])?;
                    crate::extras::replacement_ytd(&pair.source, &slot, &folder)
                }
                _ => anyhow::bail!(
                    "Supply either template or slot for makeup assignment {}",
                    i + 1
                ),
            }
            .with_context(|| format!("Makeup assignment {}", i + 1))?;
            for (slot, file) in files {
                ensure!(
                    !incoming.contains_key(&slot),
                    "Duplicate makeup slot {slot}"
                );
                incoming.insert(slot, file);
            }
        }
        p.makeup.extend(incoming);
    }
    if let Some(name) = e.remove {
        ensure!(
            p.makeup.remove(&name.to_ascii_lowercase()).is_some(),
            "Makeup replacement not found"
        );
    }
    let count = p.makeup.len();
    create_directory(&e.destination, |stage| match &source {
        Some(path) => project::stage_revision(stage, p, path),
        None => project::stage_new(stage, p),
    })?;
    Ok(json!({"project":e.destination.join("pack.vcloth"),"makeup_count":count}))
}

#[test]
fn assign_stack_and_repair_damaged_overlay() -> Result<()> {
    use std::fs;
    let dir = tempfile::tempdir()?;
    let path = |file: &str| dir.path().join(file);
    let png = path("color.png");
    let stack = path("paint.vmakeup");
    let name = "mp_fm_faov_eyebrowm_006";
    let slot = format!("{name}.ytd");
    let template = path(&slot);
    image::RgbaImage::from_fn(16, 8, |x, _| {
        image::Rgba([121, 30, 33, if x < 8 { 255 } else { 0 }])
    })
    .save(&png)?;
    crate::texture::write_overlay_ytd(&png, name, &template)?;
    crate::extras::save_stack(
        &stack,
        &[crate::extras::MakeupLayer::new(
            "Paint".into(),
            image::RgbaImage::from_fn(8, 4, |x, _| {
                image::Rgba([1, 155, 30, if x < 4 { 0 } else { 255 }])
            }),
        )],
    )?;
    let edit = |args: Value| super::call(&json!({"name":"edit_makeup","arguments":args}));
    let original = path("original");
    edit(json!({"assignments":[{"template":template,"source":stack}],"destination":original}))?;
    let saved = project::open(&original.join("pack.vcloth"))?;
    let managed = Path::new(&saved.makeup[&slot]);
    let image = crate::texture::comparison_image(managed, 0)?;
    assert_eq!(image.dimensions(), (16, 8));
    assert_eq!(image.get_pixel(15, 0)[3], 255);
    fs::write(managed, b"damaged")?;
    let replacement = path("fixed.ytd");
    fs::copy(&template, &replacement)?;
    let dest = path("repaired");
    for assignments in [
        json!([{"slot":slot,"source":png}]),
        json!([{"slot":slot,"source":replacement,"template":template}]),
        json!([{"slot":"mp_fm_faov_unknown.ytd","source":replacement}]),
        json!([{"slot":slot,"source":replacement},{"template":template,"source":stack}]),
    ] {
        assert!(
            edit(json!({"project":original,"destination":dest,"assignments":assignments})).is_err()
        );
        assert!(!dest.exists());
    }
    edit(
        json!({"project":original,"destination":dest,"assignments":[{"slot":slot,"source":replacement}]}),
    )?;
    let repaired = project::open(&dest.join("pack.vcloth"))?;
    assert_eq!(fs::read(&repaired.makeup[&slot])?, fs::read(template)?);
    assert_eq!(fs::read(managed)?, b"damaged");
    Ok(())
}
