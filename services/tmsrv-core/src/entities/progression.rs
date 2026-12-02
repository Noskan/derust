//! `CMob` progression, full `GetCurrentScore`, `CheckGetLevel`, `GetExpApply`, and `GetParryRate`.

use dbsrv_core::protocol::account_types::{Mob, MobExtra};

use crate::items::ability::{get_item_ability, get_item_ability_soa};
use crate::items::sanc::{get_item_gem, get_item_sanc};
use crate::scores::bonus_points::get_bonus_score_point;
use crate::scores::current_score::{get_current_score, get_current_score_soa};
use crate::scores::get_mob_ability;
use crate::tables::effects::{
    EF_AC, EF_DAMAGE, EF_HWORDGUILD, EF_LWORDGUILD, EF_PARRY, EF_RESIST1, EF_RESIST2, EF_RESIST3, EF_RESIST4,
};
use crate::tables::item_list::ItemList;
use crate::tables::item_tables::{
    CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_CELESTIAL_CS, CLASS_MASTER_MORTAL, CLASS_MASTER_SCELESTIAL,
    INCREMENT_HP, INCREMENT_MP,
};
use crate::tables::world_tables::{NEXT_LEVEL, NEXT_LEVEL_CELESTIAL};
use crate::tables::{MAX_CLEVEL, MAX_ITEMLIST, MAX_LEVEL, MAX_USER, REF_10, REF_11, REF_12, REF_13, REF_14, REF_15};

use super::{ServerMob, UserSessionView};

/// Recomputes live combat scores, resists, weapon damage, fairy/gem bonuses (`CMob::GetCurrentScore`).
pub fn compute_mob_current_score(
    mob: &mut ServerMob,
    idx: usize,
    users: &mut [UserSessionView],
    npc_gen_resists: &[[u8; 4]],
    list: &ItemList,
    use_soa: bool,
) {
    compute_mob_current_score_inner(mob, idx, users, npc_gen_resists, list, use_soa, true);
}

fn compute_mob_current_score_inner(
    mob: &mut ServerMob,
    idx: usize,
    users: &mut [UserSessionView],
    npc_gen_resists: &[[u8; 4]],
    list: &ItemList,
    use_soa: bool,
    reset_self_clan: bool,
) {
    if reset_self_clan && idx < MAX_USER {
        mob.mob.clan = 0;
    }
    if idx < MAX_USER && i32::from(mob.mob.base_score.level) < 2000 {
        for (slot, eff) in [EF_RESIST1, EF_RESIST2, EF_RESIST3, EF_RESIST4].into_iter().enumerate() {
            let v = get_mob_ability(&mob.mob, eff, list).clamp(i32::from(i8::MIN), 100);
            mob.mob.resist[slot] = v as u8;
        }
        mob.mob.equip[0].effects[0].effect = 0;
        mob.mob.equip[0].effects[0].value = 0;
        mob.mob.rsv = 0;
    } else if idx >= MAX_USER {
        let gene = mob.generate_index;
        if gene > 0
            && let Some(resist) = npc_gen_resists.get(gene as usize)
        {
            for (slot, mut r) in resist.iter().copied().enumerate() {
                if r > 100 {
                    r = 50;
                }
                mob.mob.resist[slot] = r;
            }
        }
        mob.mob.rsv = 0;
    }

    mob.parry = get_mob_ability(&mob.mob, EF_PARRY, list);
    if idx < MAX_USER
        && let Some(user) = users.get_mut(idx)
    {
        user.range = 23;
    }

    let is_summon = idx >= MAX_USER;
    let out = if use_soa {
        get_current_score_soa(&mut mob.mob, &mob.affect, &mob.extra, is_summon, list)
    } else {
        get_current_score(&mut mob.mob, &mob.affect, &mob.extra, is_summon, list)
    };
    mob.exp_bonus = out.exp_bonus;
    mob.force_mob_damage = out.force_mob_damage;
    mob.accuracy = out.accuracy;
    mob.hp_abs = out.abs_hp;
    mob.force_damage = out.force_damage;
    mob.drop_bonus = 0;
    mob.reflect_damage = 0;

    match mob.mob.equip[13].index {
        3900 | 3903 | 3906 | 3911 | 3912 | 3913 => mob.exp_bonus += 16,
        3901 => mob.drop_bonus += 32,
        3902 | 3905 | 3908 => {
            mob.exp_bonus += 32;
            mob.drop_bonus += 16;
        }
        3904 | 3907 => mob.exp_bonus += 32,
        _ => {}
    }

    if (mob.mob.learned_skill[0] & (1 << 28)) != 0 {
        mob.accuracy += 50;
    }
    if idx < MAX_USER {
        for r in &mut mob.mob.resist {
            if (*r as i8) < 0 {
                *r = 0;
            }
        }
    }

    mob.mob.current_score.hp = mob.mob.current_score.hp.min(mob.mob.current_score.max_hp);
    mob.mob.current_score.mp = mob.mob.current_score.mp.min(mob.mob.current_score.max_mp);

    let item_ab = |it, eff| {
        if use_soa {
            get_item_ability_soa(it, eff, list)
        } else {
            get_item_ability(it, eff, list)
        }
    };
    let w1 = item_ab(&mob.mob.equip[6], EF_DAMAGE);
    let w2 = item_ab(&mob.mob.equip[7], EF_DAMAGE);
    let (mut fw1, mut fw2) = (w1 / 2, w2 / 2);
    if ((mob.mob.learned_skill[0] & (1 << 10)) != 0 && mob.mob.class == 3)
        || ((mob.mob.learned_skill[0] & (1 << 9)) != 0 && mob.mob.class == 0)
    {
        fw1 = w1;
        fw2 = w2;
    }
    if mob.mob.class == 2 {
        if (mob.mob.learned_skill[0] & (1 << 17)) != 0 {
            mob.reflect_damage += (i32::from(mob.mob.current_score.special[3]) + 1) / 6;
        }
        if (mob.mob.learned_skill[0] & (1 << 19)) != 0
            && list
                .get(i32::from(mob.mob.equip[7].index))
                .is_some_and(|e| e.pos == 128)
        {
            mob.mob.current_score.ac += (item_ab(&mob.mob.equip[7], EF_AC) + 1) / 7;
        }
    }
    mob.weapon_damage = if w1 >= w2 { w1 + fw2 } else { w2 + fw1 };

    for eq in [&mob.mob.equip[6], &mob.mob.equip[7]] {
        if let Some(entry) = list.get(i32::from(eq.index))
            && (entry.pos == 64 || entry.pos == 192)
            && get_item_sanc(eq) >= 9
        {
            mob.weapon_damage += 40;
        }
    }

    for eq in &mob.mob.equip {
        let item_id = i32::from(eq.index);
        if item_id <= 0 || item_id >= MAX_ITEMLIST as i32 {
            continue;
        }
        let Some(entry) = list.get(item_id) else {
            continue;
        };
        let gem = get_item_gem(eq);
        let sanc = get_item_sanc(eq);
        match entry.grade {
            5 => mob.drop_bonus += 8,
            7 => mob.exp_bonus += 2,
            8 => mob.reflect_damage += 20,
            _ => {}
        }
        let ref_scale = match sanc {
            REF_10 => 1,
            REF_11 => 2,
            REF_12 => 3,
            REF_13 => 4,
            REF_14 => 5,
            REF_15 => 6,
            _ => 0,
        };
        match gem {
            0 => mob.drop_bonus += 8,
            1 => mob.force_damage += if entry.grade == 6 { 80 } else { 40 } * ref_scale,
            2 => mob.exp_bonus += 2,
            3 => mob.reflect_damage += if entry.grade == 8 { 80 } else { 40 } * ref_scale,
            _ => {}
        }
    }

    mob.pvp_damage = (get_mob_ability(&mob.mob, EF_HWORDGUILD, list) + 1) / 10;
    mob.reflect_pvp = (get_mob_ability(&mob.mob, EF_LWORDGUILD, list) + 1) / 10;
}

/// Checks XP thresholds (`0..=4`), applies level-up HP/MP/bonus stats, and refreshes scores (`CMob::CheckGetLevel`).
pub fn check_get_level(
    mob: &mut ServerMob,
    _idx: usize,
    users: &mut [UserSessionView],
    npc_gen_resists: &[[u8; 4]],
    list: &ItemList,
    use_soa: bool,
) -> i32 {
    let cls = mob.mob.class as usize;
    let cur = i32::from(mob.mob.base_score.level);
    if !(0..MAX_LEVEL).contains(&cur) || cls >= 4 {
        return 0;
    }

    let cm = mob.extra.class_master;
    let max_level = if cm == CLASS_MASTER_MORTAL || cm == CLASS_MASTER_ARCH {
        MAX_LEVEL
    } else if cm == CLASS_MASTER_CELESTIAL || cm == CLASS_MASTER_SCELESTIAL || cm == CLASS_MASTER_CELESTIAL_CS {
        MAX_CLEVEL
    } else {
        0
    };
    if cur >= max_level {
        return 0;
    }

    let exp = mob.mob.exp;
    let table = if max_level == MAX_LEVEL {
        &NEXT_LEVEL
    } else {
        &NEXT_LEVEL_CELESTIAL
    };
    let cur_exp = table[cur as usize];
    let next_exp = table[(cur + 1) as usize];
    let delta = (next_exp - cur_exp) / 4;
    let seg1 = cur_exp + delta;
    let seg2 = cur_exp + delta * 2;
    let seg3 = cur_exp + delta * 3;

    if cm == CLASS_MASTER_CELESTIAL
        && ((cur == 39 && mob.extra.celestial_quests[0] == 0) || (cur == 89 && mob.extra.celestial_quests[1] == 0))
    {
        return 0;
    }
    if cm == CLASS_MASTER_ARCH
        && ((cur == 354 && mob.extra.arch_quests[2] == 0) || (cur == 369 && mob.extra.arch_quests[3] == 0))
    {
        return 0;
    }

    let ret = if exp >= next_exp {
        mob.mob.base_score.level += 1;
        mob.mob.base_score.max_hp += INCREMENT_HP[cls];
        mob.mob.base_score.max_mp += INCREMENT_MP[cls];
        mob.mob.current_score.hp = mob.mob.current_score.max_hp;
        mob.mob.current_score.mp = mob.mob.current_score.max_mp;

        if cm == CLASS_MASTER_MORTAL || cm == CLASS_MASTER_ARCH {
            mob.mob.skill_bonus += if mob.mob.base_score.level >= 200 { 4 } else { 3 };
            mob.mob.special_bonus += 2;
            get_bonus_score_point(&mut mob.mob, &mob.extra);
            mob.mob.base_score.ac += 1;
        } else if matches!(
            cm,
            CLASS_MASTER_CELESTIAL | CLASS_MASTER_SCELESTIAL | CLASS_MASTER_CELESTIAL_CS
        ) {
            get_bonus_score_point(&mut mob.mob, &mob.extra);
            mob.mob.base_score.ac += 1;
        }
        mob.segment = 0;
        compute_mob_current_score_inner(mob, 0, users, npc_gen_resists, list, use_soa, false);
        4
    } else if exp >= seg3 && mob.segment < 3 {
        mob.segment = 3;
        3
    } else if exp >= seg2 && mob.segment < 2 {
        mob.segment = 2;
        2
    } else if exp >= seg1 && mob.segment < 1 {
        mob.segment = 1;
        1
    } else {
        return 0;
    };

    if (1..=3).contains(&ret) {
        mob.mob.current_score.hp = mob.mob.current_score.max_hp;
        mob.mob.current_score.mp = mob.mob.current_score.max_mp;
        compute_mob_current_score_inner(mob, 0, users, npc_gen_resists, list, use_soa, false);
    }
    ret
}

/// Scales XP gain by level gap and Arch/Celestial quest gates (`GetFunc.cpp::GetExpApply`).
#[must_use]
pub fn get_exp_apply(extra: &MobExtra, mut exp: i32, mut attacker: i32, target: i32) -> i32 {
    if extra.class_master == CLASS_MASTER_ARCH && exp > 0 {
        if (attacker >= 354 && extra.arch_quests[2] == 0) || (attacker >= 369 && extra.arch_quests[3] == 0) {
            return 0;
        }
        exp = ((f64::from(exp)) * 0.50) as i32;
    } else if extra.class_master == CLASS_MASTER_CELESTIAL
        && exp > 0
        && ((attacker >= 39 && extra.celestial_quests[0] == 0) || (attacker >= 89 && extra.celestial_quests[1] == 0))
    {
        return 0;
    }

    if matches!(
        extra.class_master,
        CLASS_MASTER_CELESTIAL | CLASS_MASTER_SCELESTIAL | CLASS_MASTER_CELESTIAL_CS
    ) && exp > 0
    {
        attacker = MAX_LEVEL;
    }

    if target > MAX_LEVEL + 1 || attacker < 0 || target < 0 {
        return exp;
    }

    attacker += 1;
    let target_l = target + 1;
    let mut multiexp = (target_l * 100) / attacker;
    if multiexp < 80 && attacker >= 50 {
        multiexp = multiexp * 2 - 100;
    } else if multiexp > 200 {
        multiexp = 200;
    }
    multiexp = multiexp.max(0);
    (exp * multiexp + 1) / 100
}

/// Computes target parry rate clamped to `1..=650` (`GetFunc.cpp::GetParryRate`).
#[must_use]
pub fn get_parry_rate(mob: &Mob, add: i32, attacker_dex: i32, attacker_rsv: i32) -> i32 {
    let add = add.clamp(0, 100);
    let target_dex = i32::from(mob.current_score.dex_stat).min(1000);
    let parry1 = (i32::from(mob.current_score.dex_stat) - 1000).clamp(0, 2000);
    let parry2 = (i32::from(mob.current_score.dex_stat) - 3000).max(0);
    let mut rate = target_dex / 2 + add + parry1 / 4 + parry2 / 8 - attacker_dex;
    if (attacker_rsv & 0x20) != 0 {
        rate += 100;
    }
    if (attacker_rsv & 0x80) != 0 {
        rate += 50;
    }
    if (attacker_rsv & 0x200) != 0 {
        rate += 50;
    }
    rate.clamp(1, 650)
}
