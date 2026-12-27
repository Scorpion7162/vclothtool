use super::{Preview, Vec3};
use anyhow::{Result, ensure};

// GTA model coordinates are in metres. Only correct shallow intersections.
const REACH: f32 = 0.012;
const CLEARANCE: f32 = 0.0015;

struct Point {
    position: Vec3,
    normal: Vec3,
    vertex: usize,
    inset: f32,
}

fn position(v: &[f32; 5]) -> Vec3 {
    Vec3::new(v[0], v[1], v[2])
}

// Partition body points once. Each clothing triangle only visits points in
// its expanded bounding box. Keep indices so skin weights and UVs stay put.
fn partition(points: &mut [Point], axis: usize) {
    if points.len() <= 16 {
        return;
    }
    let mid = points.len() / 2;
    points.select_nth_unstable_by(mid, |a, b| a.position[axis].total_cmp(&b.position[axis]));
    let (left, rest) = points.split_at_mut(mid);
    let right = &mut rest[1..];
    partition(left, (axis + 1) % 3);
    partition(right, (axis + 1) % 3);
}

struct Face {
    a: Vec3,
    ab: Vec3,
    ac: Vec3,
    normal: Vec3,
    lo: Vec3,
    hi: Vec3,
}

impl Face {
    fn visit(&self, points: &mut [Point], axis: usize) {
        if points.len() > 16 {
            let (left, rest) = points.split_at_mut(points.len() / 2);
            let (pivot, right) = rest.split_at_mut(1);
            let cut = pivot[0].position[axis];
            if self.lo[axis] <= cut {
                self.visit(left, (axis + 1) % 3);
            }
            if self.hi[axis] >= cut {
                self.visit(right, (axis + 1) % 3);
            }
            self.visit(pivot, axis);
            return;
        }
        for p in points {
            if !p.position.cmpge(self.lo).all() || !p.position.cmple(self.hi).all() {
                continue;
            }
            let dot = self.normal.dot(p.normal);
            if dot.abs() < 0.5 {
                continue;
            }
            let delta = p.position - self.a;
            let depth = self.normal.dot(delta) / dot;
            if !(-CLEARANCE..=REACH).contains(&depth) || depth + CLEARANCE <= p.inset {
                continue;
            }
            let hit = delta - p.normal * depth;
            let u = hit.cross(self.ac).dot(self.normal);
            let v = self.ab.cross(hit).dot(self.normal);
            if u >= 0. && v >= 0. && u + v <= self.ab.cross(self.ac).dot(self.normal) {
                p.inset = depth + CLEARANCE;
            }
        }
    }
}

impl Preview {
    pub(crate) fn reduce_body_clipping(
        &mut self,
        bodies: &[bool],
        garments: &[bool],
    ) -> Result<()> {
        ensure!(
            garments.len() + bodies.len() == self.parts.len() + 1,
            "Unexpected outfit layers"
        );
        let (body, marked) = self.parts.split_at_mut(bodies.len());
        for (mesh, enabled) in body.iter_mut().zip(bodies) {
            if !enabled {
                continue;
            }
            let mut normals: Vec<_> = mesh.normals.iter().copied().map(Vec3::from).collect();
            if normals.iter().any(|n| n.length_squared() < 1e-10) {
                let mut generated = vec![Vec3::ZERO; mesh.vertices.len()];
                for tri in &mesh.triangles {
                    let [a, b, c] = tri.map(|i| position(&mesh.vertices[i as usize]));
                    let face = (b - a).cross(c - a);
                    for &i in tri {
                        generated[i as usize] += face;
                    }
                }
                for (n, g) in normals.iter_mut().zip(generated) {
                    if n.length_squared() < 1e-10 {
                        *n = g;
                    }
                }
            }
            let mut points: Vec<_> = mesh
                .vertices
                .iter()
                .zip(normals)
                .enumerate()
                .filter_map(|(vertex, (v, n))| {
                    Some(Point {
                        vertex,
                        normal: n.try_normalize()?,
                        position: position(v),
                        inset: 0.,
                    })
                })
                .collect();
            partition(&mut points, 0);
            let layers = std::iter::once((&self.vertices, &self.triangles))
                .chain(marked.iter().map(|m| (&m.vertices, &m.triangles)));
            for ((vertices, triangles), active) in layers.zip(garments) {
                if !active {
                    continue;
                }
                for (idx, tri) in triangles.iter().enumerate() {
                    if idx % 1024 == 0 {
                        crate::progress::checkpoint()?;
                    }
                    let [a, b, c] = tri.map(|i| position(&vertices[i as usize]));
                    let ab = b - a;
                    let ac = c - a;
                    let Some(normal) = ab.cross(ac).try_normalize() else {
                        continue;
                    };
                    let lo = a.min(b).min(c) - Vec3::splat(REACH);
                    let hi = a.max(b).max(c) + Vec3::splat(REACH);
                    Face {
                        a,
                        ab,
                        ac,
                        normal,
                        lo,
                        hi,
                    }
                    .visit(&mut points, 0);
                }
            }
            let mut moved = false;
            for p in points.into_iter().filter(|p| p.inset > 0.) {
                let xyz = p.position - p.normal * p.inset;
                mesh.vertices[p.vertex][..3].copy_from_slice(&xyz.to_array());
                moved = true;
            }
            if moved && mesh.cutout_envelope.is_some() {
                mesh.update_cutout_bounds();
            }
        }
        Ok(())
    }
}
