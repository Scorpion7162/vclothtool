//! Correspondence (indexed, mapped, automatic registration), offset transport,
//! graph regularization, continuation, and MVP vertex contact correction (§§4, 6).

use super::{
    binding::Bindings,
    bvh::{NUM_REGIONS, Surface, TriBvh, build_adjacency, triangle_altitude},
};
use anyhow::{Result, bail, ensure};
use glam::{DQuat, DVec3};
use std::{
    cmp::Ordering,
    collections::BinaryHeap,
    sync::atomic::{AtomicBool, Ordering as AtomicOrdering},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CorrespondenceMode {
    Indexed,
    Mapped,
    AutoRegistered,
}

#[derive(Debug, Clone)]
pub(crate) struct PairDiagnostics {
    pub(crate) mode: CorrespondenceMode,
    pub(crate) forward_p95_mm: f64,
    pub(crate) forward_max_mm: f64,
    pub(crate) reverse_p95_mm: f64,
    pub(crate) reverse_max_mm: f64,
    pub(crate) roundtrip_p95_mm: Option<f64>,
}

#[derive(Debug, Clone)]
pub(crate) struct BodyPair {
    pub(super) rig: super::pipeline::RestRig,
    pub(crate) source: Surface,
    pub(crate) proxy: Surface,
    pub(crate) target: Surface,
    pub(crate) source_bvh: TriBvh,
    pub(crate) target_bvh: TriBvh,
    pub(crate) diagnostics: PairDiagnostics,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Settings {
    pub(crate) strength: f64,
    pub(crate) clearance_mm: f64,
    pub(crate) active_regions: [bool; NUM_REGIONS],
    pub(crate) pinned_vertices: Vec<usize>,
    pub(crate) ref_height: f64,
    /// Phase 4 enhanced contact pass (midpoint+centroid sampling, up to 12 passes,
    /// 0.1 neighbor relaxation, 15 mm cumulative cap relative to goal).
    pub(crate) enhanced_contact: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            strength: 1.0,
            clearance_mm: 2.0,
            active_regions: [true; NUM_REGIONS],
            pinned_vertices: Vec::new(),
            ref_height: 1.9044, // Verified mp_f_freemode_01 height in metres.
            enhanced_contact: false,
        }
    }
}

pub(crate) fn eps_for_height(ref_height: f64) -> f64 {
    (1e-7 * ref_height).max(1e-9)
}

/// Select the rounded order statistic in place. Other entries remain unordered.
pub(super) fn quantile(values: &mut [f64], q: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let idx = ((values.len() - 1) as f64 * q.clamp(0.0, 1.0)).round() as usize;
    *values.select_nth_unstable_by(idx, f64::total_cmp).1
}

fn surface_distances_mm(a: &Surface, b: &Surface, b_bvh: &TriBvh) -> (f64, f64) {
    let mut dists =
        Vec::with_capacity(a.positions.len() + 4 * (a.triangles.len() - a.degenerate_faces));
    for &p in &a.positions {
        if let Some(hit) = b_bvh.nearest(b, p, |_| true) {
            dists.push(hit.dist_sq.sqrt() * 1000.0);
        }
    }
    for (fi, &tri) in a.triangles.iter().enumerate() {
        if !a.valid_face[fi] {
            continue;
        }
        let p0 = a.positions[tri[0] as usize];
        let p1 = a.positions[tri[1] as usize];
        let p2 = a.positions[tri[2] as usize];
        for sample in [
            (p0 + p1) * 0.5,
            (p1 + p2) * 0.5,
            (p2 + p0) * 0.5,
            (p0 + p1 + p2) / 3.0,
        ] {
            if let Some(hit) = b_bvh.nearest(b, sample, |_| true) {
                dists.push(hit.dist_sq.sqrt() * 1000.0);
            }
        }
    }
    let p95 = quantile(&mut dists, 0.95);
    let max = dists.iter().copied().max_by(f64::total_cmp).unwrap_or(0.0);
    (p95, max)
}

/// Validate and build an indexed BodyPair (§4 step 4).
pub(crate) fn prepare_indexed(source: Surface, target: Surface, eps: f64) -> Result<BodyPair> {
    ensure!(
        source.positions.len() == target.positions.len(),
        "Indexed pairing requires equal vertex counts"
    );
    ensure!(
        source.triangles == target.triangles,
        "Indexed pairing requires identical ordered triangle indices"
    );
    ensure!(!source.triangles.is_empty(), "Empty body surface");

    for (vi, (sr, tr)) in source.regions.iter().zip(&target.regions).enumerate() {
        ensure!(
            !sr.side_contradiction(*tr)
                && sr.dominant_region().is_some()
                && sr.dominant_region() == tr.dominant_region(),
            "Indexed pairing failed: incompatible anatomical regions at vertex {vi}"
        );
    }

    // Check for collapsed faces, reversals, or implausible edge ratios.
    for (fi, &tri) in source.triangles.iter().enumerate() {
        if !source.valid_face[fi] {
            continue;
        }
        let [sa, sb, sc] = tri.map(|i| source.positions[i as usize]);
        let [ta, tb, tc] = tri.map(|i| target.positions[i as usize]);
        ensure!(
            triangle_altitude(ta, tb, tc) > eps,
            "Indexed target collapses valid source face {fi}"
        );
        let sn = source.face_normals[fi];
        let tn = target.face_normals[fi];
        ensure!(
            sn.dot(tn) > 0.0,
            "Indexed target reverses orientation on face {fi}"
        );
        for (u, v) in [(sa, sb), (sb, sc), (sc, sa)]
            .into_iter()
            .zip([(ta, tb), (tb, tc), (tc, ta)])
        {
            let sl = u.0.distance(u.1);
            let tl = v.0.distance(v.1);
            if sl > eps {
                let ratio = tl / sl;
                ensure!(
                    (0.1..=10.0).contains(&ratio),
                    "Implausible edge ratio {ratio:.3} on indexed face {fi}"
                );
            }
        }
    }

    let source_bvh = TriBvh::build(&source);
    let target_bvh = TriBvh::build(&target);
    let proxy = target.clone();
    Ok(BodyPair {
        rig: Default::default(),
        source,
        proxy,
        target,
        source_bvh,
        target_bvh,
        diagnostics: PairDiagnostics {
            mode: CorrespondenceMode::Indexed,
            forward_p95_mm: 0.0,
            forward_max_mm: 0.0,
            reverse_p95_mm: 0.0,
            reverse_max_mm: 0.0,
            roundtrip_p95_mm: Some(0.0),
        },
    })
}

/// Validate per-source-vertex `(target_face, bary)` anchors and build a mapped BodyPair (§4 step 5).
pub(crate) fn prepare_mapped(
    source: Surface,
    target: Surface,
    anchors: &[(u32, [f64; 3])],
    eps: f64,
) -> Result<BodyPair> {
    prepare_mapped_with_bvh(source, target, anchors, eps, None)
}

fn prepare_mapped_with_bvh(
    source: Surface,
    target: Surface,
    anchors: &[(u32, [f64; 3])],
    eps: f64,
    existing_target_bvh: Option<TriBvh>,
) -> Result<BodyPair> {
    ensure!(
        anchors.len() == source.positions.len(),
        "Anchor count must match source vertex count"
    );
    let mut proxy_pos = Vec::with_capacity(source.positions.len());
    for (vi, &(face, bary)) in anchors.iter().enumerate() {
        ensure!(
            (face as usize) < target.triangles.len() && target.valid_face[face as usize],
            "Invalid target face {face} for source vertex {vi}"
        );
        let sum: f64 = bary.iter().sum();
        ensure!(
            bary.iter()
                .all(|b| b.is_finite() && *b >= -1e-6 && *b <= 1.0 + 1e-6)
                && (sum - 1.0).abs() <= 1e-5,
            "Invalid barycentric weights for source vertex {vi}"
        );
        let t_reg = target.face_region(face, bary);
        ensure!(
            !source.regions[vi].side_contradiction(t_reg)
                && source.regions[vi].dominant_region().is_some()
                && t_reg.dominant_region().is_some()
                && source.regions[vi].l1_distance(t_reg) <= 1.0,
            "Mapped anchor {vi} has incompatible anatomical regions"
        );
        proxy_pos.push(target.eval_point(face, bary));
    }

    let proxy = Surface::new(
        proxy_pos,
        source.triangles.clone(),
        source.regions.clone(),
        eps,
    );
    for (fi, &valid) in source.valid_face.iter().enumerate() {
        if !valid {
            continue;
        }
        ensure!(
            proxy.valid_face[fi],
            "Mapped proxy collapses valid source face {fi}"
        );
        ensure!(
            source.face_normals[fi].dot(proxy.face_normals[fi]) > 0.0,
            "Mapped proxy flips valid source face {fi}"
        );
    }

    let source_bvh = TriBvh::build(&source);
    let target_bvh = existing_target_bvh.unwrap_or_else(|| TriBvh::build(&target));
    let proxy_bvh = TriBvh::build(&proxy);

    let (fwd_p95, fwd_max) = surface_distances_mm(&proxy, &target, &target_bvh);
    let (rev_p95, rev_max) = surface_distances_mm(&target, &proxy, &proxy_bvh);
    ensure!(
        fwd_p95 <= 2.0 && fwd_max <= 5.0 && rev_p95 <= 2.0 && rev_max <= 5.0,
        "Mapped proxy fidelity failed (fwd p95={fwd_p95:.2}mm max={fwd_max:.2}mm, rev p95={rev_p95:.2}mm max={rev_max:.2}mm)"
    );

    Ok(BodyPair {
        rig: Default::default(),
        source,
        proxy,
        target,
        source_bvh,
        target_bvh,
        diagnostics: PairDiagnostics {
            mode: CorrespondenceMode::Mapped,
            forward_p95_mm: fwd_p95,
            forward_max_mm: fwd_max,
            reverse_p95_mm: rev_p95,
            reverse_max_mm: rev_max,
            roundtrip_p95_mm: None,
        },
    })
}

/// Rest edge weights stay constant through registration and continuation steps.
fn smoothing_weights(adj: &[Vec<(usize, f64)>]) -> Vec<Vec<(usize, f64)>> {
    let mut lens = Vec::new();
    adj.iter()
        .map(|nbrs| {
            if nbrs.is_empty() {
                return Vec::new();
            }
            lens.clear();
            lens.extend(nbrs.iter().map(|&(_, l)| l));
            let med = quantile(&mut lens, 0.5).max(1e-9);
            let min_len = 0.25 * med;
            let raw: Vec<(usize, f64)> = nbrs
                .iter()
                .map(|&(j, l)| (j, 1.0 / l.max(min_len)))
                .collect();
            let sum: f64 = raw.iter().map(|&(_, w)| w).sum();
            if sum <= 1e-18 {
                Vec::new()
            } else {
                raw.into_iter().map(|(j, w)| (j, w / sum)).collect()
            }
        })
        .collect()
}

/// Smooth vertex displacements on a surface graph (2-4 Jacobi iterations, §6.3).
fn smooth_displacements(
    disps: &mut [DVec3],
    weights: &[Vec<(usize, f64)>],
    pinned: &[bool],
    iterations: usize,
    lambda: f64,
) {
    let n = disps.len();
    let d0 = disps.to_vec();
    let mut scratch = vec![DVec3::ZERO; n];
    for pass in 0..iterations {
        let (cur, next) = if pass % 2 == 0 {
            (&disps[..], &mut scratch[..])
        } else {
            (&scratch[..], &mut disps[..])
        };
        for i in 0..n {
            if pinned[i] || weights[i].is_empty() {
                next[i] = if pinned[i] { DVec3::ZERO } else { d0[i] };
                continue;
            }
            let mut avg = DVec3::ZERO;
            for &(j, w) in &weights[i] {
                avg += cur[j] * w;
            }
            next[i] = (d0[i] + avg * lambda) / (1.0 + lambda);
        }
    }
    if iterations % 2 != 0 {
        disps.copy_from_slice(&scratch);
    }
}

fn region_stats(surface: &Surface) -> [(DVec3, DVec3, bool); NUM_REGIONS] {
    let mut out = [(DVec3::ZERO, DVec3::ONE, false); NUM_REGIONS];
    for r in 0..NUM_REGIONS {
        let mut w_sum = 0.0;
        let mut centroid = DVec3::ZERO;
        let mut xs = Vec::new();
        let mut ys = Vec::new();
        let mut zs = Vec::new();
        for (i, &p) in surface.positions.iter().enumerate() {
            let w = surface.regions[i].0[r];
            if w > 0.05 {
                w_sum += w;
                centroid += p * w;
                xs.push(p.x);
                ys.push(p.y);
                zs.push(p.z);
            }
        }
        if w_sum > 1e-6 && xs.len() >= 3 {
            centroid /= w_sum;
            let ex = (quantile(&mut xs, 0.95) - quantile(&mut xs, 0.05)).max(0.0);
            let ey = (quantile(&mut ys, 0.95) - quantile(&mut ys, 0.05)).max(0.0);
            let ez = (quantile(&mut zs, 0.95) - quantile(&mut zs, 0.05)).max(0.0);
            out[r] = (centroid, DVec3::new(ex, ey, ez), true);
        }
    }
    out
}

fn register_one_way(
    src: &Surface,
    dst: &Surface,
    dst_bvh: &TriBvh,
    eps: f64,
) -> Result<Vec<(u32, [f64; 3])>> {
    let src_stats = region_stats(src);
    let dst_stats = region_stats(dst);
    let weights = smoothing_weights(&build_adjacency(&src.positions, &src.triangles));
    let pinned = vec![false; src.positions.len()];

    // §4 step 6: seed source positions by region-local centroid translation + clamped extent ratios.
    let mut pos: Vec<DVec3> = src
        .positions
        .iter()
        .enumerate()
        .map(|(i, &p)| {
            let rw = src.regions[i];
            let mut sum_w = 0.0;
            let mut blended = DVec3::ZERO;
            for r in 0..NUM_REGIONS {
                let w = rw.0[r];
                if w > 1e-6 && src_stats[r].2 && dst_stats[r].2 {
                    let (sc, se, _) = src_stats[r];
                    let (dc, de, _) = dst_stats[r];
                    let scale = DVec3::new(
                        if se.x > 1e-4 {
                            (de.x / se.x).clamp(0.6, 1.8)
                        } else {
                            1.0
                        },
                        if se.y > 1e-4 {
                            (de.y / se.y).clamp(0.6, 1.8)
                        } else {
                            1.0
                        },
                        if se.z > 1e-4 {
                            (de.z / se.z).clamp(0.6, 1.8)
                        } else {
                            1.0
                        },
                    );
                    blended += (dc + (p - sc) * scale) * w;
                    sum_w += w;
                }
            }
            if sum_w > 1e-6 { blended / sum_w } else { p }
        })
        .collect();

    // §4 step 7: up to 20 region-restricted nearest-triangle iterations.
    let max_step = 0.030; // 30 mm per iteration
    let mut normals = vec![DVec3::ZERO; pos.len()];
    let mut disps = vec![DVec3::ZERO; pos.len()];
    let mut next_pos = vec![DVec3::ZERO; pos.len()];
    for _iter in 0..20 {
        Surface::compute_vertex_normals(&pos, &src.triangles, eps, &mut normals, |_, _, _| {});
        for i in 0..pos.len() {
            let p = pos[i];
            let n = normals[i];
            let s_reg = src.regions[i];
            let filter = |fi: u32| -> bool {
                let d_reg = dst.face_region(fi, [1.0 / 3.0; 3]);
                if s_reg.side_contradiction(d_reg) {
                    return false;
                }
                if n.length_squared() > 1e-12 && dst.face_normals[fi as usize].dot(n) < 0.5 {
                    return false;
                }
                true
            };
            let proposed = if let Some(hit) = dst_bvh.nearest(dst, p, filter) {
                let mut delta = hit.point - p;
                let len = delta.length();
                if len > max_step {
                    delta *= max_step / len;
                }
                p + delta * 0.35
            } else {
                p
            };
            disps[i] = proposed - src.positions[i];
        }
        // Apply 2 smoothing passes to displacement from original source body.
        smooth_displacements(&mut disps, &weights, &pinned, 2, 0.35);
        for i in 0..pos.len() {
            next_pos[i] = src.positions[i] + disps[i];
        }

        // Backtrack flips if any valid face inverted.
        let mut alpha = 1.0;
        for attempt in 0..=6 {
            if valid_step(src, &next_pos, eps) {
                break;
            }
            ensure!(
                attempt < 6,
                "Registration collapsed or inverted a body face"
            );
            alpha *= 0.5;
            for i in 0..pos.len() {
                next_pos[i] = pos[i].lerp(src.positions[i] + disps[i], alpha);
            }
        }

        let max_change = pos
            .iter()
            .zip(&next_pos)
            .map(|(&a, &b)| a.distance(b))
            .fold(0.0_f64, f64::max);
        std::mem::swap(&mut pos, &mut next_pos);
        if max_change < 0.00005 {
            break; // 0.05 mm stop criterion
        }
    }

    // Final projection to store (face_id, bary) anchors.
    let mut anchors = Vec::with_capacity(pos.len());
    for (i, &p) in pos.iter().enumerate() {
        let s_reg = src.regions[i];
        let hit = dst_bvh
            .nearest(dst, p, |fi| {
                !s_reg.side_contradiction(dst.face_region(fi, [1.0 / 3.0; 3]))
            })
            .or_else(|| dst_bvh.nearest(dst, p, |_| true))
            .ok_or_else(|| anyhow::anyhow!("Target surface has no valid triangles"))?;
        anchors.push((hit.face, hit.bary));
    }

    Ok(anchors)
}

/// Automatic cross-topology registration (§4 steps 6–7) with reverse round-trip drift check.
pub(crate) fn register_automatic(source: Surface, target: Surface, eps: f64) -> Result<BodyPair> {
    let target_bvh = TriBvh::build(&target);

    let fwd_anchors = register_one_way(&source, &target, &target_bvh, eps)?;
    let mut pair = prepare_mapped_with_bvh(source, target, &fwd_anchors, eps, Some(target_bvh))?;

    // Reverse registration for round-trip drift check (§4 step 7: initial p95 <= 5 mm).
    let rev_anchors = register_one_way(&pair.target, &pair.source, &pair.source_bvh, eps)?;
    let mut rt_drifts_mm = Vec::with_capacity(pair.source.positions.len());
    for (vi, &(t_face, t_bary)) in fwd_anchors.iter().enumerate() {
        let t_tri = pair.target.triangles[t_face as usize];
        let mut back = DVec3::ZERO;
        for k in 0..3 {
            let (s_face, s_bary) = rev_anchors[t_tri[k] as usize];
            back += pair.source.eval_point(s_face, s_bary) * t_bary[k];
        }
        rt_drifts_mm.push(pair.source.positions[vi].distance(back) * 1000.0);
    }
    let rt_p95 = quantile(&mut rt_drifts_mm, 0.95);
    ensure!(
        rt_p95 <= 5.0,
        "Automatic registration round-trip drift too high: p95 = {rt_p95:.2} mm (limit 5.0 mm)"
    );

    pair.diagnostics.mode = CorrespondenceMode::AutoRegistered;
    pair.diagnostics.roundtrip_p95_mm = Some(rt_p95);
    Ok(pair)
}

fn shortest_arc_quat(n: DVec3, n_prime: DVec3) -> Result<DQuat> {
    let dot = n.dot(n_prime);
    ensure!(dot > -0.95, "Near-opposite body normals during transport");
    let c = n.cross(n_prime);
    let q = DQuat::from_xyzw(c.x, c.y, c.z, 1.0 + dot);
    Ok(q.normalize())
}

fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[derive(Copy, Clone)]
struct DijkEntry {
    dist: f64,
    node: usize,
}
impl PartialEq for DijkEntry {
    fn eq(&self, other: &Self) -> bool {
        self.dist.to_bits() == other.dist.to_bits() && self.node == other.node
    }
}
impl Eq for DijkEntry {}
impl Ord for DijkEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .dist
            .total_cmp(&self.dist)
            .then_with(|| other.node.cmp(&self.node))
    }
}
impl PartialOrd for DijkEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Compute per-group mobility `alpha = strength * mask` with 25 mm Dijkstra feathering (§6.2).
fn compute_group_alpha(bindings: &Bindings, settings: &Settings) -> (Vec<f64>, Vec<bool>) {
    let ng = bindings.seams.members.len();
    let mut pinned = vec![false; ng];
    for &pv in &settings.pinned_vertices {
        if let Some(&g) = bindings.seams.group_of.get(pv) {
            pinned[g] = true;
        }
    }

    let full_body = settings.active_regions.iter().all(|&a| a);
    let mut raw_mask = vec![0.0_f64; ng];
    for g in 0..ng {
        if pinned[g] {
            raw_mask[g] = 0.0;
        } else if full_body {
            raw_mask[g] = 1.0;
        } else {
            let reg = bindings.groups[g].source_region;
            let sum: f64 = (0..NUM_REGIONS)
                .filter(|&r| settings.active_regions[r])
                .map(|r| reg.0[r])
                .sum();
            raw_mask[g] = sum.clamp(0.0, 1.0);
        }
    }

    // Feather inside selected support using multi-source Dijkstra from excluded boundary (25 mm).
    let mut mask = raw_mask.clone();
    if !full_body || pinned.iter().any(|&p| p) {
        let mut dist = vec![f64::INFINITY; ng];
        let mut heap = BinaryHeap::new();
        for g in 0..ng {
            if raw_mask[g] <= 1e-6 {
                dist[g] = 0.0;
                heap.push(DijkEntry { dist: 0.0, node: g });
            }
        }
        while let Some(DijkEntry { dist: d, node: u }) = heap.pop() {
            if d > dist[u] {
                continue;
            }
            for &(v, w) in &bindings.seams.adjacency[u] {
                let nd = d + w;
                if nd < dist[v] && nd <= 0.030 {
                    dist[v] = nd;
                    heap.push(DijkEntry { dist: nd, node: v });
                }
            }
        }
        for g in 0..ng {
            if raw_mask[g] > 1e-6 && dist[g].is_finite() {
                mask[g] = raw_mask[g] * smoothstep(0.0, 0.025, dist[g]);
            }
        }
    }

    let alpha: Vec<f64> = mask
        .into_iter()
        .map(|m| (settings.strength * m).clamp(0.0, 1.0))
        .collect();
    (alpha, pinned)
}

/// Evaluate raw transported displacement for each logical group given a proxy surface.
fn transport_displacements(
    garment: &Surface,
    proxy: &Surface,
    bindings: &Bindings,
    alpha: &[f64],
) -> Result<Vec<DVec3>> {
    let ng = bindings.seams.members.len();
    let mut disps = vec![DVec3::ZERO; ng];
    let mut filled = vec![false; ng];

    for g in 0..ng {
        let b = &bindings.groups[g];
        if b.confidence > 0.5 {
            let rep = bindings.seams.members[g][0];
            let x = garment.positions[rep];
            let q = b.source_point;
            let n = b.source_normal;
            let q_prime = proxy.eval_point(b.face, b.bary);
            let n_prime = proxy.interpolated_normal(b.face, b.bary);
            let d = x - q;
            let h = d.dot(n);
            let tau = d - n * h;
            let r = shortest_arc_quat(n, n_prime)?;
            let y = q_prime + (r * tau) + n_prime * h;
            disps[g] = y - x;
            filled[g] = true;
        }
    }

    // §6.1: fill uncertain anchors from accepted neighbors via up to 12 rings of Jacobi propagation.
    if filled.iter().any(|&f| !f) {
        let mut next_d = disps.clone();
        let mut next_f = filled.clone();
        for _ring in 0..12 {
            let mut any_new = false;
            for g in 0..ng {
                if filled[g] {
                    continue;
                }
                let mut sum_w = 0.0;
                let mut sum_d = DVec3::ZERO;
                for &(nbr, len) in &bindings.seams.adjacency[g] {
                    if filled[nbr] {
                        let w = 1.0 / len.max(1e-6);
                        sum_w += w;
                        sum_d += disps[nbr] * w;
                    }
                }
                if sum_w > 0.0 {
                    next_d[g] = sum_d / sum_w;
                    next_f[g] = true;
                    any_new = true;
                }
            }
            disps.copy_from_slice(&next_d);
            filled.copy_from_slice(&next_f);
            if !any_new || filled.iter().all(|&f| f) {
                break;
            }
        }
    }

    // Check that all active groups are filled.
    for g in 0..ng {
        if alpha[g] > 1e-9 && !filled[g] {
            bail!("Unfilled active garment group {g} after 12 propagation rings");
        }
        disps[g] *= alpha[g];
    }

    Ok(disps)
}

fn valid_face_step([a, b, c]: [DVec3; 3], rest_normal: DVec3, eps: f64) -> bool {
    let altitude = triangle_altitude(a, b, c);
    altitude.is_finite() && altitude > eps && (b - a).cross(c - a).dot(rest_normal) > 0.0
}

fn valid_step(rest: &Surface, positions: &[DVec3], eps: f64) -> bool {
    rest.triangles.iter().enumerate().all(|(fi, &tri)| {
        !rest.valid_face[fi]
            || valid_face_step(
                tri.map(|v| positions[v as usize]),
                rest.face_normals[fi],
                eps,
            )
    })
}

struct ContactSolver<'a> {
    garment: &'a Surface,
    bindings: &'a Bindings,
    alpha: &'a [f64],
    group_faces: &'a [Vec<usize>],
    clearance_m: f64,
    eps: f64,
    enhanced: bool,
    cancel: &'a AtomicBool,
}

impl ContactSolver<'_> {
    /// Apply contact correction against target BVH (§6.4).
    /// MVP mode: vertex contacts, up to 4 passes.
    /// Enhanced mode (Phase 4): vertex + edge midpoint + face centroid contacts,
    /// barycentric mobility distribution, up to 12 passes with 0.1 neighbor relaxation
    /// and 15 mm cumulative cap relative to the regularized goal.
    fn solve_mvp_contact(
        &self,
        positions: &mut [DVec3],
        goal_positions: &[DVec3],
        target: &Surface,
        target_bvh: &TriBvh,
    ) -> Result<()> {
        let Self {
            garment,
            bindings,
            alpha,
            group_faces,
            clearance_m,
            eps,
            enhanced,
            cancel,
        } = *self;
        let ng = bindings.seams.members.len();
        let max_step = 0.003; // 3 mm per pass (§6.4)
        let max_passes = if enhanced { 12 } else { 4 };
        let max_cum = 0.015; // 15 mm cumulative cap relative to goal (§6.4)

        let mut accum = vec![DVec3::ZERO; ng];
        let mut counts = vec![0usize; ng];
        let mut relaxed = Vec::new();
        for _pass in 0..max_passes {
            if cancel.load(AtomicOrdering::Acquire) {
                bail!("Fit cancelled");
            }
            let mut any_moved = false;
            accum.fill(DVec3::ZERO);
            counts.fill(0);

            // Vertex samples
            for g in 0..ng {
                if alpha[g] <= 1e-9 {
                    continue;
                }
                let rep = bindings.seams.members[g][0];
                let z = positions[rep];
                let Some(hit) = target_bvh.nearest(target, z, |_| true) else {
                    continue;
                };
                if target.is_boundary_hit(&hit) {
                    continue;
                }
                let n_p = target.contact_pseudonormal(&hit);
                if n_p.length_squared() < 1e-12 {
                    continue;
                }
                let gap = (z - hit.point).dot(n_p);
                if gap < clearance_m {
                    let push = (0.8 * (clearance_m - gap)).min(max_step) * alpha[g];
                    accum[g] += n_p * push;
                    counts[g] += 1;
                }
            }

            // Phase 4 enhanced mode: also sample edge midpoints and face centroids (§6.4).
            if enhanced {
                let samples: [([f64; 3], usize); 4] = [
                    ([0.5, 0.5, 0.0], 0),
                    ([0.0, 0.5, 0.5], 1),
                    ([0.5, 0.0, 0.5], 2),
                    ([1.0 / 3.0; 3], 3),
                ];
                for (fi, &tri) in garment.triangles.iter().enumerate() {
                    if !garment.valid_face[fi] {
                        continue;
                    }
                    let gs = tri.map(|v| bindings.seams.group_of[v as usize]);
                    let mus = gs.map(|g| alpha[g]);
                    if mus.iter().all(|&m| m <= 1e-9) {
                        continue;
                    }
                    let ps = tri.map(|v| positions[v as usize]);
                    for (bary, _) in samples {
                        let z = ps[0] * bary[0] + ps[1] * bary[1] + ps[2] * bary[2];
                        let Some(hit) = target_bvh.nearest(target, z, |_| true) else {
                            continue;
                        };
                        if target.is_boundary_hit(&hit) {
                            continue;
                        }
                        let n_p = target.contact_pseudonormal(&hit);
                        if n_p.length_squared() < 1e-12 {
                            continue;
                        }
                        let gap = (z - hit.point).dot(n_p);
                        if gap < clearance_m {
                            let denom: f64 = (0..3).map(|k| mus[k] * bary[k] * bary[k]).sum();
                            if denom <= 1e-12 {
                                continue;
                            }
                            let mag = (0.8 * (clearance_m - gap)).min(max_step);
                            for k in 0..3 {
                                if mus[k] > 1e-9 && bary[k] > 0.0 {
                                    let w = mus[k] * bary[k] / denom;
                                    accum[gs[k]] += n_p * (mag * w).min(max_step);
                                    counts[gs[k]] += 1;
                                }
                            }
                        }
                    }
                }
            }

            for g in 0..ng {
                accum[g] = if counts[g] > 0 {
                    let d = accum[g] / counts[g] as f64;
                    let l = d.length();
                    if l > max_step { d * (max_step / l) } else { d }
                } else {
                    DVec3::ZERO
                };
            }

            // Optional weak neighbor pass on corrections (0.1) in enhanced mode.
            let deltas = if enhanced {
                relaxed.clone_from(&accum);
                for g in 0..ng {
                    if alpha[g] <= 1e-9 || bindings.seams.adjacency[g].is_empty() {
                        continue;
                    }
                    let mut avg = DVec3::ZERO;
                    for &(nbr, _) in &bindings.seams.adjacency[g] {
                        avg += accum[nbr];
                    }
                    avg /= bindings.seams.adjacency[g].len() as f64;
                    relaxed[g] = accum[g] * 0.9 + avg * 0.1;
                }
                &relaxed
            } else {
                &accum
            };

            // Apply one common correction per seam group with cumulative cap and flip/collapse guard.
            for g in 0..ng {
                let mut delta = deltas[g];
                if delta.length_squared() <= 1e-18 {
                    continue;
                }
                let members = &bindings.seams.members[g];
                if enhanced {
                    let rep = members[0];
                    let cum = (positions[rep] + delta) - goal_positions[rep];
                    let cap = max_cum * alpha[g];
                    let clen = cum.length();
                    if clen > cap && clen > 1e-12 {
                        delta = (goal_positions[rep] + cum * (cap / clen)) - positions[rep];
                    }
                }
                let safe = group_faces[g].iter().all(|&fi| {
                    let proposed = garment.triangles[fi].map(|v| {
                        let i = v as usize;
                        if bindings.seams.group_of[i] == g {
                            positions[i] + delta
                        } else {
                            positions[i]
                        }
                    });
                    valid_face_step(proposed, garment.face_normals[fi], eps)
                });
                if safe {
                    for &v in members {
                        positions[v] += delta;
                    }
                    any_moved = true;
                }
            }
            if !any_moved {
                break;
            }
        }

        Ok(())
    }
}

/// Solve fitted garment positions from immutable original `garment` (§6.2–6.4).
pub(crate) fn solve_garment(
    garment: &Surface,
    pair: &BodyPair,
    bindings: &Bindings,
    settings: &Settings,
    cancel: &AtomicBool,
) -> Result<Vec<DVec3>> {
    ensure!(
        (0.0..=1.0).contains(&settings.strength),
        "Strength must be in [0, 1]"
    );
    ensure!(
        (0.0..=10.0).contains(&settings.clearance_mm),
        "Clearance must be in [0, 10] mm"
    );

    // §6.2: Strength zero bypasses all edits including contact.
    if settings.strength == 0.0 {
        return Ok(garment.positions.clone());
    }

    let eps = eps_for_height(settings.ref_height);
    let clearance_m = settings.clearance_mm * 0.001;
    let (alpha, pinned) = compute_group_alpha(bindings, settings);

    // Determine whether continuation substeps are needed (>20 mm max proxy travel, §6.3).
    let max_travel = pair
        .source
        .positions
        .iter()
        .zip(&pair.proxy.positions)
        .map(|(&s, &p)| s.distance(p))
        .fold(0.0_f64, f64::max);
    let substeps = if max_travel > 0.020 {
        ensure!(
            max_travel <= 0.240,
            "Body travel exceeds 12 continuation steps"
        );
        ((max_travel / 0.020).ceil() as usize).min(12)
    } else {
        1
    };

    let mut positions = garment.positions.clone();
    let mut prev_goal = vec![DVec3::ZERO; bindings.seams.members.len()];

    let weights = smoothing_weights(&bindings.seams.adjacency);
    // Precompute incident garment faces per group for local flip/collapse guard.
    let mut group_faces: Vec<Vec<usize>> = vec![Vec::new(); bindings.seams.members.len()];
    for (fi, &tri) in garment.triangles.iter().enumerate() {
        if !garment.valid_face[fi] {
            continue;
        }
        for &v in &tri {
            let g = bindings.seams.group_of[v as usize];
            if group_faces[g].last().copied() != Some(fi) {
                group_faces[g].push(fi);
            }
        }
    }

    let contact = ContactSolver {
        group_faces: &group_faces,
        garment,
        bindings,
        alpha: &alpha,
        clearance_m,
        eps,
        enhanced: settings.enhanced_contact,
        cancel,
    };
    let mut snapshot = Vec::new();
    for step in 1..=substeps {
        if cancel.load(AtomicOrdering::Acquire) {
            bail!("Fit cancelled");
        }
        let t = step as f64 / substeps as f64;
        let intermediate;
        let step_proxy = if step == substeps {
            &pair.proxy
        } else {
            let interp: Vec<DVec3> = pair
                .source
                .positions
                .iter()
                .zip(&pair.proxy.positions)
                .map(|(&s, &p)| s.lerp(p, t))
                .collect();
            ensure!(
                valid_step(&pair.source, &interp, eps),
                "Intermediate body collapsed or inverted at step {step}/{substeps}"
            );
            intermediate = Surface::new(
                interp,
                pair.source.triangles.clone(),
                pair.source.regions.clone(),
                eps,
            );
            &intermediate
        };

        let mut goal = transport_displacements(garment, step_proxy, bindings, &alpha)?;
        smooth_displacements(&mut goal, &weights, &pinned, 4, 0.35);

        // Apply increment with flip/collapse backtracking by halves up to 6 times (§6.3).
        snapshot.clone_from(&positions);
        let mut scale = 1.0;
        let mut accepted = false;
        for _bt in 0..7 {
            for (g, members) in bindings.seams.members.iter().enumerate() {
                if alpha[g] <= 1e-9 {
                    continue;
                }
                let inc = (goal[g] - prev_goal[g]) * scale;
                for &v in members {
                    positions[v] = snapshot[v] + inc;
                }
            }
            if valid_step(garment, &positions, eps) {
                accepted = true;
                break;
            }
            scale *= 0.5;
        }
        ensure!(
            accepted,
            "Step {step}/{substeps} collapsed or inverted garment faces after backtracking"
        );
        ensure!(
            step < substeps || scale == 1.0,
            "Cannot reach the full fit target without collapsing or inverting garment faces"
        );
        for g in 0..prev_goal.len() {
            prev_goal[g] = prev_goal[g] + (goal[g] - prev_goal[g]) * scale;
        }

        // Contact pass: intermediate proxy for intermediate steps, actual target for final step.
        if settings.enhanced_contact {
            snapshot.clone_from(&positions);
        }
        let step_bvh;
        let (target, bvh) = if step == substeps {
            (&pair.target, &pair.target_bvh)
        } else {
            step_bvh = TriBvh::build(step_proxy);
            (step_proxy, &step_bvh)
        };
        contact.solve_mvp_contact(&mut positions, &snapshot, target, bvh)?;
    }

    Ok(positions)
}
