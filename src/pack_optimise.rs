//! Whole-pack preview. Assets are written only to a private staging directory
//! until the user accepts the actual results and the sources are checked again.
mod choices;
mod merges;
mod review;
mod saved;
pub(crate) use saved::SavedReview;
use crate::{
    Studio, audit,
    pack::Item,
    preview::{LodStats, Preview},
    progress,
    texture::pack_scan::{self, Map},
};
use anyhow::{Context, Result, ensure};
pub(crate) use review::Review;
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

pub(super) const REPORT_FILE: &str = "optimisation.json";

#[derive(Default, Serialize)]
pub(crate) struct Report {
    pub(crate) role_limits: [u32; 3],
    pub(crate) before_disk: u64,
    pub(crate) after_disk: u64,
    pub(crate) before_vram: u64,
    pub(crate) after_vram: u64,
    disk_bytes_saved: i128,
    vram_bytes_saved: i128,
    oversized: usize,
    oversized_after: usize,
    incomplete_mips: usize,
    incomplete_mips_after: usize,
    pub(crate) duplicate_maps: usize,
    duplicate_rows_before: Option<Vec<[usize; 2]>>,
    duplicate_rows_after: Option<Vec<[usize; 2]>>,
    pub(crate) duplicate_check_error: Option<String>,
    unreferenced_candidates: usize,
    transparent_diffuse_maps: usize,
    pub(crate) model_warnings: usize,
    pub(crate) changed: usize,
    kept_originals: Vec<String>,
    merged_rows: Vec<[usize; 2]>,
    merge_layout: [crate::pack::impact::MergeLayout; 2],
    merge_groups: Vec<crate::pack::impact::MergeGroup>,
    pub(crate) linked_disk_after: u64,
    pub(crate) linked_vram_after: u64,
    linked_oversized_after: usize,
    linked_incomplete_mips_after: usize,
    linked_disk_bytes_saved: i128,
    linked_vram_bytes_saved: i128,
    pub(crate) skipped_merges: usize,
    skipped_pairs: Vec<merges::Skipped>,
    variation_links: BTreeSet<[String; 2]>,
    pub(crate) unavailable: Vec<(String, String)>,
    pub(crate) files: Vec<ResourceReport>,
}

#[derive(Serialize)]
pub(crate) struct ResourceReport {
    pub(crate) source: String,
    pub(crate) copy: Option<String>,
    pub(crate) before_disk: u64,
    pub(crate) after_disk: u64,
    pub(crate) maps: Vec<Map>,
    lods: Vec<LodStats>,
    pub(crate) warnings: Vec<String>,
    #[serde(skip)]
    original_digest: [u8; 32],
    #[serde(skip)]
    staged_digest: Option<[u8; 32]>,
}

fn eligible(item: &Item) -> impl Iterator<Item = &String> {
    std::iter::once(&item.model)
        .chain(&item.alternates)
        .filter(|s| {
            Path::new(s)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ydd"))
        })
        .chain(item.textures.iter().enumerate().filter_map(|(i, s)| {
            (!item.reserved_textures.contains(&i)
                && !item.texture_gaps.contains(&i)
                && Path::new(s)
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("ytd")))
            .then_some(s)
        }))
}

// A migration link names one complete variation. Never infer a pairing
// between independently converted models and textures from different rows.
pub(crate) fn variation_key(
    gender: &str,
    slot: &str,
    model: &[u8; 32],
    texture: Option<&[u8; 32]>,
) -> String {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(gender);
    hash.update([0]);
    hash.update(slot);
    hash.update([0]);
    hash.update(model);
    if let Some(texture) = texture {
        hash.update(texture);
    }
    format!("{:x}", hash.finalize())
}

fn variation_links(items: &[Item], files: &[ResourceReport]) -> Result<BTreeSet<[String; 2]>> {
    let files: HashMap<_, _> = files.iter().map(|f| (f.source.as_str(), f)).collect();
    let mut links = BTreeSet::new();
    for item in items.iter().filter(|item| !item.reserved_drawable) {
        progress::checkpoint()?;
        let Some(model) = files.get(item.model.as_str()) else {
            continue;
        };
        for i in 0..item.textures.len().max(1) {
            if item.texture_gaps.contains(&i) || item.reserved_textures.contains(&i) {
                continue;
            }
            let texture = if let Some(path) = item.textures.get(i) {
                let Some(file) = files.get(path.as_str()) else {
                    continue;
                };
                Some(*file)
            } else {
                None
            };
            if model.staged_digest.is_none() && texture.is_none_or(|f| f.staged_digest.is_none()) {
                continue;
            }
            let key = |after| {
                let digest = |file: &ResourceReport| {
                    if after {
                        file.staged_digest.unwrap_or(file.original_digest)
                    } else {
                        file.original_digest
                    }
                };
                variation_key(
                    &item.gender,
                    &item.slot,
                    &digest(model),
                    texture.map(digest).as_ref(),
                )
            };
            links.insert([key(false), key(true)]);
        }
    }
    Ok(links)
}

// Merge plans remove rows in project order. Track only surviving models
// actually relinked, so ordinary reorders and texture edits never move stars.
fn model_links(items: &[Item], copies: &HashMap<String, String>, merged: &[[usize; 2]]) -> Vec<[usize; 2]> {
    let mut removed = merged.iter().map(|pair| pair[1]).peekable();
    items.iter().enumerate()
        .filter(|(i, _)| removed.next_if_eq(i).is_none())
        .enumerate()
        .filter_map(|(after, (before, item))| {
            (!item.reserved_drawable && copies.contains_key(&item.model)).then_some([after, before])
        }).collect()
}

// Apply each conversion once to the previous generation of links. If this
// batch converts both A → B and B → C, older looks for A still need B.
fn record_bindings(bindings: &mut BTreeMap<String, String>, mut changes: BTreeMap<String, String>) {
    changes.retain(|old, new| old != new);
    for current in bindings.values_mut() {
        if let Some(next) = changes.get(current) {
            current.clone_from(next);
        }
    }
    bindings.extend(changes);
    bindings.retain(|old, new| old != new);
}

fn relink(items: &mut [Item], copies: &HashMap<String, String>) {
    for item in items.iter_mut().filter(|item| !item.reserved_drawable) {
        let textures = item
            .textures
            .iter_mut()
            .enumerate()
            .filter_map(|(i, path)| {
                (!item.reserved_textures.contains(&i) && !item.texture_gaps.contains(&i))
                    .then_some(path)
            });
        for path in std::iter::once(&mut item.model)
            .chain(&mut item.alternates)
            .chain(textures)
        {
            if let Some(new) = copies.get(path) {
                path.clone_from(new);
            }
        }
    }
}

fn geometry(lods: &[LodStats]) -> Vec<String> {
    let mut warnings = Vec::new();
    if lods.first().is_some_and(|row| row.triangles > 20_000) {
        warnings.push("Over 20,000 triangles in highest detail".into());
    }
    if lods.len() < 2 {
        warnings.push("No lower detail mesh".into());
    }
    if lods.iter().enumerate().any(|(i, row)| i != row.level) {
        warnings.push("Gap in LOD sequence".into());
    }
    if lods
        .windows(2)
        .any(|rows| rows[1].triangles >= rows[0].triangles)
    {
        warnings.push("Lower detail mesh does not reduce triangles".into());
    }
    warnings
}

fn size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1048576 {
        format!("{:.1} KiB", bytes as f64 / 1024.)
    } else {
        format!("{:.2} MiB", bytes as f64 / 1048576.)
    }
}

impl Report {
    fn prepare(items: &[Item], role_limits: [u32; 3], stage: &Path) -> Result<Self> {
        let mut report = Self {
            role_limits,
            ..Self::default()
        };
        // A shared asset may belong to more than one ped. Compare only
        // with maps that occur in at least one of the same gender groups.
        let mut seen = HashMap::new();
        let mut groups = HashMap::<&str, BTreeSet<&str>>::new();
        let mut paths = BTreeSet::new();
        for item in items.iter().filter(|item| !item.reserved_drawable) {
            progress::checkpoint()?;
            for source in eligible(item) {
                paths.insert(source);
                groups.entry(source).or_default().insert(&item.gender);
            }
        }
        ensure!(!paths.is_empty(), "No Legacy YDD or YTD files to optimise.");
        let total = paths.len();
        for (index, source) in paths.into_iter().enumerate() {
            progress::checkpoint()?;
            progress::report(format_args!("Preparing resource {} of {total}", index + 1));
            let path = Path::new(source);
            let read = || -> Result<_> {
                let before_disk = fs::metadata(path)?.len();
                let digest = audit::digest(source)?;
                Ok((digest, before_disk, pack_scan::analyse(path, role_limits)?))
            };
            let (original_digest, before_disk, analysed) = match read() {
                Ok(resource) => resource,
                Err(error) => {
                    progress::checkpoint()?;
                    report.unavailable.push((source.clone(), format!("{error:#}")));
                    continue;
                }
            };
            let rel = PathBuf::from((index + 1).to_string())
                .join(path.file_name().context("Missing resource name")?);
            let output = stage.join(&rel);
            let mut maps = analysed.stage(&output, before_disk)
                .with_context(|| format!("Staging {source}"))?;
            for map in &mut maps {
                let [w, h] = map.before;
                report.before_vram += map.old_bytes as u64;
                report.after_vram += map.bytes as u64;
                report.oversized += usize::from(map.oversized);
                report.oversized_after += usize::from(map.oversized && map.output.is_none());
                report.incomplete_mips +=
                    usize::from(u32::from(map.old_levels) < w.max(h).ilog2() + 1);
                let [x, y] = map.after;
                report.incomplete_mips_after +=
                    usize::from(u32::from(map.levels) < x.max(y).ilog2() + 1);
                report.unreferenced_candidates += usize::from(map.unreferenced_candidate);
                report.transparent_diffuse_maps += usize::from(map.transparent_diffuse);
                let genders = &groups[source.as_str()];
                if let Some(previous) = genders
                    .iter()
                    .find_map(|&gender| seen.get(&(gender, map.digest)))
                {
                    map.same_pixels_as = Some(String::clone(previous));
                    report.duplicate_maps += 1;
                }
                for &gender in genders {
                    seen.entry((gender, map.digest))
                        .or_insert_with(|| format!("{} / {}", source, map.name));
                }
            }
            let (lods, warnings) = if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ydd"))
            {
                match Preview::lod_stats(path) {
                    Ok(lods) => {
                        let warnings = geometry(&lods);
                        (lods, warnings)
                    }
                    Err(err) => (vec![], vec![format!("LOD analysis unavailable: {err}")]),
                }
            } else {
                (vec![], vec![])
            };
            report.model_warnings += usize::from(!warnings.is_empty());
            let (copy, after_disk, staged_digest) = if maps.iter().any(|m| m.output.is_some()) {
                report.changed += 1;
                (
                    Some(rel.to_string_lossy().into_owned()),
                    fs::metadata(&output)?.len(),
                    Some(audit::digest(
                        output.to_str().context("Invalid staged path")?,
                    )?),
                )
            } else {
                (None, before_disk, None)
            };
            report.before_disk += before_disk;
            report.after_disk += after_disk;
            report.files.push(ResourceReport {
                source: source.clone(),
                copy,
                before_disk,
                after_disk,
                maps,
                lods,
                warnings,
                original_digest,
                staged_digest,
            });
        }
        report.disk_bytes_saved = i128::from(report.before_disk) - i128::from(report.after_disk);
        report.vram_bytes_saved = i128::from(report.before_vram) - i128::from(report.after_vram);
        if !report.unavailable.is_empty() {
            report.duplicate_check_error = Some("Incomplete scan · automatic merges disabled".into());
            return Ok(report);
        }
        let matches = |after: bool| {
            audit::projected_duplicates(
                items,
                report.files.iter().map(|file| {
                    let digest = if after {
                        file.staged_digest.unwrap_or(file.original_digest)
                    } else {
                        file.original_digest
                    };
                    (file.source.as_str(), digest)
                }),
            )
        };
        // A missing non-texture companion can block duplicate comparison
        // without preventing a valid texture-only optimisation.
        match matches(false).and_then(|before| matches(true).map(|after| (before, after))) {
            Ok((before, after)) => {
                report.duplicate_rows_before = Some(before);
                report.duplicate_rows_after = Some(after);
            }
            Err(error) => {
                progress::checkpoint()?;
                report.duplicate_check_error = Some(format!("{error:#}"));
            }
        }
        Ok(report)
    }

    fn finalise(
        &mut self,
        items: &[Item],
        stage: &Path,
        plan: &mut merges::Plan,
        candidates: &[[usize; 2]],
        merge: bool,
        choices: choices::Choices,
    ) -> Result<()> {
        let merged = merge && !plan.rows.is_empty();
        choices.apply(self, stage)?;
        if merged {
            self.merge_layout = std::mem::take(&mut plan.merge_layout);
            self.merge_groups = std::mem::take(&mut plan.merge_groups);
            self.merged_rows = plan
                .rows
                .iter()
                .map(|[keep, remove]| [keep + 1, remove + 1])
                .collect();
        } else {
            self.linked_disk_after = self.after_disk;
            self.linked_vram_after = self.after_vram;
            self.linked_oversized_after = self.oversized_after;
            self.linked_incomplete_mips_after = self.incomplete_mips_after;
        }
        self.linked_disk_bytes_saved =
            i128::from(self.before_disk) - i128::from(self.linked_disk_after);
        self.linked_vram_bytes_saved =
            i128::from(self.before_vram) - i128::from(self.linked_vram_after);
        if (merged || !self.kept_originals.is_empty()) && self.duplicate_rows_after.is_some() {
            self.duplicate_rows_after = Some(audit::projected_duplicates(
                if merged { &plan.items } else { items },
                self.files.iter().map(|file| {
                    (
                        file.source.as_str(),
                        file.staged_digest.unwrap_or(file.original_digest),
                    )
                }),
            )?);
        }
        for &pair in candidates {
            if !merge || plan.rows.binary_search_by_key(&pair[1], |p| p[1]).is_err() {
                plan.skipped.push(merges::Skipped {
                    pair,
                    reason: "Kept by user",
                });
            }
        }
        self.skipped_merges = plan.skipped.len();
        self.skipped_pairs = plan
            .skipped
            .iter()
            .map(|entry| merges::Skipped {
                pair: entry.pair.map(|i| i + 1),
                reason: entry.reason,
            })
            .collect();
        self.variation_links = variation_links(items, &self.files)?;
        Ok(())
    }

    fn write_report(&self, stage: &Path) -> Result<()> {
        let mut writer = BufWriter::new(fs::File::create_new(stage.join(REPORT_FILE))?);
        serde_json::to_writer_pretty(&mut writer, self)?;
        writer.flush()?;
        Ok(())
    }

    fn checked_copies(&self, stage: &Path, dest: &Path) -> Result<HashMap<String, String>> {
        ensure!(!self.files.is_empty(), "No readable resources to optimise");
        let mut copies = HashMap::new();
        let total = self.files.len();
        for (index, file) in self.files.iter().enumerate() {
            progress::checkpoint()?;
            progress::report(format_args!("Checking resource {} of {total}", index + 1));
            ensure!(
                file.original_digest == audit::digest(&file.source)?,
                "{} changed during review. Run optimisation again.",
                file.source
            );
            if let Some(copy) = &file.copy {
                let output = stage.join(copy);
                ensure!(
                    file.staged_digest
                        == Some(audit::digest(
                            output.to_str().context("Invalid staged path")?
                        )?),
                    "Optimised copy of {} changed during review. Run optimisation again.",
                    file.source
                );
                copies.insert(
                    file.source.clone(),
                    dest.join(copy)
                        .into_os_string()
                        .into_string()
                        .ok()
                        .context("Invalid output path")?,
                );
            }
        }
        Ok(copies)
    }

    fn publish(self, stage: &Path, dest: &Path) -> Result<HashMap<String, String>> {
        let copies = self.checked_copies(stage, dest)?;
        self.write_report(stage)?;
        publish_stage(stage, dest)?;
        Ok(copies)
    }
}

fn ensure_asset_root(dest: &Path) -> Result<()> {
    let root = dest.parent().context("Missing project asset directory")?;
    if let Some(metadata) = crate::project::store::unlinked(root)? {
        ensure!(metadata.is_dir(), "Expected an asset directory at {}", root.display());
    } else {
        fs::create_dir(root)?;
    }
    Ok(())
}

pub(crate) fn publish_stage(stage: &Path, dest: &Path) -> Result<()> {
    progress::begin_commit()?;
    if stage != dest {
        ensure_asset_root(dest)?;
        crate::project::publish_directory(stage, dest)?;
    }
    Ok(())
}

pub(crate) fn project_stage(project: Option<&Path>) -> Result<(tempfile::TempDir, PathBuf)> {
    let Some(project) = project else {
        // Unsaved tabs own generated assets until Save or recovery copies them.
        let stage = tempfile::tempdir()?;
        let dest = stage.path().to_owned();
        return Ok((stage, dest));
    };
    let path = std::path::absolute(project)?;
    let root = path.with_added_extension("assets");
    // Stage on the same volume, without creating the asset tree on Cancel.
    let stage = tempfile::Builder::new()
        .prefix("optimised-")
        .tempdir_in(path.parent().context("Missing project directory")?)?;
    let dest = root.join(stage.path().file_name().context("Missing stage name")?);
    Ok((stage, dest))
}

// The single/marked encoders publish on success. Resolve saved looks before
// starting them so a broken archive cannot leave unused copies in the project.
pub(crate) fn optimisation_preflight(project: Option<&Path>, items: &[Item]) -> Result<BTreeSet<usize>> {
    match project {
        Some(path) => crate::outfit::library::check_layers(path, items, false, None, |_, _, _| {}),
        None => Ok(BTreeSet::new()),
    }
}

// Batch encoders publish their own staging directory to a previously unused path.
pub(crate) fn batch_destination(
    project: Option<&Path>,
    items: &[Item],
) -> Result<(Option<tempfile::TempDir>, PathBuf, BTreeSet<usize>)> {
    let protected = optimisation_preflight(project, items)?;
    let (stage, dest) = project_stage(project)?;
    if project.is_none() {
        return Ok((Some(stage), dest.join("copies"), protected));
    }
    ensure_asset_root(&dest)?;
    Ok((None, dest, protected))
}

impl Studio {
    /// Prepare all changed rows before recording one undo step. A shared source
    /// path alone must never make an unmarked garment part of the edit.
    pub(crate) fn prepare_optimised_rows(
        items: &[Item],
        rows: impl IntoIterator<Item = usize>,
        protected: &BTreeSet<usize>,
        mut assign: impl FnMut(&mut Item) -> Result<()>,
    ) -> Result<Vec<(usize, Item)>> {
        let mut digests = HashMap::<String, String>::new();
        let mut digest = |path: &str| -> Result<String> {
            if let Some(value) = digests.get(path) {
                return Ok(value.clone());
            }
            let value = crate::outfit::digest(Path::new(path))?;
            digests.insert(path.to_owned(), value.clone());
            Ok(value)
        };
        let mut updates = Vec::new();
        for index in rows {
            progress::checkpoint()?;
            let before = items.get(index).context("Garment no longer available")?;
            let mut after = before.clone();
            assign(&mut after)?;
            // A previously saved look may now live outside the project library.
            if protected.contains(&index) || !before.outfit_replacements.is_empty() {
                let mut changes = BTreeMap::new();
                for (old, new) in std::iter::once((&before.model, &after.model))
                    .chain(before.alternates.iter().zip(&after.alternates))
                    .chain(before.textures.iter().zip(&after.textures))
                {
                    if old != new {
                        changes.insert(digest(old)?, digest(new)?);
                    }
                }
                record_bindings(&mut after.outfit_replacements, changes);
            }
            updates.push((index, after));
        }
        Ok(updates)
    }

    pub(crate) fn apply_optimised_rows(
        &mut self,
        rows: impl IntoIterator<Item = usize>,
        protected: &BTreeSet<usize>,
        assign: impl FnMut(&mut Item) -> Result<()>,
    ) -> Result<()> {
        let updates = Self::prepare_optimised_rows(&self.p.items, rows, protected, assign)?;
        let mut snapshot = crate::project::history::Snapshot::capture(&self.p, self.previous_snapshot());
        snapshot.model_links = updates.iter().filter_map(|&(index, ref item)| {
            (self.p.items[index].model != item.model).then_some([index, index])
        }).collect();
        self.record_project_edit(snapshot);
        self.wardrobe.rebind_rows(
            updates.iter().map(|(index, item)| (&self.p.items[*index], &item.model))
        );
        for (index, item) in updates {
            self.p.items[index] = item;
        }
        Ok(())
    }

    pub(crate) fn optimise_pack(&mut self) -> Result<()> {
        let project = self.path.as_deref().context("Save the project before optimising the pack")?;
        let (stage, dest) = project_stage(Some(project))?;
        let report = Report::prepare(&self.p.items, self.p.check_limits().0, stage.path())?;
        progress::checkpoint()?;
        let plan = merges::prepare(self, &report)?;
        progress::checkpoint()?;
        self.pack_review = Some(Box::new(Review::new(
            report,
            stage,
            dest,
            plan,
            &self.p,
        )));
        Ok(())
    }

    pub(crate) fn finish_pack_review(&mut self, apply: bool) -> Result<()> {
        ensure!(!apply || !self.pack_review.as_ref().is_some_and(|r| r.pending()), "Updating merge impact");
        if apply && let Some(review) = &self.pack_review {
            ensure!(review.merge_error.is_none(), "Review the merge choices again before applying.");
            ensure!(!review.report.files.is_empty() || review.report.unavailable.is_empty(),
                "No readable resources to optimise");
        }
        let Some(review) = self.pack_review.take() else {
            return Ok(());
        };
        if !apply {
            self.message = "Optimisation cancelled. Project unchanged.".into();
            return Ok(());
        }
        let Review {
            mut report,
            stage,
            dest,
            mut plan,
            candidates,
            merge,
            save_report,
            choices,
            ..
        } = *review;
        let merged = if merge { plan.rows.len() } else { 0 };
        plan.verify(&self.p, self.path.as_deref(), merged > 0)?;
        // Only an explicit Save report action may publish a report-only directory.
        if merged == 0 && report.changed == 0 && !save_report {
            self.message = "No changes selected. Project unchanged.".into();
            return Ok(());
        }
        ensure!(!save_report || (merged == 0 && report.changed == 0), "Review the selected changes again.");
        report.finalise(
            &self.p.items,
            stage.path(),
            &mut plan,
            &candidates,
            merge,
            choices,
        )?;
        let bindings = plan.outfit_bindings(&self.p.items, &report, merged > 0);
        let skipped = report.unavailable.len();
        let copies = report.publish(stage.path(), &dest)?;
        if stage.path() == dest {
            self.generated_variations.push(stage);
        }
        self.tools.record_output(dest.join(REPORT_FILE));
        if save_report {
            self.message = "Optimisation report saved. Project unchanged.".into();
            return Ok(());
        }
        if !copies.is_empty() || merged > 0 {
            let mut snapshot = crate::project::history::Snapshot::capture(&self.p, self.previous_snapshot());
            snapshot.model_links = model_links(&self.p.items, &copies, if merged > 0 { &plan.rows } else { &[] });
            self.record_project_edit(snapshot);
            if merged > 0 {
                plan.apply(self);
            }
            for (index, bindings) in bindings {
                self.p.items[index].outfit_replacements = bindings;
            }
            self.wardrobe.rebind_rows(self.p.items.iter()
                .filter(|item| !item.reserved_drawable)
                .filter_map(|item| Some((item, copies.get(&item.model)?))));
            relink(&mut self.p.items, &copies);
            self.load();
        }
        self.message = format!(
            "Optimised {} files in project · {skipped} skipped · merged {merged} models · Save to keep changes",
            copies.len(),
        );
        Ok(())
    }
}

#[cfg(all(test, feature = "ui-tests"))]
pub(crate) fn pack_review_fixture(studio: &Studio) -> Box<Review> {
    let report = Report::default();
    let plan = merges::prepare(studio, &report).unwrap();
    Box::new(Review::new(
        report,
        tempfile::tempdir().unwrap(),
        PathBuf::new(),
        plan,
        &studio.p,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions_follow_one_generation_per_pass() {
        let mut links = BTreeMap::from([("original".into(), "a".into())]);
        record_bindings(&mut links, BTreeMap::from([
            ("a".into(), "b".into()),
            ("b".into(), "c".into()),
        ]));
        assert_eq!(links["original"], "b");
        assert_eq!(links["a"], "b");
        assert_eq!(links["b"], "c");
        record_bindings(&mut links, BTreeMap::from([("b".into(), "d".into())]));
        assert_eq!(links["original"], "d");
        assert_eq!(links["a"], "d");
    }

    #[test]
    fn optimisation_links_follow_survivors_only() {
        let rows: Vec<_> = ["a", "copy", "shirt", "missing"].into_iter().map(|name| Item {
            model: name.into(), reserved_drawable: name == "missing", ..Default::default()
        }).collect();
        let copies = ["copy", "shirt", "missing"].into_iter().map(|name| (name.to_string(),format!("new_{name}"))).collect();
        assert_eq!(model_links(&rows, &copies, &[[0,1]]), [[1,2]]);
        assert_eq!(model_links(&rows, &copies, &[]), [[1,1],[2,2]]);
    }

    fn fixture(tmp: &Path) -> Result<Item> {
        let source = tmp.join("garment.ytd");
        crate::texture::dictionary_fixture(&source, false, 32u32.to_le_bytes(), 32, 400)?;
        let path = source.to_string_lossy().into_owned();
        Ok(Item {
            textures: vec![path.clone(), path.clone(), path],
            reserved_textures: [1].into(),
            texture_gaps: [2].into(),
            ..Default::default()
        })
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn marked_optimisation_keeps_saved_look_and_only_rebinds_edited_rows(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| -> Result<()> {
            use crate::outfit;
            let dir = tempfile::tempdir()?;
            let path = dir.path().join("wardrobe.vcloth");
            let asset = |name: &str| -> Result<String> {
                let file = dir.path().join(name);
                fs::write(&file, name.as_bytes())?;
                Ok(file.display().to_string())
            };
            let original = Item {
                model: asset("shirt.ydd")?,
                textures: vec![asset("blue.ytd")?],
                gender: "male".into(),
                slot: "jbib".into(),
                suffix: "u".into(),
                ..Default::default()
            };
            let mut studio = Studio::blank(cx.focus_handle());
            studio.path = Some(path.clone());
            studio.p.items = vec![original.clone(), Item { index: 1, ..original.clone() }];
            outfit::library::directory(&path)?;
            let look = outfit::library::path(&path, "Blue")?;
            outfit::save_new(&look, &studio.p.items, &outfit::Scene {
                camera: [0., 0., 1.], ..Default::default()
            })?;
            let archive = fs::read(&look)?;
            let model = asset("small.ydd")?;
            let protected = optimisation_preflight(studio.path.as_deref(), &studio.p.items)?;
            studio.apply_optimised_rows([0], &protected, |item| {
                item.model = model.clone();
                item.textures[0] = asset("small.ytd")?;
                Ok(())
            })?;
            let step = studio.previous_snapshot().unwrap();
            assert_eq!(step.model_links, [[0, 0]]);
            assert_eq!(step.wardrobe_paths(&studio.p)[&model], original.model);
            assert_eq!(outfit::load(&look, &studio.p.items)?.scene.index, 0);
            assert_eq!(studio.p.items[1].model, original.model);
            assert!(studio.p.items[1].outfit_replacements.is_empty());
            let external = dir.path().join("external.voutfit");
            fs::rename(&look, &external)?;
            let latest = asset("smaller.ytd")?;
            let protected = optimisation_preflight(studio.path.as_deref(), &studio.p.items)?;
            assert!(protected.is_empty());
            studio.apply_optimised_rows([0, 1], &protected, |item| {
                item.textures[0] = latest.clone();
                Ok(())
            })?;
            assert!(studio.previous_snapshot().unwrap().model_links.is_empty());
            assert!(studio.p.items[1].outfit_replacements.is_empty());
            assert_eq!(outfit::load(&external, &studio.p.items)?.scene.index, 0);
            assert_eq!(fs::read(&external)?, archive);
            fs::write(&latest, b"external change")?;
            assert!(outfit::load(&external, &studio.p.items).is_err());
            Ok(())
        }).unwrap();
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn saved_look_survives_optimise_save_reopen_and_undo(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| -> Result<()> {
            use crate::{Action, outfit, project};
            let dir = tempfile::tempdir()?;
            let root = dir.path();
            let mut item = fixture(root)?;
            item.textures.truncate(1);
            item.texture_gaps.clear();
            item.reserved_textures.clear();
            item.slot = "jbib".into();
            item.gender = "male".into();
            item.suffix = "u".into();
            let model = root.join("model.ydd");
            let mut rig = zip::ZipArchive::new(std::io::Cursor::new(crate::FREEMODE_ZIP))?;
            std::io::copy(
                &mut rig.by_name("mp_m_freemode_01/jbib_000_u.ydd")?,
                &mut fs::File::create(&model)?,
            )?;
            item.model = model.display().to_string();
            let path = root.join("source.vcloth");
            project::save(
                &path,
                &project::Project {
                    items: vec![item],
                    addon: true,
                    ..Default::default()
                },
            )?;
            let mut studio = Studio::blank(cx.focus_handle());
            studio.set_project(path.clone(), false)?;
            outfit::library::directory(&path)?;
            let look = outfit::library::path(&path, "Test")?;
            outfit::save_new(
                &look,
                &studio.p.items,
                &outfit::Scene {
                    camera: [0., 0., 1.],
                    ..Default::default()
                },
            )?;
            let bytes = fs::read(&look)?;
            let original = studio.p.items[0].textures[0].clone();
            let (stage, dest) = project_stage(studio.path.as_deref())?;
            let report_path = dest.join("optimisation.json");
            let report = Report::prepare(&studio.p.items, [4; 3], stage.path())?;
            let plan = merges::prepare(&studio, &report)?;
            assert_eq!(plan.looks[0][0], "Test");
            assert_eq!(plan.looks[0][4], "Protected");
            let mut review = Review::new(report, stage, dest, plan, &studio.p);
            review.merge = false;
            studio.pack_review = Some(Box::new(review));
            studio.tools.record_output(root.join("previous-export.zip"));
            studio.finish_pack_review(true)?;
            assert_eq!(studio.tools.output.as_ref().unwrap().path, report_path);
            assert!(report_path.is_file());
            let converted = studio.p.items[0].textures[0].clone();
            assert_ne!(converted, original);
            assert!(Path::new(&converted).starts_with(path.with_added_extension("assets")));
            assert_eq!(outfit::load(&look, &studio.p.items)?.scene.texture, 0);
            studio.run(Action::Save)?;
            let saved = project::open(&path)?;
            assert_eq!(outfit::load(&look, &saved.items)?.scene.index, 0);
            assert!(outfit::library::protected_rows(&path, &saved.items, false)?.contains(&0));
            studio.run(Action::Undo)?;
            assert_eq!(
                fs::read(&studio.p.items[0].textures[0])?,
                fs::read(original)?
            );
            outfit::load(&look, &studio.p.items)?;
            assert_eq!(fs::read(&look)?, bytes);
            fs::write(&saved.items[0].textures[0], b"externally changed")?;
            assert!(outfit::load(&look, &saved.items).is_err());
            Ok(())
        })
        .unwrap();
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn keep_all_only_publishes_an_explicit_report(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| -> Result<()> {
            let dir = tempfile::tempdir()?;
            let path = dir.path().join("wardrobe.vcloth");
            let root = path.with_added_extension("assets");
            let mut studio = Studio::blank(cx.focus_handle());
            studio.path = Some(path.clone());
            studio.p.items = vec![fixture(dir.path())?];
            let items = studio.p.items.clone();
            for save_report in [false, true] {
                let (stage, dest) = project_stage(Some(&path))?;
                let temp = stage.path().to_owned();
                let report = Report::prepare(&items, [4; 3], &temp)?;
                let plan = merges::prepare(&studio, &report)?;
                let mut review = Review::new(report, stage, dest.clone(), plan, &studio.p);
                assert!(!review.report_only());
                review.choices.set(vec![0], true, false, &mut review.report);
                assert!(review.report_only());
                review.save_report = save_report;
                studio.pack_review = Some(Box::new(review));
                studio.finish_pack_review(true)?;
                assert_eq!(studio.p.items, items);
                assert!(studio.previous_snapshot().is_none());
                assert!(studio.message.contains("Project unchanged"));
                assert!(!temp.exists());
                assert_eq!(root.exists(), save_report);
                if save_report {
                    assert_eq!(studio.tools.output.as_ref().unwrap().path, dest.join("optimisation.json"));
                    assert_eq!(fs::read_dir(&dest)?.count(), 1);
                    let report: serde_json::Value = serde_json::from_slice(
                        &fs::read(dest.join("optimisation.json"))?,
                    )?;
                    assert_eq!(report["changed"], 0);
                    assert_eq!(report["kept_originals"][0], items[0].textures[0]);
                }
            }
            Ok(())
        }).unwrap();
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn cancelled_pack_review_keeps_the_last_output(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let mut studio = Studio::blank(cx.focus_handle());
            let previous = PathBuf::from("previous-export.zip");
            studio.tools.record_output(previous.clone());
            studio.pack_review = Some(pack_review_fixture(&studio));
            studio.finish_pack_review(false).unwrap();
            assert_eq!(studio.tools.output.as_ref().unwrap().path, previous);
        });
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn review_rejects_project_changes_even_with_no_merges(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let mut studio = Studio::blank(cx.focus_handle());
            studio.pack_review = Some(pack_review_fixture(&studio));
            studio.p.items.push(Item::default());
            assert!(
                studio
                    .finish_pack_review(true)
                    .unwrap_err()
                    .to_string()
                    .contains("Garments changed")
            );
        });
    }

    #[test]
    fn project_optimisation_cancels_cleanly_and_preserves_prior_runs() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("wardrobe.vcloth");
        fs::write(&path, b"project")?;
        let root = path.with_added_extension("assets");
        let (cancel, unused) = project_stage(Some(&path))?;
        drop(cancel);
        assert!(!root.exists() && !unused.exists());

        let item = fixture(tmp.path())?;
        let original = fs::read(&item.textures[0])?;
        let mut outputs = Vec::new();
        for _ in 0..2 {
            let (stage, dest) = project_stage(Some(&path))?;
            let report = Report::prepare(std::slice::from_ref(&item), [4; 3], stage.path())?;
            let copies = report.publish(stage.path(), &dest)?;
            assert_eq!(dest.parent(), Some(root.as_path()));
            let copy = PathBuf::from(&copies[&item.textures[0]]);
            assert!(copy.starts_with(&dest));
            outputs.push((dest, copy));
        }
        assert_ne!(outputs[0].0, outputs[1].0);
        for (dest, copy) in outputs {
            assert!(dest.join("optimisation.json").is_file() && copy.is_file());
        }
        assert_eq!(fs::read(&path)?, b"project");
        assert_eq!(fs::read(&item.textures[0])?, original);
        Ok(())
    }

    #[test]
    fn broken_saved_look_blocks_batch_before_creating_output() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let project = tmp.path().join("wardrobe.vcloth");
        let item = fixture(tmp.path())?;
        let original = fs::read(&item.textures[0])?;
        crate::outfit::library::directory(&project)?;
        let look = crate::outfit::library::path(&project, "Damaged")?;
        fs::write(&look, b"invalid archive")?;
        let error = batch_destination(Some(&project), std::slice::from_ref(&item)).unwrap_err();
        assert!(format!("{error:#}").contains("Damaged"));
        assert!(!project.with_added_extension("assets").exists());
        assert_eq!(fs::read(&look)?, b"invalid archive");
        assert_eq!(fs::read(&item.textures[0])?, original);
        Ok(())
    }

    #[test]
    fn batch_optimisation_uses_owned_paths_without_overwriting_inputs() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("wardrobe.vcloth");
        let item = fixture(tmp.path())?;
        let source = item.textures[0].as_str();
        let original = fs::read(source)?;
        for project in [Some(path.as_path()), None] {
            let (scratch, dest, protected) = batch_destination(project, std::slice::from_ref(&item))?;
            assert!(protected.is_empty());
            assert!(!dest.exists());
            if let Some(owner) = &scratch {
                assert!(dest.starts_with(owner.path()));
            } else {
                assert!(dest.starts_with(path.with_added_extension("assets")));
            }
            // Exercise the per-map path on this 8 px fixture.
            let limits = crate::texture::ResizeLimits::Maps([4; 3]);
            let plan = crate::texture::resize_plan(
                std::slice::from_ref(&item),
                &BTreeSet::from([0]),
                limits,
                crate::texture::ResizeScope::Dictionaries,
            )?;
            let copies = crate::texture::apply_resize_plan(&plan.inputs, &dest, limits)?;
            assert_eq!(copies.len(), 1);
            let output = Path::new(&copies[source]);
            assert!(output.starts_with(&dest) && output.is_file());
            assert_eq!(fs::read(source)?, original);
            drop(scratch);
            assert_eq!(output.exists(), project.is_some());
        }
        Ok(())
    }

    #[test]
    fn unsaved_optimisation_stays_in_owned_scratch_until_save() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let item = fixture(tmp.path())?;
        let (stage, dest) = project_stage(None)?;
        let report = Report::prepare(std::slice::from_ref(&item), [4; 3], stage.path())?;
        let copies = report.publish(stage.path(), &dest)?;
        let copy = Path::new(&copies[&item.textures[0]]);
        assert!(copy.starts_with(stage.path()) && copy.is_file());
        drop(stage);
        assert!(!copy.exists());
        assert!(Path::new(&item.textures[0]).is_file());
        Ok(())
    }

    #[test]
    fn optimisation_stages_once_checks_sources_and_preserves_reservations() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let stage = tempfile::tempdir_in(root)?;
        let item = fixture(root)?;
        let original = fs::read(&item.textures[0])?;
        let reserved = Item {
            reserved_drawable: true,
            ..item.clone()
        };
        let mut items = vec![item.clone(), item.clone(), reserved.clone()];
        let report = Report::prepare(&items, [4; 3], stage.path())?;
        assert_eq!(report.changed, 1);
        assert_eq!(report.files.len(), 1);
        assert!(report.after_vram < report.before_vram);
        assert_eq!(report.files[0].maps[0].output, Some("DXT5"));
        assert_eq!(report.files[0].maps[0].after, [4, 4]);
        let dest = root.join("accepted");
        assert!(!dest.exists());
        let copies = report.publish(stage.path(), &dest)?;
        relink(&mut items, &copies);
        assert_ne!(items[0].textures[0], item.textures[0]);
        assert_eq!(items[0].textures[1..], item.textures[1..]);
        assert_eq!(items[1], items[0]);
        assert_eq!(items[2], reserved);
        assert_eq!(fs::read(&item.textures[0])?, original);
        assert_eq!(
            crate::texture::comparison_image(Path::new(&items[0].textures[0]), 0)?.dimensions(),
            (4, 4)
        );
        assert!(dest.join("optimisation.json").is_file());
        Ok(())
    }

    #[test]
    fn partial_scan_counts_only_valid_resources_and_keeps_broken_links() -> Result<()> {
        let root = tempfile::tempdir()?;
        let stage = tempfile::tempdir_in(root.path())?;
        let mut row = fixture(root.path())?;
        row.model = root.path().join("missing.ydd").display().to_string();
        let broken = root.path().join("broken.ytd");
        fs::write(&broken, b"truncated")?;
        row.textures.push(broken.display().to_string());
        let mut rows = vec![row.clone(), row.clone()];
        let report = Report::prepare(&rows, [4; 3], stage.path())?;
        assert_eq!(report.unavailable.len(), 2);
        assert!(report.unavailable.iter().all(|(_, reason)| !reason.is_empty()));
        assert_eq!(report.before_disk, fs::metadata(&row.textures[0])?.len());
        assert_eq!(report.files.len(), 1);
        assert!(report.duplicate_rows_before.is_none() && report.duplicate_rows_after.is_none());
        assert!(variation_links(&rows, &report.files)?.is_empty());
        let dest = root.path().join("accepted");
        let copies = report.publish(stage.path(), &dest)?;
        assert_eq!(copies.len(), 1);
        relink(&mut rows, &copies);
        for changed in rows {
            assert_ne!(changed.textures[0], row.textures[0]);
            assert_eq!(changed.model, row.model);
            assert_eq!(changed.textures[1..], row.textures[1..]);
        }
        assert_eq!(fs::read(&broken)?, b"truncated");
        let json: serde_json::Value = serde_json::from_slice(&fs::read(dest.join("optimisation.json"))?)?;
        assert_eq!(json["unavailable"].as_array().unwrap().len(), 2);
        Ok(())
    }

    #[test]
    fn unreadable_pack_cannot_publish_an_empty_run() -> Result<()> {
        let root = tempfile::tempdir()?;
        let stage = tempfile::tempdir_in(root.path())?;
        let row = Item {
            model: root.path().join("missing.ydd").display().to_string(),
            ..Default::default()
        };
        let report = Report::prepare(&[row], [4; 3], stage.path())?;
        assert_eq!(report.unavailable.len(), 1);
        let dest = root.path().join("empty");
        assert!(report.publish(stage.path(), &dest).is_err());
        assert!(!dest.exists() && !stage.path().join("optimisation.json").exists());
        Ok(())
    }

    #[test]
    fn staging_failure_still_aborts_the_scan() -> Result<()> {
        let root = tempfile::tempdir()?;
        let stage = tempfile::tempdir_in(root.path())?;
        let row = fixture(root.path())?;
        fs::write(stage.path().join("1"), b"occupied")?;
        let result = Report::prepare(&[row], [4; 3], stage.path());
        assert!(result.err().unwrap().to_string().contains("Staging"));
        assert_eq!(fs::read(stage.path().join("1"))?, b"occupied");
        Ok(())
    }

    #[test]
    fn maps_on_different_genders_are_not_duplicates() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut male = fixture(root.path())?;
        male.gender = "male".into();
        let mut female = male.clone();
        female.gender = "female".into();
        let copy = root.path().join("second.ytd");
        fs::copy(&male.textures[0], &copy)?;
        female.textures[0] = copy.display().to_string();
        let stage = tempfile::tempdir()?;
        let report = Report::prepare(&[male, female], [4; 3], stage.path())?;
        assert_eq!(report.duplicate_maps, 0);
        Ok(())
    }

    #[test]
    fn separate_files_report_equal_pixels_and_leave_sources_on_cancel() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut item = fixture(temp.path())?;
        let second = temp.path().join("another.ytd");
        fs::copy(&item.textures[0], &second)?;
        item.textures.push(second.to_string_lossy().into_owned());
        let stage = tempfile::tempdir_in(temp.path())?;
        let report = Report::prepare(&[item], [4; 3], stage.path())?;
        assert_eq!(report.duplicate_maps, 2);
        assert_eq!(report.files.len(), 2);
        assert!(
            report.files[1]
                .maps
                .iter()
                .all(|map| map.same_pixels_as.is_some())
        );
        drop(stage);
        assert_eq!(fs::read_dir(temp.path())?.count(), 2);
        Ok(())
    }

    #[test]
    fn changed_source_blocks_publication() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let stage = tempfile::tempdir_in(temp.path())?;
        let item = fixture(temp.path())?;
        let report = Report::prepare(std::slice::from_ref(&item), [4; 3], stage.path())?;
        fs::write(&item.textures[0], b"new source")?;
        let dest = temp.path().join("stale");
        assert!(report.publish(stage.path(), &dest).is_err());
        assert!(!dest.exists());
        Ok(())
    }

    #[test]
    fn altered_staged_copy_cannot_be_published_even_at_the_same_size() -> Result<()> {
        let root = tempfile::tempdir()?;
        let stage = tempfile::tempdir_in(root.path())?;
        let item = fixture(root.path())?;
        let report = Report::prepare(&[item], [4; 3], stage.path())?;
        let path = stage.path().join(report.files[0].copy.as_ref().unwrap());
        let mut bytes = fs::read(&path)?;
        bytes[0] ^= 1;
        fs::write(path, bytes)?;
        let dest = root.path().join("invalid");
        let error = report.publish(stage.path(), &dest).unwrap_err();
        assert!(error.to_string().contains("Optimised copy"));
        assert!(!dest.exists());
        Ok(())
    }

    #[test]
    fn unchanged_resource_is_also_checked_after_review() -> Result<()> {
        let root = tempfile::tempdir()?;
        let stage = tempfile::tempdir_in(root.path())?;
        let mut item = fixture(root.path())?;
        let path = root.path().join("small.ytd");
        crate::texture::dictionary_fixture(&path, false, *b"DXT1", 4, 96)?;
        item.textures.push(path.to_string_lossy().into_owned());
        let report = Report::prepare(&[item], [4096; 3], stage.path())?;
        assert_eq!(report.changed, 1);
        assert_eq!(report.files.len(), 2);
        fs::write(path, b"changed")?;
        let dest = root.path().join("stale");
        assert!(report.publish(stage.path(), &dest).is_err());
        assert!(!dest.exists());
        Ok(())
    }

    #[test]
    fn projected_matches_use_staged_bytes_without_removing_rows() -> Result<()> {
        let root = tempfile::tempdir()?;
        let stage = tempfile::tempdir_in(root.path())?;
        let mut original = fixture(root.path())?;
        original.textures.truncate(1);
        original.reserved_textures.clear();
        original.texture_gaps.clear();
        let model = root.path().join("shirt.ydd");
        crate::texture::dictionary_fixture(&model, true, *b"DXT1", 4, 96)?;
        original.model = model.to_string_lossy().into_owned();
        let second = root.path().join("previous").join("copy.ytd");
        pack_scan::stage(Path::new(&original.textures[0]), &second, [4; 3])?;
        let mut copy = original.clone();
        copy.textures[0] = second.to_string_lossy().into_owned();
        let mut items = vec![original, copy];
        let report = Report::prepare(&items, [4; 3], stage.path())?;
        assert_eq!(report.duplicate_rows_before, Some(vec![]));
        assert_eq!(report.duplicate_rows_after, Some(vec![[2, 1]]));
        let dest = root.path().join("accepted");
        relink(&mut items, &report.publish(stage.path(), &dest)?);
        assert_eq!(items.len(), 2);
        assert_eq!(audit::exact_duplicates(&items)?, [(1, 0)].into());
        Ok(())
    }

    #[test]
    fn flags_expensive_and_ineffective_lods() {
        let row = |level, triangles| LodStats {
            level,
            triangles,
            vertices: 0,
        };
        assert_eq!(geometry(&[row(0, 22000), row(2, 23000)]).len(), 3);
        assert!(geometry(&[row(0, 14000), row(1, 4200)]).is_empty());
    }
}
