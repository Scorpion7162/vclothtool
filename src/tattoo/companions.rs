use super::{Design, TattooZone};
use anyhow::{Context, Result, ensure};
use std::{collections::BTreeMap, fs::File, io::Read, path::Path};

const FILE: &str = "vcloth-tattoo-configs.json";
const LIMIT: u64 = 32 << 20;

pub(crate) fn archive_metadata(name: &str) -> bool {
    name == FILE
        || name == "tattoos_dump.json"
        || name
            .strip_prefix("tattoos_dump_")
            .and_then(|s| s.strip_suffix(".json"))
            .is_some_and(|s| {
                (1..=128).contains(&s.len())
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            })
        || super::Outputs::FILES
            .iter()
            .any(|(file, _)| name.eq_ignore_ascii_case(file))
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Entry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    formats: Option<super::Outputs>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    shop: bool,
    collection: String,
    preset: String,
    female: bool,
    zone: TattooZone,
    cost: u32,
    labels: crate::catalog::Labels,
}

pub(super) fn settings(
    designs: &[Design],
    outputs: &super::Outputs,
) -> Result<Option<(&'static str, String)>> {
    let mut entries = Vec::new();
    for spec in designs
        .iter()
        .map(|d| &d.spec)
        .filter(|s| s.configs_only || (s.shop && s.companion_formats.is_some()))
    {
        let (collection, preset) = spec.identity();
        entries.push(Entry {
            shop: spec.shop,
            formats: spec
                .companion_formats
                .as_ref()
                .map(|set| super::Outputs(&set.0 & &outputs.0)),
            collection,
            preset,
            female: spec.female,
            zone: spec.zone,
            cost: spec.cost,
            labels: spec.labels.clone(),
        });
    }
    if entries.is_empty() {
        return Ok(None);
    }
    let json = serde_json::to_string_pretty(&entries)?;
    ensure!(
        json.len() <= LIMIT as usize,
        "Tattoo settings exceed 32 MiB"
    );
    Ok(Some((FILE, json)))
}

pub(crate) fn recover_companions(root: &Path, designs: &mut [Design], warnings: &mut Vec<String>) {
    if let Err(error) = restore(&root.join(FILE), designs) {
        warnings.push(format!("Skipped {FILE}. {error:#}"));
    }
}

fn restore(path: &Path, designs: &mut [Design]) -> Result<()> {
    let Some(meta) = crate::project::store::unlinked(path)? else {
        return Ok(());
    };
    ensure!(
        meta.is_file() && meta.len() <= LIMIT,
        "Expected a JSON file up to 32 MiB"
    );
    let mut bytes = Vec::new();
    File::open(path)?.take(LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= LIMIT as usize, "Oversized file");
    let entries: Vec<Entry> = serde_json::from_slice(&bytes)?;
    let mut targets = BTreeMap::new();
    for (i, design) in designs.iter().enumerate() {
        ensure!(
            targets.insert(design.spec.identity(), i).is_none(),
            "Ambiguous tattoo preset"
        );
    }
    // Validate the whole file before changing any imported design.
    let mut changes = Vec::new();
    for entry in entries {
        let i = targets
            .remove(&(entry.collection, entry.preset))
            .context("Unknown or repeated preset")?;
        let spec = &designs[i].spec;
        ensure!(
            !spec.badge
                && spec.shop == entry.shop
                && spec.female == entry.female
                && spec.zone == entry.zone,
            "Tattoo metadata mismatch for {}",
            spec.name
        );
        crate::catalog::validate(&entry.labels)?;
        changes.push((i, entry.cost, entry.labels, entry.formats));
    }
    for (i, cost, labels, formats) in changes {
        let spec = &mut designs[i].spec;
        spec.companion_formats = formats;
        spec.labels = labels;
        if !spec.shop {
            spec.configs_only = true;
            spec.cost = cost;
        }
    }
    Ok(())
}
