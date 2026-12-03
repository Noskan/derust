//! Player combat, skill execution, AoE dispatch, and level-up orchestrator (`_MSG_Attack.cpp`).

use core::fmt::Write as _;

use crate::combat::get_mana_spent;
use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::dispatch::unicast::{send_etc, send_hp_mode, send_remove_mob, send_set_hp_mp};
use crate::entities::get_guilty;
use crate::packets::MSG_ATTACK_SIZE;
use crate::packets::attack_wire::{MSG_ATTACK_TWO_SIZE, MsgAttackWire};
use crate::systems::attack_damage::apply_final_damage_and_aggro;
use crate::systems::attack_guards::{check_level_up_post_attack, precheck_timing_and_skill, resolve_physical_hit};
use crate::systems::attack_skills::{SkillControl, apply_skill_instance_type};
use crate::systems::attack_specials::apply_special_skills_and_buffs;
use crate::systems::attack_state::{
    AttackContext, AttackSink, ESCENE_FIELD, NN_CANT_WHEN_AUTO_TRADE, NN_ONLY_TRADE, send_attack_lang,
    tower_attack_allowed,
};
use crate::systems::client_state::{StackLog, cstr_cow};
use crate::systems::session_core::{add_crack_error, do_remove_hide, do_remove_samaritano, set_req_mp};
use crate::tables::db_message_tables::SKIPCHECKTICK;
use crate::tables::{HitRateTable, MAX_SKILLINDEX, MAX_TARGET, MAX_USER, MOB_EMPTY, USER_PLAY, VIEWGRIDX, VIEWGRIDY};
use crate::world::grid::get_attribute;

/// `_MSG_Attack.cpp`: processes player physical attacks, AoE skills, healing, buffs, PvP, and level progression.
pub fn exec_msg_attack(
    ctx: &mut AttackContext<'_, '_, '_>,
    sink: &mut dyn AttackSink,
    hit_rates: &HitRateTable,
    conn: usize,
    raw: &[u8],
) {
    if conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(mut pkt) = MsgAttackWire::decode(raw) else {
        return;
    };
    pkt.id = ESCENE_FIELD;
    if ctx.sess.world.users[conn].trade_mode != 0 {
        send_attack_lang(ctx, sink, conn, NN_CANT_WHEN_AUTO_TRADE);
        return;
    }
    if ctx.sess.world.users[conn].mode != USER_PLAY {
        ctx.sess.world.with_dispatch(|w| send_hp_mode(w, sink, conn));
        return;
    }
    if ctx.sess.world.mobs[conn].mob.current_score.hp == 0 && pkt.skill_index != 99 {
        ctx.sess.world.with_dispatch(|w| send_hp_mode(w, sink, conn));
        let _ = add_crack_error(ctx.sess, sink, conn, 1, 8);
        return;
    }
    if ctx.sess.world.users[conn].only_trade != 0 {
        send_attack_lang(ctx, sink, conn, NN_ONLY_TRADE);
        return;
    }
    let client_tick = pkt.client_tick;
    let Some((level, delay, special)) = precheck_timing_and_skill(ctx, sink, conn, &mut pkt, client_tick) else {
        return;
    };

    let skill_num = i32::from(pkt.skill_index);
    if skill_num == 85 {
        let coin = 100 * level;
        if ctx.sess.world.mobs[conn].mob.coin < coin {
            return;
        }
        ctx.sess.world.mobs[conn].mob.coin -= coin;
        ctx.sess.world.with_dispatch(|w| send_etc(w, sink, conn));
    }
    let save_mp = (
        ctx.sess.world.mobs[conn].mob.current_score.mp,
        ctx.sess.world.users[conn].req_mp,
    );
    if (0..MAX_SKILLINDEX as i32).contains(&skill_num) {
        let save_mana = i32::from(ctx.sess.world.mobs[conn].mob.save_mana);
        let mana_spent = get_mana_spent(ctx.sess.spells, skill_num, save_mana, special);
        if ctx.sess.world.mobs[conn].mob.current_score.mp - mana_spent < 0 {
            ctx.sess.world.with_dispatch(|w| send_set_hp_mp(w, sink, conn));
            return;
        }
        ctx.sess.world.mobs[conn].mob.current_score.mp -= mana_spent;
        ctx.sess.world.users[conn].req_mp -= mana_spent;
        set_req_mp(ctx.sess, conn);
    }
    pkt.current_mp = ctx.sess.world.mobs[conn].mob.current_score.mp;
    pkt.req_mp = ctx.sess.world.users[conn].req_mp;

    let master =
        if ctx.sess.world.mobs[conn].mob.class == 0 && (ctx.sess.world.mobs[conn].mob.learned_skill[0] & 0x4000) != 0 {
            (i32::from(ctx.sess.world.mobs[conn].mob.current_score.special[2]) / 20).clamp(0, 15)
        } else {
            0
        };
    if ctx.sess.world.mobs[conn].mob.class == 3 {
        do_remove_hide(ctx.sess, sink, conn);
    }
    do_remove_samaritano(ctx.sess, sink, conn);

    let my_level = i32::from(ctx.sess.world.mobs[conn].mob.current_score.level);
    let (init_cx, init_cy) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    let map_att = get_attribute(ctx.sess.attr, init_cx, init_cy) & 0x40;
    let hp_before = ctx.sess.world.mobs[conn].mob.current_score.hp;
    let mut unk2 = 0i32;
    let mut double_critical = 0u8;

    if skill_num == 79 {
        let targets = if usize::from(pkt.raw_size) >= MSG_ATTACK_SIZE {
            6
        } else if usize::from(pkt.raw_size) >= MSG_ATTACK_TWO_SIZE {
            2
        } else {
            1
        };
        for x in 1..targets.min(pkt.dam_slots) {
            pkt.dam[x] = pkt.dam[0];
        }
    }

    let mut target_killed = [0usize; MAX_TARGET];
    let iter_limit = pkt.max_iter_slots();
    let skip = SKIPCHECKTICK as u32;

    for i in 0..iter_limit {
        let idx = usize::from(pkt.dam[i].target_id);
        if idx == 0 || idx >= ctx.sess.world.mobs.len() {
            continue;
        }
        if ctx.sess.world.mobs[idx].mob.class == 3 {
            do_remove_hide(ctx.sess, sink, idx);
        }
        if ctx.sess.world.mobs[idx].mode == MOB_EMPTY {
            ctx.sess
                .world
                .with_dispatch(|w| send_remove_mob(w, sink, conn, idx, 1, 0));
            continue;
        }
        let eq0 = ctx.sess.world.mobs[idx].mob.equip[0].index;
        if idx >= MAX_USER
            && (eq0 == 219 || eq0 == 220)
            && (ctx.sess.world.mobs[idx].target_x / 128) == 26
            && (ctx.sess.world.mobs[idx].target_y / 128) == 12
        {
            pkt.dam[i].target_id = 0;
            pkt.dam[i].damage = 0;
            continue;
        }
        if ctx.sess.world.mobs[idx].mob.current_score.hp <= 0 && pkt.skill_index != 31 && pkt.skill_index != 99 {
            pkt.dam[i].target_id = 0;
            pkt.dam[i].damage = 0;
            ctx.sess
                .world
                .with_dispatch(|w| send_remove_mob(w, sink, conn, idx, 1, 0));
            continue;
        }
        let merch = ctx.sess.world.mobs[idx].mob.merchant;
        if merch == 4 || merch == 43 || merch == 1 || merch == 100 {
            pkt.dam[i].target_id = 0;
            pkt.dam[i].damage = 0;
            continue;
        }
        let (cx, cy) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
        let (ix, iy) = (ctx.sess.world.mobs[idx].target_x, ctx.sess.world.mobs[idx].target_y);
        if skill_num != 42 && (cx < ix - VIEWGRIDX || cx > ix + VIEWGRIDX || cy < iy - VIEWGRIDY || cy > iy + VIEWGRIDY)
        {
            ctx.sess
                .world
                .with_dispatch(|w| send_remove_mob(w, sink, conn, idx, 1, 0));
            continue;
        }

        let mut dam = i64::from(pkt.dam[i].damage);
        if dam != -2 && dam != -1 && dam != 0 {
            pkt.dam[i].damage = 0;
            let _ = add_crack_error(ctx.sess, sink, conn, 10, 77);
            continue;
        }

        let leader = if ctx.sess.world.mobs[conn].leader == 0 {
            conn
        } else {
            ctx.sess.world.mobs[conn].leader as usize
        };
        let mob_leader = if ctx.sess.world.mobs[idx].leader == 0 {
            idx
        } else {
            ctx.sess.world.mobs[idx].leader as usize
        };
        let mut guild = if ctx.sess.world.mobs[conn].guild_disable != 0 {
            0
        } else {
            i32::from(ctx.sess.world.mobs[conn].mob.guild)
        };
        let mob_guild = if ctx.sess.world.mobs[idx].guild_disable != 0 {
            0
        } else {
            i32::from(ctx.sess.world.mobs[idx].mob.guild)
        };
        if guild == 0 && mob_guild == 0 {
            guild = -1;
        }
        if ctx.sess.world.state.br_state != 0
            && ctx.sess.world.state.br_item > 0
            && (2604..=2648).contains(&cx)
            && (1708..=1744).contains(&cy)
        {
            guild = -1;
        }
        let c_clan = ctx.sess.world.mobs[conn].mob.clan;
        let m_clan = ctx.sess.world.mobs[idx].mob.clan;
        let is_frag = (c_clan == 7 && m_clan == 7) || (c_clan == 8 && m_clan == 8);

        if !tower_attack_allowed(ctx.sess.world.mobs, conn, idx) {
            pkt.dam[i].target_id = 0;
            pkt.dam[i].damage = 0;
            continue;
        }
        let st = &ctx.sess.world.state;
        if conn != idx
            && conn > 0
            && idx < MAX_USER
            && st.rvr_state == 0
            && st.castle_state == 0
            && ctx.state.cfg.g_torre_state == 0
            && st.newbie_event_server == 0
        {
            let target_pk = ctx.sess.world.users[idx].pk_mode != 0;
            let target_guilty = get_guilty(ctx.sess.world.mobs, idx) != 0;
            let agg_skill = (0..=MAX_SKILLINDEX as i32).contains(&skill_num)
                && ctx.sess.spells.get(skill_num).is_some_and(|s| s.aggressive != 0);
            let attr_map = if cx == init_cx && cy == init_cy {
                map_att
            } else {
                get_attribute(ctx.sess.attr, cx, cy) & 0x40
            };
            if (dam == -2 || (dam == -1 && agg_skill)) && attr_map != 0 && !target_pk && !target_guilty {
                pkt.dam[i].target_id = 0;
                pkt.dam[i].damage = 0;
                continue;
            }
        }

        if dam == -2 {
            match resolve_physical_hit(
                ctx,
                sink,
                hit_rates,
                conn,
                idx,
                i,
                master,
                &mut pkt,
                &mut double_critical,
            ) {
                Ok(v) => dam = v,
                Err(true) => return,
                Err(false) => continue,
            }
        } else if dam == -1 && (0..=MAX_SKILLINDEX as i32).contains(&skill_num) {
            let max_t = ctx.sess.spells.get(skill_num).map_or(0, |s| s.max_target);
            if client_tick != skip && (i as i32) > max_t {
                let _ = add_crack_error(ctx.sess, sink, conn, 10, 28);
                let acc = ctx.sess.world.users[conn].account_name;
                let ip = ctx.sess.world.users[conn].ip;
                let mut msg = StackLog::<128>::new();
                let _ = write!(&mut msg, "skill target max num {}", client_tick as i32);
                let acc_s = cstr_cow(&acc);
                sink.on_user_log(msg.as_str(), &acc_s, ip);
                continue;
            }
            let b_party = ctx.sess.spells.get(skill_num).map_or(0, |s| s.b_party);
            if b_party != 0 && leader != mob_leader && guild != mob_guild {
                let _ = add_crack_error(ctx.sess, sink, conn, 10, 27);
                let acc = ctx.sess.world.users[conn].account_name;
                let ip = ctx.sess.world.users[conn].ip;
                let mut msg = StackLog::<128>::new();
                let _ = write!(
                    &mut msg,
                    "party skill - skill:{} leader:{leader} tleader:{mob_leader}",
                    client_tick as i32
                );
                let acc_s = cstr_cow(&acc);
                sink.on_user_log(msg.as_str(), &acc_s, ip);
                continue;
            }
            let inst_type = ctx.sess.spells.get(skill_num).map_or(0, |s| s.instance_type);
            let (ctrl, sk_dam) = apply_skill_instance_type(
                ctx,
                sink,
                conn,
                idx,
                skill_num,
                inst_type,
                special,
                master,
                map_att,
                save_mp,
                client_tick,
                skip,
                &mut pkt,
                i,
                &mut unk2,
            );
            dam = sk_dam;
            match ctrl {
                SkillControl::ContinueTarget => continue,
                SkillControl::BreakLoop => break,
                SkillControl::ReturnEarly => return,
                SkillControl::Proceed => {}
            }
            match apply_special_skills_and_buffs(
                ctx, sink, conn, idx, skill_num, level, delay, special, map_att, hp_before, leader, mob_leader, guild,
                mob_guild, &mut pkt, &mut dam, &mut unk2,
            ) {
                SkillControl::ContinueTarget => continue,
                SkillControl::BreakLoop => break,
                SkillControl::ReturnEarly => return,
                SkillControl::Proceed => {}
            }
        } else {
            let acc = ctx.sess.world.users[conn].account_name;
            let acc_s = cstr_cow(&acc);
            sink.on_user_log("err,dam not -2 -1 MSG_ATTACK", &acc_s, ctx.sess.world.users[conn].ip);
            return;
        }

        pkt.dam[i].damage = dam as i32;
        if dam <= 0 {
            continue;
        }
        apply_final_damage_and_aggro(
            ctx,
            sink,
            conn,
            idx,
            skill_num,
            level,
            my_level,
            leader,
            mob_leader,
            guild,
            mob_guild,
            is_frag,
            &mut pkt,
            i,
            dam,
            &mut target_killed,
        );
    }

    if (ctx.sess.world.mobs[conn].mob.learned_skill[0] & (1 << 29)) != 0 {
        pkt.double_critical |= 8;
    }
    pkt.current_exp = ctx.sess.world.mobs[conn].mob.exp;
    pkt.fake_exp = ctx.sess.world.mobs[conn].extra.hold;
    if client_tick == skip {
        pkt.client_tick = ctx.sess.world.state.current_time;
    }
    if skill_num != 102 {
        let mut out = [0u8; MSG_ATTACK_SIZE];
        let out_len = pkt.write_back(raw, &mut out);
        ctx.sess.world.with_dispatch(|w| {
            let (tx, ty) = (w.mobs[conn].target_x, w.mobs[conn].target_y);
            grid_multicast_pos(w, sink, tx, ty, &mut out[..out_len], 0);
        });
    }
    if skill_num == 30 {
        ctx.sess.world.with_dispatch(|w| send_set_hp_mp(w, sink, conn));
    }
    for &tk in &target_killed {
        if tk > 0 && tk < ctx.sess.world.mobs.len() && ctx.sess.world.mobs[tk].mode != MOB_EMPTY {
            sink.on_mob_killed(tk, conn, 0, 0);
        }
    }
    check_level_up_post_attack(ctx, sink, conn);
}
