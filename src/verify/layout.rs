//! Verify the export as installed, without copying streams or executing Lua.
use super::*;
use crate::{project::store::unlinked, publish::split};
use std::path::PathBuf;

fn directory(path: &Path) -> Result<()> {
    ensure!(
        unlinked(path)?.is_some_and(|m| m.is_dir()),
        "Missing directory {}",
        path.display()
    );
    Ok(())
}

fn folders(path: &Path) -> Result<BTreeSet<String>> {
    directory(path)?;
    let mut names = BTreeSet::new();
    for entry in fs::read_dir(path)? {
        crate::progress::checkpoint()?;
        let entry = entry?;
        if unlinked(&entry.path())?.is_some_and(|m| m.is_dir()) {
            names.insert(
                entry
                    .file_name()
                    .into_string()
                    .map_err(|_| anyhow::anyhow!("Invalid resource folder name"))?,
            );
        }
    }
    Ok(names)
}

fn check_edition(
    parent: &Path,
    guide: &str,
    edition: &str,
    split_guide: bool,
    expected: &mut Option<String>,
) -> Result<Report> {
    let resources = folders(parent)?;
    ensure!(!resources.is_empty(), "No resource folders found");
    // Derive names from directories, never resolve paths supplied by INSTALL.md.
    let name = resources.iter().min_by_key(|n| n.len()).unwrap();
    crate::pack::validate_name(name)?;
    if let Some(base) = expected {
        ensure!(base == name, "Expected base resource {base}, found {name}");
    } else {
        *expected = Some(name.clone());
    }
    let mut order = Vec::new();
    let mut streams = BTreeMap::<String, PathBuf>::new();
    let mut owners = BTreeMap::new();
    let mut errors = Vec::new();
    for index in 1..resources.len() {
        crate::progress::checkpoint()?;
        let shard = format!("{name}_assets_{index:02}");
        ensure!(
            resources.contains(&shard),
            "Missing {shard} or unexpected resource folder"
        );
        let path = parent.join(&shard);
        let (manifest, body) =
            crate::pack::read_manifest(&path).with_context(|| format!("{shard} manifest"))?;
        ensure!(
            manifest == "fxmanifest.lua"
                && body.replace("\r\n", "\n").trim() == split::MANIFEST.trim(),
            "Unexpected asset manifest in {shard}"
        );
        let stream = path.join("stream");
        directory(&stream)?;
        let before = streams.len();
        for entry in WalkDir::new(stream) {
            crate::progress::checkpoint()?;
            let entry = entry?;
            let meta = unlinked(entry.path())?.context("Asset disappeared during verification")?;
            if meta.is_dir() {
                continue;
            }
            let leaf = entry.file_name().to_string_lossy().to_ascii_lowercase();
            let (prefix, slot, id) = split::drawable_key(&leaf)
                .with_context(|| format!("Unexpected asset {leaf} in {shard}"))?;
            let key = format!("{prefix}^{slot}_{id}");
            let owner = owners.entry(key.clone()).or_insert(index);
            if *owner != index {
                errors.push(format!(
                    "Drawable {key} spans {name}_assets_{owner:02} and {shard}"
                ));
            }
            ensure!(meta.is_file(), "Invalid asset {shard}/{leaf}");
            if streams.insert(leaf.clone(), entry.into_path()).is_some() {
                errors.push(format!("Duplicate streamed name {leaf} in {shard}"));
            }
        }
        if streams.len() == before {
            errors.push(format!("No unique drawable assets in {shard}"));
        }
        order.push(shard);
    }
    order.push(name.clone());
    let instructions = if split_guide {
        let marker = format!("## {edition}");
        guide
            .lines()
            .skip_while(|line| *line != marker)
            .skip(1)
            .take_while(|line| !line.starts_with("## "))
            .collect::<Vec<_>>()
    } else {
        guide.lines().collect()
    };
    let commands = instructions
        .iter()
        .filter_map(|line| line.trim().strip_prefix("ensure "))
        .collect::<Vec<_>>();
    if commands != order {
        errors.push(format!(
            "INSTALL.md must start these resources in order: {}",
            order.join(", ")
        ));
    }
    let base = parent.join(name);
    directory(&base.join("stream"))?;
    let mut report = verify_streams(&base, Some(&streams), None, true)?;
    report.errors.extend(errors);
    Ok(report)
}

fn read_guide(root: &Path) -> Result<String> {
    let guide = root.join("INSTALL.md");
    ensure!(
        unlinked(&guide)?.is_some_and(|m| m.is_file() && m.len() <= 16 * 1024 * 1024),
        "Expected a resource manifest or a complete export with INSTALL.md"
    );
    Ok(fs::read_to_string(guide)?)
}

pub(crate) struct MigrationLayout {
    pub resources: BTreeSet<String>,
    pub edition: PathBuf,
    pub guide: String,
}

pub(crate) fn migration_layout(root: &Path) -> Result<Option<MigrationLayout>> {
    directory(root)?;
    if root.join("fxmanifest.lua").try_exists()? || root.join("__resource.lua").try_exists()? {
        let shard = root
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.rsplit_once("_assets_"))
            .is_some_and(|(_, tail)| tail.len() >= 2 && tail.bytes().all(|c| c.is_ascii_digit()));
        ensure!(
            !shard || crate::pack::read_manifest(root)?.1.trim() != split::MANIFEST.trim(),
            "Choose the complete split export, not an individual asset folder"
        );
        return Ok(None);
    }
    let own = root.join("INSTALL.md").try_exists()?;
    let (parent, edition) = if own {
        (root, "")
    } else {
        let name = root
            .file_name()
            .and_then(|s| s.to_str())
            .context("Select a resource or edition")?;
        ensure!(
            matches!(name, "Legacy" | "Enhanced"),
            "Select a complete export or a Legacy or Enhanced edition folder"
        );
        (root.parent().context("Missing export folder")?, name)
    };
    let guide = read_guide(parent)?;
    let normal = guide.replace("\r\n", "\n");
    let split_guide = normal.starts_with(split::GUIDE_HEADER);
    let paired = if split_guide {
        normal.lines().any(|line| line == "## Enhanced")
    } else {
        normal.contains("Choose **one** edition.")
    };
    ensure!(
        paired != edition.is_empty(),
        "Choose the Legacy or Enhanced folder of a paired export"
    );
    ensure!(
        split_guide || paired,
        "Select a complete split export or an edition folder"
    );
    let report = check_edition(
        root,
        &normal,
        if own { "Legacy" } else { edition },
        split_guide,
        &mut None,
    )?;
    ensure!(
        report.errors.is_empty(),
        "Cannot migrate an incomplete export: {}",
        report.errors.join("\n")
    );
    Ok(Some(MigrationLayout {
        resources: folders(root)?,
        edition: edition.into(),
        guide,
    }))
}

pub(super) fn verify(root: &Path) -> Result<Report> {
    let names = folders(root)?;

    let guide = read_guide(root)?.replace("\r\n", "\n");
    let split_guide = guide.starts_with(split::GUIDE_HEADER);
    let paired = if split_guide {
        guide.lines().any(|line| line == "## Enhanced")
            || (names.contains("Legacy") && names.contains("Enhanced"))
    } else {
        names.contains("Legacy") || names.contains("Enhanced")
    };
    ensure!(
        paired || split_guide,
        "Expected a resource manifest or a split export"
    );
    let mut result = Report::default();
    let mut base = None;
    let mut counts = None;
    for edition in if paired {
        &["Legacy", "Enhanced"][..]
    } else {
        &["Legacy"][..]
    } {
        let parent = if paired {
            root.join(edition)
        } else {
            root.to_owned()
        };
        match check_edition(&parent, &guide, edition, split_guide, &mut base) {
            Ok(report) => {
                let current = (report.collections, report.assets);
                if counts.is_some_and(|prior| prior != current) {
                    result
                        .errors
                        .push("Legacy and Enhanced collection or asset counts differ".into());
                }
                counts = Some(current);
                result.collections += report.collections;
                result.assets += report.assets;
                result
                    .errors
                    .extend(report.errors.into_iter().map(|e| format!("{edition}: {e}")));
                result.warnings.extend(
                    report
                        .warnings
                        .into_iter()
                        .map(|e| format!("{edition}: {e}")),
                );
            }
            Err(error) => result.errors.push(format!("{edition}: {error:#}")),
        }
        crate::progress::checkpoint()?;
    }
    Ok(result)
}
