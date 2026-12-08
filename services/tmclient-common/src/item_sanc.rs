//! Item refinement (`sanc`), dynamic effect queries, and effect mutators (`BaseItem.cpp`).
//!
//! Implements `BASE_GetItemSanc`, `BASE_GetSubGuild`, `BASE_GetItemTenColor`,
//! `BASE_GetItemColorEffect`, `BASE_GetItemAmount`, `BASE_SetItemAmount`,
//! `BASE_ClearItem`, `BASE_IsQuestStackItem`, `BASE_CanRefine`, `BASE_HasSancAdd`,
//! `BASE_GetSancEffValue`, `BASE_GetItemSancSuccess`, `BASE_GetEffectValue`,
//! `BASE_ChangeOrAddEffectValue`, and `BASE_RemoveEffect`.
//!
//! # Examples
//!
//! ```
//! use tmclient_common::effects::{EF_AMOUNT, EF_SANC, EF_UNIQUE};
//! use tmclient_common::item_sanc::{
//!     can_refine, get_item_amount, get_item_sanc, get_item_ten_color, set_item_amount,
//! };
//! use tmclient_common::types::{BonusEffect, Item};
//!
//! let mut sword = Item::empty();
//! sword.index = 801;
//! sword.effects[0] = BonusEffect { effect: EF_SANC as u8, value: 238 };
//! assert_eq!(get_item_sanc(&sword), 12);
//! assert_eq!(get_item_ten_color(&sword), 5);
//! assert!(can_refine(&sword));
//!
//! let mut ori = Item::empty();
//! ori.index = 413;
//! ori.effects[0] = BonusEffect { effect: EF_UNIQUE as u8, value: 1 };
//! set_item_amount(&mut ori, 10);
//! assert_eq!(get_item_amount(&ori), 10);
//! ```

use crate::effects::{EF_AMOUNT, EF_COLOR0, EF_COLOR9, EF_MAXCOL, EF_SANC, EF_STARTCOL, EF_UNIQUE};
use crate::types::{BonusEffect, Item};

/// Computes the effective refinement level (`+0..+15`) of `item` (`BASE_GetItemSanc`).
pub fn get_item_sanc(item: &Item) -> i32 {
    let idx = item.index;
    if (2330..2390).contains(&idx) || (3200..3300).contains(&idx) || (3980..4000).contains(&idx) {
        return 0;
    }

    let e0 = item.effects[0];
    let e1 = item.effects[1];
    let e2 = item.effects[2];
    let ef_sanc = EF_SANC as u8;

    let mut sanc: i32 = if e0.effect != ef_sanc && e1.effect != ef_sanc && e2.effect != ef_sanc {
        if (EF_STARTCOL..=EF_MAXCOL).contains(&e0.effect) {
            e0.value as i32
        } else if (EF_STARTCOL..=EF_MAXCOL).contains(&e1.effect) {
            e1.value as i32
        } else if (EF_STARTCOL..=EF_MAXCOL).contains(&e2.effect) {
            e2.value as i32
        } else {
            0
        }
    } else if e0.effect == ef_sanc {
        e0.value as i32
    } else if e1.effect == ef_sanc {
        e1.value as i32
    } else {
        e2.value as i32
    };

    if idx != 786 && idx != 1936 && idx != 1937 {
        if sanc < 230 {
            sanc %= 10;
        } else {
            sanc -= 220;
        }
        if (10..=35).contains(&sanc) {
            sanc = (sanc - 10) / 4 + 10;
        }
    }

    sanc
}

/// Extracts subguild index (`1..=3`, or `0` if none) from guild medal code (`BASE_GetSubGuild`).
#[inline]
pub const fn get_sub_guild(item_code: i32) -> i32 {
    if item_code >= 3 && item_code <= 8 {
        item_code % 3 + 1
    } else {
        0
    }
}

/// Returns the `+10..+15` tint color index (`5..=8`, or `0` for `<= +9`) (`BASE_GetItemTenColor`).
pub fn get_item_ten_color(item: &Item) -> u32 {
    if get_item_sanc(item) <= 9 {
        return 0;
    }

    let ef_sanc = EF_SANC as u8;
    let mut sanc: u8 = 0;
    for eff in &item.effects {
        if eff.effect == ef_sanc || (EF_STARTCOL..=EF_MAXCOL).contains(&eff.effect) {
            sanc = eff.value;
            break;
        }
    }

    (((sanc as i32) - 230) % 4 + 5) as u32
}

/// Returns the effect opcode carrying the item's refinement/dye color (`BASE_GetItemColorEffect`).
pub fn get_item_color_effect(item: &Item) -> i32 {
    let e0 = item.effects[0].effect;
    let e1 = item.effects[1].effect;
    let e2 = item.effects[2].effect;
    let ef_sanc = EF_SANC as u8;

    if e0 != ef_sanc && e1 != ef_sanc && e2 != ef_sanc {
        if (EF_STARTCOL..=EF_MAXCOL).contains(&e0) {
            e0 as i32
        } else if (EF_STARTCOL..=EF_MAXCOL).contains(&e1) {
            e1 as i32
        } else if (EF_STARTCOL..=EF_MAXCOL).contains(&e2) {
            e2 as i32
        } else {
            0
        }
    } else if e0 == ef_sanc {
        e0 as i32
    } else if e1 == ef_sanc {
        e1 as i32
    } else {
        e2 as i32
    }
}

/// Returns the first matching `cValue` for `effect` on `item`, or `0` (`BASE_GetEffectValue`).
#[inline]
pub fn get_effect_value(item: &Item, effect: i32) -> i32 {
    for slot in &item.effects {
        if (slot.effect as i32) == effect {
            return slot.value as i32;
        }
    }
    0
}

/// Returns the stack count (`EF_AMOUNT`) stored in `item` (`BASE_GetItemAmount`).
#[inline]
pub fn get_item_amount(item: &Item) -> i32 {
    get_effect_value(item, EF_AMOUNT as i32)
}

/// Updates an existing `effect` slot or inserts into the first empty slot (`BASE_ChangeOrAddEffectValue`).
pub fn change_or_add_effect_value(item: &mut Item, effect: i32, value: i32) {
    for slot in &mut item.effects {
        if (slot.effect as i32) == effect {
            slot.value = value as u8;
            return;
        }
    }
    for slot in &mut item.effects {
        if slot.effect == 0 {
            slot.effect = effect as u8;
            slot.value = value as u8;
            return;
        }
    }
}

/// Clears all slots matching `effect` on `item` (`BASE_RemoveEffect`).
pub fn remove_effect(item: &mut Item, effect: i32) {
    for slot in &mut item.effects {
        if (slot.effect as i32) == effect {
            slot.effect = 0;
            slot.value = 0;
        }
    }
}

/// Sets `EF_AMOUNT` on `item`, stripping `EF_UNIQUE` on Ori/Lac/dust items (`BASE_SetItemAmount`).
pub fn set_item_amount(item: &mut Item, amount: i32) {
    let idx = item.index;
    if idx == 419 || idx == 420 || idx == 412 || idx == 413 || (2390..=2418).contains(&idx) {
        remove_effect(item, EF_UNIQUE as i32);
    }
    change_or_add_effect_value(item, EF_AMOUNT as i32, amount);
}

/// Zeroes all 8 bytes of `item` (`BASE_ClearItem`).
#[inline]
pub fn clear_item(item: &mut Item) {
    *item = Item::empty();
}

/// Returns `true` if `index` is a stackable quest token (`BASE_IsQuestStackItem`).
#[inline]
pub const fn is_quest_stack_item(index: i16) -> bool {
    (index >= 4038 && index <= 4042) || (index >= 4117 && index <= 4122) || index == 4127
}

/// Returns `true` if `item` has an empty slot, `EF_SANC`, or `EF_COLOR0..=EF_COLOR9` (`BASE_CanRefine`).
#[inline]
pub fn can_refine(item: &Item) -> bool {
    let ef_sanc = EF_SANC as u8;
    item.effects
        .iter()
        .any(|e| e.effect == 0 || e.effect == ef_sanc || (EF_COLOR0..=EF_COLOR9).contains(&e.effect))
}

/// Returns `true` if `effect` encodes a refinement/color add (`EF_SANC` or `115..126`, `BASE_HasSancAdd`).
#[inline]
pub const fn has_sanc_add(effect: BonusEffect) -> bool {
    effect.effect == (EF_SANC as u8) || (effect.effect >= EF_STARTCOL && effect.effect < EF_MAXCOL)
}

/// Returns the raw `cValue` of the first sanc/color slot on `item` (`BASE_GetSancEffValue`).
#[inline]
pub fn get_sanc_eff_value(item: &Item) -> i32 {
    for eff in &item.effects {
        if has_sanc_add(*eff) {
            return eff.value as i32;
        }
    }
    0
}

/// Returns accumulated refinement failure bonus steps (`sanc / 10` when `<= 210`, `BASE_GetItemSancSuccess`).
pub fn get_item_sanc_success(item: &Item) -> i32 {
    let idx = item.index;
    if (2330..2390).contains(&idx) || (3200..3300).contains(&idx) || (3980..4000).contains(&idx) {
        return 0;
    }
    let sanc = get_sanc_eff_value(item);
    if sanc <= 210 { sanc / 10 } else { 0 }
}
