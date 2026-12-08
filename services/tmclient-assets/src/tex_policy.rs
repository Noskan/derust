//! Pure Direct3D9 `D3DFORMAT`, `ColorKey`, and MipMap policy state machine for UI,
//! Effect, Model, and Environment textures (`TextureManager.cpp`).
//!
//! Unifies 450+ lines of duplicated format/colorkey/mipmap branching across
//! `LoadUITexture`, `LoadEffectTexture`, `LoadModelTexture`, and `LoadEnvTexture`
//! into a single deterministic, side-effect-free function.

/// Numeric `D3DFORMAT` constants matching `d3d9types.h`.
pub mod d3d_fmt {
    /// `D3DFMT_UNKNOWN` (`0`) — let D3DX deduce format from file header.
    pub const UNKNOWN: u32 = 0;
    /// `D3DFMT_A8R8G8B8` (`21`) — 32-bit ARGB.
    pub const A8R8G8B8: u32 = 21;
    /// `D3DFMT_X8R8G8B8` (`22`) — 32-bit opaque RGB.
    pub const X8R8G8B8: u32 = 22;
    /// `D3DFMT_X1R5G5B5` (`24`) — 16-bit opaque 5-5-5.
    pub const X1R5G5B5: u32 = 24;
    /// `D3DFMT_A1R5G5B5` (`25`) — 16-bit 1-bit alpha.
    pub const A1R5G5B5: u32 = 25;
    /// `D3DFMT_A4R4G4B4` (`26`) — 16-bit 4-bit alpha.
    pub const A4R4G4B4: u32 = 26;
}

/// Asset category determining MipMap thresholds and `.wys` fallback formats.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextureCategory {
    /// `UI\UITextureListN.bin` (never mipmapped).
    Ui = 0,
    /// `Effect\EffectTextureList.bin` (mipmapped when `mip_level_setting >= 10`).
    Effect = 1,
    /// `mesh\MeshTextureList.bin` (tiered mipmapping at `30`, `40`, `50`).
    Model = 2,
    /// `Env\EnvTextureList3.bin` (mipmapped when `mip_level_setting >= 20`).
    Env = 3,
}

impl TextureCategory {
    /// Converts a raw category integer (`0..=3`) into [`TextureCategory`].
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Ui,
            1 => Self::Effect,
            2 => Self::Model,
            _ => Self::Env,
        }
    }
}

/// Device capability inputs governing texture format selection.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceTexCaps {
    /// Device default `m_eFormat` (`D3DFMT_X8R8G8B8 = 22` or `D3DFMT_R5G6B5 = 23`).
    pub default_d3d_format: u32,
    /// `true` when `m_bDXT1 == 1 && m_bDXT3 == 1 && D3DDevice::m_bDxt == 1`.
    pub supports_hw_dxt: bool,
    /// `true` when `m_bVoodoo == 1 || m_dwBitCount == 16`.
    pub force_16bit: bool,
    /// `D3DDevice::m_nMipMap` quality setting (`0..=60`).
    pub mip_map_setting: i32,
}

/// Resolved `D3DXCreateTextureFromFileInMemoryEx` parameters.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextureLoadPolicy {
    /// Target `D3DFORMAT` value passed to D3DX.
    pub d3d_format: u32,
    /// ColorKey ARGB value (`0xFF000000` for `.wyt`, `0` for `.wys`).
    pub color_key: u32,
    /// Requested mip levels (`1` or `4`).
    pub mip_levels: u32,
    /// D3DX filter flags (`1` = `D3DX_FILTER_NONE`, `5` = `D3DX_FILTER_BOX`).
    pub filter: u32,
}

/// Evaluates the exact Direct3D9 texture creation policy for a `.wyt` or `.wys` asset.
///
/// # Examples
///
/// ```
/// use tmclient_assets::tex_policy::{
///     DeviceTexCaps, TextureCategory, d3d_fmt, evaluate_texture_load_policy,
/// };
///
/// let caps = DeviceTexCaps {
///     default_d3d_format: d3d_fmt::X8R8G8B8,
///     supports_hw_dxt: true,
///     force_16bit: false,
///     mip_map_setting: 35,
/// };
/// let pol = evaluate_texture_load_policy(TextureCategory::Model, true, b'A', 120, caps);
/// assert_eq!(pol.d3d_format, d3d_fmt::UNKNOWN);
/// assert_eq!(pol.color_key, 0);
/// assert_eq!((pol.mip_levels, pol.filter), (4, 5));
/// ```
#[inline]
pub const fn evaluate_texture_load_policy(
    category: TextureCategory,
    is_wys: bool,
    alpha_tag: u8,
    tex_index: i32,
    caps: DeviceTexCaps,
) -> TextureLoadPolicy {
    let mut d3d_format = caps.default_d3d_format;
    let color_key = if !is_wys {
        if alpha_tag == b'A' {
            d3d_format = if caps.force_16bit {
                d3d_fmt::A4R4G4B4
            } else {
                d3d_fmt::UNKNOWN
            };
        } else if alpha_tag == b'a' {
            d3d_format = if caps.force_16bit {
                d3d_fmt::A1R5G5B5
            } else {
                d3d_fmt::UNKNOWN
            };
        }
        0xFF00_0000
    } else {
        if caps.supports_hw_dxt {
            d3d_format = d3d_fmt::UNKNOWN;
        } else {
            match category {
                TextureCategory::Ui => {
                    if alpha_tag == b'A' || alpha_tag == b'a' || alpha_tag == b'C' {
                        d3d_format = if caps.force_16bit {
                            d3d_fmt::A4R4G4B4
                        } else {
                            d3d_fmt::A8R8G8B8
                        };
                    } else if alpha_tag == b'N' {
                        d3d_format = if caps.force_16bit {
                            d3d_fmt::X1R5G5B5
                        } else {
                            d3d_fmt::X8R8G8B8
                        };
                    }
                }
                TextureCategory::Effect | TextureCategory::Model | TextureCategory::Env => {
                    if alpha_tag == b'A' || alpha_tag == b'C' {
                        d3d_format = if caps.force_16bit {
                            d3d_fmt::A4R4G4B4
                        } else {
                            d3d_fmt::A8R8G8B8
                        };
                    } else if alpha_tag == b'a' {
                        d3d_format = if caps.force_16bit {
                            d3d_fmt::A1R5G5B5
                        } else {
                            d3d_fmt::A8R8G8B8
                        };
                    } else if alpha_tag == b'N' {
                        d3d_format = if caps.force_16bit {
                            d3d_fmt::X1R5G5B5
                        } else {
                            d3d_fmt::X8R8G8B8
                        };
                    }
                }
            }
        }
        0
    };

    let use_mip = match category {
        TextureCategory::Ui => false,
        TextureCategory::Effect => caps.mip_map_setting >= 10,
        TextureCategory::Model => {
            if caps.mip_map_setting >= 50 {
                true
            } else if caps.mip_map_setting >= 40 {
                tex_index > 11
            } else if caps.mip_map_setting >= 30 {
                tex_index > 11 && tex_index < 400
            } else {
                false
            }
        }
        TextureCategory::Env => caps.mip_map_setting >= 20,
    };

    let (mip_levels, filter) = if use_mip { (4, 5) } else { (1, 1) };
    TextureLoadPolicy {
        d3d_format,
        color_key,
        mip_levels,
        filter,
    }
}
