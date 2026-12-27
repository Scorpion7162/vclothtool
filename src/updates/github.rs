use super::*;
use std::process::Command;

const REPO: &str = "Scorpion7162/vclothtool";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
}

impl Release {
    fn newer(&self, current: &str) -> Result<Option<(&Asset, &str)>> {
        let tag = self
            .tag_name
            .strip_prefix('v')
            .context("Expected a version tag")?;
        if version(tag)? <= version(current)? {
            return Ok(None);
        }
        let name = format!("vclothtool-v{tag}-windows-x64.exe");
        let asset = self
            .assets
            .iter()
            .find(|a| a.name == name)
            .context("Missing Windows executable")?;
        ensure!(
            (1..=2_147_483_648).contains(&asset.size),
            "Invalid installer size"
        );
        let pin = asset
            .digest
            .as_deref()
            .and_then(|s| s.strip_prefix("sha256:"))
            .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .context("Missing GitHub SHA-256 digest")?;
        Ok(Some((asset, pin)))
    }
}

#[cfg(windows)]
fn get(host: &str, route: &str, limit: u64, out: &mut impl Write) -> Result<u64> {
    use std::{ffi::c_void, ptr};
    use windows::{
        Win32::Networking::WinHttp::*,
        core::{HSTRING, PCWSTR, w},
    };

    struct Handle(*mut c_void);
    impl Handle {
        fn checked(raw: *mut c_void) -> Result<Self> {
            if raw.is_null() {
                return Err(std::io::Error::last_os_error().into());
            }
            Ok(Self(raw))
        }
    }
    impl Drop for Handle {
        fn drop(&mut self) {
            // Each handle is owned once, and children drop before their parent.
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }

    // Synchronous WinHTTP calls run on the worker. The strings and buffers
    // remain live for each call. Keep Windows certificate and redirect checks.
    unsafe {
        let session = Handle::checked(WinHttpOpen(
            w!("vClothTool"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 5000, 8000, 15000, 30000)?;
        let connection = Handle::checked(WinHttpConnect(session.0, &HSTRING::from(host), 443, 0))?;
        let request = Handle::checked(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            &HSTRING::from(route),
            PCWSTR::null(),
            PCWSTR::null(),
            ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, ptr::null_mut())?;
        let mut status = 0u32;
        let mut size = 4;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(ptr::from_mut(&mut status).cast()),
            &mut size,
            ptr::null_mut(),
        )?;
        ensure!(
            status == 200,
            "GitHub returned HTTP {status}. Please try again later."
        );
        let mut buffer = vec![0u8; 64 * 1024];
        let mut total = 0u64;
        loop {
            let mut count = 0;
            WinHttpReadData(
                request.0,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut count,
            )?;
            if count == 0 {
                return Ok(total);
            }
            total += u64::from(count);
            ensure!(total <= limit, "GitHub response exceeds the expected size");
            out.write_all(&buffer[..count as usize])?;
        }
    }
}

#[cfg(not(windows))]
fn get(_: &str, _: &str, _: u64, _: &mut impl Write) -> Result<u64> {
    bail!("The updater runs on Windows only")
}

fn latest() -> Result<Release> {
    let mut data = Vec::new();
    get(
        "api.github.com",
        &format!("/repos/{REPO}/releases/latest"),
        2 << 20,
        &mut data,
    )?;
    Ok(serde_json::from_slice(&data)?)
}

fn download(stage: &Path, tag: &str, asset: &Asset, pin: &str) -> Result<std::path::PathBuf> {
    let path = stage.join(&asset.name);
    let route = format!("/{REPO}/releases/download/{tag}/{}", asset.name);
    let bytes = get(
        "github.com",
        &route,
        asset.size,
        &mut File::create_new(&path)?,
    )?;
    ensure!(bytes == asset.size, "Incomplete GitHub update download");
    transfer(&path, None, Some(pin))?;
    Ok(path)
}

pub(crate) enum Check {
    Message(String),
    Ready(Pending),
}

pub(crate) struct Pending {
    stage: tempfile::TempDir,
    target: std::path::PathBuf,
    source: std::path::PathBuf,
    digest: String,
}

const RESTART: &str = "VCLOTH_RESTART_ID";

fn marker(id: &str) -> Result<std::path::PathBuf> {
    let id = uuid::Uuid::parse_str(id)?;
    Ok(crate::session_file()
        .context("Missing settings directory")?
        .with_file_name(format!("restart-{id}.ready")))
}

// The old editor stays alive until the replacement has opened its window.
pub(crate) fn confirm_restart() {
    if let Ok(id) = std::env::var(RESTART)
        && let Ok(path) = marker(&id)
    {
        let _ = File::create_new(path);
    }
}

fn restart(target: &Path) -> Result<()> {
    let id = uuid::Uuid::new_v4().to_string();
    let ready = marker(&id)?;
    fs::create_dir_all(ready.parent().context("Missing settings directory")?)?;
    let mut child = Command::new(target).env(RESTART, id).spawn()?;
    let start = std::time::Instant::now();
    loop {
        ensure!(
            child.try_wait()?.is_none(),
            "Updated editor exited during startup"
        );
        if ready.is_file() {
            let _ = fs::remove_file(ready);
            return Ok(());
        }
        if start.elapsed().as_secs() >= 60 {
            let _ = child.kill();
            let _ = child.wait();
            bail!("Updated editor did not finish starting");
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

impl Pending {
    pub(crate) fn install(self) -> Result<()> {
        self.replace(restart)
    }

    fn replace(self, run: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
        transfer(&self.source, None, Some(&self.digest))?;
        let previous = self.stage.path().join("previous.exe");
        // Both moves stay on the install volume. Windows allows renaming a
        // running image but cannot overwrite it while it is still mapped.
        fs::rename(&self.target, &previous)
            .context("Cannot move the running executable. Check folder permissions.")?;
        let result = fs::rename(&self.source, &self.target)
            .map_err(anyhow::Error::from)
            .and_then(|_| run(&self.target));
        if let Err(err) = result {
            if let Err(restore) = fs::rename(&previous, &self.target) {
                let _ = self.stage.keep();
                bail!(
                    "{err:#}. Restore failed ({restore}). Previous version: {}",
                    previous.display()
                );
            }
            return Err(err.context("Update failed. The previous version was restored"));
        }
        // Retain the old executable for manual recovery after a successful swap.
        let _ = self.stage.keep();
        Ok(())
    }
}

pub(crate) fn check(startup: bool) -> Result<Check> {
    static CHECK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let Ok(_guard) = CHECK.try_lock() else {
        return Ok(Check::Message("Already checking for updates.".into()));
    };
    let current = env!("CARGO_PKG_VERSION");
    let release = match latest() {
        Err(_) if startup => return Ok(Check::Message(String::new())),
        result => result.context("Could not check GitHub for updates")?,
    };
    let Some((asset, pin)) = release.newer(current)? else {
        return Ok(Check::Message(format!("v{current} is up to date.")));
    };
    if rfd::MessageDialog::new()
        .set_title("vClothTool update")
        .set_description(format!(
            "vClothTool {} is available. Update now?",
            release.tag_name
        ))
        .set_buttons(rfd::MessageButtons::YesNo)
        .show()
        != rfd::MessageDialogResult::Yes
    {
        return Ok(Check::Message("Update cancelled.".into()));
    }
    ensure!(
        std::env::var_os("VCLOTH_ORIGINAL").is_none(),
        "Switch to the original launcher before updating a pinned private build."
    );
    let target = std::env::current_exe()?;
    local(&target)?;
    let dir = target.parent().context("Missing application folder")?;
    let stage = tempfile::Builder::new()
        .prefix(".vcloth-update-")
        .tempdir_in(dir)
        .context("The application folder is not writable")?;
    let source = download(stage.path(), &release.tag_name, asset, pin)?;
    Ok(Check::Ready(Pending {
        stage,
        target,
        source,
        digest: pin.to_owned(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg(windows)]
    #[ignore = "Downloads the public release executable without running it"]
    fn public_update_without_login() -> Result<()> {
        let release = latest()?;
        let (asset, pin) = release.newer("0.0.0")?.context("Missing release")?;
        let stage = tempfile::tempdir()?;
        let path = download(stage.path(), &release.tag_name, asset, pin)?;
        assert_eq!(fs::metadata(path)?.len(), asset.size);
        Ok(())
    }

    #[test]
    fn github_requires_newer_matching_executable_and_digest() -> Result<()> {
        let mut release = Release {
            tag_name: "v1.10.0".into(),
            assets: vec![Asset {
                name: "vclothtool-v1.10.0-windows-x64.exe".into(),
                size: 12,
                digest: Some(format!("sha256:{}", "a".repeat(64))),
            }],
        };
        assert!(release.newer("1.9.0")?.is_some());
        assert!(release.newer("1.10.0")?.is_none());
        assert!(release.newer("2.0.0")?.is_none());
        release.assets[0].digest = None;
        assert!(release.newer("1.9.0").is_err());
        release.tag_name = "v1.11.0".into();
        assert!(release.newer("1.9.0").is_err());
        release.tag_name = "v../setup".into();
        assert!(release.newer("1.9.0").is_err());
        Ok(())
    }
    fn staged(target: &Path) -> Result<Pending> {
        let stage = tempfile::tempdir_in(target.parent().unwrap())?;
        let source = stage.path().join("incoming.exe");
        fs::write(&source, b"new version")?;
        let digest = transfer(&source, None, None)?;
        Ok(Pending {
            stage,
            target: target.into(),
            source,
            digest,
        })
    }

    #[test]
    fn failed_start_and_changed_download_leave_original() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let target = dir.path().join("Cloth Tool.exe");
        fs::write(&target, b"original")?;
        let update = staged(&target)?;
        fs::write(&update.source, b"tampered")?;
        assert!(update.replace(|_| panic!()).is_err());
        assert_eq!(fs::read(&target)?, b"original");
        assert!(staged(&target)?.install().is_err());
        assert_eq!(fs::read(&target)?, b"original");
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn swaps_live_windows_image() -> Result<()> {
        let exe = std::env::current_exe()?;
        let dir = tempfile::tempdir()?;
        if exe.file_name().unwrap() == "vcloth-live-swap-test.exe"
            && std::env::var_os("VCLOTH_TEST_SWAP").is_some()
        {
            let original = fs::metadata(&exe)?.len();
            let update = staged(&exe)?;
            let backup = update.stage.path().join("previous.exe");
            update.replace(|p| {
                assert_eq!(fs::read(p)?, b"new version");
                Ok(())
            })?;
            assert_eq!(fs::metadata(backup)?.len(), original);
            return Ok(());
        }
        let copy = dir.path().join("vcloth-live-swap-test.exe");
        fs::copy(exe, &copy)?;
        let output = Command::new(&copy)
            .env("VCLOTH_TEST_SWAP", "1")
            .arg("swaps_live_windows_image")
            .output()?;
        ensure!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        assert_eq!(fs::read(copy)?, b"new version");
        Ok(())
    }
}
