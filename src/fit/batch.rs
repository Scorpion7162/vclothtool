//! Phase 5: Byte-bounded BodyPair cache and atomic per-item batch fitter (§§7, 9).

use super::{
    export::export_checked_ydd,
    pipeline::{
        ALGO_VERSION, FitReport, PAIR_MAP_VERSION, PairMap, fit_legacy_mesh, prepare_body_pair,
    },
    quality::Verdict,
    solve::{BodyPair, Settings},
};
use crate::{
    outfit::digest,
    pack::Item,
    preview::legacy_mesh::{LegacyMesh, inspect},
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

const DEFAULT_CACHE_BUDGET_BYTES: usize = 256 * 1024 * 1024; // 256 MiB (§9)

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct PairCacheKey {
    pub(crate) source_hashes: Vec<String>,
    pub(crate) target_hashes: Vec<String>,
    pub(crate) map_hash: Option<String>,
    pub(crate) ref_height_bits: u64,
    pub(crate) algo_version: u32,
}

struct CacheEntry {
    key: PairCacheKey,
    pair: Arc<BodyPair>,
    est_bytes: usize,
}

pub(crate) struct BodyPairCache {
    budget_bytes: usize,
    used_bytes: usize,
    entries: VecDeque<CacheEntry>,
}

fn estimate_pair_bytes(pair: &BodyPair) -> usize {
    // The shared 128-bone freemode rig stores ~96 bytes per joint plus
    // required tags. Leave room for partially filled B-tree nodes as well.
    const RIG_ALLOWANCE: usize = 32 * 1024;
    fn vec_bytes<T>(v: &Vec<T>) -> usize {
        v.capacity() * size_of::<T>()
    }
    fn map_bytes<K, V>(m: &HashMap<K, V>) -> usize {
        // Allow for empty buckets at a 7/8 load factor and control bytes.
        (m.capacity() * 8).div_ceil(7) * (size_of::<(K, V)>() + 1) + 16
    }
    let surf_bytes = |s: &super::bvh::Surface| {
        vec_bytes(&s.positions)
            + vec_bytes(&s.triangles)
            + vec_bytes(&s.regions)
            + vec_bytes(&s.vertex_normals)
            + vec_bytes(&s.face_normals)
            + vec_bytes(&s.valid_face)
            + vec_bytes(&s.boundary_vertices)
            + map_bytes(&s.edge_normals)
            + map_bytes(&s.boundary_edges)
    };
    size_of::<BodyPair>()
        + RIG_ALLOWANCE
        + surf_bytes(&pair.source)
        + surf_bytes(&pair.proxy)
        + surf_bytes(&pair.target)
        + pair.source_bvh.heap_bytes()
        + pair.target_bvh.heap_bytes()
}

impl BodyPairCache {
    pub(crate) fn new(budget_bytes: usize) -> Self {
        Self {
            budget_bytes,
            used_bytes: 0,
            entries: VecDeque::new(),
        }
    }

    pub(crate) fn get(&mut self, key: &PairCacheKey) -> Option<Arc<BodyPair>> {
        let pos = self.entries.iter().position(|e| &e.key == key)?;
        let entry = self.entries.remove(pos)?;
        let pair = entry.pair.clone();
        self.entries.push_back(entry);
        Some(pair)
    }

    pub(crate) fn insert(&mut self, key: PairCacheKey, pair: Arc<BodyPair>) {
        let hashes = |v: &Vec<String>| {
            v.capacity() * size_of::<String>() + v.iter().map(String::capacity).sum::<usize>()
        };
        let est = estimate_pair_bytes(&pair)
            + size_of::<CacheEntry>()
            + hashes(&key.source_hashes)
            + hashes(&key.target_hashes)
            + key.map_hash.as_ref().map_or(0, String::capacity);
        if est > self.budget_bytes {
            return;
        }
        if let Some(pos) = self.entries.iter().position(|e| e.key == key)
            && let Some(old) = self.entries.remove(pos)
        {
            self.used_bytes = self.used_bytes.saturating_sub(old.est_bytes);
        }
        while self.used_bytes > self.budget_bytes - est {
            let Some(evicted) = self.entries.pop_front() else {
                break;
            };
            self.used_bytes = self.used_bytes.saturating_sub(evicted.est_bytes);
        }
        self.used_bytes += est;
        self.entries.push_back(CacheEntry {
            key,
            pair,
            est_bytes: est,
        });
    }

    pub(crate) fn used_bytes(&self) -> usize {
        self.used_bytes
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }
}

pub(crate) fn global_pair_cache() -> &'static Mutex<BodyPairCache> {
    static CACHE: OnceLock<Mutex<BodyPairCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BodyPairCache::new(DEFAULT_CACHE_BUDGET_BYTES)))
}

/// Load or fetch a cached `BodyPair` from source/target YDD paths.
pub(crate) fn get_or_prepare_pair(
    source_paths: &[PathBuf],
    target_paths: &[PathBuf],
    saved_map: Option<&PairMap>,
    ref_height: f64,
) -> Result<Arc<BodyPair>> {
    ensure!(
        !source_paths.is_empty(),
        "Select at least one source body YDD"
    );
    ensure!(
        !target_paths.is_empty(),
        "Select at least one target body YDD"
    );

    let mut src_meshes = Vec::with_capacity(source_paths.len());
    for p in source_paths {
        let m = inspect(p).with_context(|| format!("Inspect source body {}", p.display()))?;
        src_meshes.push(m);
    }
    let mut dst_meshes = Vec::with_capacity(target_paths.len());
    for p in target_paths {
        let m = inspect(p).with_context(|| format!("Inspect target body {}", p.display()))?;
        dst_meshes.push(m);
    }
    cached_pair(&src_meshes, &dst_meshes, saved_map, ref_height)
}

/// Validate, key and prepare from the same frozen body reads.
pub(super) fn cached_pair(
    src_meshes: &[LegacyMesh],
    dst_meshes: &[LegacyMesh],
    saved_map: Option<&PairMap>,
    ref_height: f64,
) -> Result<Arc<BodyPair>> {
    let map_hash = if let Some(map) = saved_map {
        ensure!(
            map.version == PAIR_MAP_VERSION && map.algo_version == ALGO_VERSION,
            "Unsupported PairMap schema or algorithm version"
        );
        if let ([source], [target]) = (src_meshes, dst_meshes) {
            ensure!(
                source.sha256 == map.source_hash && target.sha256 == map.target_hash,
                "Stale PairMap: body hashes do not match current source/target"
            );
        }
        let mut hash = Sha256::new();
        serde_json::to_writer(&mut hash, map)?;
        Some(format!("{:x}", hash.finalize()))
    } else {
        None
    };
    let key = PairCacheKey {
        source_hashes: src_meshes.iter().map(|m| m.sha256.clone()).collect(),
        target_hashes: dst_meshes.iter().map(|m| m.sha256.clone()).collect(),
        map_hash,
        ref_height_bits: ref_height.to_bits(),
        algo_version: ALGO_VERSION,
    };

    if let Ok(mut cache) = global_pair_cache().lock()
        && let Some(hit) = cache.get(&key)
    {
        return Ok(hit);
    }

    let pair = Arc::new(prepare_body_pair(
        src_meshes, dst_meshes, saved_map, ref_height,
    )?);
    if let Ok(mut cache) = global_pair_cache().lock() {
        // Another fit may have finished the same pair while we prepared it.
        if let Some(hit) = cache.get(&key) {
            return Ok(hit);
        }
        cache.insert(key, pair.clone());
    }
    Ok(pair)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub(crate) enum BatchStatus {
    Passed,
    Review,
    Failed,
    Skipped,
    Cancelled,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct BatchItemOutcome {
    pub(crate) item_index: usize,
    pub(crate) label: String,
    pub(crate) status: BatchStatus,
    pub(crate) reports: Vec<FitReport>,
    pub(crate) error: Option<String>,
    /// Output files staged inside batch output directory (relative names only for JSON privacy, §7).
    pub(crate) staged_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct BatchReport {
    pub(crate) algo_version: u32,
    pub(crate) elapsed_ms: u64,
    pub(crate) passed: usize,
    pub(crate) review: usize,
    pub(crate) failed: usize,
    pub(crate) skipped: usize,
    pub(crate) cancelled: usize,
    pub(crate) items: Vec<BatchItemOutcome>,
}

impl BatchReport {
    pub(crate) fn require_complete(&self, published: usize) -> Result<()> {
        ensure!(
            self.failed == 0
                && self.cancelled == 0
                && published > 0
                && published == self.passed + self.review
                && published + self.skipped == self.items.len(),
            "Batch fit stopped: {published} fitted, {} awaiting review, {} failed, {} skipped, {} cancelled.{}",
            (self.passed + self.review).saturating_sub(published),
            self.failed,
            self.skipped,
            self.cancelled,
            self.items.iter().find(|row| row.status == BatchStatus::Failed)
                .and_then(|row| row.error.as_ref().map(|err| format!(" Item {} · {err}", row.item_index + 1)))
                .unwrap_or_default(),
        );
        Ok(())
    }
}

pub(crate) type PublishedItem = (usize, PathBuf, Vec<PathBuf>);

/// Approval belongs to this file's final report and bytes, even if another
/// alternate's review keeps the dialog open for a long time.
pub(super) fn review_staged_files(
    files: impl IntoIterator<Item = impl AsRef<Path>>,
    reports: &[FitReport],
    mut review: impl FnMut(usize, &Path, &FitReport) -> bool,
) -> Result<bool> {
    if !reports.iter().any(|r| r.verdict == Verdict::Review) {
        return Ok(true);
    }
    let mut staged = Vec::with_capacity(reports.len());
    for file in files {
        let hash = digest(file.as_ref())?;
        staged.push((file, hash));
    }
    ensure!(staged.len() == reports.len(), "Incomplete staged fit");
    for (part, ((file, _), report)) in staged.iter().zip(reports).enumerate() {
        crate::progress::checkpoint()?;
        if report.verdict == Verdict::Review && !review(part, file.as_ref(), report) {
            return Ok(false);
        }
    }
    for (file, hash) in staged {
        ensure!(
            digest(file.as_ref())? == hash,
            "Fitted file changed during review. Run Fit again."
        );
    }
    Ok(true)
}

/// Fit a batch of `Item`s sequentially with per-item all-or-nothing atomicity
/// across `item.model` and all `item.alternates` (§7, §9).
pub(crate) fn run_batch(
    items: &[(usize, &Item)],
    pair: &BodyPair,
    settings: &Settings,
    output_dir: &Path,
    sample_count: usize,
    mut review_file: impl FnMut(usize, usize, &Path, &FitReport) -> bool,
    cancel: &AtomicBool,
) -> Result<(BatchReport, Vec<PublishedItem>)> {
    let t0 = Instant::now();
    std::fs::create_dir_all(output_dir)?;

    let mut outcomes = Vec::with_capacity(items.len());
    let mut published_paths = Vec::new();
    let (mut passed, mut review, mut failed, mut skipped, mut cancelled) = (0, 0, 0, 0, 0);

    for (position, &(item_idx, item)) in items.iter().enumerate() {
        crate::progress::checkpoint()?;
        crate::progress::report(format_args!(
            "Fitting garment {} of {} · {}",
            position + 1,
            items.len(),
            crate::filename(&item.model)
        ));
        let label = format!("{}_{}_{}", item.gender, item.slot, item.index);
        if cancel.load(Ordering::Acquire) {
            cancelled += 1;
            outcomes.push(BatchItemOutcome {
                item_index: item_idx,
                label,
                status: BatchStatus::Cancelled,
                reports: Vec::new(),
                error: Some("Cancelled".into()),
                staged_files: Vec::new(),
            });
            continue;
        }
        if item.reserved_drawable {
            skipped += 1;
            outcomes.push(BatchItemOutcome {
                item_index: item_idx,
                label,
                status: BatchStatus::Skipped,
                reports: Vec::new(),
                error: Some("Reserved drawable".into()),
                staged_files: Vec::new(),
            });
            continue;
        }

        // Per-item atomic staging: all files ([model] + alternates) must succeed together.
        let item_dir = output_dir.join(format!("item-{item_idx}"));
        let stage = tempfile::tempdir_in(output_dir)?;
        let files: Vec<&str> = std::iter::once(item.model.as_str())
            .chain(item.alternates.iter().map(String::as_str))
            .collect();

        let mut item_reports = Vec::with_capacity(files.len());
        let mut staged_rel = Vec::with_capacity(files.len());
        let mut staged_full = Vec::with_capacity(files.len());
        let mut item_err: Option<String> = None;

        for (fi, file_str) in files.iter().enumerate() {
            crate::progress::checkpoint()?;
            if cancel.load(Ordering::Acquire) {
                break;
            }
            let src_path = Path::new(file_str);
            let orig_name = src_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("garment.ydd");
            let out_name = if fi == 0 {
                orig_name.to_owned()
            } else {
                format!("alt-{fi}-{orig_name}")
            };
            let dest = stage.path().join(&out_name);

            let res = (|| -> Result<FitReport> {
                let mesh = inspect(src_path)?;
                let cand = fit_legacy_mesh(&mesh, pair, settings, sample_count, cancel)?;
                if cand.report.verdict == Verdict::Blocked {
                    anyhow::bail!("Blocked: {}", cand.report.warnings.join("; "));
                }
                ensure!(!cancel.load(Ordering::Acquire), "Fit cancelled");
                let report = export_checked_ydd(&mesh, &cand, settings, Some(src_path), &dest)?;
                ensure!(
                    report.verdict != Verdict::Blocked,
                    "Blocked: {}",
                    report.warnings.join("; ")
                );
                Ok(report)
            })();

            match res {
                Ok(rep) => {
                    item_reports.push(rep);
                    staged_rel.push(format!("item-{item_idx}/{out_name}"));
                    staged_full.push(out_name);
                }
                Err(e) => {
                    item_err = Some(format!("{orig_name} · {e}"));
                    break;
                }
            }
        }

        // Review only fully staged items, and only the final, reopened reports.
        crate::progress::checkpoint()?;
        let needs_review = item_reports.iter().any(|r| r.verdict == Verdict::Review);
        let approved = item_err.is_none()
            && !cancel.load(Ordering::Acquire)
            && review_staged_files(
                staged_full.iter().map(|name| stage.path().join(name)),
                &item_reports,
                |part, path, report| {
                    !cancel.load(Ordering::Acquire) && review_file(item_idx, part, path, report)
                },
            )?;
        crate::progress::checkpoint()?;
        let withheld = if cancel.load(Ordering::Acquire) {
            cancelled += 1;
            Some((BatchStatus::Cancelled, "Cancelled".to_owned()))
        } else if let Some(err) = item_err {
            failed += 1;
            Some((BatchStatus::Failed, err))
        } else if !approved {
            review += 1;
            Some((
                BatchStatus::Review,
                "Requires warning review before publication".to_owned(),
            ))
        } else {
            None
        };
        if let Some((status, error)) = withheld {
            outcomes.push(BatchItemOutcome {
                item_index: item_idx,
                label,
                status,
                reports: item_reports,
                error: Some(error),
                staged_files: Vec::new(),
            });
            continue;
        }

        // A single same-directory rename prevents a failed move leaving half an item.
        ensure!(
            !item_dir.try_exists()?,
            "Batch item destination already exists"
        );
        std::fs::rename(stage.path(), &item_dir)?;
        let model_out = item_dir.join(&staged_full[0]);
        let alt_outs = staged_full[1..]
            .iter()
            .map(|name| item_dir.join(name))
            .collect();
        published_paths.push((item_idx, model_out, alt_outs));

        let status = if needs_review {
            review += 1;
            BatchStatus::Review
        } else {
            passed += 1;
            BatchStatus::Passed
        };
        outcomes.push(BatchItemOutcome {
            item_index: item_idx,
            label,
            status,
            reports: item_reports,
            error: None,
            staged_files: staged_rel,
        });
    }

    let report = BatchReport {
        algo_version: ALGO_VERSION,
        elapsed_ms: t0.elapsed().as_millis() as u64,
        passed,
        review,
        failed,
        skipped,
        cancelled,
        items: outcomes,
    };
    Ok((report, published_paths))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fit::{
        bvh::{RegionWeights, Surface, TriBvh},
        solve::prepare_indexed,
    };
    use glam::DVec3;

    #[test]
    fn cache_charges_both_tree_allocations_against_the_byte_budget() {
        let surface = |faces| {
            Surface::new(
                vec![DVec3::ZERO, DVec3::X, DVec3::Y],
                vec![[0, 1, 2]; faces],
                vec![RegionWeights([1., 0., 0., 0., 0., 0., 0., 0.]); 3],
                1e-9,
            )
        };
        let mut pair = prepare_indexed(surface(1), surface(1), 1e-9).unwrap();
        let initial = estimate_pair_bytes(&pair);
        let small_tree = pair.source_bvh.heap_bytes();
        let large_tree = TriBvh::build(&surface(1024));
        let increase = large_tree.heap_bytes() - small_tree;
        pair.source_bvh = large_tree;
        assert_eq!(estimate_pair_bytes(&pair), initial + increase);
        pair.target_bvh = TriBvh::build(&surface(1024));
        assert_eq!(estimate_pair_bytes(&pair), initial + 2 * increase);
        let mut cache = BodyPairCache::new(initial + increase);
        let key = PairCacheKey {
            source_hashes: vec!["source".into()],
            target_hashes: vec!["target".into()],
            map_hash: None,
            ref_height_bits: 1.9_f64.to_bits(),
            algo_version: ALGO_VERSION,
        };
        cache.insert(key, Arc::new(pair));
        assert_eq!((cache.len(), cache.used_bytes()), (0, 0));
    }
}
