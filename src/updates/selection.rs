//! A user-approved side-by-side release. Never replace the original launcher.
use super::*;
use std::{path::PathBuf, process::Command};

const CHOICE: &str = "preferred.json";
const STARTING: &str = "starting.json";
const HANDOFF: &str = "VCLOTH_UPDATE_HANDOFF";

#[derive(serde::Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    original: PathBuf,
    original_digest: String,
    version: String,
    digest: String,
    rollback_digest: String,
}

fn running() -> Result<PathBuf> {
    Ok(fs::canonicalize(std::env::current_exe()?)?)
}

pub(super) fn check_startup(root: &Path) -> Result<()> {
    if root.join(STARTING).try_exists()?
        && let Some(choice) = read_choice(root)?
        && choice.original == running()?
    {
        bail!(
            "Version {} did not finish opening. The original version is running. Choose Use staged update on startup to retry or Use original version on startup to stay here.",
            choice.version
        );
    }
    Ok(())
}

fn read_choice(root: &Path) -> Result<Option<Choice>> {
    let path = root.join(CHOICE);
    if !path.try_exists()? {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    input(&path)?.take(131073).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 131072, "Update preference too large");
    let choice: Choice = serde_json::from_slice(&bytes)?;
    version(&choice.version)?;
    Ok(Some(choice))
}

fn stage(root: &Path, current: &Path) -> Result<(Manifest, PathBuf, String)> {
    let channel = channel(root)?.context("Configure private updates first")?;
    let release = manifest(&channel.folder, &channel.manifest_sha256)?;
    ensure!(
        version(&release.version)? > version(env!("CARGO_PKG_VERSION"))?,
        "No newer release"
    );
    let directory = root.join(format!("v{}", release.version));
    let rollback_digest = verify_pair(&directory, &release.sha256, current)?;
    Ok((release, directory.join("vClothTool.exe"), rollback_digest))
}

pub(crate) fn verified_stage(root: &Path) -> Result<PathBuf> {
    Ok(stage(root, &running()?)?.1)
}

fn remove(root: &Path, name: &str) -> Result<()> {
    let path = root.join(name);
    local(&path)?;
    if path.try_exists()? {
        fs::remove_file(path)?;
    }
    Ok(())
}

pub(crate) fn deactivate(root: &Path) -> Result<Option<String>> {
    remove(root, CHOICE)?;
    remove(root, STARTING)?;
    Ok(Some(
        "Open your usual shortcut again to use the original version. Staged files are retained."
            .into(),
    ))
}

impl Choice {
    fn executable(&self, root: &Path) -> PathBuf {
        root.join(format!("v{}", self.version))
            .join("vClothTool.exe")
    }

    fn save(&self, root: &Path) -> Result<()> {
        let path = root.join(CHOICE);
        local(&path)?;
        let mut temp = tempfile::NamedTempFile::new_in(root)?;
        serde_json::to_writer(&mut temp, self)?;
        temp.as_file().sync_all()?;
        temp.persist(path)?;
        remove(root, STARTING)
    }

    // Only the specific launcher selected by the user may hand off. Opening a
    // different installation, a rollback copy or the staged app stays local.
    fn launch_target(&self, root: &Path, current: &Path) -> Result<Option<PathBuf>> {
        if self.original != current
            || version(&self.version)? <= version(env!("CARGO_PKG_VERSION"))?
        {
            return Ok(None);
        }
        ensure!(
            !root.join(STARTING).try_exists()?,
            "Previous update did not finish starting"
        );
        transfer(current, None, Some(&self.original_digest))?;
        let target = self.executable(root);
        ensure!(
            fs::canonicalize(&target)? != current,
            "Update points to launcher"
        );
        transfer(
            &target.with_file_name("rollback.exe"),
            None,
            Some(&self.rollback_digest),
        )?;
        transfer(&target, None, Some(&self.digest))?;
        Ok(Some(target))
    }
}

pub(crate) fn activate(root: &Path) -> Result<Option<String>> {
    let current = running()?;
    let (release, path, rollback_digest) = stage(root, &current)?;
    ensure!(
        !rollback_digest.eq_ignore_ascii_case(&release.sha256),
        "The staged file is already running"
    );
    let mut original = current.clone();
    let mut original_digest = rollback_digest.clone();
    // Upgrading again from a preferred version must retain the first shortcut.
    if let Some(prior) = read_choice(root)?
        && fs::canonicalize(prior.executable(root)).ok().as_ref() == Some(&current)
        && prior.digest.eq_ignore_ascii_case(&rollback_digest)
    {
        transfer(&prior.original, None, Some(&prior.original_digest))?;
        original = prior.original;
        original_digest = prior.original_digest;
    }
    let choice = Choice {
        original,
        original_digest,
        version: release.version,
        digest: release.sha256,
        rollback_digest,
    };
    let yes = rfd::MessageDialog::new()
        .set_title("Use staged update?")
        .set_description(format!(
            "Open version {} from your usual shortcut next time?\n\n{}\n\nThe current session stays open. Choose Use original version on startup to switch back.",
            choice.version, path.display()
        ))
        .set_buttons(rfd::MessageButtons::YesNo)
        .show();
    if yes != rfd::MessageDialogResult::Yes {
        return Ok(None);
    }
    verify_pair(path.parent().unwrap(), &choice.digest, &current)?;
    choice.save(root)?;
    Ok(Some(format!(
        "Version {} will open next time you start the original application.",
        choice.version
    )))
}

fn handoff(root: &Path) -> Result<bool> {
    let Some(choice) = read_choice(root)? else {
        return Ok(false);
    };
    let current = running()?;
    if current != choice.original {
        return Ok(false);
    }
    let target = choice.executable(root);
    // Hold the verified file against replacement through CreateProcess.
    local(&target)?;
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1); // FILE_SHARE_READ
    }
    let _guard = options.open(&target)?;
    let Some(path) = choice.launch_target(root, &current)? else {
        return Ok(false);
    };
    let marker = root.join(STARTING);
    local(&marker)?;
    let mut pending = File::create_new(&marker)?;
    pending.write_all(choice.digest.as_bytes())?;
    pending.sync_all()?;
    drop(pending);
    Command::new(path)
        .args(std::env::args_os().skip(1))
        .env(HANDOFF, &choice.digest)
        .spawn()?;
    Ok(true)
}

pub(crate) fn start_preferred(root: &Path) -> bool {
    if std::env::var_os("VCLOTH_ORIGINAL").is_some()
        || std::env::var_os(HANDOFF).is_some()
        || std::env::args_os()
            .nth(1)
            .is_some_and(|arg| arg.to_string_lossy().starts_with("--"))
    {
        return false;
    }
    match handoff(root) {
        Ok(started) => started,
        Err(error) => {
            eprintln!("Staying on the original version. {error:#}");
            false
        }
    }
}

pub(crate) fn confirm_started() {
    let Ok(digest) = std::env::var(HANDOFF) else {
        return;
    };
    let Some(file) = crate::session_file() else {
        return;
    };
    let root = file.with_file_name("updates");
    if let Ok(Some(choice)) = read_choice(&root)
        && choice.digest == digest
        && let Ok(current) = running()
        && fs::canonicalize(choice.executable(&root)).ok() == Some(current)
        && let Ok(mut marker) = input(&root.join(STARTING))
        && marker.metadata().is_ok_and(|m| m.len() == 64)
        && std::io::read_to_string((&mut marker).take(65))
            .ok()
            .as_ref()
            == Some(&digest)
    {
        let _ = remove(&root, STARTING);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preference_is_scoped_verified_and_reversible() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let original = root.join("launcher.exe");
        fs::write(&original, b"original")?;
        let stage = root.join("v98.0.0");
        fs::create_dir(&stage)?;
        let target = stage.join("vClothTool.exe");
        fs::write(&target, b"update")?;
        let backup = stage.join("rollback.exe");
        fs::copy(&original, &backup)?;
        let choice = Choice {
            original: original.clone(),
            original_digest: transfer(&original, None, None)?,
            version: "98.0.0".into(),
            digest: transfer(&target, None, None)?,
            rollback_digest: transfer(&backup, None, None)?,
        };
        assert!(read_choice(root)?.is_none());
        choice.save(root)?;
        let choice = read_choice(root)?.unwrap();
        let checked = || choice.launch_target(root, &original);
        assert_eq!(checked()?.as_ref(), Some(&target));
        assert!(choice.launch_target(root, &target)?.is_none());
        assert!(choice.launch_target(root, &backup)?.is_none());
        fs::write(root.join(STARTING), b"unfinished")?;
        assert!(checked().is_err());
        choice.save(root)?;
        assert!(checked()?.is_some());
        for path in [&original, &target, &backup] {
            let bytes = fs::read(path)?;
            fs::write(path, b"changed")?;
            assert!(checked().is_err());
            fs::write(path, bytes)?;
        }
        deactivate(root)?;
        assert!(read_choice(root)?.is_none());
        assert_eq!(fs::read(target)?, b"update");
        assert_eq!(fs::read(backup)?, b"original");
        Ok(())
    }
}
