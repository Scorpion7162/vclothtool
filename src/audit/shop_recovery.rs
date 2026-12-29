use crate::pack::{self, Item};
use anyhow::{Context, Result, ensure};
use roxmltree::{Document, Node};
use std::{collections::HashMap, path::Path};

#[derive(Default, serde::Serialize)]
pub(crate) struct Plan {
    pub matched: usize,
    pub conflicts: usize,
    pub missing: usize,
    pub resources: usize,
    pub warnings: Vec<String>,
    pub(crate) changes: Vec<Change>,
}

#[derive(serde::Serialize)]
pub(crate) struct Change {
    pub(crate) item: usize,
    pub(crate) variation: usize,
    #[serde(flatten)]
    pub(crate) proposed: Values,
    #[serde(skip)]
    before: Option<String>,
    #[serde(skip)]
    after: String,
    #[serde(skip)]
    key: Key,
}

#[derive(Default, PartialEq, Eq, serde::Serialize)]
pub(crate) struct Values {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) store: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) price: Option<u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) restrictions: Vec<String>,
}

type Hash = [u8; 32];
type Key = (String, String, Hash, Hash);

impl Plan {
    pub fn apply(&self, items: &mut [Item]) -> Result<()> {
        self.apply_matching(items, |_| true).map(|_| ())
    }

    pub fn apply_selected(&self, items: &mut [Item], selected: &[bool]) -> Result<usize> {
        ensure!(
            selected.len() == self.changes.len(),
            "Selection length does not match changes"
        );
        ensure!(
            selected.iter().any(|&value| value),
            "Select at least one change"
        );
        self.apply_matching(items, |index| selected[index])
    }

    fn apply_matching(
        &self,
        items: &mut [Item],
        included: impl Fn(usize) -> bool,
    ) -> Result<usize> {
        let mut hashes = HashMap::new();
        let mut staged = Vec::new();
        for (index, change) in self.changes.iter().enumerate() {
            if !included(index) {
                continue;
            }
            crate::progress::checkpoint()?;
            let item = items
                .get(change.item)
                .context("Shop recovery item disappeared")?;
            ensure!(
                eligible(item)
                    && fingerprint(item, change.variation, &mut hashes).as_ref()
                        == Some(&change.key)
                    && item.shop_entries.get(&change.variation) == change.before.as_ref(),
                "Shop recovery item {} variation {} changed since planning",
                change.item + 1,
                change.variation + 1
            );
            staged.push(change);
        }
        drop(hashes);
        let count = staged.len();
        for change in staged {
            items[change.item]
                .shop_entries
                .insert(change.variation, change.after.clone());
        }
        Ok(count)
    }
}

pub(crate) fn plan(items: &[Item], folder: &Path) -> Result<Plan> {
    let roots = super::recovery_roots(folder)?;
    // Scan roots independently so identically named collections can vote separately.
    let mut reference = Vec::new();
    let mut warnings = Vec::new();
    let scratch = tempfile::tempdir()?;
    for root in &roots {
        // Resolve shop texture indices against the original letters, including holes.
        let (mut rows, mut notes) = pack::scan_import(
            std::slice::from_ref(root),
            "male",
            None,
            None,
            Some(scratch.path()),
        )?;
        reference.append(&mut rows);
        warnings.append(&mut notes);
    }
    let mut result = compare(items, &reference)?;
    result.resources = roots.len();
    warnings.append(&mut result.warnings);
    result.warnings = warnings;
    Ok(result)
}

fn eligible(item: &Item) -> bool {
    // The Durty importer omits locked garments or represents them as reserved.
    item.durty_origin.is_some() && !item.reserved_drawable && !item.model.is_empty()
}

fn fingerprint<'a>(
    item: &'a Item,
    variation: usize,
    hashes: &mut HashMap<&'a str, Option<Hash>>,
) -> Option<Key> {
    let texture = item.textures.get(variation)?;
    if item.reserved_drawable
        || item.reserved_textures.contains(&variation)
        || item.texture_gaps.contains(&variation)
        || texture.is_empty()
    {
        return None;
    }
    let mut hash = |path: &'a str| {
        *hashes
            .entry(path)
            .or_insert_with(|| super::digest(path).ok())
    };
    Some((
        item.gender.clone(),
        item.slot.clone(),
        hash(&item.model)?,
        hash(texture)?,
    ))
}

// Collapse identical references once. Repeated models and textures should
// never cause another file read for each matching garment.
#[derive(Default)]
struct Evidence {
    values: Option<Values>,
    incompatible: bool,
    conflict: bool,
}

pub(crate) fn compare(items: &[Item], reference: &[Item]) -> Result<Plan> {
    let mut result = Plan::default();
    let mut hashes = HashMap::new();
    let mut evidence = HashMap::<_, Evidence>::new();
    for source in reference {
        for (&variation, xml) in &source.shop_entries {
            crate::progress::checkpoint()?;
            if let Some(key) = fingerprint(source, variation, &mut hashes) {
                let entry = evidence.entry(key).or_default();
                match shop_values(xml, &source.slot) {
                    Ok(values) => {
                        if entry.values.as_ref().is_some_and(|old| old != &values) {
                            entry.conflict = true;
                        }
                        entry.values = Some(values);
                    }
                    Err(_) => entry.incompatible = true,
                }
            }
        }
    }
    for (index, item) in items.iter().enumerate().filter(|(_, item)| eligible(item)) {
        let before = result.changes.len();
        for (variation, texture) in item.textures.iter().enumerate() {
            crate::progress::checkpoint()?;
            if texture.is_empty()
                || item.reserved_textures.contains(&variation)
                || item.texture_gaps.contains(&variation)
            {
                continue;
            }
            let Some(key) = fingerprint(item, variation, &mut hashes) else {
                result.missing += 1;
                continue;
            };
            let Some(entry) = evidence.get(&key) else {
                result.missing += 1;
                continue;
            };
            if entry.conflict {
                result.conflicts += 1;
                continue;
            }
            let Some(values) = entry.values.as_ref().filter(|_| !entry.incompatible) else {
                result.missing += 1;
                result.warnings.push(format!(
                    "Unsupported shop evidence for item {} variation {}",
                    index + 1,
                    variation + 1
                ));
                continue;
            };
            if *values == Values::default() {
                result.missing += 1;
                continue;
            }
            match propose(item, variation, values) {
                Ok(Some((proposed, after))) => result.changes.push(Change {
                    item: index,
                    variation,
                    proposed,
                    before: item.shop_entries.get(&variation).cloned(),
                    after,
                    key,
                }),
                Ok(None) => {}
                Err(error) => result.warnings.push(format!(
                    "Skipped shop entry for item {} variation {}. {error}",
                    index + 1,
                    variation + 1
                )),
            }
        }
        result.matched += usize::from(result.changes.len() != before);
    }
    Ok(result)
}

fn field<'a, 'i>(root: Node<'a, 'i>, name: &str) -> Result<Option<Node<'a, 'i>>> {
    let mut fields = root.children().filter(|node| node.has_tag_name(name));
    let value = fields.next();
    ensure!(fields.next().is_none(), "Duplicate shop {name}");
    Ok(value)
}

fn plain_text<'a>(node: Node<'a, '_>) -> Result<&'a str> {
    ensure!(
        node.attributes().len() == 0 && node.children().all(|n| n.is_text()),
        "Unsupported shop {}",
        node.tag_name().name()
    );
    Ok(node.text().unwrap_or_default().trim())
}

fn shop_values(xml: &str, slot: &str) -> Result<Values> {
    let doc = Document::parse(xml)?;
    let root = doc.root_element();
    ensure!(root.has_tag_name("Item"), "Expected shop item");
    let (category, prefix, global, local) = if slot.starts_with("p_") {
        ("eAnchorPoint", "ANCHOR_", "propIndex", "localPropIndex")
    } else {
        (
            "eCompType",
            "PV_COMP_",
            "drawableIndex",
            "localDrawableIndex",
        )
    };
    let code = plain_text(field(root, category)?.context("Missing shop category")?)?
        .strip_prefix(prefix)
        .context("Invalid shop category")?;
    let code = match (category, code) {
        ("eAnchorPoint", "LEFT_WRIST") => "LWRIST",
        ("eAnchorPoint", "RIGHT_WRIST") => "RWRIST",
        _ => code,
    };
    let expected = slot.strip_prefix("p_").unwrap_or(slot);
    ensure!(
        code.eq_ignore_ascii_case(expected),
        "Shop category mismatch"
    );
    for name in [global, local, "textureIndex"] {
        field(root, name)?
            .and_then(|node| node.attribute("value"))
            .context("Missing shop index")?
            .parse::<u32>()?;
    }
    let store = field(root, "eShopEnum")?
        .map(plain_text)
        .transpose()?
        .filter(|key| !key.is_empty() && *key != "CLO_SHOP_NONE")
        .map(str::to_owned);
    let price = if let Some(cost) = field(root, "cost")? {
        ensure!(
            cost.attributes().len() == 1
                && cost
                    .children()
                    .all(|n| n.is_text() && n.text().unwrap_or_default().trim().is_empty()),
            "Unsupported shop cost"
        );
        let price = cost
            .attribute("value")
            .context("Invalid shop cost")?
            .parse::<u32>()?;
        (price != 0).then_some(price)
    } else {
        None
    };
    let mut restrictions = Vec::new();
    if let Some(tags) = field(root, "restrictionTags")? {
        ensure!(tags.attributes().len() == 0, "Unsupported restriction list");
        for tag in tags.children() {
            if tag.is_text() && tag.text().unwrap_or_default().trim().is_empty() {
                continue;
            }
            ensure!(tag.has_tag_name("Item"), "Unsupported restriction entry");
            let name = plain_text(tag)?;
            ensure!(pack::shop::valid_tag(name), "Invalid restriction tag");
            restrictions.push(name.to_owned());
        }
        restrictions.sort_unstable();
        restrictions.dedup();
    }
    Ok(Values {
        store,
        price,
        restrictions,
    })
}

fn propose(item: &Item, variation: usize, source: &Values) -> Result<Option<(Values, String)>> {
    let existing = item.shop_entries.get(&variation);
    let current = existing
        .map(|xml| shop_values(xml, &item.slot))
        .transpose()?
        .unwrap_or_default();
    let proposed = Values {
        store: current
            .store
            .is_none()
            .then(|| source.store.clone())
            .flatten(),
        price: current.price.is_none().then_some(source.price).flatten(),
        restrictions: if current.restrictions.is_empty() {
            source.restrictions.clone()
        } else {
            Vec::new()
        },
    };
    if proposed == Values::default() {
        return Ok(None);
    }
    let mut xml = if let Some(existing) = existing {
        existing.clone()
    } else {
        let mut template = Item {
            slot: item.slot.clone(),
            textures: vec![String::new(); variation + 1],
            ..Default::default()
        };
        template.set_shop_price(variation, 0)?;
        template
            .shop_entries
            .remove(&variation)
            .context("Missing generated shop entry")?
    };
    let doc = Document::parse(&xml)?;
    let root = doc.root_element();
    let mut edits = Vec::new();
    let mut insert = String::new();
    let mut put = |name, replacement: String| -> Result<()> {
        if let Some(node) = field(root, name)? {
            edits.push((node.range(), replacement));
        } else {
            insert.push_str(&replacement);
        }
        Ok(())
    };
    if let Some(store) = &proposed.store {
        ensure!(
            pack::shop::STORES
                .iter()
                .any(|entry| entry.1 == store.as_str()),
            "Unknown GTA store"
        );
        put("eShopEnum", format!("<eShopEnum>{store}</eShopEnum>"))?;
    }
    if let Some(price) = proposed.price {
        ensure!(price <= i32::MAX as u32, "Unsupported shop price");
        put("cost", format!(r#"<cost value="{price}"/>"#))?;
    }
    if !proposed.restrictions.is_empty() {
        let mut field = String::from("<restrictionTags>");
        for tag in &proposed.restrictions {
            field.push_str(&format!("<Item>{tag}</Item>"));
        }
        field.push_str("</restrictionTags>");
        put("restrictionTags", field)?;
    }
    if !insert.is_empty() {
        let range = root.range();
        let end = range.start + xml[range].rfind("</").context("Missing shop closing tag")?;
        edits.push((end..end, insert));
    }
    drop(doc);
    edits.sort_unstable_by_key(|(range, _)| range.start);
    for (range, replacement) in edits.into_iter().rev() {
        xml.replace_range(range, &replacement);
    }
    Ok(Some((proposed, xml)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn garment(folder: &Path, name: &str, texture: &[u8]) -> Result<Item> {
        let model = folder.join(format!("{name}.ydd"));
        let ytd = folder.join(format!("{name}.ytd"));
        fs::write(&model, b"drawable")?;
        fs::write(&ytd, texture)?;
        Ok(Item {
            model: model.to_string_lossy().into_owned(),
            textures: vec![ytd.to_string_lossy().into_owned()],
            gender: "female".into(),
            slot: "jbib".into(),
            durty_origin: Some(Box::new(crate::dct::Origin {
                creator: None,
                model: name.into(),
                drawable: 0,
                slot: "jbib".into(),
                gender: "female".into(),
                textures: Vec::new(),
                changed_at_import: Vec::new(),
            })),
            ..Default::default()
        })
    }

    #[test]
    fn missing_first_texture_preserves_second_shop_price() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut item = garment(dir.path(), "target", b"")?;
        item.suffix = "u".into();
        let png = dir.path().join("color.png");
        image::RgbaImage::from_pixel(8, 8, image::Rgba([80, 40, 20, 255])).save(&png)?;
        fs::remove_file(&item.textures[0])?;
        crate::texture::write_clothing_ytd(&png, "color", Path::new(&item.textures[0]))?;
        let mut source = item.clone();
        source.textures.push(item.textures[0].clone());
        source.set_shop_price(0, 111)?;
        source.set_shop_price(1, 222)?;
        let resource = pack::export(dir.path(), "colors", true, &[source])?;
        let first = walkdir::WalkDir::new(&resource)
            .into_iter()
            .filter_map(Result::ok)
            .find(|e| e.file_name().to_string_lossy().contains("_diff_000_a_"))
            .context("missing exported variation A")?;
        fs::remove_file(first.path())?;
        let result = plan(&[item], &resource)?;
        assert_eq!(result.changes.len(), 1, "{:?}", result.warnings);
        assert_eq!(result.changes[0].proposed.price, Some(222));
        Ok(())
    }

    #[test]
    fn recovers_missing_fields_and_preserves_other_xml() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut target = garment(dir.path(), "target", b"texture")?;
        target.set_shop_price(0, 42)?;
        let xml = target.shop_entries.get_mut(&0).unwrap();
        *xml = xml
            .replace("<eShopEnum>CLO_SHOP_NONE</eShopEnum>", "")
            .replace(
                "<textLabel/>",
                "<textLabel>KEEP_ME</textLabel><!-- keep -->",
            );
        let before = xml.clone();
        let mut source = garment(dir.path(), "reference", b"texture")?;
        source.set_shop_price(0, 100)?;
        source.set_store(0, "CLO_SHOP_HIGH")?;
        source.set_restrictions(0, &["HAT".into()])?;

        let mut wrong = garment(dir.path(), "wrong", b"different texture")?;
        wrong.set_store(0, "CLO_SHOP_LOW")?;
        let plan = compare(std::slice::from_ref(&target), &[source, wrong])?;
        assert_eq!((plan.matched, plan.conflicts, plan.missing), (1, 0, 0));
        let json = serde_json::to_value(&plan)?;
        assert_eq!(
            json["changes"][0],
            serde_json::json!({
                "item": 0, "variation": 0, "store": "CLO_SHOP_HIGH", "restrictions": ["HAT"]
            })
        );
        plan.apply(std::slice::from_mut(&mut target))?;
        assert_eq!(
            target.shop_entries[&0],
            before
                .replace(
                    "<restrictionTags/>",
                    "<restrictionTags><Item>HAT</Item></restrictionTags>"
                )
                .strip_suffix("</Item>")
                .unwrap()
                .to_owned()
                + "<eShopEnum>CLO_SHOP_HIGH</eShopEnum></Item>"
        );
        Ok(())
    }

    #[test]
    fn exact_duplicates_require_consensus_and_stale_apply_is_atomic() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let first = garment(dir.path(), "first", b"texture")?;
        let second = garment(dir.path(), "second", b"texture")?;
        let mut source = garment(dir.path(), "source", b"texture")?;
        source.set_shop_price(0, 10)?;
        let mut dissent = source.clone();
        dissent.set_shop_price(0, 0)?;
        let mut items = vec![first, second];
        assert_eq!(compare(&items, &[source.clone(), dissent])?.conflicts, 2);
        let plan = compare(&items, &[source])?;
        assert_eq!(plan.matched, 2);
        items[1].reserved_drawable = true;
        let before = items.clone();
        assert!(plan.apply(&mut items).is_err());
        assert_eq!(items, before);
        Ok(())
    }
    #[test]
    fn selected_changes_validate_only_included_rows() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut items = vec![
            garment(dir.path(), "first", b"texture")?,
            garment(dir.path(), "second", b"texture")?,
        ];
        let mut source = garment(dir.path(), "source", b"texture")?;
        source.set_shop_price(0, 10)?;
        let plan = compare(&items, &[source])?;
        items[1].reserved_drawable = true;
        let before = items.clone();
        assert!(plan.apply_selected(&mut items, &[true]).is_err());
        assert!(plan.apply_selected(&mut items, &[false, false]).is_err());
        assert!(plan.apply_selected(&mut items, &[true, true]).is_err());
        assert_eq!(items, before);
        assert_eq!(plan.apply_selected(&mut items, &[true, false])?, 1);
        assert!(items[0].shop_entries.contains_key(&0));
        assert_eq!(items[1], before[1]);
        Ok(())
    }
}
