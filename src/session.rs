use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{BufReader, Read, Write},
    path::{Path, PathBuf},
};
mod journal;
pub(crate) use journal::{
    LocalCopy, capture_local, clear_emergency, disk_warning, emergency_copy, local_copies,
    recover_local, recovery_options,
};

pub fn recent_projects(path: &Path) -> Vec<PathBuf> {
    let Ok(file) = File::open(path) else {
        return Vec::new();
    };
    let reader = BufReader::new(file.take(1024 * 1024));
    let mut entries = serde_json::from_reader::<_, Vec<PathBuf>>(reader).unwrap_or_default();
    entries.retain(|p| {
        p.is_absolute()
            && p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("vcloth"))
    });
    entries.truncate(5);
    entries
}
pub fn remember(path: &Path, project: &Path) -> Result<Vec<PathBuf>> {
    let mut entries = recent_projects(path);
    entries.retain(|p| p != project);
    entries.insert(0, project.to_owned());
    entries.truncate(5);
    let mut temp =
        tempfile::NamedTempFile::new_in(path.parent().context("Missing settings directory")?)?;
    serde_json::to_writer(&mut temp, &entries)?;
    temp.persist(path)?;
    Ok(entries)
}
fn import_folders(path: &Path) -> Vec<(PathBuf, PathBuf)> {
    File::open(path)
        .ok()
        .and_then(|file| serde_json::from_reader(BufReader::new(file.take(1024 * 1024))).ok())
        .unwrap_or_default()
}

// A picker starting directory only. A saved path never authorizes an import.
pub fn import_folder(path: &Path, source: &Path) -> Option<PathBuf> {
    let source = std::path::absolute(source).ok()?;
    let (_, root) = import_folders(path)
        .into_iter()
        .find(|(p, _)| p == &source)?;
    (root.is_absolute() && crate::grzy::local(&root).is_ok() && root.is_dir()).then_some(root)
}

pub fn remember_import(path: &Path, source: &Path, root: &Path) -> Result<()> {
    let source = std::path::absolute(source)?;
    let root = std::path::absolute(root)?;
    crate::grzy::local(&root)?;
    let mut entries = import_folders(path);
    entries.retain(|(p, _)| p != &source);
    entries.truncate(4);
    entries.insert(0, (source, root));
    let mut temp =
        tempfile::NamedTempFile::new_in(path.parent().context("Missing settings directory")?)?;
    serde_json::to_writer(&mut temp, &entries)?;
    temp.persist(path)?;
    Ok(())
}

pub struct Session {
    path: PathBuf,
    lock: File,
}
impl Session {
    pub fn start(dir: &Path) -> Result<Self> {
        fs::create_dir_all(dir)?;
        let tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.as_file().try_lock()?;
        let path = dir.join(format!("{}.session", uuid::Uuid::new_v4()));
        let lock = tmp.persist_noclobber(&path)?;
        Ok(Self { path, lock })
    }
    pub fn record(&mut self, paths: &[PathBuf], active: usize) -> Result<()> {
        // Windows refuses to replace a locked destination. Publish a fresh
        // locked generation first so a failed write never loses the old tabs.
        let path = self
            .path
            .with_file_name(format!("{}.session", uuid::Uuid::new_v4()));
        let replacement = write_marker(&path, paths, active)?;
        if let Err(error) = fs::remove_file(&self.path) {
            let _ = fs::remove_file(path);
            return Err(error.into());
        }
        self.path = path;
        self.lock = replacement;
        Ok(())
    }
    pub fn finish(&self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn write_marker(marker: &Path, paths: &[PathBuf], active: usize) -> Result<File> {
    let value = match paths {
        [] => String::new(),
        [path] => path.to_str().context("Invalid session path")?.to_owned(),
        _ => serde_json::to_string(&(active, paths))?,
    };
    ensure!(value.len() <= 1024 * 1024, "Session marker too large");
    let mut tmp =
        tempfile::NamedTempFile::new_in(marker.parent().context("Missing session directory")?)?;
    tmp.as_file().try_lock()?;
    tmp.write_all(value.as_bytes())?;
    tmp.as_file().sync_all()?;
    Ok(tmp.persist_noclobber(marker)?)
}

// A second instance must never consume a running editor's marker.
pub fn interrupted(dir: &Path) -> Option<(usize, Vec<PathBuf>)> {
    let mut candidates = fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension()? != "session"
                || uuid::Uuid::parse_str(path.file_stem()?.to_str()?).is_err()
                || !entry.file_type().ok()?.is_file()
            {
                return None;
            }
            Some((entry.metadata().ok()?.modified().ok()?, path))
        })
        .collect::<Vec<_>>();
    candidates.sort_unstable();
    for (_, path) in candidates.into_iter().rev() {
        let Ok(file) = File::options().read(true).write(true).open(&path) else {
            continue;
        };
        if file.try_lock().is_err() {
            continue;
        }
        // The running editor may have replaced this marker after open but
        // before try_lock. Never unlink its new, still-locked file.
        let Ok(locked) = same_file::Handle::from_file(file) else {
            continue;
        };
        if !same_file::Handle::from_path(&path).is_ok_and(|current| current == locked) {
            continue;
        }
        let mut name = String::new();
        let read = locked
            .as_file()
            .take(1024 * 1024 + 1)
            .read_to_string(&mut name);
        if read.is_err() || name.len() > 1024 * 1024 {
            continue;
        }
        let (active, mut paths) = if name.starts_with('[') {
            let Ok(tabs) = serde_json::from_str::<(usize, Vec<PathBuf>)>(&name) else {
                continue;
            };
            tabs
        } else {
            (0, vec![PathBuf::from(name)])
        };
        let selected = paths.get(active).cloned();
        let mut unavailable = Vec::new();
        paths.retain(|project| {
            project.is_absolute()
                && project
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("vcloth"))
                && {
                    if project.parent().is_some_and(|dir| !dir.is_dir())
                        || project.try_exists().is_err()
                    {
                        unavailable.push(project.clone());
                        false
                    } else {
                        project.is_file() || crate::project::backups::has_orphaned_save(project)
                    }
                }
        });
        // Don't consume disconnected tabs. Preserve their active selection
        // separately when the rest of the session can already be opened.
        if unavailable.is_empty() {
            if fs::remove_file(&path).is_err() {
                continue;
            }
        } else if !paths.is_empty() {
            let active = unavailable
                .iter()
                .position(|p| Some(p) == selected.as_ref())
                .unwrap_or(0);
            let next = path.with_file_name(format!("{}.session", uuid::Uuid::new_v4()));
            let Ok(_replacement) = write_marker(&next, &unavailable, active) else {
                continue;
            };
            if fs::remove_file(&path).is_err() {
                let _ = fs::remove_file(next);
                continue;
            }
        }
        if !paths.is_empty() {
            let index = paths
                .iter()
                .position(|p| Some(p) == selected.as_ref())
                .unwrap_or(0);
            return Some((index, paths));
        }
    }
    None
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Report {
    version: String,
    os: String,
    architecture: String,
    line: u32,
}
impl Report {
    fn new(line: u32) -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION").into(),
            os: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
            line,
        }
    }
    fn write(&self, path: &Path) -> Result<()> {
        let dir = path.parent().context("Choose an output folder")?;
        fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(&mut tmp, self)?;
        tmp.persist(path)?;
        Ok(())
    }
}
pub fn install_hook(path: PathBuf) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = Report::new(info.location().map_or(0, |l| l.line())).write(&path);
        previous(info)
    }));
}
pub fn export_report(source: &Path, output: &Path) -> Result<()> {
    ensure!(
        output
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("json")),
        "Use a .json filename."
    );
    checked_crash_report(source)?.write(output)
}

pub(crate) fn checked_crash_report(source: &Path) -> Result<Report> {
    let report: Report = serde_json::from_reader(BufReader::new(
        File::open(source)
            .context("No crash report available")?
            .take(4096),
    ))?;
    let current = Report::new(report.line);
    ensure!(
        current.version == report.version
            && current.os == report.os
            && current.architecture == report.architecture,
        "No crash report for this build."
    );
    Ok(current)
}

#[cfg(test)]
mod tests {
    #[test]
    fn disconnected_tabs_survive_until_reconnected() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let online = dir.join("online.vcloth");
        let offline = dir.join("drive/offline.vcloth");
        fs::write(&online, "{}")?;
        let mut session = Session::start(dir)?;
        session.record(std::slice::from_ref(&online), 0)?;
        session.record(&[online.clone(), offline.clone()], 1)?;
        assert!(interrupted(dir).is_none());
        drop(session);
        assert_eq!(interrupted(dir), Some((0, vec![online])));
        assert!(interrupted(dir).is_none());
        fs::create_dir(dir.join("drive"))?;
        fs::write(&offline, "{}")?;
        assert_eq!(interrupted(dir), Some((0, vec![offline])));
        assert!(interrupted(dir).is_none());
        Ok(())
    }
    #[test]
    fn import_folder_tracks_each_save_and_ignores_missing_assets() -> anyhow::Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        let prefs = dir.join("folders.json");
        let source = dir.join("save.dctproj");
        let other = dir.join("other/save.dctproj");
        let moved = dir.join("moved");
        fs::create_dir(&moved)?;
        fs::write(&prefs, b"broken")?;
        assert_eq!(import_folder(&prefs, &source), None);
        remember_import(&prefs, &source, dir)?;
        assert_eq!(import_folder(&prefs, &other), None);
        remember_import(&prefs, &other, dir)?;
        remember_import(&prefs, &source, &moved)?;
        assert_eq!(
            import_folder(&prefs, &source).as_deref(),
            Some(moved.as_path())
        );
        fs::remove_dir(&moved)?;
        assert_eq!(import_folder(&prefs, &source), None);
        assert_eq!(import_folder(&prefs, &other).as_deref(), Some(dir));
        Ok(())
    }
    use super::*;
    #[test]
    fn recent_history_preserves_order_and_limit() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("recent.json");
        let folder = root.path();
        for i in 0..7 {
            remember(&path, &folder.join(format!("{i}.vcloth")))?;
        }
        remember(&path, &folder.join("4.vcloth"))?;
        let entries = recent_projects(&path);
        assert_eq!(
            entries,
            [4, 6, 5, 3, 2].map(|i| folder.join(format!("{i}.vcloth")))
        );
        Ok(())
    }
    #[test]
    fn interrupted_session_keeps_only_exact_recovery_paths_and_active_tab() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let live = dir.join("other.vcloth");
        fs::write(&live, "{}")?;
        let gone = dir.join("gone.vcloth");
        let history = gone.with_added_extension("history");
        fs::create_dir(&history)?;
        fs::write(history.join("unrelated.bak"), "{}")?;
        fs::create_dir(gone.with_added_extension("draft"))?;
        let draft = dir.join("draft.vcloth");
        let backup = dir.join("backup.vcloth");
        let archived = dir.join("archived.vcloth");
        fs::write(draft.with_added_extension("draft"), "{}")?;
        fs::write(backup.with_added_extension("bak"), "{}")?;
        let archive = archived.with_added_extension("history");
        fs::create_dir(&archive)?;
        fs::write(archive.join("vcloth-save-00000000000000000001.bak"), "{}")?;
        let tabs = [gone, live, draft, backup, archived];
        for active in 2..tabs.len() {
            let mut session = Session::start(dir)?;
            session.record(&tabs, active)?;
            drop(session);
            assert_eq!(interrupted(dir), Some((active - 1, tabs[1..].to_vec())));
            assert!(interrupted(dir).is_none());
        }
        // A single tab has a plain-text marker rather than a JSON array.
        let mut session = Session::start(dir)?;
        session.record(&tabs[2..3], 0)?;
        drop(session);
        assert_eq!(interrupted(dir), Some((0, vec![tabs[2].clone()])));
        assert_eq!(fs::read(tabs[2].with_added_extension("draft"))?, b"{}");
        assert!(tabs[2..].iter().all(|path| !path.exists()));
        Ok(())
    }

    #[test]
    fn recovery_claims_only_abandoned_projects() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let path = dir.join("city.vcloth");
        fs::write(&path, "{}")?;
        let mut session = Session::start(dir)?;
        session.record(std::slice::from_ref(&path), 0)?;
        assert!(interrupted(dir).is_none());
        drop(session);
        assert_eq!(interrupted(dir), Some((0, vec![path.clone()])));
        assert!(interrupted(dir).is_none());
        let mut clean = Session::start(dir)?;
        clean.record(std::slice::from_ref(&path), 0)?;
        clean.finish();
        drop(clean);
        assert!(interrupted(dir).is_none());
        Ok(())
    }
    #[test]
    fn report_whitelists_fields_and_rejects_tampering() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let source = tmp.path().join("panic.json");
        let out = tmp.path().join("report.json");
        Report::new(123).write(&source)?;
        export_report(&source, &out)?;
        let bytes = fs::read(&out)?;
        let mut data: serde_json::Value = serde_json::from_slice(&bytes)?;
        assert_eq!(data.as_object().unwrap().len(), 4);
        assert_eq!(data["line"], 123);
        data["project"] = "private".into();
        fs::write(&source, serde_json::to_vec(&data)?)?;
        assert!(export_report(&source, &out).is_err());
        assert_eq!(fs::read(&out)?, bytes);
        Ok(())
    }
}
