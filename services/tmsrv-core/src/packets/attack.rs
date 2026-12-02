//! Single-target & AoE attack packet builders (`GetFunc.cpp:1291-1875`).

use dbsrv_core::prng::W2Rng;

use crate::combat::get_damage;
use crate::entities::ServerMob;
use crate::tables::spell::SpellTable;
use crate::tables::{ESCENE_FIELD, MAX_TARGET, MAX_USER};
use crate::world::get_distance;
use crate::world::grid::get_attribute;
use crate::world::terrain::AttributeMap;

use super::MsgAttack;

fn select_npc_skill(
    mobs: &[ServerMob],
    mob_idx: usize,
    target_idx: usize,
    spells: &SpellTable,
    rng: &mut W2Rng,
    msg: &mut MsgAttack,
    resist: &mut i32,
) -> Option<(usize, i32)> {
    let m = &mobs[mob_idx];
    let t = &mobs[target_idx];
    let dis = get_distance(m.target_x, m.target_y, t.target_x, t.target_y);
    let (mut special, special2) = if dis >= 3 {
        (i32::from(m.mob.short_skill[2]), i32::from(m.mob.short_skill[3]))
    } else {
        (i32::from(m.mob.short_skill[0]), i32::from(m.mob.short_skill[1]))
    };
    msg.motion = 0;
    if special == 255 {
        special = -1;
    }
    match special {
        121 => {
            msg.skill_index = 103;
            msg.skill_parm = 5;
        }
        122 => {
            msg.skill_index = 105;
            msg.skill_parm = 1;
        }
        123 => {
            msg.skill_index = 101;
            msg.skill_parm = 1;
        }
        124 => {
            msg.skill_index = 101;
            msg.skill_parm = 2;
        }
        125 => {
            msg.skill_index = 40;
            msg.skill_parm = 1;
        }
        126 => {
            msg.skill_index = 40;
            msg.skill_parm = 2;
        }
        127 => {
            msg.skill_index = 40;
            msg.skill_parm = 3;
        }
        128 => {
            msg.skill_index = 33;
            msg.skill_parm = (-4i8) as u8;
            msg.motion = (-4i8) as u8;
        }
        _ => {
            msg.skill_index = special as i16;
            msg.skill_parm = 1;
        }
    }

    if special2 != 0 {
        msg.motion = 4;
        let roll4 = i32::from(rng.next_u16()) % 4;
        match special2 {
            3 => {
                if roll4 <= 1 {
                    msg.motion += 1;
                }
            }
            6 => msg.motion += if roll4 > 1 { 2 } else { 1 },
            7 => msg.motion += if roll4 == 1 { 1 } else { 2 },
            15 => match roll4 {
                1 => msg.motion += 1,
                2 => msg.motion += 2,
                3 => msg.motion += 3,
                _ => {}
            },
            24 => msg.motion += if roll4 > 1 { 4 } else { 3 },
            27 => match roll4 {
                1 => msg.motion += 1,
                2 => msg.motion += 3,
                3 => msg.motion += 4,
                _ => {}
            },
            23 => match roll4 {
                1 => msg.motion += 1,
                2 => msg.motion += 2,
                3 => msg.motion += 4,
                _ => {}
            },
            _ => msg.skill_parm = 1,
        }
    }

    let rand100 = i32::from(rng.next_u16()) % 100;
    if m.mob.short_skill[3] != 255 && (25..=64).contains(&rand100) {
        let skillb3 = i32::from(m.mob.short_skill[3]);
        let inst = spells.get(skillb3).map_or(0, |s| s.instance_type);
        let leader = if m.leader <= 0 { mob_idx } else { m.leader as usize };
        let hp = (m.mob.current_score.hp * 10) / (m.mob.current_score.max_hp + 1);
        let lhp = (mobs[leader].mob.current_score.hp * 10) / (mobs[leader].mob.current_score.max_hp + 1);
        if inst == 6 && (hp <= 8 || lhp <= 8) {
            let heal_mob = if hp > lhp { leader } else { mob_idx };
            msg.skill_index = inst as i16;
            return Some((heal_mob, mobs[heal_mob].mob.current_score.max_hp / 10));
        }
    }

    if m.mob.short_skill[0] != 255 && (0..=49).contains(&rand100) {
        let s = i32::from(m.mob.short_skill[0]);
        msg.skill_index = s as i16;
        *resist = spells.get(s).map_or(-2, |sp| sp.instance_type - 2);
    } else if m.mob.short_skill[1] != 255 && (50..=84).contains(&rand100) {
        let s = i32::from(m.mob.short_skill[1]);
        msg.skill_index = s as i16;
        *resist = spells.get(s).map_or(-2, |sp| sp.instance_type - 2);
    } else if m.mob.short_skill[2] != 255 && (85..=99).contains(&rand100) {
        let s = i32::from(m.mob.short_skill[2]);
        msg.skill_index = s as i16;
        *resist = spells.get(s).map_or(-2, |sp| sp.instance_type - 2);
    }
    None
}

fn finish_physical_hit(
    mobs: &mut [ServerMob],
    mob_idx: usize,
    target_idx: usize,
    resist: i32,
    attr: &AttributeMap,
    rng: &mut W2Rng,
    clamp_reflect_to_one: bool,
) -> i32 {
    let mut dam = get_damage(
        mobs[mob_idx].mob.current_score.damage,
        mobs[target_idx].mob.current_score.ac,
        0,
        rng,
    );
    if (0..=3).contains(&resist) {
        let r = i32::from(mobs[target_idx].mob.resist[resist as usize] as i8);
        dam = (200 - r) * dam / 100;
    }
    if dam > 0 && target_idx < MAX_USER && mobs[target_idx].reflect_damage > 0 {
        dam -= mobs[target_idx].reflect_damage;
        if clamp_reflect_to_one && dam <= 0 {
            dam = 1;
        } else if !clamp_reflect_to_one && dam < 0 {
            dam = 0;
        }
    }
    if dam > 0 {
        if (mob_idx < MAX_USER || mobs[mob_idx].mob.clan == 4)
            && (target_idx < MAX_USER || mobs[target_idx].mob.clan == 4)
        {
            dam = 3 * dam / 10;
            let at_t = get_attribute(attr, mobs[target_idx].target_x, mobs[target_idx].target_y);
            let at_m = get_attribute(attr, mobs[mob_idx].target_x, mobs[mob_idx].target_y);
            if (at_t & 1) != 0 || (at_t & 0x40) == 0 || (at_m & 1) != 0 || (at_m & 0x40) == 0 {
                dam = 0;
            }
        }
        let m_lead = if mobs[mob_idx].leader == 0 {
            mob_idx as i32
        } else {
            mobs[mob_idx].leader
        };
        let t_lead = if mobs[target_idx].leader == 0 {
            target_idx as i32
        } else {
            mobs[target_idx].leader
        };
        let mut m_guild = i32::from(mobs[mob_idx].mob.guild);
        let mut t_guild = i32::from(mobs[target_idx].mob.guild);
        if m_guild == 0 && t_guild == 0 {
            m_guild = -1;
        }
        if target_idx < MAX_USER && mobs[target_idx].guild_disable != 0 {
            t_guild = -2;
        }
        if m_lead == t_lead || m_guild == t_guild {
            mobs[mob_idx].current_target = 0;
            dam = 0;
        }
    }
    dam
}

/// Builds a single-target `MSG_AttackOne` (`GetFunc.cpp::GetAttack`).
#[must_use]
pub fn build_attack_one(
    mobs: &mut [ServerMob],
    mob_idx: usize,
    target_idx: usize,
    current_time: u32,
    spells: &SpellTable,
    attr: &AttributeMap,
    rng: &mut W2Rng,
) -> MsgAttack {
    let mut msg = MsgAttack {
        id: ESCENE_FIELD,
        attacker_id: mob_idx as u16,
        client_tick: current_time,
        pos_x: mobs[mob_idx].target_x as u16,
        pos_y: mobs[mob_idx].target_y as u16,
        target_x: mobs[target_idx].target_x as u16,
        target_y: mobs[target_idx].target_y as u16,
        req_mp: -1,
        current_mp: -1,
        skill_index: -1,
        motion: (i32::from(rng.next_u16()) % 3 + 4) as u8,
        ..MsgAttack::default()
    };
    msg.dam[0].target_id = target_idx as u16;

    let mut resist = -1;
    if mob_idx >= MAX_USER
        && let Some((heal_mob, heal_amt)) =
            select_npc_skill(mobs, mob_idx, target_idx, spells, rng, &mut msg, &mut resist)
    {
        msg.dam[0].target_id = heal_mob as u16;
        msg.dam[0].damage = heal_amt;
        return msg;
    }

    let dam = finish_physical_hit(mobs, mob_idx, target_idx, resist, attr, rng, true);
    msg.progress = 52_428;
    msg.dam[0].damage = dam;
    msg
}

/// Builds a multi-target `MSG_Attack` (`GetFunc.cpp::GetAttackArea`).
#[must_use]
pub fn build_attack_area(
    mobs: &mut [ServerMob],
    mob_idx: usize,
    current_time: u32,
    spells: &SpellTable,
    attr: &AttributeMap,
    rng: &mut W2Rng,
) -> MsgAttack {
    let mut msg = MsgAttack {
        id: ESCENE_FIELD,
        attacker_id: mob_idx as u16,
        client_tick: current_time,
        pos_x: mobs[mob_idx].target_x as u16,
        pos_y: mobs[mob_idx].target_y as u16,
        req_mp: -1,
        current_mp: -1,
        skill_index: -1,
        motion: (i32::from(rng.next_u16()) % 3 + 4) as u8,
        ..MsgAttack::default()
    };

    for i in 0..MAX_TARGET {
        let eid = mobs[mob_idx].enemy_list[i];
        if eid > 0 && (eid as usize) < mobs.len() {
            msg.dam[i].target_id = eid as u16;
        }
    }

    let mut resist = -1;
    for i in 0..MAX_TARGET {
        let tid = msg.dam[i].target_id as usize;
        if tid == 0 {
            continue;
        }
        msg.target_x = mobs[tid].target_x as u16;
        msg.target_y = mobs[tid].target_y as u16;

        if mob_idx >= MAX_USER
            && let Some((heal_mob, heal_amt)) = select_npc_skill(mobs, mob_idx, tid, spells, rng, &mut msg, &mut resist)
        {
            msg.dam[0].target_id = heal_mob as u16;
            msg.dam[0].damage = heal_amt;
            return msg;
        }
        msg.dam[i].damage = finish_physical_hit(mobs, mob_idx, tid, resist, attr, rng, false);
    }
    msg
}
