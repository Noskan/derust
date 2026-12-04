//! Client movement, illusion, viewgrid, and zone-guard handler (`_MSG_Action.cpp`).

#[path = "client_action_detour.rs"]
mod detour;

use detour::find_action_detour;

use crate::dispatch::grid_multicast::grid_multicast_move;
use crate::dispatch::unicast::send_set_hp_mp;
use crate::packets::MSG_ACTION_SIZE;
use crate::packets::builders::build_action;
use crate::packets::client_packets::MsgActionWire;
use crate::systems::castle_zakum::castle_in_room;
use crate::systems::client_state::{
    ClientMessageContext, ClientMessageSink, cstr_cow, log_fmt, send_client_msg_id, send_hp_mode_ctx,
    sync_player_soa_slot,
};
use crate::systems::session_core::add_crack_error;
use crate::systems::session_lifecycle::{do_teleport, remove_trade};
use crate::systems::world_area::do_recall;
use crate::tables::client_message_tables::{
    MSG_ACTION2_OPCODE, MSG_ACTION3_OPCODE, NN_NEWBIE_ZONE, NN_ONLY_GUILD_MEMBERS, NN_ONLY_VILLAGE,
};
use crate::tables::db_message_tables::SKIPCHECKTICK;
use crate::tables::item_tables::{CLASS_MASTER_CELESTIAL, CLASS_MASTER_CELESTIAL_CS, CLASS_MASTER_SCELESTIAL};
use crate::tables::sec_timer_tables::PISTA_POS;
use crate::tables::{
    MAX_GUILDZONE, MAX_LEVEL, MAX_ROUTE, MAX_USER, MSG_ACTION_OPCODE, USER_PLAY, VIEWGRIDX, VIEWGRIDY,
};
use crate::world::get_guild_zone;

fn send_snapback(
    ctx: &mut ClientMessageContext<'_, '_, '_>,
    sink: &mut dyn ClientMessageSink,
    conn: usize,
    px: i32,
    py: i32,
) {
    let mut act = build_action(
        &ctx.sess.world.mobs[conn],
        conn,
        px as i16,
        py as i16,
        ctx.sess.world.state.current_time,
    );
    act.speed = 6;
    let buf = act.encode(MSG_ACTION3_OPCODE);
    sink.send_one_message(conn, &buf);
}

fn check_illusion_and_timing(
    ctx: &mut ClientMessageContext<'_, '_, '_>,
    sink: &mut dyn ClientMessageSink,
    conn: usize,
    msg_type: i16,
    movetime: i32,
) -> bool {
    let now = ctx.sess.world.state.current_time;
    let checktime = if now <= 0x1D4C0 { 0 } else { (now - 120_000) as i32 };
    let last_act = ctx.sess.session.ext[conn].last_action_tick;
    let last_ill = ctx.sess.session.ext[conn].last_illusion_tick;
    if msg_type == MSG_ACTION3_OPCODE {
        if (ctx.sess.world.mobs[conn].mob.class != 3 || (ctx.sess.world.mobs[conn].mob.learned_skill[0] & 2) == 0)
            && i32::from(ctx.sess.world.mobs[conn].mob.current_score.level) < MAX_LEVEL
            && add_crack_error(ctx.sess, sink, conn, 10, 28)
        {
            return false;
        }
        let mana = ctx.sess.spells.get(73).map_or(0, |s| s.mana_spent);
        if ctx.sess.world.mobs[conn].mob.current_score.mp < mana {
            ctx.sess.world.with_dispatch(|w| send_set_hp_mp(w, sink, conn));
            return false;
        }
        ctx.sess.world.mobs[conn].mob.current_score.mp -= mana;
        ctx.sess.world.users[conn].req_mp -= mana;
        if last_act != SKIPCHECKTICK && movetime < last_ill + 900 {
            let acc = ctx.sess.world.users[conn].account_name;
            let ip = ctx.sess.world.users[conn].ip;
            log_fmt(
                sink,
                &acc,
                ip,
                format_args!("err,illusion {movetime} {last_ill} 900ms limit"),
            );
            let _ = add_crack_error(ctx.sess, sink, conn, 1, 105);
            return false;
        }
        if (movetime as u32) > now.wrapping_add(15_000) || movetime < checktime {
            let acc = ctx.sess.world.users[conn].account_name;
            let ip = ctx.sess.world.users[conn].ip;
            log_fmt(
                sink,
                &acc,
                ip,
                format_args!("err,illusion {movetime} {now} 15000ms limit"),
            );
            let acc_cow = cstr_cow(&acc);
            sink.on_user_log("err,illution faster than 15 sec - MSG_ACTION", &acc_cow, ip);
            let _ = add_crack_error(ctx.sess, sink, conn, 1, 104);
            return false;
        }
        ctx.sess.session.ext[conn].last_illusion_tick = movetime;
    } else if msg_type == MSG_ACTION_OPCODE {
        if last_act != SKIPCHECKTICK && movetime < last_ill + 900 {
            let acc = ctx.sess.world.users[conn].account_name;
            let ip = ctx.sess.world.users[conn].ip;
            log_fmt(
                sink,
                &acc,
                ip,
                format_args!("err,illusion {movetime} {last_ill} 900ms limit"),
            );
            let _ = add_crack_error(ctx.sess, sink, conn, 1, 103);
            return false;
        }
        if (movetime as u32) > now.wrapping_add(15_000) || movetime < checktime {
            let acc = ctx.sess.world.users[conn].account_name;
            let ip = ctx.sess.world.users[conn].ip;
            log_fmt(
                sink,
                &acc,
                ip,
                format_args!("err,illusion {movetime} {now} 15000ms limit"),
            );
            let acc_cow = cstr_cow(&acc);
            sink.on_user_log("err,illution faster than 15 sec - MSG_ACTION", &acc_cow, ip);
            let _ = add_crack_error(ctx.sess, sink, conn, 1, 102);
            return false;
        }
        ctx.sess.session.ext[conn].last_illusion_tick = movetime;
    } else if msg_type == MSG_ACTION2_OPCODE && ctx.sess.session.ext[conn].last_move == i32::from(MSG_ACTION2_OPCODE) {
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        let acc_cow = cstr_cow(&acc);
        sink.on_user_log("err,can't send MSG_Stop continuously", &acc_cow, ip);
        let _ = add_crack_error(ctx.sess, sink, conn, 1, 101);
        return false;
    }
    true
}

fn check_zone_entry(
    ctx: &mut ClientMessageContext<'_, '_, '_>,
    sink: &mut dyn ClientMessageSink,
    conn: usize,
    tx: i32,
    ty: i32,
) -> bool {
    if ctx.sess.world.users[conn].only_trade != 0 {
        let v = crate::world::get_village(tx, ty);
        let attr = ctx.sess.attr.get_world(tx, ty) & 0x80;
        if !(0..5).contains(&v) && attr == 0 {
            send_client_msg_id(ctx, sink, conn, NN_ONLY_VILLAGE);
            do_recall(ctx.sess.world, sink, conn);
            sync_player_soa_slot(ctx, conn);
            return false;
        }
    }
    if tx != ctx.sess.world.mobs[conn].target_x || ty != ctx.sess.world.mobs[conn].target_y {
        let attr = ctx.sess.attr.get_world(tx, ty);
        let lvl = i32::from(ctx.sess.world.mobs[conn].mob.current_score.level);
        let cm = ctx.sess.world.mobs[conn].extra.class_master;
        if (attr & 0x80) != 0 && ((lvl >= ctx.sess.world.state.free_exp && lvl <= 999) || cm != 2) {
            send_client_msg_id(ctx, sink, conn, NN_NEWBIE_ZONE);
            do_recall(ctx.sess.world, sink, conn);
            sync_player_soa_slot(ctx, conn);
            return false;
        }
        if (attr & 0x20) != 0 && lvl <= MAX_LEVEL {
            let zone = get_guild_zone(tx, ty);
            if zone >= 0
                && (zone as usize) < MAX_GUILDZONE
                && i32::from(ctx.sess.world.mobs[conn].mob.guild)
                    != ctx.sess.world.state.guild_zones[zone as usize].charge_guild
            {
                send_client_msg_id(ctx, sink, conn, NN_ONLY_GUILD_MEMBERS);
                do_recall(ctx.sess.world, sink, conn);
                sync_player_soa_slot(ctx, conn);
                return false;
            }
        }
        if !ctx.client.castle_zakum_party.contains(&(conn as i32)) && castle_in_room(tx, ty) {
            ctx.client.record_reject(ctx.sess.world.rejects, "castelo_zakum");
            let (cur_x, cur_y) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
            do_teleport(ctx.sess, sink, conn, cur_x, cur_y);
            sync_player_soa_slot(ctx, conn);
            return false;
        }
    }
    true
}

/// `_MSG_Action.cpp`: handles movement, stops, illusions, collision detours, zone guards, and AOI sync.
pub fn exec_msg_action(
    ctx: &mut ClientMessageContext<'_, '_, '_>,
    sink: &mut dyn ClientMessageSink,
    conn: usize,
    raw: &[u8],
) {
    if conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() {
        return;
    }
    let Some(mut pkt) = MsgActionWire::decode(raw) else {
        return;
    };
    if ctx.sess.world.users[conn].mode != USER_PLAY {
        send_hp_mode_ctx(ctx, sink, conn);
        return;
    }
    if ctx.sess.world.mobs[conn].mob.current_score.hp == 0 {
        send_hp_mode_ctx(ctx, sink, conn);
        let _ = add_crack_error(ctx.sess, sink, conn, 5, 3);
        return;
    }
    let opp = ctx.sess.session.ext[conn].trade_opponent_id;
    if opp != 0 {
        if opp > 0 && (opp as usize) < MAX_USER {
            remove_trade(ctx.sess, sink, opp as usize);
        }
        remove_trade(ctx.sess, sink, conn);
        return;
    }
    if ctx.sess.world.users[conn].trade_mode != 0 {
        remove_trade(ctx.sess, sink, conn);
        return;
    }
    let (posx, posy) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    let (cx, cy) = (posx / 128, posy / 128);
    if (cx == 9 && cy == 1) || (cx == 8 && cy == 2) || (cx == 10 && cy == 2) {
        let cm = ctx.sess.world.mobs[conn].extra.class_master;
        if (cm == CLASS_MASTER_CELESTIAL || cm == CLASS_MASTER_CELESTIAL_CS || cm == CLASS_MASTER_SCELESTIAL)
            && ctx.sess.world.mobs[conn].mob.current_score.level >= 180
        {
            do_recall(ctx.sess.world, sink, conn);
            sync_player_soa_slot(ctx, conn);
            return;
        }
    }
    if !check_illusion_and_timing(ctx, sink, conn, pkt.msg_type, pkt.client_tick as i32) {
        return;
    }
    let mut out = [0u8; MSG_ACTION_SIZE];
    out.copy_from_slice(&raw[..MSG_ACTION_SIZE]);
    let ar = i32::from(ctx.sess.world.mobs[conn].mob.current_score.attack_run) & 0xF;
    if pkt.speed > ar {
        let _ = add_crack_error(ctx.sess, sink, conn, 5, 4);
        let raw_ar = ctx.sess.world.mobs[conn].mob.current_score.attack_run;
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        log_fmt(
            sink,
            &acc,
            ip,
            format_args!("etc,diffrent movement. {}-{raw_ar}", pkt.speed),
        );
        pkt.speed = ar;
        let cur_id = i16::from_le_bytes([out[6], out[7]]);
        pkt.write_into(&mut out, cur_id);
    }
    let (tx, ty) = (i32::from(pkt.target_x), i32::from(pkt.target_y));
    if tx < posx - VIEWGRIDX || tx > posx + VIEWGRIDX || ty < posy - VIEWGRIDY || ty > posy + VIEWGRIDY {
        if tx < posx - VIEWGRIDX * 2
            || tx > posx + VIEWGRIDX * 2
            || ty < posy - VIEWGRIDY * 2
            || ty > posy + VIEWGRIDY * 2
        {
            send_snapback(ctx, sink, conn, posx, posy);
        }
        let _ = add_crack_error(ctx.sess, sink, conn, 1, 5);
        return;
    }
    if (3378..=3398).contains(&tx) && (1427..=1448).contains(&ty) {
        let leader = if ctx.sess.world.mobs[conn].leader <= 0 {
            conn as i32
        } else {
            ctx.sess.world.mobs[conn].leader
        };
        let p2 = &ctx.sess.world.pista[2].party;
        if leader != conn as i32
            || (conn as i32 != i32::from(p2[0].leader_id)
                && conn as i32 != i32::from(p2[1].leader_id)
                && conn as i32 != i32::from(p2[2].leader_id))
        {
            let rd = ctx.sess.world.rng.next_usize() % 3;
            do_teleport(ctx.sess, sink, conn, PISTA_POS[2][rd][0], PISTA_POS[2][rd][1]);
            sync_player_soa_slot(ctx, conn);
            return;
        }
    }
    if tx <= 0 || tx >= 4096 || ty <= 0 || ty >= 4096 {
        let mn_bytes = ctx.sess.world.mobs[conn].mob.mob_name;
        let mn = cstr_cow(&mn_bytes);
        sink.on_user_log("err,action - viewgrid", &mn, ctx.sess.world.users[conn].ip);
        return;
    }
    if !check_zone_entry(ctx, sink, conn, tx, ty) || (tx == posx && ty == posy) {
        return;
    }
    pkt.route[MAX_ROUTE - 1] = 0;
    out[47] = 0;
    let occ = usize::from(ctx.sess.world.mob_grid.get(tx, ty));
    if occ != 0 && occ != conn {
        let Some((dx, dy, route)) = find_action_detour(ctx, conn, posx, posy, tx, ty, &pkt.route) else {
            send_snapback(ctx, sink, conn, posx, posy);
            if pkt.msg_type == MSG_ACTION3_OPCODE {
                ctx.sess.world.with_dispatch(|w| send_set_hp_mp(w, sink, conn));
            }
            return;
        };
        pkt.pos_x = posx as i16;
        pkt.pos_y = posy as i16;
        pkt.target_x = dx as i16;
        pkt.target_y = dy as i16;
        pkt.route = route;
        pkt.write_into(&mut out, conn as i16);
        if pkt.msg_type != MSG_ACTION3_OPCODE {
            let _ = sink.send_message(conn, &out, false);
        }
    }
    let (fx, fy) = (i32::from(pkt.target_x), i32::from(pkt.target_y));
    ctx.sess.session.ext[conn].last_move = i32::from(pkt.msg_type);
    ctx.sess.world.mobs[conn].last_speed = 0;
    ctx.sess.world.mobs[conn].route = pkt.route;
    ctx.sess
        .world
        .with_dispatch(|w| grid_multicast_move(w, sink, conn, fx, fy, Some(&out)));
    if pkt.msg_type == MSG_ACTION3_OPCODE {
        sink.send_one_message(conn, &out);
        ctx.sess.world.with_dispatch(|w| send_set_hp_mp(w, sink, conn));
    }
    let len = pkt.route.iter().position(|&b| b == 0).unwrap_or(MAX_ROUTE);
    let mut unk = 0u8;
    if len > 0 && len < MAX_ROUTE - 3 {
        let raw_ch = pkt.route[len].wrapping_add(3).wrapping_sub(48);
        if (1..=9).contains(&raw_ch) {
            unk = raw_ch.wrapping_mul(16);
        }
    }
    let merch = ctx.sess.world.mobs[conn].mob.current_score.merchant | (unk & 0xF0);
    ctx.sess.world.mobs[conn].mob.current_score.merchant = merch;
    ctx.sess.world.mobs[conn].mob.base_score.merchant = merch;
    let st = &ctx.sess.world.state;
    let (nx, ny) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    let lvl = i32::from(ctx.sess.world.mobs[conn].mob.current_score.level);
    if (2604..=2648).contains(&nx) && (1708..=1744).contains(&ny) {
        let br_recall = st.br_state != 0
            && st.br_item > 0
            && ((st.br_grid == 0 && (100..1000).contains(&lvl)) || (st.br_grid == 1 && (200..1000).contains(&lvl)));
        let colo_recall = st.colo_150_limit != 0 && lvl >= 150;
        if br_recall || colo_recall {
            do_recall(ctx.sess.world, sink, conn);
            sync_player_soa_slot(ctx, conn);
        }
    }
}
