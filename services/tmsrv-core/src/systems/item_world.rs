//! Safe Rust ports of `_MSG_UpdateItem` and `_MSG_DropItem`.

use dbsrv_core::protocol::types::Item;

use crate::dispatch::DispatchSink;
use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::dispatch::unicast::{send_client_message, send_hp_mode, send_item};
use crate::items::ability::get_item_ability;
use crate::items::inventory::carry_usable;
use crate::packets::item_shop_wire::{MsgDropItemWire, encode_cnf_drop_item};
use crate::packets::item_wire::MsgUpdateItemWire;
use crate::systems::item_handlers_state::{
    ItemHandlerContext, ItemHandlerSink, NN_CANT_DROP_HERE, NN_CANT_WHEN_AUTO_TRADE, NN_GUILD_MEDAL_CANT_BE_DROPED,
    NN_NO_KEY, emit_buf_log, format_item_code_len, get_item_pointer_mut, push_b, push_i, send_lang_msg,
};
use crate::systems::item_spawn::create_item;
use crate::systems::session_core::add_crack_error;
use crate::systems::session_lifecycle::remove_trade;
use crate::tables::effects::EF_KEYID;
use crate::tables::item_spawn_tables::ITEM_PLACE_CARGO;
use crate::tables::spawn_tables::ITEM_PLACE_CARRY;
use crate::tables::world_event_tables::STATE_LOCKED;
use crate::tables::{
    HALFGRIDX, HALFGRIDY, ITEM_PLACE_EQUIP, MAX_CARGO, MAX_CARRY, MAX_GRIDX, MAX_GRIDY, MAX_ITEM, MAX_ITEMLIST,
    MAX_USER, STATE_OPEN, USER_PLAY,
};
use crate::world::item_grid::in_half;

#[inline(never)]
pub fn exec_msg_update_item(
    ctx: &mut ItemHandlerContext<'_, '_, '_>,
    sink: &mut dyn ItemHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(pkt) = MsgUpdateItemWire::decode(raw) else {
        return;
    };
    if ctx.sess.world.mobs[conn].mob.current_score.hp == 0 || ctx.sess.world.users[conn].mode != USER_PLAY {
        ctx.sess.world.with_dispatch(|w| send_hp_mode(w, sink, conn));
        let _ = add_crack_error(ctx.sess, sink, conn, 1, 16);
        return;
    }
    if !(0..=5).contains(&pkt.state) || pkt.item_id < 10000 || pkt.item_id >= 10000 + MAX_ITEM as i32 {
        let _ = add_crack_error(ctx.sess, sink, conn, 50, 50);
        return;
    }
    let gate_id = (pkt.item_id - 10000) as usize;
    if gate_id >= ctx.sess.world.ground_items.len() {
        let _ = add_crack_error(ctx.sess, sink, conn, 50, 50);
        return;
    }
    let (cx, cy) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    let (gx, gy) = (
        ctx.sess.world.ground_items[gate_id].pos_x,
        ctx.sess.world.ground_items[gate_id].pos_y,
    );
    if !in_half(cx, cy, gx, gy) {
        let _ = (HALFGRIDX, HALFGRIDY);
        let mut pos = 0usize;
        push_b(&mut *ctx.state.log_buf, &mut pos, b"err,opengate far gateid:");
        push_i(&mut *ctx.state.log_buf, &mut pos, gate_id as i32);
        push_b(&mut *ctx.state.log_buf, &mut pos, b" X:");
        push_i(&mut *ctx.state.log_buf, &mut pos, gx);
        push_b(&mut *ctx.state.log_buf, &mut pos, b" Y:");
        push_i(&mut *ctx.state.log_buf, &mut pos, gy);
        push_b(&mut *ctx.state.log_buf, &mut pos, b" tx:");
        push_i(&mut *ctx.state.log_buf, &mut pos, cx);
        push_b(&mut *ctx.state.log_buf, &mut pos, b" ty:");
        push_i(&mut *ctx.state.log_buf, &mut pos, cy);
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        emit_buf_log(&*ctx.state.log_buf, pos, &acc, ip, false, sink);
        return;
    }

    if sink.on_open_castle_gate(conn, gate_id, raw) {
        return;
    }

    let state = ctx.sess.world.ground_items[gate_id].state;
    let gate_item = ctx.sess.world.ground_items[gate_id].item;
    let gate_key = get_item_ability(&gate_item, EF_KEYID, ctx.sess.world.item_list);
    if (state == STATE_LOCKED || i32::from(pkt.state) == STATE_LOCKED) && gate_key != 0 {
        let mut found = None;
        for i in 0..MAX_CARRY {
            let key = get_item_ability(
                &ctx.sess.world.mobs[conn].mob.carry[i],
                EF_KEYID,
                ctx.sess.world.item_list,
            );
            if key == gate_key {
                found = Some(i);
                break;
            }
        }
        let Some(slot) = found else {
            if gate_item.index != 773 {
                send_lang_msg(ctx, sink, conn, NN_NO_KEY);
            }
            return;
        };
        ctx.sess.world.mobs[conn].mob.carry[slot] = Item::empty();
        ctx.sess
            .world
            .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARRY, slot as i32, &Item::empty()));
    }

    let mut height = 0;
    let is_update = sink.on_update_world_item(ctx.sess.world.ground_items, gate_id, STATE_OPEN, &mut height);
    if is_update != 0 {
        let mut frame = pkt.encode();
        ctx.sess
            .world
            .with_dispatch(|w| grid_multicast_pos(w, sink, gx, gy, &mut frame, 0));
    }

    let mut pos = 0usize;
    push_b(&mut *ctx.state.log_buf, &mut pos, b"etc,opengate gateid:");
    push_i(&mut *ctx.state.log_buf, &mut pos, gate_id as i32);
    push_b(&mut *ctx.state.log_buf, &mut pos, b" X:");
    push_i(&mut *ctx.state.log_buf, &mut pos, gx);
    push_b(&mut *ctx.state.log_buf, &mut pos, b" Y:");
    push_i(&mut *ctx.state.log_buf, &mut pos, gy);
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    emit_buf_log(&*ctx.state.log_buf, pos, &acc, ip, false, sink);
}

#[inline(never)]
pub fn exec_msg_drop_item(
    ctx: &mut ItemHandlerContext<'_, '_, '_>,
    sink: &mut dyn ItemHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(mut pkt) = MsgDropItemWire::decode(raw) else {
        return;
    };
    if ctx.sess.world.mobs[conn].mob.current_score.hp <= 0 || ctx.sess.world.users[conn].mode != USER_PLAY {
        let _ = add_crack_error(ctx.sess, sink, conn, 1, 14);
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
    if usize::from(pkt.grid_x) >= MAX_GRIDX || usize::from(pkt.grid_y) >= MAX_GRIDY {
        let mut pos = 0usize;
        push_b(&mut *ctx.state.log_buf, &mut pos, b"err,wrong drop pos ");
        push_i(&mut *ctx.state.log_buf, &mut pos, i32::from(pkt.grid_x));
        push_b(&mut *ctx.state.log_buf, &mut pos, b" ");
        push_i(&mut *ctx.state.log_buf, &mut pos, i32::from(pkt.grid_y));
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        emit_buf_log(&*ctx.state.log_buf, pos, &acc, ip, false, sink);
        return;
    }
    if ctx.state.cfg.is_drop_item == 0 {
        sink.on_tm_reject("drop_desligado");
        ctx.sess
            .world
            .with_dispatch(|w| send_client_message(w, sink, conn, b"N\xe3o \xe9 poss\xedvel dropar itens no ch\xe3o."));
        return;
    }

    let (mut gx, mut gy) = (i32::from(pkt.grid_x), i32::from(pkt.grid_y));
    let found_cell = ctx
        .sess
        .world
        .item_grid
        .find_empty(&mut gx, &mut gy, ctx.sess.world.heights);
    pkt.grid_x = gx as u16;
    pkt.grid_y = gy as u16;
    if !found_cell {
        send_lang_msg(ctx, sink, conn, NN_CANT_DROP_HERE);
        return;
    }

    if pkt.sour_type == ITEM_PLACE_EQUIP {
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        emit_buf_log(b"err,dropitem - sourtype", 23, &acc, ip, false, sink);
        return;
    }
    if pkt.sour_type == ITEM_PLACE_CARRY {
        if !carry_usable(&ctx.sess.world.mobs[conn].mob.carry, pkt.sour_pos) {
            let acc = ctx.sess.world.users[conn].account_name;
            let ip = ctx.sess.world.users[conn].ip;
            emit_buf_log(b"err,dropitem - carry equip", 26, &acc, ip, false, sink);
            return;
        }
    } else if pkt.sour_type != ITEM_PLACE_CARGO {
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        emit_buf_log(b"err,dropitem - sourtype", 23, &acc, ip, false, sink);
        return;
    } else if pkt.sour_pos < 0 || pkt.sour_pos >= MAX_CARGO as i32 {
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        emit_buf_log(b"err,dropitem - sourpos cargo", 28, &acc, ip, false, sink);
        return;
    }

    let Some(src_copy) = get_item_pointer_mut(
        ctx.sess.world.mobs,
        ctx.sess.world.users,
        conn,
        pkt.sour_type,
        pkt.sour_pos,
    )
    .map(|it| *it) else {
        return;
    };
    if src_copy.index <= 0 || src_copy.index >= MAX_ITEMLIST as i32 as i16 {
        return;
    }
    let idx = src_copy.index;
    if idx != 508
        && idx != 509
        && idx != 522
        && !(526..=537).contains(&idx)
        && idx != 446
        && idx != 747
        && idx != 3993
        && idx != 3994
    {
        let created = ctx.with_item_spawn(|ictx| create_item(ictx, sink, gx, gy, &src_copy, pkt.rotate, 1));
        if !created {
            sink.on_tm_reject("sem_objeto_livre");
            ctx.sess
                .world
                .with_dispatch(|w| send_client_message(w, sink, conn, b"Can't create object(item)"));
            return;
        }
        let code_len = format_item_code_len(ctx, &src_copy);
        let mut pos = 0usize;
        push_b(&mut *ctx.state.log_buf, &mut pos, b"dropitem, ");
        let n = code_len.min(ctx.state.log_buf.len().saturating_sub(pos));
        ctx.state.log_buf[pos..pos + n].copy_from_slice(&ctx.state.item_code_buf[..n]);
        pos += n;
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        emit_buf_log(&*ctx.state.log_buf, pos, &acc, ip, true, sink);

        if let Some(src_mut) = get_item_pointer_mut(
            ctx.sess.world.mobs,
            ctx.sess.world.users,
            conn,
            pkt.sour_type,
            pkt.sour_pos,
        ) {
            *src_mut = Item::empty();
        }
        let cnf = encode_cnf_drop_item(
            ctx.sess.world.state.current_time,
            pkt.sour_type,
            pkt.sour_pos,
            pkt.rotate,
            pkt.grid_x,
            pkt.grid_y,
        );
        let _ = DispatchSink::send_one_message(sink, conn, &cnf);
    } else {
        send_lang_msg(ctx, sink, conn, NN_GUILD_MEDAL_CANT_BE_DROPED);
    }
}
