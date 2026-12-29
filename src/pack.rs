use anyhow::{Context, Result, ensure};
use flate2::write::DeflateEncoder;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

pub mod audio;
pub(crate) mod clothing_info;
pub mod flags;
pub(crate) mod shop;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Behavior {
    pub audio: Option<Box<str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_durty_audio: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secondary_audio: Option<u32>,
    pub flags: u32,
    pub render: u32,
}
impl Behavior {
    pub fn sound(&self) -> &str {
        self.audio.as_deref().unwrap_or("none")
    }
    pub fn set_secondary_sound(&mut self, slot: &str, name: &str) -> Result<()> {
        ensure!(
            !slot.starts_with("p_") && audio::presets(slot).contains(&name),
            "Secondary sound is unavailable for {slot}"
        );
        self.secondary_audio = (name != "none").then(|| hash(name));
        Ok(())
    }
    pub fn secondary_sound(&self) -> String {
        self.secondary_audio
            .map(|id| Self::from_ymt(id, None, 0, 0).sound().to_owned())
            .unwrap_or_else(|| "none".into())
    }
    pub(crate) fn from_ymt(audio_id: u32, secondary: Option<u32>, flags: u32, render: u32) -> Self {
        static SOUNDS: std::sync::LazyLock<std::collections::HashMap<u32, &'static str>> =
            std::sync::LazyLock::new(|| {
                SLOTS
                    .iter()
                    .flat_map(|slot| audio::presets(slot))
                    .map(|&name| (hash(name), name))
                    .collect()
            });
        let audio = match SOUNDS.get(&audio_id).copied() {
            Some("none") => None,
            Some(name) => Some(name.into()),
            None => Some(format!("hash_{audio_id:08X}").into_boxed_str()),
        };
        Self {
            audio,
            pending_durty_audio: None,
            secondary_audio: secondary.filter(|id| *id != hash("none")),
            flags,
            render,
        }
    }
    fn sound_id(&self) -> u32 {
        let name = self.sound();
        name.strip_prefix("hash_")
            .filter(|hex| hex.len() == 8)
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .unwrap_or_else(|| hash(name))
    }
    fn empty(&self) -> bool {
        *self == Self::default()
    }
}

pub(crate) const SLOTS: [&str; 25] = [
    "head",
    "berd",
    "hair",
    "uppr",
    "lowr",
    "hand",
    "feet",
    "teef",
    "accs",
    "task",
    "decl",
    "jbib",
    "p_head",
    "p_eyes",
    "p_ears",
    "p_mouth",
    "p_lhand",
    "p_rhand",
    "p_lwrist",
    "p_rwrist",
    "p_hip",
    "p_lfoot",
    "p_rfoot",
    "p_ph_l_hand",
    "p_ph_r_hand",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Compression {
    AutoAlpha,
    Dxt1,
    Dxt3,
    Dxt5,
    Rgba,
    Bc4,
    Bc5,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Encoding {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dimensions: Option<[u32; 2]>,
    pub compression: Option<Compression>,
    pub mip_levels: Option<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AlternateLimits {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<u32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub entries: BTreeMap<String, u32>,
}

impl AlternateLimits {
    pub fn is_empty(&self) -> bool {
        self.model.is_none() && self.entries.is_empty()
    }
    fn valid(&self) -> bool {
        self.model
            .iter()
            .chain(self.entries.values())
            .all(|&n| matches!(n, 512 | 1024 | 2048))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// Original saved-look asset digest to verified optimised digest, scoped to this row.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) outfit_replacements: BTreeMap<String, String>,
    /// Original model identity for build-only Keep slot reservations.
    #[serde(skip)]
    pub(crate) keep_slot_source: Option<PathBuf>,
    #[serde(skip)]
    pub(crate) omitted_metadata: std::collections::BTreeSet<crate::project::MetadataRule>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub build_alternate_limits: BTreeMap<usize, AlternateLimits>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_preview: Option<usize>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub reserved_textures: std::collections::BTreeSet<usize>,
    /// Missing source letters occupy editor slots but do not replace game textures.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub texture_gaps: std::collections::BTreeSet<usize>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub shop_entries: BTreeMap<usize, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub texture_labels: BTreeMap<usize, String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reserved_drawable: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hide_texture_advice: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub build_ytd_encoding: BTreeMap<usize, Encoding>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub build_embedded_encoding: BTreeMap<String, Encoding>,
    /// Zero-based indices into alternates. Each dictionary has its own texture names.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub build_alternate_encoding: BTreeMap<usize, BTreeMap<String, Encoding>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_ydd_limit: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto_compress: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_map_limits: Option<[u32; 3]>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub build_embedded_limits: BTreeMap<String, u32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub build_ytd_limits: BTreeMap<usize, u32>,
    #[serde(default, skip_serializing_if = "Behavior::empty")]
    pub behavior: Behavior,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub durty_options: Option<Box<crate::dct::ImportedOptions>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub durty_origin: Option<Box<crate::dct::Origin>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub labels: crate::catalog::Labels,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub source_group: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub collection: String,
    #[serde(default)]
    pub alternates: Vec<String>,
    /// None retains the original automatic first alternate. Zero disables the registration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_person_alt: Option<u8>,
    pub gender: String,
    pub slot: String,
    pub index: u32,
    pub model: String,
    pub textures: Vec<String>,
    pub suffix: String,
    pub physics: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_person_mask: Option<FirstPersonMask>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub equip_blink: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub equip_effects: Option<Box<EquipEffects>>,
}

impl Item {
    pub(crate) fn default_variation(&self) -> usize {
        (0..self.textures.len())
            .find(|i| !self.reserved_textures.contains(i))
            .unwrap_or(0)
    }

    pub(crate) fn preview_texture(&self) -> Option<&String> {
        self.textures.get(self.default_variation())
    }

    fn export_encoding(&self, mut setting: Encoding) -> Encoding {
        if self.auto_compress && setting.compression.is_none() {
            setting.compression = Some(Compression::AutoAlpha);
        }
        setting
    }

    pub fn texture_label(&self, index: usize) -> Option<&str> {
        if index >= self.textures.len()
            || self.reserved_drawable
            || self.reserved_textures.contains(&index)
        {
            return None;
        }
        self.texture_labels
            .get(&index)
            .map(String::as_str)
            .or_else(|| {
                self.durty_origin
                    .as_ref()?
                    .textures
                    .iter()
                    .find(|(pos, _)| *pos as usize == index)
                    .map(|(_, s)| s.as_str())
            })
            .filter(|name| !name.is_empty())
    }
    pub fn set_texture_label(&mut self, index: usize, name: &str) -> Result<()> {
        ensure!(
            index < self.textures.len()
                && !self.reserved_drawable
                && !self.reserved_textures.contains(&index),
            "Select a filled texture first."
        );
        ensure!(
            name.len() <= 512 && !name.chars().any(char::is_control),
            "Use one line up to 512 UTF-8 bytes."
        );
        let name = name.trim();
        if name.is_empty() && self.durty_origin.is_none() {
            self.texture_labels.remove(&index);
        } else {
            self.texture_labels.insert(index, name.into());
        }
        Ok(())
    }
    // Freeze positional source names before reordering. Empty entries prevent
    // an unnamed variation from inheriting the previous occupant's name.
    fn freeze_texture_labels(&mut self) {
        let Some(origin) = &self.durty_origin else {
            return;
        };
        // Preserve explicit edits and the first source name at each position.
        for (position, name) in &origin.textures {
            let index = *position as usize;
            if index < self.textures.len() {
                self.texture_labels
                    .entry(index)
                    .or_insert_with(|| name.clone());
            }
        }
        for index in 0..self.textures.len() {
            let label = self.texture_labels.entry(index).or_default();
            if self.reserved_drawable || self.reserved_textures.contains(&index) {
                *label = String::new();
            }
        }
    }
    pub fn first_person_index(&self) -> u8 {
        self.first_person_alt
            .unwrap_or(u8::from(!self.alternates.is_empty()))
    }

    pub fn reservation(&self, dir: &Path, index: u32) -> Result<Self> {
        ensure!(
            SLOTS.contains(&self.slot.as_str()),
            "Invalid reservation slot"
        );
        let dest = dir.join(format!(
            "reserved_{}_{index:03}_{}.ydd",
            self.slot,
            uuid::Uuid::new_v4()
        ));
        crate::preview::reserve_drawable(Path::new(&self.model), &dest)?;
        Ok(Self {
            reserved_drawable: true,
            collection: self.collection.clone(),
            slot: self.slot.clone(),
            gender: self.gender.clone(),
            suffix: self.suffix.clone(),
            index,
            model: dest
                .to_str()
                .context("Invalid reservation path")?
                .to_owned(),
            ..Default::default()
        })
    }
    pub fn heel_height(&self) -> Option<f32> {
        (self.slot == "feet")
            .then(|| {
                self.expression_amount("high-heels", 1.0, -3.0, 3.0)
                    .ok()
                    .flatten()
            })
            .flatten()
    }

    pub fn set_heel_height(&mut self, amount: Option<f32>) -> Result<()> {
        ensure!(self.slot == "feet", "Heel height applies to footwear");
        self.set_expression_amount("high-heels", amount, -3.0, 3.0)
    }

    pub fn hair_scale(&self) -> Option<f32> {
        (self.slot == "p_head")
            .then(|| {
                self.expression_amount("hair-scale", 0.5, -1.0, 1.0)
                    .ok()
                    .flatten()
            })
            .flatten()
    }

    pub fn set_hair_scale(&mut self, amount: Option<f32>) -> Result<()> {
        ensure!(self.slot == "p_head", "Hair scale applies to head props");
        self.set_expression_amount("hair-scale", amount, -1.0, 1.0)
    }

    pub fn hides_hair(&self) -> bool {
        self.slot == "berd"
            && self
                .tags
                .iter()
                .any(|tag| tag.eq_ignore_ascii_case("hides-hair"))
    }

    pub fn set_hides_hair(&mut self, enabled: bool) {
        self.tags
            .retain(|tag| !tag.eq_ignore_ascii_case("hides-hair"));
        if enabled && self.slot == "berd" {
            self.tags.push("hides-hair".into());
        }
    }

    fn expression_amount(
        &self,
        key: &str,
        default: f32,
        min: f32,
        max: f32,
    ) -> Result<Option<f32>> {
        let mut amount = None;
        for tag in &self.tags {
            let parsed = if tag.eq_ignore_ascii_case(key) {
                default
            } else if let Some((prefix, value)) = tag.split_once(':')
                && prefix.eq_ignore_ascii_case(key)
            {
                value
                    .parse::<f32>()
                    .with_context(|| format!("Invalid {key} amount in {tag}"))?
            } else {
                continue;
            };
            ensure!(
                (min..=max).contains(&parsed),
                "{key} amount must be between {min} and {max}"
            );
            ensure!(amount.replace(parsed).is_none(), "Multiple {key} settings");
        }
        Ok(amount)
    }

    fn set_expression_amount(
        &mut self,
        key: &str,
        amount: Option<f32>,
        min: f32,
        max: f32,
    ) -> Result<()> {
        if let Some(amount) = amount {
            ensure!(
                (min..=max).contains(&amount),
                "{key} amount must be between {min} and {max}"
            );
        }
        self.tags.retain(|tag| {
            !tag.split_once(':')
                .map_or(tag.as_str(), |(prefix, _)| prefix)
                .eq_ignore_ascii_case(key)
        });
        if let Some(amount) = amount {
            self.tags.push(format!("{key}:{amount}"));
        }
        Ok(())
    }
}

#[cfg(test)]
pub fn scan(path: &Path, gender: &str) -> Result<Vec<Item>> {
    Ok(scan_paths(&[path.to_owned()], gender)?.0)
}

#[cfg(test)]
mod scan;

pub fn scan_paths(paths: &[PathBuf], gender: &str) -> Result<(Vec<Item>, Vec<String>)> {
    scan_with_artwork(paths, gender, None, None)
}
// Only explicit artwork imports provide a directory for converting loose images.
type MakeupScan<'a> = (&'a mut BTreeMap<String, String>, Option<&'a Path>);
pub(crate) fn scan_with_artwork(
    paths: &[PathBuf],
    gender: &str,
    artwork: Option<(&Path, &mut crate::tattoo::Recovered)>,
    makeup: Option<MakeupScan<'_>>,
) -> Result<(Vec<Item>, Vec<String>)> {
    scan_import(paths, gender, artwork, makeup, None)
}

pub(super) fn prefix_gender(prefix: &str) -> Option<&'static str> {
    match prefix.get(..5)? {
        head if head.eq_ignore_ascii_case("mp_f_") => Some("female"),
        head if head.eq_ignore_ascii_case("mp_m_") => Some("male"),
        _ => None,
    }
}

pub(super) fn folder_gender(folder: &Path) -> Option<&'static str> {
    folder
        .ancestors()
        .filter_map(|a| a.file_name()?.to_str())
        .map(str::to_ascii_lowercase)
        .find_map(|s| {
            if s.starts_with("mp_f_freemode_01") || s.starts_with("mp_m_freemode_01") {
                return prefix_gender(&s);
            }
            let name = s
                .strip_suffix(".rpf")
                .or_else(|| s.strip_suffix(".zip"))
                .unwrap_or(&s);
            let mut female = matches!(name, "f" | "mp_f");
            let mut male = matches!(name, "m" | "mp_m");
            for word in name.split(|c: char| !c.is_ascii_alphanumeric()) {
                female |= matches!(word, "female" | "females" | "women");
                male |= matches!(word, "male" | "males" | "men");
            }
            match (female, male) {
                (true, false) => Some("female"),
                (false, true) => Some("male"),
                _ => None,
            }
        })
}

pub(crate) fn scan_import(
    paths: &[PathBuf],
    gender: &str,
    mut artwork: Option<(&Path, &mut crate::tattoo::Recovered)>,
    mut makeup: Option<MakeupScan<'_>>,
    replacement_scratch: Option<&Path>,
) -> Result<(Vec<Item>, Vec<String>)> {
    ensure!(matches!(gender, "male" | "female"), "Choose male or female");
    let mut groups = BTreeMap::new();
    let mut warnings = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut scanned = 0;
    let mut resources = BTreeMap::<PathBuf, Vec<usize>>::new();
    let mut last_folder = PathBuf::new();
    let mut inferred = None;
    for path in paths {
        crate::progress::checkpoint()?;
        let root = std::path::absolute(path)?;
        let makeup_base = if makeup.is_some() {
            let base = crate::extras::makeup_base(&root);
            ensure!(!base.is_symlink(), "Choose a local makeup folder");
            Some(base)
        } else {
            None
        };
        for entry in WalkDir::new(&root)
            .sort_by_file_name()
            .into_iter()
            .filter_entry(crate::project::source_entry)
        {
            crate::progress::checkpoint()?;
            let entry = entry?;
            let file = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if file.starts_with("mp_fm_faov_")
                && let Some((files, generated)) = &mut makeup
                && makeup_base
                    .as_ref()
                    .is_some_and(|base| entry.path().starts_with(base))
                && crate::extras::collect_makeup_entry(&entry, &file, files, *generated)?
            {
                continue;
            }
            if !entry.file_type().is_file() {
                continue;
            }
            scanned += 1;
            if scanned == 1 || scanned % 128 == 0 {
                crate::progress::report(format_args!(
                    "Scanning file {scanned} · {}",
                    entry.file_name().to_string_lossy()
                ));
            }
            if matches!(file.as_str(), "fxmanifest.lua" | "__resource.lua") {
                if entry.depth() > 0
                    && let Some(parent) = entry.path().parent()
                    && parent.join("stream").is_dir()
                {
                    resources.entry(parent.to_owned()).or_default();
                }
                continue;
            }
            let (stem, ext) = file.rsplit_once('.').unwrap_or(("", ""));
            if !matches!(ext, "ydd" | "ytd" | "yld") {
                // Warn about explicit selections, not unrelated files found in a folder.
                if entry.depth() == 0 {
                    let help = if matches!(ext, "png" | "jpg" | "jpeg" | "dds") {
                        "Select a garment and add images separately with Add texture."
                    } else {
                        "Choose YDD models, YTD textures or YLD physics."
                    };
                    warnings.push(format!("Skipped {}. {help}", entry.path().display()));
                }
                continue;
            }
            // WalkDir starts at the absolute root above.
            let absolute = entry.into_path();
            // One WalkDir never yields the same absolute path twice. Only
            // overlapping roots need a second copy of every asset path.
            if paths.len() > 1 && !seen.insert(absolute.clone()) {
                continue;
            }
            let unsupported = || format!("Unsupported clothing name: {}", absolute.display());
            let (prefix, base) = stem.rsplit_once('^').unwrap_or(("", stem));
            let Some((slot, tail)) = SLOTS
                .iter()
                .find_map(|&s| Some((s, base.strip_prefix(s)?.strip_prefix('_')?)))
            else {
                warnings.push(unsupported());
                continue;
            };
            let mut parts = tail.strip_prefix("diff_").unwrap_or(tail).split('_');
            let Some(index) = parts.next().and_then(|x| x.parse::<u32>().ok()) else {
                warnings.push(unsupported());
                continue;
            };
            let mut suffix = parts.next().unwrap_or("");
            let mut alt = parts.next();
            // Prop filenames have no _u or _r suffix, so the alternate follows
            // the drawable index directly.
            if ext == "ydd"
                && slot.starts_with("p_")
                && alt.is_none()
                && suffix
                    .bytes()
                    .next()
                    .is_some_and(|byte| byte.is_ascii_digit())
            {
                alt = Some(suffix);
                suffix = "";
            }
            let alternate = alt
                .and_then(|value| value.parse::<u8>().ok())
                .filter(|&value| value > 0);
            if ext != "ytd"
                && (!matches!(suffix, "" | "r" | "u")
                    || parts.next().is_some()
                    || alt.is_some() && (ext != "ydd" || alternate.is_none()))
            {
                warnings.push(unsupported());
                continue;
            }
            let folder = absolute.parent().context("Missing parent")?;
            let sex = prefix_gender(prefix).unwrap_or_else(|| {
                if last_folder != folder {
                    inferred = folder_gender(folder);
                    last_folder = folder.to_owned();
                }
                inferred.unwrap_or(gender)
            });
            let key = (
                sex.to_owned(),
                slot,
                prefix.to_owned(),
                index,
                folder.to_owned(),
            );
            let (item, alternates, textures) = groups.entry(key).or_insert_with(|| {
                let relative = folder
                    .strip_prefix(&root)
                    .ok()
                    .filter(|p| !p.as_os_str().is_empty());
                let source = relative
                    .or_else(|| folder.file_name().map(Path::new))
                    .unwrap_or(folder)
                    .to_string_lossy()
                    .replace('\\', "/");
                (
                    Item {
                        source_group: if prefix.is_empty() {
                            source
                        } else {
                            format!("{source}/{prefix}")
                        },
                        gender: sex.into(),
                        slot: slot.into(),
                        index,
                        ..Default::default()
                    },
                    BTreeMap::new(),
                    Vec::new(),
                )
            });
            let p = absolute.to_string_lossy().into_owned();
            match ext {
                "ydd" if alternate.is_some() => {
                    ensure!(
                        alternates.insert(alternate.unwrap(), p).is_none(),
                        "Ambiguous alternate {file}"
                    );
                }
                "ydd" => {
                    ensure!(item.model.is_empty(), "Ambiguous drawable {file}");
                    item.model = p;
                    item.suffix = if suffix == "r" { "r" } else { "u" }.into()
                }
                "ytd" => {
                    // The extended variations follow z, even for prop names
                    // without a skin suffix. Keep filename order within each range.
                    textures.push((matches!(suffix, "aa" | "ab"), file, p));
                }
                _ => {
                    ensure!(item.physics.is_none(), "Ambiguous physics {file}");
                    item.physics = Some(p)
                }
            }
        }
    }
    let mut items = Vec::new();
    let total = groups.len();
    for (position, (mut i, alternates, mut textures)) in groups.into_values().enumerate() {
        crate::progress::checkpoint()?;
        if position % 256 == 0 {
            crate::progress::report(format_args!("Matching garment {} of {total}", position + 1));
        }
        textures.sort_unstable();
        i.textures = textures.into_iter().map(|(_, _, path)| path).collect();
        if i.model.is_empty() {
            for p in i
                .textures
                .iter()
                .chain(alternates.values())
                .chain(&i.physics)
            {
                warnings.push(format!("Missing matching drawable for {p}"));
            }
        } else {
            for (index, (number, path)) in alternates.into_iter().enumerate() {
                ensure!(
                    usize::from(number) == index + 1,
                    "Missing alternate {} for {} before alternate {number}",
                    index + 1,
                    i.model
                );
                i.alternates.push(path);
            }
            if i.textures.is_empty() {
                warnings.push(format!("No matching texture for {}", i.model));
            }
            items.push(i);
        }
    }
    if !resources.is_empty() {
        let single = paths.len() == 1
            && resources.len() == 1
            && resources.contains_key(&std::path::absolute(&paths[0])?);
        if !single {
            for (n, item) in items.iter().enumerate() {
                if let Some(root) = Path::new(&item.model)
                    .ancestors()
                    .skip(1)
                    .find(|root| resources.contains_key(*root))
                {
                    resources.get_mut(root).unwrap().push(n);
                }
            }
        }
        // Explicit replacements also need the original letters, even when
        // tattoo recovery is disabled. Loose files keep their scan order.
        let texture_scratch = replacement_scratch.or_else(|| artwork.as_ref().map(|(dir, _)| *dir));
        for (root, indices) in resources {
            crate::progress::checkpoint()?;
            if !single && indices.is_empty() && artwork.is_none() {
                continue;
            }
            let mut resource = crate::project::Project {
                addon: true,
                items: if single {
                    std::mem::take(&mut items)
                } else {
                    indices
                        .iter()
                        .map(|&n| std::mem::take(&mut items[n]))
                        .collect()
                },
                ..Default::default()
            };
            let start = warnings.len();
            if let Some(scratch) = texture_scratch {
                for item in &mut resource.items {
                    crate::progress::checkpoint()?;
                    restore_texture_letters(item, scratch, &mut warnings)?;
                }
            }
            let first_design = artwork.as_ref().map_or(0, |(_, ink)| ink.designs.len());
            if let Err(error) = recover::apply(
                &root,
                &mut resource.items,
                &mut warnings,
                artwork.as_mut().map(|(dir, ink)| (*dir, &mut ink.designs)),
            ) {
                warnings.push(format!(
                    "Imported clothing files without resource metadata: {error:#}"
                ));
            }
            if let Some((_, ink)) = artwork.as_mut() {
                ink.finish_resource(first_design, &root, &mut warnings);
            }
            // A project has one default collection per gender. Materialize each
            // resource's own defaults before combining it with its siblings.
            if !single {
                resource.recover_layout(&root, &mut warnings);
                let male = resource.layout().collection("", "male", 0);
                let female = resource.layout().collection("", "female", 0);
                for item in &mut resource.items {
                    if item.collection.is_empty() {
                        item.collection.clone_from(if item.gender == "female" {
                            &female
                        } else {
                            &male
                        });
                    }
                }
                for warning in &mut warnings[start..] {
                    *warning = format!("{}: {warning}", root.display());
                }
            }
            if single {
                items = resource.items;
                break;
            }
            for (n, item) in indices.into_iter().zip(resource.items) {
                items[n] = item;
            }
        }
    }
    crate::progress::checkpoint()?;
    ensure!(
        !items.is_empty()
            || makeup.is_some_and(|(slots, _)| !slots.is_empty())
            || artwork
                .as_ref()
                .is_some_and(|(_, ink)| !ink.designs.is_empty()),
        "No supported clothing YDD files found. Choose a model such as jbib_000_u.ydd with its textures in the same folder.{}",
        warnings.first().map_or(String::new(), |first| format!(
            " Warnings ({}). First example: {first}",
            warnings.len()
        ))
    );
    if let Some((_, ink)) = artwork
        && !ink.designs.is_empty()
    {
        let textures: std::collections::HashSet<_> =
            ink.designs.iter().map(|d| d.template.as_str()).collect();
        warnings.retain(|w| {
            !w.strip_prefix("Unsupported clothing name: ")
                .is_some_and(|p| textures.contains(p))
        });
    }
    Ok((items, warnings))
}

// Reuse only a verified published asset, never the editor's source file.
// Compare contents even when timestamp and file length are identical.
pub(crate) fn same_asset(source: &Path, old: &Path) -> Result<bool> {
    use std::io::Read;
    let Some(meta) = crate::project::store::unlinked(old)? else {
        return Ok(false);
    };
    if !meta.is_file() || meta.len() != source.metadata()?.len() {
        return Ok(false);
    }
    let mut a = fs::File::open(source)?;
    let mut b = fs::File::open(old)?;
    let mut left = [0u8; 65536];
    let mut right = [0u8; 65536];
    loop {
        crate::progress::checkpoint()?;
        let n = a.read(&mut left)?;
        if n == 0 {
            return Ok(b.read(&mut right[..1])? == 0);
        }
        b.read_exact(&mut right[..n])?;
        if left[..n] != right[..n] {
            return Ok(false);
        }
    }
}

// Only private, fresh output trees can use this queue. Keep history and
// archive routing on their own paths.
const TEXTURE_BATCH: usize = 1024;
type CopyJob = (String, PathBuf, &'static str);

fn write_copy((src, dest, ext): &CopyJob) -> Result<()> {
    crate::progress::checkpoint()?;
    let path = Path::new(src);
    ensure!(
        path.extension()
            .is_some_and(|s| s.eq_ignore_ascii_case(ext)),
        "Missing, empty or invalid {ext} file: {src}"
    );
    if let Some(bytes) = crate::snapshot::get(path) {
        let mut output = fs::File::create_new(dest)
            .with_context(|| format!("Creating {} for {src}", dest.display()))?;
        // Snapshots are bounded to 8 MiB. Pass them straight to the OS.
        output
            .write_all(&bytes)
            .with_context(|| format!("Writing {}", dest.display()))?;
        return Ok(());
    }
    copy_file_exclusive(src, dest, ext)
}

#[derive(Default)]
struct Copies {
    high_file_count: bool,
    pending: Vec<CopyJob>,
    sender: Option<std::sync::mpsc::SyncSender<CopyJob>>,
    workers: Vec<std::thread::JoinHandle<Result<()>>>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    elapsed: Option<crate::profile::Span>,
}

impl Copies {
    fn push(&mut self, src: &str, dest: PathBuf, ext: &'static str) -> Result<()> {
        crate::progress::checkpoint()?;
        self.pending.push((src.to_owned(), dest, ext));
        if self.sender.is_none() {
            if self.pending.len() < 16 {
                return Ok(());
            }
            self.start()?;
        }
        let sender = self.sender.as_ref().unwrap();
        for job in self.pending.drain(..) {
            if self.stop.load(std::sync::atomic::Ordering::Acquire) || sender.send(job).is_err() {
                // Join below to propagate the original worker error.
                break;
            }
        }
        if self.stop.load(std::sync::atomic::Ordering::Acquire)
            || self.workers.iter().any(|w| w.is_finished())
        {
            self.join()?;
            anyhow::bail!("Copy worker exited before the queue was closed");
        }
        Ok(())
    }

    fn start(&mut self) -> Result<()> {
        use std::sync::{Arc, Mutex, mpsc::sync_channel};
        self.elapsed = Some(crate::profile::span("copy.wall"));
        let writers = std::env::var("VCLOTH_COPY_WORKERS")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|n| (1..=32).contains(n))
            // On dense flat streams, concurrent creates contend on one directory.
            .unwrap_or(if self.high_file_count { 4 } else { 12 })
            .min(std::thread::available_parallelism().map_or(1, usize::from));
        let (sender, receiver) = sync_channel::<CopyJob>(TEXTURE_BATCH);
        self.sender = Some(sender);
        let queue = Arc::new(Mutex::new(receiver));
        for _ in 0..writers {
            let queue = queue.clone();
            let stop = self.stop.clone();
            let snapshot = crate::snapshot::current();
            let cancel = crate::progress::Cancellation::current();
            self.workers
                .push(std::thread::Builder::new().spawn(move || {
                    crate::snapshot::attach(snapshot);
                    if let Some(token) = cancel {
                        token.attach();
                    }
                    while !stop.load(std::sync::atomic::Ordering::Acquire) {
                        // Release the queue lock before doing any filesystem work.
                        let next = queue.lock().unwrap_or_else(|e| e.into_inner()).recv();
                        let Ok(job) = next else { break };
                        if let Err(error) = write_copy(&job) {
                            stop.store(true, std::sync::atomic::Ordering::Release);
                            return Err(error);
                        }
                    }
                    Ok(())
                })?);
        }
        Ok(())
    }

    fn join(&mut self) -> Result<()> {
        self.sender.take();
        let mut result = Ok(());
        for worker in self.workers.drain(..) {
            // Always join every worker, including after an earlier failure.
            let status = worker
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Copy worker panicked")));
            result = result.and(status);
        }
        self.elapsed.take();
        result
    }

    fn flush(&mut self) -> Result<()> {
        self.join()?;
        for job in self.pending.drain(..) {
            write_copy(&job)?;
        }
        Ok(())
    }
}

impl Drop for Copies {
    fn drop(&mut self) {
        // Copies is declared after the stage, so early returns stop all writes
        // before TempDir removes its contents.
        self.stop.store(true, std::sync::atomic::Ordering::Release);
        let _ = self.join();
    }
}

#[cfg(test)]
fn copy_textures(batch: &mut Vec<(&str, PathBuf)>) -> Result<()> {
    let mut copies = Copies::default();
    for (src, dest) in batch.drain(..) {
        copies.push(src, dest, "ytd")?;
    }
    copies.flush()
}

fn copy_file_exclusive(src: &str, dest: &Path, ext: &str) -> Result<()> {
    use std::io::Read;
    crate::progress::checkpoint()?;
    let input = fs::File::open(src).with_context(|| format!("Opening {src}"))?;
    let meta = input.metadata()?;
    ensure!(
        meta.is_file() && meta.len() > 0,
        "Missing, empty or invalid {ext} file: {src}"
    );
    let output = fs::File::create_new(dest)
        .with_context(|| format!("Creating {} for {src}", dest.display()))?;
    let written = crate::snapshot::copy_checked(
        Path::new(src),
        input.take(meta.len().saturating_add(1)),
        output,
    )
    .with_context(|| format!("Copying {src}"))?;
    ensure!(
        written == meta.len(),
        "Asset changed size during export: {src}"
    );
    Ok(())
}

fn copy_asset(
    src: &str,
    dest: PathBuf,
    ext: &str,
    previous: Option<&Path>,
    layout: Layout<'_>,
) -> Result<()> {
    crate::progress::checkpoint()?;
    let path = Path::new(src);
    ensure!(
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(ext))
            && (crate::snapshot::digest(path).is_some()
                || path.metadata().is_ok_and(|m| m.is_file() && m.len() > 0)),
        "Missing, empty or invalid {ext} file: {src}"
    );
    // Only private archive builds borrow originals. Public resources remain independent.
    if let Some(archive) = layout.archive
        && matches!(ext, "ydd" | "ytd" | "yld")
        && dest
            .file_name()
            .is_some_and(|name| name.to_string_lossy().contains('^'))
    {
        let name = dest
            .file_name()
            .unwrap()
            .to_str()
            .context("Invalid asset name")?;
        ensure!(
            archive
                .borrow_mut()
                .insert(name.to_owned(), path.to_owned())
                .is_none(),
            "Duplicate output {name}"
        );
        return Ok(());
    }
    ensure!(!dest.exists(), "Duplicate output {}", dest.display());
    if let Some(old) = previous
        && same_asset(path, old)?
        && fs::hard_link(old, &dest).is_ok()
    {
        return Ok(());
    }
    copy_file_exclusive(src, &dest, ext)
}

// Resource metadata addresses colors by letter, so repair holes before
// interpreting any per-variation shop or first-person records.
fn texture_letters(paths: &[String]) -> Option<Vec<usize>> {
    let mut ids = Vec::with_capacity(paths.len());
    for path in paths {
        let stem = Path::new(path).file_stem()?.to_str()?.to_ascii_lowercase();
        let (_, tail) = stem.rsplit_once("_diff_")?;
        let code = tail.split('_').nth(1)?.as_bytes();
        let index = match code {
            [letter] if letter.is_ascii_lowercase() => usize::from(*letter - b'a'),
            b"aa" => 26,
            b"ab" => 27,
            _ => return None,
        };
        if ids.last().is_some_and(|&prior| prior >= index) {
            return None;
        }
        ids.push(index);
    }
    Some(ids)
}

fn restore_texture_letters(item: &mut Item, dir: &Path, warnings: &mut Vec<String>) -> Result<()> {
    if item.textures.is_empty() {
        return Ok(());
    }
    let Some(ids) = texture_letters(&item.textures) else {
        return Ok(());
    };
    restore_variation_ids(item, dir, ids)?;
    item.texture_gaps.clone_from(&item.reserved_textures);
    if item.reserved_textures.is_empty() {
        return Ok(());
    }
    let colors = item
        .reserved_textures
        .iter()
        .map(|&i| match i {
            26 => "aa".to_owned(),
            27 => "ab".to_owned(),
            _ => char::from(b'a' + i as u8).to_string(),
        })
        .collect::<Vec<_>>()
        .join(", ");
    warnings.push(format!(
        "Reserved missing texture IDs {colors} for {}",
        item.model
    ));
    Ok(())
}

pub(crate) fn restore_variation_ids(item: &mut Item, dir: &Path, ids: Vec<usize>) -> Result<()> {
    ensure!(
        ids.len() == item.textures.len() && ids.windows(2).all(|pair| pair[0] < pair[1]),
        "Duplicate or unordered texture IDs"
    );
    if ids.is_empty() {
        return Ok(());
    }
    ensure!(
        ids.last().is_some_and(|&id| id < 28),
        "Texture ID exceeds 27"
    );
    let size = ids.last().copied().unwrap() + 1;
    if size == ids.len() {
        return Ok(());
    }
    let dest = dir.join(format!("reserved_{}.ytd", uuid::Uuid::new_v4()));
    let template = item
        .textures
        .iter()
        .map(Path::new)
        .find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ytd")))
        .context("A YTD template is required to reserve missing texture IDs")?;
    crate::texture::reserve_variation(template,&dest)
        .with_context(||format!("Cannot reserve missing texture IDs for {}. Restore the missing YTD files or import loose files to renumber.",item.model))?;
    let blank = dest.to_str().context("Invalid scratch folder")?;
    let mut paths = vec![blank.to_owned(); size];
    let mut missing: std::collections::BTreeSet<usize> = (0..size).collect();
    for (id, path) in ids.into_iter().zip(item.textures.drain(..)) {
        paths[id] = path;
        missing.remove(&id);
    }
    item.reserved_textures = missing;
    item.textures = paths;
    Ok(())
}

#[test]
fn texture_letters_preserve_holes_without_guessing_unknown_or_duplicate_ids() {
    let ids = |letters: &[&str]| {
        texture_letters(
            &letters
                .iter()
                .map(|l| format!("pack^p_eyes_diff_007_{l}.ytd"))
                .collect::<Vec<_>>(),
        )
    };
    assert_eq!(ids(&["b", "d", "z"]), Some(vec![1, 3, 25]));
    assert_eq!(
        texture_letters(&["a^jbib_diff_002_C_uni.YTD".into()]),
        Some(vec![2])
    );
    assert_eq!(ids(&["a", "a"]), None);
    assert_eq!(ids(&["z", "aa", "ab"]), Some(vec![25, 26, 27]));
    assert_eq!(ids(&["ac"]), None);
    assert_eq!(ids(&["c", "a"]), None);
}

type Slots<'a> = BTreeMap<&'a str, Vec<&'a Item>>;

// Keep per-slot order stable. Texture totals for components and the combined
// prop count are byte fields in CPedVariationInfo.
pub(crate) fn collections(slots: Slots<'_>) -> Vec<Slots<'_>> {
    paginate(slots, |item| item.textures.len())
}

fn paginate<T>(
    slots: BTreeMap<&str, Vec<T>>,
    textures_for: impl Fn(&T) -> usize,
) -> Vec<BTreeMap<&str, Vec<T>>> {
    let mut result = Vec::<BTreeMap<&str, Vec<T>>>::new();
    let mut prop_counts = Vec::new();
    for (slot, group) in slots {
        let prop = slot.starts_with("p_");
        let mut page = 0;
        let mut textures = 0;
        for item in group {
            // Reports can run before the export audit. Isolate an oversized
            // component instead of retrying it on empty pages forever.
            // Add-on export splits variations beyond Z into additional drawables.
            let count = textures_for(&item).clamp(1, 255);
            loop {
                if page == result.len() {
                    result.push(BTreeMap::new());
                    prop_counts.push(0usize);
                }
                if result[page].get(slot).is_some_and(|v| v.len() >= 128)
                    || (prop && prop_counts[page] >= 255)
                    || (!prop && textures + count > 255)
                {
                    page += 1;
                    textures = 0;
                    continue;
                }
                result[page].entry(slot).or_default().push(item);
                prop_counts[page] += usize::from(prop);
                textures += count;
                break;
            }
        }
    }
    result
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ExpansionSummary {
    pub source_garments: usize,
    pub overflow_garments: usize,
    pub exported_drawables: usize,
    pub extra_drawables: usize,
    pub extra_model_bytes: u64,
    pub collections: usize,
}

/// Add-on export keeps every original row first, then appends overflow in row order.
pub(crate) fn export_parts(items: &[Item]) -> impl Iterator<Item = (usize, usize)> + '_ {
    let overflow = items
        .iter()
        .enumerate()
        .flat_map(|(i, item)| (1..item.textures.len().div_ceil(26)).map(move |part| (i, part)));
    (0..items.len()).map(|i| (i, 0)).chain(overflow)
}

pub fn estimate_expansion(p: &crate::project::Project) -> ExpansionSummary {
    let source_garments = p.items.len();
    if source_garments == 0 {
        return ExpansionSummary::default();
    }
    if !p.addon {
        return ExpansionSummary {
            source_garments,
            overflow_garments: p.items.iter().filter(|i| i.textures.len() > 26).count(),
            exported_drawables: source_garments,
            extra_drawables: 0,
            extra_model_bytes: 0,
            collections: 1,
        };
    }
    let mut model_sizes = std::collections::HashMap::<&str, u64>::new();
    let mut overflow_garments = 0usize;
    let mut exported_drawables = 0usize;
    let mut extra_model_bytes = 0u64;
    // Group by (gender, collection_key) -> slot -> Vec<chunk_texture_count>
    let mut grouped = BTreeMap::<(&str, &str), BTreeMap<&str, Vec<usize>>>::new();
    for (index, part) in export_parts(&p.items) {
        let item = &p.items[index];
        let tex_count = item.textures.len();
        exported_drawables += 1;
        if part > 0 {
            overflow_garments += usize::from(part == 1);
            let size = *model_sizes
                .entry(item.model.as_str())
                .or_insert_with(|| fs::metadata(&item.model).map_or(0, |m| m.len()));
            extra_model_bytes = extra_model_bytes.saturating_add(size);
        }
        grouped
            .entry((item.gender.as_str(), item.collection.as_str()))
            .or_default()
            .entry(item.slot.as_str())
            .or_default()
            .push((tex_count - part * 26).min(26));
    }
    let mut collections = 0usize;
    for (_, slots) in grouped {
        collections += paginate(slots, |&count| count).len();
    }
    ExpansionSummary {
        source_garments,
        overflow_garments,
        exported_drawables,
        extra_drawables: exported_drawables.saturating_sub(source_garments),
        extra_model_bytes,
        collections,
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Layout<'a> {
    pub archive: Option<&'a std::cell::RefCell<BTreeMap<String, PathBuf>>>,
    pub inventory: Option<&'a std::cell::RefCell<Vec<crate::publish::split::Inventory>>>,
    pub previous: Option<&'a Path>,
    pub folders: bool,
    pub clothes_dump: bool,
    pub groups: bool,
    pub shared: &'a str,
    pub female: &'a str,
}
impl Layout<'_> {
    pub fn validate(self) -> Result<()> {
        for name in [self.shared, self.female] {
            if !name.is_empty() {
                validate_name(name)?;
            }
        }
        Ok(())
    }
    pub fn pages<'a>(
        self,
        resource: &str,
        gender: &str,
        slots: Slots<'a>,
        addon: bool,
    ) -> Vec<(String, Slots<'a>)> {
        if !addon {
            return vec![(String::new(), slots)];
        }
        let mut groups = BTreeMap::<&str, Slots<'a>>::new();
        for (slot, items) in slots {
            for item in items {
                groups
                    .entry(&item.collection)
                    .or_default()
                    .entry(slot)
                    .or_default()
                    .push(item);
            }
        }
        let mut pages = Vec::new();
        for (key, slots) in groups {
            let base = if key.is_empty() {
                self.collection(resource, gender, 0)
            } else {
                key.to_ascii_lowercase()
            };
            for (index, batch) in collections(slots).into_iter().enumerate() {
                pages.push((collection_name(&base, index), batch));
            }
        }
        pages
    }
    pub fn collection(self, resource: &str, gender: &str, page: usize) -> String {
        let base = if gender == "female" && !self.female.is_empty() {
            self.female
        } else if !self.shared.is_empty() {
            self.shared
        } else {
            resource
        };
        collection_name(&base.to_ascii_lowercase(), page)
    }
}
pub(crate) fn collection_name(name: &str, page: usize) -> String {
    if page == 0 {
        name.to_owned()
    } else {
        format!("{name}_{:02}", page + 1)
    }
}

pub fn export(output: &Path, name: &str, addon: bool, items: &[Item]) -> Result<PathBuf> {
    export_with_inspector(output, name, addon, items, false, Layout::default())
}

pub(crate) fn archive_sources(
    output: &Path,
    name: &str,
    addon: bool,
    items: &[Item],
) -> Result<(PathBuf, BTreeMap<String, PathBuf>)> {
    let sources = std::cell::RefCell::default();
    let folder = export_with_inspector(
        output,
        name,
        addon,
        items,
        false,
        Layout {
            archive: Some(&sources),
            ..Default::default()
        },
    )?;
    Ok((folder, sources.into_inner()))
}

#[test]
fn texture_batch_preserves_bytes_and_rejects_collisions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("test.YTD");
    let bytes = vec![42u8; 65537];
    fs::write(&src, &bytes)?;
    let mut jobs = (0..TEXTURE_BATCH)
        .map(|i| (src.to_str().unwrap(), dir.path().join(format!("{i}.ytd"))))
        .collect();
    copy_textures(&mut jobs)?;
    assert!(jobs.is_empty());
    let first = dir.path().join("0.ytd");
    assert_eq!(fs::read(dir.path().join("255.ytd"))?, bytes);
    fs::write(&src, b"different")?;
    jobs.push((src.to_str().unwrap(), first.clone()));
    assert!(copy_textures(&mut jobs).is_err());
    assert_eq!(fs::read(first)?, bytes);
    Ok(())
}

#[test]
fn copy_pipeline_joins_after_worker_collision() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("source.ytd");
    let existing = dir.path().join("existing.ytd");
    fs::write(&src, b"texture")?;
    fs::write(&existing, b"keep")?;
    let mut copies = Copies::default();
    let result = (|| -> Result<()> {
        for n in 0..32 {
            let dest = if n == 16 {
                existing.clone()
            } else {
                dir.path().join(format!("{n}.ytd"))
            };
            copies.push(src.to_str().unwrap(), dest, "ytd")?;
        }
        copies.flush()
    })();
    assert!(result.is_err());
    assert!(copies.workers.is_empty());
    assert_eq!(fs::read(existing)?, b"keep");
    dir.close()?;
    Ok(())
}

#[test]
fn cancelled_texture_batch_does_not_write() {
    std::thread::spawn(|| {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("test.ytd");
        fs::write(&src, b"texture").unwrap();
        let token = crate::progress::Cancellation::default();
        token.clone().attach();
        token.cancel();
        let mut jobs = (0..TEXTURE_BATCH)
            .map(|i| (src.to_str().unwrap(), dir.path().join(format!("{i}.ytd"))))
            .collect();
        assert!(copy_textures(&mut jobs).is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    })
    .join()
    .unwrap();
}

#[test]
fn archive_passthrough_keeps_sources_out_of_staging() -> Result<()> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source.ydd");
    fs::write(&source, b"model")?;
    let item = Item {
        gender: "male".into(),
        slot: "jbib".into(),
        model: source.to_string_lossy().into_owned(),
        ..Default::default()
    };
    for (name, addon) in [("legacy", true), ("replacement", false)] {
        let (base, files) = archive_sources(root.path(), name, addon, std::slice::from_ref(&item))?;
        assert_eq!(files.len(), 1);
        let (target, original) = files.first_key_value().unwrap();
        assert_eq!(original, &source);
        assert!(!base.join("stream").join(target).exists());
    }
    Ok(())
}

mod conditional;
pub(crate) use conditional::isolate_links;
pub(crate) use conditional::{remove_conditional_items, reserve_batch};
pub(crate) use conditional::split_links;
mod creature;
mod fps_mask;
pub(crate) mod impact;
mod port;
pub(crate) use port::parse_manifest;
mod replace;
pub(crate) use replace::{Asset, replace};
pub(crate) mod recover;
mod timecycle;
pub(crate) use conditional::preview_switches;
#[cfg(test)]
pub use conditional::{conditional_alternations, set_conditional_alternation};
pub use conditional::{
    conditional_switches, remove_alternate, remove_conditional_item, set_conditional_switch,
};
pub use timecycle::{EquipEffect, EquipEffects};

/// Visit enough edges to keep each switch group in one resource. For implicit
/// hair switches a star has the same connectivity as every mask × hair pair.
pub(crate) fn visit_build_links(
    items: &[impl std::borrow::Borrow<Item>],
    mut connect: impl FnMut(usize, usize),
) -> Result<()> {
    // Keep resource grouping stable even when the build omits the switch rows.
    for rule in conditional::build_links(items)? {
        connect(rule.source, rule.target);
    }
    for gender in ["male", "female"] {
        let hair = |item: &Item| item.slot == "hair" && !item.alternates.is_empty();
        let Some(mask) = items
            .iter()
            .map(|i| i.borrow())
            .position(|i| i.gender == gender && i.hides_hair())
        else {
            continue;
        };
        if !items
            .iter()
            .map(|i| i.borrow())
            .any(|i| i.gender == gender && hair(i))
        {
            continue;
        }
        for (n, item) in items.iter().map(|i| i.borrow()).enumerate() {
            if n != mask && item.gender == gender && (item.hides_hair() || hair(item)) {
                connect(mask, n);
            }
        }
    }
    Ok(())
}

pub(crate) use fps_mask::valid_model_name as valid_first_person_mask_model;
pub use fps_mask::{FirstPersonMask, FirstPersonMaskAssets, MaskEdit, STOCK_MASKS};
pub(crate) use port::{
    PortInventory, migration_inventory, port_file_source, preview_port_checked, publish_port,
    review_port,
};
pub use port::{port_resource, preview_port};

#[cfg(test)]
pub(crate) fn preview_files(root: &Path, offset: u64, limit: u64) -> Result<serde_json::Value> {
    ensure!((1..=500).contains(&limit), "Choose a limit from 1 to 500.");
    let mut entries = BTreeMap::new();
    let mut total = 0u64;
    for entry in WalkDir::new(root) {
        let entry = entry?;
        ensure!(!entry.path_is_symlink(), "Unexpected linked export file");
        if !entry.file_type().is_file() {
            continue;
        }
        let size = entry.metadata()?.len();
        total = total.checked_add(size).context("Export size overflow")?;
        let relative = entry
            .path()
            .strip_prefix(root)?
            .to_str()
            .context("Invalid export filename")?
            .replace('\\', "/");
        ensure!(
            entries
                .insert(relative, (entry.into_path(), size))
                .is_none(),
            "Duplicate export path"
        );
    }
    preview_entries(entries, total, offset, limit)
}

fn preview_entries(
    entries: BTreeMap<String, (PathBuf, u64)>,
    total: u64,
    offset: u64,
    limit: u64,
) -> Result<serde_json::Value> {
    use serde_json::json;
    use sha2::{Digest, Sha256};
    let count = entries.len() as u64;
    let mut files = Vec::new();
    for (path, (source, size)) in entries
        .into_iter()
        .skip(offset.min(count) as usize)
        .take(limit as usize)
    {
        let mut hash = Sha256::new();
        ensure!(
            std::io::copy(&mut fs::File::open(source)?, &mut hash)? == size,
            "File changed during preview"
        );
        files.push(json!({"path":path,"bytes":size,"sha256":format!("{:x}",hash.finalize())}));
    }
    let end = offset.saturating_add(files.len() as u64);
    Ok(
        json!({"files":files,"file_count":count,"total_bytes":total,"next_offset":(end<count).then_some(end)}),
    )
}

pub(crate) use port::{manifest_details, read_manifest};

pub(crate) fn validate_name(name: &str) -> Result<()> {
    ensure!(
        !name.is_empty()
            && name.len() <= 48
            && name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-'),
        "Use 1–48 letters, numbers, underscores or hyphens"
    );
    Ok(())
}
fn stage(output: &Path, name: &str) -> Result<(tempfile::TempDir, PathBuf)> {
    validate_name(name)?;
    let target = output.join(name);
    ensure!(!target.exists(), "{} already exists", target.display());
    fs::create_dir_all(output)?;
    let tmp = tempfile::tempdir_in(output)?;
    Ok((tmp, target))
}

/// Stream payloads supplied separately for each edition. Metadata is generated
/// from the common project, including mask archetype registrations.
pub(crate) fn paired_asset(lowercase_name: &str) -> bool {
    matches!(
        lowercase_name.rsplit_once('.').map(|(_, ext)| ext),
        Some("ydd" | "ytd" | "yld" | "ydr" | "ytyp")
    )
}

pub(crate) fn enhanced_candidates(root: &Path) -> Result<BTreeMap<String, Vec<PathBuf>>> {
    let mut candidates = BTreeMap::<String, Vec<PathBuf>>::new();
    for entry in WalkDir::new(root)
        .into_iter()
        .filter_entry(crate::project::source_entry)
    {
        crate::progress::checkpoint()?;
        let entry = entry?;
        if entry.file_type().is_file() {
            candidates
                .entry(entry.file_name().to_string_lossy().to_ascii_lowercase())
                .or_default()
                .push(entry.into_path());
        }
    }
    Ok(candidates)
}

pub(crate) fn enhanced_items(
    items: &[impl std::borrow::Borrow<Item>],
    addon: bool,
    candidates: &BTreeMap<String, Vec<PathBuf>>,
) -> Result<Vec<Item>> {
    let mut enhanced: Vec<Item> = items.iter().map(|i| i.borrow().clone()).collect();
    let mut mapped = BTreeMap::new();
    for item in &mut enhanced {
        // Supplied Enhanced dictionaries must stay in their native format.
        item.build_ytd_limits.clear();
        item.auto_compress = false;
        item.build_map_limits = None;
        item.build_ydd_limit = None;
        item.build_embedded_limits.clear();
        item.build_ytd_encoding.clear();
        item.build_embedded_encoding.clear();
        item.build_alternate_encoding.clear();
        item.build_alternate_limits.clear();
        for (asset, path) in std::iter::once(&mut item.model)
            .chain(
                item.textures
                    .iter_mut()
                    .enumerate()
                    .filter_map(|(n, path)| {
                        (addon || !item.texture_gaps.contains(&n)).then_some(path)
                    }),
            )
            .chain(&mut item.alternates)
            .chain(&mut item.physics)
            .chain(
                item.first_person_mask
                    .as_mut()
                    .and_then(|mask| mask.custom.as_mut())
                    .into_iter()
                    .flat_map(FirstPersonMaskAssets::paths_mut),
            )
            .enumerate()
        {
            let reservation = item.keep_slot_source.as_deref().filter(|_| asset == 0);
            let source = reservation.unwrap_or_else(|| Path::new(path));
            let key = if reservation.is_some() {
                let stem = source
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .context("Missing Keep slot source model basename")?;
                format!("{stem}.keep-slot.ydd").to_ascii_lowercase()
            } else {
                source
                    .file_name()
                    .context("Missing source filename")?
                    .to_string_lossy()
                    .to_ascii_lowercase()
            };
            let options = candidates.get(&key).with_context(|| {
                if reservation.is_some() {
                    format!(
                        "Missing explicit Enhanced Keep slot blank {key} for {}",
                        source.display()
                    )
                } else {
                    format!("Missing Enhanced counterpart for {}", source.display())
                }
            })?;
            ensure!(options.len() == 1, "Multiple Enhanced files named {key}");
            let original = fs::canonicalize(source)?;
            if reservation.is_some() {
                ensure!(
                    options[0].metadata()?.len() > 16,
                    "Empty or truncated Enhanced Keep slot blank {key}"
                );
            }
            ensure!(
                original != fs::canonicalize(&options[0])?,
                "Choose separate Enhanced assets for {key}"
            );
            if let Some(previous) =
                mapped.insert(key.clone(), (original.clone(), reservation.is_some()))
            {
                ensure!(
                    previous == (original, reservation.is_some()),
                    "Multiple source identities for Enhanced asset {key}. Use unique source filenames for paired builds."
                );
            }
            *path = options[0]
                .to_str()
                .context("Non-UTF-8 Enhanced path")?
                .to_owned();
        }
    }
    Ok(enhanced)
}

// The project determines every slot and variation in both trees. Only the
// supplied binary payloads change. A matching filename does not certify format.
pub fn export_dual(
    output: &Path,
    name: &str,
    project: &crate::project::Project,
    candidates: &BTreeMap<String, Vec<PathBuf>>,
    inspector: bool,
    layout: Layout<'_>,
) -> Result<PathBuf> {
    let items = project.items.as_slice();
    let addon = project.addon;
    ensure!(
        !items.is_empty() || !project.makeup.is_empty() || !project.tattoos.is_empty(),
        "Pack is empty"
    );
    let (tmp, target) = stage(output, name)?;
    let enhanced = enhanced_items(items, addon, candidates)?;
    let mut modern_tattoos = BTreeMap::new();
    for (asset, design) in crate::tattoo::asset_names(&project.tattoos)?
        .into_iter()
        .zip(&project.tattoos)
    {
        crate::progress::checkpoint()?;
        let slot = format!("{asset}.ytd");
        let options = candidates
            .get(&slot)
            .with_context(|| format!("Missing Enhanced counterpart for {slot}"))?;
        ensure!(options.len() == 1, "Multiple Enhanced files named {slot}");
        let path = &options[0];
        ensure!(
            path.canonicalize()? != fs::canonicalize(&design.template)?,
            "Choose separate Enhanced assets for {slot}"
        );
        ensure!(
            path.metadata()?.len() > 16,
            "Empty or truncated Enhanced dictionary {slot}"
        );
        modern_tattoos.insert(slot, path.clone());
    }
    let mut modern_makeup = BTreeMap::new();
    for (slot, original) in &project.makeup {
        crate::progress::checkpoint()?;
        crate::extras::validate_makeup_file(slot, Path::new(original))?;
        let options = candidates
            .get(slot)
            .with_context(|| format!("Missing Enhanced counterpart for {slot}"))?;
        ensure!(options.len() == 1, "Multiple Enhanced files named {slot}");
        let path = &options[0];
        ensure!(
            path.canonicalize()? != fs::canonicalize(original)?,
            "Choose separate Enhanced assets for {slot}"
        );
        ensure!(
            path.metadata()?.len() > 16,
            "Empty or truncated Enhanced dictionary {slot}"
        );
        modern_makeup.insert(
            slot.clone(),
            path.to_str()
                .context("Invalid Enhanced filename")?
                .to_owned(),
        );
    }
    for (edition, assets) in [("Legacy", items), ("Enhanced", &enhanced[..])] {
        let previous = layout.previous.map(|root| root.join(edition).join(name));
        let layout = Layout {
            previous: previous.as_deref(),
            ..layout
        };
        let parent = tmp.path().join(edition);
        let resource = if assets.is_empty() {
            crate::publish::empty_overlay_resource(&parent, name)?
        } else {
            export_with_inspector(&parent, name, addon, assets, inspector, layout)?
        };
        let files = if edition == "Legacy" {
            &project.makeup
        } else {
            &modern_makeup
        };
        crate::publish::copy_makeup(&resource, files)?;
    }
    if !project.tattoos.is_empty() {
        let staging = tempfile::tempdir_in(output)?;
        let tattoos = staging.path().join("overlays");
        crate::publish::build_tattoos(project, &tattoos, inspector)?;
        crate::publish::append_tattoos(
            &tmp.path().join("Enhanced").join(name),
            &tattoos,
            Some(&modern_tattoos),
        )?;
        crate::publish::append_tattoos(&tmp.path().join("Legacy").join(name), &tattoos, None)?;
    }
    crate::publish::install_guide(
        tmp.path(),
        name,
        if items.is_empty() {
            !project.tattoos.is_empty()
        } else {
            addon
        },
        true,
    )?;
    crate::project::publish_directory(tmp.path(), &target)?;
    Ok(target)
}

// The collision report and exporter must agree on the IDs created after Z.
// Keep each borrowed row small instead of reserving space for an entire Item.
pub(crate) enum ExportRow<'a> {
    Source(&'a Item),
    Split(Box<Item>),
}

impl std::ops::Deref for ExportRow<'_> {
    type Target = Item;
    fn deref(&self) -> &Item {
        match self {
            Self::Source(i) => i,
            Self::Split(i) => i,
        }
    }
}
impl AsRef<Item> for ExportRow<'_> {
    fn as_ref(&self) -> &Item {
        self
    }
}
impl std::borrow::Borrow<Item> for ExportRow<'_> {
    fn borrow(&self) -> &Item {
        self
    }
}

pub(crate) fn export_items(items: &[Item], addon: bool) -> Result<Vec<ExportRow<'_>>> {
    let mut rows: Vec<_> = items.iter().map(ExportRow::Source).collect();
    if addon && items.iter().any(|item| item.textures.len() > 26) {
        let plan = crate::bulk::prepare_split(items, &crate::bulk::overflow_rows(items))?;
        let added = plan.edit(&mut rows, |row| {
            if let ExportRow::Source(item) = row {
                *row = ExportRow::Split(Box::new((**item).clone()));
            }
            match row {
                ExportRow::Split(i) => i,
                _ => unreachable!(),
            }
        });
        rows.extend(
            added
                .into_iter()
                .map(|item| ExportRow::Split(Box::new(item))),
        );
    }
    Ok(rows)
}

#[test]
fn overflow_borrows_unaffected_garments() -> Result<()> {
    let items = [
        Item::default(),
        Item {
            textures: vec!["test".into(); 27],
            ..Default::default()
        },
    ];
    let rows = export_items(&items, true)?;
    assert!(std::ptr::eq(rows[0].as_ref(), &items[0]));
    assert_eq!(rows[1].textures.len(), 26);
    assert_eq!(rows[2].textures.len(), 1);
    Ok(())
}

pub fn export_with_inspector(
    output: &Path,
    name: &str,
    addon: bool,
    items: &[Item],
    inspector: bool,
    layout: Layout<'_>,
) -> Result<PathBuf> {
    export_rows(
        output,
        name,
        addon,
        export_items(items, addon)?,
        inspector,
        layout,
    )
}

pub(crate) fn export_rows(
    output: &Path,
    name: &str,
    addon: bool,
    expanded: Vec<ExportRow<'_>>,
    inspector: bool,
    layout: Layout<'_>,
) -> Result<PathBuf> {
    use crate::project::MetadataRule;
    let items = expanded.as_slice();
    layout.validate()?;
    let mut first_person = String::new();
    let mut first_person_assets = String::new();
    let mut alternate_switches = None;
    let mut assignments = String::new();
    let mut occupied = std::collections::BTreeSet::new();
    ensure!(!items.is_empty(), "Pack is empty");
    let _export = crate::profile::span("export");
    let (tmp, target) = stage(output, name)?;
    let mut copies = Copies::default();
    if layout.archive.is_none() && layout.previous.is_none() && !layout.groups {
        let planned_files: usize = items
            .iter()
            .map(|row| {
                1 + row.textures.len() + row.alternates.len() + usize::from(row.physics.is_some())
            })
            .sum();
        copies.high_file_count = planned_files >= 32_768;
    }
    let mut copy = |src: &str, dest: PathBuf, ext: &'static str| -> Result<()> {
        // Custom first-person archetypes must exist before their immediate validation.
        if matches!(ext, "ydd" | "ytd" | "yld")
            && layout.previous.is_none()
            && layout.archive.is_none()
        {
            return copies.push(src, dest, ext);
        }
        let _t = crate::profile::span("copy.asset");
        let old = match layout.previous {
            Some(root) => Some(root.join(dest.strip_prefix(tmp.path())?)),
            None => None,
        };
        copy_asset(src, dest, ext, old.as_deref(), layout)
    };
    let mut info = (addon && layout.clothes_dump)
        .then(|| clothing_info::Dump::new(tmp.path()))
        .transpose()?;
    let mut dump = if inspector {
        let mut file =
            std::io::BufWriter::new(fs::File::create(tmp.path().join("clothes-info.json"))?);
        file.write_all(br#"{"textures":["#)?;
        Some(file)
    } else {
        None
    };
    let mut first_row = true;
    let mut build_warnings = Vec::new();
    let rules = conditional_switches(items)?;
    ensure!(
        addon || rules.is_empty(),
        "Conditional alternations require an add-on resource"
    );
    let endpoints: std::collections::BTreeSet<_> = rules
        .iter()
        .flat_map(|rule| {
            [
                items[rule.source].as_ref() as *const Item,
                items[rule.target].as_ref() as *const Item,
            ]
        })
        .collect();
    let stream = tmp.path().join("stream");
    fs::create_dir(&stream)?;
    let mut manifest = String::from("fx_version 'cerulean'\ngame 'gta5'\n");
    let mut mask_assets = fps_mask::WrittenAssets::default();
    let mut groups = BTreeMap::new();
    for i in items.iter().map(|row| row.as_ref()) {
        ensure!(
            matches!(i.gender.as_str(), "male" | "female") && SLOTS.contains(&i.slot.as_str()),
            "Invalid gender or slot for {}",
            i.model
        );
        ensure!(i.textures.len() <= 26, "Too many textures for {}", i.model);
        ensure!(
            i.texture_gaps
                .iter()
                .all(|n| *n < i.textures.len() && i.reserved_textures.contains(n)),
            "Invalid missing texture IDs for {}",
            i.model
        );
        ensure!(
            i.build_alternate_limits
                .iter()
                .all(|(&n, limits)| n < i.alternates.len() && limits.valid())
                && i.build_alternate_encoding
                    .keys()
                    .all(|&n| n < i.alternates.len())
                && i.build_ytd_encoding.keys().all(|&n| n < i.textures.len())
                && i.build_map_limits.is_none_or(|values| values
                    .into_iter()
                    .all(|n| matches!(n, 512 | 1024 | 2048 | 4096)))
                && matches!(i.build_ydd_limit, None | Some(512 | 1024 | 2048))
                && i.build_ytd_limits
                    .iter()
                    .all(|(&n, &limit)| n < i.textures.len() && matches!(limit, 512 | 1024 | 2048)),
            "Invalid export texture setting for {}",
            i.model
        );
        if let Some(effects) = &i.equip_effects {
            ensure!(i.equip_blink, "Custom equip effects require equip blink");
            effects.validate()?;
        }
        if i.equip_blink {
            ensure!(
                addon && i.supports_equip_effects() && !i.reserved_drawable,
                "Equip blink requires an add-on hat, glasses, mask, legs or undershirt"
            );
        }
        if let Some(mask) = &i.first_person_mask {
            ensure!(addon, "First-person mask models require an add-on resource");
            mask.validate(i)?;
            // First-person omissions suppress item mappings and retain custom assets.
            fps_mask::stream_assets(&stream, mask, &mut mask_assets, &mut manifest, &mut copy)?;
        }
        let modifiers = i
            .first_person_timecycles()
            .with_context(|| format!("First-person timecycles for {}", i.model))?;
        ensure!(
            addon || modifiers.is_empty(),
            "First-person timecycles require an add-on resource"
        );
        if i.slot == "feet" {
            i.expression_amount("high-heels", 1.0, -3.0, 3.0)?;
        }
        if i.slot == "p_head" {
            i.expression_amount("hair-scale", 0.5, -1.0, 1.0)?;
        }
        groups
            .entry(i.gender.as_str())
            .or_insert_with(BTreeMap::new)
            .entry(i.slot.as_str())
            .or_insert_with(Vec::new)
            .push(i);
    }
    let base_name = name.to_ascii_lowercase();

    let mut packed = 0;
    for (gender, slots) in groups {
        let (letter, character) = if gender == "male" {
            ("m", "SCR_CHAR_MULTIPLAYER")
        } else {
            ("f", "SCR_CHAR_MULTIPLAYER_F")
        };
        let ped = format!("mp_{letter}_freemode_01");
        let mut hair_count = 0usize;
        let mut mask_count = 0usize;
        for i in slots.values().flatten() {
            if !i
                .omitted_metadata
                .contains(&MetadataRule::AlternateVariations)
            {
                hair_count += usize::from(i.slot == "hair" && !i.alternates.is_empty());
                mask_count += usize::from(i.hides_hair());
            }
        }
        let pairs = hair_count.saturating_mul(mask_count);
        if pairs >= 100_000 {
            crate::progress::report(format_args!(
                "{gender}: up to {pairs} hair/mask links before exclusions"
            ));
        }
        let pages = layout.pages(&base_name, gender, slots, addon);
        let mut used = std::collections::BTreeSet::new();
        let mut tint_objects = String::new();
        let mut masks = std::collections::BTreeSet::new();
        let mut hair = std::collections::BTreeSet::new();
        let mut locations = BTreeMap::new();
        let mut offsets = [0usize; 25];
        for (dlc, slots) in pages {
            if let Some(info) = info.as_mut() {
                info.page(&ped, &dlc, letter, &slots, &mut offsets)?;
            }
            if addon {
                ensure!(
                    used.insert(dlc.clone()),
                    "Duplicate collection {dlc}. Choose another project collection name."
                );
                ensure!(
                    dlc.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'),
                    "Invalid collection name"
                );
            }
            let full = format!("{ped}_{dlc}");
            let mut shop = shop::Entries::default();
            for (&slot, group) in &slots {
                let prop = slot.starts_with("p_");
                let mut prefix = ped.clone();
                if prop {
                    prefix.push_str("_p")
                }
                if addon {
                    prefix.push('_');
                    prefix.push_str(&dlc)
                }
                let category;
                let stream = if layout.folders && !layout.groups {
                    category = stream.join(slot);
                    fs::create_dir_all(&category)?;
                    &category
                } else {
                    &stream
                };
                for (n, i) in group.iter().enumerate() {
                    let organized;
                    let stream = if layout.groups {
                        let mut folder = stream.join(format!("[{gender}]"));
                        if !i.source_group.trim().is_empty() {
                            for part in i.source_group.split(['/', char::from(92)]) {
                                ensure!(
                                    crate::package::safe_component(part),
                                    "Invalid group folder {:?}. Rename the garment group before exporting.",
                                    i.source_group
                                );
                                folder.push(part);
                            }
                        }
                        organized = folder.join(slot);
                        fs::create_dir_all(&organized)?;
                        &organized
                    } else {
                        stream
                    };
                    packed += 1;
                    crate::progress::report(format_args!(
                        "Packing garment {packed} of {} · {full} · {slot}",
                        items.len()
                    ));
                    let idx = if addon { n as u32 } else { i.index };
                    if addon && !i.omitted_metadata.contains(&MetadataRule::Shop) {
                        shop.append(i, idx)?;
                    }
                    if !i.omitted_metadata.contains(&MetadataRule::FirstPerson) {
                        timecycle::write_object(&mut tint_objects, i, &dlc, idx)?;
                    }
                    let drawable = || conditional::Drawable {
                        collection: dlc.clone(),
                        component: SLOTS.iter().position(|&s| s == slot).unwrap(),
                        index: idx,
                    };
                    let item_ptr = *i as *const Item;
                    if endpoints.contains(&item_ptr) {
                        locations.insert(item_ptr, drawable());
                    }
                    if i.hides_hair()
                        && !i
                            .omitted_metadata
                            .contains(&MetadataRule::AlternateVariations)
                    {
                        masks.insert(drawable());
                    }
                    ensure!(
                        occupied.insert((prefix.clone(), slot, idx)),
                        "Duplicate {prefix} {slot} index {idx}"
                    );
                    ensure!(
                        i.alternates.len() <= usize::from(u8::MAX),
                        "Too many alternates for {}",
                        i.model
                    );
                    ensure!(
                        i.alternates.len() <= 1 || (addon && !prop),
                        "Multiple alternates require an add-on clothing component: {}",
                        i.model
                    );
                    if inspector {
                        let id = SLOTS.iter().position(|&s| s == slot).unwrap();
                        let collection = if addon { dlc.as_str() } else { "" };
                        assignments.push_str(&format!(
                            "    {{'{ped}', '{collection}', '{slot}', {}, {idx}, {}}},\n",
                            if prop { id - 12 } else { id },
                            i.textures.len().max(1)
                        ));
                    }
                    let skin = i.suffix == "r";
                    let suffix = if prop {
                        ""
                    } else if skin {
                        "_r"
                    } else {
                        "_u"
                    };
                    let base = format!("{prefix}^{slot}_{idx:03}{suffix}");
                    let model_out = stream.join(format!("{base}.ydd"));
                    if (!i.auto_compress
                        && i.build_map_limits.is_none()
                        && i.build_ydd_limit.is_none()
                        && i.build_embedded_limits.is_empty()
                        && i.build_embedded_encoding.is_empty())
                        || crate::texture::export_mapped(
                            Path::new(&i.model),
                            &model_out,
                            i.build_ydd_limit,
                            &i.build_embedded_limits,
                            i.export_encoding(Default::default()),
                            &i.build_embedded_encoding,
                            i.build_map_limits,
                        )
                        .with_context(|| format!("Optimising embedded textures in {}", i.model))?
                            == 0
                    {
                        copy(&i.model, model_out, "ydd")?;
                    }
                    for (index, path) in i.alternates.iter().enumerate() {
                        let alternate = index + 1;
                        let target = stream.join(format!("{base}_{alternate}.ydd"));
                        let empty = BTreeMap::new();
                        let settings = i.build_alternate_encoding.get(&index).unwrap_or(&empty);
                        let defaults = AlternateLimits::default();
                        let limits = i.build_alternate_limits.get(&index).unwrap_or(&defaults);
                        if (!i.auto_compress
                            && i.build_map_limits.is_none()
                            && settings.is_empty()
                            && limits.is_empty())
                            || crate::texture::export_mapped(
                                Path::new(path),
                                &target,
                                limits.model,
                                &limits.entries,
                                i.export_encoding(Default::default()),
                                settings,
                                i.build_map_limits,
                            )
                            .with_context(|| format!("Optimising embedded textures in {path}"))?
                                == 0
                        {
                            copy(path, target, "ydd")?;
                        }
                    }
                    if slot == "hair"
                        && !i.alternates.is_empty()
                        && !i
                            .omitted_metadata
                            .contains(&MetadataRule::AlternateVariations)
                    {
                        hair.insert(drawable());
                    }
                    let selected = i.first_person_index();
                    ensure!(
                        usize::from(selected) <= i.alternates.len(),
                        "First-person alternate {selected} is missing for {base}"
                    );
                    if selected != 0 && !i.omitted_metadata.contains(&MetadataRule::FirstPerson) {
                        first_person.push_str(&format!(
                            "    <Item><assetName>{}</assetName><alternate value=\"{selected}\"/></Item>\n",
                            base.replace('^', "/")
                        ));
                    }
                    if let Some(p) = &i.physics {
                        copy(p, stream.join(format!("{base}.yld")), "yld")?
                    }
                    let mut write_info = |t: usize, texture: Option<&Path>| -> Result<()> {
                        let Some(file) = dump
                            .as_mut()
                            .filter(|_| !i.omitted_metadata.contains(&MetadataRule::ClothesDump))
                        else {
                            return Ok(());
                        };
                        if !first_row {
                            file.write_all(b",")?;
                        }
                        first_row = false;
                        let id = SLOTS
                            .iter()
                            .position(|&s| s == slot)
                            .context("Invalid inspector slot")?;
                        let relative = |path: &Path| -> Result<String> {
                            Ok(path
                                .strip_prefix(tmp.path())?
                                .to_string_lossy()
                                .replace('\\', "/"))
                        };
                        serde_json::to_writer(
                            file,
                            &serde_json::json!({
                                "ped":ped,"slot":slot,"prop":prop,"component":if prop{id-12}else{id},
                                "collection":if addon{dlc.as_str()}else{""},"drawable":idx,"texture":t,
                                "model":relative(&stream.join(format!("{base}.ydd")))?,
                                "dictionary":texture.map(relative).transpose()?,
                                "labels":i.labels,"tags":i.tags,"reserved":i.reserved_drawable || i.reserved_textures.contains(&t),
                                "price":i.shop_price(t),"store":i.store_key(t),"restrictions":i.restrictions(t).ok()
                            }),
                        )?;
                        Ok(())
                    };
                    if i.textures.is_empty() {
                        write_info(0, None)?;
                    }
                    for (t, p) in i.textures.iter().enumerate() {
                        if !addon && i.texture_gaps.contains(&t) {
                            continue;
                        }
                        let letter = (b'a' + t as u8) as char;
                        let kind = if prop {
                            ""
                        } else if skin {
                            "_whi"
                        } else {
                            "_uni"
                        };
                        let dest = stream
                            .join(format!("{prefix}^{slot}_diff_{idx:03}_{letter}{kind}.ytd"));
                        write_info(t, Some(&dest))?;
                        if ((i.auto_compress || i.build_map_limits.is_some())
                            && Path::new(p)
                                .extension()
                                .is_some_and(|ext| ext.eq_ignore_ascii_case("ytd")))
                            || i.build_ytd_limits.contains_key(&t)
                            || i.build_ytd_encoding.contains_key(&t)
                        {
                            ensure!(
                                Path::new(p)
                                    .extension()
                                    .is_some_and(|ext| ext.eq_ignore_ascii_case("ytd")),
                                "Expected a YTD for export optimisation"
                            );
                            ensure!(!dest.try_exists()?, "Duplicate output {}", dest.display());
                            if crate::texture::export_mapped(
                                Path::new(p),
                                &dest,
                                i.build_ytd_limits.get(&t).copied(),
                                &BTreeMap::new(),
                                i.export_encoding(
                                    i.build_ytd_encoding.get(&t).copied().unwrap_or_default(),
                                ),
                                &BTreeMap::new(),
                                i.build_map_limits,
                            )
                            .with_context(|| {
                                format!("Optimising variation {} of {}", t + 1, i.model)
                            })? == 0
                            {
                                copy(p, dest, "ytd")?;
                            }
                        } else {
                            copy(p, dest, "ytd")?;
                        }
                    }
                }
            }
            if addon {
                let mut creature_name = String::new();
                if let Some(data) = creature::encode(&slots) {
                    creature_name = format!("mp_creaturemetadata_{letter}_{dlc}");
                    fs::write(
                        stream.join(format!("mp_creaturemetadata_{letter}_{dlc}.ymt")),
                        data,
                    )?;
                }
                fs::write(stream.join(format!("{full}.ymt")), ymt(&dlc, &slots)?)?;
                let shop::Entries { components, props } = shop;
                fs::write(
                    tmp.path().join(format!("{full}.meta")),
                    format!(
                        r#"<?xml version="1.0" encoding="UTF-8"?>
<ShopPedApparel>
  <pedName>{ped}</pedName>
  <dlcName>{dlc}</dlcName>
  <fullDlcName>{full}</fullDlcName>
  <eCharacter>{character}</eCharacter>
  <creatureMetaData>{creature_name}</creatureMetaData>
  <pedOutfits/><pedComponents>{components}</pedComponents><pedProps>{props}</pedProps>
</ShopPedApparel>
"#
                    ),
                )?;
                manifest += &format!(
                    "file '{full}.meta'\ndata_file 'SHOP_PED_APPAREL_META_FILE' '{full}.meta'\n"
                );
            }
        }
        let mut switches = BTreeMap::<_, std::collections::BTreeSet<_>>::new();
        let mut explicit = BTreeMap::<_, std::collections::BTreeSet<_>>::new();
        for rule in &rules {
            if items[rule.target].gender != gender {
                continue;
            }
            let trigger = locations
                .get(&(items[rule.source].as_ref() as *const Item))
                .context("Missing packed conditional trigger")?;
            let target = locations
                .get(&(items[rule.target].as_ref() as *const Item))
                .context("Missing packed conditional target")?;
            if rule.alternate != 1 {
                explicit
                    .entry(target.clone())
                    .or_default()
                    .insert(trigger.clone());
            }
            switches
                .entry((target.clone(), rule.alternate))
                .or_default()
                .insert(trigger.clone());
        }
        if !masks.is_empty() {
            ensure!(addon, "Conditional hair hiding requires an add-on resource");
            ensure!(
                !hair.is_empty()
                    || items.iter().any(|item| item.gender == gender
                        && item.slot == "hair"
                        && !item.alternates.is_empty()
                        && item
                            .omitted_metadata
                            .contains(&MetadataRule::AlternateVariations)),
                "Conditional hair hiding for {ped} requires at least one hair model with alternate 1 in this pack"
            );
            for target in &hair {
                if !explicit
                    .get(target)
                    .is_some_and(|excluded| masks.is_subset(excluded))
                {
                    switches.entry((target.clone(), 1)).or_default();
                }
            }
        }
        if !switches.is_empty() {
            if alternate_switches.is_none() {
                let file = format!("pedalternativevariations_{base_name}.meta");
                let mut xml = std::io::BufWriter::new(fs::File::create(tmp.path().join(&file))?);
                xml.write_all(b"<CAlternateVariations>\n  <peds>\n")?;
                alternate_switches = Some(xml);
                manifest +=
                    &format!("file '{file}'\ndata_file 'ALTERNATE_VARIATIONS_FILE' '{file}'\n");
            }
            conditional::write_switches(
                alternate_switches.as_mut().unwrap(),
                &ped,
                switches,
                &hair,
                &masks,
                &explicit,
            )?;
        }
        if !tint_objects.is_empty() {
            first_person_assets.push_str(&format!(
                "    <Item><name>{ped}</name><objects>\n{tint_objects}    </objects></Item>\n"
            ));
        }
    }
    copies.flush()?;
    if let Some(mut xml) = alternate_switches {
        xml.write_all(b"  </peds>\n</CAlternateVariations>\n")?;
        xml.flush()?;
    }
    if !first_person_assets.is_empty() {
        let file = format!("first_person_{base_name}.meta");
        fs::write(
            tmp.path().join(&file),
            format!(
                "<FirstPersonAssetDataManager>\n  <peds>\n{first_person_assets}  </peds>\n</FirstPersonAssetDataManager>\n"
            ),
        )?;
        manifest += &format!("file '{file}'\ndata_file 'PED_FIRST_PERSON_ASSET_DATA' '{file}'\n");
    }
    if !first_person.is_empty() {
        let file = format!("first_person_alternates_{base_name}.meta");
        fs::write(
            tmp.path().join(&file),
            format!(
                "<FirstPersonAlternateData>\n  <alternates>\n{first_person}  </alternates>\n</FirstPersonAlternateData>\n"
            ),
        )?;
        manifest +=
            &format!("file '{file}'\ndata_file 'PED_FIRST_PERSON_ALTERNATE_DATA' '{file}'\n");
    }
    if inspector {
        fs::write(
            tmp.path().join("inspect.lua"),
            format!(
                "local entries = {{\n{assignments}}}\n{}",
                include_str!("pack/inspect.lua")
            ),
        )?;
        manifest += "client_script 'inspect.lua'\n";
    }
    fs::write(tmp.path().join("fxmanifest.lua"), manifest)?;
    if addon {
        crate::progress::report(format_args!(
            "Verifying staged clothing metadata and stream files"
        ));
        let _t = crate::profile::span("verify");
        let borrowed = layout.archive.map(|assets| assets.borrow());
        let report =
            crate::verify::verify_staged(tmp.path(), borrowed.as_deref(), layout.inventory)
                .context("Checking staged resource")?;
        ensure!(
            report.errors.is_empty() && report.collections > 0,
            "Generated resource failed verification. {}",
            report.errors.join("\n")
        );
        build_warnings = report.warnings;
    }
    if let Some(info) = info {
        info.finish()?;
    }
    if let Some(mut file) = dump {
        file.write_all(br#"],"warnings":"#)?;
        serde_json::to_writer(&mut file, &build_warnings)?;
        file.write_all(b"}")?;
        file.flush()?;
    }
    crate::publish::install_guide(tmp.path(), name, addon, false)?;
    crate::project::publish_directory(tmp.path(), &target)?;
    Ok(target)
}

pub(crate) fn hash(name: &str) -> u32 {
    use std::num::Wrapping;
    let mut h = Wrapping(0u32);
    for b in name.bytes() {
        h += Wrapping(b as u32);
        h += h << 10;
        h ^= h >> 6;
    }
    h += h << 3;
    h ^= h >> 11;
    (h + (h << 15)).0
}
fn put(buf: &mut [u8], off: usize, n: u32) {
    buf[off..off + 4].copy_from_slice(&n.to_le_bytes())
}
fn align(v: &mut Vec<u8>) {
    v.resize(v.len().next_multiple_of(16), 0)
}

// META arrays encode the one-based block number in the low 12 bits.
fn array(dst: &mut [u8], off: usize, id: u32, block: &mut Vec<u8>, data: &[u8], stride: usize) {
    if data.is_empty() {
        return;
    }
    align(block);
    put(dst, off, ((block.len() as u32) << 12) | id);
    put(dst, off + 8, (data.len() / stride) as u32 * 65537);
    block.extend(data);
}

fn ymt(name: &str, slots: &BTreeMap<&str, Vec<&Item>>) -> Result<Vec<u8>> {
    let mut root = vec![0; 112];
    root[..2].fill(1);
    root[4..16].fill(255);
    put(&mut root, 104, hash(name));
    let mut blocks: [Vec<u8>; 9] = Default::default();
    let (mut components, mut info, mut props, mut anchors) = (vec![], vec![], vec![], vec![]);
    for (id, &slot) in SLOTS.iter().enumerate() {
        let Some(group) = slots.get(slot) else {
            continue;
        };
        ensure!(group.len() <= 255, "Too many drawables for {slot}");
        let mut draws = vec![];
        let mut counts = vec![];
        for (n, item) in group.iter().enumerate() {
            let count = item.textures.len().max(1);
            counts.push(count as u8);
            if id < 12 {
                let skin = u8::from(item.suffix == "r");
                let mut draw = [0; 48];
                draw[0] = 1 + 16 * skin;
                draw[1] = item.alternates.len() as u8;
                draw[24] = item.physics.is_some() as u8;
                array(
                    &mut draw,
                    8,
                    4,
                    &mut blocks[3],
                    &[skin, 255, 0].repeat(count),
                    3,
                );
                draws.extend(draw);
                let mut record = [0; 48];
                put(&mut record, 0, item.behavior.sound_id());
                put(&mut record, 28, item.behavior.flags);
                put(
                    &mut record,
                    4,
                    item.behavior
                        .secondary_audio
                        .unwrap_or_else(|| hash("none")),
                );
                if let Some(height) = item.heel_height().filter(|_| {
                    !item
                        .omitted_metadata
                        .contains(&crate::project::MetadataRule::Creature)
                }) {
                    put(&mut record, 24, height.to_bits());
                }
                record[44] = id as u8;
                record[45] = n as u8;
                info.extend(record);
            } else {
                let mut prop = [0; 56];
                put(&mut prop, 0, item.behavior.sound_id());
                put(&mut prop, 40, item.behavior.render);
                put(&mut prop, 44, item.behavior.flags);
                if let Some(scale) = item.hair_scale().filter(|_| {
                    !item
                        .omitted_metadata
                        .contains(&crate::project::MetadataRule::Creature)
                }) {
                    put(&mut prop, 4, (-scale).to_bits());
                }
                prop[50] = (id - 12) as u8;
                prop[51] = n as u8;
                let mut tex = vec![0; count * 12];
                for (t, v) in tex.chunks_mut(12).enumerate() {
                    v[8] = t as u8;
                    v[11] = 255;
                }
                array(&mut prop, 24, 7, &mut blocks[6], &tex, 12);
                props.extend(prop);
            }
        }
        if id < 12 {
            root[4 + id] = (components.len() / 24) as u8;
            let mut comp = [0; 24];
            comp[0] = u8::try_from(counts.iter().map(|&x| x as usize).sum::<usize>())
                .with_context(|| format!("Over 255 textures for {slot}"))?;
            array(&mut comp, 8, 3, &mut blocks[2], &draws, 48);
            components.extend(comp);
        } else {
            let mut anchor = [0; 24];
            anchor[16] = (id - 12) as u8;
            array(&mut anchor, 0, 9, &mut blocks[8], &counts, 1);
            anchors.extend(anchor);
        }
    }
    root[64] = (props.len() / 56).try_into().context("Over 255 props")?;
    array(&mut root, 16, 2, &mut blocks[1], &components, 24);
    array(&mut root, 48, 5, &mut blocks[4], &info, 48);
    array(&mut root, 72, 6, &mut blocks[5], &props, 56);
    array(&mut root, 88, 8, &mut blocks[7], &anchors, 24);
    blocks[0] = root;

    const BASE: u32 = 0x50000000;
    let mut data = vec![0; 160];
    for (off, val) in [
        (0, 0x405bc808),
        (4, 1),
        (8, BASE + 112),
        (16, 0x50524430),
        (20, 121),
        (28, 1),
        (32, BASE + 160),
        (40, BASE + 480),
        (72, 10 + 3 * 65536),
        (76, 9),
        (120, 1),
    ] {
        put(&mut data, off, val)
    }
    data.extend(SCHEMA);
    let addr = BASE + data.len() as u32;
    put(&mut data, 56, addr);
    data.extend(name.as_bytes());
    data.push(0);
    align(&mut data);
    let table = data.len();
    put(&mut data, 48, BASE + table as u32);
    data.resize(table + 144, 0);
    let types = [
        376833625, 3538495220, 1535046754, 1036962405, 1866571721, 94549140, 254518642, 2170383875,
        17,
    ];
    for (i, mut block) in blocks.into_iter().enumerate() {
        let off = table + 16 * i;
        put(&mut data, off, types[i]);
        if block.is_empty() {
            continue;
        }
        align(&mut block);
        let ptr = BASE + data.len() as u32;
        put(&mut data, off + 4, block.len() as u32);
        put(&mut data, off + 8, ptr);
        data.extend(block);
    }
    let size = data.len().max(8192).next_power_of_two();
    data.resize(size, 0);
    let mut out = b"RSC7".to_vec();
    for word in [2u32, (1 << 17) | (size.ilog2() - 13), 0x20000000] {
        out.extend(word.to_le_bytes())
    }
    let mut encoder = DeflateEncoder::new(out, flate2::Compression::default());
    encoder.write_all(&data)?;
    Ok(encoder.finish()?)
}

// GTA V CPedVariationInfo META schema. Ten structure descriptors, three enum
// descriptors and their fields. Absolute entry pointers assume offset 0xa0.
// Layout and identifiers from grzybeek/grzyClothTool's CodeWalker MetaTypes.
const SCHEMA: &[u8] = &[
    89, 6, 118, 22, 121, 54, 66, 240, 0, 3, 0, 0, 0, 0, 0, 0, 40, 2, 0, 80, 0, 0, 0, 0, 112, 0, 0,
    0, 0, 0, 14, 0, 66, 16, 104, 170, 139, 49, 215, 106, 0, 3, 0, 0, 0, 0, 0, 0, 8, 3, 0, 80, 0, 0,
    0, 0, 40, 0, 0, 0, 0, 0, 5, 0, 114, 165, 43, 15, 137, 150, 241, 164, 0, 2, 0, 0, 0, 0, 0, 0,
    88, 3, 0, 80, 0, 0, 0, 0, 12, 0, 0, 0, 0, 0, 6, 0, 3, 110, 93, 129, 164, 13, 14, 24, 0, 3, 0,
    0, 0, 0, 0, 0, 184, 3, 0, 80, 0, 0, 0, 0, 24, 0, 0, 0, 0, 0, 3, 0, 201, 159, 65, 111, 210, 162,
    43, 220, 0, 2, 0, 0, 0, 0, 0, 0, 232, 3, 0, 80, 0, 0, 0, 0, 48, 0, 0, 0, 0, 0, 11, 0, 244, 38,
    233, 210, 31, 20, 165, 120, 0, 3, 0, 0, 0, 0, 0, 0, 152, 4, 0, 80, 0, 0, 0, 0, 24, 0, 0, 0, 0,
    0, 3, 0, 98, 244, 126, 91, 190, 54, 101, 7, 0, 3, 0, 0, 0, 0, 0, 0, 200, 4, 0, 80, 0, 0, 0, 0,
    48, 0, 0, 0, 0, 0, 5, 0, 243, 156, 85, 133, 7, 190, 85, 30, 0, 0, 0, 0, 0, 0, 0, 0, 24, 5, 0,
    80, 0, 0, 0, 0, 24, 0, 0, 0, 0, 0, 1, 0, 101, 202, 206, 61, 226, 127, 172, 254, 0, 0, 0, 0, 0,
    0, 0, 0, 40, 5, 0, 80, 0, 0, 0, 0, 3, 0, 0, 0, 0, 0, 2, 0, 148, 180, 162, 5, 110, 89, 251, 120,
    0, 3, 0, 0, 0, 0, 0, 0, 72, 5, 0, 80, 0, 0, 0, 0, 56, 0, 0, 0, 0, 0, 11, 0, 100, 166, 180, 52,
    150, 205, 243, 206, 248, 5, 0, 80, 0, 0, 0, 0, 14, 0, 0, 0, 0, 0, 0, 0, 61, 201, 243, 168, 19,
    113, 11, 78, 104, 6, 0, 80, 0, 0, 0, 0, 14, 0, 0, 0, 0, 0, 0, 0, 215, 237, 28, 251, 161, 82,
    128, 92, 216, 6, 0, 80, 0, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 108, 228, 160, 73, 0, 0, 0, 0, 1,
    0, 0, 0, 0, 0, 0, 0, 112, 138, 146, 243, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 123, 3, 79, 54, 2,
    0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 31, 249, 202, 18, 3, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0,
    0, 0, 0, 0, 0, 17, 0, 0, 0, 0, 0, 0, 0, 40, 226, 155, 178, 4, 0, 0, 0, 80, 0, 4, 0, 12, 0, 0,
    0, 0, 1, 0, 0, 0, 0, 0, 0, 5, 0, 0, 0, 244, 38, 233, 210, 79, 156, 72, 226, 16, 0, 0, 0, 82, 0,
    6, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 5, 0, 0, 0, 223, 99, 23, 15, 153, 152, 4, 127, 32, 0,
    0, 0, 82, 0, 8, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 5, 0, 0, 0, 201, 159, 65, 111, 59, 42,
    83, 35, 48, 0, 0, 0, 82, 0, 10, 0, 0, 0, 0, 0, 216, 173, 144, 133, 64, 0, 0, 0, 5, 0, 0, 0, 66,
    16, 104, 170, 162, 110, 86, 139, 104, 0, 0, 0, 74, 0, 0, 0, 0, 0, 0, 0, 95, 33, 225, 154, 0, 0,
    0, 0, 17, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 5, 0, 0, 0, 148, 180, 162, 5, 73, 13,
    160, 232, 8, 0, 0, 0, 82, 0, 1, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 5, 0, 0, 0, 3, 110, 93,
    129, 250, 48, 173, 9, 24, 0, 0, 0, 82, 0, 3, 0, 0, 0, 0, 0, 213, 244, 122, 129, 0, 0, 0, 0,
    101, 0, 32, 0, 0, 0, 0, 0, 200, 156, 3, 114, 4, 0, 0, 0, 101, 0, 32, 0, 0, 0, 0, 0, 195, 135,
    107, 106, 8, 0, 0, 0, 17, 0, 0, 0, 0, 0, 0, 0, 249, 221, 136, 115, 9, 0, 0, 0, 17, 0, 0, 0, 0,
    0, 0, 0, 138, 72, 169, 227, 10, 0, 0, 0, 17, 0, 0, 0, 0, 0, 0, 0, 23, 109, 137, 54, 11, 0, 0,
    0, 17, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 17, 0, 0, 0, 0, 0, 0, 0, 90, 246, 86, 136,
    0, 0, 0, 0, 82, 0, 0, 0, 0, 0, 0, 0, 137, 202, 25, 112, 16, 0, 0, 0, 98, 0, 0, 0, 61, 201, 243,
    168, 239, 140, 208, 47, 0, 0, 0, 0, 74, 0, 0, 0, 0, 0, 0, 0, 40, 125, 80, 252, 4, 0, 0, 0, 74,
    0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 33, 0, 0, 0, 0, 0, 0, 0, 157, 82, 174, 7, 8, 0, 0,
    0, 80, 0, 0, 0, 5, 0, 0, 0, 114, 104, 210, 103, 28, 0, 0, 0, 21, 0, 0, 0, 0, 0, 0, 0, 213, 244,
    122, 129, 32, 0, 0, 0, 101, 0, 32, 0, 0, 0, 0, 0, 200, 156, 3, 114, 36, 0, 0, 0, 101, 0, 32, 0,
    0, 0, 0, 0, 92, 129, 50, 96, 40, 0, 0, 0, 100, 0, 16, 0, 100, 166, 180, 52, 139, 60, 16, 126,
    42, 0, 0, 0, 19, 0, 0, 0, 0, 0, 0, 0, 157, 87, 47, 209, 44, 0, 0, 0, 17, 0, 0, 0, 0, 0, 0, 0,
    191, 39, 31, 250, 45, 0, 0, 0, 17, 0, 0, 0, 0, 0, 0, 0, 139, 67, 245, 200, 0, 0, 0, 0, 17, 0,
    0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 5, 0, 0, 0, 98, 244, 126, 91, 81, 131, 172, 104, 8,
    0, 0, 0, 82, 0, 1, 0, 0, 0, 0, 0, 67, 226, 207, 174, 0, 0, 0, 0, 17, 0, 0, 0, 0, 0, 0, 0, 186,
    31, 67, 167, 1, 0, 0, 0, 17, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 5, 0, 0, 0, 101, 202,
    206, 61, 42, 34, 146, 74, 8, 0, 0, 0, 82, 0, 2, 0, 0, 0, 0, 0, 179, 141, 230, 146, 24, 0, 0, 0,
    5, 0, 0, 0, 243, 156, 85, 133, 97, 163, 147, 168, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 195, 135,
    107, 106, 0, 0, 0, 0, 17, 0, 0, 0, 0, 0, 0, 0, 23, 109, 137, 54, 1, 0, 0, 0, 17, 0, 0, 0, 0, 0,
    0, 0, 59, 61, 214, 191, 0, 0, 0, 0, 74, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 33, 0, 0,
    0, 0, 0, 0, 0, 101, 103, 49, 56, 4, 0, 0, 0, 80, 0, 1, 0, 5, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0,
    5, 0, 0, 0, 114, 165, 43, 15, 138, 52, 184, 243, 24, 0, 0, 0, 82, 0, 3, 0, 0, 0, 0, 0, 192,
    230, 178, 252, 40, 0, 0, 0, 99, 0, 3, 0, 215, 237, 28, 251, 45, 183, 150, 63, 44, 0, 0, 0, 21,
    0, 0, 0, 0, 0, 0, 0, 114, 104, 210, 103, 48, 0, 0, 0, 19, 0, 0, 0, 0, 0, 0, 0, 220, 43, 203,
    162, 50, 0, 0, 0, 17, 0, 0, 0, 0, 0, 0, 0, 236, 247, 132, 227, 51, 0, 0, 0, 17, 0, 0, 0, 0, 0,
    0, 0, 145, 122, 136, 172, 52, 0, 0, 0, 17, 0, 0, 0, 0, 0, 0, 0, 247, 29, 108, 28, 255, 255,
    255, 255, 36, 245, 26, 69, 0, 0, 0, 0, 3, 171, 134, 41, 1, 0, 0, 0, 246, 92, 244, 173, 2, 0, 0,
    0, 42, 73, 253, 220, 3, 0, 0, 0, 212, 72, 3, 194, 4, 0, 0, 0, 162, 81, 126, 166, 5, 0, 0, 0,
    209, 241, 30, 137, 6, 0, 0, 0, 133, 213, 164, 90, 7, 0, 0, 0, 14, 58, 29, 224, 8, 0, 0, 0, 42,
    60, 175, 62, 9, 0, 0, 0, 56, 222, 112, 216, 10, 0, 0, 0, 102, 75, 163, 141, 11, 0, 0, 0, 90,
    226, 228, 54, 12, 0, 0, 0, 28, 51, 108, 142, 0, 0, 0, 0, 222, 89, 18, 67, 1, 0, 0, 0, 67, 115,
    36, 7, 2, 0, 0, 0, 27, 56, 30, 121, 3, 0, 0, 0, 58, 2, 247, 5, 4, 0, 0, 0, 212, 116, 40, 220,
    5, 0, 0, 0, 0, 103, 191, 55, 6, 0, 0, 0, 97, 74, 109, 67, 7, 0, 0, 0, 190, 111, 160, 165, 8, 0,
    0, 0, 168, 231, 156, 65, 9, 0, 0, 0, 57, 35, 223, 105, 10, 0, 0, 0, 28, 209, 12, 36, 11, 0, 0,
    0, 118, 202, 149, 140, 12, 0, 0, 0, 125, 222, 172, 39, 13, 0, 0, 0, 100, 250, 250, 223, 0, 0,
    0, 0, 26, 57, 163, 222, 1, 0, 0, 0, 3, 124, 104, 202, 2, 0, 0, 0,
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn frozen_labels_match_original_lookups_on_sparse_imports() {
        let mut item = Item {
            textures: vec![String::new(); 6],
            texture_labels: BTreeMap::from([(0, "edit".into()), (2, String::new())]),
            reserved_textures: [3].into_iter().collect(),
            durty_origin: Some(Box::new(crate::dct::Origin {
                creator: None,
                model: String::new(),
                drawable: 0,
                slot: String::new(),
                gender: String::new(),
                textures: vec![
                    (3, "reserved".into()),
                    (1, "first".into()),
                    (1, "duplicate".into()),
                    (2, "erased".into()),
                    (0, "old".into()),
                    (8, "out of range".into()),
                ],
                changed_at_import: Vec::new(),
            })),
            ..Default::default()
        };
        let expected = (0..item.textures.len())
            .map(|i| (i, item.texture_label(i).unwrap_or_default().to_owned()))
            .collect::<BTreeMap<_, _>>();
        item.freeze_texture_labels();
        assert_eq!(item.texture_labels, expected);
    }

    #[test]
    fn large_collection_order_and_oversized_preflight() {
        let normal = Item {
            textures: vec![String::new(); 28],
            ..Default::default()
        };
        let oversized = Item {
            textures: vec![String::new(); 256],
            ..Default::default()
        };
        let mut group = vec![&normal; 100_000];
        group[9] = &oversized;
        let pages = collections(BTreeMap::from([("jbib", group)]));
        assert_eq!(pages.len(), 1 + 1 + 99_990_usize.div_ceil(9));
        assert_eq!(pages[0]["jbib"].len(), 9);
        assert_eq!(pages[1]["jbib"].len(), 1);
        assert!(std::ptr::eq(pages[1]["jbib"][0], &oversized));
        assert_eq!(
            pages.iter().map(|page| page["jbib"].len()).sum::<usize>(),
            100_000
        );
    }

    #[test]
    fn cancel_import_during_walk() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("jbib_000_u.ydd");
        fs::write(&path, [1])?;
        let handle = crate::progress::Cancellation::default();
        let status = crate::progress::Progress::default();
        let guard = status.lock().unwrap();
        std::thread::scope(|scope| {
            let worker = scope.spawn(|| {
                handle.clone().attach();
                crate::progress::attach(status.clone());
                scan_paths(&[path.clone(), path.clone()], "male")
            });
            while std::sync::Arc::strong_count(&status) == 1 && !worker.is_finished() {
                std::thread::yield_now();
            }
            handle.cancel();
            drop(guard);
            assert!(
                worker
                    .join()
                    .unwrap()
                    .unwrap_err()
                    .to_string()
                    .contains("Cancelled")
            );
        });
        assert_eq!(scan_paths(&[path], "male")?.0.len(), 1);
        Ok(())
    }

    #[test]
    fn single_and_overlapping_scan_roots_match() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let folder = dir.path().join("mp_f_freemode_01_pack");
        fs::create_dir(&folder)?;
        for file in [
            "jbib_000_u.ydd",
            "jbib_diff_000_a_uni.ytd",
            "mp_m_freemode_01_demo^jbib_000_u.ydd",
        ] {
            fs::write(folder.join(file), [1])?;
        }
        let single = scan_paths(&[dir.path().to_owned()], "male")?;
        let overlap = scan_paths(&[dir.path().to_owned(), folder], "male")?;
        assert_eq!(
            serde_json::to_value(&single)?,
            serde_json::to_value(&overlap)?
        );
        assert_eq!(single.0.len(), 2);
        assert_eq!(single.0[0].gender, "female");
        assert_eq!(single.0[0].source_group, "mp_f_freemode_01_pack");
        assert_eq!(single.0[1].gender, "male");
        assert_eq!(
            single.0[1].source_group,
            "mp_f_freemode_01_pack/mp_m_freemode_01_demo"
        );
        Ok(())
    }

    #[test]
    fn replacement_resource_preserves_texture_letters_with_or_without_artwork() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("source");
        let stream = source.join("stream");
        fs::create_dir_all(&stream)?;
        fs::write(source.join("fxmanifest.lua"), "game 'gta5'")?;
        fs::write(stream.join("mp_m_freemode_01^jbib_007_u.ydd"), b"model")?;
        let png = dir.path().join("color.png");
        image::RgbaImage::from_pixel(8, 8, image::Rgba([255; 4])).save(&png)?;
        for letter in ['b', 'd'] {
            let stem = format!("jbib_diff_007_{letter}_uni");
            let file = stream.join(format!("mp_m_freemode_01^{stem}.ytd"));
            crate::texture::write_clothing_ytd(&png, &stem, &file)?;
        }
        for (name, mode) in [
            ("replace", Some(false)),
            ("auto", None),
            ("addon", Some(true)),
        ] {
            let scratch = tempfile::tempdir()?;
            let mut ink = crate::tattoo::Recovered::default();
            let (items, mut warnings) = scan_import(
                std::slice::from_ref(&source),
                "male",
                mode.unwrap_or(true).then_some((scratch.path(), &mut ink)),
                None,
                (mode == Some(false)).then_some(scratch.path()),
            )?;
            let mut project = crate::project::Project {
                items,
                ..Default::default()
            };
            project.recover_resource_settings(&source, mode, &mut warnings);
            assert_eq!(project.addon, mode == Some(true));
            let item = &project.items[0];
            assert_eq!(item.texture_gaps, [0, 2].into());
            assert_eq!(item.reserved_textures, item.texture_gaps);
            let out = export(dir.path(), name, project.addon, &project.items)?.join("stream");
            for letter in ['a', 'b', 'c', 'd'] {
                let original = format!("mp_m_freemode_01^jbib_diff_007_{letter}_uni.ytd");
                let file = if project.addon {
                    out.join(format!(
                        "mp_m_freemode_01_addon^jbib_diff_000_{letter}_uni.ytd"
                    ))
                } else {
                    out.join(&original)
                };
                if matches!(letter, 'b' | 'd') {
                    assert_eq!(fs::read(file)?, fs::read(stream.join(original))?);
                } else {
                    assert_eq!(file.exists(), project.addon);
                }
            }
        }
        Ok(())
    }

    #[test]
    fn collection_limits() {
        let item = Item::default();
        for count in [127, 128, 129] {
            let pages = collections(BTreeMap::from([("jbib", vec![&item; count])]));
            assert_eq!(pages.len(), count.div_ceil(128));
            assert_eq!(pages[0]["jbib"].len(), count.min(128));
            if count == 129 {
                assert_eq!(pages[1]["jbib"].len(), 1);
            }
        }
        let textured = Item {
            textures: vec![String::new(); 3],
            ..Default::default()
        };
        let pages = collections(BTreeMap::from([
            ("jbib", vec![&textured; 86]),
            ("p_head", vec![&item; 128]),
            ("p_eyes", vec![&item; 128]),
        ]));
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0]["jbib"].len(), 85);
        assert_eq!(pages[0]["p_head"].len(), 127);
        assert_eq!(pages[1]["p_head"].len(), 1);
        assert_eq!(pages[1]["jbib"].len(), 1);
        for slots in pages {
            ymt("pack", &slots).unwrap();
        }
    }
    #[test]
    fn expansion_paginates_overflow_after_all_original_drawables() -> Result<()> {
        let mut project = crate::project::Project {
            addon: true,
            ..Default::default()
        };
        for count in [27].into_iter().chain([26; 17]).chain([21]) {
            project.items.push(Item {
                gender: "male".into(),
                slot: "jbib".into(),
                textures: vec![String::new(); count],
                ..Default::default()
            });
        }
        let rows = export_items(&project.items, true)?;
        let pages = collections(BTreeMap::from([(
            "jbib",
            rows.iter().map(AsRef::as_ref).collect(),
        )]));
        let totals: Vec<_> = pages
            .iter()
            .map(|page| {
                page["jbib"]
                    .iter()
                    .map(|row| row.textures.len())
                    .sum::<usize>()
            })
            .collect();
        assert_eq!(totals, [234, 255, 1]);
        let estimate = estimate_expansion(&project);
        assert_eq!(estimate.collections, pages.len());
        assert_eq!(estimate.exported_drawables, rows.len());
        assert_eq!(estimate.overflow_garments, 1);
        Ok(())
    }

    #[test]
    fn split_export() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        fs::write(p.join("jbib_000_u.ydd"), [1]).unwrap();
        let items = scan(p, "male").unwrap();
        let dest = export(p, "pack", true, &vec![items[0].clone(); 129]).unwrap();
        for suffix in [
            "pack^jbib_127_u.ydd",
            "pack_02^jbib_000_u.ydd",
            "pack.ymt",
            "pack_02.ymt",
        ] {
            assert!(
                dest.join(format!("stream/mp_m_freemode_01_{suffix}"))
                    .exists()
            );
        }
        let manifest = fs::read_to_string(dest.join("fxmanifest.lua")).unwrap();
        assert_eq!(manifest.matches("SHOP_PED_APPAREL_META_FILE").count(), 2);
    }
    #[test]
    fn mixed_pack() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        for file in [
            "mp_m_freemode_01^jbib_022_r.ydd",
            "mp_m_freemode_01^jbib_diff_022_a_whi.ytd",
            "mp_f_freemode_01_p^p_head_010.ydd",
        ] {
            fs::write(p.join(file), [1]).unwrap()
        }
        let items = scan(p, "male").unwrap();
        assert_eq!(items.len(), 2);
        let dest = export(p, "pack", true, &items).unwrap();
        assert!(
            dest.join("stream/mp_m_freemode_01_pack^jbib_diff_000_a_whi.ytd")
                .exists()
        );
        assert!(
            dest.join("stream/mp_f_freemode_01_p_pack^p_head_000.ydd")
                .exists()
        );
        for sex in ["m", "f"] {
            let file =
                fs::read(dest.join(format!("stream/mp_{sex}_freemode_01_pack.ymt"))).unwrap();
            assert_eq!(&file[..4], b"RSC7");
            let mut bytes = vec![];
            flate2::read::DeflateDecoder::new(&file[16..])
                .read_to_end(&mut bytes)
                .unwrap();
            let pointer = |off: usize| {
                u32::from_le_bytes(bytes[off..off + 4].try_into().unwrap()) as usize - 0x50000000
            };
            let root = pointer(pointer(48) + 8);
            assert_eq!(bytes[root + 64], u8::from(sex == "f"));
            assert_eq!(bytes[root + 15], if sex == "m" { 0 } else { 255 });
        }
        assert!(export(p, "../escape", false, &items).is_err());
        assert!(export(p, "pack", true, &items).is_err());
        let replacement = export(p, "replacement", false, &items).unwrap();
        assert!(
            replacement
                .join("stream/mp_m_freemode_01^jbib_022_r.ydd")
                .exists()
        );
    }

    #[test]
    fn loose_and_resource() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        let folder = p.join("stream").join("mp_f_freemode_01_demo");
        fs::create_dir_all(&folder).unwrap();
        let files = [
            "feet_008_u.ydd",
            "feet_008_u_1.ydd",
            "feet_008_u.yld",
            "feet_diff_008_b_uni.ytd",
            "feet_diff_008_a_uni.ytd",
            "hair_diff_001_a_uni.ytd",
        ]
        .map(|s| folder.join(s));
        for (n, path) in files.iter().enumerate() {
            fs::write(path, [n as u8]).unwrap();
        }
        let (mut items, warnings) = scan_paths(&files, "male").unwrap();
        assert_eq!(warnings.len(), 1);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].gender, "female");
        assert_eq!(items[0].alternates.len(), 1);
        assert!(items[0].textures[0].ends_with("_a_uni.ytd"));
        items[0].tags.push("high-heels".into());
        let dest = export_with_inspector(p, "demo", true, &items, true, Layout::default()).unwrap();
        let manifest = fs::read_to_string(dest.join("fxmanifest.lua")).unwrap();
        assert!(manifest.contains("PED_FIRST_PERSON_ALTERNATE_DATA"));
        assert!(manifest.contains("client_script 'inspect.lua'"));
        let xml = fs::read_to_string(dest.join("first_person_alternates_demo.meta")).unwrap();
        assert!(xml.contains("mp_f_freemode_01_demo/feet_000_u"));
        let data = fs::read(dest.join("stream/mp_creaturemetadata_f_demo.ymt")).unwrap();
        assert!(data.starts_with(b"RBF0"));
        assert!(data.windows(2).any(|v| v == 28462u16.to_le_bytes()));
        let round = scan(&dest, "male").unwrap();
        assert_eq!(round.len(), 1);
        assert_eq!(round[0].source_group, "stream/mp_f_freemode_01_demo");
        let contents = |paths: &[String]| {
            paths
                .iter()
                .map(|path| fs::read(path).unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(contents(&round[0].alternates), [[1]]);
        assert_eq!(contents(round[0].physics.as_slice()), [[2]]);
        assert_eq!(contents(&round[0].textures), [[4], [3]]);
    }

    #[test]
    fn conditional_drawables_resolve_after_reordering_and_paging() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("fixture.ydd");
        fs::write(&model, b"fixture")?;
        let model = model.to_string_lossy().into_owned();
        let item = || Item {
            gender: "female".into(),
            slot: "jbib".into(),
            model: model.clone(),
            ..Default::default()
        };
        let mut items = (0..129).map(|_| item()).collect::<Vec<_>>();
        items.push(Item {
            slot: "uppr".into(),
            ..item()
        });
        items[128].alternates.push(model.clone());
        assert!(set_conditional_alternation(&mut items, 0, 128, true).is_err());
        set_conditional_alternation(&mut items, 129, 128, true)?;
        set_conditional_alternation(&mut items, 129, 128, true)?;
        assert_eq!(conditional_alternations(&items)?, [(129, 128)]);
        assert!(export(dir.path(), "replacement", false, &items).is_err());

        let output = export(dir.path(), "first", true, &items)?;
        let xml = fs::read_to_string(output.join("pedalternativevariations_first.meta"))?;
        assert!(xml.contains("<dlcNameHash>first_02</dlcNameHash><component value=\"11\"/><index value=\"0\"/><alt value=\"1\"/>"));
        assert!(xml.contains(
            "<dlcNameHash>first</dlcNameHash><component value=\"3\"/><index value=\"0\"/>"
        ));
        assert!(crate::verify::verify_pack(&output)?.errors.is_empty());

        let mut copies = items.clone();
        copies.swap(0, 128);
        assert_eq!(conditional_alternations(&copies)?, [(129, 0)]);
        let output = export(dir.path(), "second", true, &copies)?;
        let xml = fs::read_to_string(output.join("pedalternativevariations_second.meta"))?;
        assert!(xml.contains("<dlcNameHash>second</dlcNameHash><component value=\"11\"/><index value=\"0\"/><alt value=\"1\"/>"));
        assert!(xml.contains(
            "<dlcNameHash>second</dlcNameHash><component value=\"3\"/><index value=\"0\"/>"
        ));
        assert!(crate::verify::verify_pack(&output)?.errors.is_empty());

        let mut missing = vec![items[128].clone()];
        assert!(
            conditional_alternations(&missing)
                .unwrap_err()
                .to_string()
                .contains("Missing conditional trigger")
        );
        assert!(export(dir.path(), "missing", true, &missing).is_err());
        assert!(!dir.path().join("missing").exists());
        missing.push(items[129].clone());
        missing.push(items[129].clone());
        assert!(
            conditional_alternations(&missing)
                .unwrap_err()
                .to_string()
                .contains("Duplicate conditional ID")
        );
        let mut conflicting = items.clone();
        conflicting[128].gender = "male".into();
        assert!(conditional_alternations(&conflicting).is_err());
        conflicting[128].gender = "female".into();
        conflicting[128].alternates.clear();
        assert!(conditional_alternations(&conflicting).is_err());
        set_conditional_alternation(&mut conflicting, 129, 128, false)?;
        assert!(conditional_alternations(&conflicting)?.is_empty());
        Ok(())
    }

    #[test]
    fn numbered_conditional_alternates_export_and_verify() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("drawable.ydd");
        let bytes = std::env::var_os("VCLOTH_ALTERNATE_SAMPLE")
            .map(fs::read)
            .transpose()?
            .unwrap_or_else(|| b"model".to_vec());
        fs::write(&model, &bytes)?;
        let item = |slot: &str| Item {
            gender: "female".into(),
            slot: slot.into(),
            model: model.to_string_lossy().into_owned(),
            ..Default::default()
        };
        let mut items = vec![item("berd"), item("uppr"), item("hair"), item("berd")];
        items[0].set_hides_hair(true);
        items[3].set_hides_hair(true);
        items[2].alternates = vec![model.to_string_lossy().into_owned(); 3];
        set_conditional_alternation(&mut items, 0, 2, true)?;
        set_conditional_switch(&mut items, 0, 2, 2, true)?;
        set_conditional_switch(&mut items, 1, 2, 3, true)?;
        assert_eq!(
            conditional_switches(&items)?
                .iter()
                .map(|rule| rule.alternate)
                .collect::<Vec<_>>(),
            [2, 3]
        );
        let mut unlinked = items.clone();
        set_conditional_switch(&mut unlinked, 0, 2, 1, false)?;
        assert_eq!(conditional_switches(&unlinked)?.len(), 1);
        assert!(
            unlinked[0]
                .tags
                .iter()
                .all(|tag| !tag.starts_with("conditional-id:"))
        );
        assert!(set_conditional_switch(&mut items, 0, 2, 4, true).is_err());
        let output = export(dir.path(), "multi", true, &items)?;
        let conditional = output.join("pedalternativevariations_multi.meta");
        let xml = fs::read_to_string(&conditional)?;
        let doc = roxmltree::Document::parse(&xml)?;
        let assignments = doc
            .descendants()
            .filter(|node| node.has_tag_name("alt"))
            .map(|node| {
                let trigger = node
                    .parent()
                    .unwrap()
                    .children()
                    .find(|node| node.has_tag_name("sourceAssets"))
                    .unwrap()
                    .children()
                    .find(|node| node.has_tag_name("Item"))
                    .unwrap();
                let value = |name| {
                    trigger
                        .children()
                        .find(|node| node.has_tag_name(name))
                        .unwrap()
                        .attribute("value")
                        .unwrap()
                };
                (
                    node.attribute("value").unwrap(),
                    value("component"),
                    value("index"),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            assignments,
            [("1", "1", "1"), ("2", "1", "0"), ("3", "3", "0")]
        );
        let prior = fs::read_to_string(output.join("first_person_alternates_multi.meta"))?;
        assert_eq!(prior.matches("<alternate ").count(), 1);
        assert!(prior.contains("<alternate value=\"1\"/>"));
        let scanned = scan(&output, "female")?;
        let hair = scanned.iter().find(|item| item.slot == "hair").unwrap();
        assert_eq!(hair.alternates.len(), 3);
        for (index, path) in hair.alternates.iter().enumerate() {
            assert!(path.ends_with(&format!("^hair_000_u_{}.ydd", index + 1)));
            assert_eq!(fs::read(path)?, bytes);
        }

        let collision = xml.replace(
            "<component value=\"3\"/><index value=\"0\"/></Item>",
            "<component value=\"1\"/><index value=\"0\"/></Item>",
        );
        fs::write(&conditional, collision)?;
        let errors = crate::verify::verify_pack(&output)?.errors;
        assert!(
            errors
                .iter()
                .any(|error| error.contains("conflicting alternates")),
            "{errors:?}"
        );
        fs::write(&conditional, &xml)?;
        fs::remove_file(&hair.alternates[1])?;
        let errors = crate::verify::verify_pack(&output)?.errors;
        assert!(
            errors
                .iter()
                .any(|error| error.contains("hair_000_u_2.ydd")),
            "{errors:?}"
        );
        assert!(
            scan(&output, "female")
                .unwrap_err()
                .to_string()
                .contains("Missing alternate 2")
        );

        let mut missing_target = items.clone();
        missing_target[2].alternates.truncate(2);
        assert!(
            conditional_switches(&missing_target)
                .unwrap_err()
                .to_string()
                .contains("does not define alternate 3")
        );
        assert!(export(dir.path(), "missing_target", true, &missing_target).is_err());
        assert!(!dir.path().join("missing_target").exists());
        Ok(())
    }

    #[test]
    fn alternate_removal_compacts_rules_across_three_collections() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("base.ydd");
        fs::write(&model, [0; 4])?;
        let item = |slot: &str| Item {
            gender: "female".into(),
            slot: slot.into(),
            model: model.to_string_lossy().into_owned(),
            ..Default::default()
        };
        let mut items: Vec<_> = std::iter::repeat_with(|| item("uppr"))
            .take(129)
            .chain(std::iter::repeat_with(|| item("jbib")).take(257))
            .chain(std::iter::once(item("accs")))
            .collect();
        let target = 385;
        let other = 386;
        for number in 1..=3 {
            let path = dir.path().join(format!("alt_{number}.ydd"));
            fs::write(&path, [number; 4])?;
            items[target]
                .alternates
                .push(path.to_string_lossy().into_owned());
        }
        items[other]
            .alternates
            .push(model.to_string_lossy().into_owned());
        set_conditional_switch(&mut items, 0, target, 2, true)?;
        set_conditional_switch(&mut items, 1, target, 2, true)?;
        set_conditional_switch(&mut items, 128, target, 3, true)?;
        set_conditional_switch(&mut items, 0, other, 1, true)?;
        let retained_trigger = items[128].tags.clone();

        let start = export(dir.path(), "before", true, &items)?;
        let xml = fs::read_to_string(start.join("pedalternativevariations_before.meta"))?;
        assert!(xml.contains("<dlcNameHash>before_03</dlcNameHash><component value=\"11\"/><index value=\"0\"/><alt value=\"3\"/>"));
        assert!(xml.contains(
            "<dlcNameHash>before_02</dlcNameHash><component value=\"3\"/><index value=\"0\"/>"
        ));
        let report = crate::verify::verify_pack(&start)?;
        assert!(report.errors.is_empty(), "{report:?}");

        assert!(remove_alternate(&mut items, target, 2)?.ends_with("alt_2.ydd"));
        assert_eq!(items[128].tags, retained_trigger);
        assert!(
            !items[0].tags.is_empty(),
            "trigger is still used by another target"
        );
        assert!(items[1].tags.is_empty(), "orphaned trigger ID");
        assert_eq!(
            conditional_switches(&items)?,
            [
                conditional::ConditionalSwitch {
                    source: 0,
                    target: other,
                    alternate: 1
                },
                conditional::ConditionalSwitch {
                    source: 128,
                    target,
                    alternate: 2
                },
            ]
        );
        let output = export(dir.path(), "after", true, &items)?;
        assert_eq!(
            fs::read(output.join("stream/mp_f_freemode_01_after_03^jbib_000_u_2.ydd"))?,
            [3; 4]
        );
        assert!(
            !output
                .join("stream/mp_f_freemode_01_after_03^jbib_000_u_3.ydd")
                .exists()
        );
        let report = crate::verify::verify_pack(&output)?;
        assert!(report.errors.is_empty(), "{report:?}");

        // Deleting an item removes its outgoing links even when they selected
        // a numbered alternate, and deleting a target retires unused IDs.
        remove_conditional_item(&mut items, 128)?;
        assert_eq!(conditional_switches(&items)?.len(), 1);
        remove_conditional_item(&mut items, other - 1)?;
        assert!(items[0].tags.is_empty());
        assert!(conditional_switches(&items)?.is_empty());
        Ok(())
    }

    #[test]
    fn scans_alternates_in_numeric_order_and_accepts_prop_suffix() -> Result<()> {
        let dir = tempfile::tempdir()?;
        for name in ["hair_000_u.ydd", "p_head_000.ydd", "p_head_000_1.ydd"] {
            fs::write(dir.path().join(name), name)?;
        }
        for number in 1..=10 {
            fs::write(
                dir.path().join(format!("hair_000_u_{number}.ydd")),
                [number],
            )?;
        }
        let items = scan(dir.path(), "male")?;
        let hair = items.iter().find(|item| item.slot == "hair").unwrap();
        assert_eq!(
            hair.alternates
                .iter()
                .map(fs::read)
                .collect::<std::io::Result<Vec<_>>>()?,
            (1..=10).map(|n| vec![n]).collect::<Vec<_>>()
        );
        let prop = items.iter().find(|item| item.slot == "p_head").unwrap();
        assert!(prop.alternates[0].ends_with("p_head_000_1.ydd"));
        Ok(())
    }

    #[test]
    fn clothing_expressions_and_conditional_hair_are_exported() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("asset.ydd");
        fs::write(&model, b"fixture")?;
        let model = model.to_string_lossy().into_owned();
        let item = |slot: &str| Item {
            gender: "female".into(),
            slot: slot.into(),
            model: model.clone(),
            ..Item::default()
        };
        let mut feet = item("feet");
        feet.behavior.audio = Some("shoe_high_heels".into());
        feet.behavior.flags = 513;
        for value in [-3.0, -0.01, 0., 3.] {
            feet.set_heel_height(Some(value))?;
            assert_eq!(feet.heel_height(), Some(value));
            assert!(feet.set_heel_height(Some(-3.01)).is_err());
            assert_eq!(feet.heel_height(), Some(value));
        }
        feet.set_heel_height(Some(1.25))?;
        assert_eq!(feet.heel_height(), Some(1.25));
        assert!(feet.set_heel_height(Some(f32::NAN)).is_err());
        assert_eq!(feet.heel_height(), Some(1.25));
        let mut hat = item("p_head");
        hat.behavior = Behavior {
            audio: Some("cloth_default".into()),
            pending_durty_audio: None,
            secondary_audio: None,
            flags: 65536,
            render: 2,
        };
        hat.set_hair_scale(Some(1.0))?;
        let mut mask = item("berd");
        mask.set_hides_hair(true);
        let mut hair = item("hair");
        hair.alternates.push(model);
        let dest = export(dir.path(), "effects", true, &[feet, hat, mask, hair])?;
        let manifest = fs::read_to_string(dest.join("fxmanifest.lua"))?;
        assert!(manifest.contains(
            "data_file 'ALTERNATE_VARIATIONS_FILE' 'pedalternativevariations_effects.meta'"
        ));
        let xml = fs::read_to_string(dest.join("pedalternativevariations_effects.meta"))?;
        let doc = roxmltree::Document::parse(&xml)?;
        let condition = doc
            .descendants()
            .find(|node| node.has_tag_name("sourceAssets"))
            .unwrap();
        assert_eq!(
            condition
                .descendants()
                .find(|node| node.has_tag_name("component"))
                .and_then(|node| node.attribute("value")),
            Some("1")
        );
        assert_eq!(
            condition
                .descendants()
                .find(|node| node.has_tag_name("dlcNameHash"))
                .and_then(|node| node.text()),
            Some("effects")
        );
        assert!(
            dest.join("stream/mp_f_freemode_01_effects^hair_000_u_1.ydd")
                .is_file()
        );
        let variation = fs::read(dest.join("stream/mp_f_freemode_01_effects.ymt"))?;
        let mut meta = Vec::new();
        flate2::read::DeflateDecoder::new(&variation[16..]).read_to_end(&mut meta)?;
        let word = |offset: usize| u32::from_le_bytes(meta[offset..offset + 4].try_into().unwrap());
        let address = |offset| (word(offset) & 0x0fff_ffff) as usize;
        let table = address(48);
        let component_info = address(table + 4 * 16 + 8);
        let feet_info = component_info + 2 * 48;
        assert_eq!(word(feet_info), hash("shoe_high_heels"));
        assert_eq!(word(feet_info + 4), hash("none"));
        assert_eq!(word(feet_info + 28), 513);
        assert_eq!(word(feet_info + 24), 1.25_f32.to_bits());
        let props = address(table + 5 * 16 + 8);
        assert_eq!(word(props), hash("cloth_default"));
        assert_eq!(word(props + 40), 2);
        assert_eq!(word(props + 44), 65536);
        assert_eq!(word(props + 4), (-1.0_f32).to_bits());
        let rbf = fs::read(dest.join("stream/mp_creaturemetadata_f_effects.ymt"))?;
        assert!(rbf.windows(2).any(|bytes| bytes == 28462u16.to_le_bytes()));
        assert!(rbf.windows(2).any(|bytes| bytes == 13201u16.to_le_bytes()));
        Ok(())
    }

    #[test]
    fn mixed_boundaries_repeatable() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        let mut items = Vec::new();
        for n in 0..129 {
            let model = p.join(format!("{n}.ydd"));
            let texture = p.join(format!("{n}.ytd"));
            fs::write(&model, [n as u8]).unwrap();
            fs::write(&texture, [255 - n as u8]).unwrap();
            items.push(Item {
                gender: "male".into(),
                slot: "jbib".into(),
                model: model.to_string_lossy().into_owned(),
                textures: vec![texture.to_string_lossy().into_owned()],
                ..Default::default()
            });
        }
        for count in [127, 128, 129] {
            let mut input = items[..count].to_vec();
            input.push(Item {
                slot: "p_head".into(),
                ..items[0].clone()
            });
            input.push(Item {
                gender: "female".into(),
                ..items[1].clone()
            });
            let a = export(&p.join(format!("a{count}")), "test", true, &input).unwrap();
            let b = export(&p.join(format!("b{count}")), "test", true, &input).unwrap();
            let ids = impact::ExportIds::default();
            for (row, item) in input.iter().enumerate() {
                let (collection, id, texture_id) =
                    ids.lookup(&input, row, 0, true, "TEST").unwrap();
                assert_eq!(texture_id, 0);
                let gender = if item.gender == "male" { "m" } else { "f" };
                let (prop, suffix) = if item.slot.starts_with("p_") {
                    ("_p", "")
                } else {
                    ("", "_u")
                };
                let file = format!(
                    "mp_{gender}_freemode_01{prop}_{collection}^{}_{id:03}{suffix}.ydd",
                    item.slot
                );
                assert_eq!(
                    fs::read(a.join("stream").join(file)).unwrap(),
                    fs::read(&item.model).unwrap()
                );
            }
            let tree = |root: &Path| {
                WalkDir::new(root)
                    .into_iter()
                    .map(Result::unwrap)
                    .filter(|e| e.file_type().is_file())
                    .map(|e| {
                        (
                            e.path().strip_prefix(root).unwrap().to_owned(),
                            fs::read(e.path()).unwrap(),
                        )
                    })
                    .collect::<BTreeMap<_, _>>()
            };
            assert_eq!(tree(&a), tree(&b));
            let round = scan(&a, "male").unwrap();
            assert_eq!(round.len(), count + 2);
            for item in round {
                let n = fs::read(&item.model).unwrap()[0];
                assert_eq!(fs::read(&item.textures[0]).unwrap(), [255 - n]);
                assert_eq!(
                    item.index,
                    if item.gender == "male" {
                        u32::from(n) % 128
                    } else {
                        0
                    }
                );
            }
        }
    }

    #[test]
    fn dual_uses_supplied_counterparts() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        let enhanced = p.join("source");
        fs::create_dir(&enhanced).unwrap();
        let names = [
            "jbib_001_u.ydd",
            "jbib_001_u_1.ydd",
            "jbib_diff_001_a_uni.ytd",
            "jbib_001_u.yld",
        ];
        for name in names {
            fs::write(p.join(name), [1]).unwrap();
        }
        let items = scan(p, "male").unwrap();
        let project = crate::project::Project {
            items: items.to_vec(),
            addon: true,
            ..Default::default()
        };
        let build = || {
            export_dual(
                p,
                "demo",
                &project,
                &enhanced_candidates(&enhanced)?,
                true,
                Layout::default(),
            )
        };
        assert!(build().is_err());
        assert!(!p.join("demo").exists());
        for name in names {
            fs::write(enhanced.join(name.to_ascii_uppercase()), [2]).unwrap();
        }
        let other = enhanced.join("other");
        fs::create_dir(&other).unwrap();
        fs::write(other.join(names[0]), [3]).unwrap();
        assert!(build().is_err());
        fs::remove_file(other.join(names[0])).unwrap();
        let root = build().unwrap();
        let legacy = root.join("Legacy/demo");
        let modern = root.join("Enhanced/demo");
        let mut changed = 0;
        for entry in WalkDir::new(&legacy) {
            let entry = entry.unwrap();
            if !entry.file_type().is_file() {
                continue;
            }
            let relative = entry.path().strip_prefix(&legacy).unwrap();
            let left = fs::read(entry.path()).unwrap();
            let right = fs::read(modern.join(relative)).unwrap();
            if left != right {
                assert_eq!(left, [1]);
                assert_eq!(right, [2]);
                changed += 1;
            }
        }
        assert_eq!(changed, 4);
    }
}
