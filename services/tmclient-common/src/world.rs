//! Terrain attribute maps, distance metrics, skin/mount meshes, villages, and ground masks (`BaseWorld.cpp`).
//!
//! Includes both the Stage 2 per-tile [`apply_attribute_scalar`] and the Stage 3
//! row-hoisted 4-tile span [`apply_attribute`] kernel.
//!
//! # Examples
//!
//! ```
//! use tmclient_common::tables::DEFAULT_GUILD_ZONES;
//! use tmclient_common::world::{define_skin_mesh_type, get_distance, get_mount_scale, get_village};
//!
//! assert_eq!(define_skin_mesh_type(16), 20);
//! assert_eq!(get_mount_scale(28, 0), 1.45);
//! assert_eq!(get_distance(100, 100, 103, 104), 5);
//! assert_eq!(get_village(&DEFAULT_GUILD_ZONES, 2100, 2100), 0); // Armia
//! ```

use crate::tables::{DISTANCE_TABLE, GROUND_MASK};
use crate::types::{GuildZone, HeightGridInfo, MAX_GUILDZONE};

/// Stage 2 (`safe_rust`) per-tile implementation of `BASE_ApplyAttribute`.
pub fn apply_attribute_scalar(attribute: &[[i8; 1024]; 1024], grid: HeightGridInfo, height_buf: &mut [i8], size: i32) {
    if size <= 0 || grid.width <= 0 {
        return;
    }
    let width = grid.width as usize;
    let end_x = size + grid.pos_x;
    let end_y = size + grid.pos_y;

    for y in grid.pos_y..end_y {
        let row_base = ((y - grid.pos_y) as usize) * width;
        for x in grid.pos_x..end_x {
            let attr = attribute[((y >> 2) & 0x3FF) as usize][((x >> 2) & 0x3FF) as usize];
            if (attr & 2) != 0 {
                let idx = row_base + (x - grid.pos_x) as usize;
                if idx < height_buf.len() {
                    height_buf[idx] = 127;
                }
            }
        }
    }
}

/// Stage 3 (`soa_simd`) row-hoisted 4-tile span `BASE_ApplyAttribute`.
///
/// Hoists the `y >> 2` row lookup outside the horizontal loop and fills aligned 4-byte
/// spans via `slice::fill(127)` whenever an attribute cell has bit `2` set, cutting
/// attribute table loads and bitmask branches by `4x`.
pub fn apply_attribute(attribute: &[[i8; 1024]; 1024], grid: HeightGridInfo, height_buf: &mut [i8], size: i32) {
    if size <= 0 || grid.width <= 0 {
        return;
    }
    let sz = size as usize;
    let width = grid.width as usize;

    for dy in 0..sz {
        let y = grid.pos_y + dy as i32;
        let row_start = dy * width;
        let row_end = (row_start + sz).min(height_buf.len());
        if row_start >= row_end {
            break;
        }
        let dst_row = &mut height_buf[row_start..row_end];
        let attr_row = &attribute[((y >> 2) & 0x3FF) as usize];

        let mut dx = 0usize;
        let len = dst_row.len();
        while dx < len {
            let x = grid.pos_x + dx as i32;
            let step = (4 - ((x & 3) as usize)).min(len - dx);
            if (attr_row[((x >> 2) & 0x3FF) as usize] & 2) != 0 {
                dst_row[dx..(dx + step)].fill(127);
            }
            dx += step;
        }
    }
}

/// Maps character/item class ID to 3D skin-mesh category (`BASE_DefineSkinMeshType`).
pub const fn define_skin_mesh_type(class: i32) -> i32 {
    match class {
        1 | 4 | 34 | 36 | 39 | 40 | 60 | 63 => 0,
        2 | 8 | 37 | 38 | 61 => 1,
        16 => 20,
        17 => 21,
        18 => 22,
        19 => 23,
        20 => 24,
        21 | 25 => 2,
        22 => 25,
        23 => 26,
        24 => 27,
        26 => 3,
        27 => 28,
        28 | 35 => 29,
        29 => 6,
        30 => 4,
        31 => 32,
        32 => 7,
        33 => 8,
        41 => 69,
        42 => 30,
        43 => 31,
        44 => 33,
        45 => 23,
        46 => 11,
        47 => 35,
        48 => 34,
        49 => 36,
        50 => 37,
        51 => 38,
        52 => 39,
        53 => 40,
        54 => 9,
        55 => 10,
        56 => 41,
        57 => 12,
        58 => 42,
        59 => 43,
        62 => 5,
        64 => 44,
        66 => 45,
        67 => 46,
        68 => 47,
        69 => 48,
        70 => 53,
        71 => 54,
        72 => 55,
        73 => 56,
        74 => 57,
        _ => 0,
    }
}

/// Returns the 3D render scale factor for a mount (`BASE_GetMountScale`).
#[inline]
pub const fn get_mount_scale(skin_mesh_type: i32, mesh_index: i32) -> f32 {
    if skin_mesh_type == 28 {
        1.45
    } else if skin_mesh_type == 25 && mesh_index == 1 {
        1.4
    } else if skin_mesh_type == 20 && mesh_index == 7 {
        0.6
    } else if (skin_mesh_type == 20 && mesh_index == 0) || (skin_mesh_type == 29 && mesh_index == 4) {
        1.3
    } else {
        1.0
    }
}

/// Computes discrete WYD grid distance between `(x1, y1)` and `(x2, y2)` (`BASE_GetDistance`).
#[inline]
pub const fn get_distance(x1: i32, y1: i32, x2: i32, y2: i32) -> i32 {
    let dx = if x1 <= x2 { x2 - x1 } else { x1 - x2 };
    let dy = if y1 <= y2 { y2 - y1 } else { y1 - y2 };
    if dx <= 6 && dy <= 6 {
        DISTANCE_TABLE[dy as usize][dx as usize]
    } else if dx <= dy {
        dy + 1
    } else {
        dx + 1
    }
}

/// Returns the guild zone index (`0..5`), or `5` (`MAX_GUILDZONE`) if outside all villages (`BASE_GetVillage`).
#[inline]
pub fn get_village(zones: &[GuildZone; MAX_GUILDZONE], x: i32, y: i32) -> i32 {
    for (i, z) in zones.iter().enumerate() {
        if x >= z.vx1 && x <= z.vx2 && y >= z.vy1 && y <= z.vy2 {
            return i as i32;
        }
    }
    MAX_GUILDZONE as i32
}

/// Queries `g_pAttribute` with legacy `x in 0..=4096, y >= 0` domain behavior (`BASE_GetAttribute`).
#[inline]
pub const fn get_attribute(attribute: &[[i8; 1024]; 1024], x: i32, y: i32) -> i8 {
    if x >= 0 && x <= 4096 && y >= 0 {
        attribute[((y / 4) as usize) & 1023][((x / 4) as usize) & 1023]
    } else {
        0
    }
}

/// Queries `g_pAttribute` with safe non-negative wrap modulo `1024` (`BASE_GetAttr`).
#[inline]
pub const fn get_attr(attribute: &[[i8; 1024]; 1024], nx: i32, ny: i32) -> i8 {
    if nx < 0 || ny < 0 {
        return 0;
    }
    attribute[((ny / 4) % 1024) as usize][((nx / 4) % 1024) as usize]
}

/// Checks whether `(nx, ny)` lies inside a low/PK attribute zone (`g_pAttribute < 0`, `BASE_IsInLowZone`).
/// Returns `None` if `(nx / 4, ny / 4)` is outside `0..1024`.
#[inline]
pub const fn check_low_zone(attribute: &[[i8; 1024]; 1024], nx: i32, ny: i32) -> Option<bool> {
    let nx4 = nx / 4;
    let ny4 = ny / 4;
    if nx4 >= 0 && nx4 < 1024 && ny4 >= 0 && ny4 < 1024 {
        Some(attribute[ny4 as usize][nx4 as usize] < 0)
    } else {
        None
    }
}

/// Sets bit `pos` inside `bytes` (`BASE_SetBit`), safely ignoring out-of-range bit indices.
#[inline]
pub fn set_bit(bytes: &mut [u8], pos: i32) {
    if pos < 0 {
        return;
    }
    let idx = (pos as usize) / 8;
    if idx < bytes.len() {
        bytes[idx] |= 1u8 << ((pos as u32) % 8);
    }
}

/// Stamps a `6x6` obstacle height footprint from [`GROUND_MASK`] onto `height_buf` (`BASE_UpdateItem2`).
#[allow(clippy::too_many_arguments)]
pub fn update_item2(
    mask_idx: i32,
    _current_state: i32,
    _next_state: i32,
    xx: i32,
    yy: i32,
    grid: HeightGridInfo,
    height_buf: &mut [i8],
    rotate: i32,
    height_val: i32,
) -> i32 {
    if !(0..10).contains(&mask_idx) || !(0..4).contains(&rotate) || grid.width <= 0 {
        return 0;
    }
    let mask = &GROUND_MASK[mask_idx as usize][rotate as usize];
    let width = grid.width as usize;

    for (y, row) in mask.iter().enumerate() {
        for (x, &cell) in row.iter().enumerate() {
            let xp = xx + x as i32 - 2;
            let yp = yy + y as i32 - 2;
            let lx = xp - grid.pos_x;
            let ly = yp - grid.pos_y;
            if lx < 1 || ly < 1 || lx > grid.width - 2 || ly > grid.height - 2 {
                break;
            }
            if cell != 0 {
                let idx = (lx as usize) + width * (ly as usize);
                if idx < height_buf.len() {
                    height_buf[idx] = height_val as i8;
                }
            }
        }
    }

    1
}
