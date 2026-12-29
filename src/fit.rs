#![allow(dead_code)]

pub(crate) mod batch;
pub(crate) mod binding;
pub(crate) mod bvh;
pub(crate) mod export;
pub(crate) mod pipeline;
pub(crate) mod quality;
pub(crate) mod session;
pub(crate) mod solve;

#[cfg(test)]
mod tests {
    use super::{
        binding::{Bindings, bind_garment},
        bvh::{NUM_REGIONS, RegionId, RegionWeights, Surface, TriBvh, closest_point_on_triangle},
        quality::{Verdict, evaluate_quality},
        solve::{
            BodyPair, CorrespondenceMode, Settings, eps_for_height, prepare_indexed,
            register_automatic, solve_garment,
        },
    };
    use glam::DVec3;
    use std::sync::atomic::AtomicBool;

    type RawSurface = (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<[u32; 3]>);

    fn surf_to_raw(s: &Surface) -> RawSurface {
        (
            s.positions.iter().map(|p| p.as_vec3().to_array()).collect(),
            s.vertex_normals
                .iter()
                .map(|n| n.as_vec3().to_array())
                .collect(),
            s.triangles.clone(),
        )
    }

    fn region_one(r: RegionId) -> RegionWeights {
        let mut w = [0.0; NUM_REGIONS];
        w[r as usize] = 1.0;
        RegionWeights(w)
    }

    fn patch(positions: Vec<DVec3>, triangles: Vec<[u32; 3]>) -> Surface {
        let regions = vec![region_one(RegionId::Pelvis); positions.len()];
        Surface::new(positions, triangles, regions, 1e-9)
    }

    fn bind_pair(garment: &Surface, pair: &BodyPair, eps: f64) -> Bindings {
        bind_garment(
            garment,
            &pair.source,
            &pair.source_bvh,
            &pair.proxy,
            1.9,
            eps,
        )
    }

    fn plane(z: f64) -> Surface {
        patch(
            vec![
                DVec3::new(-0.1, -0.1, z),
                DVec3::new(0.4, -0.1, z),
                DVec3::new(-0.1, 0.4, z),
            ],
            vec![[0, 1, 2]],
        )
    }

    fn probe_mesh() -> crate::preview::legacy_mesh::LegacyMesh {
        use crate::preview::legacy_mesh::{
            inspect_bytes,
            synth::{SynthOptions, build_synthetic_ydd},
        };
        let positions = vec![
            [0., 0., 0.01],
            [0.1, 0., 0.01],
            [0., 0.1, 0.01],
            [0.03, 0.03, 0.01],
        ];
        let raw = build_synthetic_ydd(
            &[(0, positions, vec![[0., 0., 1.]; 4], vec![[0, 1, 2]], 1)],
            SynthOptions::default(),
        );
        inspect_bytes(&raw).unwrap()
    }

    #[test]
    fn unknown_bone_weights_cannot_be_dropped_or_replaced_with_pelvis() {
        use super::pipeline::resolve_part_regions;
        let mut mesh = probe_mesh();
        mesh.parts[0].skin_bones[0] = [1, 250, 0, 0];
        assert!(resolve_part_regions(&mesh, &mesh.parts[0]).is_ok());
        mesh.parts[0].skin_weights[0] = [254, 1, 0, 0];
        assert!(resolve_part_regions(&mesh, &mesh.parts[0]).is_err());
        mesh.parts[0].skin_weights[0] = [0, 255, 0, 0];
        assert!(resolve_part_regions(&mesh, &mesh.parts[0]).is_err());
        mesh.parts[0].skin_bones[0][1] = 0;
        assert!(resolve_part_regions(&mesh, &mesh.parts[0]).is_err());
    }

    #[test]
    fn weighted_rig_checks_follow_tags_and_parents_across_reordered_bones() {
        use super::pipeline::{fit_legacy_mesh, prepare_body_pair};
        use crate::preview::legacy_mesh::BoneMeta;
        let joint = |index, tag, parent| BoneMeta {
            index,
            tag,
            parent,
            name: String::new(),
            rest_translation: [0.; 3],
            rest_rotation: [0., 0., 0., 1.],
            rest_scale: [1.; 3],
        };
        let mut source = probe_mesh();
        source.skeletons[0] = Some(vec![
            joint(0, 0, None),
            joint(1, 11816, Some(0)),
            joint(2, 31086, Some(0)),
        ]);
        let mut target = probe_mesh();
        target.skeletons[0] = Some(vec![joint(0, 11816, Some(1)), joint(1, 0, None)]);
        target.parts[0].skin_bones.fill([0; 4]);
        let pair = prepare_body_pair(
            std::slice::from_ref(&source),
            std::slice::from_ref(&target),
            None,
            1.9,
        )
        .unwrap();
        let bones = target.skeletons[0].as_mut().unwrap();
        bones[1].rest_translation[0] = 0.001; // Only the unweighted parent changed.
        let err = prepare_body_pair(
            std::slice::from_ref(&source),
            std::slice::from_ref(&target),
            None,
            1.9,
        )
        .unwrap_err();
        assert!(err.to_string().contains("rest rig"), "{err}");
        let err = fit_legacy_mesh(
            &target,
            &pair,
            &Settings::default(),
            100,
            &AtomicBool::new(false),
        )
        .err()
        .expect("garment accepted with an altered parent transform");
        assert!(err.to_string().contains("rest rig"), "{err}");
        target.skeletons[0].as_mut().unwrap()[1].rest_translation = [0.; 3];
        target.skeletons[0].as_mut().unwrap()[0].rest_scale[1] = -1.;
        assert!(prepare_body_pair(&[source], &[target], None, 1.9).is_err());
    }

    #[test]
    fn reopened_quality_controls_publication_and_shading_requires_review() {
        use super::{export::export_checked_ydd, pipeline::fit_legacy_mesh};
        let mesh = probe_mesh();
        let pair = prepare_indexed(plane(0.), plane(0.), 1e-9).unwrap();
        let settings = Settings::default();
        let mut cand =
            fit_legacy_mesh(&mesh, &pair, &settings, 250, &AtomicBool::new(false)).unwrap();
        assert_eq!(cand.report.verdict, Verdict::Ready);
        let dir = tempfile::tempdir().unwrap();
        let original = cand.part_positions[0].clone();

        // The unreferenced vertex has valid authored shading but no geometric frame.
        cand.part_positions[0][3].z += 0.001;
        let report = export_checked_ydd(
            &mesh,
            &cand,
            &settings,
            None,
            &dir.path().join("shading.ydd"),
        )
        .unwrap();
        assert_eq!(report.verdict, Verdict::Review);
        assert!(
            report
                .warnings
                .iter()
                .any(|s| s.contains("Singular shading"))
        );
        assert_eq!(report.parts[0].quality.verdict, Verdict::Review);

        cand.part_positions[0] = original.clone();
        for p in &mut cand.part_positions[0][..3] {
            p.z = -0.003;
        }
        let report = export_checked_ydd(
            &mesh,
            &cand,
            &settings,
            None,
            &dir.path().join("clipping.ydd"),
        )
        .unwrap();
        assert_eq!(report.verdict, Verdict::Review);
        assert_eq!(report.parts[0].quality.penetrated_area_fraction, 1.);
        assert!((report.parts[0].quality.max_penetration_mm - 3.).abs() < 1e-5);

        // A finite, nonzero width in f64 vanishes when encoded as f32.
        cand.part_positions[0] = original;
        let points = &mut cand.part_positions[0];
        points[0].x = 16.;
        points[1].x = 16. + 5e-7;
        points[2].x = 16.;
        assert!(points[0].distance(points[1]) > eps_for_height(settings.ref_height));
        assert_eq!(points[0].as_vec3(), points[1].as_vec3());
        let path = dir.path().join("collapsed.ydd");
        let err = export_checked_ydd(&mesh, &cand, &settings, None, &path).unwrap_err();
        assert!(err.to_string().contains("newly degenerate"), "{err}");
        assert!(!path.exists());
    }

    #[test]
    fn boundary_projection_checks_the_whole_vertex_fan() {
        use super::bvh::TriFeature;
        let a = DVec3::ZERO;
        let b = DVec3::X;
        let c = DVec3::Y;
        for (point, expected) in [
            (a, TriFeature::Vertex(0)),
            (b, TriFeature::Vertex(1)),
            (c, TriFeature::Vertex(2)),
            ((a + b) / 2., TriFeature::Edge(0)),
            ((b + c) / 2., TriFeature::Edge(1)),
            ((c + a) / 2., TriFeature::Edge(2)),
        ] {
            assert_eq!(
                closest_point_on_triangle(point + DVec3::Z, a, b, c).feature,
                expected
            );
        }
        let fan = patch(
            vec![a, DVec3::new(0.5, 1., 0.), DVec3::new(-0.5, 1., 0.), b, -b],
            vec![[0, 1, 2], [0, 3, 1], [0, 2, 4]],
        );
        let hit = TriBvh::build(&fan)
            .nearest(&fan, DVec3::Z, |_| true)
            .unwrap();
        assert_eq!(hit.face, 0);
        assert!(fan.is_boundary_hit(&hit));
    }

    #[test]
    fn binding_scores_matching_region_beyond_ambiguity_band() {
        let mut points = plane(0.001).positions;
        points.extend(plane(0.004).positions);
        let mut source = patch(points, vec![[0, 1, 2], [3, 4, 5]]);
        source.regions[..3].fill(region_one(RegionId::Torso));
        let garment = patch(vec![DVec3::ZERO], vec![]);
        let b = bind_garment(
            &garment,
            &source,
            &TriBvh::build(&source),
            &source,
            1.9,
            1e-9,
        );
        assert_eq!(b.groups[0].face, 1);
        assert_eq!(b.direct_coverage, 1.0);
    }

    #[test]
    fn final_step_cannot_stop_short_on_collapse_or_inversion() {
        let eps = eps_for_height(1.9);
        let garment = patch(
            vec![
                DVec3::Z * 0.01,
                DVec3::new(0.025, 0., 0.01),
                DVec3::new(0., 0.1, 0.01),
            ],
            vec![[0, 1, 2]],
        );
        let settings = Settings {
            pinned_vertices: vec![0, 2],
            ..Default::default()
        };
        // Only vertex 1 can move. With both neighbors pinned its regularized
        // displacement is the body's translation divided by 1.35.
        for distance in [0.025 * 1.35, 0.049] {
            let source = plane(0.);
            let mut target = source.clone();
            for p in &mut target.positions {
                p.x -= distance;
            }
            let pair = prepare_indexed(source, target, eps).unwrap();
            let b = bind_pair(&garment, &pair, eps);
            assert_eq!(b.direct_coverage, 1.0);
            let err =
                solve_garment(&garment, &pair, &b, &settings, &AtomicBool::new(false)).unwrap_err();
            assert!(err.to_string().contains("full fit target"), "{err}");
        }
    }

    #[test]
    fn continuation_rejects_a_collapsed_intermediate_body() {
        let source = patch(
            vec![DVec3::ZERO, DVec3::X * 0.015, DVec3::Y * 0.015],
            vec![[0, 1, 2]],
        );
        let target = patch(
            source.positions.iter().map(|p| -*p).collect(),
            vec![[0, 1, 2]],
        );
        let pair = prepare_indexed(source, target, 1e-9).unwrap();
        let garment = patch(vec![DVec3::new(0.005, 0.005, 0.005)], vec![]);
        let b = bind_pair(&garment, &pair, 1e-9);
        let err = solve_garment(
            &garment,
            &pair,
            &b,
            &Settings::default(),
            &AtomicBool::new(false),
        )
        .unwrap_err();
        assert!(err.to_string().contains("Intermediate body"), "{err}");
    }

    #[test]
    fn unavailable_contact_measurements_cannot_pass_as_zero_penetration() {
        let pair = prepare_indexed(plane(0.), plane(0.), 1e-9).unwrap();
        for (offset, samples) in [(0., 0), (1., 100)] {
            let mut garment = plane(0.01);
            for p in &mut garment.positions {
                p.x += offset;
            }
            let b = bind_pair(&garment, &pair, 1e-9);
            let report = evaluate_quality(
                &garment,
                &garment.positions,
                &pair,
                &b,
                &Settings::default(),
                samples,
            );
            assert_eq!(report.verdict, Verdict::Blocked);
            assert_eq!(report.valid_sample_coverage, 0.);
            assert!(report.penetrated_area_fraction.is_nan());
            assert!(report.missed_clearance_fraction.is_nan());
            assert!(serde_json::to_value(&report).unwrap()["max_penetration_mm"].is_null());
        }
    }

    #[test]
    fn partial_contact_coverage_requires_review_without_discarding_valid_samples() {
        let pair = prepare_indexed(plane(0.), plane(0.), 1e-9).unwrap();
        let garment = patch(
            vec![
                DVec3::new(0., 0., 0.01),
                DVec3::new(0.1, 0., 0.01),
                DVec3::new(0., 0.1, 0.01),
            ],
            vec![[0, 1, 2]],
        );
        let bindings = bind_pair(&garment, &pair, 1e-9);
        assert_eq!(bindings.direct_coverage, 1.);
        let shifted: Vec<_> = garment
            .positions
            .iter()
            .map(|p| *p + 0.25 * DVec3::X)
            .collect();
        let report = evaluate_quality(
            &garment,
            &shifted,
            &pair,
            &bindings,
            &Settings::default(),
            500,
        );
        assert!(report.valid_sample_coverage > 0. && report.valid_sample_coverage < 1.);
        assert_eq!(report.penetrated_area_fraction, 0.);
        assert_eq!(report.missed_clearance_fraction, 0.);
        assert_eq!(report.verdict, Verdict::Review);
    }

    /// Build a closed-ring open-ended cylinder (with optional UV seam split at angle=0)
    /// centered on the Z axis, z in [z0, z1], with radial profile `radius(theta, z)`.
    fn make_cylinder(
        n_theta: usize,
        n_z: usize,
        z0: f64,
        z1: f64,
        split_seam: bool,
        radius_fn: impl Fn(f64, f64) -> f64,
        region_fn: impl Fn(f64, f64) -> RegionWeights,
    ) -> Surface {
        let cols = if split_seam { n_theta + 1 } else { n_theta };
        let mut positions = Vec::with_capacity(cols * (n_z + 1));
        let mut regions = Vec::with_capacity(cols * (n_z + 1));
        for iz in 0..=n_z {
            let tz = iz as f64 / n_z as f64;
            let z = z0 + (z1 - z0) * tz;
            for it in 0..cols {
                let theta = 2.0 * std::f64::consts::PI * ((it % n_theta) as f64 / n_theta as f64);
                let r = radius_fn(theta, z);
                positions.push(DVec3::new(r * theta.cos(), r * theta.sin(), z));
                regions.push(region_fn(theta, z));
            }
        }
        let mut triangles = Vec::with_capacity(n_theta * n_z * 2);
        for iz in 0..n_z {
            for it in 0..n_theta {
                let it_next = if split_seam {
                    it + 1
                } else {
                    (it + 1) % n_theta
                };
                let a = (iz * cols + it) as u32;
                let b = (iz * cols + it_next) as u32;
                let c = ((iz + 1) * cols + it_next) as u32;
                let d = ((iz + 1) * cols + it) as u32;
                // Outward CCW winding on cylinder: (b-a) x (c-a) points radially outward.
                triangles.push([a, b, c]);
                triangles.push([a, c, d]);
            }
        }
        Surface::new(positions, triangles, regions, 1e-9)
    }

    #[test]
    fn in_place_percentiles_match_sorted_samples_across_repeated_queries() {
        let mut samples: Vec<f64> = (0..257).map(|i| ((i * 43) % 101) as f64).collect();
        let mut ordered = samples.clone();
        ordered.sort_by(f64::total_cmp);
        for q in [0.95_f64, 0.05, 0.99, 0.01, 0.5, 1.0, 0.0] {
            let index = ((samples.len() - 1) as f64 * q).round() as usize;
            assert_eq!(super::solve::quantile(&mut samples, q), ordered[index]);
        }
        assert_eq!(super::solve::quantile(&mut [], 0.95), 0.0);
    }

    #[test]
    fn bvh_matches_brute_force_and_barycentrics_sum_to_one() {
        // Randomized small mesh including skinny triangles (§10).
        let mut positions = Vec::new();
        let mut triangles = Vec::new();
        let mut seed = 0x1234_5678_9abc_def0_u64;
        let mut next = || -> f64 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / ((1u64 << 53) as f64)
        };
        for _ in 0..40 {
            let base = positions.len() as u32;
            let p0 = DVec3::new(next() - 0.5, next() - 0.5, next() - 0.5);
            let p1 = p0 + DVec3::new(0.2 * next() + 0.01, 0.02 * next(), 0.01 * next());
            let p2 = p0 + DVec3::new(0.05 * next(), 0.2 * next() + 0.01, 0.05 * next());
            positions.push(p0);
            positions.push(p1);
            positions.push(p2);
            triangles.push([base, base + 1, base + 2]);
        }
        let base = positions.len() as u32;
        positions.push(DVec3::new(0.0, 0.0, 0.0));
        positions.push(DVec3::new(1.0, 0.0, 0.0));
        positions.push(DVec3::new(0.5, 1e-4, 0.0));
        triangles.push([base, base + 1, base + 2]);

        let surf = Surface::new(positions, triangles, Vec::new(), 1e-9);
        let bvh = TriBvh::build(&surf);

        for _ in 0..200 {
            let q = DVec3::new(
                next() * 1.5 - 0.75,
                next() * 1.5 - 0.75,
                next() * 1.5 - 0.75,
            );
            let hit = bvh.nearest(&surf, q, |_| true).unwrap();
            let bary_sum: f64 = hit.bary.iter().sum();
            assert!((bary_sum - 1.0).abs() <= 1e-9);
            assert!(
                hit.bary
                    .iter()
                    .all(|&b| (-1e-12..=1.0 + 1e-12).contains(&b))
            );

            let mut brute_sq = f64::INFINITY;
            for (fi, &tri) in surf.triangles.iter().enumerate() {
                if !surf.valid_face[fi] {
                    continue;
                }
                let res = closest_point_on_triangle(
                    q,
                    surf.positions[tri[0] as usize],
                    surf.positions[tri[1] as usize],
                    surf.positions[tri[2] as usize],
                );
                brute_sq = brute_sq.min(res.dist_sq);
            }
            assert!(
                (hit.dist_sq.sqrt() - brute_sq.sqrt()).abs() <= 1e-6,
                "BVH dist {} != brute {}",
                hit.dist_sq.sqrt(),
                brute_sq.sqrt()
            );
        }
    }

    #[test]
    fn zero_strength_and_identity_preserve_garment_exactly() {
        let body = make_cylinder(
            24,
            10,
            -0.5,
            0.5,
            false,
            |_, _| 0.12,
            |_, _| region_one(RegionId::Pelvis),
        );
        let garment = make_cylinder(
            24,
            8,
            -0.3,
            0.3,
            true,
            |_, _| 0.125,
            |_, _| region_one(RegionId::Pelvis),
        );
        let eps = eps_for_height(1.9);
        let pair = prepare_indexed(body.clone(), body, eps).unwrap();
        let bindings = bind_pair(&garment, &pair, eps);
        let cancel = AtomicBool::new(false);

        let s0 = Settings {
            strength: 0.0,
            ..Default::default()
        };
        let out0 = solve_garment(&garment, &pair, &bindings, &s0, &cancel).unwrap();
        assert_eq!(out0, garment.positions);

        // Identity body with adequate 5 mm gap (> 2 mm clearance) preserves positions within 1e-9.
        let s1 = Settings::default();
        let out1 = solve_garment(&garment, &pair, &bindings, &s1, &cancel).unwrap();
        assert_eq!(out1.len(), garment.positions.len());
        let max_diff = out1
            .iter()
            .zip(&garment.positions)
            .map(|(a, b)| a.distance(*b))
            .fold(0.0_f64, f64::max);
        assert!(max_diff <= 1e-9, "Identity drift {max_diff}");
    }

    #[test]
    fn constant_translation_within_0_01_mm_and_seam_stays_welded() {
        let shift = DVec3::new(0.025, -0.015, 0.010);
        let src = make_cylinder(
            28,
            12,
            -0.5,
            0.5,
            false,
            |_, _| 0.14,
            |_, _| region_one(RegionId::Pelvis),
        );
        let mut dst_pos = src.positions.clone();
        for p in &mut dst_pos {
            *p += shift;
        }
        let dst = Surface::new(dst_pos, src.triangles.clone(), src.regions.clone(), 1e-9);
        let garment = make_cylinder(
            28,
            8,
            -0.3,
            0.3,
            true,
            |_, _| 0.146,
            |_, _| region_one(RegionId::Pelvis),
        );
        let eps = eps_for_height(1.9);
        let pair = prepare_indexed(src, dst, eps).unwrap();
        let bindings = bind_pair(&garment, &pair, eps);
        let settings = Settings::default();
        let out = solve_garment(
            &garment,
            &pair,
            &bindings,
            &settings,
            &AtomicBool::new(false),
        )
        .unwrap();

        assert_eq!(out.len(), garment.positions.len());
        let max_err_mm = out
            .iter()
            .zip(&garment.positions)
            .map(|(new, old)| new.distance(*old + shift) * 1000.0)
            .fold(0.0_f64, f64::max);
        assert!(
            max_err_mm <= 0.01,
            "Translation error {max_err_mm:.5} mm > 0.01 mm"
        );
        let report = evaluate_quality(&garment, &out, &pair, &bindings, &settings, 4000);
        assert!(report.seam_drift_max_mm <= 0.05);
        assert_eq!(report.verdict, Verdict::Ready);
    }

    #[test]
    fn cylinder_bbl_expansion_preserves_standoff_and_clears_target() {
        // Simulate a BBL-style asymmetric posterior/hip bulge (+35 mm on rear/sides)
        // on an indexed body pair with a split-seam garment starting 4 mm off source.
        let src = make_cylinder(
            36,
            16,
            -0.5,
            0.5,
            false,
            |_, _| 0.15,
            |_, _| region_one(RegionId::Pelvis),
        );
        let dst = make_cylinder(
            36,
            16,
            -0.5,
            0.5,
            false,
            |theta, z| {
                let z_bell = (-(z / 0.22).powi(2)).exp();
                let rear_bulge = 0.035 * (0.5 - 0.5 * theta.sin()).powi(2) * z_bell;
                0.15 + rear_bulge
            },
            |_, _| region_one(RegionId::Pelvis),
        );
        let garment = make_cylinder(
            36,
            10,
            -0.3,
            0.3,
            true,
            |_, _| 0.154,
            |_, _| region_one(RegionId::Pelvis),
        );
        let eps = eps_for_height(1.9);
        let pair = prepare_indexed(src, dst, eps).unwrap();
        let bindings = bind_pair(&garment, &pair, eps);
        assert!(bindings.direct_coverage >= 0.98);

        let settings = Settings::default();
        let out = solve_garment(
            &garment,
            &pair,
            &bindings,
            &settings,
            &AtomicBool::new(false),
        )
        .unwrap();
        let report = evaluate_quality(&garment, &out, &pair, &bindings, &settings, 5000);
        assert_eq!(report.new_degenerate_faces, 0);
        assert!(report.seam_drift_max_mm <= 0.05);
        assert!(
            report.penetrated_area_fraction <= 0.01,
            "Penetrated area {:.2}%",
            report.penetrated_area_fraction * 100.0
        );
        assert!(
            report.p95_abs_gap_error_mm <= 1.0,
            "p95 gap error {:.3} mm > 1.0 mm",
            report.p95_abs_gap_error_mm
        );
    }

    #[test]
    fn contact_solver_pushes_penetrating_garment_to_clearance() {
        // Garment starts 1 mm INSIDE the target body (penetrating); solver must push it
        // out to >= 2 mm clearance with <= 0.1 mm penetration (§10).
        let body = make_cylinder(
            32,
            12,
            -0.4,
            0.4,
            false,
            |_, _| 0.15,
            |_, _| region_one(RegionId::Pelvis),
        );
        let garment = make_cylinder(
            32,
            8,
            -0.25,
            0.25,
            true,
            |_, _| 0.149,
            |_, _| region_one(RegionId::Pelvis),
        );
        let eps = eps_for_height(1.9);
        let pair = prepare_indexed(body.clone(), body, eps).unwrap();
        let bindings = bind_pair(&garment, &pair, eps);
        let settings = Settings {
            clearance_mm: 2.0,
            ..Default::default()
        };
        let out = solve_garment(
            &garment,
            &pair,
            &bindings,
            &settings,
            &AtomicBool::new(false),
        )
        .unwrap();
        let report = evaluate_quality(&garment, &out, &pair, &bindings, &settings, 4000);
        assert!(
            report.max_penetration_mm <= 0.1,
            "Residual penetration {:.3} mm",
            report.max_penetration_mm
        );
        assert!(
            report.missed_clearance_fraction <= 0.02,
            "Missed clearance {:.2}%",
            report.missed_clearance_fraction * 100.0
        );
    }

    #[test]
    fn outside_region_mask_remains_bitwise_unchanged() {
        // Lower half = LeftThigh (active), upper half = Torso (inactive).
        let reg_fn = |_: f64, z: f64| {
            if z < 0.0 {
                region_one(RegionId::LeftThigh)
            } else {
                region_one(RegionId::Torso)
            }
        };
        let src = make_cylinder(24, 16, -0.4, 0.4, false, |_, _| 0.14, reg_fn);
        let dst = make_cylinder(24, 16, -0.4, 0.4, false, |_, _| 0.16, reg_fn);
        let garment = make_cylinder(24, 14, -0.3, 0.3, false, |_, _| 0.145, reg_fn);
        let eps = eps_for_height(1.9);
        let pair = prepare_indexed(src, dst, eps).unwrap();
        let bindings = bind_pair(&garment, &pair, eps);
        let mut active = [false; NUM_REGIONS];
        active[RegionId::LeftThigh as usize] = true;
        let settings = Settings {
            active_regions: active,
            ..Default::default()
        };
        let out = solve_garment(
            &garment,
            &pair,
            &bindings,
            &settings,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(out.len(), garment.positions.len());
        for (i, (&orig, &new)) in garment.positions.iter().zip(&out).enumerate() {
            if orig.z > 0.05 {
                assert_eq!(orig, new, "Outside-mask vertex {i} moved!");
            }
        }
    }

    #[test]
    fn indexed_pairing_rejects_shuffled_indices_and_opposite_limbs() {
        let src = make_cylinder(
            16,
            6,
            -0.3,
            0.3,
            false,
            |_, _| 0.10,
            |_, _| region_one(RegionId::LeftThigh),
        );
        let mut shuffled_tris = src.triangles.clone();
        shuffled_tris.swap(0, 1);
        let dst_shuffled = Surface::new(
            src.positions.clone(),
            shuffled_tris,
            src.regions.clone(),
            1e-9,
        );
        assert!(prepare_indexed(src.clone(), dst_shuffled, 1e-9).is_err());

        let dst_opposite = make_cylinder(
            16,
            6,
            -0.3,
            0.3,
            false,
            |_, _| 0.10,
            |_, _| region_one(RegionId::RightThigh),
        );
        assert!(prepare_indexed(src.clone(), dst_opposite, 1e-9).is_err());

        let mut same_side = src.clone();
        same_side.regions[0] = region_one(RegionId::LeftArm);
        assert!(prepare_indexed(src, same_side, 1e-9).is_err());
    }

    #[test]
    fn automatic_registration_handles_remeshed_expanded_body() {
        // Source: 36x14 cylinder (r=0.14). Target: remeshed 48x18 cylinder (r=0.165).
        let src = make_cylinder(
            36,
            14,
            -0.4,
            0.4,
            false,
            |_, _| 0.14,
            |_, _| region_one(RegionId::Pelvis),
        );
        let dst = make_cylinder(
            48,
            18,
            -0.4,
            0.4,
            false,
            |_, _| 0.165,
            |_, _| region_one(RegionId::Pelvis),
        );
        let eps = eps_for_height(1.9);
        let pair = register_automatic(src, dst, eps).unwrap();
        assert_eq!(pair.diagnostics.mode, CorrespondenceMode::AutoRegistered);
        assert!(pair.diagnostics.forward_p95_mm <= 2.0);
        assert!(pair.diagnostics.roundtrip_p95_mm.unwrap() <= 5.0);

        let garment = make_cylinder(
            24,
            8,
            -0.25,
            0.25,
            true,
            |_, _| 0.145,
            |_, _| region_one(RegionId::Pelvis),
        );
        let bindings = bind_pair(&garment, &pair, eps);
        let settings = Settings::default();
        let out = solve_garment(
            &garment,
            &pair,
            &bindings,
            &settings,
            &AtomicBool::new(false),
        )
        .unwrap();
        let report = evaluate_quality(&garment, &out, &pair, &bindings, &settings, 4000);
        assert_eq!(report.new_degenerate_faces, 0);
        assert!(report.penetrated_area_fraction <= 0.01);
        assert!(report.seam_drift_max_mm <= 0.05);
    }

    #[test]
    fn phase2_ydd_writeback_roundtrip_preserves_protected_bytes_and_updates_bounds() {
        use super::{
            export::{export_checked_ydd, plan_patched_bytes},
            pipeline::{fit_legacy_mesh, prepare_body_pair},
        };
        use crate::preview::legacy_mesh::{
            BoundsSpace, inspect, inspect_bytes,
            synth::{SynthOptions, build_synthetic_ydd},
        };

        let src_body = make_cylinder(
            32,
            12,
            -0.5,
            0.5,
            false,
            |_, _| 0.14,
            |_, _| region_one(RegionId::Pelvis),
        );
        let dst_body = make_cylinder(
            32,
            12,
            -0.5,
            0.5,
            false,
            |theta, z| {
                0.14 + 0.025 * (0.5 - 0.5 * theta.sin()).powi(2) * (-(z / 0.25).powi(2)).exp()
            },
            |_, _| region_one(RegionId::Pelvis),
        );
        let g_lod0 = make_cylinder(
            32,
            10,
            -0.3,
            0.3,
            true,
            |_, _| 0.145,
            |_, _| region_one(RegionId::Pelvis),
        );
        let g_lod2 = make_cylinder(
            16,
            6,
            -0.3,
            0.3,
            true,
            |_, _| 0.145,
            |_, _| region_one(RegionId::Pelvis),
        );

        let (sb_p, sb_n, sb_t) = surf_to_raw(&src_body);
        let (db_p, db_n, db_t) = surf_to_raw(&dst_body);
        let (g0_p, g0_n, g0_t) = surf_to_raw(&g_lod0);
        let (g2_p, g2_n, g2_t) = surf_to_raw(&g_lod2);

        let src_ydd = inspect_bytes(&build_synthetic_ydd(
            &[(0, sb_p, sb_n, sb_t, 1)],
            SynthOptions::default(),
        ))
        .unwrap();
        let dst_ydd = inspect_bytes(&build_synthetic_ydd(
            &[(0, db_p, db_n, db_t, 1)],
            SynthOptions::default(),
        ))
        .unwrap();

        // Test sparse LODs (LOD 0 + LOD 2), Data2-only, SNorm normals, float4 tangents, PlusOneZ bounds.
        let garment_bytes = build_synthetic_ydd(
            &[
                (0, g0_p.clone(), g0_n.clone(), g0_t.clone(), 1),
                (2, g2_p, g2_n, g2_t, 1),
            ],
            SynthOptions {
                snorm_normal: true,
                include_tangent: true,
                data2_only: true,
                z_bounds_offset: 1.0,
            },
        );
        let garment_mesh = inspect_bytes(&garment_bytes).unwrap();
        assert_eq!(garment_mesh.bounds[0].space, BoundsSpace::PlusOneZ);
        assert_eq!(garment_mesh.parts.len(), 2);

        let pair = prepare_body_pair(&[src_ydd], &[dst_ydd], None, 1.9).unwrap();
        let cancel = AtomicBool::new(false);

        // 1. Zero-strength export must be byte-identical to input compressed file.
        let dir = tempfile::tempdir().unwrap();
        let zero_out = dir.path().join("zero.ydd");
        let s0 = Settings {
            strength: 0.0,
            ..Default::default()
        };
        let cand0 = fit_legacy_mesh(&garment_mesh, &pair, &s0, 1000, &cancel).unwrap();
        export_checked_ydd(&garment_mesh, &cand0, &s0, None, &zero_out).unwrap();
        assert_eq!(std::fs::read(&zero_out).unwrap(), garment_bytes);

        // 2. Full-strength export must pass protected-byte diff, reopen, and no-clobber.
        let s1 = Settings::default();
        let cand1 = fit_legacy_mesh(&garment_mesh, &pair, &s1, 2000, &cancel).unwrap();
        assert_ne!(cand1.report.verdict, Verdict::Blocked);
        let fit_out = dir.path().join("fitted.ydd");
        export_checked_ydd(&garment_mesh, &cand1, &s1, None, &fit_out).unwrap();

        assert!(export_checked_ydd(&garment_mesh, &cand1, &s1, None, &fit_out).is_err());

        let reopened = inspect(&fit_out).unwrap();
        assert_eq!(reopened.parts.len(), 2);
        assert_eq!(reopened.parts[0].key.lod, 0);
        assert_eq!(reopened.parts[1].key.lod, 2);
        assert_eq!(reopened.bounds[0].space, BoundsSpace::PlusOneZ);
        assert_eq!(reopened.streams, garment_mesh.streams);
        for stream in &reopened.streams {
            let mut changed = 0;
            for v in 0..stream.count {
                let at = stream.base + v * stream.stride;
                let tan = at + stream.field(14).unwrap().offset;
                let expected = if v % 2 == 0 { -1.0_f32 } else { 1.0_f32 };
                assert_eq!(
                    reopened.inflated[tan + 12..tan + 16],
                    expected.to_le_bytes()
                );
                assert_eq!(
                    reopened.inflated[at + stream.field(3).unwrap().offset + 3],
                    0x7f
                );
                if garment_mesh.inflated[tan..tan + 12] != reopened.inflated[tan..tan + 12] {
                    changed += 1;
                }
            }
            assert!(changed > 0, "no tangents were rotated on a fitted LOD");
        }

        // 3. Unknown bounds space must be rejected before write.
        let bad_bounds_bytes = build_synthetic_ydd(
            &[(0, g0_p, g0_n, g0_t, 1)],
            SynthOptions {
                z_bounds_offset: 0.42,
                ..Default::default()
            },
        );
        let bad_mesh = inspect_bytes(&bad_bounds_bytes).unwrap();
        assert!(matches!(bad_mesh.bounds[0].space, BoundsSpace::Unknown(_)));
        let bad_cand = fit_legacy_mesh(&bad_mesh, &pair, &s1, 500, &cancel).unwrap();
        assert!(plan_patched_bytes(&bad_mesh, &bad_cand).is_err());
    }

    #[test]
    fn phase4_pair_map_roundtrip_and_stale_hash_rejection_and_enhanced_contact() {
        use super::pipeline::{ALGO_VERSION, PAIR_MAP_VERSION, PairMap};
        let dir = tempfile::tempdir().unwrap();
        let map_path = dir.path().join("pair.json");
        let map = PairMap {
            version: PAIR_MAP_VERSION,
            algo_version: ALGO_VERSION,
            source_hash: "aaa".into(),
            target_hash: "bbb".into(),
            anchors: vec![(0, [0.5, 0.25, 0.25])],
        };
        map.save(&map_path).unwrap();
        assert!(PairMap::load_and_validate(&map_path, "aaa", "bbb", 1).is_ok());
        // Stale hash or wrong vertex count must fail.
        assert!(PairMap::load_and_validate(&map_path, "zzz", "bbb", 1).is_err());
        assert!(PairMap::load_and_validate(&map_path, "aaa", "bbb", 2).is_err());

        // Enhanced contact solver (Phase 4) clears a penetrating garment cleanly.
        let body = make_cylinder(
            32,
            12,
            -0.4,
            0.4,
            false,
            |_, _| 0.15,
            |_, _| region_one(RegionId::Pelvis),
        );
        let garment = make_cylinder(
            32,
            8,
            -0.25,
            0.25,
            true,
            |_, _| 0.148,
            |_, _| region_one(RegionId::Pelvis),
        );
        let eps = eps_for_height(1.9);
        let pair = prepare_indexed(body.clone(), body, eps).unwrap();
        let bindings = bind_pair(&garment, &pair, eps);
        let settings = Settings {
            clearance_mm: 2.0,
            enhanced_contact: true,
            ..Default::default()
        };
        let out = solve_garment(
            &garment,
            &pair,
            &bindings,
            &settings,
            &AtomicBool::new(false),
        )
        .unwrap();
        let report = evaluate_quality(&garment, &out, &pair, &bindings, &settings, 4000);
        assert!(report.max_penetration_mm <= 0.1);
        assert!(report.seam_drift_max_mm <= 0.05);
    }

    #[test]
    fn phase5_cache_eviction_50_item_atomic_batch_and_thread_determinism() {
        use super::batch::{BatchStatus, BodyPairCache, PairCacheKey, run_batch};
        use crate::{
            pack::Item,
            preview::legacy_mesh::synth::{SynthOptions, build_synthetic_ydd},
        };
        use std::sync::Arc;

        let src_body = make_cylinder(
            24,
            10,
            -0.5,
            0.5,
            false,
            |_, _| 0.14,
            |_, _| region_one(RegionId::Pelvis),
        );
        let dst_body = make_cylinder(
            24,
            10,
            -0.5,
            0.5,
            false,
            |_, _| 0.155,
            |_, _| region_one(RegionId::Pelvis),
        );
        let eps = eps_for_height(1.9);
        let pair = Arc::new(prepare_indexed(src_body, dst_body, eps).unwrap());

        // 1. Byte-bounded BodyPairCache eviction test.
        let mut cache = BodyPairCache::new(usize::MAX);
        let k1 = PairCacheKey {
            source_hashes: vec!["s1".into()],
            target_hashes: vec!["t1".into()],
            map_hash: None,
            ref_height_bits: 1.9_f64.to_bits(),
            algo_version: 1,
        };
        let k2 = PairCacheKey {
            source_hashes: vec!["s2".into()],
            target_hashes: vec!["t2".into()],
            map_hash: None,
            ref_height_bits: 1.9_f64.to_bits(),
            algo_version: 1,
        };
        cache.insert(k1.clone(), pair.clone());
        assert_eq!(cache.len(), 1);
        let budget = cache.used_bytes();
        assert!(budget >= pair.source_bvh.heap_bytes() + pair.target_bvh.heap_bytes());
        let mut cache = BodyPairCache::new(budget);
        cache.insert(k1.clone(), pair.clone());
        cache.insert(k2.clone(), pair.clone());
        assert_eq!(cache.used_bytes(), budget);
        assert!(cache.get(&k1).is_none());
        assert!(cache.get(&k2).is_some());

        let parallel_garment = make_cylinder(
            96,
            24,
            -0.3,
            0.3,
            true,
            |_, _| 0.145,
            |_, _| region_one(RegionId::Pelvis),
        );
        let pool1 = rayon::ThreadPoolBuilder::new()
            .num_threads(1)
            .build()
            .unwrap();
        let pool8 = rayon::ThreadPoolBuilder::new()
            .num_threads(8)
            .build()
            .unwrap();
        let settings = Settings::default();
        let run_in = |pool: &rayon::ThreadPool| {
            pool.install(|| {
                let b = bind_pair(&parallel_garment, &pair, eps);
                assert!(b.groups.len() > 2 * 1024);
                let out = solve_garment(
                    &parallel_garment,
                    &pair,
                    &b,
                    &settings,
                    &AtomicBool::new(false),
                )
                .unwrap();
                assert_eq!(out.len(), parallel_garment.positions.len());
                out
            })
        };
        assert_eq!(run_in(&pool1), run_in(&pool8));

        // 3. 50-item batch stress + per-item alternate atomicity (one failed alternate blocks its item).
        let dir = tempfile::tempdir().unwrap();
        let garment = make_cylinder(
            28,
            8,
            -0.3,
            0.3,
            true,
            |_, _| 0.145,
            |_, _| region_one(RegionId::Pelvis),
        );
        let (gp, gn, gt) = surf_to_raw(&garment);
        let good_ydd = dir.path().join("good.ydd");
        std::fs::write(
            &good_ydd,
            build_synthetic_ydd(&[(0, gp, gn, gt, 1)], SynthOptions::default()),
        )
        .unwrap();
        let bad_ydd = dir.path().join("corrupt.ydd");
        std::fs::write(&bad_ydd, b"NOT_A_YDD").unwrap();

        let mut items = Vec::with_capacity(51);
        let garment = |index| Item {
            gender: "female".into(),
            slot: "lowr".into(),
            index,
            model: good_ydd.to_string_lossy().into_owned(),
            ..Default::default()
        };
        items.extend((0..50).map(garment));
        items.push(Item {
            alternates: vec![bad_ydd.to_string_lossy().into_owned()],
            ..garment(50)
        });

        let refs: Vec<(usize, &Item)> = items.iter().enumerate().collect();
        let out_dir = dir.path().join("batch_out");
        let (report, published) = run_batch(
            &refs,
            &pair,
            &settings,
            &out_dir,
            250,
            |_, _, _, _| true,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(report.passed + report.review, 50);
        assert_eq!(report.failed, 1);
        assert_eq!(published.len(), 50);
        assert_eq!(report.items[50].status, BatchStatus::Failed);
        let error = report.require_complete(published.len()).unwrap_err().to_string();
        assert!(error.contains("Item 51 · corrupt.ydd · Truncated YDD header"), "{error}");
        assert!(report.items[50].staged_files.is_empty());
        assert!(!out_dir.join("item-50").exists());
    }
}
