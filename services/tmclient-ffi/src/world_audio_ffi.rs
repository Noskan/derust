//! Unified Wave 14 Frente 4 C ABI FFI entry module (`world_audio_ffi`): terrain tile visibility,
//! LOD corner clamping, minimap UV sub-rectangles, and `0..63` 3D ray-picking (`TMGround_Render.cpp`),
//! plus re-exports of [`world_structures_ffi`] and [`audio_ffi`] (every `.rs` file `<= 350` lines).

#[path = "audio_ffi.rs"]
pub mod audio_ffi;
#[path = "world_structures_ffi.rs"]
pub mod world_structures_ffi;

pub use audio_ffi::*;
pub use world_structures_ffi::*;

use core::mem::size_of;
use std::slice;

use tmclient_world::trn_codec::CHUNK_TILE_COUNT;
use tmclient_world::{
    FileTileInfo, GroundPickInput, TileVisWindowInput, clamp_pick_tile_window, compute_ground_quake_offset_y,
    compute_minimap_atlas_slot, compute_minimap_uv_window, compute_tile_lod_ticks, compute_tile_vis_window,
    intersect_tri_barycentric, lerp_voodoo_tile_color, pick_ground_ray_soa,
};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TmTileVisWindowC {
    pub cam_tile_x: i32,
    pub cam_tile_y: i32,
    pub min_x: i32,
    pub min_y: i32,
    pub max_x: i32,
    pub max_y: i32,
    pub quad_max_x: i32,
    pub quad_max_y: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TmMinimapRectC {
    pub start_x: i32,
    pub start_y: i32,
    pub width: i32,
    pub height: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TmGroundPickInputC {
    pub ray_orig: [f32; 3],
    pub ray_dir: [f32; 3],
    pub cam_focus_xz: [f32; 2],
    pub offset_xy: [f32; 2],
    pub vertical_angle: f32,
    pub sight_length: f32,
    pub auto_run: i32,
    pub prev_pick_pos: [f32; 3],
}

const _: () = {
    assert!(size_of::<TmTileVisWindowC>() == 32 && size_of::<TmMinimapRectC>() == 16);
    assert!(size_of::<TmGroundPickInputC>() == 64);
};

/// # Safety
/// `out_win` must point to a valid mutable [`TmTileVisWindowC`].
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_ground_vis_window(
    cam_x: f32,
    cam_z: f32,
    off_x: f32,
    off_y: f32,
    vert_angle: f32,
    horiz_angle: f32,
    sight_len: f32,
    dungeon: i32,
    scene_type: i32,
    out_win: *mut TmTileVisWindowC,
) -> i32 {
    let Some(dst) = (unsafe { out_win.as_mut() }) else {
        return 0;
    };
    let w = compute_tile_vis_window(&TileVisWindowInput {
        cam_pos_xz: [cam_x, cam_z],
        offset_xy: [off_x, off_y],
        vertical_angle: vert_angle,
        horizon_angle: horiz_angle,
        sight_length: sight_len,
        dungeon,
        scene_type,
    });
    *dst = TmTileVisWindowC {
        cam_tile_x: w.cam_tile_x,
        cam_tile_y: w.cam_tile_y,
        min_x: w.min_x as i32,
        min_y: w.min_y as i32,
        max_x: w.max_x as i32,
        max_y: w.max_y as i32,
        quad_max_x: w.quad_max_x as i32,
        quad_max_y: w.quad_max_y as i32,
    };
    1
}

/// # Safety
/// `out_ticks2` (`2` `i32`s) and `out_corners4` (`4` `i32`s) must be valid mutable pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_ground_lod_ticks(
    nx: i32,
    ny: i32,
    cam_tile_x: i32,
    cam_tile_y: i32,
    out_ticks2: *mut i32,
    out_corners4: *mut i32,
) -> i32 {
    if nx < 0 || ny < 0 || out_ticks2.is_null() || out_corners4.is_null() {
        return 0;
    }
    let Some((ticks, corners)) = compute_tile_lod_ticks(nx as usize, ny as usize, cam_tile_x, cam_tile_y) else {
        return 0;
    };
    let t_dst = unsafe { slice::from_raw_parts_mut(out_ticks2, 2) };
    let c_dst = unsafe { slice::from_raw_parts_mut(out_corners4, 4) };
    (t_dst[0], t_dst[1]) = (ticks[0] as i32, ticks[1] as i32);
    for (slot, &c) in c_dst.iter_mut().zip(&corners) {
        *slot = c as i32;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn tmclient_world_ground_quake_y(
    vx: f32,
    vz: f32,
    eff_x: f32,
    eff_y: f32,
    eff_h: f32,
    eff_start: u32,
    now: u32,
) -> f32 {
    compute_ground_quake_offset_y(vx, vz, [eff_x, eff_y], eff_h, eff_start, now)
}

#[unsafe(no_mangle)]
pub extern "C" fn tmclient_world_ground_voodoo_color(raw_argb: u32, lr: f32, lg: f32, lb: f32) -> u32 {
    lerp_voodoo_tile_color(raw_argb, [lr, lg, lb])
}

/// # Safety
/// `out_rect` must point to a valid mutable [`TmMinimapRectC`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_ground_minimap_rect(
    focus_x: f32,
    focus_y: f32,
    off_x: f32,
    off_y: f32,
    dyn_w: i32,
    dyn_h: i32,
    scale: f32,
    out_rect: *mut TmMinimapRectC,
) -> i32 {
    let Some(dst) = (unsafe { out_rect.as_mut() }) else {
        return 0;
    };
    let r = compute_minimap_uv_window([focus_x, focus_y], [off_x, off_y], [dyn_w, dyn_h], scale);
    *dst = TmMinimapRectC {
        start_x: r.start_x,
        start_y: r.start_y,
        width: r.width,
        height: r.height,
    };
    1
}

/// # Safety
/// `out_map_xy2` and `out_px_xy2` must each point to `2` mutable `i32`s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_ground_minimap_slot(
    chunk_x: i32,
    chunk_y: i32,
    nx: i32,
    ny: i32,
    out_map_xy2: *mut i32,
    out_px_xy2: *mut i32,
) -> i32 {
    if out_map_xy2.is_null() || out_px_xy2.is_null() || nx < 0 || ny < 0 {
        return 0;
    }
    let (mxy, pxy) = compute_minimap_atlas_slot([chunk_x, chunk_y], nx as usize, ny as usize);
    unsafe { slice::from_raw_parts_mut(out_map_xy2, 2) }.copy_from_slice(&mxy);
    unsafe { slice::from_raw_parts_mut(out_px_xy2, 2) }.copy_from_slice(&pxy);
    1
}

/// # Safety
/// `out_bounds4` must point to `4` mutable `i32`s (`[min_x, min_y, max_x, max_y]`, `max <= 63`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_ground_clamp_pick_window(
    cam_local_x: i32,
    cam_local_y: i32,
    out_bounds4: *mut i32,
) -> i32 {
    if out_bounds4.is_null() {
        return 0;
    }
    let b = clamp_pick_tile_window(cam_local_x, cam_local_y);
    let dst = unsafe { slice::from_raw_parts_mut(out_bounds4, 4) };
    for (slot, &v) in dst.iter_mut().zip(&b) {
        *slot = v as i32;
    }
    1
}

/// # Safety
/// `input`, `tiles_12b_4096` (`4096 * 12` bytes, optional null for 1m-only), `mask_128x128` (`16384` `i8`s),
/// and `out_hit_xyz3` (`3` `f32`s) must be valid pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_ground_pick_ray(
    input: *const TmGroundPickInputC,
    tiles_12b_4096: *const u8,
    mask_128x128: *const i8,
    out_hit_xyz3: *mut f32,
) -> i32 {
    let Some(inp) = (unsafe { input.as_ref() }) else {
        return 0;
    };
    if mask_128x128.is_null() || out_hit_xyz3.is_null() {
        return 0;
    }
    let mut mask = Box::new([[0_i8; 128]; 128]);
    let raw_m = unsafe { slice::from_raw_parts(mask_128x128, 128 * 128) };
    for (row, src) in mask.iter_mut().zip(raw_m.as_chunks::<128>().0) {
        *row = *src;
    }
    let mut heights = Box::new([0.0_f32; CHUNK_TILE_COUNT]);
    if !tiles_12b_4096.is_null() {
        let raw_t = unsafe { slice::from_raw_parts(tiles_12b_4096, CHUNK_TILE_COUNT * 12) };
        for (h_slot, rec) in heights.iter_mut().zip(raw_t.as_chunks::<12>().0) {
            *h_slot = f32::from(FileTileInfo::from_le_bytes(*rec).c_height) * 0.1;
        }
    }
    let (hit, ok) = pick_ground_ray_soa(
        &GroundPickInput {
            ray_orig: inp.ray_orig,
            ray_dir: inp.ray_dir,
            cam_focus_xz: inp.cam_focus_xz,
            offset_xy: inp.offset_xy,
            vertical_angle: inp.vertical_angle,
            sight_length: inp.sight_length,
            auto_run: inp.auto_run != 0,
            prev_pick_pos: inp.prev_pick_pos,
        },
        &heights,
        &mask,
    );
    unsafe { slice::from_raw_parts_mut(out_hit_xyz3, 3) }.copy_from_slice(&hit);
    i32::from(ok)
}

/// # Safety
/// Buffer pointers (`tiles_12b_4096`: `49152`B, `mask_128x128`: `16384`B, `ray_*`/`out_hit_xyz3`: `3` `f32`s,
/// `out_quad_verts12`: `12` `f32`s) must be valid.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_ground_pick_tile_2m(
    k: i32,
    j: i32,
    off_x: f32,
    off_y: f32,
    tiles_12b_4096: *const u8,
    mask_128x128: *const i8,
    ray_orig3: *const f32,
    ray_dir3: *const f32,
    out_quad_verts12: *mut f32,
    out_hit_xyz3: *mut f32,
) -> i32 {
    if !(0..63).contains(&k)
        || !(0..63).contains(&j)
        || tiles_12b_4096.is_null()
        || mask_128x128.is_null()
        || ray_orig3.is_null()
        || ray_dir3.is_null()
        || out_quad_verts12.is_null()
        || out_hit_xyz3.is_null()
    {
        return 0;
    }
    let (uk, uj) = (k as usize, j as usize);
    let raw_t = unsafe { slice::from_raw_parts(tiles_12b_4096, CHUNK_TILE_COUNT * 12) };
    let raw_m = unsafe { slice::from_raw_parts(mask_128x128, 128 * 128) };
    let th = |idx: usize| f32::from(raw_t[idx * 12] as i8) * 0.1;
    let (y00, y01) = (th(uk + (uj << 6)), th(uk + ((uj + 1) << 6)));
    let (y10, y11) = (th(uk + (uj << 6) + 1), th(uk + ((uj + 1) << 6) + 1));
    if ((f32::from(raw_m[(uj * 2) * 128 + (uk * 2)]) * 0.1) - ((y00 + y01 + y10 + y11) * 0.25)).abs() > 1.0 {
        return 0;
    }
    let (wx, wz) = ((k as f32) * 2.0 + off_x, (j as f32) * 2.0 + off_y);
    let v = [
        [wx, y00, wz],
        [wx, y01, wz + 2.0],
        [wx + 2.0, y10, wz],
        [wx + 2.0, y11, wz + 2.0],
    ];
    for (dst, src) in unsafe { slice::from_raw_parts_mut(out_quad_verts12, 12) }
        .as_chunks_mut::<3>()
        .0
        .iter_mut()
        .zip(&v)
    {
        *dst = *src;
    }
    let ro = unsafe { slice::from_raw_parts(ray_orig3, 3) };
    let rd = unsafe { slice::from_raw_parts(ray_dir3, 3) };
    let (orig, dir) = ([ro[0], ro[1], ro[2]], [rd[0], rd[1], rd[2]]);
    if let Some((u, fv, _)) = intersect_tri_barycentric(v[0], v[1], v[2], orig, dir) {
        unsafe { slice::from_raw_parts_mut(out_hit_xyz3, 3) }.copy_from_slice(&[
            v[0][0] + fv * 2.0,
            v[0][1],
            v[0][2] + u * 2.0,
        ]);
        return 1;
    }
    if let Some((u, fv, _)) = intersect_tri_barycentric(v[3], v[2], v[1], orig, dir) {
        unsafe { slice::from_raw_parts_mut(out_hit_xyz3, 3) }.copy_from_slice(&[
            v[3][0] - fv * 2.0,
            v[3][1],
            v[3][2] - u * 2.0,
        ]);
        return 2;
    }
    0
}
