use super::*;
use crate::pack::Compression;
use serde::Serialize;
use sha2::{Digest, Sha256};

#[derive(Serialize)]
pub(crate) struct Map {
    pub name: String,
    pub role: &'static str,
    pub reason: Option<&'static str>,
    pub opacity_weighted: bool,
    pub original_format_id: u32,
    pub before: [u32; 2],
    pub after: [u32; 2],
    pub old_levels: u8,
    pub levels: u8,
    pub old_bytes: usize,
    pub bytes: usize,
    pub output: Option<&'static str>,
    pub alpha: bool,
    pub oversized: bool,
    pub unreferenced_candidate: bool,
    pub transparent_diffuse: bool,
    pub same_pixels_as: Option<String>,
    #[serde(skip)]
    pub digest: [u8; 32],
}

// Only collapse whole, identical RGBA blocks. Keep a 64-pixel floor
// for non-constant artwork and don't infer details from odd edges.
fn target(image: &RgbaImage, limit: u32) -> ([u32; 2], &'static str) {
    let (mut w, mut h) = image.dimensions();
    let flat = image.pixels().all(|p| p == image.get_pixel(0, 0));
    let cap = if flat {
        limit.clamp(1, 4)
    } else {
        limit.clamp(1, 4096)
    };
    let mut reason = "Compression";
    let mut step = 1;
    while !flat && w.min(h) >= 128 && w % 2 == 0 && h % 2 == 0 {
        let repeated = (0..h).step_by(2).all(|y| {
            (0..w).step_by(2).all(|x| {
                let (x, y) = (x * step, y * step);
                let p = image.get_pixel(x, y);
                p == image.get_pixel(x + step, y)
                    && p == image.get_pixel(x, y + step)
                    && p == image.get_pixel(x + step, y + step)
            })
        });
        if !repeated {
            break;
        }
        step *= 2;
        w /= 2;
        h /= 2;
        reason = "Repeated pixels";
    }
    while w.max(h) > cap {
        w = (w / 2).max(1);
        h = (h / 2).max(1);
        reason = if flat {
            "Solid colour"
        } else {
            "Resolution limit"
        };
    }
    ([w, h], reason)
}

fn role(mask: u8, embedded: bool, name: &str) -> (&'static str, bool) {
    if embedded {
        return match mask {
            0 => ("Unassigned", false),
            1 => ("Diffuse", true),
            2 => ("Normal", false),
            4 => ("Specular", false),
            _ => ("Shared", false),
        };
    }
    let lower = name.to_ascii_lowercase();
    match crate::preview::texture_role(&lower) {
        1 => ("Normal", false),
        2 => ("Specular", false),
        _ if lower
            .split(['_', '.', '-'])
            .any(|token| matches!(token, "diff" | "diffuse" | "albedo")) =>
        {
            ("Diffuse", true)
        }
        _ => ("Other", false),
    }
}

// Prepare one resource at a time. The caller owns the temporary output directory.
pub(crate) struct Analysed {
    file: Resource,
    header: [u8; 16],
    maps: Vec<Map>,
}

// Input errors can be reviewed per resource. Output errors must abort staging.
pub(crate) fn analyse(source: &Path, limits: [u32; 3]) -> Result<Analysed> {
    let (mut file, mut header) = read_resource(source)?;
    let entries = dictionary_entries(&file, &header, source)?;
    let names = TextureEditor::entry_names(&file, &entries)?;
    let embedded = is_ydd(source);
    ensure!(embedded || !entries.is_empty(), "Empty texture dictionary");
    let roles = if embedded && !entries.is_empty() {
        crate::preview::embedded_roles(&file.buffers())?
    } else {
        BTreeMap::new()
    };
    let layout = ValidatedLayout::new(&file, &entries)?;
    let end = file.0.len();
    let mut used = end - file.1;
    let mut maps = Vec::new();
    for (i, name) in names.into_iter().enumerate() {
        crate::progress::checkpoint()?;
        let mut editor = TextureEditor::from_resource_with_boundary(
            source.to_owned(),
            header,
            file,
            &entries,
            i,
            layout.boundaries[i].min(end),
        )?;
        let image = &editor.original;
        let original_format_id =
            u32::from_le_bytes(editor.file.buffers().read::<4>(editor.descriptor + 88)?);
        let (w, h) = image.dimensions();
        let digest = Sha256::new()
            .chain_update(w.to_le_bytes())
            .chain_update(h.to_le_bytes())
            .chain_update(image.as_raw())
            .finalize()
            .into();
        let mask = roles.get(&entries[i]).copied().unwrap_or_default();
        let limit = map_limit(limits, mask, (!embedded).then_some(name.as_str()));
        let alpha = image.pixels().any(|p| p[3] != 255);
        let ([x, y], reason) = target(image, limit.unwrap_or(4096));
        let (role, diffuse) = role(mask, embedded, &name);
        // Alpha can store material data on other maps. Only flag diffuse base levels.
        let transparent_diffuse = diffuse && alpha && image.pixels().all(|p| p[3] == 0);
        let weighted = diffuse && alpha && !transparent_diffuse;
        let levels = (x.max(y).ilog2() + 1) as u8;
        let format = Format::Legacy(if alpha { Bc::Bc3 } else { Bc::Bc1 });
        let bytes: usize = (0..levels)
            .map(|n| bytes(Some(format), 0, (x >> n).max(1), (y >> n).max(1)))
            .sum();
        let old_bytes = editor.storage_bytes();
        let old_levels = editor.levels;
        // Never discard an unrecognised sampler or transcode a map for no gain.
        let exact = (reason == "Repeated pixels" && limit.is_some() && bytes < old_bytes)
            .then(|| resize(image, x, y, image::imageops::FilterType::Nearest));
        let changed = limit.is_some()
            && bytes < old_bytes
            && editor.encode_filtered(
                &mut header,
                Encoding {
                    dimensions: Some([x, y]),
                    compression: Some(if alpha {
                        Compression::Dxt5
                    } else {
                        Compression::Dxt1
                    }),
                    mip_levels: Some(levels),
                },
                &mut used,
                exact,
                weighted,
            )?;
        maps.push(Map {
            name,
            role,
            reason: changed.then_some(reason),
            opacity_weighted: changed && weighted && (x != w || y != h || levels > 1),
            original_format_id,
            before: [w, h],
            after: if changed { [x, y] } else { [w, h] },
            old_levels,
            levels: if changed { levels } else { old_levels },
            old_bytes,
            bytes: if changed { bytes } else { old_bytes },
            output: changed.then_some(if alpha { "DXT5" } else { "DXT1" }),
            alpha,
            oversized: limit.is_some_and(|n| w.max(h) > n),
            unreferenced_candidate: limit.is_none(),
            transparent_diffuse,
            same_pixels_as: None,
            digest,
        });
        file = editor.file;
    }
    Ok(Analysed { file, header, maps })
}

impl Analysed {
    pub(crate) fn stage(self, output: &Path, source_size: u64) -> Result<Vec<Map>> {
        let Self { file, header, maps } = self;
        if maps.iter().any(|map| map.output.is_some()) {
            fs::create_dir(
                output
                    .parent()
                    .context("Missing resource output directory")?,
            )?;
            // A smaller mip chain can still produce a larger RSC7 container.
            // Retry only regressions, without re-encoding the texture pixels.
            let mut best = write_resource_file(output, &header, &file.0)?;
            let size = best.as_file().metadata()?.len();
            if size > source_size {
                crate::progress::checkpoint()?;
                let candidate =
                    deflate_resource(output, &header, &file.0, flate2::Compression::default())?;
                if candidate.as_file().metadata()?.len() < size {
                    best = candidate;
                }
            }
            best.persist_noclobber(output)?;
        }
        Ok(maps)
    }
}

#[cfg(test)]
pub(crate) fn stage(source: &Path, output: &Path, limits: [u32; 3]) -> Result<Vec<Map>> {
    analyse(source, limits)?.stage(output, fs::metadata(source)?.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_maps_shrink_but_even_one_alpha_difference_preserves_detail() {
        let mut image = RgbaImage::from_pixel(128, 64, Rgba([100, 99, 44, 255]));
        assert_eq!(target(&image, 128).0, [4, 2]);
        image.put_pixel(63, 22, Rgba([100, 99, 44, 254]));
        assert_eq!(target(&image, 128).0, [128, 64]);
        assert_eq!(target(&image, 64).0, [64, 32]);
    }

    #[test]
    fn exact_repetition_includes_alpha_and_respects_caps() {
        let mut image = RgbaImage::from_fn(512, 256, |x, y| {
            Rgba([(x / 4) as u8, (y / 4) as u8, 9, 255])
        });
        assert_eq!(target(&image, 1024), ([128, 64], "Repeated pixels"));
        assert_eq!(target(&image, 64), ([64, 32], "Resolution limit"));
        image.put_pixel(511, 255, Rgba([127, 63, 9, 254]));
        assert_eq!(target(&image, 1024), ([512, 256], "Compression"));
        let odd = RgbaImage::from_fn(129, 256, |x, _| Rgba([(x / 2) as u8, 2, 3, 255]));
        assert_eq!(target(&odd, 1024).0, [129, 256]);
    }

    #[test]
    fn roles_do_not_treat_packed_data_as_opacity() {
        for mask in 0..8 {
            assert_eq!(role(mask, true, "diffuse").1, mask == 1);
        }
        assert_eq!(role(0, false, "TEEF_DIFF_001"), ("Diffuse", true));
        assert_eq!(role(0, false, "tex_diff_spec"), ("Specular", false));
        assert!(!role(0, false, "Texture 2").1);
    }

    #[test]
    fn transparent_base_is_a_diffuse_only_finding() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let base = dir.path().join("base.ytd");
        dictionary_fixture(&base, false, 32u32.to_le_bytes(), 32, 400)?;
        let (mut file, header) = read_resource(&base)?;
        let data = &mut file.0;
        data[0x110 + 40..0x110 + 48].copy_from_slice(&0x50000080u64.to_le_bytes());
        for p in data[512..768].chunks_exact_mut(4) {
            p.copy_from_slice(&[255, 42, 17, 0]);
        }
        for (name, alpha, flagged) in [
            ("shirt_diff", 0, true),
            ("shirt_spec", 0, false),
            ("shirt_norm", 0, false),
            ("shirt_misc", 0, false),
            ("shirt_diff", 1, false),
        ] {
            data[0x80..0x8a].copy_from_slice(name.as_bytes());
            data[0x8a] = 0;
            data[767] = alpha;
            let source = dir.path().join(format!("{name}{alpha}.ytd"));
            let output = dir.path().join(format!("{name}{alpha}/copy.ytd"));
            write_resource(&source, &header, data)?;
            let report = stage(&source, &output, [4; 3])?;
            assert_eq!(report[0].transparent_diffuse, flagged, "{name} {alpha}");
            if flagged {
                assert_eq!(report[0].output, Some("DXT5"));
                assert!(!report[0].opacity_weighted);
                assert!(!report[0].unreferenced_candidate);
            }
        }
        Ok(())
    }

    #[test]
    fn diffuse_cutout_survives_dxt5_and_lower_mips() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let base = dir.path().join("base.ytd");
        let source = dir.path().join("shirt.ytd");
        let output = dir.path().join("copies/shirt.ytd");
        dictionary_fixture(&base, false, 32u32.to_le_bytes(), 32, 400)?;
        let (mut file, header) = read_resource(&base)?;
        let data = &mut file.0;
        data[0x110 + 40..0x110 + 48].copy_from_slice(&0x50000080u64.to_le_bytes());
        data[0x80..0x8b].copy_from_slice(b"shirt_diff\0");
        for (idx, p) in data[512..768].chunks_exact_mut(4).enumerate() {
            p.copy_from_slice(if idx % 2 == 0 {
                &[255, 0, 0, 255]
            } else {
                &[0, 0, 255, 0]
            });
        }
        write_resource(&source, &header, data)?;
        let report = stage(&source, &output, [4; 3])?;
        assert_eq!(report[0].output, Some("DXT5"));
        assert!(report[0].opacity_weighted);
        assert!(!report[0].transparent_diffuse);
        let editor = TextureEditor::open(&output)?;
        assert_eq!(editor.levels, 3);
        assert_eq!(editor.dimensions(), (4, 4));
        for p in editor.original.pixels() {
            assert!(p[0] > 245 && p[2] < 10 && p[3].abs_diff(128) < 2, "{p:?}");
        }
        let pixels = &editor.file.0[editor.pixels..editor.pixels + 48];
        // DXT pads partial blocks. Only the in-bounds texels have meaning.
        for (size, block) in [4, 2, 1].into_iter().zip(pixels.chunks_exact(16)) {
            let mut rgba = vec![0; size * size * 4];
            Format::Legacy(Bc::Bc3).decompress(block, size, size, &mut rgba)?;
            for p in rgba.chunks_exact(4) {
                assert!(p[0] > 245 && p[2] < 10 && p[3].abs_diff(128) < 2, "{p:?}");
            }
        }
        Ok(())
    }
}
