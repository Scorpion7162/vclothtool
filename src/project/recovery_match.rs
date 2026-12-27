//! Only use the last successful scan to identify missing inputs. The proposed
//! replacement is freshly read and still has to pass normal project checks.
use super::*;
use std::{collections::HashMap, ffi::OsString};

type Known = HashMap<String, [u8; 32]>;

pub(super) fn verify(known: &Known, source: &str, target: &str) -> Result<()> {
    if let Some(expected) = known.get(source) {
        ensure!(
            store::digest(Path::new(target))? == *expected,
            "Different contents · {target}\nChoose the original file for {source}."
        );
    }
    Ok(())
}

pub(super) fn linked<'a>(
    roots: &[PathBuf],
    names: impl Iterator<Item = &'a str> + Clone,
    known: &Known,
) -> Result<ManagedPaths> {
    // Prefer exact relative paths. Only a fully identified loose tree can be
    // recovered after its subfolders have been rearranged.
    let exact = linked_tree(roots, names.clone()).and_then(|paths| {
        for (source, target) in &paths {
            verify(known, source, target)?;
        }
        Ok(paths)
    });
    if exact.is_ok()
        || !names.clone().all(|name| {
            known.contains_key(name)
                && !Path::new(name).ancestors().skip(1).any(|p| {
                    revision_folder(p)
                        || p.extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("assets"))
                })
        })
    {
        return exact;
    }
    crate::progress::checkpoint()?;
    find(roots, names, known)
}

pub(super) fn find<'a>(
    roots: &[PathBuf],
    names: impl Iterator<Item = &'a str>,
    known: &Known,
) -> Result<ManagedPaths> {
    let mut wanted: HashMap<OsString, HashMap<[u8; 32], &str>> = HashMap::new();
    for name in names {
        let Some(&hash) = known.get(name) else {
            continue;
        };
        let leaf = Path::new(name)
            .file_name()
            .context("Missing asset filename")?
            .to_ascii_lowercase();
        let previous = wanted.entry(leaf).or_default().insert(hash, name);
        ensure!(
            previous.is_none_or(|p| p == name),
            "Identical files share a name. Choose the original folder layout for {name}."
        );
    }
    let mut paths = ManagedPaths::new();
    if wanted.is_empty() {
        return Ok(paths);
    }
    let mut conflicts = std::collections::BTreeSet::new();
    visit_replacements(roots, |leaf, entry| {
        let Some(group) = wanted.get(leaf) else {
            return Ok(());
        };
        store::check_link(entry.path(), &entry.metadata()?)?;
        let hash = store::digest(entry.path())?;
        if let Some(&source) = group.get(&hash) {
            let target = replacement_path(Path::new(source), entry.path())?;
            ensure!(
                paths.insert(source.to_owned(), target).is_none(),
                "Multiple identical matches for {source}. Choose a more specific folder."
            );
        } else {
            conflicts.insert(leaf.to_os_string());
        }
        Ok(())
    })?;
    let missing: std::collections::BTreeSet<_> = wanted
        .iter()
        .flat_map(|(leaf, group)| {
            group
                .values()
                .filter(|&&source| !paths.contains_key(source))
                .map(move |_| leaf)
        })
        .collect();
    if !missing.is_empty() {
        let examples = missing
            .iter()
            .take(3)
            .map(|leaf| {
                let reason = if conflicts.contains(*leaf) {
                    "Different contents"
                } else {
                    "Missing"
                };
                format!("{reason} · {}", leaf.to_string_lossy())
            })
            .collect::<Vec<_>>()
            .join("\n");
        anyhow::bail!(
            "{} unmatched names · {} verified files\n{examples}\nChoose the original files from the last project check.",
            missing.len(),
            paths.len()
        );
    }
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ambiguous_names_use_only_the_unique_verified_copy() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let moved = root.join("new");
        let good = moved.join("right/item.ytd");
        let other = moved.join("wrong/item.ytd");
        fs::create_dir_all(good.parent().unwrap())?;
        fs::create_dir_all(other.parent().unwrap())?;
        fs::write(&good, b"abc")?;
        fs::write(&other, b"xyz")?;
        let original = root.join("lost/item.ytd").display().to_string();
        let model = root.join("model.ydd");
        fs::write(&model, b"model")?;
        let mut project = Project::default();
        project.items.push(crate::pack::Item {
            model: model.display().to_string(),
            textures: vec![original.clone(), original.clone()],
            ..Default::default()
        });
        let prior = serde_json::to_vec(&project)?;
        let known = Known::from([(original.clone(), store::digest(&good)?)]);
        let error =
            locate_checked_assets(&mut project, &[moved.join("wrong")], &known).unwrap_err();
        assert!(error.to_string().contains("Different contents"));
        let paths = locate_checked_assets(&mut project, std::slice::from_ref(&moved), &known)?;
        assert_eq!(paths.len(), 1);
        assert_eq!(Path::new(&paths[&original]), good);
        fs::write(&other, b"abc")?;
        assert!(locate_checked_assets(&mut project, &[moved], &known).is_err());
        assert_eq!(prior, serde_json::to_vec(&project)?);
        Ok(())
    }

    #[test]
    fn reorganised_linked_tree_uses_distinct_verified_files() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let mut p = Project {
            link_assets: true,
            ..Default::default()
        };
        let mut known = Known::new();
        for (old, new) in [("a", "b"), ("b", "a")] {
            let model = root
                .join("lost")
                .join(old)
                .join("hat.ydd")
                .display()
                .to_string();
            let file = root.join("new").join(new).join("hat.ydd");
            fs::create_dir_all(file.parent().unwrap())?;
            fs::write(&file, old)?;
            known.insert(model.clone(), store::digest(&file)?);
            p.items.push(crate::pack::Item {
                model,
                ..Default::default()
            });
        }
        let plan = locate_checked_assets(&mut p, &[root.join("new")], &known)?;
        assert_eq!(fs::read(&plan[&p.items[0].model])?, b"a");
        assert_eq!(fs::read(&plan[&p.items[1].model])?, b"b");
        Ok(())
    }

    #[test]
    fn exact_managed_location_still_requires_original_bytes() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let original = temp
            .path()
            .join("lost/pack.assets/1/hat.ydd")
            .display()
            .to_string();
        let folder = temp.path().join("new/pack.assets");
        fs::create_dir_all(folder.join("1"))?;
        let file = folder.join("1/hat.ydd");
        fs::write(&file, b"old")?;
        let known = Known::from([(original.clone(), store::digest(&file)?)]);
        let mut p = Project::default();
        p.items.push(crate::pack::Item {
            model: original,
            ..Default::default()
        });
        fs::write(&file, b"new")?;
        assert!(locate_checked_assets(&mut p, std::slice::from_ref(&folder), &known).is_err());
        fs::write(&file, b"old")?;
        assert_eq!(locate_checked_assets(&mut p, &[folder], &known)?.len(), 1);
        Ok(())
    }
}
