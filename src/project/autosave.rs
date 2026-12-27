//! One writer per open document. Editing and tab changes never wait on this lock.
use super::{
    ManagedPaths, Project, Stamp, check_stamp, draft_path, project_lock, stamp, stamp_matches,
    store, write_checked,
};
use anyhow::{Result, ensure};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
};

#[derive(Default)]
struct Draft {
    observed: Stamp,
    origin: Origin,
    archived: bool,
    latest: Option<Attempt>,
}

struct Attempt {
    epoch: Weak<()>,
    revision: u64,
    committed: bool,
}

#[derive(Default, PartialEq)]
enum Origin {
    #[default]
    Unclaimed,
    Recovered,
    PublishedHere,
}

#[derive(Default)]
pub(crate) struct Session {
    draft: Arc<Mutex<Draft>>,
    epoch: Arc<()>,
}

pub(crate) struct Job {
    draft: Arc<Mutex<Draft>>,
    project: super::history::Snapshot,
    scratch: store::Scratch,
    expected: Stamp,
    pub info: JobInfo,
}

pub(crate) struct JobInfo {
    epoch: Weak<()>,
    pub path: PathBuf,
    pub revision: u64,
}

// File::try_lock returns TryLockError on contention, and tempfile wraps
// failed renames. Neither is necessarily the outermost I/O error.
fn save_io_failure(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause.is::<std::io::Error>()
            || cause.is::<std::fs::TryLockError>()
            || cause.is::<tempfile::PersistError>()
    })
}

impl Session {
    pub fn opened(observed: Stamp, recovered: bool) -> Self {
        Self {
            draft: Arc::new(Mutex::new(Draft {
                observed,
                origin: if recovered {
                    Origin::Recovered
                } else {
                    Origin::Unclaimed
                },
                archived: false,
                latest: None,
            })),
            ..Default::default()
        }
    }
    #[cfg(test)]
    fn job(&self, path: &Path, p: &Project, expected: &Stamp, revision: u64) -> Job {
        self.queue(path, p, expected, revision, None)
    }
    pub fn cancel_pending(&mut self) {
        self.epoch = Arc::new(());
    }
    pub fn info(&self, path: &Path, revision: u64) -> JobInfo {
        JobInfo {
            epoch: Arc::downgrade(&self.epoch),
            path: path.to_owned(),
            revision,
        }
    }
    pub fn queue(
        &self,
        path: &Path,
        p: &Project,
        expected: &Stamp,
        revision: u64,
        previous: Option<&super::history::Snapshot>,
    ) -> Job {
        Job {
            draft: self.draft.clone(),
            project: super::history::Snapshot::capture(p, previous),
            scratch: Default::default(),
            expected: expected.clone(),
            info: self.info(path, revision),
        }
    }
    pub fn current(&self, job: &JobInfo) -> bool {
        job.epoch.ptr_eq(&Arc::downgrade(&self.epoch))
    }
    #[cfg(test)]
    pub fn save(
        &mut self,
        path: &Path,
        p: &Project,
        expected: &Stamp,
    ) -> Result<(Stamp, ManagedPaths)> {
        self.save_with_generated(path, p, expected, &[])
    }
    pub fn save_edits(
        &mut self,
        path: &Path,
        project: &Project,
        expected: &Stamp,
        generated: &[tempfile::TempDir],
        dirty: bool,
    ) -> Result<(Stamp, ManagedPaths)> {
        // A manual save retires queued drafts even if acquiring the project
        // lock fails. Protect that revision before reporting the I/O error.
        let result = self.save_with_generated(path, project, expected, generated);
        match result {
            Err(error) if dirty && save_io_failure(&error) => Err(crate::session::emergency_copy(
                path,
                expected,
                project.clone(),
                &store::scratch_roots(generated),
                error,
            )),
            Ok(saved) => {
                crate::session::clear_emergency(path);
                Ok(saved)
            }
            other => other,
        }
    }
    pub fn save_with_generated(
        &mut self,
        path: &Path,
        p: &Project,
        expected: &Stamp,
        generated: &[tempfile::TempDir],
    ) -> Result<(Stamp, ManagedPaths)> {
        let scratch = store::scratch_roots(generated);
        self.epoch = Arc::new(());
        let mut state = self.draft.lock().unwrap_or_else(|e| e.into_inner());
        let _lock = project_lock(path)?;
        check_stamp(path, p, expected, &scratch)?;
        state.archive_foreign(path)?;
        let (saved, paths) = write_checked(path, p, expected, &scratch)?;
        // A cleanup failure cannot turn a committed save into a failed save.
        let _ = state.retire(path);
        Ok((saved, paths))
    }
    pub fn accept_reload(&mut self, path: &Path, expected: &Stamp) -> Result<()> {
        let mut state = self.draft.lock().unwrap_or_else(|e| e.into_inner());
        let _lock = project_lock(path)?;
        ensure!(
            expected.is_some() && stamp_matches(path, expected)?,
            "Project changed during reload. Reload again."
        );
        let mut observed = stamp(&draft_path(path))?;
        crate::progress::begin_commit()?;
        if observed == state.observed && state.retire(path)? {
            observed = None;
        }
        // Waiting jobs check their epoch under this same lock. Keep them valid
        // on failed reloads, when the previous document is still active.
        self.epoch = Arc::new(());
        *state = Draft {
            observed,
            ..Draft::default()
        };
        crate::session::clear_emergency(path);
        Ok(())
    }
    pub fn discard(&mut self, path: &Path) -> Result<()> {
        let mut state = self.draft.lock().unwrap_or_else(|e| e.into_inner());
        let _lock = project_lock(path)?;
        state.retire(path)?;
        self.epoch = Arc::new(());
        crate::session::clear_emergency(path);
        Ok(())
    }
}

impl Draft {
    // Opening a recovery copy never proves its author has stopped running.
    // Keep relative managed paths valid by archiving beside the manifest.
    fn archive_foreign(&mut self, path: &Path) -> Result<()> {
        use std::io::Write;
        if self.origin != Origin::PublishedHere
            && !self.archived
            && let Some(bytes) = &self.observed
        {
            let mut archive = tempfile::Builder::new()
                .prefix("recovery-")
                .suffix(".vcloth")
                .tempfile_in(
                    std::path::absolute(path)?
                        .parent()
                        .ok_or_else(|| anyhow::anyhow!("Missing project directory"))?,
                )?;
            archive.write_all(bytes)?;
            archive.as_file().sync_all()?;
            archive.keep()?;
            self.archived = true;
        }
        Ok(())
    }

    fn retire(&mut self, path: &Path) -> Result<bool> {
        if self.origin == Origin::Unclaimed || self.observed.is_none() {
            return Ok(false);
        }
        self.archive_foreign(path)?;
        // Check again after the archive flush. A different draft is never ours
        // to remove, even when we recovered the previous one.
        let file = draft_path(path);
        if !stamp_matches(&file, &self.observed)? {
            return Ok(false);
        }
        std::fs::remove_file(file)?;
        self.observed = None;
        self.origin = Origin::Unclaimed;
        Ok(true)
    }
}

impl Job {
    pub fn with_generated(mut self, generated: &[tempfile::TempDir]) -> Self {
        self.scratch = store::scratch_roots(generated);
        self
    }

    // Drop the snapshot and manifest on the worker before starting the next tab.
    pub fn complete(self) -> (JobInfo, Result<()>) {
        let result = self.run_with_fallback(|error| {
            if self.info.epoch.strong_count() > 0 {
                crate::session::emergency_copy(
                    &self.info.path,
                    &self.expected,
                    self.project.materialize(),
                    &self.scratch,
                    error,
                )
            } else {
                error
            }
        });
        (self.info, result)
    }

    #[cfg(test)]
    pub fn run(&self) -> Result<()> {
        self.run_with_fallback(std::convert::identity)
    }

    fn run_with_fallback(
        &self,
        fallback: impl FnOnce(anyhow::Error) -> anyhow::Error,
    ) -> Result<()> {
        let mut state = self.draft.lock().unwrap_or_else(|e| e.into_inner());
        // Discard and reload must retire queued jobs and clear recovery only
        // after an in-flight emergency write has finished publishing.
        self.write_draft(&mut state).map_err(fallback)
    }

    fn write_draft(&self, state: &mut Draft) -> Result<()> {
        let job = &self.info;
        if job.epoch.strong_count() == 0
            || state.latest.as_ref().is_some_and(|last| {
                last.epoch.ptr_eq(&job.epoch)
                    && (last.revision > job.revision
                        || (last.revision == job.revision && last.committed))
            })
        {
            return Ok(());
        }
        // Failed writes may publish a newer emergency copy. Block older jobs
        // from replacing it, but allow this revision to retry on reconnect.
        state.latest = Some(Attempt {
            epoch: job.epoch.clone(),
            revision: job.revision,
            committed: false,
        });
        let _lock = project_lock(&job.path)?;
        let project_path = std::path::absolute(&job.path)?;
        let path = draft_path(&project_path);
        let check_files = |state: &Draft| -> Result<()> {
            ensure!(
                stamp_matches(&project_path, &self.expected)?,
                "Project changed externally. Save to preserve a conflict copy."
            );
            ensure!(
                stamp_matches(&path, &state.observed)?,
                "Another session changed the draft. Save a project snapshot."
            );
            Ok(())
        };
        check_files(state)?;
        state.archive_foreign(&project_path)?;
        let mut tmp = {
            let mut snapshot = self.project.materialize();
            super::stage_snapshot(&project_path, &mut snapshot, false, &self.scratch)?;
            super::manifest_temp(&project_path, &snapshot)?
        };
        // Never claim another writer's draft if it replaces ours immediately
        // after the rename. Discard must only delete the bytes we published.
        let observed = Arc::new(std::fs::read(tmp.path())?);
        // Retry only the rename if a Windows reader temporarily locks the draft.
        let mut delays = [15, 40, 100].into_iter();
        loop {
            check_files(state)?;
            if job.epoch.strong_count() == 0 {
                return Ok(());
            }
            match tmp.persist(&path) {
                Ok(_) => break,
                Err(error) => {
                    if cfg!(windows)
                        && matches!(error.error.raw_os_error(), Some(5 | 32 | 33))
                        && let Some(ms) = delays.next()
                    {
                        tmp = error.file;
                        std::thread::sleep(std::time::Duration::from_millis(ms));
                        continue;
                    }
                    return Err(error.into());
                }
            }
        }
        state.observed = Some(observed);
        state.origin = Origin::PublishedHere;
        if let Some(last) = &mut state.latest {
            last.committed = true;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_manual_save_requires_emergency_recovery_after_retiring_jobs() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("project.vcloth");
        let mut session = Session::default();
        let mut project = Project::default();
        let (base, _) = session.save(&path, &project, &None)?;
        project.addon = !project.addon;
        let queued = session.job(&path, &project, &base, 1);
        let _lock = project_lock(&path)?;
        // The journal disables writes to the user's recovery folder in tests.
        let error = session
            .save_edits(&path, &project, &base, &[], true)
            .unwrap_err();
        assert!(save_io_failure(&error));
        assert!(!session.current(&queued.info));
        assert!(stamp_matches(&path, &base)?);
        let temp = tempfile::NamedTempFile::new_in(root.path())?;
        let collision = temp.persist_noclobber(&path).unwrap_err();
        assert!(save_io_failure(&anyhow::Error::new(collision)));
        assert!(!save_io_failure(&anyhow::anyhow!(
            "Project changed externally"
        )));
        Ok(())
    }

    #[test]
    fn linked_saves_keep_generated_assets_after_their_owners_close() -> Result<()> {
        use std::fs;
        for action in ["save", "draft", "copy", "conflict"] {
            let root = tempfile::tempdir()?;
            let path = root.path().join("linked.vcloth");
            let model = root.path().join("shirt.ydd");
            fs::write(&model, b"permanent")?;
            let mut project = Project {
                link_assets: true,
                ..Default::default()
            };
            let mut session = Session::default();
            let (base, _) = session.save(&path, &project, &None)?;
            let generated = [
                tempfile::tempdir_in(root.path())?,
                tempfile::tempdir_in(root.path())?,
            ];
            let mut textures = Vec::new();
            for (index, dir) in generated.iter().enumerate() {
                let nested = dir.path().join("converted");
                fs::create_dir(&nested)?;
                let file = nested.join("colour.ytd");
                fs::write(&file, [index as u8])?;
                textures.push(file.display().to_string());
            }
            project.items.push(crate::pack::Item {
                model: model.display().to_string(),
                textures,
                ..Default::default()
            });
            let output = match action {
                "save" => {
                    let (_, paths) =
                        session.save_with_generated(&path, &project, &base, &generated)?;
                    assert_eq!(paths.len(), 2);
                    path.clone()
                }
                "draft" => {
                    session
                        .job(&path, &project, &base, 1)
                        .with_generated(&generated)
                        .run()?;
                    draft_path(&path)
                }
                "copy" => {
                    let dest = root.path().join("copy.vcloth");
                    super::super::save_copy_with_generated(&dest, &path, project, &generated)?;
                    dest
                }
                "conflict" => {
                    fs::write(&path, b"external edit")?;
                    assert!(
                        session
                            .save_with_generated(&path, &project, &base, &generated)
                            .is_err()
                    );
                    assert_eq!(fs::read(&path)?, b"external edit");
                    fs::read_dir(root.path())?
                        .flatten()
                        .map(|entry| entry.path())
                        .find(|p| p.extension().is_some_and(|ext| ext == "vcloth") && p != &path)
                        .expect("conflict copy")
                }
                _ => unreachable!(),
            };
            drop(generated);
            let reopened = super::super::open(&output)?;
            assert!(reopened.link_assets);
            assert_eq!(Path::new(&reopened.items[0].model), model);
            assert_eq!(reopened.items[0].textures.len(), 2);
            for (index, texture) in reopened.items[0].textures.iter().enumerate() {
                assert_eq!(fs::read(texture)?, [index as u8], "{action}");
            }
        }
        Ok(())
    }

    #[test]
    fn emergency_writes_are_serialised_with_discard_and_reload() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("project.vcloth");
        std::fs::write(&path, b"{}")?;
        let base = stamp(&path)?;
        for reload in [false, true] {
            let mut session = Session::default();
            let job = session.job(&path, &Project::default(), &base, 1);
            let lock = project_lock(&path)?;
            let mut attempted = false;
            let result = job.run_with_fallback(|error| {
                assert!(matches!(
                    session.draft.try_lock(),
                    Err(std::sync::TryLockError::WouldBlock)
                ));
                attempted = true;
                error
            });
            assert!(result.is_err() && attempted);
            let retire = |session: &mut Session| {
                if reload {
                    session.accept_reload(&path, &base)
                } else {
                    session.discard(&path)
                }
            };
            assert!(retire(&mut session).is_err());
            assert!(session.current(&job.info));
            drop(lock);
            retire(&mut session)?;
            assert!(!session.current(&job.info));
            // A late job must skip both the draft and the emergency copy,
            // even when the next attempt would encounter a locked project.
            let _lock = project_lock(&path)?;
            job.run_with_fallback(|_| panic!("retired job attempted recovery"))?;
            assert!(!draft_path(&path).exists());
        }
        Ok(())
    }

    #[test]
    fn older_job_cannot_replace_emergency_copy_and_latest_can_retry() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("project.vcloth");
        let mut session = Session::default();
        let mut project = Project::default();
        let (base, _) = session.save(&path, &project, &None)?;
        let older = session.job(&path, &project, &base, 1);
        project.addon = true;
        let latest = session.job(&path, &project, &base, 2);
        let lock = project_lock(&path)?;
        let mut emergency = None;
        let result = latest.run_with_fallback(|error| {
            emergency = Some(latest.info.revision);
            error
        });
        assert!(result.is_err());
        older.run_with_fallback(|error| {
            emergency = Some(older.info.revision);
            error
        })?;
        assert_eq!(emergency, Some(2));
        drop(lock);
        older.run()?;
        assert!(!draft_path(&path).exists());
        latest.run()?;
        assert!(super::super::open(&draft_path(&path))?.addon);
        Ok(())
    }

    #[test]
    fn older_job_cannot_overwrite_a_newer_committed_draft() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("project.vcloth");
        let mut session = Session::default();
        let mut project = Project::default();
        let (base, _) = session.save(&path, &project, &None)?;
        let older = session.job(&path, &project, &base, 1);
        project.addon = true;
        session.job(&path, &project, &base, 2).run()?;
        let newest = stamp(&draft_path(&path))?;
        older.run()?;
        assert_eq!(stamp(&draft_path(&path))?, newest);
        assert!(super::super::open(&draft_path(&path))?.addon);
        // A new epoch can start its revision numbering again.
        session.cancel_pending();
        project.addon = false;
        session.job(&path, &project, &base, 1).run()?;
        assert!(!super::super::open(&draft_path(&path))?.addon);
        Ok(())
    }

    #[test]
    fn cancelling_drafts_preserves_previous_recovery_and_allows_resume() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("project.vcloth");
        let mut session = Session::default();
        let mut project = Project::default();
        let (base, _) = session.save(&path, &project, &None)?;
        session.job(&path, &project, &base, 1).run()?;
        let draft = draft_path(&path);
        let prior = stamp(&draft)?;
        project.female = !project.female;
        let queued = session.job(&path, &project, &base, 2);
        session.cancel_pending();
        assert!(!session.current(&queued.info));
        queued.run()?;
        assert_eq!(stamp(&draft)?, prior);
        session.job(&path, &project, &base, 3).run()?;
        assert_eq!(super::super::open(&draft)?.female, project.female);
        session.discard(&path)?;
        assert!(!draft.exists());
        Ok(())
    }

    #[test]
    fn reload_rechecks_manifest_and_retires_old_jobs_only_on_success() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("test.vcloth");
        let draft = draft_path(&path);
        std::fs::write(&path, b"{} ")?;
        std::fs::write(&draft, b"local")?;
        let mut session = Session::opened(stamp(&draft)?, true);
        let expected = stamp(&path)?;
        let job = session.job(&path, &Project::default(), &expected, 1);
        std::fs::write(&path, b" {}")?;
        assert!(session.accept_reload(&path, &expected).is_err());
        assert!(session.current(&job.info));
        assert_eq!(std::fs::read(&draft)?, b"local");
        session.accept_reload(&path, &stamp(&path)?)?;
        assert!(!session.current(&job.info));
        job.run()?;
        assert!(!draft.exists());
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn autosave_survives_a_temporary_rename_lock() -> Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("test.vcloth");
        let draft = draft_path(&path);
        std::fs::write(&path, b"{}")?;
        std::fs::write(&draft, b"previous")?;
        let session = Session::opened(stamp(&draft)?, true);
        let job = session.job(&path, &Project::default(), &stamp(&path)?, 1);
        let reader = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(3)
            .open(&draft)?;
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(35));
            drop(reader);
        });
        let result = job.run();
        release.join().unwrap();
        result?;
        assert_ne!(std::fs::read(&draft)?, b"previous");
        Ok(())
    }

    #[test]
    fn reload_preserves_foreign_draft_through_next_autosave() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("test.vcloth");
        let draft = draft_path(&path);
        std::fs::write(&path, b"{}")?;
        std::fs::write(&draft, b"local")?;
        let mut session = Session::opened(stamp(&draft)?, true);
        std::fs::write(&draft, b"other")?;
        let expected = stamp(&path)?;
        session.accept_reload(&path, &expected)?;
        assert_eq!(std::fs::read(&draft)?, b"other");
        session
            .job(&path, &Project::default(), &expected, 2)
            .run()?;
        let archive = std::fs::read_dir(dir.path())?
            .flatten()
            .find(|f| f.file_name().to_string_lossy().starts_with("recovery-"))
            .unwrap();
        assert_eq!(std::fs::read(archive.path())?, b"other");
        Ok(())
    }
    #[test]
    fn queued_jobs_share_the_original_manifest_and_detect_equal_length_edits() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("project.vcloth");
        std::fs::write(&path, b"{} ")?;
        let original = stamp(&path)?;
        let session = Session::default();
        let job = session.job(&path, &Project::default(), &original, 1);
        assert!(Arc::ptr_eq(
            original.as_ref().unwrap(),
            job.expected.as_ref().unwrap()
        ));
        assert_eq!(original, stamp(&path)?);
        std::fs::write(&path, b"[] ")?;
        let (info, result) = job.complete();
        assert!(result.is_err());
        assert_eq!(Arc::strong_count(original.as_ref().unwrap()), 1);
        assert!(session.current(&info));
        assert_eq!(info.path, path);
        assert_eq!(info.revision, 1);
        assert!(!draft_path(&path).exists());
        Ok(())
    }

    #[test]
    fn stale_jobs_and_other_sessions_cannot_clobber_recovery() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("project.vcloth");
        let mut session = Session::default();
        let mut p = Project::default();
        let (base, _) = session.save(&path, &p, &None)?;
        p.addon = true;
        let stale = session.job(&path, &p, &base, 1);
        stale.run()?;
        let draft = draft_path(&path);
        assert!(super::super::open(&draft)?.addon);
        let second = Session::default();
        assert!(
            second
                .job(&path, &Project::default(), &base, 1)
                .run()
                .is_err()
        );
        session.discard(&path)?;
        stale.run()?;
        assert!(!draft.exists());
        let late = session.job(&path, &p, &base, 2);
        late.run()?;
        session.save(&path, &p, &base)?;
        late.run()?;
        assert!(!draft.exists());
        assert!(!session.current(&late.info));
        let next = stamp(&path)?;
        session.job(&path, &p, &next, 3).run()?;
        let mut other = Session::opened(stamp(&draft)?, true);
        other.job(&path, &Project::default(), &next, 1).run()?;
        session.discard(&path)?;
        assert!(!super::super::open(&draft)?.addon);
        other.discard(&path)?;
        assert!(!draft.exists());
        Ok(())
    }
    #[test]
    fn accepting_another_editors_draft_does_not_claim_its_only_copy() -> Result<()> {
        for action in ["discard", "reload", "save", "autosave"] {
            let dir = tempfile::tempdir()?;
            let path = dir.path().join("shared.vcloth");
            let draft = draft_path(&path);
            let mut first = Session::default();
            let mut project = Project::default();
            let (base, _) = first.save(&path, &project, &None)?;
            project.addon = true;
            first.job(&path, &project, &base, 1).run()?;
            let original = stamp(&draft)?;
            let mut second = Session::opened(original.clone(), true);
            project.female = !project.female;
            match action {
                "discard" => second.discard(&path)?,
                "reload" => second.accept_reload(&path, &base)?,
                "save" => {
                    second.save(&path, &project, &base)?;
                }
                "autosave" => {
                    second.job(&path, &project, &base, 1).run()?;
                    assert_ne!(stamp(&draft)?, original);
                    second.discard(&path)?;
                }
                _ => unreachable!(),
            }
            assert!(!draft.exists());
            let archives = std::fs::read_dir(dir.path())?
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().starts_with("recovery-"))
                .collect::<Vec<_>>();
            assert_eq!(archives.len(), 1, "{action}");
            let file = archives[0].path();
            assert_eq!(stamp(&file)?, original, "{action}");
            assert!(super::super::open(&file)?.addon);
        }
        Ok(())
    }

    #[test]
    fn discard_does_not_remove_a_newer_draft_or_archive_our_own() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("shared.vcloth");
        let draft = draft_path(&path);
        let mut author = Session::default();
        let mut project = Project::default();
        let (base, _) = author.save(&path, &project, &None)?;
        author.job(&path, &project, &base, 1).run()?;
        let mut reader = Session::opened(stamp(&draft)?, true);
        project.addon = true;
        author.job(&path, &project, &base, 2).run()?;
        let newest = stamp(&draft)?;
        reader.discard(&path)?;
        assert_eq!(stamp(&draft)?, newest);
        author.discard(&path)?;
        assert!(!draft.exists());
        for entry in std::fs::read_dir(dir.path())?.flatten() {
            if entry.file_name().to_string_lossy().starts_with("recovery-") {
                assert_ne!(stamp(&entry.path())?, newest);
            }
        }
        Ok(())
    }

    #[test]
    fn declined_recovery_survives_autosave_and_explicit_save() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("project.vcloth");
        let mut first = Session::default();
        let p = Project::default();
        let (base, _) = first.save(&path, &p, &None)?;
        first
            .job(
                &path,
                &Project {
                    addon: true,
                    ..Default::default()
                },
                &base,
                1,
            )
            .run()?;
        let mut second = Session::opened(stamp(&draft_path(&path))?, false);
        second.job(&path, &p, &base, 1).run()?;
        second.save(&path, &p, &base)?;
        let archives: Vec<_> = std::fs::read_dir(root.path())?
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("recovery-"))
            .collect();
        assert_eq!(archives.len(), 1);
        assert!(super::super::open(&archives[0].path())?.addon);
        Ok(())
    }
    #[test]
    fn locked_draft_can_be_retried() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("work.vcloth");
        let session = Session::default();
        let job = session.job(&path, &Project::default(), &None, 1);
        let lock = project_lock(&path)?;
        assert!(job.run().is_err());
        drop(lock);
        job.run()?;
        assert!(draft_path(&path).exists());
        Ok(())
    }
}
