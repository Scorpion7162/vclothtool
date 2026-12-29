use super::*;
use crate::{LibraryQuery, Studio, import_review, import_scan};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, HashMap},
    path::PathBuf,
};

pub(super) fn tools() -> Vec<Value> {
    let path = json!({"type":"string","minLength":1});
    let paths =
        json!({"type":"array","items":path,"minItems":1,"maxItems":4096,"uniqueItems":true});
    let index = json!({"type":"integer","minimum":0});
    let common = json!({
        "paths":paths,"project":path,
        "gender":{"type":"string","enum":["male","female"],"description":"Fallback for unmarked assets. Defaults to project gender or male."},
        "addon":{"type":"boolean","description":"New projects only. Defaults to true."},
        "expected_revision":{"type":"string","pattern":"^[0-9a-f]{64}$","description":"Require source_revision from scan_assets."}
    });
    let mut scan = common.clone();
    scan["query"] =
        json!({"type":"string","description":"Desktop garment search, or artwork name substring."});
    scan["include_revision"] = json!({"type":"boolean","description":"Hash the project and scanned assets to bind subsequent pages or imports."});
    scan["warnings_only"] =
        json!({"type":"boolean","description":"Page all scanner warnings instead of rows."});
    scan["offset"] = index.clone();
    scan["limit"] = json!({"type":"integer","minimum":1,"maximum":500,"default":50});
    let mut import = common;
    import["destination"] = path.clone();
    import["items"] = json!({"type":"array","minItems":1,"uniqueItems":true,"items":index,"description":"Original zero-based scan indices, including artwork. Omit to import all."});
    import["include_related"] = json!({"type":"boolean","default":false,"description":"Expand selected garments to include their linked switch groups."});
    import["duplicates"] = json!({"type":"string","enum":["keep","skip","merge","error"],"default":"keep","description":"For identical models, skip drops the incoming garment including its textures. Merge combines compatible variations and keeps incompatible garments separate."});
    vec![
        tool(
            "scan_assets",
            "Review loose YDD/YTD/YLD files, folders or clothing ZIP/RPF archives. Optional project checks duplicates. Rows are garments then designs and makeup.",
            true,
            scan,
            &["paths"],
        ),
        tool(
            "import_assets",
            "Import scan_assets inputs into a new managed folder. Supply project to add to a saved project. Select linked garments together. Use import_project for full resource recovery.",
            false,
            import,
            &["paths", "destination"],
        ),
        tool(
            "import_texture_variations",
            "Add YTD, PNG, JPEG or DDS files to one garment in order. Uses saved reservation preferences. Images use an existing variation, a supplied or incoming YTD, or an inferred diffuse name.",
            false,
            json!({
                "project":path,"destination":path,"paths":paths,"item":index,
                "texture":{"type":"integer","minimum":0,"description":"Zero-based YTD template variation. Defaults to first non-reserved."},
                "entry":{"type":"integer","minimum":0,"default":0,"description":"Image replacement entry in an existing variation."},
                "template":{"type":"string","minLength":1,"description":"External YTD for a garment without textures. Uses its first entry."},
                "resize":{"type":"boolean","default":false,"description":"Resize mismatched images to the template dimensions, including stretching."}
            }),
            &["project", "destination", "item", "paths"],
        ),
    ]
}

pub(super) fn call(name: &str, args: &Value) -> Result<Value> {
    let paths: Vec<PathBuf> = serde::Deserialize::deserialize(&args["paths"])?;
    ensure!(
        !paths.is_empty() && paths.iter().all(|p| !p.as_os_str().is_empty()),
        "Choose asset paths"
    );
    let file = args["project"].as_str().map(project_file).transpose()?;
    let mut project = if let Some(file) = &file {
        ensure!(
            args.get("addon").is_none(),
            "An existing project determines add-on mode"
        );
        project::open(file)?
    } else {
        project::Project {
            addon: args["addon"].as_bool().unwrap_or(true),
            ..Default::default()
        }
    };
    if name == "import_texture_variations" {
        return variations(
            project,
            file.as_deref().context("Missing project")?,
            &paths,
            args,
        );
    }
    for path in &paths {
        if path.is_dir() {
            ensure!(
                project::paired_roots(path)?.is_none(),
                "Use import_project for a paired Legacy/Enhanced folder"
            );
        } else {
            ensure!(
                path.is_file() && crate::package::clothing::supported(path),
                "Expected a folder, YDD, YTD, YLD, ZIP or RPF: {}",
                path.display()
            );
        }
    }
    let saved_gender = project.female;
    if let Some(gender) = args["gender"].as_str() {
        project.female = gender == "female";
    }
    let (mut items, warnings, existing, mut artwork) = Studio::scan_import(&project, &paths)?;
    if file.is_some() {
        project.female = saved_gender;
    }
    let mut result = json!({"existing_paths_skipped":existing,"warning_count":warnings.len()});
    let mut reviewed =
        (name == "import_assets" && args.get("expected_revision").is_some()).then(HashMap::new);
    if args["include_revision"] == true || args.get("expected_revision").is_some() {
        let revision = source_revision(&project, &items, &artwork, reviewed.as_mut())?;
        if let Some(expected) = args.get("expected_revision") {
            ensure!(
                *expected == revision,
                "Assets or project changed. Run scan_assets again."
            );
        }
        result["source_revision"] = json!(revision);
    }
    if name == "scan_assets" {
        let (offset, limit) = page_args(args, 50, 500)?;
        let mut total = 0u64;
        let mut page = Vec::new();
        let mut emit = |row: &dyn Fn() -> Value| {
            if total >= offset && page.len() < limit as usize {
                page.push(row());
            }
            total += 1;
        };
        let key = if args["warnings_only"] == true {
            ensure!(
                args.get("query").is_none(),
                "Omit query when paging warnings"
            );
            for warning in &warnings {
                emit(&|| json!(warning));
            }
            "warnings"
        } else {
            let query = args["query"].as_str().unwrap_or("").trim().to_lowercase();
            let search = LibraryQuery::from(query.as_str());
            let matches = audit::import_matches(&project.items, &items)?;
            result["match_count"] = json!(matches.len());
            let mut matches = matches.into_iter().peekable();
            for (index, item) in items.iter().enumerate() {
                let duplicate = matches.next_if(|&(i, _)| i == index);
                if query.is_empty() || search.matches(item) {
                    emit(&|| {
                        let mut row = json!({"index":index,"kind":"garment","model":crate::filename(&item.model),
                            "slot":item.slot,"gender":item.gender,"source_id":item.index,"group":item.source_group,
                            "textures":item.textures.len(),"alternates":item.alternates.len(),"physics":item.physics.is_some()});
                        if let Some((_, target)) = duplicate {
                            if target < project.items.len() {
                                row["matches_project_item"] = json!(target);
                            } else {
                                row["matches_scan_index"] = json!(target - project.items.len());
                            }
                        }
                        row
                    });
                }
            }
            let designs = artwork
                .ink
                .designs
                .iter()
                .map(|d| (if d.spec.badge { "badge" } else { "tattoo" }, &d.spec.name));
            let makeup = artwork.slots.keys().map(|name| ("makeup", name));
            for (i, (kind, name)) in designs.chain(makeup).enumerate() {
                if query.is_empty() || name.to_lowercase().contains(&query) {
                    emit(&|| json!({"index":items.len()+i,"kind":kind,"name":name}));
                }
            }
            "rows"
        };
        let next = offset.saturating_add(page.len() as u64);
        result["next_offset"] = json!((next < total).then_some(next));
        result["total"] = json!(total);
        result[key] = Value::Array(page);
        return text_content(&result);
    }
    let destination = Path::new(
        args["destination"]
            .as_str()
            .context("Missing destination")?,
    );
    let mut skipped = BTreeSet::new();
    if let Some(selection) = args.get("items") {
        let indices: Vec<usize> = serde::Deserialize::deserialize(selection)?;
        let mut selected: BTreeSet<_> = indices.iter().copied().collect();
        let count = items.len() + artwork.ink.designs.len() + artwork.slots.len();
        ensure!(
            selected.len() == indices.len() && selected.last().is_some_and(|&i| i < count),
            "Select distinct valid scan indices"
        );
        if args["include_related"] == true {
            let garments = selected
                .range(..items.len())
                .copied()
                .collect::<BTreeSet<_>>();
            ensure!(!garments.is_empty(), "Select garments for include_related");
            let incoming = project::Project {
                items,
                ..Default::default()
            };
            let (_, related) = incoming.build_selection(&garments)?;
            result["related_added"] = json!(related.len() - garments.len());
            selected.extend(related);
            items = incoming.items;
        }
        skipped.extend((0..items.len()).filter(|i| !selected.contains(i)));
        artwork.select((items.len()..count).map(|i| selected.contains(&i)));
    } else {
        ensure!(
            args["include_related"] != true,
            "include_related requires items"
        );
    }
    let duplicates = args["duplicates"].as_str().unwrap_or("keep");
    let matches = if duplicates == "keep" {
        Vec::new()
    } else {
        audit::import_matches(&project.items, &items)?
    };
    let base = project.items.len();
    if matches!(duplicates, "skip" | "error") {
        let mut first_selected = BTreeSet::new();
        for &(i, original) in &matches {
            if skipped.contains(&i) {
                continue;
            }
            if original >= base
                && skipped.contains(&(original - base))
                && first_selected.insert(original)
            {
                continue;
            }
            ensure!(
                duplicates == "skip",
                "Duplicate model at scan index {i}. Choose keep, skip or merge."
            );
            skipped.insert(i);
        }
    }
    ensure!(
        items.len() > skipped.len() || !artwork.is_empty(),
        "No assets remain after duplicate handling"
    );
    let mut plan = import_review::ImportPlan::prepare(
        &project,
        &mut items,
        &matches,
        &skipped,
        duplicates == "merge",
    )
    .context("Import selection failed (linked model numbers are one-based)")?;
    plan.select(base, &mut items, &skipped);
    for (i, item) in plan.replacements {
        project.items[i] = item;
    }
    import_review::apply_compression(&project, &mut items);
    result["imported"] = json!(items.len());
    result["excluded"] = json!(skipped.len());
    result["merged"] = json!(plan.absorbed.len());
    result["kept_separate"] = json!(plan.separate);
    result["designs_added"] = json!(artwork.ink.designs.len());
    result["makeup_added"] = json!(artwork.slots.len());
    let _scratch = artwork.generated.take();
    if !artwork.is_empty() {
        artwork.apply(&mut project);
    }
    if project.addon && project.fill_reserved_ids {
        result["reserved_filled"] = json!(project.import_with_reservations(items).1.len());
    } else {
        project.items.extend(items);
    }
    if base == 0 && project.addon {
        project.recover_group_folders();
    }
    pack::conditional_switches(&project.items)?;
    result["count"] = json!(project.items.len());
    result["warnings"] = json!(&warnings[..warnings.len().min(20)]);
    result["project"] = json!(destination.join("pack.vcloth"));
    publish_import(destination, file.as_deref(), project, reviewed)?;
    text_content(&result)
}

type Digests = HashMap<String, [u8; 32]>;

fn asset_digest(path: &str, digests: &mut Digests, retain: bool) -> Result<[u8; 32]> {
    crate::progress::checkpoint()?;
    if let Some(digest) = digests.get(path) {
        return Ok(*digest);
    }
    if !retain && digests.len() >= 8192 {
        digests.clear();
    }
    let digest = audit::digest(path).with_context(|| format!("Reading {path}"))?;
    digests.insert(path.to_owned(), digest);
    Ok(digest)
}

// Managed copies change filenames. Match reviewed bytes in final project order
// after selection, duplicate merges and reserved slot fills.
fn ordered_assets(
    project: &project::Project,
    mut digest: impl FnMut(&str) -> Result<[u8; 32]>,
) -> Result<[u8; 32]> {
    let mut hash = Sha256::new();
    for path in project.asset_paths().filter(|p| !p.is_empty()) {
        hash.update(digest(path)?);
    }
    Ok(hash.finalize().into())
}

fn publish_import(
    destination: &Path,
    source: Option<&Path>,
    project: project::Project,
    reviewed: Option<Digests>,
) -> Result<()> {
    let expected = reviewed
        .map(|digests| {
            ordered_assets(&project, |path| {
                digests
                    .get(path)
                    .copied()
                    .context("Import includes an unreviewed asset")
            })
        })
        .transpose()?;
    create_directory(destination, |stage| {
        match source {
            Some(source) => project::stage_revision(stage, project, source)?,
            None => project::stage_new(stage, project)?,
        }
        if let Some(expected) = expected {
            let staged = project::open(&stage.join("pack.vcloth"))?;
            let mut cache = Digests::new();
            let actual = ordered_assets(&staged, |path| asset_digest(path, &mut cache, false))?;
            ensure!(
                actual == expected,
                "Asset changed during import. Run scan_assets again."
            );
        }
        Ok(())
    })
}

// Scratch names and conditional UUIDs change on every scan. Hash bytes and resolved links.
fn source_revision(
    project: &project::Project,
    items: &[pack::Item],
    artwork: &import_review::Artwork,
    reviewed: Option<&mut Digests>,
) -> Result<String> {
    let mut hash = Sha256::new();
    serde_json::to_writer(&mut hash, project)?;
    let retain = reviewed.is_some();
    let mut cache = Digests::new();
    let digests = reviewed.unwrap_or(&mut cache);
    let mut digest = |path: &str| asset_digest(path, digests, retain);
    for path in project.asset_paths().filter(|path| !path.is_empty()) {
        hash.update(digest(path)?);
    }
    for rule in pack::conditional_switches(items)? {
        serde_json::to_writer(&mut hash, &(rule.source, rule.target, rule.alternate))?;
    }
    for item in items {
        let mut item = item.clone();
        item.tags.retain(|tag| {
            !tag.starts_with("conditional-id:") && !tag.starts_with("conditional-on:")
        });
        for path in project::item_paths_for_mode(&mut item, true) {
            hash.update(digest(path)?);
            if let Some(scratch) = &artwork.generated
                && let Ok(relative) = Path::new(path).strip_prefix(scratch.path())
            {
                // Archive members live under <input index>/<archive>. Only generated
                // reservations at the scratch root have random garment asset names.
                *path = if relative.components().count() > 1 {
                    relative
                        .to_str()
                        .context("Invalid archive path")?
                        .to_owned()
                } else {
                    String::new()
                };
            }
        }
        serde_json::to_writer(&mut hash, &item)?;
    }
    serde_json::to_writer(&mut hash, &(&artwork.ink.outputs, artwork.ink.dump))?;
    for d in &artwork.ink.designs {
        serde_json::to_writer(&mut hash, &(&d.spec, d.entry))?;
        for path in [&d.png, &d.template].into_iter().filter(|s| !s.is_empty()) {
            hash.update(digest(path)?);
        }
    }
    for (name, path) in &artwork.slots {
        serde_json::to_writer(&mut hash, name)?;
        hash.update(digest(path)?);
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn variations(
    mut project: project::Project,
    file: &Path,
    paths: &[PathBuf],
    args: &Value,
) -> Result<Value> {
    ensure!(
        import_scan::texture_paths(paths) && paths.iter().all(|p| p.is_file()),
        "Choose YTD, PNG, JPEG or DDS files"
    );
    let row: usize = serde::Deserialize::deserialize(&args["item"])?;
    let item = project.items.get(row).context("Garment out of range")?;
    let images = paths.iter().any(|p| {
        !p.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ytd"))
    });
    ensure!(
        images
            || (args.get("template").is_none()
                && args.get("texture").is_none()
                && args.get("entry").is_none_or(|e| e == 0)
                && args["resize"] != true),
        "Template, texture, entry and resize require image files"
    );
    let texture = args.get("texture").map(usize::deserialize).transpose()?;
    ensure!(
        texture.is_none_or(|i| i < item.textures.len()),
        "Template variation out of range"
    );
    let entry = args
        .get("entry")
        .map(usize::deserialize)
        .transpose()?
        .unwrap_or(0);
    let template = args["template"].as_str().map(Path::new);
    ensure!(
        entry == 0 || !item.textures.is_empty(),
        "A first variation uses template entry 0"
    );
    if let Some(path) = template {
        ensure!(
            item.textures.is_empty()
                && path.is_file()
                && path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("ytd")),
            "A YTD template requires a garment without textures"
        );
    }
    let destination = Path::new(
        args["destination"]
            .as_str()
            .context("Missing destination")?,
    );
    let batch = import_scan::VariationTarget::for_project(
        &project,
        row,
        texture.unwrap_or_else(|| item.default_variation()),
        entry,
    )?
    .import_files(paths, template, args["resize"] == true)?;
    let count = batch.item.textures.len();
    project.items[row] = batch.item;
    create_directory(destination, |stage| {
        project::stage_revision(stage, project, file)
    })?;
    text_content(
        &json!({"project":destination.join("pack.vcloth"),"item":row,"first":batch.first,
        "added":paths.len(),"reserved_filled":batch.filled,"textures":count,"needs_split":count>26}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Write};

    fn run(name: &str, args: Value) -> Result<Value> {
        let content = crate::mcp::call(&json!({"name":name,"arguments":args}))?;
        Ok(serde_json::from_str(content["text"].as_str().unwrap())?)
    }

    #[test]
    fn scan_filter_verify_add_and_handle_duplicate_models() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let src = dir.path().join("shirts");
        fs::create_dir(&src)?;
        let files = ["jbib_000_u.ydd", "jbib_001_u.ydd", "jbib_002_u.ydd"].map(|f| src.join(f));
        for file in &files {
            fs::write(file, b"shared")?;
        }
        let scan = run(
            "scan_assets",
            json!({"paths":[src],"gender":"female","include_revision":true,"limit":1}),
        )?;
        assert_eq!(scan["total"], 3);
        assert_eq!(scan["next_offset"], 1);
        assert_eq!(scan["warning_count"], 3);
        let warnings = run(
            "scan_assets",
            json!({"paths":[src],"warnings_only":true,"offset":2}),
        )?;
        assert!(warnings["next_offset"].is_null());
        assert_eq!(warnings["warnings"].as_array().unwrap().len(), 1);
        let last = run(
            "scan_assets",
            json!({"paths":[src],"gender":"female","query":"female jbib002","expected_revision":scan["source_revision"]}),
        )?;
        assert_eq!(last["rows"][0]["index"], 2);
        assert_eq!(last["rows"][0]["matches_scan_index"], 0);
        let original = dir.path().join("initial");
        let args = json!({"paths":[src],"destination":original,"gender":"female","expected_revision":scan["source_revision"],"items":[1,2],"duplicates":"skip"});
        fs::write(&files[2], b"edited")?;
        assert!(run("import_assets", args.clone()).is_err());
        assert!(!original.exists());
        fs::write(&files[2], b"shared")?;
        assert_eq!(run("import_assets", args.clone())?["count"], 1);
        assert!(run("import_assets", args).is_err());
        let old = project::open(&original.join("pack.vcloth"))?;
        assert_eq!(old.items[0].index, 1);
        assert!(old.female);
        let extra = src.join("lowr_007_u.ydd");
        fs::write(&extra, b"other")?;
        let paths = json!([files[2], extra]);
        let scan = run(
            "scan_assets",
            json!({"paths":paths,"project":original,"include_revision":true}),
        )?;
        assert_eq!(scan["rows"][0]["matches_project_item"], 0);
        let dest = dir.path().join("added");
        let mut args = json!({"project":original,"paths":paths,"destination":dest,"duplicates":"error","expected_revision":scan["source_revision"]});
        assert!(run("import_assets", args.clone()).is_err());
        assert!(!dest.exists());
        args["duplicates"] = json!("merge");
        let report = run("import_assets", args)?;
        assert_eq!(report["merged"], 1);
        assert_eq!(report["count"], 2);
        assert_eq!(
            project::open(&original.join("pack.vcloth"))?.items,
            old.items
        );
        let new = project::open(&dest.join("pack.vcloth"))?;
        assert_eq!(new.items[1].slot, "lowr");
        assert!(
            new.items
                .iter()
                .all(|i| Path::new(&i.model).starts_with(&dest))
        );
        Ok(())
    }

    #[test]
    fn changed_bytes_between_selection_and_copy_block_publication() -> Result<()> {
        let root = tempfile::tempdir()?;
        let input = root.path().join("jbib_000_u.ydd");
        let destination = root.path().join("new");
        fs::write(&input, b"before")?;
        let mut project = project::Project::default();
        let (items, _, _, artwork) = Studio::scan_import(&project, std::slice::from_ref(&input))?;
        let mut reviewed = Digests::new();
        source_revision(&project, &items, &artwork, Some(&mut reviewed))?;
        project.items = items;
        fs::write(&input, b"edited")?;
        let error = publish_import(&destination, None, project, Some(reviewed)).unwrap_err();
        assert!(error.to_string().contains("Asset changed during import"));
        assert!(!destination.exists());
        assert_eq!(fs::read(&input)?, b"edited");
        Ok(())
    }

    #[test]
    fn linked_selection_rejects_split_or_expands_group() -> Result<()> {
        let root = tempfile::tempdir()?;
        let resource = pack::recover::fixture(root.path())?;
        let dest = root.path().join("selection");
        let scan = run(
            "scan_assets",
            json!({"paths":[resource],"query":"jbib","include_revision":true}),
        )?;
        let mut args = json!({"paths":[resource],"destination":dest,"items":[scan["rows"][0]["index"]],"expected_revision":scan["source_revision"]});
        assert!(
            format!("{:#}", run("import_assets", args.clone()).unwrap_err())
                .contains("linked models")
        );
        assert!(!dest.exists());
        args["include_related"] = json!(true);
        assert_eq!(run("import_assets", args)?["related_added"], 1);
        let saved = project::open(&dest.join("pack.vcloth"))?;
        assert_eq!(pack::conditional_switches(&saved.items)?[0].alternate, 2);
        Ok(())
    }

    #[test]
    fn archive_rename_invalidates_review_even_when_model_bytes_match() -> Result<()> {
        let root = tempfile::tempdir()?;
        let archive = root.path().join("models.zip");
        let write = |member: &str| {
            crate::package::write_zip(&archive, |zip| {
                zip.start_file(member, zip::write::SimpleFileOptions::default())?;
                zip.write_all(b"same model")?;
                Ok(())
            })
        };
        write("jbib_000.ydd")?;
        let scan = run(
            "scan_assets",
            json!({"paths":[archive],"include_revision":true}),
        )?;
        write("jbib_000_u.ydd")?;
        let dest = root.path().join("stale");
        let error = run("import_assets",json!({"paths":[archive],"expected_revision":scan["source_revision"],"destination":dest})).unwrap_err();
        assert!(error.to_string().contains("Assets or project changed"));
        assert!(!dest.exists());
        Ok(())
    }

    #[test]
    fn archive_scan_and_variation_batch_are_independent_of_scratch() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let archive = dir.path().join("models.zip");
        crate::package::write_zip(&archive, |zip| {
            zip.start_file("jbib_000_u.ydd", zip::write::SimpleFileOptions::default())?;
            zip.write_all(b"model")?;
            Ok(())
        })?;
        let scan = run(
            "scan_assets",
            json!({"paths":[archive],"include_revision":true}),
        )?;
        let project_dir = dir.path().join("project");
        run(
            "import_assets",
            json!({"paths":[archive],"destination":project_dir,"expected_revision":scan["source_revision"]}),
        )?;
        let first = dir.path().join("first.png");
        let wide = dir.path().join("wide.png");
        let dictionary = dir.path().join("template.ytd");
        image::RgbaImage::new(16, 16).save(&first)?;
        image::RgbaImage::new(32, 16).save(&wide)?;
        crate::texture::write_clothing_ytd(&first, "diffuse", &dictionary)?;
        let dest = dir.path().join("batch");
        let name = "import_texture_variations";
        let mut args =
            json!({"project":project_dir,"destination":dest,"item":0,"paths":[dictionary,wide]});
        assert!(run(name, args.clone()).is_err());
        assert!(!dest.exists());
        args["resize"] = json!(true);
        assert_eq!(run(name, args)?["textures"], 2);
        let item = &project::open(&dest.join("pack.vcloth"))?.items[0];
        assert_eq!(
            crate::texture::TextureEditor::open_entry(Path::new(&item.textures[1]), 0)?
                .dimensions(),
            (16, 16)
        );
        let next = dir.path().join("next");
        let mut args = json!({"project":dest,"destination":next,"item":0,"paths":[first],"texture":1,"entry":99});
        assert!(run(name, args.clone()).is_err());
        assert!(!next.exists());
        args["entry"] = json!(0);
        assert_eq!(run(name, args)?["first"], 2);
        let external = dir.path().join("external");
        assert_eq!(
            run(
                name,
                json!({"project":project_dir,"destination":external,"item":0,"paths":[first],"template":dictionary})
            )?["textures"],
            1
        );
        assert!(
            project::open(&project_dir.join("pack.vcloth"))?.items[0]
                .textures
                .is_empty()
        );
        Ok(())
    }

    #[test]
    fn nested_rpf_preserves_texture_and_physics() -> Result<()> {
        let root = tempfile::tempdir()?;
        let archive = root.path().join("resources.zip");
        let mut rpf = std::io::Cursor::new(Vec::new());
        let model = b"RSC7\x01\0\0\0abcdefghcompressed data";
        crate::rpf::write(
            &mut rpf,
            &[
                ("jbib_003_u.ydd", model),
                ("jbib_diff_003_a_uni.ytd", b"texture"),
                ("jbib_003_u.yld", b"physics"),
            ],
        )?;
        crate::package::write_zip(&archive, |zip| {
            zip.start_file("clothes.rpf", zip::write::SimpleFileOptions::default())?;
            zip.write_all(rpf.get_ref())?;
            Ok(())
        })?;
        let dest = root.path().join("pack");
        let scan = run(
            "scan_assets",
            json!({"paths":[archive],"include_revision":true}),
        )?;
        assert_eq!(scan["rows"][0]["physics"], true);
        assert_eq!(scan["rows"][0]["textures"], 1);
        run(
            "import_assets",
            json!({"paths":[archive],"expected_revision":scan["source_revision"],"destination":dest}),
        )?;
        let saved = project::open(&dest.join("pack.vcloth"))?;
        assert_eq!(fs::read(&saved.items[0].model)?, model);
        assert_eq!(fs::read(&saved.items[0].textures[0])?, b"texture");
        assert_eq!(
            fs::read(saved.items[0].physics.as_ref().unwrap())?,
            b"physics"
        );
        Ok(())
    }

    #[test]
    fn select_generated_makeup_without_clothing() -> Result<()> {
        let root = tempfile::tempdir()?;
        let input = root.path().join("input");
        fs::create_dir(&input)?;
        fs::write(input.join("jbib_000_u.ydd"), b"model")?;
        let slot = "mp_fm_faov_eyebrowm_006";
        image::RgbaImage::from_fn(256, 128, |x, _| {
            image::Rgba([42, 30, 10, if x < 128 { 255 } else { 0 }])
        })
        .save(input.join(format!("{slot}.png")))?;
        let scan = run(
            "scan_assets",
            json!({"paths":[input],"query":"eyebrow","include_revision":true}),
        )?;
        assert_eq!(scan["rows"][0]["index"], 1);
        assert_eq!(scan["rows"][0]["kind"], "makeup");
        let dest = root.path().join("selected");
        let report = run(
            "import_assets",
            json!({"paths":[input],"items":[1],"expected_revision":scan["source_revision"],"destination":dest}),
        )?;
        assert_eq!(report["makeup_added"], 1);
        let saved = project::open(&dest.join("pack.vcloth"))?;
        assert!(saved.items.is_empty());
        assert!(Path::new(&saved.makeup[&format!("{slot}.ytd")]).is_file());
        Ok(())
    }

    #[test]
    fn invalid_assets_are_never_published() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("jbib_000_u.ydd");
        fs::write(&file, b"model")?;
        let dest = dir.path().join("unused");
        for args in [
            json!({"paths":[]}),
            json!({"paths":[file,file]}),
            json!({"paths":[file],"offset":-1}),
            json!({"paths":[file],"limit":501}),
            json!({"paths":[file],"query":"bad","warnings_only":true}),
            json!({"paths":[file],"gender":"invalid"}),
        ] {
            assert!(run("scan_assets", args).is_err());
        }
        for args in [
            json!({"paths":[file],"destination":dest,"items":[0,0]}),
            json!({"paths":[file],"destination":dest,"items":[1]}),
            json!({"paths":[file],"destination":dest,"duplicates":"overwrite"}),
            json!({"paths":[file],"destination":dest,"include_related":true}),
            json!({"paths":[dir.path().join("absent.ydd")],"destination":dest}),
        ] {
            assert!(run("import_assets", args).is_err());
            assert!(!dest.exists());
        }
        Ok(())
    }
}
