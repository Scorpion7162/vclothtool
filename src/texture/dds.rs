use crate::preview::Resource;
use anyhow::{Context, Result, ensure};
use std::{
    io::{Read, Write},
    path::Path,
};

// Both callers validate dimensions and legacy surface flags before reading
// the DX10 extension. Leave other DXGI formats to the caller's decoder.
pub(super) fn bc7_surface(
    mut input: impl Read,
    w: u32,
    h: u32,
) -> Result<Option<image::RgbaImage>> {
    let mut dx10 = [0; 20];
    input
        .read_exact(&mut dx10)
        .context("Truncated DDS DX10 header")?;
    let field = |at: usize| u32::from_le_bytes(dx10[at..at + 4].try_into().unwrap());
    // BC7_UNORM and BC7_UNORM_SRGB carry the same encoded channel values.
    if !matches!(field(0), 98 | 99) {
        return Ok(None);
    }
    ensure!(
        field(4) == 3 && field(8) & 4 == 0 && field(12) == 1,
        "Choose one 2D BC7 DDS texture without cube faces or array layers."
    );
    let len = super::Format::Bc7.compressed_size(w as usize, h as usize);
    let mut blocks = vec![0; len];
    input
        .read_exact(&mut blocks)
        .context("Truncated DDS BC7 blocks")?;
    let mut image = image::RgbaImage::new(w, h);
    super::Format::Bc7.decompress(&blocks, w as usize, h as usize, image.as_mut())?;
    Ok(Some(image))
}

pub(super) fn compact_surface(
    header: &[u8; 128],
    mut input: impl Read,
) -> Result<Option<image::RgbaImage>> {
    let field = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().unwrap());
    let code = match (
        field(80),
        field(88),
        [field(92), field(96), field(100), field(104)],
    ) {
        (0x41, 16, [0x7c00, 0x3e0, 0x1f, 0x8000]) => 25,
        (2, 8, [0, 0, 0, 255]) => 28,
        (0x20000, 8, [255, 0, 0, 0]) => 50,
        _ => return Ok(None),
    };
    let (w, h) = (field(16), field(12));
    let packed = w as usize * super::raw_size(code);
    let pitch = if field(8) & 8 != 0 {
        field(20) as usize
    } else {
        packed
    };
    ensure!(
        (packed..=packed + 4096).contains(&pitch),
        "Invalid DDS row pitch"
    );
    let mut img = image::RgbaImage::new(w, h);
    let mut row = vec![0; pitch];
    for dst in img.chunks_exact_mut(w as usize * 4) {
        input.read_exact(&mut row)?;
        super::decode_rows(code, w as usize, pitch, &row, dst);
    }
    Ok(Some(img))
}

/// Read the top mip of legacy surfaces and DX10 BC7.
pub(super) fn raw_surface(path: &Path) -> Result<Option<image::RgbaImage>> {
    let mut file = std::io::BufReader::new(std::fs::File::open(path)?);
    let mut header = [0; 128];
    file.read_exact(&mut header)?;
    let field = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().unwrap());
    ensure!(
        &header[..4] == b"DDS " && field(4) == 124 && field(76) == 32,
        "Invalid DDS header"
    );
    let flags = field(80);
    let dx10 = flags & 4 != 0 && &header[84..88] == b"DX10";
    ensure!(field(112) == 0 && field(24) <= 1, "Choose a 2D DDS image");
    let (w, h) = (field(16), field(12));
    ensure!(
        (1..=8192).contains(&w) && (1..=8192).contains(&h),
        "Invalid DDS dimensions"
    );
    if dx10 {
        return bc7_surface(file, w, h);
    }
    if flags & 4 != 0 {
        let Ok(Some(format)) = super::legacy_format(header[84..88].try_into()?) else {
            return Ok(None);
        };
        let mut blocks = vec![0; format.compressed_size(w as usize, h as usize)];
        file.read_exact(&mut blocks)?;
        let mut img = image::RgbaImage::new(w, h);
        format.decompress(&blocks, w as usize, h as usize, &mut img)?;
        return Ok(Some(img));
    }
    if let Some(img) = compact_surface(&header, &mut file)? {
        return Ok(Some(img));
    }
    if flags & 64 == 0 {
        return Ok(None);
    }
    let bits = field(88);
    ensure!(matches!(bits, 24 | 32), "Expected RGB24 or RGBA32 DDS");
    let blue_first = match (field(92), field(96), field(100)) {
        (0xff0000, 0xff00, 0xff) => true,
        (0xff, 0xff00, 0xff0000) => false,
        _ => anyhow::bail!("Unsupported DDS channel masks"),
    };
    let alpha = flags & 1 != 0;
    ensure!(
        !alpha || (bits == 32 && field(104) == 0xff000000),
        "Unsupported DDS alpha mask"
    );
    let step = (bits / 8) as usize;
    let packed = w as usize * step;
    let stride = if field(8) & 8 != 0 {
        field(20) as usize
    } else {
        packed
    };
    ensure!(
        (packed..=packed + 4096).contains(&stride),
        "Invalid DDS row pitch"
    );
    ensure!(
        file.get_ref().metadata()?.len() >= 128 + stride as u64 * h as u64,
        "Incomplete DDS pixels"
    );
    let mut img = image::RgbaImage::new(w, h);
    let mut row = vec![0u8; stride];
    for pixels in img.rows_mut() {
        file.read_exact(&mut row)?;
        for (p, v) in pixels.zip(row[..packed].chunks_exact(step)) {
            let (r, b) = if blue_first {
                (v[2], v[0])
            } else {
                (v[0], v[2])
            };
            *p = image::Rgba([r, v[1], b, if alpha { v[3] } else { 255 }]);
        }
    }
    Ok(Some(img))
}

#[test]
fn padded_raw_dds() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("raw.dds");
    let mut bytes = [0u8; 136];
    bytes[..4].copy_from_slice(b"DDS ");
    for (at, n) in [
        (4, 124u32),
        (8, 8),
        (12, 2),
        (16, 1),
        (20, 4),
        (76, 32),
        (80, 64),
        (88, 24),
        (92, 0xff0000),
        (96, 0xff00),
        (100, 0xff),
    ] {
        bytes[at..at + 4].copy_from_slice(&n.to_le_bytes());
    }
    bytes[128..].copy_from_slice(&[10, 20, 30, 0, 40, 50, 60, 0]);
    std::fs::write(&path, bytes)?;
    assert_eq!(
        raw_surface(&path)?.unwrap().into_raw(),
        [30, 20, 10, 255, 60, 50, 40, 255]
    );
    std::fs::write(&path, &bytes[..135])?;
    assert!(raw_surface(&path).is_err());
    Ok(())
}

/// Number of complete mip levels written and the source descriptor's mip count.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DdsExport {
    pub mipmaps: u8,
    pub source_mipmaps: u8,
}

enum PixelFormat {
    Block {
        fourcc: [u8; 4],
        bytes: usize,
        dxgi: Option<u32>,
    },
    Raw {
        flags: u32,
        bits: u32,
        masks: [u32; 4],
    },
}

impl PixelFormat {
    fn from_tag(tag: [u8; 4]) -> Result<Self> {
        let block = |fourcc, bytes, dxgi| Self::Block {
            fourcc,
            bytes,
            dxgi,
        };
        let raw = |flags, bits, masks| Self::Raw { flags, bits, masks };
        Ok(match &tag {
            b"DXT1" => block(*b"DXT1", 8, None),
            b"DXT3" => block(*b"DXT3", 16, None),
            b"DXT5" => block(*b"DXT5", 16, None),
            b"ATI1" | b"BC4U" => block(*b"ATI1", 8, None),
            b"ATI2" | b"BC5U" => block(*b"ATI2", 16, None),
            b"BC7 " => block(*b"DX10", 16, Some(98)),
            [21, 0, 0, 0] => raw(0x41, 32, [0xff0000, 0xff00, 0xff, 0xff000000]),
            [22, 0, 0, 0] => raw(0x40, 32, [0xff0000, 0xff00, 0xff, 0]),
            [25, 0, 0, 0] => raw(0x41, 16, [0x7c00, 0x3e0, 0x1f, 0x8000]),
            [28, 0, 0, 0] => raw(0x2, 8, [0, 0, 0, 0xff]),
            [32, 0, 0, 0] => raw(0x41, 32, [0xff, 0xff00, 0xff0000, 0xff000000]),
            [50, 0, 0, 0] => raw(0x20000, 8, [0xff, 0, 0, 0]),
            _ => anyhow::bail!("Unsupported DDS format for texture tag {tag:?}"),
        })
    }
}

struct Mip {
    offset: usize,
    rows: usize,
    stride: usize,
    pitch: usize,
}

impl Mip {
    fn len(&self) -> usize {
        self.rows * self.stride
    }
}

pub(super) fn export(
    resource: &Resource,
    entries: &[usize],
    descriptor: usize,
    output: &Path,
) -> Result<DdsExport> {
    ensure!(descriptor + 120 <= resource.1, "Invalid texture descriptor");
    let b = resource.buffers();
    let start = b.ptr(descriptor + 112)?;
    let end = entries
        .iter()
        .copied()
        .filter(|&other| other != descriptor)
        .filter_map(|other| {
            (other + 120 <= resource.1)
                .then(|| b.ptr(other + 112).ok())
                .flatten()
        })
        .filter(|&offset| offset > start)
        .min()
        .unwrap_or(resource.0.len());

    export_bounded(resource, end, descriptor, output)
}

pub(super) fn export_bounded(
    resource: &Resource,
    end: usize,
    descriptor: usize,
    output: &Path,
) -> Result<DdsExport> {
    ensure!(
        output
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dds")),
        "Choose a .dds output"
    );
    let b = resource.buffers();
    ensure!(descriptor + 120 <= resource.1, "Invalid texture descriptor");
    let width = b.short(descriptor + 80)?;
    let height = b.short(descriptor + 82)?;
    ensure!(width > 0 && height > 0, "Invalid DDS dimensions");
    ensure!(
        b.short(descriptor + 84)? <= 1,
        "Only 2D textures can be exported as DDS"
    );
    let stride = b.short(descriptor + 86)?;
    let format = PixelFormat::from_tag(b.read(descriptor + 88)?)?;
    let source_mipmaps = b.read::<1>(descriptor + 93)?[0].max(1);
    ensure!(
        u32::from(source_mipmaps) <= width.max(height).ilog2() + 1,
        "Invalid mip count"
    );
    let start = b.ptr(descriptor + 112)?;
    ensure!(start >= resource.1, "Invalid texture pixel page");
    let mut mips = Vec::with_capacity(source_mipmaps as usize);
    let mut offset = start;
    for level in 0..source_mipmaps {
        let w = (width >> level).max(1);
        let h = (height >> level).max(1);
        let (rows, stored_stride, pitch) = match format {
            PixelFormat::Block { bytes, .. } => {
                let pitch = w.div_ceil(4) * bytes;
                (h.div_ceil(4), pitch, pitch)
            }
            PixelFormat::Raw { bits, .. } => {
                let pitch = w * (bits as usize / 8);
                let packed = width * (bits as usize / 8);
                ensure!(stride >= packed, "Invalid texture row pitch");
                let stored_stride = if stride > packed {
                    (stride >> level).max(pitch)
                } else {
                    pitch
                };
                (h, stored_stride, pitch)
            }
        };
        let mip = Mip {
            offset,
            rows,
            stride: stored_stride,
            pitch,
        };
        offset += mip.len();
        if offset > end {
            break;
        }
        mips.push(mip);
    }
    // Some Legacy allocations represent the tail as stride × height divided
    // by four per level. When a complete DDS chain does not fit, only export
    // whole levels within both that allocation length and the next entry.
    if mips.len() < source_mipmaps as usize && matches!(format, PixelFormat::Block { .. }) {
        let limit = start + super::legacy_chain_bytes(stride, height, source_mipmaps);
        mips.retain(|mip| mip.offset + mip.len() <= limit);
    }
    let first = mips.first().context("Missing a complete base mip level")?;
    let mipmaps = mips.len() as u8;
    let (pitch_or_size_flag, pitch_or_size) = match format {
        PixelFormat::Raw { .. } => (0x8, first.pitch),
        PixelFormat::Block { .. } => (0x80000, first.len()),
    };

    // Microsoft DDS_HEADER and DDS_PIXELFORMAT, plus DDS_HEADER_DXT10 for BC7.
    let mut header = [0; 124];
    let mut put = |index: usize, value: u32| {
        header[index..index + 4].copy_from_slice(&value.to_le_bytes());
    };
    put(0, 124);
    put(
        4,
        0x1007 | pitch_or_size_flag | if mipmaps > 1 { 0x20000 } else { 0 },
    );
    put(8, height as u32);
    put(12, width as u32);
    put(16, pitch_or_size as u32);
    put(24, u32::from(mipmaps));
    put(72, 32);
    put(104, 0x1000 | if mipmaps > 1 { 0x400008 } else { 0 });
    let dxgi = match format {
        PixelFormat::Block { fourcc, dxgi, .. } => {
            put(76, 0x4);
            put(80, u32::from_le_bytes(fourcc));
            dxgi
        }
        PixelFormat::Raw { flags, bits, masks } => {
            put(76, flags);
            put(84, bits);
            for (i, mask) in masks.into_iter().enumerate() {
                put(88 + i * 4, mask);
            }
            None
        }
    };

    let mut file = tempfile::NamedTempFile::new_in(
        output
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?;
    file.write_all(b"DDS ")?;
    file.write_all(&header)?;
    if let Some(dxgi) = dxgi {
        for value in [dxgi, 3, 0, 1, 0] {
            file.write_all(&value.to_le_bytes())?;
        }
    }
    for mip in mips {
        let bytes = &resource.0[mip.offset..mip.offset + mip.len()];
        if mip.pitch == mip.stride {
            file.write_all(bytes)?;
        } else {
            // Batch narrow padded rows without staging a second full surface.
            let mut writer = std::io::BufWriter::with_capacity(64 * 1024, &mut file);
            for row in bytes.chunks_exact(mip.stride) {
                writer.write_all(&row[..mip.pitch])?;
            }
            writer.flush()?;
        }
    }
    file.persist(output)?;
    Ok(DdsExport {
        mipmaps,
        source_mipmaps,
    })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::texture::{TextureEditor, write_resource};
    use std::fs;

    fn put(data: &mut [u8], offset: usize, word: u32) {
        data[offset..offset + 4].copy_from_slice(&word.to_le_bytes());
    }

    fn get(data: &[u8], offset: usize) -> u32 {
        u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap())
    }

    fn descriptor(data: &mut [u8], offset: usize, tag: [u8; 4], stride: u32, pixels: u32) {
        put(data, offset + 80, 8 | (8 << 16));
        put(data, offset + 84, 1 | (stride << 16));
        data[offset + 88..offset + 92].copy_from_slice(&tag);
        data[offset + 93] = 3;
        put(data, offset + 112, 0x60000000 + pixels);
    }

    pub(crate) fn fixture(
        path: &Path,
        embedded: bool,
        tag: [u8; 4],
        stride: u32,
        neighbor: u32,
    ) -> Result<Vec<u8>> {
        let mut data = vec![0; 1536];
        let dictionary = if embedded { 0xc0 } else { 0 };
        if embedded {
            put(&mut data, 0x30, 0x50000040);
            put(&mut data, 0x38, 1);
            put(&mut data, 0x40, 0x50000050);
            put(&mut data, 0x60, 0x50000090);
            put(&mut data, 0x98, 0x500000c0);
        }
        put(&mut data, dictionary + 0x30, 0x50000100);
        put(&mut data, dictionary + 0x38, 2);
        put(&mut data, 0x100, 0x50000110);
        put(&mut data, 0x108, 0x50000188);
        descriptor(&mut data, 0x110, tag, stride, 0);
        descriptor(&mut data, 0x188, *b"DXT1", 4, neighbor);
        for (index, pixel) in data[512..].iter_mut().enumerate() {
            *pixel = (index % 251) as u8;
        }
        if tag == *b"BC7 " {
            // Valid mode 6 blocks alternating opaque white and transparent black.
            for (i, block) in data[512..512 + neighbor as usize]
                .as_chunks_mut::<16>()
                .0
                .iter_mut()
                .enumerate()
            {
                block.fill(if i % 2 == 0 { 255 } else { 0 });
                block[0] = (block[0] & 0x80) | 0x40;
            }
        }
        let mut header = *b"RSC7\x0d\0\0\0\0\0\0\x08\0\0\0\x04";
        if embedded {
            header[4] = 165;
        }
        write_resource(path, &header, &data)?;
        Ok(data.split_off(512))
    }

    #[test]
    fn growing_multiple_entries_keeps_original_read_boundaries() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("small.ytd");
        let output = temp.path().join("expanded.ytd");
        fixture(&source, false, *b"DXT1", 4, 96)?;
        let setting = crate::pack::Encoding {
            compression: Some(crate::pack::Compression::Rgba),
            ..Default::default()
        };
        assert_eq!(
            crate::texture::export_mapped(
                &source,
                &output,
                None,
                &Default::default(),
                setting,
                &Default::default(),
                None,
            )?,
            2
        );
        for index in 0..2 {
            let original = TextureEditor::open_entry(&source, index)?;
            let result = TextureEditor::open_entry(&output, index)?;
            assert_eq!(result.original, original.original);
            assert_eq!(result.levels, original.levels);
            assert!(result.pixels >= original.file.0.len());
        }
        Ok(())
    }

    #[test]
    fn indexed_overrides_reject_missing_and_duplicate_names() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("duplicate.ytd");
        fixture(&source, false, *b"DXT1", 4, 96)?;
        for name in ["missing", "same"] {
            let (mut file, mut header) = crate::texture::read_resource(&source)?;
            for descriptor in [0x110, 0x188] {
                put(&mut file.0, descriptor + 40, 0x50000080);
            }
            file.0[0x80..0x85].copy_from_slice(b"same\0");
            let result = crate::texture::optimize_entries(
                &source,
                (file, &mut header),
                None,
                &[(name.to_string(), 512)].into(),
                Default::default(),
                &Default::default(),
                None,
            );
            assert!(
                result
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("missing or ambiguous")
            );
        }
        Ok(())
    }

    #[test]
    fn preserves_all_complete_compressed_mips_in_ytd_and_ydd() -> Result<()> {
        let temp = tempfile::tempdir()?;
        for (source, embedded) in [("external.ytd", false), ("embedded.ydd", true)] {
            let source = temp.path().join(source);
            let original = fixture(&source, embedded, *b"DXT1", 4, 96)?;
            let path = source.with_extension("dds");
            let source_file = fs::read(&source)?;
            let info = TextureEditor::export_entry_dds(&source, 0, &path)?;
            assert_eq!(
                info,
                DdsExport {
                    mipmaps: 3,
                    source_mipmaps: 3
                }
            );
            let dds = fs::read(&path)?;
            assert_eq!(&dds[..4], b"DDS ");
            assert_eq!(get(&dds, 4), 124);
            assert_eq!(get(&dds, 8), 0x000a1007);
            assert_eq!(get(&dds, 12), 8);
            assert_eq!(get(&dds, 16), 8);
            assert_eq!(get(&dds, 20), 32);
            assert_eq!(get(&dds, 28), 3);
            assert_eq!(&dds[84..88], b"DXT1");
            assert_eq!(&dds[128..], &original[..48]);

            let batch = source.with_extension("images");
            crate::texture::export_dictionary(&source, &batch, false)?;
            for index in 0..2 {
                let png = image::open(batch.join(format!("{index:03}.png")))?.into_rgba8();
                assert_eq!(png, TextureEditor::open_entry(&source, index)?.original());
            }
            let mut editor = TextureEditor::open_entry(&source, 0)?;
            editor.paint([0.1, 0.1], 4, [255, 0, 0, 255]);
            editor.export_dds(&path)?;
            assert_eq!(fs::read(&path)?, dds);
            assert_eq!(fs::read(&source)?, source_file);
        }
        Ok(())
    }

    #[test]
    fn exported_bc7_reopens_as_a_variation_link_and_replacement() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("external.ytd");
        fixture(&source, false, *b"BC7 ", 8, 96)?;
        let path = source.with_extension("dds");
        TextureEditor::export_entry_dds(&source, 0, &path)?;
        let mut bytes = fs::read(&path)?;
        for format in [98, 99] {
            put(&mut bytes, 128, format);
            fs::write(&path, &bytes)?;
            let image = TextureEditor::variation_pixels(&path)?;
            assert_eq!(image.dimensions(), (8, 8));
            assert_eq!(image.get_pixel(0, 0).0, [255; 4]);
            assert_eq!(image.get_pixel(7, 7).0, [0; 4]);
            assert_eq!(TextureEditor::read_linked(&path, (8, 8))?, image);
            assert_eq!(crate::texture::replacement::decode(&path)?, image);
        }
        for (at, value) in [(132, 4), (136, 4), (140, 0), (140, 2)] {
            let mut bad = bytes.clone();
            put(&mut bad, at, value);
            fs::write(&path, bad)?;
            assert!(TextureEditor::variation_pixels(&path).is_err());
            assert!(crate::texture::replacement::decode(&path).is_err());
        }
        for end in [147, 148 + 63] {
            fs::write(&path, &bytes[..end])?;
            assert!(TextureEditor::variation_pixels(&path).is_err());
            assert!(crate::texture::replacement::decode(&path).is_err());
        }
        Ok(())
    }

    #[test]
    fn stops_before_neighboring_texture_and_uses_dx10_for_bc7() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("embedded.ydd");
        let original = fixture(&source, true, *b"BC7 ", 8, 80)?;
        let path = source.with_extension("dds");
        let info = TextureEditor::export_entry_dds(&source, 0, &path)?;
        assert_eq!(
            info,
            DdsExport {
                mipmaps: 2,
                source_mipmaps: 3
            }
        );
        let dds = fs::read(&path)?;
        assert_eq!(get(&dds, 28), 2);
        assert_eq!(&dds[84..88], b"DX10");
        assert_eq!(get(&dds, 128), 98);
        assert_eq!(get(&dds, 132), 3);
        assert_eq!(get(&dds, 140), 1);
        assert_eq!(&dds[148..], &original[..80]);
        let batch = temp.path().join("batch");
        crate::texture::export_dictionary(&source, &batch, true)?;
        assert_eq!(fs::read(batch.join("000.dds"))?, dds);
        Ok(())
    }

    #[test]
    #[ignore = "Set VCLOTH_MATERIAL_YTD and VCLOTH_EMBEDDED_YDD to owned Legacy fixtures"]
    fn exports_owned_legacy_textures() -> Result<()> {
        let temp = tempfile::tempdir()?;
        for (var, index) in [("VCLOTH_MATERIAL_YTD", 0), ("VCLOTH_EMBEDDED_YDD", 1)] {
            let source = std::env::var_os(var)
                .map(std::path::PathBuf::from)
                .with_context(|| format!("Set {var}"))?;
            let (resource, header) = super::super::read_resource(&source)?;
            let entries = super::super::dictionary_entries(&resource, &header, &source)?;
            let b = resource.buffers();
            let start = b.ptr(entries[index] + 112)?;
            let path = temp.path().join(format!("{var}.dds"));
            let info = TextureEditor::export_entry_dds(&source, index, &path)?;
            let dds = fs::read(path)?;
            let offset = if &dds[84..88] == b"DX10" { 148 } else { 128 };
            let payload = &dds[offset..];
            assert!(info.mipmaps > 0 && info.mipmaps <= info.source_mipmaps);
            assert_eq!(get(&dds, 28), u32::from(info.mipmaps));
            assert_eq!(payload, &resource.0[start..start + payload.len()]);
            if let Some(next) = entries
                .iter()
                .filter_map(|&entry| b.ptr(entry + 112).ok())
                .filter(|&pixels| pixels > start)
                .min()
            {
                assert!(start + payload.len() <= next);
            }
        }
        Ok(())
    }

    #[test]
    fn replace_variation_requires_an_entry_and_preserves_its_neighbors() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("multi.ytd");
        fixture(&source, false, 21u32.to_le_bytes(), 36, 400)?;
        let before = fs::read(&source)?;
        let path = temp.path().join("blue.png");
        let blue = image::RgbaImage::from_pixel(8, 8, image::Rgba([10, 30, 240, 255]));
        blue.save(&path)?;
        let mut item = crate::pack::Item {
            textures: vec!["first.ytd".into(), source.to_string_lossy().into_owned()],
            ..Default::default()
        };
        let original = item.textures.clone();
        assert!(item.replace_variation(1, &path, None).is_err());
        assert!(item.replace_variation(1, &path, Some(2)).is_err());
        assert_eq!(item.textures, original);
        let _temp = item.replace_variation(1, &path, Some(0))?;
        let output = Path::new(&item.textures[1]);
        assert_eq!(item.textures[0], original[0]);
        assert_eq!(TextureEditor::open_entry(output, 0)?.original(), blue);
        assert_eq!(
            TextureEditor::open_entry(output, 1)?.original(),
            TextureEditor::open_entry(&source, 1)?.original()
        );
        assert_eq!(fs::read(source)?, before);
        Ok(())
    }

    #[test]
    fn edits_padded_mips_without_touching_padding_or_neighbors() -> Result<()> {
        let temp = tempfile::tempdir()?;
        for (ext, embedded) in [("ytd", false), ("ydd", true)] {
            for code in [21u32, 22, 32] {
                let source = temp.path().join(format!("raw{code}.{ext}"));
                let original = fixture(&source, embedded, code.to_le_bytes(), 36, 400)?;
                let before = fs::read(&source)?;
                let mut editor = TextureEditor::open_entry(&source, 0)?;
                let pixel = editor.original().get_pixel(0, 1).0;
                assert_eq!(
                    pixel,
                    match code {
                        21 => [38, 37, 36, 39],
                        22 => [38, 37, 36, 255],
                        _ => [36, 37, 38, 39],
                    }
                );
                assert_eq!(editor.storage_bytes(), 378);
                editor.paint([0.5, 0.5], 2, [231, 17, 58, 255]);
                let expected = editor.image();
                let edited = temp.path().join(format!("edit{code}.{ext}"));
                editor.save(&edited)?;
                let reopened = TextureEditor::open_entry(&edited, 0)?;
                assert_eq!(reopened.original(), expected);
                let raw = &reopened.file.0[reopened.pixels..];
                for (start, rows, stride, packed) in
                    [(0, 8, 36, 32), (288, 4, 18, 16), (360, 2, 9, 8)]
                {
                    for row in 0..rows {
                        let at = start + row * stride;
                        assert_eq!(
                            &raw[at + packed..at + stride],
                            &original[at + packed..at + stride]
                        );
                    }
                    assert_ne!(
                        &raw[start..start + rows * stride],
                        &original[start..start + rows * stride]
                    );
                }
                assert_eq!(&raw[378..], &original[378..]);
                assert_eq!(before, fs::read(source)?);
                // Batch optimization moves the backing bytes out of the editor.
                editor.add_layer("Half resolution", crate::texture::Layer::Half, None);
                let mut data = std::mem::take(&mut editor.file.0);
                editor.apply_edits(&mut data)?;
                assert_eq!(&data[editor.pixels + 378..], &original[378..]);
                assert_eq!(
                    &data[editor.descriptor + 86..editor.descriptor + 88],
                    &16u16.to_le_bytes()
                );
            }
        }
        Ok(())
    }

    #[test]
    fn changing_mip_count_repacks_each_retained_raw_row() -> Result<()> {
        let temp = tempfile::tempdir()?;
        for (ext, embedded) in [("ytd", false), ("ydd", true)] {
            for code in [21u32, 22, 32] {
                let source = temp.path().join(format!("raw{code}.{ext}"));
                let original = fixture(&source, embedded, code.to_le_bytes(), 36, 400)?;
                let before = fs::read(&source)?;
                let base = TextureEditor::open(&source)?.original();
                for levels in [1, 2, 4] {
                    let output = temp.path().join(format!("raw{code}-{levels}.{ext}"));
                    let setting = crate::pack::Encoding {
                        mip_levels: Some(levels),
                        ..Default::default()
                    };
                    assert_eq!(
                        crate::texture::export_mapped(
                            &source,
                            &output,
                            None,
                            &Default::default(),
                            Default::default(),
                            &[("Texture 1".to_string(), setting)].into(),
                            None,
                        )?,
                        1
                    );
                    let editor = TextureEditor::open(&output)?;
                    assert_eq!((editor.levels, editor.stride), (levels, 32));
                    assert_eq!(editor.original(), base);
                    let raw = &editor.file.0[editor.pixels..];
                    let mut dst = 0;
                    for (offset, rows, stride, packed) in
                        [(0, 8, 36, 32), (288, 4, 18, 16), (360, 2, 9, 8)]
                            .into_iter()
                            .take(levels as usize)
                    {
                        for row in 0..rows {
                            let src = offset + row * stride;
                            assert_eq!(&raw[dst..dst + packed], &original[src..src + packed]);
                            dst += packed;
                        }
                    }
                    assert_eq!(&raw[378..], &original[378..]);
                }
                assert_eq!(fs::read(&source)?, before);
            }
        }
        Ok(())
    }

    #[test]
    fn writes_native_raw_masks_and_removes_only_row_padding() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("external.ytd");
        let original = fixture(&source, false, 21u32.to_le_bytes(), 36, 400)?;
        let path = source.with_extension("dds");
        let info = TextureEditor::export_entry_dds(&source, 0, &path)?;
        assert_eq!(info.mipmaps, 3);
        let dds = fs::read(&path)?;
        assert_eq!(get(&dds, 20), 32);
        assert_eq!(get(&dds, 80), 0x41);
        assert_eq!(get(&dds, 88), 32);
        assert_eq!(get(&dds, 92), 0xff0000);
        assert_eq!(get(&dds, 104), 0xff000000);
        let expected = original[..288]
            .as_chunks::<36>()
            .0
            .iter()
            .flat_map(|line| &line[..32])
            .chain(
                original[288..360]
                    .as_chunks::<18>()
                    .0
                    .iter()
                    .flat_map(|line| &line[..16]),
            )
            .chain(
                original[360..378]
                    .as_chunks::<9>()
                    .0
                    .iter()
                    .flat_map(|line| &line[..8]),
            )
            .copied()
            .collect::<Vec<_>>();
        assert_eq!(&dds[128..], expected);
        Ok(())
    }
}
