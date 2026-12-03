//! Per-connection DB-to-TMSrv packet handlers (`conn > 0`) (`ProcessDBMessage.cpp`).

use crate::dispatch::unicast::{
    send_carry, send_client_message, send_client_signal, send_client_signal_parm2, send_item,
};
use crate::items::inventory::can_cargo;
use crate::items::visual::get_item_code;
use crate::loaders::language::LangArg;
use crate::packets::db_login_packets::{MSG_CNF_DELETE_CHARACTER_SIZE, MSG_CNF_NEW_CHARACTER_SIZE};
use crate::packets::db_packets::{
    MSG_CNF_CAPSULE_INFO_SIZE, MSG_DB_CLIENT_MESSAGE_SIZE, MSG_DB_CNF_SERVER_CHANGE_SIZE, MSG_DB_SAVING_QUIT_SIZE,
    MSG_NP_NOTICE_SIZE, MSG_REQ_TRANSPER_SIZE, MSG_SEND_EXP_RANKING_SIZE, decode_db_send_donate, decode_db_send_item,
    patch_i32_field, rd_i32, rewrite_packet_header,
};
use crate::packets::send_packets::{MSG_MESSAGE_BOX_OK_SIZE, encode_standard};
use crate::systems::db_message_login::{handle_db_cnf_account_login, handle_db_cnf_character_login};
use crate::systems::session_lifecycle::{char_logout, close_user, save_user};
use crate::systems::session_state::{SessionContext, SessionSink};
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::db_message_tables::*;
use crate::tables::item_spawn_tables::ITEM_PLACE_CARGO;
use crate::tables::sec_timer_tables::USER_SAVING4QUIT;
use crate::tables::{ESCENE_FIELD, ITEM_PLACE_EQUIP, MAX_CARGO, MOB_EMPTY, MOB_USER, USER_PLAY};

fn handle_db_send_item(ctx: &mut SessionContext<'_, '_>, sink: &mut dyn SessionSink, conn: usize, buf: &[u8]) {
    let Some((_res, acc, item)) = decode_db_send_item(buf) else {
        return;
    };
    let code = get_item_code(&item, ctx.world.item_list);
    let user_acc = String::from_utf8_lossy(cstr_bytes(&ctx.world.users[conn].account_name)).into_owned();
    let ip = ctx.world.users[conn].ip;
    if ctx.world.users[conn].mode < USER_SELCHAR {
        sink.on_user_log(&format!("tra,{user_acc}{code}"), "_fail_play_", ip);
        return;
    }
    if user_acc.as_bytes() != cstr_bytes(&acc) {
        sink.on_user_log(&format!("tra,{user_acc}{code}"), "_fail_name_", ip);
        return;
    }
    let place_in_cargo = |ctx: &mut SessionContext<'_, '_>, sink: &mut dyn SessionSink, slot: usize, tag: &str| {
        ctx.world.users[conn].cargo[slot] = item;
        ctx.world
            .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARGO, slot as i32, &item));
        let iname = ctx
            .world
            .item_list
            .get(i32::from(item.index))
            .map_or(&[][..], |e| e.name_bytes());
        let arrived = String::from_utf8_lossy(ctx.world.lang.get_raw(NN_ITEM_ARRIVED).unwrap_or(b"")).into_owned();
        let msg = format!("{arrived} [{}]", String::from_utf8_lossy(iname));
        ctx.world
            .with_dispatch(|w| send_client_message(w, sink, conn, msg.as_bytes()));
        sink.on_db_send_packet(&patch_i32_field(buf, 12, 0));
        sink.on_user_log(&format!("tra,{user_acc} {slot}{code}"), tag, ip);
        if ctx.world.users[conn].mode == USER_SELCHAR {
            save_user(ctx, sink, conn, 0);
        }
    };
    for i in 0..(MAX_CARGO - 2) {
        if can_cargo(
            &item,
            &ctx.world.users[conn].cargo,
            (i % 9) as i32,
            (i / 9) as i32,
            ctx.world.item_list,
        ) {
            place_in_cargo(ctx, sink, i, "_web1_");
            return;
        }
    }
    for i in (0..MAX_CARGO).rev() {
        if ctx.world.users[conn].cargo[i].index == 0 {
            place_in_cargo(ctx, sink, i, "_web2_");
            return;
        }
    }
    sink.on_db_send_packet(&patch_i32_field(buf, 12, 3));
    save_user(ctx, sink, conn, 1);
    sink.on_user_log(&format!("tra,{user_acc}{code}"), "_fail_empty_", ip);
}

fn send_fail_close(ctx: &mut SessionContext<'_, '_>, sink: &mut dyn SessionSink, conn: usize, msg: &[u8]) {
    ctx.world.with_dispatch(|w| send_client_message(w, sink, conn, msg));
    sink.on_flush_socket(conn);
    close_user(ctx, sink, conn);
}

pub(crate) fn dispatch_player_db_msg(
    ctx: &mut SessionContext<'_, '_>,
    sink: &mut dyn SessionSink,
    conn: usize,
    opcode: i16,
    buf: &[u8],
) {
    match opcode {
        MSG_REQ_TRANSPER_OPCODE if buf.len() >= MSG_REQ_TRANSPER_SIZE && ctx.session.transper_character != 0 => {
            let fwd = rewrite_packet_header(
                buf,
                MSG_REQ_TRANSPER_SIZE,
                None,
                Some(ESCENE_FIELD + 1),
                ctx.world.state.current_time,
            );
            let _ = sink.send_one_message(conn, &fwd);
            ctx.world.users[conn].mode = USER_SELCHAR;
        }
        MSG_DB_SEND_ITEM_OPCODE => handle_db_send_item(ctx, sink, conn, buf),
        MSG_NP_NOTICE_OPCODE
            if buf.len() >= MSG_NP_NOTICE_SIZE && rd_i32(buf, 12) == 0 && ctx.world.users[conn].mode == USER_PLAY =>
        {
            let txt = cstr_bytes(&buf[36..MSG_NP_NOTICE_SIZE]).to_vec();
            ctx.world.with_dispatch(|w| send_client_message(w, sink, conn, &txt));
        }
        MSG_DB_CNF_ACCOUNT_LOGIN_OPCODE => handle_db_cnf_account_login(ctx, sink, conn, buf),
        MSG_DB_NEW_ACCOUNT_FAIL_OPCODE => {
            ctx.world
                .with_dispatch(|w| send_client_signal(w, sink, conn, 0, MSG_NEW_ACCOUNT_FAIL_OPCODE));
            close_user(ctx, sink, conn);
        }
        MSG_DB_ACCOUNT_LOGIN_FAIL_ACCOUNT_OPCODE => {
            let raw = ctx
                .world
                .lang
                .get_raw(NN_NO_ACCOUNT_WITH_THAT_NAME)
                .unwrap_or(b"")
                .to_vec();
            send_fail_close(ctx, sink, conn, &raw);
        }
        MSG_DB_ACCOUNT_LOGIN_FAIL_BLOCK_OPCODE if buf.len() >= 16 => {
            let code = match rd_i32(buf, 12) {
                0 => b"X",
                1 => b"A",
                2 => b"B",
                _ => b"C",
            };
            let txt = ctx.world.lang.format(SN_BLOCKED_ACCOUNT, &[LangArg::Str(code)]);
            send_fail_close(ctx, sink, conn, &txt);
        }
        MSG_DB_ACCOUNT_LOGIN_FAIL_DISABLE_OPCODE => {
            let raw = ctx.world.lang.get_raw(NN_DISABLED_ACCOUNT).unwrap_or(b"").to_vec();
            send_fail_close(ctx, sink, conn, &raw);
        }
        MSG_ACCOUNT_SECURE_OPCODE | MSG_ACCOUNT_SECURE_FAIL_OPCODE => {
            ctx.world
                .with_dispatch(|w| send_client_signal(w, sink, conn, ESCENE_FIELD, opcode));
        }
        MSG_DB_ONLY_ONCE_PER_DAY_OPCODE => {
            let raw = ctx.world.lang.get_raw(NN_ONLY_ONCE_PER_DAY).unwrap_or(b"").to_vec();
            ctx.world.with_dispatch(|w| send_client_message(w, sink, conn, &raw));
            sink.on_flush_socket(conn);
        }
        MSG_DB_ACCOUNT_LOGIN_FAIL_PASS_OPCODE => {
            let raw = ctx.world.lang.get_raw(NN_WRONG_PASSWORD).unwrap_or(b"").to_vec();
            send_fail_close(ctx, sink, conn, &raw);
        }
        MSG_DB_CNF_NEW_CHARACTER_OPCODE if buf.len() >= MSG_CNF_NEW_CHARACTER_SIZE => {
            let fwd = rewrite_packet_header(
                buf,
                MSG_CNF_NEW_CHARACTER_SIZE,
                Some(MSG_CNF_NEW_CHARACTER_OPCODE),
                Some(ESCENE_FIELD + 1),
                ctx.world.state.current_time,
            );
            let _ = sink.send_one_message(conn, &fwd);
            ctx.world.users[conn].mode = USER_SELCHAR;
        }
        MSG_DB_CNF_DELETE_CHARACTER_OPCODE if buf.len() >= MSG_CNF_DELETE_CHARACTER_SIZE => {
            let fwd = rewrite_packet_header(
                buf,
                MSG_CNF_DELETE_CHARACTER_SIZE,
                Some(MSG_CNF_DELETE_CHARACTER_OPCODE),
                Some(ESCENE_FIELD + 1),
                ctx.world.state.current_time,
            );
            let _ = sink.send_one_message(conn, &fwd);
            ctx.world.users[conn].mode = USER_SELCHAR;
        }
        MSG_DB_DELETE_CHARACTER_FAIL_OPCODE => {
            ctx.world
                .with_dispatch(|w| send_client_signal(w, sink, conn, 0, MSG_DELETE_CHARACTER_FAIL_OPCODE));
            ctx.world.users[conn].mode = USER_SELCHAR;
        }
        MSG_DB_NEW_CHARACTER_FAIL_OPCODE => {
            ctx.world
                .with_dispatch(|w| send_client_signal(w, sink, conn, 0, MSG_NEW_CHARACTER_FAIL_OPCODE));
            ctx.world.users[conn].mode = USER_SELCHAR;
        }
        MSG_DB_CNF_CHARACTER_LOGIN_OPCODE => handle_db_cnf_character_login(ctx, sink, conn, buf),
        MSG_DB_CHARACTER_LOGIN_FAIL_OPCODE => {
            ctx.world
                .with_dispatch(|w| send_client_signal(w, sink, conn, 0, MSG_CHARACTER_LOGIN_FAIL_OPCODE));
            ctx.world.users[conn].mode = USER_SELCHAR;
            sink.on_crack_log(conn, " CharLoginFail");
        }
        MSG_DB_MESSAGE_BOX_OK_OPCODE if buf.len() >= MSG_MESSAGE_BOX_OK_SIZE => {
            let fwd = rewrite_packet_header(
                buf,
                MSG_MESSAGE_BOX_OK_SIZE,
                Some(MSG_MESSAGE_BOX_OK_OPCODE),
                Some(0),
                ctx.world.state.current_time,
            );
            let _ = sink.send_one_message(conn, &fwd);
        }
        MSG_DB_ALREADY_PLAYING_OPCODE => {
            ctx.world
                .with_dispatch(|w| send_client_signal(w, sink, conn, ESCENE_FIELD + 2, MSG_ALREADY_PLAYING_OPCODE));
            sink.on_flush_socket(conn);
            close_user(ctx, sink, conn);
        }
        MSG_DB_STILL_PLAYING_OPCODE => {
            ctx.world
                .with_dispatch(|w| send_client_signal(w, sink, conn, ESCENE_FIELD + 2, MSG_STILL_PLAYING_OPCODE));
            sink.on_flush_socket(conn);
            close_user(ctx, sink, conn);
        }
        MSG_DB_SAVING_QUIT_OPCODE if buf.len() >= MSG_DB_SAVING_QUIT_SIZE => {
            if ctx.world.users[conn].mode != USER_PLAY && ctx.world.users[conn].mode != USER_SAVING4QUIT {
                let sm = encode_standard(MSG_DB_NO_NEED_SAVE_OPCODE, conn as i16, ctx.world.state.current_time);
                sink.on_db_send_packet(&sm);
            }
            if matches!(ctx.world.users[conn].mode, USER_PLAY | USER_SELCHAR) {
                let lid = if rd_i32(buf, 28) == 0 {
                    NN_YOUR_ACCOUNT_FROM_OTHERS
                } else {
                    NN_DISABLED_ACCOUNT
                };
                if let Some(raw) = ctx.world.lang.get_raw(lid).map(<[u8]>::to_vec) {
                    ctx.world.with_dispatch(|w| send_client_message(w, sink, conn, &raw));
                }
                sink.on_flush_socket(conn);
            }
            close_user(ctx, sink, conn);
        }
        MSG_DB_CNF_ACCOUNT_LOGOUT_OPCODE => {
            let mname = String::from_utf8_lossy(cstr_bytes(&ctx.world.mobs[conn].mob.mob_name)).into_owned();
            let acc = String::from_utf8_lossy(cstr_bytes(&ctx.world.users[conn].account_name)).into_owned();
            sink.on_user_log(
                &format!("etc,charlogout conn:{conn} name:{mname}"),
                &acc,
                ctx.world.users[conn].ip,
            );
            ctx.world.mobs[conn].mode = MOB_EMPTY;
            ctx.world.users[conn].mode = crate::tables::sec_timer_tables::USER_ACCEPT;
            close_user(ctx, sink, conn);
        }
        MSG_DB_CNF_ARCH_CHARACTER_SUCESS_OPCODE if buf.len() >= 16 => {
            let parm = rd_i32(buf, 12);
            if let Some(raw) = ctx.world.lang.get_raw(NN_MY_KING_BLESS1).map(<[u8]>::to_vec) {
                ctx.world.with_dispatch(|w| send_client_message(w, sink, conn, &raw));
            }
            for eq in [10usize, 11usize] {
                ctx.world.mobs[conn].mob.equip[eq] = Default::default();
                ctx.world
                    .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_EQUIP, eq as i32, &Default::default()));
            }
            save_user(ctx, sink, conn, 0);
            char_logout(ctx, sink, conn);
            ctx.world.with_dispatch(|w| {
                send_client_signal_parm2(w, sink, conn, ESCENE_FIELD, MSG_SEND_ARCH_EFFECT_OPCODE, parm, 0)
            });
            let mname = String::from_utf8_lossy(cstr_bytes(&ctx.world.mobs[conn].mob.mob_name)).into_owned();
            let acc = String::from_utf8_lossy(cstr_bytes(&ctx.world.users[conn].account_name)).into_owned();
            sink.on_user_log(
                &format!("etc,arch create name:{mname} slot:{parm}"),
                &acc,
                ctx.world.users[conn].ip,
            );
        }
        MSG_DB_CNF_ARCH_CHARACTER_FAIL_OPCODE => {
            ctx.world.mobs[conn].mode = MOB_USER;
            if let Some(raw) = ctx.world.lang.get_raw(NN_NO_EMPTY_SLOT).map(<[u8]>::to_vec) {
                ctx.world.with_dispatch(|w| send_client_message(w, sink, conn, &raw));
            }
        }
        MSG_DB_SEND_DONATE_OPCODE => {
            if let Some((_res, acc, don)) = decode_db_send_donate(buf) {
                let u_acc = String::from_utf8_lossy(cstr_bytes(&ctx.world.users[conn].account_name)).into_owned();
                let ip = ctx.world.users[conn].ip;
                if ctx.world.users[conn].mode < USER_SELCHAR {
                    sink.on_user_log(&format!("tra,{u_acc}"), "_fail_play_", ip);
                } else if u_acc.as_bytes() != cstr_bytes(&acc) {
                    sink.on_user_log(&format!("tra,{u_acc}"), "_fail_name_", ip);
                } else {
                    ctx.session.ext[conn].donate += don;
                    if let Some(raw) = ctx.world.lang.get_raw(NN_CASH_CHARGE_OK).map(<[u8]>::to_vec) {
                        ctx.world.with_dispatch(|w| send_client_message(w, sink, conn, &raw));
                    }
                    sink.on_db_send_packet(&patch_i32_field(buf, 12, 0));
                    sink.on_user_log(&format!("recv,{u_acc} {don} donate"), "_web1_", ip);
                }
            }
        }
        MSG_CNF_CAPSULE_INFO_OPCODE if buf.len() >= MSG_CNF_CAPSULE_INFO_SIZE => {
            let _ = sink.send_one_message(conn, &buf[..MSG_CNF_CAPSULE_INFO_SIZE]);
        }
        MSG_DB_CNF_CAPSULE_FAIL_OPCODE | MSG_DB_CNF_CAPSULE_FAIL2_OPCODE => {
            let lid = if opcode == MSG_DB_CNF_CAPSULE_FAIL_OPCODE {
                NN_NO_EMPTY_SLOT
            } else {
                NN_CANT_USE_ID
            };
            ctx.world.with_dispatch(|w| {
                send_carry(w, sink, conn);
                if let Some(raw) = w.lang.get_raw(lid).map(<[u8]>::to_vec) {
                    send_client_message(w, sink, conn, &raw);
                }
            });
        }
        MSG_DB_CNF_CAPSULE_SUCESS_OPCODE => {
            ctx.world.mobs[conn].mob = Default::default();
            ctx.world.mobs[conn].extra = Default::default();
            save_user(ctx, sink, conn, 1);
        }
        MSG_GRIND_RANKING_DATA_OPCODE if buf.len() >= MSG_SEND_EXP_RANKING_SIZE => {
            let pr_name = cstr_bytes(&buf[68..100]);
            if ctx.world.users[conn].mode == USER_PLAY
                && !pr_name.is_empty()
                && pr_name == cstr_bytes(&ctx.world.mobs[conn].mob.mob_name)
            {
                let _ = sink.send_one_message(conn, &buf[..MSG_SEND_EXP_RANKING_SIZE]);
            }
        }
        MSG_DB_CLIENT_MESSAGE_OPCODE if buf.len() >= MSG_DB_CLIENT_MESSAGE_SIZE => {
            let txt = cstr_bytes(&buf[12..MSG_DB_CLIENT_MESSAGE_SIZE]).to_vec();
            ctx.world.with_dispatch(|w| send_client_message(w, sink, conn, &txt));
        }
        MSG_DB_SERVER_SEND1_OPCODE if buf.len() >= 16 => {
            let fwd = rewrite_packet_header(buf, 16, None, Some(ESCENE_FIELD), ctx.world.state.current_time);
            let _ = sink.send_message(conn, &fwd, false);
            sink.on_flush_socket(conn);
        }
        MSG_DB_CNF_SERVER_CHANGE_OPCODE if buf.len() >= MSG_DB_CNF_SERVER_CHANGE_SIZE => {
            let _ = sink.send_one_message(conn, &buf[..MSG_DB_CNF_SERVER_CHANGE_SIZE]);
            close_user(ctx, sink, conn);
        }
        _ => {}
    }
}
