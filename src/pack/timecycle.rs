use super::Item;
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EquipEffect {
    pub name: String,
    pub intensity: f32,
    pub duration: f32,
    pub delay: f32,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EquipEffects {
    pub put_on: Option<EquipEffect>,
    pub take_off: Option<EquipEffect>,
}
impl Default for EquipEffects {
    fn default() -> Self {
        let blink = |name: &str, delay| {
            Some(EquipEffect {
                name: name.to_owned(),
                intensity: 1.,
                duration: 0.4,
                delay,
            })
        };
        Self {
            put_on: blink("DefaultBlinkIntro", 0.6),
            take_off: blink("DefaultBlinkOutro", 0.1),
        }
    }
}
impl EquipEffects {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.put_on.is_some() || self.take_off.is_some(),
            "Choose an equip or removal effect"
        );
        for effect in self.put_on.iter().chain(&self.take_off) {
            ensure!(
                !effect.name.is_empty()
                    && effect
                        .name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b)),
                "Invalid equip timecycle name"
            );
            ensure!(
                (0.0..=1.0).contains(&effect.intensity),
                "Equip intensity must be between 0 and 1"
            );
            ensure!(
                [effect.duration, effect.delay]
                    .iter()
                    .all(|v| v.is_finite() && *v >= 0.),
                "Equip duration and delay must be finite nonnegative seconds"
            );
        }
        Ok(())
    }
}

const PREFIX: &str = "first-person-timecycle:";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimecycleModifier<'a> {
    pub name: &'a str,
    pub intensity: f32,
}

impl TimecycleModifier<'_> {
    fn validate(&self) -> Result<()> {
        ensure!(
            !self.name.is_empty()
                && self
                    .name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte)),
            "Use a timecycle name containing letters, numbers, underscores, dots or hyphens"
        );
        ensure!(
            (0.1..=1.0).contains(&self.intensity),
            "Timecycle intensity must be 0.1–1.0"
        );
        Ok(())
    }

    pub(crate) fn tag(&self, variation: usize) -> String {
        format!("{PREFIX}{variation}:{}:{}", self.name, self.intensity)
    }
}

fn anchor(slot: &str) -> Option<&'static str> {
    match slot {
        "p_head" => Some("ANCHOR_HEAD"),
        "p_eyes" => Some("ANCHOR_EYES"),
        _ => None,
    }
}

impl Item {
    pub fn supports_equip_effects(&self) -> bool {
        self.slot == "lowr" || self.supports_first_person_mask()
    }

    pub fn supports_first_person_timecycle(&self) -> bool {
        anchor(&self.slot).is_some()
    }

    pub(crate) fn first_person_timecycles(&self) -> Result<BTreeMap<usize, TimecycleModifier<'_>>> {
        let mut modifiers = BTreeMap::new();
        for tag in &self.tags {
            let Some(tag) = tag.strip_prefix(PREFIX) else {
                continue;
            };
            ensure!(
                self.supports_first_person_timecycle(),
                "First-person timecycles require a head or eye prop"
            );
            let (variation, modifier) = tag
                .split_once(':')
                .context("Invalid timecycle variation tag")?;
            let (name, intensity) = modifier
                .split_once(':')
                .context("Missing timecycle intensity")?;
            let variation = variation
                .parse::<usize>()
                .context("Invalid timecycle variation index")?;
            ensure!(
                variation < self.textures.len(),
                "Missing texture variation {} for timecycle",
                variation.saturating_add(1)
            );
            let modifier = TimecycleModifier {
                name,
                intensity: intensity.parse().context("Invalid timecycle intensity")?,
            };
            modifier.validate()?;
            ensure!(
                modifiers.insert(variation, modifier).is_none(),
                "Duplicate timecycle for texture variation {}",
                variation + 1
            );
        }
        Ok(modifiers)
    }

    pub fn first_person_timecycle(
        &self,
        variation: usize,
    ) -> Result<Option<TimecycleModifier<'_>>> {
        Ok(self.first_person_timecycles()?.get(&variation).copied())
    }

    pub fn apply_lens(
        &mut self,
        texture: Option<usize>,
        value: Option<(&str, f32)>,
    ) -> Result<usize> {
        ensure!(
            self.supports_first_person_timecycle() && !self.reserved_drawable,
            "Select a hat or glasses"
        );
        let mut targets: Vec<_> = if let Some(i) = texture {
            ensure!(
                i < self.textures.len() && !self.reserved_textures.contains(&i),
                "Choose an available variation"
            );
            vec![i]
        } else {
            (0..self.textures.len())
                .filter(|i| !self.reserved_textures.contains(i))
                .collect()
        };
        ensure!(!targets.is_empty(), "No available variations");
        // Validate before mutating and preserve unrelated and unchanged tags in place.
        let current = self.first_person_timecycles()?;
        targets.retain(|i| current.get(i).map(|m| (m.name, m.intensity)) != value);
        if targets.is_empty() {
            return Ok(0);
        }
        let replacement = value.map(|(name, intensity)| TimecycleModifier { name, intensity });
        if let Some(modifier) = replacement {
            modifier.validate()?;
        }
        self.tags.retain(|tag| {
            tag.strip_prefix(PREFIX)
                .and_then(|tag| tag.split_once(':'))
                .and_then(|(variation, _)| variation.parse::<usize>().ok())
                .is_none_or(|i| targets.binary_search(&i).is_err())
        });
        let changed = targets.len();
        if let Some(modifier) = replacement {
            self.tags
                .extend(targets.into_iter().map(|i| modifier.tag(i)));
        }
        Ok(changed)
    }

    pub(super) fn timecycle_tag(
        &self,
        variation: usize,
        name: &str,
        intensity: f32,
    ) -> Result<String> {
        ensure!(
            self.supports_first_person_timecycle(),
            "First-person timecycles require a head or eye prop"
        );
        ensure!(
            variation < self.textures.len(),
            "Select a texture variation"
        );
        let modifier = TimecycleModifier { name, intensity };
        modifier.validate()?;
        Ok(modifier.tag(variation))
    }

    pub fn set_first_person_timecycle(
        &mut self,
        variation: usize,
        value: Option<(&str, f32)>,
    ) -> Result<()> {
        let replacement = value
            .map(|(name, intensity)| self.timecycle_tag(variation, name, intensity))
            .transpose()?;
        self.tags.retain(|tag| {
            tag.strip_prefix(PREFIX)
                .and_then(|tag| tag.split_once(':'))
                .and_then(|(variation, _)| variation.parse::<usize>().ok())
                != Some(variation)
        });
        self.tags.extend(replacement);
        Ok(())
    }

    /// Move a variation to its final position, keeping effects on the same texture.
    pub fn move_texture(&mut self, from: usize, to: usize) -> Result<()> {
        ensure!(
            from < self.textures.len() && to < self.textures.len(),
            "Texture variation out of range"
        );
        self.first_person_timecycles()?;
        if from == to {
            return Ok(());
        }
        self.freeze_texture_labels();
        let moved = |index: usize| {
            if index == from {
                to
            } else if from < index && index <= to {
                index - 1
            } else if to <= index && index < from {
                index + 1
            } else {
                index
            }
        };
        let mut tags = self.tags.clone();
        for tag in &mut tags {
            let Some(raw) = tag.strip_prefix(PREFIX) else {
                continue;
            };
            let (index, effect) = raw.split_once(':').context("Missing timecycle effect")?;
            let index = index.parse::<usize>()?;
            let next = moved(index);
            if next == index {
                continue;
            }
            *tag = format!("{PREFIX}{next}:{effect}");
        }
        self.build_ytd_encoding = self
            .build_ytd_encoding
            .iter()
            .map(|(&index, &encoding)| (moved(index), encoding))
            .collect();
        self.build_ytd_limits = self
            .build_ytd_limits
            .iter()
            .map(|(&index, &limit)| (moved(index), limit))
            .collect();
        self.reserved_textures = self.reserved_textures.iter().map(|&n| moved(n)).collect();
        self.texture_gaps = self.texture_gaps.iter().map(|&n| moved(n)).collect();
        self.shop_entries = std::mem::take(&mut self.shop_entries)
            .into_iter()
            .map(|(n, v)| (moved(n), v))
            .collect();
        self.texture_labels = std::mem::take(&mut self.texture_labels)
            .into_iter()
            .map(|(n, v)| (moved(n), v))
            .collect();
        self.keep_preview = self.keep_preview.map(moved);
        let texture = self.textures.remove(from);
        self.textures.insert(to, texture);
        self.tags = tags;
        Ok(())
    }

    pub fn remove_texture(&mut self, index: usize) -> Result<()> {
        ensure!(index < self.textures.len(), "Select a texture variation");
        let tags = self
            .first_person_timecycles()?
            .into_iter()
            .filter(|&(variation, _)| variation != index)
            .map(|(variation, modifier)| modifier.tag(variation - usize::from(variation > index)))
            .collect::<Vec<_>>();
        self.freeze_texture_labels();
        self.build_ytd_encoding = self
            .build_ytd_encoding
            .iter()
            .filter(|&(&n, _)| n != index)
            .map(|(&n, &encoding)| (n - usize::from(n > index), encoding))
            .collect();
        self.build_ytd_limits = self
            .build_ytd_limits
            .iter()
            .filter(|&(&n, _)| n != index)
            .map(|(&n, &limit)| (n - usize::from(n > index), limit))
            .collect();
        self.shop_entries = std::mem::take(&mut self.shop_entries)
            .into_iter()
            .filter(|(n, _)| *n != index)
            .map(|(n, v)| (n - usize::from(n > index), v))
            .collect();
        self.texture_labels = std::mem::take(&mut self.texture_labels)
            .into_iter()
            .filter(|(n, _)| *n != index)
            .map(|(n, v)| (n - usize::from(n > index), v))
            .collect();
        for slots in [&mut self.reserved_textures, &mut self.texture_gaps] {
            *slots = slots
                .iter()
                .filter(|&&n| n != index)
                .map(|&n| n - usize::from(n > index))
                .collect();
        }
        self.textures.remove(index);
        self.keep_preview = self.keep_preview.map(|n| {
            if n == index {
                self.default_variation()
            } else {
                n - usize::from(n > index)
            }
        });
        self.tags.retain(|tag| !tag.starts_with(PREFIX));
        self.tags.extend(tags);
        Ok(())
    }
}

// The asset manager, local drawable and texture fields follow the RAGE
// FirstPersonAssetData schema and FiveM's PED_FIRST_PERSON_ASSET_DATA mounter.
pub(super) fn write_object(
    xml: &mut String,
    item: &Item,
    collection: &str,
    index: u32,
) -> Result<()> {
    let modifiers = item.first_person_timecycles()?;
    let mask = item.first_person_mask.as_ref();
    if modifiers.is_empty() && mask.is_none() && !item.equip_blink {
        return Ok(());
    }
    let (component, anchor) = match item.slot.as_str() {
        "berd" => ("PV_COMP_BERD", "NUM_ANCHORS"),
        "accs" => ("PV_COMP_ACCS", "NUM_ANCHORS"),
        "lowr" => ("PV_COMP_LOWR", "NUM_ANCHORS"),
        slot => (
            "PV_COMP_MAX",
            anchor(slot).context("Unsupported first-person slot")?,
        ),
    };
    ensure!(
        u8::try_from(index).is_ok(),
        "First-person drawable index is out of range"
    );
    xml.push_str(&format!(
        "        <Item>\n          <localIndex value=\"{index}\"/>\n          <eCompType>{component}</eCompType>\n          <eAnchorPoint>{anchor}</eAnchorPoint>\n          <dlcHash>{collection}</dlcHash>\n          <timeCycleMods>\n"
    ));
    for (variation, modifier) in modifiers {
        xml.push_str(&format!(
            "            <Item><textureId value=\"{variation}\"/><timeCycleMod>{}</timeCycleMod><intensity value=\"{}\"/></Item>\n",
            modifier.name, modifier.intensity
        ));
    }
    xml.push_str("          </timeCycleMods>\n          <audioId/><flags value=\"0\"/>");
    if let Some(mask) = mask {
        let [x, y, z] = mask.offset;
        xml.push_str(&format!(
            "<fpsPropModel>{}</fpsPropModel>\n          <fpsPropModelOffset x=\"{x}\" y=\"{y}\" z=\"{z}\"/>\n",
            mask.model
        ));
    } else {
        xml.push_str("<fpsPropModel/>\n          <fpsPropModelOffset x=\"0\" y=\"0\" z=\"0\"/>\n");
    }
    xml.push_str(
        "          <seWeather value=\"1\"/><seEnvironment value=\"1\"/><seDamage value=\"1\"/>\n",
    );
    if item.equip_blink {
        let defaults = EquipEffects::default();
        let effects = item.equip_effects.as_deref().unwrap_or(&defaults);
        effects.validate()?;
        for (tag, effect) in [
            ("putOnAnim", &effects.put_on),
            ("takeOffAnim", &effects.take_off),
        ] {
            let Some(EquipEffect {
                name,
                intensity,
                duration,
                delay,
            }) = effect
            else {
                continue;
            };
            xml.push_str(&format!(r#"          <{tag}><timeCycleMod>{name}</timeCycleMod><maxIntensity value="{intensity:?}"/><duration value="{duration}"/><delay value="{delay}"/></{tag}>
"#));
        }
    }
    xml.push_str("        </Item>\n");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extended_colors_keep_effects_and_prices_when_moved_and_split() -> Result<()> {
        let mut item = Item {
            slot: "p_head".into(),
            textures: vec!["x.ytd".into(); 28],
            ..Default::default()
        };
        assert_eq!(item.apply_lens(None, Some(("glasses_blue", 0.4)))?, 28);
        item.set_first_person_timecycle(27, Some(("glasses_red", 0.7)))?;
        item.set_shop_price(27, 815)?;
        item.move_texture(27, 26)?;
        let mut rows = vec![item];
        crate::bulk::split_overflow(&mut rows, &[0].into())?;
        assert_eq!(rows[1].shop_price(0), Some(815));
        assert_eq!(
            rows[1].first_person_timecycle(0)?.unwrap().name,
            "glasses_red"
        );
        assert_eq!(
            rows[1].first_person_timecycle(1)?.unwrap().name,
            "glasses_blue"
        );
        Ok(())
    }
    use std::fs;

    #[test]
    fn removing_pinned_texture_skips_reserved_slots() -> Result<()> {
        let mut item = Item {
            textures: vec![String::new(), "a".into(), "b".into()],
            reserved_textures: [0].into(),
            keep_preview: Some(1),
            ..Default::default()
        };
        item.move_texture(1, 2)?;
        assert_eq!(item.keep_preview, Some(2));
        item.remove_texture(2)?;
        assert_eq!(item.keep_preview, Some(1));
        item.remove_texture(0)?;
        assert_eq!(item.keep_preview, Some(0));
        item.remove_texture(0)?;
        assert_eq!(item.keep_preview, Some(0));
        Ok(())
    }

    #[test]
    fn exports_timecycles_for_the_packed_prop_and_each_configured_variation() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("prop.ydd");
        let texture = dir.path().join("prop.ytd");
        fs::write(&model, b"model")?;
        fs::write(&texture, b"texture")?;
        let prop = Item {
            gender: "male".into(),
            slot: "p_eyes".into(),
            model: model.to_string_lossy().into_owned(),
            ..Default::default()
        };
        let mut glasses = prop.clone();
        glasses.textures = vec![texture.to_string_lossy().into_owned(); 3];
        glasses.set_first_person_timecycle(0, Some(("glasses_black", 0.3)))?;
        glasses.set_first_person_timecycle(2, Some(("glasses_blue", 1.0)))?;
        assert_eq!(glasses.first_person_timecycle(1)?, None);
        let mut items = vec![prop; 128];
        items.push(glasses);
        let out = crate::pack::export(dir.path(), "tints", true, &items)?;
        let manifest = fs::read_to_string(out.join("fxmanifest.lua"))?;
        assert!(
            manifest.contains("data_file 'PED_FIRST_PERSON_ASSET_DATA' 'first_person_tints.meta'")
        );
        assert!(!manifest.contains("PED_FIRST_PERSON_ALTERNATE_DATA"));
        let xml = fs::read_to_string(out.join("first_person_tints.meta"))?;
        let document = roxmltree::Document::parse(&xml)?;
        assert!(
            document
                .root_element()
                .has_tag_name("FirstPersonAssetDataManager")
        );
        let text = |name| {
            document
                .descendants()
                .find(|n| n.has_tag_name(name))
                .unwrap()
                .text()
        };
        assert_eq!(text("name"), Some("mp_m_freemode_01"));
        assert_eq!(text("dlcHash"), Some("tints_02"));
        assert_eq!(text("eCompType"), Some("PV_COMP_MAX"));
        assert_eq!(text("eAnchorPoint"), Some("ANCHOR_EYES"));
        let attribute = |name| {
            document
                .descendants()
                .filter(|n| n.has_tag_name(name))
                .map(|node| node.attribute("value").unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(attribute("localIndex"), ["0"]);
        assert_eq!(attribute("textureId"), ["0", "2"]);
        assert_eq!(attribute("intensity"), ["0.3", "1"]);
        assert!(
            out.join("stream/mp_m_freemode_01_p_tints_02^p_eyes_diff_000_c.ytd")
                .exists()
        );
        assert!(crate::pack::export(dir.path(), "replace", false, &items).is_err());
        assert!(!dir.path().join("replace").exists());
        fs::write(
            out.join("first_person_tints.meta"),
            xml.replace("textureId value=\"2\"", "textureId value=\"9\""),
        )?;
        let report = crate::verify::verify_pack(&out)?;
        assert!(
            report
                .errors
                .iter()
                .any(|e| e.contains("Texture 9 missing")),
            "{:?}",
            report.errors
        );
        Ok(())
    }

    #[test]
    fn limits_follow_variations() -> Result<()> {
        let encoding = crate::pack::Encoding {
            dimensions: Some([256, 512]),
            compression: None,
            mip_levels: Some(3),
        };
        let mut item = Item {
            textures: vec!["a".into(), "b".into(), "c".into()],
            reserved_textures: [0, 2].into(),
            build_ytd_encoding: [(0, encoding), (2, encoding)].into(),
            build_ytd_limits: [(0, 512), (1, 1024)].into(),
            ..Default::default()
        };
        item.move_texture(0, 2)?;
        assert_eq!(item.reserved_textures, [1, 2].into());
        assert_eq!(
            item.build_ytd_encoding,
            [(1, encoding), (2, encoding)].into()
        );
        assert_eq!(item.build_ytd_limits, [(0, 1024), (2, 512)].into());
        item.move_texture(2, 0)?;
        item.remove_texture(0)?;
        assert_eq!(item.reserved_textures, [1].into());
        assert_eq!(item.build_ytd_encoding, [(1, encoding)].into());
        assert_eq!(item.build_ytd_limits, [(0, 1024)].into());
        Ok(())
    }

    #[test]
    fn moves_preserve_effects_and_reject_invalid_edits_atomically() -> Result<()> {
        let mut item = Item {
            slot: "p_eyes".into(),
            textures: vec!["a".into(), "b".into(), "c".into(), "d".into()],
            ..Default::default()
        };
        item.set_first_person_timecycle(0, Some(("blue", 0.7)))?;
        item.tags.push("custom".into());
        item.set_first_person_timecycle(2, Some(("rose", 0.2)))?;
        let initial = item.tags.clone();
        item.move_texture(0, 2)?;
        assert_eq!(item.textures, ["b", "c", "a", "d"]);
        assert_eq!(item.first_person_timecycle(0)?, None);
        assert_eq!(item.first_person_timecycle(1)?.unwrap().name, "rose");
        assert_eq!(item.first_person_timecycle(2)?.unwrap().name, "blue");
        assert_eq!(item.tags[1], "custom");
        item.move_texture(2, 0)?;
        item.move_texture(1, 1)?;
        assert!(item.move_texture(0, 4).is_err());
        assert!(item.move_texture(4, 0).is_err());
        assert_eq!(item.tags, initial);
        item.tags
            .push(format!("first-person-timecycle:{}:bad:1", usize::MAX));
        let tags = item.tags.clone();
        assert!(item.move_texture(2, 1).is_err());
        assert_eq!(item.tags, tags);
        assert_eq!(item.textures, ["a", "b", "c", "d"]);
        Ok(())
    }

    #[test]
    fn updates_variations_without_touching_other_tags() -> Result<()> {
        let mut item = Item {
            slot: "p_head".into(),
            textures: vec!["a".into(), "b".into(), "c".into()],
            tags: vec!["custom".into()],
            ..Default::default()
        };
        item.set_first_person_timecycle(0, Some(("glasses_black", 0.1)))?;
        item.set_first_person_timecycle(2, Some(("glasses_red", 0.8)))?;
        assert!(
            item.set_first_person_timecycle(2, Some(("bad<name", 0.5)))
                .is_err()
        );
        assert!(
            item.set_first_person_timecycle(2, Some(("glasses_red", f32::NAN)))
                .is_err()
        );
        assert!(
            item.set_first_person_timecycle(3, Some(("glasses_red", 1.0)))
                .is_err()
        );
        item.remove_texture(0)?;
        assert_eq!(item.textures, ["b", "c"]);
        assert_eq!(item.first_person_timecycle(0)?, None);
        assert_eq!(
            item.first_person_timecycle(1)?,
            Some(TimecycleModifier {
                name: "glasses_red",
                intensity: 0.8
            })
        );
        let mut object = String::new();
        write_object(&mut object, &item, "test", 3)?;
        assert!(object.contains("<eAnchorPoint>ANCHOR_HEAD</eAnchorPoint>"));
        item.set_first_person_timecycle(1, None)?;
        assert_eq!(item.tags, ["custom"]);
        item.slot = "berd".into();
        assert!(
            item.set_first_person_timecycle(0, Some(("glasses_black", 0.3)))
                .is_err()
        );
        Ok(())
    }
}

#[test]
fn batch_changes_keep_matching_tags_and_order() -> Result<()> {
    let mut item = Item {
        slot: "p_head".into(),
        textures: vec!["a.ytd".into(); 4],
        ..Default::default()
    };
    item.set_first_person_timecycle(3, Some(("old", 0.3)))?;
    item.set_first_person_timecycle(2, Some(("blue", 0.4)))?;
    item.tags.push("other".into());
    item.set_first_person_timecycle(1, Some(("reserved", 0.5)))?;
    item.reserved_textures.insert(1);
    let mut expected = item.clone();
    for i in [0, 3] {
        expected.set_first_person_timecycle(i, Some(("blue", 0.4)))?;
    }
    assert_eq!(item.apply_lens(None, Some(("blue", 0.4)))?, 2);
    assert_eq!(item.apply_lens(None, Some(("blue", 0.4)))?, 0);
    assert_eq!(item.tags, expected.tags);
    Ok(())
}

#[test]
fn timecycle_batch_skips_reservations_and_rejects_invalid_changes() -> Result<()> {
    let mut item = Item {
        slot: "p_eyes".into(),
        textures: vec!["x.ytd".into(); 3],
        ..Default::default()
    };
    item.reserved_textures.insert(1);
    assert_eq!(item.apply_lens(None, Some(("glasses_blue", 0.4)))?, 2);
    assert!(item.first_person_timecycle(1)?.is_none());
    let old = item.tags.clone();
    assert!(item.apply_lens(None, Some(("bad", 1.5))).is_err());
    assert!(item.apply_lens(Some(1), None).is_err());
    assert_eq!(item.tags, old);
    assert_eq!(item.apply_lens(None, None)?, 2);
    assert!(item.tags.is_empty());
    Ok(())
}
