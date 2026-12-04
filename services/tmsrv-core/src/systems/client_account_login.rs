//! Client account & character login handlers (`_MSG_AccountLogin.cpp`, `_MSG_CharacterLogin.cpp`).

use dbsrv_core::protocol::{ACCOUNTNAME_LENGTH, MOB_PER_ACCOUNT};

use crate::loaders::language::LangArg;
use crate::packets::client_packets::{
    MSG_ACCOUNT_LOGIN_SIZE, MSG_CHARACTER_LOGIN_SIZE, MsgAccountLogin, MsgCharacterLogin, rewrite_type_and_id,
};
use crate::systems::client_state::{
    ClientMessageContext, ClientMessageSink, netguard_check_login, send_client_msg_fmt, send_client_msg_id,
    send_client_msg_literal, send_signal_parm, sync_player_soa_slot,
};
use crate::systems::session_core::check_fail_account;
use crate::systems::session_lifecycle::close_user;
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::client_message_tables::{
    ADMIN_RESERV, APP_VERSION, DN_NOT_ALLOWED_ACCOUNT, MSG_DB_ACCOUNT_LOGIN_OPCODE, MSG_DB_CHARACTER_LOGIN_OPCODE,
    NN_3_TIMS_WRONG_PASS, NN_CHILD_PAY, NN_RECONNECT, NN_SELECT_CHARACTER, NN_USING_OTHER_SERVER_GROUP,
    NN_VERSION_NOT_MATCH_RERUN, NN_WAIT_CHECKING_BILLING, USER_CHARWAIT, USER_LOGIN,
};
use crate::tables::db_message_tables::USER_SELCHAR;
use crate::tables::sec_timer_tables::USER_ACCEPT;
use crate::tables::{MAX_USER, MOB_EMPTY, MOB_USER, NAME_LENGTH};

fn copy_account_token_upper(src: &[u8]) -> [u8; ACCOUNTNAME_LENGTH] {
    let mut out = [0u8; ACCOUNTNAME_LENGTH];
    let cend = src.iter().position(|&b| b == 0).unwrap_or(src.len()).min(15);
    let mut start = 0usize;
    while start < cend && src[start].is_ascii_whitespace() {
        start += 1;
    }
    let mut end = start;
    while end < cend && !src[end].is_ascii_whitespace() {
        end += 1;
    }
    for (dst, &b) in out.iter_mut().zip(&src[start..end]) {
        *dst = b.to_ascii_uppercase();
    }
    out
}

/// `_MSG_AccountLogin.cpp`: validates client version, edge login limit, fail-count, and forwards DB auth.
pub fn exec_msg_account_login(
    ctx: &mut ClientMessageContext<'_, '_, '_>,
    sink: &mut dyn ClientMessageSink,
    conn: usize,
    raw: &[u8],
) {
    if conn > 0 && conn < ctx.sess.world.users.len() {
        ctx.sess.world.users[conn].account_name[NAME_LENGTH - 1] = 0;
    }
    if conn == 0 || conn >= MAX_USER - ADMIN_RESERV || conn >= ctx.sess.world.users.len() {
        send_client_msg_id(ctx, sink, conn, NN_RECONNECT);
        sink.on_flush_socket(conn);
        close_user(ctx.sess, sink, conn);
        sync_player_soa_slot(ctx, conn);
        return;
    }
    let Some(pkt) = MsgAccountLogin::decode(raw) else {
        return;
    };
    if pkt.version != APP_VERSION {
        send_client_msg_fmt(
            ctx,
            sink,
            conn,
            NN_VERSION_NOT_MATCH_RERUN,
            &[LangArg::Int(APP_VERSION)],
        );
        sink.on_flush_socket(conn);
        close_user(ctx.sess, sink, conn);
        sync_player_soa_slot(ctx, conn);
        return;
    }
    if ctx.sess.world.users[conn].mode != USER_ACCEPT {
        send_client_msg_literal(ctx, sink, conn, b"Login now, wait a moment.");
        sink.on_crack_log(conn, " accountlogin");
        sink.on_flush_socket(conn);
        return;
    }
    ctx.sess.session.ext[conn].mac = pkt.mac;
    let acc_upper = copy_account_token_upper(&pkt.account_name);
    ctx.sess.world.users[conn].account_name = acc_upper;

    if !netguard_check_login(ctx, sink, conn) {
        send_client_msg_literal(ctx, sink, conn, b"Muitas tentativas de login. Aguarde 1 minuto.");
        sink.on_flush_socket(conn);
        close_user(ctx.sess, sink, conn);
        sync_player_soa_slot(ctx, conn);
        return;
    }
    if check_fail_account(ctx.sess, &acc_upper) >= 3 {
        send_client_msg_id(ctx, sink, conn, NN_3_TIMS_WRONG_PASS);
        sink.on_flush_socket(conn);
        return;
    }

    let mut fwd = [0u8; MSG_ACCOUNT_LOGIN_SIZE];
    fwd.copy_from_slice(&raw[..MSG_ACCOUNT_LOGIN_SIZE]);
    rewrite_type_and_id(&mut fwd, MSG_DB_ACCOUNT_LOGIN_OPCODE, conn as i16);
    fwd[28..44].copy_from_slice(&acc_upper);
    sink.on_db_send_packet(&fwd);
    ctx.sess.world.users[conn].mode = USER_LOGIN;
    ctx.sess.world.mobs[conn].mode = MOB_EMPTY;
    sync_player_soa_slot(ctx, conn);
}

fn finish_character_login(
    ctx: &mut ClientMessageContext<'_, '_, '_>,
    sink: &mut dyn ClientMessageSink,
    conn: usize,
    raw: &[u8],
    sel_lvl: i32,
) {
    let billing = ctx.sess.session.billing;
    let free_exp = ctx.sess.world.state.free_exp;
    let unk_2728 = ctx.sess.world.users[conn].unk_2728;
    let g_hour = ctx.client.g_hour;
    let allow = billing != 2 || unk_2728 != 1 || sel_lvl < free_exp || (g_hour > 7 && g_hour < 23);
    if !allow {
        send_client_msg_id(ctx, sink, conn, NN_CHILD_PAY);
        return;
    }
    if ctx.sess.world.users[conn].mode == USER_SELCHAR {
        ctx.sess.world.users[conn].mode = USER_CHARWAIT;
        ctx.sess.world.mobs[conn].mode = MOB_USER;
        ctx.sess.world.mobs[conn].mob.merchant = 0;
        let mut fwd = [0u8; MSG_CHARACTER_LOGIN_SIZE];
        fwd.copy_from_slice(&raw[..MSG_CHARACTER_LOGIN_SIZE]);
        rewrite_type_and_id(&mut fwd, MSG_DB_CHARACTER_LOGIN_OPCODE, conn as i16);
        sink.on_db_send_packet(&fwd);
        sync_player_soa_slot(ctx, conn);
    } else {
        send_client_msg_literal(ctx, sink, conn, b"Wait a moment.");
        let acc = String::from_utf8_lossy(cstr_bytes(&ctx.sess.world.users[conn].account_name)).into_owned();
        let mode = ctx.sess.world.users[conn].mode;
        sink.on_user_log(
            &format!("err,charlogin not user_selchar {conn} {mode}"),
            &acc,
            ctx.sess.world.users[conn].ip,
        );
    }
}

/// `_MSG_CharacterLogin.cpp`: checks slot, billing/time restrictions, and forwards char login to DB.
pub fn exec_msg_character_login(
    ctx: &mut ClientMessageContext<'_, '_, '_>,
    sink: &mut dyn ClientMessageSink,
    conn: usize,
    raw: &[u8],
) {
    if conn >= MAX_USER || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(pkt) = MsgCharacterLogin::decode(raw) else {
        return;
    };
    if pkt.slot < 0 || pkt.slot >= MOB_PER_ACCOUNT as i32 {
        send_client_msg_id(ctx, sink, conn, NN_SELECT_CHARACTER);
        return;
    }
    let slot = pkt.slot as usize;
    let sel_lvl = i32::from(ctx.sess.session.ext[conn].sel_char.score[slot].level);
    let free_exp = ctx.sess.world.state.free_exp;
    let billing = ctx.sess.session.billing;
    if sel_lvl < free_exp || sel_lvl >= 999 || billing != 2 {
        finish_character_login(ctx, sink, conn, raw, sel_lvl);
        return;
    }
    let unk_1816 = ctx.sess.session.ext[conn].unk_1816;
    if unk_1816 > 1 {
        if unk_1816 == 3 {
            send_client_msg_fmt(ctx, sink, conn, DN_NOT_ALLOWED_ACCOUNT, &[LangArg::Int(free_exp)]);
            send_signal_parm(ctx, sink, conn, 0, 404, 0);
            sink.on_flush_socket(conn);
        } else if unk_1816 == 4 {
            send_client_msg_id(ctx, sink, conn, NN_USING_OTHER_SERVER_GROUP);
        } else {
            finish_character_login(ctx, sink, conn, raw, sel_lvl);
        }
        return;
    }
    let unk_2732 = ctx.sess.session.ext[conn].unk_2732;
    let sec = ctx.sess.session.sec_counter;
    if unk_2732 != 0 && unk_2732 < sec.wrapping_sub(10) {
        ctx.sess.session.ext[conn].unk_2732 = 0;
        ctx.sess.session.ext[conn].unk_1816 = 5;
    } else {
        send_client_msg_id(ctx, sink, conn, NN_WAIT_CHECKING_BILLING);
        let acc = ctx.sess.world.users[conn].account_name;
        let _ = sink.on_send_billing(conn, &acc, 1, 1);
    }
}
