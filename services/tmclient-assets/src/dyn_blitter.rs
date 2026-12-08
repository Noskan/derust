//! Safe dynamic UI sub-rectangle blitter (`TextureManager::GenerateTexture`).
//!
//! Performs checked `2x` downsampling (`256x256` dynamic target) and `1:1` sub-rectangle
//! copies (`512x512` target) for both 32-bit (`u32`) and 16-bit (`u16`) locked surfaces,
//! clipping source and destination spans so out-of-range coordinates can never read or
//! write outside locked surface buffers.

/// Sub-rectangle blit geometry for `GenerateTexture`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DynamicBlitParams {
    /// Width of the source surface in pixels (`SrcDesc.Width`).
    pub src_surface_w: usize,
    /// Height of the source surface in pixels (`SrcDesc.Height`).
    pub src_surface_h: usize,
    /// Width of the dynamic destination texture (`256` or `512`).
    pub dst_surface_w: usize,
    /// Height of the dynamic destination texture (`256` or `512`).
    pub dst_surface_h: usize,
    /// Requested destination X offset (pre-halving when `dst_surface_w == 256`).
    pub dst_x: i32,
    /// Requested destination Y offset (pre-halving when `dst_surface_w == 256`).
    pub dst_y: i32,
    /// Requested source X offset in the source surface.
    pub src_x: i32,
    /// Requested source Y offset in the source surface.
    pub src_y: i32,
    /// Requested copy width (pre-halving when `dst_surface_w == 256`).
    pub width: i32,
    /// Requested copy height (pre-halving when `dst_surface_w == 256`).
    pub height: i32,
}

#[derive(Debug, Clone, Copy)]
struct ClippedBlit {
    downsample_2x: bool,
    dx: usize,
    dy: usize,
    sx: usize,
    sy: usize,
    w: usize,
    h: usize,
}

fn clip_blit(p: DynamicBlitParams) -> Option<ClippedBlit> {
    if p.src_surface_w == 0 || p.src_surface_h == 0 || p.dst_surface_w == 0 || p.dst_surface_h == 0 {
        return None;
    }
    let downsample_2x = p.dst_surface_w == 256;
    let (mut w, mut h, dx, dy) = if downsample_2x {
        (p.width / 2, p.height / 2, p.dst_x / 2, p.dst_y / 2)
    } else {
        (p.width, p.height, p.dst_x, p.dst_y)
    };
    if w <= 0 || h <= 0 || dx < 0 || dy < 0 || p.src_x < 0 || p.src_y < 0 {
        return None;
    }
    let (dx_u, dy_u, sx_u, sy_u) = (dx as usize, dy as usize, p.src_x as usize, p.src_y as usize);
    if dx_u >= p.dst_surface_w || dy_u >= p.dst_surface_h {
        return None;
    }
    if sx_u >= p.src_surface_w || sy_u >= p.src_surface_h {
        return None;
    }

    w = w.min(p.dst_surface_w as i32);
    h = h.min(p.dst_surface_h as i32);
    let mut w_u = (w as usize).min(p.dst_surface_w - dx_u);
    let mut h_u = (h as usize).min(p.dst_surface_h - dy_u);

    if downsample_2x {
        if 2 * sy_u >= p.src_surface_h {
            return None;
        }
        let max_sw = (p.src_surface_w - sx_u).div_ceil(2);
        let max_sh = (p.src_surface_h - 2 * sy_u).div_ceil(2);
        w_u = w_u.min(max_sw);
        h_u = h_u.min(max_sh);
        while w_u > 0 && sx_u + 2 * (w_u - 1) >= p.src_surface_w {
            w_u -= 1;
        }
        while h_u > 0 && 2 * (sy_u + h_u - 1) >= p.src_surface_h {
            h_u -= 1;
        }
    } else {
        w_u = w_u.min(p.src_surface_w - sx_u);
        h_u = h_u.min(p.src_surface_h - sy_u);
    }

    if w_u == 0 || h_u == 0 {
        return None;
    }
    Some(ClippedBlit {
        downsample_2x,
        dx: dx_u,
        dy: dy_u,
        sx: sx_u,
        sy: sy_u,
        w: w_u,
        h: h_u,
    })
}

/// Blits a 32-bit (`u32`) sub-rectangle from `src` (`src_pitch_elems` stride) into
/// `dst` (`dst_pitch_elems` stride), returning the number of destination pixels written.
///
/// # Examples
///
/// ```
/// use tmclient_assets::dyn_blitter::{DynamicBlitParams, blit_dynamic_subrect_32};
///
/// let src = vec![0xFF11_2233_u32; 512 * 512];
/// let mut dst = vec![0_u32; 256 * 256];
/// let written = blit_dynamic_subrect_32(
///     &src,
///     512,
///     &mut dst,
///     256,
///     DynamicBlitParams {
///         src_surface_w: 512,
///         src_surface_h: 512,
///         dst_surface_w: 256,
///         dst_surface_h: 256,
///         dst_x: 16,
///         dst_y: 16,
///         src_x: 0,
///         src_y: 0,
///         width: 64,
///         height: 64,
///     },
/// );
/// assert_eq!(written, 32 * 32);
/// assert_eq!(dst[256 * 8 + 8], 0xFF11_2233);
/// ```
pub fn blit_dynamic_subrect_32(
    src: &[u32],
    src_pitch_elems: usize,
    dst: &mut [u32],
    dst_pitch_elems: usize,
    params: DynamicBlitParams,
) -> usize {
    let Some(c) = clip_blit(params) else {
        return 0;
    };
    if src_pitch_elems < params.src_surface_w || dst_pitch_elems < params.dst_surface_w {
        return 0;
    }
    let mut written = 0;
    if c.downsample_2x {
        for row in 0..c.h {
            let s_row_base = 2 * src_pitch_elems * (row + c.sy) + c.sx;
            let d_row_base = dst_pitch_elems * (row + c.dy) + c.dx;
            let Some(d_slice) = dst.get_mut(d_row_base..d_row_base + c.w) else {
                break;
            };
            for (col, d_px) in d_slice.iter_mut().enumerate() {
                if let Some(&px) = src.get(s_row_base + 2 * col) {
                    *d_px = px;
                    written += 1;
                }
            }
        }
    } else {
        for row in 0..c.h {
            let s_row_base = src_pitch_elems * (row + c.sy) + c.sx;
            let d_row_base = dst_pitch_elems * (row + c.dy) + c.dx;
            if let (Some(s_slice), Some(d_slice)) = (
                src.get(s_row_base..s_row_base + c.w),
                dst.get_mut(d_row_base..d_row_base + c.w),
            ) {
                d_slice.copy_from_slice(s_slice);
                written += c.w;
            }
        }
    }
    written
}

/// Blits a 16-bit (`u16`) sub-rectangle from `src` into `dst` (matching 16-bit D3D9 modes).
pub fn blit_dynamic_subrect_16(
    src: &[u16],
    src_pitch_elems: usize,
    dst: &mut [u16],
    dst_pitch_elems: usize,
    params: DynamicBlitParams,
) -> usize {
    let Some(c) = clip_blit(params) else {
        return 0;
    };
    if src_pitch_elems < params.src_surface_w || dst_pitch_elems < params.dst_surface_w {
        return 0;
    }
    let mut written = 0;
    if c.downsample_2x {
        for row in 0..c.h {
            let s_row_base = 2 * src_pitch_elems * (row + c.sy) + c.sx;
            let d_row_base = dst_pitch_elems * (row + c.dy) + c.dx;
            let Some(d_slice) = dst.get_mut(d_row_base..d_row_base + c.w) else {
                break;
            };
            for (col, d_px) in d_slice.iter_mut().enumerate() {
                if let Some(&px) = src.get(s_row_base + 2 * col) {
                    *d_px = px;
                    written += 1;
                }
            }
        }
    } else {
        for row in 0..c.h {
            let s_row_base = src_pitch_elems * (row + c.sy) + c.sx;
            let d_row_base = dst_pitch_elems * (row + c.dy) + c.dx;
            if let (Some(s_slice), Some(d_slice)) = (
                src.get(s_row_base..s_row_base + c.w),
                dst.get_mut(d_row_base..d_row_base + c.w),
            ) {
                d_slice.copy_from_slice(s_slice);
                written += c.w;
            }
        }
    }
    written
}
