pub(crate) mod series;
use crate::{pack, project::Project};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{BufWriter, Write},
    path::Path,
};

pub type Labels = BTreeMap<String, String>;
pub(crate) const MAX_LABEL_BYTES: usize = 1024;

pub fn tattoo_key(name: &str) -> String {
    let upper = name.to_ascii_uppercase();
    if upper.len() <= 15 {
        return upper;
    }
    format!("TAT_{:08X}", pack::hash(&upper))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Translation {
    asset: String,
    names: Labels,
}

type Translations = BTreeMap<String, Translation>;

pub struct LabelDraft {
    pub texture: Option<usize>,
    pub(crate) series: Option<series::Series>,
    pub language: String,
    pub value: String,
    pub editing_code: bool,
    pub selected: bool,
}

impl LabelDraft {
    pub fn new(labels: &Labels) -> Self {
        Self {
            series: None,
            texture: None,
            language: "en".into(),
            value: labels.get("en").cloned().unwrap_or_default(),
            editing_code: false,
            selected: true,
        }
    }
    pub fn focus(&mut self, code: bool) {
        self.editing_code = code && self.texture.is_none();
        self.selected = true;
    }
    pub fn input(&mut self, labels: &Labels, text: Option<&str>) -> Result<()> {
        let mut next = if self.selected {
            String::new()
        } else if self.editing_code {
            self.language.clone()
        } else {
            self.value.clone()
        };
        if let Some(text) = text {
            ensure!(!text.chars().any(char::is_control), "Enter a single line.");
            next.push_str(text);
        } else {
            next.pop();
        }
        if self.editing_code {
            ensure!(
                next.len() <= 16 && next.bytes().all(|b| b.is_ascii_alphabetic() || b == b'-'),
                "Use a language code like en or pt-br."
            );
            self.language = next.to_ascii_lowercase();
            if self.series.is_none() {
                self.value = labels.get(&self.language).cloned().unwrap_or_default();
            }
        } else {
            let limit = if self.texture.is_some() {
                512
            } else {
                MAX_LABEL_BYTES
            };
            ensure!(next.len() <= limit, "Name exceeds {limit} UTF-8 bytes.");
            self.value = next;
        }
        self.selected = false;
        Ok(())
    }
    pub fn numbered_name(&self, ordinal: usize) -> String {
        format!("{} {ordinal:03}", self.value.trim())
    }
    pub fn validate_series(&self, count: usize) -> Result<()> {
        ensure!(count > 0, "Mark garments first.");
        ensure!(!self.value.trim().is_empty(), "Enter a name prefix.");
        // The last suffix is the longest, even for six-digit collections.
        validate(&Labels::from([(
            self.language.clone(),
            self.numbered_name(count),
        )]))
    }
    pub fn updated(&self, labels: &Labels, remove: bool) -> Result<Labels> {
        let mut next = labels.clone();
        if remove {
            ensure!(
                next.remove(&self.language).is_some(),
                "No saved name for this language."
            );
        } else {
            next.insert(self.language.clone(), self.value.trim().to_owned());
        }
        validate(&next)?;
        Ok(next)
    }
}

pub(crate) fn validate(names: &Labels) -> Result<()> {
    for (lang, text) in names {
        ensure!(
            (2..=16).contains(&lang.len())
                && lang.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
                && lang.split('-').all(|part| !part.is_empty()),
            "Use a lowercase language code such as en or pt-br"
        );
        ensure!(
            !text.trim().is_empty()
                && text.len() <= MAX_LABEL_BYTES
                && !text.chars().any(char::is_control),
            "Use a nonempty label of at most {MAX_LABEL_BYTES} UTF-8 bytes"
        );
    }
    Ok(())
}

fn identity(path: &str, kind: &str) -> Result<String> {
    let mut h = Sha256::new();
    h.update(kind);
    std::io::copy(&mut fs::File::open(path)?, &mut h)?;
    Ok(format!("{:x}", h.finalize()))
}

enum Source {
    Garment(usize),
    Tattoo(usize),
}
struct Catalog {
    labels: Translations,
    sources: BTreeMap<String, Source>,
    count: usize,
}
impl Catalog {
    fn new(
        project: &Project,
        name: &str,
        mut emit: Option<&mut dyn FnMut(serde_json::Value) -> Result<()>>,
    ) -> Result<Self> {
        ensure!(pack::validate_name(name).is_ok(), "Invalid resource name");
        let mut catalog = Self {
            labels: BTreeMap::new(),
            sources: BTreeMap::new(),
            count: 0,
        };
        let mut hashes = BTreeSet::new();
        let importing = emit.is_none();
        let mut register = |key: String,
                            asset: String,
                            source: Source,
                            labels: &Labels,
                            fallback: String|
         -> Result<()> {
            ensure!(
                hashes.insert(pack::hash(&key)),
                "Duplicate label hash for {key}"
            );
            let mut names = labels.clone();
            names.entry("en".into()).or_insert(fallback);
            validate(&names)?;
            if importing {
                catalog.sources.insert(key.clone(), source);
            }
            catalog.labels.insert(key, Translation { asset, names });
            Ok(())
        };
        let (build, indices) = project.fivem_build_plan()?;
        let expanded = pack::export_items(&build.items, build.addon)?;
        let positions: BTreeMap<_, _> = expanded
            .iter()
            .zip(pack::export_parts(&build.items))
            .map(|(row, (source, part))| {
                let index = indices.as_ref().map_or(source, |map| map[source]);
                (std::ptr::from_ref(row.as_ref()), (index, part))
            })
            .collect();
        let mut garment_keys = vec![None; project.items.len()];
        // The same model can back many garments. Its identity includes the
        // gender, slot and filename, so only share reads within that scope.
        let mut models = std::collections::HashMap::<_, String>::new();
        let resource = name.to_ascii_lowercase();
        for (gender, ped) in [("male", "mp_m_freemode_01"), ("female", "mp_f_freemode_01")] {
            let mut slots = BTreeMap::new();
            for item in expanded
                .iter()
                .map(|row| row.as_ref())
                .filter(|i| i.gender == gender)
            {
                ensure!(item.textures.len() <= 26, "Too many textures");
                slots
                    .entry(item.slot.as_str())
                    .or_insert_with(Vec::new)
                    .push(item);
            }
            for (collection, slots) in build.layout().pages(&resource, gender, slots, build.addon) {
                for (slot, items) in slots {
                    let id = pack::SLOTS
                        .iter()
                        .position(|s| *s == slot)
                        .context("Invalid component slot")?;
                    let prop = id >= 12;
                    for (local, item) in items.into_iter().enumerate() {
                        let (index, part) = positions[&std::ptr::from_ref(item)];
                        let drawable = if build.addon {
                            local as u32
                        } else {
                            item.index
                        };
                        // Overflow drawables share one editable label on the source garment.
                        let key = garment_keys[index].get_or_insert_with(|| {
                            format!(
                                "VCT_{:08X}",
                                pack::hash(&format!(
                                    "{resource}/{ped}/{collection}/{slot}/{drawable}"
                                ))
                            )
                        });
                        let filename = Path::new(&item.model)
                            .file_name()
                            .context("Missing model filename")?
                            .to_string_lossy();
                        if part == 0 {
                            let asset = match models.entry((gender, slot, item.model.as_str())) {
                                std::collections::hash_map::Entry::Occupied(e) => e.get().clone(),
                                std::collections::hash_map::Entry::Vacant(e) => {
                                    let asset = identity(
                                        &item.model,
                                        &format!("{gender}/{slot}/{filename}/"),
                                    )?;
                                    e.insert(asset.clone());
                                    asset
                                }
                            };
                            register(
                                key.clone(),
                                asset,
                                Source::Garment(index),
                                &project.items[index].labels,
                                format!("{slot} {drawable:03}"),
                            )?;
                        }
                        catalog.count += 1;
                        let Some(emit) = emit.as_mut() else { continue };
                        let count = item.textures.len().max(1);
                        let variations: Vec<_> = (0..count)
                            .filter(|id| {
                                !item.reserved_drawable && !item.reserved_textures.contains(id)
                            })
                            .map(|id| {
                                serde_json::json!({
                                    "texture": id,
                                    "price": item.shop_price(id),
                                    "store": item.store_key(id),
                                    "restrictions": item.restrictions(id).ok(),
                                })
                            })
                            .collect();
                        let mut row = serde_json::json!({
                            "kind": if prop {"prop"} else {"component"},
                            "label": key, "item": index, "ped": ped, "slot": slot,
                            "component": if prop {id-12} else {id},
                            "collection": collection, "drawable": drawable, "model": filename,
                            "textureCount": count, "reserved": item.reserved_drawable
                        });
                        row["variations"] = serde_json::Value::Array(variations);
                        if let Some(origin) = &item.durty_origin {
                            row["durtyOrigin"] = serde_json::to_value(origin)?;
                        }
                        emit(row)?;
                    }
                }
            }
        }
        ensure!(catalog.count == expanded.len(), "Unknown ped gender");
        let assets = crate::tattoo::asset_names(&project.tattoos)?;
        for (n, design) in project.tattoos.iter().enumerate() {
            let spec = &design.spec;
            let name = spec.name.trim().to_ascii_lowercase();
            let key = tattoo_key(&assets[n]);
            register(
                key.clone(),
                identity(&design.png, &assets[n])?,
                Source::Tattoo(n),
                &spec.labels,
                name.replace('_', " "),
            )?;
            let collection = spec.checked_collection()?;
            if let Some(emit) = emit.as_mut() {
                emit(
                    serde_json::json!({"kind":if spec.badge {"badge"} else {"tattoo"},"label":key,"collection":collection,"shop_id":spec.shop_id,"preset":name,"zone":spec.zone.game_name(),"gender":if spec.female{"female"}else{"male"},"shop":spec.shop,"cost":spec.cost,"position":spec.position,"scale":spec.scale,"rotation":spec.rotation}),
                )?;
            }
            catalog.count += 1;
        }
        ensure!(catalog.count > 0, "Project is empty");
        Ok(catalog)
    }
}

fn gxt2(file: fs::File, entries: &[(u32, &Translation)], lang: &str) -> Result<()> {
    let mut data = BufWriter::new(file);
    data.write_all(b"2TXG")?;
    data.write_all(&u32::try_from(entries.len())?.to_le_bytes())?;
    let mut offset = 16 + entries.len() * 8;
    let values = entries.iter().map(|(hash, row)| {
        (
            *hash,
            row.names.get(lang).unwrap_or_else(|| &row.names["en"]),
        )
    });
    for (hash, value) in values.clone() {
        data.write_all(&hash.to_le_bytes())?;
        data.write_all(&u32::try_from(offset)?.to_le_bytes())?;
        offset += value.len() + 1;
    }
    data.write_all(b"2TXG")?;
    data.write_all(&u32::try_from(offset)?.to_le_bytes())?;
    for (_, value) in values {
        data.write_all(value.as_bytes())?;
        data.write_all(&[0])?;
    }
    data.flush()?;
    Ok(())
}

pub fn export(project: &Project, name: &str, destination: &Path) -> Result<usize> {
    ensure!(!destination.try_exists()?, "Choose a new catalog directory");
    use serde::ser::{SerializeSeq, Serializer};
    let stage = tempfile::tempdir_in(
        destination
            .parent()
            .context("Choose a destination folder")?,
    )?;
    let catalog = {
        let mut file = BufWriter::new(fs::File::create(stage.path().join("catalog.json"))?);
        let mut serializer = serde_json::Serializer::pretty(&mut file);
        let mut seq = serializer.serialize_seq(None)?;
        let catalog = Catalog::new(
            project,
            name,
            Some(&mut |row| {
                seq.serialize_element(&row)?;
                Ok(())
            }),
        )?;
        seq.end()?;
        file.flush()?;
        catalog
    };
    {
        let mut file = BufWriter::new(fs::File::create(stage.path().join("translations.json"))?);
        serde_json::to_writer_pretty(&mut file, &catalog.labels)?;
        file.flush()?;
    }
    let languages = catalog
        .labels
        .values()
        .flat_map(|r| r.names.keys())
        .collect::<BTreeSet<_>>();
    let mut labels: Vec<_> = catalog
        .labels
        .iter()
        .map(|(key, row)| (pack::hash(key), row))
        .collect();
    labels.sort_unstable_by_key(|&(hash, _)| hash);
    for lang in languages {
        let file = fs::File::create(stage.path().join(format!("labels-{lang}.gxt2")))?;
        gxt2(file, &labels, lang)?;
    }
    crate::project::publish_directory(stage.path(), destination)?;
    Ok(catalog.count)
}

pub fn translated(project: &Project, name: &str, file: &Path) -> Result<Project> {
    ensure!(
        file.metadata()?.len() <= 32 * 1024 * 1024,
        "Translation file exceeds 32 MiB"
    );
    let reader = std::io::BufReader::new(fs::File::open(file)?);
    let rows: Translations = serde_json::from_reader(reader)?;
    ensure!(!rows.is_empty(), "Empty translation file");
    let catalog = Catalog::new(project, name, None)?;
    let mut result = project.clone();
    for (key, row) in rows {
        let current = catalog
            .labels
            .get(&key)
            .with_context(|| format!("Unknown key {key}. Export the current catalog first."))?;
        ensure!(
            current.asset == row.asset,
            "Asset changed for {key}. Refresh the catalog."
        );
        validate(&row.names)?;
        let labels = match catalog.sources[&key] {
            Source::Garment(i) => &mut result.items[i].labels,
            Source::Tattoo(i) => &mut result.tattoos[i].spec.labels,
        };
        *labels = row.names;
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_shop_choices_keep_reserved_positions() -> Result<()> {
        let root = tempfile::tempdir()?;
        let model = root.path().join("top.ydd");
        fs::write(&model, b"model")?;
        let mut garment = pack::Item {
            slot: "jbib".into(),
            gender: "female".into(),
            model: model.to_string_lossy().into_owned(),
            textures: vec!["a.ytd".into(); 3],
            reserved_textures: [1].into(),
            ..Default::default()
        };
        garment.set_shop_price(2, 815)?;
        garment.set_store(2, "CLO_SHOP_LOW")?;
        let blank = pack::Item {
            reserved_drawable: true,
            ..garment.clone()
        };
        let project = Project {
            addon: true,
            items: vec![blank, garment],
            ..Default::default()
        };
        let mut rows = Vec::new();
        Catalog::new(
            &project,
            "sample",
            Some(&mut |row| {
                rows.push(row);
                Ok(())
            }),
        )?;
        assert_eq!(rows[0]["reserved"], true);
        assert_eq!(rows[0]["variations"], serde_json::json!([]));
        assert_eq!(rows[1]["drawable"], 1);
        assert_eq!(rows[1]["textureCount"], 3);
        assert_eq!(
            rows[1]["variations"],
            serde_json::json!([
                {"texture":0,"price":null,"store":null,"restrictions":[]},
                {"texture":2,"price":815,"store":"CLO_SHOP_LOW","restrictions":[]}
            ])
        );
        Ok(())
    }

    #[test]
    fn catalog_uses_build_tags_and_appends_overflow_to_the_original_garment() -> Result<()> {
        let root = tempfile::tempdir()?;
        let model = root.path().join("top.ydd");
        fs::write(&model, b"model")?;
        let garment = pack::Item {
            slot: "jbib".into(),
            gender: "female".into(),
            model: model.to_string_lossy().into_owned(),
            ..Default::default()
        };
        let skipped = pack::Item {
            model: "excluded.ydd".into(),
            tags: vec!["skip".into()],
            ..garment.clone()
        };
        let blank = pack::Item {
            tags: vec!["skip".into(), "blank".into()],
            textures: vec!["skipped.ytd".into(); 27],
            labels: [("en".into(), "Saved".into())].into(),
            ..garment.clone()
        };
        let mut split = pack::Item {
            textures: vec!["tex.ytd".into(); 28],
            reserved_textures: [27].into(),
            ..garment.clone()
        };
        split.set_shop_price(26, 420)?;
        let project = Project {
            addon: true,
            items: vec![skipped, blank, split, garment],
            remove_from_build_tags: vec!["skip".into()],
            keep_empty_slot_tags: vec!["blank".into()],
            ..Default::default()
        };
        let mut rows = Vec::new();
        let mut catalog = Catalog::new(
            &project,
            "sample",
            Some(&mut |row| {
                rows.push(row);
                Ok(())
            }),
        )?;
        assert_eq!(rows.len(), 4);
        for (drawable, (source, count)) in [(1, 1), (2, 26), (3, 1), (2, 2)].into_iter().enumerate()
        {
            assert_eq!(rows[drawable]["item"], source);
            assert_eq!(rows[drawable]["drawable"], drawable);
            assert_eq!(rows[drawable]["textureCount"], count);
        }
        assert_eq!(rows[0]["reserved"], true);
        assert_eq!(rows[0]["variations"], serde_json::json!([]));
        assert_eq!(
            rows[3]["variations"],
            serde_json::json!([
                {"texture":0,"price":420,"store":"CLO_SHOP_NONE","restrictions":[]}
            ])
        );
        assert_eq!(rows[3]["label"], rows[1]["label"]);
        let key = rows[3]["label"].as_str().unwrap();
        catalog
            .labels
            .get_mut(key)
            .unwrap()
            .names
            .insert("fr".into(), "Veste".into());
        let input = root.path().join("translations.json");
        fs::write(&input, serde_json::to_vec(&catalog.labels)?)?;
        let result = translated(&project, "sample", &input)?;
        assert_eq!(result.items[2].labels["fr"], "Veste");
        assert_eq!(result.items[1].labels["en"], "Saved");
        assert!(result.items[0].labels.is_empty());
        assert_eq!(result.items[2].textures.len(), 28);
        Ok(())
    }

    #[test]
    fn catalog_matches_export_and_localized_names_follow_reorders() -> Result<()> {
        let root = tempfile::tempdir()?;
        let model = root.path().join("top.ydd");
        fs::write(&model, b"model")?;
        let mut p = Project {
            addon: true,
            ..Default::default()
        };
        let garment = pack::Item {
            slot: "jbib".into(),
            gender: "female".into(),
            model: model.to_string_lossy().into_owned(),
            ..Default::default()
        };
        p.items = vec![garment.clone(); 129];
        let different = root.path().join("other.ydd");
        fs::write(&different, b"second")?;
        p.items[128].model = different.to_string_lossy().into_owned();
        p.items.push(pack::Item {
            slot: "p_head".into(),
            gender: "male".into(),
            ..garment
        });
        let target = root.path().join("catalog");
        assert_eq!(export(&p, "Summer", &target)?, 130);
        let rows: Vec<serde_json::Value> =
            serde_json::from_slice(&fs::read(target.join("catalog.json"))?)?;
        let folder = pack::export(root.path(), "Summer", true, &p.items)?;
        for row in &rows {
            let ped = row["ped"].as_str().unwrap();
            let collection = row["collection"].as_str().unwrap();
            let idx = row["drawable"].as_u64().unwrap();
            let filename = if row["kind"] == "prop" {
                format!("{ped}_p_{collection}^p_head_{idx:03}.ydd")
            } else {
                format!("{ped}_{collection}^jbib_{idx:03}_u.ydd")
            };
            assert!(folder.join("stream").join(&filename).exists(), "{filename}");
        }
        let last = rows.iter().find(|row| row["item"] == 128).unwrap();
        assert_eq!(last["collection"], "summer_02");
        assert_eq!(last["drawable"], 0);
        let key = last["label"].as_str().unwrap();
        let input = target.join("translations.json");
        let mut translations: Translations = serde_json::from_slice(&fs::read(&input)?)?;
        translations
            .get_mut(key)
            .unwrap()
            .names
            .insert("fr".into(), "Été".into());
        fs::write(&input, serde_json::to_vec(&translations)?)?;
        let mut result = translated(&p, "summer", &input)?;
        assert_eq!(result.items[128].labels["fr"], "Été");
        let second = root.path().join("fr");
        export(&result, "summer", &second)?;
        let bytes = fs::read(second.join("labels-fr.gxt2"))?;
        let word = |pos: usize| u32::from_le_bytes(bytes[pos..pos + 4].try_into().unwrap());
        assert_eq!(word(0), 1196971058);
        assert_eq!(word(4), 130);
        assert_eq!(word(8 + 130 * 8), 1196971058);
        assert_eq!(word(12 + 130 * 8) as usize, bytes.len());
        let hashes: Vec<_> = (0..130).map(|i| word(8 + 8 * i)).collect();
        assert!(hashes.windows(2).all(|pair| pair[0] < pair[1]));
        let offset = word(12 + 8 * hashes.binary_search(&pack::hash(key)).unwrap()) as usize;
        assert_eq!(&bytes[offset..offset + 6], "Été\0".as_bytes());
        result.items.swap(0, 128);
        assert!(translated(&result, "summer", &input).is_err());
        assert!(export(&result, "summer", &second).is_err());
        Ok(())
    }

    #[test]
    fn tattoo_keys_and_labels_are_safe() -> Result<()> {
        assert_eq!(tattoo_key("wave"), "WAVE");
        assert_ne!(
            tattoo_key("matching_prefix_black"),
            tattoo_key("matching_prefix_brown")
        );
        assert!(tattoo_key("matching_prefix_black").len() <= 15);
        for (code, name) in [
            ("../fr", "X"),
            ("en", "a\0b"),
            ("en", " "),
            ("en/uk", "label"),
        ] {
            assert!(validate(&Labels::from([(code.into(), name.into())])).is_err());
        }
        Ok(())
    }
}
