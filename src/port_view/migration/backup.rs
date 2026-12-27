//! Offline rollback checks. Never construct filesystem paths from the index.
use super::*;
use crate::project::store::unlinked;
use sha2::{Digest, Sha256};
use std::io::Read;

const INDEX: &str = "rollback-checks.json";

// Return the verified bytes so indexing never hashes a second, potentially changed read.
pub(super) fn verified_input(input: &Path, copy: &Path) -> Result<Vec<u8>> {
    ensure!(
        unlinked(copy)?.is_some_and(|m| m.is_file()),
        "Missing rollback input {}",
        copy.display()
    );
    let data = read_json(copy)?;
    ensure!(
        data == read_json(input)?,
        "Input changed during migration. Retry with a stable copy of {}",
        input.display()
    );
    Ok(data)
}

pub(super) fn write_index(
    dir: &Path,
    snapshot: &pack::PortInventory,
    inputs: &[(&Path, PathBuf)],
) -> Result<()> {
    // The inventory hashes the same buffers it writes into rollback/resource.
    let mut files = BTreeMap::new();
    for ((name, size), hash) in snapshot.files.iter().zip(&snapshot.hashes) {
        let digest: String = hash.iter().map(|b| format!("{b:02x}")).collect();
        let key = format!("resource/{name}");
        ensure!(
            files.insert(key, (*size, digest)).is_none(),
            "Duplicate rollback path"
        );
    }
    for (input, copy) in inputs {
        progress::checkpoint()?;
        let data = verified_input(input, copy)?;
        let key = copy
            .file_name()
            .and_then(|s| s.to_str())
            .context("Invalid backup filename")?;
        let digest = format!("{:x}", Sha256::digest(&data));
        ensure!(
            files
                .insert(key.to_owned(), (data.len() as u64, digest))
                .is_none(),
            "Duplicate backup file"
        );
    }
    let bytes = serde_json::to_vec(&json!({"version":1,"files":files}))?;
    ensure!(
        bytes.len() <= 64 * 1024 * 1024,
        "Rollback index exceeds 64 MiB"
    );
    let mut index = fs::File::create_new(dir.join(INDEX))?;
    index.write_all(&bytes)?;
    index.sync_all()?;
    Ok(())
}

pub(crate) fn check(folder: &Path, dest: Option<&Path>) -> Result<usize> {
    let index = folder.join(INDEX);
    ensure!(
        unlinked(&index)?.is_some_and(|m| m.is_file()),
        "Choose a migration folder containing rollback-checks.json (0.1.82 or later)"
    );
    check_snapshot(folder, dest, read_json(&index)?)
}

fn check_snapshot(folder: &Path, dest: Option<&Path>, bytes: Vec<u8>) -> Result<usize> {
    let index_digest = Sha256::digest(&bytes);
    let mut manifest = checked_json(&bytes)?;
    drop(bytes);
    ensure!(manifest["version"] == 1, "Unsupported rollback index");
    let files = manifest["files"]
        .as_object_mut()
        .context("Invalid rollback index")?;
    let count = files.len();
    ensure!(
        files.keys().any(|path| path.starts_with("resource/")),
        "Missing resource in backup index"
    );
    let source = folder.join("rollback");
    ensure!(
        unlinked(&source)?.is_some_and(|m| m.is_dir()),
        "Missing rollback folder"
    );
    let stage = dest
        .map(|out| -> Result<_> {
            let parent = out
                .parent()
                .context("Missing destination parent")?
                .canonicalize()?;
            ensure!(
                !out.try_exists()? && !parent.starts_with(folder.canonicalize()?),
                "Choose a new folder outside the migration folder"
            );
            Ok(tempfile::tempdir_in(parent)?)
        })
        .transpose()?;
    let mut buffer = vec![0; 256 * 1024];
    for entry in walkdir::WalkDir::new(&source).follow_root_links(false) {
        progress::checkpoint()?;
        let entry = entry?;
        let path = entry.path();
        let meta = unlinked(path)?.context("Rollback file disappeared")?;
        if meta.is_dir() {
            continue;
        }
        let relative = path.strip_prefix(&source)?;
        let key = relative
            .to_str()
            .context("Invalid rollback filename")?
            .replace('\\', "/");
        ensure!(meta.is_file(), "Invalid backup entry {key}");
        let expected = files
            .remove(&key)
            .with_context(|| format!("Unexpected backup file {key}"))?;
        ensure!(
            expected[0].as_u64() == Some(meta.len()),
            "Changed file size for {key}"
        );
        progress::report(format_args!("Verifying {key}"));
        let mut input = fs::File::open(path)?;
        let mut output = stage
            .as_ref()
            .map(|tmp| -> Result<_> {
                let to = tmp.path().join(relative);
                fs::create_dir_all(to.parent().context("Invalid rollback parent")?)?;
                Ok(fs::File::create_new(to)?)
            })
            .transpose()?;
        let mut hash = Sha256::new();
        let mut size = 0u64;
        loop {
            progress::checkpoint()?;
            let n = input.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            size += n as u64;
            ensure!(size <= meta.len(), "Backup grew while reading {key}");
            hash.update(&buffer[..n]);
            if let Some(file) = &mut output {
                file.write_all(&buffer[..n])?;
            }
        }
        ensure!(
            size == meta.len() && expected[1] == format!("{:x}", hash.finalize()),
            "Backup mismatch for {key}"
        );
        if let Some(file) = output {
            file.sync_data()
                .with_context(|| format!("Flushing restored file {key}"))?;
        }
    }
    if let Some(name) = files.keys().next() {
        anyhow::bail!("Missing backup file {name}");
    }
    // A sync client can replace the index during a long verification or copy.
    // Never claim success against an index different from the one on disk.
    let index = folder.join(INDEX);
    ensure!(
        unlinked(&index)?.is_some_and(|m| m.is_file())
            && Sha256::digest(read_json(&index)?) == index_digest,
        "Rollback index changed during verification. Retry with a stable backup."
    );
    if let (Some(tmp), Some(out)) = (stage, dest) {
        progress::begin_commit()?;
        crate::project::publish_directory(tmp.path(), out)?;
    }
    Ok(count)
}

#[test]
fn rollback_index_rejects_replaced_inputs_and_existing_index() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let folder = tmp.path().join("migration");
    let resource = folder.join("rollback/resource");
    fs::create_dir_all(&resource)?;
    fs::write(resource.join("fxmanifest.lua"), b"old")?;
    let snapshot = pack::PortInventory {
        files: vec![("fxmanifest.lua".into(), 3)],
        bytes: 3,
        paired: false,
        review_id: String::new(),
        hashes: vec![Sha256::digest(b"old").into()],
    };
    let input = tmp.path().join("outfits.json");
    let copy = folder.join("rollback/original.json");
    fs::write(&input, b"[]")?;
    fs::copy(&input, &copy)?;
    let inputs = [(input.as_path(), copy.clone())];
    fs::write(&copy, b"{}")?;
    assert!(write_index(&folder, &snapshot, &inputs).is_err());
    assert!(!folder.join(INDEX).exists());
    fs::copy(&input, &copy)?;
    write_index(&folder, &snapshot, &inputs)?;
    assert_eq!(check(&folder, None)?, 2);
    fs::write(folder.join(INDEX), b"another writer")?;
    assert!(write_index(&folder, &snapshot, &inputs).is_err());
    assert_eq!(fs::read(folder.join(INDEX))?, b"another writer");
    Ok(())
}

#[test]
fn replaced_index_blocks_verification_and_restore_publication() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let folder = tmp.path().join("migration");
    let resource = folder.join("rollback/resource");
    let dest = tmp.path().join("restored");
    fs::create_dir_all(&resource)?;
    fs::write(resource.join("fxmanifest.lua"), b"old")?;
    let index = |data: &[u8]| {
        serde_json::to_vec(&json!({
            "version": 1,
            "files": {"resource/fxmanifest.lua": [data.len(), format!("{:x}", Sha256::digest(data))]}
        }))
    };
    let original = index(b"old")?;
    fs::write(folder.join(INDEX), index(b"new")?)?;
    for out in [None, Some(dest.as_path())] {
        let error = check_snapshot(&folder, out, original.clone()).unwrap_err();
        assert!(error.to_string().contains("Rollback index changed"));
        assert!(!dest.exists());
    }
    fs::write(folder.join(INDEX), original)?;
    assert_eq!(check(&folder, Some(&dest))?, 1);
    assert_eq!(fs::read(dest.join("resource/fxmanifest.lua"))?, b"old");
    Ok(())
}
