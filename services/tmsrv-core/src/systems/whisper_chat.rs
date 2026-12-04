//! Guild/ally, party, kingdom, citizen, PM & `/r` whisper router (`_MSG_MessageWhisper.cpp` part 3).

use crate::dispatch::broadcast::{sync_kingdom_multicast, sync_multicast};
use crate::dispatch::unicast::send_client_message;
use crate::loaders::language::LangArg;
use crate::packets::whisper_wire::MsgMessageWhisperWire;
use crate::systems::item_handlers_state::{push_b, push_i};
use crate::systems::whisper_commands::handle_player_cmd;
use crate::systems::whisper_guild::handle_guild_cmd;
use crate::systems::whisper_state::{
    CHAT_COOLDOWN_MS, NN_CHECK_USER_INFO, NN_DENY_WHISPER, NN_NO_ONE_TO_REPLY, NN_NO_SPEAK, NN_NOT_CONNECTED,
    NN_ONLY_GUILD_MEMBER_CAN, NN_REPLY, NN_SND_MESSAGE, WhisperContext, WhisperSink, emit_whisper_log,
    send_whisper_lang, whisper_get_user_by_name,
};
use crate::systems::whisper_summon::handle_summon_cmd;
use crate::systems::world_event_state::{cstr_bytes, guild_name_bytes};
use crate::tables::{MAX_PARTY, MAX_USER, NAME_LENGTH, USER_PLAY};

fn handle_guild_chat(
    ctx: &mut WhisperContext<'_, '_, '_>,
    sink: &mut dyn WhisperSink,
    conn: usize,
    mut pkt: MsgMessageWhisperWire,
) {
    let mob_name = ctx.sess.world.mobs[conn].mob.mob_name;
    pkt.mob_name.copy_from_slice(&mob_name);
    pkt.color = 3;
    pkt.id = conn as i16;
    let guild = ctx.sess.world.mobs[conn].mob.guild;
    if guild == 0 {
        send_whisper_lang(ctx, sink, conn, NN_ONLY_GUILD_MEMBER_CAN);
        return;
    }
    let ally = ctx.sess.world.guild_ally.get(usize::from(guild)).copied().unwrap_or(0);
    let is_ally = pkt.text[1] == b'-';
    let encoded = pkt.encode(ctx.sess.world.state.current_time);

    if ctx.sess.world.use_soa
        && let Some(soa) = ctx.whisper_soa.as_deref()
    {
        for ((&id_u16, &ig), &off) in soa.guild_play_ids.iter().zip(&soa.guild_ids).zip(&soa.guild_chat_off) {
            let i = usize::from(id_u16);
            if i != conn && off == 0 && (ig == guild || (is_ally && ally != 0 && ig == ally)) {
                let _ = sink.send_message(i, &encoded, false);
            }
        }
    } else {
        let limit = MAX_USER.min(ctx.sess.world.users.len()).min(ctx.sess.world.mobs.len());
        for i in 1..limit {
            if ctx.sess.world.users[i].mode != USER_PLAY || i == conn || ctx.sess.session.ext[i].guild_chat != 0 {
                continue;
            }
            let ig = ctx.sess.world.mobs[i].mob.guild;
            if ig != guild && (!is_ally || ig != ally || ally == 0) {
                continue;
            }
            let _ = sink.send_message(i, &encoded, false);
        }
    }
    let gname = guild_name_bytes(
        ctx.sess.world.guild_names,
        ctx.sess.world.state.server_group,
        i32::from(guild),
    );
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    let mut lp = 0usize;
    let lbuf = &mut *ctx.state.log_buf;
    push_b(lbuf, &mut lp, b"chat_guild, ");
    push_b(lbuf, &mut lp, cstr_bytes(&pkt.mob_name));
    push_b(lbuf, &mut lp, b" : ");
    push_b(lbuf, &mut lp, cstr_bytes(&pkt.text));
    push_b(lbuf, &mut lp, b" guild:");
    push_b(lbuf, &mut lp, cstr_bytes(&gname));
    emit_whisper_log(lbuf, lp, &acc, ip, true, sink);
}

fn handle_party_chat(
    ctx: &mut WhisperContext<'_, '_, '_>,
    sink: &mut dyn WhisperSink,
    conn: usize,
    mut pkt: MsgMessageWhisperWire,
) {
    pkt.mob_name.copy_from_slice(&ctx.sess.world.mobs[conn].mob.mob_name);
    let myleader = if ctx.sess.world.mobs[conn].leader <= 0 {
        conn
    } else {
        ctx.sess.world.mobs[conn].leader as usize
    };
    if myleader == 0 || myleader >= MAX_USER || ctx.sess.world.users[myleader].mode != USER_PLAY {
        return;
    }
    pkt.id = conn as i16;
    let encoded = pkt.encode(ctx.sess.world.state.current_time);
    if myleader != conn && ctx.sess.world.users[myleader].party_chat == 0 {
        let _ = sink.send_message(myleader, &encoded, false);
    }
    for i in 0..MAX_PARTY {
        let pc = i32::from(ctx.sess.world.mobs[myleader].party_list[i]);
        if pc <= 0 || pc >= MAX_USER as i32 {
            continue;
        }
        let pu = pc as usize;
        if pu != conn && ctx.sess.world.users[pu].mode == USER_PLAY && ctx.sess.world.users[pu].party_chat == 0 {
            let _ = sink.send_message(pu, &encoded, false);
        }
    }
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    let mut lp = 0usize;
    let lbuf = &mut *ctx.state.log_buf;
    push_b(lbuf, &mut lp, b"chat_party, ");
    push_b(lbuf, &mut lp, cstr_bytes(&pkt.mob_name));
    push_b(lbuf, &mut lp, b" : ");
    push_b(lbuf, &mut lp, cstr_bytes(&pkt.text));
    emit_whisper_log(lbuf, lp, &acc, ip, true, sink);
}

fn handle_global_channel(
    ctx: &mut WhisperContext<'_, '_, '_>,
    sink: &mut dyn WhisperSink,
    conn: usize,
    mut pkt: MsgMessageWhisperWire,
    kingdom_only: bool,
) {
    let prev = ctx.sess.session.ext[conn].message as u32;
    let now = ctx.state.tick_count;
    if prev != 0 {
        let elapsed = now.wrapping_sub(prev) as i32;
        ctx.sess.session.ext[conn].message = now as i32;
        if elapsed < CHAT_COOLDOWN_MS as i32 {
            ctx.sess
                .world
                .with_dispatch(|w| send_client_message(w, sink, conn, b"Aguarde 3 segundos."));
            return;
        }
    }
    ctx.sess.session.ext[conn].message = now as i32;
    pkt.mob_name.copy_from_slice(&ctx.sess.world.mobs[conn].mob.mob_name);
    let encoded = pkt.encode(ctx.sess.world.state.current_time);
    let clan = i32::from(ctx.sess.world.mobs[conn].mob.clan);
    if kingdom_only {
        ctx.sess
            .world
            .with_dispatch(|w| sync_kingdom_multicast(w, sink, conn, clan, &encoded, 0));
    } else {
        ctx.sess
            .world
            .with_dispatch(|w| sync_multicast(w, sink, conn, &encoded, 0));
    }
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    let mut lp = 0usize;
    let lbuf = &mut *ctx.state.log_buf;
    if kingdom_only {
        push_b(lbuf, &mut lp, b"chat_kingdom, ");
        push_b(lbuf, &mut lp, cstr_bytes(&pkt.mob_name));
        push_b(lbuf, &mut lp, b" : ");
        push_b(lbuf, &mut lp, cstr_bytes(&pkt.text));
        push_b(lbuf, &mut lp, b" reino:");
        push_i(lbuf, &mut lp, clan);
    } else {
        push_b(lbuf, &mut lp, b"chat_cidadao, ");
        push_b(lbuf, &mut lp, cstr_bytes(&pkt.mob_name));
        push_b(lbuf, &mut lp, b" : ");
        push_b(lbuf, &mut lp, cstr_bytes(&pkt.text));
    }
    emit_whisper_log(lbuf, lp, &acc, ip, true, sink);
}

fn handle_pm_or_lookup(
    ctx: &mut WhisperContext<'_, '_, '_>,
    sink: &mut dyn WhisperSink,
    conn: usize,
    mut pkt: MsgMessageWhisperWire,
) {
    pkt.mob_name[NAME_LENGTH - 1] = 0;
    pkt.mob_name[NAME_LENGTH - 2] = 0;
    let raw_name = cstr_bytes(&pkt.mob_name);
    let is_reply = raw_name == b"r"
        || raw_name == b"\xc3\xb1\xc2\xba"
        || raw_name == b"\xc2\xa6\xc3\xb5"
        || ctx.sess.world.lang.get_raw(NN_REPLY).is_some_and(|r| raw_name == r);
    if is_reply {
        if ctx.state.last_chat[conn][0] == 0 {
            send_whisper_lang(ctx, sink, conn, NN_NO_ONE_TO_REPLY);
            return;
        }
        pkt.mob_name = ctx.state.last_chat[conn];
        pkt.mob_name[NAME_LENGTH - 1] = 0;
        pkt.mob_name[NAME_LENGTH - 2] = 0;
    }

    let target = whisper_get_user_by_name(ctx, &mut pkt.mob_name);
    if target == 0 || ctx.sess.world.users[target].mode != USER_PLAY {
        send_whisper_lang(ctx, sink, conn, NN_NOT_CONNECTED);
        return;
    }
    if ctx.sess.session.ext[target].whisper != 0 && ctx.sess.world.mobs[conn].mob.current_score.level < 1000 {
        send_whisper_lang(ctx, sink, conn, NN_DENY_WHISPER);
        return;
    }
    pkt.id = target as i16;
    ctx.state.last_chat[conn] = pkt.mob_name;

    if pkt.text[0] == 0 {
        ctx.sess.world.lang.format_into(
            NN_CHECK_USER_INFO,
            &[
                LangArg::Int(i32::from(ctx.sess.world.mobs[target].extra.citizen)),
                LangArg::Int(ctx.sess.world.mobs[target].extra.fame),
            ],
            &mut ctx.state.fmt_buf,
        );
        let tname = ctx.sess.world.mobs[target].mob.mob_name;
        let tg = ctx.sess.world.mobs[target].mob.guild;
        let mut msg = [0u8; 256];
        let mut mp = 0usize;
        push_b(&mut msg, &mut mp, cstr_bytes(&tname));
        push_b(&mut msg, &mut mp, b" ");
        push_b(&mut msg, &mut mp, &ctx.state.fmt_buf);
        if tg != 0 {
            let gname = guild_name_bytes(
                ctx.sess.world.guild_names,
                ctx.sess.world.state.server_group,
                i32::from(tg),
            );
            push_b(&mut msg, &mut mp, b" [");
            push_b(&mut msg, &mut mp, cstr_bytes(&gname));
            push_b(&mut msg, &mut mp, b"]");
        }
        ctx.sess
            .world
            .with_dispatch(|w| send_client_message(w, sink, conn, &msg[..mp]));
        let snd = ctx.sess.world.mobs[target].snd;
        if snd[0] != 0 {
            let hdr = ctx.sess.world.lang.get_raw(NN_SND_MESSAGE).unwrap_or(b"");
            let mut sp = 0usize;
            let mut smsg = [0u8; 256];
            push_b(&mut smsg, &mut sp, hdr);
            push_b(&mut smsg, &mut sp, b" ");
            push_b(&mut smsg, &mut sp, cstr_bytes(&snd));
            ctx.sess
                .world
                .with_dispatch(|w| send_client_message(w, sink, conn, &smsg[..sp]));
        }
        return;
    }

    if pkt.text[0] == b'-' || pkt.text[0] == b'=' {
        pkt.text[0] = b' ';
    }
    pkt.color = 0;
    let sender_name = ctx.sess.world.mobs[conn].mob.mob_name;
    pkt.mob_name = sender_name;
    ctx.state.last_chat[target] = sender_name;

    let encoded = pkt.encode(ctx.sess.world.state.current_time);
    let _ = sink.send_message(target, &encoded, false);

    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    let mut lp = 0usize;
    let lbuf = &mut *ctx.state.log_buf;
    push_b(lbuf, &mut lp, b"chat_sms,");
    push_b(lbuf, &mut lp, cstr_bytes(&sender_name));
    push_b(lbuf, &mut lp, b" ");
    push_b(lbuf, &mut lp, cstr_bytes(&pkt.mob_name));
    push_b(lbuf, &mut lp, b" : ");
    push_b(lbuf, &mut lp, cstr_bytes(&pkt.text));
    emit_whisper_log(lbuf, lp, &acc, ip, true, sink);
}

/// Processes whisper/command/channel-chat packets (`_MSG_MessageWhisper.cpp`).
#[inline(never)]
pub fn exec_msg_message_whisper(
    ctx: &mut WhisperContext<'_, '_, '_>,
    sink: &mut dyn WhisperSink,
    conn: usize,
    raw: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(pkt) = MsgMessageWhisperWire::decode(raw) else {
        return;
    };
    if ctx.sess.world.users[conn].mode != USER_PLAY {
        return;
    }
    if handle_player_cmd(ctx, sink, conn, &pkt)
        || handle_guild_cmd(ctx, sink, conn, &pkt)
        || handle_summon_cmd(ctx, sink, conn, &pkt)
    {
        return;
    }
    if ctx.state.mute_chat.get(conn).copied().unwrap_or(0) == 1 {
        send_whisper_lang(ctx, sink, conn, NN_NO_SPEAK);
        return;
    }
    if pkt.mob_name[0] == 0 {
        match pkt.text[0] {
            b'-' => handle_guild_chat(ctx, sink, conn, pkt),
            b'=' => handle_party_chat(ctx, sink, conn, pkt),
            b'@' => handle_global_channel(ctx, sink, conn, pkt, pkt.text[1] == b'@'),
            _ => {}
        }
    } else {
        handle_pm_or_lookup(ctx, sink, conn, pkt);
    }
}
