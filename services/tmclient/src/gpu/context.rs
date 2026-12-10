//! Safe `wgpu 30` device, surface, and headless offscreen render-target context.
//!
//! Supports both desktop windows (`winit::window::Window` surface) and headless
//! `Rgba8Unorm` offscreen rendering (`new_headless_if_available`) with a paired
//! `Depth24Plus` depth buffer and automatic `TEXTURE_COMPRESSION_BC` capability detection.

use std::sync::Arc;

use crate::gpu::create_2d_target;

/// Default graphics backend mask (`DirectX 12 | Vulkan | OpenGL/GLES`).
pub const DEFAULT_GPU_BACKENDS: wgpu::Backends = wgpu::Backends::DX12
    .union(wgpu::Backends::VULKAN)
    .union(wgpu::Backends::GL);

/// Depth-stencil attachment format shared across 2D/3D render passes.
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;

/// Color format used by headless/offscreen render targets.
pub const OFFSCREEN_COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Default viewport dimensions for [`GpuContext::new_headless_if_available`].
pub const DEFAULT_HEADLESS_SIZE: (u32, u32) = (800, 600);

/// Errors produced during `wgpu` surface, adapter, device, or frame initialization.
#[derive(Debug, thiserror::Error)]
pub enum GpuError {
    /// Failed to create a presentation surface for the target window.
    #[error("failed to create wgpu window surface: {0}")]
    CreateSurface(#[from] wgpu::CreateSurfaceError),
    /// No compatible hardware or software graphics adapter was discovered.
    #[error("no compatible wgpu adapter found ({0})")]
    RequestAdapter(String),
    /// Logical device creation failed on the selected adapter.
    #[error("failed to create wgpu logical device: {0}")]
    RequestDevice(#[from] wgpu::RequestDeviceError),
    /// Surface reported zero supported color formats for the adapter.
    #[error("wgpu surface reported no supported color formats")]
    NoSurfaceFormats,
    /// Unrecoverable surface swapchain loss or validation failure.
    #[error("wgpu surface acquisition failed: {0}")]
    SurfaceLost(&'static str),
    /// Offscreen framebuffer staging buffer readback failure.
    #[error("wgpu offscreen readback failed: {0}")]
    Readback(String),
}

/// Initialized `wgpu` rendering context owning the device, queue, depth buffer,
/// and either a live window [`wgpu::Surface`] or an offscreen `Rgba8Unorm` target.
pub struct GpuContext {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: Option<wgpu::Surface<'static>>,
    surface_config: Option<wgpu::SurfaceConfiguration>,
    offscreen_color: Option<wgpu::Texture>,
    offscreen_color_view: Option<wgpu::TextureView>,
    depth_texture: wgpu::Texture,
    depth_view: wgpu::TextureView,
    color_format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    /// Whether the active `wgpu::Device` natively accepts `Bc1RgbaUnorm` / `Bc2RgbaUnorm`.
    pub supports_bc_compression: bool,
    adapter_info: wgpu::AdapterInfo,
}

impl GpuContext {
    /// Initializes a windowed `wgpu` context backed by a [`winit::window::Window`] surface.
    pub fn new_with_window(window: Arc<winit::window::Window>, width: u32, height: u32) -> Result<Self, GpuError> {
        let (clamped_w, clamped_h) = (width.max(1), height.max(1));
        let instance =
            create_wgpu_instance().ok_or_else(|| GpuError::RequestAdapter("no wgpu backend enabled".into()))?;
        let surface = instance.create_surface(window)?;
        let adapter = request_best_adapter(&instance, Some(&surface))?;
        let (device, queue, supports_bc_compression) = request_logical_device(&adapter)?;

        let caps = surface.get_capabilities(&adapter);
        if caps.formats.is_empty() {
            return Err(GpuError::NoSurfaceFormats);
        }
        let color_format = select_surface_format(&caps.formats);
        let alpha_mode = caps
            .alpha_modes
            .first()
            .copied()
            .unwrap_or(wgpu::CompositeAlphaMode::Auto);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: color_format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: clamped_w,
            height: clamped_h,
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats: Vec::new(),
        };
        surface.configure(&device, &config);

        let (depth_texture, depth_view) = create_depth_target(&device, clamped_w, clamped_h);
        let adapter_info = adapter.get_info();
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            surface: Some(surface),
            surface_config: Some(config),
            offscreen_color: None,
            offscreen_color_view: None,
            depth_texture,
            depth_view,
            color_format,
            width: clamped_w,
            height: clamped_h,
            supports_bc_compression,
            adapter_info,
        })
    }

    /// Attempts to initialize an `800x600` headless offscreen `Rgba8Unorm` context,
    /// returning `None` cleanly in CI environments without any Vulkan/GL/DX12 ICD.
    pub fn new_headless_if_available() -> Option<Self> {
        Self::new_offscreen_if_available(DEFAULT_HEADLESS_SIZE.0, DEFAULT_HEADLESS_SIZE.1)
    }

    /// Attempts to initialize a headless offscreen `Rgba8Unorm` context at `(width, height)`.
    pub fn new_offscreen_if_available(width: u32, height: u32) -> Option<Self> {
        let (clamped_w, clamped_h) = (width.max(1), height.max(1));
        let instance = create_wgpu_instance()?;
        let adapter = request_best_adapter(&instance, None).ok()?;
        let (device, queue, supports_bc_compression) = request_logical_device(&adapter).ok()?;
        let (offscreen_tex, offscreen_view) = create_offscreen_target(&device, clamped_w, clamped_h);
        let (depth_texture, depth_view) = create_depth_target(&device, clamped_w, clamped_h);
        let adapter_info = adapter.get_info();
        Some(Self {
            instance,
            adapter,
            device,
            queue,
            surface: None,
            surface_config: None,
            offscreen_color: Some(offscreen_tex),
            offscreen_color_view: Some(offscreen_view),
            depth_texture,
            depth_view,
            color_format: OFFSCREEN_COLOR_FORMAT,
            width: clamped_w,
            height: clamped_h,
            supports_bc_compression,
            adapter_info,
        })
    }

    /// Resizes the active swapchain surface (or headless color target) and `Depth24Plus` buffer.
    pub fn resize(&mut self, width: u32, height: u32) {
        let (clamped_w, clamped_h) = (width.max(1), height.max(1));
        if clamped_w == self.width && clamped_h == self.height {
            return;
        }
        (self.width, self.height) = (clamped_w, clamped_h);
        if let (Some(surface), Some(cfg)) = (&self.surface, &mut self.surface_config) {
            (cfg.width, cfg.height) = (clamped_w, clamped_h);
            surface.configure(&self.device, cfg);
        } else {
            let (tex, view) = create_offscreen_target(&self.device, clamped_w, clamped_h);
            self.offscreen_color = Some(tex);
            self.offscreen_color_view = Some(view);
        }
        (self.depth_texture, self.depth_view) = create_depth_target(&self.device, clamped_w, clamped_h);
    }

    /// Acquires the next swapchain frame when running in windowed mode, automatically
    /// reconfiguring outdated swapchains and returning `Ok(None)` when occluded or headless.
    pub fn acquire_surface_frame(&mut self) -> Result<Option<wgpu::SurfaceTexture>, GpuError> {
        let (Some(surface), Some(cfg)) = (&self.surface, &self.surface_config) else {
            return Ok(None);
        };
        match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => Ok(Some(frame)),
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                surface.configure(&self.device, cfg);
                Ok(Some(frame))
            }
            wgpu::CurrentSurfaceTexture::Outdated => {
                surface.configure(&self.device, cfg);
                match surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => Ok(Some(f)),
                    _ => Ok(None),
                }
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => Ok(None),
            wgpu::CurrentSurfaceTexture::Lost => {
                surface.configure(&self.device, cfg);
                Ok(None)
            }
            wgpu::CurrentSurfaceTexture::Validation => Err(GpuError::SurfaceLost("surface validation error")),
        }
    }

    /// Returns a reference to the underlying [`wgpu::Instance`].
    #[inline]
    pub fn instance(&self) -> &wgpu::Instance {
        &self.instance
    }

    /// Returns a reference to the selected [`wgpu::Adapter`].
    #[inline]
    pub fn adapter(&self) -> &wgpu::Adapter {
        &self.adapter
    }

    /// Returns a reference to the logical [`wgpu::Device`].
    #[inline]
    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    /// Returns a reference to the command submission [`wgpu::Queue`].
    #[inline]
    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// Active color attachment format (`Rgba8Unorm` in headless mode).
    #[inline]
    pub const fn color_format(&self) -> wgpu::TextureFormat {
        self.color_format
    }

    /// Active depth attachment format (`Depth24Plus`).
    #[inline]
    pub const fn depth_format(&self) -> wgpu::TextureFormat {
        DEPTH_FORMAT
    }

    /// View onto the `Depth24Plus` depth buffer matching [`Self::dimensions`].
    #[inline]
    pub fn depth_view(&self) -> &wgpu::TextureView {
        &self.depth_view
    }

    /// Offscreen `Rgba8Unorm` color texture when initialized in headless mode.
    #[inline]
    pub fn offscreen_color_texture(&self) -> Option<&wgpu::Texture> {
        self.offscreen_color.as_ref()
    }

    /// Offscreen `Rgba8Unorm` color view when initialized in headless mode.
    #[inline]
    pub fn offscreen_color_view(&self) -> Option<&wgpu::TextureView> {
        self.offscreen_color_view.as_ref()
    }

    /// Current render target `(width, height)` in physical pixels.
    #[inline]
    pub const fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Returns `true` when operating against an offscreen texture without a window surface.
    #[inline]
    pub const fn is_headless(&self) -> bool {
        self.surface.is_none()
    }

    /// Metadata describing the active GPU / software rasterizer adapter.
    #[inline]
    pub fn adapter_info(&self) -> &wgpu::AdapterInfo {
        &self.adapter_info
    }
}

fn create_wgpu_instance() -> Option<wgpu::Instance> {
    if wgpu::Instance::enabled_backend_features().is_empty() {
        return None;
    }
    let backends = wgpu::Backends::from_env().unwrap_or(DEFAULT_GPU_BACKENDS);
    Some(wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends,
        flags: wgpu::InstanceFlags::from_build_config().with_env(),
        memory_budget_thresholds: wgpu::MemoryBudgetThresholds::default(),
        backend_options: wgpu::BackendOptions::from_env_or_default(),
        display: None,
    }))
}

fn request_best_adapter(
    instance: &wgpu::Instance,
    compatible_surface: Option<&wgpu::Surface<'_>>,
) -> Result<wgpu::Adapter, GpuError> {
    if let Ok(adapter) = futures_executor::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        force_fallback_adapter: false,
        compatible_surface,
        apply_limit_buckets: false,
    })) {
        return Ok(adapter);
    }
    futures_executor::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        force_fallback_adapter: true,
        compatible_surface,
        apply_limit_buckets: false,
    }))
    .map_err(|e| GpuError::RequestAdapter(e.to_string()))
}

fn request_logical_device(adapter: &wgpu::Adapter) -> Result<(wgpu::Device, wgpu::Queue, bool), GpuError> {
    let supports_bc = adapter.features().contains(wgpu::Features::TEXTURE_COMPRESSION_BC);
    let required_features = if supports_bc {
        wgpu::Features::TEXTURE_COMPRESSION_BC
    } else {
        wgpu::Features::empty()
    };
    let base_limits = if adapter.get_info().backend == wgpu::Backend::Gl {
        wgpu::Limits::downlevel_webgl2_defaults()
    } else {
        wgpu::Limits::default()
    };
    let required_limits = base_limits.using_resolution(adapter.limits());
    let (device, queue) = futures_executor::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("tmclient_device"),
        required_features,
        required_limits,
        ..Default::default()
    }))?;
    Ok((device, queue, supports_bc))
}

fn select_surface_format(formats: &[wgpu::TextureFormat]) -> wgpu::TextureFormat {
    for &pref in &[wgpu::TextureFormat::Bgra8Unorm, wgpu::TextureFormat::Rgba8Unorm] {
        if formats.contains(&pref) {
            return pref;
        }
    }
    formats.iter().copied().find(|f| !f.is_srgb()).unwrap_or(formats[0])
}

fn create_offscreen_target(device: &wgpu::Device, w: u32, h: u32) -> (wgpu::Texture, wgpu::TextureView) {
    let usage =
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::TEXTURE_BINDING;
    create_2d_target(device, "tmclient_offscreen_rgba8", w, h, OFFSCREEN_COLOR_FORMAT, usage)
}

fn create_depth_target(device: &wgpu::Device, w: u32, h: u32) -> (wgpu::Texture, wgpu::TextureView) {
    let usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
    create_2d_target(device, "tmclient_depth24plus", w, h, DEPTH_FORMAT, usage)
}
