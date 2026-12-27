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
        let name = format!("vclothtool-v{tag}-windows-x64-setup.exe");
        let asset = self
            .assets
            .iter()
            .find(|a| a.name == name)
            .context("Missing Windows installer")?;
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
    bail!("The installer runs on Windows only")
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
    ensure!(bytes == asset.size, "Incomplete GitHub installer download");
    transfer(&path, None, Some(pin))?;
    Ok(path)
}

pub(crate) fn check(root: &Path, startup: bool) -> Result<String> {
    static CHECK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let Ok(_guard) = CHECK.try_lock() else {
        return Ok("Already checking for updates.".into());
    };
    let current = env!("CARGO_PKG_VERSION");
    let release = match latest() {
        Err(_) if startup => return Ok(String::new()),
        result => result.context("Could not check GitHub for updates")?,
    };
    let Some((asset, pin)) = release.newer(current)? else {
        return Ok(format!("v{current} is up to date."));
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
        return Ok("Update cancelled.".into());
    }
    local(root)?;
    fs::create_dir_all(root)?;
    let stage = tempfile::tempdir_in(root)?;
    let path = download(stage.path(), &release.tag_name, asset, pin)?;
    let mut setup = Command::new(&path).current_dir(stage.path()).spawn()?;
    // Setup must outlive the editor. Remove the download if Setup exits first.
    std::thread::spawn(move || {
        let _ = setup.wait();
        drop(stage);
    });
    Ok(format!(
        "Started verified {} installer. Save your work and close vClothTool.",
        release.tag_name
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg(windows)]
    #[ignore = "Downloads the public release installer without running it"]
    fn public_installer_without_login() -> Result<()> {
        let release = latest()?;
        let (asset, pin) = release.newer("0.0.0")?.context("Missing release")?;
        let stage = tempfile::tempdir()?;
        let path = download(stage.path(), &release.tag_name, asset, pin)?;
        assert_eq!(fs::metadata(path)?.len(), asset.size);
        Ok(())
    }

    #[test]
    fn github_requires_newer_matching_setup_and_digest() -> Result<()> {
        let mut release = Release {
            tag_name: "v1.10.0".into(),
            assets: vec![Asset {
                name: "vclothtool-v1.10.0-windows-x64-setup.exe".into(),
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
}
