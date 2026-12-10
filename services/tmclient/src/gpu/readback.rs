//! Offscreen `Rgba8Unorm` GPU framebuffer readback and zero-dependency PNG encoder.

#![forbid(unsafe_code)]

use std::{sync::mpsc, time::Duration};

use crate::gpu::{DecodedRgbaImage, GpuContext, GpuError};

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
const DEFLATE_STORED_MAX: usize = 65_535;
const ADLER_MOD: u32 = 65_521;

impl GpuContext {
    /// Copies the headless `Rgba8Unorm` color attachment back to CPU memory (`width * height * 4`).
    ///
    /// Returns `Ok(None)` when running against a windowed surface without an offscreen color target.
    pub fn readback_offscreen_rgba8(&self) -> Result<Option<DecodedRgbaImage>, GpuError> {
        let Some(tex) = self.offscreen_color_texture() else {
            return Ok(None);
        };
        let (width, height) = self.dimensions();
        let unpadded_bpr = width.saturating_mul(4);
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bpr = unpadded_bpr.div_ceil(align).saturating_mul(align);
        let buf_size = u64::from(padded_bpr).saturating_mul(u64::from(height));

        let staging = self.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("tmclient_offscreen_readback"),
            size: buf_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut enc = self.device().create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("tmclient_readback_enc"),
        });
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let sub_idx = self.queue().submit(core::iter::once(enc.finish()));

        let slice = staging.slice(..);
        let (tx, rx) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        self.device()
            .poll(wgpu::PollType::Wait {
                submission_index: Some(sub_idx),
                timeout: Some(Duration::from_secs(15)),
            })
            .map_err(|e| GpuError::Readback(format!("device poll failed: {e}")))?;
        rx.recv()
            .map_err(|e| GpuError::Readback(format!("map_async channel closed: {e}")))?
            .map_err(|e| GpuError::Readback(format!("buffer map failed: {e}")))?;

        let mut rgba8 = Vec::with_capacity((unpadded_bpr as usize).saturating_mul(height as usize));
        {
            let mapped = slice
                .get_mapped_range()
                .map_err(|e| GpuError::Readback(format!("get_mapped_range failed: {e}")))?;
            let (stride, row_len) = (padded_bpr as usize, unpadded_bpr as usize);
            for row in 0..(height as usize) {
                let start = row * stride;
                rgba8.extend_from_slice(&mapped[start..start + row_len]);
            }
        }
        staging.unmap();
        Ok(Some(DecodedRgbaImage { width, height, rgba8 }))
    }
}

/// Encodes a top-left-origin `Rgba8` buffer (`width * height * 4` bytes) as a valid PNG image.
#[must_use]
pub fn encode_rgba8_to_png(width: u32, height: u32, rgba8: &[u8]) -> Vec<u8> {
    let row_bytes = (width as usize).saturating_mul(4);
    assert_eq!(
        rgba8.len(),
        row_bytes.saturating_mul(height as usize),
        "RGBA8 slice length must equal width * height * 4"
    );

    let mut raw_scanlines = Vec::with_capacity((row_bytes + 1).saturating_mul(height as usize));
    for row in rgba8.chunks_exact(row_bytes.max(1)) {
        raw_scanlines.push(0_u8);
        raw_scanlines.extend_from_slice(row);
    }

    let mut zlib = Vec::with_capacity(raw_scanlines.len() + (raw_scanlines.len() / DEFLATE_STORED_MAX + 2) * 5 + 6);
    zlib.extend_from_slice(&[0x78, 0x01]);
    let chunks: Vec<&[u8]> = if raw_scanlines.is_empty() {
        vec![&[]]
    } else {
        raw_scanlines.chunks(DEFLATE_STORED_MAX).collect()
    };
    for (idx, block) in chunks.iter().enumerate() {
        let is_final = u8::from(idx + 1 == chunks.len());
        let len = block.len() as u16;
        zlib.push(is_final);
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    zlib.extend_from_slice(&adler32(&raw_scanlines).to_be_bytes());

    let mut png = Vec::with_capacity(zlib.len() + 64);
    png.extend_from_slice(&PNG_SIGNATURE);

    let mut ihdr = [0_u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8..13].copy_from_slice(&[8, 6, 0, 0, 0]);
    push_png_chunk(&mut png, *b"IHDR", &ihdr);
    push_png_chunk(&mut png, *b"IDAT", &zlib);
    push_png_chunk(&mut png, *b"IEND", &[]);
    png
}

fn push_png_chunk(out: &mut Vec<u8>, tag: [u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(&tag);
    out.extend_from_slice(data);
    out.extend_from_slice(&crc32_ieee(&tag, data).to_be_bytes());
}

fn crc32_ieee(tag: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &b in tag.iter().chain(data.iter()) {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(bytes: &[u8]) -> u32 {
    let (mut s1, mut s2) = (1_u32, 0_u32);
    for chunk in bytes.chunks(5_552) {
        for &b in chunk {
            s1 += u32::from(b);
            s2 += s1;
        }
        s1 %= ADLER_MOD;
        s2 %= ADLER_MOD;
    }
    (s2 << 16) | s1
}
