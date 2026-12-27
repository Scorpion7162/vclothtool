use crate::{audit, package, project};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::path::Path;

pub(super) fn call(name: &str, args: &Value) -> Result<Value> {
    let string = |key: &str| {
        args[key]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .with_context(|| format!("Expected nonempty {key}"))
    };
    let destination = Path::new(string("destination")?);
    ensure!(
        destination
            .symlink_metadata()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
        "Choose an unused destination"
    );
    if name == "import_project_zip" {
        let gender = if args.get("gender").is_some() {
            string("gender")?
        } else {
            "male"
        };
        ensure!(matches!(gender, "male" | "female"), "Choose male or female");
        let (path, warnings) =
            package::import_archive_as(Path::new(string("source")?), destination, gender)?;
        let p = project::open(&path)?;
        let mut response = serde_json::to_value(audit::page(&p, 0, 500, None)?)?;
        response["project"] = json!(path);
        let enhanced = destination.join("Enhanced");
        if enhanced.is_dir() {
            response["enhanced_folder"] = json!(enhanced);
        }
        response["import_warnings"] = json!(warnings);
        response["count"] = json!(p.items.len() + p.tattoos.len() + p.makeup.len());
        return Ok(response);
    }
    let source = super::project_file(string("project")?)?;
    let build_scratch = (name == "export_resource_zip" && args.get("items").is_none())
        .then(tempfile::tempdir)
        .transpose()?;
    let (mut p, selected) = if let Some(scratch) = &build_scratch {
        project::open_fivem_build(&source, scratch.path())?
    } else {
        super::selected_project(project::open(&source)?, args)?
    };
    let count = p.items.len() + p.tattoos.len() + p.makeup.len();
    let mut report = audit::page(&p, 0, 500, None)?;
    if let Some(indices) = &selected {
        for finding in &mut report.findings {
            finding.remap(indices);
        }
    }
    // Desktop ZIP writers support replacing files. Publish the MCP result
    // only if the requested name is still free after compression.
    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let stage = tempfile::NamedTempFile::new_in(parent)?.into_temp_path();
    let mut enhanced_count = 0;
    match name {
        "export_project_zip" => {
            let enhanced = project::MergeAssets::for_archive(&mut p, &source)?;
            enhanced_count = enhanced.files().len();
            package::write_snapshot(
                &stage,
                p,
                &enhanced,
                selected.is_none().then_some(source.as_path()),
            )?;
        }
        "export_resource_zip" => {
            super::apply_resource_cap(&mut p, args)?;
            let split_collections = args
                .get("split_collections")
                .map_or(Some(false), Value::as_bool)
                .context("Expected boolean split_collections")?;
            ensure!(
                report.valid,
                "Build blocked. Run check_project for findings or add items to the project."
            );
            package::export_resource_zip_with_layout(
                &stage,
                string("name")?,
                &p,
                false,
                super::enhanced_folder(args)?,
                split_collections,
            )?;
        }
        _ => anyhow::bail!("Unknown archive command"),
    }
    stage.persist_noclobber(destination)?;
    let mut response = serde_json::to_value(report)?;
    if let Some(indices) = selected {
        response["included_items"] = json!(indices);
    }
    if name == "export_project_zip" {
        response["enhanced_assets"] = json!(enhanced_count);
    }
    response["archive"] = json!(destination);
    response["count"] = json!(count);
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn archive_round_trip_and_no_clobber() -> Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source.vcloth");
        let archive = root.path().join("copy.zip");
        let folder = root.path().join("copy");
        let model = root.path().join("jbib_000_u.ydd");
        fs::write(&model, b"work in progress")?;
        let p = project::Project {
            items: vec![crate::pack::Item {
                model: model.to_string_lossy().into_owned(),
                gender: "male".into(),
                slot: "jbib".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        project::save(&source, &p)?;
        let args = json!({"project":root.path(),"destination":archive});
        let out = call("export_project_zip", &args)?;
        assert_eq!(out["count"], 1);
        assert_eq!(out["archive"], json!(archive));
        let saved = fs::read(&archive)?;
        assert!(call("export_project_zip", &args).is_err());
        assert_eq!(fs::read(&archive)?, saved);
        let import = json!({"source":archive,"destination":folder});
        let result = call("import_project_zip", &import)?;
        assert_eq!(result["count"], 1);
        assert_eq!(result["import_warnings"], json!([]));
        assert!(call("import_project_zip", &import).is_err());
        let copy = project::open(Path::new(result["project"].as_str().unwrap()))?;
        assert!(Path::new(&copy.items[0].model).starts_with(&folder));
        assert_eq!(fs::read(&copy.items[0].model)?, b"work in progress");
        Ok(())
    }
    #[test]
    fn resource_zip_import_keeps_assets_after_archive_removal() -> Result<()> {
        let root = tempfile::tempdir()?;
        let archive = root.path().join("wardrobe.zip");
        let folder = root.path().join("editable");
        let model = root.path().join("shirt.ydd");
        let texture = root.path().join("shirt.ytd");
        fs::write(&model, b"test model")?;
        fs::write(&texture, b"test texture")?;
        let project = project::Project {
            addon: true,
            items: vec![crate::pack::Item {
                model: model.to_string_lossy().into_owned(),
                textures: vec![texture.to_string_lossy().into_owned()],
                gender: "female".into(),
                slot: "jbib".into(),
                suffix: "u".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        package::export_resource(&archive, "wardrobe", &project, false)?;
        fs::remove_file(model)?;
        fs::remove_file(texture)?;
        let args = json!({"source":archive,"destination":folder});
        let result = call("import_project_zip", &args)?;
        assert_eq!(result["count"], 1);
        assert!(result["import_warnings"].is_array());
        assert_eq!(result["valid"], false); // Synthetic assets lack RSC7 headers.
        assert!(call("import_project_zip", &args).is_err());
        fs::remove_file(archive)?;
        let copy = project::open(Path::new(result["project"].as_str().unwrap()))?;
        assert!(copy.addon);
        let item = &copy.items[0];
        assert_eq!(item.gender, "female");
        assert_eq!(item.slot, "jbib");
        assert!(Path::new(&item.model).starts_with(&folder));
        assert_eq!(fs::read(&item.model)?, b"test model");
        assert_eq!(fs::read(&item.textures[0])?, b"test texture");
        Ok(())
    }
    #[test]
    fn split_resource_zip_round_trips_collections() -> Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().join("wardrobe.vcloth");
        let archive = root.path().join("wardrobe.zip");
        let model = root.path().join("shirt.ydd");
        let texture = root.path().join("shirt.ytd");
        fs::write(&model, b"RSC7abcdefghijklm")?;
        fs::write(&texture, b"RSC7abcdefghijklm")?;
        let project = project::Project {
            addon: true,
            items: ["casual", "formal"]
                .into_iter()
                .map(|collection| crate::pack::Item {
                    model: model.to_string_lossy().into_owned(),
                    textures: vec![texture.to_string_lossy().into_owned()],
                    gender: "female".into(),
                    slot: "jbib".into(),
                    suffix: "u".into(),
                    collection: collection.into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        project::save(&source, &project)?;
        let mut args = json!({
            "project":source,"destination":archive,"name":"wardrobe","split_collections":true,
            "resource_size_cap_bytes": 100000
        });
        let error = call("export_resource_zip", &args).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("cannot be combined with split_collections")
        );
        assert!(!archive.exists());
        args.as_object_mut()
            .unwrap()
            .remove("resource_size_cap_bytes");
        assert_eq!(call("export_resource_zip", &args)?["count"], 2);
        {
            let mut zip = zip::ZipArchive::new(fs::File::open(&archive)?)?;
            for collection in ["casual", "formal"] {
                zip.by_name(&format!("{collection}/fxmanifest.lua"))?;
            }
        }
        let result = call(
            "import_project_zip",
            &json!({"source":archive,"destination":root.path().join("editable")}),
        )?;
        let imported = project::open(Path::new(result["project"].as_str().unwrap()))?;
        let mut collections = imported
            .items
            .iter()
            .map(|item| {
                if item.collection.is_empty() {
                    imported.female_collection_name.as_str()
                } else {
                    item.collection.as_str()
                }
            })
            .collect::<Vec<_>>();
        collections.sort_unstable();
        assert_eq!(collections, ["casual", "formal"]);
        Ok(())
    }
    #[test]
    fn resource_zip_blocks_empty_project() -> Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().join("empty.vcloth");
        let dest = root.path().join("resource.zip");
        project::save(&source, &project::Project::default())?;
        let err = call(
            "export_resource_zip",
            &json!({"project":source,"destination":dest,"name":"sample"}),
        )
        .unwrap_err();
        assert!(err.to_string().contains("Build blocked"));
        assert!(!dest.exists());
        Ok(())
    }
}
