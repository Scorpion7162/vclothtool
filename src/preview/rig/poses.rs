//! Fitting cycles in model space. Freemode faces -Y and stands along +Z.
//! Keep each source bone's length, scale and twist, including all finger joints.
use super::{Affine3A, Preview, Quat, Rig, Vec3};
use crate::preview::animation::FittingPose;

impl Preview {
    // Use the same reach envelope throughout playback, including the held
    // frame. Freemode arm lengths are measured from the rest skeleton.
    pub(in crate::preview) fn reach_bounds(&self) -> Option<(Vec3, Vec3)> {
        let pose = self.animation.as_ref()?.fitting_pose()?;
        if !matches!(pose, FittingPose::ReachForward | FittingPose::ReachOverhead) {
            return None;
        }
        self.layers().flat_map(|layer| &layer.rigs).find_map(|rig| {
            let rest = |name: &str| {
                let i = rig.bones.iter().position(|bone| bone.name == name)?;
                Some(Vec3::from(rig.inverse_bind[i].inverse().translation))
            };
            let left = rest("SKEL_L_UpperArm")?;
            let right = rest("SKEL_R_UpperArm")?;
            let elbow = rest("SKEL_L_Forearm")?;
            let wrist = rest("SKEL_L_Hand")?;
            // Allow for fingers, cuffs and clavicle lift beyond the wrist.
            let reach = left.distance(elbow) + elbow.distance(wrist) + 0.23;
            let height = if pose == FittingPose::ReachOverhead { reach } else { 0.12 };
            Some((left.min(right) - Vec3::new(0.12, reach, reach),
                  left.max(right) + Vec3::new(0.12, 0.05, height)))
        })
    }

    pub(crate) fn supports_fitting_pose(&self) -> bool {
        self.layers()
            .flat_map(|layer| &layer.rigs)
            .any(Rig::has_leg_chains)
            && self.rig_stats().posed_vertices > 0
    }
}

impl Rig {
    fn has_leg_chains(&self) -> bool {
        [
            "SKEL_L_Thigh",
            "SKEL_L_Calf",
            "SKEL_L_Foot",
            "SKEL_R_Thigh",
            "SKEL_R_Calf",
            "SKEL_R_Foot",
        ]
        .iter()
        .all(|name| self.bones.iter().any(|bone| bone.name == *name))
    }

    pub(super) fn fitting_pose(&self, pose: FittingPose, phase: f32) -> Vec<Affine3A> {
        if !self.has_leg_chains() {
            return self.inverse_bind.iter().map(|m| m.inverse()).collect();
        }
        // Forward reach at the hip and counter-rotation below the knee. At the
        // ankle remove all inherited pitch so both soles remain flat.
        // Phase zero is the held inspection pose. Ease into and out of each
        // hold with zero velocity and acceleration at both ends of the lift.
        let t = ((phase.clamp(0., 1.) - 0.5).abs() * 2. - 0.12) / 0.8;
        let t = t.clamp(0., 1.);
        // Two breaths per weight shift. Keep the seat at a fixed height.
        let (depth, sway, breath, glance) = if pose.idle() {
            let a = phase.rem_euclid(1.) * std::f32::consts::TAU;
            let depth = if pose.seated() {
                1.
            } else {
                1. - 0.018 * (1. - a.cos())
            };
            (depth, a.sin(), (2. * a).sin(), (a - 0.65).sin())
        } else {
            (t.powi(3) * (10. + t * (6. * t - 15.)), 0., 0., 0.)
        };
        let (hip, shin, lean): (f32, f32, f32) = if pose.seated() {
            (-88., 1., 7.)
        } else {
            (-74., 30., 32.)
        };
        let hip = hip * depth;
        let shin = shin * depth;
        // Lean forward during the transfer of weight, then straighten up.
        let transfer = 4. * depth * (1. - depth);
        let lean = lean * depth + transfer * if pose.seated() { 23. } else { 10. };
        // Rotate the chest above a fixed pelvis. Split the twist across the
        // spine so the waist does not absorb the entire turn at one joint.
        let (hip, shin, lean) = if pose.upper_body() { (0., 0., 0.) } else { (hip, shin, lean) };
        let twist = if pose == FittingPose::TorsoTwist {
            (2. * depth - 1.) * 40f32.to_radians()
        } else { 0. };
        let mut out = vec![Affine3A::IDENTITY; self.bones.len()];
        let mut shift = Vec3::ZERO;
        for &i in &self.order {
            let b = &self.bones[i];
            let local =
                Affine3A::from_scale_rotation_translation(b.scale, b.rotation, b.translation);
            let mut global = b.parent.map_or(local, |parent| out[parent] * local);
            let pitch = |deg: f32| Quat::from_rotation_x(deg.to_radians());
            let turn = match b.name.as_str() {
                "SKEL_L_Thigh" | "SKEL_R_Thigh" => pitch(hip),
                "SKEL_L_Calf" | "SKEL_R_Calf" => pitch(shin - hip),
                "SKEL_L_Foot" | "SKEL_R_Foot" => {
                    shift +=
                        Vec3::from(self.inverse_bind[i].inverse().translation - global.translation)
                            * 0.5;
                    pitch(-shin)
                }
                // The spine root is a sibling of the pelvis on freemode.
                "SKEL_Spine0" if pose.upper_body() => Quat::from_rotation_z(twist * 0.35),
                "SKEL_Spine1" if pose.upper_body() => Quat::from_rotation_z(twist * 0.35),
                "SKEL_Spine2" if pose.upper_body() => Quat::from_rotation_z(twist * 0.30),
                "SKEL_L_Clavicle" | "SKEL_R_Clavicle" if pose.upper_body() => {
                    let side = if b.name.starts_with("SKEL_L_") { 1. } else { -1. };
                    match pose {
                        FittingPose::ReachOverhead => Quat::from_rotation_y(-side * 0.28 * depth),
                        FittingPose::ReachForward => Quat::from_rotation_z(-side * 0.18 * depth),
                        _ => Quat::IDENTITY,
                    }
                }
                "SKEL_Spine0" => Quat::from_rotation_y(0.048 * sway) * pitch(lean * 0.6),
                "SKEL_Spine1" => Quat::from_rotation_z(0.065 * sway) * pitch(lean * 0.4 - breath),
                "SKEL_Neck_1" => {
                    Quat::from_rotation_z(0.16 * glance)
                        * Quat::from_rotation_y(-0.036 * sway)
                        * pitch(-lean * 0.8 + 0.65 * breath)
                }
                "SKEL_Head" => pitch(-lean * 0.2),
                "SKEL_L_UpperArm" | "SKEL_R_UpperArm" | "SKEL_L_Forearm" | "SKEL_R_Forearm" => {
                    let side = if b.name.starts_with("SKEL_L_") {
                        1.
                    } else {
                        -1.
                    };
                    let upper = b.name.ends_with("UpperArm");
                    let (child, target) = if upper {
                        ("_Forearm", Vec3::new(0.17 * side, 0.08, -1.))
                    } else {
                        (
                            "_Hand",
                            Vec3::new(-0.25 * side, -1., if pose.seated() { -0.52 } else { -0.75 }),
                        )
                    };
                    let relaxed = if upper {
                        Vec3::new(0.20 * side, 0.04, -1.)
                    } else {
                        Vec3::new(0.06 * side, -0.18, -1.)
                    };
                    // Swing along an arc. Interpolating opposite directions
                    // would snap the elbow as the hand passes shoulder height.
                    let target = match pose {
                        FittingPose::ReachForward | FittingPose::ReachOverhead => {
                            let lift = match (pose, upper) {
                                (FittingPose::ReachForward, true) => 82.,
                                (FittingPose::ReachForward, false) => 96.,
                                (_, true) => 154.,
                                (_, false) => 166.,
                            };
                            let bend = if upper { 0. } else { 16. * transfer };
                            pitch(-lift * depth - bend) * relaxed
                        }
                        FittingPose::TorsoTwist => Quat::from_rotation_z(twist) * relaxed,
                        _ => relaxed.lerp(target.normalize(), depth)
                            - Vec3::Y * (0.24 * transfer + 0.035 * side * sway),
                    };
                    self.bones
                        .iter()
                        .find(|bone| bone.parent == Some(i) && bone.name.ends_with(child))
                        .and_then(|bone| global.transform_vector3(bone.translation).try_normalize())
                        .map_or(Quat::IDENTITY, |axis| {
                            Quat::from_rotation_arc(axis, target.normalize())
                        })
                }
                _ => Quat::IDENTITY,
            };
            global.matrix3 = glam::Mat3A::from_quat(turn) * global.matrix3;
            out[i] = global;
        }
        // Anchor to the midpoint of the original ankles, not a guessed character height.
        for bone in &mut out {
            bone.translation += glam::Vec3A::from(shift);
        }
        out
    }
}

#[test]
fn fitting_poses_preserve_ankles_hand_joints_and_lengths_on_both_rigs() -> anyhow::Result<()> {
    use crate::preview::animation::AnimationLibrary;
    let tmp = tempfile::tempdir()?;
    let mut assets = zip::ZipArchive::new(std::io::Cursor::new(crate::FREEMODE_ZIP))?;
    for gender in ["f", "m"] {
        let filename = format!("mp_{gender}_freemode_01/head_000_r.ydd");
        let path = tmp.path().join(format!("head_{gender}.ydd"));
        std::io::copy(
            &mut assets.by_name(&filename)?,
            &mut std::fs::File::create(&path)?,
        )?;
        let mut scene = Preview::load(&path, None)?;
        let camera = |view: &Preview| {
            view.camera_fit(
                glam::Mat3::from_rotation_z(0.47),
                glam::Vec2::new(1280., 720.),
                1.2,
            )
        };
        let rig = scene
            .rigs
            .iter()
            .find(|rig| rig.has_leg_chains())
            .expect("freemode skeleton");
        let id = |name: &str| rig.bones.iter().position(|b| b.name == name).unwrap();
        let rest = rig
            .inverse_bind
            .iter()
            .map(|m| m.inverse())
            .collect::<Vec<_>>();
        for pose in [
            FittingPose::Crouch,
            FittingPose::Sit,
            FittingPose::CrouchedIdle,
            FittingPose::SeatedIdle,
            FittingPose::ReachForward,
            FittingPose::ReachOverhead,
            FittingPose::TorsoTwist,
        ] {
            let library = AnimationLibrary::pose(pose);
            let clip = &library.clips()[0];
            scene.animation = Some(clip.clone());
            scene.pose_phase = Some(0.);
            let bind_camera = camera(&scene);
            for phase in [0., 0.25, 0.5, 0.75, 1.] {
                scene.pose_phase = Some(phase);
                assert!(scene.fixed_pose_camera());
                assert_eq!(camera(&scene), bind_camera, "{gender} {pose:?} {phase}");
            }
            let bones = rig.globals_with_clip(0., Some(clip), 0., false);
            assert_eq!(bones, rig.globals_with_clip(1., Some(clip), 1., true));
            if pose.idle() {
                let hip = id("SKEL_L_Thigh");
                let head = id("SKEL_Head");
                let mut previous = bones.clone();
                let mut travel = 0f32;
                for sample in 1..=240 {
                    let frame = rig.globals_with_clip(0., Some(clip), sample as f32 / 240., true);
                    assert!(frame[hip].translation.z < rest[hip].translation.z - 0.25);
                    if pose.seated() {
                        assert!(
                            frame[hip]
                                .translation
                                .abs_diff_eq(bones[hip].translation, 0.001)
                        );
                    }
                    for foot in [id("SKEL_L_Foot"), id("SKEL_R_Foot")] {
                        assert!(frame[foot].abs_diff_eq(rest[foot], 0.005));
                    }
                    for (i, bone) in rig.bones.iter().enumerate() {
                        assert!(frame[i].is_finite());
                        if bone.name.contains("Finger") {
                            let parent = bone.parent.unwrap();
                            assert!(
                                (frame[parent].inverse() * frame[i])
                                    .abs_diff_eq(rest[parent].inverse() * rest[i], 0.001)
                            );
                        }
                    }
                    assert!((frame[head].translation - previous[head].translation).length() < 0.01);
                    travel =
                        travel.max((frame[head].translation - bones[head].translation).length());
                    previous = frame;
                }
                assert!(travel > 0.015);
                continue;
            }
            // Both holds span several frames, including across the loop seam.
            for phase in [0.03, 0.97] {
                assert_eq!(bones, rig.globals_with_clip(0., Some(clip), phase, false));
            }
            let standing = rig.globals_with_clip(0., Some(clip), 0.5, false);
            for phase in [0.45, 0.55] {
                assert_eq!(
                    standing,
                    rig.globals_with_clip(0., Some(clip), phase, false)
                );
            }
            assert!(bones.iter().all(|b| b.is_finite()));
            let hip = id("SKEL_L_Thigh");
            let knee = id("SKEL_L_Calf");
            let ankle = id("SKEL_L_Foot");
            if pose.upper_body() {
                assert!(bones[hip].abs_diff_eq(rest[hip], 0.001));
                for side in ["L", "R"] {
                    let wrist = id(&format!("SKEL_{side}_Hand"));
                    let shoulder = id(&format!("SKEL_{side}_UpperArm"));
                    let delta = bones[wrist].translation - bones[shoulder].translation;
                    match pose {
                        FittingPose::ReachForward => assert!(delta.y < -0.42),
                        FittingPose::ReachOverhead => assert!(delta.z > 0.42),
                        _ => assert!((bones[shoulder].translation.y - standing[shoulder].translation.y).abs() > 0.15),
                    }
                }
            } else {
                assert!(bones[hip].translation.z < rest[hip].translation.z - 0.25);
                assert!(bones[knee].translation.y < bones[hip].translation.y - 0.30);
            }
            if pose == FittingPose::Crouch {
                assert!(bones[knee].translation.y < bones[ankle].translation.y - 0.15);
            } else if pose.seated() {
                assert!((bones[knee].translation.z - bones[hip].translation.z).abs() < 0.08);
            }
            for foot in [ankle, id("SKEL_R_Foot")] {
                assert!(
                    bones[foot].abs_diff_eq(rest[foot], 0.005),
                    "{gender} {pose:?} ankle"
                );
            }
            let mut fingers = 0;
            for (i, bone) in rig.bones.iter().enumerate() {
                let Some(parent) = bone.parent else { continue };
                let local = bones[parent].inverse() * bones[i];
                let original = rest[parent].inverse() * rest[i];
                assert!(
                    local.translation.abs_diff_eq(original.translation, 0.001),
                    "{}",
                    bone.name
                );
                if bone.name.contains("Finger") {
                    assert!(local.abs_diff_eq(original, 0.001));
                    fingers += 1;
                }
            }
            assert!(fingers >= 10);
            let mut last_z = bones[hip].translation.z;
            for step in 1..=60 {
                let phase = step as f32 / 120.;
                let rising = rig.globals_with_clip(0., Some(clip), phase, false);
                if matches!(pose, FittingPose::ReachForward | FittingPose::ReachOverhead) {
                    let (lo, hi) = scene.reach_bounds().expect("reach guard");
                    for wrist in [id("SKEL_L_Hand"), id("SKEL_R_Hand")] {
                        let point = Vec3::from(rising[wrist].translation);
                        assert!(point.cmpge(lo).all() && point.cmple(hi).all(),
                            "{pose:?} {phase} {point:?} outside {lo:?}..{hi:?}");
                    }
                }
                let returning = rig.globals_with_clip(0., Some(clip), 1. - phase, true);
                let z = rising[hip].translation.z;
                assert!(z >= last_z - 0.0001 && z - last_z < 0.04);
                last_z = z;
                for foot in [ankle, id("SKEL_R_Foot")] {
                    assert!(rising[foot].abs_diff_eq(rest[foot], 0.005));
                }
                for (i, bone) in rig.bones.iter().enumerate() {
                    assert!(rising[i].abs_diff_eq(returning[i], 0.0001));
                    if let Some(parent) = bone.parent {
                        let local = rising[parent].inverse() * rising[i];
                        let bind = rest[parent].inverse() * rest[i];
                        assert!(local.translation.abs_diff_eq(bind.translation, 0.001));
                        if bone.name.contains("Finger") {
                            assert!(local.abs_diff_eq(bind, 0.001));
                        }
                    }
                }
            }
            assert!((last_z - rest[hip].translation.z).abs() < 0.005);
        }
    }
    Ok(())
}
