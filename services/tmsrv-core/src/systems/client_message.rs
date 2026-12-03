//! Client packet dispatcher, guard checks, and handler routing (`net/ProcessClientMessage.cpp`).

use crate::metrics::TmMetricId;
use crate::netguard::packet_sizes::client_message_min_size;
use crate::packets::client_packets::decode_header;
use crate::systems::client_account::{
    exec_msg_account_login, exec_msg_account_secure, exec_msg_character_login, exec_msg_character_logout,
    exec_msg_create_character, exec_msg_delete_character, exec_msg_message_log, exec_msg_req_transper,
    exec_msg_restart,
};
use crate::systems::client_action::exec_msg_action;
use crate::systems::client_combat_misc::{
    exec_msg_apply_bonus, exec_msg_motion, exec_msg_pk_mode, exec_msg_set_short_skill,
};
use crate::systems::client_state::{ClientMessageContext, ClientMessageSink};
use crate::systems::session_core::add_crack_error;
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::client_message_tables::{
    MSG_ACCOUNT_LOGIN_OPCODE, MSG_ACCOUNT_SECURE_CLIENT_OPCODE, MSG_ACTION2_OPCODE, MSG_ACTION3_OPCODE,
    MSG_APPLY_BONUS_OPCODE, MSG_CHARACTER_LOGIN_OPCODE, MSG_CHARACTER_LOGOUT_OPCODE, MSG_CREATE_CHARACTER_OPCODE,
    MSG_DELETE_CHARACTER_OPCODE, MSG_MESSAGE_LOG_OPCODE, MSG_PING_OPCODE, MSG_PK_MODE_OPCODE,
    MSG_REQ_TRANSPER_CLIENT_OPCODE, MSG_RESTART_OPCODE, MSG_SET_SHORT_SKILL_OPCODE, is_delegated_client_opcode,
};
use crate::tables::db_message_tables::SKIPCHECKTICK;
use crate::tables::{MAX_USER, MSG_ACTION_OPCODE, MSG_MOTION_OPCODE, MSG_UPDATE_SCORE_OPCODE};

/// Validates framing, tick guards, short-packet telemetry, and dispatches one client packet (`ProcessClientMessage`).
pub fn process_client_message(
    ctx: &mut ClientMessageContext<'_, '_, '_>,
    sink: &mut dyn ClientMessageSink,
    conn: usize,
    raw: &[u8],
    is_server: bool,
) {
    let Some(hdr) = decode_header(raw) else {
        return;
    };
    if hdr.id < 0 || (hdr.id as usize) >= MAX_USER {
        sink.on_user_log(
            &format!(
                "err,packet Type:{} ID:{} Size:{} KeyWord:{}",
                hdr.msg_type, hdr.id, hdr.size, hdr.key_word
            ),
            "-system",
            0,
        );
        return;
    }
    if ctx.client.server_down >= 120 {
        return;
    }
    if conn > 0 && conn < MAX_USER && conn < ctx.sess.world.users.len() {
        ctx.sess.world.users[conn].last_receive_time = ctx.sess.session.sec_counter as i32;
    }
    if hdr.msg_type == MSG_PING_OPCODE {
        return;
    }
    let opcode = hdr.msg_type as u16;
    let min_size = client_message_min_size(opcode);
    if usize::from(hdr.size) < min_size || raw.len() < min_size {
        ctx.client.metrics.add(TmMetricId::RejectedShort, 1.0);
        let msg = format!(
            "err,packet short Type:{} Size:{} Min:{min_size}",
            hdr.msg_type, hdr.size
        );
        if conn > 0 && conn < MAX_USER && conn < ctx.sess.world.users.len() {
            let acc = String::from_utf8_lossy(cstr_bytes(&ctx.sess.world.users[conn].account_name)).into_owned();
            sink.on_user_log(&msg, &acc, ctx.sess.world.users[conn].ip);
        } else {
            sink.on_user_log(&msg, "-system", 0);
        }
        return;
    }
    if !is_server && hdr.client_tick == SKIPCHECKTICK as u32 {
        return;
    }

    let saved = ctx.client.push_reject_scope(conn, opcode, !is_server);
    match hdr.msg_type {
        MSG_ACCOUNT_LOGIN_OPCODE => exec_msg_account_login(ctx, sink, conn, raw),
        MSG_CHARACTER_LOGIN_OPCODE => exec_msg_character_login(ctx, sink, conn, raw),
        MSG_CHARACTER_LOGOUT_OPCODE => exec_msg_character_logout(ctx, sink, conn),
        MSG_DELETE_CHARACTER_OPCODE => exec_msg_delete_character(ctx, sink, conn, raw),
        MSG_REQ_TRANSPER_CLIENT_OPCODE => exec_msg_req_transper(ctx, sink, conn, raw),
        MSG_MESSAGE_LOG_OPCODE => exec_msg_message_log(ctx, sink, conn, raw),
        MSG_CREATE_CHARACTER_OPCODE => exec_msg_create_character(ctx, sink, conn, raw),
        MSG_ACCOUNT_SECURE_CLIENT_OPCODE => exec_msg_account_secure(sink, conn, raw),
        MSG_ACTION_OPCODE | MSG_ACTION2_OPCODE | MSG_ACTION3_OPCODE => exec_msg_action(ctx, sink, conn, raw),
        MSG_MOTION_OPCODE => exec_msg_motion(ctx, sink, conn, raw),
        MSG_UPDATE_SCORE_OPCODE => {
            if conn < ctx.sess.world.users.len() {
                let acc = String::from_utf8_lossy(cstr_bytes(&ctx.sess.world.users[conn].account_name)).into_owned();
                sink.on_user_log("cra client send update score", &acc, ctx.sess.world.users[conn].ip);
            }
            let _ = add_crack_error(ctx.sess, sink, conn, 2, 91);
            ctx.client.record_reject(ctx.sess.world.rejects, "pacote_do_servidor");
        }
        MSG_RESTART_OPCODE => exec_msg_restart(ctx, sink, conn),
        MSG_PK_MODE_OPCODE => exec_msg_pk_mode(ctx, sink, conn, raw),
        MSG_SET_SHORT_SKILL_OPCODE => exec_msg_set_short_skill(ctx, conn, raw),
        MSG_APPLY_BONUS_OPCODE => exec_msg_apply_bonus(ctx, sink, conn, raw),
        _ if is_delegated_client_opcode(opcode) => sink.on_delegate_opcode(opcode, conn, raw),
        _ => {
            let motivo = format!("tipo_0x{opcode:x}");
            ctx.client.record_reject(ctx.sess.world.rejects, &motivo);
        }
    }
    ctx.client.pop_reject_scope(saved);
}
