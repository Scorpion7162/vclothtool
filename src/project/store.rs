use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

// Generated files can be below a linked project's root (for instance when
// TEMP is on the project drive). Track actual owners, not filename patterns.
pub(super) type Scratch = HashSet<PathBuf>;

pub(super) fn scratch_roots(dirs: &[tempfile::TempDir]) -> Scratch {
    dirs.iter().map(|dir| dir.path().to_owned()).collect()
}

// Keep generated files alive after their temporary owners are dropped.
// Do not enumerate or open ordinary project assets on an unavailable drive.
pub(crate) fn preserve_generated(
    project: &mut super::Project,
    root: &Path,
    dirs: &Scratch,
) -> Result<()> {
    if dirs.is_empty() {
        return Ok(());
    }
    let mut store = Store::new(root);
    let mut copied = HashMap::new();
    for name in project.asset_paths_mut() {
        let source = Path::new(name);
        if !source.ancestors().any(|p| dirs.contains(p)) {
            continue;
        }
        let dest = match copied.entry(source.to_owned()) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => {
                let path = store.store_checked(source, None)?;
                entry.insert(path.to_str().context("Invalid recovery path")?.to_owned())
            }
        };
        name.clone_from(dest);
    }
    Ok(())
}

// Only index files encountered during this save. A first import with unique
// names pays no extra hashing or directory walk.
#[derive(Default)]
struct Revisions {
    next: u64,
    pending: Option<PathBuf>,
    by_hash: HashMap<[u8; 32], Vec<PathBuf>>,
}

pub(super) struct Store {
    private_stage: bool,
    root: PathBuf,
    names: HashMap<OsString, Revisions>,
}

pub(crate) fn unlinked(path: &Path) -> Result<Option<fs::Metadata>> {
    let metadata = match path.symlink_metadata() {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    check_link(path, &metadata)?;
    Ok(Some(metadata))
}

pub(super) fn check_link(path: &Path, metadata: &fs::Metadata) -> Result<()> {
    ensure!(
        !metadata.is_symlink(),
        "Linked managed path {}",
        path.display()
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            metadata.file_attributes() & 0x400 == 0,
            "Managed reparse point {}",
            path.display()
        );
    }
    Ok(())
}

type FileVersion = (u32, u64, i64);
#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct AssetStamp {
    pub(crate) size: u64,
    pub(crate) modified: std::time::SystemTime,
    pub(crate) version: Option<FileVersion>,
}

// Read metadata and the change number from one handle, without following a final link.
pub(crate) fn asset_stamp(path: &Path) -> Result<AssetStamp> {
    #[cfg(windows)]
    let (metadata, version) = {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        let file = match fs::File::options()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(path)
        {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(e).context(super::MissingAsset);
            }
            Err(e) => return Err(e.into()),
        };
        let metadata = file.metadata()?;
        check_link(path, &metadata)?;
        (metadata, crate::audit::file_version(&file).map(|(version, _)| version))
    };
    #[cfg(not(windows))]
    let (metadata, version) = (unlinked(path)?.context(super::MissingAsset)?, None);
    ensure!(metadata.is_file(), "Expected an asset file");
    Ok(AssetStamp {
        size: metadata.len(),
        modified: metadata.modified()?,
        version,
    })
}

pub(super) fn digest(path: &Path) -> Result<[u8; 32]> {
    let mut hash = Sha256::new();
    crate::progress::copy(fs::File::open(path)?, &mut hash)?;
    Ok(hash.finalize().into())
}

fn validate(path: &Path) -> Result<()> {
    ensure!(
        unlinked(path.parent().context("Missing asset directory")?)?.is_some_and(|m| m.is_dir()),
        "Missing asset directory"
    );
    ensure!(
        unlinked(path)?.is_some_and(|m| m.is_file()),
        "Missing managed file"
    );
    Ok(())
}

fn managed_revision(root: &Path, src: &Path) -> Option<u64> {
    let folder = src.strip_prefix(root).ok()?.parent()?.to_str()?;
    let revision = folder.parse::<u64>().ok()?;
    (revision.to_string() == folder).then_some(revision)
}

// Embedded optimisation publishes directly under optimised-<id>. Pack and
// marked optimisation use a numbered subdirectory per resource.
fn optimised_asset(root: &Path, src: &Path) -> bool {
    src.strip_prefix(root)
        .ok()
        .and_then(|relative| relative.iter().next())
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("optimised-"))
        .is_some_and(|id| !id.is_empty())
}

impl Store {
    pub(super) fn new(root: &Path) -> Self {
        Self {
            root: root.to_owned(),
            private_stage: false,
            names: HashMap::new(),
        }
    }
    #[cfg(test)]
    pub(super) fn store(&mut self, src: &Path) -> Result<PathBuf> {
        self.store_checked(src, None)
    }
    fn store_checked(&mut self, src: &Path, checks: Option<&CopyChecks>) -> Result<PathBuf> {
        let name = src.file_name().context("Missing filename")?;
        let _ = unlinked(&self.root)?;
        if managed_revision(&self.root, src).is_some() {
            validate(src)?;
            return Ok(src.to_owned());
        }

        let metadata = src.metadata().context("Missing asset")?;
        ensure!(metadata.is_file(), "Missing asset");
        let mut key = name.to_owned();
        if cfg!(windows) {
            key.make_ascii_lowercase();
        }
        let history = self.names.entry(key).or_default();
        if let Some(last) = history.pending.take() {
            validate(&last)?;
            history
                .by_hash
                .entry(digest(&last)?)
                .or_default()
                .push(last);
        }
        // For repeated names, hash and publish the same bytes without opening
        // the source twice or hashing the destination again on the next item.
        // Bound the read even if another application is growing the source.
        const BUFFER_LIMIT: u64 = 1024 * 1024;
        let mut buffered = None;
        let mut source_hash = None;
        if !history.by_hash.is_empty() {
            let hash = if metadata.len() <= BUFFER_LIMIT {
                use std::io::Read;
                let mut bytes = Vec::with_capacity(metadata.len() as usize);
                fs::File::open(src)?
                    .take(BUFFER_LIMIT + 1)
                    .read_to_end(&mut bytes)?;
                if bytes.len() as u64 <= BUFFER_LIMIT {
                    let hash = Sha256::digest(&bytes).into();
                    buffered = Some((bytes, hash));
                    hash
                } else {
                    digest(src)?
                }
            } else {
                digest(src)?
            };
            source_hash = Some(hash);
            for candidate in history.by_hash.get(&hash).into_iter().flatten() {
                validate(candidate)?;
                let same = if let Some((bytes, _)) = &buffered {
                    super::identical_bytes(bytes, candidate)?
                } else {
                    super::identical(src, candidate)?
                };
                if same {
                    return Ok(candidate.clone());
                }
            }
        }

        loop {
            let dir = self.root.join(history.next.to_string());
            let mut directory = unlinked(&dir)?;
            if directory.is_none() {
                fs::create_dir_all(&dir)?;
                directory = unlinked(&dir)?;
            }
            ensure!(
                directory.is_some_and(|m| m.is_dir()),
                "Missing asset directory"
            );
            let dest = dir.join(name);
            let next = history
                .next
                .checked_add(1)
                .context("Asset revisions exhausted")?;
            // A private stage is discarded on failure. Reserve the filename
            // atomically and inspect the destination only on collision.
            let reserved = if self.private_stage {
                match fs::File::create_new(&dest) {
                    Ok(file) => Some(file),
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => None,
                    Err(e) => return Err(e.into()),
                }
            } else {
                None
            };
            if reserved.is_none()
                && let Some(metadata) = unlinked(&dest)?
            {
                ensure!(metadata.is_file(), "Expected a regular managed asset");
                let hash = match source_hash {
                    Some(h) => h,
                    None => {
                        let h = digest(src)?;
                        source_hash = Some(h);
                        h
                    }
                };
                let existing = digest(&dest)?;
                history
                    .by_hash
                    .entry(existing)
                    .or_default()
                    .push(dest.clone());
                history.next = next;
                let same = existing == hash
                    && if let Some((bytes, _)) = &buffered {
                        super::identical_bytes(bytes, &dest)?
                    } else {
                        super::identical(src, &dest)?
                    };
                if same {
                    return Ok(dest);
                }
                continue;
            }
            let copy = |file: &mut fs::File| -> Result<()> {
                use std::io::{Read, Write};
                if let Some(checks) = checks {
                    let mut digest = md5::Md5::new();
                    if let Some((bytes, _)) = &buffered {
                        file.write_all(bytes)?;
                        digest.update(bytes);
                    } else {
                        let mut input = fs::File::open(src)?;
                        let mut block = [0u8; 65536];
                        loop {
                            crate::progress::checkpoint()?;
                            let n = input.read(&mut block)?;
                            if n == 0 {
                                break;
                            }
                            file.write_all(&block[..n])?;
                            digest.update(&block[..n]);
                        }
                    }
                    checks
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(dest.clone(), format!("{:x}", digest.finalize()));
                } else if let Some((bytes, _)) = &buffered {
                    file.write_all(bytes)?;
                } else {
                    crate::progress::copy(fs::File::open(src)?, file)?;
                }
                Ok(())
            };
            if let Some(mut file) = reserved {
                // Only the enclosing directory rename publishes these files.
                copy(&mut file)?;
            } else {
                ensure!(
                    !self.private_stage,
                    "Staged asset disappeared during import"
                );
                let mut tmp = NamedTempFile::new_in(&dir)?;
                copy(tmp.as_file_mut())?;
                crate::progress::checkpoint()?;
                tmp.persist_noclobber(&dest)?;
            }
            history.next = next;
            if let Some((_, hash)) = buffered {
                history.by_hash.entry(hash).or_default().push(dest.clone());
            } else {
                history.pending = Some(dest.clone());
            }
            return Ok(dest);
        }
    }
}

/// Reorder only the work queue, never the project. After sorting garments,
/// one managed directory can recur in thousands of nonadjacent runs.
pub(super) fn group_checks(paths: &mut Vec<&mut String>) -> Result<()> {
    if paths.len() < 4096 {
        return Ok(());
    }
    let mut folders = HashMap::new();
    let mut runs = Vec::new();
    let mut counts = Vec::new();
    let mut start = 0;
    while start < paths.len() {
        crate::progress::checkpoint()?;
        let first = Path::new(paths[start]);
        let parent = first.parent().map(Path::as_os_str);
        let mut end = start + 1;
        while end < paths.len() && Path::new(paths[end]).parent().map(Path::as_os_str) == parent {
            if end.is_multiple_of(4096) {
                crate::progress::checkpoint()?;
            }
            end += 1;
        }
        let group = *folders.entry(parent).or_insert_with(|| {
            counts.push(0);
            counts.len() - 1
        });
        counts[group] += end - start;
        runs.push((group, end - start));
        start = end;
        // Bound scratch space on unrelated single-file directories.
        if counts.len() > 65536 || runs.len() > 524288 {
            return Ok(());
        }
    }
    if runs.len() == counts.len() {
        return Ok(());
    }
    let mut buckets: Vec<_> = counts.into_iter().map(Vec::with_capacity).collect();
    let mut source = paths.drain(..);
    for (group, len) in runs {
        buckets[group].extend(source.by_ref().take(len));
    }
    drop(source);
    for bucket in buckets {
        paths.extend(bucket);
    }
    Ok(())
}

/// Give all revisions
/// of one basename to the same worker so scheduling cannot change the layout.
pub(super) type CopyChecks = std::sync::Mutex<HashMap<PathBuf, String>>;
pub(super) fn stage(
    root: &Path,
    snapshot: &mut super::Project,
    rebind: bool,
    private_stage: bool,
) -> Result<super::ManagedPaths> {
    stage_checked(root, snapshot, rebind, private_stage, None, None, None)
}
pub(super) fn stage_checked(
    root: &Path,
    snapshot: &mut super::Project,
    rebind: bool,
    private_stage: bool,
    copy_checks: Option<&CopyChecks>,
    scratch: Option<&Scratch>,
    linked_parent: Option<&Path>,
) -> Result<super::ManagedPaths> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let base = root.parent().context("Missing project directory")?;
    let workers = std::thread::available_parallelism()
        .map_or(4, usize::from)
        .min(if snapshot.items.len() < 512 && !private_stage {
            1
        } else {
            8
        });
    let mut checks: Vec<Vec<&mut String>> = (0..workers).map(|_| Vec::new()).collect();
    let mut queues: Vec<Vec<&mut String>> = (0..workers).map(|_| Vec::new()).collect();
    let link_local = snapshot.link_assets && (!private_stage || linked_parent.is_some());
    let link_base = linked_parent.unwrap_or(base);
    for (idx, path) in snapshot.asset_paths_mut().enumerate() {
        if idx % 1024 == 0 {
            crate::progress::checkpoint()?;
        }
        // Existing revisions only need validation. Keep siblings together so
        // one directory listing serves the whole group, even across garments.
        if !private_stage && let Some(revision) = managed_revision(root, Path::new(path)) {
            checks[revision as usize % workers].push(path);
            continue;
        }
        // Only link regular local assets below the manifest directory. Never
        // depend on another project's internal revision store.
        // Converted images and blank slots must outlive the import tempdir,
        // even when that directory is beneath the project folder.
        let source = Path::new(path);
        let temporary = scratch
            .is_some_and(|dirs| !dirs.is_empty() && source.ancestors().any(|p| dirs.contains(p)));
        if link_local
            && !temporary
            && let Ok(relative) = source.strip_prefix(link_base)
            && !relative.ancestors().any(super::revision_folder)
        {
            super::resolve_managed(link_base, relative)
                .with_context(|| format!("Linked asset {path}"))?;
            *path = relative.to_str().context("Invalid linked path")?.to_owned();
            continue;
        }
        let name = source.file_name().context("Missing filename")?;
        let mut hash = DefaultHasher::new();
        for &b in name.as_encoded_bytes() {
            b.to_ascii_lowercase().hash(&mut hash);
        }
        let worker = hash.finish() as usize % workers;
        if !private_stage && !temporary && optimised_asset(root, source) {
            checks[worker].push(path);
        } else {
            queues[worker].push(path);
        }
    }
    let observer = crate::progress::current();
    let cancel = crate::progress::Cancellation::current();
    let total = queues.iter().chain(&checks).map(Vec::len).sum::<usize>();
    let done = std::sync::atomic::AtomicUsize::new(0);
    // A missing managed file must fail before an external source with the same
    // name can fill its slot. Never reorder external imports within a worker.
    let mut managed = super::ManagedPaths::new();
    for (validate_only, queues) in [(true, checks), (false, queues)] {
        std::thread::scope(|scope| -> Result<()> {
            let handles: Vec<_> = queues
                .into_iter()
                .filter(|paths| !paths.is_empty())
                .map(|mut paths| {
                    let observer = observer.clone();
                    let cancel = cancel.clone();
                    let done = &done;
                    scope.spawn(move || -> Result<Vec<(String, String)>> {
                        if let Some(handle) = cancel {
                            handle.attach();
                        }
                        if validate_only {
                            group_checks(&mut paths)?;
                        }
                        let mut store = Store::new(root);
                        store.private_stage = private_stage;
                        let mut changes = Vec::new();
                        // One source often supplies many variations or split drawables.
                        // Cache only within this save and cap memory on unique-file imports.
                        let mut recent = HashMap::<String, String>::new();
                        for group in paths.chunk_by_mut(|a, b| {
                            !validate_only
                                || Path::new(a).parent().map(Path::as_os_str)
                                    == Path::new(b).parent().map(Path::as_os_str)
                        }) {
                            let first = Path::new(group[0]);
                            let listing = if validate_only && group.len() >= 16 {
                                super::listed_assets(base, first.strip_prefix(base)?, group.len())?
                            } else {
                                None
                            };
                            for entry in group {
                                let path = &mut **entry;
                                crate::progress::checkpoint()?;
                                if let Some((folder, files)) = &listing
                                    && let Some(leaf) = Path::new(path).file_name()
                                    && files.contains(leaf)
                                {
                                    *path = folder
                                        .strip_prefix(base)?
                                        .join(leaf)
                                        .into_os_string()
                                        .into_string()
                                        .map_err(|_| anyhow::anyhow!("Invalid managed path"))?;
                                } else if let Some(relative) = recent.get(path.as_str()) {
                                    path.clone_from(relative);
                                } else {
                                    let src = Path::new(path);
                                    let owned = validate_only && optimised_asset(root, src);
                                    let managed = if owned {
                                        // Nested outputs need every ancestor checked.
                                        super::resolve_managed(base, src.strip_prefix(base)?)
                                            .with_context(|| format!("Optimised asset {path}"))?;
                                        src.to_owned()
                                    } else {
                                        store
                                            .store_checked(src, copy_checks)
                                            .with_context(|| format!("Asset {path}"))?
                                    };
                                    let relative = managed
                                        .strip_prefix(base)?
                                        .to_str()
                                        .context("Invalid managed path")?
                                        .to_owned();
                                    let changed = rebind && managed != src;
                                    if recent.len() >= 4096 {
                                        recent.clear();
                                    }
                                    recent.insert(path.clone(), relative.clone());
                                    let original = std::mem::replace(path, relative);
                                    if changed {
                                        changes.push((
                                            original,
                                            managed.into_os_string().into_string().map_err(
                                                |_| anyhow::anyhow!("Invalid managed path"),
                                            )?,
                                        ));
                                    }
                                }
                                if let Some(observer) = &observer {
                                    let n =
                                        done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                                    if n.is_multiple_of(256) || n == total {
                                        *observer.lock().unwrap_or_else(|e| e.into_inner()) =
                                            format!("Saving asset {n} of {total}");
                                    }
                                }
                            }
                        }
                        Ok(changes)
                    })
                })
                .collect();
            for worker in handles {
                managed.extend(
                    worker
                        .join()
                        .map_err(|_| anyhow::anyhow!("Storage worker stopped"))??,
                );
            }
            Ok(())
        })?;
    }
    Ok(managed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optimised_assets_survive_save_and_draft_without_another_copy() -> Result<()> {
        use crate::project::{Project, draft, draft_path, open, save, save_copy};

        for link_assets in [false, true] {
            let tmp = tempfile::tempdir()?;
            let path = tmp.path().join("pack.vcloth");
            let root = path.with_added_extension("assets");
            let folder = root.join("optimised-abc123");
            fs::create_dir_all(folder.join("1"))?;
            let model = folder.join("shirt.ydd");
            let texture = folder.join("1/shirt.ytd");
            fs::write(&model, b"embedded")?;
            fs::write(&texture, b"optimised")?;
            let mut project = Project {
                link_assets,
                ..Default::default()
            };
            save(&path, &project)?;
            project.items.push(crate::pack::Item {
                model: model.display().to_string(),
                textures: vec![texture.display().to_string()],
                ..Default::default()
            });
            draft(&path, &project)?;
            save(&path, &project)?;
            for file in [draft_path(&path), path.clone()] {
                let reopened = open(&file)?;
                let item = &reopened.items[0];
                assert_eq!(Path::new(&item.model), model);
                assert_eq!(Path::new(&item.textures[0]), texture);
            }
            assert_eq!(fs::read_dir(&root)?.count(), 1);
            let copy = tmp.path().join("copy.vcloth");
            save_copy(&copy, &path, open(&path)?)?;
            fs::rename(&folder, root.join("offline"))?;
            let copied = open(&copy)?;
            let item = &copied.items[0];
            assert_eq!(fs::read(&item.model)?, b"embedded");
            assert_eq!(fs::read(&item.textures[0])?, b"optimised");
            let before = fs::read(&path)?;
            assert!(save(&path, &project).is_err());
            assert_eq!(fs::read(&path)?, before);
        }
        Ok(())
    }

    #[test]
    fn small_garment_folder_checks_every_leaf_in_order() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let folder = tmp.path().join("collection/coat");
        fs::create_dir_all(&folder)?;
        let mut project = super::super::Project::default();
        project.items.push(crate::pack::Item {
            model: "collection/coat/model.ydd".into(),
            textures: (0..6).map(|i| format!("collection/coat/{i}.ytd")).collect(),
            ..Default::default()
        });
        for path in project.asset_paths_mut() {
            fs::write(tmp.path().join(path.as_str()), b"asset")?;
        }
        let mut opened = super::super::resolve_project(project.clone(), tmp.path())?;
        for (actual, relative) in opened.asset_paths_mut().zip(project.asset_paths_mut()) {
            assert_eq!(Path::new(actual.as_str()), tmp.path().join(relative.as_str()));
        }
        let last = folder.join("5.ytd");
        fs::remove_file(&last)?;
        assert!(super::super::resolve_project(project.clone(), tmp.path()).is_err());
        fs::create_dir(&last)?;
        assert!(super::super::resolve_project(project, tmp.path()).is_err());
        Ok(())
    }

    #[test]
    fn small_garment_folder_rejects_traversal_to_existing_files() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let base = tmp.path().join("assets");
        fs::create_dir_all(base.join("coat"))?;
        fs::write(base.join("coat/model.ydd"), b"model")?;
        fs::write(tmp.path().join("outside.ytd"), b"outside")?;
        fs::write(base.join("outside.ytd"), b"sibling")?;
        for path in ["coat/../outside.ytd", "coat/../../outside.ytd"] {
            let mut project = super::super::Project::default();
            project.items.push(crate::pack::Item {
                model: "coat/model.ydd".into(),
                textures: vec![path.into(); 6],
                ..Default::default()
            });
            assert!(super::super::resolve_project(project, &base).is_err());
        }
        Ok(())
    }

    #[test]
    fn cancelled_asset_copy_and_digest_stop_before_publication() -> Result<()> {
        std::thread::spawn(|| -> Result<()> {
            let temp = tempfile::tempdir()?;
            let source = temp.path().join("coat.ydd");
            let root = temp.path().join("pack.vcloth.assets");
            fs::write(&source, b"original")?;
            let cancel = crate::progress::Cancellation::default();
            cancel.clone().attach();
            cancel.cancel();
            assert!(
                digest(&source)
                    .unwrap_err()
                    .to_string()
                    .contains("Cancelled")
            );
            let err = Store::new(&root).store(&source).unwrap_err();
            assert!(err.to_string().contains("Cancelled"));
            assert!(!root.join("0/coat.ydd").exists());
            assert_eq!(fs::read(&source)?, b"original");
            Ok(())
        })
        .join()
        .unwrap()
    }

    #[test]
    #[ignore = "Read-only benchmark using the 100k managed stress project"]
    fn shuffled_managed_scale() -> Result<()> {
        let file = PathBuf::from(
            std::env::var_os("VCLOTH_SCALE_MANIFEST").context("Set VCLOTH_SCALE_MANIFEST")?,
        );
        let root = file.with_extension("vcloth.assets");
        let mut raw = super::super::read_manifest(&file)?;
        ensure!(
            raw.items.len() == 100_000 && raw.items.iter().all(|i| i.textures.len() == 28),
            "Expected 100k x 28 project"
        );
        // Group by drawable number, interleaving the 5,000 source directories.
        raw.items.sort_by_key(|item| item.index);
        let mut sample = raw.clone();
        let start = std::time::Instant::now();
        sample = super::super::resolve_project(sample, file.parent().unwrap())?;
        eprintln!("Shuffled open asset validation {:?}", start.elapsed());
        ensure!(
            sample
                .asset_paths_mut()
                .all(|name| managed_revision(&root, Path::new(name)).is_some()),
            "Expected only managed files"
        );
        let start = std::time::Instant::now();
        assert!(stage(&root, &mut sample, true, false)?.is_empty());
        eprintln!("Shuffled save asset validation {:?}", start.elapsed());
        for (a, b) in sample.items.iter().zip(&raw.items) {
            assert_eq!(a, b);
        }
        assert_eq!(sample.items.len(), raw.items.len());
        Ok(())
    }
    #[test]
    fn scattered_revisions_preserve_external_order_and_reject_missing_files() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("pack.vcloth.assets");
        let mut p = super::super::Project::default();
        for folder in ["0", "1", "2", "3"] {
            fs::create_dir_all(root.join(folder))?;
            fs::write(root.join(folder).join("body.ydd"), folder)?;
        }
        for i in 0..8192 {
            let model = if i % 4 == 3 {
                let folder = tmp.path().join(if i % 8 == 3 { "z" } else { "a" });
                if i < 8 {
                    fs::create_dir(&folder)?;
                    fs::write(folder.join("new.ydd"), i.to_string())?;
                }
                folder.join("new.ydd")
            } else {
                root.join((i % 4).to_string()).join("body.ydd")
            };
            p.items.push(crate::pack::Item {
                model: model.display().to_string(),
                index: i,
                ..Default::default()
            });
        }
        let mut staged = p.clone();
        stage(&root, &mut staged, true, false)?;
        let reopened = super::super::resolve_project(staged, tmp.path())?;
        for (idx, item) in reopened.items.iter().enumerate() {
            assert_eq!(item.index, idx as u32);
            if idx % 4 != 3 {
                assert_eq!(p.items[idx].model, item.model);
            } else {
                assert_eq!(
                    fs::read_to_string(&item.model)?,
                    if idx % 8 == 3 { "3" } else { "7" }
                );
            }
        }
        let mut missing = reopened.clone();
        missing.items[8189].model = root.join("1/missing.ydd").display().to_string();
        assert!(stage(&root, &mut missing, true, false).is_err());
        Ok(())
    }
    #[test]
    fn missing_managed_file_cannot_be_filled_by_an_import() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        for count in [2, 512] {
            let path = tmp.path().join(format!("test{count}.vcloth"));
            let missing = path.with_extension("vcloth.assets").join("0/body.ydd");
            let source = tmp.path().join("body.ydd");
            fs::write(&source, b"unrelated")?;
            let mut project = super::super::Project {
                items: vec![
                    crate::pack::Item {
                        model: source.display().to_string(),
                        ..Default::default()
                    };
                    count
                ],
                ..Default::default()
            };
            project.items[count - 1].model = missing.display().to_string();
            assert!(super::super::save(&path, &project).is_err());
            assert!(!path.exists() && !missing.exists());
        }
        Ok(())
    }
    #[test]
    fn managed_listing_rejects_missing_files_and_preserves_revision_paths() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("pack.vcloth.assets");
        let mut project = super::super::Project::default();
        for revision in 0..2 {
            let folder = root.join(revision.to_string());
            fs::create_dir_all(&folder)?;
            for idx in 0..64 {
                let model = folder.join(format!("body_{idx}.ydd"));
                fs::write(&model, [revision as u8])?;
                project.items.push(crate::pack::Item {
                    model: model.display().to_string(),
                    ..Default::default()
                });
            }
        }
        let mut copy = project.clone();
        assert!(stage(&root, &mut copy, true, false)?.is_empty());
        for (before, after) in project.items.iter().zip(copy.items) {
            assert_eq!(tmp.path().join(after.model), Path::new(&before.model));
        }
        fs::remove_file(&project.items[127].model)?;
        assert!(stage(&root, &mut project, false, false).is_err());
        Ok(())
    }

    #[test]
    #[ignore = "Read-only staging benchmark for a managed stress project"]
    fn managed_save_scale() -> Result<()> {
        let file = PathBuf::from(
            std::env::var_os("VCLOTH_SCALE_MANIFEST").context("Set VCLOTH_SCALE_MANIFEST")?,
        );
        let root = file.with_extension("vcloth.assets");
        let mut project = super::super::open(&file)?;
        assert_eq!(project.items.len(), 100_000);
        assert!(
            project
                .asset_paths_mut()
                .all(|name| managed_revision(&root, Path::new(name)).is_some())
        );
        let start = std::time::Instant::now();
        assert!(stage(&root, &mut project, true, false)?.is_empty());
        eprintln!("Validated managed references in {:?}", start.elapsed());
        let expected = super::super::read_manifest(&file)?;
        assert_eq!(project.items.len(), expected.items.len());
        for (a, b) in project.items.iter().zip(&expected.items) {
            assert_eq!(a, b);
            assert_eq!(a.textures.len(), 28);
        }
        Ok(())
    }

    #[test]
    fn private_stage_reserves_files_and_preserves_conflicting_revisions() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("assets");
        let src = tmp.path().join("body.ydd");
        fs::create_dir_all(root.join("0"))?;
        fs::write(root.join("0/body.ydd"), b"first")?;
        let mut store = Store::new(&root);
        store.private_stage = true;
        for (payload, revision) in [("second", 1), ("third", 2), ("first", 0), ("second", 1)] {
            fs::write(&src, payload)?;
            let dest = store.store(&src)?;
            assert_eq!(dest, root.join(revision.to_string()).join("body.ydd"));
            assert_eq!(fs::read(dest)?, payload.as_bytes());
        }
        assert!(!root.join("3").exists());
        Ok(())
    }
    #[test]
    fn same_name_index_reuses_earlier_revisions_and_skips_managed_paths() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("assets");
        let src = tmp.path().join("body.ydd");
        let mut store = Store::new(&root);
        for id in 0..64u32 {
            fs::write(&src, id.to_le_bytes())?;
            assert_eq!(
                store.store(&src)?,
                root.join(id.to_string()).join("body.ydd")
            );
        }
        fs::write(&src, 12u32.to_le_bytes())?;
        assert_eq!(store.store(&src)?, root.join("12/body.ydd"));
        assert_eq!(store.names.values().next().unwrap().by_hash.len(), 64);
        let mut reopened = Store::new(&root);
        let path = root.join("63/body.ydd");
        assert_eq!(reopened.store(&path)?, path);
        assert!(reopened.names.is_empty());
        assert_eq!(reopened.store(&src)?, root.join("12/body.ydd"));
        assert!(!root.join("64").exists());
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn case_collisions_do_not_overwrite() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("assets");
        let mut store = Store::new(&root);
        let src = tmp.path().join("Test.ydd");
        fs::write(&src, b"old")?;
        let first = store.store(&src)?;
        let src = tmp.path().join("test.ydd");
        fs::write(&src, b"new")?;
        assert_eq!(store.store(&src)?, root.join("1/test.ydd"));
        assert_eq!(fs::read(first)?, b"old");
        Ok(())
    }
    #[test]
    fn mixed_size_revisions_reuse_exact_bytes_without_truncation() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let src = tmp.path().join("body.ytd");
        let mut store = Store::new(&tmp.path().join("assets"));
        let mut saved = Vec::new();
        for size in [1, 0, 1024 * 1024, 1024 * 1024 + 1, 3] {
            let bytes = vec![size as u8; size];
            fs::write(&src, &bytes)?;
            let path = store.store(&src)?;
            assert_eq!(fs::read(&path)?, bytes);
            saved.push((path, bytes));
        }
        for (path, bytes) in saved.into_iter().rev() {
            fs::write(&src, bytes)?;
            assert_eq!(store.store(&src)?, path);
        }
        Ok(())
    }
    #[test]
    fn linked_revision_directory_cannot_redirect_writes() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("assets");
        let outside = tmp.path().join("outside");
        fs::create_dir(&root)?;
        fs::create_dir(&outside)?;
        let src = tmp.path().join("body.ydd");
        fs::write(&src, b"data")?;
        #[cfg(windows)]
        {
            // Junction creation does not require Windows Developer Mode.
            use std::os::windows::process::CommandExt;
            let status = std::process::Command::new("cmd.exe")
                .current_dir(tmp.path())
                .creation_flags(0x08000000)
                .args(["/d", "/c", "mklink", "/j", r"assets\0", "outside"])
                .output()?;
            ensure!(status.status.success(), "Could not create test junction");
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, root.join("0"))?;
        assert!(Store::new(&root).store(&src).is_err());
        assert!(!outside.join("body.ydd").exists());
        // A linked revision must also fail when opening many siblings via a listing.
        fs::write(outside.join("body.ydd"), b"unmanaged")?;
        let mut project = super::super::Project::default();
        project.items.push(crate::pack::Item {
            model: "assets/0/body.ydd".into(),
            textures: vec!["assets/0/body.ytd".into(); 6],
            ..Default::default()
        });
        fs::write(outside.join("body.ytd"), b"unmanaged")?;
        assert!(super::super::resolve_project(project, tmp.path()).is_err());
        assert!(
            super::super::listed_assets(tmp.path(), Path::new("assets/0/body.ydd"), 64).is_err()
        );
        // A linked optimisation parent must also fail when its numbered
        // child and leaf are both ordinary files or directories.
        fs::rename(root.join("0"), root.join("optimised-linked"))?;
        fs::create_dir(outside.join("1"))?;
        fs::write(outside.join("1/body.ydd"), b"unmanaged")?;
        let mut project = super::super::Project::default();
        project.items.push(crate::pack::Item {
            model: root.join("optimised-linked/1/body.ydd").display().to_string(),
            ..Default::default()
        });
        assert!(stage(&root, &mut project, true, false).is_err());
        Ok(())
    }
}
