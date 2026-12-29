use anyhow::{Context, Result, bail, ensure};
use image::{ImageFormat, ImageReader, RgbaImage};
use std::{
    fs::File,
    io::{BufReader, Read},
    path::Path,
};
use texpresso::Format;

const MAX_SIDE: u32 = 4096;
const MAX_BYTES: u64 = 128 * 1024 * 1024;

pub(super) fn decode(path: &Path) -> Result<RgbaImage> {
    let file = File::open(path)?;
    ensure!(
        file.metadata()?.len() <= MAX_BYTES,
        "Replacement image exceeds 128 MiB"
    );
    let mut reader = ImageReader::new(BufReader::new(file)).with_guessed_format()?;
    match reader.format() {
        Some(ImageFormat::Dds) => return decode_dds(reader.into_inner()),
        Some(ImageFormat::Png | ImageFormat::Jpeg) => (),
        _ => bail!("Choose a PNG, JPEG or DDS image."),
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_BYTES);
    reader.limits(limits);
    let image = reader
        .decode()
        .context("Cannot read replacement. Use a valid PNG or JPEG up to 4096 × 4096.")?;
    check_size(image.width(), image.height())?;
    Ok(image.into_rgba8())
}

fn check_size(w: u32, h: u32) -> Result<()> {
    ensure!(
        (1..=MAX_SIDE).contains(&w) && (1..=MAX_SIDE).contains(&h),
        "Replacement dimensions must be 1–4096 pixels per side. Found {w} × {h}."
    );
    Ok(())
}

// Only read the base level. The texture editor rebuilds the mip chain on export.
fn decode_dds(mut input: impl Read) -> Result<RgbaImage> {
    let mut header = [0u8; 128];
    input
        .read_exact(&mut header)
        .context("Truncated DDS header")?;
    let field = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().unwrap());
    ensure!(
        &header[..4] == b"DDS " && field(4) == 124 && field(76) == 32,
        "Invalid DDS header"
    );
    ensure!(
        field(24) <= 1 && field(112) & 0x20fe00 == 0,
        "Choose a 2D DDS texture, without cube faces or volume layers."
    );
    let (w, h) = (field(16), field(12));
    check_size(w, h)?;
    let flags = field(80);
    if let Some(image) = super::dds::compact_surface(&header, &mut input)? {
        return Ok(image);
    }
    if flags & 4 != 0 {
        let format = match &header[84..88] {
            b"DXT1" => Format::Bc1,
            b"DXT3" => Format::Bc2,
            b"DXT5" => Format::Bc3,
            b"ATI1" | b"BC4U" => Format::Bc4,
            b"ATI2" | b"BC5U" => Format::Bc5,
            b"DX10" => {
                return super::dds::bc7_surface(input, w, h)?
                    .context("Use BC7 UNORM or sRGB for DX10 DDS textures.");
            }
            _ => bail!("Use DXT1, DXT3, DXT5, BC4, BC5 or BC7 DDS compression."),
        };
        let mut blocks = vec![0; format.compressed_size(w as usize, h as usize)];
        input
            .read_exact(&mut blocks)
            .context("Truncated DDS blocks")?;
        let mut image = RgbaImage::new(w, h);
        format.decompress(&blocks, w as usize, h as usize, image.as_mut());
        return Ok(image);
    }
    ensure!(
        flags & 0x40 != 0 && field(88) == 32,
        "Use a 32-bit RGBA or BGRA DDS."
    );
    let bgra = match [field(92), field(96), field(100)] {
        [0xff, 0xff00, 0xff0000] => false,
        [0xff0000, 0xff00, 0xff] => true,
        _ => bail!("Unsupported DDS channel masks. Use RGBA or BGRA."),
    };
    let alpha = field(104);
    ensure!(
        matches!(alpha, 0 | 0xff000000),
        "Unsupported DDS alpha mask"
    );
    let pitch = if field(8) & 8 != 0 { field(20) } else { w * 4 };
    ensure!(
        pitch >= w * 4 && u64::from(pitch) * u64::from(h) <= MAX_BYTES,
        "Invalid DDS row pitch"
    );
    let mut image = RgbaImage::new(w, h);
    let padding = u64::from(pitch - w * 4);
    // Packed RGBA is already in the editor's layout. Read it directly, without
    // a separate read per row or a channel conversion pass.
    if padding == 0 && !bgra && alpha != 0 {
        input
            .read_exact(image.as_mut())
            .context("Truncated DDS pixels")?;
        return Ok(image);
    }
    for row in image.chunks_exact_mut(w as usize * 4) {
        input.read_exact(row).context("Truncated DDS pixels")?;
        if padding != 0 {
            ensure!(
                std::io::copy(&mut input.by_ref().take(padding), &mut std::io::sink())? == padding,
                "Truncated DDS row padding"
            );
        }
        for pixel in row.as_chunks_mut::<4>().0 {
            if bgra {
                pixel.swap(0, 2);
            }
            if alpha == 0 {
                pixel[3] = 255;
            }
        }
    }
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header() -> Vec<u8> {
        let mut data = vec![0u8; 128];
        data[..4].copy_from_slice(b"DDS ");
        for (at, value) in [
            (4, 124u32),
            (12, 1),
            (16, 1),
            (76, 32),
            (80, 0x41),
            (88, 32),
            (92, 0xff),
            (96, 0xff00),
            (100, 0xff0000),
            (104, 0xff000000),
        ] {
            data[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        data
    }

    #[test]
    fn raw_channels_and_row_padding() -> Result<()> {
        let mut bytes = header();
        bytes.extend([1, 2, 3, 4]);
        assert_eq!(decode_dds(&bytes[..])?.into_raw(), [1, 2, 3, 4]);
        assert!(decode_dds(&bytes[..131]).is_err());
        bytes.swap(92, 94);
        bytes.swap(100, 102);
        bytes[8] = 8;
        bytes[20] = 8;
        bytes[12] = 2;
        bytes.extend([0, 0, 0, 0, 5, 6, 7, 8, 0, 0, 0, 0]);
        assert_eq!(decode_dds(&bytes[..])?.into_raw(), [3, 2, 1, 4, 7, 6, 5, 8]);
        bytes[107] = 0;
        bytes[80] = 0x40;
        assert_eq!(decode_dds(&bytes[..])?.get_pixel(0, 1)[3], 255);
        Ok(())
    }

    #[test]
    fn block_formats_and_short_inputs() -> Result<()> {
        for code in [
            b"DXT1", b"DXT3", b"DXT5", b"ATI1", b"ATI2", b"BC4U", b"BC5U",
        ] {
            let mut bytes = header();
            bytes[80] = 4;
            bytes[84..88].copy_from_slice(code);
            bytes.resize(
                if matches!(code, b"DXT1" | b"ATI1" | b"BC4U") {
                    136
                } else {
                    144
                },
                255,
            );
            let dir = tempfile::tempdir()?;
            let path = dir.path().join("sample.dds");
            std::fs::write(&path, &bytes)?;
            assert_eq!(decode(&path)?.dimensions(), (1, 1));
            bytes.pop();
            assert!(decode_dds(&bytes[..]).is_err());
        }
        Ok(())
    }

    #[test]
    fn raster_formats_and_size_limits() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("image.png");
        image::RgbImage::new(3, 5).save(&path)?;
        assert_eq!(decode(&path)?.dimensions(), (3, 5));
        let jpeg = dir.path().join("image.jpg");
        image::RgbImage::new(4, 2).save(&jpeg)?;
        assert_eq!(decode(&jpeg)?.dimensions(), (4, 2));
        image::RgbImage::new(4097, 1).save(&path)?;
        assert!(decode(&path).is_err());
        std::fs::write(&path, b"invalid")?;
        assert!(decode(&path).is_err());
        for width in [0u32, 4097, u32::MAX] {
            let mut bytes = header();
            bytes[16..20].copy_from_slice(&width.to_le_bytes());
            assert!(
                decode_dds(&bytes[..])
                    .unwrap_err()
                    .to_string()
                    .contains("dimensions")
            );
        }
        Ok(())
    }
}
