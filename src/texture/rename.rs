use super::*;

// Index only requested names. Duplicate entries must stay ambiguous even when
// the same name appears more than twice.
pub(super) fn lookup<'a, T>(
    names: &'a [String],
    requested: &BTreeMap<String, T>,
) -> BTreeMap<&'a str, Option<usize>> {
    let mut indices = BTreeMap::new();
    for (i, name) in names.iter().enumerate() {
        if requested.contains_key(name) {
            indices
                .entry(name.as_str())
                .and_modify(|index| *index = None)
                .or_insert(Some(i));
        }
    }
    indices
}

// Legacy shader parameters normally share the dictionary descriptor. Some
// drawables instead store a separate named sampler in the same shader group.
pub(super) fn apply(
    file: &mut Resource,
    header: &mut [u8; 16],
    entries: &[usize],
    names: &[String],
    renames: &BTreeMap<String, String>,
) -> Result<()> {
    let mut targets = BTreeMap::new();
    let mut final_names = BTreeSet::new();
    let indices = lookup(names, renames);
    for (old, new) in renames {
        ensure!(
            !new.trim().is_empty()
                && new.len() <= 255
                && new.is_ascii()
                && !new
                    .bytes()
                    .any(|c| c.is_ascii_control() || matches!(c, b'/' | b'\\' | b':')),
            "Invalid embedded texture name {new:?}"
        );
        let index = indices
            .get(old.as_str())
            .with_context(|| format!("Missing embedded texture {old}"))?
            .with_context(|| format!("Ambiguous embedded texture {old}"))?;
        let descriptor = entries[index];
        ensure!(
            final_names.insert(new.to_ascii_lowercase()),
            "Duplicate embedded texture name {new}"
        );
        targets.insert(descriptor, (old, new));
    }
    for name in names {
        ensure!(
            renames.contains_key(name) || !final_names.contains(&name.to_ascii_lowercase()),
            "Embedded texture name already exists: {name}"
        );
    }

    let b = file.buffers();
    let mut links = BTreeMap::new();
    let mut tables = Vec::new();
    let mut seen = BTreeSet::new();
    for drawable in b.list(0x30)? {
        if b.read::<8>(drawable + 16)? == [0; 8] {
            continue;
        }
        let group = b.ptr(drawable + 16)?;
        if b.read::<8>(group + 8)? == [0; 8] {
            continue;
        }
        let dict = b.ptr(group + 8)?;
        if b.short(dict + 56)? == 0 {
            continue;
        }
        let mut members = b.list(dict + 48)?;
        if !members.iter().any(|t| targets.contains_key(t)) {
            continue;
        }
        let hashes = b.ptr(dict + 32)?;
        let pointers = b.ptr(dict + 48)?;
        ensure!(
            b.short(dict + 40)? == members.len()
                && hashes + 4 * members.len() <= file.1
                && pointers + 8 * members.len() <= file.1,
            "Invalid embedded texture hash table"
        );
        let mut rows = Vec::with_capacity(members.len());
        let mut group_names = BTreeMap::new();
        for (i, &descriptor) in members.iter().enumerate() {
            let mut hash = u32::from_le_bytes(b.read(hashes + 4 * i)?);
            if let Some(&(old, new)) = targets.get(&descriptor) {
                ensure!(
                    hash == crate::pack::hash(&old.to_ascii_lowercase()),
                    "Texture hash mismatch for {old}"
                );
                hash = crate::pack::hash(&new.to_ascii_lowercase());
                links.insert(descriptor, descriptor);
                group_names.insert(old.to_ascii_lowercase(), descriptor);
            }
            rows.push((hash, b.read::<8>(pointers + 8 * i)?));
        }
        rows.sort_unstable_by_key(|pair| pair.0);
        ensure!(
            rows.windows(2).all(|w| w[0].0 != w[1].0),
            "Embedded texture hash collision"
        );
        if seen.insert(dict) {
            tables.push((hashes, pointers, rows));
        }
        if b.short(group + 24)? == 0 {
            continue;
        }
        // Hash/pointer pairs above need dictionary order. Samplers only need membership.
        members.sort_unstable();
        for shader in b.list(group + 16)? {
            let count = usize::from(b.read::<1>(shader + 16)?[0]);
            if count == 0 {
                continue;
            }
            let params = b.ptr(shader)?;
            ensure!(params + 16 * count <= file.1, "Invalid shader parameters");
            for i in 0..count {
                let at = params + 16 * i;
                if b.read::<1>(at)?[0] != 0 || b.read::<8>(at + 8)? == [0; 8] {
                    continue;
                }
                let sampler = b.ptr(at + 8)?;
                if members.binary_search(&sampler).is_ok() || b.read::<8>(sampler + 40)? == [0; 8] {
                    continue;
                }
                ensure!(sampler + 48 <= file.1, "Invalid shader texture descriptor");
                let start = b.ptr(sampler + 40)?;
                let raw =
                    b.0.get(start..file.1)
                        .context("Invalid shader texture name")?;
                let end = raw
                    .iter()
                    .take(1024)
                    .position(|&c| c == 0)
                    .context("Invalid shader texture name")?;
                let name = String::from_utf8_lossy(&raw[..end]).to_ascii_lowercase();
                if let Some(&entry) = group_names.get(&name) {
                    ensure!(
                        links.insert(sampler, entry).is_none_or(|old| old == entry),
                        "Ambiguous shared shader sampler"
                    );
                }
            }
        }
    }

    // Allocate fresh strings in system memory. Graphics addresses are relative
    // to the graphics segment, so moving that segment preserves texture data.
    let size = targets.values().map(|(_, new)| new.len() + 1).sum();
    let flags = u32::from_le_bytes(header[8..12].try_into()?);
    let graphics = file.0.len() - file.1;
    let (flags, system, mut cursor) =
        growth::allocate(flags, file.1, size, (256 << 20) - graphics)?;
    file.0.resize(system + graphics, 0);
    file.0.copy_within(file.1..file.1 + graphics, system);
    file.0[file.1..system].fill(0);
    file.1 = system;
    header[8..12].copy_from_slice(&flags.to_le_bytes());
    let mut strings = BTreeMap::new();
    for (entry, (_, new)) in targets {
        strings.insert(entry, (0x50000000u64 + cursor as u64).to_le_bytes());
        file.0[cursor..cursor + new.len()].copy_from_slice(new.as_bytes());
        cursor += new.len() + 1;
    }
    for (descriptor, entry) in links {
        file.0[descriptor + 40..descriptor + 48].copy_from_slice(&strings[&entry]);
    }
    for (hashes, pointers, rows) in tables {
        for (i, (hash, pointer)) in rows.into_iter().enumerate() {
            file.0[hashes + i * 4..hashes + i * 4 + 4].copy_from_slice(&hash.to_le_bytes());
            file.0[pointers + i * 8..pointers + i * 8 + 8].copy_from_slice(&pointer);
        }
    }
    Ok(())
}

#[test]
fn lookup_preserves_case_and_detects_ambiguous_names() {
    let names = ["x", "X", "x", "other", "x"].map(String::from);
    let requested = BTreeMap::from([("x".to_owned(), ()), ("X".to_owned(), ())]);
    let indices = lookup(&names, &requested);
    assert_eq!(indices, BTreeMap::from([("x", None), ("X", Some(1))]));
}
