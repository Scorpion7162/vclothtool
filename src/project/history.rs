//! Immutable garment records shared by adjacent undo and redo snapshots.
use super::{ManagedPaths, Project, item_paths};
use crate::pack::Item;
use std::{borrow::Borrow, collections::HashMap, sync::Arc};

pub(crate) struct Snapshot {
    pub metadata: Project,
    items: Vec<Arc<Item>>,
    // Current row -> corresponding row in this snapshot. Indices survive
    // managed saves that relocate either side of an optimisation.
    pub(crate) model_links: Vec<[usize; 2]>,
}

impl Snapshot {
    pub fn capture(p: &Project, previous: Option<&Self>) -> Self {
        let metadata = Project {
            catalog_tags: p.catalog_tags.clone(),
            remove_from_build_tags: p.remove_from_build_tags.clone(),
            keep_empty_slot_tags: p.keep_empty_slot_tags.clone(),
            metadata_tag_rules: p.metadata_tag_rules.clone(),
            catalog_groups: p.catalog_groups.clone(),
            resource_size_cap_bytes: p.resource_size_cap_bytes,
            items: Vec::new(),
            tattoos: p.tattoos.clone(),
            makeup: p.makeup.clone(),
            zone_meshes: p.zone_meshes.clone(),
            camera: p.camera,
            detail_views: p.detail_views,
            details: p.details.clone(),
            texture_limit: p.texture_limit,
            map_limits: p.map_limits,
            mute_ytd_advice: p.mute_ytd_advice,
            mute_embedded_advice: p.mute_embedded_advice,
            addon: p.addon,
            review_duplicates: p.review_duplicates,
            auto_compress_imports: p.auto_compress_imports,
            disable_draft_autosave: p.disable_draft_autosave,
            fill_reserved_ids: p.fill_reserved_ids,
            single_player_order: p.single_player_order,
            collection_name: p.collection_name.clone(),
            female_collection_name: p.female_collection_name.clone(),
            category_folders: p.category_folders,
            clothes_dump: p.clothes_dump,
            tattoo_outputs: p.tattoo_outputs.clone(),
            tattoos_dump: p.tattoos_dump,
            group_folders: p.group_folders,
            keep_ids_on_remove: p.keep_ids_on_remove,
            link_assets: p.link_assets,
            female: p.female,
        };
        Self::with_rows(metadata, p.items.iter(), previous, Item::clone)
    }

    // A decoded journal entry has no other owner. Move its new rows into
    // history instead of cloning every string in a newly opened project.
    pub(crate) fn from_owned(mut p: Project, previous: Option<&Self>) -> Self {
        let rows = std::mem::take(&mut p.items);
        Self::with_rows(p, rows, previous, std::convert::identity)
    }

    fn with_rows<T: Borrow<Item>>(
        metadata: Project,
        rows: impl IntoIterator<Item = T>,
        previous: Option<&Self>,
        into_item: impl Fn(T) -> Item,
    ) -> Self {
        // Build the index only if a removal or a reorder shifted positions.
        let prior = previous.map_or(&[][..], |s| s.items.as_slice());
        let mut moved = None;
        let items = rows
            .into_iter()
            .enumerate()
            .map(|(i, row)| {
                let item = row.borrow();
                let mut old = prior.get(i);
                if old.is_some_and(|candidate| candidate.model != item.model)
                    || (old.is_none() && moved.is_some())
                {
                    let models = moved.get_or_insert_with(|| {
                        prior
                            .iter()
                            .map(|v| (v.model.as_str(), v))
                            .collect::<HashMap<_, _>>()
                    });
                    old = models.get(item.model.as_str()).copied();
                }
                old.filter(|v| v.as_ref() == item)
                    .cloned()
                    .unwrap_or_else(|| Arc::new(into_item(row)))
            })
            .collect();
        Self {
            metadata,
            items,
            model_links: Vec::new(),
        }
    }

    pub(crate) fn garments(&self) -> impl ExactSizeIterator<Item = &Item> {
        self.items.iter().map(AsRef::as_ref)
    }
    // Visit the same paths as Project::map_assets without materialising a second
    // complete pack. Adjacent journal entries often share almost every row.
    pub(crate) fn visit_assets<'a>(
        &'a self,
        seen: &mut std::collections::HashSet<*const Item>,
        mut visit: impl FnMut(&'a str),
    ) {
        for path in self.metadata.asset_paths() {
            visit(path);
        }
        for item in self.garments() {
            if seen.insert(item) {
                for path in super::item_asset_paths(item) {
                    visit(path);
                }
            }
        }
    }

    pub(crate) fn materialize(&self) -> Project {
        let mut project = self.metadata.clone();
        project.items = self
            .items
            .iter()
            .map(|item| item.as_ref().clone())
            .collect();
        project
    }

    pub(crate) fn wardrobe_rows<'a>(
        &'a self,
        current: &'a Project,
    ) -> impl Iterator<Item = (&'a Item, &'a String)> {
        self.model_links
            .iter()
            .filter_map(|&[from, to]| Some((current.items.get(from)?, &self.items.get(to)?.model)))
    }

    #[cfg(test)]
    pub(crate) fn wardrobe_paths(&self, current: &Project) -> ManagedPaths {
        self.wardrobe_rows(current)
            .map(|(item, target)| (item.model.clone(), target.clone()))
            .collect()
    }

    pub fn exchange(self, current: &mut Project) -> Self {
        let mut opposite = Self::capture(current, Some(&self));
        opposite.model_links = self.model_links.into_iter().map(|[a, b]| [b, a]).collect();
        let old = std::mem::replace(current, self.metadata);
        let mut live = old.items.into_iter();
        current.items = self
            .items
            .into_iter()
            .map(|saved| match live.next() {
                Some(item) if &item == saved.as_ref() => item,
                _ => Arc::unwrap_or_clone(saved),
            })
            .collect();
        opposite
    }
}

// Rebind shared records once, even when many snapshots refer to them.
pub(crate) fn rebind<'a>(history: impl Iterator<Item = &'a mut Snapshot>, paths: &ManagedPaths) {
    if paths.iter().all(|(src, dest)| src == dest) {
        return;
    }
    let mut replacements = HashMap::new();
    for snapshot in history {
        snapshot.metadata.rebind(paths);
        for record in &mut snapshot.items {
            let key = Arc::as_ptr(record);
            let replacement = replacements.entry(key).or_insert_with(|| {
                let item = Arc::make_mut(record);
                for name in item_paths(item) {
                    if let Some(dest) = paths.get(name) {
                        name.clone_from(dest);
                    }
                }
                record.clone()
            });
            *record = replacement.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn journal_load_moves_new_strings_and_shares_rows_shifted_past_the_old_end() {
        let mut p = Project::default();
        p.items.push(Item {
            model: "old.ydd".into(),
            ..Default::default()
        });
        let first = Snapshot::capture(&p, None);
        p.items.insert(
            0,
            Item {
                model: "new.ydd".into(),
                ..Default::default()
            },
        );
        let owned = p.items[0].model.as_ptr();
        let second = Snapshot::from_owned(p, Some(&first));
        assert_eq!(second.items[0].model.as_ptr(), owned);
        assert!(Arc::ptr_eq(&first.items[0], &second.items[1]));
    }

    #[test]
    fn draft_shares_unchanged_rows_and_freezes_edits() {
        let mut p = Project {
            items: vec![Item::default(), Item::default()],
            ..Default::default()
        };
        p.items[0].model = "first.ydd".into();
        p.items[1].model = "second.ydd".into();
        let undo = Snapshot::capture(&p, None);
        p.items[1].textures.push("blue.ytd".into());
        let draft = Snapshot::capture(&p, Some(&undo));
        assert!(Arc::ptr_eq(&draft.items[0], &undo.items[0]));
        assert!(!Arc::ptr_eq(&draft.items[1], &undo.items[1]));
        let expected = serde_json::to_value(&p).unwrap();
        p.items[1].textures.clear();
        p.female = !p.female;
        assert_eq!(serde_json::to_value(draft.materialize()).unwrap(), expected);
    }

    #[test]
    fn hundred_thousand_garments_share_unchanged_rows_across_edits() {
        let mut p = Project {
            items: (0..100_000)
                .map(|i| Item {
                    model: format!("group/{i}.ydd"),
                    textures: (0..28).map(|v| format!("group/{i}/tex_{v}.ytd")).collect(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let mut history = Vec::new();
        for i in 0..5 {
            let snapshot = Snapshot::capture(&p, history.last());
            history.push(snapshot);
            p.items[99_999].index = i + 1;
        }
        for pair in history.windows(2) {
            assert_eq!(
                pair[0]
                    .items
                    .iter()
                    .zip(&pair[1].items)
                    .filter(|(a, b)| Arc::ptr_eq(a, b))
                    .count(),
                99_999
            );
        }
        let redo = history.pop().unwrap().exchange(&mut p);
        assert_eq!(p.items[99_999].index, 4);
        redo.exchange(&mut p);
        assert_eq!(p.items[99_999].index, 5);
        assert_eq!(p.items[99_999].textures[27], "group/99999/tex_27.ytd");
    }

    #[test]
    fn reordered_history_shares_assets_and_rebinds_both_directions() {
        let mut p = Project {
            items: (0..1000)
                .map(|i| Item {
                    model: format!("{i}.ydd"),
                    textures: vec!["old.ytd".into()],
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let first = Snapshot::capture(&p, None);
        p.items.reverse();
        p.items[5].tags.push("new".into());
        let second = Snapshot::capture(&p, Some(&first));
        assert!(Arc::ptr_eq(&first.items[0], &second.items[999]));
        assert!(!Arc::ptr_eq(&first.items[994], &second.items[5]));
        let mut stack = vec![first, second];
        rebind(
            stack.iter_mut(),
            &ManagedPaths::from([("old.ytd".into(), "saved.ytd".into())]),
        );
        assert!(Arc::ptr_eq(&stack[0].items[0], &stack[1].items[999]));
        p.items.clear();
        let _empty = stack.pop().unwrap().exchange(&mut p);
        assert_eq!(p.items[5].tags, ["new"]);
        let redo = stack.pop().unwrap().exchange(&mut p);
        assert!(p.items[994].tags.is_empty());
        assert_eq!(p.items[0].model, "0.ydd");
        redo.exchange(&mut p);
        assert_eq!(p.items[5].tags, ["new"]);
        assert!(p.items.iter().all(|item| item.textures == ["saved.ytd"]));
    }
}
