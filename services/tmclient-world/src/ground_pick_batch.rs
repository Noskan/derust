//! Safe terrain `0..63` ray-pick window clamping and 3D ray-terrain intersection (`TMGround::GetPickPos`),
//! re-exporting visibility window, LOD, and minimap UV helpers from [`crate::ground_vis_minimap`].
//!
//! ## Latent C++ Bugs Fixed (`TMGround_Render.cpp:725-756`)
//! 1. **780-byte OOB read past `m_TileMapData[4096]`**: Legacy C++ wrote `if (nMaxY > 64) nMaxY = 63;`,
//!    leaving `nMaxY == 64` unclamped so `j = 63` accessed `k + ((j + 1) << 6) + 1` (`4096..=4160`,
//!    up to 65 `FileTileInfo` records = 780 bytes out-of-bounds). [`clamp_pick_tile_window`] clamps
//!    exclusive upper bounds to `<= 63` (`0..63`) so `j + 1` and `k + 1` never exceed `63` (`<= 4095`).
//! 2. **2m vs 1m coordinate scale mismatch on `m_pMaskData[128][128]`**: Legacy C++ indexed
//!    `m_pMaskData[j][k]` using 2m tile indices `0..63` instead of 1m sub-tile `[j * 2][k * 2]`.

pub use crate::ground_vis_minimap::{
    MinimapUvRect, TileVisWindow, TileVisWindowInput, compute_ground_quake_offset_y, compute_minimap_atlas_slot,
    compute_minimap_uv_window, compute_tile_lod_ticks, compute_tile_vis_window, lerp_voodoo_tile_color,
};
use crate::trn_codec::{CHUNK_TILE_COUNT, FileTileInfo};

/// Clamps the 2m fallback ray-pick window to `0..63` (`[min_x, min_y, max_x, max_y]`, `max <= 63`),
/// eliminating the 780-byte OOB read past `m_TileMapData[4096]` when `nMaxY == 64` (`TMGround_Render.cpp:725-754`).
///
/// # Examples
/// ```
/// use tmclient_world::ground_pick_batch::clamp_pick_tile_window;
///
/// let [min_x, min_y, max_x, max_y] = clamp_pick_tile_window(104, 104); // 52 + 12 == 64 in legacy C++!
/// assert_eq!((min_x, min_y, max_x, max_y), (40, 40, 63, 63));
/// assert!((max_x - 1) + (max_y << 6) + 1 <= 4095);
/// ```
#[inline]
#[must_use]
pub fn clamp_pick_tile_window(cam_local_x: i32, cam_local_y: i32) -> [usize; 4] {
    let (px, py) = (((cam_local_x as f32) / 2.0) as i32, ((cam_local_y as f32) / 2.0) as i32);
    let (min_x, min_y) = ((px - 12).clamp(0, 63) as usize, (py - 12).clamp(0, 63) as usize);
    let (max_x, max_y) = (
        (px + 12).clamp(min_x as i32, 63) as usize,
        (py + 12).clamp(min_y as i32, 63) as usize,
    );
    [min_x, min_y, max_x, max_y]
}

/// Two-sided Möller–Trumbore ray-triangle test returning `(u, v, distance)` matching `D3DXIntersectTri`.
///
/// # Examples
/// ```
/// use tmclient_world::ground_pick_batch::intersect_tri_barycentric;
///
/// let hit = intersect_tri_barycentric([0.0, 0.0, 0.0], [0.0, 0.0, 2.0], [2.0, 0.0, 0.0], [0.5, 5.0, 0.5], [0.0, -1.0, 0.0]);
/// assert!(hit.is_some());
/// ```
#[inline]
#[must_use]
pub fn intersect_tri_barycentric(
    p0: [f32; 3],
    p1: [f32; 3],
    p2: [f32; 3],
    orig: [f32; 3],
    dir: [f32; 3],
) -> Option<(f32, f32, f32)> {
    let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
    let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
    let pv = [
        dir[1] * e2[2] - dir[2] * e2[1],
        dir[2] * e2[0] - dir[0] * e2[2],
        dir[0] * e2[1] - dir[1] * e2[0],
    ];
    let mut det = e1[0] * pv[0] + e1[1] * pv[1] + e1[2] * pv[2];
    let tv = if det > 0.0 {
        [orig[0] - p0[0], orig[1] - p0[1], orig[2] - p0[2]]
    } else {
        det = -det;
        [p0[0] - orig[0], p0[1] - orig[1], p0[2] - orig[2]]
    };
    if det < 0.0001 {
        return None;
    }
    let u = tv[0] * pv[0] + tv[1] * pv[1] + tv[2] * pv[2];
    if u < 0.0 || u > det {
        return None;
    }
    let qv = [
        tv[1] * e1[2] - tv[2] * e1[1],
        tv[2] * e1[0] - tv[0] * e1[2],
        tv[0] * e1[1] - tv[1] * e1[0],
    ];
    let v = dir[0] * qv[0] + dir[1] * qv[1] + dir[2] * qv[2];
    let dist = (e2[0] * qv[0] + e2[1] * qv[1] + e2[2] * qv[2]) / det;
    (v >= 0.0 && u + v <= det && dist >= 0.0).then(|| (u / det, v / det, dist))
}

/// Ray and camera parameters for 3D terrain cursor picking (`TMGround::GetPickPos`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundPickInput {
    /// World-space ray origin `[x, y, z]`.
    pub ray_orig: [f32; 3],
    /// Unnormalized or normalized world-space ray direction `[dx, dy, dz]`.
    pub ray_dir: [f32; 3],
    /// Camera focus world `[x, z]` position in meters.
    pub cam_focus_xz: [f32; 2],
    /// Terrain chunk world origin `[offset_x, offset_y]` in meters.
    pub offset_xy: [f32; 2],
    /// Camera vertical pitch angle in radians (`<= 0.2` enables 2m tile fallback).
    pub vertical_angle: f32,
    /// Sight clip radius in 2m tile units.
    pub sight_length: f32,
    /// Whether auto-run is active (`true` skips 2m tile fallback, preserving legacy semantics).
    pub auto_run: bool,
    /// Previous cursor pick position returned when ray misses outside fallback mode.
    pub prev_pick_pos: [f32; 3],
}

fn prune_slab(
    orig: [f32; 3],
    dir: [f32; 3],
    off: [f32; 2],
    ym: [f32; 2],
    scale: f32,
    b: [i32; 4],
) -> Option<[usize; 4]> {
    if b[0] >= b[2] || b[1] >= b[3] {
        return None;
    }
    if dir[1].abs() <= 1e-5 {
        let ok = orig[1] >= ym[0] - 0.1 && orig[1] <= ym[1] + 0.1;
        return ok.then_some([b[0] as usize, b[1] as usize, b[2] as usize, b[3] as usize]);
    }
    let (ta, tb) = ((ym[0] - orig[1]) / dir[1], (ym[1] - orig[1]) / dir[1]);
    let (t0, t1) = (ta.min(tb).max(0.0), ta.max(tb));
    if t1 < 0.0 {
        return None;
    }
    let (wx0, wx1) = (orig[0] + t0 * dir[0], orig[0] + t1 * dir[0]);
    let (wz0, wz1) = (orig[2] + t0 * dir[2], orig[2] + t1 * dir[2]);
    let inv = 1.0 / scale;
    let rx0 = (((wx0.min(wx1) - off[0]) * inv).floor() as i32 - 1).max(b[0]);
    let rx1 = (((wx0.max(wx1) - off[0]) * inv).ceil() as i32 + 1).min(b[2]);
    let ry0 = (((wz0.min(wz1) - off[1]) * inv).floor() as i32 - 1).max(b[1]);
    let ry1 = (((wz0.max(wz1) - off[1]) * inv).ceil() as i32 + 1).min(b[3]);
    (rx0 < rx1 && ry0 < ry1).then_some([rx0 as usize, ry0 as usize, rx1 as usize, ry1 as usize])
}

#[inline]
fn pick_impl(
    inp: &GroundPickInput,
    mask: &[[i8; 128]; 128],
    tile_h: impl Fn(usize) -> f32,
    prune: bool,
) -> ([f32; 3], bool) {
    let len = (inp.ray_dir[0].powi(2) + inp.ray_dir[1].powi(2) + inp.ray_dir[2].powi(2)).sqrt();
    if len <= 1e-6 {
        return (inp.prev_pick_pos, false);
    }
    let dir = [inp.ray_dir[0] / len, inp.ray_dir[1] / len, inp.ray_dir[2] / len];
    let cam_x = (inp.cam_focus_xz[0] - inp.offset_xy[0]) as i32;
    let cam_y = (inp.cam_focus_xz[1] - inp.offset_xy[1]) as i32;
    let clip = if inp.vertical_angle.abs() > 1.0 {
        ((inp.sight_length * 1.5) + 8.0) as i32
    } else {
        25
    };
    let b1 = [
        (cam_x - clip / 2).clamp(0, 128),
        (cam_y - clip / 2).clamp(0, 128),
        (cam_x + clip).clamp(0, 128),
        (cam_y + clip).clamp(0, 128),
    ];
    let w1 = if prune {
        prune_slab(inp.ray_orig, dir, inp.offset_xy, [-12.9, 40.1], 1.0, b1)
    } else {
        (b1[0] < b1[2] && b1[1] < b1[3]).then_some([b1[0] as usize, b1[1] as usize, b1[2] as usize, b1[3] as usize])
    };
    if let Some([x0, y0, x1, y1]) = w1 {
        let mut best: Option<([f32; 3], f32)> = None;
        for (ny, row) in mask.iter().enumerate().take(y1).skip(y0) {
            for (nx, &raw_m) in row.iter().enumerate().take(x1).skip(x0) {
                if raw_m == 127 {
                    continue;
                }
                let hy = f32::from(raw_m) * 0.1;
                let (wx, wz) = ((nx as f32) + inp.offset_xy[0], (ny as f32) + inp.offset_xy[1]);
                let (v0, v1, v2, v3) = (
                    [wx, hy, wz],
                    [wx, hy, wz + 1.0],
                    [wx + 1.0, hy, wz],
                    [wx + 1.0, hy, wz + 1.0],
                );
                if let Some((u, v, t)) = intersect_tri_barycentric(v0, v1, v2, inp.ray_orig, dir)
                    && best.is_none_or(|(_, bt)| t < bt)
                {
                    best = Some(([v0[0] + v, v0[1], v0[2] + u], t));
                }
                if let Some((u, v, t)) = intersect_tri_barycentric(v3, v2, v1, inp.ray_orig, dir)
                    && best.is_none_or(|(_, bt)| t < bt)
                {
                    best = Some(([v3[0] - v, v3[1], v3[2] - u], t));
                }
            }
        }
        if let Some((hit, _)) = best {
            return (hit, true);
        }
    }
    if inp.vertical_angle <= 0.2 && !inp.auto_run {
        let [mx0, my0, mx1, my1] = clamp_pick_tile_window(cam_x, cam_y);
        let b2 = [mx0 as i32, my0 as i32, mx1 as i32, my1 as i32];
        let w2 = if prune {
            prune_slab(inp.ray_orig, dir, inp.offset_xy, [-12.9, 12.8], 2.0, b2)
        } else {
            (mx0 < mx1 && my0 < my1).then_some([mx0, my0, mx1, my1])
        };
        if let Some([kx0, jy0, kx1, jy1]) = w2 {
            let mut best: Option<([f32; 3], f32)> = None;
            for j in jy0..jy1 {
                for k in kx0..kx1 {
                    let (y00, y01) = (tile_h(k + (j << 6)), tile_h(k + ((j + 1) << 6)));
                    let (y10, y11) = (tile_h(k + (j << 6) + 1), tile_h(k + ((j + 1) << 6) + 1));
                    if ((f32::from(mask[j * 2][k * 2]) * 0.1) - ((y00 + y01 + y10 + y11) * 0.25)).abs() > 1.0 {
                        continue;
                    }
                    let (wx, wz) = ((k as f32) * 2.0 + inp.offset_xy[0], (j as f32) * 2.0 + inp.offset_xy[1]);
                    let (v0, v1, v2, v3) = (
                        [wx, y00, wz],
                        [wx, y01, wz + 2.0],
                        [wx + 2.0, y10, wz],
                        [wx + 2.0, y11, wz + 2.0],
                    );
                    if let Some((u, v, t)) = intersect_tri_barycentric(v0, v1, v2, inp.ray_orig, dir)
                        && best.is_none_or(|(_, bt)| t < bt)
                    {
                        best = Some(([v0[0] + v * 2.0, v0[1], v0[2] + u * 2.0], t));
                    }
                    if let Some((u, v, t)) = intersect_tri_barycentric(v3, v2, v1, inp.ray_orig, dir)
                        && best.is_none_or(|(_, bt)| t < bt)
                    {
                        best = Some(([v3[0] - v * 2.0, v3[1], v3[2] - u * 2.0], t));
                    }
                }
            }
            if let Some((hit, _)) = best {
                return (hit, true);
            }
        }
        return ([0.0, -10000.0, 0.0], false);
    }
    (inp.prev_pick_pos, false)
}

/// Scalar reference 3D terrain ray-picker (`TMGround::GetPickPos`) over AoS `FileTileInfo[4096]`.
#[inline]
#[must_use]
pub fn pick_ground_ray_scalar(
    inp: &GroundPickInput,
    tiles: &[FileTileInfo; CHUNK_TILE_COUNT],
    mask: &[[i8; 128]; 128],
) -> ([f32; 3], bool) {
    pick_impl(inp, mask, |idx| f32::from(tiles[idx].c_height) * 0.1, false)
}

/// Fast Y-slab-pruned SoA 3D terrain ray-picker over pre-scaled `heights[4096]` (`0` OOB reads, bit-exact with scalar).
#[inline]
#[must_use]
pub fn pick_ground_ray_soa(
    inp: &GroundPickInput,
    heights: &[f32; CHUNK_TILE_COUNT],
    mask: &[[i8; 128]; 128],
) -> ([f32; 3], bool) {
    pick_impl(inp, mask, |idx| heights[idx], true)
}
