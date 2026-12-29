use super::{Project, store};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(crate) struct MergeAssets {
    files: BTreeMap<String, PathBuf>,
    missing: BTreeSet<String>,
}

impl MergeAssets {
    pub fn collect(
        project: &mut Project,
        split: usize,
        left: &Path,
        right: &Path,
        scratch: Option<&tempfile::TempDir>,
    ) -> Result<Self> {
        fn adjacent(path: &Path) -> Option<PathBuf> {
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("vcloth"))
                .then(|| super::enhanced_folder(path))
        }
        let roots = [
            adjacent(left),
            adjacent(right).or_else(|| scratch.map(|s| s.path().join("counterparts"))),
        ];
        Self::from_roots(project, split, roots)
    }

    pub(crate) fn paired(project: &mut Project, enhanced: &Path) -> Result<Self> {
        let result = Self::from_roots(
            project,
            project.items.len(),
            [Some(enhanced.to_owned()), None],
        )?;
        if let Some(first) = result.missing.first() {
            anyhow::bail!("Missing Enhanced counterpart for {first}");
        }
        ensure!(result.complete(), "No matching Enhanced clothing assets");
        Ok(result)
    }

    fn from_roots(
        project: &mut Project,
        split: usize,
        roots: [Option<PathBuf>; 2],
    ) -> Result<Self> {
        let mut maps = [BTreeMap::new(), BTreeMap::new()];
        for (map, root) in maps.iter_mut().zip(roots) {
            let Some(root) = root else {
                continue;
            };
            if !store::unlinked(&root)?.is_some_and(|m| m.is_dir()) {
                continue;
            }
            let stream = root.join("stream");
            if !store::unlinked(&stream)?.is_some_and(|m| m.is_dir()) {
                continue;
            }
            for entry in walkdir::WalkDir::new(stream)
                .follow_links(false)
                .into_iter()
                .filter_entry(crate::project::source_entry)
            {
                crate::progress::checkpoint()?;
                let entry = entry?;
                let path = entry.path();
                if !store::unlinked(path)?.is_some_and(|m| m.is_file()) {
                    continue;
                }
                let key = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if !crate::pack::paired_asset(&key) {
                    continue;
                }
                map.entry(key)
                    .and_modify(|v| *v = None)
                    .or_insert_with(|| Some(path.to_owned()));
            }
        }
        let mut result = Self::default();
        if maps.iter().all(BTreeMap::is_empty) {
            return Ok(result);
        }
        let mut originals = BTreeMap::new();
        for (i, item) in project.items.iter_mut().enumerate() {
            crate::progress::checkpoint()?;
            let map = &maps[usize::from(i >= split)];
            for source in super::item_paths_for_mode(item, project.addon) {
                let path = Path::new(source);
                let key = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .context("Missing clothing filename")?
                    .to_ascii_lowercase();
                if let Some(previous) = originals.insert(key.clone(), path.to_owned()) {
                    ensure!(
                        previous == path || store::digest(&previous)? == store::digest(path)?,
                        "Different Legacy assets share {key}. Rename the conflicting files before merging paired projects."
                    );
                }
                let Some(candidate) = map.get(&key) else {
                    result.missing.insert(key);
                    continue;
                };
                let candidate = candidate
                    .as_ref()
                    .with_context(|| format!("Multiple Enhanced files named {key}"))?;
                if let Some(previous) = result.files.insert(key.clone(), candidate.clone()) {
                    ensure!(
                        previous == *candidate
                            || store::digest(&previous)? == store::digest(candidate)?,
                        "Conflicting Enhanced counterparts for {key}. Rename the conflicting files before merging."
                    );
                }
            }
        }
        // Generated dictionary names remain stable when managed source paths change.
        let dictionary_keys = project.makeup.keys().cloned().chain(
            crate::tattoo::asset_names(&project.tattoos)?
                .into_iter()
                .map(|stem| format!("{stem}.ytd")),
        );
        for key in dictionary_keys {
            let mut found = None;
            for map in &maps {
                let Some(entry) = map.get(&key) else { continue };
                let file = entry
                    .as_ref()
                    .with_context(|| format!("Multiple Enhanced files named {key}"))?;
                if let Some(previous) = found {
                    ensure!(
                        previous == file || store::digest(previous)? == store::digest(file)?,
                        "Conflicting Enhanced dictionary for {key}"
                    );
                }
                found = Some(file.as_path());
            }
            if let Some(file) = found {
                ensure!(
                    file.metadata()?.len() > 16,
                    "Empty or truncated Enhanced dictionary {key}"
                );
                result.files.insert(key.clone(), file.to_owned());
            } else {
                result.missing.insert(key.clone());
            }
        }
        result.missing.retain(|key| !result.files.contains_key(key));
        Ok(result)
    }

    pub fn for_archive(project: &mut Project, path: &Path) -> Result<Self> {
        Self::collect(project, project.items.len(), path, Path::new(""), None)
    }
    pub fn files(&self) -> impl ExactSizeIterator<Item = &PathBuf> {
        self.files.values()
    }

    pub fn available(&self) -> bool {
        !self.files.is_empty()
    }
    pub fn complete(&self) -> bool {
        self.available() && self.missing.is_empty()
    }
    pub fn report(&self, warnings: &mut Vec<String>) {
        if let Some(first) = self.missing.first() {
            warnings.push(format!("{} missing Enhanced counterparts, including {first}. Add matching files before a paired build.",self.missing.len()));
        }
    }
    pub fn copy_into(&self, stage: &Path) -> Result<()> {
        if !self.available() {
            return Ok(());
        }
        let folder = stage.join("Enhanced/stream");
        std::fs::create_dir_all(&folder)?;
        for source in self.files.values() {
            crate::progress::checkpoint()?;
            let target = folder.join(source.file_name().context("Missing Enhanced filename")?);
            let mut out = std::fs::File::create_new(target)?;
            let mut input = std::fs::File::open(source)?;
            std::io::copy(&mut input, &mut out)?;
        }
        Ok(())
    }
}

pub(crate) struct MergeState {
    slots: BTreeMap<(String, String, String), BTreeSet<u32>>,
    tattoo_names: BTreeSet<(String, String)>,
}

impl MergeState {
    pub(crate) fn new(project: &Project) -> Self {
        let mut slots = BTreeMap::<_, BTreeSet<u32>>::new();
        for item in &project.items {
            slots
                .entry(Self::assignment(project.addon, item))
                .or_default()
                .insert(item.index);
        }
        let tattoo_names = project.tattoos.iter().map(|t| t.spec.identity()).collect();
        Self {
            slots,
            tattoo_names,
        }
    }

    fn assignment(addon: bool, item: &crate::pack::Item) -> (String, String, String) {
        (
            item.gender.clone(),
            item.slot.clone(),
            if addon {
                item.collection.clone()
            } else {
                String::new()
            },
        )
    }
}

impl Project {
    pub(crate) fn import_with_reservations(
        &mut self,
        incoming: Vec<crate::pack::Item>,
    ) -> (usize, Vec<usize>) {
        use std::collections::{HashMap, HashSet};
        let mut available = HashMap::new();
        let mut named = HashSet::new();
        for (idx, item) in self.items.iter().enumerate().rev() {
            if !item.collection.is_empty() {
                named.insert((item.gender.clone(), item.collection.clone()));
            }
            if item.reserved_drawable
                && item.textures.is_empty()
                && !item.tags.iter().any(|t| t.starts_with("conditional-"))
            {
                available
                    .entry((
                        item.gender.clone(),
                        item.slot.clone(),
                        item.collection.clone(),
                    ))
                    .or_insert_with(Vec::new)
                    .push(idx);
            }
        }
        let mut first = self.items.len();
        let mut filled = Vec::new();
        for (n, mut item) in incoming.into_iter().enumerate() {
            if item.collection.is_empty() {
                let sex = if item.gender == "female" { "f" } else { "m" };
                let prop = if item.slot.starts_with("p_") {
                    "_p"
                } else {
                    ""
                };
                let prefix = format!("mp_{sex}_freemode_01{prop}_");
                let file = Path::new(&item.model)
                    .file_name()
                    .and_then(|v| v.to_str())
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                if let Some(name) = file
                    .split_once('^')
                    .and_then(|(base, _)| base.strip_prefix(&prefix))
                    && named.contains(&(item.gender.clone(), name.to_owned()))
                {
                    item.collection = name.to_owned();
                }
            }
            let key = (
                item.gender.clone(),
                item.slot.clone(),
                item.collection.clone(),
            );
            if let Some(idx) = available.get_mut(&key).and_then(Vec::pop) {
                if n == 0 {
                    first = idx;
                }
                item.index = self.items[idx].index;
                self.items[idx] = item;
                filled.push(idx);
            } else {
                self.items.push(item);
            }
        }
        (first, filled)
    }

    pub(crate) fn merge(self, other: Self) -> Result<Self> {
        let mut state = MergeState::new(&self);
        self.merge_inner(other, &mut state, true)
    }

    pub(crate) fn merge_bundle_next(self, other: Self, state: &mut MergeState) -> Result<Self> {
        self.merge_inner(other, state, false)
    }

    fn merge_inner(
        mut self,
        mut other: Self,
        state: &mut MergeState,
        check_switches: bool,
    ) -> Result<Self> {
        ensure!(
            self.addon == other.addon,
            "Choose two add-on projects or two replacement projects."
        );
        ensure!(
            !other.items.is_empty()
                || !other.tattoos.is_empty()
                || !other.zone_meshes.is_empty()
                || !other.makeup.is_empty(),
            "The second project is empty."
        );
        for (rule, tags) in std::mem::take(&mut other.metadata_tag_rules) {
            for tag in tags {
                if !self.omits_metadata_for_tag(rule, &tag) {
                    self.set_metadata_tag_rule(rule, &tag, true)?;
                }
            }
        }
        crate::pack::isolate_links(&mut other.items)?;
        for (names, incoming) in [
            (&mut self.catalog_tags, other.catalog_tags.drain(..)),
            (&mut self.catalog_groups, other.catalog_groups.drain(..)),
            (
                &mut self.remove_from_build_tags,
                other.remove_from_build_tags.drain(..),
            ),
            (
                &mut self.keep_empty_slot_tags,
                other.keep_empty_slot_tags.drain(..),
            ),
        ] {
            let mut seen = names
                .iter()
                .map(|s| s.trim().to_ascii_lowercase())
                .collect::<std::collections::HashSet<_>>();
            names.extend(incoming.filter(|s| seen.insert(s.trim().to_ascii_lowercase())));
        }
        if self.addon {
            let defaults = other.layout();
            let male = defaults.collection("", "male", 0);
            let female = defaults.collection("", "female", 0);
            let current_male = self.layout().collection("", "male", 0);
            let current_female = self.layout().collection("", "female", 0);
            for item in &mut other.items {
                let (inherited, current) = if item.gender == "female" {
                    (&female, &current_female)
                } else {
                    (&male, &current_male)
                };
                let incoming = if item.collection.is_empty() {
                    inherited
                } else {
                    &item.collection
                };
                if !incoming.is_empty() {
                    item.collection = if current.eq_ignore_ascii_case(incoming) {
                        String::new()
                    } else {
                        incoming.to_ascii_lowercase()
                    };
                }
            }
        }
        for item in &mut other.items {
            let used = state
                .slots
                .entry(MergeState::assignment(self.addon, item))
                .or_default();
            if !used.insert(item.index) {
                ensure!(
                    self.addon,
                    "Both projects replace {} {} {}. Resolve the collision before merging.",
                    item.gender,
                    item.slot,
                    item.index
                );
                item.index = used
                    .last()
                    .unwrap()
                    .checked_add(1)
                    .context("Drawable index overflow")?;
                used.insert(item.index);
            }
        }
        for (name, path) in other.makeup {
            ensure!(
                !self.makeup.contains_key(&name),
                "Both projects replace makeup {name}. Resolve the collision before merging."
            );
            self.makeup.insert(name, path);
        }
        self.items.extend(other.items);
        if check_switches {
            crate::pack::conditional_switches(&self.items)?;
        }
        if !other.tattoos.is_empty() {
            self.tattoo_outputs.merge_formats(
                &mut self.tattoos,
                &mut other.tattoos,
                other.tattoo_outputs,
            );
            self.tattoos_dump |= other.tattoos_dump;
        }
        for tattoo in other.tattoos {
            ensure!(
                state.tattoo_names.insert(tattoo.spec.identity()),
                "Rename duplicate tattoo {} before merging.",
                tattoo.spec.name
            );
            self.tattoos.push(tattoo);
        }
        for mesh in other.zone_meshes {
            if let Some(existing) = self
                .zone_meshes
                .iter()
                .find(|m| m.female == mesh.female && m.zone == mesh.zone)
            {
                ensure!(
                    existing.path == mesh.path
                        || super::identical(Path::new(&existing.path), Path::new(&mesh.path))?,
                    "Conflicting tattoo placement meshes. Choose the same mesh in both projects."
                );
            } else {
                self.zone_meshes.push(mesh);
            }
        }
        Ok(self)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::{Item, conditional_alternations, set_conditional_alternation};
    #[test]
    fn copied_links_stay_local_and_replacements_do_not_collide() -> Result<()> {
        let mut p = Project {
            addon: true,
            items: vec![
                Item {
                    gender: "female".into(),
                    slot: "uppr".into(),
                    ..Default::default()
                },
                Item {
                    gender: "female".into(),
                    slot: "jbib".into(),
                    alternates: vec!["alt.ydd".into()],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        set_conditional_alternation(&mut p.items, 0, 1, true)?;
        let merged = p.clone().merge(p.clone())?;
        assert_eq!(conditional_alternations(&merged.items)?, [(0, 1), (2, 3)]);
        assert_eq!(merged.items[3].index, 1);
        for i in [2, 3] {
            let (subset, indices) = merged.build_selection(&[i].into())?;
            assert_eq!(indices, [2, 3]);
            assert_eq!(conditional_alternations(&subset.items)?, [(0, 1)]);
        }
        assert!(merged.build_selection(&Default::default()).is_err());
        assert!(merged.build_selection(&[4].into()).is_err());
        let mut replacement = p.clone();
        replacement.addon = false;
        assert!(p.merge(replacement.clone()).is_err());
        assert!(replacement.clone().merge(replacement).is_err());
        Ok(())
    }
}

#[test]
fn collection_reservations_and_merges_keep_local_ids() -> Result<()> {
    use crate::pack::Item;
    let empty = |name: &str| Item {
        reserved_drawable: true,
        collection: name.into(),
        gender: "female".into(),
        slot: "jbib".into(),
        ..Default::default()
    };
    let mut p = Project {
        addon: true,
        items: vec![empty("a"), empty("b"), empty("")],
        ..Default::default()
    };
    let incoming = |name: &str| Item {
        model: name.into(),
        reserved_drawable: false,
        index: 37,
        ..empty("")
    };
    let (first, rows) = p.import_with_reservations(vec![
        incoming("mp_f_freemode_01_b^jbib_037_u.ydd"),
        incoming("jbib_037_u.ydd"),
    ]);
    assert_eq!((first, rows), (1, vec![1, 2]));
    assert!(p.items[0].reserved_drawable);
    assert_eq!(p.items[1].collection, "b");
    assert_eq!(p.items[1].index, 0);
    let other = Project {
        addon: true,
        collection_name: "c".into(),
        female_collection_name: "d".into(),
        items: vec![empty("")],
        ..Default::default()
    };
    let merged = p.merge(other.clone())?.merge(other)?;
    assert_eq!(merged.items[3].collection, "d");
    assert_eq!(merged.items[3].index, 0);
    assert_eq!(merged.items[4].index, 1);
    Ok(())
}
