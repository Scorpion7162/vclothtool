use super::{Item, conditional_switches, export_parts, paginate};
use anyhow::{Result, ensure};
use std::collections::{BTreeMap, BTreeSet};

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct MergeGroup {
    pub(crate) version: u8,
    pub(crate) gender: String,
    pub(crate) slot: String,
    pub(crate) keep_before: usize,
    pub(crate) mappings: Vec<MergeEntry>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct MergeEntry {
    pub(crate) source_row: usize,
    pub(crate) source_variation: usize,
    pub(crate) target_variation: usize,
    pub(crate) before: MergeSlot,
    pub(crate) after: MergeSlot,
    pub(crate) check_appearance: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct MergeSlot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) resource_page: Option<usize>,
    pub(crate) collection: String,
    pub(crate) drawable: u32,
    pub(crate) texture: u8,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Collections {
    pub(crate) fixed: BTreeSet<String>,
    pub(crate) pages: usize,
}

pub(crate) type MergeLayout = BTreeMap<String, Collections>;

fn inherits_resource(project: &crate::project::Project, item: &Item) -> bool {
    project.addon
        && item.collection.is_empty()
        && project.layout().collection("", &item.gender, 0).is_empty()
}

type Assignments = BTreeMap<(usize, usize), (usize, usize)>;

// Only the row number and variation range are needed to predict pagination.
fn assignments(items: &[Item], removal: Option<(usize, bool)>) -> Assignments {
    let mut groups = BTreeMap::<(&str, &str), BTreeMap<&str, Vec<(usize, usize)>>>::new();
    for (i, part) in export_parts(items) {
        let item = &items[i];
        if let Some((row, skip)) = removal {
            let target = &items[row];
            // Component slots paginate independently. Props share a page cap
            // across slots, but never across genders or collections.
            if (skip && i == row)
                || item.gender != target.gender
                || item.collection != target.collection
                || (item.slot != target.slot
                    && !(target.slot.starts_with("p_") && item.slot.starts_with("p_")))
            {
                continue;
            }
        }
        groups
            .entry((&item.gender, &item.collection))
            .or_default()
            .entry(&item.slot)
            .or_default()
            .push((i, part));
    }
    let mut ids = Assignments::new();
    for slots in groups.into_values() {
        let pages = paginate(slots, |&(i, part)| {
            (items[i].textures.len() - part * 26).min(26)
        });
        for (page, batch) in pages.into_iter().enumerate() {
            for group in batch.into_values() {
                for (id, key) in group.into_iter().enumerate() {
                    ids.insert(key, (page + 1, id));
                }
            }
        }
    }
    ids
}

#[derive(Default)]
pub(crate) struct ExportIds(std::cell::OnceCell<Assignments>);

impl ExportIds {
    pub(crate) fn resource_page(
        &self,
        project: &crate::project::Project,
        row: usize,
        variation: usize,
    ) -> Option<usize> {
        if !inherits_resource(project, &project.items[row]) {
            return None;
        }
        self.0
            .get_or_init(|| assignments(&project.items, None))
            .get(&(row, variation / 26))
            .map(|&(page, _)| page)
    }

    pub(crate) fn merge_layout(&self, project: &crate::project::Project) -> MergeLayout {
        let mut layout = MergeLayout::new();
        if !project.addon {
            return layout;
        }
        for (&(i, _), &(page, _)) in self.0.get_or_init(|| assignments(&project.items, None)) {
            let item = &project.items[i];
            let collections = layout.entry(item.gender.clone()).or_default();
            if inherits_resource(project, item) {
                collections.pages = collections.pages.max(page);
            } else {
                let name = if item.collection.is_empty() {
                    project.layout().collection("", &item.gender, page - 1)
                } else {
                    super::collection_name(&item.collection.to_ascii_lowercase(), page - 1)
                };
                collections.fixed.insert(name);
            }
        }
        layout
    }

    pub fn clear(&mut self) {
        self.0.take();
    }
    pub fn lookup(
        &self,
        items: &[Item],
        index: usize,
        variation: usize,
        addon: bool,
        resource: &str,
    ) -> Option<(String, usize, usize)> {
        let item = items.get(index)?;
        if variation >= item.textures.len().max(1) {
            return None;
        }
        if !addon {
            return (variation < 26 && !item.texture_gaps.contains(&variation))
                .then(|| ("Replacement".into(), item.index as usize, variation));
        }
        let rows = self.0.get_or_init(|| assignments(items, None));
        let &(page, id) = rows.get(&(index, variation / 26))?;
        Some((
            super::collection_name(
                &if item.collection.is_empty() {
                    resource.to_ascii_lowercase()
                } else {
                    item.collection.to_ascii_lowercase()
                },
                page - 1,
            ),
            id,
            variation % 26,
        ))
    }
}

pub(crate) fn removal(items: &[Item], addon: bool, index: usize) -> Result<String> {
    ensure!(index < items.len(), "Select a garment");
    let removed = &items[index];
    let mut changes = 0;
    let mut examples = String::new();
    // Replacement exports keep each item's original index.
    if addon {
        let before = assignments(items, Some((index, false)));
        let after = assignments(items, Some((index, true)));
        for (&(i, part), &(next_page, next_id)) in &after {
            let item = &items[i];
            let (page, id) = before[&(i, part)];
            if (page, id) == (next_page, next_id) {
                continue;
            }
            changes += 1;
            if changes <= 4 {
                let suffix = if part == 0 {
                    String::new()
                } else {
                    format!(" (textures from {})", part * 26 + 1)
                };
                examples.push_str(&format!(
                    "\nRow {}{suffix} · {} {} · page {page} ID {id} → page {next_page} ID {next_id}",
                    i + 1,
                    item.gender,
                    item.slot
                ));
            }
        }
    }
    let impact = format!("Collection page or drawable ID changes · {changes}{examples}");
    // Allow removal to repair broken conditional tags.
    let switches = match conditional_switches(items) {
        Ok(rules) => {
            let mut affected: BTreeSet<_> = rules
                .into_iter()
                .filter(|rule| rule.source == index || rule.target == index)
                .map(|rule| (rule.source, rule.target))
                .collect();
            let hair = |item: &Item| item.slot == "hair" && !item.alternates.is_empty();
            let mut last_hair = hair(removed);
            let mut masks = false;
            for (i, item) in items.iter().enumerate() {
                if i == index || item.gender != removed.gender {
                    continue;
                }
                if hair(item) {
                    last_hair = false;
                    if removed.hides_hair() {
                        affected.insert((index, i));
                    }
                }
                if item.hides_hair() {
                    masks = true;
                    if hair(removed) {
                        affected.insert((i, index));
                    }
                }
            }
            let mut summary = format!("Conditional switches removed · {}", affected.len());
            if last_hair && masks {
                summary.push_str(
                    "\nHair-hiding masks will require another hair alternate before building.",
                );
            }
            summary
        }
        Err(_) => {
            "Conditional switches could not be counted. Check invalid garment rules.".to_owned()
        }
    };
    Ok(format!("{impact}\n{switches}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(slot: &str) -> Item {
        Item {
            gender: "male".into(),
            slot: slot.into(),
            ..Default::default()
        }
    }
    #[test]
    fn preview_ids_follow_replacements_reorders_and_texture_splits() {
        let mut rows = vec![item("jbib"); 11];
        for row in &mut rows {
            row.textures = vec![String::new(); 25];
        }
        rows[10].index = 90;
        let mut ids = ExportIds::default();
        assert_eq!(
            ids.lookup(&rows, 10, 0, true, "Pack"),
            Some(("pack_02".into(), 0, 0))
        );
        assert_eq!(
            ids.lookup(&rows, 10, 0, false, "Pack"),
            Some(("Replacement".into(), 90, 0))
        );
        rows[0].textures.truncate(1);
        ids.clear();
        assert_eq!(
            ids.lookup(&rows, 10, 0, true, "Pack"),
            Some(("pack".into(), 10, 0))
        );
        rows[9].textures.resize(28, String::new());
        ids.clear();
        assert_eq!(
            ids.lookup(&rows, 10, 0, true, "Pack"),
            Some(("pack".into(), 10, 0))
        );
        assert_eq!(
            ids.lookup(&rows, 9, 27, true, "Pack"),
            Some(("pack".into(), 11, 1))
        );
    }
    #[test]
    fn removal_across_drawable_and_texture_limits() -> Result<()> {
        let mut items = vec![item("jbib"); 129];
        items.push(Item {
            gender: "female".into(),
            ..item("jbib")
        });
        let result = removal(&items, true, 126)?;
        assert!(result.contains("ID changes · 2\n"));
        assert!(result.contains("page 2 ID 0 → page 1 ID 127"));
        assert!(removal(&items, false, 126)?.contains("ID changes · 0\n"));
        assert!(removal(&items, true, items.len()).is_err());
        let mut items = vec![item("feet"); 11];
        for i in &mut items {
            i.textures = vec![String::new(); 25];
        }
        assert!(removal(&items, true, 9)?.contains("page 2 ID 0 → page 1 ID 9"));
        Ok(())
    }
    #[test]
    fn combined_prop_cap_moves_another_slot() -> Result<()> {
        let mut items = vec![item("p_ears"); 128];
        items.extend(vec![item("p_eyes"); 128]);
        let result = removal(&items, true, 127)?;
        assert!(result.contains("ID changes · 1\n"));
        assert!(result.contains("p_eyes · page 2 ID 0 → page 1 ID 127"));
        Ok(())
    }
    #[test]
    fn gap_repair_rejects_moving_only_a_hat_overflow_to_the_next_page() -> Result<()> {
        use crate::preview::legacy_mesh::synth::build_synthetic_ydd;
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("p_ears_001.ydd");
        let triangle = (
            0,
            vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
            vec![[0., 0., 1.]; 3],
            vec![[0, 1, 2]],
            0,
        );
        std::fs::write(&model, build_synthetic_ydd(&[triangle], Default::default()))?;
        let mut items = vec![Item {
            index: 1,
            model: model.to_string_lossy().into_owned(),
            ..item("p_ears")
        }];
        items.extend(vec![item("p_eyes"); 127]);
        items.extend(vec![item("p_head"); 126]);
        items[128].textures = vec![String::new(); 27];
        assert_eq!(assignments(&items, None)[&(128, 1)], (1, 126));
        let error = gap_plan(&items, 0)?.apply(&items, dir.path()).unwrap_err();
        assert!(error.to_string().contains("collection limits"), "{error}");

        items.pop();
        let (filled, selected) = gap_plan(&items, 0)?.apply(&items, dir.path())?;
        assert_eq!(selected, 1);
        assert!(filled[0].reserved_drawable);
        assert_eq!(filled[0].index, 0);
        assert_eq!(assignments(&filled, None)[&(129, 1)], (1, 125));

        items.truncate(1);
        items[0].textures = vec![String::new(); 27];
        let (filled, selected) = gap_plan(&items, 0)?.apply(&items, dir.path())?;
        assert_eq!(assignments(&filled, None)[&(selected, 1)], (1, 2));
        Ok(())
    }

    #[test]
    fn implicit_and_explicit_hair_pairs_count_once() -> Result<()> {
        let mut items = vec![item("berd"), item("hair"), item("berd")];
        items[0].set_hides_hair(true);
        items[2].set_hides_hair(true);
        items[1].alternates.push("hair.ydd".into());
        crate::pack::set_conditional_switch(&mut items, 0, 1, 1, true)?;
        let result = removal(&items, true, 1)?;
        assert!(result.contains("switches removed · 2"));
        assert!(result.contains("require another hair alternate"));
        Ok(())
    }
}

pub(crate) struct GapPlan {
    template: usize,
    inserts: Vec<(usize, u32)>,
}

impl GapPlan {
    pub fn slot_summary(&self) -> String {
        self.inserts
            .iter()
            .map(|(_, id)| id.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    }
    pub fn len(&self) -> usize {
        self.inserts.len()
    }
    pub fn apply(self, items: &[Item], dir: &std::path::Path) -> Result<(Vec<Item>, usize)> {
        let template = &items[self.template];
        let blank = template.reservation(dir, 0)?;
        let mut rows = Vec::with_capacity(items.len() + self.len());
        let mut inserts = self.inserts.into_iter().peekable();
        let mut selected = 0;
        let mut original_rows = Vec::with_capacity(items.len());
        for (i, item) in items.iter().enumerate() {
            crate::progress::checkpoint()?;
            while let Some((_, index)) = inserts.next_if(|(at, _)| *at == i) {
                let mut placeholder = blank.clone();
                placeholder.index = index;
                rows.push(placeholder);
            }
            if i == self.template {
                selected = rows.len();
            }
            original_rows.push(rows.len());
            rows.push(item.clone());
        }
        let before = assignments(items, None);
        let after = assignments(&rows, None);
        for ((i, part), previous) in before {
            let item = &items[i];
            let actual = after[&(original_rows[i], part)];
            let valid = if !same_group(item, template) {
                actual == previous
            } else if part == 0 {
                actual == (1, item.index as usize)
            } else {
                // Overflow in the repaired category follows the inserted IDs.
                // It has no original source ID, but must still fit on this page.
                actual.0 == 1
            };
            ensure!(
                valid,
                "Repair would exceed collection limits or move another category. Split the collection first."
            );
        }
        conditional_switches(&rows)?;
        Ok((rows, selected))
    }
}

fn same_group(a: &Item, b: &Item) -> bool {
    a.slot == b.slot && a.gender == b.gender && a.collection == b.collection
}

/// Repair only the selected source group. Reserve all first occurrences
/// before assigning duplicates so later unique IDs are never taken.
pub(crate) struct Resolution {
    pub items: Vec<Item>,
    pub selected: usize,
    pub changes: Vec<(usize, u32, u32)>,
    pub gaps: usize,
    pub moved: usize,
}
pub(crate) fn resolve_ids(items: &[Item], selected: usize) -> Result<Resolution> {
    let target = items
        .get(selected)
        .ok_or_else(|| anyhow::anyhow!("Select a garment"))?;
    let mut used = BTreeSet::new();
    let mut group = Vec::new();
    for (row, item) in items.iter().enumerate() {
        if !same_group(target, item) {
            continue;
        }
        ensure!(
            item.index < 128 && group.len() < 128,
            "Choose one collection with IDs 0–127."
        );
        group.push((row, item.index, used.insert(item.index)));
    }
    ensure!(
        !group.is_sorted_by(|a, b| a.1 < b.1),
        "Source IDs are already unique and ordered."
    );
    let positions = group.iter().map(|r| r.0).collect::<Vec<_>>();
    let mut changes = Vec::new();
    for (row, id, unique) in &mut group {
        if !*unique {
            let free = (0..128u32)
                .filter(|v| !used.contains(v))
                .min_by_key(|v| (v.abs_diff(*id), *v < *id))
                .ok_or_else(|| anyhow::anyhow!("No free IDs"))?;
            changes.push((*row, *id, free));
            used.insert(free);
            *id = free;
        }
    }
    group.sort_by_key(|r| r.1);
    let gaps = group.last().unwrap().1 as usize + 1 - group.len();
    let mut next = items.to_vec();
    let mut current = selected;
    let mut moved = 0;
    for (dest, (row, id, _)) in positions.into_iter().zip(group) {
        if row == selected {
            current = dest;
        }
        if dest != row {
            moved += 1;
            next[dest] = items[row].clone();
        }
        next[dest].index = id;
    }
    conditional_switches(&next)?;
    Ok(Resolution {
        items: next,
        selected: current,
        changes,
        gaps,
        moved,
    })
}

#[test]
fn duplicate_repair_reserves_future_unique_ids() -> Result<()> {
    let row = |index, slot: &str, model: &str| Item {
        index,
        gender: "male".into(),
        slot: slot.into(),
        model: model.into(),
        ..Default::default()
    };
    let items = [
        row(3, "lowr", "first"),
        row(3, "feet", "other"),
        row(3, "lowr", "second"),
        row(4, "lowr", "later"),
        row(0, "lowr", "start"),
    ];
    let result = resolve_ids(&items, 2)?;
    assert_eq!(result.changes, [(2, 3, 2)]);
    assert_eq!(result.gaps, 1);
    assert_eq!(result.items[1], items[1]);
    assert_eq!(result.items[result.selected].model, "second");
    assert_eq!(result.items[3], items[0]);
    assert_eq!(result.items[4], items[3]);
    assert_eq!(gap_plan(&result.items, result.selected)?.len(), 1);
    assert!(resolve_ids(&result.items, 0).is_err());
    let pair = resolve_ids(&[row(0, "feet", "a"), row(0, "feet", "b")], 0)?;
    assert_eq!(pair.changes, [(1, 0, 1)]);
    Ok(())
}

pub(crate) fn gap_plan(items: &[Item], template: usize) -> Result<GapPlan> {
    let selected = items
        .get(template)
        .ok_or_else(|| anyhow::anyhow!("Select a garment"))?;
    let mut inserts = Vec::new();
    let mut next = 0;
    for (row, item) in items
        .iter()
        .enumerate()
        .filter(|(_, i)| same_group(i, selected))
    {
        ensure!(
            item.index < 128,
            "Source ID exceeds 127. Choose a single collection."
        );
        ensure!(
            item.index >= next,
            "Duplicate or reordered source IDs. Check garment order before filling gaps."
        );
        inserts.extend((next..item.index).map(|id| (row, id)));
        next = item.index + 1;
    }
    ensure!(
        !inserts.is_empty(),
        "No missing drawable IDs in this category."
    );
    Ok(GapPlan { template, inserts })
}

#[test]
fn gap_plan_scopes_ids_and_rejects_reorders() {
    let row = |index, collection: &str| Item {
        index,
        collection: collection.into(),
        slot: "jbib".into(),
        gender: "male".into(),
        ..Default::default()
    };
    let mut items = vec![row(1, "a"), row(0, "b"), row(4, "a")];
    assert_eq!(
        gap_plan(&items, 2).unwrap().inserts,
        [(0, 0), (2, 2), (2, 3)]
    );
    assert!(gap_plan(&items, 1).is_err());
    for bad in [0, 1, 128, u32::MAX] {
        items[2].index = bad;
        assert!(gap_plan(&items, 0).is_err());
    }
}

#[cfg(test)]
mod split_preview_export_tests {
    use super::*;
    use std::fs;

    #[test]
    fn split_variations_match_export_paths_and_removal() -> Result<()> {
        let source = tempfile::tempdir()?;
        let model = source.path().join("jbib_000_u.ydd");
        fs::write(&model, [1])?;
        let base = Item {
            gender: "male".into(),
            slot: "jbib".into(),
            model: model.to_string_lossy().into_owned(),
            ..Default::default()
        };
        let mut items = vec![base.clone(); 127];
        let mut split = base.clone();
        for variation in 0..28 {
            let texture = source.path().join(format!("texture_{variation}.ytd"));
            fs::write(&texture, [variation as u8])?;
            split.textures.push(texture.to_string_lossy().into_owned());
        }
        items.push(split);
        items.push(base);
        let output = tempfile::tempdir()?;
        let exported = crate::pack::export(output.path(), "pack", true, &items)?;
        let mut ids = ExportIds::default();
        for (variation, expected) in [
            (0, ("pack", 127, 0)),
            (25, ("pack", 127, 25)),
            (26, ("pack_02", 1, 0)),
            (27, ("pack_02", 1, 1)),
        ] {
            let actual = ids.lookup(&items, 127, variation, true, "pack").unwrap();
            assert_eq!(actual, (expected.0.into(), expected.1, expected.2));
            let (collection, drawable, texture) = actual;
            assert!(
                exported
                    .join(format!(
                        "stream/mp_m_freemode_01_{collection}^jbib_{drawable:03}_u.ydd"
                    ))
                    .exists()
            );
            assert_eq!(
                fs::read(exported.join(format!(
                    "stream/mp_m_freemode_01_{collection}^jbib_diff_{drawable:03}_{}_uni.ytd",
                    (b'a' + texture as u8) as char
                )))?,
                [variation as u8]
            );
        }
        assert_eq!(
            ids.lookup(&items, 128, 0, true, "pack"),
            Some(("pack_02".into(), 0, 0))
        );
        assert!(removal(&items, true, 127)?.contains("page 2 ID 0 → page 1 ID 127"));
        items.remove(127);
        ids.clear();
        assert_eq!(
            ids.lookup(&items, 127, 0, true, "pack"),
            Some(("pack".into(), 127, 0))
        );
        let after = tempfile::tempdir()?;
        let exported = crate::pack::export(after.path(), "pack", true, &items)?;
        assert!(
            exported
                .join("stream/mp_m_freemode_01_pack^jbib_127_u.ydd")
                .exists()
        );
        assert!(
            !exported
                .join("stream/mp_m_freemode_01_pack_02.ymt")
                .exists()
        );
        Ok(())
    }
}
