use super::{Layer, TextureEditor};
use anyhow::{Context, Result, ensure};
use std::{io::Write, path::Path, sync::Arc};

impl TextureEditor {
    pub fn linked_count(&self) -> usize {
        self.layers
            .iter()
            .filter(|layer| layer.external_path.is_some())
            .count()
    }

    pub fn linked_index(&self, path: &Path) -> Option<usize> {
        let path = path.canonicalize().ok()?;
        self.layers
            .iter()
            .position(|layer| layer.external_path.as_ref() == Some(&path))
    }

    pub fn export_linked_png(&mut self, path: &Path) -> Result<usize> {
        ensure!(
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("png")),
            "Choose a PNG path"
        );
        let folder = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
            .canonicalize()?;
        let destination = folder.join(path.file_name().context("Missing PNG filename")?);
        ensure!(
            !self
                .layers
                .iter()
                .any(|l| l.external_path.as_ref() == Some(&destination)),
            "This file is already linked"
        );
        let mut out = tempfile::NamedTempFile::new_in(&folder)?;
        let pixels = self.image();
        pixels.write_to(&mut out, image::ImageFormat::Png)?;
        out.flush()?;
        out.persist_noclobber(&destination)
            .context("Choose an unused PNG filename")?;
        let index = self.layers.len();
        self.add_layer(
            "External PNG",
            Layer::Replacement(Arc::new(pixels)),
            Some(destination),
        );
        Ok(index)
    }

    pub fn refresh_links(&mut self) -> Result<usize> {
        // Read every file before committing. An image may be mid-save in another program.
        let mut updates = Vec::new();
        for (index, layer) in self.layers.iter().enumerate() {
            let Some(path) = &layer.external_path else {
                continue;
            };
            let Layer::Replacement(old) = &layer.operation else {
                anyhow::bail!("Expected a linked image layer");
            };
            let pixels = Self::read_linked(path, old.dimensions())
                .with_context(|| format!("Refreshing {}", path.display()))?;
            if pixels != **old {
                updates.push((index, Arc::new(pixels)));
            }
        }
        let count = updates.len();
        if count != 0 {
            self.record_edit();
            for (index, pixels) in updates {
                self.layers[index].operation = Layer::Replacement(pixels);
            }
        }
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    #[test]
    fn linked_exports_and_refresh_are_transactional() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let a = dir.path().join("one.png");
        let b = dir.path().join("two.png");
        let mut ed = TextureEditor::for_test(dir.path().join("original.ytd"), RgbaImage::new(8, 8));
        ed.paint([0.5, 0.5], 2, [150, 0, 0, 255]);
        let initial = ed.image();
        assert_eq!(ed.export_linked_png(&a)?, 1);
        assert_eq!(image::open(&a)?.into_rgba8(), initial);
        assert_eq!(ed.linked_index(&dir.path().join("./one.png")), Some(1));
        assert_eq!(ed.export_linked_png(&b)?, 2);
        assert_eq!(ed.linked_count(), 2);
        assert!(ed.set_layer_visible(2, false));
        let history = ed.undo_stack.len();
        assert_eq!(ed.refresh_links()?, 0);
        let edited = RgbaImage::from_pixel(8, 8, Rgba([0, 255, 0, 255]));
        edited.save(&a)?;
        assert!(ed.export_linked_png(&a).is_err());
        RgbaImage::new(4, 4).save(&b)?;
        assert!(ed.refresh_links().is_err());
        assert_eq!(ed.image(), initial);
        assert_eq!(ed.undo_stack.len(), history);
        let second = RgbaImage::from_pixel(8, 8, Rgba([0, 0, 255, 255]));
        second.save(&b)?;
        assert_eq!(ed.refresh_links()?, 2);
        assert_eq!(ed.image(), edited);
        ed.undo();
        assert_eq!(ed.image(), initial);
        ed.redo();
        assert_eq!(ed.image(), edited);
        ed.set_layer_visible(2, true);
        assert_eq!(ed.image(), second);
        Ok(())
    }
}
