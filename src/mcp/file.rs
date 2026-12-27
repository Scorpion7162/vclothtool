use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const PREVIEW_CACHE_MAX_SESSIONS: usize = 4;
const PREVIEW_CACHE_MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const PREVIEW_CACHE_TTL_SECS: u64 = 1800;

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct StagedPreviewMeta {
    pub revision: String,
    pub target: String,
    pub resource_rel: String,
    pub file_count: u64,
    pub total_bytes: u64,
    pub warnings: Vec<crate::audit::Finding>,
    pub warning_count: u64,
    pub next_warning_offset: Option<u64>,
    pub included_items: Option<Vec<usize>>,
    pub expansion: Option<crate::pack::ExpansionSummary>,
}

fn preview_cache_dir() -> PathBuf {
    std::env::temp_dir().join("vclothtool-preview-cache")
}

fn reserve_preview_space(dir: &Path, incoming: u64) -> Result<()> {
    ensure!(
        incoming <= PREVIEW_CACHE_MAX_BYTES,
        "This preview exceeds the 2 GiB cache limit. Preview a smaller selection."
    );
    let now = std::time::SystemTime::now();
    let mut sessions = Vec::new();
    let mut total_bytes = u128::from(incoming);
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_name() == ".lock" {
            continue;
        }
        let meta = match entry.metadata() {
            Ok(meta) => meta,
            Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
            Err(err) => return Err(err.into()),
        };
        let age = meta
            .modified()
            .ok()
            .and_then(|m| now.duration_since(m).ok())
            .map_or(0, |d| d.as_secs());
        if age > PREVIEW_CACHE_TTL_SECS {
            if !meta.is_dir() {
                let _ = fs::remove_file(&path);
                continue;
            }
            if fs::remove_dir_all(&path).is_ok() {
                continue;
            }
        }
        if meta.is_dir() && entry.file_name().as_encoded_bytes().starts_with(b"prv-") {
            let mtime = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
            let Some(info) = fs::read_to_string(path.join("meta.json"))
                .ok()
                .and_then(|s| serde_json::from_str::<StagedPreviewMeta>(&s).ok())
            else {
                fs::remove_dir_all(&path).context("Removing unreadable preview")?;
                continue;
            };
            total_bytes += u128::from(info.total_bytes);
            sessions.push((mtime, info.total_bytes, path));
        }
    }
    sessions.sort_by_key(|(mtime, _, _)| *mtime);
    let mut remaining = sessions.len() + 1;
    let fits = |count, bytes| {
        count <= PREVIEW_CACHE_MAX_SESSIONS && bytes <= u128::from(PREVIEW_CACHE_MAX_BYTES)
    };
    for (_, bytes, path) in sessions {
        if fits(remaining, total_bytes) {
            return Ok(());
        }
        if fs::remove_dir_all(&path).is_ok() {
            remaining -= 1;
            total_bytes -= u128::from(bytes);
        }
    }
    ensure!(
        fits(remaining, total_bytes),
        "Cannot free enough preview cache space"
    );
    Ok(())
}

fn publish_preview(
    root: &Path,
    temp: tempfile::TempDir,
    preview_id: &str,
    meta: &StagedPreviewMeta,
) -> Result<PathBuf> {
    fs::write(temp.path().join("meta.json"), serde_json::to_vec(meta)?)?;
    // HTTP workers and stdio processes share this cache. Reserve and publish
    // under one lock so concurrent builders cannot claim the same space.
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join(".lock"))?;
    lock.lock()?;
    reserve_preview_space(root, meta.total_bytes)?;
    let final_dir = root.join(preview_id);
    fs::rename(temp.path(), &final_dir)?;
    let _ = temp.keep();
    let _ = fs::write(
        root.join(format!("{}.latest", meta.revision)),
        preview_id.as_bytes(),
    );
    Ok(final_dir)
}

pub(super) struct StagedExport {
    pub preview_id: String,
    pub session_dir: PathBuf,
    pub resource_dir: PathBuf,
    pub meta: StagedPreviewMeta,
}

/// Stage an immutable preview export and build its sorted file index once.
pub(super) fn create_staged_preview(
    revision: String,
    target: String,
    audit: crate::audit::FindingPage,
    included_items: Option<Vec<usize>>,
    expansion: Option<crate::pack::ExpansionSummary>,
    build: impl FnOnce(&Path) -> Result<PathBuf>,
) -> Result<StagedExport> {
    use std::io::{BufWriter, Write};
    let root = preview_cache_dir();
    fs::create_dir_all(&root)?;
    let preview_id = format!("prv-{}", uuid::Uuid::new_v4().simple());
    let temp = tempfile::tempdir_in(&root)?;
    let stage_out = temp.path().join("out");
    fs::create_dir(&stage_out)?;
    let resource_path = build(&stage_out)?;
    let resource_rel = resource_path
        .strip_prefix(&stage_out)?
        .to_str()
        .context("Invalid staged resource path")?
        .replace('\\', "/");

    // Walk and sort once, writing a compact indexed file table:
    // index.dat: lines of "<size>\t<rel_path>\n"
    // index.off: 8-byte little-endian offset per line
    let mut entries = std::collections::BTreeMap::<String, u64>::new();
    let mut total_bytes = 0u64;
    for entry in walkdir::WalkDir::new(&resource_path) {
        let entry = entry?;
        ensure!(!entry.path_is_symlink(), "Unexpected linked export file");
        if !entry.file_type().is_file() {
            continue;
        }
        let size = entry.metadata()?.len();
        total_bytes = total_bytes
            .checked_add(size)
            .context("Export size overflow")?;
        let relative = entry
            .path()
            .strip_prefix(&resource_path)?
            .to_str()
            .context("Invalid export filename")?
            .replace('\\', "/");
        ensure!(
            entries.insert(relative, size).is_none(),
            "Duplicate export path"
        );
    }
    let file_count = entries.len() as u64;
    {
        let mut dat = BufWriter::new(fs::File::create(temp.path().join("index.dat"))?);
        let mut off = BufWriter::new(fs::File::create(temp.path().join("index.off"))?);
        let mut pos = 0u64;
        for (rel, size) in &entries {
            off.write_all(&pos.to_le_bytes())?;
            let line = format!("{size}\t{rel}\n");
            dat.write_all(line.as_bytes())?;
            pos += line.len() as u64;
        }
        off.write_all(&pos.to_le_bytes())?;
        dat.flush()?;
        off.flush()?;
    }
    fs::create_dir_all(temp.path().join("hashes"))?;
    let meta = StagedPreviewMeta {
        revision,
        target,
        resource_rel: resource_rel.clone(),
        file_count,
        total_bytes,
        warnings: audit.findings,
        warning_count: audit.warnings,
        next_warning_offset: audit.next_offset,
        included_items,
        expansion,
    };
    let final_dir = publish_preview(&root, temp, &preview_id, &meta)?;
    let resource_dir = final_dir.join("out").join(&resource_rel);
    Ok(StagedExport {
        preview_id,
        session_dir: final_dir,
        resource_dir,
        meta,
    })
}

pub(super) fn open_staged_preview(preview_id: &str) -> Result<Option<StagedExport>> {
    if !crate::audit::valid_report_id(preview_id) {
        return Ok(None);
    }
    let session_dir = preview_cache_dir().join(preview_id);
    let meta_path = session_dir.join("meta.json");
    let Ok(bytes) = fs::read(&meta_path) else {
        return Ok(None);
    };
    let meta: StagedPreviewMeta = match serde_json::from_slice(&bytes) {
        Ok(m) => m,
        Err(_) => return Ok(None),
    };
    let resource_dir = session_dir.join("out").join(&meta.resource_rel);
    if !resource_dir.is_dir() {
        return Ok(None);
    }
    Ok(Some(StagedExport {
        preview_id: preview_id.to_string(),
        session_dir,
        resource_dir,
        meta,
    }))
}

pub(super) fn open_latest_preview(revision: &str) -> Result<Option<StagedExport>> {
    let latest_path = preview_cache_dir().join(format!("{revision}.latest"));
    let Ok(id) = fs::read_to_string(&latest_path) else {
        return Ok(None);
    };
    let Some(staged) = open_staged_preview(id.trim())? else {
        return Ok(None);
    };
    if staged.meta.revision != revision {
        return Ok(None);
    }
    Ok(Some(staged))
}

fn cached_file_sha256(
    session_dir: &Path,
    resource_dir: &Path,
    rel_path: &str,
    expected_size: u64,
) -> Result<String> {
    let key = format!("{:x}", Sha256::digest(rel_path.as_bytes()));
    let cache_path = session_dir.join("hashes").join(format!("{key}.sha256"));
    if let Ok(cached) = fs::read_to_string(&cache_path) {
        let trimmed = cached.trim();
        if trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Ok(trimmed.to_string());
        }
    }
    let mut source = open_staged(resource_dir, rel_path)?;
    let size = source.metadata()?.len();
    ensure!(size == expected_size, "File changed during preview");
    let mut hash = Sha256::new();
    ensure!(
        io::copy(&mut source, &mut hash)? == size,
        "File changed during preview"
    );
    let digest = format!("{:x}", hash.finalize());
    let _ = fs::write(&cache_path, digest.as_bytes());
    Ok(digest)
}

pub(super) fn list_staged_files(staged: &StagedExport, offset: u64, limit: u64) -> Result<Value> {
    ensure!((1..=500).contains(&limit), "Choose a limit from 1 to 500.");
    let count = staged.meta.file_count;
    let take = count.saturating_sub(offset).min(limit) as usize;
    let mut files = Vec::with_capacity(take);
    if take > 0 {
        let mut off_file = fs::File::open(staged.session_dir.join("index.off"))?;
        off_file.seek(SeekFrom::Start(
            offset
                .checked_mul(8)
                .context("Corrupt preview index offset")?,
        ))?;
        let mut off_bytes = vec![0u8; (take + 1) * 8];
        off_file.read_exact(&mut off_bytes)?;
        let start_pos = u64::from_le_bytes(off_bytes[0..8].try_into()?);
        let end_pos = u64::from_le_bytes(off_bytes[take * 8..(take + 1) * 8].try_into()?);
        let mut dat_file = fs::File::open(staged.session_dir.join("index.dat"))?;
        ensure!(
            start_pos < end_pos && end_pos <= dat_file.metadata()?.len(),
            "Corrupt preview index range"
        );
        dat_file.seek(SeekFrom::Start(start_pos))?;
        let mut slice = vec![0u8; usize::try_from(end_pos - start_pos)?];
        dat_file.read_exact(&mut slice)?;
        let text = std::str::from_utf8(&slice).context("Corrupt preview index")?;
        ensure!(
            text.ends_with('\n') && text.lines().count() == take,
            "Corrupt preview index page"
        );
        let mut position = start_pos;
        for (line, boundary) in text
            .split_inclusive('\n')
            .zip(off_bytes[8..].as_chunks::<8>().0)
        {
            position += line.len() as u64;
            ensure!(
                position == u64::from_le_bytes(*boundary),
                "Corrupt preview index record boundary"
            );
            let line = line.trim_end_matches('\n');
            let (size_str, rel) = line
                .split_once('\t')
                .context("Corrupt preview index line")?;
            let size: u64 = size_str.parse()?;
            let sha256 = cached_file_sha256(&staged.session_dir, &staged.resource_dir, rel, size)?;
            files.push(json!({"path": rel, "bytes": size, "sha256": sha256}));
        }
    }
    let end = offset.saturating_add(files.len() as u64);
    Ok(json!({
        "preview_id": staged.preview_id,
        "files": files,
        "file_count": count,
        "total_bytes": staged.meta.total_bytes,
        "next_offset": (end < count).then_some(end),
    }))
}

pub(super) fn preview_staged_file(
    staged: &StagedExport,
    file: &str,
    offset: u64,
    limit: u64,
) -> Result<Value> {
    ensure!((1..=65536).contains(&limit), "Expected 1 to 65536 bytes");
    let mut source = open_staged(&staged.resource_dir, file)?;
    let size = source.metadata()?.len();
    ensure!(offset <= size, "Offset exceeds file size");
    let sha256 = cached_file_sha256(&staged.session_dir, &staged.resource_dir, file, size)?;
    source.seek(SeekFrom::Start(offset))?;
    let count = limit.min(size - offset);
    let mut page = vec![0; count as usize];
    source.read_exact(&mut page)?;
    let (encoding, content) = encode_page(file, &page);
    let end = offset + count;
    Ok(json!({
        "preview_id": staged.preview_id,
        "path": file,
        "bytes": size,
        "offset": offset,
        "page_bytes": count,
        "next_offset": (end < size).then_some(end),
        "sha256": sha256,
        "encoding": encoding,
        "content": content,
    }))
}

fn encode_page(file: &str, page: &[u8]) -> (&'static str, String) {
    let textual = Path::new(file)
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| {
            matches!(
                s.to_ascii_lowercase().as_str(),
                "lua"
                    | "meta"
                    | "xml"
                    | "json"
                    | "toml"
                    | "txt"
                    | "cfg"
                    | "yml"
                    | "yaml"
                    | "js"
                    | "md"
                    | "csv"
            )
        });
    // A page can split a UTF-8 code point. Keep offsets exact and lossless.
    match std::str::from_utf8(page) {
        Ok(text) if textual && !text.contains('\0') => ("utf-8", text.to_owned()),
        _ => ("base64", STANDARD.encode(page)),
    }
}

// Match directory entries exactly, even on case-insensitive Windows volumes.
// Never join a client-supplied name onto a filesystem path.
fn open_staged(root: &Path, file: &str) -> Result<fs::File> {
    let mut path = root.to_owned();
    let mut parts = file.split('/');
    loop {
        let metadata = path.symlink_metadata()?;
        ensure!(!metadata.is_symlink(), "Unexpected linked export path");
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            ensure!(
                metadata.file_attributes() & 0x400 == 0,
                "Unexpected export reparse point"
            );
        }
        let Some(part) = parts.next() else {
            ensure!(metadata.is_file(), "Expected a regular export file");
            return Ok(fs::File::open(path)?);
        };
        ensure!(
            metadata.is_dir() && !matches!(part, "" | "." | "..") && !part.contains(['\\', ':']),
            "Expected a relative export path"
        );
        let mut matched = None;
        for entry in fs::read_dir(&path)? {
            let entry = entry?;
            if entry.file_name() == part {
                matched = Some(entry.path());
                break;
            }
        }
        path = matched.context("Generated file does not exist")?;
    }
}

pub(super) fn preview(root: &Path, file: &str, offset: u64, limit: u64) -> Result<Value> {
    ensure!((1..=65536).contains(&limit), "Expected 1 to 65536 bytes");
    let mut source = open_staged(root, file)?;
    let size = source.metadata()?.len();
    ensure!(offset <= size, "Offset exceeds file size");
    let mut hash = Sha256::new();
    ensure!(
        io::copy(&mut source, &mut hash)? == size,
        "Export changed during preview"
    );
    source.seek(SeekFrom::Start(offset))?;
    let count = limit.min(size - offset);
    let mut page = vec![0; count as usize];
    source.read_exact(&mut page)?;
    let (encoding, content) = encode_page(file, &page);
    let end = offset + count;
    Ok(
        json!({"path":file,"bytes":size,"offset":offset,"page_bytes":count,"next_offset":(end<size).then_some(end),"sha256":format!("{:x}",hash.finalize()),"encoding":encoding,"content":content}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publishing_a_preview_enforces_session_and_byte_limits_immediately() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let publish = |id: &str, total_bytes| {
            let meta = StagedPreviewMeta {
                revision: "test".into(),
                target: "fivem".into(),
                resource_rel: String::new(),
                file_count: 1,
                total_bytes,
                warnings: vec![],
                warning_count: 0,
                next_warning_offset: None,
                included_items: None,
                expansion: None,
            };
            publish_preview(root, tempfile::tempdir_in(root)?, id, &meta)
        };
        let count = || -> Result<usize> {
            Ok(fs::read_dir(root)?
                .collect::<io::Result<Vec<_>>>()?
                .iter()
                .filter(|entry| entry.path().is_dir())
                .count())
        };
        for n in 0..PREVIEW_CACHE_MAX_SESSIONS {
            publish(&format!("prv-{n}"), 1)?;
        }
        assert_eq!(count()?, PREVIEW_CACHE_MAX_SESSIONS);
        assert!(publish("prv-extra", 1)?.is_dir());
        assert_eq!(count()?, PREVIEW_CACHE_MAX_SESSIONS);

        let full = publish("prv-full", PREVIEW_CACHE_MAX_BYTES)?;
        assert!(full.is_dir());
        assert_eq!(count()?, 1);
        assert!(publish("prv-too-big", PREVIEW_CACHE_MAX_BYTES + 1).is_err());
        assert!(full.is_dir());
        assert_eq!(count()?, 1);
        assert_eq!(fs::read_to_string(root.join("test.latest"))?, "prv-full");
        Ok(())
    }

    #[test]
    fn staged_pages_reject_invalid_index_ranges() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        fs::write(root.join("a.txt"), b"a")?;
        fs::write(root.join("b.txt"), b"b")?;
        fs::write(root.join("index.dat"), b"1\ta.txt\n1\tb.txt\n")?;
        let staged = StagedExport {
            preview_id: "test".into(),
            session_dir: root.into(),
            resource_dir: root.into(),
            meta: StagedPreviewMeta {
                revision: String::new(),
                target: String::new(),
                resource_rel: String::new(),
                file_count: 2,
                total_bytes: 2,
                warnings: vec![],
                warning_count: 0,
                next_warning_offset: None,
                included_items: None,
                expansion: None,
            },
        };
        let set_offsets = |offsets: [u64; 3]| {
            fs::write(
                root.join("index.off"),
                offsets
                    .into_iter()
                    .flat_map(u64::to_le_bytes)
                    .collect::<Vec<_>>(),
            )
        };
        set_offsets([0, 8, 16])?;
        let first = list_staged_files(&staged, 0, 1)?;
        assert_eq!(first["next_offset"], 1);
        let last = list_staged_files(&staged, 1, 1)?;
        assert_eq!(last["files"][0]["path"], "b.txt");
        assert!(last["next_offset"].is_null());

        // Empty ranges used to return the same cursor indefinitely.
        for end in [8, 7, 15, 17, u64::MAX] {
            set_offsets([0, 8, end])?;
            assert!(list_staged_files(&staged, 1, 1).is_err());
        }
        set_offsets([0, 7, 16])?;
        assert!(list_staged_files(&staged, 0, 2).is_err());
        set_offsets([0, 16, 16])?;
        assert!(list_staged_files(&staged, 0, 1).is_err());
        Ok(())
    }

    #[test]
    fn pages_preserve_bytes_and_full_digest() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        fs::create_dir(root.join("data"))?;
        let text = "a\u{e9}b";
        fs::write(root.join("data/item.meta"), text)?;
        let read = |offset, limit| preview(root, "data/item.meta", offset, limit);
        let full = read(0, 65536)?;
        assert_eq!(full["encoding"], "utf-8");
        assert_eq!(full["content"], text);
        assert_eq!(
            full["sha256"],
            format!("{:x}", Sha256::digest(text.as_bytes()))
        );
        for offset in [0, 2] {
            let part = read(offset, 2)?;
            assert_eq!(part["encoding"], "base64");
            assert_eq!(part["sha256"], full["sha256"]);
            assert_eq!(
                STANDARD.decode(part["content"].as_str().unwrap())?,
                text.as_bytes()[offset as usize..offset as usize + 2]
            );
            assert_eq!(part["next_offset"], json!((offset == 0).then_some(2)));
        }
        assert_eq!(read(4, 1)?["page_bytes"], 0);
        for (offset, limit) in [(5, 1), (0, 0), (0, 65537), (u64::MAX, 1)] {
            assert!(read(offset, limit).is_err());
        }
        fs::write(root.join("model.ydd"), b"RSC7")?;
        assert_eq!(preview(root, "model.ydd", 0, 4)?["encoding"], "base64");
        Ok(())
    }

    #[test]
    fn only_exact_export_names_are_readable() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("out");
        fs::create_dir(&root)?;
        fs::write(root.join("data.txt"), b"export")?;
        fs::write(temp.path().join("secret.txt"), b"outside")?;
        for bad in [
            "",
            "../secret.txt",
            "/data.txt",
            "./data.txt",
            "data.txt/",
            "DATA.txt",
            "data.txt:stream",
            "C:/data.txt",
            r"..\secret.txt",
            "data.txt//x",
        ] {
            assert!(preview(&root, bad, 0, 1).is_err(), "{bad}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(temp.path(), root.join("linked"))?;
            assert!(preview(&root, "linked/secret.txt", 0, 1).is_err());
        }
        Ok(())
    }
}
