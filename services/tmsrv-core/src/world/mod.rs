//! World zone predicates, Chebyshev distance, and fixed `MSG_Action` destination decoding.

pub mod attribute_io;
pub mod grid;
pub mod item_grid;
pub mod teleport;
pub mod terrain;

use crate::tables::{DISTANCE_TABLE, GUILD_ZONES, MAX_GUILDZONE, MAX_ROUTE};

/// Returns the town index (`0..=4`) containing `(x, y)`, or `5` outside cities (`BASE_GetVillage`).
///
/// ```rust
/// use tmsrv_core::world::get_village;
/// assert_eq!(get_village(2100, 2100), 0); // Armia
/// assert_eq!(get_village(100, 100), 5);
/// ```
#[must_use]
#[inline]
pub fn get_village(x: i32, y: i32) -> i32 {
    for (i, z) in GUILD_ZONES.iter().enumerate() {
        if x >= z.vx1 && x <= z.vx2 && y >= z.vy1 && y <= z.vy2 {
            return i as i32;
        }
    }
    MAX_GUILDZONE as i32
}

/// Returns the guild zone index (`0..=4`) containing `(x, y)`, or `5` outside guild zones (`BASE_GetGuild`).
#[must_use]
#[inline]
pub fn get_guild_zone(x: i32, y: i32) -> i32 {
    get_village(x, y)
}

/// Returns the arena index (`0..=4`) containing `(x, y)`, or `5` outside arenas (`BASE_GetArena`).
#[must_use]
#[inline]
pub fn get_arena(x: i32, y: i32) -> i32 {
    for (i, z) in GUILD_ZONES.iter().enumerate() {
        if x >= z.ax1 && x <= z.ax2 && y >= z.ay1 && y <= z.ay2 {
            return i as i32;
        }
    }
    MAX_GUILDZONE as i32
}

/// Maps `GuildLevel` (`3..=8`) to subguild slot `1..=3`, or `0` (`BASE_GetSubGuild`).
#[must_use]
#[inline]
pub const fn get_sub_guild(guild_level: i32) -> i32 {
    if guild_level >= 3 && guild_level <= 8 {
        guild_level % 3 + 1
    } else {
        0
    }
}

/// Computes Chebyshev-calibrated distance matching `Basedef.cpp::BASE_GetDistance`.
#[must_use]
#[inline]
pub fn get_distance(x1: i32, y1: i32, x2: i32, y2: i32) -> i32 {
    let dx = (x1 - x2).abs();
    let dy = (y1 - y2).abs();
    if dx <= 6 && dy <= 6 {
        return DISTANCE_TABLE[dy as usize][dx as usize];
    }
    dx.max(dy) + 1
}

/// Computes final `(dest_x, dest_y)` from start `(pos_x, pos_y)` and ASCII numpad `route` steps (`'1'..'9'`).
///
/// Fixes the C++ operator precedence bug in `BaseCombat.cpp:1830-1865` where `*x++` / `*y++`
/// incremented the pointers instead of the coordinate values.
///
/// ```rust
/// use tmsrv_core::world::get_dest_by_action;
/// let mut r = [0u8; 24];
/// r[..3].copy_from_slice(b"69\x00");
/// assert_eq!(get_dest_by_action(2100, 2100, &r), (2102, 2099));
/// ```
#[must_use]
pub fn get_dest_by_action(pos_x: u16, pos_y: u16, route: &[u8]) -> (u16, u16) {
    let mut x = pos_x;
    let mut y = pos_y;
    for &step in route.iter().take(MAX_ROUTE) {
        if step == 0 {
            break;
        }
        match step {
            b'6' => x = x.saturating_add(1),
            b'4' => x = x.saturating_sub(1),
            b'8' => y = y.saturating_sub(1),
            b'2' => y = y.saturating_add(1),
            b'9' => {
                x = x.saturating_add(1);
                y = y.saturating_sub(1);
            }
            b'3' => {
                x = x.saturating_add(1);
                y = y.saturating_add(1);
            }
            b'7' => {
                x = x.saturating_sub(1);
                y = y.saturating_sub(1);
            }
            b'1' => {
                x = x.saturating_sub(1);
                y = y.saturating_add(1);
            }
            _ => {}
        }
    }
    (x, y)
}
