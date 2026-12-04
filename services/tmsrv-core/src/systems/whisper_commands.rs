//! Player & GM slash-command handlers (`_MSG_MessageWhisper.cpp` part 1).

use dbsrv_core::protocol::CLASS_MASTER_MORTAL;
use dbsrv_core::protocol::types::Item;

use crate::dispatch::unicast::{send_client_message, send_item};
use crate::entities::{get_guilty, get_pk_point};
use crate::items::inventory::next_carry;
use crate::items::stack::{get_item_amount, set_item_amount};
use crate::loaders::{next_ws_token, parse_c_int_bytes};
use crate::metrics::TmMetricId;
use crate::packets::builders::{build_create_mob, build_create_mob_trade};
use crate::packets::send_packets::encode_standard_parm;
use crate::packets::whisper_wire::{
    CHAT_LENGTH, MSG_PK_INFO_OPCODE, MsgMessageWhisperWire, encode_db_activate_pin_code, encode_db_bug_report,
    encode_db_notice, encode_db_primary_account, encode_db_server_change, encode_magic_trumpet,
};
use crate::systems::item_handlers_state::{push_b, push_i};
use crate::systems::whisper_state::{
    BUG_REPORT_INTERVAL_MS, DN_CHANGE_COUNT, DN_LEVEL_LIMIT, DN_NO_TOWNSPEOPLE, DN_PLAY_QUEST, DN_REMAINDONATE,
    DN_SHOW_CHAO, NN_NO_SPEAK, NN_NOHAVE_QUEST, NN_PINCODE_3TIMES, NN_PINCODE_INVALID, NN_SND_MESSAGE, WhisperContext,
    WhisperLocalTime, WhisperSink, emit_whisper_log, push_2d, push_4d, send_whisper_int_lang, send_whisper_lang,
    send_whisper_str_lang, whisper_multicast_pos,
};
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::spawn_tables::ITEM_PLACE_CARRY;
use crate::tables::{MAX_CARRY, MAX_SERVER, MSG_CREATE_MOB_OPCODE, MSG_CREATE_MOB_TRADE_OPCODE};

const NN_KINGDOM: i32 = 184;
const NN_KING: i32 = 185;

#[inline]
fn handle_spk(ctx: &mut WhisperContext<'_, '_, '_>, sink: &mut dyn WhisperSink, conn: usize, text: &[u8]) {
    if ctx.state.mute_chat.get(conn).copied().unwrap_or(0) == 1 {
        send_whisper_lang(ctx, sink, conn, NN_NO_SPEAK);
        return;
    }
    let pos = if ctx.sess.world.use_soa
        && let Some(soa) = ctx.whisper_soa.as_deref()
    {
        soa.first_trumpet_usable(conn, &ctx.sess.world.mobs[conn].mob.carry)
    } else {
        let carry = &ctx.sess.world.mobs[conn].mob.carry;
        let mut p = 0usize;
        while p < MAX_CARRY - 4 {
            if carry[p].index == 3330 {
                break;
            }
            p = next_carry(carry, p);
        }
        p
    };
    if pos >= MAX_CARRY - 4 || ctx.sess.world.mobs[conn].mob.carry[pos].index != 3330 {
        return;
    }
    let amt = get_item_amount(&ctx.sess.world.mobs[conn].mob.carry[pos]);
    if amt > 1 {
        set_item_amount(&mut ctx.sess.world.mobs[conn].mob.carry[pos], amt - 1);
    } else {
        ctx.sess.world.mobs[conn].mob.carry[pos] = Item::empty();
    }
    let updated = ctx.sess.world.mobs[conn].mob.carry[pos];
    if ctx.sess.world.use_soa
        && let Some(soa) = ctx.whisper_soa.as_deref_mut()
    {
        soa.update_carry_slot(conn, pos, updated.index);
    }
    ctx.sess
        .world
        .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARRY, pos as i32, &updated));

    let mob_name = ctx.sess.world.mobs[conn].mob.mob_name;
    let mbuf = &mut *ctx.state.msg_buf;
    let mut mp = 0usize;
    push_b(mbuf, &mut mp, b"[");
    push_b(mbuf, &mut mp, cstr_bytes(&mob_name));
    push_b(mbuf, &mut mp, b"]> ");
    push_b(mbuf, &mut mp, cstr_bytes(text));
    let trumpet = encode_magic_trumpet(ctx.sess.world.state.current_time, &mbuf[..mp]);
    sink.on_db_send_packet(&trumpet);

    let ttext = cstr_bytes(&trumpet[12..12 + 127]);
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    let mut lp = 0usize;
    let lbuf = &mut *ctx.state.log_buf;
    push_b(lbuf, &mut lp, b"chat_spk,");
    push_b(lbuf, &mut lp, cstr_bytes(&mob_name));
    push_b(lbuf, &mut lp, b" ");
    push_b(lbuf, &mut lp, ttext);
    emit_whisper_log(lbuf, lp, &acc, ip, true, sink);
}

#[inline]
fn handle_tab(ctx: &mut WhisperContext<'_, '_, '_>, sink: &mut dyn WhisperSink, conn: usize, text: &[u8]) {
    if ctx.sess.world.mobs[conn].mob.current_score.level < 69
        && ctx.sess.world.mobs[conn].extra.class_master == CLASS_MASTER_MORTAL
    {
        send_whisper_int_lang(ctx, sink, conn, DN_LEVEL_LIMIT, 70);
        return;
    }
    let src = cstr_bytes(text);
    let cp = src.len().min(26);
    ctx.sess.world.mobs[conn].tab[..cp].copy_from_slice(&src[..cp]);
    ctx.sess.world.mobs[conn].tab[cp..26].fill(0);

    let (tx, ty) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    let ctime = ctx.sess.world.state.current_time;
    let br = ctx.sess.world.state.br_state;
    if ctx.sess.world.users[conn].trade_mode == 0 {
        let (msg, _) = build_create_mob(ctx.sess.world.mobs, conn, ctime, br);
        let mut raw = msg.encode(MSG_CREATE_MOB_OPCODE);
        whisper_multicast_pos(ctx, sink, tx, ty, &mut raw, 0);
    } else {
        let (msg, _) = build_create_mob_trade(ctx.sess.world.mobs, ctx.sess.world.users, conn, ctime);
        let mut raw = msg.encode(MSG_CREATE_MOB_TRADE_OPCODE);
        whisper_multicast_pos(ctx, sink, tx, ty, &mut raw, 0);
    }
    let pk_parm = if ctx.state.cfg.newbie_event_server == 0 {
        let guilty = get_guilty(ctx.sess.world.mobs, conn) > 0;
        let pkm = ctx.sess.world.users[conn].pk_mode != 0;
        let rvr = ctx.sess.world.state.rvr_state != 0 && (1023..=1280).contains(&tx) && (1919..=2179).contains(&ty);
        let castle = ctx.state.cfg.castle_state != 0 && (1024..=1153).contains(&tx) && (1664..=1793).contains(&ty);
        let torre = ctx.state.cfg.g_torre_state != 0 && (2430..=2560).contains(&tx) && (1825..=1925).contains(&ty);
        i32::from(guilty || pkm || rvr || castle || torre)
    } else {
        1
    };
    let mut pk = encode_standard_parm(MSG_PK_INFO_OPCODE, conn as i16, ctime, pk_parm);
    whisper_multicast_pos(ctx, sink, tx, ty, &mut pk, 0);
}

#[inline]
fn handle_bug(ctx: &mut WhisperContext<'_, '_, '_>, sink: &mut dyn WhisperSink, conn: usize, text: &[u8]) {
    let mut report = [0u8; CHAT_LENGTH];
    let n = cstr_bytes(text).len().min(CHAT_LENGTH - 1);
    report[..n].copy_from_slice(&text[..n]);
    if report[..n].iter().all(|&b| b == b' ') {
        ctx.sess
            .world
            .with_dispatch(|w| send_client_message(w, sink, conn, b"Uso: /bug o que aconteceu"));
        return;
    }
    let ext = &ctx.sess.session.ext[conn];
    if ext.bug_reported != 0 && ctx.state.tick_count.wrapping_sub(ext.last_bug_tick) < BUG_REPORT_INTERVAL_MS {
        ctx.sess.world.with_dispatch(|w| {
            send_client_message(w, sink, conn, b"Aguarde 1 minuto para mandar outro relato.");
        });
        return;
    }
    if !sink.on_db_sock_connected() {
        ctx.sess.world.with_dispatch(|w| {
            send_client_message(w, sink, conn, b"Relato nao enviado agora. Tente de novo em instantes.");
        });
        return;
    }
    let acc = ctx.sess.world.users[conn].account_name;
    let mob = ctx.sess.world.mobs[conn].mob.mob_name;
    let (tx, ty) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    let pkt = encode_db_bug_report(
        conn as i16,
        ctx.sess.world.state.current_time,
        &acc,
        &mob,
        ctx.sess.world.state.server_index,
        (tx, ty),
        &report[..n],
    );
    sink.on_db_send_packet(&pkt);
    ctx.sess.session.ext[conn].bug_reported = 1;
    ctx.sess.session.ext[conn].last_bug_tick = ctx.state.tick_count;
    sink.on_metric_add(TmMetricId::BugReports as usize, 1.0);
    ctx.sess
        .world
        .with_dispatch(|w| send_client_message(w, sink, conn, b"Relato enviado. Obrigado!"));
    let ip = ctx.sess.world.users[conn].ip;
    let mut lp = 0usize;
    let lbuf = &mut *ctx.state.log_buf;
    push_b(lbuf, &mut lp, b"etc,bug report ");
    let bn = n.min(60);
    push_b(lbuf, &mut lp, &report[..bn]);
    emit_whisper_log(lbuf, lp, &acc, ip, false, sink);
}

#[inline]
fn handle_pin(ctx: &mut WhisperContext<'_, '_, '_>, sink: &mut dyn WhisperSink, conn: usize, text: &[u8]) {
    let clean = cstr_bytes(text);
    let (tok, _) = next_ws_token(clean);
    if clean.len() != 36 || tok.is_empty() {
        send_whisper_lang(ctx, sink, conn, NN_PINCODE_INVALID);
        return;
    }
    let now = ctx.state.wall_time;
    if ctx.sess.world.mobs[conn].extra.donate_last_time + 7200 >= now {
        if ctx.sess.world.mobs[conn].extra.donate_count + 1 > 3 {
            send_whisper_lang(ctx, sink, conn, NN_PINCODE_3TIMES);
            return;
        }
    } else {
        ctx.sess.world.mobs[conn].extra.donate_last_time = now;
        ctx.sess.world.mobs[conn].extra.donate_count = 0;
    }
    let acc = ctx.sess.world.users[conn].account_name;
    let mob = ctx.sess.world.mobs[conn].mob.mob_name;
    let mac = ctx.sess.session.ext[conn].mac;
    let ip = ctx.sess.world.users[conn].ip;
    let pkt = encode_db_activate_pin_code(
        conn as i16,
        ctx.sess.world.state.current_time,
        tok,
        &acc,
        &mob,
        &mac,
        ip,
    );
    sink.on_db_send_packet(&pkt);
}

#[inline]
fn format_clock_time(ctx: &mut WhisperContext<'_, '_, '_>, full: bool) -> [u8; 32] {
    let lt = WhisperLocalTime::from_unix_local(ctx.state.wall_time, ctx.state.tz_offset_secs);
    let mut out = [0u8; 32];
    let mut p = 0usize;
    if full {
        push_2d(&mut out, &mut p, lt.day);
        push_b(&mut out, &mut p, b"-");
        push_2d(&mut out, &mut p, lt.mon);
        push_b(&mut out, &mut p, b"-");
        push_4d(&mut out, &mut p, lt.year);
        push_b(&mut out, &mut p, b" ");
        push_2d(&mut out, &mut p, lt.hour);
        push_b(&mut out, &mut p, b":");
        push_2d(&mut out, &mut p, lt.min);
        push_b(&mut out, &mut p, b":");
        push_2d(&mut out, &mut p, lt.sec);
    } else {
        push_b(&mut out, &mut p, b"!!");
        push_2d(&mut out, &mut p, lt.hour);
        push_2d(&mut out, &mut p, lt.min);
        push_2d(&mut out, &mut p, lt.sec);
    }
    out
}

fn send_msg(ctx: &mut WhisperContext<'_, '_, '_>, sink: &mut dyn WhisperSink, conn: usize, msg: &[u8]) {
    ctx.sess
        .world
        .with_dispatch(|w| send_client_message(w, sink, conn, msg));
}

fn log_clan_cmd(
    ctx: &mut WhisperContext<'_, '_, '_>,
    sink: &mut dyn WhisperSink,
    tag: &[u8],
    clan: i32,
    acc: &[u8],
    ip: u32,
) {
    let mut lp = 0usize;
    let lbuf = &mut *ctx.state.log_buf;
    push_b(lbuf, &mut lp, tag);
    push_i(lbuf, &mut lp, clan);
    push_b(lbuf, &mut lp, b" ");
    emit_whisper_log(lbuf, lp, acc, ip, false, sink);
}

/// Dispatches general player & GM slash commands; returns `true` if handled.
#[inline(never)]
pub(crate) fn handle_player_cmd(
    ctx: &mut WhisperContext<'_, '_, '_>,
    sink: &mut dyn WhisperSink,
    conn: usize,
    pkt: &MsgMessageWhisperWire,
) -> bool {
    let cmd = cstr_bytes(&pkt.mob_name);
    let ctime = ctx.sess.world.state.current_time;
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    let clan = i32::from(ctx.sess.world.mobs[conn].mob.clan);
    match cmd {
        b"cp" => send_whisper_int_lang(
            ctx,
            sink,
            conn,
            DN_SHOW_CHAO,
            get_pk_point(ctx.sess.world.mobs, conn) - 75,
        ),
        b"getout" => {
            ctx.sess.world.mobs[conn].extra.citizen = 0;
            send_whisper_lang(ctx, sink, conn, DN_NO_TOWNSPEOPLE);
            let mut lp = 0usize;
            let lbuf = &mut *ctx.state.log_buf;
            push_b(lbuf, &mut lp, b"etc,getout 0 ");
            emit_whisper_log(lbuf, lp, &acc, ip, false, sink);
        }
        b"srv" => {
            let srv = parse_c_int_bytes(cstr_bytes(&pkt.text));
            if srv > 0
                && srv < MAX_SERVER as i32
                && srv != ctx.sess.world.state.server_index + 1
                && srv <= ctx.state.cfg.num_server_in_group
            {
                let out = encode_db_server_change(conn as i16, ctime, srv, ctx.sess.session.ext[conn].slot);
                sink.on_db_send_packet(&out);
            }
        }
        b"gfame" => {
            let g = usize::from(ctx.sess.world.mobs[conn].mob.guild);
            if g != 0 && ctx.sess.world.mobs[conn].mob.guild_level == 9 && g < ctx.sess.world.guild_info.len() {
                let fame = i32::from(ctx.sess.world.guild_info[g].fame);
                let mut mp = 0usize;
                let mbuf = &mut *ctx.state.msg_buf;
                push_i(mbuf, &mut mp, fame);
                let mut sbuf = [0u8; 32];
                let sn = mp.min(32);
                sbuf[..sn].copy_from_slice(&ctx.state.msg_buf[..sn]);
                send_msg(ctx, sink, conn, &sbuf[..sn]);
            }
        }
        b"spk" => handle_spk(ctx, sink, conn, &pkt.text),
        b"qst" => match ctx.sess.world.mobs[conn].extra.arch_quests[4] {
            0 => send_whisper_lang(ctx, sink, conn, NN_NOHAVE_QUEST),
            1 => send_whisper_str_lang(ctx, sink, conn, DN_PLAY_QUEST, b"Contrato de Elime"),
            2 => send_whisper_str_lang(ctx, sink, conn, DN_PLAY_QUEST, b"Contrato de Sylphed"),
            3 => send_whisper_str_lang(ctx, sink, conn, DN_PLAY_QUEST, b"Contrato de Thelion"),
            4 => send_whisper_str_lang(ctx, sink, conn, DN_PLAY_QUEST, b"Contrato de Noas"),
            _ => send_msg(ctx, sink, conn, &[]),
        },
        b"nt" => send_whisper_int_lang(ctx, sink, conn, DN_CHANGE_COUNT, ctx.sess.world.mobs[conn].extra.nt),
        b"nig" => {
            let buf = format_clock_time(ctx, false);
            send_msg(ctx, sink, conn, &buf[..8]);
        }
        b"tab" => handle_tab(ctx, sink, conn, &pkt.text),
        b"snd" => {
            let src = cstr_bytes(&pkt.text);
            let cp = src.len().min(96);
            ctx.sess.world.mobs[conn].snd[..cp].copy_from_slice(&src[..cp]);
            ctx.sess.world.mobs[conn].snd[cp..96].fill(0);
            let mut mp = 0usize;
            let snd = ctx.sess.world.mobs[conn].snd;
            let raw = ctx.sess.world.lang.get_raw(NN_SND_MESSAGE).unwrap_or(b"");
            let mut msg = [0u8; 256];
            push_b(&mut msg, &mut mp, raw);
            push_b(&mut msg, &mut mp, b" ");
            push_b(&mut msg, &mut mp, cstr_bytes(&snd));
            send_msg(ctx, sink, conn, &msg[..mp]);
        }
        b"w2dupe" if ctx.state.cfg.enable_test_hooks => {
            ctx.sess.session.ext[conn].test_keep_trade = 1;
            send_msg(ctx, sink, conn, b"w2dupe");
        }
        b"bug" => handle_bug(ctx, sink, conn, &pkt.text),
        b"day" => send_msg(ctx, sink, conn, b"!#11  2"),
        b"time" => {
            let buf = format_clock_time(ctx, true);
            send_msg(ctx, sink, conn, &buf[..19]);
        }
        b"gm" | b"GM" => {
            let lvl = i32::from(ctx.sess.world.mobs[conn].mob.current_score.level) - 1000;
            let raw = cstr_bytes(&pkt.text);
            match core::str::from_utf8(raw) {
                Ok(cmd_str) => sink.on_process_imple(conn, lvl, cmd_str),
                Err(_) => sink.on_process_imple(conn, lvl, &String::from_utf8_lossy(raw)),
            }
        }
        b"pin" => handle_pin(ctx, sink, conn, &pkt.text),
        b"not" if ctx.sess.world.mobs[conn].mob.current_score.level >= 1000 => {
            let out = encode_db_notice(ctime, cstr_bytes(&pkt.text));
            sink.on_db_send_packet(&out);
        }
        b"wp" => send_whisper_int_lang(ctx, sink, conn, DN_REMAINDONATE, ctx.sess.session.ext[conn].donate),
        b"contaprincipal" => {
            let mac = ctx.sess.session.ext[conn].mac;
            let out = encode_db_primary_account(conn as i16, ctime, &mac, ip);
            sink.on_db_send_packet(&out);
        }
        _ if cmd == b"kingdom" || ctx.sess.world.lang.get_raw(NN_KINGDOM).is_some_and(|k| cmd == k) => {
            let (tx, ty) = match clan {
                7 => (1690, 1618),
                8 => (1690, 1842),
                _ => (1702, 1726),
            };
            sink.on_do_teleport(conn, tx, ty);
            log_clan_cmd(ctx, sink, b"etc,kingdom command ", clan, &acc, ip);
        }
        _ if cmd == b"king" || ctx.sess.world.lang.get_raw(NN_KING).is_some_and(|k| cmd == k) => {
            if clan == 7 {
                sink.on_do_teleport(conn, 1748, 1574);
            } else if clan == 8 {
                sink.on_do_teleport(conn, 1748, 1880);
            }
            log_clan_cmd(ctx, sink, b"etc,king command ", clan, &acc, ip);
        }
        _ => return false,
    }
    true
}
