use super::{Item, SLOTS};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use uuid::Uuid;

const ID: &str = "conditional-id:";
const TRIGGER: &str = "conditional-on:";

fn tag_ids<'a>(item: &'a Item, prefix: &'static str) -> impl Iterator<Item = Result<Uuid>> + 'a {
    item.tags.iter().filter_map(move |tag| {
        tag.strip_prefix(prefix).map(|value| {
            Uuid::parse_str(value).with_context(|| format!("Invalid conditional tag {tag}"))
        })
    })
}

fn identity(item: &Item) -> Result<Option<Uuid>> {
    let mut ids = tag_ids(item, ID);
    let id = ids.next().transpose()?;
    ensure!(
        ids.next().is_none(),
        "Multiple conditional IDs on {}",
        item.model
    );
    Ok(id)
}

#[derive(Debug, Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub struct ConditionalSwitch {
    pub source: usize,
    pub target: usize,
    pub alternate: u8,
}

fn parse_trigger(tag: &str) -> Result<Option<(Uuid, u8)>> {
    let Some(value) = tag.strip_prefix(TRIGGER) else {
        return Ok(None);
    };
    let (id, alternate) = if let Some((id, alternate)) = value.split_once(':') {
        let alternate = alternate
            .parse::<u8>()
            .with_context(|| format!("Invalid conditional alternate in {tag}"))?;
        ensure!(alternate != 0, "Conditional alternate must be at least 1");
        (id, alternate)
    } else {
        (value, 1)
    };
    let id = Uuid::parse_str(id).with_context(|| format!("Invalid conditional tag {tag}"))?;
    Ok(Some((id, alternate)))
}

fn trigger_tag(id: Uuid, alternate: u8) -> String {
    if alternate == 1 {
        format!("{TRIGGER}{id}")
    } else {
        format!("{TRIGGER}{id}:{alternate}")
    }
}

/// Split targets already inherit all incoming tags. Give each new source
/// its own identity and extend every target with the equivalent triggers.
pub(crate) fn split_links(items: &[Item], added: &mut [Item]) -> Result<Vec<(usize, String)>> {
    let rules = conditional_switches(items)?;
    let mut copies = BTreeMap::<Uuid, Vec<Uuid>>::new();
    for part in added.iter_mut() {
        if let Some(id) = identity(part)? {
            let fresh = Uuid::new_v4();
            copies.entry(id).or_default().push(fresh);
            part.tags.retain(|tag| !tag.starts_with(ID));
            part.tags.push(format!("{ID}{fresh}"));
        }
    }
    let mut updates = Vec::new();
    if copies.is_empty() {
        return Ok(updates);
    }
    for rule in rules {
        let id = identity(&items[rule.source])?.context("Missing switch identity")?;
        if let Some(ids) = copies.get(&id) {
            updates.extend(
                ids.iter()
                    .map(|&new| (rule.target, trigger_tag(new, rule.alternate))),
            );
        }
    }
    for part in added {
        let triggers = references(part).collect::<BTreeSet<_>>();
        for (id, alternate) in triggers {
            if let Some(ids) = copies.get(&id) {
                part.tags
                    .extend(ids.iter().map(|&new| trigger_tag(new, alternate)));
            }
        }
    }
    Ok(updates)
}

/// A project and its revisions can contain identical trigger IDs.
pub(crate) fn isolate_links(items: &mut [Item]) -> Result<()> {
    conditional_switches(items)?;
    let mut ids = BTreeMap::new();
    for item in items.iter() {
        if let Some(id) = identity(item)? {
            ids.insert(id, Uuid::new_v4());
        }
    }
    for tag in items.iter_mut().flat_map(|i| &mut i.tags) {
        if let Some(value) = tag.strip_prefix(ID) {
            *tag = format!("{ID}{}", ids[&Uuid::parse_str(value)?]);
        } else if let Some((id, n)) = parse_trigger(tag)? {
            *tag = trigger_tag(ids[&id], n);
        }
    }
    Ok(())
}

fn references(item: &Item) -> impl Iterator<Item = (Uuid, u8)> + '_ {
    item.tags
        .iter()
        .filter_map(|tag| parse_trigger(tag).ok().flatten())
}

fn prune_orphan_ids(items: &mut [Item], mut candidates: BTreeSet<Uuid>) {
    if candidates.is_empty() {
        return;
    }
    for (id, _) in items.iter().flat_map(references) {
        candidates.remove(&id);
        if candidates.is_empty() {
            return;
        }
    }
    for item in items {
        item.tags.retain(|tag| {
            tag.strip_prefix(ID)
                .and_then(|value| Uuid::parse_str(value).ok())
                .is_none_or(|id| !candidates.contains(&id))
        });
    }
}

pub fn remove_alternate(items: &mut [Item], target: usize, alternate: u8) -> Result<String> {
    let switched = items.get_mut(target).context("Select a target garment")?;
    let index = usize::from(alternate)
        .checked_sub(1)
        .context("Select an alternate")?;
    ensure!(
        index < switched.alternates.len(),
        "Alternate {alternate} is unavailable"
    );
    let mut orphaned = BTreeSet::new();
    let mut tags = Vec::with_capacity(switched.tags.len());
    for tag in &switched.tags {
        match parse_trigger(tag)? {
            Some((id, number)) if number == alternate => {
                orphaned.insert(id);
            }
            Some((id, number)) if number > alternate => tags.push(trigger_tag(id, number - 1)),
            _ => tags.push(tag.clone()),
        }
    }
    switched.tags = tags;
    if let Some(selected) = switched.first_person_alt.as_mut() {
        if *selected == alternate {
            *selected = 0;
        } else if *selected > alternate {
            *selected -= 1;
        }
    }
    let path = switched.alternates.remove(index);
    fn compact<T>(map: &mut BTreeMap<usize, T>, index: usize) {
        *map = std::mem::take(map)
            .into_iter()
            .filter(|(n, _)| *n != index)
            .map(|(n, settings)| (if n > index { n - 1 } else { n }, settings))
            .collect();
    }
    compact(&mut switched.build_alternate_encoding, index);
    compact(&mut switched.build_alternate_limits, index);
    prune_orphan_ids(items, orphaned);
    Ok(path)
}

fn prune_triggers(items: &mut [Item], mut outgoing: HashSet<Uuid>) {
    if outgoing.is_empty() {
        return;
    }
    // Removing a duplicate ID must preserve links to the surviving garment.
    for id in items
        .iter()
        .flat_map(|item| tag_ids(item, ID))
        .filter_map(Result::ok)
    {
        outgoing.remove(&id);
        if outgoing.is_empty() {
            return;
        }
    }
    for item in items {
        item.tags.retain(|tag| {
            parse_trigger(tag)
                .ok()
                .flatten()
                .is_none_or(|(id, _)| !outgoing.contains(&id))
        });
    }
}

fn removed_links(removed: impl Iterator<Item = Item>) -> (HashSet<Uuid>, BTreeSet<Uuid>) {
    let mut outgoing = HashSet::new();
    let mut orphaned = BTreeSet::new();
    for old in removed {
        outgoing.extend(tag_ids(&old, ID).filter_map(Result::ok));
        orphaned.extend(references(&old).map(|(id, _)| id));
    }
    (outgoing, orphaned)
}

pub(crate) fn reserve_batch(items: &mut [Item], changes: Vec<(usize, Item)>) {
    let (outgoing, orphaned) = removed_links(
        changes
            .into_iter()
            .map(|(idx, blank)| std::mem::replace(&mut items[idx], blank)),
    );
    prune_triggers(items, outgoing);
    prune_orphan_ids(items, orphaned);
}

pub(crate) fn remove_conditional_items(items: &mut Vec<Item>, rows: &BTreeSet<usize>) {
    let mut selected = rows.iter().copied().peekable();
    let mut index = 0;
    let (outgoing, orphaned) = removed_links(items.extract_if(.., |_| {
        let remove = selected.next_if_eq(&index).is_some();
        index += 1;
        remove
    }));
    prune_triggers(items, outgoing);
    prune_orphan_ids(items, orphaned);
}

pub fn remove_conditional_item(items: &mut Vec<Item>, index: usize) -> Result<Item> {
    ensure!(index < items.len(), "Select a garment");
    let removed = items.remove(index);
    let outgoing = tag_ids(&removed, ID).filter_map(Result::ok).collect();
    prune_triggers(items, outgoing);
    prune_orphan_ids(items, references(&removed).map(|(id, _)| id).collect());
    Ok(removed)
}

fn validate_pair(
    source: usize,
    trigger: &Item,
    target: usize,
    switched: &Item,
    alternate: u8,
) -> Result<()> {
    ensure!(
        source != target,
        "A garment cannot trigger its own alternate"
    );
    ensure!(
        trigger.gender == switched.gender,
        "Conditional garments must share a gender"
    );
    ensure!(
        trigger.slot != switched.slot,
        "Conditional garments must occupy different slots"
    );
    ensure!(
        [trigger, switched]
            .iter()
            .all(|item| SLOTS[..12].contains(&item.slot.as_str())),
        "Conditional alternations require clothing components"
    );
    ensure!(
        alternate > 0 && usize::from(alternate) <= switched.alternates.len(),
        "Conditional target {} does not define alternate {alternate}",
        switched.model
    );
    Ok(())
}

pub fn conditional_switches(
    items: &[impl std::borrow::Borrow<Item>],
) -> Result<Vec<ConditionalSwitch>> {
    let mut rules = build_links(items)?;
    rules.retain(|rule| {
        [rule.source, rule.target].into_iter().all(|index| {
            !items[index]
                .borrow()
                .omitted_metadata
                .contains(&crate::project::MetadataRule::AlternateVariations)
        })
    });
    Ok(rules)
}

pub(super) fn build_links(
    items: &[impl std::borrow::Borrow<Item>],
) -> Result<Vec<ConditionalSwitch>> {
    resolve_switches(items, items.iter().map(|i| i.borrow()).enumerate(), false)
}

pub(crate) fn preview_switches(
    items: &[Item],
    visible: &BTreeSet<usize>,
) -> Result<Vec<ConditionalSwitch>> {
    let rows = visible
        .iter()
        .filter_map(|&i| items.get(i).map(|item| (i, item)));
    resolve_switches(items, rows, true)
}

fn resolve_switches<'a>(
    items: &'a [impl std::borrow::Borrow<Item>],
    rows: impl Iterator<Item = (usize, &'a Item)> + Clone,
    preview: bool,
) -> Result<Vec<ConditionalSwitch>> {
    let mut ids = BTreeMap::new();
    for (index, item) in rows.clone() {
        if let Some(id) = identity(item)? {
            ensure!(
                ids.insert(id, index).is_none(),
                "Duplicate conditional ID {id}"
            );
        }
    }
    let mut pairs = BTreeMap::new();
    for (target, item) in rows {
        for tag in &item.tags {
            let Some((id, alternate)) = parse_trigger(tag)? else {
                continue;
            };
            let Some(&source) = ids.get(&id) else {
                // A hidden trigger is inactive in an outfit. Full builds still reject orphan links.
                ensure!(
                    preview,
                    "Missing conditional trigger {id} for {}",
                    item.model
                );
                continue;
            };
            validate_pair(source, items[source].borrow(), target, item, alternate)?;
            if let Some(previous) = pairs.insert((source, target), alternate) {
                ensure!(
                    previous != alternate,
                    "Duplicate conditional rule for {}",
                    item.model
                );
                anyhow::bail!(
                    "Conflicting conditional alternates {previous} and {alternate} for {}",
                    item.model
                );
            }
        }
    }
    Ok(pairs
        .into_iter()
        .map(|((source, target), alternate)| ConditionalSwitch {
            source,
            target,
            alternate,
        })
        .collect())
}

#[cfg(test)]
pub fn conditional_alternations(items: &[Item]) -> Result<Vec<(usize, usize)>> {
    Ok(conditional_switches(items)?
        .into_iter()
        .map(|rule| (rule.source, rule.target))
        .collect())
}

#[cfg(test)]
pub fn set_conditional_alternation(
    items: &mut [Item],
    source: usize,
    target: usize,
    enabled: bool,
) -> Result<()> {
    set_conditional_switch(items, source, target, 1, enabled)
}

pub fn set_conditional_switch(
    items: &mut [Item],
    source: usize,
    target: usize,
    alternate: u8,
    enabled: bool,
) -> Result<()> {
    let trigger = items.get(source).context("Select a trigger garment")?;
    let switched = items.get(target).context("Select a target garment")?;
    let id = identity(trigger)?;
    if !enabled {
        if let Some(id) = id {
            items[target].tags.retain(|tag| {
                parse_trigger(tag)
                    .ok()
                    .flatten()
                    .is_none_or(|(trigger, _)| trigger != id)
            });
            prune_orphan_ids(items, BTreeSet::from([id]));
        }
        return Ok(());
    }
    validate_pair(source, trigger, target, switched, alternate)?;
    // Existing invalid rules must be surfaced before adding another one.
    let rules = conditional_switches(items)?;
    if rules.contains(&ConditionalSwitch {
        source,
        target,
        alternate,
    }) {
        return Ok(());
    }
    let id = id.unwrap_or_else(|| {
        let id = Uuid::new_v4();
        items[source].tags.push(format!("{ID}{id}"));
        id
    });
    items[target].tags.retain(|tag| {
        parse_trigger(tag)
            .ok()
            .flatten()
            .is_none_or(|(trigger, _)| trigger != id)
    });
    items[target].tags.push(trigger_tag(id, alternate));
    Ok(())
}

#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Drawable {
    pub collection: String,
    pub component: usize,
    pub index: u32,
}

pub(super) fn write_switches(
    xml: &mut impl std::io::Write,
    ped: &str,
    switches: BTreeMap<(Drawable, u8), BTreeSet<Drawable>>,
    hair: &BTreeSet<Drawable>,
    masks: &BTreeSet<Drawable>,
    excluded: &BTreeMap<Drawable, BTreeSet<Drawable>>,
) -> Result<()> {
    writeln!(xml, "    <Item><name>{ped}</name><switches>")?;
    // The common case has the exact same mask list for every hair drawable.
    // Serialize once. Explicit triggers and exclusions still use sorted union.
    let mut default_xml = Vec::new();
    if hair.len() > 1 {
        use std::io::Write;
        for trigger in masks {
            writeln!(
                default_xml,
                "        <Item><dlcNameHash>{}</dlcNameHash><component value=\"{}\"/><index value=\"{}\"/></Item>",
                trigger.collection, trigger.component, trigger.index
            )?;
        }
    }
    let empty = BTreeSet::new();
    for ((target, alternate), triggers) in switches {
        crate::progress::checkpoint()?;
        writeln!(
            xml,
            "      <Item><dlcNameHash>{}</dlcNameHash><component value=\"{}\"/><index value=\"{}\"/><alt value=\"{alternate}\"/><sourceAssets>",
            target.collection, target.component, target.index
        )?;
        let defaults = if alternate == 1 && hair.contains(&target) {
            masks
        } else {
            &empty
        };
        let skip = excluded.get(&target).filter(|_| alternate == 1);
        if !default_xml.is_empty() && !defaults.is_empty() && triggers.is_empty() && skip.is_none()
        {
            xml.write_all(&default_xml)?;
            xml.write_all(b"      </sourceAssets></Item>\n")?;
            continue;
        }
        for trigger in triggers.union(defaults) {
            if skip.is_some_and(|set| set.contains(trigger)) {
                continue;
            }
            writeln!(
                xml,
                "        <Item><dlcNameHash>{}</dlcNameHash><component value=\"{}\"/><index value=\"{}\"/></Item>",
                trigger.collection, trigger.component, trigger.index
            )?;
        }
        xml.write_all(b"      </sourceAssets></Item>\n")?;
    }
    xml.write_all(b"    </switches></Item>\n")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_hair_defaults_match_explicit_triggers_with_exclusions() -> Result<()> {
        let drawable = |component, index| Drawable {
            collection: "wardrobe".into(),
            component,
            index,
        };
        let hair = |index| drawable(2, index);
        let mask = |index| drawable(1, index);
        let masks = BTreeSet::from([mask(7), mask(3)]);
        let ped = "mp_f_freemode_01";
        let mut actual = Vec::new();
        write_switches(
            &mut actual,
            ped,
            BTreeMap::from([
                ((hair(0), 1), BTreeSet::new()),
                ((hair(1), 1), BTreeSet::new()),
                ((hair(2), 1), BTreeSet::new()),
                ((hair(2), 2), BTreeSet::from([mask(7)])),
            ]),
            &BTreeSet::from([hair(0), hair(1), hair(2)]),
            &masks,
            &BTreeMap::from([(hair(2), BTreeSet::from([mask(7)]))]),
        )?;
        let mut expected = Vec::new();
        write_switches(
            &mut expected,
            ped,
            BTreeMap::from([
                ((hair(0), 1), masks.clone()),
                ((hair(1), 1), masks),
                ((hair(2), 1), BTreeSet::from([mask(3)])),
                ((hair(2), 2), BTreeSet::from([mask(7)])),
            ]),
            &BTreeSet::new(),
            &BTreeSet::new(),
            &BTreeMap::new(),
        )?;
        assert_eq!(actual, expected);
        Ok(())
    }

    #[test]
    fn deletion_repairs_duplicate_trigger_without_discarding_its_links() -> Result<()> {
        let mut items = vec![
            Item {
                slot: "uppr".into(),
                gender: "female".into(),
                ..Default::default()
            },
            Item {
                slot: "jbib".into(),
                gender: "female".into(),
                alternates: vec!["one".into(), "two".into()],
                ..Default::default()
            },
        ];
        set_conditional_switch(&mut items, 0, 1, 2, true)?;
        items.push(items[0].clone());
        let mut batch = items.clone();
        reserve_batch(&mut batch, vec![(0, Item::default())]);
        assert_eq!(conditional_switches(&batch)?[0].source, 2);
        reserve_batch(&mut batch, vec![(2, Item::default())]);
        assert!(batch[1].tags.is_empty());
        assert!(conditional_switches(&items).is_err());
        remove_conditional_item(&mut items, 0)?;
        assert_eq!(
            conditional_switches(&items)?,
            [ConditionalSwitch {
                source: 1,
                target: 0,
                alternate: 2
            }]
        );
        items[0].tags.push(format!("{TRIGGER}invalid"));
        let prior = items[0].alternates.clone();
        assert!(remove_alternate(&mut items, 0, 2).is_err());
        assert_eq!(items[0].alternates, prior);
        items[0].tags.pop();
        remove_conditional_item(&mut items, 1)?;
        assert!(items[0].tags.is_empty());
        Ok(())
    }
}

// The recovery caller has already excluded existing and duplicate pairs.
// Validate the entire document before adding any identity or trigger tags.
pub(super) fn append_recovered(items: &mut [Item], pending: &[(usize, usize, u8)]) -> Result<()> {
    let mut ids = BTreeMap::new();
    for &(source, target, alt) in pending {
        let trigger = items.get(source).context("Missing trigger garment")?;
        let switched = items.get(target).context("Missing target garment")?;
        validate_pair(source, trigger, target, switched, alt)?;
        if let std::collections::btree_map::Entry::Vacant(entry) = ids.entry(source) {
            entry.insert(identity(trigger)?);
        }
    }
    for (source, id) in &mut ids {
        if id.is_none() {
            let new = Uuid::new_v4();
            items[*source].tags.push(format!("{ID}{new}"));
            *id = Some(new);
        }
    }
    for &(source, target, alt) in pending {
        items[target]
            .tags
            .push(trigger_tag(ids[&source].unwrap(), alt));
    }
    Ok(())
}

#[test]
fn invalid_late_switch_preserves_original_tags() {
    let mut items = vec![
        Item {
            slot: "jbib".into(),
            ..Default::default()
        },
        Item {
            slot: "feet".into(),
            alternates: vec!["alternate.ydd".into()],
            ..Default::default()
        },
    ];
    assert!(append_recovered(&mut items, &[(0, 1, 1), (1, 0, 1)]).is_err());
    assert!(items.iter().all(|item| item.tags.is_empty()));
    append_recovered(&mut items, &[(0, 1, 1)]).unwrap();
    assert_eq!(conditional_switches(&items).unwrap().len(), 1);
}

#[test]
fn first_person_selection_tracks_detached_models() -> Result<()> {
    let mut items = [Item {
        alternates: vec!["a".into(), "b".into(), "c".into()],
        first_person_alt: Some(2),
        ..Default::default()
    }];
    for (n, name) in ["a", "b", "c"].iter().enumerate() {
        items[0]
            .build_alternate_encoding
            .entry(n)
            .or_default()
            .insert(name.to_string(), Default::default());
    }
    items[0].build_alternate_limits.entry(1).or_default().model = Some(1024);
    remove_alternate(&mut items, 0, 1)?;
    assert_eq!(items[0].build_alternate_encoding.len(), 2);
    assert_eq!(items[0].build_alternate_limits[&0].model, Some(1024));
    assert!(items[0].build_alternate_encoding[&0].contains_key("b"));
    assert!(items[0].build_alternate_encoding[&1].contains_key("c"));
    assert_eq!(items[0].first_person_index(), 1);
    remove_alternate(&mut items, 0, 1)?;
    assert_eq!(items[0].first_person_index(), 0);
    assert!(items[0].build_alternate_limits.is_empty());
    Ok(())
}
