mod bulk;
use super::*;
use crate::{
    pack::{self, impact::ExportIds},
    project::{MetadataRule, Project},
};
type Rows = Vec<(String, String)>;

fn cleanup_message(stable: bool, count: usize, added: usize, skipped: usize) -> String {
    let action = match (stable, count) {
        (true, 1) => "slot reserved",
        (true, _) => "slots reserved",
        (false, 1) => "copy removed",
        (false, _) => "copies removed",
    };
    let unit = if added == 1 { "texture" } else { "textures" };
    format!("{count} {action} · {added} new {unit} · {skipped} skipped · Ctrl+Z to undo")
}

pub(crate) struct Pending {
    pub(crate) cleanup: Option<CleanupMapping>,
    pub(crate) plan: Plan,
    revision: u64,
    marked: BTreeSet<usize>,
    active: usize,
}

#[derive(serde::Serialize)]
pub(crate) struct Mapping {
    source_row: usize,
    source_variation: usize,
    file: Option<String>,
    check_appearance: bool,
    before: Slot,
    after: Slot,
    target_variation: usize,
}

#[derive(serde::Serialize)]
struct Slot {
    #[serde(skip_serializing_if = "Option::is_none")]
    resource_page: Option<usize>,
    collection: String,
    drawable: usize,
    texture: usize,
}

#[derive(serde::Serialize)]
pub(crate) struct Report<'a> {
    version: u8,
    gender: &'a str,
    slot: &'a str,
    keep_before: usize,
    keep_after: usize,
    merge_layout: &'a [pack::impact::MergeLayout; 2],
    reserve_blanks: bool,
    pub(crate) mappings: &'a [Mapping],
    pub(crate) drawables: &'a [(String, String)],
    pub(crate) outfits: &'a [(String, String)],
}

#[derive(Default, serde::Serialize)]
pub(crate) struct CleanupMapping {
    merge_groups: Vec<pack::impact::MergeGroup>,
    merge_layout: [pack::impact::MergeLayout; 2],
}

#[derive(serde::Serialize)]
#[serde(untagged)]
pub(crate) enum Export<'a> {
    Single(Report<'a>),
    Cleanup {
        version: u8,
        #[serde(flatten)]
        mapping: &'a CleanupMapping,
        reserve_blanks: bool,
        drawables: &'a Rows,
        outfits: &'a Rows,
    },
}

impl CleanupMapping {
    pub(crate) fn rows(&self) -> Rows {
        self.merge_groups
            .iter()
            .flat_map(|group| {
                group.mappings.iter().map(move |m| {
                    let a = &m.before;
                    let b = &m.after;
                    (
                        format!(
                            "#{} · {} {} · {}/{} T{}",
                            m.source_row + 1,
                            group.gender,
                            group.slot,
                            a.collection,
                            a.drawable,
                            a.texture
                        ),
                        format!(
                            "#{} · {}/{} T{}",
                            group.keep_before + 1,
                            b.collection,
                            b.drawable,
                            b.texture
                        ),
                    )
                })
            })
            .collect()
    }
}

impl Pending {
    pub(crate) fn verify_contents(&self, project: &Project) -> Result<()> {
        ensure!(
            self.plan.contents == contents(project, &self.marked)?,
            "Garment files changed during review. Inspect the duplicates again."
        );
        Ok(())
    }

    pub(crate) fn has_impact(&self) -> bool {
        self.cleanup.as_ref().is_none_or(|mapping| !mapping.merge_groups.is_empty())
    }

    pub(crate) fn report<'a>(&'a self, changes: &'a Rows) -> Result<Export<'a>> {
        ensure!(self.has_impact(), "No exported duplicates to map.");
        if let Some(mapping) = &self.cleanup {
            Ok(Export::Cleanup {
                version: 2,
                mapping,
                reserve_blanks: self.plan.scratch.is_some(),
                drawables: changes,
                outfits: &self.plan.outfits,
            })
        } else {
            Ok(Export::Single(self.plan.report(self.active, changes)))
        }
    }
}

pub(crate) struct Plan {
    merge_layout: [pack::impact::MergeLayout; 2],
    pub(crate) items: Vec<Item>,
    pub(crate) index: usize,
    mappings: Vec<Mapping>,
    scratch: Option<tempfile::TempDir>,
    summary: String,
    pub(crate) changes: Rows,
    textures: Rows,
    outfits: Rows,
    contents: Vec<Hash>,
    protected: BTreeSet<usize>,
    compacted: Vec<usize>,
}

impl Plan {
    pub(crate) fn verify_outfits(
        &self,
        original: &Project,
        library: Option<&Path>,
        candidate: &[Item],
    ) -> Result<()> {
        let (protected, outfits) =
            protected_rows(original, library, Some((candidate, &self.compacted)))?;
        ensure!(
            protected == self.protected && outfits == self.outfits,
            "Saved outfit references changed. Review the duplicates again."
        );
        Ok(())
    }

    pub(crate) fn report<'a>(&'a self, active: usize, changes: &'a Rows) -> Report<'a> {
        let keep = &self.items[self.index];
        Report {
            version: 1,
            gender: &keep.gender,
            slot: &keep.slot,
            keep_before: active,
            keep_after: self.index,
            merge_layout: &self.merge_layout,
            reserve_blanks: self.scratch.is_some(),
            mappings: &self.mappings,
            drawables: changes,
            outfits: &self.outfits,
        }
    }
}

fn protected_rows(
    project: &Project,
    path: Option<&Path>,
    candidate: Option<(&[Item], &[usize])>,
) -> Result<(BTreeSet<usize>, Rows)> {
    let (mut protected, outfits) = outfit_protection(project, path, candidate)?;
    protected.extend(build_protection(project)?.into_keys());
    Ok((protected, outfits))
}

fn outfit_protection(
    project: &Project,
    path: Option<&Path>,
    candidate: Option<(&[Item], &[usize])>,
) -> Result<(BTreeSet<usize>, Rows)> {
    let mut outfits = Vec::new();
    let protected = match path {
        Some(path) => crate::outfit::library::check_layers(
            path,
            &project.items,
            project.keep_ids_on_remove,
            candidate,
            |name, model, resolved| {
                outfits.push((
                    format!("{name} · {}", crate::asset_leaf(model)),
                    resolved.map_or_else(
                        || "Missing or ambiguous before merge".to_owned(),
                        |(i, t)| format!("Protected · #{} · texture {t}", i + 1),
                    ),
                ));
            },
        )?,
        None => BTreeSet::new(),
    };
    Ok((protected, outfits))
}

fn build_protection(project: &Project) -> Result<BTreeMap<usize, &'static str>> {
    let mut protected = BTreeMap::new();
    pack::visit_build_links(&project.items, |a, b| {
        protected.insert(a, "Build link");
        protected.insert(b, "Build link");
    })?;
    for (i, item) in project.items.iter().enumerate() {
        let reason = if item.reserved_drawable {
            "Reserved drawable"
        } else if !item.reserved_textures.is_empty() {
            "Reserved texture slots"
        } else if item
            .first_person_mask
            .as_ref()
            .is_some_and(|m| m.custom.is_some())
        {
            "Custom first-person mask"
        } else if item.tags.iter().any(|tag| tag.starts_with("conditional-")) {
            "Conditional tag"
        } else if item
            .tags
            .iter()
            .any(|tag| project.keeps_tag_as_empty_slot(tag))
        {
            "Tag reserves an empty slot"
        } else {
            continue;
        };
        protected.insert(i, reason);
    }
    Ok(protected)
}

fn contents(project: &Project, marked: &BTreeSet<usize>) -> Result<Vec<Hash>> {
    let mut cache = HashMap::new();
    marked
        .iter()
        .map(|&i| {
            signature(
                project.items.get(i).context("Selection changed")?,
                &mut cache,
            )
        })
        .collect()
}

pub(crate) fn plan(
    project: &Project,
    path: Option<&Path>,
    marked: &BTreeSet<usize>,
    active: usize,
) -> Result<Plan> {
    ensure!(
        marked.len() > 1 && marked.contains(&active),
        "Mark the active garment and at least one other garment."
    );
    let blocked = build_protection(project)?;
    let keep = project
        .items
        .get(active)
        .context("Missing active garment")?;
    let omitted = |item: &Item, rule| {
        item.tags
            .iter()
            .any(|tag| project.omits_metadata_for_tag(rule, tag))
    };
    for &i in marked {
        let item = project.items.get(i).context("Marked garment missing")?;
        ensure!(
            !blocked.contains_key(&i),
            "Garment #{} is reserved, linked or uses custom mask assets. Keep it separate.",
            i + 1
        );
        ensure!(
            item.texture_gaps.is_empty()
                && !item
                    .tags
                    .iter()
                    .any(|tag| project.removes_tag_from_build(tag)),
            "Garment #{} has missing texture slots or is excluded from export.",
            i + 1
        );
        ensure!(
            MetadataRule::ALL
                .into_iter()
                .all(|rule| omitted(item, rule) == omitted(keep, rule)),
            "Garment #{} has different metadata export rules.",
            i + 1
        );
    }
    let contents = contents(project, marked)?;
    let mut mappings = Vec::new();
    let merged = audit::merge_with_mapping(
        &project.items,
        marked,
        active,
        project.addon,
        |source, old, new| mappings.push((source, old, new)),
    )?;
    // The retained row can move when an earlier row is removed. Its
    // variations stay in order, including repeated copies of the same file.
    mappings.extend((0..keep.textures.len()).map(|i| (active, i, i)));
    for &i in marked {
        if project.items[i].textures.is_empty() {
            mappings.push((i, 0, 0));
        }
    }
    mappings.sort_unstable();
    let count = merged.textures.len();
    let stable = project.addon && project.keep_ids_on_remove;
    let scratch = stable.then(tempfile::tempdir).transpose()?;
    let mut draft = project.clone();
    let removed: BTreeSet<_> = marked.iter().copied().filter(|&i| i != active).collect();
    let index = if let Some(dir) = &scratch {
        draft.items[active] = merged;
        for &i in &removed {
            progress::checkpoint()?;
            let row = &project.items[i];
            ensure!(
                row.textures.len() <= 26,
                "A split drawable cannot be replaced with one blank slot."
            );
            draft.items[i] = row.reservation(dir.path(), row.index)?;
        }
        active
    } else {
        audit::apply_model_merge(&mut draft.items, marked, active, merged)
    };
    let compacted = if stable {
        Vec::new()
    } else {
        removed.iter().copied().collect()
    };
    let (mut protected, outfits) =
        outfit_protection(project, path, Some((&draft.items, &compacted)))?;
    protected.extend(blocked.into_keys());
    ensure!(
        removed.is_disjoint(&protected),
        "The merge would reserve a slot used by a saved outfit. Leave that garment unmarked."
    );
    let resource = path
        .and_then(Path::file_stem)
        .and_then(|s| s.to_str())
        .unwrap_or("project");
    let (changes, shifted) = impacts(
        project, &draft, &removed, &protected, stable, resource, None,
    )?;
    let (original, sources) = project.fivem_build_plan()?;
    let (after, remaining) = draft.fivem_build_plan()?;
    let old = ExportIds::default();
    let new = ExportIds::default();
    let target = remaining
        .as_ref()
        .map_or(Ok(index), |r| r.binary_search(&index))
        .map_err(|_| anyhow::anyhow!("Merged model missing from export"))?;
    let collection = original.layout().collection(resource, &keep.gender, 0);
    let mut textures = Vec::with_capacity(mappings.len());
    let mut slots = Vec::with_capacity(mappings.len());
    let mut added = BTreeSet::new();
    let mut reused = 0;
    let mut appearance_changes = 0;
    for (source, from, to) in mappings {
        progress::checkpoint()?;
        let row = sources
            .as_ref()
            .map_or(Ok(source), |r| r.binary_search(&source))
            .map_err(|_| anyhow::anyhow!("Source model missing from export"))?;
        let (name, id, t) = old
            .lookup(&original.items, row, from, original.addon, &collection)
            .context("Source texture missing from export")?;
        let (new_name, new_id, v) = new
            .lookup(&after.items, target, to, after.addon, &collection)
            .context("Merged texture missing from export")?;
        let file = project.items[source]
            .textures
            .get(from)
            .map(|p| crate::asset_leaf(p));
        let check_appearance = file.is_none() && count > 0;
        let outcome = if check_appearance {
            appearance_changes += 1;
            "Check appearance"
        } else if file.is_none() || source == active {
            "Keep"
        } else if to >= keep.textures.len() && added.insert(to) {
            "Add"
        } else {
            reused += 1;
            "Reuse"
        };
        let texture = file.as_deref().unwrap_or(if check_appearance {
            "Adds external texture"
        } else {
            "No external texture"
        });
        textures.push((
            format!("#{} · {name}/{id} T{t} · {texture}", source + 1),
            format!("{outcome} · {new_name}/{new_id} T{v}"),
        ));
        slots.push(Mapping {
            source_row: source,
            source_variation: from,
            target_variation: to,
            check_appearance,
            file,
            before: Slot {
                resource_page: old.resource_page(&original, row, from),
                collection: name,
                drawable: id,
                texture: t,
            },
            after: Slot {
                resource_page: new.resource_page(&after, target, to),
                collection: new_name,
                drawable: new_id,
                texture: v,
            },
        });
    }
    let action = if stable { "Reserve" } else { "Remove" };
    let warning = match appearance_changes {
        0 => String::new(),
        1 => "Check appearance · 1 model gains an external texture · ".to_owned(),
        n => format!("Check appearance · {n} models gain an external texture · "),
    };
    let summary = format!(
        "{warning}Keep #{} · {count} textures ({} added, {reused} reused) · {action} {} · Shifted IDs {shifted} · Ctrl+Z to undo",
        active + 1,
        added.len(),
        removed.len()
    );
    Ok(Plan {
        merge_layout: [old.merge_layout(&original), new.merge_layout(&after)],
        mappings: slots,
        items: draft.items,
        index,
        scratch,
        summary,
        changes,
        textures,
        outfits,
        contents,
        protected,
        compacted,
    })
}

fn impacts(
    before: &Project,
    after: &Project,
    removed: &BTreeSet<usize>,
    protected: &BTreeSet<usize>,
    stable: bool,
    resource: &str,
    copies: Option<(
        &BTreeMap<usize, usize>,
        &BTreeMap<(usize, usize), usize>,
        &mut CleanupMapping,
    )>,
) -> Result<(Rows, usize)> {
    let (original, sources) = before.fivem_build_plan()?;
    let (draft, remaining) = after.fivem_build_plan()?;
    let old = ExportIds::default();
    let new = ExportIds::default();
    let mut changes = Vec::new();
    let mut shifted = 0;
    let mut groups = BTreeMap::new();
    let keepers: BTreeSet<_> = copies
        .as_ref()
        .into_iter()
        .flat_map(|(pairs, _, _)| pairs.values().copied())
        .collect();

    let compacted: Vec<_> = if stable {
        Vec::new()
    } else {
        removed.iter().copied().collect()
    };
    let exported_row = |source: usize| {
        let target = source - compacted.partition_point(|&n| n < source);
        remaining
            .as_ref()
            .map_or(Some(target), |rows| rows.binary_search(&target).ok())
    };
    for (i, item) in original.items.iter().enumerate() {
        progress::checkpoint()?;
        let source = sources.as_ref().map_or(i, |rows| rows[i]);
        let next = exported_row(source);
        let collection = original.layout().collection(resource, &item.gender, 0);
        let mut texture_changes = None;
        if let Some((pairs, mapped, _)) = &copies {
            let keep = pairs.get(&source).copied().unwrap_or(source);
            if keepers.contains(&keep) {
                use pack::impact::{MergeEntry, MergeGroup, MergeSlot};
                let target = exported_row(keep).context("Retained model missing from export")?;
                let group = groups.entry(keep).or_insert_with(|| MergeGroup {
                    version: 1,
                    gender: item.gender.clone(),
                    slot: item.slot.clone(),
                    keep_before: keep,
                    mappings: Vec::new(),
                });
                let start = group.mappings.len();
                for from in 0..item.textures.len().max(1) {
                    let to = mapped.get(&(source, from)).copied().unwrap_or(from);
                    let slot = |ids: &ExportIds,
                                project: &Project,
                                row: usize,
                                texture: usize|
                     -> Result<MergeSlot> {
                        let (collection, drawable, t) = ids
                            .lookup(&project.items, row, texture, project.addon, &collection)
                            .context("Missing duplicate texture in export")?;
                        Ok(MergeSlot {
                            resource_page: ids.resource_page(project, row, texture),
                            collection,
                            drawable: drawable.try_into()?,
                            texture: t.try_into()?,
                        })
                    };
                    group.mappings.push(MergeEntry {
                        source_row: source,
                        source_variation: from,
                        target_variation: to,
                        before: slot(&old, &original, i, from)?,
                        after: slot(&new, &draft, target, to)?,
                        check_appearance: false,
                    });
                }
                texture_changes = Some(&group.mappings[start..]);
            }
        }
        for variation in (0..item.textures.len().max(1)).step_by(26) {
            let Some((name, id, _)) =
                old.lookup(&original.items, i, variation, original.addon, &collection)
            else {
                continue;
            };
            let change = if removed.contains(&source) {
                let action = if stable {
                    ensure!(
                        next.is_some_and(|n| draft.items[n].reserved_drawable
                            && new.lookup(&draft.items, n, variation, draft.addon, &collection)
                                == Some((name.clone(), id, 0))),
                        "This change would move the new reservation at {name}/{id}."
                    );
                    "blank"
                } else {
                    "removed"
                };
                if copies.is_some() {
                    // Colours from one old drawable can now span several new drawables.
                    let entries = texture_changes.context("Missing retained garment.")?;
                    let targets = entries[variation..]
                        .iter()
                        .take(26)
                        .map(|entry| (&entry.after.collection, entry.after.drawable))
                        .collect::<BTreeSet<_>>()
                        .into_iter()
                        .map(|(dest, drawable)| format!("{dest}/{drawable}"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("{action} · use {targets}")
                } else {
                    action.to_owned()
                }
            } else {
                let (next_name, next_id, _) = next
                    .and_then(|n| new.lookup(&draft.items, n, variation, draft.addon, &collection))
                    .context("A retained export slot would disappear.")?;
                if next_name == name && next_id == id {
                    continue;
                }
                ensure!(
                    !stable && !protected.contains(&source) && !item.reserved_drawable,
                    "This change would move protected export ID {name}/{id} for garment #{}.",
                    source + 1
                );
                shifted += 1;
                format!("{next_name}/{next_id}")
            };
            changes.push((
                format!(
                    "#{} · {} {} · {name}/{id}",
                    source + 1,
                    item.gender,
                    item.slot
                ),
                change,
            ));
        }
    }
    if let Some((_, _, report)) = copies {
        report.merge_groups = groups.into_values().collect();
        report.merge_layout = [old.merge_layout(&original), new.merge_layout(&draft)];
    }
    Ok((changes, shifted))
}

#[derive(Default)]
pub(crate) struct Cleanup {
    pub(crate) copies: BTreeMap<usize, usize>,
    pub(crate) shifted: usize,
    pub(crate) added: usize,
    pub(crate) skipped: Rows,
    pub(crate) changes: Rows,
    pub(crate) outfits: Rows,
    pub(crate) pending: Option<Pending>,
}

fn combined_copies(
    project: &Project,
    path: Option<&Path>,
) -> Result<(bulk::Bulk, BTreeMap<usize, Hash>)> {
    ensure!(
        project.addon,
        "Duplicate cleanup requires an add-on project."
    );
    let (mut groups, missing) = audit::cleanup_groups(&project.items)?;
    let mut blocked = build_protection(project)?;
    let mut unreadable = Vec::new();
    let mut skip = |i: usize, reason: &'static str| {
        blocked.insert(i, reason);
        unreadable.push((bulk::label(project, i), reason.to_owned()));
    };
    for i in missing {
        skip(i, "Model missing or unreadable");
    }
    // A broken companion must never be treated as a match. Keep its row
    // and protect its export address while reviewing independent groups.
    let mut hashes = HashMap::new();
    let mut original = BTreeMap::new();
    for group in &mut groups {
        for &i in group.iter() {
            match signature(&project.items[i], &mut hashes) {
                Ok(hash) => {
                    original.insert(i, hash);
                }
                Err(error) if error.is::<std::io::Error>() => {
                    progress::checkpoint()?;
                    skip(i, "Model or companion file missing or unreadable");
                }
                Err(error) => return Err(error),
            }
        }
        group.retain(|i| original.contains_key(i));
    }
    groups.retain(|group| group.len() > 1);
    let (protected, _) = outfit_protection(project, path, None)?;
    let mut result = bulk::plan_cached(project, groups, &protected, &blocked, hashes)?;
    result.skipped.extend(unreadable);
    Ok((result, original))
}

impl Cleanup {
    pub(crate) fn review_id(&self, project: &Project) -> Result<String> {
        let mut hash = Sha256::new();
        let contents = self.pending.as_ref().map(|pending| &pending.plan.contents);
        serde_json::to_writer(
            &mut hash,
            &(
                project,
                &self.copies,
                &self.outfits,
                &self.skipped,
                contents,
            ),
        )?;
        Ok(format!("{:x}", hash.finalize()))
    }

    // An explicit selection uses only exact copies. Otherwise compare compatible variations.
    pub(crate) fn prepare(
        project: &Project,
        path: Option<&Path>,
        active: usize,
        revision: u64,
        exact: Option<BTreeMap<usize, usize>>,
    ) -> Result<Self> {
        let combined = exact.is_none();
        let (
            bulk::Bulk {
                mut copies,
                survivors,
                mapped,
                mut skipped,
            },
            original,
        ) = match exact {
            Some(copies) => (
                bulk::Bulk {
                    copies,
                    ..Default::default()
                },
                BTreeMap::new(),
            ),
            None => combined_copies(project, path)?,
        };

        let proposed = copies.len();
        ensure!(
            project.addon,
            "Only add-on projects support duplicate cleanup."
        );
        if copies.is_empty() && skipped.is_empty() {
            return Ok(Self::default());
        }
        let (mut protected, outfits) = outfit_protection(project, path, None)?;
        let blocked = build_protection(project)?;
        let stable = project.keep_ids_on_remove;
        let label = |i: usize| bulk::label(project, i);
        copies.retain(|&i, _| {
            let row = &project.items[i];
            let reason = if protected.contains(&i) {
                "Saved outfit reference"
            } else if let Some(&reason) = blocked.get(&i) {
                reason
            } else if !row.texture_gaps.is_empty() {
                "Missing texture slots"
            } else if stable && row.textures.len() > 26 {
                "Split drawable needs multiple reservations"
            } else if stable
                && row
                    .tags
                    .iter()
                    .any(|tag| project.removes_tag_from_build(tag))
            {
                "Excluded from export"
            } else {
                return true;
            };
            skipped.push((label(i), reason.to_owned()));
            false
        });
        if copies.is_empty() {
            return Ok(Self {
                skipped,
                outfits,
                ..Self::default()
            });
        }
        ensure!(
            !combined || copies.len() == proposed,
            "Protection changed. Review duplicates again."
        );
        protected.extend(blocked.into_keys());
        let removed: BTreeSet<_> = copies.keys().copied().collect();
        let marked: BTreeSet<_> = copies.iter().flat_map(|(&a, &b)| [a, b]).collect();
        let contents = contents(project, &marked)?;
        // The scan and preview can straddle an external save. Compare both
        // sides again before staging, including metadata and companion files.
        let hashes: BTreeMap<_, _> = marked.iter().copied().zip(&contents).collect();
        ensure!(
            if combined {
                marked.iter().all(|i| original.get(i) == Some(hashes[i]))
            } else {
                copies.iter().all(|(a, b)| hashes[a] == hashes[b])
            },
            "The proposed copies differ in content or metadata. Inspect the duplicates again."
        );
        let mut draft = project.clone();
        let mut added = 0;
        for (i, item) in survivors {
            ensure!(
                marked.contains(&i) && !removed.contains(&i),
                "Invalid retained row."
            );
            added += item
                .textures
                .len()
                .saturating_sub(draft.items[i].textures.len());
            draft.items[i] = item;
        }
        let scratch = stable.then(tempfile::tempdir).transpose()?;
        if let Some(dir) = &scratch {
            let mut blanks = BTreeMap::<usize, Item>::new();
            for (&i, &first) in &copies {
                progress::checkpoint()?;
                let row = &project.items[i];
                let blank = match blanks.entry(first) {
                    std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                    std::collections::btree_map::Entry::Vacant(entry) => {
                        entry.insert(row.reservation(dir.path(), row.index)?)
                    }
                };
                blank.index = row.index;
                draft.items[i] = blank.clone();
            }
        } else {
            let mut i = 0;
            draft.items.retain(|_| {
                let keep = !copies.contains_key(&i);
                i += 1;
                keep
            });
        }
        audit::check_cleanup_ids(project, &draft, &copies)?;
        let compacted = if stable {
            Vec::new()
        } else {
            removed.iter().copied().collect()
        };
        if !outfits.is_empty() {
            let (checked, layers) =
                protected_rows(project, path, Some((&draft.items, &compacted)))?;
            ensure!(
                protected == checked && outfits == layers,
                "Saved outfits changed during cleanup. Review the duplicates again."
            );
        }
        let resource = path
            .and_then(Path::file_stem)
            .and_then(|s| s.to_str())
            .unwrap_or("project");
        let mut cleanup = CleanupMapping::default();
        let (changes, shifted) = impacts(
            project,
            &draft,
            &removed,
            &protected,
            stable,
            resource,
            Some((&copies, &mapped, &mut cleanup)),
        )?;
        let keep = copies.get(&active).copied().unwrap_or(active);
        let index = if stable {
            keep
        } else {
            keep - compacted.partition_point(|&n| n < keep)
        };
        let completion = cleanup_message(stable, copies.len(), added, skipped.len());
        Ok(Self {
            copies,
            shifted,
            added,
            skipped,
            changes,
            outfits: outfits.clone(),
            pending: Some(Pending {
                cleanup: Some(cleanup),
                plan: Plan {
                    merge_layout: Default::default(),
                    mappings: Vec::new(),
                    items: draft.items,
                    index,
                    scratch,
                    contents,
                    protected,
                    compacted,
                    outfits,
                    summary: completion,
                    changes: Vec::new(),
                    textures: Vec::new(),
                },
                revision,
                marked,
                active,
            }),
        })
    }
}

impl Studio {
    pub(crate) fn review_all_duplicates(&mut self) -> Result<()> {
        self.stage_cleanup(None, "across the project")
    }

    pub(crate) fn review_cleanup(
        &mut self,
        copies: BTreeMap<usize, usize>,
        scope: &str,
    ) -> Result<()> {
        self.stage_cleanup(Some(copies), scope)
    }

    fn stage_cleanup(&mut self, exact: Option<BTreeMap<usize, usize>>, scope: &str) -> Result<()> {
        let combined = exact.is_none();
        let Cleanup {
            copies,
            shifted,
            added,
            changes,
            skipped,
            outfits,
            pending,
        } = Cleanup::prepare(
            &self.p,
            self.path.as_deref(),
            self.index,
            self.draft_revision,
            exact,
        )?;
        let Some(pending) = pending else {
            if skipped.is_empty() {
                self.message = "No removable copies found.".into();
            } else {
                self.port_review = Some(crate::port_view::Review::skipped_duplicates(
                    skipped, outfits,
                ));
            }
            return Ok(());
        };
        let stable = self.p.keep_ids_on_remove;
        let label = |i: usize| bulk::label(&self.p, i);
        let draft = &pending.plan;
        let compacted = &draft.compacted;
        let pairs = copies
            .iter()
            .map(|(&a, &b)| {
                let mut dest = label(b);
                let growth = draft.items[b - compacted.partition_point(|&n| n < b)]
                    .textures
                    .len()
                    .saturating_sub(self.p.items[b].textures.len());
                if growth > 0 {
                    let unit = if growth == 1 { "texture" } else { "textures" };
                    dest.push_str(&format!(" · +{growth} {unit} total"));
                }
                (label(a), dest)
            })
            .collect();
        let action = if stable {
            "Reserve blank slots"
        } else {
            "Remove rows"
        };
        let count = copies.len();
        let noun = if count == 1 { "copy" } else { "copies" };
        let ids = if shifted == 1 { "ID" } else { "IDs" };
        let summary =
            format!("{count} {noun} {scope} · {action} · {shifted} shifted {ids} · Ctrl+Z to undo");
        let summary = if combined {
            let unit = if added == 1 { "texture" } else { "textures" };
            format!(
                "{summary} · {added} new {unit} · {} kept separate",
                skipped.len()
            )
        } else {
            summary
        };
        self.port_review = Some(crate::port_view::Review::marked_merge(
            summary,
            [pairs, changes, skipped, outfits],
            pending,
        ));
        Ok(())
    }

    pub(crate) fn review_marked_merge(&mut self) -> Result<()> {
        let marked = self.tools.selected.clone();
        let mut plan = plan(&self.p, self.path.as_deref(), &marked, self.index)?;
        let garments = marked
            .iter()
            .map(|&i| {
                let action = if i == self.index {
                    "Keep"
                } else if plan.scratch.is_some() {
                    "Reserve blank slot"
                } else {
                    "Remove"
                };
                (
                    format!("#{} · {}", i + 1, crate::asset_leaf(&self.p.items[i].model)),
                    action.to_owned(),
                )
            })
            .collect();
        let rows = [
            garments,
            std::mem::take(&mut plan.changes),
            std::mem::take(&mut plan.textures),
            plan.outfits.clone(),
        ];
        let summary = std::mem::take(&mut plan.summary);
        self.port_review = Some(crate::port_view::Review::marked_merge(
            summary,
            rows,
            Pending {
                cleanup: None,
                plan,
                revision: self.draft_revision,
                marked,
                active: self.index,
            },
        ));
        Ok(())
    }

    pub(crate) fn merge_advanced_duplicates(&mut self) -> Result<()> {
        let pending = *self
            .port_review
            .take()
            .and_then(|r| r.merge)
            .context("Review the marked garments first")?;
        ensure!(
            pending.revision == self.draft_revision
                && pending.active == self.index
                && (pending.cleanup.is_some() || pending.marked == self.tools.selected),
            "Project, assets or saved outfit references changed. Review the duplicates again."
        );
        pending.verify_contents(&self.p)?;
        let Pending {
            cleanup,
            plan,
            active,
            ..
        } = pending;
        plan.verify_outfits(&self.p, self.path.as_deref(), &plan.items)?;
        progress::begin_commit()?;
        self.edit();
        if let Some(report) = &cleanup
            && let Some(entry) = report
                .merge_groups
                .iter()
                .flat_map(|group| &group.mappings)
                .find(|entry| entry.source_row == active && entry.source_variation == self.texture)
        {
            self.texture = entry.target_variation;
        }
        self.p.items = plan.items;
        self.index = plan.index;
        self.generated_variations.extend(plan.scratch);
        if self.wardrobe.mode == crate::wardrobe::Mode::Compare {
            self.change_browser(crate::wardrobe::Change::CloseComparison);
        }
        self.tools.reset_selection();
        self.message = if cleanup.is_some() {
            self.query = None;
            self.issues_only = false;
            self.wardrobe.reset();
            self.search_input.clear();
            plan.summary
        } else {
            "Merged compatible variants. Ctrl+Z restores the original garments.".into()
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_message_distinguishes_reserved_slots_and_skipped_rows() {
        assert_eq!(
            cleanup_message(true, 1, 2, 3),
            "1 slot reserved · 2 new textures · 3 skipped · Ctrl+Z to undo"
        );
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn unavailable_rows_keep_their_ids_and_do_not_block_other_groups(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let dir = tempfile::tempdir().unwrap();
            let file = |name: &str| dir.path().join(name).display().to_string();
            let mut s = Studio::blank(cx.focus_handle());
            s.p.addon = true;
            s.p.keep_ids_on_remove = false;
            let shirt = Item {
                model: file("shirt.ydd"),
                textures: vec![file("a.ytd")],
                gender: "female".into(),
                slot: "jbib".into(),
                ..Default::default()
            };
            std::fs::write(&shirt.model, b"model").unwrap();
            std::fs::write(&shirt.textures[0], b"tex").unwrap();
            s.p.items = vec![shirt; 6];
            s.p.items[2].textures = vec![file("missing.ytd")];
            s.p.items[3].model = file("missing.ydd");
            for row in &mut s.p.items[4..] {
                row.slot = "lowr".into();
            }
            use crate::wardrobe::{Change, Mode};
            s.tools.selected.extend([4, 5]);
            s.change_browser(Change::Layout(Mode::Grid));
            s.change_browser(Change::Layout(Mode::Compare));
            s.review_all_duplicates().unwrap();
            s.merge_advanced_duplicates().unwrap();
            assert!(s.wardrobe.mode == Mode::Grid);
            assert_eq!(s.p.items.len(), 5);
            assert_eq!(s.p.items[2].textures, [file("missing.ytd")]);
            assert_eq!(s.p.items[3].model, file("missing.ydd"));
            assert_eq!(s.p.items[4].slot, "lowr");
            s.review_all_duplicates().unwrap();
            assert!(s.port_review.as_ref().unwrap().merge.is_none());
            std::fs::write(file("missing.ytd"), b"tex").unwrap();
            std::fs::write(file("missing.ydd"), b"model").unwrap();
            s.review_all_duplicates().unwrap();
            s.merge_advanced_duplicates().unwrap();
            assert_eq!(s.p.items.len(), 2);
        });
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn bulk_review_rechecks_textures_then_combines_without_touching_sources(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            let dir = tempfile::tempdir().unwrap();
            let file = |name: &str| {
                let p = dir.path().join(name);
                std::fs::write(&p, name).unwrap();
                p.display().to_string()
            };
            let mut s = Studio::blank(cx.focus_handle());
            let row = Item {
                model: file("shirt.ydd"),
                textures: vec![file("a.ytd")],
                gender: "female".into(),
                slot: "jbib".into(),
                ..Default::default()
            };
            s.p.addon = true;
            s.p.keep_ids_on_remove = false;
            s.p.items = vec![row; 4];
            s.p.items[3].gender = "male".into();
            let b = file("b.ytd");
            s.p.items[1].textures = vec![b.clone()];
            s.index = 1;
            s.review_all_duplicates().unwrap();
            assert_eq!(s.p.items.len(), 4);
            std::fs::write(&b, "edit").unwrap();
            assert!(s.merge_advanced_duplicates().is_err());
            assert_eq!(s.p.items.len(), 4);
            std::fs::write(&b, "b.ytd").unwrap();
            s.review_all_duplicates().unwrap();
            let pending = s.port_review.as_ref().unwrap().merge.as_ref().unwrap();
            let json = serde_json::to_value(pending.report(&Vec::new()).unwrap()).unwrap();
            assert_eq!(json["version"], 2);
            let entries = json["merge_groups"][0]["mappings"].as_array().unwrap();
            assert_eq!(entries.len(), 3);
            assert_eq!(entries[1]["after"]["texture"], 1);
            assert_eq!(entries[2]["after"]["texture"], 0);
            s.merge_advanced_duplicates().unwrap();
            assert_eq!(s.texture, 1);
            assert_eq!(s.message, "2 copies removed · 1 new texture · 0 skipped · Ctrl+Z to undo");
            assert_eq!(s.p.items.len(), 2);
            assert_eq!(s.index, 0);
            assert_eq!(s.p.items[0].textures.len(), 2);
            assert_eq!(s.p.items[0].textures[1], b);
            assert_eq!(s.p.items[1].gender, "male");
            assert_eq!(std::fs::read(&b).unwrap(), b"b.ytd");
        });
    }

    #[test]
    fn cleanup_distinguishes_reserved_and_conditional_rows() -> Result<()> {
        let mut project = Project {
            items: vec![Item::default(); 3],
            ..Default::default()
        };
        project.items[0].reserved_drawable = true;
        project.items[1].tags.push("conditional-example".into());
        let reasons = build_protection(&project)?;
        assert_eq!(reasons[&0], "Reserved drawable");
        assert_eq!(reasons[&1], "Conditional tag");
        let (protected, _) = protected_rows(&project, None, None)?;
        assert_eq!(protected, BTreeSet::from([0, 1]));
        Ok(())
    }

    #[test]
    fn copy_destinations_follow_compaction_and_split_drawables() -> Result<()> {
        let mut project = Project {
            addon: true,
            items: vec![
                Item {
                    gender: "female".into(),
                    slot: "jbib".into(),
                    textures: vec!["map.ytd".into(); 27],
                    ..Default::default()
                };
                4
            ],
            ..Default::default()
        };
        let copies = BTreeMap::from([(1, 0), (3, 2)]);
        let removed = [1, 3].into();
        let mut after = project.clone();
        after.items.truncate(2);
        let (rows, _) = impacts(
            &project,
            &after,
            &removed,
            &BTreeSet::new(),
            false,
            "pack",
            Some((&copies, &BTreeMap::new(), &mut CleanupMapping::default())),
        )?;
        assert!(
            rows.iter()
                .any(|(l, r)| l.ends_with("pack/7") && r == "removed · use pack/3")
        );
        let mapped = BTreeMap::from([((1, 1), 26)]);
        let mut mapping = CleanupMapping::default();
        let (rows, _) = impacts(
            &project,
            &after,
            &removed,
            &BTreeSet::new(),
            false,
            "pack",
            Some((&copies, &mapped, &mut mapping)),
        )?;
        assert!(
            rows.iter()
                .any(|(l, r)| l.starts_with("#2 ") && r == "removed · use pack/0, pack/2")
        );
        // Stable cleanup skips split drawables. Each blank reserves one ID.
        for item in &mut project.items {
            item.textures.truncate(1);
        }
        let before = project.clone();
        for i in [1, 3] {
            project.items[i].reserved_drawable = true;
            project.items[i].textures.clear();
        }
        let (rows, _) = impacts(
            &before,
            &project,
            &removed,
            &BTreeSet::new(),
            true,
            "pack",
            Some((&copies, &BTreeMap::new(), &mut CleanupMapping::default())),
        )?;
        assert!(
            rows.iter()
                .any(|(l, r)| l.ends_with("pack/3") && r == "blank · use pack/2")
        );
        Ok(())
    }

    #[test]
    fn preview_checks_protected_ids_after_build_filters() -> Result<()> {
        let item = Item {
            gender: "female".into(),
            slot: "jbib".into(),
            ..Default::default()
        };
        let mut project = Project {
            addon: true,
            items: vec![item; 4],
            remove_from_build_tags: vec!["exclude".into()],
            ..Default::default()
        };
        project.items[0].tags.push("exclude".into());
        let mut after = project.clone();
        after.items.remove(2);
        let removed = [2].into();
        assert!(impacts(&project, &after, &removed, &[3].into(), false, "pack", None).is_err());
        let preview = impacts(
            &project,
            &after,
            &removed,
            &BTreeSet::new(),
            false,
            "pack",
            None,
        )?;
        assert!(
            preview
                .0
                .iter()
                .any(|(l, r)| l.starts_with("#4 ") && l.ends_with("pack/2") && r == "pack/1")
        );
        let mut reserved = project.clone();
        reserved.items[2].reserved_drawable = true;
        let stable = impacts(
            &project,
            &reserved,
            &removed,
            &[3].into(),
            true,
            "pack",
            None,
        )?;
        assert!(
            stable
                .0
                .iter()
                .any(|(l, r)| l.starts_with("#3 ") && l.ends_with("pack/1") && r == "blank")
        );
        assert_eq!(stable.1, 0);
        assert!(
            impacts(
                &project,
                &after,
                &removed,
                &BTreeSet::new(),
                true,
                "pack",
                None
            )
            .is_err()
        );
        Ok(())
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn pending_review_rejects_replaced_assets_and_changed_selection(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let dir = tempfile::tempdir().unwrap();
            let model = dir.path().join("shirt.ydd");
            std::fs::write(&model, b"model").unwrap();
            let mut s = Studio::blank(cx.focus_handle());
            s.p.addon = true;
            s.p.items = vec![
                Item {
                    gender: "female".into(),
                    slot: "jbib".into(),
                    model: model.display().to_string(),
                    ..Default::default()
                };
                2
            ];
            s.tools.selected = [0, 1].into();
            s.review_marked_merge().unwrap();
            std::fs::write(&model, b"other").unwrap();
            assert!(s.merge_advanced_duplicates().is_err());
            assert!(!s.dirty && s.port_review.is_none());
            s.review_marked_merge().unwrap();
            s.index = 1;
            assert!(s.merge_advanced_duplicates().is_err());
            assert_eq!(s.p.items.len(), 2);
            assert!(!s.dirty);
        });
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn exact_cleanup_rechecks_both_sides_and_does_not_commit_filtered_subsets(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            let dir = tempfile::tempdir().unwrap();
            let mut s = Studio::blank(cx.focus_handle());
            s.p.addon = true;
            s.p.items = (0..25)
                .map(|index| {
                    let file = dir.path().join(format!("shirt_{index}.ydd"));
                    std::fs::write(&file, b"same").unwrap();
                    Item {
                        model: file.display().to_string(),
                        gender: "female".into(),
                        slot: "jbib".into(),
                        index,
                        ..Default::default()
                    }
                })
                .collect();
            s.index = 24;
            for changed in [0, 24] {
                let copies = audit::exact_duplicates(&s.p.items).unwrap();
                assert_eq!(copies.len(), 24);
                s.review_cleanup(copies, "across the project").unwrap();
                assert_eq!(s.p.items.len(), 25);
                std::fs::write(&s.p.items[changed].model, b"edit").unwrap();
                assert!(s.merge_advanced_duplicates().is_err());
                assert!(!s.dirty && s.port_review.is_none());
                std::fs::write(&s.p.items[changed].model, b"same").unwrap();
            }
            let copies = audit::exact_duplicates(&s.p.items).unwrap();
            s.review_cleanup(copies, "across the project").unwrap();
            let review = s.port_review.as_mut().unwrap();
            review.step(2);
            review.append("shirt_23");
            s.merge_advanced_duplicates().unwrap();
            assert_eq!(s.message, "24 copies removed · 0 new textures · 0 skipped · Ctrl+Z to undo");
            assert_eq!(s.p.items.len(), 1);
            assert_eq!(s.index, 0);
            assert!(s.dirty && s.p.items[0].model.ends_with("shirt_0.ydd"));
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 25);
        });
    }

    #[test]
    fn review_lists_all_shifted_ids_and_routes_split_variations() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let asset = |name: String| -> Result<String> {
            let file = dir.path().join(&name);
            std::fs::write(&file, name.as_bytes())?;
            Ok(file.display().to_string())
        };
        let item = Item {
            model: asset("group.ydd".into())?,
            gender: "female".into(),
            slot: "jbib".into(),
            ..Default::default()
        };
        let mut p = Project {
            addon: true,
            items: vec![item; 18],
            ..Default::default()
        };
        let marked = [0, 1].into();
        let simple = plan(&p, None, &marked, 0)?;
        assert_eq!(simple.changes.len(), 17);
        assert_eq!(simple.mappings.len(), 2);
        assert!(
            simple
                .mappings
                .iter()
                .all(|m| m.file.is_none() && !m.check_appearance)
        );
        assert!(simple.changes.last().unwrap().0.starts_with("#18 "));
        p.items[0].textures = (0..26)
            .map(|i| asset(format!("{i}.ytd")))
            .collect::<Result<_>>()?;
        let mixed = plan(&p, None, &marked, 0)?;
        assert!(mixed.mappings.last().unwrap().check_appearance);
        assert!(mixed.summary.starts_with("Check appearance"));
        p.items[1].textures = vec![p.items[0].textures[19].clone(), asset("extra.ytd".into())?];
        let split = plan(&p, None, &marked, 0)?;
        assert!(split.summary.contains("27 textures (1 added, 1 reused)"));
        assert!(split.textures[26].1.starts_with("Reuse · "));
        assert!(split.textures[27].1.starts_with("Add · "));
        assert_eq!(split.textures.len(), 28);
        for i in 0..26 {
            assert!(split.textures[i].1.ends_with(&format!("/0 T{i}")));
        }
        assert!(split.textures[26].1.ends_with("/0 T19"));
        assert!(split.textures[27].1.ends_with(" T0"));
        assert_ne!(split.textures[27].1, "project/0 T0");
        assert_eq!(split.items[0].textures[26], p.items[1].textures[1]);
        Ok(())
    }

    #[test]
    fn plan_merges_unique_variants_without_touching_sources_and_detects_stale_inputs() -> Result<()>
    {
        let dir = tempfile::tempdir()?;
        let file = |name: &str| -> Result<String> {
            let path = dir.path().join(name);
            std::fs::write(&path, name)?;
            Ok(path.display().to_string())
        };
        let row = Item {
            gender: "male".into(),
            slot: "jbib".into(),
            model: file("shirt.ydd")?,
            textures: vec![file("a.ytd")?],
            ..Default::default()
        };
        let mut project = Project {
            addon: true,
            items: vec![row; 2],
            ..Default::default()
        };
        project.items[0].textures.push(file("b.ytd")?);
        let marked = [0, 1].into();
        project.items[0].index = 1;
        project.addon = false;
        assert!(
            plan(&project, None, &marked, 1)
                .is_err_and(|e| e.to_string().contains("replacement drawable IDs"))
        );
        project.addon = true;
        let draft = plan(&project, None, &marked, 1)?;
        assert_eq!(draft.index, 0);
        assert_eq!(draft.items.len(), 1);
        assert_eq!(draft.items[0].textures, project.items[0].textures);
        let report = serde_json::to_value(draft.report(1, &draft.changes))?;
        assert_eq!(report["keep_before"], 1);
        assert_eq!(report["keep_after"], 0);
        let slots = report["mappings"].as_array().unwrap();
        assert_eq!(slots.len(), 3);
        assert_eq!(slots[0]["after"], slots[2]["after"]);
        assert_eq!(slots[1]["after"]["texture"], 1);
        assert_eq!(slots[2]["before"]["drawable"], 1);
        assert_eq!(slots[2]["after"]["drawable"], 0);
        assert_eq!(project.items.len(), 2);
        std::fs::write(&project.items[0].textures[1], "updated")?;
        assert_ne!(draft.contents, contents(&project, &marked)?);
        project.items[0].reserved_textures.insert(1);
        assert!(plan(&project, None, &marked, 1).is_err());
        Ok(())
    }
}
