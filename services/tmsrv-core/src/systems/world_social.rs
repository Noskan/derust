//! Party dissolution, inter-guild war/alliance, and member deprivatization (`WorldEventSystem.cpp`).

use crate::dispatch::broadcast::send_guild_notice;
use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::dispatch::unicast::{send_client_message, send_remove_party, send_score, send_war_info};
use crate::loaders::language::LangArg;
use crate::packets::builders::build_create_mob;
use crate::packets::send_packets::{encode_accept_party, encode_guild_info};
use crate::systems::world_event_state::{
    WorldEventContext, WorldEventSink, cstr_bytes, for_each_play_user_mut, guild_name_bytes, send_notice_logged,
};
use crate::tables::spawn_tables::MSG_GUILD_INFO_OPCODE;
use crate::tables::world_event_tables::{
    MSG_ACCEPT_PARTY_OPCODE, NN_DEPRIVATE, NN_DISQUALIFIED_BY_GUILD_MASTER, NN_DISQUALIFY, NN_NOT_CONNECTED,
    NN_ONLY_GUILD_MASTER_CAN_DEPR, SS_ALLY_CANCELED, SS_ALLY_DECLARED, SS_WAR_CANCELED, SS_WAR_DECLARE_CANCELED,
    SS_WAR_DECLARED, SS_WAR_STARTED,
};
use crate::tables::{MAX_MOB, MAX_PARTY, MAX_USER, MSG_CREATE_MOB_OPCODE, NAME_LENGTH, USER_PLAY};

/// Removes `conn` from its party or dissolves/transfers leadership (`RemoveParty`).
pub fn remove_party(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink, conn: usize) {
    if conn >= MAX_MOB.min(ctx.mobs.len()) {
        return;
    }
    let leader = ctx.mobs[conn].leader;
    let user_ok = conn < ctx.users.len();
    if leader < 0 || leader >= MAX_MOB as i32 {
        let acc = if user_ok {
            String::from_utf8_lossy(cstr_bytes(&ctx.users[conn].account_name)).into_owned()
        } else {
            String::new()
        };
        let ip = if user_ok { ctx.users[conn].ip } else { 0 };
        sink.on_user_log("err,RemoveParty but worng leader", &acc, ip);
        return;
    }
    if leader != 0 && (leader as usize) < MAX_USER && ctx.users[leader as usize].mode != USER_PLAY {
        let acc = if user_ok {
            String::from_utf8_lossy(cstr_bytes(&ctx.users[conn].account_name)).into_owned()
        } else {
            String::new()
        };
        let ip = if user_ok { ctx.users[conn].ip } else { 0 };
        sink.on_user_log("err,removeparty - conn mode", &acc, ip);
        sink.on_user_log("err,removeparty - leader mode", &acc, ip);
        ctx.mobs[conn].leader = 0;
        return;
    }

    if conn > 0 && conn < MAX_USER {
        ctx.with_dispatch(|w| send_remove_party(w, sink, conn, 0));
    }
    if leader != 0 {
        let lu = leader as usize;
        ctx.with_dispatch(|w| send_remove_party(w, sink, lu, conn));
        ctx.mobs[conn].leader = 0;
        for i in 0..MAX_PARTY {
            let pc = i32::from(ctx.mobs[lu].party_list[i]);
            if pc == 0 {
                continue;
            }
            let pu = pc as usize;
            if pu == conn {
                ctx.mobs[lu].party_list[i] = 0;
            }
            if pu < ctx.mobs.len() && ctx.mobs[pu].summoner == conn as i32 && ctx.mobs[pu].summoner != 0 {
                ctx.delete_npc(sink, pu, 3);
            }
            if pu < ctx.mobs.len() && ctx.mobs[pu].summoner == 0 && pu >= MAX_USER && lu < MAX_USER {
                ctx.delete_npc(sink, pu, 3);
            }
            if pc > 0 && pu <= MAX_USER && pu < ctx.users.len() && ctx.users[pu].mode == USER_PLAY {
                ctx.with_dispatch(|w| send_remove_party(w, sink, pu, conn));
            }
        }
        return;
    }

    let mut novolider = 0i32;
    for i in 0..MAX_PARTY {
        let pc = i32::from(ctx.mobs[conn].party_list[i]);
        if pc > 0 && (pc as usize) < MAX_USER {
            novolider = pc;
            let nl_name = ctx.mobs[pc as usize].mob.mob_name;
            let old_len = cstr_bytes(&ctx.mobs[conn].mob.mob_name).len();
            let mut old_name = [0u8; NAME_LENGTH];
            old_name[..old_len].copy_from_slice(&ctx.mobs[conn].mob.mob_name[..old_len]);
            for s in 0..7 {
                for t in 0..3 {
                    let pt = &mut ctx.pista[s].party[t];
                    if pt.leader_id == conn as i16 && cstr_bytes(&pt.leader_name) == &old_name[..old_len] {
                        pt.leader_name[..NAME_LENGTH].copy_from_slice(&nl_name[..NAME_LENGTH]);
                        pt.leader_id = novolider as i16;
                    }
                }
            }
            break;
        }
    }

    for i in 0..MAX_PARTY {
        let pc = i32::from(ctx.mobs[conn].party_list[i]);
        if pc <= 0 || (pc as usize) >= MAX_MOB.min(ctx.mobs.len()) {
            continue;
        }
        let pu = pc as usize;
        ctx.mobs[conn].party_list[i] = 0;
        ctx.mobs[pu].leader = 0;
        if pu < MAX_USER && ctx.users[pu].mode == USER_PLAY {
            ctx.with_dispatch(|w| send_remove_party(w, sink, pu, 0));
        }
        if pu > MAX_USER {
            if conn < MAX_USER && ctx.mobs[pu].summoner == conn as i32 && ctx.mobs[pu].summoner != 0 {
                ctx.delete_npc(sink, pu, 3);
            }
            ctx.mobs[pu].summoner = 0;
        }
        if novolider != 0 && pc != novolider && pu < MAX_USER && (novolider as usize) < MAX_USER {
            let nl = novolider as usize;
            let pkt = encode_accept_party(
                MSG_ACCEPT_PARTY_OPCODE,
                ctx.state.current_time,
                novolider as i16,
                &ctx.mobs[nl].mob.mob_name,
            );
            ctx.mobs[pu].last_req_party = novolider;
            sink.on_process_client_message(pu, &pkt, 1);
        }
    }
}

fn send_war_sync(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink, g1: i32, g2: Option<i32>) {
    let clan = ctx.state.guild_zones[4].charge_clan;
    for_each_play_user_mut(ctx, |ctx, i| {
        let mg = i32::from(ctx.mobs[i].mob.guild);
        if mg == g1 || g2.is_some_and(|x| mg == x) {
            ctx.with_dispatch(|w| send_war_info(w, sink, i, clan));
        }
    });
}

/// Declares, accepts, or cancels inter-guild war (`DoWar`).
pub fn do_war(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink, my_guild: i32, target: i32) {
    if my_guild <= 0 || target < 0 || my_guild >= 65536 || target >= 65536 {
        sink.on_user_log(&format!("err,dowar my: {my_guild} ta:{target}"), "-system", 0);
        return;
    }
    let my_name = guild_name_bytes(ctx.guild_names, ctx.state.server_group, my_guild);
    let mut tgt_name = guild_name_bytes(ctx.guild_names, ctx.state.server_group, target);
    let my_war = i32::from(ctx.guild_war[my_guild as usize]);
    let tgt_war = i32::from(ctx.guild_war[target as usize]);

    if target != 0 {
        if my_war != 0 {
            sink.on_user_log(
                &format!("err,dowar my:{my_guild} ta:{target} ct:{my_war} et:{tgt_war}"),
                "-system",
                0,
            );
        } else if tgt_war == my_guild {
            let msg = ctx.lang.format(
                SS_WAR_STARTED,
                &[LangArg::Str(cstr_bytes(&my_name)), LangArg::Str(cstr_bytes(&tgt_name))],
            );
            send_notice_logged(ctx, sink, &msg);
            ctx.guild_war[my_guild as usize] = target as u16;
            send_war_sync(ctx, sink, my_guild, Some(target));
        } else {
            let msg = ctx.lang.format(
                SS_WAR_DECLARED,
                &[LangArg::Str(cstr_bytes(&my_name)), LangArg::Str(cstr_bytes(&tgt_name))],
            );
            ctx.with_dispatch(|w| {
                send_guild_notice(w, sink, my_guild, &msg);
                send_guild_notice(w, sink, target, &msg);
            });
            ctx.guild_war[my_guild as usize] = target as u16;
        }
        return;
    }

    if my_war <= 0 || my_war >= 65536 {
        return;
    }
    let tgt_war_cur = i32::from(ctx.guild_war[my_war as usize]);
    tgt_name = guild_name_bytes(ctx.guild_names, ctx.state.server_group, my_war);
    let msg = if tgt_war_cur == my_guild {
        ctx.guild_war[my_war as usize] = 0;
        ctx.guild_war[my_guild as usize] = 0;
        send_war_sync(ctx, sink, my_guild, Some(my_war));
        ctx.lang.format(
            SS_WAR_CANCELED,
            &[LangArg::Str(cstr_bytes(&my_name)), LangArg::Str(cstr_bytes(&tgt_name))],
        )
    } else {
        ctx.guild_war[my_guild as usize] = 0;
        ctx.lang.format(
            SS_WAR_DECLARE_CANCELED,
            &[LangArg::Str(cstr_bytes(&my_name)), LangArg::Str(cstr_bytes(&tgt_name))],
        )
    };
    ctx.with_dispatch(|w| {
        send_guild_notice(w, sink, my_guild, &msg);
        send_guild_notice(w, sink, my_war, &msg);
    });
}

/// Declares or cancels inter-guild alliance and syncs war info (`DoAlly`).
pub fn do_ally(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink, my_guild: i32, target: i32) {
    if my_guild <= 0 || target < 0 || my_guild >= 65536 || target >= 65536 {
        sink.on_user_log(&format!("err,doally my: {my_guild} ta:{target}"), "-system", 0);
        return;
    }
    let my_name = guild_name_bytes(ctx.guild_names, ctx.state.server_group, my_guild);
    let mut tgt_name = guild_name_bytes(ctx.guild_names, ctx.state.server_group, target);
    let my_ally = i32::from(ctx.guild_ally[my_guild as usize]);
    if my_ally == 0 {
        if target != 0 {
            let msg = ctx.lang.format(
                SS_ALLY_DECLARED,
                &[LangArg::Str(cstr_bytes(&my_name)), LangArg::Str(cstr_bytes(&tgt_name))],
            );
            send_notice_logged(ctx, sink, &msg);
            ctx.guild_ally[my_guild as usize] = target as u16;
        }
    } else if my_ally > 0 && my_ally < 65536 {
        tgt_name = guild_name_bytes(ctx.guild_names, ctx.state.server_group, my_ally);
        let msg = ctx.lang.format(
            SS_ALLY_CANCELED,
            &[LangArg::Str(cstr_bytes(&my_name)), LangArg::Str(cstr_bytes(&tgt_name))],
        );
        send_notice_logged(ctx, sink, &msg);
        ctx.guild_ally[my_guild as usize] = 0;
    }
    send_war_sync(ctx, sink, my_guild, None);
}

/// Expels or demotes a guild member/subleader (`DoDeprivate`).
pub fn do_deprivate(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink, conn: usize, target: usize) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.mobs.len() || conn >= ctx.users.len() {
        sink.on_user_log("err,dodeprivate - conn", "-system", 0);
        return;
    }
    let guild = i32::from(ctx.mobs[conn].mob.guild);
    let glv = ctx.mobs[conn].mob.guild_level;
    if target == 0 || target >= MAX_USER || target >= ctx.users.len() || ctx.users[target].mode != USER_PLAY {
        if let Some(raw) = ctx.lang.get_raw(NN_NOT_CONNECTED).map(<[u8]>::to_vec) {
            ctx.with_dispatch(|w| send_client_message(w, sink, conn, &raw));
        }
        return;
    }
    if glv <= ctx.mobs[target].mob.guild_level {
        if let Some(raw) = ctx.lang.get_raw(NN_ONLY_GUILD_MASTER_CAN_DEPR).map(<[u8]>::to_vec) {
            ctx.with_dispatch(|w| send_client_message(w, sink, conn, &raw));
        }
        return;
    }
    let g_guild = i32::from(ctx.mobs[target].mob.guild);
    if guild != g_guild {
        return;
    }

    let tgt_glv = ctx.mobs[target].mob.guild_level;
    if (!(6..=8).contains(&glv) || tgt_glv >= 6) && glv != 9 {
        if let Some(raw) = ctx.lang.get_raw(NN_DEPRIVATE).map(<[u8]>::to_vec) {
            ctx.with_dispatch(|w| send_client_message(w, sink, conn, &raw));
        }
        return;
    }
    if (6..=8).contains(&tgt_glv) {
        let gi = &mut ctx.guild_info[g_guild as usize];
        if gi.sub1 != 0 {
            gi.sub1 = 0;
        } else if gi.sub2 != 0 {
            gi.sub2 = 0;
        } else if gi.sub3 != 0 {
            gi.sub3 = 0;
        }
        let tname = String::from_utf8_lossy(cstr_bytes(&ctx.mobs[target].mob.mob_name)).into_owned();
        let acc = String::from_utf8_lossy(cstr_bytes(&ctx.users[conn].account_name)).into_owned();
        sink.on_user_log(
            &format!("etc,subdelete subname:{tname} guild:{guild} "),
            &acc,
            ctx.users[conn].ip,
        );
        let gi_copy = ctx.guild_info[guild as usize];
        let pkt = encode_guild_info(
            MSG_GUILD_INFO_OPCODE,
            conn as i16,
            ctx.state.current_time,
            guild,
            &gi_copy,
        );
        sink.on_db_send_packet(&pkt);
    }

    ctx.mobs[target].mob.guild = 0;
    ctx.mobs[target].mob.guild_level = 0;
    let (br_state, now) = (ctx.state.br_state, ctx.state.current_time);
    let (msg, _) = build_create_mob(ctx.mobs, target, now, br_state);
    let mut raw = msg.encode(MSG_CREATE_MOB_OPCODE);
    let (tx, ty) = (ctx.mobs[target].target_x, ctx.mobs[target].target_y);
    ctx.with_dispatch(|w| {
        grid_multicast_pos(w, sink, tx, ty, &mut raw, 0);
        send_score(w, sink, target);
    });
    if let Some(raw) = ctx.lang.get_raw(NN_DISQUALIFIED_BY_GUILD_MASTER).map(<[u8]>::to_vec) {
        ctx.with_dispatch(|w| send_client_message(w, sink, target, &raw));
    }
    if let Some(raw) = ctx.lang.get_raw(NN_DISQUALIFY).map(<[u8]>::to_vec) {
        ctx.with_dispatch(|w| send_client_message(w, sink, conn, &raw));
    }
}
