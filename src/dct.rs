//! Import linked clothing records from Durty Cloth Tool v5 saves.
use crate::{
    grzy::{asset, local},
    pack::{Item, SLOTS},
    project::{Project, store::unlinked},
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

struct Assets {
    root: PathBuf,
    masks: Option<crate::pack::recover::MaskAssets>,
    files: HashMap<String, Vec<PathBuf>>,
    original: usize,
    renamed: usize,
    pending: Vec<PendingCheck>,
    row: usize,
    unverified: usize,
    allow_relink: bool,
    duplicates: HashMap<String, HashMap<String, Option<usize>>>,
    checksums: HashMap<String, HashMap<String, Option<PathBuf>>>,
    scratch: Option<PathBuf>,
}
impl Assets {
    fn scan(root: &Path) -> Result<Self> {
        local(root)?;
        let root = std::path::absolute(root)?;
        ensure!(
            unlinked(&root)?.is_some_and(|m| m.is_dir()),
            "Choose a local clothing folder"
        );
        let mut files = HashMap::new();
        let entries = walkdir::WalkDir::new(&root)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                crate::project::source_entry(e)
                    && !e.path_is_symlink()
                    && (!e.file_type().is_dir() || matches!(unlinked(e.path()), Ok(Some(_))))
            });
        for entry in entries {
            crate::progress::checkpoint()?;
            let e = entry?;
            if !e.file_type().is_file() {
                continue;
            }
            let key = e.file_name().to_string_lossy().to_ascii_lowercase();
            if ![".ydd", ".ytd", ".yld", ".png", ".dds", ".ydr", ".ytyp"]
                .iter()
                .any(|ext| key.ends_with(ext))
            {
                continue;
            }
            files
                .entry(key)
                .or_insert_with(Vec::new)
                .push(e.into_path());
        }
        Ok(Self {
            root,
            masks: None,
            files,
            original: 0,
            renamed: 0,
            pending: Vec::new(),
            row: 0,
            unverified: 0,
            allow_relink: false,
            duplicates: HashMap::new(),
            checksums: HashMap::new(),
            scratch: None,
        })
    }
    fn restore_mask(&mut self, row: &Value, item: &mut Item) -> Result<bool> {
        if item.first_person_mask.is_some() || !item.supports_first_person_mask() {
            return Ok(false);
        }
        let prop = row["ClothType"] == 1;
        let (options, kind) = if prop {
            ("PedPropOptions", "Prop")
        } else {
            ("PedComponentOptions", "Component")
        };
        let Some(model) = row[options]["FirstPersonData"]["FpsPropModel"]
            .as_str()
            .filter(|s| crate::pack::valid_first_person_mask_model(s))
        else {
            return Ok(false);
        };
        if !self
            .files
            .contains_key(&format!("{}.ydr", model.to_ascii_lowercase()))
        {
            return Ok(false);
        }
        if self.masks.is_none() {
            let mut index = crate::pack::recover::MaskAssets::default();
            for (name, paths) in &self.files {
                crate::progress::checkpoint()?;
                for path in paths {
                    if let Some(path) = path.to_str() {
                        index.insert(name.clone(), path);
                    }
                }
            }
            self.masks = Some(index);
        }
        let Some(custom) = self.masks.as_ref().unwrap().custom(model)? else {
            return Ok(false);
        };
        let count = 2 + usize::from(custom.texture.is_some());
        let mask = crate::pack::FirstPersonMask {
            model: model.to_ascii_lowercase(),
            offset: [0.; 3],
            custom: Some(custom),
        };
        mask.check_assets(|_| {})?;
        item.set_first_person_mask(Some(mask))?;
        self.unverified += count;
        if let Some(opts) = &mut item.durty_options {
            let resolved = format!(
                "{kind} first-person mask · {}",
                serde_json::Value::String(model.to_owned())
            );
            opts.switches.retain(|s| s != &resolved);
            if opts.switches.is_empty() {
                item.durty_options = None;
            }
        }
        Ok(true)
    }
    fn queue_check(&mut self, record: &Value, texture: Option<(usize, u32)>) {
        if let Some(expected) = valid_checksum(record["FileContentChecksum"].as_str()) {
            self.pending.push(PendingCheck {
                row: self.row,
                texture,
                expected: expected.to_owned(),
            });
        } else {
            self.unverified += 1;
        }
    }
    fn get(&mut self, record: &Value, key: &str, ext: &str, fallback: bool) -> Result<String> {
        let name = record[key].as_str().context("Missing asset reference")?;
        ensure!(
            crate::package::safe_component(name),
            "Expected a local filename"
        );
        // An optional original path is descriptive only. Never follow it or let
        // it block checksum recovery within the selected folder.
        let original = record["OriginalFileName"]
            .as_str()
            .filter(|s| fallback && crate::package::safe_component(s));
        for (i, candidate) in std::iter::once(name).chain(original).enumerate() {
            let mut filename = candidate.to_ascii_lowercase();
            if i > 0 && Path::new(candidate).extension().is_none() {
                filename.push('.');
                filename.push_str(ext);
            }
            if let Some(paths) = self.files.get(&filename) {
                let path = if let [only] = paths.as_slice() {
                    only
                } else {
                    let checksum = fallback
                        .then(|| record["FileContentChecksum"].as_str())
                        .flatten();
                    resolve_duplicate(&mut self.duplicates, &filename, paths, checksum)?
                        .with_context(|| {
                            format!(
                                "Multiple files named {candidate}. Choose a more specific folder."
                            )
                        })?
                };
                self.original += i;
                return asset(
                    &self.root,
                    path.to_str().context("Invalid asset path")?,
                    &[ext],
                );
            }
        }
        if fallback && let Some(expected) = valid_checksum(record["FileContentChecksum"].as_str()) {
            ensure!(
                self.allow_relink,
                "Missing {name}. Enable allow_original_names to search for renamed files by checksum."
            );
            if !self.checksums.contains_key(ext) {
                let mut index = HashMap::new();
                let suffix = format!(".{ext}");
                let paths = self
                    .files
                    .iter()
                    .filter(|(name, _)| name.ends_with(&suffix))
                    .flat_map(|(_, paths)| paths.iter().cloned())
                    .collect();
                for (path, hash) in source_checksums(paths)? {
                    index
                        .entry(hash)
                        .and_modify(|p| *p = None)
                        .or_insert(Some(path));
                }
                self.checksums.insert(ext.to_owned(), index);
            }
            if let Some(found) = self.checksums[ext].get(&expected.to_ascii_lowercase()) {
                let path = found.as_ref().with_context(|| {
                    format!(
                        "Multiple files match {name} by checksum. Choose a more specific folder."
                    )
                })?;
                self.renamed += 1;
                return asset(
                    &self.root,
                    path.to_str().context("Invalid asset path")?,
                    &[ext],
                );
            }
        }
        bail!("Missing {name}. Choose the folder containing this project's assets.")
    }
}

// Durty content identifiers support relinking and detecting edits to local files.
fn valid_checksum(value: Option<&str>) -> Option<&str> {
    value.filter(|s| s.len() == 32 && s.bytes().all(|c| c.is_ascii_hexdigit()))
}

fn file_checksum(path: &Path, block: &mut [u8]) -> Result<String> {
    use md5::{Digest, Md5};
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hash = Md5::new();
    loop {
        crate::progress::checkpoint()?;
        let len = file.read(block)?;
        if len == 0 {
            break;
        }
        hash.update(&block[..len]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

// Only eager imports and renamed-file searches read source content here.
// Managed imports verify the bytes actually written by the copy workers.
fn source_checksums(mut paths: Vec<PathBuf>) -> Result<HashMap<PathBuf, String>> {
    paths.sort_unstable();
    paths.dedup();
    let total = paths.len();
    if total == 0 {
        return Ok(HashMap::new());
    }
    let workers = std::thread::available_parallelism()
        .map_or(4, usize::from)
        .min(8)
        .min(total.div_ceil(32));
    let cancel = crate::progress::Cancellation::current();
    let observer = crate::progress::current();
    let done = std::sync::atomic::AtomicUsize::new(0);
    let mut hashes = vec![String::new(); total];
    std::thread::scope(|scope| -> Result<()> {
        let chunk = total.div_ceil(workers);
        let mut handles = Vec::new();
        for (sources, out) in paths.chunks(chunk).zip(hashes.chunks_mut(chunk)) {
            let cancel = cancel.clone();
            let observer = observer.clone();
            let done = &done;
            handles.push(scope.spawn(move || -> Result<()> {
                if let Some(c) = cancel {
                    c.attach()
                }
                if let Some(p) = observer {
                    crate::progress::attach(p)
                }
                let mut buffer = vec![0; 65536];
                for (path, hash) in sources.iter().zip(out) {
                    crate::progress::checkpoint()?;
                    *hash = file_checksum(path, &mut buffer)
                        .with_context(|| format!("Checking {}", path.display()))?;
                    let n = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                    if n.is_multiple_of(64) || n == total {
                        crate::progress::report(format_args!(
                            "Checking Durty assets · {n} of {total}"
                        ));
                    }
                }
                Ok(())
            }));
        }
        for handle in handles {
            handle
                .join()
                .map_err(|_| anyhow::anyhow!("Asset verification worker failed"))??;
        }
        Ok(())
    })?;
    Ok(paths.into_iter().zip(hashes).collect())
}

// Build at most one index per ambiguous filename per import. This is
// only for choosing a source. Copy/eager verification still checks its bytes.
fn resolve_duplicate<'a>(
    cache: &mut HashMap<String, HashMap<String, Option<usize>>>,
    filename: &str,
    paths: &'a [PathBuf],
    checksum: Option<&str>,
) -> Result<Option<&'a PathBuf>> {
    let Some(expected) = valid_checksum(checksum) else {
        return Ok(None);
    };
    if !cache.contains_key(filename) {
        let mut index = HashMap::with_capacity(paths.len());
        let mut block = vec![0u8; 65536];
        for (i, path) in paths.iter().enumerate() {
            index
                .entry(file_checksum(path, &mut block)?)
                .and_modify(|p| *p = None)
                .or_insert(Some(i));
        }
        cache.insert(filename.to_owned(), index);
    }
    Ok(cache[filename]
        .get(&expected.to_ascii_lowercase())
        .copied()
        .flatten()
        .map(|i| &paths[i]))
}

#[test]
fn duplicate_index_preserves_ambiguity_and_unique_matches() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let paths = ["a", "b", "c"].map(|n| temp.path().join(n));
    for (path, bytes) in paths.iter().zip(["shared", "unique", "shared"]) {
        std::fs::write(path, bytes)?;
    }
    let mut cache = HashMap::new();
    for path in &paths {
        let checksum = file_checksum(path, &mut [0; 64])?.to_ascii_uppercase();
        let found = resolve_duplicate(&mut cache, "model.ydd", &paths, Some(&checksum))?;
        assert_eq!(found, (path == &paths[1]).then_some(path));
    }
    Ok(())
}

fn number(row: &Value, key: &str) -> Result<u32> {
    row[key]
        .as_u64()
        .and_then(|n| n.try_into().ok())
        .with_context(|| format!("Invalid {key}"))
}
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ImportedOptions {
    pub switches: Vec<String>,
    pub reviewed: bool,
}
fn stock_mask(row: &Value) -> Option<&'static str> {
    let options = match (row["ClothType"].as_u64()?, row["DrawableType"].as_u64()?) {
        (0, 1 | 8) => "PedComponentOptions",
        (1, 12 | 13) => "PedPropOptions",
        _ => return None,
    };
    let name = row[options]["FirstPersonData"]["FpsPropModel"].as_str()?;
    crate::pack::STOCK_MASKS
        .iter()
        .find_map(|&(_, model)| model.eq_ignore_ascii_case(name).then_some(model))
}
// Verified against Durty 3.2.0.5 FiveM output, individually and together.
// IsAirplaneHat selects pilot equipment, not the flight equipment bit.
const HEAD_SWITCHES: [(&str, &str, u32); 4] = [
    ("RemoveHatInVehicle", "Remove hat in vehicles", 32),
    ("IsMotorcycleHelmet", "Motorcycle helmet", 4096),
    ("IsBulletproofHelmet", "Bulletproof helmet", 512),
    ("IsAirplaneHat", "Airplane hat", 262144),
];

fn head_switches(row: &Value) -> Option<u32> {
    if row["DrawableType"] != 12
        || row["ClothType"] != 1
        || row["IsDummy"] == true
        || row["CreatorInfoData"]["IsLocked"] == true
    {
        return None;
    }
    let prop = &row["PedPropOptions"];
    Some(
        HEAD_SWITCHES
            .iter()
            .filter(|&&(key, _, _)| prop[key] == true)
            .fold(0, |mask, &(_, _, bit)| mask | bit),
    )
}

fn blink_slot(row: &Value, prop: bool) -> bool {
    row["IsDummy"] != true
        && row["CreatorInfoData"]["IsLocked"] != true
        && if prop {
            row["ClothType"] == 1 && matches!(row["DrawableType"].as_u64(), Some(12 | 13))
        } else {
            row["ClothType"] == 0 && matches!(row["DrawableType"].as_u64(), Some(1 | 8))
        }
}

fn imported_options(row: &Value) -> Option<Box<ImportedOptions>> {
    let prop = &row["PedPropOptions"];
    let comp = &row["PedComponentOptions"];
    let mut switches = Vec::new();
    let shop = &row["ShopData"];
    if !shop["Shop"].is_null() && shop["Shop"] != 10 && shop_choice(row).is_none() {
        switches.push(format!("Unsupported shop ID · {}", shop["Shop"]));
    }
    if let Some(tags) = shop["RestrictionTags"].as_array() {
        for tag in tags {
            if !tag.as_str().is_some_and(crate::pack::shop::valid_tag) {
                switches.push(format!("Invalid restriction tag · {tag}"));
            }
        }
    }
    // Keep values flagged by preflight even when the current slot cannot use them.
    for (kind, value, label) in [
        (0, &comp["Flags"], "Component flags"),
        (1, &prop["PropFlags"], "Prop flags"),
    ] {
        if row["ClothType"] != kind && value.as_u64().is_some_and(|bits| bits != 0) {
            switches.push(format!("{label} · {value}"));
        }
    }
    let height = &row["PedComponentFlags"]["HighHeelHeight"];
    if !(row["ClothType"] == 0 && row["DrawableType"] == 6)
        && height.as_f64().is_some_and(|h| h != 1.)
    {
        switches.push(format!("Heel height · {height}"));
    }
    for (kind, options, cloth_type) in [("Prop", prop, 1), ("Component", comp, 0)] {
        let value = &options["FirstPersonData"]["FpsPropModel"];
        // Only the active category's stock mask is restored by garment().
        // Keep the other category's value even when that restoration succeeds.
        if !value.is_null() && (row["ClothType"] != cloth_type || stock_mask(row).is_none()) {
            switches.push(format!("{kind} first-person mask · {value}"));
        }
    }
    if head_switches(row).is_none() {
        for (key, label, _) in HEAD_SWITCHES {
            if prop[key] == true {
                switches.push(label.to_owned());
            }
        }
    }
    for (obj, key, label) in [
        (comp, "CutHairs", "Cut hair for component"),
        (comp, "HoodieHars", "Hood hair"),
        (&row["PedComponentFlags"], "Flag5", "Component flag 5"),
    ] {
        if obj[key] == true {
            switches.push(label.to_owned());
        }
    }
    for (opts, is_prop, label) in [
        (prop, true, "Prop equip animation"),
        (comp, false, "Component equip animation"),
    ] {
        if opts["FirstPersonData"]["PutOnTakeOffAnimEnabled"] == true && !blink_slot(row, is_prop) {
            switches.push(label.to_owned());
        }
    }
    if row["DrawableType"] != 12 && prop["HideHairs"] == true {
        switches.push("Hide hair under prop".into());
    }
    if row["DrawableType"] != 12 && prop["CutHairs"] == true && prop["CustomCutHairs"] != true {
        switches.push("Default hat hair cut".into());
    }
    (!switches.is_empty()).then(|| {
        Box::new(ImportedOptions {
            switches,
            reviewed: false,
        })
    })
}
fn hair_options(item: &mut Item, row: &Value) -> Result<()> {
    if item.slot == "berd" && row["PedComponentOptions"]["HideHairs"] == true {
        item.set_hides_hair(true);
    }
    let options = &row["PedPropOptions"];
    if item.slot == "p_head" {
        // Durty writes HairCutValue verbatim even when both switches are off.
        // Studio's compression axis has the opposite sign to the YMT value.
        let scale = if !options["HairCutValue"].is_null() {
            let raw = options["HairCutValue"]
                .as_f64()
                .context("Invalid hat hair cut value")?;
            (raw != 0.).then_some(-raw)
        } else if options["HideHairs"] == true {
            Some(1.)
        } else if options["CutHairs"] == true {
            Some(if options["CustomCutHairs"] == true {
                bail!("Missing custom hat hair cut value")
            } else {
                0.5
            })
        } else {
            None
        };
        if let Some(value) = scale {
            ensure!(
                (-1.0..=1.0).contains(&value),
                "Hat hair compression magnitude exceeds 1"
            );
            item.set_hair_scale(Some(value as f32))?;
        }
    }
    Ok(())
}

/// Immutable import history. Texture positions refer to the Durty save,
/// independent of subsequent edits to the project's variation list.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Origin {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creator: Option<Box<Creator>>,
    pub model: String,
    pub drawable: u32,
    pub slot: String,
    pub gender: String,
    pub textures: Vec<(u32, String)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed_at_import: Vec<String>,
}
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Creator {
    pub name: String,
    pub description: String,
    pub support_url: String,
    pub website_url: String,
}
fn creator_info(row: &Value) -> Option<Box<Creator>> {
    let field = |key: &str| {
        row["CreatorInfoData"][key]
            .as_str()
            .unwrap_or_default()
            .trim()
    };
    let values = ["Name", "Description", "SupportUrl", "WebsiteUrl"].map(field);
    if values.iter().all(|s| s.is_empty()) {
        return None;
    }
    let [name, description, support_url, website_url] = values.map(str::to_owned);
    Some(Box::new(Creator {
        name,
        description,
        support_url,
        website_url,
    }))
}
fn original_name(row: &Value) -> Option<String> {
    let name = row["OriginalFileName"]
        .as_str()?
        .rsplit(['/', char::from(92)])
        .next()?;
    (name.len() <= 512 && crate::package::safe_component(name)).then(|| name.to_owned())
}
// Confirmed against a v5 save and the matching exported mask's YMT component record.
fn mapped_sound(row: &Value) -> Option<&'static str> {
    if row["ClothType"] != 0 {
        return None;
    }
    let slot = *SLOTS.get(usize::try_from(row["DrawableType"].as_u64()?).ok()?)?;
    crate::pack::audio::durty_preset(slot, row["AudioPreset"].as_i64()?)
}

fn garment_metadata(row: &Value, item: &mut Item, names: Vec<(u32, String)>) -> Result<()> {
    if let Some(name) = row["Name"].as_str().filter(|n| !n.trim().is_empty()) {
        ensure!(
            name.len() <= 1024 && !name.chars().any(char::is_control),
            "Invalid garment name"
        );
        item.labels.insert("en".into(), name.to_owned());
    }
    let model = original_name(row).unwrap_or_default();
    let creator = creator_info(row);
    // Even saves with no original filenames need provenance for FiveM shop recovery.
    item.durty_origin = Some(Box::new(Origin {
        creator,
        model,
        drawable: item.index,
        slot: item.slot.clone(),
        gender: item.gender.clone(),
        textures: names,
        changed_at_import: Vec::new(),
    }));
    Ok(())
}

fn garment(row: &Value, files: &mut Assets) -> Result<Item> {
    ensure!(
        row["IsDummy"] == false && row["CreatorInfoData"]["IsLocked"] == false,
        "Dummy or locked clothing cannot be imported"
    );
    let slot = *SLOTS
        .get(number(row, "DrawableType")? as usize)
        .context("Unknown clothing type")?;
    let prop = slot.starts_with("p_");
    ensure!(
        number(row, "ClothType")? == u32::from(prop),
        "Inconsistent clothing category"
    );
    let mut item = Item {
        slot: slot.into(),
        index: number(row, "Position")?,
        gender: match number(row, "TargetGender")? {
            0 => "male",
            1 => "female",
            _ => bail!("Unknown gender"),
        }
        .into(),
        suffix: match number(row, "DrawableSkinType")? {
            0 => "u",
            1 => "r",
            _ => bail!("Unknown skin type"),
        }
        .into(),
        model: files.get(row, "MainPath", "ydd", true)?,
        ..Default::default()
    };
    hair_options(&mut item, row)?;
    item.durty_options = imported_options(row);
    let (active, flags_key) = if prop {
        (&row["PedPropOptions"], "PropFlags")
    } else {
        (&row["PedComponentOptions"], "Flags")
    };
    item.equip_blink =
        blink_slot(row, prop) && active["FirstPersonData"]["PutOnTakeOffAnimEnabled"] == true;
    if let Some(model) = stock_mask(row) {
        item.set_first_person_mask(Some(crate::pack::FirstPersonMask {
            model: model.into(),
            offset: [0.; 3],
            custom: None,
        }))?;
    }
    if let Some(sound) = mapped_sound(row) {
        item.behavior.audio = Some(sound.into());
    } else if !row["AudioPreset"].is_null() && row["AudioPreset"] != 0 {
        item.behavior.pending_durty_audio = row["AudioPreset"].as_i64();
    }
    if !active[flags_key].is_null() {
        item.behavior.flags = number(active, flags_key)?;
    }
    item.behavior.flags |= head_switches(row).unwrap_or_default();
    let height = &row["PedComponentFlags"]["HighHeelHeight"];
    if slot == "feet" && !height.is_null() {
        let value = height.as_f64().context("Invalid heel height")?;
        // Durty writes 1.0 even on ordinary footwear.
        if value != 1.0 {
            ensure!(
                (-3.0..=3.0).contains(&value),
                "Heel height outside supported range"
            );
            item.set_heel_height(Some(value as f32))?;
        }
    }
    for key in [
        "FirstPersonModelFilePath",
        "AlternationModelFilePathTwo",
        "AlternationModelFilePathThree",
    ] {
        if !row[key].is_null() && row[key] != "" {
            item.alternates.push(files.get(row, key, "ydd", false)?)
        }
    }
    if !item.alternates.is_empty()
        && row["FirstPersonModelFilePath"]
            .as_str()
            .is_none_or(str::is_empty)
    {
        item.first_person_alt = Some(0);
    }
    if !row["MeshPhysicsFilePath"].is_null() && row["MeshPhysicsFilePath"] != "" {
        item.physics = Some(files.get(row, "MeshPhysicsFilePath", "yld", false)?);
    }
    let mut textures = vec![];
    for t in row["Textures"].as_array().context("Missing textures")? {
        ensure!(t["IsDummy"].is_boolean(), "Missing texture type");
        textures.push((
            number(t, "Position")?,
            if t["IsDummy"] == true {
                None
            } else {
                Some(files.get(t, "FilePath", "ytd", true)?)
            },
            t,
        ));
    }
    textures.sort_by_key(|(position, _, _)| *position);
    let names: Vec<_> = textures
        .iter()
        .filter_map(|(pos, _, t)| original_name(t).map(|n| (*pos, n)))
        .collect();
    files.queue_check(row, None);
    for (idx, (pos, path, texture)) in textures.iter().enumerate() {
        if path.is_some() {
            files.queue_check(texture, Some((idx, *pos)));
        }
    }
    // Durty positions describe the source, but the editable variation list
    // is dense. Freeze labels when source positions cannot index it directly.
    if !names.is_empty()
        && textures
            .iter()
            .enumerate()
            .any(|(i, (pos, _, _))| *pos as usize != i)
    {
        for (i, (_, path, texture)) in textures.iter().enumerate() {
            if path.is_some() {
                item.texture_labels
                    .insert(i, original_name(texture).unwrap_or_default());
            }
        }
    }
    garment_metadata(row, &mut item, names)?;
    let template = textures.iter().find_map(|(_, p, _)| p.clone());
    for (index, (_, path, texture)) in textures.into_iter().enumerate() {
        if let Some(path) = path {
            item.textures.push(path);
        } else {
            let template = template
                .as_deref()
                .context("A dummy variation needs a real YTD on the same garment.")?;
            let output = files
                .scratch
                .as_ref()
                .context("Missing conversion folder")?
                .join(format!("reserved_{}.ytd", uuid::Uuid::new_v4()));
            crate::texture::reserve_variation(Path::new(template), &output)?;
            item.reserved_textures.insert(index);
            item.textures.push(
                output
                    .to_str()
                    .context("Invalid conversion path")?
                    .to_owned(),
            );
            continue;
        }
        let modifier = &texture["FirstPersonTimeCycleModifier"];
        if modifier.is_null() || modifier == "" {
            continue;
        }
        let name = modifier.as_str().context("Invalid timecycle name")?;
        let intensity = texture["FirstPersonTimeCycleModifierIntensity"]
            .as_f64()
            .context("Missing timecycle intensity")? as f32;
        item.set_first_person_timecycle(index, Some((name, intensity)))
            .with_context(|| format!("First-person effect for texture {}", index + 1))?;
    }
    apply_shop(row, &mut item)?;
    Ok(item)
}
fn apply_shop(row: &Value, item: &mut Item) -> Result<()> {
    let edit = crate::pack::shop::ShopEdit {
        store: shop_choice(row).map(str::to_owned),
        restrictions: shop_tags(row),
        ..Default::default()
    };
    if edit.store.is_some() || edit.restrictions.is_some() {
        edit.apply(item)?;
    }
    Ok(())
}
fn texture_shop_names(row: &Value, item: &mut Item) -> Result<()> {
    let mut textures: Vec<_> = row["Textures"]
        .as_array()
        .context("Missing textures")?
        .iter()
        .collect();
    textures.sort_by_key(|t| t["Position"].as_u64());
    for (index, texture) in textures.into_iter().enumerate() {
        if item.reserved_textures.contains(&index) {
            continue;
        }
        let Some(name) = original_name(texture) else {
            continue;
        };
        if !item.shop_entries.contains_key(&index) {
            if row["DrawableType"]
                .as_u64()
                .is_none_or(|kind| !matches!(kind, 0..=14 | 18 | 19))
            {
                continue;
            }
            item.set_shop_price(index, 0)?;
        }
        let xml = item
            .shop_entries
            .get_mut(&index)
            .context("Missing shop entry")?;
        let doc = roxmltree::Document::parse(xml)?;
        let range = doc
            .root_element()
            .children()
            .find(|node| node.has_tag_name("uniqueNameHash"))
            .and_then(|node| node.first_child())
            .context("Missing shop name")?
            .range();
        xml.replace_range(
            range,
            &name
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;"),
        );
    }
    Ok(())
}
fn shop_tags(row: &Value) -> Option<Vec<String>> {
    if !matches!(row["DrawableType"].as_u64()?, 0..=14 | 18 | 19)
        || row["IsDummy"] == true
        || row["Textures"].as_array()?.is_empty()
    {
        return None;
    }
    let raw = row["ShopData"]["RestrictionTags"].as_array()?;
    let mut tags = Vec::new();
    for v in raw {
        let Some(name) = v.as_str().filter(|name| crate::pack::shop::valid_tag(name)) else {
            continue;
        };
        if !tags.iter().any(|t: &String| t.eq_ignore_ascii_case(name)) {
            tags.push(name.to_owned());
        }
    }
    (!tags.is_empty()).then_some(tags)
}
fn shop_choice(row: &Value) -> Option<&'static str> {
    let kind = row["DrawableType"].as_u64()?;
    if !matches!(kind, 0..=14 | 18 | 19)
        || row["IsDummy"] == true
        || row["Textures"].as_array()?.is_empty()
    {
        return None;
    }
    let id = usize::try_from(row["ShopData"]["Shop"].as_u64()?).ok()?;
    if id == 10 {
        return None;
    }
    crate::pack::shop::STORES.get(id).map(|s| s.1)
}
fn decode_save(path: &Path) -> Result<Value> {
    local(path)?;
    ensure!(
        unlinked(path)?.is_some_and(|m| m.is_file() && m.len() <= 256 * 1024 * 1024),
        "Select a local Durty project up to 256 MiB"
    );
    let data = crate::dct_decode::decode_file(std::fs::File::open(path)?)?;
    ensure!(
        data["SaveVersion"] == 5,
        "Only Durty save version 5 is supported"
    );
    Ok(data)
}

#[derive(serde::Serialize)]
struct SourceCheck {
    id: u32,
    enabled: bool,
    #[serde(rename = "type")]
    kind: u32,
    threshold: Option<f64>,
}

#[derive(Default, serde::Serialize)]
pub struct Report {
    #[serde(skip_serializing_if = "Option::is_none")]
    source_target_resource_type: Option<serde_json::Number>,
    source_checks: Vec<SourceCheck>,
    source_disabled_options: Vec<&'static str>,
    #[serde(skip)]
    pub suggested_project_name: String,
    #[serde(skip)]
    pending: Vec<PendingCheck>,
    pub checksum_matches: usize,
    pub changed_assets: usize,
    pub verified_assets: usize,
    pub unverified_assets: usize,
    garments: usize,
    textures: usize,
    alternates: usize,
    physics: usize,
    decorations: usize,
    supported_tattoos: usize,
    supported_badges: usize,
    facial_overlays: usize,
    supported_makeup: usize,
    locked: usize,
    dummy_garments: usize,
    dummy_textures: usize,
    custom_audio: usize,
    restored_audio: usize,
    restored_head_flags: usize,
    custom_shop: usize,
    duplicate_drawable_ids: usize,
    advanced_options: usize,
    pub warnings: Vec<String>,
}

struct PendingCheck {
    row: usize,
    texture: Option<(usize, u32)>,
    expected: String,
}
impl Report {
    fn verify_sources(&mut self, p: &mut Project) -> Result<()> {
        let paths = self
            .pending
            .iter()
            .map(|check| {
                let item = &p.items[check.row];
                PathBuf::from(match check.texture {
                    Some((index, _)) => &item.textures[index],
                    None => &item.model,
                })
            })
            .collect();
        let checks = source_checksums(paths)?;
        self.verify_copy(p, Path::new(""), &checks)
    }

    pub fn verify_copy(
        &mut self,
        p: &mut Project,
        folder: &Path,
        checks: &HashMap<PathBuf, String>,
    ) -> Result<()> {
        for check in self.pending.drain(..) {
            let item = p
                .items
                .get_mut(check.row)
                .context("Missing imported garment")?;
            let file = match check.texture {
                Some((idx, _)) => item.textures.get(idx).context("Missing imported texture")?,
                None => &item.model,
            };
            let actual = checks
                .get(&folder.join(file))
                .context("Missing checksum for staged Durty asset")?;
            if actual.eq_ignore_ascii_case(&check.expected) {
                self.verified_assets += 1;
                continue;
            }
            let origin = item.durty_origin.as_mut().with_context(|| {
                format!("Missing import history for Durty garment {}", check.row + 1)
            })?;
            self.changed_assets += 1;
            origin.changed_at_import.push(check.texture.map_or_else(
                || "Model".to_string(),
                |(_, pos)| format!("Texture {pos:02}"),
            ));
        }
        if self.changed_assets > 0 {
            self.warnings.insert(0,format!("{} model or texture files differ from the save. Import uses current files. Search durty-changed to review.",self.changed_assets));
        }
        Ok(())
    }
}
const FACE_LISTS: [&str; 2] = ["FacialoverlayData", "FacialOverlayData"];

// A YTD can identify its own slot after the selected asset has been verified.
// Loose artwork still requires an explicit dictionary name.
fn replacements(data: &Value) -> impl Iterator<Item = (&Value, Option<String>, &'static str)> {
    FACE_LISTS
        .into_iter()
        .flat_map(|key| data[key].as_array().into_iter().flatten())
        .filter_map(|row| {
            if row["CreatorInfoData"]["IsLocked"] != false || row["IsDummy"] == true {
                return None;
            }
            let main = row["MainPath"].as_str()?;
            let ext = decoration_extension(row)?;
            let original = original_name(row);
            let mut slot = None;
            for file in [Some(main), original.as_deref()].into_iter().flatten() {
                let path = Path::new(file);
                if path
                    .extension()
                    .is_some_and(|e| !e.eq_ignore_ascii_case(ext))
                {
                    continue;
                }
                let stem = path.file_stem()?.to_str()?.to_ascii_lowercase();
                let name = format!("{stem}.ytd");
                if crate::extras::validate_makeup_name(&name).is_ok() {
                    if slot.as_ref().is_some_and(|n| n != &name) {
                        return None;
                    }
                    slot = Some(name);
                }
            }
            // Managed assets can have opaque filenames. Accept only explicit GTA
            // slot names, never numeric hashes or arbitrary texture labels.
            for field in ["TxdHash", "TxtHash"] {
                let Some(raw) = row[field].as_str() else {
                    continue;
                };
                let raw = raw.trim().to_ascii_lowercase();
                let stem = raw.strip_suffix(".ytd").unwrap_or(&raw);
                let name = format!("{stem}.ytd");
                if crate::extras::validate_makeup_name(&name).is_ok() {
                    if slot.as_ref().is_some_and(|n| n != &name) {
                        return None;
                    }
                    slot = Some(name);
                }
            }
            if slot.is_none() && ext != "ytd" {
                return None;
            }
            Some((row, slot, ext))
        })
}

fn embedded_makeup_slot(entries: Vec<String>) -> Result<String> {
    let mut slots = entries
        .into_iter()
        .map(|name| format!("{}.ytd", name.to_ascii_lowercase()))
        .filter(|slot| crate::extras::validate_makeup_name(slot).is_ok());
    let slot = slots
        .next()
        .context("No mp_fm_faov_ diffuse texture in makeup YTD. Select a named replacement.")?;
    ensure!(
        slots.next().is_none(),
        "Ambiguous makeup YTD. More than one facial overlay texture is present."
    );
    Ok(slot)
}

fn recover_makeup(
    data: &Value,
    files: &mut Assets,
    scratch: &Path,
    project: &mut Project,
    summary: &mut Report,
) -> Result<()> {
    for (row, slot, ext) in replacements(data) {
        crate::progress::checkpoint()?;
        let source = files.get(row, "MainPath", ext, true)?;
        let copy = scratch.join(format!("{}.{}", uuid::Uuid::new_v4(), ext));
        std::fs::copy(source, &copy)?;
        if let Some(expected) = valid_checksum(row["FileContentChecksum"].as_str()) {
            ensure!(
                file_checksum(&copy, &mut [0; 65536])?.eq_ignore_ascii_case(expected),
                "Makeup artwork differs from the saved checksum for {}",
                slot.as_deref().unwrap_or("unnamed YTD")
            );
            summary.verified_assets += 1;
        } else {
            files.unverified += 1;
        }
        let slot = match slot {
            Some(slot) => slot,
            None => embedded_makeup_slot(crate::texture::TextureEditor::entries(&copy)?)?,
        };
        ensure!(
            !project.makeup.contains_key(&slot),
            "Duplicate makeup slot {slot}"
        );
        let dictionary = if ext != "ytd" {
            let output = copy.with_extension("ytd");
            crate::texture::write_overlay_ytd(&copy, slot.trim_end_matches(".ytd"), &output)?;
            output
        } else {
            copy
        };
        crate::extras::validate_makeup_file(&slot, &dictionary)?;
        project.makeup.insert(
            slot,
            dictionary
                .to_str()
                .context("Invalid makeup path")?
                .to_owned(),
        );
    }
    Ok(())
}

fn decoration_extension(row: &Value) -> Option<&'static str> {
    let ext = Path::new(row["MainPath"].as_str()?).extension()?.to_str()?;
    ["png", "dds", "ytd"]
        .into_iter()
        .find(|candidate| ext.eq_ignore_ascii_case(candidate))
}

fn decoration_entry(names: &[String], target: &Value) -> Result<usize> {
    let name = match target {
        Value::Null => "",
        Value::String(s) => s.trim(),
        _ => bail!("Expected a texture name in TxtHash"),
    };
    if name.is_empty() {
        ensure!(
            names.len() == 1,
            "A multi-entry decoration YTD requires TxtHash"
        );
        return crate::tattoo::texture_entry(names, &names[0]);
    }
    crate::tattoo::texture_entry(names, name)
}

#[test]
fn decoration_dictionary_selection() -> Result<()> {
    let names = ["base".to_string(), "Badge".to_string()];
    assert_eq!(decoration_entry(&names, &serde_json::json!("badge"))?, 1);
    assert_eq!(decoration_entry(&names[..1], &Value::Null)?, 0);
    assert!(decoration_entry(&names, &Value::Null).is_err());
    assert!(decoration_entry(&names[..1], &serde_json::json!("other")).is_err());
    assert!(decoration_entry(&["ink".into(), "INK".into()], &serde_json::json!("ink")).is_err());
    Ok(())
}

fn native_decoration(row: &Value) -> bool {
    matches!(row["Type"].as_u64(), Some(0 | 1))
        && row["CreatorInfoData"]["IsLocked"] == false
        && row["IsDummy"] != true
        && decoration_extension(row).is_some()
        && matches!(row["Zone"].as_u64(), Some(0..=5))
        && matches!(row["TargetGender"].as_u64(), Some(0..=1))
        && (row["UsesTintColor"].is_null() || row["UsesTintColor"].is_boolean())
}

fn decoration_zone(row: &Value) -> Result<crate::tattoo::TattooZone> {
    use crate::tattoo::TattooZone;
    // Native 3.2.0.5 values verified by saving each zone from the editor.
    Ok(match number(row, "Zone")? {
        0 => TattooZone::Head,
        1 => TattooZone::LeftArm,
        2 => TattooZone::LeftLeg,
        3 => TattooZone::RightArm,
        4 => TattooZone::RightLeg,
        5 => TattooZone::Torso,
        _ => bail!("Unknown tattoo zone"),
    })
}

fn decoration(
    row: &Value,
    files: &mut Assets,
    scratch: &Path,
    summary: &mut Report,
) -> Result<crate::tattoo::Design> {
    use crate::tattoo::{Design, TattooSpec};
    let ext = decoration_extension(row).context("Expected PNG or DDS artwork")?;
    let source = files.get(row, "MainPath", ext, true)?;
    let copy = scratch.join(format!("{}.{ext}", uuid::Uuid::new_v4()));
    std::fs::copy(source, &copy)?;
    if let Some(expected) = valid_checksum(row["FileContentChecksum"].as_str()) {
        ensure!(
            file_checksum(&copy, &mut [0; 65536])?.eq_ignore_ascii_case(expected),
            "Tattoo artwork differs from the saved checksum"
        );
        summary.verified_assets += 1;
    } else {
        files.unverified += 1;
    }
    let png = copy.with_extension("png");
    if ext == "dds" {
        let image = crate::texture::TextureEditor::variation_pixels(&copy)?;
        image.save(&png)?;
    }
    let coordinate = |field: &str| -> Result<[f32; 2]> {
        let point = &row[field];
        Ok([
            point["X"].as_f64().context("Missing X coordinate")? as f32,
            point["Y"].as_f64().context("Missing Y coordinate")? as f32,
        ])
    };
    let zone = decoration_zone(row)?;
    let mut design = Design {
        png: png.to_str().context("Invalid artwork path")?.into(),
        template: String::new(),
        entry: 0,
        spec: TattooSpec {
            dictionary: row["TxdHash"]
                .as_str()
                .map(str::trim)
                .filter(|name| crate::pack::validate_name(name).is_ok())
                .map(str::to_ascii_lowercase),
            source_preset: row["NameHash"].as_str().map(str::to_owned),
            durty_facing: row["TattooFacing"].as_u64(),
            durty_update_group: row["UpdateGroup"].as_u64(),
            facing: (row["TattooFacing"] == 2).then(|| "TATTOO_FRONT".into()),
            update_group: (row["UpdateGroup"] == 90).then(|| "torsoDecal".into()),
            name: row["NameHash"]
                .as_str()
                .context("Missing tattoo name")?
                .to_ascii_lowercase(),
            zone,
            female: row["TargetGender"] == 1,
            badge: row["Type"] == 0,
            uses_tint_color: row["UsesTintColor"] == true,
            position: coordinate("UvPos")?,
            scale: coordinate("Scale")?,
            rotation: row["Rotation"].as_f64().context("Missing rotation")? as f32,
            shop: false,
            ..Default::default()
        },
    };
    if ext == "ytd" {
        use crate::texture::TextureEditor;
        design.entry = decoration_entry(&TextureEditor::entries(&copy)?, &row["TxtHash"])?;
        TextureEditor::open_entry(&copy, design.entry)?.export_png(&png)?;
        design.template = copy
            .to_str()
            .context("Invalid decoration dictionary path")?
            .into();
    } else if let Some(name) = row["TxtHash"].as_str().map(str::trim).filter(|v| {
        (1..=127).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    }) {
        let template = png.with_extension("ytd");
        crate::texture::write_alpha_ytd(&png, &name.to_ascii_lowercase(), &template)?;
        design.template = template
            .to_str()
            .context("Invalid decoration dictionary path")?
            .into();
    } else {
        design.generate_template(&png.with_extension("ytd"))?;
    }
    crate::tattoo::validate(&design)?;
    Ok(design)
}

fn configured_outputs(data: &Value) -> Option<crate::tattoo::Outputs> {
    use crate::tattoo::{Output::*, Outputs};
    let fields = [
        ("CreateXnTattoosConfigFile", XnQb),
        ("CreateQbTattooShopConfigFile", XnQb),
        ("CreateIlleniumAppearanceConfigFile", Illenium),
        ("CreateEsxTattooShopConfigFile", Esx),
        ("CreateRcoreTattoosConfigFile", Rcore),
        ("CreateMenyooPedDecalOverlaysFile", Menyoo),
    ];
    if !fields.iter().any(|(key, _)| data[*key].is_boolean()) {
        return None;
    }
    Some(Outputs(
        fields
            .into_iter()
            .filter_map(|(key, output)| (data[key] == true).then_some(output))
            .collect(),
    ))
}

fn tattoo_outputs(data: &Value) -> crate::tattoo::Outputs {
    configured_outputs(data).unwrap_or_default()
}

fn read_source_settings(data: &Value, r: &mut Report) {
    // Keep the original enum ID for review without choosing a Studio build target.
    if let Value::Number(id) = &data["TargetResourceType"]
        && (id.is_u64() || id.is_i64())
    {
        r.source_target_resource_type = Some(id.clone());
    }
    // Durty stores integer keys. Keep the source units and severity codes
    // separate from Studio's own limits until their meanings are verified.
    if let Some(checks) = data["InformationControlSettings"].as_object() {
        for (key, value) in checks.iter().take(4096) {
            let (Ok(id), Some(enabled), Some(kind)) = (
                key.parse::<u32>(),
                value["Enabled"].as_bool(),
                value["Type"].as_u64().and_then(|n| u32::try_from(n).ok()),
            ) else {
                continue;
            };
            if !value["Threshold"].is_null() && !value["Threshold"].is_number() {
                continue;
            }
            r.source_checks.push(SourceCheck {
                id,
                enabled,
                kind,
                threshold: value["Threshold"].as_f64(),
            });
        }
        r.source_checks.sort_by_key(|check| check.id);
        if checks.len() != r.source_checks.len() {
            r.warnings
                .push("Some source validation settings could not be read.".into());
        }
    }
    for flag in [
        "DisableExtraAlternateVariationFeatures",
        "DisableExtraYmtCreation",
        "DisableMaxDrawablesWarning",
        "DisableMaxPropsPerGenderWarning",
        "DisableChangedFileDuplicateCheckOnStartup",
        "DisableAllDataValidations",
    ] {
        if data[flag] == true {
            r.source_disabled_options.push(flag);
        }
    }
    if data["DisableExtraAlternateVariationFeatures"] == true
        || data["DisableExtraYmtCreation"] == true
    {
        r.warnings.push("Durty suppressed extra output. Review alternate variations and YMT files before replacing a resource.".into());
    }
    if r.source_checks.iter().any(|c| !c.enabled)
        || r.source_disabled_options
            .iter()
            .any(|key| !key.starts_with("DisableExtra"))
    {
        r.warnings
            .push("Durty disabled some checks. Studio uses its own validation rules.".into());
    }
}

#[derive(Default)]
pub struct SourceSettings {
    pub disabled: usize,
    pub lines: Vec<String>,
}

fn source_settings(data: &Value) -> SourceSettings {
    let mut r = Report::default();
    read_source_settings(data, &mut r);
    let mut settings = SourceSettings::default();
    if let Some(id) = r.source_target_resource_type {
        settings.lines.push(format!(
            "Durty resource target ID {id} · Choose the export target in Studio"
        ));
    }
    for key in r.source_disabled_options {
        let name = match key {
            "DisableExtraAlternateVariationFeatures" => "Extra alternate variations",
            "DisableExtraYmtCreation" => "Extra YMT output",
            "DisableMaxDrawablesWarning" => "Drawable limit warning",
            "DisableMaxPropsPerGenderWarning" => "Prop limit warning per gender",
            "DisableChangedFileDuplicateCheckOnStartup" => "Startup duplicate check",
            "DisableAllDataValidations" => "All data validation",
            _ => key,
        };
        settings.lines.push(format!("Off · {name}"));
        settings.disabled += 1;
    }
    if !data["InformationControlSettings"].is_null()
        && data["InformationControlSettings"]
            .as_object()
            .is_none_or(|rows| rows.len() != r.source_checks.len())
    {
        settings
            .lines
            .push("Some source checks could not be read.".into());
    }
    r.source_checks.sort_by_key(|c| c.enabled);
    for check in r.source_checks {
        settings.disabled += usize::from(!check.enabled);
        let state = if check.enabled { "On" } else { "Off" };
        let limit = check
            .threshold
            .map_or(String::new(), |t| format!(" · Source threshold {t}"));
        settings.lines.push(format!(
            "{state} · Check {} · Type {}{limit}",
            check.id, check.kind
        ));
    }
    settings
}

fn report(data: &Value) -> Result<Report> {
    let list = |key: &str| -> Result<usize> {
        if data[key].is_null() {
            return Ok(0);
        }
        Ok(data[key]
            .as_array()
            .with_context(|| format!("Invalid {key}"))?
            .len())
    };
    let mut r = Report {
        suggested_project_name: data["DlcName"]
            .as_str()
            .filter(|name| {
                crate::pack::validate_name(name).is_ok() && crate::package::safe_component(name)
            })
            .unwrap_or("clothing_project")
            .to_owned(),
        garments: list("ClothData")?,
        decorations: list("DecorationData")?,
        supported_tattoos: data["DecorationData"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| native_decoration(r) && r["Type"] == 1)
            .count(),
        supported_badges: data["DecorationData"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| native_decoration(r) && r["Type"] == 0)
            .count(),
        supported_makeup: replacements(data).count(),
        facial_overlays: list("FacialoverlayData")? + list("FacialOverlayData")?,
        ..Default::default()
    };
    read_source_settings(data, &mut r);
    let mut pending_audio = 0usize;
    let mut inferred = 0;
    let mut drawable_ids = std::collections::BTreeSet::new();
    for row in data["ClothData"].as_array().into_iter().flatten() {
        if let (Some(gender), Some(slot), Some(id)) = (
            row["TargetGender"].as_u64(),
            row["DrawableType"].as_u64(),
            row["Position"].as_u64(),
        ) {
            r.duplicate_drawable_ids += usize::from(!drawable_ids.insert((gender, slot, id)));
        }
        let present = |key: &str| row[key].as_str().is_some_and(|v| !v.is_empty());
        r.locked += usize::from(row["CreatorInfoData"]["IsLocked"] == true);
        r.dummy_garments += usize::from(row["IsDummy"] == true);
        r.alternates += [
            "FirstPersonModelFilePath",
            "AlternationModelFilePathTwo",
            "AlternationModelFilePathThree",
        ]
        .iter()
        .filter(|k| present(k))
        .count();
        r.physics += usize::from(present("MeshPhysicsFilePath"));
        for tex in row["Textures"].as_array().into_iter().flatten() {
            r.textures += 1;
            r.dummy_textures += usize::from(tex["IsDummy"] == true);
        }
        r.custom_audio += usize::from(!row["AudioPreset"].is_null() && row["AudioPreset"] != 0);
        if row["IsDummy"] != true && row["CreatorInfoData"]["IsLocked"] != true {
            if mapped_sound(row).is_some() {
                r.restored_audio += 1;
            } else if !row["AudioPreset"].is_null() && row["AudioPreset"] != 0 {
                pending_audio += 1;
            }
        }
        let shop = &row["ShopData"];
        let mapped = shop_choice(row).is_some();
        inferred += usize::from(mapped);
        r.custom_shop += usize::from(
            (!mapped && !shop["Shop"].is_null() && shop["Shop"] != 10)
                || shop["RestrictionTags"].as_array().is_some_and(|tags| {
                    tags.iter()
                        .any(|tag| !tag.as_str().is_some_and(crate::pack::shop::valid_tag))
                        || (!tags.is_empty() && shop_tags(row).is_none())
                }),
        );
        let prop = &row["PedPropOptions"];
        let comp = &row["PedComponentOptions"];
        let flags = &row["PedComponentFlags"];
        let garment = row["IsDummy"] != true && row["CreatorInfoData"]["IsLocked"] != true;
        let component = garment && row["ClothType"] == 0;
        let accessory = garment && row["ClothType"] == 1;
        let head_flags = head_switches(row);
        r.restored_head_flags += usize::from(head_flags.is_some_and(|bits| bits != 0));
        r.advanced_options += usize::from(
            imported_options(row).is_some()
                || (!component && comp["Flags"].as_u64().unwrap_or(0) != 0)
                || (!accessory && prop["PropFlags"].as_u64().unwrap_or(0) != 0)
                || (!(component && row["DrawableType"] == 6)
                    && flags["HighHeelHeight"].as_f64().is_some_and(|h| h != 1.)),
        );
    }
    if r.duplicate_drawable_ids > 0 {
        r.warnings.push(format!("{} repeated drawable IDs. Select an affected garment and run Resolve source IDs before filling gaps.",r.duplicate_drawable_ids));
    }
    if inferred > 0 {
        r.warnings.push(format!(
            "Check {inferred} store assignments inferred from GTA shop order."
        ));
    }
    if r.custom_shop > 0 {
        r.warnings.push(format!("{} garments have shop settings to review. Use Recover shop from FiveM to restore shop data.", r.custom_shop));
    }
    if r.advanced_options > 0 {
        r.warnings.push(format!("{} garments have advanced options. Search options-pending for imported switches to review in Behavior. Unmapped settings and unknown FPS model references are excluded from export.",r.advanced_options));
    }
    if pending_audio > 0 {
        r.warnings.push(format!("{} custom sounds need assignment before export. Search audio-pending for imported numeric presets.",pending_audio));
    }
    r.warnings
        .push("Output paths and target build settings are excluded.".into());
    if r.dummy_textures > 0 {
        r.warnings.push(format!(
            "{} reserved textures need a real YTD on the same garment.",
            r.dummy_textures
        ));
    }
    if r.dummy_garments > 0 {
        r.warnings.push(format!("{} reserved drawables use matching Legacy models. Copies retain template data with invisible triangles.",r.dummy_garments));
    }
    if r.supported_tattoos > 0 {
        let mode = if configured_outputs(data).is_some_and(|outputs| !outputs.0.is_empty()) {
            "Selected companion files enabled. Native shop listings remain off."
        } else {
            "Enable shop listings if needed."
        };
        r.warnings.push(format!(
            "{} tattoo(s). Review placement. {mode}",
            r.supported_tattoos
        ));
    }
    if r.supported_badges > 0 {
        r.warnings.push(format!(
            "{} badge(s) with imported or generated dictionaries. Badges stay outside tattoo shops.",
            r.supported_badges
        ));
    }
    if r.supported_makeup > 0 {
        r.warnings.push(format!(
            "{} makeup replacements. Unnamed YTDs require one embedded facial slot. Check slots before building.",
            r.supported_makeup
        ));
    }
    if r.garments == 0 && r.supported_tattoos + r.supported_badges + r.supported_makeup == 0 {
        r.warnings.push("No clothing records to import.".into());
    }
    if r.locked > 0 {
        r.warnings.insert(0,format!("{} locked garments will be left out. Their IDs require blank slots made from unlocked Legacy models of the same gender and category.",r.locked));
    }
    for (count, label) in [
        (
            r.decorations - r.supported_tattoos - r.supported_badges,
            "decorations. To recover exported tattoos, use Import tattoo folder and select the FiveM resource",
        ),
        (
            r.facial_overlays - r.supported_makeup,
            "locked or unrecognized facial overlays",
        ),
    ] {
        if count > 0 {
            r.warnings
                .push(format!("Excluded settings or records: {count} {label}."));
        }
    }
    Ok(r)
}

pub(crate) fn dated_save(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let name = name.to_ascii_lowercase();
    let Some(stamp) = name
        .strip_prefix("backup_")
        .and_then(|n| n.strip_suffix(".dctproj"))
    else {
        return false;
    };
    if stamp.len() != 19
        || !stamp.bytes().zip(b"0000-00-00_00-00-00").all(|(c, &mask)| {
            if mask == b'0' {
                c.is_ascii_digit()
            } else {
                c == mask
            }
        })
    {
        return false;
    }
    let number = |range: std::ops::Range<usize>| stamp[range].parse::<u32>().unwrap_or(0);
    let year = number(0..4);
    let days = match number(5..7) {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    year > 0
        && (1..=days).contains(&number(8..10))
        && number(11..13) < 24
        && number(14..16) < 60
        && number(17..19) < 60
}

pub fn backups(folder: &Path) -> Result<Vec<PathBuf>> {
    local(folder)?;
    ensure!(
        unlinked(folder)?.is_some_and(|m| m.is_dir()),
        "Choose a Durty project folder"
    );
    let dir = folder.join("backups");
    let mut saves = Vec::new();
    if unlinked(&dir)?.is_some_and(|m| m.is_dir()) {
        for entry in std::fs::read_dir(dir)? {
            crate::progress::checkpoint()?;
            let path = entry?.path();
            if dated_save(&path) && unlinked(&path)?.is_some_and(|m| m.is_file()) {
                saves.push(path);
            }
        }
        saves.sort_by_cached_key(|p| {
            std::cmp::Reverse(
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .to_ascii_lowercase(),
            )
        });
    }
    Ok(saves)
}

pub fn backup_root(save: &Path) -> Result<Option<PathBuf>> {
    if save
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("lastautobackup.dctproj"))
        && let Some(folder) = save.parent().filter(|p| !p.as_os_str().is_empty())
    {
        local(save)?;
        let data = folder.join("data");
        if unlinked(folder)?.is_some_and(|m| m.is_dir())
            && unlinked(save)?.is_some_and(|m| m.is_file())
            && unlinked(&data)?.is_some_and(|m| m.is_dir())
        {
            return Ok(Some(data));
        }
        return Ok(None);
    }
    let Some(dir) = save.parent() else {
        return Ok(None);
    };
    if !dated_save(save)
        || !dir
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("backups"))
    {
        return Ok(None);
    }
    let Some(folder) = dir.parent().filter(|p| !p.as_os_str().is_empty()) else {
        return Ok(None);
    };
    local(save)?;
    let data = folder.join("data");
    if unlinked(folder)?.is_some_and(|m| m.is_dir())
        && unlinked(dir)?.is_some_and(|m| m.is_dir())
        && unlinked(save)?.is_some_and(|m| m.is_file())
        && unlinked(&data)?.is_some_and(|m| m.is_dir())
    {
        return Ok(Some(data));
    }
    Ok(None)
}

pub fn folder_save(folder: &Path) -> Result<Option<PathBuf>> {
    if !folder.is_dir() {
        return Ok(None);
    }
    local(folder)?;
    ensure!(
        unlinked(folder)?.is_some_and(|m| m.is_dir()),
        "Select a local Durty folder"
    );
    let mut primary = None;
    let mut backup = None;
    for entry in std::fs::read_dir(folder)? {
        crate::progress::checkpoint()?;
        let file = entry?.path();
        if !file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("dctproj"))
            || !unlinked(&file)?.is_some_and(|m| m.is_file())
        {
            continue;
        }
        let target = if file
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("lastautobackup.dctproj"))
        {
            &mut backup
        } else {
            &mut primary
        };
        ensure!(
            target.is_none(),
            "Multiple Durty projects. Select a .dctproj file directly."
        );
        *target = Some(file);
    }
    if let Some(save) = primary.or(backup) {
        return Ok(Some(save));
    }
    if folder.join("backups").is_dir() && folder.join("data").is_dir() {
        return Ok(backups(folder)?.into_iter().next());
    }
    Ok(None)
}

#[test]
fn dated_backup_order_and_asset_scope() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let folder = temp.path();
    let dir = folder.join("backups");
    std::fs::create_dir(&dir)?;
    let early = dir.join("backup_2024-02-29_23-59-59.dctproj");
    let late = dir.join("BACKUP_2026-12-19_15-40-46.DCTPROJ");
    for file in [
        &early,
        &late,
        &dir.join("backup_2025-02-29_23-59-59.dctproj"),
        &dir.join("backup_2026-12-19_24-00-00.dctproj"),
    ] {
        std::fs::write(file, b"")?;
    }
    assert_eq!(backups(folder)?, vec![late.clone(), early.clone()]);
    assert_eq!(backup_root(&late)?, None);
    std::fs::create_dir(folder.join("data"))?;
    assert_eq!(backup_root(&early)?, Some(folder.join("data")));
    assert_eq!(folder_save(folder)?, Some(late));
    let primary = folder.join("main.dctproj");
    std::fs::write(&primary, b"")?;
    assert_eq!(folder_save(folder)?, Some(primary));
    Ok(())
}

pub fn asset_root(folder: &Path) -> Result<PathBuf> {
    let data = folder.join("data");
    if unlinked(&data)?.is_some_and(|m| m.is_dir()) {
        Ok(data)
    } else {
        Ok(folder.to_owned())
    }
}

#[test]
fn folder_uses_primary_then_backup_and_rejects_ambiguity() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let folder = tmp.path();
    assert!(folder_save(folder)?.is_none());
    let backup = folder.join("lastautobackup.dctproj");
    std::fs::write(&backup, b"")?;
    assert_eq!(folder_save(folder)?, Some(backup));
    assert_eq!(asset_root(folder)?, folder);
    std::fs::create_dir(folder.join("data"))?;
    assert_eq!(asset_root(folder)?, folder.join("data"));
    let primary = folder.join("Demo.DCTPROJ");
    std::fs::write(&primary, b"")?;
    assert_eq!(folder_save(folder)?, Some(primary));
    std::fs::write(folder.join("another.dctproj"), b"")?;
    assert!(folder_save(folder).is_err());
    Ok(())
}

pub fn archived(path: &Path) -> bool {
    path.extension().is_some_and(|e| {
        ["zip", "dctpackage", "dctexport"]
            .iter()
            .any(|ext| e.eq_ignore_ascii_case(ext))
    })
}
fn unpack(path: &Path, scratch: &Path, inspect: bool) -> Result<PathBuf> {
    local(path)?;
    ensure!(
        unlinked(path)?.is_some_and(|m| m.is_file()),
        "Choose a local Durty archive"
    );
    crate::package::unpack_durty(path, scratch, inspect)
}
fn native_package(path: &Path) -> Result<Option<std::fs::File>> {
    use std::io::{Read, Seek};
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("dctpackage"))
    {
        return Ok(None);
    }
    local(path)?;
    ensure!(
        unlinked(path)?.is_some_and(|m| m.is_file()),
        "Select a local Durty package"
    );
    let mut file = std::fs::File::open(path)?;
    let mut initial = [0; 2];
    file.read_exact(&mut initial)?;
    if &initial == b"PK" {
        return Ok(None);
    }
    file.rewind()?;
    Ok(Some(file))
}

fn package_targets(data: &Value, folder: &Path) -> Result<HashMap<String, PathBuf>> {
    let mut targets = HashMap::new();
    let mut add = |record: &Value, key: &str, ext: &str, sidecar: bool| -> Result<()> {
        let leaf = record[key].as_str().context("Missing package asset name")?;
        let id = if sidecar {
            Path::new(leaf).file_stem().and_then(|s| s.to_str())
        } else {
            record["Id"].as_str()
        }
        .context("Missing package item ID")?
        .to_ascii_lowercase();
        ensure!(
            uuid::Uuid::parse_str(&id).is_ok()
                && crate::package::safe_component(leaf)
                && Path::new(leaf)
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case(ext)),
            "Invalid package asset name or ID"
        );
        let dest = folder.join(leaf);
        if let Some(old) = targets.insert(id, dest.clone()) {
            ensure!(old == dest, "Conflicting package asset references")
        }
        Ok(())
    };
    for row in data["ClothData"]
        .as_array()
        .context("No clothing in Durty package")?
    {
        if row["IsDummy"] == true || row["CreatorInfoData"]["IsLocked"] != false {
            continue;
        }
        add(row, "MainPath", "ydd", false)?;
        // Sidecars have no independent item record. Only resolve an explicit
        // UUID filename to an asset with that ID, never by payload order.
        for (key, ext) in [
            ("FirstPersonModelFilePath", "ydd"),
            ("AlternationModelFilePathTwo", "ydd"),
            ("AlternationModelFilePathThree", "ydd"),
            ("MeshPhysicsFilePath", "yld"),
        ] {
            if !row[key].is_null() && row[key] != "" {
                add(row, key, ext, true).with_context(|| {
                    format!("Expected a UUID filename for {key} in this package")
                })?;
            }
        }
        for texture in row["Textures"]
            .as_array()
            .context("Missing package textures")?
        {
            if texture["IsDummy"] == false {
                add(texture, "FilePath", "ytd", false)?;
            }
        }
    }
    for row in data["DecorationData"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| native_decoration(r))
    {
        add(
            row,
            "MainPath",
            decoration_extension(row).context("Missing decoration format")?,
            false,
        )?;
    }
    for (row, _, ext) in replacements(data) {
        add(row, "MainPath", ext, false)?;
    }
    Ok(targets)
}

fn inspection_data(path: &Path) -> Result<Value> {
    let data = if let Some(file) = native_package(path)? {
        crate::dct_decode::package(file, |_| Ok(None))?
    } else if archived(path) {
        let scratch = tempfile::tempdir()?;
        decode_save(&unpack(path, scratch.path(), true)?)?
    } else {
        decode_save(path)?
    };
    Ok(data)
}
// Hash the decoded metadata before selecting rows. A package may contain
// gigabytes of asset payload that inspection intentionally does not read.
fn metadata_digest(data: &Value) -> Result<[u8; 32]> {
    use sha2::{Digest, Sha256};
    let mut digest = Sha256::new();
    serde_json::to_writer(&mut digest, data)?;
    Ok(digest.finalize().into())
}

pub(crate) fn picker_entries<T>(
    path: &Path,
    entry: impl Fn(usize, &Value) -> T,
) -> Result<(Vec<T>, SourceSettings, [u8; 32])> {
    let data = inspection_data(path)?;
    let rows = data["ClothData"]
        .as_array()
        .context("Missing Durty clothing list")?;
    let mut result = Vec::with_capacity(rows.len());
    for (index, row) in garment_rows(rows, 0)
        .chain(artwork_rows(&data, rows.len()))
        .enumerate()
    {
        if index.is_multiple_of(256) {
            crate::progress::checkpoint()?;
        }
        result.push(entry(index, &row));
    }
    ensure!(
        !result.is_empty(),
        "No garments or supported artwork in Durty project"
    );
    Ok((result, source_settings(&data), metadata_digest(&data)?))
}

fn artwork_rows(data: &Value, start: usize) -> impl Iterator<Item = Value> + '_ {
    let designs = data["DecorationData"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| native_decoration(r))
        .map(|r| {
            (
                r,
                if r["Type"] == 0 { "Badge" } else { "Tattoo" },
                r["NameHash"].as_str().unwrap_or_default().to_owned(),
            )
        });
    let faces = replacements(data).map(|(r, slot, _)| {
        let label = slot.unwrap_or_else(|| {
            format!(
                "Read slot from YTD · {}",
                original_name(r)
                    .unwrap_or_else(|| r["MainPath"].as_str().unwrap_or_default().to_owned())
            )
        });
        (r, "Makeup", label)
    });
    designs.chain(faces).enumerate().map(move |(offset,(row,kind,name))| {
        let gender = match row["TargetGender"].as_u64() {Some(0)=>"male",Some(1)=>"female",_=>"unisex"};
        serde_json::json!({"index":start+offset,"slot":kind,"name":name,"gender":gender,
            "original":original_name(row),"textures":1,"position":row["Position"].as_u64().unwrap_or(offset as u64),
            "creator":row["CreatorInfoData"]["Name"].as_str(),"texture_names":[row["TxtHash"],row["TxdHash"]]})
    })
}
fn garment_rows(rows: &[Value], offset: usize) -> impl Iterator<Item = Value> + '_ {
    rows.iter().enumerate().skip(offset).map(|(index,row)| {
        let slot=row["DrawableType"].as_u64().and_then(|n|SLOTS.get(n as usize));
        let gender=match row["TargetGender"].as_u64(){Some(0)=>Some("male"),Some(1)=>Some("female"),_=>None};
        serde_json::json!({"index":index,"slot":slot,"gender":gender,"position":row["Position"],
            "name":row["Name"],"original":original_name(row),"textures":row["Textures"].as_array().map_or(0,Vec::len),
            "texture_names":row["Textures"].as_array().into_iter().flatten().filter(|t|t["IsDummy"]!=true).filter_map(original_name).collect::<Vec<_>>(),
            "locked":row["CreatorInfoData"]["IsLocked"],"dummy":row["IsDummy"]==true,
            "creator":row["CreatorInfoData"]["Name"].as_str(),"audio":mapped_sound(row),"audio_preset":row["AudioPreset"],"head_switch_flags":head_switches(row).unwrap_or_default(),"options":imported_options(row)})
    })
}

pub fn inspect(
    path: &Path,
    offset: usize,
    limit: usize,
    query: &str,
    include_artwork: bool,
    revision: Option<&mut [u8; 32]>,
) -> Result<Value> {
    ensure!(
        (1..=500).contains(&limit),
        "Choose a page size from 1 to 500"
    );
    let data = inspection_data(path)?;
    if let Some(revision) = revision {
        *revision = metadata_digest(&data)?;
    }
    let mut summary = serde_json::to_value(report(&data)?)?;
    let rows = data["ClothData"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    // Unfiltered clothing positions are already known. Only materialize the
    // requested range, even when artwork follows the last garment.
    let mut page = Vec::new();
    let mut matched = 0;
    let mut remaining = rows;
    if query.is_empty() {
        page.extend(garment_rows(rows, offset).take(limit));
        matched = rows.len();
        remaining = &[];
    }
    let artwork =
        artwork_rows(&data, rows.len()).take(if include_artwork { usize::MAX } else { 0 });
    for row in garment_rows(remaining, 0).chain(artwork) {
        if crate::durty_picker::matches_row(&row, query) {
            if matched >= offset && page.len() < limit {
                page.push(row);
            }
            matched += 1;
        }
    }
    summary["matched"] = serde_json::json!(matched);
    let next = offset.saturating_add(page.len());
    summary["next_offset"] = serde_json::json!((next < matched).then_some(next));
    summary["garments_page"] = Value::Array(page);
    Ok(summary)
}

fn select_rows(data: &mut Value, indices: &[usize]) -> Result<()> {
    ensure!(
        !indices.is_empty(),
        "Select at least one garment or artwork row"
    );
    let mut selected = indices.to_vec();
    selected.sort_unstable();
    selected.dedup();
    ensure!(selected.len() == indices.len(), "Repeated garment index");
    let rows = data["ClothData"]
        .as_array()
        .context("Missing Durty clothing list")?;
    let start = rows.len();
    let (garments, artwork) = selected.split_at(selected.partition_point(|&i| i < start));
    let mut wanted = artwork.iter().copied().peekable();
    let mut tattoos = Vec::new();
    let mut end = start;
    for row in data["DecorationData"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| native_decoration(r))
    {
        if wanted.next_if_eq(&end).is_some() {
            tattoos.push(row.clone());
        }
        end += 1;
    }
    let mut faces = Vec::new();
    for (row, _, _) in replacements(data) {
        if wanted.next_if_eq(&end).is_some() {
            faces.push(row.clone());
        }
        end += 1;
    }
    ensure!(
        selected.last().is_some_and(|i| *i < end),
        "Durty selection index out of range"
    );
    data["DecorationData"] = Value::Array(tattoos);
    data[FACE_LISTS[0]] = Value::Array(faces);
    data[FACE_LISTS[1]] = Value::Array(Vec::new());
    let mut wanted = garments.iter().copied().peekable();
    let mut index = 0usize;
    data["ClothData"].as_array_mut().unwrap().retain(|_| {
        let keep = wanted.next_if_eq(&index).is_some();
        index += 1;
        keep
    });
    Ok(())
}

#[cfg(test)]
pub fn read(
    path: &Path,
    root: &Path,
    scratch: &Path,
    allow_relink: bool,
) -> Result<(Project, usize, Report)> {
    read_for_import(path, root, scratch, allow_relink, false, false, None)
}
pub fn read_for_import(
    path: &Path,
    root: &Path,
    scratch: &Path,
    allow_relink: bool,
    defer: bool,
    reserve_locked: bool,
    selection: Option<crate::durty_picker::Selection<'_>>,
) -> Result<(Project, usize, Report)> {
    let folder = scratch.join("durty");
    let mut source_overlays = Vec::new();
    let (data, root) = if let Some(file) = native_package(path)? {
        std::fs::create_dir(&folder)?;
        let data = crate::dct_decode::package(file, |data| {
            if let Some(selection) = selection {
                selection.verify(|| metadata_digest(data))?;
                if let Some(indices) = selection.indices {
                    select_rows(data, indices)?;
                }
            }
            Ok(Some(package_targets(data, &folder)?))
        })?;
        (data, folder.as_path())
    } else {
        let (mut data, root) = if archived(path) {
            std::fs::create_dir(&folder)?;
            (
                decode_save(&unpack(path, &folder, false)?)?,
                folder.as_path(),
            )
        } else {
            (decode_save(path)?, root)
        };
        if let Some(selection) = selection {
            selection.verify(|| metadata_digest(&data))?;
        }
        if let Some(indices) = selection.and_then(|s| s.indices) {
            if root.join("tattoos_dump.json").is_file()
                && let Some(base) = data["CollectionName"].as_str()
                && crate::pack::validate_name(base).is_ok()
            {
                for row in data["DecorationData"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|r| native_decoration(r))
                {
                    source_overlays.push(crate::tattoo::TattooSpec {
                        name: row["NameHash"]
                            .as_str()
                            .unwrap_or_default()
                            .to_ascii_lowercase(),
                        collection: Some(format!("{base}_overlays")),
                        zone: decoration_zone(row)?,
                        badge: row["Type"] == 0,
                        female: row["TargetGender"] == 1,
                        ..Default::default()
                    });
                }
            }
            select_rows(&mut data, indices)?;
        }
        (data, root)
    };
    let mut summary = report(&data)?;
    if selection.is_some_and(|s| s.indices.is_some()) && summary.garments > 0 {
        summary.warnings.push(
            "Selected rows only. Add-on export assigns new drawable IDs in selection source order."
                .into(),
        );
    }
    let rows = data["ClothData"]
        .as_array()
        .filter(|r| {
            !r.is_empty()
                || summary.supported_tattoos + summary.supported_badges + summary.supported_makeup
                    > 0
        })
        .context("No garments or supported overlays in Durty project")?;
    ensure!(
        summary.locked == 0 || reserve_locked,
        "Project contains locked garments. Set reserve_locked to true to omit them and reserve their IDs."
    );
    ensure!(
        rows.is_empty() || summary.locked < rows.len(),
        "No unlocked garments in this project."
    );
    let clothes_dump =
        data["CreateClothesInfoFile"] == true && data["SelectedFivemGameBuild"] == 75;
    if data["CreateClothesInfoFile"] == true && !clothes_dump {
        summary.warnings.push("Clothing info export disabled. Global IDs are only verified for Durty build preset 75.".into());
    }
    let mut files = Assets::scan(root)?;
    files.allow_relink = allow_relink;
    files.scratch = Some(scratch.to_owned());
    let field = |key: &str| data[key].as_str().unwrap_or_default().to_owned();
    let details = crate::project::Details {
        title: field("ProjectName"),
        author: field("ProjectAuthor"),
        version: field("ProjectVersion"),
        notes: field("ProjectDescription")
            .replace("\r\n", "\n")
            .replace('\r', "\n"),
    };
    details.validate()?;
    let mut collection = |key: &str| {
        let value = field(key);
        if !value.is_empty() && crate::pack::validate_name(&value).is_err() {
            summary.warnings.push(format!(
                "Invalid {key} omitted. Set a collection name before export."
            ));
            String::new()
        } else {
            value.to_ascii_lowercase()
        }
    };
    let mut shared = collection("CollectionName");
    let mut female = collection("FemaleCollectionName");
    if data["RemoveDefaultClothResourcePrefix"] == false {
        if female.is_empty() {
            female.clone_from(&shared);
        }
        for (value, prefix) in [(&mut shared, "mp_m_"), (&mut female, "mp_f_")] {
            if !value.is_empty() {
                if value.len() + prefix.len() <= 48 {
                    value.insert_str(0, prefix);
                } else {
                    summary.warnings.push(format!("Collection {value} exceeds 48 characters with the Durty {prefix} prefix. Review the collection name before export."));
                }
            }
        }
    }
    let disable_draft_autosave = data["AutoSaveProjectEnabled"] == false;
    if disable_draft_autosave {
        summary.warnings.push("Draft autosave is off in this project. Save manually or enable draft autosave in Studio.".into());
    }
    let mut project = Project {
        disable_draft_autosave,
        collection_name: shared,
        female_collection_name: female,
        single_player_order: data["SingleplayerSetupOrder"]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok()),
        clothes_dump,
        tattoo_outputs: tattoo_outputs(&data),
        tattoos_dump: data["CreateDecorationsInfoFile"] == true,
        category_folders: data["CreateSubfolderForClothDrawableTypes"] == true,
        auto_compress_imports: data["AutoSelectDx11CompressionFormats"] == true,
        review_duplicates: data["AlwaysImportDuplicatesWithoutConfirmation"] == false,
        fill_reserved_ids: data["ReplaceDummysOnAdding"] == true,
        keep_ids_on_remove: data["ReplaceWithDummyOnRemove"] == true,
        details,
        addon: true,
        ..Default::default()
    };
    let key = |row: &Value| -> Result<_> {
        Ok((
            number(row, "DrawableType")?,
            number(row, "TargetGender")?,
            number(row, "ClothType")?,
        ))
    };
    let mut templates = HashMap::new();
    let mut recovered_masks = 0;
    let mut pending = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        files.row = i;
        let locked = row["CreatorInfoData"]["IsLocked"]
            .as_bool()
            .with_context(|| format!("Missing lock status on Durty garment {}", i + 1))?;
        if locked || row["IsDummy"] == true {
            pending.push(i);
            project.items.push(Item::default());
        } else {
            let mut item =
                garment(row, &mut files).with_context(|| format!("Durty garment {}", i + 1))?;
            match files.restore_mask(row, &mut item) {
                Ok(true) => recovered_masks += 1,
                Ok(false) => {}
                Err(e) => {
                    crate::progress::checkpoint()?;
                    summary.warnings.push(format!(
                        "Garment {} · review first-person mask: {e:#}",
                        i + 1
                    ));
                }
            }
            item.auto_compress = project.auto_compress_imports;
            if data["UseTextureNameForUniqueNameHash"] == true {
                texture_shop_names(row, &mut item)?;
            }
            templates.entry(key(row)?).or_insert(i);
            project.items.push(item);
        }
    }
    if recovered_masks > 0 {
        summary.warnings.push(format!("Restored custom first-person masks on {recovered_masks} garments from matching local assets. Review offsets and files before export. Durty supplied no mask checksums."));
    }
    let mut generated = HashMap::new();
    for i in pending {
        let row = &rows[i];
        let template = *templates.get(&key(row)?).with_context(|| {
            format!(
                "Reserved garment {} needs a real model of the same gender and category.",
                i + 1
            )
        })?;
        let index = number(row, "Position")?;
        let blank = match generated.entry(template) {
            std::collections::hash_map::Entry::Occupied(v) => v.into_mut(),
            std::collections::hash_map::Entry::Vacant(v) => {
                v.insert(project.items[template].reservation(scratch, index)?)
            }
        };
        let mut item = blank.clone();
        item.index = index;
        // Only read descriptive fields from placeholders, never linked assets.
        let mut names: Vec<_> = row["Textures"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| {
                Some((
                    u32::try_from(t["Position"].as_u64()?).ok()?,
                    original_name(t)?,
                ))
            })
            .collect();
        names.sort_by_key(|entry| entry.0);
        garment_metadata(row, &mut item, names)?;
        project.items[i] = item;
    }
    project.female = project.items.iter().all(|i| i.gender == "female");
    let companions = configured_outputs(&data).is_some_and(|outputs| !outputs.0.is_empty());
    for (index, row) in data["DecorationData"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        if native_decoration(row) {
            crate::progress::checkpoint()?;
            let mut design = decoration(row, &mut files, scratch, &mut summary)
                .with_context(|| format!("Durty tattoo {}", index + 1))?;
            let base = field("CollectionName");
            if crate::pack::validate_name(&base).is_ok() {
                design.spec.collection = Some(format!("{base}_overlays"));
            }
            design.spec.configs_only = companions && !design.spec.badge;
            project.tattoos.push(design);
        }
    }
    crate::tattoo::validate_identities(&project.tattoos)?;
    let unresolved = |d: &&crate::tattoo::Design| {
        let spec = &d.spec;
        (spec.durty_facing.is_some() && spec.facing.is_none())
            || (spec.durty_update_group.is_some() && spec.update_group.is_none())
    };
    let pending = project.tattoos.iter().filter(unresolved).count();
    if pending > 0 {
        crate::tattoo::recover_selected_dump(
            &mut project.tattoos,
            root,
            &mut summary.warnings,
            &source_overlays,
        );
        let remaining = project.tattoos.iter().filter(unresolved).count();
        if remaining < pending {
            summary.warnings.push(format!(
                "Recovered placement for {} overlays from tattoos_dump.json. Check against the latest Durty export.",
                pending - remaining
            ));
        }
        if remaining > 0 {
            summary.warnings.push(format!(
                "Review facing and update group for {remaining} overlays. Unknown Durty values use zone defaults."
            ));
        }
    }
    recover_makeup(&data, &mut files, scratch, &mut project, &mut summary)?;
    summary.pending = files.pending;
    summary.checksum_matches = files.renamed;
    summary.unverified_assets = files.unverified;
    if !defer {
        summary.verify_sources(&mut project)?;
    }
    if files.renamed > 0 {
        summary.warnings.push(format!(
            "Recovered {} renamed assets by checksum. Verify the matches before building.",
            files.renamed
        ));
    }
    Ok((project, files.original, summary))
}
#[cfg(test)]
mod tests {
    #[test]
    fn migration_review_preserves_unmapped_resource_target_ids() -> anyhow::Result<()> {
        for id in [2, 98765, -1] {
            let data = serde_json::json!({"TargetResourceType": id});
            let report = serde_json::to_value(super::report(&data)?)?;
            assert_eq!(report["source_target_resource_type"], id);
            let settings = super::source_settings(&data);
            assert_eq!(settings.disabled, 0);
            assert_eq!(
                settings.lines,
                [format!(
                    "Durty resource target ID {id} · Choose the export target in Studio"
                )]
            );
        }
        for invalid in [serde_json::json!(1.5), serde_json::json!("private")] {
            let data = serde_json::json!({"TargetResourceType": invalid});
            let report = serde_json::to_value(super::report(&data)?)?;
            assert!(report.get("source_target_resource_type").is_none());
            assert!(super::source_settings(&data).lines.is_empty());
        }
        Ok(())
    }

    #[test]
    fn picker_source_settings_put_disabled_first() {
        let settings = super::source_settings(&serde_json::json!({
            "DisableExtraYmtCreation": true,
            "InformationControlSettings": {
                "25":{"Enabled":false,"Type":1,"Threshold":60000.5},
                "7":{"Enabled":true,"Type":0,"Threshold":null},
                "8":{"Enabled":false,"Type":1,"Threshold":"private"}
            }
        }));
        assert_eq!(settings.disabled, 2);
        assert_eq!(
            settings.lines,
            [
                "Off · Extra YMT output",
                "Some source checks could not be read.",
                "Off · Check 25 · Type 1 · Source threshold 60000.5",
                "On · Check 7 · Type 0"
            ]
        );
        assert!(
            super::source_settings(&serde_json::json!({}))
                .lines
                .is_empty()
        );
    }

    #[test]
    fn reports_source_checks_without_copying_unknown_fields() -> anyhow::Result<()> {
        let report = super::report(&serde_json::json!({
            "DisableExtraYmtCreation": true,
            "DisableAllDataValidations": false,
            "InformationControlSettings": {
                "25":{"Enabled":false,"Type":1,"Threshold":60000.5},
                "7":{"Enabled":true,"Type":0,"Threshold":null,"Unknown":"private"},
                "bad":{"Enabled":true,"Type":1,"Threshold":42},
                "10":{"Enabled":true,"Type":2,"Threshold":"private"}
            }
        }))?;
        let value = serde_json::to_value(&report)?;
        assert_eq!(
            value["source_checks"],
            serde_json::json!([
                {"id":7,"enabled":true,"type":0,"threshold":null},
                {"id":25,"enabled":false,"type":1,"threshold":60000.5}
            ])
        );
        assert_eq!(report.source_disabled_options, ["DisableExtraYmtCreation"]);
        for text in [
            "could not be read",
            "suppressed extra output",
            "disabled some checks",
        ] {
            assert!(report.warnings.iter().any(|line| line.contains(text)));
        }
        Ok(())
    }
    #[test]
    fn managed_copy_name_uses_valid_dlc_name() -> anyhow::Result<()> {
        for (name, expected) in [
            ("my_clothes-01", "my_clothes-01"),
            ("", "clothing_project"),
            ("../escape", "clothing_project"),
            ("CON", "clothing_project"),
            ("lpt1", "clothing_project"),
            ("invalid name", "clothing_project"),
        ] {
            let report = super::report(&serde_json::json!({"DlcName": name}))?;
            assert_eq!(report.suggested_project_name, expected);
            assert!(
                serde_json::to_value(&report)?
                    .get("suggested_project_name")
                    .is_none()
            );
        }
        assert_eq!(
            super::report(&serde_json::json!({}))?.suggested_project_name,
            "clothing_project"
        );
        Ok(())
    }

    #[test]
    fn unnamed_makeup_requires_one_unambiguous_diffuse() {
        let slot = "MP_FM_FAOV_EYEBROWM_007".to_string();
        assert_eq!(
            super::embedded_makeup_slot(vec!["detail".into(), slot.clone()]).unwrap(),
            "mp_fm_faov_eyebrowm_007.ytd"
        );
        assert!(super::embedded_makeup_slot(vec!["detail".into()]).is_err());
        assert!(super::embedded_makeup_slot(vec![slot.clone(), slot.to_lowercase()]).is_err());
        assert!(super::embedded_makeup_slot(vec![slot, "mp_fm_faov_eyebrowm_008".into()]).is_err());
    }

    #[test]
    fn facial_import_requires_unique_explicit_slot_and_unlock() -> anyhow::Result<()> {
        let row = serde_json::json!({"CreatorInfoData":{"IsLocked":false},"MainPath":"abc.png","OriginalFileName":"MP_FM_FAOV_eyebrowm_006.PNG"});
        let mut conflict = row.clone();
        conflict["MainPath"] = serde_json::json!("mp_fm_faov_eyebrowm_008.png");
        let mut locked = row.clone();
        locked["CreatorInfoData"] = serde_json::Value::Null;
        let mut data = serde_json::json!({"ClothData":[{}],"FacialOverlayData":[row,conflict],"FacialoverlayData":[locked]});
        assert_eq!(super::replacements(&data).count(), 1);
        let report = super::report(&data)?;
        assert_eq!((report.facial_overlays, report.supported_makeup), (3, 1));
        super::select_rows(&mut data, &[0])?;
        assert_eq!(super::replacements(&data).count(), 0);
        Ok(())
    }

    #[test]
    fn selected_rows_preserve_source_order_and_skip_unselected_locks() -> anyhow::Result<()> {
        let source = serde_json::json!({"ClothData":[{"Position":12},{"CreatorInfoData":{"IsLocked":true}},{"Position":7}]});
        for invalid in [vec![], vec![0, 0], vec![3]] {
            let mut data = source.clone();
            assert!(super::select_rows(&mut data, &invalid).is_err());
            assert_eq!(source, data);
        }
        let mut data = source.clone();
        super::select_rows(&mut data, &[2, 0])?;
        assert_eq!(
            data["ClothData"],
            serde_json::json!([{"Position":12},{"Position":7}])
        );
        Ok(())
    }

    use super::*;
    use serde_json::json;
    use std::fs;

    #[test]
    fn imported_hair_controls_respect_slot_and_enabled_state() -> Result<()> {
        let mut row = json!({"PedComponentOptions":{"HideHairs":true},"PedPropOptions":{"CutHairs":true,"CustomCutHairs":true,"HairCutValue":0.37}});
        let mut mask = Item {
            slot: "berd".into(),
            ..Default::default()
        };
        hair_options(&mut mask, &row)?;
        assert!(mask.hides_hair());
        let hat = || Item {
            slot: "p_head".into(),
            ..Default::default()
        };
        let mut custom = hat();
        hair_options(&mut custom, &row)?;
        assert_eq!(custom.hair_scale(), Some(-0.37));
        row["PedPropOptions"]["HairCutValue"] = json!(2.0);
        assert!(hair_options(&mut hat(), &row).is_err());
        row["PedPropOptions"]["CutHairs"] = json!(false);
        row["PedPropOptions"]["HairCutValue"] = json!(0.0);
        let mut disabled = hat();
        hair_options(&mut disabled, &row)?;
        assert!(disabled.tags.is_empty());
        for key in ["HideHairs", "CutHairs"] {
            let mut zero = hat();
            hair_options(
                &mut zero,
                &json!({"PedPropOptions":{(key):true,"HairCutValue":0}}),
            )?;
            assert_eq!(zero.hair_scale(), None);
        }
        for (options, expected) in [
            (json!({"HairCutValue":0.41}), -0.41),
            (json!({"CutHairs":true,"HairCutValue":0.42}), -0.42),
            (json!({"HideHairs":true,"HairCutValue":0.43}), -0.43),
            (json!({"HideHairs":true,"HairCutValue":-1.0}), 1.0),
            (json!({"CutHairs":true,"HairCutValue":-0.5}), 0.5),
            (
                json!({"CutHairs":true,"CustomCutHairs":true,"HairCutValue":-0.5}),
                0.5,
            ),
            (json!({"HairCutValue":-0.34999996423721313}), 0.34999996),
        ] {
            let row = json!({"DrawableType":12,"ClothType":1,"PedPropOptions":options});
            let mut fitted = hat();
            hair_options(&mut fitted, &row)?;
            assert_eq!(fitted.hair_scale(), Some(expected));
            assert!(imported_options(&row).is_none());
        }
        Ok(())
    }

    #[test]
    fn durty_behavior_roundtrip() -> Result<()> {
        let temp = tempfile::tempdir()?;
        for file in ["shoes.ydd", "hat.ydd", "diff.ytd"] {
            fs::write(temp.path().join(file), file)?;
        }
        let mut files = Assets::scan(temp.path())?;
        let mut shoes = json!({"IsDummy":false,"CreatorInfoData":{"IsLocked":false},"ClothType":0,"DrawableType":6,"DrawableSkinType":0,"TargetGender":1,"Position":0,"MainPath":"shoes.ydd","Textures":[{"Position":0,"FilePath":"diff.ytd","IsDummy":false}],"PedComponentOptions":{"Flags":513},"PedComponentFlags":{"HighHeelHeight":-0.75}});
        let mut hat = shoes.clone();
        hat["ClothType"] = json!(1);
        hat["DrawableType"] = json!(12);
        hat["MainPath"] = json!("hat.ydd");
        hat["PedComponentFlags"] = Value::Null;
        hat["PedComponentOptions"] = Value::Null;
        hat["PedPropOptions"] = json!({"PropFlags":65536});
        assert_eq!(
            report(&json!({"ClothData":[shoes,hat]}))?.advanced_options,
            0
        );
        hat["PedPropOptions"]["FirstPersonData"] = json!({"FpsPropModel":42});
        assert!(garment(&hat, &mut files)?.first_person_mask.is_none());
        assert_eq!(
            imported_options(&hat).unwrap().switches,
            ["Prop first-person mask · 42"]
        );
        for &(_, model) in crate::pack::STOCK_MASKS {
            hat["PedPropOptions"]["FirstPersonData"] = json!({"FpsPropModel":model});
            assert_eq!(
                garment(&hat, &mut files)?.first_person_mask.unwrap().model,
                model
            );
            assert_eq!(report(&json!({"ClothData":[hat]}))?.advanced_options, 0);
        }
        hat["CreatorInfoData"]["Name"] = json!("Studio Ω");
        hat["CreatorInfoData"]["SupportUrl"] = json!("https://example.org/help");
        hat["PedPropOptions"]["IsMotorcycleHelmet"] = json!(true);
        hat["PedPropOptions"]["RemoveHatInVehicle"] = json!(true);
        let imported = garment(&hat, &mut files)?;
        let saved: Item = serde_json::from_slice(&serde_json::to_vec(&imported)?)?;
        let credit = saved.durty_origin.unwrap().creator.unwrap();
        assert_eq!(credit.name, "Studio Ω");
        assert_eq!(credit.support_url, "https://example.org/help");
        assert!(saved.durty_options.is_none());
        assert_eq!(saved.behavior.flags, 65536 | 4096 | 32);
        let summary = report(&json!({"ClothData":[hat]}))?;
        assert_eq!(
            (summary.restored_head_flags, summary.advanced_options),
            (1, 0)
        );
        let mut other = hat.clone();
        other["DrawableType"] = json!(13);
        assert_eq!(head_switches(&other), None);
        assert_eq!(imported_options(&other).unwrap().switches.len(), 2);
        other = hat.clone();
        other["PedPropOptions"]["IsBulletproofHelmet"] = json!(true);
        other["PedPropOptions"]["IsAirplaneHat"] = json!(true);
        assert!(imported_options(&other).is_none());
        assert_eq!(garment(&other, &mut files)?.behavior.flags, 332320);
        other["PedPropOptions"]["IsAirplaneHat"] = json!(false);
        other["PedPropOptions"]["IsBulletproofHelmet"] = json!(false);
        other["PedPropOptions"]["IsMotorcycleHelmet"] = json!(false);
        assert_eq!(head_switches(&other), Some(32));
        other["PedPropOptions"]["RemoveHatInVehicle"] = json!(false);
        assert_eq!(garment(&other, &mut files)?.behavior.flags, 65536);
        shoes["ShopData"] = json!({"Shop":6,"RestrictionTags":[]});
        assert_eq!(
            garment(&shoes, &mut files)?.store_label(0).as_deref(),
            Some("Casino")
        );
        shoes["ShopData"]["RestrictionTags"] = json!(["HAT", "ALLOW_TIES"]);
        let mut mixed = Item {
            slot: "feet".into(),
            textures: vec!["a".into(), "dummy".into(), "c".into()],
            reserved_textures: [1].into(),
            ..Default::default()
        };
        apply_shop(&shoes, &mut mixed)?;
        texture_shop_names(
            &json!({"DrawableType":6,"Textures":[
                {"Position":2,"OriginalFileName":"third"},
                {"Position":0,"OriginalFileName":"A&B"},
                {"Position":1,"OriginalFileName":"reserved"}
            ]}),
            &mut mixed,
        )?;
        assert!(mixed.shop_entries[&0].contains("<uniqueNameHash>A&amp;B</uniqueNameHash>"));
        assert!(mixed.shop_entries[&2].contains("<uniqueNameHash>third</uniqueNameHash>"));
        assert!(!mixed.shop_entries.contains_key(&1));
        for index in [0, 2] {
            assert_eq!(mixed.store_label(index).as_deref(), Some("Casino"));
            assert_eq!(mixed.restrictions(index)?, ["HAT", "ALLOW_TIES"]);
        }
        assert_eq!(
            garment(&shoes, &mut files)?.restrictions(0)?,
            ["HAT", "ALLOW_TIES"]
        );
        shoes["ShopData"]["RestrictionTags"] = json!([]);
        shoes["ShopData"]["Shop"] = json!(999);
        assert!(garment(&shoes, &mut files)?.shop_entries.is_empty());
        shoes["ShopData"]["Shop"] = json!(10);
        assert!(garment(&shoes, &mut files)?.shop_entries.is_empty());
        let mut mask = shoes.clone();
        mask["DrawableType"] = json!(1);
        mask["PedComponentFlags"] = json!({});
        mask["AudioPreset"] = json!(38);
        let imported = garment(&mask, &mut files)?;
        assert_eq!(imported.behavior.sound(), "cloth_scuba");
        assert_eq!(imported.behavior.pending_durty_audio, None);
        shoes["AudioPreset"] = json!(35);
        let restored = garment(&shoes, &mut files)?;
        assert_eq!(restored.behavior.sound(), "shoe_high_heels");
        assert_eq!(restored.behavior.pending_durty_audio, None);
        shoes["AudioPreset"] = json!(38);
        assert_eq!(
            garment(&shoes, &mut files)?.behavior.pending_durty_audio,
            Some(38)
        );
        shoes["AudioPreset"] = json!(42);
        let mut items = [garment(&shoes, &mut files)?, garment(&hat, &mut files)?];
        assert_eq!(items[0].behavior.pending_durty_audio, Some(42));
        let edit = crate::bulk::BehaviorEdit {
            sound: Some("shoe_high_heels"),
            ..Default::default()
        };
        items[0].behavior = edit.changes(&items, &[0].into())?.remove(0).1;
        assert_eq!(items[0].behavior.pending_durty_audio, None);
        let resource = crate::pack::export(temp.path(), "migrated", true, &items)?;
        let (back, _) = crate::pack::scan_paths(&[resource], "female")?;
        assert_eq!(
            back.iter()
                .find(|i| i.slot == "p_head")
                .unwrap()
                .first_person_mask,
            items[1].first_person_mask
        );
        let feet = back.iter().find(|i| i.slot == "feet").unwrap();
        assert_eq!(feet.heel_height(), Some(-0.75));
        assert_eq!(feet.behavior.flags, 513);
        assert_eq!(feet.behavior.sound(), "shoe_high_heels");
        assert_eq!(
            back.iter()
                .find(|i| i.slot == "p_head")
                .unwrap()
                .behavior
                .flags,
            65536 | 4096 | 32
        );
        shoes["PedComponentFlags"]["HighHeelHeight"] = json!(1.0);
        assert_eq!(garment(&shoes, &mut files)?.heel_height(), None);
        shoes["PedComponentOptions"]["Flags"] = json!(4294967296u64);
        assert!(garment(&shoes, &mut files).is_err());
        Ok(())
    }

    #[test]
    fn timecycles_follow_sorted_texture_paths() -> Result<()> {
        let temp = tempfile::tempdir()?;
        for file in ["glasses.ydd", "clear.ytd", "tinted.ytd"] {
            fs::write(temp.path().join(file), file)?;
        }
        let mut files = Assets::scan(temp.path())?;
        let mut row = json!({
            "IsDummy":false,"CreatorInfoData":{"IsLocked":false},"ClothType":1,
            "DrawableType":13,"DrawableSkinType":0,"TargetGender":0,
            "Position":0,"MainPath":"glasses.ydd",
            "Textures":[
                {"Position":7,"FilePath":"tinted.ytd","IsDummy":false,
                 "FirstPersonTimeCycleModifier":"glasses_blue",
                 "FirstPersonTimeCycleModifierIntensity":0.6},
                {"Position":2,"FilePath":"clear.ytd","IsDummy":false,
                 "FirstPersonTimeCycleModifier":null,
                 "FirstPersonTimeCycleModifierIntensity":1.0}
            ]
        });
        let item = garment(&row, &mut files)?;
        assert!(item.first_person_timecycle(0)?.is_none());
        assert!(item.textures[1].ends_with("tinted.ytd"));
        let modifier = item.first_person_timecycle(1)?.unwrap();
        assert_eq!((modifier.name, modifier.intensity), ("glasses_blue", 0.6));
        row["Textures"][0]["FirstPersonTimeCycleModifierIntensity"] = json!(2.0);
        assert!(garment(&row, &mut files).is_err());
        Ok(())
    }

    #[test]
    fn detects_changed_files_with_exact_names() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("exact.ydd");
        fs::write(&path, b"original")?;
        let hash = file_checksum(&path, &mut [0; 4096])?;
        let mut files = Assets::scan(tmp.path())?;
        let row = json!({"IsDummy":false,"CreatorInfoData":{"IsLocked":false},"ClothType":0,"DrawableType":11,"DrawableSkinType":1,"TargetGender":1,"Position":0,"MainPath":"exact.ydd","FileContentChecksum":hash.to_uppercase(),"Textures":[]});
        let mut report = Report::default();
        for modified in [false, true] {
            if modified {
                fs::write(&path, b"modified")?;
            }
            let mut project = Project::default();
            project.items.push(garment(&row, &mut files)?);
            report.pending = std::mem::take(&mut files.pending);
            report.verify_sources(&mut project)?;
            let origin = project.items.pop().unwrap().durty_origin;
            if modified {
                assert_eq!(origin.unwrap().changed_at_import, ["Model"]);
            } else {
                assert!(origin.unwrap().changed_at_import.is_empty());
            }
        }
        let mut project = Project::default();
        project.items.push(garment(&row, &mut files)?);
        project.items[0].durty_origin = None;
        report.pending = files.pending;
        let error = report.verify_sources(&mut project).unwrap_err();
        assert!(error.to_string().contains("Durty garment 1"));
        assert!(project.items[0].durty_origin.is_none());
        assert_eq!(
            (
                report.verified_assets,
                report.changed_assets,
                files.unverified
            ),
            (1, 1, 0)
        );
        Ok(())
    }

    #[test]
    fn original_paths_do_not_block_unique_checksum_recovery() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("assets");
        fs::create_dir(&root)?;
        let renamed = root.join("renamed.ydd");
        fs::write(&renamed, b"model")?;
        fs::write(root.join("old.ydd"), b"unrelated")?;
        fs::write(root.join("same.ytd"), b"model")?;
        let checksum = file_checksum(&renamed, &mut [0; 4096])?;
        let mut record = json!({
            "MainPath":"missing.ydd",
            "OriginalFileName":r"C:\offline\old.ydd",
            "FileContentChecksum":checksum,
        });
        let mut files = Assets::scan(&root)?;
        let denied = files.get(&record, "MainPath", "ydd", true).unwrap_err();
        assert!(denied.to_string().contains("allow_original_names"));
        files.allow_relink = true;
        for original in [r"C:\offline\old.ydd", "../old.ydd"] {
            record["OriginalFileName"] = json!(original);
            let path = files.get(&record, "MainPath", "ydd", true)?;
            assert_eq!(Path::new(&path), renamed);
        }
        assert_eq!((files.original, files.renamed), (0, 2));
        record["MainPath"] = json!("../missing.ydd");
        assert!(files.get(&record, "MainPath", "ydd", true).is_err());
        Ok(())
    }

    #[test]
    fn reconnects_by_unique_original_name_and_preserves_texture_order() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        for file in ["top.ydd", "a.ytd", "b.ytd", "top.yld"] {
            fs::write(dir.join(file), file)?;
        }
        let mut files = Assets::scan(dir)?;
        let mut row = json!({"IsDummy":false,"CreatorInfoData":{"IsLocked":false},"ClothType":0,"DrawableType":11,"DrawableSkinType":1,"TargetGender":1,"Position":9,"Name":"Top","MainPath":"missing.ydd","OriginalFileName":"top.ydd","MeshPhysicsFilePath":"top.yld","Textures":[{"Position":1,"FilePath":"missing.ytd","OriginalFileName":"b","IsDummy":false},{"Position":0,"FilePath":"a.ytd","IsDummy":false}]});
        let item = garment(&row, &mut files)?;
        let origin = item.durty_origin.as_ref().unwrap();
        assert_eq!(origin.model, "top.ydd");
        assert_eq!(origin.textures, [(1, "b".to_owned())]);
        assert_eq!(
            original_name(&json!({"OriginalFileName":"C:/Private/test.ytd"})).as_deref(),
            Some("test.ytd")
        );
        assert_eq!(files.original, 2);
        assert_eq!(
            (
                item.slot.as_str(),
                item.gender.as_str(),
                item.suffix.as_str(),
                item.index
            ),
            ("jbib", "female", "r", 9)
        );
        assert!(item.physics.unwrap().ends_with("top.yld"));
        assert!(item.textures[0].ends_with("a.ytd"));
        assert!(item.textures[1].ends_with("b.ytd"));
        fs::create_dir(dir.join("other"))?;
        fs::write(dir.join("other/top.ydd"), b"another")?;
        assert!(garment(&row, &mut Assets::scan(dir)?).is_err());
        use md5::{Digest, Md5};
        row["FileContentChecksum"] = json!(format!("{:X}", Md5::digest(b"top.ydd")));
        let recovered = garment(&row, &mut Assets::scan(dir)?)?;
        assert_eq!(Path::new(&recovered.model), dir.join("top.ydd"));
        row["FileContentChecksum"] = json!("00000000000000000000000000000000");
        assert!(garment(&row, &mut Assets::scan(dir)?).is_err());
        row["MainPath"] = json!("../top.ydd");
        assert!(garment(&row, &mut files).is_err());
        row["MainPath"] = json!("top.ydd");
        row["CreatorInfoData"]["IsLocked"] = json!(true);
        assert!(garment(&row, &mut files).is_err());
        Ok(())
    }

    #[test]
    #[ignore = "requires VCLOTH_DCT_PROJECT and uses temporary stand-in files"]
    fn local_project_managed_roundtrip() -> Result<()> {
        let path = PathBuf::from(std::env::var("VCLOTH_DCT_PROJECT")?);
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("assets");
        fs::create_dir(&root)?;
        let data = crate::dct_decode::decode(&fs::read(&path)?)?;
        let rows = data["ClothData"].as_array().unwrap();
        let mut count = 0;
        for row in rows {
            let textures = row["Textures"].as_array().unwrap();
            count += textures.len();
            for v in [
                "MainPath",
                "MeshPhysicsFilePath",
                "FirstPersonModelFilePath",
                "AlternationModelFilePathTwo",
                "AlternationModelFilePathThree",
            ]
            .iter()
            .map(|k| &row[*k])
            .chain(textures.iter().map(|v| &v["FilePath"]))
            {
                if let Some(name) = v.as_str().filter(|s| !s.is_empty()) {
                    ensure!(crate::package::safe_component(name), "Invalid reference");
                    fs::write(root.join(name), name)?;
                }
            }
        }
        let scratch = tempfile::tempdir()?;
        let (project, matched, _) = read(&path, &root, scratch.path(), true)?;
        assert_eq!(matched, 0);
        let dest = crate::project::save_import(project, &temp.path().join("converted"))?;
        fs::rename(&root, temp.path().join("offline"))?;
        let reopened = crate::project::open(&dest)?;
        assert_eq!(reopened.items.len(), rows.len());
        for (row, item) in rows.iter().zip(reopened.items.iter()) {
            assert_eq!(fs::read_to_string(&item.model)?, row["MainPath"]);
            let mut textures = row["Textures"]
                .as_array()
                .unwrap()
                .iter()
                .collect::<Vec<_>>();
            textures.sort_by_key(|v| v["Position"].as_u64());
            assert_eq!(item.textures.len(), textures.len());
            let origin = item.durty_origin.as_ref().context("Lost original names")?;
            assert_eq!(origin.model, row["OriginalFileName"].as_str().unwrap());
            assert_eq!(origin.drawable as u64, row["Position"].as_u64().unwrap());
            assert_eq!(origin.textures.len(), textures.len());
            for ((id, name), t) in origin.textures.iter().zip(&textures) {
                assert_eq!(*id as u64, t["Position"].as_u64().unwrap());
                assert_eq!(name, t["OriginalFileName"].as_str().unwrap());
            }
            for (file, record) in item.textures.iter().zip(textures) {
                assert_eq!(fs::read_to_string(file)?, record["FilePath"]);
            }
        }
        eprintln!(
            "Reopened {} garments and {count} textures offline",
            rows.len()
        );
        Ok(())
    }
}

#[test]
fn unmatched_slot_values_survive_project_serialization() -> Result<()> {
    let mut row = serde_json::json!({
        "ClothType": 1, "DrawableType": 12,
        "PedComponentOptions": {"Flags": 2147483648u32},
        "PedPropOptions": {"PropFlags": 16},
        "PedComponentFlags": {"HighHeelHeight": 1.125}
    });
    let item = Item {
        durty_options: imported_options(&row),
        ..Default::default()
    };
    let saved: Item = serde_json::from_slice(&serde_json::to_vec(&item)?)?;
    let options = saved.durty_options.unwrap();
    assert!(!options.reviewed);
    assert_eq!(
        options.switches,
        ["Component flags · 2147483648", "Heel height · 1.125"]
    );
    row["ClothType"] = 0.into();
    row["DrawableType"] = 6.into();
    assert_eq!(
        imported_options(&row).unwrap().switches,
        ["Prop flags · 16"]
    );
    row["PedPropOptions"]["PropFlags"] = 0.into();
    assert!(imported_options(&row).is_none());
    Ok(())
}

#[test]
fn durty_report_distinguishes_supported_and_omitted_settings() -> Result<()> {
    let r = report(
        &serde_json::json!({"DecorationData":[{},{}],"FacialoverlayData":[{}],"ClothData":[
            {"AudioPreset":0,"PedComponentFlags":{"Flag5":false,"HighHeelHeight":1.0},"ShopData":{"Shop":10,"RestrictionTags":[]},"PedPropOptions":{"CustomCutHairs":true,"CutHairs":true,"HairCutValue":0.3},"Textures":[{}]},
            {"Textures":[{"IsDummy":true},{}],"AudioPreset":4,"ShopData":{"RestrictionTags":["x"]},"CreatorInfoData":{"IsLocked":true},"PedPropOptions":{"IsMotorcycleHelmet":true,"RemoveHatInVehicle":true},"FirstPersonModelFilePath":"asset"}
        ]}),
    )?;
    assert_eq!(
        (
            r.garments,
            r.textures,
            r.alternates,
            r.decorations,
            r.facial_overlays
        ),
        (2, 3, 1, 2, 1)
    );
    assert_eq!(
        (
            r.locked,
            r.dummy_textures,
            r.custom_audio,
            r.custom_shop,
            r.advanced_options
        ),
        (1, 1, 1, 1, 1)
    );
    assert!(r.warnings.iter().any(|s| s.contains("locked garments")));
    Ok(())
}

#[test]
fn tattoo_companion_choices() {
    use crate::tattoo::Output::*;
    use serde_json::json;
    assert!(tattoo_outputs(&json!({})).all());
    assert!(
        tattoo_outputs(&json!({"CreateXnTattoosConfigFile":false}))
            .0
            .is_empty()
    );
    for key in ["CreateXnTattoosConfigFile", "CreateQbTattooShopConfigFile"] {
        let data = json!({(key):true,"CreateMenyooPedDecalOverlaysFile":true,"CreateRcoreTattoosConfigFile":true});
        assert_eq!(tattoo_outputs(&data).0, [XnQb, Menyoo, Rcore].into());
    }
}

#[test]
fn stock_mask_preserves_other_category_mask() -> Result<()> {
    use serde_json::json;
    let model = crate::pack::STOCK_MASKS[0].1;
    for (cloth_type, drawable, active, other, label) in [
        (0, 1, "PedComponentOptions", "PedPropOptions", "Prop"),
        (1, 12, "PedPropOptions", "PedComponentOptions", "Component"),
    ] {
        let mut row = json!({"ClothType":cloth_type,"DrawableType":drawable});
        row[active] = json!({"FirstPersonData":{"FpsPropModel":model}});
        row[other] = json!({"FirstPersonData":{"FpsPropModel":"custom_mask"}});
        assert_eq!(stock_mask(&row), Some(model));
        let item = Item {
            durty_options: imported_options(&row),
            ..Default::default()
        };
        let saved: Item = serde_json::from_slice(&serde_json::to_vec(&item)?)?;
        assert_eq!(
            saved.durty_options.unwrap().switches,
            [format!("{label} first-person mask · \"custom_mask\"")]
        );
        row[other] = Value::Null;
        assert!(imported_options(&row).is_none());
    }
    Ok(())
}

#[test]
fn mixed_shop_tags_are_preserved_for_review() {
    let row = serde_json::json!({"DrawableType": 0, "Textures": [{}], "ShopData": {"Shop": 999, "RestrictionTags": ["HAT", "hat", "bad tag!"]}});
    assert_eq!(shop_tags(&row).unwrap(), vec!["HAT"]);
    let options = imported_options(&row).unwrap();
    assert_eq!(options.switches.len(), 2);
    let restored: ImportedOptions =
        serde_json::from_str(&serde_json::to_string(&*options).unwrap()).unwrap();
    assert_eq!(*options, restored);
    let summary = report(&serde_json::json!({"ClothData":[row]})).unwrap();
    assert_eq!(summary.custom_shop, 1);
    assert_eq!(summary.advanced_options, 1);
    assert!(
        summary
            .warnings
            .iter()
            .any(|w| w.contains("Recover shop from FiveM"))
    );
}
