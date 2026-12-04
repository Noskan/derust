//! Pre-attack timing/class/skill/mortar validation, physical hit calculation, and post-attack level-up (`_MSG_Attack.cpp`).

use core::fmt::Write as _;

use crate::combat::skill_damage::get_skill_damage;
use crate::combat::{get_damage, get_double_critical, get_skill_damage_raw};
use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::dispatch::unicast::{send_emotion, send_etc, send_score};
use crate::entities::progression::check_get_level;
use crate::entities::{get_pk_point, set_pk_point};
use crate::items::sanc::get_item_sanc;
use crate::packets::attack_wire::{MSG_ATTACK_TWO_SIZE, MsgAttackWire};
use crate::packets::builders::build_create_mob;
use crate::systems::attack_state::{
    AttackContext, AttackSink, NN_1_QUARTERS_BONUS, NN_2_QUARTERS_BONUS, NN_3_QUARTERS_BONUS, NN_LEVEL_UP,
    send_attack_lang,
};
use crate::systems::client_state::{StackLog, cstr_cow};
use crate::systems::session_core::add_crack_error;
use crate::tables::db_message_tables::SKIPCHECKTICK;
use crate::tables::{
    HitRateTable, MAX_GRIDX, MAX_GRIDY, MAX_ITEM, MAX_SKILL, MAX_SKILLINDEX, MAX_USER, MSG_CREATE_MOB_OPCODE,
};
use crate::world::get_distance;

#[inline(never)]
pub(crate) fn precheck_timing_and_skill(
    ctx: &mut AttackContext<'_, '_, '_>,
    sink: &mut dyn AttackSink,
    conn: usize,
    pkt: &mut MsgAttackWire,
    client_tick: u32,
) -> Option<(i32, i32, i32)> {
    let skip = SKIPCHECKTICK as u32;
    let last_tick_raw = ctx.sess.session.ext[conn].last_attack_tick;

    let mut last_attack_tick: u32 = 0;
    if client_tick != skip && last_tick_raw != SKIPCHECKTICK && client_tick < (last_tick_raw as u32).wrapping_add(800) {
        let acc_b = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        let mut msg = StackLog::<128>::new();
        let _ = write!(
            &mut msg,
            "err,attack {} {} 800ms limit",
            client_tick as i32, last_tick_raw
        );
        sink.on_user_log(msg.as_str(), &cstr_cow(&acc_b), ip);
        let _ = add_crack_error(ctx.sess, sink, conn, 1, 107);
        return None;
    }
    if client_tick != skip && last_tick_raw != SKIPCHECKTICK {
        if client_tick < (last_tick_raw as u32).wrapping_sub(100) {
            let _ = add_crack_error(ctx.sess, sink, conn, 4, 7);
        }
        last_attack_tick = last_tick_raw as u32;
        ctx.sess.session.ext[conn].last_attack_tick = client_tick as i32;
        ctx.sess.session.ext[conn].last_attack = i32::from(pkt.skill_index);
    }
    if client_tick != skip {
        let now = ctx.sess.world.state.current_time;
        let check15 = if now <= 0x1D4C0 {
            0u32
        } else {
            now.wrapping_sub(120_000)
        };
        if client_tick > now.wrapping_add(15_000) || client_tick < check15 {
            let acc_b = ctx.sess.world.users[conn].account_name;
            let ip = ctx.sess.world.users[conn].ip;
            sink.on_user_log("etc,clienttime faster than 15 sec - MSG_ATTACK", &cstr_cow(&acc_b), ip);
            let _ = add_crack_error(ctx.sess, sink, conn, 1, 107);
            return None;
        }
        ctx.sess.session.ext[conn].last_attack_tick = client_tick as i32;
        ctx.sess.session.ext[conn].last_combat_time = Some(now);
    }

    let skill_num = i32::from(pkt.skill_index);
    if (0..MAX_SKILLINDEX as i32).contains(&skill_num) && client_tick != skip {
        if ctx.sess.spells.get(skill_num).is_some_and(|s| s.passive == 1) {
            return None;
        }
        if last_attack_tick != u32::MAX {
            let is_time = client_tick.wrapping_sub(last_attack_tick) as i32;
            if is_time < 700 {
                let acc_b = ctx.sess.world.users[conn].account_name;
                let ip = ctx.sess.world.users[conn].ip;
                let _ = add_crack_error(ctx.sess, sink, conn, 10, 30);
                let mut msg = StackLog::<128>::new();
                let _ = write!(&mut msg, "skill delay skillnum: {}-{is_time}", client_tick as i32);
                sink.on_user_log(msg.as_str(), &cstr_cow(&acc_b), ip);
                return None;
            }
        }
        ctx.sess.session.ext[conn].last_attack_tick = client_tick as i32;
        if (skill_num / 24) != i32::from(ctx.sess.world.mobs[conn].mob.class) && (skill_num / 24) <= 3 {
            let acc_b = ctx.sess.world.users[conn].account_name;
            let ip = ctx.sess.world.users[conn].ip;
            sink.on_user_log("MSG_Attack, Request other class skill", &cstr_cow(&acc_b), ip);
            return None;
        }
    }

    let mut level = 0i32;
    let mut delay = 100i32;
    let mut special = 0i32;
    if !(0..MAX_SKILLINDEX as i32).contains(&skill_num) {
        if (96..=MAX_SKILLINDEX as i32).contains(&skill_num) {
            if skill_num == 97 {
                let (mx, my) = (i32::from(pkt.pos_x), i32::from(pkt.pos_y));
                if mx <= 0 || mx >= MAX_GRIDX as i32 || my <= 0 || my >= MAX_GRIDY as i32 {
                    let acc_b = ctx.sess.world.users[conn].account_name;
                    let ip = ctx.sess.world.users[conn].ip;
                    sink.on_user_log("err,mortar invalid", &cstr_cow(&acc_b), ip);
                    return None;
                }
                let islot = usize::from(ctx.sess.world.item_grid.get(mx, my));
                if islot == 0
                    || islot >= MAX_ITEM
                    || ctx
                        .sess
                        .world
                        .ground_items
                        .get(islot)
                        .is_none_or(|g| g.item.index != 746)
                {
                    let acc_b = ctx.sess.world.users[conn].account_name;
                    let ip = ctx.sess.world.users[conn].ip;
                    sink.on_user_log("err,mortar invalid", &cstr_cow(&acc_b), ip);
                    return None;
                }
                pkt.motion = 1;
            } else if pkt.client_tick != skip {
                let learned = 1u32 << ((skill_num - 72) as u32 & 31);
                if (learned & ctx.sess.world.mobs[conn].mob.learned_skill[0]) == 0
                    && add_crack_error(ctx.sess, sink, conn, 208, 1)
                {
                    return None;
                }
            }
            level = i32::from(ctx.sess.world.mobs[conn].mob.current_score.level);
            delay += level;
            special = level;
        }
    } else {
        let skill_kind = skill_num % (MAX_SKILL as i32) / 8 + 1;
        if client_tick != skip {
            let learned_skill = 1u32 << ((skill_num % (MAX_SKILL as i32)) as u32);
            if (learned_skill & ctx.sess.world.mobs[conn].mob.learned_skill[0]) == 0
                && add_crack_error(ctx.sess, sink, conn, 8, 10)
            {
                return None;
            }
            if !(0..=3).contains(&skill_kind) {
                let acc_b = ctx.sess.world.users[conn].account_name;
                let ip = ctx.sess.world.users[conn].ip;
                sink.on_user_log("Skill kind out of bound - MSG_ATTACK", &cstr_cow(&acc_b), ip);
                return None;
            }
        }
        level = i32::from(ctx.sess.world.mobs[conn].mob.current_score.special[skill_kind as usize]);
        delay += level;
        special = level;
    }
    Some((level, delay, special))
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_physical_hit(
    ctx: &mut AttackContext<'_, '_, '_>,
    sink: &mut dyn AttackSink,
    hit_rates: &HitRateTable,
    conn: usize,
    idx: usize,
    slot_i: usize,
    master: i32,
    pkt: &mut MsgAttackWire,
    double_critical: &mut u8,
) -> Result<i64, bool> {
    let dis = get_distance(
        i32::from(pkt.pos_x),
        i32::from(pkt.pos_y),
        i32::from(pkt.target_x),
        i32::from(pkt.target_y),
    );
    if dis > ctx.sess.world.users[conn].range || dis > 23 {
        return Err(true);
    }
    if slot_i > 0
        && (pkt.raw_size as usize) < MSG_ATTACK_TWO_SIZE
        && ctx.sess.world.mobs[conn].mob.class != 3
        && (ctx.sess.world.mobs[conn].mob.learned_skill[0] & 0x40) == 0
    {
        let _ = add_crack_error(ctx.sess, sink, conn, 10, 24);
        return Err(false);
    }
    if slot_i == 0 {
        let (_, dc) = get_double_critical(
            &ctx.sess.world.mobs[conn].mob,
            hit_rates,
            Some(&mut ctx.sess.session.ext[conn].c_progress),
            &mut pkt.progress,
        );
        *double_critical = dc;
    }
    let mut dam = i64::from(ctx.sess.world.mobs[conn].mob.current_score.damage);
    if (*double_critical & 2) != 0 {
        let mult = if idx < MAX_USER { 13 } else { 15 };
        dam = ((i64::from(ctx.sess.world.rng.next_i32() % 2) + mult) * dam) / 10;
    }
    let ac = ctx.sess.world.mobs[idx].mob.current_score.ac * if idx < MAX_USER { 3 } else { 1 };
    dam = i64::from(get_damage(dam as i32, ac, master, ctx.sess.world.rng));
    if slot_i == 0
        && (pkt.raw_size as usize) >= MSG_ATTACK_TWO_SIZE
        && ctx.sess.world.mobs[conn].mob.class == 3
        && (ctx.sess.world.mobs[conn].mob.learned_skill[0] & 0x20_0000) != 0
        && (ctx.sess.world.rng.next_i32() % 4) == 0
    {
        let raw_sd = i32::from(ctx.sess.world.mobs[conn].mob.current_score.special[3])
            + i32::from(ctx.sess.world.mobs[conn].mob.current_score.str_stat);
        let acc = ctx.sess.world.mobs[idx].mob.current_score.ac;
        let mut sd = get_damage(raw_sd, acc, master, ctx.sess.world.rng);
        if sd > 0 {
            sd /= 2;
        }
        sd = sd.max(60);
        pkt.dam[1].target_id = 0;
        pkt.dam[1].damage = sd;
        *double_critical |= 4;
        dam += i64::from(sd);
    }
    if (*double_critical & 1) != 0 {
        dam *= 2;
    }
    pkt.double_critical = *double_critical;
    Ok(dam)
}

#[cold]
#[inline(never)]
pub(crate) fn check_level_up_post_attack(ctx: &mut AttackContext<'_, '_, '_>, sink: &mut dyn AttackSink, conn: usize) {
    let use_soa = ctx.sess.world.use_soa;
    let segment = check_get_level(
        &mut ctx.sess.world.mobs[conn],
        conn,
        ctx.sess.world.users,
        &[],
        ctx.sess.world.item_list,
        use_soa,
    );
    if !(1..=4).contains(&segment) {
        return;
    }
    let msg_id = match segment {
        4 => NN_LEVEL_UP,
        3 => NN_3_QUARTERS_BONUS,
        2 => NN_2_QUARTERS_BONUS,
        _ => NN_1_QUARTERS_BONUS,
    };
    send_attack_lang(ctx, sink, conn, msg_id);
    if segment == 4 && ctx.sess.world.mobs[conn].extra.class_master == 2 {
        sink.on_do_item_level(conn);
    }
    ctx.sess.world.with_dispatch(|w| {
        send_score(w, sink, conn);
        send_emotion(w, sink, conn, 14, 3);
    });
    if segment == 4 {
        ctx.sess.world.with_dispatch(|w| send_etc(w, sink, conn));
        let pk = get_pk_point(ctx.sess.world.mobs, conn) + 5;
        set_pk_point(ctx.sess.world.mobs, conn, pk);
        let br_state = ctx.sess.world.state.br_state;
        ctx.sess.world.with_dispatch(|w| {
            let mut cm = build_create_mob(w.mobs, conn, w.current_time, br_state)
                .0
                .encode(MSG_CREATE_MOB_OPCODE);
            let (tx, ty) = (w.mobs[conn].target_x, w.mobs[conn].target_y);
            grid_multicast_pos(w, sink, tx, ty, &mut cm, 0);
        });
        let mn = ctx.sess.world.mobs[conn].mob.mob_name;
        let lv = ctx.sess.world.mobs[conn].mob.base_score.level;
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        let mut msg = StackLog::<128>::new();
        let _ = write!(&mut msg, "lvl {} level up to {lv}", cstr_cow(&mn));
        let acc_s = cstr_cow(&acc);
        sink.on_user_log(msg.as_str(), &acc_s, ip);
    }
    ctx.sync_player_slot(conn);
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_elemental(
    ctx: &mut AttackContext<'_, '_, '_>,
    conn: usize,
    idx: usize,
    skill_num: i32,
    inst_type: i32,
    master: i32,
    pkt: &MsgAttackWire,
    client_tick: u32,
    skip_tick: u32,
) -> i64 {
    let mut dam: i64 = if client_tick == skip_tick
        && pkt.motion == 254
        && (pkt.skill_index == 32 || pkt.skill_index == 34 || pkt.skill_index == 36)
    {
        let level = i32::from(ctx.sess.world.mobs[conn].mob.current_score.level);
        let familiar_sanc = get_item_sanc(&ctx.sess.world.mobs[conn].mob.equip[13]);
        let v = match pkt.skill_index {
            32 => familiar_sanc * 200 + level * 8,
            34 => familiar_sanc * 300 + level * 8,
            _ => familiar_sanc * 350 + level * 8,
        };
        i64::from(v.min(1000))
    } else {
        let mut weather = ctx.state.cfg.current_weather;
        if (ctx.sess.world.mobs[conn].target_x / 128) < 12 && (ctx.sess.world.mobs[conn].target_y / 128) > 25 {
            weather = 0;
        }
        let wd = ctx.sess.world.mobs[conn].weapon_damage;
        let face = i32::from(ctx.sess.world.mobs[conn].mob.equip[0].index);
        i64::from(get_skill_damage(
            ctx.sess.spells,
            skill_num,
            &ctx.sess.world.mobs[conn].mob,
            weather,
            wd,
            face,
        ))
    };

    let mut def = ctx.sess.world.mobs[idx].mob.current_score.ac;
    if idx < MAX_USER {
        def *= 2;
    }
    if ctx.sess.world.mobs[idx].mob.class == 1 {
        def = (def * 3) / 2;
    }
    dam = i64::from(get_skill_damage_raw(dam as i32, def, master, ctx.sess.world.rng));
    if inst_type == 1 {
        let mut resist = i32::from(ctx.sess.world.mobs[idx].mob.resist[0]);
        if idx > MAX_USER {
            resist /= 2;
        }
        dam = (i64::from(150 - resist) * dam) / 100;
    } else {
        let skind = (inst_type - 2) as usize;
        let mut resist = i32::from(ctx.sess.world.mobs[idx].mob.resist[skind]);
        if idx >= MAX_USER {
            resist /= 2;
        }
        dam = (i64::from(150 - resist) * dam) / 100;
    }
    dam
}

#[cold]
#[inline(never)]
pub(crate) fn apply_self_resurrection(ctx: &mut AttackContext<'_, '_, '_>, sink: &mut dyn AttackSink, conn: usize) {
    let mut rev = ctx.sess.world.rng.next_i32() % 115;
    if rev > 100 {
        rev -= 15;
    }
    if rev >= 40 {
        ctx.sess.world.mobs[conn].mob.current_score.hp = 2;
        ctx.sess.world.users[conn].num_error = 0;
        ctx.sess.world.with_dispatch(|w| {
            crate::dispatch::unicast::send_score(w, sink, conn);
            crate::dispatch::unicast::send_set_hp_mp(w, sink, conn);
        });
        crate::systems::world_area::do_recall(ctx.sess.world, sink, conn);
        ctx.sess
            .world
            .with_dispatch(|w| crate::dispatch::unicast::send_etc(w, sink, conn));
    }
    let max_hp = ctx.sess.world.mobs[conn].mob.current_score.max_hp;
    let hp = ((ctx.sess.world.rng.next_i32() % 50) + 1) * ((max_hp + 1) / 100);
    ctx.sess.world.mobs[conn].mob.current_score.hp = hp;
    ctx.sess.world.users[conn].num_error = 0;
    let br_state = ctx.sess.world.state.br_state;
    ctx.sess.world.with_dispatch(|w| {
        crate::dispatch::unicast::send_score(w, sink, conn);
        crate::dispatch::unicast::send_set_hp_mp(w, sink, conn);
        crate::dispatch::unicast::send_etc(w, sink, conn);
        let mut raw = build_create_mob(w.mobs, conn, w.current_time, br_state)
            .0
            .encode(MSG_CREATE_MOB_OPCODE);
        let (mx, my) = (w.mobs[conn].target_x, w.mobs[conn].target_y);
        grid_multicast_pos(w, sink, mx, my, &mut raw, 0);
    });
    ctx.sync_player_slot(conn);
}
