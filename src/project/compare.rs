use crate::project;
use anyhow::{Context, Result};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    path::{Path, PathBuf},
};

fn asset_digest(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    crate::progress::copy(fs::File::open(path)?, &mut hash)?;
    Ok(format!("sha256:{:x}", hash.finalize()))
}

fn cached_digest<'a>(name: &str, hashes: &'a mut HashMap<PathBuf, String>) -> Result<&'a str> {
    crate::progress::checkpoint()?;
    let path = Path::new(name);
    // Millions of unique texture paths would otherwise outlive their page.
    if !hashes.contains_key(path) {
        let digest = asset_digest(path).with_context(|| format!("Asset {name}"))?;
        if hashes.len() >= 8192 {
            hashes.clear();
        }
        hashes.insert(path.to_owned(), digest);
    }
    Ok(&hashes[path])
}

fn normalized(
    mut p: project::Project,
    hashes: &mut HashMap<PathBuf, String>,
) -> Result<project::Project> {
    for name in p.asset_paths_mut() {
        let hash = cached_digest(name, hashes)?;
        name.clear();
        name.push_str(hash);
    }
    Ok(p)
}

#[derive(Clone, Copy, serde::Serialize, PartialEq, Eq, Hash)]
pub(crate) struct Positions {
    pub before_index: Option<usize>,
    pub after_index: Option<usize>,
}

#[derive(serde::Serialize)]
pub(crate) struct Change {
    #[serde(flatten)]
    pub positions: Option<Positions>,
    pub path: String,
    pub before: Value,
    pub after: Value,
}

#[derive(Default)]
struct Page {
    positions: Option<Positions>,
    offset: u64,
    limit: u64,
    total: u64,
    entries: Vec<Change>,
}

fn diff(out: &mut Page, path: &str, a: &Value, b: &Value) {
    if a == b {
        return;
    }
    match (a, b) {
        (Value::Object(left), Value::Object(right)) => {
            for key in left.keys().chain(right.keys()).collect::<BTreeSet<_>>() {
                let escaped = key.replace('~', "~0").replace('/', "~1");
                diff(out, &format!("{path}/{escaped}"), &a[key], &b[key]);
            }
        }
        (Value::Array(left), Value::Array(right)) => {
            for i in 0..left.len().max(right.len()) {
                diff(out, &format!("{path}/{i}"), &a[i], &b[i]);
            }
        }
        _ => {
            if out.total >= out.offset && (out.entries.len() as u64) < out.limit {
                out.entries.push(Change {
                    positions: out.positions,
                    path: path.to_owned(),
                    before: a.clone(),
                    after: b.clone(),
                });
            }
            out.total += 1;
        }
    }
}

// Stable queues keep duplicate models deterministic. Consume exact matches
// before relaxing the ID so an earlier renamed item cannot steal a later match.
fn pair_by<K: Eq + std::hash::Hash>(
    left: &mut [Option<usize>],
    used: &mut [bool],
    key: impl Fn(bool, usize) -> K,
) {
    let mut available = HashMap::<K, Vec<usize>>::new();
    for j in (0..used.len()).rev() {
        if !used[j] {
            available.entry(key(true, j)).or_default().push(j);
        }
    }
    for (i, dest) in left.iter_mut().enumerate() {
        if dest.is_none()
            && let Some(j) = available.get_mut(&key(false, i)).and_then(Vec::pop)
        {
            *dest = Some(j);
            used[j] = true;
        }
    }
}

fn garments(
    out: &mut Page,
    a: &project::Project,
    b: &project::Project,
    hashes: &mut HashMap<PathBuf, String>,
) -> Result<()> {
    let mut models = HashMap::new();
    for item in a.items.iter().chain(&b.items) {
        crate::progress::checkpoint()?;
        if let std::collections::hash_map::Entry::Vacant(entry) = models.entry(item.model.as_str())
        {
            entry.insert(asset_digest(Path::new(&item.model))?);
        }
    }
    let item = |right: bool, i: usize| if right { &b.items[i] } else { &a.items[i] };
    let model = |right, i| models[item(right, i).model.as_str()].as_str();
    let id = |right, i| {
        let row = item(right, i);
        (&row.gender, &row.slot, &row.collection, row.index)
    };
    let mut paired = vec![None; a.items.len()];
    let mut used = vec![false; b.items.len()];
    pair_by(&mut paired, &mut used, |r, i| (model(r, i), id(r, i)));
    pair_by(&mut paired, &mut used, |r, i| {
        (&item(r, i).gender, model(r, i))
    });
    // A model replaced in the same clothing slot remains a model edit.
    pair_by(&mut paired, &mut used, id);
    let pairs = paired
        .into_iter()
        .enumerate()
        .map(|(i, j)| (Some(i), j))
        .chain(
            used.into_iter()
                .enumerate()
                .filter_map(|(j, used)| (!used).then_some((None, Some(j)))),
        );
    for (before_index, after_index) in pairs {
        crate::progress::checkpoint()?;
        let index = before_index.or(after_index).unwrap();
        let path = format!("/items/{index}");
        out.positions = (before_index != after_index).then_some(Positions {
            before_index,
            after_index,
        });
        if let (Some(i), Some(j)) = (before_index, after_index)
            && i != j
        {
            diff(out, &format!("{path}/@position"), &json!(i), &json!(j));
        }
        // The model was checked above. Still read all other assets so an
        // unchanged row cannot hide a missing texture or custom mask.
        if let (Some(i), Some(j)) = (before_index, after_index)
            && a.items[i] == b.items[j]
        {
            for name in project::item_asset_paths(&a.items[i]).skip(1) {
                cached_digest(name, hashes)?;
            }
            continue;
        }
        let mut record = |right: bool, idx: Option<usize>| -> Result<Value> {
            let Some(i) = idx else { return Ok(Value::Null) };
            let mut row = item(right, i).clone();
            row.model = model(right, i).to_owned();
            for name in project::item_paths(&mut row).skip(1) {
                let digest = cached_digest(name, hashes)?;
                name.clear();
                name.push_str(digest);
            }
            Ok(serde_json::to_value(row)?)
        };
        diff(
            out,
            &path,
            &record(false, before_index)?,
            &record(true, after_index)?,
        );
    }
    out.positions = None;
    Ok(())
}

pub(crate) fn page(
    a: &project::Project,
    b: &project::Project,
    offset: u64,
    limit: u64,
) -> Result<(u64, Vec<Value>)> {
    let (total, entries) = collect(a, b, offset, limit)?;
    Ok((total, entries.into_iter().map(|row| json!(row)).collect()))
}

pub(crate) fn collect(
    a: &project::Project,
    b: &project::Project,
    offset: u64,
    limit: u64,
) -> Result<(u64, Vec<Change>)> {
    let mut out = Page {
        offset,
        limit,
        ..Default::default()
    };
    let mut hashes = HashMap::new();
    // Validate both projects once. Normalize a single record at a time so
    // even a page near the end needs only one pair of JSON records.
    a.validate_metadata()?;
    b.validate_metadata()?;
    diff(&mut out, "/addon", &json!(a.addon), &json!(b.addon));
    diff(&mut out, "/camera", &json!(a.camera), &json!(b.camera));
    diff(
        &mut out,
        "/catalog_tags",
        &json!(a.catalog_tags),
        &json!(b.catalog_tags),
    );
    diff(
        &mut out,
        "/catalog_groups",
        &json!(a.catalog_groups),
        &json!(b.catalog_groups),
    );
    diff(
        &mut out,
        "/remove_from_build_tags",
        &json!(a.remove_from_build_tags),
        &json!(b.remove_from_build_tags),
    );
    diff(
        &mut out,
        "/keep_empty_slot_tags",
        &json!(a.keep_empty_slot_tags),
        &json!(b.keep_empty_slot_tags),
    );
    diff(
        &mut out,
        "/metadata_tag_rules",
        &json!(a.metadata_tag_rules),
        &json!(b.metadata_tag_rules),
    );
    diff(&mut out, "/details", &json!(a.details), &json!(b.details));
    diff(&mut out, "/female", &json!(a.female), &json!(b.female));
    macro_rules! collection {
        ($field:ident) => {{
            for i in 0..a.$field.len().max(b.$field.len()) {
                crate::progress::checkpoint()?;
                let mut record = |p: &project::Project| -> Result<Value> {
                    let Some(row) = p.$field.get(i) else {
                        return Ok(Value::Null);
                    };
                    let one = project::Project {
                        $field: vec![row.clone()],
                        ..Default::default()
                    };
                    let mapped = normalized(one, &mut hashes)?;
                    Ok(serde_json::to_value(&mapped.$field[0])?)
                };
                diff(
                    &mut out,
                    &format!("/{}/{}", stringify!($field), i),
                    &record(a)?,
                    &record(b)?,
                );
            }
        }};
    }
    garments(&mut out, a, b, &mut hashes)?;
    collection!(tattoos);
    collection!(zone_meshes);
    let mut makeup = |p: &project::Project| -> Result<Value> {
        let one = project::Project {
            makeup: p.makeup.clone(),
            ..Default::default()
        };
        Ok(serde_json::to_value(normalized(one, &mut hashes)?.makeup)?)
    };
    let left = makeup(a)?;
    let right = makeup(b)?;
    diff(&mut out, "/makeup", &left, &right);
    diff(
        &mut out,
        "/texture_limit",
        &json!(a.texture_limit),
        &json!(b.texture_limit),
    );
    diff(
        &mut out,
        "/map_limits",
        &json!(a.map_limits),
        &json!(b.map_limits),
    );
    // Append settings so existing asset diff pagination keeps its order.
    diff(
        &mut out,
        "/mute_ytd_advice",
        &json!(a.mute_ytd_advice),
        &json!(b.mute_ytd_advice),
    );
    diff(
        &mut out,
        "/mute_embedded_advice",
        &json!(a.mute_embedded_advice),
        &json!(b.mute_embedded_advice),
    );
    diff(
        &mut out,
        "/disable_draft_autosave",
        &json!(a.disable_draft_autosave),
        &json!(b.disable_draft_autosave),
    );
    diff(
        &mut out,
        "/auto_compress_imports",
        &json!(a.auto_compress_imports),
        &json!(b.auto_compress_imports),
    );
    diff(
        &mut out,
        "/review_duplicates",
        &json!(a.review_duplicates),
        &json!(b.review_duplicates),
    );
    diff(
        &mut out,
        "/fill_reserved_ids",
        &json!(a.fill_reserved_ids),
        &json!(b.fill_reserved_ids),
    );
    diff(
        &mut out,
        "/keep_ids_on_remove",
        &json!(a.keep_ids_on_remove),
        &json!(b.keep_ids_on_remove),
    );
    diff(
        &mut out,
        "/link_assets",
        &json!(a.link_assets),
        &json!(b.link_assets),
    );
    diff(
        &mut out,
        "/category_folders",
        &json!(a.category_folders),
        &json!(b.category_folders),
    );
    diff(
        &mut out,
        "/clothes_dump",
        &json!(a.clothes_dump),
        &json!(b.clothes_dump),
    );
    diff(
        &mut out,
        "/tattoos_dump",
        &json!(a.tattoos_dump),
        &json!(b.tattoos_dump),
    );
    diff(
        &mut out,
        "/tattoo_outputs",
        &json!(a.tattoo_outputs),
        &json!(b.tattoo_outputs),
    );
    diff(
        &mut out,
        "/group_folders",
        &json!(a.group_folders),
        &json!(b.group_folders),
    );
    diff(
        &mut out,
        "/collection_name",
        &json!(a.collection_name),
        &json!(b.collection_name),
    );
    diff(
        &mut out,
        "/female_collection_name",
        &json!(a.female_collection_name),
        &json!(b.female_collection_name),
    );
    diff(
        &mut out,
        "/single_player_order",
        &json!(a.single_player_order),
        &json!(b.single_player_order),
    );
    diff(
        &mut out,
        "/detail_views",
        &json!(a.detail_views),
        &json!(b.detail_views),
    );
    diff(
        &mut out,
        "/resource_size_cap_bytes",
        &json!(a.resource_size_cap_bytes),
        &json!(b.resource_size_cap_bytes),
    );
    Ok((out.total, out.entries))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unchanged_items_still_check_all_custom_mask_files() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("shirt.ydd");
        fs::write(&model, b"model")?;
        let path = model.display().to_string();
        let texture = dir.path().join("mask.ytd");
        let mut p = project::Project::default();
        p.items.push(crate::pack::Item {
            model: path.clone(),
            textures: vec![path.clone()],
            physics: Some(path.clone()),
            alternates: vec![path.clone()],
            first_person_mask: Some(crate::pack::FirstPersonMask {
                model: "mask".into(),
                offset: [0.; 3],
                custom: Some(crate::pack::FirstPersonMaskAssets {
                    drawable: path.clone(),
                    archetypes: path,
                    texture: Some(texture.display().to_string()),
                }),
            }),
            ..Default::default()
        });
        let names = p.asset_paths().cloned().collect::<Vec<_>>();
        assert_eq!(names, p.asset_paths_mut().map(|s| s.clone()).collect::<Vec<_>>());
        assert!(collect(&p, &p, 0, 1).is_err());
        fs::write(texture, b"texture")?;
        assert_eq!(collect(&p, &p, 0, 1)?.0, 0);
        Ok(())
    }

    #[test]
    fn detail_views_and_resource_cap_are_reported_on_their_own() -> Result<()> {
        let original = project::Project::default();
        let mut edited = original.clone();
        let view = project::SavedCamera {
            garment_focus: false,
            angles_zoom: [0., 0., 1.],
            pan: [0.25, 0.],
        };
        edited.detail_views[1] = Some(view);
        let (total, changes) = collect(&original, &edited, 0, 1)?;
        assert_eq!(total, 1);
        assert_eq!(changes[0].path, "/detail_views/1");
        assert_eq!(changes[0].before, Value::Null);
        assert_eq!(changes[0].after, json!(view));

        let mut capped = edited.clone();
        capped.resource_size_cap_bytes = Some(123_456);
        let (total, rows) = page(&edited, &capped, 0, 1)?;
        assert_eq!(total, 1);
        assert_eq!(rows[0]["path"], "/resource_size_cap_bytes");
        assert_eq!(rows[0]["before"], Value::Null);
        assert_eq!(rows[0]["after"], 123_456);
        assert_eq!(page(&original, &capped, 1, 1)?, (2, rows));
        Ok(())
    }

    #[test]
    fn identical_model_bytes_on_different_genders_are_separate_records() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("shirt.ydd");
        fs::write(&path, b"same model")?;
        let mut left = project::Project::default();
        left.items.push(crate::pack::Item {
            model: path.display().to_string(),
            gender: "female".into(),
            slot: "jbib".into(),
            ..Default::default()
        });
        let mut right = left.clone();
        right.items[0].gender = "male".into();
        let (count, rows) = page(&left, &right, 0, 20)?;
        assert_eq!(count, 2);
        assert_eq!(rows[0]["before"]["gender"], "female");
        assert!(rows[0]["after"].is_null());
        assert!(rows[1]["before"].is_null());
        assert_eq!(rows[1]["after"]["gender"], "male");
        Ok(())
    }

    #[test]
    fn reordered_models_match_across_renames_and_changed_ids() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let item = |name: &str, bytes: &str, index| -> Result<crate::pack::Item> {
            let path = dir.path().join(name);
            fs::write(&path, bytes)?;
            Ok(crate::pack::Item {
                model: path.to_str().unwrap().into(),
                index,
                ..Default::default()
            })
        };
        let a = project::Project {
            items: vec![
                item("a.ydd", "a", 0)?,
                item("b.ydd", "b", 1)?,
                item("c.ydd", "c", 2)?,
            ],
            ..Default::default()
        };
        let b = project::Project {
            items: vec![
                item("b2.ydd", "b", 0)?,
                item("a2.ydd", "a", 1)?,
                item("d.ydd", "d", 3)?,
            ],
            ..Default::default()
        };
        let (count, rows) = page(&a, &b, 0, 20)?;
        assert_eq!(count, 6, "{rows:?}");
        assert_eq!(rows[0]["path"], "/items/0/@position");
        assert_eq!(rows[1]["path"], "/items/0/index");
        assert_eq!(rows[1]["after_index"], 1);
        assert_eq!(rows[2]["after_index"], 0);
        assert_eq!(rows[4]["before_index"], 2);
        assert_eq!(rows[4]["after_index"], Value::Null);
        assert_eq!(rows[5]["before_index"], Value::Null);
        assert_eq!(rows[5]["after_index"], 2);
        assert_eq!(page(&a, &b, 3, 2)?.1, rows[3..5]);
        Ok(())
    }

    #[test]
    fn settings_are_compared_even_when_defaults_are_omitted_by_serde() -> Result<()> {
        let left = project::Project::default();
        let mut right = left.clone();
        right.review_duplicates = true;
        right.auto_compress_imports = true;
        right.fill_reserved_ids = true;
        right.keep_ids_on_remove = true;
        right.link_assets = true;
        right.category_folders = true;
        right.clothes_dump = true;
        right.tattoos_dump = true;
        right.tattoo_outputs = crate::tattoo::Outputs(Default::default());
        right.group_folders = true;
        right.collection_name = "male".into();
        right.female_collection_name = "female".into();
        right.single_player_order = Some(42);
        let (total, rows) = page(&left, &right, 0, u64::MAX)?;
        assert!(total >= 13);
        assert!(
            rows.iter()
                .any(|row| row["path"] == "/auto_compress_imports")
        );
        for prefix in [
            "/review_duplicates",
            "/fill_reserved_ids",
            "/keep_ids_on_remove",
            "/link_assets",
            "/category_folders",
            "/clothes_dump",
            "/tattoos_dump",
            "/tattoo_outputs",
            "/group_folders",
            "/collection_name",
            "/female_collection_name",
            "/single_player_order",
        ] {
            assert!(
                rows.iter()
                    .any(|row| row["path"].as_str().unwrap().starts_with(prefix)),
                "Missing setting {prefix}"
            );
        }
        let (paged_total, tail) = page(&left, &right, total - 1, 1)?;
        assert_eq!(paged_total, total);
        assert_eq!(tail, rows[rows.len() - 1..]);
        assert_eq!(page(&left, &left, 0, 10)?, (0, vec![]));
        Ok(())
    }

    #[test]
    fn late_page_keeps_item_and_field_order_and_counts_rest() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("jbib_000_u.ydd");
        fs::write(&model, b"model")?;
        let left = project::Project {
            items: vec![
                crate::pack::Item {
                    model: model.to_str().unwrap().to_owned(),
                    ..Default::default()
                };
                2000
            ],
            ..Default::default()
        };
        let mut right = left.clone();
        right.addon = !left.addon;
        for item in &mut right.items {
            item.index = 1;
            item.tags.push("new".into());
        }
        let (total, rows) = page(&left, &right, 3998, 2)?;
        assert_eq!(total, 4001);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["path"], "/items/1998/tags/0");
        assert_eq!(rows[1]["path"], "/items/1999/index");
        assert_eq!(page(&left, &right, u64::MAX, 1)?, (total, vec![]));
        Ok(())
    }
}
