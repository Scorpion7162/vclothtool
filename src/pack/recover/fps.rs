use super::{Drawables, Item};
use anyhow::{Context, Result, ensure};
use roxmltree::{Document, Node};
fn field<'a, 'b>(node: Node<'a, 'b>, name: &str) -> Result<Node<'a, 'b>> {
    let mut nodes = node.children().filter(|n| n.has_tag_name(name));
    let value = nodes.next().with_context(|| format!("Missing {name}"))?;
    ensure!(nodes.next().is_none(), "Duplicate {name}");
    Ok(value)
}
fn resolve(node: Node<'_, '_>, items: &[Item], lookup: &Drawables) -> Result<(usize, u8)> {
    ensure!(node.has_tag_name("Item"), "Unexpected alternate entry");
    let asset = field(node, "assetName")?
        .text()
        .context("Missing assetName")?
        .trim()
        .to_ascii_lowercase();
    let (prefix, model) = asset
        .rsplit_once('/')
        .context("Invalid alternate assetName")?;
    let (stem, suffix) = if model.starts_with("p_") {
        (model, None)
    } else {
        let (stem, suffix) = model.rsplit_once('_').context("Missing alternate suffix")?;
        ensure!(matches!(suffix, "u" | "r"), "Invalid alternate suffix");
        (stem, Some(suffix))
    };
    let (slot, index) = stem
        .rsplit_once('_')
        .context("Invalid alternate drawable")?;
    let index = index
        .parse::<u32>()
        .context("Invalid alternate drawable index")?;
    let row = lookup
        .0
        .get(&(prefix.to_owned(), slot.to_owned(), index))
        .context("Missing drawable")?
        .context("Ambiguous drawable")?;
    if let Some(suffix) = suffix {
        ensure!(
            items[row].suffix.eq_ignore_ascii_case(suffix),
            "Drawable suffix differs"
        );
    }
    let value = field(node, "alternate")?
        .attribute("value")
        .context("Missing alternate value")?
        .parse::<u8>()
        .context("Invalid alternate value")?;
    ensure!(
        value != 0 && usize::from(value) <= items[row].alternates.len(),
        "Alternate {value} unavailable"
    );
    ensure!(
        items[row]
            .first_person_alt
            .is_none_or(|old| old == 0 || old == value),
        "Conflicting assignment"
    );
    Ok((row, value))
}

pub(super) fn restore(
    doc: &Document<'_>,
    items: &mut [Item],
    lookup: &Drawables,
    warnings: &mut Vec<String>,
) -> Result<()> {
    let mut skipped = 0;
    let mut first = None;
    for node in field(doc.root_element(), "alternates")?
        .children()
        .filter(Node::is_element)
    {
        match resolve(node, items, lookup) {
            Ok((row, value)) => items[row].first_person_alt = Some(value),
            Err(error) => {
                skipped += 1;
                first.get_or_insert_with(|| {
                    let name = field(node, "assetName")
                        .ok()
                        .and_then(|n| n.text())
                        .unwrap_or("unknown");
                    format!("{name} ({error})")
                });
            }
        }
    }
    if let Some(example) = first {
        warnings.push(format!(
            "Skipped {skipped} first-person assignments. {example}"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn xml(index: u32, value: u8) -> String {
        format!(
            "<FirstPersonAlternateData><alternates><Item><assetName>mp_m_freemode_01_demo/task_{index:03}_u</assetName><alternate value=\"{value}\" /></Item></alternates></FirstPersonAlternateData>"
        )
    }
    fn items() -> Vec<Item> {
        (0..3)
            .map(|index| Item {
                model: format!("mp_m_freemode_01_demo^task_{index:03}_u.ydd"),
                slot: "task".into(),
                suffix: "u".into(),
                first_person_alt: Some(0),
                index,
                alternates: vec!["alt.ydd".into(); 2],
                ..Default::default()
            })
            .collect()
    }
    #[test]
    fn combines_registrations_and_disables_unlisted() -> Result<()> {
        let mut items = items();
        let lookup = Drawables::new(&items);
        let mut warnings = Vec::new();
        for (index, value) in [(0, 2), (1, 1)] {
            restore(
                &Document::parse(&xml(index, value))?,
                &mut items,
                &lookup,
                &mut warnings,
            )?;
        }
        assert!(warnings.is_empty());
        assert_eq!(
            items.iter().map(|i| i.first_person_alt).collect::<Vec<_>>(),
            vec![Some(2), Some(1), Some(0)]
        );
        Ok(())
    }
    #[test]
    fn partial_and_conflicting_entries_preserve_valid_choices() -> Result<()> {
        let mut items = items();
        let lookup = Drawables::new(&items);
        let mut warnings = Vec::new();
        let rows = [(0, 2), (30, 1), (1, 3), (0, 1), (2, 1)]
            .map(|(index, value)| {
                let xml = xml(index, value);
                xml.split_once("<alternates>")
                    .unwrap()
                    .1
                    .split_once("</alternates>")
                    .unwrap()
                    .0
                    .to_owned()
            })
            .join("");
        let data = format!(
            "<FirstPersonAlternateData><alternates>{rows}</alternates></FirstPersonAlternateData>"
        );
        restore(&Document::parse(&data)?, &mut items, &lookup, &mut warnings)?;
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("Skipped 3") && warnings[0].contains("task_030"));
        assert_eq!(
            items
                .iter()
                .map(Item::first_person_index)
                .collect::<Vec<_>>(),
            [2, 0, 1]
        );
        Ok(())
    }
}
