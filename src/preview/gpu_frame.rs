use super::{Texture, lighting::LightSample};
use anyhow::{Result, ensure};
use glam::{Vec2, Vec3};
use std::collections::HashMap;

// D3D11 exposes 4096 float4 registers per constant buffer. Each joint uses six.
pub(super) const MAX_JOINTS: usize = 4096 / 6;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct Weight {
    pub indices: [u16; 4],
    pub values: [u8; 4],
    // One-based palette entry, zero leaves the texture coordinates unchanged.
    pub uv_slot: u32,
}
impl Weight {
    pub fn valid(&self, count: usize) -> bool {
        self.uv_slot as usize <= count
            && self
                .indices
                .into_iter()
                .zip(self.values)
                .all(|(i, w)| w == 0 || usize::from(i) < count)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub uv: [f32; 2],
    pub diffuse: [f32; 3],
    pub highlight: [f32; 3],
    pub edge: [f32; 3],
    pub tint: [f32; 3],
    pub normal: [f32; 3],
    pub tangent: [f32; 3],
    pub bitangent: [f32; 3],
    pub key: [f32; 3],
    pub light: [f32; 3],
    pub material: [f32; 3],
    pub scale: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Batch {
    pub first: u32,
    pub count: u32,
    pub texture: u32,
    pub normal: u32,
    pub specular: u32,
}

impl From<image::RgbaImage> for Image {
    fn from(image: image::RgbaImage) -> Self {
        Self {
            width: image.width(),
            height: image.height(),
            levels: Vec::new(),
            rgba: image.into_raw().into(),
        }
    }
}

#[derive(Clone, Default, Debug, PartialEq, Eq, Hash)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: std::sync::Arc<Vec<u8>>,
    // Contiguous authored levels below rgba, stopping at the first missing mip.
    pub levels: Vec<std::sync::Arc<Vec<u8>>>,
}

impl Image {
    pub(super) fn transfer_bytes(&self) -> Result<usize> {
        let mut w = self.width;
        let mut h = self.height;
        ensure!(
            (1..=8192).contains(&w) && (1..=8192).contains(&h),
            "Invalid GPU texture dimensions"
        );
        ensure!(
            self.levels.len() <= w.max(h).ilog2() as usize,
            "Too many GPU mip levels"
        );
        let mut bytes = 0;
        for pixels in std::iter::once(&self.rgba).chain(&self.levels) {
            ensure!(
                pixels.len() == (w * h * 4) as usize,
                "Invalid RGBA texture length"
            );
            bytes += pixels.len();
            w = (w / 2).max(1);
            h = (h / 2).max(1);
        }
        Ok(bytes)
    }

    /// Full resident RGBA8 chain including any generated tail.
    pub(super) fn resident_bytes(&self) -> usize {
        mip_bytes(self.width as usize, self.height as usize)
    }
}

pub(super) fn mip_bytes(mut w: usize, mut h: usize) -> usize {
    let mut total = 0;
    loop {
        total += w * h * 4;
        if w <= 1 && h <= 1 {
            return total;
        }
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
}

#[derive(Default, Debug)]
pub struct Frame {
    pub samples: u32,
    pub width: u32,
    pub height: u32,
    pub vertices: Vec<Vertex>,
    pub batches: Vec<Batch>,
    pub textures: Vec<Image>,
}

impl Frame {
    pub(super) fn skin_bytes(&self) -> usize {
        self.vertices.len() * size_of::<Weight>() + MAX_JOINTS * size_of::<[[f32; 4]; 6]>()
    }

    pub(super) fn fit_skin_budget(
        &mut self,
        budget_mib: u32,
        samples: u32,
        environment: Option<Image>,
    ) -> Result<()> {
        let mut reserved = self.skin_bytes();
        if let Some(env) = &environment {
            ensure!(self.textures.len() < 512, "No slot for HDR lighting");
            reserved += env.resident_bytes();
        }
        self.fit_budget_reserved(budget_mib, samples, reserved)?;
        self.textures.extend(environment);
        Ok(())
    }

    /// GPU resources for this draw, excluding driver padding and CPU scene copies.
    pub fn estimated_bytes(&self, samples: u32) -> usize {
        // RGBA8 color and D32 depth per sample, staging and optional resolve.
        let bytes_per_pixel = 8 * samples as usize + 4 + if samples > 1 { 4 } else { 0 };
        self.width as usize * self.height as usize * bytes_per_pixel
            + std::mem::size_of_val(self.vertices.as_slice())
            + self
                .textures
                .iter()
                .map(Image::resident_bytes)
                .sum::<usize>()
    }

    pub fn fit_budget(&mut self, budget_mib: u32, requested_samples: u32) -> Result<()> {
        self.fit_budget_reserved(budget_mib, requested_samples, 0)?;
        Ok(())
    }
    /// If maps were reduced, return the extra bytes needed to undo the last
    /// reduction. Earlier reductions can be reconsidered on the next rebuild.
    pub fn fit_budget_reserved(
        &mut self,
        budget_mib: u32,
        requested_samples: u32,
        reserved: usize,
    ) -> Result<Option<usize>> {
        ensure!(
            matches!(budget_mib, 128 | 256 | 512 | 1024),
            "Invalid GPU memory budget"
        );
        ensure!(
            matches!(requested_samples, 1 | 2 | 4),
            "Invalid sample count"
        );
        let limit = ((budget_mib as usize) << 20).saturating_sub(reserved);
        self.samples = requested_samples;
        while self.samples > 1 && self.estimated_bytes(self.samples) > limit {
            self.samples /= 2;
        }
        let mut bytes = self.estimated_bytes(self.samples);
        let minimum = bytes
            - self
                .textures
                .iter()
                .map(Image::resident_bytes)
                .sum::<usize>()
            + 4 * self.textures.len();
        ensure!(
            minimum <= limit,
            "Geometry and render targets exceed {budget_mib} MiB"
        );
        // Only the frame's deduplicated copies shrink. Batch indices stay stable.
        let mut restore = None;
        while bytes > limit {
            let tex = self
                .textures
                .iter_mut()
                .max_by_key(|t| t.rgba.len())
                .ok_or_else(|| anyhow::anyhow!("GPU texture budget exceeded"))?;
            let width = (tex.width / 2).max(1);
            let height = (tex.height / 2).max(1);
            let saved = tex.rgba.len();
            tex.rgba = if !tex.levels.is_empty() {
                tex.levels.remove(0)
            } else {
                let original = image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(
                    tex.width,
                    tex.height,
                    tex.rgba.as_slice(),
                )
                .ok_or_else(|| anyhow::anyhow!("Invalid GPU texture data"))?;
                image::imageops::thumbnail(&original, width, height)
                    .into_raw()
                    .into()
            };
            tex.width = width;
            tex.height = height;
            bytes -= saved;
            restore = Some(saved);
        }
        Ok(restore)
    }
}

pub(super) struct Material<'a> {
    pub diagnostic: bool,
    pub skin_basis: bool,
    pub vertex_light: bool,
    pub pixel_light: bool,
    pub checker: bool,
    pub texture: Option<&'a Texture>,
    pub normal_map: Option<&'a Texture>,
    pub specular_map: Option<&'a Texture>,
    pub mixed_skin: super::lighting::SkinHighlights,
    pub normals: [Vec3; 3],
    pub basis: Option<[super::materials::TangentBasis; 3]>,
    pub surface: super::materials::Surface,
    pub shine: Option<[f32; 2]>,
    pub lighting: &'a super::lighting::SceneLighting<'a>,
}

pub(super) struct Builder {
    pub object_space: bool,
    pub bind_mesh: bool,
    pub corners: Vec<(usize, usize, u32)>,
    pub uv_targets: Vec<u16>,
    pub pose_points: Vec<Vec3>,
    pub depth_bounds: Option<(Vec3, Vec3)>,
    pub bones: Vec<[Vec3; 2]>,
    pub environment: Option<Image>,
    frame: Frame,
    textures: HashMap<usize, u32>,
    texture_bytes: usize,
    texture_limit: usize,
    outfit_limit: usize,
    authored: usize,
    depth: [f32; 2],
    pub skeleton: Vec<[Vec2; 2]>,
    pub error: Option<anyhow::Error>,
}

impl Builder {
    pub(super) fn reserve_triangles(&mut self, count: usize) {
        self.frame
            .vertices
            .reserve_exact(count.saturating_mul(3).min(2_000_000));
    }

    pub(super) fn for_scene(
        scene: &super::Preview,
        size: [usize; 2],
        request: super::budget::Request,
        budget: u32,
    ) -> Self {
        let [active, outfit] = scene.layer_limits(request, budget);
        let mut builder = Self::with_texture_limit(size, active);
        builder.outfit_limit = outfit;
        builder
    }

    pub(super) fn begin_outfit(&mut self) {
        self.texture_limit = self.outfit_limit;
    }

    pub fn with_texture_limit([width, height]: [usize; 2], limit: usize) -> Self {
        Self {
            object_space: false,
            bind_mesh: false,
            corners: Vec::new(),
            uv_targets: Vec::new(),
            pose_points: Vec::new(),
            depth_bounds: None,
            bones: Vec::new(),
            frame: Frame {
                samples: 1,
                width: width as u32,
                height: height as u32,
                ..Default::default()
            },
            textures: HashMap::new(),
            environment: None,
            texture_bytes: 0,
            texture_limit: limit,
            outfit_limit: limit,
            authored: 0,
            depth: [f32::INFINITY, f32::NEG_INFINITY],
            skeleton: Vec::new(),
            error: None,
        }
    }

    pub fn texture_stats(&self) -> (usize, usize) {
        (
            self.authored,
            self.textures.len() - usize::from(self.textures.contains_key(&0)),
        )
    }

    fn texture(&mut self, texture: Option<&Texture>) -> Result<u32> {
        // The source scene is immutably borrowed for the entire frame.
        let key = texture.map_or(0, |t| t as *const Texture as usize);
        if let Some(&index) = self.textures.get(&key) {
            return Ok(index);
        }
        let index = self.frame.textures.len() as u32;
        ensure!(index < 512, "GPU texture count limit");
        let limit = self.texture_limit;
        let mip = texture
            .filter(|t| limit > 0 && limit < t.w.max(t.h))
            .and_then(|t| {
                t.mips
                    .iter()
                    .filter(|m| {
                        (limit.div_ceil(2)..=limit).contains(&(m.width.max(m.height) as usize))
                    })
                    .max_by_key(|m| m.width.max(m.height))
            });
        let (w, h, data) = match (mip, texture) {
            (Some(m), _) => (m.width as usize, m.height as usize, m.rgba.as_slice()),
            (_, Some(t)) => (t.w, t.h, t.data.as_slice()),
            _ => (1, 1, &[198, 208, 222, 255][..]),
        };
        ensure!(
            (1..=8192).contains(&w) && (1..=8192).contains(&h) && data.len() == w * h * 4,
            "Unsupported GPU texture dimensions"
        );
        let edge = w.max(h);
        let (width, height) = if limit > 0 && limit < edge {
            let scale = |n: usize| ((n * limit + edge / 2) / edge).max(1);
            (scale(w), scale(h))
        } else {
            (w, h)
        };
        self.texture_bytes += width * height * 4;
        ensure!(
            self.texture_bytes <= 1024 << 20,
            "GPU texture budget exceeded"
        );
        let rgba = if (width, height) == (w, h) {
            match (mip, texture) {
                (Some(level), _) => level.rgba.clone(),
                (None, Some(source)) => source.data.clone(),
                _ => std::sync::Arc::new(data.to_vec()),
            }
        } else {
            let texture = texture.ok_or_else(|| anyhow::anyhow!("Missing GPU texture"))?;
            let mut cache = texture.thumbnail.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((cached_limit, image)) = cache.as_ref()
                && *cached_limit == limit
            {
                image.clone()
            } else {
                // Continue an incomplete authored chain as the software sampler
                // and GPU budget reducer do. Starting again at level zero loses
                // painted mip colours when the motion limit crosses the last mip.
                let (sw, sh, pixels) = texture
                    .mips
                    .iter()
                    .rev()
                    .find(|m| m.width >= width as u32 && m.height >= height as u32)
                    .map_or((w as u32, h as u32, data), |m| {
                        (m.width, m.height, m.rgba.as_slice())
                    });
                let source = image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(sw, sh, pixels)
                    .ok_or_else(|| anyhow::anyhow!("Invalid GPU texture data"))?;
                let thumbnail = image::imageops::thumbnail(&source, width as u32, height as u32);
                let pixels = std::sync::Arc::new(thumbnail.into_raw());
                *cache = Some((limit, pixels.clone()));
                pixels
            }
        };
        self.authored += usize::from(mip.is_some());
        let mut levels = Vec::new();
        if let Some(t) = texture
            && (width, height) == (w, h)
        {
            let mut size = (width, height);
            let tail = t
                .mips
                .iter()
                .skip_while(|m| m.width.max(m.height) as usize >= edge);
            for m in tail {
                if size == (1, 1) {
                    break;
                }
                size = ((size.0 / 2).max(1), (size.1 / 2).max(1));
                if size != (m.width as usize, m.height as usize)
                    || m.rgba.len() != size.0 * size.1 * 4
                {
                    break;
                }
                levels.push(m.rgba.clone());
            }
        }
        self.frame.textures.push(Image {
            levels,
            width: width as u32,
            height: height as u32,
            rgba,
        });
        self.textures.insert(key, index);
        Ok(index)
    }

    pub fn image_plane(
        &mut self,
        texture: &Texture,
        center: Vec2,
        extent: Vec2,
        tint: [f32; 3],
    ) -> Result<()> {
        let index = self.texture(Some(texture))?;
        self.depth = [0., 0.];
        let screen = Vec2::new(self.frame.width as f32, self.frame.height as f32);
        for uv in [
            Vec2::ZERO,
            Vec2::X,
            Vec2::ONE,
            Vec2::ZERO,
            Vec2::ONE,
            Vec2::Y,
        ] {
            let point = (center + (uv - 0.5) * extent) / screen;
            self.frame.vertices.push(Vertex {
                position: [2. * point.x - 1., 1. - 2. * point.y, 0.],
                uv: uv.to_array(),
                tint,
                light: [0., 0., 8.], // Flat image with straight alpha.
                ..Default::default()
            });
        }
        self.frame.batches.push(Batch {
            first: 0,
            count: 6,
            texture: index,
            normal: u32::MAX,
            specular: u32::MAX,
        });
        Ok(())
    }

    pub fn triangle(
        &mut self,
        points: [Vec3; 3],
        uv: [Vec2; 3],
        shade: [LightSample; 3],
        tint: [f32; 3],
        maps: Material<'_>,
        wire: bool,
    ) -> Result<()> {
        let first = self.frame.vertices.len() as u32;
        ensure!(first + 3 <= 2_000_000, "GPU triangle budget exceeded");
        let texture = self.texture(maps.texture)?;
        let normal = match (maps.normal_map, maps.basis) {
            (Some(t), Some(_)) => self.texture(Some(t))?,
            _ => u32::MAX,
        };
        let specular = match maps.specular_map {
            Some(t) => self.texture(Some(t))?,
            None => u32::MAX,
        };
        let hdr = maps
            .lighting
            .panorama
            .filter(|_| maps.pixel_light || maps.vertex_light);
        let (key, params) = if let Some(panorama) = hdr {
            self.environment.get_or_insert_with(|| panorama.gpu_image());
            let world = maps.lighting.world_from_view;
            (world.y_axis, panorama.dimensions())
        } else {
            (
                maps.lighting.key,
                [maps.lighting.ambient, maps.lighting.diffuse],
            )
        };
        let direction = |v: Vec3| {
            if hdr.is_some() {
                maps.lighting.world_from_view * v
            } else {
                v
            }
        };
        let flags = u8::from(normal != u32::MAX)
            | (u8::from(specular != u32::MAX) << 1)
            | (u8::from(maps.checker) << 2)
            | (u8::from(hdr.is_some() && maps.pixel_light) << 4)
            | (u8::from(maps.vertex_light && hdr.is_none()) << 5)
            | (u8::from(hdr.is_some() && maps.vertex_light) << 6)
            | (u8::from(hdr.is_none() && maps.pixel_light) << 7);
        use super::lighting::SkinHighlights;
        let flags = u16::from(flags)
            | (u16::from(maps.diagnostic) << 10)
            | (u16::from(maps.skin_basis) << 11)
            | match maps.mixed_skin {
                SkinHighlights::Original => 0,
                SkinHighlights::Soft => 256,
                SkinHighlights::Matte => 512,
            };
        let [amount, falloff] = maps.shine.unwrap_or([0., 1.]);
        if let Some(batch) = self.frame.batches.last_mut()
            && batch.texture == texture
            && batch.normal == normal
            && batch.specular == specular
        {
            batch.count += 3;
        } else {
            ensure!(self.frame.batches.len() < 4096, "GPU batch budget exceeded");
            self.frame.batches.push(Batch {
                first,
                count: 3,
                texture,
                normal,
                specular,
            });
        }
        let edges = wire.then(|| {
            // Unit weights interpolate as barycentrics. Screen-space altitude changes
            // during orbit, so the pixel shader converts them to pixels each frame.
            if self.object_space {
                return [1.; 3];
            }
            let [a, b, c] = points.map(Vec3::truncate);
            let area = (b - a).perp_dot(c - a).abs();
            [b.distance(c), a.distance(c), a.distance(b)].map(|d| area / d)
        });
        for i in 0..3 {
            let p = points[i];
            let [tangent, bitangent] = maps.basis.as_ref().map_or([[0.; 3]; 2], |basis| {
                let corner = basis[i];
                [
                    direction(corner.tangent).to_array(),
                    direction(corner.bitangent).to_array(),
                ]
            });
            let mut edge = [1.; 3];
            if let Some(edges) = edges {
                edge = [0.; 3];
                edge[i] = edges[i];
            }
            self.depth[0] = self.depth[0].min(p.z);
            self.depth[1] = self.depth[1].max(p.z);
            self.frame.vertices.push(Vertex {
                position: if self.object_space {
                    [p.x, p.z, -p.y]
                } else {
                    [
                        2. * p.x / self.frame.width as f32 - 1.,
                        1. - 2. * p.y / self.frame.height as f32,
                        p.z,
                    ]
                },
                uv: uv[i].to_array(),
                diffuse: shade[i].diffuse.to_array(),
                highlight: shade[i].highlight.to_array(),
                edge,
                tint,
                normal: direction(maps.normals[i]).to_array(),
                tangent,
                bitangent,
                key: key.to_array(),
                light: [params[0], params[1], f32::from(flags)],
                material: [maps.surface.bumpiness, amount, falloff],
                scale: maps.surface.specular_mask.to_array(),
            });
        }
        Ok(())
    }
    pub fn finish(mut self) -> Result<(Frame, Vec<[Vec2; 2]>)> {
        if let Some(error) = self.error {
            return Err(error);
        }
        if self.object_space {
            return Ok((self.frame, self.skeleton));
        }
        let range = (self.depth[1] - self.depth[0]).max(1e-8);
        for v in &mut self.frame.vertices {
            v.position[2] = ((v.position[2] - self.depth[0]) / range).clamp(0., 1.);
        }
        Ok((self.frame, self.skeleton))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_map_vertices_preserve_authored_corner_bases_and_fallback() -> Result<()> {
        use super::super::{lighting::SceneLighting, materials::TangentBasis};
        let settings = Default::default();
        let lighting = SceneLighting::new(&settings, glam::Mat3::IDENTITY);
        let map = Texture {
            thumbnail: Default::default(),
            w: 1,
            h: 1,
            data: vec![128, 128, 255, 255].into(),
            mips: vec![],
        };
        let corners = [Vec3::X, Vec3::Y, -Vec3::X].map(|tangent| TangentBasis {
            tangent,
            bitangent: -Vec3::Z.cross(tangent),
        });
        for basis in [Some(corners), Some([corners[0]; 3]), None] {
            let mut builder = Builder::with_texture_limit([64, 64], 512);
            builder.triangle(
                [Vec3::ZERO, Vec3::X, Vec3::Y],
                [Vec2::ZERO, Vec2::X, Vec2::Y],
                [lighting.shade(Vec3::Z, None); 3],
                [1.; 3],
                Material {
                    diagnostic: false,
                    skin_basis: false,
                    vertex_light: false,
                    pixel_light: true,
                    checker: false,
                    texture: None,
                    normal_map: Some(&map),
                    specular_map: None,
                    mixed_skin: Default::default(),
                    normals: [Vec3::Z; 3],
                    basis,
                    surface: Default::default(),
                    shine: None,
                    lighting: &lighting,
                },
                false,
            )?;
            assert_eq!(builder.frame.vertices.len(), 3);
            for (i, v) in builder.frame.vertices.iter().enumerate() {
                assert_eq!(v.light[2] as u32 & 1, u32::from(basis.is_some()));
                assert_eq!(v.tangent, basis.map_or([0.; 3], |b| b[i].tangent.to_array()));
                assert_eq!(v.bitangent, basis.map_or([0.; 3], |b| b[i].bitangent.to_array()));
            }
        }
        Ok(())
    }

    #[test]
    fn mip_storage_tracks_odd_and_thin_textures() {
        for (w, h, texels) in [
            (1, 1, 1),
            (7, 3, 21 + 3 + 1),
            (1, 8, 8 + 4 + 2 + 1),
            (4, 4, 16 + 4 + 1),
        ] {
            let image = Image::from(image::RgbaImage::new(w, h));
            assert_eq!(image.resident_bytes(), texels * 4);
        }
    }

    #[test]
    fn skin_budget_includes_weights_palette_and_hdr() -> Result<()> {
        let mut frame = Frame {
            width: 2048,
            height: 1638,
            vertices: vec![Vertex::default(); 3],
            ..Default::default()
        };
        assert_eq!(frame.skin_bytes(), 3 * 16 + 682 * 96);
        frame.fit_budget(128, 4)?;
        assert_eq!(frame.samples, 4);
        frame.fit_skin_budget(128, 4, None)?;
        assert_eq!(frame.samples, 2);
        frame.height -= 1;
        frame.fit_skin_budget(128, 4, None)?;
        assert_eq!(frame.samples, 4);
        frame.fit_skin_budget(128, 4, Some(image::RgbaImage::new(128, 128).into()))?;
        assert_eq!(frame.samples, 2);
        assert_eq!(frame.textures[0].rgba.len(), 128 * 128 * 4);
        assert!(frame.estimated_bytes(frame.samples) + frame.skin_bytes() <= 128 << 20);
        Ok(())
    }

    #[test]
    fn uhd_budget_steps_down_before_reducing_maps() -> Result<()> {
        let mut frame = Frame {
            width: 3840,
            height: 2160,
            vertices: vec![Vertex::default(); 3],
            textures: vec![Image {
                width: 2,
                height: 2,
                levels: Vec::new(),
                rgba: vec![255; 16].into(),
            }],
            ..Default::default()
        };
        assert_eq!(
            frame.estimated_bytes(4),
            3840 * 2160 * 40 + 3 * size_of::<Vertex>() + 20
        );
        for (budget, expected) in [(128, 1), (256, 2), (512, 4), (1024, 4)] {
            frame.fit_budget(budget, 4)?;
            assert_eq!(frame.samples, expected);
            assert_eq!(frame.textures[0].rgba.len(), 16);
        }
        assert!(frame.fit_budget(128, 3).is_err());
        assert!(frame.fit_budget(0, 1).is_err());
        frame.height = 4096;
        assert!(frame.fit_budget(128, 1).is_err());
        Ok(())
    }

    #[test]
    fn authored_levels_are_preferred_without_upscaling() -> Result<()> {
        let texture = Texture {
            thumbnail: Default::default(),
            w: 8,
            h: 4,
            data: vec![10; 128].into(),
            mips: vec![
                image::RgbaImage::from_pixel(4, 2, image::Rgba([20; 4])).into(),
                image::RgbaImage::from_pixel(2, 1, image::Rgba([30; 4])).into(),
            ],
        };
        for (limit, w, h, color, used) in [
            (0, 8, 4, 10, 0),
            (16, 8, 4, 10, 0),
            (6, 4, 2, 20, 1),
            (4, 4, 2, 20, 1),
            (3, 2, 1, 30, 1),
            (2, 2, 1, 30, 1),
            (1, 1, 1, 30, 0),
        ] {
            let mut builder = Builder::with_texture_limit([800, 800], limit);
            builder.texture(None)?;
            assert_eq!(builder.texture(Some(&texture))?, 1);
            assert_eq!(builder.texture(Some(&texture))?, 1);
            assert_eq!(builder.texture_stats(), (used, 1));
            let image = &builder.frame.textures[1];
            let expected: &[u8] = match w {
                8 => &[20, 30],
                4 => &[30],
                _ => &[],
            };
            assert_eq!(
                image
                    .levels
                    .iter()
                    .map(|level| level[0])
                    .collect::<Vec<_>>(),
                expected
            );
            if used == 1 {
                let level = texture.mips.iter().find(|m| m.width == w).unwrap();
                assert!(std::sync::Arc::ptr_eq(&level.rgba, &image.rgba));
            }
            if limit == 0 {
                assert!(std::sync::Arc::ptr_eq(&texture.data, &image.rgba));
            }
            assert_eq!((image.width, image.height), (w, h));
            assert_eq!(image.rgba.as_slice(), vec![color; (w * h * 4) as usize]);
        }
        let cached = texture
            .thumbnail
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .1
            .clone();
        let mut next = Builder::with_texture_limit([800, 800], 1);
        let index = next.texture(Some(&texture))?;
        assert!(std::sync::Arc::ptr_eq(
            &cached,
            &next.frame.textures[index as usize].rgba
        ));
        assert_eq!(texture.data.as_slice(), vec![10; 128]);
        assert_eq!(texture.thumbnail.lock().unwrap().as_ref().unwrap().0, 1);
        assert_eq!(texture.mips[0].rgba.as_slice(), &vec![20; 32]);
        Ok(())
    }

    #[test]
    fn motion_limit_matches_software_for_an_incomplete_authored_chain() -> Result<()> {
        use super::super::sampling::Cache;
        let texture = Texture {
            thumbnail: Default::default(),
            w: 8,
            h: 8,
            data: image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 255]))
                .into_raw()
                .into(),
            mips: vec![image::RgbaImage::from_fn(4, 4, |x, y| {
                image::Rgba([0, (x * 40) as u8, (y * 60) as u8, 255])
            })
            .into()],
        };
        let mut cache = Cache::default();
        let software = cache.filters(
            [Some(&texture), None, None],
            [Vec2::ZERO, Vec2::X * 0.5, Vec2::Y * 0.5],
            Vec2::X,
            Vec2::Y,
            1.,
            false,
        )[0]
        .unwrap();
        let mut builder = Builder::with_texture_limit([800, 800], 2);
        let index = builder.texture(Some(&texture))?;
        let image = &builder.frame.textures[index as usize];
        assert_eq!((image.width, image.height), (2, 2));
        for (i, pixel) in image.rgba.chunks_exact(4).enumerate() {
            let uv = (Vec2::new((i % 2) as f32, (i / 2) as f32) + Vec2::splat(0.5)) * 0.5;
            assert_eq!(pixel, software.diffuse(uv).as_slice());
        }
        Ok(())
    }

    #[test]
    fn only_largest_frame_texture_shrinks_under_pressure() -> Result<()> {
        let original = Texture {
            thumbnail: Default::default(),
            mips: vec![],
            w: 128,
            h: 128,
            data: vec![99; 128 * 128 * 4].into(),
        };
        // Target allocations leave exactly 32 KiB for the two texture copies.
        let mut builder = Builder::with_texture_limit([4096, 2730], 0);
        builder.texture(None)?;
        builder.texture(Some(&original))?;
        let (mut frame, _) = builder.finish()?;
        frame.fit_budget(128, 4)?;
        assert_eq!(frame.samples, 1);
        assert!(frame.estimated_bytes(1) <= 128 << 20);
        assert_eq!(frame.textures[0].rgba.as_slice(), [198, 208, 222, 255]);
        assert_eq!(frame.textures[1].rgba.as_slice(), vec![99; 64 * 64 * 4]);
        assert_eq!(original.data.len(), 128 * 128 * 4);
        Ok(())
    }
}
