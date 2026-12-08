//! C ABI FFI bridge (`tmclient_entities_*`) connecting `TMShade.cpp`, `TMButterFly.cpp`,
//! `TMFish.cpp`, `TMLeaf.cpp`, `TMFloat.cpp`, `TMDrop.cpp`, `TMDust.cpp`, `TMCannon.cpp`,
//! `TMBike.cpp`, and `TMFlail.cpp` to `#![forbid(unsafe_code)]` [`tmclient_entities`]
//! (**Wave 12 / Frente 2**).

use core::mem::size_of;
use std::slice;

pub use tmclient_entities::fauna_soa::{
    ButterflyStepInput as TmButterflyStepInput, ButterflyStepOutput as TmButterflyStepOutput,
    CannonStepInput as TmCannonStepInput, CannonStepOutput as TmCannonStepOutput, FishStepInput as TmFishStepInput,
    FishStepOutput as TmFishStepOutput,
};
use tmclient_entities::fauna_soa::{
    FaunaBatchSoA, build_shade_indices, compute_dust_burst_offset, compute_leaf_alpha, compute_shade_counts,
    compute_shade_fade_color, compute_shade_grid_origin, init_butterfly_amplitudes, project_shade_vertex_uv,
    resolve_shade_mask_height, step_bike_rail, step_butterfly, step_cannon_recoil, step_drop_heights, step_fish,
    step_flail_noop, step_float_buoyancy,
};

const _: () = {
    assert!(size_of::<TmButterflyStepInput>() == 40);
    assert!(size_of::<TmButterflyStepOutput>() == 16);
    assert!(size_of::<TmFishStepInput>() == 44);
    assert!(size_of::<TmFishStepOutput>() == 16);
    assert!(size_of::<TmCannonStepInput>() == 40);
    assert!(size_of::<TmCannonStepOutput>() == 32);
};

/// Computes exact `(clamped_grid, vertex_count, index_count)` for `TMShade` without `24x` over-allocation.
/// # Safety
/// Output pointers must reference writable `i32` slots.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_compute_shade_counts(
    grid_num: i32,
    out_grid: *mut i32,
    out_verts: *mut i32,
    out_indices: *mut i32,
) -> i32 {
    let (Some(og), Some(ov), Some(oi)) = (unsafe { out_grid.as_mut() }, unsafe { out_verts.as_mut() }, unsafe {
        out_indices.as_mut()
    }) else {
        return 0;
    };
    let (g, v, i) = compute_shade_counts(grid_num);
    (*og, *ov, *oi) = (g as i32, v as i32, i as i32);
    1
}
/// Fills `out_indices[..6*g*g]` with triangle-list vertex indices for a `g x g` `TMShade`.
/// # Safety
/// `out_indices` must reference `out_cap` writable `u16` elements when `out_cap > 0`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_build_shade_indices(
    grid_num: i32,
    out_indices: *mut u16,
    out_cap: usize,
) -> usize {
    if out_indices.is_null() || out_cap == 0 {
        return 0;
    }
    build_shade_indices(grid_num.max(2) as usize, unsafe {
        slice::from_raw_parts_mut(out_indices, out_cap)
    })
}

/// Computes nearest-2m tile grid origin `(nX, nY)` for `TMShade::SetPosition`.
/// # Safety
/// `out_nx` and `out_ny` must reference writable `i32` slots.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_compute_shade_grid_origin(
    pos_x: f32,
    pos_y: f32,
    grid_num: i32,
    out_nx: *mut i32,
    out_ny: *mut i32,
) -> i32 {
    let (Some(nx), Some(ny)) = (unsafe { out_nx.as_mut() }, unsafe { out_ny.as_mut() }) else {
        return 0;
    };
    (*nx, *ny) = compute_shade_grid_origin(pos_x, pos_y, grid_num);
    1
}

/// Projects rotated shadow `(tu, tv)` coordinates for vertex `(vx, vz)`.
/// # Safety
/// `out_tu` and `out_tv` must reference writable `f32` slots.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_project_shade_uv(
    pos_x: f32,
    pos_y: f32,
    vx: f32,
    vz: f32,
    grid_num: i32,
    angle_rad: f32,
    out_tu: *mut f32,
    out_tv: *mut f32,
) -> i32 {
    let (Some(tu), Some(tv)) = (unsafe { out_tu.as_mut() }, unsafe { out_tv.as_mut() }) else {
        return 0;
    };
    (*tu, *tv) = project_shade_vertex_uv(pos_x, pos_y, vx, vz, grid_num, angle_rad);
    1
}

/// Bounds-checked `128x128` terrain height-mask lookup (`TMShade::SetPosition`).
/// # Safety
/// `mask_128x128` must reference `mask_len` readable bytes; `out_height` a writable `i32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_resolve_shade_mask_height(
    mask_128x128: *const u8,
    mask_len: usize,
    mask_x: i32,
    mask_y: i32,
    out_height: *mut i32,
) -> i32 {
    let Some(dst) = (unsafe { out_height.as_mut() }) else {
        return 0;
    };
    if mask_128x128.is_null() || mask_len < 128 * 128 {
        return 0;
    }
    let mask = unsafe { slice::from_raw_parts(mask_128x128, mask_len) };
    resolve_shade_mask_height(mask, mask_x, mask_y).map_or(0, |h| {
        *dst = h;
        1
    })
}
/// Computes `TMShade::FrameMove` faded ARGB diffuse into `*out_diffuse`, returning `1` when expired.
/// # Safety
/// `out_diffuse` must reference a writable `u32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_compute_shade_fade_color(
    elapsed_ms: u32,
    lifetime_ms: u32,
    base_argb: u32,
    flags: u8,
    dungeon_mode: i32,
    out_diffuse: *mut u32,
) -> i32 {
    let Some(dst) = (unsafe { out_diffuse.as_mut() }) else {
        return 0;
    };
    let (expired, col) = compute_shade_fade_color(
        elapsed_ms,
        lifetime_ms,
        base_argb.to_be_bytes(),
        (flags & 1) != 0,
        (flags & 2) != 0,
        dungeon_mode,
        (flags & 4) != 0,
    );
    *dst = col;
    i32::from(expired)
}
/// Initializes `(circle_speed, particle_h, particle_v)` for `TMButterFly`, fixing uninitialized `m_fParticleV`.
/// # Safety
/// Output pointers must reference writable `f32` slots.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_init_butterfly_amplitudes(
    rand_0_99: i32,
    out_speed: *mut f32,
    out_part_h: *mut f32,
    out_part_v: *mut f32,
) -> i32 {
    let (Some(os), Some(oh), Some(ov)) = (unsafe { out_speed.as_mut() }, unsafe { out_part_h.as_mut() }, unsafe {
        out_part_v.as_mut()
    }) else {
        return 0;
    };
    (*os, *oh, *ov) = init_butterfly_amplitudes(rand_0_99);
    1
}
/// Steps one `TMButterFly::FrameMove` orbital trajectory.
/// # Safety
/// `input` and `out` must reference valid [`TmButterflyStepInput`] / [`TmButterflyStepOutput`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_step_butterfly(
    input: *const TmButterflyStepInput,
    out: *mut TmButterflyStepOutput,
) -> i32 {
    let (Some(inp), Some(dst)) = (unsafe { input.as_ref() }, unsafe { out.as_mut() }) else {
        return 0;
    };
    *dst = step_butterfly(inp);
    1
}
/// Steps `count` `TMButterFly` entities in a contiguous [`FaunaBatchSoA`].
/// # Safety
/// `inputs` and `outputs` must reference `count` readable/writable elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_step_butterflies_batch(
    inputs: *const TmButterflyStepInput,
    outputs: *mut TmButterflyStepOutput,
    count: usize,
    server_time_ms: u32,
) -> usize {
    if count == 0 || inputs.is_null() || outputs.is_null() {
        return 0;
    }
    let mut soa = FaunaBatchSoA::with_capacity(count);
    for item in unsafe { slice::from_raw_parts(inputs, count) } {
        soa.push_butterfly(item);
    }
    soa.step_butterflies(server_time_ms);
    unsafe { slice::from_raw_parts_mut(outputs, count) }.copy_from_slice(&soa.fly_outputs);
    count
}
/// Steps one `TMFish::FrameMove` swim trajectory.
/// # Safety
/// `input` and `out` must reference valid [`TmFishStepInput`] / [`TmFishStepOutput`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_step_fish(input: *const TmFishStepInput, out: *mut TmFishStepOutput) -> i32 {
    let (Some(inp), Some(dst)) = (unsafe { input.as_ref() }, unsafe { out.as_mut() }) else {
        return 0;
    };
    *dst = step_fish(inp);
    1
}
/// Steps `count` `TMFish` entities in a contiguous [`FaunaBatchSoA`].
/// # Safety
/// `inputs` and `outputs` must reference `count` readable/writable elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_step_fishes_batch(
    inputs: *const TmFishStepInput,
    outputs: *mut TmFishStepOutput,
    count: usize,
    server_time_ms: u32,
) -> usize {
    if count == 0 || inputs.is_null() || outputs.is_null() {
        return 0;
    }
    let mut soa = FaunaBatchSoA::with_capacity(count);
    for item in unsafe { slice::from_raw_parts(inputs, count) } {
        soa.push_fish(item);
    }
    soa.step_fishes(server_time_ms);
    unsafe { slice::from_raw_parts_mut(outputs, count) }.copy_from_slice(&soa.fish_outputs);
    count
}
/// Evaluates `TMLeaf::Render` cull (`0`) vs alpha fade (`1` and writes `*out_alpha`).
/// # Safety
/// `out_alpha` must reference a writable `f32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_compute_leaf_alpha(dist_sq: f32, out_alpha: *mut f32) -> i32 {
    let Some(dst) = (unsafe { out_alpha.as_mut() }) else {
        return 0;
    };
    compute_leaf_alpha(dist_sq).map_or(0, |a| {
        *dst = a;
        1
    })
}
/// Evaluates `TMFloat::FrameMove` water surface height and ripple Y.
/// # Safety
/// `out_height` and `out_ripple_y` must reference writable `f32` slots.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_step_float_buoyancy(
    obj_type: u32,
    water_height: f32,
    current_height: f32,
    out_height: *mut f32,
    out_ripple_y: *mut f32,
) -> i32 {
    let (Some(h), Some(ry)) = (unsafe { out_height.as_mut() }, unsafe { out_ripple_y.as_mut() }) else {
        return 0;
    };
    (*h, *ry) = step_float_buoyancy(obj_type, water_height, current_height);
    1
}
/// Steps 10 `TMDrop` droplet Y heights in place and returns the 10-bit splash mask.
/// # Safety
/// `heights_10` and `speeds_10` must reference `10` mutable/readable `f32` elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_step_drop_heights(
    heights_10: *mut f32,
    speeds_10: *const f32,
    elapsed_ms: u32,
) -> u16 {
    if heights_10.is_null() || speeds_10.is_null() {
        return 0;
    }
    let h_slice = unsafe { slice::from_raw_parts_mut(heights_10, 10) };
    let (mut h_arr, mut s_arr) = ([0.0_f32; 10], [0.0_f32; 10]);
    h_arr.copy_from_slice(h_slice);
    s_arr.copy_from_slice(unsafe { slice::from_raw_parts(speeds_10, 10) });
    let mask = step_drop_heights(&mut h_arr, &s_arr, elapsed_ms);
    h_slice.copy_from_slice(&h_arr);
    mask
}
/// Returns `TMDust` emission interval (`2500` or `10000` ms) and writes `(dx, dy)` when non-null.
/// # Safety
/// `out_dx` and `out_dy` may be null or writable `f32` pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_compute_dust_burst_offset(
    dust_type: i32,
    index: i32,
    rand_val: i32,
    out_dx: *mut f32,
    out_dy: *mut f32,
) -> u32 {
    let (term, [dx, dy]) = compute_dust_burst_offset(dust_type, index, rand_val);
    if let Some(x) = unsafe { out_dx.as_mut() } {
        *x = dx;
    }
    if let Some(y) = unsafe { out_dy.as_mut() } {
        *y = dy;
    }
    term
}
/// Steps `TMCannon::FrameMove` 500 ms barrel recoil and siege auto-fire trigger.
/// # Safety
/// `input` and `out` must reference valid [`TmCannonStepInput`] / [`TmCannonStepOutput`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_step_cannon_recoil(
    input: *const TmCannonStepInput,
    out: *mut TmCannonStepOutput,
) -> i32 {
    let (Some(inp), Some(dst)) = (unsafe { input.as_ref() }, unsafe { out.as_mut() }) else {
        return 0;
    };
    *dst = step_cannon_recoil(inp);
    1
}
/// Steps `TMBike::FrameMove` sinusoidal rail oscillation into `out_xy[0..2]`, returning `1` on sound trigger.
/// # Safety
/// `out_xy` must reference `2` writable `f32` elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_step_bike_rail(
    server_time_ms: u32,
    angle_rad: f32,
    start_x: f32,
    start_y: f32,
    cur_x: f32,
    cur_y: f32,
    out_xy: *mut f32,
) -> i32 {
    if out_xy.is_null() {
        return 0;
    }
    let (pos, play_snd) = step_bike_rail(server_time_ms, angle_rad, [start_x, start_y], [cur_x, cur_y]);
    unsafe { slice::from_raw_parts_mut(out_xy, 2) }.copy_from_slice(&pos);
    i32::from(play_snd)
}
/// Deterministic `TMFlail::FrameMove` step (`-> 1`).
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_entities_step_flail_noop(server_time_ms: u32) -> i32 {
    step_flail_noop(server_time_ms)
}
