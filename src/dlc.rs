use crate::{pack, rpf};
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use std::io::Write;

mod archetype;
#[cfg(test)]
pub(crate) use archetype::fps_mask_archetype_fixture;
pub(crate) use archetype::{archetype_names, fps_mask_dictionary, validate_fps_mask_archetype};

#[derive(Debug, Clone, Copy)]
pub enum Target {
    SinglePlayer,
    RageMp,
}

const CDIMAGES: &str = "x64/models/cdimages";
const MASK_ARCHIVE: &str = "fps_masks";

fn fps_mask_resource_version(filename: &str) -> Option<u32> {
    let (name, suffix) = filename.rsplit_once('.')?;
    if !crate::pack::valid_first_person_mask_model(name) {
        return None;
    }
    // Legacy resource versions written by CodeWalker YdrFile, YtdFile and YtypFile.
    match suffix {
        "ydr" => Some(165),
        "ytd" => Some(13),
        "ytyp" => Some(2),
        _ => None,
    }
}

fn component_path(filename: &str) -> Result<(&'static str, String)> {
    let (prefix, leaf) = filename.split_once('^').unwrap_or((filename, ""));
    let gender = if prefix.starts_with("mp_m_freemode_01_") {
        "male"
    } else if prefix.starts_with("mp_f_freemode_01_") {
        "female"
    } else if prefix.starts_with("mp_creaturemetadata_m_") && leaf.is_empty() {
        return Ok(("male", filename.to_owned()));
    } else if prefix.starts_with("mp_creaturemetadata_f_") && leaf.is_empty() {
        return Ok(("female", filename.to_owned()));
    } else {
        anyhow::bail!("Unknown DLC streaming asset {filename}");
    };
    if leaf.is_empty() {
        ensure!(
            filename.ends_with(".ymt"),
            "Missing clothing namespace in {filename}"
        );
        return Ok((gender, filename.to_owned()));
    }
    let archive = match (gender, leaf.starts_with("p_")) {
        ("male", true) => "male_p",
        ("female", true) => "female_p",
        _ => gender,
    };
    Ok((archive, format!("{prefix}/{leaf}")))
}

fn metadata_type(bytes: &[u8]) -> Result<&'static str> {
    let xml = roxmltree::Document::parse(std::str::from_utf8(bytes)?)?;
    match xml.root_element().tag_name().name() {
        "ShopPedApparel" => Ok("SHOP_PED_APPAREL_META_FILE"),
        "CAlternateVariations" => Ok("ALTERNATE_VARIATIONS_FILE"),
        "FirstPersonAssetDataManager" => Ok("PED_FIRST_PERSON_ASSET_DATA"),
        "FirstPersonAlternateData" => Ok("PED_FIRST_PERSON_ALTERNATE_DATA"),
        root => anyhow::bail!("Unknown DLC metadata root {root}"),
    }
}

struct Registration {
    virtual_path: String,
    kind: String,
    overlay: bool,
}

fn content_xml(name: &str, mounts: &[Registration]) -> String {
    let mut files = String::new();
    let mut enable = String::new();
    for Registration {
        virtual_path,
        kind,
        overlay,
    } in mounts
    {
        let persistent = matches!(kind.as_str(), "RPF_FILE" | "DLC_ITYP_REQUEST");
        files.push_str(&format!(
            "    <Item><filename>{virtual_path}</filename><fileType>{kind}</fileType><overlay value=\"{overlay}\"/><disabled value=\"true\"/><persistent value=\"{persistent}\"/></Item>\n"
        ));
        enable.push_str(&format!("        <Item>{virtual_path}</Item>\n"));
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<CDataFileMgr__ContentsOfDataFileXml>
  <disabledFiles/>
  <includedXmlFiles/>
  <includedDataFiles/>
  <dataFiles>
{files}  </dataFiles>
  <contentChangeSets>
    <Item>
      <changeSetName>{name}_AUTOGEN</changeSetName>
      <filesToDisable/>
      <filesToEnable>
{enable}      </filesToEnable>
      <txdToLoad/>
      <txdToUnload/>
      <residentResources/>
      <unregisterResources/>
    </Item>
  </contentChangeSets>
  <patchFiles/>
</CDataFileMgr__ContentsOfDataFileXml>
"#
    )
}

fn setup_xml(name: &str, order: u32) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<SSetupData>
  <deviceName>dlc_{name}</deviceName>
  <datFile>content.xml</datFile>
  <timeStamp>01/01/2020 00:00:00</timeStamp>
  <nameHash>{name}</nameHash>
  <contentChangeSets/>
  <contentChangeSetGroups>
    <Item><NameHash>GROUP_STARTUP</NameHash><ContentChangeSets><Item>{name}_AUTOGEN</Item></ContentChangeSets></Item>
  </contentChangeSetGroups>
  <startupScript/>
  <scriptCallstackSize value="0"/>
  <type>EXTRACONTENT_COMPAT_PACK</type>
  <order value="{order}"/>
  <minorOrder value="0"/>
  <isLevelPack value="false"/>
  <dependencyPackHash/>
  <requiredVersion/>
  <subPackCount value="0"/>
</SSetupData>
"#
    )
}

type AssetPaths = BTreeMap<&'static str, BTreeMap<String, PathBuf>>;

fn stream_paths(
    source: &Path,
    tattoos: &[String],
    mut assets: BTreeMap<String, PathBuf>,
) -> Result<AssetPaths> {
    let tattoos = tattoos
        .iter()
        .map(|stem| format!("{stem}.ytd"))
        .collect::<std::collections::HashSet<_>>();
    let mut archives = AssetPaths::new();
    for asset in fs::read_dir(source.join("stream"))? {
        let asset = asset?;
        let filename = asset.file_name();
        let filename = filename.to_str().context("Invalid stream asset filename")?;
        ensure!(
            assets.insert(filename.to_owned(), asset.path()).is_none(),
            "Duplicate DLC stream asset"
        );
    }
    for (filename, source_path) in assets {
        crate::progress::checkpoint()?;
        let filename = filename.as_str();
        let (archive, path) = if tattoos.contains(filename) {
            ("tattoos", filename.to_owned())
        } else if filename.starts_with("mp_fm_faov_")
            && crate::extras::validate_makeup_name(filename).is_ok()
        {
            ("ped_mp_overlay_txds", filename.to_owned())
        } else if fps_mask_resource_version(filename).is_some() {
            (MASK_ARCHIVE, filename.to_owned())
        } else {
            component_path(filename)?
        };
        ensure!(
            archives
                .entry(archive)
                .or_default()
                .insert(path, source_path)
                .is_none(),
            "Duplicate DLC stream asset"
        );
    }
    ensure!(!archives.is_empty(), "No streamed clothing for DLC");
    if let Some(masks) = archives.get(MASK_ARCHIVE) {
        for path in masks.keys() {
            let matching = if let Some(model) = path.strip_suffix(".ydr") {
                Some(format!("{model}.ytyp"))
            } else {
                path.strip_suffix(".ytyp")
                    .map(|model| format!("{model}.ydr"))
            };
            if let Some(matching) = matching {
                ensure!(
                    masks.contains_key(&matching),
                    "Missing first-person mask asset {matching}"
                );
            }
        }
    }
    Ok(archives)
}

#[cfg(test)]
fn dlc_archive(source: &Path, name: &str, destination: &Path, order: u32) -> Result<()> {
    dlc_archive_with_overlays(
        source,
        name,
        destination,
        order,
        &[],
        &BTreeMap::new(),
        BTreeMap::new(),
    )
}

fn dlc_archive_with_overlays(
    source: &Path,
    name: &str,
    destination: &Path,
    order: u32,
    tattoos: &[String],
    overlay_metadata: &BTreeMap<String, String>,
    assets: BTreeMap<String, PathBuf>,
) -> Result<()> {
    use std::io::{BufWriter, Read};
    let stage = tempfile::tempdir_in(
        destination
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?;
    enum OuterEntry {
        Bytes(Vec<u8>),
        File(PathBuf),
    }
    let mut files = BTreeMap::<String, OuterEntry>::new();
    let mut mounts = Vec::new();
    let archives = stream_paths(source, tattoos, assets)?;
    let overlays_only = archives
        .keys()
        .all(|key| matches!(*key, "ped_mp_overlay_txds" | "tattoos"));
    for (archive, paths) in archives {
        for (path, file) in &paths {
            let mut header = [0u8; 8];
            let read_len = {
                let mut f =
                    fs::File::open(file).with_context(|| format!("Reading {}", file.display()))?;
                f.read(&mut header)?
            };
            let head = &header[..read_len];
            ensure!(
                head.starts_with(b"RSC7") || (path.ends_with(".ymt") && head.starts_with(b"RBF0")),
                "Expected a Legacy GTA asset for {}",
                file.display()
            );
            if archive == "tattoos" {
                ensure!(
                    head.get(4..8) == Some(&13u32.to_le_bytes()),
                    "Expected Legacy resource version 13 for {}",
                    file.display()
                );
            }
            if archive == MASK_ARCHIVE {
                let version =
                    fps_mask_resource_version(path).context("Unknown first-person mask asset")?;
                ensure!(
                    head.get(4..8) == Some(&version.to_le_bytes()),
                    "Expected Legacy resource version {version} for {}",
                    file.display()
                );
            }
        }
        let filename = format!("{name}_{archive}.rpf");
        let staged_inner = stage.path().join(&filename);
        {
            let sources: Vec<(&str, rpf::Source<'_>)> = paths
                .iter()
                .map(|(p, f)| (p.as_str(), rpf::Source::File(f.as_path())))
                .collect();
            let mut out = BufWriter::with_capacity(65536, fs::File::create(&staged_inner)?);
            rpf::write_sources(&mut out, &sources)
                .with_context(|| format!("Writing {filename}"))?;
            out.flush()?;
        }
        files.insert(
            format!("{CDIMAGES}/{filename}"),
            OuterEntry::File(staged_inner),
        );
        let archive_mount = format!("dlc_{name}:/%PLATFORM%/models/cdimages/{filename}");
        mounts.push(Registration {
            virtual_path: archive_mount.clone(),
            kind: "RPF_FILE".into(),
            overlay: archive != MASK_ARCHIVE,
        });
        // Register the physical YTYP inside the mounted props archive. A
        // device-root path with a .ytyp suffix is invalid for the SP mounter.
        // https://blancodagoat.dev/gtav-rage-formats/dlc-packs/#content-xml
        if archive == MASK_ARCHIVE {
            mounts.extend(
                paths
                    .keys()
                    .filter(|path| path.ends_with(".ytyp"))
                    .map(|path| Registration {
                        virtual_path: format!("{archive_mount}/{path}"),
                        kind: "DLC_ITYP_REQUEST".into(),
                        overlay: false,
                    }),
            );
        }
    }
    for metadata in fs::read_dir(source)? {
        let metadata = metadata?;
        let path = metadata.path();
        let name_os = metadata.file_name();
        let filename = name_os.to_str().context("Invalid DLC metadata filename")?;
        if !overlay_metadata.contains_key(filename)
            && !path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("meta"))
        {
            continue;
        }
        let bytes = fs::read(&path)?;
        let kind = match overlay_metadata.get(filename) {
            Some(kind) => kind.clone(),
            None => metadata_type(&bytes)?.to_owned(),
        };
        let path = format!("common/data/{filename}");
        mounts.push(Registration {
            virtual_path: format!("dlc_{name}CRC:/{path}"),
            kind,
            overlay: false,
        });
        files.insert(path, OuterEntry::Bytes(bytes));
    }
    ensure!(
        overlays_only
            || mounts
                .iter()
                .any(|file| file.kind == "SHOP_PED_APPAREL_META_FILE"),
        "Missing clothing shop metadata"
    );

    mounts.sort_by(|a, b| {
        let priority = |kind| match kind {
            "RPF_FILE" => 0,
            "DLC_ITYP_REQUEST" => 1,
            "SHOP_PED_APPAREL_META_FILE" => 2,
            _ => 3,
        };
        priority(a.kind.as_str())
            .cmp(&priority(b.kind.as_str()))
            .then_with(|| a.virtual_path.cmp(&b.virtual_path))
    });
    files.insert(
        "content.xml".to_owned(),
        OuterEntry::Bytes(content_xml(name, &mounts).into_bytes()),
    );
    files.insert(
        "setup2.xml".to_owned(),
        OuterEntry::Bytes(setup_xml(name, order).into_bytes()),
    );
    let outer_sources: Vec<(&str, rpf::Source<'_>)> = files
        .iter()
        .map(|(k, v)| match v {
            OuterEntry::Bytes(b) => (k.as_str(), rpf::Source::Bytes(b.as_slice())),
            OuterEntry::File(p) => (k.as_str(), rpf::Source::File(p.as_path())),
        })
        .collect();
    let mut out = BufWriter::with_capacity(65536, fs::File::create(destination)?);
    rpf::write_sources(&mut out, &outer_sources).context("Writing dlc.rpf")?;
    out.flush().context("Finishing dlc.rpf")
}

#[cfg(test)]
pub fn export(
    output: &Path,
    name: &str,
    items: &[pack::Item],
    target: Target,
    order: Option<u32>,
) -> Result<PathBuf> {
    export_project(
        output,
        name,
        &crate::project::Project {
            items: items.to_vec(),
            ..Default::default()
        },
        target,
        order,
    )
}

pub fn export_project(
    output: &Path,
    name: &str,
    project: &crate::project::Project,
    target: Target,
    order: Option<u32>,
) -> Result<PathBuf> {
    pack::validate_name(name)?;
    let name = name.to_ascii_lowercase();
    let destination = output.join(&name);
    ensure!(
        !destination.try_exists()?,
        "{} already exists",
        destination.display()
    );
    fs::create_dir_all(output)?;
    let input = tempfile::tempdir()?;
    ensure!(
        !project.items.is_empty() || !project.makeup.is_empty() || !project.tattoos.is_empty(),
        "No clothing, makeup or tattoos to export"
    );
    let (source, mut assets) = if project.items.is_empty() {
        let source = input.path().join(&name);
        fs::create_dir_all(source.join("stream"))?;
        (source, BTreeMap::new())
    } else {
        pack::archive_sources(input.path(), &name, true, &project.items)?
    };
    for (filename, original) in &project.makeup {
        let original = Path::new(original);
        crate::extras::validate_makeup_file(filename, original)?;
        use std::io::Read;
        let mut bytes = [0; 8];
        fs::File::open(original)?.read_exact(&mut bytes)?;
        ensure!(
            bytes.starts_with(b"RSC7") && bytes.get(4..8) == Some(&13u32.to_le_bytes()),
            "Expected Legacy resource version 13 for {}",
            original.display()
        );
        let dest = source.join("stream").join(filename);
        ensure!(!dest.try_exists()?, "Duplicate output {filename}");
        ensure!(
            assets
                .insert(filename.clone(), original.to_owned())
                .is_none(),
            "Duplicate output {filename}"
        );
    }
    let tattoo_names = crate::tattoo::asset_names(&project.tattoos)?;
    let overlay_metadata = crate::tattoo::stage_overlays(&project.tattoos, &source)?;
    let stage = tempfile::tempdir_in(output)?;
    let (install, instruction) = match target {
        Target::SinglePlayer => (
            "mods/update/x64/dlcpacks",
            "Copy the pack folder to the Legacy mods/update/x64/dlcpacks directory. Add the entry in dlclist-entry.xml to the Paths element of your modded dlclist.xml.",
        ),
        Target::RageMp => (
            "client_packages/game_resources/dlcpacks",
            "Copy the pack folder to your RageMP server client_packages/game_resources/dlcpacks directory.",
        ),
    };
    let pack_folder = stage.path().join(install).join(&name);
    fs::create_dir_all(&pack_folder)?;
    let order = match target {
        Target::SinglePlayer => order.unwrap_or(100),
        Target::RageMp => 100,
    };
    dlc_archive_with_overlays(
        &source,
        &name,
        &pack_folder.join("dlc.rpf"),
        order,
        &tattoo_names,
        &overlay_metadata,
        assets,
    )?;
    if matches!(target, Target::SinglePlayer) {
        fs::write(
            stage.path().join("dlclist-entry.xml"),
            format!("<Item>dlcpacks:/{name}/</Item>\n"),
        )?;
    }
    fs::write(stage.path().join("INSTALL.txt"), format!("{instruction}\n"))?;
    ensure!(
        !destination.try_exists()?,
        "{} already exists",
        destination.display()
    );
    crate::progress::begin_commit()?;
    crate::project::publish_directory(stage.path(), &destination)?;
    Ok(destination)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rpf::tests::decode;

    #[test]
    fn custom_mask_assets_are_mounted_before_first_person_metadata() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let asset = |filename: &str, version: u32| -> Result<String> {
            let path = tmp.path().join(filename);
            let mut resource = b"RSC7".to_vec();
            for value in [version, 0x0800_0000, 0] {
                resource.extend(value.to_le_bytes());
            }
            let mut encoder = flate2::write::DeflateEncoder::new(resource, Default::default());
            encoder.write_all(&[0; 512])?;
            fs::write(&path, encoder.finish()?)?;
            Ok(path.to_string_lossy().into_owned())
        };
        let model = asset("custom_visor.ydr", 165)?;
        let ytyp = tmp.path().join("author_archetypes.ytyp");
        fs::write(
            &ytyp,
            fps_mask_archetype_fixture("custom_visor", Some("author_texture"))?,
        )?;
        let ytyp = ytyp.to_string_lossy().into_owned();
        let texture = asset("author_texture.ytd", 13)?;
        let mut item = pack::Item {
            gender: "female".into(),
            slot: "p_head".into(),
            model: asset("hat.ydd", 165)?,
            ..Default::default()
        };
        item.set_first_person_mask(Some(pack::FirstPersonMask {
            model: "custom_visor".into(),
            offset: [0.0, -0.02, 0.03],
            custom: Some(pack::FirstPersonMaskAssets {
                drawable: model.clone(),
                archetypes: ytyp.clone(),
                texture: Some(texture.clone()),
            }),
        }))?;
        for (target, base, name) in [
            (Target::SinglePlayer, "mods/update/x64/dlcpacks", "visor_sp"),
            (
                Target::RageMp,
                "client_packages/game_resources/dlcpacks",
                "visor_rage",
            ),
        ] {
            let output = export(
                tmp.path(),
                name,
                std::slice::from_ref(&item),
                target,
                Some(300),
            )?;
            let archive = fs::read(output.join(base).join(name).join("dlc.rpf"))?;
            let files = decode(&archive);
            let expected = if matches!(target, Target::SinglePlayer) {
                300
            } else {
                100
            };
            assert!(
                std::str::from_utf8(files["setup2.xml"].0)?
                    .contains(&format!(r#"<order value="{expected}"/>"#))
            );
            let (rpf, flags) = files[&format!("{CDIMAGES}/{name}_fps_masks.rpf")];
            assert_eq!(flags, None);
            let objects = decode(rpf);
            for (leaf, original, expected_flags) in [
                ("custom_visor.ydr", &model, (0x0800_0000, 0)),
                ("custom_visor.ytyp", &ytyp, (0x0400_0000, 0x2000_0000)),
                ("author_texture.ytd", &texture, (0x0800_0000, 0)),
            ] {
                let (data, flags) = objects[leaf];
                assert_eq!(flags, Some(expected_flags));
                assert_eq!(data, fs::read(original)?);
            }

            let content = roxmltree::Document::parse(std::str::from_utf8(files["content.xml"].0)?)?;
            let mount = format!("dlc_{name}:/%PLATFORM%/models/cdimages/{name}_fps_masks.rpf");
            let ytyp_mount = format!("{mount}/custom_visor.ytyp");
            let fps_mount = format!("dlc_{name}CRC:/common/data/first_person_{name}.meta");
            let data_files = content
                .descendants()
                .find(|node| node.has_tag_name("dataFiles"))
                .unwrap();
            let registrations: Vec<_> = data_files
                .children()
                .filter(|node| node.has_tag_name("Item"))
                .collect();
            let find = |path: &str, kind: &str| {
                registrations
                    .iter()
                    .position(|record| {
                        record
                            .children()
                            .any(|node| node.has_tag_name("filename") && node.text() == Some(path))
                            && record.children().any(|node| {
                                node.has_tag_name("fileType") && node.text() == Some(kind)
                            })
                    })
                    .unwrap()
            };
            let archive_index = find(&mount, "RPF_FILE");
            let archetype_index = find(&ytyp_mount, "DLC_ITYP_REQUEST");
            let fps_index = find(&fps_mount, "PED_FIRST_PERSON_ASSET_DATA");
            assert!(archive_index < archetype_index && archetype_index < fps_index);
            let enabled = content
                .descendants()
                .find(|node| node.has_tag_name("filesToEnable"))
                .unwrap();
            let enabled: Vec<_> = enabled.children().filter_map(|node| node.text()).collect();
            let position = |value: &str| enabled.iter().position(|&path| path == value).unwrap();
            assert!(position(&mount) < position(&ytyp_mount));
            assert!(position(&ytyp_mount) < position(&fps_mount));
            let fps = roxmltree::Document::parse(std::str::from_utf8(
                files[&format!("common/data/first_person_{name}.meta")].0,
            )?)?;
            assert!(fps.descendants().any(
                |node| node.has_tag_name("fpsPropModel") && node.text() == Some("custom_visor")
            ));
            let offset = fps
                .descendants()
                .find(|node| node.has_tag_name("fpsPropModelOffset"))
                .unwrap();
            assert_eq!(offset.attribute("y"), Some("-0.02"));
            assert_eq!(offset.attribute("z"), Some("0.03"));
        }
        fs::write(
            ytyp,
            b"RSC7\x0d\x00\x00\x00\x00\x00\x00\x08\x00\x00\x00\x00",
        )?;
        let err = export(tmp.path(), "invalid", &[item], Target::RageMp, None).unwrap_err();
        assert!(format!("{err:#}").contains("Expected Legacy resource version 2"));
        assert!(!tmp.path().join("invalid").exists());
        Ok(())
    }

    #[test]
    fn replacement_only_archive_has_overlay_mount() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        fs::create_dir(tmp.path().join("stream"))?;
        let leaf = "mp_fm_faov_makeup_000.ytd";
        let mut resource = b"RSC7".to_vec();
        for value in [13u32, 0x0800_0000, 0] {
            resource.extend(value.to_le_bytes());
        }
        let mut encoder = flate2::write::DeflateEncoder::new(resource, Default::default());
        encoder.write_all(&[0; 512])?;
        let resource = encoder.finish()?;
        fs::write(tmp.path().join("stream").join(leaf), &resource)?;
        let output = tmp.path().join("dlc.rpf");
        dlc_archive(tmp.path(), "faces", &output, 100)?;
        let bytes = fs::read(output)?;
        let files = decode(&bytes);
        let nested = decode(files["x64/models/cdimages/faces_ped_mp_overlay_txds.rpf"].0);
        assert_eq!(nested[leaf].0, resource);
        let content = std::str::from_utf8(files["content.xml"].0)?;
        assert!(content.contains("<overlay value=\"true\"/>"));
        assert!(!content.contains("SHOP_PED_APPAREL_META_FILE"));
        Ok(())
    }

    #[test]
    fn dlc_paths_keep_prop_and_component_namespaces() -> Result<()> {
        assert_eq!(
            component_path("mp_f_freemode_01_demo^jbib_000_u.ydd")?,
            ("female", "mp_f_freemode_01_demo/jbib_000_u.ydd".to_owned())
        );
        assert_eq!(
            component_path("mp_m_freemode_01_p_demo^p_head_000.ydd")?,
            (
                "male_p",
                "mp_m_freemode_01_p_demo/p_head_000.ydd".to_owned()
            )
        );
        assert_eq!(
            component_path("mp_m_freemode_01_demo.ymt")?,
            ("male", "mp_m_freemode_01_demo.ymt".to_owned())
        );
        assert_eq!(
            component_path("mp_m_freemode_01_p_demo^jbib_000_u.ydd")?.0,
            "male"
        );
        assert!(component_path("loose.ydd").is_err());
        Ok(())
    }

    #[test]
    #[ignore = "Set VCLOTH_DLC_SAMPLE to a directory of owned Legacy YDD/YTD clothing"]
    fn legacy_clothing_dlc_sample() -> Result<()> {
        let input = PathBuf::from(std::env::var("VCLOTH_DLC_SAMPLE")?);
        let items = pack::scan(&input, "male")?;
        assert!(!items.is_empty());
        let output = tempfile::tempdir()?;
        let artifacts = [
            (Target::SinglePlayer, "mods/update/x64/dlcpacks", "single"),
            (
                Target::RageMp,
                "client_packages/game_resources/dlcpacks",
                "rage",
            ),
        ];
        for (target, path, name) in artifacts {
            let bundle = export(output.path(), name, &items, target, None)?;
            let dlc = fs::read(bundle.join(path).join(name).join("dlc.rpf"))?;
            assert_eq!(&dlc[..4], b"7FPR");
            assert!(dlc.windows(4).filter(|bytes| *bytes == b"7FPR").count() >= 2);
            assert!(
                dlc.windows(b"setup2.xml".len())
                    .any(|bytes| bytes == b"setup2.xml")
            );
            assert_eq!(
                bundle.join("dlclist-entry.xml").exists(),
                matches!(target, Target::SinglePlayer)
            );
        }
        Ok(())
    }
}
