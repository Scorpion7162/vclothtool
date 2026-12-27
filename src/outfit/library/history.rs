use super::{NamedTempFile, PRESET_UPDATE, digest, directory, path, unlinked};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Seek};
use std::path::{Path, PathBuf};
use std::sync::MutexGuard;

#[derive(Debug)]
pub(crate) struct Change {
    project: PathBuf,
    name: String,
    expected: Option<String>,
    alternate: Option<File>,
}

fn lock() -> Result<MutexGuard<'static, ()>> {
    PRESET_UPDATE
        .lock()
        .map_err(|_| anyhow::anyhow!("Outfit update lock failed"))
}

fn project_path(project: &Path) -> Result<PathBuf> {
    ensure!(
        unlinked(project)?.is_none_or(|metadata| metadata.is_file()),
        "Expected a project file"
    );
    let parent = project
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    let parent = parent.unwrap_or_else(|| Path::new(".")).canonicalize()?;
    Ok(parent.join(project.file_name().context("Missing project filename")?))
}

fn check(target: &Path, expected: Option<&str>) -> Result<()> {
    let actual = unlinked(target)?
        .map(|metadata| {
            ensure!(metadata.is_file(), "Expected an outfit file");
            digest(target)
        })
        .transpose()?;
    ensure!(actual.as_deref() == expected, "This outfit changed on disk");
    Ok(())
}

fn snapshot(target: &Path, expected: Option<&str>) -> Result<Option<File>> {
    check(target, expected)?;
    let Some(expected) = expected else {
        return Ok(None);
    };
    let mut copy = tempfile::tempfile()?;
    io::copy(&mut File::open(target)?, &mut copy)?;
    ensure!(
        file_digest(&mut copy)? == expected,
        "This outfit changed on disk"
    );
    Ok(Some(copy))
}

fn file_digest(file: &mut File) -> Result<String> {
    file.rewind()?;
    let mut hash = Sha256::new();
    io::copy(file, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

fn install(
    project: &Path,
    name: &str,
    expected: Option<&str>,
    replacement: Option<&mut File>,
) -> Result<Option<String>> {
    let revision = if let Some(source) = replacement {
        let mut staged = NamedTempFile::new_in(directory(project)?)?;
        source.rewind()?;
        io::copy(source, staged.as_file_mut())?;
        staged.as_file().sync_all()?;
        let revision = file_digest(staged.as_file_mut())?;
        let target = path(project, name)?;
        check(&target, expected)?;
        if expected.is_some() {
            staged.persist(target)?;
        } else {
            staged.persist_noclobber(target)?;
        }
        Some(revision)
    } else {
        let target = path(project, name)?;
        check(&target, expected)?;
        fs::remove_file(target)?;
        None
    };
    Ok(revision)
}

pub(crate) fn publish(
    project: &Path,
    name: &str,
    mut staged: NamedTempFile,
    expected: Option<&str>,
) -> Result<Change> {
    let _update = lock()?;
    let project = project_path(project)?;
    let alternate = snapshot(&path(&project, name)?, expected)?;
    let expected = install(&project, name, expected, Some(staged.as_file_mut()))?;
    Ok(Change {
        project,
        name: name.to_owned(),
        expected,
        alternate,
    })
}

pub(crate) fn delete(project: &Path, name: &str, expected: &str) -> Result<Change> {
    let _update = lock()?;
    let project = project_path(project)?;
    let alternate = snapshot(&path(&project, name)?, Some(expected))?;
    let expected = install(&project, name, Some(expected), None)?;
    Ok(Change {
        project,
        name: name.to_owned(),
        expected,
        alternate,
    })
}

impl Change {
    // Store the original bytes verbatim. A deleted look may be incomplete or
    // use an older format, and the journal already checksums each step.
    pub(crate) fn write_history(&self, mut out: impl io::Write) -> Result<()> {
        let header = (
            &self.project,
            &self.name,
            &self.expected,
            self.alternate.is_some(),
        );
        out.write_all(&serde_json::to_vec(&header)?)?;
        out.write_all(b"\n")?;
        if let Some(mut source) = self.alternate.as_ref() {
            source.rewind()?;
            io::copy(&mut source, &mut out)?;
        }
        Ok(())
    }

    pub(crate) fn read_history(raw: &[u8]) -> Result<Self> {
        let mut parts = raw.splitn(2, |b| *b == b'\n');
        let (project, name, expected, present): (PathBuf, String, Option<String>, bool) =
            serde_json::from_slice(parts.next().unwrap())?;
        let bytes = parts.next().context("Missing outfit history data")?;
        let alternate = if present {
            let mut file = tempfile::tempfile()?;
            io::copy(&mut &bytes[..], &mut file)?;
            Some(file)
        } else {
            ensure!(
                bytes.is_empty() && expected.is_some(),
                "Invalid outfit history"
            );
            None
        };
        Ok(Self {
            project,
            name,
            expected,
            alternate,
        })
    }

    pub(crate) fn exchange(&mut self, project: &Path) -> Result<()> {
        let _update = lock()?;
        ensure!(
            project_path(project)? == self.project,
            "Outfit belongs to another project"
        );
        let expected = self.expected.as_deref();
        let alternate = snapshot(&path(&self.project, &self.name)?, expected)?;
        self.expected = install(&self.project, &self.name, expected, self.alternate.as_mut())?;
        self.alternate = alternate;
        Ok(())
    }

    pub(crate) fn summary(&self) -> String {
        let action = match (&self.expected, &self.alternate) {
            (None, _) => "Restore",
            (_, None) => "Remove",
            _ => "Replace",
        };
        format!("{action} outfit · {}", self.name)
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn staged(bytes: &[u8]) -> Result<NamedTempFile> {
        let mut file = NamedTempFile::new()?;
        file.write_all(bytes)?;
        Ok(file)
    }

    #[test]
    fn create_update_and_delete_round_trip() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let project = dir.path().join("demo.vcloth");
        let target = path(&project, "Work")?;
        let original = b"original\0bytes";
        let updated = b"updated\xffbytes";
        let mut create = publish(&project, "Work", staged(original)?, None)?;
        assert_eq!(create.name(), "Work");
        assert_eq!(create.summary(), "Remove outfit · Work");
        create.exchange(&project)?;
        assert_eq!(create.summary(), "Restore outfit · Work");
        assert!(!target.try_exists()?);
        create.exchange(&project)?;
        assert_eq!(fs::read(&target)?, original);

        let mut update = publish(&project, "Work", staged(updated)?, Some(&digest(&target)?))?;
        assert_eq!(fs::read(&target)?, updated);
        assert_eq!(update.summary(), "Replace outfit · Work");
        update.exchange(&project)?;
        assert_eq!(fs::read(&target)?, original);
        update.exchange(&project)?;
        assert_eq!(fs::read(&target)?, updated);

        let mut deletion = delete(&project, "Work", &digest(&target)?)?;
        assert!(!target.try_exists()?);
        deletion.exchange(&project)?;
        assert_eq!(fs::read(&target)?, updated);
        deletion.exchange(&project)?;
        assert!(!target.try_exists()?);
        Ok(())
    }

    #[test]
    fn rejects_conflicts_and_keeps_history_retryable() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let project = dir.path().join("demo.vcloth");
        let other = dir.path().join("other.vcloth");
        let target = path(&project, "Work")?;
        let mut change = publish(&project, "Work", staged(b"original")?, None)?;
        let revision = digest(&target)?;
        assert!(change.exchange(&other).is_err());
        assert!(publish(&project, "Work", staged(b"collision")?, None).is_err());
        fs::write(&target, b"external")?;
        assert!(publish(&project, "Work", staged(b"update")?, Some(&revision)).is_err());
        assert!(delete(&project, "Work", &revision).is_err());
        assert!(change.exchange(&project).is_err());
        assert_eq!(fs::read(&target)?, b"external");

        fs::write(&target, b"original")?;
        change.exchange(&project)?;
        fs::write(&target, b"new file")?;
        assert!(change.exchange(&project).is_err());
        assert_eq!(fs::read(&target)?, b"new file");
        fs::remove_file(&target)?;
        change.exchange(&project)?;
        assert_eq!(fs::read(&target)?, b"original");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_even_when_its_bytes_match() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let project = dir.path().join("demo.vcloth");
        let target = path(&project, "Work")?;
        let mut change = publish(&project, "Work", staged(b"original")?, None)?;
        let revision = digest(&target)?;
        let outside = dir.path().join("outside");
        fs::rename(&target, &outside)?;
        std::os::unix::fs::symlink(&outside, &target)?;
        assert!(delete(&project, "Work", &revision).is_err());
        assert!(change.exchange(&project).is_err());
        assert!(target.symlink_metadata()?.is_symlink());
        assert_eq!(fs::read(&outside)?, b"original");
        Ok(())
    }
}
