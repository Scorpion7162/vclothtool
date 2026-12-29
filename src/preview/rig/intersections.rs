//! Detect surface crossings in the same model-space pose used for drawing.
//! Only the diagnostic colours change. No vertices, weights or materials change.
use crate::preview::{Preview, ViewportCamera};
use anyhow::{Result, ensure};
use glam::{Vec2, Vec3};
use std::sync::{Arc, Mutex, Weak};

type Triangle = [Vec3; 3];

// One micrometre in freemode units. Ignore shared seams, tangencies and
// coplanar overlays, which do not cross from one side to the other.
const EPS: f32 = 1e-6;

fn normal([a, b, c]: Triangle) -> Option<Vec3> {
    (b - a).cross(c - a).try_normalize()
}

// Intersect a triangle with the other triangle's plane. Project the resulting
// segment onto the line common to the two planes.
fn interval(tri: Triangle, origin: Vec3, plane: Vec3, axis: Vec3) -> Option<(f32, f32)> {
    let distances = tri.map(|p| (p - origin).dot(plane));
    if !distances.iter().any(|&d| d < -EPS) || !distances.iter().any(|&d| d > EPS) {
        return None;
    }
    let mut lo = f32::INFINITY;
    let mut hi = f32::NEG_INFINITY;
    for (i, j) in [(0, 1), (1, 2), (2, 0)] {
        let (a, b) = (distances[i], distances[j]);
        if (a < 0.) != (b < 0.) {
            let x = tri[i].lerp(tri[j], a / (a - b)).dot(axis);
            lo = lo.min(x);
            hi = hi.max(x);
        }
    }
    Some((lo, hi))
}

fn crosses(a: Triangle, b: Triangle) -> bool {
    let (Some(na), Some(nb)) = (normal(a), normal(b)) else {
        return false;
    };
    let Some(axis) = na.cross(nb).try_normalize() else {
        return false;
    };
    let Some((lo, hi)) = interval(a, b[0], nb, axis) else {
        return false;
    };
    let Some((left, right)) = interval(b, a[0], na, axis) else {
        return false;
    };
    hi.min(right) - lo.max(left) > EPS
}

#[derive(Clone, Copy)]
struct Bounds(Vec3, Vec3);

impl Bounds {
    fn new([a, b, c]: Triangle) -> Self {
        Self(a.min(b).min(c), a.max(b).max(c))
    }

    fn overlaps(self, other: Self) -> bool {
        self.0.cmple(other.1).all() && self.1.cmpge(other.0).all()
    }
}

struct Face {
    bounds: Bounds,
    layer: usize,
    index: usize,
    counted_for: usize,
}

// A flat tree of target faces. Each node records the index following its
// subtree so an entire disjoint region can be skipped without a query stack.
struct Node {
    bounds: Bounds,
    next: usize,
    leaf: std::ops::Range<usize>,
}

fn build(
    nodes: &mut Vec<Node>,
    faces: &mut [Face],
    start: usize,
    cancelled: &impl Fn() -> bool,
) -> Option<()> {
    if faces.len() >= 512 && cancelled() {
        return None;
    }
    let mut bounds = faces[0].bounds;
    for f in &faces[1..] {
        bounds.0 = bounds.0.min(f.bounds.0);
        bounds.1 = bounds.1.max(f.bounds.1);
    }
    let index = nodes.len();
    nodes.push(Node {
        bounds,
        next: 0,
        leaf: 0..0,
    });
    if faces.len() <= 8 {
        nodes[index].leaf = start..start + faces.len();
    } else {
        let size = bounds.1 - bounds.0;
        let axis = if size.x >= size.y && size.x >= size.z {
            0
        } else if size.y >= size.z {
            1
        } else {
            2
        };
        let mid = faces.len() / 2;
        let center = |f: &Face| f.bounds.0[axis] + f.bounds.1[axis];
        faces.select_nth_unstable_by(mid, |a, b| center(a).total_cmp(&center(b)));
        let (left, right) = faces.split_at_mut(mid);
        build(nodes, left, start, cancelled)?;
        build(nodes, right, start + mid, cancelled)?;
    }
    nodes[index].next = nodes.len();
    Some(())
}

fn visible(mesh: &Preview) -> impl Iterator<Item = usize> + '_ {
    let mut sections = mesh.sections.iter().peekable();
    (0..mesh.triangles.len()).filter(move |&index| {
        while sections.next_if(|s| s.end <= index).is_some() {}
        !sections.peek().is_some_and(|s| s.hidden)
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Coverage {
    Empty,
    Solid,
    Mixed,
}

// Overlay frames and motion scans share immutable diffuse pixels. A weak
// reference prevents address reuse without retaining the pixel buffer, and
// Arc::make_mut detaches edited pixels from any previous classification.
fn map_coverage(data: &Arc<Vec<u8>>) -> Coverage {
    type Entry = (Weak<Vec<u8>>, Coverage);
    static CACHE: Mutex<Vec<Entry>> = Mutex::new(Vec::new());
    let key = Arc::as_ptr(data);
    {
        let cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, value)) = cache.iter().find(|(pixels, _)| pixels.as_ptr() == key) {
            return *value;
        }
    }
    // Scan outside the lock. A mixed map only needs one texel of each kind.
    let visible = data[3] >= 32;
    let value = if data.chunks_exact(4).any(|p| (p[3] >= 32) != visible) {
        Coverage::Mixed
    } else if visible {
        Coverage::Solid
    } else {
        Coverage::Empty
    };
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache.retain(|(pixels, _)| pixels.strong_count() > 0 && pixels.as_ptr() != key);
    if cache.len() >= 256 {
        cache.remove(0);
    }
    cache.push((Arc::downgrade(data), value));
    value
}

// The base diffuse level determines cut-out coverage. Bound the whole UV
// triangle rather than sampling its corners, which could miss a thin strap.
fn invisible_patch(
    mesh: &Preview,
    index: usize,
    map: &crate::preview::Texture,
    budget: &mut usize,
) -> bool {
    if *budget == 0 {
        return false;
    }
    let size = Vec2::new(map.w as f32, map.h as f32);
    let (mut lo, mut hi) = (size, Vec2::ZERO);
    for vertex in mesh.triangles[index] {
        let i = vertex as usize;
        let Some(v) = mesh.vertices.get(i) else { return false };
        let uv = Vec2::new(v[3], v[4]);
        if mesh.has_uv.get(i) != Some(&true)
            || !uv.cmpge(Vec2::ZERO).all()
            || !uv.cmplt(Vec2::ONE).all()
        {
            return false;
        }
        let p = uv * size - Vec2::splat(0.5);
        lo = lo.min(p);
        hi = hi.max(p);
    }
    // Include both bilinear taps, including neighbours across repeat seams.
    let (x0, y0) = (lo.x.floor() as isize, lo.y.floor() as isize);
    let (x1, y1) = (hi.x.floor() as isize + 1, hi.y.floor() as isize + 1);
    let area = ((x1 - x0 + 1) as usize).saturating_mul((y1 - y0 + 1) as usize);
    if area > 256 || area > *budget {
        return false;
    }
    for y in y0..=y1 {
        let row = y.rem_euclid(map.h as isize) as usize * map.w;
        for x in x0..=x1 {
            *budget -= 1;
            let i = row + x.rem_euclid(map.w as isize) as usize;
            if map.data[4 * i + 3] >= 32 {
                return false;
            }
        }
    }
    true
}

impl Preview {
    // Keep vertex buffers between scan samples. Garments attached to the same
    // immutable rig share one set of skin transforms within each sample.
    fn clipping_points(
        &self,
        phase: Option<f32>,
        triangles: &[Vec<usize>],
        points: &mut Vec<Vec<Vec3>>,
    ) {
        points.resize_with(triangles.len(), Vec::new);
        let mut cache = std::collections::HashMap::new();
        let mut matrices = Vec::new();
        let mut slots = Vec::new();
        for ((part, indices), out) in self.visible_layers().zip(triangles).zip(points) {
            out.clear();
            if indices.is_empty() {
                continue;
            }
            let positions = part.positions().take(part.normals.len());
            let Some(phase) = phase else {
                out.extend(positions);
                continue;
            };
            slots.clear();
            for rig in &part.rigs {
                let slot = cache.entry(Arc::as_ptr(&rig.0)).or_insert_with(|| {
                    let mut globals = rig.globals_with_clip(
                        (phase * std::f32::consts::TAU).sin(),
                        self.animation.as_ref(),
                        phase,
                        self.animation_root_motion,
                    );
                    for (global, inverse) in globals.iter_mut().zip(&rig.inverse_bind) {
                        *global = *global * *inverse;
                    }
                    matrices.push(globals);
                    matrices.len() - 1
                });
                slots.push(*slot);
            }
            out.extend(positions.enumerate().map(|(i, point)| {
                if let Some(skin) = part.skin.get(i).copied().flatten()
                    && let Some(&slot) = skin.rig.and_then(|rig| slots.get(rig))
                    && skin.mapped(&part.rigs)
                {
                    skin.transform_point(&matrices[slot], point)
                } else {
                    point
                }
            }));
        }
    }

    // Keep the selected region in model space. Moving to another sample
    // must not follow the garment or alter the user's saved camera.
    pub(crate) fn frame_crossings(&mut self, camera: ViewportCamera) -> Result<()> {
        let points: Vec<_> = self.visible_layers()
            .map(|part| self.posed_geometry(part, self.pose_phase).1)
            .collect();
        let flags = self.clipping_faces(points.iter().map(Vec::as_slice));
        let (mut lo, mut hi) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
        for (i, (mesh, hits)) in self.visible_layers().zip(flags).enumerate() {
            if self.clipping_layers[i] != Some(false) {
                continue;
            }
            for (face, hit) in mesh.triangles.iter().zip(hits) {
                if hit {
                    for &v in face {
                        let p = points[i][v as usize];
                        lo = lo.min(p);
                        hi = hi.max(p);
                    }
                }
            }
        }
        let centre = (lo + hi) * 0.5;
        let radius = (hi - lo).length() * 0.5;
        ensure!(centre.is_finite() && radius.is_finite(), "No crossings in this pose");
        self.profile_frame("before", camera);
        self.crossing_frame = Some((centre, radius.max(0.04), camera));
        self.profile_frame("focused", camera);
        Ok(())
    }

    pub(crate) fn crossings_framed(&self) -> bool {
        self.crossing_frame.is_some()
    }

    pub(crate) fn clear_crossing_frame(&mut self, camera: ViewportCamera) {
        if self.crossing_frame.take().is_some() {
            self.profile_frame("restored", camera);
        }
    }

    fn profile_frame(&self, state: &str, camera: ViewportCamera) {
        if std::env::var_os("VCLOTH_PROFILE").is_some() {
            let camera = self.crossing_camera(camera);
            let frame = self.crossing_frame.map(|(centre, radius, _)| (centre, radius));
            eprintln!("clipping camera {state} view={:?} pan={:?} frame={frame:?}", camera.view, camera.pan);
        }
    }

    pub(in crate::preview) fn crossing_camera(&self, mut camera: ViewportCamera) -> ViewportCamera {
        if let Some((_, _, base)) = self.crossing_frame {
            camera.view[2] = (camera.view[2] / base.view[2]).clamp(0.1, 8.);
            camera.pan = [camera.pan[0] - base.pan[0], camera.pan[1] - base.pan[1]];
        }
        camera
    }

    fn clipping_triangles(&self) -> Vec<Vec<usize>> {
        let mut coverage = std::collections::HashMap::new();
        let mut budget = 1_000_000;
        self.visible_layers().zip(&self.clipping_layers).map(|(mesh, role)| {
            if role.is_none() {
                return Vec::new();
            }
            let mut last = None;
            visible(mesh).filter(|&index| {
                let surface = mesh.surfaces.get(index).copied().unwrap_or_default();
                if !mesh.texture_override && surface.diffuse.is_some_and(|i| i >= mesh.materials.len()) {
                    return true;
                }
                let Some(texture) = mesh.diffuse_map(surface) else { return true };
                if texture.data.is_empty()
                    || texture.w.checked_mul(texture.h).and_then(|n| n.checked_mul(4)) != Some(texture.data.len())
                {
                    return true;
                }
                let key = Arc::as_ptr(&texture.data);
                let covered = if let Some((previous, covered)) = last && previous == key {
                    covered
                } else {
                    let covered = *coverage.entry(key).or_insert_with(|| map_coverage(&texture.data));
                    last = Some((key, covered));
                    covered
                };
                match covered {
                    Coverage::Empty => false,
                    Coverage::Solid => true,
                    Coverage::Mixed => surface.uv_material.is_some()
                        || !invisible_patch(mesh, index, texture, &mut budget),
                }
            }).collect()
        }).collect()
    }

    /// Assembly supplies body layers first, with the selected garment at the
    /// root and pinned garments after the bodies. None excludes a layer.
    pub(crate) fn set_clipping_layers(&mut self, bodies: &[bool], garments: &[bool]) -> Result<()> {
        ensure!(
            !garments.is_empty() && bodies.len() + garments.len() == self.parts.len() + 1,
            "Unexpected outfit layers for clipping detection"
        );
        self.clipping_layers.clear();
        self.clipping_names.clear();
        self.clipping_focus = None;
        self.crossing_frame = None;
        let enabled = if self.between_garments {
            garments.iter().filter(|&&g| g).count() >= 2
        } else {
            bodies.contains(&true) && garments.contains(&true)
        };
        if enabled {
            self.clipping_layers.push(garments[0].then_some(false));
            self.clipping_layers
                .extend(bodies.iter().map(|b| b.then_some(true)));
            self.clipping_layers
                .extend(garments[1..].iter().map(|g| g.then_some(false)));
        }
        Ok(())
    }

    pub(crate) fn scan_intersections(
        &self,
        detailed: bool,
        cancelled: impl Fn() -> bool,
    ) -> Result<Vec<crate::preview::ClippingTrack>> {
        let phases = match &self.animation {
            Some(clip) if detailed => {
                let n = clip.clipping_intervals();
                (0..=n).map(|i| Some(i as f32 / n as f32)).collect()
            }
            Some(_) => (0..24).map(|i| Some(i as f32 / 24.)).collect(),
            None => vec![self.pose_phase],
        };
        self.scan_phases(phases, None, cancelled)
    }

    pub(crate) fn scan_phases(
        &self,
        phases: Vec<Option<f32>>,
        selected_pair: Option<(usize, usize)>,
        cancelled: impl Fn() -> bool,
    ) -> Result<Vec<crate::preview::ClippingTrack>> {
        let samples = phases.len();
        use crate::preview::ClippingTrack;
        ensure!(!cancelled(), "Scan cancelled");
        let triangles = self.clipping_triangles();
        ensure!(
            self.visible_layers().count() == triangles.len() || triangles.is_empty(),
            "Unable to inspect this pose"
        );
        if self.between_garments {
            ensure!(
                triangles.iter()
                    .zip(&self.clipping_layers)
                    .filter(|(faces, role)| **role == Some(false) && !faces.is_empty())
                    .take(2)
                    .count()
                    == 2,
                "Show two supported garments together. Pin a layer and show the outfit."
            );
        } else {
            ensure!(
                [true, false].into_iter().all(|body| triangles.iter()
                    .zip(&self.clipping_layers)
                    .any(|(faces, role)| *role == Some(body) && !faces.is_empty())),
                "Show a body and a supported garment together to scan for clipping."
            );
        }
        let mut result = vec![ClippingTrack {
            layer: None,
            partner: None,
            frames: Vec::with_capacity(samples),
        }];
        for (layer, (faces, role)) in triangles.iter().zip(&self.clipping_layers).enumerate() {
            if *role == Some(false) && !faces.is_empty() {
                result.push(ClippingTrack {
                    layer: Some(layer),
                    partner: None,
                    frames: Vec::with_capacity(samples),
                });
            }
        }
        let mut pairs = std::collections::BTreeMap::new();
        // A pair that crossed elsewhere in the clip can be clear throughout
        // the refined interval. Keep its timeline and overlay isolated.
        if let Some(pair) = selected_pair {
            pairs.insert(pair, vec![0; samples]);
        }
        let mut points = Vec::new();
        for (i, phase) in phases.into_iter().enumerate() {
            ensure!(!cancelled(), "Scan cancelled");
            self.clipping_points(phase, &triangles, &mut points);
            let hits = self.intersections_for(points.iter().map(Vec::as_slice), &triangles, None, &cancelled, |a, b, count| {
                pairs.entry((a, b)).or_insert_with(|| vec![0; samples])[i] = count;
            }).ok_or_else(|| anyhow::anyhow!("Scan cancelled"))?;
            ensure!(!hits.is_empty(), "Unable to inspect this pose");
            let mut total = 0;
            for track in &mut result[1..] {
                let count = hits[track.layer.unwrap()]
                    .iter()
                    .filter(|hit| **hit)
                    .count();
                track.frames.push((phase, count));
                total += count;
            }
            result[0].frames.push((phase, total));
        }
        // A triangle may touch several garments. Pair counts are independent
        // and must never be added into the unique all-garments totals.
        let mut pairs: Vec<_> = pairs.into_iter().collect();
        pairs.sort_by_cached_key(|(_, counts)| std::cmp::Reverse(counts.iter().copied().max()));
        for ((a, b), counts) in pairs {
            let frames = result[0].frames.iter().zip(counts)
                .map(|(&(phase, _), count)| (phase, count)).collect();
            result.push(ClippingTrack { layer: Some(a), partner: Some(b), frames });
        }
        Ok(result)
    }

    pub(crate) fn clipping_faces<'a>(
        &self,
        poses: impl Iterator<Item = &'a [Vec3]>,
    ) -> Vec<Vec<bool>> {
        // The static false predicate lets the optimiser remove polling from rendering.
        self.intersections_for(poses, &self.clipping_triangles(), self.clipping_focus, &|| false, |_, _, _| {})
            .unwrap_or_default()
    }

    fn intersections_for<'a>(
        &self,
        poses: impl Iterator<Item = &'a [Vec3]>,
        triangles: &[Vec<usize>],
        focus: Option<(usize, Option<usize>)>,
        cancelled: &impl Fn() -> bool,
        mut pair: impl FnMut(usize, usize, usize),
    ) -> Option<Vec<Vec<bool>>> {
        let layers: Vec<_> = self.visible_layers().zip(poses).collect();
        if layers.len() != self.clipping_layers.len() || layers.is_empty() {
            return Some(Vec::new());
        }
        let triangle = |layer: usize, index: usize| {
            let (mesh, points) = layers[layer];
            mesh.triangles[index].map(|v| points[v as usize])
        };
        let mut hits = Vec::with_capacity(layers.len());
        let mut faces = Vec::new();
        for (i, &(mesh, points)) in layers.iter().enumerate() {
            if !triangles[i].is_empty() && points.len() != mesh.vertices.len() {
                return Some(Vec::new());
            }
            hits.push(vec![false; mesh.triangles.len()]);
        }
        // For clothing pairs, build one tree per target garment. Only query
        // earlier garments so a dense mesh never tests against itself.
        let targets = if self.between_garments {
            layers.len()
        } else {
            1
        };
        let mut nodes = Vec::new();
        let mut visits = 0usize;
        for target in 0..targets {
            if cancelled() {
                return None;
            }
            faces.clear();
            nodes.clear();
            if self.between_garments && (target == 0 || self.clipping_layers[target] != Some(false)
                || focus.is_some_and(|(_, partner)| partner.is_some_and(|b| b != target)))
            {
                continue;
            }
            for (layer, indices) in triangles.iter().enumerate() {
                if self.between_garments {
                    if layer != target {
                        continue;
                    }
                } else if self.clipping_layers[layer] != Some(true) {
                    continue;
                }
                faces.extend(indices.iter().map(|&index| Face {
                    bounds: Bounds::new(triangle(layer, index)),
                    layer,
                    index,
                    counted_for: usize::MAX,
                }));
            }
            if faces.is_empty() {
                if self.between_garments {
                    continue;
                }
                return Some(Vec::new());
            }
            build(&mut nodes, &mut faces, 0, cancelled)?;
            for (layer, indices) in triangles.iter().enumerate() {
                if self.clipping_layers[layer] != Some(false)
                    || (self.between_garments && layer >= target)
                    || focus.is_some_and(|(i, partner)| i != layer && !(self.between_garments && partner.is_none() && i == target))
                {
                    continue;
                }
                let mut crossing_faces = 0;
                for &index in indices {
                    let mut counted = false;
                    let garment = triangle(layer, index);
                    let bounds = Bounds::new(garment);
                    let mut cursor = 0;
                    while let Some(node) = nodes.get(cursor) {
                        // A single garment face can visit the entire tree. Count
                        // actual visits across queries, including disjoint roots.
                        visits = visits.wrapping_add(1);
                        if visits.is_multiple_of(1024) && cancelled() {
                            return None;
                        }
                        if !node.bounds.overlaps(bounds) {
                            cursor = node.next;
                            continue;
                        }
                        for face in &mut faces[node.leaf.clone()] {
                            if face.bounds.overlaps(bounds)
                                && crosses(garment, triangle(face.layer, face.index))
                            {
                                if self.between_garments {
                                    if !counted {
                                        crossing_faces += 1;
                                        counted = true;
                                    }
                                    if face.counted_for != layer {
                                        face.counted_for = layer;
                                        crossing_faces += 1;
                                    }
                                }
                                hits[layer][index] = true;
                                hits[face.layer][face.index] = true;
                            }
                        }
                        cursor += 1;
                    }
                }
                if crossing_faces != 0 {
                    pair(layer, target, crossing_faces);
                }
            }
        }
        Some(hits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::Section;

    const BODY: Triangle = [Vec3::ZERO, Vec3::X, Vec3::Y];
    const CLOTH: Triangle = [
        Vec3::new(0.2, 0.2, -0.5),
        Vec3::new(0.2, 0.2, 0.5),
        Vec3::new(0.6, 0.2, 0.5),
    ];

    #[test]
    fn requires_interior_crossing_on_both_surfaces() {
        assert!(crosses(BODY, CLOTH));
        assert!(crosses([CLOTH[1], CLOTH[0], CLOTH[2]], BODY));
        assert!(!crosses(BODY, BODY));
        assert!(!crosses(BODY, [Vec3::ZERO; 3]));
        assert!(!crosses(BODY, [Vec3::X, Vec3::Y, Vec3::Z]));
        assert!(!crosses(BODY, CLOTH.map(|p| p + Vec3::Z * 0.5)));
        // Bounding boxes overlap but the two plane slices are disjoint.
        assert!(!crosses(BODY, CLOTH.map(|p| p + Vec3::Y * 0.7)));
    }

    fn mesh() -> Preview {
        Preview {
            vertices: vec![[0.; 5]; 3],
            triangles: vec![[0, 1, 2]],
            ..Default::default()
        }
    }

    #[test]
    fn cancelled_single_pose_stops_during_bvh_traversal() -> Result<()> {
        let mut scene = crossing_scene();
        scene.triangles.resize(8192, [0, 1, 2]);
        scene.set_clipping_layers(&[true], &[true])?;
        // One target with one leaf. Cancellation arrives after the phase and
        // tree setup, while the garment is still being tested against that leaf.
        let polls = std::cell::Cell::new(0);
        let result = scene.scan_phases(vec![None], None, || {
            polls.set(polls.get() + 1);
            polls.get() >= 5
        });
        assert!(matches!(result, Err(e) if e.to_string() == "Scan cancelled"));
        let hits = scene.clipping_faces([&CLOTH[..], &BODY].into_iter());
        assert_eq!(hits[0], vec![true; 8192]);
        Ok(())
    }

    #[test]
    fn coverage_follows_pixel_edits_without_retaining_buffers() {
        let mut pixels = Arc::new(vec![0, 0, 0, 32, 0, 0, 0, 255]);
        let original = Arc::clone(&pixels);
        assert_eq!(map_coverage(&pixels), Coverage::Solid);
        Arc::make_mut(&mut pixels)[3] = 31;
        assert_eq!(map_coverage(&pixels), Coverage::Mixed);
        assert_eq!(map_coverage(&original), Coverage::Solid);
        Arc::make_mut(&mut pixels)[7] = 0;
        assert_eq!(map_coverage(&pixels), Coverage::Empty);
        assert_eq!(Arc::strong_count(&pixels), 1);
    }

    #[test]
    fn cutout_checks_keep_visible_neighbours_and_uncertain_faces() -> Result<()> {
        let mut scene = mesh();
        scene.has_uv = vec![true; 3];
        let mut data = vec![31; 32 * 32 * 4];
        data[4 * (5 * 32 + 5) + 3] = 32;
        data[4 * 31 + 3] = 32;
        scene.texture = Some(crate::preview::Texture {
            w: 32,
            h: 32,
            data: data.into(),
            mips: vec![],
            thumbnail: Default::default(),
        });
        scene.parts.push(mesh());
        scene.set_clipping_layers(&[true], &[true])?;
        let check = |scene: &mut Preview, points: [[f32; 2]; 3]| {
            for (v, [x, y]) in scene.vertices.iter_mut().zip(points) {
                v[3] = x / 32.;
                v[4] = y / 32.;
            }
            !scene.clipping_triangles()[0].is_empty()
        };
        let clear = [[10., 10.], [12., 10.], [10., 12.]];
        assert!(!check(&mut scene, clear));
        assert!(check(&mut scene, [[2., 2.], [11., 2.], [2., 11.]])); // interior
        assert!(check(&mut scene, [[4.75, 5.5]; 3])); // bilinear neighbour
        assert!(check(&mut scene, [[0., 0.5]; 3])); // repeat seam
        assert!(check(&mut scene, [[-1., 10.]; 3]));
        assert!(check(&mut scene, [[f32::NAN, 10.]; 3]));
        assert!(check(&mut scene, [[10., 10.], [31., 10.], [10., 31.]])); // oversized
        scene.has_uv[1] = false;
        assert!(check(&mut scene, clear));
        scene.has_uv[1] = true;
        scene.surfaces.push(crate::preview::materials::Surface {
            uv_material: Some((0, 0)),
            ..Default::default()
        });
        assert!(check(&mut scene, clear));
        scene.surfaces.clear();
        scene.texture.as_mut().unwrap().w = usize::MAX;
        assert!(check(&mut scene, clear));
        Ok(())
    }

    #[test]
    fn scans_and_overlay_skip_invisible_diffuse_maps_on_both_sides() -> Result<()> {
        use crate::preview::{Texture, materials::{Material, Source, Surface}};
        let texture = |alpha: u8| Texture {
            w: 2,
            h: 1,
            data: vec![255, 255, 255, 0, 255, 255, 255, alpha].into(),
            mips: vec![],
            thumbnail: Default::default(),
        };
        // Coincident triangles with different materials. The first map is
        // entirely below the cutoff. The second has just one surviving texel.
        let surface = |points: Triangle| Preview {
            vertices: points.map(|p| [p.x, p.y, p.z, 0.75, 0.]).to_vec(),
            normals: vec![[0.; 3]; 3],
            triangles: vec![[0, 1, 2]; 2],
            texture: Some(texture(32)),
            materials: vec![Material { source: Source::Embedded(0), texture: texture(31) }],
            surfaces: vec![Surface { diffuse: Some(0), ..Default::default() }, Surface::default()],
            ..Default::default()
        };
        let mut scene = surface(CLOTH);
        scene.parts.push(surface(BODY));
        scene.set_clipping_layers(&[true], &[true])?;
        let flags = |scene: &Preview| scene.clipping_faces([&CLOTH[..], &BODY].into_iter());
        assert_eq!(flags(&scene), vec![vec![false, true]; 2]);
        let tracks = scene.scan_phases(vec![Some(0.), Some(1.)], None, || false)?;
        assert_eq!(tracks[0].frames, [(Some(0.), 1), (Some(1.), 1)]);

        scene.between_garments = true;
        scene.set_clipping_layers(&[], &[true, true])?;
        let count = |scene: &Preview| -> Result<usize> {
            Ok(scene.scan_intersections(false, || false)?[0].frames[0].1)
        };
        assert_eq!(count(&scene)?, 2);
        scene.texture_override = true;
        assert_eq!(count(&scene)?, 3);
        scene.parts[0].texture_override = true;
        assert_eq!(count(&scene)?, 4);
        scene.parts[0].texture = Some(texture(0));
        assert!(flags(&scene).iter().flatten().all(|&hit| !hit));
        assert!(count(&scene).is_err());
        Ok(())
    }

    #[test]
    fn clipping_tracks_pose_visibility_and_layer_roles() -> Result<()> {
        let mut scene = mesh();
        scene.parts = vec![mesh(), mesh(), mesh()];
        assert!(scene.set_clipping_layers(&[true], &[true]).is_err());
        scene.set_clipping_layers(&[true, false], &[true, true])?;
        let apart = CLOTH.map(|p| p + Vec3::Z);
        let poses = [&apart[..], &BODY, &BODY, &CLOTH];
        assert_eq!(
            scene.clipping_faces(poses.into_iter()),
            vec![vec![false], vec![true], vec![false], vec![true]]
        );
        scene.parts[2].sections.push(Section {
            hidden: true,
            end: 1,
            ..Default::default()
        });
        assert!(
            scene
                .clipping_faces(poses.into_iter())
                .iter()
                .flatten()
                .all(|&hit| !hit)
        );
        scene.only_active = true;
        assert!(scene.clipping_faces(poses.into_iter()).is_empty());
        scene.set_clipping_layers(&[false, false], &[true, true])?;
        assert!(scene.clipping_layers.is_empty());
        Ok(())
    }

    #[test]
    fn garment_pairs_skip_body_self_hidden_and_unrelated_layers() -> Result<()> {
        let surface = |points: Triangle| Preview {
            vertices: points.map(|p| [p.x, p.y, p.z, 0., 0.]).to_vec(),
            normals: vec![[0.; 3]; 3],
            ..mesh()
        };
        let mut scene = surface(CLOTH);
        scene.between_garments = true;
        scene.parts = vec![surface(BODY), surface(BODY), surface(CLOTH)];
        scene.set_clipping_layers(&[true], &[true, true, true])?;
        let poses = [&CLOTH[..], &BODY, &BODY, &CLOTH];
        for (focus, expected) in [
            (None, [true, false, true, true]),
            (Some(0), [true, false, true, false]),
            (Some(2), [true, false, true, true]),
            (Some(3), [false, false, true, true]),
        ] {
            scene.clipping_focus = focus.map(|i| (i, None));
            let flags = scene.clipping_faces(poses.into_iter());
            assert_eq!(flags.iter().map(|v| v[0]).collect::<Vec<_>>(), expected);
        }
        scene.parts.remove(0);
        scene.set_clipping_layers(&[], &[true, true, true])?;
        let counts = |v: &Preview| -> Result<Vec<usize>> {
            Ok(v.scan_intersections(false, || false)?
                .iter()
                .map(|t| t.frames[0].1)
                .collect())
        };
        assert_eq!(counts(&scene)?, [3, 1, 1, 1, 2, 2]);
        let tracks = scene.scan_intersections(false, || false)?;
        assert_eq!((tracks[4].layer, tracks[4].partner), (Some(0), Some(1)));
        assert_eq!((tracks[5].layer, tracks[5].partner), (Some(1), Some(2)));
        scene.clipping_focus = Some((0, Some(1)));
        let flags = scene.clipping_faces([&CLOTH[..], &BODY, &CLOTH].into_iter());
        assert_eq!(flags.iter().map(|v| v[0]).collect::<Vec<_>>(), [true, true, false]);
        scene.parts[0].sections.push(Section {
            hidden: true,
            end: 1,
            ..Default::default()
        });
        assert_eq!(counts(&scene)?, [0, 0, 0]);
        scene.only_active = true;
        assert!(counts(&scene).is_err());
        Ok(())
    }

    #[test]
    fn refining_a_clear_pair_preserves_focus_despite_other_crossings() -> Result<()> {
        let surface = |points: Triangle| Preview {
            vertices: points.map(|p| [p.x, p.y, p.z, 0., 0.]).to_vec(),
            normals: vec![[0.; 3]; 3],
            ..mesh()
        };
        let apart = CLOTH.map(|p| p + Vec3::Z);
        let mut scene = surface(CLOTH);
        scene.between_garments = true;
        scene.parts = vec![surface(BODY), surface(apart)];
        scene.set_clipping_layers(&[], &[true, true, true])?;
        scene.clipping_focus = Some((1, Some(2)));
        let phases = vec![Some(0.25), Some(0.5), Some(0.75)];
        let tracks = scene.scan_phases(phases.clone(), Some((1, 2)), || false)?;
        let pairs: Vec<_> = tracks.iter().filter(|t| t.partner.is_some()).collect();
        assert_eq!(pairs.len(), 2);
        assert_eq!((pairs[0].layer, pairs[0].partner), (Some(0), Some(1)));
        assert_eq!((pairs[1].layer, pairs[1].partner), (Some(1), Some(2)));
        for (i, phase) in phases.into_iter().enumerate() {
            assert_eq!(tracks[0].frames[i], (phase, 2));
            assert_eq!(pairs[0].frames[i], (phase, 2));
            assert_eq!(pairs[1].frames[i], (phase, 0));
        }
        let flags = scene.clipping_faces([&CLOTH[..], &BODY, &apart].into_iter());
        assert!(flags.iter().flatten().all(|&hit| !hit));
        let full = scene.scan_intersections(false, || false)?;
        assert_eq!(full.iter().filter(|t| t.partner.is_some()).count(), 1);
        Ok(())
    }

    #[test]
    fn separate_tracks_count_only_the_selected_garment() -> Result<()> {
        let surface = |points: Triangle| Preview {
            vertices: points.map(|p| [p.x, p.y, p.z, 0., 0.]).to_vec(),
            normals: vec![[0.; 3]; 3],
            ..mesh()
        };
        let apart = CLOTH.map(|p| p + Vec3::Z);
        let mut scene = surface(CLOTH);
        scene.parts = vec![surface(BODY), surface(apart), surface(CLOTH)];
        scene.set_clipping_layers(&[true], &[true, true, true])?;
        let poses = [&CLOTH[..], &BODY, &apart, &CLOTH];
        for (focus, expected) in [
            (None, [true, true, false, true]),
            (Some(0), [true, true, false, false]),
            (Some(2), [false, false, false, false]),
            (Some(3), [false, true, false, true]),
        ] {
            scene.clipping_focus = focus.map(|i| (i, None));
            let highlighted = scene.clipping_faces(poses.into_iter());
            assert_eq!(
                highlighted.iter().map(|v| v[0]).collect::<Vec<_>>(),
                expected
            );
            let tracks = scene.scan_intersections(false, || false)?;
            assert_eq!(
                tracks
                    .iter()
                    .map(|t| (t.layer, t.frames[0].1))
                    .collect::<Vec<_>>(),
                [(None, 2), (Some(0), 1), (Some(2), 0), (Some(3), 1)]
            );
        }
        Ok(())
    }

    #[test]
    fn framing_crossings_holds_pose_and_restores_garment_camera() -> Result<()> {
        use glam::Mat3;
        let surface = |points: Triangle| Preview {
            vertices: points.map(|p| [p.x, p.y, p.z, 0., 0.]).to_vec(),
            normals: vec![[0.; 3]; 3],
            ..mesh()
        };
        let mut scene = surface(CLOTH);
        scene.parts.push(surface(BODY));
        scene.parts.push(surface(CLOTH.map(|p| p + Vec3::X * 4.)));
        scene.set_clipping_layers(&[true], &[true, true])?;
        scene.focus_garment(true);
        let camera = ViewportCamera::new([0., 0., 2.], [0.25, -0.5]);
        let fit = |scene: &Preview| {
            let view = scene.crossing_camera(camera);
            scene.camera_fit(Mat3::IDENTITY, Vec2::new(800., 600.), view.view[2])
        };
        let original = fit(&scene);
        scene.clipping_focus = Some((2, None));
        assert!(scene.frame_crossings(camera).is_err());
        assert!(!scene.crossings_framed());
        scene.clipping_focus = Some((0, None));
        scene.frame_crossings(camera)?;
        assert_eq!(scene.crossing_camera(camera), ViewportCamera::new([0., 0., 1.], [0.; 2]));
        let focused = fit(&scene);
        assert!(focused.0.distance(Vec3::new(0.4, 0.2, 0.)) < 1e-5);
        let adjusted = ViewportCamera::new([0.2, 0.3, 3.], [0.5, -0.25]);
        assert_eq!(scene.crossing_camera(adjusted), ViewportCamera::new([0.2, 0.3, 1.5], [0.25; 2]));
        scene.pose_phase = Some(0.75);
        scene.clipping_focus = Some((2, None));
        assert_eq!(fit(&scene), focused);
        scene.clear_crossing_frame(camera);
        assert_eq!(scene.crossing_camera(camera), camera);
        assert_eq!(fit(&scene), original);
        Ok(())
    }

    #[test]
    fn bundled_run_clipping_matches_warm_overlay_faces() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut assets = zip::ZipArchive::new(std::io::Cursor::new(crate::FREEMODE_ZIP))?;
        let mut extract = |name: &str| -> Result<std::path::PathBuf> {
            let path = tmp.path().join(name);
            std::io::copy(
                &mut assets.by_name(&format!("mp_f_freemode_01/{name}"))?,
                &mut std::fs::File::create(&path)?,
            )?;
            Ok(path)
        };
        let mut scene = Preview::load(
            &extract("jbib_000_u.ydd")?,
            Some(&extract("jbib_diff_000_a_uni.ytd")?),
        )?;
        scene.append(Preview::load(
            &extract("uppr_000_r.ydd")?,
            Some(&extract("uppr_diff_000_a_whi.ytd")?),
        )?)?;
        // The head supplies the freemode skeleton but is outside this check.
        scene.append(Preview::load(&extract("head_000_r.ydd")?, None)?)?;
        scene.bind_character_layers();
        scene.set_clipping_layers(&[true, false], &[true])?;
        let (library, index) =
            crate::preview::animation::AnimationLibrary::bundled_motion(true, "run_up")?;
        scene.animation = Some(library.clips()[index].clone());
        let phases = [Some(0.125), Some(0.625)];
        let pose = |phase| {
            scene.visible_layers()
                .map(|part| scene.posed_geometry(part, phase).1)
                .collect::<Vec<_>>()
        };
        let [start, end] = phases.map(pose);
        let triangles = scene.clipping_triangles();
        let mut scan_points = Vec::new();
        for phase in [None, phases[0], phases[1]] {
            scene.clipping_points(phase, &triangles, &mut scan_points);
            let rendered = pose(phase);
            assert_eq!(scan_points[..2], rendered[..2]);
            assert!(scan_points[2].is_empty(), "Excluded head needs no skinning");
        }
        assert_ne!(start[1], end[1], "The upper body must move during the run");
        let overlay = |points: &[Vec<Vec3>]| {
            scene.clipping_faces(points.iter().map(Vec::as_slice))
        };
        let first = overlay(&start);
        let scan = scene.scan_phases(phases.to_vec(), None, || false)?;
        for (i, points) in [&start, &end].into_iter().enumerate() {
            let phase = phases[i];
            let flags = overlay(points);
            if i == 0 {
                assert_eq!(first, flags);
            }
            assert_eq!(flags[0].len(), scene.triangles.len());
            assert!(flags[2].iter().all(|&hit| !hit));
            let crossings = flags[0].iter().filter(|&&hit| hit).count();
            assert_eq!(scan[0].frames[i], (phase, crossings));
            assert_eq!(scan[1].frames[i], (phase, crossings));
        }
        Ok(())
    }

    fn crossing_scene() -> Preview {
        let surface = |points: Triangle| Preview {
            vertices: points.map(|p| [p.x, p.y, p.z, 0., 0.]).to_vec(),
            normals: vec![[0.; 3]; 3],
            ..mesh()
        };
        let mut scene = surface(CLOTH);
        scene.parts.push(surface(BODY));
        scene
    }

    #[test]
    fn garment_tint_cannot_hide_crossing_warnings() -> Result<()> {
        let mut scene = crossing_scene();
        scene.set_clipping_layers(&[true], &[true])?;
        scene.highlight_intersections = true;
        scene.tint = [0.; 3];
        scene.parts[0].tint = [0.; 3];
        let pixels = scene.render(0.4, 0.6, 1., 128, 128);
        assert!(pixels.chunks_exact(4).any(|p| p[0] >= 250 && p[1] <= 49 && p[2] <= 11));
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "Requires VCLOTH_WORKER_EXE and a D3D11 adapter"]
    fn hardware_orbit_preserves_crossings_in_inspection_modes() -> Result<()> {
        use crate::preview::{GpuOutput, RenderMode, TextureQuality};
        let mut scene = crossing_scene();
        scene.set_clipping_layers(&[true], &[true])?;
        scene.highlight_intersections = true;
        for mode in [RenderMode::Clay, RenderMode::Normals] {
            scene.mode = mode;
            let view = Arc::new(scene.clone());
            for yaw in [0.4, 0.4 + std::f32::consts::PI] {
                let camera = ViewportCamera::new([yaw, 0.6, 1.], [0.; 2]);
                let cpu = view.render_viewport(camera, [128; 2]);
                let (gpu, _) = view.orbit_gpu(
                    camera, [128; 2], 128, 1, TextureQuality::Original, GpuOutput::Rgba, None,
                ).unwrap()?;
                let mut compared = 0;
                for (a, b) in cpu.chunks_exact(4).zip(gpu.chunks_exact(4)) {
                    if a[3] != 0 && b[3] != 0 {
                        assert!(a.iter().zip(b).all(|(x, y)| x.abs_diff(*y) <= 2));
                        compared += 1;
                    }
                }
                assert!(compared > 100);
            }
        }
        Ok(())
    }

    #[test]
    fn clipping_overlay_is_visible_and_reversible() -> Result<()> {
        let mut scene = crossing_scene();
        scene.mode = crate::preview::RenderMode::Unlit;
        let render = |v: &Preview| v.render(0.4, 0.6, 1., 128, 128);
        let original = render(&scene);
        scene.set_clipping_layers(&[true], &[true])?;
        assert_eq!(
            scene.scan_intersections(false, || false)?[0].frames,
            vec![(None, 1)]
        );
        assert!(scene.scan_intersections(false, || true).is_err());
        assert_eq!(
            scene.scan_intersections(true, || false)?[0].frames,
            vec![(None, 1)]
        );
        let (lib, index) =
            crate::preview::animation::AnimationLibrary::bundled_motion(true, "run_up")?;
        scene.animation = Some(lib.clips()[index].clone());
        let quick = scene.scan_intersections(false, || false)?;
        let detail = scene.scan_intersections(true, || false)?;
        let quick = &quick[0].frames;
        let detail = &detail[0].frames;
        assert_eq!(quick.len(), 24);
        assert!(quick.iter().all(|sample| detail.contains(sample)));
        assert!((49..=241).contains(&detail.len()));
        assert_eq!(detail.first().unwrap().0, Some(0.));
        assert_eq!(detail.last().unwrap().0, Some(1.));
        assert!(detail.windows(2).all(|w| w[0].0 < w[1].0));
        scene.animation = None;
        scene.only_active = true;
        assert!(scene.scan_intersections(false, || false).is_err());
        scene.only_active = false;
        assert_eq!(original, render(&scene));
        scene.highlight_intersections = true;
        let marked = render(&scene);
        assert_ne!(original, marked);
        assert!(
            marked
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[0] >= 250 && p[1] <= 49 && p[2] <= 11)
        );
        scene.set_clipping_layers(&[false], &[true])?;
        assert_eq!(original, render(&scene));
        Ok(())
    }

    #[test]
    fn clipping_tree_keeps_original_triangle_indices() -> Result<()> {
        let mut scene = mesh();
        let mut body = mesh();
        body.vertices.resize(3 * 33, [0.; 5]);
        body.triangles = (0..33).map(|i| [3 * i, 3 * i + 1, 3 * i + 2]).collect();
        scene.parts.push(body);
        scene.set_clipping_layers(&[true], &[true])?;
        let points: Vec<_> = (0..33)
            .flat_map(|i| BODY.map(|p| p + Vec3::X * (12. - i as f32)))
            .collect();
        let hits = scene.clipping_faces([&CLOTH[..], &points[..]].into_iter());
        assert!(hits[0][0]);
        assert!(hits[1][12]);
        assert_eq!(hits[1].iter().filter(|&&hit| hit).count(), 1);
        Ok(())
    }
}
