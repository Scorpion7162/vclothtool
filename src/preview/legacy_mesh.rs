//! Read-only checked Legacy v165 YDD inspector for Fit to Body.
//! Preserves physical stream addresses, full 16-slot declarations, bone palettes,
//! embedded skeleton metadata, and verified bounds spaces without flattening LODs.

#![allow(dead_code)]

use super::{Resource, drawable_lod, rig::Rig};
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

const MAX_CUMULATIVE_ELEMENTS: usize = 8_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct PartKey {
    pub(crate) drawable: u32,
    pub(crate) lod: u8,
    pub(crate) model: u32,
    pub(crate) geometry: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Field {
    pub(crate) semantic: u8,
    pub(crate) kind: u8,
    pub(crate) offset: usize,
    pub(crate) width: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Stream {
    pub(crate) base: usize,
    pub(crate) count: usize,
    pub(crate) stride: usize,
    pub(crate) flags: u32,
    pub(crate) types: u64,
    pub(crate) fields: Vec<Field>,
}

impl Stream {
    pub(crate) fn field(&self, semantic: u8) -> Option<&Field> {
        self.fields.iter().find(|f| f.semantic == semantic)
    }

    pub(crate) fn end(&self) -> Result<usize> {
        self.count
            .checked_mul(self.stride)
            .and_then(|n| self.base.checked_add(n))
            .context("Vertex stream range overflow")
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum BoundsSpace {
    /// Drawable AABB/sphere matches vertex rest coordinates directly.
    Zero,
    /// Drawable AABB/sphere is shifted by (0, 0, +1.0 m) from vertex rest coordinates
    /// (observed on stock Rockstar mp_f_freemode_01 / mp_m_freemode_01 YDDs).
    PlusOneZ,
    /// Unrecognized offset between vertex union and drawable AABB.
    Unknown([f64; 3]),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ModelBoundsRef {
    pub(crate) drawable: u32,
    pub(crate) lod: u8,
    pub(crate) model: u32,
    pub(crate) offset: usize,
    pub(crate) entry_count: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BoundsRef {
    pub(crate) drawable: u32,
    pub(crate) drawable_offset: usize,
    pub(crate) space: BoundsSpace,
    pub(crate) model_bounds: Vec<ModelBoundsRef>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BoneMeta {
    pub(crate) index: u16,
    pub(crate) tag: u16,
    pub(crate) parent: Option<u16>,
    pub(crate) name: String,
    pub(crate) rest_translation: [f64; 3],
    pub(crate) rest_rotation: [f64; 4],
    pub(crate) rest_scale: [f64; 3],
}

#[derive(Debug, Clone)]
pub(crate) struct Part {
    pub(crate) key: PartKey,
    pub(crate) stream: usize,
    pub(crate) positions: Vec<[f64; 3]>,
    pub(crate) normals: Vec<[f64; 3]>,
    pub(crate) triangles: Vec<[u32; 3]>,
    pub(crate) skin_bones: Vec<[u16; 4]>,
    pub(crate) skin_weights: Vec<[u8; 4]>,
    pub(crate) palette: Vec<u16>,
    pub(crate) ib_base: usize,
}

pub(crate) struct LegacyMesh {
    pub(crate) header: [u8; 16],
    pub(crate) sha256: String,
    pub(crate) raw_bytes: Vec<u8>,
    pub(crate) inflated: Vec<u8>,
    pub(crate) system_size: usize,
    pub(crate) drawables: u32,
    pub(crate) skeletons: Vec<Option<Vec<BoneMeta>>>,
    pub(crate) streams: Vec<Stream>,
    pub(crate) parts: Vec<Part>,
    pub(crate) bounds: Vec<BoundsRef>,
}

fn declaration_width(kind: u8) -> Result<usize> {
    match kind {
        1 | 2 | 8..=10 => Ok(4),
        3 | 5 => Ok(8),
        6 => Ok(12),
        7 => Ok(16),
        _ => bail!("Unsupported vertex declaration field type {kind}"),
    }
}

pub(super) fn parse_declaration(flags: u32, types: u64, stride: usize) -> Result<Vec<Field>> {
    ensure!(
        flags & 1 != 0 && (types & 15) == 6,
        "Unsupported position format (expected float3)"
    );
    let mut fields = Vec::new();
    let mut offset = 0usize;
    for semantic in 0..16u8 {
        if flags & (1u32 << semantic) != 0 {
            let kind = ((types >> (4 * u32::from(semantic))) & 15) as u8;
            let width = declaration_width(kind)?;
            let next = offset
                .checked_add(width)
                .context("Vertex declaration offset overflow")?;
            ensure!(next <= stride, "Vertex declaration exceeds stride");
            fields.push(Field {
                semantic,
                kind,
                offset,
                width,
            });
            offset = next;
        }
    }
    Ok(fields)
}

fn classify_bounds_space(
    v_min: [f64; 3],
    v_max: [f64; 3],
    d_min: [f64; 3],
    d_max: [f64; 3],
) -> BoundsSpace {
    let delta_min = [
        d_min[0] - v_min[0],
        d_min[1] - v_min[1],
        d_min[2] - v_min[2],
    ];
    let delta_max = [
        d_max[0] - v_max[0],
        d_max[1] - v_max[1],
        d_max[2] - v_max[2],
    ];
    let tol = 2e-3; // 2 mm tolerance for float rounding / coarse LOD margin
    let consistent = (0..3).all(|a| (delta_min[a] - delta_max[a]).abs() <= tol);
    if !consistent {
        return BoundsSpace::Unknown(delta_min);
    }
    if delta_min[0].abs() <= tol && delta_min[1].abs() <= tol {
        if delta_min[2].abs() <= tol {
            return BoundsSpace::Zero;
        }
        if (delta_min[2] - 1.0).abs() <= tol {
            return BoundsSpace::PlusOneZ;
        }
    }
    BoundsSpace::Unknown(delta_min)
}

/// Inspect a Legacy v165 YDD from a single frozen byte read.
pub(crate) fn inspect(path: &Path) -> Result<LegacyMesh> {
    let raw = fs::read(path).with_context(|| format!("Read {}", path.display()))?;
    inspect_bytes(&raw)
}

pub(crate) fn inspect_bytes(raw: &[u8]) -> Result<LegacyMesh> {
    ensure!(raw.len() >= 16, "Truncated YDD header");
    let header: [u8; 16] = raw[..16].try_into()?;
    ensure!(
        &header[..4] == b"RSC7" && header[4..8] == 165u32.to_le_bytes(),
        "Fit to Body requires Legacy RSC7 YDD v165"
    );
    let sha256 = format!("{:x}", Sha256::digest(raw));
    let (resource, _) = Resource::decode_audit(&raw[16..], header, "ydd")?;
    parse_resource(header, sha256, raw.to_vec(), resource)
}

// Read-only structures may be shared. After deduplicating physical vertex
// streams, every writable allocation must be disjoint from all other spans.
#[derive(Default)]
struct Layout {
    spans: Vec<(usize, usize, bool)>,
}

impl Layout {
    fn protect(&mut self, start: usize, len: usize) {
        if len != 0 {
            self.spans.push((start, start + len, false));
        }
    }

    fn writable(&mut self, start: usize, end: usize) {
        self.spans.push((start, end, true));
    }

    fn validate(mut self, system_size: usize) -> Result<()> {
        self.spans.sort_unstable();
        let mut protected_end = 0;
        let mut write_end = 0;
        for (start, end, writable) in self.spans {
            ensure!(
                start >= write_end && (!writable || start >= protected_end),
                "Unsafe overlap with vertex stream or bounds at offset {start}"
            );
            if writable {
                ensure!(end <= system_size, "Writable range outside system page");
                write_end = end;
            } else {
                protected_end = protected_end.max(end);
            }
        }
        Ok(())
    }
}

fn parse_resource(
    header: [u8; 16],
    sha256: String,
    raw_bytes: Vec<u8>,
    resource: Resource,
) -> Result<LegacyMesh> {
    let b = resource.buffers();
    let drawables = b.list(0x30)?;
    ensure!(!drawables.is_empty(), "YDD contains no drawables");
    let mut layout = Layout::default();
    layout.protect(0, 0x40);
    layout.protect(b.ptr(0x30)?, drawables.len() * 8);
    if b.read::<8>(0x20)? != [0; 8] {
        layout.protect(b.ptr(0x20)?, b.short(0x28)? * 4);
    }

    let mut skeletons = Vec::with_capacity(drawables.len());
    let mut streams: Vec<Stream> = Vec::new();
    let mut stream_by_base: BTreeMap<usize, usize> = BTreeMap::new();
    let mut stream_owner: Vec<usize> = Vec::new();
    let mut models_with_bounds = BTreeSet::new();
    let mut parts: Vec<Part> = Vec::new();
    let mut bounds = Vec::with_capacity(drawables.len());
    let mut total_elements = 0usize;

    for (di, &drawable) in drawables.iter().enumerate() {
        layout.protect(drawable, 0x20);
        layout.writable(drawable + 0x20, drawable + 0x50);
        layout.protect(drawable + 0x50, 0x50);
        if b.read::<8>(drawable + 0x10)? != [0; 8] {
            let group = b.ptr(drawable + 0x10)?;
            layout.protect(group, 0x20);
            if b.short(group + 0x18)? != 0 {
                let shaders = b.list(group + 0x10)?;
                layout.protect(b.ptr(group + 0x10)?, shaders.len() * 8);
                for shader in shaders {
                    layout.protect(shader, 0x18);
                    let count = usize::from(b.read::<1>(shader + 16)?[0]);
                    if count != 0 {
                        let size = (count * 16).max(b.short(shader + 20)? + count * 4);
                        layout.protect(b.ptr(shader)?, size);
                    }
                }
            }
        }
        if b.read::<8>(drawable + 0x18)? != [0; 8] {
            let skeleton = b.ptr(drawable + 0x18)?;
            layout.protect(skeleton, 0x60);
            let count = b.short(skeleton + 0x5e)?;
            if count != 0 {
                let bones = b.ptr(skeleton + 0x20)?;
                layout.protect(bones, count * 80);
            }
        }
        let skel = Rig::read(&b, drawable)?.map(|rig| {
            rig.into_bones()
                .into_iter()
                .enumerate()
                .map(|(idx, bone)| BoneMeta {
                    index: idx as u16,
                    tag: bone.tag,
                    parent: bone.parent.map(|p| p as u16),
                    name: bone.name,
                    rest_translation: bone.translation.as_dvec3().to_array(),
                    rest_rotation: [
                        f64::from(bone.rotation.x),
                        f64::from(bone.rotation.y),
                        f64::from(bone.rotation.z),
                        f64::from(bone.rotation.w),
                    ],
                    rest_scale: bone.scale.as_dvec3().to_array(),
                })
                .collect::<Vec<_>>()
        });
        if let Some(bones) = &skel {
            let records = b.ptr(b.ptr(drawable + 0x18)? + 0x20)?;
            for (i, bone) in bones.iter().enumerate() {
                let name = records + i * 80 + 0x38;
                if b.read::<8>(name)? != [0; 8] {
                    layout.protect(b.ptr(name)?, bone.name.len() + 1);
                }
            }
        }
        skeletons.push(skel);

        let mut d_vmin = [f64::INFINITY; 3];
        let mut d_vmax = [f64::NEG_INFINITY; 3];
        let mut model_bounds = Vec::new();

        for level in 0..4u8 {
            let Some(lod_ptr) = drawable_lod(&b, drawable, usize::from(level))? else {
                continue;
            };
            let models = b.list(lod_ptr)?;
            layout.protect(lod_ptr, 0x10);
            layout.protect(b.ptr(lod_ptr)?, models.len() * 8);
            for (mi, &model) in models.iter().enumerate() {
                let geos = b.list(model + 8)?;
                layout.protect(model, 0x30);
                layout.protect(b.ptr(model + 8)?, geos.len() * 8);
                if b.read::<8>(model + 0x20)? != [0; 8] {
                    layout.protect(b.ptr(model + 0x20)?, geos.len() * 2);
                }
                if b.read::<8>(model + 0x18)? != [0; 8] {
                    let mb_ptr = b.ptr(model + 0x18)?;
                    let mb_count = if geos.len() <= 1 {
                        geos.len()
                    } else {
                        geos.len() + 1
                    };
                    if mb_count > 0 {
                        let mb_end = mb_count
                            .checked_mul(32)
                            .and_then(|n| mb_ptr.checked_add(n))
                            .context("Model bounds overflow")?;
                        ensure!(mb_end <= resource.1, "Model bounds outside system page");
                        // The same physical model can be listed in multiple LODs.
                        if models_with_bounds.insert(model) {
                            layout.writable(mb_ptr, mb_end);
                        }
                        model_bounds.push(ModelBoundsRef {
                            drawable: di as u32,
                            lod: level,
                            model: mi as u32,
                            offset: mb_ptr,
                            entry_count: mb_count,
                        });
                    }
                }
                for (gi, &geo) in geos.iter().enumerate() {
                    crate::progress::checkpoint()?;
                    let vb = b.ptr(geo + 0x18)?;
                    let ib = b.ptr(geo + 0x38)?;
                    layout.protect(geo, 0x80);
                    layout.protect(vb, 0x38);
                    layout.protect(ib, 0x18);
                    let stride = b.short(vb + 8)?;
                    let count = u32::from_le_bytes(b.read(vb + 0x18)?) as usize;
                    let index_count = u32::from_le_bytes(b.read(ib + 8)?) as usize;
                    total_elements = total_elements
                        .checked_add(count)
                        .and_then(|n| n.checked_add(index_count))
                        .context("Mesh element count overflow")?;
                    ensure!(
                        total_elements <= MAX_CUMULATIVE_ELEMENTS
                            && count > 0
                            && index_count > 0
                            && index_count.is_multiple_of(3),
                        "Invalid or oversized geometry"
                    );

                    let mut vbase = None;
                    for field in [vb + 0x10, vb + 0x20] {
                        if b.read::<8>(field)? != [0; 8] {
                            let p = b.ptr(field)?;
                            ensure!(
                                vbase.is_none_or(|prev| prev == p),
                                "Conflicting Data1/Data2 vertex streams"
                            );
                            vbase = Some(p);
                        }
                    }
                    let base = vbase.context("Missing vertex stream")?;
                    let end = count
                        .checked_mul(stride)
                        .and_then(|n| base.checked_add(n))
                        .context("Vertex stream overflow")?;
                    ensure!(
                        base >= 64 && end <= resource.1,
                        "Vertex stream outside Legacy system pages"
                    );
                    if b.read::<8>(geo + 0x78)? != [0; 8] {
                        ensure!(
                            b.ptr(geo + 0x78)? == base,
                            "Conflicting geometry vertex stream alias"
                        );
                    }

                    let decl = b.ptr(vb + 0x30)?;
                    layout.protect(decl, 16);
                    let flags = u32::from_le_bytes(b.read(decl)?);
                    let types = u64::from_le_bytes(b.read(decl + 8)?);
                    let fields = parse_declaration(flags, types, stride)?;

                    let stream_id = if let Some(&existing) = stream_by_base.get(&base) {
                        let s = &streams[existing];
                        ensure!(
                            s.count == count
                                && s.stride == stride
                                && s.flags == flags
                                && s.types == types,
                            "Inconsistent shared vertex stream layout"
                        );
                        existing
                    } else {
                        let id = streams.len();
                        layout.writable(base, end);
                        stream_owner.push(parts.len());
                        streams.push(Stream {
                            base,
                            count,
                            stride,
                            flags,
                            types,
                            fields,
                        });
                        stream_by_base.insert(base, id);
                        id
                    };

                    let ib_base = b.ptr(ib + 0x10)?;
                    let ib_end = index_count
                        .checked_mul(2)
                        .and_then(|n| ib_base.checked_add(n))
                        .context("Index buffer overflow")?;
                    ensure!(
                        ib_base >= 64 && ib_end <= resource.1,
                        "Index buffer outside Legacy system pages"
                    );
                    layout.protect(ib_base, ib_end - ib_base);

                    let stream = &streams[stream_id];
                    let norm_field = stream.field(3).cloned();
                    let weight_field = stream.field(1);
                    let joint_field = stream.field(2);
                    ensure!(
                        matches!((weight_field, joint_field), (None, None))
                            || matches!((weight_field, joint_field), (Some(w), Some(j))
                                if matches!(w.kind, 8 | 9) && matches!(j.kind, 8 | 9)),
                        "Incomplete or unsupported skin declaration"
                    );

                    let pal_count = b.short(geo + 0x72)?;
                    ensure!(pal_count <= 4096, "Invalid bone palette count");
                    let palette = if pal_count == 0 {
                        Vec::new()
                    } else {
                        let pal_ptr = b.ptr(geo + 0x68)?;
                        layout.protect(pal_ptr, pal_count * 2);
                        (0..pal_count)
                            .map(|i| b.short(pal_ptr + i * 2).map(|v| v as u16))
                            .collect::<Result<Vec<_>>>()?
                    };

                    let mut positions = Vec::with_capacity(count);
                    let mut normals = Vec::with_capacity(count);
                    let mut skin_bones = Vec::new();
                    let mut skin_weights = Vec::new();
                    let has_skin = weight_field.is_some() && joint_field.is_some();
                    if has_skin {
                        skin_bones.reserve(count);
                        skin_weights.reserve(count);
                    }

                    for v in 0..count {
                        let at = base + v * stride;
                        let pos = [
                            f64::from(b.float(at)?),
                            f64::from(b.float(at + 4)?),
                            f64::from(b.float(at + 8)?),
                        ];
                        for a in 0..3 {
                            d_vmin[a] = d_vmin[a].min(pos[a]);
                            d_vmax[a] = d_vmax[a].max(pos[a]);
                        }
                        positions.push(pos);

                        let n = match &norm_field {
                            Some(f) if matches!(f.kind, 6 | 7) => [
                                f64::from(b.float(at + f.offset)?),
                                f64::from(b.float(at + f.offset + 4)?),
                                f64::from(b.float(at + f.offset + 8)?),
                            ],
                            Some(f) if f.kind == 10 => {
                                let [x, y, z, _] = b.read::<4>(at + f.offset)?;
                                [x, y, z].map(|c| (f64::from(c as i8) / 127.0).max(-1.0))
                            }
                            _ => [0.0; 3],
                        };
                        normals.push(n);

                        if let (Some(wf), Some(jf)) = (weight_field, joint_field) {
                            let w = b.read::<4>(at + wf.offset)?;
                            let j = b.read::<4>(at + jf.offset)?.map(|idx| {
                                if palette.is_empty() {
                                    u16::from(idx)
                                } else {
                                    palette.get(usize::from(idx)).copied().unwrap_or(u16::MAX)
                                }
                            });
                            let bone_count = skeletons[di].as_ref().map_or(128, Vec::len);
                            for (&weight, &bone) in w.iter().zip(&j) {
                                ensure!(
                                    weight == 0 || usize::from(bone) < bone_count,
                                    "Unresolved bone or palette index at vertex {v} in drawable {di}"
                                );
                            }
                            skin_weights.push(w);
                            skin_bones.push(j);
                        }
                    }

                    if let Some(owner) = parts.get(stream_owner[stream_id]) {
                        let prior = &skeletons[owner.key.drawable as usize];
                        for (v, weights) in skin_weights.iter().enumerate() {
                            for (slot, &weight) in weights.iter().enumerate() {
                                if weight == 0 {
                                    continue;
                                }
                                let a = owner.skin_bones[v][slot];
                                let b = skin_bones[v][slot];
                                let compatible = match (prior, &skeletons[di]) {
                                    (None, None) => a == b,
                                    (Some(first), Some(second)) => {
                                        first[a as usize].tag == second[b as usize].tag
                                    }
                                    _ => false,
                                };
                                ensure!(compatible, "Conflicting palettes on shared vertex stream");
                            }
                        }
                    }

                    let mut triangles = Vec::with_capacity(index_count / 3);
                    for t in (0..index_count).step_by(3) {
                        let i0 = b.short(ib_base + t * 2)?;
                        let i1 = b.short(ib_base + (t + 1) * 2)?;
                        let i2 = b.short(ib_base + (t + 2) * 2)?;
                        ensure!(
                            i0 < count && i1 < count && i2 < count,
                            "Triangle index out of range"
                        );
                        triangles.push([i0 as u32, i1 as u32, i2 as u32]);
                    }

                    parts.push(Part {
                        key: PartKey {
                            drawable: di as u32,
                            lod: level,
                            model: mi as u32,
                            geometry: gi as u32,
                        },
                        stream: stream_id,
                        positions,
                        normals,
                        triangles,
                        skin_bones,
                        skin_weights,
                        palette,
                        ib_base,
                    });
                }
            }
        }

        let space = if d_vmin[0].is_finite() {
            let d_min = [
                f64::from(f32::from_le_bytes(b.read(drawable + 0x30)?)),
                f64::from(f32::from_le_bytes(b.read(drawable + 0x34)?)),
                f64::from(f32::from_le_bytes(b.read(drawable + 0x38)?)),
            ];
            let d_max = [
                f64::from(f32::from_le_bytes(b.read(drawable + 0x40)?)),
                f64::from(f32::from_le_bytes(b.read(drawable + 0x44)?)),
                f64::from(f32::from_le_bytes(b.read(drawable + 0x48)?)),
            ];
            if d_min.iter().chain(d_max.iter()).all(|v| v.is_finite()) {
                classify_bounds_space(d_vmin, d_vmax, d_min, d_max)
            } else {
                BoundsSpace::Unknown([f64::NAN; 3])
            }
        } else {
            BoundsSpace::Unknown([f64::NAN; 3])
        };

        bounds.push(BoundsRef {
            drawable: di as u32,
            drawable_offset: drawable,
            space,
            model_bounds,
        });
    }

    layout.validate(resource.1)?;
    ensure!(!parts.is_empty(), "YDD contains no valid geometries");

    Ok(LegacyMesh {
        header,
        sha256,
        raw_bytes,
        inflated: resource.0,
        system_size: resource.1,
        drawables: drawables.len() as u32,
        skeletons,
        streams,
        parts,
        bounds,
    })
}

#[cfg(test)]
pub(crate) mod synth {
    use std::io::Write;

    #[derive(Clone, Copy)]
    pub(crate) struct SynthOptions {
        pub(crate) snorm_normal: bool,
        pub(crate) include_tangent: bool,
        pub(crate) data2_only: bool,
        pub(crate) z_bounds_offset: f32,
    }

    impl Default for SynthOptions {
        fn default() -> Self {
            Self {
                snorm_normal: false,
                include_tangent: true,
                data2_only: false,
                z_bounds_offset: 1.0,
            }
        }
    }

    fn sys_ptr(off: usize) -> [u8; 8] {
        ((5u64 << 28) | (off as u64)).to_le_bytes()
    }

    pub(crate) type SyntheticLod = (u8, Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<[u32; 3]>, u16);

    /// Build a valid Legacy RSC7 v165 YDD byte buffer containing one drawable with
    /// the given `(lod, positions, normals, triangles, bone_index)` entries.
    pub(crate) fn build_synthetic_ydd(lods: &[SyntheticLod], opts: SynthOptions) -> Vec<u8> {
        // 256 KiB system page: bit 27 = 1 page, base shift = 9 -> 512 << 9 = 262144 bytes.
        let sys_flags: u32 = (1 << 27) | 9;
        let sys_size: usize = 512 << 9;
        let mut buf = vec![0u8; sys_size];
        let mut alloc = 0x100usize;
        let mut bump = |size: usize, align: usize| -> usize {
            alloc = (alloc + align - 1) & !(align - 1);
            let p = alloc;
            alloc += size;
            assert!(
                alloc <= sys_size,
                "Synthetic YDD exceeded 256 KiB system page"
            );
            p
        };

        // Dictionary at 0x00: list of drawables at 0x30 (ptr + count u16 at 0x38).
        let drawable = bump(0x100, 16);
        let d_list_items = bump(8, 16);
        buf[d_list_items..d_list_items + 8].copy_from_slice(&sys_ptr(drawable));
        buf[0x30..0x38].copy_from_slice(&sys_ptr(d_list_items));
        buf[0x38..0x3a].copy_from_slice(&1u16.to_le_bytes());

        let mut d_min = [f32::INFINITY; 3];
        let mut d_max = [f32::NEG_INFINITY; 3];

        // Vertex declaration:
        // Pos(0:t6=12) + Weight(1:t9=4) + BlendIdx(2:t9=4) + Norm(3:t6=12 or t10=4) + UV0(6:t5=8) + [Tan(14:t7=16)]
        let mut flags: u32 = (1 << 0) | (1 << 1) | (1 << 2) | (1 << 3) | (1 << 6);
        let mut types: u64 =
            6 | (9 << 4) | (9 << 8) | ((if opts.snorm_normal { 10 } else { 6 }) << 12) | (5 << 24);
        let norm_off = 20usize;
        let uv_off = norm_off + if opts.snorm_normal { 4 } else { 12 };
        let tan_off = uv_off + 8;
        let stride = if opts.include_tangent {
            flags |= 1 << 14;
            types |= 7u64 << 56;
            tan_off + 16
        } else {
            tan_off
        };
        let decl = bump(16, 16);
        buf[decl..decl + 4].copy_from_slice(&flags.to_le_bytes());
        buf[decl + 8..decl + 16].copy_from_slice(&types.to_le_bytes());

        for (lod_level, positions, normals, triangles, bone_idx) in lods {
            let model = bump(0x40, 16);
            let geo = bump(0x90, 16);
            let vb = bump(0x50, 16);
            let ib = bump(0x30, 16);

            let lod_list = bump(16, 16);
            let lod_items = bump(8, 16);
            buf[lod_items..lod_items + 8].copy_from_slice(&sys_ptr(model));
            buf[lod_list..lod_list + 8].copy_from_slice(&sys_ptr(lod_items));
            buf[lod_list + 8..lod_list + 10].copy_from_slice(&1u16.to_le_bytes());
            let slot = drawable + 0x50 + usize::from(*lod_level) * 8;
            buf[slot..slot + 8].copy_from_slice(&sys_ptr(lod_list));

            // Model geometry list at model+8
            let geo_items = bump(8, 16);
            buf[geo_items..geo_items + 8].copy_from_slice(&sys_ptr(geo));
            buf[model + 8..model + 16].copy_from_slice(&sys_ptr(geo_items));
            buf[model + 16..model + 18].copy_from_slice(&1u16.to_le_bytes());

            // Model bounds at model+0x18 (1 entry = 32 bytes)
            let mb = bump(32, 16);
            buf[model + 0x18..model + 0x20].copy_from_slice(&sys_ptr(mb));

            let vbase = bump(positions.len() * stride, 16);
            let mut m_min = [f32::INFINITY; 3];
            let mut m_max = [f32::NEG_INFINITY; 3];
            for (vi, (p, n)) in positions.iter().zip(normals).enumerate() {
                let at = vbase + vi * stride;
                for a in 0..3 {
                    buf[at + a * 4..at + a * 4 + 4].copy_from_slice(&p[a].to_le_bytes());
                    m_min[a] = m_min[a].min(p[a]);
                    m_max[a] = m_max[a].max(p[a]);
                    d_min[a] = d_min[a].min(p[a]);
                    d_max[a] = d_max[a].max(p[a]);
                }
                // Skin weight [255, 0, 0, 0], blend idx [0, 0, 0, 0] -> palette[0] = bone_idx
                buf[at + 12..at + 16].copy_from_slice(&[255, 0, 0, 0]);
                if opts.snorm_normal {
                    for a in 0..3 {
                        buf[at + norm_off + a] =
                            (n[a].clamp(-1.0, 1.0) * 127.0).round() as i8 as u8;
                    }
                    buf[at + norm_off + 3] = 0x7f; // sentinel w byte to verify preservation
                } else {
                    for a in 0..3 {
                        buf[at + norm_off + a * 4..at + norm_off + a * 4 + 4]
                            .copy_from_slice(&n[a].to_le_bytes());
                    }
                }
                buf[at + uv_off..at + uv_off + 4].copy_from_slice(&0.5f32.to_le_bytes());
                buf[at + uv_off + 4..at + uv_off + 8].copy_from_slice(&0.5f32.to_le_bytes());
                if opts.include_tangent {
                    // Pick an orthogonal tangent to n
                    let t = if n[2].abs() < 0.9 {
                        [-n[1], n[0], 0.0]
                    } else {
                        [1.0, 0.0, 0.0]
                    };
                    let l = (t[0] * t[0] + t[1] * t[1] + t[2] * t[2]).sqrt().max(1e-6);
                    buf[at + tan_off..at + tan_off + 4].copy_from_slice(&(t[0] / l).to_le_bytes());
                    buf[at + tan_off + 4..at + tan_off + 8]
                        .copy_from_slice(&(t[1] / l).to_le_bytes());
                    buf[at + tan_off + 8..at + tan_off + 12]
                        .copy_from_slice(&(t[2] / l).to_le_bytes());
                    let handedness = if vi % 2 == 0 { -1.0_f32 } else { 1.0_f32 };
                    buf[at + tan_off + 12..at + tan_off + 16]
                        .copy_from_slice(&handedness.to_le_bytes());
                }
            }
            for a in 0..3 {
                buf[mb + a * 4..mb + a * 4 + 4].copy_from_slice(&m_min[a].to_le_bytes());
                buf[mb + 16 + a * 4..mb + 16 + a * 4 + 4].copy_from_slice(&m_max[a].to_le_bytes());
            }

            let icount = triangles.len() * 3;
            let ibase = bump(icount * 2, 16);
            for (ti, tri) in triangles.iter().enumerate() {
                for (k, &index) in tri.iter().enumerate() {
                    let off = ibase + (ti * 3 + k) * 2;
                    buf[off..off + 2].copy_from_slice(&(index as u16).to_le_bytes());
                }
            }

            // Palette (1 entry = bone_idx)
            let pal = bump(2, 16);
            buf[pal..pal + 2].copy_from_slice(&bone_idx.to_le_bytes());

            buf[vb + 8..vb + 10].copy_from_slice(&(stride as u16).to_le_bytes());
            if !opts.data2_only {
                buf[vb + 0x10..vb + 0x18].copy_from_slice(&sys_ptr(vbase));
            }
            buf[vb + 0x18..vb + 0x1c].copy_from_slice(&(positions.len() as u32).to_le_bytes());
            buf[vb + 0x20..vb + 0x28].copy_from_slice(&sys_ptr(vbase));
            buf[vb + 0x30..vb + 0x38].copy_from_slice(&sys_ptr(decl));

            buf[ib + 8..ib + 12].copy_from_slice(&(icount as u32).to_le_bytes());
            buf[ib + 0x10..ib + 0x18].copy_from_slice(&sys_ptr(ibase));

            buf[geo + 0x18..geo + 0x20].copy_from_slice(&sys_ptr(vb));
            buf[geo + 0x38..geo + 0x40].copy_from_slice(&sys_ptr(ib));
            buf[geo + 0x68..geo + 0x70].copy_from_slice(&sys_ptr(pal));
            buf[geo + 0x72..geo + 0x74].copy_from_slice(&1u16.to_le_bytes());
            buf[geo + 0x78..geo + 0x80].copy_from_slice(&sys_ptr(vbase));
        }

        // Drawable bounds (with optional z_bounds_offset and NaN w padding like real YDDs)
        let d_min_s = [d_min[0], d_min[1], d_min[2] + opts.z_bounds_offset];
        let d_max_s = [d_max[0], d_max[1], d_max[2] + opts.z_bounds_offset];
        let center = [
            0.5 * (d_min_s[0] + d_max_s[0]),
            0.5 * (d_min_s[1] + d_max_s[1]),
            0.5 * (d_min_s[2] + d_max_s[2]),
        ];
        let rad = ((d_max_s[0] - center[0]).powi(2)
            + (d_max_s[1] - center[1]).powi(2)
            + (d_max_s[2] - center[2]).powi(2))
        .sqrt();
        for a in 0..3 {
            buf[drawable + 0x20 + a * 4..drawable + 0x20 + a * 4 + 4]
                .copy_from_slice(&center[a].to_le_bytes());
            buf[drawable + 0x30 + a * 4..drawable + 0x30 + a * 4 + 4]
                .copy_from_slice(&d_min_s[a].to_le_bytes());
            buf[drawable + 0x40 + a * 4..drawable + 0x40 + a * 4 + 4]
                .copy_from_slice(&d_max_s[a].to_le_bytes());
        }
        buf[drawable + 0x2c..drawable + 0x30].copy_from_slice(&rad.to_le_bytes());
        // Write NaN w-padding bits to verify preservation
        let nan_bits: u32 = 0x7fc0_0001;
        buf[drawable + 0x3c..drawable + 0x40].copy_from_slice(&nan_bits.to_le_bytes());
        buf[drawable + 0x4c..drawable + 0x50].copy_from_slice(&nan_bits.to_le_bytes());

        let mut header = [0u8; 16];
        header[..4].copy_from_slice(b"RSC7");
        header[4..8].copy_from_slice(&165u32.to_le_bytes());
        header[8..12].copy_from_slice(&sys_flags.to_le_bytes());

        let mut out = Vec::from(header);
        let mut enc = flate2::write::DeflateEncoder::new(&mut out, flate2::Compression::fast());
        enc.write_all(&buf).unwrap();
        enc.finish().unwrap();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn triangle_ydd() -> Vec<u8> {
        synth::build_synthetic_ydd(
            &[(
                0,
                vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
                vec![[0., 0., 1.]; 3],
                vec![[0, 1, 2]],
                1,
            )],
            synth::SynthOptions::default(),
        )
    }

    fn with_edit(mesh: &LegacyMesh, edit: impl FnOnce(&mut [u8])) -> Vec<u8> {
        use std::io::Write;
        let mut data = mesh.inflated.clone();
        edit(&mut data);
        let mut enc =
            flate2::write::DeflateEncoder::new(mesh.header.to_vec(), flate2::Compression::fast());
        enc.write_all(&data).unwrap();
        enc.finish().unwrap()
    }

    #[test]
    fn model_bounds_cannot_alias_streams_or_protected_metadata() {
        let mesh = inspect_bytes(&triangle_ydd()).unwrap();
        let b = super::super::Buffers(&mesh.inflated, mesh.system_size);
        let d = mesh.bounds[0].drawable_offset;
        let model = b.list(b.ptr(d + 0x50).unwrap()).unwrap()[0];
        let geo = b.list(model + 8).unwrap()[0];
        let vb = b.ptr(geo + 0x18).unwrap();
        let stream = &mesh.streams[0];
        for at in [
            stream.base + stream.field(6).unwrap().offset,
            stream.end().unwrap() - 1,
            mesh.parts[0].ib_base,
            d + 0x30,
            b.ptr(vb + 0x30).unwrap(),
            b.ptr(geo + 0x68).unwrap(),
            model,
        ] {
            let bad = with_edit(&mesh, |buf| {
                buf[model + 0x18..model + 0x20]
                    .copy_from_slice(&(0x5000_0000_u64 | at as u64).to_le_bytes());
            });
            let err = inspect_bytes(&bad)
                .err()
                .expect("aliased model bounds accepted");
            assert!(err.to_string().contains("overlap"), "{at:#x}: {err}");
        }
    }

    #[test]
    fn invalid_palette_slot_is_ignored_only_when_unweighted() {
        let mesh = inspect_bytes(&triangle_ydd()).unwrap();
        let stream = &mesh.streams[0];
        let weights = stream.base + stream.field(1).unwrap().offset;
        let indices = stream.base + stream.field(2).unwrap().offset;
        let unused = with_edit(&mesh, |buf| buf[indices + 1] = 17);
        assert!(inspect_bytes(&unused).is_ok());
        let used = with_edit(&mesh, |buf| {
            buf[indices + 1] = 17;
            buf[weights..weights + 2].copy_from_slice(&[254, 1]);
        });
        let err = inspect_bytes(&used)
            .err()
            .expect("unresolved weighted palette entry");
        assert!(err.to_string().contains("palette index"), "{err}");
    }

    #[test]
    fn exact_vertex_alias_requires_compatible_weighted_palette() {
        let lod = (
            0,
            vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
            vec![[0., 0., 1.]; 3],
            vec![[0, 1, 2]],
            1,
        );
        let mut second = lod.clone();
        second.0 = 1;
        let raw = synth::build_synthetic_ydd(&[lod, second], synth::SynthOptions::default());
        let mesh = inspect_bytes(&raw).unwrap();
        let b = super::super::Buffers(&mesh.inflated, mesh.system_size);
        let d = mesh.bounds[0].drawable_offset;
        let model = b.list(b.ptr(d + 0x58).unwrap()).unwrap()[0];
        let geo = b.list(model + 8).unwrap()[0];
        let vb = b.ptr(geo + 0x18).unwrap();
        let pal = b.ptr(geo + 0x68).unwrap();
        let shared = with_edit(&mesh, |data| {
            for offset in [vb + 0x10, vb + 0x20, geo + 0x78] {
                data[offset..offset + 8].copy_from_slice(
                    &(0x5000_0000_u64 | mesh.streams[0].base as u64).to_le_bytes(),
                );
            }
        });
        let shared = inspect_bytes(&shared).unwrap();
        assert_eq!(shared.parts.len(), 2);
        assert_eq!(shared.streams.len(), 1);
        let bad = with_edit(&shared, |data| {
            data[pal..pal + 2].copy_from_slice(&2u16.to_le_bytes())
        });
        let err = inspect_bytes(&bad)
            .err()
            .expect("conflicting palette accepted");
        assert!(err.to_string().contains("Conflicting palettes"), "{err}");
    }

    #[test]
    fn declaration_parser_supports_uv1_and_tangent() {
        // Stock mp_f_freemode_01 LOD 0 layout: flags=0x40ff, stride=72
        let flags = 0x40ff;
        // Pos(6), W(9), J(9), Norm(6), Col0(9), Col1(9), UV0(5), UV1(5), Tan(7 at slot 14)
        let types: u64 = 6
            | (9 << 4)
            | (9 << 8)
            | (6 << 12)
            | (9 << 16)
            | (9 << 20)
            | (5 << 24)
            | (5 << 28)
            | (7 << 56);
        let fields = parse_declaration(flags, types, 72).unwrap();
        assert_eq!(fields.len(), 9);
        assert_eq!(fields.last().unwrap().semantic, 14);
        assert_eq!(fields.last().unwrap().offset, 56);
        assert_eq!(fields.last().unwrap().width, 16);
    }

    #[test]
    fn bounds_space_classification_distinguishes_zero_and_plus_one_z() {
        let vmin = [-0.2, -0.1, -0.95];
        let vmax = [0.2, 0.1, 0.10];
        assert_eq!(
            classify_bounds_space(vmin, vmax, vmin, vmax),
            BoundsSpace::Zero
        );
        assert_eq!(
            classify_bounds_space(vmin, vmax, [-0.2, -0.1, 0.05], [0.2, 0.1, 1.10]),
            BoundsSpace::PlusOneZ
        );
        assert!(matches!(
            classify_bounds_space(vmin, vmax, [-0.2, -0.1, 0.55], [0.2, 0.1, 1.60]),
            BoundsSpace::Unknown(_)
        ));
    }

    #[test]
    fn rejects_non_legacy_or_truncated_header() {
        let mut bad = triangle_ydd();
        assert!(inspect_bytes(&bad).is_ok());
        assert!(
            inspect_bytes(&bad[..15])
                .err()
                .unwrap()
                .to_string()
                .contains("Truncated YDD header")
        );
        bad[4..8].copy_from_slice(&166u32.to_le_bytes());
        assert!(
            inspect_bytes(&bad)
                .err()
                .unwrap()
                .to_string()
                .contains("v165")
        );
    }
}
