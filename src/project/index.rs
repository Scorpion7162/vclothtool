//! The cache contains only row boundaries, never item data or asset-check results.
//! Reassemble the metadata from the current manifest, decode every byte between
//! delimiters, then let resolve_project perform the usual managed-path checks.
use super::Project;
use crate::{pack::Item, progress};
use anyhow::{Context, Result, ensure};
use rayon::prelude::*;
use serde::de::{DeserializeOwned, IgnoredAny};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub(super) const MIN_BYTES: usize = 1024 * 1024;
pub(super) const MAX_BYTES: usize = 512 * 1024 * 1024;
const MAX_ITEMS: usize = 1_000_000;
const MIN_ITEMS: usize = 256;

fn location(path: &Path) -> Option<PathBuf> {
    let id = Sha256::digest(path.as_os_str().as_encoded_bytes());
    Some(
        crate::session_file()?
            .with_file_name("project-index-v1")
            .join(format!("{id:x}.idx")),
    )
}

fn skip_space(bytes: &[u8], at: &mut usize) {
    while matches!(bytes.get(*at), Some(b' ' | b'\t' | b'\n' | b'\r')) {
        *at += 1;
    }
}

fn consume<T: DeserializeOwned>(bytes: &[u8], at: &mut usize) -> Option<T> {
    let mut stream = serde_json::Deserializer::from_slice(bytes.get(*at..)?).into_iter::<T>();
    let value = stream.next()?.ok()?;
    *at += stream.byte_offset();
    skip_space(bytes, at);
    Some(value)
}

// Find the top-level array independently, even on a cache hit. Nested "items"
// keys and escaped text inside labels must never be treated as delimiters.
fn opening(bytes: &[u8]) -> Option<usize> {
    let mut at = 0;
    skip_space(bytes, &mut at);
    if bytes.get(at) != Some(&b'{') {
        return None;
    }
    loop {
        at += 1;
        let key = consume::<String>(bytes, &mut at)?;
        if bytes.get(at) != Some(&b':') {
            return None;
        }
        at += 1;
        skip_space(bytes, &mut at);
        if key == "items" {
            return (bytes.get(at) == Some(&b'[')).then_some(at);
        }
        consume::<IgnoredAny>(bytes, &mut at)?;
        if bytes.get(at) != Some(&b',') {
            return None;
        }
    }
}

fn scan(bytes: &[u8], start: usize) -> Result<Option<Vec<usize>>> {
    let mut offsets = vec![start];
    let mut at = start;
    while offsets.len() <= MAX_ITEMS {
        if offsets.len().is_multiple_of(256) {
            progress::checkpoint()?;
        }
        at += 1;
        if consume::<IgnoredAny>(bytes, &mut at).is_none() {
            return Ok(None);
        }
        offsets.push(at);
        match bytes.get(at) {
            Some(b',') => {}
            Some(b']') => return Ok((offsets.len() > MIN_ITEMS).then_some(offsets)),
            _ => return Ok(None),
        }
    }
    Ok(None)
}

fn read(path: &Path, digest: &[u8], bytes: &[u8], start: usize) -> Option<Vec<usize>> {
    let mut file = fs::File::open(path).ok()?;
    let mut stored = [0; 32];
    file.read_exact(&mut stored).ok()?;
    if stored != digest {
        return None;
    }
    let mut data = Vec::new();
    file.take((MAX_ITEMS * 4 + 1) as u64)
        .read_to_end(&mut data)
        .ok()?;
    if !data.len().is_multiple_of(4) || data.len() < MIN_ITEMS * 4 {
        return None;
    }
    let mut offsets = Vec::with_capacity(data.len() / 4 + 1);
    offsets.push(start);
    for block in data.as_chunks::<4>().0 {
        let next = u32::from_le_bytes(*block) as usize;
        if next <= *offsets.last()? || !matches!(bytes.get(next), Some(b',' | b']')) {
            return None;
        }
        offsets.push(next);
    }
    let (&last, others) = offsets.split_last()?;
    if bytes[last] != b']' || others[1..].iter().any(|&n| bytes[n] != b',') {
        return None;
    }
    Some(offsets)
}

fn store(path: &Path, digest: &[u8], offsets: &[usize]) -> Result<()> {
    let dir = path.parent().context("Index folder")?;
    fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    let mut bytes = Vec::with_capacity(32 + offsets.len() * 4);
    bytes.extend_from_slice(digest);
    for &at in &offsets[1..] {
        bytes.extend_from_slice(&u32::try_from(at)?.to_le_bytes());
    }
    temp.write_all(&bytes)?;
    temp.persist(path)?;
    Ok(())
}

fn metadata(bytes: &[u8], offsets: &[usize]) -> Result<Project> {
    let begin = offsets[0] + 1;
    let end = *offsets.last().context("Missing array end")?;
    let mut header = Vec::with_capacity(begin + bytes.len() - end);
    header.extend_from_slice(&bytes[..begin]);
    header.extend_from_slice(&bytes[end..]);
    let project: Project = serde_json::from_slice(&header)?;
    ensure!(project.items.is_empty(), "Unexpected item data");
    Ok(project)
}

fn decode(bytes: &[u8], offsets: &[usize]) -> Result<Project> {
    let mut project = metadata(bytes, offsets)?;
    let pool = progress::pool((offsets.len() - 1).div_ceil(256).min(8))?;
    progress::report(format_args!("Opening {} garments", offsets.len() - 1));
    // Indexed parallel iteration preserves project order. Each slice has to
    // contain exactly one whole item. A bogus cache cannot omit or inject rows.
    let items: Result<Vec<Item>> = pool.install(|| {
        offsets
            .par_windows(2)
            .enumerate()
            .map(|(i, w)| {
                if i.is_multiple_of(128) {
                    progress::checkpoint()?;
                }
                Ok(serde_json::from_slice(&bytes[w[0] + 1..w[1]])?)
            })
            .collect()
    });
    project.items = items?;
    Ok(project)
}

fn digest(bytes: &[u8]) -> Result<[u8; 32]> {
    let mut hasher = Sha256::new();
    for chunk in bytes.chunks(4 * 1024 * 1024) {
        progress::checkpoint()?;
        hasher.update(chunk);
    }
    Ok(hasher.finalize().into())
}

// A disk index is only a hint until *every* row has been decoded. Paged opens
// skip most rows, so only reuse boundaries scanned here in this process.
// Keep one set of offsets, never the manifest, resolved paths or asset status.
#[derive(Default)]
struct PageIndex {
    hash: [u8; 32],
    offsets: Vec<usize>,
}

impl PageIndex {
    fn page(&mut self, bytes: &[u8], start: usize, end: usize) -> Result<Option<(Project, usize)>> {
        let hash = digest(bytes)?;
        if self.offsets.is_empty() || self.hash != hash {
            let Some(first) = opening(bytes) else {
                return Ok(None);
            };
            let Some(offsets) = scan(bytes, first)? else {
                return Ok(None);
            };
            *self = Self { hash, offsets };
        }
        let total = self.offsets.len() - 1;
        let mut project = metadata(bytes, &self.offsets)?;
        let start = start.min(total);
        for pair in self.offsets[start..=end.clamp(start, total)].windows(2) {
            if project.items.len().is_multiple_of(128) {
                progress::checkpoint()?;
            }
            project
                .items
                .push(serde_json::from_slice(&bytes[pair[0] + 1..pair[1]])?);
        }
        Ok(Some((project, total)))
    }
}

pub(super) fn page(bytes: &[u8], start: usize, end: usize) -> Result<Option<(Project, usize)>> {
    // A single MCP session dispatches successive requests on the same thread.
    thread_local! {
        static PAGES: std::cell::RefCell<PageIndex> = std::cell::RefCell::new(PageIndex::default());
    }
    PAGES.with_borrow_mut(|index| index.page(bytes, start, end))
}

fn indexed(bytes: &[u8], cache: Option<&Path>) -> Result<Option<Project>> {
    let Some(start) = opening(bytes) else {
        return Ok(None);
    };
    let hash = digest(bytes)?;
    if let Some(offsets) = cache.and_then(|path| read(path, &hash, bytes, start)) {
        if let Ok(project) = decode(bytes, &offsets) {
            return Ok(Some(project));
        }
        progress::checkpoint()?;
    }
    let Some(offsets) = scan(bytes, start)? else {
        return Ok(None);
    };
    let Ok(project) = decode(bytes, &offsets) else {
        progress::checkpoint()?;
        return Ok(None);
    };
    if let Some(path) = cache {
        let _ = store(path, &hash, &offsets);
    }
    Ok(Some(project))
}

pub(super) fn parse(path: &Path, bytes: &[u8]) -> Result<Project> {
    if (MIN_BYTES..=MAX_BYTES).contains(&bytes.len())
        && let Some(p) = indexed(bytes, location(path).as_deref())?
    {
        return Ok(p);
    }
    Ok(serde_json::from_slice(bytes)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Project {
        Project {
            items: (0..513)
                .map(|index| Item {
                    index,
                    model: format!("garment_{index}.ydd"),
                    tags: vec![r#"foo ] , { "items": ["#.into()],
                    ..Default::default()
                })
                .collect(),
            female: true,
            collection_name: "test".into(),
            ..Default::default()
        }
    }
    #[test]
    fn page_boundaries_follow_the_bytes_and_only_decode_requested_rows() -> Result<()> {
        let mut index = PageIndex::default();
        let mut sample = fixture();
        let original = serde_json::to_vec_pretty(&sample)?;
        let (first, count) = index.page(&original, 0, 3)?.unwrap();
        assert_eq!(count, 513);
        assert_eq!(first.items, sample.items[..3]);
        let offsets = index.offsets.as_ptr();
        let (last, _) = index.page(&original, 512, usize::MAX)?.unwrap();
        assert_eq!(last.items, sample.items[512..]);
        assert_eq!(index.offsets.as_ptr(), offsets);
        let (none, _) = index.page(&original, usize::MAX, usize::MAX)?.unwrap();
        assert!(none.items.is_empty());
        sample.items.swap(0, 512);
        let changed = serde_json::to_vec_pretty(&sample)?;
        assert_eq!(original.len(), changed.len());
        assert_eq!(
            index.page(&changed, 0, 1)?.unwrap().0.items[0],
            sample.items[0]
        );
        let mut invalid = serde_json::to_value(sample)?;
        invalid["items"][256] = serde_json::json!(42);
        let bytes = serde_json::to_vec(&invalid)?;
        assert_eq!(index.page(&bytes, 0, 1)?.unwrap().1, 513);
        assert!(index.page(&bytes, 256, 257).is_err());
        assert!(index.page(&bytes[..bytes.len() - 1], 0, 1).is_err());
        Ok(())
    }

    #[test]
    fn cold_warm_and_modified_rows_preserve_order_and_metadata() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("rows.idx");
        let mut sample = fixture();
        for pretty in [false, true] {
            let bytes = if pretty {
                serde_json::to_vec_pretty(&sample)?
            } else {
                serde_json::to_vec(&sample)?
            };
            for _ in 0..2 {
                let loaded = indexed(&bytes, Some(&path))?.unwrap();
                assert_eq!(loaded.items, sample.items);
                assert_eq!(loaded.collection_name, "test");
                assert!(loaded.female);
            }
            assert_eq!(fs::metadata(&path)?.len(), 32 + 513 * 4);
            let mut corrupt = fs::read(&path)?;
            corrupt.drain(32..36);
            fs::write(&path, corrupt)?;
            assert_eq!(indexed(&bytes, Some(&path))?.unwrap().items, sample.items);
            sample.items[510].index += 1;
            let changed = if pretty {
                serde_json::to_vec_pretty(&sample)?
            } else {
                serde_json::to_vec(&sample)?
            };
            assert_eq!(changed.len(), bytes.len());
            assert!(
                read(
                    &path,
                    &Sha256::digest(&changed),
                    &changed,
                    opening(&changed).unwrap()
                )
                .is_none()
            );
            assert_eq!(indexed(&changed, Some(&path))?.unwrap().items, sample.items);
        }
        Ok(())
    }
    #[test]
    fn nested_fields_and_invalid_input_do_not_bypass_deserialisation() -> Result<()> {
        let bytes = br#"{"unknown":{"items":[1,2]},"items":[]}"#;
        assert_eq!(opening(bytes), Some(bytes.len() - 3));
        assert!(indexed(bytes, None)?.is_none());
        let mut bytes = serde_json::to_vec(&fixture())?;
        bytes.pop();
        assert!(indexed(&bytes, None)?.is_none());
        assert!(serde_json::from_slice::<Project>(&bytes).is_err());
        Ok(())
    }
}
