//! Top-level DB-to-TMSrv packet dispatcher (`ProcessDBMessage.cpp`).

#[path = "db_message_player.rs"]
mod db_message_player;

use crate::dispatch::broadcast::sync_multicast;
use crate::dispatch::unicast::send_client_message;
use crate::packets::db_packets::{
    MSG_DB_NOTICE_SIZE, MSG_MAGIC_TRUMPET_SIZE, MSG_MESSAGE_DB_IMPLE_SIZE, MSG_NP_NOTICE_SIZE,
    decode_check_primary_account, decode_guild_report, decode_header, rd_i32,
};
use crate::packets::send_packets::encode_standard;
use crate::systems::session_state::{SessionContext, SessionSink};
use crate::systems::world_area::do_recall;
use crate::systems::world_event_state::{cstr_bytes, send_notice_logged};
use crate::systems::world_social::{do_ally, do_war, remove_party};
use crate::tables::db_message_tables::*;
use crate::tables::sec_timer_tables::USER_EMPTY;
use crate::tables::{MAX_USER, USER_PLAY};
use crate::world::get_village;

fn dispatch_system_db_msg(ctx: &mut SessionContext<'_, '_>, sink: &mut dyn SessionSink, opcode: i16, buf: &[u8]) {
    match opcode {
        MSG_TRANSPER_CHARACTER_OPCODE => {
            ctx.session.transper_character = 1;
            sink.on_user_log("TransperCharacter mode", "system", 0);
        }
        MSG_DB_SET_INDEX_OPCODE if buf.len() >= 24 => {
            let (p1, p2, p3) = (rd_i32(buf, 12), rd_i32(buf, 16), rd_i32(buf, 20));
            if p1 != -1 {
                ctx.world.state.server_group = p1;
                ctx.world.state.server_index = p3;
            }
            ctx.session.sapphire = p2;
        }
        MSG_WAR_OPCODE if buf.len() >= 20 => do_war(ctx.world, sink, rd_i32(buf, 12), rd_i32(buf, 16)),
        MSG_GUILD_ALLY_OPCODE if buf.len() >= 20 => do_ally(ctx.world, sink, rd_i32(buf, 12), rd_i32(buf, 16)),
        MSG_GUILD_INFO_OPCODE if buf.len() >= 24 => {
            let g = usize::try_from(rd_i32(buf, 12)).unwrap_or(usize::MAX);
            if g < ctx.world.guild_info.len() {
                ctx.world.guild_info[g] = dbsrv_core::guild::GuildInfo {
                    fame: i16::from_le_bytes([buf[16], buf[17]]),
                    clan: buf[18] as i8,
                    citizen: buf[19] as i8,
                    sub1: buf[20] as i8,
                    sub2: buf[21] as i8,
                    sub3: buf[22] as i8,
                };
            }
        }
        MSG_GUILD_REPORT_OPCODE => {
            if let Some(charged) = decode_guild_report(buf) {
                ctx.session.charged_guild_list = charged;
                ctx.session.has_charged_override = true;
            }
        }
        MSG_NP_NOTICE_OPCODE if buf.len() >= MSG_NP_NOTICE_SIZE => {
            if rd_i32(buf, 12) == 1 {
                let txt = cstr_bytes(&buf[36..MSG_NP_NOTICE_SIZE]).to_vec();
                send_notice_logged(ctx.world, sink, &txt);
            }
        }
        MSG_MESSAGE_DB_IMPLE_OPCODE if buf.len() >= MSG_MESSAGE_DB_IMPLE_SIZE => {
            let level = rd_i32(buf, 12);
            let mut sbuf = [0u8; 96];
            sbuf.copy_from_slice(&buf[16..112]);
            sbuf[94] = 0;
            sbuf[95] = 0;
            let txt = String::from_utf8_lossy(cstr_bytes(&sbuf)).into_owned();
            sink.on_user_log(&txt, "-system", 0);
            sink.on_process_imple(0, level, &txt);
        }
        MSG_MAGIC_TRUMPET_OPCODE if buf.len() >= MSG_MAGIC_TRUMPET_SIZE => {
            ctx.world.with_dispatch(|w| sync_multicast(w, sink, 0, buf, 0));
        }
        MSG_DB_NOTICE_OPCODE if buf.len() >= MSG_DB_NOTICE_SIZE => {
            let txt = cstr_bytes(&buf[12..MSG_DB_NOTICE_SIZE]).to_vec();
            send_notice_logged(ctx.world, sink, &txt);
        }
        MSG_DB_CHECK_PRIMARY_ACCOUNT_OPCODE => {
            if let Some((acc, mac)) = decode_check_primary_account(buf) {
                check_primary_account(ctx, sink, &acc, mac);
            }
        }
        _ => {}
    }
}

fn check_primary_account(ctx: &mut SessionContext<'_, '_>, sink: &mut dyn SessionSink, acc: &[u8], mac: [i32; 4]) {
    let target_acc = cstr_bytes(acc);
    let mut visit_one = |ctx: &mut SessionContext<'_, '_>, i: usize| {
        if ctx.world.users[i].mode == USER_EMPTY || !ctx.world.users[i].sock_active {
            return;
        }
        if ctx.session.ext[i].mac != mac {
            return;
        }
        if cstr_bytes(&ctx.world.users[i].account_name) == target_acc {
            ctx.world.users[i].only_trade = 0;
            return;
        }
        ctx.world.users[i].only_trade = 1;
        remove_party(ctx.world, sink, i);
        if ctx.world.mobs[i].mode == USER_PLAY {
            let (tx, ty) = (ctx.world.mobs[i].target_x, ctx.world.mobs[i].target_y);
            let village = get_village(tx, ty);
            let map_attr = ctx.attr.get_world(tx, ty);
            if !(0..5).contains(&village) && (map_attr & 0x80) == 0 {
                if let Some(raw) = ctx.world.lang.get_raw(NN_ONLY_VILLAGE).map(<[u8]>::to_vec) {
                    ctx.world.with_dispatch(|w| send_client_message(w, sink, i, &raw));
                }
                do_recall(ctx.world, sink, i);
            }
        }
    };
    if ctx.world.use_soa
        && let Some(soa) = ctx.soa.as_deref()
    {
        let mut matched = [0u16; 64];
        let mut mcount = 0usize;
        let mut overflow = false;
        for (pos, &m) in soa.active_macs.iter().enumerate() {
            if m == mac {
                if mcount < matched.len() {
                    matched[mcount] = soa.active_user_ids[pos];
                    mcount += 1;
                } else {
                    overflow = true;
                    break;
                }
            }
        }
        if !overflow {
            for &raw in &matched[..mcount] {
                visit_one(ctx, usize::from(raw));
            }
            return;
        }
    }
    for i in 1..MAX_USER.min(ctx.world.users.len()) {
        visit_one(ctx, i);
    }
}

/// Dispatches an incoming binary DB server packet (`ProcessDBMessage.cpp::ProcessDBMessage`).
pub fn process_db_message(ctx: &mut SessionContext<'_, '_>, sink: &mut dyn SessionSink, buf: &[u8]) {
    let Some((_sz, opcode, id, keyword)) = decode_header(buf) else {
        return;
    };
    if (opcode & FLAG_DB2GAME) == 0 || id < 0 || usize::from(id as u16) >= MAX_USER {
        sink.on_user_log(
            &format!("err,packet Type:{opcode} ID:{id} Size:{} KeyWord:{keyword}", buf.len()),
            "-system",
            0,
        );
        return;
    }
    let conn = usize::from(id as u16);
    if conn == 0 {
        dispatch_system_db_msg(ctx, sink, opcode, buf);
        return;
    }
    if ctx.world.users[conn].mode == USER_EMPTY {
        let pkt = encode_standard(MSG_DB_NO_NEED_SAVE_OPCODE, conn as i16, ctx.world.state.current_time);
        sink.on_db_send_packet(&pkt);
        return;
    }
    db_message_player::dispatch_player_db_msg(ctx, sink, conn, opcode, buf);
}
