use super::{Buffers, Resource, Texture, is_image};
use anyhow::{Result, ensure};
use glam::{Vec2, Vec3};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Source {
    External(usize),
    Shared(usize, usize),
    Embedded(usize),
}

#[derive(Default)]
pub(crate) struct MapLibrary {
    pub(super) files: Vec<std::path::PathBuf>,
    names: BTreeMap<String, Option<Source>>,
}
impl MapLibrary {
    // Quick Look only. Do not let nearby variations enter managed projects.
    pub(super) fn nearby(model: &Path, missing: &BTreeSet<String>) -> Result<Self> {
        let mut library = Self::default();
        let Some(stem) = model.file_stem().and_then(|s| s.to_str()) else {
            return Ok(library);
        };
        let wanted = missing
            .iter()
            .filter_map(|s| s.split_once(" · ").map(|(_, name)| name))
            .filter(|name| *name != "unnamed")
            .collect::<BTreeSet<_>>();
        if wanted.is_empty() {
            return Ok(library);
        }
        // Resolve each map independently, preferring high detail, then the
        // matching dictionary. A tie in a tier must never pick a random file.
        for direct in [
            Some(model.with_file_name(format!("{stem}+hi.ytd"))),
            Some(model.with_extension("ytd")),
            None,
        ] {
            let group = match direct {
                Some(path) => vec![path],
                None => Self::siblings(model)?,
            };
            let mut found = BTreeMap::new();
            for path in group {
                crate::progress::checkpoint()?;
                if !crate::project::store::unlinked(&path)
                    .ok()
                    .flatten()
                    .is_some_and(|m| m.is_file())
                {
                    continue;
                }
                let Ok((resource, _)) = Resource::system_pages(&path) else {
                    continue;
                };
                let Ok(dictionary) = entries(&resource.buffers(), 0x30) else {
                    continue;
                };
                let slot = library.files.len();
                for (index, entry) in dictionary.into_iter().enumerate() {
                    let Some(name) = entry.name else { continue };
                    if wanted.contains(name.as_str()) && !library.names.contains_key(&name) {
                        found
                            .entry(name)
                            .and_modify(|v| *v = None)
                            .or_insert(Some(Source::Shared(slot, index)));
                    }
                }
                library.files.push(path);
            }
            library.names.extend(found);
            if library.names.len() == wanted.len() {
                break;
            }
        }
        Ok(library)
    }

    fn siblings(model: &Path) -> Result<Vec<std::path::PathBuf>> {
        let folder = model
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut paths = Vec::new();
        if let Ok(files) = folder.read_dir() {
            for file in files {
                crate::progress::checkpoint()?;
                let Ok(file) = file else {
                    paths.clear();
                    break;
                };
                let path = file.path();
                if path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("ytd"))
                {
                    paths.push(path);
                    if paths.len() > 256 {
                        paths.clear();
                        break;
                    }
                }
            }
        }
        Ok(paths)
    }

    pub fn scan(folder: &Path) -> Result<Self> {
        let mut library = Self::default();
        for file in std::fs::read_dir(folder)? {
            crate::progress::checkpoint()?;
            let path = file?.path();
            if !path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ytd"))
                || !crate::project::store::unlinked(&path)?.is_some_and(|m| m.is_file())
            {
                continue;
            }
            ensure!(
                library.files.len() < 256,
                "Choose a folder with at most 256 YTDs"
            );
            let dict = Resource::open(&path)?;
            for (index, entry) in entries(&dict.buffers(), 0x30)?.into_iter().enumerate() {
                if let Some(name) = entry.name {
                    library
                        .names
                        .entry(name)
                        .and_modify(|v| *v = None)
                        .or_insert(Some(Source::Shared(library.files.len(), index)));
                }
            }
            library.files.push(path);
        }
        ensure!(
            !library.files.is_empty(),
            "No YTD dictionaries in this folder"
        );
        Ok(library)
    }
    pub fn refreshed(&self) -> Result<Self> {
        Self::scan(
            self.files
                .first()
                .and_then(|p| p.parent())
                .ok_or_else(|| anyhow::anyhow!("Choose a shared YTD folder"))?,
        )
    }
    pub fn matched_variations(
        &self,
        items: &[crate::pack::Item],
        indices: &BTreeSet<usize>,
        scratch: &Path,
    ) -> Result<Vec<(usize, crate::pack::Item)>> {
        let mut changes = Vec::new();
        let mut copied = BTreeSet::new();
        for &i in indices {
            crate::progress::checkpoint()?;
            let item = items
                .get(i)
                .ok_or_else(|| anyhow::anyhow!("Unknown garment"))?;
            if item.reserved_drawable || !item.textures.is_empty() {
                continue;
            }
            let mesh = super::Preview::load_with_maps(
                Path::new(&item.model),
                None,
                None,
                0,
                1.,
                Some(self),
            )?;
            if mesh
                .missing_maps
                .iter()
                .any(|name| name.starts_with("Diffuse ·"))
            {
                continue;
            }
            let Some(file) = mesh
                .surfaces
                .iter()
                .filter_map(|s| s.diffuse)
                .find_map(|idx| match mesh.materials[idx].source {
                    Source::Shared(file, _) => Some(file),
                    _ => None,
                })
            else {
                continue;
            };
            if mesh
                .materials
                .iter()
                .any(|m| matches!(m.source,Source::Shared(other,_) if other!=file))
            {
                continue;
            }
            let dest = scratch.join(format!("shared_{file}.ytd"));
            if copied.insert(file) {
                std::fs::copy(&self.files[file], &dest)?;
            }
            let mut next = item.clone();
            next.attach_variation(&dest, false, false)?;
            changes.push((i, next));
        }
        ensure!(
            !changes.is_empty(),
            "No untextured garment matched a single YTD. Check missing or duplicate diffuse names."
        );
        Ok(changes)
    }
    pub fn count(&self) -> usize {
        self.names.values().flatten().count()
    }
}

#[derive(Clone)]
pub(super) struct Material {
    pub source: Source,
    pub texture: Texture,
}

struct Entry {
    descriptor: usize,
    name: Option<String>,
}

pub(super) fn texture_name(b: &Buffers<'_>, descriptor: usize) -> Option<String> {
    let start = b.ptr(descriptor + 40).ok()?;
    let bytes = b.0.get(start..b.1)?;
    let end = bytes.iter().take(1024).position(|&byte| byte == 0)?;
    (end > 0).then(|| String::from_utf8_lossy(&bytes[..end]).to_ascii_lowercase())
}

fn entries(b: &Buffers<'_>, list: usize) -> Result<Vec<Entry>> {
    // An empty embedded dictionary need not allocate a descriptor list.
    if b.short(list + 8)? == 0 {
        return Ok(Vec::new());
    }
    Ok(b.list(list)?
        .into_iter()
        .map(|descriptor| Entry {
            descriptor,
            name: texture_name(b, descriptor),
        })
        .collect())
}

fn shader_group(b: &Buffers<'_>, drawable: usize) -> Option<usize> {
    b.ptr(drawable + 0x10)
        .ok()
        .filter(|offset| offset + 0x20 <= b.1)
}

fn embedded_list(b: &Buffers<'_>, group: usize) -> Option<usize> {
    b.ptr(group + 8)
        .ok()
        .filter(|offset| offset + 0x40 <= b.1)
        .map(|offset| offset + 0x30)
}

#[derive(Debug)]
struct Sampler {
    descriptor: usize,
    name: Option<String>,
}

#[derive(Default)]
pub(super) struct Shader {
    diffuse: Option<Sampler>,
    normal: Option<Sampler>,
    specular: Option<Sampler>,
    bumpiness: Option<f32>,
    intensity: Option<f32>,
    falloff: Option<f32>,
    specular_mask: Option<Vec3>,
    pub uv_animation: bool,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Surface {
    pub missing: bool,
    pub diffuse: Option<usize>,
    pub normal: Option<usize>,
    pub specular: Option<usize>,
    pub bumpiness: f32,
    pub shine: Option<[f32; 2]>,
    pub shader_slot: Option<usize>,
    pub specular_mask: Vec3,
    pub mixed_skin: bool,
    pub uv_material: Option<(usize, usize)>,
}

impl Shader {
    // Some lower-body drawables share one shader between bare skin and cloth.
    // Restrict the preview mask to the matched freemode map set and authored
    // gloss profile. Never classify the diffuse colour or the filename alone.
    fn mixed_skin(&self) -> bool {
        if self.intensity != Some(1.) || self.falloff != Some(250.)
            || self.specular_mask.is_some_and(|mask| mask != Vec3::X)
        {
            return false;
        }
        let Some(diffuse) = self.diffuse.as_ref().and_then(|s| s.name.as_deref()) else {
            return false;
        };
        let Some((slot, variation)) = diffuse.split_once("_diff_") else { return false };
        let Some((index, suffix)) = variation.split_once('_') else { return false };
        if !matches!(slot, "lowr" | "feet") || !index.bytes().all(|b| b.is_ascii_digit())
            || index.is_empty() || !suffix.ends_with("_whi")
        {
            return false;
        }
        let matches_map = |sampler: &Option<Sampler>, role: &str| {
            sampler.as_ref().and_then(|s| s.name.as_ref())
                .is_some_and(|name| name == &format!("{slot}_{role}_{index}"))
        };
        matches_map(&self.normal, "normal") && matches_map(&self.specular, "spec")
    }
}

// Mirror the smooth transition in viewport.hlsl. The red/blue region of
// the matched specular map is distinct from its low-blue fabric regions.
pub(super) fn skin_gain(sample: glam::Vec4, mode: super::lighting::SkinHighlights) -> f32 {
    use super::lighting::SkinHighlights::*;
    let gain = match mode {
        Original => return 1.,
        Soft => 0.22,
        Matte => 0.,
    };
    let rgb = sample.truncate() / 255.;
    let weight = ((rgb.z - 0.55) * 4.).clamp(0., 1.)
        * ((rgb.x - rgb.y - 0.2) * 5.).clamp(0., 1.);
    1. + (gain - 1.) * weight
}

impl Surface {
    pub fn highlight(self, [amount, falloff]: [f32; 2], sample: glam::Vec4) -> [f32; 2] {
        let rgb = sample.truncate() / 255.;
        let mask = Vec3::new(rgb.x * rgb.x, rgb.y * rgb.y, rgb.z);
        [
            amount * mask.dot(self.specular_mask),
            falloff * sample.w / 255.,
        ]
    }
}

#[derive(Clone, Copy)]
pub(super) struct TangentBasis {
    pub(super) tangent: Vec3,
    pub(super) bitangent: Vec3,
}

impl TangentBasis {
    pub fn new(du: Vec2, dv: Vec2, ab: Vec3, ac: Vec3) -> Option<Self> {
        let det = du.perp_dot(dv);
        if det.abs() <= 1e-8 {
            return None;
        }
        Some(Self {
            tangent: ((ab * dv.y - ac * du.y) * det.signum()).try_normalize()?,
            bitangent: ((ac * du.x - ab * dv.x) * det.signum()).try_normalize()?,
        })
    }

    pub fn normal(self, normal: Vec3, sample: glam::Vec4, bumpiness: f32) -> Vec3 {
        let xy = Vec2::new(sample.x, sample.y) * (2. / 255.) - Vec2::ONE;
        let z = (1. - xy.length_squared()).max(0.).sqrt();
        let Some(tangent) = (self.tangent - normal * normal.dot(self.tangent)).try_normalize()
        else {
            return normal;
        };
        let binormal = normal.cross(tangent);
        let handedness = if binormal.dot(self.bitangent) < 0. {
            -1.
        } else {
            1.
        };
        (tangent * xy.x * bumpiness + binormal * xy.y * bumpiness * handedness + normal * z)
            .try_normalize()
            .unwrap_or(normal)
    }
}

fn read_shader(b: &Buffers<'_>, shader: usize) -> Option<Shader> {
    const DIFFUSE: usize = 0xf1fe2b71;
    const BUMP: usize = 0x46b7c64f;
    const SPECULAR: usize = 0x608799c6;
    const BUMPINESS: usize = 0xf6712b81;
    const SPECULAR_INTENSITY: usize = 0xf418334f;
    const SPECULAR_FALLOFF: usize = 0x87744680;
    const SPECULAR_MASK: usize = 0xff11711d;
    const GLOBAL_ANIM_UV0: usize = 0xd79bfc1e;
    const GLOBAL_ANIM_UV1: usize = 0xba54c190;
    let start = b.ptr(shader).ok()?;
    let count = usize::from(b.read::<1>(shader + 16).ok()?[0]);
    let hashes = start + b.short(shader + 20).ok()?;
    if hashes < start + 16 * count || hashes + 4 * count > b.1 {
        return None;
    }
    let mut maps = Shader::default();
    for index in 0..count {
        let parameter = start + 16 * index;
        let hash = b.word(hashes + 4 * index).ok()?;
        let kind = b.read::<1>(parameter).ok()?[0];
        let sampler = || {
            let descriptor = b.ptr(parameter + 8).ok()?;
            Some(Sampler {
                descriptor,
                name: texture_name(b, descriptor),
            })
        };
        let vector = || {
            b.ptr(parameter + 8)
                .ok()
                .filter(|&offset| offset >= start + 16 * count && offset + 16 <= hashes)
        };
        let scalar = || b.float(vector()?).ok();
        match (kind, hash) {
            (0, DIFFUSE) => maps.diffuse = sampler(),
            (0, BUMP) => maps.normal = sampler(),
            (0, SPECULAR) => maps.specular = sampler(),
            (1, BUMPINESS) => maps.bumpiness = scalar(),
            (1, SPECULAR_INTENSITY) => maps.intensity = scalar(),
            (1, SPECULAR_FALLOFF) => maps.falloff = scalar(),
            (1, GLOBAL_ANIM_UV0 | GLOBAL_ANIM_UV1) => maps.uv_animation = true,
            (1, SPECULAR_MASK) => {
                maps.specular_mask = vector().and_then(|at| {
                    Some(Vec3::new(
                        b.float(at).ok()?,
                        b.float(at + 4).ok()?,
                        b.float(at + 8).ok()?,
                    ))
                });
            }
            _ => {}
        }
    }
    Some(maps)
}

pub(super) fn shaders(b: &Buffers<'_>, drawable: usize) -> Vec<Option<Shader>> {
    shader_group(b, drawable)
        .and_then(|group| b.list(group + 0x10).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|shader| read_shader(b, shader))
        .collect()
}

/// Shader usage keyed by the embedded texture descriptor, independent of list order.
pub(crate) fn embedded_roles(b: &Buffers<'_>) -> Result<BTreeMap<usize, u8>> {
    let drawables = b.list(0x30)?;
    let mut descriptors = BTreeSet::new();
    let mut dictionaries = BTreeMap::new();
    for &drawable in &drawables {
        crate::progress::checkpoint()?;
        if let Some(list) = shader_group(b, drawable).and_then(|g| embedded_list(b, g))
            && let std::collections::btree_map::Entry::Vacant(e) = dictionaries.entry(list)
        {
            let entries = entries(b, list)?;
            descriptors.extend(entries.iter().map(|e| e.descriptor));
            e.insert(entries);
        }
    }
    let mut roles = BTreeMap::new();
    for drawable in drawables {
        crate::progress::checkpoint()?;
        let local = shader_group(b, drawable)
            .and_then(|g| embedded_list(b, g))
            .and_then(|list| dictionaries.get(&list));
        for shader in shaders(b, drawable).into_iter().flatten() {
            for (sampler, role) in [
                (shader.diffuse, 1u8),
                (shader.normal, 2),
                (shader.specular, 4),
            ] {
                let Some(sampler) = sampler else { continue };
                let descriptor = if descriptors.contains(&sampler.descriptor) {
                    Some(sampler.descriptor)
                } else {
                    sampler.name.as_deref().and_then(|name| {
                        let mut matches = local?.iter().filter(|e| e.name.as_deref() == Some(name));
                        let entry = matches.next()?;
                        matches.next().is_none().then_some(entry.descriptor)
                    })
                };
                if let Some(descriptor) = descriptor {
                    *roles.entry(descriptor).or_insert(0) |= role;
                }
            }
        }
    }
    Ok(roles)
}

pub(super) fn shader_index(b: &Buffers<'_>, model: usize, geometry_index: usize) -> Option<usize> {
    if b.read::<8>(model + 0x20).ok()? == [0; 8] {
        return Some(0);
    }
    let offset = b.ptr(model + 0x20).ok()? + geometry_index * 2;
    (offset + 2 <= b.1).then(|| b.short(offset).ok()).flatten()
}

pub(super) fn variation_key(name: &str) -> Option<(&str, &str)> {
    let (stem, tail) = name.rsplit_once("_diff_")?;
    let mut parts = tail.splitn(3, '_');
    let id = parts.next()?;
    let variation = parts.next()?;
    (id.len() == 3
        && id.bytes().all(|b| b.is_ascii_digit())
        && variation.len() == 1
        && variation.as_bytes()[0].is_ascii_lowercase())
    .then_some((stem, id))
}

// Repacked garments can retain unrelated original slot numbers in the
// shader and the YTD. Only infer a binding for a lone clothing diffuse.
fn lone_diffuse(entries: &[Entry]) -> bool {
    matches!(entries, [entry] if entry.name.as_deref().and_then(variation_key).is_some())
}

#[test]
fn repacked_diffuse_requires_one_unambiguous_color_map() {
    let entry = |name: &str| Entry {
        descriptor: 0,
        name: Some(name.into()),
    };
    assert!(lone_diffuse(&[entry("jbib_diff_003_c_uni")]));
    assert!(!lone_diffuse(&[entry("jbib_normal_003_c_uni")]));
    assert!(!lone_diffuse(&[
        entry("jbib_diff_000_a_uni"),
        entry("jbib_diff_001_a_uni")
    ]));
}

struct External {
    file: Resource,
    entries: Vec<Entry>,
}

pub(super) struct Catalog<'a> {
    shared: Option<&'a MapLibrary>,
    pub missing: BTreeSet<String>,
    pub missing_diffuse: BTreeSet<String>,
    embedded_file: &'a Resource,
    embedded: Vec<Entry>,
    embedded_indices: BTreeMap<usize, usize>,
    external: Option<External>,
    selected: usize,
    cache: BTreeMap<Source, Option<usize>>,
    pixels: usize,
    pub materials: Vec<Material>,
    pub audit_sizes: Option<Vec<(usize, usize)>>,
}

impl<'a> Catalog<'a> {
    pub fn new(
        file: &'a Resource,
        drawables: &[usize],
        external: Option<&Path>,
        selected: usize,
        shared: Option<&'a MapLibrary>,
    ) -> Result<Self> {
        let b = file.buffers();
        let mut embedded = Vec::new();
        let mut embedded_indices = BTreeMap::new();
        let mut seen_lists = BTreeSet::new();
        for &drawable in drawables {
            let Some(list) = shader_group(&b, drawable).and_then(|group| embedded_list(&b, group))
            else {
                continue;
            };
            if !seen_lists.insert(list) {
                continue;
            }
            for entry in entries(&b, list).unwrap_or_default() {
                if let std::collections::btree_map::Entry::Vacant(slot) =
                    embedded_indices.entry(entry.descriptor)
                {
                    ensure!(embedded.len() < 512, "Too many embedded textures");
                    slot.insert(embedded.len());
                    embedded.push(entry);
                }
            }
        }
        let external = external
            .filter(|path| !is_image(path))
            .map(|path| -> Result<_> {
                let file = Resource::open(path)?;
                let entries = entries(&file.buffers(), 0x30)?;
                ensure!(
                    selected < entries.len(),
                    "Texture entry {selected} is unavailable"
                );
                Ok(External { file, entries })
            })
            .transpose()?;
        Ok(Self {
            shared,
            missing: BTreeSet::new(),
            missing_diffuse: BTreeSet::new(),
            embedded_file: file,
            embedded,
            embedded_indices,
            external,
            selected,
            cache: BTreeMap::new(),
            pixels: 0,
            materials: Vec::new(),
            audit_sizes: None,
        })
    }

    fn resolve(
        &self,
        b: &Buffers<'_>,
        drawable: usize,
        sampler: &Sampler,
        variation: bool,
    ) -> Option<Source> {
        if let Some(&index) = self.embedded_indices.get(&sampler.descriptor) {
            return Some(Source::Embedded(index));
        }
        let name = sampler.name.as_deref()?;
        if let Some(list) = shader_group(b, drawable).and_then(|group| embedded_list(b, group))
            && let Ok(entries) = b.list(list)
        {
            let mut matches = entries
                .iter()
                .filter_map(|entry| self.embedded_indices.get(entry))
                .filter(|&&i| self.embedded[i].name.as_deref() == Some(name));
            if let Some(&index) = matches.next()
                && matches.next().is_none()
            {
                return Some(Source::Embedded(index));
            }
        }
        let external = self.external.as_ref()?;
        let matching = |entry: &Entry| entry.name.as_deref() == Some(name);
        let mut exact = external
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| matching(entry));
        if let Some((index, _)) = exact.next() {
            return if exact.next().is_none() {
                Some(Source::External(index))
            } else {
                matching(&external.entries[self.selected])
                    .then_some(Source::External(self.selected))
            };
        }
        if !variation {
            return None;
        }
        let key = variation_key(name)?;
        if lone_diffuse(&external.entries) {
            return Some(Source::External(0));
        }
        let matching_variation =
            |entry: &Entry| entry.name.as_deref().and_then(variation_key) == Some(key);
        if matching_variation(&external.entries[self.selected]) {
            return Some(Source::External(self.selected));
        }
        let mut candidates = external
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| matching_variation(entry));
        let (index, _) = candidates.next()?;
        candidates
            .next()
            .is_none()
            .then_some(Source::External(index))
    }

    fn decode(&mut self, source: Source) -> Option<usize> {
        let shared;
        let (b, entry, entries) = match source {
            Source::Shared(file, index) => {
                let library = self.shared?;
                let path = library.files.get(file)?;
                crate::project::store::unlinked(path).ok()??;
                let file = Resource::open(path).ok()?;
                let entries = entries(&file.buffers(), 0x30).ok()?;
                shared = External { file, entries };
                let entry = shared.entries.get(index)?;
                if library.names.get(entry.name.as_ref()?) != Some(&Some(source)) {
                    return None;
                }
                (shared.file.buffers(), entry, &shared.entries)
            }
            Source::Embedded(index) => (
                self.embedded_file.buffers(),
                &self.embedded[index],
                &self.embedded,
            ),
            Source::External(index) => {
                let external = self.external.as_ref()?;
                (
                    external.file.buffers(),
                    &external.entries[index],
                    &external.entries,
                )
            }
        };
        let descriptor = entry.descriptor;
        let pixels = b.short(descriptor + 80).ok()? * b.short(descriptor + 82).ok()?;
        if self.pixels + pixels > 64 * 1024 * 1024 {
            return None;
        }
        if let Some(sizes) = &mut self.audit_sizes {
            // Audits resolve only embedded maps. Check the very same byte ranges
            // as the renderer, without expanding BC blocks or lower mip levels.
            debug_assert!(matches!(source, Source::Embedded(_)));
            let _t = crate::profile::span("mesh.texture_layout");
            let layout =
                Texture::layout(&b, descriptor, entries.iter().map(|e| e.descriptor)).ok()?;
            self.pixels += pixels;
            sizes.push((layout.w, layout.h));
            return Some(sizes.len() - 1);
        }
        let texture =
            Texture::from_descriptor(&b, descriptor, entries.iter().map(|e| e.descriptor)).ok()?;
        self.pixels += pixels;
        let index = self.materials.len();
        self.materials.push(Material { source, texture });
        Some(index)
    }

    fn material(
        &mut self,
        b: &Buffers<'_>,
        drawable: usize,
        sampler: Option<&Sampler>,
        variation: bool,
    ) -> Option<usize> {
        let sampler = sampler?;
        let source = self.resolve(b, drawable, sampler, variation).or_else(|| {
            self.shared?
                .names
                .get(sampler.name.as_ref()?)
                .copied()
                .flatten()
        })?;
        if let Some(&index) = self.cache.get(&source) {
            return index;
        }
        let index = self.decode(source);
        self.cache.insert(source, index);
        index
    }

    pub fn surface(&mut self, b: &Buffers<'_>, drawable: usize, shader: &Shader) -> Surface {
        let diffuse = self.material(b, drawable, shader.diffuse.as_ref(), true);
        let normal = self.material(b, drawable, shader.normal.as_ref(), false);
        let specular = self.material(b, drawable, shader.specular.as_ref(), false);
        let shine =
            if specular.is_some() || (shader.intensity.is_some() && shader.falloff.is_some()) {
                Some([
                    shader.intensity.unwrap_or(0.25).clamp(0., 16.),
                    shader.falloff.unwrap_or(16.).clamp(1., 512.),
                ])
            } else {
                None
            };
        if diffuse.is_none()
            && let Some(sampler) = &shader.diffuse
        {
            self.missing_diffuse
                .insert(sampler.name.clone().unwrap_or_default());
        }
        let mut missing = false;
        for (kind, sampler, resolved) in [
            ("Diffuse", &shader.diffuse, diffuse),
            ("Normal", &shader.normal, normal),
            ("Specular", &shader.specular, specular),
        ] {
            if resolved.is_none()
                && let Some(sampler) = sampler
            {
                missing = true;
                self.missing.insert(format!(
                    "{kind} · {}",
                    sampler.name.as_deref().unwrap_or("unnamed")
                ));
            }
        }
        Surface {
            missing,
            mixed_skin: shader.mixed_skin(),
            diffuse,
            normal,
            specular,
            shader_slot: None,
            uv_material: None,
            bumpiness: shader.bumpiness.unwrap_or(1.).clamp(0., 8.),
            shine,
            specular_mask: shader
                .specular_mask
                .unwrap_or(Vec3::X)
                .clamp(Vec3::ZERO, Vec3::ONE),
        }
    }

    pub fn fallback(&self) -> Result<Option<Texture>> {
        self.external
            .as_ref()
            .map(|resource| {
                Texture::from_descriptor(
                    &resource.file.buffers(),
                    resource.entries[self.selected].descriptor,
                    resource.entries.iter().map(|e| e.descriptor),
                )
            })
            .transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::super::Preview;
    use super::*;
    use image::{Rgba, RgbaImage};
    use std::path::PathBuf;

    #[test]
    fn mixed_skin_preserves_fabric_and_unmatched_maps() {
        use super::super::lighting::SkinHighlights::*;
        let fabric = glam::Vec4::new(74., 28., 54., 255.);
        let skin = glam::Vec4::new(186., 53., 231., 255.);
        for mode in [Original, Soft, Matte] {
            assert_eq!(skin_gain(fabric, mode), 1.);
        }
        assert_eq!(skin_gain(skin, Original), 1.);
        assert!((skin_gain(skin, Soft) - 0.22).abs() < 1e-6);
        assert_eq!(skin_gain(skin, Matte), 0.);
        let map = |name: &str| Some(Sampler { descriptor: 0, name: Some(name.to_owned()) });
        let mut shader = Shader {
            diffuse: map("lowr_diff_001_a_whi"),
            normal: map("lowr_normal_001"),
            specular: map("lowr_spec_001"),
            intensity: Some(1.),
            falloff: Some(250.),
            ..Default::default()
        };
        assert!(shader.mixed_skin());
        shader.specular = map("lowr_spec_002");
        assert!(!shader.mixed_skin());
        shader.specular = map("lowr_spec_001");
        shader.diffuse = map("lowr_diff_001_a_uni");
        assert!(!shader.mixed_skin());
    }

    fn solid(pixel: [u8; 4]) -> Texture {
        Texture {
            mips: Vec::new(),
            thumbnail: Default::default(),
            w: 1,
            h: 1,
            data: pixel.to_vec().into(),
        }
    }

    #[test]
    fn preview_paints_only_selected_triangles_and_keeps_full_override() {
        let mut preview = Preview {
            vertices: vec![
                [-2., 0., -1., 0., 0.],
                [0., 0., -1., 1., 0.],
                [-2., 0., 1., 0., 1.],
                [0., 0., -1., 0., 0.],
                [2., 0., -1., 1., 0.],
                [2., 0., 1., 1., 1.],
            ],
            normals: vec![[0., 0., 1.]; 6],
            has_uv: vec![true; 6],
            triangles: vec![[0, 1, 2], [3, 4, 5]],
            surfaces: vec![
                Surface {
                    diffuse: Some(1),
                    ..Default::default()
                },
                Surface {
                    diffuse: Some(0),
                    ..Default::default()
                },
            ],
            materials: vec![
                Material {
                    source: Source::External(1),
                    texture: solid([255, 0, 0, 255]),
                },
                Material {
                    source: Source::Embedded(0),
                    texture: solid([0, 0, 255, 255]),
                },
            ],
            ..Default::default()
        };
        let left = [0.28, 0.56];
        let right = [0.72, 0.56];
        assert!(preview.pick_texture_uv(0., 0., 1., left, 0, true).is_some());
        assert!(
            preview
                .pick_texture_uv(0., 0., 1., left, 1, false)
                .is_none()
        );
        assert!(
            preview
                .pick_texture_uv(0., 0., 1., right, 1, false)
                .is_some()
        );
        let original = preview.render(0., 0., 1., 100, 100);
        assert!(preview.set_texture_entry(
            0,
            true,
            RgbaImage::from_pixel(1, 1, Rgba([0, 255, 0, 255]))
        ));
        let edited = preview.render(0., 0., 1., 100, 100);
        let pixel = |uv: [f32; 2]| 4 * ((uv[1] * 100.) as usize * 100 + (uv[0] * 100.) as usize);
        let a = pixel(left);
        let b = pixel(right);
        assert_ne!(original[a..a + 4], edited[a..a + 4]);
        assert_eq!(original[b..b + 4], edited[b..b + 4]);
        preview.set_texture(RgbaImage::from_pixel(1, 1, Rgba([255, 255, 255, 255])));
        let overridden = preview.render(0., 0., 1., 100, 100);
        assert_ne!(overridden[a..a + 4], edited[a..a + 4]);
        assert_ne!(overridden[b..b + 4], edited[b..b + 4]);
    }

    #[test]
    fn normal_and_specular_maps_change_only_the_bound_surface() {
        let mut preview = Preview {
            vertices: vec![
                [-2., 0., -1., 0., 0.],
                [0., 0., -1., 1., 0.],
                [-2., 0., 1., 0., 1.],
                [0., 0., -1., 0., 0.],
                [2., 0., -1., 1., 0.],
                [2., 0., 1., 1., 1.],
            ],
            normals: vec![[0., -1., 0.]; 6],
            triangles: vec![[0, 1, 2], [3, 4, 5]],
            surfaces: vec![
                Surface {
                    normal: Some(0),
                    specular: Some(1),
                    bumpiness: 1.,
                    shine: Some([0.5, 4.]),
                    specular_mask: Vec3::X,
                    ..Default::default()
                },
                Surface::default(),
            ],
            materials: vec![
                Material {
                    source: Source::Embedded(0),
                    texture: solid([225, 128, 0, 255]),
                },
                Material {
                    source: Source::Embedded(1),
                    texture: solid([0, 255, 255, 255]),
                },
            ],
            ..Default::default()
        };
        preview.texture = Some(solid([100, 100, 100, 255]));
        assert_eq!(preview.material_map_counts(), [0, 1, 1]);
        let limits = crate::audit::TextureLimits([1024, 512, 2048]);
        assert!(preview.embedded_size_warning(limits).is_none());
        preview.materials[0].texture.w = 1024;
        preview.materials[1].texture.w = 1024;
        let warning = preview.embedded_size_warning(limits).unwrap();
        assert!(warning.contains("normal") && !warning.contains("specular"));
        preview.materials[0].texture = solid([225, 128, 0, 255]);
        preview.materials[1].texture = solid([0, 255, 255, 255]);
        let render = |preview: &Preview| preview.render(0., 0., 1., 100, 100);
        preview.material_maps_enabled = false;
        let plain = render(&preview);
        preview.material_maps_enabled = true;
        let tilted = render(&preview);
        let left = 4 * (56 * 100 + 28);
        let right = 4 * (56 * 100 + 72);
        assert!(tilted[left] < plain[left]);
        assert_eq!(tilted[right], plain[right]);
        assert!(preview.set_texture_entry(1, true, RgbaImage::from_pixel(1, 1, Rgba([255; 4]))));
        let glossy = render(&preview);
        assert!(glossy[left] > tilted[left]);
        assert_eq!(glossy[right], tilted[right]);
        preview.surfaces[0].missing = true;
        preview.highlight_missing = true;
        let marked = render(&preview);
        assert_eq!(&marked[left..left + 3], &[255, 35, 165]);
        assert_eq!(marked[right], glossy[right]);
        preview.highlight_missing = false;
        preview.set_texture(RgbaImage::from_pixel(1, 1, Rgba([100, 100, 100, 255])));
        assert_eq!(render(&preview), plain);
    }

    #[test]
    fn reads_global_animation_flag_from_shader_parameter() {
        let mut data = [0u8; 128];
        data[..4].copy_from_slice(&0x5000_0030u32.to_le_bytes());
        data[16] = 1;
        data[20] = 16;
        data[0x30] = 1;
        data[0x40..0x44].copy_from_slice(&0xd79bfc1eu32.to_le_bytes());
        assert!(
            read_shader(&Buffers(&data, data.len()), 0)
                .unwrap()
                .uv_animation
        );
        data[0x40..0x44].fill(0);
        assert!(
            !read_shader(&Buffers(&data, data.len()), 0)
                .unwrap()
                .uv_animation
        );
    }

    #[test]
    fn legacy_shader_indices_follow_geometry_order_and_diffuse_parameters() -> Result<()> {
        let mut data = vec![0; 1032];
        let mut write = |at: usize, value: u32| {
            data[at..at + 4].copy_from_slice(&value.to_le_bytes());
        };
        // A second drawable has an empty dictionary with a null list pointer.
        write(0x30, 0x50000060);
        write(0x38, 2);
        write(0x60, 0x50000000);
        write(0x68, 0x50000340);
        write(0x350, 0x500003a0);
        write(0x3a8, 0x500003c0);
        // Two geometries point to shader slots in reverse order.
        write(0x10, 0x50000040);
        write(0x48, 0x50000080);
        write(0x50, 0x500000c0);
        write(0x58, 2);
        write(0xb0, 0x500000d0);
        write(0xb8, 2);
        write(0xc0, 0x50000100);
        write(0xc8, 0x50000130);
        write(0xd0, 0x50000200);
        write(0xd8, 0x50000280);
        write(0x1e0, 0x500000f0);
        write(0xf0, 1);
        // Shader zero references a separate texture descriptor stub by name.
        write(0x100, 0x50000160);
        write(0x110, 1);
        write(0x114, 16);
        write(0x168, 0x50000300);
        write(0x170, 0xf1fe2b71);
        // Shader one references an embedded descriptor directly. The earlier
        // texture parameter is a bump map and must not become diffuse.
        write(0x130, 0x50000180);
        write(0x140, 2);
        write(0x144, 32);
        write(0x188, 0x50000200);
        write(0x198, 0x50000280);
        write(0x1a0, 0x46b7c64f);
        write(0x1a4, 0xf1fe2b71);
        for (i, descriptor) in [0x200, 0x280].into_iter().enumerate() {
            write(descriptor + 40, 0x50000380 + (i as u32 * 16));
            write(descriptor + 80, 1 | (1 << 16));
            write(descriptor + 84, 4 << 16);
            write(descriptor + 88, 32);
            write(descriptor + 112, 0x60000000 + (i as u32 * 4));
        }
        write(0x328, 0x50000380);
        data[0x380..0x384].copy_from_slice(b"left");
        data[0x390..0x395].copy_from_slice(b"right");
        data[1024..].copy_from_slice(&[255, 0, 0, 255, 0, 0, 255, 255]);
        let file = Resource(data, 1024);
        let b = file.buffers();
        assert_eq!(
            embedded_roles(&b)?,
            BTreeMap::from([(0x200, 3), (0x280, 1)])
        );
        let shaders = shaders(&b, 0);
        let mut catalog = Catalog::new(&file, &[0], None, 0, None)?;
        let bound = (0..2)
            .map(|geometry| {
                let shader = shader_index(&b, 0x1c0, geometry).unwrap();
                catalog
                    .surface(&b, 0, shaders[shader].as_ref().unwrap())
                    .diffuse
                    .unwrap()
            })
            .collect::<Vec<_>>();
        let mut audit = Catalog::new(&file, &[0], None, 0, None)?;
        audit.audit_sizes = Some(Vec::new());
        for (geometry, expected) in bound.iter().enumerate() {
            let shader = shader_index(&b, 0x1c0, geometry).unwrap();
            let actual = audit.surface(&b, 0, shaders[shader].as_ref().unwrap());
            assert_eq!(actual.diffuse, Some(*expected));
            let texture = &catalog.materials[*expected].texture;
            assert_eq!(
                audit.audit_sizes.as_ref().unwrap()[*expected],
                (texture.w, texture.h)
            );
        }
        assert!(audit.materials.is_empty());
        assert_eq!(catalog.materials[bound[0]].source, Source::Embedded(1));
        assert_eq!(
            catalog.materials[bound[0]].texture.data.as_slice(),
            [0, 0, 255, 255]
        );
        assert_eq!(catalog.materials[bound[1]].source, Source::Embedded(0));
        assert_eq!(
            catalog.materials[bound[1]].texture.data.as_slice(),
            [255, 0, 0, 255]
        );
        Ok(())
    }

    #[test]
    #[ignore = "Set VCLOTH_MATERIAL_YDD, VCLOTH_MATERIAL_YTD and VCLOTH_EMBEDDED_YDD to owned representative Legacy garments"]
    fn legacy_material_fixtures() -> Result<()> {
        let fixture = |name: &str| {
            std::env::var_os(name)
                .map(PathBuf::from)
                .ok_or_else(|| anyhow::anyhow!("Set {name}"))
        };
        let ydd = fixture("VCLOTH_MATERIAL_YDD")?;
        let ytd = fixture("VCLOTH_MATERIAL_YTD")?;
        let mut external = Preview::load(&ydd, Some(&ytd))?;
        assert!(
            external
                .surfaces
                .iter()
                .any(|surface| surface.diffuse.is_some())
        );
        assert!(
            external
                .materials
                .iter()
                .any(|item| item.source == Source::External(0))
        );
        assert!(external.set_texture_entry(0, false, RgbaImage::from_pixel(1, 1, Rgba([255; 4]))));
        let ydd = fixture("VCLOTH_EMBEDDED_YDD")?;
        let mut embedded = Preview::load(&ydd, None)?;
        assert!(
            embedded
                .material_map_counts()
                .into_iter()
                .all(|count| count > 0)
        );
        let shaded = embedded.render(0., 0., 1., 128, 128);
        embedded.material_maps_enabled = false;
        assert_ne!(shaded, embedded.render(0., 0., 1., 128, 128));
        let index = embedded
            .materials
            .iter()
            .find_map(|item| match item.source {
                Source::Embedded(index) => Some(index),
                _ => None,
            })
            .expect("expected embedded diffuse texture");
        assert!(
            crate::texture::TextureEditor::entries(&ydd)?
                .get(index)
                .is_some()
        );
        assert!(embedded.set_texture_entry(
            index,
            true,
            RgbaImage::from_pixel(1, 1, Rgba([255; 4]))
        ));
        Ok(())
    }
}
