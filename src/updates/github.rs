use super::*;
use std::process::{Command, Stdio};

const REPO: &str = "Scorpion7162/vclothtool";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    id: u64,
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

fn api(route: &str) -> Result<Command> {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let root = std::env::var_os("ProgramFiles").context("Missing Program Files")?;
        let mut cmd = Command::new(Path::new(&root).join("GitHub CLI/gh.exe"));
        cmd.creation_flags(0x08000000);
        cmd
    };
    #[cfg(not(windows))]
    let mut cmd = Command::new("gh");
    cmd.args([
        "api",
        "--hostname",
        "github.com",
        &format!("repos/{REPO}/releases/{route}"),
    ])
    .env("GH_PROMPT_DISABLED", "1")
    .env("GH_NO_UPDATE_NOTIFIER", "1")
    .stdin(Stdio::null());
    Ok(cmd)
}

pub(crate) fn check(root: &Path) -> Result<String> {
    let current = env!("CARGO_PKG_VERSION");
    let response = api("latest")?
        .output()
        .context("Install GitHub CLI and run gh auth login")?;
    ensure!(
        response.status.success(),
        "Cannot read the private GitHub release. Check your connection and gh auth status."
    );
    let release: Release = serde_json::from_slice(&response.stdout)?;
    let Some((asset, pin)) = release.newer(current)? else {
        return Ok(format!("v{current} is up to date."));
    };
    if rfd::MessageDialog::new().set_title("Update vClothTool")
        .set_description(format!("Download and run the Windows installer for {} from {REPO}? You have v{current}. Save your work and close the editor before continuing in Setup. Portable copies stay unchanged.",release.tag_name))
        .set_buttons(rfd::MessageButtons::YesNo).show() != rfd::MessageDialogResult::Yes {
        return Ok("Update cancelled.".into());
    }
    local(root)?;
    fs::create_dir_all(root)?;
    let stage = tempfile::tempdir_in(root)?;
    let path = stage.path().join(&asset.name);
    let file = File::create_new(&path)?;
    let status = api(&format!("assets/{}", asset.id))?
        .args(["-H", "Accept: application/octet-stream"])
        .stdout(file)
        .status()?;
    ensure!(
        status.success() && fs::metadata(&path)?.len() == asset.size,
        "Incomplete GitHub installer download"
    );
    transfer(&path, None, Some(pin))?;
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
    fn github_requires_newer_matching_setup_and_digest() -> Result<()> {
        let mut release = Release {
            tag_name: "v1.10.0".into(),
            assets: vec![Asset {
                id: 3,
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
