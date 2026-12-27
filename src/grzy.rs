//! Read linked grzyClothTool saves. Only the user-selected asset root is trusted.
use crate::{
    pack::{Compression, Encoding, Item, SLOTS},
    project::{Project, store::unlinked},
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs,
    path::{Component, Path, PathBuf, Prefix},
};

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Save {
    project_name: Option<String>,
    #[serde(default)]
    is_external_project: bool,
    tags: Option<Vec<String>>,
    #[serde(default, deserialize_with = "read_groups")]
    groups: Vec<Group>,
    #[serde(default)]
    addons: Vec<Group>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Group {
    name: String,
    drawables: Vec<Drawable>,
}

// Native AddonManager.Groups is a list of names. Membership lives on
// each drawable. Also accept linked exports with nested drawable rows.
fn read_groups<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Group>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Groups {
        Names(Vec<String>),
        Nested(Vec<Group>),
    }
    match Option::<Groups>::deserialize(d)? {
        Some(Groups::Nested(groups)) => Ok(groups),
        Some(Groups::Names(names)) => Ok(names
            .into_iter()
            .map(|name| Group {
                name,
                drawables: Vec::new(),
            })
            .collect()),
        None => Ok(Vec::new()),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Drawable {
    tags: Option<Vec<String>>,
    details: Option<DrawableDetails>,
    audio: Option<String>,
    render_flag: Option<String>,
    #[serde(default)]
    selected_flags: Vec<Flag>,
    file_path: String,
    type_name: String,
    sex_name: String,
    number: u32,
    name: Option<String>,
    display_name: Option<String>,
    group: Option<String>,
    first_person_path: Option<String>,
    cloth_physics_path: Option<String>,
    #[serde(default)]
    textures: Vec<Texture>,
    #[serde(default)]
    is_reserved: bool,
    #[serde(default)]
    ignore_warnings: bool,
    #[serde(default)]
    enable_keep_preview: bool,
    #[serde(default)]
    is_encrypted: bool,
    #[serde(default)]
    is_prop: bool,
    #[serde(default)]
    has_skin: bool,
    #[serde(default)]
    hides_hair: bool,
    #[serde(default)]
    enable_hair_scale: bool,
    hair_scale_value: Option<f32>,
    #[serde(default)]
    enable_high_heels: bool,
    high_heels_value: Option<f32>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Flag {
    value: i32,
    #[serde(default)]
    is_selected: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Texture {
    file_path: String,
    display_name: Option<String>,
    number: Option<u32>,
    txt_number: Option<usize>,
    #[serde(default)]
    is_optimized_during_build: bool,
    optimize_details: Option<serde_json::Value>,
}

impl Texture {
    fn label(&self) -> Option<&str> {
        self.display_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    fn optimization(&self) -> Option<&serde_json::Value> {
        if !self.is_optimized_during_build {
            return None;
        }
        self.optimize_details.as_ref()
    }
}

// A grzy variation may point directly at an image. Normalize it before
// filling numbered gaps so blank slots can use the generated dictionary too.
fn convert_images(item: &mut Item, scratch: &Path) -> Result<()> {
    use crate::texture::TextureEditor;
    let dictionary = |name: &str| {
        Path::new(name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ytd"))
    };
    if item.textures.iter().all(|name| dictionary(name)) {
        return Ok(());
    }
    let template = item
        .textures
        .iter()
        .find(|name| dictionary(name))
        .map(PathBuf::from);
    let model_diffuse =
        || crate::preview::Preview::missing_clothing_diffuse(Path::new(&item.model));
    let entry = if let Some(base) = &template {
        let names = TextureEditor::entries(base)?;
        if names.len() == 1 {
            0
        } else {
            let name = model_diffuse()?.context(
                "Multiple YTD entries and no unique model diffuse. Supply a YTD for each image.",
            )?;
            let mut entries = names
                .iter()
                .enumerate()
                .filter(|(_, n)| n.eq_ignore_ascii_case(&name));
            let (index, _) = entries
                .next()
                .context("Cannot identify the clothing diffuse in the template YTD")?;
            ensure!(
                entries.next().is_none(),
                "Duplicate diffuse entries in the template YTD"
            );
            index
        }
    } else {
        0
    };
    let diffuse = if template.is_none() {
        model_diffuse()?
    } else {
        None
    };
    for file in &mut item.textures {
        if dictionary(file) {
            continue;
        }
        crate::progress::checkpoint()?;
        let input = Path::new(file);
        let output = scratch.join(format!("{}.ytd", uuid::Uuid::new_v4()));
        if let Some(base) = &template {
            TextureEditor::import_variation(base, entry, input, &output)
        } else {
            let name = diffuse.as_deref().context(
                "No unique diffuse in the garment. Include a matching YTD alongside the images.",
            )?;
            crate::texture::write_clothing_ytd(input, name, &output)
        }
        .with_context(|| format!("Converting grzy variation {}", input.display()))?;
        *file = output
            .to_str()
            .context("Invalid texture output path")?
            .to_owned();
    }
    Ok(())
}

fn optimization_encoding(details: &serde_json::Value) -> Option<Encoding> {
    let compression = match details.get("Compression").and_then(|value| value.as_str()) {
        Some("D3DFMT_DXT1") => Some(Compression::Dxt1),
        Some("D3DFMT_DXT3") => Some(Compression::Dxt3),
        Some("D3DFMT_DXT5") => Some(Compression::Dxt5),
        Some("D3DFMT_ATI1" | "D3DFMT_BC4U") => Some(Compression::Bc4),
        Some("D3DFMT_ATI2" | "D3DFMT_BC5U") => Some(Compression::Bc5),
        Some("D3DFMT_A8R8G8B8") => Some(Compression::Rgba),
        _ => None,
    };
    // ImgHelper passes this directly to ImageMagick's dds:mipmaps, which excludes the base.
    let mip_levels = details
        .get("MipMapCount")
        .and_then(|value| value.as_u64())
        .filter(|&count| count < 15)
        .map(|count| count as u8 + 1);
    let dimension = |key: &str| {
        let n = details.get(key)?.as_u64()?;
        (1..=4096).contains(&n).then_some(n as u32)
    };
    let dimensions = dimension("Width")
        .zip(dimension("Height"))
        .map(|(w, h)| [w, h]);
    let encoding = Encoding {
        compression,
        mip_levels,
        dimensions,
    };
    (encoding != Encoding::default()).then_some(encoding)
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct DrawableDetails {
    embedded_textures: Option<BTreeMap<String, Option<EmbeddedTexture>>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct EmbeddedTexture {
    details: Option<serde_json::Value>,
    original_name: Option<String>,
    replacement_file_path: Option<String>,
    #[serde(default)]
    is_optimized_during_build: bool,
    optimize_details: Option<serde_json::Value>,
}

impl EmbeddedTexture {
    fn name(&self) -> Option<&str> {
        self.original_name
            .as_deref()
            .filter(|n| !n.is_empty())
            .or_else(|| self.details.as_ref()?.get("Name")?.as_str())
            .filter(|n| !n.is_empty())
    }
}

impl DrawableDetails {
    fn textures(&self) -> impl Iterator<Item = &EmbeddedTexture> {
        self.embedded_textures
            .iter()
            .flat_map(|map| map.values().flatten())
    }

    fn replacements(&self, root: &Path) -> Result<BTreeMap<String, PathBuf>> {
        let mut replacements = BTreeMap::new();
        for t in self.textures() {
            let Some(path) = t.replacement_file_path.as_deref().filter(|p| !p.is_empty()) else {
                continue;
            };
            let name = t
                .original_name
                .as_deref()
                .filter(|s| !s.is_empty())
                .with_context(|| format!("Missing original texture name for replacement {path}"))?;
            ensure!(
                self.textures()
                    .filter(|other| other.name() == Some(name))
                    .count()
                    == 1,
                "Ambiguous embedded replacement target {name} in grzy save"
            );
            let file = asset(root, path, &["dds", "png", "jpg", "jpeg"])
                .with_context(|| format!("Invalid replacement for {name}: {path}"))?;
            replacements.insert(name.to_owned(), PathBuf::from(file));
        }
        Ok(replacements)
    }

    fn apply(&self, item: &mut Item, root: &Path, scratch: &Path) -> Result<()> {
        let replacements = self.replacements(root)?;
        let source = Path::new(&item.model);
        item.build_embedded_encoding =
            self.embedded_encoding(|| crate::texture::TextureEditor::entries(source).ok());
        let mut renames = BTreeMap::new();
        for texture in self.textures() {
            let Some(old) = texture.original_name.as_deref().filter(|n| !n.is_empty()) else {
                continue;
            };
            let Some(new) = texture
                .details
                .as_ref()
                .and_then(|d| d.get("Name"))
                .and_then(|n| n.as_str())
                .filter(|n| !n.is_empty() && *n != old)
            else {
                continue;
            };
            ensure!(
                renames.insert(old.to_owned(), new.to_owned()).is_none(),
                "Ambiguous embedded rename for {old}"
            );
        }
        if replacements.is_empty() && renames.is_empty() {
            return Ok(());
        }
        let folder = tempfile::tempdir_in(scratch)?;
        let destination = folder
            .path()
            .join(source.file_name().context("Missing YDD filename")?);
        // The writer checks each original name against the loaded YDD dictionary.
        crate::texture::edit_embedded_copy(source, &destination, &replacements, &renames)?;
        if !renames.is_empty() {
            item.build_embedded_encoding = std::mem::take(&mut item.build_embedded_encoding)
                .into_iter()
                .map(|(name, encoding)| (renames.get(&name).cloned().unwrap_or(name), encoding))
                .collect();
        }
        item.model = destination
            .into_os_string()
            .into_string()
            .map_err(|_| anyhow::anyhow!("Invalid scratch path"))?;
        let _ = folder.keep();
        Ok(())
    }

    // grzy records only the first normal and specular. Match exact dictionary names.
    fn embedded_encoding(
        &self,
        entries: impl FnOnce() -> Option<Vec<String>>,
    ) -> BTreeMap<String, Encoding> {
        let mut targets = BTreeMap::new();
        for t in self.textures() {
            let Some(name) = t.name() else {
                continue;
            };
            let settings = if t.is_optimized_during_build {
                t.optimize_details.as_ref().and_then(optimization_encoding)
            } else {
                None
            };
            // A second reference makes this source name ambiguous, even if disabled.
            targets
                .entry(name)
                .and_modify(|v| *v = None)
                .or_insert(settings);
        }
        if targets.values().all(Option::is_none) {
            return Default::default();
        }
        let Some(names) = entries() else {
            return Default::default();
        };
        let mut result = BTreeMap::new();
        for name in names {
            if let Some(Some(encoding)) = targets.remove(name.as_str()) {
                result.insert(name, encoding);
            } else {
                // Repeated names in the dictionary cannot identify a unique entry.
                result.remove(&name);
            }
        }
        result
    }
}
pub(crate) fn local(path: &Path) -> Result<()> {
    for c in path.components() {
        let valid = match c {
            Component::Prefix(p) => matches!(p.kind(), Prefix::Disk(_)) && path.is_absolute(),
            Component::RootDir => path.is_absolute(),
            Component::Normal(name) => name.to_str().is_some_and(crate::package::safe_component),
            Component::CurDir => true,
            Component::ParentDir => false,
        };
        ensure!(valid, "Unsafe local path {}", path.display());
    }
    Ok(())
}

pub(crate) fn asset(root: &Path, name: &str, extensions: &[&str]) -> Result<String> {
    crate::progress::checkpoint()?;
    let path = Path::new(name);
    local(path)?;
    ensure!(
        path.extension()
            .and_then(|s| s.to_str())
            .is_some_and(|ext| extensions.iter().any(|e| ext.eq_ignore_ascii_case(e))),
        "Expected {} asset, got {name}",
        extensions.join("/")
    );
    let relative = if path.is_absolute() {
        path.strip_prefix(root)
            .with_context(|| format!("Asset outside the chosen folder: {name}"))?
    } else {
        path
    };
    let mut file = root.to_owned();
    let mut parts = relative.components().peekable();
    while let Some(part) = parts.next() {
        file.push(part);
        let meta = unlinked(&file)?.with_context(|| format!("Missing asset: {name}"))?;
        ensure!(
            if parts.peek().is_some() {
                meta.is_dir()
            } else {
                meta.is_file()
            },
            "Invalid asset: {name}"
        );
    }
    file.into_os_string()
        .into_string()
        .map_err(|_| anyhow::anyhow!("Invalid asset path"))
}

impl Drawable {
    fn reserved(&self) -> bool {
        self.is_reserved
            || self
                .file_path
                .rsplit(['/', char::from(92)])
                .next()
                .is_some_and(|name| name.eq_ignore_ascii_case("reservedDrawable.ydd"))
    }

    fn assignment(&self) -> Result<(String, String)> {
        let mut slot = self.type_name.to_ascii_lowercase();
        if self.is_prop && !slot.starts_with("p_") {
            slot = format!("p_{slot}");
        }
        ensure!(
            SLOTS.contains(&slot.as_str()),
            "Unknown clothing slot {slot}"
        );
        let gender = self.sex_name.to_ascii_lowercase();
        ensure!(
            matches!(gender.as_str(), "male" | "female"),
            "Unknown gender {gender}"
        );
        Ok((gender, slot))
    }
    fn group_name<'a>(&'a self, fallback: &'a str) -> &'a str {
        self.group
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or(fallback)
    }

    fn apply_metadata(
        item: &mut Item,
        tags: Option<Vec<String>>,
        name: Option<String>,
        ignore_warnings: bool,
    ) -> Result<()> {
        item.hide_texture_advice = ignore_warnings;
        let mut seen = std::collections::HashSet::new();
        for tag in tags.unwrap_or_default() {
            let tag = tag.trim();
            if tag.is_empty() {
                continue;
            }
            ensure!(!tag.chars().any(char::is_control), "Invalid garment tag");
            let tag = if crate::bulk::reserved(tag) {
                format!("grzy {tag}")
            } else {
                tag.to_owned()
            };
            if seen.insert(tag.to_ascii_lowercase()) {
                item.tags.push(tag);
            }
        }
        if let Some(label) = name.filter(|s| !s.trim().is_empty()) {
            ensure!(
                label.len() <= 1024 && !label.chars().any(char::is_control),
                "Invalid garment name"
            );
            item.labels.insert("en".into(), label);
        }
        Ok(())
    }

    fn blank_assignment(self, group: &str) -> Result<Item> {
        let (gender, slot) = self.assignment()?;
        let mut item = Item {
            reserved_drawable: true,
            gender,
            slot,
            index: self.number,
            source_group: self.group_name(group).to_owned(),
            ..Default::default()
        };
        Self::apply_metadata(&mut item, self.tags, self.name, self.ignore_warnings)?;
        Ok(item)
    }
    fn item(mut self, root: &Path, scratch: &Path, group: &str) -> Result<Item> {
        ensure!(!self.is_encrypted, "Encrypted drawables cannot be imported");
        let source_group = self.group_name(group).to_owned();
        let (gender, slot) = self.assignment()?;
        if self.reserved() {
            return self.blank_assignment(group);
        }
        // GTexture.Number identifies the parent drawable. TxtNumber selects
        // the letter. Older linked saves sometimes only provide Number.
        let numbered = self.textures.iter().any(|t| t.txt_number.is_some());
        if numbered {
            ensure!(
                self.textures.iter().all(|t| t.txt_number.is_some()),
                "Missing TxtNumber in a numbered texture list"
            );
            self.textures.sort_by_key(|t| t.txt_number);
        } else if self.textures.iter().all(|t| t.number.is_some()) {
            self.textures.sort_by_key(|t| t.number);
        }
        let audio = self.audio.filter(|s| !s.is_empty() && s != "none");
        if let Some(name) = &audio {
            ensure!(
                name.len() <= 128 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
                "Invalid audio ID"
            );
        }
        let render = if slot.starts_with("p_") {
            match self.render_flag.as_deref().unwrap_or("").trim() {
                "" | "PRF_ALPHA" => 0,
                "PRF_DECAL" => 1,
                "PRF_CUTOUT" => 2,
                other => other.parse::<i32>().context("Unknown prop render flag")? as u32,
            }
        } else {
            0
        };
        let flags = self
            .selected_flags
            .iter()
            .filter(|f| f.is_selected)
            .fold(0u32, |acc, f| acc | f.value as u32);
        let mut item = Item {
            build_ytd_encoding: self
                .textures
                .iter()
                .enumerate()
                .filter_map(|(index, texture)| {
                    Some((
                        texture.txt_number.unwrap_or(index),
                        optimization_encoding(texture.optimization()?)?,
                    ))
                })
                .collect(),
            behavior: crate::pack::Behavior {
                audio: audio.map(String::into_boxed_str),
                pending_durty_audio: None,
                secondary_audio: None,
                flags,
                render,
            },
            source_group,
            slot,
            gender,
            index: self.number,
            model: asset(root, &self.file_path, &["ydd"])?,
            suffix: if self.has_skin { "r" } else { "u" }.into(),
            alternates: self
                .first_person_path
                .iter()
                .filter(|p| !p.is_empty())
                .map(|p| asset(root, p, &["ydd"]))
                .collect::<Result<_>>()?,
            physics: self
                .cloth_physics_path
                .filter(|p| !p.is_empty())
                .map(|p| asset(root, &p, &["yld"]))
                .transpose()?,
            textures: self
                .textures
                .iter()
                .map(|t| asset(root, &t.file_path, &["ytd", "dds", "png", "jpg", "jpeg"]))
                .collect::<Result<_>>()?,
            ..Default::default()
        };
        convert_images(&mut item, scratch)?;
        if numbered {
            let ids = self.textures.iter().filter_map(|t| t.txt_number).collect();
            crate::pack::restore_variation_ids(&mut item, scratch, ids)?;
        }
        // grzy stores a pin flag, not an index. Leading IDs may be blank placeholders.
        if self.enable_keep_preview {
            item.keep_preview = Some(item.default_variation());
        }
        for (index, texture) in self.textures.iter().enumerate() {
            if let Some(name) = texture.label() {
                item.set_texture_label(texture.txt_number.unwrap_or(index), name)?;
            }
        }
        Self::apply_metadata(&mut item, self.tags, self.name, self.ignore_warnings)?;
        if let Some(details) = self.details {
            details.apply(&mut item, root, scratch)?;
        }
        if self.enable_hair_scale {
            item.set_hair_scale(Some(self.hair_scale_value.context("Missing hair scale")?))?;
        }
        if self.enable_high_heels {
            item.set_heel_height(Some(self.high_heels_value.context("Missing heel height")?))?;
        }
        item.set_hides_hair(self.hides_hair);
        Ok(item)
    }
}

impl Save {
    fn catalogs(&self) -> (Vec<String>, Vec<String>) {
        fn names<'a>(values: impl Iterator<Item = &'a str>, tag: bool) -> Vec<String> {
            let mut seen = std::collections::HashSet::new();
            values
                .filter_map(|value| {
                    let value = value.trim();
                    let protected;
                    let value = if tag && crate::bulk::reserved(value) {
                        protected = format!("grzy {value}");
                        protected.as_str()
                    } else {
                        value
                    };
                    let valid = if tag {
                        crate::bulk::check_tag_names(value, value)
                    } else {
                        crate::bulk::check_group_names(value, value)
                    };
                    (valid.is_ok() && seen.insert(value.to_ascii_lowercase()))
                        .then(|| value.to_owned())
                })
                .collect()
        }
        (
            names(self.tags.iter().flatten().map(String::as_str), true),
            names(self.groups.iter().map(|group| group.name.as_str()), false),
        )
    }

    fn paths(&mut self) -> impl Iterator<Item = &mut String> {
        self.groups
            .iter_mut()
            .chain(&mut self.addons)
            .flat_map(|group| &mut group.drawables)
            .filter(|row| !row.reserved())
            .flat_map(|row| {
                std::iter::once(&mut row.file_path)
                    .chain(&mut row.first_person_path)
                    .chain(&mut row.cloth_physics_path)
                    .chain(
                        row.details
                            .iter_mut()
                            .filter_map(|d| d.embedded_textures.as_mut())
                            .flat_map(|map| map.values_mut().flatten())
                            .filter_map(|t| t.replacement_file_path.as_mut()),
                    )
                    .chain(
                        row.textures
                            .iter_mut()
                            .map(|texture| &mut texture.file_path),
                    )
            })
    }

    // A single collection save often has its common root several levels
    // below stream. Match only the saved directory suffix, never a basename
    // found by a recursive search. Every file is rechecked by asset().
    fn relocation_root(&self, root: &Path, old: &Path) -> Result<PathBuf> {
        let probe = self
            .groups
            .iter()
            .chain(&self.addons)
            .flat_map(|g| &g.drawables)
            .filter(|row| !row.reserved())
            .map(|r| Path::new(&r.file_path))
            .find_map(|p| p.strip_prefix(old).ok());
        let Some(probe) = probe else {
            return Ok(root.to_owned());
        };
        let matches = |dir: &Path| {
            dir.join(probe)
                .to_str()
                .is_some_and(|s| asset(root, s, &["ydd"]).is_ok())
        };
        // A loose copy at the selected root competes with saved subfolders.
        let mut found = matches(root).then(|| root.to_owned());
        for ancestor in old.ancestors().skip(1) {
            crate::progress::checkpoint()?;
            let suffix = old.strip_prefix(ancestor)?;
            let candidate = root.join(suffix);
            if matches(&candidate) {
                ensure!(
                    found.is_none(),
                    "Several folders match this save. Choose the collection folder."
                );
                found = Some(candidate);
            }
            if suffix
                .components()
                .next()
                .is_some_and(|c| c.as_os_str().eq_ignore_ascii_case("stream"))
            {
                break;
            }
        }
        Ok(found.unwrap_or_else(|| root.to_owned()))
    }

    // The old tree can be offline. Only inspect its path components, never its files.
    fn moved_from(&mut self, root: &Path) -> Result<Option<PathBuf>> {
        let mut shared: Option<PathBuf> = None;
        let mut outside = false;
        for name in self.paths() {
            crate::progress::checkpoint()?;
            let path = Path::new(name);
            local(path)?;
            if !path.is_absolute() {
                continue;
            }
            outside |= !path.starts_with(root);
            let parent = path.parent().context("Expected an asset filename")?;
            let base = shared.get_or_insert_with(|| parent.to_owned());
            while !parent.starts_with(&*base) {
                ensure!(
                    base.pop(),
                    "Assets span multiple drives. Choose a single clothing tree."
                );
            }
        }
        if !outside {
            return Ok(None);
        }
        let old = shared.context("Missing original clothing folder")?;
        ensure!(
            old.file_name().is_some(),
            "Assets have no common clothing folder."
        );
        Ok(Some(old))
    }
}

// Native SaveHelper names versions yyyyMMdd-HHmmss-fff. A copied
// directory can have identical creation times, so sort by the saved stamp.
fn version(path: &Path) -> Option<(String, bool)> {
    let name = path.file_name()?.to_str()?.to_ascii_lowercase();
    let stem = name.strip_suffix(".json")?;
    let (base, stamp) = stem.rsplit_once('.')?;
    let external = match base {
        "autosave" => false,
        "autosave.external" => true,
        _ => return None,
    };
    if stamp.len() != 19
        || !stamp.bytes().enumerate().all(|(n, b)| match n {
            8 | 15 => b == b'-',
            _ => b.is_ascii_digit(),
        })
    {
        return None;
    }
    Some((stamp.to_owned(), external))
}

pub fn backups(folder: &Path) -> Result<Vec<(PathBuf, bool)>> {
    local(folder)?;
    ensure!(
        unlinked(folder)?.is_some_and(|m| m.is_dir()),
        "Select a grzy project folder"
    );
    let dir = folder.join("save-backups");
    if unlinked(&dir)?.is_none() {
        return Ok(Vec::new());
    }
    let mut versions = Vec::new();
    for entry in fs::read_dir(dir)? {
        crate::progress::checkpoint()?;
        let path = entry?.path();
        if let Some((stamp, external)) = version(&path)
            && unlinked(&path)?.is_some_and(|m| m.is_file())
        {
            versions.push((stamp, path, external));
        }
    }
    versions.sort_unstable_by(|a, b| b.cmp(a));
    Ok(versions
        .into_iter()
        .map(|(_, path, external)| (path, external))
        .collect())
}

pub fn recover(
    folder: &Path,
    external: bool,
    mut load: impl FnMut(&Path) -> Result<Option<Project>>,
) -> Result<Option<(PathBuf, Project)>> {
    for (path, is_external) in backups(folder)? {
        if is_external != external {
            continue;
        }
        crate::progress::checkpoint()?;
        match load(&path) {
            Ok(Some(project)) => return Ok(Some((path, project))),
            Ok(None) => return Ok(None),
            Err(_) => crate::progress::checkpoint()?,
        }
    }
    anyhow::bail!("No working grzy backup found for this save")
}

pub fn folder_save(folder: &Path) -> Result<Option<PathBuf>> {
    local(folder)?;
    if !folder.is_dir() {
        return Ok(None);
    }
    ensure!(
        unlinked(folder)?.is_some_and(|m| m.is_dir()),
        "Choose a local project folder"
    );
    let mut found = None;
    for leaf in ["autosave.json", "autosave.external.json"] {
        let candidate = folder.join(leaf);
        if unlinked(&candidate)?.is_some_and(|m| m.is_file()) {
            ensure!(
                found.is_none(),
                "Two grzy saves found. Choose the JSON file directly."
            );
            found = Some(candidate);
        }
    }
    Ok(found)
}

fn save_bytes(path: &Path) -> Result<Vec<u8>> {
    local(path)?;
    ensure!(
        unlinked(path)?.is_some_and(|m| m.is_file() && m.len() <= 256 * 1024 * 1024),
        "Select a grzy JSON save up to 256 MiB"
    );
    Ok(fs::read(path)?)
}

fn parse_save(bytes: &[u8]) -> Result<Save> {
    let mut save: Save =
        serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes))
            .context("Invalid grzyClothTool save")?;

    for group in save.groups.iter_mut().chain(&mut save.addons) {
        for row in &mut group.drawables {
            if let Some(display) = row.display_name.take().filter(|v| !v.trim().is_empty()) {
                row.name = Some(display);
            }
        }
    }
    Ok(save)
}

// BuildResourceHelper.GetProjectName uses the original one-based add-on
// ordinal. Empty or unselected add-ons still occupy their positions.
fn addon_collections(save: &Save) -> Vec<String> {
    if save.addons.len() < 2 {
        return vec![String::new(); save.addons.len()];
    }
    let mut base: String = save
        .project_name
        .as_deref()
        .unwrap_or_default()
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' {
                ch.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    if base.trim_matches('_').is_empty() {
        base = "grzy".into();
    }
    let width = save.addons.len().to_string().len().max(2);
    base.truncate(47 - width);
    (1..=save.addons.len())
        .map(|ordinal| format!("{base}_{ordinal:02}"))
        .collect()
}

#[cfg(test)]
fn garment_rows(path: &Path) -> Result<Vec<serde_json::Value>> {
    Ok(inspect_page(path, "", 0, usize::MAX, None)?.garments)
}

// Materialize picker entries one at a time so the whole JSON preview
// does not coexist with the parsed save and desktop search strings.
pub(crate) fn picker_entries<T>(
    path: &Path,
    entry: impl Fn(usize, &serde_json::Value) -> T,
) -> Result<(Vec<T>, [u8; 32])> {
    use sha2::Digest;
    let bytes = save_bytes(path)?;
    let save = parse_save(&bytes)?;
    let digest = sha2::Sha256::digest(&bytes).into();
    drop(bytes);
    let page = map_page(save, "", 0, usize::MAX, |index, row| entry(index, &row))?;
    Ok((page.garments, digest))
}

pub(crate) struct GarmentPage<T = serde_json::Value> {
    pub external: bool,
    pub total: usize,
    pub matched: usize,
    pub garments: Vec<T>,
}

pub(crate) fn inspect_page(
    path: &Path,
    query: &str,
    offset: usize,
    limit: usize,
    revision: Option<&mut [u8; 32]>,
) -> Result<GarmentPage> {
    let bytes = save_bytes(path)?;
    let save = parse_save(&bytes)?;
    if let Some(revision) = revision {
        use sha2::Digest;
        *revision = sha2::Sha256::digest(&bytes).into();
    }
    drop(bytes);
    map_page(save, query, offset, limit, |_, row| row)
}

fn map_page<T>(
    save: Save,
    query: &str,
    offset: usize,
    limit: usize,
    map: impl Fn(usize, serde_json::Value) -> T,
) -> Result<GarmentPage<T>> {
    let mut page = GarmentPage {
        external: save.is_external_project,
        total: 0,
        matched: 0,
        garments: Vec::new(),
    };
    let collections = addon_collections(&save);
    for (group, collection) in save
        .groups
        .into_iter()
        .map(|g| (g, String::new()))
        .chain(save.addons.into_iter().zip(collections))
    {
        for row in group.drawables {
            let index = page.total;
            if index.is_multiple_of(256) {
                crate::progress::checkpoint()?;
            }
            page.total += 1;
            // Without a filter every source row matches. Avoid building
            // JSON for the skipped prefix and for rows beyond this page.
            if query.is_empty() && (index < offset || page.garments.len() == limit) {
                page.matched += 1;
                continue;
            }
            let (gender, slot) = row
                .assignment()
                .unwrap_or_else(|_| (row.sex_name.clone(), row.type_name.clone()));
            let garment = serde_json::json!({
                "index":index, "collection":collection, "tags":row.tags,
                "addon":group.name, "name":row.name, "group":row.group_name(&group.name),
                "original":Path::new(&row.file_path).file_name().and_then(|s|s.to_str()),
                "gender":gender, "slot":slot, "position":row.number, "textures":row.textures.len(),
                "texture_names":row.textures.iter().filter_map(Texture::label).collect::<Vec<_>>(),
                "dummy":row.reserved(), "encrypted":row.is_encrypted
            });
            if crate::durty_picker::matches_row(&garment, query) {
                if page.matched >= offset && page.garments.len() < limit {
                    page.garments.push(map(index, garment));
                }
                page.matched += 1;
            }
        }
    }
    ensure!(page.total != 0, "No garments in grzyClothTool save");
    Ok(page)
}

#[cfg(test)]
pub fn read(path: &Path, root: &Path, scratch: &Path, relocate: bool) -> Result<Project> {
    read_selected(path, root, scratch, relocate, None, false)
}

pub fn read_selected(
    path: &Path,
    root: &Path,
    scratch: &Path,
    relocate: bool,
    selection: Option<crate::durty_picker::Selection<'_>>,
    reserve_locked: bool,
) -> Result<Project> {
    read_selected_with_relocation(path, root, scratch, selection, |count|{
        ensure!(reserve_locked,"{count} encrypted grzy garments cannot be imported. Select unlocked garments or set reserve_locked to true to leave blank slots.");
        Ok(true)
    },|old, _| {
        ensure!(
            relocate,
            "Assets moved from {}. Set relocate to true to use the chosen folder in its place.",
            old.display()
        );
        Ok(true)
    })?
    .map(|mut project| {
        // Programmatic imports and archives default to independent copies.
        project.link_assets = false;
        project
    })
    .context("Import cancelled")
}

#[cfg(test)]
fn read_with_relocation(
    path: &Path,
    root: &Path,
    scratch: &Path,
    confirm: impl FnOnce(&Path, &Path) -> Result<bool>,
) -> Result<Option<Project>> {
    read_selected_with_relocation(path, root, scratch, None, |_| Ok(false), confirm)
}

pub fn read_selected_with_relocation(
    path: &Path,
    root: &Path,
    scratch: &Path,
    selection: Option<crate::durty_picker::Selection<'_>>,
    confirm_reservation: impl FnOnce(usize) -> Result<bool>,
    confirm: impl FnOnce(&Path, &Path) -> Result<bool>,
) -> Result<Option<Project>> {
    local(root)?;
    let root = std::path::absolute(root)?;
    ensure!(
        unlinked(&root)?.is_some_and(|m| m.is_dir()),
        "Select a local clothing folder"
    );

    use sha2::Digest;
    let bytes = save_bytes(path)?;
    if let Some(selection) = selection {
        selection.verify(|| Ok(sha2::Sha256::digest(&bytes).into()))?;
    }
    let mut save = parse_save(&bytes)?;
    drop(bytes);
    if let Some(indices) = selection.and_then(|s| s.indices) {
        let selected = indices
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>();
        ensure!(
            !selected.is_empty() && selected.len() == indices.len(),
            "Select distinct grzy garments"
        );
        let mut next = 0;
        for group in save.groups.iter_mut().chain(&mut save.addons) {
            group.drawables.retain(|_| {
                let keep = selected.contains(&next);
                next += 1;
                keep
            });
        }
        ensure!(
            selected.last().is_some_and(|i| *i < next),
            "Grzy garment index out of range"
        );
    }
    let encrypted = save
        .groups
        .iter()
        .chain(&save.addons)
        .flat_map(|g| &g.drawables)
        .filter(|row| row.is_encrypted)
        .count();
    if encrypted > 0 {
        if !confirm_reservation(encrypted)? {
            return Ok(None);
        }
        // Strip all asset references before relocation. Only the assignment
        // and source grouping of a skipped row are needed for a blank slot.
        for row in save
            .groups
            .iter_mut()
            .chain(&mut save.addons)
            .flat_map(|g| &mut g.drawables)
            .filter(|r| r.is_encrypted)
        {
            row.file_path.clear();
            row.textures.clear();
            row.details = None;
            row.first_person_path = None;
            row.cloth_physics_path = None;
            row.is_reserved = true;
        }
    }
    // Managed grzy paths are relative to project_assets, even when a
    // same-named file exists next to the autosave. Keep external links
    // under the caller's root and preserve the existing relocation check.
    if (path
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("autosave.json"))
        || matches!(version(path), Some((_, false))))
        && unlinked(&root.join("project_assets"))?.is_some_and(|m| m.is_dir())
    {
        for name in save.paths() {
            let relative = Path::new(name);
            if !name.is_empty() && relative.is_relative() && !relative.starts_with("project_assets")
            {
                local(relative)?;
                *name = Path::new("project_assets")
                    .join(relative)
                    .into_os_string()
                    .into_string()
                    .map_err(|_| anyhow::anyhow!("Invalid grzy asset path"))?;
            }
        }
    }
    if let Some(old) = save.moved_from(&root)? {
        let resolved = save.relocation_root(&root, &old)?;
        if !confirm(&old, &resolved)? {
            return Ok(None);
        }
        for name in save.paths() {
            let path = Path::new(name);
            if path.is_absolute() {
                *name = resolved
                    .join(path.strip_prefix(&old)?)
                    .to_str()
                    .context("Invalid relative asset path")?
                    .to_owned();
            }
        }
    }
    let collections = addon_collections(&save);
    let (catalog_tags, catalog_groups) = save.catalogs();
    let mut project = Project {
        catalog_tags,
        catalog_groups,
        details: crate::project::Details {
            title: save.project_name.unwrap_or_default(),
            ..Default::default()
        },
        addon: !save.addons.is_empty(),
        link_assets: save.is_external_project,
        ..Default::default()
    };
    project.details.validate()?;
    for (group, collection) in save
        .groups
        .into_iter()
        .map(|g| (g, String::new()))
        .chain(save.addons.into_iter().zip(collections))
    {
        for (n, row) in group.drawables.into_iter().enumerate() {
            let mut item = if row.is_encrypted {
                row.blank_assignment(&group.name)
            } else {
                row.item(&root, scratch, &group.name)
            }
            .with_context(|| format!("{} garment {}", group.name, n + 1))?;
            item.collection.clone_from(&collection);
            project.items.push(item);
        }
    }
    ensure!(
        !project.items.is_empty(),
        "No garments in grzyClothTool save"
    );
    if project.items.iter().any(|row| row.reserved_drawable) {
        // grzy stores absolute paths to its own placeholders, which may be
        // absent on another machine. Never follow those paths outside root.
        let mut templates = BTreeMap::new();
        for (idx, row) in project
            .items
            .iter()
            .enumerate()
            .filter(|(_, row)| !row.reserved_drawable)
        {
            templates
                .entry((row.gender.clone(), row.slot.clone()))
                .or_insert(idx);
        }
        let mut generated = BTreeMap::<usize, Item>::new();
        for idx in 0..project.items.len() {
            let row = &project.items[idx];
            if !row.reserved_drawable {
                continue;
            }
            crate::progress::checkpoint()?;
            let template = *templates
                .get(&(row.gender.clone(), row.slot.clone()))
                .with_context(|| {
                    format!(
                        "Reserved {} {} ID {} needs a real model in the same category and gender.",
                        row.gender, row.slot, row.index
                    )
                })?;
            let blank = match generated.entry(template) {
                std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::btree_map::Entry::Vacant(e) => {
                    e.insert(project.items[template].reservation(scratch, row.index)?)
                }
            };
            // Share the generated geometry only. Each reservation owns its metadata.
            let row = &mut project.items[idx];
            row.model.clone_from(&blank.model);
            row.suffix.clone_from(&blank.suffix);
        }
    }
    project.female = project.items.iter().all(|i| i.gender == "female");
    Ok(Some(project))
}

#[cfg(test)]
mod tests {
    #[test]
    fn inspection_pages_keep_source_indices_and_count_late_matches() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("save.json");
        let garment = |n: usize| {
            serde_json::json!({
                "TypeName":"jbib","SexName":"female","Number":n,"FilePath":"missing.ydd",
                "Tags":[if n.is_multiple_of(2) {"Winter"} else {"Spring"}],
                "Textures":[{"FilePath":"missing.ytd","TxtNumber":0,"DisplayName":"Été"}]
            })
        };
        let save = serde_json::json!({
            "IsExternalProject":true,
            "Groups":[{"Name":"First","Drawables":[garment(0),garment(1)]}],
            "Addons":[{"Name":"Empty","Drawables":[]},
                      {"Name":"Last","Drawables":[garment(2),garment(3),garment(4)]}]
        });
        fs::write(&file, serde_json::to_vec(&save)?)?;
        let all = garment_rows(&file)?;
        assert_eq!(all.len(), 5);
        let (entries, digest) = picker_entries(&file, |i, row| {
            assert_eq!(row["index"], i);
            row.clone()
        })?;
        assert_eq!(entries, all);
        let mut revision = [0; 32];
        let page = inspect_page(&file, "", 1, 2, Some(&mut revision))?;
        assert_eq!(revision, digest);
        assert!(page.external);
        assert_eq!((page.total, page.matched), (5, 5));
        assert_eq!(page.garments, all[1..3]);
        let page = inspect_page(&file, "été winter", 1, 1, Some(&mut revision))?;
        assert_eq!(revision, digest);
        assert_eq!((page.total, page.matched), (5, 3));
        assert_eq!(page.garments, all[2..3]);
        assert_eq!(page.garments[0]["index"], 2);
        for (query, count) in [("", 5), ("winter", 3), ("absent", 0)] {
            let page = inspect_page(&file, query, usize::MAX, 50, None)?;
            assert_eq!(page.matched, count);
            assert!(page.garments.is_empty());
        }
        Ok(())
    }

    #[test]
    fn native_and_nested_catalogs_preserve_unused_names() -> Result<()> {
        for groups in [
            serde_json::json!([" Empty ", "EMPTY", "Other", " ", "bad\nname"]),
            serde_json::json!([
                {"Name":" Empty ","Drawables":[]},
                {"Name":"EMPTY","Drawables":[]},
                {"Name":"Other","Drawables":[]},
                {"Name":" ","Drawables":[]},
                {"Name":"bad\nname","Drawables":[]}
            ]),
        ] {
            let save: Save = serde_json::from_value(serde_json::json!({
                "Tags":[" Stage ","STAGE","Blue"," ","hides-hair","bad\ntag"],
                "Groups":groups,
                "Addons":[{"Name":"Addon only","Drawables":[]}]
            }))?;
            assert_eq!(
                save.catalogs(),
                (
                    vec![
                        "Stage".to_string(),
                        "Blue".to_string(),
                        "grzy hides-hair".to_string()
                    ],
                    vec!["Empty".to_string(), "Other".to_string()]
                )
            );
        }
        for value in [
            serde_json::json!({}),
            serde_json::json!({"Tags":null,"Groups":null}),
        ] {
            let save: Save = serde_json::from_value(value)?;
            assert_eq!(save.catalogs(), (Vec::new(), Vec::new()));
        }
        Ok(())
    }

    use super::*;
    use serde_json::json;

    #[test]
    fn recover_skips_broken_newer_versions_and_never_crosses_histories() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let versions = root.join("save-backups");
        fs::create_dir(&versions)?;
        fs::create_dir(root.join("project_assets"))?;
        fs::write(root.join("project_assets/top.ydd"), b"top")?;
        let good = versions.join("autosave.20261218-163000-123.json");
        fs::write(&good,json!({"Addons":[{"Name":"Pack","Drawables":[{"FilePath":"top.ydd","SexName":"female","TypeName":"jbib","Number":0}]}]}).to_string())?;
        fs::write(versions.join("autosave.20261219-163000-123.json"), "{")?;
        fs::write(
            versions.join("autosave.external.20261220-163000-123.json"),
            "{}",
        )?;
        fs::write(versions.join("autosave.notes.json"), "{}")?;
        assert_eq!(backups(root)?.len(), 3);
        let mut attempts = 0;
        let (chosen, p) = recover(root, false, |path| {
            attempts += 1;
            read(path, root, root, false).map(Some)
        })?
        .unwrap();
        assert_eq!(attempts, 2);
        assert_eq!(chosen, good);
        assert_eq!(p.items.len(), 1);
        assert!(recover(root, true, |path| read(path, root, root, false).map(Some)).is_err());
        assert!(recover(root, false, |_| Ok(None))?.is_none());
        Ok(())
    }

    #[test]
    fn managed_folder_resolves_nested_assets_and_detects_conflicting_saves() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        assert!(folder_save(root)?.is_none());
        fs::create_dir_all(root.join("project_assets/sub"))?;
        fs::write(root.join("project_assets/sub/top.ydd"), b"managed")?;
        fs::create_dir(root.join("sub"))?;
        fs::write(root.join("sub/top.ydd"), b"wrong")?;
        let save = root.join("autosave.json");
        let mut data = json!({"Groups":["Tops"],"Addons":[{"Name":"Test","Drawables":[{
            "FilePath":"sub/top.ydd","Group":"Tops","DisplayName":"Jacket","SexName":"female","TypeName":"jbib","Number":5
        }]}]});
        fs::write(&save, data.to_string())?;
        assert_eq!(folder_save(root)?, Some(save.clone()));
        for assets in [root.to_owned(), root.join("project_assets")] {
            let p = read(&save, &assets, root, false)?;
            assert_eq!(fs::read(&p.items[0].model)?, b"managed");
            assert_eq!(p.items[0].labels["en"], "Jacket");
        }
        data["Addons"][0]["Drawables"][0]["FilePath"] = json!("../sub/top.ydd");
        fs::write(&save, data.to_string())?;
        assert!(read(&save, root, root, false).is_err());
        fs::write(root.join("autosave.external.json"), "{}")?;
        assert!(folder_save(root).is_err());
        Ok(())
    }

    #[test]
    fn replacement_paths_are_local_and_targets_unique() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("assets");
        fs::create_dir(&root)?;
        let outside = dir.path().join("outside.png");
        fs::write(&outside, b"outside")?;
        let mut settings = json!({"EmbeddedTextures":{
            "Normal":{"OriginalName":"original","Details":{"Name":"renamed"},"ReplacementFilePath":"normal.dds"}
        }});
        let resolve = |value: &serde_json::Value| -> Result<_> {
            serde_json::from_value::<DrawableDetails>(value.clone())?.replacements(&root)
        };
        fs::write(root.join("normal.gif"), b"invalid")?;
        for path in [
            "../outside.png",
            outside.to_str().unwrap(),
            "missing.dds",
            "normal.gif",
            r"\\host\share\normal.jpg",
        ] {
            settings["EmbeddedTextures"]["Normal"]["ReplacementFilePath"] = json!(path);
            assert!(resolve(&settings).is_err(), "{path}");
        }
        for path in ["normal.DDS", "normal.png", "normal.jpg", "normal.jpeg"] {
            fs::write(root.join(path), b"image")?;
            settings["EmbeddedTextures"]["Normal"]["ReplacementFilePath"] = json!(path);
            assert_eq!(resolve(&settings)?["original"], root.join(path));
        }
        settings["EmbeddedTextures"]["Specular"] = json!({"OriginalName":"original"});
        assert!(resolve(&settings).is_err());
        settings["EmbeddedTextures"]["Normal"]["OriginalName"] = json!("");
        assert!(resolve(&settings).is_err());
        Ok(())
    }

    #[test]
    fn relocation_includes_embedded_replacements() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let old = dir.path().join("old");
        let root = dir.path().join("new");
        fs::create_dir(&root)?;
        fs::create_dir(root.join("models"))?;
        fs::write(root.join("models/body.ydd"), b"model")?;
        let save = dir.path().join("save.json");
        fs::write(
            &save,
            serde_json::to_vec(&json!({"Groups":[{"Name":"Set","Drawables":[{
                "TypeName":"hair","SexName":"male","Number":0,"FilePath":old.join("models/body.ydd"),
                "Details":{"EmbeddedTextures":{"Normal":{"OriginalName":"normal","ReplacementFilePath":old.join("images/normal.dds")}}}
            }]}]}))?,
        )?;
        let result = read_with_relocation(&save, &root, dir.path(), |base, chosen| {
            assert_eq!(chosen, root);
            assert_eq!(base, old);
            Ok(true)
        });
        let error = result.err().context("Missing replacement was accepted")?;
        assert!(format!("{error:#}").contains("Invalid replacement for normal"));
        Ok(())
    }

    #[test]
    fn embedded_dimensions_match_unique_enabled_entries() -> Result<()> {
        let mut settings = json!({"EmbeddedTextures":{
            "Specular":{"Details":{"Name":"spec"},"IsOptimizedDuringBuild":true,"OptimizeDetails":{"Width":512,"Height":1024}},
            "Normal":{"Details":{"Name":"normal"},"IsOptimizedDuringBuild":true,"OptimizeDetails":{"Width":1024,"Height":1024}}
        }});
        let parse =
            |value: &serde_json::Value| serde_json::from_value::<DrawableDetails>(value.clone());
        let entries = || Some(vec!["normal".into(), "spec".into()]);
        let details = parse(&settings)?;
        let size = |w, h| Encoding {
            dimensions: Some([w, h]),
            ..Default::default()
        };
        let spec_only = BTreeMap::from([("spec".to_string(), size(512, 1024))]);
        assert_eq!(
            details.embedded_encoding(entries),
            BTreeMap::from([
                ("normal".to_string(), size(1024, 1024)),
                ("spec".to_string(), size(512, 1024))
            ])
        );
        assert_eq!(
            details.embedded_encoding(|| Some(vec!["other".into(), "spec".into()])),
            spec_only
        );
        assert_eq!(
            details.embedded_encoding(|| Some(vec![
                "normal".into(),
                "normal".into(),
                "spec".into()
            ])),
            spec_only
        );
        let normal = &mut settings["EmbeddedTextures"]["Normal"];
        normal["OptimizeDetails"]["Height"] = json!(2048);
        assert_eq!(
            parse(&settings)?.embedded_encoding(entries),
            BTreeMap::from([
                ("normal".to_string(), size(1024, 2048)),
                ("spec".to_string(), size(512, 1024))
            ])
        );
        settings["EmbeddedTextures"]["Normal"]["IsOptimizedDuringBuild"] = json!(false);
        assert_eq!(parse(&settings)?.embedded_encoding(entries), spec_only);
        settings["EmbeddedTextures"]["Normal"]["IsOptimizedDuringBuild"] = json!(true);
        settings["EmbeddedTextures"]["Normal"]["ReplacementFilePath"] = json!("replacement.dds");
        assert_eq!(
            parse(&settings)?.embedded_encoding(entries)["normal"],
            size(1024, 2048)
        );
        settings["EmbeddedTextures"]["Normal"]["OriginalName"] = json!("spec");
        assert!(parse(&settings)?.embedded_encoding(entries).is_empty());
        Ok(())
    }

    #[test]
    fn encoding_is_independent_of_resize_and_other_fields() -> Result<()> {
        for (format, expected, count, levels) in [
            ("D3DFMT_ATI1", Some(Compression::Bc4), 3, Some(4)),
            ("D3DFMT_ATI2", Some(Compression::Bc5), 2, Some(3)),
            ("D3DFMT_DXT1", Some(Compression::Dxt1), 0, Some(1)),
            ("D3DFMT_DXT3", Some(Compression::Dxt3), 14, Some(15)),
            ("D3DFMT_DXT5", Some(Compression::Dxt5), 15, None),
            ("D3DFMT_A8R8G8B8", Some(Compression::Rgba), -1, None),
            ("unknown", None, 8, Some(9)),
        ] {
            assert_eq!(
                optimization_encoding(&json!({"Compression":format,"MipMapCount":count})),
                Some(Encoding {
                    compression: expected,
                    dimensions: None,
                    mip_levels: levels
                })
            );
        }
        assert_eq!(optimization_encoding(&json!({"MipMapCount":15})), None);
        let details: DrawableDetails = serde_json::from_value(json!({"EmbeddedTextures":{
            "Normal":{"OriginalName":"normal","IsOptimizedDuringBuild":true,"OptimizeDetails":{"Compression":"D3DFMT_DXT3"}},
            "Specular":{"OriginalName":"spec","IsOptimizedDuringBuild":true,"OptimizeDetails":{"MipMapCount":3}}
        }}))?;
        let result =
            details.embedded_encoding(|| Some(vec!["normal".into(), "spec".into(), "spec".into()]));
        assert_eq!(
            result,
            BTreeMap::from([(
                "normal".into(),
                Encoding {
                    compression: Some(Compression::Dxt3),
                    dimensions: None,
                    mip_levels: None
                }
            )])
        );

        Ok(())
    }

    #[test]
    fn selected_addon_keeps_original_collection() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(root.join("hair.ydd"), b"model")?;
        let path = root.join("pack.json");
        let row = json!({"TypeName":"hair","SexName":"female","Number":0,"FilePath":"hair.ydd","Group":"Caps"});
        let group = json!({"Name":"Addon","Drawables":[row]});
        fs::write(
            &path,
            serde_json::to_vec(&json!({"ProjectName":"City Pack","Addons":[group,group]}))?,
        )?;
        let rows = garment_rows(&path)?;
        assert_eq!(rows[0]["collection"], "city_pack_01");
        assert_eq!(rows[1]["collection"], "city_pack_02");
        let project = read_selected_with_relocation(
            &path,
            root,
            root,
            Some(crate::durty_picker::Selection::by_index(&[1])),
            |_| Ok(false),
            |_, _| Ok(false),
        )?
        .unwrap();
        assert_eq!(project.items[0].collection, "city_pack_02");
        assert_eq!(project.items[0].source_group, "Caps");
        Ok(())
    }

    #[test]
    fn drawable_tags_are_metadata_only() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(root.join("hair.ydd"), b"model")?;
        let mut row =
            json!({"TypeName":"hair","SexName":"female","Number":0,"FilePath":"hair.ydd"});
        let load = |value: &serde_json::Value| {
            serde_json::from_value::<Drawable>(value.clone())?.item(root, root, "Set")
        };
        assert!(load(&row)?.tags.is_empty());
        assert!(!load(&row)?.hide_texture_advice);
        row["IgnoreWarnings"] = json!(true);
        assert!(load(&row)?.hide_texture_advice);
        row["Tags"] = json!(null);
        assert!(load(&row)?.tags.is_empty());
        row["Tags"] = json!([
            "  Stage ",
            "STAGE",
            " ",
            "hides-hair",
            "High-Heels:4",
            "conditional-id:5",
            "grzy HIDES-HAIR",
            "Blue"
        ]);
        let item = load(&row)?;
        assert_eq!(
            item.tags,
            [
                "Stage",
                "grzy hides-hair",
                "grzy High-Heels:4",
                "grzy conditional-id:5",
                "Blue"
            ]
        );
        assert!(!item.hides_hair());
        assert_eq!(item.heel_height(), None);
        row["Tags"] = json!(["bad\ntag"]);
        assert!(load(&row).is_err());
        Ok(())
    }

    #[test]
    fn overlapping_selected_flags_preserve_all_bits() -> Result<()> {
        let dir = tempfile::tempdir()?;
        fs::write(dir.path().join("top.ydd"), b"model")?;
        let row: Drawable = serde_json::from_value(json!({
            "FilePath":"top.ydd", "TypeName":"jbib", "SexName":"female", "Number":0,
            "SelectedFlags":[
                {"Value":3,"IsSelected":true},
                {"Value":1,"IsSelected":true},
                {"Value":8,"IsSelected":false}
            ]
        }))?;
        let item = row.item(dir.path(), dir.path(), "")?;
        assert_eq!(item.behavior.flags, 3);
        Ok(())
    }
    #[test]
    fn linked_save_retains_group_order_variations_and_metadata() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        for name in ["shoe.ydd", "a.ytd", "b.ytd", "physics.yld", "fp.ydd"] {
            fs::write(root.join(name), b"example")?;
        }
        let row = json!({"Name":"Heel","Audio":"shoe_high_heels","SelectedFlags":[{"Value":1,"IsSelected":true},{"Value":4,"IsSelected":false},{"Value":512,"IsSelected":true}],"TypeName":"feet","SexName":"female","Number":4,"FilePath":root.join("shoe.ydd"),
            "HasSkin":true,"EnableKeepPreview":true,"FirstPersonPath":"fp.ydd","ClothPhysicsPath":"physics.yld",
            "EnableHighHeels":true,"HighHeelsValue":-1.25,"Textures":[{"Number":1,"FilePath":"b.ytd","IsOptimizedDuringBuild":true,"OptimizeDetails":{"Width":512,"Height":1024,"Compression":"D3DFMT_DXT5"}},{"Number":0,"FilePath":"a.ytd","IsOptimizedDuringBuild":true,"OptimizeDetails":{"MipMapCount":4}}]});
        let save = root.join("save.json");
        fs::write(
            &save,
            serde_json::to_vec(
                &json!({"Groups":[{"Name":"First","Drawables":[row]}],"Addons":[{"Name":"Second","Drawables":[row]}]}),
            )?,
        )?;
        let p = read(&save, root, root, false)?;
        assert!(p.addon && p.female);
        assert_eq!(p.items.len(), 2);
        assert_eq!(p.items[1].source_group, "Second");
        let item = &p.items[0];
        assert_eq!(item.source_group, "First");
        assert_eq!(item.keep_preview, Some(0));
        assert_eq!(item.labels["en"], "Heel");
        assert_eq!(item.behavior.flags, 513);
        assert_eq!(item.behavior.sound(), "shoe_high_heels");
        assert_eq!(item.index, 4);
        assert!(item.build_ytd_limits.is_empty());
        assert_eq!(
            item.build_ytd_encoding,
            BTreeMap::from([
                (
                    0,
                    Encoding {
                        compression: None,
                        dimensions: None,
                        mip_levels: Some(5)
                    }
                ),
                (
                    1,
                    Encoding {
                        compression: Some(Compression::Dxt5),
                        dimensions: Some([512, 1024]),
                        mip_levels: None
                    }
                ),
            ])
        );
        assert_eq!(item.suffix, "r");
        assert_eq!(item.heel_height(), Some(-1.25));
        assert!(item.alternates[0].ends_with("fp.ydd"));
        assert!(item.physics.as_ref().unwrap().ends_with("physics.yld"));
        assert!(item.textures[0].ends_with("a.ytd") && item.textures[1].ends_with("b.ytd"));
        Ok(())
    }

    #[test]
    fn only_supported_enabled_variation_dimensions_are_migrated() -> Result<()> {
        for (file, enabled, width, height, expected) in [
            ("a.YTD", true, 512, 256, Some([512, 256])),
            ("b.ytd", true, 1024, 2048, Some([1024, 2048])),
            ("c.ytd", false, 512, 512, None),
            ("d.ytd", true, 4096, 1, Some([4096, 1])),
            ("g.ytd", true, 4097, 512, None),
            ("e.ytd", true, 0, 1024, None),
            ("f.png", true, 512, 512, Some([512, 512])),
        ] {
            let t: Texture = serde_json::from_value(
                json!({"FilePath":file,"IsOptimizedDuringBuild":enabled,
                "OptimizeDetails":{"Width":width,"Height":height,"Compression":"DXT5","MipMapCount":4}}),
            )?;
            assert_eq!(
                t.optimization()
                    .and_then(optimization_encoding)
                    .and_then(|e| e.dimensions),
                expected
            );
        }
        Ok(())
    }

    #[test]
    fn relocate_preserves_tree_and_requires_consent() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let old = dir.path().join("offline");
        let root = dir.path().join("new");
        fs::create_dir_all(root.join("models"))?;
        fs::create_dir_all(root.join("textures"))?;
        fs::write(root.join("models/body.ydd"), b"model")?;
        fs::write(root.join("body.ytd"), b"wrong")?;
        let save = dir.path().join("save.json");
        let json = serde_json::to_vec(&json!({"Addons":[{"Name":"A","Drawables":[{
            "TypeName":"jbib","SexName":"male","Number":0,"FilePath":old.join("models/body.ydd"),
            "Textures":[{"FilePath":old.join("textures/body.ytd")}]}]}]}))?;
        fs::write(&save, &json)?;
        assert!(
            read_with_relocation(&save, &root, &root, |base, chosen| {
                assert_eq!(chosen, root);
                assert_eq!(base, old);
                Ok(false)
            })?
            .is_none()
        );
        assert!(read(&save, &root, &root, true).is_err());
        fs::write(root.join("textures/body.ytd"), b"right")?;
        assert!(read(&save, &root, &root, false).is_err());
        let p = read(&save, &root, &root, true)?;
        assert_eq!(fs::read(&p.items[0].textures[0])?, b"right");
        assert_eq!(fs::read(save)?, json);
        assert!(!old.exists());
        Ok(())
    }

    #[test]
    fn moved_resource_accepts_resource_or_stream_root_without_crossing_collections() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let old = dir.path().join("old/stream/collection/hair");
        let root = dir.path().join("new");
        let actual = root.join("stream/collection/hair");
        fs::create_dir_all(&actual)?;
        fs::write(actual.join("style.ydd"), b"right")?;
        fs::write(actual.join("style.ytd"), b"diffuse")?;
        let save = dir.path().join("save.json");
        fs::write(
            &save,
            serde_json::to_vec(&json!({"Addons":[{"Name":"Fit","Drawables":[
          {"TypeName":"hair","SexName":"male","Number":0,"FilePath":old.join("style.ydd"),
           "Textures":[{"FilePath":old.join("style.ytd")}]}]}]}))?,
        )?;
        for selected in [&root, &root.join("stream"), &actual] {
            let project =
                read_with_relocation(&save, selected, dir.path(), |original, resolved| {
                    assert_eq!(original, old);
                    assert_eq!(resolved, actual);
                    Ok(true)
                })?
                .unwrap();
            assert_eq!(fs::read(&project.items[0].model)?, b"right");
        }
        fs::create_dir(root.join("hair"))?;
        fs::write(root.join("hair/style.ydd"), b"wrong")?;
        assert!(read(&save, &root, dir.path(), true).is_err());
        Ok(())
    }

    #[test]
    fn relocation_rejects_matching_assets_at_both_root_and_saved_suffix() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let old = dir.path().join("old/stream/collection");
        let root = dir.path().join("new");
        let nested = root.join("stream/collection");
        fs::create_dir_all(&nested)?;
        for file in ["top.ydd", "top.ytd"] {
            fs::write(root.join(file), b"loose")?;
            fs::write(nested.join(file), b"collection")?;
        }
        let save = dir.path().join("save.json");
        fs::write(
            &save,
            serde_json::to_vec(&json!({"Addons":[{"Name":"Fit","Drawables":[{
                "TypeName":"jbib","SexName":"male","Number":0,"FilePath":old.join("top.ydd"),
                "Textures":[{"FilePath":old.join("top.ytd")}]
            }]}]}))?,
        )?;
        let error = read_with_relocation(&save, &root, dir.path(), |_, _| {
            panic!("Ambiguous relocation reached confirmation")
        })
        .err()
        .context("Ambiguous relocation was accepted")?;
        assert!(error.to_string().contains("Several folders match"));
        let project = read(&save, &nested, dir.path(), true)?;
        assert_eq!(fs::read(&project.items[0].model)?, b"collection");
        assert_eq!(fs::read(&project.items[0].textures[0])?, b"collection");
        Ok(())
    }

    #[test]
    fn keep_preview_skips_leading_reserved_variations() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(root.join("model.ydd"), b"fixture")?;
        let png = root.join("c.png");
        image::RgbaImage::from_pixel(8, 8, image::Rgba([255; 4])).save(&png)?;
        crate::texture::write_clothing_ytd(&png, "jbib_diff_000_a_uni", &root.join("c.ytd"))?;
        let row: Drawable = serde_json::from_value(json!({
            "TypeName":"jbib","SexName":"male","Number":0,"FilePath":"model.ydd",
            "EnableKeepPreview":true,"Textures":[{"TxtNumber":2,"FilePath":"c.ytd"}]
        }))?;
        let item = row.item(root, root, "group")?;
        assert_eq!(item.reserved_textures, [0, 1].into_iter().collect());
        assert_eq!(item.keep_preview, Some(2));
        assert!(item.textures[2].ends_with("c.ytd"));
        Ok(())
    }

    #[test]
    fn variation_letters_follow_txt_number_not_drawable_number() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        for name in ["a.ytd", "b.ytd", "model.ydd"] {
            fs::write(root.join(name), b"fixture")?;
        }
        let mut row = json!({"TypeName":"jbib","SexName":"male","Number":7,"FilePath":"model.ydd",
            "Textures":[{"Number":7,"TxtNumber":1,"FilePath":"b.ytd","IsOptimizedDuringBuild":true,"OptimizeDetails":{"Width":512,"Height":512}},{"Number":7,"TxtNumber":0,"FilePath":"a.ytd"}]});
        let read = |r| serde_json::from_value::<Drawable>(r)?.item(root, root, "group");
        row["Textures"][0]["DisplayName"] = json!("Indigo");
        row["Textures"][1]["DisplayName"] = json!("Été");
        let item = read(row.clone())?;
        assert_eq!(item.texture_label(0), Some("Été"));
        assert_eq!(item.texture_label(1), Some("Indigo"));
        assert!(item.textures[0].ends_with("a.ytd"));
        assert!(item.textures[1].ends_with("b.ytd"));
        assert!(item.build_ytd_encoding.contains_key(&1));
        for invalid in [json!(0), json!(null), json!(9999999)] {
            row["Textures"][0]["TxtNumber"] = invalid;
            assert!(read(row.clone()).is_err());
        }
        Ok(())
    }

    #[test]
    fn reservations_ignore_external_paths_and_require_matching_templates() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut save: Save = serde_json::from_value(json!({"Addons":[{"Name":"A","Drawables":[
            {"FilePath":"Z:/missing/reservedDrawable.ydd","TypeName":"head","IsProp":true,"SexName":"male","Number":3,"Textures":[{"FilePath":"Z:/missing/reservedTexture.ytd"}]},
            {"FilePath":"unused.ydd","IsReserved":true,"TypeName":"head","IsProp":true,"SexName":"male","Number":4}
        ]}]}))?;
        assert_eq!(save.paths().count(), 0);
        let mut rows = save.addons.remove(0).drawables;
        let mut encrypted = rows.pop().unwrap();
        encrypted.is_encrypted = true;
        assert!(encrypted.item(dir.path(), dir.path(), "A").is_err());
        let blank = rows.pop().unwrap().item(dir.path(), dir.path(), "A")?;
        assert_eq!(blank.slot, "p_head");
        assert!(blank.reserved_drawable);
        assert_eq!(blank.index, 3);
        let path = dir.path().join("project.json");
        fs::write(
            &path,
            serde_json::to_vec(
                &json!({"Addons":[{"Name":"A","Drawables":[{"FilePath":"reservedDrawable.ydd","TypeName":"jbib","SexName":"female","Number":0}]}]}),
            )?,
        )?;
        assert!(
            read(&path, dir.path(), dir.path(), false)
                .err()
                .unwrap()
                .to_string()
                .contains("needs a real model")
        );
        Ok(())
    }

    #[test]
    fn reject_unsafe_assets_and_partial_imports() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("assets");
        fs::create_dir(&root)?;
        fs::write(dir.path().join("outside.ydd"), b"outside")?;
        fs::write(root.join("bad.txt"), b"wrong")?;
        for name in [
            "../outside.ydd",
            r"\\host\share\file.ydd",
            r"\\?\C:\file.ydd",
            "missing.ydd",
            "bad.txt",
            "NUL.ydd",
            "model:stream.ydd",
            dir.path().join("outside.ydd").to_str().unwrap(),
        ] {
            assert!(asset(&root, name, &["ydd"]).is_err(), "{name}");
        }
        let save = dir.path().join("save.json");
        fs::write(root.join("model.ydd"), b"valid")?;
        fs::write(
            &save,
            serde_json::to_vec(
                &json!({"Groups":[{"Name":"First","Drawables":[{"TypeName":"hair","SexName":"male","Number":0,"FilePath":"model.ydd","Textures":[{"FilePath":"missing.ytd"}]}]}]}),
            )?,
        )?;
        assert!(read(&save, &root, &root, false).is_err());
        Ok(())
    }
}
