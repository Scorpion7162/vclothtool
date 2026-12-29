use super::*;
use crate::pack::impact::{MergeGroup, MergeSlot};

impl MergeSlot {
    fn id(self, gender: &'static str, slot: &'static str) -> Id {
        Id {
            gender,
            slot,
            collection: self.collection,
            drawable: self.drawable,
            texture: self.texture,
        }
    }
}

// A preview name is a placeholder only when the project inherits the
// resource name. Resolve old and new independently, before verifying bytes.
pub(super) fn resolve_collections(
    old: &Inventory,
    new: &Inventory,
    groups: &mut [MergeGroup],
    layout: &[pack::impact::MergeLayout; 2],
) -> Result<()> {
    for (side, inventory) in [old, new].into_iter().enumerate() {
        let mut resolved = BTreeMap::new();
        for group in groups.iter_mut() {
            let gender = group.gender.as_str();
            for entry in &mut group.mappings {
                let slot = if side == 0 {
                    &mut entry.before
                } else {
                    &mut entry.after
                };
                let Some(page) = slot.resource_page else {
                    continue;
                };
                if !resolved.contains_key(gender) {
                    let expected = layout[side]
                        .get(gender)
                        .context("Missing resource collection layout")?;
                    let actual: BTreeSet<_> = inventory
                        .keys()
                        .filter(|id| id.gender == gender)
                        .map(|id| id.collection.as_str())
                        .collect();
                    let inherited: BTreeSet<_> = actual
                        .iter()
                        .copied()
                        .filter(|name| !expected.fixed.contains(*name))
                        .collect();
                    let which = if side == 0 { "old" } else { "new" };
                    ensure!(
                        expected.pages > 0
                            && inherited.len() == expected.pages
                            && expected
                                .fixed
                                .iter()
                                .all(|name| actual.contains(name.as_str())),
                        "Cannot identify the {which} {gender} resource collection. Check fixed collections and export pages."
                    );
                    // Page names follow the base lexically, but page 100
                    // must be resolved numerically rather than alphabetically.
                    let base = inherited.first().copied().context("Missing collection")?;
                    ensure!(!base.is_empty(), "Expected an add-on resource collection");
                    let mut names = Vec::with_capacity(inherited.len());
                    for n in 1..=expected.pages {
                        let name = pack::collection_name(base, n - 1);
                        ensure!(
                            inherited.contains(name.as_str()),
                            "Unexpected {which} {gender} collection page {name}"
                        );
                        names.push(name);
                    }
                    resolved.insert(gender.to_owned(), names);
                }
                slot.collection = resolved[gender]
                    .get(
                        page.checked_sub(1)
                            .context("Invalid merge collection page")?,
                    )
                    .context("Invalid merge collection page")?
                    .clone();
            }
        }
    }
    Ok(())
}

pub(super) fn compare(
    old: Inventory,
    new: &Inventory,
    groups: Vec<MergeGroup>,
    reports: &[Links],
) -> Result<Vec<Mapping>> {
    // Groups may share a slot. Resolve its static names once per inventory,
    // before removing any of the selected source rows.
    let mut unique = BTreeSet::new();
    for id in old.keys() {
        unique.insert((id.gender, id.slot));
    }
    let slots: Vec<_> = unique.into_iter().collect();
    let mut remaining = old;
    let mut available = new.clone();
    let mut result = Vec::new();
    let mut old_claims = BTreeSet::new();
    let mut new_claims = BTreeSet::new();
    let drawable = |id: &Id| (id.gender, id.slot, id.collection.clone(), id.drawable);
    for report in groups {
        ensure!(report.version == 1, "Unsupported merge mapping version");
        let key = (report.gender.as_str(), report.slot.as_str());
        let index = slots
            .binary_search_by(|pair| pair.cmp(&key))
            .ok()
            .context("Merge gender or category missing from the old resource")?;
        let (gender, slot) = slots[index];
        let mut sources = BTreeSet::new();
        let mut targets = BTreeMap::new();
        let mut rows = BTreeSet::new();
        let mut model = None;
        for entry in report.mappings {
            progress::checkpoint()?;
            let from = entry.before.id(gender, slot);
            let to = entry.after.id(gender, slot);
            ensure!(
                sources.insert((entry.source_row, entry.source_variation))
                    && entry.source_variation % 26 == usize::from(from.texture)
                    && entry.target_variation % 26 == usize::from(to.texture)
                    && (entry.source_row != report.keep_before
                        || entry.source_variation == entry.target_variation),
                "Inconsistent merge variation"
            );
            rows.insert(entry.source_row);
            let source = remaining
                .remove(&from)
                .with_context(|| format!("Missing or repeated merge source {from:?}"))?;
            let target = new
                .get(&to)
                .with_context(|| format!("Missing merge destination {to:?}"))?;
            ensure!(
                *model.get_or_insert(source.2) == source.2,
                "Model differs from the selected merge at {from:?}"
            );
            let review = source.3.is_none() && target.3.is_some();
            ensure!(
                review == entry.check_appearance
                    && (source.3.is_some() == target.3.is_some() || review),
                "Texture differs from the selected merge at {from:?}"
            );
            // The merge identifies a particular slot, even when another slot
            // contains the same bytes. Only accept a chain to that exact slot.
            let report_steps = if source == *target || (review && source.2 == target.2) {
                Vec::new()
            } else {
                ensure!(
                    !review,
                    "Cannot verify changed model with newly added texture at {from:?}"
                );
                let expected = signature_key(target);
                let destination = [&to];
                let (found, status, steps) = trace(&source, reports, |digest| {
                    (digest == expected).then_some(destination.as_slice())
                });
                ensure!(
                    found.is_some(),
                    "Cannot verify merged variation at {from:?} ({status})"
                );
                steps
            };
            if let Some(previous) = targets.insert(entry.target_variation, to.clone()) {
                ensure!(previous == to, "Conflicting merge destinations");
            } else {
                ensure!(
                    available.remove(&to).is_some(),
                    "Conflicting target variations"
                );
            }
            old_claims.insert(drawable(&from));
            new_claims.insert(drawable(&to));
            result.push(Mapping {
                old: from,
                new: (!review).then_some(to),
                status: if review {
                    "appearance_changed"
                } else {
                    "merged"
                },
                report_steps,
            });
        }
        ensure!(
            rows.len() >= 2 && rows.contains(&report.keep_before),
            "Incomplete merge mapping"
        );
        ensure!(
            targets.keys().copied().eq(0..targets.len())
                && sources
                    .iter()
                    .all(|&(row, index)| index == 0 || sources.contains(&(row, index - 1))),
            "Merge mapping has a gap in the variation sequence"
        );
    }
    ensure!(
        !remaining
            .keys()
            .any(|id| old_claims.contains(&drawable(id)))
            && !available
                .keys()
                .any(|id| new_claims.contains(&drawable(id))),
        "Merge mapping omits texture variations"
    );
    // An unselected copy can occupy the old ID of a merged garment after compaction.
    // Match it only against slots outside the verified merge.
    result.extend(compare_with_reports(&remaining, &available, reports));
    result.sort_by(|a, b| a.old.cmp(&b.old));
    Ok(result)
}
