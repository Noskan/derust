//! Bounds-checked outgoing unicast packet emitters (`SendFunc.cpp` part 1).

#[path = "unicast_state.rs"]
mod unicast_state;

pub use unicast_state::{
    send_add_party, send_affect, send_cargo_coin, send_carry, send_equip, send_etc, send_hp_mode, send_item,
    send_remove_party, send_req_party, send_score, send_set_hp_mp, send_shop_list, send_war_info,
};

use crate::entities::{get_guilty, is_valid_mob_id};
use crate::packets::builders::{build_create_item, build_create_mob, build_create_mob_trade};
use crate::packets::send_packets::{
    encode_message_box_ok, encode_message_chat, encode_message_panel, encode_motion, encode_send_auto_trade,
    encode_standard, encode_standard_parm, encode_standard_parm2, encode_standard_parm3, encode_standard_short_parm2,
};
use crate::tables::{
    ESCENE_FIELD, MAX_ITEM, MAX_USER, MSG_CREATE_ITEM_OPCODE, MSG_CREATE_MOB_OPCODE, MSG_CREATE_MOB_TRADE_OPCODE,
    MSG_DECAY_ITEM_OPCODE, MSG_MESSAGE_BOX_OK_OPCODE, MSG_MESSAGE_CHAT_OPCODE, MSG_MESSAGE_PANEL_OPCODE,
    MSG_MOTION_OPCODE, MSG_PK_INFO_OPCODE, MSG_REMOVE_MOB_OPCODE, MSG_SEND_AUTO_TRADE_OPCODE, USER_PLAY,
};

use super::{DispatchSink, DispatchWorld, grid_multicast::grid_multicast_pos, user_play_ok, user_play_sock_ok};

/// Sends panel toast notification (`SendFunc.cpp::SendClientMessage`).
pub fn send_client_message(world: &mut DispatchWorld<'_>, sink: &mut dyn DispatchSink, conn: usize, msg: &[u8]) {
    if conn == 0 || conn >= MAX_USER || conn >= world.users.len() {
        return;
    }
    world.rejects.record_scoped_lang_bytes(conn, msg, world.lang);
    let buf = encode_message_panel(MSG_MESSAGE_PANEL_OPCODE, 0, world.current_time, msg);
    let _ = sink.send_message(conn, &buf, false);
}

/// Sends a `Language.txt` panel toast by ID, recording its exact ID in `TmRejects`
/// (matching C++ `Rejects.cpp` pointer-identity check before text fallback).
pub fn send_client_lang(world: &mut DispatchWorld<'_>, sink: &mut dyn DispatchSink, conn: usize, msg_id: i32) {
    if conn == 0 || conn >= MAX_USER || conn >= world.users.len() {
        return;
    }
    let Some(raw) = world.lang.get_raw(msg_id) else {
        return;
    };
    world.rejects.record_scoped_lang_id(conn, msg_id);
    let buf = encode_message_panel(MSG_MESSAGE_PANEL_OPCODE, 0, world.current_time, raw);
    let _ = sink.send_message(conn, &buf, false);
}

/// Sends legacy message box packet (`SendFunc.cpp::SendClientMessageOk`).
pub fn send_client_message_ok(
    world: &DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    conn: usize,
    msg: &[u8],
    useless1: i32,
    useless2: i32,
) {
    if conn == 0 || conn >= MAX_USER || conn >= world.users.len() {
        return;
    }
    let buf = encode_message_box_ok(
        MSG_MESSAGE_BOX_OK_OPCODE,
        0,
        world.current_time,
        useless1,
        useless2,
        msg,
    );
    let _ = sink.send_message(conn, &buf, false);
}

/// Sends 12-byte signal (`SendFunc.cpp::SendClientSignal`).
pub fn send_client_signal(world: &DispatchWorld<'_>, sink: &mut dyn DispatchSink, conn: usize, id: i16, signal: i16) {
    if conn == 0 || conn >= MAX_USER || conn >= world.users.len() {
        return;
    }
    let buf = encode_standard(signal, id, world.current_time);
    let _ = sink.send_message(conn, &buf, false);
}

/// Sends 16-byte single-parm signal (`SendFunc.cpp::SendClientSignalParm`).
pub fn send_client_signal_parm(
    world: &DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    conn: usize,
    id: i16,
    signal: i16,
    parm: i32,
) {
    if conn == 0 || conn >= MAX_USER || conn >= world.users.len() {
        return;
    }
    let buf = encode_standard_parm(signal, id, world.current_time, parm);
    let _ = sink.send_message(conn, &buf, false);
}

/// Sends 20-byte dual-parm signal (`SendFunc.cpp::SendClientSignalParm2`).
pub fn send_client_signal_parm2(
    world: &DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    conn: usize,
    id: i16,
    signal: i16,
    parm1: i32,
    parm2: i32,
) {
    if conn == 0 || conn >= MAX_USER || conn >= world.users.len() {
        return;
    }
    let buf = encode_standard_parm2(signal, id, world.current_time, parm1, parm2);
    let _ = sink.send_message(conn, &buf, false);
}

/// Sends 24-byte triple-parm signal (`SendFunc.cpp::SendClientSignalParm3`).
#[allow(clippy::too_many_arguments)]
pub fn send_client_signal_parm3(
    world: &DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    conn: usize,
    id: i16,
    signal: i16,
    parm1: i32,
    parm2: i32,
    parm3: i32,
) {
    if conn == 0 || conn >= MAX_USER || conn >= world.users.len() {
        return;
    }
    let buf = encode_standard_parm3(signal, id, world.current_time, parm1, parm2, parm3);
    let _ = sink.send_message(conn, &buf, false);
}

/// Sends 16-byte dual-short signal (`SendFunc.cpp::SendClientSignalShortParm2`).
pub fn send_client_signal_short_parm2(
    world: &DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    conn: usize,
    id: i16,
    signal: i16,
    parm1: i16,
    parm2: i16,
) {
    if conn == 0 || conn >= MAX_USER || conn >= world.users.len() {
        return;
    }
    let buf = encode_standard_short_parm2(signal, id, world.current_time, parm1, parm2);
    let _ = sink.send_message(conn, &buf, false);
}

/// Sends `MSG_CreateMob` or `MSG_CreateMobTrade` to `conn` (`SendFunc.cpp::SendCreateMob`).
pub fn send_create_mob(
    world: &mut DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    conn: usize,
    other_conn: usize,
    _b_send: i32,
) {
    if !user_play_sock_ok(world.users, conn) || other_conn >= world.mobs.len() {
        return;
    }
    let is_trade =
        other_conn > 0 && other_conn < MAX_USER && world.users.get(other_conn).is_some_and(|u| u.trade_mode == 1);
    if !is_trade {
        let (cm, _) = build_create_mob(world.mobs, other_conn, world.current_time, world.br_state);
        let raw = cm.encode(MSG_CREATE_MOB_OPCODE);
        let _ = sink.send_message(conn, &raw, true);
    } else {
        let (cmt, _) = build_create_mob_trade(world.mobs, world.users, other_conn, world.current_time);
        let raw = cmt.encode(MSG_CREATE_MOB_TRADE_OPCODE);
        let _ = sink.send_message(conn, &raw, true);
    }
}

/// Sends `MSG_CreateItem` for ground item slot `item` (`SendFunc.cpp::SendCreateItem`).
pub fn send_create_item(world: &DispatchWorld<'_>, sink: &mut dyn DispatchSink, conn: usize, item: usize, b_send: i32) {
    if conn == 0
        || conn >= MAX_USER
        || conn >= world.users.len()
        || item >= MAX_ITEM
        || item >= world.ground_items.len()
    {
        return;
    }
    let mut charges = [(0, 0); 5];
    for (dst, &(_, count, guild)) in charges.iter_mut().zip(world.guild_zones_tax_charge.iter()) {
        *dst = (count, guild);
    }
    let ci = build_create_item(world.ground_items, item, &charges, world.server_index);
    let raw = ci.encode(MSG_CREATE_ITEM_OPCODE);
    let _ = sink.send_message(conn, &raw, b_send != 0);
}

/// Broadcasts `conn` chat bubble around AOI excluding `conn` (`SendFunc.cpp::SendChat`).
pub fn send_chat(world: &mut DispatchWorld<'_>, sink: &mut dyn DispatchSink, conn: usize, msg: &[u8]) {
    if conn >= world.mobs.len() {
        return;
    }
    let mut raw = encode_message_chat(MSG_MESSAGE_CHAT_OPCODE, conn as i16, world.current_time, msg);
    let (tx, ty) = (world.mobs[conn].target_x, world.mobs[conn].target_y);
    grid_multicast_pos(world, sink, tx, ty, &mut raw, conn);
}

/// Broadcasts mob/NPC overhead speech bubble around AOI including self (`SendFunc.cpp::SendSay`).
pub fn send_say(world: &mut DispatchWorld<'_>, sink: &mut dyn DispatchSink, mob: usize, msg: &[u8]) {
    if mob >= world.mobs.len() {
        return;
    }
    let mut raw = encode_message_chat(MSG_MESSAGE_CHAT_OPCODE, mob as i16, world.current_time, msg);
    let (tx, ty) = (world.mobs[mob].target_x, world.mobs[mob].target_y);
    grid_multicast_pos(world, sink, tx, ty, &mut raw, 0);
}

/// Broadcasts animation/emotion packet around AOI (`SendFunc.cpp::SendEmotion`).
pub fn send_emotion(world: &mut DispatchWorld<'_>, sink: &mut dyn DispatchSink, conn: usize, motion: i16, parm: i16) {
    if conn >= world.mobs.len() {
        return;
    }
    let mut raw = encode_motion(MSG_MOTION_OPCODE, conn as i16, world.current_time, motion, parm, 0);
    let (tx, ty) = (world.mobs[conn].target_x, world.mobs[conn].target_y);
    grid_multicast_pos(world, sink, tx, ty, &mut raw, 0);
}

/// Sends despawn-mob frame to `dest` (`SendFunc.cpp::SendRemoveMob`).
pub fn send_remove_mob(
    world: &DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    dest: usize,
    sour: usize,
    remove_type: i32,
    b_send: i32,
) {
    if dest == 0 || dest >= MAX_USER || dest >= world.users.len() || !is_valid_mob_id(sour as i32) {
        return;
    }
    let buf = encode_standard_parm(MSG_REMOVE_MOB_OPCODE, sour as i16, world.current_time, remove_type);
    let _ = sink.send_message(dest, &buf, b_send != 0);
}

/// Sends decay-item frame to `dest` (`SendFunc.cpp::SendRemoveItem`).
pub fn send_remove_item(
    world: &DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    dest: usize,
    item_id: usize,
    b_send: i32,
) {
    if dest == 0 || dest >= MAX_USER || dest >= world.users.len() || item_id >= MAX_ITEM {
        return;
    }
    let buf = encode_standard_parm(
        MSG_DECAY_ITEM_OPCODE,
        ESCENE_FIELD,
        world.current_time,
        10_000 + item_id as i32,
    );
    let _ = sink.send_message(dest, &buf, b_send != 0);
}

/// Sends player stall listing (`196B` exact size) (`SendFunc.cpp::SendAutoTrade`).
pub fn send_auto_trade(world: &DispatchWorld<'_>, sink: &mut dyn DispatchSink, conn: usize, other_conn: usize) {
    if !user_play_ok(world.users, conn) || !user_play_ok(world.users, other_conn) {
        return;
    }
    let other = &world.users[other_conn];
    if other.trade_mode == 0 || world.users[conn].mode != USER_PLAY {
        return;
    }
    let buf = encode_send_auto_trade(
        MSG_SEND_AUTO_TRADE_OPCODE,
        ESCENE_FIELD,
        world.current_time,
        &other.auto_trade_title,
        &other.auto_trade_items,
        &other.auto_trade_carry_pos,
        &other.auto_trade_coin,
        other.auto_trade_tax,
        other_conn as i16,
    );
    if !sink.send_message(conn, &buf, false) {
        sink.on_close_user(conn);
    }
}

/// Sends PK highlight bit for `target` to `conn` (`SendFunc.cpp::SendPKInfo`).
pub fn send_pk_info(world: &mut DispatchWorld<'_>, sink: &mut dyn DispatchSink, conn: usize, target: usize) {
    if conn == 0 || conn >= MAX_USER || target == 0 || target >= MAX_USER || target >= world.users.len() {
        return;
    }
    let state = if world.newbie_event_server == 0 {
        let guilty = get_guilty(world.mobs, target);
        i32::from(
            guilty != 0
                || world.users[target].pk_mode != 0
                || world.rvr_state != 0
                || world.castle_state != 0
                || world.g_torre_state != 0,
        )
    } else {
        1
    };
    let buf = encode_standard_parm(MSG_PK_INFO_OPCODE, target as i16, world.current_time, state);
    let _ = sink.send_message(conn, &buf, false);
}
