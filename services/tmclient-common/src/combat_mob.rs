//! Equipped mob ability aggregation and deterministic double-critical progress (`BaseCombat.cpp`).
//!
//! Implements `BASE_GetMobAbility`, `BASE_GetMaxAbility`, and `BASE_GetDoubleCritical`
//! across both AoS (`&[ItemListEntry]`) and SoA ([`ItemTableSoA`]) item tables.
//!
//! # Examples
//!
//! ```
//! use tmclient_common::checksum::DEFAULT_HIT_RATE;
//! use tmclient_common::combat_mob::get_double_critical;
//! use tmclient_common::types::Mob;
//!
//! let mut mob = Mob::default();
//! mob.critical = 250;
//! let mut sp = 10u16;
//! let mut cp = 10u16;
//! let mut dc = 0i8;
//! assert_eq!(get_double_critical(&DEFAULT_HIT_RATE, &mob, Some(&mut sp), Some(&mut cp), &mut dc), 1);
//! assert_eq!((sp, cp), (11, 11));
//! ```

use crate::item_ability::{get_item_ability, get_item_ability_src};
use crate::item_soa::ItemTableSoA;
use crate::raw_view::RawItemListView;
use crate::types::{Item, ItemListEntry, MAX_EQUIP, MAX_ITEMLIST, Mob};

fn max_ability_inner<F>(mob: &Mob, ty: i8, mut eval: F) -> i32
where
    F: FnMut(&Item, i8) -> i32,
{
    let mut value = 0i32;
    for eq in &mob.equip {
        if eq.index != 0 {
            let tv = eval(eq, ty);
            if value < tv {
                value = tv;
            }
        }
    }
    value
}

fn mob_ability_inner<F, U>(mob: &Mob, ty: i8, mut eval: F, unique_of: U) -> i32
where
    F: FnMut(&Item, i8) -> i32,
    U: Fn(i16) -> i32,
{
    if ty == 27 {
        let mut val = max_ability_inner(mob, ty, &mut eval);
        if val < 2 && mob.class == 3 && (mob.learned_skill[0] & 0x80000) != 0 {
            val = 2;
        }
        return val;
    }

    let mut value = 0i32;
    for i in 0..MAX_EQUIP {
        if mob.equip[i].index == 0 && i != 7 {
            continue;
        }
        if (ty == 2 && i == 6) || (ty == 60 && i == 7) {
            continue;
        }

        if i == 7 && ty == 2 {
            let ldam = eval(&mob.equip[6], 73) + eval(&mob.equip[6], ty);
            let rdam = eval(&mob.equip[7], 73) + eval(&mob.equip[7], ty);
            let ltype = unique_of(mob.equip[6].index);
            let rtype = unique_of(mob.equip[7].index);

            if ltype == 0 || rtype == 0 {
                value += ldam.max(rdam);
            } else if ltype == 47 && rtype == 45 {
                value += ldam;
            } else {
                let mut multi = if ltype == rtype { 50 } else { 30 };
                if mob.class == 0 && (mob.learned_skill[0] & 0x200) != 0 {
                    multi += 15;
                }
                if mob.class == 3 && (mob.learned_skill[0] & 0x400) != 0 {
                    multi += 10;
                }
                if ldam <= rdam {
                    value += multi * ldam / 100 + rdam;
                } else {
                    value += multi * rdam / 100 + ldam;
                }
            }
        } else {
            value += eval(&mob.equip[i], ty);
        }
    }

    value.max(0)
}

/// AoS `BASE_GetMaxAbility`.
pub fn get_max_ability(items: &[ItemListEntry], mob: &Mob, ty: i8) -> i32 {
    max_ability_inner(mob, ty, |it, t| get_item_ability(items, it, t))
}

/// SoA `BASE_GetMaxAbility`.
pub fn get_max_ability_soa(soa: &ItemTableSoA, mob: &Mob, ty: i8) -> i32 {
    max_ability_inner(mob, ty, |it, t| soa.get_item_ability(it, t))
}

/// AoS `BASE_GetMobAbility`.
pub fn get_mob_ability(items: &[ItemListEntry], mob: &Mob, ty: i8) -> i32 {
    mob_ability_inner(
        mob,
        ty,
        |it, t| get_item_ability(items, it, t),
        |idx| {
            if idx > 0 && (idx as usize) < MAX_ITEMLIST && (idx as usize) < items.len() {
                items[idx as usize].unique as i32
            } else {
                0
            }
        },
    )
}

/// SoA `BASE_GetMobAbility`.
pub fn get_mob_ability_soa(soa: &ItemTableSoA, mob: &Mob, ty: i8) -> i32 {
    mob_ability_inner(
        mob,
        ty,
        |it, t| soa.get_item_ability(it, t),
        |idx| {
            if idx > 0 && (idx as usize) < MAX_ITEMLIST && (idx as usize) < soa.meta.len() {
                soa.meta[idx as usize].unique as i32
            } else {
                0
            }
        },
    )
}

/// Zero-copy `BASE_GetMaxAbility` over [`RawItemListView`].
pub fn get_max_ability_raw(view: &RawItemListView<'_>, mob: &Mob, ty: i8) -> i32 {
    max_ability_inner(mob, ty, |it, t| get_item_ability_src(view, it, t))
}

/// Zero-copy `BASE_GetMobAbility` over [`RawItemListView`].
pub fn get_mob_ability_raw(view: &RawItemListView<'_>, mob: &Mob, ty: i8) -> i32 {
    mob_ability_inner(
        mob,
        ty,
        |it, t| get_item_ability_src(view, it, t),
        |idx| {
            if idx > 0 && (idx as usize) < MAX_ITEMLIST {
                view.unique_at(idx as usize)
            } else {
                0
            }
        },
    )
}

/// Advances client/server hit progress counters and computes double/critical bitflags (`BASE_GetDoubleCritical`).
pub fn get_double_critical(
    hit_rate: &[i32; 1024],
    mob: &Mob,
    mut s_progress: Option<&mut u16>,
    c_progress: Option<&mut u16>,
    out_double_critical: &mut i8,
) -> i32 {
    *out_double_critical = 0;
    let Some(c_prog) = c_progress else {
        return 0;
    };

    if *c_prog >= 1024 {
        *c_prog %= 1024;
    }
    if let Some(s_prog) = s_progress.as_deref_mut() {
        if *s_prog >= 1024 {
            *s_prog %= 1024;
        }
        if *c_prog != *s_prog {
            if *s_prog > *c_prog {
                *c_prog = *s_prog;
            } else if (*s_prog as i32) + 5 < (*c_prog as i32) {
                *c_prog = *s_prog;
                return 0;
            } else {
                *s_prog = *c_prog;
            }
        }
    }

    let hit_val0 = 100 * (((mob.current_score.attack_run as i32) >> 4) - 5);
    let hit_val1 = 4 * (mob.critical as i32);
    let value = hit_rate[*c_prog as usize];

    if value < hit_val0 {
        *out_double_critical |= 1;
    }
    if 1000 - value < hit_val1 {
        *out_double_critical |= 2;
    }

    if let Some(s_prog) = s_progress {
        *s_prog = s_prog.wrapping_add(1);
    }
    *c_prog = c_prog.wrapping_add(1);
    1
}
