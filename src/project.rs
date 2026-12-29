use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read},
    path::{Component, Path, PathBuf},
};
use tempfile::NamedTempFile;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedCamera {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub garment_focus: bool,
    pub angles_zoom: [f32; 3],
    pub pan: [f32; 2],
}
impl SavedCamera {
    pub fn validate(self) -> Result<()> {
        ensure!(
            self.angles_zoom.iter().all(|v| v.is_finite())
                && (0.1..=8.).contains(&self.angles_zoom[2])
                && self.pan.iter().all(|v| v.abs() <= 4.),
            "Invalid saved viewpoint"
        );
        Ok(())
    }
}

/// A folder is a project shortcut only if it has an unambiguous top-level manifest.
pub fn in_folder(folder: &Path) -> Result<Option<PathBuf>> {
    match folder_projects(folder)? {
        FolderProjects::None => Ok(None),
        FolderProjects::One(path) => Ok(Some(path)),
        FolderProjects::Multiple => {
            anyhow::bail!("Multiple projects in this folder. Open a single .vcloth file.")
        }
    }
}

pub enum FolderProjects {
    None,
    One(PathBuf),
    Multiple,
}

pub fn folder_projects(folder: &Path) -> Result<FolderProjects> {
    let mut found = None;
    let mut orphan = None;
    let mut ambiguous = false;
    for entry in fs::read_dir(folder)? {
        crate::progress::checkpoint()?;
        let entry = entry?;
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("vcloth"))
            && entry.file_type()?.is_file()
        {
            if found.is_some() {
                return Ok(FolderProjects::Multiple);
            }
            found = Some(path);
        } else if found.is_none()
            && !ambiguous
            && let Some(ext) = path.extension()
            && (ext.eq_ignore_ascii_case("draft")
                || ext.eq_ignore_ascii_case("bak")
                || ext.eq_ignore_ascii_case("history"))
            && let candidate = path.with_extension("")
            && candidate
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("vcloth"))
            && if ext.eq_ignore_ascii_case("history") {
                entry.file_type()?.is_dir() && backups::has_archive(&path)?
            } else {
                entry.file_type()?.is_file()
            }
        {
            ambiguous = orphan.as_ref().is_some_and(|prior| prior != &candidate);
            orphan = Some(candidate);
        }
    }
    if found.is_none() && ambiguous {
        anyhow::bail!(
            "Multiple projects have recovery files here. Place each project's files in a separate folder to recover it."
        );
    }
    Ok(found
        .or(orphan)
        .map_or(FolderProjects::None, FolderProjects::One))
}

#[derive(Clone, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Details {
    pub title: String,
    pub author: String,
    pub version: String,
    pub notes: String,
}

impl Details {
    fn is_empty(&self) -> bool {
        self.title.is_empty()
            && self.author.is_empty()
            && self.version.is_empty()
            && self.notes.is_empty()
    }

    pub fn validate(&self) -> Result<()> {
        for (name, value, limit, multiline) in [
            ("Title", &self.title, 128, false),
            ("Author", &self.author, 128, false),
            ("Version", &self.version, 64, false),
            ("Notes", &self.notes, 4096, true),
        ] {
            ensure!(
                value.chars().count() <= limit,
                "{name} supports up to {limit} characters"
            );
            ensure!(
                !value
                    .chars()
                    .any(|c| c.is_control() && !(multiline && matches!(c, '\n' | '\t'))),
                "{name} contains an unsupported control character"
            );
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MetadataRule {
    Shop,
    AlternateVariations,
    Creature,
    FirstPerson,
    ClothesDump,
}

impl MetadataRule {
    pub(crate) const ALL: [Self; 5] = [
        Self::Shop,
        Self::AlternateVariations,
        Self::Creature,
        Self::FirstPerson,
        Self::ClothesDump,
    ];

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Shop => "omit_shop",
            Self::AlternateVariations => "omit_alternate_variations",
            Self::Creature => "omit_creature",
            Self::FirstPerson => "omit_first_person",
            Self::ClothesDump => "omit_clothes_dump",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Shop => "Shop",
            Self::AlternateVariations => "Alternate variations",
            Self::Creature => "Creature",
            Self::FirstPerson => "First person",
            Self::ClothesDump => "Clothes dump",
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) metadata_tag_rules: BTreeMap<MetadataRule, Vec<String>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub catalog_tags: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub remove_from_build_tags: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keep_empty_slot_tags: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub catalog_groups: Vec<String>,
    #[serde(skip_serializing_if = "Details::is_empty")]
    pub details: Details,
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "read_texture_limit"
    )]
    pub texture_limit: Option<u32>,
    #[serde(
        skip_serializing_if = "empty_map_limits",
        deserialize_with = "read_map_limits"
    )]
    pub map_limits: [Option<u32>; 3],
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub mute_ytd_advice: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub mute_embedded_advice: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resource_size_cap_bytes: Option<u64>,
    #[serde(deserialize_with = "read_items_window")]
    pub items: Vec<crate::pack::Item>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub makeup: std::collections::BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tattoos: Vec<crate::tattoo::Design>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub zone_meshes: Vec<crate::placement::ZoneMesh>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera: Option<SavedCamera>,
    #[serde(default, skip_serializing_if = "empty_views")]
    pub detail_views: [Option<SavedCamera>; 2],
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub review_duplicates: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub auto_compress_imports: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub disable_draft_autosave: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub fill_reserved_ids: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub keep_ids_on_remove: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub link_assets: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub category_folders: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub clothes_dump: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub tattoos_dump: bool,
    #[serde(skip_serializing_if = "crate::tattoo::Outputs::all")]
    pub tattoo_outputs: crate::tattoo::Outputs,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub group_folders: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub collection_name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub female_collection_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub single_player_order: Option<u32>,
    pub addon: bool,
    pub female: bool,
}

fn empty_map_limits(value: &[Option<u32>; 3]) -> bool {
    value.iter().all(Option::is_none)
}

fn read_texture_limit<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<u32>, D::Error> {
    let value = Option::<u32>::deserialize(d)?;
    if value.is_some_and(|v| !matches!(v, 512 | 1024 | 2048)) {
        return Err(serde::de::Error::custom("Unsupported texture limit"));
    }
    Ok(value)
}

fn read_map_limits<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<[Option<u32>; 3], D::Error> {
    let value = <[Option<u32>; 3]>::deserialize(d)?;
    if value
        .iter()
        .flatten()
        .any(|v| !matches!(v, 512 | 1024 | 2048 | 4096))
    {
        return Err(serde::de::Error::custom("Unsupported map limit"));
    }
    Ok(value)
}

impl Project {
    pub(crate) fn validate_new_name(&self, groups: bool, name: &str) -> anyhow::Result<()> {
        anyhow::ensure!(!name.chars().any(char::is_control), "Invalid catalog name");
        let name = name.trim();
        if groups {
            crate::bulk::check_group_names(name, name)?;
        } else {
            crate::bulk::check_tag_names(name, name)?;
        }
        anyhow::ensure!(
            !self
                .name_catalog(groups)
                .iter()
                .any(|(label, _)| label.eq_ignore_ascii_case(name)),
            "This name already exists."
        );
        Ok(())
    }

    pub(crate) fn name_catalog(&self, groups: bool) -> Vec<(String, usize)> {
        let (used, declared) = if groups {
            (
                crate::bulk::group_catalog(&self.items),
                &self.catalog_groups,
            )
        } else {
            (crate::bulk::tag_catalog(&self.items), &self.catalog_tags)
        };
        let rules = self
            .remove_from_build_tags
            .iter()
            .chain(&self.keep_empty_slot_tags)
            .chain(self.metadata_tag_rules.values().flatten())
            .filter(|_| !groups);
        if declared.is_empty() && rules.clone().next().is_none() {
            return used;
        }
        let mut names = used
            .into_iter()
            .map(|row| (row.0.to_ascii_lowercase(), row))
            .collect::<std::collections::BTreeMap<_, _>>();
        for name in declared.iter().chain(rules) {
            names
                .entry(name.to_ascii_lowercase())
                .or_insert_with(|| (name.clone(), 0));
        }
        names.into_values().collect()
    }

    pub(crate) fn rename_catalog_entry(&mut self, groups: bool, old: &str, new: &str) {
        if groups {
            Self::rename_name(&mut self.catalog_groups, old, new);
        } else {
            Self::rename_name(&mut self.catalog_tags, old, new);
            Self::rename_name(&mut self.remove_from_build_tags, old, new);
            Self::rename_name(&mut self.keep_empty_slot_tags, old, new);
            for tags in self.metadata_tag_rules.values_mut() {
                Self::rename_name(tags, old, new);
            }
            self.metadata_tag_rules.retain(|_, tags| !tags.is_empty());
        }
    }

    fn rename_name(names: &mut Vec<String>, old: &str, new: &str) {
        let old = old.trim();
        let new = new.trim();
        let mut exists = names
            .iter()
            .any(|s| s.trim().eq_ignore_ascii_case(new) && !s.trim().eq_ignore_ascii_case(old));
        names.retain_mut(|name| {
            if !name.trim().eq_ignore_ascii_case(old) {
                return true;
            }
            if new.is_empty() || exists {
                return false;
            }
            *name = new.to_owned();
            exists = true;
            true
        });
    }
    pub(crate) fn omits_metadata_for_tag(&self, rule: MetadataRule, tag: &str) -> bool {
        self.metadata_tag_rules.get(&rule).is_some_and(|tags| {
            tags.iter()
                .any(|name| name.trim().eq_ignore_ascii_case(tag.trim()))
        })
    }

    pub(crate) fn set_metadata_tag_rule(
        &mut self,
        rule: MetadataRule,
        tag: &str,
        enabled: bool,
    ) -> Result<()> {
        crate::bulk::check_tag_names(tag, tag)?;
        let tags = self.metadata_tag_rules.entry(rule).or_default();
        Self::rename_name(tags, tag, "");
        if enabled {
            tags.push(tag.trim().to_owned());
        }
        self.metadata_tag_rules.retain(|_, tags| !tags.is_empty());
        Ok(())
    }

    pub(crate) fn removes_tag_from_build(&self, tag: &str) -> bool {
        self.remove_from_build_tags
            .iter()
            .any(|rule| rule.trim().eq_ignore_ascii_case(tag.trim()))
    }

    pub(crate) fn set_remove_from_build(&mut self, tag: &str, remove: bool) -> Result<()> {
        crate::bulk::check_tag_names(tag, tag)?;
        let tag = tag.trim();
        if remove {
            if !self.removes_tag_from_build(tag) {
                self.remove_from_build_tags.push(tag.to_owned());
            }
        } else {
            Self::rename_name(&mut self.remove_from_build_tags, tag, "");
        }
        Ok(())
    }

    pub(crate) fn keeps_tag_as_empty_slot(&self, tag: &str) -> bool {
        self.keep_empty_slot_tags
            .iter()
            .any(|rule| rule.trim().eq_ignore_ascii_case(tag.trim()))
    }

    pub(crate) fn set_keep_empty_slot(&mut self, tag: &str, keep: bool) -> Result<()> {
        crate::bulk::check_tag_names(tag, tag)?;
        if keep {
            if !self.keeps_tag_as_empty_slot(tag) {
                self.keep_empty_slot_tags.push(tag.trim().to_owned());
            }
        } else {
            Self::rename_name(&mut self.keep_empty_slot_tags, tag, "");
        }
        Ok(())
    }

    /// Resolve the full FiveM add-on build and retain original audit indices.
    pub(crate) fn fivem_build(
        &self,
        scratch: &Path,
    ) -> Result<(std::borrow::Cow<'_, Self>, Option<Vec<usize>>)> {
        self.prepare_fivem_build(Some(scratch), None)
    }

    /// Apply build rules for ID and conflict reports without generating blank models.
    pub(crate) fn fivem_build_plan(
        &self,
    ) -> Result<(std::borrow::Cow<'_, Self>, Option<Vec<usize>>)> {
        self.prepare_fivem_build(None, None)
    }

    fn prepare_fivem_build(
        &self,
        scratch: Option<&Path>,
        base: Option<&Path>,
    ) -> Result<(std::borrow::Cow<'_, Self>, Option<Vec<usize>>)> {
        use std::borrow::Cow;

        #[derive(Clone, Copy, PartialEq, Eq)]
        enum Action {
            Include,
            Remove,
            Reserve,
        }
        if !self.addon
            || (self.remove_from_build_tags.is_empty()
                && self.keep_empty_slot_tags.is_empty()
                && self.metadata_tag_rules.is_empty())
        {
            return Ok((Cow::Borrowed(self), None));
        }
        let actions: Vec<_> = self
            .items
            .iter()
            .map(|item| {
                if item
                    .tags
                    .iter()
                    .any(|tag| self.keeps_tag_as_empty_slot(tag))
                {
                    Action::Reserve
                } else if item.tags.iter().any(|tag| self.removes_tag_from_build(tag)) {
                    Action::Remove
                } else {
                    Action::Include
                }
            })
            .collect();
        let changes_slots = actions.iter().any(|action| *action != Action::Include);
        if !changes_slots && self.metadata_tag_rules.is_empty() {
            return Ok((Cow::Borrowed(self), None));
        }

        let mut boundary = None;
        crate::pack::visit_build_links(&self.items, |a, b| {
            if actions[a] != actions[b] && boundary.is_none() {
                boundary = Some((a, b));
            }
        })?;
        if let Some((a, b)) = boundary {
            anyhow::bail!(
                "Build tag rules separate linked garments {} and {}. Apply the same action to both.",
                a + 1,
                b + 1
            );
        }

        let mut indices = Vec::with_capacity(self.items.len());
        let mut build = self.clone();
        let mut reservations = Vec::new();
        for (index, action) in actions.into_iter().enumerate() {
            crate::progress::checkpoint()?;
            let item = &self.items[index];
            let row = match action {
                Action::Remove => continue,
                Action::Include => {
                    let mut row = std::mem::take(&mut build.items[index]);
                    row.omitted_metadata
                        .extend(MetadataRule::ALL.into_iter().filter(|&rule| {
                            item.tags
                                .iter()
                                .any(|tag| self.omits_metadata_for_tag(rule, tag))
                        }));
                    row
                }
                Action::Reserve => {
                    reservations.push((indices.len(), index));
                    crate::pack::Item {
                        reserved_drawable: true,
                        model: item.model.clone(),
                        collection: item.collection.clone(),
                        slot: item.slot.clone(),
                        gender: item.gender.clone(),
                        suffix: item.suffix.clone(),
                        index: item.index,
                        ..Default::default()
                    }
                }
            };
            // Compact in place. The write cursor never overtakes the input row.
            build.items[indices.len()] = row;
            indices.push(index);
        }
        build.items.truncate(indices.len());
        ensure!(
            scratch.is_none()
                || !indices.is_empty()
                || !self.tattoos.is_empty()
                || !self.makeup.is_empty(),
            "Remove from the build excludes every garment and there are no overlays to build."
        );
        build.remove_from_build_tags.clear();
        build.keep_empty_slot_tags.clear();
        build.metadata_tag_rules.clear();
        if let Some(base) = base {
            build = resolve_project(build, base)?;
        }
        if let Some(scratch) = scratch {
            for (row, index) in reservations {
                crate::progress::checkpoint()?;
                let item = &mut build.items[row];
                let source = PathBuf::from(&item.model);
                *item = item
                    .reservation(scratch, item.index)
                    .with_context(|| format!("Keep garment {} as an empty slot", index + 1))?;
                item.keep_slot_source = Some(source);
            }
        }
        Ok((Cow::Owned(build), changes_slots.then_some(indices)))
    }

    /// Start with workflow preferences only. Collection identifiers and load
    /// order belong to the original pack and may collide if reused.
    pub fn new_from_settings(&self) -> Self {
        Self {
            details: Details {
                author: self.details.author.clone(),
                ..Default::default()
            },
            texture_limit: self.texture_limit,
            map_limits: self.map_limits,
            mute_ytd_advice: self.mute_ytd_advice,
            mute_embedded_advice: self.mute_embedded_advice,
            addon: self.addon,
            female: self.female,
            category_folders: self.category_folders,
            clothes_dump: self.clothes_dump,
            tattoo_outputs: self.tattoo_outputs.clone(),
            tattoos_dump: self.tattoos_dump,
            group_folders: self.group_folders,
            review_duplicates: self.review_duplicates,
            auto_compress_imports: self.auto_compress_imports,
            disable_draft_autosave: self.disable_draft_autosave,
            fill_reserved_ids: self.fill_reserved_ids,
            keep_ids_on_remove: self.keep_ids_on_remove,
            link_assets: self.link_assets,
            ..Default::default()
        }
    }

    /// Keep connected switch groups together in project order. Selection builds
    /// never include unrelated tattoo overlays or their placement meshes.
    pub(crate) fn build_selection(
        &self,
        marked: &std::collections::BTreeSet<usize>,
    ) -> Result<(Self, Vec<usize>)> {
        ensure!(
            marked.last().is_some_and(|&i| i < self.items.len()),
            "Select valid garments first."
        );
        let mut links = std::collections::HashMap::<usize, Vec<usize>>::new();
        crate::pack::visit_build_links(&self.items, |source, target| {
            links.entry(source).or_default().push(target);
            links.entry(target).or_default().push(source);
        })?;
        let mut selected = marked.clone();
        let mut queue: Vec<_> = marked.iter().copied().collect();
        while let Some(i) = queue.pop() {
            crate::progress::checkpoint()?;
            for &other in links.get(&i).into_iter().flatten() {
                if selected.insert(other) {
                    queue.push(other);
                }
            }
        }
        let indices: Vec<_> = selected.into_iter().collect();
        let mut project = Self {
            catalog_tags: self.catalog_tags.clone(),
            catalog_groups: self.catalog_groups.clone(),
            details: self.details.clone(),
            camera: self.camera,
            detail_views: self.detail_views,
            resource_size_cap_bytes: self.resource_size_cap_bytes,
            texture_limit: self.texture_limit,
            map_limits: self.map_limits,
            mute_ytd_advice: self.mute_ytd_advice,
            mute_embedded_advice: self.mute_embedded_advice,
            addon: self.addon,
            review_duplicates: self.review_duplicates,
            auto_compress_imports: self.auto_compress_imports,
            disable_draft_autosave: self.disable_draft_autosave,
            fill_reserved_ids: self.fill_reserved_ids,
            single_player_order: self.single_player_order,
            collection_name: self.collection_name.clone(),
            female_collection_name: self.female_collection_name.clone(),
            category_folders: self.category_folders,
            clothes_dump: self.clothes_dump,
            tattoo_outputs: self.tattoo_outputs.clone(),
            tattoos_dump: self.tattoos_dump,
            group_folders: self.group_folders,
            keep_ids_on_remove: self.keep_ids_on_remove,
            link_assets: self.link_assets,
            female: self.female,
            ..Default::default()
        };
        for &i in &indices {
            crate::progress::checkpoint()?;
            project.items.push(self.items[i].clone());
        }
        Ok((project, indices))
    }
}

pub(crate) mod backups;
pub(crate) mod history;
mod index;
mod merge;
pub(crate) use merge::MergeState;
pub(crate) mod open_paths;
pub(crate) use merge::MergeAssets;

fn item_paths(item: &mut crate::pack::Item) -> impl Iterator<Item = &mut String> {
    item_paths_for_mode(item, true)
}

pub(crate) fn item_asset_paths(item: &crate::pack::Item) -> impl Iterator<Item = &String> {
    std::iter::once(&item.model)
        .chain(&item.textures)
        .chain(&item.physics)
        .chain(&item.alternates)
        .chain(
            item.first_person_mask
                .as_ref()
                .and_then(|m| m.custom.as_ref())
                .into_iter()
                .flat_map(|custom| {
                    [&custom.drawable, &custom.archetypes]
                        .into_iter()
                        .chain(&custom.texture)
                }),
        )
}

pub(crate) fn item_paths_for_mode(
    item: &mut crate::pack::Item,
    addon: bool,
) -> impl Iterator<Item = &mut String> {
    let gaps = &item.texture_gaps;
    std::iter::once(&mut item.model)
        .chain(
            item.textures
                .iter_mut()
                .enumerate()
                .filter_map(move |(n, path)| (addon || !gaps.contains(&n)).then_some(path)),
        )
        .chain(&mut item.physics)
        .chain(&mut item.alternates)
        .chain(
            item.first_person_mask
                .as_mut()
                .and_then(|m| m.custom.as_mut())
                .into_iter()
                .flat_map(|custom| custom.paths_mut()),
        )
}

impl Project {
    pub(crate) fn layout(&self) -> crate::pack::Layout<'_> {
        crate::pack::Layout {
            archive: None,
            inventory: None,
            previous: None,
            clothes_dump: self.clothes_dump,
            folders: self.category_folders,
            groups: self.group_folders,
            shared: &self.collection_name,
            female: &self.female_collection_name,
        }
    }
    /// Only infer the grouped layout if every model follows the same
    /// stream/[gender]/optional/group/slot convention.
    pub(crate) fn recover_group_folders(&mut self) {
        if self.items.is_empty() {
            return;
        }
        let mut groups = Vec::with_capacity(self.items.len());
        for item in &self.items {
            let Some(category) = Path::new(&item.model).parent() else {
                return;
            };
            if !category
                .file_name()
                .is_some_and(|s| s.eq_ignore_ascii_case(&item.slot))
            {
                return;
            }
            let gender = if item.gender == "female" {
                "[female]"
            } else {
                "[male]"
            };
            let Some(root) = category.ancestors().skip(1).find(|path| {
                path.file_name()
                    .is_some_and(|s| s.eq_ignore_ascii_case(gender))
                    && path
                        .parent()
                        .and_then(Path::file_name)
                        .is_some_and(|s| s.eq_ignore_ascii_case("stream"))
            }) else {
                return;
            };
            let Some(group) = category
                .parent()
                .and_then(|dir| dir.strip_prefix(root).ok())
                .and_then(Path::to_str)
            else {
                return;
            };
            let group = group.replace(char::from(92), "/");
            if !group.is_empty() && !group.split('/').all(crate::package::safe_component) {
                return;
            }
            groups.push(group);
        }
        self.group_folders = true;
        for (item, group) in self.items.iter_mut().zip(groups) {
            item.source_group = group;
        }
    }

    /// Preserve the resource identity only when all garments for a ped agree.
    pub(crate) fn recover_resource_settings(
        &mut self,
        root: &Path,
        mode: Option<bool>,
        warnings: &mut Vec<String>,
    ) {
        if let Ok((_, manifest)) = crate::pack::read_manifest(root) {
            self.details = crate::pack::manifest_details(&manifest, warnings);
        }
        let replacements = self
            .items
            .iter()
            .filter(|item| {
                let prefix = Path::new(&item.model)
                    .file_name()
                    .and_then(|f| f.to_str())
                    .and_then(|name| name.split_once('^'))
                    .map(|(prefix, _)| prefix);
                let expected = match (item.gender.as_str(), item.slot.starts_with("p_")) {
                    ("female", false) => "mp_f_freemode_01",
                    ("female", true) => "mp_f_freemode_01_p",
                    ("male", false) => "mp_m_freemode_01",
                    ("male", true) => "mp_m_freemode_01_p",
                    _ => return false,
                };
                prefix.is_some_and(|name| name.eq_ignore_ascii_case(expected))
            })
            .count();
        if replacements != 0 && replacements != self.items.len() {
            warnings.push(format!("Found {replacements} base-game replacements alongside other models. Separate them before rebuilding to preserve IDs."));
        }
        self.addon = mode.unwrap_or(replacements == 0 || replacements != self.items.len());
        self.recover_layout(root, warnings);
    }

    pub(crate) fn recover_layout(&mut self, root: &Path, warnings: &mut Vec<String>) {
        if self.items.is_empty() {
            return;
        }
        self.recover_group_folders();
        self.category_folders = self.items.iter().all(|item| {
            let parent = Path::new(&item.model).parent();
            parent
                .and_then(Path::file_name)
                .is_some_and(|dir| dir.eq_ignore_ascii_case(&item.slot))
                && parent
                    .and_then(Path::parent)
                    .and_then(Path::file_name)
                    .is_some_and(|dir| dir.eq_ignore_ascii_case("stream"))
        });
        if !self.addon {
            return;
        }
        let stream = root.join("stream");
        let mut names = [String::new(), String::new()];
        for (i, (gender, ped)) in [("male", "mp_m_freemode_01"), ("female", "mp_f_freemode_01")]
            .into_iter()
            .enumerate()
        {
            let mut candidates = std::collections::BTreeSet::new();
            let mut missing = false;
            let mut bindings = Vec::new();
            for (row, item) in self
                .items
                .iter()
                .enumerate()
                .filter(|(_, item)| item.gender == gender)
            {
                let model = Path::new(&item.model)
                    .file_name()
                    .and_then(|v| v.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let prefix = if item.slot.starts_with("p_") {
                    format!("{ped}_p_")
                } else {
                    format!("{ped}_")
                };
                let Some(name) = model
                    .split_once('^')
                    .and_then(|(base, _)| base.strip_prefix(&prefix))
                    .filter(|name| crate::pack::validate_name(name).is_ok())
                else {
                    missing = true;
                    break;
                };
                bindings.push((row, name.to_owned()));
                candidates.insert(name.to_owned());
            }
            if candidates.len() > 1
                && !missing
                && candidates
                    .iter()
                    .all(|name| stream.join(format!("{ped}_{name}.ymt")).is_file())
            {
                for (row, name) in bindings {
                    self.items[row].collection = name;
                }
            } else if candidates.len() > 1 {
                warnings.push(format!("Several {gender} collections found. Check collection names and drawable IDs before rebuilding."));
            } else if !missing
                && let Some(name) = candidates.first()
                && stream.join(format!("{ped}_{name}.ymt")).is_file()
            {
                names[i] = name.clone();
            }
        }
        let [male, female] = names;
        self.female_collection_name = if female == male {
            String::new()
        } else {
            female
        };
        self.collection_name = male;
        crate::pack::clothing_info::recover(self, root, warnings);
    }

    pub(crate) fn validate_metadata(&self) -> Result<()> {
        for name in self
            .catalog_tags
            .iter()
            .chain(&self.remove_from_build_tags)
            .chain(&self.keep_empty_slot_tags)
            .chain(self.metadata_tag_rules.values().flatten())
        {
            crate::bulk::check_tag_names(name, name)?;
        }
        for name in &self.catalog_groups {
            crate::bulk::check_group_names(name, name)?;
        }
        self.layout().validate()?;
        for name in self.makeup.keys() {
            crate::extras::validate_makeup_name(name)?;
            ensure!(
                *name == name.to_ascii_lowercase(),
                "Makeup filenames must be lowercase"
            );
        }
        for item in &self.items {
            if !item.collection.is_empty() {
                crate::pack::validate_name(&item.collection)?;
            }
        }
        for camera in self.detail_views.into_iter().chain([self.camera]).flatten() {
            camera.validate()?;
        }
        self.details.validate()
    }

    pub(crate) fn map_assets(
        &mut self,
        mut resolve: impl FnMut(&Path) -> Result<PathBuf>,
    ) -> Result<()> {
        self.validate_metadata()?;
        for name in self.asset_paths_mut() {
            let path = resolve(Path::new(name)).with_context(|| format!("Asset {name}"))?;
            *name = path.to_str().context("Non-UTF-8 asset path")?.to_owned();
        }
        Ok(())
    }
    /// Visit the same paths in the same order as asset_paths_mut, without cloning the project.
    pub(crate) fn asset_paths(&self) -> impl Iterator<Item = &String> {
        self.zone_meshes
            .iter()
            .map(|m| &m.path)
            .chain(self.tattoos.iter().flat_map(|d| [&d.png, &d.template]))
            .chain(self.items.iter().flat_map(item_asset_paths))
            .chain(self.makeup.values())
    }

    fn asset_paths_mut(&mut self) -> impl Iterator<Item = &mut String> {
        self.zone_meshes
            .iter_mut()
            .map(|m| &mut m.path)
            .chain(
                self.tattoos
                    .iter_mut()
                    .flat_map(|d| [&mut d.png, &mut d.template]),
            )
            .chain(self.items.iter_mut().flat_map(item_paths))
            .chain(self.makeup.values_mut())
    }
    pub fn rebind(&mut self, paths: &ManagedPaths) {
        if paths.is_empty() {
            return;
        }
        for name in self.asset_paths_mut() {
            if let Some(dest) = paths.get(name) {
                name.clone_from(dest);
            }
        }
    }
}
pub type ManagedPaths = std::collections::HashMap<String, String>;

fn identical(a: &Path, b: &Path) -> Result<bool> {
    compare_bytes(a, b, false)
}

fn compare_bytes(a: &Path, b: &Path, allow_partial: bool) -> Result<bool> {
    let mut left = fs::File::open(a)?;
    let mut right = fs::File::open(b)?;
    let mut remaining = left.metadata()?.len();
    let target = right.metadata()?.len();
    if remaining > target || (!allow_partial && remaining != target) {
        return Ok(false);
    }
    let mut x = [0; 16384];
    let mut y = [0; 16384];
    while remaining > 0 {
        if allow_partial {
            crate::progress::checkpoint()?;
        }
        let n = remaining.min(x.len() as u64) as usize;
        left.read_exact(&mut x[..n])?;
        right.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] {
            return Ok(false);
        }
        remaining -= n as u64;
    }
    Ok(true)
}

pub(super) fn identical_bytes(bytes: &[u8], b: &Path) -> Result<bool> {
    let mut right = fs::File::open(b)?;
    if right.metadata()?.len() != bytes.len() as u64 {
        return Ok(false);
    }
    let mut y = [0u8; 16384];
    let mut offset = 0usize;
    while offset < bytes.len() {
        let n = (bytes.len() - offset).min(y.len());
        right.read_exact(&mut y[..n])?;
        if bytes[offset..offset + n] != y[..n] {
            return Ok(false);
        }
        offset += n;
    }
    Ok(true)
}

pub(crate) mod autosave;
mod import_stage;
pub(crate) use import_stage::ImportStage;
pub(crate) mod store;
#[cfg(test)]
fn store(root: &Path, src: &Path) -> Result<PathBuf> {
    store::Store::new(root).store(src)
}

pub(crate) fn revision_folder(path: &Path) -> bool {
    const SUFFIXES: [&[u8]; 2] = [b".vcloth.assets", b".vcloth.enhanced"];
    path.file_name().is_some_and(|name| {
        let bytes = name.as_encoded_bytes();
        SUFFIXES.iter().any(|suffix| {
            bytes[bytes.len().saturating_sub(suffix.len())..].eq_ignore_ascii_case(suffix)
        })
    })
}

/// Skip internal copies during discovery. Selecting a revision folder directly
/// still works for recovery, and normal project open resolves explicit paths.
pub(crate) fn source_entry(entry: &walkdir::DirEntry) -> bool {
    entry.depth() == 0
        || !entry.file_type().is_dir()
        || (!revision_folder(entry.path()) && !import_stage::is_private(entry.file_name()))
}

pub fn draft_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".draft");
    PathBuf::from(name)
}
fn enhanced_sidecar(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".enhanced");
    PathBuf::from(name)
}

pub(crate) fn enhanced_folder(path: &Path) -> PathBuf {
    let sidecar = enhanced_sidecar(path);
    if sidecar.exists() {
        sidecar
    } else {
        path.with_file_name("Enhanced")
    }
}

pub(crate) fn stage_revision(stage: &Path, project: Project, source: &Path) -> Result<()> {
    stage_named_revision(stage, "pack", project, source)
}

fn stage_named_revision(
    stage: &Path,
    name: &str,
    mut project: Project,
    source: &Path,
) -> Result<()> {
    let assets = MergeAssets::for_archive(&mut project, source)?;
    project.link_assets = false;
    stage_named(stage, name, project)?;
    assets.copy_into(stage)?;
    // Only editable revisions inherit the source project's library. Raw
    // imports and game exports can share staging helpers without inheriting it.
    if source
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("vcloth"))
    {
        let looks = crate::outfit::library::folder(&stage.join(format!("{name}.vcloth")))?;
        crate::outfit::library::stage_copy(source, &looks)?;
    }
    Ok(())
}

fn require_unused(path: &Path) -> Result<()> {
    for candidate in [
        path,
        &draft_path(path),
        &enhanced_sidecar(path),
        &path.with_added_extension("assets"),
        &crate::outfit::library::folder(path)?,
        &path.with_added_extension("bak"),
        &path.with_added_extension("history"),
    ] {
        ensure!(
            store::unlinked(candidate)?.is_none(),
            "Choose a new project name to preserve existing files. Already exists: {}",
            candidate.display()
        );
    }
    Ok(())
}

pub(crate) fn create_new(path: &Path, p: &Project) -> Result<Stamp> {
    let _guard = project_lock(path)?;
    require_unused(path)?;
    ensure!(
        p.items.is_empty() && p.tattoos.is_empty() && p.makeup.is_empty(),
        "Expected a blank project"
    );
    p.validate_metadata()?;
    let tmp = manifest_temp(path, p)?;
    publish_captured(tmp, |file| {
        file.persist_noclobber(path)?;
        Ok(())
    })
}

fn publish_captured(
    tmp: NamedTempFile,
    publish: impl FnOnce(NamedTempFile) -> Result<()>,
) -> Result<Stamp> {
    // A sync client can replace or delete the destination immediately after publication.
    // The tab must compare against the bytes we wrote, even in that case.
    let bytes = fs::read(tmp.path())?;
    crate::progress::begin_commit()?;
    publish(tmp)?;
    Ok(Some(std::sync::Arc::new(bytes)))
}

#[test]
fn new_project_baseline_survives_external_changes_during_publication() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let project = Project::default();
    for remove in [false, true] {
        let path = dir.path().join(format!("wardrobe-{remove}.vcloth"));
        let tmp = manifest_temp(&path, &project)?;
        let expected = fs::read(tmp.path())?;
        let baseline = publish_captured(tmp, |file| {
            file.persist_noclobber(&path)?;
            if remove {
                fs::remove_file(&path)?;
            } else {
                fs::write(&path, b"external replacement")?;
            }
            Ok(())
        })?;
        assert_eq!(baseline.as_deref(), Some(&expected));
        assert!(!stamp_matches(&path, &baseline)?);
    }
    Ok(())
}

pub(crate) fn save_copy(path: &Path, source: &Path, snapshot: Project) -> Result<()> {
    save_copy_with_generated(path, source, snapshot, &[])
}

pub(crate) fn save_copy_with_generated(
    path: &Path,
    source: &Path,
    mut snapshot: Project,
    generated: &[tempfile::TempDir],
) -> Result<()> {
    let _guard = project_lock(path)?;
    require_unused(path)?;
    let paired = enhanced_sidecar(path);
    let looks = crate::outfit::library::folder(path)?;
    let root = path.with_added_extension("assets");
    snapshot.validate_metadata()?;
    let enhanced = MergeAssets::for_archive(&mut snapshot, source)?;
    let parent = path.parent().context("Missing copy folder")?;
    let stage = tempfile::tempdir_in(parent)?;
    let staged_looks = stage.path().join("outfits");
    let has_looks = crate::outfit::library::stage_copy(source, &staged_looks)?;
    enhanced.copy_into(stage.path())?;
    // Keep the final directory name so relative paths in the manifest stay
    // correct after publication. Linked Save As resolves against the real parent.
    let staged = stage
        .path()
        .join(root.file_name().context("Missing asset folder")?);
    fs::create_dir(&staged)?;
    store::stage_checked(
        &staged,
        &mut snapshot,
        false,
        true,
        None,
        Some(&store::scratch_roots(generated)),
        Some(parent),
    )?;
    let tmp = manifest_temp(path, &snapshot)?;
    // A sync client can add a project or its recovery files during a long copy.
    require_unused(path)?;
    crate::progress::begin_commit()?;
    publish_directory(&staged, &root)?;
    if enhanced.available() {
        publish_directory(&stage.path().join("Enhanced"), &paired)?;
    }
    if has_looks {
        publish_directory(&staged_looks, &looks)?;
    } else {
        ensure!(
            store::unlinked(&looks)?.is_none(),
            "Destination outfit folder appeared during copy"
        );
    }
    tmp.persist_noclobber(path)?;
    Ok(())
}

/// Consume a new project inside an unpublished, disposable directory.
/// The caller publishes the entire directory only after this returns successfully.
pub(crate) fn stage_new(folder: &Path, snapshot: Project) -> Result<()> {
    stage_named(folder, "pack", snapshot)
}

fn stage_named(folder: &Path, name: &str, snapshot: Project) -> Result<()> {
    stage_import(folder, name, snapshot, None)
}
pub(crate) fn stage_import(
    folder: &Path,
    name: &str,
    mut snapshot: Project,
    report: Option<&mut crate::dct::Report>,
) -> Result<()> {
    let folder = std::path::absolute(folder)?;
    ensure!(
        fs::read_dir(&folder)?.next().is_none(),
        "Expected an empty staging directory"
    );
    snapshot.validate_metadata()?;
    let root = folder.join(format!("{name}.vcloth.assets"));
    fs::create_dir(&root)?;
    if let Some(report) = report {
        let checks = store::CopyChecks::default();
        store::stage_checked(&root, &mut snapshot, false, true, Some(&checks), None, None)?;
        report.verify_copy(
            &mut snapshot,
            &folder,
            &checks.into_inner().unwrap_or_else(|e| e.into_inner()),
        )?;
    } else {
        store::stage(&root, &mut snapshot, false, true)?;
    }
    publish_manifest(&folder.join(format!("{name}.vcloth")), &snapshot, false)
}

/// Publish a finished directory once. A short-lived Windows reader can block
/// the rename by holding either the directory or one of its children.
pub(crate) fn publish_directory(stage: &Path, dest: &Path) -> Result<()> {
    let mut delays = [15, 30, 60, 120, 240].into_iter();
    loop {
        match dest.symlink_metadata() {
            Ok(_) => anyhow::bail!("Destination already exists: {}", dest.display()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        match fs::rename(stage, dest) {
            Ok(()) => return Ok(()),
            Err(error) => {
                if cfg!(windows)
                    && matches!(error.raw_os_error(), Some(5 | 32 | 33))
                    && let Some(ms) = delays.next()
                {
                    std::thread::sleep(std::time::Duration::from_millis(ms));
                    continue;
                }
                return Err(error)
                    .with_context(|| format!("Cannot publish folder {}", dest.display()));
            }
        }
    }
}

pub(crate) fn validate_import_folder(dest: &Path) -> Result<(&Path, &str)> {
    let parent = dest.parent().context("Missing destination folder")?;
    let name = dest
        .file_name()
        .and_then(|s| s.to_str())
        .context("Missing project name")?;
    crate::pack::validate_name(name)?;
    ensure!(
        !dest.try_exists()? && !dest.is_symlink(),
        "Choose an unused folder name."
    );
    Ok((parent, name))
}

/// Build an editable project in a separate directory. Never write into the resource.
pub fn save_import(project: Project, destination: &Path) -> Result<PathBuf> {
    save_with_assets(project, destination, &MergeAssets::default())
}

pub(crate) fn save_with_assets(
    project: Project,
    destination: &Path,
    assets: &MergeAssets,
) -> Result<PathBuf> {
    let dest = std::path::absolute(destination)?;
    let (_, name) = validate_import_folder(&dest)?;
    let stage = ImportStage::new(&dest)?;
    stage_named(stage.path(), name, project)?;
    assets.copy_into(stage.path())?;
    crate::progress::begin_commit()?;
    stage.publish(&dest)?;
    Ok(dest.join(format!("{name}.vcloth")))
}

/// Recognize the directory layout emitted by export_dual without moving
/// either source tree. Unrelated folders remain ordinary imports.
pub(crate) fn paired_roots(root: &Path) -> Result<Option<(PathBuf, PathBuf)>> {
    let legacy = root.join("Legacy");
    let enhanced = root.join("Enhanced");
    if !legacy.is_dir() || !enhanced.is_dir() {
        return Ok(None);
    }
    let resources = |dir: &Path| -> Result<Vec<PathBuf>> {
        ensure!(
            store::unlinked(dir)?.is_some_and(|m| m.is_dir()),
            "Expected an edition folder"
        );
        let mut found = Vec::new();
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_dir()
                && path.join("stream").is_dir()
                && (path.join("fxmanifest.lua").is_file() || path.join("__resource.lua").is_file())
            {
                ensure!(
                    store::unlinked(&path)?.is_some_and(|m| m.is_dir()),
                    "Expected a local clothing resource"
                );
                found.push(path);
            }
        }
        Ok(found)
    };
    let old = resources(&legacy)?;
    let modern = resources(&enhanced)?;
    if old.is_empty() && modern.is_empty() {
        return Ok(None);
    }
    ensure!(
        old.len() == 1 && modern.len() == 1 && old[0].file_name() == modern[0].file_name(),
        "Choose one matching resource in Legacy and Enhanced, or import one edition separately."
    );
    Ok(Some((old[0].clone(), modern[0].clone())))
}

pub(crate) fn load_pair(
    legacy: &Path,
    enhanced: &Path,
    gender: &str,
    mode: Option<bool>,
    scratch: &Path,
) -> Result<(Project, MergeAssets, Vec<String>)> {
    crate::pack::read_manifest(legacy)?;
    crate::pack::read_manifest(enhanced)?;
    let mut makeup = Default::default();
    let mut tattoos = crate::tattoo::Recovered::default();
    let (items, mut warnings) = crate::pack::scan_with_artwork(
        &[legacy.to_owned()],
        gender,
        Some((scratch, &mut tattoos)),
        Some((&mut makeup, None)),
    )?;
    crate::pack::conditional_switches(&items)?;
    let mut project = Project {
        items,
        tattoos: tattoos.designs,
        tattoo_outputs: tattoos.outputs,
        tattoos_dump: tattoos.dump,
        makeup,
        female: gender == "female",
        ..Default::default()
    };
    project.recover_resource_settings(legacy, mode, &mut warnings);
    let assets = MergeAssets::paired(&mut project, enhanced)?;
    Ok((project, assets, warnings))
}

pub(crate) fn ensure_import_destination(source: &Path, destination: &Path) -> Result<()> {
    let dest = std::path::absolute(destination)?;
    let parent = dest.parent().context("Missing destination folder")?;
    ensure!(
        !parent.canonicalize()?.starts_with(source.canonicalize()?),
        "Choose a folder outside the original resource."
    );
    Ok(())
}

pub fn from_resource(source: &Path, destination: &Path) -> Result<(PathBuf, Vec<String>)> {
    if let Some((legacy, modern)) = paired_roots(source)? {
        ensure_import_destination(source, destination)?;
        let scratch = tempfile::tempdir()?;
        let (p, assets, warnings) = load_pair(&legacy, &modern, "male", None, scratch.path())?;
        let file = save_with_assets(p, destination, &assets)?;
        return Ok((file, warnings));
    }
    from_paired_resource(source, destination, None)
}

pub(crate) fn from_paired_resource(
    source: &Path,
    destination: &Path,
    enhanced: Option<&Path>,
) -> Result<(PathBuf, Vec<String>)> {
    let source = source.canonicalize()?;
    crate::pack::read_manifest(&source)?;
    ensure!(
        source.join("stream").is_dir(),
        "Choose a clothing resource with a stream folder."
    );
    let dest = std::path::absolute(destination)?;
    ensure_import_destination(&source, &dest)?;
    let (_, name) = validate_import_folder(&dest)?;
    let scratch = tempfile::tempdir()?;
    let mut makeup = Default::default();
    let mut tattoos = crate::tattoo::Recovered::default();
    let (items, mut warnings) = crate::pack::scan_with_artwork(
        std::slice::from_ref(&source),
        "male",
        Some((scratch.path(), &mut tattoos)),
        Some((&mut makeup, None)),
    )?;
    crate::pack::conditional_switches(&items)?;
    let mut project = Project {
        items,
        tattoos: tattoos.designs,
        tattoo_outputs: tattoos.outputs,
        tattoos_dump: tattoos.dump,
        makeup,
        ..Default::default()
    };
    project.recover_resource_settings(&source, None, &mut warnings);
    let stage = ImportStage::new(&dest)?;
    stage_named(stage.path(), name, project)?;
    if let Some(folder) = enhanced {
        // Only a private extraction folder on the destination volume is moved.
        fs::rename(folder, stage.path().join("Enhanced"))?;
    }
    crate::progress::begin_commit()?;
    ensure!(
        !dest.try_exists()? && !dest.is_symlink(),
        "Choose an unused folder name."
    );
    stage.publish(&dest)?;
    Ok((dest.join(format!("{name}.vcloth")), warnings))
}

#[cfg(test)]
pub fn save(path: &Path, p: &Project) -> Result<()> {
    let _lock = project_lock(path)?;
    write_snapshot(path, p, &Default::default()).map(drop)
}
#[cfg(test)]
pub fn draft(path: &Path, p: &Project) -> Result<()> {
    let expected = stamp(path)?;
    let session = autosave::Session::opened(stamp(&draft_path(path))?, true);
    session.queue(path, p, &expected, 1, None).run()
}
fn write_snapshot(path: &Path, p: &Project, scratch: &store::Scratch) -> Result<ManagedPaths> {
    let path = std::path::absolute(path)?;
    let mut snapshot = p.clone();
    let managed = stage_snapshot(&path, &mut snapshot, false, scratch)?;
    publish_manifest(&path, &snapshot, false)?;
    Ok(managed)
}

fn stage_snapshot(
    path: &Path,
    snapshot: &mut Project,
    rebind: bool,
    scratch: &store::Scratch,
) -> Result<ManagedPaths> {
    let mut assets = path.as_os_str().to_owned();
    assets.push(".assets");
    let root = PathBuf::from(assets);
    ensure!(!root.is_symlink(), "Linked asset root");
    fs::create_dir_all(&root)?;
    snapshot.validate_metadata()?;
    store::stage_checked(&root, snapshot, rebind, false, None, Some(scratch), None)
}

/// All generated files remain private until the editor accepts the import.
/// Drop the named file before its parent directory on cancellation.
pub(crate) struct LinkedImport {
    manifest: NamedTempFile,
    manifest_hash: [u8; 32],
    inputs: std::collections::HashMap<PathBuf, store::AssetStamp>,
    _stage: tempfile::TempDir,
    assets: Option<PathBuf>,
    path: PathBuf,
}

impl LinkedImport {
    pub(crate) fn destination(&self) -> &Path {
        &self.path
    }

    pub(crate) fn prepare(
        path: &Path,
        mut snapshot: Project,
        scratch: Option<&Path>,
    ) -> Result<Self> {
        crate::progress::checkpoint()?;
        let path = std::path::absolute(path)?;
        ensure!(
            path.extension().is_some_and(|e| e.eq_ignore_ascii_case("vcloth")),
            "Choose a new .vcloth filename for linked import"
        );
        require_unused(&path)?;
        snapshot.link_assets = true;
        snapshot.validate_metadata()?;
        let parent = path.parent().context("Missing project directory")?;
        let stage = tempfile::tempdir_in(parent)?;
        let manifest_path = stage.path().join(path.file_name().context("Missing project name")?);
        let root = manifest_path.with_added_extension("assets");
        fs::create_dir(&root)?;
        let roots = scratch.map(|dir| store::Scratch::from([dir.to_owned()]));
        // Resolve links against the final parent, but only write inside the stage.
        store::stage_checked(
            &root, &mut snapshot, false, true, None, roots.as_ref(), Some(parent),
        )?;
        crate::progress::checkpoint()?;
        let assets = fs::read_dir(&root)?.next().transpose()?.map(|_| root);
        let manifest = manifest_temp(&manifest_path, &snapshot)?;
        crate::progress::checkpoint()?;
        let manifest_hash = store::digest(manifest.path())?;
        let mut inputs = std::collections::HashMap::new();
        let generated = linked_assets_name(&path)?;
        for asset in snapshot.asset_paths_mut() {
            crate::progress::checkpoint()?;
            let relative = Path::new(asset.as_str());
            if inputs.contains_key(relative) {
                continue;
            }
            let base = if relative.starts_with(&generated) { stage.path() } else { parent };
            inputs.insert(relative.to_owned(), store::asset_stamp(&base.join(relative))?);
        }
        Ok(Self { manifest, manifest_hash, inputs, _stage: stage, assets, path })
    }

    pub(crate) fn publish(self) -> Result<PathBuf> {
        self.publish_with(|manifest, path| {
            manifest.persist_noclobber(path)?;
            Ok(())
        })
    }

    fn publish_with(self, install: impl FnOnce(NamedTempFile, &Path) -> Result<()>) -> Result<PathBuf> {
        crate::progress::checkpoint()?;
        let _guard = project_lock(&self.path)?;
        require_unused(&self.path)?;
        let parent = self.path.parent().context("Missing project directory")?;
        let generated = linked_assets_name(&self.path)?;
        for (relative, expected) in &self.inputs {
            crate::progress::checkpoint()?;
            let base = if relative.starts_with(&generated) { self._stage.path() } else { parent };
            let resolved = resolve_managed(base, relative)
                .with_context(|| format!("Import asset {}", relative.display()))?;
            ensure!(
                store::asset_stamp(Path::new(&resolved))? == *expected,
                "Import asset changed. Import again. {}", relative.display()
            );
        }
        ensure!(store::digest(self.manifest.path())? == self.manifest_hash, "Staged project changed");
        let target = parent.join(&generated);
        let staged = self.assets.as_deref().map(same_file::Handle::from_path).transpose()?;
        crate::progress::begin_commit()?;
        if let Some(assets) = &self.assets {
            publish_directory(assets, &target)?;
        }
        if let Err(error) = install(self.manifest, &self.path) {
            if let (Some(original), Some(assets)) = (staged, &self.assets) {
                // A concurrent writer may have won the manifest name. Only
                // withdraw our own directory and never touch their manifest.
                ensure!(
                    same_file::Handle::from_path(&target)? == original,
                    "Import failed and the asset folder changed. Check {}", target.display()
                );
                publish_directory(&target, assets)
                    .with_context(|| format!("Could not withdraw {}", target.display()))?;
                // Preserve files added or changed by a sync client during publication.
                let intact = walkdir::WalkDir::new(assets).follow_root_links(false)
                    .into_iter().all(|entry| {
                        let Ok(entry) = entry else { return false };
                        if entry.file_type().is_dir() { return true; }
                        let Ok(key) = entry.path().strip_prefix(self._stage.path()) else { return false };
                        self.inputs.get(key).is_some_and(|stamp| {
                            store::asset_stamp(entry.path()).is_ok_and(|current| current == *stamp)
                        })
                    });
                if !intact {
                    let retained = self._stage.keep();
                    return Err(error.context(format!("Changed import files retained in {}", retained.display())));
                }
            }
            return Err(error);
        }
        Ok(self.path)
    }
}

fn linked_assets_name(path: &Path) -> Result<PathBuf> {
    Ok(Path::new(path.file_name().context("Missing project name")?).with_added_extension("assets"))
}

pub(crate) fn create_linked(
    path: &Path,
    snapshot: Project,
    scratch: Option<&Path>,
) -> Result<()> {
    LinkedImport::prepare(path, snapshot, scratch)?.publish()?;
    Ok(())
}

#[test]
fn linked_import_is_private_until_publish_and_rechecks_sidecars() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let scratch = tempfile::tempdir_in(folder.path())?;
    let path = folder.path().join("new.vcloth");
    let assets = path.with_added_extension("assets");
    let model = folder.path().join("local.ydd");
    let texture = scratch.path().join("converted.ytd");
    fs::write(&model, b"local")?;
    fs::write(&texture, b"generated")?;
    let prepare = || LinkedImport::prepare(&path, Project {
        items: vec![crate::pack::Item {
            model: model.display().to_string(),
            textures: vec![texture.display().to_string()],
            ..Default::default()
        }],
        ..Default::default()
    }, Some(scratch.path()));
    let pending = prepare()?;
    let stage = pending._stage.path().to_owned();
    assert!(pending.assets.is_some() && stage.is_dir());
    assert!(!assets.exists() && !path.exists());
    let token = crate::progress::Cancellation::default();
    token.cancel();
    assert!(crate::progress::with_cancellation(Some(token), || pending.publish()).is_err());
    assert!(!stage.exists() && !assets.exists() && !path.exists());

    let pending = prepare()?;
    let stage = pending._stage.path().to_owned();
    fs::create_dir(&assets)?;
    fs::write(assets.join("keep"), b"existing")?;
    assert!(pending.publish().is_err());
    assert!(!stage.exists() && !path.exists());
    assert_eq!(fs::read(assets.join("keep"))?, b"existing");
    assert_eq!(fs::read_dir(&assets)?.count(), 1);
    assert_eq!(fs::read(model)?, b"local");
    assert_eq!(fs::read(texture)?, b"generated");
    Ok(())
}

#[test]
fn linked_import_rechecks_inputs_and_withdraws_assets_on_conflict() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let scratch = tempfile::tempdir_in(folder.path())?;
    let path = folder.path().join("linked.vcloth");
    let assets = path.with_added_extension("assets");
    let model = folder.path().join("shirt.ydd");
    let converted = scratch.path().join("colour.ytd");
    fs::write(&model, b"model")?;
    fs::write(&converted, b"generated")?;
    let prepare = || LinkedImport::prepare(&path, Project {
        items: vec![crate::pack::Item {
            model: model.display().to_string(),
            textures: vec![converted.display().to_string()],
            ..Default::default()
        }],
        ..Default::default()
    }, Some(scratch.path()));

    let pending = prepare()?;
    fs::remove_file(&model)?;
    assert!(pending.publish().is_err());
    assert!(!path.exists() && !assets.exists());
    fs::write(&model, b"model")?;
    let pending = prepare()?;
    fs::write(pending.manifest.path(), b"damaged")?;
    assert!(pending.publish().is_err());
    assert!(!path.exists() && !assets.exists());

    let pending = prepare()?;
    let stage = pending._stage.path().to_owned();
    let conflict = pending.publish_with(|manifest, destination| {
        assert!(assets.is_dir());
        fs::write(destination, b"concurrent")?;
        manifest.persist_noclobber(destination)?;
        Ok(())
    });
    assert!(conflict.is_err());
    assert_eq!(fs::read(&path)?, b"concurrent");
    assert!(!assets.exists() && !stage.exists());
    fs::rename(&path, folder.path().join("concurrent.vcloth"))?;
    prepare()?.publish()?;
    let opened = open(&path)?;
    assert_eq!(fs::read(&opened.items[0].model)?, b"model");
    assert_eq!(fs::read(&opened.items[0].textures[0])?, b"generated");
    Ok(())
}

#[test]
fn linked_import_rejects_orphaned_project_sidecars() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("linked.vcloth");
    for ext in ["bak", "draft", "history", "outfits", "enhanced", "assets"] {
        let sidecar = path.with_added_extension(ext);
        let marker = if matches!(ext, "bak" | "draft") {
            sidecar.clone()
        } else {
            fs::create_dir(&sidecar)?;
            sidecar.join("keep")
        };
        fs::write(&marker, b"original")?;
        assert!(create_linked(&path, Project::default(), None).is_err());
        assert!(!path.exists());
        assert_eq!(fs::read(&marker)?, b"original");
        fs::rename(&sidecar, folder.path().join(ext))?;
    }
    create_linked(&path, Project::default(), None)?;
    assert!(open(&path)?.link_assets);
    Ok(())
}

#[test]
fn linked_import_copies_generated_textures_under_project_root() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let scratch = tempfile::tempdir_in(folder.path())?;
    let model = folder.path().join("shirt.ydd");
    let texture = scratch.path().join("generated.ytd");
    fs::write(&model, b"model")?;
    fs::write(&texture, b"generated")?;
    let project = Project {
        items: vec![crate::pack::Item {
            model: model.to_string_lossy().into_owned(),
            textures: vec![texture.to_string_lossy().into_owned()],
            ..Default::default()
        }],
        ..Default::default()
    };
    let path = folder.path().join("linked.vcloth");
    create_linked(&path, project, Some(scratch.path()))?;
    drop(scratch);
    let saved: Project = serde_json::from_slice(&fs::read(path)?)?;
    assert!(saved.link_assets);
    assert_eq!(saved.items[0].model, "shirt.ydd");
    assert_eq!(
        fs::read(folder.path().join(&saved.items[0].textures[0]))?,
        b"generated"
    );
    Ok(())
}

fn manifest_temp(path: &Path, snapshot: &Project) -> Result<NamedTempFile> {
    let base = path.parent().context("Missing project directory")?;
    crate::progress::report(format_args!("Writing project manifest"));
    let mut tmp = NamedTempFile::new_in(base)?;
    {
        use std::io::Write;
        let mut writer = io::BufWriter::new(&mut tmp);
        serde_json::to_writer_pretty(&mut writer, snapshot)?;
        writer.flush()?;
    }
    tmp.as_file().sync_all()?;
    Ok(tmp)
}

fn publish_manifest(path: &Path, snapshot: &Project, draft: bool) -> Result<()> {
    let tmp = manifest_temp(path, snapshot)?;
    if draft {
        tmp.persist(draft_path(path))?;
        return Ok(());
    }
    if path.try_exists()? {
        return backups::publish(path, tmp, || Ok(()));
    }
    tmp.persist(path)?;
    Ok(())
}

thread_local! {
    static ITEMS_WINDOW: std::cell::Cell<Option<(usize, usize, usize)>> = const { std::cell::Cell::new(None) };
}

fn read_items_window<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Vec<crate::pack::Item>, D::Error> {
    let Some((start, end, _)) = ITEMS_WINDOW.with(|c| c.get()) else {
        return Vec::<crate::pack::Item>::deserialize(d);
    };
    struct WindowVisitor {
        start: usize,
        end: usize,
    }
    impl<'de> serde::de::Visitor<'de> for WindowVisitor {
        type Value = (Vec<crate::pack::Item>, usize);
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a sequence of garment items")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut out = Vec::with_capacity(self.end.saturating_sub(self.start).min(512));
            let mut index = 0usize;
            while index < self.start {
                if seq.next_element::<serde::de::IgnoredAny>()?.is_none() {
                    return Ok((out, index));
                }
                index += 1;
            }
            while index < self.end {
                let Some(item) = seq.next_element::<crate::pack::Item>()? else {
                    return Ok((out, index));
                };
                out.push(item);
                index += 1;
            }
            while seq.next_element::<serde::de::IgnoredAny>()?.is_some() {
                index += 1;
            }
            Ok((out, index))
        }
    }
    let (items, total) = d.deserialize_seq(WindowVisitor { start, end })?;
    ITEMS_WINDOW.with(|c| c.set(Some((start, end, total))));
    Ok(items)
}

struct WindowGuard;
impl Drop for WindowGuard {
    fn drop(&mut self) {
        ITEMS_WINDOW.with(|c| c.set(None));
    }
}

fn read_manifest(path: &Path) -> Result<Project> {
    let mut file = fs::File::open(path)?;
    if ITEMS_WINDOW.with(|c| c.get().is_none())
        && let Ok(len) = usize::try_from(file.metadata()?.len())
        && (index::MIN_BYTES..=index::MAX_BYTES).contains(&len)
    {
        let mut bytes = Vec::with_capacity(len);
        file.read_to_end(&mut bytes)?;
        return index::parse(path, &bytes);
    }
    let reader = io::BufReader::with_capacity(64 * 1024, file);
    Ok(serde_json::from_reader(reader)?)
}

fn read_manifest_page(path: &Path, start: usize, end: usize) -> Result<(Project, usize)> {
    // Bound transient storage for single-item previews. Huge manifests still
    // use the original streaming window and never allocate the whole file.
    const PAGE_BYTES: u64 = 64 * 1024 * 1024;
    let mut file = fs::File::open(path)?;
    let len = file.metadata()?.len();
    let mut bytes = Vec::new();
    if (index::MIN_BYTES as u64..=PAGE_BYTES).contains(&len) {
        bytes.reserve(len as usize);
        (&mut file).take(PAGE_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 <= PAGE_BYTES
            && let Some(result) = index::page(&bytes, start, end)? {
            return Ok(result);
        }
    }
    ITEMS_WINDOW.with(|c| c.set(Some((start, end, 0))));
    let _guard = WindowGuard;
    let reader = io::BufReader::with_capacity(64 * 1024, bytes.as_slice().chain(file));
    let project: Project = serde_json::from_reader(reader)?;
    let total = ITEMS_WINDOW.with(|c| c.get().map_or(project.items.len(), |(_, _, n)| n));
    Ok((project, total))
}

/// Resolve shared assets and the requested rows only. Full opens still check every row.
pub(crate) fn open_page(path: &Path, offset: u64, limit: u64) -> Result<(Project, usize, usize)> {
    let path = std::path::absolute(path)?;
    let base = path.parent().context("Missing project directory")?;
    let start = usize::try_from(offset).unwrap_or(usize::MAX);
    let end = start.saturating_add(usize::try_from(limit).unwrap_or(usize::MAX));
    let (project, count) = read_manifest_page(&path, start, end)?;
    let clamped_start = start.min(count);
    Ok((resolve_project(project, base)?, count, clamped_start))
}

/// Load and resolve only a single garment row (plus shared project metadata).
pub(crate) fn open_single_item(path: &Path, item_index: usize) -> Result<Project> {
    let (project, count, _) = open_page(path, item_index as u64, 1)?;
    ensure!(
        item_index < count && !project.items.is_empty(),
        "Item out of range"
    );
    Ok(project)
}

pub fn open(path: &Path) -> Result<Project> {
    let path = std::path::absolute(path)?;
    let base = path.parent().context("Missing project directory")?;
    resolve_project(read_manifest(&path)?, base)
}

/// Resolve assets only after applying saved rules for a full FiveM build.
pub(crate) fn open_fivem_build(
    path: &Path,
    scratch: &Path,
) -> Result<(Project, Option<Vec<usize>>)> {
    let path = std::path::absolute(path)?;
    let base = path.parent().context("Missing project directory")?;
    let _t = crate::profile::span("project.open");
    let project = read_manifest(&path)?;
    project.validate_metadata()?;
    let (build, indices) = project.prepare_fivem_build(Some(scratch), Some(base))?;
    let build = match build {
        std::borrow::Cow::Borrowed(_) => resolve_project(project, base)?,
        std::borrow::Cow::Owned(build) => build,
    };
    Ok((build, indices))
}

/// Only for file inventory. Editing and export require a complete managed project.
pub(crate) fn open_for_report(path: &Path) -> Result<Project> {
    let path = std::path::absolute(path)?;
    let base = path.parent().context("Missing project directory")?;
    let mut project = read_manifest(&path)?;
    project.map_assets(|relative| {
        let mut file = base.to_owned();
        let mut missing = false;
        let mut parts = relative.components().peekable();
        ensure!(parts.peek().is_some(), "Missing managed file");
        while let Some(part) = parts.next() {
            ensure!(managed_component(part), "Invalid project path");
            file.push(part);
            if !missing {
                match store::unlinked(&file)? {
                    None => missing = true,
                    Some(meta) if parts.peek().is_some() => {
                        ensure!(meta.is_dir(), "Expected an asset directory");
                    }
                    Some(_) => {}
                }
            }
        }
        Ok(file)
    })?;
    Ok(project)
}

/// Decode the exact bytes later compared under the autosave lock.
pub(crate) fn reload(path: &Path) -> Result<(Project, Stamp)> {
    let absolute = std::path::absolute(path)?;
    let current = stamp(&absolute)?;
    let project = open_captured(&absolute, &current)?;
    Ok((project, current))
}

pub(crate) fn open_captured(path: &Path, current: &Stamp) -> Result<Project> {
    let base = path.parent().context("Missing project directory")?;
    let bytes = current
        .as_ref()
        .context("The saved project is missing. Use Save as to keep this tab.")?;
    resolve_project(index::parse(path, bytes)?, base)
}

fn resolve_project(mut project: Project, base: &Path) -> Result<Project> {
    let _span = crate::profile::span("project.resolve");
    project.validate_metadata()?;
    for item in &mut project.items {
        if let Some(preset) = item.behavior.pending_durty_audio
            && item.behavior.audio.is_none()
            && let Some(sound) = crate::pack::audio::durty_preset(&item.slot, preset)
        {
            item.behavior.audio = Some(sound.into());
            item.behavior.pending_durty_audio = None;
        }
    }
    let mut paths: Vec<_> = project.asset_paths_mut().collect();
    // A flat pack can share one directory listing across all workers.
    let mut flat = paths.len() >= 4096;
    if flat {
        for batch in paths.chunks(4096) {
            crate::progress::checkpoint()?;
            if batch
                .chunk_by(|a, b| a.as_str() == b.as_str())
                .any(|run| run[0].contains(['/', '\\', ':']))
            {
                flat = false;
                break;
            }
        }
    }
    if !flat {
        store::group_checks(&mut paths)?;
    }
    let total = paths.len();
    let root_listing = if flat {
        listed_assets(base, Path::new(paths[0]), total)?
    } else {
        None
    };
    let workers = std::thread::available_parallelism()
        .map_or(4, usize::from)
        .min(8)
        .min(total.div_ceil(1024));
    let observer = crate::progress::current();
    let scheduled = std::sync::atomic::AtomicUsize::new(0);
    let cancel = crate::progress::Cancellation::current();
    let resolve = |chunk: &mut [&mut String]| -> Result<()> {
        let mut recent = std::collections::HashMap::<String, String>::new();
        let mut remaining = chunk.len();
        let mut next_report = 0;
        for group in chunk.chunk_by_mut(|a, b| {
            flat || a.as_str() == b.as_str()
                || Path::new(a).parent().map(Path::as_os_str)
                    == Path::new(b).parent().map(Path::as_os_str)
        }) {
            let siblings;
            let listed = if flat {
                &root_listing
            } else {
                siblings = listed_assets(base, Path::new(group[0]), group.len())?;
                &siblings
            };
            for name in group {
                if next_report == 0 {
                    crate::progress::checkpoint()?;
                    next_report = remaining.min(256);
                    if let Some(status) = &observer {
                        let mut status = status.lock().unwrap_or_else(|e| e.into_inner());
                        let n = scheduled
                            .fetch_add(next_report, std::sync::atomic::Ordering::Relaxed)
                            + 1;
                        *status = format!("Checking assets · {n} of {total}");
                    }
                }
                remaining -= 1;
                next_report -= 1;
                if let Some((folder, files)) = listed
                    && let Some(leaf) = Path::new(name).file_name()
                    && files.contains(leaf)
                {
                    **name = folder
                        .join(leaf)
                        .into_os_string()
                        .into_string()
                        .map_err(|_| anyhow::anyhow!("Non-UTF-8 asset path"))?;
                    continue;
                }
                if let Some(file) = recent.get(name.as_str()) {
                    (**name).clone_from(file);
                    continue;
                }
                let file = resolve_managed(base, Path::new(name))
                    .with_context(|| format!("Asset {name}"))?;
                if recent.len() >= 4096 {
                    recent.clear();
                }
                let relative = std::mem::replace(*name, file.clone());
                recent.insert(relative, file);
            }
        }
        Ok(())
    };
    if workers <= 1 {
        resolve(&mut paths)?;
    } else {
        std::thread::scope(|scope| -> Result<()> {
            let mut tasks = Vec::new();
            for chunk in paths.chunks_mut(total.div_ceil(workers)) {
                let handle = cancel.clone();
                tasks.push(
                    std::thread::Builder::new()
                        .name("open-assets".into())
                        .spawn_scoped(scope, move || {
                            if let Some(handle) = handle {
                                handle.attach();
                            }
                            resolve(chunk)
                        })?,
                );
            }
            for task in tasks {
                task.join()
                    .map_err(|_| anyhow::anyhow!("Asset check worker stopped"))??;
            }
            Ok(())
        })?;
    }
    Ok(project)
}

#[test]
fn repeated_flat_assets_resolve_in_order_and_check_the_last_path() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let base = dir.path();
    for name in ["shirt.ydd", "shared.ytd", "last.ytd"] {
        fs::write(base.join(name), b"asset")?;
    }
    let mut project = Project::default();
    project.items = vec![
        crate::pack::Item {
            model: "shirt.ydd".into(),
            textures: vec!["shared.ytd".into(); 28],
            ..Default::default()
        };
        160
    ];
    project.items[159].textures[27] = "last.ytd".into();
    let mut expected = project.clone();
    for path in expected.asset_paths_mut() {
        *path = resolve_managed(base, Path::new(path.as_str()))?;
    }
    let mut actual = resolve_project(project.clone(), base)?;
    assert!(actual.asset_paths_mut().eq(expected.asset_paths_mut()));
    fs::remove_file(base.join("last.ytd"))?;
    assert!(resolve_project(project.clone(), base).is_err());
    project.items[159].textures[27] = "../shared.ytd".into();
    assert!(resolve_project(project, base).is_err());
    Ok(())
}

#[derive(Debug)]
pub(crate) struct MissingAsset;

impl std::fmt::Display for MissingAsset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Missing managed file")
    }
}

// Read one listing for a run of siblings. Only exact, regular, unlinked
// entries qualify. Fall back to per-path validation for all other names.
fn listed_assets(
    base: &Path,
    first: &Path,
    count: usize,
) -> Result<Option<(PathBuf, std::collections::HashSet<std::ffi::OsString>)>> {
    // Windows returns file attributes with each directory entry. Even a
    // model and a few textures otherwise need repeated parent and leaf opens.
    if count < if cfg!(windows) { 4 } else { 16 } {
        return Ok(None);
    }
    let Some(parent) = first.parent() else {
        return Ok(None);
    };
    let mut folder = base.to_owned();
    for part in parent.components() {
        ensure!(managed_component(part), "Invalid project path");
        folder.push(part);
        ensure!(
            store::unlinked(&folder)?
                .context(MissingAsset)
                .with_context(|| format!("Missing asset directory {}", folder.display()))?
                .is_dir(),
            "Expected asset directory {}",
            folder.display()
        );
    }
    let Ok(entries) = fs::read_dir(&folder) else {
        return Ok(None);
    };
    let mut files = std::collections::HashSet::new();
    for (i, entry) in entries.enumerate() {
        if i % 256 == 0 {
            crate::progress::checkpoint()?;
        }
        // Avoid indexing a huge unrelated directory for a small selection.
        if i >= count.saturating_mul(4).max(32) {
            break;
        }
        let Ok(entry) = entry else { continue };
        if let Ok(metadata) = entry.metadata()
            && metadata.is_file()
            && store::check_link(&entry.path(), &metadata).is_ok()
        {
            files.insert(entry.file_name());
        }
    }
    Ok(Some((folder, files)))
}

// A nested Windows drive designator can become a prefix when pushed alone.
// Managed files also cannot refer to alternate data streams.
fn managed_component(part: Component<'_>) -> bool {
    matches!(part, Component::Normal(name)
        if !cfg!(windows) || !name.as_encoded_bytes().contains(&b':'))
}

#[cfg(windows)]
#[test]
fn managed_paths_reject_drive_components_and_streams() {
    for path in ["assets/D:/item.ydd", "assets/item.ydd:stream"] {
        assert!(!Path::new(path).components().all(managed_component));
    }
}

fn resolve_managed(base: &Path, relative: &Path) -> Result<String> {
    let mut file = base.to_owned();
    let mut parts = relative.components().peekable();
    ensure!(parts.peek().is_some(), "Missing managed file");
    while let Some(part) = parts.next() {
        ensure!(managed_component(part), "Invalid project path");
        file.push(part);
        let metadata = store::unlinked(&file)?.context(MissingAsset)?;
        if parts.peek().is_some() {
            ensure!(metadata.is_dir(), "Expected an asset directory");
        } else {
            ensure!(metadata.is_file(), "Missing managed file");
        }
    }
    file.into_os_string()
        .into_string()
        .map_err(|_| anyhow::anyhow!("Non-UTF-8 asset path"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn publication_preserves_staging_and_competing_destination() -> Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let root = tempfile::tempdir()?;
        let stage = root.path().join("stage");
        let dest = root.path().join("published");
        fs::create_dir(&stage)?;
        let manifest = stage.join("pack.vcloth");
        fs::write(&manifest, b"ours")?;
        let reader = fs::OpenOptions::new()
            .read(true)
            .share_mode(3)
            .open(&manifest)?;
        assert!(publish_directory(&stage, &dest).is_err());
        assert!(!dest.exists());
        assert_eq!(fs::read(&manifest)?, b"ours");
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(35));
                fs::create_dir(&dest).unwrap();
                fs::write(dest.join("pack.vcloth"), b"theirs").unwrap();
                drop(reader);
            });
            assert!(publish_directory(&stage, &dest).is_err());
        });
        assert_eq!(fs::read(manifest)?, b"ours");
        assert_eq!(fs::read(dest.join("pack.vcloth"))?, b"theirs");
        Ok(())
    }

    #[test]
    fn parallel_open_checks_the_last_asset_and_keeps_order() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("many.vcloth");
        let root = dir.path().join("assets");
        fs::create_dir(&root)?;
        for name in ["left.ydd", "right.ydd"] {
            fs::write(root.join(name), b"source")?;
        }
        let mut project = Project {
            items: (0..8193)
                .map(|i| crate::pack::Item {
                    model: if i % 2 == 0 {
                        "assets/left.ydd"
                    } else {
                        "assets/right.ydd"
                    }
                    .into(),
                    index: i,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        fs::write(&path, serde_json::to_vec(&project)?)?;
        let loaded = open(&path)?;
        for (i, item) in loaded.items.iter().enumerate() {
            assert_eq!(item.index as usize, i);
            assert_eq!(
                Path::new(&item.model),
                dir.path().join(&project.items[i].model)
            );
        }
        fs::create_dir(root.join("folder.ydd"))?;
        for invalid in [
            "assets/missing.ydd",
            "assets/folder.ydd",
            "assets",
            "assets/../many.vcloth",
            "",
        ] {
            project.items.last_mut().unwrap().model = invalid.into();
            fs::write(&path, serde_json::to_vec(&project)?)?;
            assert!(open(&path).is_err());
        }
        Ok(())
    }

    #[test]
    fn large_manifest_opens_and_relinks_across_buffer_boundaries() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("large.vcloth");
        let model = dir.path().join("model.ydd");
        let replacement = dir.path().join("replacement");
        fs::create_dir(&replacement)?;
        fs::write(&model, b"model")?;
        let item = crate::pack::Item {
            model: "model.ydd".into(),
            tags: (0..50_000).map(|i| format!("Café \"{i}\"")).collect(),
            ..Default::default()
        };
        let project = Project {
            items: vec![item],
            ..Default::default()
        };
        let mut json = serde_json::to_vec(&project)?;
        fs::write(&path, &json)?;
        assert_eq!(open(&path)?.items[0].tags, project.items[0].tags);
        fs::rename(&model, replacement.join("model.ydd"))?;
        let (restored, count) = relink(&path, &replacement)?;
        assert_eq!(count, 1);
        assert_eq!(restored.items[0].tags, project.items[0].tags);
        json.pop();
        fs::write(&path, json)?;
        assert!(relink(&path, &replacement).is_err());
        Ok(())
    }

    #[test]
    fn older_manifests_default_new_flags() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("old.vcloth");
        fs::write(&path, br#"{"items":[]}"#)?;
        let p = open(&path)?;
        assert!(!p.addon && !p.female);
        Ok(())
    }

    #[test]
    fn failed_asset_save_keeps_manifest_and_backup() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("pack.vcloth");
        save(&path, &Project::default())?;
        let before = fs::read(&path)?;
        let p = Project {
            items: vec![crate::pack::Item {
                model: dir.path().join("missing.ydd").to_string_lossy().into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(save(&path, &p).is_err());
        assert_eq!(fs::read(&path)?, before);
        assert!(!dir.path().join("pack.vcloth.bak").exists());
        Ok(())
    }

    #[test]
    fn interrupted_edit_preserves_saved_manifest() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("pack.vcloth");
        let mut p = Project::default();
        save(&path, &p)?;
        p.female = true;
        draft(&path, &p)?;
        assert!(!open(&path)?.female);
        assert!(open(&draft_path(&path))?.female);
        Ok(())
    }
    #[test]
    fn previous_manifest_is_recoverable() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("pack.json");
        let mut p = Project::default();
        save(&path, &p)?;
        p.addon = true;
        save(&path, &p)?;
        assert!(open(&path)?.addon);
        assert!(!open(&dir.path().join("pack.json.bak"))?.addon);
        Ok(())
    }

    #[test]
    fn managed_files_move_and_retain_old_versions() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let src = dir.path().join("shirt.ydd");
        let root = dir.path().join("project.assets");
        fs::write(&src, b"one")?;
        let old = store(&root, &src)?;
        assert_eq!(old, store(&root, &src)?);
        fs::write(&src, b"two")?;
        let new = store(&root, &src)?;
        fs::remove_file(src)?;
        let moved = dir.path().join("moved");
        fs::rename(&root, &moved)?;
        assert_eq!(fs::read(moved.join(old.strip_prefix(&root)?))?, b"one");
        assert_eq!(fs::read(moved.join(new.strip_prefix(&root)?))?, b"two");
        Ok(())
    }
}

// Each revision is a self-contained project. The head changes only after the copy is complete.
pub fn publish_revision(root: &Path, p: &Project, expected: u64, source: &Path) -> Result<u64> {
    fs::create_dir_all(root)?;
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(".lock"))?;
    lock.try_lock()
        .context("History is busy. Retry after the current save.")?;
    let head = revision(root)?;
    ensure!(
        head == expected,
        "History advanced to {head}. Save a local copy before loading the latest revision."
    );
    let next = head.checked_add(1).context("Revision overflow")?;
    let dest = root.join(format!("r{next}"));
    let temp = tempfile::tempdir_in(root)?;
    stage_named_revision(temp.path(), "project", p.clone(), source)?;
    crate::progress::begin_commit()?;
    publish_directory(temp.path(), &dest)?;
    Ok(next)
}
pub fn revision(root: &Path) -> Result<u64> {
    Ok(revisions(root)?.last().copied().unwrap_or(0))
}
pub fn revisions(root: &Path) -> Result<Vec<u64>> {
    let mut numbers = Vec::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if entry.file_type()?.is_dir()
            && let Some(n) = entry
                .file_name()
                .to_str()
                .and_then(|s| s.strip_prefix('r'))
                .and_then(|s| s.parse::<u64>().ok())
        {
            // Only canonical directory names can be reopened by pull().
            // A directory such as r01 must never masquerade as r1.
            if entry.file_name() == std::ffi::OsStr::new(&format!("r{n}")) && n > 0 {
                numbers.push(n);
            }
        }
    }
    numbers.sort_unstable();
    Ok(numbers)
}

pub fn checkout(root: &Path, requested: Option<u64>, destination: &Path) -> Result<(u64, PathBuf)> {
    let n = match requested {
        Some(n) => n,
        None => revision(root)?,
    };
    ensure!(n > 0, "Choose a published revision");
    let folder = root.join(format!("r{n}"));
    ensure!(
        store::unlinked(&folder)?.is_some_and(|m| m.is_dir()),
        "Missing revision {n}"
    );
    let file = folder.join("project.vcloth");
    ensure!(
        store::unlinked(&file)?.is_some_and(|m| m.is_file()),
        "Missing project in revision {n}"
    );
    let dest = std::path::absolute(destination)?;
    let parent = dest.parent().context("Missing checkout directory")?;
    ensure!(
        !parent.canonicalize()?.starts_with(root.canonicalize()?),
        "Choose a working folder outside shared history"
    );
    ensure!(
        store::unlinked(&dest)?.is_none(),
        "Choose an unused working folder"
    );
    let stage = tempfile::tempdir_in(parent)?;
    stage_revision(stage.path(), open(&file)?, &file)?;
    crate::progress::begin_commit()?;
    publish_directory(stage.path(), &dest)?;
    Ok((n, dest.join("pack.vcloth")))
}

#[cfg(test)]
pub fn pull(root: &Path) -> Result<(u64, Project)> {
    let n = revision(root)?;
    ensure!(n > 0, "No published revisions here");
    Ok((n, open(&root.join(format!("r{n}/project.vcloth")))?))
}

#[cfg(test)]
mod history_tests {
    use super::*;
    #[test]
    fn checkout_restores_only_the_requested_revisions_named_looks() -> Result<()> {
        use crate::outfit::library;
        let tmp = tempfile::tempdir()?;
        let history = tmp.path().join("history");
        let original = tmp.path().join("working");
        fs::create_dir(&original)?;
        let source = original.join("wardrobe.vcloth");
        let project = Project::default();
        save(&source, &project)?;
        let looks = library::directory(&source)?;
        fs::write(looks.join("Uniform.voutfit"), b"first")?;
        fs::write(looks.join("Old.voutfit"), b"retired")?;
        publish_revision(&history, &project, 0, &source)?;
        fs::remove_file(looks.join("Old.voutfit"))?;
        fs::write(looks.join("Uniform.voutfit"), b"second")?;
        fs::write(looks.join("New.voutfit"), b"added")?;
        publish_revision(&history, &project, 1, &source)?;
        fs::rename(original, tmp.path().join("offline"))?;

        for (revision, exclusive, contents) in [(1, "Old", "first"), (2, "New", "second")] {
            let dest = tmp.path().join(format!("checkout-{revision}"));
            let (number, copy) = checkout(&history, Some(revision), &dest)?;
            assert_eq!(number, revision);
            assert_eq!(library::names(&copy)?, [exclusive, "Uniform"]);
            let uniform = library::path(&copy, "Uniform")?;
            assert_eq!(fs::read_to_string(&uniform)?, contents);
            fs::write(uniform, b"local edit")?;
            let published = history.join(format!("r{revision}/project.vcloth"));
            assert_eq!(
                fs::read_to_string(library::path(&published, "Uniform")?)?,
                contents
            );
        }
        Ok(())
    }

    #[test]
    fn checkout_uses_numbered_immutable_copies() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("history");
        let source = tmp.path().join("wardrobe.vcloth");
        let mut p = Project {
            addon: true,
            link_assets: true,
            ..Default::default()
        };
        publish_revision(&root, &p, 0, &source)?;
        p.female = true;
        publish_revision(&root, &p, 1, &source)?;
        assert_eq!(revisions(&root)?, vec![1, 2]);
        let dest = tmp.path().join("local");
        let (_, file) = checkout(&root, Some(1), &dest)?;
        let old = open(&file)?;
        assert!(!old.female && !old.link_assets);
        assert!(checkout(&root, None, &dest).is_err());
        assert!(checkout(&root, Some(3), &tmp.path().join("missing")).is_err());
        assert!(checkout(&root, None, &root.join("r3")).is_err());
        assert_eq!(revision(&root)?, 2);
        Ok(())
    }
    #[test]
    fn noncanonical_revision_names_are_ignored() -> Result<()> {
        let d = tempfile::tempdir()?;
        fs::create_dir(d.path().join("r01"))?;
        assert_eq!(revision(d.path())?, 0);
        assert_eq!(
            publish_revision(d.path(), &Project::default(), 0, Path::new(""))?,
            1
        );
        assert_eq!(pull(d.path())?.0, 1);
        Ok(())
    }
    #[test]
    fn conflict_and_portability() -> Result<()> {
        let d = tempfile::tempdir()?;
        let source = d.path().join("source");
        fs::create_dir(&source)?;
        let model = source.join("a.ydd");
        fs::write(&model, b"asset")?;
        let mut p = Project::default();
        for index in 0..2 {
            p.items.push(crate::pack::Item {
                model: model.to_string_lossy().into(),
                index,
                tags: vec!["uniform".into()],
                gender: "female".into(),
                ..Default::default()
            });
        }
        let path = d.path().join("pack.vcloth");
        save(&path, &p)?;
        fs::rename(source, d.path().join("moved"))?;
        let mut p = open(&path)?;
        assert_eq!(fs::read(&p.items[0].model)?, b"asset");
        assert_eq!(p.items[1].tags, ["uniform"]);
        let root = d.path().join("history");
        assert_eq!(publish_revision(&root, &p, 0, Path::new(""))?, 1);
        p.items.reverse();
        assert_eq!(publish_revision(&root, &p, 1, Path::new(""))?, 2);
        assert!(publish_revision(&root, &p, 1, Path::new("")).is_err());
        let moved = d.path().join("exchange");
        fs::rename(root, &moved)?;
        let (n, latest) = pull(&moved)?;
        assert_eq!(n, 2);
        assert_eq!(latest.items[0].index, 1);
        assert_eq!(open(&moved.join("r1/project.vcloth"))?.items[0].index, 0);
        assert_eq!(fs::read(&latest.items[0].model)?, b"asset");
        Ok(())
    }
}

/// Exact manifest bytes avoid timestamp granularity and same-size edit races.
/// Share the file buffer with queued autosaves without copying its contents.
pub type Stamp = Option<std::sync::Arc<Vec<u8>>>;
pub fn stamp(path: &Path) -> Result<Stamp> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(std::sync::Arc::new(bytes))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
/// Compare the entire saved snapshot without allocating a second manifest.
pub(crate) fn stamp_matches(path: &Path, expected: &Stamp) -> Result<bool> {
    let mut file = match fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(expected.is_none()),
        Err(e) => return Err(e.into()),
    };
    let Some(bytes) = expected else {
        return Ok(false);
    };
    if file.metadata()?.len() != bytes.len() as u64 {
        return Ok(false);
    }
    let mut buffer = vec![0u8; bytes.len().clamp(1, 256 * 1024)];
    for part in bytes.chunks(buffer.len()) {
        let target = &mut buffer[..part.len()];
        match file.read_exact(target) {
            Ok(()) if target == part => {}
            Ok(()) => return Ok(false),
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(false),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(file.read(&mut buffer[..1])? == 0)
}

#[test]
fn streamed_stamp_checks_every_byte_and_file_presence() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("saved.vcloth");
    assert!(stamp_matches(&file, &None)?);
    fs::write(&file, [])?;
    assert!(!stamp_matches(&file, &None)?);
    assert!(stamp_matches(&file, &stamp(&file)?)?);
    let mut bytes = vec![42; 524289];
    fs::write(&file, &bytes)?;
    let expected = stamp(&file)?;
    assert!(stamp_matches(&file, &expected)?);
    for offset in [0, 262143, 262144, 524288] {
        bytes[offset] ^= 1;
        fs::write(&file, &bytes)?;
        assert!(!stamp_matches(&file, &expected)?);
        bytes[offset] ^= 1;
    }
    fs::write(&file, &bytes[..524288])?;
    assert!(!stamp_matches(&file, &expected)?);
    fs::remove_file(&file)?;
    assert!(!stamp_matches(&file, &expected)?);
    Ok(())
}
fn project_lock(path: &Path) -> Result<fs::File> {
    let mut lock = path.as_os_str().to_owned();
    lock.push(".lock");
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(PathBuf::from(lock))?;
    file.try_lock()
        .context("Project is busy. Retry after the current save.")?;
    Ok(file)
}
fn check_stamp(path: &Path, p: &Project, expected: &Stamp, scratch: &store::Scratch) -> Result<()> {
    if !stamp_matches(path, expected)? {
        let mut conflict = path.as_os_str().to_owned();
        conflict.push(format!(".conflict-{}.vcloth", uuid::Uuid::new_v4()));
        let conflict = PathBuf::from(conflict);
        write_snapshot(&conflict, p, scratch)
            .context("Project changed externally; preserving local edits failed")?;
        anyhow::bail!(
            "Project changed externally. Local edits preserved at {}. Use Reload from disk or Save as.",
            conflict.display()
        );
    }
    Ok(())
}

// The project lock coordinates Studio instances, but a sync client can still
// replace the manifest while we copy and encode a large wardrobe.
fn publish_checked(
    path: &Path,
    p: &Project,
    expected: &Stamp,
    tmp: NamedTempFile,
    scratch: &store::Scratch,
) -> Result<Stamp> {
    publish_captured(tmp, |file| {
        check_stamp(path, p, expected, scratch)?;
        if expected.is_some() {
            backups::publish(path, file, || check_stamp(path, p, expected, scratch))?;
        } else {
            file.persist_noclobber(path)?;
        }
        Ok(())
    })
}

fn write_checked(
    path: &Path,
    p: &Project,
    expected: &Stamp,
    scratch: &store::Scratch,
) -> Result<(Stamp, ManagedPaths)> {
    let path = std::path::absolute(path)?;
    let mut snapshot = p.clone();
    let paths = stage_snapshot(&path, &mut snapshot, true, scratch)?;
    let tmp = manifest_temp(&path, &snapshot)?;
    let saved = publish_checked(&path, p, expected, tmp, scratch)?;
    Ok((saved, paths))
}

#[test]
fn external_edit_during_staging_preserves_both_manifests() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("wardrobe.vcloth");
    let mut local = Project::default();
    let expected = create_new(&path, &local)?;
    local.addon = !local.addon;
    let tmp = manifest_temp(&path, &local)?;
    fs::write(&path, b"external replacement")?;
    let error = publish_checked(&path, &local, &expected, tmp, &Default::default()).unwrap_err();
    assert!(error.to_string().contains("Local edits preserved"));
    assert_eq!(fs::read(&path)?, b"external replacement");
    assert!(!path.with_added_extension("bak").exists());
    let conflict = fs::read_dir(root.path())?
        .flatten()
        .map(|entry| entry.path())
        .find(|file| file.extension().is_some_and(|ext| ext == "vcloth") && file != &path)
        .context("Missing local conflict copy")?;
    assert_eq!(open(&conflict)?.addon, local.addon);
    Ok(())
}

#[cfg(test)]
pub fn save_checked(path: &Path, p: &Project, expected: &Stamp) -> Result<Stamp> {
    Ok(save_managed(path, p, expected)?.0)
}
#[cfg(test)]
pub fn save_managed(path: &Path, p: &Project, expected: &Stamp) -> Result<(Stamp, ManagedPaths)> {
    let _lock = project_lock(path)?;
    check_stamp(path, p, expected, &Default::default())?;
    write_checked(path, p, expected, &Default::default())
}

/// Prefer the original managed revision over a basename search. Never merge
/// different project paths just because one file with that name survived.
#[cfg(test)]
fn relink(path: &Path, source: &Path) -> Result<(Project, usize)> {
    relink_folders(path, &[source.to_owned()])
}

fn recovery_roots(sources: &[PathBuf]) -> Result<Vec<PathBuf>> {
    ensure!(
        (1..=64).contains(&sources.len()),
        "Choose 1 to 64 asset folders"
    );
    let mut roots = Vec::<PathBuf>::new();
    for source in sources {
        ensure!(
            !source.as_os_str().is_empty() && store::unlinked(source)?.is_some_and(|m| m.is_dir()),
            "Choose an asset folder without links"
        );
        let root = source.canonicalize()?;
        ensure!(
            !roots
                .iter()
                .any(|p| root.starts_with(p) || p.starts_with(&root)),
            "Choose separate folders without overlapping paths"
        );
        roots.push(root);
    }
    let sources = sources
        .iter()
        .map(std::path::absolute)
        .collect::<std::io::Result<Vec<_>>>()?;
    Ok(sources)
}

mod recovery_match;

fn visit_replacements(
    sources: &[PathBuf],
    mut visit: impl FnMut(&std::ffi::OsStr, walkdir::DirEntry) -> Result<()>,
) -> Result<()> {
    for (n, entry) in sources
        .iter()
        .flat_map(|root| walkdir::WalkDir::new(root).follow_links(false))
        .enumerate()
    {
        if n % 256 == 0 {
            crate::progress::checkpoint()?;
            crate::progress::report(format_args!("Searching for missing assets · {n} files"));
        }
        let entry = entry?;
        if entry.file_type().is_file() {
            let leaf = entry.file_name().to_ascii_lowercase();
            visit(&leaf, entry)?;
        }
    }
    Ok(())
}

fn search_missing(
    sources: &[PathBuf],
    missing: &mut std::collections::HashMap<std::ffi::OsString, Option<PathBuf>>,
) -> Result<()> {
    if missing.is_empty() { return Ok(()); }
    let mut ambiguous = std::collections::HashSet::new();
    visit_replacements(sources, |leaf, entry| {
        if let Some(candidate) = missing.get_mut(leaf) {
            store::check_link(entry.path(), &entry.metadata()?)?;
            if candidate.is_some() {
                ambiguous.insert(leaf.to_os_string());
            } else {
                *candidate = Some(entry.into_path());
            }
        }
        Ok(())
    })?;
    // Keep a stable, bounded sample for the recovery dialogue. Report all
    // unresolved names in one pass even on a pack with thousands of files.
    let mut absent = 0;
    let mut missing_sample = std::collections::BTreeSet::new();
    let mut ambiguous_sample = std::collections::BTreeSet::new();
    for (i, (leaf, candidate)) in missing.iter().enumerate() {
        if i % 256 == 0 {
            crate::progress::checkpoint()?;
        }
        let sample = if candidate.is_none() {
            absent += 1;
            &mut missing_sample
        } else if ambiguous.contains(leaf) {
            &mut ambiguous_sample
        } else {
            continue;
        };
        sample.insert(leaf);
        if sample.len() > 3 {
            sample.pop_last();
        }
    }
    if absent > 0 || !ambiguous.is_empty() {
        let sample = missing_sample.into_iter()
            .map(|name| format!("Missing · {}", name.to_string_lossy()))
            .chain(ambiguous_sample.into_iter()
                .map(|name| format!("Multiple matches · {}", name.to_string_lossy())))
            .collect::<Vec<_>>().join("\n");
        anyhow::bail!(
            "{} missing · {} ambiguous · {} matched\n{sample}\nSelect folders containing one copy of each missing asset.",
            absent, ambiguous.len(), missing.len() - absent - ambiguous.len()
        );
    }
    Ok(())
}

// A missing asset must not silently become an alias of a live asset in
// another folder. Compare file identities only where the leaf names collide.
fn check_relink_targets<'a>(
    paths: &ManagedPaths,
    existing: impl Iterator<Item = &'a str>,
) -> Result<()> {
    use std::collections::{HashMap, HashSet};
    #[derive(Default)]
    struct Group<'a, 'b> {
        replacements: Vec<(&'a str, &'a str)>,
        live: HashSet<&'b str>,
    }
    if paths.is_empty() {
        return Ok(());
    }
    let mut by_name = HashMap::<_, Group>::new();
    for (i, (source, target)) in paths.iter().enumerate() {
        if i % 256 == 0 {
            crate::progress::checkpoint()?;
        }
        let leaf = Path::new(target).file_name().context("Missing asset filename")?;
        by_name.entry(leaf.to_ascii_lowercase()).or_default().replacements.push((source, target));
    }
    for (i, name) in existing.enumerate() {
        if i % 256 == 0 {
            crate::progress::checkpoint()?;
        }
        let Some(leaf) = Path::new(name).file_name() else { continue };
        if let Some(group) = by_name.get_mut(&leaf.to_ascii_lowercase()) {
            group.live.insert(name);
        }
    }
    // Keep handles open while comparing identities, including on Windows.
    // Batch repeated basenames to bound handle use on large linked trees.
    for group in by_name.into_values().filter(|g| !g.live.is_empty()) {
        for batch in group.replacements.chunks(128) {
            crate::progress::checkpoint()?;
            let mut targets = HashMap::with_capacity(batch.len());
            for &(source, target) in batch {
                targets.entry(same_file::Handle::from_path(target)?).or_insert(source);
            }
            for &name in &group.live {
                crate::progress::checkpoint()?;
                if let Some(source) = targets.get(&same_file::Handle::from_path(name)?) {
                    anyhow::bail!("Already in use · {name}\nChoose a separate replacement for {source}.");
                }
            }
        }
    }
    Ok(())
}

#[test]
fn relink_checks_duplicate_leaf_identities_across_batches() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut paths = ManagedPaths::new();
    for i in 0..130 {
        let dir = temp.path().join(i.to_string());
        fs::create_dir(&dir)?;
        let file = dir.join("hat.ydd");
        fs::write(&file, "same bytes")?;
        paths.insert(format!("lost/{i}/hat.ydd"), file.display().to_string());
    }
    let live = temp.path().join("hat.ydd");
    fs::write(&live, "same bytes")?;
    let name = live.to_str().unwrap();
    check_relink_targets(&paths, [name, name].into_iter())?;
    fs::remove_file(&live)?;
    fs::hard_link(paths.values().last().unwrap(), &live)?;
    let error = check_relink_targets(&paths, [name].into_iter()).unwrap_err();
    assert!(error.to_string().contains("Already in use"));
    Ok(())
}

// Loose files have no revision information. If a search reaches a managed
// file (for example via a numbered subfolder), honor its revision as well.
fn replacement_path(original: &Path, found: &Path) -> Result<String> {
    fn revision(file: &Path) -> Option<u64> {
        let parent = file.parent()?;
        if parent.parent()?.extension()?.eq_ignore_ascii_case("assets") {
            parent.file_name()?.to_str()?.parse().ok()
        } else {
            None
        }
    }
    if let (Some(expected), Some(actual)) = (revision(original), revision(found)) {
        ensure!(
            expected == actual,
            "Missing revision {}. Choose the original .assets folder.",
            original.display()
        );
    }
    Ok(found.to_str().context("Non-UTF-8 asset path")?.to_owned())
}

// Duplicate basenames are only safe to recover as one complete linked tree.
// Never flatten a missing branch or substitute a different managed revision.
fn linked_tree<'a>(
    roots: &[PathBuf],
    names: impl Iterator<Item = &'a str> + Clone,
) -> Result<ManagedPaths> {
    let [root] = roots else {
        anyhow::bail!(
            "Duplicate filenames. Select the single folder containing the moved subfolders."
        );
    };
    let mut common = names
        .clone()
        .next()
        .and_then(|n| Path::new(n).parent())
        .context("Missing original folder")?;
    for name in names.clone() {
        let path = Path::new(name);
        ensure!(
            !path.ancestors().skip(1).any(|p| revision_folder(p)
                || p.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("assets"))),
            "Ambiguous revision. Choose the original .assets folder."
        );
        while !path.starts_with(common) {
            common = common
                .parent()
                .context("Missing files have no common folder")?;
        }
    }
    let mut paths = ManagedPaths::new();
    let mut targets = std::collections::HashSet::new();
    for (index, name) in names.enumerate() {
        if index % 256 == 0 {
            crate::progress::checkpoint()?;
        }
        if paths.contains_key(name) {
            continue;
        }
        let relative = Path::new(name).strip_prefix(common)?;
        let found = resolve_managed(root, relative).with_context(|| {
            format!("Choose the moved folder containing {}", relative.display())
        })?;
        ensure!(
            targets.insert(found.to_lowercase()),
            "Two source files map to {}",
            found
        );
        paths.insert(name.to_owned(), found);
    }
    Ok(paths)
}

// Work on the live paths, including edits and assets added since the last save.
// Collect a complete replacement plan before mutating any project or undo state.
pub(crate) fn locate_open_assets(
    project: &mut Project,
    sources: &[PathBuf],
) -> Result<ManagedPaths> {
    locate_checked_assets(project, sources, &Default::default())
}

pub(crate) fn locate_checked_assets(
    project: &mut Project,
    sources: &[PathBuf],
    known: &std::collections::HashMap<String, [u8; 32]>,
) -> Result<ManagedPaths> {
    use std::collections::{HashMap, HashSet};
    let roots = recovery_roots(sources)?;
    let mut checked = HashSet::new();
    let mut missing = HashMap::new();
    let mut origins = HashMap::new();
    let mut paths = ManagedPaths::new();
    let linked = project.link_assets;
    let mut duplicates = Vec::new();
    for (i, name) in project.asset_paths_mut().enumerate() {
        if i % 256 == 0 {
            crate::progress::checkpoint()?;
            crate::progress::report(format_args!("Checking asset {}", i + 1));
        }
        if !checked.insert(name.as_str()) {
            continue;
        }
        let file = Path::new(name);
        if let Some(metadata) = store::unlinked(file)? {
            ensure!(
                metadata.is_file(),
                "Expected an asset file at {}",
                file.display()
            );
            continue;
        }
        if let Some(tree) = file.ancestors().skip(1).find(|dir| {
            dir.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("assets"))
        }) {
            let folder = tree.file_name().context("Missing asset folder")?;
            let mut matched = false;
            for root in &roots {
                let candidate = if root.file_name() == Some(folder) {
                    root.clone()
                } else {
                    root.join(folder)
                };
                if store::unlinked(&candidate)?.is_some_and(|m| m.is_dir()) {
                    ensure!(
                        roots.len() == 1,
                        "Select the moved .assets tree by itself to preserve exact revisions"
                    );
                    let relative = file.strip_prefix(tree)?;
                    let found = resolve_managed(&candidate, relative)
                        .with_context(|| format!("Missing revision {}", relative.display()))?;
                    recovery_match::verify(known, name, &found)?;
                    paths.insert(name.clone(), found);
                    matched = true;
                    break;
                }
            }
            if matched {
                continue;
            }
        }
        let leaf = file
            .file_name()
            .context("Missing asset filename")?
            .to_ascii_lowercase();
        if let Some(previous) = origins.insert(leaf.clone(), name.as_str()) {
            ensure!(
                linked,
                "Ambiguous revision for {}. Choose the original .assets folder.",
                leaf.to_string_lossy()
            );
            duplicates.push(previous);
        }
        missing.insert(leaf, None);
    }
    if !duplicates.is_empty() {
        let names = origins.values().copied().chain(duplicates.iter().copied());
        let recovered = recovery_match::linked(&roots, names, known)?;
        paths.extend(recovered);
    } else if !missing.is_empty() {
        // Look for matching bytes before accepting an asset by name alone.
        let verified = recovery_match::find(&roots, origins.values().copied(), known)?;
        missing.retain(|leaf, _| !verified.contains_key(origins[leaf]));
        paths.extend(verified);
        search_missing(&roots, &mut missing)?;
        for (leaf, candidate) in missing {
            let source = origins[&leaf];
            let found = candidate.with_context(|| format!("No replacement for {source}"))?;
            paths.insert(
                source.to_owned(),
                replacement_path(Path::new(source), &found)?,
            );
        }
    }
    if checked.len() > paths.len() {
        check_relink_targets(&paths, checked.into_iter().filter(|name| !paths.contains_key(*name)))?;
    }
    crate::progress::checkpoint()?;
    Ok(paths)
}

pub fn relink_folders(path: &Path, sources: &[PathBuf]) -> Result<(Project, usize)> {
    relink_manifest(path, sources, read_manifest(path)?)
}

pub(crate) fn relink_captured(
    path: &Path,
    sources: &[PathBuf],
    stamp: &Stamp,
) -> Result<(Project, usize)> {
    let bytes = stamp.as_ref().context("Missing project manifest")?;
    relink_manifest(path, sources, index::parse(path, bytes)?)
}

fn relink_manifest(
    path: &Path,
    sources: &[PathBuf],
    mut project: Project,
) -> Result<(Project, usize)> {
    use std::{collections::HashMap, ffi::OsString};
    let sources = recovery_roots(sources)?;
    let absolute = std::path::absolute(path)?;
    let base = absolute.parent().context("Missing project directory")?;
    crate::progress::checkpoint()?;

    // A linked model can precede managed textures. Discover each managed
    // tree once, independently of manifest order.
    let mut mirrors = HashMap::<OsString, Option<&Path>>::new();
    for (n, name) in project.asset_paths_mut().enumerate() {
        if n % 256 == 0 {
            crate::progress::checkpoint()?;
        }
        let Some(Component::Normal(root)) = Path::new(name).components().next() else {
            continue;
        };
        if !Path::new(root)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("assets"))
            || mirrors.contains_key(root)
        {
            continue;
        }
        let mut mirror = None;
        for source in &sources {
            let parent = if source.file_name() == Some(root) {
                source.parent().context("Missing asset parent")?
            } else {
                source.as_path()
            };
            if parent.canonicalize()? != base.canonicalize()?
                && store::unlinked(&parent.join(root))?.is_some_and(|m| m.is_dir())
            {
                ensure!(
                    sources.len() == 1,
                    "Select the moved .assets tree by itself to preserve exact revisions"
                );
                mirror = Some(parent);
                break;
            }
        }
        mirrors.insert(root.to_owned(), mirror);
    }
    if mirrors.len() == 1
        && let Some((root, Some(parent))) = mirrors.iter().next()
        && store::unlinked(&base.join(root))?.is_none()
    {
        let mut count = 0;
        let all = project.asset_paths_mut().all(|name| {
            count += 1;
            Path::new(name).starts_with(root)
        });
        if all {
            // Reuse the same parallel directory checks as a normal open.
            return Ok((resolve_project(project, parent)?, count));
        }
    }
    project.validate_metadata()?;
    let mut count = 0;
    let mut missing = HashMap::<OsString, Option<PathBuf>>::new();
    for (n, name) in project.asset_paths_mut().enumerate() {
        if n % 256 == 0 {
            crate::progress::checkpoint()?;
            crate::progress::report(format_args!("Checking asset {}", n + 1));
        }
        let relative = Path::new(name);
        ensure!(
            !relative.as_os_str().is_empty()
                && relative.components().all(managed_component),
            "Invalid project path"
        );
        let mut file = base.to_owned();
        let mut found = true;
        for part in relative.components() {
            file.push(part);
            if store::unlinked(&file)?.is_none() {
                found = false;
                break;
            }
        }
        if found {
            ensure!(file.is_file(), "Expected an asset file");
            *name = file
                .into_os_string()
                .into_string()
                .map_err(|_| anyhow::anyhow!("Non-UTF-8 asset path"))?;
        } else if let Some(Component::Normal(root)) = relative.components().next()
            && let Some(Some(parent)) = mirrors.get(root)
        {
            *name = resolve_managed(parent, relative)
                .with_context(|| format!("Missing revision {}", relative.display()))?;
            count += 1;
        } else {
            missing
                .entry(
                    relative
                        .file_name()
                        .context("Missing filename")?
                        .to_ascii_lowercase(),
                )
                .or_default();
        }
    }
    if missing.is_empty() {
        return Ok((project, count));
    }
    // Existing paths are now absolute. Compare only names that need a replacement.
    let mut origins = HashMap::new();
    let linked = project.link_assets;
    let mut duplicate = false;
    for (i, name) in project.asset_paths_mut().enumerate() {
        if i % 256 == 0 {
            crate::progress::checkpoint()?;
        }
        let file = Path::new(name);
        let leaf = file
            .file_name()
            .context("Missing asset filename")?
            .to_ascii_lowercase();
        if missing.contains_key(&leaf) {
            let origin = origins
                .entry(leaf.to_owned())
                .or_insert_with(|| file.to_owned());
            if *origin != file {
                ensure!(
                    linked,
                    "Ambiguous revision for {}. Choose the original .assets folder.",
                    leaf.to_string_lossy()
                );
                duplicate = true;
            }
        }
    }
    if duplicate {
        let names: Vec<_> = project
            .asset_paths_mut()
            .filter(|name| !Path::new(name).is_absolute())
            .map(|name| name.as_str())
            .collect();
        let paths = linked_tree(&sources, names.iter().copied())?;
        count += names.len();
        check_relink_targets(&paths, project.asset_paths_mut()
            .map(|name| name.as_str()).filter(|name| Path::new(name).is_absolute()))?;
        project.rebind(&paths);
        return Ok((project, count));
    }
    search_missing(&sources, &mut missing)?;
    for (i, name) in project.asset_paths_mut().enumerate() {
        if i % 256 == 0 {
            crate::progress::checkpoint()?;
        }
        let relative = Path::new(name);
        if !relative.is_absolute() {
            let replacement = missing
                .get(
                    &relative
                        .file_name()
                        .context("Missing asset filename")?
                        .to_ascii_lowercase(),
                )
                .and_then(Option::as_ref)
                .with_context(|| format!("No replacement for {}", relative.display()))?;
            *name = replacement_path(relative, replacement)?;
            count += 1;
        }
    }
    Ok((project, count))
}

#[cfg(test)]
mod recovery_tests {
    use super::*;

    #[test]
    fn linked_model_before_managed_texture_keeps_the_saved_revision() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let base = temp.path().join("project");
        let moved = temp.path().join("moved");
        fs::create_dir_all(base.join("linked"))?;
        fs::create_dir(&moved)?;
        let file = base.join("pack.vcloth");
        let model = base.join("linked/top.ydd");
        let texture = temp.path().join("top.ytd");
        fs::write(&model, b"linked")?;
        let project = Project {
            link_assets: true,
            items: vec![crate::pack::Item {
                model: model.display().to_string(),
                textures: vec![texture.display().to_string()],
                ..Default::default()
            }],
            ..Default::default()
        };
        for revision in ["old", "new"] {
            fs::write(&texture, revision)?;
            save(&file, &project)?;
        }
        let mut live = open(&file)?;
        let original = fs::read(&file)?;
        let tree = moved.join("pack.vcloth.assets");
        fs::rename(base.join("pack.vcloth.assets"), &tree)?;
        for root in [&moved, &tree] {
            let (recovered, count) = relink(&file, root)?;
            assert_eq!(count, 1);
            assert_eq!(Path::new(&recovered.items[0].model), model);
            assert_eq!(fs::read(&recovered.items[0].textures[0])?, b"new");
        }
        fs::remove_file(tree.join("1/top.ytd"))?;
        assert_eq!(fs::read(tree.join("0/top.ytd"))?, b"old");
        for root in [&moved, &tree, &tree.join("0")] {
            let error = relink(&file, root)
                .err()
                .context("Substituted revision 0")?;
            assert!(error.to_string().contains("Missing revision"), "{error:#}");
            assert!(locate_open_assets(&mut live, std::slice::from_ref(root)).is_err());
        }
        assert_eq!(fs::read(&file)?, original);
        Ok(())
    }

    #[test]
    fn linked_tree_recovery_preserves_subfolders_and_repeated_references() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let old = temp.path().join("old");
        let new = temp.path().join("moved");
        let mut project = Project {
            link_assets: true,
            ..Default::default()
        };
        for label in ["a", "b"] {
            fs::create_dir_all(old.join(label))?;
            let model = old.join(label).join("top.ydd");
            fs::write(&model, label)?;
            project.items.push(crate::pack::Item {
                model: model.display().to_string(),
                ..Default::default()
            });
        }
        project.items.push(project.items[0].clone());
        fs::rename(&old, &new)?;
        let sources = std::slice::from_ref(&new);
        let plan = locate_open_assets(&mut project, sources)?;
        assert_eq!(plan.len(), 2);
        for (item, label) in project.items.iter().zip(["a", "b", "a"]) {
            assert_eq!(fs::read_to_string(&plan[&item.model])?, label);
        }
        project.link_assets = false;
        assert!(locate_open_assets(&mut project, sources).is_err());
        project.link_assets = true;
        fs::remove_file(new.join("b/top.ydd"))?;
        assert!(locate_open_assets(&mut project, sources).is_err());
        Ok(())
    }
    #[test]
    fn relink_does_not_reuse_another_live_asset_or_its_hard_link() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let live = root.join("live");
        let moved = root.join("moved");
        fs::create_dir(&live)?;
        fs::create_dir(&moved)?;
        let retained = live.join("hat.ydd");
        let replacement = moved.join("hat.ydd");
        fs::write(&retained, "retained")?;
        let file = root.join("pack.vcloth");
        let mut project = Project { link_assets: true, ..Default::default() };
        for path in ["live/hat.ydd", "lost/hat.ydd", "lost/hat.ydd"] {
            project.items.push(crate::pack::Item { model: path.into(), ..Default::default() });
        }
        let original = serde_json::to_vec(&project)?;
        fs::write(&file, &original)?;
        for item in &mut project.items {
            item.model = root.join(&item.model).display().to_string();
        }
        let draft = serde_json::to_vec(&project)?;
        let emergency = Some(std::sync::Arc::new(draft.clone()));
        fs::hard_link(&retained, &replacement)?;
        for folder in [&live, &moved] {
            let error = locate_open_assets(&mut project, std::slice::from_ref(folder)).unwrap_err();
            assert!(error.to_string().contains("Already in use"), "{error:#}");
            assert!(relink(&file, folder).is_err());
            assert!(crate::session::recover_local(&emergency, std::slice::from_ref(folder)).is_err());
            assert_eq!(serde_json::to_vec(&project)?, draft);
        }
        fs::remove_file(&replacement)?;
        fs::write(&replacement, "restored")?;
        let plan = locate_open_assets(&mut project, std::slice::from_ref(&moved))?;
        assert_eq!(plan.len(), 1);
        project.rebind(&plan);
        let (fixed, count) = relink(&file, &moved)?;
        assert_eq!(count, 2);
        let (local, repaired) = crate::session::recover_local(&emergency, &[moved])?;
        assert_eq!(repaired, 1);
        for current in [project, fixed, local] {
            assert_eq!(fs::read(&current.items[0].model)?, b"retained");
            assert_eq!(fs::read(&current.items[1].model)?, b"restored");
            assert_eq!(current.items[1].model, current.items[2].model);
        }
        assert_eq!(fs::read(file)?, original);
        Ok(())
    }

    #[test]
    fn relink_reports_missing_and_ambiguous_names_together() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let moved = root.join("moved");
        fs::create_dir_all(moved.join("duplicate"))?;
        fs::write(moved.join("hat.ydd"), "one")?;
        fs::write(moved.join("duplicate/HAT.YDD"), "two")?;
        fs::write(moved.join("hat.ytd"), "texture")?;
        let mut project = Project::default();
        project.items.push(crate::pack::Item {
            model: root.join("hat.ydd").display().to_string(),
            textures: ["hat.ytd", "a.ytd", "b.ytd", "c.ytd", "d.ytd", "d.ytd"].map(|n| root.join(n).display().to_string()).to_vec(),
            ..Default::default()
        });
        let original = serde_json::to_vec(&project)?;
        let error = locate_open_assets(&mut project, &[moved]).unwrap_err().to_string();
        assert!(error.starts_with("4 missing · 1 ambiguous · 1 matched"), "{error}");
        assert!(error.contains("Multiple matches · hat.ydd"));
        assert!(error.contains("Missing · a.ytd"));
        assert!(!error.contains("d.ytd"));
        assert_eq!(serde_json::to_vec(&project)?, original);
        Ok(())
    }

    #[test]
    fn live_asset_search_is_atomic_and_keeps_existing_files() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let a = root.join("a");
        let b = root.join("b");
        fs::create_dir(&a)?;
        fs::create_dir(&b)?;
        let local = root.join("keep.ydd");
        fs::write(&local, "local")?;
        fs::write(a.join("keep.ydd"), "other")?;
        fs::write(a.join("COAT.YTD"), "tex")?;
        let lost = root.join("coat.ytd").display().to_string();
        let mut project = Project::default();
        project.items.push(crate::pack::Item {
            model: local.display().to_string(),
            textures: vec![lost.clone(), lost.clone()],
            physics: Some(root.join("coat.yld").display().to_string()),
            ..Default::default()
        });
        let original = serde_json::to_vec(&project)?;
        let sources = [a, b];
        assert!(locate_open_assets(&mut project, &sources).is_err());
        fs::write(sources[1].join("coat.yld"), "cloth")?;
        fs::write(sources[1].join("coat.ytd"), "conflict")?;
        assert!(locate_open_assets(&mut project, &sources).is_err());
        assert_eq!(serde_json::to_vec(&project)?, original);
        fs::remove_file(sources[1].join("coat.ytd"))?;
        let plan = locate_open_assets(&mut project, &sources)?;
        assert_eq!(plan.len(), 2);
        project.rebind(&plan);
        assert_eq!(fs::read(&project.items[0].model)?, b"local");
        for path in &project.items[0].textures {
            assert_eq!(fs::read(path)?, b"tex");
        }
        assert_eq!(
            fs::read(project.items[0].physics.as_ref().unwrap())?,
            b"cloth"
        );
        assert!(locate_open_assets(&mut project, &sources)?.is_empty());
        Ok(())
    }

    #[test]
    fn repair_draft_uses_the_reviewed_revision_and_identifies_missing_folders() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let file = root.join("pack.vcloth");
        let draft = draft_path(&file);
        let moved = root.join("new/pack.vcloth.assets");
        fs::create_dir_all(&moved)?;
        let saved = serde_json::to_vec(&Project::default())?;
        fs::write(&file, &saved)?;
        let mut edits = Project::default();
        for i in 0..16 {
            edits.items.push(crate::pack::Item {
                model: format!("pack.vcloth.assets/{i}.ydd"),
                ..Default::default()
            });
            fs::write(moved.join(format!("{i}.ydd")), i.to_string())?;
            if i == 0 || i == 15 {
                fs::write(&draft, serde_json::to_vec(&edits)?)?;
                let observed = stamp(&draft)?;
                assert!(
                    open_captured(&draft, &observed)
                        .err()
                        .unwrap()
                        .is::<MissingAsset>()
                );
                fs::write(&draft, &saved)?;
                let (fixed, count) =
                    relink_captured(&draft, std::slice::from_ref(&moved), &observed)?;
                assert_eq!(count, i + 1);
                assert_eq!(fs::read_to_string(&fixed.items[i].model)?, i.to_string());
                assert!(!stamp_matches(&draft, &observed)?);
                assert_eq!(fs::read(&file)?, saved);
                assert_eq!(fs::read(&draft)?, saved);
            }
        }
        Ok(())
    }

    #[test]
    fn moved_revisions_stay_distinct_and_local_files_win() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let file = root.join("pack.vcloth");
        let backup = root.join("backup");
        let assets = backup.join("pack.vcloth.assets");
        let mut project = Project::default();
        for rev in ["0", "1"] {
            project.items.push(crate::pack::Item {
                model: format!("pack.vcloth.assets/{rev}/hat.ydd"),
                ..Default::default()
            });
            fs::create_dir_all(assets.join(rev))?;
            fs::write(assets.join(rev).join("hat.ydd"), rev)?;
        }
        let original = serde_json::to_vec(&project)?;
        fs::write(&file, &original)?;
        for folder in [&backup, &assets] {
            let (fixed, count) = relink(&file, folder)?;
            assert_eq!(count, 2);
            assert_eq!(fs::read(&fixed.items[0].model)?, b"0");
            assert_eq!(fs::read(&fixed.items[1].model)?, b"1");
        }
        fs::remove_file(assets.join("1/hat.ydd"))?;
        assert!(relink(&file, &assets).is_err());
        assert!(relink(&file, &assets.join("0")).is_err());
        fs::create_dir_all(root.join("pack.vcloth.assets/1"))?;
        fs::write(root.join("pack.vcloth.assets/1/hat.ydd"), b"local")?;
        let (fixed, count) = relink(&file, &backup)?;
        assert_eq!(count, 1);
        assert_eq!(fs::read(&fixed.items[1].model)?, b"local");
        assert_eq!(fs::read(&file)?, original);
        Ok(())
    }

    #[test]
    #[ignore = "Set VCLOTH_RECOVERY_PROJECT to a 50000 x 28 managed project"]
    fn recover_large_moved_tree() -> Result<()> {
        let original = PathBuf::from(std::env::var("VCLOTH_RECOVERY_PROJECT")?);
        let dir = tempfile::tempdir()?;
        let manifest = dir.path().join("pack.vcloth");
        fs::copy(&original, &manifest)?;
        let folder = original.parent().unwrap().join("pack.vcloth.assets");
        let start = std::time::Instant::now();
        let (mut fixed, count) = relink(&manifest, &folder)?;
        eprintln!("Resolved {count} paths in {:?}", start.elapsed());
        assert_eq!(count, 1_450_000);
        assert_eq!(fixed.items.len(), 50_000);
        assert!(fixed.items.iter().all(|row| row.textures.len() == 28));
        let mut expected = read_manifest(&original)?;
        for (a, b) in fixed.asset_paths_mut().zip(expected.asset_paths_mut()) {
            assert_eq!(Path::new(a), original.parent().unwrap().join(b));
        }
        Ok(())
    }
}

pub(crate) mod compare;

#[cfg(test)]
mod guarded_tests {
    use super::*;
    #[test]
    fn parallel_desktop_save_rebinds_only_new_assets_and_preserves_failed_revisions() -> Result<()>
    {
        let root = tempfile::tempdir()?;
        let path = root.path().join("large.vcloth");
        let mut p = Project::default();
        let original = save_checked(&path, &p, &None)?;
        for i in 0..512 {
            let folder = root.path().join(i.to_string());
            fs::create_dir(&folder)?;
            let model = folder.join("jbib_000_u.ydd");
            fs::write(&model, i.to_string())?;
            p.items.push(crate::pack::Item {
                model: model.to_str().unwrap().into(),
                ..Default::default()
            });
        }
        let (saved, paths) = save_managed(&path, &p, &original)?;
        assert_eq!(paths.len(), 512);
        p.rebind(&paths);
        for (i, item) in p.items.iter().enumerate() {
            assert_eq!(fs::read_to_string(&item.model)?, i.to_string());
        }
        let (again, unchanged) = save_managed(&path, &p, &saved)?;
        assert_eq!(again, saved);
        assert!(unchanged.is_empty());
        let tex = root.path().join("shared.ytd");
        fs::write(&tex, "shared")?;
        for item in &mut p.items {
            item.textures.push(tex.to_str().unwrap().to_owned());
        }
        draft(&path, &p)?;
        assert_eq!(open(&draft_path(&path))?.items.len(), 512);
        let (next, changes) = save_managed(&path, &p, &again)?;
        assert_eq!(changes.len(), 1);
        p.rebind(&changes);
        fs::remove_file(tex)?;
        p.items[255].model = "missing-file.ydd".into();
        assert!(save_managed(&path, &p, &next).is_err());
        assert_eq!(stamp(&path)?, next);
        assert_eq!(open(&path)?.items.len(), 512);
        Ok(())
    }

    #[test]
    fn shared_variations_round_trip_at_scale() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let model = temp.path().join("jbib_000_u.ydd");
        let texture = temp.path().join("shared.ytd");
        fs::write(&model, b"model")?;
        fs::write(&texture, b"dictionary")?;
        let path = temp.path().join("shared.vcloth");
        let row = crate::pack::Item {
            model: model.to_str().unwrap().into(),
            textures: vec![texture.to_str().unwrap().into(); 28],
            ..Default::default()
        };
        let mut p = Project {
            items: vec![row; 100_000],
            ..Default::default()
        };
        let (saved, paths) = save_managed(&path, &p, &None)?;
        assert_eq!(paths.len(), 2);
        p.rebind(&paths);
        fs::remove_file(model)?;
        fs::remove_file(texture)?;
        let last = p.items.last().unwrap().clone();
        drop(p);
        drop(saved);
        let reopened = open(&path)?;
        assert_eq!(reopened.items.len(), 100_000);
        assert!(reopened.items.iter().all(|item| item == &last));
        assert_eq!(fs::read(&last.textures[27])?, b"dictionary");
        assert_eq!(fs::read(&last.model)?, b"model");
        Ok(())
    }

    #[test]
    fn managed_references_survive_source_deletion_in_open_history() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("managed.vcloth");
        let model = root.path().join("jbib_001_u.ydd");
        fs::write(&model, b"garment")?;
        let mut p = Project {
            items: vec![crate::pack::Item {
                model: model.to_str().unwrap().into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut history = p.clone();
        let (stamp, paths) = save_managed(&path, &p, &None)?;
        p.rebind(&paths);
        history.rebind(&paths);
        fs::remove_file(model)?;
        assert_eq!(fs::read(&p.items[0].model)?, b"garment");
        assert_eq!(p.items[0].model, open(&path)?.items[0].model);
        assert_eq!(save_checked(&path, &history, &stamp)?, stamp);
        Ok(())
    }
    #[test]
    fn project_details_survive_history_drafts_and_paging() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("work.vcloth");
        let mut project: Project = serde_json::from_str(r#"{"items":[]}"#)?;
        assert!(serde_json::to_value(&project)?.get("details").is_none());
        let undo = history::Snapshot::capture(&project, None);
        project.details = Details {
            title: "冬".repeat(128),
            author: "Éloïse".into(),
            version: "1.1".into(),
            notes: "Outerwear\n\tCheck collar".into(),
        };
        let details = project.details.clone();
        let redo = undo.exchange(&mut project);
        assert!(project.details.is_empty());
        redo.exchange(&mut project);
        assert_eq!(project.details, details);
        save(&path, &project)?;
        assert_eq!(open_page(&path, 0, 10)?.0.details, details);
        project.details.notes.push('!');
        draft(&path, &project)?;
        assert_eq!(open(&draft_path(&path))?.details, project.details);
        let (count, diff) = compare::page(&open(&path)?, &project, 0, 5)?;
        assert_eq!(count, 1);
        assert_eq!(diff[0]["path"], "/details/notes");
        project.details.title.push('x');
        assert!(save(&path, &project).is_err());
        assert_eq!(open(&path)?.details, details);
        Ok(())
    }

    #[test]
    fn invalid_details_fail_before_open_or_save() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("bad.vcloth");
        for (key, value) in [
            ("author", "a".repeat(129)),
            ("version", "a".repeat(65)),
            ("notes", "a".repeat(4097)),
            ("title", "a\nb".into()),
            ("notes", "a\0b".into()),
        ] {
            let bad = serde_json::json!({"details":{(key):value}});
            fs::write(&path, serde_json::to_vec(&bad)?)?;
            assert!(open(&path).is_err());
            assert!(open_page(&path, 0, 1).is_err());
            let p: Project = serde_json::from_value(bad)?;
            assert!(draft(&path, &p).is_err());
        }
        Ok(())
    }

    #[test]
    fn folder_finds_missing_manifest_without_shadowing_a_live_project() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let folder = dir.path();
        let path = folder.join("lost.vcloth");
        let draft = draft_path(&path);
        let backup = folder.join("lost.vcloth.bak");
        fs::write(&draft, b"{}")?;
        assert_eq!(in_folder(folder)?.as_ref(), Some(&path));
        fs::write(&backup, b"{}")?;
        assert_eq!(in_folder(folder)?.as_ref(), Some(&path));
        fs::remove_file(draft)?;
        assert_eq!(in_folder(folder)?.as_ref(), Some(&path));
        fs::remove_file(backup)?;
        let archive = folder.join("lost.vcloth.history");
        fs::create_dir(&archive)?;
        assert!(in_folder(folder)?.is_none());
        fs::write(archive.join("vcloth-save-00000000000000000001.bak"), b"{}")?;
        assert_eq!(in_folder(folder)?.as_ref(), Some(&path));
        fs::write(folder.join("other.vcloth.bak"), b"{}")?;
        assert!(in_folder(folder).is_err());
        let live = folder.join("live.vcloth");
        fs::write(&live, b"{}")?;
        assert_eq!(in_folder(folder)?, Some(live));
        Ok(())
    }

    #[test]
    fn saved_viewpoint_and_folder_resolution() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let folder = dir.path();
        assert!(in_folder(folder)?.is_none());
        let path = folder.join("city.vcloth");
        let mut p = Project {
            camera: Some(SavedCamera {
                garment_focus: true,
                angles_zoom: [0.5, -0.2, 1.4],
                pan: [0.2, -0.3],
            }),
            ..Default::default()
        };
        save(&path, &p)?;
        assert_eq!(in_folder(folder)?.as_ref(), Some(&path));
        assert_eq!(open(&path)?.camera, p.camera);
        assert_eq!(open(&path)?.detail_views, [None; 2]);
        let undo = history::Snapshot::capture(&p, None);
        p.detail_views[1] = p.camera;
        let redo = undo.exchange(&mut p);
        assert_eq!(p.detail_views, [None; 2]);
        redo.exchange(&mut p);
        assert_eq!(p.detail_views[1], p.camera);
        save(&path, &p)?;
        assert_eq!(open(&path)?.detail_views, p.detail_views);
        p.detail_views[1].as_mut().unwrap().pan[0] = 5.;
        assert!(save(&path, &p).is_err());
        p.detail_views[1] = p.camera;
        save(&folder.join("snapshot.VCLOTH"), &p)?;
        assert!(in_folder(folder).is_err());
        p.camera.as_mut().unwrap().pan[0] = 5.;
        assert!(save(&path, &p).is_err());
        assert_eq!(open(&path)?.camera.unwrap().pan[0], 0.2);
        Ok(())
    }
    #[test]
    fn conflict_preserves_both_and_does_not_replace_draft() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("project.vcloth");
        let base = Project::default();
        let mut session = autosave::Session::default();
        let (expected, _) = session.save(&path, &base, &None)?;
        session.queue(&path, &base, &expected, 1, None).run()?;
        let prior_draft = fs::read(draft_path(&path))?;
        let external = Project {
            female: true,
            ..Default::default()
        };
        let (current, _) = autosave::Session::default().save(&path, &external, &expected)?;
        let local = Project {
            addon: true,
            ..Default::default()
        };
        let conflicts = || -> Result<Vec<_>> {
            Ok(fs::read_dir(dir.path())?
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.is_file() && p.to_string_lossy().contains(".conflict-"))
                .collect())
        };
        let error = session
            .queue(&path, &local, &expected, 2, None)
            .run()
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("Save to preserve a conflict copy")
        );
        assert!(conflicts()?.is_empty());
        assert_eq!(stamp(&path)?, current);
        assert_eq!(fs::read(draft_path(&path))?, prior_draft);

        let error = session.save(&path, &local, &expected).unwrap_err();
        assert!(error.to_string().contains("Local edits preserved"));
        assert_eq!(stamp(&path)?, current);
        assert_eq!(fs::read(draft_path(&path))?, prior_draft);
        let copies = conflicts()?;
        assert_eq!(copies.len(), 1);
        assert!(open(&copies[0])?.addon);
        let (updated, _) = session.save(&path, &local, &current)?;
        assert_ne!(updated, current);
        assert!(open(&path)?.addon);
        assert!(!draft_path(&path).exists());
        Ok(())
    }
    #[test]
    fn relink_refuses_ambiguous_assets_and_reports_changes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let original = dir.path().join("a.ydd");
        fs::write(&original, b"asset")?;
        let p = Project {
            items: vec![crate::pack::Item {
                model: original.to_string_lossy().into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let path = dir.path().join("p.vcloth");
        save(&path, &p)?;
        let managed = open(&path)?;
        fs::remove_file(&managed.items[0].model)?;
        let (fixed, count) = relink(&path, dir.path())?;
        assert_eq!(count, 1);
        assert_eq!(fs::read(&fixed.items[0].model)?, b"asset");
        fs::create_dir(dir.path().join("other"))?;
        fs::write(dir.path().join("other/A.YDD"), b"different")?;
        let (upper, count) = relink(&path, &dir.path().join("other"))?;
        assert_eq!(count, 1);
        assert_eq!(fs::read(&upper.items[0].model)?, b"different");
        assert!(relink(&path, dir.path()).is_err());
        let changed = Project {
            female: true,
            ..Default::default()
        };
        assert_eq!(compare::page(&Project::default(), &changed, 0, 1)?.0, 1);
        assert!(compare::page(&changed, &changed, 0, 1)?.1.is_empty());
        Ok(())
    }
}

#[test]
fn linked_assets_are_relative_and_external_assets_are_managed() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let base = temp.path().join("wardrobe");
    fs::create_dir_all(base.join("models"))?;
    let model = base.join("models/top.ydd");
    let texture = temp.path().join("external.ytd");
    fs::write(&model, b"source")?;
    fs::write(&texture, b"texture")?;
    let file = base.join("test.vcloth");
    let project = Project {
        link_assets: true,
        items: vec![crate::pack::Item {
            model: model.display().to_string(),
            textures: vec![texture.display().to_string()],
            slot: "jbib".into(),
            gender: "female".into(),
            suffix: "u".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    save(&file, &project)?;
    let manifest: Project = serde_json::from_slice(&fs::read(&file)?)?;
    assert_eq!(
        Path::new(&manifest.items[0].model),
        Path::new("models/top.ydd")
    );
    assert!(Path::new(&manifest.items[0].textures[0]).starts_with("test.vcloth.assets"));
    fs::remove_file(&texture)?;
    fs::write(&model, b"updated")?;
    let mut restored = open(&file)?;
    assert_eq!(fs::read(&restored.items[0].model)?, b"updated");
    assert_eq!(fs::read(&restored.items[0].textures[0])?, b"texture");
    restored.link_assets = false;
    save(&file, &restored)?;
    fs::remove_file(model)?;
    assert_eq!(fs::read(&open(&file)?.items[0].model)?, b"updated");
    Ok(())
}

#[test]
fn staged_revision_inherits_only_named_outfit_presets() -> Result<()> {
    use crate::outfit::library;
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("original.vcloth");
    let project = Project::default();
    save(&source, &project)?;
    let library = library::directory(&source)?;
    fs::write(
        library.join("Uniform.voutfit"),
        b"preserve unresolved slots",
    )?;
    fs::write(library.join("notes.txt"), b"not a preset")?;
    let stage = tempfile::tempdir_in(dir.path())?;
    stage_revision(stage.path(), open(&source)?, &source)?;
    let copy = stage.path().join("pack.vcloth");
    let copied = library::folder(&copy)?;
    assert_eq!(fs::read_dir(&copied)?.count(), 1);
    assert_eq!(library::names(&copy)?, ["Uniform"]);
    fs::write(library.join("Uniform.voutfit"), b"later changes")?;
    assert_eq!(
        fs::read(library::path(&copy, "Uniform")?)?,
        b"preserve unresolved slots"
    );
    let empty = tempfile::tempdir_in(dir.path())?;
    stage_new(empty.path(), project.clone())?;
    assert!(!library::folder(&empty.path().join("pack.vcloth"))?.exists());
    let invalid = tempfile::tempdir_in(dir.path())?;
    fs::create_dir(library.join("invalid.voutfit"))?;
    assert!(stage_revision(invalid.path(), project, &source).is_err());
    assert_eq!(fs::read(library.join("Uniform.voutfit"))?, b"later changes");
    Ok(())
}

#[test]
fn save_copy_stages_outfits_and_refuses_stale_sidecars() -> Result<()> {
    use crate::outfit::library;
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("source.vcloth");
    let dest = dir.path().join("working.vcloth");
    let project = Project::default();
    save(&source, &project)?;
    let stale = library::directory(&dest)?;
    fs::write(stale.join("Existing.voutfit"), b"unrelated")?;
    assert!(save_copy(&dest, &source, project.clone()).is_err());
    assert_eq!(fs::read(stale.join("Existing.voutfit"))?, b"unrelated");
    fs::rename(stale, dir.path().join("existing"))?;
    for ext in ["bak", "history"] {
        let old = dest.with_added_extension(ext);
        fs::write(&old, b"keep")?;
        let message = save_copy(&dest, &source, project.clone()).unwrap_err().to_string();
        assert!(message.contains("Choose a new project name"));
        assert!(message.contains(&old.display().to_string()));
        assert_eq!(fs::read(&old)?, b"keep");
        fs::remove_file(old)?;
    }
    let looks = library::directory(&source)?;
    fs::write(looks.join("Evening.voutfit"), b"missing garment")?;
    fs::write(looks.join("Uniform.voutfit"), b"uniform")?;
    fs::write(looks.join("notes.txt"), b"private")?;
    fs::create_dir(looks.join("Broken.voutfit"))?;
    assert!(save_copy(&dest, &source, project.clone()).is_err());
    assert!(!dest.exists() && !dest.with_added_extension("assets").exists());
    assert!(!library::folder(&dest)?.exists());
    fs::remove_dir(looks.join("Broken.voutfit"))?;
    save_copy(&dest, &source, project)?;
    fs::rename(looks, dir.path().join("offline"))?;
    assert_eq!(library::names(&dest)?, ["Evening", "Uniform"]);
    assert_eq!(
        fs::read(library::path(&dest, "Evening")?)?,
        b"missing garment"
    );
    assert_eq!(fs::read(library::path(&dest, "Uniform")?)?, b"uniform");
    assert!(!library::folder(&dest)?.join("notes.txt").exists());
    open(&dest)?;
    Ok(())
}

#[test]
fn failed_snapshot_preserves_destination_and_can_retry() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("source.vcloth");
    let dest = dir.path().join("snapshot.vcloth");
    let assets = dir.path().join("snapshot.vcloth.assets");
    let model = dir.path().join("top.ydd");
    let texture = dir.path().join("missing.ytd");
    fs::write(&model, b"model")?;
    let mut p = Project::default();
    p.items.push(crate::pack::Item {
        model: model.display().to_string(),
        textures: vec![texture.display().to_string()],
        ..Default::default()
    });
    assert!(save_copy(&dest, &src, p.clone()).is_err());
    assert!(!dest.exists() && !assets.exists());
    fs::write(&texture, b"texture")?;
    fs::create_dir(&assets)?;
    fs::write(assets.join("keep"), b"unrelated")?;
    assert!(save_copy(&dest, &src, p.clone()).is_err());
    assert_eq!(fs::read_dir(&assets)?.count(), 1);
    fs::rename(&assets, dir.path().join("existing"))?;
    save_copy(&dest, &src, p)?;
    let linked = dir.path().join("linked.vcloth");
    let mut original = open(&dest)?;
    original.link_assets = true;
    original.items[0].model = model.display().to_string();
    save_copy(&linked, &dest, original)?;
    let copy = open(&linked)?;
    assert_eq!(Path::new(&copy.items[0].model), model);
    assert!(
        Path::new(&copy.items[0].textures[0]).starts_with(dir.path().join("linked.vcloth.assets"))
    );
    fs::remove_file(texture)?;
    assert_eq!(fs::read(&open(&dest)?.items[0].textures[0])?, b"texture");
    Ok(())
}

#[test]
fn paired_import_keeps_the_editable_project_outside_both_editions() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let source = temp.path().join("paired");
    for edition in ["Legacy", "Enhanced"] {
        let resource = source.join(edition).join("demo");
        fs::create_dir_all(resource.join("stream"))?;
        fs::write(
            resource.join("fxmanifest.lua"),
            "fx_version 'cerulean'\ngame 'gta5'",
        )?;
        fs::write(resource.join("stream/jbib_000_u.ydd"), edition)?;
    }
    let (outside, _) = from_resource(&source, &temp.path().join("editable"))?;
    assert_eq!(fs::read(&open(&outside)?.items[0].model)?, b"Legacy");
    for nested in [
        "editable",
        "Legacy/demo/editable",
        "Enhanced/demo/stream/editable",
    ] {
        let dest = source.join(nested);
        let error = from_resource(&source, &dest).unwrap_err();
        assert!(error.to_string().contains("outside the original resource"));
        assert!(!dest.exists());
    }
    Ok(())
}

#[test]
fn paired_copy_survives_original_removal() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("first.vcloth");
    let dest = dir.path().join("copy.vcloth");
    let enhanced = dir.path().join("Enhanced/stream");
    fs::create_dir_all(&enhanced)?;
    let file = dir.path().join("jbib_000_u.ydd");
    fs::write(&file, b"legacy")?;
    fs::write(enhanced.join("jbib_000_u.ydd"), b"enhanced")?;
    let p = Project {
        addon: true,
        items: vec![crate::pack::Item {
            model: file.display().to_string(),
            slot: "jbib".into(),
            gender: "male".into(),
            suffix: "u".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    save(&src, &p)?;
    save_copy(&dest, &src, open(&src)?)?;
    fs::remove_file(enhanced.join("jbib_000_u.ydd"))?;
    let mut reopened = open(&dest)?;
    let assets = MergeAssets::for_archive(&mut reopened, &dest)?;
    assert!(assets.complete());
    assert_eq!(fs::read(assets.files().next().unwrap())?, b"enhanced");
    assert!(save_copy(&dest, &src, p).is_err());
    Ok(())
}

#[cfg(test)]
mod makeup_tests {
    use super::*;

    #[test]
    fn makeup_assets_are_managed_and_restored() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("mp_fm_faov_001.ytd");
        fs::write(&source, b"replacement")?;
        let name = "mp_fm_faov_001.ytd".to_owned();
        let mut project = Project {
            makeup: [(name.clone(), source.to_str().unwrap().to_owned())].into(),
            ..Default::default()
        };
        let snapshot = history::Snapshot::capture(&project, None);
        project.makeup.clear();
        snapshot.exchange(&mut project);
        assert_eq!(project.makeup.len(), 1);
        let path = dir.path().join("makeup.vcloth");
        save(&path, &project)?;
        let stored: Project = serde_json::from_slice(&fs::read(&path)?)?;
        assert_eq!(stored.makeup.len(), 1);
        assert_ne!(stored.makeup[&name], source.to_str().unwrap());
        Ok(())
    }
}

fn empty_views(views: &[Option<SavedCamera>; 2]) -> bool {
    views.iter().all(Option::is_none)
}

#[cfg(test)]
mod limit_tests {
    use super::*;

    #[test]
    fn marked_build_inherits_the_saved_resource_cap() -> Result<()> {
        let project = Project {
            addon: true,
            resource_size_cap_bytes: Some(80_001),
            items: vec![crate::pack::Item::default(); 2],
            ..Default::default()
        };
        let (selection, indices) = project.build_selection(&[1].into())?;
        assert_eq!(indices, [1]);
        assert_eq!(selection.resource_size_cap_bytes, Some(80_001));
        Ok(())
    }

    #[test]
    fn build_plan_preserves_reservations_without_writing_models() -> Result<()> {
        let item = |tag: &str| crate::pack::Item {
            gender: "male".into(),
            slot: "jbib".into(),
            model: format!("{tag}.ydd"),
            textures: vec![format!("{tag}.ytd")],
            tags: vec![tag.into()],
            ..Default::default()
        };
        let mut project = Project {
            addon: true,
            remove_from_build_tags: vec!["omit".into()],
            keep_empty_slot_tags: vec!["reserve".into()],
            items: vec![item("omit"), item("reserve"), item("keep")],
            ..Default::default()
        };
        let (plan, indices) = project.fivem_build_plan()?;
        assert_eq!(indices.unwrap(), [1, 2]);
        assert_eq!(plan.items.len(), 2);
        assert!(plan.items[0].reserved_drawable);
        assert_eq!(plan.items[0].model, "reserve.ydd");
        assert!(plan.items[0].textures.is_empty());
        assert_eq!(plan.items[1], project.items[2]);
        assert!(!project.items[1].reserved_drawable);
        assert_eq!(project.items[1].textures.len(), 1);

        project.items.truncate(1);
        let (empty, indices) = project.fivem_build_plan()?;
        assert!(empty.items.is_empty());
        assert!(indices.unwrap().is_empty());
        let scratch = tempfile::tempdir()?;
        let error = project
            .fivem_build(scratch.path())
            .err()
            .context("Empty build succeeded")?;
        assert!(error.to_string().contains("excludes every garment"));
        Ok(())
    }

    #[test]
    fn limits_validate_and_survive_settings_and_history() {
        let empty: Project = serde_json::from_str("{}").unwrap();
        let json = serde_json::to_value(&empty).unwrap();
        assert!(json.get("texture_limit").is_none());
        assert!(json.get("map_limits").is_none());
        for invalid in [
            serde_json::json!({"texture_limit": 4096}),
            serde_json::json!({"texture_limit": 0}),
            serde_json::json!({"map_limits": [512, 128, null]}),
            serde_json::json!({"map_limits": [512]}),
        ] {
            assert!(serde_json::from_value::<Project>(invalid).is_err());
        }
        let p: Project = serde_json::from_value(serde_json::json!({
            "texture_limit": 2048, "map_limits": [512, null, 4096],
            "mute_ytd_advice": true, "mute_embedded_advice": true
        }))
        .unwrap();
        let restored: Project = serde_json::from_value(serde_json::to_value(&p).unwrap()).unwrap();
        assert_eq!(restored.texture_limit, p.texture_limit);
        assert_eq!(restored.map_limits, p.map_limits);
        let settings = p.new_from_settings();
        assert_eq!(settings.texture_limit, p.texture_limit);
        assert_eq!(settings.map_limits, p.map_limits);
        let snapshot = history::Snapshot::capture(&p, None);
        let mut current = Project::default();
        snapshot.exchange(&mut current);
        assert_eq!(current.texture_limit, p.texture_limit);
        assert_eq!(current.map_limits, p.map_limits);
        for copy in [restored, settings, current] {
            assert!(copy.mute_ytd_advice && copy.mute_embedded_advice);
        }
    }
}
