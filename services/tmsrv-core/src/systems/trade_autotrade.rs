//! Safe Rust ports of `_MSG_SendAutoTrade` and `_MSG_ReqBuy`.

use std::sync::OnceLock;

use dbsrv_core::protocol::types::Item;

use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::dispatch::unicast::{send_auto_trade, send_cargo_coin, send_client_message, send_etc, send_hp_mode, send_item};
use crate::items::ability::get_item_ability;
use crate::packets::builders::build_create_mob_trade;
use crate::packets::trade_wire::{MSG_ITEM_SOLD_OPCODE, MsgReqBuyWire, MsgSendAutoTradeWire, encode_standard_parm2};
use crate::systems::item_handlers_state::{push_b, push_i};
use crate::systems::session_core::add_crack_error;
use crate::systems::session_lifecycle::save_user;
use crate::systems::trade_state::{
    EF_NOTRADE, NN_CANT_MOVE_ITEM, NN_ITEM_SOLD, NN_NEWBIEEVENTSERVER, NN_ONLY_VILLAGE, NN_YOU_HAVE_NO_SPACE_TO_TRADE,
    SHARED_IMPOSTO_CAP, SHARED_MAX_COIN_CAP, SHARED_NN_CANT_GET_MORE_THAN_2G, SHARED_NN_CANT_WHEN_AUTO_TRADE,
    SHARED_NN_NOT_ENOUGH_MONEY, TradeContext, TradeHandlerSink, copy_title_z, emit_trade_log, format_code1_len,
    remove_trade_full, send_lang_msg,
};
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::item_spawn_tables::ITEM_PLACE_CARGO;
use crate::tables::spawn_tables::ITEM_PLACE_CARRY;
use crate::tables::{
    ESCENE_FIELD, MAX_AUTOTRADE, MAX_AUTOTRADETITLE, MAX_CARGO, MAX_CARRY, MAX_MOB, MAX_USER, MOB_EMPTY,
    MSG_CREATE_MOB_TRADE_OPCODE, USER_PLAY, VIEWGRIDX, VIEWGRIDY,
};
use crate::world::get_village;

#[inline]
const fn is_autotrade_restricted_item(idx: i16) -> bool {
    idx == 508 || idx == 3993 || idx == 747 || idx == 509 || idx == 522 || (idx >= 526 && idx <= 531) || idx == 446
}

fn legacy_autotrade_disabled() -> bool {
    static DISABLED: OnceLock<bool> = OnceLock::new();
    *DISABLED.get_or_init(|| {
        std::env::var("W2_DISABLE_LEGACY_AUTOTRADE")
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(false)
    })
}

/// Executes `_MSG_SendAutoTrade` (`_MSG_SendAutoTrade.cpp`).
pub fn exec_msg_send_auto_trade(
    ctx: &mut TradeContext<'_, '_, '_>,
    sink: &mut dyn TradeHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    if legacy_autotrade_disabled() {
        ctx.sess.world.with_dispatch(|w| {
            send_client_message(
                w,
                sink,
                conn,
                b"Loja pessoal AFK desativada. Use o novo Mercado Global pelo menu!",
            );
        });
        return;
    }
    let Some(mut pkt) = MsgSendAutoTradeWire::decode(raw) else {
        return;
    };
    if ctx.sess.world.mobs[conn].mob.current_score.hp <= 0 || ctx.sess.world.users[conn].mode != USER_PLAY {
        ctx.sess.world.with_dispatch(|w| send_hp_mode(w, sink, conn));
        let _ = add_crack_error(ctx.sess, sink, conn, 10, 88);
        remove_trade_full(ctx, sink, conn);
        return;
    }
    let opp = ctx.sess.session.ext[conn].trade_opponent_id as usize;
    if opp != 0 {
        remove_trade_full(ctx, sink, opp);
        remove_trade_full(ctx, sink, conn);
        return;
    }
    if ctx.sess.world.users[conn].trade_mode != 0 {
        send_lang_msg(ctx, sink, conn, SHARED_NN_CANT_WHEN_AUTO_TRADE);
        return;
    }
    if ctx.sess.world.state.newbie_event_server == 0 {
        send_lang_msg(ctx, sink, conn, NN_NEWBIEEVENTSERVER);
        return;
    }
    let (tx, ty) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    let village = get_village(tx, ty);
    if (2123..=2148).contains(&tx) && (2139..=2157).contains(&ty) || !(0..5).contains(&village) {
        remove_trade_full(ctx, sink, conn);
        send_lang_msg(ctx, sink, conn, NN_ONLY_VILLAGE);
        return;
    }
    for i in 0..MAX_AUTOTRADE {
        let coin = pkt.coin[i];
        let item = pkt.items[i];
        if !(0..=1_999_999_999).contains(&coin) || (item.index == 0 && coin != 0) {
            return;
        }
        if item.index != 0 {
            let cp = pkt.carry_pos[i];
            if coin == 0 || is_autotrade_restricted_item(item.index) || cp < 0 || usize::from(cp as u8) >= MAX_CARGO {
                return;
            }
            if get_item_ability(&item, EF_NOTRADE, ctx.sess.world.item_list) != 0 {
                send_lang_msg(ctx, sink, conn, NN_CANT_MOVE_ITEM);
                return;
            }
            if ctx.sess.world.users[conn].cargo[usize::from(cp as u8)] != item {
                remove_trade_full(ctx, sink, conn);
                return;
            }
        }
    }

    pkt.tax = ctx.sess.world.state.guild_zones[village as usize].tax as i16;
    pkt.title[MAX_AUTOTRADETITLE - 1] = 0;
    pkt.title[MAX_AUTOTRADETITLE - 2] = 0;
    {
        let u = &mut ctx.sess.world.users[conn];
        copy_title_z(&mut u.auto_trade_title, &pkt.title);
        u.trade_mode = 1;
        u.auto_trade_title = pkt.title;
        u.auto_trade_items = pkt.items;
        u.auto_trade_carry_pos = pkt.carry_pos;
        u.auto_trade_coin = pkt.coin;
        u.auto_trade_tax = pkt.tax;
        u.auto_trade_index = pkt.index;
    }
    ctx.sess.world.with_dispatch(|w| send_auto_trade(w, sink, conn, conn));
    let (mut cm, _) = build_create_mob_trade(
        ctx.sess.world.mobs,
        ctx.sess.world.users,
        conn,
        ctx.sess.world.state.current_time,
    );
    cm.base.score.con_stat = 0;
    let mut raw_cmt = cm.encode(MSG_CREATE_MOB_TRADE_OPCODE);
    ctx.sess
        .world
        .with_dispatch(|w| grid_multicast_pos(w, sink, tx, ty, &mut raw_cmt, 0));
}

/// Executes `_MSG_ReqBuy` (`_MSG_ReqBuy.cpp`).
pub fn exec_msg_req_buy(ctx: &mut TradeContext<'_, '_, '_>, sink: &mut dyn TradeHandlerSink, conn: usize, raw: &[u8]) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(pkt) = MsgReqBuyWire::decode(raw) else {
        return;
    };
    if ctx.sess.world.mobs[conn].mob.current_score.hp == 0 || ctx.sess.world.users[conn].mode != USER_PLAY {
        ctx.sess.world.with_dispatch(|w| send_hp_mode(w, sink, conn));
        let _ = add_crack_error(ctx.sess, sink, conn, 10, 86);
        remove_trade_full(ctx, sink, conn);
        return;
    }
    if ctx.sess.world.users[conn].trade_mode != 0 || ctx.sess.session.ext[conn].trade_opponent_id != 0 {
        remove_trade_full(ctx, sink, conn);
        return;
    }
    let target_id = usize::from(pkt.target_id);
    if target_id == 0 || target_id >= MAX_USER || target_id >= ctx.sess.world.users.len() {
        remove_trade_full(ctx, sink, conn);
        return;
    }
    let (cx, cy) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    let (tx, ty) = (
        ctx.sess.world.mobs[target_id].target_x,
        ctx.sess.world.mobs[target_id].target_y,
    );
    if cx < tx - VIEWGRIDX || cx > tx + VIEWGRIDX || cy < ty - VIEWGRIDY || cy > ty + VIEWGRIDY {
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        emit_trade_log(b"err,too far from autotrade - _MSG_ReqBuy", &acc, ip, false, sink);
        return;
    }
    if !(0..MAX_AUTOTRADE as i32).contains(&pkt.pos) {
        return;
    }
    let item_pos = pkt.pos as usize;
    let storage_slot_i8 = ctx.sess.world.users[target_id].auto_trade_carry_pos[item_pos];
    if storage_slot_i8 < 0 || usize::from(storage_slot_i8 as u8) >= MAX_CARGO {
        return;
    }
    let storage_slot = usize::from(storage_slot_i8 as u8);
    if pkt.tax != i32::from(ctx.sess.world.users[target_id].auto_trade_tax)
        || pkt.price != ctx.sess.world.users[target_id].auto_trade_coin[item_pos]
    {
        return;
    }
    let listed = ctx.sess.world.users[target_id].auto_trade_items[item_pos];
    if pkt.item != listed || ctx.sess.world.users[target_id].cargo[storage_slot] != listed {
        remove_trade_full(ctx, sink, conn);
        return;
    }
    let item_price = pkt.price;
    if ctx.sess.world.mobs[conn].mob.coin < item_price {
        send_lang_msg(ctx, sink, conn, SHARED_NN_NOT_ENOUGH_MONEY);
        return;
    }
    let xcoin = (ctx.sess.world.users[target_id].coin as u32).wrapping_add(item_price as u32);
    if xcoin > 2_000_000_000 {
        send_lang_msg(ctx, sink, conn, SHARED_NN_CANT_GET_MORE_THAN_2G);
        return;
    }

    let carry_slot = if ctx.sess.world.use_soa
        && let Some(soa) = ctx.slot_soa.as_deref()
    {
        soa.first_free_carry_60(conn)
    } else {
        (0..MAX_CARRY - 4)
            .position(|i| ctx.sess.world.mobs[conn].mob.carry[i].index == 0)
            .unwrap_or(MAX_CARRY - 4)
    };
    if carry_slot == MAX_CARRY {
        send_lang_msg(ctx, sink, conn, NN_YOU_HAVE_NO_SPACE_TO_TRADE);
        return;
    }

    let target_village = get_village(tx, ty);
    if !(0..5).contains(&target_village) {
        send_lang_msg(ctx, sink, conn, NN_ONLY_VILLAGE);
        return;
    }

    let bought = ctx.sess.world.users[target_id].cargo[storage_slot];
    ctx.sess.world.mobs[conn].mob.carry[carry_slot] = bought;
    if ctx.sess.world.use_soa
        && let Some(soa) = ctx.slot_soa.as_deref_mut()
    {
        soa.set_carry_occupied(conn, carry_slot, bought.index != 0);
    }
    ctx.sess
        .world
        .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARRY, carry_slot as i32, &bought));

    let code_len = format_code1_len(ctx, &pkt.item);
    let target_acc = ctx.sess.world.users[target_id].account_name;
    let mut pos = 0usize;
    push_b(&mut *ctx.state.log_buf, &mut pos, b"autotrade_buy,target_name:");
    push_b(&mut *ctx.state.log_buf, &mut pos, cstr_bytes(&target_acc));
    push_b(&mut *ctx.state.log_buf, &mut pos, b" price:");
    push_i(&mut *ctx.state.log_buf, &mut pos, item_price);
    push_b(&mut *ctx.state.log_buf, &mut pos, b" item:");
    let n = code_len.min(ctx.state.log_buf.len().saturating_sub(pos));
    ctx.state.log_buf[pos..pos + n].copy_from_slice(&ctx.state.code_buf1[..n]);
    pos += n;
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    emit_trade_log(&ctx.state.log_buf[..pos], &acc, ip, true, sink);

    let (imposto, price_end) = if item_price >= 100_000 {
        let imp = (item_price / 100) * pkt.tax;
        (imp, item_price - imp)
    } else {
        (0, item_price)
    };
    {
        let u = &mut ctx.sess.world.users[target_id];
        u.auto_trade_carry_pos[item_pos] = -1;
        u.auto_trade_items[item_pos] = Item::empty();
        u.auto_trade_coin[item_pos] = 0;
        u.cargo[storage_slot] = Item::empty();
        if u.coin < SHARED_MAX_COIN_CAP as i32 {
            u.coin += price_end;
        }
    }
    ctx.sess.world.with_dispatch(|w| {
        send_item(
            w,
            sink,
            target_id,
            ITEM_PLACE_CARGO,
            storage_slot as i32,
            &Item::empty(),
        )
    });
    ctx.sess.world.mobs[conn].mob.coin -= item_price;
    ctx.sess.world.with_dispatch(|w| {
        send_etc(w, sink, conn);
        send_cargo_coin(w, sink, target_id);
    });
    save_user(ctx.sess, sink, target_id, 1);

    if imposto > 0 {
        let zv = target_village as usize;
        for &imp_id in &[ctx.guild_imposto_id[zv], ctx.guild_imposto_id[4]] {
            let expected = if imp_id == ctx.guild_imposto_id[zv] {
                ctx.sess.world.state.guild_zones[zv].charge_guild
            } else {
                ctx.sess.world.state.guild_zones[4].charge_guild
            };
            if (MAX_USER..MAX_MOB).contains(&imp_id)
                && imp_id < ctx.sess.world.mobs.len()
                && ctx.sess.world.mobs[imp_id].mode != MOB_EMPTY
                && i32::from(ctx.sess.world.mobs[imp_id].mob.guild) == expected
                && ctx.sess.world.mobs[imp_id].mob.exp < SHARED_IMPOSTO_CAP
            {
                ctx.sess.world.mobs[imp_id].mob.exp += i64::from(imposto);
            }
        }
    }

    let mut sold_pkt = encode_standard_parm2(MSG_ITEM_SOLD_OPCODE, ESCENE_FIELD, 0, target_id as i32, item_pos as i32);
    ctx.sess
        .world
        .with_dispatch(|w| grid_multicast_pos(w, sink, tx, ty, &mut sold_pkt, 0));
    send_lang_msg(ctx, sink, target_id, NN_ITEM_SOLD);
}
