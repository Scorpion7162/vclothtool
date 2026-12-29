use super::*;
use crate::{progress, publish};
use std::collections::BTreeSet;

pub(super) fn tools() -> Vec<Value> {
    let path = json!({"type":"string","minLength":1});
    let name = json!({"type":"string","minLength":1,"maxLength":48,"pattern":"^[A-Za-z0-9_-]+$"});
    let items = json!({"type":"array","items":{"type":"integer","minimum":0},"minItems":1,"uniqueItems":true});
    let mut manage = tool(
        "manage_build",
        "Manage a full FiveM build. Create needs output and name. For copy, update, rollback or redo pass target and expected_digest from list_build_profiles. Copy also needs output. Update and history steps replace the checked target.",
        false,
        json!({
            "project":path,
            "action":{"type":"string","enum":["create","copy","update","rollback","redo"]},
            "target":{"type":"string","minLength":1,"description":"Exact saved profile target."},
            "expected_digest":{"type":"string","pattern":"^[0-9a-f]{64}$"},
            "output":{"type":"string","minLength":1,"description":"Parent folder for a new resource. For copy this folder must already exist."},
            "name":name,
            "inspector":{"type":"boolean","description":"Create only. Defaults to false."},
            "enhanced_folder":path,
            "source_project":{"type":"string","minLength":1,"description":"Build this revision for copy or update. The profile stays with project."}
        }),
        &["project", "action"],
    );
    manage["annotations"]["destructiveHint"] = json!(true);
    manage["inputSchema"]["oneOf"] = json!([
        {"properties":{"action":{"const":"create"},"name":{},"output":{}},"required":["name","output"]},
        {"properties":{"action":{"const":"copy"},"target":{},"expected_digest":{},"output":{}},"required":["target","expected_digest","output"]},
        {"properties":{"action":{"enum":["update","rollback","redo"]},"target":{},"expected_digest":{}},"required":["target","expected_digest"]}
    ]);
    vec![
        tool(
            "list_build_profiles",
            "List up to five recent managed FiveM targets with recorded digests and available history steps. Does not scan output files.",
            true,
            json!({"project":path}),
            &["project"],
        ),
        manage,
        tool(
            "inspect_export_ids",
            "Page planned FiveM collection, drawable and texture IDs per variation. Filter by zero-based items without renumbering. Applies saved build rules. Skips missing replacement letters.",
            true,
            json!({"project":path,"name":name,"items":items,"offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1,"maximum":500,"default":100}}),
            &["project", "name"],
        ),
        tool(
            "export_oiv",
            "Audit and write a new OpenIV .oiv package for single-player base-game clothing replacements. Optional zero-based garment selection includes linked rows.",
            false,
            json!({"project":path,"destination":path,"items":items}),
            &["project", "destination"],
        ),
        tool(
            "inspect_custom_assets",
            "Validate prepared Legacy peds, decorations or freemode face overlays. Page checked entries or planned file copies. Checks skeletons, dictionaries and named references.",
            true,
            json!({"source":path,"view":{"type":"string","enum":["entries","files"],"default":"entries"},"offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1,"maximum":500,"default":100}}),
            &["source"],
        ),
        tool(
            "build_custom_assets",
            "Package prepared Legacy ped, decoration or freemode face overlay files into a new FiveM resource folder. Rechecks staged files before publishing.",
            false,
            json!({"source":path,"destination":path}),
            &["source", "destination"],
        ),
    ]
}

fn string<'a>(args: &'a Value, key: &str) -> Result<&'a str> {
    args[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .with_context(|| format!("Expected nonempty {key}"))
}

// Some desktop exporters publish to an absent destination and cannot write into an existing stage.
pub(super) fn publish_resource<T>(
    dest: &Path,
    write: impl FnOnce(&Path) -> Result<T>,
) -> Result<T> {
    let dest = std::path::absolute(dest)?;
    ensure!(
        !dest.try_exists()? && !dest.is_symlink(),
        "Choose an unused destination"
    );
    let stage = tempfile::tempdir_in(dest.parent().context("Missing destination parent")?)?;
    let resource = stage.path().join("resource");
    let result = write(&resource)?;
    progress::begin_commit()?;
    project::publish_directory(&resource, &dest)?;
    Ok(result)
}

fn profile_info(profile: &publish::Profile) -> Value {
    json!({
        "target":profile.target,"digest":profile.digest,"addon":profile.addon,
        "inspector":profile.inspector,"enhanced_folder":profile.enhanced,
        "can_rollback":profile.can_rollback(),"can_redo":profile.can_redo()
    })
}

fn manage_build(file: &Path, args: &Value) -> Result<Value> {
    let action = string(args, "action")?;
    let profiles = publish::recent(file)?;
    let previous = if action == "create" {
        ensure!(
            args.get("target").is_none() && args.get("expected_digest").is_none(),
            "Create needs a new output and name, without a profile target or digest"
        );
        None
    } else {
        ensure!(
            matches!(action, "copy" | "update" | "rollback" | "redo"),
            "Unknown build action"
        );
        ensure!(
            ["name", "inspector", "enhanced_folder"]
                .iter()
                .all(|&k| args.get(k).is_none()),
            "Only create accepts name, inspector or enhanced_folder"
        );
        let target = Path::new(string(args, "target")?);
        let digest = string(args, "expected_digest")?;
        let old = profiles
            .into_iter()
            .find(|p| p.target == target)
            .context("Unknown managed target. Run list_build_profiles.")?;
        ensure!(
            old.digest == digest,
            "Stale build profile. Run list_build_profiles."
        );
        Some(old)
    };
    ensure!(
        matches!(action, "copy" | "update") || args.get("source_project").is_none(),
        "Only copy and update accept source_project"
    );
    let output = if matches!(action, "create" | "copy") {
        let dir = Path::new(string(args, "output")?);
        crate::grzy::local(dir)?;
        ensure!(
            action != "copy" || dir.is_dir(),
            "Choose an existing parent folder for the copy"
        );
        Some(std::path::absolute(dir)?)
    } else {
        ensure!(
            args.get("output").is_none(),
            "Only create and copy accept output"
        );
        None
    };
    let mut report = json!({"action":action});
    let profile = match (action, previous, output) {
        ("rollback", Some(old), None) => old.rollback()?,
        ("redo", Some(old), None) => old.redo()?,
        (action, old, output) => {
            let _snapshot = crate::snapshot::begin();
            let source = match args.get("source_project") {
                Some(_) => project_file(string(args, "source_project")?)?,
                None => file.to_owned(),
            };
            let scratch = tempfile::tempdir()?;
            let (build, _) = project::open_fivem_build(&source, scratch.path())?;
            let audit = audit::page(&build, 0, 1, None)?;
            ensure!(
                audit.valid,
                "Build blocked. Run check_project on the source project."
            );
            report["warning_count"] = json!(audit.warnings);
            match (action, old, output) {
                ("create", None, Some(dir)) => {
                    let inspector = args
                        .get("inspector")
                        .map_or(Some(false), Value::as_bool)
                        .context("Expected boolean inspector")?;
                    let enhanced = enhanced_folder(args)?
                        .map(std::path::absolute)
                        .transpose()?;
                    publish::build(&dir, string(args, "name")?, &build, inspector, enhanced)?
                }
                ("copy", Some(old), Some(dir)) => old.build_copy(&dir, &build)?,
                ("update", Some(old), None) => old.update(&build)?,
                _ => anyhow::bail!("Invalid build action or parameters"),
            }
        }
    };
    report["profile"] = profile_info(&profile);
    // Publishing has already committed. Do not tell clients to retry a completed history step.
    let saved = publish::remember(file, profile);
    report["profile_saved"] = json!(saved.is_ok());
    if let Err(error) = saved {
        report["warning"] = json!(format!(
            "Resource published but profile could not be saved: {error:#}"
        ));
    }
    Ok(report)
}

fn export_ids(file: &Path, args: &Value) -> Result<Value> {
    let name = string(args, "name")?;
    pack::validate_name(name)?;
    let (offset, limit) = page_args(args, 100, 500)?;
    let p = project::open_for_report(file)?;
    let filter: Option<BTreeSet<usize>> = args
        .get("items")
        .map(serde::Deserialize::deserialize)
        .transpose()?;
    if let Some(rows) = &filter {
        ensure!(
            rows.last().is_some_and(|&i| i < p.items.len()),
            "Choose valid garment indices"
        );
    }
    let (build, sources) = p.fivem_build_plan()?;
    let ids = pack::impact::ExportIds::default();
    let mut rows = Vec::new();
    let mut total = 0u64;
    for (row, item) in build.items.iter().enumerate() {
        progress::checkpoint()?;
        let index = sources.as_ref().map_or(row, |s| s[row]);
        if filter.as_ref().is_some_and(|f| !f.contains(&index)) {
            continue;
        }
        ensure!(
            build.addon || item.textures.len() <= 26,
            "More than 26 replacement textures on garment {index}"
        );
        let count = item.textures.len().max(1);
        if build.addon && (total + count as u64 <= offset || rows.len() == limit as usize) {
            total += count as u64;
            continue;
        }
        let base = build.layout().collection(name, &item.gender, 0);
        for variation in 0..count {
            if !build.addon && item.texture_gaps.contains(&variation) {
                continue;
            }
            if total >= offset && rows.len() < limit as usize {
                let (collection, drawable, texture) = ids
                    .lookup(&build.items, row, variation, build.addon, &base)
                    .context("No export ID for variation")?;
                rows.push(json!({"item":index,"variation":variation,"gender":item.gender,"slot":item.slot,
                    "collection":collection,"drawable_id":drawable,"texture_id":texture,
                    "reserved":item.reserved_drawable || item.reserved_textures.contains(&variation)}));
            }
            total += 1;
        }
    }
    let next = offset.saturating_add(rows.len() as u64);
    Ok(
        json!({"addon":build.addon,"total":total,"offset":offset,"next_offset":(next < total).then_some(next),"rows":rows}),
    )
}

pub(super) fn call(name: &str, args: &Value) -> Result<Value> {
    if matches!(name, "inspect_custom_assets" | "build_custom_assets") {
        let source = Path::new(string(args, "source")?);
        crate::grzy::local(source)?;
        if name == "inspect_custom_assets" {
            let (offset, limit) = page_args(args, 100, 500)?;
            let (files, entries) = crate::extras::inspect_plan(source)?;
            let view = args["view"].as_str().unwrap_or("entries");
            let total = if view == "files" {
                files.len()
            } else {
                entries.len()
            };
            let start = offset.min(total as u64) as usize;
            let end = offset.saturating_add(limit).min(total as u64) as usize;
            let rows =
                if view == "files" {
                    let page = files.iter().skip(start).take(end - start);
                    Value::Array(page.map(|(destination, source)| {
                    json!({"source":source,"destination":destination})
                }).collect())
                } else {
                    json!(&entries[start..end])
                };
            let mut report = json!({
                "view":view,"total":total,"file_count":files.len(),"entry_count":entries.len(),
                "offset":offset,"next_offset":(end < total).then_some(end)
            });
            report["rows"] = rows;
            return text_content(&report);
        }
        let destination = Path::new(string(args, "destination")?);
        crate::grzy::local(destination)?;
        let summary = publish_resource(destination, |stage| crate::extras::build(source, stage))?;
        let mut report = json!({"resource":destination});
        if summary.len() <= 4096 {
            report["summary"] = Value::String(summary);
        } else {
            report["summary_omitted"] = json!(true);
        }
        return text_content(&report);
    }
    let file = project_file(string(args, "project")?)?;
    let response = match name {
        "list_build_profiles" => {
            let profiles: Vec<_> = publish::recent(&file)?.iter().map(profile_info).collect();
            json!({"profiles":profiles})
        }
        "manage_build" => manage_build(&file, args)?,
        "inspect_export_ids" => export_ids(&file, args)?,
        "export_oiv" => {
            let destination = Path::new(string(args, "destination")?);
            crate::grzy::local(destination)?;
            ensure!(
                destination
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("oiv")),
                "Choose a new .oiv file"
            );
            let _snapshot = crate::snapshot::begin();
            let (build, indices) = selected_project(project::open(&file)?, args)?;
            ensure!(
                !build.addon
                    && !build.items.is_empty()
                    && build.makeup.is_empty()
                    && build.tattoos.is_empty(),
                "OpenIV needs base-game replacement garments only. Select items to exclude overlays."
            );
            let audit = audit::page(&build, 0, 1, None)?;
            ensure!(audit.valid, "Build blocked. Run check_project.");
            crate::oiv::export(destination, &build.items)?;
            json!({"destination":destination,"count":build.items.len(),"included_items":indices,"warning_count":audit.warnings})
        }
        _ => anyhow::bail!("Unknown export tool"),
    };
    text_content(&response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};

    fn run(name: &str, arguments: Value) -> Result<Value> {
        let result = super::super::call(&json!({"name":name,"arguments":arguments}))?;
        Ok(serde_json::from_str(result["text"].as_str().unwrap())?)
    }

    fn garment(root: &Path) -> Result<pack::Item> {
        let model = root.join("jbib_002_u.ydd");
        fs::write(&model, b"RSC7abcdefghijklm")?;
        Ok(pack::Item {
            model: model.to_string_lossy().into_owned(),
            gender: "female".into(),
            slot: "jbib".into(),
            index: 2,
            suffix: "u".into(),
            ..Default::default()
        })
    }

    #[test]
    fn pages_filtered_ids_after_build_rules_and_texture_overflow() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("ids.vcloth");
        let garment = garment(dir.path())?;
        let texture = dir.path().join("test.ytd");
        fs::write(&texture, b"fixture")?;
        let mut p = project::Project {
            addon: true,
            female_collection_name: "summer".into(),
            items: vec![garment; 3],
            ..Default::default()
        };
        p.items[0].tags.push("draft".into());
        p.set_remove_from_build("draft", true)?;
        p.items[2].textures = vec![texture.to_string_lossy().into_owned(); 27];
        project::save(&file, &p)?;
        let query = |args: Value| run("inspect_export_ids", args);
        let mut args = json!({"project":file,"name":"demo","items":[2],"offset":25,"limit":1});
        let first = query(args.clone())?;
        assert_eq!(first["total"], 27);
        assert_eq!(first["rows"][0]["item"], 2);
        assert_eq!(first["rows"][0]["collection"], "summer");
        assert_eq!(first["rows"][0]["drawable_id"], 1);
        assert_eq!(first["rows"][0]["texture_id"], 25);
        args["offset"] = first["next_offset"].clone();
        let last = query(args.clone())?;
        assert_eq!(last["rows"][0]["texture_id"], 0);
        assert_eq!(last["rows"][0]["drawable_id"], 2);
        assert!(last["next_offset"].is_null());
        args["offset"] = json!(u64::MAX);
        assert_eq!(query(args.clone())?["rows"], json!([]));
        for items in [json!([1, 1]), json!([]), json!([3])] {
            args["items"] = items;
            assert!(query(args.clone()).is_err());
        }
        Ok(())
    }

    #[test]
    fn replacement_ids_and_oiv_are_checked_and_no_clobber() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("replacements.vcloth");
        let destination = dir.path().join("out.oiv");
        let mut p = project::Project {
            addon: false,
            items: vec![garment(dir.path())?],
            ..Default::default()
        };
        project::save(&file, &p)?;
        let args = json!({"project":file,"destination":destination,"items":[0]});
        assert!(
            run(
                "export_oiv",
                json!({"project":file,"destination":destination,"items":[1]})
            )
            .is_err()
        );
        assert!(!destination.exists());
        assert_eq!(
            run("export_oiv", args.clone())?["included_items"],
            json!([0])
        );
        let before = fs::read(&destination)?;
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&before))?;
        assert!(archive.by_name("assembly.xml").is_ok());
        assert!(
            archive
                .by_name("content/mp_f_freemode_01_jbib_002_u.ydd")
                .is_ok()
        );
        assert!(run("export_oiv", args).is_err());
        assert_eq!(fs::read(&destination)?, before);
        let texture = dir.path().join("texture.ytd");
        fs::write(&texture, b"RSC7abcdefghijklm")?;
        p.items[0].textures = vec![texture.to_string_lossy().into_owned(); 2];
        p.items[0].texture_gaps.insert(0);
        p.items[0].reserved_textures.insert(0);
        project::save(&file, &p)?;
        let ids = run("inspect_export_ids", json!({"project":file,"name":"demo"}))?;
        assert_eq!(ids["total"], 1);
        assert_eq!(ids["rows"][0]["drawable_id"], 2);
        assert_eq!(ids["rows"][0]["texture_id"], 1);
        p.addon = true;
        project::save(&file, &p)?;
        let blocked = dir.path().join("blocked.oiv");
        assert!(run("export_oiv", json!({"project":file,"destination":blocked})).is_err());
        assert!(!blocked.exists());
        Ok(())
    }

    #[test]
    fn custom_assets_inspect_build_and_reopen() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("assets");
        fs::create_dir(&source)?;
        let destination = dir.path().join("resource");
        let build = || {
            run(
                "build_custom_assets",
                json!({"source":source,"destination":destination}),
            )
        };
        let inspect = |root: &Path| run("inspect_custom_assets", json!({"source":root}));
        assert!(inspect(&source).is_err());
        assert!(build().is_err());
        assert!(!destination.exists());
        let name = "mp_fm_faov_eyebrowm_006";
        let image = source.join("template.png");
        image::RgbaImage::from_fn(32, 32, |x, _| {
            image::Rgba([42, 32, 0, if x < 16 { 255 } else { 0 }])
        })
        .save(&image)?;
        crate::texture::write_overlay_ytd(&image, name, &source.join(format!("{name}.ytd")))?;
        let summary = inspect(&source)?;
        let files = run(
            "inspect_custom_assets",
            json!({"source":source,"view":"files","limit":1}),
        )?;
        assert_eq!(
            files["rows"][0]["destination"],
            format!("stream/{name}.ytd")
        );
        assert!(files["next_offset"].is_null());
        assert_eq!(
            run("inspect_custom_assets", json!({"source":source,"offset":1}))?["rows"],
            json!([])
        );
        assert!(
            run(
                "inspect_custom_assets",
                json!({"source":source,"view":"unknown"})
            )
            .is_err()
        );
        assert_eq!(build()?["summary"], summary["rows"][0]);
        assert!(destination.join("fxmanifest.lua").is_file());
        assert_eq!(inspect(&destination)?, summary);
        assert!(build().is_err());
        Ok(())
    }

    #[test]
    fn managed_history() -> Result<()> {
        // Isolate desktop profiles without mutating the test runner's process environment.
        const CHILD: &str = "VCLOTH_MCP_BUILD_TEST_ROOT";
        let Some(root) = std::env::var_os(CHILD).map(PathBuf::from) else {
            let dir = tempfile::tempdir()?;
            let output = std::process::Command::new(std::env::current_exe()?)
                .args([
                    "--exact",
                    "mcp::exports::tests::managed_history",
                    "--nocapture",
                ])
                .env(CHILD, dir.path())
                .env("LOCALAPPDATA", dir.path())
                .output()?;
            ensure!(
                output.status.success(),
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(dir.path().join("demo/fxmanifest.lua").is_file());
            return Ok(());
        };
        ensure!(
            crate::session_file().is_some_and(|path| path.starts_with(&root))
                && root.read_dir()?.next().is_none(),
            "Expected a fresh isolated profile directory"
        );
        let file = root.join("original.vcloth");
        let changed = root.join("changed.vcloth");
        let mut p = project::Project {
            addon: true,
            items: vec![garment(&root)?],
            ..Default::default()
        };
        project::save(&file, &p)?;
        p.items[0].slot = "feet".into();
        project::save(&changed, &p)?;
        let list = || run("list_build_profiles", json!({"project":file}));
        assert_eq!(list()?["profiles"], json!([]));
        let create = json!({"action":"create","project":file,"output":root,"name":"demo"});
        let mut invalid = create.clone();
        invalid["target"] = json!(root.join("demo"));
        assert!(run("manage_build", invalid).is_err());
        assert!(!root.join("demo").exists());
        let first = run("manage_build", create.clone())?;
        assert_eq!(first["profile_saved"], true);
        assert_eq!(first["profile"], list()?["profiles"][0]);
        assert!(run("manage_build", create).is_err());
        let action = |op: &str, previous: &Value| json!({"action":op,"project":file,"target":previous["profile"]["target"],"expected_digest":previous["profile"]["digest"]});
        assert!(run("manage_build", action("rollback", &first)).is_err());
        let mut update = action("update", &first);
        let mut invalid = update.clone();
        invalid["expected_digest"] = json!("wrong");
        assert!(run("manage_build", invalid).is_err());
        assert!(run("manage_build", update.clone()).is_err());
        update["source_project"] = json!(changed);
        let next = run("manage_build", update.clone())?;
        assert_eq!(next["profile"]["can_rollback"], true);
        assert_ne!(first["profile"]["digest"], next["profile"]["digest"]);
        assert!(
            run("manage_build", update)
                .unwrap_err()
                .to_string()
                .contains("Stale")
        );
        let back = run("manage_build", action("rollback", &next))?;
        assert_eq!(back["profile"]["can_redo"], true);
        assert_eq!(back["profile"]["digest"], first["profile"]["digest"]);
        let redo = run("manage_build", action("redo", &back))?;
        assert_eq!(redo["profile"], next["profile"]);
        let mut copy = action("copy", &redo);
        let parent = root.join("copy");
        copy["output"] = json!(parent);
        assert!(run("manage_build", copy.clone()).is_err());
        fs::create_dir(&parent)?;
        let other = run("manage_build", copy)?;
        assert_eq!(other["profile"]["can_rollback"], false);
        assert_eq!(list()?["profiles"].as_array().unwrap().len(), 2);
        let external = root.join("demo/external.txt");
        fs::write(&external, b"untouched")?;
        assert!(run("manage_build", action("rollback", &redo)).is_err());
        assert_eq!(fs::read(external)?, b"untouched");
        Ok(())
    }
}
