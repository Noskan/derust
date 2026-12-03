//! Safe Rust port of `_MSG_GetItem` with `GroundItemSoA` mode-clear synchronization.

use crate::dispatch::DispatchSink;
use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::dispatch::unicast::{send_emotion, send_etc, send_hp_mode, send_item};
use crate::items::ability::get_item_ability;
use crate::items::clear_item;
use crate::items::inventory::carry_usable;
use crate::loaders::language::LangArg;
use crate::packets::item_shop_wire::{MsgGetItemWire, encode_cnf_get_item, encode_decay_item};
use crate::systems::item_handlers_state::{
    EF_HWORDCOIN, EF_LWORDCOIN, ItemHandlerContext, ItemHandlerSink, MAX_COIN_CAP, NN_CANT_GET_MORE_THAN_2G,
    NN_CANT_WHEN_AUTO_TRADE, NN_GET_SKILL_POINT, NN_YOUVE_DONE_IT_ALREADY, SSD_S_GET_S, emit_buf_log,
    format_item_code_len, push_b, push_i, send_lang_msg,
};
use crate::systems::session_core::add_crack_error;
use crate::systems::session_lifecycle::remove_trade;
use crate::systems::world_event_state::{cstr_bytes, send_notice_logged};
use crate::tables::effects::EF_VOLATILE;
use crate::tables::spawn_tables::ITEM_PLACE_CARRY;
use crate::tables::{ESCENE_FIELD, MAX_CARRY, MAX_GRIDX, MAX_GRIDY, MAX_ITEM, MAX_ITEMLIST, MAX_USER, USER_PLAY};

#[inline(never)]
pub fn exec_msg_get_item(
    ctx: &mut ItemHandlerContext<'_, '_, '_>,
    sink: &mut dyn ItemHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(mut pkt) = MsgGetItemWire::decode(raw) else {
        return;
    };
    if ctx.sess.world.mobs[conn].mob.current_score.hp <= 0 || ctx.sess.world.users[conn].mode != USER_PLAY {
        let _ = add_crack_error(ctx.sess, sink, conn, 1, 13);
        ctx.sess.world.with_dispatch(|w| send_hp_mode(w, sink, conn));
        return;
    }
    let opp = ctx.sess.session.ext[conn].trade_opponent_id as usize;
    if opp != 0 {
        remove_trade(ctx.sess, sink, opp);
        remove_trade(ctx.sess, sink, conn);
        return;
    }
    if ctx.sess.world.users[conn].trade_mode != 0 {
        send_lang_msg(ctx, sink, conn, NN_CANT_WHEN_AUTO_TRADE);
        return;
    }
    if pkt.dest_type != ITEM_PLACE_CARRY {
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        emit_buf_log(b"DEBUG:GetItem with wrong desttype", 32, &acc, ip, false, sink);
        return;
    }

    let item_id_i32 = i32::from(pkt.item_id) - 10000;
    if item_id_i32 <= 0 || item_id_i32 >= MAX_ITEM as i32 || (item_id_i32 as usize) >= ctx.sess.world.ground_items.len()
    {
        return;
    }
    let item_id = item_id_i32 as usize;
    let tick = ctx.sess.world.state.current_time;
    if ctx.sess.world.ground_items[item_id].mode == 0 {
        let decay = encode_decay_item(ESCENE_FIELD, tick, i32::from(pkt.item_id));
        let _ = DispatchSink::send_message(sink, conn, &decay, false);
        return;
    }
    let (px, py) = (
        ctx.sess.world.ground_items[item_id].pos_x,
        ctx.sess.world.ground_items[item_id].pos_y,
    );
    let (cx, cy) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    if cx < px - 3 || cy < py - 3 || cx > px + 3 || cy > py + 3 {
        let mut pos = 0usize;
        push_b(&mut *ctx.state.log_buf, &mut pos, b"GetItemFail posx:");
        push_i(&mut *ctx.state.log_buf, &mut pos, px);
        push_b(&mut *ctx.state.log_buf, &mut pos, b" posx:");
        push_i(&mut *ctx.state.log_buf, &mut pos, py);
        push_b(&mut *ctx.state.log_buf, &mut pos, b" tx:");
        push_i(&mut *ctx.state.log_buf, &mut pos, cx);
        push_b(&mut *ctx.state.log_buf, &mut pos, b" ty:");
        push_i(&mut *ctx.state.log_buf, &mut pos, cy);
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        emit_buf_log(&*ctx.state.log_buf, pos, &acc, ip, false, sink);
        return;
    }

    let picked = ctx.sess.world.ground_items[item_id].item;
    let s_index = picked.index;
    if (item_id == 1727 || s_index == 1727) && i32::from(ctx.sess.world.mobs[conn].mob.current_score.level) < 1000 {
        return;
    }
    if s_index <= 0 || s_index >= MAX_ITEMLIST as i32 as i16 {
        return;
    }

    if s_index == 470 {
        if ctx.sess.world.mobs[conn].extra.mortal_quests[3] != 0 {
            send_lang_msg(ctx, sink, conn, NN_YOUVE_DONE_IT_ALREADY);
        } else {
            send_lang_msg(ctx, sink, conn, NN_GET_SKILL_POINT);
            ctx.sess.world.mobs[conn].extra.mortal_quests[3] = 1;
            clear_item(&mut ctx.sess.world.ground_items[item_id].item);
            ctx.sess.world.item_grid.set(px, py, 0);
            ctx.sess.world.ground_items[item_id].mode = 0;
            ctx.sync_ground_slot(item_id);

            let mut decay = encode_decay_item(ESCENE_FIELD, tick, i32::from(pkt.item_id));
            ctx.sess.world.with_dispatch(|w| {
                grid_multicast_pos(w, sink, px, py, &mut decay, 0);
            });
            ctx.sess.world.mobs[conn].mob.skill_bonus = ctx.sess.world.mobs[conn].mob.skill_bonus.saturating_add(9);
            ctx.sess.world.with_dispatch(|w| {
                send_emotion(w, sink, conn, 14, 3);
                send_etc(w, sink, conn);
            });
        }
        return;
    }

    if (490..500).contains(&s_index) {
        let mob_name = ctx.sess.world.mobs[conn].mob.mob_name;
        let item_name = ctx
            .sess
            .world
            .item_list
            .get(i32::from(s_index))
            .map_or(&[][..], |e| cstr_bytes(&e.name));
        let notice = ctx.sess.world.lang.format(
            SSD_S_GET_S,
            &[LangArg::Str(cstr_bytes(&mob_name)), LangArg::Str(item_name)],
        );
        send_notice_logged(ctx.sess.world, sink, &notice);
        let mut decay = encode_decay_item(ESCENE_FIELD, tick, i32::from(pkt.item_id));
        ctx.sess
            .world
            .with_dispatch(|w| grid_multicast_pos(w, sink, px, py, &mut decay, 0));
    }

    let mut decay = encode_decay_item(ESCENE_FIELD, tick, i32::from(pkt.item_id));
    if px < 0 || px >= MAX_GRIDX as i32 || py <= 0 || py >= MAX_GRIDY as i32 {
        let _ = DispatchSink::send_message(sink, conn, &decay, false);
        ctx.sess.world.ground_items[item_id].mode = 0;
        ctx.sync_ground_slot(item_id);
        return;
    }
    if usize::from(ctx.sess.world.item_grid.get(px, py)) != item_id {
        let _ = DispatchSink::send_message(sink, conn, &decay, false);
        if ctx.sess.world.item_grid.get(px, py) == 0 {
            ctx.sess.world.item_grid.set(px, py, item_id as u16);
        }
        return;
    }
    if px != i32::from(pkt.grid_x) || py != i32::from(pkt.grid_y) {
        let _ = DispatchSink::send_message(sink, conn, &decay, false);
        return;
    }

    let vol = get_item_ability(&picked, EF_VOLATILE, ctx.sess.world.item_list);
    if vol == 2 {
        let hword = get_item_ability(&picked, EF_HWORDCOIN, ctx.sess.world.item_list);
        let lword = get_item_ability(&picked, EF_LWORDCOIN, ctx.sess.world.item_list);
        let coin1 = i64::from(hword << 8) + i64::from(lword);
        let tcoin = coin1 + i64::from(ctx.sess.world.mobs[conn].mob.coin);
        if tcoin >= MAX_COIN_CAP {
            send_lang_msg(ctx, sink, conn, NN_CANT_GET_MORE_THAN_2G);
            return;
        }
        ctx.sess.world.mobs[conn].mob.coin = tcoin as i32;
        let _ = DispatchSink::send_message(sink, conn, &decay, false);
        clear_item(&mut ctx.sess.world.ground_items[item_id].item);
    } else {
        if pkt.dest_pos < 0 || pkt.dest_pos >= MAX_CARRY as i32 {
            let acc = ctx.sess.world.users[conn].account_name;
            let ip = ctx.sess.world.users[conn].ip;
            emit_buf_log(
                b"DEBUG:Trading Fails.(Wrong source position)",
                41,
                &acc,
                ip,
                false,
                sink,
            );
            return;
        }
        let dest_pos = pkt.dest_pos as usize;
        if ctx.sess.world.mobs[conn].mob.carry[dest_pos].index != 0 {
            if pkt.dest_pos > 0 && carry_usable(&ctx.sess.world.mobs[conn].mob.carry, pkt.dest_pos - 1) {
                pkt.dest_pos -= 1;
                let copy = ctx.sess.world.mobs[conn].mob.carry[pkt.dest_pos as usize];
                ctx.sess
                    .world
                    .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARRY, pkt.dest_pos, &copy));
            }
            return;
        }
        ctx.sess.world.mobs[conn].mob.carry[dest_pos] = picked;
        let code_len = format_item_code_len(ctx, &picked);
        let mut pos = 0usize;
        push_b(&mut *ctx.state.log_buf, &mut pos, b"getitem, ");
        let n = code_len.min(ctx.state.log_buf.len().saturating_sub(pos));
        ctx.state.log_buf[pos..pos + n].copy_from_slice(&ctx.state.item_code_buf[..n]);
        pos += n;
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        emit_buf_log(&*ctx.state.log_buf, pos, &acc, ip, true, sink);
    }

    let cnf = encode_cnf_get_item(ESCENE_FIELD, tick, pkt.dest_type, pkt.dest_pos, &picked);
    let _ = DispatchSink::send_message(sink, conn, &cnf, false);
    ctx.sess.world.with_dispatch(|w| {
        grid_multicast_pos(w, sink, px, py, &mut decay, 0);
    });
    ctx.sess.world.item_grid.set(px, py, 0);
    ctx.sess.world.ground_items[item_id].mode = 0;
    ctx.sync_ground_slot(item_id);
    if (0..MAX_CARRY as i32).contains(&pkt.dest_pos) {
        let copy = ctx.sess.world.mobs[conn].mob.carry[pkt.dest_pos as usize];
        ctx.sess
            .world
            .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARRY, pkt.dest_pos, &copy));
    }
}
