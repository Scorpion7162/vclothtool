//! Per-user recovery data. Never load undo commands from a shared project folder.
//! Outfit steps keep their original project identity and check disk conflicts
//! at exchange time, after any newer changes have been undone.
use crate::{
    HistoryEntry, Studio,
    pack::Item,
    project::{self, Project, Stamp, history::Snapshot},
};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{BufReader, Read, Write},
    path::{Path, PathBuf},
};

const LEGACY: &[u8; 8] = b"VCTUNDO1";
const METADATA_ONLY: &[u8; 8] = b"VCTUNDO2";
const PROJECT_ONLY: &[u8; 8] = b"VCTUNDO3";
const MAGIC: &[u8; 8] = b"VCTUNDO4";
const MODEL_LINKS: &[u8; 8] = b"VCTUNDO5";
use crate::project::store::AssetStamp;
type AssetStamps = HashMap<PathBuf, Option<AssetStamp>>;

fn asset_stamp(path: &Path) -> Result<AssetStamp> {
    ensure!(path.is_absolute(), "Expected an absolute asset path");
    crate::grzy::local(path)?;
    project::store::asset_stamp(path)
}
const MAX_BYTES: usize = 128 * 1024 * 1024;
const MAX_STEPS: usize = 40;

pub(crate) fn disk_warning(path: &Path, stamp: &Stamp) -> Option<String> {
    let reason = if !path.parent().is_some_and(Path::is_dir) {
        "Project folder unavailable. Reconnect the drive or use Save As."
    } else {
        match project::stamp_matches(path, stamp) {
            Ok(true) => return None,
            Ok(false) if !path.exists() => {
                "Project removed or moved. Use Save As to keep local edits."
            }
            Ok(false) => {
                "Project changed externally. Reload from disk or use Save As to keep local edits."
            }
            Err(_) => "Cannot read project. Check drive access or use Save As.",
        }
    };
    Some(format!("{} — {reason}", path.display()))
}

fn directory(path: &Path) -> Result<PathBuf> {
    let root = crate::session_file()
        .context("Local settings unavailable")?
        .with_file_name("recovery");
    let key = Sha256::digest(path.as_os_str().as_encoded_bytes());
    Ok(root.join(format!("{key:x}")))
}

fn publish(file: &Path, write: impl FnOnce(&mut File) -> Result<()>) -> Result<()> {
    let dir = file.parent().context("Missing recovery directory")?;
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    write(tmp.as_file_mut())?;
    tmp.as_file().sync_all()?;
    tmp.persist(file)?;
    Ok(())
}

// Stop serialization at the budget, including for a single very large project.
struct LimitedBuffer {
    bytes: Vec<u8>,
    limit: usize,
    exceeded: bool,
}
impl Write for LimitedBuffer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let len = bytes.len().min(self.limit - self.bytes.len());
        self.exceeded |= len < bytes.len();
        self.bytes.extend_from_slice(&bytes[..len]);
        Ok(len)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct Garments<'a>(&'a Snapshot);
impl serde::Serialize for Garments<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.garments())
    }
}

// Save the nearest steps first, alternating sides so a large undo stack
// cannot consume the entire budget before the first redo.
fn save(file: &Path, stamp: &[u8], undo: &[HistoryEntry], redo: &[HistoryEntry]) -> Result<usize> {
    let mut count = 0;
    publish(file, |output| {
        // Keep project-only saves readable by older installations.
        let outfits = undo
            .iter()
            .chain(redo)
            .any(|entry| entry.snapshot().is_none());
        let links = undo
            .iter()
            .chain(redo)
            .filter_map(HistoryEntry::snapshot)
            .any(|step| !step.model_links.is_empty());
        output.write_all(if links {
            MODEL_LINKS
        } else if outfits {
            MAGIC
        } else {
            PROJECT_ONLY
        })?;
        output.write_all(&Sha256::digest(stamp))?;
        let mut remaining = MAX_BYTES;
        let mut seen_rows = HashSet::new();
        let mut seen_paths = HashSet::new();
        let mut stacks = [undo.iter().rev(), redo.iter().rev()];
        for _ in 0..MAX_STEPS {
            let mut any = false;
            for (side, stack) in stacks.iter_mut().enumerate() {
                let Some(step) = stack.next() else { continue };
                any = true;
                if count == MAX_STEPS {
                    break;
                }
                let mut buffer = LimitedBuffer {
                    bytes: Vec::new(),
                    limit: remaining,
                    exceeded: false,
                };
                // 0/1 are project steps, 2 ends the stream. Each additional
                // pair keeps the same undo/redo order as project steps.
                let (kind, result) = match step {
                    HistoryEntry::Project(step) => {
                        // Both stacks stay alive throughout save. Borrow paths for
                        // both indexes, including those shared across steps.
                        let mut stamps = HashMap::new();
                        step.visit_assets(&mut seen_rows, |name| {
                            let path = Path::new(name);
                            if seen_paths.insert(path) {
                                stamps.insert(path, asset_stamp(path).ok());
                            }
                        });
                        let items = Garments(step);
                        let (tag, result) = if step.model_links.is_empty() {
                            (
                                0,
                                serde_json::to_writer(
                                    &mut buffer,
                                    &(&step.metadata, items, stamps),
                                ),
                            )
                        } else {
                            (
                                7,
                                serde_json::to_writer(
                                    &mut buffer,
                                    &(&step.metadata, items, stamps, &step.model_links),
                                ),
                            )
                        };
                        (tag, result.map_err(anyhow::Error::from))
                    }
                    HistoryEntry::Look(change) => (3, change.write_history(&mut buffer)),
                    HistoryEntry::Rename(change) => (
                        5,
                        serde_json::to_writer(&mut buffer, change).map_err(anyhow::Error::from),
                    ),
                };
                if let Err(error) = result {
                    if !buffer.exceeded {
                        return Err(error);
                    }
                    output.write_all(&[2])?;
                    return Ok(());
                }
                let raw = buffer.bytes;
                remaining -= raw.len();
                let data = lz4_flex::block::compress(&raw);
                output.write_all(&[kind + side as u8])?;
                output.write_all(&(raw.len() as u32).to_le_bytes())?;
                output.write_all(&(data.len() as u32).to_le_bytes())?;
                output.write_all(&Sha256::digest(&raw))?;
                output.write_all(&data)?;
                count += 1;
            }
            if !any || count == MAX_STEPS {
                break;
            }
        }
        output.write_all(&[2])?;
        Ok(())
    })?;
    Ok(count)
}

fn read<const N: usize>(input: &mut impl Read) -> Result<[u8; N]> {
    let mut bytes = [0; N];
    input.read_exact(&mut bytes)?;
    Ok(bytes)
}

// Saved working snapshots contain resolved absolute paths. Never put a
// missing asset back into an otherwise healthy document.
fn validate(project: &Project, checked: &mut HashSet<PathBuf>) -> Result<()> {
    validate_stamped(project, checked, None)
}

fn check_assets(project: &Project, mut check: impl FnMut(&Path) -> Result<()>) -> Result<()> {
    project.validate_metadata()?;
    for name in project.asset_paths() {
        check(Path::new(name)).with_context(|| format!("Asset {name}"))?;
    }
    Ok(())
}

fn validate_stamped(
    project: &Project,
    checked: &mut HashSet<PathBuf>,
    stamps: Option<&AssetStamps>,
) -> Result<()> {
    check_assets(project, |path| {
        if !checked.contains(path) {
            let stamp = asset_stamp(path)?;
            if let Some(stamps) = stamps {
                let original = stamps
                    .get(path)
                    .context("Missing history stamp")?
                    .context("File unavailable at save time")?;
                ensure!(
                    stamp.size == original.size
                        && stamp.modified == original.modified
                        && original.version.is_none_or(|v| stamp.version == Some(v)),
                    "File changed since the last save"
                );
            }
            checked.insert(path.to_owned());
        }
        Ok(())
    })
}

#[cfg(test)]
fn load(file: &Path, stamp: &[u8]) -> Result<[Vec<HistoryEntry>; 2]> {
    read_history(file, stamp, &mut Vec::new(), 0)
}

// Optimisation can remove rows but never reorders survivors. The offset
// between a pair of surviving rows counts preceding deletions. Validate
// both directions before paths can be applied to favourites or recent looks.
fn valid_model_links(links: &[[usize; 2]], from: usize, to: usize) -> bool {
    let mut previous = None;
    for &[a, b] in links {
        let (small, large) = if from <= to { (a, b) } else { (b, a) };
        let Some(offset) = large.checked_sub(small) else {
            return false;
        };
        if a >= from
            || b >= to
            || offset > from.abs_diff(to)
            || previous.is_some_and(|(row, skipped)| small <= row || offset < skipped)
        {
            return false;
        }
        previous = Some((small, offset));
    }
    true
}

fn read_history(
    file: &Path,
    stamp: &[u8],
    warnings: &mut Vec<String>,
    current_rows: usize,
) -> Result<[Vec<HistoryEntry>; 2]> {
    let mut stacks: [Vec<HistoryEntry>; 2] = Default::default();
    let Some(meta) = project::store::unlinked(file)? else {
        return Ok(stacks);
    };
    ensure!(meta.is_file(), "Invalid history file");
    let mut input = BufReader::new(File::open(file)?);
    let version = read::<8>(&mut input)?;
    ensure!(
        &version == MODEL_LINKS
            || &version == MAGIC
            || &version == PROJECT_ONLY
            || &version == METADATA_ONLY
            || &version == LEGACY,
        "Unsupported history format"
    );
    let mut stamps = AssetStamps::new();
    if read::<32>(&mut input)? != <[u8; 32]>::from(Sha256::digest(stamp)) {
        return Ok(stacks);
    }
    let mut checked = HashSet::new();
    let mut remaining = MAX_BYTES;
    let mut available = [true; 2];
    let mut rows = [current_rows; 2];
    for index in 0..=MAX_STEPS {
        let tag = read::<1>(&mut input)?[0] as usize;
        let side = match tag {
            0 | 1 => tag,
            2 => break,
            3..=6 if &version == MAGIC => (tag - 3) % 2,
            3..=8 if &version == MODEL_LINKS => (tag - 3) % 2,
            _ => anyhow::bail!("Invalid history entry"),
        };
        ensure!(index < MAX_STEPS, "Too many history entries");
        let size = u32::from_le_bytes(read(&mut input)?) as usize;
        let compressed = u32::from_le_bytes(read(&mut input)?) as usize;
        ensure!(
            size <= remaining && compressed <= lz4_flex::block::get_maximum_output_size(size),
            "Invalid history size"
        );
        remaining -= size;
        let checksum = read::<32>(&mut input)?;
        let mut bytes = vec![0; compressed];
        input.read_exact(&mut bytes)?;
        let raw = lz4_flex::block::decompress(&bytes, size)?;
        drop(bytes);
        ensure!(
            raw.len() == size && checksum == <[u8; 32]>::from(Sha256::digest(&raw)),
            "Damaged history entry"
        );
        if (3..=6).contains(&tag) {
            if available[side] {
                stacks[side].push(if tag < 5 {
                    HistoryEntry::Look(crate::outfit::library::history::Change::read_history(&raw)?)
                } else {
                    HistoryEntry::Rename(serde_json::from_slice(&raw)?)
                });
            }
            continue;
        }
        let mut model_links: Vec<[usize; 2]> = Vec::new();
        let (mut state, items): (Project, Vec<Item>) = if &version != LEGACY {
            // The two stacks share one incremental table. Even a blocked stack
            // can introduce paths required by a later entry on the other side.
            let (state, items, added): (Project, Vec<Item>, AssetStamps) =
                if &version == METADATA_ONLY {
                    type OldStamps = HashMap<PathBuf, Option<(u64, std::time::SystemTime)>>;
                    let (state, items, old): (Project, Vec<Item>, OldStamps) =
                        serde_json::from_slice(&raw)?;
                    let added = old
                        .into_iter()
                        .map(|(path, stamp)| {
                            (
                                path,
                                stamp.map(|(size, modified)| AssetStamp {
                                    size,
                                    modified,
                                    version: None,
                                }),
                            )
                        })
                        .collect();
                    (state, items, added)
                } else if tag >= 7 {
                    let (state, items, added, links) = serde_json::from_slice(&raw)?;
                    model_links = links;
                    (state, items, added)
                } else {
                    serde_json::from_slice(&raw)?
                };
            for (path, stamp) in added {
                ensure!(
                    stamps.insert(path, stamp).is_none(),
                    "Repeated history stamp"
                );
            }
            (state, items)
        } else {
            serde_json::from_slice(&raw)?
        };
        drop(raw);
        if !available[side] {
            continue;
        }
        state.items = items;
        if let Err(error) = validate_stamped(
            &state,
            &mut checked,
            (&version != LEGACY).then_some(&stamps),
        ) {
            let direction = ["Undo", "Redo"][side];
            warnings.push(format!(
                "{direction} stops at step {}. {error:#}",
                stacks[side].len() + 1
            ));
            // Don't jump across an unavailable edit.
            available[side] = false;
            continue;
        }
        ensure!(
            valid_model_links(&model_links, rows[side], state.items.len()),
            "Invalid wardrobe link"
        );
        rows[side] = state.items.len();
        let stack = &mut stacks[side];
        let mut step = Snapshot::from_owned(state, stack.last().and_then(HistoryEntry::snapshot));
        step.model_links = model_links;
        stack.push(HistoryEntry::Project(Box::new(step)));
    }
    for stack in &mut stacks {
        stack.reverse();
    }
    Ok(stacks)
}

// A disconnected drive cannot supply its asset bytes. Preserve the editable
// manifest locally and resolve the references only after reconnection.
fn pending_file(dir: &Path) -> PathBuf {
    static INSTANCE: std::sync::OnceLock<uuid::Uuid> = std::sync::OnceLock::new();
    let id = INSTANCE.get_or_init(uuid::Uuid::new_v4);
    dir.join(format!("{id}.pending"))
}

// Keep pending files readable as ordinary projects, including by older builds.
#[derive(serde::Serialize)]
struct EmergencySnapshot<'a> {
    recovery_base_sha256: Option<[u8; 32]>,
    #[serde(flatten)]
    project: &'a Project,
}

fn fallback(
    dir: &Path,
    expected: &Stamp,
    mut project: Project,
    scratch: &HashSet<PathBuf>,
) -> Result<PathBuf> {
    let file = pending_file(dir);
    project::store::preserve_generated(&mut project, &file.with_extension("assets"), scratch)?;
    publish(&file, |output| {
        let mut writer = std::io::BufWriter::new(output);
        let snapshot = EmergencySnapshot {
            recovery_base_sha256: expected
                .as_ref()
                .map(|b| Sha256::digest(b.as_slice()).into()),
            project: &project,
        };
        serde_json::to_writer(&mut writer, &snapshot)?;
        writer.flush()?;
        Ok(())
    })?;
    Ok(file)
}

pub(crate) fn emergency_copy(
    path: &Path,
    expected: &Stamp,
    project: Project,
    scratch: &HashSet<PathBuf>,
    error: anyhow::Error,
) -> anyhow::Error {
    if cfg!(test) {
        return error;
    }
    match directory(path).and_then(|dir| {
        let file = fallback(&dir, expected, project, scratch)?;
        // A label is optional. Never lose a successful emergency save over it.
        let _ = publish(&dir.join("source.json"), |output| {
            Ok(serde_json::to_writer(output, path)?)
        });
        Ok(file)
    }) {
        Ok(file) => error.context(format!(
            "Local copy saved at {}. Use Recover local edits in Commands.",
            file.display()
        )),
        Err(local) => error.context(format!(
            "Local recovery also failed ({local:#}). Use Save As."
        )),
    }
}

pub(crate) fn clear_emergency(path: &Path) {
    if !cfg!(test)
        && let Ok(dir) = directory(path)
    {
        let _ = fs::remove_file(pending_file(&dir));
    }
}

pub(crate) fn recovery_options(path: &Path, draft: &Stamp) -> Result<Vec<PathBuf>> {
    let dir = if cfg!(test) {
        None
    } else {
        directory(path).ok()
    };
    candidates(path, draft.is_some(), dir.as_deref())
}

fn candidates(path: &Path, has_draft: bool, dir: Option<&Path>) -> Result<Vec<PathBuf>> {
    let saved = match path.metadata() {
        Ok(meta) => Some(meta.modified()?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    let mut files = Vec::new();
    if has_draft {
        let draft = project::draft_path(path);
        files.push((draft.metadata()?.modified()?, draft));
    }
    if let Some(entries) = dir.and_then(|dir| fs::read_dir(dir).ok()) {
        files.extend(entries.flatten().filter_map(|entry| {
            let file = entry.path();
            if file.extension()? != "pending" || !entry.file_type().ok()?.is_file() {
                return None;
            }
            uuid::Uuid::parse_str(file.file_stem()?.to_str()?).ok()?;
            Some((entry.metadata().ok()?.modified().ok()?, file))
        }));
    }
    files.retain(|(modified, _)| saved.is_none_or(|time| *modified > time));
    files.sort_unstable_by(|a, b| b.cmp(a));
    Ok(files.into_iter().map(|(_, file)| file).collect())
}

pub(crate) struct LocalCopy {
    pub file: PathBuf,
    pub label: String,
    pub details: String,
    digest: Option<[u8; 32]>,
}
impl LocalCopy {
    pub fn available(&self) -> bool {
        self.digest.is_some()
    }

    pub fn mark_unavailable(&mut self, reason: &str) {
        self.digest = None;
        self.details = format!("{reason} · Refresh to retry");
    }

    fn unavailable(file: PathBuf, label: String, reason: &str) -> Self {
        Self {
            file,
            label,
            details: reason.into(),
            digest: None,
        }
    }

    pub fn capture(&self) -> Result<Stamp> {
        let digest = self.digest.context("Refresh to retry this recovery copy")?;
        let data = capture_standalone(&self.file)?;
        ensure!(
            data.as_ref()
                .is_some_and(|bytes| <[u8; 32]>::from(Sha256::digest(bytes.as_slice())) == digest),
            "Local copy changed. Refresh the list and choose it again."
        );
        Ok(data)
    }
}

pub(crate) fn local_copies() -> Result<Vec<LocalCopy>> {
    let settings = crate::session_file().context("Local settings unavailable")?;
    inventory(
        &settings.with_file_name("recovery"),
        &crate::session::recent_projects(&settings.with_file_name("recent.json")),
    )
}

fn inspect_copy(file: &Path) -> Result<(std::time::SystemTime, u64, [u8; 32])> {
    let meta = project::store::unlinked(file)?.context("Recovery file missing")?;
    ensure!(
        meta.is_file() && (2..=1024 * 1024 * 1024).contains(&meta.len()),
        "Invalid recovery file or size"
    );
    let mut hash = Sha256::new();
    let bytes = crate::progress::copy(File::open(file)?.take(meta.len() + 1), &mut hash)?;
    ensure!(bytes == meta.len(), "Recovery file changed during review");
    Ok((meta.modified()?, bytes, hash.finalize().into()))
}

fn inventory(root: &Path, recent: &[PathBuf]) -> Result<Vec<LocalCopy>> {
    if project::store::unlinked(root)?.is_none() {
        return Ok(vec![]);
    }
    let mut copies = Vec::new();
    let mut unavailable = Vec::new();
    for folder in fs::read_dir(root)? {
        let folder = folder?;
        let key = folder.file_name().to_string_lossy().into_owned();
        if key.len() != 64
            || !key.bytes().all(|b| b.is_ascii_hexdigit())
            || !folder.file_type().is_ok_and(|kind| kind.is_dir())
        {
            continue;
        }
        let dir = folder.path();
        let Ok(Some(_)) = project::store::unlinked(&dir) else {
            continue;
        };
        // Never stat the original project. It can be on a disconnected drive.
        let matches = |path: &Path| {
            format!("{:x}", Sha256::digest(path.as_os_str().as_encoded_bytes())) == key
        };
        let source = dir.join("source.json");
        let label = recent.iter().find(|p| matches(p)).cloned().or_else(|| {
            let meta = project::store::unlinked(&source).ok()??;
            if !meta.is_file() || meta.len() > 131072 {
                return None;
            }
            serde_json::from_reader::<_, PathBuf>(File::open(&source).ok()?.take(131072))
                .ok()
                .filter(|p| matches(p))
        });
        let label = label
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| format!("Earlier project · {}", &key[..10]));
        let Ok(entries) = fs::read_dir(&dir) else {
            unavailable.push(LocalCopy::unavailable(dir, label, "Folder unavailable"));
            continue;
        };
        for entry in entries {
            crate::progress::checkpoint()?;
            let Ok(entry) = entry else {
                unavailable.push(LocalCopy::unavailable(
                    dir.clone(),
                    label.clone(),
                    "Cannot read folder entry",
                ));
                continue;
            };
            let file = entry.path();
            if file.extension().is_none_or(|x| x != "pending")
                || file
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .and_then(|s| uuid::Uuid::parse_str(s).ok())
                    .is_none()
            {
                continue;
            }
            let (modified, size, digest) = match inspect_copy(&file) {
                Ok(info) => info,
                Err(error) => {
                    // An inaccessible sibling must not hide other sessions.
                    crate::progress::checkpoint()?;
                    let reason = if error.is::<std::io::Error>() {
                        "Cannot read file · Check access and refresh"
                    } else {
                        "Invalid or unavailable file · Refresh to retry"
                    };
                    unavailable.push(LocalCopy::unavailable(file, label.clone(), reason));
                    continue;
                }
            };
            let age = modified.elapsed().unwrap_or_default().as_secs();
            let age = match age {
                0..=59 => format!("{age} s ago"),
                60..=3599 => format!("{} min {} s ago", age / 60, age % 60),
                3600..=86399 => format!("{} h ago", age / 3600),
                _ => format!("{} d ago", age / 86400),
            };
            copies.push((
                modified,
                LocalCopy {
                    file,
                    label: label.clone(),
                    details: format!(
                        "{age} · {} KiB · {:02x}{:02x}{:02x}{:02x}",
                        size.div_ceil(1024),
                        digest[0],
                        digest[1],
                        digest[2],
                        digest[3]
                    ),
                    digest: Some(digest),
                },
            ));
        }
    }
    copies.sort_by_key(|(time, _)| std::cmp::Reverse(*time));
    Ok(copies
        .into_iter()
        .map(|(_, copy)| copy)
        .chain(unavailable)
        .collect())
}

fn capture_standalone(file: &Path) -> Result<Stamp> {
    let limit = 1024 * 1024 * 1024;
    let meta = project::store::unlinked(file)?.context("Local copy unavailable")?;
    ensure!(
        meta.is_file() && meta.len() <= limit,
        "Invalid or oversized recovery manifest"
    );
    let mut bytes = Vec::new();
    File::open(file)?.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, "Recovery manifest too large");
    Ok(Some(std::sync::Arc::new(bytes)))
}

// A drive letter and filename can now belong to an entirely different project.
// Only startup recovery reuses the saved path. Manual recovery opens a separate copy.
pub(crate) fn capture_local(file: &Path, current: &Stamp) -> Result<Stamp> {
    // Legacy copies omit the field. An explicit null records that the
    // document was recovered from a draft with no saved manifest.
    #[derive(Default, serde::Deserialize)]
    #[serde(untagged)]
    enum Baseline {
        Saved([u8; 32]),
        Missing(()),
        #[default]
        #[serde(skip)]
        Legacy,
    }
    #[derive(serde::Deserialize)]
    struct Base {
        #[serde(default)]
        recovery_base_sha256: Baseline,
    }
    let captured = capture_standalone(file)?;
    let base: Base = serde_json::from_slice(captured.as_ref().context("Missing local copy")?)?;
    if let Some(current) = current {
        ensure!(
            match base.recovery_base_sha256 {
                Baseline::Legacy => true,
                Baseline::Missing(()) => false,
                Baseline::Saved(expected) =>
                    <[u8; 32]>::from(Sha256::digest(current.as_slice())) == expected,
            },
            "The saved project differs from the recovery copy's original. Use Recover local edits to open it separately."
        );
    }
    Ok(captured)
}

pub(crate) fn recover_local(stamp: &Stamp, sources: &[PathBuf]) -> Result<(Project, usize)> {
    let mut p: Project =
        serde_json::from_slice(stamp.as_ref().context("Missing recovery manifest")?)?;
    let mut count = 0;
    if !sources.is_empty() {
        // Check every original path before the locator attempts filesystem access.
        check_assets(&p, |path| {
            ensure!(path.is_absolute(), "Expected an absolute asset path");
            crate::grzy::local(path)?;
            Ok(())
        })?;
        let replacements = project::locate_open_assets(&mut p, sources)?;
        count = replacements.len();
        p.rebind(&replacements);
    }
    validate(&p, &mut HashSet::new())?;
    Ok((p, count))
}

#[cfg(test)]
fn recover(file: &Path) -> Result<Project> {
    Ok(recover_local(&capture_standalone(file)?, &[])?.0)
}

impl Studio {
    pub(crate) fn persist_history(&mut self) {
        if cfg!(test) {
            return;
        }
        let (Some(path), Some(stamp)) = (&self.path, &self.stamp) else {
            return;
        };
        let expected = self.undo.len() + self.redo.len();
        match directory(path).and_then(|dir| {
            // A successful save supersedes only this process's fallback.
            let _ = fs::remove_file(pending_file(&dir));
            save(&dir.join("history.bin"), stamp, &self.undo, &self.redo)
        }) {
            Err(e) => self
                .message
                .push_str(&format!(" Undo history could not be saved. {e:#}")),
            Ok(n) if n < expected => self.message.push_str(&format!(
                " Kept {n} recent steps within the history size limit."
            )),
            _ => {}
        }
    }

    pub(crate) fn restore_history(&mut self, saved_rows: usize) {
        if cfg!(test) {
            return;
        }
        let (Some(path), Some(stamp)) = (&self.path, &self.stamp) else {
            return;
        };
        let Ok(dir) = directory(path) else { return };
        match read_history(
            &dir.join("history.bin"),
            stamp,
            &mut self.history_warnings,
            saved_rows,
        ) {
            Ok([undo, redo]) => {
                self.undo = undo;
                self.redo = redo;
                if !self.history_warnings.is_empty() {
                    self.message
                        .push_str(" Some steps are unavailable. See Operation history.");
                }
            }
            Err(e) => {
                let warning = format!("Undo history unavailable. {e:#}");
                self.message.push_str(&format!(" {warning}"));
                self.history_warnings = vec![warning];
            }
        }
    }

    pub(crate) fn operation_history(&self) -> [Vec<String>; 2] {
        [&self.undo, &self.redo].map(|stack| {
            let mut previous: Option<&Snapshot> = None;
            stack
                .iter()
                .rev()
                .map(|entry| {
                    let step = match entry {
                        HistoryEntry::Look(change) => return change.summary(),
                        HistoryEntry::Rename(change) => return change.summary(),
                        HistoryEntry::Project(step) => step.as_ref(),
                    };
                    let from = previous.map_or(&self.p, |p| &p.metadata);
                    let label = if let Some(p) = previous {
                        describe(from, p.garments(), step)
                    } else {
                        describe(from, self.p.items.iter(), step)
                    };
                    previous = Some(step);
                    label
                })
                .collect()
        })
    }
}

fn describe<'a>(
    from: &Project,
    items: impl ExactSizeIterator<Item = &'a Item>,
    step: &Snapshot,
) -> String {
    let count = items.len();
    let target = step.garments().len();
    if count != target {
        return format!("Garments {count} → {target}");
    }
    let mut changes = items
        .zip(step.garments())
        .filter(|(a, b)| !std::ptr::eq(*a, *b) && a != b);
    if let Some((before, after)) = changes.next() {
        let more = changes.count();
        if more > 0 {
            return format!("Edit {} garments", more + 1);
        }
        let name = crate::asset_leaf(&after.model);
        let field = if before.labels != after.labels {
            "Name"
        } else if before.tags != after.tags {
            "Tags"
        } else if before.collection != after.collection {
            "Collection"
        } else if before.source_group != after.source_group {
            "Folder"
        } else if before.slot != after.slot {
            "Category"
        } else if before.gender != after.gender {
            "Gender"
        } else if before.textures != after.textures {
            "Textures"
        } else if before.model != after.model {
            "Model"
        } else {
            "Properties"
        };
        return format!("{field} · {name}");
    }
    let to = &step.metadata;
    if from.addon != to.addon {
        if to.addon { "Add-on mode" } else { "Replacement mode" }.into()
    } else if from.female != to.female {
        if to.female { "Female fallback" } else { "Male fallback" }.into()
    } else if from.tattoos.len() != to.tattoos.len() {
        format!("Tattoos {} → {}", from.tattoos.len(), to.tattoos.len())
    } else if from.makeup.len() != to.makeup.len() {
        format!("Makeup slots {} → {}", from.makeup.len(), to.makeup.len())
    } else if from.makeup != to.makeup {
        "Replace makeup".into()
    } else if from.details != to.details {
        "Project details".into()
    } else if from.resource_size_cap_bytes != to.resource_size_cap_bytes {
        "Resource size cap".into()
    } else if from.camera != to.camera || from.detail_views != to.detail_views {
        "Saved camera".into()
    } else if from.texture_limit != to.texture_limit || from.map_limits != to.map_limits {
        "Texture size limits".into()
    } else {
        for (label, before, after) in [
            ("Draft autosave", !from.disable_draft_autosave, !to.disable_draft_autosave),
            ("Linked assets", from.link_assets, to.link_assets),
            ("Review duplicates", from.review_duplicates, to.review_duplicates),
            ("Auto-compress imports", from.auto_compress_imports, to.auto_compress_imports),
            ("Keep IDs on removal", from.keep_ids_on_remove, to.keep_ids_on_remove),
            ("Reuse empty IDs", from.fill_reserved_ids, to.fill_reserved_ids),
            ("Group folders", from.group_folders, to.group_folders),
            ("Category folders", from.category_folders, to.category_folders),
            ("Clothes dump", from.clothes_dump, to.clothes_dump),
        ] {
            if before != after {
                return format!("{label} · {}", if after { "On" } else { "Off" });
            }
        }
        "Project settings or artwork".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(project: &Project) -> HistoryEntry {
        HistoryEntry::Project(Box::new(Snapshot::capture(project, None)))
    }

    #[test]
    fn history_names_the_target_setting_for_undo_and_redo() {
        let mut edited = Project::default();
        let before = Snapshot::capture(&edited, None);
        edited.disable_draft_autosave = true;
        assert_eq!(describe(&edited, edited.items.iter(), &before), "Draft autosave · On");
        let redo = before.exchange(&mut edited);
        assert_eq!(describe(&edited, edited.items.iter(), &redo), "Draft autosave · Off");
        let before = Snapshot::capture(&edited, None);
        edited.addon = true;
        assert_eq!(describe(&edited, edited.items.iter(), &before), "Replacement mode");
    }

    #[test]
    fn both_stacks_round_trip_only_for_the_exact_save() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("history.bin");
        let mut p = Project::default();
        let first = step(&p);
        p.female = true;
        let second = step(&p);
        p.addon = true;
        assert_eq!(save(&file, b"abc", &[first, second], &[step(&p)])?, 3);
        assert!(fs::read(&file)?.starts_with(PROJECT_ONLY));
        let [undo, redo] = load(&file, b"abc")?;
        assert_eq!((undo.len(), redo.len()), (2, 1));
        assert!(!undo[0].snapshot().unwrap().metadata.female);
        assert!(undo[1].snapshot().unwrap().metadata.female);
        assert!(redo[0].snapshot().unwrap().metadata.addon);
        assert!(load(&file, b"abd")?.iter().all(Vec::is_empty));
        let mut bytes = fs::read(&file)?;
        bytes.pop();
        fs::write(&file, bytes)?;
        assert!(load(&file, b"abc").is_err());
        Ok(())
    }

    #[test]
    fn outfit_steps_preserve_order_bytes_and_conflicts_on_restart() -> Result<()> {
        use crate::outfit::{digest, library};
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("history.bin");
        let project = tmp.path().join("demo.vcloth");
        let old = library::path(&project, "Work")?;
        let new = library::path(&project, "Uniform")?;
        let mut staged = tempfile::NamedTempFile::new()?;
        let original = b"\0\n\xffoutfit";
        staged.write_all(original)?;
        let create = library::history::publish(&project, "Work", staged, None)?;
        let hash = digest(&old)?;
        let rename = library::rename::rename(&project, "Work", "Uniform", &hash)?;
        let mut delete = library::history::delete(&project, "Uniform", &hash)?;
        delete.exchange(&project)?;
        let undo = [
            HistoryEntry::Look(create),
            step(&Project::default()),
            HistoryEntry::Rename(rename),
        ];
        assert_eq!(
            save(&file, b"abc", &undo, &[HistoryEntry::Look(delete)])?,
            4
        );
        assert!(fs::read(&file)?.starts_with(MAGIC));
        let [mut undo, mut redo] = load(&file, b"abc")?;
        let Some(HistoryEntry::Look(mut delete)) = redo.pop() else {
            panic!()
        };
        fs::write(&new, b"edited elsewhere")?;
        assert!(delete.exchange(&project).is_err());
        assert_eq!(fs::read(&new)?, b"edited elsewhere");
        fs::write(&new, original)?;
        delete.exchange(&project)?;
        assert!(!new.exists());
        undo.push(HistoryEntry::Look(delete));
        save(&file, b"abc", &undo, &[])?;
        let [mut undo, _] = load(&file, b"abc")?;
        let Some(HistoryEntry::Look(mut delete)) = undo.pop() else {
            panic!()
        };
        assert!(delete.exchange(&tmp.path().join("other.vcloth")).is_err());
        delete.exchange(&project)?;
        assert_eq!(fs::read(&new)?, original);
        let Some(HistoryEntry::Rename(mut rename)) = undo.pop() else {
            panic!()
        };
        assert_eq!(rename.summary(), "Rename outfit · Uniform → Work");
        fs::write(&old, b"occupied")?;
        assert!(rename.exchange(&project).is_err());
        assert_eq!(fs::read(&old)?, b"occupied");
        fs::remove_file(&old)?;
        rename.exchange(&project)?;
        assert_eq!(rename.summary(), "Rename outfit · Work → Uniform");
        assert_eq!(fs::read(&old)?, original);
        assert!(matches!(undo.pop(), Some(HistoryEntry::Project(_))));
        let Some(HistoryEntry::Look(mut create)) = undo.pop() else {
            panic!()
        };
        create.exchange(&project)?;
        assert!(!old.exists());
        save(
            &file,
            b"abc",
            &[],
            &[HistoryEntry::Rename(rename), HistoryEntry::Look(create)],
        )?;
        let [_, mut redo] = load(&file, b"abc")?;
        let Some(HistoryEntry::Look(mut create)) = redo.pop() else {
            panic!()
        };
        create.exchange(&project)?;
        let Some(HistoryEntry::Rename(mut rename)) = redo.pop() else {
            panic!()
        };
        rename.exchange(&project)?;
        assert_eq!(fs::read(new)?, original);
        Ok(())
    }

    #[test]
    fn optimised_model_links_survive_reload_and_redo_after_row_removal() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("history.bin");
        let mut project = Project::default();
        for name in ["first", "removed", "original", "managed"] {
            let path = tmp.path().join(format!("{name}.ydd"));
            fs::write(&path, name)?;
            project.items.push(Item {
                model: path.display().to_string(),
                ..Default::default()
            });
        }
        let managed = project.items.pop().unwrap();
        let original = project.items[2].model.clone();
        let mut step = Snapshot::capture(&project, None);
        step.model_links = vec![[1, 2]];
        project.items.remove(1);
        project.items[1] = managed.clone();
        save(
            &file,
            b"save",
            &[HistoryEntry::Project(Box::new(step))],
            &[],
        )?;
        assert!(fs::read(&file)?.starts_with(MODEL_LINKS));
        // The target row is valid but row 1 is absent in a one-row source.
        assert!(read_history(&file, b"save", &mut Vec::new(), 1).is_err());
        let [mut undo, _] = read_history(&file, b"save", &mut Vec::new(), project.items.len())?;
        let Some(HistoryEntry::Project(step)) = undo.pop() else {
            panic!()
        };
        assert_eq!(step.wardrobe_paths(&project)[&managed.model], original);
        let redo = step.exchange(&mut project);
        save(
            &file,
            b"next",
            &[],
            &[HistoryEntry::Project(Box::new(redo))],
        )?;
        let [_, mut redo] = read_history(&file, b"next", &mut Vec::new(), project.items.len())?;
        let Some(HistoryEntry::Project(step)) = redo.pop() else {
            panic!()
        };
        assert_eq!(step.wardrobe_paths(&project)[&original], managed.model);
        Ok(())
    }

    #[test]
    fn malformed_optimisation_links_cannot_redirect_favourites() {
        for bad in [
            vec![[usize::MAX, 1]],
            vec![[0, 0], [0, 1]],
            vec![[0, 1], [1, 1]],
            vec![[0, 1], [2, 2]],
            vec![[0, 2]],
            vec![[2, 1]],
        ] {
            assert!(!valid_model_links(&bad, 3, 4));
            let reversed: Vec<_> = bad.iter().map(|&[a, b]| [b, a]).collect();
            assert!(!valid_model_links(&reversed, 4, 3));
        }
        assert!(!valid_model_links(&[[0, 1]], 2, 2));
        assert!(valid_model_links(&[[0, 0], [2, 3]], 3, 4));
        assert!(valid_model_links(&[[0, 0], [3, 2]], 4, 3));
    }

    #[test]
    fn previous_version_history_remains_readable() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("history.bin");
        let raw = serde_json::to_vec(&(Project::default(), Vec::<Item>::new()))?;
        let v3 = serde_json::to_vec(&(Project::default(), Vec::<Item>::new(), AssetStamps::new()))?;
        write_old_step(&file, PROJECT_ONLY, &v3)?;
        assert_eq!(load(&file, b"save")?[0].len(), 1);
        write_old_step(&file, LEGACY, &raw)?;
        let [undo, redo] = load(&file, b"save")?;
        assert_eq!((undo.len(), redo.len()), (1, 0));
        Ok(())
    }

    fn write_old_step(file: &Path, version: &[u8; 8], raw: &[u8]) -> Result<()> {
        let data = lz4_flex::block::compress(raw);
        let mut bytes = version.to_vec();
        bytes.extend(Sha256::digest(b"save"));
        bytes.push(0);
        bytes.extend((raw.len() as u32).to_le_bytes());
        bytes.extend((data.len() as u32).to_le_bytes());
        bytes.extend(Sha256::digest(&raw));
        bytes.extend(data);
        bytes.push(2);
        fs::write(file, bytes)?;
        Ok(())
    }

    #[test]
    fn metadata_only_journal_still_checks_size_and_time() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("history.bin");
        let path = tmp.path().join("old.ydd");
        fs::write(&path, b"first")?;
        let item = Item {
            model: path.display().to_string(),
            ..Default::default()
        };
        let stamp = asset_stamp(&path)?;
        let old = HashMap::from([(path.clone(), Some((stamp.size, stamp.modified)))]);
        let raw = serde_json::to_vec(&(Project::default(), vec![item], old))?;
        write_old_step(&file, METADATA_ONLY, &raw)?;
        assert_eq!(load(&file, b"save")?[0].len(), 1);
        fs::write(&path, b"longer")?;
        assert!(load(&file, b"save")?[0].is_empty());
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn preserved_metadata_does_not_hide_an_edit_or_replacement() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("history.bin");
        let path = tmp.path().join("shirt.ydd");
        let mut linked = Project::default();
        linked.items.push(Item {
            model: path.display().to_string(),
            ..Default::default()
        });
        for replace in [false, true] {
            fs::write(&path, b"first")?;
            let before = asset_stamp(&path)?;
            if before.version.is_none() {
                eprintln!("Volume has no file change journal");
                return Ok(());
            }
            save(&file, b"save", &[step(&linked)], &[step(&linked)])?;
            assert_eq!(load(&file, b"save")?[0].len(), 1);
            if replace {
                fs::rename(&path, tmp.path().join("original.ydd"))?;
            }
            fs::write(&path, b"other")?;
            File::options()
                .write(true)
                .open(&path)?
                .set_modified(before.modified)?;
            let after = asset_stamp(&path)?;
            assert_eq!((before.size, before.modified), (after.size, after.modified));
            assert_ne!(before.version, after.version);
            let mut warnings = Vec::new();
            let stacks = read_history(&file, b"save", &mut warnings, linked.items.len())?;
            assert!(stacks.iter().all(Vec::is_empty));
            assert_eq!(warnings.len(), 2);
        }
        Ok(())
    }

    #[test]
    fn replacement_blocks_only_history_that_depends_on_the_old_file() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("history.bin");
        let path = tmp.path().join("shirt.ydd");
        fs::write(&path, b"first")?;
        File::options()
            .write(true)
            .open(&path)?
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(10))?;
        let clean = Project::default();
        let mut linked = clean.clone();
        linked.items.push(Item {
            model: path.display().to_string(),
            ..Default::default()
        });
        save(
            &file,
            b"save",
            &[step(&linked), step(&linked), step(&clean)],
            &[step(&clean)],
        )?;
        assert_eq!(load(&file, b"save")?[0].len(), 3);
        fs::write(&path, b"other")?;
        let mut warnings = Vec::new();
        let [undo, redo] = read_history(&file, b"save", &mut warnings, 0)?;
        assert_eq!((undo.len(), redo.len()), (1, 1));
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("Undo stops at step 2") && warnings[0].contains("shirt.ydd"));
        assert_eq!(fs::read(&path)?, b"other");
        Ok(())
    }

    #[test]
    fn shared_asset_stamps_survive_a_blocked_stack() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("history.bin");
        let model = tmp.path().join("shirt.ydd");
        fs::write(&model, b"model")?;
        let mut p = Project::default();
        p.items.push(Item {
            model: model.display().to_string(),
            ..Default::default()
        });
        let mut bad = p.clone();
        bad.items[0]
            .textures
            .push(tmp.path().join("lost.ytd").display().to_string());
        save(&file, b"save", &[step(&bad)], &[step(&p)])?;
        let [undo, redo] = load(&file, b"save")?;
        assert_eq!((undo.len(), redo.len()), (0, 1));
        Ok(())
    }

    #[test]
    fn missing_assets_stop_only_the_affected_stack() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("history.bin");
        let p = Project::default();
        let mut missing = p.clone();
        missing.items.push(Item {
            model: tmp.path().join("lost.ydd").display().to_string(),
            ..Default::default()
        });
        save(
            &file,
            b"save",
            &[step(&p), step(&missing), step(&p)],
            &[step(&p)],
        )?;
        let [undo, redo] = load(&file, b"save")?;
        assert_eq!((undo.len(), redo.len()), (1, 1));
        Ok(())
    }

    #[test]
    fn order_recovery_copies_across_drives_and_skip_stale_or_invalid_files() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("test.vcloth");
        let draft = project::draft_path(&path);
        let local = pending_file(tmp.path());
        let write = |file: &Path, seconds| -> Result<()> {
            let mut out = File::create(file)?;
            out.write_all(b"{}")?;
            out.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds))?;
            Ok(())
        };
        write(&path, 100)?;
        write(&draft, 200)?;
        write(&local, 300)?;
        write(&tmp.path().join("other.pending"), 400)?;
        let list = || candidates(&path, true, Some(tmp.path()));
        assert_eq!(list()?, [local.as_path(), draft.as_path()]);
        write(&draft, 400)?;
        assert_eq!(list()?, [draft.as_path(), local.as_path()]);
        write(&path, 300)?;
        assert_eq!(list()?, [draft]);
        Ok(())
    }

    #[test]
    fn inventory_finds_offline_projects_and_rejects_replaced_copies() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let source = tmp.path().join("offline").join("test.vcloth");
        let key = Sha256::digest(source.as_os_str().as_encoded_bytes());
        let dir = tmp.path().join(format!("{key:x}"));
        let file = fallback(&dir, &None, Project::default(), &HashSet::new())?;
        fs::write(dir.join("source.json"), serde_json::to_vec(&source)?)?;
        let list = inventory(tmp.path(), &[])?;
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].label, source.display().to_string());
        assert!(list[0].capture()?.is_some());
        let mut bytes = fs::read(&file)?;
        bytes[0] ^= 1;
        fs::write(&file, bytes)?;
        assert!(list[0].capture().is_err());
        Ok(())
    }

    #[test]
    fn unreadable_siblings_do_not_hide_valid_recovery_files() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path().join("a".repeat(64));
        let valid = fallback(&dir, &None, Project::default(), &HashSet::new())?;
        let broken = dir.join(format!("{}.pending", uuid::Uuid::new_v4()));
        fs::write(&broken, b"")?;
        let list = inventory(tmp.path(), &[])?;
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].file, valid);
        assert!(list[0].capture()?.is_some());
        assert!(!list[1].available());
        fs::copy(&valid, &broken)?;
        assert!(list[1].capture().is_err());
        assert!(inventory(tmp.path(), &[])?.iter().all(LocalCopy::available));
        Ok(())
    }

    #[test]
    fn unavailable_assets_can_be_reconnected_before_recovery() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let asset = tmp.path().join("drive").join("dress.ydd");
        let mut p = Project::default();
        p.items.push(Item {
            model: asset.display().to_string(),
            ..Default::default()
        });
        let file = fallback(tmp.path(), &None, p.clone(), &HashSet::new())?;
        let captured = capture_standalone(&file)?;
        assert!(recover(&file).err().unwrap().is::<project::MissingAsset>());
        let moved = tmp.path().join("replacement");
        fs::create_dir(&moved)?;
        fs::write(moved.join("dress.ydd"), b"model")?;
        let (repaired, count) = recover_local(&captured, std::slice::from_ref(&moved))?;
        assert_eq!(count, 1);
        assert_eq!(fs::read(&repaired.items[0].model)?, b"model");
        assert!(project::stamp_matches(&file, &captured)?);
        assert!(!asset.exists());
        fs::create_dir(tmp.path().join("drive"))?;
        fs::write(&asset, b"model")?;
        assert_eq!(recover(&file)?.items, p.items);
        p.female = true;
        assert_eq!(
            fallback(tmp.path(), &None, p.clone(), &HashSet::new())?,
            file
        );
        assert!(recover(&file)?.female);
        Ok(())
    }

    #[test]
    fn orphan_recovery_cannot_claim_a_new_project_at_the_same_path() -> Result<()> {
        let root = tempfile::tempdir()?;
        let file = fallback(root.path(), &None, Project::default(), &HashSet::new())?;
        let saved = root.path().join("wardrobe.vcloth");
        let original = capture_local(&file, &None)?;
        fs::write(&saved, br#"{"catalog_tags":["replacement"]}"#)?;
        let error = capture_local(&file, &project::stamp(&saved)?).unwrap_err();
        assert!(error.to_string().contains("Recover local edits"));
        assert!(project::stamp_matches(&file, &original)?);
        recover_local(&original, &[])?;
        Ok(())
    }

    #[test]
    fn reconnected_project_must_match_emergency_base_before_startup_recovery() -> Result<()> {
        let local = tempfile::tempdir()?;
        let drive = local.path().join("drive");
        let path = drive.join("pack.vcloth");
        fs::create_dir(&drive)?;
        fs::write(&path, br#"{"catalog_tags":["A"]}"#)?;
        let original = project::stamp(&path)?;
        fs::rename(&drive, local.path().join("offline"))?;
        let edits = Project {
            catalog_tags: vec!["edited".into()],
            ..Default::default()
        };
        let file = fallback(local.path(), &original, edits, &HashSet::new())?;
        assert!(!drive.exists());
        let pending = fs::read(&file)?;
        fs::create_dir(&drive)?;
        let replacement = br#"{"catalog_tags":["B"]}"#;
        fs::write(&path, replacement)?;
        let changed = project::stamp(&path)?;
        let error = capture_local(&file, &changed).unwrap_err();
        assert!(error.to_string().contains("Recover local edits"));
        assert_eq!(fs::read(&file)?, pending);
        assert_eq!(fs::read(&path)?, replacement);
        assert_eq!(recover(&file)?.catalog_tags, ["edited"]);
        let matched = capture_local(&file, &original)?;
        assert_eq!(recover_local(&matched, &[])?.0.catalog_tags, ["edited"]);
        // Older pending copies have no baseline. They remain readable.
        fs::write(&file, br#"{"catalog_tags":["legacy"]}"#)?;
        let legacy = capture_local(&file, &original)?;
        assert_eq!(recover_local(&legacy, &[])?.0.catalog_tags, ["legacy"]);
        Ok(())
    }

    #[test]
    fn emergency_copy_preserves_generated_files_without_opening_the_offline_drive() -> Result<()> {
        let local = tempfile::tempdir()?;
        let scratch = tempfile::tempdir()?;
        let generated = scratch.path().join("colour.ytd");
        fs::write(&generated, b"generated")?;
        let model = local.path().join("offline/shirt.ydd");
        let mut p = Project::default();
        p.items.push(Item {
            model: model.display().to_string(),
            textures: vec![generated.display().to_string(); 2],
            ..Default::default()
        });
        let roots = HashSet::from([scratch.path().to_owned()]);
        let file = fallback(local.path(), &None, p.clone(), &roots)?;
        let original = fs::read(&file)?;
        assert!(!model.parent().unwrap().exists());
        drop(scratch);
        assert!(fallback(local.path(), &None, p, &roots).is_err());
        assert_eq!(fs::read(&file)?, original);
        fs::create_dir(model.parent().unwrap())?;
        fs::write(&model, b"model")?;
        let recovered = recover(&file)?;
        let paths = &recovered.items[0].textures;
        assert_eq!(paths[0], paths[1]);
        assert_eq!(fs::read(&paths[0])?, b"generated");
        Ok(())
    }

    #[test]
    fn detects_same_length_replacements_and_drive_loss_without_writes() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path().join("drive");
        fs::create_dir(&dir)?;
        let path = dir.join("test.vcloth");
        fs::write(&path, b"one")?;
        let stamp = project::stamp(&path)?;
        assert!(disk_warning(&path, &stamp).is_none());
        fs::write(&path, b"two")?;
        assert!(disk_warning(&path, &stamp).unwrap().contains("externally"));
        assert_eq!(fs::read(&path)?, b"two");
        fs::remove_file(&path)?;
        assert!(disk_warning(&path, &stamp).unwrap().contains("moved"));
        fs::remove_dir(&dir)?;
        assert!(disk_warning(&path, &stamp).unwrap().contains("Reconnect"));
        assert!(!dir.exists());
        Ok(())
    }
}
