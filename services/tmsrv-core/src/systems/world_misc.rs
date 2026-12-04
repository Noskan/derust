//! Core world packet handlers: `ChangeCity`, `NoViewMob`, `ReqRanking`, and `ReqTeleport`.

use crate::dispatch::unicast::{send_create_mob, send_etc, send_pk_info, send_remove_mob};
use crate::packets::world_wire::{MSG_REQ_RANKING_OPCODE, MsgWorldParm2Wire, MsgWorldParmWire};
use crate::systems::item_handlers_state::{push_b, push_i};
use crate::systems::world_event_state::cstr_bytes;
use crate::systems::world_quest_state::{
    NN_BATTLE_IN_PROGRESS, NN_DENY_WHISPER, NN_NOT_ENOUGH_MONEY, NN_ONLY_BY_WATER_SCROLL, WorldQuestContext,
    WorldQuestSink, emit_wq_log, send_wq_lang,
};
use crate::systems::world_ranking::do_ranking;
use crate::tables::{MAX_MOB, MAX_USER, MOB_EMPTY, USER_PLAY};
use crate::world::get_village;
use crate::world::grid::in_view;
use crate::world::teleport::{TeleportContext, get_teleport_position};

/// Updates a player's home village bits in `MOB.Merchant` (`_MSG_ChangeCity.cpp`).
pub fn exec_msg_change_city(ctx: &mut WorldQuestContext<'_, '_, '_>, sink: &mut dyn WorldQuestSink, conn: usize) {
    if conn == 0 || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let (tx, ty) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    let city = get_village(tx, ty);
    if (0..=4).contains(&city) {
        let m = &mut ctx.sess.world.mobs[conn].mob.merchant;
        *m = (*m & 0x3F) | ((city as u8) << 6);
    }
    let acc = ctx.sess.world.users[conn].account_name;
    let mut lp = 0usize;
    let lbuf = &mut *ctx.state.log_buf;
    push_b(lbuf, &mut lp, b"etc,changecity city:");
    push_i(lbuf, &mut lp, city);
    push_b(lbuf, &mut lp, b" X:");
    push_i(lbuf, &mut lp, tx);
    push_b(lbuf, &mut lp, b" Y:");
    push_i(lbuf, &mut lp, ty);
    emit_wq_log(lbuf, lp, &acc, 0, sink);
}

/// Responds to client visibility resync requests with spawn+PK or remove (`_MSG_NoViewMob.cpp`).
pub fn exec_msg_no_view_mob(
    ctx: &mut WorldQuestContext<'_, '_, '_>,
    sink: &mut dyn WorldQuestSink,
    conn: usize,
    raw: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(pkt) = MsgWorldParmWire::decode(raw) else {
        return;
    };
    let mob_id = pkt.parm;
    if mob_id <= 0 || mob_id >= MAX_MOB as i32 || (mob_id as usize) >= ctx.sess.world.mobs.len() {
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        let msg = b"err,reqmobbyid MobId Out of range";
        emit_wq_log(msg, msg.len(), &acc, ip, sink);
        return;
    }
    let mu = mob_id as usize;
    if ctx.sess.world.mobs[mu].mode == MOB_EMPTY {
        ctx.sess
            .world
            .with_dispatch(|w| send_remove_mob(w, sink, conn, mu, 0, 0));
        return;
    }
    if mu >= MAX_USER || ctx.sess.world.users[mu].mode == USER_PLAY {
        let (cx, cy) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
        let (mx, my) = (ctx.sess.world.mobs[mu].target_x, ctx.sess.world.mobs[mu].target_y);
        if in_view(cx, cy, mx, my) {
            ctx.sess.world.with_dispatch(|w| {
                send_create_mob(w, sink, conn, mu, 1);
                send_pk_info(w, sink, conn, mu);
            });
        } else {
            ctx.sess
                .world
                .with_dispatch(|w| send_remove_mob(w, sink, conn, mu, 0, 0));
        }
    } else {
        ctx.sess
            .world
            .with_dispatch(|w| send_remove_mob(w, sink, conn, mu, 0, 0));
    }
}

/// Processes PvP / Guild ranking challenge and acceptance (`_MSG_ReqRanking.cpp`).
pub fn exec_msg_req_ranking(
    ctx: &mut WorldQuestContext<'_, '_, '_>,
    sink: &mut dyn WorldQuestSink,
    conn: usize,
    raw: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(pkt) = MsgWorldParm2Wire::decode(raw) else {
        return;
    };
    let t_duel = pkt.parm1;
    let duel_parm = pkt.parm2;
    if !(0..=4).contains(&duel_parm) || t_duel <= 0 || t_duel >= MAX_USER as i32 {
        return;
    }
    let tu = t_duel as usize;
    if ctx.sess.session.ext[tu].whisper != 0 {
        send_wq_lang(ctx, sink, conn, NN_DENY_WHISPER);
        return;
    }
    if duel_parm != 4 {
        if (duel_parm != 1 && duel_parm != 2)
            || (ctx.sess.world.mobs[conn].mob.guild_level != 0 && ctx.sess.world.mobs[tu].mob.guild_level != 0)
        {
            ctx.sess.session.ext[conn].ranking_target = t_duel;
            ctx.sess.session.ext[conn].ranking_type = duel_parm;
            let fwd = MsgWorldParm2Wire {
                id: t_duel as i16,
                parm1: conn as i32,
                parm2: duel_parm,
            }
            .encode(MSG_REQ_RANKING_OPCODE, ctx.sess.world.state.current_time);
            let _ = sink.send_message(tu, &fwd, false);
        }
        return;
    }
    if ctx.sess.world.users[tu].mode != USER_PLAY || ctx.sess.session.ext[tu].ranking_target != conn as i32 {
        return;
    }
    if ctx.sess.world.state.ranking_progress != 0 {
        send_wq_lang(ctx, sink, conn, NN_BATTLE_IN_PROGRESS);
        send_wq_lang(ctx, sink, tu, NN_BATTLE_IN_PROGRESS);
        return;
    }
    let rtype = ctx.sess.session.ext[tu].ranking_type;
    if (0..=3).contains(&rtype) {
        ctx.sess.world.with_dispatch(|w| {
            send_etc(w, sink, conn);
            send_etc(w, sink, tu);
        });
        do_ranking(ctx.sess.world, sink, rtype, conn, tu);
        let cname = ctx.sess.world.mobs[conn].mob.mob_name;
        let tname = ctx.sess.world.mobs[tu].mob.mob_name;
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        let mut lp = 0usize;
        let lbuf = &mut *ctx.state.log_buf;
        push_b(lbuf, &mut lp, b"etc,reqranking ");
        push_b(lbuf, &mut lp, cstr_bytes(&cname));
        push_b(lbuf, &mut lp, b" vs ");
        push_b(lbuf, &mut lp, cstr_bytes(&tname));
        push_b(lbuf, &mut lp, b" type:");
        push_i(lbuf, &mut lp, duel_parm);
        emit_wq_log(lbuf, lp, &acc, ip, sink);
    }
}

/// Evaluates world portal fees, Noatum ownership exemption, and tax credit (`_MSG_ReqTeleport.cpp`).
pub fn exec_msg_req_teleport(ctx: &mut WorldQuestContext<'_, '_, '_>, sink: &mut dyn WorldQuestSink, conn: usize) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let (posx, posy) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    if (posx / 4) == 491 && (posy / 4) == 443 {
        send_wq_lang(ctx, sink, conn, NN_ONLY_BY_WATER_SCROLL);
        return;
    }
    let tp_ctx = TeleportContext {
        rvr_state: ctx.sess.world.state.rvr_state,
        clan: ctx.sess.world.mobs[conn].mob.clan as u8,
        equip13_index: ctx.sess.world.mobs[conn].mob.equip[13].index,
        kefra_live: ctx.state.kefra_live,
        kefra_ticket: ctx.sess.world.mobs[conn].extra.kefra_ticket as i16,
    };
    let out = get_teleport_position(posx, posy, tp_ctx, ctx.sess.world.rng);
    if out.consumed_kefra_ticket {
        ctx.sess.world.mobs[conn].extra.kefra_ticket = i32::from(out.new_kefra_ticket);
    }

    let clan = i32::from(ctx.sess.world.mobs[conn].mob.clan);
    let exempt = clan != 0 && ctx.sess.world.state.guild_zones[4].charge_clan == clan;
    if !exempt && out.charge > ctx.sess.world.mobs[conn].mob.coin {
        send_wq_lang(ctx, sink, conn, NN_NOT_ENOUGH_MONEY);
        return;
    }
    if !exempt && out.charge > 0 {
        ctx.sess.world.mobs[conn].mob.coin -= out.charge;
        ctx.sess.world.with_dispatch(|w| send_etc(w, sink, conn));
        let master = ctx.state.guild_imposto_id[4];
        if master >= MAX_USER as i32 && master < MAX_MOB as i32 {
            let mu = master as usize;
            if ctx.sess.world.mobs[mu].mode != MOB_EMPTY
                && i32::from(ctx.sess.world.mobs[mu].mob.guild) == ctx.sess.world.state.guild_zones[4].charge_guild
                && ctx.sess.world.mobs[mu].mob.exp < 2_000_000_000_000
            {
                ctx.sess.world.mobs[mu].mob.exp += i64::from(out.charge / 2);
            }
        }
    }

    if out.x != ctx.sess.world.mobs[conn].target_x || out.y != ctx.sess.world.mobs[conn].target_y {
        sink.on_do_teleport(conn, out.x, out.y);
        let cname = ctx.sess.world.mobs[conn].mob.mob_name;
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        let (cx, cy) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
        let mut lp = 0usize;
        let lbuf = &mut *ctx.state.log_buf;
        push_b(lbuf, &mut lp, b"etc,reqteleport char:");
        push_b(lbuf, &mut lp, cstr_bytes(&cname));
        push_b(lbuf, &mut lp, b" X:");
        push_i(lbuf, &mut lp, cx);
        push_b(lbuf, &mut lp, b" Y:");
        push_i(lbuf, &mut lp, cy);
        push_b(lbuf, &mut lp, b" price:");
        push_i(lbuf, &mut lp, out.charge);
        emit_wq_log(lbuf, lp, &acc, ip, sink);
    }
}
