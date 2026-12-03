//! Summon & relocate slash commands (`_MSG_MessageWhisper.cpp` part 2b).

use crate::packets::whisper_wire::MsgMessageWhisperWire;
use crate::systems::item_handlers_state::{push_b, push_i};
use crate::systems::whisper_state::{
    NN_CANT_USE_KILLED, NN_CANT_USE_THAT_HERE, NN_CANT_USE_TO_KILLED, NN_CANT_USE_TO_YOURSELF,
    NN_DIDNT_LEARN_SUMMON_SKILL, NN_NOT_CONNECTED, NN_ONLY_GUILD_MASTER_CAN_SUMMON, NN_ONLY_TO_PARTY_OR_GUILD,
    NN_ONLYTRADE, NN_RELOCATE, NN_SUMMON, NN_SUMMON_GUILD, NN_TOO_HIGH_LEVEL, SN_S_RELOCATE_TO_YOU, SN_SUMMONED_BY_S,
    WhisperContext, WhisperSink, emit_whisper_log, send_whisper_lang, send_whisper_str_lang, whisper_get_user_by_name,
};
use crate::systems::world_area::summon_guild2;
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::{NAME_LENGTH, USER_PLAY};
use crate::world::{get_sub_guild, get_village};

#[inline]
fn handle_summon_or_relo(
    ctx: &mut WhisperContext<'_, '_, '_>,
    sink: &mut dyn WhisperSink,
    conn: usize,
    text: &[u8],
    is_relo: bool,
) {
    let admin = ctx.sess.world.mobs[conn].mob.current_score.level >= 1000;
    if ctx.sess.world.mobs[conn].mob.current_score.hp <= 0 {
        send_whisper_lang(ctx, sink, conn, NN_CANT_USE_KILLED);
        return;
    }
    if is_relo && ctx.sess.world.users[conn].only_trade != 0 {
        send_whisper_lang(ctx, sink, conn, NN_ONLYTRADE);
        return;
    }
    if text.first().copied().unwrap_or(0) == 0 {
        return;
    }
    let mut name = [0u8; NAME_LENGTH];
    let kn = cstr_bytes(&text[..text.len().min(NAME_LENGTH - 2)]).len();
    name[..kn].copy_from_slice(&text[..kn]);
    let target = whisper_get_user_by_name(ctx, &mut name);
    if target == 0 {
        send_whisper_lang(ctx, sink, conn, NN_NOT_CONNECTED);
        return;
    }
    if !is_relo && target == conn {
        send_whisper_lang(ctx, sink, conn, NN_CANT_USE_TO_YOURSELF);
        return;
    }
    if ctx.sess.world.users[target].mode != USER_PLAY {
        send_whisper_lang(ctx, sink, conn, NN_NOT_CONNECTED);
        return;
    }
    let myguild = ctx.sess.world.mobs[conn].mob.guild;
    let targetguild = ctx.sess.world.mobs[target].mob.guild;
    let myleader = if ctx.sess.world.mobs[conn].leader <= 0 {
        conn as i32
    } else {
        ctx.sess.world.mobs[conn].leader
    };
    let tleader = if ctx.sess.world.mobs[target].leader <= 0 {
        target as i32
    } else {
        ctx.sess.world.mobs[target].leader
    };
    if !is_relo && ctx.sess.world.mobs[target].mob.current_score.hp <= 0 && !admin {
        send_whisper_lang(ctx, sink, conn, NN_CANT_USE_TO_KILLED);
        return;
    }
    if ((myguild == 0 && myleader == 0) || myleader != tleader || (myguild != targetguild && myleader == 0)) && !admin {
        send_whisper_lang(ctx, sink, conn, NN_ONLY_TO_PARTY_OR_GUILD);
        return;
    }
    if is_relo {
        let medal = ctx.sess.world.mobs[conn].mob.equip[12].index;
        let mut smode =
            i32::from(medal == 522 || medal == 509 || (529..=531).contains(&medal) || (535..=537).contains(&medal));
        if ctx.sess.world.mobs[conn].mob.class == 1 && (ctx.sess.world.mobs[conn].mob.learned_skill[0] & 0x40000) != 0 {
            smode = 2;
        }
        if smode == 0 && !admin {
            send_whisper_lang(ctx, sink, conn, NN_DIDNT_LEARN_SUMMON_SKILL);
            return;
        }
        let (tx, ty) = (
            ctx.sess.world.mobs[target].target_x,
            ctx.sess.world.mobs[target].target_y,
        );
        if (ctx.sess.attr.get_world(tx, ty) & 4) != 0 && !admin {
            send_whisper_lang(ctx, sink, conn, NN_CANT_USE_THAT_HERE);
            return;
        }
        let dif = i32::from(ctx.sess.world.mobs[conn].mob.current_score.level)
            + if smode == 1 {
                30
            } else if smode == 2 {
                i32::from(ctx.sess.world.mobs[conn].mob.current_score.special[3]) + 30
            } else {
                0
            };
        if i32::from(ctx.sess.world.mobs[target].mob.current_score.level) > dif && !admin {
            send_whisper_lang(ctx, sink, conn, NN_TOO_HIGH_LEVEL);
            return;
        }
        sink.on_do_teleport(conn, tx, ty);
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        let tname = ctx.sess.world.mobs[target].mob.mob_name;
        let cname = ctx.sess.world.mobs[conn].mob.mob_name;
        let mut lp = 0usize;
        let lbuf = &mut *ctx.state.log_buf;
        push_b(lbuf, &mut lp, b"etc,relo ");
        push_b(lbuf, &mut lp, cstr_bytes(&tname));
        push_b(lbuf, &mut lp, b" X:");
        push_i(lbuf, &mut lp, tx);
        push_b(lbuf, &mut lp, b" Y:");
        push_i(lbuf, &mut lp, ty);
        emit_whisper_log(lbuf, lp, &acc, ip, false, sink);
        if !admin {
            send_whisper_str_lang(ctx, sink, target, SN_S_RELOCATE_TO_YOU, cstr_bytes(&cname));
        }
    } else {
        if (ctx.sess.world.mobs[conn].mob.class != 1 || (ctx.sess.world.mobs[conn].mob.learned_skill[0] & 0x40000) == 0)
            && !admin
        {
            send_whisper_lang(ctx, sink, conn, NN_DIDNT_LEARN_SUMMON_SKILL);
            return;
        }
        let (cx, cy) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
        if (ctx.sess.attr.get_world(cx, cy) & 4) != 0 && !admin {
            send_whisper_lang(ctx, sink, conn, NN_CANT_USE_THAT_HERE);
            return;
        }
        let dif = i32::from(ctx.sess.world.mobs[conn].mob.current_score.level)
            + i32::from(ctx.sess.world.mobs[conn].mob.current_score.special[3])
            + 30;
        if i32::from(ctx.sess.world.mobs[target].mob.current_score.level) > dif && !admin {
            send_whisper_lang(ctx, sink, conn, NN_TOO_HIGH_LEVEL);
            return;
        }
        if ctx.sess.world.users[target].only_trade != 0 {
            send_whisper_lang(ctx, sink, conn, NN_ONLYTRADE);
            return;
        }
        let (tx, ty) = (
            ctx.sess.world.mobs[target].target_x,
            ctx.sess.world.mobs[target].target_y,
        );
        if (tx & 0xFF00) != 0 || (ty & 0xFF00) != 0 {
            sink.on_do_summon(target, cx, cy);
            let cname = ctx.sess.world.mobs[conn].mob.mob_name;
            send_whisper_str_lang(ctx, sink, target, SN_SUMMONED_BY_S, cstr_bytes(&cname));
            let acc = ctx.sess.world.users[conn].account_name;
            let ip = ctx.sess.world.users[conn].ip;
            let tname = ctx.sess.world.mobs[target].mob.mob_name;
            let mut lp = 0usize;
            let lbuf = &mut *ctx.state.log_buf;
            push_b(lbuf, &mut lp, b"etc,summon ");
            push_b(lbuf, &mut lp, cstr_bytes(&tname));
            push_b(lbuf, &mut lp, b" X:");
            push_i(lbuf, &mut lp, tx);
            push_b(lbuf, &mut lp, b" Y:");
            push_i(lbuf, &mut lp, ty);
            emit_whisper_log(lbuf, lp, &acc, ip, false, sink);
        } else {
            send_whisper_lang(ctx, sink, conn, NN_CANT_USE_THAT_HERE);
        }
    }
}

/// Dispatches `/summonguild`, `/summon`, and `/relo` commands; returns `true` if handled.
#[inline(never)]
pub(crate) fn handle_summon_cmd(
    ctx: &mut WhisperContext<'_, '_, '_>,
    sink: &mut dyn WhisperSink,
    conn: usize,
    pkt: &MsgMessageWhisperWire,
) -> bool {
    let cmd = cstr_bytes(&pkt.mob_name);
    if cmd == b"summonguild" || ctx.sess.world.lang.get_raw(NN_SUMMON_GUILD).is_some_and(|s| cmd == s) {
        let us_guild = i32::from(ctx.sess.world.mobs[conn].mob.guild);
        let gl = i32::from(ctx.sess.world.mobs[conn].mob.guild_level);
        let (xx, yy) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
        if gl <= 0 {
            send_whisper_lang(ctx, sink, conn, NN_ONLY_GUILD_MASTER_CAN_SUMMON);
            return true;
        }
        let village = get_village(xx, yy);
        let mapatt = ctx.sess.attr.get_world(xx, yy);
        if !(0..5).contains(&village) {
            send_whisper_lang(ctx, sink, conn, NN_CANT_USE_THAT_HERE);
            return true;
        }
        if (mapatt & 0x44) != 0 {
            send_whisper_lang(ctx, sink, conn, NN_CANT_USE_THAT_HERE);
        } else {
            summon_guild2(ctx.sess.world, sink, us_guild, xx, yy, 350, get_sub_guild(gl));
        }
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        let mut lp = 0usize;
        let lbuf = &mut *ctx.state.log_buf;
        push_b(lbuf, &mut lp, b"etc,summonguild guild:");
        push_i(lbuf, &mut lp, us_guild);
        push_b(lbuf, &mut lp, b" X:");
        push_i(lbuf, &mut lp, xx);
        push_b(lbuf, &mut lp, b" Y:");
        push_i(lbuf, &mut lp, yy);
        emit_whisper_log(lbuf, lp, &acc, ip, false, sink);
        true
    } else if cmd == b"summon" || ctx.sess.world.lang.get_raw(NN_SUMMON).is_some_and(|s| cmd == s) {
        handle_summon_or_relo(ctx, sink, conn, &pkt.text, false);
        true
    } else if cmd == b"relo" || ctx.sess.world.lang.get_raw(NN_RELOCATE).is_some_and(|s| cmd == s) {
        handle_summon_or_relo(ctx, sink, conn, &pkt.text, true);
        true
    } else {
        false
    }
}
