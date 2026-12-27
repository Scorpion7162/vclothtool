//! Short-lived compressed bytes shared only by validation and output for one request.
use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[derive(Default)]
struct Assets {
    by_path: HashMap<PathBuf, [u8; 32]>,
    by_hash: HashMap<[u8; 32], Arc<Vec<u8>>>,
    size: usize,
}
#[derive(Clone, Default)]
pub(crate) struct Snapshot(Arc<Mutex<Assets>>);
thread_local! {static CURRENT:RefCell<Option<Snapshot>>=const{RefCell::new(None)};}
pub(crate) struct Scope(Option<Snapshot>);
impl Drop for Scope {
    fn drop(&mut self) {
        CURRENT.replace(self.0.take());
    }
}
pub(crate) fn begin() -> Scope {
    Scope(CURRENT.replace(Some(Snapshot::default())))
}
pub(crate) fn current() -> Option<Snapshot> {
    CURRENT.with_borrow(Clone::clone)
}
pub(crate) fn attach(snapshot: Option<Snapshot>) {
    CURRENT.replace(snapshot);
}
pub(crate) fn record_digest(path: &str, hash: [u8; 32]) {
    if let Some(active) = current() {
        let mut assets = active.0.lock().unwrap_or_else(|e| e.into_inner());
        assets.by_path.insert(PathBuf::from(path), hash);
    }
}

/// When an inspected payload did not fit the snapshot, verify the bytes during
/// the existing copy pass. An error discards the private output stage.
pub(crate) fn copy_checked(
    path: &Path,
    input: impl std::io::Read,
    output: impl std::io::Write,
) -> anyhow::Result<u64> {
    let Some(expected) = digest(path) else {
        return crate::progress::copy(input, output);
    };
    let mut input = crate::preview::HashingReader::new(input);
    let written = crate::progress::copy(&mut input, output)?;
    anyhow::ensure!(
        input.finalize() == expected,
        "Asset changed after validation: {}",
        path.display()
    );
    Ok(written)
}

pub(crate) fn remember(path: &str, hash: [u8; 32], data: Vec<u8>) -> Arc<Vec<u8>> {
    // Transfer the input allocation directly. No payload copies while holding the lock.
    let data = Arc::new(data);
    let Some(active) = current() else { return data };
    let mut assets = active.0.lock().unwrap_or_else(|e| e.into_inner());
    // The retention limits apply only to payloads. Every inspected path
    // needs its digest when the folder or ZIP writer reopens the file.
    assets.by_path.insert(PathBuf::from(path), hash);
    if assets.by_path.len() > 131_072 {
        return data;
    }
    if let Some(bytes) = assets.by_hash.get(&hash) {
        return Arc::clone(bytes);
    }
    if assets.size + data.len() <= 256 * 1024 * 1024 {
        assets.size += data.len();
        assets.by_hash.insert(hash, Arc::clone(&data));
    }
    data
}
pub(crate) fn digest(path: &Path) -> Option<[u8; 32]> {
    current()?
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .by_path
        .get(path)
        .copied()
}
pub(crate) fn get(path: &Path) -> Option<Arc<Vec<u8>>> {
    let active = current()?;
    let assets = active.0.lock().unwrap_or_else(|e| e.into_inner());
    assets.by_hash.get(assets.by_path.get(path)?).cloned()
}

#[test]
fn scope_isolation() {
    let p = Path::new("test.ydd");
    let outer = begin();
    let payload = b"one".to_vec();
    let ptr = payload.as_ptr();
    let stored = remember("test.ydd", [1; 32], payload);
    assert_eq!(stored.as_ptr(), ptr);
    assert_eq!(digest(p), Some([1; 32]));
    let duplicate = remember("second.ydd", [1; 32], b"one".to_vec());
    assert!(Arc::ptr_eq(&stored, &duplicate));
    {
        let _scope = begin();
        assert!(get(p).is_none());
    }
    assert_eq!(get(p).unwrap().as_slice(), b"one");
    drop(outer);
    assert!(get(p).is_none());
}

#[test]
fn uncached_copy_checks_source_bytes() -> anyhow::Result<()> {
    use sha2::{Digest, Sha256};
    let _scope = begin();
    let path = Path::new("stream.ydd");
    record_digest("stream.ydd", Sha256::digest(b"original").into());
    assert!(get(path).is_none());
    assert_eq!(copy_checked(path, &b"original"[..], std::io::sink())?, 8);
    assert!(copy_checked(path, &b"modified"[..], std::io::sink()).is_err());
    Ok(())
}

#[test]
fn copies_still_check_digests_beyond_the_payload_path_limit() -> anyhow::Result<()> {
    use sha2::{Digest, Sha256};
    let _scope = begin();
    for i in 0..131_072 {
        record_digest(&format!("{i}.ytd"), [0; 32]);
    }
    let hash = Sha256::digest(b"original").into();
    record_digest("stream.yld", hash);
    remember("small.ydd", hash, b"original".to_vec());
    for path in [Path::new("stream.yld"), Path::new("small.ydd")] {
        assert_eq!(digest(path), Some(hash));
        assert!(get(path).is_none());
        assert_eq!(copy_checked(path, &b"original"[..], std::io::sink())?, 8);
        let error = copy_checked(path, &b"modified"[..], std::io::sink()).unwrap_err();
        assert!(error.to_string().contains("Asset changed after validation"));
    }
    Ok(())
}
