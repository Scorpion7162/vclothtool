use super::*;
use crate::{progress, texture};
use std::collections::BTreeSet;

pub(super) fn tools() -> Vec<Value> {
    let path = json!({"type":"string","minLength":1});
    let flag = json!({"type":"boolean"});
    let diagnostics = json!({
        "project":path,
        "check":{"type":"boolean","description":"Run fresh checks on all saved rows. Requires project."},
        "include_crash":{"type":"boolean","description":"Include the local crash report for this build, if present."}
    });
    let mut report = json!({
        "kind":{"type":"string","enum":["diagnostics","crash","validation","resources","verification","server"]},
        "destination":path,
        "projects":{"type":"array","items":path,"minItems":1,"maxItems":64,"uniqueItems":true},
        "source":path,"name":path,"enhanced":flag,"enhanced_folder":path,"split_collections":flag
    });
    report
        .as_object_mut()
        .unwrap()
        .extend(diagnostics.as_object().unwrap().clone());
    vec![
        tool(
            "get_diagnostics",
            "Read redacted runtime and optional saved-project counters without opening a window. No asset names or paths.",
            true,
            diagnostics,
            &[],
        ),
        tool(
            "save_report",
            "Write a new .json file for diagnostics, crash, validation (project, all saved rows) or resources (projects). Use .txt for verification (source) or server (project, source, name). Only diagnostics and crash redact paths.",
            false,
            report,
            &["kind", "destination"],
        ),
        tool(
            "apply_validation_fixes",
            "Preview selected fixes or write a new managed project with destination. Omit items for all non-reserved garments. Pages list changes only. All matches apply together. No output if unchanged.",
            false,
            json!({
                "project":path,"destination":path,
                "items":{"type":"array","items":{"type":"integer","minimum":0},"minItems":1,"uniqueItems":true},
                "repair_overrides":{"type":"boolean","description":"Clear only missing or ambiguous embedded texture settings."},
                "split_overflow":{"type":"boolean","description":"Append drawables for variations beyond Z. Add-ons only."},
                "resize":{"type":"string","enum":["models","dictionaries","both"],"description":"Downsize oversized Legacy YDD or YTD maps using the project warning thresholds."},
                "max_size":{"type":"integer","enum":[512,1024,2048,4096],"description":"Uniform pixel limit instead of per-map thresholds. Requires resize."},
                "offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1,"maximum":500,"default":100}
            }),
            &["project"],
        ),
    ]
}

pub(super) fn call(name: &str, args: &Value) -> Result<Value> {
    let value = match name {
        "get_diagnostics" => diagnostics(args, crate::report_path().as_deref())?,
        "save_report" => save_report(args, crate::report_path().as_deref())?,
        "apply_validation_fixes" => fixes(args)?,
        _ => anyhow::bail!("Unknown diagnostics tool"),
    };
    text_content(&value)
}

fn string<'a>(args: &'a Value, key: &str) -> Result<&'a str> {
    args[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .with_context(|| format!("Expected nonempty {key}"))
}

fn report_project(args: &Value) -> Result<project::Project> {
    let file = project_file(string(args, "project")?)?;
    match project::open(&file) {
        Err(e) if e.is::<project::MissingAsset>() => {
            progress::checkpoint()?;
            let p = project::open_for_report(&file)?;
            for asset in p.asset_paths() {
                progress::checkpoint()?;
                match std::fs::metadata(asset) {
                    Ok(meta) => ensure!(meta.is_file(), "Expected a regular file for {asset}"),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e.into()),
                }
            }
            Ok(p)
        }
        result => result,
    }
}

fn diagnostics(args: &Value, crash: Option<&Path>) -> Result<Value> {
    let project = if args.get("project").is_some() {
        let p = report_project(args)?;
        let mut counts = json!({
            "garments":p.items.len(), "texture_slots":p.items.iter().map(|i| i.textures.len()).sum::<usize>(),
            "tattoos":p.tattoos.len(), "makeup":p.makeup.len(), "addon":p.addon, "linked":p.link_assets,
            "map_limits":p.check_limits().0
        });
        if args["check"] == true {
            let start = std::time::Instant::now();
            let page = audit::page(&p, 0, 1, None)?;
            counts["last_check"] = json!({"valid":page.valid,"blockers":page.errors,"warnings":page.warnings,"elapsed_ms":start.elapsed().as_millis()});
        }
        Some(counts)
    } else {
        ensure!(args["check"] != true, "check requires project");
        None
    };
    let mut report = crate::diagnostics::report(project, None);
    if args["include_crash"] == true {
        report["crash"] = match crash {
            Some(path) if path.try_exists()? => {
                serde_json::to_value(crate::session::checked_crash_report(path)?)?
            }
            _ => Value::Null,
        };
    }
    Ok(report)
}

fn server_report(p: &project::Project, args: &Value) -> Result<audit::ServerReport> {
    let source = Path::new(string(args, "source")?);
    crate::grzy::local(source)?;
    let folder = args
        .get("enhanced_folder")
        .map(|_| string(args, "enhanced_folder").map(Path::new))
        .transpose()?;
    if let Some(folder) = folder {
        crate::grzy::local(folder)?;
    }
    audit::server(
        source,
        p,
        args["enhanced"].as_bool().unwrap_or(folder.is_some()),
        string(args, "name")?,
        folder,
        args["split_collections"] == true,
    )
}

fn page_bounds(args: &Value, total: usize, result: &mut Value) -> Result<(usize, usize)> {
    let (offset, limit) = page_args(args, 100, 500)?;
    let start = offset.min(total as u64) as usize;
    let end = (start + limit as usize).min(total);
    result["offset"] = json!(offset);
    result["total"] = json!(total);
    result["next_offset"] = json!((end < total).then_some(end));
    Ok((start, end))
}

pub(super) fn check_server(p: &project::Project, args: &Value) -> Result<Value> {
    let mut report = server_report(p, args)?;
    if args.get("offset").is_none() && args.get("limit").is_none() {
        return text_content(&report);
    }
    let conflicts = std::mem::take(&mut report.conflicts);
    if let Some(summary) = report.report.find('\n') {
        report.report.truncate(summary);
    }
    let mut result = serde_json::to_value(report)?;
    let (start, end) = page_bounds(args, conflicts.len(), &mut result)?;
    result["conflicts"] = json!(&conflicts[start..end]);
    text_content(&result)
}

pub(super) fn verification_result(report: crate::verify::Report, args: &Value) -> Result<Value> {
    let mut result = json!({"collections":report.collections,"assets":report.assets,"valid":report.errors.is_empty()});
    let (mut errors, mut warnings) = (report.errors.as_slice(), report.warnings.as_slice());
    if ["severity", "offset", "limit"]
        .iter()
        .any(|key| args.get(key).is_some())
    {
        result["error_count"] = json!(errors.len());
        result["warning_count"] = json!(warnings.len());
        match args["severity"].as_str() {
            Some("error") => warnings = &[],
            Some("warning") => errors = &[],
            _ => {}
        }
        let (start, end) = page_bounds(args, errors.len() + warnings.len(), &mut result)?;
        warnings = &warnings[start.saturating_sub(errors.len())..end.saturating_sub(errors.len())];
        errors = &errors[start.min(errors.len())..end.min(errors.len())];
    }
    result["errors"] = json!(errors);
    result["warnings"] = json!(warnings);
    text_content(&result)
}

pub(super) fn load_projects(
    paths: Vec<String>,
) -> Result<Vec<(std::path::PathBuf, project::Project)>> {
    ensure!((1..=64).contains(&paths.len()), "Choose 1 to 64 projects");
    let mut seen = BTreeSet::new();
    paths
        .into_iter()
        .map(|name| {
            progress::checkpoint()?;
            ensure!(!name.trim().is_empty(), "Missing project");
            let file = project_file(&name)?;
            crate::grzy::local(&file)?;
            ensure!(
                seen.insert(file.canonicalize()?),
                "Choose each project only once"
            );
            let project = project::open_for_report(&file)?;
            Ok((file, project))
        })
        .collect()
}

fn save_report(args: &Value, crash: Option<&Path>) -> Result<Value> {
    let kind = string(args, "kind")?;
    let allowed: &[&str] = match kind {
        "diagnostics" => &["project", "check", "include_crash"],
        "crash" => &[],
        "validation" => &["project"],
        "resources" => &["projects"],
        "verification" => &["source"],
        "server" => &[
            "source",
            "project",
            "name",
            "enhanced",
            "enhanced_folder",
            "split_collections",
        ],
        _ => anyhow::bail!("Unknown report kind"),
    };
    for key in args
        .as_object()
        .context("Expected report arguments")?
        .keys()
    {
        ensure!(
            matches!(key.as_str(), "kind" | "destination") || allowed.contains(&key.as_str()),
            "{key} does not apply to {kind}"
        );
    }
    let dest = Path::new(string(args, "destination")?);
    let ext = if matches!(kind, "verification" | "server") {
        "txt"
    } else {
        "json"
    };
    ensure!(
        dest.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(ext)),
        "Choose a .{ext} filename"
    );
    let mut result = json!({"kind":kind,"destination":dest});
    create_file(dest, |path| {
        match kind {
            "diagnostics" => crate::diagnostics::write_report(path, &diagnostics(args, crash)?)?,
            "crash" => {
                crate::session::export_report(crash.context("No crash report available")?, path)?
            }
            "validation" => {
                let p = report_project(args)?;
                let (findings, _) = audit::check_project(&p)?;
                let errors = findings.iter().filter(|f| f.fatal).count();
                result["valid"] = json!(audit::valid(&p, errors as u64));
                result["errors"] = json!(errors);
                result["warnings"] = json!(findings.len() - errors);
                audit::write_report(path, &findings, &[])?;
            }
            "resources" => {
                let loaded = load_projects(serde::Deserialize::deserialize(&args["projects"])?)?;
                let projects: Vec<_> = loaded
                    .iter()
                    .map(|(path, project)| crate::resource_report::ProjectInput { path, project })
                    .collect();
                result["summary"] = json!(crate::resource_report::write(path, &projects)?);
            }
            "verification" => {
                use std::fmt::Write;
                let source = string(args, "source")?;
                let report = crate::verify::verify_pack(Path::new(source))?;
                let mut text = format!(
                    "{source}\n{} collections · {} assets · {} errors · {} warnings\n",
                    report.collections,
                    report.assets,
                    report.errors.len(),
                    report.warnings.len()
                );
                for error in &report.errors {
                    writeln!(text, "Error: {error}")?;
                }
                for warning in &report.warnings {
                    writeln!(text, "Warning: {warning}")?;
                }
                result["errors"] = json!(report.errors.len());
                result["warnings"] = json!(report.warnings.len());
                result["valid"] = json!(report.errors.is_empty());
                audit::write_text_report(path, &text)?;
            }
            "server" => {
                pack::validate_name(string(args, "name")?)?;
                let scratch = tempfile::tempdir()?;
                let (p, _) = project::open_fivem_build(
                    &project_file(string(args, "project")?)?,
                    scratch.path(),
                )?;
                let report = server_report(&p, args)?;
                audit::write_text_report(path, &report.report)?;
            }
            _ => unreachable!(),
        }
        Ok(())
    })?;
    Ok(result)
}

fn fixes(args: &Value) -> Result<Value> {
    use texture::{ResizeLimits, ResizeScope};
    let repair = args["repair_overrides"] == true;
    let split = args["split_overflow"] == true;
    let scope = match args.get("resize").map(Value::as_str) {
        None => None,
        Some(Some("models")) => Some(ResizeScope::Models),
        Some(Some("dictionaries")) => Some(ResizeScope::Dictionaries),
        Some(Some("both")) => Some(ResizeScope::Both),
        _ => anyhow::bail!("Select models, dictionaries or both for resize"),
    };
    ensure!(
        repair || split || scope.is_some(),
        "Request at least one validation fix"
    );
    let (offset, limit) = page_args(args, 100, 500)?;
    let dest = args
        .get("destination")
        .map(|_| string(args, "destination").map(Path::new))
        .transpose()?;
    let source = project_file(string(args, "project")?)?;
    let mut p = project::open(&source)?;
    ensure!(!split || p.addon, "Splitting requires an add-on project");
    let limits = match args.get("max_size") {
        Some(value) => {
            ensure!(scope.is_some(), "max_size requires resize");
            let limit: u32 = serde::Deserialize::deserialize(value)?;
            ensure!(
                matches!(limit, 512 | 1024 | 2048 | 4096),
                "Unsupported maximum texture size"
            );
            ResizeLimits::Uniform(limit)
        }
        None => ResizeLimits::Maps(p.check_limits().0),
    };
    let selected: BTreeSet<usize> = if let Some(items) = args.get("items") {
        let indices: Vec<usize> = serde::Deserialize::deserialize(items)?;
        let rows: BTreeSet<_> = indices.iter().copied().collect();
        ensure!(rows.len() == indices.len(), "Repeated garment index");
        for &idx in &rows {
            let item = p
                .items
                .get(idx)
                .with_context(|| format!("Unknown garment {idx}"))?;
            ensure!(!item.reserved_drawable, "Garment {idx} is reserved");
        }
        rows
    } else {
        (0..p.items.len())
            .filter(|&idx| !p.items[idx].reserved_drawable)
            .collect()
    };
    ensure!(
        !selected.is_empty(),
        "Select at least one non-reserved garment"
    );
    let mut changes = Vec::new();
    let mut total = 0u64;
    let mut record = |change: &dyn Fn() -> Value| {
        if total >= offset && changes.len() < limit as usize {
            changes.push(change());
        }
        total += 1;
    };
    let mut check = crate::override_check::OverrideCheck::default();
    let mut repaired = 0;
    for &idx in &selected {
        progress::checkpoint()?;
        let item = &mut p.items[idx];
        if repair {
            for setting in check.stale(item)? {
                record(
                    &|| json!({"item":idx,"action":"repair_overrides","detail":setting.message()}),
                );
                setting.clear(item);
                repaired += 1;
            }
        }
        if split && item.textures.len() > 26 {
            record(
                &|| json!({"item":idx,"action":"split_overflow","variations":item.textures.len()}),
            );
        }
    }
    let plan = if let Some(scope) = scope {
        texture::resize_plan(&p.items, &selected, limits, scope)?
    } else {
        texture::ResizePlan::default()
    };
    for row in &plan.rows {
        record(&|| json!({"action":"resize","detail":row}));
    }
    // Keep resized files private until the revision and all look bindings are ready.
    let scratch = if !plan.inputs.is_empty() {
        let protected = crate::pack_optimise::optimisation_preflight(Some(&source), &p.items)?;
        if let Some(dest) = dest {
            let dir = tempfile::tempdir()?;
            let copies = progress::private_stage(dest, || {
                texture::apply_resize_plan(&plan.inputs, &dir.path().join("assets"), limits)
            })?;
            let changed = selected.iter().copied().filter(|&index| {
                project::item_asset_paths(&p.items[index]).any(|path| copies.contains_key(path))
            });
            let updates =
                crate::Studio::prepare_optimised_rows(&p.items, changed, &protected, |item| {
                    texture::assign_resources(item, &copies);
                    Ok(())
                })?;
            for (index, item) in updates {
                p.items[index] = item;
            }
            Some(dir)
        } else {
            None
        }
    } else {
        None
    };
    let added = if split {
        crate::bulk::split_overflow(&mut p.items, &selected)?
    } else {
        0
    };
    let end = offset.saturating_add(changes.len() as u64);
    let mut result = json!({
        "selected":selected.len(),"repaired_overrides":repaired,"added_drawables":added,
        "resized_files":plan.inputs.len(),"resized_maps":plan.rows.len(),"applied":false,
        "total":total,"offset":offset,"next_offset":(end<total).then_some(end),"changes":changes
    });
    if let Some(dest) = dest.filter(|_| total > 0) {
        create_directory(dest, |stage| project::stage_revision(stage, p, &source))?;
        result["project"] = json!(dest.join("pack.vcloth"));
        result["applied"] = json!(true);
    }
    drop(scratch);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn run(name: &str, args: Value) -> Result<Value> {
        let response = crate::mcp::call(&json!({"name":name,"arguments":args}))?;
        Ok(serde_json::from_str(response["text"].as_str().unwrap())?)
    }

    #[test]
    fn diagnostics_and_offline_reports() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let file = root.join("private.vcloth");
        project::save(&file, &project::Project::default())?;
        let report = run("get_diagnostics", json!({"project":file,"check":true}))?;
        assert_eq!(report["project"]["last_check"]["valid"], false);
        assert!(!report.to_string().contains("private"));
        assert!(run("get_diagnostics", json!({"check":true})).is_err());
        assert!(run("get_diagnostics", json!({"project":file,"check":"yes"})).is_err());
        let source = root.join("resource");
        fs::create_dir_all(source.join("stream"))?;
        fs::write(
            source.join("fxmanifest.lua"),
            "fx_version 'cerulean'\ngame 'gta5'\n",
        )?;
        for folder in ["a", "b", "c"] {
            fs::create_dir(source.join(folder))?;
            fs::write(source.join(folder).join("duplicate.ydd"), b"test")?;
        }
        let full = run("verify_resource", json!({"source":source}))?;
        assert!(full.get("total").is_none());
        let warnings = run(
            "verify_resource",
            json!({"source":source,"severity":"warning"}),
        )?;
        assert_eq!(warnings["valid"], false);
        assert_eq!(
            warnings["error_count"],
            full["errors"].as_array().unwrap().len()
        );
        assert_eq!(warnings["errors"], json!([]));
        assert!(
            run(
                "verify_resource",
                json!({"source":source,"severity":"info"})
            )
            .is_err()
        );
        let server = run(
            "check_server",
            json!({"project":file,"source":source,"name":"test"}),
        )?;
        let compact = run(
            "check_server",
            json!({"project":file,"source":source,"name":"test","limit":1}),
        )?;
        assert_eq!(compact["total"], 2);
        assert_eq!(compact["next_offset"], 1);
        assert_eq!(compact["conflicts"], json!([server["conflicts"][0]]));
        assert!(!compact["report"].as_str().unwrap().contains('\n'));
        let last = run(
            "check_server",
            json!({"project":file,"source":source,"name":"test","offset":1}),
        )?;
        assert_eq!(last["conflicts"], json!([server["conflicts"][1]]));
        assert!(last["next_offset"].is_null());
        let inventory = run(
            "resource_report",
            json!({"resources":[{"project":file,"name":"test"}]}),
        )?;
        assert_eq!(inventory["projects"].as_array().unwrap().len(), 1);
        assert!(
            run(
                "resource_report",
                json!({"resources":[{"project":file},{"project":root}]})
            )
            .is_err()
        );
        assert!(
            run(
                "check_server",
                json!({"project":file,"source":source,"name":"test","enhanced":"false"})
            )
            .is_err()
        );
        for (kind, mut args, ext) in [
            ("diagnostics", json!({"project":file}), "json"),
            ("validation", json!({"project":file}), "json"),
            ("resources", json!({"projects":[file]}), "json"),
            ("verification", json!({"source":source}), "txt"),
            (
                "server",
                json!({"source":source,"project":file,"name":"test"}),
                "txt",
            ),
        ] {
            let dest = root.join(format!("{kind}.{ext}"));
            args["destination"] = json!(dest);
            args["kind"] = json!(kind);
            let saved = run("save_report", args.clone())?;
            assert_eq!(saved["destination"], json!(dest));
            let text = fs::read_to_string(&dest)?;
            assert!(!text.is_empty());
            match kind {
                "diagnostics" => assert!(!text.contains("private")),
                "validation" => {
                    assert_eq!(saved["valid"], false);
                    assert_eq!(serde_json::from_str::<Value>(&text)?["findings"], json!([]))
                }
                "verification" => assert!(text.contains("no clothing assets")),
                "server" => assert_eq!(server["report"], text),
                _ => {}
            }
            assert!(run("save_report", args).is_err());
            assert_eq!(fs::read_to_string(&dest)?, text);
        }
        for args in [
            json!({"kind":"diagnostics","destination":root.join("wrong.txt")}),
            json!({"kind":"validation","destination":root.join("absent.json")}),
            json!({"kind":"resources","projects":[file,root],"destination":root.join("duplicate.json")}),
            json!({"kind":"server","project":file,"name":"abc","source":source,"check":true,"destination":root.join("wrong.txt")}),
        ] {
            assert!(run("save_report", args).is_err());
        }
        Ok(())
    }

    #[test]
    fn missing_files_are_reported_without_relaxing_writes_or_path_checks() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("incomplete.vcloth");
        let report = tmp.path().join("validation.json");
        let manifest = |model: &str| {
            fs::write(
                &file,
                serde_json::to_vec(&project::Project {
                    items: vec![pack::Item {
                        model: model.into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                })
                .unwrap(),
            )
        };
        manifest("missing.ydd")?;
        let counters = run("get_diagnostics", json!({"project":file,"check":true}))?;
        assert_eq!(counters["project"]["last_check"]["valid"], false);
        assert!(!counters.to_string().contains("missing.ydd"));
        let saved = run(
            "save_report",
            json!({"kind":"validation","project":file,"destination":report}),
        )?;
        assert_eq!(saved["valid"], false);
        assert!(saved["errors"].as_u64().unwrap() > 0);
        assert!(fs::read_to_string(report)?.contains("missing.ydd"));
        assert!(
            run(
                "apply_validation_fixes",
                json!({"project":file,"repair_overrides":true})
            )
            .is_err()
        );
        manifest("../outside.ydd")?;
        assert!(run("get_diagnostics", json!({"project":file})).is_err());
        Ok(())
    }

    #[test]
    fn verification_page_spans_severities() -> Result<()> {
        for (offset, errors, warnings) in [
            (1, json!(["b"]), json!(["c"])),
            (2, json!([]), json!(["c", "d"])),
            (u64::MAX, json!([]), json!([])),
        ] {
            let report = crate::verify::Report {
                errors: vec!["a".into(), "b".into()],
                warnings: vec!["c".into(), "d".into()],
                ..Default::default()
            };
            let content = verification_result(report, &json!({"offset":offset,"limit":2}))?;
            let page: Value = serde_json::from_str(content["text"].as_str().unwrap())?;
            assert_eq!(page["errors"], errors);
            assert_eq!(page["warnings"], warnings);
            assert_eq!(page["total"], 4);
            assert_eq!(page["next_offset"], json!((offset == 1).then_some(3)));
        }
        Ok(())
    }

    #[test]
    fn crash_report_validates_build_and_rejects_private_fields() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let crash = tmp.path().join("crash.json");
        let args = json!({"include_crash":true});
        assert!(diagnostics(&args, Some(&crash))?["crash"].is_null());
        let mut expected = json!({"line":17,"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"architecture":std::env::consts::ARCH});
        fs::write(&crash, serde_json::to_vec(&expected)?)?;
        assert_eq!(diagnostics(&args, Some(&crash))?["crash"], expected);
        let output = tmp.path().join("export.json");
        save_report(&json!({"kind":"crash","destination":output}), Some(&crash))?;
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(output)?)?,
            expected
        );
        expected["path"] = json!("private");
        fs::write(&crash, serde_json::to_vec(&expected)?)?;
        assert!(diagnostics(&args, Some(&crash)).is_err());
        Ok(())
    }

    #[test]
    fn fixes_page_preview_then_publish_once_and_preserve_original_look() -> Result<()> {
        use crate::outfit;
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let model = root.join("top.ydd");
        let mut rig = zip::ZipArchive::new(std::io::Cursor::new(crate::FREEMODE_ZIP))?;
        std::io::copy(
            &mut rig.by_name("mp_m_freemode_01/jbib_000_u.ydd")?,
            &mut fs::File::create(&model)?,
        )?;
        let image = root.join("colour.png");
        image::RgbaImage::from_pixel(1024, 16, image::Rgba([60, 80, 100, 255])).save(&image)?;
        let texture = root.join("colour.ytd");
        texture::write_clothing_ytd(&image, "colour", &texture)?;
        let mut item = pack::Item {
            model: model.display().to_string(),
            textures: vec![texture.display().to_string()],
            gender: "male".into(),
            slot: "jbib".into(),
            suffix: "u".into(),
            ..Default::default()
        };
        item.build_embedded_limits.insert("missing".into(), 512);
        let mut other = item.clone();
        other.slot = "lowr".into();
        other.textures.resize(27, texture.display().to_string());
        let file = root.join("source.vcloth");
        project::save(
            &file,
            &project::Project {
                addon: true,
                items: vec![item, other],
                map_limits: [Some(512); 3],
                ..Default::default()
            },
        )?;
        let original = project::open(&file)?;
        outfit::library::directory(&file)?;
        let look = outfit::library::path(&file, "Test")?;
        outfit::save_new(
            &look,
            &original.items,
            &outfit::Scene {
                camera: [0., 0., 1.],
                ..Default::default()
            },
        )?;
        let mut args = json!({"project":file,"repair_overrides":true,"resize":"dictionaries","items":[0],"limit":1});
        let tool = "apply_validation_fixes";
        let preview = run(tool, args.clone())?;
        assert_eq!(preview["next_offset"], 1);
        assert_eq!(preview["applied"], false);
        assert_eq!(preview["resized_files"], 1);
        assert_eq!(preview["repaired_overrides"], 1);
        let target = root.join("revised");
        args["destination"] = json!(target);
        args["offset"] = json!(1);
        let saved = run(tool, args.clone())?;
        assert!(saved["next_offset"].is_null());
        assert_eq!(saved["changes"][0]["action"], "resize");
        assert!(run(tool, args).is_err());
        let revised = target.join("pack.vcloth");
        let p = project::open(&revised)?;
        assert!(p.items[0].build_embedded_limits.is_empty());
        assert!(!p.items[1].build_embedded_limits.is_empty());
        assert_eq!(fs::read(&p.items[1].textures[0])?, fs::read(texture)?);
        assert_eq!(project::open(&file)?.items, original.items);
        assert_eq!(
            outfit::load(&outfit::library::path(&revised, "Test")?, &p.items)?
                .scene
                .index,
            0
        );
        let noop = root.join("unchanged");
        assert_eq!(
            run(
                tool,
                json!({"project":revised,"items":[0],"resize":"dictionaries","max_size":512,"destination":noop})
            )?["total"],
            0
        );
        assert!(!noop.exists());
        let split = root.join("split");
        assert_eq!(
            run(
                tool,
                json!({"project":revised,"split_overflow":true,"destination":split})
            )?["added_drawables"],
            1
        );
        let p = project::open(&split.join("pack.vcloth"))?;
        assert_eq!(
            (p.items[1].textures.len(), p.items[2].textures.len()),
            (26, 1)
        );
        for mut invalid in [
            json!({}),
            json!({"items":[1,1],"split_overflow":true}),
            json!({"items":[99],"split_overflow":true}),
            json!({"split_overflow":true,"max_size":1024}),
            json!({"resize":"both","max_size":0}),
            json!({"resize":"models","limit":0}),
        ] {
            invalid["project"] = json!(file);
            invalid["destination"] = json!(noop);
            assert!(run(tool, invalid).is_err());
        }
        let token = progress::Cancellation::default();
        token.cancel();
        assert!(
            progress::with_cancellation(Some(token), || fixes(
                &json!({"project":file,"split_overflow":true,"destination":noop})
            ))
            .is_err()
        );
        assert!(!noop.exists());
        Ok(())
    }
}
