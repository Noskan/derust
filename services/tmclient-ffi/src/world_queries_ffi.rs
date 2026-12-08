//! C ABI FFI hot-loop spatial queries (`GetHeight`, `GetMask`, `GetColor`, `GetTileType`, `Water`) for `TMGround`.

use std::slice;

use tmclient_world::{FileTileInfo, SeaRect, classify_tile_type, compute_normal_in_ground};

use crate::world_ffi::{TmGroundHandle, TmSeaSnapshotC};

/// Queries terrain height via 2D barycentric SoA interpolation (`TMGround::GetHeight`, Bug #4 fixed).
///
/// # Safety
/// `handle` must be null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ground_get_height(handle: *const TmGroundHandle, px: f32, py: f32) -> f32 {
    let Some(h) = (unsafe { handle.as_ref() }) else {
        return -10_000.0;
    };
    h.inner.get_height([px, py])
}

/// Queries sub-tile mask (`TMGround::GetMask`), reading directly from `mask128x128` so external C++ edits remain visible.
///
/// # Safety
/// `mask128x128` must point to `16,384` readable `i8` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ground_get_mask_raw(
    offset_x: f32,
    offset_y: f32,
    mask128x128: *const i8,
    px: f32,
    py: f32,
) -> i32 {
    if mask128x128.is_null() {
        return -10_000;
    }
    let mx = (px - offset_x) as i32;
    let my = (py - offset_y) as i32;
    if (0..128).contains(&mx) && (0..128).contains(&my) {
        let slice = unsafe { slice::from_raw_parts(mask128x128, 128 * 128) };
        i32::from(slice[(my as usize) * 128 + (mx as usize)])
    } else {
        -10_000
    }
}

/// Queries interpolated RGBA ground vertex color (`TMGround::GetColor`).
///
/// # Safety
/// `handle` must be valid and `out_rgba4` must point to 4 mutable `f32` values (`r, g, b, a`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ground_get_color(
    handle: *const TmGroundHandle,
    px: f32,
    py: f32,
    out_rgba4: *mut f32,
) {
    if out_rgba4.is_null() {
        return;
    }
    let out = unsafe { slice::from_raw_parts_mut(out_rgba4, 4) };
    let Some(h) = (unsafe { handle.as_ref() }) else {
        out.copy_from_slice(&[0.0, 0.0, 0.0, 1.0]);
        return;
    };
    let c = h.inner.get_color([px, py]);
    out[0] = c.r;
    out[1] = c.g;
    out[2] = c.b;
    out[3] = c.a;
}

/// Updates vertex diffuse color in both SoA planes and `tiles4096` (`TMGround::SetColor`).
///
/// # Safety
/// `handle` must be valid; `tiles4096` (if non-null) must reference `4096 * 12` mutable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ground_set_color(
    handle: *mut TmGroundHandle,
    tiles4096: *mut u8,
    px: f32,
    py: f32,
    dw_color: u32,
) {
    let Some(h) = (unsafe { handle.as_mut() }) else {
        return;
    };
    h.inner.set_color([px, py], dw_color);
    let nx = ((px - h.inner.offset[0]) as i32) / 2;
    let ny = ((py - h.inner.offset[1]) as i32) / 2;
    if !tiles4096.is_null() && (0..=63).contains(&nx) && (0..=63).contains(&ny) {
        let idx = (nx as usize) + ((ny as usize) << 6);
        let dst = unsafe { slice::from_raw_parts_mut(tiles4096, 4096 * 12) };
        dst[idx * 12 + 8..idx * 12 + 12].copy_from_slice(&dw_color.to_le_bytes());
    }
}

/// Classifies ground footstep tile type (`TMGround::GetTileType`, Bug #5 OOB + `&&` typo fixed!).
///
/// # Safety
/// `handle` must be valid; `vattr128x128` must point to `128 * 128` readable `i8` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ground_get_tile_type(
    handle: *const TmGroundHandle,
    vattr128x128: *const i8,
    px: f32,
    py: f32,
) -> i32 {
    let Some(h) = (unsafe { handle.as_ref() }) else {
        return 3;
    };
    let nx = (px - h.inner.offset[0]) as i32;
    let ny = (py - h.inner.offset[1]) as i32;
    if !(0..128).contains(&nx) || !(0..128).contains(&ny) {
        return 3;
    }
    let vattr_val = if !vattr128x128.is_null() {
        let v = unsafe { slice::from_raw_parts(vattr128x128, 128 * 128) };
        v[(ny as usize) * 128 + (nx as usize)]
    } else {
        0
    };
    let tx = (nx / 2) as usize;
    let ty = (ny / 2) as usize;
    classify_tile_type(h.inner.tile_indices[tx + (ty << 6)], vattr_val, false)
}

/// Computes `TMGround::GetNormalInGround(nx, ny)` safely (fixing Bug #4 `ny == 63` OOB read).
///
/// # Safety
/// `tiles4096` must point to `4096 * 12` readable bytes and `out_xyz3` to 3 mutable `f32`s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ground_get_normal_raw(tiles4096: *const u8, nx: i32, ny: i32, out_xyz3: *mut f32) {
    if out_xyz3.is_null() {
        return;
    }
    let out = unsafe { slice::from_raw_parts_mut(out_xyz3, 3) };
    if tiles4096.is_null() || !(1..63).contains(&nx) || !(1..63).contains(&ny) {
        out.copy_from_slice(&[0.0, 1.0, 0.0]);
        return;
    }
    let raw = unsafe { slice::from_raw_parts(tiles4096, 4096 * 12) };
    let mut tiles = [FileTileInfo::default(); 4096];
    for (i, t) in tiles.iter_mut().enumerate() {
        t.c_height = raw[i * 12] as i8;
    }
    let n = compute_normal_in_ground(&tiles, nx as usize, ny as usize);
    out.copy_from_slice(&n);
}

/// Evaluates `TMGround::IsInWater` and `TMGround::GetWaterHeight` over up to 10 `TmSeaSnapshotC` volumes.
///
/// # Safety
/// `seas10` must point to 10 readable [`TmSeaSnapshotC`] entries; `out_water_h` may be null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ground_water_query(
    seas10: *const TmSeaSnapshotC,
    px: f32,
    py: f32,
    terrain_h: f32,
    mode_is_in_water: bool,
    out_water_h: *mut f32,
) -> f32 {
    if seas10.is_null() {
        return if mode_is_in_water { 0.0 } else { -100.0 };
    }
    let raw = unsafe { slice::from_raw_parts(seas10, 10) };
    let mut rects = [None; 10];
    for (dst, s) in rects.iter_mut().zip(raw.iter()) {
        if s.present != 0 {
            *dst = Some(SeaRect {
                left: s.left,
                top: s.top,
                right: s.right,
                bottom: s.bottom,
                height: s.height,
                wave_delta: s.wave_delta,
            });
        }
    }
    if mode_is_in_water {
        match tmclient_world::is_in_water([px, py], terrain_h, &rects) {
            Some(wh) => {
                if !out_water_h.is_null() {
                    unsafe { *out_water_h = wh };
                }
                1.0
            }
            None => 0.0,
        }
    } else if let Some(wh) = tmclient_world::get_water_height([px, py], &rects) {
        if !out_water_h.is_null() {
            unsafe { *out_water_h = wh };
        }
        wh
    } else {
        -100.0
    }
}
