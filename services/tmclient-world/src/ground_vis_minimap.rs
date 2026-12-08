//! Safe terrain tile visibility window (`0..64` / `0..63`), LOD corner decimation, ground quake wave
//! displacement, Voodoo color lerp, and UI minimap UV sub-rectangle helpers (`TMGround_Render.cpp`),
//! re-exported by [`crate::ground_pick_batch`].

use crate::sky_tables::{SCENE_TYPE_DEMO, SCENE_TYPE_SELECT_SERVER};

/// Camera and scene parameters for computing the visible `64x64` terrain tile window (`TMGround::Render`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TileVisWindowInput {
    /// Camera world XZ coordinates in meters.
    pub cam_pos_xz: [f32; 2],
    /// Terrain chunk world origin `(m_vecOffset.x, m_vecOffset.y)` in meters.
    pub offset_xy: [f32; 2],
    /// Camera vertical pitch angle in radians.
    pub vertical_angle: f32,
    /// Camera horizontal yaw angle in radians.
    pub horizon_angle: f32,
    /// Configured sight clip radius in 2m tile units.
    pub sight_length: f32,
    /// Active dungeon type (`-1` in open field, `>= 0` in dungeons).
    pub dungeon: i32,
    /// Active scene type (`SCENE_TYPE_*`).
    pub scene_type: i32,
}

/// Bounds-clamped terrain tile window guaranteeing safe `0..=63` single-tile and `0..63` `2x2` quad reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TileVisWindow {
    /// Camera local 2m tile X coordinate relative to chunk origin.
    pub cam_tile_x: i32,
    /// Camera local 2m tile Y coordinate relative to chunk origin.
    pub cam_tile_y: i32,
    /// Inclusive lower X tile index (`0..=64`).
    pub min_x: usize,
    /// Inclusive lower Y tile index (`0..=64`).
    pub min_y: usize,
    /// Exclusive upper X tile index (`0..=64`) for single-tile loops.
    pub max_x: usize,
    /// Exclusive upper Y tile index (`0..=64`) for single-tile loops.
    pub max_y: usize,
    /// Exclusive upper X tile index (`0..=63`) safe for `2x2` `(x + 1, y + 1)` quad reads.
    pub quad_max_x: usize,
    /// Exclusive upper Y tile index (`0..=63`) safe for `2x2` `(x + 1, y + 1)` quad reads.
    pub quad_max_y: usize,
}

/// Computes the visible terrain tile window (`TMGround::Render:88-156`) clamped into valid `0..64` / `0..63` bounds.
///
/// # Examples
/// ```
/// use tmclient_world::ground_pick_batch::{TileVisWindowInput, compute_tile_vis_window};
///
/// let win = compute_tile_vis_window(&TileVisWindowInput {
///     cam_pos_xz: [126.0, 126.0], offset_xy: [0.0, 0.0], sight_length: 15.0, ..Default::default()
/// });
/// assert!(win.max_x <= 64 && win.quad_max_x <= 63 && win.quad_max_y <= 63);
/// ```
#[must_use]
pub fn compute_tile_vis_window(inp: &TileVisWindowInput) -> TileVisWindow {
    let cam_tile_x = ((inp.cam_pos_xz[0] - inp.offset_xy[0]) as i32) / 2;
    let cam_tile_y = ((inp.cam_pos_xz[1] - inp.offset_xy[1]) as i32) / 2;
    let mut clip = if inp.scene_type == SCENE_TYPE_DEMO { 18 } else { 15 };
    if inp.vertical_angle.abs() > 1.0 {
        clip = ((inp.sight_length * 1.5) + 8.0) as i32;
    }
    let min_clip = clip / 3;
    let (mut raw_min_x, mut raw_min_y) = (cam_tile_x - min_clip, cam_tile_y - min_clip);
    let (mut raw_max_x, mut raw_max_y) = (cam_tile_x + clip, cam_tile_y + clip);

    if inp.dungeon >= 0 || inp.scene_type == SCENE_TYPE_SELECT_SERVER || inp.scene_type == SCENE_TYPE_DEMO {
        let mut len = (inp.sight_length + 1.0) as i32;
        if matches!(inp.dungeon, 0 | 2 | 3 | 4) && inp.vertical_angle > -0.7 {
            len = 13;
        }
        len = len.max(6) + 2;
        let (cx, cz) = ((inp.cam_pos_xz[0] as i32) >> 7, (inp.cam_pos_xz[1] as i32) >> 7);
        if (27..31).contains(&cx) && (21..25).contains(&cz) {
            len += if inp.vertical_angle > -0.6 {
                10
            } else if inp.vertical_angle > -0.66 {
                4
            } else if inp.vertical_angle > -0.68 {
                3
            } else {
                0
            };
        } else if inp.vertical_angle > -0.6 {
            len += 3;
        }
        let x1 = cam_tile_x + ((len as f32) * inp.horizon_angle.cos()) as i32;
        let y1 = cam_tile_y + ((len as f32) * inp.horizon_angle.sin()) as i32;
        let (mx, my) = ((x1 + cam_tile_x) / 2, (y1 + cam_tile_y) / 2);
        (raw_min_x, raw_min_y, raw_max_x, raw_max_y) = (mx - len, my - len, mx + len, my + len);
    }

    let (min_x, min_y) = (raw_min_x.clamp(0, 64) as usize, raw_min_y.clamp(0, 64) as usize);
    let (max_x, max_y) = (
        raw_max_x.clamp(min_x as i32, 64) as usize,
        raw_max_y.clamp(min_y as i32, 64) as usize,
    );
    TileVisWindow {
        cam_tile_x,
        cam_tile_y,
        min_x,
        min_y,
        max_x,
        max_y,
        quad_max_x: max_x.min(63),
        quad_max_y: max_y.min(63),
    }
}

/// Evaluates LOD decimation (`TMGround::Render:168-211`) at `(nx, ny)`, returning `([tick_x, tick_y], [i00, i01, i10, i11])`
/// with all 4 corner indices strictly clamped into `0..=4095`.
#[must_use]
pub fn compute_tile_lod_ticks(nx: usize, ny: usize, cam_x: i32, cam_y: i32) -> Option<([usize; 2], [usize; 4])> {
    if nx > 63 || ny > 63 {
        return None;
    }
    let axis = |coord: usize, cam: i32| -> Option<usize> {
        let diff = (coord as i32 - cam).abs();
        if cam % 2 != 0 && diff > 17 {
            return (diff % 2 == 0).then_some(2);
        }
        if cam % 2 == 0 && diff > 16 {
            return (diff % 2 != 0).then_some(2);
        }
        Some(1)
    };
    let (tx, ty) = (axis(nx, cam_x)?, axis(ny, cam_y)?);
    let (x1, y1) = ((nx + tx).min(63), (ny + ty).min(63));
    Some((
        [tx, ty],
        [nx + (ny << 6), nx + (y1 << 6), x1 + (ny << 6), x1 + (y1 << 6)],
    ))
}

/// Computes earthquake/ground-wave Y displacement (`TMGround::Render:291-303`) for vertex `(vx, vz)`.
#[inline]
#[must_use]
pub fn compute_ground_quake_offset_y(vx: f32, vz: f32, eff_set: [f32; 2], eff_h: f32, start: u32, now: u32) -> f32 {
    if start == 0 || now >= start.saturating_add(2000) || now < start {
        return 0.0;
    }
    let height = ((4.0 * eff_h) * ((now as i64 - start as i64 - 2000) as f32)) / 2000.0;
    ((((eff_set[0] - vx) * (eff_set[1] - vz)) / 10.0) + ((now as f32) / 300.0)).cos() * height
}

/// Blends tile vertex diffuse color with directional light (`0.7` lerp factor) for Voodoo mode (`TMGround::Render:234-252`).
#[inline]
#[must_use]
pub fn lerp_voodoo_tile_color(raw_argb: u32, light_rgb: [f32; 3]) -> u32 {
    let (tr, tg, tb) = (
        ((raw_argb >> 16) & 0xFF) as f32 / 256.0,
        ((raw_argb >> 8) & 0xFF) as f32 / 256.0,
        (raw_argb & 0xFF) as f32 / 256.0,
    );
    let mix = |c1: f32, c2: f32| (((c1 + 0.7 * ((c2 * 0.4) - c1)).clamp(0.0, 0.996)) * 256.0) as u32 & 0xFF;
    mix(tb, light_rgb[2]) | (mix(tg, light_rgb[1]) << 8) | (mix(tr, light_rgb[0]) << 16)
}

/// Computed UI minimap texture sub-rectangle (`UITextureSet(11)` in `TMGround::FrameMove`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MinimapUvRect {
    pub start_x: i32,
    pub start_y: i32,
    pub width: i32,
    pub height: i32,
}

/// Computes the UI minimap UV sub-rectangle (`TMGround::FrameMove:618-630`) without zero-division hazards.
#[must_use]
pub fn compute_minimap_uv_window(focus: [f32; 2], offset: [f32; 2], dyn_wh: [i32; 2], scale: f32) -> MinimapUvRect {
    let (dw, dh) = (dyn_wh[0].max(1), dyn_wh[1].max(1));
    let div = (512 / dw).max(1);
    let pos_x = (((focus[0] - offset[0]) + 128.0) as i32) / div;
    let pos_y = (((focus[1] - offset[1]) + 256.0) as i32) / div;
    MinimapUvRect {
        start_x: pos_x - (((dw as f32 / 8.0) * scale) as i32),
        start_y: (((dh - pos_y) as f32) - ((dh as f32 / 8.0) * scale)) as i32 - 4,
        width: ((dw as f32 / 4.0) * scale) as i32,
        height: ((dh as f32 / 4.0) * scale) as i32,
    }
}

/// Computes `([map_x, map_y], [atlas_px_x, atlas_px_y])` for 3x3 minimap generation (`TMGround::SetMiniMapData`).
#[inline]
#[must_use]
pub fn compute_minimap_atlas_slot(offset_index: [i32; 2], nx: usize, ny: usize) -> ([i32; 2], [i32; 2]) {
    let (x, y) = (nx.min(2) as i32, ny.min(2) as i32);
    (
        [offset_index[0] + x - 1, offset_index[1] + y - 1],
        [x << 7, (2 - y) << 7],
    )
}
