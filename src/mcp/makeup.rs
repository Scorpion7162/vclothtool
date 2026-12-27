use super::*;

pub(super) fn run(args: &Value) -> Result<Value> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Assignment {
        source: std::path::PathBuf,
        template: std::path::PathBuf,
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
            let files = crate::extras::assign_makeup(&pair.source, &pair.template, &folder)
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
