//! Short-lived reuse for interactive checks only. Builds, exports and snapshots
//! always open their inputs. Unreliable notifications invalidate the whole folder.
use super::{Inspection, TextureLimits};
use std::{
    cell::UnsafeCell,
    collections::{HashMap, HashSet},
    fs::File,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::{Component, Path, PathBuf, Prefix},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HANDLE, WAIT_TIMEOUT},
        Storage::FileSystem::*,
        System::{
            IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
            Threading::WaitForSingleObject,
        },
    },
    core::PCWSTR,
};

// The directory has one outstanding read. The boxed allocation stays put
// when a validation job moves between the UI and a background worker.
// Share the same 8 MiB across small flat packs and per-garment folders.
// Windows keeps the first buffer size for the lifetime of a directory handle.
const BUFFER_BUDGET: usize = 8 * 1024 * 1024;
const MAX_FOLDERS: usize = 2048;
// A 1,500-garment pack with 28 colours has 43,500 distinct inputs.
// Share the existing Arc-backed inspections, bounding both entry count
// and the variable-length strings retained by each open document.
const MAX_FILES: usize = 65_536;
const STRING_BUDGET: usize = 16 << 20;
// A healthy outstanding read spans many polls. A pause (for example, a
// background tab) cannot renew itself. Bound even uninterrupted reuse.
const POLL_GAP: Duration = Duration::from_secs(30);
const MAX_REUSE: Duration = Duration::from_secs(5 * 60);

fn buffer_size(folders: usize) -> usize {
    (BUFFER_BUDGET / folders.clamp(1, MAX_FOLDERS).next_power_of_two()).min(32768)
}

struct Watch {
    file: File,
    operation: Box<UnsafeCell<OVERLAPPED>>,
    // DWORD alignment is required even though notifications are read as bytes.
    buffer: Box<[UnsafeCell<u32>]>,
    armed: bool,
    directory: (u32, u32, u32),
    since: Instant,
    last_poll: Instant,
}

// Only Windows accesses the pending memory until completion. Shared callers
// only poll the file handle. Reading or resubmitting requires exclusive access.
unsafe impl Send for Watch {}
unsafe impl Sync for Watch {}

impl Drop for Watch {
    fn drop(&mut self) {
        if self.armed {
            let handle = self.handle();
            let mut read = 0;
            // Cancellation is asynchronous. Always wait for the final status,
            // including when the read won the race with cancellation.
            unsafe {
                let request = self.operation.get();
                let _ = CancelIoEx(handle, Some(request));
                let _ = GetOverlappedResult(handle, request, &mut read, true);
            }
        }
    }
}

// FILE_NOTIFY_INFORMATION has a 12-byte header and a counted UTF-16 name.
// Fall back to a folder refresh for aliases and names outside ASCII rather
// than trying to replicate the volume's case folding and short-name rules.
fn changed_names(bytes: &[u8], names: &mut HashSet<String>) -> Option<()> {
    let mut rest = bytes;
    loop {
        let word =
            |start| Some(u32::from_le_bytes(rest.get(start..start + 4)?.try_into().ok()?) as usize);
        let next = word(0)?;
        let len = word(8)?;
        if !(1..=5).contains(&word(4)?) || len == 0 || len % 2 != 0 {
            return None;
        }
        let mut name = String::new();
        for c in rest.get(12..12 + len)?.chunks_exact(2) {
            if c[1] != 0 || !c[0].is_ascii() || matches!(c[0], 0 | b'~' | b':' | b'\\' | b'/') {
                return None;
            }
            name.push(c[0].to_ascii_lowercase() as char);
        }
        names.insert(name);
        if next == 0 {
            return Some(());
        }
        if next < 12 + len || next % 4 != 0 {
            return None;
        }
        rest = rest.get(next..)?;
    }
}

fn identity(dir: &Path) -> Option<(u32, u32, u32)> {
    let file = File::options()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(dir)
        .ok()?;
    handle_identity(&file)
}

fn handle_identity(file: &File) -> Option<(u32, u32, u32)> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    unsafe {
        GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info).ok()?;
    }
    Some((
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    ))
}

impl Watch {
    fn new(dir: &Path, capacity: usize) -> Option<Self> {
        let Component::Prefix(prefix) = dir.components().next()? else {
            return None;
        };
        let Prefix::Disk(letter) = prefix.kind() else {
            return None;
        };
        let drive = [letter as u16, b':' as u16, b'\\' as u16, 0];
        // Only fixed local drives. The per-file check separately requires a journal version.
        if !dir.is_absolute() || unsafe { GetDriveTypeW(PCWSTR(drive.as_ptr())) } != 3 {
            return None;
        }
        let file = File::options()
            .access_mode(FILE_LIST_DIRECTORY.0 | FILE_READ_ATTRIBUTES.0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OVERLAPPED.0)
            .open(dir)
            .ok()?;
        // Identify the actual notification handle, then confirm the path
        // still resolves to that directory after the read has been armed.
        let directory = handle_identity(&file)?;
        let now = Instant::now();
        let mut watch = Self {
            file,
            directory,
            since: now,
            last_poll: now,
            armed: false,
            operation: Box::new(UnsafeCell::new(OVERLAPPED::default())),
            buffer: (0..capacity / 4).map(|_| UnsafeCell::new(0)).collect(),
        };
        watch.arm()?;
        (identity(dir) == Some(directory)).then_some(watch)
    }

    fn handle(&self) -> HANDLE {
        HANDLE(self.file.as_raw_handle())
    }

    fn ready(&self) -> bool {
        unsafe { WaitForSingleObject(self.handle(), 0) != WAIT_TIMEOUT }
    }

    fn interrupted(&self, now: Instant) -> bool {
        now.duration_since(self.last_poll) >= POLL_GAP
            || now.duration_since(self.since) >= MAX_REUSE
    }

    fn poll(&mut self, now: Instant) -> bool {
        if self.interrupted(now) || self.ready() {
            return true;
        }
        self.last_poll = now;
        false
    }

    fn arm(&mut self) -> Option<()> {
        debug_assert!(!self.armed);
        let filter = FILE_NOTIFY_CHANGE_FILE_NAME
            | FILE_NOTIFY_CHANGE_DIR_NAME
            | FILE_NOTIFY_CHANGE_ATTRIBUTES
            | FILE_NOTIFY_CHANGE_SIZE
            | FILE_NOTIFY_CHANGE_LAST_WRITE
            | FILE_NOTIFY_CHANGE_CREATION
            | FILE_NOTIFY_CHANGE_SECURITY;
        unsafe {
            *self.operation.get() = OVERLAPPED::default();
            ReadDirectoryChangesW(
                self.handle(),
                self.buffer.as_mut_ptr().cast(),
                std::mem::size_of_val(&*self.buffer) as u32,
                false,
                filter,
                None,
                Some(self.operation.get()),
                None,
            )
            .ok()?;
        }
        self.armed = true;
        Some(())
    }

    fn drain(&mut self, dir: &Path) -> Option<HashSet<String>> {
        if self.interrupted(Instant::now()) || identity(dir) != Some(self.directory) {
            return None;
        }
        let mut names = HashSet::new();
        // Keep draining the handle's queued records, but bound work on busy folders.
        for _ in 0..8 {
            if !self.ready() {
                self.last_poll = Instant::now();
                return Some(names);
            }
            let mut count = 0;
            unsafe {
                GetOverlappedResult(self.handle(), self.operation.get(), &mut count, false).ok()?;
                self.armed = false;
                // A successful zero-byte completion indicates buffer overflow.
                if count as usize > std::mem::size_of_val(&*self.buffer) {
                    return None;
                }
                // The completed request no longer owns the buffer. Parse it
                // before arming the next read and never retain borrowed bytes.
                let bytes = std::slice::from_raw_parts(self.buffer.as_ptr().cast(), count as usize);
                changed_names(bytes, &mut names)?;
            }
            self.arm()?;
        }
        None
    }
}

struct CachedFile {
    kind: &'static str,
    inspection: Inspection,
    seen: u32,
}

#[derive(Default)]
pub(crate) struct Watched {
    pub(super) indexed: bool,
    dirs: HashMap<PathBuf, Watch>,
    folder_count: usize,
    files: HashMap<String, CachedFile>,
    pass: u32,
    pub(crate) complete: bool,
    limits: [u32; 3],
}

impl Watched {
    pub(crate) fn partial_coverage(&self) -> Option<(usize, usize)> {
        (self.dirs.len() < self.folder_count).then_some((self.dirs.len(), self.folder_count))
    }

    // Only poll handles on the UI thread. Identity checks, draining and
    // replacement of expired reads all happen on the validation worker.
    pub(crate) fn changed(&mut self) -> bool {
        let now = Instant::now();
        self.dirs.values_mut().any(|watch| watch.poll(now))
    }

    pub(crate) fn start(
        &mut self,
        items: &[crate::pack::Item],
        limits: TextureLimits,
    ) -> anyhow::Result<()> {
        self.complete = false;
        let _timing = crate::profile::span("watch.start");
        if self.limits != limits.0 {
            for file in self.files.values_mut() {
                file.inspection = std::mem::take(&mut file.inspection).with_limits(limits);
            }
            self.limits = limits.0;
        }
        let paths = items
            .iter()
            .flat_map(|row| {
                std::iter::once(&row.model)
                    .chain(&row.alternates)
                    .map(|p| (p, "ydd"))
                    .chain(row.textures.iter().map(|p| (p, "ytd")))
                    .chain(row.physics.iter().map(|p| (p, "yld")))
            })
            .enumerate();
        // Count distinct matches in the existing table. A fresh pass number
        // also makes marks left by a cancelled or partial scan harmless.
        if !self.files.is_empty() && self.dirs.len() == self.folder_count {
            self.pass = self.pass.checked_add(1).unwrap_or_else(|| {
                for file in self.files.values_mut() {
                    file.seen = 0;
                }
                1
            });
            let mut matched = 0;
            let mut last = None;
            let mut complete = true;
            for (i, (path, kind)) in paths.clone() {
                if i % 1024 == 0 {
                    crate::progress::checkpoint()?;
                }
                if last.replace((path, kind)) == Some((path, kind)) {
                    continue;
                }
                let Some(file) = self.files.get_mut(path).filter(|file| file.kind == kind) else {
                    complete = false;
                    break;
                };
                if file.seen != self.pass {
                    file.seen = self.pass;
                    matched += 1;
                }
            }
            // finish() still verifies every directory identity and drains all
            // notifications before the caller can use any provisional results.
            if complete && matched == self.files.len() && !self.changed() {
                let _hit = crate::profile::span("watch.reuse");
                return Ok(());
            }
        }

        // Rank by distinct inputs only when coverage needs to be refreshed.
        let mut last = None;
        let mut inputs = HashSet::with_capacity(self.files.len());
        for (i, (path, _)) in paths {
            if i % 1024 == 0 {
                crate::progress::checkpoint()?;
            }
            if last.replace(path) == Some(path) {
                continue;
            }
            inputs.insert(path.as_str());
        }
        self.prune();
        let mut folders = HashMap::<&Path, usize>::new();
        for path in &inputs {
            if let Some(dir) = Path::new(path).parent()
                && dir.is_absolute()
            {
                *folders.entry(dir).or_default() += 1;
            }
        }

        self.folder_count = folders.len();
        let mut ranked: Vec<_> = folders.into_iter().collect();
        if ranked.len() > MAX_FOLDERS {
            ranked.sort_unstable_by(|(a, n), (b, m)| m.cmp(n).then_with(|| a.cmp(b)));
        }
        let capacity = buffer_size(self.folder_count);
        // A growing pack can cross a buffer tier. Drop oversized watches and
        // their cached reads together, never bridging a gap in monitoring.
        if self
            .dirs
            .values()
            .any(|w| std::mem::size_of_val(&*w.buffer) > capacity)
        {
            self.dirs.clear();
            self.files.clear();
        }
        let mut previous = std::mem::take(&mut self.dirs);
        let mut attempts = 0;
        for (dir, _) in ranked {
            if self.dirs.len() == MAX_FOLDERS {
                break;
            }
            if let Some((path, watch)) = previous.remove_entry(dir) {
                self.dirs.insert(path, watch);
            } else if attempts < MAX_FOLDERS {
                attempts += 1;
                if let Some(watch) = Watch::new(dir, capacity) {
                    self.dirs.insert(dir.to_owned(), watch);
                }
            }
        }
        // A later reimport must never inherit an inspection from a period
        // when its directory was no longer being monitored.
        self.files.retain(|path, _| {
            inputs.contains(path.as_str())
                && (previous.is_empty()
                    || Path::new(path)
                        .parent()
                        .is_some_and(|dir| self.dirs.contains_key(dir)))
        });
        Ok(())
    }

    pub(super) fn get(&self, path: &str, ext: &str) -> Option<Inspection> {
        let file = self.files.get(path)?;
        (file.kind == ext).then(|| file.inspection.clone())
    }

    fn prune(&mut self) -> bool {
        // Reopening a path to check directory identity is an I/O operation.
        // Share the existing validation pool for large folder collections.
        let drain = |(dir, watch): (&PathBuf, &mut Watch)| match watch.drain(dir) {
            Some(names) if names.is_empty() => None,
            result => Some((dir.clone(), result)),
        };
        let changes: Vec<_> =
            if let Some(pool) = super::WORKERS.get().filter(|_| self.dirs.len() >= 64) {
                use rayon::prelude::*;
                pool.install(|| self.dirs.par_iter_mut().filter_map(drain).collect())
            } else {
                self.dirs.iter_mut().filter_map(drain).collect()
            };
        if changes.is_empty() {
            return true;
        }
        let mut dirty = HashMap::new();
        for (dir, names) in changes {
            match names {
                Some(names) => {
                    dirty.insert(dir, names);
                }
                None => {
                    self.dirs.remove(&dir);
                }
            }
        }
        self.files.retain(|path, _| {
            let path = Path::new(path);
            let Some(dir) = path.parent() else {
                return false;
            };
            if !self.dirs.contains_key(dir) {
                return false;
            }
            let Some(names) = dirty.get(dir) else {
                return true;
            };
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.is_ascii()
                        && !name.contains(['~', ':'])
                        && !names.contains(&name.to_ascii_lowercase())
                })
        });
        false
    }

    // Only a completed scan whose every diagnostic is still monitored can
    // be repeated without visiting the assets again. Check directory identity
    // and consume pending events even if the UI has not polled yet.
    pub(crate) fn confirm_unchanged(&mut self) -> bool {
        let _timing = crate::profile::span("watch.finish");
        self.complete = self.complete && self.prune();
        self.complete
    }

    pub(super) fn mark_coverage(&mut self, cache: &super::CheckCache<'_>) {
        self.complete = !self.files.is_empty()
            && self.dirs.len() == self.folder_count
            && self.files.len() == cache.diagnostics.len()
            && cache.diagnostics.iter().all(|(&(path, kind), &index)| {
                cache.inspections[index].watchable
                    && self.files.get(path).is_some_and(|file| file.kind == kind)
            });
    }

    pub(super) fn finish(&mut self, cache: &super::CheckCache<'_>) -> bool {
        let _timing = crate::profile::span("watch.finish");
        // start() discarded removed paths. A full table needs no insertions,
        // but must still drain notifications and verify folder identity.
        if self.files.len() == cache.diagnostics.len() {
            return self.prune();
        }
        let bytes = |path: &str, inspection: &Inspection| {
            path.len() + inspection.issue.as_ref().map_or(0, |(_, text)| text.len())
        };
        let mut retained = self
            .files
            .iter()
            .map(|(path, file)| bytes(path, &file.inspection))
            .sum::<usize>();
        // Insert first so a concurrent write evicts even a newly read result.
        for (&(path, ext), &index) in &cache.diagnostics {
            if self.files.len() >= MAX_FILES {
                break;
            }
            let inspection = &cache.inspections[index];
            if inspection.watchable
                && bytes(path, inspection) <= STRING_BUDGET.saturating_sub(retained)
                && !self.files.contains_key(path)
                && Path::new(path)
                    .parent()
                    .is_some_and(|dir| self.dirs.contains_key(dir))
            {
                retained += bytes(path, inspection);
                self.files.insert(
                    path.to_owned(),
                    CachedFile {
                        kind: ext,
                        inspection: inspection.clone(),
                        seen: 0,
                    },
                );
            }
        }
        self.prune()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{audit, project::Project};
    use anyhow::{Context, Result};

    #[test]
    fn invalid_or_overflowed_notifications_require_a_folder_refresh() {
        let mut names = HashSet::new();
        let entry = |name: &str| {
            let mut bytes = vec![0, 0, 0, 0, 3, 0, 0, 0];
            bytes.extend((name.encode_utf16().count() as u32 * 2).to_le_bytes());
            for c in name.encode_utf16() {
                bytes.extend(c.to_le_bytes());
            }
            bytes
        };
        let mut batch = entry("First.YT");
        batch[0] = batch.len() as u8;
        batch.extend(entry("SECOND.ydd"));
        assert!(changed_names(&batch, &mut names).is_some());
        assert!(names.contains("first.yt") && names.contains("second.ydd"));
        batch[0] = 4;
        for invalid in [
            vec![],
            batch,
            entry("LONGNA~1.YTD"),
            entry("é.ydd"),
            entry(""),
            entry("ab")[..15].to_vec(),
        ] {
            assert!(changed_names(&invalid, &mut names).is_none());
        }
    }

    #[test]
    fn separate_physics_folder_triggers_validation() -> Result<()> {
        let root = tempfile::tempdir()?;
        let physics = root.path().join("simulation");
        std::fs::create_dir(&physics)?;
        let cloth = physics.join("jacket.yld");
        let mut p = Project::default();
        p.items.push(crate::pack::Item {
            model: root.path().join("jacket.ydd").display().to_string(),
            physics: Some(cloth.display().to_string()),
            ..Default::default()
        });
        let mut watch = Watched::default();
        watch.start(&p.items, p.check_limits())?;
        assert!(watch.dirs.contains_key(&physics));
        std::fs::write(cloth, b"physics changed")?;
        // Windows can deliver creation, size and final write in separate
        // completions. Require a real notification and a rearmed, quiet watch.
        let deadline = Instant::now() + Duration::from_secs(2);
        while !watch.changed() {
            assert!(Instant::now() < deadline, "No physics notification");
            std::thread::sleep(Duration::from_millis(5));
        }
        loop {
            assert!(!watch.prune());
            assert!(watch.dirs.contains_key(&physics));
            std::thread::sleep(Duration::from_millis(10));
            if !watch.changed() {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "Physics notifications did not settle"
            );
        }
        Ok(())
    }

    #[test]
    fn repeated_paths_cannot_mask_a_removed_file_on_a_cached_pass() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = |name: &str| root.path().join(name).display().to_string();
        let mut p = Project::default();
        p.items.push(crate::pack::Item {
            model: path("shirt.ydd"),
            textures: vec![path("a.ytd"), path("b.ytd"), path("a.ytd"), path("c.ytd")],
            ..Default::default()
        });
        let mut watch = Watched::default();
        watch.start(&p.items, p.check_limits())?;
        let mut cache = audit::CheckCache::default();
        cache.inspections.push(Inspection {
            watchable: true,
            ..Default::default()
        });
        cache.diagnostics.insert((&p.items[0].model, "ydd"), 0);
        for texture in &p.items[0].textures {
            cache.diagnostics.insert((texture, "ytd"), 0);
        }
        assert!(watch.finish(&cache));
        watch.mark_coverage(&cache);
        assert!(watch.confirm_unchanged());
        cache.inspections[0].watchable = false;
        watch.mark_coverage(&cache);
        assert!(!watch.confirm_unchanged());
        cache.inspections[0].watchable = true;
        watch.mark_coverage(&cache);
        drop(cache);
        watch.start(&p.items, p.check_limits())?;
        assert!(!watch.complete);
        assert_eq!(watch.files.len(), 4);
        assert!(watch.files.values().all(|file| file.seen == watch.pass));
        // Force a pass number collision and keep four references to three paths.
        watch.pass = u32::MAX;
        p.items[0].textures.pop();
        watch.start(&p.items, p.check_limits())?;
        assert_eq!(watch.files.len(), 3);
        assert!(watch.get(&path("c.ytd"), "ytd").is_none());
        watch.start(&p.items, p.check_limits())?;
        assert!(watch.files.values().all(|file| file.seen == watch.pass));
        Ok(())
    }

    #[test]
    fn dense_project_reuses_all_paths_and_evicts_changes_on_a_full_hit() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut project = Project::default();
        for n in 0..1500 {
            let path = |file: String| root.path().join(file).display().to_string();
            project.items.push(crate::pack::Item {
                model: path(format!("{n}.ydd")),
                textures: (0..28).map(|t| path(format!("{n}_{t}.ytd"))).collect(),
                ..Default::default()
            });
        }
        // Seed only the inspection data. The directory notification is real.
        let mut cache = audit::CheckCache::default();
        cache.inspections.push(Inspection {
            watchable: true,
            ..Default::default()
        });
        for item in &project.items {
            cache.diagnostics.insert((&item.model, "ydd"), 0);
            for path in &item.textures {
                cache.diagnostics.insert((path, "ytd"), 0);
            }
        }
        let mut watch = Watched::default();
        watch.start(&project.items, project.check_limits())?;
        assert!(watch.finish(&cache));
        assert_eq!(watch.files.len(), 43_500);
        watch.start(&project.items, project.check_limits())?;
        let changed = &project.items[1499].textures[27];
        std::fs::write(changed, b"changed")?;
        let deadline = Instant::now() + Duration::from_secs(3);
        while !watch.changed() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!watch.finish(&cache));
        assert!(watch.get(changed, "ytd").is_none());
        assert_eq!(watch.files.len(), 43_499);
        Ok(())
    }

    #[test]
    fn watch_buffers_fit_even_at_tier_boundaries() {
        assert_eq!(buffer_size(256), 32768);
        assert_eq!(buffer_size(1500), 4096);
        for n in 1..=MAX_FOLDERS {
            let bytes = buffer_size(n);
            assert!(bytes >= 4096 && bytes.is_multiple_of(4));
            assert!(bytes * n <= BUFFER_BUDGET);
        }
    }

    #[test]
    fn prioritises_distinct_assets_and_releases_removed_inputs() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut p = Project::default();
        let mut watch = Watched::default();
        for i in 0..=MAX_FOLDERS {
            let dir = root.path().join(format!("group-{i:04}"));
            std::fs::create_dir(&dir)?;
            p.items.push(crate::pack::Item {
                model: dir.join("body.ydd").display().to_string(),
                ..Default::default()
            });
        }
        // The last folder contains multiple distinct files. Repeating a path
        // many times in the penultimate folder must not outrank it.
        let crowded = root.path().join(format!("group-{MAX_FOLDERS:04}"));
        let shared = root.path().join(format!("group-{:04}", MAX_FOLDERS - 1));
        let extra = crowded.join("map.ytd").display().to_string();
        p.items[MAX_FOLDERS].textures.push(extra.clone());
        let repeated = p.items[MAX_FOLDERS - 1].model.clone();
        for _ in 0..15 {
            p.items.push(crate::pack::Item {
                model: repeated.clone(),
                ..Default::default()
            });
        }
        watch.start(&p.items, p.check_limits())?;
        assert_eq!(
            watch.partial_coverage(),
            Some((MAX_FOLDERS, MAX_FOLDERS + 1))
        );
        assert!(watch.dirs.contains_key(&crowded));
        assert!(!watch.dirs.contains_key(&shared));
        watch.files.insert(
            extra.clone(),
            CachedFile {
                kind: "ytd",
                inspection: Inspection::default(),
                seen: 0,
            },
        );
        p.items[MAX_FOLDERS].textures.clear();
        p.items.remove(0);
        watch.start(&p.items, p.check_limits())?;
        assert!(watch.dirs.contains_key(&crowded));
        assert!(watch.dirs.contains_key(&shared));
        assert_eq!(watch.partial_coverage(), None);
        assert!(watch.get(&extra, "ytd").is_none());
        std::fs::write(shared.join("body.ydd"), b"change")?;
        assert!(watch.changed());
        p.items.clear();
        watch.start(&p.items, p.check_limits())?;
        assert!(watch.dirs.is_empty());
        Ok(())
    }

    #[test]
    fn same_folder_edit_keeps_siblings_and_rearms_for_rename() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dir = root.path();
        let first = dir.join("First.ytd");
        let second = dir.join("second.ytd");
        std::fs::write(&first, b"one")?;
        std::fs::write(&second, b"two")?;
        let mut watch = Watched::default();
        let paths = [
            first.to_string_lossy().into_owned(),
            second.to_string_lossy().into_owned(),
        ];
        let mut p = Project::default();
        p.items.push(crate::pack::Item {
            textures: paths.to_vec(),
            ..Default::default()
        });
        watch.start(&p.items, p.check_limits())?;
        assert!(watch.dirs.contains_key(dir));
        let mut cache = audit::CheckCache::default();
        for path in &paths {
            cache
                .diagnostics
                .insert((path.as_str(), "ytd"), cache.inspections.len());
            cache.inspections.push(Inspection {
                watchable: true,
                ..Default::default()
            });
        }
        std::fs::write(dir.join("FIRST.ytd"), b"new")?;
        assert!(watch.changed());
        assert!(!watch.finish(&cache));
        assert!(watch.get(&paths[0], "ytd").is_none());
        assert!(watch.get(&paths[1], "ytd").is_some());
        watch.start(&p.items, p.check_limits())?;
        assert!(watch.finish(&cache));
        std::fs::write(dir.join("project.vcloth"), b"save")?;
        watch.start(&p.items, p.check_limits())?;
        assert!(paths.iter().all(|p| watch.get(p, "ytd").is_some()));
        std::fs::rename(&second, dir.join("other.ytd"))?;
        watch.start(&p.items, p.check_limits())?;
        assert!(watch.get(&paths[0], "ytd").is_some());
        assert!(watch.get(&paths[1], "ytd").is_none());
        Ok(())
    }

    #[test]
    fn only_continuous_polling_retains_an_older_watch() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut watch = Watch::new(root.path(), 4096).context("Test needs a local drive")?;
        let now = Instant::now();
        watch.since = now - Duration::from_secs(65);
        watch.last_poll = watch.since;
        for i in 1..=65 {
            assert!(!watch.poll(watch.since + Duration::from_secs(i)));
        }
        assert!(watch.drain(root.path()).unwrap().is_empty());
        std::fs::write(root.path().join("edited.ydd"), b"changed")?;
        assert!(watch.poll(Instant::now()));
        assert!(watch.drain(root.path()).unwrap().contains("edited.ydd"));
        watch.last_poll -= POLL_GAP;
        let before = watch.last_poll;
        assert!(watch.poll(Instant::now()));
        assert_eq!(watch.last_poll, before);
        assert!(watch.drain(root.path()).is_none());
        watch.last_poll = Instant::now();
        watch.since = watch.last_poll - MAX_REUSE;
        assert!(watch.poll(Instant::now()));
        assert!(watch.drain(root.path()).is_none());
        Ok(())
    }

    #[test]
    fn losing_one_watch_keeps_fresh_inspections_from_other_folders() -> Result<()> {
        let root = tempfile::tempdir()?;
        let a = root.path().join("first");
        let b = root.path().join("second");
        std::fs::create_dir(&a)?;
        std::fs::create_dir(&b)?;
        let first = a.join("first.ytd").display().to_string();
        let second = b.join("second.ytd").display().to_string();
        let mut p = Project::default();
        p.items.push(crate::pack::Item {
            textures: vec![first.clone(), second.clone()],
            ..Default::default()
        });
        let mut watch = Watched::default();
        watch.start(&p.items, p.check_limits())?;
        let mut cache = audit::CheckCache::default();
        for path in [&first, &second] {
            cache
                .diagnostics
                .insert((path.as_str(), "ytd"), cache.inspections.len());
            cache.inspections.push(Inspection {
                watchable: true,
                ..Default::default()
            });
        }
        watch
            .dirs
            .get_mut(&a)
            .context("Test needs a local drive")?
            .last_poll -= Duration::from_secs(31);
        assert!(!watch.finish(&cache));
        assert!(watch.get(&first, "ytd").is_none());
        assert!(watch.get(&second, "ytd").is_some());
        watch.start(&p.items, p.check_limits())?;
        assert!(watch.finish(&cache));
        assert!(watch.get(&first, "ytd").is_some());
        Ok(())
    }

    #[test]
    fn replacing_watched_folder_rechecks_same_size_texture() -> Result<()> {
        let root = tempfile::tempdir()?;
        let live = root.path().join("assets");
        let replacement = root.path().join("replacement");
        std::fs::create_dir(&live)?;
        std::fs::create_dir(&replacement)?;
        let png = root.path().join("sample.png");
        image::RgbaImage::from_pixel(8, 8, image::Rgba([40, 50, 60, 255])).save(&png)?;
        let target = live.join("shirt.ytd");
        crate::texture::write_clothing_ytd(&png, "texture", &target)?;
        let mut damaged = std::fs::read(&target)?;
        damaged[0] ^= 1;
        let other = replacement.join("shirt.ytd");
        std::fs::write(&other, damaged)?;
        File::options()
            .write(true)
            .open(&other)?
            .set_modified(target.metadata()?.modified()?)?;

        let path = target.display().to_string();
        let model = live.join("feet.ydd");
        let mut rigs = zip::ZipArchive::new(std::io::Cursor::new(crate::FREEMODE_ZIP))?;
        std::io::copy(
            &mut rigs.by_name("mp_f_freemode_01/feet_000_r.ydd")?,
            &mut File::create(&model)?,
        )?;
        std::fs::copy(&model, replacement.join("feet.ydd"))?;
        let mut project = Project::default();
        project.items.push(crate::pack::Item {
            model: model.display().to_string(),
            textures: vec![path.clone()],
            ..Default::default()
        });
        let mut watch = Watched::default();
        let (before, _) = audit::desktop_scan(&project, &mut watch)?;
        assert!(watch.dirs.contains_key(&live));
        if audit::file_version(&File::open(&target)?).is_some() {
            assert!(watch.get(&path, "ytd").is_some());
        }

        // Neither rename edits a child of the old directory handle.
        std::fs::rename(&live, root.path().join("old"))?;
        std::fs::rename(&replacement, &live)?;
        let (fast, a) = audit::desktop_scan(&project, &mut watch)?;
        assert!(watch.get(&path, "ytd").and_then(|hit| hit.maps).is_none());
        let (full, b) = audit::check_project(&project)?;
        assert_ne!(serde_json::to_vec(&before)?, serde_json::to_vec(&full)?);
        assert_eq!(serde_json::to_vec(&fast)?, serde_json::to_vec(&full)?);
        assert_eq!((a.references, a.bytes), (b.references, b.bytes));
        Ok(())
    }

    #[test]
    fn rechecks_restored_timestamps_limits_replacements_and_deletions() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let png = tmp.path().join("sample.png");
        image::RgbaImage::from_pixel(8, 8, image::Rgba([40, 50, 60, 255])).save(&png)?;
        let source = tmp.path().join("source.ytd");
        crate::texture::write_clothing_ytd(&png, "texture", &source)?;
        let mut p = Project::default();
        let mut item = crate::pack::Item::default();
        for i in 0..20 {
            let file = tmp.path().join(format!("asset{i}.ytd"));
            std::fs::copy(&source, &file)?;
            item.textures.push(file.to_string_lossy().into_owned());
        }
        let target = item.textures[2].clone();
        std::fs::hard_link(&item.textures[0], tmp.path().join("alias.ytd"))?;
        p.items.push(item);
        let mut watch = Watched::default();
        let check = |p: &Project, w: &mut Watched| -> Result<()> {
            let (fast, a) = audit::desktop_scan(p, w)?;
            let (full, b) = audit::check_project(p)?;
            assert_eq!(serde_json::to_vec(&fast)?, serde_json::to_vec(&full)?);
            assert_eq!((a.references, a.bytes), (b.references, b.bytes));
            Ok(())
        };
        check(&p, &mut watch)?;
        assert!(watch.get(&p.items[0].textures[0], "ytd").is_none());
        if audit::file_version(&File::open(&target)?).is_some() {
            assert!(watch.get(&target, "ytd").is_some());
        }
        check(&p, &mut watch)?;
        let initial = watch.get(&target, "ytd").and_then(|hit| hit.maps);
        p.texture_limit = Some(4);
        watch.start(&p.items, p.check_limits())?;
        if let Some(initial) = initial {
            let hit = watch.get(&target, "ytd").unwrap();
            assert!(std::sync::Arc::ptr_eq(&initial, hit.maps.as_ref().unwrap()));
            assert!(hit.issue.unwrap().1.contains("over 4px"));
        }
        check(&p, &mut watch)?;
        let modified = std::fs::metadata(&target)?.modified()?;
        let mut data = std::fs::read(&target)?;
        data[0] ^= 1;
        std::fs::write(&target, data)?;
        File::options()
            .write(true)
            .open(&target)?
            .set_modified(modified)?;
        check(&p, &mut watch)?;
        std::fs::remove_file(&target)?;
        std::fs::copy(&source, &target)?;
        check(&p, &mut watch)?;
        std::fs::remove_file(&target)?;
        check(&p, &mut watch)?;
        Ok(())
    }
}
