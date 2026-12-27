use crate::{pack::Item, texture::TextureEditor};
use anyhow::{Context, Result};
use std::{
    collections::{BTreeSet, HashMap},
    path::Path,
};

#[derive(Default)]
pub(crate) struct OverrideCheck {
    dictionaries: HashMap<String, HashMap<String, usize>>,
}

pub(crate) struct Stale {
    slot: Option<usize>,
    name: String,
    ambiguous: bool,
}

impl Stale {
    pub fn message(&self) -> String {
        let model = self.slot.map_or_else(
            || "Base model".to_owned(),
            |n| format!("Alternate {}", n + 1),
        );
        let reason = if self.ambiguous {
            "ambiguous"
        } else {
            "missing"
        };
        format!(
            "{model} texture '{}' is {reason}. Use Repair texture overrides or restore the original YDD.",
            self.name
        )
    }
    pub fn clear(self, item: &mut Item) {
        if let Some(n) = self.slot {
            if let Some(map) = item.build_alternate_encoding.get_mut(&n) {
                map.remove(&self.name);
                if map.is_empty() {
                    item.build_alternate_encoding.remove(&n);
                }
            }
            if let Some(limits) = item.build_alternate_limits.get_mut(&n) {
                limits.entries.remove(&self.name);
                if limits.is_empty() {
                    item.build_alternate_limits.remove(&n);
                }
            }
        } else {
            item.build_embedded_encoding.remove(&self.name);
            item.build_embedded_limits.remove(&self.name);
        }
    }
}

impl OverrideCheck {
    // Match the exporter's exact, case-sensitive dictionary lookup.
    fn inspect<'a>(
        &mut self,
        path: &str,
        slot: Option<usize>,
        keys: impl Iterator<Item = &'a String>,
        out: &mut Vec<Stale>,
    ) -> Result<()> {
        let mut keys = keys.peekable();
        if keys.peek().is_none() {
            return Ok(());
        }
        if !self.dictionaries.contains_key(path) {
            crate::progress::checkpoint()?;
            let entries = TextureEditor::entries(Path::new(path))
                .with_context(|| format!("Cannot check texture overrides in {path}"))?;
            if self.dictionaries.len() >= 256 {
                self.dictionaries.clear();
            }
            let mut counts = HashMap::new();
            for entry in entries {
                *counts.entry(entry).or_default() += 1;
            }
            self.dictionaries.insert(path.to_owned(), counts);
        }
        let counts = &self.dictionaries[path];
        for key in keys.collect::<BTreeSet<_>>() {
            let count = counts.get(key).copied().unwrap_or(0);
            if count != 1 {
                out.push(Stale {
                    slot,
                    name: key.clone(),
                    ambiguous: count > 1,
                });
            }
        }
        Ok(())
    }

    pub fn stale(&mut self, item: &Item) -> Result<Vec<Stale>> {
        let mut out = Vec::new();
        self.inspect(
            &item.model,
            None,
            item.build_embedded_encoding
                .keys()
                .chain(item.build_embedded_limits.keys()),
            &mut out,
        )?;
        for &n in item
            .build_alternate_encoding
            .keys()
            .chain(item.build_alternate_limits.keys())
            .collect::<BTreeSet<_>>()
        {
            let path = item
                .alternates
                .get(n)
                .context("Missing alternate for texture settings")?;
            let enc = item
                .build_alternate_encoding
                .get(&n)
                .into_iter()
                .flat_map(|map| map.keys());
            let limits = item
                .build_alternate_limits
                .get(&n)
                .into_iter()
                .flat_map(|v| v.entries.keys());
            self.inspect(path, Some(n), enc.chain(limits), &mut out)?;
        }
        Ok(out)
    }
}

#[test]
fn repair_keeps_valid_overrides_and_model_limits() -> Result<()> {
    let mut check = OverrideCheck::default();
    check.dictionaries.insert(
        "shared".into(),
        HashMap::from([("valid".into(), 1), ("duplicate".into(), 2)]),
    );
    let mut item = Item {
        model: "shared".into(),
        alternates: vec!["shared".into()],
        ..Default::default()
    };
    item.build_embedded_limits.insert("valid".into(), 512);
    item.build_embedded_limits.insert("duplicate".into(), 1024);
    item.build_embedded_encoding
        .insert("duplicate".into(), Default::default());
    let limits = item.build_alternate_limits.entry(0).or_default();
    limits.model = Some(512);
    limits.entries.insert("lost".into(), 1024);
    let stale = check.stale(&item)?;
    assert_eq!(stale.len(), 2);
    assert!(stale[0].message().contains("ambiguous"));
    for setting in stale {
        setting.clear(&mut item);
    }
    assert_eq!(item.build_embedded_limits["valid"], 512);
    assert!(item.build_embedded_encoding.is_empty());
    assert_eq!(item.build_alternate_limits[&0].model, Some(512));
    assert!(check.stale(&item)?.is_empty());
    Ok(())
}
