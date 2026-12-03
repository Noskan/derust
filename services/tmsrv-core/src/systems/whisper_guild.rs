//! Guild lifecycle slash commands (`_MSG_MessageWhisper.cpp` part 2a).

use crate::loaders::next_ws_token;
use crate::packets::builders::build_create_mob;
use crate::packets::send_packets::encode_guild_info;
use crate::packets::social_wire::MsgStandardParm2Wire;
use crate::packets::whisper_wire::{
    MSG_GUILD_ALLY_OPCODE, MSG_GUILD_INFO_OPCODE, MSG_WAR_OPCODE, MsgMessageWhisperWire,
};
use crate::systems::item_handlers_state::{push_b, push_i};
use crate::systems::whisper_state::{
    DN_D_COST, DN_NO_TOWNSPEOPLE, NN_GUILDCREATECLAN, NN_HAVEN_GUILD_MEDAL, NN_NOT_CONNECTED, NN_ONLY_GUILD_MASTER_CAN,
    NN_ONLY_NAMED_GUILD, SN_CREATEGUILD, WhisperContext, WhisperSink, emit_whisper_log, send_whisper_int_lang,
    send_whisper_lang, send_whisper_str_lang, sync_whisper_slot, whisper_get_user_by_name, whisper_multicast_pos,
};
use crate::systems::world_event_state::{cstr_bytes, guild_name_bytes};
use crate::systems::world_social::do_deprivate;
use crate::tables::{GUILDNAME_LENGTH, MAX_GUILD, MAX_SERVERGROUP, MSG_CREATE_MOB_OPCODE, NAME_LENGTH, USER_PLAY};

#[inline]
fn handle_create(ctx: &mut WhisperContext<'_, '_, '_>, sink: &mut dyn WhisperSink, conn: usize, text: &[u8]) {
    if text.first().copied().unwrap_or(0) == 0 {
        return;
    }
    if ctx.sess.world.mobs[conn].mob.coin < 100_000_000 {
        send_whisper_int_lang(ctx, sink, conn, DN_D_COST, 100_000_000);
        return;
    }
    if ctx.sess.world.mobs[conn].mob.guild != 0 {
        return;
    }
    let clan = ctx.sess.world.mobs[conn].mob.clan;
    if clan != 7 && clan != 8 {
        send_whisper_lang(ctx, sink, conn, NN_GUILDCREATECLAN);
        return;
    }
    if ctx.state.guild_counter >= 4096 {
        return;
    }
    if ctx.sess.world.mobs[conn].extra.citizen == 0 {
        send_whisper_lang(ctx, sink, conn, DN_NO_TOWNSPEOPLE);
        return;
    }
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    let srv_idx = ctx.sess.world.state.server_index;
    if srv_idx == -1 {
        let msg = b"err,Buy Guild item, but, Server index undefined";
        emit_whisper_log(msg, msg.len(), &acc, ip, false, sink);
        return;
    }
    let gc = ctx.state.guild_counter;
    if gc == 0 {
        let msg = b"err,Buy Guild item, but, Guild counter zero";
        emit_whisper_log(msg, msg.len(), &acc, ip, false, sink);
        return;
    }
    let us_guild = (srv_idx * MAX_GUILD as i32 + gc) as u16;
    ctx.sess.world.mobs[conn].mob.guild = us_guild;
    ctx.sess.world.mobs[conn].mob.guild_level = 9;
    ctx.sess.world.mobs[conn].mob.coin -= 100_000_000;
    ctx.sess
        .world
        .with_dispatch(|w| crate::dispatch::unicast::send_etc(w, sink, conn));

    let mut sz_name = [0u8; GUILDNAME_LENGTH];
    let n = text
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(text.len())
        .min(GUILDNAME_LENGTH - 1);
    sz_name[..n].copy_from_slice(&text[..n]);
    let grp = ctx.sess.world.state.server_group;
    if !sink.on_append_guild_file(grp, srv_idx, gc, &sz_name[..n]) {
        let msg = b"err,Buy Guild item, but, no open file undefined";
        emit_whisper_log(msg, msg.len(), &acc, ip, false, sink);
        return;
    }

    let gi = usize::from(us_guild);
    ctx.sess.world.guild_info[gi].clan = clan;
    ctx.sess.world.guild_info[gi].fame = 0;
    ctx.sess.world.guild_info[gi].citizen = ctx.sess.world.mobs[conn].extra.citizen;
    let pkt = encode_guild_info(
        MSG_GUILD_INFO_OPCODE,
        conn as i16,
        ctx.sess.world.state.current_time,
        i32::from(us_guild),
        &ctx.sess.world.guild_info[gi],
    );
    sink.on_db_send_packet(&pkt);

    let g_count = gc + (srv_idx << 12);
    let mut lp = 0usize;
    let lbuf = &mut *ctx.state.log_buf;
    push_b(lbuf, &mut lp, b"sys,guild medal value:");
    push_i(lbuf, &mut lp, g_count);
    push_b(lbuf, &mut lp, b" count:");
    push_i(lbuf, &mut lp, gc);
    emit_whisper_log(lbuf, lp, &acc, ip, false, sink);

    ctx.state.guild_counter += 1;
    sink.on_write_guild();
    sink.on_initialize_guild_names(ctx.sess.world.guild_names);
    sync_whisper_slot(ctx, conn);
    send_whisper_str_lang(ctx, sink, conn, SN_CREATEGUILD, &sz_name[..n]);
}

#[inline]
fn handle_subcreate(ctx: &mut WhisperContext<'_, '_, '_>, sink: &mut dyn WhisperSink, conn: usize, text: &[u8]) {
    let guild = ctx.sess.world.mobs[conn].mob.guild;
    if guild == 0 {
        return;
    }
    let (sub_mob, rest) = next_ws_token(cstr_bytes(text));
    let (sub_name, _) = next_ws_token(rest);
    let mut sub_key = [0u8; NAME_LENGTH];
    let kn = sub_mob.len().min(NAME_LENGTH - 1);
    sub_key[..kn].copy_from_slice(&sub_mob[..kn]);
    let user = whisper_get_user_by_name(ctx, &mut sub_key);
    if user == conn {
        return;
    }
    if user == 0 {
        send_whisper_lang(ctx, sink, conn, NN_NOT_CONNECTED);
        return;
    }
    if ctx.sess.world.mobs[user].mob.guild != guild {
        return;
    }
    if ctx.sess.world.mobs[conn].mob.guild_level != 9 {
        send_whisper_lang(ctx, sink, conn, NN_ONLY_GUILD_MASTER_CAN);
        return;
    }
    if ctx.sess.world.mobs[user].mob.guild_level != 0 {
        send_whisper_lang(ctx, sink, conn, NN_HAVEN_GUILD_MEDAL);
        return;
    }
    let gi = usize::from(guild);
    let info = &mut ctx.sess.world.guild_info[gi];
    if info.sub1 != 0 && info.sub2 != 0 && info.sub3 != 0 {
        return;
    }
    if ctx.sess.world.mobs[conn].mob.coin < 100_000_000 {
        send_whisper_int_lang(ctx, sink, conn, DN_D_COST, 100_000_000);
        return;
    }
    ctx.sess.world.mobs[conn].mob.coin -= 100_000_000;
    if info.sub1 == 0 {
        ctx.sess.world.mobs[user].mob.guild_level = 6;
        info.sub1 = 1;
    } else if info.sub2 == 0 {
        ctx.sess.world.mobs[user].mob.guild_level = 7;
        info.sub2 = 1;
    } else {
        ctx.sess.world.mobs[user].mob.guild_level = 8;
        info.sub3 = 1;
    }
    sync_whisper_slot(ctx, user);

    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    let mut lp = 0usize;
    let lbuf = &mut *ctx.state.log_buf;
    push_b(lbuf, &mut lp, b"etc,subcreate ");
    push_b(lbuf, &mut lp, sub_name);
    push_b(lbuf, &mut lp, b" ");
    push_i(lbuf, &mut lp, i32::from(guild));
    push_b(lbuf, &mut lp, b" ");
    emit_whisper_log(lbuf, lp, &acc, ip, false, sink);

    let pkt = encode_guild_info(
        MSG_GUILD_INFO_OPCODE,
        conn as i16,
        ctx.sess.world.state.current_time,
        i32::from(guild),
        &ctx.sess.world.guild_info[gi],
    );
    sink.on_db_send_packet(&pkt);

    let (msg, _) = build_create_mob(
        ctx.sess.world.mobs,
        conn,
        ctx.sess.world.state.current_time,
        ctx.sess.world.state.br_state,
    );
    let mut raw = msg.encode(MSG_CREATE_MOB_OPCODE);
    let (tx, ty) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    whisper_multicast_pos(ctx, sink, tx, ty, &mut raw, 0);
}

#[inline]
fn handle_abandonar(ctx: &mut WhisperContext<'_, '_, '_>, sink: &mut dyn WhisperSink, conn: usize) {
    let guild = ctx.sess.world.mobs[conn].mob.guild;
    if guild == 0 {
        return;
    }
    let gl = i32::from(ctx.sess.world.mobs[conn].mob.guild_level);
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    let mut lp = 0usize;
    let lbuf = &mut *ctx.state.log_buf;
    push_b(lbuf, &mut lp, b"etc,abandonar ");
    push_i(lbuf, &mut lp, i32::from(guild));
    push_b(lbuf, &mut lp, b" ");
    push_i(lbuf, &mut lp, gl);
    emit_whisper_log(lbuf, lp, &acc, ip, false, sink);

    if (6..=8).contains(&gl) {
        let gi = usize::from(guild);
        let info = &mut ctx.sess.world.guild_info[gi];
        if info.sub1 != 0 {
            info.sub1 = 0;
        } else if info.sub2 != 0 {
            info.sub2 = 0;
        } else if info.sub3 != 0 {
            info.sub3 = 0;
        }
        let mname = ctx.sess.world.mobs[conn].mob.mob_name;
        let mut lp2 = 0usize;
        let lbuf2 = &mut *ctx.state.log_buf;
        push_b(lbuf2, &mut lp2, b"etc,subdelete ");
        push_b(lbuf2, &mut lp2, cstr_bytes(&mname));
        push_b(lbuf2, &mut lp2, b" ");
        push_i(lbuf2, &mut lp2, i32::from(guild));
        push_b(lbuf2, &mut lp2, b" ");
        emit_whisper_log(lbuf2, lp2, &acc, ip, false, sink);
        let pkt = encode_guild_info(
            MSG_GUILD_INFO_OPCODE,
            conn as i16,
            ctx.sess.world.state.current_time,
            i32::from(guild),
            &ctx.sess.world.guild_info[gi],
        );
        sink.on_db_send_packet(&pkt);
    }
    ctx.sess.world.mobs[conn].mob.guild = 0;
    ctx.sess.world.mobs[conn].mob.guild_level = 0;
    sync_whisper_slot(ctx, conn);

    let (msg, _) = build_create_mob(
        ctx.sess.world.mobs,
        conn,
        ctx.sess.world.state.current_time,
        ctx.sess.world.state.br_state,
    );
    let mut raw = msg.encode(MSG_CREATE_MOB_OPCODE);
    let (tx, ty) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    whisper_multicast_pos(ctx, sink, tx, ty, &mut raw, 0);
}

#[inline]
fn handle_handover(ctx: &mut WhisperContext<'_, '_, '_>, sink: &mut dyn WhisperSink, conn: usize, text: &[u8]) {
    let guild = ctx.sess.world.mobs[conn].mob.guild;
    if guild == 0 || ctx.sess.world.mobs[conn].mob.guild_level != 9 {
        return;
    }
    let mut name = [0u8; NAME_LENGTH];
    let kn = cstr_bytes(&text[..text.len().min(NAME_LENGTH - 2)]).len();
    name[..kn].copy_from_slice(&text[..kn]);
    let target = whisper_get_user_by_name(ctx, &mut name);
    if target == 0 || ctx.sess.world.users[target].mode != USER_PLAY {
        send_whisper_lang(ctx, sink, conn, NN_NOT_CONNECTED);
        return;
    }
    if ctx.sess.world.mobs[target].mob.guild != guild {
        return;
    }
    let grp = ctx.sess.world.state.server_group;
    let gname = guild_name_bytes(ctx.sess.world.guild_names, grp, i32::from(guild));
    let cname = ctx.sess.world.mobs[conn].mob.mob_name;
    let tname = ctx.sess.world.mobs[target].mob.mob_name;
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    let mut lp = 0usize;
    let lbuf = &mut *ctx.state.log_buf;
    push_b(lbuf, &mut lp, b"etc,handover guild:");
    push_i(lbuf, &mut lp, i32::from(guild));
    push_b(lbuf, &mut lp, b" guildname:");
    push_b(lbuf, &mut lp, cstr_bytes(&gname));
    push_b(lbuf, &mut lp, b"  Lider:");
    push_b(lbuf, &mut lp, cstr_bytes(&cname));
    push_b(lbuf, &mut lp, b" -> NovoLider:");
    push_b(lbuf, &mut lp, cstr_bytes(&tname));
    push_b(lbuf, &mut lp, b" ");
    emit_whisper_log(lbuf, lp, &acc, ip, false, sink);

    ctx.sess.world.mobs[target].mob.guild_level = 9;
    ctx.sess.world.mobs[conn].mob.guild_level = 0;
    sync_whisper_slot(ctx, conn);
    sync_whisper_slot(ctx, target);
    let ctime = ctx.sess.world.state.current_time;
    let br = ctx.sess.world.state.br_state;
    for slot in [conn, target] {
        let (msg, _) = build_create_mob(ctx.sess.world.mobs, slot, ctime, br);
        let mut raw = msg.encode(MSG_CREATE_MOB_OPCODE);
        let (tx, ty) = (ctx.sess.world.mobs[slot].target_x, ctx.sess.world.mobs[slot].target_y);
        whisper_multicast_pos(ctx, sink, tx, ty, &mut raw, 0);
    }
    let gi = usize::from(guild);
    ctx.sess.world.guild_info[gi].fame = 0;
    let pkt = encode_guild_info(
        MSG_GUILD_INFO_OPCODE,
        conn as i16,
        ctime,
        i32::from(guild),
        &ctx.sess.world.guild_info[gi],
    );
    sink.on_db_send_packet(&pkt);
}

#[inline]
fn handle_end_war_ally(ctx: &mut WhisperContext<'_, '_, '_>, sink: &mut dyn WhisperSink, conn: usize, opcode: i16) {
    let myguild = i32::from(ctx.sess.world.mobs[conn].mob.guild);
    if myguild <= 0
        || myguild >= 65_536
        || ctx.sess.world.mobs[conn].mob.guild_level == 0
        || ctx.sess.world.mobs[conn].mob.equip[15].index == 0
    {
        return;
    }
    let grp = ctx.sess.world.state.server_group;
    let srv = (myguild / MAX_GUILD as i32) & 15;
    let g_idx = myguild & MAX_GUILD as i32;
    let named = grp >= 0
        && grp < MAX_SERVERGROUP as i32
        && (0..16).contains(&srv)
        && g_idx >= 0
        && g_idx < MAX_GUILD as i32
        && ctx
            .sess
            .world
            .guild_names
            .has_server_guild_name(grp as usize, srv as usize, g_idx as usize);
    if !named {
        send_whisper_lang(ctx, sink, conn, NN_ONLY_NAMED_GUILD);
        return;
    }
    let pkt = MsgStandardParm2Wire::encode(opcode, conn as i16, ctx.sess.world.state.current_time, myguild, 0);
    sink.on_db_send_packet(&pkt);
}

/// Dispatches guild lifecycle slash commands; returns `true` if handled.
#[inline(never)]
pub(crate) fn handle_guild_cmd(
    ctx: &mut WhisperContext<'_, '_, '_>,
    sink: &mut dyn WhisperSink,
    conn: usize,
    pkt: &MsgMessageWhisperWire,
) -> bool {
    let cmd = cstr_bytes(&pkt.mob_name);
    match cmd {
        b"create" => handle_create(ctx, sink, conn, &pkt.text),
        b"subcreate" => handle_subcreate(ctx, sink, conn, &pkt.text),
        b"abandonar" => handle_abandonar(ctx, sink, conn),
        b"handover" => handle_handover(ctx, sink, conn, &pkt.text),
        b"fimguerra" => handle_end_war_ally(ctx, sink, conn, MSG_WAR_OPCODE),
        b"fimirma" => handle_end_war_ally(ctx, sink, conn, MSG_GUILD_ALLY_OPCODE),
        b"expulsar" => {
            if pkt.text[0] == 0 {
                return true;
            }
            let mut name = [0u8; NAME_LENGTH];
            let kn = cstr_bytes(&pkt.text[..pkt.text.len().min(NAME_LENGTH - 2)]).len();
            name[..kn].copy_from_slice(&pkt.text[..kn]);
            let target = whisper_get_user_by_name(ctx, &mut name);
            if target != 0 {
                do_deprivate(ctx.sess.world, sink, conn, target);
                sync_whisper_slot(ctx, target);
            } else {
                send_whisper_lang(ctx, sink, conn, NN_NOT_CONNECTED);
            }
        }
        _ => return false,
    }
    true
}
