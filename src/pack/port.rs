use super::stage;
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};
use walkdir::WalkDir;
mod grzy_names;

#[derive(PartialEq)]
enum Token<'a> {
    Word(&'a str),
    Quoted(&'a str),
    Open,
    Close,
    Comma,
    Semicolon,
    Call,
    EndCall,
}

fn tokenize(mut input: &str) -> Result<Vec<Token<'_>>> {
    let mut tokens = Vec::new();
    while !input.is_empty() {
        input = input.trim_start();
        let Some(first) = input.chars().next() else {
            break;
        };
        if let Some(comment) = input.strip_prefix("--") {
            if let Some(open) = comment.strip_prefix('[') {
                let equals = open.bytes().take_while(|&byte| byte == b'=').count();
                if open.as_bytes().get(equals) == Some(&b'[') {
                    let close = format!("]{}]", "=".repeat(equals));
                    input = open[equals + 1..]
                        .split_once(&close)
                        .context("Unterminated manifest block comment")?
                        .1;
                    continue;
                }
            }
            input = comment
                .split_once(['\r', '\n'])
                .map_or("", |(_, rest)| rest);
            continue;
        }
        let token = match first {
            '(' => Token::Call,
            ')' => Token::EndCall,
            '[' => {
                let open = &input[1..];
                let equals = open.bytes().take_while(|&b| b == b'=').count();
                let body = open[equals..]
                    .strip_prefix('[')
                    .context("Invalid manifest string")?;
                let close = format!("]{}]", "=".repeat(equals));
                let (value, rest) = body
                    .split_once(&close)
                    .context("Unterminated manifest string")?;
                tokens.push(Token::Quoted(value));
                input = rest;
                continue;
            }
            '{' => Token::Open,
            '}' => Token::Close,
            ',' => Token::Comma,
            ';' => Token::Semicolon,
            '\'' | '"' => {
                let (value, rest) = input[1..]
                    .split_once(first)
                    .context("Unterminated manifest string")?;
                ensure!(
                    !value.contains(['\\', '\r', '\n']),
                    "Unsupported manifest string escape"
                );
                tokens.push(Token::Quoted(value));
                input = rest;
                continue;
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                let end = input
                    .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .unwrap_or(input.len());
                tokens.push(Token::Word(&input[..end]));
                input = &input[end..];
                continue;
            }
            _ => bail!("Unsupported syntax in clothing manifest"),
        };
        tokens.push(token);
        input = &input[1..];
    }
    Ok(tokens)
}

fn asset_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "ydd" | "ytd" | "yld" | "ymt" | "meta" | "xml" | "yft" | "ycd" | "ydr" | "ytyp"
            )
        })
}

fn validate_path(value: &str) -> Result<()> {
    ensure!(
        asset_file(Path::new(value))
            && !value.contains([':', '@', '?', '\\'])
            && !value.chars().any(char::is_control)
            && value
                .split('/')
                .all(|p| !p.is_empty() && p != "." && p != ".."),
        "Unsupported clothing manifest path {value}"
    );
    Ok(())
}

#[cfg(test)]
fn declared_assets(input: &str) -> Result<BTreeSet<&str>> {
    parse_manifest(input, false, |_, _| {})
}
pub(crate) fn parse_manifest<'a>(
    input: &'a str,
    recovery_only: bool,
    register: impl FnMut(&'a str, &'a str),
) -> Result<BTreeSet<&'a str>> {
    parse_static(input, recovery_only, register, |_, _| {})
}

fn parse_static<'a>(
    input: &'a str,
    recovery_only: bool,
    mut register: impl FnMut(&'a str, &'a str),
    mut metadata: impl FnMut(&'a str, &'a str),
) -> Result<BTreeSet<&'a str>> {
    let tokens = tokenize(input.trim_start_matches('\u{feff}'))?;
    let mut tokens = tokens.into_iter().peekable();
    let quoted = |token| match token {
        Some(Token::Quoted(value)) => Ok(value),
        _ => bail!("Expected a quoted manifest value"),
    };
    let mut assets = BTreeSet::new();
    while let Some(token) = tokens.next() {
        if token == Token::Semicolon {
            continue;
        }
        let Token::Word(name) = token else {
            bail!("Expected a manifest directive")
        };
        let call = tokens.next_if_eq(&Token::Call).is_some();
        // Editable imports only consume data_file registrations. Ignore static
        // script lists as inert metadata, while keeping resource porting strict.
        match name {
            "fx_version"
            | "resource_manifest_version"
            | "game"
            | "games"
            | "author"
            | "name"
            | "repository"
            | "license"
            | "description"
            | "contributors"
            | "version"
            | "lua54"
            | "dependency"
            | "dependencies"
            | "file"
            | "files"
            | "ui_page"
            | "loadscreen"
            | "escrow_ignore"
            | "export"
            | "exports"
            | "server_export"
            | "server_exports"
            | "client_script"
            | "client_scripts"
            | "shared_script"
            | "shared_scripts"
            | "server_script"
            | "server_scripts" => {
                if !recovery_only
                    && (name.ends_with("_script")
                        || name.ends_with("_scripts")
                        || matches!(
                            name,
                            "ui_page"
                                | "loadscreen"
                                | "escrow_ignore"
                                | "export"
                                | "exports"
                                | "server_export"
                                | "server_exports"
                        ))
                {
                    bail!("Unsupported manifest directive {name}. Choose a clothing-only resource");
                }
                let mut value = |text| -> Result<()> {
                    if matches!(name, "file" | "files") {
                        // Recovery never opens ancillary UI or script files.
                        // Keep path checks for every asset that can be consumed.
                        if recovery_only && !asset_file(Path::new(text)) {
                            return Ok(());
                        }
                        validate_path(text)?;
                        assets.insert(text);
                        metadata(name, text);
                    }
                    Ok(())
                };
                if tokens.peek() == Some(&Token::Open) {
                    tokens.next();
                    while tokens.peek() != Some(&Token::Close) {
                        value(quoted(tokens.next())?)?;
                        if tokens.peek() != Some(&Token::Close) {
                            ensure!(
                                matches!(tokens.next(), Some(Token::Comma | Token::Semicolon)),
                                "Expected a manifest list separator"
                            );
                        }
                    }
                    tokens.next();
                } else {
                    let text = quoted(tokens.next())?;
                    value(text)?;
                    if !matches!(name, "file" | "files") {
                        metadata(name, text);
                    }
                }
            }
            "data_file" => {
                let kind = quoted(tokens.next())?;
                if call {
                    ensure!(
                        tokens.next() == Some(Token::Comma),
                        "Expected data_file argument separator"
                    );
                }
                let path = quoted(tokens.next())?;
                validate_path(path)?;
                register(kind, path);
                assets.insert(path);
            }
            _ => bail!("Unsupported manifest directive {name}. Choose a clothing-only resource"),
        }
        if call {
            ensure!(
                tokens.next() == Some(Token::EndCall),
                "Expected closing parenthesis"
            );
        }
    }
    Ok(assets)
}

pub(crate) fn manifest_details(input: &str, warnings: &mut Vec<String>) -> crate::project::Details {
    let mut details = crate::project::Details::default();
    let mut fields = std::collections::BTreeMap::new();
    let parsed = parse_static(
        input,
        true,
        |_, _| {},
        |key, text| {
            if matches!(key, "name" | "author" | "version" | "description") {
                fields.entry(key).or_insert_with(BTreeSet::new).insert(text);
            }
        },
    );
    // Reject partial results if a later statement is dynamic or malformed.
    if parsed.is_err() {
        return details;
    }
    for (key, values) in fields {
        if values.len() != 1 {
            warnings.push(format!("Skipped conflicting manifest {key} values."));
            continue;
        }
        let mut next = details.clone();
        let text = values.first().unwrap();
        match key {
            "name" => next.title = text.to_string(),
            "author" => {
                next.author = if text.eq_ignore_ascii_case("grzyClothTool") {
                    "vClothTool".to_string()
                } else {
                    text.to_string()
                };
            }
            "version" => next.version = text.to_string(),
            "description" => next.notes = text.replace("\r\n", "\n").replace('\r', "\n"),
            _ => unreachable!(),
        }
        if let Err(error) = next.validate() {
            warnings.push(format!("Skipped manifest {key}. {error}"));
        } else {
            details = next;
        }
    }
    details
}

pub(crate) fn read_manifest(source: &Path) -> Result<(&'static str, String)> {
    for name in ["fxmanifest.lua", "__resource.lua"] {
        let path = source.join(name);
        let Some(info) = crate::project::store::unlinked(&path)
            .with_context(|| format!("Inspecting source {name}"))?
        else {
            continue;
        };
        ensure!(info.file_type().is_file(), "Expected a regular {name}");
        let contents =
            fs::read_to_string(path).with_context(|| format!("Reading source {name}"))?;
        return Ok((name, contents));
    }
    bail!("Missing fxmanifest.lua or __resource.lua")
}

pub fn preview_port(
    source: &Path,
    name: &str,
    offset: u64,
    limit: u64,
    grzy: bool,
) -> Result<serde_json::Value> {
    preview_port_checked(source, name, offset, limit, grzy, false)
}

pub(crate) fn preview_port_checked(
    source: &Path,
    name: &str,
    offset: u64,
    limit: u64,
    grzy: bool,
    review: bool,
) -> Result<serde_json::Value> {
    ensure!(
        (1..=500).contains(&limit),
        "Expected a page size from 1 to 500"
    );
    let plans = port_plan(source, name, grzy)?;
    if review {
        let inventory = inventory(&plans, None, name)?;
        let mut report = inventory.page(offset, limit);
        let manifests: Vec<_> = plans
            .iter()
            .map(|plan| plan.output_path(Path::new(plan.manifest_name)))
            .collect::<Result<_>>()?;
        report["manifest"] = manifests[0].clone().into();
        if manifests.len() > 1 {
            report["manifests"] = manifests.into();
        }
        return Ok(report);
    }
    let scratch = grzy.then(tempfile::tempdir).transpose()?;
    let mut entries = std::collections::BTreeMap::new();
    let mut total = 0u64;
    let mut manifests = Vec::new();
    for plan in plans {
        manifests.push(plan.output_path(Path::new(plan.manifest_name))?);
        for relative in plan.paths() {
            let path = if !plan.renames.is_empty() && relative == Path::new(plan.manifest_name) {
                let path = scratch
                    .as_ref()
                    .context("Missing preview folder")?
                    .path()
                    .join(&plan.prefix)
                    .join(relative);
                fs::create_dir_all(path.parent().context("Missing preview parent")?)?;
                fs::write(&path, &plan.manifest)?;
                path
            } else {
                plan.source.join(relative)
            };
            let size = fs::symlink_metadata(&path)?.len();
            total = total.checked_add(size).context("Export size overflow")?;
            ensure!(
                entries
                    .insert(plan.output_path(relative)?, (path, size))
                    .is_none(),
                "Duplicate export path"
            );
        }
    }
    let mut report = super::preview_entries(entries, total, offset, limit)?;
    report["manifest"] = manifests[0].clone().into();
    if manifests.len() > 1 {
        report["manifests"] = manifests.into();
    }
    Ok(report)
}

// Match against the validated output set. Never resolve a caller's filename directly.
pub(crate) fn port_file_source(
    source: &Path,
    name: &str,
    file: &str,
    scratch: Option<&Path>,
) -> Result<(PathBuf, String)> {
    for plan in port_plan(source, name, scratch.is_some())? {
        for relative in plan.paths() {
            if plan.output_path(relative)? == file {
                if !plan.renames.is_empty() && relative == Path::new(plan.manifest_name) {
                    let root = scratch.context("Missing preview folder")?;
                    fs::write(root.join(relative), &plan.manifest)?;
                    return Ok((root.to_owned(), plan.manifest_name.to_owned()));
                }
                return Ok((
                    plan.source.clone(),
                    relative
                        .to_str()
                        .context("Invalid filename")?
                        .replace('\\', "/"),
                ));
            }
        }
    }
    bail!("Generated file does not exist")
}

struct PortPlan {
    source: PathBuf,
    prefix: PathBuf,
    files: BTreeSet<PathBuf>,
    manifest_name: &'static str,
    manifest: String,
    renames: std::collections::BTreeMap<PathBuf, PathBuf>,
}

impl PortPlan {
    fn paths(&self) -> impl Iterator<Item = &Path> {
        self.files
            .iter()
            .map(PathBuf::as_path)
            .chain(std::iter::once(Path::new(self.manifest_name)))
    }
    fn output_path(&self, relative: &Path) -> Result<String> {
        Ok(self
            .prefix
            .join(
                self.renames
                    .get(relative)
                    .map_or(relative, PathBuf::as_path),
            )
            .to_str()
            .context("Invalid export filename")?
            .replace('\\', "/"))
    }
}

pub(crate) struct PortInventory {
    pub files: Vec<(String, u64)>,
    pub bytes: u64,
    pub paired: bool,
    pub review_id: String,
    pub(crate) hashes: Vec<[u8; 32]>,
}

impl PortInventory {
    fn page(&self, offset: u64, limit: u64) -> serde_json::Value {
        let count = self.files.len() as u64;
        let start = offset.min(count) as usize;
        let end = offset.saturating_add(limit).min(count) as usize;
        let files: Vec<_> = (start..end)
            .map(|i| {
                let (path, bytes) = &self.files[i];
                let sha256: String = self.hashes[i].iter().map(|b| format!("{b:02x}")).collect();
                serde_json::json!({"path":path,"bytes":bytes,"sha256":sha256})
            })
            .collect();
        serde_json::json!({"files":files,"file_count":count,"total_bytes":self.bytes,
            "next_offset":(end < self.files.len()).then_some(end),"review_id": self.review_id})
    }
}

// Sorted stream assets commonly share one staging directory for thousands of
// files. Keep only the last parent, avoiding a filesystem probe on every file.
fn prepare_parent(path: &Path, last: &mut PathBuf) -> Result<()> {
    let parent = path.parent().context("Missing asset parent")?;
    if parent != last.as_path() {
        fs::create_dir_all(parent)?;
        last.clear();
        last.push(parent);
    }
    Ok(())
}

// Hash exactly what is reviewed or written, including rewritten grzy manifests.
// One reusable buffer keeps memory bounded for large streamed assets.
fn inventory(plans: &[PortPlan], destination: Option<&Path>, name: &str) -> Result<PortInventory> {
    use std::io::{Read, Write};
    let mut entries = Vec::new();
    let mut bytes = 0u64;
    let mut buffer = vec![0u8; 256 * 1024];
    for plan in plans {
        let root = destination.map(|dir| dir.join(&plan.prefix));
        let mut parent = PathBuf::new();
        for relative in plan.paths() {
            crate::progress::checkpoint()?;
            let output = plan.output_path(relative)?;
            crate::progress::report(format_args!("Checking {output}"));
            let mut target = root
                .as_ref()
                .map(|dir| -> Result<_> {
                    let path = dir.join(
                        plan.renames
                            .get(relative)
                            .map_or(relative, PathBuf::as_path),
                    );
                    prepare_parent(&path, &mut parent)?;
                    Ok(fs::File::create_new(path)?)
                })
                .transpose()?;
            let mut digest = Sha256::new();
            let mut size = 0u64;
            if relative == Path::new(plan.manifest_name) {
                let data = plan.manifest.as_bytes();
                if let Some(file) = &mut target {
                    file.write_all(data)?;
                }
                digest.update(data);
                size = data.len() as u64;
            } else {
                let mut input = fs::File::open(plan.source.join(relative))
                    .with_context(|| format!("Reading {output}"))?;
                loop {
                    crate::progress::checkpoint()?;
                    let n = input.read(&mut buffer)?;
                    if n == 0 {
                        break;
                    }
                    if let Some(file) = &mut target {
                        file.write_all(&buffer[..n])?;
                    }
                    digest.update(&buffer[..n]);
                    size += n as u64;
                }
            }
            bytes = bytes.checked_add(size).context("Resource size overflow")?;
            entries.push(((output, size), <[u8; 32]>::from(digest.finalize())));
        }
    }
    entries.sort_unstable();
    let mut id = Sha256::new();
    id.update(b"vcloth-port-v1\0");
    id.update(name.as_bytes());
    id.update([0]);
    for ((path, size), hash) in &entries {
        id.update((path.len() as u64).to_le_bytes());
        id.update(path.as_bytes());
        id.update(size.to_le_bytes());
        id.update(hash);
    }
    let (files, hashes) = entries.into_iter().unzip();
    Ok(PortInventory {
        files,
        hashes,
        bytes,
        paired: plans.len() == 2,
        review_id: format!("{:x}", id.finalize()),
    })
}

pub(crate) fn review_port(source: &Path, name: &str, grzy: bool) -> Result<PortInventory> {
    inventory(&port_plan(source, name, grzy)?, None, name)
}

pub fn port_resource(source: &Path, output: &Path, name: &str) -> Result<PathBuf> {
    publish_port(source, output, name, None, false)
}

pub(crate) fn publish_port(
    source: &Path,
    output: &Path,
    name: &str,
    review: Option<&str>,
    grzy: bool,
) -> Result<PathBuf> {
    let source = source.canonicalize().context("Opening source resource")?;
    let (tmp, target) = stage(output, name)?;
    ensure!(
        !tmp.path().canonicalize()?.starts_with(&source),
        "Choose a destination outside the source resource"
    );
    let plans = port_plan(&source, name, grzy)?;
    if let Some(review) = review {
        ensure!(
            inventory(&plans, Some(tmp.path()), name)?.review_id == review,
            "Source files changed. Reopen the port preview."
        );
    } else {
        for plan in plans {
            copy_resource(plan, tmp.path())?;
        }
    }
    crate::progress::checkpoint()?;
    crate::project::publish_directory(tmp.path(), &target)?;
    Ok(target)
}

fn port_plan(source: &Path, name: &str, grzy: bool) -> Result<Vec<PortPlan>> {
    let mut plans = source_plan(source, name)?;
    if grzy {
        for plan in &mut plans {
            grzy_names::apply(plan)?;
        }
    }
    Ok(plans)
}

fn source_plan(source: &Path, name: &str) -> Result<Vec<PortPlan>> {
    super::validate_name(name)?;
    let source = source.canonicalize().context("Opening source resource")?;
    if !source.join("fxmanifest.lua").exists()
        && !source.join("__resource.lua").exists()
        && let Some((legacy, enhanced)) = crate::project::paired_roots(&source)?
    {
        let (old_plan, old) =
            inspect_resource(&legacy, Path::new("Legacy").join(name), Some("Legacy"))
                .context("Legacy resource")?;
        let (new_plan, new) = inspect_resource(
            &enhanced,
            Path::new("Enhanced").join(name),
            Some("Enhanced"),
        )
        .context("Enhanced resource")?;
        if let Some(file) = old.symmetric_difference(&new).next() {
            let edition = if old.contains(file) {
                "Enhanced"
            } else {
                "Legacy"
            };
            bail!("Missing {edition} stream asset {file}");
        }
        Ok(vec![old_plan, new_plan])
    } else {
        Ok(vec![inspect_resource(&source, PathBuf::new(), None)?.0])
    }
}

fn inspect_resource(
    source: &Path,
    prefix: PathBuf,
    edition: Option<&str>,
) -> Result<(PortPlan, BTreeSet<String>)> {
    inspect_files(source, prefix, edition, false)
}

pub(crate) fn migration_inventory(
    source: &Path,
    destination: Option<&Path>,
) -> Result<PortInventory> {
    let Some(layout) = crate::verify::migration_layout(source)? else {
        return inventory(
            &port_plan(source, "resource", false)?,
            destination,
            "resource",
        );
    };
    let mut plans = Vec::new();
    for resource in layout.resources {
        let path = source.join(&resource);
        let mut plan = inspect_files(&path, layout.edition.join(resource), None, true)?.0;
        let guide = Path::new("INSTALL.md");
        if crate::project::store::unlinked(&path.join(guide))?.is_some_and(|m| m.is_file()) {
            plan.files.insert(guide.to_owned());
        }
        plans.push(plan);
    }
    plans.push(PortPlan {
        source: source.to_owned(),
        prefix: PathBuf::new(),
        files: Default::default(),
        manifest_name: "INSTALL.md",
        manifest: layout.guide,
        renames: Default::default(),
    });
    let mut result = inventory(&plans, destination, "resource")?;
    // All of these resources belong to one selected edition.
    result.paired = false;
    Ok(result)
}

fn inspect_files(
    source: &Path,
    prefix: PathBuf,
    edition: Option<&str>,
    verified_group: bool,
) -> Result<(PortPlan, BTreeSet<String>)> {
    let mut streamed = BTreeSet::new();
    let (manifest_name, manifest) = read_manifest(source)?;
    let mut required = BTreeSet::new();
    let declarations = parse_manifest(&manifest, false, |_, path| {
        if path.contains('*') {
            required.insert(path);
        }
    })
    .with_context(|| format!("Checking {manifest_name}"))?;
    let mut files = BTreeSet::new();
    let mut has_drawable = false;
    for entry in WalkDir::new(source)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(crate::project::source_entry)
    {
        let entry = entry?;
        let relative = entry.path().strip_prefix(source)?;
        // Check directories before filtering by extension. A linked folder
        // could otherwise disappear from both the ID map and the rollback.
        ensure!(
            !entry.file_type().is_symlink(),
            "Linked asset {}",
            relative.display()
        );
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            // WalkDir caches the directory listing metadata on Windows.
            ensure!(
                entry.metadata()?.file_attributes() & 0x400 == 0,
                "Linked asset or reparse point {}",
                relative.display()
            );
        }
        if !entry.file_type().is_file() || !asset_file(relative) {
            continue;
        }
        if relative.starts_with("stream") {
            let leaf = entry
                .file_name()
                .to_str()
                .context("Invalid stream filename")?
                .to_ascii_lowercase();
            has_drawable |= leaf.ends_with(".ydd");
            if let Some(edition) = edition
                && super::paired_asset(&leaf)
            {
                ensure!(entry.metadata()?.len() > 0, "Empty {edition} asset {leaf}");
                ensure!(
                    streamed.insert(leaf.clone()),
                    "Duplicate {edition} stream asset {leaf}"
                );
            }
        }
        files.insert(relative.to_path_buf());
    }
    for path in declarations {
        // Optional files globs may be empty, but a data_file registration must
        // resolve to an asset included in this edition of the published port.
        if !path.contains('*') {
            ensure!(
                files.contains(Path::new(path)),
                "Missing asset declared in {manifest_name}: {path}"
            );
        }
    }
    if !required.is_empty() {
        let mut patterns = required
            .into_iter()
            .map(|path| {
                let pattern = super::recover::registration_pattern(path).with_context(|| {
                    format!("Invalid data_file pattern in {manifest_name}: {path}")
                })?;
                Ok((path, pattern))
            })
            .collect::<Result<Vec<_>>>()?;
        let options = super::recover::registration_options();
        for relative in &files {
            crate::progress::checkpoint()?;
            let path = relative.to_string_lossy().replace('\\', "/");
            patterns.retain(|(_, pattern)| !pattern.matches_with(&path, options));
            if patterns.is_empty() {
                break;
            }
        }
        if let Some((path, _)) = patterns.first() {
            bail!("No asset matches data_file in {manifest_name}: {path}");
        }
    }
    if !has_drawable && !verified_group {
        ensure!(
            files.iter().any(|p| p.starts_with("stream")
                && p.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("ytd"))),
            "Expected streamed clothing or overlay assets"
        );
        if edition != Some("Enhanced") {
            crate::extras::inspect(source)
                .context("This resource has no clothing models or valid facial overlays")?;
        }
    }
    Ok((
        PortPlan {
            source: source.to_owned(),
            prefix,
            files,
            manifest_name,
            renames: Default::default(),
            manifest,
        },
        streamed,
    ))
}

fn copy_resource(plan: PortPlan, root: &Path) -> Result<()> {
    let PortPlan {
        source,
        prefix,
        files,
        manifest_name,
        manifest,
        renames,
    } = plan;
    let destination_root = root.join(prefix);
    let mut parent = PathBuf::new();
    let total = files.len();
    for (index, relative) in files.into_iter().enumerate() {
        crate::progress::report(format_args!(
            "Copying file {} of {total} · {}",
            index + 1,
            relative.display()
        ));
        let destination = destination_root.join(renames.get(&relative).unwrap_or(&relative));
        prepare_parent(&destination, &mut parent)?;
        fs::copy(source.join(&relative), destination)
            .with_context(|| format!("Copying {}", relative.display()))?;
    }
    fs::write(destination_root.join(manifest_name), manifest)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(unix, windows))]
    #[test]
    fn rollback_rejects_linked_stream_subfolders_before_copying() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let resource = tmp.path().join("wardrobe");
        let outside = tmp.path().join("outside");
        let rollback = tmp.path().join("rollback");
        fs::create_dir_all(resource.join("stream"))?;
        fs::create_dir(&outside)?;
        fs::write(
            resource.join("fxmanifest.lua"),
            "fx_version 'cerulean'\ngame 'gta5'\n",
        )?;
        // A local model makes this a valid pack even if the scan misses the link.
        fs::write(
            resource.join("stream/mp_f_freemode_01_test^lowr_000_u.ydd"),
            b"local",
        )?;
        migration_inventory(&resource, None)?;
        let model = outside.join("mp_f_freemode_01_test^lowr_001_u.ydd");
        fs::write(&model, b"external")?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, resource.join("stream/linked"))?;
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let status = std::process::Command::new("cmd.exe")
                .current_dir(tmp.path())
                .creation_flags(0x08000000)
                .args([
                    "/d",
                    "/c",
                    "mklink",
                    "/j",
                    r"wardrobe\stream\linked",
                    "outside",
                ])
                .output()?;
            ensure!(status.status.success(), "Could not create test junction");
        }
        for destination in [None, Some(rollback.as_path())] {
            let error = migration_inventory(&resource, destination)
                .err()
                .context("Accepted linked stream folder")?;
            assert!(format!("{error:#}").contains("Linked asset"), "{error:#}");
        }
        assert!(!rollback.exists());
        assert_eq!(fs::read(model)?, b"external");
        Ok(())
    }

    #[test]
    fn editable_metadata_uses_only_unambiguous_static_values() {
        let mut warnings = Vec::new();
        let details = manifest_details(
            "\u{feff}name('Winter'); author 'Été'; version '2.0'; description [=[First\r\nSecond]=]; -- author 'other'\n client_script 'client.lua'",
            &mut warnings,
        );
        assert_eq!(details.title, "Winter");
        assert_eq!(details.author, "Été");
        assert_eq!(details.version, "2.0");
        assert_eq!(details.notes, "First\nSecond");
        assert!(warnings.is_empty());
        let details = manifest_details(
            &format!(
                "name 'A' name 'B' author 'C' author 'C' version '{}'",
                "v".repeat(65)
            ),
            &mut warnings,
        );
        assert_eq!(details.author, "C");
        assert!(details.title.is_empty() && details.version.is_empty());
        assert_eq!(warnings.len(), 2);
        let dynamic = manifest_details("author 'C' name getName()", &mut warnings);
        assert_eq!(dynamic, crate::project::Details::default());
    }

    #[test]
    fn static_lua_calls_port_and_restore_the_same_assets() -> Result<()> {
        let input = r#"fx_version('cerulean')
            game("gta5")
            description [=[Creator's "winter" collection]=]
            files({ [[shop.meta]], 'data/tint.meta', })
            data_file("SHOP_PED_APPAREL_META_FILE", -- registration
                       [=[shop.meta]=])"#;
        let mut registered = Vec::new();
        let assets = parse_manifest(input, true, |kind, path| registered.push((kind, path)))?;
        assert_eq!(registered, [("SHOP_PED_APPAREL_META_FILE", "shop.meta")]);
        assert_eq!(assets, BTreeSet::from(["shop.meta", "data/tint.meta"]));
        assert_eq!(assets, declared_assets(input)?);
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("original");
        fs::create_dir_all(source.join("stream"))?;
        fs::create_dir_all(source.join("data"))?;
        fs::write(source.join("fxmanifest.lua"), input)?;
        fs::write(source.join("stream/jbib_000_u.ydd"), "model")?;
        for file in assets {
            fs::write(source.join(file), file)?;
        }
        let copy = port_resource(&source, dir.path(), "copy")?;
        for file in [
            "fxmanifest.lua",
            "shop.meta",
            "data/tint.meta",
            "stream/jbib_000_u.ydd",
        ] {
            assert_eq!(fs::read(source.join(file))?, fs::read(copy.join(file))?);
        }
        for invalid in [
            "files({'shop.meta'}",
            "data_file('TYPE' 'shop.meta')",
            "file(get_path())",
            "files({[[../shop.meta]]})",
            r"file([[..\shop.meta]])",
            "file([=[shop.meta]])",
            "client_script('run.lua')",
            "file('a.meta', 'b.meta')",
        ] {
            assert!(declared_assets(invalid).is_err(), "{invalid}");
        }
        Ok(())
    }

    #[test]
    fn short_comments_end_at_cr_or_lf_before_a_manifest_directive() -> Result<()> {
        for newline in ["\r", "\n", "\r\n", "\n\r"] {
            let input = format!("game 'gta5' -- comment{newline}file 'shop.meta'");
            assert_eq!(declared_assets(&input)?, BTreeSet::from(["shop.meta"]));
            let script = format!("-- comment{newline}client_script 'run.lua'");
            assert!(declared_assets(&script).is_err());
        }
        Ok(())
    }

    #[test]
    fn lua_semicolons_separate_statements_and_list_entries_only() -> Result<()> {
        let declarations = declared_assets(
            ";fx_version 'cerulean';; game 'gta5'; -- comment\n\
             files { 'a.meta'; 'b.meta', 'c.meta'; }; data_file 'SHOP_PED_APPAREL_META_FILE' 'a.meta';",
        )?;
        assert_eq!(declarations, BTreeSet::from(["a.meta", "b.meta", "c.meta"]));
        for invalid in [
            "game 'gta5'; client_script 'helper.lua';",
            "game; 'gta5'",
            "data_file 'SHOP_PED_APPAREL_META_FILE'; 'a.meta'",
            "files { 'a.meta';; 'b.meta' }",
        ] {
            assert!(declared_assets(invalid).is_err(), "{invalid}");
        }
        Ok(())
    }

    #[test]
    fn paired_port_checks_stream_names_and_stages_both_manifests() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("pair");
        for (edition, manifest) in [("Legacy", "__resource.lua"), ("Enhanced", "fxmanifest.lua")] {
            let root = source.join(edition).join("wardrobe");
            fs::create_dir_all(root.join("stream"))?;
            fs::write(root.join(manifest), "game 'gta5'")?;
            fs::write(root.join("stream/model.ydd"), edition)?;
        }
        let preview = preview_port(&source, "ported", 0, 10, false)?;
        assert_eq!(preview["file_count"], 4);
        assert_eq!(preview["manifests"][1], "Enhanced/ported/fxmanifest.lua");
        let (root, relative) =
            port_file_source(&source, "ported", "Enhanced/ported/stream/model.ydd", None)?;
        assert_eq!(fs::read(root.join(relative))?, b"Enhanced");
        assert!(
            port_file_source(&source, "ported", "Enhanced/other/stream/model.ydd", None).is_err()
        );
        let checked = preview_port_checked(&source, "ported", 0, 10, false, true)?;
        assert_eq!(checked["files"], preview["files"]);
        let page = preview_port_checked(&source, "ported", 1, 1, false, true)?;
        assert_eq!(page["review_id"], checked["review_id"]);
        let dest = publish_port(
            &source,
            dir.path(),
            "ported",
            Some(checked["review_id"].as_str().unwrap()),
            false,
        )?;
        let staged = super::super::preview_files(&dest, 0, 10)?;
        for field in ["files", "total_bytes", "file_count", "next_offset"] {
            assert_eq!(preview[field], staged[field]);
        }
        for edition in ["Legacy", "Enhanced"] {
            assert_eq!(
                fs::read_to_string(dest.join(edition).join("ported/stream/model.ydd"))?,
                edition
            );
        }
        for file in ["visor.ydr", "visor.ytyp"] {
            fs::write(source.join("Legacy/wardrobe/stream").join(file), b"mask")?;
            let error = port_resource(&source, dir.path(), "partial").unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains(&format!("Missing Enhanced stream asset {file}"))
            );
            assert!(!dir.path().join("partial").exists());
            fs::write(
                source.join("Enhanced/wardrobe/stream").join(file),
                b"other mask",
            )?;
        }
        fs::write(source.join("Legacy/wardrobe/stream/skin.ytd"), b"texture")?;
        let error = port_resource(&source, dir.path(), "partial").unwrap_err();
        assert!(
            error
                .to_string()
                .contains("Missing Enhanced stream asset skin.ytd")
        );
        assert!(!dir.path().join("partial").exists());
        Ok(())
    }

    #[test]
    fn preview_matches_published_port_and_preserves_source() -> Result<()> {
        use sha2::{Digest, Sha256};
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("source");
        fs::create_dir_all(source.join("stream"))?;
        let manifest = "fx_version 'cerulean';\ngame 'gta5';\n";
        fs::write(source.join("fxmanifest.lua"), manifest)?;
        fs::write(source.join("stream/model.ydd"), b"drawable")?;
        fs::write(source.join("helper.lua"), b"ignored")?;
        for invalid in [
            "helper.lua",
            "stream/../helper.lua",
            "STREAM/model.ydd",
            "../fxmanifest.lua",
        ] {
            assert!(port_file_source(&source, "preview", invalid, None).is_err());
        }
        assert!(preview_port(&source, "../outside", 0, 1, false).is_err());
        let first = preview_port(&source, "preview", 0, 1, false)?;
        let last = preview_port(&source, "preview", 1, 1, false)?;
        assert_eq!(first["manifest"], "fxmanifest.lua");
        assert_eq!(first["file_count"], 2);
        assert_eq!(first["total_bytes"], manifest.len() + 8);
        assert_eq!(first["next_offset"], 1);
        assert!(last["next_offset"].is_null());
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        assert_eq!(fs::read_to_string(source.join("fxmanifest.lua"))?, manifest);
        assert_eq!(fs::read(source.join("stream/model.ydd"))?, b"drawable");
        assert_eq!(fs::read(source.join("helper.lua"))?, b"ignored");
        let output = port_resource(&source, dir.path(), "preview")?;
        for (page, path) in [(first, "fxmanifest.lua"), (last, "stream/model.ydd")] {
            let item = &page["files"][0];
            let data = fs::read(output.join(path))?;
            assert_eq!(item["path"], path);
            assert_eq!(item["bytes"], data.len());
            assert_eq!(item["sha256"], format!("{:x}", Sha256::digest(data)));
        }
        assert!(preview_port(&source, "preview", 0, 0, false).is_err());
        assert!(preview_port(&source, "preview", 0, 501, false).is_err());
        fs::write(
            source.join("fxmanifest.lua"),
            format!("{manifest}client_script 'helper.lua'"),
        )?;
        assert!(preview_port(&source, "unsafe", 0, 1, false).is_err());
        Ok(())
    }

    #[test]
    fn ports_static_data_without_rewriting_collection_names() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("source");
        fs::create_dir_all(source.join("stream/[male]"))?;
        let manifest = "-- generated\nfx_version 'cerulean'\ngame { 'gta5' }\nfiles { 'shop.meta', }\ndata_file 'SHOP_PED_APPAREL_META_FILE' 'shop.meta'\ndependency '/assetpacks'\n";
        let payloads: &[(&str, &[u8])] = &[
            ("fxmanifest.lua", manifest.as_bytes()),
            ("shop.meta", b"<ShopPedApparel/>"),
            (
                "stream/[male]/mp_m_freemode_01_original^jbib_000_u.ydd",
                b"drawable",
            ),
            ("stream/mp_m_freemode_01_original.ymt", b"variation"),
            ("stream/mp_creaturemetadata_m_original.ymt", b"creature"),
        ];
        for (file, contents) in payloads {
            fs::write(source.join(file), contents)?;
        }
        fs::write(source.join("helper.lua"), "error('unexpected')")?;
        let port = port_resource(&source, dir.path(), "renamed")?;
        for (file, contents) in payloads {
            assert_eq!(&fs::read(port.join(file))?, contents);
        }
        assert!(!port.join("helper.lua").exists());
        assert!(port_resource(&source, dir.path(), "renamed").is_err());
        fs::write(
            source.join("fxmanifest.lua"),
            format!("{manifest}\nclient_script 'helper.lua'"),
        )?;
        assert!(port_resource(&source, dir.path(), "scripted").is_err());
        assert!(!dir.path().join("scripted").exists());
        Ok(())
    }

    #[test]
    fn legacy_manifest_is_preserved_and_modern_manifest_takes_priority() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("source");
        fs::create_dir_all(source.join("stream"))?;
        let legacy = concat!(
            "\u{feff}--[=[\r\n",
            "client_script 'disabled.lua'\r\n",
            "]=]\r\n",
            "resource_manifest_version '44febabe-d386-4d18-afbe-5e627f4af937'\r\n",
            "files { 'shop.meta', }\r\n",
            "data_file 'SHOP_PED_APPAREL_META_FILE' 'shop.meta'\r\n"
        );
        fs::write(source.join("__resource.lua"), legacy)?;
        fs::write(source.join("shop.meta"), b"<ShopPedApparel/>")?;
        fs::write(source.join("stream/jbib_000_u.ydd"), b"drawable")?;
        assert_eq!(
            preview_port(&source, "legacy", 0, 1, false)?["manifest"],
            "__resource.lua"
        );
        let output = port_resource(&source, dir.path(), "legacy")?;
        assert_eq!(fs::read(output.join("__resource.lua"))?, legacy.as_bytes());
        assert!(!output.join("fxmanifest.lua").exists());

        fs::write(
            source.join("fxmanifest.lua"),
            "server_script 'do_not_run.lua'\n",
        )?;
        let failure = port_resource(&source, dir.path(), "modern").unwrap_err();
        assert!(format!("{failure:#}").contains("Unsupported manifest directive server_script"));
        assert!(!dir.path().join("modern").exists());

        fs::remove_file(source.join("fxmanifest.lua"))?;
        fs::write(
            source.join("__resource.lua"),
            format!("{legacy}client_script 'do_not_run.lua'"),
        )?;
        let failure = port_resource(&source, dir.path(), "scripted_legacy").unwrap_err();
        assert!(format!("{failure:#}").contains("Unsupported manifest directive client_script"));
        assert!(!dir.path().join("scripted_legacy").exists());
        Ok(())
    }

    #[test]
    fn reviewed_port_rejects_changed_inventory() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("source");
        fs::create_dir_all(root.join("stream"))?;
        fs::write(root.join("fxmanifest.lua"), "game 'gta5'")?;
        fs::write(root.join("stream/item.ydd"), b"model")?;
        let review = review_port(&root, "out", false)?;
        assert_eq!(review.files.len(), 2);
        assert_eq!(review.bytes, 16);
        fs::write(root.join("stream/item.ydd"), b"MODEL")?;
        assert!(publish_port(&root, temp.path(), "out", Some(&review.review_id), false).is_err());
        assert!(!temp.path().join("out").exists());
        fs::write(root.join("stream/item.ydd"), b"model")?;
        fs::write(root.join("fxmanifest.lua"), "game 'GTA5'")?;
        assert!(publish_port(&root, temp.path(), "out", Some(&review.review_id), false).is_err());
        fs::write(root.join("fxmanifest.lua"), "game 'gta5'")?;
        fs::write(root.join("stream/item.ydd"), b"changed")?;
        assert!(publish_port(&root, temp.path(), "out", Some(&review.review_id), false).is_err());
        assert!(!temp.path().join("out").exists());
        let review = review_port(&root, "out", false)?;
        let out = publish_port(&root, temp.path(), "out", Some(&review.review_id), false)?;
        assert_eq!(fs::read(out.join("stream/item.ydd"))?, b"changed");
        Ok(())
    }

    #[test]
    fn required_globs_match_only_exported_files_in_their_edition() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("source");
        let manifest = "files { 'optional/*.xml' }\ndata_file 'SHOP_PED_APPAREL_META_FILE' 'data/[shop]/**/*.meta'";
        for edition in ["Legacy", "Enhanced"] {
            let pack = root.join(edition).join("pack");
            fs::create_dir_all(pack.join("stream"))?;
            fs::write(pack.join("stream/jbib.ydd"), b"drawable")?;
            fs::write(pack.join("fxmanifest.lua"), manifest)?;
            fs::create_dir_all(pack.join("data/[shop]/nested"))?;
            fs::write(pack.join("data/other.meta"), b"wrong folder")?;
        }
        let file = "pack/data/[shop]/nested/store.meta";
        fs::write(root.join("Legacy").join(file), b"shop")?;
        let error = preview_port(&root, "ported", 0, 1, false).unwrap_err();
        let message = format!("{error:#}");
        assert!(
            message.contains("Enhanced") && message.contains("data/[shop]/**/*.meta"),
            "{message}"
        );
        assert!(port_file_source(&root, "ported", "Legacy/ported/fxmanifest.lua", None).is_err());
        assert!(port_resource(&root, tmp.path(), "ported").is_err());
        assert!(!tmp.path().join("ported").exists());
        fs::write(root.join("Enhanced").join(file), b"shop")?;
        let output = port_resource(&root, tmp.path(), "ported")?;
        assert_eq!(
            fs::read_to_string(output.join("Enhanced/ported/fxmanifest.lua"))?,
            manifest
        );
        Ok(())
    }

    #[test]
    fn checks_all_literal_asset_declarations_before_creating_destination() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("source");
        fs::create_dir_all(source.join("stream"))?;
        fs::write(source.join("stream/jbib_000_u.ydd"), b"drawable")?;
        for (directive, path) in [
            ("file 'missing.xml'", "missing.xml"),
            (
                "files { 'stream/jbib_000_u.ydd', 'missing.ytd' }",
                "missing.ytd",
            ),
            (
                "data_file 'SHOP_PED_APPAREL_META_FILE' 'stream/missing.meta'",
                "stream/missing.meta",
            ),
        ] {
            fs::write(
                source.join("fxmanifest.lua"),
                format!("fx_version 'cerulean'\ngame 'gta5'\n{directive}"),
            )?;
            let failure = port_resource(&source, dir.path(), "invalid").unwrap_err();
            assert!(
                format!("{failure:#}")
                    .contains(&format!("Missing asset declared in fxmanifest.lua: {path}"))
            );
            assert!(!dir.path().join("invalid").exists());
        }
        fs::write(
            source.join("fxmanifest.lua"),
            "file 'stream/directory.meta'\n",
        )?;
        fs::create_dir(source.join("stream/directory.meta"))?;
        let failure = port_resource(&source, dir.path(), "invalid").unwrap_err();
        assert!(
            format!("{failure:#}")
                .contains("Missing asset declared in fxmanifest.lua: stream/directory.meta")
        );
        assert!(!dir.path().join("invalid").exists());
        Ok(())
    }

    #[test]
    #[ignore = "requires an existing local FiveM clothing resource"]
    fn compare_local_resource() -> Result<()> {
        let source = PathBuf::from(std::env::var("VCLOTHTOOL_PORT_FIXTURE")?);
        let dir = tempfile::tempdir()?;
        let port = port_resource(&source, dir.path(), "ported")?;
        let mut count = 0;
        for entry in WalkDir::new(&port) {
            let entry = entry?;
            if entry.file_type().is_file() {
                let original = source.join(entry.path().strip_prefix(&port)?);
                assert_eq!(fs::read(entry.path())?, fs::read(original)?);
                count += 1;
            }
        }
        let (before, warnings_before) = crate::pack::scan_paths(&[source], "male")?;
        let (after, warnings_after) = crate::pack::scan_paths(&[port], "male")?;
        let slots = |items: Vec<crate::pack::Item>| {
            items
                .into_iter()
                .map(|i| {
                    (
                        i.gender,
                        i.slot,
                        i.index,
                        i.textures.len(),
                        i.alternates.len(),
                        i.physics.is_some(),
                        i.source_group,
                    )
                })
                .collect::<Vec<_>>()
        };
        let garments = before.len();
        assert_eq!(slots(before), slots(after));
        assert_eq!(warnings_before.len(), warnings_after.len());
        println!("Matched {count} files and {garments} garment assignments");
        Ok(())
    }
}
