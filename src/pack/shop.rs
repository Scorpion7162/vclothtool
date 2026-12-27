use super::Item;
use anyhow::{Context, Result, ensure};
use roxmltree::{Document, Node};

pub(super) fn text<'a>(node: Node<'a, '_>, name: &str) -> Result<&'a str> {
    node.children()
        .find(|c| c.has_tag_name(name))
        .and_then(|n| n.text())
        .map(str::trim)
        .with_context(|| format!("Missing shop {name}"))
}
pub(super) fn number(node: Node<'_, '_>, name: &str) -> Result<u32> {
    node.children()
        .find(|c| c.has_tag_name(name))
        .and_then(|c| c.attribute("value"))
        .with_context(|| format!("Missing shop {name}"))?
        .parse()
        .map_err(Into::into)
}
pub(super) fn slot(node: Node<'_, '_>, prop: bool) -> Result<String> {
    let (key, prefix) = if prop {
        ("eAnchorPoint", "ANCHOR_")
    } else {
        ("eCompType", "PV_COMP_")
    };
    let code = text(node, key)?
        .strip_prefix(prefix)
        .context("Unknown shop category")?;
    let code = match (prop, code) {
        (true, "LEFT_WRIST") => "LWRIST",
        (true, "RIGHT_WRIST") => "RWRIST",
        _ => code,
    };
    Ok(format!(
        "{}{}",
        if prop { "p_" } else { "" },
        code.to_ascii_lowercase()
    ))
}

#[derive(Default)]
pub(super) struct Entries {
    pub components: String,
    pub props: String,
}
impl Entries {
    pub fn append(&mut self, item: &Item, index: u32) -> Result<()> {
        let prop = item.slot.starts_with("p_");
        let (global, local, out) = if prop {
            ("propIndex", "localPropIndex", &mut self.props)
        } else {
            ("drawableIndex", "localDrawableIndex", &mut self.components)
        };
        for (&variation, xml) in &item.shop_entries {
            ensure!(
                variation < item.textures.len().max(1),
                "Missing shop texture {}",
                variation + 1
            );
            let doc = Document::parse(xml)?;
            let node = doc.root_element();
            ensure!(
                node.has_tag_name("Item") && slot(node, prop)? == item.slot,
                "Shop entry does not match {}",
                item.slot
            );
            let mut updated = xml[node.range()].to_owned();
            let mut edits = Vec::new();
            for (name, value) in [
                (local, index),
                (global, index),
                ("textureIndex", variation as u32),
            ] {
                let mut fields = node.children().filter(|c| c.has_tag_name(name));
                let field = fields
                    .next()
                    .with_context(|| format!("Missing shop {name}"))?;
                ensure!(fields.next().is_none(), "Duplicate shop {name}");
                edits.push((field.range(), format!(r#"<{name} value="{value}"/>"#)));
            }
            edits.sort_by_key(|(range, _)| range.start);
            for (range, value) in edits.into_iter().rev() {
                updated.replace_range(
                    range.start - node.range().start..range.end - node.range().start,
                    &value,
                );
            }
            out.push_str(&updated);
            out.push('\n');
        }
        Ok(())
    }
}

#[test]
fn shop_variations_follow_edits() -> Result<()> {
    use std::fs;
    let tmp = tempfile::tempdir()?;
    let model = tmp.path().join("model.ydd");
    let tex = tmp.path().join("texture.ytd");
    fs::write(&model, "model")?;
    fs::write(&tex, "texture")?;
    let mut shirt = Item {
        gender: "female".into(),
        slot: "jbib".into(),
        suffix: "u".into(),
        model: model.display().to_string(),
        textures: vec![tex.display().to_string(); 2],
        ..Default::default()
    };
    let other = shirt.clone();
    let mut hat = Item {
        slot: "p_head".into(),
        suffix: String::new(),
        ..shirt.clone()
    };
    shirt.shop_entries.insert(0,r#"<Item><cost value="95"/><uniqueNameHash>SHIRT_A</uniqueNameHash><eShopEnum>CLO_SHOP_NONE</eShopEnum><restrictionTags><Item>EXAMPLE</Item></restrictionTags><drawableIndex value="6"/><localDrawableIndex value="6"/><eCompType>PV_COMP_JBIB</eCompType><textureIndex value="0"/></Item>"#.into());
    hat.shop_entries.insert(1,r#"<Item><propIndex value="8"/><localPropIndex value="8"/><eAnchorPoint>ANCHOR_HEAD</eAnchorPoint><textureIndex value="1"/></Item>"#.into());
    let out = super::export(tmp.path(), "shops", true, &[other, shirt, hat])?;
    let (mut items, warnings) = super::scan_paths(&[out], "female")?;
    assert!(warnings.is_empty(), "{warnings:?}");
    let shirt = items
        .iter_mut()
        .find(|i| i.slot == "jbib" && i.index == 1)
        .unwrap();
    assert!(shirt.shop_entries[&0].contains(r#"drawableIndex value="1""#));
    shirt.move_texture(0, 1)?;
    let hat = items.iter_mut().find(|i| i.slot == "p_head").unwrap();
    hat.remove_texture(0)?;
    items.retain(|i| !i.shop_entries.is_empty());
    let out = super::export(tmp.path(), "changed", true, &items)?;
    let (back, warnings) = super::scan_paths(&[out], "female")?;
    assert!(warnings.is_empty(), "{warnings:?}");
    let entry = &back.iter().find(|i| i.slot == "jbib").unwrap().shop_entries[&1];
    assert!(
        entry.contains("EXAMPLE")
            && entry.contains("SHIRT_A")
            && entry.contains(r#"cost value="95""#)
            && entry.contains(r#"drawableIndex value="0""#)
    );
    assert!(
        back.iter()
            .find(|i| i.slot == "p_head")
            .unwrap()
            .shop_entries[&0]
            .contains(r#"propIndex value="0""#)
    );
    Ok(())
}
impl Item {
    pub fn shop_price(&self, index: usize) -> Option<u32> {
        let doc = Document::parse(self.shop_entries.get(&index)?).ok()?;
        number(doc.root_element(), "cost").ok()
    }
    pub fn set_shop_price(&mut self, index: usize, price: u32) -> Result<()> {
        ensure!(price <= i32::MAX as u32, "Price exceeds 2147483647");
        ensure!(index < self.textures.len(), "Select a texture first");
        let cost = format!(r#"<cost value="{price}"/>"#);
        let xml = if let Some(old) = self.shop_entries.get(&index) {
            let doc = Document::parse(old)?;
            let root = doc.root_element();
            ensure!(
                root.has_tag_name("Item") && slot(root, self.slot.starts_with("p_"))? == self.slot,
                "Shop category mismatch"
            );
            let mut costs = root.children().filter(|c| c.has_tag_name("cost"));
            let field = costs.next().context("Missing shop cost")?;
            ensure!(costs.next().is_none(), "Duplicate shop cost");
            let mut xml = old.clone();
            xml.replace_range(field.range(), &cost);
            xml
        } else {
            ensure!(
                !self.reserved_drawable,
                "Replace the reserved garment first"
            );
            ensure!(
                super::SLOTS.contains(&self.slot.as_str()),
                "Unknown category"
            );
            let (links, indices) = if self.slot.starts_with("p_") {
                ensure!(
                    matches!(
                        self.slot.as_str(),
                        "p_head" | "p_eyes" | "p_ears" | "p_lwrist" | "p_rwrist"
                    ),
                    "Import a shop entry for this prop first"
                );
                (
                    "<forcedComponents/><forcedProps/><variantComponents/><variantProps/>",
                    format!(
                        r#"<propIndex value="0"/><localPropIndex value="0"/><eAnchorPoint>ANCHOR_{}</eAnchorPoint>"#,
                        prop_anchor(&self.slot[2..])
                    ),
                )
            } else {
                (
                    "<forcedComponents/><variantComponents/>",
                    format!(
                        r#"<drawableIndex value="0"/><localDrawableIndex value="0"/><eCompType>PV_COMP_{}</eCompType>"#,
                        self.slot.to_ascii_uppercase()
                    ),
                )
            };
            let id = uuid::Uuid::new_v4()
                .simple()
                .to_string()
                .to_ascii_uppercase();
            let id = &id[..22];
            format!(
                r#"<Item><lockHash/>{cost}<textLabel/><uniqueNameHash>CLO_VCT_{id}</uniqueNameHash><eShopEnum>CLO_SHOP_NONE</eShopEnum><locate value="-99"/><scriptSaveData value="0"/><restrictionTags/>{links}{indices}<textureIndex value="{index}"/><isInOutfit value="false"/></Item>"#
            )
        };
        self.shop_entries.insert(index, xml);
        Ok(())
    }
}

#[test]
fn price_edits_keep_identity_and_reject_invalid_inputs() -> Result<()> {
    for category in ["jbib", "p_head"] {
        let mut item = Item {
            slot: category.into(),
            textures: vec!["a.ytd".into(), "b.ytd".into()],
            ..Default::default()
        };
        item.set_shop_price(1, 50)?;
        let xml = item.shop_entries[&1].clone();
        item.set_shop_price(1, 0)?;
        assert_eq!(item.shop_price(1), Some(0));
        assert_eq!(
            item.shop_entries[&1],
            xml.replace("value=\"50\"", "value=\"0\"")
        );
        assert!(item.set_shop_price(2, 100).is_err());
        assert!(item.set_shop_price(1, u32::MAX).is_err());
        assert_eq!(item.shop_price(1), Some(0));
        assert_eq!(item.shop_price(0), None);
        let mut entries = Entries::default();
        entries.append(&item, 5)?;
        assert!((entries.components + &entries.props).contains("Index value=\"5\""));
    }
    Ok(())
}

pub(crate) const STORES: [(&str, &str); 11] = [
    ("Low", "CLO_SHOP_LOW"),
    ("Mid", "CLO_SHOP_MID"),
    ("High", "CLO_SHOP_HIGH"),
    ("Large gun shop", "CLO_SHOP_GUN_LARGE"),
    ("Small gun shop", "CLO_SHOP_GUN_SMALL"),
    ("Ambient", "CLO_SHOP_AMB"),
    ("Casino", "CLO_SHOP_CASINO"),
    ("Car meet", "CLO_SHOP_CAR_MEET"),
    ("Agency armory", "CLO_SHOP_ARMORY_FIXER"),
    ("Music studio", "CLO_SHOP_MUSIC_STUDIO"),
    ("None", "CLO_SHOP_NONE"),
];

impl Item {
    pub fn store_key(&self, index: usize) -> Option<String> {
        let doc = Document::parse(self.shop_entries.get(&index)?).ok()?;
        Some(text(doc.root_element(), "eShopEnum").ok()?.to_owned())
    }
    pub fn store_label(&self, index: usize) -> Option<String> {
        let key = self.store_key(index)?;
        let key = key.as_str();
        Some(
            STORES
                .iter()
                .find(|s| s.1 == key)
                .map_or(key, |s| s.0)
                .to_owned(),
        )
    }
    pub fn set_store(&mut self, index: usize, key: &str) -> Result<()> {
        ensure!(STORES.iter().any(|s| s.1 == key), "Unknown GTA store");
        ensure!(index < self.textures.len(), "Select a texture first");
        if !self.shop_entries.contains_key(&index) {
            self.set_shop_price(index, 0)?;
        }
        let xml = self
            .shop_entries
            .get_mut(&index)
            .context("Missing shop record")?;
        let doc = Document::parse(xml)?;
        let root = doc.root_element();
        ensure!(
            root.has_tag_name("Item") && slot(root, self.slot.starts_with("p_"))? == self.slot,
            "Shop category mismatch"
        );
        let mut fields = root.children().filter(|c| c.has_tag_name("eShopEnum"));
        let range = fields.next().context("Missing shop identifier")?.range();
        ensure!(fields.next().is_none(), "Duplicate shop identifier");
        xml.replace_range(range, &format!("<eShopEnum>{key}</eShopEnum>"));
        Ok(())
    }
}
#[test]
fn assign_stores_preserves_price() -> Result<()> {
    let mut i = Item {
        slot: "jbib".into(),
        textures: vec!["shirt.ytd".into()],
        ..Default::default()
    };
    assert!(i.set_store(0, "CLO_SHOP_UNKNOWN").is_err());
    assert!(i.shop_entries.is_empty());
    i.set_store(0, "CLO_SHOP_LOW")?;
    i.set_shop_price(0, 250)?;
    for (label, key) in STORES {
        i.set_store(0, key)?;
        assert_eq!(i.store_label(0).as_deref(), Some(label));
        assert_eq!(i.shop_price(0), Some(250));
    }
    Ok(())
}
// GTA identifiers from https://github.com/DurtyFree/gta-v-data-dumps/blob/master/pedApparelRestrictionTags.json
pub static RESTRICTIONS: std::sync::LazyLock<Vec<&'static str>> =
    std::sync::LazyLock::new(|| include_str!("restrictions.txt").lines().collect());
pub fn valid_tag(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
impl Item {
    pub fn restrictions(&self, index: usize) -> Result<Vec<String>> {
        let Some(xml) = self.shop_entries.get(&index) else {
            return Ok(Vec::new());
        };
        let doc = Document::parse(xml)?;
        let root = doc.root_element();
        let mut fields = root
            .children()
            .filter(|n| n.has_tag_name("restrictionTags"));
        let field = fields.next().context("Missing restriction list")?;
        ensure!(
            fields.next().is_none() && field.attributes().len() == 0,
            "Unsupported restriction list"
        );
        let mut tags = Vec::new();
        for n in field.children() {
            if n.is_text() && n.text().unwrap_or("").trim().is_empty() {
                continue;
            }
            ensure!(
                n.has_tag_name("Item") && n.attributes().len() == 0 && n.children().count() == 1,
                "Unsupported restriction format"
            );
            let tag = n.text().unwrap_or("").trim();
            ensure!(valid_tag(tag), "Invalid restriction name");
            tags.push(tag.to_owned());
        }
        Ok(tags)
    }
    pub fn set_restrictions(&mut self, index: usize, tags: &[String]) -> Result<()> {
        ensure!(index < self.textures.len(), "Select a texture first");
        let mut unique = std::collections::HashSet::new();
        ensure!(
            tags.iter()
                .all(|s| valid_tag(s) && unique.insert(s.to_ascii_uppercase())),
            "Invalid or repeated restriction tag"
        );
        if self.restrictions(index)? == tags {
            return Ok(());
        }
        if !self.shop_entries.contains_key(&index) {
            self.set_shop_price(index, 0)?;
        }
        let xml = self
            .shop_entries
            .get_mut(&index)
            .context("Missing shop record")?;
        let doc = Document::parse(xml)?;
        let range = doc
            .root_element()
            .children()
            .find(|n| n.has_tag_name("restrictionTags"))
            .context("Missing restriction list")?
            .range();
        let mut field = String::from("<restrictionTags>");
        for tag in tags {
            field.push_str(&format!("<Item>{tag}</Item>"));
        }
        field.push_str("</restrictionTags>");
        xml.replace_range(range, &field);
        Ok(())
    }
}

#[test]
fn restriction_updates_preserve_shop_fields() -> Result<()> {
    let mut i = Item {
        slot: "jbib".into(),
        textures: vec!["a".into(), "b".into()],
        ..Default::default()
    };
    i.set_store(0, "CLO_SHOP_HIGH")?;
    i.set_shop_price(0, 500)?;
    i.set_restrictions(0, &["ALLOW_TIES".into(), "HAT".into()])?;
    let saved = i.clone();
    assert!(
        i.set_restrictions(0, &["HAT".into(), "hat".into()])
            .is_err()
    );
    assert!(i.set_restrictions(0, &["<invalid>".into()]).is_err());
    assert_eq!(i, saved);
    i.move_texture(0, 1)?;
    assert_eq!(i.restrictions(1)?, ["ALLOW_TIES", "HAT"]);
    i.set_restrictions(1, &[])?;
    assert!(i.restrictions(1)?.is_empty());
    assert_eq!(i.shop_price(1), Some(500));
    assert_eq!(i.store_label(1).as_deref(), Some("High"));
    Ok(())
}

#[derive(serde::Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(crate) struct ShopEdit {
    pub price: Option<u32>,
    pub store: Option<String>,
    pub restrictions: Option<Vec<String>>,
}

impl ShopEdit {
    pub fn read(item: &Item, index: usize) -> Result<Self> {
        ensure!(
            !item.reserved_textures.contains(&index) && !item.reserved_drawable,
            "Select a filled variation."
        );
        let xml = item
            .shop_entries
            .get(&index)
            .context("Set shop details on this texture first.")?;
        let doc = Document::parse(xml)?;
        let store = text(doc.root_element(), "eShopEnum")?;
        let edit = Self {
            price: Some(number(doc.root_element(), "cost")?),
            store: Some(store.to_owned()),
            restrictions: Some(item.restrictions(index)?),
        };
        edit.validate()?;
        Ok(edit)
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.price.is_some() || self.store.is_some() || self.restrictions.is_some(),
            "Choose a shop edit"
        );
        ensure!(
            self.price.is_none_or(|price| price <= i32::MAX as u32),
            "Invalid shop price"
        );
        ensure!(
            self.store
                .as_ref()
                .is_none_or(|name| STORES.iter().any(|s| s.1 == name)),
            "Unsupported store"
        );
        if let Some(tags) = &self.restrictions {
            let mut seen = std::collections::HashSet::new();
            ensure!(
                tags.iter()
                    .all(|tag| valid_tag(tag) && seen.insert(tag.to_ascii_uppercase())),
                "Invalid or repeated restriction tag"
            );
        }
        Ok(())
    }
    pub fn apply(&self, item: &mut Item) -> Result<usize> {
        if item.reserved_drawable {
            return Ok(0);
        }
        let mut changed = 0;
        for idx in 0..item.textures.len() {
            crate::progress::checkpoint()?;
            if item.reserved_textures.contains(&idx) {
                continue;
            }
            let before = item.shop_entries.get(&idx).cloned();
            if let Some(price) = self.price
                && item.shop_price(idx) != Some(price)
            {
                item.set_shop_price(idx, price)?;
            }
            if let Some(store) = &self.store {
                item.set_store(idx, store)?;
            }
            if let Some(tags) = &self.restrictions {
                item.set_restrictions(idx, tags)?;
            }
            changed += usize::from(item.shop_entries.get(&idx) != before.as_ref());
        }
        Ok(changed)
    }
}
#[test]
fn copy_shop_preserves_unique_keys_and_reservations() -> Result<()> {
    let mut item = Item {
        slot: "jbib".into(),
        textures: vec!["a".into(), "b".into(), "c".into()],
        reserved_textures: [2].into(),
        ..Default::default()
    };
    item.set_store(0, "CLO_SHOP_HIGH")?;
    item.set_shop_price(0, 325)?;
    item.set_restrictions(0, &["ALLOW_TIES".into()])?;
    item.set_shop_price(1, 1)?;
    let key = |s: &str| -> Result<String> {
        Ok(text(Document::parse(s)?.root_element(), "uniqueNameHash")?.into())
    };
    let original = key(&item.shop_entries[&1])?;
    let edit = ShopEdit::read(&item, 0)?;
    assert_eq!(edit.apply(&mut item)?, 1);
    assert_eq!(edit.apply(&mut item)?, 0);
    assert_eq!(item.shop_price(1), Some(325));
    assert_eq!(item.store_label(1).as_deref(), Some("High"));
    assert_eq!(item.restrictions(1)?, ["ALLOW_TIES"]);
    assert_eq!(original, key(&item.shop_entries[&1])?);
    assert_ne!(original, key(&item.shop_entries[&0])?);
    assert!(!item.shop_entries.contains_key(&2));
    Ok(())
}

impl Item {
    pub fn change_slot(&mut self, target: &str) -> Result<()> {
        ensure!(super::SLOTS.contains(&target), "Invalid slot");
        if self.slot != target {
            ensure!(
                !self.equip_blink
                    || matches!(target, "p_head" | "p_eyes" | "berd" | "accs" | "lowr"),
                "Turn off equip blink before changing category."
            );
            if !matches!(target, "p_head" | "p_eyes") {
                ensure!(
                    matches!(target, "berd" | "accs") || self.first_person_mask.is_none(),
                    "Clear the first-person mask before changing category."
                );
                ensure!(
                    !self
                        .tags
                        .iter()
                        .any(|t| t.starts_with("first-person-timecycle:")),
                    "Clear first-person effects on all colours before changing category."
                );
            }
            ensure!(
                self.heel_height().is_none(),
                "Reset heel height before changing category."
            );
            ensure!(
                self.hair_scale().is_none(),
                "Reset hair scale before changing category."
            );
            ensure!(
                !self.hides_hair(),
                "Turn off Hide hair before changing category."
            );
        }
        let mut entries = self.shop_entries.clone();
        for xml in entries.values_mut() {
            *xml = recategorize(xml, target)?;
        }
        self.shop_entries = entries;
        self.slot = target.into();
        Ok(())
    }
}

pub(super) fn prop_anchor(anchor: &str) -> String {
    match anchor {
        "lwrist" => "LEFT_WRIST".into(),
        "rwrist" => "RIGHT_WRIST".into(),
        _ => anchor.to_ascii_uppercase(),
    }
}

#[test]
fn wrist_shop_entries_use_native_anchors() -> Result<()> {
    for (category, anchor) in [("p_lwrist", "LEFT_WRIST"), ("p_rwrist", "RIGHT_WRIST")] {
        let mut item = Item {
            slot: category.into(),
            textures: vec!["wrist.ytd".into()],
            ..Default::default()
        };
        item.set_shop_price(0, 125)?;
        assert!(item.shop_entries[&0].contains(&format!("ANCHOR_{anchor}")));
        let doc = Document::parse(&item.shop_entries[&0])?;
        assert_eq!(slot(doc.root_element(), true)?, category);
        let mut entries = Entries::default();
        entries.append(&item, 7)?;
        assert!(entries.props.contains("propIndex value=\"7\""));
        item.change_slot("jbib")?;
        item.change_slot(category)?;
        assert!(item.shop_entries[&0].contains(&format!("ANCHOR_{anchor}")));
        assert_eq!(item.shop_price(0), Some(125));
    }
    Ok(())
}

fn recategorize(xml: &str, target: &str) -> Result<String> {
    let doc = Document::parse(xml)?;
    let root = doc.root_element();
    ensure!(root.has_tag_name("Item"), "Expected a shop item");
    let field = |name: &str| {
        let mut matches = root.children().filter(|n| n.has_tag_name(name));
        let node = matches
            .next()
            .with_context(|| format!("Missing shop {name}"))?;
        ensure!(matches.next().is_none(), "Duplicate shop {name}");
        Ok::<_, anyhow::Error>(node)
    };
    let prop = root.children().any(|n| n.has_tag_name("eAnchorPoint"));
    let next = target.starts_with("p_");
    ensure!(
        !prop || !root.children().any(|n| n.has_tag_name("eCompType")),
        "Ambiguous shop category"
    );
    if slot(root, prop)? == target {
        return Ok(xml.into());
    }
    let (key, value) = if let Some(anchor) = target.strip_prefix("p_") {
        ensure!(
            matches!(anchor, "head" | "eyes" | "ears" | "lwrist" | "rwrist"),
            "Import a shop entry for this prop first"
        );
        ("eAnchorPoint", format!("ANCHOR_{}", prop_anchor(anchor)))
    } else {
        (
            "eCompType",
            format!("PV_COMP_{}", target.to_ascii_uppercase()),
        )
    };
    let old = field(if prop { "eAnchorPoint" } else { "eCompType" })?;
    let mut edits = vec![(old.range(), format!("<{key}>{value}</{key}>"))];
    if prop != next {
        for (component, accessory) in [
            ("drawableIndex", "propIndex"),
            ("localDrawableIndex", "localPropIndex"),
        ] {
            let (from, to) = if prop {
                (accessory, component)
            } else {
                (component, accessory)
            };
            let index = number(root, from)?;
            edits.push((field(from)?.range(), format!(r#"<{to} value="{index}"/>"#)));
        }
        for (components, props) in [
            ("forcedComponents", "forcedProps"),
            ("variantComponents", "variantProps"),
        ] {
            if root.children().any(|n| n.has_tag_name(props)) {
                if !next {
                    let links = field(props)?;
                    ensure!(
                        links.attributes().len() == 0
                            && links
                                .children()
                                .all(|n| n.is_text()
                                    && n.text().unwrap_or_default().trim().is_empty()),
                        "Remove {props} links before changing to clothing"
                    );
                    edits.push((links.range(), String::new()));
                }
            } else if next {
                let pos = field(components)?.range().end;
                edits.push((pos..pos, format!("<{props}/>")));
            }
        }
    }
    edits.sort_by_key(|(r, _)| (r.start, r.end));
    let mut result = xml.to_owned();
    for (range, replacement) in edits.into_iter().rev() {
        result.replace_range(range, &replacement);
    }
    Ok(result)
}

#[test]
fn category_edits_preserve_variations_and_reject_link_loss() -> Result<()> {
    let mut item = Item {
        slot: "jbib".into(),
        textures: vec!["a.ytd".into(), "b.ytd".into()],
        ..Default::default()
    };
    item.set_shop_price(0, 250)?;
    item.set_shop_price(1, 500)?;
    let original = item.shop_entries.clone();
    for target in ["uppr", "p_head", "p_eyes", "jbib"] {
        item.change_slot(target)?;
        Entries::default().append(&item, 3)?;
    }
    assert_eq!(item.shop_entries, original);
    item.change_slot("p_head")?;
    let xml = item.shop_entries.get_mut(&1).unwrap();
    *xml = xml.replace("<forcedProps/>", "<forcedProps><Item/></forcedProps>");
    let before = item.shop_entries.clone();
    assert!(item.change_slot("jbib").is_err());
    assert_eq!(item.slot, "p_head");
    assert_eq!(item.shop_entries, before);
    Ok(())
}

#[test]
fn category_preserves_compatible_effects_and_rejects_orphans() -> Result<()> {
    let mut item = Item {
        slot: "p_head".into(),
        textures: vec!["a.ytd".into()],
        ..Default::default()
    };
    item.set_hair_scale(Some(0.4))?;
    assert!(item.change_slot("p_eyes").is_err());
    item.set_hair_scale(None)?;
    item.set_first_person_timecycle(0, Some(("glasses_blue", 0.5)))?;
    item.change_slot("p_eyes")?;
    assert!(item.change_slot("p_ears").is_err());
    assert_eq!(item.slot, "p_eyes");
    assert_eq!(item.first_person_timecycle(0)?.unwrap().intensity, 0.5);
    item.apply_lens(None, None)?;
    item.change_slot("feet")?;
    item.set_heel_height(Some(0.75))?;
    assert!(item.change_slot("jbib").is_err());
    Ok(())
}
