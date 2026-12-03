//! Commit & audit logging helpers for `_MSG_Trade` (`trade_p2p.rs`).

use dbsrv_core::protocol::types::Item;

use crate::dispatch::DispatchSink;
use crate::dispatch::unicast::{send_carry, send_client_signal};
use crate::items::inventory::can_trade;
use crate::packets::trade_wire::{MSG_CNF_CHECK_OPCODE, MSG_TRADE_SIZE, MsgTradeWire};
use crate::systems::item_handlers_state::{push_b, push_i};
use crate::systems::session_core::add_item_handoff;
use crate::systems::session_lifecycle::save_user;
use crate::systems::trade_soa::TradeSlotSoA;
use crate::systems::trade_state::{
    NN_EACH_OF_YOU_HAVENT_SPACE, NN_HAVENT_MONEY_SO_MUCH, NN_OPPONENT_HAVE_NO_SPACE_TO, NN_OPPONENT_HAVENT_MONEY,
    NN_YOU_HAVE_NO_SPACE_TO_TRADE, SHARED_NN_CANT_GET_MORE_THAN_2G, TRADE_MAX_CARRY_USABLE, TradeContext,
    TradeHandlerSink, UserTradeState, emit_trade_log, format_code1_len, remove_trade_full, send_lang_msg,
};
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::{MAX_CARRY, MAX_TRADE};

fn log_trade_completion(
    ctx: &mut TradeContext<'_, '_, '_>,
    sink: &mut dyn TradeHandlerSink,
    conn: usize,
    opp: usize,
    my_items: &[Item; MAX_TRADE],
    opp_items: &[Item; MAX_TRADE],
) {
    let acc1 = ctx.sess.world.users[conn].account_name;
    let ip1 = ctx.sess.world.users[conn].ip;
    let acc2 = ctx.sess.world.users[opp].account_name;
    let ip2 = ctx.sess.world.users[opp].ip;
    let my_money = ctx.state.user_trades[conn].trade_money();
    let opp_money = ctx.state.user_trades[opp].trade_money();

    let mut pos = 0usize;
    push_b(&mut *ctx.state.log_buf, &mut pos, b"Troca entre ");
    push_b(&mut *ctx.state.log_buf, &mut pos, cstr_bytes(&acc2));
    push_b(&mut *ctx.state.log_buf, &mut pos, b" e ");
    push_b(&mut *ctx.state.log_buf, &mut pos, cstr_bytes(&acc1));
    push_b(&mut *ctx.state.log_buf, &mut pos, b" foi iniciada.");
    emit_trade_log(&ctx.state.log_buf[..pos], b"-system", 0, true, sink);

    for (peer_acc, who_acc, who_ip, money, items) in [
        (&acc2, &acc1, ip1, my_money, my_items),
        (&acc1, &acc2, ip2, opp_money, opp_items),
    ] {
        let mut p = 0usize;
        push_b(&mut *ctx.state.log_buf, &mut p, b"trade,conta:");
        push_b(&mut *ctx.state.log_buf, &mut p, cstr_bytes(peer_acc));
        push_b(&mut *ctx.state.log_buf, &mut p, b" coin:");
        push_i(&mut *ctx.state.log_buf, &mut p, money);
        push_b(&mut *ctx.state.log_buf, &mut p, b" ");
        for it in items {
            if it.index != 0 {
                let clen = format_code1_len(ctx, it);
                push_b(&mut *ctx.state.log_buf, &mut p, &ctx.state.code_buf1[..clen]);
            }
        }
        emit_trade_log(&ctx.state.log_buf[..p], who_acc, who_ip, true, sink);
    }

    pos = 0;
    push_b(&mut *ctx.state.log_buf, &mut pos, b"Troca entre ");
    push_b(&mut *ctx.state.log_buf, &mut pos, cstr_bytes(&acc2));
    push_b(&mut *ctx.state.log_buf, &mut pos, b" e ");
    push_b(&mut *ctx.state.log_buf, &mut pos, cstr_bytes(&acc1));
    push_b(&mut *ctx.state.log_buf, &mut pos, b" foi finalizada.");
    emit_trade_log(&ctx.state.log_buf[..pos], b"-system", 0, true, sink);
}

pub(crate) fn commit_trade_confirm(
    ctx: &mut TradeContext<'_, '_, '_>,
    sink: &mut dyn TradeHandlerSink,
    conn: usize,
    opp: usize,
    pkt: &MsgTradeWire,
    frame: &[u8; MSG_TRADE_SIZE],
) {
    {
        let ut = &mut ctx.state.user_trades[conn];
        ut.set_my_check(1);
        ut.raw[2] = pkt.key_word;
        ut.raw[3] = pkt.check_sum;
        ut.raw[8..12].copy_from_slice(&pkt.client_tick.to_le_bytes());
    }
    if ctx.state.user_trades[conn].raw != *frame {
        remove_trade_full(ctx, sink, conn);
        remove_trade_full(ctx, sink, opp);
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        emit_trade_log(
            b"err,msg_trade - Click check button but diffrent data",
            &acc,
            ip,
            false,
            sink,
        );
        return;
    }
    if ctx.state.user_trades[opp].my_check() == 0 {
        ctx.sess
            .world
            .with_dispatch(|w| send_client_signal(w, sink, conn, conn as i16, MSG_CNF_CHECK_OPCODE));
        let fwd = UserTradeState::forward_frame(frame, opp as i16, conn as u16);
        let _ = DispatchSink::send_message(sink, opp, &fwd, false);
        return;
    }
    let my_money = ctx.state.user_trades[conn].trade_money();
    let opp_money = ctx.state.user_trades[opp].trade_money();
    if !(0..=2_000_000_000).contains(&my_money) || !(0..=2_000_000_000).contains(&opp_money) {
        remove_trade_full(ctx, sink, conn);
        remove_trade_full(ctx, sink, opp);
        return;
    }
    let f_gold = (opp_money as u32)
        .wrapping_add(ctx.sess.world.mobs[conn].mob.coin as u32)
        .wrapping_sub(my_money as u32);
    if f_gold > 2_000_000_000 {
        send_lang_msg(ctx, sink, conn, SHARED_NN_CANT_GET_MORE_THAN_2G);
        remove_trade_full(ctx, sink, conn);
        remove_trade_full(ctx, sink, opp);
        return;
    }
    let opf_gold = (my_money as u32)
        .wrapping_add(ctx.sess.world.mobs[opp].mob.coin as u32)
        .wrapping_sub(opp_money as u32);
    if opf_gold > 2_000_000_000 {
        send_lang_msg(ctx, sink, conn, SHARED_NN_CANT_GET_MORE_THAN_2G);
        remove_trade_full(ctx, sink, conn);
        remove_trade_full(ctx, sink, opp);
        return;
    }
    if my_money > ctx.sess.world.mobs[conn].mob.coin {
        send_lang_msg(ctx, sink, conn, NN_HAVENT_MONEY_SO_MUCH);
        send_lang_msg(ctx, sink, opp, NN_OPPONENT_HAVENT_MONEY);
        return;
    }
    if opp_money > ctx.sess.world.mobs[opp].mob.coin {
        send_lang_msg(ctx, sink, opp, NN_HAVENT_MONEY_SO_MUCH);
        send_lang_msg(ctx, sink, conn, NN_OPPONENT_HAVENT_MONEY);
        return;
    }

    let mut my_dest = [Item::empty(); MAX_CARRY];
    let mut opp_dest = [Item::empty(); MAX_CARRY];
    let mut my_pos = [0u8; MAX_TRADE];
    let mut opp_pos = [0u8; MAX_TRADE];
    for i in 0..MAX_TRADE {
        my_pos[i] = ctx.sess.session.ext[conn].trade_carry_pos[i] as u8;
        opp_pos[i] = ctx.sess.session.ext[opp].trade_carry_pos[i] as u8;
    }
    let my_items = ctx.state.user_trades[conn].items_array();
    let opp_items = ctx.state.user_trades[opp].items_array();
    let (my_ok, opp_ok) = if ctx.sess.world.use_soa {
        (
            TradeSlotSoA::can_trade_fast(
                &mut my_dest,
                &ctx.sess.world.mobs[conn].mob.carry,
                &my_pos,
                &opp_items,
                ctx.sess.world.item_list,
            ),
            TradeSlotSoA::can_trade_fast(
                &mut opp_dest,
                &ctx.sess.world.mobs[opp].mob.carry,
                &opp_pos,
                &my_items,
                ctx.sess.world.item_list,
            ),
        )
    } else {
        (
            can_trade(
                &mut my_dest,
                &ctx.sess.world.mobs[conn].mob.carry,
                &my_pos,
                &opp_items,
                ctx.sess.world.item_list,
            ),
            can_trade(
                &mut opp_dest,
                &ctx.sess.world.mobs[opp].mob.carry,
                &opp_pos,
                &my_items,
                ctx.sess.world.item_list,
            ),
        )
    };
    if !my_ok && !opp_ok {
        send_lang_msg(ctx, sink, conn, NN_EACH_OF_YOU_HAVENT_SPACE);
        send_lang_msg(ctx, sink, opp, NN_EACH_OF_YOU_HAVENT_SPACE);
        return;
    }
    if !my_ok {
        send_lang_msg(ctx, sink, conn, NN_YOU_HAVE_NO_SPACE_TO_TRADE);
        send_lang_msg(ctx, sink, opp, NN_OPPONENT_HAVE_NO_SPACE_TO);
        return;
    }
    if !opp_ok {
        send_lang_msg(ctx, sink, conn, NN_OPPONENT_HAVE_NO_SPACE_TO);
        send_lang_msg(ctx, sink, opp, NN_YOU_HAVE_NO_SPACE_TO_TRADE);
        return;
    }

    let keep_any = ctx.state.cfg.enable_test_hooks
        && (ctx.sess.session.ext[conn].test_keep_trade != 0 || ctx.sess.session.ext[opp].test_keep_trade != 0);
    let before_pair = keep_any.then(|| (ctx.sess.world.mobs[conn].mob.carry, ctx.sess.world.mobs[opp].mob.carry));
    ctx.sess.world.mobs[conn].mob.carry = my_dest;
    ctx.sess.world.mobs[opp].mob.carry = opp_dest;
    ctx.sess.world.mobs[conn].mob.coin = f_gold as i32;
    ctx.sess.world.mobs[opp].mob.coin = opf_gold as i32;
    for i in 0..MAX_TRADE {
        if my_items[i].index != 0 {
            add_item_handoff(ctx.sess, sink, opp, conn, i32::from(my_pos[i] as i8), &my_items[i]);
        }
        if opp_items[i].index != 0 {
            add_item_handoff(ctx.sess, sink, conn, opp, i32::from(opp_pos[i] as i8), &opp_items[i]);
        }
    }
    if let Some((my_before, opp_before)) = before_pair {
        for (who, items, cp, before) in [
            (conn, &my_items, &my_pos, &my_before),
            (opp, &opp_items, &opp_pos, &opp_before),
        ] {
            if ctx.sess.session.ext[who].test_keep_trade == 0 {
                continue;
            }
            ctx.sess.session.ext[who].test_keep_trade = 0;
            for i in 0..MAX_TRADE {
                let p = i32::from(cp[i] as i8);
                if items[i].index == 0 || p < 0 || (p as usize) >= TRADE_MAX_CARRY_USABLE {
                    continue;
                }
                let mut dest = p as usize;
                if ctx.sess.world.mobs[who].mob.carry[dest].index != 0 {
                    dest = 0;
                    while dest < TRADE_MAX_CARRY_USABLE && ctx.sess.world.mobs[who].mob.carry[dest].index != 0 {
                        dest += 1;
                    }
                }
                if dest < TRADE_MAX_CARRY_USABLE {
                    ctx.sess.world.mobs[who].mob.carry[dest] = before[p as usize];
                }
            }
            let acc = ctx.sess.world.users[who].account_name;
            let ip = ctx.sess.world.users[who].ip;
            emit_trade_log(b"etc,test hook w2dupe: kept traded items", &acc, ip, false, sink);
        }
    }
    if ctx.sess.world.use_soa
        && let Some(soa) = ctx.slot_soa.as_deref_mut()
    {
        soa.sync_carry_slot(conn, &ctx.sess.world.mobs[conn].mob.carry);
        soa.sync_carry_slot(opp, &ctx.sess.world.mobs[opp].mob.carry);
    }

    ctx.sess.world.with_dispatch(|w| {
        send_carry(w, sink, conn);
        send_carry(w, sink, opp);
    });
    log_trade_completion(ctx, sink, conn, opp, &my_items, &opp_items);
    save_user(ctx.sess, sink, conn, 1);
    save_user(ctx.sess, sink, opp, 1);
    remove_trade_full(ctx, sink, conn);
    remove_trade_full(ctx, sink, opp);
}
