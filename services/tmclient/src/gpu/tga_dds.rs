//! Pure-Rust `.wyt` TGA v2.0 (8/16/24/32-bit & RLE + `0xFF000000` color-keying) and
//! `.wys` DirectDraw Surface (`DXT1`/`BC1` & `DXT3`/`BC2`) mip-chain parsers and CPU
//! block decompressors (`#![forbid(unsafe_code)]`).

use tmclient_assets::tex_container::{transcode_wys_to_dds, transcode_wyt_to_tga};

use crate::gpu::{BcCompression, DecodedMipLevel, DecodedRgbaImage, TextureDecodeError};

/// Parsed `.wys` DDS mipmap chain ready for either native `BC1`/`BC2` upload or CPU decode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedDdsChain {
    /// Compression format (`DXT1` -> [`BcCompression::Bc1`], `DXT3` -> [`BcCompression::Bc2`]).
    pub compression: BcCompression,
    /// Base level-0 width in texels.
    pub width: u32,
    /// Base level-0 height in texels.
    pub height: u32,
    /// Ordered mip levels (`mips[0]` is full resolution).
    pub mips: Vec<DecodedMipLevel>,
}

impl DecodedDdsChain {
    /// Decompresses mip level `mip_index` (`0` = base) into `Rgba8Unorm` pixels on the CPU.
    pub fn decompress_mip_rgba8(&self, mip_index: usize) -> Result<DecodedRgbaImage, TextureDecodeError> {
        let mip = self.mips.get(mip_index).ok_or(TextureDecodeError::InvalidDimensions)?;
        let rgba8 = decompress_bc_blocks(&mip.block_data, mip.width, mip.height, self.compression)?;
        Ok(DecodedRgbaImage {
            width: mip.width,
            height: mip.height,
            rgba8,
        })
    }
}

/// Transcodes a `.wyt` buffer to TGA v2.0 and decodes it to top-left `Rgba8Unorm`,
/// applying `color_key` (`0xAARRGGBB`, e.g. `0xFF00_0000`; `0` disables color-keying).
pub fn decode_wyt_to_rgba8(wyt: &[u8], color_key: u32) -> Result<DecodedRgbaImage, TextureDecodeError> {
    let (tga, _) = transcode_wyt_to_tga(wyt)?;
    decode_tga_to_rgba8(&tga, color_key)
}

/// Decodes a Truevision TGA v2.0 image (uncompressed or RLE 8-bit grayscale, 16-bit BGR555,
/// 24-bit BGR, and 32-bit BGRA, bottom-left or top-left origin) into top-left `Rgba8Unorm`.
pub fn decode_tga_to_rgba8(tga: &[u8], color_key: u32) -> Result<DecodedRgbaImage, TextureDecodeError> {
    if tga.len() < 18 {
        return Err(TextureDecodeError::Truncated("tga header < 18 bytes"));
    }
    let (id_len, cmap_type, image_type) = (usize::from(tga[0]), tga[1], tga[2]);
    let (cmap_len, cmap_bpp) = (usize::from(u16::from_le_bytes([tga[5], tga[6]])), usize::from(tga[7]));
    let width = u32::from(u16::from_le_bytes([tga[12], tga[13]]));
    let height = u32::from(u16::from_le_bytes([tga[14], tga[15]]));
    let (bpp, descriptor) = (tga[16], tga[17]);

    if width == 0 || height == 0 {
        return Err(TextureDecodeError::InvalidDimensions);
    }
    if !matches!((image_type, bpp), (2 | 10, 16 | 24 | 32) | (3 | 11, 8)) {
        return Err(TextureDecodeError::UnsupportedTgaFormat { image_type, bpp });
    }

    let cmap_bytes = if cmap_type != 0 {
        cmap_len.saturating_mul(cmap_bpp.div_ceil(8))
    } else {
        0
    };
    let data = tga
        .get(18_usize.saturating_add(id_len).saturating_add(cmap_bytes)..)
        .ok_or(TextureDecodeError::Truncated("tga id/colormap"))?;
    let pixel_count = (width as usize)
        .checked_mul(height as usize)
        .ok_or(TextureDecodeError::InvalidDimensions)?;
    let (bytes_per_px, attr_bits, is_rle) = (usize::from(bpp / 8), descriptor & 0x0F, matches!(image_type, 10 | 11));

    let mut raw_pixels = Vec::with_capacity(pixel_count * 4);
    if !is_rle {
        let needed = pixel_count
            .checked_mul(bytes_per_px)
            .ok_or(TextureDecodeError::InvalidDimensions)?;
        let src = data
            .get(..needed)
            .ok_or(TextureDecodeError::Truncated("tga uncompressed payload"))?;
        for px in src.chunks_exact(bytes_per_px) {
            raw_pixels.extend_from_slice(&unpack_tga_pixel(px, bpp, attr_bits, color_key));
        }
    } else {
        let (mut cursor, mut decoded) = (0_usize, 0_usize);
        while decoded < pixel_count {
            let &hdr = data
                .get(cursor)
                .ok_or(TextureDecodeError::Truncated("tga rle header"))?;
            cursor += 1;
            let run = (usize::from(hdr & 0x7F) + 1).min(pixel_count - decoded);
            if (hdr & 0x80) != 0 {
                let px = data
                    .get(cursor..cursor + bytes_per_px)
                    .ok_or(TextureDecodeError::Truncated("tga rle px"))?;
                cursor += bytes_per_px;
                let rgba = unpack_tga_pixel(px, bpp, attr_bits, color_key);
                for _ in 0..run {
                    raw_pixels.extend_from_slice(&rgba);
                }
            } else {
                let span = run * bytes_per_px;
                let slice = data
                    .get(cursor..cursor + span)
                    .ok_or(TextureDecodeError::Truncated("tga rle span"))?;
                cursor += span;
                for px in slice.chunks_exact(bytes_per_px) {
                    raw_pixels.extend_from_slice(&unpack_tga_pixel(px, bpp, attr_bits, color_key));
                }
            }
            decoded += run;
        }
    }

    let (top_origin, right_origin) = ((descriptor & 0x20) != 0, (descriptor & 0x10) != 0);
    let (h_usize, row_bytes) = (height as usize, (width as usize) * 4);
    let mut rgba8 = vec![0_u8; pixel_count * 4];
    for (dst_y, dst_row) in rgba8.chunks_exact_mut(row_bytes).enumerate() {
        let src_y = if top_origin { dst_y } else { h_usize - 1 - dst_y };
        let src_row = &raw_pixels[src_y * row_bytes..(src_y + 1) * row_bytes];
        if !right_origin {
            dst_row.copy_from_slice(src_row);
        } else {
            for (dst_px, src_px) in dst_row
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(src_row.as_chunks::<4>().0.iter().rev())
            {
                *dst_px = *src_px;
            }
        }
    }
    Ok(DecodedRgbaImage { width, height, rgba8 })
}

#[inline]
fn unpack_tga_pixel(px: &[u8], bpp: u8, attr_bits: u8, color_key: u32) -> [u8; 4] {
    let (r, g, b, mut a) = match bpp {
        8 => (px[0], px[0], px[0], 255),
        16 => {
            let w = u16::from_le_bytes([px[0], px[1]]);
            let (r5, g5, b5) = (
                u32::from((w >> 10) & 0x1F),
                u32::from((w >> 5) & 0x1F),
                u32::from(w & 0x1F),
            );
            let alpha = if attr_bits > 0 && (w & 0x8000) == 0 { 0 } else { 255 };
            (
                ((r5 * 255 + 15) / 31) as u8,
                ((g5 * 255 + 15) / 31) as u8,
                ((b5 * 255 + 15) / 31) as u8,
                alpha,
            )
        }
        24 => (px[2], px[1], px[0], 255),
        _ => (px[2], px[1], px[0], px[3]),
    };
    if color_key != 0 {
        let argb = (u32::from(a) << 24) | (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b);
        if argb == color_key {
            a = 0;
        }
    }
    [r, g, b, a]
}

/// Transcodes a `.wys` buffer to DDS and extracts up to `max_mips` (`>= 1`) `DXT1`/`DXT3` mip levels.
pub fn parse_wys_dds_chain(wys: &[u8], max_mips: u32) -> Result<DecodedDdsChain, TextureDecodeError> {
    let (dds, meta) = transcode_wys_to_dds(wys)?;
    if meta.width == 0 || meta.height == 0 {
        return Err(TextureDecodeError::InvalidDimensions);
    }
    let compression = match &meta.fourcc {
        b"DXT1" => BcCompression::Bc1,
        b"DXT3" => BcCompression::Bc2,
        other => return Err(TextureDecodeError::UnsupportedFourCc(*other)),
    };
    let payload = dds
        .get(128..)
        .ok_or(TextureDecodeError::Truncated("dds header < 128 bytes"))?;
    let (total_mips, bsize) = (
        meta.mip_map_count.max(1).min(max_mips.max(1)),
        compression.block_bytes(),
    );

    let (mut mips, mut off, mut mw, mut mh) = (
        Vec::with_capacity(total_mips as usize),
        0_usize,
        meta.width,
        meta.height,
    );
    for level in 0..total_mips {
        let byte_len = (mw as usize)
            .div_ceil(4)
            .saturating_mul((mh as usize).div_ceil(4))
            .saturating_mul(bsize);
        if let Some(slice) = payload.get(off..off + byte_len) {
            mips.push(DecodedMipLevel {
                width: mw,
                height: mh,
                block_data: slice.to_vec(),
            });
            off += byte_len;
        } else if level == 0 {
            return Err(TextureDecodeError::Truncated("dds base mip 0"));
        } else {
            break;
        }
        if mw == 1 && mh == 1 {
            break;
        }
        (mw, mh) = ((mw >> 1).max(1), (mh >> 1).max(1));
    }
    Ok(DecodedDdsChain {
        compression,
        width: meta.width,
        height: meta.height,
        mips,
    })
}

/// Pure-Rust `BC1` (`DXT1`) block decompressor producing top-left `Rgba8Unorm` pixels.
pub fn decompress_bc1_to_rgba8(blocks: &[u8], width: u32, height: u32) -> Result<Vec<u8>, TextureDecodeError> {
    decompress_bc_blocks(blocks, width, height, BcCompression::Bc1)
}

/// Pure-Rust `BC2` (`DXT3`) block decompressor producing top-left `Rgba8Unorm` pixels.
pub fn decompress_bc2_to_rgba8(blocks: &[u8], width: u32, height: u32) -> Result<Vec<u8>, TextureDecodeError> {
    decompress_bc_blocks(blocks, width, height, BcCompression::Bc2)
}

fn decompress_bc_blocks(
    blocks: &[u8],
    width: u32,
    height: u32,
    mode: BcCompression,
) -> Result<Vec<u8>, TextureDecodeError> {
    if width == 0 || height == 0 {
        return Err(TextureDecodeError::InvalidDimensions);
    }
    let (w, h) = (width as usize, height as usize);
    let (bw, bh, bsize) = (w.div_ceil(4), h.div_ceil(4), mode.block_bytes());
    let needed = bw
        .checked_mul(bh)
        .and_then(|n| n.checked_mul(bsize))
        .ok_or(TextureDecodeError::InvalidDimensions)?;
    let src = blocks
        .get(..needed)
        .ok_or(TextureDecodeError::Truncated("bc block stream"))?;
    let out_len = w
        .checked_mul(h)
        .and_then(|n| n.checked_mul(4))
        .ok_or(TextureDecodeError::InvalidDimensions)?;
    let mut out = vec![0_u8; out_len];

    for (block_idx, blk) in src.chunks_exact(bsize).enumerate() {
        let (bx, by) = (block_idx % bw, block_idx / bw);
        let (alpha_bits, cblk) = match mode {
            BcCompression::Bc1 => (u64::MAX, blk),
            BcCompression::Bc2 => (
                u64::from_le_bytes([blk[0], blk[1], blk[2], blk[3], blk[4], blk[5], blk[6], blk[7]]),
                &blk[8..16],
            ),
        };
        let (c0, c1) = (
            u16::from_le_bytes([cblk[0], cblk[1]]),
            u16::from_le_bytes([cblk[2], cblk[3]]),
        );
        let indices = u32::from_le_bytes([cblk[4], cblk[5], cblk[6], cblk[7]]);
        let palette = eval_bc_color_palette(c0, c1, mode == BcCompression::Bc1);

        for py in 0..4_usize {
            let y = by * 4 + py;
            if y >= h {
                continue;
            }
            for px in 0..4_usize {
                let x = bx * 4 + px;
                if x >= w {
                    continue;
                }
                let texel = py * 4 + px;
                let mut rgba = palette[((indices >> (2 * texel)) & 0x3) as usize];
                if mode == BcCompression::Bc2 {
                    let a4 = ((alpha_bits >> (4 * texel)) & 0xF) as u8;
                    rgba[3] = (a4 << 4) | a4;
                }
                let dst_off = (y * w + x) * 4;
                out[dst_off..dst_off + 4].copy_from_slice(&rgba);
            }
        }
    }
    Ok(out)
}

#[inline]
fn eval_bc_color_palette(c0: u16, c1: u16, allow_punchthrough: bool) -> [[u8; 4]; 4] {
    let unpack = |c: u16| -> [u8; 3] {
        let (r5, g6, b5) = (
            u32::from((c >> 11) & 0x1F),
            u32::from((c >> 5) & 0x3F),
            u32::from(c & 0x1F),
        );
        [
            ((r5 * 255 + 15) / 31) as u8,
            ((g6 * 255 + 31) / 63) as u8,
            ((b5 * 255 + 15) / 31) as u8,
        ]
    };
    let ([r0, g0, b0], [r1, g1, b1]) = (unpack(c0), unpack(c1));
    if !allow_punchthrough || c0 > c1 {
        let l3 = |a: u8, b: u8| ((2 * u16::from(a) + u16::from(b) + 1) / 3) as u8;
        let p2 = [l3(r0, r1), l3(g0, g1), l3(b0, b1), 255];
        let p3 = [l3(r1, r0), l3(g1, g0), l3(b1, b0), 255];
        [[r0, g0, b0, 255], [r1, g1, b1, 255], p2, p3]
    } else {
        let mid = |a: u8, b: u8| ((u16::from(a) + u16::from(b)) / 2) as u8;
        [
            [r0, g0, b0, 255],
            [r1, g1, b1, 255],
            [mid(r0, r1), mid(g0, g1), mid(b0, b1), 255],
            [0, 0, 0, 0],
        ]
    }
}
