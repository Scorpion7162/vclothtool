use super::*;
use crate::tattoo::{Design, TattooSpec, TattooZone};
use crate::texture::TextureEditor;
use roxmltree::Node;

fn field<'a>(node: Node<'a, '_>, key: &str) -> Result<&'a str> {
    node.children()
        .find(|c| c.has_tag_name(key))
        .and_then(|n| n.text())
        .map(str::trim)
        .with_context(|| format!("Missing {key}"))
}
fn attr<'a>(node: Node<'a, '_>, key: &str, a: &str) -> Result<&'a str> {
    node.children()
        .find(|c| c.has_tag_name(key))
        .and_then(|n| n.attribute(a))
        .with_context(|| format!("Missing {key}.{a}"))
}
pub(super) struct ShopEntry {
    cost: u32,
    id: Option<u32>,
    facing: Option<String>,
    group: Option<String>,
}
pub(super) type Prices = HashMap<(String, String), ShopEntry>;
pub(super) fn shop(doc: &Document<'_>, prices: &mut Prices) -> Result<()> {
    // A skipped document must leave prices from earlier registrations intact.
    let mut entries = Vec::new();
    for row in doc.descendants().filter(|n| {
        n.has_tag_name("Item")
            && n.parent()
                .is_some_and(|p| p.has_tag_name("TattooShopItems"))
    }) {
        entries.push((
            (
                field(row, "collection")?.to_ascii_lowercase(),
                field(row, "preset")?.to_ascii_lowercase(),
            ),
            ShopEntry {
                cost: attr(row, "cost", "value")?.parse()?,
                facing: field(row, "eFacing").ok().map(str::to_owned),
                group: row
                    .children()
                    .find(|n| n.has_tag_name("updateGroup"))
                    .map(|n| n.text().unwrap_or("").trim().to_owned()),
                id: attr(row, "id", "value").ok().map(str::parse).transpose()?,
            },
        ));
    }
    prices.extend(entries);
    Ok(())
}

#[test]
fn bad_shop_row_discards_new_and_overwritten_prices() -> Result<()> {
    let mut prices = Prices::new();
    let original = Document::parse(
        r#"<TattooShopItems>
            <Item><collection>Ink</collection><preset>Rose</preset><cost value="40"/><id value="7"/></Item>
        </TattooShopItems>"#,
    )?;
    shop(&original, &mut prices)?;
    let invalid = Document::parse(
        r#"<TattooShopItems>
            <Item><collection>ink</collection><preset>rose</preset><cost value="90"/></Item>
            <Item><collection>ink</collection><preset>sun</preset><cost value="50"/></Item>
            <Item><collection>ink</collection><preset>moon</preset><cost value="invalid"/></Item>
        </TattooShopItems>"#,
    )?;
    assert!(shop(&invalid, &mut prices).is_err());
    assert_eq!(prices.len(), 1);
    let rose = &prices[&("ink".into(), "rose".into())];
    assert_eq!((rose.cost, rose.id), (40, Some(7)));
    Ok(())
}

fn design(
    row: Node<'_, '_>,
    files: &Dictionaries,
    dir: &Path,
    price: Option<&ShopEntry>,
    collection: &str,
) -> Result<Design> {
    let name = field(row, "nameHash")?.to_owned();
    let dict = format!("{}.ytd", field(row, "txdHash")?.to_ascii_lowercase());
    let file = files
        .get(&dict)
        .with_context(|| format!("Missing {dict}"))?
        .as_ref()
        .with_context(|| format!("Ambiguous {dict}"))?;
    let texture = field(row, "txtHash")?;
    let entry = crate::tattoo::texture_entry(&TextureEditor::entries(file)?, texture)?;
    let pair = |key| -> Result<[f32; 2]> {
        Ok([attr(row, key, "x")?.parse()?, attr(row, key, "y")?.parse()?])
    };
    let zone = field(row, "zone")?;
    let badge = field(row, "type")? == "TYPE_BADGE";
    let price = price.filter(|_| !badge);
    let spec = TattooSpec {
        dictionary: dict
            .strip_suffix(".ytd")
            .filter(|stem| {
                !stem.eq_ignore_ascii_case(&name) && crate::pack::validate_name(stem).is_ok()
            })
            .map(str::to_owned),
        badge,
        name,
        zone: TattooZone::ALL
            .into_iter()
            .find(|z| z.game_name() == zone)
            .context("Unsupported tattoo zone")?,
        female: match field(row, "gender")? {
            "GENDER_FEMALE" => true,
            "GENDER_MALE" => false,
            _ => anyhow::bail!("Unsupported tattoo gender"),
        },
        uses_tint_color: match row.children().find(|n| n.has_tag_name("usesTintColor")) {
            None => false,
            Some(node) => match node
                .attribute("value")
                .or_else(|| node.text())
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
                .as_str()
            {
                "true" | "1" => true,
                "false" | "0" => false,
                _ => anyhow::bail!("Invalid usesTintColor"),
            },
        },
        position: pair("uvPos")?,
        scale: pair("scale")?,
        rotation: attr(row, "rotation", "value")?.parse()?,
        shop: price.is_some(),
        cost: price.map_or(0, |p| p.cost),
        collection: Some(collection.to_owned()),
        shop_id: price.and_then(|p| p.id),
        facing: price.and_then(|p| p.facing.clone()),
        update_group: price.and_then(|p| p.group.clone()),
        ..Default::default()
    };
    let path = dir.join(format!("{}.png", uuid::Uuid::new_v4()));
    TextureEditor::open_entry(file, entry)?
        .original()
        .save(&path)?;
    let d = Design {
        spec,
        png: path.to_str().context("Invalid artwork path")?.into(),
        template: file.to_str().context("Invalid template path")?.into(),
        entry,
    };
    crate::tattoo::validate(&d)?;
    Ok(d)
}
pub(super) fn overlays(
    doc: &Document<'_>,
    path: &Path,
    files: &Dictionaries,
    prices: &Prices,
    target: &mut Artwork<'_>,
    warnings: &mut Vec<String>,
) -> Result<()> {
    let original = field(doc.root_element(), "nameHash").or_else(|_| {
        path.file_stem()
            .and_then(|s| s.to_str())
            .context("Missing collection name")
    })?;
    let collection = original.to_ascii_lowercase();
    let presets = doc
        .root_element()
        .children()
        .find(|n| n.has_tag_name("presets"))
        .context("Missing tattoo presets")?;
    for row in presets.children().filter(|n| n.has_tag_name("Item")) {
        crate::progress::checkpoint()?;
        match field(row, "type") {
            Ok("TYPE_TATTOO" | "TYPE_BADGE") => {}
            Ok(kind) if target.tattoos_only && kind.starts_with("TYPE_") => continue,
            _ => {
                warnings.push(format!("Skipped unsupported decoration in {collection}"));
                continue;
            }
        }
        let name = field(row, "nameHash").unwrap_or("").to_ascii_lowercase();
        let price = prices.get(&(collection.clone(), name.clone()));
        if target.designs.iter().any(|d| {
            d.spec.name.eq_ignore_ascii_case(&name)
                && d.spec.collection_name().eq_ignore_ascii_case(&collection)
        }) {
            warnings.push(format!("Skipped duplicate tattoo {name}"));
            continue;
        }
        match design(row, files, target.dir, price, original) {
            Ok(d) => target.designs.push(d),
            Err(e) => warnings.push(format!("Skipped tattoo {name}: {e:#}")),
        }
    }
    Ok(())
}
