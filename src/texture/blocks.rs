use anyhow::Result;
use pnblock::{PixelFormat, Pixels, PixelsMut, bc7};

/// The same block layout is used for embedded maps, external dictionaries,
/// mip levels and editor output. Existing BC1–5 encoding remains unchanged.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Format {
    Legacy(texpresso::Format),
    Bc7,
}

impl Format {
    pub(crate) fn compressed_size(self, w: usize, h: usize) -> usize {
        match self {
            Self::Legacy(f) => f.compressed_size(w, h),
            Self::Bc7 => w.div_ceil(4) * h.div_ceil(4) * 16,
        }
    }

    pub(crate) fn decompress(self, src: &[u8], w: usize, h: usize, dst: &mut [u8]) -> Result<()> {
        match self {
            Self::Legacy(f) => f.decompress(src, w, h, dst),
            Self::Bc7 => pnblock::decode(
                pnblock::Format::Bc7,
                src,
                PixelsMut::new(dst, w as u32, h as u32, w * 4, PixelFormat::Rgba8),
            )?,
        }
        Ok(())
    }

    pub(super) fn compress(self, src: &[u8], w: usize, h: usize, dst: &mut [u8]) -> Result<()> {
        match self {
            Self::Legacy(f) => f.compress(
                src,
                w,
                h,
                texpresso::Params {
                    algorithm: texpresso::Algorithm::RangeFit,
                    ..Default::default()
                },
                dst,
            ),
            Self::Bc7 => {
                let encoder = bc7::Encoder::new(bc7::Settings::new(pnblock::Effort::Fastest));
                encoder.encode(Pixels::rgba8(src, w as u32, h as u32, w * 4), dst)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bc7_preserves_alpha_and_crops_partial_blocks() -> Result<()> {
        let rgba = [192, 80, 15, 113].repeat(15);
        let format = Format::Bc7;
        let mut blocks = vec![0; format.compressed_size(5, 3)];
        assert_eq!(blocks.len(), 32);
        format.compress(&rgba, 5, 3, &mut blocks)?;
        let mut pixels = vec![0; rgba.len()];
        format.decompress(&blocks, 5, 3, &mut pixels)?;
        assert_eq!(pixels, rgba);
        assert!(format.decompress(&blocks[..31], 5, 3, &mut pixels).is_err());
        Ok(())
    }
}
