use super::Preview;
use anyhow::Result;
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

// Per tab. Budget decoded mesh and texture data, including mip levels.
const LIMIT: usize = 96 << 20;

#[derive(PartialEq)]
struct FileKey(PathBuf, crate::project::store::AssetStamp);

fn key(path: &Path) -> Option<FileKey> {
    Some(FileKey(path.to_owned(), crate::project::store::asset_stamp(path).ok()?))
}

#[derive(Clone, PartialEq)]
pub(crate) struct LibraryKey(std::sync::Arc<Vec<FileKey>>);

impl LibraryKey {
    pub(crate) fn capture(library: &super::MapLibrary) -> Option<Self> {
        library
            .files
            .iter()
            .map(|path| key(path))
            .collect::<Option<Vec<_>>>()
            .map(|keys| Self(std::sync::Arc::new(keys)))
    }
}

struct Entry {
    library: Option<LibraryKey>,
    model: FileKey,
    texture: Option<FileKey>,
    scene: Arc<Preview>,
    size: usize,
}

#[derive(Default)]
pub(crate) struct LayerCache(Mutex<VecDeque<Entry>>);

impl LayerCache {
    pub(crate) fn invalidate(self: &mut std::sync::Arc<Self>) {
        // Queued and running decoders retain their old cache. They cannot
        // repopulate the refreshed cache, even if file timestamps match.
        *self = Default::default();
    }

    pub(crate) fn load(
        &self,
        model: &Path,
        texture: Option<&Path>,
        zoom: f32,
        decode: impl FnOnce() -> Result<Preview>,
    ) -> Result<Preview> {
        self.load_with_library(model, texture, zoom, None, decode)
    }

    pub(crate) fn load_with_library(
        &self,
        model: &Path,
        texture: Option<&Path>,
        zoom: f32,
        library: Option<&LibraryKey>,
        decode: impl FnOnce() -> Result<Preview>,
    ) -> Result<Preview> {
        crate::progress::checkpoint()?;
        let Some(mesh) = key(model) else {
            return decode();
        };
        let image = match texture {
            Some(path) => match key(path) {
                Some(k) => Some(k),
                None => return decode(),
            },
            None => None,
        };
        {
            let mut entries = self.0.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(pos) = entries.iter().position(|e| {
                e.model == mesh
                    && e.texture == image
                    && e.library.as_ref() == library
                    && !e.scene.changes_detail(zoom)
            }) {
                let hit = entries.remove(pos).unwrap();
                let scene = Arc::clone(&hit.scene);
                entries.push_back(hit);
                // A mutable layer needs its own mesh. Let other decoders use
                // the cache during the potentially multi-megabyte copy.
                drop(entries);
                return Ok((*scene).clone());
            }
        }
        let mut scene = decode()?;
        // A missing optional map can be a swallowed cancellation. Never reuse that scene.
        crate::progress::checkpoint()?;
        let size = decoded_bytes(&scene);
        if size <= LIMIT && key(model).as_ref() == Some(&mesh) && texture.and_then(key) == image {
            use std::sync::atomic::{AtomicU64, Ordering};
            static NEXT_DECODE: AtomicU64 = AtomicU64::new(1);
            scene.decode_id = Some(NEXT_DECODE.fetch_add(1, Ordering::Relaxed));
            let mut entries = self.0.lock().unwrap_or_else(|e| e.into_inner());
            entries.retain(|e| {
                e.model.0 != mesh.0
                    || e.texture.as_ref().map(|k| &k.0) != image.as_ref().map(|k| &k.0)
            });
            let mut used = entries.iter().map(|e| e.size).sum::<usize>();
            while entries.len() >= 32 || used + size > LIMIT {
                used -= entries.pop_front().unwrap().size;
            }
            entries.push_back(Entry {
                library: library.cloned(),
                model: mesh,
                texture: image,
                scene: Arc::new(scene.clone()),
                size,
            });
        }
        Ok(scene)
    }
}

fn decoded_bytes(v: &Preview) -> usize {
    use std::mem::size_of_val;
    size_of_val(v)
        + size_of_val(v.vertices.as_slice())
        + size_of_val(v.normals.as_slice())
        + size_of_val(v.tangents.as_slice())
        + v.has_uv.len()
        + v.framing_mask.len()
        + size_of_val(v.triangles.as_slice())
        + size_of_val(v.cutout_bounds.as_ref())
        + size_of_val(v.skin.as_slice())
        + size_of_val(v.sections.as_slice())
        + size_of_val(v.surfaces.as_slice())
        + size_of_val(v.materials.as_slice())
        + size_of_val(v.shine_values.as_slice())
        + v.rigs
            .iter()
            .map(|r| {
                size_of_val(r.bones.as_slice())
                    + size_of_val(r.order.as_slice())
                    + size_of_val(r.inverse_bind.as_slice())
                    + r.bones.iter().map(|b| b.name.len()).sum::<usize>()
            })
            .sum::<usize>()
        + v.texture
            .iter()
            .chain(v.materials.iter().map(|m| &m.texture))
            .map(|t| t.data.len() + t.mips.iter().map(|m| m.rgba.len()).sum::<usize>())
            .sum::<usize>()
}

#[test]
fn decoded_bytes_includes_cutout_support_points() {
    let mut scene = Preview::default();
    let empty = decoded_bytes(&scene);
    scene.cutout_bounds = vec![super::Vec3::ZERO; 512].into();
    assert_eq!(
        decoded_bytes(&scene) - empty,
        512 * size_of::<super::Vec3>()
    );
}

#[test]
fn layers_are_independent_and_file_changes_invalidate_cached_data() -> Result<()> {
    let root = tempfile::tempdir()?;
    let model = root.path().join("layer.ydd");
    let texture = root.path().join("layer.ytd");
    std::fs::write(&model, b"mesh")?;
    std::fs::write(&texture, b"image")?;
    let mut cache = std::sync::Arc::new(LayerCache::default());
    let calls = std::cell::Cell::new(0);
    let load = |cache: &LayerCache| {
        cache.load(&model, Some(&texture), 1., || {
            calls.set(calls.get() + 1);
            Ok(Preview::default())
        })
    };
    let mut first = load(&cache)?;
    let original = first.decoded_layers().unwrap();
    assert_eq!(load(&cache)?.decoded_layers().unwrap(), original);
    first.vertices.push([0.; 5]);
    assert!(load(&cache)?.vertices.is_empty());
    assert_eq!(calls.get(), 1);
    std::fs::write(&texture, b"new image")?;
    assert_ne!(load(&cache)?.decoded_layers().unwrap(), original);
    std::fs::write(&model, b"new mesh")?;
    load(&cache)?;
    let pending = cache.clone();
    cache.invalidate();
    load(&pending)?;
    load(&cache)?;
    assert_eq!(calls.get(), 4);
    Ok(())
}

#[test]
fn cancelled_decode_cannot_cache_a_partial_scene() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let model = dir.path().join("shirt.ydd");
    std::fs::write(&model, b"mesh")?;
    let cache = LayerCache::default();
    let token = crate::progress::Cancellation::default();
    let result = crate::progress::with_cancellation(Some(token.clone()), || {
        cache.load(&model, None, 1., || {
            token.cancel();
            Ok(Preview::default())
        })
    });
    assert!(result.is_err());
    assert!(token.is_cancelled());
    let fresh = cache.load(&model, None, 1., || {
        let mut scene = Preview::default();
        scene.vertices.push([1.; 5]);
        Ok(scene)
    })?;
    assert_eq!(fresh.vertices.as_slice(), &[[1.; 5]]);
    cache.load(&model, None, 1., || anyhow::bail!("fresh scene lost"))?;
    Ok(())
}

#[test]
fn refresh_during_decode_keeps_newer_scene() -> Result<()> {
    let root = tempfile::tempdir()?;
    let model = root.path().join("layer.ydd");
    std::fs::write(&model, b"mesh")?;
    let mut active = std::sync::Arc::new(LayerCache::default());
    let pending = active.clone();
    pending.load(&model, None, 1., || {
        active.invalidate();
        active.load(&model, None, 1., || {
            let mut newer = Preview::default();
            newer.vertices.push([1.; 5]);
            Ok(newer)
        })?;
        Ok(Preview::default())
    })?;
    let hit = active.load(&model, None, 1., || anyhow::bail!("lost refreshed scene"))?;
    assert_eq!(hit.vertices.as_slice(), &[[1.; 5]]);
    Ok(())
}

#[test]
fn shared_dictionary_changes_invalidate_decoded_garments() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let model = dir.path().join("shirt.ydd");
    let file = dir.path().join("shared.ytd");
    std::fs::write(&model, b"mesh")?;
    std::fs::write(&file, b"initial")?;
    let mut maps = super::MapLibrary::default();
    maps.files.push(file.clone());
    let cache = LayerCache::default();
    let calls = std::cell::Cell::new(0);
    let decode = || {
        calls.set(calls.get() + 1);
        Ok(Preview::default())
    };
    cache.load(&model, None, 1., decode)?;
    for _ in 0..2 {
        let key = LibraryKey::capture(&maps).unwrap();
        cache.load_with_library(&model, None, 1., Some(&key), decode)?;
    }
    assert_eq!(calls.get(), 2);
    std::fs::write(file, b"replacement")?;
    let key = LibraryKey::capture(&maps).unwrap();
    cache.load_with_library(&model, None, 1., Some(&key), decode)?;
    assert_eq!(calls.get(), 3);
    Ok(())
}

#[cfg(all(test, windows))]
#[test]
fn preserved_times_invalidate_model_and_texture_without_disabling_hits() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let model = dir.path().join("shirt.ydd");
    let texture = dir.path().join("shirt.ytd");
    for file in [&model, &texture] {
        std::fs::write(file, b"first")?;
    }
    let cache = LayerCache::default();
    let load = || cache.load(&model, Some(&texture), 1., || Ok(Preview::default()));
    for file in [&model, &texture] {
        let before = key(file).unwrap().1;
        if before.version.is_none() {
            eprintln!("No change numbers on this drive");
            return Ok(());
        }
        let initial = load()?.decoded_layers().unwrap();
        assert_eq!(load()?.decoded_layers().unwrap(), initial);
        std::fs::write(file, b"other")?;
        std::fs::File::options().write(true).open(file)?.set_modified(before.modified)?;
        assert_ne!(load()?.decoded_layers().unwrap(), initial);
    }
    Ok(())
}
