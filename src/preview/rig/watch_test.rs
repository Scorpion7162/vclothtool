use super::*;

#[test]
#[ignore = "Requires VCLOTH_WATCH and VCLOTH_PED_DIR for the female rig"]
fn rigid_watch_tracks_hand_through_bundled_run() -> Result<()> {
    let dir = std::path::PathBuf::from(std::env::var("VCLOTH_PED_DIR")?);
    let path = std::path::PathBuf::from(std::env::var("VCLOTH_WATCH")?);
    let mut scene = Preview::load(&dir.join("head_000_r.ydd"), None)?;
    let mut watch = Preview::load(&path, None)?;
    watch.apply_prop_anchor("p_lwrist");
    scene.append(watch)?;
    scene.bind_character_layers();
    let watch = &scene.parts[0];
    assert!(!watch.vertices.is_empty());
    assert_eq!(watch.rig_stats().posed_vertices, watch.vertices.len());
    let rig = &watch.rigs[0];
    let hand = rig
        .bones
        .iter()
        .position(|b| b.name == "SKEL_L_Hand")
        .unwrap();
    let (library, run) = animation::AnimationLibrary::generic_run(true)?;
    let clip = &library.clips()[run];
    let mut travel = 0.0_f32;
    for step in 0..=16 {
        let pose = rig.globals_with_clip(0., Some(clip), step as f32 / 16., false);
        let matrices = rig.skin_matrices(&pose);
        for (v, skin) in watch.vertices.iter().zip(&watch.skin) {
            let point = Vec3::new(v[0], v[1], v[2]);
            let expected = matrices[hand].0.transform_point3(point);
            let actual = skin.unwrap().transform(&matrices, point, Vec3::Z).0;
            assert!(actual.distance(expected) < 0.0001, "Run sample {step}");
            travel = travel.max(actual.distance(point));
        }
    }
    assert!(travel > 0.05, "Watch stayed at its rest position");
    Ok(())
}
