use super::*;
use crate::pack::Compression;
use std::borrow::Cow;

// Integrate straight-alpha diffuse pixels over each destination texel.
// Integer overlap weights include fractional borders for odd dimensions.
// Hidden RGB must not tint a visible edge, but preserve its average where
// the footprint is entirely transparent.
pub(super) fn diffuse_mip(src: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    let (sw, sh) = src.dimensions();
    RgbaImage::from_fn(w, h, |x, y| {
        let (left, top) = (x * sw, y * sh);
        let (right, bottom) = (left + sw, top + sh);
        let mut rgb = [0u64; 3];
        let mut hidden = [0u64; 3];
        let mut alpha = 0u64;
        for sy in top / h..bottom.div_ceil(h) {
            let dy = bottom.min((sy + 1) * h) - top.max(sy * h);
            for sx in left / w..right.div_ceil(w) {
                let dx = right.min((sx + 1) * w) - left.max(sx * w);
                let area = u64::from(dx) * u64::from(dy);
                let p = src.get_pixel(sx, sy);
                let opacity = u64::from(p[3]) * area;
                alpha += opacity;
                for i in 0..3 {
                    rgb[i] += u64::from(p[i]) * opacity;
                    if opacity == 0 {
                        hidden[i] += u64::from(p[i]) * area;
                    }
                }
            }
        }
        let area = u64::from(sw) * u64::from(sh);
        let mut out = Rgba([0; 4]);
        for i in 0..3 {
            out[i] = if alpha > 0 {
                (rgb[i] + alpha / 2) / alpha
            } else {
                (hidden[i] + area / 2) / area
            } as u8;
        }
        out[3] = ((alpha + area / 2) / area) as u8;
        out
    })
}

impl TextureEditor {
    pub(super) fn encode_export(
        &mut self,
        header: &mut [u8; 16],
        setting: Encoding,
        used: &mut usize,
        replacement: Option<RgbaImage>,
    ) -> Result<bool> {
        self.encode_filtered(header, setting, used, replacement, false)
    }

    pub(super) fn encode_filtered(
        &mut self,
        header: &mut [u8; 16],
        setting: Encoding,
        used: &mut usize,
        replacement: Option<RgbaImage>,
        weighted: bool,
    ) -> Result<bool> {
        let reduce = |src: &RgbaImage, w, h| {
            if weighted {
                diffuse_mip(src, w, h)
            } else {
                resize(src, w, h, Triangle)
            }
        };
        ensure!(
            matches!(setting.mip_levels, None | Some(1..=15)),
            "Expected 1 to 15 mip levels"
        );
        let t = self.descriptor;
        let (w, h) = if let Some([width, height]) = setting.dimensions {
            ensure!(
                (1..=4096).contains(&width) && (1..=4096).contains(&height),
                "Export width and height must be 1 to 4096 pixels"
            );
            (width, height)
        } else {
            self.dimensions()
        };
        let n = setting
            .mip_levels
            .unwrap_or_else(|| self.levels.saturating_sub(self.reductions()).max(1))
            .min((w.max(h).ilog2() + 1) as u8);
        let original_tag = self.file.buffers().read::<4>(t + 88)?;
        let (format, tag) = match setting.compression {
            None => (self.format, original_tag),
            Some(Compression::AutoAlpha) => {
                if replacement
                    .as_ref()
                    .unwrap_or(&self.original)
                    .pixels()
                    .all(|p| p[3] == 255)
                {
                    (Some(Format::Legacy(Bc::Bc1)), *b"DXT1")
                } else {
                    (Some(Format::Legacy(Bc::Bc3)), *b"DXT5")
                }
            }
            Some(Compression::Dxt1) => (Some(Format::Legacy(Bc::Bc1)), *b"DXT1"),
            Some(Compression::Dxt3) => (Some(Format::Legacy(Bc::Bc2)), *b"DXT3"),
            Some(Compression::Dxt5) => (Some(Format::Legacy(Bc::Bc3)), *b"DXT5"),
            Some(Compression::Bc4) => (Some(Format::Legacy(Bc::Bc4)), *b"ATI1"),
            Some(Compression::Bc5) => (Some(Format::Legacy(Bc::Bc5)), *b"ATI2"),
            Some(Compression::Rgba) => (None, 21u32.to_le_bytes()),
        };
        let preserve =
            replacement.is_none() && tag == original_tag && (w, h) == self.original.dimensions();
        if preserve && self.levels == n {
            return Ok(false);
        }
        let stride = u16::try_from(match &tag {
            b"DXT1" | b"ATI1" | b"BC4U" => w.div_ceil(2),
            b"DXT3" | b"DXT5" | b"ATI2" | b"BC5U" | b"BC7 " => w,
            _ => w * raw_size(tag[0]) as u32,
        })
        .context("Texture row is too wide")?;
        let end = self.pixels + self.storage_bytes();
        let len: usize = (0..n)
            .map(|level| bytes(format, tag[0], (w >> level).max(1), (h >> level).max(1)))
            .sum();
        let start = if len <= end - self.pixels {
            self.pixels
        } else {
            let flags = u32::from_le_bytes(header[12..16].try_into()?);
            let (next, size, offset) =
                growth::allocate(flags, *used, len, (256 << 20) - self.file.1)?;
            *used = offset + len;
            header[12..16].copy_from_slice(&next.to_le_bytes());
            self.file.0.resize(self.file.1 + size, 0);
            self.file.0[t + 112..t + 120]
                .copy_from_slice(&(0x60000000u64 + offset as u64).to_le_bytes());
            self.file.1 + offset
        };
        let mut img = if let Some(image) = replacement {
            ensure!(
                image.dimensions() == (w, h),
                "Replacement dimensions changed"
            );
            Cow::Owned(image)
        } else if setting.dimensions.is_some() && (w, h) != self.original.dimensions() {
            Cow::Owned(reduce(&self.original, w, h))
        } else if self.layers.is_empty() {
            Cow::Borrowed(&self.original)
        } else {
            Cow::Owned(self.image())
        };
        let padded = format.is_none() && self.stride > w as usize * raw_size(tag[0]);
        let mut src = self.pixels;
        let data = &mut self.file.0;
        data[t + 80..t + 82].copy_from_slice(&(w as u16).to_le_bytes());
        data[t + 82..t + 84].copy_from_slice(&(h as u16).to_le_bytes());
        data[t + 86..t + 88].copy_from_slice(&stride.to_le_bytes());
        data[t + 88..t + 92].copy_from_slice(&tag);
        data[t + 93] = n;
        let mut at = start;
        for level in 0..n {
            let (w, h) = ((w >> level).max(1), (h >> level).max(1));
            let size = bytes(format, tag[0], w, h);
            if preserve && level < self.levels {
                // The output pitch is packed. Advance through the original
                // mip chain independently, including each row's padding.
                if padded {
                    let packed = w as usize * raw_size(tag[0]);
                    let pitch = (self.stride >> level).max(packed);
                    for row in 0..h as usize {
                        data.copy_within(src..src + packed, at + row * packed);
                        src += pitch;
                    }
                } else {
                    if src != at {
                        data.copy_within(src..src + size, at);
                    }
                    src += size;
                }
            } else if let Some(f) = format {
                f.compress(&img, w as usize, h as usize, &mut data[at..at + size])?;
            } else {
                encode_rows(tag[0], &img, &mut data[at..at + size]);
            }
            at += size;
            // Truncation only copies existing levels. Extending the chain still
            // requires every reduction to preserve the original filter result.
            if level + 1 < n && (!preserve || n > self.levels) {
                img = Cow::Owned(reduce(&img, (w / 2).max(1), (h / 2).max(1)));
            }
        }
        if start != self.pixels {
            data[self.pixels..end].fill(0)
        } else if at < end {
            data[at..end].fill(0);
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn odd_edges_and_fully_hidden_colour() {
        let mut src = RgbaImage::from_pixel(3, 1, Rgba([0, 255, 0, 0]));
        assert_eq!(
            diffuse_mip(&src, 1, 1).get_pixel(0, 0),
            &Rgba([0, 255, 0, 0])
        );
        src.put_pixel(2, 0, Rgba([200, 45, 12, 255]));
        let out = diffuse_mip(&src, 2, 1);
        assert_eq!(out.get_pixel(1, 0), &Rgba([200, 45, 12, 170]));
        assert_eq!(
            diffuse_mip(&src, 1, 1).get_pixel(0, 0),
            &Rgba([200, 45, 12, 85])
        );
    }
}
