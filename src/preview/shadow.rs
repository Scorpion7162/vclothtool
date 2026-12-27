use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GroundShadow {
    // Normalised centre, radii and opacity. Draw behind the transparent viewport.
    pub patches: [Option<[f32; 5]>; 3],
}

pub(super) type Feet = [(Vec3, f32); 2];

pub(super) fn feet(rig: &Rig, globals: Option<&[glam::Affine3A]>) -> Option<Feet> {
    let ankle = |name: &str| {
        let i = rig.bones.iter().position(|b| b.name == name)?;
        let rest = Vec3::from(rig.inverse_bind.get(i)?.inverse().translation);
        let position = globals.map_or(rest, |pose| pose[i].translation.into());
        (position.is_finite() && rest.is_finite())
            .then_some((position, (position.z - rest.z).max(0.)))
    };
    Some([ankle("SKEL_L_Foot")?, ankle("SKEL_R_Foot")?])
}

impl Preview {
    pub(crate) fn ground_shadow(
        &self,
        camera: ViewportCamera,
        size: [usize; 2],
    ) -> Option<GroundShadow> {
        if !self.has_geometry()
            || !valid_viewport(size)
            || !camera.valid()
            || self.mode != RenderMode::Lit
        {
            return None;
        }
        let camera = self.crossing_camera(camera);
        let [yaw, pitch, zoom] = camera.view;
        let screen = Vec2::new(size[0] as f32, size[1] as f32);
        let rotation = Mat3::from_rotation_x(pitch) * Mat3::from_rotation_z(yaw);
        let fit = self.camera_fit(rotation, screen, zoom);
        self.project_shadow(camera, screen, rotation, fit, self.shadow_feet())
    }

    pub(super) fn shadow_feet(&self) -> Option<Feet> {
        self.visible_layers().flat_map(|p| &p.rigs).find_map(|rig| {
            let rest = feet(rig, None)?;
            let Some(phase) = self.pose_phase.filter(|p| p.is_finite()) else {
                return Some(rest);
            };
            let globals = rig.globals_with_clip(
                (phase * std::f32::consts::TAU).sin(),
                self.animation.as_ref(),
                phase,
                self.animation_root_motion,
            );
            feet(rig, Some(&globals))
        })
    }

    pub(super) fn project_shadow(
        &self,
        camera: ViewportCamera,
        screen: Vec2,
        rotation: Mat3,
        (pivot, scale, lo, hi): (Vec3, f32, Vec3, Vec3),
        contacts: Option<Feet>,
    ) -> Option<GroundShadow> {
        if self.mode != RenderMode::Lit {
            return None;
        }
        let floor = self.fitting_floor.unwrap_or(lo.z);
        let span = hi - lo;
        let patch = |position: Vec3, radius: f32, opacity: f32| {
            let p = (rotation * Vec3::new(position.x, position.y, floor) - pivot) * scale;
            let c = (camera.center(screen) + Vec2::new(p.x, -p.z)) / screen;
            let r =
                Vec2::new(1., 0.12 + 0.88 * camera.view[1].sin().abs()) * radius * scale / screen;
            (c.is_finite()
                && r.is_finite()
                && opacity > 0.01
                && r.min_element() > 0.
                && (c + r).min_element() > 0.
                && (c - r).max_element() < 1.)
                .then_some([c.x, c.y, r.x, r.y, opacity])
        };
        let radius = (span.z * 0.24).max(span.x.min(span.y) * 0.65);
        let mut patches = [None; 3];
        // Head-only and waist-only previews can also carry a full skeleton.
        let grounded = contacts.filter(|feet| {
            feet.iter()
                .any(|(p, lift)| (p.z - lift - floor).abs() < 0.25)
        });
        if let Some([left, right]) = grounded {
            let centre = (left.0 + right.0) * 0.5;
            let lift = left.1.min(right.1);
            patches[0] = patch(centre, radius.max(0.32), 0.52 / (1. + lift * 5.));
            for (i, (position, height)) in [left, right].into_iter().enumerate() {
                patches[i + 1] = patch(
                    position,
                    0.165 + height.min(0.35) * 0.45,
                    0.82 / (1. + height * 12.).powi(2),
                );
            }
        } else if !self.animation_root_motion {
            patches[0] = patch((lo + hi) * 0.5, radius, 1.);
        }
        patches
            .iter()
            .any(Option::is_some)
            .then_some(GroundShadow { patches })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifted_foot_fades_and_separates_without_moving_the_floor() {
        let scene = Preview::default();
        let contacts = [
            (Vec3::new(-0.12, 0., 0.1), 0.),
            (Vec3::new(0.21, 0., 0.24), 0.14),
        ];
        let projection = scene
            .project_shadow(
                ViewportCamera::new([0., 0., 1.], [0.; 2]),
                Vec2::splat(800.),
                Mat3::IDENTITY,
                (Vec3::Z * 0.9, 360., Vec3::ZERO, Vec3::Z * 1.8),
                Some(contacts),
            )
            .unwrap();
        let [_, Some(left), Some(right)] = projection.patches else {
            panic!("missing foot")
        };
        assert!(left[0] < 0.5 && right[0] > 0.5);
        assert_eq!(left[1], right[1]);
        assert!(left[4] > 4. * right[4] && left[2] < right[2]);
    }

    #[test]
    #[ignore = "Set VCLOTH_PED_ROOT to the freemode components directory"]
    fn running_contacts_follow_both_supplied_skeletons() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var("VCLOTH_PED_ROOT")?);
        for gender in ["f", "m"] {
            let dir = root.join(format!("mp_{gender}_freemode_01"));
            let mut scene = Preview::load(&dir.join("head_000_r.ydd"), None)?;
            scene.append(Preview::load(&dir.join("lowr_000_r.ydd"), None)?)?;
            scene.append(Preview::load(&dir.join("feet_005_r.ydd"), None)?)?;
            scene.bind_character_layers();
            let (library, index) = animation::AnimationLibrary::generic_run(gender == "f")?;
            scene.animation = Some(library.clips()[index].clone());
            let camera = ViewportCamera::new([1.57, 0., 1.], [0.; 2]);
            let mut xs = Vec::new();
            let mut floor = None;
            for step in 0..12 {
                scene.pose_phase = Some(step as f32 / 12.);
                let patches = scene.ground_shadow(camera, [640, 640]).unwrap().patches;
                for foot in patches[1..].iter().flatten() {
                    assert_eq!(*floor.get_or_insert(foot[1]), foot[1]);
                    xs.push(foot[0]);
                }
            }
            assert!(xs.len() >= 12, "{gender} {xs:?}");
            assert!(
                xs.iter().copied().reduce(f32::max).unwrap()
                    - xs.iter().copied().reduce(f32::min).unwrap()
                    > 0.05
            );
        }
        Ok(())
    }
}
