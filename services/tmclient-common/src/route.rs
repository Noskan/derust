//! Deterministic 8-way height-checked client pathfinder (`BaseWorld.cpp::BASE_GetRoute`).
//!
//! Computes up to `23` directional ASCII step digits (`'1'..'9'`, codes `49..=57`) across
//! the loaded heightmap window while enforcing maximum step climb/drop `< mh`.
//!
//! # Examples
//!
//! ```
//! use tmclient_common::route::get_route;
//! use tmclient_common::types::HeightGridInfo;
//!
//! let grid = HeightGridInfo { pos_x: 2000, pos_y: 2000, width: 16, height: 16 };
//! let heights = vec![10i8; 16 * 16];
//! let mut tx = 2008;
//! let mut ty = 2005;
//! let mut route = [0u8; 24];
//! let moved = get_route(2005, 2005, &mut tx, &mut ty, &mut route, 10, grid, &heights, 5);
//! assert_eq!((moved, tx, ty), (1, 2008, 2005));
//! assert_eq!(&route[..3], &[54, 54, 54]); // Three East ('6' = 54) steps
//! ```

use crate::types::HeightGridInfo;

#[inline]
const fn step_ok(neighbor: i32, current: i32, mh: i32) -> bool {
    neighbor < mh + current && neighbor > current - mh
}

/// Traces a greedy 8-neighbor route from `(x, y)` toward `(*target_x, *target_y)` (`BASE_GetRoute`).
#[allow(clippy::too_many_arguments)]
pub fn get_route(
    mut x: i32,
    mut y: i32,
    target_x: &mut i32,
    target_y: &mut i32,
    route: &mut [u8; 24],
    distance: i32,
    grid: HeightGridInfo,
    height_buf: &[i8],
    mh: i32,
) -> i32 {
    let last_x = x;
    let last_y = y;
    let tx = *target_x;
    let ty = *target_y;
    *route = [0u8; 24];

    if distance <= 0 || grid.width < 3 || grid.height < 3 {
        return 0;
    }

    let max_steps = (distance as usize).min(23);
    let width = grid.width as usize;

    for step_slot in route.iter_mut().take(max_steps) {
        let lx = x - grid.pos_x;
        let ly = y - grid.pos_y;
        if lx < 1 || ly < 1 || lx > grid.width - 2 || ly > grid.height - 2 {
            *step_slot = 0;
            break;
        }

        let center = (lx as usize) + width * (ly as usize);
        if center + width + 1 >= height_buf.len() || center < width + 1 {
            *step_slot = 0;
            break;
        }

        let cul = height_buf[center] as i32;
        let n = height_buf[center - width] as i32;
        let ne = height_buf[center - width + 1] as i32;
        let e = height_buf[center + 1] as i32;
        let se = height_buf[center + width + 1] as i32;
        let s = height_buf[center + width] as i32;
        let sw = height_buf[center + width - 1] as i32;
        let w = height_buf[center - 1] as i32;
        let nw = height_buf[center - width - 1] as i32;

        if tx == x && ty == y {
            *step_slot = 0;
            break;
        }

        let ok_n = step_ok(n, cul, mh);
        let ok_s = step_ok(s, cul, mh);
        let ok_e = step_ok(e, cul, mh);
        let ok_w = step_ok(w, cul, mh);
        let ok_ne = step_ok(ne, cul, mh) && (ok_n || ok_e);
        let ok_se = step_ok(se, cul, mh) && (ok_s || ok_e);
        let ok_sw = step_ok(sw, cul, mh) && (ok_s || ok_w);
        let ok_nw = step_ok(nw, cul, mh) && (ok_n || ok_w);

        if tx == x && ty > y && ok_s {
            *step_slot = 56;
            y += 1;
        } else if tx == x && ty < y && ok_n {
            *step_slot = 50;
            y -= 1;
        } else if tx > x && ty < y && ok_ne {
            *step_slot = 51;
            x += 1;
            y -= 1;
        } else if tx > x && ty == y && ok_e {
            *step_slot = 54;
            x += 1;
        } else if tx > x && ty > y && ok_se {
            *step_slot = 57;
            x += 1;
            y += 1;
        } else if tx < x && ty > y && ok_sw {
            *step_slot = 55;
            x -= 1;
            y += 1;
        } else if tx < x && ty == y && ok_w {
            *step_slot = 52;
            x -= 1;
        } else if tx < x && ty < y && ok_nw {
            *step_slot = 49;
            x -= 1;
            y -= 1;
        } else if tx > x && ty < y && ok_e {
            *step_slot = 54;
            x += 1;
        } else if tx > x && ty < y && ok_n {
            *step_slot = 50;
            y -= 1;
        } else if tx > x && ty > y && ok_e {
            *step_slot = 54;
            x += 1;
        } else if tx > x && ty > y && ok_s {
            *step_slot = 56;
            y += 1;
        } else if tx < x && ty > y && ok_w {
            *step_slot = 52;
            x -= 1;
        } else if tx < x && ty > y && ok_s {
            *step_slot = 56;
            y += 1;
        } else if tx < x && ty < y && ok_w {
            *step_slot = 52;
            x -= 1;
        } else if tx < x && ty < y && ok_n {
            *step_slot = 50;
            y -= 1;
        } else {
            if tx == x + 1 || ty == y + 1 || tx == x - 1 || ty == y - 1 {
                *step_slot = 0;
                break;
            }
            if tx == x && ty > y && ok_se {
                *step_slot = 57;
                x += 1;
                y += 1;
            } else if tx == x && ty > y && ok_sw {
                *step_slot = 55;
                x -= 1;
                y += 1;
            } else if tx == x && ty < y && ok_ne {
                *step_slot = 51;
                x += 1;
                y -= 1;
            } else if tx == x && ty < y && ok_nw {
                *step_slot = 49;
                x -= 1;
                y -= 1;
            } else if tx < x && ty == y && ok_sw {
                *step_slot = 55;
                x -= 1;
                y += 1;
            } else if tx < x && ty == y && ok_nw {
                *step_slot = 49;
                x -= 1;
                y -= 1;
            } else if tx > x && ty == y && ok_se {
                *step_slot = 57;
                x += 1;
                y += 1;
            } else if tx > x && ty == y && ok_ne {
                *step_slot = 51;
                x += 1;
                y -= 1;
            } else {
                *step_slot = 0;
                break;
            }
        }
    }

    if last_x == x && last_y == y {
        return 0;
    }
    *target_x = x;
    *target_y = y;
    1
}
