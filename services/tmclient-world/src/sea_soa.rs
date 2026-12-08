//! Deterministic 1D-separable SoA water wave elevation & dual-UV oscillation engine (`TMSea`).
//!
//! ## Data-Oriented Optimization
//! Legacy `TMSea::FrameMove` (`client/src/world/TMSea.cpp:307-341`) evaluated `sinf(...)` inside a
//! 2D `(nY, nX)` loop across `(grid_y + 1) * (grid_x + 1)` vertices (up to `3,705` vertices per
//! water plane in WYD Global), even though the wave height `y(nX, t)` depends *only* on `nX` and
//! `t`, and `tu1`/`tu2`/`tv1`/`tv2` are 1D separable along `nX` and `nY`.
//!
//! [`step_sea_vertices_soa`] computes the 1D column wave profile once on the stack (`O(W)` `sinf`
//! calls instead of `O(W * H)`) and broadcasts across contiguous vertex rows with `0.0` ULP drift.

use crate::geometry_mask::SeaRect;

/// `D3DX_PI` / `3.1415927f` constant matching DirectX 9 `D3DXToRadian(180)`.
pub const SEA_PI_F32: f32 = core::f32::consts::PI;
/// Sentinel elevation returned by `TMSea::GetHeight` when `(fx, fy)` lies outside `m_rectRange`.
pub const SEA_OUTSIDE_HEIGHT: f32 = -100.0;
/// Stack fast-path capacity for 1D sea column profiles (covers all real maps where `max_gx = 64`).
const STACK_SEA_COLS: usize = 129;

/// Exact 32-byte `RDLVERTEX2` (`FVF = 578`) water mesh vertex layout.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SeaVertexAoS {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub diffuse: u32,
    pub tu1: f32,
    pub tv1: f32,
    pub tu2: f32,
    pub tv2: f32,
}

/// Returns `true` when world position `(pos_x, pos_y)` lies in the Kefra fog-sea chunks `(28..=29, 22..=23)`.
///
/// # Examples
/// ```
/// use tmclient_world::is_fog_sea_zone;
///
/// assert!(is_fog_sea_zone(28.0 * 128.0 + 10.0, 22.0 * 128.0 + 10.0));
/// assert!(!is_fog_sea_zone(2100.0, 2100.0));
/// ```
#[inline]
#[must_use]
pub fn is_fog_sea_zone(pos_x: f32, pos_y: f32) -> bool {
    let cx = (pos_x as i32) >> 7;
    let cy = (pos_y as i32) >> 7;
    (cx == 28 || cx == 29) && (cy == 22 || cy == 23)
}

/// Evaluates `TMSea::GetHeight(fx, fy)` wave delta at `server_time`, or [`SEA_OUTSIDE_HEIGHT`] if outside `rect`.
///
/// # Examples
/// ```
/// use tmclient_world::{SEA_OUTSIDE_HEIGHT, SeaRect, sea_wave_height_at};
///
/// let rect = SeaRect { left: 100, top: 100, right: 140, bottom: 140, height: 5.0, wave_delta: 0.0 };
/// assert!(sea_wave_height_at(rect, 110.0, 110.0, 3000) > -1.0);
/// assert_eq!(sea_wave_height_at(rect, 50.0, 50.0, 3000), SEA_OUTSIDE_HEIGHT);
/// ```
#[inline]
#[must_use]
pub fn sea_wave_height_at(rect: SeaRect, fx: f32, fy: f32, server_time: u32) -> f32 {
    if !rect.contains_point([fx, fy]) {
        return SEA_OUTSIDE_HEIGHT;
    }
    let phase_x = ((fx - (rect.left as f32)) * SEA_PI_F32) / 2.0;
    let phase_t = ((((server_time % 12_000) as f32) / 6000.0) * SEA_PI_F32) * 2.0;
    ((phase_x + phase_t).sin() * 0.1) - 0.1
}

/// Populates initial `(grid_x + 1) * (grid_y + 1)` water vertices (`TMSea::InitObject`), returning vertex count.
pub fn init_sea_grid_vertices(grid_x: i32, grid_y: i32, out_verts: &mut [SeaVertexAoS]) -> usize {
    if grid_x < 0 || grid_y < 0 {
        return 0;
    }
    let (w, h) = ((grid_x as usize) + 1, (grid_y as usize) + 1);
    let total = w.saturating_mul(h);
    if out_verts.len() < total {
        return 0;
    }
    let (half_x, half_y) = (grid_x / 2, grid_y / 2);
    for (ny, row) in out_verts[..total].chunks_exact_mut(w).enumerate() {
        let z = ((ny as i32 - half_y) as f32) * 2.0;
        let tv1 = (ny as f32) / 2.0;
        let tv2 = (ny as f32) / 12.0;
        for (nx, v) in row.iter_mut().enumerate() {
            v.x = ((nx as i32 - half_x) as f32) * 2.0;
            v.y = 0.0;
            v.z = z;
            v.tu1 = (nx as f32) / 2.0;
            v.tv1 = tv1;
            v.tu2 = (nx as f32) / 12.0;
            v.tv2 = tv2;
        }
    }
    total
}

/// Populates `grid_x * grid_y * 6` triangle indices (`TMSea::InitObject`), returning index count written.
pub fn init_sea_grid_indices(grid_x: i32, grid_y: i32, out_indices: &mut [u16]) -> usize {
    if grid_x <= 0 || grid_y <= 0 {
        return 0;
    }
    let (gx, gy, stride) = (grid_x as usize, grid_y as usize, (grid_x as usize) + 1);
    if stride.saturating_mul(gy + 1) > (u16::MAX as usize) + 1 {
        return 0;
    }
    let needed = gx.saturating_mul(gy).saturating_mul(6);
    if out_indices.len() < needed {
        return 0;
    }
    for (cell, quad) in out_indices[..needed].as_chunks_mut::<6>().0.iter_mut().enumerate() {
        let (nx, ny) = (cell % gx, cell / gx);
        let r0 = (nx + ny * stride) as u16;
        let r1 = (nx + (ny + 1) * stride) as u16;
        *quad = [r0, r1, r0 + 1, r1, r1 + 1, r0 + 1];
    }
    needed
}

/// Reference 2D AoS sea vertex stepper evaluating `sinf` per vertex (`TMSea::FrameMove` baseline).
pub fn step_sea_vertices_scalar(
    grid_x: i32,
    grid_y: i32,
    pos_xy: [f32; 2],
    dungeon: i32,
    server_time: u32,
    verts: &mut [SeaVertexAoS],
) -> usize {
    if grid_x < 0 || grid_y < 0 {
        return 0;
    }
    let (w, h) = ((grid_x as usize) + 1, (grid_y as usize) + 1);
    let total = w.saturating_mul(h);
    if verts.len() < total {
        return 0;
    }
    let fog = is_fog_sea_zone(pos_xy[0], pos_xy[1]);
    let idx0 = (server_time % 12_000) as f32;
    let idx1 = (server_time % 18_000) as f32;
    let dungeon_uv = dungeon != 0 && dungeon != 3 && dungeon != 4;
    let y_bias = if dungeon == 2 { 0.05 } else { 0.1 };

    for (ny, row) in verts[..total].chunks_exact_mut(w).enumerate() {
        let fy = ny as f32;
        for (nx, v) in row.iter_mut().enumerate() {
            let fx = nx as f32;
            if fog {
                v.tv1 = (fy / 9.5) + (idx1 / 18_000.0);
                v.tu1 = fx / 9.5;
                v.tv2 = fy / 3.8;
                v.tu2 = (fx / 3.8) + (idx1 / 18_000.0);
                v.y = ((((fx * SEA_PI_F32) / 4.5) + ((idx0 / 6000.0) * 2.0)).sin() * 0.9) - 0.1;
            } else {
                if dungeon_uv {
                    v.tv1 = (fy / 1.2) + (idx0 / 12_000.0);
                    v.tu1 = fx / 1.8;
                } else {
                    v.tv2 = (fy / 3.0) + (idx0 / 12_000.0);
                }
                let phase = ((fx * SEA_PI_F32) / 2.0) + (((idx0 / 6000.0) * SEA_PI_F32) * 2.0);
                v.y = (phase.sin() * 0.05) - y_bias;
            }
        }
    }
    total
}

/// 1D-separable SoA sea vertex stepper precomputing column `sinf`/UV profiles once per frame.
pub fn step_sea_vertices_soa(
    grid_x: i32,
    grid_y: i32,
    pos_xy: [f32; 2],
    dungeon: i32,
    server_time: u32,
    verts: &mut [SeaVertexAoS],
) -> usize {
    if grid_x < 0 || grid_y < 0 {
        return 0;
    }
    let (w, h) = ((grid_x as usize) + 1, (grid_y as usize) + 1);
    let total = w.saturating_mul(h);
    if verts.len() < total {
        return 0;
    }
    if w > STACK_SEA_COLS {
        return step_sea_vertices_scalar(grid_x, grid_y, pos_xy, dungeon, server_time, verts);
    }

    let fog = is_fog_sea_zone(pos_xy[0], pos_xy[1]);
    let idx0 = (server_time % 12_000) as f32;
    let idx1 = (server_time % 18_000) as f32;
    let dungeon_uv = dungeon != 0 && dungeon != 3 && dungeon != 4;
    let y_bias = if dungeon == 2 { 0.05 } else { 0.1 };

    let mut wave_y = [0.0_f32; STACK_SEA_COLS];
    let mut col_u1 = [0.0_f32; STACK_SEA_COLS];
    let mut col_u2 = [0.0_f32; STACK_SEA_COLS];

    if fog {
        let u2_off = idx1 / 18_000.0;
        let t_off = (idx0 / 6000.0) * 2.0;
        for (nx, ((wy, u1), u2)) in wave_y[..w]
            .iter_mut()
            .zip(&mut col_u1[..w])
            .zip(&mut col_u2[..w])
            .enumerate()
        {
            let fx = nx as f32;
            *wy = ((((fx * SEA_PI_F32) / 4.5) + t_off).sin() * 0.9) - 0.1;
            *u1 = fx / 9.5;
            *u2 = (fx / 3.8) + u2_off;
        }
        for (ny, row) in verts[..total].chunks_exact_mut(w).enumerate() {
            let fy = ny as f32;
            let row_v1 = (fy / 9.5) + u2_off;
            let row_v2 = fy / 3.8;
            for ((v, &wy), (&u1, &u2)) in row
                .iter_mut()
                .zip(&wave_y[..w])
                .zip(col_u1[..w].iter().zip(&col_u2[..w]))
            {
                v.y = wy;
                v.tu1 = u1;
                v.tv1 = row_v1;
                v.tu2 = u2;
                v.tv2 = row_v2;
            }
        }
    } else {
        let t_off = ((idx0 / 6000.0) * SEA_PI_F32) * 2.0;
        let uv_off = idx0 / 12_000.0;
        for (nx, (wy, u1)) in wave_y[..w].iter_mut().zip(&mut col_u1[..w]).enumerate() {
            let fx = nx as f32;
            *wy = (((fx * SEA_PI_F32) / 2.0 + t_off).sin() * 0.05) - y_bias;
            if dungeon_uv {
                *u1 = fx / 1.8;
            }
        }
        for (ny, row) in verts[..total].chunks_exact_mut(w).enumerate() {
            let fy = ny as f32;
            if dungeon_uv {
                let row_v1 = (fy / 1.2) + uv_off;
                for ((v, &wy), &u1) in row.iter_mut().zip(&wave_y[..w]).zip(&col_u1[..w]) {
                    v.y = wy;
                    v.tu1 = u1;
                    v.tv1 = row_v1;
                }
            } else {
                let row_v2 = (fy / 3.0) + uv_off;
                for (v, &wy) in row.iter_mut().zip(&wave_y[..w]) {
                    v.y = wy;
                    v.tv2 = row_v2;
                }
            }
        }
    }
    total
}
