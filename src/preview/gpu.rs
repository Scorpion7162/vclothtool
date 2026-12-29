use super::gpu_frame::{Batch, Frame, Image, Vertex};
use super::gpu_frame::{MAX_JOINTS, Weight};
use anyhow::{Context, Result, ensure};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    mem::{offset_of, size_of},
    slice,
};
use windows::{
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::{
                D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0,
                D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
            },
            Direct3D11::*,
            Dxgi::{Common::*, IDXGIDevice},
        },
    },
    core::{Interface, s},
};

// Non-Windows build hosts cannot run D3DCompile. Keep runtime compilation
// available for Windows binaries cross-compiled on those hosts.
#[cfg(not(embedded_viewport_shaders))]
#[path = "shader_compiler.rs"]
mod shader_compiler;

struct Target {
    size: [u32; 2],
    texture: ID3D11Texture2D,
    view: ID3D11RenderTargetView,
    depth: ID3D11DepthStencilView,
    staging: ID3D11Texture2D,
    resolved: Option<ID3D11Texture2D>,
    samples: u32,
}

struct CachedTexture<V = ID3D11ShaderResourceView> {
    image: Image,
    hash: u64,
    view: V,
}

fn image_hash(image: &Image) -> u64 {
    let mut hasher = DefaultHasher::new();
    image.hash(&mut hasher);
    hasher.finish()
}

fn same_storage(a: &Image, b: &Image) -> bool {
    a.width == b.width
        && a.height == b.height
        && std::sync::Arc::ptr_eq(&a.rgba, &b.rgba)
        && a.levels.len() == b.levels.len()
        && a.levels
            .iter()
            .zip(&b.levels)
            .all(|(x, y)| std::sync::Arc::ptr_eq(x, y))
}

// A parked scene may still own the body maps. Material slots can shift and
// repeated slots share one cache entry, so match images independently of order.
fn replacement_textures<V: Clone>(
    images: &[Image],
    parked: &[CachedTexture<V>],
    evicted: &[CachedTexture<V>],
) -> Vec<CachedTexture<V>> {
    let mut retained: Vec<CachedTexture<V>> = Vec::new();
    for image in images {
        if retained
            .iter()
            .any(|entry| same_storage(&entry.image, image))
        {
            continue;
        }
        let mut candidates = parked.iter().chain(evicted).filter(|entry| {
            entry.image.width == image.width
                && entry.image.height == image.height
                && entry.image.levels.len() == image.levels.len()
        });
        let Some(entry) = candidates
            .clone()
            .find(|e| same_storage(&e.image, image))
            .or_else(|| {
                // Most changed maps differ immediately. Hash only if we would
                // otherwise compare several full images of the same shape.
                let first = candidates.next()?;
                if &first.image == image {
                    return Some(first);
                }
                let mut hash = None;
                candidates.find(|e| {
                    e.hash == *hash.get_or_insert_with(|| image_hash(image)) && &e.image == image
                })
            })
        else {
            continue;
        };
        if !retained
            .iter()
            .any(|e| e.hash == entry.hash && e.image == entry.image)
        {
            retained.push(CachedTexture {
                image: image.clone(),
                hash: entry.hash,
                view: entry.view.clone(),
            });
        }
    }
    retained
}

// MSAA support belongs to the device and survives viewport resizes.
#[derive(Default)]
struct SampleSupport([std::sync::OnceLock<bool>; 2]);

impl SampleSupport {
    fn choose(&self, requested: u32, mut probe: impl FnMut(u32) -> bool) -> u32 {
        for (samples, cached) in [4, 2].into_iter().zip(&self.0) {
            if samples <= requested && *cached.get_or_init(|| probe(samples)) {
                return samples;
            }
        }
        1
    }
}

fn material_slots<T: Clone>(batch: &Batch, textures: &[T]) -> [Option<T>; 4] {
    [
        textures.get(batch.texture as usize).cloned(),
        textures.get(batch.normal as usize).cloned(),
        textures.get(batch.specular as usize).cloned(),
        textures.last().cloned(),
    ]
}

#[derive(Default)]
pub(super) struct StaticScene {
    vertex_count: usize,
    textures: Vec<CachedTexture>,
    material_slots: Vec<[Option<ID3D11ShaderResourceView>; 4]>,
    index_buffer: Option<ID3D11Buffer>,
    vertex_buffer: Option<(usize, ID3D11Buffer)>,
}
impl Renderer {
    // A replacement packet invalidates the spare scene. Keep only backing
    // resources already covered by the incoming frame's memory estimate.
    pub(super) fn prepare_replacement(&mut self, frame: &Frame, parked: &StaticScene) {
        self.bound_skin = None;
        self.vertex_count = 0;
        self.material_slots.clear();
        self.index_buffer = None;
        let bytes = std::mem::size_of_val(frame.vertices.as_slice());
        if self
            .vertex_buffer
            .as_ref()
            .is_some_and(|(size, _)| *size != bytes)
        {
            self.vertex_buffer = None;
        }
        self.textures = replacement_textures(&frame.textures, &parked.textures, &self.textures);
    }

    pub(super) fn swap_scene(&mut self, other: &mut StaticScene) {
        use std::mem::swap;
        self.bound_skin = None;
        swap(&mut self.vertex_count, &mut other.vertex_count);
        swap(&mut self.textures, &mut other.textures);
        swap(&mut self.material_slots, &mut other.material_slots);
        swap(&mut self.index_buffer, &mut other.index_buffer);
        swap(&mut self.vertex_buffer, &mut other.vertex_buffer);
    }
}
struct Surface {
    serial: u64,
    view: ID3D11RenderTargetView,
    mutex: windows::Win32::Graphics::Dxgi::IDXGIKeyedMutex,
    size: [u32; 2],
    lines: Vec<[f32; 5]>,
}
pub struct Renderer {
    // Original count before indexing. The worker drops the CPU vertex array
    // after upload, so reuse and parked-scene swaps rely on this metadata.
    vertex_count: usize,
    // The immediate context is private. A resident camera draw can keep
    // the scene pipeline bound until it changes or an overlay replaces it.
    bound_skin: Option<bool>,
    defer_copy: bool,
    alternate: Option<([u32; 2], ID3D11Texture2D)>,
    surface: Option<Surface>,
    imported: Vec<Surface>,
    line_vs: ID3D11VertexShader,
    line_ps: ID3D11PixelShader,
    name: String,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    vertex_shader: ID3D11VertexShader,
    pixel_shader: ID3D11PixelShader,
    layout: ID3D11InputLayout,
    sampler: ID3D11SamplerState,
    depth: ID3D11DepthStencilState,
    rasterizer: ID3D11RasterizerState,
    target: Option<Target>,
    sample_support: SampleSupport,
    textures: Vec<CachedTexture>,
    material_slots: Vec<[Option<ID3D11ShaderResourceView>; 4]>,
    readback: Vec<u8>,
    index_buffer: Option<ID3D11Buffer>,
    vertex_buffer: Option<(usize, ID3D11Buffer)>,
    camera: ID3D11Buffer,
    skin_layout: ID3D11InputLayout,
    skin_shader: ID3D11VertexShader,
    palette: ID3D11Buffer,
    weights: Option<(usize, usize, ID3D11Buffer)>,
}

fn texture_desc(size: [u32; 2], format: DXGI_FORMAT) -> D3D11_TEXTURE2D_DESC {
    D3D11_TEXTURE2D_DESC {
        Width: size[0],
        Height: size[1],
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        ..Default::default()
    }
}

fn texture(
    device: &ID3D11Device,
    descriptor: &D3D11_TEXTURE2D_DESC,
    data: Option<&D3D11_SUBRESOURCE_DATA>,
) -> Result<ID3D11Texture2D> {
    let mut texture = None;
    // Initial bytes, if present, cover all rows of the one-subresource descriptor.
    unsafe { device.CreateTexture2D(descriptor, data.map(std::ptr::from_ref), Some(&mut texture)) }
        .context("Creating viewport texture")?;
    texture.context("Direct3D returned no texture")
}

impl Target {
    fn new(device: &ID3D11Device, size: [u32; 2], samples: u32) -> Result<Self> {
        let mut desc = texture_desc(size, DXGI_FORMAT_R8G8B8A8_UNORM);
        desc.SampleDesc.Count = samples;
        desc.BindFlags = D3D11_BIND_RENDER_TARGET.0 as u32;
        let color = texture(device, &desc, None)?;
        let mut depth_desc = texture_desc(size, DXGI_FORMAT_D32_FLOAT);
        depth_desc.SampleDesc.Count = samples;
        depth_desc.BindFlags = D3D11_BIND_DEPTH_STENCIL.0 as u32;
        let depth_texture = texture(device, &depth_desc, None)?;
        let mut view = None;
        let mut depth = None;
        // Formats directly identify their render/depth views for one 2D mip.
        unsafe {
            device.CreateRenderTargetView(&color, None, Some(&mut view))?;
            device.CreateDepthStencilView(&depth_texture, None, Some(&mut depth))?;
        }
        desc.BindFlags = 0;
        desc.SampleDesc.Count = 1;
        let resolved = (samples > 1)
            .then(|| texture(device, &desc, None))
            .transpose()?;
        desc.Usage = D3D11_USAGE_STAGING;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        Ok(Self {
            size,
            samples,
            resolved,
            texture: color,
            view: view.context("Direct3D returned no render view")?,
            depth: depth.context("Direct3D returned no depth view")?,
            staging: texture(device, &desc, None)?,
        })
    }
}

impl Renderer {
    pub fn new() -> Result<Self> {
        let mut device = None;
        let mut context = None;
        // Use the default hardware adapter so successful initialization always
        // means acceleration. The caller can use its software renderer on error.
        unsafe {
            D3D11CreateDevice(
                None::<&windows::Win32::Graphics::Dxgi::IDXGIAdapter>,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_FLAG(0),
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        }
        .context("Opening Direct3D 11 hardware adapter")?;
        let device = device.context("Missing Direct3D device")?;
        let context = context.context("Missing Direct3D context")?;
        let description =
            unsafe { device.cast::<IDXGIDevice>()?.GetAdapter()?.GetDesc()? }.Description;
        let name = String::from_utf16_lossy(
            &description[..description
                .iter()
                .position(|&ch| ch == 0)
                .unwrap_or(description.len())],
        );
        #[cfg(embedded_viewport_shaders)]
        let vertex: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/vertex.cso"));
        #[cfg(not(embedded_viewport_shaders))]
        let vertex = shader_compiler::shader(s!("vertex"), s!("vs_5_0"))?;
        #[cfg(not(embedded_viewport_shaders))]
        let vertex = shader_compiler::blob_bytes(&vertex);
        #[cfg(embedded_viewport_shaders)]
        let pixel: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/pixel.cso"));
        #[cfg(not(embedded_viewport_shaders))]
        let pixel = shader_compiler::shader(s!("pixel"), s!("ps_5_0"))?;
        #[cfg(not(embedded_viewport_shaders))]
        let pixel = shader_compiler::blob_bytes(&pixel);
        let mut vertex_shader = None;
        let mut pixel_shader = None;
        let mut layout = None;
        let input = |name, index, format, offset| D3D11_INPUT_ELEMENT_DESC {
            SemanticName: name,
            SemanticIndex: index,
            Format: format,
            AlignedByteOffset: offset as u32,
            ..Default::default()
        };
        let xyz = DXGI_FORMAT_R32G32B32_FLOAT;
        let attributes = [
            input(s!("POSITION"), 0, xyz, offset_of!(Vertex, position)),
            input(
                s!("TEXCOORD"),
                0,
                DXGI_FORMAT_R32G32_FLOAT,
                offset_of!(Vertex, uv),
            ),
            input(s!("TEXCOORD"), 1, xyz, offset_of!(Vertex, diffuse)),
            input(s!("TEXCOORD"), 2, xyz, offset_of!(Vertex, highlight)),
            input(s!("TEXCOORD"), 3, xyz, offset_of!(Vertex, edge)),
            input(s!("TEXCOORD"), 4, xyz, offset_of!(Vertex, tint)),
            input(s!("TEXCOORD"), 5, xyz, offset_of!(Vertex, normal)),
            input(s!("TEXCOORD"), 6, xyz, offset_of!(Vertex, tangent)),
            input(s!("TEXCOORD"), 7, xyz, offset_of!(Vertex, bitangent)),
            input(s!("TEXCOORD"), 8, xyz, offset_of!(Vertex, key)),
            input(s!("TEXCOORD"), 9, xyz, offset_of!(Vertex, light)),
            input(s!("TEXCOORD"), 10, xyz, offset_of!(Vertex, material)),
            input(s!("TEXCOORD"), 11, xyz, offset_of!(Vertex, scale)),
        ];
        let sampler_desc = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_ANISOTROPIC,
            AddressU: D3D11_TEXTURE_ADDRESS_WRAP,
            AddressV: D3D11_TEXTURE_ADDRESS_WRAP,
            AddressW: D3D11_TEXTURE_ADDRESS_WRAP,
            MaxAnisotropy: super::sampling::MAX_ANISOTROPY,
            ComparisonFunc: D3D11_COMPARISON_ALWAYS,
            MaxLOD: f32::MAX,
            ..Default::default()
        };
        let stencil = D3D11_DEPTH_STENCILOP_DESC {
            StencilFailOp: D3D11_STENCIL_OP_KEEP,
            StencilDepthFailOp: D3D11_STENCIL_OP_KEEP,
            StencilPassOp: D3D11_STENCIL_OP_KEEP,
            StencilFunc: D3D11_COMPARISON_ALWAYS,
        };
        let depth_desc = D3D11_DEPTH_STENCIL_DESC {
            DepthEnable: true.into(),
            DepthWriteMask: D3D11_DEPTH_WRITE_MASK_ALL,
            DepthFunc: D3D11_COMPARISON_LESS,
            FrontFace: stencil,
            BackFace: stencil,
            ..Default::default()
        };
        let raster_desc = D3D11_RASTERIZER_DESC {
            FillMode: D3D11_FILL_SOLID,
            CullMode: D3D11_CULL_NONE,
            MultisampleEnable: true.into(),
            DepthClipEnable: true.into(),
            ..Default::default()
        };
        let (mut sampler, mut depth, mut rasterizer) = (None, None, None);
        // All descriptors and bytecode above live through these calls.
        unsafe {
            device.CreateVertexShader(
                vertex,
                None::<&ID3D11ClassLinkage>,
                Some(&mut vertex_shader),
            )?;
            device.CreatePixelShader(
                pixel,
                None::<&ID3D11ClassLinkage>,
                Some(&mut pixel_shader),
            )?;
            device.CreateInputLayout(&attributes, vertex, Some(&mut layout))?;
            device.CreateSamplerState(&sampler_desc, Some(&mut sampler))?;
            device.CreateDepthStencilState(&depth_desc, Some(&mut depth))?;
            device.CreateRasterizerState(&raster_desc, Some(&mut rasterizer))?;
        }
        let desc = D3D11_BUFFER_DESC {
            ByteWidth: size_of::<[[f32; 4]; 4]>() as u32,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            ..Default::default()
        };
        #[cfg(embedded_viewport_shaders)]
        let skin: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/skinned.cso"));
        #[cfg(not(embedded_viewport_shaders))]
        let skin = shader_compiler::shader(s!("skinned"), s!("vs_5_0"))?;
        #[cfg(not(embedded_viewport_shaders))]
        let skin = shader_compiler::blob_bytes(&skin);
        #[cfg(embedded_viewport_shaders)]
        let (vs, ps) = (
            &include_bytes!(concat!(env!("OUT_DIR"), "/line_vs.cso"))[..],
            &include_bytes!(concat!(env!("OUT_DIR"), "/line_ps.cso"))[..],
        );
        #[cfg(not(embedded_viewport_shaders))]
        let (v, p) = (
            shader_compiler::shader(s!("line_vs"), s!("vs_5_0"))?,
            shader_compiler::shader(s!("line_ps"), s!("ps_5_0"))?,
        );
        #[cfg(not(embedded_viewport_shaders))]
        let (vs, ps) = (
            shader_compiler::blob_bytes(&v),
            shader_compiler::blob_bytes(&p),
        );
        let (mut line_vs, mut line_ps) = (None, None);
        unsafe {
            device.CreateVertexShader(vs, None::<&ID3D11ClassLinkage>, Some(&mut line_vs))?;
            device.CreatePixelShader(ps, None::<&ID3D11ClassLinkage>, Some(&mut line_ps))?;
        }
        let mut skin_shader = None;
        let mut skin_layout = None;
        let mut palette = None;
        let mut elements = attributes.to_vec();
        elements.push(D3D11_INPUT_ELEMENT_DESC {
            InputSlot: 1,
            ..input(s!("BLENDINDICES"), 0, DXGI_FORMAT_R32G32B32A32_UINT, 0)
        });
        // The constant buffer is always updated as a complete 682-joint palette.
        unsafe {
            device.CreateVertexShader(skin, None::<&ID3D11ClassLinkage>, Some(&mut skin_shader))?;
            device.CreateInputLayout(&elements, skin, Some(&mut skin_layout))?;
            device.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: size_of::<[[[f32; 4]; 6]; MAX_JOINTS]>() as u32,
                    ..desc
                },
                None,
                Some(&mut palette),
            )?;
        }
        let mut camera = None;
        unsafe { device.CreateBuffer(&desc, None, Some(&mut camera)) }?;
        Ok(Self {
            skin_layout: skin_layout.context("Missing skin layout")?,
            skin_shader: skin_shader.context("Missing skin shader")?,
            palette: palette.context("Missing bone buffer")?,
            weights: None,
            camera: camera.context("Missing orbit camera buffer")?,
            name,
            bound_skin: None,
            defer_copy: false,
            alternate: None,
            device,
            context,
            vertex_shader: vertex_shader.context("Missing vertex shader")?,
            pixel_shader: pixel_shader.context("Missing pixel shader")?,
            layout: layout.context("Missing input layout")?,
            sampler: sampler.context("Missing sampler")?,
            depth: depth.context("Missing depth stencil state")?,
            rasterizer: rasterizer.context("Missing rasterizer state")?,
            surface: None,
            vertex_count: 0,
            imported: Vec::new(),
            line_vs: line_vs.context("Missing overlay vertex shader")?,
            line_ps: line_ps.context("Missing overlay pixel shader")?,
            target: None,
            sample_support: SampleSupport::default(),
            textures: Vec::new(),
            material_slots: Vec::new(),
            readback: Vec::new(),
            index_buffer: None,
            vertex_buffer: None,
        })
    }

    #[cfg(test)]
    pub(super) fn test_device(&self) -> &ID3D11Device {
        &self.device
    }

    #[cfg(test)]
    pub(super) fn surface_fence(&self, handle: usize) -> Result<impl Fn() -> Result<()>> {
        use windows::Win32::Graphics::Dxgi::IDXGIKeyedMutex;
        let mut tex: Option<ID3D11Texture2D> = None;
        unsafe {
            self.device.OpenSharedResource(
                windows::Win32::Foundation::HANDLE(handle as *mut _),
                &mut tex,
            )?;
        }
        let mutex = tex.unwrap().cast::<IDXGIKeyedMutex>()?;
        Ok(move || unsafe {
            ensure!(
                (Interface::vtable(&mutex).AcquireSync)(Interface::as_raw(&mutex), 0, 500).0 == 0,
                "Presentation timeout"
            );
            mutex.ReleaseSync(0)?;
            Ok(())
        })
    }

    #[cfg(test)]
    pub(super) fn snapshot(&self, handle: usize, size: [u32; 2]) -> Result<Vec<u8>> {
        use windows::Win32::Graphics::Dxgi::IDXGIKeyedMutex;
        let mut tex: Option<ID3D11Texture2D> = None;
        let mut target = Target::new(&self.device, size, 1)?;
        let mut desc = texture_desc(size, DXGI_FORMAT_B8G8R8A8_UNORM);
        desc.Usage = D3D11_USAGE_STAGING;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        target.staging = texture(&self.device, &desc, None)?;
        unsafe {
            self.device.OpenSharedResource(
                windows::Win32::Foundation::HANDLE(handle as *mut _),
                &mut tex,
            )?;
            let tex = tex.unwrap();
            let mutex = tex.cast::<IDXGIKeyedMutex>()?;
            ensure!(
                (Interface::vtable(&mutex).AcquireSync)(Interface::as_raw(&mutex), 0, 500).0 == 0,
                "Test surface timeout"
            );
            self.context.CopyResource(&target.staging, &tex);
            mutex.ReleaseSync(0)?;
        }
        self.read_output(&target, Vec::new())
    }

    pub(super) fn set_surface(
        &mut self,
        handle: usize,
        serial: u64,
        lines: Vec<[f32; 5]>,
    ) -> Result<()> {
        if let Some(i) = self.imported.iter().position(|s| s.serial == serial) {
            let mut hit = self.imported.remove(i);
            hit.lines = lines;
            self.surface = Some(hit);
            return Ok(());
        }
        let mut tex: Option<ID3D11Texture2D> = None;
        unsafe {
            self.device.OpenSharedResource(
                windows::Win32::Foundation::HANDLE(handle as *mut _),
                &mut tex,
            )?;
            let tex = tex.context("Cannot open presentation surface")?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            tex.GetDesc(&mut desc);
            ensure!(
                desc.Format == DXGI_FORMAT_B8G8R8A8_UNORM && desc.SampleDesc.Count == 1,
                "Invalid presentation format"
            );
            let mut view = None;
            self.device
                .CreateRenderTargetView(&tex, None, Some(&mut view))?;
            self.surface = Some(Surface {
                serial,
                view: view.context("No shared target")?,
                mutex: tex.cast()?,
                size: [desc.Width, desc.Height],
                lines,
            });
        }
        Ok(())
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn samples(&self) -> u32 {
        self.target.as_ref().map_or(1, |target| target.samples)
    }

    fn supported_samples(&self, requested: u32) -> u32 {
        self.sample_support.choose(requested, |samples| {
            [DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_D32_FLOAT]
                .into_iter()
                .all(|format| {
                    unsafe { self.device.CheckMultisampleQualityLevels(format, samples) }
                        .unwrap_or(0)
                        > 0
                })
        })
    }

    pub fn render(&mut self, frame: &Frame) -> Result<Vec<u8>> {
        self.draw(frame, None, false, false)
    }

    // The worker retains the validated batches between camera messages.
    pub(super) fn render_orbit(
        &mut self,
        frame: &Frame,
        transform: [[f32; 4]; 4],
        reuse: bool,
    ) -> Result<Vec<u8>> {
        ensure!(
            transform.iter().flatten().all(|v| v.is_finite())
                && transform[3][..3].iter().all(|v| *v > 0.),
            "Invalid orbit transform"
        );
        self.draw(frame, Some(transform), reuse, false)
    }

    pub(super) fn render_skinned(
        &mut self,
        frame: &Frame,
        transform: [[f32; 4]; 4],
        reuse: bool,
        weights: &[Weight],
        bones: &[[[f32; 4]; 6]],
    ) -> Result<Vec<u8>> {
        ensure!(
            transform.iter().flatten().all(|v| v.is_finite())
                && transform[3][..3].iter().all(|v| *v > 0.),
            "Invalid skin camera"
        );
        ensure!(
            (1..=MAX_JOINTS).contains(&bones.len())
                && bones.iter().flatten().flatten().all(|x| x.is_finite()),
            "Invalid joint palette"
        );
        if reuse {
            ensure!(
                self.weights
                    .as_ref()
                    .is_some_and(|(n, b, _)| *n == self.vertex_count && *b == bones.len()),
                "Missing resident skin"
            );
        } else {
            ensure!(
                !weights.is_empty() && weights.len() == frame.vertices.len(),
                "Invalid skin length"
            );
            ensure!(
                weights.iter().all(|w| w.valid(bones.len())),
                "Invalid joint index"
            );
            let desc = D3D11_BUFFER_DESC {
                ByteWidth: std::mem::size_of_val(weights).try_into()?,
                Usage: D3D11_USAGE_IMMUTABLE,
                BindFlags: D3D11_BIND_VERTEX_BUFFER.0 as u32,
                ..Default::default()
            };
            let data = D3D11_SUBRESOURCE_DATA {
                pSysMem: weights.as_ptr().cast(),
                ..Default::default()
            };
            let mut buffer = None;
            // The immutable buffer is initialized from exactly ByteWidth bytes.
            unsafe {
                self.device
                    .CreateBuffer(&desc, Some(&data), Some(&mut buffer))?;
            }
            self.weights = Some((
                weights.len(),
                bones.len(),
                buffer.context("Missing skin data")?,
            ));
        }
        let mut palette = [[[0f32; 4]; 6]; MAX_JOINTS];
        palette[..bones.len()].copy_from_slice(bones);
        // UpdateSubresource copies the full palette before the stack array expires.
        unsafe {
            self.context
                .UpdateSubresource(&self.palette, 0, None, palette.as_ptr().cast(), 0, 0);
        }
        self.draw(frame, Some(transform), reuse, true)
    }

    fn draw(
        &mut self,
        frame: &Frame,
        transform: Option<[[f32; 4]; 4]>,
        reuse: bool,
        skin: bool,
    ) -> Result<Vec<u8>> {
        // Invalidate eagerly so failed draws never leave a valid cache marker.
        let bound = self.bound_skin.take() == Some(skin) && reuse;
        if !skin {
            self.weights = None;
        }
        if !reuse {
            validate(frame)?;
            self.vertex_count = frame.vertices.len();
        } else {
            ensure!(
                frame.vertices.is_empty() || frame.vertices.len() == self.vertex_count,
                "Resident vertex count mismatch"
            );
        }
        let size = [frame.width, frame.height];
        let samples = self.supported_samples(frame.samples);
        if self
            .target
            .as_ref()
            .is_none_or(|target| target.size != size || target.samples != samples)
        {
            self.target = None;
            self.target = Some(Target::new(&self.device, size, samples)?);
        }
        // The worker keeps the same GPU resources for camera and bone updates.
        // Multiple material slots may point to a single cached texture.
        if !reuse {
            // Resolve and retain COM handles once per scene, not on each orbit tick.
            self.material_slots.clear();
            // Release bindings from the previous garment and submit deferred
            // resource destruction on scene changes only. Orbit and skinning
            // updates reuse their scene and never pay this cost.
            unsafe { self.context.ClearState() };
            let textures = self.cached_textures(&frame.textures)?;
            unsafe { self.context.Flush() };
            self.material_slots.extend(
                frame
                    .batches
                    .iter()
                    .map(|batch| material_slots(batch, &textures)),
            );
        }
        ensure!(
            self.material_slots.len() == frame.batches.len(),
            "Missing resident material slots"
        );
        let target = self.target.as_ref().context("Missing render target")?;
        // Skin weights use a parallel vertex stream. Only compact static scenes.
        let mut compact = None;
        if !reuse {
            self.index_buffer = None;
            if !skin && transform.is_some() && frame.vertices.len() >= 192 {
                let (unique, indices) = index_vertices(&frame.vertices);
                if unique.len() * 10 < frame.vertices.len() * 9 {
                    // The frame budget counts uncompressed vertices. A recycled
                    // buffer must leave room for the new indices as well.
                    let index_bytes = std::mem::size_of_val(indices.as_slice());
                    let geometry_bytes = std::mem::size_of_val(frame.vertices.as_slice());
                    if self.vertex_buffer.as_ref().is_some_and(|(capacity, _)| {
                        *capacity > geometry_bytes.saturating_sub(index_bytes)
                    }) {
                        self.vertex_buffer = None;
                    }
                    let desc = D3D11_BUFFER_DESC {
                        ByteWidth: index_bytes.try_into()?,
                        Usage: D3D11_USAGE_IMMUTABLE,
                        BindFlags: D3D11_BIND_INDEX_BUFFER.0 as u32,
                        ..Default::default()
                    };
                    let data = D3D11_SUBRESOURCE_DATA {
                        pSysMem: indices.as_ptr().cast(),
                        ..Default::default()
                    };
                    unsafe {
                        self.device.CreateBuffer(
                            &desc,
                            Some(&data),
                            Some(&mut self.index_buffer),
                        )?;
                    }
                    compact = Some(unique);
                }
            }
        }
        let vertices = if self.vertex_count == 0 {
            None
        } else {
            let vertex_count = compact.as_ref().map_or(self.vertex_count, Vec::len);
            let byte_count = vertex_count * size_of::<Vertex>();
            if reuse {
                let (capacity, buffer) = self
                    .vertex_buffer
                    .as_ref()
                    .context("Missing resident geometry")?;
                ensure!(
                    self.index_buffer.is_some() || *capacity >= byte_count,
                    "Resident geometry too small"
                );
                (!bound).then(|| buffer.clone())
            } else {
                if self.vertex_buffer.as_ref().is_none_or(|(capacity, _)| {
                    *capacity < byte_count || *capacity > byte_count * 2
                }) {
                    let desc = D3D11_BUFFER_DESC {
                        ByteWidth: byte_count.try_into()?,
                        Usage: D3D11_USAGE_DYNAMIC,
                        BindFlags: D3D11_BIND_VERTEX_BUFFER.0 as u32,
                        CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                        ..Default::default()
                    };
                    let mut buffer = None;
                    unsafe { self.device.CreateBuffer(&desc, None, Some(&mut buffer)) }
                        .context("Creating viewport vertex buffer")?;
                    self.vertex_buffer =
                        Some((byte_count, buffer.context("Missing vertex buffer")?));
                }
                let (_, buffer) = self
                    .vertex_buffer
                    .as_ref()
                    .context("Missing vertex buffer")?;
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                // WRITE_DISCARD returns a fresh writable range while prior draws
                // finish. The capacity check above covers this entire byte slice.
                unsafe {
                    self.context
                        .Map(buffer, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))?;
                    if let Some(sources) = compact {
                        // Write in order without reading write-combined memory.
                        // There is one source per vertex in the mapped range.
                        let dst = mapped.pData.cast::<Vertex>();
                        for (i, source) in sources.into_iter().enumerate() {
                            dst.add(i).write_unaligned(frame.vertices[source as usize]);
                        }
                    } else {
                        std::ptr::copy_nonoverlapping(
                            frame.vertices.as_ptr().cast::<u8>(),
                            mapped.pData.cast::<u8>(),
                            byte_count,
                        );
                    }
                    self.context.Unmap(buffer, 0);
                }
                Some(buffer.clone())
            }
        };
        let viewport = D3D11_VIEWPORT {
            Width: frame.width as f32,
            Height: frame.height as f32,
            MaxDepth: 1.,
            ..Default::default()
        };
        let context = &self.context;
        let stride = size_of::<Vertex>() as u32;
        let offset = 0;
        // Resource dimensions, batch indices, and vertex ranges were validated
        // above. COM retains every bound object during draw/copy calls.
        unsafe {
            let surface = self.surface.take();
            let view = if let Some(s) = &surface {
                ensure!(s.size == size && samples == 1, "Invalid shared target size");
                let hr =
                    (Interface::vtable(&s.mutex).AcquireSync)(Interface::as_raw(&s.mutex), 0, 250);
                ensure!(hr.0 == 0, "Shared surface busy");
                &s.view
            } else {
                &target.view
            };
            context.ClearRenderTargetView(view, &[0.; 4]);
            context.ClearDepthStencilView(&target.depth, D3D11_CLEAR_DEPTH.0, 1., 0);
            context.OMSetRenderTargets(Some(&[Some(view.clone())]), &target.depth);
            context.RSSetViewports(Some(&[viewport]));
            // The camera buffer changes every frame, its binding does not.
            if let Some(mut rows) = transform {
                if surface.is_some() {
                    rows[3][3] = ((rows[3][3] as u32) & !8) as f32;
                }
                context.UpdateSubresource(&self.camera, 0, None, rows.as_ptr().cast(), 0, 0);
            }
            if !bound {
                context.OMSetDepthStencilState(&self.depth, 0);
                context.RSSetState(&self.rasterizer);
                context.IASetInputLayout(if skin {
                    &self.skin_layout
                } else {
                    &self.layout
                });
                let weights = self.weights.as_ref().map(|(_, _, buffer)| buffer.clone());
                context.IASetVertexBuffers(
                    1,
                    1,
                    Some(&weights),
                    Some(&(size_of::<Weight>() as u32)),
                    Some(&offset),
                );
                context.IASetIndexBuffer(self.index_buffer.as_ref(), DXGI_FORMAT_R32_UINT, 0);
                context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                context.IASetVertexBuffers(0, 1, Some(&vertices), Some(&stride), Some(&offset));
                // Unbound constants read as zero for pre-projected vertices.
                let constants = [transform.map(|_| self.camera.clone())];
                context.VSSetConstantBuffers(0, Some(&constants));
                context.PSSetConstantBuffers(0, Some(&constants));
                context.VSSetConstantBuffers(1, Some(&[skin.then(|| self.palette.clone())]));
                context.VSSetShader(
                    if skin {
                        &self.skin_shader
                    } else {
                        &self.vertex_shader
                    },
                    None,
                );
                context.PSSetShader(&self.pixel_shader, None);
                context.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
                if let Some(first) = self.material_slots.first() {
                    context.VSSetShaderResources(3, Some(&first[3..]));
                }
            }
            for (batch, slots) in frame.batches.iter().zip(&self.material_slots) {
                if !bound || frame.batches.len() > 1 {
                    context.PSSetShaderResources(0, Some(slots));
                }
                if self.index_buffer.is_some() {
                    context.DrawIndexed(batch.count, batch.first, 0);
                } else {
                    context.Draw(batch.count, batch.first);
                }
            }
            // A plain orbit leaves the IA, shaders and material views intact.
            // Scene replacement clears the context before loading new textures.
            if transform.is_some() && surface.as_ref().is_none_or(|s| s.lines.is_empty()) {
                self.bound_skin = Some(skin);
            }
            if let Some(s) = &surface
                && !s.lines.is_empty()
            {
                context.IASetInputLayout(None::<&ID3D11InputLayout>);
                context.IASetPrimitiveTopology(
                    windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_POINTLIST,
                );
                context.VSSetShader(&self.line_vs, None);
                context.PSSetShader(&self.line_ps, None);
                let mut skeleton = false;
                for &[x, y, u, v, floor] in &s.lines {
                    if floor == 0. && !skeleton {
                        context.ClearDepthStencilView(&target.depth, D3D11_CLEAR_DEPTH.0, 1., 0);
                        skeleton = true;
                    }
                    let steps = (x - u).hypot(y - v).ceil().min((size[0] + size[1]) as f32);
                    let color = if floor > 0. {
                        [103. / 255., 133. / 255., 156. / 255., 150. / 255.]
                    } else {
                        [1., 174. / 255., 64. / 255., 1.]
                    };
                    let rows = [
                        [x, y, u, v],
                        [
                            2. / size[0] as f32,
                            -2. / size[1] as f32,
                            steps,
                            if floor > 0. { 0.99999994 } else { 0. },
                        ],
                        color,
                        [0.; 4],
                    ];
                    context.UpdateSubresource(&self.camera, 0, None, rows.as_ptr().cast(), 0, 0);
                    context.Draw(steps as u32 + 1, 0);
                }
            }
            context.OMSetRenderTargets(None, None::<&ID3D11DepthStencilView>);
            if let Some(s) = surface {
                s.mutex.ReleaseSync(0)?;
                self.imported.retain(|old| old.size == size);
                if self.imported.len() >= 3 {
                    self.imported.remove(0);
                }
                self.imported.push(s);
                return Ok(Vec::new());
            }
            let source = if let Some(resolved) = &target.resolved {
                context.ResolveSubresource(
                    resolved,
                    0,
                    &target.texture,
                    0,
                    DXGI_FORMAT_R8G8B8A8_UNORM,
                );
                resolved
            } else {
                &target.texture
            };
            context.CopyResource(&target.staging, source);
        }
        if std::mem::take(&mut self.defer_copy) {
            return Ok(Vec::new());
        }
        let output = std::mem::take(&mut self.readback);
        let mut pixels = self.read_output(target, output)?;
        if samples > 1 {
            // Resolve averages uncovered transparent black samples into edge
            // colors. Return straight RGBA like the single-sample renderer.
            straighten_edges(&mut pixels);
        }
        Ok(pixels)
    }

    fn cached_textures(&mut self, images: &[Image]) -> Result<Vec<ID3D11ShaderResourceView>> {
        let mut previous = std::mem::take(&mut self.textures);
        let mut current: Vec<CachedTexture> = Vec::new();
        let mut views = Vec::with_capacity(images.len());
        previous.reverse();
        for image in images {
            // A changed diffuse map leaves its old cache entry at the top.
            // Delta packets retain the original Arc for unchanged maps, so
            // find those before scanning or hashing multi-megabyte buffers.
            let shared = |entry: &CachedTexture| same_storage(&entry.image, image);
            if let Some(index) = previous.iter().rposition(shared) {
                let entry = previous.swap_remove(index);
                views.push(entry.view.clone());
                current.push(entry);
                continue;
            }
            if let Some(entry) = current.iter().find(|entry| shared(entry)) {
                views.push(entry.view.clone());
                continue;
            }
            if let Some(entry) = previous.pop_if(|entry| &entry.image == image) {
                views.push(entry.view.clone());
                current.push(entry);
                continue;
            }
            let hash = image_hash(image);
            // A digest only narrows candidates: exact bytes and dimensions
            // establish identity even after in-place edits or hash collisions.
            let matches = |entry: &CachedTexture| entry.hash == hash && &entry.image == image;
            if let Some(entry) = current.iter().find(|entry| matches(entry)) {
                views.push(entry.view.clone());
                continue;
            }
            let entry = if let Some(index) = previous.iter().position(matches) {
                previous.swap_remove(index)
            } else {
                CachedTexture {
                    image: image.clone(),
                    hash,
                    view: self.upload(image)?,
                }
            };
            views.push(entry.view.clone());
            current.push(entry);
        }
        // Retain only this frame's distinct images, releasing obsolete resources.
        self.textures = current;
        Ok(views)
    }

    fn upload(&self, image: &Image) -> Result<ID3D11ShaderResourceView> {
        let mut desc = texture_desc([image.width, image.height], DXGI_FORMAT_R8G8B8A8_UNORM);
        let last = image.levels.len() as u32;
        let missing = image.width.max(image.height).ilog2() - last;
        desc.BindFlags = D3D11_BIND_SHADER_RESOURCE.0 as u32;
        desc.MipLevels = last + 1 + missing;
        let data: Vec<_> = std::iter::once(&image.rgba)
            .chain(&image.levels)
            .enumerate()
            .map(|(level, pixels)| D3D11_SUBRESOURCE_DATA {
                pSysMem: pixels.as_ptr().cast(),
                SysMemPitch: (image.width >> level).max(1) * 4,
                ..Default::default()
            })
            .collect();
        let texture = if missing == 0 {
            desc.Usage = D3D11_USAGE_IMMUTABLE;
            let mut resource = None;
            // validate() checked every level. The array has exactly MipLevels
            // descriptors and the frame keeps their pixel storage alive.
            unsafe {
                self.device
                    .CreateTexture2D(&desc, Some(data.as_ptr()), Some(&mut resource))
            }?;
            resource.context("Direct3D returned no texture")?
        } else {
            desc.BindFlags |= D3D11_BIND_RENDER_TARGET.0 as u32;
            desc.MiscFlags = D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32;
            let resource = texture(&self.device, &desc, None)?;
            for (level, src) in data.iter().enumerate() {
                unsafe {
                    self.context.UpdateSubresource(
                        &resource,
                        level as u32,
                        None,
                        src.pSysMem,
                        src.SysMemPitch,
                        0,
                    );
                }
            }
            resource
        };
        let mut view = None;
        // The view inherits the texture's format and owns a COM reference.
        unsafe {
            self.device
                .CreateShaderResourceView(&texture, None, Some(&mut view))
        }?;
        let view = view.context("Direct3D returned no texture view")?;
        if missing > 0 {
            // Restrict generation to the last authored level and its children.
            let mut tail = None;
            if last > 0 {
                let tail_desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
                    Format: desc.Format,
                    ViewDimension: windows::Win32::Graphics::Direct3D::D3D_SRV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_SRV {
                            MostDetailedMip: last,
                            MipLevels: missing + 1,
                        },
                    },
                };
                unsafe {
                    self.device.CreateShaderResourceView(
                        &texture,
                        Some(&tail_desc),
                        Some(&mut tail),
                    )
                }?;
                ensure!(tail.is_some(), "Direct3D returned no mip view");
            }
            unsafe {
                self.context.GenerateMips(tail.as_ref().unwrap_or(&view));
            }
        }
        Ok(view)
    }

    pub(super) fn defer_copy(&mut self) {
        self.defer_copy = true;
    }

    // Keep the first copy in flight while the second frame is decoded and drawn.
    pub(super) fn rotate_staging(&mut self) -> Result<()> {
        let target = self.target.as_mut().context("No active target")?;
        if self
            .alternate
            .as_ref()
            .is_none_or(|(size, _)| *size != target.size)
        {
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            unsafe {
                target.staging.GetDesc(&mut desc);
            }
            self.alternate = Some((target.size, texture(&self.device, &desc, None)?));
        }
        std::mem::swap(&mut target.staging, &mut self.alternate.as_mut().unwrap().1);
        unsafe {
            self.context.Flush();
        }
        self.defer_copy = true;
        Ok(())
    }

    pub(super) fn finish_copy(&self, out: &mut [u8], pair: bool) -> Result<()> {
        let target = self.target.as_ref().context("Missing staging target")?;
        let pitch = target.size[0] as usize * 4;
        let len = pitch * target.size[1] as usize;
        ensure!(
            out.len() == len * if pair { 2 } else { 1 },
            "Bad readback size"
        );
        for (i, dest) in out.chunks_exact_mut(len).enumerate() {
            let source = if pair && i == 0 {
                &self
                    .alternate
                    .as_ref()
                    .context("Missing first staging target")?
                    .1
            } else {
                &target.staging
            };
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            unsafe {
                self.context
                    .Map(source, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
                let stride = map.RowPitch as usize;
                let valid = !map.pData.is_null() && stride >= pitch;
                if valid {
                    // Skip device pitch padding. The GPU region stays mapped until all rows are copied.
                    let step = if stride == pitch { len } else { pitch };
                    for (row, chunk) in dest.chunks_exact_mut(step).enumerate() {
                        std::ptr::copy_nonoverlapping(
                            map.pData.cast::<u8>().add(row * stride),
                            chunk.as_mut_ptr(),
                            step,
                        );
                    }
                }
                self.context.Unmap(source, 0);
                ensure!(valid, "Invalid staging data");
            }
            if target.samples > 1 {
                straighten_edges(dest);
            }
        }
        Ok(())
    }

    pub(super) fn recycle_readback(&mut self, pixels: Vec<u8>) {
        self.readback = pixels;
    }

    fn read_output(&self, target: &Target, output: Vec<u8>) -> Result<Vec<u8>> {
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            self.context
                .Map(&target.staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let result = if !mapped.pData.is_null() {
                let start = mapped.pData.cast::<u8>();
                // D3D guarantees each mapped row contains width * 4 bytes.
                // Never construct a slice over potentially uninitialized padding.
                copy_readback(
                    target.size,
                    mapped.RowPitch as usize,
                    output,
                    |offset, len| Some(slice::from_raw_parts(start.add(offset), len)),
                )
            } else {
                Err(anyhow::anyhow!("Missing Direct3D staging texture data"))
            };
            self.context.Unmap(&target.staging, 0);
            result
        }
    }
}

fn copy_readback<'a>(
    [width, height]: [u32; 2],
    stride: usize,
    mut output: Vec<u8>,
    mut read: impl FnMut(usize, usize) -> Option<&'a [u8]>,
) -> Result<Vec<u8>> {
    ensure!(
        (1..=4096).contains(&width) && (1..=4096).contains(&height),
        "Invalid Direct3D staging texture dimensions"
    );
    let pitch = width as usize * 4;
    let rows = height as usize;
    ensure!(
        stride >= pitch && stride <= isize::MAX as usize / rows,
        "Invalid Direct3D staging texture pitch"
    );
    let size = pitch * rows;
    output.clear();
    if output.capacity() > 2 * size {
        output = Vec::new();
    }
    output.try_reserve_exact(size)?;
    let (count, bytes) = if pitch == stride {
        (1, size)
    } else {
        (rows, pitch)
    };
    for row in 0..count {
        let line = read(row * stride, bytes)
            .filter(|data| data.len() == bytes)
            .context("Truncated Direct3D staging texture")?;
        output.extend_from_slice(line);
    }
    Ok(output)
}

fn straighten_edges(pixels: &mut [u8]) {
    fn correct(pixels: &mut [[u8; 4]]) {
        for pixel in pixels {
            let alpha = u16::from(pixel[3]);
            if (1..255).contains(&alpha) {
                for channel in &mut pixel[..3] {
                    *channel = ((u16::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
                }
            }
        }
    }
    // Only partially covered pixels need unpremultiplication. A fixed-size
    // reduction lets LLVM check a whole block without branching per pixel.
    let (blocks, tail) = pixels.as_chunks_mut::<4>().0.as_chunks_mut::<32>();
    for block in blocks {
        let mut partial = false;
        for pixel in &*block {
            partial |= pixel[3].wrapping_sub(1) < 254;
        }
        if partial {
            correct(block);
        }
    }
    correct(tail);
}

// Store source offsets instead of duplicating 152-byte vertices before we
// even know whether compaction pays off. The frame outlives the upload.
// Bounded lookup. Collisions can reduce reuse but never merge unequal attributes.
fn index_vertices(vertices: &[Vertex]) -> (Vec<u32>, Vec<u32>) {
    let mut slots = vec![u32::MAX; 4096];
    let mut unique = Vec::<u32>::with_capacity(vertices.len());
    let mut indices = Vec::with_capacity(vertices.len());
    for (source, v) in vertices.iter().enumerate() {
        let hash = v.position.iter().fold(0u32, |h, x| {
            (h.rotate_left(11) ^ x.to_bits()).wrapping_mul(0x9e3779b1)
        });
        let slot = &mut slots[(hash >> 20) as usize];
        if *slot == u32::MAX
            || bytemuck::bytes_of(&vertices[unique[*slot as usize] as usize])
                != bytemuck::bytes_of(v)
        {
            *slot = unique.len() as u32;
            unique.push(source as u32);
        }
        indices.push(*slot);
    }
    (unique, indices)
}

#[test]
fn indexed_attributes_round_trip() {
    let mut v = Vertex::default();
    let mut input = vec![v; 6];
    v.uv[0] = 1.;
    input[4] = v;
    let (unique, indices) = index_vertices(&input);
    assert!(unique.len() < input.len());
    assert_eq!(indices.len(), input.len());
    for (i, v) in indices.iter().zip(&input) {
        assert_eq!(
            bytemuck::bytes_of(&input[unique[*i as usize] as usize]),
            bytemuck::bytes_of(v)
        );
    }
}

pub(super) fn finite_vertices(vertices: &[Vertex]) -> bool {
    let (blocks, tail) = bytemuck::cast_slice::<Vertex, u32>(vertices).as_chunks::<8>();
    let mut max = [0u32; 8];
    for block in blocks {
        for i in 0..8 {
            max[i] = max[i].max(block[i] & 0x7fff_ffff);
        }
    }
    max.iter()
        .chain(tail)
        .all(|bits| bits & 0x7fff_ffff < 0x7f80_0000)
}

fn validate(frame: &Frame) -> Result<()> {
    ensure!(matches!(frame.samples, 1 | 2 | 4), "Invalid MSAA count");
    ensure!(
        (1..=4096).contains(&frame.width) && (1..=4096).contains(&frame.height),
        "Invalid GPU target dimensions"
    );
    ensure!(
        frame.vertices.len() <= 2_000_000
            && frame.batches.len() <= 4096
            && frame.textures.len() <= 512,
        "GPU frame exceeds resource limits"
    );
    let mut bytes = 0;
    for image in &frame.textures {
        bytes += image.transfer_bytes()?;
        ensure!(bytes <= 1024 << 20, "GPU textures exceed 1024 MiB");
    }
    for batch in &frame.batches {
        ensure!(
            (batch.texture as usize) < frame.textures.len()
                && [batch.normal, batch.specular]
                    .into_iter()
                    .all(|index| index == u32::MAX || (index as usize) < frame.textures.len()),
            "Invalid batch texture"
        );
        ensure!(
            batch.count.is_multiple_of(3)
                && batch
                    .first
                    .checked_add(batch.count)
                    .is_some_and(|end| end as usize <= frame.vertices.len()),
            "Invalid GPU triangle range"
        );
    }
    ensure!(finite_vertices(&frame.vertices), "Non-finite GPU vertex");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn material_slots_preserve_missing_maps_and_environment() {
        let batch = Batch {
            texture: 1,
            normal: u32::MAX,
            specular: 0,
            ..Default::default()
        };
        assert_eq!(
            material_slots(&batch, &[11, 22, 33]),
            [Some(22), None, Some(11), Some(33)]
        );
    }

    #[test]
    fn readback_is_contiguous_or_skips_padding_and_reuses_storage() -> Result<()> {
        let pixels: Vec<u8> = (0..16).collect();
        let recycled = vec![255; 24];
        let original = recycled.as_ptr();
        let mut calls = 0;
        let tight = copy_readback([2, 2], 8, recycled, |offset, len| {
            calls += 1;
            pixels.get(offset..offset + len)
        })?;
        assert_eq!(calls, 1);
        assert_eq!(tight.as_ptr(), original);
        assert_eq!(tight, pixels);
        let padded = [&pixels[..8], &[99; 4], &pixels[8..]].concat();
        let packed = copy_readback([2, 2], 12, vec![255; 4096], |offset, len| {
            padded.get(offset..offset + len)
        })?;
        assert_eq!(packed, pixels);
        assert!(packed.capacity() < 4096);
        Ok(())
    }

    #[test]
    fn readback_rejects_invalid_ranges_before_reading() {
        for (size, stride) in [
            ([0, 1], 4),
            ([1, 0], 4),
            ([4097, 1], 16388),
            ([1, u32::MAX], 4),
            ([2, 2], 7),
            ([1, 2], usize::MAX),
        ] {
            assert!(copy_readback(size, stride, Vec::new(), |_, _| panic!()).is_err());
        }
        let short = [0; 15];
        for stride in [8, 12] {
            assert!(
                copy_readback([2, 2], stride, Vec::new(), |offset, len| {
                    short.get(offset..offset + len)
                })
                .is_err()
            );
        }
    }

    #[test]
    fn sample_support_probes_each_requested_level_once_per_device() {
        let support = SampleSupport::default();
        let mut probes = Vec::new();
        assert_eq!(support.choose(1, |_| panic!()), 1);
        for request in [4, 4, 2, 1, 4] {
            let selected = support.choose(request, |samples| {
                probes.push(samples);
                samples == 2
            });
            assert_eq!(selected, request.min(2));
        }
        assert_eq!(probes, [4, 2]);
        assert_eq!(SampleSupport::default().choose(4, |_| true), 4);
    }

    #[test]
    fn edge_correction_matches_scalar_for_all_alphas() {
        for offset in 0..32 {
            let mut pixels = vec![0; (256 * 32 + offset) * 4];
            for alpha in 0..=255u8 {
                let start = (alpha as usize * 32 + offset) * 4;
                pixels[start..start + 4].copy_from_slice(&[alpha, 127, 255, alpha]);
            }
            let mut expected = pixels.clone();
            for pixel in expected.as_chunks_mut::<4>().0 {
                let a = pixel[3] as u32;
                if a != 0 && a != 255 {
                    for c in &mut pixel[..3] {
                        *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
                    }
                }
            }
            straighten_edges(&mut pixels);
            assert!(pixels == expected);
        }
    }

    #[test]
    fn checks_all_vertex_components_including_remainder() {
        let v = Vertex {
            position: [-0., f32::MIN, f32::MAX],
            ..Default::default()
        };
        assert!(finite_vertices(&[v]));
        for i in 0..std::mem::size_of::<Vertex>() / 4 {
            for bad in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
                let mut copy = v;
                bytemuck::cast_slice_mut::<Vertex, f32>(std::slice::from_mut(&mut copy))[i] = bad;
                assert!(!finite_vertices(&[copy]));
            }
        }
    }
    fn vertex(position: [f32; 3], uv: [f32; 2]) -> Vertex {
        Vertex {
            position,
            uv,
            diffuse: [1.; 3],
            edge: [1.; 3],
            tint: [1.; 3],
            ..Default::default()
        }
    }

    fn quad(z: f32, u: f32) -> [Vertex; 6] {
        let a = vertex([-0.8, -0.8, z], [u, 0.]);
        let b = vertex([0.8, -0.8, z], [u, 0.]);
        let c = vertex([0.8, 0.8, z], [u, 0.]);
        let d = vertex([-0.8, 0.8, z], [u, 0.]);
        [a, b, c, a, c, d]
    }

    fn solid(rgba: [u8; 4]) -> Image {
        Image {
            width: 1,
            height: 1,
            levels: Vec::new(),
            rgba: rgba.to_vec().into(),
        }
    }

    #[test]
    fn parked_body_views_survive_slot_changes_but_reject_modified_mips() {
        let cached = |image: Image, view: u32| CachedTexture {
            hash: image_hash(&image),
            image,
            view,
        };
        let body = || Image {
            width: 2,
            height: 2,
            rgba: vec![200; 16].into(),
            levels: vec![vec![100; 4].into()],
        };
        let parked = [cached(solid([10; 4]), 1), cached(body(), 2)];
        let evicted = [cached(solid([20; 4]), 3), cached(solid([30; 4]), 4)];
        let mut changed = parked[1].image.clone();
        changed.levels[0] = vec![101; 4].into();
        let next = [
            solid([40; 4]),
            evicted[1].image.clone(),
            body(),
            parked[1].image.clone(),
            changed.clone(),
        ];
        let kept = replacement_textures(&next, &parked, &evicted);
        assert_eq!(kept.iter().map(|e| e.view).collect::<Vec<_>>(), [4, 2]);
        assert!(same_storage(&kept[1].image, &next[2]));
        // Even a hash collision must not make an edited mip reuse a stale view.
        let mut collision = cached(body(), 5);
        collision.hash = image_hash(&changed);
        assert!(replacement_textures(&[changed], &parked, &[collision]).is_empty());
    }

    #[test]
    #[ignore = "Requires a Direct3D 11 hardware adapter"]
    fn hardware_authored_mips_and_cache() -> Result<()> {
        let mut renderer = Renderer::new()?;
        let mut frame = Frame {
            samples: 1,
            width: 127,
            height: 127,
            vertices: quad(0.5, 0.)
                .into_iter()
                .map(|mut v| {
                    // Force minification to the smallest mip.
                    v.uv = [v.position[0] * 256., v.position[1] * 256.];
                    v
                })
                .collect(),
            textures: vec![Image {
                width: 4,
                height: 4,
                rgba: [255, 0, 0, 255].repeat(16).into(),
                levels: vec![[0, 255, 0, 255].repeat(4).into()],
            }],
            batches: vec![Batch {
                first: 0,
                count: 6,
                texture: 0,
                normal: u32::MAX,
                specular: u32::MAX,
            }],
        };
        let centre = 4 * (127 * 63 + 63);
        for expected in [[0, 255, 0, 255], [0, 0, 255, 255], [255, 0, 0, 255]] {
            let pixels = renderer.render(&frame)?;
            assert_eq!(&pixels[centre..centre + 4], &expected);
            if frame.textures[0].levels.len() == 1 {
                frame.textures[0].levels.push(vec![0, 0, 255, 255].into());
            } else {
                frame.textures[0].levels.clear();
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "Requires a Direct3D 11 hardware adapter"]
    fn hardware_oblique_weave() -> Result<()> {
        let mut renderer = Renderer::new()?;
        let frame = Frame {
            samples: 1,
            width: 127,
            height: 127,
            vertices: quad(0.5, 0.)
                .into_iter()
                .map(|mut v| {
                    let [x, y, _] = v.position;
                    v.uv = [(x * 63.5 * 4. + 0.5) / 64., (0.5 - y * 63.5) / 64.];
                    v
                })
                .collect(),
            textures: vec![super::super::sampling::weave().into()],
            batches: vec![Batch {
                first: 0,
                count: 6,
                texture: 0,
                normal: u32::MAX,
                specular: u32::MAX,
            }],
        };
        let pixels = renderer.render(&frame)?;
        for (row, green) in [(63, 0), (65, 255)] {
            let offset = 4 * (127 * row + 63);
            let rgb = &pixels[offset..offset + 3];
            assert!(
                rgb[0].abs_diff(128) < 32 && rgb[1].abs_diff(green) < 50,
                "{row} {rgb:?}"
            );
        }
        Ok(())
    }

    #[test]
    #[ignore = "Requires a Direct3D 11 hardware adapter"]
    fn hardware_orbit_duplicate_maps() -> Result<()> {
        let mut renderer = Renderer::new()?;
        let image = Image {
            width: 2048,
            height: 2048,
            levels: Vec::new(),
            rgba: vec![255; 2048 * 2048 * 4].into(),
        };
        let mut frame = Frame {
            samples: 1,
            width: 512,
            height: 512,
            vertices: quad(0.5, 0.).to_vec(),
            batches: vec![Batch {
                first: 0,
                count: 6,
                texture: 1,
                normal: u32::MAX,
                specular: u32::MAX,
            }],
            textures: vec![image.clone(), image, solid([0; 4])],
        };
        let camera = [
            [1., 0., 0., 0.],
            [0., 1., 0., 0.],
            [0., 0., 1., 0.],
            [1., 1., 1., 0.],
        ];
        let baseline = renderer.render_orbit(&frame, camera, false)?;
        assert!(baseline.iter().any(|v| *v != 0));
        let mut times = Vec::new();
        for _ in 0..31 {
            let start = std::time::Instant::now();
            let pixels = renderer.render_orbit(&frame, camera, true)?;
            times.push(start.elapsed());
            assert!(pixels == baseline);
        }
        times.sort();
        eprintln!(
            "{} duplicate 2K maps median {:?}, p95 {:?}",
            renderer.name(),
            times[15],
            times[29]
        );
        let original_view = renderer.textures[0].view.clone();
        let mut parked = StaticScene::default();
        renderer.swap_scene(&mut parked);
        frame.textures[0] = solid([255, 0, 0, 255]);
        renderer.prepare_replacement(&frame, &parked);
        assert!(renderer.render_orbit(&frame, camera, false)? == baseline);
        assert_eq!(renderer.textures[1].view, original_view);
        frame.textures[1] = solid([0, 0, 255, 255]);
        let changed = renderer.render_orbit(&frame, camera, false)?;
        assert!(changed != baseline);
        assert_ne!(renderer.textures[1].view, original_view);
        assert!(renderer.render_orbit(&frame, camera, true)? == changed);
        Ok(())
    }

    #[test]
    fn rejects_invalid_gpu_ranges_without_opening_a_device() {
        let mut frame = Frame {
            samples: 1,
            width: 127,
            height: 95,
            vertices: quad(0.5, 0.).to_vec(),
            batches: vec![Batch {
                first: 0,
                count: 6,
                texture: 0,
                normal: u32::MAX,
                specular: u32::MAX,
            }],
            textures: vec![solid([255; 4])],
        };
        assert!(validate(&frame).is_ok());
        frame.samples = 3;
        assert!(validate(&frame).is_err());
        frame.samples = 1;
        frame.batches[0].normal = 1;
        assert!(validate(&frame).is_err());
        frame.batches[0].normal = u32::MAX;
        frame.batches[0].specular = 1;
        assert!(validate(&frame).is_err());
        frame.batches[0].specular = u32::MAX;
        frame.batches[0].first = 1;
        assert!(validate(&frame).is_err());
        frame.batches[0].first = 0;
        std::sync::Arc::make_mut(&mut frame.textures[0].rgba).pop();
        assert!(validate(&frame).is_err());
        frame.textures[0] = solid([255; 4]);
        frame.vertices[0].diffuse[0] = f32::NAN;
        assert!(validate(&frame).is_err());
    }

    #[test]
    #[ignore = "Requires a Direct3D 11 hardware adapter"]
    fn hardware_resident_orbit_reprojects_and_resets() -> Result<()> {
        let mut renderer = Renderer::new()?;
        let frame = Frame {
            samples: 1,
            width: 64,
            height: 64,
            vertices: quad(0.5, 0.).to_vec(),
            batches: vec![Batch {
                first: 0,
                count: 6,
                texture: 0,
                normal: u32::MAX,
                specular: u32::MAX,
            }],
            textures: vec![solid([255; 4])],
        };
        let baseline = renderer.render(&frame)?;
        assert!(baseline.iter().any(|v| *v != 0));
        // A new packet may share all texture bytes and vertex capacity while
        // carrying different positions. Reuse storage, never the old geometry.
        let mut frame = frame;
        let original_view = renderer.textures[0].view.clone();
        let original_buffer = renderer.vertex_buffer.as_ref().unwrap().1.clone();
        frame.textures[0] = solid([255; 4]);
        frame.vertices[0].position[0] += 0.5;
        let parked = StaticScene::default();
        renderer.prepare_replacement(&frame, &parked);
        assert!(renderer.render(&frame)? != baseline);
        assert_eq!(renderer.textures[0].view, original_view);
        assert_eq!(renderer.vertex_buffer.as_ref().unwrap().1, original_buffer);
        frame.vertices = quad(0.5, 0.).to_vec();
        frame.textures[0] = solid([255, 0, 0, 255]);
        renderer.prepare_replacement(&frame, &parked);
        assert!(renderer.textures.is_empty() && renderer.material_slots.is_empty());
        assert!(renderer.render(&frame)? != baseline);
        assert_ne!(renderer.textures[0].view, original_view);
        frame.textures[0] = solid([255; 4]);
        frame.vertices.truncate(3);
        renderer.prepare_replacement(&frame, &parked);
        assert!(renderer.vertex_buffer.is_none());
        frame.vertices = quad(0.5, 0.).to_vec();
        assert!(baseline == renderer.render(&frame)?);
        let mut camera = [
            [1., 0., 0., 0.],
            [0., 1., 0., 0.],
            [0., 0., 1., 0.],
            [1., 1., 1., 0.],
        ];
        assert!(baseline == renderer.render_orbit(&frame, camera, false)?);
        // Switch from a full-size buffer to a compact indexed scene with
        // roughly two thirds unique vertices, within the normal reuse range.
        let mut indexed = Frame {
            width: 64,
            height: 64,
            samples: 1,
            vertices: (0..32).flat_map(|i| quad(0.5, i as f32)).collect(),
            batches: vec![Batch {
                count: 192,
                ..frame.batches[0]
            }],
            textures: vec![solid([255; 4])],
        };
        let raw = std::mem::size_of_val(indexed.vertices.as_slice());
        renderer.render(&indexed)?;
        assert_eq!(renderer.vertex_buffer.as_ref().unwrap().0, raw);
        renderer.prepare_replacement(&indexed, &parked);
        let compact_pixels = renderer.render_orbit(&indexed, camera, false)?;
        assert!(renderer.index_buffer.is_some());
        assert!(renderer.vertex_buffer.as_ref().unwrap().0 + indexed.vertices.len() * 4 <= raw);
        indexed.vertices = Vec::new();
        indexed.textures = Vec::new();
        assert!(compact_pixels == renderer.render_orbit(&indexed, camera, true)?);
        assert_eq!(renderer.bound_skin, Some(false));
        let mut indexed_scene = StaticScene::default();
        renderer.swap_scene(&mut indexed_scene);
        assert_eq!(renderer.bound_skin, None);
        assert!(baseline == renderer.render_orbit(&frame, camera, false)?);
        renderer.swap_scene(&mut indexed_scene);
        assert_eq!(renderer.bound_skin, None);
        assert!(compact_pixels == renderer.render_orbit(&indexed, camera, true)?);
        renderer.prepare_replacement(&frame, &parked);
        assert!(baseline == renderer.render_orbit(&frame, camera, false)?);
        camera[0][3] = 2.;
        assert!(
            renderer
                .render_orbit(&frame, camera, true)?
                .iter()
                .all(|v| *v == 0)
        );
        camera[0][3] = 0.;
        assert!(baseline == renderer.render_orbit(&frame, camera, true)?);
        camera[0][3] = 2.;
        renderer.render_orbit(&frame, camera, true)?;
        camera[0][3] = 0.;
        let mut joint = [[0.; 4]; 6];
        for i in 0..6 {
            joint[i][i % 3] = 1.;
        }
        let mut palette = vec![[[0.; 4]; 6]; MAX_JOINTS];
        palette[MAX_JOINTS - 1] = joint;
        let weights = vec![
            Weight {
                uv_slot: 0,
                indices: [0, 0, 0, (MAX_JOINTS - 1) as u16],
                values: [0, 0, 0, 255]
            };
            frame.vertices.len()
        ];
        assert!(baseline == renderer.render_skinned(&frame, camera, false, &weights, &palette)?);
        let vertices = std::mem::take(&mut frame.vertices);
        assert!(baseline == renderer.render_skinned(&frame, camera, true, &[], &palette)?);
        palette[MAX_JOINTS - 1][0][3] = 2.;
        assert!(
            renderer
                .render_skinned(&frame, camera, true, &[], &palette)?
                .iter()
                .all(|v| *v == 0)
        );
        frame.vertices = vertices;
        assert!(baseline == renderer.render(&frame)?);
        Ok(())
    }

    #[test]
    #[ignore = "Requires a Direct3D 11 hardware adapter"]
    fn hardware_minification_filters_all_material_slots() -> Result<()> {
        let mut renderer = Renderer::new()?;
        let mut frame = Frame {
            samples: 1,
            width: 127,
            height: 95,
            vertices: quad(0.5, 0.).to_vec(),
            batches: vec![Batch {
                first: 0,
                count: 6,
                texture: 0,
                normal: u32::MAX,
                specular: u32::MAX,
            }],
            textures: vec![],
        };
        let stripes = |channel: usize| {
            Image::from(image::RgbaImage::from_fn(128, 128, |x, _| {
                let v = if x % 2 == 0 { 0 } else { 255 };
                image::Rgba(if channel == 1 {
                    [v, 128, 0, 255]
                } else {
                    [v, v, v, 255]
                })
            }))
        };
        // Centre the quad on an extreme texel of each map. At a distance
        // each screen pixel covers several stripes and should see their mean.
        for (slot, expected) in [(0, 128u8), (1, 0), (2, 64)] {
            frame.textures = vec![solid([100, 100, 100, 255]), stripes(slot)];
            frame.batches[0].texture = if slot == 0 { 1 } else { 0 };
            frame.batches[0].normal = if slot == 1 { 1 } else { u32::MAX };
            frame.batches[0].specular = if slot == 2 { 1 } else { u32::MAX };
            for v in &mut frame.vertices {
                v.normal = [0., -1., 0.];
                v.tangent = [1., 0., 0.];
                v.bitangent = [0., 0., 1.];
                v.key = if slot == 2 {
                    [0., -1., 0.]
                } else {
                    [1., 0., 0.]
                };
                v.light = [
                    0.,
                    if slot == 2 { 0. } else { 1. },
                    if slot == 0 { 0. } else { (128 | slot) as f32 },
                ];
                v.material = [1., if slot == 2 { 1. } else { 0. }, 2.];
                v.scale = [1., 0., 0.];
                v.uv = [
                    v.position[0] * 4. + (if slot == 1 { 1.5 } else { 0.5 }) / 128.,
                    0.,
                ];
            }
            let centre = (47 * 127 + 63) * 4;
            let pixels = renderer.render(&frame)?;
            let value = pixels[centre];
            assert!(value.abs_diff(expected) <= 2, "slot {slot}: {value}");
            let view = renderer
                .textures
                .iter()
                .find(|t| t.image.width == 128)
                .unwrap()
                .view
                .clone();
            for v in &mut frame.vertices {
                v.uv = [1.5 / 128., 0.];
            }
            let zoomed = renderer.render(&frame)?[centre];
            assert!(zoomed > 80, "slot {slot}: {zoomed}");
            assert!(renderer.textures.iter().any(|t| t.view == view));
        }
        Ok(())
    }

    #[test]
    #[ignore = "Requires a Direct3D 11 hardware adapter"]
    fn hardware_draw_rgba_depth_cutout_repeat_and_barycentrics() -> Result<()> {
        let mut renderer = Renderer::new()?;
        eprintln!("Direct3D 11 hardware adapter: {}", renderer.name());
        let image = Image {
            width: 2,
            height: 1,
            levels: Vec::new(),
            rgba: vec![200, 20, 10, 31, 20, 160, 30, 32].into(),
        };
        let mut frame = Frame {
            samples: 1,
            width: 127,
            height: 95,
            vertices: quad(0.3, -0.25)
                .into_iter()
                .chain(quad(0.2, 1.25))
                .chain(quad(0.9, 0.))
                .collect(),
            batches: vec![
                Batch {
                    first: 0,
                    count: 6,
                    texture: 0,
                    normal: u32::MAX,
                    specular: u32::MAX,
                },
                Batch {
                    first: 6,
                    count: 6,
                    texture: 0,
                    normal: u32::MAX,
                    specular: u32::MAX,
                },
                Batch {
                    first: 12,
                    count: 6,
                    texture: 1,
                    normal: u32::MAX,
                    specular: u32::MAX,
                },
            ],
            textures: vec![image, solid([0, 0, 255, 255])],
        };
        let pixel = |pixels: &[u8], x: usize, y: usize| -> [u8; 4] {
            let offset = (y * 127 + x) * 4;
            pixels[offset..offset + 4].try_into().unwrap()
        };
        let output = renderer.render(&frame)?;
        assert_eq!(output.len(), 127 * 95 * 4);
        assert_eq!(pixel(&output, 0, 0), [0; 4]);
        assert_eq!(pixel(&output, 63, 47), [20, 160, 30, 255]);

        // A hidden red texel must contribute no colour to the green edge,
        // including when the bilinear footprint crosses the wrap boundary.
        for u in [0.51, -0.49, 0.99, 1.99] {
            frame.vertices[..6].copy_from_slice(&quad(0.3, u));
            let output = renderer.render(&frame)?;
            assert_eq!(pixel(&output, 63, 47), [20, 160, 30, 255]);
        }

        // A farther draw fills where a nearer fragment discarded its alpha.
        frame.batches.remove(0);
        let output = renderer.render(&frame)?;
        assert_eq!(pixel(&output, 63, 47), [0, 0, 255, 255]);

        let mut top = vertex([0., 0.81, 1.], [0.; 2]);
        let mut left = vertex([-0.8, -0.8, 1.], [0.; 2]);
        let mut right = vertex([0.8, -0.8, 1.], [0.; 2]);
        top.edge = [76., 0., 0.];
        left.edge = [0., 60., 0.];
        right.edge = [0., 0., 60.];
        top.diffuse = [0.2, 0.4, 0.6];
        left.diffuse = [0.4, 0.6, 0.8];
        right.diffuse = [0.6, 0.8, 1.];
        top.highlight = [10., 20., 30.];
        left.highlight = top.highlight;
        right.highlight = top.highlight;
        frame.vertices = vec![top, left, right];
        frame.batches = vec![Batch {
            first: 0,
            count: 3,
            texture: 0,
            normal: u32::MAX,
            specular: u32::MAX,
        }];
        frame.textures = vec![solid([100, 100, 100, 255])];
        let output = renderer.render(&frame)?;
        let edge = pixel(&output, 63, 9);
        assert!(
            edge[1] > 100 && edge[1] < 210 && edge[2] > 130 && edge[2] < 240,
            "{edge:?}"
        );
        let center = pixel(&output, 63, 47);
        assert!(
            center[0].abs_diff(45) <= 1
                && center[1].abs_diff(75) <= 1
                && center[2].abs_diff(105) <= 1,
            "{center:?}"
        );
        assert_eq!(center[3], 255);

        // A tangent-facing normal receives full key light. The specular mask
        // adds about 32 levels when perturbed towards the key. With only
        // the specular map the light grazes the face and the highlight fades to zero.
        frame.vertices = quad(0.5, 0.).to_vec();
        frame.batches[0].count = 6;
        frame.textures.push(solid([255, 128, 0, 255]));
        frame.textures.push(solid([128, 0, 0, 255]));
        for (flags, expected) in [(1, 227), (2, 0), (3, 132)] {
            frame.batches[0].normal = if flags & 1 != 0 { 1 } else { u32::MAX };
            frame.batches[0].specular = if flags & 2 != 0 { 2 } else { u32::MAX };
            for vertex in &mut frame.vertices {
                vertex.normal = [0., -1., 0.];
                vertex.tangent = [1., 0., 0.];
                vertex.bitangent = [0., 0., 1.];
                vertex.key = [1., 0., 0.];
                vertex.light = [0., 1., (128 | flags) as f32];
                vertex.material = [1., 1., 2.];
                vertex.scale = [1., 0., 0.];
            }
            let output = renderer.render(&frame)?;
            let center = pixel(&output, 63, 47);
            assert!(
                center[0].abs_diff(expected) <= 1,
                "flags={flags}, {center:?}"
            );
        }
        // Switch sample counts without changing target dimensions. A white
        // triangle on clear black must retain white RGB even at partial coverage.
        frame.vertices = vec![
            vertex([-0.81, -0.8, 0.5], [0.; 2]),
            vertex([0.8, -0.8, 0.5], [0.; 2]),
            vertex([0., 0.81, 0.5], [0.; 2]),
        ];
        frame.batches[0].count = 3;
        frame.batches[0].normal = u32::MAX;
        frame.batches[0].specular = u32::MAX;
        frame.textures = vec![solid([255; 4])];
        for requested in [2, 4, 1] {
            frame.samples = requested;
            let output = renderer.render(&frame)?;
            let actual = renderer.samples();
            eprintln!("MSAA requested {requested}, used {actual}");
            assert!(actual <= requested && matches!(actual, 1 | 2 | 4));
            assert_eq!(pixel(&output, 63, 47), [255; 4]);
            let mut partial = false;
            for rgba in output.as_chunks::<4>().0 {
                if (1..255).contains(&rgba[3]) {
                    assert_eq!(&rgba[..3], &[255; 3]);
                    partial = true;
                }
            }
            assert_eq!(partial, actual > 1);
        }
        Ok(())
    }
}
