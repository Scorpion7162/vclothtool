//! Phase 1+ multi-LOD pipeline, semantic bone-to-region profiles, PairMap JSON v1,
//! and headless fit orchestration bridging `LegacyMesh` and `fit::solve`.

use super::{
    binding::{Bindings, bind_garment},
    bvh::{NUM_REGIONS, RegionId, RegionWeights, Surface},
    quality::{QualityReport, Verdict, evaluate_quality},
    solve::{
        BodyPair, CorrespondenceMode, Settings, eps_for_height, prepare_indexed, prepare_mapped,
        register_automatic, solve_garment,
    },
};
use crate::preview::legacy_mesh::{BoneMeta, LegacyMesh, Part, PartKey, inspect_bytes};
use anyhow::{Context, Result, bail, ensure};
use glam::{DQuat, DVec3};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Cursor, Read},
    path::Path,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

pub(crate) const ALGO_VERSION: u32 = 1;
pub(crate) const PAIR_MAP_VERSION: u32 = 1;

/// Map verified GTA V freemode skeleton bone tags (from mp_f_freemode_01 / mp_m_freemode_01)
/// to semantic anatomical regions (§4).
pub(crate) fn region_for_bone_tag(tag: u16) -> Option<RegionId> {
    match tag {
        // Pelvis & skirt roll helpers
        11816 | 50201 | 30482 | 3515 | 16562 | 49473 | 52667 | 39785 | 34545 => {
            Some(RegionId::Pelvis)
        }
        // Left thigh + knee + roll
        58271 | 24589 | 23639 | 46078 => Some(RegionId::LeftThigh),
        // Right thigh + knee + roll
        51826 | 20899 | 6442 | 16335 => Some(RegionId::RightThigh),
        // Left calf + foot + toe
        63931 | 4115 | 14201 | 2108 | 65245 | 57717 | 64157 | 60734 => Some(RegionId::LeftCalf),
        // Right calf + foot + toe
        36864 | 45075 | 52301 | 20781 | 35502 | 24806 | 34414 | 62948 => Some(RegionId::RightCalf),
        // Spine, neck, head
        57597 | 23553 | 24816 | 24817 | 24818 | 39317 | 31086 | 12844 | 35731 => {
            Some(RegionId::Torso)
        }
        // Left arm
        64729 | 45509 | 61163 | 18905 | 60309 | 36029 | 51082 | 61007 | 5232 => {
            Some(RegionId::LeftArm)
        }
        // Right arm
        10706 | 40269 | 28252 | 57005 | 28422 | 6286 | 26875 | 43810 | 37119 => {
            Some(RegionId::RightArm)
        }
        // Include the finger and facial helpers from the same validated profile.
        _ => freemode_bones()
            .ok()?
            .iter()
            .find(|b| b.tag == tag)
            .and_then(|b| region_for_freemode_bone_index(b.index)),
    }
}

/// External validated freemode 128-bone index -> RegionId mapping (Phase 0 verified on
/// `mp_f_freemode_01/head_000_r.ydd`) used when non-head YDDs omit an embedded skeleton.
pub(crate) fn region_for_freemode_bone_index(index: u16) -> Option<RegionId> {
    match index {
        1 | 12 | 24 | 28..=33 => Some(RegionId::Pelvis),
        2 | 11 | 13 | 26 => Some(RegionId::LeftThigh),
        14 | 23 | 25 | 27 => Some(RegionId::RightThigh),
        3..=10 => Some(RegionId::LeftCalf),
        15..=22 => Some(RegionId::RightCalf),
        34..=38 | 97..=127 => Some(RegionId::Torso),
        39..=67 => Some(RegionId::LeftArm),
        68..=96 => Some(RegionId::RightArm),
        _ => None,
    }
}

#[test]
fn bundled_freemode_skeleton_for_fitting() {
    assert_eq!(freemode_bones().unwrap().len(), 128);
}

fn freemode_bones() -> Result<&'static [BoneMeta]> {
    // The two bundled freemode heads share the same rest skeleton. Resolve
    // external palettes against actual transforms, not just numeric regions.
    static BONES: OnceLock<Vec<BoneMeta>> = OnceLock::new();
    if let Some(bones) = BONES.get() {
        return Ok(bones);
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(crate::FREEMODE_ZIP))?;
    let mut raw = Vec::new();
    archive
        .by_name("mp_f_freemode_01/head_000_r.ydd")?
        .read_to_end(&mut raw)?;
    let bones = inspect_bytes(&raw)?
        .skeletons
        .into_iter()
        .next()
        .flatten()
        .context("Missing freemode skeleton")?;
    ensure!(bones.len() == 128, "Unsupported freemode skeleton");
    Ok(BONES.get_or_init(|| bones))
}

#[derive(Debug, Clone)]
struct Joint {
    parent: Option<u16>,
    translation: DVec3,
    rotation: DQuat,
    scale: DVec3,
}

impl Joint {
    fn compatible(&self, other: &Self) -> bool {
        self.parent == other.parent
            && self.translation.distance(other.translation) <= 0.0005
            && self.rotation.dot(other.rotation).abs() >= 0.25_f64.to_radians().cos()
            && ((self.scale - other.scale).abs() / self.scale).max_element() <= 0.001
    }
}

/// Only require bones weighted on at least one input and their parent chains.
/// Retain the common optional bones for garments bound after pair preparation.
#[derive(Debug, Clone, Default)]
pub(super) struct RestRig {
    common: Option<BTreeMap<u16, Joint>>,
    required: BTreeSet<u16>,
}

impl RestRig {
    fn include(&mut self, mesh: &LegacyMesh, body: bool) -> Result<()> {
        let finest = mesh.parts.iter().map(|p| p.key.lod).min();
        for (di, skeleton) in mesh.skeletons.iter().enumerate() {
            let mut parts = mesh
                .parts
                .iter()
                .filter(|part| {
                    part.key.drawable as usize == di && (!body || Some(part.key.lod) == finest)
                })
                .peekable();
            if parts.peek().is_none() {
                continue;
            }
            let bones = match skeleton {
                Some(bones) => bones.as_slice(),
                None => freemode_bones()?,
            };
            let mut seen = vec![false; bones.len()];
            for part in parts {
                for (weights, indices) in part.skin_weights.iter().zip(&part.skin_bones) {
                    for (&weight, &index) in weights.iter().zip(indices) {
                        if weight == 0 {
                            continue;
                        }
                        let mut next = Some(index);
                        while let Some(i) = next {
                            let i = i as usize;
                            let bone =
                                bones.get(i).context("Unresolved weighted bone or parent")?;
                            if seen[i] {
                                break;
                            }
                            seen[i] = true;
                            self.required.insert(bone.tag);
                            next = bone.parent;
                        }
                    }
                }
            }
            let mut joints = BTreeMap::new();
            let mut duplicates = BTreeSet::new();
            for bone in bones {
                let joint = Joint {
                    parent: bone.parent.map(|p| bones[p as usize].tag),
                    translation: DVec3::from_array(bone.rest_translation),
                    rotation: DQuat::from_array(bone.rest_rotation).normalize(),
                    scale: DVec3::from_array(bone.rest_scale),
                };
                if joints.insert(bone.tag, joint).is_some() {
                    duplicates.insert(bone.tag);
                }
            }
            joints.retain(|tag, j| {
                !duplicates.contains(tag)
                    && j.translation.is_finite()
                    && j.rotation.is_finite()
                    && j.scale.is_finite()
                    && j.scale.min_element() > 1e-8
            });
            if let Some(common) = &mut self.common {
                common.retain(|tag, j| joints.get(tag).is_some_and(|other| j.compatible(other)));
            } else {
                self.common = Some(joints);
            }
            for tag in &self.required {
                ensure!(
                    self.common.as_ref().is_some_and(|j| j.contains_key(tag)),
                    "Incompatible rest rig: missing, ambiguous or changed bone tag {tag}"
                );
            }
        }
        Ok(())
    }
}

/// Resolve per-vertex normalized `RegionWeights` for a `LegacyMesh` part (§4).
pub(crate) fn resolve_part_regions(mesh: &LegacyMesh, part: &Part) -> Result<Vec<RegionWeights>> {
    let n = part.positions.len();
    ensure!(
        part.skin_weights.len() == n && part.skin_bones.len() == n,
        "Missing or mismatched skin attributes"
    );

    let skel = mesh
        .skeletons
        .get(part.key.drawable as usize)
        .context("Missing drawable skeleton slot")?
        .as_ref();

    let mut out = Vec::with_capacity(n);
    for (vi, (weights, bones)) in part.skin_weights.iter().zip(&part.skin_bones).enumerate() {
        let sum: u32 = weights.iter().map(|&w| u32::from(w)).sum();
        ensure!(
            (253..=257).contains(&sum),
            "Invalid skin weight sum {sum} at vertex {vi} (expected 255±2)"
        );
        let mut acc = [0.0_f64; NUM_REGIONS];
        for (&w, &b) in weights.iter().zip(bones) {
            if w == 0 {
                continue;
            }
            let region = if let Some(bones_meta) = skel {
                let meta = bones_meta
                    .get(b as usize)
                    .with_context(|| format!("Unresolved bone index {b} at vertex {vi}"))?;
                region_for_bone_tag(meta.tag)
            } else {
                region_for_freemode_bone_index(b)
            }
            .with_context(|| format!("Unresolved region for bone {b} at vertex {vi}"))?;
            acc[region as usize] += f64::from(w) / f64::from(sum);
        }
        out.push(RegionWeights(acc).normalized());
    }
    Ok(out)
}

/// Convert a single `LegacyMesh` part into an owned f64 `Surface`.
pub(crate) fn part_to_surface(mesh: &LegacyMesh, part: &Part, eps: f64) -> Result<Surface> {
    let positions: Vec<DVec3> = part
        .positions
        .iter()
        .copied()
        .map(DVec3::from_array)
        .collect();
    let regions = resolve_part_regions(mesh, part)?;
    Ok(Surface::new(
        positions,
        part.triangles.clone(),
        regions,
        eps,
    ))
}

/// Merge the finest populated LOD across one or more `LegacyMesh` body files into one `Surface` (§4 step 3).
pub(crate) fn body_surface_from_meshes(meshes: &[LegacyMesh], eps: f64) -> Result<Surface> {
    let mut positions = Vec::new();
    let mut triangles = Vec::new();
    let mut regions = Vec::new();

    for mesh in meshes {
        let finest_lod = mesh
            .parts
            .iter()
            .map(|p| p.key.lod)
            .min()
            .context("Body YDD has no geometry parts")?;
        for part in mesh.parts.iter().filter(|p| p.key.lod == finest_lod) {
            let base = positions.len() as u32;
            let surf = part_to_surface(mesh, part, eps)?;
            positions.extend(surf.positions);
            regions.extend(surf.regions);
            triangles.extend(
                surf.triangles
                    .into_iter()
                    .map(|[a, b, c]| [a + base, b + base, c + base]),
            );
        }
    }
    ensure!(
        !triangles.is_empty(),
        "Combined body surface has no triangles"
    );
    Ok(Surface::new(positions, triangles, regions, eps))
}

/// Persistent validated body correspondence map (JSON schema v1, §5).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct PairMap {
    pub(crate) version: u32,
    pub(crate) algo_version: u32,
    pub(crate) source_hash: String,
    pub(crate) target_hash: String,
    pub(crate) anchors: Vec<(u32, [f64; 3])>,
}

impl PairMap {
    pub(crate) fn save(&self, path: &Path) -> Result<()> {
        ensure!(
            self.version == PAIR_MAP_VERSION,
            "Unsupported PairMap version"
        );
        let json = serde_json::to_string_pretty(self)?;
        fs::write(path, json).with_context(|| format!("Write map {}", path.display()))
    }

    pub(crate) fn load_and_validate(
        path: &Path,
        expected_source_hash: &str,
        expected_target_hash: &str,
        expected_source_verts: usize,
    ) -> Result<Self> {
        let raw =
            fs::read_to_string(path).with_context(|| format!("Read map {}", path.display()))?;
        let map: Self = serde_json::from_str(&raw).context("Invalid PairMap JSON")?;
        ensure!(
            map.version == PAIR_MAP_VERSION,
            "Unsupported PairMap version {} (expected {})",
            map.version,
            PAIR_MAP_VERSION
        );
        ensure!(
            map.source_hash == expected_source_hash && map.target_hash == expected_target_hash,
            "Stale PairMap: body hashes do not match current source/target"
        );
        ensure!(
            map.anchors.len() == expected_source_verts,
            "PairMap anchor count {} != source vertex count {}",
            map.anchors.len(),
            expected_source_verts
        );
        for (i, &(_, bary)) in map.anchors.iter().enumerate() {
            let sum: f64 = bary.iter().sum();
            ensure!(
                bary.iter()
                    .all(|b| b.is_finite() && *b >= -1e-6 && *b <= 1.0 + 1e-6)
                    && (sum - 1.0).abs() <= 1e-6,
                "Invalid barycentric triple at anchor {i}"
            );
        }
        Ok(map)
    }
}

/// Prepare a `BodyPair` from source/target `LegacyMesh` lists, using an optional
/// validated `PairMap`, indexed fast path, or automatic cross-topology registration (§4).
pub(crate) fn prepare_body_pair(
    source_meshes: &[LegacyMesh],
    target_meshes: &[LegacyMesh],
    saved_map: Option<&PairMap>,
    ref_height: f64,
) -> Result<BodyPair> {
    let eps = eps_for_height(ref_height);
    let source = body_surface_from_meshes(source_meshes, eps)?;
    let target = body_surface_from_meshes(target_meshes, eps)?;

    let mut rig = RestRig::default();
    for mesh in source_meshes.iter().chain(target_meshes) {
        rig.include(mesh, true)?;
    }
    let mut pair = if let Some(map) = saved_map {
        prepare_mapped(source, target, &map.anchors, eps)?
    } else if source.positions.len() == target.positions.len()
        && source.triangles == target.triangles
    {
        let partitions = |meshes: &[LegacyMesh]| {
            meshes
                .iter()
                .enumerate()
                .flat_map(|(file, m)| {
                    let finest = m.parts.iter().map(|p| p.key.lod).min();
                    m.parts
                        .iter()
                        .filter(move |p| Some(p.key.lod) == finest)
                        .map(move |p| {
                            (
                                file,
                                p.key.drawable,
                                p.key.model,
                                p.key.geometry,
                                p.positions.len(),
                                p.triangles.len(),
                            )
                        })
                })
                .collect::<Vec<_>>()
        };
        ensure!(
            partitions(source_meshes) == partitions(target_meshes),
            "Indexed pairing requires matching body part partitions"
        );
        prepare_indexed(source, target, eps)?
    } else {
        register_automatic(source, target, eps)?
    };
    pair.rig = rig;
    Ok(pair)
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct PartFitSummary {
    pub(crate) drawable: u32,
    pub(crate) lod: u8,
    pub(crate) model: u32,
    pub(crate) geometry: u32,
    pub(crate) vertex_count: usize,
    pub(crate) triangle_count: usize,
    pub(crate) quality: QualityReport,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct FitReport {
    pub(crate) algo_version: u32,
    pub(crate) garment_sha256: String,
    pub(crate) correspondence_mode: String,
    pub(crate) strength: f64,
    pub(crate) clearance_mm: f64,
    pub(crate) verdict: Verdict,
    pub(crate) elapsed_ms: u64,
    pub(crate) parts: Vec<PartFitSummary>,
    pub(crate) warnings: Vec<String>,
}

pub(crate) struct FitCandidate<'pair> {
    pub(super) pair: &'pair BodyPair,
    pub(super) settings: Settings,
    /// Fitted positions per `mesh.parts` index.
    pub(crate) part_positions: Vec<Vec<DVec3>>,
    pub(crate) bindings: Vec<Bindings>,
    pub(crate) report: FitReport,
}

/// Fit every populated level and geometry in `mesh` independently against `pair` (§6.5).
pub(crate) fn fit_legacy_mesh<'pair>(
    mesh: &LegacyMesh,
    pair: &'pair BodyPair,
    settings: &Settings,
    sample_count: usize,
    cancel: &AtomicBool,
) -> Result<FitCandidate<'pair>> {
    let t0 = Instant::now();
    let eps = eps_for_height(settings.ref_height);
    pair.rig.clone().include(mesh, false)?;

    let mut part_positions: Vec<Vec<DVec3>> = Vec::with_capacity(mesh.parts.len());
    let mut bindings_all = Vec::with_capacity(mesh.parts.len());
    let mut summaries = Vec::with_capacity(mesh.parts.len());
    let mut overall_verdict = Verdict::Ready;
    let mut warnings = Vec::new();

    // Track shared physical stream goals to reject incompatible writes (> 0.1 mm, §6.5).
    let mut stream_goals: BTreeMap<usize, usize> = BTreeMap::new();

    for part in &mesh.parts {
        crate::progress::checkpoint()?;
        if cancel.load(Ordering::Acquire) {
            bail!("Fit cancelled");
        }
        let surf = part_to_surface(mesh, part, eps)?;
        let bindings = bind_garment(
            &surf,
            &pair.source,
            &pair.source_bvh,
            &pair.proxy,
            settings.ref_height,
            eps,
        );
        let mut fitted = solve_garment(&surf, pair, &bindings, settings, cancel)?;

        if let Some(&index) = stream_goals.get(&part.stream) {
            let prev = &part_positions[index];
            ensure!(
                prev.len() == fitted.len(),
                "Shared stream {} vertex count mismatch",
                part.stream
            );
            let max_diff_mm = prev
                .iter()
                .zip(&fitted)
                .map(|(a, b)| a.distance(*b) * 1000.0)
                .fold(0.0_f64, f64::max);
            ensure!(
                max_diff_mm <= 0.1,
                "Incompatible goals on shared physical stream {} ({max_diff_mm:.3} mm > 0.1 mm)",
                part.stream
            );
            // The writer patches a physical stream once. Use those same
            // positions for every alias's bounds and quality checks.
            fitted.copy_from_slice(prev);
        } else {
            stream_goals.insert(part.stream, part_positions.len());
        }

        let quality = evaluate_quality(&surf, &fitted, pair, &bindings, settings, sample_count);
        overall_verdict = match (overall_verdict, quality.verdict) {
            (Verdict::Blocked, _) | (_, Verdict::Blocked) => Verdict::Blocked,
            (Verdict::Review, _) | (_, Verdict::Review) => Verdict::Review,
            _ => Verdict::Ready,
        };
        for w in &quality.warnings {
            warnings.push(format!(
                "LOD {} geo {}: {w}",
                part.key.lod, part.key.geometry
            ));
        }

        summaries.push(PartFitSummary {
            drawable: part.key.drawable,
            lod: part.key.lod,
            model: part.key.model,
            geometry: part.key.geometry,
            vertex_count: part.positions.len(),
            triangle_count: part.triangles.len(),
            quality,
        });
        part_positions.push(fitted);
        bindings_all.push(bindings);
    }

    let mode_str = match pair.diagnostics.mode {
        CorrespondenceMode::Indexed => "indexed",
        CorrespondenceMode::Mapped => "mapped",
        CorrespondenceMode::AutoRegistered => "auto_registered",
    };

    let report = FitReport {
        algo_version: ALGO_VERSION,
        garment_sha256: mesh.sha256.clone(),
        correspondence_mode: mode_str.to_owned(),
        strength: settings.strength,
        clearance_mm: settings.clearance_mm,
        verdict: overall_verdict,
        elapsed_ms: t0.elapsed().as_millis() as u64,
        parts: summaries,
        warnings,
    };

    Ok(FitCandidate {
        pair,
        settings: settings.clone(),
        part_positions,
        bindings: bindings_all,
        report,
    })
}

pub(crate) fn part_key_of(s: &PartFitSummary) -> PartKey {
    PartKey {
        drawable: s.drawable,
        lod: s.lod,
        model: s.model,
        geometry: s.geometry,
    }
}
