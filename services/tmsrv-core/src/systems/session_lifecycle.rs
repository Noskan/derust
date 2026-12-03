//! Session lifecycle, DB persistence saves, logout, trade cleanup, and teleports (`Server.cpp`, `CUser.cpp`).

use dbsrv_core::protocol::ACCOUNTNAME_LENGTH;

use crate::dispatch::grid_multicast::{grid_multicast_move, grid_multicast_pos};
use crate::dispatch::unicast::send_client_signal;
use crate::packets::MSG_ACTION_SIZE;
use crate::packets::builders::{build_action, build_create_mob};
use crate::packets::db_packets::{MSG_SAVE_MOB_SIZE, SaveMobPayload, encode_save_mob, encode_save_mob_into};
use crate::packets::send_packets::encode_standard;
use crate::systems::session_core::take_handoffs;
use crate::systems::session_state::{SessionContext, SessionSink};
use crate::systems::world_social::remove_party;
use crate::tables::db_message_tables::{
    MSG_CNF_CHARACTER_LOGOUT_OPCODE, MSG_DB_NO_NEED_SAVE_OPCODE, MSG_DB_SAVE_MOB_OPCODE, MSG_SAVING_QUIT_OPCODE,
    USER_SELCHAR,
};
use crate::tables::sec_timer_tables::{USER_ACCEPT, USER_EMPTY, USER_SAVING4QUIT};
use crate::tables::{
    MAX_AUTOTRADE, MAX_CLASS, MAX_GRIDX, MAX_GRIDY, MAX_MOB, MAX_TRADE, MAX_USER, MOB_EMPTY, MSG_ACTION_OPCODE,
    MSG_CREATE_MOB_OPCODE, USER_PLAY,
};

/// Resets per-connection fields (`CUser::CloseUser`).
pub fn cuser_close_user(ctx: &mut SessionContext<'_, '_>, sink: &mut dyn SessionSink, conn: usize) {
    if conn >= MAX_USER || conn >= ctx.world.users.len() {
        return;
    }
    sink.on_close_socket(conn);
    ctx.world.users[conn].sock_active = false;
    ctx.world.users[conn].sock_fd = 0;
    ctx.world.users[conn].mode = USER_EMPTY;
    ctx.world.users[conn].account_name[0] = 0;
    let ext = &mut ctx.session.ext[conn];
    ext.is_bill_connect = 0;
    ext.handoff_count = 0;
    ext.test_keep_trade = 0;
    ext.bug_reported = 0;
    ext.last_bug_tick = 0;
    if let Some(soa) = ctx.soa.as_deref_mut() {
        soa.update_slot_from_world(conn, ctx.world.users, ctx.world.mobs, &ctx.session.ext);
    }
}

/// Serializes player mob, cargo, affects, extra, and item handoffs into `_MSG_DBSaveMob` (`Server.cpp::SaveUser`).
pub fn save_user(ctx: &mut SessionContext<'_, '_>, sink: &mut dyn SessionSink, conn: usize, export: i32) {
    if conn >= MAX_USER || conn >= ctx.world.users.len() || conn >= ctx.world.mobs.len() {
        return;
    }
    let (hc, handoffs) = take_handoffs(ctx, conn);
    let mut acc = [0u8; ACCOUNTNAME_LENGTH];
    acc.copy_from_slice(&ctx.world.users[conn].account_name[..ACCOUNTNAME_LENGTH]);
    let payload = SaveMobPayload {
        opcode: MSG_DB_SAVE_MOB_OPCODE,
        conn: conn as i16,
        client_tick: ctx.world.state.current_time,
        slot: ctx.session.ext[conn].slot,
        mob: &ctx.world.mobs[conn].mob,
        cargo: &ctx.world.users[conn].cargo,
        coin: ctx.world.users[conn].coin,
        short_skill: &ctx.session.ext[conn].short_skill,
        account_name: &acc,
        export,
        extra: &ctx.world.mobs[conn].extra,
        affect: &ctx.world.mobs[conn].affect,
        donate: ctx.session.ext[conn].donate,
        handoff_count: hc,
        handoffs: &handoffs,
    };
    let mut pkt = [0u8; MSG_SAVE_MOB_SIZE];
    encode_save_mob_into(&payload, &mut pkt);
    sink.on_db_send_packet(&pkt);
}

/// Closes a client session gracefully, sending `_MSG_DBNoNeedSave` or `_MSG_SavingQuit` (`Server.cpp::CloseUser`).
pub fn close_user(ctx: &mut SessionContext<'_, '_>, sink: &mut dyn SessionSink, conn: usize) {
    if conn >= MAX_USER || conn >= ctx.world.users.len() || conn >= ctx.world.mobs.len() {
        sink.on_crack_log(conn, " SaveAndQuitMobidx");
        return;
    }
    if ctx.world.users[conn].mode == USER_PLAY {
        let (tx, ty) = (ctx.world.mobs[conn].target_x, ctx.world.mobs[conn].target_y);
        if (0..MAX_GRIDX as i32).contains(&tx) && (0..MAX_GRIDY as i32).contains(&ty) {
            ctx.world.mob_grid.set(tx, ty, 0);
        }
    }
    ctx.session.ext[conn].admin = 0;
    if ctx.session.ext[conn].is_bill_connect != 0 {
        let acc = ctx.world.users[conn].account_name;
        let _ = sink.on_send_billing(conn, &acc, 2, 0);
    }
    sink.on_close_socket(conn);
    ctx.world.users[conn].sock_active = false;
    ctx.world.users[conn].sock_fd = 0;

    let mode = ctx.world.users[conn].mode;
    if mode != 0 && mode != USER_ACCEPT {
        if mode != USER_PLAY && mode != USER_SAVING4QUIT {
            let sm = encode_standard(MSG_DB_NO_NEED_SAVE_OPCODE, conn as i16, ctx.world.state.current_time);
            sink.on_db_send_packet(&sm);
            ctx.world.mobs[conn].mode = MOB_EMPTY;
            cuser_close_user(ctx, sink, conn);
        } else {
            remove_party(ctx.world, sink, conn);
            let opp = ctx.session.ext[conn].trade_opponent_id;
            if opp > 0
                && (opp as usize) < MAX_USER
                && ctx.world.users[opp as usize].mode == USER_PLAY
                && ctx.session.ext[opp as usize].trade_opponent_id == conn as i32
            {
                remove_trade(ctx, sink, opp as usize);
            }
            ctx.session.ext[conn].trade_opponent_id = 0;
            let slot = ctx.session.ext[conn].slot;
            if slot < 0 || slot >= MAX_CLASS as i32 {
                sink.on_crack_log(conn, " SaveAndQuitWrongSlot");
                return;
            }
            let (hc, handoffs) = take_handoffs(ctx, conn);
            let mut acc = [0u8; ACCOUNTNAME_LENGTH];
            acc.copy_from_slice(&ctx.world.users[conn].account_name[..ACCOUNTNAME_LENGTH]);
            let payload = SaveMobPayload {
                opcode: MSG_SAVING_QUIT_OPCODE,
                conn: conn as i16,
                client_tick: ctx.world.state.current_time,
                slot,
                mob: &ctx.world.mobs[conn].mob,
                cargo: &ctx.world.users[conn].cargo,
                coin: ctx.world.users[conn].coin,
                short_skill: &ctx.session.ext[conn].short_skill,
                account_name: &acc,
                export: 0,
                extra: &ctx.world.mobs[conn].extra,
                affect: &ctx.world.mobs[conn].affect,
                donate: ctx.session.ext[conn].donate,
                handoff_count: hc,
                handoffs: &handoffs,
            };
            let pkt = encode_save_mob(&payload);
            sink.on_db_send_packet(&pkt);
            ctx.world.users[conn].mode = USER_SAVING4QUIT;
            let (tx, ty) = (ctx.world.mobs[conn].target_x, ctx.world.mobs[conn].target_y);
            if ctx.world.mob_grid.get(tx, ty) == conn as u16 {
                ctx.world.mob_grid.set(tx, ty, 0);
            }
            ctx.world.mobs[conn].mode = MOB_EMPTY;
            sink.on_delete_mob(conn, 2);
            if let Some(soa) = ctx.soa.as_deref_mut() {
                soa.update_slot_from_world(conn, ctx.world.users, ctx.world.mobs, &ctx.session.ext);
            }
        }
    } else {
        cuser_close_user(ctx, sink, conn);
    }
}

/// Logs out active character back to character selection (`Server.cpp::CharLogOut`).
pub fn char_logout(ctx: &mut SessionContext<'_, '_>, sink: &mut dyn SessionSink, conn: usize) {
    if conn >= MAX_USER || conn >= ctx.world.users.len() {
        sink.on_user_log("err,char logout - not conn valid", "-system", 0);
        return;
    }
    if ctx.world.users[conn].mode != USER_PLAY {
        let acc = String::from_utf8_lossy(&ctx.world.users[conn].account_name)
            .trim_end_matches('\0')
            .to_owned();
        sink.on_user_log("err,char logout - not user_play", &acc, ctx.world.users[conn].ip);
        ctx.world
            .with_dispatch(|w| send_client_signal(w, sink, conn, conn as i16, MSG_CNF_CHARACTER_LOGOUT_OPCODE));
        return;
    }
    if ctx.session.ext[conn].is_bill_connect != 0 && ctx.session.charsel_bill == 0 {
        let acc = ctx.world.users[conn].account_name;
        let _ = sink.on_send_billing(conn, &acc, 2, 0);
    }
    let trade = ctx.session.ext[conn].trade_opponent_id;
    if trade > 0
        && (trade as usize) < MAX_USER
        && ctx.world.users[trade as usize].mode == USER_PLAY
        && ctx.session.ext[trade as usize].trade_opponent_id == conn as i32
    {
        remove_trade(ctx, sink, trade as usize);
    }
    ctx.world.users[conn].mode = USER_SELCHAR;
    let slot = ctx.session.ext[conn].slot;
    if (0..4).contains(&slot) {
        ctx.session.ext[conn].sel_char.score[slot as usize].level = ctx.world.mobs[conn].mob.base_score.level;
    }
    save_user(ctx, sink, conn, 1);
    let (tx, ty) = (ctx.world.mobs[conn].target_x, ctx.world.mobs[conn].target_y);
    if ctx.world.mob_grid.get(tx, ty) == conn as u16 {
        ctx.world.mob_grid.set(tx, ty, 0);
    }
    ctx.world.mobs[conn].mode = MOB_EMPTY;
    sink.on_delete_mob(conn, 2);
    ctx.world.mobs[conn].target_x = i32::from(ctx.world.mobs[conn].mob.home_town_x);
    ctx.world.mobs[conn].target_y = i32::from(ctx.world.mobs[conn].mob.home_town_y);
    if let Some(soa) = ctx.soa.as_deref_mut() {
        soa.update_slot_from_world(conn, ctx.world.users, ctx.world.mobs, &ctx.session.ext);
    }
    ctx.world
        .with_dispatch(|w| send_client_signal(w, sink, conn, conn as i16, MSG_CNF_CHARACTER_LOGOUT_OPCODE));
}

/// Clears active trade and autotrade buffers for `conn` (`Server.cpp::RemoveTrade`).
pub fn remove_trade(ctx: &mut SessionContext<'_, '_>, sink: &mut dyn SessionSink, conn: usize) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.world.users.len() {
        return;
    }
    ctx.session.ext[conn].trade_opponent_id = 0;
    for p in &mut ctx.session.ext[conn].trade_carry_pos[..MAX_TRADE] {
        *p = -1;
    }
    ctx.world.users[conn].auto_trade_title.fill(0);
    ctx.world.users[conn].auto_trade_tax = 0;
    ctx.world.users[conn].auto_trade_index = 0;
    ctx.world.users[conn].auto_trade_items.fill(Default::default());
    ctx.world.users[conn].auto_trade_coin.fill(0);
    for p in &mut ctx.world.users[conn].auto_trade_carry_pos[..MAX_AUTOTRADE] {
        *p = -1;
    }
    if ctx.world.users[conn].mode != USER_PLAY {
        return;
    }
    ctx.world
        .with_dispatch(|w| send_client_signal(w, sink, conn, conn as i16, 900));
    if ctx.world.users[conn].trade_mode != 0 {
        let (px, py) = (ctx.world.mobs[conn].target_x, ctx.world.mobs[conn].target_y);
        let (cm, _) = build_create_mob(
            ctx.world.mobs,
            conn,
            ctx.world.state.current_time,
            ctx.world.state.br_state,
        );
        let mut raw = cm.encode(MSG_CREATE_MOB_OPCODE);
        ctx.world
            .with_dispatch(|w| grid_multicast_pos(w, sink, px, py, &mut raw, 0));
        ctx.world.users[conn].trade_mode = 0;
    }
}

fn dispatch_move_action(
    ctx: &mut SessionContext<'_, '_>,
    sink: &mut dyn SessionSink,
    mob: usize,
    tx: i32,
    ty: i32,
    send_one: bool,
) {
    let mut act = build_action(
        &ctx.world.mobs[mob],
        mob,
        tx as i16,
        ty as i16,
        ctx.world.state.current_time,
    );
    act.effect = 1;
    let pkt: [u8; MSG_ACTION_SIZE] = act.encode(MSG_ACTION_OPCODE);
    if mob < MAX_USER {
        if send_one {
            let _ = sink.send_one_message(mob, &pkt);
        } else {
            let _ = sink.send_message(mob, &pkt, false);
        }
    }
    ctx.world
        .with_dispatch(|w| grid_multicast_move(w, sink, mob, tx, ty, Some(&pkt)));
}

/// Teleports entity `mob` to nearest open cell near `(x, y)` (`Server.cpp::DoTeleport`).
pub fn do_teleport(ctx: &mut SessionContext<'_, '_>, sink: &mut dyn SessionSink, mob: usize, x: i32, y: i32) {
    if mob >= MAX_MOB || mob >= ctx.world.mobs.len() {
        return;
    }
    let (mut tx, mut ty) = (x, y);
    let ok = if ctx.world.use_soa {
        ctx.world
            .mob_grid
            .find_empty_soa(mob as u16, &mut tx, &mut ty, ctx.world.heights)
    } else {
        ctx.world
            .mob_grid
            .find_empty(mob as u16, &mut tx, &mut ty, ctx.world.heights)
    };
    if ok {
        dispatch_move_action(ctx, sink, mob, tx, ty, false);
    }
}

/// Summons `target` to `(x, y)` even if grid search fails (`Server.cpp::DoSummon`).
pub fn do_summon(ctx: &mut SessionContext<'_, '_>, sink: &mut dyn SessionSink, target: usize, x: i32, y: i32) {
    if target >= MAX_MOB || target >= ctx.world.mobs.len() {
        return;
    }
    let (mut tx, mut ty) = (x, y);
    let _ = if ctx.world.use_soa {
        ctx.world
            .mob_grid
            .find_empty_soa(target as u16, &mut tx, &mut ty, ctx.world.heights)
    } else {
        ctx.world
            .mob_grid
            .find_empty(target as u16, &mut tx, &mut ty, ctx.world.heights)
    };
    dispatch_move_action(ctx, sink, target, tx, ty, true);
}

/// Wide-radius teleport using `find_empty_great` (`Server.cpp::DoGreatTeleport`).
pub fn do_great_teleport(ctx: &mut SessionContext<'_, '_>, sink: &mut dyn SessionSink, mob: usize, x: i32, y: i32) {
    if mob >= MAX_MOB || mob >= ctx.world.mobs.len() {
        return;
    }
    let (mut tx, mut ty) = (x, y);
    let ok = if ctx.world.use_soa {
        ctx.world
            .mob_grid
            .find_empty_great_soa(mob as u16, &mut tx, &mut ty, ctx.world.heights)
    } else {
        ctx.world
            .mob_grid
            .find_empty_great_scalar(mob as u16, &mut tx, &mut ty, ctx.world.heights)
    };
    if ok {
        dispatch_move_action(ctx, sink, mob, tx, ty, true);
    }
}
