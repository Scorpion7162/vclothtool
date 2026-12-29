//! Apply the same reviewed choices as Studio to a new managed revision.
use super::*;
use crate::project::{self, Project};
use sha2::{Digest, Sha256};

pub(crate) struct SavedReview {
    pub(crate) report: Report,
    pub(crate) candidates: Vec<[usize; 2]>,
    pub(crate) review_id: String,
    plan: merges::Plan,
    merge: bool,
    stage: tempfile::TempDir,
}

impl SavedReview {
    pub(crate) fn prepare(
        p: &Project,
        source: &Path,
        keep: Vec<usize>,
        merge: bool,
        selected: Option<&BTreeSet<usize>>,
    ) -> Result<Self> {
        let stage = tempfile::tempdir()?;
        let mut report = Report::prepare(&p.items, p.check_limits().0, stage.path())?;
        let mut plan = merges::prepare_project(p, Some(source), &report, 0, 0)?;
        let candidates = plan.rows.clone();
        if let Some(rows) = selected {
            let pairs: Vec<_> = candidates
                .iter()
                .copied()
                .filter(|pair| rows.contains(&pair[1]))
                .collect();
            ensure!(
                pairs.len() == rows.len(),
                "Select only proposed duplicate rows"
            );
            let digests = report
                .files
                .iter()
                .map(|f| (f.source.as_str(), f.original_digest))
                .collect();
            let mut edited = merges::select(p, digests, plan.protected(), 0, 0, &pairs)?;
            edited.inherit_review(&mut plan);
            plan = edited;
        }
        ensure!(
            keep.iter()
                .all(|&i| report.files.get(i).is_some_and(|file| file.copy.is_some())),
            "Only files with proposed changes can be kept"
        );
        let mut choices = choices::Choices::new(&p.items, &plan, &mut report);
        choices.set(keep, true, merge, &mut report);
        let mut hash = Sha256::new();
        // Choices may change between preview and apply. File and row indices must not.
        serde_json::to_writer(
            &mut hash,
            &(p, &plan.looks, &candidates, &report.unavailable),
        )?;
        for file in &report.files {
            hash.update(file.original_digest);
        }
        report.finalise(
            &p.items,
            stage.path(),
            &mut plan,
            &candidates,
            merge,
            choices,
        )?;
        Ok(Self {
            report,
            candidates,
            plan,
            merge,
            stage,
            review_id: format!("{:x}", hash.finalize()),
        })
    }

    pub(crate) fn selected(&self) -> &[[usize; 2]] {
        if self.merge { &self.plan.rows } else { &[] }
    }

    pub(crate) fn skipped(&self) -> &[merges::Skipped] {
        &self.plan.skipped
    }

    pub(crate) fn changes(&self) -> &[[String; 5]] {
        if self.merge { &self.plan.changes } else { &[] }
    }

    pub(crate) fn write(mut self, project: Project, source: &Path, output: &Path) -> Result<()> {
        let merging = !self.selected().is_empty();
        self.plan.verify(&project, Some(source), merging)?;
        let copies = self
            .report
            .checked_copies(self.stage.path(), self.stage.path())?;
        let removed: Vec<_> = self.selected().iter().map(|pair| pair[1]).collect();
        let bindings = self
            .plan
            .outfit_bindings(&project.items, &self.report, merging);
        let original = project.items;
        let mut revision = Project {
            items: if merging {
                std::sync::Arc::unwrap_or_clone(self.plan.items)
            } else {
                original.clone()
            },
            ..project
        };
        for (index, bindings) in bindings {
            revision.items[index].outfit_replacements = bindings;
        }

        // A managed copy gets a new path. A merge can also eliminate a file.
        // Follow surviving references in garment order in one pass.
        fn references(items: &[Item]) -> impl Iterator<Item = (usize, &String)> {
            items
                .iter()
                .filter(|item| !item.reserved_drawable)
                .flat_map(eligible)
                .enumerate()
        }
        let mut positions = HashMap::new();
        for (position, path) in references(&revision.items) {
            if copies.contains_key(path) {
                positions.entry(path.clone()).or_insert(position);
            }
        }
        relink(&mut revision.items, &copies);
        project::stage_revision(output, revision, source)?;
        let path = output.join("pack.vcloth");
        let saved = project::open(&path)?;
        crate::outfit::library::check_layers(
            &path,
            &original,
            false,
            Some((&saved.items, &removed)),
            |_, _, _| {},
        )?;
        let mut remaining = HashMap::new();
        for file in &mut self.report.files {
            if file.copy.take().is_some()
                && let Some(&position) = positions.get(&file.source)
            {
                remaining.insert(position, file);
            }
        }
        for (position, path) in references(&saved.items) {
            if let Some(file) = remaining.remove(&position) {
                ensure!(
                    file.staged_digest == Some(audit::digest(path)?),
                    "Optimised asset changed during copy"
                );
                file.copy = Some(
                    Path::new(path)
                        .strip_prefix(output)?
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
        ensure!(remaining.is_empty(), "Missing optimised asset");
        self.report.write_report(output)
    }
}
