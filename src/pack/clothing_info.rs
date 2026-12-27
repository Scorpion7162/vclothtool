use super::{SLOTS, Slots, shop};
use anyhow::{Context, Result};
use serde_json::json;
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};

// First custom drawable IDs measured in Durty 3.2.0.5, v5 preset 75.
// Each entry is (slot index, name token, male base, female base).
const TYPES: &[(usize, &str, usize, usize)] = &[
    (7, "ACCESSORIES", 178, 148),
    (9, "ARMOR", 62, 62),
    (5, "BAG", 111, 111),
    (3, "BODY", 214, 248),
    (10, "DECAL", 193, 209),
    (2, "HAIR", 82, 86),
    (0, "HEAD", 46, 46),
    (4, "LEGS", 193, 207),
    (1, "MASK", 237, 238),
    (6, "SHOES", 145, 154),
    (11, "TOP", 524, 565),
    (8, "UNDERSHIRT", 207, 253),
    (14, "PROPEARS", 42, 23),
    (13, "PROPEYES", 56, 58),
    (12, "PROPHEAD", 214, 213),
    (18, "PROPLWRIST", 47, 36),
    (19, "PROPRWRIST", 14, 20),
];

pub(super) struct Dump {
    file: BufWriter<File>,
    first: bool,
}
impl Dump {
    pub fn new(root: &Path) -> Result<Self> {
        let mut file = BufWriter::new(File::create(root.join("clothes_dump.json"))?);
        file.write_all(b"[")?;
        Ok(Self { file, first: true })
    }
    pub fn page(
        &mut self,
        ped: &str,
        dlc: &str,
        letter: &str,
        slots: &Slots<'_>,
        offsets: &mut [usize; 25],
    ) -> Result<()> {
        for (slot, group) in slots {
            if group.iter().all(|item| {
                item.omitted_metadata
                    .contains(&crate::project::MetadataRule::ClothesDump)
            }) {
                continue;
            }
            anyhow::ensure!(
                TYPES.iter().any(|&(id, ..)| SLOTS[id] == *slot),
                "No Durty global ID for {slot}. Turn off clothing info export."
            );
        }
        if !self.first {
            self.file.write_all(b",")?;
        }
        self.first = false;
        write!(
            self.file,
            "{{\"DlcCollectionName\":{},\"PedName\":{},",
            json!(dlc),
            json!(ped)
        )?;
        for prop in [false, true] {
            self.file.write_all(if prop {
                b",\"Props\":["
            } else {
                b"\"ComponentVariations\":["
            })?;
            let mut first = true;
            for &(id, token, male, female) in TYPES {
                if (id >= 12) != prop {
                    continue;
                }
                let slot = SLOTS[id];
                let Some(group) = slots.get(slot) else {
                    continue;
                };
                let start = offsets[id] + if letter == "f" { female } else { male };
                for (index, item) in group.iter().enumerate() {
                    crate::progress::checkpoint()?;
                    if item
                        .omitted_metadata
                        .contains(&crate::project::MetadataRule::ClothesDump)
                    {
                        continue;
                    }
                    let stem = |path: &str| {
                        Path::new(path)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or_default()
                            .to_owned()
                    };
                    let name = item
                        .labels
                        .get("en")
                        .cloned()
                        .unwrap_or_else(|| stem(&item.model));
                    for t in 0..item.textures.len().max(1) {
                        let texture = item
                            .texture_label(t)
                            .map(str::to_owned)
                            .or_else(|| item.textures.get(t).map(|p| stem(p)))
                            .unwrap_or_default();
                        let mut row = json!({
                            "DrawableName":name,"TextureName":texture,
                            "NameHash":format!("CLO_DCT_{token}_{index}_{t}_{}",letter.to_ascii_uppercase()),
                            "ComponentId":if prop{id-12}else{id},"DrawableId":start+index,
                            "TextureId":t,"RelativeCollectionDrawableId":index
                        });
                        row[if prop {
                            "isDummyPlaceholder"
                        } else {
                            "IsDummyPlaceholder"
                        }] = json!(item.reserved_drawable || item.reserved_textures.contains(&t));
                        if prop {
                            row["AnchorPoint"] = json!(format!(
                                "ANCHOR_{}",
                                shop::prop_anchor(slot.strip_prefix("p_").context("Invalid prop")?)
                            ));
                        } else {
                            row["ComponentType"] =
                                json!(format!("PV_COMP_{}", slot.to_ascii_uppercase()));
                        }
                        if !first {
                            self.file.write_all(b",")?;
                        }
                        first = false;
                        serde_json::to_writer(&mut self.file, &row)?;
                    }
                }
                offsets[id] += group.len();
            }
            self.file.write_all(b"]")?;
        }
        self.file.write_all(b"}")?;
        Ok(())
    }
    pub fn finish(mut self) -> Result<()> {
        self.file.write_all(b"]")?;
        self.file.flush()?;
        Ok(())
    }
}

/// Recover only metadata whose exported preset-75 identity matches imported assets.
pub(crate) fn recover(
    project: &mut crate::project::Project,
    root: &Path,
    warnings: &mut Vec<String>,
) {
    let path = root.join("clothes_dump.json");
    let Ok(Some(meta)) = crate::project::store::unlinked(&path) else {
        return;
    };
    let parsed = (|| -> Result<Vec<(usize, usize, String, String)>> {
        anyhow::ensure!(
            meta.is_file() && !meta.file_type().is_symlink() && meta.len() <= 16 * 1024 * 1024,
            "unsafe or oversized dump"
        );
        use std::io::Read;
        let mut bytes = Vec::new();
        File::open(&path)?
            .take(16 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)?;
        anyhow::ensure!(bytes.len() <= 16 * 1024 * 1024, "oversized dump");
        let value: serde_json::Value = serde_json::from_slice(&bytes)?;
        let pages = value.as_array().context("expected dump pages")?;
        anyhow::ensure!(
            !pages.is_empty() && pages.len() <= 4096,
            "invalid page count"
        );
        let mut offsets = [[0usize; 25]; 2];
        let mut seen = std::collections::BTreeSet::new();
        let mut labels = Vec::new();
        let mut lookup = std::collections::HashMap::new();
        for (index, item) in project.items.iter().enumerate() {
            let collection = if !item.collection.is_empty() {
                &item.collection
            } else if item.gender == "female" && !project.female_collection_name.is_empty() {
                &project.female_collection_name
            } else {
                &project.collection_name
            };
            anyhow::ensure!(
                lookup
                    .insert(
                        (
                            item.gender.as_str(),
                            collection.as_str(),
                            item.slot.as_str(),
                            item.index
                        ),
                        index
                    )
                    .is_none(),
                "ambiguous drawable"
            );
        }
        for page in pages {
            let ped = page["PedName"].as_str().context("missing ped")?;
            let sex = match ped {
                "mp_m_freemode_01" => 0,
                "mp_f_freemode_01" => 1,
                _ => anyhow::bail!("unsupported ped"),
            };
            let collection = page["DlcCollectionName"]
                .as_str()
                .context("missing collection")?;
            anyhow::ensure!(!collection.is_empty(), "missing collection");
            let mut counts = [0usize; 25];
            for (key, prop) in [("ComponentVariations", false), ("Props", true)] {
                for row in page[key].as_array().context("missing variations")? {
                    let component = row["ComponentId"].as_u64().context("invalid slot")? as usize;
                    anyhow::ensure!(component < 13, "invalid component");
                    let slot = component + if prop { 12 } else { 0 };
                    let &(_, _, male, female) = TYPES
                        .iter()
                        .find(|&&(id, ..)| id == slot && (id >= 12) == prop)
                        .context("unsupported slot")?;
                    let relative = row["RelativeCollectionDrawableId"]
                        .as_u64()
                        .context("invalid relative ID")?;
                    let texture = row["TextureId"].as_u64().context("invalid texture")?;
                    anyhow::ensure!(relative < 128 && texture < 26, "out of range ID");
                    let relative = relative as usize;
                    anyhow::ensure!(
                        row["DrawableId"].as_u64()
                            == Some(
                                (if sex == 0 { male } else { female }
                                    + offsets[sex][slot]
                                    + relative) as u64
                            ),
                        "global ID mismatch"
                    );
                    let gender = if sex == 0 { "male" } else { "female" };
                    let &i = lookup
                        .get(&(gender, collection, SLOTS[slot], relative as u32))
                        .context("unmatched drawable")?;
                    let item = &project.items[i];
                    anyhow::ensure!(
                        (texture as usize) < item.textures.len().max(1)
                            && seen.insert((i, texture)),
                        "unmatched or duplicate texture"
                    );
                    let label = row["DrawableName"].as_str().context("missing label")?;
                    anyhow::ensure!(
                        label.len() <= crate::catalog::MAX_LABEL_BYTES
                            && !label.chars().any(char::is_control),
                        "invalid label"
                    );
                    let name = row["TextureName"]
                        .as_str()
                        .context("missing texture name")?;
                    anyhow::ensure!(
                        name.len() <= 512 && !name.chars().any(char::is_control),
                        "invalid texture name"
                    );
                    labels.push((i, texture as usize, label.to_owned(), name.to_owned()));
                    counts[slot] = counts[slot].max(relative + 1);
                }
            }
            for slot in 0..25 {
                offsets[sex][slot] += counts[slot];
            }
        }
        anyhow::ensure!(
            !seen.is_empty()
                && seen.len()
                    == project
                        .items
                        .iter()
                        .map(|item| item.textures.len().max(1))
                        .sum::<usize>(),
            "incomplete dump"
        );
        Ok(labels)
    })();
    match parsed {
        Ok(labels) => {
            for (i, t, label, name) in labels {
                let item = &mut project.items[i];
                if !label.trim().is_empty() {
                    item.labels.entry("en".into()).or_insert(label);
                }
                if t < item.textures.len() {
                    item.texture_labels.entry(t).or_insert(name);
                }
            }
            project.clothes_dump = true;
        }
        Err(error) => warnings.push(format!("Ignored clothes_dump.json: {error}")),
    }
}

#[cfg(test)]
mod recovery_tests {
    #[test]
    fn dump_round_trips_long_drawable_labels_and_keeps_texture_limit() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let mut project = crate::project::Project {
            collection_name: "sample".into(),
            ..Default::default()
        };
        let names = [format!("{}x", "é".repeat(256)), "é".repeat(512)];
        for (index, name) in names.iter().enumerate() {
            let item = crate::pack::Item {
                gender: "male".into(),
                slot: "jbib".into(),
                index: index as u32,
                labels: [("en".into(), name.clone())].into(),
                textures: vec!["blue.ytd".into()],
                ..Default::default()
            };
            crate::catalog::validate(&item.labels)?;
            project.items.push(item);
        }
        let mut dump = super::Dump::new(root.path())?;
        dump.page(
            "mp_m_freemode_01",
            "sample",
            "m",
            &[("jbib", project.items.iter().collect())].into(),
            &mut [0; 25],
        )?;
        dump.finish()?;
        for item in &mut project.items {
            item.labels.clear();
        }
        let mut warnings = Vec::new();
        let mut recovered = project.clone();
        super::recover(&mut recovered, root.path(), &mut warnings);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(recovered.clothes_dump);
        for (item, name) in recovered.items.iter().zip(names) {
            assert_eq!(item.labels["en"], name);
            assert_eq!(item.texture_label(0), Some("blue"));
        }

        let file = root.path().join("clothes_dump.json");
        let original: serde_json::Value = serde_json::from_slice(&std::fs::read(&file)?)?;
        for (field, len) in [("DrawableName", 1025), ("TextureName", 513)] {
            let mut invalid = original.clone();
            invalid[0]["ComponentVariations"][1][field] = "x".repeat(len).into();
            std::fs::write(&file, serde_json::to_vec(&invalid)?)?;
            warnings.clear();
            super::recover(&mut project, root.path(), &mut warnings);
            assert_eq!(warnings.len(), 1);
            assert!(!project.clothes_dump);
            assert!(project.items[0].labels.is_empty());
        }
        Ok(())
    }

    #[test]
    fn rejects_unmatched_dump() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("clothes_dump.json"), "[]").unwrap();
        let mut project = crate::project::Project::default();
        let mut warnings = Vec::new();
        super::recover(&mut project, root.path(), &mut warnings);
        assert!(!project.clothes_dump);
        assert_eq!(warnings.len(), 1);
    }
}
