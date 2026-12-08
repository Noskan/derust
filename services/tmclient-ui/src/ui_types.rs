//! Core UI-layer value types wrapping [`tmclient_common::types::Mob`] with HUD-only
//! display fields (`mob_name`, `exp`, `coin`, bonus pools, resists) and affect entries.

use tmclient_common::types::Mob;

/// Safe Rust representation of `STRUCT_AFFECT` (`8` bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AffectEntry {
    pub affect_type: u8,
    pub level: u8,
    pub value: u16,
    pub time: u32,
}

/// Complete character snapshot consumed by HUD, Chat, Coin/Trade, Controls, and MsgBox reducers.
#[derive(Clone, Debug, Default)]
pub struct HudMobState {
    pub mob: Mob,
    pub mob_name: [u8; 16],
    pub exp: i64,
    pub coin: i32,
    pub score_bonus: i16,
    pub special_bonus: i16,
    pub skill_bonus: i16,
    pub resist: [i16; 4],
}

/// Queries a flat `1024 * 1024` `AttributeMap.dat` slice safely (`BASE_GetAttr`).
///
/// # Examples
///
/// ```
/// use tmclient_ui::ui_types::query_attr_flat;
/// let mut map = vec![0_u8; 1024 * 1024];
/// map[10 * 1024 + 20] = 0x10;
/// assert_eq!(query_attr_flat(&map, 80, 40), 0x10);
/// assert_eq!(query_attr_flat(&map, -4, 40), 0);
/// ```
#[must_use]
#[inline]
pub fn query_attr_flat(attr_map: &[u8], nx: i32, ny: i32) -> u8 {
    if nx < 0 || ny < 0 || attr_map.len() < 1024 * 1024 {
        return 0;
    }
    let x = ((nx / 4) % 1024) as usize;
    let y = ((ny / 4) % 1024) as usize;
    attr_map[y * 1024 + x]
}
