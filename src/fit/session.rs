//! Phase 3 & 4 tab-bound Fit to Body session state, undo/redo history (32 entries),
//! background solve orchestration, A/B scratch reload, and project-copy export.

use super::{
    batch::{BatchReport, PublishedItem, cached_pair, review_staged_files, run_batch},
    bvh::NUM_REGIONS,
    export::export_checked_ydd,
    pipeline::{FitReport, PairMap, fit_legacy_mesh},
    quality::Verdict,
    solve::{BodyPair, Settings},
};
use crate::{outfit::digest, pack::Item, preview::legacy_mesh::inspect};
use anyhow::{Context, Result, ensure};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
};
use tempfile::TempDir;

const MAX_HISTORY: usize = 32;

struct FitInputs {
    garment: Option<PathBuf>,
    source: PathBuf,
    target: PathBuf,
    map: Option<PathBuf>,
    settings: Settings,
}

#[derive(serde::Serialize)]
pub(crate) struct BodyHashes {
    source: String,
    target: String,
    map: Option<String>,
}

impl FitInputs {
    fn matches(&self, session: &FitSession) -> bool {
        self.garment == session.garment_path
            && Some(&self.source) == session.source_body.as_ref()
            && Some(&self.target) == session.target_body.as_ref()
            && self.map == session.map_path
            && self.settings == session.settings
    }

    fn prepare_pair(&self) -> Result<(Arc<BodyPair>, BodyHashes)> {
        crate::progress::checkpoint()?;
        crate::progress::report(format_args!("Checking source and target bodies…"));
        let source = inspect(&self.source)
            .with_context(|| format!("Source body {}", self.source.display()))?;
        let target = inspect(&self.target)
            .with_context(|| format!("Target body {}", self.target.display()))?;
        let hashes = BodyHashes {
            source: source.sha256.clone(),
            target: target.sha256.clone(),
            map: self.map.as_deref().map(digest).transpose()?,
        };
        let map = if let Some(path) = &self.map {
            let finest = source
                .parts
                .iter()
                .map(|p| p.key.lod)
                .min()
                .context("Body YDD has no geometry parts")?;
            let vertices = source
                .parts
                .iter()
                .filter(|p| p.key.lod == finest)
                .map(|p| p.positions.len())
                .sum();
            Some(PairMap::load_and_validate(
                path,
                &hashes.source,
                &hashes.target,
                vertices,
            )?)
        } else {
            None
        };
        let pair = cached_pair(&[source], &[target], map.as_ref(), self.settings.ref_height)?;
        Ok((pair, hashes))
    }

    fn verify_bodies(&self, hashes: &BodyHashes) -> Result<()> {
        ensure!(
            digest(&self.source)? == hashes.source
                && digest(&self.target)? == hashes.target
                && self.map.as_deref().map(digest).transpose()? == hashes.map,
            "Body or PairMap changed. Run Fit again."
        );
        Ok(())
    }
}

struct ValidatedFit {
    inputs: FitInputs,
    bodies: BodyHashes,
    output_sha256: String,
}

impl ValidatedFit {
    fn verify(&self, report: &FitReport, output: &Path) -> Result<()> {
        self.inputs.verify_bodies(&self.bodies)?;
        let garment = self.inputs.garment.as_deref().context("Missing garment")?;
        ensure!(
            digest(garment)? == report.garment_sha256 && digest(output)? == self.output_sha256,
            "Garment or fitted output changed. Run Fit again."
        );
        Ok(())
    }
}

pub(crate) struct FitJobResult {
    pub(crate) generation: u64,
    outcome: Result<(FitReport, TempDir, PathBuf, ValidatedFit)>,
}

pub(crate) struct FitSession {
    pub(crate) open: bool,
    pub(crate) advanced: bool,
    pub(crate) garment_path: Option<PathBuf>,
    project_path: Option<PathBuf>,
    item_index: Option<usize>,
    validated: Option<ValidatedFit>,
    pub(crate) source_body: Option<PathBuf>,
    pub(crate) target_body: Option<PathBuf>,
    pub(crate) map_path: Option<PathBuf>,
    pub(crate) settings: Settings,
    undo_stack: Vec<Settings>,
    redo_stack: Vec<Settings>,
    pub(crate) show_after: bool,
    pub(crate) warning_acknowledged_digest: Option<String>,
    pub(crate) generation: u64,
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) running: bool,
    pub(crate) poll_timer: std::sync::Weak<()>,
    pub(crate) receiver: Option<Receiver<FitJobResult>>,
    pub(crate) scratch_dir: Option<TempDir>,
    pub(crate) scratch_ydd: Option<PathBuf>,
    pub(crate) last_report: Option<FitReport>,
    pub(crate) last_error: Option<String>,
    pub(crate) saved_reduce_clipping: Option<bool>,
}

impl Default for FitSession {
    fn default() -> Self {
        Self {
            open: false,
            advanced: false,
            garment_path: None,
            project_path: None,
            item_index: None,
            validated: None,
            source_body: None,
            target_body: None,
            map_path: None,
            settings: Settings::default(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            show_after: false,
            warning_acknowledged_digest: None,
            generation: 0,
            cancel: Arc::new(AtomicBool::new(false)),
            running: false,
            poll_timer: Default::default(),
            receiver: None,
            scratch_dir: None,
            scratch_ydd: None,
            last_report: None,
            last_error: None,
            saved_reduce_clipping: None,
        }
    }
}

impl FitSession {
    pub(crate) fn sync_selection(
        &mut self,
        project: Option<&Path>,
        index: usize,
        garment: Option<&Path>,
    ) {
        if self.project_path.as_deref() != project
            || self.item_index != Some(index)
            || self.garment_path.as_deref() != garment
        {
            self.invalidate_export();
            self.project_path = project.map(Path::to_owned);
            self.item_index = Some(index);
            self.garment_path = garment.map(Path::to_owned);
        }
    }

    fn inputs(&self) -> Result<FitInputs> {
        ensure!(
            self.settings.active_regions.iter().any(|&enabled| enabled),
            "Choose at least one body region in Advanced."
        );
        Ok(FitInputs {
            garment: self.garment_path.clone(),
            source: self
                .source_body
                .clone()
                .context("Select a Source body YDD first")?,
            target: self
                .target_body
                .clone()
                .context("Select a Target body YDD first")?,
            map: self.map_path.clone(),
            settings: self.settings.clone(),
        })
    }

    pub(crate) fn push_history(&mut self) {
        if self.undo_stack.len() >= MAX_HISTORY {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.settings.clone());
        self.redo_stack.clear();
        self.invalidate_export();
    }

    pub(crate) fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub(crate) fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub(crate) fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo_stack.pop() {
            self.redo_stack.push(self.settings.clone());
            self.settings = prev;
            self.invalidate_export();
            true
        } else {
            false
        }
    }

    pub(crate) fn redo(&mut self) -> bool {
        if let Some(next) = self.redo_stack.pop() {
            self.undo_stack.push(self.settings.clone());
            self.settings = next;
            self.invalidate_export();
            true
        } else {
            false
        }
    }

    pub(crate) fn reset(&mut self) {
        self.cancel_job();
        self.settings = Settings::default();
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    pub(crate) fn invalidate_export(&mut self) {
        self.cancel_job();
    }

    pub(crate) fn cancel_job(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.cancel.store(true, Ordering::Release);
        self.running = false;
        self.poll_timer = Default::default();
        self.receiver = None;
        self.validated = None;
        self.show_after = false;
        self.scratch_ydd = None;
        self.scratch_dir = None;
        self.last_report = None;
        self.last_error = None;
        self.warning_acknowledged_digest = None;
    }

    pub(crate) fn set_strength(&mut self, strength: f64) {
        let clamped = strength.clamp(0.0, 1.0);
        if (self.settings.strength - clamped).abs() > 1e-6 {
            self.push_history();
            self.settings.strength = clamped;
        }
    }

    pub(crate) fn set_clearance_mm(&mut self, clearance_mm: f64) {
        let clamped = clearance_mm.clamp(0.0, 10.0);
        if (self.settings.clearance_mm - clamped).abs() > 1e-6 {
            self.push_history();
            self.settings.clearance_mm = clamped;
        }
    }

    pub(crate) fn toggle_region(&mut self, region: usize) {
        if region < NUM_REGIONS {
            self.push_history();
            self.settings.active_regions[region] = !self.settings.active_regions[region];
        }
    }

    fn current_result(&self) -> Option<(&ValidatedFit, &FitReport, &Path)> {
        let validated = self.validated.as_ref()?;
        if self.running || self.last_error.is_some() || !validated.inputs.matches(self) {
            return None;
        }
        Some((
            validated,
            self.last_report.as_ref()?,
            self.scratch_ydd.as_deref()?,
        ))
    }

    pub(crate) fn can_export_now(&self) -> bool {
        let Some((validated, report, _)) = self.current_result() else {
            return false;
        };
        match report.verdict {
            Verdict::Ready => true,
            Verdict::Review => {
                self.warning_acknowledged_digest.as_ref() == Some(&validated.output_sha256)
            }
            Verdict::Blocked => false,
        }
    }

    pub(crate) fn acknowledge_warnings(&mut self) -> Result<()> {
        let (validated, report, output) = self
            .current_result()
            .context("Run Fit again before review")?;
        ensure!(report.verdict == Verdict::Review, "No warnings to review");
        validated.verify(report, output)?;
        self.warning_acknowledged_digest = Some(validated.output_sha256.clone());
        Ok(())
    }

    /// Launch a background fit job on a worker thread, cancelling any previous generation (§7).
    pub(crate) fn start_fit(&mut self) -> Result<()> {
        // Even a preflight failure must retire the previous result.
        self.cancel_job();
        let inputs = self.inputs()?;
        let garment = inputs
            .garment
            .clone()
            .context("Select a garment YDD first")?;
        let generation = self.generation;
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = cancel.clone();
        let (tx, rx) = mpsc::channel();

        std::thread::Builder::new().spawn(move || {
            let outcome = (|| {
                let (pair, bodies) = inputs.prepare_pair()?;
                ensure!(!cancel.load(Ordering::Acquire), "Fit cancelled");
                let mesh = inspect(&garment)
                    .with_context(|| format!("Garment {}", garment.display()))?;
                let candidate = fit_legacy_mesh(&mesh, &pair, &inputs.settings, 4000, &cancel)?;
                if candidate.report.verdict == Verdict::Blocked {
                    anyhow::bail!("Fit blocked: {}", candidate.report.warnings.join("; "));
                }
                ensure!(!cancel.load(Ordering::Acquire), "Fit cancelled");
                let scratch = tempfile::tempdir()?;
                let staged = scratch.path().join(format!("fitted-gen-{generation}.ydd"));
                let report = export_checked_ydd(
                    &mesh,
                    &candidate,
                    &inputs.settings,
                    Some(&garment),
                    &staged,
                )?;
                ensure!(
                    report.verdict != Verdict::Blocked,
                    "Fit blocked: {}",
                    report.warnings.join("; ")
                );
                let validated = ValidatedFit {
                    inputs,
                    bodies,
                    output_sha256: digest(&staged)?,
                };
                Ok((report, scratch, staged, validated))
            })();
            let _ = tx.send(FitJobResult {
                generation,
                outcome,
            });
        })?;
        self.receiver = Some(rx);
        self.running = true;
        Ok(())
    }

    /// Poll for background completion, discarding stale generations (§7).
    pub(crate) fn poll_completion(&mut self) -> bool {
        let Some(rx) = &self.receiver else {
            return false;
        };
        let res = match rx.try_recv() {
            Ok(res) => res,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => {
                self.cancel_job();
                self.last_error = Some("Fit worker stopped before finishing".into());
                return true;
            }
        };
        self.receiver = None;
        self.running = false;
        if res.generation != self.generation || self.cancel.load(Ordering::Acquire) {
            self.cancel_job();
            return false;
        }
        match res.outcome {
            Ok((report, scratch, staged, validated)) => {
                if !validated.inputs.matches(self) {
                    self.cancel_job();
                    return false;
                }
                if let Err(error) = validated.verify(&report, &staged) {
                    self.cancel_job();
                    self.last_error = Some(format!("{error:#}"));
                    return true;
                }
                self.validated = Some(validated);
                self.last_report = Some(report);
                self.scratch_dir = Some(scratch);
                self.scratch_ydd = Some(staged);
                self.show_after = true;
                self.last_error = None;
            }
            Err(e) => {
                self.cancel_job();
                self.last_error = Some(format!("{e:#}"));
            }
        }
        true
    }

    /// Export the currently validated scratch YDD to an unused destination path (§7, §8).
    pub(crate) fn export_standalone(&self, destination: &Path) -> Result<()> {
        ensure!(
            self.can_export_now(),
            "Run Fit and acknowledge any warnings before exporting"
        );
        ensure!(
            destination.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("ydd")),
            "Choose a new file with the .ydd extension."
        );
        ensure!(
            !destination.try_exists()?,
            "Choose a new unused .ydd destination"
        );
        let (validated, report, staged) = self
            .current_result()
            .context("No validated fitted scratch file")?;
        if let Some(src) = self.garment_path.as_deref()
            && src.try_exists()?
            && same_file::is_same_file(src, destination).unwrap_or(false)
        {
            anyhow::bail!("Destination aliases the original garment file");
        }
        let parent = destination
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        std::io::copy(&mut std::fs::File::open(staged)?, &mut temp)?;
        // Check the actual bytes being published, including changes during the copy.
        validated.verify(report, temp.path())?;
        temp.persist_noclobber(destination)
            .map_err(|e| anyhow::anyhow!("Failed to save YDD without clobbering: {}", e.error))?;
        Ok(())
    }

    /// Phase 4: Fit an entire `Item` (`model` + all `alternates`) atomically into a
    /// caller-owned scratch directory, returning the updated `Item` clone for `project::save_copy`.
    pub(crate) fn fit_item_for_project_copy(
        &self,
        item: &Item,
        stage_dir: &Path,
        review_file: impl FnMut(usize, &Path, &FitReport) -> bool,
    ) -> Result<Item> {
        let inputs = self.inputs()?;
        let (pair, bodies) = inputs.prepare_pair()?;
        let cancel = AtomicBool::new(false);

        let mut updated = item.clone();
        let mut reports = Vec::new();
        std::fs::create_dir_all(stage_dir)?;
        let stage = tempfile::tempdir_in(stage_dir)?;
        for (i, path_str) in std::iter::once(&mut updated.model)
            .chain(updated.alternates.iter_mut())
            .enumerate()
        {
            let src = Path::new(path_str.as_str());
            let name = src
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("garment.ydd");
            let out_dir = stage.path().join(format!("part-{i}"));
            std::fs::create_dir_all(&out_dir)?;
            let dest = out_dir.join(name);
            crate::progress::checkpoint()?;
            crate::progress::report(format_args!("Fitting {name}"));
            let mesh = inspect(src).with_context(|| format!("Garment {name}"))?;
            let cand = fit_legacy_mesh(&mesh, &pair, &self.settings, 4000, &cancel)?;
            ensure!(
                cand.report.verdict != Verdict::Blocked,
                "Blocked on {name}: {}",
                cand.report.warnings.join("; ")
            );
            let report = export_checked_ydd(&mesh, &cand, &self.settings, Some(src), &dest)?;
            ensure!(
                report.verdict != Verdict::Blocked,
                "Blocked on {name}: {}",
                report.warnings.join("; ")
            );
            reports.push(report);
            *path_str = dest
                .to_str()
                .context("Expected UTF-8 staged path")?
                .to_owned();
        }
        let staged = std::iter::once(&updated.model).chain(&updated.alternates);
        ensure!(
            review_staged_files(staged, &reports, review_file)?,
            "Project copy stopped. Fit warnings require acknowledgement."
        );
        inputs.verify_bodies(&bodies)?;
        verify_garments(item, &reports)?;
        // The caller now owns this complete item under its scratch directory.
        let _ = stage.keep();
        Ok(updated)
    }

    pub(crate) fn fit_batch_for_project_copy(
        &self,
        items: &[(usize, &Item)],
        stage_dir: &Path,
        review_file: impl FnMut(usize, usize, &Path, &FitReport) -> bool,
    ) -> Result<(BatchReport, Vec<PublishedItem>)> {
        let (report, published, _) = self.stage_batch(items, stage_dir, 2000, review_file)?;
        report.require_complete(published.len())?;
        Ok((report, published))
    }

    /// Scratch files only. Check completeness and any review decisions before publication.
    pub(crate) fn stage_batch(
        &self,
        items: &[(usize, &Item)],
        stage_dir: &Path,
        samples: usize,
        review_file: impl FnMut(usize, usize, &Path, &FitReport) -> bool,
    ) -> Result<(BatchReport, Vec<PublishedItem>, BodyHashes)> {
        let inputs = self.inputs()?;
        let (pair, bodies) = inputs.prepare_pair()?;
        let (report, published) = run_batch(
            items,
            &pair,
            &self.settings,
            stage_dir,
            samples,
            review_file,
            &AtomicBool::new(false),
        )?;
        inputs.verify_bodies(&bodies)?;
        for ((_, item), outcome) in items.iter().zip(&report.items) {
            if !outcome.staged_files.is_empty() {
                verify_garments(item, &outcome.reports)?;
            }
        }
        Ok((report, published, bodies))
    }
}

fn verify_garments(item: &Item, reports: &[FitReport]) -> Result<()> {
    ensure!(
        reports.len() == item.alternates.len() + 1,
        "Incomplete garment fit"
    );
    for (path, report) in std::iter::once(&item.model)
        .chain(&item.alternates)
        .zip(reports)
    {
        ensure!(
            digest(Path::new(path))? == report.garment_sha256,
            "Garment changed. Run Fit again."
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        fit::{
            batch::BatchStatus,
            pipeline::{ALGO_VERSION, PAIR_MAP_VERSION},
        },
        preview::legacy_mesh::synth::{SynthOptions, build_synthetic_ydd},
    };
    use std::{fs, time::Duration};

    fn garment(dir: &Path, name: &str, z: f32) -> Item {
        let path = dir.join(name);
        let positions = vec![[0.1, 0.1, z], [0.4, 0.1, z], [0.1, 0.4, z]];
        let lod = (0, positions, vec![[0.0, 0.0, 1.0]; 3], vec![[0, 1, 2]], 1);
        fs::write(&path, build_synthetic_ydd(&[lod], SynthOptions::default())).unwrap();
        Item {
            model: path.to_str().unwrap().to_owned(),
            ..Default::default()
        }
    }

    // The finest body LOD is 1. Counting LOD 0 or all levels breaks this map.
    fn fixture(dir: &Path) -> (FitSession, Item, PairMap) {
        let source = dir.join("source.ydd");
        let target = dir.join("target.ydd");
        let map_path = dir.join("map.json");
        let lod = |level| {
            (
                level,
                vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                vec![[0.0, 0.0, 1.0]; 3],
                vec![[0, 1, 2]],
                1,
            )
        };
        let body = build_synthetic_ydd(&[lod(1), lod(3)], SynthOptions::default());
        fs::write(&source, &body).unwrap();
        fs::write(&target, &body).unwrap();
        let map = PairMap {
            version: PAIR_MAP_VERSION,
            algo_version: ALGO_VERSION,
            source_hash: digest(&source).unwrap(),
            target_hash: digest(&target).unwrap(),
            anchors: vec![(0, [1., 0., 0.]), (0, [0., 1., 0.]), (0, [0., 0., 1.])],
        };
        map.save(&map_path).unwrap();
        let item = garment(dir, "ready.ydd", 0.01);
        let mut session = FitSession {
            source_body: Some(source),
            target_body: Some(target),
            map_path: Some(map_path),
            settings: Settings {
                strength: 0.0,
                ..Default::default()
            },
            ..Default::default()
        };
        session.sync_selection(None, 0, Some(Path::new(&item.model)));
        (session, item, map)
    }

    // Hold delivery until the test has made its edit, without sleep-based races.
    fn queue_result(session: &mut FitSession) {
        session.start_fit().unwrap();
        let result = session
            .receiver
            .take()
            .unwrap()
            .recv_timeout(Duration::from_secs(30))
            .unwrap();
        let (tx, rx) = mpsc::channel();
        tx.send(result).unwrap();
        session.receiver = Some(rx);
    }

    fn fit_ready(session: &mut FitSession) {
        queue_result(session);
        assert!(session.poll_completion());
        assert!(
            session.can_export_now(),
            "{:?} {:?}",
            session.last_error,
            session.last_report
        );
        assert_eq!(
            session.last_report.as_ref().unwrap().correspondence_mode,
            "mapped"
        );
    }

    #[test]
    fn malformed_body_reports_role_filename_and_cause_and_can_be_retried() {
        let dir = tempfile::tempdir().unwrap();
        let (mut session, _, _) = fixture(dir.path());
        let target = session.target_body.clone().unwrap();
        let bytes = fs::read(&target).unwrap();
        fs::write(&target, b"bad").unwrap();
        queue_result(&mut session);
        assert!(session.poll_completion());
        let error = session.last_error.as_deref().unwrap();
        for part in ["Target body", "target.ydd", "Truncated YDD header"] {
            assert!(error.contains(part), "{error}");
        }
        fs::write(&target, bytes).unwrap();
        session.settings.active_regions.fill(false);
        assert!(session.start_fit().is_err() && !session.running);
        session.settings.active_regions.fill(true);
        fit_ready(&mut session);
        let wrong = dir.path().join("copy.ytd");
        assert!(session.export_standalone(&wrong).is_err() && !wrong.exists());
        session.export_standalone(&dir.path().join("copy.YDD")).unwrap();
    }

    #[test]
    fn selection_edits_and_failed_or_cancelled_reruns_retire_ready_output() {
        let dir = tempfile::tempdir().unwrap();
        let (mut session, item, _) = fixture(dir.path());
        fit_ready(&mut session);
        session
            .export_standalone(&dir.path().join("copy.ydd"))
            .unwrap();
        session.set_strength(0.5);
        assert!(!session.can_export_now() && session.scratch_ydd.is_none());
        assert!(session.undo());
        assert!(!session.can_export_now());
        fit_ready(&mut session);
        session.sync_selection(None, 1, Some(Path::new(&item.model)));
        assert!(!session.can_export_now() && session.last_report.is_none());
        fit_ready(&mut session);
        session.sync_selection(None, 1, Some(Path::new("other.ydd")));
        assert!(
            session
                .export_standalone(&dir.path().join("stale.ydd"))
                .is_err()
        );
        session.sync_selection(None, 0, Some(Path::new(&item.model)));
        fit_ready(&mut session);
        queue_result(&mut session);
        session.cancel_job();
        assert!(!session.poll_completion() && !session.can_export_now());
        fit_ready(&mut session);
        let target = session.target_body.take();
        assert!(session.start_fit().is_err());
        session.target_body = target;
        assert!(!session.can_export_now());
        fit_ready(&mut session);
        fs::write(&item.model, b"corrupt").unwrap();
        queue_result(&mut session);
        assert!(session.poll_completion() && session.last_error.is_some());
        assert!(!session.can_export_now() && session.scratch_ydd.is_none());
    }

    #[test]
    fn queued_results_and_final_export_check_current_settings_and_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let (mut session, _, _) = fixture(dir.path());
        queue_result(&mut session);
        session.settings.pinned_vertices.push(0);
        assert!(!session.poll_completion() && !session.can_export_now());
        session.settings.pinned_vertices.clear();
        queue_result(&mut session);
        let worker = session.cancel.clone();
        session.toggle_region(0);
        assert!(worker.load(Ordering::Acquire) && !session.running);
        assert!(!session.poll_completion());
        assert!(session.undo());
        queue_result(&mut session);
        let source = session.source_body.clone().unwrap();
        let bytes = fs::read(&source).unwrap();
        fs::write(&source, b"changed in flight").unwrap();
        assert!(session.poll_completion() && session.last_error.is_some());
        assert!(!session.can_export_now());
        fs::write(&source, bytes).unwrap();
        fit_ready(&mut session);
        session.settings.enhanced_contact = true;
        assert!(!session.can_export_now());
        session.settings.enhanced_contact = false;
        let dest = dir.path().join("stale.ydd");
        for path in [
            &session.garment_path,
            &session.source_body,
            &session.target_body,
            &session.map_path,
            &session.scratch_ydd,
        ] {
            let path = path.as_ref().unwrap();
            let bytes = fs::read(path).unwrap();
            fs::write(path, b"changed after fit").unwrap();
            assert!(session.export_standalone(&dest).is_err() && !dest.exists());
            fs::write(path, bytes).unwrap();
        }
    }

    #[test]
    fn changed_anchors_and_height_do_not_reuse_cached_pair_or_bypass_map_validation() {
        let dir = tempfile::tempdir().unwrap();
        let (session, item, mut map) = fixture(dir.path());
        let mut inputs = session.inputs().unwrap();
        let (pair, _) = inputs.prepare_pair().unwrap();
        let (same, _) = inputs.prepare_pair().unwrap();
        assert!(Arc::ptr_eq(&pair, &same));
        inputs.settings.ref_height += 0.1;
        let (different, _) = inputs.prepare_pair().unwrap();
        assert!(!Arc::ptr_eq(&pair, &different));
        map.anchors[0].1 = [0.999, 0.001, 0.0];
        map.save(session.map_path.as_ref().unwrap()).unwrap();
        let (changed, _) = session.inputs().unwrap().prepare_pair().unwrap();
        assert_ne!(pair.proxy.positions[0], changed.proxy.positions[0]);
        map.anchors[0].0 = 99;
        map.save(session.map_path.as_ref().unwrap()).unwrap();
        assert!(
            session
                .fit_item_for_project_copy(&item, &dir.path().join("single"), |_, _, _| true)
                .is_err()
        );
        assert!(
            session
                .fit_batch_for_project_copy(
                    &[(0, &item)],
                    &dir.path().join("batch"),
                    |_, _, _, _| true
                )
                .is_err()
        );
    }

    #[test]
    fn warning_approval_is_local_to_each_output_including_alternates_and_batch_items() {
        let dir = tempfile::tempdir().unwrap();
        let (mut session, ready, _) = fixture(dir.path());
        let mut review = garment(dir.path(), "review.ydd", 0.);
        review
            .alternates
            .push(garment(dir.path(), "alternate.ydd", 0.).model);
        session.sync_selection(None, 1, Some(Path::new(&review.model)));
        queue_result(&mut session);
        assert!(session.poll_completion());
        assert!(!session.can_export_now());
        session.warning_acknowledged_digest = Some("another output".into());
        assert!(!session.can_export_now());
        session.acknowledge_warnings().unwrap();
        assert!(session.can_export_now());
        let mut seen = Vec::new();
        let result = session.fit_item_for_project_copy(
            &review,
            &dir.path().join("single"),
            |part, _, report| {
                assert_eq!(report.correspondence_mode, "mapped");
                seen.push(part);
                part == 0
            },
        );
        assert!(result.is_err());
        assert_eq!(seen, [0, 1]);
        assert_eq!(fs::read_dir(dir.path().join("single")).unwrap().count(), 0);
        let result = session.fit_item_for_project_copy(
            &review,
            &dir.path().join("changed"),
            |_, output, _| {
                fs::write(output, b"changed during review").unwrap();
                true
            },
        );
        assert!(result.is_err());
        let items = [(0, &ready), (1, &review), (2, &review)];
        let mut seen = Vec::new();
        let result = session.fit_batch_for_project_copy(
            &items,
            &dir.path().join("batch"),
            |idx, part, _, report| {
                assert_eq!(report.correspondence_mode, "mapped");
                seen.push((idx, part));
                idx == 1
            },
        );
        assert!(result.is_err());
        assert_eq!(seen, [(1, 0), (1, 1), (2, 0)]);
        assert!(!dir.path().join("batch/item-2").exists());
        let (report, published) = session
            .fit_batch_for_project_copy(&items, &dir.path().join("approved"), |_, _, _, _| true)
            .unwrap();
        assert_eq!((report.passed, report.review, published.len()), (1, 2, 3));
        session.set_clearance_mm(3.0);
        assert!(session.warning_acknowledged_digest.is_none() && !session.can_export_now());
    }

    #[test]
    fn desktop_cancel_during_fit_review_stops_before_publishing_any_item() {
        let dir = tempfile::tempdir().unwrap();
        let (session, _, _) = fixture(dir.path());
        let item = garment(dir.path(), "review.ydd", 0.);
        let stage = dir.path().join("batch");
        let token = crate::progress::Cancellation::default();
        let result = crate::progress::with_cancellation(Some(token.clone()), || {
            session.fit_batch_for_project_copy(&[(0, &item)], &stage, |_, _, _, _| {
                token.cancel();
                true
            })
        });
        assert!(token.is_cancelled());
        assert!(result.unwrap_err().to_string().contains("Cancelled"));
        assert_eq!(fs::read_dir(stage).unwrap().count(), 0);
    }

    #[test]
    fn batch_cancellation_during_review_drops_the_entire_item() {
        let dir = tempfile::tempdir().unwrap();
        let (session, _, _) = fixture(dir.path());
        let item = garment(dir.path(), "review.ydd", 0.);
        let (pair, _) = session.inputs().unwrap().prepare_pair().unwrap();
        let cancel = AtomicBool::new(false);
        let stage = dir.path().join("batch");
        let (report, published) = run_batch(
            &[(0, &item), (1, &item)],
            &pair,
            &session.settings,
            &stage,
            32,
            |_, _, _, _| {
                cancel.store(true, Ordering::Release);
                true
            },
            &cancel,
        )
        .unwrap();
        assert_eq!(
            (report.cancelled, report.failed, published.len()),
            (2, 0, 0)
        );
        assert!(
            report
                .items
                .iter()
                .all(|i| i.status == BatchStatus::Cancelled)
        );
        assert_eq!(fs::read_dir(stage).unwrap().count(), 0);
    }
}
