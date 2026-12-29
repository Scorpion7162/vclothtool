use super::{compare_bytes, publish_directory, store};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use tempfile::{NamedTempFile, TempDir, TempPath};
use uuid::Uuid;

// Keep the lease outside the project. Neither a folder name nor a file in
// an imported archive should be able to nominate a directory for deletion.
pub(crate) struct ImportStage {
    dir: TempDir,
    lease: Option<NamedTempFile>,
    destination: PathBuf,
}

impl ImportStage {
    pub(crate) fn new(dest: &Path) -> Result<Self> {
        Self::prepare(dest, false)
    }

    pub(crate) fn archive(dest: &Path) -> Result<Self> {
        Self::prepare(dest, true)
    }

    fn prepare(dest: &Path, archive: bool) -> Result<Self> {
        // Archive and resource import can run under a fresh private directory.
        // Use the original target to find matching work on the next attempt.
        let destination =
            crate::progress::staging_destination().unwrap_or(std::path::absolute(dest)?);
        let parent = destination.parent().context("Missing destination parent")?;
        let id = Uuid::new_v4();
        let dir = tempfile::Builder::new()
            .prefix(&stage_name(id))
            .rand_bytes(0)
            .tempdir_in(parent)?;
        // A read-only profile must not prevent imports. Normal cancellation
        // still drops the TempDir even when crash recovery isn't available.
        let lease = crate::session_file().and_then(|p| {
            register(
                &p.with_file_name("imports"),
                id,
                dir.path(),
                &destination,
                archive,
            )
            .ok()
        });
        Ok(Self {
            dir,
            lease,
            destination,
        })
    }

    pub(crate) fn path(&self) -> &Path {
        self.dir.path()
    }

    pub(crate) fn into_scratch(self) -> (TempDir, Option<NamedTempFile>) {
        (self.dir, self.lease)
    }

    pub(crate) fn reclaim(&self, copy_root: &Path) {
        if let Some(profile) = self.lease.as_ref().and_then(|lease| lease.path().parent()) {
            reap(profile, &self.destination, copy_root);
        }
    }

    pub(crate) fn publish(self, dest: &Path) -> Result<()> {
        publish_directory(self.path(), dest)?;
        // The folder moved. Don't let TempDir delete a replacement at its old path.
        let _ = self.dir.keep();
        if dest == self.destination
            && let Some(lease) = self.lease
            && let Some(profile) = lease.path().parent()
        {
            reap(profile, &self.destination, dest);
        }
        Ok(())
    }
}

// The random nonce stays in the user's profile. Derive the only possible
// sibling name from it rather than following a path from a stale receipt.
fn stage_name(id: Uuid) -> String {
    let hash = format!("{:x}", Sha256::digest(id.as_bytes()));
    format!(".vci-{}", &hash[..24])
}

pub(super) fn is_private(name: &std::ffi::OsStr) -> bool {
    name.as_encoded_bytes()
        .strip_prefix(b".vci-")
        .is_some_and(|id| id.len() == 24 && id.iter().all(u8::is_ascii_hexdigit))
}

// Keep ancestors pinned until their checked descendants have been removed.
// This prevents a concurrent rename or junction swap during a long retry.
#[cfg(windows)]
fn pin_directory(path: &Path, expected: &fs::Metadata) -> Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    let file = File::options()
        .read(true)
        .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE).0)
        .open(path)?;
    let now = file.metadata()?;
    store::check_link(path, &now)?;
    ensure!(
        now.is_dir() && now.created()? == expected.created()?,
        "Stage changed"
    );
    Ok(file)
}

fn receipt(stage: &Path, dest: &Path, archive: bool) -> Result<Vec<u8>> {
    let meta = store::unlinked(stage)?.context("Missing import stage")?;
    ensure!(meta.is_dir(), "Expected a private folder");
    Ok(serde_json::to_vec(&(
        stage,
        meta.created()?,
        dest,
        archive,
    ))?)
}

fn register(
    profile: &Path,
    id: Uuid,
    stage: &Path,
    dest: &Path,
    archive: bool,
) -> Result<NamedTempFile> {
    fs::create_dir_all(profile)?;
    store::unlinked(profile)?;
    let marker = profile.join(id.to_string());
    let mut file = File::create_new(&marker)?;
    let path = TempPath::try_from_path(marker)?;
    file.try_lock()?;
    file.write_all(&receipt(stage, dest, archive)?)?;
    Ok(NamedTempFile::from_parts(file, path))
}

fn reap(profile: &Path, dest: &Path, copy_root: &Path) {
    let (Some(parent), Ok(entries)) = (dest.parent(), fs::read_dir(profile)) else {
        return;
    };
    for entry in entries.flatten() {
        if let Some(id) = entry
            .file_name()
            .to_str()
            .and_then(|n| n.parse::<Uuid>().ok())
        {
            let _ = remove_duplicate(&entry.path(), &parent.join(stage_name(id)), dest, copy_root);
        }
    }
}

fn remove_duplicate(marker: &Path, stage: &Path, dest: &Path, copy_root: &Path) -> Result<()> {
    ensure!(
        store::unlinked(marker)?.is_some_and(|m| m.is_file()),
        "Invalid lease"
    );
    let file = File::options().read(true).write(true).open(marker)?;
    file.try_lock()?;
    let expected = receipt(stage, dest, copy_root != dest)?;
    let mut actual = Vec::new();
    (&file)
        .take(expected.len() as u64 + 1)
        .read_to_end(&mut actual)?;
    ensure!(
        expected == actual && !same_file::is_same_file(stage, copy_root)?,
        "Unrelated stage"
    );

    // Workers reserve filenames before writing. A killed writer can leave
    // zero bytes or a prefix. Compare every surviving byte against the retry.
    let mut paths = Vec::new();
    for entry in walkdir::WalkDir::new(stage).follow_root_links(false) {
        let path = entry?.into_path();
        crate::progress::checkpoint()?;
        let relative = path.strip_prefix(stage)?;
        // The outer desktop stage keeps the final project folder name.
        let relative = if copy_root == dest {
            relative
                .strip_prefix(dest.file_name().context("Missing project name")?)
                .unwrap_or(relative)
        } else {
            relative
        };
        let copy = copy_root.join(relative);
        let old = store::unlinked(&path)?.context("Stage changed")?;
        let new = store::unlinked(&copy)?.context("Retry changed")?;
        if old.is_dir() {
            ensure!(new.is_dir(), "Unexpected folder");
        } else {
            ensure!(
                old.is_file() && new.is_file() && compare_bytes(&path, &copy, true)?,
                "Changed file"
            );
        }
        #[cfg(windows)]
        let guard = old
            .is_dir()
            .then(|| pin_directory(&path, &old))
            .transpose()?;
        #[cfg(not(windows))]
        let guard = None::<File>;
        paths.push((path, old, guard));
    }
    // Never recursively remove an unchecked child that appeared during validation.
    for (path, old, guard) in paths.into_iter().rev() {
        let now = store::unlinked(&path)?.context("Stage changed")?;
        ensure!(now.created()? == old.created()?, "Stage changed");
        if old.is_dir() {
            drop(guard);
            fs::remove_dir(path)?;
        } else {
            ensure!(
                now.is_file() && now.len() == old.len() && now.modified()? == old.modified()?,
                "Stage changed"
            );
            fs::remove_file(path)?;
        }
    }
    fs::remove_file(marker)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_only_reaps_an_unlocked_verified_duplicate() -> Result<()> {
        let root = tempfile::tempdir()?;
        let profile = root.path().join("profile");
        let dest = root.path().join("published");
        let id = Uuid::new_v4();
        let stage = root.path().join(stage_name(id));
        for dir in [&stage, &dest] {
            fs::create_dir_all(dir.join("pack.vcloth.assets/0"))?;
            fs::write(dir.join("pack.vcloth.assets/0/coat.ydd"), b"copy")?;
        }
        let lease = register(&profile, id, &stage, &dest, false)?;
        reap(&profile, &dest, &dest);
        assert!(stage.is_dir(), "Active importer lost its files");
        let (file, marker) = lease.keep()?;
        drop(file);
        let unrelated = root.path().join("another");
        fs::create_dir(&unrelated)?;
        reap(&profile, &unrelated, &unrelated);
        assert!(stage.is_dir() && marker.exists());
        let model = stage.join("pack.vcloth.assets/0/coat.ydd");
        fs::write(&model, b"edit")?;
        reap(&profile, &dest, &dest);
        assert_eq!(fs::read(&model)?, b"edit");
        fs::write(&model, b"co")?;
        fs::write(stage.join("notes.txt"), b"keep")?;
        reap(&profile, &dest, &dest);
        assert!(model.exists() && marker.exists());
        fs::remove_file(stage.join("notes.txt"))?;
        let original = fs::read(&marker)?;
        fs::write(&marker, b"bad receipt")?;
        reap(&profile, &dest, &dest);
        assert!(model.exists());
        fs::write(&marker, original)?;
        reap(&profile, &dest, &dest);
        assert!(!stage.exists() && !marker.exists());
        assert_eq!(
            fs::read(dest.join("pack.vcloth.assets/0/coat.ydd"))?,
            b"copy"
        );
        Ok(())
    }

    #[test]
    fn interrupted_import_never_follows_linked_subfolders() -> Result<()> {
        let root = tempfile::tempdir()?;
        let profile = root.path().join("profile");
        let dest = root.path().join("published");
        let id = Uuid::new_v4();
        let stage = root.path().join(stage_name(id));
        fs::create_dir(&stage)?;
        fs::create_dir_all(dest.join("assets"))?;
        fs::write(dest.join("assets/coat.ydd"), b"original")?;
        let alias = stage.join("assets");
        #[cfg(windows)]
        if let Err(error) = std::os::windows::fs::symlink_dir(dest.join("assets"), &alias) {
            if error.raw_os_error() == Some(1314) {
                return Ok(()); // Windows account lacks symlink privilege.
            }
            return Err(error.into());
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(dest.join("assets"), &alias)?;
        let (file, marker) = register(&profile, id, &stage, &dest, false)?.keep()?;
        drop(file);
        reap(&profile, &dest, &dest);
        assert!(alias.is_symlink() && marker.exists());
        assert_eq!(fs::read(dest.join("assets/coat.ydd"))?, b"original");
        Ok(())
    }
}
