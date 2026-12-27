use super::{Layer, TextureEditor, TextureLayer};
use anyhow::{Context, Result, ensure};
use image::RgbaImage;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{BufReader, BufWriter, Read, Write},
    path::Path,
    sync::Arc,
};

// V1 uses LE u32 counts, raw RGBA8 and IEEE-754 UVs. Positive infinity
// in both axes separates disconnected stroke segments.
const MAGIC: &[u8; 8] = b"VCLAYER\x01";
const MAX_BYTES: u64 = 256 << 20;

fn read<const N: usize>(r: &mut impl Read) -> Result<[u8; N]> {
    let mut bytes = [0; N];
    r.read_exact(&mut bytes)?;
    Ok(bytes)
}
fn number(r: &mut impl Read) -> Result<u32> {
    Ok(u32::from_le_bytes(read(r)?))
}
fn check_half(w: u32, h: u32) -> Result<()> {
    ensure!(
        w >= 8 && h >= 8 && w.is_multiple_of(8) && h.is_multiple_of(8),
        "Invalid resolution layer"
    );
    Ok(())
}

impl TextureEditor {
    pub fn save_stack(&self, path: &Path) -> Result<()> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        let mut out = BufWriter::new(temp.as_file_mut());
        let mut remaining = MAX_BYTES;
        let mut put = |data: &[u8]| -> Result<()> {
            remaining = remaining
                .checked_sub(data.len() as u64)
                .context("Layer archive exceeds 256 MiB")?;
            out.write_all(data)?;
            Ok(())
        };
        put(MAGIC)?;
        let (w, h) = self.original.dimensions();
        put(&w.to_le_bytes())?;
        put(&h.to_le_bytes())?;
        put(&Sha256::digest(self.original.as_raw()))?;
        ensure!(self.layers.len() <= 4096, "Too many layers");
        put(&(self.layers.len() as u32).to_le_bytes())?;
        let mut total_points = 0;
        for layer in &self.layers {
            ensure!(layer.name.len() <= 1024, "Layer name exceeds 1024 bytes");
            put(&(layer.name.len() as u32).to_le_bytes())?;
            put(layer.name.as_bytes())?;
            put(&[u8::from(layer.visible), layer.opacity])?;
            match &layer.operation {
                Layer::Half => put(&[0])?,
                Layer::Stroke(points, radius, color) => {
                    total_points += points.len();
                    ensure!(total_points <= 1_048_576, "Too many brush samples");
                    put(&[if color.is_some() { 1 } else { 3 }])?;
                    put(&radius.to_le_bytes())?;
                    if let Some(rgba) = color {
                        put(rgba)?;
                    }
                    put(&(points.len() as u32).to_le_bytes())?;
                    for [x, y] in points.iter() {
                        put(&x.to_le_bytes())?;
                        put(&y.to_le_bytes())?;
                    }
                }
                Layer::Replacement(image) => {
                    put(&[2])?;
                    put(&image.width().to_le_bytes())?;
                    put(&image.height().to_le_bytes())?;
                    put(image.as_raw())?;
                }
            }
        }
        out.flush()?;
        drop(out);
        temp.as_file().sync_all()?;
        temp.persist_noclobber(path)
            .context("Choose an unused layer archive filename")?;
        Ok(())
    }

    pub fn load_stack(&mut self, path: &Path) -> Result<()> {
        let source = File::open(path)?;
        let size = source.metadata()?.len();
        ensure!(size <= MAX_BYTES, "Layer archive exceeds 256 MiB");
        let mut input = BufReader::new(source).take(size);
        ensure!(
            &read::<8>(&mut input)? == MAGIC,
            "Unsupported layer archive version"
        );
        let dims = (number(&mut input)?, number(&mut input)?);
        ensure!(
            dims == self.original.dimensions()
                && read::<32>(&mut input)?[..] == Sha256::digest(self.original.as_raw())[..],
            "Open the matching original texture first"
        );
        let count = number(&mut input)?;
        ensure!(count <= 4096, "Too many layers");
        let mut layers = Vec::with_capacity(count as usize);
        let (mut w, mut h) = dims;
        let mut total_points = 0;
        for _ in 0..count {
            let n = number(&mut input)?;
            ensure!(n <= 1024, "Invalid layer name length");
            let mut name = vec![0; n as usize];
            input.read_exact(&mut name)?;
            let name = String::from_utf8(name)?;
            let [visible, opacity, kind] = read(&mut input)?;
            ensure!(visible <= 1, "Invalid layer visibility");
            let operation = match kind {
                0 => {
                    ensure!(opacity == 255, "Resolution layers cannot fade");
                    check_half(w, h)?;
                    w /= 2;
                    h /= 2;
                    Layer::Half
                }
                1 | 3 => {
                    let radius = number(&mut input)?;
                    let color = if kind == 1 {
                        Some(read(&mut input)?)
                    } else {
                        None
                    };
                    let n = number(&mut input)?;
                    ensure!(radius <= 4096 && (1..=4096).contains(&n), "Invalid stroke");
                    total_points += n;
                    ensure!(total_points <= 1_048_576, "Too many brush samples");
                    let mut points = Vec::with_capacity(n as usize);
                    for _ in 0..n {
                        let uv = [
                            f32::from_le_bytes(read(&mut input)?),
                            f32::from_le_bytes(read(&mut input)?),
                        ];
                        ensure!(
                            uv.iter().all(|v| v.is_finite()) || uv == [f32::INFINITY; 2],
                            "Invalid stroke coordinate"
                        );
                        points.push(uv);
                    }
                    Layer::Stroke(Arc::new(points), radius, color)
                }
                2 => {
                    let width = number(&mut input)?;
                    let height = number(&mut input)?;
                    ensure!(
                        width > 0 && height > 0 && width <= dims.0 && height <= dims.1,
                        "Invalid replacement dimensions"
                    );
                    let bytes = u64::from(width) * u64::from(height) * 4;
                    ensure!(bytes <= input.limit(), "Truncated texture layer");
                    let mut data = vec![0; bytes as usize];
                    input.read_exact(&mut data)?;
                    Layer::Replacement(Arc::new(
                        RgbaImage::from_raw(width, height, data).context("Invalid replacement")?,
                    ))
                }
                _ => anyhow::bail!("Unknown layer operation"),
            };
            layers.push(TextureLayer {
                name,
                visible: visible == 1,
                opacity,
                operation,
                external_path: None,
            });
        }
        ensure!(input.limit() == 0, "Unexpected data after last layer");
        self.record_edit();
        self.layers = layers;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor() -> TextureEditor {
        TextureEditor::for_test("base.ytd", RgbaImage::new(16, 16))
    }

    #[test]
    fn restore_layer_reveals_original_rgba_after_resize_and_reopen() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("restore.vclayers");
        let mut source = editor();
        source.paint([0.5, 0.5], 12, [255; 4]);
        assert!(source.optimize());
        source.restore([0.5, 0.5], 1);
        assert!(source.extend_stroke([0.625, 0.5]));
        let restored = source.image();
        assert_eq!(restored[(4, 4)].0, [0; 4]);
        assert_eq!(restored[(1, 1)].0, [255; 4]);
        source.set_layer_opacity(2, 128);
        assert_eq!(source.image()[(4, 4)].0, [127; 4]);
        source.save_stack(&path)?;
        let mut target = editor();
        target.load_stack(&path)?;
        assert_eq!(target.image(), source.image());
        target.set_layer_visible(2, false);
        assert_eq!(target.image()[(4, 4)].0, [255; 4]);
        target.undo();
        assert_eq!(target.image(), source.image());
        Ok(())
    }

    #[test]
    fn stack_is_portable_and_one_undo_step() -> Result<()> {
        let root = tempfile::tempdir()?;
        let png = root.path().join("art.png");
        let path = root.path().join("art.vclayers");
        let mut source = editor();
        RgbaImage::from_pixel(16, 16, image::Rgba([1, 2, 3, 255])).save(&png)?;
        source.reload_external_png(&png)?;
        source.paint([0.1, 0.2], 1, [255; 4]);
        source.break_stroke();
        source.extend_stroke([0.3, 0.4]);
        source.set_layer_name(1, "花".into());
        source.set_layer_opacity(1, 120);
        assert!(source.optimize());
        source.paint([0.2, 0.3], 1, [240; 4]);
        source.set_layer_visible(3, false);
        source.save_stack(&path)?;
        assert!(source.save_stack(&path).is_err());
        std::fs::remove_file(png)?;
        let mut target = editor();
        target.load_stack(&path)?;
        assert_eq!(target.image(), source.image());
        assert_eq!(target.layers[1].name, "花");
        assert_eq!(target.layers[1].opacity, 120);
        assert!(!target.layers[3].visible);
        assert!(target.layers[0].external_path.is_none());
        target.undo();
        assert!(target.layers.is_empty());
        target.redo();
        assert_eq!(target.image(), source.image());
        Ok(())
    }
    #[test]
    fn invalid_stack_does_not_mutate_history() -> Result<()> {
        let root = tempfile::tempdir()?;
        let file = root.path().join("test.vclayers");
        let mut source = editor();
        source.paint([0.3, 0.4], 1, [255; 4]);
        source.save_stack(&file)?;
        let mut target = editor();
        target.original.get_pixel_mut(0, 0).0[0] = 1;
        assert!(target.load_stack(&file).is_err());
        target.original.get_pixel_mut(0, 0).0[0] = 0;
        let bytes = std::fs::read(&file)?;
        for cut in [0, 8, bytes.len() - 1] {
            std::fs::write(&file, &bytes[..cut])?;
            assert!(target.load_stack(&file).is_err());
        }
        assert!(!target.can_undo());
        Ok(())
    }
}
