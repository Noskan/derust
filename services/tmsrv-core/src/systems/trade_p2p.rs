//! Safe Rust port of `_MSG_Trade` with bit-accurate 156B wire frame state and checked gold/slot transfer.

use crate::dispatch::DispatchSink;
use crate::dispatch::unicast::send_hp_mode;
use crate::items::ability::get_item_ability;
use crate::packets::trade_wire::{MSG_TRADE_SIZE, MsgTradeWire};
use crate::systems::session_core::add_crack_error;
use crate::systems::trade_p2p_commit::commit_trade_confirm;
use crate::systems::trade_state::{
    EF_NOTRADE, NN_ALREADY_TRADING, NN_CANT_MOVE_ITEM, NN_CANT_TRADE_PKMODE, NN_DENY_WHISPER,
    NN_ONLY_WITH_GUILD_MASTER, NN_WRONG_TRADE_PACKET1, TRADE_MAX_CARRY_USABLE, TradeContext, TradeHandlerSink,
    UserTradeState, emit_trade_log, remove_trade_full, send_lang_msg,
};
use crate::tables::{MAX_TRADE, MAX_USER, USER_PLAY};

#[inline]
const fn is_guild_only_trade_item(idx: i16) -> bool {
    idx == 508 || idx == 522 || (idx >= 526 && idx <= 537) || idx == 446
}

fn validate_trade_items(
    ctx: &mut TradeContext<'_, '_, '_>,
    sink: &mut dyn TradeHandlerSink,
    conn: usize,
    opp: usize,
    pkt: &MsgTradeWire,
) -> Option<()> {
    for i in 0..MAX_TRADE {
        if pkt.items[i].index != 0 {
            let cp = pkt.carry_pos[i];
            if cp < 0 || usize::from(cp as u8) >= TRADE_MAX_CARRY_USABLE {
                return None;
            }
            if ctx.sess.world.mobs[conn].mob.carry[usize::from(cp as u8)] != pkt.items[i] {
                let acc = ctx.sess.world.users[conn].account_name;
                let ip = ctx.sess.world.users[conn].ip;
                emit_trade_log(b"err,msg_trade - item remove or changed.", &acc, ip, false, sink);
                remove_trade_full(ctx, sink, conn);
                remove_trade_full(ctx, sink, opp);
                return None;
            }
        }
        if ctx.state.user_trades[opp].item_index(i) != 0 {
            let opp_item = ctx.state.user_trades[opp].item(i);
            let ocp = ctx.state.user_trades[opp].carry_pos(i);
            if ocp < 0 || usize::from(ocp as u8) >= TRADE_MAX_CARRY_USABLE {
                return None;
            }
            if ctx.sess.world.mobs[opp].mob.carry[usize::from(ocp as u8)] != opp_item {
                let acc = ctx.sess.world.users[conn].account_name;
                let ip = ctx.sess.world.users[conn].ip;
                emit_trade_log(b"err,msg_trade - item remove or changed.", &acc, ip, false, sink);
                remove_trade_full(ctx, sink, conn);
                remove_trade_full(ctx, sink, opp);
                return None;
            }
        }
    }
    let last_opp = ctx.sess.session.ext[conn].trade_opponent_id as usize;
    if last_opp == opp {
        for i in 0..MAX_TRADE {
            let mut changed =
                ctx.state.user_trades[conn].item_index(i) != 0 && ctx.state.user_trades[conn].item(i) != pkt.items[i];
            if ctx.state.user_trades[conn].trade_money() != 0
                && pkt.trade_money != ctx.state.user_trades[conn].trade_money()
            {
                changed = true;
            }
            if changed {
                let acc = ctx.sess.world.users[conn].account_name;
                let ip = ctx.sess.world.users[conn].ip;
                emit_trade_log(b"err,msg_trade - item remove or changed.", &acc, ip, false, sink);
                remove_trade_full(ctx, sink, conn);
                remove_trade_full(ctx, sink, opp);
                return None;
            }
        }
    } else if last_opp != 0 {
        send_lang_msg(ctx, sink, conn, NN_ALREADY_TRADING);
        remove_trade_full(ctx, sink, conn);
        return None;
    }

    if ctx.sess.world.users[conn].pk_mode != 0 || ctx.sess.world.users[opp].pk_mode != 0 {
        send_lang_msg(ctx, sink, conn, NN_CANT_TRADE_PKMODE);
        send_lang_msg(ctx, sink, opp, NN_CANT_TRADE_PKMODE);
        remove_trade_full(ctx, sink, conn);
        remove_trade_full(ctx, sink, opp);
        return None;
    }
    if ctx.sess.session.ext[conn].whisper != 0 || ctx.sess.session.ext[opp].whisper != 0 {
        send_lang_msg(ctx, sink, conn, NN_DENY_WHISPER);
        send_lang_msg(ctx, sink, opp, NN_DENY_WHISPER);
        remove_trade_full(ctx, sink, conn);
        remove_trade_full(ctx, sink, opp);
        return None;
    }

    let (mg, mgl) = (
        ctx.sess.world.mobs[conn].mob.guild,
        ctx.sess.world.mobs[conn].mob.guild_level,
    );
    let (og, ogl) = (
        ctx.sess.world.mobs[opp].mob.guild,
        ctx.sess.world.mobs[opp].mob.guild_level,
    );
    for it in pkt.items {
        if it.index == 747 || it.index == 3993 || it.index == 3994 {
            send_lang_msg(ctx, sink, conn, NN_ONLY_WITH_GUILD_MASTER);
            send_lang_msg(ctx, sink, opp, NN_ONLY_WITH_GUILD_MASTER);
            remove_trade_full(ctx, sink, conn);
            if ctx.sess.session.ext[opp].trade_opponent_id as usize == conn {
                remove_trade_full(ctx, sink, opp);
            }
            return None;
        }
        if is_guild_only_trade_item(it.index) {
            let ig = it.guild_id();
            if (ig != mg || mgl == 0) && (ig != og || ogl == 0) {
                send_lang_msg(ctx, sink, conn, NN_ONLY_WITH_GUILD_MASTER);
                send_lang_msg(ctx, sink, opp, NN_ONLY_WITH_GUILD_MASTER);
                remove_trade_full(ctx, sink, conn);
                if ctx.sess.session.ext[opp].trade_opponent_id as usize == conn {
                    remove_trade_full(ctx, sink, opp);
                }
                return None;
            }
        }
        if it.index != 0 && get_item_ability(&it, EF_NOTRADE, ctx.sess.world.item_list) != 0 {
            send_lang_msg(ctx, sink, conn, NN_CANT_MOVE_ITEM);
            send_lang_msg(ctx, sink, opp, NN_CANT_MOVE_ITEM);
            remove_trade_full(ctx, sink, conn);
            if ctx.sess.session.ext[opp].trade_opponent_id as usize == conn {
                remove_trade_full(ctx, sink, opp);
            }
            return None;
        }
    }
    Some(())
}

#[inline]
fn store_trade_offer(ctx: &mut TradeContext<'_, '_, '_>, conn: usize, opp: u16, frame: &[u8; MSG_TRADE_SIZE]) {
    ctx.state.user_trades[conn].raw.copy_from_slice(frame);
    let ext = &mut ctx.sess.session.ext[conn];
    ext.trade_opponent_id = i32::from(opp);
    for i in 0..MAX_TRADE {
        ext.trade_carry_pos[i] = frame[132 + i] as i8;
    }
}

/// Executes `_MSG_Trade` (`_MSG_Trade.cpp`).
pub fn exec_msg_trade(ctx: &mut TradeContext<'_, '_, '_>, sink: &mut dyn TradeHandlerSink, conn: usize, raw: &[u8]) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(pkt) = MsgTradeWire::decode(raw) else {
        return;
    };
    if ctx.sess.world.mobs[conn].mob.current_score.hp == 0 || ctx.sess.world.users[conn].mode != USER_PLAY {
        ctx.sess.world.with_dispatch(|w| send_hp_mode(w, sink, conn));
        let _ = add_crack_error(ctx.sess, sink, conn, 5, 18);
        remove_trade_full(ctx, sink, conn);
        return;
    }
    let opp = usize::from(pkt.opponent_id);
    if opp == 0 || opp >= MAX_USER || opp >= ctx.sess.world.users.len() {
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        emit_trade_log(b"err,msg_trade - target out of bound.", &acc, ip, false, sink);
        send_lang_msg(ctx, sink, conn, NN_WRONG_TRADE_PACKET1);
        remove_trade_full(ctx, sink, conn);
        return;
    }
    if ctx.sess.world.users[opp].mode != USER_PLAY {
        remove_trade_full(ctx, sink, opp);
        remove_trade_full(ctx, sink, conn);
        return;
    }
    if pkt.trade_money < 0 || pkt.trade_money > ctx.sess.world.mobs[conn].mob.coin {
        remove_trade_full(ctx, sink, conn);
        remove_trade_full(ctx, sink, opp);
        return;
    }
    if validate_trade_items(ctx, sink, conn, opp, &pkt).is_none() {
        return;
    }

    let mut frame = [0u8; MSG_TRADE_SIZE];
    frame.copy_from_slice(&raw[..MSG_TRADE_SIZE]);
    let opp_partner = ctx.sess.session.ext[opp].trade_opponent_id as usize;
    if opp_partner != 0 {
        if opp_partner != conn {
            send_lang_msg(ctx, sink, conn, NN_ALREADY_TRADING);
            remove_trade_full(ctx, sink, conn);
            return;
        }
        for i in 0..MAX_TRADE {
            let ipos = pkt.carry_pos[i];
            let ioff = 12 + i * dbsrv_core::protocol::ITEM_SIZE;
            if ipos == -1 {
                frame[ioff..ioff + dbsrv_core::protocol::ITEM_SIZE].fill(0);
            } else {
                if !(-1..TRADE_MAX_CARRY_USABLE as i8).contains(&ipos) {
                    send_lang_msg(ctx, sink, conn, NN_WRONG_TRADE_PACKET1);
                    remove_trade_full(ctx, sink, conn);
                    break;
                }
                if (0..MAX_TRADE).any(|j| j != i && ipos == pkt.carry_pos[j]) {
                    send_lang_msg(ctx, sink, conn, NN_WRONG_TRADE_PACKET1);
                    remove_trade_full(ctx, sink, conn);
                    return;
                }
                let src = ctx.sess.world.mobs[conn].mob.carry[usize::from(ipos as u8)];
                dbsrv_core::protocol::account_codec::encode_item(
                    &src,
                    &mut frame[ioff..ioff + dbsrv_core::protocol::ITEM_SIZE],
                );
            }
        }
        if pkt.my_check == 1 {
            commit_trade_confirm(ctx, sink, conn, opp, &pkt, &frame);
            return;
        }
        store_trade_offer(ctx, conn, opp as u16, &frame);
        ctx.state.user_trades[conn].set_my_check(0);
        ctx.state.user_trades[opp].set_my_check(0);
        let fwd = UserTradeState::forward_frame(&frame, opp as i16, conn as u16);
        let _ = DispatchSink::send_message(sink, opp, &fwd, false);
    } else {
        store_trade_offer(ctx, conn, opp as u16, &frame);
        ctx.state.user_trades[conn].set_my_check(0);
        ctx.state.user_trades[conn].set_trade_money(0);
        let fwd = UserTradeState::forward_frame(&frame, opp as i16, conn as u16);
        let _ = DispatchSink::send_message(sink, opp, &fwd, false);
        ctx.state.user_trades[opp].set_my_check(0);
        ctx.state.user_trades[opp].set_trade_money(0);
    }
}
