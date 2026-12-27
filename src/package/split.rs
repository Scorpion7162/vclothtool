use super::*;
use serde::{Deserialize, Serialize};

pub(super) const INDEX: &str = "vcloth-split-v1.json";
pub(super) const COMPACT_INDEX: &str = "vcloth-split-v2.json";
pub(super) const LIMIT: u64 = 32 << 20;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Split {
    pub name: String,
    pub paired: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub files: BTreeMap<String, u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<Summary>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Summary {
    pub entries: usize,
    pub digest: [u8; 32],
}

pub(super) fn record(digest: &mut Sha256, path: &str, size: u64) {
    digest.update((path.len() as u64).to_le_bytes());
    digest.update(path.as_bytes());
    digest.update(size.to_le_bytes());
}

impl Split {
    pub fn read(zip: &mut ZipArchive<fs::File>) -> Result<Option<Self>> {
        let mut index = None;
        for name in zip.file_names() {
            if name.eq_ignore_ascii_case(INDEX) || name.eq_ignore_ascii_case(COMPACT_INDEX) {
                ensure!(index.is_none(), "Multiple split ZIP indexes");
                index = Some(if name.eq_ignore_ascii_case(INDEX) {
                    INDEX
                } else {
                    COMPACT_INDEX
                });
            }
        }
        let Some(index) = index else {
            if let Ok(mut guide) = zip.by_name("INSTALL.md") {
                let header = crate::publish::split::GUIDE_HEADER.as_bytes();
                let mut prefix = Vec::new();
                guide
                    .by_ref()
                    .take(header.len() as u64)
                    .read_to_end(&mut prefix)?;
                ensure!(
                    prefix != header,
                    "Split resource ZIP has no index. Export it again with this version."
                );
            }
            return Ok(None);
        };
        let limit = if index == INDEX { LIMIT } else { 4096 };
        let mut entry = zip.by_name(index)?;
        ensure!(entry.size() <= limit, "Split index exceeds its size limit");
        let mut data = Vec::new();
        entry.by_ref().take(limit + 1).read_to_end(&mut data)?;
        ensure!(
            data.len() as u64 == entry.size(),
            "Incorrect split index size"
        );
        drop(entry);
        let split: Self = serde_json::from_slice(&data)?;
        ensure!(
            split.summary.is_some() == (index == COMPACT_INDEX),
            "Invalid split index version"
        );
        if let Some(summary) = &split.summary {
            ensure!(
                split.files.is_empty() && summary.entries == zip.len() - 1,
                "Incorrect split ZIP entry count"
            );
        }
        crate::pack::validate_name(&split.name)?;
        let mut members = [BTreeMap::<usize, (bool, bool)>::new(), BTreeMap::new()];
        let mut drawables = BTreeMap::new();
        let mut stream_names = BTreeSet::new();
        let paths: Box<dyn Iterator<Item = &str>> = if split.summary.is_some() {
            Box::new(zip.file_names().filter(|name| *name != COMPACT_INDEX))
        } else {
            Box::new(split.files.keys().map(String::as_str))
        };
        let mut guide = false;
        for path in paths {
            crate::progress::checkpoint()?;
            if path == "INSTALL.md" {
                guide = true;
                continue;
            }
            let (local, modern, shard) = split.route(path)?;
            let flags = members[usize::from(modern)].entry(shard).or_default();
            flags.0 |= local == "fxmanifest.lua";
            if let Some(stream) = local.strip_prefix("stream/") {
                flags.1 = true;
                let leaf = stream.rsplit('/').next().unwrap_or_default();
                if let Some((prefix, slot, index)) = crate::publish::split::drawable_key(leaf) {
                    ensure!(
                        stream_names.insert((modern, leaf.to_ascii_lowercase())),
                        "Conflicting split drawable file {leaf}"
                    );
                    let owner = drawables
                        .entry((modern, prefix, slot, index))
                        .or_insert(shard);
                    ensure!(
                        *owner == shard,
                        "Drawable companions span split resources: {leaf}"
                    );
                }
            }
        }
        ensure!(guide, "Missing split install guide");
        ensure!(
            members.iter().any(|edition| edition.len() > 1),
            "Missing split asset resources"
        );
        for edition in members.iter().take(if split.paired { 2 } else { 1 }) {
            ensure!(edition.contains_key(&0), "Missing main split resource");
            for (expected, (&index, &(manifest, stream))) in edition.iter().enumerate() {
                ensure!(
                    index == expected && manifest && (index == 0 || stream),
                    "Incomplete split resource set"
                );
            }
        }
        ensure!(
            drawables.iter().all(|(&(modern, ..), &shard)| {
                shard != 0 || members[usize::from(modern)].len() == 1
            }),
            "Unexpected drawable in the main split resource"
        );
        Ok(Some(split))
    }

    pub fn index(&self) -> &str {
        if self.summary.is_some() {
            COMPACT_INDEX
        } else {
            INDEX
        }
    }

    pub fn route<'a>(&self, path: &'a str) -> Result<(&'a str, bool, usize)> {
        let (path, modern) = if self.paired {
            if let Some(path) = path.strip_prefix("Legacy/") {
                (path, false)
            } else {
                (
                    path.strip_prefix("Enhanced/")
                        .context("Invalid split edition")?,
                    true,
                )
            }
        } else {
            (path, false)
        };
        let (resource, local) = path
            .split_once('/')
            .context("Missing split resource folder")?;
        ensure!(local.split('/').all(safe_component), "Unsafe split path");
        if resource == self.name {
            return Ok((local, modern, 0));
        }
        let suffix = resource
            .strip_prefix(&self.name)
            .and_then(|tail| tail.strip_prefix("_assets_"))
            .context("Unexpected split resource")?;
        let index: usize = suffix.parse().context("Invalid split resource number")?;
        ensure!(
            index > 0 && suffix == format!("{index:02}"),
            "Invalid split resource number"
        );
        ensure!(
            local == "fxmanifest.lua"
                || (local.starts_with("stream/")
                    && local
                        .rsplit('/')
                        .next()
                        .and_then(crate::publish::split::drawable_key)
                        .is_some()),
            "Unexpected split asset {local}"
        );
        Ok((local, modern, index))
    }
}

#[test]
fn split_import_reads_main_manifest_and_rejects_colliding_shards() -> Result<()> {
    use std::io::Write;
    let root = tempfile::tempdir()?;
    for (compact, collision, altered) in [
        (false, false, false),
        (true, false, false),
        (true, true, false),
        (true, false, true),
    ] {
        let asset = "stream/mp_m_freemode_01_gear^jbib_000_u.ydd";
        let manifest = crate::publish::split::MANIFEST.as_bytes();
        let mut files = BTreeMap::from([
            (
                "INSTALL.md".to_owned(),
                b"Install both resources".as_slice(),
            ),
            (
                "gear/fxmanifest.lua".to_owned(),
                b"fx_version 'cerulean'\ngame 'gta5'\nauthor 'Main author'\n".as_slice(),
            ),
            ("gear_assets_01/fxmanifest.lua".to_owned(), manifest),
            (format!("gear_assets_01/{asset}"), &[42; 64][..]),
        ]);
        if collision {
            files.insert("gear_assets_02/fxmanifest.lua".to_owned(), manifest);
            files.insert(format!("gear_assets_02/{asset}"), &[24; 64]);
        }
        let mut digest = Sha256::new();
        for (path, bytes) in &files {
            record(&mut digest, path, bytes.len() as u64);
        }
        let mut index = Split {
            name: "gear".into(),
            paired: false,
            files: files
                .iter()
                .map(|(path, bytes)| (path.clone(), bytes.len() as u64))
                .collect(),
            summary: None,
        };
        if compact {
            index.files.clear();
            index.summary = Some(Summary {
                entries: files.len(),
                digest: digest.finalize().into(),
            });
        }
        if altered {
            files.insert(format!("gear_assets_01/{asset}"), &[42; 63]);
        }
        let fixture = format!("{compact}-{collision}-{altered}");
        let archive = root.path().join(format!("split-{fixture}.zip"));
        write_zip(&archive, |zip| {
            zip.start_file(index.index(), SimpleFileOptions::default())?;
            zip.write_all(&serde_json::to_vec(&index)?)?;
            for (path, bytes) in files {
                zip.start_file(path, SimpleFileOptions::default())?;
                zip.write_all(bytes)?;
            }
            Ok(())
        })?;
        let destination = root.path().join(format!("import-{fixture}"));
        let imported = import_project(&archive, &destination);
        if collision {
            assert!(
                imported
                    .unwrap_err()
                    .to_string()
                    .contains("Conflicting split drawable")
            );
            assert!(!destination.exists());
        } else if altered {
            assert!(
                imported
                    .unwrap_err()
                    .to_string()
                    .contains("do not match the index")
            );
            assert!(!destination.exists());
        } else {
            let imported = project::open(&imported?)?;
            assert_eq!(imported.details.author, "Main author");
            assert_eq!(imported.items.len(), 1);
        }
    }
    Ok(())
}
