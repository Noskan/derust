//! Shared refinement scaling, mount lookup, and ability remapping helpers (`BaseItem.cpp`).
//!
//! Extracted to keep both [`crate::item_ability`] (AoS) and [`crate::item_soa`] (SoA)
//! modular, single-responsibility, and well below 400 LOC per file.
//!
//! # Examples
//!
//! ```
//! use tmclient_common::effects::EF_CRITICAL;
//! use tmclient_common::item_rules::{remap_unique_ability_type, scale_by_sanc};
//! use tmclient_common::types::{BonusEffect, Item};
//!
//! assert_eq!(scale_by_sanc(100, 9), 190);
//! assert_eq!(scale_by_sanc(100, 11), 220);
//!
//! let mut item = Item::empty();
//! item.effects[1] = BonusEffect { effect: 71, value: 50 };
//! assert_eq!(remap_unique_ability_type(&item, 64, EF_CRITICAL), 71);
//! ```

use crate::effects::*;
use crate::tables::{MOUNT_BONUS, MOUNT_BONUS2};
use crate::types::Item;

/// Applies refinement (`sanc`) scaling to `value` using exact legacy 32-bit integer arithmetic.
#[inline]
pub const fn scale_by_sanc(value: i32, sanc: i32) -> i32 {
    if sanc > 10 {
        let up_sanc = match sanc - 10 {
            1 => 220,
            2 => 250,
            3 => 280,
            4 => 320,
            5 => 370,
            6 => 400,
            other => other,
        };
        up_sanc.wrapping_mul(10).wrapping_mul(value) / 100 / 10
    } else {
        value.wrapping_mul(sanc + 10) / 10
    }
}

/// Remaps base ability opcodes to their unique-item override counterparts when present in slots 1..=2.
#[inline]
pub fn remap_unique_ability_type(item: &Item, n_pos: i32, mut ty: i8) -> i8 {
    let e1 = item.effects[1].effect;
    let e2 = item.effects[2].effect;
    if ty == EF_CRITICAL && (e1 == EF_CRITICAL2 as u8 || e2 == EF_CRITICAL2 as u8) {
        ty = EF_CRITICAL2;
    }
    if ty == EF_DAMAGE && n_pos == 32 && (e1 == EF_DAMAGE2 as u8 || e2 == EF_DAMAGE2 as u8) {
        ty = EF_DAMAGE2;
    }
    if ty == EF_MPADD && (e1 == EF_MPADD2 as u8 || e2 == EF_MPADD2 as u8) {
        ty = EF_MPADD2;
    }
    if ty == EF_HPADD && (e1 == EF_HPADD2 as u8 || e2 == EF_HPADD2 as u8) {
        ty = EF_HPADD2;
    }
    if ty == EF_ACADD && (e1 == EF_ACADD2 as u8 || e2 == EF_ACADD2 as u8) {
        ty = EF_ACADD2;
    }
    ty
}

/// Evaluates mount items in `[2330, 2390)` against [`MOUNT_BONUS`].
#[inline]
pub fn eval_mount_range1(item: &Item, ty: i8, base_value: i32) -> i32 {
    match ty {
        EF_MOUNTHP => return item.effects[0].svalue() as i32,
        EF_MOUNTSANC => return item.effects[1].effect as i32,
        EF_MOUNTLIFE => return item.effects[1].value as i32,
        EF_MOUNTFEED => return item.effects[2].effect as i32,
        EF_MOUNTKILL => return item.effects[2].value as i32,
        _ => {}
    }
    if item.index < 2362 || item.index >= 2390 || item.effects[0].svalue() <= 0 {
        return base_value;
    }
    let lv = item.effects[1].effect as i32;
    let cd = (item.index - 2360) as usize;
    match ty {
        EF_DAMAGE => MOUNT_BONUS[cd][0] * (lv + 20) / 100,
        EF_MAGIC => MOUNT_BONUS[cd][1] * (lv + 15) / 100,
        EF_PARRY => MOUNT_BONUS[cd][2],
        EF_RESISTALL => MOUNT_BONUS[cd][3],
        _ => base_value,
    }
}

/// Evaluates costume/special mount items in `[3980, upper_inclusive]` against [`MOUNT_BONUS2`].
#[inline]
pub fn eval_mount_range2(idx: usize, ty: i8, base_value: i32) -> i32 {
    let cd = idx - 3980;
    match ty {
        EF_DAMAGE => MOUNT_BONUS2[cd][0],
        EF_MAGIC => MOUNT_BONUS2[cd][1],
        EF_PARRY => MOUNT_BONUS2[cd][2],
        EF_RESISTALL => MOUNT_BONUS2[cd][3],
        _ => base_value,
    }
}

/// Returns `true` if `ty` is excluded from refinement scaling in `BASE_GetItemAbility`.
#[inline]
pub const fn is_excluded_from_full_sanc(ty: i8) -> bool {
    matches!(
        ty,
        EF_GRID
            | EF_CLASS
            | EF_POS
            | EF_WTYPE
            | EF_RANGE
            | EF_LEVEL
            | EF_REQ_STR
            | EF_REQ_INT
            | EF_REQ_DEX
            | EF_REQ_CON
            | EF_VOLATILE
            | EF_INCUBATE
            | EF_INCUDELAY
            | EF_PREVBONUS
            | EF_TRANS
            | EF_REFLEVEL
            | EF_GAMEROOM
            | EF_REGENMP
            | EF_REGENHP
            | EF_FAME
    )
}

/// Returns `true` if `ty` is excluded from refinement scaling in `BASE_GetStaticItemAbility`.
#[inline]
pub const fn is_excluded_from_static_sanc(ty: i8) -> bool {
    matches!(
        ty,
        EF_GRID
            | EF_CLASS
            | EF_POS
            | EF_WTYPE
            | EF_RANGE
            | EF_LEVEL
            | EF_REQ_STR
            | EF_REQ_INT
            | EF_REQ_DEX
            | EF_REQ_CON
            | EF_VOLATILE
            | EF_INCUBATE
            | EF_INCUDELAY
            | EF_PREVBONUS
            | EF_REGENMP
            | EF_REGENHP
    )
}

/// Returns `true` if `ty` is excluded from refinement scaling in `BASE_GetBonusItemAbility`.
#[inline]
pub const fn is_excluded_from_bonus_sanc(ty: i8) -> bool {
    matches!(
        ty,
        EF_GRID
            | EF_CLASS
            | EF_POS
            | EF_WTYPE
            | EF_RANGE
            | EF_LEVEL
            | EF_REQ_STR
            | EF_REQ_INT
            | EF_REQ_DEX
            | EF_REQ_CON
            | EF_VOLATILE
            | EF_INCUBATE
            | EF_INCUDELAY
            | EF_PREVBONUS
    )
}
