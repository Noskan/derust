//! Pure item refinement, equivalence, and option-satisfaction predicates (`MrItemMix.cpp`).
//!
//! Implements both scalar AoS (`safe_rust`) and [`MixTableSoA`] + [`ItemTableSoA`]
//! (`soa_simd`) kernels for:
//! - [`my_get_item_sanc`] (`CItemMix::MYGetItemSanc`)
//! - [`is_same_myitem`] & [`is_same_item`] (`CItemMix::IsSameItem` overloads)
//! - [`is_item_option_satisfaction_aos`] & [`is_item_option_satisfaction_soa`]
//!   (`CItemMix::IsItemOption_Satisfaction`)
//!
//! # Examples
//!
//! ```
//! use tmclient_common::effects::{EF_AMOUNT, EF_SANC};
//! use tmclient_common::types::{BonusEffect, Item};
//! use tmclient_gameplay::mix_predicates::{is_same_item, my_get_item_sanc};
//! use tmclient_gameplay::mix_types::{MyBonusEffect, MyItem};
//!
//! let my = MyItem {
//!     index: 804,
//!     effects: [
//!         MyBonusEffect { effect: EF_SANC, value: 9, s_value: 9 },
//!         MyBonusEffect::default(),
//!         MyBonusEffect::default(),
//!     ],
//! };
//! assert_eq!(my_get_item_sanc(&my), 9);
//!
//! let mut req = Item::empty();
//! req.index = 413;
//! req.effects[0] = BonusEffect { effect: EF_AMOUNT as u8, value: 10 };
//! let mut inv = req;
//! assert_eq!(is_same_item(&req, &inv, 4), 1);
//! inv.effects[0].value = 5;
//! assert_eq!(is_same_item(&req, &inv, 4), 0);
//! ```

use tmclient_common::effects::{EF_AMOUNT, EF_CLASS, EF_MAXCOL, EF_SANC, EF_STARTCOL, EF_TRANS};
use tmclient_common::item_ability::get_item_ability;
use tmclient_common::item_sanc::get_item_sanc;
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::types::{Item, ItemListEntry, MAX_ITEMLIST};

use crate::mix_soa::{MixTableSoA, NeedHotMeta};
use crate::mix_types::{MixNeedRule, MyItem};

/// Returns `true` when `idx` belongs to the Arch/Celestial sealed stone / relic set
/// (`1901..=1910`, `1234..=1237`, `1369..=1372`, `1519..=1522`, `1669..=1672`, `1714`).
#[inline]
pub const fn is_celestial_mix_stone(idx: i16) -> bool {
    (idx >= 1901 && idx <= 1910)
        || (idx >= 1234 && idx <= 1237)
        || (idx >= 1369 && idx <= 1372)
        || (idx >= 1519 && idx <= 1522)
        || (idx >= 1669 && idx <= 1672)
        || idx == 1714
}

/// Returns `true` when `idx` satisfies `NeedAt(16)` Celestial/Arch base armor/weapon IDs.
#[inline]
pub const fn is_need16_target_item(idx: i16) -> bool {
    (idx >= 2491 && idx <= 2494)
        || (idx >= 2551 && idx <= 2554)
        || (idx >= 2611 && idx <= 2614)
        || (idx >= 2671 && idx <= 2674)
        || (idx >= 2731 && idx <= 2734)
        || (idx >= 2791 && idx <= 2794)
        || (idx >= 2859 && idx <= 2862)
        || (idx >= 2863 && idx <= 2866)
        || (idx >= 2895 && idx <= 2898)
        || (idx >= 2935 && idx <= 2938)
        || matches!(
            idx,
            1221..=1224 | 1356..=1359 | 1506..=1509 | 1656..=1659 | 1711
        )
}

/// Computes refinement level on a [`MyItem`] (`CItemMix::MYGetItemSanc`, `MrItemMix.cpp:1171-1218`),
/// preserving the signed `i8` (`char`) promotion semantics of `STRUCT_MYBONUSEFFECT`.
pub fn my_get_item_sanc(item: &MyItem) -> i32 {
    let idx = item.index;
    if (2330..2390).contains(&idx) || (3200..3300).contains(&idx) || (3980..4000).contains(&idx) {
        return 0;
    }

    let e0 = item.effects[0];
    let e1 = item.effects[1];
    let e2 = item.effects[2];
    let start_col = EF_STARTCOL as i8;
    let max_col = EF_MAXCOL as i8;

    let sanc: i32 = if e0.effect != EF_SANC && e1.effect != EF_SANC && e2.effect != EF_SANC {
        if e0.effect >= start_col && e0.effect <= max_col {
            e0.value as i32
        } else if e1.effect >= start_col && e1.effect <= max_col {
            e1.value as i32
        } else if e2.effect >= start_col && e2.effect <= max_col {
            e2.value as i32
        } else {
            0
        }
    } else if e0.effect == EF_SANC {
        e0.value as i32
    } else if e1.effect == EF_SANC {
        e1.value as i32
    } else {
        e2.value as i32
    };

    let mut isanc = sanc;
    if idx != 786 && idx != 1936 && idx != 1937 {
        if sanc < 230 {
            isanc = sanc % 10;
        } else {
            isanc = sanc - 220;
        }
        if (10..=35).contains(&isanc) {
            isanc = (isanc - 10) / 4 + 10;
        }
    }
    isanc
}

/// Compares a [`MyItem`] pattern against a runtime [`Item`] (`CItemMix::IsSameItem`, `MrItemMix.cpp:954-984`).
pub fn is_same_myitem(item1: &MyItem, item2: &Item, mut deep: i16) -> i32 {
    if deep > 3 {
        if item1.index != item2.index {
            return 0;
        }
        deep = 3;
    }
    let limit = deep.clamp(0, 3) as usize;
    for i in 0..limit {
        let eff = item1.effects[i].effect;
        if eff == EF_SANC {
            if my_get_item_sanc(item1) > get_item_sanc(item2) {
                return 0;
            }
        } else if eff == EF_AMOUNT {
            if item2.effects[i].effect != EF_AMOUNT as u8 {
                return 0;
            }
            if (item1.effects[i].value as i32) != (item2.effects[i].value as i32) {
                return 0;
            }
        }
    }
    1
}

/// Compares a template [`Item`] against a candidate [`Item`] (`CItemMix::IsSameItem`, `MrItemMix.cpp:986-1012`).
pub fn is_same_item(item1: &Item, item2: &Item, mut deep: i16) -> i32 {
    if deep > 3 {
        if item1.index != item2.index {
            return 0;
        }
        deep = 3;
    }
    let limit = deep.clamp(0, 3) as usize;
    for i in 0..limit {
        let eff = item1.effects[i].effect;
        if eff == EF_SANC as u8 {
            if get_item_sanc(item1) > get_item_sanc(item2) {
                return 0;
            }
        } else if eff == EF_AMOUNT as u8 {
            if item2.effects[i].effect != EF_AMOUNT as u8 {
                return 0;
            }
            if item1.effects[i].value != item2.effects[i].value {
                return 0;
            }
        }
    }
    1
}

/// Fast `is_same_item` variant using a precomputed `item1_sanc` from [`NeedHotMeta`].
#[inline]
pub fn is_same_item_precomputed(item1: &Item, item1_sanc: i32, item2: &Item, mut deep: i16) -> i32 {
    if deep > 3 {
        if item1.index != item2.index {
            return 0;
        }
        deep = 3;
    }
    let limit = deep.clamp(0, 3) as usize;
    for i in 0..limit {
        let eff = item1.effects[i].effect;
        if eff == EF_SANC as u8 {
            if item1_sanc > get_item_sanc(item2) {
                return 0;
            }
        } else if eff == EF_AMOUNT as u8
            && (item2.effects[i].effect != EF_AMOUNT as u8 || item1.effects[i].value != item2.effects[i].value)
        {
            return 0;
        }
    }
    1
}

/// Scalar AoS evaluation of `CItemMix::IsItemOption_Satisfaction` (`MrItemMix.cpp:1014-1128`).
pub fn is_item_option_satisfaction_aos(
    need_index: i32,
    item: &Item,
    needs: &[MixNeedRule],
    item_list: &[ItemListEntry],
) -> i32 {
    let mut ret = 0i32;
    if need_index == 15 {
        if !is_celestial_mix_stone(item.index) {
            return 0;
        }
        ret = 1;
    }
    if need_index == 16 {
        if !is_need16_target_item(item.index) {
            return 0;
        }
        ret = 1;
    }

    let need = if need_index >= 0 && (need_index as usize) < needs.len() {
        needs[need_index as usize]
    } else {
        MixNeedRule::default()
    };

    if need.option.d_class[0] != 0 {
        let abil = get_item_ability(item_list, item, EF_TRANS) as u32;
        if need.option.d_class[0] > abil || need.option.d_class[1] < abil {
            return 0;
        }
        ret = 1;
    }

    let idx_usize = if item.index >= 0 && (item.index as usize) < item_list.len().min(MAX_ITEMLIST) {
        Some(item.index as usize)
    } else {
        None
    };

    if need_index == 20 {
        let Some(iu) = idx_usize else {
            return 0;
        };
        let unique = item_list[iu].unique as i32;
        if unique == 0 {
            return 0;
        }
        let grade = unique % 10;
        let look = get_item_ability(item_list, item, EF_CLASS);
        if look == 1 && grade <= 6 && grade != 0 {
            return 0;
        }
        if look != 1 && grade <= 5 && grade != 0 {
            return 0;
        }
    }

    if need.option.d_pos[0] != 0 {
        let pos_u32 = idx_usize.map(|iu| (item_list[iu].pos as i32) as u32).unwrap_or(0);
        if need.option.d_pos[0] > pos_u32 || need.option.d_pos[1] < pos_u32 {
            return 0;
        }
        ret = 1;
    }

    let mut test = 0;
    for i in 0..2 {
        if need.option.d_pos[i] == 0 && need.option.d_class[i] == 0 {
            test += 1;
        }
    }
    if test >= 2 {
        ret = 1;
    }
    ret
}

/// SoA-accelerated evaluation of `CItemMix::IsItemOption_Satisfaction` using [`MixTableSoA`] and [`ItemTableSoA`].
pub fn is_item_option_satisfaction_soa(
    need_index: i32,
    item: &Item,
    mix_soa: &MixTableSoA,
    item_soa: &ItemTableSoA,
) -> i32 {
    let need: NeedHotMeta = mix_soa.need_at(need_index);
    if need_index != 15 && need_index != 16 && need_index != 20 && need.no_class_or_pos_filter {
        return 1;
    }

    let mut ret = 0i32;
    if need_index == 15 {
        if !is_celestial_mix_stone(item.index) {
            return 0;
        }
        ret = 1;
    }
    if need_index == 16 {
        if !is_need16_target_item(item.index) {
            return 0;
        }
        ret = 1;
    }

    if need.option.d_class[0] != 0 {
        let abil = item_soa.get_item_ability(item, EF_TRANS) as u32;
        if need.option.d_class[0] > abil || need.option.d_class[1] < abil {
            return 0;
        }
        ret = 1;
    }

    let idx_usize = if item.index >= 0 && (item.index as usize) < item_soa.meta.len().min(MAX_ITEMLIST) {
        Some(item.index as usize)
    } else {
        None
    };

    if need_index == 20 {
        let Some(iu) = idx_usize else {
            return 0;
        };
        let unique = item_soa.meta[iu].unique as i32;
        if unique == 0 {
            return 0;
        }
        let grade = unique % 10;
        let look = item_soa.get_item_ability(item, EF_CLASS);
        if (look == 1 && grade <= 6 && grade != 0) || (look != 1 && grade <= 5 && grade != 0) {
            return 0;
        }
    }

    if need.option.d_pos[0] != 0 {
        let pos_u32 = idx_usize.map(|iu| (item_soa.meta[iu].pos as i32) as u32).unwrap_or(0);
        if need.option.d_pos[0] > pos_u32 || need.option.d_pos[1] < pos_u32 {
            return 0;
        }
        ret = 1;
    }

    if need.no_class_or_pos_filter {
        ret = 1;
    }
    ret
}
