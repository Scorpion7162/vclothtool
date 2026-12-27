use std::path::{Path, PathBuf};

fn resolved(path: &Path) -> PathBuf {
    if let Ok(file) = path.canonicalize() {
        return file;
    }
    // The manifest may have been moved while its tab still owns unsaved edits.
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    if let (Some(parent), Some(name)) = (absolute.parent(), absolute.file_name())
        && let Ok(dir) = parent.canonicalize()
    {
        return dir.join(name);
    }
    absolute
}

#[cfg(windows)]
fn same_path(left: &Path, right: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CompareStringOrdinal(
            a: *const u16,
            na: i32,
            b: *const u16,
            nb: i32,
            ignore_case: i32,
        ) -> i32;
    }
    let a: Vec<_> = left.as_os_str().encode_wide().collect();
    let b: Vec<_> = right.as_os_str().encode_wide().collect();
    // Both UTF-16 buffers remain alive for the call. Windows paths are bounded
    // well below i32::MAX. CSTR_EQUAL is 2.
    unsafe { CompareStringOrdinal(a.as_ptr(), a.len() as i32, b.as_ptr(), b.len() as i32, 1) == 2 }
}

#[cfg(not(windows))]
fn same_path(left: &Path, right: &Path) -> bool {
    left == right
}

pub(crate) fn occupied<'a>(candidate: &Path, open: impl Iterator<Item = &'a Path>) -> bool {
    matching(candidate, open).is_some()
}

pub(crate) fn matching<'a>(
    candidate: &Path,
    mut open: impl Iterator<Item = &'a Path>,
) -> Option<&'a Path> {
    let target = resolved(candidate);
    open.find(|&path| path == candidate || same_path(&target, &resolved(path)))
}

#[cfg(test)]
mod tests {
    use super::occupied;
    use crate::project::{self, Project};
    use std::fs;

    #[test]
    fn new_project_creates_a_reopenable_manifest() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("wardrobe.vcloth");
        let stamp = project::create_new(&path, &Project::default())?;
        assert!(stamp.is_some());
        assert!(project::stamp_matches(&path, &stamp)?);
        assert!(project::open(&path)?.items.is_empty());
        Ok(())
    }

    #[test]
    fn new_project_preserves_existing_manifest_and_orphaned_data() -> anyhow::Result<()> {
        for (suffix, child) in [
            ("", None),
            (".draft", None),
            (".bak", None),
            (".history", Some("vcloth-save-00000000000000000001.bak")),
            (".enhanced", Some("coat.ydd")),
            (".assets", Some("shirt.ytd")),
            (".outfits", Some("Look.voutfit")),
        ] {
            let dir = tempfile::tempdir()?;
            let path = dir.path().join("wardrobe.vcloth");
            let existing = dir.path().join(format!("wardrobe.vcloth{suffix}"));
            let original = if let Some(name) = child {
                fs::create_dir(&existing)?;
                existing.join(name)
            } else {
                existing
            };
            fs::write(&original, b"existing data")?;
            assert!(
                project::create_new(&path, &Project::default()).is_err(),
                "Unexpected creation with {}",
                original.display()
            );
            assert_eq!(fs::read(&original)?, b"existing data");
            assert_eq!(path.exists(), suffix.is_empty());
            if suffix != ".assets" {
                assert!(!dir.path().join("wardrobe.vcloth.assets").exists());
            }
        }
        Ok(())
    }

    #[test]
    fn deleted_manifest_keeps_its_open_path() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let nested = dir.path().join("nested");
        fs::create_dir(&nested)?;
        let file = dir.path().join("wardrobe.vcloth");
        let alias = nested.join("..").join("wardrobe.vcloth");
        let open = || std::iter::once(file.as_path());
        fs::write(&file, b"{}")?;
        assert!(occupied(&alias, open()));
        fs::remove_file(&file)?;
        assert!(occupied(&alias, open()));
        assert!(!occupied(&nested.join("wardrobe.vcloth"), open()));
        assert!(!occupied(&dir.path().join("other.vcloth"), open()));
        assert!(!occupied(&file, std::iter::empty()));
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn missing_windows_filename_uses_ordinal_case_matching() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let original = dir.path().join("Été.vcloth");
        let candidate = dir.path().canonicalize()?.join("été.VCLOTH");
        assert!(occupied(&candidate, std::iter::once(original.as_path())));
        Ok(())
    }
}
