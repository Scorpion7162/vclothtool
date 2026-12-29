use super::{
    animation::{AnimationClip, FacialRetarget},
    *,
};
use glam::{Affine3A, Quat};
use std::sync::Arc;

mod intersections;
mod poses;
#[cfg(test)]
mod watch_test;

impl animation::AnimationLibrary {
    pub(crate) fn bundled_motion(female: bool, name: &str) -> Result<(Self, usize)> {
        // generic_run caches the entire parsed dictionary for each skeleton.
        let (library, _) = Self::generic_run(female)?;
        let index = library
            .clips()
            .iter()
            .position(|clip| clip.name() == name)
            .with_context(|| format!("No bundled motion named {name} for this character"))?;
        Ok((library, index))
    }
}

#[test]
fn bundled_motion_shortcuts_match_both_dictionaries() -> Result<()> {
    for female in [false, true] {
        let mut seen = BTreeSet::new();
        for &(label, name) in crate::outfit::BUNDLED_MOTIONS
            .iter()
            .chain(crate::outfit::MOTION_TRANSITIONS)
        {
            let (library, index) = animation::AnimationLibrary::bundled_motion(female, name)?;
            let clip = &library.clips()[index];
            assert!(seen.insert(index), "duplicate shortcut {label}");
            assert_eq!(clip.name(), name);
            assert!(clip.duration() > 0., "{label} needs a playable clip");
        }
        assert!(animation::AnimationLibrary::bundled_motion(female, "unknown").is_err());
    }
    Ok(())
}

#[derive(Debug, Default, Clone, Copy)]
pub struct RigStats {
    pub bones: usize,
    pub weighted_vertices: usize,
    pub posed_vertices: usize,
}

#[derive(Clone, PartialEq)]
pub(super) struct Bone {
    pub(super) name: String,
    pub(super) parent: Option<usize>,
    pub(super) tag: u16,
    pub(super) rotation: Quat,
    pub(super) translation: Vec3,
    pub(super) scale: Vec3,
}

// Bind data is immutable after decode. The cache and every attached garment
// can share it, while pose matrices are still computed per scene.
#[derive(Clone)]
pub(super) struct Rig(Arc<BindData>);

#[derive(Clone, PartialEq)]
pub(super) struct BindData {
    pub(super) bones: Vec<Bone>,
    pub(super) order: Vec<usize>,
    pub(super) inverse_bind: Vec<Affine3A>,
}

impl std::ops::Deref for Rig {
    type Target = BindData;

    fn deref(&self) -> &BindData {
        &self.0
    }
}

impl PartialEq for Rig {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

impl Rig {
    #[cfg(test)]
    pub(super) fn edit_fixture(&mut self) -> &mut BindData {
        Arc::make_mut(&mut self.0)
    }

    pub(super) fn into_bones(self) -> Vec<Bone> {
        Arc::unwrap_or_clone(self.0).bones
    }

    pub(super) fn read(b: &Buffers<'_>, drawable: usize) -> Result<Option<Self>> {
        if b.read::<8>(drawable + 0x18)? == [0; 8] {
            return Ok(None);
        }
        let skeleton = b.ptr(drawable + 0x18)?;
        let count = b.short(skeleton + 0x5e)?;
        if count == 0 {
            return Ok(None);
        }
        ensure!(count <= 4096, "Skeleton has too many bones");
        let start = b.ptr(skeleton + 0x20)?;
        let mut bones = Vec::with_capacity(count);
        let vec3 = |at| -> Result<Vec3> {
            Ok(Vec3::new(b.float(at)?, b.float(at + 4)?, b.float(at + 8)?))
        };
        for i in 0..count {
            let at = start + 80 * i;
            let xyz = vec3(at)?;
            let rotation = Quat::from_xyzw(xyz.x, xyz.y, xyz.z, b.float(at + 12)?);
            let scale = vec3(at + 0x20)?;
            ensure!(
                rotation.length_squared() > 1e-8 && scale.abs().min_element() > 1e-8,
                "Invalid bone transform"
            );
            let parent = b.short(at + 0x32)?;
            ensure!(
                parent == 0xffff || (parent < count && parent != i),
                "Invalid bone parent"
            );
            let name = if b.read::<8>(at + 0x38)? == [0; 8] {
                String::new()
            } else {
                let start = b.ptr(at + 0x38)?;
                let bytes = &b.0[start..(start + 256).min(b.0.len())];
                let end = bytes
                    .iter()
                    .position(|&x| x == 0)
                    .context("Invalid bone name")?;
                String::from_utf8_lossy(&bytes[..end]).into_owned()
            };
            bones.push(Bone {
                name,
                parent: (parent != 0xffff).then_some(parent),
                tag: b.short(at + 0x44)? as u16,
                rotation: rotation.normalize(),
                translation: vec3(at + 0x10)?,
                scale,
            });
        }
        let mut children = vec![Vec::new(); count];
        let mut order = Vec::with_capacity(count);
        for (i, bone) in bones.iter().enumerate() {
            if let Some(parent) = bone.parent {
                children[parent].push(i);
            } else {
                order.push(i);
            }
        }
        let mut i = 0;
        while i < order.len() {
            order.extend(&children[order[i]]);
            i += 1;
        }
        ensure!(order.len() == count, "Skeleton has a parent cycle");
        let mut rig = Self(Arc::new(BindData {
            bones,
            order,
            inverse_bind: Vec::new(),
        }));
        let inverse_bind = rig.globals(0.).iter().map(|m| m.inverse()).collect();
        Arc::get_mut(&mut rig.0).expect("new skeleton is unique").inverse_bind = inverse_bind;
        ensure!(
            rig.inverse_bind.iter().all(|m| m.is_finite()),
            "Invalid skeleton bind pose"
        );
        Ok(Some(rig))
    }

    pub(super) fn globals(&self, swing: f32) -> Vec<Affine3A> {
        self.globals_with_clip(swing, None, 0., false)
    }

    pub(super) fn globals_with_clip(
        &self,
        swing: f32,
        clip: Option<&AnimationClip>,
        phase: f32,
        root_motion: bool,
    ) -> Vec<Affine3A> {
        if let Some(pose) = clip.and_then(AnimationClip::fitting_pose) {
            return self.fitting_pose(pose, phase);
        }
        let mut transforms = vec![Affine3A::IDENTITY; self.bones.len()];
        for &i in &self.order {
            let bone = &self.bones[i];
            let sampled = clip.map(|clip| clip.sample(bone.tag, phase));
            let local = if let Some(sampled) = sampled {
                let mut rotation = sampled.rotation.unwrap_or(bone.rotation);
                let mut translation = sampled.translation.unwrap_or(bone.translation);
                if let Some(displacement) = sampled.face_displacement {
                    translation = bone.translation + rotation * (Vec3::Y * displacement);
                }
                if let Some(face) = sampled.face_rotation {
                    rotation = bone.rotation * face;
                }
                if root_motion && bone.tag == 0 && bone.parent.is_none() {
                    let root_rotation = sampled.root_rotation.unwrap_or(Quat::IDENTITY);
                    translation = sampled.root_translation.unwrap_or(Vec3::ZERO)
                        + root_rotation * translation;
                    rotation = root_rotation * rotation;
                }
                Affine3A::from_scale_rotation_translation(
                    sampled.scale.unwrap_or(bone.scale),
                    rotation.normalize(),
                    translation,
                )
            } else {
                Affine3A::from_scale_rotation_translation(
                    bone.scale,
                    bone.rotation,
                    bone.translation,
                )
            };
            let mut global = bone
                .parent
                .map_or(local, |parent| transforms[parent] * local);
            // An empty inverse bind means we are constructing the rest pose.
            if clip.is_none() && !self.inverse_bind.is_empty() {
                let cycle = phase * std::f32::consts::TAU;
                let swing = if phase == 0. {
                    swing
                } else {
                    (cycle * 3.).sin()
                };
                let side = if bone.name.starts_with("SKEL_L_") {
                    1.
                } else {
                    -1.
                };
                let stride = swing * side;
                let lift = (0.5 - 0.5 * (cycle).cos()).powi(3);
                let turn = match bone.name.as_str() {
                    "SKEL_Pelvis" => {
                        global.translation.z += 0.045 * swing.abs();
                        Quat::from_rotation_z(0.09 * swing)
                    }
                    "SKEL_Spine2" => {
                        Quat::from_rotation_z(-0.24 * swing) * Quat::from_rotation_x(0.12)
                    }
                    "SKEL_Head" => Quat::from_rotation_z(0.12 * swing),
                    "SKEL_L_Thigh" | "SKEL_R_Thigh" => Quat::from_rotation_x(0.68 * stride - 0.15),
                    "SKEL_L_Calf" | "SKEL_R_Calf" => {
                        Quat::from_rotation_x(0.23 + 0.92 * (-side * (cycle * 3.).cos()).max(0.))
                    }
                    "SKEL_L_UpperArm" | "SKEL_R_UpperArm" | "SKEL_L_Forearm" | "SKEL_R_Forearm" => {
                        let upper = bone.name.ends_with("UpperArm");
                        let child = match (upper, side > 0.) {
                            (true, true) => "SKEL_L_Forearm",
                            (true, false) => "SKEL_R_Forearm",
                            (false, true) => "SKEL_L_Hand",
                            _ => "SKEL_R_Hand",
                        };
                        let angle = if upper {
                            0.58 * stride - 0.18
                        } else {
                            0.48 * stride - 1.35
                        };
                        let run = Vec3::new(side * 0.18, angle.sin(), -angle.cos());
                        let raised = Vec3::new(side * if upper { 0.56 } else { 0.1 }, -0.22, 0.88);
                        let target = run.lerp(raised, lift).normalize_or_zero();
                        self.bones
                            .iter()
                            .find(|b| b.name == child && b.parent == Some(i))
                            .and_then(|b| global.transform_vector3(b.translation).try_normalize())
                            .map_or(Quat::IDENTITY, |axis| Quat::from_rotation_arc(axis, target))
                    }
                    _ => Quat::IDENTITY,
                };
                global.matrix3 = glam::Mat3A::from_quat(turn) * global.matrix3;
            }
            transforms[i] = global;
        }
        transforms
    }

    pub(super) fn skin_matrices(&self, globals: &[Affine3A]) -> Vec<(Affine3A, Mat3)> {
        globals
            .iter()
            .zip(&self.inverse_bind)
            .map(|(&global, &inverse)| {
                let skin = global * inverse;
                (skin, Mat3::from(skin.matrix3).inverse().transpose())
            })
            .collect()
    }
}

#[derive(Clone, Copy)]
pub(super) struct Skin {
    pub(super) rig: Option<usize>,
    pub(super) bones: [u16; 4],
    pub(super) weights: [u8; 4],
}

impl Skin {
    pub(super) fn mapped(self, rigs: &[Rig]) -> bool {
        self.rig.is_some_and(|i| {
            self.bones
                .iter()
                .zip(self.weights)
                .all(|(&bone, weight)| weight == 0 || (bone as usize) < rigs[i].bones.len())
        })
    }

    pub(super) fn transform(
        self,
        matrices: &[(Affine3A, Mat3)],
        point: Vec3,
        normal: Vec3,
    ) -> (Vec3, Vec3) {
        self.blend(point, normal, |bone| {
            let (matrix, normal_matrix) = matrices[bone];
            (matrix.transform_point3(point), normal_matrix * normal)
        })
    }

    // A clipping scan only needs positions. Specialise the same blend so it
    // uses identical weights and rounding without building normal matrices.
    fn transform_point(self, matrices: &[Affine3A], point: Vec3) -> Vec3 {
        self.blend(point, Vec3::ZERO, |bone| {
            (matrices[bone].transform_point3(point), Vec3::ZERO)
        }).0
    }

    #[inline]
    fn blend(
        self,
        point: Vec3,
        normal: Vec3,
        transform: impl Fn(usize) -> (Vec3, Vec3),
    ) -> (Vec3, Vec3) {
        let mut total = 0.;
        let mut position = Vec3::ZERO;
        let mut direction = Vec3::ZERO;
        for (bone, weight) in self.bones.into_iter().zip(self.weights) {
            if weight == 0 {
                continue;
            }
            let (p, n) = transform(bone as usize);
            let weight = f32::from(weight);
            total += weight;
            position += p * weight;
            direction += n * weight;
        }
        if total == 0. {
            (point, normal)
        } else {
            (position / total, direction.normalize_or_zero())
        }
    }
}

impl Preview {
    // Freemode component dictionaries often contain joint indices but no
    // skeleton. Resolve those indices against the character in this scene.
    pub fn bind_character_layers(&mut self) {
        let Some(rig) = self
            .layers()
            .flat_map(|p| &p.rigs)
            .filter(|r| r.bones.iter().any(|b| b.name == "SKEL_Head"))
            .max_by_key(|r| r.bones.len())
            .cloned()
        else {
            return;
        };
        let head = rig
            .bones
            .iter()
            .position(|b| b.name == "SKEL_Head")
            .unwrap() as u16;
        self.bind_component(&rig, head);
        for layer in &mut self.parts {
            layer.bind_component(&rig, head);
        }
    }
    fn bind_component(&mut self, rig: &Rig, head: u16) {
        // Props without authored skin stay in their anchored rest position
        // until a character is present. Reuse the normal CPU/GPU skin path so
        // playback, posing, picking and framing follow the same rigid bone.
        if let Some(name) = self.prop_bone
            && !self.skin.iter().flatten().any(|skin| {
                skin.weights != [0; 4] && (skin.rig.is_some() || skin.bones != [0; 4])
            })
        {
            let Some(index) = rig.bones.iter().position(|bone| bone.name == name) else {
                return;
            };
            let anchor = Skin {
                rig: Some(self.rigs.len()),
                bones: [index as u16, 0, 0, 0],
                weights: [255, 0, 0, 0],
            };
            self.rigs.push(rig.clone());
            self.skin.clear();
            self.skin.resize(self.vertices.len(), Some(anchor));
            return;
        }
        if !self.rigs.is_empty() {
            return;
        }
        if !self.hair_layer && !self.skin.iter().flatten().any(|s| s.weights != [0; 4]) {
            return;
        }
        self.rigs.push(rig.clone());
        if self.hair_layer {
            self.skin.resize(self.vertices.len(), None);
        }
        for slot in &mut self.skin {
            if let Some(skin) = slot
                && skin.weights != [0; 4]
            {
                skin.rig = Some(0);
                if skin.mapped(&self.rigs) && (!self.hair_layer || skin.bones != [0; 4]) {
                    continue;
                }
                skin.rig = None;
            }
            if self.hair_layer {
                *slot = Some(Skin {
                    rig: Some(0),
                    bones: [head, 0, 0, 0],
                    weights: [255, 0, 0, 0],
                });
            }
        }
    }

    pub fn rig_stats(&self) -> RigStats {
        let mut stats = RigStats::default();
        for layer in self.layers() {
            stats.bones += layer.rigs.iter().map(|rig| rig.bones.len()).sum::<usize>();
            for skin in layer
                .skin
                .iter()
                .flatten()
                .filter(|skin| skin.weights != [0; 4])
            {
                stats.weighted_vertices += 1;
                stats.posed_vertices += usize::from(skin.mapped(&layer.rigs));
            }
        }
        stats
    }

    // Compute once when opening a library. A complete freemode skeleton can
    // contain hundreds of tags that have no influence on the selected mesh.
    pub(super) fn influencing_tags(&self) -> Vec<u16> {
        let mut tags = BTreeMap::<u16, u64>::new();
        for layer in self.visible_layers() {
            let mut totals: Vec<_> = layer
                .rigs
                .iter()
                .map(|rig| vec![0u64; rig.bones.len()])
                .collect();
            for skin in layer.framing_points(layer.skin.iter()).flatten() {
                let Some(rig) = skin.rig.and_then(|id| totals.get_mut(id)) else {
                    continue;
                };
                if !skin.mapped(&layer.rigs) {
                    continue;
                }
                for (index, weight) in skin.bones.into_iter().zip(skin.weights) {
                    if weight != 0 {
                        rig[index as usize] += u64::from(weight);
                    }
                }
            }
            for (rig, mut weights) in layer.rigs.iter().zip(totals) {
                for &i in rig.order.iter().rev() {
                    let weight = weights[i];
                    if weight == 0 {
                        continue;
                    }
                    let bone = &rig.bones[i];
                    *tags.entry(bone.tag).or_default() += weight;
                    if let Some(parent) = bone.parent {
                        weights[parent] += weight;
                    }
                }
            }
        }
        let mut tags: Vec<_> = tags.into_iter().collect();
        tags.sort_unstable_by_key(|&(tag, weight)| (std::cmp::Reverse(weight), tag));
        tags.into_iter().map(|(tag, _)| tag).collect()
    }

    pub fn preferred_clip(&self, clips: &[AnimationClip]) -> Option<usize> {
        let tags = self.influencing_tags();
        clips
            .iter()
            .position(|clip| {
                tags.iter().any(|&tag| clip.contains(tag)) || self.animation_uv_compatible(clip)
            })
            .or_else(|| {
                clips
                    .iter()
                    .position(|clip| self.bone_tags().any(|(tag, _)| clip.contains(tag)))
            })
    }

    pub fn animation_matches(&self, clip: &AnimationClip) -> usize {
        self.layers()
            .flat_map(|layer| &layer.rigs)
            .flat_map(|rig| &rig.bones)
            .filter(|bone| clip.contains(bone.tag))
            .count()
    }

    pub fn retarget_facial_clip(
        &self,
        clip: &AnimationClip,
        mapping: &FacialRetarget,
    ) -> Result<AnimationClip> {
        Ok(clip.with_facial_retarget(mapping.for_clip(clip, self)?))
    }

    pub fn bone_tags(&self) -> impl Iterator<Item = (u16, &str)> {
        self.layers()
            .flat_map(|layer| &layer.rigs)
            .flat_map(|rig| &rig.bones)
            .map(|bone| (bone.tag, bone.name.as_str()))
    }

    pub fn bone_names(&self) -> impl Iterator<Item = &str> {
        self.layers()
            .flat_map(|layer| &layer.rigs)
            .flat_map(|rig| &rig.bones)
            .map(|bone| bone.name.as_str())
    }
}

#[test]
#[ignore = "Set VCLOTH_RIG_SAMPLE to an owned Legacy YDD with an embedded freemode rig"]
fn legacy_rig_sample() -> Result<()> {
    let path = std::path::PathBuf::from(std::env::var("VCLOTH_RIG_SAMPLE")?);
    let mut preview = Preview::load(&path, None)?;
    let stats = preview.rig_stats();
    println!("{}: {stats:?}", path.display());
    assert!(stats.bones > 1 && stats.posed_vertices > 0);
    assert!(preview.bone_names().any(|name| name == "SKEL_Head"));
    let rest = preview.render(0., 0., 1., 192, 192);
    preview.pose_phase = Some(0.25);
    let pose = preview.render(0., 0., 1., 192, 192);
    assert_ne!(rest, pose);
    preview.show_skeleton = true;
    let overlay = preview.render(0., 0., 1., 192, 192);
    assert!(overlay.as_chunks::<4>().0.contains(&[255, 174, 64, 255]));
    Ok(())
}

#[test]
fn clip_weights_include_parents_and_exclude_hidden_sections() {
    let mut scene = weighted_fixture();
    let rig = scene.rigs[0].edit_fixture();
    let mut head = rig.bones[0].clone();
    head.tag = 31086;
    head.parent = Some(0);
    rig.bones.push(head);
    rig.order.push(1);
    scene.skin[0].as_mut().unwrap().bones[0] = 1;
    assert_eq!(scene.influencing_tags(), [0, 31086]);
    scene.framing_mask = vec![false, true, true];
    assert_eq!(scene.influencing_tags(), [0]);
    scene.framing_mask = vec![true, false, false];
    assert_eq!(scene.influencing_tags(), [0, 31086]);
}

#[test]
fn posed_camera_tracks_weighted_vertices_except_for_anchored_views() {
    let mut mesh = weighted_fixture();
    let camera = ViewportCamera::new([0., 0., 1.], [0.; 2]);
    for size in [[160, 320], [320, 160]] {
        let pixels = mesh.render_viewport(camera, size);
        assert!(mesh.pick_viewport_mesh(camera, size, [0.5, 0.5]).is_some());
        let mut bounds = [size[0], size[1], 0, 0];
        for (n, _) in pixels
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(_, p)| p[3] > 0)
        {
            let (x, y) = (n % size[0], n / size[0]);
            bounds = [
                bounds[0].min(x),
                bounds[1].min(y),
                bounds[2].max(x),
                bounds[3].max(y),
            ];
        }
        for axis in 0..2 {
            assert!(bounds[axis] > 0 && bounds[axis + 2] < size[axis] - 1);
            assert!((bounds[axis] + bounds[axis + 2] + 1).abs_diff(size[axis]) <= 2);
        }
    }
    mesh.animation_root_motion = true;
    assert!(
        mesh.pick_viewport_mesh(camera, [160, 320], [0.5, 0.5])
            .is_none()
    );
    mesh.animation_root_motion = false;
    mesh.fitting_floor = Some(-1.);
    assert!(
        mesh.pick_viewport_mesh(camera, [160, 320], [0.5, 0.5])
            .is_none()
    );
}

#[cfg(test)]
pub(super) fn weighted_fixture() -> Preview {
    Preview {
        vertices: vec![
            [-1., 12., -1., 0., 0.],
            [1., 12., -1., 1., 0.],
            [0., 12., 1., 0.5, 1.],
        ],
        normals: vec![[0., -1., 0.]; 3],
        has_uv: vec![true; 3],
        triangles: vec![[0, 1, 2]],
        rigs: vec![Rig(Arc::new(BindData {
            bones: vec![Bone {
                name: "SKEL_Head".into(),
                parent: None,
                tag: 0,
                rotation: Quat::IDENTITY,
                translation: Vec3::ZERO,
                scale: Vec3::ONE,
            }],
            order: vec![0],
            inverse_bind: vec![Affine3A::IDENTITY],
        }))],
        skin: vec![
            Some(Skin {
                rig: Some(0),
                bones: [0; 4],
                weights: [255, 0, 0, 0]
            });
            3
        ],
        pose_phase: Some(0.25),
        ..Default::default()
    }
}

#[test]
fn attached_layers_share_bind_data_and_preserve_rig_equality() {
    let mut body = weighted_fixture();
    let mut layer = body.clone();
    layer.rigs.clear();
    body.append(layer).unwrap();
    body.bind_character_layers();
    let rig = &body.rigs[0];
    assert!(Arc::ptr_eq(&rig.0, &body.parts[0].rigs[0].0));
    let independent = weighted_fixture();
    assert!(!Arc::ptr_eq(&rig.0, &independent.rigs[0].0));
    assert!(rig == &independent.rigs[0]);
    let mut edited = body.clone();
    assert!(Arc::ptr_eq(&rig.0, &edited.rigs[0].0));
    edited.rigs[0].edit_fixture().bones[0].tag = 42;
    assert!(rig != &edited.rigs[0]);
    assert_eq!(rig.bones[0].tag, 0);
}

#[test]
fn rigid_props_follow_their_bone_and_preserve_authored_weights() {
    let mut body = weighted_fixture();
    let rig = body.rigs[0].edit_fixture();
    for name in ["SKEL_L_Hand", "SKEL_R_Hand"] {
        let mut bone = rig.bones[0].clone();
        bone.name = name.into();
        bone.parent = Some(0);
        rig.order.push(rig.bones.len());
        rig.bones.push(bone);
        rig.inverse_bind.push(Affine3A::IDENTITY);
    }
    for (slot, expected) in [("p_lwrist", 1), ("p_rwrist", 2), ("p_eyes", 0)] {
        let mut prop = Preview {
            vertices: vec![[0.; 5]; 3],
            normals: vec![[0., 0., 1.]; 3],
            tangents: vec![[1., 0., 0., -1.]; 3],
            skin: vec![Some(Skin { rig: None, bones: [0; 4], weights: [255, 0, 0, 0] }); 3],
            ..Default::default()
        };
        if expected == 2 {
            prop.skin.clear();
        }
        prop.apply_prop_anchor(slot);
        prop.bind_character_layers();
        assert!(prop.rigs.is_empty());
        let rest = prop.positions().next().unwrap();
        let [x, y, z, w] = prop.tangents[0];
        let t = Vec3::new(x, y, z);
        assert_eq!(w, -1.);
        assert!(t.dot(Vec3::from(prop.normals[0])).abs() < 1e-5);
        assert!(t.distance(Vec3::X) > 0.01);
        prop.append(body.clone()).unwrap();
        prop.bind_character_layers();
        prop.bind_character_layers();
        assert_eq!(prop.rigs.len(), 1);
        assert_eq!(prop.skin.len(), 3);
        assert!(prop.skin.iter().all(|skin| skin.is_some_and(|s|
            s.bones[0] == expected && s.weights == [255, 0, 0, 0])));
        let (globals, posed, _, _) = prop.posed_geometry(&prop, Some(0.25));
        let position = globals[0][expected as usize].transform_point3(rest);
        assert!(posed[0].distance(position) < 1e-5);
        assert!(posed[0].distance(rest) > 0.0001);
    }
    let mut weighted = weighted_fixture();
    weighted.apply_prop_anchor("p_lwrist");
    weighted.append(body).unwrap();
    weighted.bind_character_layers();
    assert_eq!(weighted.rigs.len(), 1);
    assert_eq!(weighted.skin[0].unwrap().bones, [0; 4]);
}

#[test]
#[ignore = "Set VCLOTH_PED_DIR to a female freemode component folder"]
fn freemode_motion() -> Result<()> {
    let dir = std::path::PathBuf::from(std::env::var("VCLOTH_PED_DIR")?);
    let mut scene = Preview::load(&dir.join("head_000_r.ydd"), None)?;
    for file in ["hair_004_u.ydd", "lowr_000_r.ydd", "uppr_000_r.ydd"] {
        let mut part = Preview::load(&dir.join(file), None)?;
        part.hair_layer = file.starts_with("hair");
        scene.append(part)?;
    }
    scene.bind_character_layers();
    for part in &scene.parts {
        assert!(part.rig_stats().posed_vertices > 0);
        let rig = &part.rigs[0];
        let pose = rig.globals_with_clip(0., None, 0.5, false);
        for name in ["SKEL_L_Hand", "SKEL_R_Hand"] {
            let index = rig.bones.iter().position(|b| b.name == name).unwrap();
            let head = rig
                .bones
                .iter()
                .position(|b| b.name == "SKEL_Head")
                .unwrap();
            assert!(
                pose[index].translation.z > pose[head].translation.z,
                "{name}"
            );
        }
        let matrices = rig.skin_matrices(&rig.globals_with_clip(1., None, 0.25, false));
        let moved = part
            .vertices
            .iter()
            .zip(&part.skin)
            .filter(|(v, skin)| {
                let p = Vec3::new(v[0], v[1], v[2]);
                skin.is_some_and(|s| {
                    s.mapped(&part.rigs) && s.transform(&matrices, p, Vec3::Z).0.distance(p) > 0.001
                })
            })
            .count();
        assert!(
            moved > part.vertices.len() / 2,
            "{moved} of {}",
            part.vertices.len()
        );
    }
    Ok(())
}

#[test]
#[ignore = "Set VCLOTH_PED_ROOT to the freemode components directory"]
fn bundled_runs_drive_freemode_legs_and_fingers() -> Result<()> {
    let root = std::path::PathBuf::from(std::env::var("VCLOTH_PED_ROOT")?);
    for gender in ["f", "m"] {
        let dir = root.join(format!("mp_{gender}_freemode_01"));
        let mut scene = Preview::load(&dir.join("head_000_r.ydd"), None)?;
        scene.append(Preview::load(&dir.join("lowr_000_r.ydd"), None)?)?;
        scene.bind_character_layers();
        let (library, index) = super::animation::AnimationLibrary::generic_run(gender == "f")?;
        let clip = &library.clips()[index];
        let rig = &scene.parts[0].rigs[0];
        let mut finger_samples = 0;
        for bone in rig
            .bones
            .iter()
            .filter(|bone| bone.name.contains("_Finger"))
        {
            for step in 0..=32 {
                if let Some(rotation) = clip.sample(bone.tag, step as f32 / 32.).rotation {
                    finger_samples += 1;
                    let angle = rotation.angle_between(bone.rotation);
                    assert!(
                        angle < 1.6,
                        "{gender} {} twisted {angle} rad at step {step}",
                        bone.name
                    );
                }
            }
        }
        assert!(finger_samples > 0, "{gender} run has no finger rotations");
        let first = rig.globals_with_clip(0., Some(clip), 0., false);
        let next = rig.globals_with_clip(0., Some(clip), 0.25, false);
        for name in ["SKEL_L_Foot", "SKEL_R_Foot"] {
            let i = rig.bones.iter().position(|bone| bone.name == name).unwrap();
            assert!(
                first[i].translation.distance(next[i].translation) > 0.01,
                "{gender} {name}"
            );
        }
    }
    Ok(())
}
