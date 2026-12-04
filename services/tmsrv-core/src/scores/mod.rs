//! Mob score, equip ability, bonus point, and `BASE_GetCurrentScore` engine (`BaseCombat.cpp:33-1817`).

pub mod affects;
pub mod bonus_points;
pub mod current_score;
pub mod equip_stats;
pub mod trans_mount;

use dbsrv_core::protocol::account_types::{Mob, MobExtra};
use dbsrv_core::protocol::types::{Item, Score};

use crate::items::ability::get_item_ability;
use crate::items::clear_item;
use crate::tables::MAX_ITEMLIST;
use crate::tables::effects::{EF_DAMAGE, EF_DAMAGE2, EF_MAGIC, EF_RANGE};
use crate::tables::item_list::ItemList;
use crate::tables::item_tables::CLASS_MASTER_MORTAL;

/// Side outputs produced alongside mutating `mob` in `get_current_score` (`BaseCombat.cpp:677`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CurrentScoreOut {
    pub exp_bonus: i32,
    pub force_mob_damage: i32,
    pub accuracy: i32,
    pub abs_hp: i32,
    pub force_damage: i32,
}

/// Initializes a blank [`Mob`] with Armia hometown coordinates `(2112, 2112)` (`BaseCombat.cpp:645`).
pub fn clear_mob(mob: &mut Mob) {
    *mob = Mob::default();
    mob.home_town_x = 2112;
    mob.home_town_y = 2112;
    for slot in &mut mob.equip {
        clear_item(slot);
    }
    for slot in &mut mob.carry {
        clear_item(slot);
    }
}

/// Initializes a blank [`MobExtra`] with `CLASS_MASTER_MORTAL` (`BaseCombat.cpp:668`).
pub fn clear_mob_extra(extra: &mut MobExtra) {
    *extra = MobExtra::default();
    extra.class_master = CLASS_MASTER_MORTAL;
}

/// Zeroes `mob.base_score` and computes weighted slot checksum (`BaseCombat.cpp:628`).
pub fn get_mob_checksum(mob: &mut Mob) -> i32 {
    mob.base_score = Score::default();
    let mut sum = 0i32;
    for (i, eq) in mob.equip.iter().enumerate() {
        sum += i32::from(eq.index) * (i as i32);
    }
    for (i, item) in mob.carry.iter().enumerate() {
        sum += i32::from(item.index) * (i as i32);
    }
    sum
}

/// Returns maximum `eff_type` across non-empty `mob.equip` slots (`BaseCombat.cpp:606`).
#[must_use]
pub fn get_max_ability(mob: &Mob, eff_type: u8, list: &ItemList) -> i32 {
    let mut best = 0i32;
    for eq in &mob.equip {
        if eq.index == 0 {
            continue;
        }
        let v = get_item_ability(eq, eff_type, list);
        if best < v {
            best = v;
        }
    }
    best
}

/// Computes dual-wield / class-weighted physical weapon damage over slots 6 and 7 (`BaseCombat.cpp:549`).
#[inline]
#[must_use]
pub fn dual_wield_damage(mob: &Mob, list: &ItemList) -> i32 {
    let ldam = get_item_ability(&mob.equip[6], EF_DAMAGE2, list) + get_item_ability(&mob.equip[6], EF_DAMAGE, list);
    let rdam = get_item_ability(&mob.equip[7], EF_DAMAGE2, list) + get_item_ability(&mob.equip[7], EF_DAMAGE, list);
    let lidx = i32::from(mob.equip[6].index);
    let ridx = i32::from(mob.equip[7].index);
    let ltype = (lidx > 0 && lidx < MAX_ITEMLIST as i32)
        .then(|| list.get(lidx))
        .flatten()
        .map_or(0, |e| i32::from(e.unique));
    let rtype = (ridx > 0 && ridx < MAX_ITEMLIST as i32)
        .then(|| list.get(ridx))
        .flatten()
        .map_or(0, |e| i32::from(e.unique));

    if ltype == 0 || rtype == 0 {
        ldam.max(rdam)
    } else if ltype == 47 && rtype == 45 {
        ldam
    } else {
        let mut multi = if ltype == rtype { 50 } else { 30 };
        if mob.class == 0 && (mob.learned_skill[0] & 0x200) != 0 {
            multi += 15;
        }
        if mob.class == 3 && (mob.learned_skill[0] & 0x400) != 0 {
            multi += 10;
        }
        if ldam <= rdam {
            multi * ldam / 100 + rdam
        } else {
            multi * rdam / 100 + ldam
        }
    }
}

/// Sums equipment ability `eff_type` respecting slot exemptions and dual-wield rules (`BaseCombat.cpp:519`).
#[must_use]
pub fn get_mob_ability(mob: &Mob, eff_type: u8, list: &ItemList) -> i32 {
    if eff_type == EF_RANGE {
        let mut val = get_max_ability(mob, eff_type, list);
        if val < 2 && mob.class == 3 && (mob.learned_skill[0] & 0x80000) != 0 {
            val = 2;
        }
        return val;
    }

    let mut value = 0i32;
    for (i, eq) in mob.equip.iter().enumerate() {
        if eq.index == 0 && i != 7 {
            continue;
        }
        if (eff_type == EF_DAMAGE && i == 6) || (eff_type == EF_MAGIC && i == 7) {
            continue;
        }
        if i == 7 && eff_type == EF_DAMAGE {
            value += dual_wield_damage(mob, list);
        } else {
            value += get_item_ability(eq, eff_type, list);
        }
    }
    value.max(0)
}

/// Helper reading item pointer analog safely (`GetItemPointer` from `BaseItem.cpp:1184`).
#[must_use]
pub fn get_item_slot<'a>(
    mob: &'a Mob,
    cargo: &'a [Item; dbsrv_core::protocol::MAX_CARGO],
    place: i32,
    pos: usize,
) -> Option<&'a Item> {
    let slot = match place {
        0 => mob.equip.get(pos)?,
        1 => mob.carry.get(pos)?,
        2 => cargo.get(pos)?,
        _ => return None,
    };
    let idx = i32::from(slot.index);
    (idx >= 0 && idx < MAX_ITEMLIST as i32).then_some(slot)
}
