use crate::pack::{Item, SLOTS, conditional_switches};
use anyhow::{Context, Result, ensure};
use roxmltree::{Document, Node};
use std::collections::BTreeMap;

fn field<'a, 'b>(node: Node<'a, 'b>, name: &str) -> Result<Option<Node<'a, 'b>>> {
    let mut fields = node.children().filter(|n| n.has_tag_name(name));
    let first = fields.next();
    ensure!(
        fields.next().is_none(),
        "Duplicate {name} in alternate variations"
    );
    Ok(first)
}
fn number(node: Node<'_, '_>, name: &str) -> Result<u8> {
    field(node, name)?
        .and_then(|n| n.attribute("value"))
        .with_context(|| format!("Missing {name} value"))?
        .parse()
        .with_context(|| format!("Invalid {name}"))
}

fn resolve(
    node: Node<'_, '_>,
    ped: &str,
    lookup: &super::Drawables,
    warnings: &mut Vec<String>,
) -> Result<Option<usize>> {
    let component = number(node, "component")?;
    ensure!(component < 12, "Invalid component {component}");
    let slot = SLOTS[usize::from(component)];
    let index = number(node, "index")?;
    let collection = field(node, "dlcNameHash")?
        .and_then(|n| n.text())
        .unwrap_or_default()
        .trim();
    match lookup.lookup(ped, collection, slot, u32::from(index)) {
        Ok(i) => Ok(Some(i)),
        Err(e) => {
            warnings.push(format!(
                "Skipped alternate reference {ped} / {collection} / {slot} {index}: {e}"
            ));
            Ok(None)
        }
    }
}

#[cfg(test)]
pub(super) fn apply(
    doc: &Document<'_>,
    items: &mut [Item],
    warnings: &mut Vec<String>,
) -> Result<usize> {
    let lookup = super::Drawables::new(items);
    indexed(doc, items, &lookup, warnings)
}
pub(super) fn indexed(
    doc: &Document<'_>,
    items: &mut [Item],
    lookup: &super::Drawables,
    warnings: &mut Vec<String>,
) -> Result<usize> {
    let root = doc.root_element();
    ensure!(
        root.has_tag_name("CAlternateVariations"),
        "Expected CAlternateVariations"
    );
    let peds = field(root, "peds")?.context("Missing alternate variation peds")?;
    let mut rules: BTreeMap<_, _> = conditional_switches(items)?
        .into_iter()
        .map(|r| ((r.source, r.target), r.alternate))
        .collect();
    let mut pending = Vec::new();
    for entry in peds.children().filter(|n| n.has_tag_name("Item")) {
        let ped = field(entry, "name")?
            .and_then(|n| n.text())
            .context("Missing alternate ped name")?
            .trim()
            .to_ascii_lowercase();
        let switches = field(entry, "switches")?.context("Missing switches")?;
        for switch in switches.children().filter(|n| n.has_tag_name("Item")) {
            let Some(target) = resolve(switch, &ped, lookup, warnings)? else {
                continue;
            };
            let alt = number(switch, "alt")?;
            let triggers = field(switch, "sourceAssets")?.context("Missing alternate sources")?;
            for trigger in triggers.children().filter(|n| n.has_tag_name("Item")) {
                let Some(source) = resolve(trigger, &ped, lookup, warnings)? else {
                    continue;
                };
                if let Some(existing) = rules.insert((source, target), alt) {
                    ensure!(
                        existing == alt,
                        "Conflicting alternate switches for {ped} from item {source} to {target}"
                    );
                } else {
                    pending.push((source, target, alt));
                }
            }
        }
    }
    // Existing and duplicate pairs were checked in rules above.
    crate::pack::conditional::append_recovered(items, &pending)?;
    Ok(pending.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn imports_cross_collection_trigger_and_reports_external_reference() -> Result<()> {
        let dir = tempfile::tempdir()?;
        for name in [
            "base^uppr_000_u",
            "other^jbib_001_u",
            "other^jbib_001_u_1",
            "other^jbib_001_u_2",
        ] {
            std::fs::write(
                dir.path().join(format!("mp_m_freemode_01_{name}.ydd")),
                b"model",
            )?;
        }
        let (mut items, _) = crate::pack::scan_paths(&[dir.path().to_owned()], "male")?;
        let xml = r#"<CAlternateVariations><peds><Item><name>mp_m_freemode_01</name><switches>
        <Item><dlcNameHash>other</dlcNameHash><component value="11"/><index value="1"/><alt value="2"/><sourceAssets>
        <Item><dlcNameHash>absent</dlcNameHash><component value="3"/><index value="0"/></Item>
        <Item><dlcNameHash>base</dlcNameHash><component value="3"/><index value="0"/></Item>
        </sourceAssets></Item></switches></Item></peds></CAlternateVariations>"#;
        let doc = Document::parse(xml)?;
        let mut warnings = Vec::new();
        assert_eq!(apply(&doc, &mut items, &mut warnings)?, 1, "{warnings:?}");
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("absent"));
        let rules = conditional_switches(&items)?;
        assert_eq!(items[rules[0].source].slot, "uppr");
        assert_eq!(items[rules[0].target].slot, "jbib");
        assert_eq!(rules[0].alternate, 2);
        assert_eq!(apply(&doc, &mut items, &mut warnings)?, 0);
        let conflict = xml.replace("alt value=\"2\"", "alt value=\"1\"");
        assert!(apply(&Document::parse(&conflict)?, &mut items, &mut warnings).is_err());
        assert_eq!(conditional_switches(&items)?, rules);
        Ok(())
    }
}
