//! Tooltip rarity color grading and 3D armor/weapon mesh index resolution (`BaseItem.cpp`).
//!
//! Implements `BASE_GetColorCount`, `BASE_GetOptionColor`, `BASE_GetItemColor`, and
//! `BASE_GetMeshIndex`.
//!
//! # Examples
//!
//! ```
//! use tmclient_common::item_color::{get_color_count, get_option_color};
//!
//! assert_eq!(get_color_count(0xFFAA_AAFF), 1);
//! assert_eq!(get_color_count(0xFFFF_AA00), 4);
//! assert_eq!(get_option_color(64, 2, 60), 0xFFFF_AA00);
//! ```

use crate::effects::{EF_CLASS, EF_POS};
use crate::item_ability::{
    get_bonus_item_ability, get_bonus_item_ability_nosanc, get_item_ability, get_item_ability_nosanc,
};
use crate::item_soa::ItemTableSoA;
use crate::tables::EF_PARAM_ORDER;
use crate::types::{Item, ItemListEntry, MAX_ITEMLIST};

/// Default base blue-violet tooltip color (`0xFFAAAAFF`).
pub const COLOR_BASE_BLUE: u32 = 0xFFAA_AAFF;
/// Green option tier color (`0xFF99EE99`).
pub const COLOR_GREEN: u32 = 0xFF99_EE99;
/// Pale yellow high-roll option tier color (`0xFFFFFFAA`).
pub const COLOR_YELLOW: u32 = 0xFFFF_FFAA;
/// Gold top-roll option tier color (`0xFFFFAA00`).
pub const COLOR_GOLD: u32 = 0xFFFF_AA00;

/// Maps an `AARRGGBB` item tooltip color to its priority rank (`1..=4`, or `0`, `BASE_GetColorCount`).
#[inline]
pub const fn get_color_count(color: u32) -> i32 {
    match color {
        COLOR_BASE_BLUE => 1,
        COLOR_GREEN => 2,
        COLOR_YELLOW => 3,
        COLOR_GOLD => 4,
        _ => 0,
    }
}

/// Evaluates the tooltip highlight color for `(n_pos, param, value)` (`BASE_GetOptionColor`).
pub const fn get_option_color(n_pos: i32, param: u32, value: i32) -> u32 {
    if n_pos >= 64 {
        if n_pos != 64 && n_pos != 128 && n_pos != 192 {
            return COLOR_GREEN;
        }
        match param {
            2 | 73 | 67 => {
                if value < 45 {
                    COLOR_GREEN
                } else if value > 54 {
                    COLOR_GOLD
                } else {
                    COLOR_YELLOW
                }
            }
            60 | 68 => {
                if value < 20 {
                    COLOR_GREEN
                } else if value > 24 {
                    COLOR_GOLD
                } else {
                    COLOR_YELLOW
                }
            }
            26 | 74 => {
                if value < 21 {
                    COLOR_GREEN
                } else if value > 24 {
                    COLOR_GOLD
                } else {
                    COLOR_YELLOW
                }
            }
            _ => COLOR_GREEN,
        }
    } else {
        match param {
            60 | 68 => {
                if n_pos == 2 {
                    if value < 12 {
                        COLOR_GREEN
                    } else if value > 14 {
                        COLOR_GOLD
                    } else {
                        COLOR_YELLOW
                    }
                } else if value >= 6 {
                    if value == 6 { COLOR_YELLOW } else { COLOR_GOLD }
                } else {
                    COLOR_GREEN
                }
            }
            42 | 71 => {
                if value < 50 {
                    COLOR_GREEN
                } else if value >= 60 {
                    COLOR_GOLD
                } else {
                    COLOR_YELLOW
                }
            }
            26 | 74 => {
                if value < 12 {
                    COLOR_GREEN
                } else if value == 12 {
                    COLOR_YELLOW
                } else {
                    COLOR_GOLD
                }
            }
            3 | 53 | 72 => {
                let threshold = if n_pos == 16 { 30 } else { 15 };
                if value < threshold {
                    COLOR_GREEN
                } else if value == threshold {
                    COLOR_YELLOW
                } else {
                    COLOR_GOLD
                }
            }
            2 | 73 | 67 => {
                if n_pos == 32 {
                    if value < 24 {
                        COLOR_GREEN
                    } else if value > 30 {
                        COLOR_GOLD
                    } else {
                        COLOR_YELLOW
                    }
                } else if value < 18 {
                    COLOR_GREEN
                } else if value == 18 {
                    COLOR_YELLOW
                } else {
                    COLOR_GOLD
                }
            }
            4 | 45 | 69 => {
                if value < 40 {
                    COLOR_GREEN
                } else if value == 40 {
                    COLOR_YELLOW
                } else {
                    COLOR_GOLD
                }
            }
            _ => COLOR_GREEN,
        }
    }
}

/// Evaluates the item's overall name/tooltip color across all 49 `dwEFParam` attributes (`BASE_GetItemColor`).
///
/// This is the direct AoS port used in Stage 2 (`safe_rust`); see [`get_item_color_soa`]
/// for the hoisted-`EF_POS` + `u128`-bitmask SoA implementation.
pub fn get_item_color(items: &[ItemListEntry], item: Option<&Item>) -> u32 {
    let Some(item) = item else {
        return COLOR_GREEN;
    };

    let mut color = COLOR_BASE_BLUE;
    let mut max_parm: u32 = 0;

    for &raw_parm in &EF_PARAM_ORDER {
        let parm = match raw_parm {
            45 => 69,
            46 => 70,
            other => other,
        };
        let n_pos = get_item_ability(items, item, EF_POS);
        let (val2, val3) = if parm == 42 || parm == 53 || (n_pos == 32 && parm == 2) {
            (
                get_item_ability(items, item, parm as i8),
                get_item_ability_nosanc(items, item, parm as i8),
            )
        } else {
            (
                get_bonus_item_ability(items, item, parm as i8),
                get_bonus_item_ability_nosanc(item, parm as i8),
            )
        };
        let temp_color = get_option_color(n_pos, parm, val3);

        if max_parm != 0 && (max_parm as u8 as u32) == parm {
            color = get_option_color(n_pos, parm, val2);
        } else if val3 != 0 && get_color_count(color) < get_color_count(temp_color) {
            max_parm = parm;
            color = temp_color;
        }
    }

    color
}

/// Resolves the 3D mesh ID for item `index` (`BASE_GetMeshIndex`), safely guarding bounds.
pub fn get_mesh_index(items: &[ItemListEntry], index: i16) -> i32 {
    if index < 0 || (index as usize) >= MAX_ITEMLIST || (index as usize) >= items.len() {
        return 0;
    }
    let idx = index as usize;
    let mut item = Item::empty();
    item.index = index;

    let mut n_pos = get_item_ability(items, &item, EF_POS);
    let n_class_type = get_item_ability(items, &item, EF_CLASS);
    let mesh = items[idx].index_mesh as i32;

    if (40..50).contains(&mesh) && (n_pos & (4 | 8 | 0x10 | 0x20)) != 0 {
        if mesh == 40 {
            return 0;
        }
        let class_idx = match n_class_type {
            1 => 0,
            4 => 1,
            2 => 2,
            8 => 3,
            _ => 0,
        };
        if (n_pos & 4) != 0 {
            n_pos = 0;
        } else if (n_pos & 8) != 0 {
            n_pos = 1;
        } else if (n_pos & 0x10) != 0 {
            n_pos = 2;
        } else if (n_pos & 0x20) != 0 {
            n_pos = 3;
        }
        return n_pos + 4 * (mesh + class_idx - 41) + 1401;
    }

    let class_idx = match n_class_type {
        1 => 0,
        2 => 200,
        4 => 20,
        8 => 220,
        _ => 0,
    };

    if n_class_type <= 8 {
        if (n_pos & 2) != 0 {
            return mesh + class_idx + 1001;
        }
        if (n_pos & 4) != 0 {
            return mesh + class_idx + 1041;
        }
        if (n_pos & 8) != 0 {
            return mesh + class_idx + 1081;
        }
        if (n_pos & 0x10) != 0 {
            return mesh + class_idx + 1121;
        }
        if (n_pos & 0x20) != 0 {
            return mesh + class_idx + 1161;
        }
    }

    mesh
}

/// Hoisted-`EF_POS` + dynamic `u128` bitmask `BASE_GetItemColor` over [`ItemTableSoA`].
pub fn get_item_color_soa(soa: &ItemTableSoA, item: Option<&Item>) -> u32 {
    let Some(item) = item else {
        return COLOR_GREEN;
    };

    let n_pos = soa.get_item_ability(item, EF_POS);
    let mut dyn_mask = 0u128;
    for eff in &item.effects {
        if eff.effect < 128 {
            dyn_mask |= 1u128 << (eff.effect as u32);
        }
    }

    let mut color = COLOR_BASE_BLUE;
    let mut max_parm: u32 = 0;

    for &raw_parm in &EF_PARAM_ORDER {
        let parm = match raw_parm {
            45 => 69,
            46 => 70,
            other => other,
        };

        if parm == 42 || parm == 53 || (n_pos == 32 && parm == 2) {
            let val2 = soa.get_item_ability(item, parm as i8);
            let val3 = soa.get_item_ability_nosanc(item, parm as i8);
            let temp_color = get_option_color(n_pos, parm, val3);
            if max_parm != 0 && (max_parm as u8 as u32) == parm {
                color = get_option_color(n_pos, parm, val2);
            } else if val3 != 0 && get_color_count(color) < get_color_count(temp_color) {
                max_parm = parm;
                color = temp_color;
            }
        } else {
            if (dyn_mask & (1u128 << parm)) == 0 {
                if max_parm != 0 && (max_parm as u8 as u32) == parm {
                    color = get_option_color(n_pos, parm, 0);
                }
                continue;
            }
            let val2 = soa.get_bonus_item_ability(item, parm as i8);
            let val3 = get_bonus_item_ability_nosanc(item, parm as i8);
            let temp_color = get_option_color(n_pos, parm, val3);
            if max_parm != 0 && (max_parm as u8 as u32) == parm {
                color = get_option_color(n_pos, parm, val2);
            } else if val3 != 0 && get_color_count(color) < get_color_count(temp_color) {
                max_parm = parm;
                color = temp_color;
            }
        }
    }

    color
}

/// SoA-accelerated `BASE_GetMeshIndex`.
pub fn get_mesh_index_soa(soa: &ItemTableSoA, index: i16) -> i32 {
    if index < 0 || (index as usize) >= MAX_ITEMLIST || (index as usize) >= soa.meta.len() {
        return 0;
    }
    let idx = index as usize;
    let mut item = Item::empty();
    item.index = index;

    let mut n_pos = soa.get_item_ability(&item, EF_POS);
    let n_class_type = soa.get_item_ability(&item, EF_CLASS);
    let mesh = soa.meta[idx].index_mesh as i32;

    if (40..50).contains(&mesh) && (n_pos & (4 | 8 | 0x10 | 0x20)) != 0 {
        if mesh == 40 {
            return 0;
        }
        let class_idx = match n_class_type {
            1 => 0,
            4 => 1,
            2 => 2,
            8 => 3,
            _ => 0,
        };
        if (n_pos & 4) != 0 {
            n_pos = 0;
        } else if (n_pos & 8) != 0 {
            n_pos = 1;
        } else if (n_pos & 0x10) != 0 {
            n_pos = 2;
        } else if (n_pos & 0x20) != 0 {
            n_pos = 3;
        }
        return n_pos + 4 * (mesh + class_idx - 41) + 1401;
    }

    let class_idx = match n_class_type {
        1 => 0,
        2 => 200,
        4 => 20,
        8 => 220,
        _ => 0,
    };
    if n_class_type <= 8 {
        if (n_pos & 2) != 0 {
            return mesh + class_idx + 1001;
        }
        if (n_pos & 4) != 0 {
            return mesh + class_idx + 1041;
        }
        if (n_pos & 8) != 0 {
            return mesh + class_idx + 1081;
        }
        if (n_pos & 0x10) != 0 {
            return mesh + class_idx + 1121;
        }
        if (n_pos & 0x20) != 0 {
            return mesh + class_idx + 1161;
        }
    }
    mesh
}
