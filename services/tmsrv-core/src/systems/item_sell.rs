//! Safe Rust port of `_MSG_Sell` with bounds-checked HT remote-sell guards and checked tax arithmetic.

use crate::dispatch::DispatchSink;
use crate::dispatch::unicast::{send_client_signal, send_equip, send_etc, send_hp_mode, send_item};
use crate::items::ability::get_item_ability;
use crate::items::clear_item;
use crate::packets::item_shop_wire::MsgSellWire;
use crate::packets::item_wire::MSG_CLOSE_SHOP_OPCODE;
use crate::systems::item_handlers_state::{
    EXP_IMPOSTO_CAP_SELL_MAIN, EXP_IMPOSTO_CAP_ZONE, ItemHandlerContext, ItemHandlerSink, MAX_COIN_CAP,
    NN_CANT_SELL_POTION, NN_CANT_WHEN_AUTO_TRADE, NN_ONLY_MERCHANT_BUY_YOURS, emit_buf_log, format_item_code_len,
    get_item_pointer, push_b, push_i, send_lang_msg,
};
use crate::systems::session_core::add_crack_error;
use crate::systems::session_lifecycle::remove_trade;
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::effects::EF_VOLATILE;
use crate::tables::item_spawn_tables::ITEM_PLACE_CARGO;
use crate::tables::spawn_tables::ITEM_PLACE_CARRY;
use crate::tables::{
    ESCENE_FIELD, MAX_CARGO, MAX_CARRY, MAX_EQUIP, MAX_GUILDZONE, MAX_ITEMLIST, MAX_MOB, MAX_USER, MOB_EMPTY, USER_PLAY,
};
use crate::world::get_village;
use crate::world::item_grid::in_view;

#[inline]
fn validate_sell_slot(
    ctx: &ItemHandlerContext<'_, '_, '_>,
    sink: &mut dyn ItemHandlerSink,
    conn: usize,
    s_my_type: i32,
    s_my_pos: i32,
) -> Option<bool> {
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    if s_my_type == 1 {
        if s_my_pos < 0 || s_my_pos >= (MAX_CARRY - 4) as i32 {
            emit_buf_log(b"err,(Wrong dest position)Sell-Carry", 34, &acc, ip, false, sink);
            return None;
        }
        Some(false)
    } else if s_my_type == 2 {
        if s_my_pos < 0 || s_my_pos >= MAX_CARGO as i32 {
            emit_buf_log(b"err,(Wrong dest position)Sell-Cargo", 34, &acc, ip, false, sink);
            return None;
        }
        Some(false)
    } else if s_my_type != 0 {
        emit_buf_log(b"err,sell mytype", 15, &acc, ip, false, sink);
        None
    } else if s_my_pos <= 0 || s_my_pos >= MAX_EQUIP as i32 {
        emit_buf_log(b"err,(Wrong dest position)Sell-Equip", 34, &acc, ip, false, sink);
        None
    } else {
        Some(s_my_pos < 8)
    }
}

#[inline(never)]
pub fn exec_msg_sell(
    ctx: &mut ItemHandlerContext<'_, '_, '_>,
    sink: &mut dyn ItemHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(pkt) = MsgSellWire::decode(raw) else {
        return;
    };
    if ctx.sess.world.mobs[conn].mob.current_score.hp == 0 || ctx.sess.world.users[conn].mode != USER_PLAY {
        ctx.sess.world.with_dispatch(|w| send_hp_mode(w, sink, conn));
        let _ = add_crack_error(ctx.sess, sink, conn, 10, 23);
        return;
    }
    let opp = ctx.sess.session.ext[conn].trade_opponent_id as usize;
    if opp != 0 {
        remove_trade(ctx.sess, sink, opp);
        remove_trade(ctx.sess, sink, conn);
        return;
    }
    if ctx.sess.world.users[conn].trade_mode != 0 && i32::from(pkt.my_type) == ITEM_PLACE_CARGO {
        send_lang_msg(ctx, sink, conn, NN_CANT_WHEN_AUTO_TRADE);
        return;
    }

    let s_target_id = usize::from(pkt.target_id);
    let s_my_type = i32::from(pkt.my_type);
    let s_my_pos = i32::from(pkt.my_pos);
    let Some(is_equip) = validate_sell_slot(ctx, sink, conn, s_my_type, s_my_pos) else {
        return;
    };

    let Some(item_copy) =
        get_item_pointer(ctx.sess.world.mobs, ctx.sess.world.users, conn, s_my_type, s_my_pos).copied()
    else {
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        emit_buf_log(b"err,sell target NULL", 19, &acc, ip, false, sink);
        return;
    };
    if item_copy.index == 3193 || item_copy.index == 3194 || item_copy.index == 747 {
        return;
    }

    let ht_remote =
        ctx.sess.world.mobs[conn].mob.class == 3 && (ctx.sess.world.mobs[conn].mob.learned_skill[0] & 0x1000) != 0;
    if !ht_remote {
        if !(MAX_USER..MAX_MOB).contains(&s_target_id) || s_target_id >= ctx.sess.world.mobs.len() {
            let acc = ctx.sess.world.users[conn].account_name;
            let ip = ctx.sess.world.users[conn].ip;
            emit_buf_log(b"err,sell target of carrypos outof range", 39, &acc, ip, false, sink);
            return;
        }
        if ctx.sess.world.mobs[s_target_id].mob.merchant != 1 {
            send_lang_msg(ctx, sink, conn, NN_ONLY_MERCHANT_BUY_YOURS);
            return;
        }
        let (cx, cy) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
        let (nx, ny) = (
            ctx.sess.world.mobs[s_target_id].target_x,
            ctx.sess.world.mobs[s_target_id].target_y,
        );
        if !in_view(cx, cy, nx, ny) {
            ctx.sess
                .world
                .with_dispatch(|w| send_client_signal(w, sink, conn, ESCENE_FIELD, MSG_CLOSE_SHOP_OPCODE));
            return;
        }
    } else if s_target_id >= ctx.sess.world.mobs.len() {
        return;
    }

    let s_index = item_copy.index;
    if s_index <= 0 || s_index >= MAX_ITEMLIST as i32 as i16 {
        if s_my_type != 1 || !(0..MAX_CARRY as i32).contains(&s_my_pos) {
            let mut pos = 0usize;
            push_b(&mut *ctx.state.log_buf, &mut pos, b"err,request sell ");
            push_i(&mut *ctx.state.log_buf, &mut pos, i32::from(s_index));
            push_b(&mut *ctx.state.log_buf, &mut pos, b" ");
            push_i(&mut *ctx.state.log_buf, &mut pos, s_target_id as i32);
            push_b(&mut *ctx.state.log_buf, &mut pos, b" ");
            push_i(&mut *ctx.state.log_buf, &mut pos, s_my_type);
            push_b(&mut *ctx.state.log_buf, &mut pos, b" ");
            push_i(&mut *ctx.state.log_buf, &mut pos, s_my_pos);
            let acc = ctx.sess.world.users[conn].account_name;
            let ip = ctx.sess.world.users[conn].ip;
            emit_buf_log(&*ctx.state.log_buf, pos, &acc, ip, false, sink);
        } else {
            let carry_item = ctx.sess.world.mobs[conn].mob.carry[s_my_pos as usize];
            ctx.sess
                .world
                .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARRY, s_my_pos, &carry_item));
        }
        return;
    }

    if get_item_ability(&item_copy, EF_VOLATILE, ctx.sess.world.item_list) == 1 {
        send_lang_msg(ctx, sink, conn, NN_CANT_SELL_POTION);
        return;
    }

    let base_price = ctx
        .sess
        .world
        .item_list
        .get(i32::from(s_index))
        .map_or(0i64, |e| i64::from(e.price));
    let mut s_price = base_price / 4;
    if s_price <= 10_000 {
        if s_price > 5_000 {
            s_price = (2 * s_price) / 3;
        }
    } else {
        s_price /= 2;
    }
    if s_price > 1000
        && s_index != 693
        && s_index != 694
        && s_index != 695
        && ctx.sess.world.mobs[conn].mob.class == 3
        && (ctx.sess.world.mobs[conn].mob.learned_skill[0] & 0x200) != 0
    {
        let special = i64::from(ctx.sess.world.mobs[conn].mob.current_score.special[2]) / 10;
        let discount = (special + 6).min(26);
        if (5..=26).contains(&discount) {
            let half = discount / 2;
            s_price = (half + 50) * s_price / 50;
        }
    }
    if s_price < 0 {
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        emit_buf_log(
            b"err,MSG_ReqSell  <><><><><><> MINUS <><><><><><>",
            48,
            &acc,
            ip,
            false,
            sink,
        );
        return;
    }

    let (nx, ny) = (
        ctx.sess.world.mobs[s_target_id].target_x,
        ctx.sess.world.mobs[s_target_id].target_y,
    );
    let village = get_village(nx, ny);
    if (0..MAX_GUILDZONE as i32).contains(&village) {
        let zv = village as usize;
        let city_tax = i64::from(ctx.sess.world.state.guild_zones[zv].tax);
        if !(0..=30).contains(&city_tax) {
            return;
        }
        let f_price = s_price;
        s_price = (100 - city_tax) * s_price / 100;
        if s_price < 0 {
            return;
        }
        let tcoin = ((f_price - s_price) / 2) / 2;
        if tcoin > 0 {
            let imp_v = ctx.guild_imposto_id[zv];
            if (MAX_USER..MAX_MOB).contains(&imp_v)
                && imp_v < ctx.sess.world.mobs.len()
                && ctx.sess.world.mobs[imp_v].mode != MOB_EMPTY
                && ctx.sess.world.mobs[imp_v].mob.exp < EXP_IMPOSTO_CAP_ZONE
            {
                ctx.sess.world.mobs[imp_v].mob.exp += tcoin;
            }
            let imp_4 = ctx.guild_imposto_id[4];
            if (MAX_USER..MAX_MOB).contains(&imp_4)
                && imp_4 < ctx.sess.world.mobs.len()
                && ctx.sess.world.mobs[imp_4].mode != MOB_EMPTY
                && ctx.sess.world.mobs[imp_4].mob.exp < EXP_IMPOSTO_CAP_SELL_MAIN
            {
                ctx.sess.world.mobs[imp_4].mob.exp += tcoin;
            }
        }
    }

    let next_coin = i64::from(ctx.sess.world.mobs[conn].mob.coin) + s_price;
    ctx.sess.world.mobs[conn].mob.coin = if next_coin < MAX_COIN_CAP {
        next_coin as i32
    } else {
        MAX_COIN_CAP as i32
    };

    let code_len = format_item_code_len(ctx, &item_copy);
    let sell_name = ctx.sess.world.mobs[s_target_id].mob.mob_name;
    let mut pos = 0usize;
    push_b(&mut *ctx.state.log_buf, &mut pos, b"sel_npc,npc:");
    push_b(&mut *ctx.state.log_buf, &mut pos, cstr_bytes(&sell_name));
    push_b(&mut *ctx.state.log_buf, &mut pos, b" price:");
    push_i(&mut *ctx.state.log_buf, &mut pos, s_price as i32);
    push_b(&mut *ctx.state.log_buf, &mut pos, b" item:");
    let n = code_len.min(ctx.state.log_buf.len().saturating_sub(pos));
    ctx.state.log_buf[pos..pos + n].copy_from_slice(&ctx.state.item_code_buf[..n]);
    pos += n;
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    emit_buf_log(&*ctx.state.log_buf, pos, &acc, ip, false, sink);

    match s_my_type {
        0 => clear_item(&mut ctx.sess.world.mobs[conn].mob.equip[s_my_pos as usize]),
        1 => clear_item(&mut ctx.sess.world.mobs[conn].mob.carry[s_my_pos as usize]),
        _ => clear_item(&mut ctx.sess.world.users[conn].cargo[s_my_pos as usize]),
    }

    let out = pkt.encode();
    let _ = DispatchSink::send_message(sink, conn, &out, false);
    ctx.sess.world.with_dispatch(|w| {
        if is_equip {
            send_equip(w, sink, conn, conn);
        }
        send_etc(w, sink, conn);
    });
}
