use crate::pack::{EquipEffect, EquipEffects, Item};
use anyhow::{Context, Result, ensure};
use roxmltree::{Document, Node};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct Edit {
    variations: Option<BTreeSet<usize>>,
    tags: Vec<String>,
    effects: Option<EquipEffects>,
}

impl Edit {
    pub(super) fn commit(self, item: &mut Item) {
        item.tags.extend(self.tags);
        if let Some(effects) = self.effects {
            item.equip_blink = true;
            item.equip_effects = (effects != EquipEffects::default()).then(|| Box::new(effects));
        }
    }
}

fn field<'a>(node: Node<'a, '_>, key: &str) -> Result<&'a str> {
    let child = node
        .children()
        .find(|n| n.has_tag_name(key))
        .with_context(|| format!("Missing first-person {key}"))?;
    child
        .attribute("value")
        .or_else(|| child.text())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .with_context(|| format!("Empty first-person {key}"))
}

pub(crate) fn read_effects(nodes: &[Node<'_, '_>]) -> Result<EquipEffects> {
    let mut effects = EquipEffects {
        put_on: None,
        take_off: None,
    };
    for &node in nodes {
        let target = if node.has_tag_name("putOnAnim") {
            &mut effects.put_on
        } else {
            &mut effects.take_off
        };
        ensure!(
            target.is_none() && node.children().filter(|n| n.is_element()).count() == 4,
            "Unexpected equip effect fields"
        );
        *target = Some(EquipEffect {
            name: field(node, "timeCycleMod")?.into(),
            intensity: field(node, "maxIntensity")?.parse()?,
            duration: field(node, "duration")?.parse()?,
            delay: field(node, "delay")?.parse()?,
        });
    }
    effects.validate()?;
    Ok(effects)
}

#[cfg(test)]
pub(super) fn apply(
    doc: &Document<'_>,
    items: &mut [Item],
    warnings: &mut Vec<String>,
) -> Result<usize> {
    let (edits, count) = prepare(doc, items, &super::Drawables::new(items), warnings)?;
    for (i, edit) in edits {
        edit.commit(&mut items[i]);
    }
    Ok(count)
}
pub(super) fn prepare(
    doc: &Document<'_>,
    items: &[Item],
    lookup: &super::Drawables,
    warnings: &mut Vec<String>,
) -> Result<(BTreeMap<usize, Edit>, usize)> {
    ensure!(
        doc.root_element()
            .has_tag_name("FirstPersonAssetDataManager"),
        "Expected FirstPersonAssetDataManager"
    );
    // Commit only once the entire document has passed validation.
    let mut changed = BTreeMap::new();
    let mut count = 0;
    for objects in doc.descendants().filter(|n| n.has_tag_name("objects")) {
        for object in objects.children().filter(|n| n.has_tag_name("Item")) {
            let mut modifiers = object
                .children()
                .filter(|n| n.has_tag_name("timeCycleMods"))
                .flat_map(|n| n.children())
                .filter(|n| n.has_tag_name("Item"))
                .peekable();
            let animations: Vec<_> = ["putOnAnim", "takeOffAnim"]
                .iter()
                .flat_map(|key| object.children().filter(move |n| n.has_tag_name(*key)))
                .filter(|n| n.children().any(|c| c.is_element()))
                .collect();
            if modifiers.peek().is_none() && animations.is_empty() {
                continue;
            }
            let ped = field(
                objects.parent().context("Missing first-person ped")?,
                "name",
            )?;
            let slot = match field(object, "eCompType").unwrap_or("PV_COMP_MAX") {
                "PV_COMP_BERD" => "berd",
                "PV_COMP_ACCS" => "accs",
                "PV_COMP_LOWR" => "lowr",
                _ => match field(object, "eAnchorPoint")? {
                    "ANCHOR_HEAD" => "p_head",
                    "ANCHOR_EYES" => "p_eyes",
                    other => {
                        warnings.push(format!(
                            "Skipped unsupported timecycle anchor {other} on {ped}"
                        ));
                        continue;
                    }
                },
            };
            let collection = field(object, "dlcHash")?;
            let index = field(object, "localIndex")?.parse::<u8>()?;
            let pos = match lookup
                .lookup(ped, collection, slot, index.into())
                .or_else(|original| {
                    let prefix = if ped == "mp_f_freemode_01" {
                        "mp_f_"
                    } else if ped == "mp_m_freemode_01" {
                        "mp_m_"
                    } else {
                        return Err(original);
                    };
                    collection
                        .strip_prefix(prefix)
                        .map(|name| lookup.lookup(ped, name, slot, index.into()))
                        .unwrap_or(Err(original))
                }) {
                Ok(pos) => pos,
                Err(e) => {
                    warnings.push(format!(
                        "Skipped first-person metadata for {ped}/{collection}/{slot}/{index}: {e}"
                    ));
                    continue;
                }
            };
            let item = &items[pos];
            let edit = changed.entry(pos).or_insert_with(Edit::default);
            if !animations.is_empty() {
                match read_effects(&animations) {
                    Ok(effects) => {
                        edit.effects = Some(effects);
                        count += 1;
                    }
                    Err(error) => warnings.push(format!(
                        "Skipped invalid equip animations for {ped}/{collection}/{slot}/{index}. {error}"
                    )),
                }
            }
            for modifier in modifiers {
                let id = field(modifier, "textureId")?.parse::<usize>()?;
                if id >= item.textures.len() {
                    warnings.push(format!(
                        "Skipped missing texture {id} for {ped}/{collection}/{slot}/{index}"
                    ));
                    continue;
                }
                let variations = match &mut edit.variations {
                    Some(ids) => ids,
                    None => edit
                        .variations
                        .insert(item.first_person_timecycles()?.into_keys().collect()),
                };
                ensure!(
                    variations.insert(id),
                    "Duplicate first-person timecycle for {collection}/{slot}/{index} texture {id}"
                );
                let name = field(modifier, "timeCycleMod")?;
                let intensity = field(modifier, "intensity")?.parse::<f32>()?;
                edit.tags.push(item.timecycle_tag(id, name, intensity)?);
                count += 1;
            }
        }
    }
    Ok((changed, count))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(slot: &str) -> Item {
        Item {
            gender: "male".into(),
            slot: slot.into(),
            model: format!("stream/mp_m_freemode_01_p_demo_02^{slot}_000.ydd"),
            textures: vec!["a.ytd".into(), "b.ytd".into()],
            tags: vec!["kept".into()],
            ..Default::default()
        }
    }
    fn xml(slot: &str) -> Result<String> {
        let mut item = fixture(slot);
        item.set_first_person_timecycle(0, Some(("red", 0.2)))?;
        item.set_first_person_timecycle(1, Some(("night", 0.8)))?;
        let mut xml = String::from(
            "<FirstPersonAssetDataManager><peds><Item><name>mp_m_freemode_01</name><objects>",
        );
        crate::pack::timecycle::write_object(&mut xml, &item, "demo_02", 0)?;
        xml.push_str("</objects></Item></peds></FirstPersonAssetDataManager>");
        Ok(xml)
    }
    #[test]
    fn restores_default_and_custom_blinks_and_rejects_invalid_pairs() -> Result<()> {
        for slot in ["p_head", "p_eyes", "berd", "accs", "lowr"] {
            let component = match slot {
                "berd" => "PV_COMP_BERD",
                "accs" => "PV_COMP_ACCS",
                "lowr" => "PV_COMP_LOWR",
                _ => "PV_COMP_MAX",
            };
            let anchor = if slot == "p_eyes" {
                "ANCHOR_EYES"
            } else {
                "ANCHOR_HEAD"
            };
            let source = format!(
                r#"<FirstPersonAssetDataManager><peds><Item><name>mp_m_freemode_01</name><objects><Item><localIndex value="0"/><eCompType>{component}</eCompType><eAnchorPoint>{anchor}</eAnchorPoint><dlcHash>mp_m_demo_02</dlcHash><putOnAnim><timeCycleMod>DefaultBlinkIntro</timeCycleMod><maxIntensity value="1"/><duration value="0.4"/><delay value="0.6"/></putOnAnim><takeOffAnim><timeCycleMod>DefaultBlinkOutro</timeCycleMod><maxIntensity value="1"/><duration value="0.4"/><delay value="0.1"/></takeOffAnim></Item></objects></Item></peds></FirstPersonAssetDataManager>"#
            );
            let mut item = fixture(slot);
            if !slot.starts_with("p_") {
                item.model = format!("stream/mp_m_freemode_01_demo_02^{slot}_000.ydd");
            }
            let mut items = [item];
            let mut warnings = Vec::new();
            assert_eq!(
                apply(&Document::parse(&source)?, &mut items, &mut warnings)?,
                1
            );
            assert!(items[0].equip_blink);
            assert!(warnings.is_empty(), "{warnings:?}");
            items[0].equip_blink = false;
            let custom = source.replace("DefaultBlinkOutro", "custom");
            assert_eq!(
                apply(&Document::parse(&custom)?, &mut items, &mut warnings)?,
                1
            );
            assert_eq!(
                items[0]
                    .equip_effects
                    .as_ref()
                    .unwrap()
                    .take_off
                    .as_ref()
                    .unwrap()
                    .name,
                "custom"
            );
            assert!(warnings.is_empty());
            let invalid = custom.replace("custom", "bad;name");
            assert_eq!(
                apply(&Document::parse(&invalid)?, &mut items, &mut warnings)?,
                0
            );
            assert_eq!(warnings.len(), 1);
        }
        Ok(())
    }
    #[test]
    fn restores_both_prop_anchors_and_texture_variations() -> Result<()> {
        for slot in ["p_head", "p_eyes"] {
            let mut items = [fixture(slot)];
            let source = xml(slot)?;
            let mut warnings = Vec::new();
            assert_eq!(
                apply(&Document::parse(&source)?, &mut items, &mut warnings)?,
                2
            );
            assert!(warnings.is_empty(), "{warnings:?}");
            assert_eq!(items[0].first_person_timecycle(0)?.unwrap().name, "red");
            assert_eq!(items[0].first_person_timecycle(1)?.unwrap().intensity, 0.8);
            assert_eq!(items[0].tags[0], "kept");
        }
        Ok(())
    }
    #[test]
    fn duplicate_across_objects_rejects_all_staged_changes() -> Result<()> {
        let mut items = [fixture("p_head")];
        let source = xml("p_head")?;
        let (_, body) = source.split_once("<objects>").unwrap();
        let (object, _) = body.split_once("</objects>").unwrap();
        let doubled = source.replace("</objects>", &format!("{object}</objects>"));
        let error = apply(&Document::parse(&doubled)?, &mut items, &mut Vec::new()).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("Duplicate first-person timecycle")
        );
        assert_eq!(items[0].tags, ["kept"]);
        Ok(())
    }

    #[test]
    fn warns_on_external_and_rejects_bad_intensity_atomically() -> Result<()> {
        let mut items = [fixture("p_head")];
        let source = xml("p_head")?;
        let mut warnings = Vec::new();
        let other = source.replace("demo_02", "unknown");
        assert_eq!(
            apply(&Document::parse(&other)?, &mut items, &mut warnings)?,
            0
        );
        assert_eq!(warnings.len(), 1);
        let broken = source.replace("0.8", "NaN");
        assert!(apply(&Document::parse(&broken)?, &mut items, &mut warnings).is_err());
        assert_eq!(items[0].tags, ["kept"]);
        Ok(())
    }
}
