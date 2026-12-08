//! Safe container transcoders for WYD `.wyt` (TGA v2.0 wrapper) and `.wys`
//! (obfuscated DirectDraw Surface / DDS wrapper) texture files.
//!
//! ## Latent Bugs Eliminated
//! - **1-byte heap buffer overflow on `.wyt`** (`TextureManager.cpp:693,900`): legacy
//!   `LoadEffectTexture` and `LoadModelTexture` allocated `nLength + 18` bytes (`PlusLength = 18`)
//!   then executed `memcpy(&pBuffer[nLength], m_szTGAHeader, sizeof(m_szTGAHeader))` (`19` bytes).
//! - **Negative length & out-of-bounds offset 84 DDS write** (`TextureManager.cpp:312-351`):
//!   truncated `.wyt` (`<= 22` bytes) or `.wys` (`< 89` bytes) caused negative allocations or
//!   out-of-bounds writes at `pBuffer[84..88]`.

use crate::error::AssetError;

/// Exact 18-byte Truevision TGA v2.0 footer (`"TRUEVISION-XFILE.\0"`).
pub const TGA_V2_FOOTER: [u8; 18] = *b"TRUEVISION-XFILE.\0";
/// Minimum `.wyt` file size: 4-byte WYD prefix (`WT10`) + 18-byte TGA header.
pub const MIN_WYT_BYTES: usize = 22;
/// Minimum `.wys` file size: 1-byte strip + 128-byte DDS magic/header (`88` minimum for FourCC).
pub const MIN_WYS_BYTES: usize = 129;

/// Parsed metadata from a transcoded TGA image header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TgaImageMeta {
    /// TGA image type byte (`2` = uncompressed true-color, `10` = RLE true-color).
    pub image_type: u8,
    /// Pixel width from bytes `12..14`.
    pub width: u16,
    /// Pixel height from bytes `14..16`.
    pub height: u16,
    /// Bits per pixel (`16`, `24`, `32`) from byte `16`.
    pub bits_per_pixel: u8,
    /// Total transcoded TGA byte size (including 18-byte v2.0 footer).
    pub transcoded_len: usize,
}

/// Parsed metadata from a transcoded DirectDraw Surface (DDS) header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DdsImageMeta {
    /// Pixel width from DDS header offset `16..20`.
    pub width: u32,
    /// Pixel height from DDS header offset `12..16`.
    pub height: u32,
    /// MipMap count field from DDS header offset `28..32`.
    pub mip_map_count: u32,
    /// Restored 4-byte FourCC (`*b"DXT1"` or `*b"DXT3"`).
    pub fourcc: [u8; 4],
    /// Total transcoded DDS byte size.
    pub transcoded_len: usize,
}

/// Transcodes a `.wyt` buffer into a standard TGA v2.0 buffer inside `out`,
/// stripping the 4-byte `WT10` prefix and appending the exact **18-byte** TGA footer.
///
/// # Examples
///
/// ```
/// use tmclient_assets::tex_container::{TGA_V2_FOOTER, transcode_wyt_into};
///
/// let mut wyt = vec![0_u8; 26];
/// wyt[..4].copy_from_slice(b"WT10");
/// wyt[4 + 2] = 2; // uncompressed true-color TGA
/// wyt[4 + 12..4 + 14].copy_from_slice(&64_u16.to_le_bytes());
/// wyt[4 + 14..4 + 16].copy_from_slice(&32_u16.to_le_bytes());
/// wyt[4 + 16] = 32;
///
/// let mut out = Vec::new();
/// let meta = transcode_wyt_into(&wyt, &mut out).unwrap();
/// assert_eq!((meta.width, meta.height, meta.bits_per_pixel), (64, 32, 32));
/// assert_eq!(&out[out.len() - 18..], &TGA_V2_FOOTER);
/// ```
pub fn transcode_wyt_into(wyt: &[u8], out: &mut Vec<u8>) -> Result<TgaImageMeta, AssetError> {
    if wyt.len() < MIN_WYT_BYTES {
        return Err(AssetError::Truncated {
            context: "wyt TGA container",
            needed: MIN_WYT_BYTES,
            available: wyt.len(),
        });
    }
    let payload = &wyt[4..];
    let total = payload.len() + TGA_V2_FOOTER.len();
    out.clear();
    out.reserve(total);
    out.extend_from_slice(payload);
    out.extend_from_slice(&TGA_V2_FOOTER);

    let width = u16::from_le_bytes([out[12], out[13]]);
    let height = u16::from_le_bytes([out[14], out[15]]);
    Ok(TgaImageMeta {
        image_type: out[2],
        width,
        height,
        bits_per_pixel: out[16],
        transcoded_len: out.len(),
    })
}

/// Convenience allocating wrapper around [`transcode_wyt_into`].
pub fn transcode_wyt_to_tga(wyt: &[u8]) -> Result<(Vec<u8>, TgaImageMeta), AssetError> {
    let mut out = Vec::new();
    let meta = transcode_wyt_into(wyt, &mut out)?;
    Ok((out, meta))
}

/// Transcodes a `.wys` buffer into a valid DirectDraw Surface (DDS) stream inside `out`,
/// stripping byte `0`, restoring `"DDS "` magic, and patching `DDS_PIXELFORMAT::dwFourCC`
/// at offset `84..88` (`'2' -> "DXT1"`, otherwise `"DXT3"`).
pub fn transcode_wys_into(wys: &[u8], out: &mut Vec<u8>) -> Result<DdsImageMeta, AssetError> {
    if wys.len() < MIN_WYS_BYTES {
        return Err(AssetError::Truncated {
            context: "wys DDS container",
            needed: MIN_WYS_BYTES,
            available: wys.len(),
        });
    }
    let payload = &wys[1..];
    out.clear();
    out.reserve(payload.len());
    out.extend_from_slice(payload);
    out[0] = b'D';
    out[1] = b'D';
    out[2] = b'S';

    let fourcc = if out[84] == b'2' { *b"DXT1" } else { *b"DXT3" };
    out[84..88].copy_from_slice(&fourcc);

    let hdr_size = u32::from_le_bytes([out[4], out[5], out[6], out[7]]);
    if hdr_size != 124 {
        return Err(AssetError::InvalidHeader {
            reason: "wys DDS_HEADER dwSize != 124",
        });
    }
    let height = u32::from_le_bytes([out[12], out[13], out[14], out[15]]);
    let width = u32::from_le_bytes([out[16], out[17], out[18], out[19]]);
    let mip_map_count = u32::from_le_bytes([out[28], out[29], out[30], out[31]]);

    Ok(DdsImageMeta {
        width,
        height,
        mip_map_count,
        fourcc,
        transcoded_len: out.len(),
    })
}

/// Convenience allocating wrapper around [`transcode_wys_into`].
pub fn transcode_wys_to_dds(wys: &[u8]) -> Result<(Vec<u8>, DdsImageMeta), AssetError> {
    let mut out = Vec::new();
    let meta = transcode_wys_into(wys, &mut out)?;
    Ok((out, meta))
}
