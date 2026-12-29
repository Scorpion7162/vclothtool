//! Flat triangle AABB BVH and exact point-to-triangle projection in f64.
//! Follows FIT_TO_BODY_SPEC.md §§3 and 6.1: longest centroid axis, stable median
//! split, leaves <= 8 faces, near-child-first traversal, deterministic face-ID ties.

use glam::DVec3;
use std::collections::{BTreeMap, HashMap};

/// 8 anatomical regions for semantic correspondence, binding, and masking.
pub(crate) const NUM_REGIONS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub(crate) enum RegionId {
    Pelvis = 0,
    LeftThigh = 1,
    RightThigh = 2,
    LeftCalf = 3,
    RightCalf = 4,
    Torso = 5,
    LeftArm = 6,
    RightArm = 7,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct RegionWeights(pub(crate) [f64; NUM_REGIONS]);

impl RegionWeights {
    pub(crate) fn normalized(mut self) -> Self {
        let sum: f64 = self.0.iter().sum();
        if sum > 1e-12 {
            for w in &mut self.0 {
                *w /= sum;
            }
        }
        self
    }

    pub(crate) fn l1_distance(self, other: Self) -> f64 {
        (0..NUM_REGIONS)
            .map(|i| (self.0[i] - other.0[i]).abs())
            .sum()
    }

    pub(crate) fn left_dominance(self) -> f64 {
        self.0[RegionId::LeftThigh as usize]
            + self.0[RegionId::LeftCalf as usize]
            + self.0[RegionId::LeftArm as usize]
    }

    pub(crate) fn right_dominance(self) -> f64 {
        self.0[RegionId::RightThigh as usize]
            + self.0[RegionId::RightCalf as usize]
            + self.0[RegionId::RightArm as usize]
    }

    pub(crate) fn side_contradiction(self, other: Self) -> bool {
        (self.left_dominance() > 0.7 && other.right_dominance() > 0.7)
            || (self.right_dominance() > 0.7 && other.left_dominance() > 0.7)
    }

    pub(crate) fn interpolate(a: Self, b: Self, c: Self, bary: [f64; 3]) -> Self {
        let mut out = [0.0; NUM_REGIONS];
        for i in 0..NUM_REGIONS {
            out[i] = bary[0] * a.0[i] + bary[1] * b.0[i] + bary[2] * c.0[i];
        }
        Self(out).normalized()
    }

    pub(crate) fn dominant_region(self) -> Option<usize> {
        let mut best = None;
        let mut best_w = 0.0;
        for (i, &w) in self.0.iter().enumerate() {
            if w > best_w {
                best_w = w;
                best = Some(i);
            }
        }
        (best_w > 1e-6).then_some(best?)
    }
}

/// Owned triangular surface in f64 rest coordinates.
#[derive(Debug, Clone)]
pub(crate) struct Surface {
    pub(crate) positions: Vec<DVec3>,
    pub(crate) triangles: Vec<[u32; 3]>,
    pub(crate) regions: Vec<RegionWeights>,
    pub(crate) vertex_normals: Vec<DVec3>,
    pub(crate) face_normals: Vec<DVec3>,
    pub(crate) valid_face: Vec<bool>,
    pub(crate) degenerate_faces: usize,
    pub(crate) edge_normals: HashMap<(u32, u32), DVec3>,
    pub(crate) boundary_edges: HashMap<(u32, u32), bool>,
    pub(crate) boundary_vertices: Vec<bool>,
}

pub(crate) fn triangle_altitude(a: DVec3, b: DVec3, c: DVec3) -> f64 {
    let ab = b - a;
    let ac = c - a;
    let bc = c - b;
    let area2 = ab.cross(ac).length();
    let max_edge = ab.length().max(ac.length()).max(bc.length());
    if max_edge <= 0.0 {
        0.0
    } else {
        area2 / max_edge
    }
}

fn canonical_edge(u: u32, v: u32) -> (u32, u32) {
    if u < v { (u, v) } else { (v, u) }
}

impl Surface {
    // Registration only needs vertex normals, so it skips edge maps and face storage.
    pub(super) fn compute_vertex_normals(
        positions: &[DVec3],
        triangles: &[[u32; 3]],
        eps: f64,
        vertex_normals: &mut [DVec3],
        mut on_face: impl FnMut(usize, [u32; 3], DVec3),
    ) {
        vertex_normals.fill(DVec3::ZERO);
        for (fi, &tri) in triangles.iter().enumerate() {
            let [a, b, c] = tri.map(|i| positions[i as usize]);
            let alt = triangle_altitude(a, b, c);
            if alt <= eps || !alt.is_finite() {
                continue;
            }
            let cross = (b - a).cross(c - a);
            let len = cross.length();
            if len <= 1e-30 {
                continue;
            }
            let fn_unit = cross / len;
            on_face(fi, tri, fn_unit);

            // Angle-weighted vertex pseudonormals (§6.2 & §6.4).
            let corners = [(a, b, c), (b, c, a), (c, a, b)];
            for (k, (p0, p1, p2)) in corners.into_iter().enumerate() {
                let d1 = (p1 - p0).normalize_or_zero();
                let d2 = (p2 - p0).normalize_or_zero();
                let angle = d1.dot(d2).clamp(-1.0, 1.0).acos();
                vertex_normals[tri[k] as usize] += fn_unit * angle;
            }
        }
        for n in vertex_normals {
            *n = n.normalize_or_zero();
        }
    }

    pub(crate) fn new(
        positions: Vec<DVec3>,
        triangles: Vec<[u32; 3]>,
        regions: Vec<RegionWeights>,
        eps: f64,
    ) -> Self {
        let vcount = positions.len();
        let fcount = triangles.len();
        let regions = if regions.len() == vcount {
            regions
        } else {
            vec![RegionWeights::default(); vcount]
        };
        let mut vertex_normals = vec![DVec3::ZERO; vcount];
        let mut face_normals = vec![DVec3::ZERO; fcount];
        let mut valid_face = vec![false; fcount];
        let mut edge_accum: HashMap<(u32, u32), (DVec3, u32)> = HashMap::new();

        Self::compute_vertex_normals(
            &positions,
            &triangles,
            eps,
            &mut vertex_normals,
            |fi, tri, fn_unit| {
                face_normals[fi] = fn_unit;
                valid_face[fi] = true;
                for (u, v) in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
                    let key = canonical_edge(u, v);
                    let entry = edge_accum.entry(key).or_insert((DVec3::ZERO, 0));
                    entry.0 += fn_unit;
                    entry.1 += 1;
                }
            },
        );
        let degenerate_faces = valid_face.iter().filter(|&&valid| !valid).count();
        let mut edge_normals = HashMap::with_capacity(edge_accum.len());
        let mut boundary_edges = HashMap::new();
        let mut boundary_vertices = vec![false; vcount];
        for (edge, (sum_n, count)) in edge_accum {
            edge_normals.insert(edge, sum_n.normalize_or_zero());
            if count == 1 {
                boundary_edges.insert(edge, true);
                boundary_vertices[edge.0 as usize] = true;
                boundary_vertices[edge.1 as usize] = true;
            }
        }

        Self {
            positions,
            triangles,
            regions,
            vertex_normals,
            face_normals,
            valid_face,
            degenerate_faces,
            edge_normals,
            boundary_edges,
            boundary_vertices,
        }
    }

    /// Interpolated angle-weighted normal at (face, bary), falling back to face normal.
    pub(crate) fn interpolated_normal(&self, face: u32, bary: [f64; 3]) -> DVec3 {
        let tri = self.triangles[face as usize];
        let n = self.vertex_normals[tri[0] as usize] * bary[0]
            + self.vertex_normals[tri[1] as usize] * bary[1]
            + self.vertex_normals[tri[2] as usize] * bary[2];
        let len = n.length();
        if len > 1e-9 {
            n / len
        } else {
            self.face_normals[face as usize]
        }
    }

    /// Outward pseudonormal at a closest-point hit per §6.4:
    /// face normal in interior, normalized incident normals on edges,
    /// angle-weighted pseudonormal at vertices.
    pub(crate) fn contact_pseudonormal(&self, hit: &BvhHit) -> DVec3 {
        let tri = self.triangles[hit.face as usize];
        match hit.feature {
            TriFeature::Interior => self.face_normals[hit.face as usize],
            // Cancelling incident normals have no reliable contact sign.
            // Callers skip zero pseudonormals and report the missing samples.
            TriFeature::Vertex(k) => self.vertex_normals[tri[k as usize] as usize],
            TriFeature::Edge(e) => {
                let (u, v) = match e {
                    0 => (tri[0], tri[1]),
                    1 => (tri[1], tri[2]),
                    _ => (tri[2], tri[0]),
                };
                self.edge_normals
                    .get(&canonical_edge(u, v))
                    .copied()
                    .unwrap_or(DVec3::ZERO)
            }
        }
    }

    /// True if the hit lies on an open boundary edge (or vertex incident to one).
    pub(crate) fn is_boundary_hit(&self, hit: &BvhHit) -> bool {
        let tri = self.triangles[hit.face as usize];
        match hit.feature {
            TriFeature::Interior => false,
            TriFeature::Edge(e) => {
                let (u, v) = match e {
                    0 => (tri[0], tri[1]),
                    1 => (tri[1], tri[2]),
                    _ => (tri[2], tri[0]),
                };
                self.boundary_edges.contains_key(&canonical_edge(u, v))
            }
            TriFeature::Vertex(k) => self.boundary_vertices[tri[k as usize] as usize],
        }
    }

    pub(crate) fn face_region(&self, face: u32, bary: [f64; 3]) -> RegionWeights {
        let tri = self.triangles[face as usize];
        RegionWeights::interpolate(
            self.regions[tri[0] as usize],
            self.regions[tri[1] as usize],
            self.regions[tri[2] as usize],
            bary,
        )
    }

    pub(crate) fn eval_point(&self, face: u32, bary: [f64; 3]) -> DVec3 {
        let tri = self.triangles[face as usize];
        self.positions[tri[0] as usize] * bary[0]
            + self.positions[tri[1] as usize] * bary[1]
            + self.positions[tri[2] as usize] * bary[2]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TriFeature {
    Interior,
    Edge(u8),   // 0=ab, 1=bc, 2=ca
    Vertex(u8), // 0=a, 1=b, 2=c
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ClosestTri {
    pub(crate) point: DVec3,
    pub(crate) bary: [f64; 3],
    pub(crate) dist_sq: f64,
    pub(crate) feature: TriFeature,
}

/// Exact point-to-triangle closest point using the 2x2 Gram system + clamped
/// segment fallback (FIT_TO_BODY_SPEC.md §6.1). Never clamps barycentrics componentwise.
pub(crate) fn closest_point_on_triangle(p: DVec3, a: DVec3, b: DVec3, c: DVec3) -> ClosestTri {
    let e = b - a;
    let f = c - a;
    let r = p - a;
    let ee = e.dot(e);
    let ef = e.dot(f);
    let ff = f.dot(f);
    let er = e.dot(r);
    let fr = f.dot(r);
    let det = ee * ff - ef * ef;

    if det > 1e-30 {
        let inv_det = 1.0 / det;
        let u = (ff * er - ef * fr) * inv_det;
        let v = (ee * fr - ef * er) * inv_det;
        let w = 1.0 - u - v;
        // Let the segment projections classify boundary features, including
        // edge points that rounded a few ulps into the simplex.
        if w.min(u).min(v) > 8.0 * f64::EPSILON {
            let point = a * w + b * u + c * v;
            return ClosestTri {
                point,
                bary: [w, u, v],
                dist_sq: p.distance_squared(point),
                feature: TriFeature::Interior,
            };
        }
    }

    // Outside simplex (or degenerate): compare clamped projections on all 3 edges.
    let seg = |p0: DVec3, p1: DVec3, i0: usize, i1: usize, edge_id: u8| -> ClosestTri {
        let d = p1 - p0;
        let len_sq = d.length_squared();
        let t = if len_sq > 1e-30 {
            ((p - p0).dot(d) / len_sq).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let point = p0 + d * t;
        let mut bary = [0.0; 3];
        bary[i0] = 1.0 - t;
        bary[i1] = t;
        let feature = if t <= 8.0 * f64::EPSILON {
            TriFeature::Vertex(i0 as u8)
        } else if t >= 1.0 - 8.0 * f64::EPSILON {
            TriFeature::Vertex(i1 as u8)
        } else {
            TriFeature::Edge(edge_id)
        };
        ClosestTri {
            point,
            bary,
            dist_sq: p.distance_squared(point),
            feature,
        }
    };

    let c0 = seg(a, b, 0, 1, 0);
    let c1 = seg(b, c, 1, 2, 1);
    let c2 = seg(c, a, 2, 0, 2);

    let mut best = c0;
    if c1.dist_sq < best.dist_sq {
        best = c1;
    }
    if c2.dist_sq < best.dist_sq {
        best = c2;
    }
    best
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct BvhHit {
    pub(crate) face: u32,
    pub(crate) point: DVec3,
    pub(crate) bary: [f64; 3],
    pub(crate) dist_sq: f64,
    pub(crate) feature: TriFeature,
}

#[derive(Debug, Clone, Copy)]
struct Node {
    min: DVec3,
    max: DVec3,
    /// If count == 0: index of left child (right child is left + 1).
    /// If count > 0: start index in `faces`.
    first: u32,
    count: u32,
}

fn aabb_dist_sq(p: DVec3, min: DVec3, max: DVec3) -> f64 {
    let clamped = p.clamp(min, max);
    p.distance_squared(clamped)
}

#[derive(Debug, Clone)]
pub(crate) struct TriBvh {
    nodes: Vec<Node>,
    faces: Vec<u32>,
}

const LEAF_LIMIT: usize = 8;

impl TriBvh {
    pub(crate) fn heap_bytes(&self) -> usize {
        self.nodes.capacity() * size_of::<Node>() + self.faces.capacity() * size_of::<u32>()
    }

    pub(crate) fn build(surface: &Surface) -> Self {
        let mut items: Vec<(u32, DVec3, DVec3, DVec3)> = surface
            .triangles
            .iter()
            .enumerate()
            .filter(|&(fi, _)| surface.valid_face[fi])
            .map(|(fi, &tri)| {
                let a = surface.positions[tri[0] as usize];
                let b = surface.positions[tri[1] as usize];
                let c = surface.positions[tri[2] as usize];
                let mn = a.min(b).min(c);
                let mx = a.max(b).max(c);
                let centroid = (a + b + c) / 3.0;
                (fi as u32, mn, mx, centroid)
            })
            .collect();

        let mut bvh = Self {
            // Median splitting stops no later than this complete tree depth.
            nodes: Vec::with_capacity(items.len().div_ceil(LEAF_LIMIT).next_power_of_two() * 2 - 1),
            faces: Vec::with_capacity(items.len()),
        };
        if !items.is_empty() {
            bvh.nodes.push(Node {
                min: DVec3::ZERO,
                max: DVec3::ZERO,
                first: 0,
                count: 0,
            });
            bvh.build_node(0, &mut items);
        }
        bvh
    }

    fn build_node(&mut self, node_idx: usize, slice: &mut [(u32, DVec3, DVec3, DVec3)]) {
        let mut mn = DVec3::splat(f64::INFINITY);
        let mut mx = DVec3::splat(f64::NEG_INFINITY);
        let mut c_mn = DVec3::splat(f64::INFINITY);
        let mut c_mx = DVec3::splat(f64::NEG_INFINITY);
        for &(_, bmin, bmax, c) in slice.iter() {
            mn = mn.min(bmin);
            mx = mx.max(bmax);
            c_mn = c_mn.min(c);
            c_mx = c_mx.max(c);
        }
        self.nodes[node_idx].min = mn;
        self.nodes[node_idx].max = mx;

        if slice.len() <= LEAF_LIMIT {
            let start = self.faces.len() as u32;
            for &(fi, ..) in slice.iter() {
                self.faces.push(fi);
            }
            self.nodes[node_idx].first = start;
            self.nodes[node_idx].count = slice.len() as u32;
            return;
        }

        let extent = c_mx - c_mn;
        let axis = if extent.x >= extent.y && extent.x >= extent.z {
            0
        } else if extent.y >= extent.z {
            1
        } else {
            2
        };

        // A total key gives the same two face sets as sorting, in linear time.
        let mid = slice.len() / 2;
        slice.select_nth_unstable_by(mid, |a, b| {
            a.3[axis].total_cmp(&b.3[axis]).then_with(|| a.0.cmp(&b.0))
        });
        let left_idx = self.nodes.len();
        self.nodes.push(Node {
            min: DVec3::ZERO,
            max: DVec3::ZERO,
            first: 0,
            count: 0,
        });
        self.nodes.push(Node {
            min: DVec3::ZERO,
            max: DVec3::ZERO,
            first: 0,
            count: 0,
        });
        self.nodes[node_idx].first = left_idx as u32;

        let (left_slice, right_slice) = slice.split_at_mut(mid);
        self.build_node(left_idx, left_slice);
        self.build_node(left_idx + 1, right_slice);
    }

    pub(crate) fn nearest(
        &self,
        surface: &Surface,
        p: DVec3,
        filter: impl Fn(u32) -> bool,
    ) -> Option<BvhHit> {
        if self.nodes.is_empty() {
            return None;
        }
        let mut best: Option<BvhHit> = None;
        let mut best_sq = f64::INFINITY;
        let mut stack = [0u32; 64];
        let mut sp = 1usize;

        while sp > 0 {
            sp -= 1;
            let node = self.nodes[stack[sp] as usize];
            if aabb_dist_sq(p, node.min, node.max) > best_sq {
                continue;
            }
            if node.count > 0 {
                let start = node.first as usize;
                let end = start + node.count as usize;
                for &fi in &self.faces[start..end] {
                    if !filter(fi) {
                        continue;
                    }
                    let tri = surface.triangles[fi as usize];
                    let res = closest_point_on_triangle(
                        p,
                        surface.positions[tri[0] as usize],
                        surface.positions[tri[1] as usize],
                        surface.positions[tri[2] as usize],
                    );
                    let better = match best {
                        None => true,
                        Some(prev) => {
                            res.dist_sq < prev.dist_sq
                                || (res.dist_sq == prev.dist_sq && fi < prev.face)
                        }
                    };
                    if better {
                        best_sq = res.dist_sq;
                        best = Some(BvhHit {
                            face: fi,
                            point: res.point,
                            bary: res.bary,
                            dist_sq: res.dist_sq,
                            feature: res.feature,
                        });
                    }
                }
            } else {
                let left = node.first;
                let right = left + 1;
                let dl = aabb_dist_sq(
                    p,
                    self.nodes[left as usize].min,
                    self.nodes[left as usize].max,
                );
                let dr = aabb_dist_sq(
                    p,
                    self.nodes[right as usize].min,
                    self.nodes[right as usize].max,
                );
                // Push far child first so near child is popped first.
                if dl <= dr {
                    if dr <= best_sq && sp < stack.len() {
                        stack[sp] = right;
                        sp += 1;
                    }
                    if dl <= best_sq && sp < stack.len() {
                        stack[sp] = left;
                        sp += 1;
                    }
                } else {
                    if dl <= best_sq && sp < stack.len() {
                        stack[sp] = left;
                        sp += 1;
                    }
                    if dr <= best_sq && sp < stack.len() {
                        stack[sp] = right;
                        sp += 1;
                    }
                }
            }
        }
        best
    }

    pub(crate) fn within_distance(
        &self,
        surface: &Surface,
        p: DVec3,
        max_dist_sq: f64,
        filter: impl Fn(u32) -> bool,
        out: &mut Vec<BvhHit>,
    ) {
        out.clear();
        if self.nodes.is_empty() {
            return;
        }
        let mut stack = [0u32; 64];
        let mut sp = 1usize;
        while sp > 0 {
            sp -= 1;
            let node = self.nodes[stack[sp] as usize];
            if aabb_dist_sq(p, node.min, node.max) > max_dist_sq {
                continue;
            }
            if node.count > 0 {
                let start = node.first as usize;
                let end = start + node.count as usize;
                for &fi in &self.faces[start..end] {
                    if !filter(fi) {
                        continue;
                    }
                    let tri = surface.triangles[fi as usize];
                    let res = closest_point_on_triangle(
                        p,
                        surface.positions[tri[0] as usize],
                        surface.positions[tri[1] as usize],
                        surface.positions[tri[2] as usize],
                    );
                    if res.dist_sq <= max_dist_sq {
                        out.push(BvhHit {
                            face: fi,
                            point: res.point,
                            bary: res.bary,
                            dist_sq: res.dist_sq,
                            feature: res.feature,
                        });
                    }
                }
            } else {
                let left = node.first;
                let right = left + 1;
                if sp + 2 <= stack.len() {
                    stack[sp] = right;
                    stack[sp + 1] = left;
                    sp += 2;
                }
            }
        }
    }
}

/// Build vertex adjacency (unique rest edges with rest lengths) from triangles.
pub(crate) fn build_adjacency(
    positions: &[DVec3],
    triangles: &[[u32; 3]],
) -> Vec<Vec<(usize, f64)>> {
    let mut edges: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    for &tri in triangles {
        for (a, b) in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
            let (u, v) = if a < b {
                (a as usize, b as usize)
            } else {
                (b as usize, a as usize)
            };
            if u != v {
                edges
                    .entry((u, v))
                    .or_insert_with(|| positions[u].distance(positions[v]));
            }
        }
    }
    let mut adj = vec![Vec::new(); positions.len()];
    for ((u, v), len) in edges {
        adj[u].push((v, len));
        adj[v].push((u, len));
    }
    adj
}
