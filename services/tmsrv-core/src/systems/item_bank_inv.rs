//! Safe Rust ports of `_MSG_CapsuleInfo`, `_MSG_DeleteItem`, `_MSG_Withdraw`, `_MSG_Deposit`, `_MSG_SplitItem`, and `_MSG_PutoutSeal`.

use dbsrv_core::protocol::types::Item;

use crate::dispatch::DispatchSink;
use crate::dispatch::unicast::{send_cargo_coin, send_hp_mode, send_item};
use crate::items::inventory::next_carry;
use crate::items::stack::{get_item_amount, is_stackable_item, set_item_amount};
use crate::packets::item_wire::{
    MSG_DB_CAPSULE_INFO_OPCODE, MsgDbOutCapsuleWire, MsgDeleteItemWire, MsgPutoutSealWire, MsgSplitItemWire,
    MsgStandardParmWire,
};
use crate::strings::check_valid_string;
use crate::systems::item_handlers_state::{
    ItemHandlerContext, ItemHandlerSink, MAX_COIN_CAP, NN_CANT_DEPOSIT_THAT_MUCH, NN_CANT_GET_MORE_THAN_2G,
    NN_CANT_WITHDRAW_THAT_MUCH, emit_buf_log, format_item_code_len, get_item_pointer, push_b, push_i, send_lang_msg,
};
use crate::systems::item_spawn::put_item;
use crate::systems::session_core::add_crack_error;
use crate::systems::session_lifecycle::{char_logout, remove_trade};
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::spawn_tables::ITEM_PLACE_CARRY;
use crate::tables::{ESCENE_FIELD, MAX_CARRY, MAX_GRIDX, MAX_GRIDY, MAX_ITEMLIST, MAX_USER, NAME_LENGTH, USER_PLAY};

#[inline(never)]
pub fn exec_msg_capsule_info(
    _ctx: &mut ItemHandlerContext<'_, '_, '_>,
    sink: &mut dyn ItemHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    let Some(mut pkt) = MsgStandardParmWire::decode(raw) else {
        return;
    };
    pkt.id = conn as i16;
    pkt.msg_type = MSG_DB_CAPSULE_INFO_OPCODE;
    let out = pkt.encode();
    crate::systems::item_spawn_soa::ItemSpawnSink::on_db_send_packet(sink, &out);
}

#[inline(never)]
pub fn exec_msg_delete_item(
    ctx: &mut ItemHandlerContext<'_, '_, '_>,
    sink: &mut dyn ItemHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(pkt) = MsgDeleteItemWire::decode(raw) else {
        return;
    };
    if pkt.slot < 0 || (pkt.slot as usize) >= MAX_CARRY - 4 {
        return;
    }
    if pkt.item_index <= 0 || pkt.item_index >= MAX_ITEMLIST as i32 {
        return;
    }
    if ctx.sess.world.users[conn].mode != USER_PLAY {
        ctx.sess.world.with_dispatch(|w| send_hp_mode(w, sink, conn));
        return;
    }
    let opp = ctx.sess.session.ext[conn].trade_opponent_id as usize;
    if opp != 0 {
        remove_trade(ctx.sess, sink, opp);
        remove_trade(ctx.sess, sink, conn);
        return;
    }
    let slot = pkt.slot as usize;
    let item_copy = ctx.sess.world.mobs[conn].mob.carry[slot];
    let code_len = format_item_code_len(ctx, &item_copy);
    let mut pos = 0usize;
    push_b(&mut *ctx.state.log_buf, &mut pos, b"deleteitem, ");
    let code_slice = &ctx.state.item_code_buf[..code_len];
    let n = code_slice.len().min(ctx.state.log_buf.len().saturating_sub(pos));
    ctx.state.log_buf[pos..pos + n].copy_from_slice(&code_slice[..n]);
    pos += n;
    let mob_name = ctx.sess.world.mobs[conn].mob.mob_name;
    let ip = ctx.sess.world.users[conn].ip;
    emit_buf_log(&*ctx.state.log_buf, pos, &mob_name, ip, true, sink);
    ctx.sess.world.mobs[conn].mob.carry[slot] = Item::empty();
}

#[inline(never)]
pub fn exec_msg_withdraw(
    ctx: &mut ItemHandlerContext<'_, '_, '_>,
    sink: &mut dyn ItemHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(mut pkt) = MsgStandardParmWire::decode(raw) else {
        return;
    };
    if ctx.sess.world.mobs[conn].mob.current_score.hp == 0 || ctx.sess.world.users[conn].mode != USER_PLAY {
        ctx.sess.world.with_dispatch(|w| send_hp_mode(w, sink, conn));
        let _ = add_crack_error(ctx.sess, sink, conn, 10, 2);
        return;
    }
    let coin = i64::from(pkt.parm);
    let cargo_coin = i64::from(ctx.sess.world.users[conn].coin);
    if cargo_coin >= coin && (0..=MAX_COIN_CAP).contains(&coin) {
        let tcoin = coin + i64::from(ctx.sess.world.mobs[conn].mob.coin);
        if (0..=MAX_COIN_CAP).contains(&tcoin) {
            ctx.sess.world.mobs[conn].mob.coin = tcoin as i32;
            ctx.sess.world.users[conn].coin = (cargo_coin - coin) as i32;
            let remain = ctx.sess.world.users[conn].coin;
            pkt.id = ESCENE_FIELD;
            let frame = pkt.encode();
            let _ = DispatchSink::send_message(sink, conn, &frame, false);
            ctx.sess.world.with_dispatch(|w| send_cargo_coin(w, sink, conn));

            let mut pos = 0usize;
            push_b(&mut *ctx.state.log_buf, &mut pos, b"etc,retirada do bau V:");
            push_i(&mut *ctx.state.log_buf, &mut pos, pkt.parm);
            push_b(&mut *ctx.state.log_buf, &mut pos, b" R:");
            push_i(&mut *ctx.state.log_buf, &mut pos, remain);
            let acc = ctx.sess.world.users[conn].account_name;
            let ip = ctx.sess.world.users[conn].ip;
            emit_buf_log(&*ctx.state.log_buf, pos, &acc, ip, false, sink);
        } else {
            send_lang_msg(ctx, sink, conn, NN_CANT_GET_MORE_THAN_2G);
        }
    } else {
        send_lang_msg(ctx, sink, conn, NN_CANT_WITHDRAW_THAT_MUCH);
    }
}

#[inline(never)]
pub fn exec_msg_deposit(
    ctx: &mut ItemHandlerContext<'_, '_, '_>,
    sink: &mut dyn ItemHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(mut pkt) = MsgStandardParmWire::decode(raw) else {
        return;
    };
    if ctx.sess.world.mobs[conn].mob.current_score.hp == 0 || ctx.sess.world.users[conn].mode != USER_PLAY {
        ctx.sess.world.with_dispatch(|w| send_hp_mode(w, sink, conn));
        let _ = add_crack_error(ctx.sess, sink, conn, 10, 1);
        return;
    }
    let coin = i64::from(pkt.parm);
    let mob_coin = i64::from(ctx.sess.world.mobs[conn].mob.coin);
    if mob_coin >= coin && (0..=MAX_COIN_CAP).contains(&coin) {
        let tcoin = coin + i64::from(ctx.sess.world.users[conn].coin);
        if (0..=MAX_COIN_CAP).contains(&tcoin) {
            ctx.sess.world.mobs[conn].mob.coin = (mob_coin - coin) as i32;
            ctx.sess.world.users[conn].coin = tcoin as i32;
            pkt.id = ESCENE_FIELD;
            let frame = pkt.encode();
            let _ = DispatchSink::send_message(sink, conn, &frame, false);
            ctx.sess.world.with_dispatch(|w| send_cargo_coin(w, sink, conn));

            let mut pos = 0usize;
            push_b(&mut *ctx.state.log_buf, &mut pos, b"etc,deposito no bau D:");
            push_i(&mut *ctx.state.log_buf, &mut pos, pkt.parm);
            push_b(&mut *ctx.state.log_buf, &mut pos, b" R:");
            push_i(&mut *ctx.state.log_buf, &mut pos, tcoin as i32);
            let acc = ctx.sess.world.users[conn].account_name;
            let ip = ctx.sess.world.users[conn].ip;
            emit_buf_log(&*ctx.state.log_buf, pos, &acc, ip, false, sink);
        } else {
            send_lang_msg(ctx, sink, conn, NN_CANT_GET_MORE_THAN_2G);
        }
    } else {
        send_lang_msg(ctx, sink, conn, NN_CANT_DEPOSIT_THAT_MUCH);
    }
}

#[inline(never)]
pub fn exec_msg_split_item(
    ctx: &mut ItemHandlerContext<'_, '_, '_>,
    sink: &mut dyn ItemHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(pkt) = MsgSplitItemWire::decode(raw) else {
        return;
    };
    if pkt.slot < 0 || (pkt.slot as usize) >= MAX_CARRY - 4 {
        return;
    }
    if pkt.num <= 0 || pkt.num >= 120 {
        return;
    }
    if ctx.sess.world.users[conn].mode != USER_PLAY {
        ctx.sess.world.with_dispatch(|w| send_hp_mode(w, sink, conn));
        return;
    }
    if ctx.sess.session.ext[conn].trade_opponent_id != 0 {
        remove_trade(ctx.sess, sink, conn);
        return;
    }
    let slot = pkt.slot as usize;
    let src_item = ctx.sess.world.mobs[conn].mob.carry[slot];
    if !is_stackable_item(src_item.index) {
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        crate::systems::item_spawn_soa::ItemSpawnSink::on_user_log(
            sink,
            "splititem, no validitem",
            &String::from_utf8_lossy(cstr_bytes(&acc)),
            ip,
        );
        return;
    }
    let amount = get_item_amount(&src_item);
    let mut x = 0usize;
    let mut inv_free = 0usize;
    while x < MAX_CARRY - 4 {
        if ctx.sess.world.mobs[conn].mob.carry[x].index == 0 {
            inv_free += 1;
        }
        x = next_carry(&ctx.sess.world.mobs[conn].mob.carry, x);
    }
    if inv_free < 1 || amount == 0 || amount == 1 || amount <= pkt.num {
        return;
    }

    let mut pos = 0usize;
    push_b(&mut *ctx.state.log_buf, &mut pos, b"splititem, itemindex:");
    push_i(&mut *ctx.state.log_buf, &mut pos, i32::from(src_item.index));
    push_b(&mut *ctx.state.log_buf, &mut pos, b" amount:");
    push_i(&mut *ctx.state.log_buf, &mut pos, amount);
    push_b(&mut *ctx.state.log_buf, &mut pos, b" num:");
    push_i(&mut *ctx.state.log_buf, &mut pos, pkt.num);
    let mob_name = ctx.sess.world.mobs[conn].mob.mob_name;
    let ip = ctx.sess.world.users[conn].ip;
    emit_buf_log(&*ctx.state.log_buf, pos, &mob_name, ip, true, sink);

    set_item_amount(&mut ctx.sess.world.mobs[conn].mob.carry[slot], amount - pkt.num);
    let mut n_item = ctx.sess.world.mobs[conn].mob.carry[slot];
    set_item_amount(&mut n_item, pkt.num);

    let _ = ctx.with_item_spawn(|ictx| put_item(ictx, sink, conn, &n_item, false));
    let copy = ctx.sess.world.mobs[conn].mob.carry[slot];
    ctx.sess
        .world
        .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARRY, slot as i32, &copy));
}

#[inline(never)]
pub fn exec_msg_putout_seal(
    ctx: &mut ItemHandlerContext<'_, '_, '_>,
    sink: &mut dyn ItemHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(mut pkt) = MsgPutoutSealWire::decode(raw) else {
        return;
    };
    if ctx.sess.world.users[conn].mode != USER_PLAY {
        ctx.sess.world.with_dispatch(|w| send_hp_mode(w, sink, conn));
        return;
    }
    if ctx.sess.session.ext[conn].trade_opponent_id != 0 {
        remove_trade(ctx.sess, sink, conn);
        return;
    }
    if ctx.sess.world.mobs[conn].mob.current_score.hp == 0 {
        ctx.sess.world.with_dispatch(|w| send_hp_mode(w, sink, conn));
        let _ = add_crack_error(ctx.sess, sink, conn, 1, 15);
        if let Some(copy) = get_item_pointer(
            ctx.sess.world.mobs,
            ctx.sess.world.users,
            conn,
            pkt.sour_type,
            pkt.sour_pos,
        )
        .copied()
        {
            ctx.sess
                .world
                .with_dispatch(|w| send_item(w, sink, conn, pkt.sour_type, pkt.sour_pos, &copy));
        }
        return;
    }
    if usize::from(pkt.grid_x) >= MAX_GRIDX || usize::from(pkt.grid_y) >= MAX_GRIDY {
        sink.on_crack_log(conn, " Drop grid, out of range");
        return;
    }
    let Some(item) = get_item_pointer(
        ctx.sess.world.mobs,
        ctx.sess.world.users,
        conn,
        pkt.sour_type,
        pkt.sour_pos,
    )
    .copied() else {
        let mut pos = 0usize;
        push_b(&mut *ctx.state.log_buf, &mut pos, b"err,use item fail source ");
        push_i(&mut *ctx.state.log_buf, &mut pos, pkt.sour_type);
        push_b(&mut *ctx.state.log_buf, &mut pos, b" ");
        push_i(&mut *ctx.state.log_buf, &mut pos, pkt.sour_pos);
        emit_buf_log(&*ctx.state.log_buf, pos, b"-system", 0, false, sink);
        return;
    };
    if item.index != 3443 {
        sink.on_crack_log(conn, "outseal no 3443");
        return;
    }
    if item.effects[0].effect == 0 {
        sink.on_crack_log(conn, "outseal no effect");
        return;
    }
    pkt.mob_name[NAME_LENGTH - 1] = 0;
    pkt.mob_name[NAME_LENGTH - 2] = 0;
    if !check_valid_string(&pkt.mob_name) {
        ctx.sess
            .world
            .with_dispatch(|w| send_item(w, sink, conn, pkt.sour_type, pkt.sour_pos, &item));
        return;
    }

    char_logout(ctx.sess, sink, conn);
    if ctx.sess.world.use_soa
        && let Some(soa) = ctx.sess.world.broadcast_soa.as_deref_mut()
    {
        soa.update_slot(conn, &ctx.sess.world.users[conn], &ctx.sess.world.mobs[conn]);
    }

    let db_pkt = MsgDbOutCapsuleWire {
        slot: ctx.sess.session.ext[conn].slot,
        sour_type: pkt.sour_type,
        sour_pos: pkt.sour_pos,
        dest_type: pkt.dest_type,
        dest_pos: pkt.dest_pos,
        grid_x: pkt.grid_x,
        grid_y: pkt.grid_y,
        warp_id: pkt.warp_id,
        mob_name: pkt.mob_name,
    }
    .encode(conn as i16, ctx.sess.world.state.current_time);

    let mut pos = 0usize;
    push_b(&mut *ctx.state.log_buf, &mut pos, b"etc,outcapsule srctype:");
    push_i(&mut *ctx.state.log_buf, &mut pos, pkt.sour_type);
    push_b(&mut *ctx.state.log_buf, &mut pos, b" srcslot:");
    push_i(&mut *ctx.state.log_buf, &mut pos, pkt.sour_pos);
    push_b(&mut *ctx.state.log_buf, &mut pos, b" name:");
    push_b(&mut *ctx.state.log_buf, &mut pos, cstr_bytes(&pkt.mob_name));
    let mob_name = ctx.sess.world.mobs[conn].mob.mob_name;
    let ip = ctx.sess.world.users[conn].ip;
    emit_buf_log(&*ctx.state.log_buf, pos, &mob_name, ip, false, sink);

    crate::systems::item_spawn_soa::ItemSpawnSink::on_db_send_packet(sink, &db_pkt);
}
