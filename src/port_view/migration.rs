use crate::{pack, progress};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

pub(crate) mod backup;
mod collection;
mod csv;
mod merged;

#[derive(Clone, Copy)]
pub enum MigrationMode {
    Plain,
    Optimised,
    Merged,
    Combined,
}
use collection::{COMPONENTS, INDICES, NAMES, PROPS};

type Hash = [u8; 32];
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
struct Id {
    gender: &'static str,
    collection: String,
    slot: &'static str,
    drawable: u32,
    texture: u8,
}

#[derive(Default)]
struct Garment {
    model: Option<Hash>,
    textures: BTreeMap<u8, Hash>,
}

fn parse(name: &str) -> Option<(Id, bool)> {
    let (stem, ext) = name.rsplit_once('.')?;
    let (namespace, asset) = stem.split_once('^')?;
    let (gender, tail) = if let Some(s) = namespace.strip_prefix("mp_f_freemode_01") {
        ("female", s)
    } else {
        ("male", namespace.strip_prefix("mp_m_freemode_01")?)
    };
    let slot = pack::SLOTS
        .iter()
        .copied()
        .find(|s| asset.strip_prefix(s).is_some_and(|v| v.starts_with('_')))?;
    let tail = if slot.starts_with("p_") {
        tail.strip_prefix("_p")?
    } else {
        tail
    };
    let collection = if tail.is_empty() {
        String::new()
    } else {
        tail.strip_prefix('_')?.to_owned()
    };
    let suffix = &asset[slot.len() + 1..];
    let (drawable, texture) = match ext {
        "ydd" => (
            suffix
                .strip_suffix("_r")
                .or_else(|| suffix.strip_suffix("_u"))
                .unwrap_or(suffix),
            0,
        ),
        "ytd" => {
            let (id, t) = suffix.strip_prefix("diff_")?.split_once('_')?;
            // Match the extended variations supported by pack::texture_letters.
            let texture = match t.split('_').next()?.as_bytes() {
                [letter] if letter.is_ascii_lowercase() => *letter - b'a',
                b"aa" => 26,
                b"ab" => 27,
                _ => return None,
            };
            (id, texture)
        }
        _ => return None,
    };
    Some((
        Id {
            gender,
            collection,
            slot,
            drawable: drawable.parse().ok()?,
            texture,
        },
        ext == "ytd",
    ))
}

type Signature = (&'static str, &'static str, Hash, Option<Hash>);
type Inventory = BTreeMap<Id, Signature>;

fn rows(inv: &pack::PortInventory) -> Result<(Inventory, Vec<String>)> {
    ensure!(!inv.paired, "Choose one edition of the resource at a time");
    let mut groups = BTreeMap::<Id, Garment>::new();
    let mut skipped = Vec::new();
    // Only accept streams directly under a reviewed manifest. A resource
    // name may itself be "legacy" or "enhanced".
    let roots: BTreeSet<_> = inv
        .files
        .iter()
        .filter_map(|(p, _)| {
            p.strip_suffix("fxmanifest.lua")
                .or_else(|| p.strip_suffix("__resource.lua"))
                .filter(|prefix| prefix.is_empty() || prefix.ends_with('/'))
        })
        .collect();
    for ((path, size), &hash) in inv.files.iter().zip(&inv.hashes) {
        let lower = path.to_ascii_lowercase().replace('\\', "/");
        let streamed = lower
            .match_indices("stream/")
            .any(|(start, _)| roots.contains(&path[..start]));
        if !(streamed && (lower.ends_with(".ydd") || lower.ends_with(".ytd"))) {
            continue;
        }
        let Some((mut id, texture)) = parse(lower.rsplit('/').next().unwrap_or("")) else {
            skipped.push(path.clone());
            continue;
        };
        ensure!(*size > 0, "Empty clothing asset {path}");
        let n = std::mem::take(&mut id.texture);
        let group = groups.entry(id).or_default();
        let duplicate = if texture {
            group.textures.insert(n, hash)
        } else {
            group.model.replace(hash)
        };
        ensure!(duplicate.is_none(), "Duplicate clothing slot at {path}");
    }
    let mut rows = Inventory::new();
    for (id, g) in groups {
        let Some(model) = g.model else {
            skipped.push(format!(
                "No model for {} {} {} {}",
                id.gender, id.collection, id.slot, id.drawable
            ));
            continue;
        };
        if g.textures.is_empty() {
            rows.insert(id.clone(), (id.gender, id.slot, model, None));
        }
        for (texture, data) in g.textures {
            rows.insert(
                Id {
                    texture,
                    ..id.clone()
                },
                (id.gender, id.slot, model, Some(data)),
            );
        }
    }
    ensure!(!rows.is_empty(), "No freemode clothing found in stream");
    Ok((rows, skipped))
}

#[derive(Serialize)]
struct Mapping {
    old: Id,
    new: Option<Id>,
    status: &'static str,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    report_steps: Vec<usize>,
}

type Links = BTreeMap<String, String>;

#[cfg(test)]
fn read_links(bytes: &[u8]) -> Result<Links> {
    Ok(read_optimisation(bytes)?.0)
}

fn read_optimisation(
    bytes: &[u8],
) -> Result<(
    Links,
    Vec<pack::impact::MergeGroup>,
    [pack::impact::MergeLayout; 2],
)> {
    #[derive(serde::Deserialize)]
    struct Optimisation {
        variation_links: Vec<[String; 2]>,
        #[serde(default)]
        merge_groups: Vec<pack::impact::MergeGroup>,
        #[serde(default)]
        merge_layout: [pack::impact::MergeLayout; 2],
    }
    let report: Optimisation = serde_json::from_slice(bytes).context(
        "Choose optimisation.json from a completed pack optimisation with variation links",
    )?;
    let mut links = Links::new();
    for [original, converted] in report.variation_links {
        ensure!(
            [&original, &converted]
                .into_iter()
                .all(|key| key.len() == 64
                    && key
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())),
            "Invalid variation digest"
        );
        ensure!(
            links.insert(original, converted).is_none(),
            "Conflicting optimisation links"
        );
    }
    ensure!(
        !links.is_empty() || !report.merge_groups.is_empty(),
        "No converted variations or merge mappings in this optimisation report"
    );
    Ok((links, report.merge_groups, report.merge_layout))
}

fn read_merge(
    bytes: &[u8],
) -> Result<(
    Vec<pack::impact::MergeGroup>,
    [pack::impact::MergeLayout; 2],
)> {
    let mut report = checked_json(bytes)?;
    let version = report["version"].as_u64();
    let layout = match report.get_mut("merge_layout") {
        Some(value) => serde_json::from_value(value.take())?,
        None if version == Some(1) => Default::default(),
        None => anyhow::bail!("Missing merge collection layout"),
    };
    let groups: Vec<pack::impact::MergeGroup> = match version {
        Some(1) => {
            ensure!(report.get("merge_groups").is_none(), "Mixed merge mapping versions");
            vec![serde_json::from_value(report)?]
        }
        Some(2) => {
            ensure!(
                ["mappings", "keep_before", "keep_after", "gender", "slot"]
                    .iter()
                    .all(|key| report.get(*key).is_none()),
                "Mixed merge mapping versions"
            );
            let entries = report.get_mut("merge_groups").context("Missing merge groups")?;
            let rows = entries.as_array().context("Expected a list of merge groups")?;
            ensure!(
                rows.iter().all(|row| row.get("merge_groups").is_none()
                    && row.get("merge_layout").is_none()),
                "Nested merge mapping"
            );
            serde_json::from_value(entries.take())?
        }
        _ => anyhow::bail!("Unsupported merge mapping version"),
    };
    ensure!(!groups.is_empty(), "Empty merge mapping");
    let mut owners = BTreeMap::new();
    for (index, group) in groups.iter().enumerate() {
        ensure!(group.version == 1 && !group.mappings.is_empty(), "Unsupported or empty merge group");
        for entry in &group.mappings {
            ensure!(
                *owners.entry(entry.source_row).or_insert(index) == index,
                "A garment appears in multiple merge groups"
            );
        }
    }
    Ok((groups, layout))
}

fn signature_key(&(gender, slot, model, texture): &Signature) -> String {
    crate::pack_optimise::variation_key(gender, slot, &model, texture.as_ref())
}

#[cfg(test)]
fn compare(old: &Inventory, new: &Inventory) -> Vec<Mapping> {
    compare_with_reports(old, new, &[])
}

#[cfg(test)]
fn compare_with_links(old: &Inventory, new: &Inventory, links: &Links) -> Vec<Mapping> {
    compare_with_reports(old, new, std::slice::from_ref(links))
}

// Reports can arrive in any picker order. One pass can convert a variation
// only once. Never choose between branches or multiple reachable garments.
fn trace<'a>(
    key: &Signature,
    reports: &[Links],
    lookup: impl Fn(&str) -> Option<&'a [&'a Id]>,
) -> (Option<Id>, &'static str, Vec<usize>) {
    let start = signature_key(key);
    let mut current = start.as_str();
    let mut steps = Vec::new();
    let mut used = 0u32;
    let mut visited = BTreeSet::from([current]);
    let mut matched = None;
    loop {
        let mut next = None;
        let mut sources = 0u32;
        for (i, report) in reports.iter().enumerate() {
            if used & (1 << i) != 0 {
                continue;
            }
            let Some(to) = report.get(current).map(String::as_str) else {
                continue;
            };
            if to == current {
                continue;
            }
            if next.is_some_and(|v| v != to) {
                return (None, "conflicting_reports", Vec::new());
            }
            next = Some(to);
            sources |= 1 << i;
        }
        let Some(to) = next else { break };
        if !visited.insert(to) {
            return (None, "cyclic_reports", Vec::new());
        }
        used |= sources;
        steps.push(sources.trailing_zeros() as usize + 1);
        current = to;
        if let Some(ids) = lookup(current) {
            let [only] = ids else {
                return (None, "ambiguous", Vec::new());
            };
            if matched.is_some() {
                return (None, "ambiguous", Vec::new());
            }
            matched = Some((Some((*only).clone()), "optimised", steps.clone()));
        }
    }
    matched.unwrap_or((None, "missing_or_modified", Vec::new()))
}

fn compare_with_reports(old: &Inventory, new: &Inventory, reports: &[Links]) -> Vec<Mapping> {
    let mut converted = BTreeMap::<_, Vec<&Id>>::new();
    if !reports.is_empty() {
        for (id, key) in new {
            converted
                .entry((id.gender, id.slot, key.3.is_some(), signature_key(key)))
                .or_default()
                .push(id);
        }
    }
    let mut index = BTreeMap::<_, Vec<&Id>>::new();
    for (id, key) in new {
        index.entry(key).or_default().push(id);
    }
    old.iter()
        .map(|(id, key)| {
            let (target, status, report_steps) = if new.get(id) == Some(key) {
                (Some(id.clone()), "unchanged", Vec::new())
            } else {
                match index.get(key).map(Vec::as_slice) {
                    Some([only]) => (Some((*only).clone()), "moved", Vec::new()),
                    None if !reports.is_empty() => trace(key, reports, |digest| {
                        converted
                            .get(&(id.gender, id.slot, key.3.is_some(), digest.to_owned()))
                            .map(Vec::as_slice)
                    }),
                    None => (None, "missing_or_modified", Vec::new()),
                    _ => (None, "ambiguous", Vec::new()),
                }
            };
            Mapping {
                old: id.clone(),
                new: target,
                status,
                report_steps,
            }
        })
        .collect()
}

// The runtime combines collections in load order. Never infer a global base
// from folder order. Bases are optional and supplied by the server operator.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Base {
    gender: String,
    slot: String,
    collection: String,
    first: u32,
    count: u32,
}
#[derive(serde::Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Bases {
    old: Vec<Base>,
    new: Vec<Base>,
}
impl Bases {
    // Checked ranges cannot overlap. Keep both lookup orders in the input
    // vectors so every appearance record can reuse them without a second index.
    fn prepare(&mut self) -> Result<()> {
        self.check()?;
        self.old.sort_unstable_by(|a, b| a.old_key().cmp(&b.old_key()));
        self.new.sort_unstable_by(|a, b| a.new_key().cmp(&b.new_key()));
        Ok(())
    }

    fn previous(&self, gender: &str, slot: &str, drawable: u32) -> Option<&Base> {
        let end = self.old.partition_point(|b| b.old_key() <= (gender, slot, drawable));
        self.old[..end].last().filter(|b| {
            b.gender == gender && b.slot == slot && drawable < b.first + b.count
        })
    }

    fn destination(&self, id: &Id) -> Option<&Base> {
        let key = (id.gender, id.slot, id.collection.as_str());
        let i = self.new.binary_search_by(|b| b.new_key().cmp(&key)).ok()?;
        self.new.get(i).filter(|b| id.drawable < b.count)
    }

    fn check(&self) -> Result<()> {
        for side in [&self.old, &self.new] {
            let mut ranges = BTreeMap::<_, BTreeMap<u32, u32>>::new();
            let mut seen = BTreeSet::new();
            for b in side {
                ensure!(
                    matches!(b.gender.as_str(), "male" | "female")
                        && pack::SLOTS.contains(&b.slot.as_str())
                        && b.count > 0,
                    "Invalid gender, slot or count in collection offsets"
                );
                let key = (&b.gender, &b.slot);
                ensure!(
                    seen.insert((key, &b.collection)),
                    "Repeated collection offset"
                );
                let end = b.first.checked_add(b.count).context("Offset overflow")?;
                let group = ranges.entry(key).or_default();
                ensure!(
                    !group
                        .range(..end)
                        .next_back()
                        .is_some_and(|(_, v)| *v > b.first),
                    "Overlapping collection offsets"
                );
                group.insert(b.first, end);
            }
        }
        Ok(())
    }
}

impl Base {
    fn old_key(&self) -> (&str, &str, u32) {
        (&self.gender, &self.slot, self.first)
    }

    fn new_key(&self) -> (&str, &str, &str) {
        (&self.gender, &self.slot, &self.collection)
    }
}

#[derive(Default)]
struct Review<'a> {
    records: Vec<super::RecordImpact>,
    held: BTreeSet<String>,
    namespaces: [collection::Names; 2],
    map: BTreeMap<&'a Id, &'a Mapping>,
    hair_genders: BTreeSet<&'static str>,
    bases: Bases,
    issues: Vec<Value>,
    edits: Vec<AppearanceEdit>,
    checked: usize,
}

#[derive(PartialEq, Serialize)]
struct AppearanceEdit {
    held_back: bool,
    path: String,
    slot: &'static str,
    gender: Option<&'static str>,
    old: AppearanceId,
    new: AppearanceId,
}

#[derive(PartialEq, Serialize)]
struct AppearanceId {
    // A separate local index means the drawable carries the global ID.
    #[serde(skip_serializing_if = "Option::is_none")]
    collection_index: Option<u32>,
    collection: Option<String>,
    drawable: u32,
    texture: u8,
}

fn gender(v: &Value) -> Option<&'static str> {
    match v.as_str()? {
        "mp_m_freemode_01" | "male" | "m" => Some("male"),
        "mp_f_freemode_01" | "female" | "f" => Some("female"),
        _ => None,
    }
}
fn model_gender(v: &Value) -> Option<&'static str> {
    if let Some(name) = v.as_str() {
        if name.eq_ignore_ascii_case("mp_m_freemode_01") {
            return Some("male");
        }
        if name.eq_ignore_ascii_case("mp_f_freemode_01") {
            return Some("female");
        }
        if let Some(g) = gender(v) {
            return Some(g);
        }
    }
    let raw = v.as_i64().or_else(|| v.as_str()?.parse().ok())?;
    let id = u32::try_from(raw)
        .ok()
        .or_else(|| i32::try_from(raw).ok().map(|n| n as u32))?;
    if id == pack::hash("mp_m_freemode_01") {
        Some("male")
    } else if id == pack::hash("mp_f_freemode_01") {
        Some("female")
    } else {
        None
    }
}

fn number(v: &Value) -> Option<u32> {
    if let Some(s) = v.as_str() {
        return s
            .bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| s.parse().ok())
            .flatten();
    }
    v.as_u64()?.try_into().ok()
}

fn unequipped(v: &Value) -> bool {
    v == -1 || v.as_str() == Some("-1")
}

fn update_number(value: &mut Value, next: u32) {
    if number(value) == Some(next) {
        return;
    }
    *value = match value.as_str() {
        Some(text) if text.starts_with('0') && text.len() > 1 => {
            let digits = next.to_string();
            Value::String("0".repeat(text.len().saturating_sub(digits.len())) + &digits)
        }
        Some(_) => Value::String(next.to_string()),
        None => next.into(),
    };
}

// Missing identity can be inherited. An explicit unknown or conflicting
// identity invalidates the entire subtree, even if a child supplies a sex.
fn identity(v: &Value, mut inherited: Option<&'static str>) -> Result<Option<&'static str>> {
    for field in [
        v.get("model").map(model_gender),
        v.get("gender").map(gender),
        v.get("sex").map(|sex| match number(sex) {
            Some(0) => Some("male"),
            Some(1) => Some("female"),
            _ => None,
        }),
    ]
    .into_iter()
    .flatten()
    {
        let explicit = field.context("Unknown freemode model, gender or sex")?;
        ensure!(
            inherited.is_none_or(|g| g == explicit),
            "Conflicting freemode identities"
        );
        inherited = Some(explicit);
    }
    Ok(inherited)
}

impl Review<'_> {
    fn remap(
        &self,
        v: &Value,
        g: Option<&'static str>,
        slot: &'static str,
        key: &str,
    ) -> Result<(AppearanceId, AppearanceId)> {
        let gender = g.context("Missing freemode gender or model")?;
        let drawable = number(&v[key]).context("Invalid drawable")?;
        let texture = u8::try_from(number(&v["texture"]).context("Invalid texture")?)?;
        let name = collection::field(v, &NAMES)?
            .map(|c| c.as_str().context("Invalid collection"))
            .transpose()?;
        let index = collection::field(v, &INDICES)?
            .map(|c| number(c).context("Invalid collection index"))
            .transpose()?;
        ensure!(
            index.is_none() || name.is_some(),
            "Collection index without a collection name"
        );
        let old = AppearanceId {
            drawable,
            texture,
            collection: name.map(str::to_owned),
            collection_index: index,
        };
        let (named, full) = name
            .map(|c| self.namespaces[0].resolve(c, gender, slot))
            .transpose()?
            .unzip();
        let global = name.is_none() || index.is_some();
        let (collection, local) = if global {
            let base = self
                .bases
                .previous(gender, slot, drawable)
                .context("Global ID needs an old collection offset")?;
            let local = drawable - base.first;
            if let Some(index) = index {
                ensure!(
                    named.as_ref() == Some(&base.collection) && local == index,
                    "Global drawable and collection index disagree"
                );
            }
            (base.collection.clone(), local)
        } else {
            (named.context("Missing collection")?, drawable)
        };
        let row = self
            .map
            .get(&Id {
                gender,
                slot,
                collection,
                drawable: local,
                texture,
            })
            .context("Outside the old resource or unknown texture")?;
        let next = row.new.as_ref().context(row.status)?;
        let drawable = if global {
            let base = self
                .bases
                .destination(next)
                .context("Global ID needs a new collection offset")?;
            base.first + next.drawable
        } else {
            next.drawable
        };
        let collection = full
            .map(|qualified| self.namespaces[1].display(next, qualified))
            .transpose()?;
        let collection = if row.old.collection == next.collection {
            old.collection.clone()
        } else {
            collection
        };
        let new = AppearanceId {
            drawable,
            texture: next.texture,
            collection,
            collection_index: index.map(|_| next.drawable),
        };
        Ok((old, new))
    }

    fn walk(
        &mut self,
        v: &mut Value,
        inherited: Option<&'static str>,
        path: &str,
        depth: usize,
    ) -> Result<()> {
        // Only the top-level export array separates records. Nested arrays
        // of components, props or outfits belong to the same database row.
        if let Some(records) = v.as_array_mut() {
            for (index, item) in records.iter_mut().enumerate() {
                self.record(item, inherited, &format!("{path}/{index}"), depth + 1)?;
            }
            Ok(())
        } else {
            self.record(v, inherited, path, depth)
        }
    }

    fn record(
        &mut self,
        v: &mut Value,
        inherited: Option<&'static str>,
        path: &str,
        depth: usize,
    ) -> Result<()> {
        progress::checkpoint()?;
        if self.held.contains(path) {
            return Ok(());
        }
        let start = self.edits.len();
        let issues = self.issues.len();
        let checked = self.checked;
        self.walk_fields(v, inherited, path, depth, None)?;
        if self.issues.len() > issues && self.edits.len() > start {
            self.held.insert(path.to_owned());
            for edit in &mut self.edits[start..] {
                edit.held_back = true;
            }
        } else if self.checked == checked && self.issues.len() == issues {
            self.issues
                .push(json!({"path":path,"reason":"No supported clothing entries recognised"}));
        }
        if issues < self.issues.len() || start < self.edits.len() {
            // Keep names local to the review. A path alone cannot be used as
            // a substring filter because /1 would include /10, /11 and so on.
            let label = ["outfit_name", "outfitName", "outfitname", "label", "name"]
                .into_iter()
                .filter_map(|key| v.get(key)?.as_str())
                .find(|name| !name.trim().is_empty())
                .map(|name| {
                    name.chars()
                        .take(96)
                        .map(|c| if c.is_control() { ' ' } else { c })
                        .collect::<String>()
                });
            let location = if path.is_empty() { "Root record" } else { path };
            self.records.push(super::RecordImpact {
                title: label.map_or_else(
                    || location.to_owned(),
                    |name| format!("{location} · {name}"),
                ),
                ranges: [issues..self.issues.len(), start..self.edits.len()],
            });
        }
        Ok(())
    }

    fn walk_fields(
        &mut self,
        v: &mut Value,
        inherited: Option<&'static str>,
        path: &str,
        depth: usize,
        field: Option<&str>,
    ) -> Result<()> {
        ensure!(depth <= 64, "Nested appearance data exceeds 64 levels");
        progress::checkpoint()?;
        let expected = match field {
            Some("components") => Some(("component", COMPONENTS)),
            Some("props") => Some(("prop", PROPS)),
            _ => None,
        };
        if let Some(arr) = v.as_array_mut() {
            for (i, item) in arr.iter_mut().enumerate() {
                let pointer = format!("{path}/{i}");
                if let Some((kind, keys)) = expected
                    && !keys.iter().any(|key| item.get(*key).is_some())
                {
                    // Never interpret a prop as a component or vice versa. Allow
                    // nested named outfits, but flag unrecognised siblings even
                    // when another member of the record migrated successfully.
                    let before = (self.checked, self.issues.len());
                    if item.is_object()
                        && ["drawable", "item", "texture"]
                            .iter()
                            .chain(&COMPONENTS)
                            .chain(&PROPS)
                            .all(|key| item.get(*key).is_none())
                    {
                        self.walk_fields(item, inherited, &pointer, depth + 1, None)?;
                    }
                    if before == (self.checked, self.issues.len()) {
                        self.issues.push(json!({
                            "path":pointer,"reason":format!("Missing {kind} ID")
                        }));
                    }
                    continue;
                }
                self.walk_fields(item, inherited, &pointer, depth + 1, None)?;
            }
            return Ok(());
        }
        if !v.is_object() {
            return Ok(());
        }
        // Sparse Lua tables are exported as objects rather than arrays.
        // A numeric key is a table position, never proof of a clothing slot.
        if let Some((kind, keys)) = expected
            && !keys.iter().any(|key| v.get(*key).is_some())
            && ["drawable", "item", "texture"]
                .iter()
                .chain(&COMPONENTS)
                .chain(&PROPS)
                .any(|key| v.get(*key).is_some())
        {
            self.issues.push(json!({
                "path":path,"reason":format!("Missing {kind} ID")
            }));
            return Ok(());
        }
        let g = match identity(v, inherited) {
            Ok(g) => g,
            Err(e) => {
                self.issues
                    .push(json!({"path":path,"reason":e.to_string()}));
                return Ok(());
            }
        };
        // qb-clothing uses named fields, ESX skinchanger uses numbered pairs.
        // Hybrid entries also carry an explicit slot which must agree.
        const NAMED_SLOTS: [(&str, &str, &str); 16] = [
            ("hair", "hair", "hair"),
            ("pants", "pants", "lowr"),
            ("torso2", "torso", "jbib"),
            ("t-shirt", "tshirt", "accs"),
            ("shoes", "shoes", "feet"),
            ("mask", "mask", "berd"),
            ("accessory", "chain", "teef"),
            ("bag", "bags", "hand"),
            ("vest", "bproof", "task"),
            ("decals", "decals", "decl"),
            ("hat", "helmet", "p_head"),
            ("glass", "glasses", "p_eyes"),
            ("ear", "ears", "p_ears"),
            ("watch", "watches", "p_lwrist"),
            ("bracelet", "bracelets", "p_rwrist"),
            ("arms", "arms", "uppr"),
        ];
        let mut slots = COMPONENTS
            .iter()
            .map(|k| (k, 0, 12))
            .chain(PROPS.iter().map(|k| (k, 12, 13)))
            .filter(|(k, _, _)| v.get(**k).is_some());
        if let Some((k, offset, len)) = slots.next() {
            if slots.next().is_some() {
                self.issues
                    .push(json!({"path":path,"reason":"Multiple component or prop IDs present"}));
            } else if let Some(idx) = number(&v[*k]).filter(|idx| *idx < len) {
                let slot = pack::SLOTS[offset + idx as usize];
                let named_slot = NAMED_SLOTS
                    .into_iter()
                    .find(|(name, _, _)| Some(*name) == field);
                if let Some((name, _, named)) = named_slot
                    && named != slot
                {
                    self.issues.push(json!({
                        "path":path, "slot":slot,
                        "reason":format!("Field {name} expects {named} but {k} identifies {slot}")
                    }));
                } else {
                    let key = if named_slot.is_some() && v.get("item").is_some() {
                        "item"
                    } else if field == Some("hair") && v.get("style").is_some() {
                        "style"
                    } else {
                        "drawable"
                    };
                    self.entry(v, g, slot, key, path);
                }
            } else {
                self.issues
                    .push(json!({"path":path,"reason":"Invalid component or prop index"}));
            }
            return Ok(());
        }
        for (qb, esx, slot) in NAMED_SLOTS {
            if let Some(child) = v.get_mut(qb)
                && (child.get("item").is_some()
                    || (qb == "hair" && child.get("style").is_some())
                    || (child.get("texture").is_some() && child.get("style").is_none()))
                && let Ok(child_gender) = identity(child, g)
                && !COMPONENTS
                    .iter()
                    .chain(&PROPS)
                    .any(|k| child.get(*k).is_some())
            {
                // The recursive walk below reports blocked child identities.
                let key = if qb == "hair" && child.get("style").is_some() {
                    "style"
                } else {
                    "item"
                };
                self.entry(child, child_gender, slot, key, &format!("{path}/{qb}"));
            }
            let k = if esx == "arms" && (v["arms"].is_number() || v["arms"].is_string()) {
                if v.get("arms_1").is_some() {
                    self.issues.push(json!({
                        "path":format!("{path}/arms"), "slot":slot,
                        "reason":"Both arms and arms_1 are present. Choose one drawable field."
                    }));
                    continue;
                }
                "arms".to_owned()
            } else {
                format!("{esx}_1")
            };
            let t = format!("{esx}_2");
            if v.get(&k).is_some() && v.get(&t).is_some() {
                let mut entry = json!({"item":v[&k],"texture":v[&t]});
                self.entry(&mut entry, g, slot, "item", &format!("{path}/{k}"));
                v[&k] = entry["item"].take();
                v[&t] = entry["texture"].take();
            } else if (v.get(&k).is_some() || v.get(&t).is_some()) && !unequipped(&v[&k]) {
                let (present, missing) = if v.get(&k).is_some() {
                    (&k, &t)
                } else {
                    (&t, &k)
                };
                self.issues.push(json!({
                    "path":format!("{path}/{present}"), "slot":slot,
                    "reason":format!("Incomplete clothing pair. Missing {missing}")
                }));
            }
        }
        if let Some(obj) = v.as_object_mut() {
            for (k, item) in obj {
                let sparse =
                    expected.is_some() && !k.is_empty() && k.bytes().all(|c| c.is_ascii_digit());
                if !item.is_object()
                    && !item.is_array()
                    && !sparse
                    && !matches!(
                        k.as_str(),
                        "skin"
                            | "appearance"
                            | "outfit"
                            | "components"
                            | "props"
                            | "outfitData"
                            | "outfitdata"
                            | "outfit_data"
                            | "data"
                    )
                {
                    continue;
                }
                let pointer = format!("{path}/{}", k.replace('~', "~0").replace('/', "~1"));
                let child_field = if sparse { field } else { Some(k.as_str()) };
                let before_slot = (self.checked, self.issues.len());
                let mut empty_slot = sparse && item.get("drawable").is_some_and(unequipped);
                if let Some(text) = item.as_str() {
                    match checked_json(text.as_bytes()) {
                        Ok(mut nested) => {
                            empty_slot = sparse && nested.get("drawable").is_some_and(unequipped);
                            let before = self.edits.len();
                            self.walk_fields(&mut nested, g, &pointer, depth + 1, child_field)?;
                            if self.edits.len() > before {
                                *item = Value::String(serde_json::to_string(&nested)?);
                            }
                        }
                        Err(e) => self.issues.push(
                            json!({"path":pointer,"reason":format!("Invalid nested JSON: {e}")}),
                        ),
                    }
                } else {
                    self.walk_fields(item, g, &pointer, depth + 1, child_field)?;
                }
                if sparse && !empty_slot && before_slot == (self.checked, self.issues.len()) {
                    self.issues.push(json!({
                        "path":pointer,"reason":"Unrecognised clothing entry"
                    }));
                }
            }
        }
        Ok(())
    }

    fn entry(
        &mut self,
        v: &mut Value,
        g: Option<&'static str>,
        slot: &'static str,
        key: &str,
        path: &str,
    ) {
        // Hybrid exports can contain both qb-clothing and component IDs.
        // They share one texture, so rewriting just one drawable corrupts the other.
        if slot == "hair"
            && v.get("style").is_some()
            && (v.get("item").is_some() || v.get("drawable").is_some())
        {
            self.issues.push(json!({
                "path":path, "slot":slot,
                "reason":"Multiple hair drawable fields. Choose one of style, item or drawable."
            }));
            return;
        }
        if v.get("item").is_some() && v.get("drawable").is_some() {
            self.issues.push(json!({
                "path":path, "slot":slot,
                "reason":"Both item and drawable are present. Choose one drawable field."
            }));
            return;
        }
        // Full appearance records include base-game hairstyles even when
        // the resource being migrated contains no hair for this character.
        if key == "style"
            && g.map_or(self.hair_genders.is_empty(), |gender| {
                !self.hair_genders.contains(gender)
            })
        {
            return;
        }
        if unequipped(&v[key]) {
            return;
        }
        self.checked += 1;
        match self.remap(v, g, slot, key) {
            Ok((old, new)) => {
                if old != new {
                    update_number(&mut v[key], new.drawable);
                    update_number(&mut v["texture"], u32::from(new.texture));
                    if let Some(s) = &new.collection {
                        for key in NAMES {
                            if let Some(field) = v.get_mut(key) {
                                *field = Value::String(s.clone());
                            }
                        }
                    }
                    if let Some(index) = new.collection_index {
                        for key in INDICES {
                            if let Some(field) = v.get_mut(key) {
                                update_number(field, index);
                            }
                        }
                    }
                    self.edits.push(AppearanceEdit {
                        held_back: false,
                        path: path.into(),
                        slot,
                        gender: g,
                        old,
                        new,
                    });
                }
            }
            Err(e) => self
                .issues
                .push(json!({"path":path,"slot":slot,"reason":e.to_string()})),
        }
    }
}

// Compare decimal values exactly, allowing harmless changes such as 0.50
// becoming 0.5 or 1e-3 becoming 0.001 in the JSON writer.
fn decimal_parts(token: &str) -> Option<(bool, String, i64)> {
    let negative = token.starts_with('-');
    let unsigned = token.trim_start_matches('-');
    let (mantissa, exponent) = match unsigned.split_once(['e', 'E']) {
        Some((m, e)) => (m, e.parse::<i64>().ok()?),
        None => (unsigned, 0),
    };
    let fraction = mantissa.split_once('.').map_or(0, |(_, f)| f.len());
    let digits = mantissa.replace('.', "");
    let trimmed = digits.trim_end_matches('0');
    if trimmed.is_empty() {
        return Some((negative, String::new(), 0));
    }
    let power = exponent
        .checked_sub(fraction as i64)?
        .checked_add((digits.len() - trimmed.len()) as i64)?;
    Some((negative, trimmed.trim_start_matches('0').to_owned(), power))
}

fn field_count(value: &Value) -> usize {
    match value {
        Value::Object(map) => map.len() + map.values().map(field_count).sum::<usize>(),
        Value::Array(items) => items.iter().map(field_count).sum(),
        _ => 0,
    }
}

fn checked_json(bytes: &[u8]) -> Result<Value> {
    let value: Value = serde_json::from_slice(bytes)?;
    // After syntax validation every unquoted colon represents exactly one
    // field. A shorter parsed tree means a duplicate key was silently dropped,
    // including escaped aliases such as "id" and "\u0069d".
    let mut fields = 0;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                i += 1;
                while bytes[i] != b'"' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                i += 1;
            }
            b'-' | b'0'..=b'9' => {
                let start = i;
                while i < bytes.len()
                    && matches!(bytes[i], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
                {
                    i += 1;
                }
                let token = std::str::from_utf8(&bytes[start..i])?;
                if token.contains(['.', 'e', 'E']) {
                    let written = serde_json::from_str::<serde_json::Number>(token)?.to_string();
                    if token != written {
                        let exact = decimal_parts(token)
                            .context("Decimal exponent outside supported range")?;
                        ensure!(
                            Some(exact) == decimal_parts(&written),
                            "Number at byte {start} would lose precision"
                        );
                    }
                } else if token.len() >= 19 {
                    ensure!(
                        token.parse::<u64>().is_ok() || token.parse::<i64>().is_ok(),
                        "Integer at byte {start} exceeds the supported range. Export large IDs as strings"
                    );
                }
            }
            other => {
                fields += usize::from(other == b':');
                i += 1;
            }
        }
    }
    ensure!(fields == field_count(&value), "Duplicate JSON field name");
    Ok(value)
}

fn read_json(path: &Path) -> Result<Vec<u8>> {
    use std::io::Read;
    const MAX: u64 = 64 * 1024 * 1024;
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= MAX,
        "Split exports larger than 64 MiB before inspection"
    );
    Ok(bytes)
}

// Keep each database row on its original physical line. Untouched rows,
// blank lines and line endings survive byte for byte in the candidate.
fn convert_lines(original: &[u8], review: &mut Review<'_>, mut out: impl Write) -> Result<()> {
    let mut records = 0;
    for (index, line) in original.split_inclusive(|b| *b == b'\n').enumerate() {
        if line.iter().all(u8::is_ascii_whitespace) {
            out.write_all(line)?;
            continue;
        }
        let n = index + 1;
        let mut record = checked_json(line).with_context(|| format!("Invalid JSON on line {n}"))?;
        ensure!(record.is_object(), "Expected one JSON object on line {n}");
        let before = review.edits.len();
        let path = format!("/line/{n}");
        review.walk(&mut record, None, &path, 0)?;
        if before == review.edits.len() {
            out.write_all(line)?;
        } else {
            serde_json::to_writer(&mut out, &record)?;
            if line.ends_with(b"\r\n") {
                out.write_all(b"\r\n")?;
            } else if line.ends_with(b"\n") {
                out.write_all(b"\n")?;
            }
        }
        records += 1;
    }
    ensure!(records > 0, "No JSON Lines records found");
    out.flush()?;
    Ok(())
}

#[cfg(test)]
fn run(
    old: &Path,
    new: &Path,
    db: Option<&Path>,
    offsets: Option<&Path>,
    dest: &Path,
) -> Result<String> {
    run_with_reports(old, new, db, offsets, &[], None, dest).map(|r| r.summary)
}

fn write_candidate(
    original: &[u8],
    format: &str,
    candidate: &Path,
    review: &mut Review<'_>,
) -> Result<()> {
    if format == "json" {
        let mut outfits = checked_json(original)?;
        ensure!(
            outfits.is_array() || outfits.is_object(),
            "Expected a JSON array or object"
        );
        review.walk(&mut outfits, None, "", 0)?;
        if review.edits.is_empty() {
            fs::write(candidate, original)?;
        } else {
            fs::write(candidate, serde_json::to_vec_pretty(&outfits)?)?;
        }
    } else if matches!(format, "csv" | "tsv") {
        csv::convert(
            original,
            format == "tsv",
            review,
            BufWriter::new(fs::File::create(candidate)?),
        )?;
    } else {
        convert_lines(
            original,
            review,
            BufWriter::new(fs::File::create(candidate)?),
        )?;
    }
    Ok(())
}

fn run_with_reports(
    old: &Path,
    new: &Path,
    db: Option<&Path>,
    offsets: Option<&Path>,
    optimisation: &[PathBuf],
    merge: Option<&Path>,
    dest: &Path,
) -> Result<super::Results> {
    let mut result = super::Results::default();
    migrate_files(
        old,
        new,
        db,
        offsets,
        (optimisation, merge),
        dest,
        Some(&mut result),
    )?;
    Ok(result)
}

pub(crate) fn migrate_files(
    old: &Path,
    new: &Path,
    db: Option<&Path>,
    offsets: Option<&Path>,
    (optimisation, merge): (&[PathBuf], Option<&Path>),
    dest: &Path,
    desktop: Option<&mut super::Results>,
) -> Result<Value> {
    let parent = dest
        .parent()
        .context("Missing destination parent")?
        .canonicalize()?;
    ensure!(
        !dest.try_exists()?
            && !parent.starts_with(old.canonicalize()?)
            && !parent.starts_with(new.canonicalize()?),
        "Choose a new folder outside both resources"
    );
    let (before, old_skipped, old_inventory) = {
        let source = pack::migration_inventory(old, None).context("Reading old clothing resource")?;
        let (rows, skipped) = rows(&source)?;
        (rows, skipped, source.review_id)
    };
    let (after, new_skipped, new_inventory) = {
        let target = pack::migration_inventory(new, None).context("Reading new clothing resource")?;
        let (rows, skipped) = rows(&target)?;
        (rows, skipped, target.review_id)
    };
    let mut inputs = Vec::new();
    let stage = tempfile::tempdir_in(parent)?;
    let dir = stage.path();
    let rollback = dir.join("rollback");
    fs::create_dir(&rollback)?;
    ensure!(
        optimisation.len() <= 32,
        "Select up to 32 optimisation reports"
    );
    let mut reports = Vec::new();
    let mut report_paths = Vec::new();
    let mut groups = Vec::new();
    let mut layout = Default::default();
    let mut total_bytes = 0;
    for (i, path) in optimisation.iter().enumerate() {
        progress::checkpoint()?;
        let bytes = read_json(path)?;
        total_bytes += bytes.len();
        ensure!(
            total_bytes <= 256 * 1024 * 1024,
            "Selected reports exceed 256 MiB"
        );
        let (links, automatic, collections) =
            read_optimisation(&bytes).with_context(|| format!("Reading {}", path.display()))?;
        if !automatic.is_empty() {
            ensure!(
                groups.is_empty() && merge.is_none(),
                "Compare each merge operation separately using the exports before and after it"
            );
            groups = automatic;
            layout = collections;
        }
        reports.push(links);
        let name = if i == 0 {
            "rollback/optimisation.json".to_owned()
        } else {
            format!("rollback/optimisation-{:02}.json", i + 1)
        };
        let copy = dir.join(&name);
        fs::write(&copy, bytes)?;
        inputs.push((path.as_path(), copy));
        report_paths.push(name);
    }
    if let Some(path) = merge {
        let bytes = read_json(path)?;
        (groups, layout) = read_merge(&bytes)?;
        let copy = rollback.join("merge-impact.json");
        fs::write(&copy, bytes)?;
        inputs.push((path, copy));
    }
    let group_count = groups.len();
    let namespaces = [
        collection::Names::new(&before),
        collection::Names::new(&after),
    ];
    let hair_genders = before
        .keys()
        .filter(|id| id.slot == "hair")
        .map(|id| id.gender)
        .collect();
    let mappings = if !groups.is_empty() {
        merged::resolve_collections(&before, &after, &mut groups, &layout)?;
        merged::compare(before, &after, groups, &reports)?
    } else {
        let mappings = compare_with_reports(&before, &after, &reports);
        drop(before);
        mappings
    };
    drop(reports);
    let merged = mappings.iter().filter(|m| m.status == "merged").count();
    let optimised = mappings
        .iter()
        .filter(|m| !m.report_steps.is_empty())
        .count();
    let moved = mappings
        .iter()
        .filter(|m| m.new.as_ref().is_some_and(|id| id != &m.old))
        .count();
    let unresolved = mappings.iter().filter(|m| m.new.is_none()).count();
    let used: BTreeSet<_> = mappings.iter().filter_map(|m| m.new.as_ref()).collect();
    let unmatched: Vec<_> = after.keys().filter(|id| !used.contains(id)).collect();
    drop(used);
    let mut bases = match offsets {
        Some(path) => {
            let bytes = read_json(path)?;
            let bases = serde_json::from_slice(&bytes).context("Reading offsets.json")?;
            let copy = rollback.join("offsets.json");
            fs::write(&copy, bytes)?;
            inputs.push((path, copy));
            bases
        }
        None => Bases::default(),
    };
    for (side, names) in [&mut bases.old, &mut bases.new]
        .into_iter()
        .zip(&namespaces)
    {
        for b in side {
            b.collection = names.resolve(&b.collection, &b.gender, &b.slot)?.0;
        }
    }
    bases.prepare()?;
    let mut review = Review {
        namespaces,
        map: mappings.iter().map(|row| (&row.old, row)).collect(),
        hair_genders,
        bases,
        ..Default::default()
    };
    let format = match db.and_then(Path::extension).and_then(|ext| ext.to_str()) {
        Some(ext) if ext.eq_ignore_ascii_case("tsv") => "tsv",
        Some(ext) if ext.eq_ignore_ascii_case("csv") => "csv",
        Some(ext) if ext.eq_ignore_ascii_case("jsonl") => "jsonl",
        Some(ext) if ext.eq_ignore_ascii_case("ndjson") => "ndjson",
        _ => "json",
    };
    let mut complete_name = None;
    if let Some(path) = db {
        let original = read_json(path)?;
        let copy = rollback.join(format!("original.{format}"));
        fs::write(&copy, &original)?;
        inputs.push((path, copy));
        let candidate = dir.join(format!("candidate.{format}"));
        write_candidate(&original, format, &candidate, &mut review)?;
        if !review.held.is_empty() {
            let name = format!("complete-records.{format}");
            let mut complete = Review {
                held: review.held.clone(),
                namespaces: std::mem::take(&mut review.namespaces),
                map: std::mem::take(&mut review.map),
                hair_genders: std::mem::take(&mut review.hair_genders),
                bases: std::mem::take(&mut review.bases),
                ..Default::default()
            };
            write_candidate(&original, format, &dir.join(&name), &mut complete)?;
            ensure!(
                complete
                    .edits
                    .iter()
                    .eq(review.edits.iter().filter(|e| !e.held_back)),
                "Inconsistent complete-record migration"
            );
            complete_name = Some(name);
        }
        if review.checked == 0 && review.issues.is_empty() {
            review
                .issues
                .push(json!({"path":"","reason":"No supported clothing entries recognised"}));
        }
        let mut edits = BufWriter::new(fs::File::create(dir.join("appearance-edits.json"))?);
        serde_json::to_writer_pretty(&mut edits, &review.edits)?;
        edits.flush()?;
    }
    // Stream large arrays directly from their existing storage. Building a Value
    // tree and then a pretty-printed Vec duplicates the entire report twice.
    {
        use serde::ser::{SerializeMap, Serializer};
        let mut out = BufWriter::new(fs::File::create(dir.join("migration.json"))?);
        let mut serializer = serde_json::Serializer::pretty(&mut out);
        let mut report = serializer.serialize_map(None)?;
        report.serialize_entry("appearance_edits", &db.map(|_| "appearance-edits.json"))?;
        report.serialize_entry("appearance_entries", &review.checked)?;
        report.serialize_entry("appearance_format", &db.map(|_| format))?;
        report.serialize_entry("changed", &review.edits.len())?;
        report.serialize_entry("complete_records_candidate", &complete_name)?;
        report.serialize_entry("held_edits", &review.edits.iter().filter(|e| e.held_back).count())?;
        report.serialize_entry("held_records", &review.held)?;
        report.serialize_entry("mapping", &mappings)?;
        report.serialize_entry("merge_groups", &group_count)?;
        report.serialize_entry("merge_report", &merge.map(|_| "rollback/merge-impact.json"))?;
        report.serialize_entry("merged", &merged)?;
        report.serialize_entry("moved", &moved)?;
        report.serialize_entry("new_inventory", &new_inventory)?;
        report.serialize_entry("new_resource", &new.file_name().and_then(|s| s.to_str()))?;
        report.serialize_entry("old_inventory", &old_inventory)?;
        report.serialize_entry("old_resource", &old.file_name().and_then(|s| s.to_str()))?;
        report.serialize_entry("optimisation_report", &report_paths.first())?;
        report.serialize_entry("optimisation_reports", &report_paths)?;
        report.serialize_entry("optimised", &optimised)?;
        report.serialize_entry("review", &review.issues)?;
        report.serialize_entry("skipped_new", &new_skipped)?;
        report.serialize_entry("skipped_old", &old_skipped)?;
        report.serialize_entry("unmatched_new", &unmatched)?;
        report.serialize_entry("unresolved", &unresolved)?;
        report.end()?;
        out.flush()?;
    }
    let mut guide = String::from(
        "Offline comparison only. No database or server changes were made.\nCheck migration.json for unmatched assets and review entries.\n",
    );
    if group_count > 0 && merge.is_none() {
        guide.push_str("Automatic merge destinations were verified against both resources. Keep the optimisation reports in rollback. Merged and optimised counts can overlap.\n");
    }
    if merge.is_some() {
        guide.push_str("The verified merge slots are marked merged. Review appearance_changed entries manually because an external texture was added. Keep rollback/merge-impact.json with both builds.\n");
    }
    if !optimisation.is_empty() {
        guide.push_str("Review optimised matches before deployment. The report_steps list follows conversion order. Its numbers refer to optimisation_reports, starting at 1.\n");
    }
    if db.is_some() {
        if let Some(name) = &complete_name {
            guide.push_str(&format!("Use {name} to leave entire records with review issues unchanged. The alternative candidate.{format} applies individual matches even in those records. Edits marked held_back appear only in candidate.{format}. Both exports require manual checks.\n"));
        }
        guide.push_str(&format!("Review appearance-edits.json before using candidate.{format}. A null collection or separate collection_index means the drawable is global. Global IDs require explicit old and new collection offsets. Only recognised fields with verified matches are updated.\nRestore rollback/original.{format} through your database import process if needed.\n"));
        if matches!(format, "csv" | "tsv") {
            guide.push_str("Paths starting with /row/N count nonblank table data records from 1 after the header. Quoted multiline fields count as part of one record.\n");
        } else if format != "json" {
            guide.push_str(
                "Paths starting with /line/N refer to physical line N, counting from 1.\n",
            );
        }
    }
    guide.push_str("Keep rollback-checks.json with this folder. Use Verify migration backup or Restore migration backup in quick commands. Only use a backup from a trusted source.\nTo roll back, restore rollback/resource using the original resource name or split folder structure. For paired exports, restore only the selected edition. The resource snapshot covers the static FiveM manifest and supported assets only. Retain separate backups of scripts, configuration and live data. Keep these files private.\n");
    fs::write(dir.join("README.txt"), guide)?;
    let snapshot = pack::migration_inventory(old, Some(&rollback.join("resource")))?;
    ensure!(
        snapshot.review_id == old_inventory,
        "Old resource changed during migration. Retry with a stable copy."
    );
    ensure!(
        pack::migration_inventory(new, None)?.review_id == new_inventory,
        "New resource changed during migration. Retry with a stable copy."
    );
    progress::checkpoint()?;
    backup::write_index(dir, &snapshot, &inputs)?;
    progress::begin_commit()?;
    crate::project::publish_directory(dir, dest)?;
    // Headless callers page the saved report instead of allocating display strings for every row.
    let Some(result) = desktop else {
        return Ok(json!({
            "destination": dest, "report": dest.join("migration.json"),
            "candidate": db.map(|_| dest.join(format!("candidate.{format}"))),
            "complete_records_candidate": complete_name.map(|name| dest.join(name)),
            "mapping": mappings.len(), "moved": moved, "merged": merged,
            "optimised": optimised, "unresolved": unresolved, "unmatched_new": unmatched.len(),
            "skipped_old": old_skipped.len(), "skipped_new": new_skipped.len(),
            "appearance_entries": review.checked, "changed": review.edits.len(),
            "review": review.issues.len(), "held_records": review.held.len()
        }));
    };
    result.summary = format!(
        "{moved} moved · {} · {unresolved} unresolved · {} outfit edits",
        if group_count > 0 && optimised > 0 {
            format!("{merged} merged · {optimised} optimised")
        } else if group_count > 0 {
            format!("{merged} merged")
        } else {
            format!("{optimised} optimised")
        },
        review.edits.len()
    );
    if let Some(name) = complete_name {
        let complete_edits = review.edits.iter().filter(|edit| !edit.held_back).count();
        result.summary = format!(
            "IDs moved   {moved} · Unmatched IDs   {unresolved} · Edits   {} in candidate.{format} / {complete_edits} in {name} · Records held   {}",
            review.edits.len(),
            review.held.len()
        );
    }
    for record in review.records {
        let [issues, edits] = &record.ranges;
        let status = if issues.is_empty() {
            "Edits only"
        } else if edits.is_empty() {
            "Needs review"
        } else {
            "Partial only"
        };
        result.rows[4].push((
            record.title.clone(),
            format!("{status} · Edits {} · Issues {}", edits.len(), issues.len()),
        ));
        result.records.push(record);
    }
    for issue in review.issues {
        result.rows[0].push((
            issue["path"]
                .as_str()
                .filter(|p| !p.is_empty())
                .unwrap_or("Appearance export")
                .to_owned(),
            issue["reason"]
                .as_str()
                .unwrap_or("Check record")
                .to_owned(),
        ));
    }
    for edit in review.edits {
        let id = |v: AppearanceId| {
            if let (Some(name), Some(index)) = (&v.collection, v.collection_index) {
                return format!("{name} · {index} / {} (global {})", v.texture, v.drawable);
            }
            format!(
                "{} · {} / {}",
                v.collection.as_deref().unwrap_or("Global"),
                v.drawable,
                v.texture
            )
        };
        result.rows[1].push((
            format!(
                "{} · {} {}",
                edit.path,
                edit.gender.unwrap_or(""),
                edit.slot
            ),
            format!(
                "{}{} → {}",
                if edit.held_back {
                    "Partial only · "
                } else {
                    ""
                },
                id(edit.old),
                id(edit.new)
            ),
        ));
    }
    let label = |v: &Id| {
        format!(
            "{} {} · {} · {} / {}",
            v.gender, v.slot, v.collection, v.drawable, v.texture
        )
    };
    for m in &mappings {
        if let Some(new) = &m.new {
            let status = if m.status == "merged" && !m.report_steps.is_empty() {
                format!("merged and optimised · {}×", m.report_steps.len())
            } else if m.report_steps.len() > 1 {
                format!("optimised · {} passes", m.report_steps.len())
            } else {
                m.status.to_owned()
            };
            result.rows[2].push((label(&m.old), format!("{} · {status}", label(new))));
        } else {
            result.rows[0].push((label(&m.old), m.status.replace('_', " ")));
        }
    }
    for path in old_skipped {
        result.rows[0].push((path, "Skipped in old resource".into()));
    }
    for path in new_skipped {
        result.rows[0].push((path, "Skipped in new resource".into()));
    }
    for id in unmatched {
        result.rows[3].push((label(id), "No old match".into()));
    }
    result.tab = result
        .rows
        .iter()
        .position(|rows| !rows.is_empty())
        .unwrap_or(0);
    Ok(Value::Null)
}

pub(crate) fn migrate_ids(mode: MigrationMode, project: Option<&Path>) -> Result<Option<(PathBuf, super::Review)>> {
    use rfd::FileDialog;
    let Some(old) = FileDialog::new()
        .set_title("Select the old FiveM clothing resource")
        .pick_folder()
    else {
        return Ok(None);
    };
    let Some(new) = FileDialog::new()
        .set_title("Select the new FiveM clothing resource")
        .pick_folder()
    else {
        return Ok(None);
    };
    let reports = if matches!(mode, MigrationMode::Optimised | MigrationMode::Combined) {
        let mut picker = FileDialog::new();
        if let Some(root) = project.map(|path| path.with_added_extension("assets"))
            && root.is_dir()
        {
            picker = picker.set_directory(root);
        }
        let Some(paths) = picker
            .set_title("Select the trusted optimisation reports · Ctrl+click for multiple passes")
            .add_filter("Optimisation report", &["json"])
            .pick_files()
        else {
            return Ok(None);
        };
        paths
    } else {
        Vec::new()
    };
    let merge = if matches!(mode, MigrationMode::Merged | MigrationMode::Combined) {
        let Some(path) = FileDialog::new()
            .set_title("Select the trusted merge mapping")
            .add_filter("Merge mapping", &["json"])
            .pick_file()
        else {
            return Ok(None);
        };
        Some(path)
    } else {
        None
    };
    let db = FileDialog::new()
        .set_title("Appearance JSON export, JSON Lines, CSV or TSV · Cancel for ID mapping only")
        .add_filter(
            "Appearance exports",
            &["json", "jsonl", "ndjson", "csv", "tsv"],
        )
        .pick_file();
    let offsets = db.as_ref().and_then(|_| {
        FileDialog::new()
            .set_title("Collection offsets JSON · Cancel to skip global IDs")
            .add_filter("JSON", &["json"])
            .pick_file()
    });
    let Some(dest) = FileDialog::new()
        .set_title("Save private migration report and rollback copy in a new folder")
        .set_file_name("clothing_migration")
        .save_file()
    else {
        return Ok(None);
    };
    let results = run_with_reports(
        &old,
        &new,
        db.as_deref(),
        offsets.as_deref(),
        &reports,
        merge.as_deref(),
        &dest,
    )?;
    Ok(Some((dest.clone(), super::Review::results(dest, results))))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inherited_merge_names_follow_both_resources_and_preserve_fixed_pages() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let old = root.join("before");
        let new = root.join("after");
        for (folder, name) in [(&old, "summer"), (&new, "winter")] {
            resource(folder, name, 0, "a")?;
            resource(folder, "pack", 0, "a")?;
        }
        resource(&old, "summer_02", 0, "a")?;
        let mapping = root.join("merge-impact.json");
        let entry = |row: usize| {
            json!({
                "source_row":row,"source_variation":0,"target_variation":0,"check_appearance":false,
                "before":{"collection":"pack","drawable":0,"texture":0,"resource_page":row+1},
                "after":{"collection":"pack","drawable":0,"texture":0,"resource_page":1}
            })
        };
        let layout = |pages: usize| json!({"female":{"fixed":["pack"],"pages":pages}});
        let report = json!({"version":1,"gender":"female","slot":"lowr","keep_before":0,
            "merge_layout":[layout(2),layout(1)],"mappings":[entry(0),entry(1)]});
        fs::write(&mapping, report.to_string())?;
        let run = |name: &str| {
            run_with_reports(
                &old,
                &new,
                None,
                None,
                &[],
                Some(&mapping),
                &root.join(name),
            )
        };
        run("ok")?;
        let data = checked_json(&fs::read(root.join("ok/migration.json"))?)?;
        assert_eq!(data["merged"], 2);
        for row in data["mapping"].as_array().unwrap() {
            let fixed = row["old"]["collection"] == "pack";
            assert_eq!(
                row["new"]["collection"],
                if fixed { "pack" } else { "winter" }
            );
            assert_eq!(row["status"], if fixed { "unchanged" } else { "merged" });
        }
        let mut invalid = report.clone();
        invalid["mappings"][0]["before"]["resource_page"] = json!(0);
        fs::write(&mapping, invalid.to_string())?;
        assert!(run("zero").is_err());
        assert!(!root.join("zero").exists());
        fs::write(&mapping, report.to_string())?;
        resource(&new, "another", 0, "a")?;
        assert!(run("ambiguous").is_err());
        assert!(!root.join("ambiguous").exists());
        Ok(())
    }

    #[test]
    fn bulk_cleanup_migrates_two_groups_and_rejects_ambiguous_reports() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let old = root.join("old");
        let new = root.join("new");
        for i in 0..4 {
            resource(&old, "summer", i, "a")?;
            if i < 2 {
                resource(&new, "winter", i, "a")?;
            }
        }
        let id = |d: usize| json!({"collection":"pack","resource_page":1,"drawable":d,"texture":0});
        let group = |i: usize| {
            let entry = |n: usize| json!({"source_row":n,"source_variation":0,
                "target_variation":0,"before":id(n),"after":id(i),"check_appearance":false});
            json!({"version":1,"gender":"female","slot":"lowr","keep_before":2*i,
                "mappings":[entry(2*i),entry(2*i+1)]})
        };
        let layout = json!({"female":{"fixed":[],"pages":1}});
        let report = json!({"version":2,"merge_groups":[group(0),group(1)],
            "merge_layout":[layout,layout]});
        let path = root.join("merge-impact.json");
        let dest = root.join("result");
        let bytes = serde_json::to_vec(&report)?;
        fs::write(&path, &bytes)?;
        run_with_reports(&old, &new, None, None, &[], Some(&path), &dest)?;
        let data = checked_json(&fs::read(dest.join("migration.json"))?)?;
        assert_eq!(data["merge_groups"], 2);
        assert_eq!(data["merged"], 4);
        for i in 0..4 {
            let row = &data["mapping"][i];
            assert_eq!(row["new"]["collection"], "winter");
            assert_eq!(row["new"]["drawable"], i / 2);
        }
        assert_eq!(fs::read(dest.join("rollback/merge-impact.json"))?, bytes);
        for (pointer, value) in [
            ("/version", json!(3)),
            ("/merge_groups", json!([])),
            ("/merge_groups/1/version", json!(2)),
            ("/merge_groups/0/mappings", json!([])),
            ("/merge_groups/1/mappings/1/source_row", json!(1)),
        ] {
            let mut invalid = report.clone();
            *invalid.pointer_mut(pointer).unwrap() = value;
            assert!(read_merge(&serde_json::to_vec(&invalid)?).is_err(), "{pointer}");
        }
        let mut mixed = group(0);
        mixed["merge_groups"] = report["merge_groups"].clone();
        assert!(read_merge(&serde_json::to_vec(&mixed)?).is_err());
        let mut mixed = report;
        mixed["mappings"] = group(0)["mappings"].clone();
        assert!(read_merge(&serde_json::to_vec(&mixed)?).is_err());
        Ok(())
    }

    #[test]
    fn automatic_merges_without_conversion_reserve_the_right_copies() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let old = root.join("original");
        let new = root.join("merged");
        for i in 0..4 {
            resource(&old, "pack", i, "a")?;
            if i < 2 {
                resource(&new, "pack", i, "a")?;
            }
        }
        let id = |d: usize| json!({"collection":"pack","drawable":d,"texture":0});
        let group = |i: usize| {
            let entry = |n: usize| {
                json!({"source_row":n,"source_variation":0,
                "target_variation":0,"before":id(n),"after":id(i),"check_appearance":false})
            };
            json!({"version":1,"gender":"female","slot":"lowr","keep_before":2*i,
                "mappings":[entry(2*i),entry(2*i+1)]})
        };
        let report = root.join("optimisation.json");
        let run = |groups: Value, dest: &Path| -> Result<()> {
            fs::write(
                &report,
                json!({"variation_links":[],"merge_groups":groups}).to_string(),
            )?;
            run_with_reports(
                &old,
                &new,
                None,
                None,
                std::slice::from_ref(&report),
                None,
                dest,
            )?;
            Ok(())
        };
        let dest = root.join("result");
        run(json!([group(0), group(1)]), &dest)?;
        let data = checked_json(&fs::read(dest.join("migration.json"))?)?;
        assert_eq!(data["merged"], 4);
        assert_eq!(data["optimised"], 0);
        for i in 0..4 {
            assert_eq!(data["mapping"][i]["new"]["drawable"], i / 2);
        }
        let invalid = root.join("invalid");
        assert!(run(json!([group(0), group(0)]), &invalid).is_err());
        assert!(!invalid.exists());
        Ok(())
    }

    #[test]
    fn merged_ids_follow_the_retained_copy_and_displaced_garment() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let old = root.join("old");
        let new = root.join("new");
        for i in 0..3 {
            resource(&old, "pack", i, "a")?;
            if i < 2 {
                resource(&new, "pack", i, "a")?;
            }
        }
        let id = |drawable: u32| json!({"collection":"pack","drawable":drawable,"texture":0});
        let entry = |row: u32| {
            json!({"source_row":row,"source_variation":0,"target_variation":0,
            "before":id(row),"after":id(1),"check_appearance":false})
        };
        let report = root.join("merge-impact.json");
        let bytes = serde_json::to_vec(&json!({"version":1,"gender":"female","slot":"lowr",
            "keep_before":2,"mappings":[entry(0),entry(2)]}))?;
        fs::write(&report, &bytes)?;
        let db = root.join("outfits.json");
        let outfit =
            |item: u32| json!({"sex":1,"pants":{"item":item,"texture":0,"collection":"pack"}});
        fs::write(&db, serde_json::to_vec(&[outfit(0), outfit(1), outfit(2)])?)?;
        let dest = root.join("result");
        run_with_reports(&old, &new, Some(&db), None, &[], Some(&report), &dest)?;
        assert_eq!(fs::read(dest.join("rollback/merge-impact.json"))?, bytes);
        let result = checked_json(&fs::read(dest.join("migration.json"))?)?;
        assert_eq!(result["merged"], 2);
        assert_eq!(
            checked_json(&fs::read(dest.join("candidate.json"))?)?,
            json!([outfit(1), outfit(0), outfit(1)])
        );
        fs::write(
            new.join("stream/mp_f_freemode_01_pack^lowr_diff_001_a_uni.ytd"),
            b"changed",
        )?;
        let bad = root.join("stale");
        assert!(run_with_reports(&old, &new, None, None, &[], Some(&report), &bad).is_err());
        assert!(!bad.exists());

        // A trusted two-pass conversion can explain the changed texture.
        // The displaced copy must still use the unclaimed exact slot.
        let (before, _) = rows(&pack::migration_inventory(&old, None)?)?;
        let (after, _) = rows(&pack::migration_inventory(&new, None)?)?;
        let start = signature_key(before.values().next().unwrap());
        let end = signature_key(after.values().last().unwrap());
        let middle = "a".repeat(64);
        let passes = [root.join("second.json"), root.join("first.json")];
        for (path, pair) in passes.iter().zip([[&middle, &end], [&start, &middle]]) {
            fs::write(path, json!({"variation_links":[pair]}).to_string())?;
        }
        let combined = root.join("combined");
        run_with_reports(
            &old,
            &new,
            Some(&db),
            None,
            &passes,
            Some(&report),
            &combined,
        )?;
        let result = checked_json(&fs::read(combined.join("migration.json"))?)?;
        assert_eq!(result["merged"], 2);
        assert_eq!(result["optimised"], 2);
        assert_eq!(result["mapping"][0]["report_steps"], json!([2, 1]));
        assert_eq!(result["mapping"][2]["report_steps"], json!([2, 1]));
        assert_eq!(
            fs::read(combined.join("candidate.json"))?,
            fs::read(dest.join("candidate.json"))?
        );
        for (i, path) in passes.iter().enumerate() {
            let copy = result["optimisation_reports"][i].as_str().unwrap();
            assert_eq!(fs::read(combined.join(copy))?, fs::read(path)?);
        }
        let conflict = root.join("conflict.json");
        fs::write(
            &conflict,
            json!({"variation_links":[[start, end]]}).to_string(),
        )?;
        let mut conflicting = passes.to_vec();
        conflicting.push(conflict);
        for inputs in [&conflicting[..], &passes[..1]] {
            assert!(
                run_with_reports(&old, &new, Some(&db), None, inputs, Some(&report), &bad).is_err()
            );
            assert!(!bad.exists());
        }
        Ok(())
    }

    fn resource(path: &Path, collection: &str, index: u32, letter: &str) -> Result<()> {
        let stream = path.join("stream");
        fs::create_dir_all(&stream)?;
        fs::write(
            path.join("fxmanifest.lua"),
            "fx_version 'cerulean'\ngame 'gta5'\n",
        )?;
        let prefix = format!("mp_f_freemode_01_{collection}^lowr");
        fs::write(
            stream.join(format!("{prefix}_{index:03}_u.ydd")),
            b"same model",
        )?;
        fs::write(
            stream.join(format!("{prefix}_diff_{index:03}_{letter}_uni.ytd")),
            b"same texture",
        )?;
        Ok(())
    }

    #[test]
    fn hair_styles_follow_verified_slots_without_changing_dyes_or_ambiguous_rows() -> Result<()> {
        let root = tempfile::tempdir()?;
        let old = root.path().join("old");
        let new = root.path().join("new");
        for (path, collection, id, letter) in
            [(&old, "original", 2, "a"), (&new, "replacement", 3, "b")]
        {
            resource(path, collection, id, letter)?;
            let prefix = format!("mp_f_freemode_01_{collection}^hair");
            fs::write(path.join(format!("stream/{prefix}_{id:03}_u.ydd")), b"hair")?;
            fs::write(
                path.join(format!("stream/{prefix}_diff_{id:03}_{letter}_uni.ytd")),
                b"hair texture",
            )?;
        }
        let offsets = root.path().join("offsets.json");
        fs::write(&offsets, json!({
            "old":[{"gender":"female","slot":"hair","collection":"original","first":500,"count":8}],
            "new":[{"gender":"female","slot":"hair","collection":"replacement","first":600,"count":8}]
        }).to_string())?;
        let db = root.path().join("outfits.json");
        let dest = root.path().join("report");
        let records = json!([
            {"model":"mp_f_freemode_01","hair":{"style":"0502","texture":"00","color":7,"highlight":13}},
            {"sex":1,"hair":{"style":2,"texture":0,"collection":"original","highlight":8}},
            {"sex":1,"hair":{"style":502,"item":502,"texture":0},"pants":{"item":2,"texture":0,"collection":"original"}},
            {"sex":1,"hair":{"style":502,"drawable":503,"texture":0}},
            {"sex":1,"hair":{"style":502}},
            {"sex":0,"hair":{"style":502,"texture":0},"helmet_1":-1,"helmet_2":0}
        ]);
        fs::write(&db, records.to_string())?;
        run(&old, &new, Some(&db), Some(&offsets), &dest)?;
        let mut expected = records.clone();
        expected[0]["hair"]["style"] = "0603".into();
        expected[0]["hair"]["texture"] = "01".into();
        expected[1]["hair"] =
            json!({"style":3,"texture":1,"collection":"replacement","highlight":8});
        expected[2]["pants"] = json!({"item":3,"texture":1,"collection":"replacement"});
        assert_eq!(
            checked_json(&fs::read(dest.join("candidate.json"))?)?,
            expected
        );
        expected[2] = records[2].clone();
        assert_eq!(
            checked_json(&fs::read(dest.join("complete-records.json"))?)?,
            expected
        );
        let report = checked_json(&fs::read(dest.join("migration.json"))?)?;
        let issues = report["review"].as_array().unwrap();
        assert!(issues.iter().any(|i| i["path"] == "/2/hair"));
        assert!(issues.iter().any(|i| i["path"] == "/3/hair"));
        assert!(issues.iter().any(|i| i["path"] == "/4/hair"));
        assert!(!issues.iter().any(|i| i["path"] == "/5/hair"));
        Ok(())
    }

    #[test]
    fn conflicting_drawable_fields_never_leave_a_stale_id() -> Result<()> {
        let root = tempfile::tempdir()?;
        let old = root.path().join("old");
        let new = root.path().join("new");
        resource(&old, "original", 2, "a")?;
        resource(&new, "replacement", 3, "b")?;
        let db = root.path().join("outfits.json");
        let dest = root.path().join("report");
        let records = json!([
            {"sex":1,"pants":{"collection":"original","item":2,"drawable":2,"texture":0}},
            {"sex":1,"componentId":4,"collection":"original","item":7,"drawable":2,"texture":0},
            {"sex":1,"arms":-1,"arms_1":5,"arms_2":0},
            {"sex":1,"pants":{"collection":"original","item":2,"texture":0}}
        ]);
        fs::write(&db, records.to_string())?;
        run(&old, &new, Some(&db), None, &dest)?;
        let mut expected = records;
        expected[3]["pants"] = json!({"collection":"replacement","item":3,"texture":1});
        assert_eq!(
            checked_json(&fs::read(dest.join("candidate.json"))?)?,
            expected
        );
        let report = checked_json(&fs::read(dest.join("migration.json"))?)?;
        let issues = report["review"].as_array().unwrap();
        assert_eq!(issues.len(), 3);
        assert!(
            issues
                .iter()
                .all(|i| i["reason"].as_str().unwrap().contains("drawable field"))
        );
        Ok(())
    }

    #[test]
    fn named_slots_must_agree_with_explicit_ids_in_json_and_csv() -> Result<()> {
        let root = tempfile::tempdir()?;
        let old = root.path().join("old");
        let new = root.path().join("new");
        resource(&old, "original", 2, "a")?;
        resource(&new, "replacement", 3, "b")?;
        for (p, name, index) in [(&old, "original", 2), (&new, "replacement", 7)] {
            fs::write(
                p.join(format!("stream/mp_f_freemode_01_p_{name}^p_head_{index:03}.ydd")),
                b"cap",
            )?;
        }
        let pants = json!({"componentId":4,"collection":"original","drawable":2,"texture":0});
        let hat = json!({"prop_id":0,"collection":"original","item":2,"texture":0});
        let mixed = json!({"pants":pants,"hat":hat,"shoes":pants,"mask":hat});
        let clean = json!({"pants":pants,"hat":hat});
        let moved = json!({
            "pants":{"componentId":4,"collection":"replacement","drawable":3,"texture":1},
            "hat":{"prop_id":0,"collection":"replacement","item":7,"texture":0}
        });
        let mut partial = mixed.clone();
        for name in ["pants", "hat"] {
            partial[name] = moved[name].clone();
        }
        let records = |a: &Value, b: &Value| json!([
            {"sex":1,"skin":a.to_string()}, {"sex":1,"appearance":b}
        ]);
        let db = root.path().join("outfits.json");
        let dir = root.path().join("json");
        fs::write(&db, records(&mixed, &clean).to_string())?;
        run(&old, &new, Some(&db), None, &dir)?;
        let report = checked_json(&fs::read(dir.join("migration.json"))?)?;
        assert_eq!(report["held_edits"], 2);
        assert_eq!(report["review"].as_array().unwrap().len(), 2);
        for (file, first) in [("candidate", &partial), ("complete-records", &mixed)] {
            let actual = checked_json(&fs::read(dir.join(format!("{file}.json")))?)?;
            assert_eq!(actual, records(first, &moved));
        }
        let csv = |a: &Value, b: &Value| {
            let quote = |v: &Value| v.to_string().replace('"', "\"\"");
            format!("id,sex,skin\r\n001,1,\"{}\"\r\n002,1,\"{}\"\r\n", quote(a), quote(b))
        };
        let db = root.path().join("outfits.csv");
        let dir = root.path().join("csv");
        fs::write(&db, csv(&mixed, &clean))?;
        run(&old, &new, Some(&db), None, &dir)?;
        for (file, first) in [("candidate", &partial), ("complete-records", &mixed)] {
            let actual = fs::read_to_string(dir.join(format!("{file}.csv")))?;
            assert_eq!(actual, csv(first, &moved));
        }
        Ok(())
    }

    #[test]
    fn namespaced_props_and_dual_indices_move_together() -> Result<()> {
        let root = tempfile::tempdir()?;
        let old = root.path().join("old");
        let new = root.path().join("new");
        resource(&old, "original", 2, "a")?;
        resource(&new, "replacement", 3, "b")?;
        for (p, name, index) in [(&old, "original", 2), (&new, "replacement", 7)] {
            fs::write(
                p.join(format!(
                    "stream/mp_f_freemode_01_p_{name}^p_head_{index:03}.ydd"
                )),
                b"cap",
            )?;
        }
        let offsets = root.path().join("ranges.json");
        let mut bases = json!({
            "old":[{"gender":"female","slot":"lowr","collection":"MP_F_FREEMODE_01_ORIGINAL","first":500,"count":8}],
            "new":[{"gender":"female","slot":"lowr","collection":"Replacement","first":600,"count":8}]
        });
        fs::write(&offsets, bases.to_string())?;
        let db = root.path().join("outfits.json");
        let dest = root.path().join("report");
        let mut entry = json!({"componentId":4,"collectionName":"mp_f_freemode_01_original","collectionIndex":"002","drawable":"0502","texture":"00"});
        let mut variants = vec![entry.clone()];
        for (key, val) in [
            ("collectionIndex", json!(4)),
            ("collectionName", json!("mp_m_freemode_01_original")),
            ("component_id", json!(4)),
            ("propId", json!(0)),
            ("collection", json!("original")),
            ("collection_index", json!(2)),
            ("collectionName", json!("other")),
        ] {
            let mut invalid = entry.clone();
            invalid[key] = val;
            variants.push(invalid);
        }
        let records = json!({"sex":1,"components":variants,"props":[{"propId":0,"collection_name":"mp_f_freemode_01_p_original","drawable":"002","texture":0}]});
        fs::write(&db, records.to_string())?;
        run(&old, &new, Some(&db), Some(&offsets), &dest)?;
        let candidate = checked_json(&fs::read(dest.join("candidate.json"))?)?;
        entry["drawable"] = "0603".into();
        entry["collectionIndex"] = "003".into();
        entry["collectionName"] = "mp_f_freemode_01_replacement".into();
        entry["texture"] = "01".into();
        let mut expected = records.clone();
        expected["components"][0] = entry;
        expected["props"][0]["drawable"] = "007".into();
        expected["props"][0]["collection_name"] = "mp_f_freemode_01_p_replacement".into();
        assert_eq!(candidate, expected);
        assert_eq!(
            checked_json(&fs::read(dest.join("complete-records.json"))?)?,
            records
        );
        let edits = checked_json(&fs::read(dest.join("appearance-edits.json"))?)?;
        assert_eq!(edits[0]["new"]["collection_index"], 3);
        assert_eq!(edits[0]["new"]["drawable"], 603);
        let report = checked_json(&fs::read(dest.join("migration.json"))?)?;
        assert_eq!(report["review"].as_array().unwrap().len(), 7);
        let more = root.path().join("no-offsets");
        run(&old, &new, Some(&db), None, &more)?;
        let unverified = checked_json(&fs::read(more.join("candidate.json"))?)?;
        assert_eq!(unverified["components"], records["components"]);
        let mut repeated = bases["old"][0].clone();
        repeated["collection"] = "original".into();
        repeated["first"] = 700.into();
        bases["old"].as_array_mut().unwrap().push(repeated);
        fs::write(&offsets, bases.to_string())?;
        let invalid = root.path().join("invalid");
        assert!(run(&old, &new, Some(&db), Some(&offsets), &invalid).is_err());
        assert!(!invalid.exists());
        Ok(())
    }

    #[test]
    fn collection_namespace_collisions_are_not_guessed() -> Result<()> {
        let (id, _) = parse("mp_m_freemode_01_mp_m_freemode_01_bundle^feet_003_u.ydd").unwrap();
        let inventory = BTreeMap::from([(id.clone(), (id.gender, id.slot, [1; 32], None))]);
        let names = collection::Names::new(&inventory);
        assert!(
            names
                .resolve("mp_m_freemode_01_bundle", "male", "feet")
                .is_err()
        );
        assert!(
            names
                .resolve("mp_f_freemode_01_bundle", "male", "feet")
                .is_err()
        );
        assert!(
            names
                .resolve("mp_m_freemode_01_bundle", "male", "p_head")
                .is_err()
        );
        assert_eq!(
            names.resolve("mp_m_freemode_01_p", "male", "p_head")?,
            (String::new(), true)
        );
        Ok(())
    }

    #[test]
    fn malformed_slot_siblings_hold_the_entire_appearance() -> Result<()> {
        let root = tempfile::tempdir()?;
        let old = root.path().join("old");
        let new = root.path().join("new");
        resource(&old, "original", 2, "a")?;
        resource(&new, "replacement", 3, "b")?;
        let db = root.path().join("outfits.json");
        let dir = root.path().join("migration");
        let valid = json!({"componentId":4,"collection":"original","drawable":2,"texture":0});
        let missing = json!({"collection":"original","drawable":2,"texture":0});
        let records = json!([
            {"sex":1,"components":[valid,missing]},
            {"sex":1,"components":[valid],"props":json!([missing,valid,null]).to_string()},
            {"sex":1,"components":[{"pants":{"collection":"original","item":2,"texture":0}}]}
        ]);
        let original = records.to_string();
        fs::write(&db, &original)?;
        run(&old, &new, Some(&db), None, &dir)?;
        let report = checked_json(&fs::read(dir.join("migration.json"))?)?;
        assert_eq!(report["held_edits"], 2);
        let paths: Vec<_> = report["review"]
            .as_array()
            .unwrap()
            .iter()
            .map(|issue| issue["path"].as_str().unwrap())
            .collect();
        assert_eq!(
            paths,
            ["/0/components/1", "/1/props/0", "/1/props/1", "/1/props/2"]
        );
        let candidate = checked_json(&fs::read(dir.join("candidate.json"))?)?;
        let strict = checked_json(&fs::read(dir.join("complete-records.json"))?)?;
        for i in 0..2 {
            assert_eq!(candidate[i]["components"][0]["drawable"], 3);
            assert_eq!(strict[i], records[i]);
        }
        assert_eq!(candidate[0]["components"][1], missing);
        assert_eq!(candidate[1]["props"], records[1]["props"]);
        assert_eq!(strict[2]["components"][0]["pants"]["item"], 3);
        assert_eq!(
            fs::read_to_string(dir.join("rollback/original.json"))?,
            original
        );
        Ok(())
    }

    #[test]
    fn sparse_slot_tables_respect_component_and_prop_identity() -> Result<()> {
        let root = tempfile::tempdir()?;
        let old = root.path().join("old");
        let new = root.path().join("new");
        resource(&old, "original", 2, "a")?;
        resource(&new, "replacement", 3, "b")?;
        let db = root.path().join("outfits.json");
        let dir = root.path().join("migration");
        let valid = json!({"componentId":4,"collection":"original","drawable":2,"texture":0});
        let records = json!([
            {"sex":1,"components":{"12":valid},"props":{"4":valid}},
            {"sex":1,"components":[valid],"props":json!({"3":{"drawable":2,"texture":0}}).to_string()},
            {"sex":1,"components":{"5":valid},"props":{"2":{"propId":0,"drawable":-1},"7":json!({"propId":1,"drawable":-1}).to_string()}},
            {"sex":1,"props":valid}
        ]);
        fs::write(&db, records.to_string())?;
        run(&old, &new, Some(&db), None, &dir)?;
        let report = checked_json(&fs::read(dir.join("migration.json"))?)?;
        assert_eq!(report["held_edits"], 2);
        let paths: Vec<_> = report["review"].as_array().unwrap().iter()
            .map(|issue| issue["path"].as_str().unwrap()).collect();
        assert_eq!(paths, ["/0/props/4", "/1/props/3", "/3/props"]);
        let candidate = checked_json(&fs::read(dir.join("candidate.json"))?)?;
        let strict = checked_json(&fs::read(dir.join("complete-records.json"))?)?;
        assert_eq!(candidate[0]["components"]["12"]["drawable"], 3);
        assert_eq!(candidate[0]["props"], records[0]["props"]);
        assert_eq!(candidate[3], records[3]);
        assert_eq!(strict[0], records[0]);
        assert_eq!(strict[1], records[1]);
        assert_eq!(strict[2]["components"]["5"]["texture"], 1);
        Ok(())
    }

    #[test]
    fn mixed_records_are_isolated_across_formats() -> Result<()> {
        let root = tempfile::tempdir()?;
        let old = root.path().join("old");
        let new = root.path().join("new");
        resource(&old, "original", 2, "a")?;
        resource(&new, "replacement", 3, "b")?;
        let good = json!({"sex":1,"pants":{"collection":"original","item":2,"texture":0}});
        let mut bad = good.clone();
        bad["props"] = json!([{"prop_id":0,"collection":"outside","drawable":8,"texture":0}]);
        let mut moved = good.clone();
        moved["pants"] = json!({"collection":"replacement","item":3,"texture":1});
        let csv = |v: &Value| v.to_string().replace('"', "\"\"");
        for format in ["json", "jsonl", "ndjson", "csv", "tsv", "object", "clean"] {
            let dir = root.path().join(format);
            let ext = if matches!(format, "object" | "clean") {
                "json"
            } else {
                format
            };
            let db = root.path().join(format!("source.{ext}"));
            let data = match format {
                "json" => json!([bad, good]).to_string(),
                "object" => format!("  {bad}\n"),
                "clean" => good.to_string(),
                "tsv" => {
                    format!("id\tskin\tappearance\r\n0001\t{good}\tbad json\r\n0002\t{good}\t\r\n")
                }
                "csv" => format!(
                    "id,skin,appearance\r\n0001,\"{}\",\"bad json\"\r\n0002,\"{}\",\r\n",
                    csv(&good),
                    csv(&good)
                ),
                _ => format!("\r\n  {bad} \r\n{good}"),
            };
            fs::write(&db, &data)?;
            run(&old, &new, Some(&db), None, &dir)?;
            assert_eq!(fs::read_to_string(&db)?, data);
            assert_eq!(
                fs::read_to_string(dir.join(format!("rollback/original.{ext}")))?,
                data
            );
            let report = checked_json(&fs::read(dir.join("migration.json"))?)?;
            let file = dir.join(format!("complete-records.{ext}"));
            if format == "clean" {
                assert!(!file.exists());
                assert!(report["complete_records_candidate"].is_null());
                continue;
            }
            assert_eq!(report["held_edits"], 1);
            let full = fs::read_to_string(dir.join(format!("candidate.{ext}")))?;
            let strict = fs::read_to_string(file)?;
            assert_ne!(full, strict);
            match format {
                "object" => assert_eq!(strict, data),
                "json" => assert_eq!(checked_json(strict.as_bytes())?, json!([bad, moved])),
                "tsv" => assert_eq!(
                    strict,
                    format!(
                        "id\tskin\tappearance\r\n0001\t{good}\tbad json\r\n0002\t{moved}\t\r\n"
                    )
                ),
                "csv" => assert_eq!(
                    strict,
                    format!(
                        "id,skin,appearance\r\n0001,\"{}\",\"bad json\"\r\n0002,\"{}\",\r\n",
                        csv(&good),
                        csv(&moved)
                    )
                ),
                _ => assert_eq!(strict, format!("\r\n  {bad} \r\n{moved}")),
            }
        }
        Ok(())
    }

    #[test]
    fn refuses_lossy_numbers_and_duplicate_fields_at_any_depth() -> Result<()> {
        for input in [
            r#"{"id":18446744073709551617}"#,
            r#"{"id":-9223372036854775809}"#,
            r#"[{"weight":0.123456789012345678901}]"#,
            r#"{"outer":[{"id":1,"\u0069d":2}]}"#,
        ] {
            assert!(checked_json(input.as_bytes()).is_err(), "{input}");
        }
        let valid = checked_json(br#"{"id":18446744073709551615,"min":-9223372036854775808,"note":"\":18446744073709551617\\","values":[0.50,1e-3,12.30e+2]}"#)?;
        assert_eq!(valid["id"], u64::MAX);
        assert_eq!(valid["min"], i64::MIN);
        assert_eq!(valid["values"], json!([0.5, 0.001, 1230.0]));
        Ok(())
    }

    #[test]
    fn blocked_identities_and_unsafe_encoded_fields_stay_intact() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let old = tmp.path().join("old");
        let new = tmp.path().join("new");
        resource(&old, "original", 2, "a")?;
        resource(&new, "replacement", 3, "b")?;
        let db = tmp.path().join("skins.json");
        let dest = tmp.path().join("output");
        let pants = json!({"item":2,"texture":0,"collection":"original"});
        let skin = json!({"sex":1,"pants":pants});
        let records = json!([
            {"model":"unknown_ped","skin":skin},
            {"model":"unknown_ped","appearance":skin.to_string()},
            {"gender":"female","pants":{"model":"unknown_ped","item":2,"texture":0,"collection":"original"}},
            {"model":"mp_m_freemode_01","skin":skin},
            {"sex":1,"skin":r#"{"id":18446744073709551617,"pants":{"item":2,"texture":0,"collection":"original"}}"#},
            {"sex":1,"data":r#"{"id":1,"id":2,"pants":{"item":2,"texture":0,"collection":"original"}}"#},
            {"skin":skin.to_string(),"id":u64::MAX}
        ]);
        fs::write(&db, serde_json::to_vec(&records)?)?;
        run(&old, &new, Some(&db), None, &dest)?;
        let out: Value = serde_json::from_slice(&fs::read(dest.join("candidate.json"))?)?;
        for i in 0..6 {
            assert_eq!(out[i], records[i]);
        }
        assert_eq!(out[6]["id"], u64::MAX);
        let nested: Value = serde_json::from_str(out[6]["skin"].as_str().unwrap())?;
        assert_eq!(nested["pants"]["item"], 3);
        let report: Value = serde_json::from_slice(&fs::read(dest.join("migration.json"))?)?;
        assert_eq!(report["changed"], 1);
        assert_eq!(report["review"].as_array().unwrap().len(), 6);
        assert_eq!(report["review"][2]["path"], "/2/pants");
        assert_eq!(report["review"][4]["path"], "/4/skin");
        fs::write(&db, br#"{"id":1,"id":2}"#)?;
        let refused = tmp.path().join("refused");
        assert!(run(&old, &new, Some(&db), None, &refused).is_err());
        assert!(!refused.exists());
        Ok(())
    }

    #[test]
    fn csv_merge_keeps_the_right_colour_and_unrelated_columns() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let old = tmp.path().join("old");
        let new = tmp.path().join("new");
        resource(&old, "original", 2, "a")?;
        resource(&old, "original", 3, "a")?;
        resource(&new, "merged", 5, "a")?;
        fs::write(
            old.join("stream/mp_f_freemode_01_original^lowr_diff_003_a_uni.ytd"),
            b"red",
        )?;
        fs::write(
            new.join("stream/mp_f_freemode_01_merged^lowr_diff_005_b_uni.ytd"),
            b"red",
        )?;
        for (ext, sep, folder) in [
            ("CSV", ",", "comma"),
            ("csv", ";", "semi"),
            ("TSV", "\t", "tab"),
        ] {
            let db = tmp.path().join(format!("outfits.{ext}"));
            let dest = tmp.path().join(folder);
            let suffix = ext.to_lowercase();
            let header = format!(
                "\u{feff}id{sep}sex{sep}\"Name, contact; details\"{sep}outfitData{sep}components\r\n"
            );
            let prefix =
                format!("0018446744073709551617{sep}1{sep}\"Jones, \"\"Jo\"\"\r\nSummer\"{sep}");
            let keep = format!(
                "\r\n\r\n42{sep}0{sep}\"Other\"{sep}{{}}{sep}\"[]\"\n43{sep}1{sep}Bad{sep}{{broken{sep}"
            );
            let row = |name: &str, a: &str, b: u32, colour: &str| {
                let quote = |s: Value| format!("\"{}\"", s.to_string().replace('"', "\"\""));
                let left = quote(json!({"pants":{"item":a,"texture":colour,"collection":name}}));
                let right =
                    quote(json!([{"component_id":"4","drawable":b,"texture":0,"collection":name}]));
                format!("{header}{prefix}{left}{sep}{right}{keep}")
            };
            let original = row("original", "003", 2, "00");
            fs::write(&db, &original)?;
            let result = run_with_reports(&old, &new, Some(&db), None, &[], None, &dest)?;
            assert_eq!(result.records.len(), 3);
            assert_eq!(result.records[0].ranges, [0..0, 0..2]);
            assert_eq!(result.records[1].ranges, [0..1, 2..2]);
            assert_eq!(result.records[2].ranges, [1..2, 2..2]);
            assert_eq!(result.records[0].title, "/row/1");
            assert_eq!(
                fs::read_to_string(dest.join(format!("candidate.{suffix}")))?,
                row("merged", "005", 5, "01")
            );
            assert_eq!(
                fs::read_to_string(dest.join(format!("rollback/original.{suffix}")))?,
                original
            );
            assert_eq!(fs::read_to_string(&db)?, original);
            let report: Value = serde_json::from_slice(&fs::read(dest.join("migration.json"))?)?;
            assert_eq!(report["changed"], 2);
            assert_eq!(report["appearance_format"], suffix);
            assert_eq!(report["review"][0]["path"], "/row/2");
            assert_eq!(report["review"][1]["path"], "/row/3/outfitdata");
            let edits: Value =
                serde_json::from_slice(&fs::read(dest.join("appearance-edits.json"))?)?;
            assert!(
                edits
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|e| e["path"] == "/row/1/outfitdata/pants" && e["new"]["texture"] == 1)
            );
        }
        Ok(())
    }

    #[test]
    fn unsafe_csv_layouts_never_publish_a_partial_candidate() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let old = tmp.path().join("old");
        let new = tmp.path().join("new");
        resource(&old, "original", 2, "a")?;
        resource(&new, "merged", 5, "a")?;
        let db = tmp.path().join("export.csv");
        let dest = tmp.path().join("output");
        for contents in [
            "skin,SKIN\n{},{}",
            "id;skin,name\n1;{},person",
            "id;skin\n1;{}\n2;{};extra",
            "id,name\n123,person",
            "id,skin\n1,{}\n2,\"oops",
            "id,skin\n1,{},{}",
            "skin\n\"{}\"tail",
            "skin\n",
        ] {
            fs::write(&db, contents)?;
            assert!(
                run(&old, &new, Some(&db), None, &dest).is_err(),
                "{contents}"
            );
            assert!(!dest.exists());
            assert_eq!(fs::read_to_string(&db)?, contents);
        }
        Ok(())
    }

    #[test]
    fn database_lines_keep_row_order_and_track_extended_texture_ids() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let old = tmp.path().join("old");
        let new = tmp.path().join("new");
        resource(&old, "original", 2, "aa")?;
        resource(&new, "replacement", 3, "ab")?;
        let item = json!({"component_id":4,"collection":"original","drawable":2,"texture":26});
        let first = json!({"model":"mp_f_freemode_01","outfitdata":json!({"components":[item]}).to_string()});
        let unknown = r#"{ "model":"unknown_ped", "metadata":"leave this alone" }"#;
        let last = json!({"sex":1,"pants":{"item":2,"texture":26,"collection":"original"}});
        let data = format!("{first}\r\n\r\n{unknown}\n{last}");
        for ext in ["jsonl", "ndjson"] {
            let db = tmp.path().join(format!("export.{ext}"));
            let dest = tmp.path().join(format!("output-{ext}"));
            fs::write(&db, &data)?;
            run(&old, &new, Some(&db), None, &dest)?;
            let out = fs::read_to_string(dest.join(format!("candidate.{ext}")))?;
            assert!(out.contains(&format!("\r\n\r\n{unknown}\n")));
            assert!(!out.ends_with('\n'));
            let lines = out.lines().collect::<Vec<_>>();
            assert_eq!(lines.len(), 4);
            let row: Value = serde_json::from_str(lines[0])?;
            let skin: Value = serde_json::from_str(row["outfitdata"].as_str().unwrap())?;
            assert_eq!(
                skin["components"][0],
                json!({"component_id":4,"collection":"replacement","drawable":3,"texture":27})
            );
            let last: Value = serde_json::from_str(lines[3])?;
            assert_eq!(
                last["pants"],
                json!({"item":3,"texture":27,"collection":"replacement"})
            );
            let edits: Value =
                serde_json::from_slice(&fs::read(dest.join("appearance-edits.json"))?)?;
            assert_eq!(edits[0]["path"], "/line/1/outfitdata/components/0");
            assert_eq!(edits[0]["old"]["texture"], 26);
            assert_eq!(edits[0]["new"]["texture"], 27);
            assert_eq!(edits[1]["path"], "/line/4/pants");
            let report: Value = serde_json::from_slice(&fs::read(dest.join("migration.json"))?)?;
            assert_eq!(report["review"][0]["path"], "/line/3");
            assert_eq!(report["changed"], 2);
            assert_eq!(report["appearance_format"], ext);
            assert_eq!(
                fs::read(dest.join(format!("rollback/original.{ext}")))?,
                data.as_bytes()
            );
            assert_eq!(fs::read(&db)?, data.as_bytes());
        }
        let invalid = tmp.path().join("invalid.JSONL");
        let failed = tmp.path().join("failed");
        fs::write(&invalid, format!("{first}\n{{\"id\":1,\"id\":2}}"))?;
        let error = run(&old, &new, Some(&invalid), None, &failed).unwrap_err();
        assert!(error.to_string().contains("line 2"));
        assert!(!failed.exists());
        Ok(())
    }

    #[test]
    fn migrate_resources_and_inspect_appearance_exports() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let old = tmp.path().join("old");
        let new = tmp.path().join("new");
        resource(&old, "original", 2, "a")?;
        resource(&new, "replacement", 3, "b")?;
        let db = tmp.path().join("skins.json");
        let offsets = tmp.path().join("offsets.json");
        fs::write(
            &offsets,
            serde_json::to_vec(&json!({
                "old":[{"gender":"female","collection":"original","slot":"lowr","first":500,"count":8}],
                "new":[{"gender":"female","collection":"replacement","slot":"lowr","first":600,"count":8}]
            }))?,
        )?;
        let records = json!([
            {"model":"mp_f_freemode_01","components":[{"component_id":4,"collection":"original","drawable":2,"texture":0},{"component_id":4,"drawable":99,"texture":1}]},
            {"gender":"female","skin":r#"{"pants":{"item":502,"texture":0}}"#},
            {"sex":1,"pants_1":502,"pants_2":0},
            {"model":"mp_m_freemode_01","components":[{"component_id":4,"collection":"original","drawable":2,"texture":0}]}
        ]);
        fs::write(&db, serde_json::to_vec(&records)?)?;
        let dest = tmp.path().join("output");
        run(&old, &new, Some(&db), Some(&offsets), &dest)?;
        let report: Value = serde_json::from_slice(&fs::read(dest.join("migration.json"))?)?;
        assert_eq!(report["changed"], 3);
        assert_eq!(report["review"].as_array().unwrap().len(), 2);
        let out: Value = serde_json::from_slice(&fs::read(dest.join("candidate.json"))?)?;
        assert_eq!(
            out[0]["components"][0],
            json!({"component_id":4,"collection":"replacement","drawable":3,"texture":1})
        );
        assert_eq!(out[0]["components"][1], records[0]["components"][1]);
        assert_eq!(
            serde_json::from_str::<Value>(out[1]["skin"].as_str().unwrap())?["pants"],
            json!({"item":603,"texture":1})
        );
        assert_eq!(out[2]["pants_1"], 603);
        assert_eq!(out[3], records[3]);
        let edits: Value = serde_json::from_slice(&fs::read(dest.join("appearance-edits.json"))?)?;
        assert_eq!(edits[2]["path"], "/2/pants_1");
        assert_eq!(
            edits[2]["old"],
            json!({"collection":null,"drawable":502,"texture":0})
        );
        assert_eq!(
            edits[2]["new"],
            json!({"collection":null,"drawable":603,"texture":1})
        );
        assert_eq!(
            fs::read(dest.join("rollback/offsets.json"))?,
            fs::read(&offsets)?
        );
        assert_eq!(
            fs::read(dest.join("rollback/original.json"))?,
            fs::read(&db)?
        );
        assert_eq!(
            fs::read(
                dest.join("rollback/resource/stream/mp_f_freemode_01_original^lowr_002_u.ydd")
            )?,
            b"same model"
        );
        assert!(run(&old, &new, None, None, &dest).is_err());
        Ok(())
    }

    #[test]
    fn rollback_checks_assets_exports_and_never_overwrites() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let (old, new) = (root.join("before"), root.join("after"));
        resource(&old, "before", 0, "a")?;
        resource(&new, "after", 1, "a")?;
        let db = root.join("outfits.json");
        fs::write(&db, b"[]")?;
        let dest = root.join("migration");
        run(&old, &new, Some(&db), None, &dest)?;
        let out = root.join("restored");
        let count = backup::check(&dest, None)?;
        assert!(count >= 4);
        assert_eq!(backup::check(&dest, Some(&out))?, count);
        assert_eq!(fs::read(out.join("original.json"))?, b"[]");
        assert_eq!(
            pack::migration_inventory(&old, None)?.review_id,
            pack::migration_inventory(&out.join("resource"), None)?.review_id
        );
        assert!(backup::check(&dest, Some(&dest.join("nested"))).is_err());
        assert!(backup::check(&dest, Some(&out)).is_err());
        let failed = root.join("failed");
        let rollback = dest.join("rollback");
        for name in [
            "original.json",
            "resource/fxmanifest.lua",
            "resource/stream/mp_f_freemode_01_before^lowr_000_u.ydd",
        ] {
            let file = rollback.join(name);
            let original = fs::read(&file)?;
            let mut changed = original.clone();
            changed[0] ^= 1;
            fs::write(&file, changed)?;
            assert!(backup::check(&dest, None).is_err());
            assert!(backup::check(&dest, Some(&failed)).is_err());
            assert!(!failed.exists());
            fs::remove_file(&file)?;
            assert!(backup::check(&dest, Some(&failed)).is_err());
            assert!(!failed.exists());
            fs::write(&file, original)?;
        }
        fs::write(rollback.join("extra.txt"), b"unknown")?;
        assert!(backup::check(&dest, Some(&failed)).is_err());
        assert!(!failed.exists());
        assert_eq!(fs::read(out.join("original.json"))?, b"[]");
        Ok(())
    }

    #[test]
    fn split_migration_preserves_groups_and_remaps_nested_outfits() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let mut project = crate::project::Project {
            addon: true,
            group_folders: true,
            resource_size_cap_bytes: Some(11000),
            ..Default::default()
        };
        for i in 0..2 {
            let file = root.join(format!("model{i}.ydd"));
            fs::write(&file, vec![i; 8000])?;
            project.items.push(pack::Item {
                gender: "female".into(),
                slot: "lowr".into(),
                suffix: "u".into(),
                model: file.to_string_lossy().into_owned(),
                ..Default::default()
            });
        }
        let old = crate::publish::export_project(root, "original", &project, false)?;
        project.items.swap(0, 1);
        let new = crate::publish::export_project(root, "replacement", &project, false)?;
        let db = root.join("saved.json");
        let item = json!({"component_id":4,"drawable":0,"texture":0,"collection":"original"});
        let hash = pack::hash("mp_f_freemode_01");
        let data = json!([
            {"model":hash,"components":[item]},
            {"model":(hash as i32).to_string(),"appearance":json!({"components":[item]}).to_string()},
            {"sex":1,"outfit":{"components":[item]}},
            {"model":"unknown_ped","sex":1,"components":[item]}
        ]);
        fs::write(&db, serde_json::to_vec(&data)?)?;
        let dest = root.join("candidate");
        run(&old, &new, Some(&db), None, &dest)?;
        let candidate: Value = serde_json::from_slice(&fs::read(dest.join("candidate.json"))?)?;
        assert_eq!(candidate[0]["components"][0]["collection"], "replacement");
        assert_eq!(candidate[0]["components"][0]["drawable"], 1);
        let nested: Value = serde_json::from_str(candidate[1]["appearance"].as_str().unwrap())?;
        assert_eq!(nested["components"], candidate[0]["components"]);
        assert_eq!(
            candidate[2]["outfit"]["components"],
            candidate[0]["components"]
        );
        assert_eq!(candidate[3], data[3]);
        let restored = root.join("restored");
        backup::check(&dest, Some(&restored))?;
        assert_eq!(fs::read(restored.join("original.json"))?, fs::read(&db)?);
        assert_eq!(
            pack::migration_inventory(&restored.join("resource"), None)?.review_id,
            pack::migration_inventory(&old, None)?.review_id
        );
        let backup = dest.join("rollback/resource");
        assert_eq!(
            pack::migration_inventory(&backup, None)?.review_id,
            pack::migration_inventory(&old, None)?.review_id
        );
        let failed = root.join("incomplete");
        assert!(run(&old.join("original_assets_01"), &new, None, None, &failed).is_err());
        fs::remove_file(new.join("replacement_assets_01/fxmanifest.lua"))?;
        assert!(run(&old, &new, None, None, &failed).is_err());
        assert!(!failed.exists());
        Ok(())
    }

    #[test]
    fn offsets_find_unsorted_ranges_without_crossing_gaps_or_slots() -> Result<()> {
        let mut bases: Bases = serde_json::from_value(json!({
            "old":[
                {"gender":"male","collection":"b","slot":"p_head","first":10,"count":4},
                {"gender":"male","collection":"a","slot":"p_head","first":5,"count":3}
            ],
            "new":[
                {"gender":"male","collection":"b","slot":"p_head","first":0,"count":4},
                {"gender":"male","collection":"a","slot":"p_head","first":6,"count":3}
            ]
        }))?;
        bases.prepare()?;
        assert!(bases.previous("male", "p_head", 4).is_none());
        assert_eq!(bases.previous("male", "p_head", 5).unwrap().collection, "a");
        assert!(bases.previous("male", "p_head", 8).is_none());
        assert_eq!(bases.previous("male", "p_head", 13).unwrap().collection, "b");
        assert!(bases.previous("male", "p_head", 14).is_none());
        assert!(bases.previous("male", "p_lwrist", 11).is_none());
        let mut id = Id {
            gender: "male",
            collection: "a".into(),
            slot: "p_head",
            drawable: 2,
            texture: 0,
        };
        assert_eq!(bases.destination(&id).unwrap().first, 6);
        id.drawable = 3;
        assert!(bases.destination(&id).is_none());
        Ok(())
    }

    #[test]
    fn global_ids_require_explicit_non_overlapping_offsets() -> Result<()> {
        let mut review = Review {
            map: BTreeMap::new(),
            bases: Bases::default(),
            ..Default::default()
        };
        let mut row = json!({"model":"mp_m_freemode_01","props":[{"prop_id":0,"drawable":23,"texture":0},{"prop_id":0,"drawable":-1,"texture":0}]});
        let original = row.clone();
        review.walk(&mut row, None, "", 0)?;
        assert_eq!(row, original);
        assert_eq!(review.checked, 1);
        assert_eq!(review.issues[0]["path"], "/props/0");
        let offsets: Bases = serde_json::from_value(json!({"old":[
            {"gender":"male","collection":"a","slot":"p_head","first":5,"count":6},
            {"gender":"male","collection":"b","slot":"p_head","first":10,"count":4}
        ],"new":[]}))?;
        assert!(offsets.check().is_err());
        Ok(())
    }

    #[test]
    fn mixed_export_reports_each_incomplete_pair_and_unrecognised_record() -> Result<()> {
        let id = Id {
            gender: "female",
            collection: "original".into(),
            slot: "lowr",
            drawable: 2,
            texture: 0,
        };
        let mapping = Mapping {
            old: id.clone(),
            new: Some(Id { drawable: 3, ..id }),
            status: "moved",
            report_steps: Vec::new(),
        };
        let mut review = Review {
            map: BTreeMap::from([(&mapping.old, &mapping)]),
            bases: Bases::default(),
            ..Default::default()
        };
        let mut records = json!([
            {"sex":1,"pants":{"item":2,"texture":0,"collection":"original"},
             "torso_1":12,"shoes_2":1,"watch":{"texture":0},"mask":{"item":8},
             "hair":{"style":8,"texture":0},"faceFeatures":[0.1,0.3],"helmet_1":-1},
            {"id":"unsupported","skin":{"customGarments":[{}]}},
            {"sex":1,"skin":"{\"pants_1\":502}"},
            {"sex":1,"arms":7}
        ]);
        records[0]["outfit_name"] = "Blue coat".into();
        let mut expected = records.clone();
        expected[0]["pants"]["item"] = 3.into();
        review.walk(&mut records, None, "", 0)?;
        assert_eq!(records, expected);
        assert_eq!(review.edits.len(), 1);
        let paths: BTreeSet<_> = review
            .issues
            .iter()
            .map(|v| v["path"].as_str().unwrap())
            .collect();
        assert_eq!(review.issues.len(), 7);
        assert_eq!(review.records[0].title, "/0 · Blue coat");
        assert_eq!(review.records[0].ranges, [0..4, 0..1]);
        assert_eq!(
            paths,
            BTreeSet::from([
                "/0/torso_1",
                "/0/shoes_2",
                "/0/watch",
                "/0/mask",
                "/1",
                "/2/skin/pants_1",
                "/3/arms"
            ])
        );
        Ok(())
    }

    #[test]
    fn multi_pass_migration_preserves_inputs_and_records_the_chain() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let old = tmp.path().join("old");
        let new = tmp.path().join("new");
        resource(&old, "original", 2, "a")?;
        resource(&new, "replacement", 3, "b")?;
        let texture = new.join("stream/mp_f_freemode_01_replacement^lowr_diff_003_b_uni.ytd");
        fs::write(&texture, b"converted twice")?;
        let fingerprint = |root: &Path| -> Result<String> {
            let (items, _) = rows(&pack::migration_inventory(root, None)?)?;
            Ok(signature_key(items.values().next().unwrap()))
        };
        let start = fingerprint(&old)?;
        let end = fingerprint(&new)?;
        let mid = "a".repeat(64);
        let db = tmp.path().join("looks.json");
        let input = json!({"sex":1,"pants":{"item":2,"texture":0,"collection":"original"}});
        fs::write(&db, serde_json::to_vec(&input)?)?;
        let reports = [
            tmp.path().join("second.json"),
            tmp.path().join("first.json"),
        ];
        for (path, pair) in reports.iter().zip([[&mid, &end], [&start, &mid]]) {
            fs::write(
                path,
                serde_json::to_vec(&json!({"variation_links":[pair]}))?,
            )?;
        }
        let dest = tmp.path().join("result");
        let review = run_with_reports(&old, &new, Some(&db), None, &reports, None, &dest)?;
        assert!(review.rows[2][0].1.contains("2 passes"));
        let report = checked_json(&fs::read(dest.join("migration.json"))?)?;
        assert_eq!(report["mapping"][0]["report_steps"], json!([2, 1]));
        assert_eq!(report["changed"], 1);
        for (i, path) in reports.iter().enumerate() {
            let copy = report["optimisation_reports"][i].as_str().unwrap();
            assert_eq!(fs::read(dest.join(copy))?, fs::read(path)?);
        }
        let candidate = checked_json(&fs::read(dest.join("candidate.json"))?)?;
        assert_eq!(
            candidate["pants"],
            json!({"item":3,"texture":1,"collection":"replacement"})
        );
        assert_eq!(checked_json(&fs::read(&db)?)?, input);
        assert_eq!(
            fs::read(dest.join("rollback/original.json"))?,
            fs::read(&db)?
        );
        assert_eq!(fingerprint(&old)?, start);
        assert_eq!(fingerprint(&new)?, end);
        fs::write(&reports[1], b"invalid")?;
        let bad = tmp.path().join("invalid");
        assert!(run_with_reports(&old, &new, None, None, &reports, None, &bad).is_err());
        assert!(!bad.exists());
        Ok(())
    }

    #[test]
    fn reports_do_not_guess_between_destinations_or_reuse_a_pass() {
        let (id, _) = parse("mp_f_freemode_01_old^lowr_007_r.ydd").unwrap();
        let key = |n| ("female", "lowr", [1; 32], Some([n; 32]));
        let old = Inventory::from([(id.clone(), key(0))]);
        let mut new = Inventory::from([(id.clone(), key(2))]);
        let link = |a, b| (signature_key(&key(a)), signature_key(&key(b)));
        let pair = |a, b| Links::from([link(a, b)]);
        let status = |target: &Inventory, reports: &[Links]| {
            compare_with_reports(&old, target, reports)[0].status
        };
        assert_eq!(
            status(&new, &[Links::from([link(0, 1), link(1, 2)])]),
            "missing_or_modified"
        );
        assert_eq!(
            status(&new, &[pair(0, 1), pair(0, 2)]),
            "conflicting_reports"
        );
        assert_eq!(status(&new, &[pair(0, 2), pair(2, 0)]), "cyclic_reports");
        assert_eq!(status(&new, &[pair(0, 1), pair(1, 2)]), "optimised");
        new.insert(
            Id {
                drawable: 8,
                ..id.clone()
            },
            key(1),
        );
        assert_eq!(status(&new, &[pair(0, 1), pair(1, 2)]), "ambiguous");
        new.insert(id, key(0));
        assert_eq!(status(&new, &[pair(0, 1), pair(0, 2)]), "unchanged");
    }

    #[test]
    fn converted_variations_require_a_trusted_unique_same_slot_match() -> Result<()> {
        let (id, _) = parse("mp_f_freemode_01_old^lowr_007_r.ydd").unwrap();
        let original = ("female", "lowr", [1; 32], Some([2; 32]));
        let changed = ("female", "lowr", [3; 32], Some([4; 32]));
        let old = Inventory::from([(id.clone(), original)]);
        let next = Id {
            drawable: 12,
            texture: 2,
            ..id.clone()
        };
        let mut new = Inventory::from([(next.clone(), changed)]);
        let link = [signature_key(&original), signature_key(&changed)];
        let links = read_links(&serde_json::to_vec(&json!({"variation_links":[link]}))?)?;
        assert!(compare(&old, &new)[0].new.is_none());
        let mapping = &compare_with_links(&old, &new, &links)[0];
        assert_eq!(mapping.status, "optimised");
        assert_eq!(mapping.new.as_ref(), Some(&next));
        new.insert(
            Id {
                drawable: 13,
                ..next.clone()
            },
            changed,
        );
        assert_eq!(
            compare_with_links(&old, &new, &links)[0].status,
            "ambiguous"
        );
        new.insert(id.clone(), original);
        assert_eq!(
            compare_with_links(&old, &new, &links)[0].status,
            "unchanged"
        );
        for (gender, slot, tex) in [
            ("male", "lowr", changed.3),
            ("female", "jbib", changed.3),
            ("female", "lowr", None),
        ] {
            let different = (gender, slot, changed.2, tex);
            let wrong = Inventory::from([(
                Id {
                    gender,
                    slot,
                    ..next.clone()
                },
                different,
            )]);
            let forged = Links::from([(signature_key(&original), signature_key(&different))]);
            assert!(compare_with_links(&old, &wrong, &forged)[0].new.is_none());
        }
        assert!(
            read_links(&serde_json::to_vec(
                &json!({"variation_links":[link,link]})
            )?)
            .is_err()
        );
        assert!(read_links(br#"{"files":[]}"#).is_err());
        Ok(())
    }

    #[test]
    fn edited_appearance_input_rejects_rollback_publication() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let input = tmp.path().join("appearance.json");
        let copy = tmp.path().join("original.json");
        fs::write(&input, b"[1]")?;
        fs::copy(&input, &copy)?;
        assert_eq!(backup::verified_input(&input, &copy)?, b"[1]");
        fs::write(&input, b"[2]")?;
        assert!(backup::verified_input(&input, &copy).is_err());
        fs::remove_file(input.as_path())?;
        assert!(backup::verified_input(&input, &copy).is_err());
        Ok(())
    }

    #[test]
    fn reject_ambiguous_moves_and_skip_alternates() {
        assert!(parse("mp_m_freemode_01_dlc^jbib_003_u_1.ydd").is_none());
        let (id, _) = parse("mp_m_freemode_01_p_bundle^p_head_009.ydd").unwrap();
        assert_eq!(id.collection, "bundle");
        let key = ("male", "p_head", [4; 32], None);
        let old = Inventory::from([(id.clone(), key)]);
        let mut new = Inventory::from([
            (
                Id {
                    drawable: 2,
                    ..id.clone()
                },
                key,
            ),
            (
                Id {
                    drawable: 3,
                    ..id.clone()
                },
                key,
            ),
        ]);
        assert_eq!(compare(&old, &new)[0].status, "ambiguous");
        new.insert(id, key);
        assert_eq!(compare(&old, &new)[0].status, "unchanged");
    }
}
