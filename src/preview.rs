use anyhow::{Context, Result, ensure};
use glam::{Mat3, Vec2, Vec3};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    path::Path,
};

pub mod animation;
pub(crate) mod budget;
mod clipping;
mod exchange;
#[cfg(windows)]
mod gpu;
mod gpu_frame;
pub(crate) mod layer_cache;
pub(crate) mod legacy_mesh;
pub mod lighting;
pub mod material;
mod materials;
#[cfg(test)]
mod tangent_tests;
pub(crate) use materials::embedded_roles;
#[cfg(windows)]
mod orbit_bounds;
pub(crate) use materials::MapLibrary;
mod mips;
mod sampling;
mod shadow;
pub(crate) use shadow::GroundShadow;
#[cfg(windows)]
mod playback;
mod rig;
#[cfg(windows)]
pub use playback::PlaybackCache;
mod uv;
#[cfg(windows)]
pub mod worker;
use rig::{Rig, Skin};
pub use uv::MeshStats;
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeshHit {
    pub layer: usize,
    pub triangle: usize,
    pub vertices: [u32; 3],
    pub barycentric: [f32; 3],
    pub uv: Option<[f32; 2]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct UvMaterial {
    pub layer: usize,
    pub drawable: usize,
    pub shader: usize,
}

#[derive(Clone, Copy)]
pub enum Visibility {
    Toggle,
    Solo,
    All,
}

enum ViewportHit {
    Image([f32; 2]),
    Mesh(MeshHit),
}

#[cfg(windows)]
struct Projection<'a> {
    shadow: Option<(&'a mut Option<GroundShadow>, Option<shadow::Feet>)>,
    bounds: Option<&'a orbit_bounds::OrbitBounds>,
    points: &'a [Vec3],
    posed_framing: bool,
    depth_bounds: Option<(Vec3, Vec3)>,
    bones: &'a [[Vec3; 2]],
}

#[cfg(windows)]
#[derive(Clone, Copy)]
pub enum GpuOutput {
    #[cfg(test)]
    Rgba,
    Bgra,
    BgraWithFloor(Option<f32>),
}

/// Orthographic viewport camera. Pan is measured in fractions of the shorter
/// viewport side, with positive values moving the subject right and down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewportCamera {
    view: [f32; 3],
    pan: [f32; 2],
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TextureQuality {
    #[default]
    Stable,
    Adaptive,
    Original,
}
impl TextureQuality {
    pub fn next(self) -> Self {
        match self {
            Self::Stable => Self::Adaptive,
            Self::Adaptive => Self::Original,
            Self::Original => Self::Stable,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Stable => "Textures · Stable",
            Self::Adaptive => "Textures · Auto",
            Self::Original => "Textures · Original",
        }
    }
    fn limit(self, size: [usize; 2], zoom: f32, budget: u32) -> usize {
        let cap = if budget == 128 { 2048 } else { 4096 };
        match self {
            Self::Original => 0,
            Self::Stable => cap,
            Self::Adaptive if zoom > 2. => cap,
            Self::Adaptive => size[0].max(size[1]).next_power_of_two().clamp(512, cap),
        }
    }
}

impl ViewportCamera {
    pub fn orbit(mut self, radians: f32) -> Self {
        self.view[0] += radians;
        self
    }

    pub const fn new(view: [f32; 3], pan: [f32; 2]) -> Self {
        Self { view, pan }
    }

    fn valid(self) -> bool {
        self.view.into_iter().chain(self.pan).all(f32::is_finite) && self.view[2] > 0.
    }

    fn center(self, screen: Vec2) -> Vec2 {
        screen * 0.5 + Vec2::from(self.pan) * screen.min_element()
    }
}

const MAX_VIEWPORT_EDGE: usize = 4096;
const DEFAULT_PICK_SIZE: [usize; 2] = [800, 800];

fn valid_viewport([width, height]: [usize; 2]) -> bool {
    (1..=MAX_VIEWPORT_EDGE).contains(&width) && (1..=MAX_VIEWPORT_EDGE).contains(&height)
}

#[derive(Default, Clone)]
struct Section {
    end: usize,
    drawable: usize,
    shader: Option<usize>,
    hidden: bool,
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RenderMode {
    #[default]
    Lit,
    Unlit,
    Clay,
    Normals,
    Checker,
}

fn checker_color(uv: Vec2) -> [u8; 3] {
    let tile = (uv * 16.).floor();
    if (tile.x + tile.y).rem_euclid(2.) < 1. {
        [45, 65, 84]
    } else {
        [210, 225, 240]
    }
}

fn zoom_lod(zoom: f32) -> usize {
    if zoom >= 0.75 {
        0
    } else if zoom >= 0.45 {
        1
    } else if zoom >= 0.25 {
        2
    } else {
        3
    }
}

fn nearest_lod(levels: &[Option<usize>; 4], wanted: usize) -> Option<usize> {
    // Prefer finer geometry when the two nearest levels are equally close.
    (0..4)
        .filter(|&i| levels[i].is_some())
        .min_by_key(|i| i.abs_diff(wanted))
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Backdrop {
    #[default]
    Studio,
    Gray,
    White,
    Black,
}
impl Backdrop {
    pub fn next(self) -> Self {
        match self {
            Self::Studio => Self::Gray,
            Self::Gray => Self::White,
            Self::White => Self::Black,
            Self::Black => Self::Studio,
        }
    }
    pub fn rgb(self) -> u32 {
        match self {
            Self::Studio => 0x181818,
            Self::Gray => 0x808080,
            Self::White => 0xffffff,
            Self::Black => 0,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Studio => "Studio",
            Self::Gray => "Grey",
            Self::White => "White",
            Self::Black => "Black",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
pub struct LodStats {
    pub level: usize,
    pub vertices: usize,
    pub triangles: usize,
}

#[derive(Clone)]
pub struct Preview {
    // Identity of the immutable decode, before outfit and camera edits.
    decode_id: Option<u64>,
    stable_zoom_levels: u8,
    displayed_levels: u8,
    pub mode: RenderMode,
    vertices: Vec<[f32; 5]>,
    has_uv: Vec<bool>,
    normals: Vec<[f32; 3]>,
    // Optional Legacy float4 stream. A zero W marks an unavailable frame.
    tangents: Vec<[f32; 4]>,
    triangles: Vec<[u32; 3]>,
    sections: Vec<Section>,
    framing_mask: Vec<bool>,
    cutout_bounds: std::sync::Arc<[Vec3]>,
    cutout_envelope: Option<(Vec3, Vec3)>,
    pub selected_section: usize,
    texture: Option<Texture>,
    texture_override: bool,
    fallback_entry: Option<usize>,
    materials: Vec<materials::Material>,
    surfaces: Vec<materials::Surface>,
    pub highlight_missing: bool,
    missing_maps: std::collections::BTreeSet<String>,
    missing_diffuse: Option<String>,
    pub material_maps_enabled: bool,
    pub lighting: lighting::Lighting,
    parts: Vec<Preview>,
    rigs: Vec<Rig>,
    skin: Vec<Option<Skin>>,
    // Rigid props are positioned before the character skeleton is available.
    prop_bone: Option<&'static str>,
    pub pose_phase: Option<f32>,
    pub animation: Option<animation::AnimationClip>,
    pub animation_root_motion: bool,
    animation_uv_bindings: BTreeMap<UvMaterial, u16>,
    pub show_skeleton: bool,
    pub only_active: bool,
    pub(crate) between_garments: bool,
    pub(crate) highlight_intersections: bool,
    pub(crate) clipping_layers: Vec<Option<bool>>,
    pub(crate) clipping_names: Vec<String>,
    pub(crate) clipping_focus: Option<(usize, Option<usize>)>,
    crossing_frame: Option<(Vec3, f32, ViewportCamera)>,
    pub(crate) skin_surface: bool,
    garment_bounds: Option<(Vec3, Vec3)>,
    pub wireframe: bool,
    pub heel_offset: f32,
    pub fitting_floor: Option<f32>,
    pub hair_compression: f32,
    pub hair_layer: bool,
    pub shine_values: Vec<[f32; 2]>,
    pub shine_selection: Option<usize>,
    pub tint: [f32; 3],
}
pub(crate) struct ClippingTrack {
    pub layer: Option<usize>,
    pub partner: Option<usize>,
    pub frames: Vec<(Option<f32>, usize)>,
}

impl Default for Preview {
    fn default() -> Self {
        Self {
            stable_zoom_levels: 15,
            decode_id: None,
            displayed_levels: 0,
            vertices: vec![],
            has_uv: vec![],
            normals: vec![],
            tangents: vec![],
            triangles: vec![],
            sections: vec![],
            framing_mask: vec![],
            cutout_bounds: Default::default(),
            cutout_envelope: None,
            selected_section: 0,
            texture: None,
            texture_override: false,
            fallback_entry: None,
            materials: vec![],
            surfaces: vec![],
            mode: RenderMode::Lit,
            highlight_missing: false,
            missing_maps: Default::default(),
            missing_diffuse: None,
            material_maps_enabled: true,
            lighting: lighting::Lighting::default(),
            parts: vec![],
            rigs: vec![],
            skin: vec![],
            prop_bone: None,
            pose_phase: None,
            animation: None,
            animation_root_motion: false,
            animation_uv_bindings: BTreeMap::new(),
            show_skeleton: false,
            only_active: false,
            between_garments: false,
            highlight_intersections: false,
            clipping_layers: Vec::new(),
            clipping_names: Vec::new(),
            clipping_focus: None,
            crossing_frame: None,
            skin_surface: false,
            garment_bounds: None,
            wireframe: false,
            heel_offset: 0.,
            fitting_floor: None,
            hair_compression: 0.,
            hair_layer: false,
            shine_values: vec![],
            shine_selection: None,
            tint: [1.; 3],
        }
    }
}
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct MeshInspection([(usize, usize); 3]);
impl MeshInspection {
    pub(crate) fn embedded_size_warning(
        &self,
        limits: crate::audit::TextureLimits,
    ) -> Option<String> {
        let largest = &self.0;
        let warnings = largest
            .iter()
            .enumerate()
            .filter_map(|(role, &(w, h))| {
                let limit = limits.0[role];
                (w.max(h) > limit as usize)
                    .then(|| format!("Embedded {} {w}×{h} over {limit}px", MAP_NAMES[role]))
            })
            .collect::<Vec<_>>();
        (!warnings.is_empty()).then(|| warnings.join(" / "))
    }
}

pub(crate) struct Texture {
    pub(crate) mips: Vec<gpu_frame::Image>,
    pub(crate) thumbnail: std::sync::Mutex<Option<(usize, std::sync::Arc<Vec<u8>>)>>,
    pub(crate) w: usize,
    pub(crate) h: usize,
    pub(crate) data: std::sync::Arc<Vec<u8>>,
}

impl Clone for Texture {
    fn clone(&self) -> Self {
        Self {
            mips: self.mips.clone(),
            thumbnail: Default::default(),
            w: self.w,
            h: self.h,
            data: self.data.clone(),
        }
    }
}

// Legacy resource pages and vertex declarations adapted from vweapons-core.
pub(crate) fn page_size(flags: u32) -> u64 {
    let page_fields = [
        (27, 1),
        (26, 1),
        (25, 1),
        (24, 1),
        (17, 127),
        (11, 63),
        (7, 15),
        (5, 3),
        (4, 1),
    ];
    let pages: u64 = page_fields
        .iter()
        .enumerate()
        .map(|(index, (shift, mask))| u64::from((flags >> shift) & mask) << index)
        .sum();
    pages * (512 << (flags & 15))
}
pub(crate) struct Buffers<'a>(pub(crate) &'a [u8], pub(crate) usize);
impl Buffers<'_> {
    pub(crate) fn read<const N: usize>(&self, at: usize) -> Result<[u8; N]> {
        Ok(self
            .0
            .get(at..at + N)
            .context("Truncated model")?
            .try_into()?)
    }
    pub(crate) fn short(&self, at: usize) -> Result<usize> {
        Ok(u16::from_le_bytes(self.read(at)?) as usize)
    }
    fn word(&self, at: usize) -> Result<usize> {
        Ok(u32::from_le_bytes(self.read(at)?) as usize)
    }
    fn float(&self, at: usize) -> Result<f32> {
        let f = f32::from_le_bytes(self.read(at)?);
        ensure!(f.is_finite() && f.abs() < 1e12, "Invalid vertex");
        Ok(f)
    }
    pub(crate) fn ptr(&self, at: usize) -> Result<usize> {
        let addr = u64::from_le_bytes(self.read(at)?);
        let offset = (addr & 0x0fffffff) as usize;
        match addr >> 28 {
            5 if offset < self.1 => Ok(offset),
            6 if self.1 + offset < self.0.len() => Ok(self.1 + offset),
            _ => anyhow::bail!("Invalid drawable pointer"),
        }
    }
    pub(crate) fn list(&self, at: usize) -> Result<Vec<usize>> {
        let count = self.short(at + 8)?;
        ensure!(count <= 512, "Model list too large");
        let items = self.ptr(at)?;
        (0..count).map(|i| self.ptr(items + i * 8)).collect()
    }
}
pub(crate) struct AuditedResource {
    pub size: u64,
    pub hash: Option<[u8; 32]>,
    pub resource: Result<(Resource, [u8; 16])>,
    pub warning: Option<String>,
}

pub(crate) struct HashingReader<R> {
    inner: R,
    hasher: sha2::Sha256,
}

impl<R: Read> HashingReader<R> {
    pub(crate) fn new(inner: R) -> Self {
        use sha2::Digest;
        Self {
            inner,
            hasher: sha2::Sha256::new(),
        }
    }
    pub(crate) fn finalize(self) -> [u8; 32] {
        use sha2::Digest;
        self.hasher.finalize().into()
    }
}

impl<R: Read> Read for HashingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        use sha2::Digest;
        let n = {
            let _t = crate::profile::span("io.read");
            self.inner.read(buf)?
        };
        if n > 0 {
            let _t = crate::profile::span("sha.update");
            self.hasher.update(&buf[..n]);
        }
        Ok(n)
    }
}

pub(crate) const MAX_RESOURCE_BYTES: u64 = 256 << 20;
pub(crate) struct Resource(pub(crate) Vec<u8>, pub(crate) usize);
impl Resource {
    pub(crate) fn open(path: &Path) -> Result<Self> {
        Ok(Self::with_header(path)?.0)
    }
    pub(crate) fn with_header(path: &Path) -> Result<(Self, [u8; 16])> {
        Self::read_pages(path, false)
    }
    /// Metadata scans need only the system pages, never the GPU pixel payload.
    pub(crate) fn system_pages(path: &Path) -> Result<(Self, [u8; 16])> {
        Self::read_pages(path, true)
    }
    pub(crate) fn decode_audit(
        bytes: &[u8],
        header: [u8; 16],
        ext: &str,
    ) -> Result<(Self, [u8; 16])> {
        Self::inflate_audit(bytes, Some(bytes), header, ext)
    }

    fn inflate_audit(
        reader: impl Read,
        buffered: Option<&[u8]>,
        header: [u8; 16],
        ext: &str,
    ) -> Result<(Self, [u8; 16])> {
        let _t = crate::profile::span(if ext == "ytd" {
            "inflate.ytd"
        } else {
            "inflate.ydd"
        });
        let system = page_size(u32::from_le_bytes(header[8..12].try_into()?));
        let size = system + page_size(u32::from_le_bytes(header[12..].try_into()?));
        ensure!(system >= 64 && size <= MAX_RESOURCE_BYTES, "Invalid resource size");
        // Keep the streaming decoder's diagnostics for invalid input. Limit
        // eager allocation for small files claiming huge decompressed sizes.
        if let Some(bytes) = buffered.filter(|_| size <= 32 << 20) {
            thread_local! {
                static DECODER: std::cell::RefCell<libdeflater::Decompressor> =
                    std::cell::RefCell::new(libdeflater::Decompressor::new());
            }
            let mut data = vec![0; size as usize];
            if DECODER.with(|d| d.borrow_mut().deflate_decompress(bytes, &mut data))
                == Ok(data.len())
            {
                return Ok((Self(data, system as usize), header));
            }
        }
        let mut data = Vec::with_capacity(size as usize);
        {
            let buffered = std::io::BufReader::new(reader);
            flate2::read::DeflateDecoder::new(buffered)
                .take(size + 1)
                .read_to_end(&mut data)?;
        }
        ensure!(data.len() == size as usize, "Truncated resource");
        Ok((Self(data, system as usize), header))
    }
    pub(crate) fn stream_audited(
        file: std::fs::File,
        file_size: u64,
        ext: &str,
    ) -> Result<AuditedResource> {
        let header_time = crate::profile::span("header");
        let mut hasher = HashingReader::new(file);
        let mut header = [0; 16];
        hasher.read_exact(&mut header)?;
        ensure!(
            &header[..4] == b"RSC7" && file_size > 16,
            "Invalid Legacy RSC7 header or missing payload"
        );
        crate::audit::check_legacy_kind(&header, ext)?;
        if ext == "yld" {
            return Ok(AuditedResource {
                size: file_size,
                hash: None,
                resource: Err(anyhow::anyhow!("yld not decoded")),
                warning: None,
            });
        }
        drop(header_time);
        let decoded = Self::inflate_audit(&mut hasher, None, header, ext);
        let warning = crate::audit::check_legacy_decode(&header, &decoded, &mut hasher)?;
        let _t = crate::profile::span("digest.finish");
        let hash = if decoded.is_ok() {
            std::io::copy(&mut hasher, &mut std::io::sink())?;
            Some(hasher.finalize())
        } else {
            None
        };
        Ok(AuditedResource {
            size: file_size,
            hash,
            resource: decoded,
            warning,
        })
    }
    fn read_pages(path: &Path, system_only: bool) -> Result<(Self, [u8; 16])> {
        crate::progress::checkpoint()?;
        let mut file = std::fs::File::open(path)?;
        let mut header = [0; 16];
        file.read_exact(&mut header)?;
        ensure!(&header[..4] == b"RSC7", "Expected a Legacy RSC7 asset");
        let system = page_size(u32::from_le_bytes(header[8..12].try_into()?));
        let size = system + page_size(u32::from_le_bytes(header[12..].try_into()?));
        ensure!(system >= 64 && size <= MAX_RESOURCE_BYTES, "Invalid resource size");
        let expected = if system_only { system } else { size };
        let mut data = Vec::with_capacity(expected as usize);
        let pages = flate2::read::DeflateDecoder::new(std::io::BufReader::new(file))
            .take(if system_only { system } else { size + 1 });
        crate::progress::copy(pages, &mut data)?;
        ensure!(data.len() == expected as usize, "Truncated resource");
        Ok((Self(data, system as usize), header))
    }
    pub(crate) fn buffers(&self) -> Buffers<'_> {
        Buffers(&self.0, self.1)
    }
}
// Validate pixel ranges independently of allocating and decoding a preview.
enum StoredPixels<'a> {
    Blocks(crate::texture::Format, &'a [u8]),
    Rows {
        code: u8,
        stride: usize,
        bytes: &'a [u8],
    },
}

impl StoredPixels<'_> {
    fn decode(self, width: usize, rgba: &mut [u8]) -> Result<()> {
        // About 1 MiB per checkpoint. Only the last strip may end within a BC block.
        let rows = (262_144 / width).clamp(4, u16::MAX as usize) & !3;
        let strips = rgba.chunks_mut(rows * width * 4);
        match self {
            Self::Blocks(format, bytes) => {
                for (src, dst) in bytes.chunks(format.compressed_size(width, rows)).zip(strips) {
                    crate::progress::checkpoint()?;
                    format.decompress(src, width, dst.len() / (width * 4), dst)?;
                }
            }
            Self::Rows {
                code,
                stride,
                bytes,
            } => {
                for (src, dst) in bytes.chunks(stride * rows).zip(strips) {
                    crate::progress::checkpoint()?;
                    crate::texture::decode_rows(code, width, stride, src, dst);
                }
            }
        }
        Ok(())
    }
}

struct TextureLayout<'a> {
    w: usize,
    h: usize,
    pixels: StoredPixels<'a>,
    bounded: Buffers<'a>,
}

const MAP_NAMES: [&str; 3] = ["diffuse", "normal", "specular"];
pub(crate) fn texture_role(name: &str) -> usize {
    for token in name.split(['_', '.', '-']).rev() {
        match token {
            "diff" | "diffuse" | "albedo" => return 0,
            "norm" | "normal" | "nrm" | "bump" | "normalmap" | "bumpmap" => return 1,
            "spec" | "specular" | "specmap" | "specularmap" => return 2,
            _ => {}
        }
    }
    0
}
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct MapQuality {
    width: u16,
    height: u16,
    role: u8,
    missing: bool,
    invalid: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct TextureInspection(Vec<MapQuality>);
impl TextureInspection {
    pub(crate) fn valid_summary(&self) -> bool {
        self.cacheable() && self.0.iter().all(|m| {
            m.role < 3 && m.width > 0 && m.height > 0 && !m.invalid
        })
    }
    pub(crate) fn cacheable(&self) -> bool {
        // Bound the retained size even for unusually large dictionaries.
        self.0.len() <= 64
    }

    pub(crate) fn warning(&self, limits: crate::audit::TextureLimits) -> Option<(String, bool)> {
        let mut advice_only = true;
        let mut warnings = Vec::new();
        let mut count = 0;
        for (index, &MapQuality { width, height, role, missing, invalid }) in self.0.iter().enumerate() {
            let (w, h, role) = (usize::from(width), usize::from(height), usize::from(role));
            let limit = limits.0[role];
            let size = w.max(h);
            let mut reasons = Vec::new();
            if size > limit as usize {
                reasons.push(format!("{} over {limit}px", MAP_NAMES[role]));
            }
            if !w.is_power_of_two() || !h.is_power_of_two() {
                reasons.push("not power of two".into());
            }
            if missing {
                reasons.push("no mipmaps".into());
            } else if invalid {
                advice_only = false;
                reasons.push("invalid mipmaps".into());
            }
            if !reasons.is_empty() {
                count += 1;
                if count <= 3 {
                    warnings.push(format!(
                        "Entry {} · {w}×{h} · {}",
                        index + 1,
                        reasons.join(", ")
                    ));
                }
            }
        }
        if count > 3 {
            warnings.push(format!("{} more entries", count - 3));
        }
        (count > 0).then(|| (warnings.join(" / "), advice_only))
    }

}
impl Texture {
    #[cfg(test)]
    pub(crate) fn quality_warning(
        path: &Path,
        limits: impl Into<crate::audit::TextureLimits>,
    ) -> Result<Option<(String, bool)>> {
        let file = Resource::open(path)?;
        Self::quality_warning_from_resource(&file, limits)
    }
    #[cfg(test)]
    fn quality_warning_from_resource(
        file: &Resource,
        limits: impl Into<crate::audit::TextureLimits>,
    ) -> Result<Option<(String, bool)>> {
        Ok(Self::inspect_quality(file)?.warning(limits.into()))
    }

    pub(crate) fn inspect_quality(file: &Resource) -> Result<TextureInspection> {
        let b = file.buffers();
        let entries = b.list(0x30)?;
        ensure!(!entries.is_empty(), "Empty texture dictionary");
        let mut starts: Vec<usize> = entries
            .iter()
            .map(|&t| b.ptr(t + 112))
            .collect::<Result<_>>()?;
        starts.sort_unstable();
        starts.dedup();
        let mut maps = Vec::with_capacity(entries.len());
        for (index, &t) in entries.iter().enumerate() {
            let name = materials::texture_name(&b, t).unwrap_or_default();
            let role = texture_role(&name);
            let start = b.ptr(t + 112)?;
            let end = starts
                .get(starts.partition_point(|&addr| addr <= start))
                .copied()
                .unwrap_or(b.0.len());
            let TextureLayout { w, h, bounded, .. } = Self::layout_between(&b, t, start, end)
                .map_err(|e| anyhow::anyhow!("Entry {} · {e}", index + 1))?;
            let levels = usize::from(b.read::<1>(t + 93)?[0]).max(1);
            let size = w.max(h);
            maps.push(MapQuality {
                width: w as u16,
                height: h as u16,
                role: role as u8,
                missing: levels == 1 && size > 1,
                invalid: levels > size.ilog2() as usize + 1
                    || (levels > 1 && mips::validate(&bounded, t).is_err()),
            });
        }
        Ok(TextureInspection(maps))
    }

    fn load_at(path: &Path, entry: usize) -> Result<Self> {
        if is_image(path) {
            ensure!(entry == 0, "An image has only texture entry 0");
            let mut reader = image::ImageReader::open(path)?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(16384);
            limits.max_image_height = Some(16384);
            limits.max_alloc = Some(128 << 20);
            reader.limits(limits);
            let img = reader.decode()?;
            let (w, h) = (img.width() as usize, img.height() as usize);
            ensure!(w * h > 0 && w * h <= 16777216, "Unsupported texture size");
            return Ok(Self {
                w,
                h,
                data: img.into_rgba8().into_raw().into(),
                mips: Vec::new(),
                thumbnail: Default::default(),
            });
        }
        let file = Resource::open(path)?;
        let b = file.buffers();
        let entries = b.list(0x30)?;
        let t = *entries
            .get(entry)
            .with_context(|| format!("Texture entry {entry} is unavailable"))?;
        Self::from_descriptor(&b, t, entries.iter().copied())
    }

    fn from_descriptor(
        b: &Buffers<'_>,
        t: usize,
        descriptors: impl Iterator<Item = usize>,
    ) -> Result<Self> {
        let TextureLayout {
            w,
            h,
            pixels,
            bounded,
        } = Self::layout(b, t, descriptors)?;
        crate::progress::checkpoint()?;
        let mut data = vec![0; w * h * 4];
        pixels.decode(w, &mut data)?;
        // A broken lower level must never hide a valid base texture.
        let mips = mips::decode(&bounded, t).unwrap_or_default();
        crate::progress::checkpoint()?;
        Ok(Self {
            w,
            h,
            data: data.into(),
            mips: mips.into_iter().map(Into::into).collect(),
            thumbnail: Default::default(),
        })
    }

    fn layout<'a>(
        b: &Buffers<'a>,
        t: usize,
        descriptors: impl Iterator<Item = usize>,
    ) -> Result<TextureLayout<'a>> {
        let start = b.ptr(t + 112)?;
        let end = descriptors
            .filter_map(|i| b.ptr(i + 112).ok())
            .filter(|&addr| addr > start)
            .min()
            .unwrap_or(b.0.len());
        Self::layout_between(b, t, start, end)
    }

    fn layout_between<'a>(
        b: &Buffers<'a>,
        t: usize,
        start: usize,
        end: usize,
    ) -> Result<TextureLayout<'a>> {
        let bounded = Buffers(&b.0[..end], b.1);
        let b = &bounded;
        ensure!(t + 120 <= b.1, "Invalid texture descriptor");
        let w = b.short(t + 80)?;
        let h = b.short(t + 82)?;
        ensure!(w * h > 0 && w * h <= 16777216, "Unsupported texture size");
        ensure!(start >= b.1, "Invalid texture pixel page");
        let tag = b.read::<4>(t + 88)?;
        let Some(format) = crate::texture::legacy_format(tag)? else {
            let packed = w * crate::texture::raw_size(tag[0]);
            let stride = b.short(t + 86)?.max(packed);
            // The final row need not include trailing alignment padding.
            let len = (h - 1) * stride + packed;
            let bytes = b.0.get(start..start + len).context("Missing pixels")?;
            return Ok(TextureLayout {
                w,
                h,
                pixels: StoredPixels::Rows {
                    code: tag[0],
                    stride,
                    bytes,
                },
                bounded,
            });
        };
        let bytes =
            b.0.get(start..start + format.compressed_size(w, h))
                .context("Missing texture blocks")?;
        Ok(TextureLayout {
            w,
            h,
            pixels: StoredPixels::Blocks(format, bytes),
            bounded,
        })
    }
    fn filtered(&self, uv: Vec2, cutout: bool) -> glam::Vec4 {
        sampling::Level::base(self).filtered(uv, cutout)
    }
    fn diffuse_sample(&self, uv: Vec2) -> [u8; 4] {
        let exact = self.sample(uv);
        if exact[3] < 32 {
            return exact;
        }
        let sample = self.filtered(uv, true);
        let [r, g, b] = (sample.truncate() / sample.w.max(1e-6)).round().to_array();
        [r as u8, g as u8, b as u8, exact[3]]
    }
    fn sample(&self, uv: Vec2) -> [u8; 4] {
        // The fractional part can round to 1 for tiny negative coordinates.
        let wrapped = uv - uv.floor();
        let index = |value: f32, size: usize| {
            let i = (value * size as f32) as usize;
            if i >= size { i % size } else { i }
        };
        let offset = 4 * (index(wrapped.y, self.h) * self.w + index(wrapped.x, self.w));
        self.data[offset..offset + 4].try_into().unwrap()
    }
}
fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| matches!(x.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg"))
}

fn is_obj(path: &Path) -> bool {
    path.extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("obj"))
}

fn is_texture_asset(path: &Path) -> bool {
    is_image(path)
        || path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("ytd"))
}

fn drawable_lod(b: &Buffers<'_>, drawable: usize, level: usize) -> Result<Option<usize>> {
    let at = drawable + 0x50 + level * 8;
    if b.read::<8>(at)? == [0; 8] {
        return Ok(None);
    }
    let models = b.ptr(at)?;
    Ok((b.short(models + 8)? != 0).then_some(models))
}

/// Keep the template's buffers and rig intact but give every triangle zero
/// area. No source file is modified. This is not an asset redaction tool.
pub(crate) fn reserve_drawable(source: &Path, output: &Path) -> Result<()> {
    let (mut file, header) = Resource::with_header(source)?;
    ensure!(
        header[4..8] == 165u32.to_le_bytes(),
        "Select a Legacy YDD template."
    );
    let b = file.buffers();
    let mut spans = std::collections::BTreeSet::new();
    let mut total = 0usize;
    for drawable in b.list(0x30)? {
        for level in 0..4 {
            let Some(lod) = drawable_lod(&b, drawable, level)? else {
                continue;
            };
            for model in b.list(lod)? {
                for geo in b.list(model + 8)? {
                    crate::progress::checkpoint()?;
                    let vb = b.ptr(geo + 0x18)?;
                    let ib = b.ptr(geo + 0x38)?;
                    let count = b.word(ib + 8)?;
                    if count == 0 {
                        continue;
                    }
                    let start = b.ptr(ib + 0x10)?;
                    let end = start + count * 2;
                    ensure!(
                        b.word(vb + 0x18)? > 0
                            && start >= 64
                            && (start >= file.1 || end <= file.1)
                            && end <= file.0.len()
                            && count % 3 == 0,
                        "Invalid Legacy triangle buffer"
                    );
                    if spans.insert((start, end)) {
                        let vertices = b.word(vb + 0x18)?;
                        ensure!(
                            file.0[start..end]
                                .as_chunks::<2>()
                                .0
                                .iter()
                                .all(|pair| usize::from(u16::from_le_bytes([pair[0], pair[1]]))
                                    < vertices),
                            "Invalid triangle index"
                        );
                        total += count;
                    }
                    ensure!(total <= 16_000_000, "Drawable template is too large");
                }
            }
        }
    }
    ensure!(!spans.is_empty(), "The template has no triangles.");
    for (start, end) in spans {
        file.0[start..end].fill(0);
    }
    crate::texture::write_resource(output, &header, &file.0)
}

fn load_mesh_texture(texture: Option<&Path>, entry: usize) -> Result<Option<Texture>> {
    ensure!(
        texture.is_some() || entry == 0,
        "Texture entry requires a texture asset"
    );
    texture
        .map(|path| Texture::load_at(path, entry))
        .transpose()
}

/// A single garment's immutable source and decoded geometry for batch rendering.
pub(crate) struct Variations<'a> {
    model: &'a Path,
    source: Option<(Resource, [u8; 16])>,
    view: Option<Preview>,
}

impl<'a> Variations<'a> {
    pub(crate) fn new(model: &'a Path) -> Result<Self> {
        let source = if is_obj(model) || is_texture_asset(model) {
            None
        } else {
            Some(Resource::with_header(model)?)
        };
        Ok(Self {
            model,
            source,
            view: None,
        })
    }

    pub(crate) fn load(&mut self, texture: Option<&Path>) -> Result<&mut Preview> {
        let view = match &self.source {
            Some(source) => {
                Preview::load_resource::<false>(
                    source,
                    texture,
                    None,
                    0,
                    1.,
                    None,
                    self.view.take(),
                )?
                .0
            }
            None => Preview::load(self.model, texture)?,
        };
        Ok(self.view.insert(view))
    }
}

impl Preview {
    pub(crate) fn decoded_layers(&self) -> Option<Vec<u64>> {
        self.layers().map(|layer| layer.decode_id).collect()
    }
    pub fn has_geometry(&self) -> bool {
        !self.triangles.is_empty() || self.parts.iter().any(Self::has_geometry)
    }
    pub fn section_count(&self) -> usize {
        self.layers().map(|layer| layer.sections.len()).sum()
    }
    pub fn select_section(&mut self, hit: &MeshHit) {
        let Some(layer) = self.layers().nth(hit.layer) else {
            return;
        };
        let local = layer.sections.partition_point(|s| s.end <= hit.triangle);
        if local < layer.sections.len() {
            self.selected_section = self
                .layers()
                .take(hit.layer)
                .map(|l| l.sections.len())
                .sum::<usize>()
                + local;
        }
    }
    pub fn section_info(&self) -> Option<(String, bool)> {
        let mut i = self.selected_section;
        for (layer, part) in self.layers().enumerate() {
            if let Some(s) = part.sections.get(i) {
                let start = i.checked_sub(1).map_or(0, |j| part.sections[j].end);
                let shader = s
                    .shader
                    .map_or_else(|| "—".to_owned(), |id| (id + 1).to_string());
                return Some((
                    format!(
                        "Mesh {} / {} · Layer {} · Drawable {} · Shader {} · {} triangles",
                        self.selected_section + 1,
                        self.section_count(),
                        layer + 1,
                        s.drawable + 1,
                        shader,
                        s.end - start
                    ),
                    s.hidden,
                ));
            }
            i -= part.sections.len();
        }
        None
    }
    pub fn visibility(&mut self, mode: Visibility) {
        let selected = self.selected_section;
        for (index, s) in self
            .sections
            .iter_mut()
            .chain(self.parts.iter_mut().flat_map(|p| &mut p.sections))
            .enumerate()
        {
            match mode {
                Visibility::Toggle if index == selected => s.hidden = !s.hidden,
                Visibility::Solo => s.hidden = index != selected,
                Visibility::All => s.hidden = false,
                _ => {}
            }
        }
        self.update_framing_mask();
        for part in &mut self.parts {
            part.update_framing_mask();
        }
        if self.garment_bounds.is_some() {
            self.focus_garment(true);
        }
    }
    fn update_framing_mask(&mut self) {
        self.update_cutout_bounds();
        self.framing_mask.clear();
        if !self.sections.iter().any(|s| s.hidden) {
            return;
        }
        // Shared vertices still count if any visible triangle references them.
        self.framing_mask.resize(self.vertices.len(), false);
        let mut start = 0;
        for section in &self.sections {
            if !section.hidden {
                for &index in self.triangles[start..section.end].iter().flatten() {
                    self.framing_mask[index as usize] = true;
                }
            }
            start = section.end;
        }
    }
    fn framing_points<'a, T: 'a>(
        &'a self,
        points: impl Iterator<Item = T> + 'a,
    ) -> impl Iterator<Item = T> + 'a {
        points.enumerate().filter_map(|(i, p)| {
            (self.framing_mask.is_empty() || self.framing_mask[i]).then_some(p)
        })
    }
    fn use_cutout(&self, layer: &Self) -> bool {
        layer.cutout_envelope.is_some()
            && layer.hair_compression == 0.
            && layer.animation.is_none()
            && self.hair_compression == 0.
            && self.animation.is_none()
            && self.pose_phase.is_none()
            && self.fitting_floor.is_none()
    }
    fn framing_positions(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.visible_layers().flat_map(|layer| {
            let cutout = self.use_cutout(layer);
            layer
                .framing_points(layer.positions())
                .take(if cutout { 0 } else { usize::MAX })
                .chain(
                    layer
                        .cutout_bounds
                        .iter()
                        .take(if cutout { usize::MAX } else { 0 })
                        .map(|&p| p + Vec3::Z * layer.heel_offset),
                )
        })
    }

    fn diffuse_map(&self, surface: materials::Surface) -> Option<&Texture> {
        if self.texture_override {
            self.texture.as_ref()
        } else {
            surface
                .diffuse
                .map(|i| &self.materials[i].texture)
                .or(self.texture.as_ref())
        }
    }

    // Cache visible support points in model space so orbit, picking and CPU
    // exports share a pivot without reading rendered frames back from the GPU.
    fn update_cutout_bounds(&mut self) {
        self.cutout_bounds = Default::default();
        self.cutout_envelope = None;
        if self.triangles.is_empty() || self.triangles.len() > 250_000 {
            return;
        }
        let xyz = |[x, y, z, _, _]: [f32; 5]| Vec3::new(x, y, z);
        let (lo, hi) = self.vertices.iter().copied().map(xyz).fold(
            (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
            |(lo, hi), p| (lo.min(p), hi.max(p)),
        );
        let density = 512. / (hi - lo).max_element().max(1e-8);
        let mut used = vec![false; self.vertices.len()];
        let mut points = Vec::new();
        let mut budget = 2_000_000usize;
        let mut clipped = false;
        let (mut whole_min, mut whole_max) = (hi, lo);
        let mut sections = self.sections.iter();
        let mut section = sections.next();
        for (n, tri) in self.triangles.iter().enumerate() {
            if section.is_some_and(|s| n >= s.end) {
                section = sections.next();
            }
            if section.is_some_and(|s| s.hidden) {
                continue;
            }
            let ids = tri.map(|i| i as usize);
            let vertices = ids.map(|i| self.vertices[i]);
            let uv = vertices.map(|v| Vec2::new(v[3], v[4]));
            let map = self.diffuse_map(self.surfaces.get(n).copied().unwrap_or_default());
            let Some(tex) = map.filter(|t| uv.iter().any(|&p| t.sample(p)[3] < 32)) else {
                for i in ids {
                    used[i] = true;
                }
                continue;
            };
            clipped = true;
            let [a, b, c] = vertices.map(xyz);
            whole_min = whole_min.min(a).min(b).min(c);
            whole_max = whole_max.max(a).max(b).max(c);
            let edge = a.distance(b).max(b.distance(c)).max(c.distance(a));
            let steps = (edge * density).ceil().clamp(4., 512.) as usize;
            // Bound the work on pathological meshes. Fall back to full geometry.
            let samples = (steps + 1) * (steps + 2) / 2;
            if samples > budget || points.len() > 250_000 {
                return;
            }
            budget -= samples;
            // Extremes of each row suffice for every linear projection.
            let du = (uv[1] - uv[0]) / steps as f32;
            let dx = (b - a) / steps as f32;
            for row in 0..=steps {
                let v = row as f32 / steps as f32;
                let start = uv[0].lerp(uv[2], v);
                let visible = |&i: &usize| tex.sample(start + du * i as f32)[3] >= 32;
                let mut columns = 0..=steps - row;
                if let Some(left) = columns.find(visible) {
                    let p = a.lerp(c, v);
                    points.push(p + dx * left as f32);
                    if let Some(right) = columns.rfind(visible) {
                        points.push(p + dx * right as f32);
                    }
                }
            }
        }
        if clipped {
            points.extend(
                self.vertices
                    .iter()
                    .zip(used)
                    .filter(|(_, keep)| *keep)
                    .map(|(&v, _)| xyz(v)),
            );
            if !points.is_empty() {
                self.cutout_bounds = points.into();
                self.cutout_envelope = Some((whole_min, whole_max));
            }
        }
    }
    pub fn has_outfit_layers(&self) -> bool {
        !self.parts.is_empty()
    }
    fn layers(&self) -> impl Iterator<Item = &Self> + Clone {
        std::iter::once(self).chain(&self.parts)
    }
    fn visible_layers(&self) -> impl Iterator<Item = &Self> + Clone {
        self.layers()
            .take(if self.only_active { 1 } else { usize::MAX })
    }
    pub fn changes_detail(&self, zoom: f32) -> bool {
        self.stable_zoom_levels & (1 << zoom_lod(zoom)) == 0
    }
    pub fn auto_detail_label(&self) -> String {
        let levels = (0..4)
            .filter(|i| self.displayed_levels & (1 << i) != 0)
            .map(|i| i.to_string())
            .collect::<Vec<_>>();
        if levels.is_empty() {
            "Auto".into()
        } else {
            format!("Auto · {}", levels.join("/"))
        }
    }
    pub fn layer_limit_reached(&self) -> bool {
        self.parts.len() >= 31
    }
    /// Transform a local-space GTA V ped prop (`p_head`, `p_eyes`, `p_ears`, `p_lwrist`, etc.)
    /// into freemode ped world space using the exact anchor bone rest transform.
    pub fn apply_prop_anchor(&mut self, slot: &str) {
        // Preserve the exported six-decimal rest pose. These two axes have
        // different measured values, even though both are close to sqrt(1/2).
        const HEAD_XZ: f32 = 707_100.0 / 1_000_000.0;
        const HIP_XZ: f32 = 707_107.0 / 1_000_000.0;
        let Some((bone, pos, rot)) = (match slot {
            "p_head" | "p_eyes" | "p_ears" | "p_mouth" => Some((
                "SKEL_Head",
                Vec3::new(0.000000, 0.002916, 0.641670),
                glam::Quat::from_xyzw(HEAD_XZ, 0.003123, HEAD_XZ, 0.003104).normalize(),
            )),
            "p_lwrist" | "p_lhand" => Some((
                "SKEL_L_Hand",
                Vec3::new(0.489648, 0.041773, 0.011750),
                glam::Quat::from_xyzw(0.878381, -0.024155, -0.477169, 0.013122).normalize(),
            )),
            "p_rwrist" | "p_rhand" => Some((
                "SKEL_R_Hand",
                Vec3::new(-0.489648, 0.041774, 0.011751),
                glam::Quat::from_xyzw(-0.477170, 0.013122, 0.878381, -0.024155).normalize(),
            )),
            "p_ph_l_hand" => Some((
                "PH_L_Hand",
                Vec3::new(0.519230, 0.038782, -0.033846),
                glam::Quat::from_xyzw(0.878381, -0.024155, -0.477169, 0.013122).normalize(),
            )),
            "p_ph_r_hand" => Some((
                "PH_R_Hand",
                Vec3::new(-0.519231, 0.038783, -0.033846),
                glam::Quat::from_xyzw(-0.477170, 0.013122, 0.878381, -0.024155).normalize(),
            )),
            "p_hip" => Some((
                "SKEL_Pelvis",
                Vec3::new(0.000000, 0.007101, -0.018706),
                glam::Quat::from_xyzw(-HIP_XZ, 0.000000, HIP_XZ, 0.000000).normalize(),
            )),
            "p_lfoot" => Some((
                "SKEL_L_Foot",
                Vec3::new(0.158521, 0.058652, -0.907528),
                glam::Quat::from_xyzw(0.580393, -0.403911, -0.564133, 0.426327).normalize(),
            )),
            "p_rfoot" => Some((
                "SKEL_R_Foot",
                Vec3::new(-0.158522, 0.058652, -0.907528),
                glam::Quat::from_xyzw(-0.564132, 0.426328, 0.580393, -0.403911).normalize(),
            )),
            _ => None,
        }) else {
            return;
        };
        self.prop_bone = Some(bone);
        for v in &mut self.vertices {
            let p = rot * Vec3::new(v[0], v[1], v[2]) + pos;
            v[0] = p.x;
            v[1] = p.y;
            v[2] = p.z;
        }
        for n in &mut self.normals {
            let rn = (rot * Vec3::new(n[0], n[1], n[2])).normalize_or_zero();
            n[0] = rn.x;
            n[1] = rn.y;
            n[2] = rn.z;
        }
        for [x, y, z, _] in &mut self.tangents {
            let direction = rot * Vec3::new(*x, *y, *z);
            [*x, *y, *z] = direction.to_array();
        }
        self.update_cutout_bounds();
    }

    pub fn append(&mut self, mut other: Self) -> Result<()> {
        ensure!(
            !self.vertices.is_empty() && !other.vertices.is_empty(),
            "Select two meshes to combine"
        );

        ensure!(
            self.parts.len() + other.parts.len() <= 30
                && self
                    .layers()
                    .chain(other.layers())
                    .map(|l| l.vertices.len())
                    .sum::<usize>()
                    <= 2_000_000,
            "Outfit too large"
        );
        self.stable_zoom_levels &= other.stable_zoom_levels;
        self.displayed_levels |= other.displayed_levels;
        let layer_offset = self.parts.len() + 1;
        self.animation_uv_bindings.extend(
            std::mem::take(&mut other.animation_uv_bindings)
                .into_iter()
                .map(|(mut material, target)| {
                    material.layer += layer_offset;
                    (material, target)
                }),
        );
        let parts = std::mem::take(&mut other.parts);
        self.parts.push(other);
        self.parts.extend(parts);
        Ok(())
    }

    fn positions(&self) -> impl Iterator<Item = Vec3> + '_ {
        let top = if self.hair_compression == 0. {
            f32::INFINITY
        } else {
            self.vertices
                .iter()
                .map(|p| p[2])
                .fold(f32::NEG_INFINITY, f32::max)
        };
        self.vertices.iter().map(move |&[x, y, z, _, _]| {
            // Adjust the crown, keeping hair below the upper 12 cm in place.
            let compression =
                (z - top + 0.12).max(0.) * self.hair_compression.clamp(-1., 1.) * 0.85;
            Vec3::new(x, y, z + self.heel_offset - compression)
        })
    }

    fn tinted(tint: [f32; 3], mut color: [u8; 4]) -> [u8; 4] {
        for (ch, factor) in color.iter_mut().zip(tint) {
            *ch = (*ch as f32 * factor).round() as u8;
        }
        color
    }

    #[cfg(test)]
    pub fn save_png(&self, path: &Path, yaw: f32, pitch: f32, zoom: f32, size: u32) -> Result<()> {
        self.save_viewport_png(
            path,
            ViewportCamera::new([yaw, pitch, zoom], [0.; 2]),
            [size, size],
            true,
        )
    }

    pub fn save_viewport_png(
        &self,
        path: &Path,
        camera: ViewportCamera,
        size: [u32; 2],
        transparent: bool,
    ) -> Result<()> {
        self.save_with_background(path, camera, size, transparent, Backdrop::Studio)
    }
    pub fn save_with_background(
        &self,
        path: &Path,
        camera: ViewportCamera,
        size: [u32; 2],
        transparent: bool,
        background: Backdrop,
    ) -> Result<()> {
        let dimensions = size.map(|value| value as usize);
        ensure!(
            valid_viewport(dimensions),
            "Preview dimensions must be between 1 and 4096 pixels"
        );
        ensure!(camera.valid(), "Invalid viewport camera");
        let pixels = self.render_viewport(camera, dimensions);
        Self::write_png(path, size, pixels, transparent, background)
    }
    pub(crate) fn matte(pixels: &mut [u8], background: Backdrop) {
        let [_, r, g, b] = background.rgb().to_be_bytes();
        for pixel in pixels.as_chunks_mut::<4>().0 {
            let alpha = u16::from(pixel[3]);
            for (channel, background) in pixel.iter_mut().zip([r, g, b]) {
                *channel =
                    ((u16::from(*channel) * alpha + u16::from(background) * (255 - alpha) + 127)
                        / 255) as u8;
            }
            pixel[3] = 255;
        }
    }

    pub fn write_png(
        path: &Path,
        [width, height]: [u32; 2],
        mut pixels: Vec<u8>,
        transparent: bool,
        background: Backdrop,
    ) -> Result<()> {
        use image::ImageEncoder;
        ensure!(
            valid_viewport([width as usize, height as usize])
                && pixels.len() == width as usize * height as usize * 4,
            "Invalid pixel buffer"
        );
        if !transparent {
            Self::matte(&mut pixels, background);
        }
        let mut output = tempfile::NamedTempFile::new_in(
            path.parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new(".")),
        )?;
        image::codecs::png::PngEncoder::new(output.as_file_mut()).write_image(
            &pixels,
            width,
            height,
            image::ExtendedColorType::Rgba8,
        )?;
        output.persist(path)?;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn embedded_size_warning(
        &self,
        limits: crate::audit::TextureLimits,
    ) -> Option<String> {
        let mut largest = [(0usize, 0usize); 3];
        for layer in self.layers() {
            if layer.materials.is_empty() {
                continue;
            }
            for surface in &layer.surfaces {
                for (role, id) in [surface.diffuse, surface.normal, surface.specular]
                    .into_iter()
                    .enumerate()
                {
                    let Some(material) = id.and_then(|id| layer.materials.get(id)) else {
                        continue;
                    };
                    if !matches!(material.source, materials::Source::Embedded(_)) {
                        continue;
                    }
                    let t = &material.texture;
                    let (w, h) = largest[role];
                    if t.w.max(t.h) > w.max(h) {
                        largest[role] = (t.w, t.h);
                    }
                }
            }
        }
        MeshInspection(largest).embedded_size_warning(limits)
    }

    pub fn missing_clothing_diffuse(model: &Path) -> Result<Option<String>> {
        Ok(Self::load(model, None)?.missing_diffuse)
    }
    pub fn load(model: &Path, texture: Option<&Path>) -> Result<Self> {
        Self::load_at(model, texture, None, 0)
    }
    pub(crate) fn load_from_resource(resource: &(Resource, [u8; 16])) -> Result<MeshInspection> {
        let (mesh, sizes) = Self::load_resource::<true>(resource, None, None, 0, 1., None, None)?;
        let mut largest = [(0usize, 0usize); 3];
        for surface in mesh.surfaces {
            for (role, id) in [surface.diffuse, surface.normal, surface.specular]
                .into_iter()
                .enumerate()
            {
                if let Some(&(w, h)) = id.and_then(|i| sizes.get(i))
                    && w.max(h) > largest[role].0.max(largest[role].1)
                {
                    largest[role] = (w, h);
                }
            }
        }
        Ok(MeshInspection(largest))
    }

    pub(crate) fn load_body_texture(file: &Path) -> Result<()> {
        if file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("ytd"))
        {
            Texture::load_at(file, 0)?;
        } else {
            crate::texture::TextureEditor::variation_pixels(file)?;
        }
        Ok(())
    }

    /// Read the same geometry headers as the renderer without decoding each
    /// level's vertex arrays, materials or textures.
    pub fn lod_stats(model: &Path) -> Result<Vec<LodStats>> {
        if is_texture_asset(model) {
            return Ok(vec![]);
        }
        if is_obj(model) {
            let mesh = Self::load(model, None)?;
            return Ok(vec![LodStats {
                level: 0,
                vertices: mesh.vertices.len(),
                triangles: mesh.triangles.len(),
            }]);
        }
        let file = Resource::open(model)?;
        let b = file.buffers();
        let drawables = b.list(0x30)?;
        let mut rows = Vec::new();
        for level in 0..4 {
            let mut stats = LodStats {
                level,
                ..Default::default()
            };
            let mut present = false;
            for &drawable in &drawables {
                let Some(models) = drawable_lod(&b, drawable, level)? else {
                    continue;
                };
                present = true;
                for model in b.list(models)? {
                    for geometry in b.list(model + 8)? {
                        let vb = b.ptr(geometry + 0x18)?;
                        let ib = b.ptr(geometry + 0x38)?;
                        let indices = b.word(ib + 8)?;
                        ensure!(indices % 3 == 0, "Invalid index count in LOD {level}");
                        stats.vertices += b.word(vb + 0x18)?;
                        stats.triangles += indices / 3;
                    }
                }
            }
            if present {
                rows.push(stats);
            }
        }
        Ok(rows)
    }

    pub fn available_lods(model: &Path) -> Result<Vec<usize>> {
        if is_texture_asset(model) {
            return Ok(vec![]);
        }
        if is_obj(model) {
            return Ok(vec![0]);
        }
        let file = Resource::open(model)?;
        let b = file.buffers();
        let drawables = b.list(0x30)?;
        let mut lods = Vec::new();
        for i in 0..4 {
            for &drawable in &drawables {
                if drawable_lod(&b, drawable, i)?.is_some() {
                    lods.push(i);
                    break;
                }
            }
        }
        Ok(lods)
    }

    pub fn load_at(
        model: &Path,
        texture: Option<&Path>,
        lod: Option<usize>,
        entry: usize,
    ) -> Result<Self> {
        Self::load_with_maps(model, texture, lod, entry, 1., None)
    }

    pub fn load_with_maps(
        model: &Path,
        texture: Option<&Path>,
        lod: Option<usize>,
        entry: usize,
        zoom: f32,
        shared: Option<&MapLibrary>,
    ) -> Result<Self> {
        ensure!(lod.is_none_or(|i| i < 4), "LOD must be between 0 and 3");
        if is_obj(model) {
            ensure!(lod.is_none_or(|i| i == 0), "OBJ has only LOD 0");
            let mut preview = Self::load_obj(model, texture, entry)?;
            preview.fallback_entry = texture.map(|_| entry);
            return Ok(preview);
        }
        if is_texture_asset(model) {
            ensure!(lod.is_none(), "Texture assets have no LOD");
            return Ok(Self {
                texture: Some(Texture::load_at(model, entry)?),
                fallback_entry: Some(entry),
                ..Default::default()
            });
        }
        let resource = Resource::with_header(model)?;
        Ok(Self::load_resource::<false>(&resource, texture, lod, entry, zoom, shared, None)?.0)
    }

    pub(crate) fn quick_model(model: &Path) -> Result<(Self, usize)> {
        let resource = Resource::with_header(model)?;
        let (scene, _) = Self::load_resource::<false>(&resource, None, None, 0, 1., None, None)?;
        let maps = MapLibrary::nearby(model, &scene.missing_maps)?;
        if maps.count() == 0 {
            return Ok((scene, 0));
        }
        let before = scene.missing_maps.len();
        let (scene, _) =
            Self::load_resource::<false>(&resource, None, None, 0, 1., Some(&maps), Some(scene))?;
        let resolved = before.saturating_sub(scene.missing_maps.len());
        Ok((scene, resolved))
    }

    fn load_resource<const AUDIT: bool>(
        resource: &(Resource, [u8; 16]),
        texture: Option<&Path>,
        lod: Option<usize>,
        entry: usize,
        zoom: f32,
        shared: Option<&MapLibrary>,
        previous: Option<Self>,
    ) -> Result<(Self, Vec<(usize, usize)>)> {
        let (file, header) = resource;
        let b = file.buffers();
        let reuse = previous.is_some();
        // Audits validate every referenced scalar and index, but need just one
        // material per nonempty geometry, not a renderable mesh.
        let (mut vertex_count, mut triangle_count) = (0usize, 0usize);
        let mut mesh = if let Some(mut mesh) = previous {
            mesh.texture = None;
            mesh.materials.clear();
            mesh.surfaces.clear();
            mesh.missing_diffuse = None;
            mesh.missing_maps.clear();
            mesh
        } else {
            let shine_values = material::parameters(file, *header)
                .map(|(values, _)| values)
                .unwrap_or_default();
            Self {
                shine_selection: shine_values.windows(2).any(|v| v[0] != v[1]).then_some(0),
                shine_values,
                ..Default::default()
            }
        };
        ensure!(
            texture.is_some() || entry == 0,
            "Texture entry requires a texture asset"
        );
        let drawables = b.list(0x30)?;
        let mut textures = (header[4..8] == 165u32.to_le_bytes() && !texture.is_some_and(is_image))
            .then(|| materials::Catalog::new(file, &drawables, texture, entry, shared))
            .transpose()?;
        if AUDIT && let Some(catalog) = textures.as_mut() {
            catalog.audit_sizes = Some(Vec::new());
        }
        let mut shader_count = 0;
        for (drawable_index, drawable) in drawables.into_iter().enumerate() {
            crate::progress::checkpoint()?;
            let base = shader_count;
            if !mesh.shine_values.is_empty() {
                shader_count += b.list(b.ptr(drawable + 0x10)? + 0x10)?.len();
            }
            let shaders = if header[4..8] == 165u32.to_le_bytes() {
                materials::shaders(&b, drawable)
            } else {
                Vec::new()
            };
            let selected = if let Some(level) = lod {
                drawable_lod(&b, drawable, level)?
            } else {
                let mut levels = [None; 4];
                for (i, slot) in levels.iter_mut().enumerate() {
                    // A bad optional level must not hide a usable higher-resolution mesh.
                    *slot = drawable_lod(&b, drawable, i).unwrap_or(None);
                }
                let Some(level) = nearest_lod(&levels, zoom_lod(zoom)) else {
                    continue;
                };
                for wanted in 0..4 {
                    if nearest_lod(&levels, wanted) != Some(level) {
                        mesh.stable_zoom_levels &= !(1 << wanted);
                    }
                }
                mesh.displayed_levels |= 1 << level;
                levels[level]
            };
            let Some(lod_pointer) = selected else {
                continue;
            };
            let rig = if reuse || AUDIT {
                None
            } else {
                Rig::read(&b, drawable).ok().flatten().map(|rig| {
                    let index = mesh.rigs.len();
                    mesh.rigs.push(rig);
                    index
                })
            };
            for model in b.list(lod_pointer)? {
                for (geometry_index, geometry) in b.list(model + 8)?.into_iter().enumerate() {
                    crate::progress::checkpoint()?;
                    let shader = materials::shader_index(&b, model, geometry_index)
                        .and_then(|index| Some((index, shaders.get(index)?.as_ref()?)));
                    let mut surface = match (textures.as_mut(), shader) {
                        (Some(textures), Some((_, shader))) => {
                            textures.surface(&b, drawable, shader)
                        }
                        _ => materials::Surface::default(),
                    };
                    // Optional maps tolerate decode errors. Cancellation still aborts the scene.
                    crate::progress::checkpoint()?;
                    surface.shader_slot = materials::shader_index(&b, model, geometry_index)
                        .map(|i| base + i)
                        .filter(|&i| i < shader_count);
                    surface.uv_material = shader
                        .filter(|(_, shader)| shader.uv_animation)
                        .map(|(index, _)| (drawable_index, index));
                    let vb = b.ptr(geometry + 0x18)?;
                    let ib = b.ptr(geometry + 0x38)?;
                    let stride = b.short(vb + 8)?;
                    let count = b.word(vb + 0x18)?;
                    let indices = b.word(ib + 8)?;
                    if reuse {
                        // The same immutable resource and LOD already passed geometry validation.
                        mesh.surfaces
                            .extend(std::iter::repeat_n(surface, indices / 3));
                        continue;
                    }
                    let start = vertex_count;
                    ensure!(
                        stride >= 12
                            && start + count <= 400_000
                            && indices % 3 == 0
                            && triangle_count + indices / 3 <= 400_000,
                        "Invalid or oversized geometry"
                    );
                    // Some Legacy exporters populate only VertexBuffer.Data2.
                    let vertices = if b.read::<8>(vb + 0x10)? == [0; 8] {
                        b.ptr(vb + 0x20)?
                    } else {
                        b.ptr(vb + 0x10)?
                    };
                    let faces = b.ptr(ib + 0x10)?;
                    let decl = b.ptr(vb + 0x30)?;
                    let flags = b.word(decl)?;
                    let types = u64::from_le_bytes(b.read(decl + 8)?);
                    ensure!(
                        flags & 1 != 0 && types & 15 == 6,
                        "Unsupported position format"
                    );
                    let mut normal = None;
                    let mut weights = None;
                    let mut joints = None;
                    let mut uv = 0;
                    for k in 0..6 {
                        if flags & (1 << k) != 0 {
                            let kind = (types >> (4 * k)) & 15;
                            match (k, kind) {
                                (1, 8 | 9) => weights = Some(uv),
                                (2, 8 | 9) => joints = Some(uv),
                                (3, _) => normal = Some((uv, kind)),
                                _ => {}
                            }
                            uv += match kind {
                                1 | 2 | 8..=10 => 4,
                                3 | 5 => 8,
                                6 => 12,
                                7 => 16,
                                _ => anyhow::bail!("Unsupported vertex layout"),
                            };
                        }
                    }
                    let uv_type = if flags & 64 != 0 {
                        (types >> 24) & 15
                    } else {
                        0
                    };
                    ensure!(
                        uv + match uv_type {
                            5 => 8,
                            1 => 4,
                            _ => 0,
                        } <= stride,
                        "Invalid vertex stride"
                    );
                    // Optional trailing attributes must never prevent loading
                    // geometry whose position, normal and UV fields are valid.
                    let tangent = if !AUDIT && flags & (1 << 14) != 0 {
                        legacy_mesh::parse_declaration(flags as u32, types, stride)
                            .ok()
                            .and_then(|fields| fields.into_iter().find(|f| f.semantic == 14 && f.kind == 7))
                            .map(|field| field.offset)
                    } else {
                        None
                    };
                    if tangent.is_some() || !mesh.tangents.is_empty() {
                        mesh.tangents.resize(start + count, [0.; 4]);
                    }
                    let palette = if weights.is_some() && joints.is_some() {
                        let count = b.short(geometry + 0x72)?;
                        ensure!(count <= 4096, "Invalid bone palette");
                        if count == 0 {
                            Vec::new()
                        } else {
                            let at = b.ptr(geometry + 0x68)?;
                            (0..count)
                                .map(|i| b.short(at + i * 2).map(|id| id as u16))
                                .collect::<Result<Vec<_>>>()?
                        }
                    } else {
                        Vec::new()
                    };
                    for v in 0..count {
                        if v % 4096 == 0 {
                            crate::progress::checkpoint()?;
                        }
                        let p = vertices + v * stride;
                        let skin = match (weights, joints) {
                            (Some(weights), Some(joints)) => {
                                let weights = b.read::<4>(p + weights)?;
                                let bones = b.read::<4>(p + joints)?.map(|index| {
                                    if palette.is_empty() {
                                        u16::from(index)
                                    } else {
                                        palette.get(index as usize).copied().unwrap_or(u16::MAX)
                                    }
                                });
                                Some(Skin {
                                    rig,
                                    bones,
                                    weights,
                                })
                            }
                            _ => None,
                        };
                        let (u, t) = if uv_type == 5 {
                            (b.float(p + uv)?, b.float(p + uv + 4)?)
                        } else {
                            if uv_type == 1 {
                                let half = |at| -> Result<f32> {
                                    let f = half::f16::from_bits(b.short(at)? as u16).to_f32();
                                    ensure!(f.is_finite(), "Invalid UV");
                                    Ok(f)
                                };
                                (half(p + uv)?, half(p + uv + 2)?)
                            } else {
                                (0., 0.)
                            }
                        };
                        let n = match normal {
                            Some((n, 6 | 7)) => {
                                [b.float(p + n)?, b.float(p + n + 4)?, b.float(p + n + 8)?]
                            }
                            Some((n, 10)) => {
                                // RGBA8SNorm stores XYZ in the first three signed bytes.
                                let [x, y, z, _] = b.read::<4>(p + n)?;
                                [x, y, z].map(|component| (component as i8 as f32 / 127.).max(-1.))
                            }
                            _ => [0.; 3],
                        };
                        let point = [b.float(p)?, b.float(p + 4)?, b.float(p + 8)?, u, t];
                        if !AUDIT {
                            if let Some(offset) = tangent
                                && let Ok(bytes) = b.read::<16>(p + offset)
                            {
                                let t = bytes.as_chunks::<4>().0;
                                let [x, y, z, w] = std::array::from_fn(|i| f32::from_le_bytes(t[i]));
                                let len = Vec3::new(x, y, z).length_squared();
                                if len.is_finite() && len > 1e-8 && w.abs() == 1. {
                                    mesh.tangents[start + v] = [x, y, z, w];
                                }
                            }
                            mesh.skin.push(skin);
                            mesh.normals.push(n);
                            mesh.vertices.push(point);
                            mesh.has_uv.push(matches!(uv_type, 1 | 5));
                        }
                    }
                    for i in (0..indices).step_by(3) {
                        if i % (3 * 4096) == 0 {
                            crate::progress::checkpoint()?;
                        }
                        let mut tri = [0; 3];
                        for (k, id) in tri.iter_mut().enumerate() {
                            let local = b.short(faces + 2 * (i + k))?;
                            ensure!(local < count, "Invalid triangle index");
                            *id = (start + local) as u32;
                        }
                        if !AUDIT {
                            mesh.triangles.push(tri);
                            mesh.surfaces.push(surface);
                        }
                    }
                    vertex_count += count;
                    triangle_count += indices / 3;
                    if AUDIT && indices > 0 {
                        mesh.surfaces.push(surface);
                    }
                    if !AUDIT && indices > 0 {
                        mesh.sections.push(Section {
                            end: mesh.triangles.len(),
                            drawable: drawable_index,
                            shader: shader.map(|(index, _)| index),
                            hidden: false,
                        });
                    }
                }
            }
        }
        ensure!(
            if AUDIT {
                triangle_count > 0
            } else {
                !mesh.triangles.is_empty()
            },
            "{}",
            lod.map_or_else(
                || "Empty drawable".to_owned(),
                |i| format!("LOD {i} is unavailable or empty"),
            )
        );
        ensure!(
            AUDIT || mesh.surfaces.len() == mesh.triangles.len(),
            "Variation geometry mismatch"
        );
        if AUDIT {
            return Ok((
                mesh,
                textures.and_then(|c| c.audit_sizes).unwrap_or_default(),
            ));
        }
        if let Some(catalog) = textures {
            if mesh
                .surfaces
                .iter()
                .all(|surface| surface.diffuse.is_none())
            {
                mesh.texture = catalog.fallback()?;
            }
            if catalog.missing_diffuse.len() == 1 {
                mesh.missing_diffuse = catalog.missing_diffuse.into_iter().next().filter(|name| {
                    name.len() <= 127
                        && materials::variation_key(name).is_some()
                        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                });
            }
            mesh.missing_maps = catalog.missing;
            mesh.materials = catalog.materials;
        } else {
            mesh.texture = load_mesh_texture(texture, entry)?;
        }
        mesh.fallback_entry = mesh.texture.as_ref().map(|_| entry);
        crate::progress::checkpoint()?;
        mesh.update_cutout_bounds();
        Ok((mesh, Vec::new()))
    }
    pub fn uv_materials(&self) -> Vec<UvMaterial> {
        self.layers()
            .enumerate()
            .flat_map(|(layer, part)| {
                part.triangles
                    .iter()
                    .zip(&part.surfaces)
                    .filter_map(move |(triangle, surface)| {
                        let (drawable, shader) = surface.uv_material?;
                        triangle
                            .iter()
                            .all(|&i| part.has_uv.get(i as usize) == Some(&true))
                            .then_some(UvMaterial {
                                layer,
                                drawable,
                                shader,
                            })
                    })
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    pub fn animation_uv_binding(&self, material: UvMaterial) -> Option<u16> {
        self.animation_uv_bindings.get(&material).copied()
    }

    pub fn set_animation_uv_binding(
        &mut self,
        material: UvMaterial,
        target: Option<u16>,
    ) -> Result<()> {
        ensure!(
            self.uv_materials().contains(&material),
            "UV material is unavailable"
        );
        if let Some(target) = target {
            ensure!(
                self.animation
                    .as_ref()
                    .is_none_or(|clip| clip.uv_targets().contains(&target)),
                "UV target is unavailable in the current clip"
            );
            self.animation_uv_bindings.insert(material, target);
        } else {
            self.animation_uv_bindings.remove(&material);
        }
        Ok(())
    }

    pub fn animation_uv_compatible(&self, clip: &animation::AnimationClip) -> bool {
        clip.has_uv_tracks() && !self.uv_materials().is_empty()
    }

    pub fn animation_uv_matches(&self, clip: &animation::AnimationClip) -> bool {
        let targets = clip.uv_targets();
        self.uv_materials()
            .into_iter()
            .any(|material| self.uv_target(material, &targets).is_some())
    }

    fn uv_target(&self, material: UvMaterial, targets: &[u16]) -> Option<u16> {
        let explicit = self
            .animation_uv_binding(material)
            .filter(|target| targets.contains(target));
        explicit.or(match targets {
            [single] => Some(*single),
            _ => None,
        })
    }

    pub fn render(&self, yaw: f32, pitch: f32, zoom: f32, width: usize, height: usize) -> Vec<u8> {
        self.render_viewport(
            ViewportCamera::new([yaw, pitch, zoom], [0.; 2]),
            [width, height],
        )
    }

    pub fn render_viewport(&self, camera: ViewportCamera, size: [usize; 2]) -> Vec<u8> {
        if !camera.valid() || !valid_viewport(size) {
            return Vec::new();
        }
        self.draw(camera, size, None, None).0
    }

    pub fn image_fits_gpu(&self, [width, height]: [usize; 2], budget_mib: u32) -> bool {
        !self.vertices.is_empty()
            || self.texture.as_ref().is_some_and(|t| {
                // One RGBA target, depth and staging, plus the two-triangle plane.
                gpu_frame::mip_bytes(t.w, t.h) + width * height * 12 + 6 * std::mem::size_of::<gpu_frame::Vertex>()
                    <= (budget_mib as usize) << 20
            })
    }
    pub fn supports_acceleration(&self) -> bool {
        if self.vertices.is_empty() {
            return self.texture.as_ref().is_some_and(|t| t.w.max(t.h) <= 8192);
        }
        true
    }

    #[cfg(windows)]
    pub fn orbit_gpu(
        self: &std::sync::Arc<Self>,
        camera: ViewportCamera,
        size: [usize; 2],
        budget: u32,
        samples: u32,
        quality: TextureQuality,
        output: GpuOutput,
        shadow: Option<&mut Option<GroundShadow>>,
    ) -> Option<Result<(Vec<u8>, String)>> {
        use std::sync::{Arc, Mutex, Weak};
        if self.vertices.is_empty() || !camera.valid() || !valid_viewport(size) {
            return None;
        }
        let zoom = camera.view[2];
        let limit = self.streamed_limit(quality, size, zoom, budget);
        // Keeping a weak reference makes Arc::make_mut detach on edits and prevents
        // address reuse from identifying a different outfit as the resident scene.
        #[derive(Default)]
        struct OrbitPose {
            posed_framing: bool,
            bounds: Option<orbit_bounds::OrbitBounds>,
            contacts: std::sync::OnceLock<Option<shadow::Feet>>,
            bones: Vec<[Vec3; 2]>,
            depth_bounds: Option<(Vec3, Vec3)>,
        }
        let build = |need_pose: bool| -> Result<_> {
            let mut builder = gpu_frame::Builder::for_scene(self, size, limit, budget);
            builder.object_space = true;
            builder.reserve_triangles(self.visible_layers().map(|p| p.triangles.len()).sum());
            self.draw(
                ViewportCamera::new([0., 0., 1.], [0., 0.]),
                size,
                None,
                Some(&mut builder),
            );
            // Root motion and floor fitting retain the bind camera. Depth must
            // still cover the displaced mesh even if it leaves that box.
            let depth_bounds = if self.pose_phase.is_some() && builder.pose_points.is_empty() {
                builder.depth_bounds
            } else {
                None
            };
            // A posed resident frame is immutable, just like a static mesh.
            // Move its existing points into the same exact block accelerator.
            let posed_framing = !builder.pose_points.is_empty();
            let bounds = if !need_pose {
                // A worker can request a reupload of an already cached pose.
                None
            } else if builder.pose_points.is_empty() {
                orbit_bounds::OrbitBounds::new(self)
            } else {
                Some(orbit_bounds::OrbitBounds::build(std::mem::take(
                    &mut builder.pose_points,
                )))
            };
            let pose = Arc::new(OrbitPose {
                posed_framing,
                bounds,
                depth_bounds,
                contacts: Default::default(),
                bones: std::mem::take(&mut builder.bones),
            });
            let environment = builder.environment.take();
            let (mut frame, _) = builder.finish()?;
            ensure!(
                environment.is_none() || frame.textures.len() < 512,
                "No texture slot for HDR lighting"
            );
            let reserved = environment.as_ref().map_or(0, |env| env.resident_bytes());
            let restore = frame.fit_budget_reserved(budget, samples, reserved)?;
            frame.textures.extend(environment);
            Ok(((frame, restore), pose))
        };
        struct Resident {
            pose: Arc<OrbitPose>,
            scene: Weak<Preview>,
            limit: budget::Request,
            budget: u32,
            id: u64,
        }
        static LAST: Mutex<Vec<Resident>> = Mutex::new(Vec::new());
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let mut ready = None;
        let (id, pose) = {
            let mut last = LAST.lock().ok()?;
            let scene = Arc::downgrade(self);
            if let Some(i) = last
                .iter()
                .position(|r| r.scene.ptr_eq(&scene) && r.limit == limit && r.budget == budget)
            {
                let hit = last.remove(i);
                last.push(hit);
            } else {
                let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let pose = if self.show_skeleton || self.pose_phase.is_some() {
                    let (frame, pose) = match build(true) {
                        Ok(pair) => pair,
                        Err(e) => return Some(Err(e)),
                    };
                    ready = Some(frame);
                    pose
                } else {
                    Arc::new(OrbitPose {
                        bounds: orbit_bounds::OrbitBounds::new(self),
                        ..Default::default()
                    })
                };
                if last.len() == 2 {
                    last.remove(0);
                }
                last.push(Resident {
                    pose,
                    scene,
                    limit,
                    budget,
                    id,
                });
            }
            let cached = last.last()?;
            (cached.id, cached.pose.clone())
        };
        Some(self.project_resident(
            camera,
            size,
            Projection {
                shadow: shadow.map(|out| (out, *pose.contacts.get_or_init(|| self.shadow_feet()))),
                bounds: pose.bounds.as_ref(),
                points: &[],
                posed_framing: pose.posed_framing,
                depth_bounds: pose.depth_bounds,
                bones: &pose.bones,
            },
            output,
            |transform| {
                worker::orbit(
                    [size[0] as u32, size[1] as u32, samples, budget],
                    id,
                    transform,
                    || match ready {
                        Some(frame) => Ok(frame),
                        None => build(false).map(|(frame, _)| frame),
                    },
                )
            },
        ))
    }

    #[cfg(windows)]
    fn project_resident(
        &self,
        camera: ViewportCamera,
        size: [usize; 2],
        Projection {
            shadow,
            bounds,
            points,
            posed_framing,
            depth_bounds,
            bones,
        }: Projection<'_>,
        output: GpuOutput,
        render: impl FnOnce([[f32; 4]; 4]) -> Result<(Vec<u8>, String)>,
    ) -> Result<(Vec<u8>, String)> {
        let camera = self.crossing_camera(camera);
        let [yaw, pitch, zoom] = camera.view;
        let screen = Vec2::new(size[0] as f32, size[1] as f32);
        let rotation = Mat3::from_rotation_x(pitch) * Mat3::from_rotation_z(yaw);
        let (pivot, scale, min, max) = if let Some(bounds) = bounds {
            let (lo, hi) = bounds.project(rotation);
            self.fit_extents(rotation, screen, zoom, (bounds.min, bounds.max), (lo, hi))
        } else if points.is_empty() {
            self.camera_fit(rotation, screen, zoom)
        } else {
            self.fit_positions(rotation, screen, zoom, points.iter().copied())
        };
        let center = camera.center(screen);
        let sx = 2. * scale / screen.x;
        let sy = 2. * scale / screen.y;
        // Bound depth by the world box diagonal even when the fitting floor shifts the pivot.
        let fit = (pivot, scale, min, max);
        if let Some((out, contacts)) = shadow {
            *out = self.project_shadow(camera, screen, rotation, fit, contacts);
        }
        let bgra = matches!(output, GpuOutput::Bgra | GpuOutput::BgraWithFloor(_));
        let (min, max) = depth_bounds.unwrap_or((min, max));
        let sz = 0.98 / (max - min).length().max(1e-6);
        let rows = rotation.transpose();
        // Camera constant w carries inspection mode, wire overlay and GPUI channel order.
        let inspection = match self.mode {
            RenderMode::Clay => 1,
            RenderMode::Normals => 2,
            _ => 0,
        } | (u8::from(self.wireframe) << 2)
            | (u8::from(bgra) << 3);
        let transform = [
            (rows.x_axis * sx)
                .extend(2. * center.x / screen.x - 1. - pivot.x * sx)
                .to_array(),
            (rows.z_axis * sy)
                .extend(1. - 2. * center.y / screen.y - pivot.z * sy)
                .to_array(),
            (rows.y_axis * sz)
                .extend(0.5 - (rotation * ((min + max) * 0.5)).y * sz)
                .to_array(),
            [sx.recip(), sy.recip(), sz.recip(), f32::from(inspection)],
        ];
        let projected = || {
            bones.iter().map(|line| {
                line.map(|p| {
                    let v = (rotation * p - pivot) * scale;
                    center + Vec2::new(v.x, -v.z)
                })
            })
        };
        // A cached pose can have its own bounds without a separate point
        // slice. Keep the floor in bind space for both delivery paths.
        let grid_fit = || {
            if posed_framing {
                self.camera_fit(rotation, screen, zoom)
            } else {
                fit
            }
        };
        if worker::presenting() {
            if let GpuOutput::BgraWithFloor(pinned) = output {
                worker::overlay(self.floor_lines((rotation, center), grid_fit(), pinned), true);
            }
            worker::overlay(projected(), false);
        }
        render(transform).map(|(mut pixels, adapter)| {
            if pixels.is_empty() {
                return (pixels, adapter);
            }
            if !bones.is_empty() {
                let lines = projected();
                if bgra {
                    Self::draw_lines(&mut pixels, screen, lines, |pixel| {
                        pixel.copy_from_slice(&[64, 174, 255, 255])
                    });
                } else {
                    Self::overlay_skeleton(&mut pixels, screen, lines);
                }
            }
            if let GpuOutput::BgraWithFloor(pinned) = output {
                self.paint_floor(
                    &mut pixels,
                    screen,
                    (rotation, center),
                    grid_fit(),
                    pinned,
                    [156, 133, 103, 150],
                );
            }
            (pixels, adapter)
        })
    }

    #[cfg(windows)]
    pub fn accelerated(
        &self,
        camera: ViewportCamera,
        size: [usize; 2],
        budget_mib: u32,
        samples: u32,
        quality: TextureQuality,
    ) -> Result<(Vec<u8>, String)> {
        let (frame, lines, authored, total) =
            self.prepare_gpu_frame(camera, size, budget_mib, samples, quality)?;
        let expected = size[0] * size[1] * 4;
        let (mut pixels, adapter) = if frame.vertices.is_empty() {
            (vec![0; expected], "Empty frame".to_owned())
        } else {
            worker::render(frame)?
        };
        ensure!(pixels.len() == expected, "Unexpected GPU frame length");
        Self::overlay_skeleton(
            &mut pixels,
            Vec2::new(size[0] as f32, size[1] as f32),
            lines,
        );
        Ok((
            pixels,
            if total > 0 {
                format!("{adapter} · {authored}/{total} maps starting at a lower authored mip")
            } else {
                adapter
            },
        ))
    }

    #[cfg(windows)]
    fn prepare_gpu_frame(
        &self,
        camera: ViewportCamera,
        size: [usize; 2],
        budget_mib: u32,
        samples: u32,
        quality: TextureQuality,
    ) -> Result<(gpu_frame::Frame, Vec<[Vec2; 2]>, usize, usize)> {
        ensure!(valid_viewport(size) && camera.valid(), "Invalid viewport");
        ensure!(
            self.supports_acceleration() && self.image_fits_gpu(size, budget_mib),
            "CPU required for oversized images"
        );
        // Keep the original texels for image inspection and color picking.
        let limit = if self.vertices.is_empty() {
            budget::Request::default()
        } else {
            self.streamed_limit(quality, size, camera.view[2], budget_mib)
        };
        let mut builder = gpu_frame::Builder::for_scene(self, size, limit, budget_mib);
        builder.reserve_triangles(self.visible_layers().map(|part| part.triangles.len()).sum());
        self.draw(camera, size, None, Some(&mut builder));
        let (authored, total) = builder.texture_stats();
        let environment = builder.environment.take();
        let (mut frame, lines) = builder.finish()?;
        if let Some(environment) = environment {
            // Texture resizing would corrupt the packed floating-point data.
            ensure!(
                frame.textures.len() < 512,
                "No texture slot for HDR lighting"
            );
            frame.fit_budget_reserved(budget_mib, samples, environment.resident_bytes())?;
            frame.textures.push(environment);
        } else {
            frame.fit_budget(
                budget_mib,
                if self.vertices.is_empty() { 1 } else { samples },
            )?;
        }
        Ok((frame, lines, authored, total))
    }

    #[cfg(windows)]
    pub fn turntable_pair(
        &self,
        cameras: [ViewportCamera; 2],
        budget: u32,
        samples: u32,
        quality: TextureQuality,
    ) -> Result<[Vec<u8>; 2]> {
        let prepare = |camera| self.prepare_gpu_frame(camera, [512; 2], budget, samples, quality);
        let (a, lines_a, _, _) = prepare(cameras[0])?;
        let (b, lines_b, _, _) = prepare(cameras[1])?;
        ensure!(
            a.samples == b.samples
                && a.estimated_bytes(a.samples) + b.estimated_bytes(b.samples)
                    <= (budget as usize) << 20,
            "Use single frames under memory pressure"
        );
        let (mut first, _) = worker::render_pair(a, b)?;
        let mut second = first.split_off(512 * 512 * 4);
        Self::overlay_skeleton(&mut first, Vec2::splat(512.), lines_a);
        Self::overlay_skeleton(&mut second, Vec2::splat(512.), lines_b);
        Ok([first, second])
    }

    pub fn set_texture(&mut self, img: image::RgbaImage) {
        self.texture_override = true;
        self.texture = Self::image_texture(img);
        self.update_cutout_bounds();
    }

    pub fn set_texture_entry(
        &mut self,
        entry: usize,
        embedded: bool,
        img: image::RgbaImage,
    ) -> bool {
        self.set_texture_entry_checked(entry, embedded, img, true)
    }

    pub fn set_texture_entry_checked(
        &mut self,
        entry: usize,
        embedded: bool,
        img: image::RgbaImage,
        update_cutouts: bool,
    ) -> bool {
        let source = if embedded {
            materials::Source::Embedded(entry)
        } else {
            materials::Source::External(entry)
        };
        if let Some(material) = self
            .materials
            .iter_mut()
            .find(|material| material.source == source)
        {
            let Some(texture) = Self::image_texture(img) else {
                return false;
            };
            self.texture_override = false;
            material.texture = texture;
            if update_cutouts {
                self.update_cutout_bounds();
            }
            return true;
        }
        if !embedded && self.fallback_entry == Some(entry) {
            self.texture = Self::image_texture(img);
            self.texture_override = false;
            if update_cutouts {
                self.update_cutout_bounds();
            }
            return self.texture.is_some();
        }
        false
    }

    #[cfg(test)]
    pub fn pick_texture_uv(
        &self,
        yaw: f32,
        pitch: f32,
        zoom: f32,
        point: [f32; 2],
        entry: usize,
        embedded: bool,
    ) -> Option<[f32; 2]> {
        self.pick_viewport_texture_uv(
            ViewportCamera::new([yaw, pitch, zoom], [0.; 2]),
            DEFAULT_PICK_SIZE,
            point,
            entry,
            embedded,
        )
    }

    pub fn pick_viewport_texture_uv(
        &self,
        camera: ViewportCamera,
        size: [usize; 2],
        point: [f32; 2],
        entry: usize,
        embedded: bool,
    ) -> Option<[f32; 2]> {
        self.texture_hit(camera, size, point, entry, embedded)
            .map(|(uv, _)| uv)
    }

    pub fn pick_texture_color(
        &self,
        camera: ViewportCamera,
        size: [usize; 2],
        point: [f32; 2],
        entry: usize,
        embedded: bool,
    ) -> Option<[u8; 4]> {
        let (uv, texture) = self.texture_hit(camera, size, point, entry, embedded)?;
        Some(texture?.sample(Vec2::from(uv)))
    }

    fn texture_hit(
        &self,
        camera: ViewportCamera,
        size: [usize; 2],
        point: [f32; 2],
        entry: usize,
        embedded: bool,
    ) -> Option<([f32; 2], Option<&Texture>)> {
        let fallback = !embedded && self.fallback_entry == Some(entry);
        match self.pick_viewport(camera, size, point)? {
            ViewportHit::Image(uv) if fallback => Some((uv, self.texture.as_ref())),
            ViewportHit::Mesh(hit) if hit.layer == 0 => {
                let uv = hit.uv?.map(|value| value.rem_euclid(1.));
                let surface = self.surfaces.get(hit.triangle).copied().unwrap_or_default();
                let source = if embedded {
                    materials::Source::Embedded(entry)
                } else {
                    materials::Source::External(entry)
                };
                for index in [surface.diffuse, surface.normal, surface.specular]
                    .into_iter()
                    .flatten()
                {
                    let material = &self.materials[index];
                    if material.source == source {
                        return Some((uv, Some(&material.texture)));
                    }
                }
                (surface.diffuse.is_none() && fallback).then_some((uv, self.texture.as_ref()))
            }
            _ => None,
        }
    }

    pub fn image_preview(img: image::RgbaImage) -> Result<Self> {
        Ok(Self {
            texture: Some(Self::image_texture(img).context("Empty image")?),
            ..Default::default()
        })
    }
    fn image_texture(img: image::RgbaImage) -> Option<Texture> {
        (!img.is_empty()).then(|| Texture {
            mips: Vec::new(),
            thumbnail: Default::default(),
            w: img.width() as usize,
            h: img.height() as usize,
            data: img.into_raw().into(),
        })
    }

    pub fn missing_maps(&self) -> std::collections::BTreeSet<&str> {
        self.visible_layers()
            .flat_map(|part| part.missing_maps.iter().map(String::as_str))
            .collect()
    }
    pub fn material_map_counts(&self) -> [usize; 3] {
        let mut maps = [const { std::collections::BTreeSet::new() }; 3];
        for surface in &self.surfaces {
            for (entries, index) in
                maps.iter_mut()
                    .zip([surface.diffuse, surface.normal, surface.specular])
            {
                entries.extend(index);
            }
        }
        maps.map(|entries| entries.len())
    }

    #[cfg(test)]
    pub fn pick_uv(&self, yaw: f32, pitch: f32, zoom: f32, point: [f32; 2]) -> Option<[f32; 2]> {
        let camera = ViewportCamera::new([yaw, pitch, zoom], [0.; 2]);
        match self.pick_viewport(camera, DEFAULT_PICK_SIZE, point)? {
            ViewportHit::Image(uv) => Some(uv),
            ViewportHit::Mesh(hit) if hit.layer == 0 => hit
                .uv
                .map(|uv| uv.map(|coordinate| coordinate.rem_euclid(1.))),
            ViewportHit::Mesh(_) => None,
        }
    }

    pub fn pick_mesh(&self, yaw: f32, pitch: f32, zoom: f32, point: [f32; 2]) -> Option<MeshHit> {
        self.pick_viewport_mesh(
            ViewportCamera::new([yaw, pitch, zoom], [0.; 2]),
            DEFAULT_PICK_SIZE,
            point,
        )
    }

    pub fn pick_viewport_mesh(
        &self,
        camera: ViewportCamera,
        size: [usize; 2],
        point: [f32; 2],
    ) -> Option<MeshHit> {
        match self.pick_viewport(camera, size, point)? {
            ViewportHit::Mesh(hit) => Some(hit),
            ViewportHit::Image(_) => None,
        }
    }

    fn pick_viewport(
        &self,
        camera: ViewportCamera,
        size: [usize; 2],
        point: [f32; 2],
    ) -> Option<ViewportHit> {
        if !point.iter().all(|v| (0.0..1.0).contains(v)) || !camera.valid() || !valid_viewport(size)
        {
            return None;
        }
        let screen = Vec2::new(size[0] as f32, size[1] as f32);
        self.draw(camera, size, Some(Vec2::from(point) * screen), None)
            .1
    }

    fn posed_geometry(
        &self,
        part: &Self,
        phase: Option<f32>,
    ) -> (Vec<Vec<glam::Affine3A>>, Vec<Vec3>, Vec<Vec3>, Vec<Vec<(glam::Affine3A, Mat3)>>) {
        let swing = phase.map_or(0., |phase| (phase * std::f32::consts::TAU).sin());

        let globals: Vec<_> = if phase.is_some() || self.show_skeleton {
            part.rigs
                .iter()
                .map(|rig| {
                    if phase.is_none() {
                        return rig.inverse_bind.iter().map(|m| m.inverse()).collect();
                    }
                    rig.globals_with_clip(
                        swing,
                        phase.and(self.animation.as_ref()),
                        phase.unwrap_or(0.),
                        self.animation_root_motion,
                    )
                })
                .collect()
        } else {
            Vec::new()
        };
        let matrices: Vec<_> = if phase.is_some() {
            part.rigs
                .iter()
                .zip(&globals)
                .map(|(rig, globals)| rig.skin_matrices(globals))
                .collect()
        } else {
            Vec::new()
        };
        let (points, normals): (Vec<_>, Vec<_>) = part
            .positions()
            .zip(&part.normals)
            .enumerate()
            .map(|(i, (point, normal))| {
                let normal = Vec3::from(*normal);
                let (point, normal) = if let Some(skin) = part.skin.get(i).copied().flatten()
                    && let Some(rig) = skin.rig.and_then(|rig| matrices.get(rig))
                    && skin.mapped(&part.rigs)
                {
                    skin.transform(rig, point, normal)
                } else {
                    (point, normal)
                };
                (point, normal)
            })
            .unzip();
        (globals, points, normals, matrices)
    }

    fn authored_basis(
        &self,
        ids: [usize; 3],
        rotation: Mat3,
        matrices: &[Vec<(glam::Affine3A, Mat3)>],
    ) -> Option<[materials::TangentBasis; 3]> {
        let sign = self.tangents.get(ids[0])?[3];
        if sign.abs() != 1. {
            return None;
        }
        let corner = |id: usize| {
            let [x, y, z, w] = *self.tangents.get(id)?;
            if w != sign || self.has_uv.get(id) != Some(&true) {
                return None;
            }
            let normal = Vec3::from(*self.normals.get(id)?).try_normalize()?;
            let tangent = Vec3::new(x, y, z).try_normalize()?;
            let bitangent = normal.cross(tangent);
            if bitangent.length_squared() < 1e-8 {
                return None;
            }
            // Both surface axes are directions. Translation and the inverse
            // transpose used for normals must not affect their bone transforms.
            let bitangent = bitangent.normalize() * w;
            let (tangent, bitangent) = if let Some(skin) = self.skin.get(id).copied().flatten()
                && let Some(palette) = skin.rig.and_then(|rig| matrices.get(rig))
                && skin.mapped(&self.rigs)
            {
                let mut t = Vec3::ZERO;
                let mut b = Vec3::ZERO;
                let mut total = 0.;
                for (bone, weight) in skin.bones.into_iter().zip(skin.weights) {
                    if weight == 0 { continue; }
                    let transform = palette[bone as usize].0;
                    let weight = f32::from(weight);
                    t += transform.transform_vector3(tangent) * weight;
                    b += transform.transform_vector3(bitangent) * weight;
                    total += weight;
                }
                if total > 0. { (t / total, b / total) } else { (tangent, bitangent) }
            } else {
                (tangent, bitangent)
            };
            Some(materials::TangentBasis {
                tangent: rotation * tangent,
                bitangent: rotation * bitangent,
            })
        };
        Some([corner(ids[0])?, corner(ids[1])?, corner(ids[2])?])
    }

    fn draw(
        &self,
        camera: ViewportCamera,
        [width, height]: [usize; 2],
        pick: Option<Vec2>,
        mut gpu: Option<&mut gpu_frame::Builder>,
    ) -> (Vec<u8>, Option<ViewportHit>) {
        let camera = self.crossing_camera(camera);
        let [yaw, pitch, zoom] = camera.view;
        let mut hit = None;
        let mut mip_cache = sampling::Cache::default();
        let mut pixels = if pick.is_some() || gpu.is_some() {
            Vec::new()
        } else {
            vec![0; width * height * 4]
        };
        let screen = Vec2::new(width as f32, height as f32);
        let center = camera.center(screen);
        if self.vertices.is_empty() {
            if let Some(t) = &self.texture {
                let size = Vec2::new(t.w as f32, t.h as f32);
                let extent = size * (screen / size).min_element() * zoom;
                if let Some(builder) = gpu {
                    if let Err(error) = builder.image_plane(t, center, extent, self.tint) {
                        builder.error = Some(error);
                    }
                    return (pixels, hit);
                }
                if let Some(pt) = pick {
                    let uv = (pt - center) / extent + 0.5;
                    return (
                        pixels,
                        (uv.min_element() >= 0. && uv.max_element() < 1.)
                            .then_some(ViewportHit::Image(uv.to_array())),
                    );
                }
                for (i, p) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let uv = (Vec2::new((i % width) as f32, (i / width) as f32) + 0.5 - center)
                        / extent
                        + 0.5;
                    if uv.min_element() >= 0. && uv.max_element() < 1. {
                        p.copy_from_slice(&Self::tinted(self.tint, t.sample(uv)))
                    }
                }
            }
            return (pixels, hit);
        }
        let rotation = Mat3::from_rotation_x(pitch) * Mat3::from_rotation_z(yaw);
        let mut depth = vec![
            f32::INFINITY;
            if pick.is_some() || gpu.is_some() {
                1
            } else {
                width * height
            }
        ];
        let lighting = lighting::SceneLighting::new(&self.lighting, rotation);
        let bind = gpu.as_ref().is_some_and(|b| b.bind_mesh);
        let phase = self.pose_phase.filter(|phase| !bind && phase.is_finite());
        let prepare = |part: &Self| self.posed_geometry(part, phase);
        // Only fit an individual pose. Following every stride moves the camera.
        let fit_pose = phase.is_some()
            && !self.fixed_pose_camera()
            && self.visible_layers().any(|part| !part.rigs.is_empty());
        let detect = pick.is_none()
            && self.highlight_intersections
            && !self.clipping_layers.is_empty()
            && !self.only_active;
        let poses = if fit_pose || detect {
            self.visible_layers().map(prepare).collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let (pivot, scale, _, _) = if fit_pose {
            self.fit_positions(
                rotation,
                screen,
                zoom,
                self.visible_layers()
                    .zip(&poses)
                    .flat_map(|(part, (_, points, _, _))| part.framing_points(points.iter().copied())),
            )
        } else {
            self.camera_fit(rotation, screen, zoom)
        };
        let crossings = if detect {
            self.clipping_faces(poses.iter().map(|(_, points, _, _)| points.as_slice()))
        } else {
            Vec::new()
        };
        let mut poses = poses.into_iter();
        let animated_uv = phase
            .zip(self.animation.as_ref())
            .and_then(|(phase, clip)| {
                let targets = clip.uv_targets();
                if targets.is_empty() {
                    return None;
                }
                let rows = targets
                    .iter()
                    .map(|&target| (target, clip.uv_rows_for(target, phase)))
                    .collect::<BTreeMap<_, _>>();
                Some((targets, rows))
            });
        let object_space = gpu.as_ref().is_some_and(|builder| builder.object_space);
        let project = |p: Vec3| {
            if object_space {
                return Vec3::new(p.x, -p.z, p.y);
            }
            let v = (rotation * p - pivot) * scale;
            (center + Vec2::new(v.x, -v.z)).extend(v.y)
        };
        let mut skeleton = Vec::new();
        // HDR replaces the previous preset. Keep it only for Clear HDR.
        let material_preset = if self.lighting.panorama.is_some() {
            lighting::LightingPreset::Studio
        } else {
            self.lighting.preset
        };
        let light_color = material_preset.color();
        for (layer, part) in self.visible_layers().enumerate() {
            if layer == 1 && let Some(builder) = gpu.as_deref_mut() {
                builder.begin_outfit();
            }
            let tint = if self.mode == RenderMode::Lit {
                (Vec3::from(part.tint) * light_color).to_array()
            } else {
                [1.; 3]
            };
            // Bound retained snapshots to four layers of 64K vertices each.
            // Compare the vertices so edits and allocator reuse cannot hit stale data.
            struct PickLayer {
                key: (Mat3, Vec3, f32, Vec2, f32, f32),
                vertices: Vec<[f32; 5]>,
                projected: Vec<Vec3>,
                bounds: (Vec2, Vec2),
            }
            thread_local! {
                static PICK:std::cell::RefCell<[Option<std::rc::Rc<PickLayer>>;4]>=Default::default();
            }
            let simple = bind || (phase.is_none() && !self.show_skeleton);
            let project_layer = || part.positions().map(project).collect::<Vec<_>>();
            let rotate_normals = || {
                part.normals
                    .iter()
                    .map(|&n| rotation * Vec3::from(n))
                    .collect::<Vec<_>>()
            };
            let cached = if simple
                && pick.is_some()
                && layer < 4
                && part.vertices.len() <= 65536
            {
                Some(PICK.with_borrow_mut(|slots| {
                    let key = (
                        rotation,
                        pivot,
                        scale,
                        center,
                        part.hair_compression,
                        part.heel_offset,
                    );
                    let slot = &mut slots[layer];
                    if let Some(entry) = slot.as_ref()
                        && entry.key == key
                        && entry.vertices == part.vertices
                    {
                        return entry.clone();
                    }
                    let projected = project_layer();
                    let bounds = projected.iter().fold(
                        (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)),
                        |(lo, hi), v| (lo.min(v.truncate()), hi.max(v.truncate())),
                    );
                    let entry = std::rc::Rc::new(PickLayer {
                        key,
                        vertices: part.vertices.clone(),
                        projected,
                        bounds,
                    });
                    *slot = Some(entry.clone());
                    entry
                }))
            } else {
                None
            };
            let owned;
            let (globals, points, normals, matrices) = if let Some(ref entry) = cached {
                if let Some(pt) = pick
                    && (pt.cmplt(entry.bounds.0 - Vec2::splat(0.01)).any()
                        || pt.cmpgt(entry.bounds.1 + Vec2::splat(0.01)).any())
                {
                    continue;
                }
                (Vec::new(), &entry.projected, &[][..], Vec::new())
            } else if simple {
                owned = (
                    project_layer(),
                    if pick.is_some() { Vec::new() } else { rotate_normals() },
                );
                (Vec::new(), &owned.0, owned.1.as_slice(), Vec::new())
            } else {
                let (globals, mut points, mut normals, matrices) =
                    poses.next().unwrap_or_else(|| prepare(part));
                if fit_pose
                    && object_space
                    && let Some(builder) = gpu.as_deref_mut()
                {
                    builder
                        .pose_points
                        .extend(part.framing_points(points.iter().copied()));
                } else if object_space
                    && phase.is_some()
                    && let Some(builder) = gpu.as_deref_mut()
                {
                    let bounds = builder
                        .depth_bounds
                        .get_or_insert((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)));
                    for &p in &points {
                        bounds.0 = bounds.0.min(p);
                        bounds.1 = bounds.1.max(p);
                    }
                }
                for point in &mut points {
                    *point = project(*point);
                }
                if pick.is_none() {
                    for normal in &mut normals {
                        *normal = rotation * *normal;
                    }
                }
                owned = (points, normals);
                (globals, &owned.0, owned.1.as_slice(), matrices)
            };
            if self.show_skeleton && pick.is_none() {
                for (rig, transforms) in part.rigs.iter().zip(&globals) {
                    for (index, bone) in rig.bones.iter().enumerate() {
                        if let Some(parent) = bone.parent {
                            let line = [
                                transforms[index].translation.into(),
                                transforms[parent].translation.into(),
                            ];
                            if object_space && let Some(builder) = gpu.as_deref_mut() {
                                builder.bones.push(line);
                            } else {
                                skeleton.push(line.map(|p| project(p).truncate()));
                            }
                        }
                    }
                }
            }
            let mut sections = part.sections.iter();
            let mut section = sections.next();
            for (triangle, tri) in part.triangles.iter().enumerate() {
                if section.is_some_and(|s| triangle >= s.end) {
                    section = sections.next();
                }
                if section.is_some_and(|s| s.hidden) {
                    continue;
                }
                let ids = tri.map(|i| i as usize);
                let [a, b, c] = ids.map(|i| points[i]);
                if let Some(pt) = pick
                    && (pt.x < a.x.min(b.x).min(c.x) - 0.01
                        || pt.x > a.x.max(b.x).max(c.x) + 0.01
                        || pt.y < a.y.min(b.y).min(c.y) - 0.01
                        || pt.y > a.y.max(b.y).max(c.y) + 0.01)
                {
                    continue;
                }
                let ab = b - a;
                let ac = c - a;
                let area = ab.truncate().perp_dot(ac.truncate());
                if !object_space && area.abs() < 0.001 {
                    continue;
                }
                let lo = a.min(b).min(c).truncate().max(Vec2::ZERO).floor();
                let hi = a.max(b).max(c).truncate().min(screen).ceil();
                if !object_space && (hi.x <= lo.x || hi.y <= lo.y) {
                    continue;
                }
                if let Some(pt) = pick
                    && (pt.cmplt(lo).any() || pt.cmpge(hi).any())
                {
                    continue;
                }
                let surface = part.surfaces.get(triangle).copied().unwrap_or_default();
                let map = |index: Option<usize>| index.map(|i| &part.materials[i].texture);
                let texture = part.diffuse_map(surface);
                let crossing = crossings
                    .get(layer)
                    .and_then(|m| m.get(triangle))
                    .copied()
                    .unwrap_or(false);
                let missing = crossing
                    || (self.highlight_missing && self.mode == RenderMode::Lit && surface.missing);
                // Crossing and missing-map colours are diagnostic, even on
                // black-tinted garments or under strongly coloured lighting.
                let tint = if missing { [1.; 3] } else { tint };
                let advanced = pick.is_none()
                    && !missing
                    && self.mode == RenderMode::Lit
                    && self.material_maps_enabled
                    && !part.texture_override;
                let normal_map = advanced.then(|| map(surface.normal)).flatten();
                let specular_map = advanced.then(|| map(surface.specular)).flatten();
                // Editable parameters override the authored pair, but must obey
                // the same material switch as non-editable shaders.
                let mixed_skin = if advanced && surface.mixed_skin && !part.skin_surface
                    && material_preset != lighting::LightingPreset::Game && specular_map.is_some()
                {
                    self.lighting.skin_highlights
                } else {
                    lighting::SkinHighlights::Original
                };
                let shine = if advanced {
                    surface.shader_slot
                        .and_then(|idx| part.shine_values.get(idx).copied())
                        .or(surface.shine)
                        .and_then(|shine| {
                            use lighting::{LightingPreset, SkinHighlights};
                            let skin = part.skin_surface && material_preset != LightingPreset::Game;
                            if skin && self.lighting.skin_highlights == SkinHighlights::Matte {
                                return None;
                            }
                            Some(material_preset.surface_shine(
                                shine, skin && self.lighting.skin_highlights == SkinHighlights::Soft,
                            ))
                        })
                } else {
                    None
                };
                let uv = ids.map(|i| Vec2::new(part.vertices[i][3], part.vertices[i][4]));
                let rows = animated_uv.as_ref().and_then(|(targets, rows)| {
                    let (drawable, shader) = surface.uv_material?;
                    let target = self.uv_target(
                        UvMaterial {
                            layer,
                            drawable,
                            shader,
                        },
                        targets,
                    )?;
                    rows.get(&target)
                });
                let uv = if let Some(&[u, v]) = rows
                    && ids.iter().all(|&i| part.has_uv.get(i) == Some(&true))
                {
                    uv.map(|coord| {
                        let homogeneous = coord.extend(1.);
                        Vec2::new(u.dot(homogeneous), v.dot(homogeneous))
                    })
                } else {
                    uv
                };
                let barycentric = |pixel: Vec2| {
                    let d = pixel - a.truncate();
                    let u = d.perp_dot(ac.truncate()) / area;
                    let v = ab.truncate().perp_dot(d) / area;
                    [1. - u - v, u, v]
                };
                // Picking needs only frontmost coverage, never filtered RGB or lighting.
                if let Some(pt) = pick {
                    let [w, u, v] = barycentric(pt);
                    if u.min(v).min(w) < 0. {
                        continue;
                    }
                    let z = a.z * w + b.z * u + c.z * v;
                    if z >= depth[0] {
                        continue;
                    }
                    let tex_coord = uv[0] * w + uv[1] * u + uv[2] * v;
                    if texture.is_some_and(|t| t.sample(tex_coord)[3] < 32) {
                        continue;
                    }
                    depth[0] = z;
                    hit = Some(ViewportHit::Mesh(MeshHit {
                        layer,
                        triangle,
                        vertices: *tri,
                        barycentric: [w, u, v],
                        uv: ids.iter().all(|&i| part.has_uv.get(i) == Some(&true))
                            .then_some(tex_coord.to_array()),
                    }));
                    continue;
                }
                let to_view = |v: Vec3| Vec3::new(v.x, v.z, -v.y);
                let face = to_view(ab.cross(ac)).normalize_or_zero();
                let side = if !object_space && face.y > 0. {
                    -1.
                } else {
                    1.
                };
                let normals = ids.map(|i| normals[i].try_normalize().unwrap_or(face) * side);
                let authored = if normal_map.is_some()
                    && rows.is_none() && part.hair_compression == 0.
                {
                    part.authored_basis(ids, rotation, &matrices)
                } else {
                    None
                };
                let basis = if normal_map.is_some() {
                    authored.or_else(|| {
                        materials::TangentBasis::new(
                            uv[1] - uv[0],
                            uv[2] - uv[0],
                            to_view(ab),
                            to_view(ac),
                        )
                        .map(|frame| [frame; 3])
                    })
                } else {
                    None
                };
                let checker = !crossing
                    && self.mode == RenderMode::Checker
                    && ids.iter().all(|&i| part.has_uv.get(i) == Some(&true));
                // Keep the original texture for alpha clipping and picking in every mode.
                // A narrow reflection can lie entirely between vertices on curved
                // metal or skin, even without a normal or specular texture.
                let pixel_light = self.mode == RenderMode::Lit
                    && !missing
                    && (basis.is_some()
                        || specular_map.is_some()
                        || shine.is_some_and(|[amount, _]| amount > 0.));
                let vertex_light = !pixel_light
                    && gpu.is_some()
                    && !missing
                    && ((self.mode == RenderMode::Lit
                        && (lighting.panorama.is_none() || object_space))
                        || (object_space
                            && self.mode == RenderMode::Clay
                            && lighting.panorama.is_some()));
                let shade = if vertex_light || pixel_light {
                    [lighting::LightSample {
                        diffuse: Vec3::ZERO,
                        highlight: Vec3::ZERO,
                    }; 3]
                } else {
                    normals.map(|normal| {
                        let solid = |rgb| lighting::LightSample {
                            diffuse: Vec3::ZERO,
                            highlight: rgb,
                        };
                        match self.mode {
                            _ if crossing => solid(Vec3::new(255., 48., 10.)),
                            RenderMode::Lit if missing => solid(Vec3::new(255., 35., 165.)),
                            RenderMode::Lit => lighting.shade(normal, shine),
                            RenderMode::Unlit => lighting::LightSample {
                                diffuse: Vec3::ONE,
                                highlight: Vec3::ZERO,
                            },
                            RenderMode::Clay => solid(lighting.shade(normal, None).diffuse * 205.),
                            RenderMode::Normals => solid((normal * side + Vec3::ONE) * 127.5),
                            RenderMode::Checker => solid(Vec3::new(255., 48., 64.)),
                        }
                    })
                };
                if let Some(builder) = gpu.as_deref_mut() {
                    if builder.bind_mesh {
                        let slot = surface
                            .uv_material
                            .filter(|_| {
                                !builder.uv_targets.is_empty()
                                    && ids.iter().all(|&i| part.has_uv.get(i) == Some(&true))
                            })
                            .and_then(|(drawable, shader)| {
                                self.uv_target(
                                    UvMaterial {
                                        layer,
                                        drawable,
                                        shader,
                                    },
                                    &builder.uv_targets,
                                )
                            })
                            .and_then(|target| builder.uv_targets.binary_search(&target).ok())
                            .map_or(0, |i| (i + 1) as u32);
                        builder
                            .corners
                            .extend(ids.map(|index| (layer, index, slot)));
                    }
                    if let Err(error) = builder.triangle(
                        [a, b, c],
                        uv,
                        shade,
                        tint,
                        gpu_frame::Material {
                            diagnostic: missing,
                            skin_basis: bind && authored.is_some(),
                            vertex_light,
                            pixel_light,
                            checker,
                            texture,
                            normal_map,
                            specular_map,
                            mixed_skin,
                            normals,
                            basis,
                            surface,
                            shine,
                            lighting: &lighting,
                        },
                        self.wireframe,
                    ) {
                        builder.error = Some(error);
                        return (pixels, None);
                    }
                    continue;
                }
                // Orthographic projection gives a constant UV footprint over
                // each triangle. Picking always inspects the source texel.
                let [diffuse, bump, gloss] = mip_cache.filters(
                    [texture, normal_map, specular_map], uv, ab.truncate(), ac.truncate(), area, false
                );
                let edge_scale = self.wireframe.then(|| [
                    ac.truncate().length_recip(),
                    ab.truncate().length_recip(),
                    (c - b).truncate().length_recip(),
                ]);
                for y in lo.y as usize..hi.y as usize {
                    for x in lo.x as usize..hi.x as usize {
                        let [w, u, v] = barycentric(Vec2::new(x as f32 + 0.5, y as f32 + 0.5));
                        if u.min(v).min(w) < 0. {
                            continue;
                        }
                        let idx = y * width + x;
                        let z = a.z * w + b.z * u + c.z * v;
                        if z >= depth[idx] {
                            continue;
                        }
                        let tex_coord = uv[0] * w + uv[1] * u + uv[2] * v;
                        let mut color =
                            diffuse.map_or([198, 208, 222, 255], |t| t.diffuse(tex_coord));
                        if color[3] < 32 {
                            continue;
                        }
                        depth[idx] = z;
                        let intensity = if pixel_light {
                            let interpolated = normals[0] * w + normals[1] * u + normals[2] * v;
                            let normal = interpolated.try_normalize().unwrap_or(face * side);
                            let normal = match (bump, basis) {
                                (Some(texture), Some([a, b, c])) => {
                                    let frame = materials::TangentBasis {
                                        tangent: a.tangent * w + b.tangent * u + c.tangent * v,
                                        bitangent: a.bitangent * w + b.bitangent * u + c.bitangent * v,
                                    };
                                    frame.normal(normal, texture.sample(tex_coord), surface.bumpiness)
                                }
                                _ => normal,
                            };
                            let shine = shine.map(|values| {
                                gloss.map_or(values, |texture| {
                                    let sample = texture.sample(tex_coord);
                                    let mut response = surface.highlight(values, sample);
                                    response[0] *= materials::skin_gain(sample, mixed_skin);
                                    response
                                })
                            });
                            lighting.shade(normal, shine)
                        } else {
                            lighting::LightSample {
                                diffuse: shade[0].diffuse * w
                                    + shade[1].diffuse * u
                                    + shade[2].diffuse * v,
                                highlight: shade[0].highlight * w
                                    + shade[1].highlight * u
                                    + shade[2].highlight * v,
                            }
                        };
                        let lit = Vec3::new(
                            f32::from(color[0]),
                            f32::from(color[1]),
                            f32::from(color[2]),
                        ) * intensity.diffuse
                            + intensity.highlight;
                        color[..3].copy_from_slice(&lit.to_array().map(|value| value as u8));
                        if checker {
                            color[..3].copy_from_slice(&checker_color(tex_coord));
                        } else {
                            color = Self::tinted(tint, color);
                        }
                        if let Some([su, sv, sw]) = edge_scale {
                            let edge = (u * su)
                                .min(v * sv)
                                .min(w * sw)
                                * area.abs();
                            if edge < 1.12 {
                                let t = (edge - 0.12).clamp(0., 1.);
                                let alpha = 0.88 * (1. - t * t * (3. - 2. * t));
                                for (channel, target) in color.iter_mut().zip([35., 210., 240.]) {
                                    *channel = (*channel as f32 * (1. - alpha) + target * alpha)
                                        .round()
                                        as u8;
                                }
                            }
                        }
                        color[3] = 255;
                        pixels[idx * 4..idx * 4 + 4].copy_from_slice(&color);
                    }
                }
            }
        }
        if let Some(builder) = gpu {
            builder.skeleton = skeleton;
        } else {
            Self::overlay_skeleton(&mut pixels, screen, skeleton);
        }
        (pixels, hit)
    }

    // Visual calibration only. YMT stores the original expression, not metres.
    const HEEL_SCALE: f32 = 0.05;
    pub fn fit_outfit(&mut self, amount: f32, extra: bool) {
        self.fitting_floor = self
            .layers()
            .flat_map(Self::positions)
            .map(|p| p.z)
            .filter(|z| z.is_finite())
            .reduce(f32::min);
        let dz = (amount + if extra { 1. } else { 0. }) * Self::HEEL_SCALE;
        self.heel_offset = dz;
        for layer in &mut self.parts {
            layer.heel_offset = dz;
        }
    }

    // Center the projected silhouette and fit diagonals that exceed the
    // largest world axis. Keep a stable pivot for floor and heel comparisons.
    fn fixed_pose_camera(&self) -> bool {
        self.animation.is_some() || self.animation_root_motion || self.fitting_floor.is_some()
    }

    fn camera_fit(&self, rotation: Mat3, screen: Vec2, zoom: f32) -> (Vec3, f32, Vec3, Vec3) {
        self.fit_positions(rotation, screen, zoom, self.framing_positions())
    }

    fn fit_positions(
        &self,
        rotation: Mat3,
        screen: Vec2,
        zoom: f32,
        positions: impl Iterator<Item = Vec3>,
    ) -> (Vec3, f32, Vec3, Vec3) {
        // Accumulate world and projected bounds together for the model and grid.
        let mut lo = Vec3::splat(f32::MAX);
        let mut hi = -lo;
        let (mut min, mut max) = (lo, hi);
        for p in positions {
            min = min.min(p);
            max = max.max(p);
            let q = rotation * p;
            lo = lo.min(q);
            hi = hi.max(q);
        }
        if min.x > max.x {
            // All sections hidden. Keep an empty viewport's transform finite.
            return (Vec3::ZERO, 1., Vec3::ZERO, Vec3::ONE);
        }
        self.fit_extents(rotation, screen, zoom, (min, max), (lo, hi))
    }

    fn fit_extents(
        &self,
        rotation: Mat3,
        screen: Vec2,
        zoom: f32,
        (mut min, mut max): (Vec3, Vec3),
        (mut lo, mut hi): (Vec3, Vec3),
    ) -> (Vec3, f32, Vec3, Vec3) {
        let reach = self.reach_bounds();
        if let Some((a, b)) = reach {
            let centre = rotation * ((a + b) * 0.5);
            let half = (b - a) * 0.5;
            let radius = rotation.x_axis.abs() * half.x
                + rotation.y_axis.abs() * half.y
                + rotation.z_axis.abs() * half.z;
            min = min.min(a);
            max = max.max(b);
            lo = lo.min(centre - radius);
            hi = hi.max(centre + radius);
        }
        if self.fitting_floor.is_some() {
            // Reserve the signed range plus the optional 5 cm fitting aid.
            min.z -= self.heel_offset + Self::HEEL_SCALE * 3.;
            max.z += Self::HEEL_SCALE * 4. - self.heel_offset;
        }
        let center = rotation * ((min + max) * 0.5);
        let (pivot, mut span) = if self.fitting_floor.is_some() {
            (center, (hi - center).abs().max((lo - center).abs()) * 2.)
        } else {
            ((lo + hi) * 0.5, hi - lo)
        };
        // Samples locate the pivot. Keep the complete cutout triangles in the
        // depth range and viewport even if a narrow opaque strip fell between samples.
        for part in self.visible_layers().filter(|part| self.use_cutout(part)) {
            let (a, b) = part.cutout_envelope.unwrap();
            let offset = Vec3::Z * part.heel_offset;
            min = min.min(a + offset);
            max = max.max(b + offset);
            let delta = (rotation * ((a + b) * 0.5 + offset) - pivot).abs();
            let half = (b - a) * 0.5;
            let radius = rotation.x_axis.abs() * half.x
                + rotation.y_axis.abs() * half.y
                + rotation.z_axis.abs() * half.z;
            span = span.max((delta + radius) * 2.);
        }
        let extent = (max - min).max_element().max(1e-8);
        // Keep the fitting grid anchored while the heel height changes.
        let limit = if self.fitting_floor.is_some() {
            screen.min_element()
        } else {
            screen.max_element()
        };
        let scale = (limit / extent)
            .min(screen.x / span.x.max(1e-8))
            .min(screen.y / span.z.max(1e-8));
        if let Some((pivot, radius, _)) = self.crossing_frame {
            let scale = screen.min_element() * 0.39 / radius;
            return (rotation * pivot, scale * zoom, min, max);
        }
        if let Some((mut a, mut b)) = self.garment_bounds.filter(|_| !self.only_active) {
            if let Some((low, high)) = reach
                && b.z >= low.z && a.z <= high.z
            {
                a = a.min(low);
                b = b.max(high);
            }
            let half = (b - a) * 0.5;
            let radius = rotation.x_axis.abs() * half.x
                + rotation.y_axis.abs() * half.y
                + rotation.z_axis.abs() * half.z;
            let focus_scale =
                (screen.x / radius.x.max(1e-6)).min(screen.y / radius.z.max(1e-6)) * 0.39;
            let focused = focus_scale.clamp(scale * 0.91, scale * 12.);
            return (rotation * ((a + b) * 0.5), focused * zoom, min, max);
        }
        (pivot, scale * 0.91 * zoom, min, max)
    }

    // Fit the selected layer in bind space so an animated sleeve cannot drag
    // the camera along. The rest of the outfit stays in the depth buffer.
    pub(crate) fn framing_bounds(&self) -> Option<(Vec3, Vec3)> {
        self.framing_points(self.positions())
            .map(|p| (p, p))
            .reduce(|(lo, hi), (p, _)| (lo.min(p), hi.max(p)))
            .filter(|(lo, hi)| lo.is_finite() && hi.is_finite() && hi.distance(*lo) > 1e-5)
    }

    pub(crate) fn focus_garment(&mut self, enabled: bool) {
        self.crossing_frame = None;
        self.garment_bounds = if enabled && self.has_outfit_layers() {
            self.framing_bounds()
        } else {
            None
        };
    }

    // Measure the selected garment only, independent of marked layers and pose playback.
    pub fn fitting_base(&self) -> Option<f32> {
        self.positions()
            .map(|p| p.z)
            .filter(|v| v.is_finite())
            .reduce(f32::min)
    }

    // Compose after either renderer, outside the export and hit-test paths.
    pub fn draw_floor(
        &self,
        camera: ViewportCamera,
        size: [usize; 2],
        pixels: &mut [u8],
        pinned: Option<f32>,
    ) {
        if !self.has_geometry()
            || !camera.valid()
            || !valid_viewport(size)
            || pixels.len() != size[0] * size[1] * 4
        {
            return;
        }
        let screen = Vec2::new(size[0] as f32, size[1] as f32);
        let camera = self.crossing_camera(camera);
        let [yaw, pitch, zoom] = camera.view;
        let rotation = Mat3::from_rotation_x(pitch) * Mat3::from_rotation_z(yaw);
        let fit = self.camera_fit(rotation, screen, zoom);
        self.paint_floor(
            pixels,
            screen,
            (rotation, camera.center(screen)),
            fit,
            pinned,
            [103, 133, 156, 150],
        );
    }

    fn paint_floor(
        &self,
        pixels: &mut [u8],
        screen: Vec2,
        (rotation, center): (Mat3, Vec2),
        (pivot, scale, min, max): (Vec3, f32, Vec3, Vec3),
        pinned: Option<f32>,
        color: [u8; 4],
    ) {
        let lines = self.floor_lines((rotation, center), (pivot, scale, min, max), pinned);
        Self::draw_lines(pixels, screen, lines, |pixel| {
            if pixel[3] == 0 {
                pixel.copy_from_slice(&color);
            }
        });
    }

    fn floor_lines(
        &self,
        (rotation, center): (Mat3, Vec2),
        (pivot, scale, min, max): (Vec3, f32, Vec3, Vec3),
        pinned: Option<f32>,
    ) -> impl Iterator<Item = [Vec2; 2]> + '_ {
        let extent = (max - min).max_element().max(1e-8);
        let point = move |x: i32, y: i32| {
            let v = (rotation
                * Vec3::new(
                    (min.x + max.x) * 0.5 + x as f32 * extent / 10.,
                    (min.y + max.y) * 0.5 + y as f32 * extent / 10.,
                    pinned.or(self.fitting_floor).unwrap_or(min.z),
                )
                - pivot)
                * scale;
            center + Vec2::new(v.x, -v.z)
        };

        (-8..=8).flat_map(move |i| [[point(i, -8), point(i, 8)], [point(-8, i), point(8, i)]])
    }
    fn overlay_skeleton(
        pixels: &mut [u8],
        screen: Vec2,
        skeleton: impl IntoIterator<Item = [Vec2; 2]>,
    ) {
        Self::draw_lines(pixels, screen, skeleton, |pixel| {
            pixel.copy_from_slice(&[255, 174, 64, 255])
        });
    }

    fn draw_lines(
        pixels: &mut [u8],
        screen: Vec2,
        lines: impl IntoIterator<Item = [Vec2; 2]>,
        paint: impl Fn(&mut [u8]),
    ) {
        let [width, height] = [screen.x as usize, screen.y as usize];
        for [from, to] in lines {
            let steps = from.distance(to).ceil().min((width + height) as f32) as usize;
            for i in 0..=steps {
                let p = from.lerp(to, i as f32 / steps.max(1) as f32);
                if p.is_finite() && p.cmpge(Vec2::ZERO).all() && p.cmplt(screen).all() {
                    let offset = (p.y as usize * width + p.x as usize) * 4;
                    paint(&mut pixels[offset..offset + 4]);
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) use tests::viewport_triangle;
#[cfg(test)]
mod tests {
    #[test]
    fn buffered_audit_matches_streamed_pages_and_errors() -> Result<()> {
        use std::io::Write;
        let mut header = [0; 16];
        header[..4].copy_from_slice(b"RSC7");
        header[8..12].copy_from_slice(&(1u32 << 27).to_le_bytes());
        for len in [511, 512, 513] {
            let mut encoder = flate2::write::DeflateEncoder::new(Vec::new(), Default::default());
            encoder.write_all(&vec![42; len])?;
            let mut bytes = encoder.finish()?;
            bytes.extend_from_slice(b"trailer");
            for input in [bytes.as_slice(), &bytes[..2]] {
                let fast = Resource::decode_audit(input, header, "ydd");
                let streamed = Resource::inflate_audit(input, None, header, "ydd");
                let pages = |(resource, h): (Resource, [u8; 16])| (resource.0, resource.1, h);
                assert_eq!(
                    fast.map(pages).map_err(|e| e.to_string()),
                    streamed.map(pages).map_err(|e| e.to_string())
                );
            }
        }
        Ok(())
    }

    #[test]
    fn cutout_edges_ignore_hidden_rgb_but_material_masks_filter_all_channels() {
        let texture = Preview::image_texture(
            image::RgbaImage::from_raw(2, 1, vec![255, 0, 0, 31, 0, 255, 120, 255]).unwrap(),
        )
        .unwrap();
        for x in [0.5, 0.51, -0.49, 0.99, 1.99] {
            assert_eq!(texture.diffuse_sample(Vec2::new(x, 0.)), [0, 255, 120, 255]);
        }
        assert_eq!(texture.diffuse_sample(Vec2::new(0.49, 0.))[3], 31);
        let mask = texture.filtered(Vec2::splat(0.5), false);
        assert_eq!(mask, glam::Vec4::new(127.5, 127.5, 60., 143.));
        assert_eq!(
            materials::Surface::default().highlight([0., 255.], mask)[1],
            143.
        );
    }

    #[test]
    fn hidden_diffuse_colour_does_not_leak_into_rendered_fabric() {
        let mut view = viewport_triangle();
        view.mode = RenderMode::Unlit;
        let mut render = |hidden: [u8; 4]| {
            view.set_texture(image::RgbaImage::from_fn(2, 2, |x, y| {
                image::Rgba(if x == y { hidden } else { [45, 180, 120, 255] })
            }));
            view.render(0., 0., 1., 128, 128)
        };
        let dark = render([0; 4]);
        let bright = render([255, 0, 255, 0]);
        assert!(dark == bright);
        assert!(dark.as_chunks::<4>().0.iter().filter(|p| p[3] != 0).count() > 500);
    }

    #[test]
    fn layout_checks_pixel_bounds_without_consuming_the_next_texture() -> Result<()> {
        let mut data = vec![0u8; 240 + 24];
        data[80] = 1;
        data[82] = 2;
        data[86] = 8;
        data[88] = 22;
        data[112..120].copy_from_slice(&0x60000000u64.to_le_bytes());
        data[232..240].copy_from_slice(&0x6000000cu64.to_le_bytes());
        data[240..252].copy_from_slice(&[1, 2, 3, 0, 99, 99, 99, 99, 4, 5, 6, 0]);
        let entries = || [0, 120].into_iter();
        let b = Buffers(&data, 240);
        let texture = Texture::from_descriptor(&b, 0, entries())?;
        assert_eq!(texture.data.as_slice(), [3, 2, 1, 255, 6, 5, 4, 255]);
        data[232] = 11;
        assert!(Texture::layout(&Buffers(&data, 240), 0, entries()).is_err());
        data[88..92].copy_from_slice(b"DXT5");
        data[232] = 15;
        assert!(Texture::layout(&Buffers(&data, 240), 0, entries()).is_err());
        data[232] = 16;
        let b = Buffers(&data, 240);
        let layout = Texture::layout(&b, 0, entries())?;
        assert_eq!(layout.bounded.0.len(), 256);
        assert_eq!(Texture::from_descriptor(&b, 0, entries())?.data.len(), 8);
        Ok(())
    }

    #[test]
    fn quality_checks_single_level_pixels_in_later_entries() -> Result<()> {
        let mut file = Resource(vec![0; 448 + 24], 448);
        file.0[0x30..0x38].copy_from_slice(&0x50000040u64.to_le_bytes());
        file.0[0x38] = 3;
        for (index, offset) in [0u64, 4, 20].into_iter().enumerate() {
            let t = 88 + index * 120;
            let slot = 0x40 + index * 8;
            file.0[slot..slot + 8].copy_from_slice(&(0x50000000u64 + t as u64).to_le_bytes());
            file.0[t + 80] = 1;
            file.0[t + 82] = 1;
            file.0[t + 88] = 32;
            file.0[t + 93] = 1;
            file.0[t + 112..t + 120].copy_from_slice(&(0x60000000u64 + offset).to_le_bytes());
        }
        file.0[208 + 88..208 + 92].copy_from_slice(b"DXT5");
        assert_eq!(Texture::quality_warning_from_resource(&file, 128)?, None);
        // The second entry still has a valid start, but its block would overlap the third.
        file.0[328 + 112] = 19;
        let error = Texture::quality_warning_from_resource(&file, 128).unwrap_err();
        assert_eq!(error.to_string(), "Entry 2 · Missing texture blocks");
        file.0[328 + 112] = 20;
        file.0.pop();
        let error = Texture::quality_warning_from_resource(&file, 128).unwrap_err();
        assert_eq!(error.to_string(), "Entry 3 · Missing pixels");
        Ok(())
    }

    #[test]
    fn texture_tiers_follow_budget_and_zoom() {
        use super::TextureQuality::*;
        assert_eq!(Stable.limit([800; 2], 1., 128), 2048);
        assert_eq!(Stable.limit([800; 2], 1., 256), 4096);
        assert_eq!(Adaptive.limit([800; 2], 2., 256), 1024);
        assert_eq!(Adaptive.limit([800; 2], 2.01, 256), 4096);
        assert_eq!(Adaptive.limit([3840, 2160], 1., 256), 4096);
        assert_eq!(Adaptive.limit([3840, 2160], 1., 128), 2048);
        assert_eq!(Original.limit([800; 2], 1., 128), 0);
        assert_eq!(Stable.next(), Adaptive);
        assert_eq!(Adaptive.next(), Original);
        assert_eq!(Original.next(), Stable);
    }

    use super::*;
    #[cfg(windows)]
    #[test]
    #[ignore = "Requires a rigged YDD and D3D11"]
    fn hardware_rig_orbit() -> Result<()> {
        use std::sync::Arc;
        let mut scene = Arc::new(Preview::load(
            Path::new(&std::env::var("VCLOTH_RIG_SAMPLE")?),
            None,
        )?);
        assert!(scene.rig_stats().posed_vertices > 0);
        for (phase, bones, root) in [
            (None, true, false),
            (Some(0.25), true, false),
            (Some(0.75), false, false),
            (Some(0.25), true, true),
        ] {
            let view = Arc::make_mut(&mut scene);
            view.pose_phase = phase;
            view.show_skeleton = bones;
            view.animation_root_motion = root;
            let size = [512, 640];
            let cams = [0., 1.2, 3.].map(|yaw| ViewportCamera::new([yaw, 0.18, 1.], [0.02, -0.03]));
            let expected = cams.map(|cam| {
                scene
                    .accelerated(cam, size, 256, 1, TextureQuality::Stable)
                    .unwrap()
                    .0
            });
            for (cam, reference) in cams.into_iter().zip(expected) {
                let (pixels, _) = scene
                    .orbit_gpu(cam, size, 256, 1, TextureQuality::Stable, GpuOutput::Rgba, None)
                    .unwrap()?;
                let (display, _) = scene
                    .orbit_gpu(cam, size, 256, 1, TextureQuality::Stable, GpuOutput::Bgra, None)
                    .unwrap()?;
                assert_eq!(display.len(), pixels.len());
                assert!(
                    pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .zip(display.as_chunks::<4>().0.iter())
                        .all(|(p, d)| *d == [p[2], p[1], p[0], p[3]])
                );
                let mut changed = 0;
                let mut orange = 0;
                for (a, b) in reference
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(pixels.as_chunks::<4>().0.iter())
                {
                    if *a == [255, 174, 64, 255] {
                        assert_eq!(a, b);
                        orange += 1;
                    }
                    changed += usize::from(a.iter().zip(b).any(|(x, y)| x.abs_diff(*y) > 8));
                }
                assert_eq!(orange > 0, bones);
                assert!(changed < 100, "{phase:?} {cam:?} {changed} changed");
            }
        }
        Ok(())
    }
    #[cfg(windows)]
    #[test]
    #[ignore = "Requires VCLOTH_SAMPLE, VCLOTH_WORKER_EXE and D3D11"]
    fn hardware_outfit_orbit_matches_projected_geometry() -> Result<()> {
        use std::sync::Arc;
        let sample = std::path::PathBuf::from(std::env::var("VCLOTH_SAMPLE")?);
        let load = |slot: &str| -> Result<Preview> {
            let files = std::fs::read_dir(sample.parent().unwrap().join(slot))?
                .flatten()
                .map(|entry| entry.path())
                .collect::<Vec<_>>();
            let find = |suffix: &str| {
                files
                    .iter()
                    .find(|path| path.to_string_lossy().ends_with(suffix))
                    .unwrap()
            };
            Preview::load(
                find(&format!("{slot}_000_u.ydd")),
                Some(find(&format!("{slot}_diff_000_a_uni.ytd"))),
            )
        };
        let mut outfit = load("jbib")?;
        outfit.parts.push(load("lowr")?);
        let mut scene = Arc::new(outfit);
        for mode in [
            RenderMode::Lit,
            RenderMode::Unlit,
            RenderMode::Checker,
            RenderMode::Normals,
            RenderMode::Clay,
        ] {
            for wire in [false, true] {
                let view = Arc::make_mut(&mut scene);
                view.mode = mode;
                view.wireframe = wire;
                view.only_active = false;
                for size in [[480, 640], [720, 400]] {
                    let cameras = [0., 1.3, 3.2]
                        .map(|yaw| ViewportCamera::new([yaw, 0.15, 1.1], [0.03, -0.02]));
                    let expected = cameras.map(|c| {
                        scene
                            .accelerated(c, size, 256, 1, TextureQuality::Stable)
                            .unwrap()
                            .0
                    });
                    for (camera, reference) in cameras.into_iter().zip(expected) {
                        let (pixels, adapter) = scene
                            .orbit_gpu(
                                camera,
                                size,
                                256,
                                1,
                                TextureQuality::Stable,
                                GpuOutput::Rgba,
                                None,
                            )
                            .unwrap()?;
                        let pinned = wire.then_some(-0.05);
                        let mut expected_grid = pixels.clone();
                        scene.draw_floor(camera, size, &mut expected_grid, pinned);
                        let (grid, _) = scene
                            .orbit_gpu(
                                camera,
                                size,
                                256,
                                1,
                                TextureQuality::Stable,
                                GpuOutput::BgraWithFloor(pinned),
                                None,
                            )
                            .unwrap()?;
                        assert_eq!(grid.len(), expected_grid.len());
                        assert!(
                            grid.as_chunks::<4>()
                                .0
                                .iter()
                                .zip(expected_grid.as_chunks::<4>().0.iter())
                                .all(|(d, p)| *d == [p[2], p[1], p[0], p[3]])
                        );
                        let covered = reference
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .filter(|p| p[3] != 0)
                            .count();
                        let changed = reference
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .zip(pixels.as_chunks::<4>().0.iter())
                            .filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.abs_diff(*y) > 8))
                            .count();
                        eprintln!(
                            "{adapter} {mode:?} wire={wire} {camera:?} changed {changed} of {covered}"
                        );
                        assert!(covered > 1000 && changed * 100 < covered);
                    }
                    Arc::make_mut(&mut scene).only_active = true;
                }
            }
        }
        Ok(())
    }
    fn glossy_triangle() -> Preview {
        let mut view = viewport_triangle();
        view.texture.as_mut().unwrap().data = vec![0, 0, 0, 255].into();
        let key = Vec3::new(-0.35, -0.78, 0.52).normalize();
        let h = (key - Vec3::Y).normalize();
        let t = h.cross(Vec3::Z).normalize();
        let b = h.cross(t);
        view.normals = [h - t * 0.6 - b * 0.3, h + t * 0.6 - b * 0.3, h + b * 0.3]
            .map(|n| n.normalize().to_array())
            .to_vec();
        view.surfaces = vec![materials::Surface {
            shine: Some([0.75, 100.]),
            ..Default::default()
        }];
        view
    }

    #[cfg(windows)]
    fn layered_mip_scene() -> (Preview, Texture) {
        let mut scene = viewport_triangle();
        let surface = Texture {
            w: 2048,
            h: 2048,
            data: vec![200; 2048 * 2048 * 4].into(),
            thumbnail: Default::default(),
            mips: [1024, 512].into_iter().map(|edge| gpu_frame::Image {
                width: edge, height: edge, levels: vec![], rgba: vec![88; (edge * edge * 4) as usize].into()
            }).collect(),
        };
        scene.texture = Some(surface.clone());
        scene.parts = vec![scene.clone(); 13];
        (scene, surface)
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "Requires a D3D11 worker"]
    fn hardware_adaptive_outfit() -> Result<()> {
        let (scene, _) = layered_mip_scene();
        let scene = std::sync::Arc::new(scene);
        for zoom in [2.1, 1., 2.1] {
            let camera = ViewportCamera::new([0., 0., zoom], [0.; 2]);
            let (still, adapter) = scene.accelerated(camera, [512; 2], 128, 1, TextureQuality::Adaptive)?;
            let expected = if zoom > 2. { "13/14" } else { "14/14" };
            assert!(adapter.contains(expected), "{adapter}");
            let (orbit, _) = scene.orbit_gpu(camera,[512;2],128,1,TextureQuality::Adaptive,GpuOutput::Rgba,None).unwrap()?;
            let centre = (256 * 512 + 256) * 4;
            assert_eq!(still[centre+3], 255);
            assert_eq!(&still[centre..centre+4], &orbit[centre..centre+4]);
            eprintln!("Zoom {zoom} {adapter}");
        }
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn adaptive_packet_prioritises_active_garment_and_keeps_source_mips() -> Result<()> {
        let (mut scene, surface) = layered_mip_scene();
        let camera = ViewportCamera::new([0., 0., 2.1], [0.; 2]);
        let (frame, _, authored, total) = scene.prepare_gpu_frame(
            camera, [512; 2], 128, 1, TextureQuality::Adaptive,
        )?;
        assert_eq!((authored,total), (13,14));
        assert!(frame.estimated_bytes(1) <= 128 << 20);
        assert!(std::sync::Arc::ptr_eq(&frame.textures[0].rgba, &surface.data));
        assert!(frame.textures[1..].iter().all(|image|
            image.width == 512 && std::sync::Arc::ptr_eq(&image.rgba, &surface.mips[1].rgba)));
        assert_eq!(scene.parts[0].texture.as_ref().unwrap().w, 2048);
        scene.only_active = true;
        let (frame, _, _, total) = scene.prepare_gpu_frame(
            camera, [512; 2], 128, 1, TextureQuality::Adaptive,
        )?;
        assert_eq!(total, 1);
        assert_eq!(frame.textures[0].width, 2048);
        Ok(())
    }

    #[test]
    fn adaptive_streaming_excludes_unbound_maps() {
        let mut scene = glossy_triangle();
        let mut map = scene.texture.clone().unwrap();
        map.w = 4096;
        map.h = 4096;
        scene.materials = (0..8).map(|i| materials::Material {
            source: materials::Source::Embedded(i), texture: map.clone()
        }).collect();
        let levels = |view: &Preview, quality| {
            let request = view.streamed_limit(quality, [1024;2], 3., 256);
            view.layer_limits(request,256)
        };
        scene.surfaces[0].diffuse = Some(0);
        assert_eq!(levels(&scene,TextureQuality::Adaptive),[4096;2]);
        scene.surfaces[0].normal = Some(1);
        scene.surfaces[0].specular = Some(2);
        assert_eq!(levels(&scene,TextureQuality::Adaptive),[2048;2]);
        assert_eq!(levels(&scene,TextureQuality::Stable),[4096;2]);
        assert_eq!(levels(&scene,TextureQuality::Original),[0;2]);
        scene.material_maps_enabled = false;
        assert_eq!(levels(&scene,TextureQuality::Adaptive),[4096;2]);
        scene.material_maps_enabled = true;
        scene.texture_override = true;
        assert_eq!(levels(&scene,TextureQuality::Adaptive),[4096;2]);
    }

    #[test]
    fn skin_shine_respects_editable_shaders_and_surface_switch() {
        use lighting::{SkinHighlights::*, LightingPreset};
        let mut view = glossy_triangle();
        view.surfaces[0].shader_slot = Some(0);
        view.shine_values = vec![[0.9, 100.]];
        let peak = |view: &Preview| view.render(0., 0., 1., 96, 96)
            .chunks_exact(4).map(|p| p[0]).max().unwrap();
        view.lighting.skin_highlights = Matte;
        let garment = peak(&view);
        assert!(garment > 205);
        view.skin_surface = true;
        assert_eq!(peak(&view), 0);
        view.lighting.skin_highlights = Soft;
        assert!((40..=57).contains(&peak(&view)));
        view.lighting.skin_highlights = Original;
        assert_eq!(peak(&view), garment);
        view.material_maps_enabled = false;
        assert_eq!(peak(&view), 0);
        view.material_maps_enabled = true;
        view.lighting.preset = LightingPreset::Game;
        let game = peak(&view);
        view.lighting.skin_highlights = Matte;
        assert_eq!(peak(&view), game);
        assert!(game > 0);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "Requires VCLOTH_MIXED_SKIN and D3D11"]
    fn hardware_mixed_skin() -> Result<()> {
        use lighting::{LightingPreset, SkinHighlights::*};
        let mut files = std::fs::read_dir(std::env::var("VCLOTH_MIXED_SKIN")?)?
            .map(|e| e.map(|entry| entry.path())).collect::<std::io::Result<Vec<_>>>()?;
        files.sort();
        let find = |ext: &str| files.iter()
            .find(|p| p.extension().and_then(|v| v.to_str()) == Some(ext)).unwrap();
        let mut view = Preview::load(find("ydd"), Some(find("ytd")))?;
        assert!(view.surfaces.iter().any(|s| s.mixed_skin));
        for yaw in [0., 1.57, 3.14] {
            let camera = ViewportCamera::new([yaw,0.,1.], [0.;2]);
            let mut sums = Vec::new();
            for mode in [Matte, Soft, Original] {
                view.lighting.skin_highlights = mode;
                let cpu = view.render_viewport(camera, [256;2]);
                let (gpu, _) = view.accelerated(camera, [256;2],128,1,TextureQuality::Original)?;
                let mut pixels = 0u64;
                let mut error = 0u64;
                let mut sum = 0u64;
                for (a,b) in cpu.chunks_exact(4).zip(gpu.chunks_exact(4)) {
                    if a[3] != 255 || b[3] != 255 { continue; }
                    for i in 0..3 {
                        sum += u64::from(b[i]);
                        error += u64::from(a[i].abs_diff(b[i]));
                    }
                    pixels += 1;
                }
                eprintln!("mixed {yaw} {mode:?} pixels {pixels} total {sum} mean channel error {:.3}",error as f64 / (3*pixels) as f64);
                assert!(pixels > 500 && error < 3 * pixels * 4);
                sums.push(sum);
            }
            assert!(sums[0] < sums[1] && sums[1] < sums[2], "{sums:?}");
        }
        view.lighting.preset = LightingPreset::Game;
        let camera = ViewportCamera::new([0.,0.,1.], [0.;2]);
        let original = view.render_viewport(camera, [128;2]);
        view.lighting.skin_highlights = Matte;
        assert!(original == view.render_viewport(camera, [128;2]));
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "Requires a D3D11 worker"]
    fn hardware_skin_highlights() -> Result<()> {
        use lighting::SkinHighlights::*;
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(crate::FREEMODE_ZIP))?;
        let dir = tempfile::tempdir()?;
        for (gender, slot, variant) in [("f", "head", "045"), ("f", "uppr", "015"), ("m", "uppr", "015"),
            ("f", "lowr", "015"), ("m", "lowr", "015"), ("f", "feet", "005"), ("m", "feet", "005")] {
            let mut extract = |name: String| -> Result<std::path::PathBuf> {
                let relative = format!("mp_{gender}_freemode_01/{name}");
                let path = dir.path().join(format!("{gender}_{name}"));
                std::io::copy(&mut archive.by_name(&relative)?, &mut std::fs::File::create(&path)?)?;
                Ok(path)
            };
            let model = extract(format!("{slot}_{variant}_r.ydd"))?;
            let texture = extract(format!("{slot}_diff_{variant}_a_whi.ytd"))?;
            let mut view = Preview::load(&model, Some(&texture))?;
            view.skin_surface = true;
            let camera = ViewportCamera::new([0.,0.,1.], [0.;2]);
            let mut sums = Vec::new();
            for mode in [Matte, Soft, Original] {
                view.lighting.skin_highlights = mode;
                let cpu = view.render_viewport(camera, [256;2]);
                let (gpu, _) = view.accelerated(camera, [256;2],128,1,TextureQuality::Original)?;
                let mut pixels = 0u64;
                let mut error = 0u64;
                let mut sum = 0u64;
                for (a,b) in cpu.chunks_exact(4).zip(gpu.chunks_exact(4)) {
                    if a[3] != 255 || b[3] != 255 { continue; }
                    for i in 0..3 {
                        sum += u64::from(b[i]);
                        error += u64::from(a[i].abs_diff(b[i]));
                    }
                    pixels += 1;
                }
                eprintln!("{gender} {slot} {mode:?} pixels {pixels} total {sum} mean channel error {:.3}",error as f64 / (3*pixels) as f64);
                assert!(pixels > 500 && error < 3 * pixels * 4);
                sums.push(sum);
            }
            assert!(sums[0] < sums[1] && sums[1] < sums[2], "{sums:?}");
        }
        Ok(())
    }

    #[test]
    fn glossy_highlight_can_fall_between_all_three_vertices() {
        let mut view = glossy_triangle();
        let peak = |v: &Preview| {
            v.render(0., 0., 1., 96, 96)
                .chunks_exact(4)
                .map(|p| p[0])
                .max()
                .unwrap()
        };
        assert!(peak(&view) > 175);
        view.mode = RenderMode::Unlit;
        assert_eq!(peak(&view), 0);
        view.mode = RenderMode::Lit;
        view.material_maps_enabled = false;
        assert_eq!(peak(&view), 0);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "Requires VCLOTH_WORKER_EXE and a D3D11 adapter"]
    fn hardware_hdr_materials() -> Result<()> {
        let mut view = viewport_triangle();
        view.texture.as_mut().unwrap().data = vec![96, 80, 120, 255].into();
        for (i, rgba) in [[188, 88, 255, 255], [150, 210, 84, 180]]
            .into_iter()
            .enumerate()
        {
            view.materials.push(materials::Material {
                source: materials::Source::Embedded(i),
                texture: Preview::image_texture(image::RgbaImage::from_pixel(
                    1,
                    1,
                    image::Rgba(rgba),
                ))
                .unwrap(),
            });
        }
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("directional.hdr");
        let pixels: Vec<_> = (0..128)
            .map(|i| {
                image::Rgb([
                    0.2 + (i % 16) as f32 * 0.09,
                    0.1 + (i / 16) as f32 * 0.19,
                    if i % 16 < 4 { 3.5 } else { 0.25 },
                ])
            })
            .collect();
        image::codecs::hdr::HdrEncoder::new(std::fs::File::create(&path)?)
            .encode(&pixels, 16, 8)?;
        let panorama = std::sync::Arc::new(lighting::HdrPanorama::open(&path)?);
        let mut colors = std::collections::BTreeSet::new();
        view.normals = glossy_triangle().normals;
        for flags in [0, 1, 2, 3, 4, 8, 12, 6] {
            if flags == 6 {
                // Unlike a diffuse cutout, the alpha channel here should
                // continuously vary specular falloff across the triangle.
                view.materials[1].texture =
                    Preview::image_texture(image::RgbaImage::from_fn(2, 2, |x, y| {
                        image::Rgba([150, 210, 84, if x == y { 0 } else { 255 }])
                    }))
                    .unwrap();
            }
            view.lighting.panorama = (flags != 0).then(|| panorama.clone());
            view.surfaces = vec![materials::Surface {
                normal: (flags & 1 != 0).then_some(0),
                specular: (flags & 2 != 0).then_some(1),
                bumpiness: 0.9,
                shine: Some([
                    0.4,
                    match flags {
                        8 => 128.,
                        12 => 512.,
                        _ => 40.,
                    },
                ]),
                specular_mask: Vec3::new(0.2, 0.5, 0.3),
                ..Default::default()
            }];
            for angles in [[0., 0., 1.], [0.7, 0.31, 1.], [-0.45, -0.28, 1.]] {
                let camera = ViewportCamera::new(angles, [0.; 2]);
                let expected = view.render_viewport(camera, [96; 2]);
                let (actual, _) =
                    view.accelerated(camera, [96; 2], 128, 1, TextureQuality::Original)?;
                let mut count = 0;
                let resident = std::sync::Arc::new(view.clone())
                    .orbit_gpu(
                        camera,
                        [96; 2],
                        128,
                        1,
                        TextureQuality::Original,
                        GpuOutput::Rgba,
                        None,
                    )
                    .unwrap()?
                    .0;
                let delta = actual
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(resident.as_chunks::<4>().0.iter())
                    .filter(|(a, b)| a[3] != 0 && b[3] != 0)
                    .flat_map(|(a, b)| a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)))
                    .max()
                    .unwrap();
                assert!(delta <= 3, "HDR mode {flags} {angles:?} error {delta}");
                let mut worst = 0;
                for (cpu, gpu) in expected
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(actual.as_chunks::<4>().0.iter())
                {
                    if cpu[3] == 255 && gpu[3] == 255 {
                        count += 1;
                        colors.insert([gpu[0], gpu[1], gpu[2]]);
                        for c in 0..3 {
                            worst = worst.max(cpu[c].abs_diff(gpu[c]));
                        }
                    }
                }
                eprintln!(
                    "Lighting maps {flags}, angle {angles:?}, {count} pixels, max channel error {worst}"
                );
                assert!(count > 500 && worst <= 2);
            }
        }
        assert!(colors.len() >= 6);
        worker::shutdown();
        Ok(())
    }
    #[cfg(windows)]
    #[test]
    #[ignore = "Requires VCLOTH_WORKER_EXE and a D3D11 adapter"]
    fn hardware_image_plane() -> Result<()> {
        let source = image::RgbaImage::from_fn(4, 2, |x, y| {
            image::Rgba([
                40 + x as u8 * 40,
                120 + y as u8 * 80,
                60,
                [0, 16, 129, 255][x as usize],
            ])
        });
        let view = Preview {
            texture: Preview::image_texture(source),
            tint: [1., 0.5, 0.75],
            ..Default::default()
        };
        assert!(view.supports_acceleration());
        assert!(!view.image_fits_gpu([4096, 4096], 128));
        for (size, zoom, pan) in [
            ([128, 128], 1., [0.; 2]),
            ([128, 64], 0.5, [0.125, -0.125]),
            ([64, 128], 2., [0.; 2]),
        ] {
            let camera = ViewportCamera::new([0., 0., zoom], pan);
            let expected = view.render_viewport(camera, size);
            let (actual, adapter) =
                view.accelerated(camera, size, 128, 4, TextureQuality::Adaptive)?;
            eprintln!("Image plane {size:?} on {adapter}");
            assert!(actual.as_chunks::<4>().0.iter().any(|p| p[3] == 16));
            assert_eq!(
                actual.iter().zip(&expected).filter(|(a, b)| a != b).count(),
                0
            );
        }
        worker::shutdown();
        Ok(())
    }
    #[test]
    fn signed_outfit_lift_keeps_layers_and_floor_aligned() -> Result<()> {
        let mut base = viewport_triangle();
        base.append(viewport_triangle())?;
        let baseline = base.fitting_base().unwrap();
        let camera = ViewportCamera::new([0., 0.35, 0.65], [0., 0.]);
        let mut previous = None;
        for amount in [0., 1., -1., 3., -3.] {
            let mut scene = viewport_triangle();
            scene.append(viewport_triangle())?;
            scene.fit_outfit(amount, false);
            for layer in scene.layers() {
                assert!((layer.fitting_base().unwrap() - baseline - amount * 0.05).abs() < 1e-6);
            }
            let mut grid = vec![0; 240 * 180 * 4];
            scene.draw_floor(camera, [240, 180], &mut grid, None);
            if let Some(ref prior) = previous {
                assert!(prior == &grid);
            }
            previous = Some(grid);
        }
        Ok(())
    }

    #[test]
    fn pinned_floor_stays_at_reference_when_shoe_moves() {
        let mut scene = viewport_triangle();
        let baseline = scene.fitting_base().unwrap();
        let camera = ViewportCamera::new([0., 0.35, 0.65], [0., 0.]);
        let grid = |scene: &Preview, pin| {
            let mut pixels = vec![0; 240 * 180 * 4];
            scene.draw_floor(camera, [240, 180], &mut pixels, pin);
            pixels
        };
        assert_eq!(grid(&scene, None), grid(&scene, Some(baseline)));
        scene.heel_offset = 0.05;
        assert!((scene.fitting_base().unwrap() - baseline - 0.05).abs() < 1e-6);
        assert_ne!(grid(&scene, None), grid(&scene, Some(baseline)));
        scene.heel_offset = -0.01;
        assert!((scene.fitting_base().unwrap() - baseline + 0.01).abs() < 1e-6);
    }

    #[test]
    fn floor_tracks_view_and_preserves_garment() {
        let scene = viewport_triangle();
        let mut grids = Vec::new();
        for yaw in [0., 0.45] {
            let camera = ViewportCamera::new([yaw, 0.45, 0.7], [0.03, 0.]);
            let original = scene.render_viewport(camera, [240, 180]);
            let mut shown = original.clone();
            scene.draw_floor(camera, [240, 180], &mut shown, None);
            let mut changed = vec![];
            for (i, (a, b)) in original
                .as_chunks::<4>()
                .0
                .iter()
                .zip(shown.as_chunks::<4>().0.iter())
                .enumerate()
            {
                if a != b {
                    assert_eq!(a[3], 0);
                    changed.push(i);
                }
            }
            assert!(changed.len() > 100);
            grids.push(changed);
            assert_eq!(original, scene.render_viewport(camera, [240, 180]));
        }
        assert_ne!(grids[0], grids[1]);
    }

    #[test]
    fn solo_section_frames_only_visible_vertices() {
        let mut mesh = viewport_triangle();
        let fit = |m: &Preview| m.camera_fit(Mat3::IDENTITY, Vec2::new(320., 900.), 1.);
        let expected = fit(&mesh);
        mesh.vertices.push([0., 0., 100., 0., 0.]);
        mesh.vertices.resize(128, mesh.vertices[3]);
        mesh.triangles.push([0, 1, 3]);
        mesh.sections = vec![
            Section {
                end: 1,
                ..Default::default()
            },
            Section {
                end: 2,
                ..Default::default()
            },
        ];
        mesh.visibility(Visibility::Solo);
        assert_eq!(fit(&mesh), expected);
        #[cfg(windows)]
        {
            let bounds = orbit_bounds::OrbitBounds::new(&mesh).unwrap();
            assert_eq!(bounds.project(Mat3::IDENTITY), (expected.2, expected.3));
        }
        mesh.visibility(Visibility::Toggle);
        #[cfg(windows)]
        assert!(orbit_bounds::OrbitBounds::new(&mesh).is_none());
        assert!(fit(&mesh).0.is_finite());
        assert_eq!(mesh.framing_positions().count(), 0);
        mesh.visibility(Visibility::All);
        assert_eq!(fit(&mesh).0.z, 49.5);
    }

    #[test]
    fn isolated_model_fits_without_hidden_outfit() {
        let mut mesh = viewport_triangle();
        let mut other = viewport_triangle();
        for vertex in &mut other.vertices {
            vertex[2] += 50.;
        }
        let camera = ViewportCamera::new([0.3, 0.2, 1.], [0.; 2]);
        let expected = mesh.render_viewport(camera, [180, 320]);
        mesh.append(other).unwrap();
        assert_ne!(mesh.render_viewport(camera, [180, 320]), expected);
        mesh.only_active = true;
        assert_eq!(mesh.render_viewport(camera, [180, 320]), expected);
    }

    #[test]
    fn tall_model_uses_portrait_height_even_far_above_origin() {
        let mut mesh = viewport_triangle();
        mesh.vertices[0][2] = 70.;
        mesh.vertices[1][2] = 70.;
        mesh.vertices[2][2] = 90.;
        let (pivot, scale, _, _) = mesh.camera_fit(Mat3::IDENTITY, Vec2::new(320., 900.), 1.);
        assert_eq!(pivot.z, 80.);
        assert!((scale * 20. - 819.).abs() < 0.01);
    }

    #[test]
    fn camera_centers_diagonal_models_at_any_aspect() {
        let mut mesh = viewport_triangle();
        mesh.vertices[0][1] = -1.;
        mesh.vertices[1][1] = 1.;
        for size in [[800., 800.], [360., 820.], [1200., 430.]] {
            let screen = Vec2::from(size);
            for step in 0..24 {
                let rotation =
                    Mat3::from_rotation_x(0.23) * Mat3::from_rotation_z(step as f32 * 0.26);
                let (pivot, scale, _, _) = mesh.camera_fit(rotation, screen, 1.);
                let mut low = screen;
                let mut high = -screen;
                for p in mesh.positions() {
                    let q = (rotation * p - pivot) * scale;
                    let xy = Vec2::new(q.x, q.z);
                    low = low.min(xy);
                    high = high.max(xy);
                }
                assert!((low + high).abs().max_element() < 0.001);
                assert!(high.cmple(screen * 0.456).all());
            }
        }
    }

    #[test]
    fn clipping_refreshes_body_cutout_points_and_depth_envelope() -> Result<()> {
        let mut scene = viewport_triangle();
        let mut body = viewport_triangle();
        for [x, y, z, ..] in &mut body.vertices {
            *x *= 0.5;
            *z *= 0.5;
            *y = -0.005;
        }
        body.normals.fill([0., -1., 0.]);
        body.set_texture(image::RgbaImage::from_fn(2, 1, |x, _| {
            image::Rgba([255, 255, 255, if x == 0 { 255 } else { 0 }])
        }));
        assert!(!body.cutout_bounds.is_empty());
        assert_eq!(body.cutout_envelope.unwrap().0.y, -0.005);
        scene.append(body)?;
        scene.reduce_body_clipping(&[true], &[true])?;
        let body = &scene.parts[0];
        let (lo, hi) = body.cutout_envelope.unwrap();
        assert!((lo.y - 0.0015).abs() < 1e-6 && (hi.y - 0.0015).abs() < 1e-6);
        assert!(!body.cutout_bounds.is_empty());
        assert!(
            body.cutout_bounds
                .iter()
                .all(|p| (p.y - 0.0015).abs() < 1e-6)
        );
        Ok(())
    }

    #[test]
    fn garment_focus_keeps_full_depth_and_ground_projection_tracks_pan() -> Result<()> {
        let mut scene = viewport_triangle();
        let mut body = viewport_triangle();
        for p in &mut body.vertices {
            p[2] += 6.;
            p[1] += 1.;
        }
        scene.append(body)?;
        let fit = |scene: &Preview| scene.camera_fit(Mat3::IDENTITY, Vec2::splat(600.), 1.);
        let full = fit(&scene);
        let camera = |pan| ViewportCamera::new([0., 0., 1.], [pan, 0.]);
        let shadow = |pan| scene.ground_shadow(camera(pan), [600; 2]).unwrap().patches[0].unwrap();
        assert!((shadow(0.1)[0] - shadow(0.)[0] - 0.1).abs() < 1e-5);
        scene.focus_garment(true);
        let focused = fit(&scene);
        assert!(focused.0.z < full.0.z && focused.1 > full.1);
        assert_eq!((full.2, full.3), (focused.2, focused.3));
        scene.focus_garment(false);
        assert_eq!(fit(&scene), full);
        Ok(())
    }

    #[test]
    fn shallow_clipping_only_adjusts_covered_body_vertices() -> Result<()> {
        let mut scene = viewport_triangle();
        let garment = scene.vertices.clone();
        let mut body = viewport_triangle();
        body.vertices = vec![[0., -0.005, 0., 0.25, 0.75]; 40];
        body.vertices[1][0] = 2.;
        body.vertices[2][1] = -0.04;
        body.normals = vec![[0., -1., 0.]; 40];
        let original = body.vertices.clone();
        scene.append(body)?;
        scene.reduce_body_clipping(&[true], &[true])?;
        assert_eq!(scene.vertices, garment);
        let adjusted = &scene.parts[0].vertices;
        for i in 0..40 {
            if i == 1 || i == 2 {
                assert_eq!(adjusted[i], original[i]);
            } else {
                assert!((adjusted[i][1] - 0.0015).abs() < 0.00001);
                assert_eq!(adjusted[i][2..], original[i][2..]);
            }
        }
        Ok(())
    }

    pub(crate) fn viewport_triangle() -> Preview {
        Preview {
            vertices: vec![
                [-1., 0., -1., 0., 0.],
                [1., 0., -1., 1., 0.],
                [0., 0., 1., 0.5, 1.],
            ],
            has_uv: vec![true; 3],
            normals: vec![[0.; 3]; 3],
            triangles: vec![[0, 1, 2]],
            texture: Some(Texture {
                mips: Vec::new(),
                thumbnail: Default::default(),
                w: 1,
                h: 1,
                data: vec![255, 180, 120, 255].into(),
            }),
            fallback_entry: Some(0),
            ..Default::default()
        }
    }

    #[test]
    fn picker_samples_edited_texels_without_lighting_or_inspection_colors() {
        let mut view = viewport_triangle();
        view.mode = RenderMode::Checker;
        let pick = |v: &Preview, entry, embedded| {
            v.pick_texture_color(
                ViewportCamera::new([0., 0., 1.], [0.; 2]),
                [64, 64],
                [0.5, 0.5],
                entry,
                embedded,
            )
        };
        assert_eq!(pick(&view, 0, false), Some([255, 180, 120, 255]));
        assert_eq!(pick(&view, 0, true), None);
        let color = [13, 97, 128, 177];
        assert!(view.set_texture_entry(
            0,
            false,
            image::RgbaImage::from_pixel(1, 1, image::Rgba(color))
        ));
        assert_eq!(pick(&view, 0, false), Some(color));
        view.materials.push(materials::Material {
            source: materials::Source::Embedded(2),
            texture: view.texture.take().unwrap(),
        });
        view.surfaces.push(materials::Surface {
            diffuse: Some(0),
            ..Default::default()
        });
        assert_eq!(pick(&view, 2, true), Some(color));
        assert_eq!(pick(&view, 0, false), None);
        std::sync::Arc::make_mut(&mut view.materials[0].texture.data)[3] = 0;
        assert_eq!(pick(&view, 2, true), None);
    }

    #[test]
    fn inspection_modes_preserve_cutouts_and_expose_missing_uvs() {
        let mut view = viewport_triangle();
        let center = |view: &Preview| -> Vec<u8> {
            let image = view.render(0., 0., 1., 64, 64);
            let pos = 4 * (32 * 64 + 32);
            image[pos..pos + 4].to_vec()
        };
        view.mode = RenderMode::Unlit;
        assert_eq!(center(&view), [255, 180, 120, 255]);
        view.mode = RenderMode::Clay;
        let c = center(&view);
        assert!(c[0] > 0 && c[0] == c[1] && c[1] == c[2]);
        view.mode = RenderMode::Normals;
        let n = center(&view);
        assert!(n[1] < 2 || n[1] > 253);
        view.mode = RenderMode::Checker;
        assert_eq!(checker_color(Vec2::new(-0.01, 0.)), [210, 225, 240]);
        assert_eq!(checker_color(Vec2::new(0.99, 0.)), [210, 225, 240]);
        assert!(matches!(center(&view)[0], 45 | 210));
        view.has_uv[0] = false;
        assert!(center(&view)[0] >= 254);
        std::sync::Arc::make_mut(&mut view.texture.as_mut().unwrap().data)[3] = 0;
        for mode in [
            RenderMode::Lit,
            RenderMode::Clay,
            RenderMode::Unlit,
            RenderMode::Normals,
            RenderMode::Checker,
        ] {
            view.mode = mode;
            assert_eq!(center(&view)[3], 0);
        }
    }

    #[test]
    fn preset_and_hdr_lighting_change_rendered_color_without_filling_background() -> Result<()> {
        use image::Rgb;
        use std::sync::Arc;

        let mut preview = viewport_triangle();
        let camera = ViewportCamera::new([0., 0., 1.], [0.; 2]);
        let studio = preview.render_viewport(camera, [64, 64]);
        preview.lighting.preset = lighting::LightingPreset::Contrast;
        let contrast = preview.render_viewport(camera, [64, 64]);
        assert_ne!(studio, contrast);

        let dir = tempfile::tempdir()?;
        let path = dir.path().join("blue.hdr");
        let pixels = vec![Rgb([0.1, 0.15, 4.]); 128];
        image::codecs::hdr::HdrEncoder::new(std::fs::File::create(&path)?)
            .encode(&pixels, 16, 8)?;
        preview.lighting.panorama = Some(Arc::new(lighting::HdrPanorama::open(&path)?));
        let mut glossy = glossy_triangle();
        glossy.lighting.panorama = preview.lighting.panorama.clone();
        for skin in [false, true] {
            glossy.skin_surface = skin;
            glossy.lighting.preset = lighting::LightingPreset::Studio;
            let reference = glossy.render_viewport(camera, [64, 64]);
            assert!(reference.chunks_exact(4).any(|rgba| rgba[2] > 0));
            for preset in [
                lighting::LightingPreset::Neutral,
                lighting::LightingPreset::Game,
                lighting::LightingPreset::Hour(23),
            ] {
                glossy.lighting.preset = preset;
                assert!(reference == glossy.render_viewport(camera, [64, 64]));
            }
        }
        let hdr = preview.render_viewport(camera, [64, 64]);
        assert_ne!(hdr, contrast);
        let middle = (32 * 64 + 32) * 4;
        assert!(hdr[middle + 2] > hdr[middle]);
        assert_eq!(&hdr[..4], &[0, 0, 0, 0]);
        assert_eq!(hdr[middle + 3], 255);

        preview.lighting = lighting::Lighting::default();
        assert_eq!(preview.render_viewport(camera, [64, 64]), studio);
        Ok(())
    }

    #[test]
    fn cached_pick_observes_current_cutout_without_shading() -> Result<()> {
        let mut scene = viewport_triangle();
        let mut back = viewport_triangle();
        for vertex in &mut back.vertices {
            vertex[1] += 0.5;
        }
        scene.append(back)?;
        let pick = |scene: &Preview| {
            scene.pick_mesh(0., 0., 1., [0.5, 0.5]).unwrap().layer
        };
        assert_eq!(pick(&scene), 0);
        for (alpha, expected) in [(31, 1), (32, 0)] {
            scene.texture = Preview::image_texture(image::RgbaImage::from_pixel(
                1, 1, image::Rgba([0, 0, 0, alpha]),
            ));
            assert_eq!(pick(&scene), expected);
        }
        Ok(())
    }

    #[test]
    fn panned_rectangular_viewport_picks_the_same_triangle_and_uv() {
        let preview = viewport_triangle();
        let neutral = ViewportCamera::new([0., 0., 1.], [0.; 2]);
        let panned = ViewportCamera::new([0., 0., 1.], [0.2, -0.1]);
        let base = preview
            .pick_viewport_mesh(neutral, [300, 150], [0.5, 0.55])
            .unwrap();
        let moved = preview
            .pick_viewport_mesh(panned, [600, 300], [0.6, 0.45])
            .unwrap();
        assert_eq!(base.triangle, moved.triangle);
        assert_eq!(base.vertices, moved.vertices);
        assert!(Vec3::from(base.barycentric).abs_diff_eq(Vec3::from(moved.barycentric), 1e-5));
        let uv = preview
            .pick_viewport_texture_uv(panned, [600, 300], [0.6, 0.45], 0, false)
            .unwrap();
        assert!(Vec2::from(uv).abs_diff_eq(Vec2::from(base.uv.unwrap()), 1e-5));
        assert!(
            preview
                .pick_viewport_mesh(panned, [600, 300], [0.03, 0.05])
                .is_none()
        );

        let flat = Preview {
            texture: Some(Texture {
                mips: Vec::new(),
                thumbnail: Default::default(),
                w: 2,
                h: 2,
                data: vec![128; 16].into(),
            }),
            fallback_entry: Some(0),
            ..Default::default()
        };
        let uv = flat
            .pick_viewport_texture_uv(panned, [600, 300], [0.6, 0.4], 0, false)
            .unwrap();
        assert!(Vec2::from(uv).abs_diff_eq(Vec2::splat(0.5), 1e-6));
        assert!(
            flat.pick_viewport_texture_uv(panned, [600, 300], [0.1, 0.4], 0, false)
                .is_none()
        );
    }

    #[test]
    fn exports_transparent_4k_with_the_same_normalized_framing() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let preview = viewport_triangle();
        let camera = ViewportCamera::new([0.35, -0.15, 0.8], [0.13, 0.06]);
        let source = preview.render_viewport(camera, [640, 360]);
        let path = dir.path().join("4k.png");
        preview.save_viewport_png(&path, camera, [3840, 2160], true)?;
        assert_eq!(image::image_dimensions(&path)?, (3840, 2160));
        let large = image::ImageReader::open(path)?
            .with_guessed_format()?
            .decode()?
            .into_rgba8();
        let bounds = |bytes: &[u8], width: usize, height: usize| {
            assert_eq!(bytes.len(), width * height * 4);
            let mut bounds = [width, height, 0, 0];
            for (i, pixel) in bytes.as_chunks::<4>().0.iter().enumerate() {
                if pixel[3] != 0 {
                    let [x, y] = [i % width, i / width];
                    bounds = [
                        bounds[0].min(x),
                        bounds[1].min(y),
                        bounds[2].max(x),
                        bounds[3].max(y),
                    ];
                }
            }
            assert!(bounds[0] < bounds[2] && bounds[1] < bounds[3], "Empty mesh");
            [
                bounds[0] as f32 / width as f32,
                bounds[1] as f32 / height as f32,
                bounds[2] as f32 / width as f32,
                bounds[3] as f32 / height as f32,
            ]
        };
        for (small, large) in
            bounds(&source, 640, 360)
                .into_iter()
                .zip(bounds(large.as_raw(), 3840, 2160))
        {
            assert!((small - large).abs() < 0.01, "{small} differs from {large}");
        }
        assert_eq!(large[(0, 0)].0, [0, 0, 0, 0]);

        let matte = dir.path().join("matte.png");
        preview.save_viewport_png(&matte, camera, [160, 90], false)?;
        let matte = image::open(matte)?.into_rgba8();
        assert_eq!(matte[(0, 0)].0, [24, 24, 24, 255]);
        assert!(matte.pixels().all(|pixel| pixel[3] == 255));
        assert!(
            preview
                .save_viewport_png(&dir.path().join("invalid.png"), camera, [4097, 2160], true)
                .is_err()
        );
        assert!(!dir.path().join("invalid.png").exists());
        Ok(())
    }

    #[test]
    fn transparent_mesh_border_does_not_shift_visible_center() {
        let mut mesh = Preview {
            vertices: vec![
                [-1., 0., -1., 0., 0.],
                [1., 0., -1., 0.99, 0.],
                [1., 0., 1., 0.99, 0.999],
                [-1., 0., 1., 0., 0.999],
            ],
            normals: vec![[0., 1., 0.]; 4],
            triangles: vec![[0, 1, 2], [0, 2, 3]],
            ..Default::default()
        };
        mesh.set_texture(image::RgbaImage::from_fn(16, 16, |_, y| {
            image::Rgba([255, 255, 255, if y < 4 { 31 } else { 255 }])
        }));
        let screen = Vec2::new(320., 480.);
        let (pivot, _, _, _) = mesh.camera_fit(Mat3::IDENTITY, screen, 1.);
        assert!((pivot.z - 0.25).abs() < 0.01);
        let mut scene = Preview::default();
        scene.parts.push(mesh.clone());
        assert_eq!(scene.camera_fit(Mat3::IDENTITY, screen, 1.).0, pivot);
        scene.pose_phase = Some(0.5);
        assert_eq!(scene.camera_fit(Mat3::IDENTITY, screen, 1.).0, Vec3::ZERO);
        let pixels = mesh.render(0., 0., 1., 320, 480);
        let rows = pixels
            .as_chunks::<{ 320 * 4 }>()
            .0
            .iter()
            .map(|row| row.as_chunks::<4>().0.iter().any(|p| p[3] != 0));
        let top = rows.clone().position(|visible| visible).unwrap();
        let bottom = rows.rev().position(|visible| visible).unwrap();
        assert!(top.abs_diff(bottom) <= 2);
        mesh.set_texture(image::RgbaImage::from_pixel(16, 16, image::Rgba([255; 4])));
        assert_eq!(mesh.camera_fit(Mat3::IDENTITY, screen, 1.).0, Vec3::ZERO);
    }

    #[test]
    fn textured_triangle_rotates() {
        let mesh = Preview {
            vertices: vec![
                [-1., 0., -1., 0., 0.],
                [1., 0., -1., 0., 0.],
                [0., 0., 1., 0., 0.],
            ],
            normals: vec![[0.; 3]; 3],
            triangles: vec![[0, 1, 2]],
            texture: Some(Texture {
                mips: Vec::new(),
                thumbnail: Default::default(),
                w: 1,
                h: 1,
                data: vec![255, 0, 0, 255].into(),
            }),
            ..Default::default()
        };
        let image = mesh.render(0., 0., 1., 64, 64);
        let center = (32 * 64 + 32) * 4;
        assert!(image[center] > 100);
        assert_eq!(&image[center + 1..center + 4], &[0, 0, 255]);
        assert_eq!(image[3], 0);
        assert_ne!(image, mesh.render(1., 0., 1., 64, 64));
    }
    #[test]
    fn zoom_lod_handles_sparse_drawables() {
        let levels = [Some(1), None, Some(3), None];
        assert_eq!(nearest_lod(&levels, zoom_lod(1.)), Some(0));
        assert_eq!(nearest_lod(&levels, zoom_lod(0.6)), Some(0));
        assert_eq!(nearest_lod(&levels, zoom_lod(0.3)), Some(2));
        assert_eq!(nearest_lod(&levels, zoom_lod(0.1)), Some(2));
        assert_eq!(nearest_lod(&[None; 4], 0), None);
    }
    #[test]
    #[ignore = "Set VCLOTH_LOD_SAMPLE to an owned Legacy YDD with multiple LODs"]
    fn legacy_lod_sample() -> Result<()> {
        let path = std::path::PathBuf::from(std::env::var("VCLOTH_LOD_SAMPLE")?);
        let lods = Preview::available_lods(&path)?;
        assert!(lods.len() > 1);
        let counts = Preview::lod_stats(&path)?;
        assert_eq!(counts.iter().map(|s| s.level).collect::<Vec<_>>(), lods);
        let near = Preview::load_with_maps(&path, None, None, 0, 1., None)?;
        let far = Preview::load_with_maps(&path, None, None, 0, 0.1, None)?;
        assert!(near.changes_detail(0.1) && far.changes_detail(1.));
        assert!(!near.changes_detail(2.) && !far.changes_detail(0.2));
        let mut locked = Preview::load_with_maps(&path, None, Some(lods[0]), 0, 0.1, None)?;
        assert!(!locked.changes_detail(1.));
        assert_eq!(locked.triangles.len(), near.triangles.len());
        assert_eq!(
            far.triangles.len(),
            Preview::load_at(&path, None, lods.last().copied(), 0)?
                .triangles
                .len()
        );
        assert!(
            near.render(0., 0., 1., 256, 256) != far.render(0., 0., 1., 256, 256),
            "Expected visually distinct near and far LODs in {}",
            path.display()
        );
        locked.append(far)?;
        assert!(locked.changes_detail(1.));
        assert!(!locked.changes_detail(0.1));
        let mut stats = Vec::new();
        for lod in lods {
            let preview = Preview::load_at(&path, None, Some(lod), 0)?;
            let row = counts.iter().find(|s| s.level == lod).unwrap();
            assert_eq!(row.vertices, preview.vertices.len());
            assert_eq!(row.triangles, preview.triangles.len());
            assert!(
                preview
                    .normals
                    .iter()
                    .any(|normal| Vec3::from(*normal).length_squared() > 0.5)
            );
            assert!(
                preview
                    .render(0., 0., 1., 128, 128)
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| pixel[3] != 0)
            );
            stats.push((lod, preview.triangles.len()));
        }
        println!("{}: {stats:?}", path.display());
        assert!(stats.windows(2).any(|pair| pair[0].1 != pair[1].1));
        Ok(())
    }

    #[test]
    #[ignore = "Set VCLOTH_TEXTURE_SAMPLE to an owned Legacy YTD with two entries"]
    fn legacy_texture_sample() -> Result<()> {
        let path = std::path::PathBuf::from(std::env::var("VCLOTH_TEXTURE_SAMPLE")?);
        let first = Preview::load_at(&path, None, None, 0)?.render(0., 0., 1., 64, 64);
        let second = Preview::load_at(&path, None, None, 1)?.render(0., 0., 1., 64, 64);
        assert_ne!(first, second);
        assert!(Preview::load_at(&path, None, None, 2).is_err());
        Ok(())
    }

    #[test]
    fn mesh_pick_uses_visible_triangle() -> Result<()> {
        let triangle = |depth, alpha| Preview {
            vertices: vec![
                [-1., depth, -1., 0., 0.],
                [1., depth, -1., 1., 0.],
                [0., depth, 1., 0.5, 1.],
            ],
            normals: vec![[0.; 3]; 3],
            has_uv: vec![true; 3],
            triangles: vec![[0, 1, 2]],
            texture: Some(Texture {
                mips: Vec::new(),
                thumbnail: Default::default(),
                w: 1,
                h: 1,
                data: vec![255, 255, 255, alpha].into(),
            }),
            ..Default::default()
        };
        let mut scene = triangle(0., 255);
        let point = [0.5, 0.5];
        let hit = scene
            .pick_mesh(0., 0., 1., point)
            .context("Base triangle")?;
        assert_eq!((hit.layer, hit.triangle, hit.vertices), (0, 0, [0, 1, 2]));
        assert_eq!(hit.barycentric, [0.25, 0.25, 0.5]);
        assert_eq!(hit.uv, Some(point));
        scene.append(triangle(-0.1, 255))?;
        scene.parts[0].tint = [1., 0., 0.];
        let outfit = scene.render(0., 0., 1., 128, 128);
        scene.only_active = true;
        assert_eq!(scene.pick_mesh(0., 0., 1., point), Some(hit));
        assert_eq!(scene.pick_uv(0., 0., 1., point), Some(point));
        assert_ne!(scene.render(0., 0., 1., 128, 128), outfit);
        scene.only_active = false;
        assert_eq!(scene.render(0., 0., 1., 128, 128), outfit);
        assert_eq!(scene.pick_mesh(0., 0., 1., point).unwrap().layer, 1);
        assert!(scene.pick_uv(0., 0., 1., point).is_none());
        scene.sections.push(Section {
            end: 1,
            ..Default::default()
        });
        scene.parts[0].sections.push(Section {
            end: 1,
            ..Default::default()
        });
        scene.select_section(&scene.pick_mesh(0., 0., 1., point).unwrap());
        assert_eq!(scene.selected_section, 1);
        scene.visibility(Visibility::Toggle);
        assert_eq!(scene.pick_mesh(0., 0., 1., point), Some(hit));
        assert_eq!(scene.pick_uv(0., 0., 1., point), Some(point));
        scene.visibility(Visibility::Solo);
        assert_eq!(scene.pick_mesh(0., 0., 1., point).unwrap().layer, 1);
        scene.visibility(Visibility::Toggle);
        assert!(scene.pick_mesh(0., 0., 1., point).is_none());
        scene.visibility(Visibility::All);
        std::sync::Arc::make_mut(&mut scene.parts[0].texture.as_mut().unwrap().data)[3] = 0;
        assert_eq!(scene.pick_mesh(0., 0., 1., point), Some(hit));
        assert!(scene.pick_mesh(0., 0., 1., [0., 0.]).is_none());
        Ok(())
    }

    #[test]
    fn rejects_invalid_pointer() {
        assert!(Buffers(&[255; 8], 8).ptr(0).is_err());
    }
}
