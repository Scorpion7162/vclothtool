use super::{PRESET_UPDATE, digest, folder, path};
use anyhow::{Context, Result, ensure};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct Rename {
    project: PathBuf,
    directory: PathBuf,
    current: String,
    alternate: String,
    expected: String,
}

pub(crate) fn rename(project: &Path, old: &str, new: &str, expected: &str) -> Result<Rename> {
    let _update = PRESET_UPDATE
        .lock()
        .map_err(|_| anyhow::anyhow!("Outfit update lock failed"))?;
    let project = std::path::absolute(project)?;
    let directory = folder(&project)?.canonicalize()?;
    let edit = Rename {
        project,
        directory,
        current: new.into(),
        alternate: old.into(),
        expected: expected.into(),
    };
    edit.move_preset(old, new)?;
    Ok(edit)
}

impl Rename {
    pub(crate) fn exchange(&mut self, project: &Path) -> Result<()> {
        let _update = PRESET_UPDATE
            .lock()
            .map_err(|_| anyhow::anyhow!("Outfit update lock failed"))?;
        ensure!(
            std::path::absolute(project)? == self.project
                && folder(project)?.canonicalize()? == self.directory,
            "This rename belongs to another project"
        );
        self.move_preset(&self.current, &self.alternate)?;
        std::mem::swap(&mut self.current, &mut self.alternate);
        Ok(())
    }

    pub(crate) fn summary(&self) -> String {
        format!("Rename outfit · {} → {}", self.current, self.alternate)
    }

    pub(crate) fn name(&self) -> &str {
        &self.current
    }

    fn move_preset(&self, from: &str, to: &str) -> Result<()> {
        let source = path(&self.project, from)?;
        let target = path(&self.project, to)?;
        ensure!(
            from.to_lowercase() != to.to_lowercase(),
            "Choose a different outfit name"
        );
        let source_name = source.file_name().context("Missing source outfit name")?;
        let target_name = target.file_name().context("Missing target outfit name")?;
        let target_folded = to.to_lowercase() + ".voutfit";
        let mut found_source = false;
        for entry in fs::read_dir(&self.directory)? {
            let entry = entry?;
            let name = entry.file_name();
            found_source |= name == source_name;
            ensure!(
                name.to_str()
                    .is_none_or(|name| name.to_lowercase() != target_folded),
                "An outfit already uses that name"
            );
        }
        ensure!(found_source, "The original outfit name no longer exists");
        ensure!(
            digest(&source)? == self.expected,
            "This outfit changed. Open it again before renaming."
        );
        move_noclobber(
            &self.directory.join(source_name),
            &self.directory.join(target_name),
        )
        .context("Could not rename the outfit")?;
        Ok(())
    }
}

#[cfg(windows)]
fn move_noclobber(source: &Path, target: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileW(existing: *const u16, new: *const u16) -> i32;
    }

    let wide = |path: &Path| {
        path.as_os_str()
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>()
    };
    let source = wide(source);
    let target = wide(target);
    // Both buffers are NUL-terminated and live for the duration of the call.
    if unsafe { MoveFileW(source.as_ptr(), target.as_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(windows))]
fn move_noclobber(source: &Path, target: &Path) -> io::Result<()> {
    fs::hard_link(source, target)?;
    if let Err(error) = fs::remove_file(source) {
        fs::remove_file(target)?;
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rename_undo_redo_preserves_bytes() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let project = tmp.path().join("demo.vcloth");
        fs::create_dir(folder(&project)?)?;
        let old = path(&project, "Work")?;
        let new = path(&project, "Evening")?;
        fs::write(&old, b"outfit")?;

        let mut edit = rename(&project, "Work", "Evening", &digest(&old)?)?;
        let check = |edit: &Rename, name: &str, present: &Path, absent: &Path| -> Result<()> {
            assert_eq!(edit.name(), name);
            assert_eq!(fs::read(present)?, b"outfit");
            assert!(!absent.try_exists()?);
            Ok(())
        };
        check(&edit, "Evening", &new, &old)?;
        edit.exchange(&project)?;
        check(&edit, "Work", &old, &new)?;
        edit.exchange(&project)?;
        check(&edit, "Evening", &new, &old)?;
        Ok(())
    }

    #[test]
    fn rename_rejects_stale_conflicting_and_aliased_paths() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let project = tmp.path().join("demo.vcloth");
        fs::create_dir(folder(&project)?)?;
        let old = path(&project, "Work")?;
        let new = path(&project, "Evening")?;
        fs::write(&old, b"outfit")?;
        let expected = digest(&old)?;

        assert!(rename(&project, "Work", "Evening", "stale").is_err());
        assert!(rename(&project, "Work", "work", &expected).is_err());
        assert!(rename(&project, "Work", "../escape", &expected).is_err());
        assert!(rename(&project, "work", "Evening", &expected).is_err());
        fs::write(&new, b"occupied")?;
        assert!(rename(&project, "Work", "Evening", &expected).is_err());
        assert_eq!(fs::read(&new)?, b"occupied");
        fs::remove_file(&new)?;

        let mut edit = rename(&project, "Work", "Evening", &expected)?;
        assert!(edit.exchange(&tmp.path().join("other.vcloth")).is_err());
        fs::write(&old, b"occupied")?;
        assert!(edit.exchange(&project).is_err());
        assert_eq!(fs::read(&old)?, b"occupied");
        fs::remove_file(&old)?;
        fs::write(&new, b"changed")?;
        assert!(edit.exchange(&project).is_err());
        assert_eq!(edit.name(), "Evening");
        assert_eq!(fs::read(&new)?, b"changed");
        assert!(!old.try_exists()?);
        Ok(())
    }
}
