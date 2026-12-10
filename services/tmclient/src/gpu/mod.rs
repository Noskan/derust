//! Safe `wgpu 30` graphics context, 2D screen-space pipeline (`ui_2d.wgsl`),
//! `.wyt` TGA v2.0 / `.wys` DDS (`BC1`/`BC2`) decoders, and LRU GPU texture cache.

use bytemuck::{Pod, Zeroable};
use tmclient_assets::tex_policy::TextureCategory;

pub mod context;
pub mod pipeline_2d;
pub mod readback;
pub mod textures;
pub mod tga_dds;

pub use context::{
    DEFAULT_GPU_BACKENDS, DEFAULT_HEADLESS_SIZE, DEPTH_FORMAT, GpuContext, GpuError, OFFSCREEN_COLOR_FORMAT,
};
pub use pipeline_2d::{Pipeline2D, UI_2D_WGSL, build_progress_fan_vertices};
pub use readback::encode_rgba8_to_png;
pub use textures::{GpuTextureCache, MINIMAP_DIM};
pub use tga_dds::{
    DecodedDdsChain, decode_tga_to_rgba8, decode_wyt_to_rgba8, decompress_bc1_to_rgba8, decompress_bc2_to_rgba8,
    parse_wys_dds_chain,
};

/// Fragment mode `0`: untextured solid vertex color (`RenderRectNoTex`, `RenderRectProgress2`).
pub const MODE_SOLID: u32 = 0;
/// Fragment mode `1`: single-texture modulated quad (`FVF 324`).
pub const MODE_SINGLE_TEX: u32 = 1;
/// Fragment mode `2`: dual-texture mask quad (`FVF 580`, fixing `RenderDevice_Rect.cpp:426`).
pub const MODE_DUAL_TEX_MASK: u32 = 2;
/// Fragment mode `3`: `R8Unorm` font coverage glyph (`alpha = color.a * tex0.r`).
pub const MODE_FONT_R8: u32 = 3;

const TAG_SHIFT: u32 = 28;
const INDEX_MASK: u32 = (1 << TAG_SHIFT) - 1;
const TAG_SPECIAL: u32 = 0;
const TAG_UI: u32 = 1;
const TAG_EFFECT: u32 = 2;
const TAG_MODEL: u32 = 3;
const TAG_ENV: u32 = 4;
const TAG_ITEM_ICON: u32 = 5;
const TAG_SKIN_VFS: u32 = 6;

/// 2D blend state matching legacy Direct3D9 `EF_DEFAULT` and `EF_BRIGHT` render blocks.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum BlendMode2D {
    /// Standard translucent alpha blending (`EF_DEFAULT`: `SrcAlpha`, `OneMinusSrcAlpha`).
    #[default]
    Alpha = 0,
    /// Additive bright blending (`EF_BRIGHT`: `SrcAlpha`, `One`).
    Additive = 1,
}

/// Block-compressed DDS surface codec present in `.wys` files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BcCompression {
    /// `DXT1` (`8` bytes per `4x4` block, `wgpu::TextureFormat::Bc1RgbaUnorm`).
    Bc1,
    /// `DXT3` (`16` bytes per `4x4` block, `wgpu::TextureFormat::Bc2RgbaUnorm`).
    Bc2,
}

impl BcCompression {
    /// Compressed byte size of a single `4x4` texel block.
    #[inline]
    pub const fn block_bytes(self) -> usize {
        match self {
            Self::Bc1 => 8,
            Self::Bc2 => 16,
        }
    }

    /// Corresponding native `wgpu` compressed texture format.
    #[inline]
    pub const fn wgpu_format(self) -> wgpu::TextureFormat {
        match self {
            Self::Bc1 => wgpu::TextureFormat::Bc1RgbaUnorm,
            Self::Bc2 => wgpu::TextureFormat::Bc2RgbaUnorm,
        }
    }
}

/// Decoded `Rgba8Unorm` top-left-origin image ready for `Queue::write_texture`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedRgbaImage {
    /// Image width in pixels (`>= 1`).
    pub width: u32,
    /// Image height in pixels (`>= 1`).
    pub height: u32,
    /// Tightly packed `[r, g, b, a]` bytes (`width * height * 4`).
    pub rgba8: Vec<u8>,
}

/// Single mipmap slice extracted from a `.wys` DDS stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedMipLevel {
    /// Logical mip width in texels (`>= 1`).
    pub width: u32,
    /// Logical mip height in texels (`>= 1`).
    pub height: u32,
    /// Raw `BC1` or `BC2` block bytes for this mip level.
    pub block_data: Vec<u8>,
}

/// Errors raised while transcoding or decoding `.wyt` TGA and `.wys` DDS textures.
#[derive(Debug, thiserror::Error)]
pub enum TextureDecodeError {
    /// Container transcode error from `tmclient-assets`.
    #[error("container transcode error: {0}")]
    Container(#[from] tmclient_assets::error::AssetError),
    /// Zero or overflowing image dimensions.
    #[error("invalid texture dimensions")]
    InvalidDimensions,
    /// Unsupported TGA image type or bits-per-pixel combination.
    #[error("unsupported TGA format (image_type={image_type}, bpp={bpp})")]
    UnsupportedTgaFormat {
        /// TGA header byte `2` (`2`, `3`, `10`, `11` supported).
        image_type: u8,
        /// TGA header byte `16` (`8`, `16`, `24`, `32` supported).
        bpp: u8,
    },
    /// Unsupported DDS FourCC code.
    #[error("unsupported DDS FourCC: {0:?}")]
    UnsupportedFourCc([u8; 4]),
    /// Truncated pixel or block stream.
    #[error("truncated texture stream ({0})")]
    Truncated(&'static str),
}

/// Resident texture metadata and optional `wgpu` resources stored per [`TextureHandle`].
pub struct CachedTextureEntry {
    /// Base level-0 width in pixels.
    pub width: u32,
    /// Base level-0 height in pixels.
    pub height: u32,
    /// Uploaded `wgpu` texture format (`Bc1RgbaUnorm`, `Bc2RgbaUnorm`, `Rgba8Unorm`, or `R8Unorm`).
    pub format: wgpu::TextureFormat,
    /// Uploaded mipmap count (`>= 1`).
    pub mip_level_count: u32,
    pub(crate) gpu: Option<(wgpu::Texture, wgpu::TextureView, wgpu::BindGroup)>,
}

impl CachedTextureEntry {
    /// Returns the `wgpu::TextureView` when backed by a live GPU device.
    #[inline]
    pub fn view(&self) -> Option<&wgpu::TextureView> {
        self.gpu.as_ref().map(|g| &g.1)
    }

    /// Pre-built single-texture `@group(1)` bind group when backed by a live GPU device.
    #[inline]
    pub fn single_bind_group(&self) -> Option<&wgpu::BindGroup> {
        self.gpu.as_ref().map(|g| &g.2)
    }
}

/// Unified 44-byte POD 2D screen-space vertex consumed by `ui_2d.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct UiVertex2D {
    /// Screen-space pixel position `[x, y]` (`+X` right, `+Y` down).
    pub pos: [f32; 2],
    /// Primary texture coordinates `[u, v]`.
    pub uv1: [f32; 2],
    /// Secondary mask texture coordinates `[u2, v2]` (used when `mode == MODE_DUAL_TEX_MASK`).
    pub uv2: [f32; 2],
    /// Normalized `[r, g, b, a]` modulation color in `0.0..=1.0`.
    pub color_rgba: [f32; 4],
    /// Shader shading selector (`MODE_SOLID`, `MODE_SINGLE_TEX`, `MODE_DUAL_TEX_MASK`, `MODE_FONT_R8`).
    pub mode: u32,
}

impl UiVertex2D {
    const ATTRIBS: [wgpu::VertexAttribute; 5] =
        wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x2, 3 => Float32x4, 4 => Uint32];

    /// `wgpu` vertex buffer layout descriptor (`stride = 44` bytes).
    pub const fn buffer_layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: core::mem::size_of::<Self>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &Self::ATTRIBS,
        }
    }
}

/// 16-byte uniform buffer storing viewport pixel dimensions for NDC projection.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct ScreenUniform2D {
    /// Physical viewport `[width, height]` in pixels.
    pub viewport_size: [f32; 2],
    /// Explicit 8-byte alignment padding to 16 bytes for WebGPU/GL uniform rules.
    pub _pad: [f32; 2],
}

/// Converts a Direct3D9 `0xAARRGGBB` packed `u32` color into normalized `[r, g, b, a]`.
#[inline]
pub fn argb_to_rgba_f32(argb: u32) -> [f32; 4] {
    let inv = 1.0 / 255.0;
    [
        ((argb >> 16) & 0xFF) as f32 * inv,
        ((argb >> 8) & 0xFF) as f32 * inv,
        (argb & 0xFF) as f32 * inv,
        ((argb >> 24) & 0xFF) as f32 * inv,
    ]
}

/// Compact sortable handle identifying a texture slot in [`GpuTextureCache`].
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct TextureHandle(pub u32);

impl TextureHandle {
    /// Untextured / `1x1` white fallback handle.
    pub const NONE: Self = Self(0);
    /// Shared `512x512` `R8Unorm` CP1252 glyph atlas handle.
    pub const FONT_ATLAS: Self = Self(1);
    /// Dynamic `512x512` `Rgba8Unorm` minimap composite texture handle.
    pub const DYNAMIC_MINIMAP: Self = Self(2);

    /// Constructs a handle for `index` inside `category` (`UI`, `Effect`, `Model`, `Env`).
    #[inline]
    pub const fn from_category(category: TextureCategory, index: u32) -> Self {
        let tag = match category {
            TextureCategory::Ui => TAG_UI,
            TextureCategory::Effect => TAG_EFFECT,
            TextureCategory::Model => TAG_MODEL,
            TextureCategory::Env => TAG_ENV,
        };
        Self((tag << TAG_SHIFT) | (index & INDEX_MASK))
    }

    /// Constructs a handle for a 1-based item icon sheet (`ItemIcon01..99.wyt`).
    #[inline]
    pub const fn item_icon_sheet(sheet: u32) -> Self {
        Self((TAG_ITEM_ICON << TAG_SHIFT) | (sheet & INDEX_MASK))
    }

    /// Constructs a handle for a stem-cached `.msh` skin/armor texture loaded directly from VFS.
    #[inline]
    pub const fn skin_vfs(seq: u32) -> Self {
        Self((TAG_SKIN_VFS << TAG_SHIFT) | (seq & INDEX_MASK))
    }

    /// Decodes `(TextureCategory, slot_index)` if this handle belongs to one of the 4 SoA tables.
    #[inline]
    pub const fn category_and_index(self) -> Option<(TextureCategory, usize)> {
        let idx = (self.0 & INDEX_MASK) as usize;
        match self.0 >> TAG_SHIFT {
            TAG_UI => Some((TextureCategory::Ui, idx)),
            TAG_EFFECT => Some((TextureCategory::Effect, idx)),
            TAG_MODEL => Some((TextureCategory::Model, idx)),
            TAG_ENV => Some((TextureCategory::Env, idx)),
            _ => None,
        }
    }

    /// Returns the 1-based item icon sheet index if this is an `ItemIcon` handle.
    #[inline]
    pub const fn item_icon_sheet_num(self) -> Option<u32> {
        if (self.0 >> TAG_SHIFT) == TAG_ITEM_ICON {
            Some(self.0 & INDEX_MASK)
        } else {
            None
        }
    }

    /// Returns `true` if this handle is [`Self::NONE`].
    #[inline]
    pub const fn is_none(self) -> bool {
        (self.0 >> TAG_SHIFT) == TAG_SPECIAL && (self.0 & INDEX_MASK) == 0
    }
}

pub(crate) fn create_2d_texture(
    device: &wgpu::Device,
    label: &str,
    width: u32,
    height: u32,
    mip_level_count: u32,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

pub(crate) fn create_2d_target(
    device: &wgpu::Device,
    label: &str,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = create_2d_texture(device, label, width, height, 1, format, usage);
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}

pub(crate) fn write_texture_mip(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    mip_level: u32,
    (width, height): (u32, u32),
    (bytes_per_row, rows_per_image): (u32, u32),
    data: &[u8],
) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(bytes_per_row),
            rows_per_image: Some(rows_per_image),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
}
