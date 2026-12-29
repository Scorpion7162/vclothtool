pub(crate) mod shop_recovery;
mod summaries;
#[cfg(windows)]
mod watched;
#[cfg(windows)]
pub(crate) use watched::Watched;
#[cfg(not(windows))]
#[derive(Default)]
pub(crate) struct Watched {
    pub(crate) complete: bool,
}
#[cfg(not(windows))]
impl Watched {
    pub(crate) fn confirm_unchanged(&mut self) -> bool {
        false
    }
}
#[path = "sound_recovery.rs"]
mod sound_recovery;
use crate::project::Project;
use anyhow::{Context, Result};
use sha2::{Digest, Sha256};
pub use sound_recovery::{Recovery, recovery_plan};
use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek},
    path::Path,
};

// Loose copies and the Enhanced half of paired resources must not cast extra votes.
fn recovery_roots(folder: &Path) -> Result<Vec<std::path::PathBuf>> {
    anyhow::ensure!(
        crate::project::store::unlinked(folder)?.is_some_and(|m| m.is_dir()),
        "Choose a local resource folder"
    );
    let mut roots = Vec::new();
    let mut walk = walkdir::WalkDir::new(folder)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter();
    while let Some(entry) = walk.next() {
        crate::progress::checkpoint()?;
        let entry = entry?;
        if !entry.file_type().is_dir() {
            continue;
        }
        let path = entry.path();
        if !crate::project::source_entry(&entry) {
            walk.skip_current_dir();
        } else if let Some((legacy, _)) = crate::project::paired_roots(path)? {
            crate::pack::read_manifest(&legacy)?;
            roots.push(legacy);
            walk.skip_current_dir();
        } else if path.join("fxmanifest.lua").is_file() || path.join("__resource.lua").is_file() {
            walk.skip_current_dir();
            if path.join("stream").is_dir() {
                crate::pack::read_manifest(path)?;
                roots.push(path.to_owned());
            }
        }
    }
    anyhow::ensure!(
        !roots.is_empty(),
        "No FiveM resources with a stream folder found"
    );
    Ok(roots)
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct AlternateSource {
    /// One-based, matching the number shown in the editor.
    pub number: usize,
    pub path: String,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Finding {
    // Keep the historical numeric item field in reports for existing clients.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub project_level: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alternate: Option<AlternateSource>,
    pub item: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variation: Option<usize>,
    pub asset: String,
    pub fatal: bool,
    pub detail: String,
}

impl Finding {
    pub(crate) fn duplicate_peer(&self) -> Option<usize> {
        let text = self
            .detail
            .strip_prefix("Identical model and textures to #")
            .or_else(|| self.detail.strip_prefix("Same model as #"))?;
        text.split(['.', ' '])
            .next()?
            .parse::<usize>()
            .ok()?
            .checked_sub(1)
    }

    pub(crate) fn linked_to(&self, items: &[crate::pack::Item]) -> bool {
        !self.project_level
            && items.get(self.item).is_some_and(|item| {
                item.model == self.asset
                    && self.duplicate_peer().is_none_or(|peer| {
                        items
                            .get(peer)
                            .is_some_and(|other| assignment(other) == assignment(item))
                    })
                    && self.alternate.as_ref().is_none_or(|source| {
                        source
                            .number
                            .checked_sub(1)
                            .and_then(|n| item.alternates.get(n))
                            == Some(&source.path)
                    })
            })
    }

    pub(crate) fn remap(&mut self, indices: &[usize]) {
        if !self.project_level
            && let Some(&original) = indices.get(self.item)
        {
            // The peer in the displayed warning uses a one-based row from the
            // same filtered build plan. Remap both ends before showing Compare.
            if let Some(peer) = self.duplicate_peer()
                && let Some(&source) = indices.get(peer)
            {
                self.detail =
                    self.detail
                        .replacen(&format!("#{}", peer + 1), &format!("#{}", source + 1), 1);
            }
            self.item = original;
        }
    }

    pub(crate) fn source_asset(&self) -> &str {
        self.alternate.as_ref().map_or(&self.asset, |a| &a.path)
    }

    pub fn message(&self) -> String {
        if let Some(source) = &self.alternate {
            return format!(
                "Alternate {} · {} · {}",
                source.number, source.path, self.detail
            );
        }
        if self.detail.contains(&self.asset) {
            self.detail.clone()
        } else {
            format!("{} · {}", self.asset, self.detail)
        }
    }
}
#[derive(Clone, Copy)]
pub(crate) struct TextureLimits(pub [u32; 3]);
impl Project {
    pub(crate) fn check_limits(&self) -> TextureLimits {
        TextureLimits(
            self.map_limits
                .map(|value| value.or(self.texture_limit).unwrap_or(1024)),
        )
    }
}
impl From<u32> for TextureLimits {
    fn from(limit: u32) -> Self {
        Self([limit; 3])
    }
}
impl Default for TextureLimits {
    fn default() -> Self {
        Self::from(1024)
    }
}

pub(crate) fn digest(path: &str) -> Result<[u8; 32]> {
    let _t = crate::profile::span("digest.standalone");
    let mut file = File::open(path)?;
    let mut hash = Sha256::new();
    crate::progress::copy(&mut file, &mut hash)?;
    Ok(hash.finalize().into())
}
pub(crate) fn resource(path: &str, ext: &str) -> Result<()> {
    resource_size(path, ext).map(|_| ())
}

// Reject known swapped Legacy containers without classifying unfamiliar versions.
pub(crate) fn check_legacy_kind(header: &[u8; 16], ext: &str) -> Result<()> {
    match (ext, u32::from_le_bytes(header[4..8].try_into()?)) {
        ("ydd", 13) => anyhow::bail!("Expected a YDD model, found a YTD texture dictionary"),
        ("ytd", 165) => anyhow::bail!("Expected a YTD texture dictionary, found a drawable"),
        _ => Ok(()),
    }
}

fn legacy_sizes(header: &[u8; 16]) -> (u64, u64) {
    let system = crate::preview::page_size(u32::from_le_bytes(header[8..12].try_into().unwrap()));
    let graphics = crate::preview::page_size(u32::from_le_bytes(header[12..].try_into().unwrap()));
    (system, system + graphics)
}

pub(crate) fn legacy_version_warning(header: &[u8; 16]) -> Option<String> {
    let version = u32::from_le_bytes(header[4..8].try_into().unwrap());
    (!matches!(version, 13 | 165)).then(|| {
        format!("Unrecognised RSC7 version {version}. Confirm the target game edition before using this asset.")
    })
}

// RSC7 uses two 28-bit page address spaces. Bound work even for forged headers.
pub(crate) fn check_legacy_stream(reader: impl Read, header: &[u8; 16]) -> Result<()> {
    let (system, expected) = legacy_sizes(header);
    anyhow::ensure!(system >= 64, "Missing system pages");
    let pages = flate2::read::DeflateDecoder::new(reader).take(expected.min(512 << 20) + 1);
    let actual = crate::progress::copy(pages, std::io::sink())?;
    anyhow::ensure!(actual <= 512 << 20, "Resource exceeds the 512 MiB validation limit");
    anyhow::ensure!(actual >= expected, "Truncated resource");
    anyhow::ensure!(actual == expected, "Resource exceeds its declared size");
    Ok(())
}

// On a preview size rejection the decoder has not read any compressed bytes.
pub(crate) fn check_legacy_decode<T>(
    header: &[u8; 16],
    decoded: &Result<T>,
    reader: impl Read,
) -> Result<Option<String>> {
    let warning = legacy_version_warning(header);
    let Err(error) = decoded else { return Ok(warning) };
    if let Some(warning) = warning {
        return Ok(Some(format!("{warning} Legacy preview could not decode it ({error}).")));
    }
    let (_, expected) = legacy_sizes(header);
    if expected <= crate::preview::MAX_RESOURCE_BYTES {
        anyhow::bail!("Invalid Legacy payload ({error})");
    }
    check_legacy_stream(reader, header).map_err(|e| anyhow::anyhow!("Invalid Legacy payload ({e})"))?;
    Ok(Some("Compressed payload checked. Preview and content checks skipped above 256 MiB. Inspect this asset in game.".into()))
}

fn resource_size(path: &str, ext: &str) -> Result<u64> {
    let p = Path::new(path);
    anyhow::ensure!(
        p.extension().is_some_and(|s| s.eq_ignore_ascii_case(ext)),
        "Expected .{ext}"
    );
    let mut f = File::open(p)?;
    let mut header = [0; 16];
    f.read_exact(&mut header)?;
    let size = f.seek(std::io::SeekFrom::End(0))?;
    anyhow::ensure!(
        &header[..4] == b"RSC7" && size > 16,
        "Invalid Legacy RSC7 header or missing payload"
    );
    check_legacy_kind(&header, ext)?;
    Ok(size)
}

#[derive(Clone, Copy, Default)]
pub struct SourceTotals {
    pub references: usize,
    pub bytes: u64,
}
impl SourceTotals {
    fn record(&mut self, size: u64) {
        self.references += 1;
        self.bytes = self.bytes.saturating_add(size);
    }
}
#[derive(Clone, Default)]
struct Inspection {
    watchable: bool,
    size: u64,
    hash: Option<[u8; 32]>,
    issue: Option<(bool, String)>,
    advice_only: bool,
    // Only the three largest embedded map dimensions survive mesh validation.
    // These are independent of the user's current warning thresholds.
    mesh: Option<std::sync::Arc<crate::preview::MeshInspection>>,
    maps: Option<std::sync::Arc<crate::preview::TextureInspection>>,
}
// The file ID distinguishes replacements. The NTFS update sequence number also
// changes on in-place edits that preserve both size and modification time.
#[cfg(windows)]
pub(crate) fn file_version(file: &File) -> Option<((u32, u64, i64), bool)> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle},
        System::{
            IO::DeviceIoControl,
            Ioctl::{FSCTL_READ_FILE_USN_DATA, USN_RECORD_V2},
        },
    };
    let handle = HANDLE(file.as_raw_handle());
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    let mut bytes = [0u8; 1024];
    let mut len = 0;
    // The handle stays open for both synchronous calls. The variable-length record
    // may be unaligned, and only its fixed V2 prefix is used.
    unsafe {
        GetFileInformationByHandle(handle, &mut info).ok()?;
        if info.dwFileAttributes
            & windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT.0
            != 0
        {
            return None;
        }
        DeviceIoControl(
            handle,
            FSCTL_READ_FILE_USN_DATA,
            None,
            0,
            Some(bytes.as_mut_ptr().cast()),
            bytes.len() as u32,
            Some(&mut len),
            None,
        )
        .ok()?;
        if (len as usize) < size_of::<USN_RECORD_V2>() {
            return None;
        }
        let record = bytes.as_ptr().cast::<USN_RECORD_V2>().read_unaligned();
        (record.MajorVersion == 2 && record.Usn > 0).then_some((
            (
                info.dwVolumeSerialNumber,
                record.FileReferenceNumber,
                record.Usn,
            ),
            info.nNumberOfLinks == 1,
        ))
    }
}

impl Inspection {
    fn cacheable(&self) -> bool {
        self.hash.is_some()
            && (self.issue.is_none() || self.advice_only)
            && self.maps.as_ref().is_none_or(|maps| maps.cacheable())
    }

    fn with_limits(mut self, limit: TextureLimits) -> Self {
        if let Some(maps) = &self.maps {
            let warning = maps.warning(limit);
            self.advice_only = warning.as_ref().is_some_and(|(_, advice)| *advice);
            self.issue = warning.map(|(message, _)| (false, message));
        } else if let Some(mesh) = &self.mesh {
            self.issue = mesh.embedded_size_warning(limit).map(|text| (false, text));
            self.advice_only = self.issue.is_some();
        }
        self
    }

    #[cfg(test)]
    fn read(path: &str, ext: &'static str, limit: TextureLimits, interactive: bool) -> Self {
        Self::read_cached(path, ext, limit, interactive, None, None)
    }

    fn read_cached(
        path: &str,
        ext: &'static str,
        limit: TextureLimits,
        interactive: bool,
        summaries: Option<&summaries::Index>,
        _watched: Option<&Watched>,
    ) -> Self {
        #[cfg(windows)]
        if let Some(hit) = _watched.and_then(|watch| watch.get(path, ext)) {
            return hit;
        }
        let _asset = crate::profile::span(ext);
        let opened = (|| -> Result<_> {
            anyhow::ensure!(
                Path::new(path)
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case(ext)),
                "Expected .{ext}"
            );
            let _t = crate::profile::span("open.stat");
            // Only use journal versions when no concurrent writer can change the file.
            #[cfg(windows)]
            if interactive && ext != "yld" {
                use std::os::windows::fs::OpenOptionsExt;
                // Check the directory entry itself. Reparse points and unsupported
                // journal versions fall through to a normal, uncached read.
                if let Ok(f) = File::options()
                    .read(true)
                    .share_mode(1)
                    .custom_flags(
                        windows::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT.0,
                    )
                    .open(path)
                    && let Some(version) = file_version(&f)
                {
                    return Ok((f, Some(version)));
                }
            }
            Ok((File::open(path)?, None))
        })();
        let (f, version) = match opened {
            Ok(pair) => pair,
            Err(e) => return Self::evaluate(path, ext, limit, Err(e)),
        };
        use std::sync::{LazyLock, Mutex};
        type Key = ((u32, u64, i64), &'static str);
        // Different files need not queue behind one process-wide lock on every hit.
        // Use the file reference to keep a stable shard across in-place edits.
        const SHARDS: usize = 32;
        type Shard = Mutex<HashMap<Key, Inspection>>;
        static CHECKED: LazyLock<[Shard; SHARDS]> = LazyLock::new(Default::default);
        let reusable = |mut inspection: Inspection| {
            inspection.watchable =
                version.is_some_and(|(_, single_link)| single_link) && inspection.cacheable();
            inspection
        };
        let lookup = version.map(|(v, _)| {
            let shard = &CHECKED[v.1 as usize % SHARDS];
            (shard, (v, ext))
        });
        if let Some((shard, key)) = lookup {
            let hit = shard
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&key)
                .cloned();
            if let Some(hit) = hit {
                return reusable(hit.with_limits(limit));
            }
        }
        let size = match f.metadata() {
            Ok(meta) => meta.len(),
            Err(e) => return Self::evaluate(path, ext, limit, Err(e.into())),
        };
        let result = Self::inspect_file(path, ext, limit, f, size, summaries);
        if let Some((shard, key)) = lookup
            && result.cacheable()
        {
            let mut checked = shard.lock().unwrap_or_else(|e| e.into_inner());
            if checked.len() >= 131072 / SHARDS {
                checked.clear();
            }
            checked.insert(key, result.clone());
        }
        reusable(result)
    }

    fn inspect_file(
        path: &str,
        ext: &'static str,
        limit: TextureLimits,
        mut f: File,
        size: u64,
        summaries: Option<&summaries::Index>,
    ) -> Self {
        if ext == "yld" || !(16..=8 << 20).contains(&size) {
            let inspected = Self::evaluate(
                path,
                ext,
                limit,
                crate::preview::Resource::stream_audited(f, size, ext),
            );
            if let Some(hash) = inspected.hash {
                crate::snapshot::record_digest(path, hash);
            }
            return inspected;
        }
        let bytes = (|| -> Result<_> {
            let _read = crate::profile::span("io.read");
            let mut bytes = vec![0; size as usize];
            f.read_exact(&mut bytes)?;
            anyhow::ensure!(f.read(&mut [0])? == 0, "Asset grew");
            let _header = crate::profile::span("header");
            anyhow::ensure!(
                bytes.len() > 16 && bytes.starts_with(b"RSC7"),
                "Invalid Legacy RSC7 header or missing payload"
            );
            check_legacy_kind(bytes[..16].try_into()?, ext)?;
            Ok(bytes)
        })();
        drop(f);
        let bytes = match bytes {
            Ok(bytes) => bytes,
            Err(e) => return Self::evaluate(path, ext, limit, Err(e)),
        };
        use std::sync::{LazyLock, Mutex};
        type Key = ([u8; 32], &'static str);
        static MEMO: LazyLock<Mutex<HashMap<Key, Inspection>>> = LazyLock::new(Default::default);
        let hash = {
            let _t = crate::profile::span("sha.update");
            Sha256::digest(&bytes).into()
        };
        let bytes = crate::snapshot::remember(path, hash, bytes);
        let key = (hash, ext);
        if let Some(hit) = MEMO
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
            .cloned()
        {
            let _hit = crate::profile::span("memo.hit");
            return hit.with_limits(limit);
        }
        // Only the interactive workload passes saved summaries. Do not add
        // these hits to MEMO, which is also used by builds and verification.
        let header = bytes[..16].try_into().unwrap();
        if let Some(hit) = summaries.and_then(|index| index.get(&key))
            && legacy_version_warning(&header).is_none()
        {
            let _hit = crate::profile::span("summary.hit");
            let mut hit = hit.clone();
            hit.size = size;
            return hit.with_limits(limit);
        }
        let resource = crate::preview::Resource::decode_audit(&bytes[16..], header, ext);
        let warning = match check_legacy_decode(&header, &resource, &bytes[16..]) {
            Ok(warning) => warning,
            Err(error) => return Self::evaluate(path, ext, limit, Err(error)),
        };
        let audited = crate::preview::AuditedResource {
            size: bytes.len() as u64,
            hash: resource.is_ok().then_some(hash),
            resource,
            warning,
        };
        let result = Self::evaluate(path, ext, limit, Ok(audited));
        if result.cacheable() {
            let mut memo = MEMO.lock().unwrap_or_else(|e| e.into_inner());
            if memo.len() < 131072 {
                memo.insert(key, result.clone());
            }
        }
        result
    }
    fn evaluate(
        path: &str,
        ext: &str,
        limit: TextureLimits,
        opened: Result<crate::preview::AuditedResource>,
    ) -> Self {
        let mut maps = None;
        let mut mesh = None;
        let mut warning = None;
        let (size, hash, issue) = match opened {
            Err(e) => (
                0,
                None,
                Some((
                    true,
                    format!("{path} — {e}. Replace or reimport this file."),
                )),
            ),
            Ok(audited) => {
                warning = audited.warning;
                let issue = if warning.is_some() && audited.resource.is_err() {
                    None
                } else if ext == "ytd" {
                    match audited.resource.and_then(|(res, _)| {
                        let _t = crate::profile::span("texture.quality");
                        crate::preview::Texture::inspect_quality(&res)
                    }) {
                        Ok(summary) => {
                            maps = Some(std::sync::Arc::new(summary));
                            None
                        }
                        Err(e) => Some((
                            false,
                            format!("Legacy preview could not decode this texture ({e})."),
                        )),
                    }
                } else if ext != "yld" {
                    match audited.resource.and_then(|res| {
                        let _t = crate::profile::span("mesh.parse");
                        crate::preview::Preview::load_from_resource(&res)
                    }) {
                        Ok(view) => {
                            let _t = crate::profile::span("embedded");
                            mesh = Some(std::sync::Arc::new(view));
                            None
                        }
                        Err(e) => Some((
                            false,
                            format!(
                                "{path} — Legacy preview could not decode this asset ({e}). Verify its format or inspect it in game."
                            ),
                        )),
                    }
                } else {
                    None
                };
                (audited.size, audited.hash, issue)
            }
        };
        let mut result = Self {
            watchable: false,
            size,
            hash,
            issue,
            advice_only: false,
            mesh,
            maps,
        }
        .with_limits(limit);
        if let Some(mut text) = warning {
            if !result.advice_only && let Some((_, issue)) = result.issue {
                text.push(' ');
                text.push_str(&issue);
            }
            if ext == "ytd" && let Some(file) = Path::new(path).file_name() {
                text = format!("{} · {text}", file.to_string_lossy());
            }
            result.issue = Some((false, text));
            result.advice_only = false;
        }
        result
    }
}

// Bound the number of jobs submitted per window. Keep compact path records until the check ends.
const MAX_WINDOW_JOBS: usize = 8192;

fn assignment(item: &crate::pack::Item) -> (&str, &str, &str) {
    (&item.gender, &item.slot, &item.suffix)
}

fn duplicate_metadata(i: &crate::pack::Item) -> impl PartialEq + serde::Serialize + '_ {
    (
        assignment(i),
        (&i.reserved_textures, &i.texture_gaps),
        (
            &i.source_group,
            &i.collection,
            i.hide_texture_advice,
            &i.durty_origin,
            &i.durty_options,
            i.first_person_alt,
        ),
        (
            &i.labels,
            &i.texture_labels,
            i.keep_preview,
            &i.outfit_replacements,
        ),
        &i.tags,
        (&i.behavior, i.equip_blink, &i.equip_effects),
        &i.first_person_mask,
        (&i.build_ytd_limits, &i.build_ytd_encoding, &i.shop_entries),
        (i.auto_compress, i.build_ydd_limit, i.build_map_limits),
        (
            &i.build_embedded_limits,
            &i.build_embedded_encoding,
            &i.build_alternate_encoding,
            &i.build_alternate_limits,
        ),
        (i.physics.is_some(), i.alternates.len(), i.textures.len()),
    )
}

fn same_assets(a: &crate::pack::Item, b: &crate::pack::Item) -> bool {
    a.model == b.model
        && a.alternates == b.alternates
        && a.physics == b.physics
        && a.texture_gaps == b.texture_gaps
        && a.textures == b.textures
}
#[derive(Default)]
struct CheckCache<'a> {
    watched: Option<Watched>,
    summaries: Option<summaries::Index>,
    interactive: bool,
    pool: Option<rayon::ThreadPool>,
    overrides: crate::override_check::OverrideCheck,
    texture_limit: TextureLimits,
    diagnostics: HashMap<(&'a str, &'static str), usize>,
    inspections: Vec<Inspection>,
    totals: SourceTotals,
    hashes: HashMap<&'a str, Option<[u8; 32]>>,
    last_variant: Option<(&'a [String], [u8; 32])>,
    #[cfg(test)]
    reads: usize,
    #[cfg(test)]
    hashes_computed: usize,
}

impl<'a> CheckCache<'a> {
    fn inspect(
        &mut self,
        path: &'a str,
        ext: &'static str,
        hide_advice: bool,
    ) -> Option<(bool, String)> {
        if let Some(&index) = self.diagnostics.get(&(path, ext)) {
            let result = &self.inspections[index];
            self.totals.record(result.size);
            return if hide_advice && result.advice_only {
                None
            } else {
                result.issue.clone()
            };
        }
        #[cfg(test)]
        {
            self.reads += 1;
        }
        let inspection = Inspection::read_cached(
            path,
            ext,
            self.texture_limit,
            self.interactive,
            self.summaries.as_ref(),
            self.watched.as_ref(),
        );
        self.totals.record(inspection.size);
        let result = if hide_advice && inspection.advice_only {
            None
        } else {
            inspection.issue.clone()
        };

        self.diagnostics.insert((path, ext), self.inspections.len());
        self.inspections.push(inspection);
        result
    }

    // Keep the visitor ordered while independent assets run on persistent workers.
    fn prepare_assets(&mut self, items: &'a [crate::pack::Item], workers: usize) -> Result<()> {
        use rayon::prelude::*;
        if workers < 2 {
            return Ok(());
        }
        let mut paths = items
            .iter()
            .enumerate()
            .filter(|(index, item)| *index == 0 || !same_assets(&items[*index - 1], item))
            .flat_map(|(_, i)| {
                std::iter::once(&i.model)
                    .chain(&i.alternates)
                    .filter(|p| !p.is_empty())
                    .map(|p| (p.as_str(), "ydd"))
                    .chain(i.textures.iter().map(|p| (p.as_str(), "ytd")))
                    .chain(i.physics.iter().map(|p| (p.as_str(), "yld")))
            });
        let limit = self.texture_limit;
        let interactive = self.interactive;
        // Only interactive checks without publication snapshots can share workers.
        let reusable = interactive && crate::snapshot::current().is_none();
        let token = crate::progress::Cancellation::current();
        let mut jobs = Vec::new();
        loop {
            crate::progress::checkpoint()?;
            let start = self.diagnostics.len();
            jobs.clear();
            for key in paths.by_ref() {
                if let std::collections::hash_map::Entry::Vacant(entry) =
                    self.diagnostics.entry(key)
                {
                    entry.insert(start + jobs.len());
                    jobs.push(key);
                    if jobs.len() == MAX_WINDOW_JOBS {
                        break;
                    }
                }
            }
            if jobs.is_empty() {
                break;
            }
            if reusable && jobs.len() >= 16 && WORKERS.get().is_none() {
                let pool = rayon::ThreadPoolBuilder::new()
                    .num_threads(workers.min(16))
                    .thread_name(|i| format!("validation-{i}"))
                    .build()?;
                let _ = WORKERS.set(pool);
            }
            if !reusable && self.pool.is_none() && jobs.len() >= 16 {
                self.pool = Some(crate::progress::pool(if interactive { 16 } else { 12 })?);
            }
            // Indexed parallel collection keeps the order of the assigned slots.
            // The ordered visitor only needs a path lookup, never a second merge.
            let inspect = |&(path, ext): &(&str, &'static str)| {
                crate::progress::checkpoint()?;
                Ok::<_, anyhow::Error>(Inspection::read_cached(
                    path,
                    ext,
                    limit,
                    interactive,
                    self.summaries.as_ref(),
                    self.watched.as_ref(),
                ))
            };
            #[cfg(test)]
            {
                self.reads += jobs.len();
            }
            let shared = WORKERS.get().filter(|_| reusable && jobs.len() >= 16);
            if let Some(pool) = shared.or(self.pool.as_ref()) {
                // Scope cancellation to a batch, never to the lifetime of a shared worker.
                self.inspections
                    .resize_with(start + jobs.len(), Inspection::default);
                let out = &mut self.inspections[start..];
                let batch = if shared.is_some() {
                    (jobs.len() / (pool.current_num_threads() * 4)).clamp(1, 16)
                } else {
                    1
                };
                pool.install(|| {
                    out.par_chunks_mut(batch)
                        .zip(jobs.par_chunks(batch))
                        .try_for_each(|(out, chunk)| {
                            let mut run = || {
                                for (slot, job) in out.iter_mut().zip(chunk) {
                                    *slot = inspect(job)?;
                                }
                                Ok::<_, anyhow::Error>(())
                            };
                            if shared.is_some() {
                                crate::progress::with_cancellation(token.clone(), run)
                            } else {
                                run()
                            }
                        })
                })?;
            } else {
                for job in &jobs {
                    self.inspections.push(inspect(job)?);
                }
            }
        }
        Ok(())
    }
    fn hash(&mut self, path: &'a str, ext: &'static str) -> Option<[u8; 32]> {
        if let Some(result) = self.hashes.get(path) {
            return *result;
        }
        #[cfg(test)]
        {
            self.hashes_computed += 1;
        }
        let result = self
            .diagnostics
            .get(&(path, ext))
            .and_then(|&index| self.inspections[index].hash)
            .or_else(|| {
                let _t = crate::profile::span("digest.fallback");
                digest(path).ok()
            });

        self.hashes.insert(path, result);
        result
    }
    fn variant(&mut self, item: &'a crate::pack::Item) -> Option<[u8; 32]> {
        if let Some((paths, signature)) = self.last_variant
            && paths == item.textures.as_slice()
        {
            return Some(signature);
        }
        // Every digest is exactly 32 bytes. Order and repeated variations matter.
        let mut hash = Sha256::new();
        for path in &item.textures {
            hash.update(self.hash(path, "ytd")?);
        }
        let signature = hash.finalize().into();
        self.last_variant = Some((&item.textures, signature));
        Some(signature)
    }
}

#[cfg(test)]
pub fn check(p: &Project) -> Result<Vec<Finding>> {
    Ok(check_project(p)?.0)
}
#[cfg(all(test, windows))]
pub(crate) fn desktop_scan(
    p: &Project,
    watch: &mut Watched,
) -> Result<(Vec<Finding>, SourceTotals)> {
    let (findings, cache) = desktop_inspections(p, Some(watch))?;
    Ok((findings, cache.totals))
}

pub(crate) type KnownAssets = std::sync::Arc<HashMap<String, [u8; 32]>>;

// Recovery is a consumer of the final inspection table only. Neither failed
// reads nor fallback duplicate hashes can validate or replace a known asset.
pub(crate) fn scan_for_recovery(
    p: &Project,
    watch: Option<&mut Watched>,
    previous: &KnownAssets,
) -> Result<(Vec<Finding>, SourceTotals, KnownAssets)> {
    let (findings, cache) = desktop_inspections(p, watch)?;
    let known = recovery_assets(&cache, previous)?;
    Ok((findings, cache.totals, known))
}

fn recovery_assets(cache: &CheckCache<'_>, previous: &KnownAssets) -> Result<KnownAssets> {
    let verified = |index: usize| {
        let inspection = &cache.inspections[index];
        inspection
            .hash
            .filter(|_| !inspection.issue.as_ref().is_some_and(|(fatal, _)| *fatal))
    };
    // Each diagnostic key includes its kind. Require the canonical kind for
    // every path before counting matches, otherwise a path used in two roles
    // could mask a removed path. Ambiguous inputs use the full rebuild below.
    let mut matched = 0;
    if !previous.is_empty()
        && previous.len() <= cache.diagnostics.len()
        && cache.diagnostics.iter().all(|(&(path, ext), &index)| {
            let Some(old) = previous.get(path) else {
                // New failed reads contribute nothing to either snapshot.
                return verified(index).is_none();
            };
            matched += 1;
            matches!(ext, "ydd" | "ytd" | "yld")
                && path.rsplit_once('.').is_some_and(|(_, suffix)| suffix.eq_ignore_ascii_case(ext))
                && verified(index).is_none_or(|hash| *old == hash)
        })
        && matched == previous.len()
    {
        crate::progress::checkpoint()?;
        return Ok(previous.clone());
    }
    let mut known = HashMap::with_capacity(cache.diagnostics.len());
    for (&(path, _), &index) in &cache.diagnostics {
        if let Some(hash) = verified(index) {
            known.insert(path.to_owned(), hash);
        } else if let Some(&hash) = previous.get(path) {
            known.entry(path.to_owned()).or_insert(hash);
        }
    }
    crate::progress::checkpoint()?;
    Ok(std::sync::Arc::new(known))
}

static WORKERS: std::sync::OnceLock<rayon::ThreadPool> = std::sync::OnceLock::new();

fn desktop_inspections<'a>(
    p: &'a Project,
    watch: Option<&mut Watched>,
) -> Result<(Vec<Finding>, CheckCache<'a>)> {
    let interactive = watch.is_some();
    #[cfg(windows)]
    if let Some(watch) = watch
        && crate::snapshot::current().is_none()
    {
        let location = (!watch.indexed && p.items.len() >= 256 && !cfg!(test))
            .then(crate::session_file)
            .flatten()
            .map(|path| path.with_file_name("asset-summaries.bin"));
        let mut summaries = location.as_deref().map(summaries::load);
        // A change during a scan invalidates only the signalled folders.
        // Keep the retry watched so the next check can reuse its fresh work.
        for _ in 0..2 {
            watch.start(&p.items, p.check_limits())?;
            let mut cache = CheckCache {
                interactive: true,
                watched: Some(std::mem::take(watch)),
                summaries: summaries.take(),
                ..Default::default()
            };
            let findings = check_cached(p, &mut cache)?;
            *watch = cache.watched.take().unwrap();
            if watch.finish(&cache) {
                watch.mark_coverage(&cache);
                if let Some(path) = &location {
                    watch.indexed = true;
                    let _ = summaries::store(path, &cache);
                }
                return Ok((findings, cache));
            }
            summaries = cache.summaries.take();
        }
        // Continuous writes must not keep a check running indefinitely.
        watch.start(&p.items, p.check_limits())?;
    }
    inspect_project(p, interactive)
}

pub fn check_project(p: &Project) -> Result<(Vec<Finding>, SourceTotals)> {
    scan_project(p, false)
}

pub(crate) fn scan_project(p: &Project, interactive: bool) -> Result<(Vec<Finding>, SourceTotals)> {
    let (findings, cache) = inspect_project(p, interactive)?;
    Ok((findings, cache.totals))
}

fn inspect_project(p: &Project, interactive: bool) -> Result<(Vec<Finding>, CheckCache<'_>)> {
    let mut cache = CheckCache {
        interactive,
        ..Default::default()
    };
    let findings = check_cached(p, &mut cache)?;
    Ok((findings, cache))
}

fn check_cached<'a>(p: &'a Project, cache: &mut CheckCache<'a>) -> Result<Vec<Finding>> {
    let mut out = Vec::new();
    visit(p, cache, |finding| out.push(finding))?;
    Ok(out)
}

#[derive(serde::Serialize)]
pub struct FindingPage {
    pub valid: bool,
    pub errors: u64,
    pub warnings: u64,
    pub total: u64,
    pub offset: u64,
    pub next_offset: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expansion: Option<crate::pack::ExpansionSummary>,
    pub findings: Vec<Finding>,
}

pub fn page(p: &Project, offset: u64, limit: u64, fatal: Option<bool>) -> Result<FindingPage> {
    collect_page(p, offset, limit, fatal, |_| {})
}

pub(crate) fn valid(p: &Project, errors: u64) -> bool {
    errors == 0 && (!p.items.is_empty() || !p.tattoos.is_empty() || !p.makeup.is_empty())
}

fn collect_page(
    p: &Project,
    offset: u64,
    limit: u64,
    fatal: Option<bool>,
    mut record: impl FnMut(&mut Finding),
) -> Result<FindingPage> {
    anyhow::ensure!((1..=500).contains(&limit), "Choose a limit from 1 to 500.");
    let mut page = FindingPage {
        valid: false,
        errors: 0,
        warnings: 0,
        total: 0,
        offset,
        next_offset: None,
        report_id: None,
        expansion: None,
        findings: Vec::new(),
    };
    visit(p, &mut CheckCache::default(), |mut finding| {
        record(&mut finding);
        if finding.fatal {
            page.errors += 1;
        } else {
            page.warnings += 1;
        }
        if fatal.is_some_and(|wanted| wanted != finding.fatal) {
            return;
        }
        if page.total >= offset && page.findings.len() < limit as usize {
            page.findings.push(finding);
        }
        page.total += 1;
    })?;
    page.valid = valid(p, page.errors);
    let end = offset.saturating_add(page.findings.len() as u64);
    page.next_offset = (end < page.total).then_some(end);
    Ok(page)
}

const AUDIT_CACHE_MAGIC: &[u8; 8] = b"VCAUDIT4";
const AUDIT_CACHE_MAX_REPORTS: usize = 32;
const AUDIT_CACHE_MAX_BYTES: u64 = 128 << 20;
const AUDIT_CACHE_TTL_SECS: u64 = 1800;

#[derive(serde::Serialize, serde::Deserialize)]
struct IndexedAuditHeader {
    revision: String,
    expansion: Option<crate::pack::ExpansionSummary>,
    valid: bool,
    errors: u64,
    warnings: u64,
    included_items: Option<Vec<usize>>,
    all_count: u64,
    error_count: u64,
    warning_count: u64,
    all_index_offset: u64,
    error_index_offset: u64,
    warning_index_offset: u64,
}

fn audit_cache_dir() -> std::path::PathBuf {
    std::env::temp_dir().join("vclothtool-audit-cache")
}

pub fn revision_key(project_path: &Path, scope_key: &str) -> Result<String> {
    let canonical =
        std::fs::canonicalize(project_path).unwrap_or_else(|_| project_path.to_path_buf());
    let meta = std::fs::metadata(&canonical)?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0u128, |d| d.as_nanos());
    let mut hash = Sha256::new();
    hash.update(canonical.to_string_lossy().as_bytes());
    hash.update(b"\0");
    hash.update(meta.len().to_le_bytes());
    hash.update(modified.to_le_bytes());
    hash.update(b"\0");
    hash.update(scope_key.as_bytes());
    Ok(format!("{:x}", hash.finalize()))
}

pub(crate) fn valid_report_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn prune_audit_cache(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let now = std::time::SystemTime::now();
    let mut reports = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        let age = meta
            .modified()
            .ok()
            .and_then(|m| now.duration_since(m).ok())
            .map_or(0, |d| d.as_secs());
        if age > AUDIT_CACHE_TTL_SECS {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        if path.extension().is_some_and(|e| e == "audit") {
            let mtime = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
            reports.push((mtime, meta.len(), path));
        }
    }
    reports.sort_by_key(|(mtime, _, _)| *mtime);
    let mut total_bytes: u64 = reports.iter().map(|(_, len, _)| *len).sum();
    let mut remaining = reports.len();
    for (_, len, path) in reports {
        if remaining <= AUDIT_CACHE_MAX_REPORTS && total_bytes <= AUDIT_CACHE_MAX_BYTES {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            remaining = remaining.saturating_sub(1);
            total_bytes = total_bytes.saturating_sub(len);
        }
    }
}

pub fn page_and_cache(
    p: &Project,
    revision: &str,
    included: Option<&[usize]>,
    offset: u64,
    limit: u64,
    fatal: Option<bool>,
) -> Result<FindingPage> {
    use std::io::{BufWriter, Write};
    anyhow::ensure!((1..=500).contains(&limit), "Choose a limit from 1 to 500.");
    let dir = audit_cache_dir();
    let _ = std::fs::create_dir_all(&dir);
    let report_setup = crate::profile::span("report.setup");
    prune_audit_cache(&dir);

    let report_id = format!("aud-{}", uuid::Uuid::new_v4().simple());
    let mut staged = tempfile::NamedTempFile::new_in(&dir).ok();
    let mut writer = staged.as_mut().map(|f| BufWriter::new(f.as_file_mut()));
    if let Some(w) = writer.as_mut() {
        // 8-byte magic + 8-byte placeholder for header offset
        let _ = w.write_all(AUDIT_CACHE_MAGIC);
        let _ = w.write_all(&0u64.to_le_bytes());
    }
    let mut body_pos: u64 = 16;
    let mut all_index: Vec<(u64, u32)> = Vec::new();
    let mut error_index: Vec<(u64, u32)> = Vec::new();
    let mut warning_index: Vec<(u64, u32)> = Vec::new();
    let mut write_ok = writer.is_some();
    drop(report_setup);

    let mut page = collect_page(p, offset, limit, fatal, |finding| {
        let _t = crate::profile::span("report.entry");
        if let Some(indices) = included {
            finding.remap(indices);
        }
        if write_ok && let Some(w) = writer.as_mut() {
            let serialize = crate::profile::span("report.serialize");
            let payload = serde_json::to_vec(finding);
            drop(serialize);
            let _t = crate::profile::span("report.buffer");
            match payload {
                Ok(bytes) => {
                    let len = u32::try_from(bytes.len()).unwrap_or(0);
                    if len > 0 && w.write_all(&bytes).is_ok() {
                        let entry = (body_pos, len);
                        all_index.push(entry);
                        if finding.fatal {
                            error_index.push(entry);
                        } else {
                            warning_index.push(entry);
                        }
                        body_pos = body_pos.saturating_add(u64::from(len));
                    } else {
                        write_ok = false;
                    }
                }
                Err(_) => write_ok = false,
            }
        }
    })?;
    let expansion = crate::pack::estimate_expansion(p);
    page.expansion = (expansion.extra_drawables > 0).then_some(expansion);

    if write_ok {
        let finished = if let Some(mut w) = writer.take() {
            let _t = crate::profile::span("report.index_flush");
            let write_table =
                |w: &mut BufWriter<&mut File>, entries: &[(u64, u32)]| -> std::io::Result<()> {
                    for &(pos, len) in entries {
                        w.write_all(&pos.to_le_bytes())?;
                        w.write_all(&len.to_le_bytes())?;
                    }
                    Ok(())
                };
            let all_index_offset = body_pos;
            let error_index_offset = all_index_offset + (all_index.len() as u64) * 12;
            let warning_index_offset = error_index_offset + (error_index.len() as u64) * 12;
            let header_offset = warning_index_offset + (warning_index.len() as u64) * 12;
            let header = IndexedAuditHeader {
                revision: revision.to_string(),
                expansion: page.expansion.clone(),
                valid: page.valid,
                errors: page.errors,
                warnings: page.warnings,
                included_items: included.map(|s| s.to_vec()),
                all_count: all_index.len() as u64,
                error_count: error_index.len() as u64,
                warning_count: warning_index.len() as u64,
                all_index_offset,
                error_index_offset,
                warning_index_offset,
            };
            (|| -> std::io::Result<()> {
                write_table(&mut w, &all_index)?;
                write_table(&mut w, &error_index)?;
                write_table(&mut w, &warning_index)?;
                let header_bytes = serde_json::to_vec(&header).map_err(std::io::Error::other)?;
                w.write_all(&(header_bytes.len() as u32).to_le_bytes())?;
                w.write_all(&header_bytes)?;
                w.flush()?;
                let file = w.into_inner()?;
                file.seek(std::io::SeekFrom::Start(8))?;
                file.write_all(&header_offset.to_le_bytes())?;
                Ok(())
            })()
            .is_ok()
        } else {
            false
        };
        drop(writer);
        if finished && let Some(staged_file) = staged {
            let _t = crate::profile::span("report.publish");
            let final_path = dir.join(format!("{report_id}.audit"));
            if staged_file.persist(&final_path).is_ok() {
                let latest_path = dir.join(format!("{revision}.latest"));
                let _ = std::fs::write(&latest_path, report_id.as_bytes());
                page.report_id = Some(report_id);
            }
        }
    }
    Ok(page)
}

pub fn load_cached_page(
    report_id: &str,
    expected_revision: &str,
    offset: u64,
    limit: u64,
    fatal: Option<bool>,
) -> Result<Option<(FindingPage, Option<Vec<usize>>)>> {
    anyhow::ensure!((1..=500).contains(&limit), "Choose a limit from 1 to 500.");
    if !valid_report_id(report_id) {
        return Ok(None);
    }
    let path = audit_cache_dir().join(format!("{report_id}.audit"));
    let mut file = match File::open(&path) {
        Ok(f) => f,
        Err(_) => return Ok(None),
    };
    let mut preamble = [0u8; 16];
    if file.read_exact(&mut preamble).is_err() || &preamble[..8] != AUDIT_CACHE_MAGIC {
        return Ok(None);
    }
    let header_offset = u64::from_le_bytes(preamble[8..16].try_into()?);
    let file_len = file.metadata()?.len();
    if header_offset < 16 || header_offset > file_len.saturating_sub(4) {
        return Ok(None);
    }
    file.seek(std::io::SeekFrom::Start(header_offset))?;
    let mut len_buf = [0u8; 4];
    file.read_exact(&mut len_buf)?;
    let header_len = u32::from_le_bytes(len_buf) as usize;
    if header_len == 0 || header_len > 32 << 20 || header_len as u64 != file_len - header_offset - 4
    {
        return Ok(None);
    }
    let mut header_bytes = vec![0u8; header_len];
    file.read_exact(&mut header_bytes)?;
    let header: IndexedAuditHeader = match serde_json::from_slice(&header_bytes) {
        Ok(h) => h,
        Err(_) => return Ok(None),
    };
    // The body and three contiguous tables end exactly at the JSON header.
    // Prove the bounds before using counts from disk in offset arithmetic.
    let table_end = |start: u64, count: u64| start.checked_add(count.checked_mul(12)?);
    if header.revision != expected_revision
        || header.all_index_offset < 16
        || header.error_count.checked_add(header.warning_count) != Some(header.all_count)
        || header.error_count != header.errors
        || header.warning_count != header.warnings
        || table_end(header.all_index_offset, header.all_count) != Some(header.error_index_offset)
        || table_end(header.error_index_offset, header.error_count)
            != Some(header.warning_index_offset)
        || table_end(header.warning_index_offset, header.warning_count) != Some(header_offset)
    {
        return Ok(None);
    }
    let (total, index_offset) = match fatal {
        None => (header.all_count, header.all_index_offset),
        Some(true) => (header.error_count, header.error_index_offset),
        Some(false) => (header.warning_count, header.warning_index_offset),
    };
    let count = total.saturating_sub(offset).min(limit) as usize;
    let mut findings = Vec::with_capacity(count);
    if count > 0 {
        file.seek(std::io::SeekFrom::Start(index_offset + offset * 12))?;
        let mut table = vec![0u8; count * 12];
        file.read_exact(&mut table)?;
        let mut buf = Vec::new();
        for chunk in table.as_chunks::<12>().0 {
            let pos = u64::from_le_bytes(chunk[0..8].try_into()?);
            let len = u32::from_le_bytes(chunk[8..12].try_into()?) as usize;
            if pos < 16
                || len == 0
                || len > 32 << 20
                || len as u64 > header.all_index_offset.saturating_sub(pos)
            {
                return Ok(None);
            }
            file.seek(std::io::SeekFrom::Start(pos))?;
            buf.resize(len, 0);
            file.read_exact(&mut buf)?;
            let Ok(finding) = serde_json::from_slice::<Finding>(&buf) else {
                return Ok(None);
            };
            findings.push(finding);
        }
    }
    let end = offset.saturating_add(findings.len() as u64);
    let page = FindingPage {
        valid: header.valid,
        errors: header.errors,
        warnings: header.warnings,
        total,
        offset,
        next_offset: (end < total).then_some(end),
        report_id: Some(report_id.to_string()),
        expansion: header.expansion,
        findings,
    };
    Ok(Some((page, header.included_items)))
}

pub fn load_latest_cached_page(
    expected_revision: &str,
    offset: u64,
    limit: u64,
    fatal: Option<bool>,
) -> Result<Option<(FindingPage, Option<Vec<usize>>)>> {
    let latest_path = audit_cache_dir().join(format!("{expected_revision}.latest"));
    let Ok(id) = std::fs::read_to_string(&latest_path) else {
        return Ok(None);
    };
    load_cached_page(id.trim(), expected_revision, offset, limit, fatal)
}

fn visit<'a>(
    p: &'a Project,
    cache: &mut CheckCache<'a>,
    mut emit: impl FnMut(Finding),
) -> Result<()> {
    crate::progress::checkpoint()?;
    cache.texture_limit = p.check_limits();
    let mut assigned = std::collections::BTreeSet::new();
    let _audit = crate::profile::span("audit");
    let globals = crate::profile::span("global.rules");
    let conditional = crate::profile::span("conditional.links");
    match crate::pack::conditional_switches(&p.items) {
        Ok(links) if !links.is_empty() && !p.addon => emit(Finding {
            project_level: true,
            alternate: None,
            variation: None,
            item: links[0].target,
            asset: "Conditional clothing".into(),
            fatal: true,
            detail: "Conditional switches require add-on mode.".into(),
        }),
        Err(e) => emit(Finding {
            project_level: true,
            alternate: None,
            variation: None,
            item: 0,
            asset: "Conditional clothing".into(),
            fatal: true,
            detail: e.to_string(),
        }),
        Ok(links) => assigned.extend(
            links
                .into_iter()
                .map(|link| (link.target, usize::from(link.alternate))),
        ),
    }
    drop(conditional);
    let makeup_time = crate::profile::span("makeup");
    let mut names = std::collections::BTreeSet::new();
    for (name, path) in &p.makeup {
        crate::progress::checkpoint()?;
        cache
            .totals
            .record(std::fs::metadata(path).map_or(0, |m| m.len()));
        if let Err(err) = crate::extras::validate_makeup_file(name, std::path::Path::new(path)) {
            emit(Finding {
                project_level: true,
                alternate: None,
                variation: None,
                item: 0,
                asset: name.clone(),
                fatal: true,
                detail: err.to_string(),
            });
        }
    }
    drop(makeup_time);
    let tattoo_time = crate::profile::span("tattoos");
    for design in &p.tattoos {
        crate::progress::checkpoint()?;
        for path in [&design.png, &design.template] {
            cache
                .totals
                .record(std::fs::metadata(path).map_or(0, |m| m.len()));
        }
        let name = design.spec.name.trim().to_ascii_lowercase();
        if !names.insert(design.spec.identity()) {
            emit(Finding {
                project_level: true,
                alternate: None,
                variation: None,
                item: 0,
                asset: name.clone(),
                fatal: true,
                detail: format!("Duplicate tattoo {name}"),
            });
        } else if let Err(err) = crate::tattoo::validate(design) {
            emit(Finding {
                project_level: true,
                alternate: None,
                variation: None,
                item: 0,
                asset: name.clone(),
                fatal: true,
                detail: format!("Tattoo {name} · {err:#}"),
            });
        }
    }
    drop(tattoo_time);
    drop(globals);
    let mut first_model = HashMap::new();
    let mut first_variant = HashMap::new();
    let mut differing = HashMap::new();
    let mut slots = HashMap::new();
    let mut clean_run: Option<(&crate::pack::Item, SourceTotals)> = None;
    let workers = std::thread::available_parallelism().map_or(1, usize::from);
    // Fewer worker barriers for ordinary packs. Keep publication windows small
    // and never size allocations from unbounded variation counts.
    let window = if cache.interactive { 2048 } else { 512 };
    if cache.interactive && workers >= 2 {
        let assets = p
            .items
            .iter()
            .take(window)
            .map(|i| 1 + i.textures.len() + i.alternates.len() + usize::from(i.physics.is_some()))
            .sum::<usize>()
            .min(8 * MAX_WINDOW_JOBS);
        cache.diagnostics.reserve(assets);
        cache.inspections.reserve(assets);
    }
    for (idx, i) in p.items.iter().enumerate() {
        if let Some(opts) = i.durty_options.as_ref().filter(|o| !o.reviewed) {
            emit(Finding {
                project_level: false,
                alternate: None,
                variation: None,
                item: idx,
                asset: i.model.clone(),
                fatal: false,
                detail: format!(
                    "Review Durty settings in Behaviour. These do not export automatically: {}",
                    opts.switches.join(", ")
                ),
            });
        }
        if let Some(id) = i.behavior.pending_durty_audio {
            emit(Finding {
                project_level: false,
                alternate: None,
                variation: None,
                item: idx,
                asset: i.model.clone(),
                fatal: false,
                detail: format!(
                    "Durty audio preset {id} has no GTA sound assigned. Choose a sound or None in Behaviour."
                ),
            });
        }
        crate::progress::checkpoint()?;
        if idx % 64 == 0 {
            crate::progress::report(format_args!(
                "Checking garment {} of {}",
                idx + 1,
                p.items.len()
            ));
        }
        if idx % window == 0 {
            let _t = crate::profile::span("prepare.wall");
            cache.prepare_assets(&p.items[idx..p.items.len().min(idx + window)], workers)?;
        }
        let mut add = |variation, alternate, fatal, detail: String| {
            emit(Finding {
                project_level: false,
                alternate,
                variation,
                item: idx,
                asset: i.model.clone(),
                fatal,
                detail,
            })
        };
        let rules = crate::profile::span("item.rules");
        let overrides = crate::profile::span("overrides");
        match cache.overrides.stale(i) {
            Ok(stale) => {
                for setting in stale {
                    add(None, None, true, setting.message());
                }
            }
            Err(err) => add(None, None, true, format!("{err:#}")),
        }
        drop(overrides);
        let first_person = crate::profile::span("first_person");
        let selected = usize::from(i.first_person_index());
        if selected > i.alternates.len() {
            add(
                None,
                None,
                true,
                format!("First-person alternate {selected} is missing. Choose a model in Outfit."),
            );
        }
        let alternates = crate::profile::span("conditional.alternates");
        for number in 2..=i.alternates.len() {
            if number == selected {
                continue;
            }
            if !assigned.contains(&(idx, number)) {
                let spare_hair = p.addon && i.slot == "hair";
                add(
                    None,
                    None,
                    !spare_hair && i.first_person_alt.is_none(),
                    format!(
                        "Alternate {number} has no trigger. Assign one in Outfit.{}",
                        if spare_hair {
                            " This hair variant will stay inactive."
                        } else {
                            ""
                        }
                    ),
                );
            }
        }
        drop(alternates);
        if let Some(mask) = &i.first_person_mask {
            let _t = crate::profile::span("first_person.mask");
            if !p.addon || !i.supports_first_person_mask() {
                add(
                    None,
                    None,
                    true,
                    "First-person masks require add-on head or eye props.".into(),
                );
            }
            if let Err(err) = mask.validate(i) {
                add(None, None, true, format!("First-person mask · {err}"))
            }
            let _asset = crate::profile::span("first_person.assets");
            if let Err(err) = mask.check_assets(|size| cache.totals.record(size)) {
                add(None, None, true, format!("First-person mask · {err:#}"));
            }
        }
        let timecycle = crate::profile::span("first_person.timecycle");
        match i.first_person_timecycles() {
            Err(err) => add(None, None, true, format!("First-person timecycle · {err}")),
            Ok(effects) if !p.addon && !effects.is_empty() => {
                add(
                    None,
                    None,
                    true,
                    "First-person modifiers require add-on mode.".into(),
                )
            }
            _ => {}
        }
        drop(timecycle);
        drop(first_person);
        let slots_time = crate::profile::span("slot.rules");
        if i.textures.is_empty() {
            add(
                None,
                None,
                false,
                "No textures. Attach a matching YTD or verify embedded materials.".into(),
            )
        }
        if i.textures.len() > 26 {
            add(None,None, !p.addon, if !p.addon {
                "Detach textures beyond variation Z."
            } else {
                "Add-on export automatically splits textures beyond Z into additional drawables."
            }.into())
        }
        if !p.addon
            && let Some(other) = slots.insert((&i.gender, &i.slot, i.index), idx)
        {
            add(
                None,
                None,
                true,
                format!(
                    "Replacement conflicts with #{} at slot {}. Merge colours or assign a free slot.",
                    other + 1,
                    i.index
                ),
            )
        }
        drop(slots_time);
        drop(rules);
        let dispatch = crate::profile::span("asset.visit");
        // The per-scan diagnostics table is immutable for each (path, kind).
        // Reuse a clean asset run only under identical visibility and gap rules.
        // Garment rules, masks and duplicate detection still run for every row.
        if let Some((previous, totals)) = clean_run
            && previous.hide_texture_advice == i.hide_texture_advice
            && same_assets(previous, i)
        {
            cache.totals.references += totals.references;
            cache.totals.bytes = cache.totals.bytes.saturating_add(totals.bytes);
        } else {
            let before = cache.totals;
            let mut clean = true;
            for (path, ext, variation, alternate) in std::iter::once((&i.model, "ydd", None, None))
                .chain(
                    i.alternates
                        .iter()
                        .enumerate()
                        .map(|(n, s)| (s, "ydd", None, Some(n + 1))),
                )
                .chain(
                    i.textures
                        .iter()
                        .enumerate()
                        .filter(|(n, _)| p.addon || !i.texture_gaps.contains(n))
                        .map(|(n, s)| (s, "ytd", Some(n), None)),
                )
                .chain(i.physics.iter().map(|s| (s, "yld", None, None)))
            {
                crate::progress::checkpoint()?;
                let hide_advice = i.hide_texture_advice
                    || match ext {
                        "ytd" => p.mute_ytd_advice,
                        "ydd" => p.mute_embedded_advice,
                        _ => false,
                    };
                if let Some((fatal, detail)) = cache.inspect(path, ext, hide_advice) {
                    clean = false;
                    let source = alternate.map(|number| AlternateSource {
                        number,
                        path: path.clone(),
                    });
                    add(variation, source, fatal, detail);
                }
            }
            clean_run = clean.then_some((
                i,
                SourceTotals {
                    references: cache.totals.references - before.references,
                    bytes: cache.totals.bytes - before.bytes,
                },
            ));
        }
        drop(dispatch);
        let _t = crate::profile::span("duplicates");
        if !i.reserved_drawable
            && let Some(hash) = cache.hash(&i.model, "ydd")
        {
            let key = (assignment(i), hash);
            let (first, indexed) = first_model.entry(key).or_insert((idx, false));
            if *first == idx {
                continue;
            }
            if !*indexed {
                // Most models occur once. Read their texture bytes only if a duplicate appears.
                let Some(previous) = cache.variant(&p.items[*first]) else {
                    *first = idx;
                    continue;
                };
                first_variant.insert((key, previous), *first);
                *indexed = true;
            }
            let Some(textures) = cache.variant(i) else {
                continue;
            };
            let first = *first;
            let other = *first_variant.entry((key, textures)).or_insert(idx);
            let same_textures = other != idx;
            let mut peer = other;
            if same_textures {
                let previous = &p.items[other];
                if duplicate_metadata(previous) != duplicate_metadata(i)
                    || previous.physics != i.physics
                    || previous.alternates != i.alternates
                {
                    // Reuse inspected companion bytes. Only split a variant into
                    // metadata buckets when two rows actually differ.
                    let signature = |row: &crate::pack::Item| -> Option<[u8; 32]> {
                        let mut hash = Sha256::new();
                        hash.update(serde_json::to_vec(&duplicate_metadata(row)).ok()?);
                        for (path, ext) in row
                            .physics
                            .iter()
                            .map(|s| (s, "yld"))
                            .chain(row.alternates.iter().map(|s| (s, "ydd")))
                        {
                            let index = *cache.diagnostics.get(&(path.as_str(), ext))?;
                            hash.update(cache.inspections[index].hash?);
                        }
                        Some(hash.finalize().into())
                    };
                    peer = match signature(i) {
                        Some(sig) if signature(previous) == Some(sig) => other,
                        Some(sig) => *differing.entry((other, sig)).or_insert(idx),
                        None => idx,
                    };
                }
            }
            if peer != idx {
                add(
                    None,
                    None,
                    false,
                    format!("Identical model and textures to #{}.", peer + 1),
                )
            } else if same_textures {
                add(
                    None,
                    None,
                    false,
                    format!(
                        "Same model as #{} with different settings or companion files.",
                        other + 1
                    ),
                )
            } else if first != idx && (p.addon || p.items[first].index != i.index) {
                add(
                    None,
                    None,
                    false,
                    format!("Same model as #{} with different textures.", first + 1),
                )
            }
        }
    }
    crate::progress::checkpoint()?;
    Ok(())
}

pub fn write_report(path: &Path, findings: &[Finding], warnings: &[String]) -> Result<()> {
    let _t = crate::profile::span("report.export");
    anyhow::ensure!(
        path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")),
        "Choose a .json filename for the validation report."
    );
    #[derive(serde::Serialize)]
    struct Report<'a> {
        findings: &'a [Finding],
        import: &'a [String],
    }
    replace_report(path, |file| {
        use std::io::{BufWriter, Write};
        let mut writer = BufWriter::new(file);
        serde_json::to_writer_pretty(
            &mut writer,
            &Report {
                findings,
                import: warnings,
            },
        )?;
        writer.flush()?;
        Ok(())
    })
}

pub(crate) fn write_text_report(path: &Path, text: &str) -> Result<()> {
    use std::io::Write;
    replace_report(path, |file| Ok(file.write_all(text.as_bytes())?))
        .with_context(|| format!("Could not save report to {}", path.display()))
}

fn replace_report(path: &Path, write: impl FnOnce(&mut File) -> Result<()>) -> Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    write(staged.as_file_mut())?;
    // Windows readers may briefly hold the destination without FILE_SHARE_DELETE.
    // Retry the same atomic replacement. Never remove the previous report.
    #[cfg(windows)]
    for delay in [10, 25, 50, 100, 200] {
        match staged.persist(path) {
            Ok(_) => return Ok(()),
            Err(e) if matches!(e.error.raw_os_error(), Some(5 | 32)) => {
                staged = e.file;
                std::thread::sleep(std::time::Duration::from_millis(delay));
            }
            Err(e) => return Err(e.into()),
        }
    }
    staged.persist(path)?;
    Ok(())
}

use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Usage {
    models: [BTreeSet<u32>; 2],
    textures: BTreeMap<u32, BTreeSet<String>>,
}

#[derive(serde::Serialize)]
pub struct ServerReport {
    pub report: String,
    pub(crate) conflicts: Vec<String>,
    server_bytes: u64,
    planned_bytes: u64,
    server_ymts: usize,
    planned_ymts: usize,
    over_budget: usize,
    enhanced: bool,
    estimated: bool,
}

#[derive(Default)]
struct Inventory {
    files: BTreeMap<String, String>,
    conflicts: Vec<String>,
    slots: BTreeMap<(String, String), Usage>,
    bytes: [u64; 2],
    ymts: [usize; 2],
    unmatched: usize,
}

impl Inventory {
    fn record(&mut self, name: &str, source: String, size: u64, planned: bool) {
        let Some((stem, ext)) = name.rsplit_once('.') else {
            return;
        };
        if !matches!(ext, "ydd" | "ytd" | "yld" | "ymt" | "ydr" | "ytyp") {
            return;
        }
        let side = usize::from(planned);
        self.bytes[side] += size;
        self.ymts[side] += usize::from(ext == "ymt");
        if let Some(prev) = self.files.get(name) {
            self.conflicts
                .push(format!("Filename {name}: {prev} and {source}"));
        } else {
            self.files.insert(name.into(), source);
        }
        if !matches!(ext, "ydd" | "ytd") {
            return;
        }
        let Some((prefix, base)) = stem.split_once('^') else {
            self.unmatched += 1;
            return;
        };
        let Some((slot, index, variation)) = parse_asset(base, ext) else {
            self.unmatched += 1;
            return;
        };
        let usage = self.slots.entry((prefix.into(), slot.into())).or_default();
        if let Some(v) = variation {
            usage.textures.entry(index).or_default().insert(v.into());
        } else {
            usage.models[side].insert(index);
        }
    }

    fn scan(&mut self, path: &Path, enhanced: bool, planned: bool) -> Result<()> {
        let skip = if enhanced { "Legacy" } else { "Enhanced" };
        let target = if enhanced { "Enhanced" } else { "Legacy" };
        // Only exclude the other edition inside a paired export.
        for entry in walkdir::WalkDir::new(path)
            .sort_by_file_name()
            .into_iter()
            .filter_entry(|e| {
                !(e.depth() > 0
                    && e.file_type().is_dir()
                    && e.file_name().eq_ignore_ascii_case(skip)
                    && e.path().parent().is_some_and(|p| p.join(target).is_dir()))
            })
        {
            let entry = entry?;
            crate::progress::checkpoint()?;
            if !entry.file_type().is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            let source = if planned {
                format!("planned/{}", entry.path().strip_prefix(path)?.display())
            } else {
                entry.path().display().to_string()
            };
            self.record(&name, source, entry.metadata()?.len(), planned);
        }
        Ok(())
    }

    fn report(mut self, enhanced: bool, estimated: bool) -> ServerReport {
        let mut rows = vec![];
        let mut props = BTreeMap::new();
        let mut over = 0;
        for ((prefix, slot), usage) in self.slots {
            let [server, project] = usage.models;
            for n in server.intersection(&project) {
                self.conflicts.push(format!(
                    "Shared drawable {prefix}^{slot} #{n} (server and project)"
                ));
            }
            let mut count = 0usize;
            let mut tex = 0usize;
            for index in server.union(&project) {
                count += 1;
                tex += usage.textures.get(index).map_or(1, BTreeSet::len);
            }
            if count == 0 {
                continue;
            }
            let prop = slot.starts_with("p_");
            if prop {
                *props.entry(prefix.clone()).or_insert(0) += count;
            }
            let base = matches!(
                prefix.as_str(),
                "mp_m_freemode_01"
                    | "mp_f_freemode_01"
                    | "mp_m_freemode_01_p"
                    | "mp_f_freemode_01_p"
            );
            let status = if base {
                "replacement"
            } else if count > 128 || (!prop && tex > 255) {
                over += 1;
                "OVER"
            } else {
                "within"
            };
            rows.push(format!("{prefix} / {slot}: {} server, {} planned, {count} distinct drawables, {tex} estimated variations ({status})",server.len(),project.len()));
        }
        for (prefix, count) in props {
            if prefix == "mp_m_freemode_01_p" || prefix == "mp_f_freemode_01_p" {
                continue;
            }
            let status = if count > 255 {
                over += 1;
                "OVER"
            } else {
                "within"
            };
            rows.push(format!("{prefix}: {count}/255 total props ({status})"));
        }
        let edition = if enhanced { "Enhanced" } else { "Legacy" };
        let size_note = if estimated {
            "Enhanced counterpart sizes and compatibility unverified. Planned bytes use project inputs."
        } else if enhanced {
            "Planned bytes use the supplied Enhanced assets."
        } else {
            "Planned bytes use the Legacy export inputs."
        };
        let report = format!(
            "{edition} · {} unique names · {} conflict findings · {over} over budget\nStream bytes: {} server + {} planned = {} combined. YMT files: {} server + {} planned. {size_note}\nExporter budgets per add-on collection: 128 drawables per type, 255 variations per component, 255 props total. Estimates use distinct indices and at least one variation per drawable. These are packaging thresholds, not engine limits.\nScanned YDD/YTD/YLD/YMT/YDR/YTYP files recursively, excluding sibling {other} trees in paired builds. {} unclassified model/texture names including alternates excluded from budgets. Unsupported checks: active resources, load order, YMT contents, runtime pools, game-build DLC limits and edition conversion.\n{}\n{}",
            self.files.len(),
            self.conflicts.len(),
            self.bytes[0],
            self.bytes[1],
            self.bytes.iter().sum::<u64>(),
            self.ymts[0],
            self.ymts[1],
            self.unmatched,
            self.conflicts.join("\n"),
            rows.join("\n"),
            other = if enhanced { "Legacy" } else { "Enhanced" }
        );
        ServerReport {
            report,
            conflicts: self.conflicts,
            server_bytes: self.bytes[0],
            planned_bytes: self.bytes[1],
            server_ymts: self.ymts[0],
            planned_ymts: self.ymts[1],
            over_budget: over,
            enhanced,
            estimated,
        }
    }
}

fn parse_asset<'a>(base: &'a str, ext: &str) -> Option<(&'a str, u32, Option<&'a str>)> {
    if ext == "ytd" {
        let (slot, tail) = base.split_once("_diff_")?;
        let (n, rest) = tail.split_once('_')?;
        let letter = rest.split('_').next()?;
        if !matches!(letter, "aa" | "ab")
            && (letter.len() != 1 || !letter.as_bytes()[0].is_ascii_alphabetic())
        {
            return None;
        }
        return Some((slot, n.parse().ok()?, Some(letter)));
    }
    let stem = base
        .strip_suffix("_u")
        .or_else(|| base.strip_suffix("_r"))
        .unwrap_or(base);
    let (slot, n) = stem.rsplit_once('_')?;
    if n.len() < 3 {
        return None;
    }
    Some((slot, n.parse().ok()?, None))
}

pub fn server(
    path: &Path,
    p: &Project,
    enhanced: bool,
    name: &str,
    counterparts: Option<&Path>,
    split: bool,
) -> Result<ServerReport> {
    anyhow::ensure!(
        crate::project::store::unlinked(path)?.is_some_and(|m| m.is_dir()),
        "Select a server directory"
    );
    anyhow::ensure!(
        enhanced || counterparts.is_none(),
        "Enhanced assets require an Enhanced scan"
    );
    let mut inv = Inventory::default();
    inv.scan(path, enhanced, false)?;
    if !p.items.is_empty() || !p.tattoos.is_empty() || !p.makeup.is_empty() {
        let temp = tempfile::tempdir()?;
        let export = if split {
            crate::publish::export_collections
        } else {
            crate::publish::export_editions
        };
        let built = export(temp.path(), name, p, false, counterparts)
            .context("Planning project resource")?;
        inv.scan(&built, enhanced, true)?;
    }
    Ok(inv.report(enhanced, enhanced && counterparts.is_none()))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncated_legacy_payloads_are_blockers_even_above_the_preview_limit() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(crate::FREEMODE_ZIP))?;
        for (file, ext) in [("jbib_000_u.ydd", "ydd"), ("jbib_diff_000_a_uni.ytd", "ytd")] {
            let path = tmp.path().join(file);
            let mut bytes = [0; 128];
            archive.by_name(&format!("mp_f_freemode_01/{file}"))?.read_exact(&mut bytes)?;
            std::fs::write(&path, bytes)?;
            let info = Inspection::read(path.to_str().unwrap(), ext, 1024.into(), false);
            assert!(info.issue.is_some_and(|(fatal, msg)| fatal && msg.contains("Invalid Legacy payload")));
            bytes[8..12].copy_from_slice(&((1u32 << 17) | 15).to_le_bytes());
            bytes[12..16].copy_from_slice(&(1u32 << 27).to_le_bytes());
            assert_eq!(legacy_sizes(bytes[..16].try_into()?).1, (256 << 20) + 512);
            std::fs::write(&path, bytes)?;
            for len in [128, (8 << 20) + 1] {
                File::options().write(true).open(&path)?.set_len(len)?;
                let result = Inspection::read(path.to_str().unwrap(), ext, 1024.into(), false);
                assert!(result.issue.is_some_and(|(fatal, msg)| fatal && msg.contains("Invalid Legacy payload")));
            }
        }
        Ok(())
    }

    #[test]
    fn unfamiliar_legacy_version_gets_one_warning_even_with_muted_advice() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(crate::FREEMODE_ZIP))?;
        let path = tmp.path().join("shirt.ytd");
        let mut bytes = Vec::new();
        archive.by_name("mp_f_freemode_01/jbib_diff_000_a_uni.ytd")?.read_to_end(&mut bytes)?;
        bytes[4..8].copy_from_slice(&999u32.to_le_bytes());
        std::fs::write(&path, bytes)?;
        let mut cache = CheckCache { texture_limit: 1.into(), ..Default::default() };
        let (fatal, msg) = cache.inspect(path.to_str().unwrap(), "ytd", true).unwrap();
        assert!(!fatal && msg.contains("shirt.ytd") && !msg.contains("over 1px"));
        assert_eq!(msg.matches("RSC7 version").count(), 1);
        assert!(cache.inspections[0].maps.is_some());
        Ok(())
    }

    #[test]
    fn swapped_legacy_models_and_textures_block_export_even_when_advice_is_muted() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(crate::FREEMODE_ZIP))?;
        let model = tmp.path().join("jbib_000_u.ydd");
        let texture = tmp.path().join("jbib_diff_000_a_uni.ytd");
        for (name, path) in [
            ("mp_f_freemode_01/jbib_000_u.ydd", &texture),
            ("mp_f_freemode_01/jbib_diff_000_a_uni.ytd", &model),
        ] {
            std::io::copy(&mut archive.by_name(name)?, &mut File::create(path)?)?;
        }
        let project = Project {
            addon: true,
            items: vec![crate::pack::Item {
                gender: "female".into(),
                slot: "jbib".into(),
                model: model.to_string_lossy().into_owned(),
                textures: vec![texture.to_string_lossy().into_owned()],
                hide_texture_advice: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        for interactive in [false, true] {
            let (issues, _) = scan_project(&project, interactive)?;
            for (variation, expected) in [(None, "Expected a YDD"), (Some(0), "Expected a YTD")] {
                assert!(issues.iter().any(|issue| {
                    issue.fatal && issue.variation == variation && issue.detail.contains(expected)
                }));
            }
        }
        assert!(resource(model.to_str().unwrap(), "ydd").is_err());
        File::options().write(true).open(&texture)?.set_len((8 << 20) + 1)?;
        let large = Inspection::read(texture.to_str().unwrap(), "ytd", 1024.into(), false);
        assert!(large.issue.is_some_and(|(fatal, msg)| fatal && msg.contains("Expected a YTD")));
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn report_handles_temporary_and_persistent_reader_locks() -> Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir()?;
        let output = dir.path().join("report.json");
        std::fs::write(&output, b"previous")?;
        let reader = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&output)?;
        assert!(write_report(&output, &[], &[]).is_err());
        assert_eq!(std::fs::read(&output)?, b"previous");
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 1);
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(40));
            drop(reader);
        });
        write_report(&output, &[], &[])?;
        release.join().unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&std::fs::read(output)?)?,
            serde_json::json!({"findings":[],"import":[]})
        );
        Ok(())
    }

    #[test]
    #[ignore = "Set VCLOTH_CHECK_SAMPLE to a saved project"]
    fn time_interactive_checks() -> Result<()> {
        let p = crate::project::open(Path::new(&std::env::var("VCLOTH_CHECK_SAMPLE")?))?;
        let mut previous = None;
        for interactive in [true, true, false] {
            let start = std::time::Instant::now();
            let (findings, totals) = scan_project(&p, interactive)?;
            eprintln!(
                "interactive={interactive} {:?}, {} findings, {} bytes",
                start.elapsed(),
                findings.len(),
                totals.bytes
            );
            let report = (
                serde_json::to_vec(&findings)?,
                totals.references,
                totals.bytes,
            );
            if let Some(prior) = previous.replace(report) {
                assert!(previous.as_ref() == Some(&prior));
            }
        }
        Ok(())
    }

    #[test]
    fn changed_limits_reuse_verified_mesh_but_refresh_the_warning() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("feet.ydd");
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(crate::FREEMODE_ZIP))?;
        std::io::copy(
            &mut archive.by_name("mp_f_freemode_01/feet_000_r.ydd")?,
            &mut File::create(&path)?,
        )?;
        let source = path.to_str().unwrap();
        let loose = Inspection::read(source, "ydd", 8192.into(), false);
        let strict = Inspection::read(source, "ydd", 1.into(), false);
        assert!(loose.issue.is_none());
        assert!(
            strict.advice_only
                && strict
                    .issue
                    .as_ref()
                    .is_some_and(|(_, text)| text.contains("over 1px"))
        );
        assert!(std::sync::Arc::ptr_eq(
            loose.mesh.as_ref().unwrap(),
            strict.mesh.as_ref().unwrap()
        ));
        assert!(
            Inspection::read(source, "ydd", 8192.into(), false)
                .issue
                .is_none()
        );
        std::fs::write(&path, b"broken asset")?;
        let damaged = Inspection::read(source, "ydd", 8192.into(), false);
        assert!(damaged.issue.is_some() && damaged.mesh.is_none());
        Ok(())
    }

    #[test]
    fn repeated_rows_count_assets_and_recheck_visibility_gaps_and_physics() -> Result<()> {
        let first = crate::pack::Item {
            model: "garment.ydd".into(),
            textures: vec!["garment.ytd".into()],
            hide_texture_advice: true,
            ..Default::default()
        };
        let mut p = Project {
            items: vec![first; 5],
            addon: false,
            ..Default::default()
        };
        p.items[2].texture_gaps.insert(0);
        p.items[3].hide_texture_advice = false;
        p.items[4].physics = Some("garment.yld".into());
        let mut cache = CheckCache::default();
        for (path, ext, size, advice_only, issue) in [
            ("garment.ydd", "ydd", 100, false, None),
            (
                "garment.ytd",
                "ytd",
                25,
                true,
                Some((false, "size warning".to_string())),
            ),
            (
                "garment.yld",
                "yld",
                12,
                false,
                Some((true, "damaged physics".to_string())),
            ),
        ] {
            cache
                .diagnostics
                .insert((path, ext), cache.inspections.len());
            cache.inspections.push(Inspection {
                watchable: false,
                size,
                hash: Some([0; 32]),
                issue,
                advice_only,
                mesh: None,
                maps: None,
            });
        }
        let findings = check_cached(&p, &mut cache)?;
        assert_eq!(cache.totals.bytes, 612);
        assert_eq!(cache.totals.references, 10);
        assert_eq!(
            findings
                .iter()
                .filter(|f| f.detail == "size warning")
                .map(|f| f.item)
                .collect::<Vec<_>>(),
            [3]
        );
        assert!(
            findings
                .iter()
                .any(|f| f.item == 4 && f.detail == "damaged physics")
        );
        Ok(())
    }

    #[test]
    fn recovery_reuses_exact_snapshots_but_rebuilds_ambiguous_paths() -> Result<()> {
        use std::sync::Arc;
        let previous: KnownAssets = Arc::new(HashMap::from([
            ("shirt.YDD".into(), [1; 32]),
            ("colour.ytd".into(), [2; 32]),
        ]));
        let mut cache = CheckCache::default();
        cache.diagnostics.insert(("shirt.YDD", "ydd"), 0);
        cache.diagnostics.insert(("colour.ytd", "ytd"), 1);
        cache.inspections = vec![
            Inspection { hash: Some([1; 32]), ..Default::default() },
            Inspection { hash: Some([2; 32]), ..Default::default() },
        ];
        assert!(Arc::ptr_eq(&previous, &recovery_assets(&cache, &previous)?));
        cache.inspections[1].hash = Some([3; 32]);
        cache.inspections[1].issue = Some((true, "Unreadable".into()));
        assert!(Arc::ptr_eq(&previous, &recovery_assets(&cache, &previous)?));
        cache.inspections[1].issue = Some((false, "Advice".into()));
        let changed = recovery_assets(&cache, &previous)?;
        assert_eq!(changed["colour.ytd"], [3; 32]);
        assert_eq!(previous["colour.ytd"], [2; 32]);

        cache.diagnostics.remove(&("colour.ytd", "ytd"));
        cache.diagnostics.insert(("shirt.YDD", "ytd"), 1);
        cache.inspections[1].hash = None;
        let pruned = recovery_assets(&cache, &previous)?;
        assert_eq!(pruned.len(), 1);
        assert_eq!(pruned["shirt.YDD"], [1; 32]);
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn serial_inspection_uses_watched_results_for_matching_kind_only() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("shirt.ydd");
        std::fs::write(&file, b"not a valid asset")?;
        let items = [crate::pack::Item {
            model: file.to_string_lossy().into_owned(),
            ..Default::default()
        }];
        let path = items[0].model.as_str();
        let mut watch = Watched::default();
        watch.start(&items, TextureLimits::default())?;
        let mut prior = CheckCache::default();
        prior.diagnostics.insert((path, "ydd"), 0);
        prior.inspections.push(Inspection {
            watchable: true,
            hash: Some([7; 32]),
            size: 1234,
            ..Default::default()
        });
        assert!(watch.finish(&prior));
        let mut cache = CheckCache {
            interactive: true,
            watched: Some(watch),
            ..Default::default()
        };
        cache.prepare_assets(&items, 1)?;
        assert_eq!(cache.inspect(path, "ydd", false), None);
        assert_eq!(cache.hash(path, "ydd"), Some([7; 32]));
        assert_eq!(cache.totals.bytes, 1234);
        assert!(matches!(cache.inspect(path, "ytd", false), Some((true, _))));
        Ok(())
    }

    #[test]
    fn recovery_uses_only_successful_inspections_and_never_masks_validation() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let image = tmp.path().join("colour.png");
        let texture = tmp.path().join("colour.ytd");
        let path = texture.to_string_lossy().into_owned();
        let write = |red| -> Result<[u8; 32]> {
            image::RgbaImage::from_pixel(8, 8, image::Rgba([red, 20, 50, 255])).save(&image)?;
            crate::texture::write_clothing_ytd(&image, "colour", &texture)?;
            Ok(Sha256::digest(std::fs::read(&texture)?).into())
        };
        let mut project = Project::default();
        project.items.push(crate::pack::Item {
            textures: vec![path.clone(), path.clone()],
            ..Default::default()
        });
        let mut watch = Watched::default();
        let first = write(10)?;
        let (_, _, known) = scan_for_recovery(&project, Some(&mut watch), &Default::default())?;
        assert_eq!(known.len(), 1);
        assert_eq!(known[&path], first);
        std::fs::remove_file(&texture)?;
        let (missing, _, absent) = scan_for_recovery(&project, None, &known)?;
        assert!(std::sync::Arc::ptr_eq(&absent, &known));
        assert_eq!(absent[&path], first);
        assert!(missing.iter().any(|f| f.fatal && f.variation == Some(0)));
        std::fs::write(&texture, b"broken")?;
        let (damaged, _, retained) = scan_for_recovery(&project, Some(&mut watch), &absent)?;
        assert_eq!(retained[&path], first);
        assert_eq!(
            serde_json::to_vec(&damaged)?,
            serde_json::to_vec(&check_project(&project)?.0)?
        );
        std::fs::remove_file(&texture)?;
        let second = write(250)?;
        let (_, _, refreshed) = scan_for_recovery(&project, None, &retained)?;
        assert_ne!(second, first);
        assert_eq!(refreshed[&path], second);
        assert_eq!(known[&path], first);
        project.items[0].textures.clear();
        let (_, _, pruned) = scan_for_recovery(&project, Some(&mut watch), &refreshed)?;
        assert!(pruned.is_empty());
        Ok(())
    }

    #[test]
    fn shared_worker_rechecks_files_against_full_scan() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let png = tmp.path().join("sample.png");
        image::RgbaImage::from_pixel(8, 8, image::Rgba([40, 50, 60, 255])).save(&png)?;
        let ytd = tmp.path().join("sample.ytd");
        crate::texture::write_clothing_ytd(&png, "sample", &ytd)?;
        let mut project = Project::default();
        let mut item = crate::pack::Item::default();
        for i in 0..35 {
            let path = tmp.path().join(format!("sample{i}.ytd"));
            std::fs::copy(&ytd, &path)?;
            item.textures.push(path.to_string_lossy().into_owned());
        }
        project.items.push(item);
        for pass in 0..3 {
            if pass == 1 {
                std::fs::write(&project.items[0].textures[16], b"damaged")?;
            }
            if pass == 2 {
                std::fs::remove_file(&project.items[0].textures[34])?;
            }
            let (fast, totals) = scan_project(&project, true)?;
            let (full, expected) = scan_project(&project, false)?;
            assert_eq!(serde_json::to_vec(&fast)?, serde_json::to_vec(&full)?);
            assert_eq!(
                (totals.references, totals.bytes),
                (expected.references, expected.bytes)
            );
            assert_eq!(
                fast.iter()
                    .filter(|f| f.fatal && f.variation.is_some())
                    .count(),
                pass
            );
        }
        Ok(())
    }

    #[test]
    fn inspection_memo_keys_content_and_texture_limits() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let png = tmp.path().join("sample.png");
        let ytd = tmp.path().join("sample.ytd");
        image::RgbaImage::from_pixel(8, 8, image::Rgba([40, 50, 60, 255])).save(&png)?;
        crate::texture::write_clothing_ytd(&png, "sample", &ytd)?;
        let path = ytd.to_str().unwrap();
        let normal = Inspection::read(path, "ytd", 16u32.into(), true);
        assert!(normal.hash.is_some());
        let strict = Inspection::read(path, "ytd", 4u32.into(), true);
        assert!(std::sync::Arc::ptr_eq(
            normal.maps.as_ref().unwrap(),
            strict.maps.as_ref().unwrap()
        ));
        assert!(
            strict
                .issue
                .as_ref()
                .is_some_and(|(_, message)| message.contains("over 4px"))
        );
        assert_eq!(
            Inspection::read(path, "ytd", 16u32.into(), true).issue,
            normal.issue
        );
        let modified = ytd.metadata()?.modified()?;
        let mut changed = std::fs::read(&ytd)?;
        // Alter a version byte without damaging the deflate stream or changing length.
        changed[4] ^= 1;
        std::fs::write(&ytd, &changed)?;
        File::options()
            .write(true)
            .open(&ytd)?
            .set_modified(modified)?;
        let reread = Inspection::read(path, "ytd", 16u32.into(), true);
        assert_eq!(reread.hash, Some(Sha256::digest(&changed).into()));
        assert_ne!(reread.hash, normal.hash);
        Ok(())
    }

    #[test]
    fn inspection_slots_survive_job_and_garment_window_boundaries() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut item = crate::pack::Item::default();
        for i in 0..MAX_WINDOW_JOBS + 1 {
            let path = tmp.path().join(format!("{i}.ytd"));
            if i == 0 || i >= MAX_WINDOW_JOBS - 1 {
                let mut bytes = vec![0; i + 17];
                bytes[..4].copy_from_slice(b"RSC7");
                std::fs::write(&path, bytes)?;
            }
            item.textures.push(path.to_string_lossy().into_owned());
        }
        let mut tail = crate::pack::Item::default();
        tail.textures.push(item.textures[0].clone());
        tail.textures
            .push(tmp.path().join("other.ytd").to_string_lossy().into_owned());
        let mut cache = CheckCache::default();
        cache.prepare_assets(std::slice::from_ref(&item), 4)?;
        cache.prepare_assets(std::slice::from_ref(&tail), 4)?;
        assert_eq!(cache.reads, MAX_WINDOW_JOBS + 2);
        for index in [0, MAX_WINDOW_JOBS - 1, MAX_WINDOW_JOBS, 0] {
            let before = cache.totals.bytes;
            cache.inspect(&item.textures[index], "ytd", false);
            assert_eq!(cache.totals.bytes - before, (index + 17) as u64);
        }
        assert_eq!(cache.reads, MAX_WINDOW_JOBS + 2);
        Ok(())
    }

    #[test]
    fn parallel_inspection_deduplicates_reads_but_counts_each_reference() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut item = crate::pack::Item::default();
        for i in 0..24 {
            let path = tmp.path().join(format!("sample_{i}.ytd"));
            if i != 10 {
                std::fs::write(&path, b"RSC7abcdefghijklmnop")?;
            }
            item.textures.push(path.to_string_lossy().into_owned());
        }
        let mut second = item.clone();
        second.textures.splice(
            0..0,
            std::iter::repeat_n(item.textures[0].clone(), MAX_WINDOW_JOBS),
        );
        second
            .textures
            .push(tmp.path().join("tail.ytd").to_string_lossy().into_owned());
        let items = [item, second];
        let mut serial = CheckCache::default();
        let mut parallel = CheckCache::default();
        parallel.prepare_assets(&items, 4)?;
        assert_eq!(parallel.reads, 25);
        assert_eq!(parallel.totals.references, 0);
        for item in &items {
            for path in &item.textures {
                assert_eq!(
                    parallel.inspect(path, "ytd", false),
                    serial.inspect(path, "ytd", false)
                );
            }
        }
        assert_eq!(parallel.reads, 25);
        assert_eq!(parallel.totals.references, 49 + MAX_WINDOW_JOBS);
        assert_eq!(parallel.totals.bytes, serial.totals.bytes);
        Ok(())
    }

    #[test]
    fn conditional_mode_error_does_not_blame_the_first_target() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let item = |slot: &str| crate::pack::Item {
            gender: "female".into(),
            slot: slot.into(),
            model: dir.path().join(format!("{slot}.ydd")).display().to_string(),
            ..Default::default()
        };
        let mut p = Project {
            addon: false,
            items: vec![item("uppr"), item("jbib")],
            ..Default::default()
        };
        p.items[1]
            .alternates
            .push(dir.path().join("alt.ydd").display().to_string());
        crate::pack::set_conditional_alternation(&mut p.items, 0, 1, true)?;
        let (findings, _) = check_project(&p)?;
        let issue = findings
            .iter()
            .find(|f| f.detail.contains("switches require add-on"))
            .context("Expected mode error")?;
        assert!(issue.fatal && issue.project_level && !issue.linked_to(&p.items));
        Ok(())
    }

    #[test]
    fn project_findings_keep_scope_across_subset_and_cached_pages() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let missing = |file: &str| dir.path().join(file).to_string_lossy().into_owned();
        let model = missing("hat.ydd");
        let p = Project {
            makeup: [("invalid.ytd".into(), missing("invalid.ytd"))].into(),
            items: vec![crate::pack::Item {
                model: model.clone(),
                slot: "p_head".into(),
                gender: "female".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let rev = format!("scope-{}", uuid::Uuid::new_v4().simple());
        let first = page_and_cache(&p, &rev, Some(&[17]), 0, 50, Some(true))?;
        let id = first.report_id.as_deref().context("Expected report ID")?;
        let (cached, _) =
            load_cached_page(id, &rev, 0, 50, Some(true))?.context("Expected cached errors")?;
        for page in [&first, &cached] {
            let makeup = page
                .findings
                .iter()
                .find(|f| f.asset == "invalid.ytd")
                .unwrap();
            assert!(makeup.project_level && makeup.fatal);
            assert_eq!(makeup.item, 0);
            assert_eq!(serde_json::to_value(makeup)?["project_level"], true);
            let garment = page.findings.iter().find(|f| f.asset == model).unwrap();
            assert!(!garment.project_level && garment.fatal);
            assert_eq!(garment.item, 17);
            assert!(
                serde_json::to_value(garment)?
                    .get("project_level")
                    .is_none()
            );
        }
        let legacy: Finding = serde_json::from_str(
            r#"{"item":0,"asset":"hat.ydd","fatal":true,"detail":"missing"}"#,
        )?;
        assert!(!legacy.project_level);
        Ok(())
    }

    #[test]
    fn failed_report_writes_preserve_the_existing_file() -> Result<()> {
        use std::io::Write;
        let dir = tempfile::tempdir()?;
        let report = dir.path().join("report.txt");
        write_text_report(&report, "previous")?;
        assert!(write_report(&report, &[], &[]).is_err());
        assert!(replace_report(&report, |file| {
            file.write_all(b"partial")?;
            anyhow::bail!("disk full")
        }).is_err());
        assert_eq!(std::fs::read_to_string(&report)?, "previous");
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 1);
        Ok(())
    }

    #[test]
    fn report_keeps_schema_and_replaces_complete_file() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let output = dir.path().join("report.json");
        std::fs::write(&output, b"previous")?;
        let findings = [Finding {
            project_level: false,
            alternate: None,
            variation: None,
            item: 1,
            asset: "shirt.ydd".into(),
            fatal: true,
            detail: "missing".into(),
        }];
        let warnings = ["missing texture".to_string()];
        write_report(&output, &findings, &warnings)?;
        let result: serde_json::Value = serde_json::from_slice(&std::fs::read(&output)?)?;
        assert_eq!(
            result,
            serde_json::json!({"findings":findings,"import":warnings})
        );
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 1);
        Ok(())
    }

    #[test]
    fn overflow_guidance_depends_on_export_mode() {
        let mut p = Project {
            items: vec![crate::pack::Item {
                textures: vec![String::new(); 28],
                ..Default::default()
            }],
            ..Default::default()
        };
        for (addon, guidance) in [
            (true, "Add-on export automatically"),
            (false, "Detach textures"),
        ] {
            p.addon = addon;
            assert!(
                check(&p)
                    .unwrap()
                    .iter()
                    .any(|f| f.fatal != addon && f.detail.starts_with(guidance))
            );
        }
    }

    #[test]
    fn build_summary_counts_custom_mask_and_companion_files() -> Result<()> {
        let root = tempfile::tempdir()?;
        let asset = |name: &str| -> Result<String> {
            let p = root.path().join(name);
            std::fs::write(&p, b"RSC7abcdefghijklmnop")?;
            Ok(p.display().to_string())
        };
        let mut item = crate::pack::Item {
            model: asset("head.ydd")?,
            slot: "p_head".into(),
            gender: "male".into(),
            textures: vec![asset("head.ytd")?],
            alternates: vec![asset("head_1.ydd")?],
            physics: Some(asset("head.yld")?),
            ..Default::default()
        };
        item.set_first_person_mask(Some(crate::pack::FirstPersonMask {
            model: "visor".into(),
            offset: [0.; 3],
            custom: Some(crate::pack::FirstPersonMaskAssets {
                drawable: asset("visor.ydr")?,
                archetypes: asset("visor.ytyp")?,
                texture: Some(asset("visor.ytd")?),
            }),
        }))?;
        let project = Project {
            items: vec![item],
            addon: true,
            ..Default::default()
        };
        let (_, totals) = check_project(&project)?;
        assert_eq!((totals.references, totals.bytes), (7, 140));
        Ok(())
    }

    #[test]
    fn project_advice_filters_preserve_decode_and_missing_file_findings() -> Result<()> {
        for (external, embedded) in [(false, false), (true, false), (false, true), (true, true)] {
            let p = Project {
                mute_ytd_advice: external,
                mute_embedded_advice: embedded,
                items: vec![crate::pack::Item {
                    model: "shirt.ydd".into(),
                    textures: vec![
                        "shirt.ytd".into(),
                        "broken.ytd".into(),
                        "missing.ytd".into(),
                    ],
                    ..Default::default()
                }],
                ..Default::default()
            };
            let mut cache = CheckCache::default();
            for (name, ext, advice_only, fatal) in [
                ("shirt.ydd", "ydd", true, false),
                ("shirt.ytd", "ytd", true, false),
                ("broken.ytd", "ytd", false, false),
                ("missing.ytd", "ytd", false, true),
            ] {
                cache
                    .diagnostics
                    .insert((name, ext), cache.inspections.len());
                cache.inspections.push(Inspection {
                    watchable: false,
                    issue: Some((fatal, name.into())),
                    size: 100,
                    hash: None,
                    advice_only,
                    mesh: None,
                    maps: None,
                });
            }
            let findings = check_cached(&p, &mut cache)?;
            let present = |name: &str| findings.iter().any(|f| f.detail == name);
            assert_eq!(present("shirt.ydd"), !embedded);
            assert_eq!(present("shirt.ytd"), !external);
            assert!(present("broken.ytd"));
            assert!(
                findings
                    .iter()
                    .any(|f| f.detail == "missing.ytd" && f.fatal)
            );
        }
        Ok(())
    }

    #[test]
    fn validation_defers_unique_variants_and_preserves_order() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let asset = |name: &str| -> Result<String> {
            let path = dir.path().join(name);
            std::fs::write(&path, format!("RSC7abcdefghijklmnop{name}"))?;
            Ok(path.to_string_lossy().into_owned())
        };
        let mut item = crate::pack::Item {
            model: asset("one.ydd")?,
            textures: vec![asset("a.ytd")?, asset("b.ytd")?],
            ..Default::default()
        };
        let mut p = Project {
            addon: true,
            items: vec![item.clone()],
            ..Default::default()
        };
        let mut cache = CheckCache::default();
        check_cached(&p, &mut cache)?;
        assert_eq!((cache.reads, cache.hashes_computed), (3, 1));
        item.textures.reverse();
        p.items.extend([item.clone(), item.clone()]);
        let mut cache = CheckCache::default();
        let report = check_cached(&p, &mut cache)?;
        assert_eq!((cache.reads, cache.hashes_computed), (3, 3));
        assert_eq!(cache.totals.references, 9);
        assert_eq!(cache.totals.bytes, 3 * (20 * 3 + 7 + 5 + 5));
        assert!(
            report
                .iter()
                .any(|f| f.item == 1 && f.detail.contains("different textures"))
        );
        assert!(report.iter().any(|f|f.item==2 && f.detail.starts_with("Identical model and textures to #2.")));
        std::fs::remove_file(&item.textures[0])?;
        assert_eq!(check(&p).unwrap().iter().filter(|f| f.fatal).count(), 3);
        Ok(())
    }

    #[test]
    #[ignore = "Requires VCLOTH_SAMPLE with owned Legacy YDD and YTD files"]
    fn validate_shared_library_at_scale() -> Result<()> {
        let (items, _) = crate::pack::scan_paths(
            &[std::path::PathBuf::from(std::env::var("VCLOTH_SAMPLE")?)],
            "female",
        )?;
        let mut row = items
            .iter()
            .find(|item| !item.textures.is_empty())
            .context("Missing textured sample")?
            .clone();
        row.textures = items
            .iter()
            .flat_map(|x| x.textures.iter())
            .take(28)
            .cloned()
            .collect();
        assert_eq!(row.textures.len(), 28);
        row.alternates.clear();
        row.physics = None;
        let p = Project {
            addon: true,
            items: vec![row; 100_000],
            ..Default::default()
        };
        let mut cache = CheckCache::default();
        let start = std::time::Instant::now();
        let report = check_cached(&p, &mut cache)?;
        eprintln!(
            "100000 x 28 shared asset checks in {:?}, {} inspections, {} hashes",
            start.elapsed(),
            cache.reads,
            cache.hashes_computed
        );
        assert_eq!(cache.totals.references, 2_900_000);
        let row = &p.items[0];
        let per_garment = std::iter::once(&row.model)
            .chain(&row.textures)
            .map(|path| std::fs::metadata(path).unwrap().len())
            .sum::<u64>();
        assert_eq!(cache.totals.bytes, 100_000 * per_garment);
        assert_eq!(cache.reads, 29);
        assert_eq!(cache.hashes_computed, 29);
        assert!(!report.iter().any(|f| f.fatal));
        assert_eq!(
            report
                .iter()
                .filter(|f| f.detail.starts_with("Add-on export automatically splits"))
                .count(),
            100_000
        );
        assert_eq!(
            report
                .iter()
                .filter(|f| f.detail.starts_with("Identical model"))
                .count(),
            99_999
        );
        Ok(())
    }

    #[test]
    fn cleanup_groups_skip_unavailable_models_without_renumbering() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = |name: &str| dir.path().join(name).display().to_string();
        std::fs::write(path("a.ydd"), b"model")?;
        std::fs::write(path("b.ydd"), b"model")?;
        std::fs::write(path("other.ydd"), b"other")?;
        let row = crate::pack::Item {
            gender: "female".into(),
            slot: "jbib".into(),
            model: path("a.ydd"),
            ..Default::default()
        };
        let mut items = vec![row; 10];
        items[0].model = path("missing.ydd");
        items[2].gender = "male".into();
        items[3].model = dir.path().display().to_string();
        items[4].model = path("other.ydd");
        items[5].model = path("missing.ydd");
        items[6].model = path("b.ydd");
        items[7].reserved_drawable = true;
        items[8].reserved_drawable = true;
        items[8].model = path("missing.ydd");
        items[9].gender = "male".into();
        let (groups, skipped) = cleanup_groups(&items)?;
        assert_eq!(groups, [vec![1, 6], vec![2, 9]]);
        assert_eq!(skipped, [0, 3, 5].into());
        assert!(duplicate_groups(&items).is_err());
        assert!(import_matches(&[], &items).is_err());

        let token = crate::progress::Cancellation::default();
        token.cancel();
        let cancelled = crate::progress::with_cancellation(Some(token), || cleanup_groups(&items));
        assert!(cancelled.unwrap_err().to_string().contains("Cancelled"));
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn cleanup_groups_retry_locked_models_on_the_next_scan() -> Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("locked.ydd");
        std::fs::write(&path, b"model")?;
        let items = vec![crate::pack::Item {
            model: path.display().to_string(),
            ..Default::default()
        }; 2];
        let lock = File::options().read(true).share_mode(0).open(&path)?;
        let (groups, skipped) = cleanup_groups(&items)?;
        assert!(groups.is_empty());
        assert_eq!(skipped, [0, 1].into());
        drop(lock);
        assert_eq!(cleanup_groups(&items)?, (vec![vec![0, 1]], BTreeSet::new()));
        Ok(())
    }

    #[test]
    fn duplicate_warnings_cleanup_and_merges_stay_within_gender() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = |name: &str| -> Result<String> {
            let path = dir.path().join(name);
            std::fs::write(&path, format!("RSC7abcdefghijklmnop{name}"))?;
            Ok(path.display().to_string())
        };
        let male = crate::pack::Item {
            model: file("shared.ydd")?,
            textures: vec![file("a.ytd")?],
            gender: "male".into(),
            slot: "jbib".into(),
            ..Default::default()
        };
        let mut female = male.clone();
        female.gender = "female".into();
        let mut project = Project {
            addon: true,
            items: vec![male.clone(), female.clone()],
            ..Default::default()
        };
        assert!(
            check(&project)?
                .iter()
                .all(|f| f.duplicate_peer().is_none())
        );
        assert!(duplicate_groups(&project.items)?.is_empty());
        assert!(exact_duplicates(&project.items)?.is_empty());
        assert!(merge_marked(&project.items, &[0, 1].into(), 0).is_err());
        project.items.extend([female.clone(), male]);
        female.textures = vec![file("b.ytd")?];
        project.items.push(female);
        let mut warnings: Vec<_> = check(&project)?
            .into_iter()
            .filter(|f| f.duplicate_peer().is_some())
            .collect();
        let pairs: Vec<_> = warnings
            .iter()
            .map(|f| (f.item, f.duplicate_peer().unwrap()))
            .collect();
        assert_eq!(pairs, [(2, 1), (3, 0), (4, 1)]);
        assert!(warnings[2].detail.contains("different textures"));
        // A previous scan can still be visible while a gender edit is being checked.
        let mut edited = project.items.clone();
        assert!(warnings[0].linked_to(&edited));
        edited[1].gender = "male".into();
        assert!(!warnings[0].linked_to(&edited));
        assert!(!warnings[2].linked_to(&edited));
        assert!(warnings[1].linked_to(&edited));
        warnings[0].remap(&[1, 4, 6, 8, 9]);
        assert_eq!(
            (warnings[0].item, warnings[0].duplicate_peer()),
            (6, Some(4))
        );
        assert_eq!(
            duplicate_groups(&project.items)?,
            [vec![0, 3], vec![1, 2, 4]]
        );
        assert_eq!(exact_duplicates(&project.items)?, [(2, 1), (3, 0)].into());
        Ok(())
    }

    #[test]
    fn duplicate_issues_match_review_assignments_and_distinguish_settings() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("shared.ydd");
        std::fs::write(&path, b"RSC7abcdefghijklmnop")?;
        let row = crate::pack::Item {
            gender: "female".into(),
            slot: "jbib".into(),
            model: path.display().to_string(),
            ..Default::default()
        };
        let mut p = Project {
            addon: true,
            items: vec![row; 6],
            ..Default::default()
        };
        p.items[1].slot = "lowr".into();
        p.items[2].suffix = "r".into();
        p.items[3].tags.push("custom".into());
        p.items[4] = p.items[3].clone();
        p.items[5].reserved_drawable = true;
        let mut cache = CheckCache::default();
        let findings: Vec<_> = check_cached(&p, &mut cache)?
            .into_iter()
            .filter(|f| f.duplicate_peer().is_some())
            .collect();
        assert_eq!(findings.len(), 2);
        assert!(findings[0].detail.starts_with("Same model as #1 "));
        assert!(
            findings[1]
                .detail
                .starts_with("Identical model and textures to #4.")
        );
        assert_eq!((cache.reads, cache.hashes_computed), (1, 1));
        assert_eq!(duplicate_groups(&p.items)?, [vec![0, 3, 4]]);
        p.items[3].suffix = "r".into();
        assert!(!findings[0].linked_to(&p.items));
        Ok(())
    }

    #[test]
    fn duplicates_and_repairs() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut p = Project {
            addon: true,
            ..Default::default()
        };
        for j in 0..3 {
            let file = dir.path().join(format!("{j}.ydd"));
            std::fs::write(&file, b"RSC7abcdefghijklmnop")?;
            p.items.push(crate::pack::Item {
                model: file.to_string_lossy().into(),
                ..Default::default()
            });
        }
        let tex = dir.path().join("t.ytd");
        p.items[2].textures.push(tex.to_string_lossy().into());
        assert!(check(&p).unwrap().iter().any(|f| f.fatal));
        std::fs::write(tex, b"RSC7abcdefghijklmnop")?;
        p.items.push(p.items[2].clone());
        p.items.push(p.items[2].clone());
        let report = check(&p).unwrap();
        for index in [3, 4] {
            assert!(
                report.iter().any(|f| f.item == index
                    && f.detail.starts_with("Identical model and textures to #3."))
            );
        }
        assert!(!report.iter().any(|f| f.fatal));
        assert!(report.iter().any(|f| f.detail.contains("could not decode")));
        assert!(
            report
                .iter()
                .any(|f| f.detail.contains("different textures"))
        );
        for (enhanced, edition) in [(true, "Enhanced"), (false, "Legacy")] {
            let result = server(
                dir.path(),
                &Project::default(),
                enhanced,
                "demo",
                None,
                false,
            )?;
            assert!(result.report.starts_with(edition), "{}", result.report);
        }
        Ok(())
    }

    #[test]
    fn paired_collision() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let legacy = dir.path().join("Legacy");
        let enhanced = dir.path().join("Enhanced");
        std::fs::create_dir(&legacy)?;
        std::fs::create_dir(&enhanced)?;
        let model = legacy.join("MP_M_FREEMODE_01_Demo^JBIB_000_R.ydd");
        std::fs::write(&model, b"RSC7abcdefghijklmnop")?;
        std::fs::write(enhanced.join("other.ymt"), [1])?;
        let mut p = Project {
            addon: true,
            ..Default::default()
        };
        p.items.push(crate::pack::Item {
            gender: "male".into(),
            slot: "jbib".into(),
            model: model.to_string_lossy().into(),
            ..Default::default()
        });
        let a = server(dir.path(), &p, false, "demo", None, false)?.report;
        assert!(
            a.contains("Shared drawable") && a.contains("1 distinct drawables"),
            "{a}"
        );
        p.collection_name = "demo".into();
        let custom = server(dir.path(), &p, false, "different", None, false)?;
        assert!(custom.report.contains("Shared drawable"));
        let b = server(dir.path(), &p, true, "demo", None, false)?.report;
        assert!(
            !b.contains("Shared drawable") && b.contains("1 server + 1 planned"),
            "{b}"
        );
        Ok(())
    }

    #[test]
    fn counts_combined_variations_and_drawables() {
        let mut inventory = Inventory::default();
        for i in 0..129 {
            let name = format!("mp_f_freemode_01_a^jbib_{i:03}_u.ydd");
            inventory.record(&name, name.clone(), 1, i == 128);
            for v in ['a', 'b'] {
                inventory.record(
                    &format!("mp_f_freemode_01_a^jbib_diff_{i:03}_{v}_uni.ytd"),
                    name.clone(),
                    2,
                    i == 128,
                );
            }
        }
        let report = inventory.report(false, false).report;
        assert!(report.contains("258 estimated variations (OVER)"));
        assert!(report.contains("645 combined"));
    }
}

/// Find the active drawable under other names, without opening its textures.
pub fn matching_models(
    items: &[crate::pack::Item],
    active: usize,
) -> Result<(std::collections::BTreeSet<usize>, usize)> {
    let source = items.get(active).context("Select a garment first.")?;
    let size = std::fs::metadata(&source.model)
        .context("Missing selected model")?
        .len();
    let key = digest(&source.model).context("Cannot read selected model")?;
    let mut cache = HashMap::from([(source.model.as_str(), Some(true))]);
    let mut marked = std::collections::BTreeSet::new();
    let mut skipped = 0;
    for (index, item) in items.iter().enumerate() {
        crate::progress::checkpoint()?;
        if index % 128 == 0 {
            crate::progress::report(format_args!(
                "Comparing model {} of {}",
                index + 1,
                items.len()
            ));
        }
        if item.gender != source.gender || item.slot != source.slot {
            continue;
        }
        match cache.entry(item.model.as_str()).or_insert_with(|| {
            let metadata = std::fs::metadata(&item.model).ok()?;
            if !metadata.is_file() {
                return None;
            }
            if metadata.len() != size {
                return Some(false);
            }
            digest(&item.model).ok().map(|hash| hash == key)
        }) {
            Some(true) => {
                marked.insert(index);
            }
            Some(false) => {}
            None => skipped += 1,
        }
    }
    Ok((marked, skipped))
}

/// Report potential matches without touching textures or changing either list.
/// A combined index below existing.len() refers to an existing garment.
pub(crate) fn import_matches(
    existing: &[crate::pack::Item],
    incoming: &[crate::pack::Item],
) -> Result<Vec<(usize, usize)>> {
    model_matches(existing, incoming, None)
}

// Only bulk cleanup may omit unreadable incoming models. Keep original row
// numbers throughout so the review and export mapping refer to the same rows.
fn model_matches(
    existing: &[crate::pack::Item],
    incoming: &[crate::pack::Item],
    mut skipped: Option<&mut BTreeSet<usize>>,
) -> Result<Vec<(usize, usize)>> {
    if incoming.is_empty() {
        return Ok(Vec::new());
    }
    let mut lengths = HashMap::new();
    let mut candidates = HashMap::new();
    for (index, item) in incoming.iter().enumerate() {
        crate::progress::checkpoint()?;
        if index % 128 == 0 {
            crate::progress::report(format_args!(
                "Checking {}model {} of {}",
                if skipped.is_some() { "" } else { "imported " },
                index + 1,
                incoming.len()
            ));
        }
        if skipped.is_some() && item.reserved_drawable {
            continue;
        }
        let path = item.model.as_str();
        let size = match lengths.entry(path) {
            std::collections::hash_map::Entry::Occupied(entry) => *entry.get(),
            std::collections::hash_map::Entry::Vacant(entry) => {
                let metadata = File::open(path).and_then(|file| file.metadata());
                let size = if skipped.is_some() {
                    metadata.ok().filter(|m| m.is_file()).map(|m| m.len())
                } else {
                    let metadata = metadata.with_context(|| format!("Cannot read imported model {path}"))?;
                    anyhow::ensure!(metadata.is_file(), "Imported model is not a file: {path}");
                    Some(metadata.len())
                };
                *entry.insert(size)
            }
        };
        if let Some(rows) = skipped.as_deref_mut() && size.is_none() {
            rows.insert(index);
            continue;
        }
        candidates
            .entry(assignment(item))
            .or_insert_with(HashMap::new)
            .entry(size)
            .and_modify(|repeated| *repeated = true)
            .or_insert(false);
    }

    // A single incoming model with no existing candidate needs no byte comparison.
    let mut hashes = HashMap::new();
    let mut first = HashMap::new();
    let mut matches = Vec::new();
    let total = existing.len() + incoming.len();
    for (index, item) in existing.iter().chain(incoming).enumerate() {
        crate::progress::checkpoint()?;
        if index % 128 == 0 || index + 1 == total {
            crate::progress::report(format_args!("Comparing model {} of {total}", index + 1));
        }
        if skipped.is_some() && item.reserved_drawable {
            continue;
        }
        let slot = assignment(item);
        let Some(sizes) = candidates.get_mut(&slot) else {
            continue;
        };
        let path = item.model.as_str();
        let size = lengths.entry(path).or_insert_with(|| {
            std::fs::metadata(path)
                .ok()
                .filter(|m| m.is_file())
                .map(|m| m.len())
        });
        let Some(repeated) = sizes.get_mut(size) else {
            continue;
        };
        if index < existing.len() {
            *repeated = true;
        } else if !*repeated {
            continue;
        }
        let Some(hash) = *hashes.entry(path).or_insert_with(|| digest(path).ok()) else {
            crate::progress::checkpoint()?;
            if let Some(rows) = skipped.as_deref_mut() {
                rows.insert(index);
                continue;
            }
            anyhow::ensure!(index < existing.len(), "Cannot read imported model {path}");
            continue;
        };
        let original = *first.entry((slot, hash)).or_insert(index);
        if index >= existing.len() && original != index {
            matches.push((index - existing.len(), original));
        }
    }
    crate::progress::checkpoint()?;
    Ok(matches)
}

pub(crate) fn duplicate_groups(items: &[crate::pack::Item]) -> Result<Vec<Vec<usize>>> {
    grouped_models(items, None)
}

pub(crate) fn cleanup_groups(
    items: &[crate::pack::Item],
) -> Result<(Vec<Vec<usize>>, BTreeSet<usize>)> {
    let mut skipped = BTreeSet::new();
    let groups = grouped_models(items, Some(&mut skipped))?;
    Ok((groups, skipped))
}

fn grouped_models(
    items: &[crate::pack::Item],
    skipped: Option<&mut BTreeSet<usize>>,
) -> Result<Vec<Vec<usize>>> {
    let _t = crate::profile::span("duplicates.groups");
    let mut groups = std::collections::BTreeMap::new();
    for (row, first) in model_matches(&[], items, skipped)? {
        crate::progress::checkpoint()?;
        let group = groups.entry(first).or_insert_with(|| vec![first]);
        group.push(row);
    }
    Ok(groups
        .into_values()
        .filter_map(|mut rows| {
            rows.retain(|&i| !items[i].reserved_drawable);
            (rows.len() > 1).then_some(rows)
        })
        .collect())
}

/// Return redundant row -> first retained row. Only read companions for
/// repeated models. Keep switch participants and custom mask assets intact.
pub fn exact_duplicates(
    items: &[crate::pack::Item],
) -> Result<std::collections::BTreeMap<usize, usize>> {
    exact_in_group(items, None)
}
pub(crate) fn exact_in_group(
    items: &[crate::pack::Item],
    group: Option<&[usize]>,
) -> Result<std::collections::BTreeMap<usize, usize>> {
    exact_matches(items, group, CheckCache::default())
}

// The optimiser already hashed every resource. Project its staged bytes onto
// the original paths without changing the project or authorising any removal.
pub(crate) fn projected_duplicates<'a>(
    items: &'a [crate::pack::Item],
    hashes: impl Iterator<Item = (&'a str, [u8; 32])>,
) -> Result<Vec<[usize; 2]>> {
    let cache = CheckCache {
        hashes: hashes.map(|(path, hash)| (path, Some(hash))).collect(),
        ..Default::default()
    };
    Ok(exact_matches(items, None, cache)?
        .into_iter()
        .map(|(row, first)| [row + 1, first + 1])
        .collect())
}

fn exact_matches<'a>(
    items: &'a [crate::pack::Item],
    group: Option<&[usize]>,
    mut cache: CheckCache<'a>,
) -> Result<std::collections::BTreeMap<usize, usize>> {
    let mut first_model = HashMap::new();
    let mut first_variant = HashMap::new();
    let mut redundant = std::collections::BTreeMap::new();
    // Deleting even a normal copy before a reservation would renumber it.
    let mut protected = HashMap::new();
    for (idx, item) in items.iter().enumerate() {
        if item.reserved_drawable {
            protected.insert((&item.gender, &item.slot), idx);
        }
    }
    let signature = |cache: &mut CheckCache<'a>, row: usize| -> Result<[u8; 32]> {
        let i = &items[row];
        let mut digest = Sha256::new();
        digest.update(serde_json::to_vec(&duplicate_metadata(i))?);
        for path in i.physics.iter().chain(&i.alternates).chain(&i.textures) {
            crate::progress::checkpoint()?;
            let ext = Path::new(path)
                .extension()
                .and_then(|v| v.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            digest.update((ext.len() as u64).to_le_bytes());
            digest.update(ext);
            digest.update(
                cache
                    .hash(path, "")
                    .with_context(|| format!("Could not read {path}"))?,
            );
        }
        Ok(digest.finalize().into())
    };
    for (idx, item) in items.iter().enumerate() {
        crate::progress::checkpoint()?;
        if idx % 128 == 0 {
            crate::progress::report(format_args!(
                "Comparing garment {} of {}",
                idx + 1,
                items.len()
            ));
        }
        if group.is_some_and(|rows| rows.binary_search(&idx).is_err()) {
            continue;
        }
        if !item.reserved_textures.is_empty()
            || item.reserved_drawable
            || item.tags.iter().any(|tag| tag.starts_with("conditional-"))
            || item
                .first_person_mask
                .as_ref()
                .is_some_and(|m| m.custom.is_some())
        {
            continue;
        }
        let hash = cache
            .hash(&item.model, "ydd")
            .with_context(|| format!("Could not read {}", item.model))?;
        let model = (item.gender.as_str(), hash);
        use std::collections::hash_map::Entry;
        let (first, processed) = first_model.entry(model).or_insert((idx, false));
        if *first == idx {
            continue;
        }
        if !*processed {
            first_variant.insert((model, signature(&mut cache, *first)?), *first);
            *processed = true;
        }
        match first_variant.entry((model, signature(&mut cache, idx)?)) {
            Entry::Vacant(v) => {
                v.insert(idx);
            }
            Entry::Occupied(o) => {
                if !protected
                    .get(&(&item.gender, &item.slot))
                    .is_some_and(|last| idx <= *last)
                {
                    redundant.insert(idx, *o.get());
                }
            }
        }
    }
    Ok(redundant)
}

/// Replacement IDs address independent base-game drawables. Identical model
/// bytes do not make those overrides interchangeable.
#[cfg(test)]
pub(crate) fn merge_for_export(
    items: &[crate::pack::Item],
    marked: &BTreeSet<usize>,
    active: usize,
    addon: bool,
) -> Result<crate::pack::Item> {
    merge_with_mapping(items, marked, active, addon, |_, _, _| {})
}

pub(crate) fn merge_with_mapping(
    items: &[crate::pack::Item],
    marked: &BTreeSet<usize>,
    active: usize,
    addon: bool,
    record: impl FnMut(usize, usize, usize),
) -> Result<crate::pack::Item> {
    if !addon {
        let keep = items.get(active).context("Missing active model")?;
        anyhow::ensure!(
            marked
                .iter()
                .all(|&i| items.get(i).is_some_and(|row| row.index == keep.index)),
            "Different replacement drawable IDs must stay separate."
        );
    }
    let merged = merge_marked_mapped(items, marked, active, record)?;
    anyhow::ensure!(
        addon || merged.textures.len() <= 26,
        "Replacement drawables support at most 26 textures."
    );
    Ok(merged)
}

#[cfg(test)]
fn plan_model_merge(
    project: &crate::project::Project,
    marked: &BTreeSet<usize>,
    active: usize,
) -> Result<crate::pack::Item> {
    let mut plan = crate::advanced_duplicates::merge::plan(project, None, marked, active)?;
    Ok(plan.items.swap_remove(plan.index))
}

// Build tags can turn normal items into reservations. Compare the actual
// export plans, since removing even one texture can change a collection page.
fn check_slot_ids(
    project: &Project,
    after: &Project,
    removals: impl Iterator<Item = usize>,
    changed: impl Fn(usize) -> bool,
    stable: bool,
) -> Result<()> {
    let (before, original) = project.fivem_build_plan()?;
    let (after, remaining) = after.fivem_build_plan()?;
    let old_ids = crate::pack::impact::ExportIds::default();
    let new_ids = crate::pack::impact::ExportIds::default();
    let mut removed = 0;
    let mut removals = removals.peekable();
    for (index, row) in before
        .items
        .iter()
        .enumerate()
        .filter(|(_, r)| stable || r.reserved_drawable)
    {
        let source = original.as_ref().map_or(index, |rows| rows[index]);
        while removals.next_if(|&i| i < source).is_some() {
            removed += 1;
        }
        let kept = source - removed;
        let next = remaining
            .as_ref()
            .map_or(Some(kept), |rows| rows.binary_search(&kept).ok());
        anyhow::ensure!(
            !(row.reserved_drawable && changed(source))
                && next.is_some_and(|n| (!row.reserved_drawable
                    || after.items[n].reserved_drawable)
                    && (0..row.textures.len().max(1))
                        .step_by(26)
                        .all(
                            |v| old_ids.lookup(&before.items, index, v, true, &row.collection)
                                == new_ids.lookup(&after.items, n, v, true, &row.collection)
                        )),
            "This edit would move a reserved drawable ID or change a protected export slot."
        );
    }
    Ok(())
}

pub(crate) fn check_cleanup_ids(
    project: &Project,
    after: &Project,
    copies: &BTreeMap<usize, usize>,
) -> Result<()> {
    let stable = project.keep_ids_on_remove;
    check_slot_ids(
        project,
        after,
        copies.keys().copied().filter(|_| !stable),
        |i| copies.contains_key(&i),
        stable,
    )
}

pub(crate) fn apply_model_merge(
    items: &mut Vec<crate::pack::Item>,
    marked: &std::collections::BTreeSet<usize>,
    active: usize,
    merged: crate::pack::Item,
) -> usize {
    items[active] = merged;
    let mut removed = marked.iter().copied().peekable();
    let mut position = 0;
    items.retain(|_| {
        let keep = removed.next_if_eq(&position).is_none() || position == active;
        position += 1;
        keep
    });
    active - marked.range(..active).count()
}

/// Consolidate only identical drawables with compatible companion files.
/// The caller commits the result as one undoable project edit.
#[cfg(test)]
fn merge_marked(
    items: &[crate::pack::Item],
    marked: &std::collections::BTreeSet<usize>,
    active: usize,
) -> Result<crate::pack::Item> {
    merge_marked_mapped(items, marked, active, |_, _, _| {})
}

fn merge_marked_mapped(
    items: &[crate::pack::Item],
    marked: &BTreeSet<usize>,
    active: usize,
    record: impl FnMut(usize, usize, usize),
) -> Result<crate::pack::Item> {
    merge_cached(items, marked, active, &Default::default(), record)
}

pub(crate) fn merge_cached(
    items: &[crate::pack::Item],
    marked: &BTreeSet<usize>,
    active: usize,
    hashes: &std::cell::RefCell<HashMap<String, [u8; 32]>>,
    mut record: impl FnMut(usize, usize, usize),
) -> Result<crate::pack::Item> {
    anyhow::ensure!(
        marked.len() > 1 && marked.contains(&active),
        "Mark the active model and at least one duplicate."
    );
    anyhow::ensure!(
        !marked.iter().any(|&i| items
            .get(i)
            .is_some_and(|it| it.reserved_drawable || !it.reserved_textures.is_empty())),
        "Fill reserved slots before merging garments."
    );
    let mut result = items.get(active).context("Missing active model")?.clone();
    anyhow::ensure!(
        marked.iter().all(|&i| items
            .get(i)
            .is_some_and(|item| item.gender == result.gender)),
        "Only garments of the same gender can be merged."
    );
    // A whole group may reuse the same model or texture thousands of times.
    // Keep the cache local to this plan so confirmation still rechecks the files.
    let cached = |path: &str| -> Result<[u8; 32]> {
        crate::progress::checkpoint()?;
        if let Some(hash) = hashes.borrow().get(path) {
            return Ok(*hash);
        }
        let hash = digest(path)?;
        hashes.borrow_mut().insert(path.to_owned(), hash);
        Ok(hash)
    };
    let identity = |i: &crate::pack::Item| -> Result<_> {
        Ok((
            cached(&i.model)?,
            i.physics.as_deref().map(cached).transpose()?,
            i.alternates
                .iter()
                .map(|p| cached(p))
                .collect::<Result<Vec<_>>>()?,
        ))
    };
    let key = identity(&result)?;
    let mut tags: std::collections::HashSet<_> = items[active].tags.iter().collect();
    let texture_key = |row: usize, index: usize, modifier: Option<(String, u32)>| -> Result<_> {
        let item = &items[row];
        Ok((
            cached(&item.textures[index])?,
            modifier,
            item.shop_entries.get(&index),
            item.build_ytd_limits.get(&index).copied(),
            item.build_ytd_encoding.get(&index).copied(),
            item.texture_label(index),
        ))
    };
    let mut textures = HashMap::new();
    let mut model_pin = false;
    let mut pin = None;
    for &index in marked {
        let item = items.get(index).context("Invalid selection")?;
        if let Some(variation) = item.keep_preview {
            anyhow::ensure!(
                variation < item.textures.len().max(1),
                "Model #{} has an invalid preview variation. Unpin it before merging.",
                index + 1
            );
            model_pin |= item.textures.is_empty();
        }
    }
    // Parse each garment's variation tags once, even for large unsplit imports.
    let stale_effects = result.textures.is_empty()
        && result.tags.iter().any(|t| t.starts_with("first-person-timecycle:"));
    let effects = if result.textures.is_empty() {
        BTreeMap::new()
    } else {
        items[active].first_person_timecycles()?
    };
    for i in 0..result.textures.len() {
        let modifier = effects
            .get(&i)
            .map(|v| (v.name.to_owned(), v.intensity.to_bits()));
        let entry = textures.entry(texture_key(active, i, modifier)?).or_insert(i);
        // Repeated active variations stay in place. Prefer the pinned copy.
        if result.keep_preview == Some(i) {
            *entry = i;
            pin = Some(i);
        }
    }
    for &index in marked {
        if index == active {
            continue;
        }
        let item = items.get(index).context("Invalid selection")?;
        anyhow::ensure!(
            item.collection == result.collection && item.source_group == result.source_group,
            "Model #{} belongs to a different collection or group. Match both before merging.",
            index + 1
        );
        anyhow::ensure!(
            item.hide_texture_advice == result.hide_texture_advice
                && item.durty_options == result.durty_options
                && item.durty_origin == result.durty_origin,
            "Model #{} has different imported settings or source history. Keep it separate.",
            index + 1
        );
        anyhow::ensure!(
            item.auto_compress == result.auto_compress
                && item.build_map_limits == result.build_map_limits
                && item.build_ydd_limit == result.build_ydd_limit
                && item.build_embedded_limits == result.build_embedded_limits
                && item.build_embedded_encoding == result.build_embedded_encoding
                && item.build_alternate_encoding == result.build_alternate_encoding
                && item.build_alternate_limits == result.build_alternate_limits,
            "Model #{} has different YDD export settings. Match the settings before merging.",
            index + 1
        );
        anyhow::ensure!(
            item.slot == result.slot
                && item.suffix == result.suffix
                && item.heel_height() == result.heel_height()
                && item.hair_scale() == result.hair_scale()
                && item.hides_hair() == result.hides_hair()
                && item.behavior == result.behavior
                && item.equip_blink == result.equip_blink
                && item.equip_effects == result.equip_effects
                && item.first_person_index() == result.first_person_index()
                && item.first_person_mask == result.first_person_mask
                && identity(item)? == key,
            "Model #{} differs in assignment, geometry, fit, behaviour, equip effects, mask, physics or alternates. Nothing merged.",
            index + 1
        );
        anyhow::ensure!(
            !item.tags.iter().any(|tag| tag.starts_with("conditional-")),
            "Unlink conditional garments before merging them into another item."
        );
        for (language, text) in &item.labels {
            anyhow::ensure!(
                result
                    .labels
                    .get(language)
                    .is_none_or(|existing| existing == text),
                "Conflicting {language} translations. Resolve the names before merging."
            );
            result.labels.insert(language.clone(), text.clone());
        }
        for tag in &item.tags {
            if !tag.starts_with("first-person-timecycle:") && tags.insert(tag) {
                result.tags.push(tag.clone())
            }
        }
        let source = index;
        if item.textures.is_empty() {
            continue;
        }
        let effects = item.first_person_timecycles()?;
        for (i, tex) in item.textures.iter().enumerate() {
            let effect = effects.get(&i);
            let modifier = effect.map(|v| (v.name.to_owned(), v.intensity.to_bits()));
            let index = *textures
                .entry(texture_key(source, i, modifier)?)
                .or_insert(result.textures.len());
            record(source, i, index);
            if item.keep_preview == Some(i) {
                anyhow::ensure!(
                    pin.is_none_or(|other| other == index),
                    "Different preview variations are pinned. Unpin one before merging."
                );
                pin = Some(index);
            }
            if index == result.textures.len() {
                result.textures.push(tex.clone());
                // Durty source names are positional. Freeze even unnamed slots
                // so the new position cannot supply an unrelated source name.
                if item.durty_origin.is_some() || item.texture_labels.contains_key(&i) {
                    result
                        .texture_labels
                        .insert(index, item.texture_label(i).unwrap_or_default().to_owned());
                }
                if let Some(entry) = item.shop_entries.get(&i) {
                    result.shop_entries.insert(index, entry.clone());
                }
                if let Some(&limit) = item.build_ytd_limits.get(&i) {
                    result.build_ytd_limits.insert(index, limit);
                }
                if let Some(&encoding) = item.build_ytd_encoding.get(&i) {
                    result.build_ytd_encoding.insert(index, encoding);
                }
                if let Some(effect) = effect {
                    if stale_effects {
                        // A textureless import can have a stale tag for this index.
                        result.set_first_person_timecycle(index, Some((effect.name, effect.intensity)))?;
                    } else {
                        // The source was validated above and the new index is fresh.
                        result.tags.push(effect.tag(index));
                    }
                }
            }
        }
    }
    // External .voutfit archives are not visible to the saved-look library.
    // The model and alternates match by digest and each texture was copied or
    // mapped to identical bytes above. Never revive a stale binding by matching
    // a different source's texture, or make an original match two appearances.
    if marked
        .iter()
        .any(|&i| !items[i].outfit_replacements.is_empty())
    {
        let mut retained = std::collections::HashSet::new();
        for &i in marked {
            let item = &items[i];
            let mut assets = std::collections::HashSet::new();
            for path in std::iter::once(&item.model)
                .chain(&item.alternates)
                .chain(&item.textures)
            {
                let hash = sha2::digest::Output::<Sha256>::from(cached(path)?);
                assets.insert(format!("{hash:x}"));
            }
            for (original, current) in &item.outfit_replacements {
                anyhow::ensure!(
                    assets.contains(current),
                    "Model #{} has a stale outfit reference. Keep it separate.",
                    i + 1
                );
                let target = result
                    .outfit_replacements
                    .entry(original.clone())
                    .or_insert_with(|| current.clone());
                anyhow::ensure!(
                    target.as_str() == current,
                    "Model #{} has a conflicting outfit reference. Keep it separate.",
                    i + 1
                );
            }
            retained.extend(assets);
        }
        anyhow::ensure!(
            result
                .outfit_replacements
                .iter()
                .all(|(old, new)| old == new || !retained.contains(old)),
            "The original and optimised outfit assets would both match. Keep the models separate."
        );
    }
    result.keep_preview = pin.or(model_pin.then_some(0));
    Ok(result)
}

#[cfg(test)]
mod merge_tests {
    use super::*;

    #[test]
    fn merged_variations_reopen_external_outfits_and_reject_conflicting_bindings() -> Result<()> {
        use crate::outfit;
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("coat.ydd");
        std::fs::write(&model, b"coat")?;
        let mut rows = Vec::new();
        let mut looks = Vec::new();
        let mut keys = Vec::new();
        for i in 0..2 {
            let texture = dir.path().join(format!("colour_{i}.ytd"));
            let look = dir.path().join(format!("look_{i}.voutfit"));
            std::fs::write(&texture, format!("original {i}"))?;
            let mut row = crate::pack::Item {
                model: model.display().to_string(),
                textures: vec![texture.display().to_string()],
                gender: "female".into(),
                slot: "jbib".into(),
                index: i,
                ..Default::default()
            };
            outfit::save_new(
                &look,
                std::slice::from_ref(&row),
                &outfit::Scene {
                    camera: [0., 0., 1.],
                    ..Default::default()
                },
            )?;
            let original = outfit::digest(&texture)?;
            std::fs::write(&texture, format!("optimised {i}"))?;
            let current = outfit::digest(&texture)?;
            row.outfit_replacements
                .insert(original.clone(), current.clone());
            keys.push((original, current));
            rows.push(row);
            looks.push(look);
        }
        let marked = BTreeSet::from([0, 1]);
        let merged = [merge_for_export(&rows, &marked, 0, true)?];
        for (i, path) in looks.iter().enumerate() {
            assert_eq!(outfit::load(path, &merged)?.scene.texture, i);
        }
        let mut conflict = rows.clone();
        conflict[1]
            .outfit_replacements
            .insert(keys[0].0.clone(), keys[1].1.clone());
        assert!(merge_for_export(&conflict, &marked, 0, true).is_err());
        // The digest is present only on the retained row, not the source.
        let mut stale = rows.clone();
        stale[1]
            .outfit_replacements
            .insert(keys[1].0.clone(), keys[0].1.clone());
        assert!(merge_for_export(&stale, &marked, 0, true).is_err());
        let mut ambiguous = rows.clone();
        ambiguous[1]
            .outfit_replacements
            .insert(keys[0].1.clone(), keys[1].1.clone());
        assert!(merge_for_export(&ambiguous, &marked, 0, true).is_err());
        // Exact cleanup cannot transfer metadata. A mapped merge can reuse the YTD.
        rows[1].textures = rows[0].textures.clone();
        rows[1]
            .outfit_replacements
            .insert(keys[1].0.clone(), keys[0].1.clone());
        assert!(exact_duplicates(&rows)?.is_empty());
        let reused = merge_for_export(&rows, &marked, 0, true)?;
        assert_eq!(reused.textures.len(), 1);
        assert_eq!(reused.outfit_replacements.len(), 2);
        Ok(())
    }

    #[test]
    fn exact_cleanup_checks_tagged_reservations_after_build_filters() -> Result<()> {
        let row = crate::pack::Item {
            slot: "jbib".into(),
            gender: "female".into(),
            ..Default::default()
        };
        let mut before = Project {
            addon: true,
            items: vec![row; 5],
            remove_from_build_tags: vec!["skip".into()],
            keep_empty_slot_tags: vec!["blank".into()],
            ..Default::default()
        };
        before.items[1].tags.push("skip".into());
        before.items[3].tags.push("blank".into());
        let mut after = before.clone();
        after.items.remove(2);
        let copies = [(2, 0)].into();
        assert!(check_cleanup_ids(&before, &after, &copies).is_err());
        let mut after = before.clone();
        after.items.remove(4);
        check_cleanup_ids(&before, &after, &[(4, 0)].into())?;
        before.keep_ids_on_remove = true;
        let mut after = before.clone();
        after.items[2].reserved_drawable = true;
        check_cleanup_ids(&before, &after, &copies)?;
        // A blank in place of a textured item can change collection pages.
        before.items[0].textures = vec!["a".into(); 26 * 9];
        before.items[2].textures = vec!["b".into(); 26];
        after.items[0].textures = before.items[0].textures.clone();
        before.items[4].textures = vec!["c".into(); 4];
        after.items[4].textures = before.items[4].textures.clone();
        assert!(check_cleanup_ids(&before, &after, &copies).is_err());
        Ok(())
    }

    #[test]
    fn merge_maps_pins_by_labeled_variation_and_rejects_conflicts() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("shirt.ydd");
        let texture = dir.path().join("shirt.ytd");
        std::fs::write(&model, b"model")?;
        std::fs::write(&texture, b"fabric")?;
        let mut item = crate::pack::Item {
            model: model.display().to_string(),
            textures: vec![texture.display().to_string(); 2],
            ..Default::default()
        };
        item.set_texture_label(0, "Blue")?;
        item.set_texture_label(1, "Blue")?;
        let mut rows = [item.clone(), item];
        let marked = [0, 1].into();
        rows[1].set_texture_label(0, "Navy")?;
        rows[1].keep_preview = Some(0);
        let merged = merge_marked(&rows, &marked, 0)?;
        assert_eq!(merged.textures.len(), 3);
        assert_eq!(merged.texture_label(2), Some("Navy"));
        assert_eq!(merged.keep_preview, Some(2));
        rows[0].keep_preview = Some(1);
        assert!(merge_marked(&rows, &marked, 0).is_err());
        rows[1].keep_preview = Some(1);
        assert_eq!(merge_marked(&rows, &marked, 0)?.keep_preview, Some(1));
        rows[0].keep_preview = None;
        assert_eq!(merge_marked(&rows, &marked, 0)?.keep_preview, Some(0));
        rows[1].keep_preview = Some(2);
        assert!(merge_marked(&rows, &marked, 0).is_err());
        Ok(())
    }

    #[test]
    fn merge_keeps_model_only_pin_without_overriding_a_texture_pin() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("shirt.ydd");
        std::fs::write(&model, b"model")?;
        let mut rows = vec![
            crate::pack::Item {
                model: model.display().to_string(),
                ..Default::default()
            };
            2
        ];
        let marked = [0, 1].into();
        rows[1].keep_preview = Some(0);
        assert_eq!(merge_marked(&rows, &marked, 0)?.keep_preview, Some(0));
        for name in ["blue.ytd", "green.ytd"] {
            let texture = dir.path().join(name);
            std::fs::write(&texture, name)?;
            rows[0].textures.push(texture.display().to_string());
        }
        rows[0].keep_preview = Some(1);
        for active in [0, 1] {
            assert_eq!(merge_marked(&rows, &marked, active)?.keep_preview, Some(1));
        }
        Ok(())
    }

    #[test]
    fn merge_detects_page_change_before_first_removal() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = |name: &str| -> Result<String> {
            let path = dir.path().join(name);
            std::fs::write(&path, name)?;
            Ok(path.display().to_string())
        };
        let row = crate::pack::Item {
            slot: "jbib".into(),
            gender: "male".into(),
            model: file("shirt.ydd")?,
            textures: vec![file("a.ytd")?],
            ..Default::default()
        };
        let mut project = Project {
            addon: true,
            items: vec![row; 13],
            ..Default::default()
        };
        for item in &mut project.items[..9] {
            item.textures = vec![String::new(); 26];
        }
        project.items[9].textures = vec![String::new(); 19];
        project.items[11].reserved_drawable = true;
        let marked = [10, 12].into();
        assert!(plan_model_merge(&project, &marked, 10).is_ok());
        project.items[12].textures = vec![file("b.ytd")?];
        assert!(
            plan_model_merge(&project, &marked, 10)
                .is_err_and(|e| e.to_string().contains("protected export ID"))
        );
        Ok(())
    }

    #[test]
    fn merge_checks_reservations_and_imported_metadata_before_removal() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("model.ydd");
        std::fs::write(&path, b"model")?;
        let mut project = crate::project::Project {
            addon: true,
            items: vec![
                crate::pack::Item {
                    model: path.display().to_string(),
                    ..Default::default()
                };
                3
            ],
            ..Default::default()
        };
        let marked = [0, 1].into();
        project.addon = false;
        project.items[0].index = 1;
        assert!(plan_model_merge(&project, &marked, 1).is_err());
        project.items[1].index = 1;
        plan_model_merge(&project, &marked, 1)?;
        project.addon = true;
        project.items[0].index = 0;
        plan_model_merge(&project, &marked, 1)?;
        project.items[2].reserved_drawable = true;
        assert!(plan_model_merge(&project, &marked, 1).is_err());
        project.items[2].reserved_drawable = false;
        project.items[1].collection = "other".into();
        assert!(plan_model_merge(&project, &marked, 1).is_err());
        project.items[1].collection.clear();
        project.items[1].durty_options = Some(Box::new(crate::dct::ImportedOptions {
            switches: vec!["Helmet".into()],
            reviewed: false,
        }));
        assert!(plan_model_merge(&project, &marked, 1).is_err());
        project.items[1].durty_options = None;
        project.items[1].textures = vec![path.display().to_string(); 28];
        assert_eq!(plan_model_merge(&project, &marked, 1)?.textures.len(), 28);
        project.addon = false;
        assert!(plan_model_merge(&project, &marked, 1).is_err());
        Ok(())
    }

    #[test]
    fn exact_cleanup_preserves_distinct_preview_pins_and_variation_labels() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("shirt.ydd");
        let texture = dir.path().join("shirt.ytd");
        std::fs::write(&model, b"model")?;
        std::fs::write(&texture, b"fabric")?;
        let item = crate::pack::Item {
            model: model.display().to_string(),
            textures: vec![texture.display().to_string(); 2],
            ..Default::default()
        };
        let mut rows = vec![item; 6];
        rows[1].keep_preview = Some(0);
        rows[2].keep_preview = Some(1);
        rows[3].texture_labels.insert(0, "Blue".into());
        rows[4].texture_labels.insert(1, "Blue".into());
        rows[5] = rows[2].clone();
        assert_eq!(exact_duplicates(&rows)?, [(5, 2)].into());
        assert!(exact_in_group(&rows, Some(&[0, 1, 2, 3, 4]))?.is_empty());
        rows[5] = rows[3].clone();
        assert_eq!(exact_in_group(&rows, Some(&[3, 4, 5]))?, [(5, 3)].into());
        Ok(())
    }

    #[test]
    fn group_cleanup_preserves_other_groups_and_metadata() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut rows = Vec::new();
        for (idx, bytes) in ["a", "b", "a", "b", "b", "b", "b"].into_iter().enumerate() {
            let path = dir.path().join(format!("{idx}.ydd"));
            std::fs::write(&path, bytes)?;
            rows.push(crate::pack::Item {
                model: path.display().to_string(),
                gender: "male".into(),
                slot: "jbib".into(),
                ..Default::default()
            });
        }
        rows[4].collection = "other".into();
        rows[5].durty_options = Some(Box::new(crate::dct::ImportedOptions {
            switches: vec!["Helmet".into()],
            reviewed: false,
        }));
        rows[6].tags.push("keep".into());
        let groups = duplicate_groups(&rows)?;
        assert_eq!(groups, [vec![0, 2], vec![1, 3, 4, 5, 6]]);
        assert_eq!(exact_in_group(&rows, Some(&groups[1]))?, [(3, 1)].into());
        rows[4].reserved_drawable = true;
        assert!(exact_in_group(&rows, Some(&groups[1]))?.is_empty());
        Ok(())
    }

    #[test]
    fn imported_models_match_earliest_compatible_bytes_in_order() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let model = |name: &str, bytes: &[u8]| -> Result<crate::pack::Item> {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes)?;
            Ok(crate::pack::Item {
                model: path.display().to_string(),
                gender: "male".into(),
                slot: "jbib".into(),
                suffix: "u".into(),
                ..Default::default()
            })
        };
        let a = model("a.ydd", b"one")?;
        let mut missing = a.clone();
        missing.model = dir.path().join("missing.ydd").display().to_string();
        let existing = [missing.clone(), a.clone(), a.clone()];
        let mut copy = model("different-name.ydd", b"one")?;
        copy.textures.push("unreadable.ytd".into());
        let b = model("b.ydd", b"two")?;
        let incoming = [
            b.clone(),
            copy,
            crate::pack::Item {
                gender: "female".into(),
                ..a.clone()
            },
            crate::pack::Item {
                slot: "lowr".into(),
                ..a.clone()
            },
            crate::pack::Item {
                suffix: "r".into(),
                ..a.clone()
            },
            b,
            a,
            model("other.ydd", b"longer")?,
        ];
        assert_eq!(
            import_matches(&existing, &incoming)?,
            [(1, 1), (5, 3), (6, 1)]
        );
        assert_eq!(import_matches(&[], &incoming)?, [(5, 0), (6, 1)]);
        assert!(import_matches(&existing, &[])?.is_empty());
        let err = import_matches(&existing, &[missing]).unwrap_err();
        assert!(err.to_string().contains("missing.ydd"));
        Ok(())
    }

    #[test]
    fn duplicate_cleanup_and_merge_preserve_equip_effects() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("lowr_000_u.ydd");
        std::fs::write(&model, b"same model")?;
        let plain = crate::pack::Item {
            model: model.display().to_string(),
            gender: "male".into(),
            slot: "lowr".into(),
            suffix: "u".into(),
            ..Default::default()
        };
        let mut blink = plain.clone();
        blink.equip_blink = true;
        let mut custom = blink.clone();
        let effects = crate::pack::EquipEffects {
            take_off: None,
            ..Default::default()
        };
        custom.equip_effects = Some(Box::new(effects));
        let rows = [plain, blink, custom.clone(), custom];
        assert_eq!(exact_duplicates(&rows)?, [(3, 2)].into());
        assert!(exact_in_group(&rows, Some(&[1, 2]))?.is_empty());
        assert!(merge_marked(&rows, &[0, 1].into(), 0).is_err());
        assert!(merge_marked(&rows, &[1, 2].into(), 1).is_err());
        let merged = merge_marked(&rows, &[2, 3].into(), 2)?;
        assert!(merged.equip_blink);
        assert_eq!(merged.equip_effects, rows[2].equip_effects);
        Ok(())
    }

    #[test]
    fn exact_copies_preserve_unique_metadata_and_variation_order() -> Result<()> {
        let d = tempfile::tempdir()?;
        let file = |name: &str, data: &str| -> Result<String> {
            let path = d.path().join(name);
            std::fs::write(&path, data)?;
            Ok(path.display().to_string())
        };
        let base = crate::pack::Item {
            model: file("a.ydd", "model")?,
            gender: "male".into(),
            textures: vec![file("a.ytd", "a")?, file("b.ytd", "b")?],
            ..Default::default()
        };
        let mut slots = vec![base.clone(); 5];
        slots[2].reserved_drawable = true;
        slots[3].reserved_drawable = true;
        let saved = serde_json::to_vec(&slots)?;
        let reopened: Vec<crate::pack::Item> = serde_json::from_slice(&saved)?;
        assert_eq!(exact_duplicates(&reopened)?, [(4, 0)].into());
        let mut rows = vec![base; 17];
        rows[1].model = file("copy.ydd", "model")?;
        rows[1].textures[0] = file("copy.ytd", "a")?;
        rows[1].index = 47;
        rows[2].textures.reverse();
        rows[3].source_group = "new".into();
        rows[4].labels.insert("en".into(), "unique".into());
        rows[5].behavior.flags = 4;
        rows[6].tags.push("conditional-id:protected".into());
        rows[7] = rows[6].clone();
        rows[8].alternates.push(file("alt.ydd", "model")?);
        rows[9].physics = Some(file("cloth.yld", "physics")?);
        rows[10].textures.reverse();
        rows[11].gender = "female".into();
        rows[12].build_ydd_limit = Some(512);
        rows[13].build_ytd_limits.insert(0, 512);
        rows[14].build_embedded_limits.insert("detail".into(), 256);
        let encoding = crate::pack::Encoding {
            dimensions: Some([256, 512]),
            compression: Some(crate::pack::Compression::Dxt5),
            mip_levels: Some(4),
        };
        rows[15].build_ytd_encoding.insert(0, encoding);
        rows[16]
            .build_embedded_encoding
            .insert("detail".into(), encoding);
        assert!(merge_marked(&rows, &[0, 16].into(), 0).is_err());
        let merged = merge_marked(&rows, &[0, 15].into(), 0)?;
        assert_eq!(merged.build_ytd_encoding, [(2, encoding)].into());
        assert_eq!(exact_duplicates(&rows)?, [(1, 0), (10, 2)].into());
        assert!(merge_marked(&rows, &[0, 14].into(), 0).is_err());
        rows[1].build_embedded_limits.insert("detail".into(), 256);
        assert_eq!(
            merge_marked(&rows, &[1, 14].into(), 1)?.build_embedded_limits,
            rows[14].build_embedded_limits
        );
        assert!(merge_marked(&rows, &[0, 12].into(), 0).is_err());
        rows[0].build_ydd_limit = Some(512);
        assert_eq!(
            merge_marked(&rows, &[0, 12].into(), 0)?.build_ydd_limit,
            Some(512)
        );
        rows[11]
            .textures
            .push(d.path().join("missing.ytd").display().to_string());
        // A unique female model does not need its companions compared to males.
        assert!(!exact_duplicates(&rows)?.contains_key(&11));
        rows.push(rows[11].clone());
        assert!(exact_duplicates(&rows).is_err());
        Ok(())
    }

    #[test]
    fn matching_models_ignore_names_and_textures_but_preserve_fit() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut items = Vec::new();
        for (name, bytes) in [
            ("hat", "abc"),
            ("copy", "abc"),
            ("other", "xyz"),
            ("missing", ""),
        ] {
            let path = tmp.path().join(format!("{name}.ydd"));
            if !bytes.is_empty() {
                std::fs::write(&path, bytes)?;
            }
            items.push(crate::pack::Item {
                model: path.to_string_lossy().into_owned(),
                gender: "female".into(),
                slot: "p_head".into(),
                ..Default::default()
            });
        }
        items.push(items[0].clone());
        items[4].gender = "male".into();
        items.push(items[0].clone());
        items[5].slot = "hair".into();
        items.push(items[0].clone());
        items[6].textures.push("unopened.ytd".into());
        assert_eq!(matching_models(&items, 1)?, ([0, 1, 6].into(), 1));
        assert!(matching_models(&items, 3).is_err());
        items[0].set_hair_scale(Some(0.7))?;
        assert!(merge_marked(&items, &[0, 1].into(), 1).is_err());
        items[1].set_hair_scale(Some(0.7))?;
        assert!(merge_marked(&items, &[0, 1].into(), 1).is_ok());
        Ok(())
    }
    #[test]
    fn merge_respects_companions_and_order() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = |name: &str, bytes: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            path.to_string_lossy().into_owned()
        };
        let first = crate::pack::Item {
            model: file("a.ydd", "one"),
            tags: vec!["red".into()],
            textures: vec![file("a.ytd", "red")],
            ..Default::default()
        };
        let second = crate::pack::Item {
            model: file("b.ydd", "one"),
            textures: vec![file("b.ytd", "red"), file("c.ytd", "blue")],
            tags: vec!["blue".into(), "red".into(), "blue".into()],
            ..Default::default()
        };
        let mut items = [first, second];
        let marked = [0, 1].into_iter().collect();
        let merged = merge_marked(&items, &marked, 0)?;
        assert_eq!(
            merged.textures,
            [items[0].textures[0].clone(), items[1].textures[1].clone()]
        );
        assert_eq!(merged.tags, ["red", "blue"]);
        items[1].build_ytd_limits.insert(0, 512);
        let limited = merge_marked(&items, &marked, 0)?;
        assert_eq!(limited.textures.len(), 3);
        assert_eq!(limited.build_ytd_limits, [(1, 512)].into());
        items[1].build_ytd_limits.clear();
        for item in &mut items {
            item.slot = "p_eyes".into();
        }
        items[1].set_first_person_timecycle(0, Some(("glasses_red", 0.7)))?;
        items[1].set_first_person_timecycle(1, Some(("glasses_blue", 0.1)))?;
        let tinted = merge_marked(&items, &marked, 0)?;
        assert_eq!(tinted.textures.len(), 3);
        assert!(tinted.first_person_timecycle(0)?.is_none());
        assert_eq!(
            tinted.first_person_timecycle(1)?.unwrap().name,
            "glasses_red"
        );
        assert_eq!(
            tinted.first_person_timecycle(2)?.unwrap().name,
            "glasses_blue"
        );
        items[1].physics = Some(file("b.yld", "cloth"));
        assert!(merge_marked(&items, &marked, 0).is_err());
        Ok(())
    }

    #[test]
    fn damaged_report_offsets_and_lengths_are_cache_misses() -> Result<()> {
        use std::io::Write;
        let dir = audit_cache_dir();
        std::fs::create_dir_all(&dir)?;
        let mut report = tempfile::Builder::new()
            .prefix("bounds-")
            .suffix(".audit")
            .tempfile_in(&dir)?;
        let id = report
            .path()
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert!(valid_report_id(&id));
        let mut header = IndexedAuditHeader {
            revision: "bounds".into(),
            expansion: None,
            valid: false,
            errors: 1,
            warnings: 0,
            included_items: None,
            all_count: 1,
            error_count: 1,
            warning_count: 0,
            all_index_offset: 17,
            error_index_offset: 29,
            warning_index_offset: 41,
        };
        for (at, pos, size) in [(17, 16, u32::MAX), (17, u64::MAX, 1), (u64::MAX, 16, 1)] {
            header.all_index_offset = at;
            let bytes = serde_json::to_vec(&header)?;
            report.rewind()?;
            report.as_file().set_len(0)?;
            report.write_all(AUDIT_CACHE_MAGIC)?;
            report.write_all(&41u64.to_le_bytes())?;
            report.write_all(b"x")?;
            for _ in 0..2 {
                report.write_all(&pos.to_le_bytes())?;
                report.write_all(&size.to_le_bytes())?;
            }
            report.write_all(&(bytes.len() as u32).to_le_bytes())?;
            report.write_all(&bytes)?;
            assert!(load_cached_page(&id, "bounds", 0, 1, None)?.is_none());
        }
        Ok(())
    }

    #[test]
    fn indexed_report_pages_and_filters_without_rereading_assets() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("hat.ydd");
        let tex = dir.path().join("hat.ytd");
        std::fs::write(&model, b"RSC7abcdefghijklmnop")?;
        std::fs::write(&tex, b"RSC7abcdefghijklmnop")?;
        let mut item = crate::pack::Item {
            model: model.to_string_lossy().into(),
            slot: "p_head".into(),
            gender: "female".into(),
            textures: vec![tex.to_string_lossy().into(); 28],
            ..Default::default()
        };
        let p = Project {
            addon: true,
            items: vec![item.clone(), {
                item.index = 1;
                item
            }],
            ..Default::default()
        };
        let expansion = crate::pack::estimate_expansion(&p);
        assert_eq!(expansion.source_garments, 2);
        assert_eq!(expansion.overflow_garments, 2);
        assert_eq!(expansion.exported_drawables, 4);
        assert_eq!(expansion.extra_drawables, 2);
        assert_eq!(expansion.extra_model_bytes, 40);
        assert_eq!(expansion.collections, 1);

        let rev = format!("test-rev-{}", uuid::Uuid::new_v4().simple());
        let first = page_and_cache(&p, &rev, None, 0, 2, None)?;
        assert_eq!(first.expansion.as_ref(), Some(&expansion));
        let report_id = first.report_id.clone().context("Expected report_id")?;
        assert_eq!(first.findings.len(), 2);
        assert!(first.total >= 4);
        assert_eq!(first.next_offset, Some(2));

        // Remove the source files so any re-read would fail or change results.
        std::fs::remove_file(&model)?;
        std::fs::remove_file(&tex)?;

        let (second, _) = load_cached_page(&report_id, &rev, 2, 2, None)?
            .context("Expected cached second page")?;
        assert_eq!(second.offset, 2);
        assert_eq!(second.expansion, first.expansion);
        assert_eq!(second.total, first.total);
        assert_eq!(second.findings.len(), 2);

        let (warnings_only, _) = load_cached_page(&report_id, &rev, 0, 50, Some(false))?
            .context("Expected cached warnings page")?;
        assert_eq!(warnings_only.total, first.warnings);
        assert!(warnings_only.findings.iter().all(|f| !f.fatal));

        assert!(load_cached_page(&report_id, "other-revision", 0, 10, None)?.is_none());
        Ok(())
    }
}
