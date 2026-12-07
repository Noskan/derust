//! Array-of-Structs (AoS) item ability evaluation engine (`BaseItem.cpp`).
//!
//! Implements the five core item stat functions:
//! - [`get_item_ability`] (`BASE_GetItemAbility`)
//! - [`get_static_item_ability`] (`BASE_GetStaticItemAbility`)
//! - [`get_bonus_item_ability`] (`BASE_GetBonusItemAbility`)
//! - [`get_bonus_item_ability_nosanc`] (`BASE_GetBonusItemAbilityNosanc`)
//! - [`get_item_ability_nosanc`] (`BASE_GetItemAbilityNosanc`)
//!
//! # Examples
//!
//! ```
//! use tmclient_common::effects::{EF_DAMAGE, EF_SANC};
//! use tmclient_common::item_ability::get_item_ability;
//! use tmclient_common::types::{BonusEffect, Item, ItemListEntry, MAX_ITEMLIST, StaticEffect};
//!
//! let mut table = vec![ItemListEntry::default(); MAX_ITEMLIST];
//! table[100].effects[0] = StaticEffect { effect: EF_DAMAGE as i16, value: 50 };
//! table[100].pos = 64;
//!
//! let mut weapon = Item::empty();
//! weapon.index = 100;
//! weapon.effects[0] = BonusEffect { effect: EF_DAMAGE as u8, value: 30 };
//! weapon.effects[1] = BonusEffect { effect: EF_SANC as u8, value: 9 };
//! assert_eq!(get_item_ability(&table, &weapon, EF_DAMAGE), 152);
//! ```

use crate::effects::*;
use crate::item_rules::{
    eval_mount_range1, eval_mount_range2, is_excluded_from_bonus_sanc, is_excluded_from_full_sanc,
    is_excluded_from_static_sanc, remap_unique_ability_type, scale_by_sanc,
};
use crate::item_sanc::get_item_sanc;
use crate::raw_view::ItemSource;
use crate::types::{Item, ItemListEntry, MAX_ITEMLIST};

/// Generic `BASE_GetItemAbility` over any [`ItemSource`].
pub fn get_item_ability_src<S: ItemSource + ?Sized>(items: &S, item: &Item, ty: i8) -> i32 {
    let idx = item.index as i32;
    if idx <= 0 || idx >= MAX_ITEMLIST as i32 {
        return 0;
    }
    let Some(entry) = items.item_entry(idx as usize) else {
        return 0;
    };
    let n_unique = entry.unique as i32;
    let n_pos = entry.pos as i32;

    if (ty == EF_DAMAGEADD || ty == EF_MAGICADD) && !(41..=50).contains(&n_unique) {
        return 0;
    }

    let ty = remap_unique_ability_type(item, n_pos, ty);
    let mut value: i32 = match ty {
        EF_LEVEL => entry.req_lvl as i32,
        EF_REQ_STR => entry.req_str as i32,
        EF_REQ_INT => entry.req_int as i32,
        EF_REQ_DEX => entry.req_dex as i32,
        EF_REQ_CON => entry.req_con as i32,
        EF_POS => n_pos,
        _ => 0,
    };

    if ty != EF_INCUBATE {
        let ty_i16 = ty as i16;
        for eff in &entry.effects {
            if eff.effect == ty_i16 || (eff.effect == EF_HPADD as i16 && ty == EF_HPADD2) {
                let mut tv = eff.value as i32;
                if ty == EF_ATTSPEED && tv == 1 {
                    tv = 10;
                }
                value += tv;
            }
        }
    }

    if (2330..2390).contains(&item.index) {
        return eval_mount_range1(item, ty, value);
    }
    if (3980..4000).contains(&item.index) {
        return eval_mount_range2(item.index as usize, ty, value);
    }

    let ty_i32 = ty as i32;
    for eff in &item.effects {
        if (eff.effect as i32) == ty_i32 {
            let mut tv = eff.value as i32;
            if ty == EF_ATTSPEED && tv == 1 {
                tv = 10;
            }
            value += tv;
        }
    }

    let mut sanc = if item.index <= 40 { 0 } else { get_item_sanc(item) };
    if sanc >= 9 && (n_pos & 0xF00) != 0 {
        sanc += 1;
    }

    if sanc != 0 && !is_excluded_from_full_sanc(ty) {
        value = scale_by_sanc(value, sanc);
    }

    if ty == EF_RUNSPEED {
        if value >= 3 {
            value = 2;
        }
        if value > 0 && sanc >= 9 {
            value += 1;
        }
    }
    if ty == EF_REGENMP || ty == EF_REGENHP {
        value *= sanc;
    }
    if ty == EF_GRID && !(0..=7).contains(&value) {
        value = 0;
    }

    value
}

/// Evaluates full item ability including static effects, dynamic effects, mount tables,
/// and refinement multipliers (`BASE_GetItemAbility`).
#[inline]
pub fn get_item_ability(items: &[ItemListEntry], item: &Item, ty: i8) -> i32 {
    get_item_ability_src(&items, item, ty)
}

/// Generic `BASE_GetStaticItemAbility` over any [`ItemSource`].
pub fn get_static_item_ability_src<S: ItemSource + ?Sized>(items: &S, item: &Item, ty: i8) -> i32 {
    let idx = item.index as i32;
    if idx <= 0 || idx >= MAX_ITEMLIST as i32 {
        return 0;
    }
    if (3200..=3300).contains(&idx) {
        return 0;
    }
    let Some(entry) = items.item_entry(idx as usize) else {
        return 0;
    };
    let n_pos = entry.pos as i32;
    let mut value: i32 = match ty {
        EF_LEVEL => entry.req_lvl as i32,
        EF_REQ_STR => entry.req_str as i32,
        EF_REQ_INT => entry.req_int as i32,
        EF_REQ_DEX => entry.req_dex as i32,
        EF_REQ_CON => entry.req_con as i32,
        EF_POS => n_pos,
        _ => 0,
    };

    if ty != EF_INCUBATE {
        let ty_i16 = ty as i16;
        for eff in &entry.effects {
            if eff.effect == ty_i16 {
                let mut tv = eff.value as i32;
                if ty == EF_ATTSPEED && tv == 1 {
                    tv = 10;
                }
                value += tv;
            }
        }
    }

    if (2330..2390).contains(&idx) {
        return eval_mount_range1(item, ty, value);
    }
    if (3980..=3994).contains(&idx) {
        return eval_mount_range2(idx as usize, ty, value);
    }

    let mut sanc = get_item_sanc(item);
    if sanc >= 9 && (n_pos & 0xF00) != 0 {
        sanc += 1;
    }
    if sanc != 0 && !is_excluded_from_static_sanc(ty) {
        value = scale_by_sanc(value, sanc);
    }
    if ty == EF_RUNSPEED {
        if value >= 3 {
            value = 2;
        }
        if value > 0 && sanc >= 9 {
            value += 1;
        }
    }
    if (ty == EF_REGENMP || ty == EF_REGENHP) && sanc > 0 {
        value *= sanc;
    }

    value
}

/// Evaluates static `ItemList` ability plus refinement scaling without dynamic `stEffect`s (`BASE_GetStaticItemAbility`).
#[inline]
pub fn get_static_item_ability(items: &[ItemListEntry], item: &Item, ty: i8) -> i32 {
    get_static_item_ability_src(&items, item, ty)
}

/// Evaluates unscaled dynamic `stEffect` bonuses (`BASE_GetBonusItemAbilityNosanc`).
pub fn get_bonus_item_ability_nosanc(item: &Item, ty: i8) -> i32 {
    let idx = item.index as i32;
    if idx <= 0 || idx >= MAX_ITEMLIST as i32 {
        return 0;
    }
    if (3200..=3300).contains(&idx) || (2330..2390).contains(&idx) || (3980..4000).contains(&idx) {
        return 0;
    }

    let mut value = 0i32;
    let ty_i32 = ty as i32;
    for eff in &item.effects {
        if (eff.effect as i32) == ty_i32 {
            let mut tv = eff.value as i32;
            if ty == EF_ATTSPEED && tv == 1 {
                tv = 10;
            }
            value += tv;
        }
    }
    value
}

/// Generic `BASE_GetBonusItemAbility` over any [`ItemSource`].
pub fn get_bonus_item_ability_src<S: ItemSource + ?Sized>(items: &S, item: &Item, ty: i8) -> i32 {
    let idx = item.index as i32;
    if idx <= 0 || idx >= MAX_ITEMLIST as i32 {
        return 0;
    }
    if (3200..=3300).contains(&idx) || (2330..2390).contains(&idx) || (3980..4000).contains(&idx) {
        return 0;
    }
    let Some(entry) = items.item_entry(idx as usize) else {
        return 0;
    };
    let n_pos = entry.pos as i32;
    let mut value = 0i32;
    let ty_i32 = ty as i32;
    for eff in &item.effects {
        if (eff.effect as i32) == ty_i32 {
            let mut tv = eff.value as i32;
            if ty == EF_ATTSPEED && tv == 1 {
                tv = 10;
            }
            value += tv;
        }
    }

    let mut sanc = get_item_sanc(item);
    if sanc >= 9 && (n_pos & 0xF00) != 0 {
        sanc += 1;
    }
    if sanc != 0 && !is_excluded_from_bonus_sanc(ty) {
        value = scale_by_sanc(value, sanc);
    }
    value
}

/// Evaluates sanc-scaled dynamic `stEffect` bonuses (`BASE_GetBonusItemAbility`).
#[inline]
pub fn get_bonus_item_ability(items: &[ItemListEntry], item: &Item, ty: i8) -> i32 {
    get_bonus_item_ability_src(&items, item, ty)
}

/// Generic `BASE_GetItemAbilityNosanc` over any [`ItemSource`].
pub fn get_item_ability_nosanc_src<S: ItemSource + ?Sized>(items: &S, item: &Item, ty: i8) -> i32 {
    let item_id = item.index as i32;
    if item_id < 0 || item_id >= MAX_ITEMLIST as i32 {
        return 0;
    }
    let Some(entry) = items.item_entry(item_id as usize) else {
        return 0;
    };
    let n_unique = entry.unique as i32;
    let n_pos = entry.pos as i32;

    if (ty == EF_DAMAGEADD || ty == EF_MAGICADD) && !(41..=50).contains(&n_unique) {
        return 0;
    }

    let ty = remap_unique_ability_type(item, n_pos, ty);
    let mut value: i32 = match ty {
        EF_LEVEL => entry.req_lvl as i32,
        EF_REQ_STR => entry.req_str as i32,
        EF_REQ_INT => entry.req_int as i32,
        EF_REQ_DEX => entry.req_dex as i32,
        EF_REQ_CON => entry.req_con as i32,
        EF_POS => n_pos,
        _ => 0,
    };

    if ty != EF_INCUBATE {
        let ty_i16 = ty as i16;
        for eff in &entry.effects {
            if eff.effect != ty_i16 {
                continue;
            }
            if eff.effect == EF_HPADD as i16 || eff.effect == EF_HPADD2 as i16 {
                continue;
            }
            let mut tv = eff.value as i32;
            if ty == EF_ATTSPEED && tv == 1 {
                tv = 10;
            }
            value += tv;
        }
    }

    if (2330..2390).contains(&item_id) {
        return eval_mount_range1(item, ty, value);
    }
    if (3980..=3994).contains(&item_id) {
        return eval_mount_range2(item_id as usize, ty, value);
    }

    let ty_i32 = ty as i32;
    for eff in &item.effects {
        if (eff.effect as i32) == ty_i32 {
            let mut total = eff.value as i32;
            if ty == EF_ATTSPEED && total == 1 {
                total = 10;
            }
            value += total;
        }
    }

    value
}

/// Evaluates combined static + dynamic ability without refinement scaling (`BASE_GetItemAbilityNosanc`).
#[inline]
pub fn get_item_ability_nosanc(items: &[ItemListEntry], item: &Item, ty: i8) -> i32 {
    get_item_ability_nosanc_src(&items, item, ty)
}
