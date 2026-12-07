//! Waypoint route expansion (`GenerateRouteTable`) and terrain line-of-sight shortcut
//! (`StraightRouteTable`) for `TMHuman`.
//!
//! Remote movement packet splicing (`ChangeRouteBuffer`, `OnPacketMove`) lives in
//! [`crate::human_move`].
//!
//! # Examples
//!
//! ```
//! use tmclient_scene::human_route::{Vec2f, generate_route_table};
//!
//! let mut table = [Vec2f::default(); 48];
//! let max_idx = generate_route_table(2100, 2100, b"689\0", &mut table, false);
//! assert_eq!(max_idx, 5);
//! assert_eq!(table[1], Vec2f { x: 2101.5, y: 2100.5 });
//! assert_eq!(table[3], Vec2f { x: 2102.5, y: 2102.5 });
//! ```

use tmclient_common::types::HeightGridInfo;
use tmclient_common::world::get_distance;

/// 2D floating-point world coordinate (`TMVector2`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Vec2f {
    pub x: f32,
    pub y: f32,
}

/// 2D integer tile coordinate (`IVector2`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct IVec2 {
    pub x: i32,
    pub y: i32,
}

/// Returns C-string byte length up to the first NUL (`0`) or `buf.len()`.
#[inline]
#[must_use]
pub fn c_strlen(buf: &[u8]) -> usize {
    buf.iter().position(|&b| b == 0).unwrap_or(buf.len())
}

/// Pure port of `TMHuman::GenerateRouteTable` (`TMHuman_Combat.cpp:1347-1396`), returning
/// `max_route_index` (`strlen + 2`).
///
/// Stops stepping at NUL (`0`) or `route_buf.len()`, eliminating the 23-byte out-of-bounds read
/// when `route_buf` is a 24-byte `MSG_Action::Route` slice.
pub fn generate_route_table(
    sx: i32,
    sy: i32,
    route_buf: &[u8],
    route_table: &mut [Vec2f; 48],
    legacy_compat: bool,
) -> i32 {
    let mut cur = Vec2f {
        x: (sx as f32) + 0.5,
        y: (sy as f32) + 0.5,
    };
    route_table[0] = cur;
    let rlen = c_strlen(route_buf);
    let active_limit = if legacy_compat { route_buf.len() } else { rlen };

    for i in 1..48 {
        let mut next = cur;
        if i - 1 < active_limit {
            match route_buf[i - 1] {
                b'6' => next.x += 1.0,
                b'4' => next.x -= 1.0,
                b'8' => next.y += 1.0,
                b'2' => next.y -= 1.0,
                b'3' => {
                    next.x += 1.0;
                    next.y -= 1.0;
                }
                b'1' => {
                    next.x -= 1.0;
                    next.y -= 1.0;
                }
                b'9' => {
                    next.x += 1.0;
                    next.y += 1.0;
                }
                b'7' => {
                    next.x -= 1.0;
                    next.y += 1.0;
                }
                _ => {}
            }
        }
        route_table[i] = next;
        cur = next;
    }
    (rlen + 2) as i32
}

#[inline]
fn sample_height_checked(grid: HeightGridInfo, height_buf: &[i8], wx: i32, wy: i32) -> Option<i32> {
    if grid.width <= 0 || grid.height <= 0 {
        return None;
    }
    let lx = wx - grid.pos_x;
    let ly = wy - grid.pos_y;
    if lx < 0 || lx >= grid.width || ly < 0 || ly >= grid.height {
        return None;
    }
    let idx = (ly as usize)
        .checked_mul(grid.width as usize)?
        .checked_add(lx as usize)?;
    height_buf.get(idx).map(|&v| i32::from(v))
}

/// Pure port of `TMHuman::StraightRouteTable` (`TMHuman_Combat.cpp:1398-1524`).
///
/// Returns `Some(max_route_index)` on clear line-of-sight (setting `m_cSameHeight = 2`),
/// or `None` if terrain height differences or out-of-window coordinates reject the shortcut.
#[allow(clippy::too_many_arguments)]
pub fn straight_route_table(
    pos: Vec2f,
    sx: i32,
    sy: i32,
    target_x: i32,
    target_y: i32,
    route_table: &mut [Vec2f; 48],
    grid: HeightGridInfo,
    height_buf: &[i8],
    max_height_diff: i32,
    legacy_compat: bool,
) -> Option<i32> {
    if sx == target_x && sy == target_y {
        return None;
    }
    let check_x = if legacy_compat { pos.y as i32 } else { pos.x as i32 };
    if check_x == target_x && (pos.y as i32) == target_y {
        return None;
    }

    let n_dis = get_distance(sx, sy, target_x, target_y);
    if n_dis <= 0 {
        return None;
    }

    let dx = (target_x - sx) as f32;
    let dy = (target_y - sy) as f32;
    let dlen = (dx * dx + dy * dy).sqrt();
    let (nor_x, nor_y) = if dlen > 0.0 { (dx / dlen, dy / dlen) } else { (0.0, 0.0) };

    let tx_f = (target_x as f32 + 0.5) - pos.x;
    let ty_f = (target_y as f32 + 0.5) - pos.y;
    let target_len = (tx_f * tx_f + ty_f * ty_f).sqrt();

    let mut cur = pos;
    route_table[0] = cur;

    let mut n_max = 48i32;
    let sxa = route_table[0].x as i32;
    let sya = route_table[0].y as i32;
    let plus_x = if target_x - sxa < 0 { -1 } else { 1 };
    let plus_y = if target_y - sya < 0 { -1 } else { 1 };

    let mut cul = sample_height_checked(grid, height_buf, sxa, sya)?;
    for ny in sya.min(target_y)..sya.max(target_y) {
        for nx in sxa.min(target_x)..sxa.max(target_x) {
            let nh = sample_height_checked(grid, height_buf, nx, ny)?;
            if (nh - cul).abs() > max_height_diff {
                return None;
            }
        }
    }

    let step_x = (nor_x * target_len) / (n_dis as f32);
    let step_y = (nor_y * target_len) / (n_dis as f32);
    let origin_ix = route_table[0].x as i32;
    let origin_iy = route_table[0].y as i32;

    for i in 1..48i32 {
        let ui = i as usize;
        route_table[ui] = cur;
        if n_max > i {
            route_table[ui].x += step_x;
            route_table[ui].y += step_y;

            let sxb = route_table[ui].x as i32;
            let syb = route_table[ui].y as i32;
            let prev = route_table[ui - 1];

            if sxb != (prev.x as i32) || route_table[ui].y != prev.y {
                cul = sample_height_checked(grid, height_buf, sxb, syb)?;
                if origin_ix != sxb - plus_x {
                    let cul_x = sample_height_checked(grid, height_buf, sxb - plus_x, syb)?;
                    if max_height_diff - 2 <= (cul - cul_x).abs() {
                        return None;
                    }
                }
                if origin_iy != syb - plus_y {
                    let cul_y = sample_height_checked(grid, height_buf, sxb, syb - plus_y)?;
                    if max_height_diff - 2 <= (cul - cul_y).abs() {
                        return None;
                    }
                }
                if origin_iy != syb - plus_y && origin_ix != sxb - plus_x {
                    let cul_xy = sample_height_checked(grid, height_buf, sxb - plus_x, syb - plus_y)?;
                    if max_height_diff - 2 <= (cul - cul_xy).abs() {
                        return None;
                    }
                }
                let cul_back = sample_height_checked(grid, height_buf, prev.x as i32, prev.y as i32)?;
                if max_height_diff - 2 <= (cul - cul_back).abs() {
                    return None;
                }
            }

            if i >= n_dis {
                n_max = i;
                route_table[ui] = Vec2f {
                    x: (target_x as f32) + 0.5,
                    y: (target_y as f32) + 0.5,
                };
            }
        }
        cur = route_table[ui];
    }

    Some(n_max)
}
