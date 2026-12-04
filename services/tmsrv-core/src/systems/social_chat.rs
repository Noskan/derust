//! Area chat and `/guildtax` / chat toggle command handler (`handlers/social/_MSG_MessageChat.cpp`).

use crate::dispatch::broadcast::send_guild_list;
use crate::dispatch::unicast::{send_client_message, send_client_signal_parm, send_score};
use crate::loaders::language::LangArg;
use crate::loaders::{next_ws_token, parse_c_int_bytes};
use crate::packets::send_packets::encode_message_chat;
use crate::packets::social_wire::{CHAT_LENGTH, MSG_GUILD_DISABLE_OPCODE, MSG_MESSAGE_CHAT_OPCODE, MsgMessageChatWire};
use crate::systems::item_handlers_state::push_b;
use crate::systems::social_state::{
    DD_SET_GUILD_TAX, NN_GUILD_TAX_0_TO_30, NN_NO_SPEAK, NN_ONLY_ONCE_PER_DAY, SocialContext, SocialHandlerSink,
    emit_social_log, send_social_lang, social_multicast_pos, sync_broadcast_slot,
};
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::{ESCENE_FIELD, MAX_GUILDZONE, MAX_USER, USER_PLAY};

#[inline]
fn send_msg_bytes(ctx: &mut SocialContext<'_, '_, '_>, sink: &mut dyn SocialHandlerSink, conn: usize, msg: &[u8]) {
    ctx.sess
        .world
        .with_dispatch(|w| send_client_message(w, sink, conn, msg));
}

#[inline]
fn handle_guildtax(
    ctx: &mut SocialContext<'_, '_, '_>,
    sink: &mut dyn SocialHandlerSink,
    conn: usize,
    sz_arg: &[u8],
    raw_text: &[u8],
) {
    if ctx.sess.world.mobs[conn].mob.guild_level != 9 {
        return;
    }
    let guild = i32::from(ctx.sess.world.mobs[conn].mob.guild);
    let zone_opt = if ctx.sess.world.use_soa
        && let Some(soa) = ctx.social_soa.as_deref()
    {
        soa.find_zone_by_owner(guild)
    } else {
        (0..MAX_GUILDZONE).find(|&i| ctx.sess.world.state.guild_zones[i].charge_guild == guild)
    };
    let Some(i) = zone_opt else {
        return;
    };
    let tax = parse_c_int_bytes(sz_arg);
    if !(0..=30).contains(&tax) || (sz_arg.first().copied() != Some(b'0') && tax == 0) {
        send_social_lang(ctx, sink, conn, NN_GUILD_TAX_0_TO_30);
        return;
    }
    if ctx.sess.world.state.tax_changed[i] == 1 {
        send_social_lang(ctx, sink, conn, NN_ONLY_ONCE_PER_DAY);
        return;
    }
    ctx.sess.world.state.guild_zones[i].tax = tax;
    ctx.sess.world.state.tax_changed[i] = 1;

    let msg = ctx
        .sess
        .world
        .lang
        .format(DD_SET_GUILD_TAX, &[LangArg::Int(tax), LangArg::Int(0)]);
    send_msg_bytes(ctx, sink, conn, &msg);
    sink.on_write_guild();

    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    let mut pos = 0usize;
    let buf = &mut *ctx.state.log_buf;
    push_b(buf, &mut pos, b"sys,");
    push_b(buf, &mut pos, cstr_bytes(raw_text));
    emit_social_log(buf, pos, &acc, ip, false, sink);
}

/// Processes area chat & chat-toggle/guild-tax commands (`_MSG_MessageChat.cpp`).
#[inline(never)]
pub fn exec_msg_message_chat(
    ctx: &mut SocialContext<'_, '_, '_>,
    sink: &mut dyn SocialHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(mut pkt) = MsgMessageChatWire::decode(raw) else {
        return;
    };
    if ctx.sess.world.users[conn].mode != USER_PLAY {
        return;
    }
    let str_slice = cstr_bytes(&pkt.text);
    let (sz_cmd, rest) = next_ws_token(str_slice);
    let (sz_arg, _) = next_ws_token(rest);

    match sz_cmd {
        b"guildon" => {
            if ctx.sess.world.mobs[conn].guild_disable == 1 {
                ctx.sess.world.mobs[conn].guild_disable = 0;
                ctx.sess.world.with_dispatch(|w| {
                    send_score(w, sink, conn);
                    send_client_signal_parm(w, sink, conn, ESCENE_FIELD, MSG_GUILD_DISABLE_OPCODE, 0);
                });
            }
            return;
        }
        b"guildoff" => {
            if ctx.sess.world.mobs[conn].guild_disable == 0 {
                ctx.sess.world.mobs[conn].guild_disable = 1;
                ctx.sess.world.with_dispatch(|w| {
                    send_score(w, sink, conn);
                    send_client_signal_parm(w, sink, conn, ESCENE_FIELD, MSG_GUILD_DISABLE_OPCODE, 1);
                });
            }
            return;
        }
        b"guildtax" => {
            handle_guildtax(ctx, sink, conn, sz_arg, &pkt.text);
            return;
        }
        b"guild" => {
            ctx.sess.world.with_dispatch(|w| send_guild_list(w, sink, conn));
            return;
        }
        b"whisper" => {
            let next = i32::from(ctx.sess.session.ext[conn].whisper == 0);
            ctx.sess.session.ext[conn].whisper = next;
            send_msg_bytes(
                ctx,
                sink,
                conn,
                if next != 0 { b"Whisper : Off" } else { b"Whisper : On" },
            );
            return;
        }
        b"partychat" => {
            let next = i32::from(ctx.sess.world.users[conn].party_chat == 0);
            ctx.sess.world.users[conn].party_chat = next;
            sync_broadcast_slot(ctx, conn);
            send_msg_bytes(
                ctx,
                sink,
                conn,
                if next != 0 {
                    b"Party Chatting : Off"
                } else {
                    b"Party Chatting : On"
                },
            );
            return;
        }
        b"kingdomchat" => {
            let next = i32::from(ctx.sess.world.users[conn].king_chat == 0);
            ctx.sess.world.users[conn].king_chat = next;
            sync_broadcast_slot(ctx, conn);
            send_msg_bytes(
                ctx,
                sink,
                conn,
                if next != 0 {
                    b"Kingdom Chatting : Off"
                } else {
                    b"Kingdom Chatting : On"
                },
            );
            return;
        }
        b"guildchat" => {
            let next = i32::from(ctx.sess.session.ext[conn].guild_chat == 0);
            ctx.sess.session.ext[conn].guild_chat = next;
            send_msg_bytes(
                ctx,
                sink,
                conn,
                if next != 0 {
                    b"Guild Chatting : Off"
                } else {
                    b"Guild Chatting : On"
                },
            );
            return;
        }
        b"chatting" => {
            let next = i32::from(ctx.sess.session.ext[conn].chatting == 0);
            ctx.sess.session.ext[conn].chatting = next;
            send_msg_bytes(
                ctx,
                sink,
                conn,
                if next != 0 { b"Chatting : Off" } else { b"Chatting : On" },
            );
            return;
        }
        _ => {}
    }

    let br_state = ctx.sess.world.state.br_state;
    let br_item = ctx.sess.world.state.br_item;
    let (tx, ty) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    let in_br = ((2604..=2648).contains(&tx) && (1708..=1744).contains(&ty))
        || ((896..=1150).contains(&tx) && (1405..=1538).contains(&ty));
    if br_state != 0 && conn < MAX_USER && br_item > 0 && in_br {
        pkt.text[..6].copy_from_slice(b"??????");
    }
    pkt.text[CHAT_LENGTH - 1] = 0;
    pkt.text[CHAT_LENGTH - 2] = 0;

    if ctx.state.mute_chat.get(conn).copied().unwrap_or(0) == 1 {
        send_social_lang(ctx, sink, conn, NN_NO_SPEAK);
        return;
    }

    let ctime = ctx.sess.world.state.current_time;
    let mut out = encode_message_chat(MSG_MESSAGE_CHAT_OPCODE, conn as i16, ctime, cstr_bytes(&pkt.text));
    // Preserve any post-NUL bytes only if needed; here C++ double-NULs [CHAT_LENGTH-2..CHAT_LENGTH]
    // and passes original m->String after strncpy("??????", 6) which left tail bytes if string had >6 chars.
    out[12..12 + CHAT_LENGTH].copy_from_slice(&pkt.text);
    social_multicast_pos(ctx, sink, tx, ty, &mut out, conn);

    let mob_name = ctx.sess.world.mobs[conn].mob.mob_name;
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    let mut pos = 0usize;
    let buf = &mut *ctx.state.log_buf;
    push_b(buf, &mut pos, b"chat, ");
    push_b(buf, &mut pos, cstr_bytes(&mob_name));
    push_b(buf, &mut pos, b" : ");
    push_b(buf, &mut pos, cstr_bytes(&pkt.text));
    emit_social_log(buf, pos, &acc, ip, true, sink);
}
