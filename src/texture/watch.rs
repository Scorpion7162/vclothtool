use super::{Layer, TextureEditor};
use anyhow::{Context, Result, ensure};
use image::RgbaImage;
use std::{path::PathBuf, sync::Arc};

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Stamps(Vec<(PathBuf, crate::project::store::AssetStamp)>);

#[derive(Clone)]
pub(crate) struct Snapshot(Vec<(usize, PathBuf, Arc<RgbaImage>)>);

pub(crate) struct Change {
    source: Snapshot,
    stamps: Stamps,
    updates: Vec<(usize, Arc<RgbaImage>)>,
}

impl TextureEditor {
    pub(crate) fn link_snapshot(&self) -> Snapshot {
        Snapshot(
            self.layers
                .iter()
                .enumerate()
                .filter_map(|(i, layer)| {
                    let path = layer.external_path.as_ref()?;
                    let Layer::Replacement(pixels) = &layer.operation else {
                        return None;
                    };
                    Some((i, path.clone(), Arc::clone(pixels)))
                })
                .collect(),
        )
    }
}

impl Snapshot {
    fn stamps(&self) -> Result<Stamps> {
        let mut files = Vec::with_capacity(self.0.len());
        for (_, path, _) in &self.0 {
            let stamp = crate::project::store::asset_stamp(path)
                .with_context(|| format!("Checking {}", path.display()))?;
            files.push((path.clone(), stamp));
        }
        Ok(Stamps(files))
    }

    pub(crate) fn read(&self, previous: Option<&Stamps>) -> Result<Option<Change>> {
        let stamps = self.stamps()?;
        if previous == Some(&stamps) {
            return Ok(None);
        }
        let mut updates = Vec::new();
        for (pos, (i, path, old)) in self.0.iter().enumerate() {
            // Undoing a refresh should stay undone until this image changes again.
            if previous.is_some_and(|p| p.0.get(pos) == stamps.0.get(pos)) {
                continue;
            }
            let pixels = TextureEditor::read_linked(path, old.dimensions())
                .with_context(|| format!("Watching {}", path.display()))?;
            if pixels != **old {
                updates.push((*i, Arc::new(pixels)));
            }
        }
        ensure!(
            self.stamps()? == stamps,
            "Image changed during refresh. Retrying."
        );
        Ok(Some(Change {
            source: self.clone(),
            stamps,
            updates,
        }))
    }
}

impl Change {
    pub(crate) fn apply(self, ed: &mut TextureEditor) -> Result<(Stamps, usize)> {
        let current = ed.link_snapshot();
        ensure!(
            current.0.len() == self.source.0.len()
                && current.0.iter().zip(&self.source.0).all(
                    |((i, path, pixels), (j, old_path, old))| i == j
                        && path == old_path
                        && Arc::ptr_eq(pixels, old)
                ),
            "Linked layers changed during refresh"
        );
        let count = self.updates.len();
        if count > 0 {
            ed.record_edit();
            for (index, pixels) in self.updates {
                ed.layers[index].operation = Layer::Replacement(pixels);
            }
        }
        Ok((self.stamps, count))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn write_external(path: &std::path::Path, size: u32, color: u8) -> Result<RgbaImage> {
        let pixels = RgbaImage::from_pixel(size, size, image::Rgba([color, color, color, 255]));
        if path.extension().unwrap() == "dds" {
            let mut bytes = vec![0u8; 128];
            bytes[..4].copy_from_slice(b"DDS ");
            for (offset, value) in [
                (4, 124u32),
                (12, size),
                (16, size),
                (76, 32),
                (80, 0x41),
                (88, 32),
                (92, 0xff),
                (96, 0xff00),
                (100, 0xff0000),
                (104, 0xff000000),
            ] {
                bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            }
            bytes.extend_from_slice(pixels.as_raw());
            std::fs::write(path, bytes)?;
        } else {
            image::DynamicImage::ImageRgba8(pixels)
                .to_rgb8()
                .save(path)?;
        }
        super::super::replacement::decode(path)
    }

    #[test]
    fn jpeg_and_raw_dds_manual_refresh_and_undo() -> Result<()> {
        let dir = tempfile::tempdir()?;
        for extension in ["jpg", "dds"] {
            let path = dir.path().join(format!("manual.{extension}"));
            let first = write_external(&path, 8, 30)?;
            let mut ed = editor();
            ed.reload_external_image(&path)?;
            assert_eq!(ed.linked_count(), 1);
            assert_eq!(ed.image(), first);
            let second = write_external(&path, 8, 190)?;
            ed.refresh_links()?;
            assert_eq!(ed.image(), second);
            assert_eq!(ed.linked_count(), 1);
            ed.undo();
            assert_eq!(ed.image(), first);
            ed.redo();
            assert_eq!(ed.image(), second);
            write_external(&path, 4, 90)?;
            assert!(ed.reload_external_image(&path).is_err());
            assert_eq!(ed.image(), second);
            ed.undo();
            assert_eq!(ed.image(), first);
        }
        Ok(())
    }

    #[test]
    fn jpeg_and_raw_dds_watch_dimension_failure_is_atomic() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let jpeg = dir.path().join("watch.jpg");
        let dds = dir.path().join("watch.dds");
        write_external(&jpeg, 8, 30)?;
        let first = write_external(&dds, 8, 30)?;
        let mut ed = editor();
        ed.reload_external_image(&jpeg)?;
        ed.reload_external_image(&dds)?;
        let (initial, _) = ed.link_snapshot().read(None)?.unwrap().apply(&mut ed)?;
        write_external(&jpeg, 8, 170)?;
        write_external(&dds, 4, 170)?;
        assert!(ed.link_snapshot().read(Some(&initial)).is_err());
        assert!(ed.refresh_links().is_err());
        assert_eq!(ed.image(), first);
        let latest = write_external(&dds, 8, 170)?;
        let (current, count) = ed.link_snapshot().read(None)?.unwrap().apply(&mut ed)?;
        assert_eq!(count, 2);
        assert_eq!(ed.image(), latest);
        ed.undo();
        assert_eq!(ed.image(), first);
        assert!(ed.link_snapshot().read(Some(&current))?.is_none());
        ed.redo();
        assert_eq!(ed.image(), latest);
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn restored_dds_timestamp_still_reloads_once_and_respects_undo() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("paint.dds");
        let first = write_external(&path, 8, 20)?;
        let mut ed = editor();
        ed.reload_external_image(&path)?;
        let (initial, _) = ed.link_snapshot().read(None)?.unwrap().apply(&mut ed)?;
        let before = initial.0[0].1;
        if before.version.is_none() {
            eprintln!("No change numbers on this drive");
            return Ok(());
        }
        let updated = write_external(&path, 8, 210)?;
        std::fs::File::options().write(true).open(&path)?.set_modified(before.modified)?;
        assert_eq!(path.metadata()?.len(), before.size);
        let (current, count) = ed.link_snapshot().read(Some(&initial))?.unwrap().apply(&mut ed)?;
        assert_eq!(count, 1);
        assert_eq!(ed.image(), updated);
        ed.undo();
        assert_eq!(ed.image(), first);
        assert!(ed.link_snapshot().read(Some(&current))?.is_none());
        Ok(())
    }

    fn editor() -> TextureEditor {
        TextureEditor::for_test("original.ytd", RgbaImage::new(8, 8))
    }

    #[test]
    fn watch_refresh_is_atomic_and_respects_undo() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let a = dir.path().join("a.png");
        let b = dir.path().join("b.png");
        let mut ed = editor();
        ed.export_linked_png(&a)?;
        ed.export_linked_png(&b)?;
        let (initial, n) = ed.link_snapshot().read(None)?.unwrap().apply(&mut ed)?;
        assert_eq!(n, 0);
        assert!(ed.link_snapshot().read(Some(&initial))?.is_none());
        let changed = RgbaImage::from_pixel(8, 8, image::Rgba([10, 20, 30, 255]));
        changed.save(&a)?;
        std::fs::write(&b, b"partial")?;
        assert!(ed.link_snapshot().read(Some(&initial)).is_err());
        assert_eq!(ed.image(), ed.original());
        changed.save(&b)?;
        let (current, n) = ed.link_snapshot().read(None)?.unwrap().apply(&mut ed)?;
        assert_eq!(n, 2);
        assert_eq!(ed.image(), changed);
        ed.undo();
        assert_eq!(ed.image(), ed.original());
        assert!(ed.link_snapshot().read(Some(&current))?.is_none());
        ed.redo();
        assert_eq!(ed.image(), changed);
        Ok(())
    }

    #[test]
    fn watch_rejects_late_updates_after_manual_refresh_or_removal() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("art.png");
        let mut ed = editor();
        ed.export_linked_png(&path)?;
        RgbaImage::from_pixel(8, 8, image::Rgba([1; 4])).save(&path)?;
        let pending = ed.link_snapshot().read(None)?.unwrap();
        let latest = RgbaImage::from_pixel(8, 8, image::Rgba([2; 4]));
        latest.save(&path)?;
        ed.refresh_links()?;
        assert!(pending.apply(&mut ed).is_err());
        assert_eq!(ed.image(), latest);
        let pending = ed.link_snapshot().read(None)?.unwrap();
        ed.remove_layer(0);
        assert!(pending.apply(&mut ed).is_err());
        assert_eq!(ed.linked_count(), 0);
        Ok(())
    }
}
