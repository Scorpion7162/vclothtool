use crate::{
    audit::Finding,
    pack::{export_parts, impact::ExportIds},
    project::Project,
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

type Drawables = BTreeMap<(String, usize), (usize, usize)>;
type Collections = BTreeMap<(String, String), Drawables>;

fn inventory(p: &Project, name: &str) -> anyhow::Result<Collections> {
    let (build, indices) = p.fivem_build_plan()?;
    let ids = ExportIds::default();
    let mut result = Collections::new();
    for (row, part) in export_parts(&build.items) {
        crate::progress::checkpoint()?;
        let index = indices.as_ref().map_or(row, |map| map[row]);
        let item = &p.items[index];
        let (collection, id) = if p.addon {
            let base = p.layout().collection(name, &item.gender, 0);
            let Some((collection, id, _)) = ids.lookup(&build.items, row, part * 26, true, &base)
            else {
                continue;
            };
            (collection, id)
        } else {
            // Replacement models are exported even when texture A is absent.
            if part != 0 {
                break;
            }
            ("Replacement".into(), item.index as usize)
        };
        result
            .entry((item.gender.clone(), collection))
            .or_default()
            .insert((item.slot.clone(), id), (index, part * 26));
    }
    Ok(result)
}

// An inventory only depends on the document revision and resource name.
// Share it between validation workers without retaining the full document.
#[derive(Clone)]
pub(super) struct Inventory {
    path: PathBuf,
    revision: u64,
    rows: Arc<OnceLock<anyhow::Result<Collections>>>,
}

impl Inventory {
    pub(super) fn new(path: &Path, revision: u64) -> Self {
        Self {
            path: path.to_owned(),
            revision,
            rows: Default::default(),
        }
    }

    pub(super) fn matches(&self, path: &Path, revision: u64) -> bool {
        self.revision == revision && self.path == path
    }

    pub(super) fn ready(&self) -> bool {
        self.rows.get().is_some()
    }

    pub(super) fn prepare(&self, project: &Project) -> anyhow::Result<()> {
        if !self.ready() {
            let name = self.path.file_stem().unwrap_or_default().to_string_lossy();
            let computed = inventory(project, &name);
            // Never publish a cancelled computation as a permanent tab error.
            crate::progress::checkpoint()?;
            let _ = self.rows.set(computed);
        }
        Ok(())
    }
}

pub(super) fn conflicts<'a>(
    active: &Project,
    name: &str,
    tabs: impl Iterator<Item = (&'a Project, &'a Path)>,
) -> Vec<Finding> {
    let inventories = tabs
        .filter(|(other, _)| other.addon == active.addon && !other.items.is_empty())
        .map(|(other, path)| {
            let tab = Inventory::new(path, 0);
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            let _ = tab.rows.set(inventory(other, &name));
            tab
        });
    compare(active, name, inventories)
}

pub(super) fn compare(
    active: &Project,
    name: &str,
    tabs: impl IntoIterator<Item = Inventory>,
) -> Vec<Finding> {
    let mut reports = Vec::new();
    let mut current = None;
    let skipped = |project: &str, error: &anyhow::Error| Finding {
        project_level: true,
        alternate: None,
        item: 0,
        variation: None,
        asset: project.to_owned(),
        fatal: false,
        detail: format!("Could not check tab conflicts for {project} · {error}"),
    };
    for other in tabs {
        let path = &other.path;
        let ours = match current.get_or_insert_with(|| inventory(active, name)) {
            Ok(ours) => ours,
            Err(error) => {
                reports.push(skipped(name, error));
                break;
            }
        };
        let other_rows = match other.rows.get().expect("Prepared tab inventory") {
            Ok(rows) => rows,
            Err(error) => {
                reports.push(skipped(&path.to_string_lossy(), error));
                continue;
            }
        };
        for (key @ (gender, collection), rows) in other_rows {
            let Some(local) = ours.get(key) else {
                continue;
            };
            // Both maps use the same ordering, so probing from the smaller
            // tab preserves the first collision and the exact count.
            let (small, large) = if rows.len() <= local.len() {
                (rows, local)
            } else {
                (local, rows)
            };
            let mut shared = small.keys().filter(|key| large.contains_key(*key));
            let (index, variation, issue) = if let Some(key @ (slot, id)) = shared.next() {
                let (index, variation) = local[key];
                let count = shared.count() + 1;
                (
                    index,
                    variation,
                    format!(
                        "{count} shared drawable ID{} including {slot} {id:03}",
                        if count == 1 { "" } else { "s" }
                    ),
                )
            } else if active.addon {
                // Even disjoint slots write the same collection YMT.
                let Some(&(index, variation)) = local.values().next() else {
                    continue;
                };
                (
                    index,
                    variation,
                    "both projects write the same collection YMT".to_owned(),
                )
            } else {
                continue;
            };
            let item = &active.items[index];
            let remedy = if active.addon {
                "Use distinct collection names."
            } else {
                "Check replacement IDs."
            };
            reports.push(Finding {
                project_level: false,
                alternate: None,
                item: index,
                variation: (variation > 0).then_some(variation),
                asset: item.model.clone(),
                fatal: false,
                detail: format!(
                    "Open tab conflict · {gender} {collection} · {issue}. {remedy} Other project · {}",
                    path.display()
                ),
            });
        }
    }
    reports
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::Item;
    fn pack(addon: bool, slot: &str, gender: &str, index: u32) -> Project {
        Project {
            addon,
            items: vec![Item {
                slot: slot.into(),
                gender: gender.into(),
                index,
                ..Default::default()
            }],
            ..Default::default()
        }
    }
    fn check(a: &Project, b: &Project) -> Vec<Finding> {
        conflicts(
            a,
            "wardrobe",
            std::iter::once((b, Path::new("other.vcloth"))),
        )
    }
    #[test]
    fn collections_respect_gender_overrides_and_shared_metadata() {
        let a = pack(true, "feet", "female", 43);
        let mut b = pack(true, "jbib", "female", 43);
        assert!(check(&a, &b).is_empty());
        b.female_collection_name = "WARDROBE".into();
        assert!(check(&a, &b)[0].detail.contains("YMT"));
        b.items[0].slot = "feet".into();
        let found = check(&a, &b);
        assert!(found[0].detail.contains("feet 000") && !found[0].fatal);
        assert!(found[0].detail.ends_with("other.vcloth"));
        b.items[0].collection = "custom".into();
        assert!(check(&a, &b).is_empty());
        b.items[0].gender = "male".into();
        b.items[0].collection = "wardrobe".into();
        assert!(check(&a, &b).is_empty());
    }
    #[test]
    fn replacement_checks_exact_source_ids_and_slots() {
        let a = pack(false, "jbib", "male", 42);
        let mut b = pack(false, "jbib", "male", 41);
        assert!(check(&a, &b).is_empty());
        b.items[0].index = 42;
        assert!(check(&a, &b)[0].detail.contains("jbib 042"));
        b.items[0].slot = "feet".into();
        assert!(check(&a, &b).is_empty());
        b.addon = true;
        assert!(check(&a, &b).is_empty());
    }
    #[test]
    fn smaller_tab_reports_its_own_row_in_sorted_collision_order() {
        let mut a = pack(false, "jbib", "male", 42);
        a.items.push(pack(false, "jbib", "male", 2).items.remove(0));
        let mut b = pack(false, "jbib", "male", 2);
        b.items.push(pack(false, "jbib", "male", 7).items.remove(0));
        b.items
            .push(pack(false, "jbib", "male", 42).items.remove(0));
        for (found, row) in [(check(&a, &b), 1), (check(&b, &a), 0)] {
            assert_eq!(found[0].item, row);
            assert!(
                found[0]
                    .detail
                    .contains("2 shared drawable IDs including jbib 002")
            );
        }
    }

    #[test]
    fn replacement_model_conflicts_even_when_texture_a_is_missing() {
        let mut sparse = pack(false, "jbib", "male", 42);
        sparse.items[0].textures = vec!["blank.ytd".into(), "b.ytd".into()];
        sparse.items[0].texture_gaps.insert(0);
        sparse.items[0].reserved_textures.insert(0);
        let model_only = pack(false, "jbib", "male", 42);
        for found in [check(&sparse, &model_only), check(&model_only, &sparse)] {
            assert_eq!(found.len(), 1);
            assert!(found[0].detail.contains("jbib 042"));
            assert_eq!(found[0].variation, None);
        }
    }
    #[test]
    fn tag_rules_remap_conflicts_to_the_original_garment_in_both_tabs() {
        let mut a = pack(true, "jbib", "male", 0);
        a.items.push(a.items[0].clone());
        a.items[0].tags.push("skip".into());
        a.items[1].model = "kept.ydd".into();
        a.items[1].textures = vec!["tex.ytd".into(); 27];
        a.items[1].tags.push("blank".into());
        a.remove_from_build_tags.push("skip".into());
        a.keep_empty_slot_tags.push("blank".into());
        let mut b = pack(true, "jbib", "male", 0);
        b.collection_name = "wardrobe".into();
        b.items.resize(2, b.items[0].clone());
        let found = check(&a, &b);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].item, 1);
        assert_eq!(found[0].asset, "kept.ydd");
        assert!(
            found[0]
                .detail
                .contains("1 shared drawable ID including jbib 000")
        );
        b.remove_from_build_tags.push("skip".into());
        for item in &mut b.items {
            item.tags.push("skip".into());
        }
        assert!(check(&a, &b).is_empty());
    }
    #[test]
    fn overflow_collision_points_to_original_variation() {
        let mut a = pack(true, "jbib", "male", 0);
        a.items.resize(128, a.items[0].clone());
        a.items[127].textures = vec!["tex.ytd".into(); 28];
        let mut b = pack(true, "jbib", "male", 0);
        b.items[0].collection = "wardrobe_02".into();
        let findings = check(&a, &b);
        assert_eq!((findings[0].item, findings[0].variation), (127, Some(26)));
    }
}
