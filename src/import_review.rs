mod ids;
use super::*;
use anyhow::Context as _;
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Artwork {
    pub ink: crate::tattoo::Recovered,
    pub slots: std::collections::BTreeMap<String, String>,
    pub generated: Option<tempfile::TempDir>,
}

impl Artwork {
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty() && self.ink.designs.is_empty()
    }
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if !self.ink.designs.is_empty() {
            parts.push(format!(
                "{} tattoo or badge designs",
                self.ink.designs.len()
            ));
        }
        if !self.slots.is_empty() {
            parts.push(format!("{} makeup slots", self.slots.len()));
        }
        parts.join(" and ")
    }
}

pub(super) struct Review {
    pub(super) revision: u64,
    base: usize,
    artwork: Artwork,
    keep: Vec<bool>,
    page: usize,
    query: String,
    draft: Option<String>,
    visible: Vec<usize>,
    cursor: usize,
    reveal: bool,
    items: Vec<pack::Item>,
    warnings: Vec<String>,
    existing_paths: usize,
    matches: Vec<(usize, usize)>,
    skipped: BTreeSet<usize>,
}

pub(super) fn apply_compression(project: &Project, items: &mut [pack::Item]) {
    if project.auto_compress_imports {
        for item in items {
            if !item.reserved_drawable {
                item.auto_compress = true;
            }
        }
    }
}

const PAGE: usize = 4;

fn fallback_gender(model: &str) -> bool {
    let path = Path::new(model);
    let name = filename(model).to_ascii_lowercase();
    if let Some((prefix, _)) = name.split_once('^') {
        return !prefix.starts_with("mp_m_") && !prefix.starts_with("mp_f_");
    }
    !path
        .ancestors()
        .skip(1)
        .filter_map(|p| p.file_name()?.to_str())
        .any(|folder| {
            let folder = folder.to_ascii_lowercase();
            folder.starts_with("mp_f_freemode_01") || folder.starts_with("mp_m_freemode_01")
        })
}

impl Review {
    pub(super) fn has_matches(&self) -> bool {
        !self.matches.is_empty()
    }

    fn has_selection(&self) -> bool {
        self.items.len() > self.skipped.len() || self.keep.contains(&true)
    }

    fn filter(&mut self, text: String) {
        self.query = text.trim().to_owned();
        let search = LibraryQuery::from(self.query.as_str());
        self.visible.clear();
        self.visible.extend(
            self.items.iter().enumerate().filter_map(|(i, item)| {
                (self.query.is_empty() || search.matches(item)).then_some(i)
            }),
        );
        self.cursor = 0;
        self.reveal = true;
        self.draft = None;
    }

    pub(super) fn search_key(&mut self, key: &Keystroke) -> bool {
        if self.items.is_empty() {
            return false;
        }
        if key.key == "f3" || (key.modifiers.control && key.key == "f") {
            self.draft = Some(self.query.clone());
            return true;
        }
        let Some(draft) = self.draft.as_mut() else {
            return false;
        };
        match key.key.as_str() {
            "enter" => self.choose_rows(Action::ReviewSearch(true)),
            "escape" => self.draft = None,
            "backspace" => {
                draft.pop();
            }
            "a" if key.modifiers.control => draft.clear(),
            "space" => draft.push(' '),
            k if !key.modifiers.control && !key.modifiers.alt => {
                let text = key.key_char.as_deref().unwrap_or(k);
                if text.chars().count() == 1 {
                    draft.push_str(text);
                }
            }
            _ => {}
        }
        true
    }

    pub(super) fn choose_rows(&mut self, action: Action) {
        match action {
            Action::ReviewSearch(true) => {
                if let Some(q) = self.draft.take() {
                    self.filter(q)
                } else {
                    self.draft = Some(self.query.clone())
                }
            }
            Action::ReviewSearch(false) => self.filter(String::new()),
            Action::ReviewCursor(i) if i < self.visible.len() => {
                self.cursor = i;
                self.reveal = true;
            }
            Action::ToggleModel(i) => {
                let Ok(pos) = self.visible.binary_search(&i) else {
                    return;
                };
                self.cursor = pos;
                if !self.skipped.insert(i) {
                    self.skipped.remove(&i);
                }
            }
            Action::SelectModels(all) => {
                if all {
                    for i in &self.visible {
                        self.skipped.remove(i);
                    }
                } else {
                    self.skipped.extend(self.visible.iter().copied());
                }
            }
            Action::ArtworkPage(page) if page < self.keep.len().div_ceil(PAGE) => self.page = page,
            Action::ToggleArtwork(i) => {
                if let Some(keep) = self.keep.get_mut(i) {
                    *keep = !*keep;
                }
            }
            Action::SelectArtwork(all) => self.keep.fill(all),
            _ => {}
        }
    }

    pub(super) fn shortcut(&self, key: &str) -> Option<crate::Action> {
        use crate::Action::*;
        let selected = self.has_selection();
        match key {
            "escape" if !self.query.is_empty() => Some(ReviewSearch(false)),
            "escape" => Some(CancelReview),
            "g" | "x" if !self.items.is_empty() => Some(SelectModels(key == "g")),
            "up" => Some(ReviewCursor(self.cursor.saturating_sub(1))),
            "down" if self.cursor + 1 < self.visible.len() => Some(ReviewCursor(self.cursor + 1)),
            "home" => Some(ReviewCursor(0)),
            "end" => self.visible.len().checked_sub(1).map(ReviewCursor),
            "space" => self.visible.get(self.cursor).copied().map(ToggleModel),
            "a" | "n" if !self.keep.is_empty() => Some(SelectArtwork(key == "a")),
            "left" if self.page > 0 => Some(ArtworkPage(self.page - 1)),
            "right" if self.page + 1 < self.keep.len().div_ceil(PAGE) => {
                Some(ArtworkPage(self.page + 1))
            }
            "1" | "2" | "3" | "4" => {
                let index = self.page * PAGE + usize::from(key.as_bytes()[0] - b'1');
                (index < self.keep.len()).then_some(ToggleArtwork(index))
            }
            "enter" if selected => Some(CommitReview),
            "k" | "s" if !self.matches.is_empty() => Some(ChooseMatches(key == "s")),
            "m" if selected && !self.matches.is_empty() => Some(MergeReview),
            _ => None,
        }
    }
}

fn merge_preview_lines(
    preview: &Project,
    resource: &str,
    affected: BTreeSet<usize>,
) -> Result<Vec<[String; 4]>> {
    let (build, sources) = preview.fivem_build_plan()?;
    let ids = pack::impact::ExportIds::default();
    let mut lines = Vec::new();
    for row in affected {
        let source = preview.items.get(row).context("Missing merge preview row")?;
        let gender = match source.gender.as_str() {
            "female" => "F",
            "male" => "M",
            other => other,
        };
        let label = format!("{gender} · {}", source.slot);
        // The build compacts surviving rows in source order, including reservations.
        let Some(index) = sources.as_ref().map_or(Some(row), |s| s.binary_search(&row).ok()) else {
            lines.push([source.model.clone(), label, "Excluded".into(), "—".into()]);
            continue;
        };
        let item = &build.items[index];
        let base = build.layout().collection(resource, &item.gender, 0);
        for offset in (0..item.textures.len().max(1)).step_by(26) {
            let end = (offset + 26).min(item.textures.len());
            let mut count = end - offset;
            let location = if build.addon {
                ids.lookup(&build.items, index, offset, true, &base)
            } else {
                // Missing replacement colours do not move the drawable ID.
                count -= item.texture_gaps.range(offset..end).count();
                (offset == 0).then(|| ("Replacement".into(), item.index as usize, 0))
            };
            let (name, detail) = match location {
                Some((name, id, _)) if item.reserved_drawable => (name, format!("{id} · Reserved")),
                Some((name, id, _)) => (name, format!("{id} · {count}")),
                None => ("Review slot".into(), "—".into()),
            };
            lines.push([source.model.clone(), label.clone(), name, detail]);
        }
    }
    Ok(lines)
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn merge_preview_uses_export_collection_precedence() {
    let item = |gender: &str, collection: &str| pack::Item {
        gender: gender.into(),
        collection: collection.into(),
        slot: "jbib".into(),
        model: "coat.ydd".into(),
        ..Default::default()
    };
    let project = Project {
        addon: true,
        collection_name: "shared".into(),
        female_collection_name: "female_pack".into(),
        items: vec![item("male", ""), item("female", ""), item("female", "own")],
        ..Default::default()
    };
    let lines = merge_preview_lines(&project, "filename", [0, 1, 2].into()).unwrap();
    assert_eq!(lines[0], ["coat.ydd", "M · jbib", "shared", "0 · 0"]);
    assert_eq!(lines[1], ["coat.ydd", "F · jbib", "female_pack", "0 · 0"]);
    assert_eq!(lines[2], ["coat.ydd", "F · jbib", "own", "0 · 0"]);
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn merge_preview_uses_filtered_ids_and_keeps_reserved_slots() -> Result<()> {
    let item = |tag: &str, count| pack::Item {
        gender: "female".into(),
        slot: "jbib".into(),
        model: format!("folder/{tag}.ydd"),
        tags: vec![tag.into()],
        textures: vec!["colour.ytd".into(); count],
        ..Default::default()
    };
    let mut project = Project {
        addon: true,
        remove_from_build_tags: vec!["omit".into()],
        keep_empty_slot_tags: vec!["hold".into()],
        items: vec![item("omit", 2), item("hold", 27), item("keep", 27), item("last", 1)],
        ..Default::default()
    };
    let rows = merge_preview_lines(&project, "pack", [0, 1, 2].into())?;
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0], ["folder/omit.ydd", "F · jbib", "Excluded", "—"]);
    assert_eq!(rows[1], ["folder/hold.ydd", "F · jbib", "pack", "0 · Reserved"]);
    assert_eq!(rows[2], ["folder/keep.ydd", "F · jbib", "pack", "1 · 26"]);
    assert_eq!(rows[3], ["folder/keep.ydd", "F · jbib", "pack", "3 · 1"]);
    project.addon = false;
    project.items[0].index = 42;
    project.items[0].texture_gaps.insert(0);
    let rows = merge_preview_lines(&project, "pack", [0].into())?;
    assert_eq!(rows[0], ["folder/omit.ydd", "F · jbib", "Replacement", "42 · 1"]);
    Ok(())
}

fn merge_import_pair(
    existing: &pack::Item,
    incoming: &pack::Item,
    project: &Project,
) -> Option<pack::Item> {
    // A saved model-only look requires an empty texture list. Introducing a
    // first YTD or absorbing a model-only variant loses that choice.
    if existing.textures.is_empty() != incoming.textures.is_empty() {
        return None;
    }
    // A union of tags must never hide the incoming garment or change what
    // metadata is exported for either half of the pair.
    let rules = |item: &pack::Item| {
        project::MetadataRule::ALL.map(|rule| {
            item.tags
                .iter()
                .any(|tag| project.omits_metadata_for_tag(rule, tag))
        })
    };
    if [existing, incoming].iter().any(|item| {
        !item.texture_gaps.is_empty()
            || item.first_person_mask.as_ref().is_some_and(|m| m.custom.is_some())
            || item.tags.iter().any(|tag| {
                tag.starts_with("conditional-")
                    || project.removes_tag_from_build(tag)
                    || project.keeps_tag_as_empty_slot(tag)
            })
    }) || rules(existing) != rules(incoming)
    {
        return None;
    }
    audit::merge_for_export(
        &[existing.clone(), incoming.clone()],
        &[0, 1].into(),
        0,
        project.addon,
    )
    .ok()
    .filter(|item| item.textures.len() <= 26)
}

// Match indices address the original concatenated list, even when the
// selection is filtered. Resolve links on just the rows that will be present.
fn import_linked_rows(
    existing: &[pack::Item],
    incoming: &[pack::Item],
    skipped: &BTreeSet<usize>,
) -> Result<BTreeSet<usize>> {
    let base = existing.len();
    let (indices, selected): (Vec<_>, Vec<_>) = existing
        .iter()
        .chain(incoming)
        .enumerate()
        .filter(|&(i, _)| i < base || !skipped.contains(&(i - base)))
        .unzip();
    let mut linked = BTreeSet::new();
    pack::visit_build_links(&selected, |a, b| {
        linked.extend([indices[a], indices[b]]);
    })?;
    Ok(linked)
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn import_merge_keeps_replacement_ids_and_model_only_looks() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let model = dir.path().join("shirt.ydd");
    let texture = dir.path().join("fabric.ytd");
    std::fs::write(&model, b"model")?;
    std::fs::write(&texture, b"fabric")?;
    let existing = pack::Item {
        model: model.display().to_string(),
        gender: "female".into(),
        slot: "jbib".into(),
        index: 1,
        ..Default::default()
    };
    let mut incoming = existing.clone();
    let mut project = Project::default();
    project.addon = false;
    assert!(merge_import_pair(&existing, &incoming, &project).is_some());
    incoming.index = 2;
    assert!(merge_import_pair(&existing, &incoming, &project).is_none());
    project.addon = true;
    assert!(merge_import_pair(&existing, &incoming, &project).is_some());
    incoming.textures.push(texture.display().to_string());
    assert!(merge_import_pair(&existing, &incoming, &project).is_none());
    assert!(merge_import_pair(&incoming, &existing, &project).is_none());
    let mut same = incoming.clone();
    project.auto_compress_imports = true;
    apply_compression(&project, std::slice::from_mut(&mut same));
    assert!(same.auto_compress);
    assert!(merge_import_pair(&incoming, &same, &project).is_none());
    assert!(merge_import_pair(&same, &same, &project).unwrap().auto_compress);
    project.auto_compress_imports = false;
    incoming.textures.clear();
    project.remove_from_build_tags.push("ignore".into());
    project.keep_empty_slot_tags.push("blank".into());
    for tag in ["Ignore", "blank", "conditional-id:shirt"] {
        incoming.tags = vec![tag.into()];
        assert!(merge_import_pair(&existing, &incoming, &project).is_none());
        assert!(merge_import_pair(&incoming, &existing, &project).is_none());
    }
    incoming.tags = vec!["private".into()];
    for rule in project::MetadataRule::ALL {
        project.metadata_tag_rules.clear();
        project.metadata_tag_rules.insert(rule, incoming.tags.clone());
        assert!(merge_import_pair(&existing, &incoming, &project).is_none());
        assert!(merge_import_pair(&incoming, &existing, &project).is_none());
        assert!(merge_import_pair(&incoming, &incoming, &project).is_some());
    }
    Ok(())
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn import_links_keep_original_indices_after_skips() -> Result<()> {
    let mask = pack::Item {
        gender: "female".into(),
        slot: "berd".into(),
        tags: vec!["hides-hair".into()],
        ..Default::default()
    };
    let hair = pack::Item {
        gender: "female".into(),
        slot: "hair".into(),
        alternates: vec!["alternate.ydd".into()],
        ..Default::default()
    };
    let incoming = [pack::Item::default(), hair];
    let existing = [mask];
    assert_eq!(
        import_linked_rows(&existing, &incoming, &[0].into())?,
        [0, 2].into()
    );
    assert!(import_linked_rows(&existing, &incoming, &[1].into())?.is_empty());
    Ok(())
}

impl Studio {
    pub(super) fn review_import(&mut self, paths: &[PathBuf], always_review: bool) -> Result<()> {
        let (items, warnings, existing_paths, artwork) = self.scan_import(paths)?;
        let matches = audit::import_matches(&self.p.items, &items)?;
        progress::checkpoint()?;
        if !always_review && matches.is_empty() {
            progress::begin_commit()?;
            self.finish_import(items, warnings, existing_paths, Default::default(), artwork);
            return Ok(());
        }
        self.review = Some(Review {
            revision: self.draft_revision,
            base: self.p.items.len(),
            page: 0,
            query: String::new(),
            draft: None,
            visible: (0..items.len()).collect(),
            cursor: 0,
            reveal: true,
            keep: vec![true; artwork.ink.designs.len() + artwork.slots.len()],
            artwork,
            items,
            warnings,
            existing_paths,
            matches,
            skipped: BTreeSet::new(),
        });
        self.message = "Review the selection before importing.".into();
        Ok(())
    }

    pub(super) fn choose_matches(&mut self, skip: bool) -> Result<()> {
        let review = self.review.as_mut().context("No pending import")?;
        for &(idx, _) in &review.matches {
            if review.visible.binary_search(&idx).is_err() {
                continue;
            }
            if skip {
                review.skipped.insert(idx);
            } else {
                review.skipped.remove(&idx);
            }
        }
        Ok(())
    }

    pub(super) fn commit_review(&mut self, merge: bool) -> Result<()> {
        self.prepare_import(merge, None)
    }

    pub(super) fn apply_folder_review(&mut self, approved: &batch_review::BatchReview) -> Result<()> {
        self.prepare_import(true, Some(approved))
    }

    fn prepare_import(&mut self, merge: bool, approved: Option<&batch_review::BatchReview>) -> Result<()> {
        use batch_review::{BatchContent, BatchReview};
        let review = self.review.as_mut().context("No pending import")?;
        anyhow::ensure!(
            review.base == self.p.items.len() && review.revision == self.draft_revision,
            "Project changed. Cancel and scan the folder again."
        );
        anyhow::ensure!(review.has_selection(), "Select an item or cancel.");
        if !review.skipped.is_empty() && review.items.len() > review.skipped.len() {
            let mut split = None;
            pack::visit_build_links(&review.items, |a, b| {
                if review.skipped.contains(&a) != review.skipped.contains(&b) {
                    split.get_or_insert((a, b));
                }
            })?;
            if let Some((a, b)) = split {
                anyhow::bail!(
                    "Keep or skip linked models {} and {} together.",
                    a + 1,
                    b + 1
                );
            }
        }
        let mut replacements = std::collections::BTreeMap::new();
        let mut absorbed = BTreeSet::new();
        let mut separate = 0;
        let base = self.p.items.len();
        if merge {
            apply_compression(&self.p, &mut review.items);
            let linked = import_linked_rows(&self.p.items, &review.items, &review.skipped)?;
            let mut alternatives = std::collections::HashMap::<usize, Vec<usize>>::new();
            let mut by_size = None;
            for &(idx, original) in &review.matches {
                progress::checkpoint()?;
                if review.skipped.contains(&idx) {
                    continue;
                }
                if linked.contains(&(base + idx)) {
                    separate += 1;
                    continue;
                }
                let incoming = &review.items[idx];
                let candidates = alternatives.entry(original).or_insert_with(|| {
                    if original >= base && review.skipped.contains(&(original - base)) {
                        Vec::new()
                    } else {
                        vec![original]
                    }
                });
                let try_target = |target: usize| {
                    if linked.contains(&target) {
                        return None;
                    }
                    let existing = replacements.get(&target).unwrap_or_else(|| {
                        if target < base {
                            &self.p.items[target]
                        } else {
                            &review.items[target - base]
                        }
                    });
                    merge_import_pair(existing, incoming, &self.p).map(|item| (target, item))
                };
                // Keep earlier compatible targets available across interleaved
                // collections. The scan reports only the first existing match.
                let mut found = candidates.iter().copied().find_map(try_target);
                if found.is_none() && original < base {
                    if by_size.is_none() {
                        let mut sizes = std::collections::HashMap::<u64, Vec<usize>>::new();
                        for (i, row) in self.p.items.iter().enumerate() {
                            progress::checkpoint()?;
                            if let Ok(meta) = std::fs::metadata(&row.model) {
                                sizes.entry(meta.len()).or_default().push(i);
                            }
                        }
                        by_size = Some(sizes);
                    }
                    // Size is only a prefilter. The pair check compares bytes.
                    if let Ok(meta) = std::fs::metadata(&incoming.model)
                        && let Some(rows) = by_size.as_ref().and_then(|m| m.get(&meta.len()))
                    {
                        found = rows.iter().copied().filter(|&i| {
                            let row = &self.p.items[i];
                            row.gender == incoming.gender && row.slot == incoming.slot
                                && row.suffix == incoming.suffix && !candidates.contains(&i)
                        }).find_map(try_target);
                    }
                }
                if let Some((target, item)) = found {
                    if !candidates.contains(&target) {
                        candidates.push(target);
                    }
                    replacements.insert(target, item);
                    absorbed.insert(idx);
                } else {
                    separate += usize::from(!candidates.is_empty());
                    candidates.push(base + idx);
                }
            }
        }
        if merge && !review.matches.is_empty() {
            let mut preview = self.p.clone();
            for (&row, item) in &replacements {
                if row < base {
                    preview.items[row] = item.clone();
                }
            }
            let incoming = review
                .items
                .iter()
                .enumerate()
                .filter(|(row, _)| !review.skipped.contains(row) && !absorbed.contains(row))
                .map(|(row, item)| replacements.get(&(base + row)).unwrap_or(item).clone())
                .collect::<Vec<_>>();
            let mut affected = BTreeSet::new();
            affected.extend(replacements.keys().copied().filter(|&idx| idx < base));
            if preview.addon && preview.fill_reserved_ids {
                affected.extend(preview.import_with_reservations(incoming).1);
            } else {
                preview.items.extend(incoming);
            }
            affected.extend(base..preview.items.len());
            if base == 0 && preview.addon {
                preview.recover_group_folders();
            }
            let resource = self
                .path
                .as_ref()
                .and_then(|p| p.file_stem()?.to_str())
                .unwrap_or("pack");
            let shifted = ids::changes(&self.p, &preview, resource)?;
            let outfits = outfit::impact::saved_outfits(
                self.path.as_deref(), &self.p, &preview, &affected,
            )?;
            let rows = merge_preview_lines(&preview, resource, affected)?;
            let tables = [rows, shifted, outfits];
            let mut summary = format!(
                "{} merged · {separate} kept separate · {} project rows",
                absorbed.len(),
                preview.items.len()
            );
            // Include the original files even for rows absorbed by a match.
            // An edit to a dictionary can leave every displayed ID unchanged.
            let mut inputs = std::collections::BTreeMap::new();
            let incoming = review.items.iter().enumerate()
                .filter(|(idx, _)| !review.skipped.contains(idx))
                .map(|(_, item)| item);
            let existing = replacements.keys().filter_map(|&idx| self.p.items.get(idx));
            let mut verify = |path: &str| -> Result<()> {
                progress::checkpoint()?;
                if !inputs.contains_key(path) {
                    let digest = outfit::digest(Path::new(path))
                        .with_context(|| format!("Cannot verify {}", filename(path)))?;
                    inputs.insert(path.to_owned(), digest);
                }
                Ok(())
            };
            for source in incoming.chain(existing) {
                let mut item = source.clone();
                for path in project::item_paths_for_mode(&mut item, self.p.addon) {
                    verify(path)?;
                }
            }
            let mut keep = review.keep.iter().copied();
            let mut artwork_count = 0;
            for design in &review.artwork.ink.designs {
                if keep.next().unwrap_or(false) {
                    verify(&design.png)?;
                    if !design.template.is_empty() {
                        verify(&design.template)?;
                    }
                    artwork_count += 1;
                }
            }
            for path in review.artwork.slots.values() {
                if keep.next().unwrap_or(false) {
                    verify(path)?;
                    artwork_count += 1;
                }
            }
            if artwork_count > 0 {
                summary.push_str(&format!(" · Artwork {artwork_count}"));
            }
            let confirmed = approved.is_some_and(|prior| {
                prior.summary == summary && prior.inputs == inputs
                    && matches!(&prior.content, BatchContent::Folder(old) if old.tables == tables)
            });
            if !confirmed {
                self.batch_review = Some(Box::new(BatchReview {
                    title: "Preview folder merge",
                    summary,
                    content: BatchContent::Folder(batch_review::FolderImpact::new(tables)),
                    inputs,
                    refreshed: approved.is_some(),
                    page: 0,
                }));
                return Ok(());
            }
        }
        progress::begin_commit()?;
        let Review {
            mut artwork,
            keep,
            mut items,
            warnings,
            existing_paths,
            skipped,
            ..
        } = self.review.take().unwrap();
        // Row order is saved designs followed by alphabetically sorted slots.
        let mut keep = keep.into_iter();
        artwork.ink.designs.retain(|_| keep.next().unwrap_or(false));
        artwork.slots.retain(|_, _| keep.next().unwrap_or(false));
        for (target, item) in replacements.split_off(&base) {
            items[target - base] = item;
        }
        let mut idx = 0;
        items.retain(|_| {
            let keep = !skipped.contains(&idx) && !absorbed.contains(&idx);
            idx += 1;
            keep
        });
        self.finish_import(
            items,
            warnings,
            existing_paths + skipped.len(),
            replacements,
            artwork,
        );
        if merge {
            self.message.push_str(&format!(
                " Merged {} matches. Kept {separate} separate.",
                absorbed.len()
            ));
        }
        Ok(())
    }

    pub(super) fn import_panel(
        &mut self,
        scroll: &UniformListScrollHandle,
        cx: &mut Context<Self>,
    ) -> Div {
        use crate::Action::*;
        let review = self.review.as_mut().unwrap();
        if std::mem::take(&mut review.reveal) && !review.visible.is_empty() {
            scroll.scroll_to_item(review.cursor, ScrollStrategy::Center);
        }
        let selected = review.items.len() - review.skipped.len();
        let fallback = review
            .items
            .iter()
            .enumerate()
            .filter(|(row, item)| !review.skipped.contains(row) && fallback_gender(&item.model))
            .count();
        let mut panel = col()
            .flex_1()
            .min_h_0()
            .p_6()
            .child(div().text_2xl().child("Review folder"))
            .child(note(format!(
                "{} inferred · {fallback} using fallback ({}) · Save to copy loose assets",
                selected - fallback,
                if self.p.female { "female" } else { "male" }
            )))
            .child(note(format!(
                "Selected models   {selected}   ·   Matches   {}   ·   Already linked   {}",
                review.matches.len(),
                review.existing_paths
            )));
        if !review.artwork.is_empty() {
            let total = review.keep.len();
            let included = review.keep.iter().filter(|&&v| v).count();
            let pages = total.div_ceil(PAGE);
            let mut bar = row()
                .child(
                    div()
                        .flex_1()
                        .child(format!("Artwork   {included} / {total}")),
                )
                .child(Self::button("All   A", SelectArtwork(true), false, cx))
                .child(Self::button("None   N", SelectArtwork(false), false, cx));
            if pages > 1 {
                bar = bar
                    .when(review.page > 0, |r| {
                        r.child(Self::button(
                            "Previous   ←",
                            ArtworkPage(review.page.saturating_sub(1)),
                            false,
                            cx,
                        ))
                    })
                    .child(note(format!("{} / {pages}", review.page + 1)))
                    .when(review.page + 1 < pages, |r| {
                        r.child(Self::button(
                            "Next   →",
                            ArtworkPage(review.page + 1),
                            false,
                            cx,
                        ))
                    });
            }
            panel = panel.child(bar);
            let first = review.page * PAGE;
            for i in first..total.min(first + PAGE) {
                let label = if let Some(d) = review.artwork.ink.designs.get(i) {
                    format!(
                        "{} · {} · {}",
                        if d.spec.badge { "Badge" } else { "Tattoo" },
                        d.spec.name,
                        d.spec.collection_name()
                    )
                } else {
                    format!(
                        "Makeup · {}",
                        review
                            .artwork
                            .slots
                            .keys()
                            .nth(i - review.artwork.ink.designs.len())
                            .unwrap()
                    )
                };
                let keep = review.keep[i];
                panel = panel.child(
                    row()
                        .child(
                            Self::button(
                                if keep { "Included" } else { "Skipped" },
                                ToggleArtwork(i),
                                keep,
                                cx,
                            )
                            .id(("artwork", i)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .child(format!("{}   {label}", i - first + 1)),
                        ),
                );
            }
        }
        if !review.items.is_empty() {
            if let Some(text) = &review.draft {
                panel = panel.child(
                    row().child(
                        div()
                            .flex_1()
                            .truncate()
                            .child(format!("Find models   {text}▏")),
                    ),
                );
            } else if !review.query.is_empty() {
                panel = panel.child(
                    row()
                        .child(div().flex_1().truncate().child(format!(
                            "{} shown for ‘{}’   ·   Import includes all selected models",
                            review.visible.len(),
                            review.query
                        )))
                        .child(Self::button("Clear   Esc", ReviewSearch(false), false, cx)),
                );
            }
            panel = panel
                .child(
                    row()
                        .child(Self::button(
                            if review.draft.is_some() {
                                "Apply   Enter"
                            } else {
                                "Find   Ctrl+F"
                            },
                            ReviewSearch(true),
                            false,
                            cx,
                        ))
                        .child(note("↑ ↓   Space").flex_1())
                        .child(Self::button("All shown   G", SelectModels(true), false, cx))
                        .child(Self::button(
                            "None shown   X",
                            SelectModels(false),
                            false,
                            cx,
                        ))
                        .when(!review.matches.is_empty(), |r| {
                            r.child(Self::button(
                                "Keep matches   K",
                                ChooseMatches(false),
                                false,
                                cx,
                            ))
                            .child(Self::button(
                                "Skip matches   S",
                                ChooseMatches(true),
                                false,
                                cx,
                            ))
                        }),
                )
                .child(
                    uniform_list(
                        "import-models",
                        review.visible.len(),
                        cx.processor(|s, range: std::ops::Range<usize>, _, cx| {
                            let Some(review) = s.review.as_ref() else {
                                return Vec::new();
                            };
                            range
                                .map(|pos| {
                                    let i = review.visible[pos];
                                    let incoming = &review.items[i];
                                    let matched = review
                                        .matches
                                        .binary_search_by_key(&i, |&(index, _)| index)
                                        .ok()
                                        .map(|k| review.matches[k].1);
                                    let subtitle = match matched {
                                        Some(other) if other < s.p.items.len() => {
                                            format!("Matches project · {}", s.p.items[other].model)
                                        }
                                        Some(other) => format!(
                                            "Matches folder row {} · {}",
                                            other - s.p.items.len() + 1,
                                            review.items[other - s.p.items.len()].model
                                        ),
                                        None => incoming.model.clone(),
                                    };
                                    let keep = !review.skipped.contains(&i);
                                    row()
                                        .id(("review-model", i))
                                        .w_full()
                                        .p_2()
                                        .gap_3()
                                        .when(pos == review.cursor, |r| r.bg(rgb(PANEL)))
                                        .child(note(format!("{}", i + 1)))
                                        .child(
                                            col()
                                                .flex_1()
                                                .min_w_0()
                                                .gap_1()
                                                .child(div().truncate().child(format!(
                                                    "{}{} · {} · Textures   {}",
                                                    if fallback_gender(&incoming.model) {
                                                        "Fallback · "
                                                    } else {
                                                        ""
                                                    },
                                                    filename(&incoming.model),
                                                    incoming.gender,
                                                    incoming.textures.len()
                                                )))
                                                .child(note(subtitle).truncate()),
                                        )
                                        .child(Self::button(
                                            if keep {
                                                "Included · Skip"
                                            } else {
                                                "Skipped · Keep"
                                            },
                                            ToggleModel(i),
                                            false,
                                            cx,
                                        ))
                                })
                                .collect()
                        }),
                    )
                    .track_scroll(scroll)
                    .flex_1()
                    .min_h_0(),
                );
        } else {
            panel = panel.child(div().flex_1());
        }
        panel.child(
            row()
                .justify_end()
                .child(Self::button("Cancel   Esc", CancelReview, false, cx))
                .when(review.has_selection(), |r| {
                    r.when(!review.matches.is_empty(), |r| {
                        r.child(Self::button("Preview merge   M", MergeReview, false, cx))
                    })
                    .child(Self::button(
                        "Import selected   Enter",
                        CommitReview,
                        true,
                        cx,
                    ))
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{KeyDownEvent, review_key};

    #[test]
    fn review_keys_require_deliberate_confirmation() {
        let accepts = |name, is_held, text| {
            review_key(
                &KeyDownEvent {
                    keystroke: gpui::Keystroke::parse(name).unwrap(),
                    is_held,
                    prefer_character_input: false,
                },
                text,
            )
            .is_some()
        };
        for text in [false, true] {
            assert!(accepts("enter", false, text));
            assert!(accepts("down", true, text));
            assert!(!accepts("enter", true, text));
            assert!(!accepts("escape", true, text));
            assert!(!accepts("ctrl-enter", false, text));
            assert!(!accepts("alt-enter", false, text));
            assert!(!accepts("ctrl-s", false, text));
        }
        for name in ["space", "m", "shift-m"] {
            assert!(accepts(name, true, true));
            assert!(!accepts(name, true, false));
        }
    }
}
