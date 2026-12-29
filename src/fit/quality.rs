//! Deterministic area-weighted quality metrics and §7 verdict classification.

use super::{
    binding::Bindings,
    bvh::{Surface, triangle_altitude},
    solve::{BodyPair, Settings, eps_for_height, quantile},
};
use glam::DVec3;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub(crate) enum Verdict {
    Ready,
    Review,
    Blocked,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct QualityReport {
    pub(crate) verdict: Verdict,
    pub(crate) direct_bind_coverage: f64,
    pub(crate) sample_count: usize,
    pub(crate) valid_sample_coverage: f64,
    pub(crate) penetrated_area_fraction: f64,
    pub(crate) p95_penetration_mm: f64,
    pub(crate) max_penetration_mm: f64,
    pub(crate) missed_clearance_fraction: f64,
    pub(crate) p95_abs_gap_error_mm: f64,
    pub(crate) edge_stretch_min: f64,
    pub(crate) edge_stretch_p1: f64,
    pub(crate) edge_stretch_p99: f64,
    pub(crate) edge_stretch_max: f64,
    pub(crate) seam_drift_max_mm: f64,
    pub(crate) new_degenerate_faces: usize,
    pub(crate) new_inverted_area_fraction: f64,
    pub(crate) warnings: Vec<String>,
}

struct XorShift64(u64);
impl XorShift64 {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / ((1u64 << 53) as f64))
    }
}

/// Evaluate fitted garment against actual target using deterministic area-weighted
/// sampling (default 20,000 samples, §11) and classify verdict per §7.
pub(crate) fn evaluate_quality(
    original: &Surface,
    fitted_positions: &[DVec3],
    pair: &BodyPair,
    bindings: &Bindings,
    settings: &Settings,
    sample_count: usize,
) -> QualityReport {
    let eps = eps_for_height(settings.ref_height);
    let clearance_m = settings.clearance_mm * 0.001;
    let mut warnings = Vec::new();
    let mut blocked = false;

    // 1. Check finiteness, new degenerates, inversions, and rest areas.
    let nonfinite = fitted_positions.iter().any(|p| !p.is_finite());
    if nonfinite {
        blocked = true;
        warnings.push("Non-finite fitted vertex coordinates".into());
    }

    let mut total_rest_area = 0.0;
    let mut inverted_rest_area = 0.0;
    let mut new_degenerate_faces = 0usize;
    let mut cdf = Vec::with_capacity(original.triangles.len());
    let mut valid_tris = Vec::with_capacity(original.triangles.len());

    for (fi, &tri) in original.triangles.iter().enumerate() {
        if !original.valid_face[fi] {
            continue;
        }
        let [oa, ob, oc] = tri.map(|i| original.positions[i as usize]);
        let rest_area = 0.5 * (ob - oa).cross(oc - oa).length();
        total_rest_area += rest_area;

        let [fa, fb, fc] = tri.map(|i| fitted_positions[i as usize]);
        let alt = triangle_altitude(fa, fb, fc);
        if alt <= eps || !alt.is_finite() {
            new_degenerate_faces += 1;
        } else {
            let new_n = (fb - fa).cross(fc - fa).normalize_or_zero();
            if new_n.dot(original.face_normals[fi]) < 0.0 {
                inverted_rest_area += rest_area;
            }
        }
        valid_tris.push(fi);
        cdf.push(total_rest_area);
    }

    let new_inverted_area_fraction = if total_rest_area > 0.0 {
        inverted_rest_area / total_rest_area
    } else {
        0.0
    };
    if new_degenerate_faces > 0 {
        blocked = true;
        warnings.push(format!("{new_degenerate_faces} newly degenerate faces"));
    }
    if new_inverted_area_fraction >= 0.01 {
        blocked = true;
        warnings.push(format!(
            "Catastrophic inversion: {:.2}% of rest area",
            new_inverted_area_fraction * 100.0
        ));
    } else if new_inverted_area_fraction > 0.0 {
        warnings.push(format!(
            "Local inversion: {:.3}% of rest area",
            new_inverted_area_fraction * 100.0
        ));
    }

    // 2. Edge stretch distribution on nondegenerate rest edges (§10).
    let mut stretches = Vec::new();
    for &tri in &original.triangles {
        for (u, v) in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
            let old_len = original.positions[u as usize].distance(original.positions[v as usize]);
            if old_len > eps {
                let new_len = fitted_positions[u as usize].distance(fitted_positions[v as usize]);
                stretches.push(new_len / old_len);
            }
        }
    }
    let edge_stretch_min = stretches.iter().copied().fold(f64::INFINITY, f64::min);
    let edge_stretch_max = stretches.iter().copied().fold(0.0_f64, f64::max);
    let edge_stretch_p1 = quantile(&mut stretches, 0.01);
    let edge_stretch_p99 = quantile(&mut stretches, 0.99);
    if edge_stretch_p1 < 0.75 || edge_stretch_p99 > 1.35 {
        warnings.push(format!(
            "Edge stretch p1/p99 out of [0.75, 1.35]: [{edge_stretch_p1:.3}, {edge_stretch_p99:.3}]"
        ));
    }
    if edge_stretch_min < 0.5 || edge_stretch_max > 2.0 {
        warnings.push(format!(
            "Extreme edge stretch outside [0.5, 2.0]: [{edge_stretch_min:.3}, {edge_stretch_max:.3}]"
        ));
    }

    // 3. Seam drift across logical equality groups (§10: <= 0.05 mm).
    let mut seam_drift_max_mm = 0.0_f64;
    for members in &bindings.seams.members {
        if members.len() <= 1 {
            continue;
        }
        let p0 = fitted_positions[members[0]];
        for &m in &members[1..] {
            seam_drift_max_mm = seam_drift_max_mm.max(p0.distance(fitted_positions[m]) * 1000.0);
        }
    }
    if seam_drift_max_mm > 0.05 {
        warnings.push(format!("Seam drift {seam_drift_max_mm:.3} mm > 0.05 mm"));
    }

    // 4. Area-weighted surface sampling against actual target BVH (§11).
    let mut rng = XorShift64(0x5EED_F177_2026_0001);
    let mut valid_samples = 0usize;
    let mut penetrating_samples = 0usize;
    let mut missed_clearance = 0usize;
    let mut pen_depths_mm = Vec::new();
    let mut gap_errors_mm = Vec::new();

    if !valid_tris.is_empty() && total_rest_area > 0.0 {
        for _ in 0..sample_count {
            let r = rng.next_f64() * total_rest_area;
            let idx = cdf.partition_point(|&a| a < r).min(valid_tris.len() - 1);
            let fi = valid_tris[idx];
            let tri = original.triangles[fi];
            let mut u = rng.next_f64();
            let mut v = rng.next_f64();
            if u + v > 1.0 {
                u = 1.0 - u;
                v = 1.0 - v;
            }
            let w = 1.0 - u - v;
            let p_orig = original.positions[tri[0] as usize] * w
                + original.positions[tri[1] as usize] * u
                + original.positions[tri[2] as usize] * v;
            let p_fit = fitted_positions[tri[0] as usize] * w
                + fitted_positions[tri[1] as usize] * u
                + fitted_positions[tri[2] as usize] * v;

            let Some(t_hit) = pair.target_bvh.nearest(&pair.target, p_fit, |_| true) else {
                continue;
            };
            if pair.target.is_boundary_hit(&t_hit) {
                continue;
            }
            let n_t = pair.target.contact_pseudonormal(&t_hit);
            if !n_t.is_finite() || n_t.length_squared() < 1e-12 {
                continue;
            }
            let gap = (p_fit - t_hit.point).dot(n_t);
            if !gap.is_finite() {
                continue;
            }
            valid_samples += 1;
            if gap < 0.0 {
                penetrating_samples += 1;
                pen_depths_mm.push((-gap) * 1000.0);
            }
            if gap < clearance_m - 0.00025 {
                missed_clearance += 1;
            }

            if let Some(s_hit) = pair.source_bvh.nearest(&pair.source, p_orig, |_| true)
                && !pair.source.is_boundary_hit(&s_hit)
            {
                let n_s = pair.source.contact_pseudonormal(&s_hit);
                if n_s.length_squared() > 1e-12 {
                    let orig_gap = (p_orig - s_hit.point).dot(n_s);
                    let expected_gap = orig_gap.max(clearance_m);
                    gap_errors_mm.push((gap - expected_gap).abs() * 1000.0);
                }
            }
        }
    }

    let valid_sample_coverage = if sample_count > 0 {
        valid_samples as f64 / sample_count as f64
    } else {
        0.0
    };
    if valid_samples == 0 {
        blocked = true;
        warnings.push("No reliable contact samples to verify penetration or clearance".into());
    } else if valid_samples < sample_count {
        warnings.push(format!(
            "Uncertain target contact: {valid_samples}/{sample_count} reliable samples"
        ));
    }
    if gap_errors_mm.len() < valid_samples {
        warnings.push(format!(
            "Uncertain source gap: {}/{} comparable samples",
            gap_errors_mm.len(),
            valid_samples
        ));
    }
    if bindings.direct_coverage < 0.98 {
        warnings.push(format!(
            "Direct binding covered only {:.2}% of garment groups",
            bindings.direct_coverage * 100.0
        ));
    }
    // Keep the numeric report API. Missing measurements serialize as null,
    // distinct from zero penetration measured on a reliable sample set.
    let (
        penetrated_area_fraction,
        missed_clearance_fraction,
        p95_penetration_mm,
        max_penetration_mm,
    ) = if valid_samples == 0 {
        (f64::NAN, f64::NAN, f64::NAN, f64::NAN)
    } else {
        (
            penetrating_samples as f64 / valid_samples as f64,
            missed_clearance as f64 / valid_samples as f64,
            quantile(&mut pen_depths_mm, 0.95),
            pen_depths_mm.iter().copied().max_by(f64::total_cmp).unwrap_or(0.0),
        )
    };
    let p95_abs_gap_error_mm = if gap_errors_mm.is_empty() {
        f64::NAN
    } else {
        quantile(&mut gap_errors_mm, 0.95)
    };

    if penetrating_samples > 0 {
        warnings.push(format!(
            "Sampled penetration: {:.2}% area, p95={p95_penetration_mm:.2} mm, max={max_penetration_mm:.2} mm",
            penetrated_area_fraction * 100.0
        ));
    }
    if missed_clearance > 0 {
        warnings.push(format!(
            "Missed clearance ({:.2} mm): {:.2}% of valid samples",
            settings.clearance_mm,
            missed_clearance_fraction * 100.0
        ));
    }

    let verdict = if blocked {
        Verdict::Blocked
    } else if !warnings.is_empty() {
        Verdict::Review
    } else {
        Verdict::Ready
    };

    QualityReport {
        verdict,
        direct_bind_coverage: bindings.direct_coverage,
        sample_count,
        valid_sample_coverage,
        penetrated_area_fraction,
        p95_penetration_mm,
        max_penetration_mm,
        missed_clearance_fraction,
        p95_abs_gap_error_mm,
        edge_stretch_min,
        edge_stretch_p1,
        edge_stretch_p99,
        edge_stretch_max,
        seam_drift_max_mm,
        new_degenerate_faces,
        new_inverted_area_fraction,
        warnings,
    }
}
