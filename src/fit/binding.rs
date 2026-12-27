//! Logical seam equality grouping and garment-to-source-body binding (§6.1).

use super::bvh::{BvhHit, RegionWeights, Surface, TriBvh};
use glam::DVec3;
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Logical equality groups for UV/hard-normal seam copies (§6.1).
#[derive(Debug, Clone)]
pub(crate) struct SeamGroups {
    /// Maps each physical vertex index -> logical group index.
    pub(crate) group_of: Vec<usize>,
    /// Members of each logical group.
    pub(crate) members: Vec<Vec<usize>>,
    /// Logical adjacency: for each group, (neighbor_group, rest_edge_length).
    pub(crate) adjacency: Vec<Vec<(usize, f64)>>,
}

struct UnionFind(Vec<usize>);
impl UnionFind {
    fn new(n: usize) -> Self {
        Self((0..n).collect())
    }
    fn find(&mut self, mut x: usize) -> usize {
        while self.0[x] != x {
            self.0[x] = self.0[self.0[x]];
            x = self.0[x];
        }
        x
    }
    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            if ra < rb {
                self.0[rb] = ra;
            } else {
                self.0[ra] = rb;
            }
        }
    }
}

/// Group physical seam duplicates within `eps` that have equivalent resolved
/// region weights (L1 <= 2/255) and matching boundary-edge continuation (§6.1).
/// Avoids merging opposing linings or mere point contacts.
pub(crate) fn build_seam_groups(surface: &Surface, eps: f64) -> SeamGroups {
    let n = surface.positions.len();
    let cell_size = (eps * 4.0).max(1e-6);
    let mut grid: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
    for (i, &p) in surface.positions.iter().enumerate() {
        let key = (
            (p.x / cell_size).floor() as i64,
            (p.y / cell_size).floor() as i64,
            (p.z / cell_size).floor() as i64,
        );
        grid.entry(key).or_default().push(i);
    }

    // Track boundary vertices and their boundary-edge neighbor positions so we
    // only merge seam copies that share a coincident boundary edge continuation.
    let mut boundary_neighbors: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &(u, v) in surface.boundary_edges.keys() {
        boundary_neighbors[u as usize].push(v as usize);
        boundary_neighbors[v as usize].push(u as usize);
    }

    let eps_sq = eps * eps;
    let weight_tol = 2.0 / 255.0 + 1e-9;
    let mut uf = UnionFind::new(n);

    for (i, &pi) in surface.positions.iter().enumerate() {
        if boundary_neighbors[i].is_empty() {
            continue;
        }
        let cx = (pi.x / cell_size).floor() as i64;
        let cy = (pi.y / cell_size).floor() as i64;
        let cz = (pi.z / cell_size).floor() as i64;
        let ni = surface.vertex_normals[i];
        let ri = surface.regions[i];

        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let Some(bucket) = grid.get(&(cx + dx, cy + dy, cz + dz)) else {
                        continue;
                    };
                    for &j in bucket {
                        if j <= i || boundary_neighbors[j].is_empty() {
                            continue;
                        }
                        if pi.distance_squared(surface.positions[j]) > eps_sq {
                            continue;
                        }
                        if ri.l1_distance(surface.regions[j]) > weight_tol {
                            continue;
                        }
                        // Reject opposing lining (normals pointing opposite ways).
                        let nj = surface.vertex_normals[j];
                        if ni.length_squared() > 1e-12
                            && nj.length_squared() > 1e-12
                            && ni.dot(nj) < -0.5
                        {
                            continue;
                        }
                        // Require at least one matching boundary-edge endpoint within eps.
                        let shares_boundary_edge = boundary_neighbors[i].iter().any(|&bi| {
                            let pbi = surface.positions[bi];
                            boundary_neighbors[j]
                                .iter()
                                .any(|&bj| pbi.distance_squared(surface.positions[bj]) <= eps_sq)
                        });
                        if shares_boundary_edge {
                            uf.union(i, j);
                        }
                    }
                }
            }
        }
    }

    let mut root_to_group: BTreeMap<usize, usize> = BTreeMap::new();
    let mut group_of = vec![0usize; n];
    let mut members: Vec<Vec<usize>> = Vec::new();
    for (i, group) in group_of.iter_mut().enumerate() {
        let root = uf.find(i);
        let gid = *root_to_group.entry(root).or_insert_with(|| {
            let id = members.len();
            members.push(Vec::new());
            id
        });
        *group = gid;
        members[gid].push(i);
    }

    // Build logical adjacency over groups.
    let mut edge_map: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    for &tri in &surface.triangles {
        for (a, b) in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
            let ga = group_of[a as usize];
            let gb = group_of[b as usize];
            if ga != gb {
                let key = if ga < gb { (ga, gb) } else { (gb, ga) };
                let len = surface.positions[a as usize].distance(surface.positions[b as usize]);
                edge_map
                    .entry(key)
                    .and_modify(|prev| *prev = prev.min(len))
                    .or_insert(len);
            }
        }
    }
    let mut adjacency = vec![Vec::new(); members.len()];
    for ((u, v), len) in edge_map {
        adjacency[u].push((v, len));
        adjacency[v].push((u, len));
    }

    SeamGroups {
        group_of,
        members,
        adjacency,
    }
}

#[derive(Debug, Clone)]
pub(crate) struct GroupBinding {
    pub(crate) face: u32,
    pub(crate) bary: [f64; 3],
    pub(crate) source_point: DVec3,
    pub(crate) source_normal: DVec3,
    pub(crate) source_region: RegionWeights,
    /// Confidence: 1.0 for accepted direct anchor, 0.0 for uncertain/propagated.
    pub(crate) confidence: f64,
}

#[derive(Debug, Clone)]
pub(crate) struct Bindings {
    pub(crate) seams: SeamGroups,
    pub(crate) groups: Vec<GroupBinding>,
    pub(crate) direct_coverage: f64,
    pub(crate) uncertain_count: usize,
    pub(crate) ambiguous_count: usize,
    pub(crate) boundary_count: usize,
}

/// Bind each logical garment group to the source body surface (§6.1).
/// `proxy` is used for the ambiguity check (detecting nonadjacent candidates within
/// 2 mm that predict displacements differing by > 5 mm).
pub(crate) fn bind_garment(
    garment: &Surface,
    source_body: &Surface,
    source_bvh: &TriBvh,
    proxy_body: &Surface,
    ref_height: f64,
    eps: f64,
) -> Bindings {
    let seams = build_seam_groups(garment, eps);
    let ng = seams.members.len();
    let max_bind_dist = 0.05 * ref_height; // §6.1: distance > 0.05H flagged uncertain
    let region_penalty_sq = 0.010 * 0.010; // (10 mm)^2
    let ambig_radius_margin = 0.002; // 2 mm
    let ambig_disp_diff_sq = 0.005 * 0.005; // (5 mm)^2

    // Precompute source face adjacency (by shared vertex) for nonadjacent ambiguity check.
    let mut vert_faces: Vec<Vec<u32>> = vec![Vec::new(); source_body.positions.len()];
    for (fi, &tri) in source_body.triangles.iter().enumerate() {
        if source_body.valid_face[fi] {
            for &v in &tri {
                vert_faces[v as usize].push(fi as u32);
            }
        }
    }

    // Parallelize in deterministic 1024-group chunks (§9), collecting in exact group order.
    let group_results: Vec<(GroupBinding, bool, bool, bool)> = seams
        .members
        .par_chunks(1024)
        .flat_map(|chunk| {
            let mut candidates: Vec<BvhHit> = Vec::new();
            let mut local = Vec::with_capacity(chunk.len());
            for members in chunk {
                let rep = members[0];
                let x = garment.positions[rep];
                let g_reg = garment.regions[rep];

                let filter = |fi: u32| -> bool {
                    let tri = source_body.triangles[fi as usize];
                    let avg_reg = RegionWeights::interpolate(
                        source_body.regions[tri[0] as usize],
                        source_body.regions[tri[1] as usize],
                        source_body.regions[tri[2] as usize],
                        [1.0 / 3.0; 3],
                    );
                    !g_reg.side_contradiction(avg_reg)
                };

                let Some(nearest) = source_bvh.nearest(source_body, x, filter) else {
                    local.push((
                        GroupBinding {
                            face: 0,
                            bary: [1.0, 0.0, 0.0],
                            source_point: x,
                            source_normal: DVec3::Z,
                            source_region: g_reg,
                            confidence: 0.0,
                        },
                        true,
                        true,
                        false,
                    ));
                    continue;
                };

                let score = |hit: &BvhHit| -> f64 {
                    let s_reg = source_body.face_region(hit.face, hit.bary);
                    let l1 = g_reg.l1_distance(s_reg);
                    hit.dist_sq + region_penalty_sq * l1 * l1
                };
                let best_dist = nearest.dist_sq.sqrt();
                // Distance squared is a lower bound on score. Search every
                // possible winner as well as the independent ambiguity band.
                let search_sq = score(&nearest).max((best_dist + ambig_radius_margin).powi(2));
                source_bvh.within_distance(source_body, x, search_sq, filter, &mut candidates);

                let winner = candidates
                    .iter()
                    .copied()
                    .min_by(|a, b| {
                        score(a)
                            .total_cmp(&score(b))
                            .then_with(|| a.face.cmp(&b.face))
                    })
                    .unwrap_or(nearest);

                let win_reg = source_body.face_region(winner.face, winner.bary);
                let win_dist = winner.dist_sq.sqrt();
                let win_disp = proxy_body.eval_point(winner.face, winner.bary) - winner.point;

                let win_tri = source_body.triangles[winner.face as usize];
                let mut adj_faces: HashSet<u32> = HashSet::new();
                for &v in &win_tri {
                    for &f in &vert_faces[v as usize] {
                        adj_faces.insert(f);
                    }
                }
                let mut ambiguous = false;
                for cand in &candidates {
                    if adj_faces.contains(&cand.face) {
                        continue;
                    }
                    if cand.dist_sq.sqrt() <= best_dist + ambig_radius_margin {
                        let c_disp = proxy_body.eval_point(cand.face, cand.bary) - cand.point;
                        if win_disp.distance_squared(c_disp) > ambig_disp_diff_sq {
                            ambiguous = true;
                            break;
                        }
                    }
                }

                let boundary_hit = source_body.is_boundary_hit(&winner);
                let poor_region = g_reg.l1_distance(win_reg) > 1.0;
                let too_far = win_dist > max_bind_dist;
                let uncertain = ambiguous || boundary_hit || poor_region || too_far;

                local.push((
                    GroupBinding {
                        face: winner.face,
                        bary: winner.bary,
                        source_point: winner.point,
                        source_normal: source_body.interpolated_normal(winner.face, winner.bary),
                        source_region: win_reg,
                        confidence: if uncertain { 0.0 } else { 1.0 },
                    },
                    uncertain,
                    ambiguous,
                    boundary_hit,
                ));
            }
            local
        })
        .collect();

    let mut groups = Vec::with_capacity(ng);
    let mut direct_accepted = 0usize;
    let mut uncertain_count = 0usize;
    let mut ambiguous_count = 0usize;
    let mut boundary_count = 0usize;
    for (gb, uncertain, ambiguous, boundary_hit) in group_results {
        if ambiguous {
            ambiguous_count += 1;
        }
        if boundary_hit {
            boundary_count += 1;
        }
        if uncertain {
            uncertain_count += 1;
        } else {
            direct_accepted += 1;
        }
        groups.push(gb);
    }

    let direct_coverage = if ng == 0 {
        1.0
    } else {
        direct_accepted as f64 / ng as f64
    };

    Bindings {
        seams,
        groups,
        direct_coverage,
        uncertain_count,
        ambiguous_count,
        boundary_count,
    }
}
