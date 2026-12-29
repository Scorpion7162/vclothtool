use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};
pub(super) mod github;
mod selection;
pub(super) use selection::{activate, confirm_started, deactivate, start_preferred, verified_stage};

// CLI checks and optional startup staging operate on local, explicitly pinned files.
pub fn dispatch() -> Option<Result<()>> {
    let mut args = std::env::args_os().skip(1);
    let action = args.next()?;
    match action.to_str()? {
        "--check-update" => Some(check(&args.collect::<Vec<_>>())),
        "--rollback-update" => Some(restore(&args.collect::<Vec<_>>())),
        _ => None,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    channel: String,
    version: String,
    sha256: String,
}

fn version(s: &str) -> Result<[u32; 3]> {
    let mut parts = s.split('.');
    let mut numbers = [0; 3];
    for number in &mut numbers {
        let part = parts
            .next()
            .ok_or_else(|| anyhow::anyhow!("Incomplete version"))?;
        *number = part.parse()?;
        ensure!(number.to_string() == part, "Invalid version");
    }
    ensure!(parts.next().is_none(), "Invalid version");
    Ok(numbers)
}

fn local(path: &Path) -> Result<()> {
    let absolute = std::path::absolute(path)?;
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        use windows::{Win32::Storage::FileSystem::GetDriveTypeW, core::PCWSTR};
        let Some(Component::Prefix(prefix)) = absolute.components().next() else {
            bail!("Expected a local drive");
        };
        let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
            bail!("Network and device paths are disabled");
        };
        let root = [letter as u16, 58, 92, 0];
        // SAFETY: root is a NUL-terminated UTF-16 drive root.
        ensure!(
            matches!(unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) }, 2 | 3 | 6),
            "Expected a local drive"
        );
    }
    let mut current = std::path::PathBuf::new();
    for part in absolute.components() {
        current.push(part);
        if !matches!(part, std::path::Component::Normal(_)) {
            continue;
        }
        match fs::symlink_metadata(&current) {
            Ok(meta) => {
                ensure!(!meta.is_symlink(), "Links are disabled for updates");
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    ensure!(
                        meta.file_attributes() & 0x400 == 0,
                        "Reparse points are disabled for updates"
                    );
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

fn input(path: &Path) -> Result<File> {
    local(path)?;
    ensure!(fs::metadata(path)?.is_file(), "Expected a regular file");
    Ok(File::open(path)?)
}

// Hash exactly the bytes copied. Never expose an unverified executable at its destination.
fn transfer(source: &Path, target: Option<&Path>, expected: Option<&str>) -> Result<String> {
    let mut file = input(source)?;
    let mut temp = if let Some(path) = target {
        local(path)?;
        Some(tempfile::NamedTempFile::new_in(
            std::path::absolute(path)?
                .parent()
                .ok_or_else(|| anyhow::anyhow!("Expected an output file"))?,
        )?)
    } else {
        None
    };
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 128 * 1024];
    let mut size = 0u64;
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        ensure!(size <= 2_147_483_648, "Update exceeds 2 GiB");
        hash.update(&buffer[..n]);
        if let Some(out) = &mut temp {
            out.write_all(&buffer[..n])?;
        }
    }
    ensure!(size != 0, "Empty executable");
    let digest = format!("{:x}", hash.finalize());
    if let Some(pin) = expected {
        ensure!(
            digest.eq_ignore_ascii_case(pin),
            "Executable SHA-256 mismatch"
        );
    }
    if let (Some(out), Some(path)) = (temp, target) {
        out.as_file().sync_all()?;
        out.persist_noclobber(path)?;
    }
    Ok(digest)
}

fn manifest(dir: &Path, pin: &str) -> Result<Manifest> {
    let mut bytes = Vec::new();
    input(&dir.join("update.json"))?
        .take(8193)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 8192, "Manifest too large");
    ensure!(
        format!("{:x}", Sha256::digest(&bytes)).eq_ignore_ascii_case(pin),
        "Manifest SHA-256 mismatch"
    );
    let m: Manifest = serde_json::from_slice(&bytes)?;
    ensure!(
        m.channel == "vclothtool-private-windows-x64-v1",
        "Unexpected update channel"
    );
    Ok(m)
}

fn stage_pair(payload: &Path, expected: &str, stage: &Path) -> Result<String> {
    local(stage)?;
    ensure!(!stage.try_exists()?, "Stage directory already exists");
    let absolute = std::path::absolute(stage)?;
    let parent = absolute.parent().context("Expected a stage directory")?;
    let pending = tempfile::tempdir_in(parent)?;
    transfer(
        payload,
        Some(&pending.path().join("vClothTool.exe")),
        Some(expected),
    )?;
    let rollback = transfer(
        &fs::canonicalize(std::env::current_exe()?)?,
        Some(&pending.path().join("rollback.exe")),
        None,
    )?;
    let mut record = File::create_new(pending.path().join("rollback.sha256"))?;
    writeln!(record, "{rollback}  rollback.exe")?;
    record.sync_all()?;
    drop(record);
    crate::project::publish_directory(pending.path(), stage)?;
    let _ = pending.keep();
    Ok(rollback)
}

// The checksum beside the rollback executable is a receipt, not a trust anchor.
fn verify_pair(stage: &Path, expected: &str, running: &Path) -> Result<String> {
    transfer(&stage.join("vClothTool.exe"), None, Some(expected))?;
    let previous = transfer(running, None, None)?;
    transfer(&stage.join("rollback.exe"), None, Some(&previous))
        .context("Rollback copy does not match this build")?;
    let mut record = String::new();
    input(&stage.join("rollback.sha256"))?
        .take(128)
        .read_to_string(&mut record)?;
    ensure!(
        record == format!("{previous}  rollback.exe\n"),
        "Invalid rollback receipt"
    );
    Ok(previous)
}

fn check(args: &[OsString]) -> Result<()> {
    ensure!(
        matches!(args.len(), 2 | 3),
        "Usage: --check-update DIRECTORY TRUSTED_MANIFEST_SHA256 [NEW_STAGE_DIRECTORY]"
    );
    let dir = Path::new(&args[0]);
    let m = manifest(dir, &args[1].to_string_lossy())?;
    let newer = version(&m.version)? > version(env!("CARGO_PKG_VERSION"))?;
    let payload = dir.join("vClothTool.exe");
    if let Some(stage) = args.get(2).map(Path::new) {
        ensure!(newer, "Refusing to stage an old or equal version");
        let rollback = stage_pair(&payload, &m.sha256, stage)?;
        println!("Rollback SHA-256: {rollback}");
        println!("Staged {}. No files installed.", m.version);
    } else {
        transfer(&payload, None, Some(&m.sha256))?;
        println!(
            "{} {}",
            if newer {
                "Update available"
            } else {
                "No newer update"
            },
            m.version
        );
    }
    Ok(())
}

// The parent launcher can opt into unattended local staging. The release
// digest comes from outside the folder being checked. Staging does not activate a build.
pub(super) fn automatic(dir: OsString, pin: OsString, root: &Path) -> Result<Option<String>> {
    let m = manifest(Path::new(&dir), &pin.to_string_lossy())?;
    if version(&m.version)? <= version(env!("CARGO_PKG_VERSION"))? {
        return Ok(None);
    }
    local(root)?;
    fs::create_dir_all(root)?;
    let stage = root.join(format!("v{}", m.version));
    if stage.try_exists()? {
        verify_pair(
            &stage,
            &m.sha256,
            &fs::canonicalize(std::env::current_exe()?)?,
        )
        .with_context(|| format!("Check the existing update folder {}", stage.display()))?;
    } else {
        check(&[dir, pin, stage.clone().into_os_string()])?;
    }
    Ok(Some(format!(
        "Update {} ready in {}. The previous build is saved as rollback.exe.",
        m.version,
        stage.display()
    )))
}

fn restore(args: &[OsString]) -> Result<()> {
    let [stage, pin, output] = args else {
        bail!("Usage: --rollback-update STAGE TRUSTED_ROLLBACK_SHA256 NEW_OUTPUT");
    };
    transfer(
        &Path::new(stage).join("rollback.exe"),
        Some(Path::new(output)),
        Some(&pin.to_string_lossy()),
    )?;
    println!("Previous executable restored to a new file.");
    Ok(())
}

// Only recognise portable release entries. Installers, sandbox kits and the
// locally generated rollback receipt must never be accepted as release pins.
fn trusted_release(sums: &str, source: &Path, digest: &str, rollback: bool) -> Result<String> {
    let mut found = None;
    let mut versions = std::collections::HashSet::new();
    for line in sums.lines() {
        let Some((pin, name)) = line.split_once("  ") else {
            continue;
        };
        let Some(release) = name
            .strip_prefix("vclothtool-v")
            .and_then(|v| v.strip_suffix("-windows-x64.exe"))
        else {
            continue;
        };
        let number = version(release)?;
        ensure!(
            versions.insert(number),
            "Duplicate release in checksum list"
        );
        if !rollback && source.file_name() != Some(std::ffi::OsStr::new(name)) {
            continue;
        }
        if pin.eq_ignore_ascii_case(digest) {
            ensure!(found.is_none(), "Ambiguous portable release");
            found = Some(release.to_owned());
        }
    }
    let release = found.context("No matching portable build in the trusted SHA256SUMS.txt")?;
    if !rollback {
        ensure!(
            version(&release)? > version(env!("CARGO_PKG_VERSION"))?,
            "Choose a newer portable release"
        );
    }
    Ok(release)
}

fn choose_checksums() -> Result<Option<String>> {
    let Some(list) = rfd::FileDialog::new()
        .set_title("Choose an independently trusted SHA256SUMS.txt")
        .add_filter("Release checksums", &["txt"])
        .pick_file()
    else {
        return Ok(None);
    };
    let mut sums = String::new();
    input(&list)?.take(1_048_577).read_to_string(&mut sums)?;
    ensure!(sums.len() <= 1_048_576, "Checksum list exceeds 1 MiB");
    Ok(Some(sums))
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Channel {
    folder: std::path::PathBuf,
    manifest_sha256: String,
}

fn launcher() -> Result<Option<Channel>> {
    match (
        std::env::var_os("VCLOTH_UPDATE_FOLDER"),
        std::env::var_os("VCLOTH_UPDATE_SHA256"),
    ) {
        (None, None) => Ok(None),
        (Some(folder), Some(pin)) => Ok(Some(Channel {
            folder: folder.into(),
            manifest_sha256: pin
                .into_string()
                .map_err(|_| anyhow::anyhow!("Invalid manifest digest"))?,
        })),
        _ => bail!("Set both VCLOTH_UPDATE_FOLDER and VCLOTH_UPDATE_SHA256 or remove both"),
    }
}

fn saved(root: &Path) -> Result<Option<Channel>> {
    let path = root.join("channel.json");
    if !path.try_exists()? {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    input(&path)?.take(131073).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 131072, "Update settings too large");
    let channel: Channel = serde_json::from_slice(&bytes)?;
    ensure!(
        channel.folder.is_absolute(),
        "Expected an absolute update folder"
    );
    Ok(Some(channel))
}

fn channel(root: &Path) -> Result<Option<Channel>> {
    match launcher()? {
        Some(c) => Ok(Some(c)),
        None => saved(root),
    }
}

pub(super) fn checked(root: &Path) -> Result<(String, bool)> {
    selection::check_startup(root)?;
    let Some(c) = channel(root)? else {
        return Ok(("No private channel configured. Choose Configure private updates or Prepare portable update.".into(), false));
    };
    match automatic(c.folder.into_os_string(), c.manifest_sha256.into(), root)? {
        Some(message) => Ok((message, true)),
        None => Ok(("No newer release in the configured channel.".into(), false)),
    }
}

pub(super) fn configured(root: &Path, manual: bool) -> Result<Option<String>> {
    let (message, ready) = checked(root)?;
    Ok((ready || manual).then_some(message))
}

fn connect(root: &Path, folder: &Path, sums: &str) -> Result<String> {
    let folder = std::path::absolute(folder)?;
    let mut bytes = Vec::new();
    input(&folder.join("update.json"))?
        .take(8193)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 8192, "Manifest too large");
    let manifest_sha256 = format!("{:x}", Sha256::digest(bytes));
    let m = manifest(&folder, &manifest_sha256)?;
    version(&m.version)?;
    let release = format!("vclothtool-v{}-windows-x64.exe", m.version);
    trusted_release(sums, Path::new(&release), &m.sha256, false)?;
    // Do not replace a working pin until both executables have been verified.
    let message = automatic(
        folder.clone().into_os_string(),
        manifest_sha256.clone().into(),
        root,
    )?
    .context("Choose a newer release")?;
    let path = root.join("channel.json");
    local(&path)?;
    let mut temp = tempfile::NamedTempFile::new_in(root)?;
    serde_json::to_writer(
        &mut temp,
        &Channel {
            folder,
            manifest_sha256,
        },
    )?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(format!(
        "{message}\n\nStartup checks enabled for this release."
    ))
}

pub(super) fn configure(root: &Path, disable: bool) -> Result<Option<String>> {
    ensure!(
        launcher()?.is_none(),
        "The launcher controls private updates. Remove both update environment variables to use saved settings."
    );
    if disable {
        selection::deactivate(root)?;
        let path = root.join("channel.json");
        local(&path)?;
        if path.try_exists()? {
            fs::remove_file(path)?;
        }
        return Ok(Some(
            "Startup checks disabled. Staged builds and rollback copies retained.".into(),
        ));
    }
    let Some(folder) = rfd::FileDialog::new()
        .set_title("Choose a private update folder")
        .pick_folder()
    else {
        return Ok(None);
    };
    let Some(sums) = choose_checksums()? else {
        return Ok(None);
    };
    connect(root, &folder, &sums).map(Some)
}

pub(super) fn portable(rollback: bool) -> Result<Option<String>> {
    let dialog = || rfd::FileDialog::new().add_filter("Windows executable", &["exe"]);
    let title = if rollback {
        "Choose rollback.exe"
    } else {
        "Choose a newer portable release"
    };
    let Some(source) = dialog().set_title(title).pick_file() else {
        return Ok(None);
    };
    if rollback {
        ensure!(
            source
                .file_name()
                .is_some_and(|s| s.eq_ignore_ascii_case("rollback.exe")),
            "Choose rollback.exe from the staged update folder"
        );
    }
    let Some(sums) = choose_checksums()? else {
        return Ok(None);
    };
    let digest = transfer(&source, None, None)?;
    let release = trusted_release(&sums, &source, &digest, rollback)?;
    let destination = if rollback {
        dialog()
            .set_title("Restore portable build to a new file")
            .set_file_name(format!("vclothtool-v{release}-windows-x64.exe"))
            .save_file()
    } else {
        rfd::FileDialog::new()
            .set_title("Choose a new folder for the update and rollback copy")
            .set_file_name(format!("v{release}"))
            .save_file()
    };
    let Some(path) = destination else {
        return Ok(None);
    };
    let message = if rollback {
        ensure!(
            path.extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("exe")),
            "Choose an .exe file"
        );
        transfer(&source, Some(&path), Some(&digest))?;
        format!("Restored {release} to {}", path.display())
    } else {
        stage_pair(&source, &digest, &path)?;
        format!("Prepared {release} and rollback.exe in {}", path.display())
    };
    Ok(Some(message))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognised_portable_releases_require_an_unambiguous_trusted_entry() -> Result<()> {
        let pin = "a".repeat(64);
        let name = "vclothtool-v97.0.0-windows-x64.exe";
        let path = Path::new(name);
        let backup = Path::new("rollback.exe");
        let line = format!("{pin}  {name}\r\n");
        assert_eq!(trusted_release(&line, path, &pin, false)?, "97.0.0");
        assert_eq!(trusted_release(&line, backup, &pin, true)?, "97.0.0");
        assert!(trusted_release(&line, path, &"b".repeat(64), false).is_err());
        assert!(trusted_release(&line.repeat(2), path, &pin, false).is_err());
        assert!(trusted_release(&line, backup, &pin, false).is_err());
        for name in ["rollback.exe", "vclothtool-v97.0.0-windows-x64-setup.exe"] {
            assert!(trusted_release(&format!("{pin}  {name}"), backup, &pin, true).is_err());
        }
        let old = "vclothtool-v0.0.1-windows-x64.exe";
        assert!(trusted_release(&format!("{pin}  {old}"), Path::new(old), &pin, false).is_err());
        Ok(())
    }

    #[test]
    fn private_channel_and_version_policy() -> Result<()> {
        assert!(version("1.10.0")? > version("1.9.9")?);
        for bad in ["1.2", "1.2.3.4", "01.2.3", "1.2.3-beta", "1.2.+3"] {
            assert!(version(bad).is_err());
        }
        let root = tempfile::tempdir()?;
        let dir = root.path();
        fs::write(dir.join("vClothTool.exe"), b"test")?;
        for channel in ["vclothtool-private-windows-x64-v1", "other"] {
            let bytes = serde_json::to_vec(&serde_json::json!({
                "version":"0.0.0", "channel":channel, "sha256":format!("{:x}", Sha256::digest(b"test"))
            }))?;
            fs::write(dir.join("update.json"), &bytes)?;
            let pin = format!("{:x}", Sha256::digest(bytes));
            assert!(manifest(dir, "untrusted").is_err());
            let mut args = vec![dir.as_os_str().to_owned(), pin.into()];
            assert_eq!(check(&args).is_ok(), channel != "other");
            args.push(dir.join("stage").into_os_string());
            assert!(check(&args).is_err());
            assert!(!dir.join("stage").exists());
        }
        Ok(())
    }

    #[test]
    fn startup_checks_a_previously_staged_build_again() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dir = root.path();
        let stage = dir.join("v97.0.0");
        fs::create_dir(&stage)?;
        let payload = stage.join("vClothTool.exe");
        fs::write(&payload, b"pinned")?;
        let manifest = serde_json::to_vec(&serde_json::json!({
            "version":"97.0.0","channel":"vclothtool-private-windows-x64-v1","sha256":format!("{:x}",Sha256::digest(b"pinned"))
        }))?;
        fs::write(dir.join("update.json"), &manifest)?;
        let pin = OsString::from(format!("{:x}", Sha256::digest(&manifest)));
        let run = || automatic(dir.as_os_str().into(), pin.clone(), dir);
        assert!(
            run().is_err(),
            "Missing rollback must not be reported ready"
        );
        let backup = stage.join("rollback.exe");
        let receipt = stage.join("rollback.sha256");
        let current = fs::canonicalize(std::env::current_exe()?)?;
        let hash = transfer(&current, Some(&backup), None)?;
        fs::write(&receipt, format!("{hash}  rollback.exe\n"))?;
        assert!(run()?.is_some());
        fs::write(&receipt, b"modified")?;
        assert!(run().is_err());
        fs::write(&receipt, format!("{hash}  rollback.exe\n"))?;
        fs::write(&backup, b"other build")?;
        assert!(run().is_err());
        fs::copy(&current, &backup)?;
        fs::write(payload, b"modified")?;
        assert!(run().is_err());
        Ok(())
    }

    #[test]
    fn rollback_checks_content_and_never_overwrites() -> Result<()> {
        let root = tempfile::tempdir()?;
        let backup = root.path().join("rollback.exe");
        let restored = root.path().join("restored.exe");
        fs::write(&backup, b"old")?;
        let pin = transfer(&backup, None, None)?;
        let args = [
            root.path().as_os_str().to_owned(),
            pin.into(),
            restored.clone().into_os_string(),
        ];
        fs::write(&backup, b"bad")?;
        assert!(restore(&args).is_err());
        assert!(!restored.exists());
        fs::write(&backup, b"old")?;
        restore(&args)?;
        assert_eq!(fs::read(&restored)?, b"old");
        assert!(restore(&args).is_err());
        Ok(())
    }
}
