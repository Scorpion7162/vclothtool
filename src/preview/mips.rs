use super::{Buffers, StoredPixels};
use anyhow::{Context, Result, ensure};
use image::RgbaImage;

/// Read the authored levels below the full-resolution CPU preview.
pub(super) fn decode(b: &Buffers<'_>, t: usize) -> Result<Vec<RgbaImage>> {
    let mut maps = Vec::new();
    walk(b, t, Some(&mut maps))?;
    Ok(maps)
}

pub(super) fn validate(b: &Buffers<'_>, t: usize) -> Result<()> {
    walk(b, t, None)
}

fn walk(b: &Buffers<'_>, t: usize, mut output: Option<&mut Vec<RgbaImage>>) -> Result<()> {
    ensure!(
        t.checked_add(120)
            .is_some_and(|end| end <= b.1 && end <= b.0.len()),
        "Invalid texture descriptor"
    );
    let w = b.short(t + 80)?;
    let h = b.short(t + 82)?;
    ensure!(
        (1..=16_777_216).contains(&(w * h)),
        "Unsupported texture size"
    );
    let levels = b.read::<1>(t + 93)?[0].max(1);
    ensure!(
        u32::from(levels) <= w.max(h).ilog2() + 1,
        "Invalid mip count"
    );
    if levels == 1 {
        return Ok(());
    }
    let tag = b.read::<4>(t + 88)?;
    let format = crate::texture::legacy_format(tag)?;
    let stride = b.short(t + 86)?;
    let start = b.ptr(t + 112)?;
    ensure!(start >= b.1, "Invalid texture pixel page");
    let mut remaining = &b.0[start..];

    for level in 0..levels {
        let width = (w >> level).max(1);
        let height = (h >> level).max(1);
        let pitch = crate::texture::raw_pitch(w, stride, tag[0], level);
        let len = match format {
            Some(f) => f.compressed_size(width, height),
            None => pitch.checked_mul(height).context("Invalid mip stride")?,
        };
        let (bytes, rest) = remaining
            .split_at_checked(len)
            .context("Truncated mip chain")?;
        remaining = rest;
        if level == 0 {
            continue;
        }
        let Some(maps) = output.as_deref_mut() else {
            continue;
        };
        crate::progress::checkpoint()?;
        let pixels = if let Some(f) = format {
            StoredPixels::Blocks(f, bytes)
        } else {
            StoredPixels::Rows {
                code: tag[0],
                stride: pitch,
                bytes,
            }
        };
        let mut image = RgbaImage::new(width as u32, height as u32);
        pixels.decode(width, image.as_mut())?;
        maps.push(image);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn descriptor(tag: [u8; 4], bytes: usize) -> Vec<u8> {
        let mut data = vec![0; 120 + bytes];
        data[80] = 4;
        data[82] = 4;
        data[88..92].copy_from_slice(&tag);
        data[93] = 3;
        data[112..120].copy_from_slice(&0x60000000u64.to_le_bytes());
        data
    }

    #[test]
    fn striped_decode_matches_whole_image_for_partial_blocks_and_padded_rows() -> Result<()> {
        let (width, height) = (1023, 259);
        let mut expected = vec![0; width * height * 4];
        let mut actual = vec![0; expected.len()];
        for tag in [*b"DXT1", *b"DXT5", *b"BC7 "] {
            let format = crate::texture::legacy_format(tag)?.unwrap();
            let bytes: Vec<u8> = (0..format.compressed_size(width, height))
                .map(|i| ((i / 17) as u8) | 1)
                .collect();
            format.decompress(&bytes, width, height, &mut expected)?;
            StoredPixels::Blocks(format, &bytes).decode(width, &mut actual)?;
            assert!(actual == expected, "strip boundary mismatch for {tag:?}");
        }
        let stride = width * 4 + 8;
        let bytes: Vec<u8> = (0..stride * height - 8).map(|i| (i / 11) as u8).collect();
        crate::texture::decode_rows(21, width, stride, &bytes, &mut expected);
        StoredPixels::Rows {
            code: 21,
            stride,
            bytes: &bytes,
        }
        .decode(width, &mut actual)?;
        assert!(actual == expected);
        Ok(())
    }

    #[test]
    fn cancellation_interrupts_valid_mip_chain() -> Result<()> {
        let data = descriptor(*b"DXT1", 24);
        let b = Buffers(&data, 120);
        let token = crate::progress::Cancellation::default();
        token.cancel();
        let cancelled = crate::progress::with_cancellation(Some(token), || decode(&b, 0));
        assert!(cancelled.is_err());
        assert_eq!(decode(&b, 0)?.len(), 2);
        Ok(())
    }

    #[test]
    fn packed_rage_rows_and_padded_mips_match() -> Result<()> {
        for (code, raw, expected) in [
            (21, [3, 2, 1, 4], [1, 2, 3, 4]),
            (22, [3, 2, 1, 4], [1, 2, 3, 255]),
            (25, [0x1f, 0xfc, 0, 0], [255, 0, 255, 255]),
            (25, [0, 0x42, 0, 0], [132, 132, 0, 0]),
            (28, [37, 0, 0, 0], [255, 255, 255, 37]),
            (32, [3, 2, 1, 4], [3, 2, 1, 4]),
            (50, [93, 0, 0, 0], [93, 93, 93, 255]),
        ] {
            let mut data = descriptor([code, 0, 0, 0], 168);
            data[86] = 32;
            for at in [120 + 3 * 32, 120 + 128 + 16, 120 + 128 + 32] {
                data[at..at + 4].copy_from_slice(&raw);
            }
            let b = Buffers(&data, 120);
            let tex = super::super::Texture::from_descriptor(&b, 0, std::iter::once(0))?;
            assert_eq!(&tex.data[48..52], &expected);
            let mips = decode(&b, 0)?;
            assert_eq!(mips[0][(0, 1)].0, expected);
            assert_eq!(mips[1][(0, 0)].0, expected);
        }
        Ok(())
    }

    #[test]
    fn padded_bgra_levels_skip_top_and_padding() -> Result<()> {
        let mut data = descriptor([22, 0, 0, 0], 128 + 32 + 8);
        data[86] = 32;
        data[264..268].copy_from_slice(&[1, 2, 3, 4]);
        data[280..284].copy_from_slice(&[5, 6, 7, 8]);
        let maps = decode(&Buffers(&data, 120), 0)?;
        assert_eq!(maps.len(), 2);
        assert_eq!(maps[0].dimensions(), (2, 2));
        assert_eq!(maps[0][(0, 1)].0, [3, 2, 1, 255]);
        assert_eq!(maps[1][(0, 0)].0, [7, 6, 5, 255]);
        Ok(())
    }

    #[test]
    fn tiny_mips_use_whole_blocks_and_reject_truncation() -> Result<()> {
        for (tag, len) in [
            (*b"DXT1", 8),
            (*b"DXT3", 16),
            (*b"DXT5", 16),
            (*b"BC7 ", 16),
            (*b"ATI1", 8),
            (*b"BC4U", 8),
            (*b"ATI2", 16),
            (*b"BC5U", 16),
        ] {
            let mut data = descriptor(tag, 3 * len);
            data[120 + 2 * len] = 99;
            validate(&Buffers(&data, 120), 0)?;
            let maps = decode(&Buffers(&data, 120), 0)?;
            assert_eq!(maps[1].dimensions(), (1, 1));
            if matches!(&tag, b"ATI1" | b"ATI2" | b"BC4U" | b"BC5U") {
                assert_eq!(maps[1][(0, 0)][0], 99);
            }
            data.pop();
            assert!(validate(&Buffers(&data, 120), 0).is_err());
            assert!(decode(&Buffers(&data, 120), 0).is_err());
        }
        Ok(())
    }

    #[test]
    fn corrupt_second_entry_is_rejected() -> Result<()> {
        let mut data = vec![0; 240 + 48];
        for (t, offset) in [(0, 0u64), (120, 24u64)] {
            data[t + 80] = 4;
            data[t + 82] = 4;
            data[t + 88..t + 92].copy_from_slice(b"DXT1");
            data[t + 93] = 3;
            data[t + 112..t + 120].copy_from_slice(&(0x60000000u64 + offset).to_le_bytes());
        }
        validate(&Buffers(&data, 240), 120)?;
        data.pop();
        validate(&Buffers(&data[..264], 240), 0)?;
        assert!(validate(&Buffers(&data, 240), 120).is_err());
        Ok(())
    }

    #[test]
    fn count_is_bounded_by_longer_edge() -> Result<()> {
        let mut data = descriptor([32, 0, 0, 0], 28);
        data[82] = 1;
        assert_eq!(decode(&Buffers(&data, 120), 0)?[0].dimensions(), (2, 1));
        data[93] = 4;
        assert!(decode(&Buffers(&data, 120), 0).is_err());
        data[93] = 0;
        assert!(decode(&Buffers(&data, 120), 0)?.is_empty());
        Ok(())
    }
}
