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
    // Saved designs precede alphabetically sorted makeup slots in both reviews.
    pub(super) fn select(&mut self, mut keep: impl Iterator<Item = bool>) {
        self.ink.designs.retain(|_| keep.next().unwrap_or(false));
        self.slots.retain(|_, _| keep.next().unwrap_or(false));
    }

    pub(super) fn apply(mut self, project: &mut Project) {
        project.tattoo_outputs.merge_formats(
            &mut project.tattoos,
            &mut self.ink.designs,
            self.ink.outputs,
        );
        project.tattoos_dump |= self.ink.dump;
        project.tattoos.extend(self.ink.designs);
        project.makeup.extend(self.slots);
    }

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

#[cfg_attr(test, derive(Default))]
pub(super) struct Review {
    pub(super) revision: u64,
    base: usize,
    artwork: Artwork,
    keep: Vec<bool>,
    included_artwork: usize,
    page: usize,
    query: String,
    draft: Option<ui::TextInput>,
    visible: Vec<usize>,
    hidden_selected: usize,
    cursor: usize,
    reveal: bool,
    items: Vec<pack::Item>,
    warnings: Vec<String>,
    existing_paths: usize,
    matches: Vec<(usize, usize)>,
    skipped: BTreeSet<usize>,
    fallback: Vec<bool>,
    selected_fallback: usize,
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
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let prefix = name.rsplit_once('^').map_or("", |(prefix, _)| prefix);
    pack::prefix_gender(prefix).is_none() && path.parent().and_then(pack::folder_gender).is_none()
}

impl Review {
    fn accessibility(&self) -> String {
        if let Some(draft) = &self.draft {
            let selection = if draft.selection().is_some() { "Selection active. " } else { "" };
            return format!("Folder search. {}. {selection}Enter filters. Escape cancels.", draft.text);
        }
        let mut parts = vec!["Review folder".to_owned()];
        if let Some(&i) = self.visible.get(self.cursor) {
            let item = &self.items[i];
            let state = if self.skipped.contains(&i) {
                "Skipped"
            } else {
                "Included"
            };
            parts.push(format!(
                "{} of {}. {}. {}. {state}",
                self.cursor + 1,
                self.visible.len(),
                filename(&item.model),
                item.gender
            ));
            if self.fallback[i] {
                parts.push("Project default gender".into());
            }
            let matched = item
                .textures
                .len()
                .saturating_sub(item.reserved_textures.len());
            parts.push(if matched == 0 {
                "No matching YTD".into()
            } else {
                format!("{matched} matched textures")
            });
            if self
                .matches
                .binary_search_by_key(&i, |&(index, _)| index)
                .is_ok()
            {
                parts.push("Duplicate model".into());
            }
            parts.push("Space toggles this model".into());
        } else if !self.items.is_empty() {
            parts.push("No matching models. Escape clears the filter".into());
        }
        if !self.items.is_empty() {
            parts.push(format!(
                "{} models selected, {} hidden",
                self.items.len() - self.skipped.len(),
                self.hidden_selected
            ));
        }
        if !self.keep.is_empty() {
            parts.push(format!(
                "{} of {} artwork items selected. Page {} of {}",
                self.included_artwork,
                self.keep.len(),
                self.page + 1,
                self.keep.len().div_ceil(PAGE)
            ));
        }
        for (row, &keep) in self
            .keep
            .iter()
            .skip(self.page * PAGE)
            .take(PAGE)
            .enumerate()
        {
            let i = self.page * PAGE + row;
            let name = self
                .artwork
                .ink
                .designs
                .get(i)
                .map(|d| d.spec.name.as_str())
                .or_else(|| {
                    self.artwork
                        .slots
                        .keys()
                        .nth(i - self.artwork.ink.designs.len())
                        .map(String::as_str)
                })
                .unwrap_or("Artwork");
            parts.push(format!(
                "{} toggles {name}, {}",
                row + 1,
                if keep { "included" } else { "skipped" }
            ));
        }
        if let Some(first) = self.warnings.first() {
            parts.push(format!("{} scan warnings. {first}", self.warnings.len()));
        }
        parts.push(
            if self.has_selection() {
                "Enter imports selected items"
            } else {
                "Import disabled"
            }
            .into(),
        );
        parts.join(". ")
    }

    pub(super) fn has_matches(&self) -> bool {
        !self.matches.is_empty()
    }

    fn has_selection(&self) -> bool {
        self.items.len() > self.skipped.len() || self.included_artwork > 0
    }

    // The review's paths stay fixed until commit. Update counts only on transitions.
    fn set_skipped(&mut self, i: usize, skip: bool) {
        if skip {
            if self.skipped.insert(i) && self.fallback[i] {
                self.selected_fallback -= 1;
            }
        } else if self.skipped.remove(&i) && self.fallback[i] {
            self.selected_fallback += 1;
        }
    }

    fn filter(&mut self, text: String) {
        self.query = text.trim().to_owned();
        let search = LibraryQuery::from(self.query.as_str());
        self.visible.clear();
        // Only visible selections can change until the next filter.
        self.hidden_selected = 0;
        for (i, item) in self.items.iter().enumerate() {
            if self.query.is_empty() || search.matches(item) {
                self.visible.push(i);
            } else if !self.skipped.contains(&i) {
                self.hidden_selected += 1;
            }
        }
        self.cursor = 0;
        self.reveal = true;
        self.draft = None;
    }

    pub(super) fn search_key(
        &mut self,
        event: &KeyDownEvent,
        read_clipboard: impl FnOnce() -> Option<String>,
        write_clipboard: impl FnOnce(String),
    ) -> bool {
        let key = &event.keystroke;
        if self.items.is_empty() {
            return false;
        }
        if (key.key == "f3" && key.modifiers == Modifiers::default())
            || (key.key == "f" && key.modifiers == Modifiers::control())
        {
            if self.draft.is_none() {
                self.choose_rows(Action::ReviewSearch(true));
            }
            return true;
        }
        let Some(draft) = self.draft.as_mut() else {
            return false;
        };
        match key.key.as_str() {
            "enter" => self.choose_rows(Action::ReviewSearch(true)),
            "escape" => self.draft = None,
            "v" if key.modifiers.control && event.is_held => {}
            _ => {
                draft.handle_key(event, read_clipboard, write_clipboard);
            }
        }
        true
    }

    pub(super) fn choose_rows(&mut self, action: Action) {
        match action {
            Action::ReviewSearch(true) => {
                if let Some(q) = self.draft.take() {
                    self.filter(q.text)
                } else {
                    self.draft = Some(ui::TextInput::new(self.query.clone()))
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
                self.set_skipped(i, !self.skipped.contains(&i));
            }
            Action::SelectModels(all) => {
                for pos in 0..self.visible.len() {
                    self.set_skipped(self.visible[pos], !all);
                }
            }
            Action::ArtworkPage(page) if page < self.keep.len().div_ceil(PAGE) => self.page = page,
            Action::ToggleArtwork(i) => {
                if let Some(keep) = self.keep.get_mut(i) {
                    if *keep {
                        self.included_artwork -= 1;
                    } else {
                        self.included_artwork += 1;
                    }
                    *keep = !*keep;
                }
            }
            Action::SelectArtwork(all) => {
                self.keep.fill(all);
                self.included_artwork = if all { self.keep.len() } else { 0 };
            }
            _ => {}
        }
    }

    pub(super) fn shortcut(&self, key: &str) -> Option<crate::Action> {
        use crate::Action::*;
        let selected = self.has_selection();
        match key {
            "escape" if !self.query.is_empty() => Some(ReviewSearch(false)),
            "escape" => Some(CancelReview),
            "g" | "x" if !self.visible.is_empty() => Some(SelectModels(key == "g")),
            "up" => Some(ReviewCursor(self.cursor.saturating_sub(1))),
            "down" if self.cursor + 1 < self.visible.len() => Some(ReviewCursor(self.cursor + 1)),
            "pageup" => Some(ReviewCursor(self.cursor.saturating_sub(10))),
            "pagedown" => Some(ReviewCursor(
                (self.cursor + 10).min(self.visible.len().checked_sub(1)?),
            )),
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
    hashes: &std::cell::RefCell<std::collections::HashMap<String, [u8; 32]>>,
) -> Option<pack::Item> {
    // A saved model-only look requires an empty texture list. Introducing a
    // first YTD or absorbing a model-only variant loses that choice.
    if existing.textures.is_empty() != incoming.textures.is_empty()
        || (!project.addon && existing.index != incoming.index)
        || existing.collection != incoming.collection
        || existing.source_group != incoming.source_group
    {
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
    audit::merge_cached(
        &[existing.clone(), incoming.clone()],
        &[0, 1].into(),
        0,
        hashes,
        |_, _, _| {},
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
    let hashes = Default::default();
    let merge_import_pair = |a: &pack::Item, b: &pack::Item, p: &Project| {
        merge_import_pair(a, b, p, &hashes)
    };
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
    assert_eq!(hashes.borrow().len(), 2);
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

pub(super) struct ImportPlan {
    pub replacements: std::collections::BTreeMap<usize, pack::Item>,
    pub absorbed: BTreeSet<usize>,
    pub separate: usize,
}

impl ImportPlan {
    pub(super) fn select(&mut self, base: usize, items: &mut Vec<pack::Item>, skipped: &BTreeSet<usize>) {
        for (target, item) in self.replacements.split_off(&base) {
            items[target - base] = item;
        }
        let mut idx = 0;
        items.retain(|_| {
            let keep = !skipped.contains(&idx) && !self.absorbed.contains(&idx);
            idx += 1;
            keep
        });
    }

    pub(super) fn prepare(
        project: &Project,
        items: &mut [pack::Item],
        matches: &[(usize, usize)],
        skipped: &BTreeSet<usize>,
        merge: bool,
    ) -> Result<Self> {
        if !skipped.is_empty() && items.len() > skipped.len() {
            let mut split = None;
            pack::visit_build_links(items, |a, b| {
                if skipped.contains(&a) != skipped.contains(&b) {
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
        let base = project.items.len();
        if merge {
            apply_compression(project, items);
            let linked = import_linked_rows(&project.items, items, skipped)?;
            let mut alternatives = std::collections::HashMap::<usize, Vec<usize>>::new();
            let mut by_size = None;
            // Reuse content hashes across pair attempts, never across the confirmation boundary.
            let hashes = Default::default();
            let mut tried = Vec::new();
            for &(idx, original) in matches {
                progress::checkpoint()?;
                if skipped.contains(&idx) {
                    continue;
                }
                if linked.contains(&(base + idx)) {
                    separate += 1;
                    continue;
                }
                let incoming = &items[idx];
                let candidates = alternatives.entry(original).or_insert_with(|| {
                    if original >= base && skipped.contains(&(original - base)) {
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
                            &project.items[target]
                        } else {
                            &items[target - base]
                        }
                    });
                    merge_import_pair(existing, incoming, project, &hashes).map(|item| (target, item))
                };
                // Keep earlier compatible targets available across interleaved
                // collections. The scan reports only the first existing match.
                let mut found = candidates.iter().copied().find_map(try_target);
                if found.is_none() && original < base {
                    if by_size.is_none() {
                        let mut sizes = std::collections::HashMap::<u64, Vec<usize>>::new();
                        for (i, row) in project.items.iter().enumerate() {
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
                        // Mark previously attempted project rows for just this incoming row.
                        // Avoid scanning the full candidate list for every same-size model.
                        tried.resize(base, usize::MAX);
                        for &i in candidates.iter().filter(|&&i| i < base) {
                            tried[i] = idx;
                        }
                        found = rows.iter().copied().filter(|&i| {
                            let row = &project.items[i];
                            row.gender == incoming.gender && row.slot == incoming.slot
                                && row.suffix == incoming.suffix && tried[i] != idx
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
        Ok(Self { replacements, absorbed, separate })
    }
}

impl Studio {
    pub(super) fn review_accessibility(&self) -> Option<String> {
        if let Some((_, sizes)) = &self.texture_sizes {
            return Some(sizes.accessibility());
        }
        if let Some(review) = &self.pack_review {
            return Some(review.accessibility(&self.p.items));
        }
        if let Some(batch) = &self.batch_review {
            return Some(batch.accessibility());
        }
        if let Some(review) = &self.port_review {
            return Some(review.accessibility());
        }
        if let Some(review) = &self.shop_review {
            return Some(review.accessibility(&self.p.items));
        }
        if let Some(changes) = &self.changes {
            return Some(changes.accessibility());
        }
        if let Some(picker) = &self.durty_picker {
            return Some(picker.accessibility());
        }
        if let Some(draft) = &self.details {
            return Some(draft.accessibility(&self.message));
        }
        self.review.as_ref().map(Review::accessibility)
    }

    pub(super) fn review_import(&mut self, paths: &[PathBuf], always_review: bool) -> Result<()> {
        let (items, warnings, existing_paths, artwork) = Self::scan_import(&self.p, paths)?;
        let matches = audit::import_matches(&self.p.items, &items)?;
        progress::checkpoint()?;
        if !always_review && matches.is_empty() {
            progress::begin_commit()?;
            self.finish_import(items, warnings, existing_paths, Default::default(), artwork);
            return Ok(());
        }
        let fallback: Vec<_> = items.iter().map(|item| fallback_gender(&item.model)).collect();
        let included_artwork = artwork.ink.designs.len() + artwork.slots.len();
        self.review = Some(Review {
            revision: self.draft_revision,
            base: self.p.items.len(),
            page: 0,
            query: String::new(),
            draft: None,
            visible: (0..items.len()).collect(),
            hidden_selected: 0,
            cursor: 0,
            reveal: true,
            keep: vec![true; included_artwork],
            included_artwork,
            selected_fallback: fallback.iter().filter(|&&v| v).count(),
            fallback,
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
        for pos in 0..review.matches.len() {
            let idx = review.matches[pos].0;
            if review.visible.binary_search(&idx).is_err() {
                continue;
            }
            review.set_skipped(idx, skip);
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
        let base = self.p.items.len();
        let mut plan =
            ImportPlan::prepare(&self.p, &mut review.items, &review.matches, &review.skipped, merge)?;
        if merge && !review.matches.is_empty() {
            let ImportPlan { replacements, absorbed, separate } = &plan;
            let mut preview = self.p.clone();
            for (&row, item) in replacements {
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
        artwork.select(keep.into_iter());
        plan.select(base, &mut items, &skipped);
        self.finish_import(items, warnings, existing_paths, plan.replacements, artwork);
        if !skipped.is_empty() {
            self.message
                .push_str(&format!(" Excluded {} by selection.", skipped.len()));
        }
        if merge {
            self.message.push_str(&format!(
                " Merged {} matches. Kept {} separate.",
                plan.absorbed.len(), plan.separate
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
        let fallback = review.selected_fallback;
        let shortcut = |label, with_key| {
            if review.draft.is_some() {
                label
            } else {
                with_key
            }
        };
        let mut panel = col()
            .accessible_scope()
            .flex_1()
            .min_h_0()
            .p_6()
            .gap_2()
            .child(
                row().gap_3().child(div().text_2xl().child("Review folder"))
                    .when_some(review.warnings.first(), |r, first| {
                        let first = first.clone();
                        r.child(
                            div().id("scan-warnings")
                                .accessible_name(format!("Scan warnings ({}). {first}", review.warnings.len()))
                                .flex_1().min_w_0().truncate()
                                .text_color(rgb(ui::WARNING_TEXT))
                                .child(format!("Scan warnings ({}) · {first}", review.warnings.len()))
                                .tooltip(move |_, cx| cx.new(|_| AssetHint(first.clone())).into()),
                        )
                    }),
            )
            .child(note(format!(
                "Gender from file or folder   {}   ·   Project default ({})   {fallback}   ·   Save to copy loose assets",
                selected - fallback,
                if self.p.female { "female" } else { "male" }
            )))
            .child(note(format!(
                "Selected models   {selected} / {}   ·   Duplicate models   {}   ·   Already linked   {}",
                review.items.len(),
                review.matches.len(),
                review.existing_paths
            )));
        if !review.artwork.is_empty() {
            let total = review.keep.len();
            let included = review.included_artwork;
            let pages = total.div_ceil(PAGE);
            let mut bar = row()
                .child(
                    div()
                        .flex_1()
                        .child(format!("Artwork   {included} / {total}")),
                )
                .child(Self::button(
                    shortcut("All", "All   A"),
                    SelectArtwork(true),
                    false,
                    cx,
                ))
                .child(Self::button(
                    shortcut("None", "None   N"),
                    SelectArtwork(false),
                    false,
                    cx,
                ));
            if pages > 1 {
                bar = bar
                    .when(review.page > 0, |r| {
                        r.child(Self::button(
                            shortcut("Previous", "Previous   ←"),
                            ArtworkPage(review.page.saturating_sub(1)),
                            false,
                            cx,
                        ))
                    })
                    .child(note(format!("{} / {pages}", review.page + 1)))
                    .when(review.page + 1 < pages, |r| {
                        r.child(Self::button(
                            shortcut("Next", "Next   →"),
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
                            .id(("artwork", i))
                            .accessible_name(format!("Include {label}"))
                            .accessible_checked(keep),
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
                    row()
                        .child(note("Find models"))
                        .child(
                            text.render("Name or quoted filename", true, cx, |s| s.review.as_mut()?.draft.as_mut())
                                .accessible_name("Find models")
                                .accessible_value(text.text.clone())
                                .accessible_focused(true)
                                .on_accessible_value(cx.listener(|s, text: &SharedString, _, cx| {
                                    if let Some(draft) = s.review.as_mut().and_then(|r| r.draft.as_mut()) {
                                        draft.clear();
                                        draft.insert_str(text);
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(note("Esc to stop typing")),
                );
            } else if !review.query.is_empty() {
                panel = panel.child(
                    row()
                        .child(div().flex_1().truncate().child(format!(
                            "{} shown for ‘{}’",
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
                        .child(
                            note(shortcut(
                                "Enter to apply filter",
                                "↑ ↓ Move   ·   Space to toggle",
                            ))
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                        )
                        .when(!review.visible.is_empty(), |r| {
                            r.child(Self::button(
                                shortcut("All shown", "All shown   G"),
                                SelectModels(true),
                                false,
                                cx,
                            ))
                            .child(Self::button(
                                shortcut("None shown", "None shown   X"),
                                SelectModels(false),
                                false,
                                cx,
                            ))
                            .when(!review.matches.is_empty(), |r| {
                                r.child(Self::button(
                                    shortcut("Keep matches", "Keep matches   K"),
                                    ChooseMatches(false),
                                    false,
                                    cx,
                                ))
                                .child(Self::button(
                                    shortcut("Skip matches", "Skip matches   S"),
                                    ChooseMatches(true),
                                    false,
                                    cx,
                                ))
                            })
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
                                    let source = incoming.model.clone();
                                    row()
                                        .id(("review-model", i))
                                        .tooltip(move |_, cx| {
                                            cx.new(|_| AssetHint(source.clone())).into()
                                        })
                                        .w_full()
                                        .p_2()
                                        .gap_3()
                                        .border_l_2()
                                        .border_color(rgb(if pos == review.cursor {
                                            ui::ACCENT_BORDER
                                        } else {
                                            BASE
                                        }))
                                        .when(pos == review.cursor, |r| r.bg(rgb(ui::ACCENT_SOFT)))
                                        .child(note(format!("{}", i + 1)))
                                        .child(
                                            col()
                                                .flex_1()
                                                .min_w_0()
                                                .gap_1()
                                                .child(div().truncate().child(format!(
                                                    "{}{} · {}",
                                                    if review.fallback[i] {
                                                        "Project default · "
                                                    } else {
                                                        ""
                                                    },
                                                    incoming.gender,
                                                    filename(&incoming.model)
                                                )))
                                                .child(note(subtitle).truncate()),
                                        )
                                        .child(if incoming.textures.len() <= incoming.reserved_textures.len() {
                                            note("No matching YTD")
                                                .text_color(rgb(ui::WARNING_TEXT))
                                        } else if !incoming.reserved_textures.is_empty() {
                                            note(format!(
                                                "{} matched · {} reserved",
                                                incoming.textures.len() - incoming.reserved_textures.len(),
                                                incoming.reserved_textures.len()
                                            ))
                                        } else {
                                            note(format!(
                                                "Matched YTDs   {}",
                                                incoming.textures.len()
                                            ))
                                        })
                                        .child(note(if keep { "Included" } else { "Skipped" }))
                                        .child(
                                            Self::button(
                                                if keep { "Skip" } else { "Keep" },
                                                ToggleModel(i),
                                                false,
                                                cx,
                                            )
                                            .id(("review-toggle", i))
                                            .accessible_name(format!(
                                                "Include {}. {}. {} matching textures{}",
                                                filename(&incoming.model),
                                                incoming.gender,
                                                incoming.textures.len().saturating_sub(incoming.reserved_textures.len()),
                                                if matched.is_some() { ". Duplicate" } else { "" }
                                            ))
                                            .accessible_checked(keep)
                                            .accessible_focused(review.draft.is_none() && pos == review.cursor),
                                        )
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
                .when(review.hidden_selected > 0, |r| {
                    r.child(div().text_color(rgb(ui::WARNING_TEXT)).child(format!(
                        "Hidden models included   {}",
                        review.hidden_selected
                    )))
                })
                .when(!review.has_selection(), |r| {
                    r.child(note("Select a model or artwork to import."))
                })
                .child(Self::button(
                    if review.draft.is_some() || !review.query.is_empty() {
                        "Cancel import"
                    } else {
                        "Cancel   Esc"
                    },
                    CancelReview,
                    false,
                    cx,
                ))
                .when(review.has_selection(), |r| {
                    r.when(!review.matches.is_empty(), |r| {
                        r.child(Self::button(
                            shortcut("Preview merge", "Preview merge   M"),
                            MergeReview,
                            false,
                            cx,
                        ))
                    })
                    .child(Self::button(
                        shortcut("Import selected", "Import selected   Enter"),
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
    fn review_uses_the_same_gender_sources_as_the_scan() -> anyhow::Result<()> {
        use super::{fallback_gender, pack};
        let root = tempfile::tempdir()?;
        for (folder, name, gender) in [
            ("F.zip", "jbib_000_u.ydd", "female"),
            ("women-pack", "brand^jbib_001_u.ydd", "female"),
            ("Male", "MP_F_freemode_01^jbib_002_u.ydd", "female"),
            ("Female/M", "jbib_003_u.ydd", "male"),
        ] {
            let dir = root.path().join(folder);
            std::fs::create_dir_all(&dir)?;
            let model = dir.join(name);
            std::fs::write(&model, b"model")?;
            let (items, warnings) = pack::scan_paths(&[model], "male")?;
            assert_eq!(items[0].gender, gender);
            assert!(!fallback_gender(&items[0].model));
            assert!(warnings[0].contains("No matching texture"));
        }
        assert!(fallback_gender("male-female/brand^jbib_004_u.ydd"));
        Ok(())
    }

    #[test]
    fn scan_explains_unsupported_files_and_unmatched_textures() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        for name in ["outfit.obj", "jbib_diff_000_a_uni.ytd", "shirt.ydd"] {
            let path = root.path().join(name);
            std::fs::write(&path, b"data")?;
            let err = super::pack::scan_paths(&[path], "male")
                .err()
                .unwrap()
                .to_string();
            assert!(err.contains("jbib_000_u.ydd"), "{err}");
            assert!(err.contains(name), "{err}");
        }
        let model = root.path().join("jbib_000_u.ydd");
        let image = root.path().join("design.png");
        std::fs::write(&model, b"model")?;
        std::fs::write(&image, b"image")?;
        let (_, warnings) = super::pack::scan_paths(&[model, image], "female")?;
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("design.png") && w.contains("Add texture"))
        );
        let (_, warnings) = super::pack::scan_paths(&[root.path().to_owned()], "female")?;
        assert!(!warnings.iter().any(|w| w.contains("design.png")));
        Ok(())
    }

    fn search_event(key: &str) -> gpui::KeyDownEvent {
        gpui::KeyDownEvent {
            keystroke: gpui::Keystroke::parse(key).unwrap(),
            is_held: false,
            prefer_character_input: false,
        }
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn accessible_folder_search_edits_the_draft_before_applying(cx: &mut gpui::TestAppContext) {
        let (editor, view) = cx.add_window_view(|window, cx| {
            let mut studio = super::Studio::blank(cx.focus_handle());
            studio.focus.focus(window, cx);
            studio.path = Some("pack.vcloth".into());
            let mut review = super::Review {
                items: vec![Default::default(); 2],
                fallback: vec![false; 2],
                ..Default::default()
            };
            review.items[0].model = "shirt.ydd".into();
            review.items[1].model = "veste été.ydd".into();
            review.filter("shirt".into());
            review.choose_rows(super::Action::ReviewSearch(true));
            studio.review = Some(review);
            studio
        });
        let controls = view.update(|window, _| window.accessible_controls());
        let search = controls
            .iter()
            .find(|c| c.name.as_str() == "Find models")
            .unwrap();
        assert!(search.writable && search.focused);
        assert!(!controls.iter().any(|c| c.name.as_str() == "Build pack"));
        view.simulate_event(gpui::AccessibleRequest {
            selection: None,
            id: search.id,
            focus: false,
            value: Some("\"veste été.ydd\"\r\n".into()),
        });
        editor.update(view, |studio, _| {
            let review = studio.review.as_ref().unwrap();
            assert_eq!(review.draft.as_ref().unwrap().text, "\"veste été.ydd\"");
            assert_eq!(review.visible, [0]);
        });
        view.simulate_keystrokes("enter");
        editor.update(view, |studio, _| {
            let review = studio.review.as_ref().unwrap();
            assert_eq!(review.visible, [1]);
            assert!(review.draft.is_none() && review.skipped.is_empty());
        });
    }

    #[test]
    fn folder_search_selects_pastes_and_cancels_without_changing_import_choices() {
        let mut review = super::Review {
            items: vec![Default::default(); 2],
            ..Default::default()
        };
        review.items[0].model = "shirt.ydd".into();
        review.items[1].model = "veste été.ydd".into();
        review.filter("shirt".into());
        let mut copied = String::new();
        for key in ["ctrl-f", "ctrl-a", "ctrl-c", "ctrl-v"] {
            assert!(review.search_key(
                &search_event(key),
                || Some("\"veste été.ydd\"".into()),
                |s| copied = s,
            ));
        }
        assert_eq!(copied, "shirt");
        assert_eq!(review.draft.as_ref().unwrap().text, "\"veste été.ydd\"");
        assert_eq!(review.visible, [0]);
        review.search_key(&search_event("enter"), || None, |_| {});
        assert_eq!(review.visible, [1]);
        for key in ["f3", "ctrl-a", "ctrl-x", "escape"] {
            assert!(review.search_key(&search_event(key), || None, |s| copied = s));
        }
        assert_eq!(copied, "\"veste été.ydd\"");
        assert_eq!(review.query, copied);
        assert_eq!(review.visible, [1]);
        assert!(review.draft.is_none() && review.skipped.is_empty());
    }

    #[test]
    fn filtered_import_tracks_hidden_selections_and_pages() {
        use super::{Action::*, Review};
        let mut review = Review {
            items: vec![Default::default(); 12],
            fallback: vec![false; 12],
            ..Default::default()
        };
        review.items[0].model = "shirt.ydd".into();
        review.filter(String::new());
        for (key, row) in [
            ("pagedown", 10),
            ("pagedown", 11),
            ("pageup", 1),
            ("pageup", 0),
        ] {
            review.choose_rows(review.shortcut(key).unwrap());
            assert_eq!(review.cursor, row);
        }
        review.choose_rows(ToggleModel(2));
        for key in ["ctrl-f", "s", "h", "i", "f3", "r", "t", "enter"] {
            assert!(review.search_key(&search_event(key), || None, |_| {}));
        }
        assert_eq!(review.query, "shirt");
        let summary = review.accessibility();
        assert!(summary.contains("shirt.ydd") && summary.contains("10 hidden"));
        assert_eq!(review.hidden_selected, 10);
        review.choose_rows(SelectModels(false));
        assert_eq!(review.hidden_selected, 10);
        review.filter("unmatched".into());
        assert!(review.accessibility().contains("No matching models"));
        assert!(review.visible.is_empty());
        assert!(review.shortcut("pagedown").is_none());
        assert!(review.shortcut("x").is_none());
        assert_eq!(review.hidden_selected, 10);
        review.choose_rows(ReviewSearch(false));
        assert_eq!(review.hidden_selected, 0);
    }

    #[test]
    fn review_counts_follow_filtered_and_repeated_selections() {
        use super::{Action::*, Review, fallback_gender};
        let fallback: Vec<_> = ["shirt.ydd", "MP_M_01^pants.ydd", "MP_F_freemode_01/hat.ydd"]
            .into_iter()
            .map(fallback_gender)
            .collect();
        assert_eq!(fallback, [true, false, false]);
        let mut review = Review {
            items: vec![Default::default(); 3],
            visible: vec![0, 2],
            fallback,
            selected_fallback: 1,
            keep: vec![true; 2],
            included_artwork: 2,
            ..Default::default()
        };
        review.choose_rows(SelectModels(false));
        review.choose_rows(SelectModels(false));
        assert_eq!((review.selected_fallback, review.skipped.len()), (0, 2));
        review.choose_rows(ToggleModel(0));
        review.choose_rows(SelectModels(true));
        assert_eq!((review.selected_fallback, review.skipped.len()), (1, 0));
        review.choose_rows(ReviewSearch(false));
        review.choose_rows(SelectModels(false));
        review.choose_rows(SelectArtwork(false));
        assert!(!review.has_selection());
        review.choose_rows(ToggleArtwork(1));
        assert!(review.has_selection());
        assert_eq!(review.included_artwork, 1);
    }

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
        let mut committed = search_event("a");
        committed.keystroke.key = "ime-commit".into();
        committed.keystroke.key_char = Some("衣".into());
        assert_eq!(review_key(&committed, true), Some("衣"));
        assert_eq!(review_key(&committed, false), None);
        committed.keystroke.key_char = Some("enter".into());
        assert_eq!(review_key(&committed, true), None);
        for text in [false, true] {
            assert!(accepts("enter", false, text));
            assert!(accepts("down", true, text));
            assert!(!accepts("enter", true, text));
            assert!(!accepts("escape", true, text));
            assert!(!accepts("ctrl-enter", false, text));
            assert!(!accepts("alt-enter", false, text));
            assert!(!accepts("ctrl-s", false, text));
        }
        for name in ["space", "m", "shift-m", "1", "4", "x", "g", "s", "k"] {
            assert!(accepts(name, true, true));
            assert!(!accepts(name, true, false));
        }
    }
}
