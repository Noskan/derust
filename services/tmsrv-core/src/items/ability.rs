//! Item attribute queries (`BASE_GetItemAbility*` family from `BaseItem.cpp:97-775`).

use dbsrv_core::protocol::types::Item;

use crate::tables::MAX_ITEMLIST;
use crate::tables::effects::{
    EF_ACADD, EF_ACADD2, EF_ATTSPEED, EF_CLASS, EF_CRITICAL, EF_CRITICAL2, EF_DAMAGE, EF_DAMAGE2, EF_DAMAGEADD,
    EF_FAME, EF_GAMEROOM, EF_GRID, EF_HPADD, EF_HPADD2, EF_INCUBATE, EF_INCUDELAY, EF_LEVEL, EF_MAGIC, EF_MAGICADD,
    EF_MOUNTFEED, EF_MOUNTHP, EF_MOUNTKILL, EF_MOUNTLIFE, EF_MOUNTSANC, EF_MPADD, EF_MPADD2, EF_PARRY, EF_POS,
    EF_PREVBONUS, EF_RANGE, EF_REFLEVEL, EF_REGENHP, EF_REGENMP, EF_REQ_CON, EF_REQ_DEX, EF_REQ_INT, EF_REQ_STR,
    EF_RESISTALL, EF_RUNSPEED, EF_TRANS, EF_VOLATILE, EF_WTYPE,
};
use crate::tables::item_list::{ItemList, ItemListEntry};
use crate::tables::item_tables::{MOUNT_BONUS, MOUNT_BONUS2};

use super::eff_svalue;
use super::sanc::get_item_sanc;

#[inline]
const fn up_sanc_multiplier(sanc: i32) -> i32 {
    match sanc - 10 {
        1 => 220,
        2 => 250,
        3 => 280,
        4 => 320,
        5 => 370,
        6 => 400,
        _ => sanc - 10,
    }
}

#[inline]
fn scale_by_sanc(value: i32, sanc: i32) -> i32 {
    if sanc > 10 {
        up_sanc_multiplier(sanc) * 10 * value / 100 / 10
    } else {
        value * (sanc + 10) / 10
    }
}

#[inline]
fn remap_unique_effect(mut eff_type: u8, n_pos: i32, item: &Item) -> u8 {
    let e1 = item.effects[1].effect;
    let e2 = item.effects[2].effect;
    if eff_type == EF_CRITICAL && (e1 == EF_CRITICAL2 || e2 == EF_CRITICAL2) {
        eff_type = EF_CRITICAL2;
    }
    if eff_type == EF_DAMAGE && n_pos == 32 && (e1 == EF_DAMAGE2 || e2 == EF_DAMAGE2) {
        eff_type = EF_DAMAGE2;
    }
    if eff_type == EF_MPADD && (e1 == EF_MPADD2 || e2 == EF_MPADD2) {
        eff_type = EF_MPADD2;
    }
    if eff_type == EF_HPADD && (e1 == EF_HPADD2 || e2 == EF_HPADD2) {
        eff_type = EF_HPADD2;
    }
    if eff_type == EF_ACADD && (e1 == EF_ACADD2 || e2 == EF_ACADD2) {
        eff_type = EF_ACADD2;
    }
    eff_type
}

#[inline]
fn req_field_base(entry: &ItemListEntry, eff_type: u8) -> i32 {
    match eff_type {
        EF_LEVEL => i32::from(entry.req_lvl),
        EF_REQ_STR => i32::from(entry.req_str),
        EF_REQ_INT => i32::from(entry.req_int),
        EF_REQ_DEX => i32::from(entry.req_dex),
        EF_REQ_CON => i32::from(entry.req_con),
        EF_POS => i32::from(entry.pos),
        _ => 0,
    }
}

#[inline]
fn sum_dynamic_effects(item: &Item, eff_type: u8) -> i32 {
    let mut sum = 0i32;
    for ef in &item.effects {
        if ef.effect == eff_type {
            let v = i32::from(ef.value);
            sum += if eff_type == EF_ATTSPEED && v == 1 { 10 } else { v };
        }
    }
    sum
}

#[inline]
fn mount_field_query(item: &Item, eff_type: u8) -> Option<i32> {
    match eff_type {
        EF_MOUNTHP => Some(i32::from(eff_svalue(item.effects[0]))),
        EF_MOUNTSANC => Some(i32::from(item.effects[1].effect)),
        EF_MOUNTLIFE => Some(i32::from(item.effects[1].value)),
        EF_MOUNTFEED => Some(i32::from(item.effects[2].effect)),
        EF_MOUNTKILL => Some(i32::from(item.effects[2].value)),
        _ => None,
    }
}

#[inline]
fn mount_bonus_stat(cd: usize, lv: i32, eff_type: u8) -> Option<i32> {
    let row = &MOUNT_BONUS[cd];
    match eff_type {
        EF_DAMAGE => Some(row[0] * (lv + 20) / 100),
        EF_MAGIC => Some(row[1] * (lv + 15) / 100),
        EF_PARRY => Some(row[2]),
        EF_RESISTALL => Some(row[3]),
        _ => None,
    }
}

#[inline]
fn mount_bonus2_stat(cd: usize, eff_type: u8) -> Option<i32> {
    let row = &MOUNT_BONUS2[cd];
    match eff_type {
        EF_DAMAGE => Some(row[0]),
        EF_MAGIC => Some(row[1]),
        EF_PARRY => Some(row[2]),
        EF_RESISTALL => Some(row[3]),
        _ => None,
    }
}

#[inline]
const fn is_unscaled_common(t: u8) -> bool {
    matches!(
        t,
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

#[inline]
const fn is_unscaled_item_ability(t: u8) -> bool {
    is_unscaled_common(t)
        || matches!(
            t,
            EF_TRANS | EF_REFLEVEL | EF_GAMEROOM | EF_REGENMP | EF_REGENHP | EF_FAME
        )
}

fn static_slice(entry: &ItemListEntry, use_compact: bool) -> &[crate::tables::item_list::StaticEffect] {
    if use_compact {
        &entry.compact_effects[..entry.compact_len as usize]
    } else {
        &entry.effects
    }
}

fn item_ability_impl(item: &Item, eff_type: u8, list: &ItemList, use_compact: bool) -> i32 {
    let idx = i32::from(item.index);
    let Some(entry) = (idx > 0 && idx < MAX_ITEMLIST as i32).then(|| list.get(idx)).flatten() else {
        return 0;
    };
    let n_unique = i32::from(entry.unique);
    let n_pos = i32::from(entry.pos);
    if (eff_type == EF_DAMAGEADD || eff_type == EF_MAGICADD) && !(41..=50).contains(&n_unique) {
        return 0;
    }
    let t = remap_unique_effect(eff_type, n_pos, item);
    let mut value = req_field_base(entry, t);
    if t != EF_INCUBATE {
        for se in static_slice(entry, use_compact) {
            if se.effect == i16::from(t) || (se.effect == i16::from(EF_HPADD) && t == EF_HPADD2) {
                let v = i32::from(se.value);
                value += if t == EF_ATTSPEED && v == 1 { 10 } else { v };
            }
        }
    }

    if (2330..2390).contains(&idx) {
        if let Some(m) = mount_field_query(item, t) {
            return m;
        }
        if idx < 2362 || eff_svalue(item.effects[0]) <= 0 {
            return value;
        }
        let lv = i32::from(item.effects[1].effect);
        if let Some(m) = mount_bonus_stat((idx - 2360) as usize, lv, t) {
            value = m;
        }
    } else if (3980..4000).contains(&idx) {
        if let Some(m) = mount_bonus2_stat((idx - 3980) as usize, t) {
            value = m;
        }
    } else {
        value += sum_dynamic_effects(item, t);
        let mut sanc = if item.index <= 40 { 0 } else { get_item_sanc(item) };
        if sanc >= 9 && (n_pos & 0xF00) != 0 {
            sanc += 1;
        }
        if sanc != 0 && !is_unscaled_item_ability(t) {
            value = scale_by_sanc(value, sanc);
        }
        if t == EF_RUNSPEED {
            if value >= 3 {
                value = 2;
            }
            if value > 0 && sanc >= 9 {
                value += 1;
            }
        }
        if t == EF_REGENMP || t == EF_REGENHP {
            value *= sanc;
        }
        if t == EF_GRID && !(0..=7).contains(&value) {
            value = 0;
        }
    }
    value
}

/// Computes effective item attribute with sanctification scaling (`BaseItem.cpp::BASE_GetItemAbility`).
#[must_use]
pub fn get_item_ability(item: &Item, eff_type: u8, list: &ItemList) -> i32 {
    item_ability_impl(item, eff_type, list, false)
}

/// Compact-SoA [`get_item_ability`] scanning pre-packed non-zero static effects.
#[must_use]
#[inline]
pub fn get_item_ability_soa(item: &Item, eff_type: u8, list: &ItemList) -> i32 {
    item_ability_impl(item, eff_type, list, true)
}

fn item_ability_nosanc_impl(item: &Item, eff_type: u8, list: &ItemList, use_compact: bool) -> i32 {
    let idx = i32::from(item.index);
    let Some(entry) = (idx >= 0 && idx < MAX_ITEMLIST as i32).then(|| list.get(idx)).flatten() else {
        return 0;
    };
    let n_unique = i32::from(entry.unique);
    let n_pos = i32::from(entry.pos);
    if (eff_type == EF_DAMAGEADD || eff_type == EF_MAGICADD) && !(41..=50).contains(&n_unique) {
        return 0;
    }
    let t = remap_unique_effect(eff_type, n_pos, item);
    let mut value = req_field_base(entry, t);
    if t != EF_INCUBATE {
        for se in static_slice(entry, use_compact) {
            if se.effect != i16::from(t) {
                continue;
            }
            if se.effect == i16::from(EF_HPADD) || se.effect == i16::from(EF_HPADD2) {
                continue;
            }
            let v = i32::from(se.value);
            value += if t == EF_ATTSPEED && v == 1 { 10 } else { v };
        }
    }
    if (2330..2390).contains(&idx) {
        if let Some(m) = mount_field_query(item, t) {
            return m;
        }
        if idx < 2362 || eff_svalue(item.effects[0]) <= 0 {
            return value;
        }
        let lv = i32::from(item.effects[1].effect);
        return mount_bonus_stat((idx - 2360) as usize, lv, t).unwrap_or(value);
    }
    if (3980..=3994).contains(&idx) {
        return mount_bonus2_stat((idx - 3980) as usize, t).unwrap_or(value);
    }
    value + sum_dynamic_effects(item, t)
}

/// Queries item attribute ignoring sanctification multiplier (`BaseItem.cpp::BASE_GetItemAbilityNosanc`).
#[must_use]
pub fn get_item_ability_nosanc(item: &Item, eff_type: u8, list: &ItemList) -> i32 {
    item_ability_nosanc_impl(item, eff_type, list, false)
}

/// Compact-SoA [`get_item_ability_nosanc`] scanning pre-packed non-zero static effects.
#[must_use]
#[inline]
pub fn get_item_ability_nosanc_soa(item: &Item, eff_type: u8, list: &ItemList) -> i32 {
    item_ability_nosanc_impl(item, eff_type, list, true)
}

fn static_item_ability_impl(item: &Item, eff_type: u8, list: &ItemList, use_compact: bool) -> i32 {
    let idx = i32::from(item.index);
    if idx <= 0 || idx >= MAX_ITEMLIST as i32 || (3200..=3300).contains(&idx) {
        return 0;
    }
    let Some(entry) = list.get(idx) else {
        return 0;
    };
    let n_pos = i32::from(entry.pos);
    let mut value = req_field_base(entry, eff_type);
    if eff_type != EF_INCUBATE {
        for se in static_slice(entry, use_compact) {
            if se.effect == i16::from(eff_type) {
                let v = i32::from(se.value);
                value += if eff_type == EF_ATTSPEED && v == 1 { 10 } else { v };
            }
        }
    }
    if (2330..2390).contains(&idx) {
        if let Some(m) = mount_field_query(item, eff_type) {
            return m;
        }
        if idx < 2362 || eff_svalue(item.effects[0]) <= 0 {
            return value;
        }
        let lv = i32::from(item.effects[1].effect);
        return mount_bonus_stat((idx - 2360) as usize, lv, eff_type).unwrap_or(value);
    }
    if (3980..=3994).contains(&idx) {
        return mount_bonus2_stat((idx - 3980) as usize, eff_type).unwrap_or(value);
    }
    let mut sanc = get_item_sanc(item);
    if sanc >= 9 && (n_pos & 0xF00) != 0 {
        sanc += 1;
    }
    if sanc != 0 && !is_unscaled_common(eff_type) && eff_type != EF_REGENMP && eff_type != EF_REGENHP {
        value = scale_by_sanc(value, sanc);
    }
    if eff_type == EF_RUNSPEED {
        if value >= 3 {
            value = 2;
        }
        if value > 0 && sanc >= 9 {
            value += 1;
        }
    }
    if (eff_type == EF_REGENMP || eff_type == EF_REGENHP) && sanc > 0 {
        value *= sanc;
    }
    value
}

/// Queries static `ItemList` attributes scaled by sanctification (`BaseItem.cpp::BASE_GetStaticItemAbility`).
#[must_use]
pub fn get_static_item_ability(item: &Item, eff_type: u8, list: &ItemList) -> i32 {
    static_item_ability_impl(item, eff_type, list, false)
}

/// Compact-SoA [`get_static_item_ability`] scanning pre-packed non-zero static effects.
#[must_use]
#[inline]
pub fn get_static_item_ability_soa(item: &Item, eff_type: u8, list: &ItemList) -> i32 {
    static_item_ability_impl(item, eff_type, list, true)
}

/// Queries dynamic `stEffect[0..3]` bonus scaled by sanctification (`BaseItem.cpp::BASE_GetBonusItemAbility`).
#[must_use]
pub fn get_bonus_item_ability(item: &Item, eff_type: u8, list: &ItemList) -> i32 {
    let idx = i32::from(item.index);
    if idx <= 0
        || idx >= MAX_ITEMLIST as i32
        || (3200..=3300).contains(&idx)
        || (2330..2390).contains(&idx)
        || (3980..4000).contains(&idx)
    {
        return 0;
    }
    let n_pos = list.get(idx).map_or(0, |e| i32::from(e.pos));
    let mut value = sum_dynamic_effects(item, eff_type);
    let mut sanc = get_item_sanc(item);
    if sanc >= 9 && (n_pos & 0xF00) != 0 {
        sanc += 1;
    }
    if sanc != 0 && !is_unscaled_common(eff_type) {
        value = scale_by_sanc(value, sanc);
    }
    value
}

/// Queries dynamic `stEffect[0..3]` bonus without sanctification scaling (`BaseItem.cpp::BASE_GetBonusItemAbilityNosanc`).
#[must_use]
pub fn get_bonus_item_ability_nosanc(item: &Item, eff_type: u8) -> i32 {
    let idx = i32::from(item.index);
    if idx <= 0
        || idx >= MAX_ITEMLIST as i32
        || (3200..=3300).contains(&idx)
        || (2330..2390).contains(&idx)
        || (3980..4000).contains(&idx)
    {
        return 0;
    }
    sum_dynamic_effects(item, eff_type)
}
