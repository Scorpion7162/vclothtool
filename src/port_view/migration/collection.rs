use super::*;

pub(super) const NAMES: [&str; 3] = ["collection", "collectionName", "collection_name"];
pub(super) const INDICES: [&str; 2] = ["collectionIndex", "collection_index"];
pub(super) const COMPONENTS: [&str; 2] = ["component_id", "componentId"];
pub(super) const PROPS: [&str; 2] = ["prop_id", "propId"];

/// Never silently update one spelling while leaving another stale.
pub(super) fn field<'a>(v: &'a Value, keys: &[&str]) -> Result<Option<&'a Value>> {
    let mut found = keys.iter().filter_map(|key| v.get(*key));
    let value = found.next();
    ensure!(found.next().is_none(), "Multiple spellings of {}", keys[0]);
    Ok(value)
}

fn prefix(gender: &str, slot: &str) -> &'static str {
    match (gender, slot.starts_with("p_")) {
        ("female", true) => "mp_f_freemode_01_p",
        ("female", false) => "mp_f_freemode_01",
        (_, true) => "mp_m_freemode_01_p",
        (_, false) => "mp_m_freemode_01",
    }
}

fn qualified(s: &str) -> bool {
    ["mp_f_freemode_01", "mp_m_freemode_01"].iter().any(|p| {
        s.strip_prefix(p)
            .is_some_and(|t| t.is_empty() || t.starts_with('_'))
    })
}

// A pack can itself have a suffix looking exactly like a full namespace.
// Refuse ambiguous rows instead of preferring one possible interpretation.
#[derive(Default)]
pub(super) struct Names(Vec<(&'static str, &'static str, String)>);

impl Names {
    pub(super) fn new(inv: &Inventory) -> Self {
        Self(
            inv.keys()
                .filter(|id| qualified(&id.collection))
                .map(|id| (id.gender, id.slot, &id.collection))
                .collect::<BTreeSet<_>>()
                .into_iter()
                .map(|(g, s, name)| (g, s, name.clone()))
                .collect(),
        )
    }

    pub(super) fn resolve(&self, name: &str, gender: &str, slot: &str) -> Result<(String, bool)> {
        let name = name.to_ascii_lowercase();
        if !qualified(&name) {
            return Ok((name, false));
        }
        ensure!(
            self.0
                .binary_search_by(|(g, s, n)| (*g, *s, n.as_str()).cmp(&(gender, slot, name.as_str())))
                .is_err(),
            "Ambiguous collection namespace"
        );
        let tail = name
            .strip_prefix(prefix(gender, slot))
            .context("Collection does not match the character or slot")?;
        if tail.is_empty() {
            return Ok((String::new(), true));
        }
        let local = tail
            .strip_prefix('_')
            .filter(|n| !n.is_empty())
            .context("Invalid collection namespace")?;
        Ok((local.to_owned(), true))
    }

    pub(super) fn display(&self, id: &Id, full: bool) -> Result<String> {
        let name = if full {
            let mut name = prefix(id.gender, id.slot).to_owned();
            if !id.collection.is_empty() {
                name.push('_');
                name.push_str(&id.collection);
            }
            name
        } else {
            id.collection.clone()
        };
        ensure!(
            self.resolve(&name, id.gender, id.slot)?.0 == id.collection,
            "Ambiguous destination collection"
        );
        Ok(name)
    }
}
