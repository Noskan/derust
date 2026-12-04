//! Item refinement (sanctification), dye gem encoding, and mount growth rates (`BaseItem.cpp`).

use dbsrv_core::protocol::types::Item;

use crate::tables::REF_10;
use crate::tables::effects::EF_SANC;
use crate::tables::item_tables::{SANC_RATE, SUCCESS_RATE};

/// Returns `true` when effect ID encodes sanctification (`EF_SANC` or dye `115..=125`).
#[must_use]
#[inline]
pub const fn has_sanc_add(effect: u8) -> bool {
    effect == EF_SANC || (effect >= 115 && effect < 126)
}

/// Raw byte value of the first sanctification-carrying effect slot, or `0`.
#[must_use]
#[inline]
pub fn get_sanc_eff_value(item: &Item) -> i32 {
    for ef in &item.effects {
        if has_sanc_add(ef.effect) {
            return i32::from(ef.value);
        }
    }
    0
}

/// Extracts effective refinement tier (`0..=16`) from `EF_SANC` or dye slots (`BaseItem.cpp:778`).
#[must_use]
pub fn get_item_sanc(item: &Item) -> i32 {
    let idx = item.index;
    if (2330..2390).contains(&idx) || (3200..3300).contains(&idx) || (3980..4000).contains(&idx) {
        return 0;
    }
    let mut sanc = if item.effects[0].effect == EF_SANC {
        i32::from(item.effects[0].value)
    } else if item.effects[1].effect == EF_SANC {
        i32::from(item.effects[1].value)
    } else if item.effects[2].effect == EF_SANC {
        i32::from(item.effects[2].value)
    } else if (115..=126).contains(&item.effects[0].effect) {
        i32::from(item.effects[0].value)
    } else if (115..=126).contains(&item.effects[1].effect) {
        i32::from(item.effects[1].value)
    } else if (115..=126).contains(&item.effects[2].effect) {
        i32::from(item.effects[2].value)
    } else {
        0
    };

    if idx != 786 && idx != 1936 && idx != 1937 {
        sanc = if sanc < 230 { sanc % 10 } else { sanc - 220 };
        if (10..=35).contains(&sanc) {
            sanc = (sanc - 10) / 4 + 10;
        }
    }
    sanc
}

/// Returns celestial gem color variant (`0..=3`), `0` for mounts, or `-1` below `+10` (`BaseItem.cpp:829`).
#[must_use]
pub fn get_item_gem(item: &Item) -> i32 {
    if item.index >= 2330 && item.index < 2390 {
        return 0;
    }
    let sanc = if (116..=125).contains(&item.effects[0].effect) {
        i32::from(item.effects[0].value)
    } else if (116..=125).contains(&item.effects[1].effect) {
        i32::from(item.effects[1].value)
    } else if (116..=125).contains(&item.effects[2].effect) {
        i32::from(item.effects[2].value)
    } else if item.effects[0].effect == EF_SANC {
        i32::from(item.effects[0].value)
    } else if item.effects[1].effect == EF_SANC {
        i32::from(item.effects[1].value)
    } else if item.effects[2].effect == EF_SANC {
        i32::from(item.effects[2].value)
    } else {
        0
    };

    if sanc < 230 {
        return -1;
    }
    (sanc - 230) % 4
}

/// Accumulated retry bonus (`value / 10`, up to `21`) embedded in `EF_SANC` (`BaseItem.cpp:882`).
#[must_use]
pub fn get_item_sanc_success(item: &Item) -> i32 {
    let idx = item.index;
    if (2330..2390).contains(&idx) || (3200..3300).contains(&idx) || (3980..4000).contains(&idx) {
        return 0;
    }
    let sanc = get_sanc_eff_value(item);
    if sanc <= 210 { sanc / 10 } else { 0 }
}

/// Computes refinement success probability using an explicit `SancRate` table (`BaseItem.cpp::BASE_GetSuccessRate`).
#[must_use]
pub fn get_success_rate_with(item: &Item, ori_lacto: i32, sanc_rate: &[[i32; 12]; 3]) -> i32 {
    if item.index >= 2330 && item.index < 2390 {
        return 0;
    }
    if !(0..=2).contains(&ori_lacto) {
        return 0;
    }
    let mut sanc = get_item_sanc(item);
    if sanc == REF_10 && ori_lacto != 2 {
        return 15;
    }
    if sanc == REF_10 && ori_lacto == 2 {
        return 100;
    }
    sanc %= 10;
    let succ = get_item_sanc_success(item);
    let rate = sanc_rate[ori_lacto as usize][(sanc + 1) as usize] + succ * SUCCESS_RATE[(sanc + 1) as usize];
    if ori_lacto == 2 { 100 } else { rate }
}

/// Computes refinement success probability using default `SANC_RATE` (`BaseItem.cpp::BASE_GetSuccessRate`).
#[must_use]
pub fn get_success_rate(item: &Item, ori_lacto: i32) -> i32 {
    get_success_rate_with(item, ori_lacto, &SANC_RATE)
}

/// Mount growth success rate for items `2360..2390` using an explicit `SancRate` table (`BaseItem.cpp::BASE_GetGrowthRate`).
///
/// Guards level >= 120 (`sanc >= 12`), fixing out-of-bounds read past `SANC_RATE[2][12]`.
#[must_use]
pub fn get_growth_rate_with(item: &Item, sanc_rate: &[[i32; 12]; 3]) -> i32 {
    if item.index < 2360 || item.index >= 2390 {
        return 0;
    }
    let tier = i32::from(item.effects[1].effect) / 10;
    if tier >= 12 {
        return 0;
    }
    sanc_rate[2][tier as usize]
}

/// Mount growth success rate for items `2360..2390` using default `SANC_RATE` (`BaseItem.cpp::BASE_GetGrowthRate`).
#[must_use]
pub fn get_growth_rate(item: &Item) -> i32 {
    get_growth_rate_with(item, &SANC_RATE)
}

/// Encodes refinement tier (`0..=15`) and retry/gem value onto existing `EF_SANC` or dye slot.
pub fn set_item_sanc(dest: &mut Item, mut sanc: i32, mut success: i32) -> bool {
    if !(0..=15).contains(&sanc) {
        sanc = 0;
    }
    success = success.clamp(0, 20);
    let encoded = match sanc {
        10 => 230 + success,
        11 => 234 + success,
        12 => 238 + success,
        13 => 242 + success,
        14 => 246 + success,
        15 => 250 + success,
        _ => sanc + 10 * success,
    } as u8;

    for ef in &mut dest.effects {
        if ef.effect == EF_SANC || (116..=125).contains(&ef.effect) {
            ef.value = encoded;
            return true;
        }
    }
    false
}
