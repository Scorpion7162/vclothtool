//! Last large desktop scan. No paths or warning strings are persisted.
//! The caller recomputes the full content digest before looking up any entry.
use super::{CheckCache, Inspection};
use crate::preview::{MeshInspection, TextureInspection};
use anyhow::Result;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{Read, Write},
    path::Path,
    sync::Arc,
};

pub(super) type Index = HashMap<([u8; 32], &'static str), Inspection>;
const MAX: usize = 8 << 20;
const ENTRIES: usize = 32768;

#[derive(serde::Serialize, serde::Deserialize)]
enum Summary<M, T> {
    Model(M),
    Texture(T),
}

fn checksum(bytes: &[u8]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(concat!("v1:", env!("CARGO_PKG_VERSION"), "\0"));
    hash.update(bytes);
    hash.finalize().into()
}

fn decode(bytes: &[u8]) -> Option<Index> {
    let (digest, body) = bytes.split_at_checked(32)?;
    if digest != checksum(body) {
        return None;
    }
    let mut index = Index::new();
    for line in body.split(|&b| b == b'\n').filter(|line| !line.is_empty()) {
        if line.len() > 8192 || index.len() >= ENTRIES {
            return None;
        }
        let (hash, summary): ([u8; 32], Summary<MeshInspection, TextureInspection>) =
            serde_json::from_slice(line).ok()?;
        let mut item = Inspection {
            hash: Some(hash),
            ..Default::default()
        };
        let ext = match summary {
            Summary::Model(mesh) => {
                item.mesh = Some(Arc::new(mesh));
                "ydd"
            }
            Summary::Texture(maps) if maps.valid_summary() => {
                item.maps = Some(Arc::new(maps));
                "ytd"
            }
            _ => return None,
        };
        if index.insert((hash, ext), item).is_some() {
            return None;
        }
    }
    Some(index)
}

pub(super) fn load(path: &Path) -> Index {
    let _span = crate::profile::span("summary.load");
    let mut bytes = Vec::new();
    File::open(path)
        .ok()
        .and_then(|file| file.take((MAX + 33) as u64).read_to_end(&mut bytes).ok())
        .filter(|&n| n <= MAX + 32)
        .and_then(|_| decode(&bytes))
        .unwrap_or_default()
}

pub(super) fn store(path: &Path, cache: &CheckCache<'_>) -> Result<()> {
    let _span = crate::profile::span("summary.store");
    let Some(dir) = path.parent() else {
        return Ok(());
    };
    let mut seen = HashSet::new();
    let mut body = Vec::new();
    let mut changed = false;
    for (&(_, ext), &index) in &cache.diagnostics {
        let item = &cache.inspections[index];
        let Some(hash) = item.hash else { continue };
        if !item.cacheable() || item.size > 8 << 20 {
            continue;
        }
        let summary = match (ext, item.mesh.as_deref(), item.maps.as_deref()) {
            ("ydd", Some(mesh), None) => Summary::Model(mesh),
            ("ytd", None, Some(maps)) if maps.valid_summary() => Summary::Texture(maps),
            _ => continue,
        };
        if !seen.insert((hash, ext)) {
            continue;
        }
        if seen.len().is_multiple_of(512) {
            crate::progress::checkpoint()?;
        }
        let start = body.len();
        serde_json::to_writer(&mut body, &(hash, summary))?;
        body.push(b'\n');
        if body.len() > MAX {
            body.truncate(start);
            break;
        }
        changed |= !cache
            .summaries
            .as_ref()
            .is_some_and(|index| index.contains_key(&(hash, ext)));
        if seen.len() == ENTRIES {
            break;
        }
    }
    if !changed || body.is_empty() {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(&checksum(&body))?;
    tmp.write_all(&body)?;
    tmp.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::TextureLimits;

    #[test]
    fn summary_checks_version_digest_kind_and_warning_limits() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("index");
        let mut cache = CheckCache::default();
        let hash = [2; 32];
        let summary: TextureInspection = serde_json::from_str(
            r#"[{"width":512,"height":512,"role":1,"missing":false,"invalid":false}]"#,
        )?;
        cache.inspections.push(Inspection {
            maps: Some(Arc::new(summary)),
            hash: Some(hash),
            size: 256,
            ..Default::default()
        });
        cache.diagnostics.insert(("private-name.ytd", "ytd"), 0);
        store(&path, &cache)?;
        let index = load(&path);
        assert_eq!(index.len(), 1);
        let hit = &index[&(hash, "ytd")];
        assert!(!index.contains_key(&(hash, "ydd")));
        assert!(!index.contains_key(&([3; 32], "ytd")));
        assert!(
            hit.clone()
                .with_limits(TextureLimits([1024, 1024, 1024]))
                .issue
                .is_none()
        );
        assert!(
            hit.clone()
                .with_limits(TextureLimits([1024, 256, 1024]))
                .issue
                .unwrap()
                .1
                .contains("normal over 256px")
        );
        let mut bytes = std::fs::read(path)?;
        assert!(!String::from_utf8_lossy(&bytes).contains("private-name"));
        bytes[0] ^= 1;
        assert!(decode(&bytes).is_none());
        assert!(decode(&bytes[..16]).is_none());
        let body = String::from_utf8_lossy(&bytes[32..]).replace("\"role\":1", "\"role\":9");
        let mut invalid = checksum(body.as_bytes()).to_vec();
        invalid.extend(body.as_bytes());
        assert!(decode(&invalid).is_none());
        Ok(())
    }
}
