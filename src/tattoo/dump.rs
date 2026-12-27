use super::{Design, TattooSpec, shop_placement};
use crate::{pack::hash, project::store::unlinked};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

#[test]
fn multiple_collections_keep_xml_placement_and_ignore_stale_hashes() -> Result<()> {
    let root = tempfile::tempdir()?;
    let mut designs = ["alpha", "beta"].map(|collection| Design {
        png: String::new(),
        template: String::new(),
        entry: 0,
        spec: TattooSpec {
            collection: Some(collection.into()),
            name: "rose".into(),
            facing: Some("TATTOO_BACK".into()),
            ..Default::default()
        },
    });
    write_dump(&designs, root.path())?;
    let path = root.path().join("tattoos_dump_beta.json");
    let mut value: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
    value["Overlays"][0]["OverlayHash"] = serde_json::json!(0);
    fs::write(path, serde_json::to_vec(&value)?)?;
    designs[0].spec.facing = Some("TATTOO_LEFT".into());
    designs[1].spec.facing = None;
    let mut warnings = Vec::new();
    assert!(recover_selected_dump(
        &mut designs,
        root.path(),
        &mut warnings,
        &[]
    ));
    assert_eq!(warnings.len(), 1);
    assert_eq!(designs[0].spec.facing.as_deref(), Some("TATTOO_LEFT"));
    assert!(designs[1].spec.facing.is_none());
    assert!(designs[1].spec.source_preset.is_none());
    Ok(())
}
use std::{collections::BTreeMap, fs, io::Read, path::Path};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Collection {
    collection_name: String,
    collection_hash: u32,
    overlays: Vec<Overlay>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Overlay {
    overlay_name: String,
    overlay_hash: u32,
    gender: String,
    #[serde(rename = "Type")]
    kind: String,
    zone_name: String,
    facing: String,
    update_group: String,
}

impl From<&TattooSpec> for Overlay {
    fn from(s: &TattooSpec) -> Self {
        let (facing, group) = shop_placement(s);
        let name = s
            .source_preset
            .as_deref()
            .filter(|n| n.eq_ignore_ascii_case(s.name.trim()))
            .unwrap_or(s.name.trim());
        Self {
            overlay_name: name.into(),
            overlay_hash: hash(&name.to_ascii_lowercase()),
            gender: if s.female {
                "GENDER_FEMALE"
            } else {
                "GENDER_MALE"
            }
            .into(),
            kind: if s.badge { "TYPE_BADGE" } else { "TYPE_TATTOO" }.into(),
            zone_name: s.zone.game_name().into(),
            facing,
            update_group: group.into(),
        }
    }
}

fn filename(collection: &str, multiple: bool) -> String {
    if multiple {
        format!("tattoos_dump_{collection}.json")
    } else {
        "tattoos_dump.json".into()
    }
}

pub(crate) fn write_dump(designs: &[Design], folder: &Path) -> Result<()> {
    let mut groups = BTreeMap::<String, Vec<Overlay>>::new();
    for d in designs {
        groups
            .entry(d.spec.checked_collection()?.to_ascii_lowercase())
            .or_default()
            .push((&d.spec).into());
    }
    let multiple = groups.len() > 1;
    for (name, mut overlays) in groups {
        overlays.sort_by(|a, b| a.overlay_name.cmp(&b.overlay_name));
        let path = folder.join(filename(&name, multiple));
        let data = Collection {
            collection_hash: hash(&name),
            collection_name: name,
            overlays,
        };
        fs::write(path, serde_json::to_vec_pretty(&data)?)?;
    }
    Ok(())
}

fn read_dump(
    path: &Path,
    collection: &str,
    rows: &BTreeMap<String, usize>,
    designs: &mut [Design],
    source: &[TattooSpec],
) -> Result<bool> {
    let Some(meta) = unlinked(path)? else {
        return Ok(false);
    };
    const LIMIT: u64 = 32 * 1024 * 1024;
    ensure!(
        meta.is_file() && meta.len() <= LIMIT,
        "Expected a JSON file up to 32 MiB"
    );
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= LIMIT as usize, "Oversized file");
    let data: Collection = serde_json::from_slice(&bytes)?;
    ensure!(
        data.collection_name.eq_ignore_ascii_case(collection)
            && data.collection_hash == hash(collection),
        "Collection mismatch"
    );
    let full = data.overlays.len() != rows.len();
    let mut unselected = BTreeMap::new();
    if full {
        let mut names = std::collections::BTreeSet::new();
        for spec in source {
            let (group, name) = spec.identity();
            if group != collection {
                continue;
            }
            ensure!(names.insert(name.clone()), "Duplicate source preset");
            if !rows.contains_key(&name) {
                unselected.insert(name, spec);
            }
        }
        ensure!(
            data.overlays.len() == rows.len() + unselected.len(),
            "Overlay count mismatch"
        );
    }
    let mut changes = BTreeMap::new();
    for entry in data.overlays {
        let name = entry.overlay_name.to_ascii_lowercase();
        let index = rows.get(&name).copied();
        let spec = match index {
            Some(i) => &designs[i].spec,
            None => unselected
                .remove(&name)
                .context("Unknown or repeated preset")?,
        };
        let expected = Overlay::from(spec);
        ensure!(
            entry.overlay_hash == expected.overlay_hash
                && entry.gender == expected.gender
                && entry.kind == expected.kind
                && entry.zone_name == expected.zone_name,
            "Preset mismatch for {}",
            expected.overlay_name
        );
        ensure!(
            entry.facing.starts_with("TATTOO_")
                && [&entry.facing, &entry.update_group]
                    .iter()
                    .all(|s| s.len() <= 128
                        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')),
            "Invalid placement"
        );
        if let Some(index) = index {
            ensure!(changes.insert(index, entry).is_none(), "Duplicate preset");
        }
    }
    // Apply only after the whole collection has matched the resource XML.
    for (index, entry) in changes {
        let spec = &mut designs[index].spec;
        spec.source_preset = Some(entry.overlay_name);
        spec.facing.get_or_insert(entry.facing);
        spec.update_group.get_or_insert(entry.update_group);
    }
    Ok(true)
}

pub(crate) fn recover_selected_dump(
    designs: &mut [Design],
    folder: &Path,
    warnings: &mut Vec<String>,
    source: &[TattooSpec],
) -> bool {
    let mut groups = BTreeMap::<String, BTreeMap<String, usize>>::new();
    for (index, d) in designs.iter().enumerate() {
        if d.spec.checked_collection().is_err() {
            continue;
        }
        let (collection, name) = d.spec.identity();
        groups.entry(collection).or_default().insert(name, index);
    }
    let multiple = groups.len() > 1;
    let mut restored = false;
    for (collection, rows) in groups {
        let name = filename(&collection, multiple);
        match read_dump(&folder.join(&name), &collection, &rows, designs, source) {
            Ok(found) => restored |= found,
            Err(error) => warnings.push(format!("Skipped {name}. {error}")),
        }
    }
    restored
}
