use crate::pack;
#[cfg(test)]
use crate::pack::Item;
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

/// Build an add-on DLC resource using the legacy alt:V clothing layout.
/// https://docs.altv.mp/gta/articles/tutorials/stream_clothes.html
pub fn export(output: &Path, name: &str, project: &crate::project::Project) -> Result<PathBuf> {
    let items = project.items.as_slice();
    ensure!(
        !items.is_empty() || !project.makeup.is_empty() || !project.tattoos.is_empty(),
        "Pack is empty"
    );
    ensure!(
        name.len() <= 43
            && name.starts_with(|c: char| c.is_ascii_alphabetic())
            && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'),
        "Use 1–43 letters, numbers or underscores for the alt:V resource name and begin with a letter"
    );
    ensure!(
        items
            .iter()
            .all(|item| matches!(item.gender.as_str(), "male" | "female")),
        "Invalid gender in clothing project"
    );

    let name = name.to_ascii_lowercase();
    let target = output.join(&name);
    ensure!(!target.exists(), "{} already exists", target.display());
    fs::create_dir_all(output)?;
    let stage = tempfile::tempdir_in(output)?;
    let resource = stage.path().join("resource");
    let stream = resource.join("stream");
    fs::create_dir_all(&stream)?;
    let mut archives = Vec::new();
    let mut loose_files = std::collections::BTreeSet::new();
    let mut metadata = BTreeMap::new();

    for (gender, letter) in [("male", "m"), ("female", "f")] {
        let items: Vec<_> = items.iter().filter(|item| item.gender == gender).collect();
        if items.is_empty() {
            continue;
        }
        let archive = format!("ped_{gender}.rpf");
        let archive_dir = stream.join(&archive);
        fs::create_dir(&archive_dir)?;
        let prop_archive = format!("ped_{gender}_p.rpf");
        let prop_archive_dir = stream.join(&prop_archive);

        // Give the shared YMT writer the final alt:V collection identity so
        // stream names, embedded hashes, alternate rules and shop XML agree.
        let collection = format!("mp_{letter}_{name}");
        let built = if items.iter().any(|i| i.textures.len() > 26) {
            let owned = items.into_iter().cloned().collect::<Vec<_>>();
            // Overflow may rewrite linked rows across the whole gender.
            pack::export(stage.path(), &collection, true, &owned)?
        } else {
            pack::export_rows(
                stage.path(),
                &collection,
                true,
                items.into_iter().map(pack::ExportRow::Source).collect(),
                false,
                Default::default(),
            )?
        };
        let manifest = fs::read_to_string(built.join("fxmanifest.lua"))?;
        for line in manifest
            .lines()
            .filter(|line| line.starts_with("data_file "))
        {
            let values: Vec<_> = line.split('\'').skip(1).step_by(2).collect();
            let [kind, file] = values.as_slice() else {
                anyhow::bail!("Unexpected clothing metadata registration: {line}");
            };
            if *kind == "DLC_ITYP_REQUEST" {
                let leaf = file
                    .strip_prefix("stream/")
                    .context("Unexpected archetype path")?;
                metadata.insert(leaf.to_owned(), (*kind).to_owned());
                continue;
            }
            fs::rename(built.join(file), stream.join(file))
                .with_context(|| format!("Moving alt:V metadata {file}"))?;
            metadata.insert((*file).to_owned(), (*kind).to_owned());
        }

        let mut created = std::collections::HashSet::new();
        for entry in fs::read_dir(built.join("stream"))? {
            let entry = entry?;
            let file = entry.file_name();
            let file = file.to_str().context("Invalid clothing asset name")?;
            let destination = if let Some((folder, asset)) = file.split_once('^') {
                // Component collection names may themselves start with "p_".
                let archive = if asset.starts_with("p_") {
                    &prop_archive_dir
                } else {
                    &archive_dir
                };
                archive.join(folder).join(asset)
            } else if file.ends_with(".ydr") || file.ends_with(".ytyp") || file.ends_with(".ytd") {
                let dest = stream.join(file);
                if !loose_files.insert(file.to_owned()) {
                    ensure!(
                        pack::same_asset(&entry.path(), &dest)?,
                        "Different custom masks use the name {file}"
                    );
                    continue;
                }
                dest
            } else if file.starts_with("mp_creaturemetadata_") {
                archive_dir.join(file)
            } else {
                let collection = file
                    .strip_suffix(".ymt")
                    .context("Unexpected clothing stream file")?;
                archive_dir.join(collection).join(file)
            };
            let parent = destination.parent().context("Missing asset parent")?;
            if !created.contains(parent) {
                fs::create_dir_all(parent)?;
                created.insert(parent.to_owned());
            }
            fs::rename(entry.path(), &destination)
                .with_context(|| format!("Moving alt:V asset {}", destination.display()))?;
        }
        archives.push(archive);
        if prop_archive_dir.is_dir() {
            archives.push(prop_archive);
        }
    }

    for (slot, source) in &project.makeup {
        crate::extras::validate_makeup_file(slot, Path::new(source))?;
    }
    crate::publish::copy_makeup(&resource, &project.makeup)?;
    loose_files.extend(project.makeup.keys().cloned());
    for (file, kind) in crate::tattoo::stage_overlays(&project.tattoos, &resource)? {
        let dest = stream.join(&file);
        ensure!(!dest.try_exists()?, "Duplicate alt:V metadata {file}");
        fs::rename(resource.join(&file), dest)?;
        metadata.insert(file, kind);
    }
    loose_files.extend(
        crate::tattoo::asset_names(&project.tattoos)?
            .into_iter()
            .map(|name| format!("{name}.ytd")),
    );
    fs::write(
        resource.join("resource.toml"),
        "type = 'dlc'\nmain = 'stream.toml'\nclient-files = ['stream/*']\n",
    )?;
    let mut config = String::from("files = [\n");
    for archive in archives {
        config.push_str(&format!("    'stream/{archive}/*',\n"));
    }
    for file in loose_files {
        config.push_str(&format!("    'stream/{file}',\n"));
    }
    config.push_str("]\n\n[meta]\n");
    for (file, kind) in metadata {
        config.push_str(&format!("'stream/{file}' = '{kind}'\n"));
    }
    fs::write(resource.join("stream.toml"), config)?;
    crate::progress::begin_commit()?;
    crate::project::publish_directory(&resource, &target)?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_both_genders_and_preserves_collection_metadata() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let model = tmp.path().join("asset.ydd");
        let texture = tmp.path().join("asset.ytd");
        fs::write(&model, b"model")?;
        fs::write(&texture, b"texture")?;
        let item = |gender: &str, slot: &str| Item {
            gender: gender.into(),
            slot: slot.into(),
            model: model.to_string_lossy().into(),
            textures: vec![texture.to_string_lossy().into()],
            ..Item::default()
        };
        let mut male = item("male", "jbib");
        male.alternates.push(male.model.clone());
        let mut female = item("female", "p_head");
        female.set_hair_scale(Some(0.5))?;
        let items = [male, female];
        let project = crate::project::Project {
            items: items.to_vec(),
            addon: true,
            ..Default::default()
        };
        let path = export(tmp.path(), "Wardrobe", &project)?;
        assert_eq!(path, tmp.path().join("wardrobe"));
        assert!(!path.join("fxmanifest.lua").exists());
        let resource = fs::read_to_string(path.join("resource.toml"))?;
        assert!(resource.contains("type = 'dlc'"));
        assert!(resource.contains("main = 'stream.toml'"));
        let config = fs::read_to_string(path.join("stream.toml"))?;
        for (gender, letter) in [("male", "m"), ("female", "f")] {
            let archive = format!("ped_{gender}.rpf");
            let collection = format!("mp_{letter}_wardrobe");
            let full = format!("mp_{letter}_freemode_01_{collection}");
            assert!(config.contains(&format!("'stream/{archive}/*'")));
            assert!(config.contains(&format!(
                "'stream/{full}.meta' = 'SHOP_PED_APPAREL_META_FILE'"
            )));
            let xml = fs::read_to_string(path.join("stream").join(format!("{full}.meta")))?;
            assert!(xml.contains(&format!("<dlcName>{collection}</dlcName>")));
            assert!(xml.contains(&format!("<fullDlcName>{full}</fullDlcName>")));
            let ymt = path
                .join("stream")
                .join(archive)
                .join(&full)
                .join(format!("{full}.ymt"));
            assert!(fs::read(ymt)?.starts_with(b"RSC7"));
        }
        let stream = path.join("stream");
        assert!(config.contains("'stream/ped_female_p.rpf/*'"));
        assert_eq!(
            fs::read(
                stream.join("ped_female_p.rpf/mp_f_freemode_01_p_mp_f_wardrobe/p_head_000.ydd")
            )?,
            b"model"
        );
        assert_eq!(
            fs::read(
                stream.join(
                    "ped_female_p.rpf/mp_f_freemode_01_p_mp_f_wardrobe/p_head_diff_000_a.ytd"
                )
            )?,
            b"texture"
        );
        assert!(
            fs::read(stream.join("ped_female.rpf/mp_creaturemetadata_f_mp_f_wardrobe.ymt"))?
                .starts_with(b"RBF0")
        );
        assert!(
            stream
                .join("ped_male.rpf/mp_m_freemode_01_mp_m_wardrobe/jbib_000_u_1.ydd")
                .is_file()
        );
        assert!(config.contains("'stream/first_person_alternates_mp_m_wardrobe.meta' = 'PED_FIRST_PERSON_ALTERNATE_DATA'"));
        assert!(
            fs::read_to_string(stream.join("first_person_alternates_mp_m_wardrobe.meta"))?
                .contains("mp_m_freemode_01_mp_m_wardrobe/jbib_000_u")
        );
        assert!(export(tmp.path(), "Wardrobe", &project).is_err());
        Ok(())
    }

    #[test]
    fn prop_prefixed_collection_keeps_components_in_the_ped_archive() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let model = tmp.path().join("top.ydd");
        let texture = tmp.path().join("top.ytd");
        fs::write(&model, b"model")?;
        fs::write(&texture, b"texture")?;
        let project = crate::project::Project {
            addon: true,
            items: vec![Item {
                gender: "male".into(),
                slot: "jbib".into(),
                collection: "p_demo".into(),
                model: model.to_string_lossy().into(),
                textures: vec![texture.to_string_lossy().into()],
                ..Default::default()
            }],
            ..Default::default()
        };
        let path = export(tmp.path(), "wardrobe", &project)?;
        let collection = path.join("stream/ped_male.rpf/mp_m_freemode_01_p_demo");
        assert_eq!(fs::read(collection.join("jbib_000_u.ydd"))?, b"model");
        assert_eq!(
            fs::read(collection.join("jbib_diff_000_a_uni.ytd"))?,
            b"texture"
        );
        assert!(!path.join("stream/ped_male_p.rpf").exists());
        assert!(!fs::read_to_string(path.join("stream.toml"))?.contains("ped_male_p.rpf"));
        Ok(())
    }

    #[test]
    fn splits_texture_overflow_only_for_the_affected_gender() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let model = tmp.path().join("asset.ydd");
        let texture = tmp.path().join("asset.ytd");
        fs::write(&model, b"model")?;
        fs::write(&texture, b"texture")?;
        let item = |gender: &str, count| Item {
            gender: gender.into(),
            slot: "jbib".into(),
            model: model.to_string_lossy().into(),
            textures: vec![texture.to_string_lossy().into_owned(); count],
            ..Item::default()
        };
        let project = crate::project::Project {
            items: vec![item("male", 27), item("female", 1)],
            addon: true,
            ..Default::default()
        };
        let stream = export(tmp.path(), "wardrobe", &project)?.join("stream");
        for (gender, expected) in [("male", (2, 27)), ("female", (1, 1))] {
            let mut counts = (0, 0);
            for entry in walkdir::WalkDir::new(stream.join(format!("ped_{gender}.rpf"))) {
                match entry?.path().extension().and_then(|e| e.to_str()) {
                    Some("ydd") => counts.0 += 1,
                    Some("ytd") => counts.1 += 1,
                    _ => {}
                }
            }
            assert_eq!(counts, expected, "{gender}");
        }
        Ok(())
    }

    #[test]
    fn failed_export_leaves_destination_unpublished() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let item = Item {
            gender: "female".into(),
            slot: "jbib".into(),
            model: tmp.path().join("missing.ydd").to_string_lossy().into(),
            ..Item::default()
        };
        assert!(
            export(
                tmp.path(),
                "wardrobe",
                &crate::project::Project {
                    items: vec![item],
                    addon: true,
                    ..Default::default()
                }
            )
            .is_err()
        );
        assert!(fs::read_dir(tmp.path())?.next().is_none());
        Ok(())
    }
}
