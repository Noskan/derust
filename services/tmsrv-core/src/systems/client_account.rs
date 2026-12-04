//! Client account & session handlers (`server/tmsrv/handlers/account/_MSG_*.cpp`).

#[path = "client_account_login.rs"]
mod client_account_login;

pub use client_account_login::{exec_msg_account_login, exec_msg_character_login};

use crate::dispatch::unicast::{send_etc, send_score, send_set_hp_mp};
use crate::packets::client_packets::{
    MSG_ACCOUNT_SECURE_SIZE, MSG_CREATE_CHARACTER_SIZE, MSG_DELETE_CHARACTER_SIZE, MSG_REQ_TRANSPER_SIZE,
    MsgCreateCharacter, MsgDeleteCharacter, MsgReqTransper, rewrite_type_and_id,
};
use crate::packets::send_packets::encode_standard;
use crate::strings::check_valid_string;
use crate::systems::client_state::{
    ClientMessageContext, ClientMessageSink, send_client_msg_literal, send_hp_mode_ctx, sync_player_soa_slot,
};
use crate::systems::session_lifecycle::{char_logout, do_teleport};
use crate::systems::world_area::do_recall;
use crate::systems::world_event_state::cstr_bytes;
use crate::systems::world_social::remove_party;
use crate::tables::client_message_tables::{
    MSG_DB_CREATE_CHARACTER_OPCODE, MSG_DB_DELETE_CHARACTER_OPCODE, USER_WAITDB,
};
use crate::tables::db_message_tables::{MSG_NEW_CHARACTER_FAIL_OPCODE, USER_SELCHAR};
use crate::tables::{MAX_USER, NAME_LENGTH, USER_PLAY};

/// `_MSG_CreateCharacter.cpp`: validates character name and forwards character creation to DB.
pub fn exec_msg_create_character(
    ctx: &mut ClientMessageContext<'_, '_, '_>,
    sink: &mut dyn ClientMessageSink,
    conn: usize,
    raw: &[u8],
) {
    if conn >= MAX_USER || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(mut pkt) = MsgCreateCharacter::decode(raw) else {
        return;
    };
    pkt.mob_name[NAME_LENGTH - 1] = 0;
    pkt.mob_name[NAME_LENGTH - 2] = 0;
    if ctx.sess.world.users[conn].mode != USER_SELCHAR {
        let acc = String::from_utf8_lossy(cstr_bytes(&ctx.sess.world.users[conn].account_name)).into_owned();
        let mode = ctx.sess.world.users[conn].mode;
        sink.on_user_log(
            &format!("err,createchar not user_selchar {conn} {mode}"),
            &acc,
            ctx.sess.world.users[conn].ip,
        );
        let sig = encode_standard(MSG_NEW_CHARACTER_FAIL_OPCODE, 0, ctx.sess.world.state.current_time);
        let _ = sink.send_message(conn, &sig, false);
        return;
    }
    if check_valid_string(&pkt.mob_name) {
        let mut fwd = [0u8; MSG_CREATE_CHARACTER_SIZE];
        fwd.copy_from_slice(&raw[..MSG_CREATE_CHARACTER_SIZE]);
        fwd[16..32].copy_from_slice(&pkt.mob_name);
        rewrite_type_and_id(&mut fwd, MSG_DB_CREATE_CHARACTER_OPCODE, conn as i16);
        ctx.sess.world.users[conn].mode = USER_WAITDB;
        sink.on_db_send_packet(&fwd);
        let name = String::from_utf8_lossy(cstr_bytes(&pkt.mob_name)).into_owned();
        let acc = String::from_utf8_lossy(cstr_bytes(&ctx.sess.world.users[conn].account_name)).into_owned();
        sink.on_user_log(
            &format!("etc,createchar name:{name} {conn} {USER_WAITDB}"),
            &acc,
            ctx.sess.world.users[conn].ip,
        );
        sync_player_soa_slot(ctx, conn);
    } else {
        let sig = encode_standard(MSG_NEW_CHARACTER_FAIL_OPCODE, 0, ctx.sess.world.state.current_time);
        let _ = sink.send_message(conn, &sig, false);
    }
}

/// `_MSG_DeleteCharacter.cpp`: validates `USER_SELCHAR` and forwards character deletion to DB.
pub fn exec_msg_delete_character(
    ctx: &mut ClientMessageContext<'_, '_, '_>,
    sink: &mut dyn ClientMessageSink,
    conn: usize,
    raw: &[u8],
) {
    if conn >= MAX_USER || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(mut pkt) = MsgDeleteCharacter::decode(raw) else {
        return;
    };
    pkt.mob_name[NAME_LENGTH - 1] = 0;
    let acc = String::from_utf8_lossy(cstr_bytes(&ctx.sess.world.users[conn].account_name)).into_owned();
    if ctx.sess.world.users[conn].mode == USER_SELCHAR {
        let mut fwd = [0u8; MSG_DELETE_CHARACTER_SIZE];
        fwd.copy_from_slice(&raw[..MSG_DELETE_CHARACTER_SIZE]);
        fwd[16..32].copy_from_slice(&pkt.mob_name);
        rewrite_type_and_id(&mut fwd, MSG_DB_DELETE_CHARACTER_OPCODE, conn as i16);
        ctx.sess.world.users[conn].mode = USER_WAITDB;
        sink.on_db_send_packet(&fwd);
        let mob_name = String::from_utf8_lossy(cstr_bytes(&ctx.sess.world.mobs[conn].mob.mob_name)).into_owned();
        sink.on_user_log(
            &format!("etc,delchar name:{mob_name} {conn} {USER_WAITDB}"),
            &acc,
            ctx.sess.world.users[conn].ip,
        );
        sync_player_soa_slot(ctx, conn);
    } else {
        let mode = ctx.sess.world.users[conn].mode;
        send_client_msg_literal(ctx, sink, conn, b"Deleting Character. wait a moment.");
        sink.on_user_log(
            &format!("err,delchar not user_selchar {conn} {mode}"),
            &acc,
            ctx.sess.world.users[conn].ip,
        );
    }
}

/// `_MSG_CharacterLogout.cpp`: leaves party, saves & exits world to character selection, and flushes socket.
pub fn exec_msg_character_logout(
    ctx: &mut ClientMessageContext<'_, '_, '_>,
    sink: &mut dyn ClientMessageSink,
    conn: usize,
) {
    remove_party(ctx.sess.world, sink, conn);
    char_logout(ctx.sess, sink, conn);
    sync_player_soa_slot(ctx, conn);
    sink.on_flush_socket(conn);
}

/// `_MSG_Restart.cpp`: revives dead/playing character to RvR safe base or home town (`DoRecall`).
pub fn exec_msg_restart(ctx: &mut ClientMessageContext<'_, '_, '_>, sink: &mut dyn ClientMessageSink, conn: usize) {
    if conn >= MAX_USER || conn >= ctx.sess.world.users.len() {
        return;
    }
    if ctx.sess.world.users[conn].mode != USER_PLAY {
        send_hp_mode_ctx(ctx, sink, conn);
        return;
    }
    ctx.sess.world.mobs[conn].mob.current_score.hp = 2;
    ctx.sess.world.users[conn].num_error = 0;
    ctx.sess.world.with_dispatch(|w| {
        send_score(w, sink, conn);
        send_set_hp_mp(w, sink, conn);
    });
    let tx = ctx.sess.world.mobs[conn].target_x;
    let ty = ctx.sess.world.mobs[conn].target_y;
    let clan = ctx.sess.world.mobs[conn].mob.clan;
    if (1017..=1290).contains(&tx) && (1911..=2183).contains(&ty) && clan == 7 {
        let rx = 1061 + (ctx.sess.world.rng.next_i32() % 3);
        let ry = 2129 + (ctx.sess.world.rng.next_i32() % 3);
        do_teleport(ctx.sess, sink, conn, rx, ry);
    } else if (1017..=1290).contains(&tx) && (1911..=2183).contains(&ty) && clan == 8 {
        let rx = 1237 + (ctx.sess.world.rng.next_i32() % 3);
        let ry = 1966 + (ctx.sess.world.rng.next_i32() % 3);
        do_teleport(ctx.sess, sink, conn, rx, ry);
    } else {
        do_recall(ctx.sess.world, sink, conn);
    }
    sync_player_soa_slot(ctx, conn);
    let mname = String::from_utf8_lossy(cstr_bytes(&ctx.sess.world.mobs[conn].mob.mob_name)).into_owned();
    let hp = ctx.sess.world.mobs[conn].mob.current_score.hp;
    let acc = String::from_utf8_lossy(cstr_bytes(&ctx.sess.world.users[conn].account_name)).into_owned();
    sink.on_user_log(
        &format!("etc,restart char:{mname} hp:{hp}"),
        &acc,
        ctx.sess.world.users[conn].ip,
    );
    ctx.sess.world.with_dispatch(|w| send_etc(w, sink, conn));
}

/// `_MSG_AccountSecure.cpp`: forwards secondary numeric PIN verification packet to DB.
pub fn exec_msg_account_secure(sink: &mut dyn ClientMessageSink, conn: usize, raw: &[u8]) {
    if conn == 0 || conn >= MAX_USER || raw.len() < MSG_ACCOUNT_SECURE_SIZE {
        return;
    }
    let mut fwd = [0u8; MSG_ACCOUNT_SECURE_SIZE];
    fwd.copy_from_slice(&raw[..MSG_ACCOUNT_SECURE_SIZE]);
    let cur_type = i16::from_le_bytes([fwd[4], fwd[5]]);
    rewrite_type_and_id(&mut fwd, cur_type, conn as i16);
    sink.on_db_send_packet(&fwd);
}

/// `_MSG_ReqTransper.cpp`: validates transfer mode and forwards rename/transfer request to DB.
pub fn exec_msg_req_transper(
    ctx: &mut ClientMessageContext<'_, '_, '_>,
    sink: &mut dyn ClientMessageSink,
    conn: usize,
    raw: &[u8],
) {
    if conn >= MAX_USER || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(mut pkt) = MsgReqTransper::decode(raw) else {
        return;
    };
    pkt.old_name[NAME_LENGTH - 1] = 0;
    pkt.new_name[NAME_LENGTH - 1] = 0;
    let acc = String::from_utf8_lossy(cstr_bytes(&ctx.sess.world.users[conn].account_name)).into_owned();
    if ctx.sess.session.transper_character == 0 {
        sink.on_user_log(
            "err,transper request but not transper mode",
            &acc,
            ctx.sess.world.users[conn].ip,
        );
        return;
    }
    if ctx.sess.world.users[conn].mode != USER_SELCHAR {
        let mode = ctx.sess.world.users[conn].mode;
        sink.on_user_log(
            &format!("err,transper not user_selchar {conn} {mode}"),
            &acc,
            ctx.sess.world.users[conn].ip,
        );
        return;
    }
    let mut fwd = [0u8; MSG_REQ_TRANSPER_SIZE];
    fwd.copy_from_slice(&raw[..MSG_REQ_TRANSPER_SIZE]);
    fwd[20..36].copy_from_slice(&pkt.old_name);
    fwd[36..52].copy_from_slice(&pkt.new_name);
    let cur_type = i16::from_le_bytes([fwd[4], fwd[5]]);
    rewrite_type_and_id(&mut fwd, cur_type, conn as i16);
    ctx.sess.world.users[conn].mode = USER_WAITDB;
    sink.on_db_send_packet(&fwd);
    let old_s = String::from_utf8_lossy(cstr_bytes(&pkt.old_name)).into_owned();
    let new_s = String::from_utf8_lossy(cstr_bytes(&pkt.new_name)).into_owned();
    sink.on_user_log(
        &format!("etc,transper slot:{} old:{old_s} new:{new_s}", pkt.slot),
        &acc,
        ctx.sess.world.users[conn].ip,
    );
    sync_player_soa_slot(ctx, conn);
}

/// `_MSG_MessageLog.cpp`: sanitizes control bytes and logs client-reported map/mesh errors.
pub fn exec_msg_message_log(
    ctx: &ClientMessageContext<'_, '_, '_>,
    sink: &mut dyn ClientMessageSink,
    conn: usize,
    raw: &[u8],
) {
    if conn >= MAX_USER || conn >= ctx.sess.world.users.len() || raw.len() < 140 {
        return;
    }
    let mut text = [0u8; 128];
    text.copy_from_slice(&raw[12..140]);
    text[127] = 0;
    let mut end = 0usize;
    while end < text.len() && text[end] != 0 {
        if text[end] < 0x20 {
            text[end] = b' ';
        }
        end += 1;
    }
    let msg = String::from_utf8_lossy(&text[..end]);
    let acc = String::from_utf8_lossy(cstr_bytes(&ctx.sess.world.users[conn].account_name)).into_owned();
    sink.on_user_log(&format!("clienterr,{msg}"), &acc, ctx.sess.world.users[conn].ip);
}
