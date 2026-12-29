pub(crate) mod clothing;
mod split;

use crate::project::{self, Project};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

const PROJECT: &str = "project.vcloth";
const ASSETS: &str = "project.vcloth.assets";
const LOOKS: &str = "project.vcloth.outfits";
// 100k models, 28 variations and one physics sidecar each, plus the manifest.
const MAX_ENTRIES: usize = 3_000_001;
const MAX_BYTES: u64 = 16 << 30;

fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

pub(crate) fn safe_component(name: &str) -> bool {
    let device = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !name.is_empty()
        && !name.ends_with(['.', ' '])
        && !name
            .chars()
            .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
        && !matches!(
            device.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !["COM", "LPT"].iter().any(|prefix| {
            device.strip_prefix(prefix).is_some_and(|n| {
                matches!(
                    n,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        })
}

pub(crate) fn write_zip(
    path: &Path,
    write: impl FnOnce(&mut ZipWriter<&mut fs::File>) -> Result<()>,
) -> Result<()> {
    let mut temp = tempfile::NamedTempFile::new_in(parent(path))?;
    let mut zip = ZipWriter::new(temp.as_file_mut());
    write(&mut zip)?;
    zip.finish()?;
    temp.as_file().sync_all()?;
    crate::progress::begin_commit()?;
    temp.persist(path)?;
    Ok(())
}

const ZIP_WINDOW: usize = 48;
const ZIP_PREFETCH_LIMIT: u64 = 1024 * 1024;

fn open_zip_file(source: &Path) -> Result<(fs::File, u64)> {
    let metadata = source.symlink_metadata()?;
    ensure!(
        metadata.is_file(),
        "Expected a regular file at {}",
        source.display()
    );
    let input = fs::File::open(source)?;
    let opened = input.metadata()?;
    ensure!(
        opened.is_file() && opened.len() == metadata.len(),
        "ZIP source changed while opening {}",
        source.display()
    );
    Ok((input, opened.len()))
}

fn prefetch_zip_asset(source: &Path) -> Result<Option<Vec<u8>>> {
    crate::progress::checkpoint()?;
    let (mut input, expected) = open_zip_file(source)?;
    if expected > ZIP_PREFETCH_LIMIT {
        return Ok(None);
    }
    let mut bytes = vec![0; expected as usize];
    input.read_exact(&mut bytes)?;
    ensure!(
        input.read(&mut [0])? == 0,
        "ZIP source changed size during export: {}",
        source.display()
    );
    if let Some(digest) = crate::snapshot::digest(source) {
        let actual: [u8; 32] = Sha256::digest(&bytes).into();
        ensure!(
            actual == digest,
            "ZIP source changed after validation: {}",
            source.display()
        );
    }
    Ok(Some(bytes))
}

fn add_stored<W: io::Write + Seek>(
    zip: &mut ZipWriter<W>,
    name: &str,
    bytes: &[u8],
) -> Result<u64> {
    zip.start_file(
        name,
        SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
    )?;
    io::Write::write_all(zip, bytes)?;
    Ok(bytes.len() as u64)
}

fn add_file<W: io::Write + Seek>(zip: &mut ZipWriter<W>, name: &str, source: &Path) -> Result<u64> {
    if let Some(bytes) = crate::snapshot::get(source) {
        return add_stored(zip, name, &bytes);
    }
    let (input, expected) = open_zip_file(source)?;
    // Streamed GTA assets are already compressed. Compress only text manifests.
    let method = if name == PROJECT || name.ends_with(".lua") || name.ends_with(".meta") {
        zip::CompressionMethod::Deflated
    } else {
        zip::CompressionMethod::Stored
    };
    zip.start_file(
        name,
        SimpleFileOptions::default()
            .compression_method(method)
            .large_file(expected >= u32::MAX as u64),
    )?;
    let written =
        crate::snapshot::copy_checked(source, input.take(expected.saturating_add(1)), zip)?;
    ensure!(
        written == expected,
        "ZIP source changed size during export: {}",
        source.display()
    );
    Ok(written)
}

#[cfg(test)]
pub fn export_project(path: &Path, project: &Project, marked: Option<&[usize]>) -> Result<()> {
    let snapshot = if let Some(indices) = marked {
        project
            .build_selection(&indices.iter().copied().collect())?
            .0
    } else {
        project.clone()
    };
    write_snapshot(path, snapshot, &project::MergeAssets::default(), None)
}

pub(crate) fn write_snapshot(
    path: &Path,
    mut snapshot: Project,
    enhanced: &project::MergeAssets,
    full_project: Option<&Path>,
) -> Result<()> {
    write_zip(path, |zip| {
        snapshot.link_assets = false;
        let mut assets: BTreeMap<String, String> = BTreeMap::new();
        let mut revisions = std::collections::HashMap::<String, usize>::new();
        let mut bytes = 0u64;
        let mut scanned = 0usize;
        snapshot.map_assets(|original| {
            crate::progress::checkpoint()?;
            scanned += 1;
            if scanned % 128 == 1 {
                crate::progress::report(format_args!("Packaging asset {scanned}"));
            }
            let source = original.to_str().context("Invalid asset path")?;
            if let Some(name) = assets.get(source) {
                return Ok(name.into());
            }
            let filename = original
                .file_name()
                .and_then(|n| n.to_str())
                .context("Missing asset filename")?;
            ensure!(safe_component(filename), "Invalid asset name {filename}");
            ensure!(
                assets.len() < MAX_ENTRIES - 1,
                "Project ZIP exceeds the asset limit. Package fewer marked garments."
            );
            let revision = revisions.entry(filename.to_lowercase()).or_default();
            *revision = (*revision).max(assets.len() / 4096);
            let name = format!("{ASSETS}/{revision}/{filename}");
            *revision += 1;
            let size = add_file(zip, &name, original).with_context(|| format!("Asset {source}"))?;
            bytes = bytes.checked_add(size).context("ZIP size overflow")?;
            ensure!(
                bytes <= MAX_BYTES,
                "Project ZIP exceeds 16 GiB. Package fewer marked garments."
            );
            assets.insert(source.to_owned(), name.clone());
            Ok(name.into())
        })?;
        ensure!(
            assets.len() + enhanced.files().len() < MAX_ENTRIES,
            "Too many project ZIP assets"
        );
        for source in enhanced.files() {
            crate::progress::checkpoint()?;
            let leaf = source
                .file_name()
                .and_then(|n| n.to_str())
                .context("Missing Enhanced filename")?;
            ensure!(safe_component(leaf), "Invalid Enhanced asset name {leaf}");
            let size = add_file(zip, &format!("Enhanced/stream/{leaf}"), source)?;
            bytes = bytes.checked_add(size).context("ZIP size overflow")?;
            ensure!(
                bytes <= MAX_BYTES,
                "Project ZIP exceeds 16 GiB. Package fewer marked garments."
            );
        }
        if let Some(project) = full_project {
            let looks = crate::outfit::library::names(project)?;
            ensure!(
                assets.len() + enhanced.files().len() + looks.len() < MAX_ENTRIES,
                "Too many project ZIP entries"
            );
            for name in looks {
                crate::progress::checkpoint()?;
                let file = crate::outfit::library::path(project, &name)?;
                crate::outfit::validate_archive(&file)
                    .with_context(|| format!("Invalid outfit {name}"))?;
                let size = add_file(zip, &format!("{LOOKS}/{name}.voutfit"), &file)?;
                bytes = bytes.checked_add(size).context("ZIP size overflow")?;
                ensure!(bytes <= MAX_BYTES, "Project ZIP exceeds 16 GiB");
            }
        }
        drop(assets);
        drop(revisions);
        let manifest = tempfile::NamedTempFile::new_in(parent(path))?;
        {
            use std::io::Write;
            let mut writer = io::BufWriter::new(manifest.as_file());
            serde_json::to_writer_pretty(&mut writer, &snapshot)?;
            writer.flush()?;
        }
        ensure!(
            manifest.as_file().metadata()?.len() <= MAX_BYTES - bytes,
            "Project ZIP exceeds 16 GiB. Package fewer marked garments."
        );
        add_file(zip, PROJECT, manifest.path())?;
        Ok(())
    })
}

// ZipArchive indexes entries by decoded name. Count the central headers before
// extraction so a repeated name cannot silently replace an earlier entry.
fn verify_entry_count(file: &mut fs::File, offset: u64, expected: usize) -> Result<()> {
    file.seek(SeekFrom::Start(offset))?;
    // The variable-length fields usually fit in the same buffer as the next
    // header. Avoid a separate OS read and seek for every tiny asset.
    let mut directory = io::BufReader::with_capacity(64 * 1024, file);
    for index in 0..expected {
        if index % 1024 == 0 {
            crate::progress::checkpoint()?;
        }
        let mut header = [0u8; 46];
        directory.read_exact(&mut header)?;
        ensure!(
            &header[..4] == b"PK\x01\x02",
            "Invalid ZIP central directory"
        );
        let skip: i64 = [28, 30, 32]
            .into_iter()
            .map(|i| i64::from(u16::from_le_bytes([header[i], header[i + 1]])))
            .sum();
        directory.seek_relative(skip)?;
    }
    let mut signature = [0; 4];
    directory.read_exact(&mut signature)?;
    ensure!(
        matches!(&signature, b"PK\x05\x06" | b"PK\x06\x06"),
        "Duplicate ZIP entry or malformed central directory"
    );
    Ok(())
}

#[cfg(test)]
pub fn import_project(path: &Path, destination: &Path) -> Result<PathBuf> {
    import_archive(path, destination).map(|(path, _)| path)
}

// Return a ZIP prefix, never a filesystem path. Only validated entry components
// below this prefix may be written to the private extraction directory.
struct ResourceRoots {
    legacy: String,
    enhanced: Option<String>,
    bundle: BTreeMap<String, usize>,
}

fn resource_prefix(zip: &ZipArchive<fs::File>) -> Result<Option<ResourceRoots>> {
    let mut roots = BTreeSet::new();
    let mut project = false;
    for (i, name) in zip.file_names().enumerate() {
        if i % 1024 == 0 {
            crate::progress::checkpoint()?;
        }
        project |= name == PROJECT;
        let (parent, leaf) = name.split_at(name.rfind('/').map_or(0, |idx| idx + 1));
        if leaf.eq_ignore_ascii_case("fxmanifest.lua")
            || leaf.eq_ignore_ascii_case("__resource.lua")
        {
            roots.insert(parent);
        }
    }
    ensure!(
        !project || roots.is_empty(),
        "ZIP mixes a project and a FiveM resource. Import them separately."
    );
    if roots.len() < 2 {
        return Ok(roots.first().map(|root| ResourceRoots {
            legacy: root.to_string(),
            enhanced: None,
            bundle: BTreeMap::new(),
        }));
    }
    for root in &roots {
        if let Some(name) = root
            .strip_prefix("Legacy/")
            .and_then(|tail| tail.strip_suffix('/'))
            && !name.is_empty()
            && !name.contains('/')
        {
            let enhanced = format!("Enhanced/{name}/");
            if roots.contains(enhanced.as_str()) {
                ensure!(
                    roots.len() == 2,
                    "Import a paired Legacy and Enhanced build separately from other resources."
                );
                return Ok(Some(ResourceRoots {
                    legacy: root.to_string(),
                    enhanced: Some(enhanced),
                    bundle: BTreeMap::new(),
                }));
            }
        }
    }
    ensure!(
        !roots
            .iter()
            .any(|root| root.starts_with("Enhanced/") || root.starts_with("Legacy/")),
        "Expected a matching Legacy and Enhanced resource pair."
    );
    let bundle = roots
        .into_iter()
        .enumerate()
        .map(|(i, name)| (name.to_owned(), i))
        .collect();
    Ok(Some(ResourceRoots {
        legacy: String::new(),
        enhanced: None,
        bundle,
    }))
}

#[cfg(test)]
pub fn import_archive(path: &Path, destination: &Path) -> Result<(PathBuf, Vec<String>)> {
    import_archive_as(path, destination, "male")
}

pub fn import_archive_as(
    path: &Path,
    destination: &Path,
    gender: &str,
) -> Result<(PathBuf, Vec<String>)> {
    ensure!(
        destination
            .symlink_metadata()
            .is_err_and(|err| err.kind() == io::ErrorKind::NotFound),
        "Choose a new project directory"
    );
    let (stage, contents) = extract_archive(path, destination, gender, 0, 0)?;
    let project = match contents {
        Contents::Editable(project, warnings) => {
            return Ok((project::save_import(project, destination)?, warnings));
        }
        Contents::Resource => None,
        Contents::Project(p) => Some(p),
    };
    let extracted = stage.path().join("extracted");
    if project.is_none() {
        let enhanced = stage.path().join("counterparts");
        if enhanced.is_dir() {
            return project::from_paired_resource(&extracted, destination, Some(&enhanced));
        }
        return project::from_resource(&extracted, destination);
    }
    drop(project);
    ensure!(
        destination
            .symlink_metadata()
            .is_err_and(|err| err.kind() == io::ErrorKind::NotFound),
        "Choose a new project directory"
    );
    crate::progress::begin_commit()?;
    project::publish_directory(&extracted, destination)?;
    Ok((destination.join(PROJECT), Vec::new()))
}

// Durty resolves files by basename. Use generated directories for each
// asset so archive paths never select a destination or overwrite a duplicate.
fn durty_asset(ext: &str) -> bool {
    matches!(ext, "ydd" | "ytd" | "yld" | "png" | "dds" | "ydr" | "ytyp")
}

#[test]
fn durty_dump_scope_and_size() -> Result<()> {
    let save = "pack/main.dctproj";
    assert!(durty_dump(save, "pack/data/TATTOOS_DUMP.JSON", 32 << 20)?);
    assert!(durty_dump(save, "pack/tattoos_dump.json", 1)?);
    assert!(!durty_dump(save, "pack/old/tattoos_dump.json", 1)?);
    assert!(!durty_dump(save, "packmore/tattoos_dump.json", 1)?);
    assert!(durty_dump(save, "pack/tattoos_dump.json", (32 << 20) + 1).is_err());
    Ok(())
}

fn durty_location(save: &str) -> (&str, bool) {
    let (dir, leaf) = save.rsplit_once('/').unwrap_or(("", save));
    let (parent, last) = dir.rsplit_once('/').unwrap_or(("", dir));
    let dated = last.eq_ignore_ascii_case("backups") && crate::dct::dated_save(Path::new(leaf));
    let root = if dated { parent } else { dir };
    (
        if root.is_empty() {
            ""
        } else {
            &save[..root.len() + 1]
        },
        dated,
    )
}

fn durty_dump(save: &str, name: &str, size: u64) -> Result<bool> {
    let (prefix, _) = durty_location(save);
    let Some(local) = name.strip_prefix(prefix) else {
        return Ok(false);
    };
    if !local.eq_ignore_ascii_case("tattoos_dump.json")
        && !local.eq_ignore_ascii_case("data/tattoos_dump.json")
    {
        return Ok(false);
    }
    ensure!(size <= 32 * 1024 * 1024, "Durty tattoo dump exceeds 32 MiB");
    Ok(true)
}

fn dump_target(root: &Path) -> Result<PathBuf> {
    let dest = root.join("tattoos_dump.json");
    ensure!(
        !dest.try_exists()?,
        "Multiple tattoo dumps for the same Durty project"
    );
    Ok(dest)
}

pub(crate) fn unpack_durty(path: &Path, scratch: &Path, inspect: bool) -> Result<PathBuf> {
    let mut file = fs::File::open(path)?;
    let mut zip=ZipArchive::new(file.try_clone()?).context("Expected a ZIP containing a v5 .dctproj and its assets. For other Durty formats, open the original project in Durty and select its .dctproj.")?;
    ensure!(zip.len() <= MAX_ENTRIES, "Too many archive entries");
    verify_entry_count(&mut file, zip.central_directory_start(), zip.len())?;
    let mut save = None;
    let Some(NativeSave::Durty(manifest)) = NativeSave::detect(zip.file_names())? else {
        anyhow::bail!(
            "No .dctproj in this archive. Select a version 5 project with its clothing files."
        );
    };
    let mut total = 0u64;
    for index in 0..zip.len() {
        crate::progress::checkpoint()?;
        let mut entry = zip.by_index(index)?;
        let name = std::str::from_utf8(entry.name_raw())?.replace('\\', "/");
        let relative = name.strip_suffix('/').unwrap_or(&name);
        ensure!(
            relative.split('/').all(safe_component) && !entry.is_symlink(),
            "Unsafe archive entry"
        );
        if entry.is_dir() {
            continue;
        }
        let leaf = relative.rsplit('/').next().unwrap();
        let ext = leaf
            .rsplit_once('.')
            .map(|(_, ext)| ext.to_ascii_lowercase())
            .unwrap_or_default();
        let project = ext == "dctproj";
        let dump = !inspect && durty_dump(&manifest, relative, entry.size())?;
        if project && relative != manifest {
            continue;
        }
        if !project && !dump && (inspect || !durty_asset(&ext)) {
            continue;
        }
        if project {
            ensure!(
                save.is_none(),
                "Multiple Durty projects in archive. Import one project at a time."
            );
            ensure!(
                entry.size() <= 256 * 1024 * 1024,
                "Durty project exceeds 256 MiB"
            );
        }
        let size = entry.size();
        ensure!(
            size <= MAX_BYTES - total,
            "Durty archive exceeds extraction limit"
        );
        total += size;
        let dest = if dump {
            dump_target(scratch)?
        } else {
            let dir = scratch.join(format!("file_{index}"));
            fs::create_dir(&dir)?;
            dir.join(leaf)
        };
        let mut out = fs::File::create_new(&dest)?;
        ensure!(
            io::copy(&mut entry.by_ref().take(size + 1), &mut out)
                .with_context(|| extraction_error(&name))?
                == size,
            "Incorrect archive entry size for {name}"
        );
        if project {
            save = Some(dest);
        }
    }
    save.context("No .dctproj in this archive. Select a version 5 project with its clothing files.")
}

enum Contents {
    Project(Project),
    Resource,
    Editable(Project, Vec<String>),
}

// Never scan UUID-named project assets as loose garments. Their category,
// gender, variation order and behavior are recorded in the save.
enum NativeSave {
    Grzy(String),
    Durty(String),
}
impl NativeSave {
    fn detect<'a>(files: impl Iterator<Item = &'a str>) -> Result<Option<Self>> {
        let (mut grzy, mut primary, mut backup) = (None, None, None);
        let mut root: Option<String> = None;
        let mut latest: Option<String> = None;
        for name in files {
            if !name.rsplit_once('.').is_some_and(|(_, ext)| {
                ext.eq_ignore_ascii_case("json") || ext.eq_ignore_ascii_case("dctproj")
            }) {
                continue;
            }
            let name = name.replace('\\', "/");
            let leaf = name.rsplit('/').next().unwrap_or("");
            let slot = if leaf.eq_ignore_ascii_case("autosave.json")
                || leaf.eq_ignore_ascii_case("autosave.external.json")
            {
                &mut grzy
            } else if leaf.eq_ignore_ascii_case("lastautobackup.dctproj") {
                &mut backup
            } else if leaf
                .rsplit_once('.')
                .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("dctproj"))
            {
                let (prefix, dated) = durty_location(&name);
                ensure!(
                    root.get_or_insert_with(|| prefix.to_owned()) == prefix,
                    "Multiple Durty project folders in ZIP. Choose one project."
                );
                if dated {
                    if latest
                        .as_ref()
                        .is_none_or(|old| name.to_ascii_lowercase() > old.to_ascii_lowercase())
                    {
                        latest = Some(name);
                    }
                    continue;
                }
                &mut primary
            } else {
                continue;
            };
            ensure!(
                slot.replace(name.to_owned()).is_none(),
                "Multiple project saves in ZIP. Choose one project."
            );
        }
        if primary.is_none()
            && let (Some(auto), Some(dated)) = (&backup, &latest)
        {
            ensure!(
                durty_location(auto).0 == durty_location(dated).0,
                "Multiple Durty project folders in ZIP. Choose one project."
            );
        }
        let durty = primary.or(backup).or(latest);
        ensure!(
            grzy.is_none() || durty.is_none(),
            "Separate grzy and Durty projects into different archives."
        );
        Ok(grzy.map(Self::Grzy).or_else(|| durty.map(Self::Durty)))
    }

    fn includes(&self, name: &str, size: u64) -> Result<bool> {
        let save = match self {
            Self::Grzy(s) | Self::Durty(s) => s,
        };
        if name == save {
            ensure!(size <= 256 * 1024 * 1024, "Project save exceeds 256 MiB");
            return Ok(true);
        }
        let ext = name
            .rsplit_once('.')
            .map_or("", |(_, ext)| ext)
            .to_ascii_lowercase();
        if let Self::Grzy(save) = self {
            if let Some((prefix, _)) = save.rsplit_once('/')
                && !name
                    .strip_prefix(prefix)
                    .is_some_and(|tail| tail.starts_with('/'))
            {
                return Ok(false);
            }
            return Ok(matches!(
                ext.as_str(),
                "ydd" | "ytd" | "yld" | "png" | "jpg" | "jpeg" | "dds"
            ));
        }
        Ok(durty_asset(&ext))
    }

    fn read(self, root: &Path, scratch: &Path) -> Result<Contents> {
        match self {
            Self::Grzy(name) => {
                let source = root.join(name);
                let project = crate::grzy::read_selected(
                    &source,
                    parent(&source),
                    scratch,
                    false,
                    None,
                    false,
                )?;
                Ok(Contents::Editable(project, Vec::new()))
            }
            Self::Durty(name) => {
                let (project, matched, report) = crate::dct::read_for_import(
                    &root.join(name),
                    root,
                    scratch,
                    false,
                    false,
                    false,
                    None,
                )?;
                ensure!(
                    matched == 0,
                    "{matched} files require original filename matching. Verify the archive and use the Durty importer with allow_original_names enabled."
                );
                Ok(Contents::Editable(project, report.warnings))
            }
        }
    }
}

#[test]
fn native_history_precedence_and_dump_scope() -> Result<()> {
    let dated = "pack/backups/backup_2026-12-19_15-40-46.dctproj";
    let old = "pack/backups/backup_2026-12-19_14-12-51.dctproj";
    let auto = "pack/lastautobackup.dctproj";
    let primary = "pack/main.dctproj";
    for (files, expected) in [
        (vec![dated, old], dated),
        (vec![old, dated], dated),
        (vec![dated, auto], auto),
        (vec![auto, primary, dated], primary),
        (vec![primary, "pack/save/lastautobackup.dctproj"], primary),
    ] {
        assert!(
            matches!(NativeSave::detect(files.into_iter())?,Some(NativeSave::Durty(save)) if save==expected)
        );
    }
    assert!(NativeSave::detect([dated, "other/main.dctproj"].into_iter()).is_err());
    assert!(durty_dump(dated, "pack/data/tattoos_dump.json", 1)?);
    assert!(!durty_dump(dated, "pack/backups/tattoos_dump.json", 1)?);
    Ok(())
}

#[test]
fn native_zip_detection_rejects_multiple_sources() -> Result<()> {
    for pair in [
        ["a/autosave.json", "b/autosave.json"],
        ["a.dctproj", "b.dctproj"],
        ["autosave.json", "a.dctproj"],
    ] {
        assert!(NativeSave::detect(pair.into_iter()).is_err());
    }
    let save = NativeSave::detect(["a/autosave.json"].into_iter())?.unwrap();
    assert!(save.includes("a/project_assets/m.png", 3)?);
    assert!(!save.includes("ab/m.png", 3)?);
    assert!(!save.includes("a/script.lua", 3)?);
    assert!(save.includes("a/autosave.json", 300 << 20).is_err());
    Ok(())
}

fn extraction_error(name: &str) -> String {
    format!("Cannot extract {name}. Check free space and try a fresh copy of the archive")
}

fn read_zip(file: &fs::File, source: Option<&Path>) -> Result<ZipArchive<fs::File>> {
    ZipArchive::new(file.try_clone()?).with_context(|| {
        let name = source
            .and_then(Path::file_name)
            .unwrap_or_else(|| std::ffi::OsStr::new("the inner ZIP"))
            .to_string_lossy();
        format!("Cannot read {name}. Download the ZIP again or create a new one")
    })
}

fn extract_archive(
    path: &Path,
    destination: &Path,
    gender: &str,
    outer_bytes: u64,
    outer_entries: usize,
) -> Result<(project::ImportStage, Contents)> {
    let mut file = fs::File::open(path)?;
    let mut zip = read_zip(&file, (outer_entries == 0).then_some(path))?;
    ensure!(zip.len() <= MAX_ENTRIES, "Too many ZIP entries");
    verify_entry_count(&mut file, zip.central_directory_start(), zip.len())?;
    ensure!(
        zip.len() <= MAX_ENTRIES - outer_entries,
        "Too many combined ZIP entries"
    );
    let split = split::Split::read(&mut zip)?;
    let resource = if let Some(split) = &split {
        Some(ResourceRoots {
            legacy: String::new(),
            enhanced: split.paired.then(String::new),
            bundle: BTreeMap::new(),
        })
    } else {
        resource_prefix(&zip)?
    };
    let mut split_entries = 0;
    let mut split_digest = Sha256::new();
    let mut split_paths = BTreeSet::new();
    let loose = resource.is_none() && !zip.file_names().any(|n| n == PROJECT);
    let native = NativeSave::detect(zip.file_names())?;
    ensure!(
        native.is_none() || loose,
        "Separate editable project saves from exported resources."
    );
    let mut wrapper = false;
    if loose {
        let mut files = 0usize;
        for name in zip.file_names().filter(|n| !n.ends_with('/')) {
            files += 1;
            let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext);
            wrapper |= ext.eq_ignore_ascii_case("zip");
            ensure!(
                !["vcloth", "dctexport", "dctpackage"]
                    .iter()
                    .any(|e| ext.eq_ignore_ascii_case(e)),
                "Open the original project or use the Durty importer for this archive."
            );
        }
        ensure!(
            !wrapper || (outer_entries == 0 && files == 1),
            "Choose one inner ZIP without other files. Only one wrapper level is supported."
        );
    }
    let paired = resource.as_ref().is_some_and(|r| r.enhanced.is_some());
    let mut paired_paths = BTreeMap::<String, u8>::new();
    if resource.is_some() {
        crate::pack::validate_name(
            destination
                .file_name()
                .and_then(|n| n.to_str())
                .context("Missing project name")?,
        )?;
    }
    let stage = project::ImportStage::archive(destination)?;
    let extracted = stage.path().join("extracted");
    fs::create_dir(&extracted)?;
    let mut names = BTreeSet::new();
    let mut assets = BTreeMap::new();
    let mut enhanced_names = BTreeSet::new();
    let mut bytes = outer_bytes;
    let entries = zip.len();
    let mut rpf_entries = MAX_ENTRIES - outer_entries - entries;
    for index in 0..zip.len() {
        crate::progress::checkpoint()?;
        if index % 64 == 0 {
            crate::progress::report(format_args!(
                "Extracting file {} of {}",
                index + 1,
                zip.len()
            ));
        }
        let mut file = zip.by_index(index)?;
        let name = std::str::from_utf8(file.name_raw())
            .context("Invalid ZIP entry name")?
            .to_owned();
        ensure!(
            names.insert(name.to_lowercase()),
            "Duplicate ZIP entry {name}"
        );
        ensure!(
            !file.is_symlink()
                && file
                    .unix_mode()
                    .is_none_or(|mode| matches!(mode & 0o170000, 0 | 0o100000 | 0o040000)),
            "Invalid ZIP entry type {name}"
        );
        let is_directory = file.is_dir();
        let relative = name.strip_suffix('/').unwrap_or(&name);
        let parts: Vec<_> = relative.split('/').collect();
        ensure!(
            parts.iter().all(|part| safe_component(part)),
            "Unsafe ZIP path {name}"
        );
        if is_directory {
            ensure!(file.size() == 0, "ZIP directory contains data");
        }
        bytes = bytes
            .checked_add(file.size())
            .context("ZIP size overflow")?;
        ensure!(
            bytes <= MAX_BYTES,
            "Project ZIP exceeds the extraction size limit"
        );
        if let Some(split) = &split {
            ensure!(!is_directory, "Unexpected split ZIP directory entry {name}");
            if name == split.index() {
                continue;
            }
            if split.summary.is_some() {
                split::record(&mut split_digest, &name, file.size());
            } else {
                ensure!(
                    split.files.get(&name) == Some(&file.size()),
                    "Unexpected or changed split ZIP entry {name}"
                );
            }
            split_entries += 1;
            if name == "INSTALL.md" {
                continue;
            }
        }
        let target = if loose {
            if is_directory {
                continue;
            }
            if let Some(save) = &native {
                if let NativeSave::Durty(manifest) = save
                    && durty_dump(manifest, relative, file.size())?
                {
                    dump_target(&extracted)?
                } else if !save.includes(relative, file.size())? {
                    continue;
                } else {
                    extracted.join(relative)
                }
            } else if wrapper {
                stage.path().join("payload.zip")
            } else {
                let ext = relative.rsplit_once('.').map_or("", |(_, ext)| ext);
                let overlay = (ext.eq_ignore_ascii_case("png") || ext.eq_ignore_ascii_case("dds"))
                    && relative
                        .rsplit('/')
                        .next()
                        .is_some_and(|name| name.to_ascii_lowercase().starts_with("mp_fm_faov_"));
                if !overlay
                    && !["ydd", "ytd", "yld", "rpf"]
                        .iter()
                        .any(|e| ext.eq_ignore_ascii_case(e))
                {
                    continue;
                }
                extracted.join(relative)
            }
        } else if let Some(roots) = &resource {
            if is_directory {
                continue;
            }
            let mut member = None;
            let (local, modern) = if let Some(split) = &split {
                let (local, modern, shard) = split.route(relative)?;
                if shard != 0 && local == "fxmanifest.lua" {
                    let expected = crate::publish::split::MANIFEST.as_bytes();
                    let mut data = Vec::new();
                    file.by_ref()
                        .take(expected.len() as u64 + 1)
                        .read_to_end(&mut data)?;
                    ensure!(data == expected, "Invalid split asset manifest {name}");
                    continue;
                }
                ensure!(
                    split_paths.insert((modern, local.to_lowercase())),
                    "Conflicting split resource path {local}"
                );
                (local, modern)
            } else if !roots.bundle.is_empty() {
                // Match the closest registered ancestor, including nested resources.
                let Some((prefix, index)) = relative
                    .rmatch_indices('/')
                    .map(|(pos, _)| &relative[..=pos])
                    .chain(std::iter::once(""))
                    .find_map(|prefix| roots.bundle.get(prefix).map(|i| (prefix, *i)))
                else {
                    continue;
                };
                member = Some(index);
                (&relative[prefix.len()..], false)
            } else if let Some(local) = relative.strip_prefix(&roots.legacy) {
                (local, false)
            } else if let Some(local) = roots
                .enhanced
                .as_ref()
                .and_then(|prefix| relative.strip_prefix(prefix))
            {
                (local, true)
            } else {
                continue;
            };
            let lower = local.to_ascii_lowercase();
            if paired {
                let counterpart = crate::pack::paired_asset(&lower);
                if counterpart {
                    *paired_paths.entry(lower.clone()).or_default() |= if modern { 2 } else { 1 };
                } else if modern {
                    continue;
                }
            }
            // Read the static manifest and clothing data only. Lua scripts, DLLs
            // and other unrelated resource files never enter the editable project.
            if crate::tattoo::archive_metadata(&lower) {
                ensure!(file.size() <= 32 << 20, "Tattoo metadata exceeds 32 MiB");
            } else if !matches!(lower.as_str(), "fxmanifest.lua" | "__resource.lua")
                && !matches!(
                    lower.rsplit_once('.').map(|(_, ext)| ext),
                    Some("ydd" | "ytd" | "yld" | "rpf" | "ymt" | "meta" | "xml" | "ydr" | "ytyp")
                )
            {
                continue;
            }
            if let Some(index) = member {
                extracted.join(index.to_string()).join(local)
            } else if modern {
                stage.path().join("counterparts").join(local)
            } else {
                extracted.join(local)
            }
        } else {
            let revision = |s: &str| s.parse::<u64>().is_ok_and(|n| n.to_string() == s);
            ensure!(
                match (parts.as_slice(), is_directory) {
                    ([PROJECT], false)
                    | ([ASSETS], true)
                    | ([LOOKS], true)
                    | (["Enhanced"], true)
                    | (["Enhanced", "stream"], true) => true,
                    (["Enhanced", "stream", leaf], false) => {
                        let key = leaf.to_ascii_lowercase();
                        crate::pack::paired_asset(&key) && enhanced_names.insert(key)
                    }
                    ([LOOKS, leaf], false) => leaf.strip_suffix(".voutfit").is_some_and(|stem| {
                        crate::outfit::library::path(&extracted.join(PROJECT), stem).is_ok()
                    }),
                    ([ASSETS, number], true) | ([ASSETS, number, _], false) => revision(number),
                    _ => false,
                },
                "Unexpected project ZIP entry {name}"
            );
            if !is_directory && relative != PROJECT && parts[0] == ASSETS {
                assets.insert(PathBuf::from_iter(parts.iter().copied()), false);
            }
            extracted.join(relative)
        };
        if is_directory {
            fs::create_dir_all(target)?;
        } else {
            fs::create_dir_all(parent(&target))?;
            let mut output = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target)?;
            let size = file.size();
            ensure!(
                io::copy(&mut file.by_ref().take(size + 1), &mut output)
                    .with_context(|| extraction_error(&name))?
                    == size,
                "Incorrect ZIP entry size for {name}"
            );
            if target
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("rpf"))
                && native.is_none()
                && (loose || resource.is_some())
            {
                drop(output);
                let payload = stage.path().join("payload.rpf");
                fs::rename(&target, &payload)?;
                let mut budget = clothing::Budget {
                    bytes: MAX_BYTES - bytes,
                    entries: rpf_entries,
                };
                budget
                    .extract(&payload, &target, 0)
                    .with_context(|| format!("Reading {name}"))?;
                fs::remove_file(payload)?;
                bytes = MAX_BYTES - budget.bytes;
                rpf_entries = budget.entries;
                continue;
            }
            if !loose && resource.is_none() {
                output.sync_all()?;
                if parts[0] == LOOKS {
                    drop(output);
                    crate::outfit::validate_archive(&target)
                        .with_context(|| format!("Invalid outfit {relative}"))?;
                }
            }
        }
    }
    if let Some(split) = &split {
        if let Some(summary) = &split.summary {
            let digest: [u8; 32] = split_digest.finalize().into();
            ensure!(
                split_entries == summary.entries && digest == summary.digest,
                "Split ZIP entries do not match the index"
            );
        } else {
            ensure!(
                split_entries == split.files.len(),
                "Missing split ZIP entries"
            );
        }
    }
    drop(zip);
    drop(names);
    drop(split_paths);
    drop(split);
    // Keep the receipt locked until the import no longer needs this extraction.
    stage.reclaim(stage.path());
    if wrapper {
        return extract_archive(
            &stage.path().join("payload.zip"),
            destination,
            gender,
            bytes,
            entries,
        );
    }
    if let Some(save) = native {
        let contents = save.read(&extracted, stage.path())?;
        return Ok((stage, contents));
    }
    if loose {
        // Keep converted overlays under the archive stage until save_import
        // has copied them into the managed project, including wrapped ZIPs.
        let generated = stage.path().join("overlays");
        fs::create_dir(&generated)?;
        let mut makeup = Default::default();
        let (items, warnings) = crate::pack::scan_with_artwork(
            &[extracted],
            gender,
            None,
            Some((&mut makeup, Some(&generated))),
        )?;
        stage.reclaim(stage.path());
        let female = if items.is_empty() {
            gender == "female"
        } else {
            items.iter().all(|i| i.gender == "female")
        };
        return Ok((
            stage,
            Contents::Editable(
                Project {
                    items,
                    makeup,
                    addon: true,
                    female,
                    ..Default::default()
                },
                warnings,
            ),
        ));
    }
    if paired {
        ensure!(
            !paired_paths.is_empty(),
            "No paired clothing assets in ZIP."
        );
        for (name, editions) in paired_paths {
            ensure!(
                editions == 3,
                "Missing {} counterpart for {name}",
                if editions == 1 { "Enhanced" } else { "Legacy" }
            );
        }
    }
    if let Some(roots) = &resource
        && !roots.bundle.is_empty()
    {
        let mut combined: Option<Project> = None;
        let mut merge_state: Option<crate::project::MergeState> = None;
        let mut warnings = Vec::new();
        for (prefix, index) in &roots.bundle {
            crate::progress::checkpoint()?;
            let label = if prefix.is_empty() {
                "archive root"
            } else {
                prefix.trim_end_matches('/')
            };
            crate::progress::report(format_args!("Reading resource {label}"));
            let folder = extracted.join(index.to_string());
            let scratch = stage.path().join(format!("scratch-{index}"));
            fs::create_dir(&scratch)?;
            let (project, notes) = read_resource(&folder, &scratch, gender)
                .with_context(|| format!("Cannot import resource {label}"))?;
            warnings.extend(notes.into_iter().map(|w| format!("{label}: {w}")));
            combined = Some(match combined {
                None => {
                    merge_state = Some(crate::project::MergeState::new(&project));
                    project
                }
                Some(current) => {
                    let state = merge_state
                        .as_mut()
                        .expect("merge_state initialized with combined");
                    current
                        .merge_bundle_next(project, state)
                        .with_context(|| format!("Cannot merge resource {label}"))?
                }
            });
        }
        let combined = combined.context("No resources")?;
        crate::pack::conditional_switches(&combined.items)?;
        return Ok((stage, Contents::Editable(combined, warnings)));
    }
    if resource.is_some() {
        crate::progress::checkpoint()?;
        return Ok((stage, Contents::Resource));
    }
    let root = std::path::absolute(&extracted)?;
    let mut project = project::open(&root.join(PROJECT))?;
    for slot in project.makeup.keys() {
        enhanced_names.remove(slot);
    }
    for stem in crate::tattoo::asset_names(&project.tattoos)? {
        enhanced_names.remove(&format!("{stem}.ytd"));
    }
    // Every reference must name a packaged asset. Multiple references may
    // share a file. Reject unreferenced payloads before publishing the folder.
    project.map_assets(|source| {
        crate::progress::checkpoint()?;
        let relative = source.strip_prefix(&root)?;
        if !enhanced_names.is_empty()
            && let Some(leaf) = relative.file_name().and_then(|n| n.to_str())
        {
            enhanced_names.remove(&leaf.to_ascii_lowercase());
        }
        *assets
            .get_mut(relative)
            .context("Project references an unpackaged asset")? = true;
        Ok(source.to_owned())
    })?;
    ensure!(
        enhanced_names.is_empty() && assets.values().all(|used| *used),
        "Project ZIP contains unreferenced assets"
    );
    Ok((stage, Contents::Project(project)))
}

/// Hold extracted assets until the caller has staged the combined project.
pub(crate) type MergeScratch = (tempfile::TempDir, Option<tempfile::NamedTempFile>);

pub fn merge_source(
    path: &Path,
    destination: &Path,
) -> Result<(Project, Vec<String>, Option<MergeScratch>)> {
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
    {
        return Ok((project::open(path)?, Vec::new(), None));
    }
    let (stage, contents) = extract_archive(path, destination, "male", 0, 0)?;
    let project = match contents {
        Contents::Editable(project, warnings) => {
            return Ok((project, warnings, Some(stage.into_scratch())));
        }
        Contents::Resource => None,
        Contents::Project(p) => Some(p),
    };
    if let Some(project) = project {
        let paired = stage.path().join("extracted/Enhanced");
        if paired.is_dir() {
            fs::rename(paired, stage.path().join("counterparts"))?;
        }
        return Ok((project, Vec::new(), Some(stage.into_scratch())));
    }
    let (project, warnings) = read_resource(&stage.path().join("extracted"), stage.path(), "male")?;
    Ok((project, warnings, Some(stage.into_scratch())))
}

fn read_resource(folder: &Path, scratch: &Path, gender: &str) -> Result<(Project, Vec<String>)> {
    let source = folder.canonicalize()?;
    crate::pack::read_manifest(&source)?;
    ensure!(
        source.join("stream").is_dir(),
        "Choose a clothing resource with a stream folder."
    );
    let mut makeup = Default::default();
    let mut tattoos = crate::tattoo::Recovered::default();
    let (items, mut warnings) = crate::pack::scan_with_artwork(
        std::slice::from_ref(&source),
        gender,
        Some((scratch, &mut tattoos)),
        Some((&mut makeup, None)),
    )?;
    let mut project = Project {
        items,
        tattoos: tattoos.designs,
        tattoo_outputs: tattoos.outputs,
        tattoos_dump: tattoos.dump,
        makeup,
        addon: true,
        ..Default::default()
    };
    project.recover_resource_settings(&source, None, &mut warnings);
    Ok((project, warnings))
}

#[cfg(test)]
pub fn export_resource(path: &Path, name: &str, project: &Project, inspector: bool) -> Result<()> {
    export_resource_zip(path, name, project, inspector, None)
}

pub fn export_resource_zip(
    path: &Path,
    name: &str,
    project: &Project,
    inspector: bool,
    enhanced: Option<&Path>,
) -> Result<()> {
    export_resource_zip_with_layout(path, name, project, inspector, enhanced, false)
}

pub(crate) fn export_resource_zip_with_layout(
    path: &Path,
    name: &str,
    project: &Project,
    inspector: bool,
    enhanced: Option<&Path>,
    split_collections: bool,
) -> Result<()> {
    ensure!(
        !split_collections || enhanced.is_none(),
        "Collection-split ZIP import does not support paired Legacy and Enhanced resources"
    );
    let stage = tempfile::tempdir_in(parent(path))?;
    let sources = std::cell::RefCell::default();
    let scratch = tempfile::tempdir()?;
    let resource = if !split_collections
        && enhanced.is_none()
        && project.resource_size_cap_bytes.is_none()
        && !project.category_folders
        && !project.group_folders
        && project.tattoos.is_empty()
        && project.makeup.is_empty()
        && project.addon
    {
        let (build, _) = project.fivem_build(scratch.path())?;
        crate::pack::export_with_inspector(
            stage.path(),
            name,
            true,
            &build.items,
            inspector,
            crate::pack::Layout {
                archive: Some(&sources),
                ..build.layout()
            },
        )?
    } else if split_collections {
        crate::publish::stage_collections(stage.path(), name, project, inspector, enhanced, false)?
    } else {
        crate::publish::export_editions(stage.path(), name, project, inspector, enhanced)?
    };
    let split_parent = |edition: &str| {
        resource
            .join(edition)
            .join(format!("{name}_assets_01"))
            .is_dir()
    };
    let mut split = (project.resource_size_cap_bytes.is_some()
        && if enhanced.is_some() {
            split_parent("Legacy") || split_parent("Enhanced")
        } else {
            split_parent("")
        })
    .then(|| split::Split {
        name: name.to_owned(),
        paired: enhanced.is_some(),
        files: BTreeMap::new(),
        summary: None,
    });
    // Resource archives are sequential. Buffer the central directory and
    // entry headers instead of seeking back to patch each small file.
    let mut temp = tempfile::NamedTempFile::new_in(parent(path))?;
    {
        let _t = crate::profile::span("zip.write");
        let mut writer = io::BufWriter::with_capacity(1024 * 1024, temp.as_file_mut());
        let mut archive = ZipWriter::new_stream(&mut writer);
        let zip = &mut archive;
        let mut digest = Sha256::new();
        let mut entries = 0;
        let mut files = BTreeMap::new();
        for entry in walkdir::WalkDir::new(&resource) {
            let entry = entry?;
            if entry.file_type().is_dir() {
                continue;
            }
            files.insert(
                entry.path().strip_prefix(&resource)?.to_owned(),
                (entry.into_path(), false),
            );
        }
        for (leaf, path) in sources.into_inner() {
            ensure!(
                files
                    .insert(Path::new("stream").join(leaf), (path, true))
                    .is_none(),
                "Duplicate ZIP asset"
            );
        }
        // Only original stream assets are eligible. Generated metadata and
        // split layouts retain their normal writer. Up to 48 MiB of fresh bytes.
        use rayon::prelude::*;
        let mut files = files.into_iter();
        let mut pool = None;
        loop {
            let mut batch = files
                .by_ref()
                .take(ZIP_WINDOW)
                .map(|(relative, (path, original))| {
                    let cached = if original {
                        crate::snapshot::get(&path)
                    } else {
                        None
                    };
                    (relative, path, original, cached, None)
                })
                .collect::<Vec<_>>();
            if batch.is_empty() {
                break;
            }
            if batch
                .iter()
                .any(|(_, _, orig, cached, _)| *orig && cached.is_none())
            {
                let _t = crate::profile::span("zip.prefetch");
                if pool.is_none() {
                    pool = Some(crate::progress::pool(8)?);
                }
                pool.as_ref().unwrap().install(|| {
                    batch.par_iter_mut().try_for_each(
                        |(_, path, original, cached, bytes)| -> Result<()> {
                            if *original && cached.is_none() {
                                *bytes = prefetch_zip_asset(path)?;
                            }
                            Ok(())
                        },
                    )
                })?;
            }
            for (relative, path, _, cached, bytes) in batch {
                crate::progress::checkpoint()?;
                let name = relative
                    .iter()
                    .map(|part| part.to_str().context("Invalid resource filename"))
                    .collect::<Result<Vec<_>>>()?
                    .join("/");
                let size = if let Some(bytes) = cached.as_deref().or(bytes.as_ref()) {
                    add_stored(zip, &name, bytes)?
                } else {
                    add_file(zip, &name, &path)?
                };
                if split.is_some() {
                    split::record(&mut digest, &name, size);
                    entries += 1;
                }
            }
        }
        if let Some(mut split) = split.take() {
            use std::io::Write;
            split.summary = Some(split::Summary {
                entries,
                digest: digest.finalize().into(),
            });
            let data = serde_json::to_vec(&split)?;
            zip.start_file(split::COMPACT_INDEX, SimpleFileOptions::default())?;
            zip.write_all(&data)?;
        }
        archive.finish()?;
        io::Write::flush(&mut writer)?;
    }
    temp.as_file().sync_all()?;
    crate::progress::begin_commit()?;
    temp.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn central_directory_skips_fields_larger_than_the_buffer() -> Result<()> {
        let mut file = tempfile::tempfile()?;
        let mut header = [0u8; 46];
        header[..4].copy_from_slice(b"PK\x01\x02");
        header[28..30].copy_from_slice(&u16::MAX.to_le_bytes());
        header[30..32].copy_from_slice(&128u16.to_le_bytes());
        file.write_all(&header)?;
        file.write_all(&vec![0; u16::MAX as usize + 128])?;
        file.write_all(b"PK\x05\x06")?;
        verify_entry_count(&mut file, 0, 1)?;
        file.set_len(file.metadata()?.len() - 1)?;
        assert!(verify_entry_count(&mut file, 0, 1).is_err());
        Ok(())
    }

    #[test]
    fn zip_prefetch_rejects_same_length_source_change() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("changed.ydd");
        let _scope = crate::snapshot::begin();
        let bytes = b"original".to_vec();
        crate::snapshot::remember(path.to_str().unwrap(), Sha256::digest(&bytes).into(), bytes);
        fs::write(&path, b"modified")?;
        assert!(
            prefetch_zip_asset(&path)
                .unwrap_err()
                .to_string()
                .contains("changed after validation")
        );
        Ok(())
    }

    #[test]
    fn zip_prefetch_checks_regular_files_and_size_cutoff() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("model.ydd");
        assert!(prefetch_zip_asset(dir.path()).is_err());
        assert!(prefetch_zip_asset(&path).is_err());
        fs::write(&path, b"unchanged")?;
        assert_eq!(prefetch_zip_asset(&path)?.unwrap(), b"unchanged");
        let file = fs::OpenOptions::new().write(true).open(&path)?;
        file.set_len(ZIP_PREFETCH_LIMIT)?;
        assert_eq!(
            prefetch_zip_asset(&path)?.unwrap().len(),
            ZIP_PREFETCH_LIMIT as usize
        );
        file.set_len(ZIP_PREFETCH_LIMIT + 1)?;
        assert!(prefetch_zip_asset(&path)?.is_none());
        Ok(())
    }

    #[test]
    fn zip_prefetch_crosses_windows_without_reordering() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut p = Project {
            addon: true,
            ..Default::default()
        };
        for i in 0..ZIP_WINDOW + 3 {
            let source = dir.path().join(format!("{i}.ydd"));
            fs::write(&source, [i as u8])?;
            p.items.push(crate::pack::Item {
                model: source.to_string_lossy().into_owned(),
                slot: "jbib".into(),
                gender: "male".into(),
                index: i as u32,
                ..Default::default()
            });
        }
        let archive = dir.path().join("check.zip");
        export_resource_zip(&archive, "check", &p, false, None)?;
        let mut zip = ZipArchive::new(fs::File::open(archive)?)?;
        let mut seen = 0;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i)?;
            if entry.name().ends_with(".ydd") {
                assert!(entry.name().ends_with(&format!("^jbib_{seen:03}_u.ydd")));
                let mut data = Vec::new();
                entry.read_to_end(&mut data)?;
                assert_eq!(data, [seen as u8]);
                seen += 1;
            }
        }
        assert_eq!(seen, ZIP_WINDOW + 3);
        Ok(())
    }

    #[test]
    #[ignore = "100,000 rows sharing 28 texture files"]
    fn large_shared_project_zip_round_trip() -> Result<()> {
        let dir = tempfile::tempdir_in("target")?;
        let write = |name: String| -> Result<String> {
            let path = dir.path().join(&name);
            fs::write(&path, name)?;
            Ok(path.to_string_lossy().into_owned())
        };
        let item = crate::pack::Item {
            model: write("shirt.ydd".into())?,
            textures: (0..28)
                .map(|i| write(format!("texture{i}.ytd")))
                .collect::<Result<_>>()?,
            ..Default::default()
        };
        let mut p = Project {
            items: vec![item; 100_000],
            addon: true,
            ..Default::default()
        };
        for (index, item) in p.items.iter_mut().enumerate() {
            item.index = index as u32;
        }
        let archive = dir.path().join("shared.zip");
        export_project(&archive, &p, None)?;
        drop(p);
        assert_eq!(ZipArchive::new(fs::File::open(&archive)?)?.len(), 30);
        let dest = dir.path().join("restored");
        let loaded = project::open(&import_project(&archive, &dest)?)?;
        assert_eq!(loaded.items.len(), 100_000);
        let template = &loaded.items[0];
        assert_eq!(template.textures.len(), 28);
        for (idx, path) in template.textures.iter().enumerate() {
            assert_eq!(fs::read_to_string(path)?, format!("texture{idx}.ytd"));
        }
        for (index, item) in loaded.items.iter().enumerate() {
            assert_eq!(item.index, index as u32);
            assert_eq!(item.model, template.model);
            assert_eq!(item.textures, template.textures);
        }
        Ok(())
    }

    #[test]
    fn zip64_directory_exceeds_old_entry_limit() -> Result<()> {
        let mut writer = ZipWriter::new(io::Cursor::new(Vec::new()));
        for i in 0..100_001 {
            writer.start_file(
                format!("{ASSETS}/0/item_{i}.ydd"),
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
            )?;
        }
        let bytes = writer.finish()?.into_inner();
        let mut file = tempfile::tempfile()?;
        file.write_all(&bytes)?;
        let archive = ZipArchive::new(file.try_clone()?)?;
        assert_eq!(archive.len(), 100_001);
        assert!(archive.len() <= MAX_ENTRIES);
        verify_entry_count(&mut file, archive.central_directory_start(), archive.len())?;
        Ok(())
    }

    #[test]
    fn rejects_unreferenced_payloads() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let archive = dir.path().join("unused.zip");
        write_zip(&archive, |zip| {
            zip.start_file(PROJECT, SimpleFileOptions::default())?;
            zip.write_all(b"{}")?;
            zip.start_file(
                format!("{ASSETS}/0/extra.ydd"),
                SimpleFileOptions::default(),
            )?;
            Ok(())
        })?;
        let target = dir.path().join("restored");
        assert!(
            import_project(&archive, &target)
                .unwrap_err()
                .to_string()
                .contains("unreferenced")
        );
        assert!(!target.exists());
        Ok(())
    }

    #[test]
    fn cancelled_zip_import_does_not_publish() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let zip = dir.path().join("pack.zip");
        let destination = dir.path().join("restored");
        let mut archive = ZipWriter::new(fs::File::create(&zip)?);
        archive.start_file(PROJECT, SimpleFileOptions::default())?;
        archive.write_all(b"{}")?;
        drop(archive.finish()?);
        std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let handle = crate::progress::Cancellation::default();
                    handle.clone().attach();
                    handle.cancel();
                    assert!(
                        import_project(&zip, &destination)
                            .unwrap_err()
                            .to_string()
                            .contains("Cancelled")
                    );
                })
                .join()
                .unwrap();
        });
        assert!(!destination.exists());
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        assert!(import_project(&zip, &destination)?.is_file());
        Ok(())
    }

    #[test]
    fn paired_import_requires_matching_names_and_skips_scripts() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("pack.zip");
        let dest = tmp.path().join("edited");
        for (name, model, ok) in [
            ("other", true, false),
            ("same", false, false),
            ("same", true, true),
        ] {
            write_zip(&path, |zip| {
                for (edition, folder) in [("Legacy", "same"), ("Enhanced", name)] {
                    let root = format!("{edition}/{folder}");
                    let options = zip::write::SimpleFileOptions::default();
                    zip.start_file(format!("{root}/fxmanifest.lua"), options)?;
                    zip.write_all(b"fx_version 'cerulean'\ngame 'gta5'\n")?;
                    zip.start_file(format!("{root}/client.lua"), options)?;
                    zip.write_all(b"excluded")?;
                    if edition == "Legacy" || model {
                        zip.start_file(
                            format!("{root}/stream/mp_f_freemode_01/jbib_000_u.ydd"),
                            options,
                        )?;
                        zip.write_all(edition.as_bytes())?;
                    }
                }
                Ok(())
            })?;
            let result = import_archive(&path, &dest);
            if !ok {
                assert!(result.is_err() && !dest.exists());
                continue;
            }
            let loaded = project::open(&result?.0)?;
            assert_eq!(fs::read(&loaded.items[0].model)?, b"Legacy");
            assert_eq!(
                fs::read(dest.join("Enhanced/stream/mp_f_freemode_01/jbib_000_u.ydd"))?,
                b"Enhanced"
            );
            assert!(
                !walkdir::WalkDir::new(&dest)
                    .into_iter()
                    .flatten()
                    .any(|e| e.file_name() == "client.lua")
            );
        }
        Ok(())
    }

    #[test]
    fn paired_zip_selects_native_assets_and_rejects_incomplete_sets() -> Result<()> {
        use std::io::Read;
        let tmp = tempfile::tempdir()?;
        let legacy = tmp.path().join("source");
        let enhanced = tmp.path().join("modern");
        fs::create_dir(&legacy)?;
        fs::create_dir(&enhanced)?;
        let names = [
            "jbib_001_u.ydd",
            "jbib_diff_001_a_uni.ytd",
            "jbib_001_u_1.ydd",
            "jbib_001_u.yld",
        ];
        for name in names {
            fs::write(legacy.join(name), format!("old-{name}"))?;
        }
        let project = Project {
            items: crate::pack::scan(&legacy, "male")?,
            addon: true,
            ..Default::default()
        };
        let archive = tmp.path().join("paired.zip");
        let export = || export_resource_zip(&archive, "pair", &project, false, Some(&enhanced));
        assert!(export().is_err());
        assert!(!archive.exists());
        for name in names {
            fs::write(enhanced.join(name), format!("new-{name}"))?;
        }
        let duplicate = enhanced.join("extra");
        fs::create_dir(&duplicate)?;
        fs::write(duplicate.join(names[0]), "duplicate")?;
        assert!(export().is_err());
        assert!(!archive.exists());
        fs::remove_file(duplicate.join(names[0]))?;
        export()?;
        let mut zip = ZipArchive::new(fs::File::open(archive)?)?;
        let mut files = BTreeMap::new();
        for i in 0..zip.len() {
            let mut file = zip.by_index(i)?;
            let mut data = Vec::new();
            file.read_to_end(&mut data)?;
            files.insert(file.name().to_owned(), data);
        }
        let mut changed = 0;
        for (name, bytes) in &files {
            if let Some(path) = name.strip_prefix("Legacy/pair/") {
                let other = &files[&format!("Enhanced/pair/{path}")];
                if other != bytes {
                    assert!(bytes.starts_with(b"old-") && other.starts_with(b"new-"));
                    assert_eq!(bytes[4..], other[4..]);
                    changed += 1;
                }
            }
        }
        assert_eq!(changed, names.len());
        Ok(())
    }

    #[test]
    fn linked_project_zip_reopens_with_trigger_and_without_unrelated_items() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("model.ydd");
        fs::write(&path, b"fixture")?;
        let model = path.to_string_lossy().into_owned();
        let mut p = Project {
            addon: true,
            ..Default::default()
        };
        for slot in ["uppr", "feet", "jbib"] {
            p.items.push(crate::pack::Item {
                model: model.clone(),
                slot: slot.into(),
                gender: "female".into(),
                ..Default::default()
            });
        }
        p.items[2].alternates.push(model);
        crate::pack::set_conditional_alternation(&mut p.items, 0, 2, true)?;
        let archive = tmp.path().join("subset.zip");
        export_project(&archive, &p, Some(&[2]))?;
        fs::remove_file(path)?;
        let restored = project::open(&import_project(&archive, &tmp.path().join("restored"))?)?;
        assert_eq!(restored.items.len(), 2);
        assert_eq!(
            crate::pack::conditional_alternations(&restored.items)?,
            [(0, 1)]
        );
        assert_eq!(fs::read(&restored.items[1].alternates[0])?, b"fixture");
        Ok(())
    }

    #[test]
    fn round_trips_full_and_marked_projects() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let write_asset = |name: &str| -> Result<String> {
            let path = temp.path().join(name);
            fs::write(&path, name)?;
            Ok(path.to_string_lossy().into_owned())
        };
        let item = crate::pack::Item {
            model: write_asset("shirt.ydd")?,
            textures: vec![write_asset("shirt.ytd")?],
            physics: Some(write_asset("shirt.yld")?),
            alternates: vec![write_asset("shirt_1.ydd")?],
            tags: vec!["winter".into()],
            source_group: "collection".into(),
            gender: "female".into(),
            ..Default::default()
        };
        let project = Project {
            catalog_tags: vec!["Unused".into()],
            catalog_groups: vec!["Winter".into()],
            texture_limit: Some(2048),
            map_limits: [None, Some(512), Some(1024)],
            mute_ytd_advice: true,
            mute_embedded_advice: true,
            detail_views: [
                Some(project::SavedCamera {
                    garment_focus: false,
                    angles_zoom: [0.5, 0.2, 1.5],
                    pan: [0.1, 0.2],
                }),
                None,
            ],
            details: project::Details {
                title: "Collection".into(),
                notes: "Remember gloves".into(),
                ..Default::default()
            },
            items: vec![
                item.clone(),
                crate::pack::Item {
                    tags: vec!["second".into()],
                    ..item
                },
            ],
            female: true,
            addon: true,
            ..Default::default()
        };
        for (name, marked, expected) in [
            ("whole", None, vec!["winter", "second"]),
            ("marked", Some(&[1][..]), vec!["second"]),
        ] {
            let archive = temp.path().join(format!("{name}.zip"));
            export_project(&archive, &project, marked)?;
            let destination = temp.path().join(name);
            let imported = import_project(&archive, &destination)?;
            assert!(import_project(&archive, &destination).is_err());
            let imported = project::open(&imported)?;
            assert!(imported.female && imported.addon);
            assert_eq!(imported.catalog_tags, project.catalog_tags);
            assert_eq!(imported.catalog_groups, project.catalog_groups);
            assert_eq!(imported.texture_limit, project.texture_limit);
            assert_eq!(imported.map_limits, project.map_limits);
            assert!(imported.mute_ytd_advice && imported.mute_embedded_advice);
            assert_eq!(imported.details, project.details);
            assert_eq!(imported.detail_views, project.detail_views);
            assert_eq!(
                imported
                    .items
                    .iter()
                    .map(|item| item.tags[0].as_str())
                    .collect::<Vec<_>>(),
                expected
            );
            for item in imported.items {
                for asset in std::iter::once(item.model)
                    .chain(item.textures)
                    .chain(item.physics)
                    .chain(item.alternates)
                {
                    let asset = Path::new(&asset);
                    assert!(asset.starts_with(&destination));
                    assert_eq!(
                        fs::read_to_string(asset)?,
                        asset.file_name().unwrap().to_string_lossy()
                    );
                }
                assert_eq!(item.source_group, "collection");
            }
        }
        Ok(())
    }

    #[test]
    fn durty_zip_requires_explicit_permission_for_original_names() -> Result<()> {
        // One unlocked v5 garment with different asset ID and original filename.
        let save = crate::dct_decode::tests::project(
            b"\x82\xabSaveVersion\x05\xa9ClothData\x91\x8a\
              \xa7IsDummy\xc2\xafCreatorInfoData\x81\xa8IsLocked\xc2\
              \xa9ClothType\x00\xacDrawableType\x0b\xb0DrawableSkinType\x00\
              \xacTargetGender\x00\xa8Position\x00\xa8Textures\x90\
              \xa8MainPath\xa6id.ydd\xb0OriginalFileName\xa7top.ydd",
        );
        let tmp = tempfile::tempdir()?;
        let archive = tmp.path().join("durty.zip");
        let destination = tmp.path().join("imported");
        let write = |asset: &str| {
            write_zip(&archive, |zip| {
                zip.start_file("save.dctproj", SimpleFileOptions::default())?;
                zip.write_all(&save)?;
                zip.start_file(asset, SimpleFileOptions::default())?;
                zip.write_all(b"model")?;
                Ok(())
            })
        };
        write("top.ydd")?;
        let error = import_archive(&archive, &destination).unwrap_err();
        assert!(error.to_string().contains("allow_original_names"));
        assert!(!destination.exists());
        let (project, matched, _) = crate::dct::read(&archive, tmp.path(), tmp.path(), true)?;
        assert_eq!(matched, 1);
        assert_eq!(fs::read(&project.items[0].model)?, b"model");

        write("id.ydd")?;
        let (path, _) = import_archive(&archive, &destination)?;
        assert_eq!(fs::read(&project::open(&path)?.items[0].model)?, b"model");
        Ok(())
    }

    #[test]
    fn superscript_device_names_are_unsafe_even_with_extensions() {
        for prefix in ["COM", "lpt"] {
            for digit in ['¹', '²', '³'] {
                assert!(!safe_component(&format!("{prefix}{digit}")));
                assert!(!safe_component(&format!("{prefix}{digit}.test.ydd")));
                assert!(safe_component(&format!("{prefix}{digit}_top.ydd")));
            }
        }
    }

    #[test]
    fn rejects_traversal_links_and_collisions() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let archive = temp.path().join("package.zip");
        let destination = temp.path().join("output");
        let options = SimpleFileOptions::default();
        for path in [
            "../outside",
            "/project.vcloth",
            "project.vcloth.assets/../oops",
            "project.vcloth.assets/0/a.txt:stream",
            "project.vcloth.assets/0/CON.ydd",
        ] {
            write_zip(&archive, |zip| {
                zip.start_file(path, options)?;
                zip.write_all(b"invalid")?;
                Ok(())
            })?;
            assert!(import_project(&archive, &destination).is_err(), "{path}");
            assert!(!destination.exists());
        }
        write_zip(&archive, |zip| {
            zip.add_symlink("project.vcloth.assets/0/link.ydd", "../outside", options)?;
            Ok(())
        })?;
        assert!(import_project(&archive, &destination).is_err());
        write_zip(&archive, |zip| {
            zip.start_file("project.vcloth.assets/0/item.ydd", options)?;
            zip.start_file("project.vcloth.assets/0/ITEM.YDD", options)?;
            Ok(())
        })?;
        assert!(import_project(&archive, &destination).is_err());
        let mut duplicate = fs::read(&archive)?;
        let duplicate_name = b"project.vcloth.assets/0/ITEM.YDD";
        while let Some(index) = duplicate
            .windows(duplicate_name.len())
            .position(|window| window == duplicate_name)
        {
            duplicate[index..index + duplicate_name.len()].make_ascii_lowercase();
        }
        fs::write(&archive, duplicate)?;
        let error = import_project(&archive, &destination).unwrap_err();
        assert!(error.to_string().contains("Duplicate ZIP entry"));
        assert!(!destination.exists());
        Ok(())
    }

    #[test]
    fn wrapped_resource_zip_restores_metadata_without_scripts() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = crate::pack::recover::fixture(temp.path())?;
        let manifest = root.join("fxmanifest.lua");
        let mut data = fs::read_to_string(&manifest)?;
        data.push_str(
            "\nclient_script 'client.lua'\nserver_scripts { 'server.lua', 'more.lua' }\n",
        );
        fs::write(manifest, data)?;
        let archive = temp.path().join("wrapped.zip");
        write_zip(&archive, |zip| {
            for entry in walkdir::WalkDir::new(&root) {
                let entry = entry?;
                if !entry.file_type().is_file() {
                    continue;
                }
                let relative = entry
                    .path()
                    .strip_prefix(&root)?
                    .to_string_lossy()
                    .replace('\\', "/");
                add_file(
                    zip,
                    &format!("download/[clothes]/pack/{relative}"),
                    entry.path(),
                )?;
            }
            for path in ["download/[clothes]/pack/client.lua", "other/jbib_044_u.ydd"] {
                zip.start_file(path, SimpleFileOptions::default())?;
                zip.write_all(b"unrelated")?;
            }
            Ok(())
        })?;
        let dest = temp.path().join("recovered");
        let (path, warnings) = import_archive(&archive, &dest)?;
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(import_archive(&archive, &dest).is_err());
        fs::remove_file(archive)?;
        fs::rename(root, temp.path().join("offline"))?;
        let p = project::open(&path)?;
        assert_eq!(p.items.len(), 4);
        assert_eq!(crate::pack::conditional_switches(&p.items)?.len(), 1);
        let hat = p.items.iter().find(|i| i.slot == "p_head").unwrap();
        assert_eq!(hat.hair_scale(), Some(0.75));
        assert!(hat.first_person_mask.is_some());
        assert_eq!(hat.first_person_timecycle(0)?.unwrap().name, "glasses_blue");
        assert!(walkdir::WalkDir::new(&dest).into_iter().all(|entry| {
            entry
                .unwrap()
                .path()
                .extension()
                .is_none_or(|ext| ext != "lua")
        }));
        Ok(())
    }

    #[test]
    fn rejects_mixed_ambiguous_and_unsafe_resource_zips() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let archive = temp.path().join("bad.zip");
        let dest = temp.path().join("import");
        for extra in [
            "other/__resource.lua",
            "project.vcloth",
            "pack/../outside.ydd",
            "pack/stream/CON.ytd",
            "pack/stream/JBIB_000_U.YDD",
        ] {
            write_zip(&archive, |zip| {
                for name in ["pack/fxmanifest.lua", "pack/stream/jbib_000_u.ydd", extra] {
                    zip.start_file(name, SimpleFileOptions::default())?;
                }
                Ok(())
            })?;
            assert!(import_archive(&archive, &dest).is_err(), "{extra}");
            assert!(!dest.exists());
        }
        Ok(())
    }

    #[test]
    fn resource_zip_contains_standard_fivem_layout() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let model = temp.path().join("shirt.ydd");
        fs::write(&model, b"test model")?;
        let item = crate::pack::Item {
            model: model.to_string_lossy().into_owned(),
            gender: "male".into(),
            slot: "jbib".into(),
            suffix: "u".into(),
            ..Default::default()
        };
        let archive = temp.path().join("resource.zip");
        export_resource(
            &archive,
            "test_pack",
            &Project {
                items: vec![item],
                ..Default::default()
            },
            false,
        )?;
        let (path, _) = import_archive(&archive, &temp.path().join("editable"))?;
        let restored = project::open(&path)?;
        assert_eq!(fs::read(&restored.items[0].model)?, b"test model");
        let mut zip = ZipArchive::new(fs::File::open(archive)?)?;
        assert_eq!(
            zip.by_name("fxmanifest.lua")?.compression(),
            zip::CompressionMethod::Deflated
        );
        assert!(
            zip.file_names()
                .any(|name| name.starts_with("stream/") && name.ends_with(".ydd"))
        );
        Ok(())
    }
}

#[test]
fn mask_package_survives_source_removal() -> Result<()> {
    let source = tempfile::tempdir()?;
    let output = tempfile::tempdir()?;
    let archetype = crate::dlc::fps_mask_archetype_fixture("visor", Some("visor"))?;
    let asset = |name: &str| -> Result<String> {
        let path = source.path().join(name);
        fs::write(
            &path,
            if name == "visor.ytyp" {
                archetype.as_slice()
            } else {
                b"RSC7abcdefghijkl"
            },
        )?;
        Ok(path.to_string_lossy().into_owned())
    };
    let mask = crate::pack::FirstPersonMask {
        model: "visor".into(),
        offset: [0.1, 0., -0.1],
        custom: Some(crate::pack::FirstPersonMaskAssets {
            drawable: asset("visor.ydr")?,
            archetypes: asset("visor.ytyp")?,
            texture: Some(asset("visor.ytd")?),
        }),
    };
    let item = crate::pack::Item {
        slot: "p_eyes".into(),
        gender: "male".into(),
        model: asset("eyes.ydd")?,
        first_person_mask: Some(mask),
        ..Default::default()
    };
    let project = Project {
        items: vec![item],
        addon: true,
        ..Default::default()
    };
    let file = output.path().join("pack.zip");
    export_project(&file, &project, None)?;
    drop(source);
    let restored = project::open(&import_project(&file, &output.path().join("imported"))?)?;
    let dir = crate::publish::export_project(output.path(), "gear", &restored, false)?;
    let alt = crate::altv::export(output.path(), "gear_alt", &restored)?;
    let config = fs::read_to_string(alt.join("stream.toml"))?;
    assert!(config.contains("'stream/visor.ytyp' = 'DLC_ITYP_REQUEST'"));
    for name in ["visor.ydr", "visor.ytyp", "visor.ytd"] {
        assert!(alt.join("stream").join(name).exists());
        assert!(config.contains(&format!("'stream/{name}',")));
        assert_eq!(
            fs::read(dir.join("stream").join(name))?,
            if name == "visor.ytyp" {
                archetype.as_slice()
            } else {
                b"RSC7abcdefghijkl"
            }
        );
    }
    Ok(())
}
