use super::digest;
use crate::pack::{self, Item};
use anyhow::Result;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

#[derive(Default, serde::Serialize)]
pub struct RecoveryPlan {
    pub resources: usize,
    pub matched: usize,
    pub conflicts: usize,
    pub missing: usize,
    pub unchanged: usize,
    pub warnings: Vec<String>,
    changes: Vec<Change>,
}
#[derive(serde::Serialize)]
struct Change {
    item: usize,
    #[serde(flatten)]
    edit: Edit,
}

#[derive(serde::Serialize)]
#[serde(untagged)]
enum Edit {
    Sound { preset: i64, sound: Box<str> },
    Flags { added: u32 },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Evidence<'a> {
    Sound(&'a str),
    Flags(u32),
    Conflict,
}

#[derive(Clone, Copy)]
pub enum Recovery {
    Audio,
    Flags,
}
impl Recovery {
    pub fn eligible(self, i: &Item) -> bool {
        !i.reserved_drawable
            && match self {
                Self::Audio => i.behavior.pending_durty_audio.is_some(),
                Self::Flags => i.durty_options.as_ref().is_some_and(|o| !o.reviewed),
            }
    }
}

impl RecoveryPlan {
    pub fn flag_summary(&self) -> String {
        let bits = self.changes.iter().fold(0, |mask, c| match c.edit {
            Edit::Flags { added } => mask | added,
            _ => mask,
        });
        pack::flags::names(bits)
    }
    pub fn apply(&self, items: &mut [Item]) {
        for change in &self.changes {
            let behavior = &mut items[change.item].behavior;
            match &change.edit {
                Edit::Sound { sound, .. } => {
                    behavior.audio = Some(sound.clone());
                    behavior.pending_durty_audio = None;
                }
                Edit::Flags { added } => behavior.flags |= *added,
            }
        }
    }
}

pub fn recovery_plan(items: &[Item], source: &Path, mode: Recovery) -> Result<RecoveryPlan> {
    let roots = super::recovery_roots(source)?;
    let (reference, warnings) = pack::scan_paths(&roots, "male")?;
    let mut plan = compare(items, &reference, mode)?;
    plan.resources = roots.len();
    plan.warnings = warnings;
    Ok(plan)
}

fn compare<'a>(items: &'a [Item], reference: &'a [Item], mode: Recovery) -> Result<RecoveryPlan> {
    let mut plan = RecoveryPlan::default();
    let mut wanted = HashSet::new();
    let mut candidates = HashMap::new();
    let mut hashes = HashMap::new();
    let mut fingerprint = |i: &'a Item| -> Result<_> {
        crate::progress::checkpoint()?;
        let hash = if let Some(hash) = hashes.get(&i.model) {
            *hash
        } else {
            let hash = digest(&i.model)?;
            hashes.insert(&i.model, hash);
            hash
        };
        Ok((&i.gender, &i.slot, hash))
    };
    for (index, item) in items.iter().enumerate() {
        if mode.eligible(item) {
            wanted.insert((&item.gender, &item.slot));
            let key = fingerprint(item)?;
            let (rows, _) = candidates.entry(key).or_insert_with(|| (Vec::new(), None));
            rows.push(index);
        }
    }
    // Include default values so a conflicting assignment cannot win by scan order.
    for item in reference {
        if item.reserved_drawable || !wanted.contains(&(&item.gender, &item.slot)) {
            continue;
        }
        let key = fingerprint(item)?;
        if let Some((_, evidence)) = candidates.get_mut(&key) {
            let value = match mode {
                Recovery::Audio => Evidence::Sound(item.behavior.sound()),
                Recovery::Flags => Evidence::Flags(item.behavior.flags),
            };
            if *evidence.get_or_insert(value) != value {
                *evidence = Some(Evidence::Conflict);
            }
        }
    }
    let known = pack::flags::options()
        .iter()
        .fold(0, |mask, (_, bit)| mask | bit);
    for (rows, evidence) in candidates.into_values() {
        let Some(value) = evidence else {
            plan.missing += rows.len();
            continue;
        };
        for item in rows {
            let behavior = &items[item].behavior;
            let edit = match value {
                Evidence::Conflict => {
                    plan.conflicts += 1;
                    continue;
                }
                Evidence::Sound("none" | "hash_00000000" | "") => {
                    plan.missing += 1;
                    continue;
                }
                Evidence::Sound(sound) => Edit::Sound {
                    preset: behavior.pending_durty_audio.unwrap(),
                    sound: sound.into(),
                },
                Evidence::Flags(0) => {
                    plan.missing += 1;
                    continue;
                }
                Evidence::Flags(flags) => {
                    let added = flags & known & !behavior.flags;
                    if added == 0 {
                        plan.unchanged += 1;
                        continue;
                    }
                    Edit::Flags { added }
                }
            };
            plan.changes.push(Change { item, edit });
        }
    }
    plan.changes.sort_unstable_by_key(|c| c.item);
    plan.matched = plan.changes.len();
    Ok(plan)
}

#[test]
fn sound_recovery_requires_consensus_and_preserves_other_behavior() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("test.ydd");
    std::fs::write(&path, b"model")?;
    let mut item = Item {
        model: path.to_string_lossy().into_owned(),
        gender: "male".into(),
        slot: "feet".into(),
        ..Default::default()
    };
    item.behavior.pending_durty_audio = Some(42);
    item.behavior.flags = 15;
    item.behavior.secondary_audio = Some(123);
    let mut source = item.clone();
    source.behavior = Default::default();
    let silent = source.clone();
    source.behavior.audio = Some("shoe_high_heels".into());
    let mut items = vec![item, source.clone()];
    assert_eq!(
        compare(
            &items,
            &[silent, source.clone(), source.clone()],
            Recovery::Audio
        )?
        .conflicts,
        1
    );
    let mut other = source.clone();
    other.gender = "female".into();
    assert_eq!(compare(&items, &[other], Recovery::Audio)?.missing, 1);
    let plan = compare(&items, &[source.clone(), source], Recovery::Audio)?;
    assert_eq!(plan.matched, 1);
    plan.apply(&mut items);
    assert_eq!(items[0].behavior.sound(), "shoe_high_heels");
    assert_eq!(items[0].behavior.pending_durty_audio, None);
    assert_eq!(items[0].behavior.flags, 15);
    assert_eq!(items[0].behavior.secondary_audio, Some(123));
    Ok(())
}

#[test]
fn reviewed_and_conflicting_flags_are_untouched() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("hat.ydd");
    std::fs::write(&file, b"helmet")?;
    let mut item = Item {
        slot: "p_head".into(),
        gender: "female".into(),
        model: file.to_string_lossy().into_owned(),
        ..Default::default()
    };
    item.durty_options = Some(Box::new(crate::dct::ImportedOptions {
        switches: vec!["Motorcycle helmet".into()],
        reviewed: false,
    }));
    item.behavior.flags = 2;
    let mut source = item.clone();
    source.behavior.flags = 4096 | 0x80000000;
    let mut reviewed = item.clone();
    reviewed.durty_options.as_mut().unwrap().reviewed = true;
    let mut items = vec![item.clone(), reviewed];
    assert_eq!(
        compare(&items, &[item, source.clone()], Recovery::Flags)?.conflicts,
        1
    );
    let plan = compare(&items, &[source], Recovery::Flags)?;
    assert_eq!(plan.flag_summary(), "Motorcycle helmet");
    plan.apply(&mut items);
    assert_eq!(items[0].behavior.flags, 4098);
    assert_eq!(items[1].behavior.flags, 2);
    Ok(())
}
