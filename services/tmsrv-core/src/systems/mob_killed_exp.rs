//! PvE party experience scaling, Hold penalty drainage, daily EXP log, and ranking packet (`MobKilled_Exp.cpp`).

use dbsrv_core::protocol::{
    CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_CELESTIAL_CS, CLASS_MASTER_MORTAL, CLASS_MASTER_SCELESTIAL,
};

use crate::entities::progression::get_exp_apply;
use crate::packets::send_packets::{RankingWire, encode_update_exp_ranking};
use crate::systems::mob_killed_state::{MobKilledContext, MobKilledSink};
use crate::tables::mob_killed_tables::MSG_UPDATE_EXP_RANKING_OPCODE;
use crate::tables::{MAX_LEVEL, MAX_PARTY, MAX_USER};

const UNK_1: i32 = 30;

fn scale_celestial_exp(mut exp: i32, my_level: i32) -> i32 {
    if my_level < 120 {
        exp /= 10;
    } else if my_level < 150 {
        exp /= 20;
    } else if my_level < 170 {
        exp /= 40;
    } else if my_level < 180 {
        exp /= 80;
    } else if my_level < 190 {
        exp /= 160;
    } else {
        exp /= 320;
    }
    exp
}

fn apply_party_member_exp(
    ctx: &mut MobKilledContext<'_, '_, '_>,
    sink: &mut dyn MobKilledSink,
    target: usize,
    conn: usize,
    party: usize,
    e_mob: i32,
    cap_to_emob: bool,
) {
    let target_exp = ctx.spawn.world.mobs[target].mob.exp as i32;
    let target_level = i32::from(ctx.spawn.world.mobs[target].mob.current_score.level);
    let party_level = i32::from(ctx.spawn.world.mobs[party].mob.current_score.level);
    let is_exp = get_exp_apply(
        &ctx.spawn.world.mobs[party].extra,
        target_exp,
        party_level,
        target_level,
    );

    let cm = ctx.spawn.world.mobs[party].extra.class_master;
    let mut my_level = party_level;
    if cm != CLASS_MASTER_MORTAL && cm != CLASS_MASTER_ARCH {
        my_level += MAX_LEVEL + 1;
    }
    let denom = UNK_1 + my_level;
    if denom == 0 {
        return;
    }
    let mut exp = denom.wrapping_mul(is_exp) / denom;
    if exp <= 0 || exp > 10_000_000 {
        return;
    }

    if cm != CLASS_MASTER_MORTAL && cm != CLASS_MASTER_ARCH {
        exp = scale_celestial_exp(exp, my_level);
    }
    exp = 6 * exp / 10;
    if cap_to_emob && exp > e_mob {
        exp = e_mob;
    }

    // Legacy quirk preserved: checks `pMob[conn].ExpBonus` rather than `pMob[party].ExpBonus`.
    let killer_bonus = ctx.spawn.world.mobs[conn].exp_bonus;
    if killer_bonus > 0 && killer_bonus < 500 {
        exp += exp * killer_bonus / 100;
    }
    let party_clan = ctx.spawn.world.mobs[party].mob.clan;
    if ctx.state.rvr_bonus != 0 && ctx.state.rvr_bonus == i32::from(party_clan) {
        exp += (exp * 10) / 100;
    }
    let newbie = ctx.spawn.world.newbie_event_server;
    if newbie != 0
        && i32::from(ctx.spawn.world.mobs[party].mob.current_score.level) < 100
        && cm != CLASS_MASTER_CELESTIAL
        && cm != CLASS_MASTER_CELESTIAL_CS
        && cm != CLASS_MASTER_SCELESTIAL
    {
        exp += exp / 4;
    }
    if ctx.state.double_mode != 0 {
        exp *= 2;
    }
    if ctx.state.kefra_live == 0 {
        exp /= 2;
    }
    if newbie != 0 {
        exp += (exp * 15) / 100;
    } else {
        exp -= (exp * 15) / 100;
    }

    let yday = ctx.state.current_yday;
    let m = &mut ctx.spawn.world.mobs[party];
    if yday != m.extra.day_log_year_day {
        m.extra.day_log_exp = 0;
    }
    m.extra.day_log_year_day = yday;
    m.extra.day_log_exp += i64::from(exp);

    let hold = m.extra.hold as u32;
    let exp_u = exp as u32;
    if hold > 0 && exp_u >= hold {
        let mut nhold = hold.wrapping_sub(exp_u) as i32;
        if nhold < 0 {
            nhold = 0;
        }
        exp = exp.wrapping_sub(hold as i32);
        m.extra.hold = nhold;
    } else if hold > 0 && exp_u < hold {
        m.extra.hold = hold.wrapping_sub(exp_u) as i32;
        return;
    }

    m.mob.exp += i64::from(exp);
    let rank = RankingWire {
        name: &m.mob.mob_name,
        value: m.mob.exp,
        class_master: i32::from(m.extra.class_master),
        level: i32::from(m.mob.current_score.level),
        class: i32::from(m.mob.class),
    };
    let pkt = encode_update_exp_ranking(
        MSG_UPDATE_EXP_RANKING_OPCODE,
        party as i16,
        ctx.spawn.world.current_time,
        &rank,
    );
    sink.on_db_send_packet(&pkt);
}

/// Distributes PvE EXP across eligible party members in Pesa A/M/N or AOI field (`ProcessMobKilledExp`).
pub fn process_mob_killed_exp(
    ctx: &mut MobKilledContext<'_, '_, '_>,
    sink: &mut dyn MobKilledSink,
    target: usize,
    conn: usize,
    leader: i32,
) -> bool {
    let mob_exp = get_exp_apply(
        &ctx.spawn.world.mobs[conn].extra,
        ctx.spawn.world.mobs[target].mob.exp as i32,
        i32::from(ctx.spawn.world.mobs[conn].mob.current_score.level),
        i32::from(ctx.spawn.world.mobs[target].mob.current_score.level),
    );
    let unk_3 = i32::from(ctx.spawn.world.mobs[conn].extra.class_master);
    if unk_3 <= 0 || unk_3 > MAX_PARTY as i32 {
        return false;
    }

    let (tx, ty) = (ctx.spawn.world.mobs[conn].target_x, ctx.spawn.world.mobs[conn].target_y);
    for i in 0..=MAX_PARTY {
        let party_id = if leader != 0 && i < MAX_PARTY {
            if leader > 0 && (leader as usize) < ctx.spawn.world.mobs.len() {
                i32::from(ctx.spawn.world.mobs[leader as usize].party_list[i])
            } else {
                0
            }
        } else {
            leader
        };
        if party_id <= 0 || (party_id as usize) >= MAX_USER {
            continue;
        }
        let party = party_id as usize;
        if ctx.spawn.world.mobs[party].mob.current_score.hp <= 0 {
            continue;
        }
        let (px, py) = (
            ctx.spawn.world.mobs[party].target_x,
            ctx.spawn.world.mobs[party].target_y,
        );
        let in_pesa = (tx / 128 == 9 && px / 128 == 9 && ty / 128 == 1 && py / 128 == 1)
            || (tx / 128 == 8 && px / 128 == 8 && ty / 128 == 2 && py / 128 == 2)
            || (tx / 128 == 10 && px / 128 == 10 && ty / 128 == 2 && py / 128 == 2);
        if in_pesa {
            apply_party_member_exp(ctx, sink, target, conn, party, mob_exp, false);
        } else if (px - 16..=px + 16).contains(&tx) && (py - 16..=py + 16).contains(&ty) {
            apply_party_member_exp(ctx, sink, target, conn, party, mob_exp, true);
        }
    }
    true
}
