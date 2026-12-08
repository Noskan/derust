//! Bounds-guarded heightmap line-of-sight raycasters (`BASE_GetHitPosition`, `BASE_GetHitPosition2`).
//!
//! Legacy `BaseWorld.cpp` omitted window bounds checks on three of the four raycast
//! branches; this Safe Rust implementation validates every `(x, y)` sample against
//! [`HeightGridInfo`] while preserving 100% bit-exact in-domain outputs.
//!
//! # Examples
//!
//! ```
//! use tmclient_common::raycast::{get_hit_position, get_hit_position2};
//! use tmclient_common::types::HeightGridInfo;
//!
//! let grid = HeightGridInfo { pos_x: 2000, pos_y: 2000, width: 32, height: 32 };
//! let mut heights = vec![10i8; 32 * 32];
//! let mut tx = 2010;
//! let mut ty = 2010;
//! get_hit_position(2005, 2005, &mut tx, &mut ty, grid, &heights, 5);
//! assert_eq!((tx, ty), (2010, 2010));
//!
//! heights[8 + 32 * 8] = 127; // Wall obstacle at (2008, 2008)
//! get_hit_position(2005, 2005, &mut tx, &mut ty, grid, &heights, 5);
//! assert_eq!((tx, ty), (0, 0));
//!
//! let mut tx2 = 2010;
//! let mut ty2 = 2010;
//! get_hit_position2(2005, 2005, &mut tx2, &mut ty2, grid, &heights, 5);
//! assert_eq!((tx2, ty2), (0, 0));
//! ```

use crate::types::HeightGridInfo;
use crate::world::get_distance;

#[inline]
fn sample_height(grid: HeightGridInfo, height_buf: &[i8], x: i32, y: i32) -> Option<i32> {
    let lx = x - grid.pos_x;
    let ly = y - grid.pos_y;
    if lx < 0 || ly < 0 || lx >= grid.width || ly >= grid.height {
        return None;
    }
    let idx = (lx as usize) + (grid.width as usize) * (ly as usize);
    height_buf.get(idx).map(|&h| h as i32)
}

/// Raycasts from `(sx, sy)` to `(*tx, *ty)`, clamping to `(0, 0)` on wall (`127`) or `dis > 30`,
/// and stopping at the first cliff exceeding `mh` (`BASE_GetHitPosition`).
pub fn get_hit_position(
    sx: i32,
    sy: i32,
    tx: &mut i32,
    ty: &mut i32,
    grid: HeightGridInfo,
    height_buf: &[i8],
    mh: i32,
) {
    if (sx == *tx && sy == *ty) || sx == 0 || sy == 0 || *tx == 0 || *ty == 0 {
        return;
    }

    let dx = (sx - *tx).abs();
    let dy = (sy - *ty).abs();
    let dis = get_distance(sx, sy, *tx, *ty);
    if dis <= 0 {
        return;
    }
    if dis > 30 {
        *tx = 0;
        *ty = 0;
        return;
    }

    if dx > dy {
        if *tx == sx {
            return;
        }
        let a = 1000 * (*ty - sy) / (*tx - sx);
        let b = 1000 * sy - sx * a;
        let dir = if sx >= *tx { -1 } else { 1 };
        let sxa = dir + sx;
        let Some(mut this_h) = sample_height(grid, height_buf, sxa, (b + sxa * a) / 1000) else {
            *tx = 0;
            *ty = 0;
            return;
        };
        if this_h == 127 {
            *tx = 0;
            *ty = 0;
            return;
        }

        let mut leng = dx;
        let mut x = sxa;
        while x != *tx {
            if x != sxa {
                let last_h = this_h;
                let yp = (b + x * a) / 1000;
                let Some(next_h) = sample_height(grid, height_buf, x, yp) else {
                    *tx = 0;
                    *ty = 0;
                    return;
                };
                this_h = next_h;
                if this_h == 127 {
                    *tx = 0;
                    *ty = 0;
                    return;
                }
                if this_h > mh + last_h || this_h < last_h - mh {
                    *tx = x;
                    *ty = yp;
                    return;
                }
                leng -= 1;
                if leng < 1 {
                    return;
                }
            } else {
                leng -= 1;
                if leng < 1 {
                    return;
                }
            }
            x += dir;
        }
    } else if *ty != sy {
        let a = 1000 * (*tx - sx) / (*ty - sy);
        let b = 1000 * sx - sy * a;
        let dir = if sy >= *ty { -1 } else { 1 };
        let sya = dir + sy;
        let Some(mut this_h) = sample_height(grid, height_buf, (b + sya * a) / 1000, sya) else {
            *tx = 0;
            *ty = 0;
            return;
        };
        if this_h == 127 {
            *tx = 0;
            *ty = 0;
            return;
        }

        let mut leng = dy;
        let mut y = sya;
        while y != *ty {
            if y != sya {
                let xp = (b + y * a) / 1000;
                let last_h = this_h;
                let Some(next_h) = sample_height(grid, height_buf, xp, y) else {
                    *tx = 0;
                    *ty = 0;
                    return;
                };
                this_h = next_h;
                if this_h == 127 {
                    *tx = 0;
                    *ty = 0;
                    return;
                }
                if this_h > mh + last_h || this_h < last_h - mh {
                    *tx = xp;
                    *ty = y;
                    return;
                }
                leng -= 1;
                if leng < 1 {
                    return;
                }
            } else {
                leng -= 1;
                if leng < 1 {
                    return;
                }
            }
            y += dir;
        }
    }
}

/// Line-of-sight validator zeroing `(*tx, *ty)` if any step height delta exceeds `mh` (`BASE_GetHitPosition2`).
pub fn get_hit_position2(
    sx: i32,
    sy: i32,
    tx: &mut i32,
    ty: &mut i32,
    grid: HeightGridInfo,
    height_buf: &[i8],
    mh: i32,
) {
    if (sx == *tx && sy == *ty) || sx == 0 || sy == 0 || *tx == 0 || *ty == 0 {
        return;
    }

    let dx = (sx - *tx).abs();
    let dy = (sy - *ty).abs();
    let Some(mut this_h) = sample_height(grid, height_buf, sx, sy) else {
        *tx = 0;
        *ty = 0;
        return;
    };

    if dx > dy {
        let dir = if sx >= *tx { -1 } else { 1 };
        let mut leng = dx;
        let mut x = sx;
        while x - dir != *tx {
            if x == sx {
                leng -= 1;
                if leng < 0 {
                    return;
                }
                x += dir;
                continue;
            }
            let last_h = this_h;
            let a = 1000 * (*ty - sy) / (*tx - sx);
            let yp = (1000 * sy - sx * a + x * a) / 1000;
            let Some(next_h) = sample_height(grid, height_buf, x, yp) else {
                *tx = 0;
                *ty = 0;
                return;
            };
            this_h = next_h;
            if this_h > mh + last_h || this_h < last_h - mh {
                *tx = 0;
                *ty = 0;
                return;
            }
            leng -= 1;
            if leng < 0 {
                return;
            }
            x += dir;
        }
    } else {
        let dir = if sy >= *ty { -1 } else { 1 };
        let mut leng = dy;
        let mut y = sy;
        while y - dir != *ty {
            if y == sy {
                leng -= 1;
                if leng < 0 {
                    return;
                }
                y += dir;
                continue;
            }
            let xt = 1000 * (*tx - sx) / (*ty - sy);
            let xp = (1000 * sx - sy * xt + y * xt) / 1000;
            let last_h = this_h;
            if y - grid.pos_y < 0 || y - grid.pos_y >= 256 || xp - grid.pos_x < 0 || xp - grid.pos_x >= 256 {
                *tx = 0;
                *ty = 0;
                return;
            }
            let Some(next_h) = sample_height(grid, height_buf, xp, y) else {
                *tx = 0;
                *ty = 0;
                return;
            };
            this_h = next_h;
            if this_h > mh + last_h || this_h < last_h - mh {
                *tx = 0;
                *ty = 0;
                return;
            }
            leng -= 1;
            if leng < 0 {
                return;
            }
            y += dir;
        }
    }
}
