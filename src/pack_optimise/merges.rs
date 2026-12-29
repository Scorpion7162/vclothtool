//! Only original resource bytes authorise a merge. Optimisation can make
//! previously distinct resources look identical.
use super::{Item, Report, Studio};
use crate::{pack, progress, project::Project};
use anyhow::{Result, ensure};
use std::{
    collections::{BTreeSet, HashMap},
    path::Path,
};

#[derive(Clone, serde::Serialize)]
pub(crate) struct Skipped {
    pub(super) pair: [usize; 2],
    pub(super) reason: &'static str,
}

pub(super) struct Plan {
    pub(super) looks: Vec<[String; 5]>,
    pub(super) merge_layout: [pack::impact::MergeLayout; 2],
    pub(super) merge_groups: Vec<pack::impact::MergeGroup>,
    pub(super) changes: Vec<[String; 5]>,
    pub(super) rows: Vec<[usize; 2]>,
    pub(super) skipped: Vec<Skipped>,
    protected: BTreeSet<usize>,
    pub(super) items: std::sync::Arc<Vec<Item>>,
    index: usize,
    texture: usize,
    baseline: [u8; 32],
}

fn baseline(items: &[Item]) -> Result<[u8; 32]> {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    serde_json::to_writer(&mut hash, items)?;
    Ok(hash.finalize().into())
}

fn outfits(
    project: &Project,
    path: Option<&Path>,
    layers: &mut Vec<[String; 5]>,
    merge: Option<&Plan>,
) -> Result<BTreeSet<usize>> {
    let Some(path) = path else {
        return Ok(BTreeSet::new());
    };
    let removed: Vec<_> = merge
        .into_iter()
        .flat_map(|p| p.rows.iter().map(|pair| pair[1]))
        .collect();
    let candidate = merge.map(|p| (p.items.as_slice(), removed.as_slice()));
    crate::outfit::library::check_layers(
        path,
        &project.items,
        false,
        candidate,
        |name, model, resolved| {
            let mut layer = [
                name.to_string(),
                crate::asset_leaf(model),
                String::new(),
                String::new(),
                "Unresolved".into(),
            ];
            if let Some((row, texture)) = resolved {
                let item = &project.items[row];
                layer[2] = format!(
                    "{} · {} · Row {} · V{}",
                    item.gender,
                    item.slot,
                    row + 1,
                    texture + 1
                );
                layer[3] = "Same layer".into();
                layer[4] = "Protected".into();
            }
            layers.push(layer);
        },
    )
}

pub(super) fn prepare(studio: &Studio, report: &Report) -> Result<Plan> {
    prepare_project(
        &studio.p,
        studio.path.as_deref(),
        report,
        studio.index,
        studio.texture,
    )
}

pub(super) fn prepare_project(
    project: &Project,
    path: Option<&Path>,
    report: &Report,
    index: usize,
    texture: usize,
) -> Result<Plan> {
    let mut looks = Vec::new();
    let mut result = plan(
        project,
        report,
        outfits(project, path, &mut looks, None)?,
        index,
        texture,
    )?;
    result.looks = looks;
    Ok(result)
}

impl Plan {
    pub(super) fn verify(
        &self,
        project: &Project,
        path: Option<&Path>,
        merging: bool,
    ) -> Result<()> {
        ensure!(
            (!merging || !project.keep_ids_on_remove) && baseline(&project.items)? == self.baseline,
            "Garments changed during review. Run optimisation again."
        );
        let mut looks = Vec::new();
        ensure!(
            outfits(project, path, &mut looks, merging.then_some(self))? == self.protected
                && looks == self.looks,
            "Saved outfit references changed during review. Run optimisation again."
        );
        Ok(())
    }

    // Saved outfits identify assets by bytes. Keep the original archive untouched
    // so undo, recovery and older project copies can still use the same look.
    pub(super) fn outfit_bindings(
        &self,
        items: &[Item],
        report: &Report,
        merging: bool,
    ) -> Vec<(usize, std::collections::BTreeMap<String, String>)> {
        if self.protected.is_empty() && items.iter().all(|item| item.outfit_replacements.is_empty()) {
            return Vec::new();
        }
        let changed: HashMap<_, _> = report
            .files
            .iter()
            .filter_map(|f| {
                f.staged_digest
                    .map(|new| (f.source.as_str(), (f.original_digest, new)))
            })
            .collect();
        let mut updates = Vec::new();
        // Protection refers to pre-merge indices. Follow only survivors, using
        // their final texture lists so newly absorbed colours also get links.
        let final_items = if merging { self.items.as_slice() } else { items };
        let mut removed = self.rows.iter().map(|pair| pair[1]).peekable();
        let survivors = (0..items.len()).filter(|i| !merging || removed.next_if_eq(i).is_none());
        for (index, (before, item)) in survivors.zip(final_items).enumerate() {
            if item.reserved_drawable
                || (!self.protected.contains(&before) && item.outfit_replacements.is_empty())
            {
                continue;
            }
            let mut bindings = item.outfit_replacements.clone();
            let mut changes = std::collections::BTreeMap::new();
            for source in super::eligible(item) {
                let Some(&(from, to)) = changed.get(source.as_str()) else {
                    continue;
                };
                let hex = |digest: [u8; 32]| {
                    format!("{:x}", sha2::digest::Output::<sha2::Sha256>::from(digest))
                };
                changes.insert(hex(from), hex(to));
            }
            super::record_bindings(&mut bindings, changes);
            if bindings != item.outfit_replacements {
                updates.push((index, bindings));
            }
        }
        updates
    }

    pub(super) fn apply(self, studio: &mut Studio) {
        if self.rows.is_empty() {
            return;
        }
        studio.p.items = std::sync::Arc::unwrap_or_clone(self.items);
        studio.index = self.index;
        studio.texture = self.texture;
        if studio.wardrobe.mode == crate::wardrobe::Mode::Compare {
            studio.change_browser(crate::wardrobe::Change::CloseComparison);
        }
        studio.tools.reset_selection();
        studio.tools.page = 0;
        studio.query = None;
        studio.search_input.clear();
        studio.issues_only = false;
        studio.wardrobe.reset();
    }
}

type Digests<'a> = HashMap<&'a str, [u8; 32]>;

// Compare the complete item except for the fields explicitly remapped below.
// Companions such as physics must share their actual source paths.
fn assignment(row: &Item) -> Result<Vec<u8>> {
    let mut base = row.clone();
    base.model.clear();
    base.index = 0;
    base.keep_preview = None;
    base.textures.clear();
    base.texture_labels.clear();
    base.shop_entries.clear();
    base.build_ytd_limits.clear();
    base.build_ytd_encoding.clear();
    base.tags
        .retain(|tag| !tag.starts_with("first-person-timecycle:"));
    Ok(serde_json::to_vec(&base)?)
}

fn eligible(row: &Item, digests: &Digests<'_>) -> bool {
    let n = row.textures.len();
    n <= 26
        && row.keep_preview.is_none_or(|i| i < n.max(1))
        && row
            .texture_labels
            .keys()
            .chain(row.shop_entries.keys())
            .chain(row.build_ytd_limits.keys())
            .chain(row.build_ytd_encoding.keys())
            .all(|&i| i < n)
        && row.textures.iter().all(|s| {
            digests.contains_key(s.as_str())
                && Path::new(s)
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("ytd"))
        })
}

// The survivor retains its original slots, even repeated ones. A new slot is
// needed when the same bytes carry a different shop entry, label or effect.
fn combine(keep: &Item, other: &Item, digests: &Digests<'_>) -> Result<Option<(Item, Vec<usize>)>> {
    let key = |item: &Item, i: usize| -> Result<_> {
        Ok((
            digests[item.textures[i].as_str()],
            item.texture_label(i).map(str::to_owned),
            item.shop_entries.get(&i).cloned(),
            item.build_ytd_limits.get(&i).copied(),
            item.build_ytd_encoding.get(&i).copied(),
            item.first_person_timecycle(i)?
                .map(|m| (m.name.to_owned(), m.intensity.to_bits())),
        ))
    };
    let mut slots = HashMap::new();
    for i in 0..keep.textures.len() {
        let slot = slots.entry(key(keep, i)?).or_insert(i);
        if keep.keep_preview == Some(i) {
            *slot = i;
        }
    }
    let mut merged = keep.clone();
    let mut mapping = Vec::new();
    for (i, path) in other.textures.iter().enumerate() {
        let j = *slots.entry(key(other, i)?).or_insert(merged.textures.len());
        mapping.push(j);
        if other.keep_preview == Some(i) {
            if keep.keep_preview.is_some_and(|pin| pin != j) {
                return Ok(None);
            }
            merged.keep_preview = Some(j);
        }
        if j < merged.textures.len() {
            continue;
        }
        if j >= 26 {
            return Ok(None);
        }
        merged.textures.push(path.clone());
        if other.durty_origin.is_some() || other.texture_labels.contains_key(&i) {
            merged
                .texture_labels
                .insert(j, other.texture_label(i).unwrap_or_default().to_owned());
        }
        if let Some(value) = other.shop_entries.get(&i) {
            merged.shop_entries.insert(j, value.clone());
        }
        if let Some(&value) = other.build_ytd_limits.get(&i) {
            merged.build_ytd_limits.insert(j, value);
        }
        if let Some(&value) = other.build_ytd_encoding.get(&i) {
            merged.build_ytd_encoding.insert(j, value);
        }
        if let Some(effect) = other.first_person_timecycle(i)? {
            merged.set_first_person_timecycle(j, Some((effect.name, effect.intensity)))?;
        }
    }
    if other.textures.is_empty() {
        merged.keep_preview = keep.keep_preview.or(other.keep_preview);
    }
    Ok(Some((merged, mapping)))
}

// Adding colours to an early drawable can push a later protected item onto
// another page, even if the row removed by the merge comes after that item.
fn export_changes(
    before: &Project,
    after: &Project,
    rows: &[[usize; 2]],
    remaps: &[Vec<usize>],
    blocked: &BTreeSet<usize>,
    groups: &mut std::collections::BTreeMap<usize, pack::impact::MergeGroup>,
    layout: &mut [pack::impact::MergeLayout; 2],
) -> Result<Option<Vec<[String; 5]>>> {
    use pack::impact::{MergeEntry, MergeGroup, MergeSlot};
    let keepers: BTreeSet<_> = rows.iter().map(|pair| pair[0]).collect();
    let (old, old_sources) = before.fivem_build_plan()?;
    let (new, new_sources) = after.fivem_build_plan()?;
    let old_ids = pack::impact::ExportIds::default();
    let new_ids = pack::impact::ExportIds::default();
    let mut changes = Vec::new();
    for (i, item) in old.items.iter().enumerate() {
        progress::checkpoint()?;
        let source = old_sources.as_ref().map_or(i, |s| s[i]);
        let removed = rows.binary_search_by_key(&source, |pair| pair[1]).ok();
        let keep = removed.map_or(source, |k| rows[k][0]);
        let target = keep - rows.partition_point(|&[_, remove]| remove < keep);
        let Ok(j) = new_sources
            .as_ref()
            .map_or(Ok(target), |s| s.binary_search(&target))
        else {
            return Ok(None);
        };
        let base = before.layout().collection("pack", &item.gender, 0);
        // Unmerged rows can shift as a whole page. Merged variations can
        // each have a different destination, even within a single drawable.
        let record = before.addon && keepers.contains(&keep);
        let step = if record || removed.is_some() { 1 } else { 26 };
        for v in (0..item.textures.len().max(1)).step_by(step) {
            let to = removed.and_then(|k| remaps[k].get(v)).copied().unwrap_or(v);
            let from = old_ids.lookup(&old.items, i, v, before.addon, &base);
            let dest = new_ids.lookup(&new.items, j, to, before.addon, &base);
            if record {
                let slot = |(collection, drawable, texture): &(String, usize, usize), resource_page| MergeSlot {
                    resource_page,
                    collection: collection.clone(),
                    drawable: *drawable as u32,
                    texture: *texture as u8,
                };
                let (Some(start), Some(end)) = (&from, &dest) else { return Ok(None) };
                groups.entry(keep).or_insert_with(|| MergeGroup {
                    version: 1,
                    gender: item.gender.clone(),
                    slot: item.slot.clone(),
                    keep_before: keep,
                    mappings: Vec::new(),
                }).mappings.push(MergeEntry {
                    source_row: source,
                    source_variation: v,
                    target_variation: to,
                    before: slot(start, old_ids.resource_page(&old, i, v)),
                    after: slot(end, new_ids.resource_page(&new, j, to)),
                    check_appearance: false,
                });
            }
            if from == dest || (removed.is_none() && v % 26 != 0) {
                continue;
            }
            if blocked.contains(&source) || dest.is_none() {
                return Ok(None);
            }
            let label = |id: Option<(String, usize, usize)>| match id {
                Some((name, d, t)) if removed.is_some() => format!("{name} #{d} T{t}"),
                Some((name, d, _)) => format!("{name} #{d}"),
                None => "—".to_string(),
            };
            changes.push([
                crate::asset_leaf(&item.model),
                format!("{} · {}", item.gender, item.slot),
                label(from),
                label(dest),
                if removed.is_some() { "Merge" } else { "Shift" }.into(),
            ]);
        }
    }
    *layout = [old_ids.merge_layout(&old), new_ids.merge_layout(&new)];
    Ok(Some(changes))
}

pub(super) fn plan(
    project: &Project,
    report: &Report,
    protected: BTreeSet<usize>,
    index: usize,
    texture: usize,
) -> Result<Plan> {
    let digests = report
        .files
        .iter()
        .map(|f| (f.source.as_str(), f.original_digest))
        .collect();
    calculate(
        project,
        digests,
        protected,
        index,
        texture,
        None,
        !report.unavailable.is_empty(),
    )
}

impl Plan {
    pub(super) fn protected(&self) -> BTreeSet<usize> {
        self.protected.clone()
    }

    pub(super) fn inherit_review(&mut self, prior: &mut Self) {
        self.looks = std::mem::take(&mut prior.looks);
        self.skipped = std::mem::take(&mut prior.skipped);
    }
}

pub(super) fn select(
    project: &Project,
    digests: Digests<'_>,
    protected: BTreeSet<usize>,
    index: usize,
    texture: usize,
    pairs: &[[usize; 2]],
) -> Result<Plan> {
    let selected = calculate(
        project, digests, protected, index, texture, Some(pairs), false,
    )?;
    ensure!(
        selected.rows == pairs,
        "This selection would change a protected ID or merge target."
    );
    Ok(selected)
}

fn calculate(
    project: &Project,
    digests: Digests<'_>,
    protected: BTreeSet<usize>,
    mut index: usize,
    mut texture: usize,
    pairs: Option<&[[usize; 2]]>,
    partial: bool,
) -> Result<Plan> {
    // Keep the original group boundaries, including splits at 26 variations.
    let targets: BTreeSet<_> = pairs.unwrap_or_default().iter().map(|p| p[0]).collect();
    let original_selection = (index, texture);
    let mut blocked = BTreeSet::new();
    if !partial {
        pack::visit_build_links(&project.items, |a, b| blocked.extend([a, b]))?;
    }
    for (i, row) in project.items.iter().enumerate() {
        if row.reserved_drawable
            || !row.reserved_textures.is_empty()
            || !row.texture_gaps.is_empty()
            || row
                .first_person_mask
                .as_ref()
                .is_some_and(|m| m.custom.is_some())
            || row.tags.iter().any(|tag| {
                tag.starts_with("conditional-")
                    || project.keeps_tag_as_empty_slot(tag)
                    || project.removes_tag_from_build(tag)
            })
        {
            blocked.insert(i);
        }
    }
    // A removal before a protected drawable could shift its exported ID.
    let mut last = HashMap::new();
    for &i in blocked.union(&protected) {
        let row = &project.items[i];
        last.insert((&row.gender, &row.slot), i);
    }
    // Clone the candidate project only when testing the first merge. Its
    // items are also the plan's final rows, so no second row copy is needed.
    let mut candidate = None;
    let mut seen = HashMap::new();
    let mut groups = HashMap::<_, usize>::new();
    let mut rows = Vec::new();
    let mut remaps = Vec::new();
    let mut skipped = Vec::new();
    for (i, row) in project.items.iter().enumerate() {
        progress::checkpoint()?;
        let Some(&model) = digests.get(row.model.as_str()) else {
            continue;
        };
        if !Path::new(&row.model)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("ydd"))
            || row.reserved_drawable
        {
            continue;
        }
        let identity = (&row.gender, &row.slot, model);
        let first = *seen.entry(identity).or_insert(i);
        let mut skip = |other, reason| {
            if other != i {
                skipped.push(Skipped {
                    pair: [other, i],
                    reason,
                });
            }
        };
        // Even a missing resource on an unrelated row can hide an outfit
        // reference or export constraint. Offer conversions but no removal
        // candidates, so review choices cannot re-enable a partial merge.
        if partial {
            skip(first, "Some project resources were unavailable");
            continue;
        }
        let restriction = |j: usize| {
            let item = &project.items[j];
            if project.keep_ids_on_remove {
                Some("Keep IDs on remove is enabled")
            } else if !item.texture_gaps.is_empty() || !item.reserved_textures.is_empty() {
                Some("Missing or reserved texture slots")
            } else if blocked.contains(&j) {
                Some("Protected by build links, tags or mask")
            } else if item.textures.len() > 26 {
                Some("Split across multiple drawables")
            } else if !eligible(item, &digests) {
                Some("Invalid texture references or unsupported YTD")
            } else {
                None
            }
        };
        if let Some(reason) = restriction(i) {
            skip(first, reason);
            continue;
        }
        // Unselected rows still participate in protection and ID checks,
        // but never need a serialized assignment key.
        let target = targets.contains(&i);
        if !target && pairs.is_some_and(|pairs| pairs.binary_search_by_key(&i, |p| p[1]).is_err()) {
            continue;
        }
        // Each replacement ID overrides an independent base-game drawable.
        let key = (
            identity,
            (!project.addon).then_some(row.index),
            assignment(row)?,
            row.textures.is_empty(),
        );
        if target {
            groups.insert(key, i);
            continue;
        }
        // A saved garment may absorb later variations but must never be
        // removed. Existing slots are preserved verbatim by combine().
        if protected.contains(&i) {
            skip(first, "Referenced by a saved outfit");
            groups.insert(key, i);
            continue;
        }
        let keep = groups.entry(key).or_insert(i);
        if *keep == i {
            if first != i {
                let other = &project.items[first];
                skip(
                    first,
                    restriction(first).unwrap_or_else(|| {
                        if !project.addon && other.index != row.index {
                            "Different replacement IDs"
                        } else if other.collection != row.collection {
                            "Different collections"
                        } else if other.textures.is_empty() != row.textures.is_empty() {
                            "Embedded and external textures differ"
                        } else {
                            "Different garment settings or metadata"
                        }
                    }),
                );
            }
            continue;
        }
        if last.get(&(&row.gender, &row.slot)).is_some_and(|&n| i <= n) {
            skip(*keep, "Removal could shift a protected ID");
            continue;
        }
        let items = &candidate.as_ref().unwrap_or(project).items;
        let Some((merged, mapping)) = combine(&items[*keep], row, &digests)? else {
            skip(
                *keep,
                if items[*keep].keep_preview.is_some() && row.keep_preview.is_some() {
                    "Conflicting preview pins or variation limit"
                } else {
                    "More than 26 combined variations"
                },
            );
            *keep = i;
            continue;
        };
        candidate.get_or_insert_with(|| project.clone()).items[*keep] = merged;
        rows.push([*keep, i]);
        if index == i {
            index = *keep;
            texture = mapping.get(texture).copied().unwrap_or(0);
        }
        remaps.push(mapping);
    }
    // Removal indices are already sorted by the forward scan.
    index -= rows.partition_point(|&[_, i]| i < index);
    let mut changes = Vec::new();
    let mut merge_layout = Default::default();
    let mut groups = std::collections::BTreeMap::new();
    let items = if let Some(mut after) = candidate {
        let mut removed = rows.iter().map(|pair| pair[1]).peekable();
        let mut position = 0;
        after.items.retain(|_| {
            let retain = removed.next_if_eq(&position).is_none();
            position += 1;
            retain
        });
        blocked.extend(&protected);
        if let Some(impact) = export_changes(project, &after, &rows, &remaps, &blocked, &mut groups, &mut merge_layout)? {
            changes = impact;
        } else {
            groups.clear();
            // Keep the texture optimisation available without an unsafe merge.
            skipped.extend(rows.drain(..).map(|pair| Skipped {
                pair,
                reason: "Batch would invalidate an export ID",
            }));
            skipped.sort_by_key(|entry| entry.pair[1]);
            (index, texture) = original_selection;
            after.items = project.items.clone();
        }
        after.items
    } else {
        project.items.clone()
    };
    Ok(Plan {
        merge_layout,
        merge_groups: groups.into_values().collect(),
        changes,
        looks: Vec::new(),
        baseline: baseline(&project.items)?,
        skipped,
        rows,
        protected,
        items: items.into(),
        index,
        texture,
    })
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::ResourceReport;
    use super::*;

    pub(in crate::pack_optimise) fn fixture() -> (Project, Report) {
        let mut project = Project {
            addon: true,
            ..Default::default()
        };
        let mut report = Report::default();
        for (index, colour) in [2, 3, 2].into_iter().enumerate() {
            let model = format!("model{index}.ydd");
            let texture = format!("colour{index}.ytd");
            for (source, byte) in [(model.clone(), 1), (texture.clone(), colour)] {
                report.files.push(ResourceReport {
                    source,
                    copy: None,
                    before_disk: 0,
                    after_disk: 0,
                    maps: vec![],
                    lods: vec![],
                    warnings: vec![],
                    original_digest: [byte; 32],
                    staged_digest: Some([9; 32]),
                });
            }
            project.items.push(Item {
                gender: "female".into(),
                slot: "p_eyes".into(),
                index: index as u32,
                model,
                textures: vec![texture],
                ..Default::default()
            });
        }
        (project, report)
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn applying_merges_leaves_the_survivor_visible_after_comparison(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            use crate::wardrobe::{Change, Mode};
            let (project, report) = fixture();
            let mut studio = Studio::blank(cx.focus_handle());
            studio.p = project;
            studio.index = 1;
            studio.tools.selected = [0, 1].into();
            studio.wardrobe.mode = Mode::Grid;
            studio.change_browser(Change::Layout(Mode::Compare));
            studio.issues_only = true;
            let plan = prepare(&studio, &report).unwrap();
            plan.apply(&mut studio);
            assert_eq!((studio.p.items.len(), studio.index, studio.texture), (1, 0, 1));
            assert!(studio.wardrobe.mode == Mode::Grid);
            assert!(studio.tools.selected.is_empty() && studio.filtered_rows().is_none());
        });
    }

    #[test]
    fn external_links_follow_the_surviving_row_with_or_without_compaction() -> Result<()> {
        let (mut p, report) = fixture();
        p.items[2].outfit_replacements.insert("ab".repeat(32), "02".repeat(32));
        let batch = plan(&p, &report, BTreeSet::new(), 0, 0)?;
        assert_eq!(batch.rows, [[0, 1]]);
        for (merge, expected) in [(true, 1), (false, 2)] {
            let updates = batch.outfit_bindings(&p.items, &report, merge);
            assert_eq!(updates.len(), 1);
            let (row, bindings) = &updates[0];
            assert_eq!(*row, expected);
            assert_eq!(bindings[&"ab".repeat(32)], "09".repeat(32));
            assert_eq!(bindings[&"02".repeat(32)], "09".repeat(32));
        }
        Ok(())
    }

    #[test]
    fn partial_optimisation_keeps_all_rows_and_binds_only_available_assets() -> Result<()> {
        let (mut p, mut report) = fixture();
        let mut missing = p.items[0].clone();
        missing.gender = "male".into();
        missing.textures = vec!["missing.ytd".into()];
        p.items.push(missing);
        report
            .unavailable
            .push(("missing.ytd".into(), "Not found".into()));
        let batch = plan(&p, &report, [0, 3].into(), 2, 0)?;
        assert!(batch.rows.is_empty() && batch.merge_groups.is_empty() && batch.changes.is_empty());
        assert_eq!(*batch.items, p.items);
        assert_eq!((batch.index, batch.texture), (2, 0));
        assert_eq!(batch.baseline, baseline(&p.items)?);
        assert_eq!(
            batch.skipped.iter().map(|s| s.pair).collect::<Vec<_>>(),
            [[0, 1], [0, 2]]
        );
        let bindings = batch.outfit_bindings(&p.items, &report, false);
        assert_eq!(bindings.len(), 2);
        assert_eq!(bindings[0].0, 0);
        assert_eq!(bindings[0].1[&"02".repeat(32)], "09".repeat(32));
        assert_eq!(bindings[1].0, 3);
        assert_eq!(bindings[1].1.len(), 1);
        assert_eq!(bindings[1].1[&"01".repeat(32)], "09".repeat(32));
        Ok(())
    }

    #[test]
    fn impact_includes_unmerged_drawables_that_shift() -> Result<()> {
        let (mut p, mut report) = fixture();
        p.items[2].index = 64;
        report.files[4].original_digest = [44; 32];
        let result = plan(&p, &report, BTreeSet::new(), 2, 0)?;
        assert_eq!(result.rows, [[0, 1]]);
        let shift = &result.changes[1];
        assert_eq!(shift[4], "Shift");
        assert!(shift[2].ends_with("#2"));
        assert!(shift[3].ends_with("#1"));
        Ok(())
    }

    #[test]
    fn replacement_models_cannot_remove_a_different_game_slot() -> Result<()> {
        let (mut p, report) = fixture();
        p.addon = false;
        let result = plan(&p, &report, BTreeSet::new(), 0, 0)?;
        assert!(result.rows.is_empty());
        assert_eq!(*result.items, p.items);
        Ok(())
    }

    #[test]
    fn merges_in_project_order_and_maps_the_active_colour_and_its_metadata() -> Result<()> {
        let (mut p, report) = fixture();
        let second = &mut p.items[1];
        second.keep_preview = Some(0);
        second.texture_labels.insert(0, "Blue".into());
        second.shop_entries.insert(0, "Shop".into());
        second.build_ytd_limits.insert(0, 512);
        second
            .build_ytd_encoding
            .insert(0, pack::Encoding::default());
        second.set_first_person_timecycle(0, Some(("Blue", 0.5)))?;
        let batch = plan(&p, &report, BTreeSet::new(), 1, 0)?;
        assert_eq!(batch.rows, [[0, 1], [0, 2]]);
        assert_eq!(batch.changes.len(), 2);
        assert!(batch.changes[0][2].ends_with("#1 T0"));
        assert!(batch.changes[0][3].ends_with("#0 T1"));
        assert!(batch.changes[1][3].ends_with("#0 T0"));
        assert_eq!((batch.skipped.len(), batch.index, batch.texture), (0, 0, 1));
        assert_eq!(batch.items.len(), 1);
        let row = &batch.items[0];
        assert_eq!(row.textures, ["colour0.ytd", "colour1.ytd"]);
        assert_eq!(row.keep_preview, Some(1));
        assert_eq!(row.texture_label(1), Some("Blue"));
        assert_eq!(row.shop_entries[&1], "Shop");
        assert_eq!(row.build_ytd_limits[&1], 512);
        assert_eq!(row.build_ytd_encoding[&1], pack::Encoding::default());
        assert_eq!(row.first_person_timecycle(1)?.unwrap().name, "Blue");
        assert_eq!(p.items.len(), 3);
        Ok(())
    }

    #[test]
    fn opposite_genders_are_never_candidates_even_for_identical_bytes() -> Result<()> {
        let (mut p, report) = fixture();
        p.items[1].gender = "male".into();
        let batch = plan(&p, &report, BTreeSet::new(), 1, 0)?;
        assert_eq!(batch.rows, [[0, 2]]);
        assert_eq!(batch.skipped.len(), 0);
        assert_eq!(batch.items[1], p.items[1]);
        p.items.pop();
        let batch = plan(&p, &report, BTreeSet::new(), 1, 0)?;
        assert!(batch.rows.is_empty());
        assert_eq!(batch.skipped.len(), 0);
        Ok(())
    }

    #[test]
    fn protected_drawable_cannot_be_pushed_over_the_texture_page_limit() -> Result<()> {
        let (mut p, report) = fixture();
        let mut duplicate = p.items.remove(1);
        duplicate.slot = "jbib".into();
        let mut filler = p.items.pop().unwrap();
        filler.slot = "jbib".into();
        filler.model = "unrelated.ydd".into();
        filler.textures.resize(26, "colour0.ytd".into());
        p.items[0].slot = "jbib".into();
        // Nine full 26-colour rows plus one 19-colour row leave two slots.
        for count in [26, 26, 26, 26, 26, 26, 26, 26, 26, 19, 1] {
            let mut row = filler.clone();
            row.textures.truncate(count);
            p.items.push(row);
        }
        let protected = p.items.len() - 1;
        p.items.push(duplicate);
        let batch = plan(&p, &report, [protected].into(), 0, 0)?;
        assert!(batch.rows.is_empty());
        assert_eq!(*batch.items, p.items);
        assert_eq!(batch.skipped.len(), 1);
        Ok(())
    }

    #[test]
    fn saved_survivor_accepts_new_colours_without_losing_slots() -> Result<()> {
        let (mut p, report) = fixture();
        let batch = plan(&p, &report, [0].into(), 1, 0)?;
        assert_eq!(batch.rows, [[0, 1], [0, 2]]);
        assert_eq!(batch.items[0].textures, ["colour0.ytd", "colour1.ytd"]);
        assert_eq!((batch.index, batch.texture), (0, 1));
        let later = plan(&p, &report, [1].into(), 0, 0)?;
        assert_eq!(later.rows, [[1, 2]]);
        assert_eq!(later.items[1].textures, ["colour1.ytd", "colour2.ytd"]);
        p.items[0].reserved_textures.insert(0);
        let blocked = plan(&p, &report, [0].into(), 0, 0)?;
        assert!(!blocked.rows.iter().any(|pair| pair.contains(&0)));
        Ok(())
    }

    #[test]
    fn skips_protected_rows_shifts_and_incompatible_settings() -> Result<()> {
        let (mut p, mut report) = fixture();
        assert!(plan(&p, &report, [2].into(), 0, 0)?.rows.is_empty());
        p.keep_ids_on_remove = true;
        assert!(plan(&p, &report, BTreeSet::new(), 0, 0)?.rows.is_empty());
        p.keep_ids_on_remove = false;
        p.items[1].auto_compress = true;
        report.files[4].original_digest = [4; 32];
        let batch = plan(&p, &report, BTreeSet::new(), 0, 0)?;
        assert!(batch.rows.is_empty());
        assert_eq!(batch.skipped.len(), 1);
        assert_eq!(batch.skipped[0].pair, [0, 1]);
        assert_eq!(
            batch.skipped[0].reason,
            "Different garment settings or metadata"
        );
        p.items[1].auto_compress = false;
        p.items[0].textures.resize(26, "colour0.ytd".into());
        assert!(plan(&p, &report, BTreeSet::new(), 0, 0)?.rows.is_empty());
        Ok(())
    }
}
