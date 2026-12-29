use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

pub(crate) const GUIDE_HEADER: &str = "# Install on FiveM\n\nCopy every resource folder from one edition to your server's resources directory. Start all listed resources together.\n";
pub(crate) const MANIFEST: &str = "fx_version 'cerulean'\ngame 'gta5'\n";

#[derive(Default)]
struct Drawable {
    bytes: u64,
    files: Vec<PathBuf>,
}

// The exporter gives every drawable and its companions the same collection,
// slot and index. The suffix distinguishes alternate models and textures.
pub(crate) fn drawable_key(filename: &str) -> Option<(&str, &'static str, &str)> {
    let (prefix, leaf) = filename.split_once('^')?;
    let (stem, ext) = leaf.rsplit_once('.')?;
    let slot = crate::pack::SLOTS.into_iter().find(|slot| {
        stem.strip_prefix(slot)
            .is_some_and(|tail| tail.starts_with('_'))
    })?;
    let tail = stem.strip_prefix(slot)?.strip_prefix('_')?;
    let tail = match ext {
        "ydd" | "yld" => tail,
        "ytd" => tail.strip_prefix("diff_")?,
        _ => return None,
    };
    let index = tail.split('_').next()?;
    (index.len() == 3 && index.bytes().all(|b| b.is_ascii_digit())).then_some((prefix, slot, index))
}

#[derive(Default)]
pub(crate) struct Inventory {
    fixed: u64,
    groups: BTreeMap<(String, &'static str, String), Drawable>,
}

impl Inventory {
    pub(crate) fn add(&mut self, relative: &Path, size: u64) {
        let key = relative
            .starts_with("stream")
            .then(|| drawable_key(relative.file_name()?.to_str()?))
            .flatten();
        if let Some((prefix, slot, index)) = key {
            let drawable = self
                .groups
                .entry((prefix.to_owned(), slot, index.to_owned()))
                .or_default();
            drawable.bytes += size;
            drawable.files.push(relative.to_owned());
        } else {
            self.fixed += size;
        }
    }
}

pub(super) fn split(
    parent: &Path,
    name: &str,
    cap: u64,
    verified: Option<Inventory>,
) -> Result<Vec<String>> {
    let resource = parent.join(name);
    let skip_stream = verified.is_some();
    let mut inventory = verified.unwrap_or_default();
    for entry in walkdir::WalkDir::new(&resource)
        .into_iter()
        .filter_entry(|e| !(skip_stream && e.depth() == 1 && e.file_name() == "stream"))
    {
        crate::progress::checkpoint()?;
        let entry = entry?;
        if entry.file_type().is_file() {
            inventory.add(
                entry.path().strip_prefix(&resource)?,
                entry.metadata()?.len(),
            );
        }
    }
    split_inventory(parent, name, cap, inventory)
}

fn split_inventory(
    parent: &Path,
    name: &str,
    cap: u64,
    inventory: Inventory,
) -> Result<Vec<String>> {
    let resource = parent.join(name);
    let Inventory { fixed, groups } = inventory;
    ensure!(
        fixed <= cap,
        "Resource {name} has {fixed} bytes of metadata and other unsplit files, exceeding the {cap}-byte cap"
    );
    let mut total = fixed;
    for group in groups.values() {
        crate::progress::checkpoint()?;
        total += group.bytes;
        if total > cap {
            break;
        }
    }
    if total <= cap {
        return Ok(vec![name.to_owned()]);
    }

    let overhead = MANIFEST.len() as u64;
    let available = cap.saturating_sub(overhead);
    let mut bins: Vec<(u64, Vec<PathBuf>)> = Vec::new();
    for ((prefix, slot, index), group) in groups {
        crate::progress::checkpoint()?;
        ensure!(
            group.bytes <= available && cap >= overhead,
            "Drawable {prefix}^{slot}_{index} needs {} bytes including its asset manifest, exceeding the {cap}-byte cap",
            group.bytes + overhead
        );
        if let Some((used, files)) = bins
            .last_mut()
            .filter(|(used, _)| group.bytes <= available - *used)
        {
            *used += group.bytes;
            files.extend(group.files);
        } else {
            bins.push((group.bytes, group.files));
        }
    }

    let mut names = vec![name.to_owned()];
    for (index, (_, files)) in bins.into_iter().enumerate() {
        crate::progress::checkpoint()?;
        let sibling = format!("{name}_assets_{:02}", index + 1);
        let destination = parent.join(&sibling);
        fs::create_dir(&destination)?;
        fs::write(destination.join("fxmanifest.lua"), MANIFEST)?;
        let mut created = std::collections::HashSet::new();
        for relative in files {
            crate::progress::checkpoint()?;
            let target = destination.join(&relative);
            let parent = target.parent().context("Missing stream directory")?;
            if !created.contains(parent) {
                fs::create_dir_all(parent)?;
                created.insert(parent.to_owned());
            }
            fs::rename(resource.join(relative), target)?;
        }
        names.push(sibling);
    }
    Ok(names)
}

#[test]
fn cancellation_after_inventory_leaves_no_asset_directory() -> Result<()> {
    std::thread::spawn(|| -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut inventory = Inventory::default();
        inventory.add(Path::new("stream/pack^jbib_000_u.ydd"), 80);
        inventory.add(Path::new("stream/pack^jbib_001_u.ydd"), 80);
        let token = crate::progress::Cancellation::default();
        token.clone().attach();
        token.cancel();
        let error = split_inventory(root.path(), "pack", 128, inventory).unwrap_err();
        assert!(error.to_string().contains("Cancelled"));
        assert!(!root.path().join("pack_assets_01").exists());
        Ok(())
    })
    .join()
    .unwrap()
}
