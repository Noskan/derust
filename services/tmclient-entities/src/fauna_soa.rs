//! `#![forbid(unsafe_code)]` ambient fauna & terrain-shadow kernels for `TMShade`,
//! `TMButterFly`, `TMFish`, `TMLeaf`, `TMFloat`, `TMDrop`, `TMDust`, `TMCannon`,
//! `TMBike`, and `TMFlail`.
//!
//! ## Latent C++ Bugs Eliminated
//!
//! - **`TMShade` `24x` / `2x` heap over-allocation & partial-failure UAF/Double-Free**
//!   (`TMShade.cpp:19-39`).
//! - **`TMShade` 2D mask `m_pMaskData[128][128]` OOB read** (`TMShade.cpp:127-142`).
//! - **`TMButterFly` duplicate `m_fParticleH` write leaving `m_fParticleV` uninitialized**
//!   (`TMButterFly.cpp:51-52`).

use core::f32::consts::PI;

pub use crate::fauna_batch::{FaunaBatchSoA, ShadeProjSummary};
pub use crate::fauna_kinematics::{
    ButterflyStepInput, ButterflyStepOutput, CannonStepInput, CannonStepOutput, FishStepInput, FishStepOutput,
    init_butterfly_amplitudes, step_butterfly, step_cannon_recoil, step_fish,
};

/// Maximum safe `TMShade` grid resolution (`(64 + 1)^2 = 4225 <= u16::MAX`).
pub const MAX_SHADE_GRID: i32 = 64;

/// Terrain height-mask side dimension (`128 x 128` bytes in `TMGround::m_pMaskData`).
pub const GROUND_MASK_SIDE: i32 = 128;

/// Computes exact `(clamped_grid, vertex_count, index_count)` for `TMShade`, eliminating
/// the `24x` `sizeof(RDLVERTEX)` and `2x` `sizeof(u16)` heap over-allocations.
///
/// # Examples
///
/// ```
/// use tmclient_entities::fauna_soa::compute_shade_counts;
/// assert_eq!(compute_shade_counts(1), (2, 9, 24));
/// assert_eq!(compute_shade_counts(3), (3, 16, 54));
/// ```
#[must_use]
pub fn compute_shade_counts(grid_num: i32) -> (usize, usize, usize) {
    let g = grid_num.clamp(2, MAX_SHADE_GRID) as usize;
    let verts = (g + 1) * (g + 1);
    let indices = 6 * g * g;
    (g, verts, indices)
}

/// Populates the triangle-list index buffer (`6 * g * g` `u16` elements) for a `g x g` `TMShade`.
pub fn build_shade_indices(grid_num: usize, out_indices: &mut [u16]) -> usize {
    let g = grid_num.clamp(2, MAX_SHADE_GRID as usize);
    let needed = 6 * g * g;
    if out_indices.len() < needed {
        return 0;
    }
    let stride = g + 1;
    for (cell_idx, tri_pair) in out_indices[..needed].as_chunks_mut::<6>().0.iter_mut().enumerate() {
        let ny = cell_idx / g;
        let nx = cell_idx % g;
        let r0 = (nx + ny * stride) as u16;
        let r1 = (nx + (ny + 1) * stride) as u16;
        *tri_pair = [r0, r1, r0 + 1, r1, r1 + 1, r0 + 1];
    }
    needed
}

/// Computes nearest-2m tile grid origin `(nX, nY)` for `TMShade::SetPosition` (`lines 89-99`).
#[must_use]
pub fn compute_shade_grid_origin(pos_x: f32, pos_y: f32, grid_num: i32) -> (i32, i32) {
    let half = grid_num.clamp(2, MAX_SHADE_GRID) / 2;
    let snap = |coord: f32| -> i32 {
        let mut n = (coord / 2.0) as i32 - half;
        if coord < 0.0 && (((n + 1) as f32) * 2.0 - coord) > (coord - (n as f32) * 2.0) {
            n -= 1;
        } else if coord > 0.0 && (coord - ((n + 1) as f32) * 2.0) > (((n + 2) as f32) * 2.0 - coord) {
            n += 1;
        }
        n
    };
    (snap(pos_x), snap(pos_y))
}

/// Projects rotated shadow `(tu, tv)` UVs for vertex `(vx, vz)` around `(pos_x, pos_y)`.
#[must_use]
pub fn project_shade_vertex_uv(pos_x: f32, pos_y: f32, vx: f32, vz: f32, grid_num: i32, angle_rad: f32) -> (f32, f32) {
    let denom = (grid_num.clamp(2, MAX_SHADE_GRID) as f32) * 2.0;
    let fu = (pos_x - vx) / denom;
    let fv = -(pos_y - vz) / denom;
    let (sin_a, cos_a) = angle_rad.sin_cos();
    ((-cos_a * fu - sin_a * fv) - 0.5, (sin_a * fu - cos_a * fv) - 0.5)
}

/// Reads `m_pMaskData[128][128]` with strict bounds guards on both center and `+-1` neighbors,
/// fixing the 2D out-of-bounds read in `TMShade.cpp:127-142`.
///
/// # Examples
///
/// ```
/// use tmclient_entities::fauna_soa::resolve_shade_mask_height;
/// let mask = vec![15_u8; 128 * 128];
/// assert_eq!(resolve_shade_mask_height(&mask, -1, 10), None);
/// assert_eq!(resolve_shade_mask_height(&mask, 0, 0), Some(15));
/// assert_eq!(resolve_shade_mask_height(&mask, 128, 0), None);
/// ```
#[must_use]
pub fn resolve_shade_mask_height(mask_flat_128x128: &[u8], mask_x: i32, mask_y: i32) -> Option<i32> {
    let side = GROUND_MASK_SIDE as usize;
    if mask_flat_128x128.len() < side * side
        || !(0..GROUND_MASK_SIDE).contains(&mask_x)
        || !(0..GROUND_MASK_SIDE).contains(&mask_y)
    {
        return None;
    }
    let at = |x: i32, y: i32| -> i32 { i32::from(mask_flat_128x128[(y as usize) * side + (x as usize)]) };
    let mut h = at(mask_x, mask_y);
    if h >= 11 {
        for (nx, ny) in [
            (mask_x, mask_y + 1),
            (mask_x, mask_y - 1),
            (mask_x + 1, mask_y),
            (mask_x - 1, mask_y),
        ] {
            if (0..GROUND_MASK_SIDE).contains(&nx) && (0..GROUND_MASK_SIDE).contains(&ny) {
                let nh = at(nx, ny);
                if nh < 10 {
                    h = nh;
                    break;
                }
            }
        }
    }
    Some(h)
}

/// Evaluates `TMShade::FrameMove` lifetime expiration and faded ARGB vertex diffuse color.
#[must_use]
pub fn compute_shade_fade_color(
    elapsed_ms: u32,
    lifetime_ms: u32,
    argb: [u8; 4],
    fade_in_sin: bool,
    alpha_only_fade: bool,
    dungeon_mode: i32,
    default_alpha_type: bool,
) -> (bool, u32) {
    if lifetime_ms == 0 {
        let col = if default_alpha_type {
            if dungeon_mode == 3 { 0xA0A0_A0A0 } else { 0xFFFF_FFFF }
        } else {
            u32::from(argb[3]) | (u32::from(argb[2]) << 8) | (u32::from(argb[1]) << 16) | (u32::from(argb[0]) << 24)
        };
        return (false, col);
    }
    let expired = elapsed_ms > lifetime_ms;
    let progress = (elapsed_ms as f32) / (lifetime_ms as f32);
    let alpha = if fade_in_sin {
        (progress * PI).sin().abs()
    } else {
        ((progress * PI) * 0.5).cos().abs()
    };
    let da = ((f32::from(argb[0]) * alpha) as u32).min(255);
    let diffuse = if alpha_only_fade {
        u32::from(argb[3]) | (u32::from(argb[2]) << 8) | (u32::from(argb[1]) << 16) | (da << 24)
    } else {
        let dr = ((f32::from(argb[1]) * alpha) as u32).min(255);
        let dg = ((f32::from(argb[2]) * alpha) as u32).min(255);
        let db = ((f32::from(argb[3]) * alpha) as u32).min(255);
        db | (dg << 8) | (dr << 16) | (da << 24)
    };
    (expired, diffuse)
}

/// Evaluates `TMLeaf::Render` distance-squared cull (`> 900.0`) and `20..28m` alpha fade.
#[must_use]
pub fn compute_leaf_alpha(dist_sq: f32) -> Option<f32> {
    if !dist_sq.is_finite() || dist_sq > 900.0 {
        None
    } else if dist_sq <= 400.0 {
        Some(1.0)
    } else {
        Some((1.0 - (dist_sq - 400.0) / 384.0).clamp(0.0, 1.0))
    }
}

/// Evaluates `TMFloat::FrameMove` water surface buoyancy (`+0.30` / `+0.36`) and ripple Y (`-0.10`).
#[must_use]
pub fn step_float_buoyancy(obj_type: u32, water_height: f32, current_height: f32) -> (f32, f32) {
    let h = if water_height > -100.0 {
        if obj_type == 3 {
            water_height + 0.3
        } else if obj_type == 5 {
            water_height + 0.36
        } else {
            current_height
        }
    } else {
        current_height
    };
    (h, h - 0.1)
}

/// Steps 10 `TMDrop` vertical droplets, returning a 10-bit splash mask (`y <= 0.0`).
pub fn step_drop_heights(heights: &mut [f32; 10], speeds: &[f32; 10], elapsed_ms: u32) -> u16 {
    let dt = (elapsed_ms as f32) * 0.1;
    let mut splash_mask = 0_u16;
    for (idx, (h, &spd)) in heights.iter_mut().zip(speeds.iter()).enumerate() {
        if *h <= 0.0 {
            splash_mask |= 1 << idx;
        } else {
            *h -= (spd * dt) * 0.5;
        }
    }
    splash_mask
}

/// Evaluates `TMDust` emission interval (`2500 ms` for `type == 2`, else `10000 ms`) and XY offset.
#[must_use]
pub fn compute_dust_burst_offset(dust_type: i32, index: i32, rand_val: i32) -> (u32, [f32; 2]) {
    let term = if dust_type == 2 { 2_500 } else { 10_000 };
    let k = (index + rand_val - 3) as f32;
    (term, [k * 0.7, k * 0.5])
}

/// Steps `TMBike::FrameMove` 20 s sinusoidal rail oscillation and proximity sound trigger.
#[must_use]
pub fn step_bike_rail(server_time_ms: u32, angle_rad: f32, start_pos: [f32; 2], cur_pos: [f32; 2]) -> ([f32; 2], bool) {
    let prog = (((server_time_ms % 20_000) as f32 * PI) / 10_000.0).sin();
    let along_y =
        (-0.01..0.01).contains(&angle_rad) || (3.13..3.15).contains(&angle_rad) || (6.27..6.29).contains(&angle_rad);
    let pos = if along_y {
        [cur_pos[0], 3.0 * prog + start_pos[1]]
    } else {
        [3.0 * prog + start_pos[0], cur_pos[1]]
    };
    (pos, prog < 0.1)
}

/// Deterministic no-op kinematic step for `TMFlail::FrameMove` (`-> 1`).
#[must_use]
pub const fn step_flail_noop(_server_time_ms: u32) -> i32 {
    1
}
