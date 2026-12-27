use super::{Project, open_captured, stamp, store};
use anyhow::{Context, Result, ensure};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn list(dir: &Path) -> Result<Vec<(u64, PathBuf)>> {
    let mut files = Vec::new();
    if store::unlinked(dir)?.is_some() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(id) = name
                .to_str()
                .and_then(|s| s.strip_prefix("vcloth-save-"))
                .and_then(|s| s.strip_suffix(".bak"))
                .filter(|s| s.len() == 20 && s.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|s| s.parse::<u64>().ok())
            else {
                continue;
            };
            if entry.file_type()?.is_file() && store::unlinked(&entry.path())?.is_some() {
                files.push((id, entry.path()));
            }
        }
    }
    files.sort_unstable_by_key(|entry| std::cmp::Reverse(entry.0));
    Ok(files)
}

pub(super) fn has_archive(dir: &Path) -> Result<bool> {
    Ok(!list(dir)?.is_empty())
}

// Crash recovery has the original manifest path. Do not infer another
// project from a shared folder or decode potentially large drafts on startup.
pub(crate) fn has_orphaned_save(path: &Path) -> bool {
    if !matches!(store::unlinked(path), Ok(None)) {
        return false;
    }
    [super::draft_path(path), sibling(path, ".bak")]
        .iter()
        .any(|file| matches!(store::unlinked(file), Ok(Some(meta)) if meta.is_file()))
        || has_archive(&sibling(path, ".history")).unwrap_or(false)
}

fn location(path: &Path, depth: usize) -> Result<PathBuf> {
    Ok(match depth {
        0 => super::draft_path(path),
        1 => sibling(path, ".bak"),
        2..=5 => list(&sibling(path, ".history"))?
            .get(depth - 2)
            .with_context(|| format!("This project has fewer than {depth} backups"))?
            .1
            .clone(),
        _ => anyhow::bail!("Invalid backup number"),
    })
}

#[derive(serde::Serialize)]
pub(crate) struct Entry {
    depth: usize,
    bytes: u64,
    modified_unix_ms: Option<u128>,
    sha256: String,
}

impl Entry {
    pub(crate) fn label(&self) -> String {
        match self.depth {
            0 => "Autosaved draft".into(),
            1 => "Previous save".into(),
            n => format!("{n} saves ago"),
        }
    }
    pub(crate) fn details(&self) -> String {
        let age = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .and_then(|now| now.as_millis().checked_sub(self.modified_unix_ms?))
            .map(|ms| match ms / 1000 {
                0..=59 => "Under a minute ago".into(),
                secs @ 60..=3599 => format!("{} min ago", secs / 60),
                secs @ 3600..=86399 => format!("{} h {} min ago", secs / 3600, secs / 60 % 60),
                secs => format!("{} d {} h ago", secs / 86400, secs / 3600 % 24),
            })
            .unwrap_or_else(|| "Unknown age".into());
        format!("{age} · {} KiB", self.bytes.div_ceil(1024))
    }
    pub(crate) fn read_version(&self, path: &Path) -> Result<Project> {
        restore_checked(path, self.depth, Some(&self.sha256))
    }
}

pub(crate) fn inventory(path: &Path) -> Result<Vec<Entry>> {
    let mut files = vec![super::draft_path(path), sibling(path, ".bak")];
    files.extend(
        list(&sibling(path, ".history"))?
            .into_iter()
            .take(4)
            .map(|(_, file)| file),
    );
    let mut entries = Vec::new();
    for (depth, file) in files.into_iter().enumerate() {
        let Some(meta) = store::unlinked(&file)? else {
            continue;
        };
        ensure!(meta.is_file(), "Expected a backup file");
        let modified_unix_ms = meta
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|elapsed| elapsed.as_millis());
        let sha256 = store::digest(&file)?
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        entries.push(Entry {
            depth,
            bytes: meta.len(),
            modified_unix_ms,
            sha256,
        });
    }
    Ok(entries)
}

pub(crate) fn restore(path: &Path, depth: usize) -> Result<Project> {
    restore_checked(path, depth, None)
}

pub(crate) fn newest_usable(path: &Path) -> Result<Option<(usize, Project)>> {
    for depth in 1..=5 {
        crate::progress::checkpoint()?;
        if let Ok(snapshot) = restore(path, depth) {
            return Ok(Some((depth, snapshot)));
        }
    }
    crate::progress::checkpoint()?;
    Ok(None)
}

pub(crate) fn restore_checked(
    path: &Path,
    depth: usize,
    expected: Option<&str>,
) -> Result<Project> {
    use sha2::{Digest, Sha256};
    let file = location(path, depth)?;
    ensure!(
        store::unlinked(&file)?.is_some_and(|m| m.is_file()),
        "No saved version at this depth"
    );
    let captured = stamp(&file)?;
    if let Some(expected) = expected {
        let bytes = captured
            .as_ref()
            .context("Backup disappeared. List backups again.")?;
        ensure!(
            format!("{:x}", Sha256::digest(bytes.as_slice())) == expected,
            "Backup changed. List backups again."
        );
    }
    open_captured(&std::path::absolute(path)?, &captured)
}

fn unchanged(path: &Path, tmp: &NamedTempFile) -> Result<bool> {
    use io::Read;
    let mut current = fs::File::open(path)?;
    let mut next = tmp.reopen()?;
    let mut remaining = current.metadata()?.len();
    if remaining != next.metadata()?.len() {
        return Ok(false);
    }
    let mut a = vec![0; 65536];
    let mut b = vec![0; a.len()];
    while remaining > 0 {
        let n = remaining.min(a.len() as u64) as usize;
        current.read_exact(&mut a[..n])?;
        next.read_exact(&mut b[..n])?;
        if a[..n] != b[..n] {
            return Ok(false);
        }
        remaining -= n as u64;
    }
    Ok(true)
}

// A sync client may replace an expired archive or edit it in place during
// a save. Capture only eviction candidates, using NTFS change numbers to
// avoid rereading large manifests when the volume supports them.
#[derive(PartialEq)]
enum ArchiveRevision {
    #[cfg(windows)]
    Ntfs((u32, u64, i64)),
    Other(same_file::Handle, [u8; 32]),
}

fn archive_revision(path: &Path, file: &fs::File) -> Result<ArchiveRevision> {
    use sha2::{Digest, Sha256};
    let metadata = file.metadata()?;
    store::check_link(path, &metadata)?;
    ensure!(metadata.is_file(), "Expected an archive file");
    #[cfg(windows)]
    if let Some((version, _)) = crate::audit::file_version(file) {
        return Ok(ArchiveRevision::Ntfs(version));
    }
    let mut hash = Sha256::new();
    crate::progress::copy(file, &mut hash)?;
    Ok(ArchiveRevision::Other(
        same_file::Handle::from_file(file.try_clone()?)?,
        hash.finalize().into(),
    ))
}

fn prune_archive(path: &Path, expected: ArchiveRevision) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
        use windows::Win32::{
            Foundation::HANDLE,
            Storage::FileSystem::{
                DELETE, FILE_DISPOSITION_INFO, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ,
                FILE_SHARE_READ, FileDispositionInfo, SetFileInformationByHandle,
            },
        };
        // Exclude writers and delete the verified file by handle so a
        // last-moment pathname replacement cannot be removed instead.
        let file = fs::File::options()
            .read(true)
            .access_mode(FILE_GENERIC_READ.0 | DELETE.0)
            .share_mode(FILE_SHARE_READ.0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(path)?;
        if archive_revision(path, &file)? == expected {
            let info = FILE_DISPOSITION_INFO { DeleteFile: true };
            // The file owns this handle and info lives through the call.
            unsafe {
                SetFileInformationByHandle(
                    HANDLE(file.as_raw_handle()),
                    FileDispositionInfo,
                    std::ptr::from_ref(&info).cast(),
                    size_of::<FILE_DISPOSITION_INFO>() as u32,
                )?;
            }
        }
    }
    #[cfg(not(windows))]
    if store::unlinked(path)?.is_some()
        && archive_revision(path, &fs::File::open(path)?)? == expected
    {
        fs::remove_file(path)?;
    }
    Ok(())
}

pub(super) fn publish(
    path: &Path,
    tmp: NamedTempFile,
    verify_current: impl FnOnce() -> Result<()>,
) -> Result<()> {
    if unchanged(path, &tmp)? {
        return verify_current();
    }
    let backup = sibling(path, ".bak");
    let dir = sibling(path, ".history");
    let mut prior = NamedTempFile::new_in(path.parent().context("Missing project directory")?)?;
    io::copy(&mut fs::File::open(path)?, &mut prior)?;
    prior.as_file().sync_all()?;
    // Stage the outgoing .bak before touching either visible file.
    let pending = if store::unlinked(&backup)?.is_some() {
        let files = list(&dir)?;
        let id = files
            .first()
            .map_or(0, |v| v.0)
            .checked_add(1)
            .context("Backup counter exhausted")?;
        if store::unlinked(&dir)?.is_none() {
            fs::create_dir(&dir)?;
        }
        let expired = files
            .into_iter()
            .skip(3)
            .filter_map(|(_, file)| {
                // Retention is best effort. Never block a save on a locked archive.
                let revision = archive_revision(&file, &fs::File::open(&file).ok()?).ok()?;
                Some((file, revision))
            })
            .collect::<Vec<_>>();
        let mut archive = NamedTempFile::new_in(&dir)?;
        io::copy(&mut fs::File::open(&backup)?, &mut archive)?;
        archive.as_file().sync_all()?;
        Some((
            archive,
            dir.join(format!("vcloth-save-{id:020}.bak")),
            expired,
        ))
    } else {
        None
    };
    // Sync clients ignore our lock. Recheck after all slow copies and flushes,
    // while both staged backups can still be dropped without rotating history.
    verify_current()?;
    let committed = if let Some((archive, dest, files)) = pending {
        // Another writer may also have replaced an existing backup while
        // we staged it. Never rotate bytes we did not capture.
        if !store::unlinked(&backup)?.is_some_and(|meta| meta.is_file())
            || !unchanged(&backup, &archive)?
        {
            return Err(
                io::Error::other("Previous backup changed during save. Retry saving.").into(),
            );
        }
        // A sync client can claim this history slot during the slow copy.
        // Secure the outgoing version before replacing its only other copy.
        let archived = archive
            .persist_noclobber(&dest)
            .context("Could not archive the previous backup. Retry saving.")?;
        let installed = match prior.persist(&backup) {
            Ok(file) => file,
            Err(error) => {
                if still_ours(&archived, &dest) {
                    let _ = fs::remove_file(&dest);
                }
                return Err(error.error.into());
            }
        };
        Some((installed, archived, dest, files))
    } else {
        // No outgoing backup was staged. A file arriving during the flush
        // may be another writer's only recovery copy.
        prior
            .persist_noclobber(&backup)
            .context("Could not create the previous save without replacing another backup")?;
        None
    };
    if let Err(error) = tmp.persist(path) {
        if let Some((installed, archived, dest, _)) = committed {
            ensure!(
                still_ours(&archived, &dest) && still_ours(&installed, &backup),
                "History changed during save. Check the previous backup."
            );
            drop((installed, archived));
            fs::rename(dest, &backup).context("Failed to roll back previous backup")?;
        }
        return Err(error.error.into());
    }
    if let Some((_, _, _, expired)) = committed {
        for (file, revision) in expired {
            if let Err(err) = prune_archive(&file, revision) {
                eprintln!("Backup cleanup: {err}");
            }
        }
    }
    Ok(())
}

fn still_ours(file: &fs::File, path: &Path) -> bool {
    matches!(
        (file.try_clone().and_then(same_file::Handle::from_file), same_file::Handle::from_path(path)),
        (Ok(expected), Ok(current)) if expected == current
    )
}

#[test]
fn history_cleanup_preserves_replaced_and_edited_archives() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("wardrobe.vcloth");
    let dir = sibling(&path, ".history");
    let mut project = Project::default();
    super::create_new(&path, &project)?;
    fs::write(sibling(&path, ".bak"), b"prior version")?;
    fs::create_dir(&dir)?;
    let slot = |n| dir.join(format!("vcloth-save-{n:020}.bak"));
    for n in 1..=6 {
        fs::write(slot(n), b"old")?;
    }
    let modified = fs::metadata(slot(2))?.modified()?;
    project.addon = !project.addon;
    let tmp = super::manifest_temp(&path, &project)?;
    publish(&path, tmp, || {
        fs::rename(slot(1), dir.join("moved.bak"))?;
        fs::write(slot(1), b"new")?;
        fs::write(slot(2), b"new")?;
        fs::File::options()
            .write(true)
            .open(slot(2))?
            .set_modified(modified)?;
        Ok(())
    })?;
    assert_eq!(fs::read(slot(1))?, b"new");
    assert_eq!(fs::read(slot(2))?, b"new");
    assert!(!slot(3).exists());
    assert_eq!(fs::read(slot(7))?, b"prior version");
    Ok(())
}

#[test]
fn failed_manifest_publication_rolls_back_the_archive() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("wardrobe.vcloth");
    let backup = sibling(&path, ".bak");
    let mut project = Project::default();
    super::create_new(&path, &project)?;
    let original = fs::read(&path)?;
    fs::write(&backup, b"prior version")?;
    project.addon = !project.addon;
    let tmp = super::manifest_temp(&path, &project)?;
    let staged = tmp.path().to_owned();
    let result = publish(&path, tmp, || {
        fs::remove_file(&staged)?;
        Ok(())
    });
    assert!(result.is_err());
    assert_eq!(fs::read(&path)?, original);
    assert_eq!(fs::read(&backup)?, b"prior version");
    assert!(list(&sibling(&path, ".history"))?.is_empty());
    Ok(())
}

#[test]
fn archive_collision_preserves_manifest_and_both_backups() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("wardrobe.vcloth");
    let backup = sibling(&path, ".bak");
    let incoming = sibling(&path, ".history").join("vcloth-save-00000000000000000001.bak");
    let mut project = Project::default();
    super::create_new(&path, &project)?;
    let original = fs::read(&path)?;
    fs::write(&backup, b"only prior version")?;
    project.addon = !project.addon;
    let tmp = super::manifest_temp(&path, &project)?;
    let error = publish(&path, tmp, || {
        fs::write(&incoming, b"another writer")?;
        Ok(())
    })
    .unwrap_err();
    assert!(error.to_string().contains("Could not archive"));
    assert_eq!(fs::read(&path)?, original);
    assert_eq!(fs::read(&backup)?, b"only prior version");
    assert_eq!(fs::read(&incoming)?, b"another writer");
    Ok(())
}

#[test]
fn replaced_backup_during_save_is_never_overwritten() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("wardrobe.vcloth");
    let backup = sibling(&path, ".bak");
    let mut project = Project::default();
    super::create_new(&path, &project)?;
    let original = fs::read(&path)?;
    fs::write(&backup, b"first backup")?;
    project.addon = !project.addon;
    let tmp = super::manifest_temp(&path, &project)?;
    let error = publish(&path, tmp, || {
        // Same length to rule out size-only checks.
        fs::write(&backup, b"other backup")?;
        Ok(())
    })
    .unwrap_err();
    assert!(error.to_string().contains("Previous backup changed"));
    assert_eq!(fs::read(&path)?, original);
    assert_eq!(fs::read(&backup)?, b"other backup");
    assert!(list(&sibling(&path, ".history"))?.is_empty());
    Ok(())
}

#[test]
fn backup_arriving_during_restore_is_never_overwritten() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("wardrobe.vcloth");
    let backup = sibling(&path, ".bak");
    let draft = super::draft_path(&path);
    let mut project = Project::default();
    super::create_new(&path, &project)?;
    let original = fs::read(&path)?;
    project.addon = !project.addon;
    super::draft(&path, &project)?;
    let draft_bytes = fs::read(&draft)?;
    let tmp = super::manifest_temp(&path, &restore(&path, 0)?)?;
    let result = publish(&path, tmp, || {
        fs::write(&backup, b"recovered by another writer")?;
        Ok(())
    });
    assert!(result.is_err());
    assert_eq!(fs::read(&path)?, original);
    assert_eq!(fs::read(&backup)?, b"recovered by another writer");
    assert_eq!(fs::read(&draft)?, draft_bytes);
    Ok(())
}

#[test]
fn external_edit_during_backup_preparation_preserves_history() -> Result<()> {
    for unchanged in [false, true] {
        let root = tempfile::tempdir()?;
        let path = root.path().join("wardrobe.vcloth");
        let backup = sibling(&path, ".bak");
        let history = sibling(&path, ".history");
        let mut local = Project::default();
        let expected = super::create_new(&path, &local)?;
        fs::write(&backup, b"previous backup")?;
        if !unchanged {
            local.addon = !local.addon;
        }
        let tmp = super::manifest_temp(&path, &local)?;
        let error = publish(&path, tmp, || {
            assert_eq!(history.exists(), !unchanged);
            fs::write(&path, b"external replacement")?;
            super::check_stamp(&path, &local, &expected, &Default::default())
        })
        .unwrap_err();
        assert!(error.to_string().contains("Local edits preserved"));
        assert_eq!(fs::read(&path)?, b"external replacement");
        assert_eq!(fs::read(&backup)?, b"previous backup");
        assert!(list(&history)?.is_empty());
        let conflict = fs::read_dir(root.path())?
            .flatten()
            .map(|entry| entry.path())
            .find(|file| file.extension().is_some_and(|ext| ext == "vcloth") && file != &path)
            .context("Missing local conflict copy")?;
        assert_eq!(super::open(&conflict)?.addon, local.addon);
    }
    Ok(())
}

#[test]
fn five_distinct_saves() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("test.vcloth");
    let dir = sibling(&path, ".history");
    fs::create_dir(&dir)?;
    fs::write(dir.join("personal.bak"), "untouched")?;
    let mut p = Project::default();
    for i in 0..9 {
        p.catalog_tags = vec![format!("version {i}")];
        super::save(&path, &p)?;
        super::save(&path, &p)?;
        super::draft(&path, &p)?;
    }
    for i in 1..=5 {
        assert_eq!(
            restore(&path, i)?.catalog_tags,
            [format!("version {}", 8 - i)]
        );
    }
    assert_eq!(list(&dir)?.len(), 4);
    let versions = inventory(&path)?;
    assert_eq!(versions.len(), 6);
    for (depth, entry) in versions.iter().enumerate() {
        assert_eq!(entry.depth, depth);
        let snapshot = restore_checked(&path, depth, Some(&entry.sha256))?;
        assert_eq!(snapshot.catalog_tags, [format!("version {}", 8 - depth)]);
    }
    p.catalog_tags.clear();
    super::save(&path, &p)?;
    assert!(restore_checked(&path, 2, Some(&versions[2].sha256)).is_err());
    assert_eq!(newest_usable(&path)?.unwrap().0, 1);
    fs::write(location(&path, 1)?, b"damaged")?;
    fs::write(location(&path, 2)?, b"{} invalid")?;
    let (depth, snapshot) = newest_usable(&path)?.unwrap();
    assert_eq!(depth, 3);
    assert_eq!(snapshot.catalog_tags, ["version 6"]);
    assert_eq!(restore(&path, 0)?.catalog_tags, ["version 8"]);
    assert_eq!(fs::read_to_string(dir.join("personal.bak"))?, "untouched");
    Ok(())
}
