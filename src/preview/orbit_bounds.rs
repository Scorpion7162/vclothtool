use super::{Mat3, Preview, Vec3};
use std::sync::Mutex;

const BLOCK: usize = 128;

pub(super) struct OrbitBounds {
    points: Vec<Vec3>,
    blocks: Vec<(Vec3, Vec3)>,
    // Immutable positions belong to one resident scene. Pan, zoom, target
    // size and sampling quality do not affect the rotated extrema.
    last: Mutex<Option<(Mat3, (Vec3, Vec3))>>,
    pub min: Vec3,
    pub max: Vec3,
}

impl OrbitBounds {
    pub fn new(scene: &Preview) -> Option<Self> {
        let count = scene
            .visible_layers()
            .map(|p| {
                if scene.use_cutout(p) {
                    p.cutout_bounds.len()
                } else {
                    p.vertices.len()
                }
            })
            .sum::<usize>();
        // Bound the extra resident CPU storage to about 12 MiB.
        if !(BLOCK..=1_000_000).contains(&count) {
            return None;
        }
        let mut points = Vec::with_capacity(count);
        points.extend(scene.framing_positions());
        (!points.is_empty()).then(|| Self::build(points))
    }

    pub(super) fn build(points: Vec<Vec3>) -> Self {
        debug_assert!(!points.is_empty());
        let mut min = Vec3::splat(f32::MAX);
        let mut max = -min;
        let mut blocks = Vec::with_capacity(points.len().div_ceil(BLOCK));
        for chunk in points.chunks(BLOCK) {
            let mut a = Vec3::splat(f32::MAX);
            let mut b = -a;
            for &p in chunk {
                a = a.min(p);
                b = b.max(p);
            }
            blocks.push((a, b));
            min = min.min(a);
            max = max.max(b);
        }
        Self {
            points,
            blocks,
            last: Mutex::new(None),
            min,
            max,
        }
    }

    pub fn project(&self, rotation: Mat3) -> (Vec3, Vec3) {
        if let Some((previous, pair)) = *self.last.lock().unwrap()
            && previous == rotation
        {
            return pair;
        }
        // Do not hold the cache lock during a scan. Concurrent callers can
        // publish either result because each entry includes its rotation.
        let mut lo = Vec3::splat(f32::MAX);
        let mut hi = -lo;
        // Seed all directions before traversing spatially ordered strips.
        // Otherwise each successive block may set a new running extreme.
        for &p in self.points.iter().step_by(BLOCK) {
            let q = rotation * p;
            lo = lo.min(q);
            hi = hi.max(q);
        }
        for (&(a, b), chunk) in self.blocks.iter().zip(self.points.chunks(BLOCK)) {
            // Use the same multiply and add order as Mat3 * Vec3. Only actual
            // vertices set the camera bounds, never the corners of a box.
            let (x, y, z) = (rotation.x_axis, rotation.y_axis, rotation.z_axis);
            let lower = (x * a.x).min(x * b.x) + (y * a.y).min(y * b.y) + (z * a.z).min(z * b.z);
            let upper = (x * a.x).max(x * b.x) + (y * a.y).max(y * b.y) + (z * a.z).max(z * b.z);
            if lower.cmpge(lo).all() && upper.cmple(hi).all() {
                continue;
            }
            for &p in chunk {
                let q = rotation * p;
                lo = lo.min(q);
                hi = hi.max(q);
            }
        }
        *self.last.lock().unwrap() = Some((rotation, (lo, hi)));
        (lo, hi)
    }
}

#[test]
fn orbit_bounds_match_full_scan() {
    let points: Vec<_> = (0..100_003)
        .map(|i| {
            let t = i as f32 * 0.00013;
            Vec3::new(t.cos(), (3. * t).sin(), t - 6.)
        })
        .collect();
    let bounds = OrbitBounds::build(points);
    let rotations: Vec<_> = (0..96)
        .map(|n| Mat3::from_rotation_x(n as f32 * 0.31) * Mat3::from_rotation_z(n as f32 * 0.17))
        .collect();
    let start = std::time::Instant::now();
    let expected: Vec<_> = rotations
        .iter()
        .map(|&r| {
            let mut lo = Vec3::splat(f32::MAX);
            let mut hi = -lo;
            for &p in &bounds.points {
                let q = r * p;
                lo = lo.min(q);
                hi = hi.max(q);
            }
            (lo, hi)
        })
        .collect();
    let full = start.elapsed();
    let start = std::time::Instant::now();
    for (r, pair) in rotations.into_iter().zip(expected) {
        assert_eq!(bounds.project(r), pair);
        assert_eq!(bounds.project(r), pair);
    }
    eprintln!("Full scan {full:?}, cached blocks {:?}", start.elapsed());
}
