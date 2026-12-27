use crate::{DevicePixels, Pixels, Result, SharedString, Size, size};
use smallvec::SmallVec;
#[cfg(windows)]
use std::sync::Arc;

use image::{Delay, Frame};
use std::{
    borrow::Cow,
    fmt,
    hash::Hash,
    sync::atomic::{AtomicUsize, Ordering::SeqCst},
};

/// A source of assets for this app to use.
pub trait AssetSource: 'static + Send + Sync {
    /// Load the given asset from the source path.
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>>;

    /// List the assets at the given path.
    fn list(&self, path: &str) -> Result<Vec<SharedString>>;
}

impl AssetSource for () {
    fn load(&self, _path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(None)
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(vec![])
    }
}

/// A unique identifier for the image cache
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct ImageId(pub usize);

#[derive(PartialEq, Eq, Hash, Clone)]
pub(crate) struct RenderImageParams {
    pub(crate) image_id: ImageId,
    pub(crate) frame_index: usize,
}

/// A cached and processed image, in BGRA format
pub struct RenderImage {
    /// The ID associated with this image
    pub id: ImageId,
    /// The scale factor of this image on render.
    pub(crate) scale_factor: f32,
    #[cfg(windows)]
    pub(crate) native: Option<Arc<NativeFrame>>,
    data: SmallVec<[Frame; 1]>,
}

impl PartialEq for RenderImage {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for RenderImage {}

/// Shared Direct3D surface. The owner holds it until the last image is dropped.
#[cfg(windows)]
pub struct NativeFrame {
    pub(crate) texture: windows::Win32::Graphics::Direct3D11::ID3D11Texture2D,
    pub(crate) size: Size<DevicePixels>,
    handle: usize,
    serial: usize,
}
#[cfg(windows)]
impl NativeFrame {
    /// Legacy DXGI handle, owned by the texture.
    pub fn handle(&self) -> usize {
        self.handle
    }
    /// Distinguish recycled operating system handles.
    pub fn serial(&self) -> usize {
        self.serial
    }
    /// Allocate a BGRA texture on the window's adapter.
    pub fn new(
        device: &windows::Win32::Graphics::Direct3D11::ID3D11Device,
        w: u32,
        h: u32,
    ) -> anyhow::Result<Self> {
        use windows::{
            Win32::Graphics::{
                Direct3D11::*,
                Dxgi::{Common::*, IDXGIResource},
            },
            core::Interface,
        };
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            MiscFlags: D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX.0 as u32,
            ..Default::default()
        };
        let mut out = None;
        unsafe {
            device.CreateTexture2D(&desc, None, Some(&mut out))?;
        }
        let texture = out.ok_or_else(|| anyhow::anyhow!("Missing shared surface"))?;
        let handle = unsafe { texture.cast::<IDXGIResource>()?.GetSharedHandle()? }.0 as usize;
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        Ok(Self {
            texture,
            handle,
            serial: NEXT.fetch_add(1, SeqCst),
            size: size(w.into(), h.into()),
        })
    }
}

impl RenderImage {
    /// Present a shared GPU frame without a CPU pixel buffer.
    #[cfg(windows)]
    pub fn from_native(frame: Arc<NativeFrame>) -> Self {
        let mut image = Self::new(Vec::<Frame>::new());
        image.native = Some(frame);
        image
    }

    /// Create a new image from the given data.
    pub fn new(data: impl Into<SmallVec<[Frame; 1]>>) -> Self {
        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

        Self {
            id: ImageId(NEXT_ID.fetch_add(1, SeqCst)),
            #[cfg(windows)]
            native: None,
            scale_factor: 1.0,
            data: data.into(),
        }
    }

    /// Convert this image into a byte slice.
    pub fn as_bytes(&self, frame_index: usize) -> Option<&[u8]> {
        self.data
            .get(frame_index)
            .map(|frame| frame.buffer().as_raw().as_slice())
    }

    /// Get the size of this image, in pixels.
    pub fn size(&self, frame_index: usize) -> Size<DevicePixels> {
        #[cfg(windows)]
        if let Some(frame) = &self.native {
            return frame.size;
        }
        let (width, height) = self.data[frame_index].buffer().dimensions();
        size(width.into(), height.into())
    }

    /// Get the size of this image, in pixels for display, adjusted for the scale factor.
    pub(crate) fn render_size(&self, frame_index: usize) -> Size<Pixels> {
        self.size(frame_index)
            .map(|v| (v.0 as f32 / self.scale_factor).into())
    }

    /// Get the delay of this frame from the previous
    pub fn delay(&self, frame_index: usize) -> Delay {
        #[cfg(windows)]
        if self.native.is_some() {
            return Delay::from_numer_denom_ms(0, 1);
        }
        self.data[frame_index].delay()
    }

    /// Get the number of frames for this image.
    pub fn frame_count(&self) -> usize {
        #[cfg(windows)]
        if self.native.is_some() {
            return 1;
        }
        self.data.len()
    }
}

impl fmt::Debug for RenderImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImageData")
            .field("id", &self.id)
            .field("size", &self.size(0))
            .finish()
    }
}
