use crate::pack::{FirstPersonMask, FirstPersonMaskAssets, Item, fps_mask::valid_model_name, hash};
use anyhow::{Context, Result, ensure};
use roxmltree::{Document, Node};
use std::{collections::BTreeMap, path::Path};

#[derive(Default)]
pub(crate) struct Assets {
    models: BTreeMap<String, Vec<String>>,
    definitions: Vec<String>,
    declared: std::sync::OnceLock<BTreeMap<u32, Vec<usize>>>,
    textures: BTreeMap<u32, Vec<String>>,
}

impl Assets {
    fn read(root: &Path) -> Result<Self> {
        let mut assets = Self::default();
        let root = root.canonicalize()?;
        let stream = root.join("stream");
        if !stream.try_exists()? {
            return Ok(assets);
        }
        ensure!(
            stream.canonicalize()?.starts_with(&root),
            "Stream folder outside resource"
        );
        for entry in walkdir::WalkDir::new(stream)
            .follow_root_links(false)
            .into_iter()
            .filter_entry(crate::project::source_entry)
        {
            let entry = entry?;
            ensure!(
                !entry.path_is_symlink(),
                "Linked stream asset {}",
                entry.path().display()
            );
            if !entry.file_type().is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if !name.ends_with(".ydr") && !name.ends_with(".ytyp") && !name.ends_with(".ytd") {
                continue;
            }
            let path = entry.path().canonicalize()?;
            ensure!(path.starts_with(&root), "Mask asset outside resource");
            assets.insert(name, path.to_str().context("Invalid mask asset path")?);
        }
        Ok(assets)
    }
    pub(crate) fn insert(&mut self, name: String, path: &str) {
        let Some((stem, ext)) = name.rsplit_once('.') else {
            return;
        };
        if ext == "ytyp" {
            self.declared.take();
            self.definitions.push(path.to_owned());
        }
        if !valid_model_name(stem) {
            return;
        }
        let list = match ext {
            "ydr" | "ytyp" => self.models.entry(name).or_default(),
            "ytd" => self.textures.entry(hash(stem)).or_default(),
            _ => return,
        };
        list.push(path.to_owned());
    }
    pub(crate) fn custom(&self, model: &str) -> Result<Option<FirstPersonMaskAssets>> {
        let key = model.to_ascii_lowercase();
        let drawable = self.models.get(&format!("{key}.ydr"));
        let archetypes = self.models.get(&format!("{key}.ytyp"));
        if drawable.is_none() && archetypes.is_none() {
            return Ok(None);
        }
        let unique = |files: Option<&Vec<String>>| -> Result<String> {
            match files.map(Vec::as_slice) {
                Some([only]) => Ok(only.clone()),
                _ => anyhow::bail!("Missing or ambiguous streamed mask asset for {model}"),
            }
        };
        let drawable = unique(drawable)?;
        let archetypes = if archetypes.is_some() {
            unique(archetypes)?
        } else {
            if self.declared.get().is_none() {
                let mut index = BTreeMap::<u32, Vec<usize>>::new();
                for (i, path) in self.definitions.iter().enumerate() {
                    crate::progress::checkpoint()?;
                    // A resource can contain unrelated or non-Legacy dictionaries.
                    if let Ok(names) = crate::dlc::archetype_names(Path::new(path)) {
                        for id in names {
                            index.entry(id).or_default().push(i);
                        }
                    }
                }
                let _ = self.declared.set(index);
            }
            match self
                .declared
                .get()
                .and_then(|index| index.get(&hash(&key)))
                .map(Vec::as_slice)
            {
                Some([only]) => self.definitions[*only].clone(),
                _ => anyhow::bail!("Missing or ambiguous YTYP declaration for {model}"),
            }
        };
        let dictionary = crate::dlc::fps_mask_dictionary(Path::new(&archetypes), &key)?;
        let texture = if dictionary == 0 {
            None
        } else {
            Some(
                unique(self.textures.get(&dictionary))
                    .with_context(|| format!("Texture dictionary {dictionary:#010x}"))?,
            )
        };
        Ok(Some(FirstPersonMaskAssets {
            drawable,
            archetypes,
            texture,
        }))
    }
}

fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Result<Node<'a, 'i>> {
    node.children()
        .find(|n| n.has_tag_name(name))
        .with_context(|| format!("Missing {name}"))
}
fn text<'a>(node: Node<'a, '_>, name: &str) -> Result<&'a str> {
    Ok(child(node, name)?.text().unwrap_or_default().trim())
}

#[cfg(test)]
pub(super) fn apply(
    doc: &Document<'_>,
    items: &mut [Item],
    root: &Path,
    warnings: &mut Vec<String>,
) -> Result<usize> {
    let lookup = super::Drawables::new(items);
    indexed(doc, items, &lookup, root, &Default::default(), warnings)
}
pub(super) fn indexed(
    doc: &Document<'_>,
    items: &mut [Item],
    lookup: &super::Drawables,
    root: &Path,
    assets: &std::cell::OnceCell<Result<Assets>>,
    warnings: &mut Vec<String>,
) -> Result<usize> {
    let mut staged = BTreeMap::new();
    for node in doc.descendants().filter(|n| n.has_tag_name("fpsPropModel")) {
        let model = node.text().unwrap_or_default().trim();
        if model.is_empty() {
            continue;
        }
        let mut restore = || -> Result<()> {
            ensure!(valid_model_name(model), "Invalid mask model");
            let object = node.parent().context("Missing mask object")?;
            let ped = object
                .parent()
                .and_then(|n| n.parent())
                .context("Missing mask ped")?;
            let slot = match text(object, "eAnchorPoint")? {
                "ANCHOR_HEAD" => "p_head",
                "ANCHOR_EYES" => "p_eyes",
                "NUM_ANCHORS" => match text(object, "eCompType")? {
                    "PV_COMP_BERD" => "berd",
                    "PV_COMP_ACCS" => "accs",
                    _ => anyhow::bail!("Unsupported mask component"),
                },
                _ => anyhow::bail!("Unsupported mask anchor"),
            };
            let index = child(object, "localIndex")?
                .attribute("value")
                .context("Missing local index")?
                .parse()?;
            let target =
                lookup.lookup(text(ped, "name")?, text(object, "dlcHash")?, slot, index)?;
            let pos = child(object, "fpsPropModelOffset")?;
            let axis = |key: &str| -> Result<f32> {
                Ok(pos.attribute(key).context("Missing mask offset")?.parse()?)
            };
            let offset = [axis("x")?, axis("y")?, axis("z")?];
            // A failed stream scan also applies to every mask in this resource.
            let custom = assets
                .get_or_init(|| Assets::read(root))
                .as_ref()
                .map_err(|error| anyhow::anyhow!("{error:#}"))?
                .custom(model)?;
            ensure!(
                items[target].first_person_mask.is_none() && !staged.contains_key(&target),
                "Duplicate mask assignment"
            );
            let mask = FirstPersonMask {
                model: model.to_owned(),
                offset,
                custom,
            };
            mask.validate(&items[target])?;
            staged.insert(target, mask);
            Ok(())
        };
        if let Err(err) = restore() {
            warnings.push(format!("Skipped first-person mask {model}: {err:#}"));
        }
    }
    let count = staged.len();
    for (target, mask) in staged {
        items[target].first_person_mask = Some(mask);
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn duplicate_assignment_keeps_first_valid_mask() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut items = [Item {
            gender: "male".into(),
            slot: "p_head".into(),
            model: "mp_m_freemode_01_p_demo^p_head_000.ydd".into(),
            ..Default::default()
        }];
        let mut xml = String::from("<Item><name>mp_m_freemode_01</name><objects>");
        for model in ["mask_one", "mask_two"] {
            items[0].set_first_person_mask(Some(FirstPersonMask {
                model: model.into(),
                offset: [0.; 3],
                custom: None,
            }))?;
            crate::pack::timecycle::write_object(&mut xml, &items[0], "demo", 0)?;
        }
        items[0].first_person_mask = None;
        xml.push_str("</objects></Item>");
        let mut warnings = Vec::new();
        assert_eq!(
            apply(
                &Document::parse(&xml)?,
                &mut items,
                tmp.path(),
                &mut warnings
            )?,
            1
        );
        assert_eq!(
            items[0].first_person_mask.as_ref().unwrap().model,
            "mask_one"
        );
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("Duplicate mask assignment"));
        Ok(())
    }
    #[test]
    fn restores_stock_and_streamed_masks() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let stream = tmp.path().join("stream");
        fs::create_dir(&stream)?;
        fs::write(stream.join("visor.ydr"), b"RSC7")?;
        fs::write(stream.join("shared.ytd"), b"RSC7")?;
        fs::write(
            stream.join("visor.ytyp"),
            crate::dlc::fps_mask_archetype_fixture("visor", Some("shared"))?,
        )?;
        let mut xml = String::from(
            "<FirstPersonAssetDataManager><peds><Item><name>mp_m_freemode_01</name><objects>",
        );
        let mut items = Vec::new();
        for (slot, model) in [("p_head", "prop_mask_motobike_b"), ("p_eyes", "visor")] {
            let mut item = Item {
                gender: "male".into(),
                slot: slot.into(),
                model: format!("stream/mp_m_freemode_01_p_demo_02^{slot}_000.ydd"),
                ..Default::default()
            };
            item.set_first_person_mask(Some(FirstPersonMask {
                model: model.into(),
                offset: [0., -0.02, 0.04],
                custom: None,
            }))?;
            crate::pack::timecycle::write_object(&mut xml, &item, "demo_02", 0)?;
            item.set_first_person_mask(None)?;
            items.push(item);
        }
        xml.push_str("</objects></Item></peds></FirstPersonAssetDataManager>");
        let mut warnings = Vec::new();
        assert_eq!(
            apply(
                &Document::parse(&xml)?,
                &mut items,
                tmp.path(),
                &mut warnings
            )?,
            2,
            "{warnings:?}"
        );
        assert!(
            items[0]
                .first_person_mask
                .as_ref()
                .unwrap()
                .custom
                .is_none()
        );
        let mask = items[1].first_person_mask.as_ref().unwrap();
        assert_eq!(mask.offset, [0., -0.02, 0.04]);
        assert!(
            mask.custom
                .as_ref()
                .unwrap()
                .texture
                .as_ref()
                .unwrap()
                .ends_with("shared.ytd")
        );
        for item in &mut items {
            item.first_person_mask = None;
        }
        fs::remove_file(stream.join("shared.ytd"))?;
        let invalid = xml.replace("prop_mask_motobike_b", "../bad");
        assert_eq!(
            apply(
                &Document::parse(&invalid)?,
                &mut items,
                tmp.path(),
                &mut warnings
            )?,
            0
        );
        assert_eq!(warnings.len(), 2);
        Ok(())
    }
}
