use super::*;

#[test]
fn mixed_scan_respects_stream_scope_and_conversion_mode() -> Result<()> {
    let root = tempfile::tempdir()?;
    let stage = tempfile::tempdir()?;
    let stream = root.path().join("stream");
    fs::create_dir(&stream)?;
    fs::write(root.path().join("fxmanifest.lua"), "game 'gta5'")?;
    fs::write(stream.join("jbib_000_u.ydd"), b"model")?;
    fs::write(stream.join("jbib_diff_000_a_uni.ytd"), b"texture")?;
    let name = "mp_fm_faov_eyebrowm_006";
    let png = format!("{name}.png");
    fs::write(root.path().join(&png), b"outside stream")?;
    image::RgbaImage::from_fn(32, 32, |x, _| {
        image::Rgba([90, 110, 105, if x < 16 { 255 } else { 0 }])
    })
    .save(stream.join(&png))?;
    let paths = [root.path().to_owned()];
    let scan = |output: Option<&Path>| -> Result<_> {
        let mut slots = BTreeMap::new();
        let (items, warnings) =
            scan_with_artwork(&paths, "female", None, Some((&mut slots, output)))?;
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].textures.len(), 1);
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(slots)
    };
    assert!(scan(None)?.is_empty());
    let slots = scan(Some(stage.path()))?;
    let slot = format!("{name}.ytd");
    assert_eq!(slots.len(), 1);
    fs::copy(&slots[&slot], stream.join(&slot))?;
    assert_eq!(scan(None)?.len(), 1);
    let fresh = tempfile::tempdir()?;
    assert!(
        scan(Some(fresh.path()))
            .unwrap_err()
            .to_string()
            .contains("Duplicate makeup slot")
    );
    Ok(())
}

#[test]
fn extended_variations_follow_z_in_components_and_props() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut labels: Vec<_> = ('a'..='z').map(|c| c.to_string()).collect();
    labels.extend(["AA".into(), "ab".into()]);
    for (slot, model, kind) in [("jbib", "_u", "_uni"), ("p_head", "", "")] {
        let folder = dir.path().join(slot);
        fs::create_dir(&folder)?;
        fs::write(
            folder.join(format!("collection^{slot}_000{model}.ydd")),
            b"model",
        )?;
        let expected: Vec<_> = labels
            .iter()
            .map(|label| folder.join(format!("collection^{slot}_diff_000_{label}{kind}.ytd")))
            .collect();
        for path in expected.iter().rev() {
            fs::write(path, b"texture")?;
        }
        let (items, warnings) = scan_paths(&[folder, expected[0].clone()], "male")?;
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(items.len(), 1);
        assert!(
            items[0]
                .textures
                .iter()
                .map(Path::new)
                .eq(expected.iter().map(PathBuf::as_path))
        );
    }
    Ok(())
}

#[test]
fn nested_revisions_are_not_sources_unless_explicitly_selected() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let archive = dir.path().join("Old.VCLOTH.assets");
    let source = dir.path().join("clothing.assets");
    fs::create_dir_all(archive.join("0"))?;
    fs::create_dir(&source)?;
    fs::write(source.join("jbib_000_u.ydd"), b"current")?;
    fs::write(archive.join("0/jbib_000_u.ydd"), b"old")?;
    fs::write(archive.join("0/jbib_diff_000_a_uni.ytd"), b"old")?;
    let items = scan(dir.path(), "female")?;
    assert_eq!(items.len(), 1);
    assert!(items[0].textures.is_empty());
    assert_eq!(fs::read(&items[0].model)?, b"current");
    let recovered = scan(&archive, "female")?;
    assert_eq!(recovered.len(), 1);
    assert_eq!(recovered[0].textures.len(), 1);
    assert_eq!(fs::read(&recovered[0].model)?, b"old");
    Ok(())
}
