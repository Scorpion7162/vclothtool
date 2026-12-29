// OpenIV Package Format 2.2, base-game freemode replacements only.
// https://github.com/OpenIV-Team/OpenIV-PackageFormat/blob/master/specification/versions/2.2.md
use crate::pack::{self, Item};
use anyhow::{Context, Result, ensure};
use std::{collections::BTreeMap, fs, io::Write, path::Path};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

pub fn export(path: &Path, items: &[Item]) -> Result<()> {
    use std::fmt::Write as _;
    ensure!(!path.exists(), "{} already exists", path.display());
    let parent = std::path::absolute(path)?;
    let dir = parent.parent().context("Missing package directory")?;
    fs::create_dir_all(dir)?;
    // Reuse the replacement allocator so the file names, collision checks and
    // texture order cannot diverge from the FiveM replacement exporter.
    let scratch = tempfile::tempdir_in(dir)?;
    let (base, mut assets) = pack::archive_sources(scratch.path(), "base", false, items)?;
    let mut output = tempfile::NamedTempFile::new_in(dir)?;
    let mut zip = ZipWriter::new(output.as_file_mut());
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    zip.add_directory("content/", options)?;
    let mut archives = BTreeMap::<&str, String>::new();
    for file in fs::read_dir(base.join("stream"))? {
        let file = file?;
        let name = file
            .file_name()
            .into_string()
            .map_err(|_| anyhow::anyhow!("Invalid stream name"))?;
        ensure!(
            assets.insert(name, file.path()).is_none(),
            "Duplicate stream asset"
        );
    }
    for (name, path) in assets {
        crate::progress::checkpoint()?;
        let (ped, asset) = name.split_once('^').context("Missing freemode prefix")?;
        let archive = match ped {
            "mp_m_freemode_01" | "mp_f_freemode_01" => "streamedpeds_mp.rpf",
            "mp_m_freemode_01_p" | "mp_f_freemode_01_p" => "streamedpedprops.rpf",
            _ => anyhow::bail!("Unsupported ped {ped}"),
        };
        ensure!(
            asset
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.')),
            "Invalid replacement name"
        );
        // Use a flat content directory. OpenIV interprets source paths
        // relative to content and destination paths relative to the archive.
        let source = format!("{ped}_{asset}");
        zip.start_file(format!("content/{source}"), options)?;
        crate::progress::copy(fs::File::open(path)?, &mut zip)?;
        writeln!(
            archives.entry(archive).or_default(),
            r#"        <add source="{source}">{ped}\{asset}</add>"#
        )?;
    }
    let mut xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<package version="2.2" id="{}" target="Five">
  <metadata>
    <name>Freemode clothing replacements</name>
    <version><major>1</major><minor>0</minor></version>
    <author><displayName>vClothTool</displayName></author>
    <description><![CDATA[Single-player base game replacements. Install to the mods folder. Updates and DLC may override base assets.]]></description>
  </metadata>
  <colors>
    <headerBackground useBlackTextColor="False">$FF203344</headerBackground>
    <iconBackground>$FF203344</iconBackground>
  </colors>
  <content>
    <archive path="x64v.rpf" createIfNotExist="False" type="RPF7">
"#,
        uuid::Uuid::new_v4().braced()
    );
    // Each archive keeps the ped and asset order of the source BTreeMap.
    for (archive, commands) in archives {
        write!(
            xml,
            r#"      <archive path="models\cdimages\{archive}" createIfNotExist="False" type="RPF7">
{commands}      </archive>
"#
        )?;
    }
    xml.push_str("    </archive>\n  </content>\n</package>\n");
    roxmltree::Document::parse(&xml)?;
    zip.start_file("assembly.xml", options)?;
    zip.write_all(xml.as_bytes())?;
    zip.finish()?.sync_all()?;
    crate::progress::begin_commit()?;
    output.persist_noclobber(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    #[test]
    fn replacement_archives_and_content() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let p = dir.path();
        let names = [
            "mp_m_freemode_01^jbib_002_u.ydd",
            "mp_m_freemode_01^jbib_diff_002_a_uni.ytd",
            "mp_m_freemode_01^jbib_002_u.yld",
            "mp_f_freemode_01_p^p_head_005.ydd",
            "mp_f_freemode_01_p^p_head_diff_005_a.ytd",
        ];
        for (i, name) in names.iter().enumerate() {
            fs::write(p.join(name), [i as u8])?;
        }
        let items = pack::scan(p, "male")?;
        let path = p.join("test & check.oiv");
        assert!(export(&path, &[items[0].clone(), items[0].clone()]).is_err());
        assert!(!path.exists());
        export(&path, &items)?;
        assert!(export(&path, &items).is_err());
        let mut zip = zip::ZipArchive::new(fs::File::open(path)?)?;
        let mut xml = String::new();
        zip.by_name("assembly.xml")?.read_to_string(&mut xml)?;
        let doc = roxmltree::Document::parse(&xml)?;
        let root = doc.root_element();
        assert_eq!(root.attribute("target"), Some("Five"));
        assert_eq!(root.attribute("version"), Some("2.2"));
        uuid::Uuid::parse_str(root.attribute("id").unwrap())?;
        let mut found = vec![];
        for add in doc.descendants().filter(|n| n.has_tag_name("add")) {
            let inner = add.parent().unwrap();
            assert_eq!(inner.parent().unwrap().attribute("path"), Some("x64v.rpf"));
            let name = add.text().unwrap().replace('\\', "^");
            let index = names.iter().position(|&n| n == name).unwrap();
            let archive = if index < 3 {
                r"models\cdimages\streamedpeds_mp.rpf"
            } else {
                r"models\cdimages\streamedpedprops.rpf"
            };
            assert_eq!(inner.attribute("path"), Some(archive));
            let mut file = zip.by_name(&format!("content/{}", add.attribute("source").unwrap()))?;
            assert_eq!(file.compression(), CompressionMethod::Stored);
            let mut bytes = vec![];
            file.read_to_end(&mut bytes)?;
            assert_eq!(bytes, [index as u8]);
            found.push(index);
        }
        assert_eq!(found, [3, 4, 0, 2, 1]);
        Ok(())
    }
}
