mod dds;
mod encode;
mod growth;
pub(crate) mod pack_scan;
mod rename;
mod replacement;
use crate::pack::Encoding;
mod external;
pub(crate) mod launch;
mod stack;
pub(crate) mod watch;
pub use dds::DdsExport;
#[cfg(test)]
pub(crate) use dds::tests::fixture as dictionary_fixture;

use crate::preview::{Buffers, Resource};
use anyhow::{Context, Result, ensure};
use image::{
    Pixel, Rgba, RgbaImage,
    imageops::{FilterType::Triangle, resize},
};
use std::collections::BTreeMap;
use std::{
    collections::BTreeSet,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};
mod blocks;
pub(crate) use blocks::Format;
use texpresso::Format as Bc;

pub fn comparison_image(path: &Path, entry: usize) -> Result<RgbaImage> {
    Ok(TextureEditor::open_entry(path, entry)?.original)
}

/// Inflate once and decode lazily, keeping just one full-size image live.
pub(crate) fn comparison_entries(
    path: &Path,
) -> Result<impl Iterator<Item = (String, Result<RgbaImage>)>> {
    let (file, header) = read_resource(path)?;
    let entries = dictionary_entries(&file, &header, path)?;
    let names = TextureEditor::entry_names(&file, &entries)?;
    // An unsupported neighbour is allowed by the export layout validator,
    // but opening a later entry individually checks all earlier formats.
    // Preserve that behaviour and partial results for damaged dictionaries.
    let layout = ValidatedLayout::new(&file, &entries).ok().filter(|_| {
        let b = file.buffers();
        entries
            .iter()
            .all(|&d| b.read::<4>(d + 88).and_then(legacy_format).is_ok())
    });
    Ok(names.into_iter().enumerate().map(move |(i, name)| {
        let boundary = match &layout {
            Some(layout) => Ok(layout.boundaries[i]),
            None => TextureEditor::entry_boundary(&file, &entries, i),
        };
        let image = boundary.and_then(|end| {
            TextureEditor::decode_entry(&file, entries[i], end).map(|(_, _, image)| image)
        });
        (name, image)
    }))
}

/// Count changed RGBA pixels at native size. Pool the strongest difference
/// into each preview pixel so even one changed texel remains visible.
pub fn difference(a: &RgbaImage, b: &RgbaImage) -> Option<(usize, RgbaImage)> {
    if a.dimensions() != b.dimensions() || a.is_empty() {
        return None;
    }
    let (w, h) = a.dimensions();
    let scale = w.max(h).div_ceil(1024);
    let mut map = RgbaImage::from_pixel(w.div_ceil(scale), h.div_ceil(scale), Rgba([0, 0, 0, 255]));
    let mut changed = 0;
    for ((x, y, left), right) in a.enumerate_pixels().zip(b.pixels()) {
        if left == right {
            continue;
        }
        changed += 1;
        let intensity = (0..4).map(|c| left[c].abs_diff(right[c])).max().unwrap();
        let pixel = map.get_pixel_mut(x / scale, y / scale);
        let value = pixel[0].max(intensity.max(64));
        *pixel = Rgba([value, value, value, 255]);
    }
    Some((changed, map))
}

#[test]
fn differences_include_alpha_and_preserve_single_pixel_changes() {
    let a = RgbaImage::new(2049, 3);
    let mut b = a.clone();
    assert_eq!(difference(&a, &b).unwrap().0, 0);
    b.put_pixel(2048, 2, Rgba([0, 0, 0, 1]));
    b.put_pixel(0, 0, Rgba([255, 0, 0, 0]));
    let (count, map) = difference(&a, &b).unwrap();
    assert_eq!(count, 2);
    assert_eq!(map[(0, 0)][0], 255);
    assert!(map[(682, 0)][0] > 0);
    assert!(difference(&a, &map).is_none());
}

#[derive(Clone)]
enum Layer {
    Replacement(Arc<RgbaImage>),
    // None restores the base image, including its alpha channel.
    Stroke(Arc<Vec<[f32; 2]>>, u32, Option<[u8; 4]>),
    Half,
}

#[derive(Clone)]
pub struct TextureLayer {
    pub name: String,
    pub visible: bool,
    pub opacity: u8,
    operation: Layer,
    external_path: Option<PathBuf>,
}

impl TextureLayer {
    pub(crate) fn kind(&self) -> &'static str {
        match self.operation {
            Layer::Half => "half",
            Layer::Replacement(_) => "replace",
            Layer::Stroke(_, _, Some(_)) => "paint",
            Layer::Stroke(_, _, None) => "restore",
        }
    }

    pub fn linked_path(&self) -> Option<&Path> {
        self.external_path.as_deref()
    }

    pub fn supports_opacity(&self) -> bool {
        !matches!(self.operation, Layer::Half)
    }
}

struct StrokeCache {
    layer_index: usize,
    points_drawn: usize,
    composite: RgbaImage,
    resized_base: Option<RgbaImage>,
    covered: Option<Vec<u64>>,
}

pub struct TextureEditor {
    source: PathBuf,
    header: [u8; 16],
    file: Resource,
    descriptor: usize,
    pixels: usize,
    stride: usize,
    format: Option<Format>,
    code: u8,
    levels: u8,
    original: RgbaImage,
    layers: Vec<TextureLayer>,
    undo_stack: Vec<Vec<TextureLayer>>,
    redo_stack: Vec<Vec<TextureLayer>>,
    stroke_cache: Option<StrokeCache>,
}

#[derive(serde::Serialize)]
pub(crate) struct TextureEntry {
    index: usize,
    name: String,
    width: usize,
    height: usize,
    format: String,
    mipmaps: u8,
}

impl TextureEntry {
    fn read(file: &Resource, index: usize, descriptor: usize) -> Result<Self> {
        let name = TextureEditor::entry_name(file, index, descriptor)?;
        let b = file.buffers();
        let tag = b.read::<4>(descriptor + 88)?;
        let format = if tag.iter().all(|c| c.is_ascii_graphic() || *c == b' ') {
            String::from_utf8_lossy(&tag).trim_end().to_owned()
        } else {
            format!("D3D:{}", u32::from_le_bytes(tag))
        };
        Ok(Self {
            index,
            name,
            width: b.short(descriptor + 80)?,
            height: b.short(descriptor + 82)?,
            format,
            mipmaps: b.read::<1>(descriptor + 93)?[0].max(1),
        })
    }
}

fn bytes(format: Option<Format>, code: u8, w: u32, h: u32) -> usize {
    format.map_or(w as usize * h as usize * raw_size(code), |f| {
        f.compressed_size(w as usize, h as usize)
    })
}

struct TextureLayout {
    w: usize,
    h: usize,
    levels: u8,
    code: u8,
    format: Option<Format>,
    stride: usize,
}

fn legacy_chain_bytes(stride: usize, height: usize, levels: u8) -> usize {
    let mut size = stride * height;
    let mut total = 0;
    for _ in 0..levels {
        total += size;
        size /= 4;
    }
    total
}
pub(crate) fn legacy_format(tag: [u8; 4]) -> Result<Option<Format>> {
    let format = match &tag {
        b"DXT1" => Some(Format::Legacy(Bc::Bc1)),
        b"DXT3" => Some(Format::Legacy(Bc::Bc2)),
        b"DXT5" => Some(Format::Legacy(Bc::Bc3)),
        b"ATI1" | b"BC4U" => Some(Format::Legacy(Bc::Bc4)),
        b"ATI2" | b"BC5U" => Some(Format::Legacy(Bc::Bc5)),
        b"BC7 " => Some(Format::Bc7),
        [21 | 22 | 25 | 28 | 32 | 50, 0, 0, 0] => None,
        _ => anyhow::bail!("Unsupported texture format"),
    };
    Ok(format)
}

fn texture_layout(
    b: &Buffers<'_>,
    descriptor: usize,
    pixels: usize,
    boundary: usize,
) -> Result<TextureLayout> {
    let w = b.short(descriptor + 80)?;
    let h = b.short(descriptor + 82)?;
    ensure!(
        w * h > 0 && w * h <= 16777216,
        "Unsupported texture dimensions"
    );
    let levels = b.read::<1>(descriptor + 93)?[0].max(1);
    ensure!(
        u32::from(levels) <= w.max(h).ilog2() + 1,
        "Invalid mip count"
    );
    let tag = b.read::<4>(descriptor + 88)?;
    let format = legacy_format(tag)?;
    let stride = b.short(descriptor + 86)?;
    let mut boundary = boundary.min(b.0.len());
    if let Some(f) = format {
        let required: usize = (0..levels)
            .map(|i| f.compressed_size((w >> i).max(1), (h >> i).max(1)))
            .sum();
        if pixels + required > boundary {
            boundary = boundary.min(pixels + legacy_chain_bytes(stride, h, levels));
        }
    }
    let mut end = pixels;
    let mut complete = 0;
    for i in 0..levels {
        let mip_w = (w >> i).max(1);
        let mip_h = (h >> i).max(1);
        let next = end
            + match format {
                Some(format) => format.compressed_size(mip_w, mip_h),
                None => mip_h * raw_pitch(w, stride, tag[0], i),
            };
        // Legacy BC dictionaries can pack the next entry into the sub-block
        // mip tail. Never read or overwrite that entry, even during re-encoding.
        if next > boundary {
            ensure!(
                i > 0 && format.is_some() && (mip_w < 4 || mip_h < 4),
                "Shared pixel storage"
            );
            break;
        }
        end = next;
        complete += 1;
    }
    Ok(TextureLayout {
        w,
        h,
        levels: complete,
        code: tag[0],
        format,
        stride,
    })
}

#[derive(Clone, Copy)]
pub enum ResizeScope {
    Models,
    Dictionaries,
    Both,
}

#[derive(Debug, Default)]
pub struct ResizePlan {
    pub rows: Vec<String>,
    // Only files with actual proposed changes are eligible for publication.
    pub inputs: BTreeMap<String, String>,
}

fn resource_paths<'a>(
    items: &'a [crate::pack::Item],
    marked: &BTreeSet<usize>,
    scope: ResizeScope,
) -> Result<BTreeSet<&'a str>> {
    let mut models = BTreeSet::new();
    for &idx in marked {
        crate::progress::checkpoint()?;
        let item = items
            .get(idx)
            .context("Marked garment no longer available")?;
        if !matches!(scope, ResizeScope::Models) {
            for file in &item.textures {
                if Path::new(file)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("ytd"))
                {
                    models.insert(file.as_str());
                }
            }
        }
        if matches!(scope, ResizeScope::Dictionaries) {
            continue;
        }
        for model in std::iter::once(&item.model).chain(&item.alternates) {
            if is_ydd(Path::new(model)) {
                models.insert(model.as_str());
            }
        }
    }
    ensure!(
        !models.is_empty(),
        "Select garments with compatible Legacy resources."
    );
    Ok(models)
}
pub fn resize_plan(
    items: &[crate::pack::Item],
    marked: &BTreeSet<usize>,
    limits: ResizeLimits,
    scope: ResizeScope,
) -> Result<ResizePlan> {
    let mut plan = ResizePlan::default();
    for model in resource_paths(items, marked, scope)? {
        crate::progress::checkpoint()?;
        let first = plan.rows.len();
        visit_oversized(Path::new(model), limits, |idx, w, h, limit| {
            let (mut x, mut y) = (w, h);
            while x.max(y) > limit as usize {
                x = (x / 2).max(1);
                y = (y / 2).max(1);
            }
            plan.rows.push(format!(
                "{model} · map {} · {w}×{h} → {x}×{y}",
                idx + 1
            ));
        })?;
        if plan.rows.len() != first {
            plan.inputs.insert(model.to_owned(), crate::outfit::digest(Path::new(model))?);
        }
    }
    Ok(plan)
}

/// Repeated resource references share one copy. A stale input invalidates
/// the entire stage, including files converted earlier in the batch.
pub fn apply_resize_plan(
    inputs: &BTreeMap<String, String>,
    destination: &Path,
    limits: ResizeLimits,
) -> Result<std::collections::HashMap<String, String>> {
    ensure!(!destination.try_exists()?, "Choose a new output directory");
    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let stage = tempfile::tempdir_in(parent)?;
    let mut copies = std::collections::HashMap::new();
    let total = inputs.len();
    for (index, (model, _)) in inputs.iter().enumerate() {
        crate::progress::checkpoint()?;
        crate::progress::report(format_args!("Checking resource {} of {total}", index + 1));
        let source = Path::new(model);
        let (file, mut header) =
            read_resource(source).with_context(|| format!("Reading {model}"))?;
        let (file, changed) = optimize_dictionary(source, file, &mut header, limits)
            .with_context(|| format!("Optimising {model}"))?;
        if changed == 0 {
            continue;
        }
        let folder = (index + 1).to_string();
        let name = source.file_name().context("Missing model name")?;
        let dir = stage.path().join(&folder);
        fs::create_dir(&dir)?;
        write_resource(&dir.join(name), &header, &file.0)?;
        copies.insert(
            model.to_owned(),
            destination
                .join(folder)
                .join(name)
                .into_os_string()
                .into_string()
                .ok()
                .context("Invalid model path")?,
        );
    }
    for (model, expected) in inputs {
        crate::progress::checkpoint()?;
        ensure!(
            copies.contains_key(model) && crate::outfit::digest(Path::new(model))? == *expected,
            "{} changed during optimisation. Review the changes again.",
            crate::filename(model)
        );
    }
    crate::progress::begin_commit()?;
    if !copies.is_empty() {
        ensure!(!destination.try_exists()?, "Choose a new output directory");
        crate::project::publish_directory(stage.path(), destination)?;
    }
    Ok(copies)
}

#[cfg(test)]
fn optimize_resources(
    items: &[crate::pack::Item],
    marked: &BTreeSet<usize>,
    destination: &Path,
    limits: ResizeLimits,
    include_ytd: bool,
) -> Result<std::collections::HashMap<String, String>> {
    let scope = if include_ytd { ResizeScope::Both } else { ResizeScope::Models };
    let plan = resize_plan(items, marked, limits, scope)?;
    apply_resize_plan(&plan.inputs, destination, limits)
}

pub fn assign_resources(
    item: &mut crate::pack::Item,
    copies: &std::collections::HashMap<String, String>,
) {
    for path in std::iter::once(&mut item.model)
        .chain(&mut item.alternates)
        .chain(&mut item.textures)
    {
        if let Some(copy) = copies.get(path) {
            path.clone_from(copy);
        }
    }
}

pub fn optimize_embedded(source: &Path, destination: &Path, limit: u32) -> Result<usize> {
    export_embedded(source, destination, Some(limit), &BTreeMap::new())
}

pub(crate) fn export_embedded(
    source: &Path,
    destination: &Path,
    default: Option<u32>,
    overrides: &BTreeMap<String, u32>,
) -> Result<usize> {
    ensure!(
        is_ydd(source) && is_ydd(destination),
        "Choose a YDD source and output"
    );
    export_mapped(
        source,
        destination,
        default,
        overrides,
        Encoding::default(),
        &BTreeMap::new(),
        None,
    )
}

pub(crate) fn export_mapped(
    source: &Path,
    destination: &Path,
    default: Option<u32>,
    overrides: &BTreeMap<String, u32>,
    encoding: Encoding,
    encodings: &BTreeMap<String, Encoding>,
    maps: Option<[u32; 3]>,
) -> Result<usize> {
    ensure!(
        is_ydd(source) == is_ydd(destination),
        "Expected matching texture resource types"
    );
    ensure!(!destination.try_exists()?, "Choose a new texture output");
    let (file, mut header) = read_resource(source)?;
    let (file, changed) = optimize_entries(
        source,
        (file, &mut header),
        default,
        overrides,
        encoding,
        encodings,
        maps,
    )?;
    if changed > 0 {
        write_resource_file(destination, &header, &file.0)?.persist_noclobber(destination)?;
    }
    Ok(changed)
}

/// Preserve dictionary names and hashes while replacing all pixel payloads.
pub(crate) fn reserve_variation(source: &Path, dest: &Path) -> Result<()> {
    ensure!(
        source
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("ytd")),
        "A Legacy YTD is needed to reserve a texture."
    );
    let (mut file, mut header) = read_resource(source)?;
    let entries = dictionary_entries(&file, &header, source)?;
    ensure!(!entries.is_empty(), "Choose a nonempty texture dictionary.");
    let mut used = file.0.len() - file.1;
    let original_end = file.0.len();
    let layout = ValidatedLayout::new(&file, &entries)?;
    for index in 0..entries.len() {
        crate::progress::checkpoint()?;
        let mut editor = TextureEditor::from_resource_with_boundary(
            source.to_owned(),
            header,
            file,
            &entries,
            index,
            layout.boundaries[index].min(original_end),
        )?;
        let end = editor.pixels + editor.storage_bytes();
        editor.file.0[editor.pixels..end].fill(0);
        editor.encode_export(
            &mut header,
            Encoding {
                dimensions: Some([4, 4]),
                compression: Some(crate::pack::Compression::Dxt5),
                mip_levels: Some(1),
            },
            &mut used,
            Some(RgbaImage::new(4, 4)),
        )?;
        file = editor.file;
    }
    write_resource(dest, &header, &file.0)
}

fn is_ydd(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ydd"))
}

fn dictionary_entries(file: &Resource, header: &[u8; 16], path: &Path) -> Result<Vec<usize>> {
    let b = file.buffers();
    if !is_ydd(path) {
        return b.list(0x30);
    }
    ensure!(
        header[4..8] == 165u32.to_le_bytes(),
        "Expected Legacy YDD version 165"
    );
    let mut dictionaries = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut entries = Vec::new();
    for drawable in b.list(0x30)? {
        let group_field = drawable + 0x10;
        ensure!(group_field + 8 <= file.1, "Invalid drawable shader group");
        if b.read::<8>(group_field)? == [0; 8] {
            continue;
        }
        let dictionary_field = b.ptr(group_field)? + 8;
        ensure!(dictionary_field + 8 <= file.1, "Invalid shader group");
        if b.read::<8>(dictionary_field)? == [0; 8] {
            continue;
        }
        let dictionary = b.ptr(dictionary_field)?;
        ensure!(
            dictionary + 0x40 <= file.1,
            "Invalid embedded texture dictionary"
        );
        if !dictionaries.insert(dictionary) || b.short(dictionary + 0x38)? == 0 {
            continue;
        }
        for descriptor in b.list(dictionary + 0x30)? {
            if seen.insert(descriptor) {
                ensure!(entries.len() < 512, "Too many embedded textures");
                entries.push(descriptor);
            }
        }
    }
    Ok(entries)
}

fn longest_edge(file: &Resource, descriptor: usize) -> Result<usize> {
    ensure!(descriptor + 120 <= file.1, "Invalid texture descriptor");
    let b = file.buffers();
    let w = b.short(descriptor + 80)?;
    let h = b.short(descriptor + 82)?;
    ensure!(w > 0 && h > 0, "Invalid texture dimensions");
    Ok(w.max(h))
}

fn map_limit(limits: [u32; 3], mask: u8, external: Option<&str>) -> Option<u32> {
    // Shared embedded maps must fit every shader role that samples them.
    limits
        .into_iter()
        .enumerate()
        .filter_map(|(i, limit)| (mask & (1 << i) != 0).then_some(limit))
        .min()
        .or_else(|| {
            external.map(|name| limits[crate::preview::texture_role(&name.to_ascii_lowercase())])
        })
}

#[derive(Clone, Copy)]
pub enum ResizeLimits {
    Uniform(u32),
    Maps([u32; 3]),
}

fn visit_oversized(
    path: &Path,
    scan: ResizeLimits,
    mut visit: impl FnMut(usize, usize, usize, u32),
) -> Result<bool> {
    let (file, header) = Resource::system_pages(path)?;
    let entries = dictionary_entries(&file, &header, path)?;
    ensure!(is_ydd(path) || !entries.is_empty(), "No textures found");
    let embedded = is_ydd(path);
    let roles = if embedded && matches!(scan, ResizeLimits::Maps(_)) && !entries.is_empty() {
        crate::preview::embedded_roles(&file.buffers())?
    } else {
        BTreeMap::new()
    };
    let names = if !embedded && matches!(scan, ResizeLimits::Maps(_)) {
        TextureEditor::entry_names(&file, &entries)?
    } else {
        Vec::new()
    };
    let mut large = false;
    for (index, descriptor) in entries.into_iter().enumerate() {
        let limit = match scan {
            ResizeLimits::Uniform(limit) => Some(limit),
            ResizeLimits::Maps(limits) if embedded => map_limit(
                limits,
                roles.get(&descriptor).copied().unwrap_or_default(),
                None,
            ),
            ResizeLimits::Maps(limits) => map_limit(limits, 0, Some(&names[index])),
        };
        let edge = longest_edge(&file, descriptor)?;
        if let Some(limit) = limit.filter(|&n| edge > n as usize) {
            ensure!(limit > 0, "Choose a positive texture limit");
            let b = file.buffers();
            visit(
                index,
                b.short(descriptor + 80)?,
                b.short(descriptor + 82)?,
                limit,
            );
            large = true;
        }
    }
    Ok(large)
}

/// Skip a garment if any source required by its batch operation is unreadable.
pub fn oversized(
    items: &[crate::pack::Item],
    embedded: bool,
    limit: u32,
) -> Result<(BTreeSet<usize>, usize)> {
    scan_sizes(items, ResizeLimits::Uniform(limit), Some(embedded))
}

pub fn oversized_maps(project: &crate::project::Project) -> Result<(BTreeSet<usize>, usize)> {
    scan_sizes(
        &project.items,
        ResizeLimits::Maps(project.check_limits().0),
        None,
    )
}

fn scan_sizes<'a>(
    items: &'a [crate::pack::Item],
    scan: ResizeLimits,
    embedded_only: Option<bool>,
) -> Result<(BTreeSet<usize>, usize)> {
    let mut cache = std::collections::HashMap::new();
    let mut marked = BTreeSet::new();
    let mut skipped = 0;
    for (idx, item) in items.iter().enumerate() {
        crate::progress::checkpoint()?;
        if idx % 64 == 0 {
            crate::progress::report(format_args!(
                "Scanning garment {} of {}",
                idx + 1,
                items.len()
            ));
        }
        let mut large = false;
        let mut invalid = false;
        if matches!(scan, ResizeLimits::Maps(_)) && item.reserved_drawable {
            continue;
        }
        let mut inspect = |name: &'a str, embedded: bool| {
            let path = Path::new(name);
            if embedded && !is_ydd(path) {
                return;
            }
            if !embedded
                && !path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("ytd"))
            {
                invalid = true;
                return;
            }
            if cache.len() >= 16384 {
                cache.clear();
            }
            match *cache
                .entry(name)
                .or_insert_with(|| visit_oversized(path, scan, |_, _, _, _| {}).ok())
            {
                Some(found) => large |= found,
                None => invalid = true,
            }
        };
        if embedded_only != Some(false) {
            inspect(&item.model, true);
            for model in &item.alternates {
                inspect(model, true);
            }
        }
        if embedded_only != Some(true) {
            for dict in &item.textures {
                inspect(dict, false);
            }
        }
        if invalid {
            skipped += 1;
        } else if large {
            marked.insert(idx);
        }
    }
    crate::progress::begin_commit()?;
    Ok((marked, skipped))
}

fn optimize_dictionary(
    source: &Path,
    file: Resource,
    header: &mut [u8; 16],
    limits: ResizeLimits,
) -> Result<(Resource, usize)> {
    let (default, maps) = match limits {
        ResizeLimits::Uniform(limit) => (Some(limit), None),
        ResizeLimits::Maps(limits) => (None, Some(limits)),
    };
    optimize_entries(
        source,
        (file, header),
        default,
        &BTreeMap::new(),
        Encoding::default(),
        &BTreeMap::new(),
        maps,
    )
}

struct ValidatedLayout {
    boundaries: Vec<usize>,
}

impl ValidatedLayout {
    fn new(file: &Resource, entries: &[usize]) -> Result<Self> {
        let b = file.buffers();
        let mut by_desc: Vec<usize> = Vec::with_capacity(entries.len());
        let mut by_pixels: Vec<(usize, usize, usize)> = Vec::with_capacity(entries.len());
        for (index, &descriptor) in entries.iter().enumerate() {
            ensure!(descriptor + 120 <= file.1, "Invalid texture descriptor");
            let pixels = b.ptr(descriptor + 112)?;
            ensure!(pixels >= file.1, "Invalid texture pages");
            by_desc.push(descriptor);
            by_pixels.push((pixels, descriptor, index));
        }
        by_desc.sort_unstable();
        for pair in by_desc.windows(2) {
            ensure!(pair[0] + 120 <= pair[1], "Shared texture descriptor");
        }
        by_pixels.sort_unstable_by_key(|&(pixels, _, _)| pixels);
        let mut boundaries = vec![usize::MAX; entries.len()];
        for i in 0..by_pixels.len() {
            let (pixels, descriptor, index) = by_pixels[i];
            let next_pixels = by_pixels.get(i + 1).map_or(usize::MAX, |&(p, _, _)| p);
            if next_pixels != usize::MAX {
                ensure!(pixels < next_pixels, "Shared pixel storage");
                if legacy_format(b.read::<4>(descriptor + 88)?).is_ok() {
                    texture_layout(&b, descriptor, pixels, next_pixels)?;
                }
            }
            boundaries[index] = next_pixels;
        }
        Ok(Self { boundaries })
    }
}

pub(crate) fn remap_container(
    path: &Path,
    out: &Path,
    remap: impl Fn(&RgbaImage) -> RgbaImage,
    optimization: Option<(u32, crate::pack::Compression)>,
) -> Result<usize> {
    let (mut file, mut header) = read_resource(path)?;
    let entries = dictionary_entries(&file, &header, path)?;
    if entries.is_empty() {
        fs::copy(path, out)?;
        return Ok(0);
    }
    let layout = ValidatedLayout::new(&file, &entries)?;
    for (index, &boundary) in layout.boundaries.iter().enumerate() {
        crate::progress::checkpoint()?;
        let mut editor = TextureEditor::from_resource_with_boundary(
            path.to_owned(),
            header,
            file,
            &entries,
            index,
            boundary,
        )
        .with_context(|| format!("Texture entry {}", index + 1))?;
        let next = remap(&editor.original);
        editor.add_layer("UV repack", Layer::Replacement(Arc::new(next)), None);
        let mut data = std::mem::take(&mut editor.file.0);
        editor.apply_edits(&mut data)?;
        editor.file.0 = data;
        file = editor.file;
    }
    if let Some((limit, compression)) = optimization {
        let (encoded, _) = optimize_entries(
            path,
            (file, &mut header),
            Some(limit),
            &BTreeMap::new(),
            Encoding {
                compression: Some(compression),
                ..Default::default()
            },
            &BTreeMap::new(),
            None,
        )?;
        file = encoded;
    }
    write_resource_file(out, &header, &file.0)?.persist_noclobber(out)?;
    Ok(entries.len())
}

fn optimize_entries(
    source: &Path,
    (mut file, header): (Resource, &mut [u8; 16]),
    default: Option<u32>,
    overrides: &BTreeMap<String, u32>,
    encoding: Encoding,
    encodings: &BTreeMap<String, Encoding>,
    maps: Option<[u32; 3]>,
) -> Result<(Resource, usize)> {
    ensure!(
        default
            .iter()
            .chain(overrides.values())
            .all(|&n| matches!(n, 512 | 1024 | 2048)),
        "Invalid texture limit"
    );
    let entries = dictionary_entries(&file, header, source)?;
    let roles = if maps.is_some() && is_ydd(source) && !entries.is_empty() {
        crate::preview::embedded_roles(&file.buffers())?
    } else {
        BTreeMap::new()
    };
    let names = if overrides.is_empty() && encodings.is_empty() && maps.is_none() {
        Vec::new()
    } else {
        let names = TextureEditor::entry_names(&file, &entries)?;
        let mut counts = std::collections::HashMap::new();
        if !overrides.is_empty() || !encodings.is_empty() {
            for name in &names {
                *counts.entry(name.as_str()).or_insert(0usize) += 1;
            }
        }
        for key in overrides.keys().chain(encodings.keys()) {
            ensure!(
                counts.get(key.as_str()) == Some(&1),
                "Embedded texture '{key}' is missing or ambiguous. Use Repair texture overrides."
            );
        }
        names
    };
    ensure!(is_ydd(source) || !entries.is_empty(), "No textures found");
    // An unknown layout has no provable end. Later pixel buffers may overlap
    // it, so keep the entire suffix intact during automatic compression.
    let mut unknown_start = usize::MAX;
    if encoding.compression == Some(crate::pack::Compression::AutoAlpha) {
        let buffers = file.buffers();
        for &descriptor in &entries {
            if legacy_format(buffers.read::<4>(descriptor + 88)?).is_err() {
                ensure!(descriptor + 120 <= file.1, "Invalid texture descriptor");
                let at = buffers.ptr(descriptor + 112)?;
                ensure!(at >= file.1 && at < file.0.len(), "Invalid texture pages");
                unknown_start = unknown_start.min(at);
            }
        }
    }
    let mut changed = 0;
    let mut used = file.0.len() - file.1;
    // Each entry is visited once. Relocations append beyond the original file,
    // so unread entries retain their original bounds even after page growth.
    let original_end = file.0.len();
    let layout = ValidatedLayout::new(&file, &entries)?;
    for (index, &descriptor) in entries.iter().enumerate() {
        let mut setting = names
            .get(index)
            .and_then(|name| encodings.get(name))
            .copied()
            .unwrap_or(encoding);
        if encoding.compression == Some(crate::pack::Compression::AutoAlpha)
            && setting.compression.is_none()
        {
            setting.compression = encoding.compression;
        }
        let limit = names
            .get(index)
            .and_then(|name| overrides.get(name))
            .copied()
            .or(default)
            .or_else(|| {
                let limits = maps?;
                let mask = roles.get(&descriptor).copied().unwrap_or_default();
                map_limit(
                    limits,
                    mask,
                    (!is_ydd(source)).then(|| names[index].as_str()),
                )
            })
            .unwrap_or(u32::MAX);
        // Automatic compression is opportunistic. An explicit resize or format
        // request must still report an unsupported entry to the author.
        if setting.compression == Some(crate::pack::Compression::AutoAlpha)
            && setting.dimensions.is_none()
            && setting.mip_levels.is_none()
            && names
                .get(index)
                .is_none_or(|name| !encodings.contains_key(name))
            && longest_edge(&file, descriptor)? <= limit as usize
            && unknown_start != usize::MAX
            && file.buffers().ptr(descriptor + 112)? >= unknown_start
        {
            continue;
        }
        if setting == Encoding::default() && longest_edge(&file, descriptor)? <= limit as usize {
            continue;
        }
        let mut editor = TextureEditor::from_resource_with_boundary(
            source.to_owned(),
            *header,
            file,
            &entries,
            index,
            layout.boundaries[index].min(original_end),
        )
        .with_context(|| format!("Texture entry {}", index + 1))?;
        while setting.dimensions.is_none()
            && editor.dimensions().0.max(editor.dimensions().1) > limit
        {
            editor.add_layer("Half resolution", Layer::Half, None);
        }
        // A size-only optimisation uses DXT1 for opaque maps and DXT5 for alpha.
        // Untouched entries above were skipped before decoding.
        if setting.compression.is_none() && editor.reductions() > 0 {
            setting.compression = Some(crate::pack::Compression::AutoAlpha);
        }
        if editor.encode_export(header, setting, &mut used, None)? {
            changed += 1;
        }
        file = editor.file;
    }
    Ok((file, changed))
}

/// Resolve exported texture indices through names.json and other images by stem.
pub(crate) fn embedded_selection(paths: &[PathBuf]) -> Result<BTreeMap<String, PathBuf>> {
    let mut selected = BTreeMap::new();
    let parent = paths
        .first()
        .and_then(|p| p.parent())
        .context("Select replacement images")?;
    let manifest = parent.join("names.json");
    let names: Option<Vec<String>> = if manifest.try_exists()? {
        ensure!(
            manifest.metadata()?.len() <= 4 * 1024 * 1024,
            "Texture name list too large"
        );
        Some(serde_json::from_slice(&fs::read(manifest)?).context("Invalid names.json")?)
    } else {
        None
    };
    for path in paths {
        ensure!(
            path.parent() == Some(parent),
            "Select files from one folder"
        );
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .context("Missing image name")?;
        let name = if let Some(digits) = stem
            .strip_prefix("texture_")
            .filter(|s| s.len() >= 3 && s.bytes().all(|c| c.is_ascii_digit()))
        {
            let index = digits.parse::<usize>()?;
            names
                .as_ref()
                .and_then(|list| list.get(index))
                .with_context(|| format!("Missing names.json entry for {stem}"))?
                .clone()
        } else {
            stem.to_owned()
        };
        ensure!(
            !name.is_empty() && selected.insert(name.clone(), path.clone()).is_none(),
            "Invalid or duplicate replacement for {name}"
        );
    }
    Ok(selected)
}

pub(crate) fn remap_settings(
    item: &mut crate::pack::Item,
    alternate: Option<usize>,
    names: &BTreeMap<String, String>,
) {
    fn remap<T>(map: &mut BTreeMap<String, T>, names: &BTreeMap<String, String>) {
        let moved: Vec<_> = names
            .iter()
            .filter_map(|(old, new)| map.remove(old).map(|v| (new.clone(), v)))
            .collect();
        map.extend(moved);
    }
    if let Some(index) = alternate {
        if let Some(limits) = item.build_alternate_limits.get_mut(&index) {
            remap(&mut limits.entries, names);
        }
        if let Some(settings) = item.build_alternate_encoding.get_mut(&index) {
            remap(settings, names);
        }
        return;
    }
    remap(&mut item.build_embedded_limits, names);
    remap(&mut item.build_embedded_encoding, names);
}

pub(crate) fn edit_embedded_copy(
    source: &Path,
    destination: &Path,
    replacements: &BTreeMap<String, PathBuf>,
    renames: &BTreeMap<String, String>,
) -> Result<()> {
    ensure!(
        is_ydd(source) && is_ydd(destination) && !(replacements.is_empty() && renames.is_empty()),
        "Expected a model and embedded replacements"
    );
    let (mut file, mut header) = read_resource(source)?;
    let entries = dictionary_entries(&file, &header, source)?;
    let names = TextureEditor::entry_names(&file, &entries)?;
    let end = file.0.len();
    let mut used = end - file.1;
    // Keep per-entry validation for a single edit or unusual dictionaries.
    // A normal batch can share the original boundaries even if graphics data grows.
    let layout = if replacements.len() > 1
        && entries.iter().all(|&at| {
            file.buffers()
                .read::<4>(at + 88)
                .and_then(legacy_format)
                .is_ok()
        })
    {
        ValidatedLayout::new(&file, &entries).ok()
    } else {
        None
    };
    let indices = rename::lookup(&names, replacements);
    for (name, image_path) in replacements {
        crate::progress::checkpoint()?;
        let index = indices
            .get(name.as_str())
            .with_context(|| format!("Missing embedded texture {name}"))?
            .with_context(|| format!("Ambiguous embedded texture {name}"))?;
        let pixels = replacement::decode(image_path)
            .with_context(|| format!("Reading replacement {}", image_path.display()))?;
        let mut editor = match &layout {
            Some(layout) => TextureEditor::from_resource_with_boundary(
                source.to_owned(),
                header,
                file,
                &entries,
                index,
                layout.boundaries[index].min(end),
            )?,
            None => TextureEditor::from_resource(source.to_owned(), header, file, &entries, index)?,
        };
        let mut encoding = Encoding {
            dimensions: Some([pixels.width(), pixels.height()]),
            ..Default::default()
        };
        // XRGB has no alpha and DXT1 cannot preserve partial transparency.
        if pixels.pixels().any(|p| p[3] != 255) {
            if editor.code == 22 {
                encoding.compression = Some(crate::pack::Compression::Rgba);
            } else if matches!(editor.format, Some(Format::Legacy(Bc::Bc1))) {
                encoding.compression = Some(crate::pack::Compression::Dxt5);
            }
        }
        editor.encode_export(&mut header, encoding, &mut used, Some(pixels))?;
        file = editor.file;
    }
    if !renames.is_empty() {
        rename::apply(&mut file, &mut header, &entries, &names, renames)?;
    }
    write_resource_file(destination, &header, &file.0)?.persist_noclobber(destination)?;
    Ok(())
}

fn read_resource(path: &Path) -> Result<(Resource, [u8; 16])> {
    Resource::with_header(path)
}

/// A Legacy v13 dictionary with one named BC3 texture, one virtual page
/// and one graphics page. Keep the pointer table, name and hash separate.
pub(crate) fn write_overlay_ytd(source: &Path, name: &str, output: &Path) -> Result<()> {
    ensure!(
        name.len() <= 127
            && name.starts_with("mp_fm_faov_")
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
        "Invalid facial overlay name"
    );
    if source
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("dds"))
    {
        let image = TextureEditor::variation_pixels(source)?;
        ensure!(
            [image.width(), image.height()]
                .into_iter()
                .all(|v| v.is_power_of_two() && (4..=4096).contains(&v)),
            "Use power-of-two DDS dimensions from 4 to 4096"
        );
        return write_bc3(image, name, output, true);
    }
    write_alpha_ytd(source, name, output)
}
pub(crate) fn write_alpha_ytd(png: &Path, name: &str, output: &Path) -> Result<()> {
    let (w, h) = image::ImageReader::with_format(
        std::io::BufReader::new(fs::File::open(png)?),
        image::ImageFormat::Png,
    )
    .into_dimensions()?;
    ensure!(
        [w, h]
            .into_iter()
            .all(|v| v.is_power_of_two() && (4..=4096).contains(&v)),
        "Use power-of-two PNG dimensions from 4 to 4096"
    );
    write_bc3(TextureEditor::read_png(png, (w, h))?, name, output, true)
}

pub(crate) fn write_clothing_ytd(source: &Path, name: &str, output: &Path) -> Result<()> {
    let image = TextureEditor::variation_pixels(source)?;
    ensure!(
        [image.width(), image.height()]
            .into_iter()
            .all(|v| v.is_power_of_two() && (4..=4096).contains(&v)),
        "Use power-of-two images from 4 to 4096 or attach a matching YTD first"
    );
    write_bc3(image, name, output, false)
}

fn write_bc3(mut img: RgbaImage, name: &str, output: &Path, overlay: bool) -> Result<()> {
    ensure!(
        !name.is_empty()
            && name.len() <= 127
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
        "Invalid texture name"
    );
    let (w, h) = img.dimensions();
    let alpha = |im: &RgbaImage| im.pixels().any(|p| p[3] > 0) && im.pixels().any(|p| p[3] < 255);
    ensure!(
        !overlay || alpha(&img),
        "Use visible and transparent pixels"
    );
    let levels = w.max(h).ilog2() + 1;
    let size: usize = (0..levels)
        .map(|i| {
            bytes(
                Some(Format::Legacy(Bc::Bc3)),
                0,
                (w >> i).max(1),
                (h >> i).max(1),
            )
        })
        .sum();
    const SYS: usize = 8192;
    let graphics = size.next_power_of_two().max(SYS);
    let mut header = [0u8; 16];
    header[..4].copy_from_slice(b"RSC7");
    header[4] = 13;
    header[8..12].copy_from_slice(&0x20000u32.to_le_bytes());
    header[12..].copy_from_slice(&(0xd0020000u32 | (graphics / SYS).ilog2()).to_le_bytes());
    let mut data = vec![0u8; SYS + graphics];
    const TEX: usize = 0x100;
    for (at, value) in [
        (4, 1u32),
        (8, 0x50000040),
        (24, 1),
        (32, 0x50000080),
        (40, 0x10001),
        (48, 0x50000090),
        (56, 0x10001),
        (72, 0x101),
        (128, crate::pack::hash(name)),
        (144, 0x50000000 + TEX as u32),
        (TEX + 4, 1),
        (TEX + 40, 0x50000200),
        (TEX + 48, 0x800001),
        (TEX + 80, w | (h << 16)),
        (TEX + 84, 1 | (w << 16)),
        (TEX + 88, u32::from_le_bytes(*b"DXT5")),
        (TEX + 92, levels << 8),
        (TEX + 112, 0x60000000),
    ] {
        data[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    data[512..512 + name.len()].copy_from_slice(name.as_bytes());
    let mut cursor = SYS;
    for level in 0..levels {
        crate::progress::checkpoint()?;
        let (width, height) = img.dimensions();
        let n = bytes(Some(Format::Legacy(Bc::Bc3)), 0, width, height);
        Format::Legacy(Bc::Bc3).compress(
            &img,
            width as usize,
            height as usize,
            &mut data[cursor..cursor + n],
        )?;
        cursor += n;
        if level + 1 < levels {
            img = resize(&img, (width / 2).max(1), (height / 2).max(1), Triangle);
        }
    }
    write_resource(output, &header, &data)?;
    let saved = TextureEditor::open_entry(output, 0)?;
    ensure!(
        saved.levels == levels as u8
            && saved.original.dimensions() == (w, h)
            && (!overlay || alpha(&saved.original)),
        "Texture lost its size, mipmaps or transparency"
    );
    Ok(())
}

pub(crate) fn write_resource(path: &Path, header: &[u8; 16], data: &[u8]) -> Result<()> {
    write_resource_file(path, header, data)?.persist(path)?;
    Ok(())
}

fn write_resource_file(
    path: &Path,
    header: &[u8; 16],
    data: &[u8],
) -> Result<tempfile::NamedTempFile> {
    deflate_resource(path, header, data, flate2::Compression::fast())
}

fn deflate_resource(
    path: &Path,
    header: &[u8; 16],
    data: &[u8],
    level: flate2::Compression,
) -> Result<tempfile::NamedTempFile> {
    let mut out = tempfile::NamedTempFile::new_in(
        path.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?;
    out.write_all(header)?;
    let mut encoder = flate2::write::DeflateEncoder::new(&mut out, level);
    encoder.write_all(data)?;
    encoder.finish()?;
    Ok(out)
}

/// Write one source dictionary into a caller-owned staging tree. Use ordinal
/// filenames so duplicate or unsafe internal names cannot overwrite an entry.
pub(crate) fn export_dictionary(
    source: &Path,
    destination: &Path,
    dds: bool,
) -> Result<Vec<String>> {
    crate::progress::checkpoint()?;
    let (mut file, header) = read_resource(source)?;
    let entries = dictionary_entries(&file, &header, source)?;
    let names = TextureEditor::entry_names(&file, &entries)?;
    if entries.is_empty() {
        ensure!(is_ydd(source), "Empty texture dictionary");
        return Ok(names);
    }
    let boundaries = if dds {
        // DDS permits truncated mip chains. Only the next distinct offset limits reads.
        let b = file.buffers();
        let pixels = entries
            .iter()
            .map(|&d| b.ptr(d + 112))
            .collect::<Result<Vec<_>>>()?;
        let mut sorted = pixels.clone();
        sorted.sort_unstable();
        pixels
            .iter()
            .map(|start| {
                sorted
                    .get(sorted.partition_point(|p| p <= start))
                    .copied()
                    .unwrap_or(file.0.len())
            })
            .collect()
    } else {
        ValidatedLayout::new(&file, &entries)?.boundaries
    };
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::create_dir(destination)?;
    for (index, &descriptor) in entries.iter().enumerate() {
        crate::progress::checkpoint()?;
        let entry = || format!("Texture entry {}", index + 1);
        if dds {
            dds::export_bounded(
                &file,
                boundaries[index],
                descriptor,
                &destination.join(format!("{index:03}.dds")),
            )
            .with_context(entry)?;
        } else {
            // Move the already inflated resource between entries. Only one
            // decoded image is live, with no editing layers or image clones.
            let editor = TextureEditor::from_resource_with_boundary(
                source.to_owned(),
                header,
                file,
                &entries,
                index,
                boundaries[index],
            )
            .with_context(entry)?;
            editor
                .original
                .save(destination.join(format!("{index:03}.png")))
                .with_context(entry)?;
            file = editor.file;
        }
    }
    Ok(names)
}

impl TextureEditor {
    #[cfg(test)]
    fn for_test(source: impl Into<PathBuf>, original: RgbaImage) -> Self {
        Self {
            source: source.into(),
            header: [0; 16],
            file: Resource(vec![], 0),
            descriptor: 0,
            pixels: 0,
            stride: 0,
            format: None,
            code: 32,
            levels: 1,
            original,
            layers: vec![],
            undo_stack: vec![],
            redo_stack: vec![],
            stroke_cache: None,
        }
    }

    pub fn entries(path: &Path) -> Result<Vec<String>> {
        let (file, header) = read_resource(path)?;
        Self::entry_names(&file, &dictionary_entries(&file, &header, path)?)
    }

    /// Inspect descriptors without loading the graphics pages or decoding pixels.
    pub(crate) fn entry_page(
        path: &Path,
        offset: usize,
        limit: usize,
    ) -> Result<(usize, Vec<TextureEntry>)> {
        let (file, header) = Resource::system_pages(path)?;
        let entries = dictionary_entries(&file, &header, path)?;
        let page = entries
            .iter()
            .enumerate()
            .skip(offset)
            .take(limit)
            .map(|(index, &d)| TextureEntry::read(&file, index, d))
            .collect::<Result<_>>()?;
        Ok((entries.len(), page))
    }

    pub(crate) fn entry_info(&self, index: usize) -> Result<TextureEntry> {
        TextureEntry::read(&self.file, index, self.descriptor)
    }

    pub(crate) fn select_image(
        path: &Path,
        select: impl FnOnce(&[String]) -> Result<usize>,
    ) -> Result<(usize, RgbaImage)> {
        let source = path.canonicalize()?;
        let (file, header) = read_resource(&source)?;
        let entries = dictionary_entries(&file, &header, path)?;
        let index = select(&Self::entry_names(&file, &entries)?)?;
        let editor = Self::from_resource(source, header, file, &entries, index)?;
        Ok((index, editor.original))
    }

    fn entry_names(file: &Resource, entries: &[usize]) -> Result<Vec<String>> {
        entries
            .iter()
            .enumerate()
            .map(|(index, &d)| Self::entry_name(file, index, d))
            .collect()
    }

    fn entry_name(file: &Resource, index: usize, descriptor: usize) -> Result<String> {
        let b = file.buffers();
        ensure!(descriptor + 120 <= file.1, "Invalid texture descriptor");
        let fallback = || format!("Texture {}", index + 1);
        if b.read::<8>(descriptor + 40)? == [0; 8] {
            return Ok(fallback());
        }
        let name = b.ptr(descriptor + 40)?;
        let name = b.0.get(name..file.1).context("Invalid texture name pointer")?;
        let end = name
            .iter()
            .position(|&byte| byte == 0)
            .context("Unterminated texture name")?;
        Ok(if end == 0 {
            fallback()
        } else {
            String::from_utf8_lossy(&name[..end]).into_owned()
        })
    }

    pub fn open(path: &Path) -> Result<Self> {
        Self::open_entry(path, 0)
    }

    pub fn open_entry(path: &Path, index: usize) -> Result<Self> {
        let source = path.canonicalize()?;
        let (file, header) = read_resource(&source)?;
        let entries = dictionary_entries(&file, &header, path)?;
        Self::from_resource(source, header, file, &entries, index)
    }

    fn from_resource_with_boundary(
        source: PathBuf,
        header: [u8; 16],
        file: Resource,
        entries: &[usize],
        index: usize,
        boundary: usize,
    ) -> Result<Self> {
        let descriptor = *entries.get(index).context("Texture entry does not exist")?;
        let (pixels, layout, original) = Self::decode_entry(&file, descriptor, boundary)?;
        Ok(Self {
            source,
            header,
            file,
            descriptor,
            pixels,
            stride: layout.stride,
            format: layout.format,
            code: layout.code,
            levels: layout.levels,
            original,
            layers: vec![],
            undo_stack: vec![],
            redo_stack: vec![],
            stroke_cache: None,
        })
    }

    fn decode_entry(
        file: &Resource,
        descriptor: usize,
        boundary: usize,
    ) -> Result<(usize, TextureLayout, RgbaImage)> {
        let b = file.buffers();
        let pixels = b.ptr(descriptor + 112)?;
        let layout = texture_layout(&b, descriptor, pixels, boundary)?;
        let TextureLayout {
            w,
            h,
            code,
            format,
            stride,
            ..
        } = layout;
        if format.is_none() {
            ensure!(stride >= w * raw_size(code), "Invalid texture row pitch");
        }
        let mut original = RgbaImage::new(w as u32, h as u32);
        if let Some(f) = format {
            f.decompress(
                &file.0[pixels..pixels + f.compressed_size(w, h)],
                w,
                h,
                &mut original,
            )?;
        } else {
            decode_rows(
                code,
                w,
                stride,
                &file.0[pixels..pixels + stride * h],
                &mut original,
            );
        }
        Ok((pixels, layout, original))
    }

    fn from_resource(
        source: PathBuf,
        header: [u8; 16],
        file: Resource,
        entries: &[usize],
        index: usize,
    ) -> Result<Self> {
        let boundary = Self::entry_boundary(&file, entries, index)?;
        Self::from_resource_with_boundary(source, header, file, entries, index, boundary)
    }

    fn entry_boundary(file: &Resource, entries: &[usize], index: usize) -> Result<usize> {
        let b = file.buffers();
        ensure!(!entries.is_empty(), "Empty texture dictionary");
        let descriptor = *entries.get(index).context("Texture entry does not exist")?;
        ensure!(descriptor + 120 <= file.1, "Invalid texture descriptor");
        let pixels = b.ptr(descriptor + 112)?;
        ensure!(pixels >= file.1, "Invalid texture pages");
        let mut boundary = usize::MAX;
        for (other_index, &other) in entries.iter().enumerate() {
            if other_index == index {
                continue;
            }
            ensure!(other + 120 <= file.1, "Invalid texture descriptor");
            ensure!(
                descriptor + 120 <= other || other + 120 <= descriptor,
                "Shared texture descriptor"
            );
            let at = b.ptr(other + 112)?;
            ensure!(at >= file.1, "Invalid texture pages");
            ensure!(pixels != at, "Shared pixel storage");
            if at > pixels {
                boundary = boundary.min(at);
            } else {
                texture_layout(&b, other, at, pixels)?;
            }
        }
        Ok(boundary)
    }

    pub fn original(&self) -> RgbaImage {
        self.original.clone()
    }
    pub fn image(&self) -> RgbaImage {
        self.composite_layers(&self.layers, None).0
    }

    pub(crate) fn try_image(&self) -> Result<RgbaImage> {
        let cancel = crate::progress::Cancellation::current();
        let (image, _) = self.composite_layers(&self.layers, cancel.as_ref());
        // A cancelled stroke may have left a partial composite. Never expose it.
        crate::progress::checkpoint()?;
        Ok(image)
    }

    /// Incrementally composites the active stroke onto the cached pre-stroke
    /// image so continuous brush drags do O(brush_area) work per new segment.
    /// The flag tells the preview to refresh alpha-dependent cutout bounds.
    pub fn live_image(&mut self) -> (RgbaImage, bool) {
        let Some(last_idx) = self.layers.len().checked_sub(1) else {
            self.stroke_cache = None;
            return (self.original.clone(), true);
        };
        let last = &self.layers[last_idx];
        let Layer::Stroke(ref points, radius, color_opt) = last.operation else {
            self.stroke_cache = None;
            return (self.image(), true);
        };
        if !last.visible || last.opacity == 0 {
            self.stroke_cache = None;
            return (self.image(), true);
        }
        let color = match color_opt {
            Some(mut c) => {
                c[3] = ((u16::from(c[3]) * u16::from(last.opacity) + 127) / 255) as u8;
                c
            }
            None => [0, 0, 0, last.opacity],
        };
        let reuse = self
            .stroke_cache
            .as_ref()
            .is_some_and(|c| c.layer_index == last_idx && points.len() >= c.points_drawn);
        if !reuse {
            let (composite, base) = self.composite_layers(&self.layers[..last_idx], None);
            let (w, h) = composite.dimensions();
            let covered = (color[3] < 255).then(|| vec![0; (w as usize * h as usize).div_ceil(64)]);
            self.stroke_cache = Some(StrokeCache {
                layer_index: last_idx,
                points_drawn: 0,
                composite,
                resized_base: if color_opt.is_none() { base } else { None },
                covered,
            });
        }
        let cache = self.stroke_cache.as_mut().unwrap();
        let mut alpha_changed = false;
        if cache.points_drawn < points.len() {
            alpha_changed = draw_stroke_segment(
                &mut cache.composite,
                points,
                cache.points_drawn,
                radius,
                color,
                color_opt
                    .is_none()
                    .then_some(cache.resized_base.as_ref().unwrap_or(&self.original)),
                &mut cache.covered,
                None,
            );
            cache.points_drawn = points.len();
        }
        (cache.composite.clone(), alpha_changed)
    }

    fn composite_layers(
        &self,
        layers: &[TextureLayer],
        cancel: Option<&crate::progress::Cancellation>,
    ) -> (RgbaImage, Option<RgbaImage>) {
        use std::borrow::Cow;
        // A reduction or opaque replacement can consume a borrowed source.
        // Materialize a writable copy only when a layer actually edits pixels.
        let mut img = Cow::Borrowed(&self.original);
        // Restore strokes can borrow the original until a visible reduction changes its size.
        let mut base = None;
        let restoring = self
            .layers
            .iter()
            .any(|l| l.visible && matches!(l.operation, Layer::Stroke(_, _, None)));
        for layer in layers
            .iter()
            .filter(|layer| layer.visible && layer.opacity > 0)
        {
            if cancel.is_some_and(|c| c.is_cancelled()) {
                break;
            }
            match layer.operation {
                Layer::Replacement(ref replacement) => {
                    let replacement = if replacement.dimensions() == img.dimensions() {
                        std::borrow::Cow::Borrowed(replacement.as_ref())
                    } else {
                        std::borrow::Cow::Owned(resize(
                            replacement.as_ref(),
                            img.width(),
                            img.height(),
                            Triangle,
                        ))
                    };
                    if layer.opacity == 255 {
                        img = replacement;
                    } else {
                        let opacity = u16::from(layer.opacity);
                        for (pixel, replacement) in
                            img.to_mut().pixels_mut().zip(replacement.pixels())
                        {
                            for (original, edited) in pixel.0.iter_mut().zip(replacement.0) {
                                *original = ((u16::from(*original) * (255 - opacity)
                                    + u16::from(edited) * opacity
                                    + 127)
                                    / 255) as u8;
                            }
                        }
                    }
                }
                Layer::Half => {
                    if restoring {
                        base = Some(resize(
                            base.as_ref().unwrap_or(&self.original),
                            (img.width() / 2).max(1),
                            (img.height() / 2).max(1),
                            Triangle,
                        ));
                    }
                    img = Cow::Owned(resize(
                        img.as_ref(),
                        (img.width() / 2).max(1),
                        (img.height() / 2).max(1),
                        Triangle,
                    ))
                }
                Layer::Stroke(ref points, radius, Some(mut color)) => {
                    color[3] = ((u16::from(color[3]) * u16::from(layer.opacity) + 127) / 255) as u8;
                    draw_stroke(img.to_mut(), points, radius, color, None, cancel);
                }
                Layer::Stroke(ref points, radius, None) => {
                    draw_stroke(
                        img.to_mut(),
                        points,
                        radius,
                        [0, 0, 0, layer.opacity],
                        Some(base.as_ref().unwrap_or(&self.original)),
                        cancel,
                    );
                }
            }
        }
        (img.into_owned(), base)
    }

    pub fn layers(&self) -> &[TextureLayer] {
        &self.layers
    }

    fn record_edit(&mut self) {
        self.stroke_cache = None;
        // Pixel buffers are shared across history. Bound snapshots of layer metadata.
        const HISTORY_LIMIT: usize = 64;
        if self.undo_stack.len() == HISTORY_LIMIT {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.layers.clone());
        self.redo_stack.clear();
    }

    fn add_layer(&mut self, name: &str, operation: Layer, external_path: Option<PathBuf>) {
        self.record_edit();
        self.layers.push(TextureLayer {
            name: name.to_owned(),
            visible: true,
            opacity: 255,
            operation,
            external_path,
        });
    }

    pub fn set_layer_name(&mut self, index: usize, name: String) -> bool {
        self.set_layer(index, Some(name), None, None)
    }

    pub fn set_layer_visible(&mut self, index: usize, visible: bool) -> bool {
        self.set_layer(index, None, Some(visible), None)
    }

    pub fn set_layer_opacity(&mut self, index: usize, opacity: u8) -> bool {
        self.set_layer(index, None, None, Some(opacity))
    }

    pub(crate) fn set_layer(
        &mut self,
        index: usize,
        name: Option<String>,
        visible: Option<bool>,
        opacity: Option<u8>,
    ) -> bool {
        let Some(layer) = self.layers.get(index) else {
            return false;
        };
        if (opacity.is_some() && !layer.supports_opacity())
            || (name.as_ref().is_none_or(|n| n == &layer.name)
                && visible.is_none_or(|v| v == layer.visible)
                && opacity.is_none_or(|v| v == layer.opacity))
        {
            return false;
        }
        self.record_edit();
        let layer = &mut self.layers[index];
        if let Some(name) = name {
            layer.name = name;
        }
        layer.visible = visible.unwrap_or(layer.visible);
        layer.opacity = opacity.unwrap_or(layer.opacity);
        true
    }

    pub fn move_layer(&mut self, from: usize, to: usize) -> bool {
        if from == to || from >= self.layers.len() || to >= self.layers.len() {
            return false;
        }
        self.record_edit();
        let layer = self.layers.remove(from);
        self.layers.insert(to, layer);
        true
    }

    pub fn remove_layer(&mut self, index: usize) -> bool {
        if index >= self.layers.len() {
            return false;
        }
        self.record_edit();
        self.layers.remove(index);
        true
    }

    pub fn paint(&mut self, uv: [f32; 2], radius: u32, color: [u8; 4]) {
        if uv.iter().all(|value| value.is_finite()) {
            self.add_layer(
                "Brush stroke",
                Layer::Stroke(Arc::new(vec![uv]), radius.min(4096), Some(color)),
                None,
            );
        }
    }

    pub fn restore(&mut self, uv: [f32; 2], radius: u32) {
        if uv.iter().all(|value| value.is_finite()) {
            self.add_layer(
                "Restore original",
                Layer::Stroke(Arc::new(vec![uv]), radius.min(4096), None),
                None,
            );
        }
    }

    pub fn extend_stroke(&mut self, uv: [f32; 2]) -> bool {
        if !uv.iter().all(|value| value.is_finite()) {
            return false;
        }
        self.append_stroke_point(uv)
    }

    pub fn break_stroke(&mut self) {
        self.append_stroke_point([f32::INFINITY; 2]);
    }

    fn append_stroke_point(&mut self, uv: [f32; 2]) -> bool {
        if !self.redo_stack.is_empty() {
            return false;
        }
        let Some(layer) = self.layers.last_mut().filter(|layer| layer.visible) else {
            return false;
        };
        let Layer::Stroke(points, ..) = &mut layer.operation else {
            return false;
        };
        const MAX_POINTS: usize = 4096;
        if points.len() == MAX_POINTS || points.last() == Some(&uv) {
            return false;
        }
        Arc::make_mut(points).push(uv);
        true
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some(previous) = self.undo_stack.pop() {
            self.stroke_cache = None;
            self.redo_stack
                .push(std::mem::replace(&mut self.layers, previous));
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.redo_stack.pop() {
            self.stroke_cache = None;
            self.undo_stack
                .push(std::mem::replace(&mut self.layers, next));
        }
    }
    fn reductions(&self) -> u8 {
        self.layers
            .iter()
            .filter(|l| l.visible && matches!(l.operation, Layer::Half))
            .count() as u8
    }
    pub(crate) fn dimensions(&self) -> (u32, u32) {
        let n = self.reductions();
        (
            (self.original.width() >> n).max(1),
            (self.original.height() >> n).max(1),
        )
    }
    pub fn optimize(&mut self) -> bool {
        // Hidden reductions can be turned back on in any order.
        let count = self
            .layers
            .iter()
            .filter(|l| matches!(l.operation, Layer::Half))
            .count();
        let w = self.original.width() >> count;
        let h = self.original.height() >> count;
        if w < 8 || h < 8 || !w.is_multiple_of(8) || !h.is_multiple_of(8) {
            return false;
        }
        self.add_layer("Half resolution", Layer::Half, None);
        true
    }
    pub fn channel_hint(&self) -> Option<&'static str> {
        match self.format {
            None if self.code == 25 => Some("ARGB1555 stores one bit of alpha."),
            None if self.code == 28 => Some("A8 stores alpha only. White shows the mask."),
            None if self.code == 50 => Some("L8 stores luminance only."),
            Some(Format::Legacy(Bc::Bc4)) => Some("BC4 saves red only, shown as greyscale."),
            Some(Format::Legacy(Bc::Bc5)) => Some("BC5 saves red and green only."),
            _ => None,
        }
    }
    pub fn summary(&self) -> String {
        let describe = |w: u32, h: u32, n: u8| {
            let size: usize = (0..n)
                .map(|i| bytes(self.format, self.code, (w >> i).max(1), (h >> i).max(1)))
                .sum();
            format!("{w}×{h} ({size} B)")
        };
        let (w, h) = self.dimensions();
        format!(
            "{} → {} · {} layer{}",
            describe(self.original.width(), self.original.height(), self.levels),
            describe(w, h, self.levels.saturating_sub(self.reductions()).max(1)),
            self.layers.len(),
            if self.layers.len() == 1 { "" } else { "s" }
        )
    }
    fn read_png(path: &Path, (w, h): (u32, u32)) -> Result<RgbaImage> {
        let mut reader = image::ImageReader::with_format(
            std::io::BufReader::new(std::fs::File::open(path)?),
            image::ImageFormat::Png,
        );
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(w);
        limits.max_image_height = Some(h);
        reader.limits(limits);
        let img = reader
            .decode()
            .with_context(|| format!("Choose a valid {w}×{h} PNG to match this layer."))?
            .into_rgba8();
        ensure!(
            img.dimensions() == (w, h),
            "Expected a {w}×{h} PNG. Found {}×{}.",
            img.width(),
            img.height()
        );
        Ok(img)
    }

    #[cfg(test)]
    pub fn replace_png(&mut self, path: &Path) -> Result<()> {
        let img = Self::read_png(path, self.dimensions())?;
        self.add_layer("PNG replacement", Layer::Replacement(Arc::new(img)), None);
        Ok(())
    }

    pub fn import_variation(
        template: &Path,
        entry: usize,
        source: &Path,
        output: &Path,
    ) -> Result<()> {
        let editor = Self::open_entry(template, entry)?;
        let (width, height) = editor.dimensions();
        let pixels = Self::variation_pixels(source)?;
        ensure!(
            pixels.dimensions() == (width, height),
            "Expected {width}×{height} to match the selected texture. Found {}×{}.",
            pixels.width(),
            pixels.height()
        );
        editor.save_variation(pixels, output)
    }

    pub(crate) fn import_reviewed(
        template: &Path,
        entry: usize,
        source: &Path,
        output: &Path,
        expected: ((u32, u32), (u32, u32)),
    ) -> Result<()> {
        let editor = Self::open_entry(template, entry)?;
        let target = editor.dimensions();
        let pixels = Self::variation_pixels(source)?;
        ensure!(
            (pixels.dimensions(), target) == expected,
            "Image or template dimensions changed. Review the import again."
        );
        let pixels = if pixels.dimensions() == target {
            pixels
        } else {
            encode::diffuse_mip(&pixels, target.0, target.1)
        };
        editor.save_variation(pixels, output)
    }

    fn save_variation(mut self, pixels: RgbaImage, output: &Path) -> Result<()> {
        self.add_layer(
            "Imported variation",
            Layer::Replacement(Arc::new(pixels)),
            None,
        );
        self.save(output)
    }

    fn variation_reader(source: &Path) -> Result<image::ImageReader<std::io::BufReader<fs::File>>> {
        let mut reader = image::ImageReader::open(source)?.with_guessed_format()?;
        ensure!(
            matches!(
                reader.format(),
                Some(image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::Dds)
            ),
            "Choose a PNG, JPEG or DDS image."
        );
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        reader.limits(limits);
        Ok(reader)
    }

    pub(crate) fn variation_size(source: &Path) -> Result<(u32, u32)> {
        let reader = Self::variation_reader(source)?;
        let (w, h) = if reader.format() == Some(image::ImageFormat::Dds) {
            // The built-in DDS decoder rejects some supported Legacy and BC7
            // surfaces. Their top-level dimensions share the standard header.
            let mut header = [0; 128];
            reader.into_inner().read_exact(&mut header)?;
            let field = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().unwrap());
            ensure!(
                &header[..4] == b"DDS " && field(4) == 124 && field(76) == 32,
                "Invalid DDS header"
            );
            ensure!(field(112) == 0 && field(24) <= 1, "Choose a 2D DDS image");
            (field(16), field(12))
        } else {
            reader.into_dimensions()?
        };
        ensure!(
            (1..=8192).contains(&w) && (1..=8192).contains(&h),
            "Image dimensions must be between 1 and 8192 pixels."
        );
        Ok((w, h))
    }

    pub(crate) fn variation_pixels(source: &Path) -> Result<RgbaImage> {
        let reader = Self::variation_reader(source)?;
        if reader.format() == Some(image::ImageFormat::Dds)
            && let Some(img) = dds::raw_surface(source)?
        {
            return Ok(img);
        }
        Ok(reader.decode()?.into_rgba8())
    }

    fn linked_format(path: &Path) -> Result<image::ImageFormat> {
        let format = image::ImageFormat::from_path(path)?;
        ensure!(
            matches!(
                format,
                image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::Dds
            ),
            "Choose a PNG, JPEG or DDS file."
        );
        let mut signature = [0; 8];
        fs::File::open(path)?
            .read_exact(&mut signature)
            .context("Incomplete image. Finish saving the file, then try again.")?;
        ensure!(
            image::guess_format(&signature).ok() == Some(format),
            "Image contents do not match the filename. Choose a valid PNG, JPEG or DDS."
        );
        Ok(format)
    }
    fn read_linked(path: &Path, size: (u32, u32)) -> Result<RgbaImage> {
        if Self::linked_format(path)? == image::ImageFormat::Png {
            return Self::read_png(path, size);
        }
        let image = replacement::decode(path)?;
        ensure!(
            image.dimensions() == size,
            "Expected {}×{} pixels. Found {}×{}.",
            size.0,
            size.1,
            image.width(),
            image.height()
        );
        Ok(image)
    }
    pub fn reload_external_png(&mut self, path: &Path) -> Result<()> {
        let path = path.canonicalize()?;
        ensure!(
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("png")),
            "Choose a PNG file."
        );
        self.reload_external_image(&path)
    }
    pub fn reload_external_image(&mut self, path: &Path) -> Result<()> {
        let path = path.canonicalize()?;
        let existing = self
            .layers
            .iter()
            .position(|layer| layer.external_path.as_ref() == Some(&path));
        if let Some(index) = existing {
            let Layer::Replacement(previous) = &self.layers[index].operation else {
                unreachable!("external layers contain a replacement image");
            };
            let img = Self::read_linked(&path, previous.dimensions())?;
            if img != **previous {
                self.record_edit();
                self.layers[index].operation = Layer::Replacement(Arc::new(img));
            }
        } else {
            let img = Self::read_linked(&path, self.dimensions())?;
            self.add_layer(
                match image::ImageFormat::from_path(&path)? {
                    image::ImageFormat::Dds => "External DDS",
                    image::ImageFormat::Jpeg => "External JPEG",
                    _ => "External PNG",
                },
                Layer::Replacement(Arc::new(img)),
                Some(path),
            );
        }
        Ok(())
    }
    /// Exports the saved source pixels and mip levels without applying editor layers.
    pub fn export_dds(&self, path: &Path) -> Result<DdsExport> {
        self.check_export_path(path)?;
        let entries = dictionary_entries(&self.file, &self.header, &self.source)?;
        dds::export(&self.file, &entries, self.descriptor, path)
    }

    /// Exports an entry directly from a Legacy YTD or YDD.
    pub fn export_entry_dds(source: &Path, index: usize, output: &Path) -> Result<DdsExport> {
        let (file, header) = read_resource(source)?;
        let entries = dictionary_entries(&file, &header, source)?;
        let descriptor = *entries.get(index).context("Texture entry does not exist")?;
        dds::export(&file, &entries, descriptor, output)
    }

    pub fn export_png(&self, path: &Path) -> Result<()> {
        ensure!(
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("png")),
            "Choose a PNG path"
        );
        self.check_export_path(path)?;
        let mut out = tempfile::NamedTempFile::new_in(
            path.parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new(".")),
        )?;
        if self.layers.is_empty() {
            self.original.write_to(&mut out, image::ImageFormat::Png)?;
        } else {
            self.try_image()?.write_to(&mut out, image::ImageFormat::Png)?;
        }
        out.persist(path)?;
        Ok(())
    }
    pub(crate) fn source_stem(&self) -> std::borrow::Cow<'_, str> {
        self.source.file_stem().unwrap_or_default().to_string_lossy()
    }

    pub fn is_embedded(&self) -> bool {
        is_ydd(&self.source)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        ensure!(
            path.canonicalize().ok().as_ref() != Some(&self.source),
            "Save to a copy to preserve the original"
        );
        if self.is_embedded() {
            ensure!(is_ydd(path), "Choose a new .ydd file");
        } else {
            ensure!(
                path.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("ytd")),
                "Choose a new .ytd file"
            );
        }
        let mut data = std::borrow::Cow::Borrowed(&self.file.0);
        if self.layers.iter().any(|l| l.visible && l.opacity > 0) {
            self.apply_edits(data.to_mut())?;
        }
        write_resource_file(path, &self.header, &data)?.persist_noclobber(path)?;
        Ok(())
    }

    // A raw Legacy surface can reserve more bytes per scanline than
    // its pixels occupy. Each mip halves that pitch down to its packed width.
    fn mip_bytes(&self, w: u32, h: u32, level: u8) -> usize {
        if self.format.is_some() {
            return bytes(self.format, self.code, w, h);
        }
        let pitch = raw_pitch(
            self.original.width() as usize,
            self.stride,
            self.code,
            level,
        );
        pitch * h as usize
    }
    fn storage_bytes(&self) -> usize {
        (0..self.levels)
            .map(|i| {
                self.mip_bytes(
                    (self.original.width() >> i).max(1),
                    (self.original.height() >> i).max(1),
                    i,
                )
            })
            .sum()
    }
    fn apply_edits(&self, data: &mut [u8]) -> Result<()> {
        let boundary = self.pixels + self.storage_bytes();
        if self
            .layers
            .iter()
            .any(|layer| layer.visible && layer.opacity > 0)
        {
            let mut img = self.try_image()?;
            if img == self.original {
                return Ok(());
            }
            let t = self.descriptor;
            let (w, h) = img.dimensions();
            let n = if self.reductions() > 0 {
                data[t + 93].saturating_sub(self.reductions()).max(1)
            } else {
                self.levels
            };
            data[t + 93] = n;
            if self.reductions() > 0 {
                data[t + 80..t + 82].copy_from_slice(&(w as u16).to_le_bytes());
                data[t + 82..t + 84].copy_from_slice(&(h as u16).to_le_bytes());
                let stride = if self.format.is_some() {
                    u16::from_le_bytes([data[t + 86], data[t + 87]]) >> self.reductions()
                } else {
                    (w as usize * raw_size(self.code)) as u16
                };
                data[t + 86..t + 88].copy_from_slice(&stride.to_le_bytes());
            }
            let mut at = self.pixels;
            for i in 0..n {
                let (w, h) = img.dimensions();
                let len = if self.reductions() == 0 {
                    self.mip_bytes(w, h, i)
                } else {
                    bytes(self.format, self.code, w, h)
                };
                let end = at + len;
                ensure!(
                    end <= boundary,
                    "Resized mipmaps would overlap the next texture"
                );
                if let Some(f) = self.format {
                    f.compress(&img, w as usize, h as usize, &mut data[at..end])?;
                } else {
                    encode_rows(self.code, &img, &mut data[at..end]);
                }
                at = end;
                if i + 1 < n {
                    img = resize(&img, (w / 2).max(1), (h / 2).max(1), Triangle);
                }
            }
            // Preserve page boundaries and unrelated textures.
            data[at..boundary].fill(0);
        }
        Ok(())
    }
}

#[test]
fn cancelled_strokes_do_not_return_partial_images() {
    let cancel = crate::progress::Cancellation::default();
    cancel.cancel();
    let mut img = RgbaImage::new(64, 64);
    let points = [[0.25, 0.5], [0.75, 0.5]];
    draw_stroke(&mut img, &points, 4096, [255; 4], None, Some(&cancel));
    assert!(img.pixels().all(|pixel| pixel.0 == [0; 4]));
    let mut editor = TextureEditor::for_test("original.ytd", img);
    editor.paint(points[0], 4096, [255; 4]);
    assert!(crate::progress::with_cancellation(Some(cancel), || editor.try_image()).is_err());
    assert_eq!(editor.image()[(0, 0)].0, [255; 4]);
}

#[test]
fn translucent_stroke_covers_each_pixel_once_across_word_boundaries() {
    let mut img = RgbaImage::new(65, 1);
    let points = [[0.95, 0.0], [0.99, 0.0], [0.95, 0.0]];
    draw_stroke(&mut img, &points, 5, [255, 0, 0, 127], None, None);
    assert_eq!(img[(63, 0)][3], 127);
    assert_eq!(img[(64, 0)][3], 127);
}

fn draw_stroke(
    img: &mut RgbaImage,
    points: &[[f32; 2]],
    radius: u32,
    color: [u8; 4],
    base: Option<&RgbaImage>,
    cancel: Option<&crate::progress::Cancellation>,
) {
    let (w, h) = img.dimensions();
    let mut covered = (points.len() > 1 && color[3] < 255)
        .then(|| vec![0; (w as usize * h as usize).div_ceil(64)]);
    draw_stroke_segment(img, points, 0, radius, color, base, &mut covered, cancel);
}

fn draw_stroke_segment(
    img: &mut RgbaImage,
    points: &[[f32; 2]],
    start_index: usize,
    radius: u32,
    color: [u8; 4],
    base: Option<&RgbaImage>,
    covered: &mut Option<Vec<u64>>,
    cancel: Option<&crate::progress::Cancellation>,
) -> bool {
    if color[3] == 0 || start_index >= points.len() {
        return false;
    }

    let (w, h) = img.dimensions();
    let pixel_coord = |[u, v]: [f32; 2]| {
        [
            (u.rem_euclid(1.) * w as f32) as i64 % i64::from(w),
            (v.rem_euclid(1.) * h as f32) as i64 % i64::from(h),
        ]
    };
    let radius = i64::from(radius);
    let mut alpha_changed = false;
    let mut dab = |[x, y]: [i64; 2]| {
        for j in (y - radius).max(0)..=(y + radius).min(i64::from(h) - 1) {
            if j % 64 == 0 && cancel.is_some_and(|c| c.is_cancelled()) {
                return;
            }
            let span = ((radius * radius - (j - y).pow(2)) as f64).sqrt() as i64;
            for i in (x - span).max(0)..=(x + span).min(i64::from(w) - 1) {
                if let Some(covered) = covered.as_mut() {
                    let index = j as usize * w as usize + i as usize;
                    let word = &mut covered[index / 64];
                    let mask = 1u64 << (index % 64);
                    if *word & mask != 0 {
                        continue;
                    }
                    *word |= mask;
                }
                let pixel = img.get_pixel_mut(i as u32, j as u32);
                let previous_alpha = pixel[3];
                if let Some(base) = base {
                    let opacity = u16::from(color[3]);
                    for (out, original) in pixel.0.iter_mut().zip(base[(i as u32, j as u32)].0) {
                        *out = ((u16::from(*out) * (255 - opacity)
                            + u16::from(original) * opacity
                            + 127)
                            / 255) as u8;
                    }
                } else {
                    pixel.blend(&Rgba(color));
                    if previous_alpha == 255 {
                        pixel[3] = 255;
                    }
                }
                alpha_changed |= pixel[3] != previous_alpha;
            }
        }
    };
    let mut previous: Option<[f32; 2]> = start_index
        .checked_sub(1)
        .and_then(|i| points.get(i).copied())
        .filter(|p| p[0].is_finite());
    for &point in &points[start_index..] {
        if cancel.is_some_and(|c| c.is_cancelled()) {
            break;
        }
        if !point[0].is_finite() {
            previous = None;
            continue;
        }
        let current = pixel_coord(point);
        if let Some(prior) = previous.filter(|prior| {
            prior
                .iter()
                .zip(point)
                .all(|(&from, to)| from.floor() == to.floor() && (from - to).abs() <= 0.5)
        }) {
            let [x, y] = pixel_coord(prior);
            let [dx, dy] = [current[0] - x, current[1] - y];
            let distance = dx.abs().max(dy.abs());
            let steps = (distance + (radius / 2).max(1) - 1) / (radius / 2).max(1);
            for step in 1..=steps {
                dab([x + dx * step / steps, y + dy * step / steps]);
            }
        } else {
            dab(current);
        }
        previous = Some(point);
    }
    alpha_changed
}

pub(crate) fn raw_pitch(w: usize, stride: usize, code: u8, level: u8) -> usize {
    let step = raw_size(code);
    let packed = (w >> level).max(1) * step;
    if stride > w * step {
        (stride >> level).max(packed)
    } else {
        packed
    }
}

pub(crate) fn raw_size(code: u8) -> usize {
    match code {
        25 => 2,
        28 | 50 => 1,
        _ => 4,
    }
}

// Use white for the missing colour channels of an alpha mask, and opaque
// grey for luminance. The viewer and editor must agree at every mip level.
pub(crate) fn decode_rows(code: u8, width: usize, pitch: usize, src: &[u8], rgba: &mut [u8]) {
    let size = raw_size(code);
    for (row, out) in src.chunks(pitch).zip(rgba.chunks_exact_mut(width * 4)) {
        for (p, d) in row.chunks_exact(size).zip(out.as_chunks_mut::<4>().0) {
            *d = match code {
                25 => {
                    let bits = u16::from_le_bytes([p[0], p[1]]);
                    let expand = |v: u16| {
                        let n = (v & 31) as u8;
                        (n << 3) | (n >> 2)
                    };
                    [
                        expand(bits >> 10),
                        expand(bits >> 5),
                        expand(bits),
                        if bits & 0x8000 != 0 { 255 } else { 0 },
                    ]
                }
                28 => [255, 255, 255, p[0]],
                50 => [p[0], p[0], p[0], 255],
                32 => [p[0], p[1], p[2], p[3]],
                _ => [p[2], p[1], p[0], if code == 22 { 255 } else { p[3] }],
            }
        }
    }
}

fn encode_rows(code: u8, img: &RgbaImage, dst: &mut [u8]) {
    let pitch = dst.len() / img.height() as usize;
    for (row, out) in img.rows().zip(dst.chunks_exact_mut(pitch)) {
        for (p, d) in row.zip(out.chunks_exact_mut(raw_size(code))) {
            let [r, g, b, a] = p.0;
            match code {
                25 => {
                    let word = ((a as u16 >> 7) << 15)
                        | ((r as u16 >> 3) << 10)
                        | ((g as u16 >> 3) << 5)
                        | (b as u16 >> 3);
                    d.copy_from_slice(&word.to_le_bytes());
                }
                28 => d[0] = a,
                50 => d[0] = ((77 * r as u16 + 150 * g as u16 + 29 * b as u16 + 128) >> 8) as u8,
                32 => d.copy_from_slice(&p.0),
                _ => d.copy_from_slice(&[b, g, r, if code == 22 { 255 } else { a }]),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variation_size_reads_png_jpeg_and_custom_dds_headers() -> Result<()> {
        let dir = tempfile::tempdir()?;
        for ext in ["png", "jpg"] {
            let source = dir.path().join(format!("image.{ext}"));
            image::RgbImage::new(13, 7).save(&source)?;
            assert_eq!(TextureEditor::variation_size(&source)?, (13, 7));
        }
        let template = dir.path().join("bc7.ytd");
        dictionary_fixture(&template, false, *b"BC7 ", 8, 96)?;
        let dds = template.with_extension("dds");
        TextureEditor::export_entry_dds(&template, 0, &dds)?;
        assert_eq!(TextureEditor::variation_size(&dds)?, (8, 8));
        let mut header = fs::read(&dds)?;
        header.truncate(148);
        header[16..20].copy_from_slice(&16u32.to_le_bytes());
        fs::write(&dds, &header)?;
        assert_eq!(TextureEditor::variation_size(&dds)?, (16, 8));
        assert!(TextureEditor::variation_pixels(&dds).is_err());
        header[16..20].copy_from_slice(&8193u32.to_le_bytes());
        fs::write(&dds, &header)?;
        assert!(TextureEditor::variation_size(&dds).is_err());
        Ok(())
    }

    #[test]
    fn reviewed_variation_checks_both_sizes_and_filters_transparent_edges() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let template = dir.path().join("multi.ytd");
        dictionary_fixture(&template, false, 21u32.to_le_bytes(), 36, 400)?;
        let before = fs::read(&template)?;
        let source = dir.path().join("colour.png");
        let output = dir.path().join("result.ytd");
        RgbaImage::from_fn(16, 8, |x, _| {
            if x % 2 == 0 { Rgba([255, 0, 0, 255]) } else { Rgba([0, 0, 255, 0]) }
        })
        .save(&source)?;
        assert!(TextureEditor::import_variation(&template, 0, &source, &output).is_err());
        let import = |sizes| TextureEditor::import_reviewed(&template, 0, &source, &output, sizes);
        assert!(import(((12, 8), (8, 8))).is_err());
        assert!(import(((16, 8), (4, 4))).is_err());
        assert!(!output.exists());
        import(((16, 8), (8, 8)))?;
        assert_eq!(
            TextureEditor::open_entry(&output, 0)?.original(),
            RgbaImage::from_pixel(8, 8, Rgba([255, 0, 0, 128]))
        );
        assert_eq!(
            TextureEditor::open_entry(&output, 1)?.original(),
            TextureEditor::open_entry(&template, 1)?.original()
        );
        assert_eq!(fs::read(&template)?, before);
        Ok(())
    }

    #[test]
    fn rage_formats_open_in_both_dictionaries_and_optimise_to_dxt() -> Result<()> {
        let temp = tempfile::tempdir()?;
        for (tag, stride) in [
            (*b"DXT1", 4),
            (*b"DXT3", 8),
            (*b"DXT5", 8),
            (*b"ATI1", 4),
            (*b"ATI2", 8),
            (*b"BC7 ", 8),
            (21u32.to_le_bytes(), 32),
            (22u32.to_le_bytes(), 32),
            (25u32.to_le_bytes(), 16),
            (28u32.to_le_bytes(), 8),
            (32u32.to_le_bytes(), 32),
            (50u32.to_le_bytes(), 8),
        ] {
            for embedded in [false, true] {
                let ext = if embedded { "ydd" } else { "ytd" };
                let source = temp
                    .path()
                    .join(format!("source-{}.{ext}", u32::from_le_bytes(tag)));
                let output = temp
                    .path()
                    .join(format!("{}.{ext}", u32::from_le_bytes(tag)));
                dds::tests::fixture(&source, embedded, tag, stride, 512)?;
                let original = fs::read(&source)?;
                let img = comparison_image(&source, 0)?;
                assert_eq!(img.dimensions(), (8, 8));
                let dds = source.with_extension(format!("{ext}.dds"));
                TextureEditor::export_entry_dds(&source, 0, &dds)?;
                assert_eq!(super::dds::raw_surface(&dds)?.unwrap(), img);
                assert_eq!(replacement::decode(&dds)?, img);
                let expected = if img.pixels().all(|p| p[3] == 255) {
                    b"DXT1"
                } else {
                    b"DXT5"
                };
                let auto = Encoding {
                    compression: Some(crate::pack::Compression::AutoAlpha),
                    ..Default::default()
                };
                export_mapped(
                    &source,
                    &output,
                    None,
                    &BTreeMap::new(),
                    auto,
                    &BTreeMap::new(),
                    None,
                )?;
                let result = if output.exists() { &output } else { &source };
                let saved = TextureEditor::open_entry(result, 0)?;
                assert_eq!(&saved.file.0[0x110 + 88..0x110 + 92], expected);
                assert_eq!(fs::read(source)?, original);
            }
        }
        Ok(())
    }

    #[test]
    fn resource_flags_stay_with_their_payload_during_replacement() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("changing.ytd");
        // Stage both page layouts before racing atomic replacements against
        // reads. Each payload identifies the graphics flags that describe it.
        let stage = |flags| {
            let mut header = *b"RSC7\x0d\0\0\0\0\0\0\x08\0\0\0\0";
            header[15] = flags;
            let size = if flags == 8 { 1024 } else { 1536 };
            write_resource_file(&path, &header, &vec![flags; size])
        };
        stage(8)?.persist(&path)?;
        let replacements = [4, 8]
            .into_iter()
            .cycle()
            .take(32)
            .map(stage)
            .collect::<Result<Vec<_>>>()?;
        let start = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            let writer = scope.spawn(|| -> Result<()> {
                start.wait();
                for mut file in replacements {
                    // Windows can deny replacement while the reader holds
                    // the destination open. Retry only that transient error.
                    let since = std::time::Instant::now();
                    while let Err(error) = file.persist(&path) {
                        if !cfg!(windows)
                            || !matches!(error.error.raw_os_error(), Some(5 | 32))
                            || since.elapsed().as_secs() >= 2
                        {
                            return Err(error.into());
                        }
                        file = error.file;
                        std::thread::yield_now();
                    }
                }
                Ok(())
            });
            start.wait();
            for _ in 0..64 {
                let (file, header) = read_resource(&path)?;
                assert_eq!(file.0[file.1], header[15]);
            }
            writer.join().unwrap()
        })
    }

    #[test]
    #[ignore = "requires the task 049 Legacy YDD fixture"]
    fn packed_ydd_edit_roundtrip() -> Result<()> {
        let source = PathBuf::from(std::env::var("VCLOTH_PACKED_YDD")?);
        let tmp = tempfile::tempdir()?;
        let output = tmp.path().join("edited.ydd");
        let original = fs::read(&source)?;
        let neighbor = TextureEditor::open_entry(&source, 0)?;
        let mut editor = TextureEditor::open_entry(&source, 1)?;
        let declared = editor.file.0[editor.descriptor + 93];
        assert!(editor.levels < declared);
        let before = editor.image();
        let dds = editor.export_dds(&tmp.path().join("original.dds"))?;
        assert_eq!(dds.mipmaps, editor.levels);
        editor.paint([0.5, 0.5], 24, [255, 0, 255, 255]);
        editor.save(&output)?;
        let reopened = TextureEditor::open_entry(&output, 1)?;
        assert_ne!(
            reopened.image().get_pixel(1024, 512),
            before.get_pixel(1024, 512)
        );
        assert_eq!(reopened.file.0[editor.descriptor + 93], editor.levels);
        assert_eq!(
            &reopened.file.0[neighbor.pixels..],
            &neighbor.file.0[neighbor.pixels..]
        );
        assert_eq!(fs::read(source)?, original);
        Ok(())
    }

    #[test]
    fn drag_keeps_opacity_and_skips_uv_gaps() {
        let mut image = RgbaImage::new(64, 64);
        draw_stroke(
            &mut image,
            &[
                [0.1, 0.25],
                [0.45, 0.25],
                [f32::INFINITY; 2],
                [0.95, 0.75],
                [0.05, 0.75],
            ],
            2,
            [255, 0, 0, 128],
            None,
            None,
        );
        assert!((6..=28).all(|x| image[(x, 16)] == Rgba([255, 0, 0, 128])));
        assert_eq!(image[(32, 48)][3], 0);
        assert_eq!(image[(44, 32)][3], 0);
        assert_eq!(image[(3, 48)][3], 128);
        assert_eq!(image[(60, 48)][3], 128);
    }

    fn check_dictionary_export(source: &Path, folder: &Path) -> Result<()> {
        let names = TextureEditor::entries(source)?;
        let png = folder.join("all/png");
        let dds = folder.join("all/dds");
        assert_eq!(export_dictionary(source, &png, false)?, names);
        assert_eq!(export_dictionary(source, &dds, true)?, names);
        assert!(export_dictionary(source, &png, false).is_err());
        for index in 0..names.len() {
            let expected = TextureEditor::open_entry(source, index)?;
            assert_eq!(
                image::open(png.join(format!("{index:03}.png")))?.to_rgba8(),
                expected.original
            );
            let reference = folder.join(format!("reference-{index}.dds"));
            TextureEditor::export_entry_dds(source, index, &reference)?;
            assert_eq!(
                fs::read(dds.join(format!("{index:03}.dds")))?,
                fs::read(reference)?
            );
        }
        Ok(())
    }

    #[test]
    fn edits_selected_dictionary_entry() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("source.ytd");
        let dest = temp.path().join("edited.ytd");
        let write_source = |second_offset: u32| -> Result<Vec<u8>> {
            let mut body = vec![0; 1024];
            let pointer = |body: &mut [u8], at: usize, address: u32| {
                body[at..at + 4].copy_from_slice(&address.to_le_bytes());
            };
            pointer(&mut body, 48, 0x50000040);
            body[56] = 2;
            for (index, (descriptor, name, offset)) in
                [(80, b"first", 0), (208, b"cloth", second_offset)]
                    .into_iter()
                    .enumerate()
            {
                let name_at = 336 + index * 8;
                body[name_at..name_at + name.len()].copy_from_slice(name);
                pointer(&mut body, 64 + index * 8, 0x50000000 + descriptor as u32);
                pointer(&mut body, descriptor + 40, 0x50000000 + name_at as u32);
                body[descriptor + 80] = 8;
                body[descriptor + 82] = 8;
                body[descriptor + 86] = 32;
                body[descriptor + 88] = 32;
                body[descriptor + 93] = 1;
                pointer(&mut body, descriptor + 112, 0x60000000 + offset);
            }
            body[512..768].fill(31);
            body[768..].fill(63);
            let mut encoded = flate2::write::DeflateEncoder::new(vec![], Default::default());
            encoded.write_all(&body)?;
            let mut file = b"RSC7\x0d\0\0\0\0\0\0\x08\0\0\0\xd8".to_vec();
            file.extend(encoded.finish()?);
            std::fs::write(&source, file)?;
            Ok(body)
        };
        let original = write_source(256)?;
        let maps = temp.path().join("maps.ytd");
        let reduced = temp.path().join("reduced.ytd");
        let (mut mixed, header) = read_resource(&source)?;
        mixed.0[344..350].copy_from_slice(b"normal");
        write_resource(&maps, &header, &mixed.0)?;
        let item = crate::pack::Item {
            textures: vec![maps.to_string_lossy().into_owned()],
            ..Default::default()
        };
        let mut reserved = item.clone();
        reserved.reserved_drawable = true;
        let rows = [item.clone(), reserved, item];
        assert_eq!(
            scan_sizes(&rows, ResizeLimits::Maps([8, 4, 8]), None)?,
            ([0, 2].into(), 0)
        );
        assert_eq!(
            scan_sizes(&rows, ResizeLimits::Maps([8, 8, 4]), None)?,
            (BTreeSet::new(), 0)
        );
        assert_eq!(map_limit([2048, 1024, 512], 6, None), Some(512));
        // The same two-entry dictionary needs no manual resize at 8 px, but
        // the issue action must still reduce only the 4 px normal map.
        let selected = BTreeSet::from([0]);
        let issue_limits = ResizeLimits::Maps([8, 4, 8]);
        assert!(resize_plan(&rows, &selected, ResizeLimits::Uniform(8), ResizeScope::Both)?.rows.is_empty());
        let plan = resize_plan(&rows, &selected, issue_limits, ResizeScope::Both)?.rows;
        assert_eq!(plan.len(), 1);
        assert!(plan[0].contains("map 2 · 8×8 → 4×4"), "{plan:?}");
        let mut edited = rows.clone();
        let copies = optimize_resources(
            &rows,
            &selected,
            &temp.path().join("issue-copies"),
            issue_limits,
            true,
        )?;
        assign_resources(&mut edited[0], &copies);
        assert!(resize_plan(&edited, &selected, issue_limits, ResizeScope::Both)?.rows.is_empty());
        let copy = Path::new(&edited[0].textures[0]);
        assert_eq!(TextureEditor::open_entry(copy, 0)?.dimensions(), (8, 8));
        assert_eq!(TextureEditor::open_entry(copy, 1)?.dimensions(), (4, 4));
        assert_eq!(scan_sizes(&edited, issue_limits, None)?, ([2].into(), 0));
        let limits = BTreeMap::new();
        let encodings = BTreeMap::new();
        assert_eq!(
            export_mapped(
                &maps,
                &reduced,
                None,
                &limits,
                Encoding::default(),
                &encodings,
                Some([8, 4, 8])
            )?,
            1
        );
        assert_eq!(TextureEditor::open_entry(&reduced, 0)?.dimensions(), (8, 8));
        assert_eq!(TextureEditor::open_entry(&reduced, 1)?.dimensions(), (4, 4));
        assert_eq!(TextureEditor::open_entry(&maps, 1)?.dimensions(), (8, 8));
        let corrupt = temp.path().join("truncated-normal.ytd");
        let (mut malformed, header) = read_resource(&source)?;
        malformed.0[344..350].copy_from_slice(b"normal");
        malformed.0[208 + 93] = 2;
        write_resource(&corrupt, &header, &malformed.0)?;
        let (detail, advice) = crate::preview::Texture::quality_warning(
            &corrupt,
            crate::audit::TextureLimits([16, 4, 16]),
        )?
        .unwrap();
        assert!(
            !advice
                && detail.contains("normal over 4px")
                && detail.contains("invalid mipmaps")
                && !detail.contains("diffuse over"),
            "{detail}"
        );
        let alpha_source = temp.path().join("alpha.ytd");
        let auto_output = temp.path().join("auto.ytd");
        let (mut alpha, alpha_header) = read_resource(&source)?;
        for pixel in alpha.0[512..768].as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
        write_resource(&alpha_source, &alpha_header, &alpha.0)?;
        let auto = Encoding {
            compression: Some(crate::pack::Compression::AutoAlpha),
            ..Default::default()
        };
        assert_eq!(
            export_mapped(
                &alpha_source,
                &auto_output,
                None,
                &limits,
                auto,
                &encodings,
                None
            )?,
            2
        );
        let opaque = TextureEditor::open_entry(&auto_output, 0)?;
        let translucent = TextureEditor::open_entry(&auto_output, 1)?;
        assert!(matches!(opaque.format, Some(Format::Legacy(Bc::Bc1))));
        assert!(matches!(translucent.format, Some(Format::Legacy(Bc::Bc3))));
        assert!(translucent.image().pixels().all(|p| p[3].abs_diff(63) <= 1));
        let mixed = temp.path().join("mixed.ytd");
        let optimized = temp.path().join("mixed-auto.ytd");
        alpha.0[296..300].copy_from_slice(b"UNKN");
        write_resource(&mixed, &alpha_header, &alpha.0)?;
        assert_eq!(
            export_mapped(&mixed, &optimized, None, &limits, auto, &encodings, None)?,
            1
        );
        let (result, _) = read_resource(&optimized)?;
        assert_eq!(&result.0[168..172], b"DXT1");
        assert_eq!(&result.0[296..300], b"UNKN");
        assert_eq!(&result.0[768..1024], &alpha.0[768..1024]);
        let unknown_first = temp.path().join("unknown-first.ytd");
        alpha.0[296..300].copy_from_slice(&32u32.to_le_bytes());
        alpha.0[168..172].copy_from_slice(b"UNKN");
        write_resource(&unknown_first, &alpha_header, &alpha.0)?;
        assert_eq!(
            export_mapped(
                &unknown_first,
                &temp.path().join("skip.ytd"),
                None,
                &limits,
                auto,
                &encodings,
                None
            )?,
            0
        );
        let explicit = BTreeMap::from([("cloth".to_owned(), auto)]);
        assert!(
            export_mapped(
                &mixed,
                &temp.path().join("explicit.ytd"),
                None,
                &limits,
                auto,
                &explicit,
                None
            )
            .is_err()
        );
        assert_eq!(
            export_mapped(
                &auto_output,
                &temp.path().join("unchanged.ytd"),
                None,
                &limits,
                auto,
                &encodings,
                None
            )?,
            0
        );
        let reserved = temp.path().join("reserved.ytd");
        reserve_variation(&source, &reserved)?;
        assert_eq!(TextureEditor::entries(&reserved)?, ["first", "cloth"]);
        for index in 0..2 {
            let entry = TextureEditor::open_entry(&reserved, index)?;
            assert_eq!(entry.dimensions(), (4, 4));
            assert!(entry.image().pixels().all(|p| p[3] == 0));
        }
        check_dictionary_export(&source, temp.path())?;
        let (warning, advice_only) = crate::preview::Texture::quality_warning(&source, 4)?.unwrap();
        assert!(advice_only);
        assert!(
            warning.contains("Entry 1")
                && warning.contains("Entry 2")
                && warning.contains("over 4px")
                && warning.contains("no mipmaps"),
            "{warning}"
        );
        assert_eq!(TextureEditor::entries(&source)?, ["first", "cloth"]);
        let (mut multi, mut header) = read_resource(&source)?;
        header[15] = 0xdc;
        multi.0.extend([0xa5; 1024]);
        let input = temp.path().join("multipage.ytd");
        let output = temp.path().join("grown.ytd");
        write_resource(&input, &header, &multi.0)?;
        let exact = Encoding {
            dimensions: Some([37, 19]),
            ..Default::default()
        };
        assert_eq!(
            export_mapped(&input, &output, None, &limits, exact, &encodings, None)?,
            2
        );
        let (grown, new_header) = read_resource(&output)?;
        assert_eq!(new_header[15], 0xdc);
        assert_eq!(&grown.0[1024..2048], &multi.0[1024..2048]);
        for idx in 0..2 {
            let entry = TextureEditor::open_entry(&output, idx)?;
            assert_eq!(entry.dimensions(), (37, 19));
            assert!(
                entry
                    .image()
                    .pixels()
                    .all(|p| p.0 == [if idx == 0 { 31 } else { 63 }; 4])
            );
        }
        for bad in [[0, 1], [1, 4097]] {
            let invalid = temp.path().join("invalid.ytd");
            assert!(
                export_mapped(
                    &source,
                    &invalid,
                    None,
                    &limits,
                    Encoding {
                        dimensions: Some(bad),
                        ..Default::default()
                    },
                    &encodings,
                    None
                )
                .is_err()
            );
            assert!(!invalid.exists());
        }
        use crate::pack::Compression::{Bc4, Bc5, Dxt1, Dxt3, Dxt5, Rgba as Raw};
        for (compression, tag) in [
            (Bc4, *b"ATI1"),
            (Bc5, *b"ATI2"),
            (Dxt1, *b"DXT1"),
            (Dxt3, *b"DXT3"),
            (Dxt5, *b"DXT5"),
            (Raw, 21u32.to_le_bytes()),
        ] {
            let output = temp.path().join(format!("{compression:?}.ytd"));
            let setting = Encoding {
                dimensions: None,
                compression: Some(compression),
                mip_levels: Some(12),
            };
            assert_eq!(
                export_mapped(&source, &output, None, &limits, setting, &encodings, None)?,
                2
            );
            if matches!(compression, Bc4 | Bc5) {
                let channel = temp.path().join(format!("channel-{compression:?}.ytd"));
                assert_eq!(
                    export_mapped(&output, &channel, None, &limits, auto, &encodings, None)?,
                    2
                );
                for entry in 0..2 {
                    let saved = TextureEditor::open_entry(&channel, entry)?;
                    assert!(matches!(saved.format, Some(Format::Legacy(Bc::Bc1))));
                }
            }
            for index in 0..2 {
                let reopened = TextureEditor::open_entry(&output, index)?;
                assert_eq!(reopened.levels, 4);
                assert_eq!(
                    reopened
                        .file
                        .buffers()
                        .read::<4>(reopened.descriptor + 88)?,
                    tag
                );
                assert_eq!(reopened.dimensions(), (8, 8));
                if compression == Raw {
                    assert!(reopened.image() == TextureEditor::open_entry(&source, index)?.image());
                }
            }
            let single = temp.path().join(format!("{compression:?}-single.ytd"));
            export_mapped(
                &output,
                &single,
                None,
                &limits,
                Encoding {
                    dimensions: None,
                    compression: None,
                    mip_levels: Some(1),
                },
                &encodings,
                None,
            )?;
            let reopened = TextureEditor::open(&single)?;
            assert_eq!(reopened.levels, 1);
            assert!(reopened.image() == TextureEditor::open(&output)?.image());
        }
        assert!(TextureEditor::open_entry(&source, 2).is_err());
        let mut editor = TextureEditor::open_entry(&source, 1)?;
        assert_eq!(editor.image()[(0, 0)], Rgba([63; 4]));
        editor.paint([0.5, 0.5], 2, [255, 0, 0, 255]);
        assert!(editor.optimize());
        editor.save(&dest)?;
        let saved = TextureEditor::open_entry(&dest, 1)?;
        assert_eq!(saved.image(), editor.image());
        assert_eq!(saved.file.0[..288], original[..288]);
        assert_eq!(saved.file.0[336..768], original[336..768]);
        assert_eq!(TextureEditor::open(&dest)?.image()[(0, 0)], Rgba([31; 4]));
        assert_eq!(TextureEditor::entries(&dest)?, ["first", "cloth"]);

        write_source(128)?;
        for index in [0, 1] {
            let err = TextureEditor::open_entry(&source, index).err().unwrap();
            assert_eq!(err.to_string(), "Shared pixel storage");
        }
        Ok(())
    }

    #[test]
    fn batch_optimizes_dictionaries_and_rolls_back_on_failure() -> Result<()> {
        fn optimize_batch(files: &[&str], dest: &Path, limit: u32) -> Result<Vec<String>> {
            let mut item = crate::pack::Item {
                textures: files.iter().map(|s| s.to_string()).collect(),
                ..Default::default()
            };
            let limits = ResizeLimits::Uniform(limit);
            let plan = resize_plan(
                std::slice::from_ref(&item), &BTreeSet::from([0]), limits, ResizeScope::Dictionaries,
            )?;
            assign_resources(&mut item, &apply_resize_plan(&plan.inputs, dest, limits)?);
            Ok(item.textures)
        }

        let temp = tempfile::tempdir()?;
        let first = temp.path().join("first");
        let second = temp.path().join("second");
        fs::create_dir(&first)?;
        fs::create_dir(&second)?;
        let source = first.join("same.ytd");
        let duplicate = second.join("same.ytd");
        let invalid = second.join("invalid.ytd");
        let destination = temp.path().join("output");
        let mut data = vec![0u8; 512 + 16384];
        let mut put = |at: usize, value: u32| {
            data[at..at + 4].copy_from_slice(&value.to_le_bytes());
        };
        put(48, 0x50000040);
        put(56, 3);
        for (index, (width, offset)) in [(2049, 0), (1025, 8200), (4, 13000)]
            .into_iter()
            .enumerate()
        {
            let descriptor = 96 + index * 120;
            put(64 + index * 8, 0x50000000 + descriptor as u32);
            put(descriptor + 80, (1 << 16) | width);
            put(descriptor + 84, (width * 4) << 16);
            put(descriptor + 88, 32);
            put(descriptor + 92, 1 << 8);
            put(descriptor + 112, 0x60000000 + offset);
        }
        data[512..512 + 8196].fill(23);
        data[512 + 8200..512 + 12300].fill(56);
        data[512 + 13000..512 + 13016].fill(89);
        let mut header = *b"RSC7\x0d\0\0\0\0\0\0\x08\0\0\0\0";
        header[12..].copy_from_slice(&0x00040000u32.to_le_bytes());
        write_resource(&source, &header, &data)?;
        fs::copy(&source, &duplicate)?;
        fs::write(&invalid, b"invalid")?;
        let original = fs::read(&source)?;
        let source_path = source.to_str().unwrap().to_owned();
        let invalid_path = invalid.to_str().unwrap().to_owned();
        let duplicate_path = duplicate.to_str().unwrap().to_owned();
        let separate = tempfile::tempdir()?;
        let combo = separate.path().join("combined");
        let mut garment = crate::pack::Item {
            textures: vec![
                source_path.clone(),
                "loose.png".into(),
                source_path.clone(),
                invalid_path.clone(),
            ],
            ..Default::default()
        };
        let marks = BTreeSet::from([0]);
        assert!(
            optimize_resources(
                std::slice::from_ref(&garment),
                &marks,
                &combo,
                ResizeLimits::Uniform(1024),
                true
            )
            .is_err()
        );
        assert!(!combo.exists());
        garment.textures.pop();
        let copies = optimize_resources(
            std::slice::from_ref(&garment),
            &marks,
            &combo,
            ResizeLimits::Uniform(1024),
            true,
        )?;
        assert_eq!(copies.len(), 1);
        assign_resources(&mut garment, &copies);
        assert_eq!(garment.textures[0], garment.textures[2]);
        assert_eq!(garment.textures[1], "loose.png");
        assert_eq!(
            TextureEditor::open_entry(Path::new(&garment.textures[0]), 0)?
                .image()
                .width(),
            1024
        );
        assert_eq!(fs::read(&source)?, original);
        std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let handle = crate::progress::Cancellation::default();
                    handle.clone().attach();
                    handle.cancel();
                    assert!(
                        optimize_batch(&[&source_path], &destination, 1024)
                            .unwrap_err()
                            .to_string()
                            .contains("Cancelled")
                    );
                    assert!(!destination.exists());
                    assert!(oversized(&[], false, 1024).is_err());
                })
                .join()
                .unwrap()
        });
        let paths = vec![source_path.as_str(), invalid_path.as_str()];
        assert!(optimize_batch(&paths, &destination, 1024).is_err());
        assert!(!destination.exists());
        assert_eq!(fs::read_dir(temp.path())?.count(), 2);
        let outputs = optimize_batch(
            &[&source_path, &duplicate_path, &source_path],
            &destination,
            1024,
        )?;
        assert_eq!(outputs[0], outputs[2]);
        assert_eq!(fs::read_dir(&destination)?.count(), 2);
        let small = optimize_batch(&[&source_path], &temp.path().join("small"), 512)?;
        assert_eq!(
            TextureEditor::open_entry(Path::new(&small[0]), 0)?.dimensions(),
            (512, 1)
        );
        let mixed = temp.path().join("mixed");
        let changed = optimize_batch(&[&small[0], &source_path, &source_path], &mixed, 512)?;
        assert_eq!(changed[0], small[0]);
        assert_eq!(changed[1], changed[2]);
        assert_ne!(changed[1], source_path);
        assert_eq!(fs::read_dir(mixed)?.count(), 1);

        // Same names and dimensions, different source bytes. Even a late
        // change must discard the entire stage, including earlier outputs.
        let limits = ResizeLimits::Uniform(512);
        let scope = ResizeScope::Dictionaries;
        let rows = [crate::pack::Item {
            textures: vec![source_path.clone(), duplicate_path.clone()],
            ..Default::default()
        }];
        let approved = resize_plan(&rows, &marks, limits, scope)?;
        let mut altered = original.clone();
        altered[5] ^= 1;
        fs::write(&duplicate, altered)?;
        let changed = resize_plan(&rows, &marks, limits, scope)?;
        assert_eq!(approved.rows, changed.rows);
        assert_ne!(approved.inputs, changed.inputs);
        let stale = temp.path().join("stale");
        assert!(apply_resize_plan(&approved.inputs, &stale, limits).is_err());
        assert!(!stale.exists());
        fs::write(&duplicate, &original)?;

        let sample = |textures| crate::pack::Item {
            textures,
            ..Default::default()
        };
        let scan = vec![
            sample(small.clone()),
            sample(vec![source_path.clone()]),
            sample(vec![
                source_path.clone(),
                invalid.to_string_lossy().into_owned(),
            ]),
            sample(vec![source_path.clone()]),
        ];
        assert_eq!(oversized(&scan, false, 512)?, ([1, 3].into(), 1));
        let metadata = Resource::system_pages(&source)?.0;
        assert_eq!(metadata.0.len(), 512);
        let large = optimize_batch(&[&source_path], &temp.path().join("large"), 2048)?;
        assert_eq!(
            TextureEditor::open_entry(Path::new(&large[0]), 1)?.dimensions(),
            (1025, 1)
        );
        assert_eq!(
            Path::new(&outputs[0]),
            destination.join("1").join("same.ytd")
        );
        assert_eq!(
            Path::new(&outputs[1]),
            destination.join("2").join("same.ytd")
        );
        for output in outputs {
            let path = Path::new(&output);
            let (file, _) = read_resource(path)?;
            assert_eq!(&file.0[336..456], &data[336..456]);
            assert_eq!(&file.0[512 + 13000..], &data[512 + 13000..]);
            for (index, (width, pixel)) in [(1024, 23), (512, 56), (4, 89)].into_iter().enumerate()
            {
                let editor = TextureEditor::open_entry(path, index)?;
                assert_eq!(editor.dimensions(), (width, 1));
                if index < 2 {
                    assert!(matches!(editor.format, Some(Format::Legacy(Bc::Bc3))));
                    let p = editor.image()[(0, 0)];
                    assert_eq!(p[3], pixel);
                    assert!(p.0[..3].iter().all(|v| v.abs_diff(pixel) <= 4));
                } else {
                    assert_eq!(editor.image()[(0, 0)], Rgba([pixel; 4]));
                }
            }
        }
        assert_eq!(fs::read(source)?, original);
        assert_eq!(fs::read(duplicate)?, original);
        Ok(())
    }

    #[test]
    fn extracts_and_optimizes_shared_embedded_ydd_dictionary() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("original.ydd");
        let destination = temp.path().join("reduced.ydd");
        let png = temp.path().join("detail.png");
        let mut data = vec![0; 512 + 8192];
        let mut put = |at: usize, value: u32| {
            data[at..at + 4].copy_from_slice(&value.to_le_bytes());
        };
        put(0x30, 0x50000040);
        put(0x38, 2);
        put(0x40, 0x50000050);
        put(0x48, 0x50000070);
        put(0x60, 0x50000090);
        put(0x80, 0x500000a0);
        put(0x98, 0x500000b0);
        put(0xa8, 0x500000b0);
        put(0xe0, 0x500000f0);
        put(0xe8, 2);
        put(0xf0, 0x50000100);
        put(0xf8, 0x50000178);
        put(0x128, 0x500001f0);
        put(0x150, (1 << 16) | 1025);
        put(0x154, (1025 * 4) << 16);
        put(0x158, 32);
        put(0x15c, 1 << 8);
        put(0x170, 0x60000000);
        put(0x1a0, 0x500001f8);
        put(0x1c8, (1 << 16) | 2);
        put(0x1cc, 8 << 16);
        put(0x1d0, 32);
        put(0x1d4, 1 << 8);
        put(0x1e8, 0x60001800);
        data[0x1f0..0x1f6].copy_from_slice(b"detail");
        data[0x1f8..0x1fc].copy_from_slice(b"mask");
        data[512..512 + 4100].fill(47);
        data[512 + 0x1800..512 + 0x1808].fill(79);
        let header = *b"RSC7\xa5\0\0\0\0\0\0\x08\0\0\x02\0";
        write_resource(&source, &header, &data)?;
        let original = fs::read(&source)?;

        assert_eq!(TextureEditor::entries(&source)?, ["detail", "mask"]);
        check_dictionary_export(&source, temp.path())?;
        let empty = temp.path().join("empty.ydd");
        let mut blank = data.clone();
        blank[0x60..0x68].fill(0);
        blank[0x80..0x88].fill(0);
        write_resource(&empty, &header, &blank)?;
        let unused = temp.path().join("unused/empty");
        assert!(export_dictionary(&empty, &unused, false)?.is_empty());
        assert!(!unused.parent().unwrap().exists());
        let first = temp.path().join("first.png");
        let second = temp.path().join("second.png");
        RgbaImage::from_pixel(1025, 1, Rgba([11, 22, 33, 128])).save(&first)?;
        RgbaImage::from_pixel(64, 96, Rgba([21, 42, 83, 255])).save(&second)?;
        let copy = temp.path().join("linked.ydd");
        let replacements =
            BTreeMap::from([("detail".to_string(), first), ("mask".to_string(), second)]);
        let indexed = temp.path().join("texture_001.png");
        assert!(embedded_selection(std::slice::from_ref(&indexed)).is_err());
        fs::write(temp.path().join("names.json"), r#"["detail","mask"]"#)?;
        fs::copy(&replacements["mask"], &indexed)?;
        let named = temp.path().join("detail.png");
        fs::copy(&replacements["detail"], &named)?;
        assert!(embedded_selection(&[indexed.clone(), temp.path().join("mask.dds")]).is_err());
        let mapped = embedded_selection(&[indexed, named])?;
        edit_embedded_copy(&source, &copy, &mapped, &BTreeMap::new())?;
        for (idx, key) in ["detail", "mask"].iter().enumerate() {
            let actual = TextureEditor::open_entry(&copy, idx)?;
            assert!(actual.image() == image::open(&replacements[*key])?.to_rgba8());
        }
        assert!(edit_embedded_copy(&source, &copy, &replacements, &BTreeMap::new()).is_err());
        assert_eq!(fs::read(&source)?, original);
        let editor = TextureEditor::open_entry(&source, 0)?;
        editor.export_png(&png)?;
        assert_eq!(image::open(png)?.into_rgba8(), editor.image());

        let painted_path = temp.path().join("painted.ydd");
        let mut paint_editor = TextureEditor::open_entry(&source, 1)?;
        assert!(paint_editor.is_embedded());
        paint_editor.paint([0.0, 0.0], 0, [250, 50, 10, 255]);
        assert!(paint_editor.extend_stroke([0.5, 0.0]));
        paint_editor.undo();
        assert_eq!(paint_editor.image(), paint_editor.original());
        paint_editor.redo();
        assert!(paint_editor.save(&source).is_err());
        assert!(paint_editor.save(&temp.path().join("painted.ytd")).is_err());
        paint_editor.save(&painted_path)?;
        assert!(paint_editor.save(&painted_path).is_err());
        let painted = TextureEditor::open_entry(&painted_path, 1)?;
        assert_eq!(painted.image(), paint_editor.image());
        assert_ne!(painted.image(), paint_editor.original());
        let start = 512 + 0x1800;
        assert_eq!(painted.file.0[..start], data[..start]);
        assert_eq!(painted.file.0[start + 8..], data[start + 8..]);
        assert_eq!(TextureEditor::entries(&painted_path)?, ["detail", "mask"]);

        let selective = temp.path().join("selective.ydd");
        let mut settings = BTreeMap::from([("mask".to_string(), 512)]);
        assert_eq!(export_embedded(&source, &selective, None, &settings)?, 0);
        assert!(!selective.exists());
        settings.insert("detail".into(), 2048);
        assert_eq!(
            export_embedded(&source, &selective, Some(512), &settings)?,
            0
        );
        settings.insert("missing".into(), 512);
        assert!(export_embedded(&source, &selective, None, &settings).is_err());
        assert!(!selective.exists());
        let project = temp.path().join("embedded.vcloth");
        let item = crate::pack::Item {
            gender: "female".into(),
            slot: "jbib".into(),
            suffix: "u".into(),
            model: source.to_string_lossy().into_owned(),
            alternates: vec![source.to_string_lossy().into_owned()],
            build_embedded_limits: BTreeMap::from([("detail".to_owned(), 1024)]),
            ..Default::default()
        };
        crate::project::save(
            &project,
            &crate::project::Project {
                addon: true,
                items: vec![item],
                ..Default::default()
            },
        )?;
        let mut saved = crate::project::open(&project)?;
        for (name, limit) in [("limited", 1024), ("unchanged", 2048)] {
            if limit == 2048 {
                saved.items[0]
                    .build_embedded_limits
                    .insert("detail".into(), limit);
            }
            let out = crate::pack::export(temp.path(), name, true, &saved.items)?;
            let (items, _) = crate::pack::scan_paths(&[out], "female")?;
            assert_eq!(fs::read(&items[0].alternates[0])?, original);
            if limit == 1024 {
                assert_eq!(
                    TextureEditor::open_entry(Path::new(&items[0].model), 0)?.dimensions(),
                    (512, 1)
                );
            } else {
                assert_eq!(fs::read(&items[0].model)?, original);
            }
        }
        assert_eq!(fs::read(&source)?, original);
        assert_eq!(fs::read(&saved.items[0].model)?, original);
        assert_eq!(optimize_embedded(&source, &destination, 2048)?, 0);
        assert!(!destination.exists());
        assert_eq!(optimize_embedded(&source, &destination, 1024)?, 1);
        assert!(optimize_embedded(&source, &destination, 1024).is_err());
        assert_eq!(TextureEditor::entries(&destination)?, ["detail", "mask"]);
        let reduced = TextureEditor::open_entry(&destination, 0)?;
        assert_eq!(reduced.dimensions(), (512, 1));
        assert!(matches!(reduced.format, Some(Format::Legacy(Bc::Bc3))));
        let p = reduced.image()[(0, 0)];
        assert_eq!(p[3], 47);
        assert!(p.0[..3].iter().all(|v| v.abs_diff(47) <= 4));
        assert_eq!(reduced.file.0[..0x150], data[..0x150]);
        assert_eq!(reduced.file.0[0x160..512], data[0x160..512]);
        assert_eq!(reduced.file.0[512 + 4100..], data[512 + 4100..]);
        let batch = temp.path().join("batch");
        let invalid = temp.path().join("zbad.ydd");
        fs::write(&invalid, b"invalid")?;
        let mut items = vec![
            crate::pack::Item {
                model: source.to_string_lossy().into_owned(),
                alternates: vec![
                    empty.to_string_lossy().into_owned(),
                    invalid.to_string_lossy().into_owned()
                ],
                ..Default::default()
            };
            3
        ];
        let marked = [0, 1].into();
        assert!(
            optimize_resources(&items, &marked, &batch, ResizeLimits::Uniform(512), false).is_err()
        );
        assert!(!batch.exists());
        items[0].alternates.pop();
        items[1].alternates[1] = items[0].model.clone();
        assert!(
            optimize_resources(&items, &marked, &batch, ResizeLimits::Uniform(2048), false)?
                .is_empty()
        );
        assert!(!batch.exists());
        let mut scan = items.clone();
        scan[0].model = empty.to_string_lossy().into_owned();
        scan[1].model = empty.to_string_lossy().into_owned();
        assert_eq!(oversized(&scan, true, 1024)?, ([1].into(), 1));
        assert_eq!(oversized(&scan, true, 2048)?, (BTreeSet::new(), 1));
        let copies =
            optimize_resources(&items, &marked, &batch, ResizeLimits::Uniform(512), false)?;
        assert_eq!(copies.len(), 1);
        for &idx in &marked {
            assign_resources(&mut items[idx], &copies);
        }
        assert_eq!(items[0].model, items[1].alternates[1]);
        assert_eq!(Path::new(&items[2].model), source);
        assert_eq!(Path::new(&items[0].alternates[0]), empty);
        assert_eq!(
            TextureEditor::open_entry(Path::new(&items[0].model), 0)?.dimensions(),
            (512, 1)
        );
        assert!(
            optimize_resources(&items, &marked, &batch, ResizeLimits::Uniform(512), false).is_err()
        );
        assert_eq!(fs::read(source)?, original);
        let unchanged = temp.path().join("unchanged.ydd");
        assert_eq!(optimize_embedded(&destination, &unchanged, 1024)?, 0);
        assert!(!unchanged.exists());
        Ok(())
    }

    #[test]
    fn round_trip() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("source.ytd");
        let png = temp.path().join("edit.png");
        for format in [
            21u32.to_le_bytes(),
            *b"DXT1",
            *b"DXT3",
            *b"DXT5",
            *b"ATI1",
            *b"ATI2",
            *b"BC4U",
            *b"BC5U",
        ] {
            let dest = temp
                .path()
                .join(format!("edited-{}.ytd", u32::from_le_bytes(format)));
            let mut body = vec![0; 1024];
            body[48..52].copy_from_slice(&0x50000040u32.to_le_bytes());
            body[56] = 1;
            body[64..68].copy_from_slice(&0x50000050u32.to_le_bytes());
            body[160] = 8;
            body[162] = 8;
            body[164] = 1;
            body[166] = match &format {
                b"DXT1" | b"ATI1" | b"BC4U" => 4,
                b"DXT3" | b"DXT5" | b"ATI2" | b"BC5U" => 8,
                _ => 32,
            };
            body[168..172].copy_from_slice(&format);
            body[173] = 2;
            body[192..196].copy_from_slice(&0x60000000u32.to_le_bytes());
            body[1000] = 77;
            let mut encoded = flate2::write::DeflateEncoder::new(vec![], Default::default());
            encoded.write_all(&body)?;
            let mut file = b"RSC7\x0d\0\0\0\0\0\0\x08\0\0\0\xd8".to_vec();
            file.extend(encoded.finish()?);
            std::fs::write(&source, &file)?;
            let mut editor = TextureEditor::open(&source)?;
            if matches!(&format, b"ATI1" | b"ATI2" | b"BC4U" | b"BC5U") {
                let mut mask = TextureEditor::open(&source)?;
                mask.paint([0.5, 0.5], 16, [97, 181, 240, 255]);
                let copy = temp
                    .path()
                    .join(format!("mask-{}.ytd", u32::from_le_bytes(format)));
                mask.save(&copy)?;
                let saved = TextureEditor::open(&copy)?;
                assert_eq!(&saved.file.0[168..172], &format);
                let pixel = saved.image()[(4, 4)];
                assert_eq!(pixel[0], 97);
                if matches!(&format, b"ATI2" | b"BC5U") {
                    assert_eq!(pixel[1], 181);
                }
                let dds = copy.with_extension("dds");
                saved.export_dds(&dds)?;
                assert_eq!(replacement::decode(&dds)?[(4, 4)], pixel);
            }
            editor.export_png(&png)?;
            editor.reload_external_png(&png)?;
            let mut unchanged = body.clone();
            editor.apply_edits(&mut unchanged)?;
            assert_eq!(unchanged, body);
            editor.undo();
            let mut external = image::open(&png)?.into_rgba8();
            external.fill(255);
            external.save(&png)?;
            editor.replace_png(&png)?;
            editor.paint([0.5, 0.5], 10, [255, 0, 0, 255]);
            editor.paint([0.5, 0.5], 1, [0, 255, 0, 255]);
            assert_eq!(editor.image()[(4, 4)][1], 255);
            editor.undo();
            editor.optimize();
            assert!(editor.save(&source).is_err());
            editor.save(&dest)?;
            assert!(editor.save(&dest).is_err());
            let reopened = TextureEditor::open(&dest)?;
            let mut expected = editor.image();
            if matches!(&format, b"ATI1" | b"BC4U") {
                for p in expected.pixels_mut() {
                    *p = Rgba([p[0], p[0], p[0], 255]);
                }
            } else if matches!(&format, b"ATI2" | b"BC5U") {
                for p in expected.pixels_mut() {
                    *p = Rgba([p[0], p[1], 0, 255]);
                }
            }
            assert_eq!(reopened.image(), expected);
            assert_eq!(reopened.dimensions(), (4, 4));
            let mut bounded = TextureEditor::open(&source)?;
            assert!(bounded.optimize());
            assert!(bounded.set_layer_visible(0, false));
            for _ in 0..40 {
                assert!(!bounded.optimize())
            }
            assert!(bounded.set_layer_visible(0, true));
            assert_eq!(bounded.image().dimensions(), (4, 4));
            assert_eq!(reopened.file.0[1000], 77);
            assert_eq!(std::fs::read(&source)?, file);
            editor.undo();
            editor.undo();
            assert_eq!(editor.image(), external);
            assert!(editor.can_redo());
            editor.redo();
            assert_eq!(editor.image()[(4, 4)], Rgba([255, 0, 0, 255]));
            assert!(editor.set_layer_name(1, "Red paint".to_string()));
            assert!(!editor.can_redo());
            assert!(editor.set_layer_opacity(1, 128));
            assert_eq!(editor.image()[(4, 4)], Rgba([255, 127, 127, 255]));
            assert!(editor.move_layer(1, 0));
            assert_eq!(editor.image(), external);
            editor.undo();
            assert_eq!(editor.layers()[1].name, "Red paint");
            assert!(editor.set_layer_visible(1, false));
            assert_eq!(editor.image(), external);
            assert!(editor.remove_layer(1));
            editor.reload_external_png(&png)?;
            let mut modified = external.clone();
            modified[(0, 0)] = Rgba([10, 20, 30, 255]);
            modified.save(&png)?;
            editor.reload_external_png(&png)?;
            assert_eq!(editor.layers().len(), 2);
            assert_eq!(editor.image(), modified);
            editor.undo();
            assert_eq!(editor.image(), external);
            editor.paint([0.125, 0.5], 0, [0, 0, 255, 255]);
            assert!(editor.extend_stroke([0.625, 0.5]));
            editor.break_stroke();
            assert!(editor.extend_stroke([0.875, 0.5]));
            let stroke = editor.image();
            assert_eq!(stroke[(3, 4)], Rgba([0, 0, 255, 255]));
            assert_eq!(stroke[(6, 4)], Rgba([255, 255, 255, 255]));
            editor.undo();
            assert_eq!(editor.image(), external);
            editor.redo();
            assert_eq!(editor.image(), stroke);
        }
        Ok(())
    }
}

#[test]
#[ignore = "Requires VCLOTH_EMBEDDED_SAMPLE with embedded Legacy textures"]
fn extract_real_embedded_textures() -> Result<()> {
    let path = std::path::PathBuf::from(std::env::var("VCLOTH_EMBEDDED_SAMPLE")?);
    let names = TextureEditor::entries(&path)?;
    assert!(!names.is_empty());
    let root = tempfile::tempdir()?;
    for index in 0..names.len() {
        let output = root.path().join(format!("{index}.png"));
        let editor = TextureEditor::open_entry(&path, index)?;
        editor.export_png(&output)?;
        assert_eq!(image::open(output)?.into_rgba8(), editor.original);
    }
    let optimized = root.path().join("optimized.ydd");
    if optimize_embedded(&path, &optimized, 1024)? > 0 {
        assert_eq!(TextureEditor::entries(&optimized)?, names);
    } else {
        assert!(!optimized.exists());
    }
    Ok(())
}

#[cfg(test)]
fn max_texture_edge(path: &Path) -> Result<usize> {
    let (resource, header) = read_resource(path)?;
    let entries = dictionary_entries(&resource, &header, path)?;
    let (&first, rest) = entries.split_first().context(if is_ydd(path) {
        "Missing embedded texture"
    } else {
        "Missing texture"
    })?;
    let mut edge = longest_edge(&resource, first)?;
    for &entry in rest {
        edge = edge.max(longest_edge(&resource, entry)?);
    }
    Ok(edge)
}

#[test]
#[ignore = "Requires VCLOTH_SAMPLE with a real oversized Legacy YTD"]
fn export_limits_leave_project_sources_untouched() -> Result<()> {
    let (items, _) =
        crate::pack::scan_paths(&[PathBuf::from(std::env::var("VCLOTH_SAMPLE")?)], "female")?;
    let mut item = items
        .into_iter()
        .find(|item| {
            item.textures
                .iter()
                .any(|path| max_texture_edge(Path::new(path)).is_ok_and(|n| n > 512))
        })
        .context("No oversized texture")?;
    let source = item
        .textures
        .iter()
        .find(|path| max_texture_edge(Path::new(path)).is_ok_and(|n| n > 512))
        .unwrap()
        .clone();
    let original = fs::read(&source)?;
    item.textures = vec![source.clone(), source.clone()];
    item.build_ytd_limits.insert(0, 512);
    item.build_ytd_encoding.insert(
        0,
        Encoding {
            dimensions: Some([384, 256]),
            compression: Some(crate::pack::Compression::Dxt3),
            mip_levels: Some(4),
        },
    );
    let root = tempfile::tempdir()?;
    let project = root.path().join("sample.vcloth");
    crate::project::save(
        &project,
        &crate::project::Project {
            addon: true,
            items: vec![item],
            ..Default::default()
        },
    )?;
    let p = crate::project::open(&project)?;
    let output = crate::pack::export(root.path(), "sample", true, &p.items)?;
    let (result, _) = crate::pack::scan_paths(&[output], "female")?;
    let textures = &result[0].textures;
    assert_eq!(textures.len(), 2);
    let reduced = max_texture_edge(Path::new(&textures[0]))?;
    let exported = TextureEditor::open(Path::new(&textures[0]))?;
    assert_eq!(exported.dimensions(), (384, 256));
    assert_eq!(exported.levels, 4);
    assert_eq!(
        exported
            .file
            .buffers()
            .read::<4>(exported.descriptor + 88)?,
        *b"DXT3"
    );
    ensure!(reduced <= 512, "Export exceeded limit");
    assert_eq!(fs::read(&textures[1])?, original);
    assert_eq!(fs::read(&p.items[0].textures[0])?, original);
    assert_eq!(fs::read(&source)?, original);
    eprintln!(
        "Longest edge {} to {reduced}, unselected and source bytes unchanged",
        max_texture_edge(Path::new(&source))?
    );
    Ok(())
}

#[test]
#[ignore = "Requires VCLOTH_SAMPLE with oversized embedded Legacy textures"]
fn real_model_export_limit() -> Result<()> {
    let (items, _) =
        crate::pack::scan_paths(&[PathBuf::from(std::env::var("VCLOTH_SAMPLE")?)], "female")?;
    let mut item = items
        .into_iter()
        .find(|i| max_texture_edge(Path::new(&i.model)).is_ok_and(|n| n > 512))
        .context("No oversized embedded texture")?;
    let source = PathBuf::from(&item.model);
    let original = fs::read(&source)?;
    let names = TextureEditor::entries(&source)?;
    let target = (0..names.len())
        .find(|&n| {
            TextureEditor::open_entry(&source, n).is_ok_and(|t| {
                let (w, h) = t.dimensions();
                w.max(h) > 512
            })
        })
        .unwrap();
    eprintln!("Replacement fixture {}|{}", source.display(), names[target]);
    item.build_embedded_limits
        .insert(names[target].clone(), 512);
    item.build_embedded_encoding.insert(
        names[target].clone(),
        Encoding {
            dimensions: Some([256, 384]),
            compression: Some(crate::pack::Compression::Dxt5),
            mip_levels: Some(3),
        },
    );
    item.textures.clear();
    let tmp = tempfile::tempdir()?;
    let out = crate::pack::export(tmp.path(), "embedded", true, &[item])?;
    let (result, _) = crate::pack::scan_paths(&[out], "female")?;
    let model = Path::new(&result[0].model);
    assert_eq!(TextureEditor::entries(model)?, names);
    for index in 0..names.len() {
        let result = TextureEditor::open_entry(model, index)?;
        if index == target {
            assert_eq!(result.dimensions(), (256, 384));
            assert_eq!(result.levels, 3);
            assert_eq!(
                result.file.buffers().read::<4>(result.descriptor + 88)?,
                *b"DXT5"
            );
        } else {
            let original_entry = TextureEditor::open_entry(&source, index)?;
            assert_eq!(result.dimensions(), original_entry.dimensions());
            assert!(result.image() == original_entry.image());
        }
    }
    assert_eq!(fs::read(&source)?, original);
    eprintln!(
        "{} embedded textures, one resized, remaining pixels unchanged, model maximum {} to {}, original unchanged",
        names.len(),
        max_texture_edge(&source)?,
        max_texture_edge(model)?
    );
    Ok(())
}

#[test]
fn live_image_reports_alpha_changes_along_opaque_strokes() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let source = temp.path().join("cutout.ytd");
    dictionary_fixture(&source, false, 32u32.to_le_bytes(), 32, 400)?;
    let mut ed = TextureEditor::open(&source)?;
    ed.original.fill(255);
    ed.original[(2, 0)][3] = 0;
    ed.paint([0., 0.], 0, [240, 40, 20, 255]);
    assert_eq!(ed.live_image(), (ed.image(), false));
    // Both endpoints are opaque. Only the middle of the segment fills the gap.
    assert!(ed.extend_stroke([0.5, 0.]));
    let (image, changed) = ed.live_image();
    assert!(changed);
    assert_eq!(image[(2, 0)][3], 255);
    assert_eq!(image, ed.image());
    assert!(!ed.live_image().1);
    assert!(ed.extend_stroke([0., 0.]));
    assert!(!ed.live_image().1);
    ed.restore([0.25, 0.], 0);
    let (image, changed) = ed.live_image();
    assert!(changed);
    assert_eq!(image[(2, 0)][3], 0);
    Ok(())
}

#[test]
fn live_image_matches_full_composite_for_translucent_and_restore_strokes() {
    let mut original = RgbaImage::new(32, 32);
    for (x, y, px) in original.enumerate_pixels_mut() {
        *px = Rgba([(x * 8) as u8, (y * 8) as u8, 120, 255]);
    }
    let mut ed = TextureEditor::for_test("test.ytd", original);
    ed.paint([0.2, 0.2], 4, [240, 40, 20, 128]);
    assert_eq!(ed.live_image(), (ed.image(), false));
    for pt in [[0.25, 0.25], [0.3, 0.3], [0.25, 0.25], [0.8, 0.8]] {
        assert!(ed.extend_stroke(pt));
        assert_eq!(ed.live_image(), (ed.image(), false));
    }
    ed.restore([0.22, 0.22], 3);
    assert_eq!(ed.live_image().0, ed.image());
    assert!(ed.extend_stroke([0.28, 0.28]));
    assert_eq!(ed.live_image().0, ed.image());
    assert!(ed.stroke_cache.as_ref().unwrap().resized_base.is_none());
    ed.undo();
    assert_eq!(ed.live_image().0, ed.image());
    assert!(ed.optimize());
    assert!(ed.optimize());
    ed.restore([0.25, 0.25], 2);
    assert!(ed.set_layer_opacity(3, 127));
    assert_eq!(ed.live_image().0, ed.image());
    assert_eq!(ed.live_image().0.dimensions(), (8, 8));
    assert!(ed.set_layer_visible(1, false));
    assert_eq!(ed.live_image().0.dimensions(), (16, 16));
    assert_eq!(ed.live_image().0, ed.image());
    ed.undo();
    assert_eq!(ed.live_image().0, ed.image());
    ed.redo();
    assert_eq!(ed.live_image().0, ed.image());
}
