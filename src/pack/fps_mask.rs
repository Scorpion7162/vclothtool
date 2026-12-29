use super::Item;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FirstPersonMask {
    pub model: String,
    pub offset: [f32; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<FirstPersonMaskAssets>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FirstPersonMaskAssets {
    pub drawable: String,
    pub archetypes: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture: Option<String>,
}

impl FirstPersonMaskAssets {
    pub fn paths_mut(&mut self) -> impl Iterator<Item = &mut String> {
        std::iter::once(&mut self.drawable)
            .chain(std::iter::once(&mut self.archetypes))
            .chain(self.texture.as_mut())
    }
}

pub const STOCK_MASKS: &[(&str, &str)] = &[
    ("Motorbike", "prop_mask_motobike"),
    ("Motorbike A", "prop_mask_motobike_a"),
    ("Motorbike B", "prop_mask_motobike_b"),
    ("Motocross", "prop_mask_motox"),
    ("Flight", "prop_mask_flight"),
    ("Scuba 1", "prop_mask_scuba01"),
    ("Scuba 2", "prop_mask_scuba02"),
    ("Scuba 3", "prop_mask_scuba03"),
    ("Scuba 4", "prop_mask_scuba04"),
    ("Special ops", "prop_mask_specops"),
    ("Ballistic", "prop_mask_ballistic"),
    ("Bugstar", "prop_mask_bugstar"),
    ("Firefighter", "prop_mask_fireman"),
];
pub(crate) fn valid_model_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaskEdit {
    Model,
    Offset,
    Both,
    Clear,
}
impl MaskEdit {
    pub fn changes(
        self,
        items: &[Item],
        selected: &std::collections::BTreeSet<usize>,
        source: Option<usize>,
    ) -> Result<Vec<(usize, Option<FirstPersonMask>)>> {
        ensure!(!selected.is_empty(), "Mark garments first.");
        let template = if self == Self::Clear {
            ensure!(source.is_none(), "Clear does not use a source");
            None
        } else {
            Some(
                source
                    .and_then(|i| items.get(i))
                    .and_then(|i| i.first_person_mask.as_ref())
                    .context("Choose a garment with a first-person mask model")?,
            )
        };
        let mut changes = Vec::new();
        for &idx in selected {
            crate::progress::checkpoint()?;
            let item = items.get(idx).context("Unknown garment")?;
            ensure!(
                item.supports_first_person_mask() && !item.reserved_drawable,
                "Garment {} needs to be a mask, undershirt, hat or glasses",
                idx + 1
            );
            let mut next = template.cloned();
            if let Some(mask) = &mut next {
                match self {
                    Self::Model => {
                        if let Some(existing) = &item.first_person_mask {
                            mask.offset = existing.offset
                        }
                    }
                    Self::Offset => {
                        let existing = item.first_person_mask.as_ref().with_context(|| {
                            format!("Choose a mask model for garment {} first", idx + 1)
                        })?;
                        *mask = FirstPersonMask {
                            offset: mask.offset,
                            ..existing.clone()
                        };
                    }
                    _ => {}
                }
                mask.validate(item)?;
            }
            if next != item.first_person_mask {
                changes.push((idx, next));
            }
        }
        Ok(changes)
    }
}

impl Item {
    pub fn supports_first_person_mask(&self) -> bool {
        matches!(self.slot.as_str(), "p_head" | "p_eyes" | "berd" | "accs")
    }

    pub fn set_first_person_mask(&mut self, value: Option<FirstPersonMask>) -> Result<()> {
        if let Some(mask) = &value {
            mask.validate(self)?;
        }
        self.first_person_mask = value;
        Ok(())
    }
}

impl FirstPersonMask {
    pub(crate) fn check_assets(&self, mut record: impl FnMut(u64)) -> Result<()> {
        let Some(custom) = &self.custom else {
            return Ok(());
        };
        for (file, ext) in [(&custom.drawable, "ydr"), (&custom.archetypes, "ytyp")]
            .into_iter()
            .chain(custom.texture.iter().map(|v| (v, "ytd")))
        {
            let path = Path::new(file);
            ensure!(
                path.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case(ext)),
                "Expected a {ext} mask asset: {file}"
            );
            let mut input =
                fs::File::open(path).with_context(|| format!("Opening mask asset {file}"))?;
            record(input.metadata()?.len());
            let mut header = [0u8; 16];
            input
                .read_exact(&mut header)
                .with_context(|| format!("Reading mask asset {file}"))?;
            ensure!(
                &header[..4] == b"RSC7",
                "Expected an RSC7 {ext} resource: {file}"
            );
        }
        crate::dlc::validate_fps_mask_archetype(
            Path::new(&custom.archetypes),
            &self.model,
            custom.texture.as_deref().map(Path::new),
        )
    }

    pub(crate) fn validate(&self, item: &Item) -> Result<()> {
        ensure!(
            item.supports_first_person_mask(),
            "First-person mask models require a mask, undershirt, hat or glasses"
        );
        ensure!(
            valid_model_name(&self.model),
            "Use a mask model name containing letters, numbers or underscores"
        );
        ensure!(
            self.offset.iter().all(|axis| axis.is_finite()),
            "First-person mask offsets must be finite"
        );
        if let Some(assets) = &self.custom {
            let drawable = Path::new(&assets.drawable);
            ensure!(
                drawable
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .is_some_and(|stem| stem.eq_ignore_ascii_case(&self.model)),
                "Mask model name must match the authored YDR filename"
            );
            if let Some(texture) = &assets.texture {
                ensure!(
                    Path::new(texture)
                        .file_stem()
                        .and_then(|stem| stem.to_str())
                        .is_some_and(valid_model_name),
                    "Use a mask texture filename containing letters, numbers or underscores"
                );
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct WrittenAssets {
    sources: BTreeMap<String, PathBuf>,
    dictionaries: BTreeMap<PathBuf, String>,
}

pub(super) fn stream_assets(
    stream: &Path,
    mask: &FirstPersonMask,
    written: &mut WrittenAssets,
    manifest: &mut String,
    mut copy: impl FnMut(&str, PathBuf, &'static str) -> Result<()>,
) -> Result<()> {
    let Some(assets) = &mask.custom else {
        return Ok(());
    };
    let model = mask.model.to_ascii_lowercase();
    let texture = assets
        .texture
        .as_ref()
        .map(|texture| {
            let basename = Path::new(texture)
                .file_stem()
                .and_then(|stem| stem.to_str())
                .context("Invalid mask texture filename")?;
            Ok::<_, anyhow::Error>((
                texture,
                format!("{}.ytd", basename.to_ascii_lowercase()),
                "ytd",
            ))
        })
        .transpose()?;
    // A shared dictionary may declare several first-person drawables.
    // Register its canonical source once, then validate each referenced model.
    let dictionary = Path::new(&assets.archetypes).canonicalize()?;
    let registered = written
        .dictionaries
        .get(&dictionary)
        .cloned()
        .unwrap_or_else(|| format!("{model}.ytyp"));
    let inputs = [
        (&assets.drawable, format!("{model}.ydr"), "ydr"),
        (&assets.archetypes, registered.clone(), "ytyp"),
    ];
    for (source, name, ext) in inputs.into_iter().chain(texture) {
        let path = if ext == "ytyp" {
            dictionary.clone()
        } else {
            Path::new(source)
                .canonicalize()
                .with_context(|| format!("Opening mask asset {source}"))?
        };
        if let Some(previous) = written.sources.get(&name) {
            ensure!(*previous == path, "Conflicting custom mask asset {name}");
            continue;
        }
        let mut header = [0; 16];
        fs::File::open(&path)?
            .read_exact(&mut header)
            .with_context(|| format!("Reading mask asset {source}"))?;
        ensure!(
            &header[..4] == b"RSC7",
            "Expected an RSC7 {ext} resource: {source}"
        );
        copy(source, stream.join(&name), ext)?;
        if ext == "ytyp" {
            written.dictionaries.insert(path.clone(), name.clone());
            manifest.push_str(&format!(
                "file 'stream/{name}'\ndata_file 'DLC_ITYP_REQUEST' 'stream/{name}'\n"
            ));
        }
        written.sources.insert(name, path);
    }
    crate::dlc::validate_fps_mask_archetype(
        &stream.join(registered),
        &model,
        assets.texture.as_deref().map(Path::new),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_fixture(path: &std::path::Path) -> Result<()> {
        crate::texture::write_resource(
            path,
            b"RSC7\x02\x00\x00\x00\x00\x00\x02\x00\x00\x00\x00\x20",
            &[0; 8192],
        )
    }

    #[test]
    fn exports_mask_model_and_offsets_with_existing_tint() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let fixture = tmp.path().join("originals");
        fs::create_dir(&fixture)?;
        let asset = |name: &str| -> Result<String> {
            let path = fixture.join(name);
            write_fixture(&path)?;
            Ok(path.to_string_lossy().into_owned())
        };
        let mut glasses = Item {
            gender: "female".into(),
            slot: "p_eyes".into(),
            model: asset("glasses.ydd")?,
            textures: vec![asset("glasses.ytd")?],
            ..Item::default()
        };
        glasses.set_first_person_timecycle(0, Some(("glasses_black", 0.5)))?;
        let ytyp = fixture.join("authored.ytyp");
        fs::write(
            &ytyp,
            crate::dlc::fps_mask_archetype_fixture("addon_visor", Some("visor_tex"))?,
        )?;
        glasses.set_first_person_mask(Some(FirstPersonMask {
            model: "addon_visor".into(),
            offset: [0.0, -0.023, -0.045],
            custom: Some(FirstPersonMaskAssets {
                drawable: asset("addon_visor.ydr")?,
                archetypes: ytyp.to_string_lossy().into_owned(),
                texture: Some(asset("visor_tex.ytd")?),
            }),
        }))?;
        let mut hat = Item {
            gender: "female".into(),
            slot: "p_head".into(),
            model: asset("hat.ydd")?,
            ..Item::default()
        };
        hat.set_first_person_mask(Some(FirstPersonMask {
            model: "prop_mask_motobike_b".into(),
            offset: [0.0, 0.0, 0.0],
            custom: None,
        }))?;
        let output = crate::pack::export(tmp.path(), "masks", true, &[glasses, hat])?;
        let manifest = fs::read_to_string(output.join("fxmanifest.lua"))?;
        assert!(manifest.contains("data_file 'DLC_ITYP_REQUEST' 'stream/addon_visor.ytyp'"));
        assert!(
            manifest.contains("data_file 'PED_FIRST_PERSON_ASSET_DATA' 'first_person_masks.meta'")
        );
        let meta = output.join("first_person_masks.meta");
        let original = fs::read_to_string(&meta)?;
        let xml = roxmltree::Document::parse(&original)?;
        let models: Vec<_> = xml
            .descendants()
            .filter(|n| n.has_tag_name("fpsPropModel"))
            .collect();
        assert_eq!(models.len(), 2);
        let visor = *models
            .iter()
            .find(|node| node.text() == Some("addon_visor"))
            .unwrap();
        let item = visor.parent().unwrap();
        assert!(item.children().any(|node| node.has_tag_name("eAnchorPoint") && node.text() == Some("ANCHOR_EYES")));
        assert!(
            item.descendants()
                .any(|node| node.has_tag_name("timeCycleMod")
                    && node.text() == Some("glasses_black"))
        );
        let offset = item
            .children()
            .find(|node| node.has_tag_name("fpsPropModelOffset"))
            .unwrap();
        assert_eq!(offset.attribute("y"), Some("-0.023"));
        assert_eq!(offset.attribute("z"), Some("-0.045"));
        assert!(output.join("stream/addon_visor.ydr").is_file());
        assert!(output.join("stream/addon_visor.ytyp").is_file());
        assert!(output.join("stream/visor_tex.ytd").is_file());
        let report = crate::verify::verify_pack(&output)?;
        assert!(report.errors.is_empty(), "{report:?}");
        fs::write(&meta, original.replace("y=\"-0.023\"", "y=\"NaN\""))?;
        assert!(
            crate::verify::verify_pack(&output)?
                .errors
                .iter()
                .any(|error| error.contains("Non-finite first-person mask"))
        );
        fs::write(&meta, original)?;
        fs::remove_file(output.join("stream/addon_visor.ydr"))?;
        assert!(
            crate::verify::verify_pack(&output)?
                .errors
                .iter()
                .any(|error| error.contains("Missing streamed first-person mask"))
        );
        Ok(())
    }

    #[test]
    fn mask_batch_preserves_independent_fields() -> Result<()> {
        let make = |slot: &str, model: &str, x: f32| Item {
            slot: slot.into(),
            first_person_mask: Some(FirstPersonMask {
                model: model.into(),
                offset: [x, 0., 0.],
                custom: None,
            }),
            ..Default::default()
        };
        let mut items = [
            make("berd", "visor", 0.1),
            make("p_head", "helmet", 0.2),
            Item {
                slot: "feet".into(),
                ..Default::default()
            },
        ];
        let ids = [0, 1].into();
        for (edit, name, x) in [
            (MaskEdit::Model, "visor", 0.2),
            (MaskEdit::Offset, "helmet", 0.1),
            (MaskEdit::Both, "visor", 0.1),
        ] {
            let changed = edit.changes(&items, &ids, Some(0))?;
            assert_eq!(changed.len(), 1);
            let m = changed[0].1.as_ref().unwrap();
            assert_eq!((m.model.as_str(), m.offset[0]), (name, x));
            assert!(edit.changes(&items, &[1, 2].into(), Some(0)).is_err());
        }
        assert_eq!(MaskEdit::Clear.changes(&items, &ids, None)?.len(), 2);
        items[1].first_person_mask = None;
        assert!(MaskEdit::Offset.changes(&items, &ids, Some(0)).is_err());
        Ok(())
    }
    #[test]
    fn component_masks_roundtrip() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("sample.ydd");
        write_fixture(&path)?;
        let mut items = Vec::new();
        for slot in ["berd", "accs", "p_head", "p_eyes"] {
            let mut item = Item {
                gender: "male".into(),
                slot: slot.into(),
                model: path.to_string_lossy().into_owned(),
                suffix: if slot.starts_with("p_") {
                    String::new()
                } else {
                    "u".into()
                },
                ..Default::default()
            };
            item.set_first_person_mask(Some(FirstPersonMask {
                model: format!("visor_{slot}"),
                offset: [0., -0.02, 0.04],
                custom: None,
            }))?;
            assert!(item.change_slot("feet").is_err());
            items.push(item);
        }
        let out = crate::pack::export(tmp.path(), "mixed", true, &items)?;
        let meta = fs::read_to_string(out.join("first_person_mixed.meta"))?;
        assert_eq!(
            meta.matches("<eAnchorPoint>NUM_ANCHORS</eAnchorPoint>")
                .count(),
            2
        );
        for comp in ["PV_COMP_ACCS", "PV_COMP_BERD"] {
            assert!(meta.contains(comp));
        }
        let report = crate::verify::verify_pack(&out)?;
        assert!(report.errors.is_empty(), "{report:?}");
        let loaded = crate::pack::scan(&out, "male")?;
        for item in &items {
            let other = loaded
                .iter()
                .find(|i| i.slot == item.slot)
                .context("Missing garment")?;
            assert_eq!(
                other.first_person_mask, item.first_person_mask,
                "{}",
                item.slot
            );
        }
        Ok(())
    }
    #[test]
    fn rejects_invalid_mask_inputs_without_changing_the_assignment() -> Result<()> {
        let mut item = Item {
            slot: "p_head".into(),
            ..Item::default()
        };
        let mut mask = FirstPersonMask {
            model: "prop_mask_specops".into(),
            offset: [0.0; 3],
            custom: None,
        };
        item.set_first_person_mask(Some(mask.clone()))?;
        mask.offset[1] = f32::NAN;
        assert!(item.set_first_person_mask(Some(mask)).is_err());
        assert_eq!(item.first_person_mask.as_ref().unwrap().offset, [0.0; 3]);
        Ok(())
    }
}
