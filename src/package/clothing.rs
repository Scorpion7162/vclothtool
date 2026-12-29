use super::*;
use crate::progress;

pub(crate) fn archive(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("zip") || e.eq_ignore_ascii_case("rpf"))
}
pub(crate) fn supported(path: &Path) -> bool {
    archive(path)
        || path.extension().is_some_and(|e| {
            ["ydd", "ytd", "yld"]
                .iter()
                .any(|x| e.eq_ignore_ascii_case(x))
        })
}

pub(crate) struct Budget {
    pub bytes: u64,
    pub entries: usize,
}

impl Budget {
    pub fn extract(&mut self, source: &Path, root: &Path, depth: usize) -> Result<()> {
        ensure!(depth < 8, "Too many nested archives");
        progress::checkpoint()?;
        progress::report(format_args!(
            "Scanning {}",
            root.file_name().unwrap_or_default().to_string_lossy()
        ));
        fs::create_dir_all(root)?;
        let mut file = fs::File::open(source)?;
        if root
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("rpf"))
        {
            let mut remaining = self.entries;
            let mut nested = Vec::new();
            crate::rpf::read_clothing(&mut file, root, &mut remaining, |path, size, data| {
                self.write(path, size, data, &mut nested)
            })?;
            self.entries = remaining;
            return self.expand(nested, depth);
        }
        let mut zip = read_zip(&file, Some(root))?;
        ensure!(zip.len() <= self.entries, "Too many archive entries");
        self.entries -= zip.len();
        verify_entry_count(&mut file, zip.central_directory_start(), zip.len())?;
        ensure!(
            !zip.file_names()
                .any(|n| n.to_ascii_lowercase().ends_with(".vcloth"))
                && NativeSave::detect(zip.file_names())?.is_none(),
            "Open project ZIPs individually"
        );
        let mut names = BTreeSet::new();
        let mut nested = Vec::new();
        for i in 0..zip.len() {
            progress::checkpoint()?;
            let mut entry = zip.by_index(i)?;
            let name = std::str::from_utf8(entry.name_raw())?.trim_end_matches('/');
            ensure!(
                !entry.is_symlink() && name.split('/').all(safe_component),
                "Unsafe ZIP path {name}"
            );
            ensure!(
                names.insert(name.to_lowercase()),
                "Duplicate ZIP entry {name}"
            );
            if entry.is_dir() || !supported(Path::new(name)) {
                continue;
            }
            let path = root.join(name);
            self.write(&path, entry.size(), &mut entry, &mut nested)?;
        }
        drop(zip);
        drop(names);
        self.expand(nested, depth)
    }

    fn write(
        &mut self,
        path: &Path,
        size: u64,
        data: &mut dyn Read,
        nested: &mut Vec<(tempfile::TempPath, PathBuf)>,
    ) -> Result<()> {
        ensure!(size <= self.bytes, "Archive extraction limit exceeded");
        self.bytes -= size;
        fs::create_dir_all(parent(path))?;
        let mut output = if archive(path) {
            let tmp = tempfile::NamedTempFile::new()?;
            let out = tmp.reopen()?;
            nested.push((tmp.into_temp_path(), path.to_owned()));
            out
        } else {
            fs::File::create_new(path)?
        };
        let mut remaining = size;
        let name = || path.file_name().unwrap_or_default().to_string_lossy();
        let failure = || extraction_error(&name());
        while remaining > 0 {
            progress::checkpoint()?;
            let chunk = remaining.min(1 << 20);
            ensure!(
                io::copy(&mut data.take(chunk), &mut output).with_context(failure)? == chunk,
                "Truncated archive entry {}",
                name()
            );
            remaining -= chunk;
        }
        ensure!(
            data.read(&mut [0]).with_context(failure)? == 0,
            "Incorrect archive entry size for {}",
            name()
        );
        Ok(())
    }

    fn expand(&mut self, nested: Vec<(tempfile::TempPath, PathBuf)>, depth: usize) -> Result<()> {
        for (tmp, path) in nested {
            self.extract(&tmp, &path, depth + 1)
                .with_context(|| format!("Reading {}", path.display()))?;
        }
        Ok(())
    }
}

pub(crate) fn expand(paths: &[PathBuf], scratch: &Path) -> Result<Vec<PathBuf>> {
    let mut budget = Budget {
        bytes: MAX_BYTES,
        entries: MAX_ENTRIES,
    };
    let mut roots = Vec::new();
    for (index, path) in paths.iter().enumerate() {
        if !archive(path) || path.is_dir() {
            roots.push(path.clone());
            continue;
        }
        let root = scratch
            .join(index.to_string())
            .join(path.file_name().context("Missing archive name")?);
        budget
            .extract(path, &root, 0)
            .with_context(|| format!("Reading {}", path.display()))?;
        roots.push(root);
    }
    Ok(roots)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    fn rpf(files: &[(&str, &[u8])]) -> Result<Vec<u8>> {
        let mut bytes = Cursor::new(Vec::new());
        crate::rpf::write(&mut bytes, files)?;
        Ok(bytes.into_inner())
    }

    fn zip(path: &Path, files: &[(&str, &[u8])]) -> Result<()> {
        write_zip(path, |zip| {
            for &(name, data) in files {
                zip.start_file(name, SimpleFileOptions::default())?;
                zip.write_all(data)?;
            }
            Ok(())
        })
    }

    #[test]
    fn damaged_zip_names_the_archive_and_suggests_recovery_without_publishing() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let damaged = tmp.path().join("shirts.zip");
        let wrapped = tmp.path().join("bundle.zip");
        let dest = tmp.path().join("result");
        let bytes = b"PK\x03\x04incomplete";
        fs::write(&damaged, bytes)?;
        zip(&wrapped, &[("shirts.zip", bytes)])?;
        for (source, name) in [(&damaged, "shirts.zip"), (&wrapped, "inner ZIP")] {
            let error = import_archive(source, &dest).unwrap_err().to_string();
            assert!(
                error.contains(name) && error.contains("Download"),
                "{error}"
            );
            assert!(!dest.exists());
        }
        let error = expand(&[wrapped], &tmp.path().join("scratch")).unwrap_err();
        assert!(format!("{error:#}").contains("Cannot read shirts.zip"));
        assert_eq!(fs::read(damaged)?, bytes);
        Ok(())
    }

    #[test]
    fn batch_keeps_same_names_separate_and_reads_nested_rpfs() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let a = tmp.path().join("a.zip");
        let b = tmp.path().join("b.ZIP");
        let model = b"RSC7\x01\0\0\0abcdefghcompressed data";
        let inner = rpf(&[
            ("jbib_000_u.ydd", model),
            ("jbib_diff_000_a_uni.ytd", b"texture"),
            ("jbib_000_u.yld", b"physics"),
            ("stray.lua", b"ignore"),
        ])?;
        let outer = rpf(&[("x64/female/wardrobe.RPF", &inner)])?;
        zip(
            &a,
            &[
                ("pack/[MaLe Clothing]/stream/jbib_000_u.ydd", b"male"),
                (
                    "pack/Male/stream/mp_f_freemode_01^lowr_001_u.ydd",
                    b"prefix",
                ),
            ],
        )?;
        zip(
            &b,
            &[
                ("pack/dlc.rpf", &outer),
                ("pack/[MaLe Clothing]/stream/jbib_000_u.ydd", b"other"),
            ],
        )?;
        let roots = expand(&[a, b.clone()], &tmp.path().join("scratch"))?;
        let (items, _) = crate::pack::scan_paths(&roots, "female")?;
        assert_eq!(items.len(), 4);
        assert_eq!(items.iter().filter(|i| i.gender == "male").count(), 2);
        assert!(
            items
                .iter()
                .any(|i| i.slot == "lowr" && i.gender == "female")
        );
        let item = items
            .iter()
            .find(|i| i.slot == "jbib" && i.gender == "female")
            .unwrap();
        assert_eq!(fs::read(&item.model)?, model);
        assert_eq!(item.textures.len(), 1);
        assert_eq!(fs::read(item.physics.as_ref().unwrap())?, b"physics");
        assert!(!Path::new(&item.model).with_file_name("stray.lua").exists());
        let (manifest, _) = import_archive(&b, &tmp.path().join("saved"))?;
        let saved = project::open(&manifest)?;
        assert_eq!(saved.items.len(), 2);
        assert!(
            saved
                .items
                .iter()
                .any(|i| i.gender == "female" && fs::read(&i.model).unwrap() == model)
        );
        Ok(())
    }

    #[test]
    fn standalone_rpf_inflates_binary_and_rejects_bad_tables() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("female.rpf");
        let mut bytes = rpf(&[("jbib_000_u.ydd", b"clothing")])?;
        let mut encoder = flate2::write::DeflateEncoder::new(Vec::new(), Default::default());
        encoder.write_all(b"clothing")?;
        let compressed = encoder.finish()?;
        bytes[34] = compressed.len() as u8;
        bytes[512..512 + compressed.len()].copy_from_slice(&compressed);
        fs::write(&path, &bytes)?;
        let roots = expand(std::slice::from_ref(&path), tmp.path())?;
        let (items, _) = crate::pack::scan_paths(&roots, "male")?;
        assert_eq!(items[0].gender, "female");
        assert_eq!(fs::read(&items[0].model)?, b"clothing");
        for (index, offset) in [12, 24, 37].into_iter().enumerate() {
            let mut bad = bytes.clone();
            bad[offset..offset + 4].fill(0xff);
            fs::write(&path, bad)?;
            assert!(
                expand(
                    std::slice::from_ref(&path),
                    &tmp.path().join(format!("bad{index}"))
                )
                .is_err()
            );
        }
        Ok(())
    }

    #[test]
    fn rejects_traversal_and_limits_expansion() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("bad.zip");
        zip(&path, &[("../outside.ydd", b"data")])?;
        assert!(expand(std::slice::from_ref(&path), tmp.path()).is_err());
        assert!(!tmp.path().join("0/outside.ydd").exists());
        let path = tmp.path().join("budget.zip");
        zip(&path, &[("jbib_000_u.ydd", b"data")])?;
        assert!(
            Budget {
                bytes: 3,
                entries: 10
            }
            .extract(&path, &tmp.path().join("test.zip"), 0)
            .is_err()
        );
        Ok(())
    }
}
