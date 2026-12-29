use crate::preview::Resource;
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

type Files = BTreeMap<String, PathBuf>;

fn child(node: roxmltree::Node, tag: &str) -> Result<String> {
    node.children()
        .find(|n| n.has_tag_name(tag))
        .and_then(|n| n.text())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .with_context(|| format!("Missing {tag}"))
}

// CodeWalker FragType.Drawable → DrawableBase.Skeleton → Skeleton.Bones.
fn skeleton(file: &Resource) -> Result<usize> {
    let b = file.buffers();
    let drawable = b.ptr(0x30)?;
    let sk = b.ptr(drawable + 0x18)?;
    let count = b.short(sk + 0x5e)?;
    let bones = b.ptr(sk + 0x20)?;
    let parents = b.ptr(sk + 0x38)?;
    ensure!(
        count > 0 && bones + 80 * count <= file.1 && parents + 2 * count <= file.1,
        "Invalid skeleton arrays"
    );
    for index in 0..count {
        let parent = b.short(parents + index * 2)?;
        ensure!(
            parent == 0xffff || parent < index,
            "Invalid parent for bone {index}"
        );
    }
    Ok(count)
}

fn textures(file: &Resource) -> Result<BTreeSet<String>> {
    let b = file.buffers();
    let mut names = BTreeSet::new();
    for t in b.list(0x30)? {
        let at = b.ptr(t + 0x28)?;
        let data = file.0.get(at..file.1).context("Bad texture name address")?;
        let len = data
            .iter()
            .take(256)
            .position(|v| *v == 0)
            .context("Unterminated texture name")?;
        ensure!(
            len > 0 && b.short(t + 80)? > 0 && b.short(t + 82)? > 0 && b.ptr(t + 112)? >= file.1,
            "Invalid dictionary texture"
        );
        names.insert(std::str::from_utf8(&data[..len])?.to_ascii_lowercase());
    }
    ensure!(!names.is_empty(), "Empty texture dictionary");
    Ok(names)
}

struct Plan {
    copies: Files,
    manifest: String,
    summary: Vec<String>,
}

fn plan(source: &Path) -> Result<Plan> {
    ensure!(source.is_dir(), "Select an asset directory");
    let mut files = Files::new();
    for entry in walkdir::WalkDir::new(source)
        .into_iter()
        .filter_entry(crate::project::source_entry)
    {
        crate::progress::checkpoint()?;
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if !matches!(
            name.rsplit_once('.').map(|v| v.1),
            Some("ydd" | "ytd" | "yft" | "ymt" | "yld" | "meta" | "xml")
        ) {
            continue;
        }
        ensure!(
            name.bytes()
                .all(|v| v.is_ascii_alphanumeric() || b"_-.^@".contains(&v)),
            "Unsupported filename {name}"
        );
        ensure!(
            files.insert(name.clone(), entry.into_path()).is_none(),
            "Duplicate {name}"
        );
    }
    let mut copies = Files::new();
    let mut manifest = String::from("fx_version 'cerulean'\ngame 'gta5'\n");
    let mut info = vec![];
    let mut presets = BTreeSet::new();
    let mut shop = vec![];
    let mut dictionaries = BTreeMap::new();
    for (name, path) in &files {
        crate::progress::checkpoint()?;
        if name.ends_with(".ytd") {
            let entries =
                textures(&Resource::open(path)?).with_context(|| format!("Reading {name}"))?;
            // Freemode face overlays use pre-existing dictionary and texture
            // names in ped_mp_overlay_txds.rpf. Preserve the authored YTD as
            // a streamed replacement without registering any metadata.
            if let Some(dictionary) = name.strip_suffix(".ytd")
                && dictionary.starts_with("mp_fm_faov_")
            {
                ensure!(
                    entries.contains(dictionary),
                    "Facial overlay replacement {name} is missing its diffuse texture {dictionary}"
                );
                info.push(format!("{dictionary} · facial overlay texture replacement"));
            }
            dictionaries.insert(name.clone(), entries);
        }
    }
    for (name, path) in &files {
        crate::progress::checkpoint()?;
        if !(name.ends_with(".meta") || name.ends_with(".xml")) {
            if !name.ends_with(".ytd") {
                Resource::open(path).with_context(|| format!("Reading {name}"))?;
            }
            copies.insert(format!("stream/{name}"), path.clone());
            continue;
        }
        let xml = fs::read_to_string(path)?;
        let doc = roxmltree::Document::parse(&xml).with_context(|| format!("Invalid {name}"))?;
        let root = doc.root_element();
        let kind = match root.tag_name().name() {
            "PedDecalOverlays" if name == "peddecaloverlays.xml" => continue,
            "PedDecorationCollection" => {
                let collection = child(root, "nameHash")?;
                let mut count = 0;
                for item in root
                    .children()
                    .filter(|n| n.has_tag_name("presets"))
                    .flat_map(|n| n.children())
                    .filter(|n| n.has_tag_name("Item"))
                {
                    let preset = child(item, "nameHash")?;
                    let dict = format!("{}.ytd", child(item, "txdHash")?);
                    let txt = child(item, "txtHash")?;
                    ensure!(
                        dictionaries
                            .get(&dict)
                            .with_context(|| format!("Missing {dict}"))?
                            .contains(&txt),
                        "Missing {txt} in {dict}"
                    );
                    ensure!(
                        presets.insert((collection.clone(), preset.clone())),
                        "Duplicate preset {preset}"
                    );
                    info.push(format!(
                        "{collection}/{preset} · {} · {}",
                        child(item, "type")?,
                        child(item, "zone")?
                    ));
                    count += 1;
                }
                ensure!(count > 0, "Empty presets in {name}");
                "PED_OVERLAY_FILE"
            }
            "CPedModelInfo__InitDataList" => {
                let mut count = 0;
                for item in root
                    .children()
                    .filter(|n| n.has_tag_name("InitDatas"))
                    .flat_map(|n| n.children())
                    .filter(|n| n.has_tag_name("Item"))
                {
                    let ped = child(item, "Name")?;
                    for ext in ["ydd", "ytd", "ymt", "yft"] {
                        ensure!(
                            files.contains_key(&format!("{ped}.{ext}")),
                            "Missing {ped}.{ext}"
                        );
                    }
                    let bones = skeleton(&Resource::open(&files[&format!("{ped}.yft")])?)
                        .with_context(|| format!("Inspecting {ped} skeleton"))?;
                    info.push(format!("{ped} · {bones} bones"));
                    count += 1;
                }
                ensure!(count > 0, "No ped entries in {name}");
                "PED_METADATA_FILE"
            }
            "TattooShopItemArray" => {
                let items = root
                    .children()
                    .find(|n| n.has_tag_name("TattooShopItems"))
                    .context("Missing TattooShopItems in TattooShopItemArray")?;
                let before = shop.len();
                for item in items.children().filter(|n| n.has_tag_name("Item")) {
                    shop.push((child(item, "collection")?, child(item, "preset")?));
                }
                ensure!(shop.len() > before, "Empty tattoo shop in {name}");
                "TATTOO_SHOP_DLC_FILE"
            }
            "CPedFacialOverlays" => anyhow::bail!(
                "{name} defines native face overlay slots. Stock FiveM does not mount CPedFacialOverlays. Supply replacement YTDs under their existing freemode overlay names."
            ),
            _ if name == "shop_tattoo.meta" => anyhow::bail!(
                "Unsupported tattoo shop schema in {name}. Expected TattooShopItemArray/TattooShopItems."
            ),
            _ => anyhow::bail!("Unsupported metadata {name}"),
        };
        manifest.push_str(&format!("file '{name}'\ndata_file '{kind}' '{name}'\n"));
        copies.insert(name.clone(), path.clone());
    }
    ensure!(
        !info.is_empty(),
        "Supply ped or decoration metadata with streamed assets, or authored freemode facial overlay replacement YTDs"
    );
    for pair in shop {
        ensure!(
            presets.contains(&pair),
            "Unknown tattoo shop reference {pair:?}"
        );
    }
    Ok(Plan {
        copies,
        manifest,
        summary: info,
    })
}

pub fn makeup(template: &Path, png: &Path, dest: &Path) -> Result<String> {
    ensure!(!dest.try_exists()?, "Choose a new output folder.");
    let temp = tempfile::tempdir()?;
    render_overlay(template, png, temp.path())?;
    build(temp.path(), dest)
}

pub(crate) fn validate_makeup_name(name: &str) -> Result<()> {
    let slot = name
        .strip_prefix("mp_fm_faov_")
        .and_then(|s| s.strip_suffix(".ytd"))
        .context("Use an mp_fm_faov_*.ytd replacement")?;
    ensure!(
        !slot.is_empty()
            && slot
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
        "Invalid overlay slot {name}"
    );
    Ok(())
}

pub(crate) fn validate_makeup_file(name: &str, path: &Path) -> Result<()> {
    validate_makeup_name(name)?;
    diffuse_entry(path, name.trim_end_matches(".ytd"))?;
    Ok(())
}

pub(crate) fn import_makeup(
    source: &Path,
    generated: &mut Option<tempfile::TempDir>,
) -> Result<BTreeMap<String, String>> {
    let mut files = BTreeMap::new();
    let base = makeup_base(source);
    if !base.exists() {
        return Ok(files);
    }
    ensure!(!base.is_symlink(), "Choose a local makeup folder");
    for entry in walkdir::WalkDir::new(&base)
        .into_iter()
        .filter_entry(crate::project::source_entry)
    {
        crate::progress::checkpoint()?;
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if !name.starts_with("mp_fm_faov_") {
            continue;
        }
        if generated.is_none() && (name.ends_with(".png") || name.ends_with(".dds")) {
            *generated = Some(tempfile::tempdir()?);
        }
        collect_makeup_entry(
            &entry,
            &name,
            &mut files,
            generated.as_ref().map(|t| t.path()),
        )?;
    }
    Ok(files)
}

pub(crate) fn makeup_base(source: &Path) -> PathBuf {
    if source.join("fxmanifest.lua").is_file() || source.join("__resource.lua").is_file() {
        source.join("stream")
    } else {
        source.to_owned()
    }
}

pub(crate) fn collect_makeup_entry(
    entry: &walkdir::DirEntry,
    name: &str,
    files: &mut BTreeMap<String, String>,
    generated: Option<&Path>,
) -> Result<bool> {
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return Ok(false);
    };
    if ext != "ytd" && !(generated.is_some() && matches!(ext, "png" | "dds")) {
        return Ok(false);
    }
    ensure!(
        entry.file_type().is_file()
            && crate::project::store::unlinked(entry.path())?.is_some_and(|m| m.is_file()),
        "Invalid makeup file {name}"
    );
    let slot = format!("{stem}.ytd");
    validate_makeup_name(&slot)?;
    ensure!(
        !files.contains_key(&slot),
        "Duplicate makeup slot {slot}. Keep one PNG, DDS or YTD per slot."
    );
    let path = if ext == "ytd" {
        entry.path().canonicalize()?
    } else {
        let path = generated
            .context("Missing artwork staging area")?
            .join(&slot);
        crate::texture::write_overlay_ytd(entry.path(), stem, &path)
            .with_context(|| format!("Converting {name}"))?;
        path
    };
    validate_makeup_file(&slot, &path)?;
    files.insert(
        slot,
        path.to_str().context("Invalid makeup path")?.to_owned(),
    );
    Ok(true)
}

/// Replace one existing slot without relying on the damaged dictionary.
pub(crate) fn replacement_ytd(
    source: &Path,
    slot: &str,
    folder: &Path,
) -> Result<BTreeMap<String, String>> {
    validate_makeup_name(slot)?;
    ensure!(
        source
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ytd")),
        "Choose a YTD file."
    );
    use std::io::Read;
    // Length checks alone cannot detect an editor overwriting bytes in place.
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1); // FILE_SHARE_READ
    }
    let input = options.open(source).map_err(|error| {
        #[cfg(windows)]
        if error.raw_os_error() == Some(32) {
            return anyhow::Error::new(error)
                .context("Close the app editing this YTD, then choose it again.");
        }
        anyhow::Error::new(error)
    })?;
    const LIMIT: u64 = 256 << 20;
    let size = input.metadata()?.len();
    ensure!(
        size <= LIMIT,
        "Choose a makeup dictionary of at most 256 MiB."
    );
    let output = folder.join(slot);
    let copied = std::io::copy(
        &mut input.take(size + 1),
        &mut fs::File::create_new(&output)?,
    )?;
    ensure!(
        copied == size,
        "Makeup file changed while copying. Choose it again."
    );
    validate_makeup_file(slot, &output)?;
    Ok(BTreeMap::from([(
        slot.to_owned(),
        output.to_str().context("Invalid makeup path")?.to_owned(),
    )]))
}

fn diffuse_entry(path: &Path, stem: &str) -> Result<usize> {
    let entries = crate::texture::TextureEditor::entries(path)?;
    let mut matches = entries.iter().enumerate()
        .filter(|(_, name)| name.eq_ignore_ascii_case(stem));
    let (index, _) = matches.next()
        .with_context(|| format!("Missing diffuse texture {stem} in {}", path.display()))?;
    ensure!(
        matches.next().is_none(),
        "Duplicate diffuse texture {stem}. Choose a YTD with exactly one {stem} entry."
    );
    Ok(index)
}

/// Use a known game dictionary to choose the destination slot explicitly.
pub(crate) fn assign_makeup(
    source: &Path,
    template: &Path,
    folder: &Path,
) -> Result<BTreeMap<String, String>> {
    let (stem, entry) = overlay_entry(template)?;
    let slot = format!("{stem}.ytd");
    validate_makeup_name(&slot)?;
    let output = folder.join(&slot);
    match source
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "ytd" => {
            validate_makeup_file(&slot, source)?;
            fs::copy(source, &output)?;
        }
        "png" => render_overlay(template, source, folder)?,
        kind @ ("dds" | "vmakeup") => {
            let png = folder.join("artwork.png");
            let image = if kind == "vmakeup" {
                let size = crate::texture::comparison_image(template, entry)?.dimensions();
                artwork(&open_stack(source)?, Some(size))?
            } else {
                makeup_image(source)?
            };
            image.save(&png)?;
            render_overlay(template, &png, folder)?;
        }
        _ => anyhow::bail!("Choose a PNG, DDS, YTD or .vmakeup file."),
    }
    validate_makeup_file(&slot, &output)?;
    Ok(BTreeMap::from([(
        slot,
        output.to_str().context("Invalid makeup path")?.to_owned(),
    )]))
}

fn overlay_entry(template: &Path) -> Result<(String, usize)> {
    let name = template
        .file_stem()
        .and_then(|n| n.to_str())
        .context("Invalid template filename")?
        .to_ascii_lowercase();
    ensure!(
        name.starts_with("mp_fm_faov_")
            && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
            && template
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("ytd")),
        "Choose an existing mp_fm_faov_*.ytd facial overlay."
    );
    let index = diffuse_entry(template, &name)?;
    Ok((name, index))
}

pub(crate) fn makeup_image(path: &Path) -> Result<image::RgbaImage> {
    let img = if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("dds"))
    {
        crate::texture::TextureEditor::variation_pixels(path)?
    } else if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("png"))
    {
        let mut reader = image::ImageReader::open(path)?;
        reader.set_format(image::ImageFormat::Png);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        reader.limits(limits);
        reader.decode()?.into_rgba8()
    } else {
        let (_, entry) = overlay_entry(path)?;
        crate::texture::comparison_image(path, entry)?
    };
    ensure!(
        img.width() <= 4096 && img.height() <= 4096,
        "Use a makeup layer up to 4096 pixels per side."
    );
    ensure!(
        img.pixels().any(|p| p[3] > 0) && img.pixels().any(|p| p[3] < 255),
        "Choose a visible makeup layer with transparency."
    );
    Ok(img)
}

#[derive(Clone)]
pub(crate) struct MakeupLayer {
    pub name: String,
    pub pixels: std::sync::Arc<image::RgbaImage>,
    pub opacity: u8,
    pub visible: bool,
}
impl MakeupLayer {
    pub fn new(name: String, pixels: image::RgbaImage) -> Self {
        Self {
            name,
            pixels: std::sync::Arc::new(pixels),
            opacity: 100,
            visible: true,
        }
    }
}
#[derive(serde::Serialize, serde::Deserialize)]
struct LayerInfo {
    name: String,
    opacity: u8,
    visible: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct MakeupStack {
    version: u32,
    layers: Vec<LayerInfo>,
}

pub(crate) fn save_stack(path: &Path, layers: &[MakeupLayer]) -> Result<()> {
    use std::io::Write;
    ensure!(
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("vmakeup")),
        "Choose a .vmakeup filename"
    );
    ensure!(
        (1..=8).contains(&layers.len()),
        "Choose one to eight layers"
    );
    let manifest = MakeupStack {
        version: 1,
        layers: layers
            .iter()
            .map(|layer| LayerInfo {
                name: layer.name.clone(),
                opacity: layer.opacity,
                visible: layer.visible,
            })
            .collect(),
    };
    crate::package::write_zip(path, |zip| {
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        zip.start_file("stack.json", options)?;
        zip.write_all(&serde_json::to_vec(&manifest)?)?;
        for (index, layer) in layers.iter().enumerate() {
            crate::progress::checkpoint()?;
            zip.start_file(format!("layers/{index}.png"), options)?;
            use image::ImageEncoder;
            image::codecs::png::PngEncoder::new(&mut *zip).write_image(
                layer.pixels.as_raw(),
                layer.pixels.width(),
                layer.pixels.height(),
                image::ExtendedColorType::Rgba8,
            )?;
        }
        Ok(())
    })
}

pub(crate) fn open_stack(path: &Path) -> Result<Vec<MakeupLayer>> {
    use std::io::Read;
    let file = fs::File::open(path)?;
    ensure!(
        file.metadata()?.len() <= 160 * 1024 * 1024,
        "Makeup stack exceeds 160 MiB"
    );
    let mut archive = zip::ZipArchive::new(file)?;
    ensure!(
        (2..=9).contains(&archive.len()),
        "Invalid makeup stack size"
    );
    // Read only fixed member names. Never interpret layer labels as paths.
    let mut read = |name: &str, limit: u64| -> Result<Vec<u8>> {
        let entry = archive
            .by_name(name)
            .with_context(|| format!("Missing {name}"))?;
        ensure!(entry.size() <= limit, "Oversized {name}");
        let mut bytes = Vec::new();
        entry.take(limit + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 <= limit, "Oversized {name}");
        Ok(bytes)
    };
    let manifest: MakeupStack = serde_json::from_slice(&read("stack.json", 64 * 1024)?)?;
    ensure!(
        manifest.version == 1 && (1..=8).contains(&manifest.layers.len()),
        "Unsupported makeup stack"
    );
    let mut layers = Vec::new();
    let mut remaining = 128u64 * 1024 * 1024;
    for (i, info) in manifest.layers.into_iter().enumerate() {
        crate::progress::checkpoint()?;
        ensure!(
            info.opacity <= 100
                && info.name.len() <= 2048
                && !info.name.chars().any(char::is_control),
            "Invalid layer settings"
        );
        let bytes = read(&format!("layers/{i}.png"), 72 * 1024 * 1024)?;
        let mut reader =
            image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Png);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        reader.limits(limits);
        let img = reader.decode()?.into_rgba8();
        remaining = remaining
            .checked_sub(img.len() as u64)
            .context("Makeup stack exceeds 128 MiB of pixels")?;
        layers.push(MakeupLayer {
            name: info.name,
            visible: info.visible,
            opacity: info.opacity,
            pixels: std::sync::Arc::new(img),
        });
    }
    ensure!(
        archive.len() == 1 + layers.len(),
        "Unexpected makeup stack members"
    );
    Ok(layers)
}

#[test]
fn makeup_stack_reopens_pixels_and_independent_settings() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("test.vmakeup");
    let mut layers = vec![
        MakeupLayer::new(
            "Brow.ytd".into(),
            image::RgbaImage::from_pixel(8, 8, image::Rgba([50, 80, 120, 64])),
        ),
        MakeupLayer::new(
            "Liner.png".into(),
            image::RgbaImage::from_pixel(4, 4, image::Rgba([0, 30, 0, 128])),
        ),
    ];
    layers[0].visible = false;
    layers[1].opacity = 40;
    save_stack(&path, &layers)?;
    let restored = open_stack(&path)?;
    assert_eq!(restored.len(), 2);
    for (actual, expected) in restored.iter().zip(&layers) {
        assert_eq!(actual.name, expected.name);
        assert_eq!(actual.opacity, expected.opacity);
        assert_eq!(actual.visible, expected.visible);
        assert_eq!(actual.pixels, expected.pixels);
    }
    let bytes = fs::read(&path)?;
    fs::write(&path, &bytes[..bytes.len() / 2])?;
    assert!(open_stack(&path).is_err());
    Ok(())
}

#[derive(Clone, Copy)]
pub enum LayerEdit {
    Toggle,
    Dim,
    Brighten,
    Up,
    Down,
    Remove,
}
impl LayerEdit {
    pub fn apply(self, layers: &mut Vec<MakeupLayer>, index: usize) -> Result<()> {
        let len = layers.len();
        let layer = layers.get_mut(index).context("Select a makeup layer")?;
        match self {
            Self::Toggle => layer.visible = !layer.visible,
            Self::Dim => layer.opacity = layer.opacity.saturating_sub(10),
            Self::Brighten => layer.opacity = (layer.opacity + 10).min(100),
            Self::Up => {
                ensure!(index + 1 < len, "Already at the top");
                layers.swap(index, index + 1);
            }
            Self::Down => {
                ensure!(index > 0, "Already at the bottom");
                layers.swap(index, index - 1);
            }
            Self::Remove => {
                layers.remove(index);
            }
        }
        Ok(())
    }
}

pub(crate) fn composite_makeup(base: image::RgbaImage, layers: &[MakeupLayer]) -> image::RgbaImage {
    blend_layers(base, layers, true)
}

fn blend_layers(
    mut base: image::RgbaImage,
    layers: &[MakeupLayer],
    preserve_skin: bool,
) -> image::RgbaImage {
    for spec in layers.iter().filter(|l| l.visible && l.opacity > 0) {
        let layer = spec.pixels.as_ref();
        let resized;
        let overlay = if layer.dimensions() != base.dimensions() {
            resized = image::imageops::resize(
                layer,
                base.width(),
                base.height(),
                image::imageops::FilterType::Triangle,
            );
            &resized
        } else {
            layer
        };
        for (skin, paint) in base.pixels_mut().zip(overlay.pixels()) {
            let alpha = (u32::from(paint[3]) * u32::from(spec.opacity) + 50) / 100;
            if alpha == 0 {
                continue;
            }
            // Skin alpha is a material channel. Exported artwork instead
            // accumulates coverage with straight-alpha source-over.
            if alpha == 255 || (!preserve_skin && skin[3] == 0) {
                skin.0[..3].copy_from_slice(&paint.0[..3]);
                if !preserve_skin {
                    skin[3] = alpha as u8;
                }
                continue;
            }
            if preserve_skin || skin[3] == 255 {
                // Fully covered background: cancel the common factor of 255.
                for c in 0..3 {
                    let mixed = u32::from(skin[c]) * (255 - alpha) + u32::from(paint[c]) * alpha;
                    skin[c] = ((mixed + 127) / 255) as u8;
                }
                continue;
            }
            let under = u32::from(skin[3]);
            let fg = alpha * 255;
            let bg = under * (255 - alpha);
            let total = fg + bg;
            for c in 0..3 {
                skin[c] = ((u32::from(skin[c]) * bg + u32::from(paint[c]) * fg + total / 2) / total)
                    as u8;
            }
            skin[3] = ((total + 127) / 255) as u8;
        }
    }
    base
}

pub(crate) fn artwork(layers: &[MakeupLayer], size: Option<(u32, u32)>) -> Result<image::RgbaImage> {
    let largest = layers
        .iter()
        .filter(|l| l.visible && l.opacity > 0)
        .map(|l| l.pixels.dimensions())
        .max_by_key(|&(w, h)| u64::from(w) * u64::from(h))
        .context("Show at least one makeup layer with nonzero opacity.")?;
    let (w, h) = size.unwrap_or(largest);
    ensure!(
        w > 0 && h > 0 && w <= 4096 && h <= 4096,
        "Choose an overlay up to 4096 pixels per side."
    );
    let image = blend_layers(image::RgbaImage::new(w, h), layers, false);
    ensure!(
        image.pixels().any(|p| p[3] != 0),
        "Makeup layers are fully transparent."
    );
    Ok(image)
}

pub(crate) fn export_layers(
    layers: &[MakeupLayer],
    template: Option<&Path>,
    dest: &Path,
) -> Result<()> {
    ensure!(
        !dest.try_exists()? && !dest.is_symlink(),
        "Choose a new destination."
    );
    if let Some(template) = template {
        let (_, entry) = overlay_entry(template)?;
        let size = crate::texture::comparison_image(template, entry)?.dimensions();
        let temp = tempfile::tempdir()?;
        let png = temp.path().join("makeup.png");
        artwork(layers, Some(size))?.save(&png)?;
        makeup(template, &png, dest)?;
    } else {
        ensure!(
            dest.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("png")),
            "Use a .png filename."
        );
        let mut tmp = tempfile::NamedTempFile::new_in(dest.parent().context("Choose a folder")?)?;
        artwork(layers, None)?.write_to(tmp.as_file_mut(), image::ImageFormat::Png)?;
        crate::progress::begin_commit()?;
        tmp.persist_noclobber(dest)?;
    }
    Ok(())
}

#[test]
fn transparent_layer_export_keeps_order_opacity_and_existing_files() -> Result<()> {
    let layer = |size, pixel| {
        MakeupLayer::new(
            "test".into(),
            image::RgbaImage::from_pixel(size, size, image::Rgba(pixel)),
        )
    };
    let mut layers = vec![
        layer(2, [255, 0, 0, 128]),
        layer(1, [0, 0, 255, 255]),
        layer(8, [0, 255, 0, 255]),
    ];
    layers[1].opacity = 50;
    layers[2].visible = false;
    let dir = tempfile::tempdir()?;
    let dest = dir.path().join("layers.png");
    export_layers(&layers, None, &dest)?;
    let img = image::open(&dest)?.into_rgba8();
    assert_eq!(img.dimensions(), (2, 2));
    assert_eq!(img.get_pixel(0, 0).0, [85, 0, 170, 192]);
    layers.reverse();
    assert!(export_layers(&layers, None, &dest).is_err());
    assert_eq!(image::open(&dest)?.into_rgba8(), img);
    assert!(artwork(&layers[..1], None).is_err());
    Ok(())
}

#[test]
fn makeup_layers_preserve_skin_alpha_and_order() {
    let base = image::RgbaImage::from_pixel(2, 1, image::Rgba([10, 20, 30, 67]));
    let tint = image::RgbaImage::from_pixel(1, 1, image::Rgba([110, 120, 130, 128]));
    let mut detail = image::RgbaImage::new(2, 1);
    detail.put_pixel(1, 0, image::Rgba([70, 80, 90, 255]));
    let mut layers = vec![
        MakeupLayer::new("tint".into(), tint),
        MakeupLayer::new("detail".into(), detail),
    ];
    let result = composite_makeup(base.clone(), &layers);
    LayerEdit::Down.apply(&mut layers, 1).unwrap();
    assert_ne!(result, composite_makeup(base.clone(), &layers));
    LayerEdit::Remove.apply(&mut layers, 0).unwrap();
    for _ in 0..5 {
        LayerEdit::Dim.apply(&mut layers, 0).unwrap();
    }
    assert_eq!(
        composite_makeup(base.clone(), &layers).get_pixel(0, 0).0,
        [35, 45, 55, 67]
    );
    LayerEdit::Toggle.apply(&mut layers, 0).unwrap();
    assert_eq!(composite_makeup(base.clone(), &layers), base);
    assert_eq!(result.get_pixel(0, 0).0, [60, 70, 80, 67]);
    assert_eq!(result.get_pixel(1, 0).0, [70, 80, 90, 67]);
}

fn render_overlay(template: &Path, png: &Path, folder: &Path) -> Result<()> {
    use crate::texture::TextureEditor;
    let (name, index) = overlay_entry(template)?;
    let mut editor = TextureEditor::open_entry(template, index)?;
    let (w, h) = editor.original().dimensions();
    editor
        .reload_external_png(png)
        .with_context(|| format!("Use a {w} × {h} transparent PNG"))?;
    let alpha_ok = |image: &image::RgbaImage| {
        image.pixels().any(|p| p[3] > 0) && image.pixels().any(|p| p[3] < 255)
    };
    ensure!(
        alpha_ok(&editor.image()),
        "Makeup artwork needs visible and transparent pixels"
    );
    let output = folder.join(format!("{name}.ytd"));
    editor.save(&output)?;
    ensure!(
        alpha_ok(&TextureEditor::open_entry(&output, index)?.original()),
        "Template compression lost the alpha mask. Choose a template supporting transparency."
    );
    Ok(())
}

pub fn makeup_pngs(source: &Path, dest: &Path) -> Result<usize> {
    ensure!(
        crate::project::store::unlinked(source)?.is_some_and(|m| m.is_dir()),
        "Choose a PNG folder"
    );
    ensure!(
        !dest.try_exists()? && !dest.is_symlink(),
        "Choose a new output folder"
    );
    let mut names = BTreeSet::new();
    let stage = tempfile::tempdir()?;
    for entry in fs::read_dir(source)? {
        crate::progress::checkpoint()?;
        let file = entry?.path();
        if !file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("png") || e.eq_ignore_ascii_case("dds"))
        {
            continue;
        }
        let name = file
            .file_stem()
            .and_then(|v| v.to_str())
            .context("Invalid makeup filename")?
            .to_ascii_lowercase();
        if !name.starts_with("mp_fm_faov_") {
            continue;
        }
        ensure!(
            crate::project::store::unlinked(&file)?.is_some_and(|m| m.is_file()),
            "Invalid artwork"
        );
        ensure!(names.insert(name.clone()), "Duplicate overlay {name}");
        crate::progress::report(format_args!("Creating {name}"));
        crate::texture::write_overlay_ytd(&file, &name, &stage.path().join(format!("{name}.ytd")))
            .with_context(|| format!("Creating {name}"))?;
    }
    ensure!(
        !names.is_empty(),
        "Name PNG or DDS images after existing mp_fm_faov_ slots"
    );
    build(stage.path(), dest)?;
    Ok(names.len())
}

pub fn makeup_folder(source: &Path, dest: &Path, extract: bool) -> Result<usize> {
    use crate::texture::TextureEditor;
    ensure!(
        crate::project::store::unlinked(source)?.is_some_and(|m| m.is_dir()),
        "Choose a makeup folder"
    );
    ensure!(
        !dest.try_exists()? && !dest.is_symlink(),
        "Choose a new output folder"
    );
    let mut templates = Files::new();
    let mut images = Files::new();
    for entry in walkdir::WalkDir::new(source)
        .follow_links(false)
        .into_iter()
        .filter_entry(crate::project::source_entry)
    {
        crate::progress::checkpoint()?;
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        let file = entry.path();
        let Some(stem) = file
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
        else {
            continue;
        };
        if !stem.starts_with("mp_fm_faov_") {
            continue;
        }
        let map = match file
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("ytd") => &mut templates,
            Some("png" | "vmakeup") if !extract => &mut images,
            _ => continue,
        };
        ensure!(
            crate::project::store::unlinked(file)?.is_some_and(|m| m.is_file()),
            "Invalid overlay file"
        );
        ensure!(
            map.insert(stem.clone(), file.to_owned()).is_none(),
            "Duplicate overlay file for {stem}"
        );
    }
    let layered = |path: &Path| {
        path.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("vmakeup"))
    };
    ensure!(
        !templates.is_empty() || images.values().any(|p| layered(p)),
        "No overlay YTDs or named makeup stacks found"
    );
    let mut count = templates.len();
    let absolute = std::path::absolute(dest)?;
    let stage = tempfile::tempdir_in(absolute.parent().context("Choose a destination parent")?)?;
    let scratch = tempfile::tempdir()?;
    let composite = scratch.path().join("composite.png");
    for (name, image) in &images {
        if templates.contains_key(name) {
            continue;
        }
        ensure!(layered(image), "Missing template for {name}");
        crate::progress::checkpoint()?;
        crate::progress::report(format_args!("Building layers for {name}"));
        artwork(&open_stack(image)?, None)?.save(&composite)?;
        crate::texture::write_overlay_ytd(
            &composite,
            name,
            &stage.path().join(format!("{name}.ytd")),
        )
        .with_context(|| format!("Building makeup stack {name}"))?;
        count += 1;
    }
    for (i, (name, template)) in templates.iter().enumerate() {
        crate::progress::checkpoint()?;
        crate::progress::report(format_args!(
            "Overlay {} of {} · {name}",
            i + 1,
            templates.len()
        ));
        let output = stage.path().join(format!("{name}.ytd"));
        let (_, index) = overlay_entry(template).with_context(|| format!("Reading {name}"))?;
        let original = TextureEditor::open_entry(template, index)?.original();
        if extract {
            original.save(stage.path().join(format!("{name}.png")))?;
        } else {
            let source = images
                .get(name)
                .with_context(|| format!("Missing {name}.png or {name}.vmakeup"))?;
            let png = if layered(source) {
                artwork(&open_stack(source)?, Some(original.dimensions()))?.save(&composite)?;
                &composite
            } else {
                source
            };
            let reader = image::ImageReader::open(png)?.with_guessed_format()?;
            ensure!(
                reader.format() == Some(image::ImageFormat::Png)
                    && reader.into_dimensions()? == original.dimensions(),
                "Expected {} × {} PNG for {name}",
                original.width(),
                original.height()
            );
            if image::open(png)?.to_rgba8() != original {
                render_overlay(template, png, stage.path())
                    .with_context(|| format!("Editing {name}"))?;
                continue;
            }
        }
        fs::copy(template, output)?;
    }
    crate::progress::checkpoint()?;
    if extract {
        crate::project::publish_directory(stage.path(), dest)?;
    } else {
        build(stage.path(), dest)?;
    }
    Ok(count)
}

pub fn inspect(source: &Path) -> Result<String> {
    Ok(inspect_plan(source)?.1.join(" | "))
}

pub(crate) fn inspect_plan(source: &Path) -> Result<(Files, Vec<String>)> {
    let plan = plan(source)?;
    Ok((plan.copies, describe_companions(source, plan.summary)))
}

fn describe_companions(dir: &Path, mut summary: Vec<String>) -> Vec<String> {
    for name in [
        "PedDecalOverlays.xml",
        "illenium-tattoos.lua.txt",
        "esx-tattooshop.lua.txt",
        "AllTattoos.json",
        "rcoreAddonTattoos_vcloth.json",
        "rcore-tattooNames.lua.txt",
    ] {
        if dir.join(name).is_file() {
            summary.push(name.to_owned());
        }
    }
    summary
}

pub fn build(source: &Path, dest: &Path) -> Result<String> {
    build_with_shop(source, dest, &[])
}

pub(crate) fn build_with_shop(
    source: &Path,
    dest: &Path,
    configs: &[(&str, String)],
) -> Result<String> {
    ensure!(!dest.try_exists()?, "Choose a new output directory");
    let p = plan(source)?;
    let stage = tempfile::tempdir_in(
        dest.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?;
    fs::create_dir(stage.path().join("stream"))?;
    for (name, path) in p.copies {
        crate::progress::checkpoint()?;
        fs::copy(path, stage.path().join(name))?;
    }
    fs::write(stage.path().join("fxmanifest.lua"), &p.manifest)?;
    let check = plan(stage.path())?;
    ensure!(
        check.summary == p.summary && check.manifest == p.manifest,
        "Package changed during build"
    );
    for (name, contents) in configs {
        fs::write(stage.path().join(name), contents)?;
    }
    let summary = describe_companions(stage.path(), p.summary).join(" | ");
    crate::project::publish_directory(stage.path(), dest)?;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn pointer(data: &mut [u8], at: usize, to: u32) {
        data[at..at + 4].copy_from_slice(&(0x50000000 + to).to_le_bytes());
    }

    // Structural fixtures exercise the fields the inspector reads. The
    // payloads deliberately omit unrelated game data such as render meshes.
    fn resource(data: &[u8]) -> Result<Vec<u8>> {
        let mut file = b"RSC7\x0d\0\0\0\0\0\0\x08\0\0\0\xd8".to_vec();
        let mut e = flate2::write::DeflateEncoder::new(&mut file, Default::default());
        e.write_all(data)?;
        e.finish()?;
        Ok(file)
    }

    fn dictionary() -> Result<Vec<u8>> {
        dictionary_named("mark")
    }

    fn dictionary_named(name: &str) -> Result<Vec<u8>> {
        let mut data = vec![0; 1024];
        pointer(&mut data, 48, 64);
        data[56] = 1;
        pointer(&mut data, 64, 80);
        pointer(&mut data, 120, 240);
        data[160] = 4;
        data[162] = 4;
        data[168..172].copy_from_slice(b"DXT1");
        data[173] = 1;
        pointer(&mut data, 192, 0x10000000);
        data[240..240 + name.len()].copy_from_slice(name.as_bytes());
        resource(&data)
    }

    #[test]
    fn ambiguous_makeup_dictionary_is_rejected_before_preview_or_import() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let stem = "mp_fm_faov_eyebrowm_006";
        let slot = format!("{stem}.ytd");
        let path = tmp.path().join(&slot);
        let mut data = vec![0; 1024];
        pointer(&mut data, 48, 64);
        data[56] = 2;
        pointer(&mut data, 64, 80);
        pointer(&mut data, 72, 80);
        pointer(&mut data, 120, 240);
        data[240..240 + stem.len()].copy_from_slice(stem.as_bytes());
        fs::write(&path, resource(&data)?)?;
        for error in [
            overlay_entry(&path).unwrap_err(),
            validate_makeup_file(&slot, &path).unwrap_err(),
        ] {
            assert!(error.to_string().contains("Duplicate diffuse"), "{error:#}");
        }
        Ok(())
    }

    #[test]
    fn replacement_checks_staged_dictionary_and_preserves_source() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let png = tmp.path().join("input.png");
        let source = tmp.path().join("backup.ytd");
        let name = "mp_fm_faov_eyebrowm_006";
        let slot = format!("{name}.ytd");
        image::RgbaImage::from_fn(256, 128, |x, _| {
            image::Rgba([42, 30, 10, if x < 128 { 255 } else { 0 }])
        })
        .save(&png)?;
        crate::texture::write_overlay_ytd(&png, name, &source)?;
        let bytes = fs::read(&source)?;
        #[cfg(windows)]
        {
            let writer = fs::OpenOptions::new().write(true).open(&source)?;
            let error = replacement_ytd(&source, &slot, tmp.path()).unwrap_err();
            assert!(error.to_string().contains("Close"));
            assert!(!tmp.path().join(&slot).exists());
            drop(writer);
        }
        assert!(replacement_ytd(&source, "mp_fm_faov_eyebrowm_007.ytd", tmp.path()).is_err());
        let staged = replacement_ytd(&source, &slot, tmp.path())?;
        assert_eq!(fs::read(&staged[&slot])?, bytes);
        assert_eq!(fs::read(&source)?, bytes);
        fs::write(&source, b"broken")?;
        assert!(replacement_ytd(&source, &slot, tmp.path()).is_err());
        assert_eq!(fs::read(&staged[&slot])?, bytes);
        assert!(replacement_ytd(&source, &slot, tempfile::tempdir()?.path()).is_err());
        fs::File::create(&source)?.set_len((256 << 20) + 1)?;
        let stage = tempfile::tempdir()?;
        let error = replacement_ytd(&source, &slot, stage.path()).unwrap_err();
        assert!(error.to_string().contains("256 MiB"));
        assert!(!stage.path().join(&slot).exists());
        Ok(())
    }

    #[test]
    fn overlay_from_png_and_dds() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let name = "mp_fm_faov_eyebrowm_006";
        let png = tmp.path().join(format!("{name}.png"));
        let dest = tmp.path().join("generated");
        image::RgbaImage::new(32, 32).save(&png)?;
        assert!(makeup_pngs(tmp.path(), &dest).is_err());
        assert!(!dest.exists());
        image::RgbaImage::from_fn(256, 128, |x, _| {
            image::Rgba([128, 30, 10, if x < 128 { 255 } else { 0 }])
        })
        .save(&png)?;
        assert_eq!(makeup_pngs(tmp.path(), &dest)?, 1);
        let copy = crate::pack::port_resource(&dest, tmp.path(), "ported")?;
        let ytd = copy.join("stream").join(format!("{name}.ytd"));
        assert_eq!(overlay_entry(&ytd)?, (name.into(), 0));
        let image = crate::texture::TextureEditor::open(&ytd)?.original();
        assert_eq!(image.dimensions(), (256, 128));
        assert_eq!(image.get_pixel(192, 0)[3], 0);
        assert_eq!(image.get_pixel(1, 0)[3], 255);
        let dds = tmp.path().join(format!("{name}.dds"));
        crate::texture::TextureEditor::export_entry_dds(&ytd, 0, &dds)?;
        let layer = makeup_image(&dds)?;
        assert_eq!(layer.dimensions(), image.dimensions());
        // BC3 decoders round expanded RGB565 endpoints differently.
        for (actual, expected) in layer.pixels().zip(image.pixels()) {
            assert_eq!(actual[3], expected[3]);
            for c in 0..3 {
                assert!(actual[c].abs_diff(expected[c]) <= 1);
            }
        }
        let rebuilt = tmp.path().join("dds-resource");
        assert!(makeup_pngs(tmp.path(), &rebuilt).is_err());
        assert!(!rebuilt.exists());
        fs::remove_file(png)?;
        assert_eq!(makeup_pngs(tmp.path(), &rebuilt)?, 1);
        let saved = makeup_image(&rebuilt.join("stream").join(format!("{name}.ytd")))?;
        assert_eq!(saved.get_pixel(192, 0)[3], 0);
        assert_eq!(saved.get_pixel(1, 0)[3], 255);
        Ok(())
    }
    #[test]
    fn editable_overlay_folder() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("originals");
        fs::create_dir(&source)?;
        let edit = temp.path().join("edit");
        let dest = temp.path().join("resource");
        let a = "mp_fm_faov_eyebrowm_006";
        let b = "mp_fm_faov_eyebrowm_007";
        for n in [a, b] {
            fs::write(source.join(format!("{n}.ytd")), dictionary_named(n)?)?;
        }
        assert_eq!(makeup_folder(&source, &edit, true)?, 2);
        let png = edit.join(format!("{b}.png"));
        image::RgbaImage::new(4, 4).save(&png)?;
        assert!(makeup_folder(&edit, &dest, false).is_err());
        assert!(!dest.exists());
        image::RgbaImage::from_fn(4, 4, |x, _| {
            image::Rgba([70, 25, 12, if x < 2 { 255 } else { 0 }])
        })
        .save(&png)?;
        assert_eq!(makeup_folder(&edit, &dest, false)?, 2);
        let stream = dest.join("stream");
        assert_eq!(
            fs::read(stream.join(format!("{a}.ytd")))?,
            dictionary_named(a)?
        );
        let changed =
            crate::texture::TextureEditor::open(&stream.join(format!("{b}.ytd")))?.original();
        assert_eq!(changed.get_pixel(3, 0)[3], 0);
        assert_eq!(
            fs::read(edit.join(format!("{b}.ytd")))?,
            dictionary_named(b)?
        );
        assert!(makeup_folder(&edit, &dest, false).is_err());
        Ok(())
    }

    #[test]
    fn makeup_from_png_roundtrip_and_port() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let filename = "mp_fm_faov_eyebrowm_006.ytd";
        let source = temp.path().join(filename);
        let original = dictionary_named("mp_fm_faov_eyebrowm_006")?;
        fs::write(&source, &original)?;
        let png = temp.path().join("brow.png");
        let target = temp.path().join("brows");
        image::RgbaImage::from_pixel(4, 4, image::Rgba([20, 15, 10, 255])).save(&png)?;
        assert!(makeup(&source, &png, &target).is_err());
        assert!(!target.exists());
        image::RgbaImage::from_fn(4, 4, |x, _| {
            image::Rgba([20, 15, 10, if x < 2 { 255 } else { 0 }])
        })
        .save(&png)?;
        makeup(&source, &png, &target)?;
        assert_eq!(fs::read(&source)?, original);
        let dest = crate::pack::port_resource(&target, temp.path(), "copy")?;
        let saved =
            crate::texture::TextureEditor::open(&dest.join("stream").join(filename))?.original();
        assert_eq!(saved.get_pixel(3, 0)[3], 0);
        assert!(makeup(&source, &png, &target).is_err());
        Ok(())
    }

    #[test]
    fn facial_overlay_replacement_preserves_the_existing_dictionary_name() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let input = temp.path().join("input");
        let output = temp.path().join("output");
        fs::create_dir(&input)?;
        let name = "mp_fm_faov_eyebrowm_006";
        let dictionary = input.join(format!("{name}.ytd"));
        fs::write(&dictionary, dictionary_named("unrelated")?)?;
        let error = inspect(&input).unwrap_err();
        assert!(format!("{error:#}").contains("missing its diffuse texture"));
        fs::write(dictionary, dictionary_named(name)?)?;
        verify(
            &input,
            &output,
            "fx_version 'cerulean'\ngame 'gta5'\n",
            "mp_fm_faov_eyebrowm_006 · facial overlay texture replacement",
        )
    }

    #[test]
    fn native_facial_overlay_metadata_is_not_registered_as_decorations() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let input = temp.path().join("input");
        let output = temp.path().join("output");
        fs::create_dir(&input)?;
        fs::write(input.join("facial_overlays.meta"), "<CPedFacialOverlays/>")?;
        let error = build(&input, &output).unwrap_err();
        assert!(format!("{error:#}").contains("Stock FiveM does not mount CPedFacialOverlays"));
        assert!(!output.exists());
        Ok(())
    }

    fn verify(input: &Path, output: &Path, manifest: &str, summary: &str) -> Result<()> {
        assert_eq!(inspect(input)?, summary);
        assert_eq!(build(input, output)?, summary);
        assert_eq!(inspect(output)?, summary);
        let mut expected =
            BTreeMap::from([("fxmanifest.lua".to_string(), manifest.as_bytes().to_vec())]);
        for entry in fs::read_dir(input)? {
            let path = entry?.path();
            let name = path.file_name().unwrap().to_str().unwrap().to_lowercase();
            let dest = if name.ends_with(".xml") || name.ends_with(".meta") {
                name
            } else {
                format!("stream/{name}")
            };
            expected.insert(dest, fs::read(path)?);
        }
        assert!(build(input, output).is_err());
        let mut actual = BTreeMap::new();
        for entry in walkdir::WalkDir::new(output) {
            let entry = entry?;
            if entry.file_type().is_file() {
                let path = entry.path();
                actual.insert(
                    path.strip_prefix(output)?
                        .to_string_lossy()
                        .replace('\\', "/"),
                    fs::read(path)?,
                );
            }
        }
        assert_eq!(expected, actual);
        Ok(())
    }

    #[test]
    fn ped_package_and_invalid_skeleton() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let input = temp.path().join("input");
        let output = temp.path().join("output");
        fs::create_dir(&input)?;
        fs::write(
            input.join("peds.meta"),
            "<CPedModelInfo__InitDataList><InitDatas><Item><Name>Scout</Name></Item></InitDatas></CPedModelInfo__InitDataList>",
        )?;
        fs::write(input.join("Scout.ytd"), dictionary()?)?;
        for ext in ["ydd", "ymt"] {
            fs::write(input.join(format!("scout.{ext}")), resource(&[0; 1024])?)?;
        }
        assert!(inspect(&input).is_err());
        let mut data = vec![0; 1024];
        pointer(&mut data, 48, 64);
        pointer(&mut data, 64 + 24, 192);
        pointer(&mut data, 192 + 32, 320);
        pointer(&mut data, 192 + 56, 496);
        data[192 + 94] = 2;
        data[496..498].fill(255);
        data[498] = 1;
        let skeleton = input.join("scout.yft");
        fs::write(&skeleton, resource(&data)?)?;
        let failure = build(&input, &output).unwrap_err();
        assert!(format!("{failure:#}").contains("Invalid parent for bone 1"));
        assert!(!output.exists());
        data[498] = 0;
        fs::write(skeleton, resource(&data)?)?;
        verify(
            &input,
            &output,
            "fx_version 'cerulean'\ngame 'gta5'\nfile 'peds.meta'\ndata_file 'PED_METADATA_FILE' 'peds.meta'\n",
            "scout · 2 bones",
        )
    }

    #[test]
    fn head_and_torso_package() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let input = temp.path().join("input");
        fs::create_dir(&input)?;
        let output = temp.path().join("output");
        let xml="<PedDecorationCollection><presets>
        <Item><nameHash>ink_a</nameHash><txdHash>ink</txdHash><txtHash>mark</txtHash><type>TYPE_TATTOO</type><zone>ZONE_HEAD</zone></Item>
        <Item><nameHash>ink_b</nameHash><txdHash>ink</txdHash><txtHash>mark</txtHash><type>TYPE_TATTOO</type><zone>ZONE_TORSO</zone></Item>
        </presets><nameHash>ink_overlays</nameHash></PedDecorationCollection>";
        let meta = input.join("ink_overlays.xml");
        fs::write(&meta, xml)?;
        assert!(build(&input, &output).is_err());
        assert!(!output.exists());
        fs::write(input.join("ink.ytd"), dictionary()?)?;
        let shop = input.join("shop_tattoo.meta");
        let entries = "<TattooShopItemArray><TattooShopItems><Item><collection>ink_overlays</collection><preset>ink_b</preset></Item></TattooShopItems></TattooShopItemArray>";
        fs::write(
            &shop,
            "<CTattooShopDlcData><tattoos><Item><collection>ink_overlays</collection><preset>ink_b</preset></Item></tattoos></CTattooShopDlcData>",
        )?;
        assert!(
            format!("{:#}", inspect(&input).unwrap_err())
                .contains("Unsupported tattoo shop schema")
        );
        fs::write(&shop, entries.replace("ink_b", "unknown"))?;
        assert!(inspect(&input).is_err());
        fs::write(shop, entries)?;
        verify(
            &input,
            &output,
            "fx_version 'cerulean'\ngame 'gta5'\nfile 'ink_overlays.xml'\ndata_file 'PED_OVERLAY_FILE' 'ink_overlays.xml'\nfile 'shop_tattoo.meta'\ndata_file 'TATTOO_SHOP_DLC_FILE' 'shop_tattoo.meta'\n",
            "ink_overlays/ink_a · type_tattoo · zone_head | ink_overlays/ink_b · type_tattoo · zone_torso",
        )?;
        fs::write(meta, xml.replace("mark", "unknown"))?;
        assert!(inspect(&input).is_err());
        Ok(())
    }
}
