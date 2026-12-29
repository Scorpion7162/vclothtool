use crate::pack::{self, Item};
use anyhow::{Result, ensure};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Operation {
    #[default]
    Add,
    Remove,
    Group,
    Flip,
    Category,
    Collection,
}

pub fn reserved(tag: &str) -> bool {
    let key = tag.split(':').next().unwrap_or_default();
    key.get(.."conditional-".len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("conditional-"))
        || [
            "first-person-timecycle",
            "high-heels",
            "hair-scale",
            "hides-hair",
        ]
        .iter()
        .any(|name| key.eq_ignore_ascii_case(name))
}

/// Keep the first spelling and count a garment once even if imported tags repeat.
pub(crate) fn tag_catalog(items: &[Item]) -> Vec<(String, usize)> {
    let mut labels = std::collections::BTreeMap::<String, (&str, usize, usize)>::new();
    let mut key = String::new();
    for (row, item) in items.iter().enumerate() {
        for tag in &item.tags {
            let tag = tag.trim();
            if tag.is_empty() || reserved(tag) {
                continue;
            }
            key.clear();
            key.push_str(tag);
            key.make_ascii_lowercase();
            if let Some((_, count, last)) = labels.get_mut(&key) {
                if *last != row {
                    *count += 1;
                    *last = row;
                }
            } else {
                labels.insert(key.clone(), (tag, 1, row));
            }
        }
    }
    labels
        .into_values()
        .map(|(label, count, _)| (label.to_owned(), count))
        .collect()
}

pub(crate) fn group_catalog(items: &[Item]) -> Vec<(String, usize)> {
    let mut groups = std::collections::BTreeMap::<String, (String, usize)>::new();
    for item in items {
        let name = item.source_group.trim();
        if !name.is_empty() {
            groups
                .entry(name.to_ascii_lowercase())
                .or_insert_with(|| (name.to_owned(), 0))
                .1 += 1;
        }
    }
    groups.into_values().collect()
}

pub(crate) fn check_group_names(old: &str, new: &str) -> Result<()> {
    for name in [old, new] {
        ensure!(
            !name.trim().is_empty() && !name.chars().any(char::is_control),
            "Enter a group name without control characters."
        );
    }
    Ok(())
}

pub(crate) fn rename_group(items: &mut [Item], old: &str, new: &str) -> Result<usize> {
    if new.is_empty() {
        check_group_names(old, old)?;
    } else {
        check_group_names(old, new)?;
    }
    let (old, new) = (old.trim(), new.trim());
    let mut changed = 0;
    for item in items {
        if item.source_group.trim().eq_ignore_ascii_case(old) && item.source_group != new {
            item.source_group = new.to_owned();
            changed += 1;
        }
    }
    Ok(changed)
}

#[test]
fn group_management_counts_merges_and_clears() -> Result<()> {
    let mut items: Vec<_> = [" Winter ", "winter", "Summer", " ", ""]
        .into_iter()
        .map(|group| Item {
            source_group: group.into(),
            ..Default::default()
        })
        .collect();
    assert_eq!(
        group_catalog(&items),
        vec![("Summer".into(), 1), ("Winter".into(), 2)]
    );
    assert_eq!(rename_group(&mut items, " WINTER ", " Summer ")?, 2);
    assert_eq!(group_catalog(&items), vec![("Summer".into(), 3)]);
    assert_eq!(rename_group(&mut items, "Summer", "Summer")?, 0);
    assert_eq!(rename_group(&mut items, "summer", "")?, 3);
    assert!(group_catalog(&items).is_empty());
    Ok(())
}

#[test]
fn group_management_rejects_invalid_names_before_changes() {
    let mut items = vec![Item {
        source_group: "Summer".into(),
        ..Default::default()
    }];
    for (old, new) in [
        ("", "Winter"),
        ("Summer", " "),
        ("Summer", "Winter\n"),
        ("Summer\t", ""),
    ] {
        assert!(rename_group(&mut items, old, new).is_err());
        assert_eq!(items[0].source_group, "Summer");
    }
    assert!(check_group_names("Summer", "").is_err());
}

pub(crate) fn check_tag_names(old: &str, new: &str) -> Result<()> {
    let (old, new) = (old.trim(), new.trim());
    for name in [old, new] {
        ensure!(
            !name.is_empty() && !name.chars().any(char::is_control),
            "Enter a tag name."
        );
        ensure!(
            !reserved(name),
            "Use the garment controls for this reserved tag."
        );
    }
    Ok(())
}

pub(crate) fn rename_tag(items: &mut [Item], old: &str, new: &str) -> Result<usize> {
    check_tag_names(old, new)?;
    let (old, new) = (old.trim(), new.trim());
    let mut changed = 0;
    for item in items {
        if !item
            .tags
            .iter()
            .any(|tag| tag.trim().eq_ignore_ascii_case(old))
        {
            continue;
        }
        let mut found = false;
        let mut dirty = false;
        item.tags.retain_mut(|tag| {
            let label = tag.trim();
            if !label.eq_ignore_ascii_case(old) && !label.eq_ignore_ascii_case(new) {
                return true;
            }
            if found {
                dirty = true;
                return false;
            }
            found = true;
            if tag != new {
                new.clone_into(tag);
                dirty = true;
            }
            true
        });
        changed += usize::from(dirty);
    }
    Ok(changed)
}

/// Append copies so existing export IDs stay stable. Switch identities and
/// links belong to the original pair, even if the mesh files are shared.
pub fn duplicate(items: &[Item], source: usize) -> Result<Item> {
    let item = items
        .get(source)
        .ok_or_else(|| anyhow::anyhow!("Select a garment first."))?;
    let index = items
        .iter()
        .filter(|i| {
            i.gender == item.gender && i.slot == item.slot && i.collection == item.collection
        })
        .map(|i| i.index)
        .max()
        .unwrap_or_default()
        .checked_add(1)
        .ok_or_else(|| anyhow::anyhow!("Drawable index overflow"))?;
    Ok(duplicate_at(item, index))
}

pub(crate) fn duplicate_at(item: &Item, index: u32) -> Item {
    let mut copy = item.clone();
    copy.index = index;
    copy.shop_entries.clear(); // Shop identifiers must remain unique.
    copy.tags
        .retain(|tag| !tag.starts_with("conditional-id:") && !tag.starts_with("conditional-on:"));
    copy
}

pub(crate) fn renumber(items: &mut [Item]) -> usize {
    let mut counts = std::collections::HashMap::new();
    let mut changed = 0;
    for item in items {
        let next = counts.entry((&item.gender, &item.slot)).or_insert(0);
        changed += usize::from(item.index != *next);
        item.index = *next;
        *next += 1;
    }
    changed
}

/// Stage just the selected rows in selection order for the desktop editor.
pub(crate) fn edit_selected(
    items: &[Item],
    indices: &BTreeSet<usize>,
    operation: Operation,
    value: &str,
) -> Result<(Vec<Item>, usize)> {
    ensure!(
        indices.last().is_some_and(|&i| i < items.len()),
        "Select garments first."
    );
    let rows = indices.iter().map(|&i| items[i].clone()).collect();
    let (rows, count, _) = edit_rows(
        rows,
        indices,
        [(operation, value)],
        false,
        BehaviorEdit::default(),
        None,
        Some(items),
    )?;
    Ok((rows, count))
}

pub fn edit(
    items: &[Item],
    indices: &BTreeSet<usize>,
    operation: Operation,
    value: &str,
) -> Result<(Vec<Item>, usize)> {
    let (items, changed, _) = edit_batch_with_behavior(
        items.to_vec(),
        indices,
        [(operation, value)],
        false,
        BehaviorEdit::default(),
        None,
    )?;
    Ok((items, changed))
}

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Fitting {
    HeelHeight(Option<f32>),
    HairScale(Option<f32>),
    HideHair(bool),
}
impl Fitting {
    pub(crate) fn read(item: &Item) -> Result<Self> {
        Ok(match item.slot.as_str() {
            "feet" => Self::HeelHeight(item.heel_height()),
            "p_head" => Self::HairScale(item.hair_scale()),
            "berd" => Self::HideHair(item.hides_hair()),
            _ => anyhow::bail!("Select footwear, a head prop or a mask."),
        })
    }
    fn apply(self, item: &mut Item, index: usize) -> Result<()> {
        let slot = match self {
            Self::HeelHeight(_) => "feet",
            Self::HairScale(_) => "p_head",
            Self::HideHair(_) => "berd",
        };
        ensure!(
            item.slot == slot,
            "Row {} is in {} ({}). Mark only {} ({slot}) to copy this fit. Nothing changed.",
            index + 1,
            crate::slot_name(&item.slot),
            item.slot,
            crate::slot_name(slot)
        );
        match self {
            Self::HeelHeight(v) => item.set_heel_height(v)?,
            Self::HairScale(v) => item.set_hair_scale(v)?,
            Self::HideHair(v) => item.set_hides_hair(v),
        }
        Ok(())
    }
    pub(crate) fn changes(
        self,
        items: &[Item],
        indices: &BTreeSet<usize>,
    ) -> Result<Vec<(usize, Vec<String>)>> {
        ensure!(
            indices.last().is_some_and(|i| *i < items.len()),
            "Mark garments first."
        );
        let mut changes = Vec::new();
        for &i in indices {
            let current = &items[i];
            let mut copy = Item {
                slot: current.slot.clone(),
                tags: current.tags.clone(),
                ..Default::default()
            };
            self.apply(&mut copy, i)?;
            if copy.tags != current.tags {
                changes.push((i, copy.tags));
            }
        }
        Ok(changes)
    }
}

#[derive(Default, Clone, Copy)]
pub(crate) struct BehaviorEdit<'a> {
    pub sound: Option<&'a str>,
    pub secondary_sound: Option<&'a str>,
    pub equip_blink: Option<bool>,
    pub equip_effects: Option<&'a pack::EquipEffects>,
    pub usual_flags: bool,
    pub set_flags: u32,
    pub clear_flags: u32,
    pub prop_render: Option<u32>,
    pub fitting: Option<Fitting>,
    pub reviewed_options: Option<bool>,
}
impl BehaviorEdit<'_> {
    fn requested(self) -> bool {
        self.equip_blink.is_some()
            || self.equip_effects.is_some()
            || self.usual_flags
            || self.reviewed_options.is_some()
            || self.sound.is_some()
            || self.secondary_sound.is_some()
            || self.prop_render.is_some()
            || self.set_flags | self.clear_flags != 0
    }
    fn validate(self) -> Result<()> {
        ensure!(
            self.equip_blink.is_none() || self.equip_effects.is_none(),
            "Choose equip blink or custom equip effects"
        );
        if let Some(effects) = self.equip_effects {
            effects.validate()?;
        }
        ensure!(
            !self.usual_flags || (self.set_flags | self.clear_flags) == 0,
            "Choose usual flags or explicit flag edits"
        );
        let known = pack::flags::options()
            .iter()
            .fold(0, |bits, (_, mask)| bits | mask);
        ensure!(
            (self.set_flags | self.clear_flags) & !known == 0,
            "Unknown drawable flag"
        );
        ensure!(
            self.set_flags & self.clear_flags == 0,
            "A flag cannot be set and cleared together"
        );
        ensure!(
            self.prop_render.is_none_or(|m| m <= 2),
            "Unknown prop rendering mode"
        );
        Ok(())
    }
    fn apply(self, item: &Item, index: usize) -> Result<Option<pack::Behavior>> {
        let current = &item.behavior;
        let mut next = current.clone();
        if let Some(sound) = self.sound {
            ensure!(
                pack::audio::presets(&item.slot).contains(&sound),
                "Garment {} ({}) does not support this sound.",
                index + 1,
                item.slot
            );
            next.audio = (sound != "none").then(|| sound.into());
            next.pending_durty_audio = None;
        }
        if let Some(name) = self.secondary_sound {
            next.set_secondary_sound(&item.slot, name)?;
        }
        if let Some(mode) = self.prop_render {
            ensure!(
                item.slot.starts_with("p_"),
                "Garment {} is not a prop.",
                index + 1
            );
            next.render = mode;
        }
        if self.usual_flags && !item.reserved_drawable {
            next.flags = pack::flags::usual(&item.slot, next.flags);
        }
        next.flags = (next.flags | self.set_flags) & !self.clear_flags;
        Ok((next != *current).then_some(next))
    }
    pub fn changes(
        &self,
        items: &[Item],
        indices: &BTreeSet<usize>,
    ) -> Result<Vec<(usize, pack::Behavior)>> {
        ensure!(
            indices.last().is_some_and(|i| *i < items.len()),
            "Mark garments first."
        );
        self.validate()?;
        let mut edits = Vec::new();
        for &idx in indices {
            if let Some(next) = self.apply(&items[idx], idx)? {
                edits.push((idx, next));
            }
        }
        Ok(edits)
    }
}

/// Consume a private revision so failed validation cannot publish partial edits.
/// Each selected item is visited once, regardless of how many tags change.
pub(crate) fn edit_batch_with_behavior<'a>(
    items: Vec<Item>,
    indices: &BTreeSet<usize>,
    operations: impl IntoIterator<Item = (Operation, &'a str)>,
    split: bool,
    behavior: BehaviorEdit,
    shop: Option<&pack::shop::ShopEdit>,
) -> Result<(Vec<Item>, usize, usize)> {
    edit_rows(items, indices, operations, split, behavior, shop, None)
}

fn edit_rows<'a>(
    mut items: Vec<Item>,
    indices: &BTreeSet<usize>,
    operations: impl IntoIterator<Item = (Operation, &'a str)>,
    split: bool,
    behavior: BehaviorEdit,
    shop: Option<&pack::shop::ShopEdit>,
    original: Option<&[Item]>,
) -> Result<(Vec<Item>, usize, usize)> {
    debug_assert!(original.is_none() || (!split && items.len() == indices.len()));
    behavior.validate()?;
    if let Some(edit) = shop {
        edit.validate()?;
    }
    ensure!(
        indices.last().is_some_and(|i| *i < original.unwrap_or(&items).len()),
        "Select garments first."
    );
    let mut ops = Vec::new();
    let mut adds = false;
    let mut removes = false;
    let mut flips = false;
    let mut category = None;
    for (operation, value) in operations {
        let value = value.trim();
        if operation == Operation::Collection {
            if !value.is_empty() {
                pack::validate_name(value)?;
            }
        } else if operation == Operation::Category {
            ensure!(pack::SLOTS.contains(&value), "Invalid slot");
            category = Some(value);
        } else if operation != Operation::Flip {
            ensure!(
                !value.is_empty() && !value.chars().any(char::is_control),
                "Enter a tag or group name."
            );
            ensure!(
                operation == Operation::Group || !reserved(value),
                "Use the garment controls for this reserved tag."
            );
        }
        adds |= operation == Operation::Add;
        removes |= operation == Operation::Remove;
        flips |= operation == Operation::Flip;
        ops.push((operation, value));
    }
    ensure!(
        shop.is_some()
            || behavior.fitting.is_some()
            || behavior.requested()
            || split
            || !ops.is_empty(),
        "Supply a bulk edit"
    );
    let mut changed = 0;
    for (position, &idx) in indices.iter().enumerate() {
        let item = &mut items[if original.is_some() { position } else { idx }];
        // Removing and re-adding can restore the exact original tags.
        let before = (behavior.fitting.is_some() || (adds && removes)).then(|| item.tags.clone());
        let len = item.tags.len();
        let mut dirty = split && item.textures.len() > 26;
        if let Some(reviewed) = behavior.reviewed_options {
            let options = item.durty_options.as_mut().ok_or_else(|| {
                anyhow::anyhow!("Garment {} has no imported Durty options", idx + 1)
            })?;
            dirty |= options.reviewed != reviewed;
            options.reviewed = reviewed;
        }
        if let Some(target) = category {
            ensure!(
                !item.reserved_drawable,
                "Unmark reserved drawable {} before changing categories.",
                idx + 1
            );
            if item.slot != target {
                item.change_slot(target)?;
                dirty = true;
            }
        }
        if let Some(edit) = shop {
            dirty |= edit.apply(item)? > 0;
        }
        if let Some(fit) = behavior.fitting {
            fit.apply(item, idx)?;
        }
        if let Some(enabled) = behavior.equip_blink {
            ensure!(
                !enabled || (item.supports_equip_effects() && !item.reserved_drawable),
                "Garment {} cannot use equip blink",
                idx + 1
            );
            dirty |= item.equip_blink != enabled || item.equip_effects.is_some();
            item.equip_effects = None;
            item.equip_blink = enabled;
        }
        if let Some(effects) = behavior.equip_effects {
            ensure!(
                item.supports_equip_effects() && !item.reserved_drawable,
                "Garment {} cannot use equip effects",
                idx + 1
            );
            dirty |= !item.equip_blink || item.equip_effects.as_deref() != Some(effects);
            item.equip_blink = true;
            item.equip_effects = Some(Box::new(effects.clone()));
        }
        if behavior.requested()
            && let Some(next) = behavior.apply(item, idx)?
        {
            item.behavior = next;
            dirty = true;
        }
        for &(operation, value) in &ops {
            match operation {
                Operation::Add => {
                    if !item
                        .tags
                        .iter()
                        .any(|tag| tag.trim().eq_ignore_ascii_case(value))
                    {
                        item.tags.push(value.into());
                    }
                }
                Operation::Remove => item
                    .tags
                    .retain(|tag| !tag.trim().eq_ignore_ascii_case(value)),
                Operation::Group => {
                    if item.source_group != value {
                        item.source_group = value.into();
                        dirty = true;
                    }
                }
                Operation::Collection => {
                    let name = value.to_ascii_lowercase();
                    if item.collection != name {
                        item.collection = name;
                        dirty = true;
                    }
                }
                Operation::Category => (),
                Operation::Flip => {
                    item.gender = if item.gender == "male" {
                        "female"
                    } else {
                        "male"
                    }
                    .into();
                    dirty = true;
                }
            }
        }
        if dirty || item.tags.len() != len || before.is_some_and(|tags| tags != item.tags) {
            changed += 1;
        }
    }
    if flips || category.is_some() {
        if let Some(original) = original {
            // Conditional switches can link a changed row to an unselected one.
            let mut view: Vec<_> = original.iter().collect();
            for (&idx, item) in indices.iter().zip(&items) {
                view[idx] = item;
            }
            pack::conditional_switches(&view)?;
        } else {
            pack::conditional_switches(&items)?;
        }
    }
    let added = if split {
        split_overflow(&mut items, indices)?
    } else {
        0
    };
    Ok((items, changed, added))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_and_rename_merge_case_variants_once_per_garment() -> Result<()> {
        let mut items = vec![Item::default(); 3];
        items[0].tags = ["Summer", "SUMMER", "Fit", "high-heels:1"]
            .map(String::from)
            .into();
        items[1].tags = ["fit", " summer ", "Conditional-id:1"]
            .map(String::from)
            .into();
        items[2].tags = vec!["FIT".into()];
        assert_eq!(
            tag_catalog(&items),
            [("Fit".into(), 3), ("Summer".into(), 2)]
        );
        assert_eq!(rename_tag(&mut items, " summer ", " Fit ")?, 2);
        assert_eq!(items[0].tags, ["Fit", "high-heels:1"]);
        assert_eq!(items[1].tags, ["Fit", "Conditional-id:1"]);
        assert_eq!(items[2].tags, ["FIT"]);
        assert_eq!(rename_tag(&mut items, "fit", "Fit")?, 1);
        assert_eq!(rename_tag(&mut items, "Fit", "Fit")?, 0);
        assert_eq!(rename_tag(&mut items, "absent", "Other")?, 0);
        assert_eq!(tag_catalog(&items), [("Fit".into(), 3)]);
        Ok(())
    }

    #[test]
    fn tag_edits_match_padded_imported_names() -> Result<()> {
        let item = Item {
            tags: vec![" summer ".into(), "Fall".into()],
            ..Default::default()
        };
        let rows = BTreeSet::from([0]);
        let (items, added) = edit(&[item], &rows, Operation::Add, "SUMMER")?;
        assert_eq!(added, 0);
        assert_eq!(items[0].tags, [" summer ", "Fall"]);
        let (items, removed) = edit(&items, &rows, Operation::Remove, "Summer")?;
        assert_eq!(removed, 1);
        assert_eq!(items[0].tags, ["Fall"]);
        Ok(())
    }

    #[test]
    fn invalid_rename_is_atomic() {
        let mut items = [Item {
            tags: vec!["ok".into(), "hides-hair".into()],
            ..Default::default()
        }];
        for invalid in [
            " ",
            "bad\ntag",
            "HIDES-HAIR",
            "conditional-on:2",
            "hair-scale:1",
            "first-person-timecycle:0",
        ] {
            assert!(rename_tag(&mut items, "ok", invalid).is_err());
            assert!(rename_tag(&mut items, invalid, "ok").is_err());
            assert_eq!(items[0].tags, ["ok", "hides-hair"]);
        }
    }

    #[test]
    fn large_batch_reuses_assets_and_counts_net_changes() -> Result<()> {
        let mut items = vec![Item::default(); 100_000];
        items[99_999].model = "coat.ydd".into();
        items[99_999].tags = vec!["fit".into()];
        let asset = items[99_999].model.as_ptr();
        let storage = items.as_ptr();
        let (items, changed, added) = edit_batch_with_behavior(
            items,
            &BTreeSet::from([0, 99_999]),
            [
                (Operation::Remove, "FIT"),
                (Operation::Add, "fit"),
                (Operation::Add, "FIT"),
            ],
            true,
            BehaviorEdit::default(),
            None,
        )?;
        assert_eq!((changed, added), (1, 0));
        assert_eq!(storage, items.as_ptr());
        assert_eq!(asset, items[99_999].model.as_ptr());
        assert_eq!(items[0].tags, ["fit"]);
        assert!(items[1].tags.is_empty());
        Ok(())
    }
    #[test]
    fn metadata_edits_preserve_behavior_and_other_garments() -> Result<()> {
        let items = vec![
            Item {
                tags: vec!["fit".into(), "high-heels:1".into()],
                ..Default::default()
            };
            3
        ];
        let selected = BTreeSet::from([0, 2]);
        let (items, n) = edit(&items, &selected, Operation::Add, " FIT ")?;
        assert_eq!(n, 0);
        assert!(edit(&items, &selected, Operation::Remove, "HIGH-HEELS:1").is_err());
        let (items, n) = edit(&items, &selected, Operation::Remove, "Fit")?;
        assert_eq!(n, 2);
        assert_eq!(items[0].tags, ["high-heels:1"]);
        assert_eq!(items[1].tags, ["fit", "high-heels:1"]);
        let (items, n) = edit(&items, &selected, Operation::Group, "Summer")?;
        assert_eq!(n, 2);
        assert_eq!(items[2].source_group, "Summer");
        assert!(items[1].source_group.is_empty());
        Ok(())
    }
    #[test]
    fn mixed_fit_reports_the_project_row_and_both_categories() {
        let mut items = vec![Item::default(); 5];
        items[1].slot = "p_head".into();
        items[4].slot = "berd".into();
        let error = Fitting::HairScale(Some(0.6))
            .changes(&items, &[1, 4].into())
            .unwrap_err()
            .to_string();
        assert!(error.contains("Row 5") && error.contains("Masks (berd)") && error.contains("Hats (p_head)"));
        assert!(items[1].tags.is_empty());
    }

    #[test]
    fn copies_preserve_variations_and_leave_switches_on_originals() -> Result<()> {
        let mut items = vec![
            Item {
                gender: "male".into(),
                slot: "jbib".into(),
                index: 3,
                ..Default::default()
            },
            Item {
                gender: "male".into(),
                slot: "uppr".into(),
                alternates: vec!["alt.ydd".into()],
                ..Default::default()
            },
            Item {
                gender: "male".into(),
                slot: "p_head".into(),
                index: 8,
                textures: vec!["a.ytd".into(), "b.ytd".into()],
                tags: vec!["Summer".into()],
                ..Default::default()
            },
        ];
        items[2].set_hair_scale(Some(0.6))?;
        pack::set_conditional_switch(&mut items, 0, 1, 1, true)?;
        let before = pack::conditional_switches(&items)?;
        for i in 0..3 {
            items.push(duplicate(&items, i)?);
        }
        assert_eq!(pack::conditional_switches(&items)?, before);
        assert_eq!(items[4].alternates, items[1].alternates);
        assert_eq!(items[5].hair_scale(), Some(0.6));
        assert_eq!(items[5].tags, items[2].tags);
        items[5].textures.reverse();
        assert_eq!(items[2].textures[0], "a.ytd");
        assert_eq!(duplicate(&items, 2)?.index, 10);
        items[5].index = u32::MAX;
        assert!(duplicate(&items, 2).is_err());
        Ok(())
    }
    #[test]
    fn selected_edits_keep_sparse_order_and_unchanged_rows() -> Result<()> {
        let mut items = vec![Item::default(); 5];
        items[1].tags.push("red".into());
        items[4].index = 4;
        let (rows, count) = edit_selected(&items, &[1, 4].into(), Operation::Add, "red")?;
        assert_eq!(count, 1);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].tags, ["red"]);
        assert_eq!(rows[1].index, 4);
        assert_eq!(rows[1].tags, ["red"]);
        assert!(items[4].tags.is_empty());
        assert!(edit_selected(&items, &[5].into(), Operation::Add, "red").is_err());
        Ok(())
    }

    #[test]
    fn flip_requires_linked_pair() -> Result<()> {
        let mut items = vec![
            Item {
                gender: "male".into(),
                slot: "jbib".into(),
                ..Default::default()
            },
            Item {
                gender: "male".into(),
                slot: "uppr".into(),
                alternates: vec!["alt.ydd".into()],
                ..Default::default()
            },
        ];
        pack::set_conditional_switch(&mut items, 0, 1, 1, true)?;
        assert!(edit_selected(&items, &[0].into(), Operation::Flip, "").is_err());
        assert!(edit(&items, &BTreeSet::from([0]), Operation::Flip, "").is_err());
        let (changed, n) = edit(&items, &BTreeSet::from([0, 1]), Operation::Flip, "")?;
        assert_eq!(n, 2);
        assert_eq!(changed[0].gender, "female");
        Ok(())
    }
}

/// Keep existing drawable positions stable. Append overflow in selection order.
pub fn split_overflow(items: &mut Vec<Item>, selected: &BTreeSet<usize>) -> Result<usize> {
    Ok(prepare_split(items, selected)?.apply(items))
}

#[derive(Default)]
pub struct SplitPlan {
    triggers: Vec<(usize, String)>,
    originals: Vec<(usize, Vec<String>)>,
    added: Vec<Item>,
}

impl SplitPlan {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty()
    }
    pub fn apply(self, items: &mut Vec<Item>) -> usize {
        let count = self.added.len();
        let added = self.edit(items, |i| i);
        items.extend(added);
        count
    }
    pub(crate) fn edit<T>(self, rows: &mut [T], row: impl Fn(&mut T) -> &mut Item) -> Vec<Item> {
        for (i, tags) in self.originals {
            let item = row(&mut rows[i]);
            item.textures.truncate(26);
            item.keep_preview = item.keep_preview.filter(|&id| id < 26);
            item.build_ytd_encoding.retain(|&n, _| n < 26);
            item.reserved_textures.retain(|&n| n < 26);
            item.texture_gaps.retain(|&n| n < 26);
            item.shop_entries.retain(|&n, _| n < 26);
            item.texture_labels.retain(|&n, _| n < 26);
            item.build_ytd_limits.retain(|&n, _| n < 26);
            item.tags = tags;
        }
        for (target, tag) in self.triggers {
            row(&mut rows[target]).tags.push(tag);
        }
        self.added
    }
}

pub fn prepare_split(items: &[Item], selected: &BTreeSet<usize>) -> Result<SplitPlan> {
    use anyhow::Context;
    use std::collections::BTreeMap;
    ensure!(
        selected.last().is_some_and(|i| *i < items.len()),
        "Select garments first."
    );
    if !selected.iter().any(|&i| items[i].textures.len() > 26) {
        return Ok(SplitPlan::default());
    }
    let mut highest = BTreeMap::new();
    for item in items.iter() {
        let index = highest.entry((&item.gender, &item.slot)).or_insert(0);
        *index = (*index).max(item.index);
    }
    let mut originals = Vec::new();
    let mut added = Vec::new();
    for (position, &i) in selected.iter().enumerate() {
        if position % 256 == 0 {
            crate::progress::checkpoint()?;
            crate::progress::report(format_args!(
                "Checking garment {} of {}",
                position + 1,
                selected.len()
            ));
        }
        let source = &items[i];
        if source.textures.len() <= 26 {
            continue;
        }
        let mut common = Vec::new();
        let mut effects = vec![Vec::new(); source.textures.len().div_ceil(26)];
        // Imported data may name variations beyond Z. Validate after rebasing.
        for tag in &source.tags {
            if let Some(raw) = tag.strip_prefix("first-person-timecycle:") {
                let (index, effect) = raw.split_once(':').context("Missing timecycle effect")?;
                let index = index.parse::<usize>()?;
                ensure!(
                    index < source.textures.len(),
                    "Timecycle references a missing texture"
                );
                effects[index / 26].push(format!("first-person-timecycle:{}:{effect}", index % 26));
            } else {
                common.push(tag.clone());
            }
        }
        let mut groups = effects.into_iter();
        let first = groups.next().expect("overflow always has a first group");
        if !first.is_empty() {
            // Timecycle validation only needs slot, tags and variation count.
            let check = Item {
                slot: source.slot.clone(),
                textures: vec![String::new(); 26],
                tags: first,
                ..Default::default()
            };
            check.first_person_timecycle(0)?;
            originals.push((i, common.iter().cloned().chain(check.tags).collect()));
        } else {
            originals.push((i, common.clone()));
        }
        let index = highest
            .get_mut(&(&source.gender, &source.slot))
            .context("Missing drawable slot")?;
        for (chunk, (paths, tags)) in source.textures[26..].chunks(26).zip(groups).enumerate() {
            let start = (chunk + 1) * 26;
            *index = index.checked_add(1).context("Drawable index overflow")?;
            let part = Item {
                outfit_replacements: source.outfit_replacements.clone(),
                omitted_metadata: source.omitted_metadata.clone(),
                texture_gaps: source
                    .texture_gaps
                    .range(start..start + paths.len())
                    .map(|&n| n - start)
                    .collect(),
                reserved_textures: source
                    .reserved_textures
                    .range(start..start + paths.len())
                    .map(|&n| n - start)
                    .collect(),
                keep_slot_source: source.keep_slot_source.clone(),
                reserved_drawable: source.reserved_drawable,
                auto_compress: source.auto_compress,
                build_map_limits: source.build_map_limits,
                build_ydd_limit: source.build_ydd_limit,
                build_embedded_limits: source.build_embedded_limits.clone(),
                build_embedded_encoding: source.build_embedded_encoding.clone(),
                build_alternate_encoding: source.build_alternate_encoding.clone(),
                build_alternate_limits: source.build_alternate_limits.clone(),
                build_ytd_encoding: source
                    .build_ytd_encoding
                    .range(start..start + paths.len())
                    .map(|(&idx, &encoding)| (idx - start, encoding))
                    .collect(),
                index: *index,
                textures: paths.to_vec(),
                shop_entries: source
                    .shop_entries
                    .range(start..start + paths.len())
                    .map(|(&idx, entry)| (idx - start, entry.clone()))
                    .collect(),
                texture_labels: (start..start + paths.len())
                    .filter_map(|idx| {
                        source
                            .texture_label(idx)
                            .or_else(|| source.durty_origin.as_ref().map(|_| ""))
                            .map(|name| (idx - start, name.to_owned()))
                    })
                    .collect(),
                build_ytd_limits: source
                    .build_ytd_limits
                    .range(start..start + paths.len())
                    .map(|(&idx, &limit)| (idx - start, limit))
                    .collect(),
                tags: common.iter().cloned().chain(tags).collect(),
                labels: source.labels.clone(),
                collection: source.collection.clone(),
                source_group: source.source_group.clone(),
                alternates: source.alternates.clone(),
                first_person_alt: source.first_person_alt,
                gender: source.gender.clone(),
                slot: source.slot.clone(),
                model: source.model.clone(),
                suffix: source.suffix.clone(),
                physics: source.physics.clone(),
                behavior: source.behavior.clone(),
                durty_options: source.durty_options.clone(),
                keep_preview: source
                    .keep_preview
                    .and_then(|id| id.checked_sub(start))
                    .filter(|&id| id < paths.len()),
                hide_texture_advice: source.hide_texture_advice,
                durty_origin: source.durty_origin.clone(),
                equip_blink: source.equip_blink,
                equip_effects: source.equip_effects.clone(),
                first_person_mask: source.first_person_mask.clone(),
            };
            part.first_person_timecycle(0)?;
            added.push(part);
        }
    }
    let triggers = pack::split_links(items, &mut added)?;
    Ok(SplitPlan {
        originals,
        added,
        triggers,
    })
}

#[cfg(test)]
mod overflow_tests {
    use super::*;

    fn prop(count: usize) -> Item {
        Item {
            gender: "female".into(),
            slot: "p_eyes".into(),
            model: "glasses.ydd".into(),
            physics: Some("glasses.yld".into()),
            alternates: vec!["alt.ydd".into()],
            tags: vec!["summer".into()],
            labels: [("en".into(), "Glasses".into())].into(),
            textures: (0..count).map(|i| format!("lens{i}.ytd")).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn split_preserves_one_preview_pin_on_its_own_variation() -> Result<()> {
        for pin in [
            None,
            Some(0),
            Some(25),
            Some(26),
            Some(51),
            Some(52),
            Some(53),
        ] {
            let mut item = prop(54);
            item.keep_preview = pin;
            let mut items = vec![item];
            let plan = prepare_split(&items, &BTreeSet::from([0]))?;
            assert_eq!(plan.apply(&mut items), 2);
            let pins: Vec<_> = items
                .iter()
                .enumerate()
                .filter_map(|(i, row)| row.keep_preview.map(|n| (i, n)))
                .collect();
            assert_eq!(
                pins,
                pin.map(|n| (n / 26, n % 26))
                    .into_iter()
                    .collect::<Vec<_>>()
            );
            if let Some(&(row, n)) = pins.first() {
                assert_eq!(items[row].textures[n], format!("lens{}.ytd", pin.unwrap()));
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "100,000 garments with 2.8 million variation paths"]
    fn split_every_garment_at_scale() -> Result<()> {
        let mut items = vec![prop(28); 100_000];
        for (idx, item) in items.iter_mut().enumerate() {
            item.index = idx as u32;
        }
        let selected = (0..items.len()).collect();
        let start = std::time::Instant::now();
        let plan = prepare_split(&items, &selected)?;
        assert_eq!(plan.apply(&mut items), 100_000);
        eprintln!("Split 100000 x 28 in {:?}", start.elapsed());
        let expected = prop(28);
        for (i, (first, second)) in items[..100_000].iter().zip(&items[100_000..]).enumerate() {
            assert_eq!(first.index, i as u32);
            assert_eq!(second.index, 100_000 + i as u32);
            assert_eq!(first.textures, expected.textures[..26]);
            assert_eq!(second.textures, expected.textures[26..]);
        }
        Ok(())
    }

    #[test]
    fn split_keeps_original_paths_and_copies_only_overflow_metadata() -> Result<()> {
        let mut source = prop(28);
        source.source_group = "Summer pack".into();
        source.suffix = "u".into();
        let path = source.textures[25].as_ptr();
        let mut expected = source.clone();
        expected.textures = expected.textures.split_off(26);
        expected.index = 1;
        let mut items = vec![source];
        let plan = prepare_split(&items, &BTreeSet::from([0]))?;
        assert_eq!(plan.apply(&mut items), 1);
        assert_eq!(items[0].textures[25].as_ptr(), path);
        assert_eq!(
            serde_json::to_value(&items[1])?,
            serde_json::to_value(expected)?
        );
        Ok(())
    }

    #[test]
    fn overflow_preserves_order_assets_and_variation_effects() -> Result<()> {
        let mut first = prop(53);
        first.build_ydd_limit = Some(1024);
        let encoding = crate::pack::Encoding {
            dimensions: Some([256, 512]),
            compression: Some(crate::pack::Compression::Dxt1),
            mip_levels: None,
        };
        first.build_ytd_encoding.insert(27, encoding);
        first
            .build_embedded_encoding
            .insert("detail".into(), encoding);
        first.build_embedded_limits.insert("detail".into(), 256);
        first.reserved_textures = [1, 25, 26, 52].into();
        first.build_ytd_limits = [(25, 512), (26, 1024), (52, 2048)].into();
        first
            .tags
            .extend([25, 26, 52].map(|i| format!("first-person-timecycle:{i}:shade{i}:0.5")));
        let mut items = vec![
            first.clone(),
            Item {
                index: 8,
                ..prop(27)
            },
            Item {
                index: 9,
                ..prop(52)
            },
        ];
        assert_eq!(split_overflow(&mut items, &BTreeSet::from([0, 2]))?, 3);
        assert_eq!(
            items.iter().map(|it| it.index).collect::<Vec<_>>(),
            [0, 8, 9, 10, 11, 12]
        );
        assert_eq!(
            items.iter().map(|it| it.textures.len()).collect::<Vec<_>>(),
            [26, 27, 26, 26, 1, 26]
        );
        assert_eq!(
            [0, 3, 4]
                .iter()
                .flat_map(|&i| items[i].textures.iter().cloned())
                .collect::<Vec<_>>(),
            first.textures
        );
        assert!(
            [0, 3, 4]
                .iter()
                .all(|&n| items[n].build_ydd_limit == Some(1024))
        );
        assert_eq!(items[0].reserved_textures, [1, 25].into());
        assert_eq!(items[3].reserved_textures, [0].into());
        assert_eq!(items[4].reserved_textures, [0].into());
        assert_eq!(items[0].build_ytd_limits, [(25, 512)].into());
        assert!(items[0].build_ytd_encoding.is_empty());
        assert_eq!(items[3].build_ytd_encoding, [(1, encoding)].into());
        assert!(items[4].build_ytd_encoding.is_empty());
        let copy = duplicate(&items, 3)?;
        assert_eq!(copy.build_ytd_encoding, items[3].build_ytd_encoding);
        assert_eq!(copy.build_embedded_encoding, first.build_embedded_encoding);
        for n in [0, 3, 4] {
            assert_eq!(
                items[n].build_embedded_encoding,
                first.build_embedded_encoding
            );
            assert_eq!(items[n].build_embedded_limits, first.build_embedded_limits);
        }
        assert_eq!(
            duplicate(&items, 3)?.build_embedded_limits,
            first.build_embedded_limits
        );
        assert_eq!(items[3].build_ytd_limits, [(0, 1024)].into());
        assert_eq!(items[4].build_ytd_limits, [(0, 2048)].into());
        assert_eq!(
            duplicate(&items, 3)?.build_ytd_limits,
            items[3].build_ytd_limits
        );
        for (i, v, name) in [(0, 25, "shade25"), (3, 0, "shade26"), (4, 0, "shade52")] {
            let it = &items[i];
            assert_eq!(it.first_person_timecycle(v)?.unwrap().name, name);
            assert_eq!(it.tags.len(), 2);
            assert_eq!(it.model, first.model);
            assert_eq!(it.physics, first.physics);
            assert_eq!(it.alternates, first.alternates);
            assert_eq!(it.labels, first.labels);
        }
        assert_eq!(
            split_overflow(&mut items, &BTreeSet::from([0, 2, 3, 4, 5]))?,
            0
        );
        Ok(())
    }

    #[test]
    fn overflow_rejects_invalid_batches_before_changing_any_item() -> Result<()> {
        for tag in [
            "conditional-on:bad",
            "conditional-id:bad",
            "first-person-timecycle:27:shade:1",
            "first-person-timecycle:25:shade:9",
            "first-person-timecycle:26:shade:9",
        ] {
            let mut items = vec![prop(28), prop(27)];
            items[1].tags.push(tag.into());
            let before = serde_json::to_vec(&items)?;
            for selection in [
                BTreeSet::new(),
                BTreeSet::from([0, 2]),
                BTreeSet::from([0, 1]),
            ] {
                assert!(split_overflow(&mut items, &selection).is_err());
                assert_eq!(serde_json::to_vec(&items)?, before);
            }
        }
        Ok(())
    }
}

/// Maps old rows to new rows, preserving order inside both groups.
pub fn block_order(n: usize, marks: &BTreeSet<usize>, start: usize) -> Result<Vec<usize>> {
    ensure!(
        !marks.is_empty() && marks.last().is_some_and(|&i| i < n),
        "Select existing garments"
    );
    ensure!(
        start <= n - marks.len(),
        "The marked garments must fit at this position"
    );
    let mut next = 0;
    let mut marked = start;
    let mut rows = marks.iter().copied().peekable();
    Ok((0..n)
        .map(|i| {
            if rows.next_if_eq(&i).is_some() {
                marked += 1;
                marked - 1
            } else {
                if next == start {
                    next += marks.len();
                }
                next += 1;
                next - 1
            }
        })
        .collect())
}

pub fn apply_order<T>(items: &mut [T], mut order: Vec<usize>) {
    for i in 0..order.len() {
        while order[i] != i {
            let j = order[i];
            items.swap(i, j);
            order.swap(i, j);
        }
    }
}

#[test]
fn block_order_preserves_both_groups() {
    let rows = BTreeSet::from([0, 3, 5]);
    for (start, expected) in [
        [0, 3, 5, 1, 2, 4],
        [1, 0, 3, 5, 2, 4],
        [1, 2, 0, 3, 5, 4],
        [1, 2, 4, 0, 3, 5],
    ]
    .into_iter()
    .enumerate()
    {
        let mut items = [0, 1, 2, 3, 4, 5];
        apply_order(&mut items, block_order(6, &rows, start).unwrap());
        assert_eq!(items, expected);
    }
    assert!(block_order(6, &rows, 4).is_err());
    assert!(block_order(5, &rows, 0).is_err());
}
pub(crate) fn clear_drawables(
    items: &mut [Item],
    marked: &BTreeSet<usize>,
    dir: &std::path::Path,
) -> Result<usize> {
    ensure!(
        marked.last().is_some_and(|&i| i < items.len()),
        "Mark garments first."
    );
    let mut changes = Vec::new();
    for &idx in marked {
        crate::progress::checkpoint()?;
        let current = &items[idx];
        if current.reserved_drawable {
            continue;
        }
        crate::progress::report(format_args!(
            "Reserving garment {} of {}",
            changes.len() + 1,
            marked.len()
        ));
        changes.push((idx, current.reservation(dir, current.index)?));
    }
    let count = changes.len();
    pack::reserve_batch(items, changes);
    pack::conditional_switches(items)?;
    Ok(count)
}

#[test]
fn marked_categories_validate_before_publishing() -> Result<()> {
    let mut items = vec![
        Item {
            slot: "jbib".into(),
            ..Default::default()
        };
        3
    ];
    for item in &mut items {
        item.textures.push("a.ytd".into());
    }
    items[0].set_shop_price(0, 500)?;
    items[2].set_shop_price(0, 100)?;
    let rows = BTreeSet::from([0, 2]);
    let (changed, count) = edit(&items, &rows, Operation::Category, "uppr")?;
    assert_eq!(count, 2);
    assert_eq!(changed[1].slot, "jbib");
    assert!(changed[2].shop_entries[&0].contains("PV_COMP_UPPR"));
    assert_eq!(changed[0].shop_price(0), Some(500));
    assert_eq!(edit(&changed, &rows, Operation::Category, "uppr")?.1, 0);
    items[2].reserved_drawable = true;
    assert!(edit(&items, &rows, Operation::Category, "uppr").is_err());
    Ok(())
}

pub fn overflow_rows(items: &[Item]) -> BTreeSet<usize> {
    items
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| (item.textures.len() > 26).then_some(idx))
        .collect()
}

#[cfg(test)]
mod split_switch_regression {
    use super::*;

    #[test]
    fn split_expands_numbered_switches_and_preserves_original_ids() -> Result<()> {
        for selected in [
            BTreeSet::from([0, 1]),
            BTreeSet::from([0]),
            BTreeSet::from([1]),
        ] {
            let garment = |slot: &str, index| Item {
                gender: "female".into(),
                slot: slot.into(),
                index,
                model: "drawable.ydd".into(),
                textures: (0..27).map(|n| format!("texture{n}.ytd")).collect(),
                ..Default::default()
            };
            let mut items = vec![garment("berd", 7), garment("hair", 11)];
            items[1].alternates = vec!["alternate.ydd".into(); 2];
            pack::set_conditional_switch(&mut items, 0, 1, 2, true)?;
            let ids: Vec<_> = items
                .iter()
                .map(|item| {
                    item.tags
                        .iter()
                        .filter(|tag| tag.starts_with("conditional-id:"))
                        .cloned()
                        .collect::<Vec<_>>()
                })
                .collect();
            assert_eq!(split_overflow(&mut items, &selected)?, selected.len());
            for i in 0..2 {
                assert_eq!(
                    items[i]
                        .tags
                        .iter()
                        .filter(|tag| tag.starts_with("conditional-id:"))
                        .cloned()
                        .collect::<Vec<_>>(),
                    ids[i]
                );
            }
            assert_eq!((items[0].index, items[1].index), (7, 11));
            let sources: Vec<_> = items
                .iter()
                .enumerate()
                .filter_map(|(i, item)| (item.slot == "berd").then_some(i))
                .collect();
            let targets: Vec<_> = items
                .iter()
                .enumerate()
                .filter_map(|(i, item)| (item.slot == "hair").then_some(i))
                .collect();
            let expected: BTreeSet<_> = sources
                .iter()
                .flat_map(|&source| targets.iter().map(move |&target| (source, target, 2)))
                .collect();
            let actual: BTreeSet<_> = pack::conditional_switches(&items)?
                .iter()
                .map(|rule| (rule.source, rule.target, rule.alternate))
                .collect();
            assert_eq!(actual, expected);
        }
        Ok(())
    }
}
