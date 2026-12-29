use super::gpu_frame::{MAX_JOINTS, Weight};
use super::*;
use std::sync::{
    Mutex, OnceLock,
    atomic::{AtomicU64, Ordering},
};

// Fixed framing only needs a conservative depth range. A normalized blend
// lies within the union's bounding box because all skin weights are positive.
struct JointBounds(Vec<(Vec3, Vec3)>);

impl JointBounds {
    fn new(scene: &Preview, layers: &[Vec<Weight>], count: usize) -> Self {
        let mut boxes = vec![(Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)); count + 1];
        for (part, weights) in scene.visible_layers().zip(layers) {
            for (point, weight) in part.framing_points(part.positions().zip(weights)) {
                let mut include = |index: usize| {
                    let (lo, hi) = &mut boxes[index];
                    *lo = lo.min(point);
                    *hi = hi.max(point);
                };
                if weight.values == [0; 4] {
                    include(count);
                } else {
                    for (id, value) in weight.indices.into_iter().zip(weight.values) {
                        if value != 0 {
                            include(id as usize);
                        }
                    }
                }
            }
        }
        Self(boxes)
    }

    fn depth(&self, matrices: &[glam::Affine3A]) -> Option<(Vec3, Vec3)> {
        let mut min = Vec3::splat(f32::MAX);
        let mut max = Vec3::splat(f32::MIN);
        let transforms = matrices.iter().copied().chain([glam::Affine3A::IDENTITY]);
        for (&(lo, hi), transform) in self.0.iter().zip(transforms) {
            if lo.x > hi.x {
                continue;
            }
            let center = transform.transform_point3((lo + hi) * 0.5);
            let half = Mat3::from(transform.matrix3).abs() * ((hi - lo) * 0.5);
            min = min.min(center - half);
            max = max.max(center + half);
        }
        (min.x <= max.x).then_some((min, max))
    }
}

struct Binding {
    joint_bounds: Option<JointBounds>,
    static_bounds: Option<orbit_bounds::OrbitBounds>,
    uv_targets: Vec<u16>,
    layers: Vec<Vec<Weight>>,
    rigs: Vec<(usize, usize)>,
    joints: Vec<(usize, usize)>,
}

impl Binding {
    fn new(scene: &Preview) -> Option<Self> {
        let uv_targets = scene
            .animation
            .as_ref()
            .map(|clip| clip.uv_targets())
            .unwrap_or_default();
        // Only exact matches can share pose matrices, including inverse bind transforms.
        let mut unique: Vec<&Rig> = Vec::new();
        let mut rigs = Vec::new();
        // Bone indices are dense within a rig. Resolve each nonzero influence
        // by direct lookup, preserving first-use order in the GPU palette.
        let mut slots = Vec::new();
        let mut joints = Vec::new();
        let mut layers = Vec::new();
        for (layer, part) in scene.visible_layers().enumerate() {
            let ids: Vec<_> = part
                .rigs
                .iter()
                .enumerate()
                .map(|(index, rig)| {
                    unique
                        .iter()
                        .position(|other| *other == rig)
                        .unwrap_or_else(|| {
                            unique.push(rig);
                            slots.push(vec![u16::MAX; rig.bones.len()]);
                            rigs.push((layer, index));
                            rigs.len() - 1
                        })
                })
                .collect();
            let mut weights = vec![Weight::default(); part.vertices.len()];
            for (out, skin) in weights.iter_mut().zip(&part.skin) {
                let Some(skin) = skin.filter(|s| s.mapped(&part.rigs)) else {
                    continue;
                };
                let mut indices = [0u16; 4];
                for (i, weight) in skin.weights.into_iter().enumerate() {
                    if weight == 0 {
                        continue;
                    }
                    let rig = ids[skin.rig?];
                    let bone = skin.bones[i] as usize;
                    let index = &mut slots[rig][bone];
                    if *index == u16::MAX {
                        if joints.len() >= MAX_JOINTS {
                            return None;
                        }
                        *index = joints.len() as u16;
                        joints.push((rig, bone));
                    }
                    indices[i] = *index;
                }
                *out = Weight {
                    indices,
                    values: skin.weights,
                    uv_slot: 0,
                };
            }
            layers.push(weights);
        }
        if !(1..=MAX_JOINTS).contains(&(joints.len() + uv_targets.len())) {
            return None;
        }
        let fixed = scene.fixed_pose_camera();
        Some(Self {
            joint_bounds: (fixed && !joints.is_empty())
                .then(|| JointBounds::new(scene, &layers, joints.len())),
            static_bounds: if joints.is_empty() || fixed {
                orbit_bounds::OrbitBounds::new(scene)
            } else {
                None
            },
            uv_targets,
            layers,
            rigs,
            joints,
        })
    }
}

type PlaybackKey = ([usize; 2], super::budget::Request, u32, u32, u64);

#[derive(Default)]
pub struct PlaybackCache {
    binding: OnceLock<Option<Binding>>,
    key: Mutex<Option<PlaybackKey>>,
}
impl PlaybackCache {
    pub fn render(
        &self,
        scene: &Preview,
        camera: ViewportCamera,
        size: [usize; 2],
        (budget, samples, quality): (u32, u32, TextureQuality),
        output: GpuOutput,
        shadow: Option<&mut Option<GroundShadow>>,
    ) -> Option<Result<(Vec<u8>, String)>> {
        if scene.highlight_intersections && !scene.clipping_layers.is_empty() {
            return None;
        }
        let phase = scene.pose_phase.filter(|p| p.is_finite())?;
        if !valid_viewport(size) || !camera.valid() || !scene.supports_acceleration() {
            return None;
        }
        let binding = self.binding.get_or_init(|| Binding::new(scene)).as_ref()?;
        let limit = scene.streamed_limit(quality, size, camera.view[2], budget);
        let id = {
            static NEXT: AtomicU64 = AtomicU64::new(1 << 63);
            let mut key = self.key.lock().ok()?;
            if !key.is_some_and(|(s, l, b, n, _)| (s, l, b, n) == (size, limit, budget, samples)) {
                *key = Some((
                    size,
                    limit,
                    budget,
                    samples,
                    NEXT.fetch_add(1, Ordering::Relaxed),
                ));
            }
            key.as_ref()?.4
        };
        let swing = (phase * std::f32::consts::TAU).sin();
        let mut lines = Vec::new();
        let mut contacts = None;
        let layers: Vec<_> = scene.visible_layers().collect();
        let matrices: Vec<_> = binding
            .rigs
            .iter()
            .map(|&(layer, index)| {
                let rig = &layers[layer].rigs[index];
                let globals = rig.globals_with_clip(
                    swing,
                    scene.animation.as_ref(),
                    phase,
                    scene.animation_root_motion,
                );
                if shadow.is_some() && contacts.is_none() {
                    contacts = shadow::feet(rig, Some(&globals));
                }
                if scene.show_skeleton {
                    for (index, bone) in rig.bones.iter().enumerate() {
                        if let Some(parent) = bone.parent {
                            lines.push([
                                globals[index].translation.into(),
                                globals[parent].translation.into(),
                            ]);
                        }
                    }
                }
                rig.skin_matrices(&globals)
            })
            .collect();
        let mut palette = Vec::with_capacity(binding.joints.len() + binding.uv_targets.len());
        let mut positions = Vec::with_capacity(binding.joints.len());
        for &(rig, joint) in &binding.joints {
            let (m, n) = matrices[rig][joint];
            let linear = Mat3::from(m.matrix3).transpose();
            let normal = n.transpose();
            let mut rows = [[0.; 4]; 6];
            for i in 0..3 {
                rows[i] = linear.col(i).extend(m.translation[i]).to_array();
                rows[i + 3] = normal.col(i).extend(0.).to_array();
            }
            palette.push(rows);
            positions.push(m);
        }
        if let Some(clip) = &scene.animation {
            for &target in &binding.uv_targets {
                let [u, v] = clip.uv_rows_for(target, phase);
                let mut rows = [[0.; 4]; 6];
                rows[0] = u.extend(0.).to_array();
                rows[1] = v.extend(0.).to_array();
                palette.push(rows);
            }
        }
        // UV-only frames share geometry. Avoid rebuilding a position buffer
        // when the only changes are texture coordinates.
        let mut points = Vec::new();
        if !binding.joints.is_empty() && binding.joint_bounds.is_none() {
            for (part, weights) in scene.visible_layers().zip(&binding.layers) {
                points.extend(part.framing_points(part.positions().zip(weights)).map(
                    |(
                        p,
                        &Weight {
                            indices,
                            values: weights,
                            ..
                        },
                    )| {
                        if weights == [0; 4] {
                            return p;
                        }
                        let mut sum = Vec3::ZERO;
                        let mut total = 0.;
                        for (idx, w) in indices.into_iter().zip(weights) {
                            if w != 0 {
                                sum += positions[idx as usize].transform_point3(p) * f32::from(w);
                                total += f32::from(w);
                            }
                        }
                        sum / total
                    },
                ));
            }
        }
        let depth = binding
            .joint_bounds
            .as_ref()
            .and_then(|bounds| bounds.depth(&positions));
        Some(scene.project_resident(
            camera,
            size,
            Projection {
                shadow: shadow.map(|out| (out, contacts)),
                bounds: binding.static_bounds.as_ref(),
                points: &points,
                posed_framing: !points.is_empty(),
                depth_bounds: depth,
                bones: &lines,
            },
            output,
            |transform| {
                worker::skinned(id, transform, palette, || {
                    let mut builder = gpu_frame::Builder::for_scene(scene, size, limit, budget);
                    builder.object_space = true;
                    builder.bind_mesh = true;
                    builder.uv_targets.clone_from(&binding.uv_targets);
                    builder
                        .reserve_triangles(scene.visible_layers().map(|p| p.triangles.len()).sum());
                    scene.draw(
                        ViewportCamera::new([0., 0., 1.], [0.; 2]),
                        size,
                        None,
                        Some(&mut builder),
                    );
                    let weights = builder
                        .corners
                        .iter()
                        .map(|&(layer, index, slot)| Weight {
                            uv_slot: if slot == 0 {
                                0
                            } else {
                                slot + binding.joints.len() as u32
                            },
                            ..binding.layers[layer][index]
                        })
                        .collect();
                    let environment = builder.environment.take();
                    let (mut frame, _) = builder.finish()?;
                    frame.fit_skin_budget(budget, samples, environment)?;
                    Ok((frame, weights))
                })
                .map(|(pixels, name)| (pixels, format!("{name} · GPU skinning")))
            },
        ))
    }
}

#[test]
#[ignore = "Requires a weighted rig and D3D11"]
fn hardware_live_skinning() -> Result<()> {
    let mut scene = Preview::load(Path::new(&std::env::var("VCLOTH_RIG_SAMPLE")?), None)?;
    scene.show_skeleton = true;
    let cache = PlaybackCache::default();
    let size = [512, 640];
    let samples = [(0., 0.), (0.25, 0.2), (0.75, -0.4), (0.25, 0.2)];
    let mut expected = Vec::new();
    for (phase, yaw) in samples {
        scene.pose_phase = Some(phase);
        let camera = ViewportCamera::new([yaw, 0.15, 1.], [0.; 2]);
        expected.push(
            scene
                .accelerated(camera, size, 256, 1, TextureQuality::Stable)?
                .0,
        );
    }
    let mut previous = None;
    for ((phase, yaw), reference) in samples.into_iter().zip(expected) {
        scene.pose_phase = Some(phase);
        let camera = ViewportCamera::new([yaw, 0.15, 1.], [0.; 2]);
        let (actual, adapter) = cache
            .render(
                &scene,
                camera,
                size,
                (256, 1, TextureQuality::Stable),
                GpuOutput::Rgba,
                None,
            )
            .context("Skinning path was skipped")??;
        let (display, _) = cache
            .render(
                &scene,
                camera,
                size,
                (256, 1, TextureQuality::Stable),
                GpuOutput::Bgra,
                None,
            )
            .context("BGRA skinning path was skipped")??;
        let (grid, _) = cache
            .render(
                &scene,
                camera,
                size,
                (256, 1, TextureQuality::Stable),
                GpuOutput::BgraWithFloor(None),
                None,
            )
            .unwrap()?;
        let mut expected_grid = actual.clone();
        scene.draw_floor(camera, size, &mut expected_grid, None);
        assert_eq!(grid.len(), expected_grid.len());
        assert!(
            grid.as_chunks::<4>()
                .0
                .iter()
                .zip(expected_grid.as_chunks::<4>().0.iter())
                .all(|(d, p)| *d == [p[2], p[1], p[0], p[3]])
        );
        assert_eq!(display.len(), actual.len());
        assert!(
            actual
                .as_chunks::<4>()
                .0
                .iter()
                .zip(display.as_chunks::<4>().0.iter())
                .all(|(p, d)| *d == [p[2], p[1], p[0], p[3]])
        );
        let mut changed = 0;
        for (a, b) in reference
            .as_chunks::<4>()
            .0
            .iter()
            .zip(actual.as_chunks::<4>().0.iter())
        {
            if *a == [255, 174, 64, 255] {
                assert_eq!(a, b);
            }
            changed += usize::from(a.iter().zip(b).any(|(x, y)| x.abs_diff(*y) > 8));
        }
        eprintln!("{adapter} phase {phase} changed {changed}");
        assert!(changed < 100);
        if phase == 0.25 {
            if let Some(old) = previous.take() {
                assert!(actual == old);
            }
            previous = Some(actual);
        }
    }
    Ok(())
}

#[test]
fn shared_outfit_rigs_fit_gpu_palette() {
    let mut scene = super::rig::weighted_fixture();
    let rig = scene.rigs[0].edit_fixture();
    rig.bones.resize(129, rig.bones[0].clone());
    rig.inverse_bind.resize(129, glam::Affine3A::IDENTITY);
    rig.order = (0..129).collect();
    scene.vertices.resize(129, scene.vertices[0]);
    scene.skin.resize(129, scene.skin[0]);
    for (i, skin) in scene.skin.iter_mut().enumerate() {
        skin.as_mut().unwrap().bones[0] = i as _;
    }
    scene.parts.push(scene.clone());
    let binding = Binding::new(&scene).unwrap();
    assert_eq!(binding.joints.len(), 129);
    assert_eq!(binding.layers[0], binding.layers[1]);
    scene.parts[0].rigs[0].edit_fixture().bones[0].name.push('x');
    let distinct = Binding::new(&scene).unwrap();
    assert_eq!(distinct.joints.len(), 258);
    assert_eq!(distinct.layers[1][128].indices[0], 257);
    for i in 2..6 {
        let mut part = scene.parts[0].clone();
        part.rigs[0].edit_fixture().bones[0].name = i.to_string();
        scene.parts.push(part);
    }
    assert!(Binding::new(&scene).is_none());
}

#[test]
fn joint_depth_contains_blended_and_unweighted_vertices() {
    use glam::{Affine3A, Quat};
    let mut scene = super::viewport_triangle();
    scene.vertices.push([3., -5., 7., 0., 0.]);
    let weights = vec![
        Weight {
            indices: [0, 1, 0, 0],
            values: [80, 175, 0, 0],
            ..Default::default()
        },
        Weight {
            indices: [1, 0, 0, 0],
            values: [255, 0, 0, 0],
            ..Default::default()
        },
        Weight {
            indices: [0, 0, 0, 0],
            values: [255, 0, 0, 0],
            ..Default::default()
        },
        Weight::default(),
    ];
    let bounds = JointBounds::new(&scene, &[weights], 3);
    for step in 0..32 {
        let angle = step as f32 * 0.3;
        let a = Affine3A::from_scale_rotation_translation(
            Vec3::new(-2., 0.5, 1.5),
            Quat::from_rotation_y(angle),
            Vec3::new(0., -6., 2.),
        );
        let b = Affine3A::from_rotation_translation(
            Quat::from_rotation_x(-angle),
            Vec3::new(4., 5., -8.),
        );
        let (lo, hi) = bounds
            .depth(&[a, b, Affine3A::from_translation(Vec3::splat(1000.))])
            .unwrap();
        assert!(hi.max_element() < 20.);
        let p: Vec<_> = scene.positions().collect();
        let blended = (a.transform_point3(p[0]) * 80. + b.transform_point3(p[0]) * 175.) / 255.;
        for point in [
            blended,
            b.transform_point3(p[1]),
            a.transform_point3(p[2]),
            p[3],
        ] {
            assert!(point.cmpge(lo - 1e-5).all() && point.cmple(hi + 1e-5).all());
        }
    }
}

#[test]
fn playback_only_uses_joint_bounds_for_fixed_framing() {
    let mut scene = super::rig::weighted_fixture();
    assert!(Binding::new(&scene).unwrap().joint_bounds.is_none());
    scene.animation_root_motion = true;
    assert!(Binding::new(&scene).unwrap().joint_bounds.is_some());
    scene.animation_root_motion = false;
    scene.fitting_floor = Some(0.);
    assert!(Binding::new(&scene).unwrap().joint_bounds.is_some());
    scene.fitting_floor = None;
    let (library, index) = super::animation::AnimationLibrary::generic_run(true).unwrap();
    scene.animation = Some(library.clips()[index].clone());
    assert!(Binding::new(&scene).unwrap().joint_bounds.is_some());
}
