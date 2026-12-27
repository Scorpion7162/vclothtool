use super::{
    Preview, Resource, Texture,
    legacy_mesh::{self, synth},
    materials::{Material, Source},
};

fn triangle(include_tangent: bool, packed: bool) -> legacy_mesh::LegacyMesh {
    let bytes = synth::build_synthetic_ydd(
        &[(
            0,
            vec![[-1., 0., -1.], [1., 0., -1.], [0., 0., 1.]],
            vec![[0., -1., 0.]; 3],
            vec![[0, 1, 2]],
            1,
        )],
        synth::SynthOptions {
            include_tangent,
            snorm_normal: packed,
            data2_only: packed,
            ..Default::default()
        },
    );
    legacy_mesh::inspect_bytes(&bytes).unwrap()
}

fn preview(mesh: legacy_mesh::LegacyMesh) -> Preview {
    let resource = (Resource(mesh.inflated, mesh.system_size), mesh.header);
    Preview::load_resource::<false>(&resource, None, None, 0, 1., None, None)
        .unwrap()
        .0
}

#[test]
fn float4_tangent_tracks_normal_width_and_preserves_handedness() {
    for packed in [false, true] {
        let mesh = preview(triangle(true, packed));
        assert_eq!(
            mesh.tangents,
            [[1., 0., 0., -1.], [1., 0., 0., 1.], [1., 0., 0., -1.]]
        );
        assert!(preview(triangle(false, packed)).tangents.is_empty());
    }
}

#[test]
fn malformed_float4_tangent_does_not_hide_the_garment() {
    let mut mesh = triangle(true, false);
    let stream = &mesh.streams[0];
    let offset = stream.base + stream.field(14).unwrap().offset;
    for (vertex, tangent) in [
        [f32::NAN, 0., 0., 1.],
        [0., 0., 0., 1.],
        [1., 0., 0., 0.],
    ]
    .into_iter()
    .enumerate()
    {
        let at = offset + vertex * stream.stride;
        mesh.inflated[at..at + 16].copy_from_slice(&tangent.map(f32::to_le_bytes).concat());
    }
    let mesh = preview(mesh);
    assert_eq!(mesh.triangles, [[0, 1, 2]]);
    assert!(mesh.tangents.iter().all(|t| *t == [0.; 4]));
}

fn solid(pixel: [u8; 4]) -> Texture {
    Texture {
        mips: Vec::new(),
        thumbnail: Default::default(),
        w: 1,
        h: 1,
        data: pixel.to_vec().into(),
    }
}

fn normal_mapped_triangle() -> Preview {
    let mut mesh = preview(triangle(true, false));
    // All three UVs are identical. Only the authored frame can tilt the normal.
    mesh.material_maps_enabled = true;
    mesh.surfaces[0].normal = Some(0);
    mesh.surfaces[0].bumpiness = 1.;
    mesh.texture = Some(solid([120, 120, 120, 255]));
    mesh.materials.push(Material {
        source: Source::Embedded(0),
        texture: solid([128, 224, 0, 255]),
    });
    mesh
}

#[test]
fn mirrored_tangents_light_degenerate_uvs_and_invalid_frames_fall_back() {
    let mut mesh = normal_mapped_triangle();
    let render = |mesh: &Preview| mesh.render(0., 0., 1., 64, 64);
    let mixed = render(&mesh);
    mesh.tangents.clear();
    let flat = render(&mesh);
    assert!(mixed == flat);
    mesh.tangents = vec![[1., 0., 0., 1.]; 3];
    let regular = render(&mesh);
    mesh.tangents.fill([1., 0., 0., -1.]);
    let mirrored = render(&mesh);
    assert!(regular != mirrored);
    mesh.tangents[1] = [0.; 4];
    assert!(render(&mesh) == flat);

    // With useful UVs, one invalid corner must restore the UV-derived frame.
    mesh.vertices[0][3..].copy_from_slice(&[0., 0.]);
    mesh.vertices[1][3..].copy_from_slice(&[1., 0.]);
    mesh.vertices[2][3..].copy_from_slice(&[0., 1.]);
    let fallback = render(&mesh);
    mesh.tangents.clear();
    assert!(render(&mesh) == fallback);
    assert!(fallback != flat);
}

fn posed_triangle(sign: f32) -> Preview {
    let mut mesh = normal_mapped_triangle();
    let rig = super::rig::weighted_fixture();
    mesh.rigs = rig.rigs;
    mesh.skin = rig.skin;
    mesh.pose_phase = rig.pose_phase;
    mesh.tangents.fill([1., 0., 0., sign]);
    mesh
}

#[test]
fn posed_tangents_follow_weighted_directions_without_translation() {
    use glam::{Affine3A, Mat3, Vec3};
    let mut mesh = posed_triangle(-1.);
    let matrix = Affine3A::from_rotation_z(0.6);
    let moved = Affine3A::from_translation(Vec3::splat(20.)) * matrix;
    let palette = [vec![(moved, Mat3::IDENTITY)]];
    let basis = mesh.authored_basis([0, 1, 2], Mat3::IDENTITY, &palette).unwrap();
    assert!(basis[0].tangent.distance(matrix.transform_vector3(Vec3::X)) < 1e-5);
    assert!(basis[0].bitangent.distance(-Vec3::Z) < 1e-5);
    let mirrored = mesh.render(0., 0., 1., 64, 64);
    mesh.tangents.fill([1., 0., 0., 1.]);
    assert!(mirrored != mesh.render(0., 0., 1., 64, 64));
}

#[cfg(windows)]
#[test]
#[ignore = "Requires VCLOTH_WORKER_EXE and a D3D11 adapter"]
fn hardware_mirrored_tangents() -> anyhow::Result<()> {
    use super::{TextureQuality, ViewportCamera};
    let camera = ViewportCamera::new([0., 0., 1.], [0.; 2]);
    let check = |mesh: &Preview| -> anyhow::Result<[u8; 3]> {
        let cpu = mesh.render_viewport(camera, [64; 2]);
        let (gpu, _) = mesh.accelerated(camera, [64; 2], 128, 1, TextureQuality::Original)?;
        // Compare the interior only. Edge coverage differs between rasterisers.
        for y in 28..36 {
            for x in 28..36 {
                let p = 4 * (y * 64 + x);
                assert_eq!((cpu[p + 3], gpu[p + 3]), (255, 255));
                for c in p..p + 3 {
                    assert!(cpu[c].abs_diff(gpu[c]) <= 4, "CPU {} GPU {}", cpu[c], gpu[c]);
                }
            }
        }
        let p = 4 * (32 * 64 + 32);
        Ok([gpu[p], gpu[p + 1], gpu[p + 2]])
    };
    let mut mesh = normal_mapped_triangle();
    mesh.tangents.fill([1., 0., 0., 1.]);
    let regular = check(&mesh)?;
    mesh.tangents.fill([1., 0., 0., -1.]);
    let mirrored = check(&mesh)?;
    assert_ne!(regular, mirrored);
    mesh.tangents[1] = [0.; 4];
    let invalid = check(&mesh)?;
    mesh.tangents.clear();
    assert_eq!(invalid, check(&mesh)?);
    for sign in [-1., 1.] {
        let posed = posed_triangle(sign);
        let expected = check(&posed)?;
        let (live, _) = super::playback::PlaybackCache::default()
            .render(&posed, camera, [64; 2], (128, 1, TextureQuality::Original),
                    super::GpuOutput::Rgba, None)
            .expect("weighted playback should use the GPU")?;
        let centre = &live[4 * (32 * 64 + 32)..][..3];
        assert!(expected.iter().zip(centre).all(|(a, b)| a.abs_diff(*b) <= 4),
                "posed {expected:?}, live {centre:?}");
    }
    Ok(())
}
